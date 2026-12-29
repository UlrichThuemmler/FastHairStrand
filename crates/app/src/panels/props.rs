//! Building blocks the property tabs share: sliders bound to a property of the selection,
//! text fields with an edit buffer, rows of buttons and the preset chips.
//!
//! Every control writes through `Session::set_prop`, so a change reaches all selected
//! elements (`IN-4`) and becomes a command. A slider drag and a run of typing are one undo
//! step each (`UV-14`).

use egui::{Align, Color32, FontId, Sense, Stroke, StrokeKind};
use fhs_core::modifier::ParamInfo;
use serde_json::{json, Value};

use crate::i18n::tr;
use crate::session::{PresetRef, PropTarget, Session};
use crate::theme;
use crate::ui::slider::{
    number_field, row_label, value_slider, SliderEvent, SliderRange, NUMBER_WIDTH,
};

/// Looks a parameter up in one of the tables of `fhs_core::ranges`.
pub fn param(table: &'static [ParamInfo], key: &str) -> &'static ParamInfo {
    table
        .iter()
        .find(|p| p.key == key)
        // The keys are literals of this crate, checked by `tabs_use_known_parameters`.
        .unwrap_or(&table[0])
}

/// Whole numbers go into the project as integers (`count`, `seed`, `pad`).
fn json_number(value: f64, step: f64) -> Value {
    if step >= 1.0 && step.fract() == 0.0 {
        json!(value.round() as i64)
    } else {
        json!(value)
    }
}

/// A slider row for a property with its own range, label and hint.
#[allow(clippy::too_many_arguments)]
pub fn slider_with(
    ui: &mut egui::Ui,
    session: &mut Session,
    target: &PropTarget,
    key: &str,
    label: &str,
    hint: Option<&str>,
    range: (f64, f64, f64),
    value: f64,
) {
    slider_row(ui, session, target, key, label, hint, range, value, false);
}

/// A slider row for a parameter whose range is a limit (the pigment values, `COL-7`): a
/// typed value outside it becomes the nearest end, and the slider keeps its range.
pub fn slider_limited(
    ui: &mut egui::Ui,
    session: &mut Session,
    target: &PropTarget,
    info: &ParamInfo,
    value: f64,
) {
    let texts = tr();
    slider_row(
        ui,
        session,
        target,
        info.key,
        texts.label(info.label),
        texts.hint(info.label),
        (info.min, info.max, info.step),
        value,
        true,
    );
}

#[allow(clippy::too_many_arguments)]
fn slider_row(
    ui: &mut egui::Ui,
    session: &mut Session,
    target: &PropTarget,
    key: &str,
    label: &str,
    hint: Option<&str>,
    (min, default_max, step): (f64, f64, f64),
    value: f64,
    limited: bool,
) {
    let max = if limited {
        default_max
    } else {
        session.slider_max(target, key, default_max, value)
    };
    // A slider that reaches below zero (Translate X, an angle) takes typed values below
    // its lower end as well; the track then starts at the value.
    let min = if min < 0.0 && !limited {
        min.min(value)
    } else {
        min
    };
    let output = value_slider(
        ui,
        (format!("{target:?}"), key),
        label,
        hint,
        value,
        SliderRange { min, max, step },
    );
    match output.event {
        Some(SliderEvent::Dragged(v)) => {
            session.set_prop(target, key, json_number(v, step), true);
        }
        Some(SliderEvent::Clicked(v)) => {
            session.set_prop(target, key, json_number(v, step), false);
        }
        Some(SliderEvent::Typed(v)) if limited => {
            session.set_prop(target, key, json_number(v.clamp(min, max), step), true);
        }
        Some(SliderEvent::Typed(v)) => {
            // A value above the maximum becomes the new end of this slider (`IN-3`).
            session.note_typed_value(target, key, default_max, v);
            session.set_prop(target, key, json_number(v, step), true);
        }
        None => {}
    }
    if output.finished {
        session.editor.break_coalescing();
    }
}

/// A slider row for a parameter of the core's tables; label and hint come from i18n.
pub fn slider(
    ui: &mut egui::Ui,
    session: &mut Session,
    target: &PropTarget,
    info: &ParamInfo,
    value: f64,
) {
    let texts = tr();
    slider_with(
        ui,
        session,
        target,
        info.key,
        texts.label(info.label),
        texts.hint(info.label),
        (info.min, info.max, info.step),
        value,
    );
}

/// Like [`slider`] with another step (rotation fields while 5° snapping is on).
pub fn slider_stepped(
    ui: &mut egui::Ui,
    session: &mut Session,
    target: &PropTarget,
    info: &ParamInfo,
    step: f64,
    value: f64,
) {
    let texts = tr();
    slider_with(
        ui,
        session,
        target,
        info.key,
        texts.label(info.label),
        texts.hint(info.label),
        (info.min, info.max, step),
        value,
    );
}

/// Text of a text field while it has the keyboard.
#[derive(Clone, Default)]
struct TextEdit(String);

/// A text field that shows `current` and keeps its own text while it is being edited.
/// Returns the new text when it changed and whether the field was left.
pub fn text_field(
    ui: &mut egui::Ui,
    id_salt: impl std::hash::Hash + std::fmt::Debug,
    current: &str,
    width: f32,
    hint: Option<&str>,
) -> (Option<String>, bool) {
    let id = ui.make_persistent_id(id_salt);
    let mut text = ui
        .data(|d| d.get_temp::<TextEdit>(id))
        .map_or_else(|| current.to_owned(), |edit| edit.0);
    let mut edit = egui::TextEdit::singleline(&mut text)
        .id(id)
        .desired_width(width - 10.0)
        .margin(egui::Margin::symmetric(5, 2))
        .font(FontId::proportional(12.5));
    if let Some(hint) = hint {
        edit = edit.hint_text(hint.to_owned());
    }
    let response = ui.add(edit);
    let mut changed = None;
    if response.has_focus() || response.lost_focus() {
        if response.changed() {
            changed = Some(text.clone());
        }
        if response.lost_focus() {
            ui.data_mut(|d| d.remove_temp::<TextEdit>(id));
        } else {
            ui.data_mut(|d| d.insert_temp(id, TextEdit(text)));
        }
    }
    (changed, response.lost_focus())
}

/// A row "label – text field" that writes a text property of the selection. Empty text is
/// not written, so a name can be cleared and typed anew.
pub fn text_prop(
    ui: &mut egui::Ui,
    session: &mut Session,
    target: &PropTarget,
    key: &str,
    label: &str,
    current: &str,
    allow_empty: bool,
) {
    ui.horizontal(|ui| {
        row_label(ui, label);
        let width = ui.available_width();
        let (changed, left) = text_field(ui, (format!("{target:?}"), key), current, width, None);
        if let Some(text) = changed {
            if allow_empty || !text.trim().is_empty() {
                session.set_prop(target, key, text, true);
            }
        }
        if left {
            session.editor.break_coalescing();
        }
    });
}

/// A row with a label and a number field over the remaining width (the seed).
pub fn number_prop(
    ui: &mut egui::Ui,
    session: &mut Session,
    target: &PropTarget,
    key: &str,
    label: &str,
    value: f64,
    trailing: impl FnOnce(&mut egui::Ui, &mut Session),
) {
    ui.horizontal(|ui| {
        row_label(ui, label);
        let id = ui.make_persistent_id((format!("{target:?}"), key));
        let (typed, left) = number_field(
            ui,
            id,
            value,
            Some(0.0),
            1.0,
            NUMBER_WIDTH + 30.0,
            Align::LEFT,
        );
        if let Some(v) = typed {
            session.set_prop(target, key, json_number(v, 1.0), true);
        }
        if left {
            session.editor.break_coalescing();
        }
        trailing(ui, session);
    });
}

/// One button of a button row.
pub struct RowButton<'a> {
    pub label: &'a str,
    pub tip: Option<&'a str>,
    pub enabled: bool,
    /// Drawn in the accent colour: a primary action or a switch that is on.
    pub accent: bool,
}

impl<'a> RowButton<'a> {
    pub fn new(label: &'a str) -> Self {
        Self {
            label,
            tip: None,
            enabled: true,
            accent: false,
        }
    }

    pub fn tip(mut self, tip: &'a str) -> Self {
        self.tip = Some(tip);
        self
    }

    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    pub fn accent(mut self, accent: bool) -> Self {
        self.accent = accent;
        self
    }
}

/// A row of buttons of equal width over the whole tab. Returns the index of the clicked one.
pub fn button_row(ui: &mut egui::Ui, buttons: &[RowButton<'_>]) -> Option<usize> {
    let mut clicked = None;
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        let gap = 5.0;
        ui.spacing_mut().item_spacing.x = gap;
        let count = buttons.len().max(1) as f32;
        let width = ((ui.available_width() - gap * (count - 1.0)) / count).max(20.0);
        for (index, spec) in buttons.iter().enumerate() {
            let mut button = egui::Button::new(spec.label);
            if spec.accent {
                button = button.fill(theme::ACCENT);
            }
            let mut response = ui
                .add_enabled_ui(spec.enabled, |ui| ui.add_sized([width, 23.0], button))
                .inner;
            if let Some(tip) = spec.tip {
                response = response.on_hover_text(tip).on_disabled_hover_text(tip);
            }
            if response.clicked() {
                clicked = Some(index);
            }
        }
    });
    ui.add_space(4.0);
    clicked
}

/// The note that every change applies to all selected elements (`IN-4`).
pub fn multi_note(ui: &mut egui::Ui, count: usize, what: &str) {
    if count > 1 {
        crate::ui::widgets::note(ui, &tr().multi_selection(count, what));
    }
}

/// Text in the middle of an empty tab.
pub fn empty(ui: &mut egui::Ui, text: &str) {
    ui.add_space(22.0);
    ui.vertical_centered(|ui| {
        ui.label(egui::RichText::new(text).color(theme::TEXT_DIM));
    });
    ui.add_space(10.0);
}

/// What a click on a preset chip asks for.
enum ChipAction {
    Apply(PresetRef),
    Delete(PresetRef),
}

/// Colours of a swatch: root and tip of a colour preset.
fn swatch(painter: &egui::Painter, rect: egui::Rect, root: Color32, tip: Color32) {
    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(rect.left_top(), root);
    mesh.colored_vertex(rect.right_top(), tip);
    mesh.colored_vertex(rect.right_bottom(), tip);
    mesh.colored_vertex(rect.left_bottom(), root);
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    painter.add(egui::Shape::mesh(mesh));
    painter.rect_stroke(
        rect,
        2.0,
        Stroke::new(1.0, Color32::from_black_alpha(0x88)),
        StrokeKind::Inside,
    );
}

pub fn parse_color(hex: &str) -> Color32 {
    let [r, g, b] = fhs_core::color::parse_hex_color(hex).unwrap_or([0x80, 0x80, 0x80]);
    Color32::from_rgb(r, g, b)
}

/// One chip: swatch or strand mark, name and a delete cross. Click applies, dragging
/// carries the preset to the UV space or the outliner.
fn chip(
    ui: &mut egui::Ui,
    preset: PresetRef,
    name: &str,
    colors: Option<(Color32, Color32)>,
    tip: &str,
    // The current preset (`COL-4`, `OBJ-14`): drawn with a frame in the accent colour.
    current: bool,
) -> Option<ChipAction> {
    let font = FontId::proportional(12.0);
    let galley = ui
        .painter()
        .layout_no_wrap(name.to_owned(), font, theme::TEXT);
    let lead = if colors.is_some() { 34.0 } else { 14.0 };
    let size = egui::vec2(2.0 + lead + 5.0 + galley.size().x + 5.0 + 14.0, 22.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click_and_drag());
    let cross_rect = egui::Rect::from_min_max(
        egui::pos2(rect.right() - 15.0, rect.top()),
        rect.right_bottom(),
    );
    let cross = ui
        .interact(cross_rect, response.id.with("delete"), Sense::click())
        .on_hover_text(tr().preset_delete_tip);
    let response = response.on_hover_text(tip);
    if response.drag_started() {
        egui::DragAndDrop::set_payload(ui.ctx(), preset);
    }
    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        painter.rect_filled(rect, 3.0, theme::BUTTON);
        if current {
            painter.rect_filled(rect, 3.0, theme::ACCENT.gamma_multiply(0.45));
            painter.rect_stroke(
                rect,
                3.0,
                Stroke::new(2.0, theme::ACCENT_BRIGHT),
                StrokeKind::Inside,
            );
        } else if response.hovered() || response.dragged() {
            painter.rect_stroke(
                rect,
                3.0,
                Stroke::new(1.0, theme::ACCENT_BRIGHT),
                StrokeKind::Inside,
            );
        }
        let lead_rect = egui::Rect::from_min_size(
            egui::pos2(rect.left() + 2.0, rect.center().y - 8.0),
            egui::vec2(lead, 16.0),
        );
        match colors {
            Some((root, tip_color)) => swatch(painter, lead_rect, root, tip_color),
            None => {
                // Three short waves in the strand colour.
                let stroke = Stroke::new(1.1, theme::STRAND);
                for dy in [-3.0, 0.0, 3.0] {
                    let at = |dx: f32, y: f32| lead_rect.center() + egui::vec2(dx, dy + y);
                    painter.add(egui::epaint::CubicBezierShape::from_points_stroke(
                        [at(-5.0, 0.8), at(-2.0, -2.0), at(2.0, 2.0), at(5.0, -0.8)],
                        false,
                        Color32::TRANSPARENT,
                        stroke,
                    ));
                }
            }
        }
        painter.galley(
            egui::pos2(
                lead_rect.right() + 5.0,
                rect.center().y - galley.size().y * 0.5,
            ),
            galley,
            theme::TEXT,
        );
        let cross_color = if cross.hovered() {
            Color32::WHITE
        } else {
            theme::TEXT_DIM
        };
        let c = cross_rect.center();
        let stroke = Stroke::new(1.2, cross_color);
        painter.line_segment(
            [c + egui::vec2(-3.0, -3.0), c + egui::vec2(3.0, 3.0)],
            stroke,
        );
        painter.line_segment(
            [c + egui::vec2(-3.0, 3.0), c + egui::vec2(3.0, -3.0)],
            stroke,
        );
    }
    if cross.clicked() {
        Some(ChipAction::Delete(preset))
    } else if response.clicked() {
        Some(ChipAction::Apply(preset))
    } else {
        None
    }
}

/// Label at the pointer while a preset is dragged.
fn preset_drag_label(ui: &egui::Ui, session: &Session) {
    let Some(preset) = egui::DragAndDrop::payload::<PresetRef>(ui.ctx()) else {
        return;
    };
    let Some(pointer) = ui.input(|i| i.pointer.interact_pos()) else {
        return;
    };
    let name = match *preset {
        PresetRef::Color(i) => session.presets.colors.get(i).map(|p| p.name.clone()),
        PresetRef::Strand(i) => session.presets.strands.get(i).map(|p| p.name.clone()),
    };
    let Some(name) = name else { return };
    let painter = ui.ctx().layer_painter(egui::LayerId::new(
        egui::Order::Tooltip,
        egui::Id::new("preset_drag_label"),
    ));
    let galley = painter.layout_no_wrap(name, FontId::proportional(12.0), Color32::WHITE);
    let rect = egui::Rect::from_min_size(
        pointer + egui::vec2(12.0, 10.0),
        galley.size() + egui::vec2(12.0, 6.0),
    );
    painter.rect_filled(rect, 3.0, theme::ACCENT);
    painter.galley(rect.min + egui::vec2(6.0, 3.0), galley, Color32::WHITE);
    ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
}

/// The chips of the colour or strand presets with the row to save a new one (`OBJ-11`).
pub fn preset_chips(
    ui: &mut egui::Ui,
    session: &mut Session,
    strand_presets: bool,
    can_save: bool,
    name: &mut String,
) {
    let texts = tr();
    crate::ui::widgets::section_heading(
        ui,
        if strand_presets {
            texts.heading_strand_presets
        } else {
            texts.heading_color_presets
        },
    );
    let mut action = None;
    let count = if strand_presets {
        session.presets.strands.len()
    } else {
        session.presets.colors.len()
    };
    // The preset applied last to the strand the tab shows (`COL-4`, `OBJ-14`).
    let current = if strand_presets {
        session.current_strand_preset()
    } else {
        session.current_color_preset()
    };
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(5.0, 5.0);
        for index in 0..count {
            let clicked = if strand_presets {
                let preset = &session.presets.strands[index];
                let is_current = current == Some(index);
                chip(
                    ui,
                    PresetRef::Strand(index),
                    &preset.name,
                    None,
                    if is_current {
                        texts.current_strand_preset_tip()
                    } else {
                        texts.strand_preset_tip
                    },
                    is_current,
                )
            } else {
                let preset = &session.presets.colors[index];
                // What the preset looks like on a strand: its two colours, or the colour
                // of its pigment under its tints (`COL-7`).
                let (root, tip) = preset.v.swatch();
                let rgb = |c: [u8; 3]| Color32::from_rgb(c[0], c[1], c[2]);
                let (root, tip) = (rgb(root), rgb(tip));
                let is_current = current == Some(index);
                chip(
                    ui,
                    PresetRef::Color(index),
                    &preset.name,
                    Some((root, tip)),
                    if is_current {
                        texts.current_preset_tip()
                    } else {
                        texts.color_preset_tip
                    },
                    is_current,
                )
            };
            if clicked.is_some() {
                action = clicked;
            }
        }
        if count == 0 {
            crate::ui::widgets::note(ui, texts.no_presets);
        }
    });
    preset_drag_label(ui, session);
    match action {
        Some(ChipAction::Apply(PresetRef::Color(i))) => session.click_color_preset(i),
        Some(ChipAction::Apply(PresetRef::Strand(i))) => session.click_strand_preset(i),
        Some(ChipAction::Delete(preset)) => session.delete_preset(preset),
        None => {}
    }
    if can_save {
        // "Update Preset" (`COL-4`, `OBJ-14`): what the tab shows goes back into the current
        // preset. Highlighted while the strand has other values than the preset holds.
        let name = current.and_then(|index| {
            if strand_presets {
                session.presets.strands.get(index).map(|p| p.name.clone())
            } else {
                session.presets.colors.get(index).map(|p| p.name.clone())
            }
        });
        let differs = if strand_presets {
            session.strand_preset_differs()
        } else {
            session.color_preset_differs()
        };
        let tip = match (&name, strand_presets) {
            (Some(name), true) => texts.update_strand_preset_tip(name, differs),
            (Some(name), false) => texts.update_preset_tip(name, differs),
            (None, true) => texts.update_strand_preset_none_tip.to_owned(),
            (None, false) => texts.update_preset_none_tip.to_owned(),
        };
        let button = RowButton::new(texts.button_update_preset)
            .enabled(name.is_some())
            .accent(differs)
            .tip(&tip);
        if button_row(ui, &[button]).is_some() {
            if strand_presets {
                session.update_strand_preset();
            } else {
                session.update_color_preset();
            }
        }
    }
    if can_save {
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            let button = if strand_presets {
                texts.save_strand_preset
            } else {
                texts.save_color_preset
            };
            let button_width = 168.0_f32.min(ui.available_width() * 0.6);
            ui.add(
                egui::TextEdit::singleline(name)
                    .hint_text(texts.preset_name_hint)
                    .desired_width((ui.available_width() - button_width - 16.0).max(40.0))
                    .margin(egui::Margin::symmetric(5, 2)),
            );
            if ui
                .add_sized([button_width, 23.0], egui::Button::new(button))
                .clicked()
            {
                if strand_presets {
                    session.save_strand_preset(name);
                } else {
                    session.save_color_preset(name);
                }
                name.clear();
            }
        });
    }
    crate::ui::widgets::note(
        ui,
        if strand_presets {
            texts.strand_presets_note
        } else {
            texts.color_presets_note
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use fhs_core::ranges;

    #[test]
    fn tabs_use_known_parameters() {
        for key in ["u", "v", "rot", "w", "h"] {
            assert_eq!(param(&ranges::CARD_PARAMS, key).key, key);
        }
        for key in [
            "count",
            "fan",
            "rootEnd",
            "tipStart",
            "rootBias",
            "tipBias",
            "thickRoot",
            "thickTip",
            "thickRand",
        ] {
            assert_eq!(param(&ranges::STRAND_SHAPE_PARAMS, key).key, key);
        }
        for key in ["pos", "spread", "offV", "length", "rot"] {
            assert_eq!(param(&ranges::STRAND_IN_CARD_PARAMS, key).key, key);
        }
        for key in ["pos", "spread", "offV", "length"] {
            assert_eq!(param(&ranges::STRAND_ON_SPLINE_PARAMS, key).key, key);
        }
        for key in ["gradPos", "gradLen", "valVar", "hueVar", "spec"] {
            assert_eq!(param(&ranges::COLOR_PARAMS, key).key, key);
        }
        for key in ["melanin", "redness", "melaninVar", "saturation"] {
            assert_eq!(param(&ranges::PIGMENT_PARAMS, key).key, key);
        }
        for key in ["u", "v", "tangentAngle", "tangentIn", "tangentOut"] {
            assert_eq!(param(&ranges::POINT_PARAMS, key).key, key);
        }
        assert_eq!(param(&ranges::BAKE_PARAMS, "pad").key, "pad");
    }

    #[test]
    fn whole_numbers_are_written_as_integers() {
        assert_eq!(json_number(300.0, 1.0), json!(300));
        assert_eq!(json_number(0.25, 0.001), json!(0.25));
        assert_eq!(json_number(35.0, 5.0), json!(35));
    }
}
