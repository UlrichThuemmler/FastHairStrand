// Source: MeshInspector, src/ui/help.rs (MIT, same author).
// Adapted for FastHairStrand: a modal with a two-column table as in the mockup instead of
// a list painted into the viewport.

//! Hotkey overview ("?" in the top bar, F10).

use crate::i18n::tr;
use crate::theme;

/// Width of the description column in points.
const ACTION_WIDTH: f32 = 560.0;

/// Shows the overview while `open` is set; Escape, the close button or a click outside
/// close it.
pub fn show(ctx: &egui::Context, open: &mut bool) {
    if !*open {
        return;
    }
    let texts = tr();
    let modal = egui::Modal::new(egui::Id::new("hotkey_help")).show(ctx, |ui| {
        ui.horizontal(|ui| {
            ui.strong(texts.help_title);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                // The multiplication sign is in egui's default font, the heavy cross is not.
                if ui.button("×").clicked() {
                    ui.close();
                }
            });
        });
        ui.separator();
        // Long descriptions wrap inside their column and the list scrolls, so that the
        // overview also fits a small window.
        let max_height = (ui.ctx().content_rect().height() - 140.0).max(160.0);
        egui::ScrollArea::vertical()
            .max_height(max_height)
            // Take the room up to that height; without this the list stays a small window.
            .min_scrolled_height(max_height)
            .show(ui, |ui| {
                egui::Grid::new("hotkey_table")
                    .num_columns(2)
                    .spacing([18.0, 7.0])
                    .show(ui, |ui| {
                        for (key, action) in texts.controls {
                            ui.label(
                                egui::RichText::new(*key)
                                    .monospace()
                                    .color(theme::ACCENT_BRIGHT),
                            );
                            ui.scope(|ui| {
                                ui.set_max_width(ACTION_WIDTH);
                                ui.add(egui::Label::new(*action).wrap());
                            });
                            ui.end_row();
                        }
                    });
            });
    });
    if modal.should_close() {
        *open = false;
    }
}
