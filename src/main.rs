mod app;
mod ui;

use app::SortwiseApp;
use eframe::egui;
use sortwise::types::{DuplicateGroup, FileEntrySnapshot, ScanResult, ScanStats};
use std::path::PathBuf;
use std::time::{Duration, Instant};

fn main() -> eframe::Result {
    // Headless frame-time probe for the results view (Implementation-Plan Phase 0).
    // Usage: sortwise --bench-ui [groups] [frames]
    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|a| a == "--bench-ui") {
        let groups = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(1_000_000);
        let frames = args.get(3).and_then(|s| s.parse().ok()).unwrap_or(300);
        bench_ui(groups, frames);
        return Ok(());
    }

    // Visual review aid: `--snapshot <out.png> [results|scan|explorer|staging|queues|empty|archives|compare|twins|dual|dual-grid|dual-player]`.
    let snapshot = args.iter().position(|a| a == "--snapshot").and_then(|i| {
        let path = PathBuf::from(args.get(i + 1)?);
        let screen = args.get(i + 2).cloned().unwrap_or_else(|| "results".into());
        Some((path, screen))
    });

    // Dark theme is opt-in for now (light is the default).
    ui::style::preset_dark(args.iter().any(|a| a == "--dark"));

    // Dev aid for snapshots: `--size WxH` overrides the default 960×720 window.
    let size = args
        .iter()
        .position(|a| a == "--size")
        .and_then(|i| args.get(i + 1))
        .and_then(|v| {
            let (w, h) = v.split_once('x')?;
            Some([w.parse::<f32>().ok()?, h.parse::<f32>().ok()?])
        })
        .unwrap_or([960.0, 720.0]);

    // Window and Dock icon: the Sortwise mark, bundled at build time. A decode failure falls back
    // to the default icon instead of stopping the app.
    let mut viewport = egui::ViewportBuilder::default()
        .with_inner_size(size)
        .with_min_inner_size([640.0, 480.0]);
    match eframe::icon_data::from_png_bytes(include_bytes!("../assets/sortwise-icon.png")) {
        Ok(icon) => viewport = viewport.with_icon(std::sync::Arc::new(icon)),
        Err(e) => eprintln!("Sortwise: window icon not loaded: {e}"),
    }

    let native_options = eframe::NativeOptions {
        viewport,
        // The embedded MPV player renders via egui_glow::CallbackFn which
        // requires an active OpenGL context — so we must use the Glow backend.
        #[cfg(feature = "mpv")]
        renderer: eframe::Renderer::Glow,
        ..Default::default()
    };

    eframe::run_native(
        "Sortwise",
        native_options,
        Box::new(|cc| {
            crate::ui::style::configure_app_style(&cc.egui_ctx);
            let mut app = SortwiseApp::default();
            let loaded = match sortwise::settings::settings_path() {
                Some(path) => sortwise::settings::load_from(&path),
                None => Ok(sortwise::settings::Settings::default()),
            };
            match loaded {
                Ok(s) => app.apply_settings(&s),
                Err(e) => app.apply_errors = Some(format!("Settings file could not be read; using defaults. {e}")),
            }
            app.saved_settings = app.current_settings();
            if let Some((path, screen)) = snapshot {
                prepare_screen(&mut app, &screen);
                app.snapshot = Some(app::SnapshotPlan { path, frames: 0, requested: false });
            }
            Ok(Box::new(app))
        }),
    )
}

/// Put the app on one named screen with sample data (used by `--snapshot`).
fn prepare_screen(app: &mut SortwiseApp, screen: &str) {
    match screen {
        "scan" => {
            app.mode = app::AppMode::Dedupe;
            app.view = app::AppView::Scan;
            app.roots = vec![PathBuf::from("/Users/Shared"), PathBuf::from("/Volumes/Backup")];
        }
        "explorer" => {
            app.mode = app::AppMode::Explorer;
        }
        "dual" | "dual-grid" | "dual-player" => {
            let _ = demo_result(4); // makes the demo files exist
            let photos = std::env::temp_dir().join("sfm_demo_library").join("Photos");
            app.mode = app::AppMode::DualPane;
            app.explorer_dir = photos.clone();
            if screen == "dual-grid" {
                app.explorer_view_mode = app::ExplorerViewMode::Grid;
            }
            app.dual_ensure_loaded();
            app.dual_navigate(1, photos.clone());
            app.dual_toggle(0, 1, false);
            app.dual_toggle(0, 3, true);
            if screen == "dual-player" {
                app.dual.active = 1;
                app.bring_live(2);
                app.explorer_open_preview(photos.join("IMG_1001.jpg"));
            }
        }
        "files" => {
            let _ = demo_result(4); // makes the demo files exist
            app.mode = app::AppMode::AllFiles;
            app.view = app::AppView::Scan;
            app.files_view_dir = Some(std::env::temp_dir().join("sfm_demo_library"));
        }
        "staging" => {
            app.mode = app::AppMode::Explorer;
            let _ = demo_result(4); // makes the demo files exist
            let dir = std::env::temp_dir().join("sfm_demo_library").join("Photos");
            for i in 0..3 {
                app.toggle_movable(dir.join(format!("IMG_{:04}.jpg", 1000 + i)));
            }
            app.movable_queue_open = true;
        }
        "staging-sent" => {
            // Items tab with one queue made and one item already sent to it.
            app.mode = app::AppMode::Explorer;
            let _ = demo_result(4);
            let dir = std::env::temp_dir().join("sfm_demo_library").join("Photos");
            for i in 0..3 {
                app.toggle_movable(dir.join(format!("IMG_{:04}.jpg", 1000 + i)));
            }
            app.explorer_queues.push(app::FileQueue {
                name: "Sorted photos".into(),
                target: dir.clone(),
                items: vec![],
            });
            app.movable_items[0].target_queue = Some("Sorted photos".into());
            app.movable_queue_open = true;
        }
        "queues" => {
            app.mode = app::AppMode::Explorer;
            let _ = demo_result(4);
            let dir = std::env::temp_dir().join("sfm_demo_library").join("Photos");
            app.explorer_queues.push(app::FileQueue {
                name: "Sorted photos".into(),
                target: dir.clone(),
                items: vec![dir.join("IMG_1000.jpg"), dir.join("IMG_1001.jpg")],
            });
            app.explorer_active_queue = Some(0);
            app.explorer_queue_view_open = true;
        }
        "empty" => {
            app.mode = app::AppMode::EmptyFolders;
            app.view = app::AppView::Results;
            let root = demo_library_root();
            app.empty_folders_results = ["Photos/2019/Trip", "Downloads/old/unused", "Documents/Drafts"]
                .iter()
                .map(|rel| {
                    let dir = root.join(rel);
                    let _ = std::fs::create_dir_all(&dir);
                    dir
                })
                .collect();
            app.empty_folders_selected = app.empty_folders_results.iter().take(1).cloned().collect();
        }
        "archives" => {
            app.mode = app::AppMode::ArchiveFiles;
            app.view = app::AppView::Results;
            let root = demo_library_root();
            let dir = root.join("Downloads");
            let _ = std::fs::create_dir_all(&dir);
            app.archive_files_results = ["backup-2021.zip", "photos.tar.gz", "project.7z"]
                .iter()
                .map(|name| {
                    let path = dir.join(name);
                    let _ = std::fs::write(&path, b"demo archive");
                    path
                })
                .collect();
            app.archive_files_selected = app.archive_files_results.iter().take(2).cloned().collect();
        }
        "empty-scan" => {
            app.mode = app::AppMode::EmptyFolders;
            app.view = app::AppView::Scan;
            app.roots = vec![demo_library_root().join("Photos"), demo_library_root().join("Downloads")];
        }
        "archives-scan" => {
            app.mode = app::AppMode::ArchiveFiles;
            app.view = app::AppView::Scan;
            app.roots = vec![demo_library_root().join("Downloads")];
        }
        "compare" => {
            app.mode = app::AppMode::CompareSourceDest;
            app.view = app::AppView::Results;
            app.source_roots = vec![demo_library_root().join("Photos")];
            app.dest_roots = vec![demo_library_root().join("Downloads")];
            app.set_last_result(Some(demo_result(6)));
            app.results_selected_group = Some(0);
        }
        "compare-scan" => {
            app.mode = app::AppMode::CompareSourceDest;
            app.view = app::AppView::Scan;
            app.source_roots = vec![demo_library_root().join("Photos")];
            app.dest_roots = vec![demo_library_root().join("Downloads")];
        }
        "player" => {
            app.mode = app::AppMode::Explorer;
            let dir = demo_library_root().join("Photos");
            app.explorer_dir = dir.clone();
            app.explorer_ensure_loaded();
            app.explorer_open_preview(dir.join("IMG_1000.jpg"));
        }
        "explorer-extracted" => {
            app.mode = app::AppMode::Explorer;
            let dir = demo_library_root().join("Downloads");
            app.explorer_dir = dir.clone();
            app.extract_banner = Some(app::ExtractBanner {
                zip: dir.join("backup-2021.zip"),
                dest: dir.join("backup-2021"),
                dir,
            });
        }
        "explorer-grid" => {
            app.mode = app::AppMode::Explorer;
            let _ = demo_result(4);
            app.explorer_dir = demo_library_root().join("Photos");
            app.explorer_view_mode = app::ExplorerViewMode::Grid;
        }
        "explorer-select" => {
            app.mode = app::AppMode::Explorer;
            let _ = demo_result(4);
            let dir = demo_library_root().join("Photos");
            app.explorer_dir = dir.clone();
            app.explorer_multi.insert(dir.join("IMG_1000.jpg"));
            app.explorer_multi.insert(dir.join("IMG_1001.jpg"));
        }
        "twins" => {
            app.mode = app::AppMode::Dedupe;
            app.view = app::AppView::Results;
            let result = demo_result(6);
            app.folder_overlap = ui::folder_intelligence::compute_folder_overlap(&result);
            app.set_last_result(Some(result));
            app.dedupe_twins_modal_open = true;
        }
        "confirm" => {
            app.mode = app::AppMode::Dedupe;
            app.view = app::AppView::Results;
            let result = demo_result(6);
            let plan = sortwise::action_plan::for_apply(&result, sortwise::types::ActionMode::Delete);
            app.set_last_result(Some(result));
            app.pending_action = Some(app::PendingAction::Apply {
                mode: sortwise::types::ActionMode::Delete,
                plan,
            });
        }
        "shortcuts" => {
            app.mode = app::AppMode::Dedupe;
            app.view = app::AppView::Results;
            app.set_last_result(Some(demo_result(6)));
            app.shortcuts_open = true;
        }
        "errors" => {
            app.mode = app::AppMode::Dedupe;
            app.view = app::AppView::Results;
            let mut result = demo_result(6);
            result.error_log = vec![
                (PathBuf::from("/Volumes/Backup/Locked/secret.jpg"), "Permission denied".into()),
                (PathBuf::from("/Volumes/Backup/Old/broken.mov"), "Input/output error".into()),
            ];
            app.set_last_result(Some(result));
            app.show_error_log = true;
        }
        "tiles" | "tiles-grid" | "tiles-dual" => {
            let root = demo_tiles();
            app.mode = app::AppMode::Explorer;
            app.explorer_dir = root.clone();
            app.explorer_view_mode =
                if screen == "tiles" { app::ExplorerViewMode::Folders } else { app::ExplorerViewMode::Grid };
            if screen == "tiles-dual" {
                app.mode = app::AppMode::DualPane;
                app.dual_ensure_loaded();
                app.dual_navigate(1, root);
            }
        }
        "folder" => {
            app.mode = app::AppMode::Explorer;
            let _ = demo_result(4);
            app.folder_modal_open_dir(demo_library_root().join("Photos"));
        }
        _ => {
            app.mode = app::AppMode::Dedupe;
            app.view = app::AppView::Results;
            app.set_last_result(Some(demo_result(6)));
            app.results_selected_group = Some(0);
            app.results_selected_file_in_group = 0;
        }
    }
}

/// Folders with different contents, for the folder tile snapshots.
fn demo_tiles() -> PathBuf {
    let root = std::env::temp_dir().join("sfm_demo_tiles");
    for name in ["Holiday", "One photo", "Clips", "Papers", "Music", "Nested", "Empty"] {
        let _ = std::fs::create_dir_all(root.join(name));
    }
    let picture = |path: PathBuf, hue: u8| {
        let img = image::RgbImage::from_fn(320, 240, |x, y| {
            image::Rgb([hue, (y % 256) as u8, (x % 256) as u8])
        });
        let _ = img.save(path);
    };
    for (i, hue) in [30u8, 140, 230, 90].into_iter().enumerate() {
        picture(root.join("Holiday").join(format!("IMG_{i}.jpg")), hue);
    }
    picture(root.join("One photo").join("scan.png"), 200);
    picture(root.join("Clips").join("still.jpg"), 60);
    // A real video when ffmpeg is installed; without it the tile just shows the still.
    let _ = std::process::Command::new("ffmpeg")
        .args(["-loglevel", "error", "-y", "-f", "lavfi", "-i", "testsrc=size=320x240:rate=10", "-t", "2"])
        .arg(root.join("Clips").join("a_clip.mp4"))
        .status();
    for name in ["a.pdf", "b.docx", "c.txt"] {
        let _ = std::fs::write(root.join("Papers").join(name), b"demo");
    }
    for name in ["a.mp3", "b.flac"] {
        let _ = std::fs::write(root.join("Music").join(name), b"demo");
    }
    for name in ["2024", "2025"] {
        let _ = std::fs::create_dir_all(root.join("Nested").join(name));
    }
    root
}

/// Demo library with real JPEG files, so previews and thumbnails render in snapshots.
/// Two copies per group: one in "Photos" (kept, shorter path) and one in "Downloads".
fn demo_library_root() -> PathBuf {
    std::env::temp_dir().join("sfm_demo_library")
}

fn demo_result(groups: usize) -> ScanResult {
    let root = demo_library_root();
    let photos = root.join("Photos");
    let downloads = root.join("Downloads");
    let _ = std::fs::create_dir_all(&photos);
    let _ = std::fs::create_dir_all(&downloads);
    let mut duplicate_groups = Vec::new();
    for i in 0..groups {
        let img = image::RgbImage::from_fn(640, 480, |x, y| {
            let t = (x as f32 / 640.0 * 255.0) as u8;
            image::Rgb([t, ((y as f32 / 480.0) * 255.0) as u8, (i * 37 % 256) as u8])
        });
        let keep_path = photos.join(format!("IMG_{:04}.jpg", 1000 + i));
        let copy_path = downloads.join(format!("IMG_{:04}.jpg", 1000 + i));
        let _ = img.save(&keep_path);
        let _ = std::fs::copy(&keep_path, &copy_path);
        let size = std::fs::metadata(&keep_path).map(|m| m.len()).unwrap_or(0);
        duplicate_groups.push(DuplicateGroup {
            hash: format!("{i:064x}"),
            files: vec![
                FileEntrySnapshot { path: keep_path, size, score: 40, is_keep: true, root_index: 0 },
                FileEntrySnapshot { path: copy_path, size, score: 10, is_keep: false, root_index: 0 },
            ],
            total_wasted_bytes: size,
            keep_index: 0,
            keep_reason: "in your first-ranked folder".into(),
        });
    }
    let wasted: u64 = duplicate_groups.iter().map(|g| g.total_wasted_bytes).sum();
    ScanResult {
        stats: ScanStats {
            files_scanned: (groups * 2) as u64,
            files_skipped_error: 0,
            duplicate_groups: groups as u64,
            total_wasted_bytes: wasted,
            partial: false,
            hard_link_groups: 0,
        },
        duplicate_groups,
        hard_link_groups: vec![],
        error_log: vec![],
        folder_summaries: vec![],
        cross_folder_conflicts: vec![],
    }
}

/// Synthetic result: `groups` duplicate pairs, one keep file per group.
fn synthetic_result(groups: usize) -> ScanResult {
    let duplicate_groups: Vec<DuplicateGroup> = (0..groups)
        .map(|i| {
            let files = (0..2)
                .map(|j| FileEntrySnapshot {
                    path: PathBuf::from(format!("/data/photos/2019/IMG_{i:08}_{j}.jpg")),
                    size: 4_000_000,
                    score: 10 - j as i64,
                    is_keep: j == 0,
                    root_index: 0,
                })
                .collect();
            DuplicateGroup {
                keep_reason: "shallowest path".into(),
                hash: format!("{i:064x}"),
                files,
                total_wasted_bytes: 4_000_000,
                keep_index: 0,
            }
        })
        .collect();
    ScanResult {
        stats: ScanStats {
            files_scanned: (groups * 2) as u64,
            files_skipped_error: 0,
            duplicate_groups: groups as u64,
            total_wasted_bytes: (groups as u64) * 4_000_000,
            partial: false,
            hard_link_groups: 0,
        },
        duplicate_groups,
        hard_link_groups: vec![],
        error_log: vec![],
        folder_summaries: vec![],
        cross_folder_conflicts: vec![],
    }
}

/// Runs the results view headlessly and prints frame-time percentiles.
/// The first frames are dropped (font and texture warm-up).
fn bench_ui(groups: usize, frames: usize) {
    let mut app = SortwiseApp::default();
    app.mode = app::AppMode::Dedupe;
    app.view = app::AppView::Results;
    app.set_last_result(Some(synthetic_result(groups)));
    app.results_selected_group = Some(0);
    app.results_selected_file_in_group = 0;

    let ctx = egui::Context::default();
    crate::ui::style::configure_app_style(&ctx);

    let warmup = 10.min(frames);
    let mut times: Vec<Duration> = Vec::with_capacity(frames);
    for _ in 0..frames {
        let t = Instant::now();
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            egui::SidePanel::left("sidebar")
                .default_width(300.0)
                .show(ctx, |ui| crate::ui::results_dup_list_panel(&mut app, ui, ctx));
            egui::CentralPanel::default().show(ctx, |ui| crate::ui::results_main_panel(&mut app, ui, ctx));
        });
        times.push(t.elapsed());
    }

    let mut measured: Vec<f64> = times[warmup..].iter().map(|d| d.as_secs_f64() * 1000.0).collect();
    measured.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let pct = |p: f64| measured[((measured.len() - 1) as f64 * p).round() as usize];
    println!("groups={groups} frames={} (warmup dropped: {warmup})", measured.len());
    println!("frame_ms p50={:.2} p95={:.2} max={:.2}", pct(0.5), pct(0.95), pct(1.0));
}

#[cfg(test)]
#[allow(clippy::field_reassign_with_default)]
mod gui_tests {
    //! Headless UI tests: real egui frames with injected key events (no window needed).
    use super::*;
    use crate::app::{AppMode, AppView, PendingAction};
    use crate::ui::{confirm_pending_action, results_dup_list_panel, results_main_panel};
    use eframe::egui::{Event, Key, Modifiers, RawInput};

    fn new_app() -> SortwiseApp {
        let mut app = SortwiseApp::default();
        app.mode = AppMode::Dedupe;
        app.view = AppView::Results;
        app.set_last_result(Some(synthetic_result(3)));
        app.results_selected_group = Some(0);
        app.results_selected_file_in_group = 0;
        app
    }

    /// Run one egui frame with the results layout and the confirm dialog.
    fn frame(app: &mut SortwiseApp, ctx: &egui::Context, events: Vec<Event>, modifiers: Modifiers) {
        let input = RawInput { events, modifiers, ..Default::default() };
        let _ = ctx.run(input, |ctx| {
            egui::SidePanel::left("sidebar")
                .default_width(300.0)
                .show(ctx, |ui| results_dup_list_panel(app, ui, ctx));
            egui::CentralPanel::default().show(ctx, |ui| results_main_panel(app, ui, ctx));
            confirm_pending_action(app, ctx);
        });
    }

    #[test]
    fn extract_banner_stays_in_its_folder_and_dismisses_on_navigation() {
        use crate::app::ExtractBanner;
        let base = std::env::temp_dir().join(format!("sfm_banner_{}", std::process::id()));
        let here = base.join("here");
        let there = base.join("there");
        std::fs::create_dir_all(&here).unwrap();
        std::fs::create_dir_all(&there).unwrap();

        let mut app = SortwiseApp::default();
        app.mode = AppMode::Explorer;
        app.explorer_dir = here.clone();
        app.extract_banner = Some(ExtractBanner {
            zip: here.join("a.zip"),
            dest: here.join("a"),
            dir: here.clone(),
        });

        let ctx = egui::Context::default();
        let run = |app: &mut SortwiseApp| {
            let _ = ctx.run(RawInput::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| crate::ui::explorer_main_panel(app, ui));
            });
        };
        run(&mut app);
        assert!(app.extract_banner.is_some(), "banner stays while the folder is unchanged");

        app.explorer_navigate(there.clone());
        run(&mut app);
        assert!(app.extract_banner.is_none(), "navigating away dismisses the banner");

        let _ = std::fs::remove_dir_all(&base);
    }

    /// A folder tile scans its folder, asks for thumbnails and draws them inside the folder.
    #[test]
    fn folder_tiles_show_what_is_inside_in_every_view() {
        use crate::app::ExplorerViewMode as View;
        let base = std::env::temp_dir().join(format!("sfm_tiles_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let album = base.join("album");
        std::fs::create_dir_all(&album).unwrap();
        image::RgbImage::from_pixel(40, 30, image::Rgb([10, 200, 10])).save(album.join("a.png")).unwrap();
        std::fs::write(album.join("notes.txt"), b"x").unwrap();
        let picture = album.join("a.png");

        for (view, dual) in [(View::Grid, false), (View::Folders, false), (View::Grid, true)] {
            let mut app = SortwiseApp::default();
            app.mode = if dual { AppMode::DualPane } else { AppMode::Explorer };
            app.explorer_dir = base.clone();
            app.explorer_view_mode = view;
            if dual {
                app.dual_ensure_loaded();
                app.dual_navigate(0, base.clone());
            }
            let ctx = egui::Context::default();
            let draw = |app: &mut SortwiseApp| {
                app.folder_preview.poll();
                while let Ok(r) = app.thumbnail_response_rx.try_recv() {
                    app.thumbnail_loading.remove(&r.path);
                    if let Some(img) = r.image {
                        let tex = ctx.load_texture("t", img, egui::TextureOptions::LINEAR);
                        app.thumbnail_cache.insert(r.path, tex);
                    }
                }
                let input = RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1200.0, 800.0))),
                    ..Default::default()
                };
                ctx.run(input, |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        if dual {
                            crate::ui::dual_panel::dual_panel(app, ui);
                        } else {
                            crate::ui::explorer_main_panel(app, ui);
                        }
                    });
                })
            };
            let mut painted = false;
            for _ in 0..400 {
                let out = draw(&mut app);
                if let Some(id) = app.thumbnail_cache.get(&picture).map(|t| t.id()) {
                    painted = out.shapes.iter().any(|c| match &c.shape {
                        egui::Shape::Mesh(m) => m.texture_id == id,
                        egui::Shape::Rect(r) => r.fill_texture_id == id,
                        _ => false,
                    });
                }
                if painted {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            assert!(painted, "{view:?} dual={dual}: thumbnail not drawn inside the folder");
            let summary = app.folder_preview.peek(&album).expect("scanned");
            assert_eq!((summary.images, summary.documents), (1, 1));
        }

        // Switched off: nothing is scanned or requested.
        let mut app = SortwiseApp::default();
        app.mode = AppMode::Explorer;
        app.explorer_dir = base.clone();
        app.explorer_view_mode = View::Grid;
        app.folder_previews_on = false;
        let ctx = egui::Context::default();
        for _ in 0..3 {
            let _ = ctx.run(RawInput::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| crate::ui::explorer_main_panel(&mut app, ui));
            });
        }
        assert!(app.folder_preview.peek(&album).is_none());
        assert!(app.thumbnail_loading.is_empty());
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn thumbnail_requests_retry_and_eviction_keeps_what_is_on_screen() {
        let mut app = SortwiseApp::default();
        let (tx, rx) = crossbeam_channel::bounded(1);
        app.thumbnail_worker_tx = tx;
        let (one, two) = (PathBuf::from("/one.png"), PathBuf::from("/two.png"));
        crate::ui::explorer_panel::request_thumbnail(&mut app, &one, false);
        crate::ui::explorer_panel::request_thumbnail(&mut app, &two, false);
        assert!(app.thumbnail_loading.contains(&one));
        assert!(!app.thumbnail_loading.contains(&two), "dropped request must not look like it is loading");
        rx.recv().unwrap();
        crate::ui::explorer_panel::request_thumbnail(&mut app, &two, false);
        assert_eq!(rx.recv().unwrap().path, two);

        let ctx = egui::Context::default();
        let tex = ctx.load_texture("t", egui::ColorImage::new([1, 1], egui::Color32::RED), egui::TextureOptions::LINEAR);
        app.thumbnail_tick = 5;
        for i in 0..1000 {
            let path = PathBuf::from(format!("/{i:04}"));
            // The last 950 were drawn in the frame just finished.
            app.thumbnail_used.insert(path.clone(), if i < 50 { 1 } else { 5 });
            app.thumbnail_cache.insert(path, tex.clone());
        }
        app.evict_thumbnails();
        assert_eq!(app.thumbnail_cache.len(), 950);
        assert!(app.thumbnail_cache.keys().all(|k| app.thumbnail_used[k] == 5));
    }

    /// Draws 200 folders, enters one far down, goes up, and checks it is on screen again.
    #[test]
    fn going_up_scrolls_back_to_the_folder_in_every_layout() {
        use crate::app::{ExplorerViewMode as View, SortwiseApp};
        let base = std::env::temp_dir().join(format!("sfm_focus_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        for i in 0..200 {
            std::fs::create_dir_all(base.join(format!("d{i:03}")).join("child")).unwrap();
        }
        let target = base.join("d150");

        let shows = |app: &mut SortwiseApp, ctx: &egui::Context, dual: bool| {
            let mut texts = String::new();
            for frame in 0..40 {
                let input = RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1000.0, 700.0))),
                    time: Some(frame as f64 * 0.1),
                    ..Default::default()
                };
                let out = ctx.run(input, |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        if dual {
                            crate::ui::dual_panel::dual_panel(app, ui);
                        } else {
                            crate::ui::explorer_main_panel(app, ui);
                        }
                    });
                });
                texts.clear();
                for clipped in out.shapes {
                    if let egui::Shape::Text(t) = clipped.shape {
                        if clipped.clip_rect.intersects(t.visual_bounding_rect()) {
                            texts.push_str(t.galley.text());
                            texts.push('\n');
                        }
                    }
                }
            }
            texts.contains("d150")
        };

        for (view, grouped) in [(View::List, false), (View::List, true), (View::Grid, false), (View::Grid, true), (View::Folders, false)] {
            let ctx = egui::Context::default();
            let mut app = SortwiseApp::default();
            app.explorer_dir = base.clone();
            app.explorer_view_mode = view;
            app.explorer_group_by_kind = grouped;
            assert!(!shows(&mut app, &ctx, false), "{view:?} {grouped}: starts above the target");
            app.explorer_navigate(target.clone());
            shows(&mut app, &ctx, false);
            app.explorer_go_up();
            assert!(shows(&mut app, &ctx, false), "{view:?} {grouped}: target not visible after going up");
        }

        let ctx = egui::Context::default();
        let mut app = SortwiseApp::default();
        app.explorer_dir = base.clone();
        app.dual_ensure_loaded();
        app.dual_navigate(1, base.join("d000"));
        assert!(!shows(&mut app, &ctx, true));
        app.dual_navigate(0, target.clone());
        shows(&mut app, &ctx, true);
        app.dual_up(0);
        // The left header showed the folder name only while inside it, so this is the list row.
        assert!(shows(&mut app, &ctx, true), "dual pane: target not visible after going up");
        let _ = std::fs::remove_dir_all(&base);
    }

    /// Real drags and key presses: rectangle selection in each view, scrolling past the edge,
    /// Cmd+A and Esc.
    #[test]
    fn dual_panes_select_by_dragging_a_rectangle() {
        use crate::app::{AppMode, ExplorerViewMode as View, SortwiseApp};
        use eframe::egui::{Event, PointerButton, Pos2, Rect};
        let base = std::env::temp_dir().join(format!("sfm_marquee_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let few = base.join("few");
        let many = base.join("many");
        for i in 0..4 {
            std::fs::create_dir_all(few.join(format!("d{i}"))).unwrap();
        }
        for i in 0..200 {
            std::fs::create_dir_all(many.join(format!("d{i:03}"))).unwrap();
        }
        std::fs::create_dir_all(base.join("other")).unwrap();

        let make = |dir: &PathBuf, view: View| {
            let mut app = SortwiseApp::default();
            app.mode = AppMode::DualPane;
            app.explorer_dir = dir.clone();
            app.explorer_view_mode = view;
            app.dual_ensure_loaded();
            app.dual_navigate(1, base.join("other"));
            (app, egui::Context::default())
        };
        let run = |app: &mut SortwiseApp, ctx: &egui::Context, events: Vec<Event>, modifiers: Modifiers| {
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(1100.0, 1000.0))),
                events,
                modifiers,
                ..Default::default()
            };
            let _ = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| crate::ui::dual_panel::dual_panel(app, ui));
            });
        };
        let button = |pos, pressed, modifiers| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers };
        // Press, move (in two steps), release.
        let drag = |app: &mut SortwiseApp, ctx: &egui::Context, from: Pos2, to: Pos2, m: Modifiers, hold: usize| {
            run(app, ctx, vec![Event::PointerMoved(from)], m);
            run(app, ctx, vec![button(from, true, m)], m);
            run(app, ctx, vec![Event::PointerMoved(from.lerp(to, 0.5))], m);
            for _ in 0..3 + hold {
                run(app, ctx, vec![Event::PointerMoved(to)], m);
            }
            run(app, ctx, vec![button(to, false, m)], m);
            run(app, ctx, vec![], Modifiers::default());
        };
        let none = Modifiers::default();
        // Low in the left pane, below the few rows: empty space.
        // (Ticking shows the selection bar, which shortens the list, so stay clear of the bottom.)
        let empty = Pos2::new(480.0, 850.0);
        let top_left = Pos2::new(24.0, 110.0);

        for view in [View::List, View::Grid, View::Folders] {
            let (mut app, ctx) = make(&few, view);
            run(&mut app, &ctx, vec![], none);
            run(&mut app, &ctx, vec![], none);
            drag(&mut app, &ctx, empty, top_left, none, 0);
            assert_eq!(app.dual_ticked(0).len(), 4, "{view:?}: dragging over everything ticks it");
            assert_eq!(app.dual_dir(0), few, "{view:?}: a drag never opens a folder");
            assert!(app.dual_ticked(1).is_empty(), "{view:?}: other pane untouched");
            assert!(!app.folder_modal_open, "{view:?}");

            // A plain click on empty space clears.
            drag(&mut app, &ctx, empty, empty, none, 0);
            assert!(app.dual_ticked(0).is_empty(), "{view:?}: click on empty space clears");

            run(&mut app, &ctx, vec![key(Key::A, ctrl())], ctrl());
            assert_eq!(app.dual_ticked(0).len(), 4, "{view:?}: Cmd+A");
            run(&mut app, &ctx, vec![key(Key::Escape, none)], none);
            assert!(app.dual_ticked(0).is_empty(), "{view:?}: Esc");
        }

        // Cmd-drag adds to what is already ticked.
        let (mut app, ctx) = make(&few, View::List);
        run(&mut app, &ctx, vec![], none);
        app.dual_toggle(0, 0, false);
        run(&mut app, &ctx, vec![], none);
        drag(&mut app, &ctx, empty, Pos2::new(60.0, 850.0), ctrl(), 0);
        assert_eq!(app.dual_ticked(0).len(), 1, "an empty Cmd-drag keeps the tick");

        // Holding at the bottom edge scrolls and keeps selecting rows that were off screen.
        let (mut app, ctx) = make(&many, View::List);
        run(&mut app, &ctx, vec![], none);
        run(&mut app, &ctx, vec![], none);
        drag(&mut app, &ctx, Pos2::new(200.0, 220.0), Pos2::new(200.0, 995.0), none, 80);
        let ticked = app.dual_ticked(0);
        assert!(ticked.len() > 40, "only {} ticked", ticked.len());
        // Contiguous: nothing skipped while scrolling.
        let first: usize = ticked[0].file_name().unwrap().to_string_lossy()[1..].parse().unwrap();
        let last: usize = ticked[ticked.len() - 1].file_name().unwrap().to_string_lossy()[1..].parse().unwrap();
        assert_eq!(last - first + 1, ticked.len(), "a gap in the selection");
        let _ = std::fs::remove_dir_all(&base);
    }

    /// A running duplicate scan comes back to its progress page on every return to its mode, even
    /// after the user browsed partial results.
    #[test]
    fn returning_to_a_running_scan_shows_its_progress() {
        use crate::app::{AppMode, AppView, SortwiseApp};
        let mut app = SortwiseApp::default();
        app.set_mode(AppMode::Dedupe);
        app.start_scan();
        app.set_mode(AppMode::Explorer);
        app.set_mode(AppMode::Dedupe);
        assert_eq!(app.view, AppView::Scanning, "return to a running scan shows progress");
        app.show_live_results();
        assert_eq!(app.view, AppView::Results, "browsing partial results");
        app.set_mode(AppMode::Explorer);
        app.set_mode(AppMode::Dedupe);
        assert_eq!(app.view, AppView::Scanning, "leaving and returning goes back to progress");
        app.token.cancel();
    }

    /// Folder twins follow the result on screen: starting a new scan or leaving results drops the
    /// old pairs and the trash ticks made on them.
    #[test]
    fn folder_twins_state_follows_the_result() {
        use crate::app::SortwiseApp;
        use std::path::PathBuf;
        let mut app = SortwiseApp::default();
        let key = (PathBuf::from("/a"), PathBuf::from("/b"));
        app.twins_trash_selections.insert(key.clone(), (true, false));
        app.set_last_result(None);
        assert!(app.twins_trash_selections.is_empty(), "ticks from an old result are dropped");
        assert!(app.folder_overlap.is_empty());
    }

    /// A trash that is cancelled before it starts moves nothing and reports no error.
    #[test]
    fn cancelled_trash_moves_nothing() {
        let cancel = std::sync::atomic::AtomicBool::new(true);
        let paths = vec![PathBuf::from("/definitely/not/here/sortwise")];
        assert_eq!(sortwise::resolver::trash_batch_cancellable(&paths, &cancel), Ok(vec![]));
    }

    /// Compare A→B starts the duplicate pipeline: its progress must show in Compare, not Duplicates.
    #[test]
    fn compare_scan_shows_its_progress_in_compare_mode() {
        use crate::app::{AppMode, AppView, SortwiseApp};
        let mut app = SortwiseApp::default();
        app.set_mode(AppMode::CompareSourceDest);
        app.start_scan();
        assert_eq!(app.view, AppView::Scanning, "Compare must show the running scan");
        app.set_mode(AppMode::Dedupe);
        assert_eq!(app.view, AppView::Scan, "Duplicates is untouched by a Compare scan");
        app.set_mode(AppMode::CompareSourceDest);
        assert_eq!(app.view, AppView::Scanning);
        app.token.cancel();
    }

    /// A duplicate scan keeps its own view while another mode is on screen, and shows it again on
    /// return. Entering another mode must not reset it.
    #[test]
    fn scan_view_survives_switching_modes() {
        use crate::app::{AppMode, AppView, SortwiseApp};
        let mut app = SortwiseApp::default();
        app.set_mode(AppMode::Dedupe);
        app.set_view_of(AppMode::Dedupe, AppView::Scanning);
        app.set_mode(AppMode::Explorer);
        app.set_mode(AppMode::CompareSourceDest);
        app.set_mode(AppMode::EmptyFolders);
        assert_eq!(app.view, AppView::Scan, "a new mode starts on its own scan page");
        // A scan that finishes while another mode is on screen lands in its own mode.
        app.set_view_of(AppMode::Dedupe, AppView::Results);
        assert_eq!(app.view, AppView::Scan);
        app.set_mode(AppMode::Dedupe);
        assert_eq!(app.view, AppView::Results, "returning shows the finished scan");
        app.set_mode(AppMode::Explorer);
        app.set_view_of(AppMode::Dedupe, AppView::Scanning);
        app.set_mode(AppMode::Dedupe);
        assert_eq!(app.view, AppView::Scanning, "returning shows the running scan");
    }

    /// Rectangle selection in the single Explorer and in the Dual pane, in every view, and over a
    /// long folder where the drag has to auto-scroll to the bottom edge.
    #[test]
    fn marquee_works_in_explorer_and_dual_every_view() {
        use crate::app::{AppMode, ExplorerViewMode as View, SortwiseApp};
        use eframe::egui::{Event, PointerButton, Pos2, Rect};
        let base = std::env::temp_dir().join(format!("sfm_marquee_all_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let few = base.join("few");
        let many = base.join("many");
        for i in 0..4 {
            std::fs::create_dir_all(few.join(format!("d{i}"))).unwrap();
        }
        for i in 0..200 {
            std::fs::create_dir_all(many.join(format!("d{i:03}"))).unwrap();
        }
        std::fs::create_dir_all(base.join("other")).unwrap();
        let none = Modifiers::default();

        // One app + context per case; `dual` picks the layout, `dir` the folder.
        let make = |dual: bool, dir: &PathBuf, view: View| {
            let mut app = SortwiseApp::default();
            app.mode = if dual { AppMode::DualPane } else { AppMode::Explorer };
            app.explorer_dir = dir.clone();
            app.explorer_view_mode = view;
            if dual {
                app.dual_ensure_loaded();
                app.dual_navigate(1, base.join("other"));
            }
            (app, egui::Context::default())
        };
        let run = |dual: bool, app: &mut SortwiseApp, ctx: &egui::Context, events: Vec<Event>| {
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(1100.0, 1000.0))),
                events,
                ..Default::default()
            };
            let _ = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    if dual {
                        crate::ui::dual_panel::dual_panel(app, ui)
                    } else {
                        crate::ui::explorer_main_panel(app, ui)
                    }
                });
            });
        };
        let picked = |dual: bool, app: &mut SortwiseApp| -> Vec<PathBuf> {
            if dual { app.dual_ticked(0) } else { app.explorer_multi.iter().cloned().collect() }
        };
        let ticked = |dual: bool, app: &mut SortwiseApp| picked(dual, app).len();
        let button = |pos, pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: none };

        for dual in [false, true] {
            for view in [View::List, View::Grid, View::Folders] {
                let (mut app, ctx) = make(dual, &few, view);
                run(dual, &mut app, &ctx, vec![]);
                run(dual, &mut app, &ctx, vec![]);
                // Press low on empty space, drag up over every entry, release. The single Explorer
                // has the sidebar on the left, so its content starts further right.
                let (from, to) = if dual {
                    (Pos2::new(480.0, 850.0), Pos2::new(24.0, 110.0))
                } else {
                    (Pos2::new(1040.0, 900.0), Pos2::new(10.0, 110.0))
                };
                run(dual, &mut app, &ctx, vec![Event::PointerMoved(from)]);
                run(dual, &mut app, &ctx, vec![button(from, true)]);
                for _ in 0..4 {
                    run(dual, &mut app, &ctx, vec![Event::PointerMoved(from.lerp(to, 0.5))]);
                    run(dual, &mut app, &ctx, vec![Event::PointerMoved(to)]);
                }
                run(dual, &mut app, &ctx, vec![button(to, false)]);
                run(dual, &mut app, &ctx, vec![]);
                assert_eq!(ticked(dual, &mut app), 4, "dual={dual} {view:?}: drag over everything");
                assert!(!app.folder_modal_open, "dual={dual} {view:?}: a drag never opens a folder");
                if dual {
                    // Marquee inside the left pane makes it the active pane, as a click does.
                    assert_eq!(app.dual.active, 0, "{view:?}: drag in left pane must activate it");
                    // A click on empty space in the right pane activates that pane, and only it.
                    let right = Pos2::new(800.0, 900.0);
                    run(dual, &mut app, &ctx, vec![Event::PointerMoved(right)]);
                    run(dual, &mut app, &ctx, vec![button(right, true)]);
                    run(dual, &mut app, &ctx, vec![button(right, false)]);
                    run(dual, &mut app, &ctx, vec![]);
                    assert_eq!(app.dual.active, 1, "{view:?}: click in right pane must activate it");
                    assert_eq!(ticked(dual, &mut app), 4, "{view:?}: clicking the other pane must keep the left ticks");
                }
            }
        }

        // Hold at the bottom edge: the list must keep selecting as it scrolls, in every case.
        for (dual, view) in [(false, View::List), (false, View::Grid), (true, View::List), (true, View::Grid)] {
            let (mut app, ctx) = make(dual, &many, view);
            run(dual, &mut app, &ctx, vec![]);
            run(dual, &mut app, &ctx, vec![]);
            // Down the whole width: every column of a grid, not just the first.
            let (from, to) = (Pos2::new(200.0, 220.0), Pos2::new(1000.0, 995.0));
            run(dual, &mut app, &ctx, vec![Event::PointerMoved(from)]);
            run(dual, &mut app, &ctx, vec![button(from, true)]);
            for _ in 0..150 {
                run(dual, &mut app, &ctx, vec![Event::PointerMoved(to)]);
            }
            run(dual, &mut app, &ctx, vec![button(to, false)]);
            run(dual, &mut app, &ctx, vec![]);
            // Names are d000..d199: the selection must run unbroken from the top and go well past
            // the first screen. Grids have fewer columns, so compare against the row count, not 200.
            let mut nums: Vec<usize> = picked(dual, &mut app)
                .iter()
                .map(|p| p.file_name().unwrap().to_string_lossy()[1..].parse().unwrap())
                .collect();
            nums.sort_unstable();
            let n = nums.len();
            assert!(n >= 30, "dual={dual} {view:?}: edge-drag selected only {n} of 200");
            assert_eq!(nums[n - 1] - nums[0] + 1, n, "dual={dual} {view:?}: gap in the selection");

        }
        let _ = std::fs::remove_dir_all(&base);
    }

    /// A click on a file name in either pane opens the preview on that pane's file.
    #[test]
    fn dual_panes_open_the_preview_and_it_follows_the_clicked_pane() {
        use crate::app::{AppMode, SortwiseApp};
        use eframe::egui::{Event, Pos2, Rect};
        let base = std::env::temp_dir().join(format!("sfm_dualview_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        for (dir, name) in [("l", "left.jpg"), ("r", "right.jpg")] {
            std::fs::create_dir_all(base.join(dir)).unwrap();
            std::fs::write(base.join(dir).join(name), b"x").unwrap();
        }
        for (side, name) in [(0usize, "left.jpg"), (1, "right.jpg")] {
            let ctx = egui::Context::default();
            let mut app = SortwiseApp::default();
            app.mode = AppMode::DualPane;
            app.explorer_dir = base.join("l");
            app.dual_ensure_loaded();
            app.dual_navigate(1, base.join("r"));
            let run = |app: &mut SortwiseApp, events: Vec<Event>| {
                let input = RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(1100.0, 700.0))),
                    events,
                    ..Default::default()
                };
                ctx.run(input, |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| crate::ui::dual_panel::dual_panel(app, ui));
                })
            };
            run(&mut app, vec![]);
            let out = run(&mut app, vec![]);
            // Where the file name is drawn, below the breadcrumb.
            let at = out
                .shapes
                .iter()
                .find_map(|s| match &s.shape {
                    egui::Shape::Text(t) if t.galley.text() == name => Some(t.visual_bounding_rect().center()),
                    _ => None,
                })
                .expect("file row is drawn");
            run(&mut app, vec![Event::PointerMoved(at)]);
            for pressed in [true, false] {
                run(&mut app, vec![Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::default() }]);
            }
            run(&mut app, vec![]);
            assert!(app.explorer_preview_open, "pane {side}: preview opens");
            assert_eq!(app.explorer_preview_path, Some(base.join(if side == 0 { "l" } else { "r" }).join(name)));
            assert_eq!(app.dual.active, side);
            assert_eq!(app.explorer_dir, base.join(if side == 0 { "l" } else { "r" }), "preview slides come from that pane");
        }
        let _ = std::fs::remove_dir_all(&base);
    }

    /// Clicks the real tick box of one entry in each pane view and checks only it is ticked.
    #[test]
    fn dual_tick_boxes_take_clicks_in_every_view() {
        use crate::app::{AppMode, ExplorerViewMode as View, SortwiseApp};
        use eframe::egui::{Event, Pos2, Rect};
        let base = std::env::temp_dir().join(format!("sfm_ticks_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(base.join("folder_a")).unwrap();
        std::fs::create_dir_all(base.join("other")).unwrap();

        for view in [View::List, View::Grid, View::Folders] {
            let ctx = egui::Context::default();
            let mut app = SortwiseApp::default();
            app.mode = AppMode::DualPane;
            app.explorer_dir = base.clone();
            app.explorer_view_mode = view;
            app.dual_ensure_loaded();
            app.dual_navigate(1, base.join("other"));

            let run = |app: &mut SortwiseApp, events: Vec<Event>| {
                let input = RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(1100.0, 700.0))),
                    events,
                    ..Default::default()
                };
                ctx.run(input, |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| crate::ui::dual_panel::dual_panel(app, ui));
                })
            };
            run(&mut app, vec![]);
            run(&mut app, vec![]);

            // Sweep the left pane until a click ticks something, without leaving the folder.
            let mut ticked = Vec::new();
            'sweep: for y in (90..330).step_by(6) {
                for x in (14..540).step_by(8) {
                    let at = Pos2::new(x as f32, y as f32);
                    let probe = run(&mut app, vec![Event::PointerMoved(at)]);
                    // Only press where a small square (a tick box) is drawn under the pointer.
                    let on_box = probe.shapes.iter().any(|s| match &s.shape {
                        egui::Shape::Rect(r) => r.rect.contains(at) && r.rect.width() < 22.0 && r.rect.width() > 8.0
                            && (r.rect.width() - r.rect.height()).abs() < 2.0 && y > 130,
                        _ => false,
                    });
                    if !on_box {
                        continue;
                    }
                    for pressed in [true, false] {
                        run(&mut app, vec![Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::default() }]);
                    }
                    run(&mut app, vec![]);
                    ticked = app.dual_ticked(0);
                    if !ticked.is_empty() {
                        break 'sweep;
                    }
                }
            }
            assert_eq!(app.dual_dir(0), base, "{view:?}: ticking must not open the folder");
            assert_eq!(ticked.len(), 1, "{view:?}: a tick box click ticks one entry");
            assert!(app.dual_ticked(1).is_empty(), "{view:?}: the other pane is untouched");
        }
        let _ = std::fs::remove_dir_all(&base);
    }

    fn key(k: Key, modifiers: Modifiers) -> Event {
        Event::Key { key: k, physical_key: None, pressed: true, repeat: false, modifiers }
    }

    fn ctrl() -> Modifiers {
        Modifiers { ctrl: true, command: true, ..Default::default() }
    }

    #[test]
    fn delete_key_stages_checked_copies_for_confirmation() {
        let mut app = new_app();
        let ctx = egui::Context::default();
        frame(&mut app, &ctx, vec![], Modifiers::default());

        let copy = PathBuf::from("/data/photos/2019/IMG_00000000_1.jpg");
        app.results_selected_files.insert(copy.clone());
        frame(&mut app, &ctx, vec![key(Key::Delete, Modifiers::default())], Modifiers::default());

        match &app.pending_action {
            Some(PendingAction::Trash { plan, .. }) => assert_eq!(plan.paths, vec![copy]),
            other => panic!("expected a staged trash, got {other:?}"),
        }
    }

    #[test]
    fn escape_cancels_staged_action_without_changing_anything() {
        let mut app = new_app();
        let ctx = egui::Context::default();
        frame(&mut app, &ctx, vec![], Modifiers::default());
        app.results_selected_files.insert(PathBuf::from("/data/photos/2019/IMG_00000000_1.jpg"));
        frame(&mut app, &ctx, vec![key(Key::Delete, Modifiers::default())], Modifiers::default());
        assert!(app.pending_action.is_some());

        frame(&mut app, &ctx, vec![key(Key::Escape, Modifiers::default())], Modifiers::default());
        assert!(app.pending_action.is_none(), "Esc discards the plan");
        assert_eq!(app.last_result.as_ref().map(|r| r.duplicate_groups.len()), Some(3), "nothing was removed");
    }

    #[test]
    fn ctrl_a_checks_every_non_keep_copy_in_the_group() {
        let mut app = new_app();
        let ctx = egui::Context::default();
        frame(&mut app, &ctx, vec![], Modifiers::default());
        frame(&mut app, &ctx, vec![key(Key::A, ctrl())], ctrl());

        let group = &app.last_result.as_ref().unwrap().duplicate_groups[0];
        let expected: std::collections::HashSet<PathBuf> =
            group.files.iter().enumerate().filter(|(i, _)| *i != group.keep_index).map(|(_, f)| f.path.clone()).collect();
        assert_eq!(app.results_selected_files, expected);
        assert!(!app.results_selected_files.contains(&group.files[group.keep_index].path));
    }

    #[test]
    fn question_mark_toggles_shortcut_list() {
        let mut app = new_app();
        let ctx = egui::Context::default();
        frame(&mut app, &ctx, vec![], Modifiers::default());
        frame(&mut app, &ctx, vec![Event::Text("?".into())], Modifiers::default());
        assert!(app.shortcuts_open);
        frame(&mut app, &ctx, vec![Event::Text("?".into())], Modifiers::default());
        assert!(!app.shortcuts_open);
    }

    #[test]
    fn delete_with_only_keep_checked_stages_nothing() {
        let mut app = new_app();
        let ctx = egui::Context::default();
        frame(&mut app, &ctx, vec![], Modifiers::default());
        app.results_selected_files.insert(PathBuf::from("/data/photos/2019/IMG_00000000_0.jpg"));
        frame(&mut app, &ctx, vec![key(Key::Delete, Modifiers::default())], Modifiers::default());
        assert!(app.pending_action.is_none(), "the keep file alone is never staged");
        assert!(app.apply_message.is_some());
    }
}
