//! Dual-pane view: two full Explorer panes side by side and moves between them.
//!
//! There is one Explorer implementation. Its state lives in the `explorer_*` fields of
//! [`SortwiseApp`]; each pane is that state swapped in while the pane is drawn or changed.
//! Slot 0 is the single Explorer view, slots 1 and 2 are the left and right panes.
use super::*;
use super::pane_move;

/// Everything that belongs to one Explorer listing.
#[derive(Default)]
pub struct ExplorerState {
    dir: PathBuf,
    entries: Vec<ExplorerEntry>,
    loaded_dir: Option<PathBuf>,
    back: Vec<PathBuf>,
    fwd: Vec<PathBuf>,
    selected: Option<usize>,
    multi: HashSet<PathBuf>,
    anchor: Option<usize>,
    error: Option<String>,
    show_hidden: bool,
    sort_key: ExplorerSortKey,
    sort_asc: bool,
    view_mode: ExplorerViewMode,
    type_filter: ExplorerTypeFilter,
    filter: String,
    last_filter: String,
    group_by_kind: bool,
    focus: ListFocus,
    marquee: crate::ui::marquee::Marquee,
    search_rx: Option<Receiver<Vec<ExplorerEntry>>>,
    search_token: Option<CancellationToken>,
    searching: bool,
    is_recursive_search: bool,
    search_typed_at: Option<Instant>,
    search_pending: bool,
    search_checked: HashSet<PathBuf>,
    listing: Option<(PathBuf, u64)>,
}

/// (source, was a folder, final path or error)
pub type DualMoveResult = (PathBuf, bool, Result<PathBuf, String>);

#[derive(Default)]
pub struct DualState {
    store: [ExplorerState; 3],
    /// Slot whose state is in the `explorer_*` fields right now.
    pub(crate) live: usize,
    /// Pane last clicked (0 left, 1 right). Sidebar places and the preview act on it.
    pub active: usize,
    /// Starting folders have been chosen.
    pub started: bool,
    pub rx: Option<Receiver<Vec<DualMoveResult>>>,
    pub progress: Arc<Mutex<(usize, usize, String)>>,
    /// Sources of the running move, to report on if the worker dies.
    pub running: Vec<(PathBuf, bool)>,
    /// Items the last move did not move, with the reason. Shown until dismissed.
    pub failures: Vec<(PathBuf, String)>,
    /// Set by the Cancel button: the running move stops before its next item.
    pub cancel: Arc<std::sync::atomic::AtomicBool>,
}

/// Shown when another move or extract is attempted while a pane move runs, and the reverse.
pub(crate) const MOVER_BUSY: &str = "Another move is still running. Try again when it finishes.";

fn file_name_of(p: &Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

impl SortwiseApp {
    pub fn dual_moving(&self) -> bool {
        self.dual.rx.is_some()
    }

    /// Any background job that moves or creates files.
    fn mover_busy(&self) -> bool {
        self.dual_moving()
            || self.movable_moving
            || self.explorer_queue_submitting
            || self.archive_files_moving
            || self.extract_rx.is_some()
    }

    fn swap_explorer(&mut self, other: &mut ExplorerState) {
        use std::mem::swap;
        swap(&mut self.explorer_dir, &mut other.dir);
        swap(&mut self.explorer_entries, &mut other.entries);
        swap(&mut self.explorer_loaded_dir, &mut other.loaded_dir);
        swap(&mut self.explorer_back, &mut other.back);
        swap(&mut self.explorer_fwd, &mut other.fwd);
        swap(&mut self.explorer_selected, &mut other.selected);
        swap(&mut self.explorer_multi, &mut other.multi);
        swap(&mut self.explorer_anchor, &mut other.anchor);
        swap(&mut self.explorer_error, &mut other.error);
        swap(&mut self.explorer_show_hidden, &mut other.show_hidden);
        swap(&mut self.explorer_sort_key, &mut other.sort_key);
        swap(&mut self.explorer_sort_asc, &mut other.sort_asc);
        swap(&mut self.explorer_view_mode, &mut other.view_mode);
        swap(&mut self.explorer_type_filter, &mut other.type_filter);
        swap(&mut self.explorer_filter, &mut other.filter);
        swap(&mut self.explorer_last_filter, &mut other.last_filter);
        swap(&mut self.explorer_group_by_kind, &mut other.group_by_kind);
        swap(&mut self.explorer_focus, &mut other.focus);
        swap(&mut self.explorer_marquee, &mut other.marquee);
        swap(&mut self.explorer_search_rx, &mut other.search_rx);
        swap(&mut self.explorer_search_token, &mut other.search_token);
        swap(&mut self.explorer_searching, &mut other.searching);
        swap(&mut self.explorer_is_recursive_search, &mut other.is_recursive_search);
        swap(&mut self.explorer_search_typed_at, &mut other.search_typed_at);
        swap(&mut self.explorer_search_pending, &mut other.search_pending);
        swap(&mut self.explorer_search_checked, &mut other.search_checked);
        swap(&mut self.explorer_listing, &mut other.listing);
    }

    fn swap_slot(&mut self, slot: usize) {
        let mut state = std::mem::take(&mut self.dual.store[slot]);
        self.swap_explorer(&mut state);
        self.dual.store[slot] = state;
    }

    /// Put `slot`'s state into the `explorer_*` fields, keeping the current one aside.
    pub(crate) fn bring_live(&mut self, slot: usize) {
        let live = self.dual.live;
        if slot != live {
            self.swap_slot(live);
            self.swap_slot(slot);
            self.dual.live = slot;
        }
    }

    /// Run `f` with pane `side` (0 left, 1 right) as the Explorer state.
    pub(crate) fn with_pane<R>(&mut self, side: usize, f: impl FnOnce(&mut Self) -> R) -> R {
        let before = self.dual.live;
        self.bring_live(side + 1);
        let out = f(self);
        self.bring_live(before);
        out
    }

    /// Choose the starting folders once (left: Explorer folder, right: home).
    pub fn dual_ensure_loaded(&mut self) {
        if !self.dual.started {
            self.dual.started = true;
            self.bring_live(0);
            let home = dirs::home_dir().unwrap_or_else(|| PathBuf::from("/"));
            for (slot, dir) in [(1, self.explorer_dir.clone()), (2, home)] {
                self.dual.store[slot] = ExplorerState {
                    dir,
                    show_hidden: self.explorer_show_hidden,
                    sort_key: self.explorer_sort_key,
                    sort_asc: self.explorer_sort_asc,
                    view_mode: self.explorer_view_mode,
                    ..ExplorerState::default()
                };
            }
        }
        for side in 0..2 {
            self.with_pane(side, |app| app.explorer_ensure_loaded());
        }
    }

    pub fn dual_dir(&mut self, side: usize) -> PathBuf {
        self.with_pane(side, |app| app.explorer_dir.clone())
    }

    /// Ticked paths of a pane, in listing order. Rows hidden by a filter are left out.
    pub fn dual_ticked(&mut self, side: usize) -> Vec<PathBuf> {
        self.with_pane(side, |app| {
            let ticks = if app.explorer_is_recursive_search {
                &app.explorer_search_checked
            } else {
                &app.explorer_multi
            };
            crate::ui::explorer_panel::visible_indices(app)
                .into_iter()
                .map(|i| &app.explorer_entries[i].path)
                .filter(|p| ticks.contains(*p))
                .cloned()
                .collect()
        })
    }

    #[cfg(test)]
    pub fn dual_reload(&mut self, side: usize) {
        self.with_pane(side, |app| app.explorer_reload());
    }

    pub fn dual_navigate(&mut self, side: usize, dir: PathBuf) {
        self.with_pane(side, |app| {
            app.explorer_navigate(dir);
            app.explorer_ensure_loaded();
        });
    }

    #[cfg(test)]
    pub fn dual_back(&mut self, side: usize) {
        self.with_pane(side, |app| {
            app.explorer_go_back();
            app.explorer_ensure_loaded();
        });
    }

    #[cfg(test)]
    pub fn dual_up(&mut self, side: usize) {
        self.with_pane(side, |app| {
            app.explorer_go_up();
            app.explorer_ensure_loaded();
        });
    }

    pub fn dual_toggle(&mut self, side: usize, idx: usize, range: bool) {
        self.with_pane(side, |app| crate::ui::explorer_panel::select_click(app, idx, range));
    }

    pub fn dual_check_all(&mut self, side: usize, on: bool) {
        self.with_pane(side, |app| {
            let visible: HashSet<PathBuf> = if on {
                crate::ui::explorer_panel::visible_indices(app)
                    .into_iter()
                    .map(|i| app.explorer_entries[i].path.clone())
                    .collect()
            } else {
                HashSet::new()
            };
            if app.explorer_is_recursive_search {
                app.explorer_search_checked = visible;
            } else {
                app.explorer_multi = visible;
            }
        });
    }

    /// Create "Untitled Folder" in one pane.
    pub fn dual_new_folder(&mut self, side: usize) {
        self.with_pane(side, |app| app.explorer_new_folder());
        // The other pane may show the same folder.
        let before = self.dual.live;
        let other = 2 - side;
        self.bring_live(other);
        self.explorer_loaded_dir = None;
        self.bring_live(before);
    }

    /// Files changed on disk: every listing not showing search results is read again.
    pub(crate) fn dual_invalidate(&mut self) {
        let before = self.dual.live;
        for slot in 0..3 {
            self.bring_live(slot);
            // A listing started before this change would be stale: discard it.
            self.explorer_listing = None;
            if !self.explorer_is_recursive_search {
                self.explorer_loaded_dir = None;
            }
        }
        self.bring_live(before);
    }

    /// Drop a moved path from every listing and its ticks.
    pub(crate) fn dual_forget(&mut self, path: &Path, was_dir: bool) {
        let before = self.dual.live;
        for slot in 0..3 {
            self.bring_live(slot);
            self.forget_moved_path(path, was_dir);
            self.explorer_multi.remove(path);
            self.explorer_search_checked.remove(path);
        }
        self.bring_live(before);
    }

    /// After files changed: leave folders that are gone and re-list everything.
    fn dual_refresh_listings(&mut self) {
        let before = self.dual.live;
        for slot in 0..3 {
            self.bring_live(slot);
            let existing = self.explorer_dir.ancestors().find(|a| a.is_dir()).map(Path::to_path_buf);
            if let Some(dir) = existing.filter(|d| *d != self.explorer_dir) {
                self.explorer_dir = dir;
                self.explorer_multi.clear();
            }
        }
        self.bring_live(before);
        self.dual_invalidate();
        if self.dual.started {
            self.dual_ensure_loaded();
        }
    }

    /// Move the ticked items of pane `from` into the folder shown by the other pane.
    pub fn dual_start_move(&mut self, from: usize) {
        if self.mover_busy() {
            self.explorer_status = Some(MOVER_BUSY.into());
            return;
        }
        let sources = self.dual_ticked(from);
        if sources.is_empty() {
            return;
        }
        let dest = self.dual_dir(1 - from);
        let staged: Vec<PathBuf> = self
            .explorer_queues
            .iter()
            .flat_map(|q| q.items.iter().cloned())
            .chain(self.movable_items.iter().map(|m| m.path.clone()))
            .collect();
        let targets: Vec<(String, PathBuf)> =
            self.explorer_queues.iter().map(|q| (q.name.clone(), q.target.clone())).collect();
        let plan = pane_move::plan(&sources, &dest, &staged, &targets);
        self.dual.failures = plan.blocked.into_iter().map(|(p, r)| (p, r.to_string())).collect();
        if plan.moves.is_empty() {
            self.explorer_status = Some(format!("Nothing moved · {} blocked", self.dual.failures.len()));
            return;
        }

        let jobs: Vec<(PathBuf, bool)> = plan.moves.into_iter().map(|p| {
            let is_dir = p.is_dir();
            (p, is_dir)
        }).collect();
        let total = jobs.len();
        self.dual.running = jobs.clone();
        if let Ok(mut p) = self.dual.progress.lock() {
            *p = (0, total, String::new());
        }
        let (tx, rx) = std::sync::mpsc::channel();
        self.dual.rx = Some(rx);
        let progress = Arc::clone(&self.dual.progress);
        let cancel = Arc::new(std::sync::atomic::AtomicBool::new(false));
        self.dual.cancel = Arc::clone(&cancel);
        std::thread::spawn(move || {
            let mut results = Vec::with_capacity(total);
            for (i, (path, was_dir)) in jobs.into_iter().enumerate() {
                if cancel.load(std::sync::atomic::Ordering::Relaxed) {
                    break;
                }
                if let Ok(mut p) = progress.lock() {
                    *p = (i, total, file_name_of(&path));
                }
                let moved = move_item(&path, &dest).map_err(|e| e.to_string());
                results.push((path, was_dir, moved));
            }
            let _ = tx.send(results);
        });
    }

    /// Collect a finished pane move. Items that did not move stay ticked.
    pub fn poll_dual_move(&mut self) {
        let Some(rx) = &self.dual.rx else {
            return;
        };
        let results = match rx.try_recv() {
            Ok(r) => r,
            Err(std::sync::mpsc::TryRecvError::Empty) => return,
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                self.dual.rx = None;
                for (path, was_dir) in std::mem::take(&mut self.dual.running) {
                    if path.symlink_metadata().is_ok() {
                        self.dual.failures.push((path, "not moved".into()));
                    } else {
                        self.dual_forget(&path, was_dir);
                    }
                }
                self.explorer_status = Some("Moving stopped unexpectedly. Check both folders.".into());
                self.dual_refresh_listings();
                return;
            }
        };
        self.dual.rx = None;
        self.dual.running.clear();
        let (mut moved, mut renamed) = (0usize, 0usize);
        for (path, was_dir, result) in results {
            match result {
                Ok(dest) => {
                    moved += 1;
                    if dest.file_name() != path.file_name() {
                        renamed += 1;
                    }
                    self.dual_forget(&path, was_dir);
                }
                Err(e) => self.dual.failures.push((path, e)),
            }
        }
        let mut status = format!("Moved {moved}");
        if renamed > 0 {
            status.push_str(&format!(" ({renamed} renamed)"));
        }
        if !self.dual.failures.is_empty() {
            status.push_str(&format!(" · {} not moved", self.dual.failures.len()));
        }
        self.explorer_status = Some(status);
        self.dual_refresh_listings();
    }
}
