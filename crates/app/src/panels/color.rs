//! The Color tab (spec section 8). With a card selected it edits all strands of the card,
//! with a custom spline all strands on it, otherwise the selected strands (`COL-3`).

use egui::{Color32, Sense, Stroke, StrokeKind};
use fhs_core::color::hex_color;
use fhs_core::ranges::{COLOR_PARAMS, PIGMENT_PARAMS};
use fhs_core::{ColorMode, NodeKind, StrandColor};

use super::props::{empty, param, parse_color, preset_chips, slider, slider_limited};
use super::PanelState;
use crate::i18n::tr;
use crate::session::{PropTarget, Session};
use crate::theme;
use crate::ui::color_picker::{color_button, hex_field, RecentColors};
use crate::ui::slider::{row_label, row_label_hint};
use crate::ui::widgets::{note, section_heading, segmented, Segment};

/// Id of the hex field of a colour property. There is one Color tab, so the id does not
/// depend on where the row is drawn.
fn hex_field_id(key: &str) -> egui::Id {
    egui::Id::new(("color_hex", key))
}

/// Where the tests find the rectangle of the switch between colours and pigment.
#[cfg(test)]
fn mode_switch_id() -> egui::Id {
    egui::Id::new("color_mode_switch")
}

/// A colour button with its popup and a hex field (`COL-5`, `COL-6`); both write `#rrggbb`
/// into a property of the target strands.
fn color_row(
    ui: &mut egui::Ui,
    session: &mut Session,
    recent: &mut RecentColors,
    key: &str,
    (label, hint): (&str, Option<&str>),
    current: &str,
) {
    ui.horizontal(|ui| {
        row_label_hint(ui, label, hint);
        let color = parse_color(current);
        let rgb = [color.r(), color.g(), color.b()];
        let mut edit = color_button(ui, key, rgb, recent);
        let id = hex_field_id(key);
        edit.merge(hex_field(ui, id, rgb));
        if let Some(color) = edit.set {
            // Dragging in the picker and typing send many values: one undo step each.
            session.set_prop(&PropTarget::Color, key, hex_color(color), true);
        }
        if let Some(color) = edit.used {
            recent.push(color);
        }
        if edit.finished {
            session.editor.break_coalescing();
        }
    });
}

/// The blend from root to tip colour along the UV length, as a bar.
fn gradient_bar(ui: &mut egui::Ui, root: Color32, tip: Color32, position: f64, length: f64) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 16.0), Sense::hover());
    let start = (position - length / 2.0).clamp(0.0, 1.0) as f32;
    let end = (position + length / 2.0).clamp(0.0, 1.0) as f32;
    let x = |t: f32| rect.left() + rect.width() * t;
    let mut mesh = egui::Mesh::default();
    for (t, color) in [(0.0, root), (start, root), (end, tip), (1.0, tip)] {
        mesh.colored_vertex(egui::pos2(x(t), rect.top()), color);
        mesh.colored_vertex(egui::pos2(x(t), rect.bottom()), color);
    }
    for i in 0..3u32 {
        let a = i * 2;
        mesh.add_triangle(a, a + 1, a + 3);
        mesh.add_triangle(a, a + 3, a + 2);
    }
    ui.painter().add(egui::Shape::mesh(mesh));
    ui.painter()
        .rect_stroke(rect, 3.0, Stroke::new(1.0, theme::LINE), StrokeKind::Inside);
}

pub fn show(ui: &mut egui::Ui, session: &mut Session, state: &mut PanelState) {
    let texts = tr();
    let targets = session.color_targets();
    let Some(strand) = targets
        .last()
        .and_then(|id| session.project().strand(id))
        .cloned()
    else {
        empty(ui, texts.color_empty);
        preset_chips(ui, session, false, false, &mut state.color_preset_name);
        return;
    };
    let count = targets.len();
    let who = match session.sel.kind {
        Some(NodeKind::Card) => {
            let cards = session.sel_cards();
            let name = match cards.as_slice() {
                [one] => session
                    .project()
                    .card(one)
                    .map(|c| c.name.clone())
                    .unwrap_or_default(),
                many => texts.count_cards(many.len()),
            };
            texts.color_all_strands(&name, count)
        }
        Some(NodeKind::Spline) => {
            let splines = session.sel_splines();
            let name = match splines.as_slice() {
                [one] => session
                    .project()
                    .spline(one)
                    .map(|s| s.name.clone())
                    .unwrap_or_default(),
                many => texts.count_splines(many.len()),
            };
            texts.color_all_strands(&name, count)
        }
        _ if count == 1 => strand.name.clone(),
        _ => texts.count_strands(count),
    };
    section_heading(ui, &format!("{} · {who}", texts.heading_color));
    if count > 1 {
        note(ui, &texts.color_multi_note(count, &strand.name));
    }
    let values = strand.to_full_value();
    let value = |key: &str| crate::session::number_of(&values, key);
    let target = PropTarget::Color;

    // The two ways of giving the colour (`COL-7`). Each keeps its values while the other
    // one is shown, so the switch loses nothing.
    let melanin = strand.color_mode == ColorMode::Melanin;
    let mut mode = strand.color_mode;
    let mut switched = false;
    ui.horizontal(|ui| {
        row_label(ui, texts.field_color_mode);
        let segments = [
            Segment::new(ColorMode::Colors, texts.color_mode_colors)
                .tooltip(texts.color_mode_colors_tip),
            Segment::new(ColorMode::Melanin, texts.color_mode_melanin)
                .tooltip(texts.color_mode_melanin_tip),
        ];
        let control = ui.scope(|ui| segmented(ui, &mut mode, &segments, true));
        switched = control.inner;
        // Where the switch is, for the tests of this tab: the control has no id of its own.
        #[cfg(test)]
        ui.ctx()
            .data_mut(|d| d.insert_temp(mode_switch_id(), control.response.rect));
    });
    if switched {
        session.set_prop(&target, "colorMode", mode.key(), false);
    }
    if melanin {
        let p = |key: &str| param(&PIGMENT_PARAMS, key);
        slider_limited(ui, session, &target, p("melanin"), value("melanin"));
        slider_limited(ui, session, &target, p("redness"), value("redness"));
        let info = p("saturation");
        slider_limited(ui, session, &target, info, value("saturation"));
    }
    // The colour fields of the way that is shown: key, label, tooltip, value.
    let rows: Vec<(&str, &str, Option<&str>, &str)> = if melanin {
        vec![
            ("dye", texts.field_dye, Some(texts.dye_tip), &strand.dye),
            (
                "tintRoot",
                texts.field_root_tint,
                Some(texts.root_tint_tip),
                &strand.tint_root,
            ),
            (
                "tintTip",
                texts.field_tip_tint,
                Some(texts.tip_tint_tip),
                &strand.tint_tip,
            ),
        ]
    } else {
        vec![
            ("colRoot", texts.field_root_color, None, &strand.col_root),
            ("colTip", texts.field_tip_color, None, &strand.col_tip),
        ]
    };
    for (key, label, hint, current) in rows {
        color_row(
            ui,
            session,
            &mut state.recent_colors,
            key,
            (label, hint),
            current,
        );
    }
    // What the strand shows at its root and at its tip: the two colours, or the pigment
    // under its dye and its tints.
    let shown = StrandColor::from_strand(&strand);
    let rgb = |c: [u8; 3]| Color32::from_rgb(c[0], c[1], c[2]);
    gradient_bar(
        ui,
        rgb(shown.swatch(false)),
        rgb(shown.swatch(true)),
        strand.grad_pos,
        strand.grad_len,
    );
    ui.horizontal(|ui| {
        ui.label(
            egui::RichText::new(texts.gradient_root)
                .size(11.0)
                .color(theme::TEXT_DIM),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(
                egui::RichText::new(texts.gradient_tip)
                    .size(11.0)
                    .color(theme::TEXT_DIM),
            );
        });
    });

    let p = |key: &str| param(&COLOR_PARAMS, key);
    slider(ui, session, &target, p("gradPos"), value("gradPos"));
    slider(ui, session, &target, p("gradLen"), value("gradLen"));
    section_heading(ui, texts.heading_variation);
    if melanin {
        let info = param(&PIGMENT_PARAMS, "melaninVar");
        slider_limited(ui, session, &target, info, value("melaninVar"));
    }
    slider(ui, session, &target, p("valVar"), value("valVar"));
    slider(ui, session, &target, p("hueVar"), value("hueVar"));
    section_heading(ui, texts.heading_specular);
    slider(ui, session, &target, p("spec"), value("spec"));

    preset_chips(ui, session, false, true, &mut state.color_preset_name);
    note(ui, texts.color_note);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::test_harness::{button, key, moved, Harness};
    use fhs_core::{PresetLibrary, Project};

    const SAMPLE: &str = include_str!("../../../../samples/LongHair_A.fhs.json");

    struct Tab {
        session: Session,
        state: PanelState,
        harness: Harness,
    }

    impl Tab {
        fn new(strands: &[&str]) -> Self {
            let project = Project::from_json_str(SAMPLE).expect("sample");
            let mut session = Session::new(project, PresetLibrary::defaults(), None);
            let ids = strands.iter().map(|id| (*id).to_owned()).collect();
            session.set_sel(Some(NodeKind::Strand), ids, false);
            Self {
                session,
                state: PanelState::default(),
                harness: Harness::new(340.0, 1000.0),
            }
        }

        /// One frame of the tab, and what the application does after every frame: a run
        /// of typing ends when no field has the keyboard and no button is down.
        fn frame(&mut self, events: Vec<egui::Event>) {
            let (session, state) = (&mut self.session, &mut self.state);
            self.harness.frame(events, |ui| show(ui, session, state));
            let ctx = &self.harness.ctx;
            if !ctx.input(|i| i.pointer.any_down()) && !ctx.egui_wants_keyboard_input() {
                self.session.editor.break_coalescing();
            }
        }

        fn click(&mut self, pos: egui::Pos2) {
            self.frame(vec![moved(pos)]);
            self.frame(vec![button(pos, true)]);
            self.frame(vec![button(pos, false)]);
            self.frame(vec![]);
        }

        fn hex_rect(&self, key: &str) -> egui::Rect {
            self.harness
                .ctx
                .read_response(hex_field_id(key))
                .expect("hex field")
                .rect
        }

        fn root(&self, strand: &str) -> String {
            self.session
                .project()
                .strand(strand)
                .unwrap()
                .col_root
                .clone()
        }

        fn tip(&self, strand: &str) -> String {
            self.session
                .project()
                .strand(strand)
                .unwrap()
                .col_tip
                .clone()
        }
    }

    fn select_all() -> egui::Event {
        egui::Event::Key {
            key: egui::Key::A,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::COMMAND,
        }
    }

    /// `COL-5`: a value pasted or typed into the hex field of Root color goes to every
    /// selected strand, is one undo step for the whole visit of the field and counts as a
    /// colour used; nonsense changes nothing.
    #[test]
    fn a_hex_value_goes_to_all_selected_strands_as_one_undo_step() {
        let mut tab = Tab::new(&["n2", "n5"]);
        tab.frame(vec![]);
        let before = (tab.root("n2"), tab.root("n5"), tab.tip("n5"));
        let steps = tab.session.editor.undo_len();
        let field = tab.hex_rect("colRoot").center();

        // A click selects the whole value; a paste replaces it and applies at once.
        tab.click(field);
        tab.frame(vec![egui::Event::Paste("A1B2C3".to_owned())]);
        assert_eq!(
            (tab.root("n2"), tab.root("n5")),
            ("#a1b2c3".into(), "#a1b2c3".into())
        );
        assert_eq!(tab.tip("n5"), before.2, "the tip colour is another field");
        assert_eq!(tab.session.editor.undo_len(), steps + 1);
        assert!(
            tab.state.recent_colors.is_empty(),
            "not used before the field is left"
        );
        // Typed over in the same visit: still that one undo step.
        tab.frame(vec![select_all()]);
        tab.frame(vec![egui::Event::Text("#00ff7f".to_owned())]);
        assert_eq!(tab.root("n5"), "#00ff7f");
        assert_eq!(tab.session.editor.undo_len(), steps + 1);
        tab.frame(vec![key(egui::Key::Enter)]);
        tab.frame(vec![]);
        assert_eq!(tab.state.recent_colors.colors(), [[0x00, 0xff, 0x7f]]);
        // One undo brings both strands back to what they had.
        tab.session.undo();
        assert_eq!(
            (tab.root("n2"), tab.root("n5")),
            (before.0.clone(), before.1.clone())
        );
        tab.session.redo();
        assert_eq!(tab.root("n2"), "#00ff7f");

        // A second visit is a second undo step; the short form applies on Enter.
        let steps = tab.session.editor.undo_len();
        tab.click(field);
        tab.frame(vec![egui::Event::Text("fa0".to_owned())]);
        assert_eq!(tab.root("n2"), "#00ff7f", "not while typing");
        tab.frame(vec![key(egui::Key::Enter)]);
        tab.frame(vec![]);
        assert_eq!(
            (tab.root("n2"), tab.root("n5")),
            ("#ffaa00".into(), "#ffaa00".into())
        );
        assert_eq!(tab.session.editor.undo_len(), steps + 1);
        assert_eq!(
            tab.state.recent_colors.colors(),
            [[0xff, 0xaa, 0x00], [0x00, 0xff, 0x7f]]
        );

        // Nonsense: nothing changes, no undo step, nothing used.
        let steps = tab.session.editor.undo_len();
        let revision = tab.session.editor.revision();
        tab.click(field);
        tab.frame(vec![egui::Event::Paste("rgb(1, 2, 3)".to_owned())]);
        tab.frame(vec![key(egui::Key::Enter)]);
        tab.frame(vec![]);
        assert_eq!(tab.root("n2"), "#ffaa00");
        assert_eq!(
            (tab.session.editor.undo_len(), tab.session.editor.revision()),
            (steps, revision)
        );
        assert_eq!(tab.state.recent_colors.colors().len(), 2);

        // The field of Tip color writes the tip colour, and the list is one for both.
        let field = tab.hex_rect("colTip").center();
        tab.click(field);
        tab.frame(vec![egui::Event::Paste("#00FF7F".to_owned())]);
        tab.frame(vec![key(egui::Key::Enter)]);
        tab.frame(vec![]);
        assert_eq!(
            (tab.tip("n2"), tab.tip("n5")),
            ("#00ff7f".into(), "#00ff7f".into())
        );
        assert_eq!(tab.root("n2"), "#ffaa00");
        assert_eq!(
            tab.state.recent_colors.colors(),
            [[0x00, 0xff, 0x7f], [0xff, 0xaa, 0x00]],
            "used again: up, not twice"
        );
    }

    impl Tab {
        fn strand(&self, id: &str) -> fhs_core::Strand {
            self.session.project().strand(id).unwrap().clone()
        }

        /// Clicks one half of the switch between colours and pigment.
        fn switch_to(&mut self, mode: ColorMode) {
            let rect: egui::Rect = self
                .harness
                .ctx
                .data(|d| d.get_temp(mode_switch_id()))
                .expect("the switch was drawn");
            let x = match mode {
                ColorMode::Colors => rect.left() + rect.width() * 0.25,
                ColorMode::Melanin => rect.left() + rect.width() * 0.75,
            };
            self.click(egui::pos2(x, rect.center().y));
        }

        fn has_hex(&self, key: &str) -> bool {
            self.harness.ctx.read_response(hex_field_id(key)).is_some()
        }
    }

    /// `COL-7`: the switch at the top changes the way the colour is given for all selected
    /// strands as one undo step; each way shows its own rows and keeps its values while
    /// the other one is shown.
    #[test]
    fn the_switch_changes_the_way_and_keeps_the_values_of_both() {
        let mut tab = Tab::new(&["n2", "n5"]);
        tab.frame(vec![]);
        assert!(tab.has_hex("colRoot") && tab.has_hex("colTip"));
        let before = (tab.strand("n2"), tab.strand("n5"));
        let steps = tab.session.editor.undo_len();

        tab.switch_to(ColorMode::Melanin);
        for id in ["n2", "n5"] {
            assert_eq!(tab.strand(id).color_mode, ColorMode::Melanin, "{id}");
        }
        assert_eq!(tab.session.editor.undo_len(), steps + 1, "one undo step");
        assert_eq!(
            (tab.root("n2"), tab.tip("n5")),
            (before.0.col_root.clone(), before.1.col_tip.clone()),
            "the two colours stay with the strands"
        );
        // A click on the half that is already chosen does nothing.
        let revision = tab.session.editor.revision();
        tab.switch_to(ColorMode::Melanin);
        assert_eq!(tab.session.editor.revision(), revision);

        // The fields of the pigment write to both strands; dye and tints count as used.
        tab.click(tab.hex_rect("dye").center());
        tab.frame(vec![egui::Event::Paste("#ffd0a0".to_owned())]);
        tab.frame(vec![key(egui::Key::Enter)]);
        tab.frame(vec![]);
        tab.click(tab.hex_rect("tintTip").center());
        tab.frame(vec![egui::Event::Paste("fff0d8".to_owned())]);
        tab.frame(vec![key(egui::Key::Enter)]);
        tab.frame(vec![]);
        for id in ["n2", "n5"] {
            let strand = tab.strand(id);
            assert_eq!(
                (
                    strand.dye.as_str(),
                    strand.tint_tip.as_str(),
                    strand.tint_root.as_str()
                ),
                ("#ffd0a0", "#fff0d8", "#ffffff"),
                "{id}"
            );
        }
        assert_eq!(tab.session.editor.undo_len(), steps + 3);
        assert_eq!(
            tab.state.recent_colors.colors(),
            [[0xff, 0xf0, 0xd8], [0xff, 0xd0, 0xa0]]
        );
        assert!(tab.has_hex("tintRoot"));

        // Back to colours: the pigment keeps what was set, the colours are as before.
        tab.switch_to(ColorMode::Colors);
        tab.frame(vec![]);
        let now = tab.strand("n2");
        assert_eq!(now.color_mode, ColorMode::Colors);
        assert_eq!(
            (now.dye.as_str(), now.col_root.as_str()),
            ("#ffd0a0", before.0.col_root.as_str())
        );
        assert_eq!(
            StrandColor::from_strand(&now).albedo(0.3, 0.2, -0.4, 1.0),
            StrandColor::from_strand(&before.0).albedo(0.3, 0.2, -0.4, 1.0),
            "and it looks as before"
        );
        tab.click(tab.hex_rect("colRoot").center());
        tab.frame(vec![egui::Event::Paste("#123456".to_owned())]);
        tab.frame(vec![key(egui::Key::Enter)]);
        tab.frame(vec![]);
        tab.switch_to(ColorMode::Melanin);
        let now = tab.strand("n5");
        assert_eq!(
            (now.color_mode, now.col_root.as_str(), now.dye.as_str()),
            (ColorMode::Melanin, "#123456", "#ffd0a0")
        );
        // Undo walks back through the switch like through every other change.
        tab.session.undo();
        assert_eq!(tab.strand("n5").color_mode, ColorMode::Colors);
    }

    /// `COL-7`: the sliders of the pigment are ordinary property rows (one coalesced run is
    /// one undo step for all selected strands), and the tab draws in both ways.
    #[test]
    fn the_pigment_rows_draw_and_write_like_the_other_rows() {
        let mut tab = Tab::new(&["n2", "n5"]);
        tab.session
            .set_prop(&PropTarget::Color, "colorMode", "melanin", false);
        let steps = tab.session.editor.undo_len();
        // A drag sends many values: one undo step.
        for value in [0.52, 0.55, 0.61] {
            assert!(tab
                .session
                .set_prop(&PropTarget::Color, "melanin", value, true));
        }
        tab.session.editor.break_coalescing();
        assert!(tab
            .session
            .set_prop(&PropTarget::Color, "redness", 0.8, true));
        assert_eq!(tab.session.editor.undo_len(), steps + 2);
        for id in ["n2", "n5"] {
            let strand = tab.strand(id);
            assert_eq!((strand.melanin, strand.redness), (0.61, 0.8), "{id}");
        }
        // The core refuses a value outside the scale; the row never sends one.
        assert!(!tab
            .session
            .set_prop(&PropTarget::Color, "melanin", 1.5, true));
        assert_eq!(tab.strand("n2").melanin, 0.61);
        tab.session.take_notes();

        // The language is one for the whole program, and other tests draw at the same
        // time: this one leaves it alone.
        for mode in ColorMode::ALL {
            tab.session
                .set_prop(&PropTarget::Color, "colorMode", mode.key(), false);
            tab.frame(vec![]);
            tab.frame(vec![]);
            let melanin = mode == ColorMode::Melanin;
            for key in ["dye", "tintRoot", "tintTip"] {
                assert_eq!(tab.has_hex(key), melanin, "{key} in {mode:?}");
            }
            for key in ["colRoot", "colTip"] {
                assert_eq!(tab.has_hex(key), !melanin, "{key} in {mode:?}");
            }
        }
    }

    /// `COL-7`: the tab as a picture in both ways of giving the colour, for a look at it
    /// where no window can be opened (`target/test-pictures/color_tab_*.png`). The two
    /// pictures differ, and each shows the gradient bar in the colour of its way.
    #[test]
    fn the_tab_is_drawn_in_both_ways() {
        use crate::ui::test_harness::{picture, save_picture};
        let mut pictures = Vec::new();
        for (name, mode) in [
            ("colors", ColorMode::Colors),
            ("melanin", ColorMode::Melanin),
        ] {
            let mut tab = Tab::new(&["n2"]);
            for (key, value) in [
                ("colorMode", serde_json::json!(mode.key())),
                ("melanin", serde_json::json!(0.6)),
                ("redness", serde_json::json!(0.8)),
                ("tintTip", serde_json::json!("#ffe0b0")),
            ] {
                tab.session.set_prop(&PropTarget::Color, key, value, false);
            }
            let (session, state) = (&mut tab.session, &mut tab.state);
            let drawn = picture(340.0, 620.0, 3, |ui| show(ui, session, state));
            save_picture(&format!("color_tab_{name}"), &drawn);
            pictures.push(drawn);
        }
        assert_ne!(pictures[0], pictures[1]);
        // The pigment colour of Melanin 0.6, Redness 0.8 (88, 33, 22) fills the left part of
        // the gradient bar. The tab of colours has it only on the chip of the preset Auburn.
        let has = |picture: &image::RgbaImage, rgb: [u8; 3]| {
            picture
                .pixels()
                .filter(|p| (0..3).all(|i| p.0[i].abs_diff(rgb[i]) <= 1))
                .count()
        };
        let (colours, pigment) = (
            has(&pictures[0], [88, 33, 22]),
            has(&pictures[1], [88, 33, 22]),
        );
        assert!(pigment > colours + 1000, "{pigment} against {colours}");
        // The tab of colours shows the root colour of the strand instead.
        assert!(
            has(&pictures[0], [0x2b, 0x1a, 0x10]) > has(&pictures[1], [0x2b, 0x1a, 0x10]) + 500
        );
    }

    /// With a card selected the fields write to all its strands (`COL-3`).
    #[test]
    fn the_hex_field_of_a_card_writes_to_all_its_strands() {
        let mut tab = Tab::new(&["n2"]);
        let card = tab
            .session
            .project()
            .card_of(&fhs_core::NodeRef::strand("n2"))
            .expect("card")
            .clone();
        assert!(card.all_strands().count() > 1);
        tab.session
            .set_sel(Some(NodeKind::Card), vec![card.id.clone()], false);
        tab.frame(vec![]);
        let steps = tab.session.editor.undo_len();
        tab.click(tab.hex_rect("colTip").center());
        tab.frame(vec![egui::Event::Paste("#abcdef".to_owned())]);
        tab.frame(vec![key(egui::Key::Enter)]);
        for strand in card.all_strands() {
            assert_eq!(tab.tip(&strand.id), "#abcdef", "{}", strand.id);
        }
        assert_eq!(tab.session.editor.undo_len(), steps + 1);
    }
}
