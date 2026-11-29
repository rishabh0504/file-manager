//! What a folder holds, for the folder tiles: counts by kind and a few media files to preview.
//! Scans run on one background thread; only folders actually drawn are scanned.

use super::fs_ops::is_system_entry;
use std::collections::{BinaryHeap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

/// Entries read per folder before the counts are reported as "at least".
const SCAN_CAP: usize = 10_000;
/// Media files kept per folder: three are shown, the rest replace files that fail to decode.
pub const SAMPLES: usize = 6;
/// Lowest names considered before cloud-only files are dropped.
const CANDIDATES: usize = 24;
/// Folder summaries kept in memory.
const SLOT_CAP: usize = 2_000;
const QUEUE: usize = 64;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FileKind {
    Image,
    Video,
    Audio,
    Document,
    Archive,
    Other,
}

/// Extension to kind. The Explorer's grouping and filters use the same table.
pub fn file_kind(path: &Path) -> FileKind {
    match path.extension().and_then(|x| x.to_str()).map(|s| s.to_lowercase()).as_deref() {
        Some("png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "tiff" | "heic" | "heif") => FileKind::Image,
        Some("mp4" | "mov" | "mkv" | "avi" | "webm" | "m4v" | "wmv") => FileKind::Video,
        Some("mp3" | "wav" | "flac" | "aac" | "ogg" | "m4a") => FileKind::Audio,
        Some("pdf" | "doc" | "docx" | "txt" | "md" | "rtf" | "odt" | "pages" | "key" | "csv") => FileKind::Document,
        Some("zip" | "rar" | "7z" | "tar" | "gz" | "bz2") => FileKind::Archive,
        _ => FileKind::Other,
    }
}

pub fn is_heic(path: &Path) -> bool {
    path.extension()
        .and_then(|x| x.to_str())
        .is_some_and(|x| x.eq_ignore_ascii_case("heic") || x.eq_ignore_ascii_case("heif"))
}

/// Can a thumbnail be made for this file?
fn previewable(path: &Path) -> bool {
    match file_kind(path) {
        FileKind::Image => crate::ui::preview::is_image_path(path) || (cfg!(target_os = "macos") && is_heic(path)),
        FileKind::Video => true,
        _ => false,
    }
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct FolderSummary {
    /// Up to [`SAMPLES`] media files, lowest names first.
    pub samples: Vec<PathBuf>,
    pub images: u32,
    pub videos: u32,
    pub audio: u32,
    pub documents: u32,
    pub archives: u32,
    pub other: u32,
    pub folders: u32,
    /// The scan cap was hit; counts are lower bounds.
    pub truncated: bool,
    /// A package (app bundle, photo library): deliberately not looked into.
    pub package: bool,
}

/// A line on the folder's front flap: what, and how many.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Content {
    Files(FileKind),
    Folders,
}

impl FolderSummary {
    pub fn is_empty(&self) -> bool {
        self.file_total() == 0 && self.folders == 0 && !self.package
    }

    fn file_total(&self) -> u32 {
        self.images + self.videos + self.audio + self.documents + self.archives + self.other
    }

    /// Every kind present, largest file kinds first; subfolders last.
    pub fn contents(&self) -> Vec<(Content, u32)> {
        let mut files: Vec<(Content, u32)> = [
            (FileKind::Image, self.images),
            (FileKind::Video, self.videos),
            (FileKind::Audio, self.audio),
            (FileKind::Document, self.documents),
            (FileKind::Archive, self.archives),
            (FileKind::Other, self.other),
        ]
        .into_iter()
        .filter(|(_, n)| *n > 0)
        .map(|(k, n)| (Content::Files(k), n))
        .collect();
        files.sort_by(|a, b| b.1.cmp(&a.1)); // stable: ties keep the order above
        if self.folders > 0 {
            files.push((Content::Folders, self.folders));
        }
        files
    }

    /// Full breakdown for the hover text.
    pub fn describe(&self) -> String {
        if self.package {
            return "Package".into();
        }
        if self.is_empty() {
            return "Empty".into();
        }
        let more = if self.truncated { "+" } else { "" };
        self.contents()
            .into_iter()
            .map(|(c, n)| {
                let (one, many) = match c {
                    Content::Files(FileKind::Image) => ("image", "images"),
                    Content::Files(FileKind::Video) => ("video", "videos"),
                    Content::Files(FileKind::Audio) => ("audio file", "audio files"),
                    Content::Files(FileKind::Document) => ("document", "documents"),
                    Content::Files(FileKind::Archive) => ("archive", "archives"),
                    Content::Files(FileKind::Other) => ("other file", "other files"),
                    Content::Folders => ("folder", "folders"),
                };
                format!("{n}{more} {}", if n == 1 { one } else { many })
            })
            .collect::<Vec<_>>()
            .join(" · ")
    }
}

fn is_package(dir: &Path) -> bool {
    dir.extension().and_then(|x| x.to_str()).is_some_and(|x| {
        ["app", "photoslibrary", "bundle", "framework"].iter().any(|p| x.eq_ignore_ascii_case(p))
    })
}

/// A cloud file whose data is not on this disk. Reading it would download it.
#[cfg(target_os = "macos")]
fn is_dataless(path: &Path) -> bool {
    use std::os::macos::fs::MetadataExt;
    const SF_DATALESS: u32 = 0x4000_0000;
    std::fs::symlink_metadata(path).is_ok_and(|m| m.st_flags() & SF_DATALESS != 0)
}

#[cfg(not(target_os = "macos"))]
fn is_dataless(_: &Path) -> bool {
    false
}

/// Count the direct children of `dir`. Hidden, system and symlink entries are ignored.
pub fn scan_folder(dir: &Path) -> std::io::Result<FolderSummary> {
    scan_with_cap(dir, SCAN_CAP)
}

fn scan_with_cap(dir: &Path, cap: usize) -> std::io::Result<FolderSummary> {
    let mut s = FolderSummary::default();
    if is_package(dir) {
        s.package = true;
        return Ok(s);
    }
    // Max-heap on the lowercased name, so the highest candidate is dropped first.
    let mut lowest: BinaryHeap<(String, PathBuf)> = BinaryHeap::new();
    for (seen, entry) in std::fs::read_dir(dir)?.enumerate() {
        if seen >= cap {
            s.truncated = true;
            break;
        }
        let Ok(entry) = entry else { continue };
        let Ok(kind) = entry.file_type() else { continue };
        let name = entry.file_name().to_string_lossy().into_owned();
        if kind.is_symlink() || name.starts_with('.') || is_system_entry(&name, kind.is_dir()) {
            continue;
        }
        if kind.is_dir() {
            s.folders += 1;
            continue;
        }
        if !kind.is_file() {
            continue;
        }
        let path = entry.path();
        match file_kind(&path) {
            FileKind::Image => s.images += 1,
            FileKind::Video => s.videos += 1,
            FileKind::Audio => s.audio += 1,
            FileKind::Document => s.documents += 1,
            FileKind::Archive => s.archives += 1,
            FileKind::Other => s.other += 1,
        }
        if previewable(&path) {
            lowest.push((name.to_lowercase(), path));
            if lowest.len() > CANDIDATES {
                lowest.pop();
            }
        }
    }
    s.samples = lowest
        .into_sorted_vec()
        .into_iter()
        .map(|(_, p)| p)
        .filter(|p| !is_dataless(p))
        .take(SAMPLES)
        .collect();
    Ok(s)
}

#[derive(Default)]
struct Slot {
    /// Folder mtime of the scan in flight.
    pending: Option<Option<SystemTime>>,
    /// Folder mtime of the last finished scan.
    done: Option<Option<SystemTime>>,
    /// `None` until scanned, and for folders that cannot be read.
    summary: Option<Arc<FolderSummary>>,
    last_drawn: u64,
}

type Request = (PathBuf, Option<SystemTime>);
type Response = (PathBuf, Option<SystemTime>, Option<FolderSummary>);

/// Summaries by folder path, shared by every view and both panes.
pub struct FolderPreviews {
    slots: HashMap<PathBuf, Slot>,
    tx: crossbeam_channel::Sender<Request>,
    rx: crossbeam_channel::Receiver<Response>,
    tick: u64,
}

impl Default for FolderPreviews {
    fn default() -> Self {
        let (tx, requests) = crossbeam_channel::bounded::<Request>(QUEUE);
        let (responses, rx) = crossbeam_channel::unbounded::<Response>();
        let spawned = std::thread::Builder::new().name("folder-scan".into()).spawn(move || {
            while let Ok((dir, stamp)) = requests.recv() {
                let summary = scan_folder(&dir).ok();
                if responses.send((dir, stamp, summary)).is_err() {
                    break;
                }
            }
        });
        if let Err(e) = spawned {
            eprintln!("folder preview: could not start the scan thread: {e}");
        }
        Self { slots: HashMap::new(), tx, rx, tick: 0 }
    }
}

impl FolderPreviews {
    /// Store finished scans. Call once per frame, before drawing.
    pub fn poll(&mut self) {
        while let Ok((dir, stamp, summary)) = self.rx.try_recv() {
            if let Some(slot) = self.slots.get_mut(&dir) {
                slot.pending = None;
                slot.done = Some(stamp);
                slot.summary = summary.map(Arc::new);
            }
        }
        if self.slots.len() > SLOT_CAP {
            let tick = self.tick;
            let mut old: Vec<(u64, PathBuf)> = self
                .slots
                .iter()
                .filter(|(_, s)| s.last_drawn < tick)
                .map(|(p, s)| (s.last_drawn, p.clone()))
                .collect();
            old.sort();
            for (_, path) in old.into_iter().take(self.slots.len() - SLOT_CAP) {
                self.slots.remove(&path);
            }
        }
        self.tick += 1;
    }

    /// The summary to draw for `dir`, whose listing says it was last modified at `stamp`.
    /// Starts a scan when there is none or it is out of date; the old one is shown meanwhile.
    /// The flag is true while a scan is wanted or running.
    pub fn get(&mut self, dir: &Path, stamp: Option<SystemTime>) -> (Option<Arc<FolderSummary>>, bool) {
        let slot = self.slots.entry(dir.to_path_buf()).or_default();
        slot.last_drawn = self.tick;
        let stale = slot.done != Some(stamp);
        if stale && slot.pending.is_none() && self.tx.try_send((dir.to_path_buf(), stamp)).is_ok() {
            slot.pending = Some(stamp);
        }
        (slot.summary.clone(), stale)
    }

    /// What is already known, without starting a scan.
    pub fn peek(&self, dir: &Path) -> Option<&FolderSummary> {
        self.slots.get(dir).and_then(|s| s.summary.as_deref())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("sfm_fp_{}_{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn touch(dir: &Path, names: &[&str]) {
        for n in names {
            std::fs::write(dir.join(n), b"x").unwrap();
        }
    }

    fn names(s: &FolderSummary) -> Vec<String> {
        s.samples.iter().map(|p| p.file_name().unwrap().to_string_lossy().into_owned()).collect()
    }

    #[test]
    fn counts_by_kind_and_samples_lowest_names_ignoring_case() {
        let d = temp("counts");
        touch(&d, &["B.jpg", "a.png", "c.mp4", "n.txt", "s.mp3", "z.zip", "q.bin", "x.bmp"]);
        std::fs::create_dir(d.join("sub")).unwrap();
        let s = scan_folder(&d).unwrap();
        assert_eq!((s.images, s.videos, s.audio, s.documents, s.archives, s.other, s.folders), (3, 1, 1, 1, 1, 1, 1));
        assert_eq!(names(&s), ["a.png", "B.jpg", "c.mp4"], "bmp is counted but cannot be previewed");
        assert_eq!(s.contents().first(), Some(&(Content::Files(FileKind::Image), 3)));
        assert_eq!(s.contents().last(), Some(&(Content::Folders, 1)));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn hidden_system_and_symlink_entries_are_ignored() {
        let d = temp("hidden");
        let outside = temp("hidden_target");
        touch(&outside, &["real.jpg"]);
        touch(&d, &[".a.jpg", "._b.jpg", "Thumbs.db"]);
        std::fs::create_dir(d.join("node_modules")).unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(outside.join("real.jpg"), d.join("link.jpg")).unwrap();
        let s = scan_folder(&d).unwrap();
        assert!(s.is_empty(), "{s:?}");
        assert!(s.samples.is_empty());
        assert_eq!(s.describe(), "Empty");
        let _ = std::fs::remove_dir_all(&d);
        let _ = std::fs::remove_dir_all(&outside);
    }

    #[test]
    fn packages_are_not_looked_into_and_missing_folders_are_errors() {
        let d = temp("package");
        let app = d.join("Thing.app");
        std::fs::create_dir(&app).unwrap();
        touch(&app, &["a.jpg"]);
        let s = scan_folder(&app).unwrap();
        assert!(s.package && s.samples.is_empty() && s.images == 0);
        assert!(scan_folder(&d.join("nope")).is_err());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn sample_count_and_scan_cap_are_bounded() {
        let d = temp("cap");
        for i in 0..40 {
            touch(&d, &[&format!("{i:02}.jpg")]);
        }
        let s = scan_folder(&d).unwrap();
        assert_eq!(names(&s), ["00.jpg", "01.jpg", "02.jpg", "03.jpg", "04.jpg", "05.jpg"]);
        assert!(!s.truncated);
        let s = scan_with_cap(&d, 10).unwrap();
        assert!(s.truncated);
        assert_eq!(s.images, 10);
        assert_eq!(s.describe(), "10+ images");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_changed_stamp_rescans_and_keeps_the_old_summary_meanwhile() {
        let d = temp("stamp");
        touch(&d, &["a.jpg"]);
        let mut p = FolderPreviews::default();
        let wait = |p: &mut FolderPreviews, stamp| {
            for _ in 0..500 {
                p.poll();
                let (summary, busy) = p.get(&d, stamp);
                if !busy {
                    return summary.expect("readable folder");
                }
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            panic!("scan did not finish");
        };
        let first = Some(SystemTime::UNIX_EPOCH);
        assert_eq!(wait(&mut p, first).images, 1);
        touch(&d, &["b.jpg"]);
        assert_eq!(wait(&mut p, first).images, 1, "same stamp: no rescan");
        let later = Some(SystemTime::now());
        let (old, busy) = p.get(&d, later);
        assert!(busy);
        assert_eq!(old.unwrap().images, 1);
        assert_eq!(wait(&mut p, later).images, 2);
        let _ = std::fs::remove_dir_all(&d);
    }
}
