use std::collections::HashMap;
use std::path::{Path, PathBuf};
use eframe::egui::{self, RichText, ScrollArea};
use crate::app::SortwiseApp;
use crate::ui::style::{self, folder_chip, overlap_heat_row, panel_card, secondary_button};
use sortwise::types::{DuplicateGroup, ScanResult};

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct FolderOverlapEntry {
    pub shared_groups: usize,
    pub shared_bytes: u64,
    pub groups_in_a: usize,
    pub groups_in_b: usize,
    pub overlap_pct: f32,
    pub total_files_in_a: usize,
    pub total_files_in_b: usize,
    pub total_dupes_in_a: usize,
    pub total_dupes_in_b: usize,
}

fn count_physical_files(dir: &Path) -> usize {
    std::fs::read_dir(dir)
        .map(|rd| {
            rd.filter_map(|e| e.ok())
                .filter(|e| e.path().is_file())
                .count()
        })
        .unwrap_or(0)
}

pub fn compute_folder_overlap(
    result: &ScanResult
) -> HashMap<(PathBuf, PathBuf), FolderOverlapEntry> {
    let mut overlap_map: HashMap<(PathBuf, PathBuf), FolderOverlapEntry> = HashMap::new();
    
    // First, count total groups each folder is present in
    let mut folder_group_counts: HashMap<PathBuf, usize> = HashMap::new();
    let mut folder_dupes_counts: HashMap<PathBuf, usize> = HashMap::new();
    
    for g in &result.duplicate_groups {
        let mut folders_in_group = std::collections::HashSet::new();
        for f in &g.files {
            if let Some(parent) = f.path.parent() {
                folders_in_group.insert(parent.to_path_buf());
                *folder_dupes_counts.entry(parent.to_path_buf()).or_insert(0) += 1;
            }
        }
        for folder in folders_in_group {
            *folder_group_counts.entry(folder).or_insert(0) += 1;
        }
    }

    // Now, calculate overlap pairs
    for g in &result.duplicate_groups {
        let mut folders: Vec<PathBuf> = g.files.iter()
            .filter_map(|f| f.path.parent())
            .map(|p| p.to_path_buf())
            .collect();
        folders.sort();
        folders.dedup();

        for i in 0..folders.len() {
            for j in (i + 1)..folders.len() {
                let key = (folders[i].clone(), folders[j].clone());
                let dupes_a = *folder_dupes_counts.get(&folders[i]).unwrap_or(&0);
                let dupes_b = *folder_dupes_counts.get(&folders[j]).unwrap_or(&0);
                let files_a = count_physical_files(&folders[i]);
                let files_b = count_physical_files(&folders[j]);
                
                let entry = overlap_map.entry(key).or_insert(FolderOverlapEntry {
                    shared_groups: 0,
                    shared_bytes: 0,
                    groups_in_a: *folder_group_counts.get(&folders[i]).unwrap_or(&0),
                    groups_in_b: *folder_group_counts.get(&folders[j]).unwrap_or(&0),
                    overlap_pct: 0.0,
                    total_files_in_a: files_a,
                    total_files_in_b: files_b,
                    total_dupes_in_a: dupes_a,
                    total_dupes_in_b: dupes_b,
                });
                entry.shared_groups += 1;
                entry.shared_bytes += g.total_wasted_bytes;
            }
        }
    }

    // Compute percentage values
    for (_, entry) in overlap_map.iter_mut() {
        let min_groups = entry.groups_in_a.min(entry.groups_in_b) as f32;
        if min_groups > 0.0 {
            entry.overlap_pct = (entry.shared_groups as f32 / min_groups) * 100.0;
        }
    }

    overlap_map
}

pub fn folder_intel_section(ui: &mut egui::Ui, app: &SortwiseApp, result: &ScanResult, group_idx: usize) {
    let Some(g) = result.duplicate_groups.get(group_idx) else { return; };
    let mut folders: Vec<PathBuf> = g.files.iter()
        .filter_map(|f| f.path.parent())
        .map(|p| p.to_path_buf())
        .collect();
    folders.sort();
    folders.dedup();

    if folders.len() < 2 {
        ui.add_space(4.0);
        ui.label(RichText::new("ℹ  All copies in this group are in the same folder. Safe to clean.").size(11.5).color(crate::ui::style::pal().text_muted));
        return;
    }

    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.label(RichText::new("Folder Overlap Intelligence:").size(11.0).strong().color(crate::ui::style::pal().text_muted));
        ui.label(RichText::new(format!("Spans {} folders.", folders.len())).size(11.0).color(crate::ui::style::pal().text_muted));
    });
    ui.add_space(2.0);

    for (i, j) in (0..folders.len()).flat_map(|i| ((i + 1)..folders.len()).map(move |j| (i, j))) {
        let key = (folders[i].clone(), folders[j].clone());
        if let Some(entry) = app.folder_overlap.get(&key) {
            let name_a = folders[i].file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| "/".into());
            let name_b = folders[j].file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| "/".into());
            overlap_heat_row(ui, &name_a, &name_b, entry.overlap_pct, entry.shared_groups);
            ui.add_space(1.0);
        }
    }
}

pub fn folder_twins_modal(_ui: &mut egui::Ui, ctx: &egui::Context, app: &mut SortwiseApp, result: &ScanResult) {
    if !app.dedupe_twins_modal_open {
        return;
    }


    let mut close_clicked = false;
    let closed = crate::ui::modal::show(
        ctx,
        "folder_twins",
        "Folder twins overlap",
        crate::ui::modal::ModalSize::Screen,
        |ui| {
            if let Some((folder_a, folder_b, selected_idx)) = app.twins_compare_pair.clone() {
                let name_a = folder_a.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                let name_b = folder_b.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();

                ui.horizontal(|ui| {
                    if secondary_button(ui, "← Back").clicked() {
                        app.twins_compare_pair = None;
                    }
                    ui.add_space(10.0);
                    ui.label(RichText::new(format!("\u{E24A} A: {}  ↔  \u{E24A} B: {}", name_a, name_b))
                        .strong().size(13.0).color(crate::ui::style::pal().text));
                });
                ui.add_space(6.0);

                // Collect all duplicate groups that have a copy in BOTH A and B
                let overlap_groups: Vec<(usize, &DuplicateGroup)> = result.duplicate_groups.iter().enumerate()
                    .filter(|(_, g)| {
                        let has_a = g.files.iter().any(|f| f.path.parent() == Some(&folder_a));
                        let has_b = g.files.iter().any(|f| f.path.parent() == Some(&folder_b));
                        has_a && has_b
                    })
                    .collect();

                if overlap_groups.is_empty() {
                    ui.centered_and_justified(|ui| {
                        ui.label(RichText::new("No matching duplicates between these folders.").size(13.0).color(crate::ui::style::pal().text_muted));
                    });
                    app.twins_compare_pair = None;
                } else {
                    let current_idx = selected_idx.min(overlap_groups.len().saturating_sub(1));
                    // The copies of the current match, in A and in B.
                    let (item_a, item_b) = {
                        let g = overlap_groups[current_idx].1;
                        (
                            g.files.iter().find(|f| f.path.parent() == Some(&folder_a)).map(|f| f.path.clone()),
                            g.files.iter().find(|f| f.path.parent() == Some(&folder_b)).map(|f| f.path.clone()),
                        )
                    };
                    // Opening a pair, or stepping to another match, moves the two panes to it.
                    let shown = (folder_a.clone(), folder_b.clone(), current_idx);
                    if app.twins_shown.as_ref() != Some(&shown) {
                        app.twins_shown = Some(shown);
                        app.dual_ensure_loaded();
                        if app.dual_dir(0) != folder_a {
                            app.dual_navigate(0, folder_a.clone());
                        }
                        if app.dual_dir(1) != folder_b {
                            app.dual_navigate(1, folder_b.clone());
                        }
                        app.dual.active = 0;
                        if let Some(p) = item_a.clone() {
                            app.with_pane(0, |app| app.explorer_focus.show(p));
                        }
                        if let Some(p) = item_b.clone() {
                            app.with_pane(1, |app| app.explorer_focus.show(p));
                        }
                    }

                    let mut step: Option<usize> = None;
                    ui.horizontal(|ui| {
                        if ui.add_enabled(current_idx > 0, egui::Button::new("← Previous")).clicked() {
                            step = Some(current_idx - 1);
                        }
                        ui.label(RichText::new(format!("{} of {} matches", current_idx + 1, overlap_groups.len()))
                            .size(12.0).color(crate::ui::style::pal().text_muted));
                        if ui.add_enabled(current_idx + 1 < overlap_groups.len(), egui::Button::new("Next →")).clicked() {
                            step = Some(current_idx + 1);
                        }
                        ui.add_space(8.0);
                        let name = |p: &Option<PathBuf>| p.as_ref()
                            .and_then(|p| p.file_name())
                            .map(|n| n.to_string_lossy().to_string())
                            .unwrap_or_else(|| "—".into());
                        ui.label(RichText::new(format!("A: {}  ↔  B: {}", name(&item_a), name(&item_b)))
                            .size(12.0).color(crate::ui::style::pal().text));
                    });
                    if let Some(i) = step {
                        app.twins_compare_pair = Some((folder_a.clone(), folder_b.clone(), i));
                    }
                    ui.add_space(6.0);

                    // Trash the ticked copies of this match. Same confirm and last-copy guard as everywhere.
                    let key = (folder_a.clone(), folder_b.clone());
                    let mut sel = app.twins_trash_selections.get(&key).copied().unwrap_or((false, false));
                    let mut trash_now = false;
                    ui.horizontal(|ui| {
                        let ca = ui.checkbox(&mut sel.0, "Trash A copy").changed();
                        let cb = ui.checkbox(&mut sel.1, "Trash B copy").changed();
                        if ca || cb {
                            app.twins_trash_selections.insert(key.clone(), sel);
                        }
                        if crate::ui::style::secondary_button(ui, "Trash ticked copies").clicked() {
                            trash_now = true;
                        }
                    });
                    if trash_now {
                        let mut picks = Vec::new();
                        if sel.0 {
                            picks.extend(item_a.clone());
                        }
                        if sel.1 {
                            picks.extend(item_b.clone());
                        }
                        for path in picks {
                            if is_last_copy(result, &path) {
                                app.apply_errors = Some(format!("Kept {}: it is the last remaining copy.", path.display()));
                                continue;
                            }
                            let yes = rfd::MessageDialog::new()
                                .set_level(rfd::MessageLevel::Warning)
                                .set_title("Trash duplicate file")
                                .set_description(format!("Move\n{}\nto Trash?", path.display()))
                                .set_buttons(rfd::MessageButtons::YesNo)
                                .show();
                            if yes == rfd::MessageDialogResult::Yes {
                                let job_path = path.clone();
                                app.spawn_job(
                                    move || sortwise::resolver::trash_single_path(&job_path),
                                    move |app, outcome| {
                                        if outcome.is_ok() {
                                            let removed = std::collections::HashSet::from([path]);
                                            crate::ui::results_panel::prune_paths_from_results(app, &removed);
                                            app.clear_preview_cache();
                                        }
                                    },
                                );
                            }
                        }
                        app.twins_trash_selections.remove(&key);
                    }
                    ui.add_space(4.0);

                    // The dual pane lives inside this modal. It reads the mode, so it is drawn as
                    // the dual pane for this frame only; the Duplicates page stays underneath.
                    let outer_mode = app.mode;
                    app.mode = crate::app::AppMode::DualPane;
                    crate::ui::dual_panel::dual_panel(app, ui);
                    app.mode = outer_mode;
                }
            } else {
                ui.label(RichText::new("Pairs of folders containing duplicate files. Percentage shows shared duplicate groups relative to the smaller folder's duplicate set. Use the (duplicate/total files) stats to identify exact mirror folders.").size(11.5).color(crate::ui::style::pal().text_muted));
                ui.add_space(8.0);
                
                let mut pairs: Vec<((PathBuf, PathBuf), FolderOverlapEntry)> = app.folder_overlap.iter()
                    .map(|(k, v)| (k.clone(), v.clone()))
                    .collect();
                
                // Sort by overlap percentage descending, then total wasted bytes descending
                pairs.sort_by(|a, b| {
                    b.1.overlap_pct.partial_cmp(&a.1.overlap_pct).unwrap_or(std::cmp::Ordering::Equal)
                        .then_with(|| b.1.shared_bytes.cmp(&a.1.shared_bytes))
                });

                let mut all_a = !pairs.is_empty() && pairs.iter().all(|(k, _)| app.twins_trash_selections.get(k).map(|s| s.0).unwrap_or(false));
                let mut all_b = !pairs.is_empty() && pairs.iter().all(|(k, _)| app.twins_trash_selections.get(k).map(|s| s.1).unwrap_or(false));

                ui.horizontal(|ui| {
                    if ui.checkbox(&mut all_a, "Select All A").changed() {
                        for (k, _) in &pairs {
                            let mut sel = app.twins_trash_selections.get(k).copied().unwrap_or((false, false));
                            sel.0 = all_a;
                            app.twins_trash_selections.insert(k.clone(), sel);
                        }
                    }
                    if ui.checkbox(&mut all_b, "Select All B").changed() {
                        for (k, _) in &pairs {
                            let mut sel = app.twins_trash_selections.get(k).copied().unwrap_or((false, false));
                            sel.1 = all_b;
                            app.twins_trash_selections.insert(k.clone(), sel);
                        }
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let selected_count = app.twins_trash_selections.values().filter(|(a, b)| *a || *b).count();
                        let btn = egui::Button::new(RichText::new(format!("\u{E4A6} Delete Selected ({})", selected_count)).color(crate::ui::style::pal().danger));
                        if ui.add_enabled(selected_count > 0, btn).clicked() {
                            trash_selected_twins(app, result);
                        }
                    });
                });
                ui.add_space(8.0);

                if pairs.is_empty() {
                    ui.centered_and_justified(|ui| {
                        ui.label(RichText::new("No overlapping folders found in duplicate groups.").size(13.0).color(crate::ui::style::pal().text_muted));
                    });
                } else {
                    ScrollArea::vertical()
                        .max_height(320.0)
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            for ((folder_a, folder_b), entry) in pairs {
                                panel_card(ui, |ui| {
                                    ui.vertical(|ui| {
                                        ui.horizontal(|ui| {
                                            let name_a = folder_a.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| "/".into());
                                            let name_b = folder_b.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| "/".into());
                                            
                                            let chip_text_a = format!("{} - ({}/{})", name_a, entry.total_dupes_in_a, entry.total_files_in_a);
                                            let chip_text_b = format!("{} - ({}/{})", name_b, entry.total_dupes_in_b, entry.total_files_in_b);

                                            if folder_chip(ui, &chip_text_a).interact(egui::Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(folder_a.display().to_string()).clicked() {
                                                crate::ui::preview::reveal_in_folder(&folder_a);
                                            }
                                            ui.label(RichText::new("↔").strong().color(crate::ui::style::pal().text_muted));
                                            if folder_chip(ui, &chip_text_b).interact(egui::Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(folder_b.display().to_string()).clicked() {
                                                crate::ui::preview::reveal_in_folder(&folder_b);
                                            }
                                            
                                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                                let bg = if entry.overlap_pct >= 80.0 {
                                                    crate::ui::style::pal().danger_soft
                                                } else if entry.overlap_pct >= 40.0 {
                                                    crate::ui::style::pal().warning_soft
                                                } else {
                                                    crate::ui::style::pal().success_soft
                                                };
                                                let fg = if entry.overlap_pct >= 80.0 {
                                                    crate::ui::style::pal().danger_on_soft
                                                } else if entry.overlap_pct >= 40.0 {
                                                    crate::ui::style::pal().warning_on_soft
                                                } else {
                                                    crate::ui::style::pal().success_on_soft
                                                };
                                                style::pill(ui, &format!("{:.1}% overlap", entry.overlap_pct), fg, bg);
                                            });
                                        });
                                        ui.add_space(4.0);
                                        
                                        ui.label(RichText::new(format!("A: {}", folder_a.display())).size(10.5).color(crate::ui::style::pal().text_muted));
                                        ui.label(RichText::new(format!("B: {}", folder_b.display())).size(10.5).color(crate::ui::style::pal().text_muted));
                                        ui.add_space(4.0);

                                        ui.horizontal(|ui| {
                                            ui.label(RichText::new(format!(
                                                "Shared duplicates: {} groups · Wasted: {}",
                                                entry.shared_groups,
                                                crate::ui::preview::format_bytes(entry.shared_bytes)
                                            )).size(11.5).color(crate::ui::style::pal().text_muted));
                                        });
                                        ui.add_space(4.0);

                                        ui.horizontal(|ui| {
                                            let name_a = folder_a.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| "/".into());
                                            let name_b = folder_b.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| "/".into());
                                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                                if ui.small_button("Compare").on_hover_text(format!("Compare duplicates in {} and {}", name_a, name_b)).clicked() {
                                                    app.twins_compare_pair = Some((folder_a.clone(), folder_b.clone(), 0));
                                                }
                                                let key = (folder_a.clone(), folder_b.clone());
                                                let mut selections = app.twins_trash_selections.get(&key).copied().unwrap_or((false, false));
                                                if ui.checkbox(&mut selections.1, "Trash B").changed() {
                                                    app.twins_trash_selections.insert(key.clone(), selections);
                                                }
                                                if ui.checkbox(&mut selections.0, "Trash A").changed() {
                                                    app.twins_trash_selections.insert(key, selections);
                                                }
                                            });
                                        });
                                    });
                                });
                                ui.add_space(6.0);
                            }
                        });
                }

            }
        },
        // Footer runs right to left: Done (primary).
        |ui| {
            if crate::ui::style::primary_button(ui, "Done").clicked() {
                close_clicked = true;
            }
        },
    );

    app.dedupe_twins_modal_open = !(closed || close_clicked);
}

fn trash_selected_twins(
    app: &mut SortwiseApp,
    result: &ScanResult,
) {
    app.apply_errors = None;
    let mut to_trash = std::collections::HashSet::new();

    for ((folder_a, folder_b), (trash_a, trash_b)) in &app.twins_trash_selections {
        if !trash_a && !trash_b { continue; }

        for g in &result.duplicate_groups {
            let has_a = g.files.iter().any(|f| f.path.parent() == Some(folder_a));
            let has_b = g.files.iter().any(|f| f.path.parent() == Some(folder_b));
            
            if has_a && has_b {
                for f in &g.files {
                    let p = f.path.parent();
                    if *trash_a && p == Some(folder_a) {
                        to_trash.insert(f.path.clone());
                    }
                    if *trash_b && p == Some(folder_b) {
                        to_trash.insert(f.path.clone());
                    }
                }
            }
        }
    }

    // Never empty a group: if every copy of a file was selected, the keep copy stays.
    let mut protected = 0usize;
    for g in &result.duplicate_groups {
        let existing: Vec<&PathBuf> = g
            .files
            .iter()
            .map(|f| &f.path)
            .filter(|p| p.symlink_metadata().is_ok())
            .collect();
        if !existing.is_empty() && existing.iter().all(|p| to_trash.contains(*p)) {
            let keep = g
                .files
                .get(g.keep_index)
                .map(|f| &f.path)
                .filter(|p| existing.contains(p))
                .unwrap_or(existing[0]);
            to_trash.remove(keep);
            protected += 1;
        }
    }
    if protected > 0 {
        app.apply_errors = Some(format!(
            "{protected} file(s) were selected on both sides; their keep copy was not trashed."
        ));
    }

    if to_trash.is_empty() {
        app.apply_message = Some("No duplicates selected to delete.".into());
        return;
    }

    use rfd::{MessageDialog, MessageLevel, MessageButtons, MessageDialogResult};
    use sortwise::resolver::trash_batch;

    let yes = MessageDialog::new()
        .set_level(MessageLevel::Warning)
        .set_title("Delete Overlapping Duplicates")
        .set_description(format!("Move {} selected duplicate files to Trash?", to_trash.len()))
        .set_buttons(MessageButtons::YesNo)
        .show();

    if yes == MessageDialogResult::Yes {
        let paths_vec: Vec<PathBuf> = to_trash.into_iter().collect();

        app.apply_message = Some(format!("Moving {} duplicate file(s) to Trash…", paths_vec.len()));
        let job_paths = paths_vec.clone();
        app.spawn_job(
            move || trash_batch(&job_paths),
            move |app, result| match result {
                Ok(trashed) => {
                    let paths_removed: std::collections::HashSet<PathBuf> = trashed.into_iter().collect();
                    crate::ui::results_panel::prune_paths_from_results(app, &paths_removed);
                    app.clear_preview_cache();
                    app.twins_trash_selections.clear();
                    app.apply_message = Some(format!("Removed {} duplicate file(s) in one batch.", paths_removed.len()));
                }
                Err(e) => {
                    app.apply_errors = Some(format!("Batch trash error: {}", e));
                }
            },
        );
    }
}


/// True when `path` is the only copy of its duplicate group still on disk.
fn is_last_copy(result: &ScanResult, path: &std::path::Path) -> bool {
    result
        .duplicate_groups
        .iter()
        .find(|g| g.files.iter().any(|f| f.path == path))
        .map(|g| {
            !g.files
                .iter()
                .any(|f| f.path != path && f.path.symlink_metadata().is_ok())
        })
        .unwrap_or(false)
}
