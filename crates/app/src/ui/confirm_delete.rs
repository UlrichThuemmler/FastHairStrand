//! The question before a material ID is deleted together with its cards (`MAT-1`, decided
//! 2026-12-15). A window of the application like the one for unsaved changes
//! ([`super::unsaved`]). An empty material ID is deleted without it; MCP and headless are
//! never asked.

use crate::i18n::tr;
use crate::theme;

/// The two buttons in the order they are shown: delete (`true`), cancel (`false`).
const ANSWERS: [bool; 2] = [true, false];

/// Colour of the button that deletes: the one answer that loses something.
const DELETE_FILL: egui::Color32 = egui::Color32::from_rgb(0xb0, 0x3a, 0x3a);

/// Title, question and the two buttons. Returns the answer of this frame and where the
/// buttons are (in the order of [`ANSWERS`]; the tests click there).
fn content(ui: &mut egui::Ui, name: &str, cards: usize) -> (Option<bool>, [egui::Rect; 2]) {
    let texts = tr();
    let mut answer = None;
    let mut rects = [egui::Rect::NOTHING; 2];
    ui.set_max_width(420.0);
    ui.strong(texts.delete_id_title);
    ui.separator();
    ui.add_space(4.0);
    ui.add(egui::Label::new(texts.delete_id_text(name, cards)).wrap());
    ui.add_space(12.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        let labels = [texts.button_delete, texts.button_cancel];
        for (index, (label, delete)) in labels.into_iter().zip(ANSWERS).enumerate() {
            let size = egui::vec2(104.0, 26.0);
            let button = if delete {
                egui::Button::new(egui::RichText::new(label).color(egui::Color32::WHITE))
                    .fill(DELETE_FILL)
            } else {
                egui::Button::new(egui::RichText::new(label).color(theme::TEXT))
            };
            let response = ui.add(button.min_size(size));
            rects[index] = response.rect;
            if response.clicked() {
                answer = Some(delete);
            }
        }
    });
    (answer, rects)
}

/// Shows the question for the material ID `name` with `cards` cards. Returns `Some(true)`
/// for "Delete" and `Some(false)` for "Cancel" in the frame the answer is given; Escape and
/// a click outside mean Cancel.
pub fn show(ctx: &egui::Context, name: &str, cards: usize) -> Option<bool> {
    let modal = egui::Modal::new(egui::Id::new("delete_material_id"))
        .show(ctx, |ui| content(ui, name, cards).0);
    modal.inner.or(modal.should_close().then_some(false))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::test_harness::{button, key, moved, Harness};

    fn frame(harness: &mut Harness, events: Vec<egui::Event>) -> (Option<bool>, [egui::Rect; 2]) {
        let mut result = (None, [egui::Rect::NOTHING; 2]);
        harness.frame(events, |ui| {
            let area = egui::Rect::from_min_size(egui::pos2(40.0, 40.0), egui::vec2(460.0, 200.0));
            result = ui
                .scope_builder(egui::UiBuilder::new().max_rect(area), |ui| {
                    content(ui, "Fringe", 2)
                })
                .inner;
        });
        result
    }

    #[test]
    fn each_button_gives_its_answer() {
        for (index, expected) in ANSWERS.into_iter().enumerate() {
            let mut harness = Harness::new(900.0, 600.0);
            let (answer, rects) = frame(&mut harness, vec![]);
            assert_eq!(answer, None, "nothing is answered without input");
            assert!(rects.iter().all(|r| r.width() >= 100.0), "{rects:?}");
            let at = rects[index].center();
            frame(&mut harness, vec![moved(at)]);
            frame(&mut harness, vec![button(at, true)]);
            let (answer, _) = frame(&mut harness, vec![button(at, false)]);
            assert_eq!(answer, Some(expected));
        }
    }

    #[test]
    fn escape_means_cancel() {
        let mut harness = Harness::new(900.0, 600.0);
        let mut answer = None;
        for _ in 0..3 {
            harness.frame(vec![], |ui| answer = show(ui.ctx(), "Fringe", 2));
            assert_eq!(answer, None);
        }
        harness.frame(vec![key(egui::Key::Escape)], |ui| {
            answer = show(ui.ctx(), "Fringe", 2);
        });
        assert_eq!(answer, Some(false));
    }

    /// The question names the material ID and how many cards go with it, in both languages.
    #[test]
    fn the_question_names_the_material_id_and_its_cards() {
        for texts in [&crate::i18n::EN, &crate::i18n::DE] {
            let text = texts.delete_id_text("Fringe", 2);
            assert!(text.contains("Fringe") && text.contains('2'), "{text}");
            assert_ne!(text, texts.delete_id_text("Fringe", 1));
        }
    }
}
