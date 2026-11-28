//! Where a list should put the user: the row to outline, and whether to scroll to it.
use std::path::{Path, PathBuf};

#[derive(Debug, Default, Clone)]
pub struct ListFocus {
    /// Outlined row: the folder just left, or the item last opened.
    pub path: Option<PathBuf>,
    /// Set until the list has scrolled.
    pending: bool,
}

/// The entry of folder `to` that leads to `from`, when `from` lies inside `to`.
pub fn child_toward(from: &Path, to: &Path) -> Option<PathBuf> {
    from.strip_prefix(to).ok()?.components().next().map(|c| to.join(c))
}

impl ListFocus {
    /// The list changed folder. Going up lands on the folder just left; going anywhere
    /// else starts at the top.
    pub fn moved(&mut self, from: &Path, to: &Path) {
        self.path = child_toward(from, to);
        self.pending = true;
    }

    /// Outline `path` where it is, without scrolling.
    pub fn mark(&mut self, path: PathBuf) {
        self.path = Some(path);
        self.pending = false;
    }

    /// Outline `path` and bring it into view.
    pub fn show(&mut self, path: PathBuf) {
        self.path = Some(path);
        self.pending = true;
    }

    pub fn is(&self, path: &Path) -> bool {
        self.path.as_deref() == Some(path)
    }

    /// True once after [`moved`](Self::moved) or [`show`](Self::show).
    pub fn take_scroll(&mut self) -> bool {
        std::mem::take(&mut self.pending)
    }
}
