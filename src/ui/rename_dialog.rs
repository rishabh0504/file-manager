//! Rename dialog, opened from an entry's right-click menu.

use eframe::egui::{self, Key};

use crate::app::SortwiseApp;

pub fn rename_dialog(app: &mut SortwiseApp, ctx: &egui::Context) {
    let Some(state) = app.rename.as_mut() else {
        return;
    };
    let mut commit = false;
    let mut cancel = ctx.input(|i| i.key_pressed(Key::Escape));
    egui::Window::new("Rename")
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
        .show(ctx, |ui| {
            let edit = ui.add(egui::TextEdit::singleline(&mut state.text).desired_width(320.0));
            if state.focus_pending {
                edit.request_focus();
                state.focus_pending = false;
            }
            // A single-line field drops focus on Enter: that is the commit key.
            if edit.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                commit = true;
            }
            if let Some(err) = state.error.as_deref() {
                ui.colored_label(crate::ui::style::pal().danger_on_soft, err);
            }
            ui.horizontal(|ui| {
                if ui.button("Rename").clicked() {
                    commit = true;
                }
                if ui.button("Cancel").clicked() {
                    cancel = true;
                }
            });
        });
    if cancel {
        app.rename_cancel();
    } else if commit {
        app.rename_commit();
    }
}
