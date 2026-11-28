//! File-system helpers: fast move, unique destinations, search collapsing, media walk.
use super::*;

/// Rename that never replaces: an existing `dst` fails with `AlreadyExists`.
/// macOS does this atomically; volumes without that support, and other platforms, check first
/// and then rename, which leaves a very short window.
pub(crate) fn rename_no_replace(src: &Path, dst: &Path) -> std::io::Result<()> {
    #[cfg(target_os = "macos")]
    {
        use std::os::unix::ffi::OsStrExt;
        let from = std::ffi::CString::new(src.as_os_str().as_bytes())?;
        let to = std::ffi::CString::new(dst.as_os_str().as_bytes())?;
        // SAFETY: both pointers are NUL-terminated strings that live across the call.
        if unsafe { libc::renamex_np(from.as_ptr(), to.as_ptr(), libc::RENAME_EXCL) } == 0 {
            return Ok(());
        }
        let err = std::io::Error::last_os_error();
        if err.raw_os_error() != Some(libc::ENOTSUP) {
            return Err(err);
        }
    }
    if dst.symlink_metadata().is_ok() {
        return Err(already_exists(dst));
    }
    std::fs::rename(src, dst)
}

fn already_exists(dst: &Path) -> std::io::Error {
    std::io::Error::new(
        std::io::ErrorKind::AlreadyExists,
        format!("Destination already exists: {}", dst.display()),
    )
}

/// True when a rename failed only because source and destination are on different volumes.
fn is_cross_device(err: &std::io::Error) -> bool {
    #[cfg(unix)]
    {
        err.raw_os_error() == Some(libc::EXDEV)
    }
    #[cfg(windows)]
    {
        err.raw_os_error() == Some(17) // ERROR_NOT_SAME_DEVICE
    }
}

/// Create a private, hidden working folder beside `dst`. `create_dir` fails if the name is
/// taken, so nothing that already exists is ever written into.
fn staging_dir_for(dst: &Path) -> std::io::Result<PathBuf> {
    static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let parent = dst.parent().unwrap_or_else(|| Path::new("."));
    loop {
        let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let dir = parent.join(format!(".sortwise-partial-{}-{n}", std::process::id()));
        match std::fs::create_dir(&dir) {
            Ok(()) => return Ok(dir),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
}

/// Cross-volume half of a move: copy into a staging folder, then publish under `dst` without
/// replacing anything. On failure only the staging folder is removed. The source is untouched.
pub(crate) fn copy_then_publish(
    src: &Path,
    dst: &Path,
    copy: impl FnOnce(&Path, &Path) -> std::io::Result<()>,
) -> std::io::Result<()> {
    let staging = staging_dir_for(dst)?;
    let part = staging.join(dst.file_name().unwrap_or_else(|| "item".as_ref()));
    let result = copy(src, &part).and_then(|()| rename_no_replace(&part, dst));
    // Only ever our own working folder: empty on success, a partial copy on failure.
    let _ = std::fs::remove_dir_all(&staging);
    result
}

fn source_not_removed(dst: &Path, err: std::io::Error) -> std::io::Error {
    std::io::Error::other(format!(
        "Copied to {}, but the original could not be removed: {err}",
        dst.display()
    ))
}

fn copy_tree(src: &Path, dst: &Path) -> std::io::Result<()> {
    #[cfg(target_os = "macos")]
    {
        let status = std::process::Command::new("cp").args(["-R", "--"]).arg(src).arg(dst).status();
        if status.map(|s| s.success()).unwrap_or(false) {
            return Ok(());
        }
        let _ = std::fs::remove_dir_all(dst);
    }
    copy_dir_recursive(src, dst)
}

/// Move a file to exactly `dst`, never overwriting:
/// 1. no-replace rename: instant on the same volume.
/// 2. other volume: copy to a staging name, publish, then delete the source.
pub(crate) fn fast_move(src: &std::path::Path, dst: &std::path::Path) -> std::io::Result<()> {
    if dst.symlink_metadata().is_ok() {
        return Err(already_exists(dst));
    }
    match rename_no_replace(src, dst) {
        Ok(()) => return Ok(()),
        Err(e) if !is_cross_device(&e) => return Err(e),
        Err(_) => {}
    }
    copy_then_publish(src, dst, |from, to| std::fs::copy(from, to).map(|_| ()))?;
    std::fs::remove_file(src).map_err(|e| source_not_removed(dst, e))
}

/// Move a directory as a unit, with the same guarantees as [`fast_move`].
pub(crate) fn fast_move_dir(src: &std::path::Path, dst: &std::path::Path) -> std::io::Result<()> {
    // A folder can never move into itself: the copy fallback would recurse, and the final
    // remove of `src` would also delete the copy inside it.
    if dst.starts_with(src) {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            format!("Cannot move {} into itself", src.display()),
        ));
    }
    if dst.symlink_metadata().is_ok() {
        return Err(already_exists(dst));
    }
    match rename_no_replace(src, dst) {
        Ok(()) => return Ok(()),
        Err(e) if !is_cross_device(&e) => return Err(e),
        Err(_) => {}
    }
    copy_then_publish(src, dst, copy_tree)?;
    std::fs::remove_dir_all(src).map_err(|e| source_not_removed(dst, e))
}

pub(crate) fn copy_dir_recursive(src: &std::path::Path, dst: &std::path::Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dst)?;
    for entry in walkdir::WalkDir::new(src).follow_links(false) {
        let entry = entry?;
        let rel = match entry.path().strip_prefix(src) {
            Ok(r) => r,
            Err(_) => continue,
        };
        if rel.as_os_str().is_empty() {
            continue;
        }
        let dest_path = dst.join(rel);
        if entry.file_type().is_dir() {
            std::fs::create_dir_all(&dest_path)?;
        } else {
            if let Some(parent) = dest_path.parent() {
                std::fs::create_dir_all(parent)?;
            }
            std::fs::copy(entry.path(), &dest_path)?;
        }
    }
    Ok(())
}

/// Move one file or folder into the existing folder `dir` and return where it landed. The name
/// is kept unless it is taken, then `_v2`, `_v3`, … is added. Never creates `dir`.
pub(crate) fn move_item(src: &Path, dir: &Path) -> std::io::Result<PathBuf> {
    let meta = src.symlink_metadata()?;
    if !meta.is_dir() && !meta.is_file() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::Unsupported,
            "Links and special files cannot be moved",
        ));
    }
    if !dir.is_dir() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::NotFound,
            "The destination folder no longer exists",
        ));
    }
    // Retried only when another program takes the chosen name before the move lands.
    for _ in 0..16 {
        let (dest, result) = if meta.is_dir() {
            let dest = unique_moved_dir_dest(dir, src.file_name().unwrap_or_default());
            let result = fast_move_dir(src, &dest);
            (dest, result)
        } else {
            let dest = unique_file_dest(dir, src);
            let result = fast_move(src, &dest);
            (dest, result)
        };
        match result {
            Ok(()) => return Ok(dest),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
    Err(already_exists(&dir.join(src.file_name().unwrap_or_default())))
}

/// [`move_item`] for staged moves: creates the target folder if needed. Returns whether the
/// item left its source.
pub(crate) fn move_into_dir(path: &Path, target_dir: &Path) -> bool {
    if !target_dir.is_dir() && std::fs::create_dir_all(target_dir).is_err() {
        return false;
    }
    move_item(path, target_dir).is_ok()
}

/// First free path in `dir`: `first`, then `numbered(2)`, `numbered(3)`, …
fn first_free(dir: &Path, first: &std::ffi::OsStr, numbered: impl Fn(u32) -> std::ffi::OsString) -> PathBuf {
    let mut dest = dir.join(first);
    let mut n = 2u32;
    while dest.symlink_metadata().is_ok() {
        dest = dir.join(numbered(n));
        n += 1;
    }
    dest
}

fn with_suffix(base: &std::ffi::OsStr, suffix: String) -> std::ffi::OsString {
    let mut name = base.to_os_string();
    name.push(suffix);
    name
}

/// Folder for an extracted archive: `Name`, then `Name_2`, `Name_3`, … Not used for moves.
pub fn unique_dir_dest(target_dir: &std::path::Path, folder_name: impl AsRef<std::ffi::OsStr>) -> PathBuf {
    let name = folder_name.as_ref();
    first_free(target_dir, name, |n| with_suffix(name, format!("_{n}")))
}

/// Destination for a moved folder: `Name`, then `Name_v2`, `Name_v3`, …
pub fn unique_moved_dir_dest(target_dir: &std::path::Path, folder_name: impl AsRef<std::ffi::OsStr>) -> PathBuf {
    let name = folder_name.as_ref();
    first_free(target_dir, name, |n| with_suffix(name, format!("_v{n}")))
}

/// Destination for a moved file: `Name.ext`, then `Name_v2.ext`, `Name_v3.ext`, …
pub fn unique_file_dest(target_dir: &std::path::Path, file_path: &std::path::Path) -> PathBuf {
    // Work on OsStr so names that are not valid UTF-8 keep their real name.
    let original = file_path.file_name().unwrap_or_else(|| "file".as_ref());
    let stem = file_path.file_stem().unwrap_or_else(|| "file".as_ref());
    let ext = file_path.extension();
    first_free(target_dir, original, |n| {
        let mut name = with_suffix(stem, format!("_v{n}"));
        if let Some(ext) = ext {
            name.push(".");
            name.push(ext);
        }
        name
    })
}

/// Drop search hits that live under a matched folder (folder is the selectable unit).
pub(crate) fn collapse_search_results(entries: Vec<ExplorerEntry>) -> Vec<ExplorerEntry> {
    let mut dir_paths: Vec<PathBuf> = entries
        .iter()
        .filter(|e| e.is_dir)
        .map(|e| e.path.clone())
        .collect();
    // Shallowest first so parents win over nested matching folders.
    dir_paths.sort_by_key(|p| p.components().count());

    let mut keep_dirs: Vec<PathBuf> = Vec::new();
    for d in dir_paths {
        let under_kept = keep_dirs.iter().any(|k| path_is_strict_descendant(&d, k));
        if !under_kept {
            keep_dirs.push(d);
        }
    }

    entries
        .into_iter()
        .filter(|e| {
            if e.is_dir {
                keep_dirs.iter().any(|k| k == &e.path)
            } else {
                !keep_dirs
                    .iter()
                    .any(|k| path_is_strict_descendant(&e.path, k))
            }
        })
        .collect()
}

/// True for known OS/dev junk that should never appear in Explorer listings.
pub fn is_system_entry(name: &str, is_dir: bool) -> bool {
    // AppleDouble / Finder metadata (`._photo.jpg`) — always hide, even when
    // showing other hidden files.
    if name.starts_with("._") {
        return true;
    }
    let lower = name.to_lowercase();
    if is_dir {
        matches!(
            lower.as_str(),
            "node_modules"
                | ".git"
                | "__pycache__"
                | ".trash"
                | "$recycle.bin"
                | "proc"
                | "sys"
                | "dev"
        )
    } else {
        matches!(
            lower.as_str(),
            ".ds_store" | "thumbs.db" | "desktop.ini" | ".localized"
        )
    }
}

pub(crate) fn path_is_strict_descendant(child: &Path, ancestor: &Path) -> bool {
    child.starts_with(ancestor) && child != ancestor
}

/// Walk `root` for media/archive files (used when staging a checked search folder).
pub(crate) fn collect_media_files_under(root: &Path, show_hidden: bool) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for entry in walkdir::WalkDir::new(root)
        .follow_links(false)
        .into_iter()
        .filter_entry(|e| {
            let n = e.file_name().to_string_lossy();
            if is_system_entry(&n, e.file_type().is_dir()) {
                return false;
            }
            if !show_hidden && n.starts_with('.') {
                return false;
            }
            true
        })
        .flatten()
    {
        if !entry.file_type().is_file() {
            continue;
        }
        let path = entry.path();
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        if is_system_entry(&name, false) {
            continue;
        }
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .map(|s| s.to_lowercase())
            .unwrap_or_default();
        if MEDIA_EXTS.contains(&ext.as_str()) {
            out.push(path.to_path_buf());
        }
    }
    out
}
