//! Small widgets in the look of the mockup: segmented controls, toggle buttons and the
//! section headings of the property tabs.

use egui::text::{LayoutJob, TextFormat};
use egui::{Color32, CornerRadius, FontId, Sense, Stroke};

use crate::theme;

const SEGMENT_HOVER: Color32 = Color32::from_rgb(0x33, 0x33, 0x38);
const KEY_HINT: Color32 = Color32::from_rgb(0x8b, 0x8b, 0x90);
const KEY_HINT_ACTIVE: Color32 = Color32::from_rgb(0xbf, 0xe6, 0xf7);

/// One entry of a segmented control.
pub struct Segment<'a, T> {
    pub value: T,
    pub label: &'a str,
    /// Hotkey shown small behind the label ("F1").
    pub key: Option<&'a str>,
    pub tooltip: Option<&'a str>,
}

impl<'a, T> Segment<'a, T> {
    pub fn new(value: T, label: &'a str) -> Self {
        Self {
            value,
            label,
            key: None,
            tooltip: None,
        }
    }

    pub fn key(mut self, key: &'a str) -> Self {
        self.key = Some(key);
        self
    }

    pub fn tooltip(mut self, tooltip: &'a str) -> Self {
        self.tooltip = Some(tooltip);
        self
    }
}

fn segment_text(label: &str, key: Option<&str>, selected: bool) -> LayoutJob {
    let mut job = LayoutJob::default();
    job.append(
        label,
        0.0,
        TextFormat::simple(
            FontId::proportional(12.5),
            if selected {
                Color32::WHITE
            } else {
                theme::TEXT
            },
        ),
    );
    if let Some(key) = key {
        job.append(
            key,
            4.0,
            TextFormat::simple(
                FontId::proportional(10.0),
                if selected { KEY_HINT_ACTIVE } else { KEY_HINT },
            ),
        );
    }
    job
}

/// One button of a segmented control, painted by hand: accent when selected, a quiet
/// hover otherwise. `width` forces a width (equal columns), otherwise the text decides.
fn segment_button(
    ui: &mut egui::Ui,
    selected: bool,
    label: &str,
    key: Option<&str>,
    width: Option<f32>,
) -> egui::Response {
    let galley = ui.painter().layout_job(segment_text(label, key, selected));
    let padding = egui::vec2(8.0, 3.0);
    let size = egui::vec2(
        width.unwrap_or(galley.size().x + 2.0 * padding.x),
        galley.size().y + 2.0 * padding.y,
    );
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    if ui.is_rect_visible(rect) {
        let fill = if selected {
            theme::ACCENT
        } else if response.hovered() {
            SEGMENT_HOVER
        } else {
            Color32::TRANSPARENT
        };
        ui.painter().rect_filled(rect, CornerRadius::same(3), fill);
        let pos = rect.center() - galley.size() * 0.5;
        ui.painter().galley(pos, galley, theme::TEXT);
    }
    response
}

/// Segmented control: exactly one of the entries is selected. Returns `true` when the
/// value changed. With `fill` the control takes the available width in equal columns.
pub fn segmented<T: PartialEq + Copy>(
    ui: &mut egui::Ui,
    value: &mut T,
    segments: &[Segment<'_, T>],
    fill: bool,
) -> bool {
    let mut changed = false;
    let gap = 2.0;
    let column = fill.then(|| {
        let count = segments.len().max(1) as f32;
        ((ui.available_width() - 4.0 - gap * (count - 1.0)) / count).max(20.0)
    });
    egui::Frame::NONE
        .fill(theme::INPUT)
        .corner_radius(CornerRadius::same(5))
        .inner_margin(egui::Margin::same(2))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                for segment in segments {
                    let selected = *value == segment.value;
                    let mut response =
                        segment_button(ui, selected, segment.label, segment.key, column);
                    if let Some(tooltip) = segment.tooltip {
                        response = response.on_hover_text(tooltip);
                    }
                    if response.clicked() && !selected {
                        *value = segment.value;
                        changed = true;
                    }
                }
            });
        });
    changed
}

/// A single on/off button in the style of the top bar.
pub fn toggle_button(ui: &mut egui::Ui, on: &mut bool, label: &str) -> egui::Response {
    let galley = ui.painter().layout_job(segment_text(label, None, *on));
    let padding = egui::vec2(9.0, 5.0);
    let (rect, response) = ui.allocate_exact_size(galley.size() + 2.0 * padding, Sense::click());
    if response.clicked() {
        *on = !*on;
    }
    if ui.is_rect_visible(rect) {
        let fill = if *on {
            theme::ACCENT
        } else if response.hovered() {
            SEGMENT_HOVER
        } else {
            theme::INPUT
        };
        ui.painter().rect_filled(rect, CornerRadius::same(5), fill);
        let pos = rect.center() - galley.size() * 0.5;
        ui.painter().galley(pos, galley, theme::TEXT);
    }
    response
}

/// Section heading of a property tab: small capitals with a line underneath.
pub fn section_heading(ui: &mut egui::Ui, text: &str) {
    ui.add_space(8.0);
    ui.label(
        egui::RichText::new(text)
            .size(11.0)
            .strong()
            .color(theme::TEXT_DIM),
    );
    let (rect, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 1.0), Sense::hover());
    ui.painter().hline(
        rect.x_range(),
        rect.center().y,
        Stroke::new(1.0, theme::LINE),
    );
    ui.add_space(3.0);
}

/// One row of a property tab: a label column of fixed width, then the control.
pub fn field(ui: &mut egui::Ui, label: &str, add_control: impl FnOnce(&mut egui::Ui)) {
    use crate::ui::slider::LABEL_WIDTH;
    ui.horizontal(|ui| {
        let (rect, _) = ui.allocate_exact_size(egui::vec2(LABEL_WIDTH, 22.0), Sense::hover());
        ui.painter().text(
            rect.left_center(),
            egui::Align2::LEFT_CENTER,
            label,
            FontId::proportional(12.5),
            Color32::from_rgb(0xbd, 0xbd, 0xc1),
        );
        add_control(ui);
    });
}

/// Read-only row: label on the left, value on the right.
pub fn read_only(ui: &mut egui::Ui, label: &str, value: &str) {
    ui.horizontal(|ui| {
        ui.label(egui::RichText::new(label).color(theme::TEXT_DIM));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.add(egui::Label::new(value).truncate());
        });
    });
}

/// Explanatory note under a control.
pub fn note(ui: &mut egui::Ui, text: &str) {
    ui.label(egui::RichText::new(text).size(11.5).color(theme::TEXT_DIM));
}

/// A button drawn over a viewport (tools, modes and snap switches of the UV work area):
/// nearly opaque so that it stays readable over any content, accent when it is on. `key`
/// is the hotkey shown small behind the label, `dot` a colour mark before it.
pub fn overlay_button(
    ui: &mut egui::Ui,
    on: bool,
    label: &str,
    key: Option<&str>,
    dot: Option<Color32>,
) -> egui::Response {
    let galley = ui.painter().layout_job(segment_text(label, key, on));
    let lead = if dot.is_some() { 12.0 } else { 0.0 };
    let size = egui::vec2(galley.size().x + lead + 18.0, 27.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    if ui.is_rect_visible(rect) {
        let fill = if on {
            theme::ACCENT
        } else if response.hovered() {
            SEGMENT_HOVER
        } else {
            Color32::from_rgba_unmultiplied(0x15, 0x15, 0x17, 0xee)
        };
        ui.painter().rect_filled(rect, CornerRadius::same(4), fill);
        if let Some(color) = dot {
            ui.painter().circle_filled(
                egui::pos2(rect.left() + 13.0, rect.center().y),
                3.5,
                if on { Color32::WHITE } else { color },
            );
        }
        let pos = egui::pos2(
            rect.left() + 9.0 + lead,
            rect.center().y - galley.size().y * 0.5,
        );
        ui.painter().galley(pos, galley, theme::TEXT);
    }
    response
}
