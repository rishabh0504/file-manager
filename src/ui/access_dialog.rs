//! Shown when macOS has refused a location Sortwise browses. macOS does not ask twice, so the
//! fix is in Privacy & Security, not another prompt.

use eframe::egui;

use crate::app::access::Access;
use crate::app::SortwiseApp;

pub fn access_dialog(app: &mut SortwiseApp, ctx: &egui::Context) {
    if !app.access_prompt {
        return;
    }
    let rows = app.access_rows.clone();
    let (mut settings, mut check_again, mut later) = (false, false, false);
    egui::Window::new("Sortwise needs file access")
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
        .show(ctx, |ui| {
            ui.label(
                "macOS has blocked Sortwise from these locations. It only asks once, so allow them \
                 under Privacy & Security → Files and Folders (or Full Disk Access).",
            );
            ui.add_space(6.0);
            for (path, access) in &rows {
                ui.horizontal(|ui| {
                    ui.label(path.display().to_string());
                    let status = match access {
                        Access::Granted => "Allowed",
                        Access::Denied => "Blocked",
                        Access::Missing => "Not found",
                    };
                    ui.label(egui::RichText::new(status).strong());
                });
            }
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                settings = ui.button("Open Privacy Settings").clicked();
                check_again = ui.button("Check again").clicked();
                later = ui.button("Later").clicked();
            });
        });
    if settings {
        if let Err(e) = crate::ui::preview::open_privacy_settings() {
            app.explorer_status = Some(format!("Could not open Privacy Settings: {e}"));
        }
    }
    if check_again {
        app.access_check();
    }
    if later {
        app.access_prompt = false;
    }
}
