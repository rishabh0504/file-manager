# Folder Previews — Plan (rev 2)

Written for: engineers implementing this in Sortwise (egui/eframe 0.29, Rust).

Goal: a folder still looks like a folder, and shows what is inside it: thumbnails peeking out of the folder, plus a count by kind. Applies to Explorer Grid and Folders views, the Folder Contents modal, and both Dual pane panes.

**Status:** FP-1 … FP-5 implemented. Later change: at most 2 thumbnails (not 3), and larger tiles. Section 3 describes the code before this change. Not yet done: manual pass on real folders (permission prompts, cloud-only files, dark theme). · **Last updated:** 2026-11-29

---

## 1. What the user sees

```text
 Photos and videos             Documents only               Empty
  ____                          ____                         ____
 |    |___________             |    |___________            |    |___________
 |  [img][img][▶vid]|          |                |           |                |
 | ________________ |          | ______________ |           | ______________ |
 ||                ||          ||              ||           ||              ||
 || img 12 · vid 3 ||          ||  [doc glyph] ||           ||              ||
 ||________________||          ||___doc 8______||           ||____Empty_____||
```

Three layers, back to front:

1. **Back panel with tab** — always drawn, so the tile reads as a folder.
2. **Sheets** — up to 2 thumbnails, side by side, sticking up out of the folder. Videos carry a small play badge.
3. **Front flap** — covers about the lower half of the sheets. Carries the kind summary.

| Folder holds | Sheets | Flap |
|---|---|---|
| Images or videos (with or without other files) | Up to 2 thumbnails | The two largest counts, e.g. `img 12 · vid 3` |
| No images or videos, but other files | None | Glyph and count of the largest kind (document, audio, archive, other) |
| Only subfolders | None | Folder glyph and count |
| Nothing | None | `Empty` |
| Not scanned yet, or unreadable | None | Blank (plain folder) |

Hovering shows the full breakdown (all kinds, with counts). Labels in the sketch are placeholders for the app's icon glyphs.

---

## 2. Decisions (defaults chosen; redirect any)

| ID | Decision | Default |
|----|----------|---------|
| D-F1 | Which files are previewed | Direct child images and videos, lowest name first, case-insensitive. Does not follow the user's sort key, so previews stay stable. |
| D-F2 | How many | Up to 2. Up to 6 candidates are kept so a file that fails to decode is replaced by the next. |
| D-F3 | Skipped entries | Dotfiles, everything `is_system_entry` rejects, symlinks. |
| D-F4 | Nested media | Not searched. A folder of folders shows the subfolder count. |
| D-F5 | Package folders (`.app`, `.photoslibrary`, `.bundle`, `.framework`) | Not scanned; plain folder. |
| D-F6 | Cloud files not downloaded (macOS dataless flag) | Counted, never previewed, so browsing does not trigger downloads. |
| D-F7 | HEIC | Preview via the macOS `sips` tool (FP-4). No new crate. |
| D-F8 | Default state | On, with a Settings toggle. |
| D-F9 | 16 px list-row icon | Unchanged. |

---

## 3. What the code does today

| Fact | Where | Consequence |
|------|-------|-------------|
| Grid tiles and modal cards call `draw_preview_or_icon`; folders fall through to `draw_sky_blue_icon` at a fixed 40 px. | `src/ui/explorer_panel.rs:3412`, `:3330` | One change covers the grid and the modal. Preview areas are about `tile_w`×105 (grid) and 142×109 (modal). |
| The Folders view draws its own card with a 22 pt glyph. | `src/ui/folder_explorer_panel.rs:114` | Needs its own change. The 145×125 card has no room for the art: raise the height to about 165. |
| Only `png jpg jpeg gif webp` can be decoded. `category()` also calls `heic bmp tiff` images. | `src/ui/preview.rs:132`, `Cargo.toml:48`, `src/ui/explorer_panel.rs:3266` | HEIC photos (iPhone) get no thumbnail today, except when an EXIF preview happens to be readable. Without FP-4, HEIC folders show no sheets. |
| Video frame is taken at 0.5 s with ffmpeg. | `src/ui/explorer_panel.rs:3601` | Very short clips or a missing ffmpeg fail. Covered by the D-F2 spare candidates. |
| `request_thumbnail` marks a path as loading before `try_send` on a 64-slot queue and ignores failure. | `src/ui/explorer_panel.rs:3519` | **Existing bug:** a dropped request is not retried until the next listing reload. Three requests per folder makes this likely. |
| `explorer_reload` bumps `navigation_epoch` and clears `thumbnail_loading`. | `src/app/explorer.rs:381` | Queued thumbnail requests are dropped and re-requested on the next draw. Folder scans must not use this epoch, because in Dual pane one pane's reload would cancel the other's. |
| The thumbnail cache holds 1,000; eviction removes 100 arbitrary keys. | `src/app/ui_loop.rs:58-66` | A visible thumbnail can be evicted and decoded again. |
| A folder entry's `modified` is its own mtime, in both the Explorer listing and the modal listing. | `src/app/explorer.rs:536`, `src/app/preview.rs:84` | Cache stamp with no extra `stat`. |

---

## 4. Design

**New module `src/app/folder_preview.rs`** (data and worker):

```text
struct FolderSummary {
    samples: Vec<PathBuf>,   // up to 6 media files, lowest names
    images, videos, audio, documents, archives, other, folders: u32,
    truncated: bool,         // scan cap hit
}
pub(crate) fn scan_folder(dir: &Path) -> io::Result<FolderSummary>
```

- Uses `DirEntry::file_name` and `file_type`. Reads metadata only for the chosen samples (dataless check, D-F6).
- Stops at 10,000 entries and sets `truncated`; counts then show as `10,000+`.
- Move the extension-to-kind match out of the UI `category()` function so the scan and the Explorer agree.

**State on `SortwiseApp`**, keyed by folder path, so both panes and the modal share it and `swap_explorer` does not change:

```text
folder_previews: HashMap<PathBuf, Slot { stamp, summary: Option<FolderSummary>, pending: bool, last_drawn: u64 }>
```

**Flow**

1. A folder tile is drawn. If its slot is missing or its stamp differs from the entry's `modified`, send a scan request. Keep drawing the old summary while the new one is pending, to avoid flicker.
2. One dedicated worker runs `scan_folder`. A full queue leaves the slot not pending, so the next frame retries.
3. `ui_loop` stores the result.
4. The draw requests thumbnails for the first 3 samples that are not in `thumbnail_failed`, through the existing `request_thumbnail`.
5. Only drawn (visible) tiles request anything.

**New module `src/ui/folder_art.rs`** (drawing only):

```text
pub(crate) fn folder_art(ui, size, summary: Option<&FolderSummary>, thumbs: &[&TextureHandle]) -> Response
```

- One function for all three call sites. Painter only; sheets are center-cropped with UV coordinates so portrait and landscape both fill their sheet.
- Colors come from `style::pal()`, so light and dark both work.
- Folder name, date, QUEUED badge, tick box and focus outline stay outside the art, unchanged.
- Allocates no click sense of its own, so click, double-click, context menu and rectangle selection behave as now.

---

## 5. Phases

Each phase passes `cargo build --bin sortwise` (0 warnings), `cargo test --no-fail-fast` and `cargo clippy --all-targets`.

| Phase | Work | Verified by |
|---|---|---|
| **FP-1** Scan | `folder_preview.rs`: `scan_folder`, shared kind matching. | Unit tests: name order and case; counts per kind; dotfiles, system entries and symlinks skipped; packages not scanned; empty; folders only; missing directory returns `Err`; scan cap. |
| **FP-2** Folder look | `folder_art.rs`, used by `draw_preview_or_icon` (folders, large sizes only) and `folder_tile_ui`; scan worker and slots; flap summary and hover. No thumbnails yet. | Headless test: slot fills and a changed stamp rescans. Snapshots of `explorer`, `folder`, `dual-grid` at 1280×800 and 640×480. Existing rectangle-selection test still passes after the card height change. |
| **FP-3** Sheets | Thumbnails inside the folder. Fix `request_thumbnail` (unmark on failed send). Evict least-recently-drawn thumbnails; cap folder slots at 2,000. | Tests: full queue is retried; failed sample is replaced by the next; eviction never removes an entry drawn this frame. Snapshot with a fixture folder of images and videos. |
| **FP-4** HEIC | Decode `heic`/`heif` by running `sips` to a temporary JPEG (unique name, removed afterwards), arguments passed as a list, macOS only. Also fixes HEIC file tiles. | Test with a HEIC fixture on macOS; failure falls back to the next sample. |
| **FP-5** Toggle and docs | "Folder previews" setting in `src/settings.rs`; `docs/Features.md`, `docs/Handover.md`. | Off means no scans and a plain folder. |

FP-2 is the first point where the look can be judged.

---

## 6. Risks

| Risk | Mitigation |
|------|-----------|
| macOS asks for permission when a preview reads Desktop, Documents or Downloads while the user is only viewing the home folder | Expected once per folder. A denied folder shows as plain. Check during the manual pass; if disruptive, skip those three until opened. |
| A slow or disconnected network drive blocks the single scan worker | Tiles stay plain; the UI is unaffected. Add a second worker only if measured. |
| Large folders make scanning slow | Dirent-only reads, 10,000 cap, results cached by mtime, visible tiles only. |
| Many video folders cause many ffmpeg runs | Existing worker pool (2–4 threads) bounds concurrency. |
| Thumbnail memory: up to 256 KB each, 1,000 cached | Cap unchanged; least-recently-drawn eviction. |
| Folder art unreadable at small tile widths (96 px minimum) | Below 120 px draw 2 sheets and one count. Check in snapshots. |
| Editing a file in place does not change the folder mtime | The preview can be stale until restart, as file thumbnails already can. |
