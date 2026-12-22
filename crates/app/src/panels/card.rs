//! The Card tab (`OBJ-3`): location, rotation, size, mirror, ±90° and "Fit to mesh UV
//! island" for the selected cards, or for the cards of the selection.

use fhs_core::geom::ROOT_ARROWS;
use fhs_core::ranges::{CARD_PARAMS, ROTATION_SNAP_STEP};
use fhs_core::snap::IslandQuad;

use super::props::{
    button_row, empty, multi_note, param, slider, slider_stepped, text_prop, RowButton,
};
use crate::editor::paint::root_arrow;
use crate::i18n::tr;
use crate::session::{PropTarget, Session};
use crate::theme;
use crate::ui::widgets::{note, read_only, section_heading};

pub fn show(ui: &mut egui::Ui, session: &mut Session, islands: &[IslandQuad]) {
    let texts = tr();
    let cards = session.sel_cards();
    let Some(card) = cards
        .last()
        .and_then(|id| session.material().card(id))
        .cloned()
    else {
        empty(ui, texts.card_empty);
        return;
    };
    let one = cards.len() == 1;
    let target = PropTarget::Card;
    let [doc_w, doc_h] = session.material().size();
    let pixels_per_unit = f64::from(session.project().bake.res) / doc_w.max(doc_h);

    section_heading(ui, texts.heading_card);
    multi_note(ui, cards.len(), texts.what_cards);
    if one {
        text_prop(
            ui,
            session,
            &target,
            "name",
            texts.field_name,
            &card.name,
            false,
        );
    }

    section_heading(ui, texts.heading_transform);
    slider(
        ui,
        session,
        &target,
        param(&CARD_PARAMS, "u"),
        card.cx / doc_w,
    );
    slider(
        ui,
        session,
        &target,
        param(&CARD_PARAMS, "v"),
        card.cy / doc_h,
    );
    let rot = param(&CARD_PARAMS, "rot");
    let rot_step = if session.snap_rot {
        ROTATION_SNAP_STEP
    } else {
        rot.step
    };
    slider_stepped(ui, session, &target, rot, rot_step, card.rot);
    slider(ui, session, &target, param(&CARD_PARAMS, "w"), card.w);
    slider(ui, session, &target, param(&CARD_PARAMS, "h"), card.h);
    read_only(
        ui,
        texts.card_size_at_bake,
        &format!(
            "{:.0} × {:.0} px",
            card.w * pixels_per_unit,
            card.h * pixels_per_unit
        ),
    );
    read_only(
        ui,
        texts.card_length_to_width,
        &format!("{:.2} : 1", card.h / card.w),
    );
    // "Root side" with a painted arrow: not every arrow glyph is in egui's fonts.
    ui.horizontal(|ui| {
        ui.label(egui::RichText::new(texts.card_root_side).color(theme::TEXT_DIM));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let (rect, _) = ui.allocate_exact_size(egui::vec2(14.0, 16.0), egui::Sense::hover());
            let direction = card.frame().root_direction() % ROOT_ARROWS.len();
            root_arrow(ui.painter(), rect.center(), direction, theme::TEXT);
            if card.mirror {
                ui.label(texts.card_mirrored);
            }
        });
    });

    let clicked = button_row(
        ui,
        &[
            RowButton::new(texts.button_mirror).accent(card.mirror),
            RowButton::new("−90°"),
            RowButton::new("+90°"),
        ],
    );
    match clicked {
        Some(0) => session.mirror(),
        Some(1) => session.rotate_cards(-90.0),
        Some(2) => session.rotate_cards(90.0),
        _ => {}
    }
    if button_row(
        ui,
        &[RowButton::new(texts.button_fit_island).tip(texts.fit_island_tip)],
    )
    .is_some()
    {
        session.fit_to_island(islands);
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

    if one {
        section_heading(ui, texts.heading_strands);
        let mut any = false;
        for strand in card.all_strands() {
            any = true;
            let name = if strand.lock {
                format!("{} ({})", strand.name, texts.locked_short)
            } else {
                strand.name.clone()
            };
            read_only(
                ui,
                &name,
                &texts.splines_and_mods(strand.count as usize, strand.mods.len()),
            );
        }
        if !any {
            note(ui, texts.no_strand_yet);
        }
        note(ui, texts.card_lock_note);
        for spline in &card.splines {
            read_only(
                ui,
                &spline.name,
                &texts.points_and_strands(spline.pts.len(), spline.strands.len()),
            );
        }
        match button_row(
            ui,
            &[
                RowButton::new(texts.add_strand).accent(true),
                RowButton::new(texts.add_custom_spline).tip(texts.add_spline_tip),
            ],
        ) {
            Some(0) => session.add_strand(),
            Some(1) => session.add_spline(),
            _ => {}
        }
    }
}
