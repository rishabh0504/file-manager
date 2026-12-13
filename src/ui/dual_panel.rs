//! Dual-pane view: two Explorer panes with move buttons between them. Each pane is the
//! full Explorer (list, grid, folders, search, sort, filter, preview, right-click menu).
use crate::app::SortwiseApp;
use crate::ui::icons::Icons;
use crate::ui::style::{self, pal};
use eframe::egui::{self, RichText};

pub fn dual_panel(app: &mut SortwiseApp, ui: &mut egui::Ui) {
    app.dual_ensure_loaded();

    if app.dual_moving() {
        let (done, total, name) = app.dual.progress.lock().map(|p| p.clone()).unwrap_or_default();
        ui.horizontal(|ui| {
            ui.spinner();
            ui.add(egui::Label::new(format!("Moving {} of {total}: {name}", done + 1)).truncate());
        });
    }
    failures_banner(app, ui);

    // Decided before drawing, from last frame's clicks, so both borders agree.
    let active = app.dual.active;
    let mut clicked_side = None;
    let mut move_from = None;
    ui.columns(2, |cols| {
        for (side, ui) in cols.iter_mut().enumerate() {
            let area = ui.max_rect();
            let pressed = ui.input(|i| i.pointer.any_pressed().then(|| i.pointer.interact_pos()).flatten());
            // Clicks on menus, dialogs and the preview are on other layers and do not count.
            if pressed.is_some_and(|p| area.contains(p) && ui.ctx().layer_id_at(p) == Some(ui.layer_id())) {
                clicked_side = Some(side);
            }
            let stroke = if side == active {
                egui::Stroke::new(1.5, pal().accent)
            } else {
                egui::Stroke::new(1.0, pal().border)
            };
            ui.push_id(("dual_pane", side), |ui| {
                egui::Frame::none()
                    .stroke(stroke)
                    .rounding(egui::Rounding::same(style::R_MD))
                    .inner_margin(egui::Margin::same(6.0))
                    .show(ui, |ui| {
                        app.with_pane(side, |app| {
                            app.explorer_tick_search(ui.ctx());
                            if pane_bar(app, ui, side) {
                                move_from = Some(side);
                            }
                            crate::ui::explorer_main_panel(app, ui);
                        });
                    });
            });
        }
    });

    if let Some(side) = clicked_side {
        app.dual.active = side;
        ui.ctx().request_repaint();
    }
    // The preview, folder modal and status bar follow the active pane.
    app.bring_live(app.dual.active + 1);
    shortcuts(app, ui.ctx());
    if let Some(side) = move_from {
        app.dual_start_move(side);
    }
}

/// Cmd/Ctrl+A ticks everything in the active pane, Esc unticks it. Not while typing, and not
/// while something else is on top.
fn shortcuts(app: &mut SortwiseApp, ctx: &egui::Context) {
    let covered = app.explorer_preview_open
        || app.folder_modal_open
        || app.pending_action.is_some()
        || app.movable_queue_open
        || app.explorer_queue_view_open
        || app.dedupe_twins_modal_open;
    if covered || ctx.wants_keyboard_input() {
        return;
    }
    if ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::A)) {
        app.dual_check_all(app.dual.active, true);
    } else if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
        app.dual_check_all(app.dual.active, false);
    }
}

/// Tick-all, Move and New folder. Returns true when Move was clicked.
/// Called with this pane's state live, and leaves it live.
fn pane_bar(app: &mut SortwiseApp, ui: &mut egui::Ui, side: usize) -> bool {
    let visible = crate::ui::explorer_panel::visible_indices(app).len();
    let ticked = app.dual_ticked(side).len();
    let moving = app.dual_moving();
    let mut clicked = false;

    ui.horizontal(|ui| {
        let mut all = visible > 0 && ticked == visible;
        let all_label = if ui.available_width() >= 330.0 { "Select all" } else { "All" };
        if ui.checkbox(&mut all, all_label).on_hover_text("Tick or untick everything shown (Cmd/Ctrl+A)").changed() {
            app.dual_check_all(side, all);
        }
        let (label, tip) = if side == 0 {
            (format!("Move {ticked}  {}", Icons::NAV_FWD), "Move ticked items to the right folder")
        } else {
            (format!("{}  Move {ticked}", Icons::NAV_BACK), "Move ticked items to the left folder")
        };
        clicked = ui
            .add_enabled(ticked > 0 && !moving, egui::Button::new(RichText::new(label).strong()))
            .on_hover_text(tip)
            .clicked();

        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui
                .button(format!("{}  New folder", Icons::NEW_FOLDER))
                .on_hover_text("Create “Untitled Folder” here")
                .clicked()
            {
                app.dual_new_folder(side);
            }
        });
    });
    ui.add_space(4.0);
    clicked
}

fn failures_banner(app: &mut SortwiseApp, ui: &mut egui::Ui) {
    if app.dual.failures.is_empty() {
        return;
    }
    let p = pal();
    let mut dismiss = false;
    egui::Frame::none()
        .fill(p.danger_soft)
        .rounding(egui::Rounding::same(style::R_SM))
        .inner_margin(egui::Margin::symmetric(10.0, 6.0))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                let title = format!("{} item(s) not moved", app.dual.failures.len());
                ui.label(RichText::new(title).strong().color(p.danger_on_soft));
                dismiss = style::ghost_button(ui, "Dismiss").clicked();
            });
            egui::ScrollArea::vertical().id_salt("dual_failures").max_height(72.0).show(ui, |ui| {
                for (path, why) in &app.dual.failures {
                    let name = path.file_name().unwrap_or_default().to_string_lossy();
                    ui.add(egui::Label::new(RichText::new(format!("{name}: {why}")).color(p.danger_on_soft)).truncate())
                        .on_hover_text(path.display().to_string());
                }
            });
        });
    ui.add_space(6.0);
    if dismiss {
        app.dual.failures.clear();
    }
}
