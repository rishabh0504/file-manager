//! Files & Folders and removable-volume access. macOS asks once per location, the first time an
//! app reads it. A refusal is final: macOS does not ask again, so the user has to allow it under
//! Privacy & Security. Sortwise therefore asks at launch and for every drive plugged in later, and
//! explains anything still blocked.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use super::SortwiseApp;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Access {
    Granted,
    /// macOS refused. It will not ask again, so the user must allow it in Privacy & Security.
    Denied,
    /// The location does not exist (for example, a volume that is unmounted).
    Missing,
}

/// How often to look for newly mounted volumes.
const WATCH_EVERY: Duration = Duration::from_secs(2);

/// Whether `dir` can be read. Reading is what makes macOS ask for the permission.
pub fn probe(dir: &Path) -> Access {
    match std::fs::read_dir(dir) {
        Ok(_) => Access::Granted,
        Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => Access::Denied,
        Err(_) => Access::Missing,
    }
}

/// The places macOS protects that Sortwise browses: Desktop, Documents, Downloads and every
/// mounted volume.
pub fn protected_locations() -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = [dirs::desktop_dir(), dirs::document_dir(), dirs::download_dir()]
        .into_iter()
        .flatten()
        .collect();
    #[cfg(target_os = "macos")]
    if let Ok(rd) = std::fs::read_dir("/Volumes") {
        for entry in rd.flatten() {
            let p = entry.path();
            // "Macintosh HD" links to the root filesystem, which macOS does not protect.
            if std::fs::canonicalize(&p).is_ok_and(|c| c != Path::new("/")) {
                out.push(p);
            }
        }
    }
    out
}

impl SortwiseApp {
    /// Check every protected location again: at launch, or from "Check again".
    pub(crate) fn access_check(&mut self) {
        self.access_checked = true;
        self.access_seen.clear();
        self.access_rows.clear();
        self.access_prompt = false;
        self.access_start();
    }

    /// Check only locations not seen before, so a drive plugged in later is asked for. Runs at
    /// most every `WATCH_EVERY`, and never while a check is already running.
    pub(crate) fn access_watch(&mut self) {
        if self.access_busy || self.access_last_scan.is_some_and(|t| t.elapsed() < WATCH_EVERY) {
            return;
        }
        self.access_last_scan = Some(Instant::now());
        self.access_start();
    }

    /// Probe on a worker. For a location macOS has not answered for yet, the worker waits for the
    /// user's answer to macOS's own prompt, so the window stays responsive.
    fn access_start(&mut self) {
        self.access_busy = true;
        let seen: HashSet<PathBuf> = self.access_seen.clone();
        self.spawn_job(
            move || {
                protected_locations()
                    .into_iter()
                    .filter(|p| !seen.contains(p))
                    .map(|p| {
                        let access = probe(&p);
                        (p, access)
                    })
                    .collect::<Vec<_>>()
            },
            |app, results| {
                app.access_busy = false;
                let any_denied = results.iter().any(|(_, a)| *a == Access::Denied);
                app.access_seen.extend(results.iter().map(|(p, _)| p.clone()));
                app.access_rows.extend(results);
                // Only a new refusal opens the dialog again: a dismissed one stays dismissed.
                app.access_prompt |= any_denied;
            },
        );
    }
}

#[cfg(test)]
mod tests {
    use super::{probe, Access};
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn probe_reports_granted_missing_and_denied() {
        let base = std::env::temp_dir().join(format!("sfm_access_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();
        assert_eq!(probe(&base), Access::Granted);
        assert_eq!(probe(&base.join("nope")), Access::Missing);

        let locked = base.join("locked");
        std::fs::create_dir_all(&locked).unwrap();
        std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o000)).unwrap();
        let denied = probe(&locked);
        // Restore before asserting, so cleanup works even if the assertion fails.
        std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert_eq!(denied, Access::Denied);
        let _ = std::fs::remove_dir_all(&base);
    }
}
