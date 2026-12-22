//! The Strand tab (`OBJ-4`, `OBJ-6`, `OBJ-7`, `OBJ-9`): shape and placement of the
//! selected strands. A strand that follows a custom spline shows offset, width, start and
//! length along the curve instead of position and rotation.

use fhs_core::pick;
use fhs_core::ranges::{
    ROTATION_SNAP_STEP, STRAND_IN_CARD_PARAMS, STRAND_ON_SPLINE_PARAMS, STRAND_SHAPE_PARAMS,
};
use serde_json::{json, Value};

use super::props::{
    button_row, empty, multi_note, number_prop, param, preset_chips, slider, slider_stepped,
    text_prop, RowButton,
};
use super::PanelState;
use crate::i18n::tr;
use crate::session::{PropTarget, Session};
use crate::state::PropertyTab;
use crate::ui::curves::{self, thickness_curve, zone_curve, CurveEvent, ZoneCurve};
use crate::ui::slider::row_label;
use crate::ui::widgets::{note, read_only, section_heading};

/// Turns what a curve widget reports into commands; one drag is one undo step.
fn apply_curve_events(session: &mut Session, events: Vec<CurveEvent>) {
    let target = PropTarget::Strand;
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
                let value: Value = json!(points
                    .iter()
                    .map(|p| json!({ "t": p.t, "v": p.v }))
                    .collect::<Vec<_>>());
                if session.editor.in_gesture() {
                    session.set_prop_in_gesture(&target, "thickPts", value);
                } else {
                    session.set_prop(&target, "thickPts", value, false);
                }
            }
        }
    }
}

pub fn show(ui: &mut egui::Ui, session: &mut Session, state: &mut PanelState) {
    let texts = tr();
    let strands = session.sel_strands();
    let Some(id) = strands.last().cloned() else {
        empty(ui, texts.strand_empty);
        preset_chips(ui, session, true, false, &mut state.strand_preset_name);
        return;
    };
    let project = session.material();
    let Some(loc) = project.find_strand(&id) else {
        return;
    };
    let card = &project.cards[loc.card];
    let strand = project.strand_at(loc).clone();
    let spline = loc.spline.map(|i| &card.splines[i]);
    let spline_name = spline.map(|sp| sp.name.clone());
    let pixels_per_unit =
        f64::from(session.project().bake.res) / project.size().into_iter().fold(0.0, f64::max);
    // Length of the strand in pixels at the bake resolution.
    let length_px = match spline {
        Some(sp) => strand.length * pick::sample_spline(card, sp).total,
        None => strand.length * card.h,
    } * pixels_per_unit;
    let values = serde_json::to_value(&strand).unwrap_or(Value::Null);
    let value = |key: &str| crate::session::number_of(&values, key);
    let one = strands.len() == 1;
    let target = PropTarget::Strand;
    let shape = |key: &str| param(&STRAND_SHAPE_PARAMS, key);

    section_heading(ui, texts.heading_strand);
    multi_note(ui, strands.len(), texts.what_strands);
    if one {
        text_prop(
            ui,
            session,
            &target,
            "name",
            texts.field_name,
            &strand.name,
            false,
        );
    }
    slider(ui, session, &target, shape("count"), value("count"));
    number_prop(
        ui,
        session,
        &target,
        "seed",
        texts.field_seed,
        strand.seed as f64,
        |ui, session| {
            if ui.button(texts.button_random).clicked() {
                session.randomize_seed();
            }
        },
    );

    match &spline_name {
        Some(name) => {
            let placement = |key: &str| param(&STRAND_ON_SPLINE_PARAMS, key);
            section_heading(ui, &texts.heading_placement_on(name));
            slider(ui, session, &target, placement("pos"), value("pos"));
            slider(ui, session, &target, placement("spread"), value("spread"));
            slider(ui, session, &target, shape("fan"), value("fan"));
            slider(ui, session, &target, placement("offV"), value("offV"));
            slider(ui, session, &target, placement("length"), value("length"));
            match button_row(
                ui,
                &[
                    RowButton::new(texts.button_center).tip(texts.center_on_spline_tip),
                    RowButton::new(texts.button_fit_spline).tip(texts.fit_spline_tip),
                ],
            ) {
                Some(0) => session.center_strands(),
                Some(1) => session.fit_strands_v(),
                _ => {}
            }
            note(ui, &texts.strand_follows_spline(name));
        }
        None => {
            let placement = |key: &str| param(&STRAND_IN_CARD_PARAMS, key);
            section_heading(ui, texts.heading_placement_in_card);
            slider(ui, session, &target, placement("pos"), value("pos"));
            slider(ui, session, &target, placement("spread"), value("spread"));
            slider(ui, session, &target, shape("fan"), value("fan"));
            slider(ui, session, &target, placement("offV"), value("offV"));
            slider(ui, session, &target, placement("length"), value("length"));
            let rot = placement("rot");
            let step = if session.snap_rot {
                ROTATION_SNAP_STEP
            } else {
                rot.step
            };
            slider_stepped(ui, session, &target, rot, step, value("rot"));
            match button_row(
                ui,
                &[
                    RowButton::new(texts.button_center).tip(texts.center_in_card_tip),
                    RowButton::new(texts.button_fit_u).tip(texts.fit_u_tip),
                    RowButton::new(texts.button_fit_v).tip(texts.fit_v_tip),
                ],
            ) {
                Some(0) => session.center_strands(),
                Some(1) => session.fit_strands_u(),
                Some(2) => session.fit_strands_v(),
                _ => {}
            }
            ui.horizontal(|ui| {
                row_label(ui, texts.field_lock);
                let mut lock = strand.lock;
                if ui.checkbox(&mut lock, texts.lock_check).changed() {
                    session.set_prop(&target, "lock", lock, false);
                }
            });
            note(ui, texts.border_note);
        }
    }

    section_heading(ui, texts.heading_root_tip);
    let events = zone_curve(
        ui,
        "zone_curve",
        ZoneCurve {
            root_end: strand.root_end,
            tip_start: strand.tip_start,
            root_bias: strand.root_bias,
            tip_bias: strand.tip_bias,
        },
        texts.zone_curve_tip,
        (
            texts.zone_root_label(&curves::trim(strand.root_end)),
            texts.zone_tip_label(&curves::trim(strand.tip_start)),
        ),
    );
    apply_curve_events(session, events);
    for key in ["rootEnd", "tipStart", "rootBias", "tipBias"] {
        slider(ui, session, &target, shape(key), value(key));
    }
    read_only(
        ui,
        texts.zones_at_bake,
        &texts.zones_pixels(
            (length_px * strand.root_end / 100.0).round(),
            (length_px * (100.0 - strand.tip_start) / 100.0).round(),
            length_px.round(),
        ),
    );
    note(ui, texts.zone_note);

    section_heading(ui, texts.heading_thickness);
    let events = thickness_curve(
        ui,
        "thickness_curve",
        strand.thick_root,
        strand.thick_tip,
        &strand.thick_pts,
        texts.thickness_curve_tip,
    );
    apply_curve_events(session, events);
    for key in ["thickRoot", "thickTip", "thickRand"] {
        slider(ui, session, &target, shape(key), value(key));
    }
    note(ui, &texts.thickness_note(strand.thick_pts.len()));

    preset_chips(ui, session, true, true, &mut state.strand_preset_name);

    let modifiers = texts.goto_modifiers(strand.mods.len());
    match button_row(
        ui,
        &[RowButton::new(&modifiers), RowButton::new(texts.goto_color)],
    ) {
        Some(0) => session.tab = PropertyTab::Mods,
        Some(1) => session.tab = PropertyTab::Color,
        _ => {}
    }
    match button_row(
        ui,
        &[
            RowButton::new(texts.edit_duplicate),
            RowButton::new(texts.edit_delete),
        ],
    ) {
        Some(0) => session.duplicate(),
        Some(1) => session.delete(),
        _ => {}
    }
}
