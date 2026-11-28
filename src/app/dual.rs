//! Dual-pane view: two folder listings side by side and moves between them.
use super::*;
use super::pane_move;

#[derive(Default)]
pub struct Pane {
    pub dir: PathBuf,
    pub back: Vec<PathBuf>,
    pub entries: Vec<ExplorerEntry>,
    /// Ticked rows. Cleared on navigation.
    pub checked: HashSet<PathBuf>,
    /// Row where the last tick landed; Shift-click selects from here.
    pub anchor: Option<usize>,
    pub error: Option<String>,
    pub loaded: bool,
    pub new_folder_name: String,
}

impl Pane {
    /// Ticked paths in listing order.
    pub fn checked_paths(&self) -> Vec<PathBuf> {
        self.entries.iter().filter(|e| self.checked.contains(&e.path)).map(|e| e.path.clone()).collect()
    }
}

/// (source, was a folder, final path or error)
pub type DualMoveResult = (PathBuf, bool, Result<PathBuf, String>);

#[derive(Default)]
pub struct DualState {
    pub panes: [Pane; 2],
    /// Starting folders have been chosen.
    pub started: bool,
    pub rx: Option<Receiver<Vec<DualMoveResult>>>,
    pub progress: Arc<Mutex<(usize, usize, String)>>,
    /// Sources of the running move, to report on if the worker dies.
    pub running: Vec<(PathBuf, bool)>,
    /// Items the last move did not move, with the reason. Shown until dismissed.
    pub failures: Vec<(PathBuf, String)>,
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

    /// Choose the starting folders once (left: Explorer folder, right: home) and list stale panes.
    pub fn dual_ensure_loaded(&mut self) {
        if !self.dual.started {
            self.dual.started = true;
            self.dual.panes[0].dir = self.explorer_dir.clone();
            self.dual.panes[1].dir = dirs::home_dir().unwrap_or_else(|| PathBuf::from("/"));
        }
        for side in 0..2 {
            if !self.dual.panes[side].loaded {
                self.dual_reload(side);
            }
        }
    }

    pub fn dual_reload(&mut self, side: usize) {
        let show_hidden = self.explorer_show_hidden;
        let pane = &mut self.dual.panes[side];
        match list_dir(&pane.dir, show_hidden) {
            Ok(mut entries) => {
                sort_entries(&mut entries, ExplorerSortKey::Name, true);
                pane.entries = entries;
                pane.error = None;
            }
            Err(e) => {
                pane.entries.clear();
                pane.error = Some(e.to_string());
            }
        }
        let present: HashSet<&PathBuf> = pane.entries.iter().map(|e| &e.path).collect();
        pane.checked.retain(|p| present.contains(p));
        pane.anchor = None;
        pane.loaded = true;
    }

    fn dual_show(&mut self, side: usize, dir: PathBuf) {
        let pane = &mut self.dual.panes[side];
        pane.dir = dir;
        pane.checked.clear();
        self.dual_reload(side);
    }

    pub fn dual_navigate(&mut self, side: usize, dir: PathBuf) {
        let pane = &mut self.dual.panes[side];
        if pane.dir != dir {
            pane.back.push(pane.dir.clone());
            self.dual_show(side, dir);
        }
    }

    pub fn dual_back(&mut self, side: usize) {
        if let Some(prev) = self.dual.panes[side].back.pop() {
            self.dual_show(side, prev);
        }
    }

    pub fn dual_up(&mut self, side: usize) {
        if let Some(parent) = self.dual.panes[side].dir.parent().map(Path::to_path_buf) {
            self.dual_navigate(side, parent);
        }
    }

    /// Tick or untick one row; with `range`, tick everything from the last ticked row to this one.
    pub fn dual_toggle(&mut self, side: usize, idx: usize, range: bool) {
        let pane = &mut self.dual.panes[side];
        if idx >= pane.entries.len() {
            return;
        }
        match pane.anchor.filter(|&a| range && a < pane.entries.len()) {
            Some(a) => {
                for e in &pane.entries[a.min(idx)..=a.max(idx)] {
                    pane.checked.insert(e.path.clone());
                }
            }
            None => {
                let path = pane.entries[idx].path.clone();
                if !pane.checked.remove(&path) {
                    pane.checked.insert(path);
                }
                pane.anchor = Some(idx);
            }
        }
    }

    pub fn dual_check_all(&mut self, side: usize, on: bool) {
        let pane = &mut self.dual.panes[side];
        pane.checked.clear();
        if on {
            pane.checked.extend(pane.entries.iter().map(|e| e.path.clone()));
        }
    }

    /// Create a folder in one pane. A taken name gets the next number (`New Folder 2`).
    pub fn dual_new_folder(&mut self, side: usize) {
        let typed = self.dual.panes[side].new_folder_name.trim().to_string();
        let name = if typed.is_empty() { "New Folder".to_string() } else { typed };
        if name == "." || name == ".." || name.chars().any(std::path::is_separator) {
            self.explorer_status = Some(format!("“{name}” is not a valid folder name."));
            return;
        }
        let dir = self.dual.panes[side].dir.clone();
        let mut target = dir.join(&name);
        let mut n = 2u32;
        // `create_dir` fails on anything that exists, so nothing is ever reused.
        let result = loop {
            match std::fs::create_dir(&target) {
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                    target = dir.join(format!("{name} {n}"));
                    n += 1;
                }
                other => break other,
            }
        };
        match result {
            Ok(()) => {
                self.explorer_status = Some(format!("Created “{}”.", file_name_of(&target)));
                self.dual.panes[side].new_folder_name.clear();
                self.dual_refresh_listings();
            }
            Err(e) => self.explorer_status = Some(format!("Could not create folder: {e}")),
        }
    }

    /// After files changed: leave folders that are gone, re-list both panes and the Explorer.
    fn dual_refresh_listings(&mut self) {
        fn existing(dir: &Path) -> PathBuf {
            dir.ancestors().find(|a| a.is_dir()).unwrap_or(Path::new("/")).to_path_buf()
        }
        for side in 0..2 {
            let dir = existing(&self.dual.panes[side].dir);
            if dir != self.dual.panes[side].dir {
                self.dual.panes[side].dir = dir;
                self.dual.panes[side].checked.clear();
            }
            self.dual_reload(side);
        }
        self.explorer_dir = existing(&self.explorer_dir);
        // Search results already dropped the moved items; a re-list would replace them.
        if !self.explorer_is_recursive_search {
            self.explorer_loaded_dir = None;
        }
    }

    /// Move the ticked items of pane `from` into the folder shown by the other pane.
    pub fn dual_start_move(&mut self, from: usize) {
        if self.mover_busy() {
            self.explorer_status = Some(MOVER_BUSY.into());
            return;
        }
        let sources = self.dual.panes[from].checked_paths();
        if sources.is_empty() {
            return;
        }
        let dest = self.dual.panes[1 - from].dir.clone();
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
        std::thread::spawn(move || {
            let mut results = Vec::with_capacity(total);
            for (i, (path, was_dir)) in jobs.into_iter().enumerate() {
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
                        self.forget_moved_path(&path, was_dir);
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
                    self.forget_moved_path(&path, was_dir);
                    for pane in &mut self.dual.panes {
                        pane.checked.remove(&path);
                    }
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
