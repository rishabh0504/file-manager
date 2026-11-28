//! Dual-pane view: two folder listings with tick boxes and move buttons between them.
use crate::app::{ExplorerEntry, SortwiseApp};
use crate::ui::icons::Icons;
use crate::ui::preview::{format_bytes, open_in_default_app};
use crate::ui::style::{self, pal};
use eframe::egui::{self, RichText};
use std::path::PathBuf;

const ROW_H: f32 = 24.0;

enum Act {
    Nav(PathBuf),
    Open(PathBuf),
    Back,
    Up,
    Refresh,
    Choose,
    Toggle(usize, bool),
    CheckAll(bool),
    NewFolder,
    Move,
}

pub fn dual_panel(app: &mut SortwiseApp, ui: &mut egui::Ui) {
    app.dual_ensure_loaded();
    let mut act: Option<(usize, Act)> = None;

    if app.dual_moving() {
        let (done, total, name) = app.dual.progress.lock().map(|p| p.clone()).unwrap_or_default();
        ui.horizontal(|ui| {
            ui.spinner();
            ui.add(egui::Label::new(format!("Moving {} of {total}: {name}", done + 1)).truncate());
        });
    }
    failures_banner(app, ui);

    ui.columns(2, |cols| {
        for (side, ui) in cols.iter_mut().enumerate() {
            ui.push_id(("dual_pane", side), |ui| {
                style::panel_card(ui, |ui| pane_ui(app, ui, side, &mut act));
            });
        }
    });

    let Some((side, act)) = act else { return };
    match act {
        Act::Nav(p) => app.dual_navigate(side, p),
        Act::Open(p) => open_in_default_app(&p),
        Act::Back => app.dual_back(side),
        Act::Up => app.dual_up(side),
        Act::Refresh => app.dual_reload(side),
        Act::Choose => {
            if let Some(dir) = rfd::FileDialog::new().set_directory(&app.dual.panes[side].dir).pick_folder() {
                app.dual_navigate(side, dir);
            }
        }
        Act::Toggle(idx, range) => app.dual_toggle(side, idx, range),
        Act::CheckAll(on) => app.dual_check_all(side, on),
        Act::NewFolder => app.dual_new_folder(side),
        Act::Move => app.dual_start_move(side),
    }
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

fn tool(ui: &mut egui::Ui, enabled: bool, icon: &str, tip: &str) -> bool {
    ui.add_enabled(enabled, egui::Button::new(icon)).on_hover_text(tip).clicked()
}

fn pane_ui(app: &mut SortwiseApp, ui: &mut egui::Ui, side: usize, act: &mut Option<(usize, Act)>) {
    let moving = app.dual_moving();
    let pane = &mut app.dual.panes[side];
    let mut set = |a: Act| *act = Some((side, a));

    ui.horizontal(|ui| {
        if tool(ui, !pane.back.is_empty(), Icons::NAV_BACK, "Back") {
            set(Act::Back);
        }
        if tool(ui, pane.dir.parent().is_some(), Icons::NAV_UP, "Up one folder") {
            set(Act::Up);
        }
        if tool(ui, true, Icons::REFRESH, "Refresh") {
            set(Act::Refresh);
        }
        if tool(ui, true, Icons::FOLDER_OPEN, "Choose folder…") {
            set(Act::Choose);
        }
        let name = pane.dir.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "/".into());
        ui.add(egui::Label::new(RichText::new(name).strong()).truncate())
            .on_hover_text(pane.dir.display().to_string());
    });
    ui.add(egui::Label::new(style::muted(pane.dir.display().to_string())).truncate());

    ui.horizontal(|ui| {
        let field = egui::TextEdit::singleline(&mut pane.new_folder_name)
            .hint_text("New Folder")
            .desired_width((ui.available_width() - 130.0).clamp(60.0, 220.0));
        let entered = ui.add(field).lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        if style::secondary_button(ui, &format!("{}  New folder", Icons::NEW_FOLDER)).clicked() || entered {
            set(Act::NewFolder);
        }
    });

    let checked = pane.checked.len();
    let label = if side == 0 {
        format!("Move {checked}  {}", Icons::NAV_FWD)
    } else {
        format!("{}  Move {checked}", Icons::NAV_BACK)
    };
    let tip = if side == 0 { "Move ticked items to the right folder" } else { "Move ticked items to the left folder" };
    if ui
        .add_enabled(checked > 0 && !moving, egui::Button::new(RichText::new(label).strong()))
        .on_hover_text(tip)
        .clicked()
    {
        set(Act::Move);
    }
    ui.separator();

    if let Some(err) = &pane.error {
        ui.colored_label(pal().danger_on_soft, err);
    }
    ui.horizontal(|ui| {
        let mut all = !pane.entries.is_empty() && checked == pane.entries.len();
        if ui.checkbox(&mut all, "").on_hover_text("Tick all").changed() {
            set(Act::CheckAll(all));
        }
        ui.label(style::muted(format!("{} items · {checked} ticked", pane.entries.len())));
    });

    // The window can be narrow: names matter more than sizes.
    let show_size = ui.available_width() > 260.0;
    let height = ui.available_height();
    egui::ScrollArea::vertical()
        .id_salt(("dual_list", &pane.dir))
        .auto_shrink([false, false])
        .max_height(height)
        .show_rows(ui, ROW_H, pane.entries.len(), |ui, rows| {
            for idx in rows {
                let entry = &pane.entries[idx];
                row(ui, entry, pane.checked.contains(&entry.path), show_size, idx, &mut set);
            }
        });
}

fn row(ui: &mut egui::Ui, e: &ExplorerEntry, ticked: bool, show_size: bool, idx: usize, set: &mut impl FnMut(Act)) {
    let size = egui::vec2(ui.available_width(), ROW_H);
    ui.allocate_ui_with_layout(size, egui::Layout::left_to_right(egui::Align::Center), |ui| {
        ui.set_min_height(ROW_H);
        let mut on = ticked;
        if ui.checkbox(&mut on, "").changed() {
            set(Act::Toggle(idx, ui.input(|i| i.modifiers.shift)));
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if show_size && !e.is_dir {
                ui.label(style::muted(format_bytes(e.size)));
            }
            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                let icon = if e.is_dir { Icons::FOLDER } else { Icons::DOCUMENT };
                let name = egui::Label::new(format!("{icon}  {}", e.name))
                    .truncate()
                    .selectable(false)
                    .sense(egui::Sense::click());
                let resp = ui.add(name);
                if e.is_dir && resp.clicked() {
                    set(Act::Nav(e.path.clone()));
                } else if resp.double_clicked() {
                    set(Act::Open(e.path.clone()));
                } else if resp.clicked() {
                    set(Act::Toggle(idx, ui.input(|i| i.modifiers.shift)));
                }
            });
        });
    });
}
