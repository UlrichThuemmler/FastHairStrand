//! The question before unsaved changes would be lost (`FILE-3`): on closing the window, on
//! File → New and on opening another project. A window of the application itself, not a
//! native dialog, so it looks like the rest and can be driven like the rest.

use crate::i18n::tr;
use crate::theme;

/// What the user answered.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    /// Save, then go on. Without a file name this leads to "Save As".
    Save,
    /// Go on and lose the changes.
    Discard,
    /// Stay: nothing is closed, replaced or lost.
    Cancel,
}

/// The three buttons in the order they are shown.
const ANSWERS: [Answer; 3] = [Answer::Save, Answer::Discard, Answer::Cancel];

/// Title, question and the three buttons. Returns the answer of this frame and where the
/// buttons are (in the order of [`ANSWERS`]; the tests click there).
fn content(ui: &mut egui::Ui, name: &str) -> (Option<Answer>, [egui::Rect; 3]) {
    let texts = tr();
    let mut answer = None;
    let mut rects = [egui::Rect::NOTHING; 3];
    ui.set_max_width(420.0);
    ui.strong(texts.unsaved_title);
    ui.separator();
    ui.add_space(4.0);
    ui.add(egui::Label::new(texts.unsaved_text(name)).wrap());
    ui.add_space(12.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        let labels = [
            texts.button_save,
            texts.button_dont_save,
            texts.button_cancel,
        ];
        for (index, (label, kind)) in labels.into_iter().zip(ANSWERS).enumerate() {
            let size = egui::vec2(104.0, 26.0);
            // Saving is the answer that loses nothing: it is the accented button.
            let button = if kind == Answer::Save {
                egui::Button::new(egui::RichText::new(label).color(egui::Color32::WHITE))
                    .fill(theme::ACCENT)
            } else {
                egui::Button::new(label)
            };
            let response = ui.add(button.min_size(size));
            rects[index] = response.rect;
            if response.clicked() {
                answer = Some(kind);
            }
        }
    });
    (answer, rects)
}

/// Shows the question for the project `name`. Returns the answer in the frame it is given;
/// Escape and a click outside mean Cancel.
pub fn show(ctx: &egui::Context, name: &str) -> Option<Answer> {
    let modal =
        egui::Modal::new(egui::Id::new("unsaved_changes")).show(ctx, |ui| content(ui, name).0);
    modal
        .inner
        .or(modal.should_close().then_some(Answer::Cancel))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::test_harness::{button, key, moved, Harness};

    fn frame(harness: &mut Harness, events: Vec<egui::Event>) -> (Option<Answer>, [egui::Rect; 3]) {
        let mut result = (None, [egui::Rect::NOTHING; 3]);
        harness.frame(events, |ui| {
            let area = egui::Rect::from_min_size(egui::pos2(40.0, 40.0), egui::vec2(460.0, 200.0));
            result = ui
                .scope_builder(egui::UiBuilder::new().max_rect(area), |ui| {
                    content(ui, "Head.fhs.json")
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
    fn escape_and_a_click_outside_mean_cancel() {
        let mut harness = Harness::new(900.0, 600.0);
        let mut answer = None;
        for _ in 0..3 {
            harness.frame(vec![], |ui| answer = show(ui.ctx(), "Head.fhs.json"));
            assert_eq!(answer, None);
        }
        harness.frame(vec![key(egui::Key::Escape)], |ui| {
            answer = show(ui.ctx(), "Head.fhs.json");
        });
        assert_eq!(answer, Some(Answer::Cancel));
    }
}
