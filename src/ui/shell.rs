//! App shell: navigation sidebar (modes + places) and the top toolbar.
use crate::app::{AppMode, AppView, SortwiseApp};
use crate::ui::icons::Icons;
use crate::ui::style::{self, pal};
use eframe::egui::{self, RichText, Rounding, Sense, Stroke, Vec2};

/// Nav sidebar width when expanded / as an icon rail.
pub const NAV_W: f32 = 216.0;
pub const RAIL_W: f32 = 56.0;

pub fn page_title(mode: AppMode, view: AppView) -> &'static str {
    match (mode, view) {
        (AppMode::Explorer, _) => "Explorer",
        (AppMode::AllFiles, _) => "All files",
        (AppMode::DualPane, _) => "Dual pane",
        (AppMode::Dedupe, AppView::Results) => "Duplicate results",
        (AppMode::Dedupe, _) => "Duplicates",
        (AppMode::CompareSourceDest, AppView::Results) => "Compare results",
        (AppMode::CompareSourceDest, _) => "Compare A → B",
        (AppMode::EmptyFolders, _) => "Empty folders",
        (AppMode::ArchiveFiles, _) => "Archives",
    }
}

fn nav_item(ui: &mut egui::Ui, icon: &str, label: &str, active: bool, rail: bool, tooltip: &str) -> bool {
    let p = pal();
    let w = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 32.0), Sense::click());
    let resp = resp.on_hover_text(tooltip);
    let fill = if active {
        p.accent_soft
    } else if resp.hovered() {
        p.hover
    } else {
        egui::Color32::TRANSPARENT
    };
    ui.painter().rect_filled(rect, Rounding::same(style::R_SM), fill);
    let fg = if active { p.accent_on_soft } else { p.text };
    let icon_fg = if active { p.accent } else { p.text_muted };
    if rail {
        ui.painter().text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            icon,
            egui::FontId::proportional(17.0),
            icon_fg,
        );
    } else {
        ui.painter().text(
            egui::pos2(rect.left() + 12.0, rect.center().y),
            egui::Align2::LEFT_CENTER,
            icon,
            egui::FontId::proportional(16.0),
            icon_fg,
        );
        ui.painter().text(
            egui::pos2(rect.left() + 38.0, rect.center().y),
            egui::Align2::LEFT_CENTER,
            label,
            egui::FontId::proportional(13.0),
            fg,
        );
    }
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    resp.clicked()
}

fn group_label(ui: &mut egui::Ui, text: &str, rail: bool) {
    if rail {
        ui.add_space(6.0);
        let w = ui.available_width();
        let (r, _) = ui.allocate_exact_size(Vec2::new(w, 1.0), Sense::hover());
        ui.painter().hline(r.x_range().shrink(10.0), r.center().y, Stroke::new(1.0, pal().border));
        ui.add_space(6.0);
    } else {
        ui.add_space(12.0);
        ui.horizontal(|ui| {
            ui.add_space(12.0);
            ui.label(style::eyebrow(text));
        });
        ui.add_space(2.0);
    }
}

/// Left navigation: brand, the six modes grouped, then Places in Explorer.
/// Each mode keeps exactly the side effects the old header tabs had.
pub fn nav(app: &mut SortwiseApp, ui: &mut egui::Ui, rail: bool, forced_rail: bool) {
    ui.spacing_mut().item_spacing.y = 2.0;

    // Brand
    ui.add_space(10.0);
    ui.horizontal(|ui| {
        if !rail {
            ui.add_space(10.0);
        } else {
            ui.add_space((ui.available_width() - 24.0).max(0.0) / 2.0);
        }
        if app.brand_logo.is_none() {
            app.brand_logo = crate::ui::brand::load_logo(ui.ctx());
        }
        match app.brand_logo.as_ref() {
            Some(logo) => {
                ui.add(egui::Image::new(logo).fit_to_exact_size(egui::vec2(24.0, 24.0)));
            }
            None => {
                ui.label(RichText::new(Icons::FOLDER_OPEN).size(20.0));
            }
        }
        if !rail {
            ui.add_space(4.0);
            ui.label(RichText::new("Sortwise").strong().size(15.0).color(pal().text));
        }
    });
    ui.add_space(6.0);

    // A narrow window forces the icon rail, so there is nothing to toggle then.
    if !forced_rail {
        let (icon, label, tip) = if app.nav_collapsed {
            (Icons::EXPAND_NAV, "Expand", "Expand sidebar")
        } else {
            (Icons::COLLAPSE_NAV, "Collapse sidebar", "Collapse sidebar to icons")
        };
        if nav_item(ui, icon, label, false, rail, tip) {
            app.nav_collapsed = !app.nav_collapsed;
        }
    }

    let mode = app.mode;

    group_label(ui, "Browse", rail);
    if nav_item(ui, Icons::FOLDER_OPEN, "Explorer", mode == AppMode::Explorer, rail, "Browse files") {
        app.set_mode(AppMode::Explorer);
    }
    if nav_item(ui, Icons::DOCUMENT, "All files", mode == AppMode::AllFiles, rail, "All files under a folder, recursive, largest first") {
        app.set_mode(AppMode::AllFiles);
        app.view = AppView::Scan;
        if app.files_view_dir.is_none() {
            app.files_view_dir = Some(app.explorer_dir.clone());
        }
    }

    if nav_item(ui, Icons::COLUMNS, "Dual pane", mode == AppMode::DualPane, rail, "Two folders side by side; move between them") {
        app.set_mode(AppMode::DualPane);
        // Files may have changed elsewhere since the panes were last listed.
        app.dual_invalidate();
    }

    group_label(ui, "Clean up", rail);
    // Switching to Duplicates never starts a scan. The user picks folders first.
    if nav_item(ui, Icons::SEARCH, "Duplicates", mode == AppMode::Dedupe, rail, "Find duplicate files") {
        app.set_mode(AppMode::Dedupe);
    }
    if nav_item(ui, Icons::COMPARE, "Compare A → B", mode == AppMode::CompareSourceDest, rail, "Find copies in B that also exist in A") {
        app.set_mode(AppMode::CompareSourceDest);
    }
    if nav_item(ui, Icons::FOLDER, "Empty folders", mode == AppMode::EmptyFolders, rail, "Find empty folders") {
        app.set_mode(AppMode::EmptyFolders);
    }
    if nav_item(ui, Icons::PACKAGE, "Archives", mode == AppMode::ArchiveFiles, rail, "Find archive files (zip, rar, 7z…)") {
        app.set_mode(AppMode::ArchiveFiles);
    }

    // Every running operation, from every page, each with its own Cancel.
    let ops = running_operations(app);
    if !ops.is_empty() {
        running_card(app, ui, rail, ops);
    }

    if matches!(app.mode, AppMode::Explorer | AppMode::DualPane) {
        group_label(ui, "", true);
        egui::ScrollArea::vertical()
            .id_salt("nav_places")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                crate::ui::explorer_sidebar(app, ui);
            });
    }
}

/// Top toolbar: page title on the left, Staging on the right (Explorer and All files only).
pub fn toolbar(app: &mut SortwiseApp, ui: &mut egui::Ui) {
    let mode = app.mode;
    ui.horizontal_centered(|ui| {
        ui.label(RichText::new(page_title(mode, app.view)).strong().size(16.0).color(pal().text));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if matches!(mode, AppMode::Explorer | AppMode::AllFiles | AppMode::DualPane) {
                staging_button(app, ui);
            }
        });
    });
}

/// One entry point for everything set aside: loose items and folder queues.
fn staging_button(app: &mut SortwiseApp, ui: &mut egui::Ui) {
    let p = pal();
    let movable_count = app.movable_items.len();
    let staged_folder: usize = app.explorer_queues.iter().map(|q| q.items.len()).sum();
    let staged_total = movable_count + staged_folder;
    let open = app.movable_queue_open || app.explorer_queue_view_open;
    let narrow = style::is_narrow(ui.ctx());
    let label = match (narrow, staged_total > 0) {
        (true, true) => format!("{}  {staged_total}", Icons::INBOX),
        (true, false) => Icons::INBOX.to_string(),
        (false, true) => format!("{}  Staging  {staged_total}", Icons::INBOX),
        (false, false) => format!("{}  Staging", Icons::INBOX),
    };
    let (fill, text_color, stroke) = if open {
        (p.accent, p.on_accent, Stroke::NONE)
    } else if staged_total > 0 {
        (p.accent_soft, p.accent_on_soft, Stroke::new(1.0, p.accent))
    } else {
        (p.surface, p.text, Stroke::new(1.0, p.border_strong))
    };
    let btn = egui::Button::new(RichText::new(label).strong().size(13.0).color(text_color))
        .fill(fill)
        .stroke(stroke)
        .rounding(Rounding::same(style::R_SM))
        .min_size(egui::vec2(0.0, style::H_CONTROL));
    if ui
        .add(btn)
        .on_hover_text("Files set aside before moving: loose items and folder queues")
        .clicked()
    {
        if open {
            app.movable_queue_open = false;
            app.explorer_queue_view_open = false;
        } else {
            // Opens on Folder queues, the first tab.
            app.explorer_queue_view_open = true;
        }
    }
}

/// How one running operation is stopped.
enum Stop {
    Token(sortwise::cancel::CancellationToken),
    Flag(std::sync::Arc<std::sync::atomic::AtomicBool>),
}

impl Stop {
    fn cancel(&self) {
        match self {
            Stop::Token(t) => t.cancel(),
            Stop::Flag(f) => f.store(true, std::sync::atomic::Ordering::Relaxed),
        }
    }
}

struct RunningOp {
    label: String,
    stop: Stop,
    /// Page to return to, for scans that have one.
    show: Option<AppMode>,
}

/// Every operation that is running now, in the order it was started.
fn running_operations(app: &SortwiseApp) -> Vec<RunningOp> {
    use std::sync::atomic::Ordering;
    let mut ops = Vec::new();
    if app.result_rx.is_some() {
        let label = match (app.scan_mode, app.scan_work) {
            (_, crate::app::ScanWorkKind::RefreshFindings) => "Refresh findings".to_string(),
            (AppMode::CompareSourceDest, _) => "Compare scan".to_string(),
            _ => "Duplicate scan".to_string(),
        };
        ops.push(RunningOp { label, stop: Stop::Token(app.token.clone_token()), show: Some(app.scan_mode) });
    }
    if app.empty_folders_scanning {
        ops.push(RunningOp {
            label: "Empty folders scan".into(),
            stop: Stop::Token(app.empty_token.clone_token()),
            show: Some(AppMode::EmptyFolders),
        });
    }
    if app.archive_files_scanning {
        ops.push(RunningOp {
            label: "Archive scan".into(),
            stop: Stop::Token(app.archive_token.clone_token()),
            show: Some(AppMode::ArchiveFiles),
        });
    }
    if app.explorer_searching {
        if let Some(t) = app.explorer_search_token.as_ref() {
            ops.push(RunningOp { label: "Folder search".into(), stop: Stop::Token(t.clone_token()), show: None });
        }
    }
    if app.movable_moving {
        ops.push(RunningOp { label: "Moving staged items".into(), stop: Stop::Flag(app.movable_cancel.clone()), show: None });
    }
    if app.explorer_queue_submitting {
        ops.push(RunningOp { label: "Submitting queues".into(), stop: Stop::Flag(app.queue_cancel.clone()), show: None });
    }
    if app.dual_moving() {
        ops.push(RunningOp { label: "Moving between panes".into(), stop: Stop::Flag(app.dual.cancel.clone()), show: None });
    }
    if app.extract_rx.is_some() {
        ops.push(RunningOp { label: "Extracting archive".into(), stop: Stop::Flag(app.extract_cancel.clone()), show: None });
    }
    for (label, flag) in &app.trash_cancels {
        // Held only by the job once it has finished.
        if std::sync::Arc::strong_count(flag) > 1 && !flag.load(Ordering::Relaxed) {
            ops.push(RunningOp { label: label.clone(), stop: Stop::Flag(flag.clone()), show: None });
        }
    }
    ops
}

/// Running operations in the sidebar, on every page. Show returns to a scan's page; Cancel stops
/// that one operation. What it had already done is kept.
fn running_card(app: &mut SortwiseApp, ui: &mut egui::Ui, rail: bool, ops: Vec<RunningOp>) {
    ui.ctx().request_repaint_after(std::time::Duration::from_millis(250));
    if rail {
        ui.vertical_centered(|ui| {
            for op in &ops {
                ui.spinner().on_hover_text(&op.label);
                if ui.small_button("\u{2715}").on_hover_text(format!("Cancel {}", op.label.to_lowercase())).clicked() {
                    op.stop.cancel();
                }
            }
        });
        ui.add_space(6.0);
        return;
    }

    egui::Frame::none()
        .fill(pal().accent_soft)
        .rounding(egui::Rounding::same(crate::ui::style::R_MD))
        .inner_margin(egui::Margin::symmetric(10.0, 8.0))
        .show(ui, |ui| {
            ui.label(RichText::new("Running").strong().size(12.5));
            for op in &ops {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(RichText::new(&op.label).size(12.0));
                });
                ui.horizontal(|ui| {
                    if let Some(mode) = op.show {
                        if crate::ui::style::secondary_button(ui, "Show").clicked() {
                            app.set_mode(mode);
                        }
                    }
                    if crate::ui::style::secondary_button(ui, "Cancel").clicked() {
                        op.stop.cancel();
                    }
                });
            }
        });
    ui.add_space(8.0);
}
