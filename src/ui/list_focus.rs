//! Drawing side of [`ListFocus`](crate::app::ListFocus): the outline and the scroll position.
use crate::ui::style::{self, pal};
use eframe::egui;

/// Scroll offset that centres `row` in a `show_rows` list; 0 (top) when there is no row.
pub fn row_offset(ui: &egui::Ui, row: Option<usize>, rows: usize, row_h: f32, view_h: f32) -> f32 {
    let Some(row) = row else { return 0.0 };
    let step = row_h + ui.spacing().item_spacing.y;
    let max = (rows as f32 * step - view_h).max(0.0);
    (row as f32 * step - (view_h - step) / 2.0).clamp(0.0, max)
}

/// For lists that lay out every row: centre the row about to be drawn at the cursor.
pub fn scroll_to_next(ui: &egui::Ui, height: f32) {
    let rect = egui::Rect::from_min_size(ui.cursor().min, egui::vec2(1.0, height));
    ui.scroll_to_rect(rect, Some(egui::Align::Center));
}

pub fn outline(ui: &egui::Ui, rect: egui::Rect) {
    ui.painter().rect_stroke(
        rect.shrink(1.0),
        egui::Rounding::same(style::R_SM),
        egui::Stroke::new(2.0, pal().accent),
    );
}
