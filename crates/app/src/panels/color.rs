//! The Color tab (spec section 8). With a card selected it edits all strands of the card,
//! with a custom spline all strands on it, otherwise the selected strands (`COL-3`).

use egui::{Color32, Sense, Stroke, StrokeKind};
use fhs_core::color::hex_color;
use fhs_core::ranges::COLOR_PARAMS;
use fhs_core::NodeKind;
use serde_json::Value;

use super::props::{empty, param, parse_color, preset_chips, slider};
use super::PanelState;
use crate::i18n::tr;
use crate::session::{PropTarget, Session};
use crate::theme;
use crate::ui::color_picker::{color_button, hex_field, RecentColors};
use crate::ui::slider::row_label;
use crate::ui::widgets::{note, section_heading};

/// Id of the hex field of a colour property. There is one Color tab, so the id does not
/// depend on where the row is drawn.
fn hex_field_id(key: &str) -> egui::Id {
    egui::Id::new(("color_hex", key))
}

/// A colour button with its popup and a hex field (`COL-5`, `COL-6`); both write `#rrggbb`
/// into a property of the target strands.
fn color_row(
    ui: &mut egui::Ui,
    session: &mut Session,
    recent: &mut RecentColors,
    key: &str,
    label: &str,
    current: &str,
) {
    ui.horizontal(|ui| {
        row_label(ui, label);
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
    color_row(
        ui,
        session,
        &mut state.recent_colors,
        "colRoot",
        texts.field_root_color,
        &strand.col_root,
    );
    color_row(
        ui,
        session,
        &mut state.recent_colors,
        "colTip",
        texts.field_tip_color,
        &strand.col_tip,
    );
    gradient_bar(
        ui,
        parse_color(&strand.col_root),
        parse_color(&strand.col_tip),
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

    let values = serde_json::to_value(&strand).unwrap_or(Value::Null);
    let value = |key: &str| crate::session::number_of(&values, key);
    let target = PropTarget::Color;
    let p = |key: &str| param(&COLOR_PARAMS, key);
    slider(ui, session, &target, p("gradPos"), value("gradPos"));
    slider(ui, session, &target, p("gradLen"), value("gradLen"));
    section_heading(ui, texts.heading_variation);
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
