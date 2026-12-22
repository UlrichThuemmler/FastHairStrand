//! The Spline tab (`OBJ-8`): the selected custom spline, its selected points and the
//! strands that follow it.

use fhs_core::pick;
use fhs_core::ranges::{POINT_PARAMS, ROTATION_SNAP_STEP};
use fhs_core::spline::{self, Handle};
use fhs_core::NodeKind;

use super::props::{
    button_row, empty, multi_note, param, slider, slider_stepped, text_prop, RowButton,
};
use crate::i18n::tr;
use crate::session::{PropTarget, Session};
use crate::ui::slider::row_label;
use crate::ui::widgets::{note, read_only, section_heading};

pub fn show(ui: &mut egui::Ui, session: &mut Session) {
    let texts = tr();
    let Some(id) = session.prim_spline() else {
        empty(ui, texts.spline_empty);
        let card = session
            .prim_card()
            .and_then(|id| session.material().card(&id).map(|c| c.name.clone()));
        let label = match &card {
            Some(name) => texts.add_spline_in(name),
            None => texts.add_custom_spline.to_owned(),
        };
        if button_row(
            ui,
            &[RowButton::new(&label)
                .accent(card.is_some())
                .enabled(card.is_some())],
        )
        .is_some()
        {
            session.add_spline();
        }
        note(ui, texts.spline_help);
        return;
    };
    let project = session.material();
    let Some(loc) = project.find_spline(&id) else {
        return;
    };
    let card = &project.cards[loc.card];
    let sp = card.splines[loc.index].clone();
    let (card_w, card_h, card_name) = (card.w, card.h, card.name.clone());
    let length = pick::sample_spline(card, &sp).total;
    let pixels_per_unit =
        f64::from(session.project().bake.res) / project.size().into_iter().fold(0.0, f64::max);
    let selected = session.sel.ids_of(NodeKind::Spline).len();
    let point_count = sp.pts.len();

    section_heading(ui, texts.heading_spline);
    multi_note(ui, selected, texts.what_splines);
    if selected == 1 {
        text_prop(
            ui,
            session,
            &PropTarget::Spline,
            "name",
            texts.field_name,
            &sp.name,
            false,
        );
    }
    read_only(ui, texts.tab_card, &card_name);
    read_only(ui, texts.spline_points, &point_count.to_string());
    read_only(
        ui,
        texts.spline_length_at_bake,
        &format!("{:.0} px", length * pixels_per_unit),
    );
    if button_row(
        ui,
        &[RowButton::new(texts.add_strand_on_spline).accent(true)],
    )
    .is_some()
    {
        session.add_strand();
    }
    match button_row(
        ui,
        &[
            RowButton::new(texts.button_auto_tangents).tip(texts.auto_tangents_tip),
            RowButton::new(texts.button_straighten).tip(texts.straighten_tip),
            RowButton::new(texts.button_reverse).tip(texts.reverse_tip),
        ],
    ) {
        Some(0) => session.spline_auto_tangents(),
        Some(1) => session.spline_straighten(),
        Some(2) => session.spline_reverse(),
        _ => {}
    }

    let primary_point = session.pts.last().copied().filter(|i| *i < point_count);
    let heading = match (session.pts.len(), primary_point) {
        (n, _) if n > 1 => texts.heading_points_selected(n),
        (_, Some(i)) => texts.heading_point_of(i + 1, point_count),
        _ => texts.heading_point.to_owned(),
    };
    section_heading(ui, &heading);
    match primary_point {
        Some(index) => {
            let q = sp.pts[index].clone();
            let target = PropTarget::Point;
            let p = |key: &str| param(&POINT_PARAMS, key);
            slider(ui, session, &target, p("u"), q.u);
            slider(ui, session, &target, p("v"), q.v);
            let angle = p("tangentAngle");
            let step = if session.snap_rot {
                ROTATION_SNAP_STEP
            } else {
                angle.step
            };
            slider_stepped(
                ui,
                session,
                &target,
                angle,
                step,
                spline::tangent_angle(card_w, card_h, &q),
            );
            if index > 0 {
                slider(
                    ui,
                    session,
                    &target,
                    p("tangentIn"),
                    spline::tangent_length(card_w, card_h, &q, Handle::In),
                );
            }
            if index + 1 < point_count {
                slider(
                    ui,
                    session,
                    &target,
                    p("tangentOut"),
                    spline::tangent_length(card_w, card_h, &q, Handle::Out),
                );
            }
            ui.horizontal(|ui| {
                row_label(ui, texts.field_corner);
                let mut corner = q.corner;
                if ui.checkbox(&mut corner, texts.corner_check).changed() {
                    session.set_prop(&target, "corner", corner, false);
                }
            });
            let can_delete = point_count >= session.pts.len() + 2;
            match button_row(
                ui,
                &[
                    RowButton::new(texts.button_auto_tangent),
                    RowButton::new(texts.button_delete_point).enabled(can_delete),
                ],
            ) {
                Some(0) => session.point_auto_tangent(),
                Some(1) => session.delete_points(),
                _ => {}
            }
        }
        None => note(ui, texts.point_hint),
    }

    section_heading(ui, texts.heading_strands_on_spline);
    for strand in &sp.strands {
        read_only(
            ui,
            &strand.name,
            &texts.splines_and_mods(strand.count as usize, strand.mods.len()),
        );
    }
    if sp.strands.is_empty() {
        note(ui, texts.no_strand_on_spline);
    }
    note(ui, texts.spline_help);
    match button_row(
        ui,
        &[
            RowButton::new(texts.edit_duplicate),
            RowButton::new(texts.button_delete_spline),
        ],
    ) {
        Some(0) => session.duplicate(),
        Some(1) => session.delete_objects(),
        _ => {}
    }
}
