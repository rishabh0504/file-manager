# Dual-Pane View + Safe Versioned Moves — Plan

Written for: engineers implementing this in Sortwise (egui/eframe 0.29, Rust).

Builds on [Handover.md](Handover.md) §2 safety rules and [Implementation-Plan.md](Implementation-Plan.md) working rules. Phase IDs (DP-1 …) are stable from this revision.

**Status:** DP-1 … DP-5 implemented. Later change (2026-11-29): each pane is now the full Explorer
(list, grid, folders, search, filter, thumbnails, preview, right-click menu, trash), swapped in through
`ExplorerState` in `src/app/dual.rs`. This replaces the small pane of §4 and the §1 non-goals about those
features. New folder is one click and creates `Untitled Folder`. · **Last updated:** 2026-11-29

---

## 1. Goals and non-goals

**Goals**
- A new view with two folder panes side by side, each browsable on its own.
- Multi-select with checkboxes in either pane; move the checked files and folders to the folder shown in the other pane.
- Create a new folder in either pane (the right pane is the required one).
- A name that already exists at the destination is never overwritten. The incoming item is saved as `_v2`, then `_v3`, …

**Non-goals**
- Copy between panes, drag and drop.
- Preview, thumbnails, search, grid view, staging, or trash inside the new view. The existing Explorer keeps all of these.
- Any change to dedupe, trash, or hard-link behavior.

---

## 2. Decisions (defaults chosen; redirect any)

| ID | Decision | Default |
|----|----------|---------|
| D1 | Collision naming (confirmed) | A suffix is added **only when a move finds the same name in the destination**; otherwise the name is unchanged. Numbering counts up like Windows: `name_v2.ext`, `name_v3.ext`; folders `Name_v2`. Applies to every move (dual pane, queue submit, Items, archive moves). Zip extract is not a move and keeps `Name_2`. An incoming `a_v2.mp4` that collides becomes `a_v2_v2.mp4` (suffixes are not parsed). |
| D2 | Where the view lives | New sidebar entry "Dual pane" (`AppMode::DualPane`). The existing Explorer is not modified. |
| D3 | Action | Move, never copy. Buttons "Move N →" and "← Move N". |
| D4 | Staged paths | Block a move that touches staging (see §5, DP-4). Never auto-unstage. |
| D5 | Confirmation | None for moves; status line plus failure list. Note: queue submit does ask today. |
| D6 | Starting folders | Left: current Explorer folder. Right: home. Not persisted. |

D4 uses the default (block).

---

## 3. What the code does today

| Fact | Where | Consequence for this plan |
|------|-------|---------------------------|
| Explorer state is flat on `SortwiseApp`, mixed with search, preview, staging, thumbnails | `src/app.rs`, `src/app/explorer.rs`, `src/ui/explorer_panel.rs` | Making it two-instance is a large refactor. Build a separate small pane instead. |
| Listing and sorting are inside `explorer_reload` / `explorer_sort_entries` | `src/app/explorer.rs` | Extract into pure functions both views use. |
| `unique_file_dest` yields `_1`, `_2`; `unique_dir_dest` yields `_2`, `_3` | `src/app/fs_ops.rs` | DP-1. |
| `fast_move` / `fast_move_dir` check "exists", then `rename`; on any rename error they use `cp` / `std::fs::copy` | `src/app/fs_ops.rs` | A file appearing between check and write can be overwritten. The cleanup `remove_file(dst)` after a failed copy can then delete it. |
| `move_into_dir` returns only `bool` and recreates a missing target folder | `src/app/fs_ops.rs` | Pane move needs the final name and error, and must not recreate a deleted destination. |
| `fs_ops` is in the binary crate | `src/main.rs` | Tests go in `src/app/tests.rs`, not `tests/`. |
| Queue targets are stored paths; submit calls `create_dir_all(target)` | `src/app/staging.rs` | Moving a target folder would make submit silently recreate it at the old path. |
| `forget_moved_path` clears stale entries, thumbnails, preview | `src/app/staging.rs` (private) | Make `pub(crate)` and reuse. |
| Background movers: queue submit, Items move, archive move, zip extract | `staging.rs`, `scan.rs`, `explorer.rs` | Pane move must not run at the same time as these. |
| No keyboard module; shortcuts window is in `src/ui/results_panel.rs` | — | No new shortcuts in this plan. |

---

## 4. Design

- `src/app/dual.rs`: `Pane { dir, entries, checked: HashSet<PathBuf>, anchor, error }` and `DualState { panes: [Pane; 2], rx, progress, failures }`. One field on `SortwiseApp`.
- `src/app/pane_move.rs`: pure move planning.
- `src/ui/dual_panel.rs`: one `pane_ui(side)` function drawn twice with `ui.columns(2)`, each under its own `push_id`.
- Shared with Explorer: `list_dir(dir, show_hidden)` and `sort_entries(..)`, extracted from `explorer.rs` with no behavior change. Hidden files follow the Explorer setting.
- Listing refreshes on navigate, after a move or new folder, and on a Refresh button. Never every frame.

---

## 5. Phases

One PR per phase. Each must pass: `cargo build --bin sortwise` (0 errors, 0 warnings), `cargo test`, `cargo clippy --all-targets`. DP-1 first; it stands alone.

### DP-1 — No-clobber move core and `_vN` names

**Files:** `src/app/fs_ops.rs`, `src/app/tests.rs`, `docs/Handover.md`.

**Naming**
- Original name first; suffix only if it is taken. `unique_file_dest`: `stem_v{n}.ext`, n from 2. Folder moves: `Name_v{n}`. Keep `OsStr` handling.
- Zip extract (`explorer.rs`) also calls `unique_dir_dest`. Leave that function's `_2` naming for extract and give folder moves their own `_v{n}` helper.

**No-clobber** (applies to all existing movers)
- Same volume (macOS): `renamex_np` with `RENAME_EXCL` (`libc` is already a dependency).
  - `EEXIST`: return an error. Do **not** fall through to the copy path.
  - `EXDEV`: use the cross-volume path.
  - `ENOTSUP` (volume lacks the flag): check then `rename`; document the remaining race.
  - Other errors: return them; do not attempt a copy.
- Cross volume: copy to a temporary name inside the destination folder (`.sortwise-partial-…`, created exclusively), publish with the exclusive rename, then remove the source. On failure delete only the temporary path.
- Do not use `cp -n`: if it skips an existing file and reports success, the source would then be deleted.
- Source removal fails after publish: report "copied, original not removed".
- Add `move_item(src, existing_dir) -> Result<PathBuf, MoveError>`: picks the unique name, retries with the next name on `EEXIST`, never creates `existing_dir`. `move_into_dir` becomes a wrapper that keeps its current behavior.

**Tests**
- Update expectations in `src/app/tests.rs` (naming, queue and Items collision, ignored cross-volume test). The zip extract expectation stays unchanged.
- A move with no collision keeps its original name.
- `a.mp4` → `a_v2.mp4` → `a_v3.mp4`; `README` → `README_v2`; `Album` → `Album_v2`; non-UTF-8 bytes kept.
- Publishing onto an existing file or empty folder fails and leaves both sides unchanged.
- Failed copy leaves no partial file and keeps the source.
- `cargo test --bin sortwise cross_volume -- --ignored` passes.

### DP-2 — Dual-pane view, browse only

- `AppMode::DualPane`: sidebar entry (`ui/shell.rs`), central panel and margin (`app/ui_loop.rs`), title and status bar matches (`shell.rs`, `status_bar.rs`).
- Extract `list_dir` and sort from `explorer.rs`.
- Each pane: up, back, breadcrumb or path, folder picker, refresh, list rows (name, size). Size column hides when narrow; window minimum is 640 px.
- Click a folder to enter it; double-click a file to open it in the default app.
- Unreadable or deleted folder: error shown in that pane only.
- Snapshot screen `--snapshot out.png dual`; check at 1280x800 and 640x480.

**Tests:** navigating one pane leaves the other unchanged; existing Explorer tests pass unmodified.

### DP-3 — Checkboxes and new folder

- Checkbox per row (files and folders), header checkbox for all rows, Shift-click for a range, count in the pane footer.
- Checked set clears on navigate; refresh drops paths that no longer exist.
- "New folder" in each pane with a name field (default `New Folder`). Reject empty names, `.`, `..`, and path separators. If the name is taken, number it as Windows and the current Explorer do (`New Folder 2`, `New Folder 3`), using `create_dir` so nothing existing is reused. Show the final name.

**Tests:** toggle, select-all, range; folder is created in the chosen pane only; existing name gets the next number and the old folder is untouched; `../x` is rejected.

### DP-4 — Move between panes

**Plan (pure).** Input: checked paths, destination folder, staged paths, queue targets. Output: `moves` and `blocked(path, reason)`. Compare **canonicalized** paths, so symlinked or differently-cased routes cannot bypass a check.

| Reason | Rule |
|--------|------|
| `SameDir` | Item's parent is the destination. |
| `IntoSelf` | Destination is the folder itself or inside it. |
| `Staged` | A queued or Items path equals, contains, or is inside the source. |
| `QueueTarget` | Source is, or contains, a queue's target folder. |
| `Unsupported` | Symlink or other non-file, non-folder (current movers refuse these). |
| `Missing` | Source or destination no longer exists. |

**Execute**
- Worker thread, progress as in `start_movable_move`; one `move_item` per entry.
- `poll_dual_move` handles `Disconnected`: re-check which sources still exist, report, unblock.
- Refuse to start while any other mover or extract runs, and disable those while this runs.
- Moved items: `forget_moved_path`. Failed and blocked items stay checked.
- Reload both panes and set `explorer_loaded_dir = None`. If a pane or Explorer folder was itself moved, go to its nearest existing parent.
- Status: "Moved 5 (2 renamed) · 1 blocked". Failures listed with reasons until dismissed.
- Duplicate results may now be stale; the existing `stale_duplicates` guard covers trash. No change.

**Tests**
- Every blocked reason, including a symlinked route into the source folder.
- Temporary directories: exact set of moved paths and final names; collision keeps both files with original bytes.
- Staging and queue contents are unchanged by any pane move.
- A move is refused while another mover is busy.

### DP-5 — Docs and manual pass

- Handover §1 step 3 and §2.1 (`_v2` naming), §4 (`dual` snapshot), §5 (new files); `docs/Features.md`.
- Manual on macOS with real folders, including one move to an external drive: check several, move, collision gives `_v2`, new folder on the right, staged item blocked.

---

## 6. Risks

| Risk | Mitigation |
|------|-----------|
| DP-1 changes the move path every feature uses | Separate first PR; destination-set tests; cross-volume test. |
| Volume without exclusive rename | Narrow documented race; unique name still chosen first. |
| App quit or crash during a cross-volume move | Source is intact; a hidden `.sortwise-partial-…` item may remain in the destination. |
| Two listings drift apart from Explorer behavior | Shared `list_dir` and sort. |
| Very large folders freeze a pane (listing is synchronous, as in Explorer) | Virtualize rows with `show_rows`; background listing only if measured as a problem. |
