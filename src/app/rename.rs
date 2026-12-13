//! Rename a file or folder in place. The rename itself runs as a background job.

use std::path::{Path, PathBuf};

use super::fs_ops::rename_no_replace;
use super::SortwiseApp;

/// The open rename dialog.
pub struct RenameState {
    pub path: PathBuf,
    pub text: String,
    pub error: Option<String>,
    pub focus_pending: bool,
}

/// Why `name` cannot be used as an item name, or `None` when it can.
pub(crate) fn name_problem(name: &str) -> Option<&'static str> {
    if name.trim().is_empty() {
        return Some("Name cannot be empty.");
    }
    if name == "." || name == ".." {
        return Some("That name is reserved.");
    }
    if name.chars().any(|c| c == '\0' || std::path::is_separator(c)) {
        return Some("Name cannot contain / or \\.");
    }
    if cfg!(windows) && name.chars().any(|c| "<>:\"|?*".contains(c)) {
        return Some("Name cannot contain < > : \" | ? *.");
    }
    None
}

/// True when `a` and `b` are the same item (a rename that only changes letter case on a
/// case-insensitive volume). Never true for two distinct items, so nothing is overwritten.
#[cfg(unix)]
fn same_item(a: &Path, b: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    match (a.metadata(), b.metadata()) {
        (Ok(x), Ok(y)) => x.dev() == y.dev() && x.ino() == y.ino(),
        _ => false,
    }
}

#[cfg(not(unix))]
fn same_item(_a: &Path, _b: &Path) -> bool {
    false
}

impl SortwiseApp {
    pub fn rename_start(&mut self, path: PathBuf) {
        let text = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        self.rename = Some(RenameState { path, text, error: None, focus_pending: true });
    }

    pub fn rename_cancel(&mut self) {
        self.rename = None;
    }

    /// Validate the typed name, then start the rename on a background job.
    pub fn rename_commit(&mut self) {
        let Some(state) = self.rename.as_mut() else {
            return;
        };
        let name = state.text.clone();
        let from = state.path.clone();
        if let Some(problem) = name_problem(&name) {
            state.error = Some(problem.into());
            return;
        }
        let Some(parent) = from.parent().map(Path::to_path_buf) else {
            state.error = Some("This item cannot be renamed.".into());
            return;
        };
        if from.file_name().and_then(|n| n.to_str()) == Some(name.as_str()) {
            self.rename = None;
            return;
        }
        let to = parent.join(&name);
        let case_only = to.symlink_metadata().is_ok() && same_item(&from, &to);
        if to.symlink_metadata().is_ok() && !case_only {
            state.error = Some("An item with that name already exists.".into());
            return;
        }

        self.rename = None;
        let was_dir = from.is_dir();
        self.explorer_status = Some(format!("Renaming to “{name}”…"));
        let (work_from, work_to) = (from.clone(), to.clone());
        self.spawn_job(
            move || {
                if case_only {
                    std::fs::rename(&work_from, &work_to)
                } else {
                    rename_no_replace(&work_from, &work_to)
                }
            },
            move |app, result: std::io::Result<()>| match result {
                Ok(()) => {
                    app.explorer_multi.remove(&from);
                    app.explorer_focus.moved(&from, &to);
                    app.thumbnail_cache.remove(&from);
                    app.thumbnail_loading.remove(&from);
                    app.clear_preview_cache();
                    app.dual_forget(&from, was_dir);
                    app.dual_invalidate();
                    app.explorer_reload();
                    app.explorer_status = Some(format!("Renamed to “{name}”."));
                }
                Err(e) => app.explorer_status = Some(format!("Rename failed: {e}")),
            },
        );
    }
}

#[cfg(test)]
mod tests {
    use super::name_problem;

    #[test]
    fn rejects_unusable_names() {
        assert!(name_problem("").is_some());
        assert!(name_problem("   ").is_some());
        assert!(name_problem(".").is_some());
        assert!(name_problem("..").is_some());
        assert!(name_problem("a/b").is_some());
        assert!(name_problem("a\0b").is_some());
    }

    #[test]
    fn accepts_plain_names() {
        assert!(name_problem("photo 2026.HEIC").is_none());
        assert!(name_problem(".hidden").is_none());
        assert!(name_problem("Résumé").is_none());
    }
}
