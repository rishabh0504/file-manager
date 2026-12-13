//! A folder that shows what is inside: back panel with tab, up to two media sheets
//! sticking out of it, and a front flap with counts by kind. Painter only.

use crate::app::{Content, FileKind, FolderSummary};
use crate::ui::icons::Icons;
use crate::ui::style::pal;
use eframe::egui::{self, pos2, vec2, Align2, Color32, FontId, Pos2, Rect, Rounding, Stroke, TextureId, Vec2};

/// Pictures shown inside a folder. Two, so each one is big enough to make out.
pub const MAX_SHEETS: usize = 2;
/// Folder width over height.
const ASPECT: f32 = 1.35;
/// Below this folder width: one count on the flap.
const NARROW: f32 = 100.0;

pub struct Sheet {
    pub texture: TextureId,
    pub size: [usize; 2],
    pub video: bool,
}

/// Largest folder that fits `size`.
fn folder_rect(area: Rect) -> Rect {
    let width = (area.width() - 8.0).min((area.height() - 4.0) * ASPECT).max(24.0);
    Rect::from_center_size(area.center(), vec2(width, width / ASPECT))
}

/// Texture region that fills `target` without stretching (center crop).
pub(crate) fn cover_uv(size: [usize; 2], target: Vec2) -> Rect {
    let (tw, th) = (size[0].max(1) as f32, size[1].max(1) as f32);
    let ratio = (target.x / target.y) / (tw / th);
    let (u, v) = if ratio >= 1.0 { (1.0, 1.0 / ratio) } else { (ratio, 1.0) };
    Rect::from_center_size(pos2(0.5, 0.5), vec2(u, v))
}

fn icon(content: Content) -> &'static str {
    match content {
        Content::Folders => Icons::FOLDER,
        Content::Files(FileKind::Image) => Icons::PICTURE,
        Content::Files(FileKind::Video) => Icons::VIDEO,
        Content::Files(FileKind::Audio) => Icons::AUDIO,
        Content::Files(FileKind::Archive) => Icons::ARCHIVE,
        Content::Files(FileKind::Document | FileKind::Other) => Icons::DOCUMENT,
    }
}

/// Text on the front flap.
fn label(summary: &FolderSummary, narrow: bool) -> String {
    if summary.package {
        return Icons::PACKAGE.to_string();
    }
    if summary.is_empty() {
        return "Empty".into();
    }
    let contents = summary.contents();
    let files = contents.iter().filter(|(c, _)| *c != Content::Folders).count();
    // Up to two file kinds; subfolders only when there are no files.
    let shown = if files == 0 { 1 } else { files.min(if narrow { 1 } else { 2 }) };
    let more = if summary.truncated { "+" } else { "" };
    contents
        .iter()
        .take(shown)
        .map(|(c, n)| format!("{} {n}{more}", icon(*c)))
        .collect::<Vec<_>>()
        .join("   ")
}

/// Draw the folder in `size`. `summary` is `None` while unknown: a plain folder.
pub fn folder_art(ui: &mut egui::Ui, size: Vec2, summary: Option<&FolderSummary>, sheets: &[Sheet]) -> egui::Response {
    let (area, response) = ui.allocate_exact_size(size, egui::Sense::hover());
    if !ui.is_rect_visible(area) {
        return response;
    }
    let p = pal();
    let painter = ui.painter().with_clip_rect(area.intersect(ui.clip_rect()));
    let f = folder_rect(area);
    let (w, h) = (f.width(), f.height());
    let round = (w * 0.05).max(3.0);
    let narrow = w < NARROW;

    // Back panel and tab.
    let tab = Rect::from_min_size(f.min, vec2(w * 0.4, h * 0.2));
    painter.rect_filled(tab, Rounding::same(round), p.accent);
    let back = Rect::from_min_max(pos2(f.left(), f.top() + h * 0.1), f.max);
    painter.rect_filled(back, Rounding::same(round), p.accent);

    // Sheets, staggered, between the back panel and the flap.
    let flap_top = f.top() + h * if sheets.is_empty() { 0.30 } else { 0.80 };
    let shown = &sheets[..sheets.len().min(MAX_SHEETS)];
    let count = shown.len();
    if count > 0 {
        let inner = w * 0.94;
        let sheet_w = w * if count == 1 { 0.86 } else { 0.46 };
        let step = if count > 1 { inner - sheet_w } else { 0.0 };
        let left = if count > 1 { f.left() + (w - inner) / 2.0 } else { f.center().x - sheet_w / 2.0 };
        for (i, sheet) in shown.iter().enumerate() {
            // Below the tab, so the folder's outline stays readable.
            let rect = Rect::from_min_max(
                pos2(left + step * i as f32, f.top() + h * 0.14),
                pos2(left + step * i as f32 + sheet_w, flap_top + 4.0),
            );
            painter.rect_filled(rect.expand(1.5), Rounding::same(3.0), Color32::WHITE);
            painter.image(sheet.texture, rect, cover_uv(sheet.size, rect.size()), Color32::WHITE);
            if sheet.video {
                play_badge(&painter, rect.center(), (rect.height() * 0.2).clamp(6.0, 11.0));
            }
        }
    }

    // Front flap.
    let flap = Rect::from_min_max(pos2(f.left(), flap_top), f.max);
    painter.rect_filled(flap, Rounding::same(round), p.accent_soft);
    painter.rect_stroke(flap, Rounding::same(round), Stroke::new(1.0, p.accent));
    if let Some(summary) = summary {
        let size = (flap.height() * 0.5).clamp(9.0, 13.0);
        painter.text(flap.center(), Align2::CENTER_CENTER, label(summary, narrow), FontId::proportional(size), p.accent_on_soft);
    }
    response
}

/// Largest rect of the texture's aspect that fits inside `area`, centered (no cropping).
pub(crate) fn fit_rect(size: [usize; 2], area: Rect) -> Rect {
    let (tw, th) = (size[0].max(1) as f32, size[1].max(1) as f32);
    let scale = (area.width() / tw).min(area.height() / th);
    Rect::from_center_size(area.center(), vec2(tw * scale, th * scale))
}

/// Text with a soft dark shadow, readable over any picture without a backing box.
pub(crate) fn shadow_text(painter: &egui::Painter, pos: Pos2, align: Align2, text: String, size: f32) {
    let font = FontId::proportional(size);
    painter.text(pos + vec2(1.0, 1.0), align, &text, font.clone(), Color32::from_black_alpha(220));
    painter.text(pos + vec2(-0.5, 0.5), align, &text, font.clone(), Color32::from_black_alpha(140));
    painter.text(pos, align, text, font, Color32::WHITE);
}

/// The folder's first picture, whole and uncropped, centered in `size`, with counts laid over it
/// and no backing box. Returns true when a picture was drawn. Without one it draws the plain
/// folder between `top` and `bottom` margins (room for a header and a details line) and returns false.
pub fn folder_cover(
    ui: &mut egui::Ui,
    size: Vec2,
    summary: Option<&FolderSummary>,
    sheets: &[Sheet],
    top: f32,
    bottom: f32,
) -> bool {
    let (area, _) = ui.allocate_exact_size(size, egui::Sense::hover());
    let Some(sheet) = sheets.first() else {
        if ui.is_rect_visible(area) {
            let inner = Rect::from_min_max(area.min + vec2(0.0, top), area.max - vec2(0.0, bottom));
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(inner));
            folder_art(&mut child, inner.size(), summary, sheets);
        }
        return false;
    };
    if !ui.is_rect_visible(area) {
        return true;
    }
    let painter = ui.painter().with_clip_rect(area.intersect(ui.clip_rect()));
    painter.rect_filled(area, Rounding::same(8.0), Color32::BLACK);
    egui::Image::from_texture(egui::load::SizedTexture::new(sheet.texture, vec2(sheet.size[0] as f32, sheet.size[1] as f32)))
        .rounding(Rounding::same(4.0))
        .paint_at(ui, fit_rect(sheet.size, area));
    if sheet.video {
        play_badge(&painter, area.center(), 16.0);
    }
    if let Some(summary) = summary {
        shadow_text(&painter, area.right_bottom() - vec2(10.0, 8.0), Align2::RIGHT_BOTTOM, label(summary, false), 12.5);
    }
    true
}

fn play_badge(painter: &egui::Painter, center: Pos2, radius: f32) {
    painter.circle_filled(center, radius, Color32::from_black_alpha(160));
    let r = radius * 0.5;
    painter.add(egui::Shape::convex_polygon(
        vec![center + vec2(-r * 0.6, -r), center + vec2(r, 0.0), center + vec2(-r * 0.6, r)],
        Color32::WHITE,
        Stroke::NONE,
    ));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crop_fills_the_target_without_stretching() {
        let wide = cover_uv([200, 100], vec2(50.0, 50.0));
        assert!((wide.width() - 0.5).abs() < 1e-5 && (wide.height() - 1.0).abs() < 1e-5);
        let tall = cover_uv([100, 200], vec2(50.0, 50.0));
        assert!((tall.height() - 0.5).abs() < 1e-5 && (tall.width() - 1.0).abs() < 1e-5);
    }

    #[test]
    fn flap_names_the_largest_kinds() {
        let mut s = FolderSummary { images: 12, videos: 3, documents: 1, folders: 2, ..Default::default() };
        assert_eq!(label(&s, false), format!("{} 12   {} 3", Icons::PICTURE, Icons::VIDEO));
        assert_eq!(label(&s, true), format!("{} 12", Icons::PICTURE));
        s = FolderSummary { folders: 4, ..Default::default() };
        assert_eq!(label(&s, false), format!("{} 4", Icons::FOLDER));
        assert_eq!(label(&FolderSummary::default(), false), "Empty");
    }
}
