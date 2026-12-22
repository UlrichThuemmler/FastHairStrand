//! Window chrome: top bar, status bar, help, notices and the small widgets they share.

pub mod color_picker;
pub mod confirm_delete;
pub mod curves;
pub mod hdri_picker;
pub mod help;
pub mod mcp_info;
pub mod notices;
pub mod sample_picker;
pub mod slider;
pub mod status_bar;
#[cfg(test)]
pub mod test_harness;
pub mod top_bar;
pub mod unsaved;
pub mod widgets;

use egui::{Color32, FontId};

use crate::theme;

/// Label in the lower left corner of a viewport, with a shadow so that it stays readable
/// over any content.
pub fn viewport_label(painter: &egui::Painter, rect: egui::Rect, text: &str) {
    let font = FontId::proportional(11.5);
    // Cut off with an ellipsis rather than at the edge of the viewport: in the split view
    // the 3D viewport is narrow, and the German hints are longer.
    let width = (rect.width() - 20.0).max(0.0);
    let layout = |color: Color32| {
        let mut job =
            egui::text::LayoutJob::simple_singleline(text.to_owned(), font.clone(), color);
        job.wrap = egui::text::TextWrapping::truncate_at_width(width);
        painter.layout_job(job)
    };
    let shadow = layout(Color32::from_black_alpha(200));
    let galley = layout(theme::VIEWPORT_LABEL);
    let pos = rect.left_bottom() + egui::vec2(10.0, -8.0 - galley.size().y);
    painter.galley(
        pos + egui::vec2(0.0, 1.0),
        shadow,
        Color32::from_black_alpha(200),
    );
    painter.galley(pos, galley, theme::VIEWPORT_LABEL);
}
