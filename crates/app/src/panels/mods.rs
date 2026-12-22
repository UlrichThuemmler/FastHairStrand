//! The Mods tab (spec section 7): the modifier stack of the last selected strand. Applied
//! top → bottom; a hidden modifier is not applied (`OBJ-1`). The sliders come from the
//! modifier table of the core (`ModifierType::params`), so a new modifier type needs no
//! change here (`MOD-2`): numbers are sliders, choices a segmented control (a choice between
//! off and on a checkbox), curves an editor
//! with their two end values, and the mask every modifier has is a section that opens
//! (`MOD-4`).

use egui::{Color32, Sense, Stroke};
use fhs_core::modifier::{CurveInfo, ParamGroup};
use fhs_core::{Modifier, ModifierType, NodeKind};
use serde_json::{json, Value};

use super::cards_outliner::paint_eye;
use super::props::{empty, slider};
use crate::i18n::tr;
use crate::session::{PropTarget, Session};
use crate::theme;
use crate::ui::curves::{unit_curve, CurveEvent, CurveSpec};
use crate::ui::slider::row_label;
use crate::ui::widgets::{note, section_heading, segmented, Segment};

const BOX_FILL: Color32 = Color32::from_rgb(0x1a, 0x1a, 0x1c);
const HEAD_FILL: Color32 = Color32::from_rgb(0x24, 0x24, 0x27);

/// The points of a curve as they go into a command.
fn points_value(points: &[fhs_core::ThickPoint]) -> Value {
    json!(points
        .iter()
        .map(|p| json!({ "t": p.t, "v": p.v }))
        .collect::<Vec<_>>())
}

/// A slider of the modifier, or a segmented control for a parameter that is a choice (the
/// mode of Contain).
fn param_row(
    ui: &mut egui::Ui,
    session: &mut Session,
    modifier: &Modifier,
    info: &fhs_core::modifier::ParamInfo,
) {
    let texts = tr();
    let target = PropTarget::Modifier(modifier.id.clone());
    let value = modifier.kind.get(info.key).unwrap_or(info.default);
    if info.choices.is_empty() {
        slider(ui, session, &target, info, value);
        return;
    }
    let last = info.choices.len().saturating_sub(1);
    let mut chosen = if value.is_finite() {
        (value.round().max(0.0) as usize).min(last)
    } else {
        0
    };
    // A choice between off and on is a checkbox (the margin at the root of Contain).
    if info.choices == ["Off", "On"] {
        let mut on = chosen == 1;
        let mut response = ui.checkbox(&mut on, texts.label(info.label));
        if let Some(hint) = texts.hint(info.label) {
            response = response.on_hover_text(hint);
        }
        if response.changed() {
            session.set_prop(&target, info.key, json!(u8::from(on)), false);
        }
        return;
    }
    let labels: Vec<&str> = info.choices.iter().map(|c| texts.choice(c)).collect();
    let hint = texts.hint(info.label);
    let mut changed = false;
    ui.horizontal(|ui| {
        row_label(ui, texts.label(info.label));
        let segments: Vec<Segment<'_, usize>> = labels
            .iter()
            .enumerate()
            .map(|(index, label)| {
                let segment = Segment::new(index, label);
                match hint {
                    Some(hint) => segment.tooltip(hint),
                    None => segment,
                }
            })
            .collect();
        changed = segmented(ui, &mut chosen, &segments, true);
    });
    if changed {
        session.set_prop(&target, info.key, json!(chosen), false);
    }
}

/// A curve parameter of a modifier (the strength curve of Clump, the mask curve of every
/// modifier): the editor, below it the words for its two ends with the buttons Linear and
/// Reset between them, then the sliders of its two end values. One drag is one undo step,
/// so is a click on a button.
fn curve_editor(
    ui: &mut egui::Ui,
    session: &mut Session,
    modifier: &Modifier,
    ty: ModifierType,
    curve: &CurveInfo,
) {
    let texts = tr();
    let target = PropTarget::Modifier(modifier.id.clone());
    let spec = CurveSpec::unit(curve.start, curve.end);
    let info = |key: &str| ty.params().iter().find(|p| p.key == key);
    // What Reset goes back to: the defaults of the two ends.
    let (reset_start, reset_end) = (
        info(curve.start).map_or(1.0, |p| p.default),
        info(curve.end).map_or(1.0, |p| p.default),
    );
    let start = modifier.kind.get(curve.start).unwrap_or(reset_start);
    let end = modifier.kind.get(curve.end).unwrap_or(reset_end);
    let points = modifier.kind.curve(curve.key).unwrap_or(&[]);
    let (word_start, word_end) = (texts.label(curve.axis.0), texts.label(curve.axis.1));
    ui.add_space(4.0);
    ui.label(
        egui::RichText::new(texts.label(curve.label))
            .size(11.5)
            .color(theme::TEXT_DIM),
    );
    let events = unit_curve(
        ui,
        ("modifier_curve", &modifier.id, curve.key),
        &spec,
        (start, end),
        points,
        texts.curve_tip(curve.label),
        (word_start, word_end),
    );
    for event in events {
        match event {
            CurveEvent::Begin => session.editor.begin_gesture(),
            CurveEvent::End => {
                session.editor.end_gesture();
            }
            CurveEvent::Set(key, value) => {
                if session.editor.in_gesture() {
                    session.set_prop_in_gesture(&target, key, value);
                } else {
                    session.set_prop(&target, key, value, false);
                }
            }
            CurveEvent::SetPoints(points) => {
                let value = points_value(&points);
                if session.editor.in_gesture() {
                    session.set_prop_in_gesture(&target, curve.key, value);
                } else {
                    session.set_prop(&target, curve.key, value, false);
                }
            }
        }
    }
    let default = start == reset_start && end == reset_end && points.is_empty();
    let mut clicked = None;
    ui.horizontal(|ui| {
        ui.label(
            egui::RichText::new(word_start)
                .size(11.0)
                .color(theme::TEXT_DIM),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(
                egui::RichText::new(word_end)
                    .size(11.0)
                    .color(theme::TEXT_DIM),
            );
            ui.with_layout(
                egui::Layout::centered_and_justified(egui::Direction::LeftToRight),
                |ui| {
                    ui.horizontal(|ui| {
                        if ui
                            .add_enabled(
                                !points.is_empty(),
                                egui::Button::new(texts.mask_curve_linear).small(),
                            )
                            .on_hover_text(texts.mask_curve_linear_tip)
                            .clicked()
                        {
                            clicked = Some(false);
                        }
                        if ui
                            .add_enabled(
                                !default,
                                egui::Button::new(texts.mask_curve_reset).small(),
                            )
                            .on_hover_text(texts.mask_curve_reset_tip)
                            .clicked()
                        {
                            clicked = Some(true);
                        }
                    });
                },
            );
        });
    });
    match clicked {
        // Linear: only the points in between go.
        Some(false) => {
            session.set_prop(&target, curve.key, json!([]), false);
        }
        // Reset: all three in one undo step.
        Some(true) => {
            session.editor.begin_gesture();
            session.set_prop_in_gesture(&target, curve.start, reset_start);
            session.set_prop_in_gesture(&target, curve.end, reset_end);
            session.set_prop_in_gesture(&target, curve.key, json!([]));
            session.editor.end_gesture();
        }
        None => {}
    }
    for key in [curve.start, curve.end] {
        if let Some(info) = info(key) {
            param_row(ui, session, modifier, info);
        }
    }
}

/// The mask of a modifier (`MOD-4`): a line that opens. It says whether the mask is in use,
/// so a closed one hides nothing that changes the hair.
fn mask_section(ui: &mut egui::Ui, session: &mut Session, modifier: &Modifier, ty: ModifierType) {
    let texts = tr();
    let active = modifier.kind.mask().is_some_and(|mask| !mask.is_default());
    let id = ui.make_persistent_id(("modifier_mask", &modifier.id));
    let mut open = ui.data(|d| d.get_temp::<bool>(id)).unwrap_or(false);
    ui.add_space(3.0);
    let (rect, response) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), 20.0), Sense::click());
    let response = response.on_hover_text(texts.mask_tip);
    if response.clicked() {
        open = !open;
        ui.data_mut(|d| d.insert_temp(id, open));
    }
    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        if response.hovered() {
            painter.rect_filled(rect, 3.0, HEAD_FILL);
        }
        let c = egui::pos2(rect.left() + 7.0, rect.center().y);
        let arrow = if open {
            vec![
                c + egui::vec2(-4.0, -2.5),
                c + egui::vec2(4.0, -2.5),
                c + egui::vec2(0.0, 3.5),
            ]
        } else {
            vec![
                c + egui::vec2(-2.5, -4.0),
                c + egui::vec2(3.5, 0.0),
                c + egui::vec2(-2.5, 4.0),
            ]
        };
        painter.add(egui::Shape::convex_polygon(
            arrow,
            theme::TEXT_DIM,
            Stroke::NONE,
        ));
        painter.text(
            egui::pos2(rect.left() + 18.0, rect.center().y),
            egui::Align2::LEFT_CENTER,
            texts.mask_heading,
            egui::FontId::proportional(12.0),
            theme::TEXT,
        );
        let (word, color) = if active {
            (texts.mask_active, theme::ACCENT_BRIGHT)
        } else {
            (texts.mask_off, theme::TEXT_DIM)
        };
        painter.text(
            egui::pos2(rect.right() - 4.0, rect.center().y),
            egui::Align2::RIGHT_CENTER,
            word,
            egui::FontId::proportional(11.0),
            color,
        );
    }
    if !open {
        return;
    }
    let curves = ty.curves();
    let is_end = |key: &str| curves.iter().any(|c| c.start == key || c.end == key);
    for info in ty
        .params()
        .iter()
        .filter(|p| p.group == ParamGroup::Mask && !is_end(p.key))
    {
        param_row(ui, session, modifier, info);
    }
    for curve in curves.iter().filter(|c| c.group == ParamGroup::Mask) {
        curve_editor(ui, session, modifier, ty, curve);
    }
    note(ui, texts.mask_note);
}

enum Action {
    Select(String, bool),
    ToggleVisible(String),
    Move(String, usize),
    Delete(String),
}

pub fn show(ui: &mut egui::Ui, session: &mut Session) {
    let texts = tr();
    let strands = session.sel_strands();
    let Some(strand) = strands
        .last()
        .and_then(|id| session.project().strand(id))
        .cloned()
    else {
        empty(ui, texts.mods_empty);
        return;
    };
    section_heading(ui, &texts.heading_mod_stack(&strand.name));
    if strands.len() > 1 {
        note(ui, &texts.mods_multi_note(strands.len()));
    }
    note(ui, texts.mods_note);

    let selected: Vec<String> = session.sel.ids_of(NodeKind::Modifier).to_vec();
    let mut action = None;
    let count = strand.mods.len();
    for (index, modifier) in strand.mods.iter().enumerate() {
        let is_selected = selected.contains(&modifier.id);
        let ty = modifier.modifier_type();
        let name = ty.map_or_else(
            || modifier.kind.tag().to_owned(),
            |t| texts.label(t.label()).to_owned(),
        );
        let border = if is_selected {
            theme::ACCENT_BRIGHT
        } else {
            theme::LINE
        };
        ui.add_space(4.0);
        egui::Frame::NONE
            .fill(BOX_FILL)
            .stroke(Stroke::new(1.0, border))
            .corner_radius(4)
            .show(ui, |ui| {
                // Head: eye, name, up, down, delete. A click on it selects the modifier.
                let (head, head_response) =
                    ui.allocate_exact_size(egui::vec2(ui.available_width(), 24.0), Sense::click());
                ui.painter().rect_filled(head, 4.0, HEAD_FILL);
                let eye_rect = egui::Rect::from_center_size(
                    egui::pos2(head.left() + 15.0, head.center().y),
                    egui::vec2(18.0, 16.0),
                );
                let eye = ui
                    .interact(eye_rect, head_response.id.with("eye"), Sense::click())
                    .on_hover_text(texts.eye_tip);
                paint_eye(
                    ui.painter(),
                    eye_rect.center(),
                    if modifier.visible {
                        Color32::from_rgb(0xb8, 0xb8, 0xbc)
                    } else {
                        Color32::from_rgb(0x5a, 0x5a, 0x5f)
                    },
                    modifier.visible,
                );
                ui.painter().text(
                    egui::pos2(eye_rect.right() + 6.0, head.center().y),
                    egui::Align2::LEFT_CENTER,
                    &name,
                    egui::FontId::proportional(12.5),
                    Color32::WHITE,
                );
                let button_at = |slot: f32, id: &str, enabled: bool, tip: &str| {
                    let rect = egui::Rect::from_center_size(
                        egui::pos2(head.right() - 14.0 - slot * 24.0, head.center().y),
                        egui::vec2(22.0, 20.0),
                    );
                    let sense = if enabled {
                        Sense::click()
                    } else {
                        Sense::hover()
                    };
                    let response = ui
                        .interact(rect, head_response.id.with(id), sense)
                        .on_hover_text(tip);
                    let color = if !enabled {
                        theme::TEXT_DIM.gamma_multiply(0.35)
                    } else if response.hovered() {
                        Color32::WHITE
                    } else {
                        theme::TEXT_DIM
                    };
                    if enabled && response.hovered() {
                        ui.painter()
                            .rect_filled(rect, 3.0, Color32::from_rgb(0x3a, 0x3a, 0x3f));
                    }
                    (rect.center(), color, response.clicked())
                };
                let (c, color, clicked) = button_at(0.0, "delete", true, texts.edit_delete);
                let stroke = Stroke::new(1.3, color);
                ui.painter().line_segment(
                    [c + egui::vec2(-3.5, -3.5), c + egui::vec2(3.5, 3.5)],
                    stroke,
                );
                ui.painter().line_segment(
                    [c + egui::vec2(-3.5, 3.5), c + egui::vec2(3.5, -3.5)],
                    stroke,
                );
                if clicked {
                    action = Some(Action::Delete(modifier.id.clone()));
                }
                let (c, color, clicked) =
                    button_at(1.0, "down", index + 1 < count, texts.move_down);
                ui.painter().add(egui::Shape::convex_polygon(
                    vec![
                        c + egui::vec2(-4.0, -2.5),
                        c + egui::vec2(4.0, -2.5),
                        c + egui::vec2(0.0, 3.5),
                    ],
                    color,
                    Stroke::NONE,
                ));
                if clicked {
                    action = Some(Action::Move(modifier.id.clone(), index + 1));
                }
                let (c, color, clicked) = button_at(2.0, "up", index > 0, texts.move_up);
                ui.painter().add(egui::Shape::convex_polygon(
                    vec![
                        c + egui::vec2(-4.0, 2.5),
                        c + egui::vec2(0.0, -3.5),
                        c + egui::vec2(4.0, 2.5),
                    ],
                    color,
                    Stroke::NONE,
                ));
                if clicked {
                    action = Some(Action::Move(modifier.id.clone(), index.saturating_sub(1)));
                }
                if eye.clicked() {
                    action = Some(Action::ToggleVisible(modifier.id.clone()));
                } else if action.is_none() && head_response.clicked() {
                    let ctrl = ui.input(|i| i.modifiers.command || i.modifiers.ctrl);
                    action = Some(Action::Select(modifier.id.clone(), ctrl));
                }

                egui::Frame::NONE
                    .inner_margin(egui::Margin {
                        left: 8,
                        right: 8,
                        top: 4,
                        bottom: 6,
                    })
                    .show(ui, |ui| {
                        if !modifier.visible {
                            ui.multiply_opacity(0.4);
                        }
                        match ty {
                            Some(ty) => {
                                // Its own sliders; the two ends of a curve stand with it.
                                let curves = ty.curves();
                                let is_end = |key: &str| {
                                    curves.iter().any(|c| c.start == key || c.end == key)
                                };
                                for info in ty
                                    .params()
                                    .iter()
                                    .filter(|p| p.group == ParamGroup::Main && !is_end(p.key))
                                {
                                    param_row(ui, session, modifier, info);
                                }
                                for curve in curves.iter().filter(|c| c.group == ParamGroup::Main) {
                                    curve_editor(ui, session, modifier, ty, curve);
                                }
                                if let Some(text) = texts.modifier_note(ty) {
                                    note(ui, text);
                                }
                                mask_section(ui, session, modifier, ty);
                            }
                            None => note(ui, texts.modifier_unknown),
                        }
                    });
            });
    }
    if strand.mods.is_empty() {
        note(ui, texts.no_modifiers);
    }

    ui.add_space(6.0);
    ui.horizontal(|ui| {
        row_label(ui, texts.add_modifier);
        egui::ComboBox::from_id_salt("add_modifier")
            .selected_text(texts.choose)
            .width(ui.available_width() - 8.0)
            .show_ui(ui, |ui| {
                for ty in ModifierType::ALL {
                    if ui
                        .selectable_label(false, texts.label(ty.label()))
                        .clicked()
                    {
                        session.add_modifier(ty.tag());
                    }
                }
            });
    });

    match action {
        Some(Action::Select(id, ctrl)) => {
            let ids = if ctrl && session.sel.is(NodeKind::Modifier) {
                let mut ids = session.sel.ids.clone();
                if let Some(at) = ids.iter().position(|i| *i == id) {
                    ids.remove(at);
                } else {
                    ids.push(id);
                }
                ids
            } else {
                vec![id]
            };
            if ids.is_empty() {
                session.set_sel(Some(NodeKind::Strand), vec![strand.id.clone()], true);
            } else {
                session.set_sel(Some(NodeKind::Modifier), ids, true);
            }
        }
        Some(Action::ToggleVisible(id)) => session.toggle_visible_of(NodeKind::Modifier, &id),
        Some(Action::Move(id, index)) => session.move_modifier(&id, index),
        Some(Action::Delete(id)) => session.delete_modifier(&id),
        None => {}
    }
}
