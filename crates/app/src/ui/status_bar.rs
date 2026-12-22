//! Status bar at the bottom (spec `LAY-2`): hint for the current tool on the left; UV
//! coordinates, zoom, undo state and MCP state on the right.

use crate::i18n::tr;
use crate::theme;

pub const HEIGHT: f32 = 24.0;

pub struct Status<'a> {
    /// What the active tool does in the active mode.
    pub hint: &'a str,
    /// UV coordinate under the pointer in the UV work area.
    pub uv: Option<glam::Vec2>,
    pub zoom_percent: u32,
    pub undo: usize,
    pub redo: usize,
    /// Address of the MCP server next to the window (`--mcp-port`), if it runs.
    pub mcp: Option<&'a str>,
}

pub fn show(ui: &mut egui::Ui, status: &Status<'_>) {
    let texts = tr();
    let dim = |text: String| egui::RichText::new(text).size(11.5).color(theme::TEXT_DIM);
    ui.horizontal_centered(|ui| {
        ui.spacing_mut().item_spacing.x = 14.0;
        // Right to left first, so that the hint on the left gets what remains and is cut
        // off rather than pushing the values out of the window.
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 5.0;
            let (text, color) = match status.mcp {
                Some(url) => (format!("MCP {url}"), theme::MCP_ON),
                None => (texts.status_mcp_off.to_owned(), theme::MCP_OFF),
            };
            ui.label(egui::RichText::new(text).size(11.5).color(color))
                .on_hover_text(texts.status_mcp_tip);
            // Status dot, painted: the bullet glyph is not in egui's default font.
            let (dot, _) = ui.allocate_exact_size(egui::vec2(7.0, 7.0), egui::Sense::hover());
            ui.painter().circle_filled(dot.center(), 3.0, color);
            ui.spacing_mut().item_spacing.x = 14.0;
            ui.add_space(9.0);
            ui.label(dim(texts.status_undo(status.undo, status.redo)));
            ui.label(dim(texts.status_zoom(status.zoom_percent)));
            if let Some(uv) = status.uv {
                ui.label(dim(texts.status_uv(uv.x, uv.y)));
            }
            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                ui.add(egui::Label::new(dim(status.hint.to_owned())).truncate());
            });
        });
    });
}
