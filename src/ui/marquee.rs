//! Rubber-band selection for the Explorer and the Dual pane: drag a rectangle over a listing to
//! tick what it touches, as in desktop file managers. Off inside the Folder Contents modal. Cmd/Ctrl or Shift keeps the existing ticks.
//!
//! Rows report themselves with [`item`] while they are drawn, then [`finish`] handles the
//! pointer once the scroll area is laid out. Rows scrolled out of view keep their state.
use crate::app::{AppMode, SortwiseApp};
use crate::ui::style::pal;
use eframe::egui::{self, Pos2, Rect, Vec2};
use std::collections::HashSet;
use std::path::{Path, PathBuf};

/// Pointer travel before a press counts as a drag; the same distance egui uses for a click.
const DRAG_MIN: f32 = 6.0;
/// Strip at the right edge left to the scroll bar.
const SCROLL_BAR_W: f32 = 12.0;

#[derive(Default)]
pub struct Marquee {
    drag: Option<Drag>,
    /// A row was under the pointer this frame.
    on_item: bool,
}

struct Drag {
    /// Press position in content coordinates, so it stays put while the list scrolls.
    anchor: Vec2,
    press: Pos2,
    base: HashSet<PathBuf>,
    hits: HashSet<PathBuf>,
    /// Rectangle on screen, as of the last frame.
    rect: Rect,
    moved: bool,
    started_on_item: bool,
    keep: bool,
}

/// Report a drawn row or tile.
pub fn item(app: &mut SortwiseApp, ui: &egui::Ui, path: &Path, rect: Rect) {
    if !active(app) {
        return;
    }
    let marquee = &mut app.explorer_marquee;
    if ui.input(|i| i.pointer.interact_pos()).is_some_and(|p| rect.contains(p) && ui.clip_rect().contains(p)) {
        marquee.on_item = true;
    }
    if let Some(drag) = marquee.drag.as_mut().filter(|d| d.moved) {
        if drag.rect.intersects(rect) {
            drag.hits.insert(path.to_path_buf());
        } else {
            drag.hits.remove(path);
        }
    }
}

/// Handle the pointer for the listing just drawn.
pub fn finish<R>(app: &mut SortwiseApp, ui: &mut egui::Ui, out: &egui::scroll_area::ScrollAreaOutput<R>) {
    if !active(app) {
        return;
    }
    let area = out.inner_rect;
    let origin = area.min.to_vec2() - out.state.offset;
    let on_item = std::mem::take(&mut app.explorer_marquee.on_item);
    let (pressed, down, pointer, keep) = ui.input(|i| {
        (
            i.pointer.primary_pressed(),
            i.pointer.primary_down(),
            i.pointer.interact_pos(),
            i.modifiers.command || i.modifiers.shift,
        )
    });

    if pressed {
        // Menus, dialogs and the preview are other layers; a press there is not ours.
        let inside = pointer.filter(|&p| {
            area.contains(p) && p.x < area.right() - SCROLL_BAR_W && ui.ctx().layer_id_at(p) == Some(ui.layer_id())
        });
        app.explorer_marquee.drag = inside.map(|press| Drag {
            anchor: press.to_vec2() - origin,
            press,
            base: if keep { ticks(app).clone() } else { HashSet::new() },
            hits: HashSet::new(),
            rect: Rect::from_min_max(press, press),
            moved: false,
            started_on_item: on_item,
            keep,
        });
    }

    let Some(mut drag) = app.explorer_marquee.drag.take() else {
        return;
    };
    if let Some(p) = pointer {
        drag.moved |= p.distance(drag.press) > DRAG_MIN;
        let end = p.clamp(area.min, area.max);
        drag.rect = Rect::from_two_pos((drag.anchor + origin).to_pos2(), end);
    }
    if drag.moved {
        let selection: HashSet<PathBuf> = drag.base.union(&drag.hits).cloned().collect();
        *ticks(app) = selection;
    }

    if !down {
        // A plain click on empty space clears the ticks.
        if !drag.moved && !drag.started_on_item && !drag.keep {
            ticks(app).clear();
        }
        return;
    }

    if drag.moved {
        let painter = ui.painter().with_clip_rect(area);
        painter.rect_filled(drag.rect, 2.0, pal().accent.gamma_multiply(0.12));
        painter.rect_stroke(drag.rect, 2.0, egui::Stroke::new(1.0, pal().accent));
        // Holding the pointer at or past an edge scrolls the list.
        if let Some(p) = pointer {
            let past = (p.y - (area.bottom() - 16.0)).max(0.0) - ((area.top() + 16.0) - p.y).max(0.0);
            if past != 0.0 {
                let mut state = out.state;
                let max = (out.content_size.y - area.height()).max(0.0);
                let step = past.signum() * (past.abs() * 0.8 + 6.0).min(60.0);
                state.offset.y = (state.offset.y + step).clamp(0.0, max);
                state.store(ui.ctx(), out.id);
            }
        }
        ui.ctx().request_repaint();
    }
    app.explorer_marquee.drag = Some(drag);
}

/// Marquee runs on the Explorer listings, in either layout, but not over the folder modal.
fn active(app: &SortwiseApp) -> bool {
    matches!(app.mode, AppMode::Explorer | AppMode::DualPane) && !app.folder_modal_open
}

/// The set the tick boxes show: search results keep their own.
fn ticks(app: &mut SortwiseApp) -> &mut HashSet<PathBuf> {
    if app.explorer_is_recursive_search {
        &mut app.explorer_search_checked
    } else {
        &mut app.explorer_multi
    }
}
