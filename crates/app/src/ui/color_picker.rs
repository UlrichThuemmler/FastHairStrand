//! Choosing a colour (spec `COL-5`, `COL-6`): the hex field, the colour button with its
//! popup, and the list of the colours used last.
//!
//! The popup is egui's own picker (2D field, hue bar, RGB numbers) with three additions:
//! on its left the ten colours used last, below it the swatches "Old" and "Current" and a
//! hex field. Nothing here knows the project: the widgets report the colour to set and the
//! colour that counts as used, and the caller writes it.

use egui::{Color32, FontId, Sense, Stroke, StrokeKind};
use fhs_core::color::{hex_color, parse_hex_input};

use crate::i18n::tr;
use crate::theme;

/// How many colours the list of the popup remembers.
pub const MAX_RECENT_COLORS: usize = 10;

/// The colours used last, the newest first, none twice, at most [`MAX_RECENT_COLORS`]. One
/// list for root and tip colour; it belongs to the program (`settings.ini`, key
/// `last_colors`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RecentColors(Vec<[u8; 3]>);

impl RecentColors {
    /// A colour was used: it moves to the top; the eleventh falls out.
    pub fn push(&mut self, color: [u8; 3]) {
        self.0.retain(|other| *other != color);
        self.0.insert(0, color);
        self.0.truncate(MAX_RECENT_COLORS);
    }

    pub fn colors(&self) -> &[[u8; 3]] {
        &self.0
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// The list as one line of the settings file: `#rrggbb,#rrggbb,…`.
    pub fn to_setting(&self) -> String {
        let colors: Vec<String> = self.0.iter().map(|c| hex_color(*c)).collect();
        colors.join(",")
    }

    /// Reads a line of the settings file. Entries that are no colour are skipped, a colour
    /// named twice counts once (at its first place), and what is beyond the limit is cut.
    pub fn from_setting(text: &str) -> Self {
        let mut colors: Vec<[u8; 3]> = Vec::new();
        for color in text.split([',', ';', ' ']).filter_map(parse_hex_input) {
            if colors.len() < MAX_RECENT_COLORS && !colors.contains(&color) {
                colors.push(color);
            }
        }
        Self(colors)
    }
}

/// What a colour widget asks for in one frame.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ColorEdit {
    /// Set this colour now. Values of one drag or one run of typing come one after the
    /// other and belong into one undo step.
    pub set: Option<[u8; 3]>,
    /// This colour was chosen for good (a hex value was entered, the popup was closed with
    /// another colour than it was opened with): it goes to the top of the recent list.
    pub used: Option<[u8; 3]>,
    /// The edit is over (the field was left, the popup closed): the undo step ends.
    pub finished: bool,
}

impl ColorEdit {
    /// Adds what another widget of the same row asked for in this frame.
    pub fn merge(&mut self, other: ColorEdit) {
        self.set = other.set.or(self.set);
        self.used = other.used.or(self.used);
        self.finished |= other.finished;
    }
}

fn color32(rgb: [u8; 3]) -> Color32 {
    Color32::from_rgb(rgb[0], rgb[1], rgb[2])
}

/// Width of a hex field in points: room for `#rrggbb` in the monospace font.
pub const HEX_FIELD_WIDTH: f32 = 72.0;

/// Text of a hex field while it has the keyboard, and the colour it had when it got it.
#[derive(Clone, Default)]
struct HexEdit {
    text: String,
    start: [u8; 3],
}

/// What typed text means while the field still has the keyboard: only a complete value
/// counts (six digits, with or without `#`). The short form `#abc` would otherwise be taken
/// on the way to `#abcdef`; it is read when the field is left ([`parse_hex_input`]).
pub fn complete_hex(text: &str) -> Option<[u8; 3]> {
    let text = text.trim();
    let digits = text.strip_prefix('#').unwrap_or(text);
    (digits.len() == 6).then(|| parse_hex_input(text)).flatten()
}

/// What leaving a hex field does (`COL-5`): the colour to set, if the text is one and not
/// the current colour already. Text that is no colour changes nothing.
pub fn hex_on_leave(text: &str, current: [u8; 3]) -> Option<[u8; 3]> {
    parse_hex_input(text).filter(|color| *color != current)
}

/// A text field with the colour as `#rrggbb` (`COL-5`). The whole value is selected when
/// the field gets the keyboard, so Ctrl+C copies it and Ctrl+V replaces it at once.
/// Accepted are `#rrggbb`, `rrggbb`, `#rgb` and `rgb` in any case with blanks around; a
/// complete value applies while typing or pasting, the short form when the field is left
/// (Enter, Tab, a click elsewhere). Anything else changes nothing and the field shows the
/// valid colour again.
pub fn hex_field(ui: &mut egui::Ui, id: egui::Id, current: [u8; 3]) -> ColorEdit {
    let mut out = ColorEdit::default();
    let stored = ui.data(|d| d.get_temp::<HexEdit>(id));
    let mut text = stored
        .as_ref()
        .map_or_else(|| hex_color(current), |edit| edit.text.clone());
    let response = ui
        .add(
            egui::TextEdit::singleline(&mut text)
                .id(id)
                .desired_width(HEX_FIELD_WIDTH - 10.0)
                .margin(egui::Margin::symmetric(5, 2))
                .char_limit(16)
                .font(FontId::monospace(12.0)),
        )
        .on_hover_text(tr().color_hex_tip);
    if response.gained_focus() {
        // Select everything: copy and paste act on the whole value.
        if let Some(mut state) = egui::TextEdit::load_state(ui.ctx(), id) {
            let end = egui::text::CCursor::new(text.chars().count());
            let all = egui::text::CCursorRange::two(egui::text::CCursor::new(0), end);
            state.cursor.set_char_range(Some(all));
            state.store(ui.ctx(), id);
        }
    }
    if response.has_focus() || response.lost_focus() {
        let start = stored.map_or(current, |edit| edit.start);
        let mut now = current;
        if response.changed() {
            if let Some(color) = complete_hex(&text).filter(|color| *color != current) {
                out.set = Some(color);
                now = color;
            }
        }
        if response.lost_focus() {
            if let Some(color) = hex_on_leave(&text, now) {
                out.set = Some(color);
                now = color;
            }
            // A value was entered: it counts as used, once, when the field is left.
            if now != start {
                out.used = Some(now);
            }
            out.finished = true;
            ui.data_mut(|d| d.remove_temp::<HexEdit>(id));
        } else {
            ui.data_mut(|d| d.insert_temp(id, HexEdit { text, start }));
        }
    }
    out
}

/// A filled box with a border; `Sense::click()` makes it a button.
fn swatch(
    ui: &mut egui::Ui,
    size: egui::Vec2,
    color: Option<[u8; 3]>,
    sense: Sense,
) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(size, sense);
    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        // Without a colour: an empty place of the recent list.
        let fill = color.map_or(theme::INPUT, color32);
        painter.rect_filled(rect, 2.0, fill);
        let hot = color.is_some() && sense.senses_click() && response.hovered();
        let border = if hot {
            theme::ACCENT_BRIGHT
        } else {
            theme::LINE
        };
        painter.rect_stroke(rect, 2.0, Stroke::new(1.0, border), StrokeKind::Inside);
    }
    response
}

/// State of an open popup.
#[derive(Clone, Default)]
struct PickerState {
    /// The colour when the popup was opened ("Old").
    old: [u8; 3],
    /// The colour of the picker with its hue and saturation, which a colour alone does not
    /// carry (black has no hue): kept so that the picker does not jump while dragging.
    hsva: egui::ecolor::Hsva,
    /// The colour `hsva` stands for. If the project shows another one (undo, a click on a
    /// preset), the picker follows it.
    rgb: [u8; 3],
    /// Number of the last pass that drew the popup (`Context::cumulative_pass_nr`). The
    /// window only draws when something happens, so time says nothing here: a popup that
    /// is left open for a minute is still the same popup.
    seen: u64,
}

impl PickerState {
    fn show(&mut self, color: [u8; 3]) {
        self.hsva = egui::ecolor::Hsva::from_srgb(color);
        self.rgb = color;
    }
}

/// Where the swatches of the popup were drawn, for the tests: the recent colours from the
/// top, then "Old".
#[cfg(test)]
#[derive(Clone)]
struct DrawnSwatches {
    recent: Vec<egui::Rect>,
    old: egui::Rect,
}

/// Side of the 2D field of the picker in points.
const PICKER_SIZE: f32 = 250.0;
const RECENT_SWATCH: f32 = 22.0;

/// What is inside the popup. Returns the edit of this frame.
fn popup_content(
    ui: &mut egui::Ui,
    popup_id: egui::Id,
    state: &mut PickerState,
    recent: &RecentColors,
) -> ColorEdit {
    let texts = tr();
    let mut out = ColorEdit::default();
    #[cfg(test)]
    let mut drawn = DrawnSwatches {
        recent: Vec::new(),
        old: egui::Rect::NOTHING,
    };
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(8.0, 3.0);
        // Left: the colours used last, the newest on top; empty places are shown as such.
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 3.0;
            for index in 0..MAX_RECENT_COLORS {
                let color = recent.colors().get(index).copied();
                let sense = if color.is_some() {
                    Sense::click()
                } else {
                    Sense::hover()
                };
                let response = swatch(ui, egui::Vec2::splat(RECENT_SWATCH), color, sense);
                #[cfg(test)]
                drawn.recent.push(response.rect);
                if let Some(color) = color {
                    let response =
                        response.on_hover_text(texts.color_recent_tip(&hex_color(color)));
                    if response.clicked() {
                        state.show(color);
                        out.set = Some(color);
                    }
                }
            }
        });
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 4.0;
            ui.spacing_mut().slider_width = PICKER_SIZE;
            if egui::color_picker::color_picker_hsva_2d(
                ui,
                &mut state.hsva,
                egui::color_picker::Alpha::Opaque,
            ) {
                let color = state.hsva.to_srgb();
                state.rgb = color;
                out.set = Some(color);
            }
            ui.add_space(2.0);
            // Old and Current side by side; a click on Old brings the old colour back.
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                let label = |ui: &mut egui::Ui, text: &str| {
                    ui.label(egui::RichText::new(text).size(11.5).color(theme::TEXT_DIM));
                };
                let size = egui::vec2(64.0, 22.0);
                label(ui, texts.color_old);
                let old = swatch(ui, size, Some(state.old), Sense::click())
                    .on_hover_text(texts.color_old_tip(&hex_color(state.old)));
                #[cfg(test)]
                {
                    drawn.old = old.rect;
                }
                if old.clicked() && state.rgb != state.old {
                    let color = state.old;
                    state.show(color);
                    out.set = Some(color);
                }
                label(ui, texts.color_current);
                swatch(ui, size, Some(state.rgb), Sense::hover())
                    .on_hover_text(hex_color(state.rgb));
            });
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                ui.label(
                    egui::RichText::new(texts.color_hex)
                        .size(11.5)
                        .color(theme::TEXT_DIM),
                );
                let edit = hex_field(ui, popup_id.with("hex"), state.rgb);
                if let Some(color) = edit.set {
                    state.show(color);
                }
                out.merge(edit);
            });
        });
    });
    #[cfg(test)]
    ui.data_mut(|d| d.insert_temp(popup_id.with("drawn"), drawn));
    out
}

/// What closing the popup means for the recent list: the colour it was closed with, if it
/// is another one than it was opened with.
pub fn used_on_close(old: [u8; 3], current: [u8; 3]) -> Option<[u8; 3]> {
    (old != current).then_some(current)
}

/// The colour button of a property row with its popup (`COL-6`). `current` is the colour
/// the project holds; the popup stays open until a click outside it.
pub fn color_button(
    ui: &mut egui::Ui,
    id_salt: impl std::hash::Hash + std::fmt::Debug,
    current: [u8; 3],
    recent: &RecentColors,
) -> ColorEdit {
    let texts = tr();
    let popup_id = ui.make_persistent_id(("color_popup", id_salt));
    let open = egui::Popup::is_id_open(ui.ctx(), popup_id);
    let size = egui::vec2(ui.spacing().interact_size.x, ui.spacing().interact_size.y);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        painter.rect_filled(rect, 2.0, color32(current));
        let border = if open || response.hovered() {
            theme::ACCENT_BRIGHT
        } else {
            theme::LINE
        };
        painter.rect_stroke(rect, 2.0, Stroke::new(1.0, border), StrokeKind::Inside);
    }
    let response = response.on_hover_text(texts.color_button_tip);
    // A state belongs to the popup that is open now if the pass before this one drew it.
    // One that was not drawn belongs to a popup that vanished with its tab.
    let pass = ui.ctx().cumulative_pass_nr();
    let fresh = |state: &PickerState| pass.saturating_sub(state.seen) <= 1;
    let mut out = ColorEdit::default();
    let stored = ui.data(|d| d.get_temp::<PickerState>(popup_id));
    let shown = egui::Popup::menu(&response)
        .id(popup_id)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show(|ui| {
            let mut state = stored.clone().filter(fresh).unwrap_or_else(|| PickerState {
                old: current,
                hsva: egui::ecolor::Hsva::from_srgb(current),
                rgb: current,
                seen: pass,
            });
            if state.rgb != current {
                state.show(current);
            }
            state.seen = pass;
            let edit = popup_content(ui, popup_id, &mut state, recent);
            ui.data_mut(|d| d.insert_temp(popup_id, state));
            edit
        });
    match shown {
        Some(inner) => out.merge(inner.inner),
        None => {
            if let Some(state) = stored {
                ui.data_mut(|d| d.remove_temp::<PickerState>(popup_id));
                // Closed just now (not: left behind by a tab that was switched away).
                if fresh(&state) {
                    out.used = used_on_close(state.old, current);
                    out.finished = true;
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::test_harness::{button, key, moved, Harness};

    fn rgb(hex: &str) -> [u8; 3] {
        parse_hex_input(hex).expect("colour")
    }

    #[test]
    fn recent_colours_are_ordered_capped_and_listed_once() {
        let mut recent = RecentColors::default();
        assert!(recent.is_empty());
        for value in ["#000001", "#000002", "#000003"] {
            recent.push(rgb(value));
        }
        assert_eq!(
            recent.colors(),
            [rgb("#000003"), rgb("#000002"), rgb("#000001")]
        );
        // Used again: up, not twice.
        recent.push(rgb("#000001"));
        assert_eq!(
            recent.colors(),
            [rgb("#000001"), rgb("#000003"), rgb("#000002")]
        );
        // The one on top again: nothing changes.
        let before = recent.clone();
        recent.push(rgb("#000001"));
        assert_eq!(recent, before);
        // The eleventh pushes the oldest out.
        for n in 10..20u8 {
            recent.push([n, 0, 0]);
        }
        assert_eq!(recent.colors().len(), MAX_RECENT_COLORS);
        assert_eq!(recent.colors()[0], [19, 0, 0]);
        assert_eq!(recent.colors()[9], [10, 0, 0]);
        assert!(!recent.colors().contains(&rgb("#000001")));
    }

    #[test]
    fn recent_colours_survive_the_settings_file() {
        let mut recent = RecentColors::default();
        assert_eq!(recent.to_setting(), "");
        assert_eq!(RecentColors::from_setting(""), recent);
        for value in ["#2b1a10", "#B08352", "#fff"] {
            recent.push(rgb(value));
        }
        let line = recent.to_setting();
        assert_eq!(line, "#ffffff,#b08352,#2b1a10");
        assert_eq!(RecentColors::from_setting(&line), recent);
        // Written by hand: blanks, capitals, no hash, broken entries, one colour twice.
        let read = RecentColors::from_setting(" #FFFFFF , b08352;nonsense,,#12,#ffffff #2B1A10");
        assert_eq!(read, recent);
        // More than ten: the first ten count.
        let many: Vec<String> = (0..25u8).map(|n| hex_color([n, n, n])).collect();
        let read = RecentColors::from_setting(&many.join(","));
        assert_eq!(read.colors().len(), MAX_RECENT_COLORS);
        assert_eq!(read.colors()[9], [9, 9, 9]);
        assert_eq!(RecentColors::from_setting(&read.to_setting()), read);
    }

    #[test]
    fn typed_text_counts_when_it_is_complete_and_the_short_form_on_leave() {
        assert_eq!(complete_hex("#a1b2c3"), Some([0xa1, 0xb2, 0xc3]));
        assert_eq!(complete_hex(" A1B2C3 "), Some([0xa1, 0xb2, 0xc3]));
        for partial in [
            "", "#", "#a", "#abc", "abc", "#a1b2c", "#a1b2c3d", "#a1b2cg",
        ] {
            assert_eq!(complete_hex(partial), None, "{partial:?}");
        }
        let current = rgb("#101010");
        assert_eq!(hex_on_leave("#abc", current), Some(rgb("#aabbcc")));
        assert_eq!(hex_on_leave("ABC", current), Some(rgb("#aabbcc")));
        assert_eq!(hex_on_leave(" #a1b2c3 ", current), Some(rgb("#a1b2c3")));
        // The current colour again, or nonsense: nothing to set.
        assert_eq!(hex_on_leave("#101010", current), None);
        assert_eq!(hex_on_leave("101010", current), None);
        for wrong in ["", "#12345", "red", "#gggggg", "12 34 56"] {
            assert_eq!(hex_on_leave(wrong, current), None, "{wrong:?}");
        }
        assert_eq!(used_on_close(current, current), None);
        assert_eq!(used_on_close(current, rgb("#fff")), Some(rgb("#fff")));
    }

    /// One frame of a hex field at the top left; returns its edit and its rectangle.
    fn field_frame(
        harness: &mut Harness,
        events: Vec<egui::Event>,
        current: [u8; 3],
    ) -> (ColorEdit, egui::Rect) {
        let mut out = (ColorEdit::default(), egui::Rect::NOTHING);
        harness.frame(events, |ui| {
            let before = ui.cursor().min;
            let edit = hex_field(ui, egui::Id::new("hex_test"), current);
            let rect = egui::Rect::from_min_size(before, egui::vec2(HEX_FIELD_WIDTH, 20.0));
            out = (edit, rect);
            // Something else to click on.
            ui.add_space(60.0);
            ui.label("elsewhere");
        });
        out
    }

    fn click(harness: &mut Harness, pos: egui::Pos2, current: [u8; 3]) -> ColorEdit {
        let mut all = ColorEdit::default();
        for events in [
            vec![moved(pos)],
            vec![button(pos, true)],
            vec![button(pos, false)],
            vec![],
        ] {
            all.merge(field_frame(harness, events, current).0);
        }
        all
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

    /// The field at work: a pasted value applies at once, a typed short form on Enter,
    /// nonsense not at all; the field shows the valid colour again afterwards.
    #[test]
    fn the_hex_field_takes_pasted_and_typed_values() {
        let mut harness = Harness::new(300.0, 200.0);
        let mut current = rgb("#2b1a10");
        let (_, rect) = field_frame(&mut harness, vec![], current);
        let inside = rect.center();
        let outside = egui::pos2(200.0, 150.0);
        let apply = |edit: ColorEdit, current: &mut [u8; 3]| {
            if let Some(color) = edit.set {
                *current = color;
            }
            edit
        };

        // Click into the field: it has the keyboard and everything is selected, so a paste
        // replaces the whole value.
        assert_eq!(click(&mut harness, inside, current), ColorEdit::default());
        let paste = egui::Event::Paste(" 8A6A3A ".to_owned());
        let edit = apply(
            field_frame(&mut harness, vec![paste], current).0,
            &mut current,
        );
        assert_eq!(edit.set, Some(rgb("#8a6a3a")));
        assert_eq!(
            (edit.used, edit.finished),
            (None, false),
            "still in the field"
        );
        // Enter leaves the field: the value counts as used.
        let edit = apply(
            field_frame(&mut harness, vec![key(egui::Key::Enter)], current).0,
            &mut current,
        );
        assert_eq!(edit.set, None);
        assert_eq!((edit.used, edit.finished), (Some(rgb("#8a6a3a")), true));
        assert_eq!(current, rgb("#8a6a3a"));

        // Typed short form: nothing while typing, the colour on Enter.
        click(&mut harness, inside, current);
        field_frame(&mut harness, vec![select_all()], current);
        let typed = egui::Event::Text("#fa0".to_owned());
        let edit = apply(
            field_frame(&mut harness, vec![typed], current).0,
            &mut current,
        );
        assert_eq!(edit, ColorEdit::default());
        let edit = apply(
            field_frame(&mut harness, vec![key(egui::Key::Enter)], current).0,
            &mut current,
        );
        assert_eq!(edit.set, Some(rgb("#ffaa00")));
        assert_eq!((edit.used, edit.finished), (Some(rgb("#ffaa00")), true));

        // Nonsense, then a click elsewhere: nothing changes and nothing counts as used.
        click(&mut harness, inside, current);
        field_frame(&mut harness, vec![select_all()], current);
        let typed = egui::Event::Text("not a colour".to_owned());
        let edit = apply(
            field_frame(&mut harness, vec![typed], current).0,
            &mut current,
        );
        assert_eq!(edit, ColorEdit::default());
        let edit = click(&mut harness, outside, current);
        assert_eq!((edit.set, edit.used, edit.finished), (None, None, true));
        assert_eq!(current, rgb("#ffaa00"));
        // The buffer is gone: the field shows the valid colour again.
        let id = egui::Id::new("hex_test");
        assert!(harness.ctx.data(|d| d.get_temp::<HexEdit>(id)).is_none());

        // Entering the colour the field already shows is no change.
        click(&mut harness, inside, current);
        let paste = egui::Event::Paste("#FFAA00".to_owned());
        let edit = field_frame(&mut harness, vec![paste], current).0;
        assert_eq!(edit, ColorEdit::default());
        let edit = field_frame(&mut harness, vec![key(egui::Key::Enter)], current).0;
        assert_eq!((edit.set, edit.used, edit.finished), (None, None, true));
    }

    /// One frame of a colour button; the edit it asks for is applied to `current`. Returns
    /// the edit and the rectangle of the button.
    fn run(
        harness: &mut Harness,
        events: Vec<egui::Event>,
        current: &mut [u8; 3],
        recent: &RecentColors,
    ) -> (ColorEdit, egui::Rect) {
        let mut out = (ColorEdit::default(), egui::Rect::NOTHING);
        let shown = *current;
        harness.frame(events, |ui| {
            let before = ui.cursor().min;
            let edit = color_button(ui, "test", shown, recent);
            out = (
                edit,
                egui::Rect::from_min_size(before, ui.spacing().interact_size),
            );
        });
        if let Some(color) = out.0.set {
            *current = color;
        }
        out
    }

    /// A click at `pos`, with a frame before and after.
    fn press(
        harness: &mut Harness,
        pos: egui::Pos2,
        current: &mut [u8; 3],
        recent: &RecentColors,
    ) -> ColorEdit {
        let mut all = ColorEdit::default();
        for events in [
            vec![moved(pos)],
            vec![button(pos, true)],
            vec![button(pos, false)],
            vec![],
        ] {
            all.merge(run(harness, events, current, recent).0);
        }
        all
    }

    /// The popup: it opens on a click, a recent colour is taken at once, "Old" brings the
    /// colour back that it was opened with, and closing it with another colour reports that
    /// colour as used.
    #[test]
    fn the_popup_keeps_the_old_colour_and_reports_the_used_one() {
        let mut harness = Harness::new(900.0, 900.0);
        let old = rgb("#2b1a10");
        let mut current = old;
        let mut recent = RecentColors::default();
        recent.push(rgb("#112233"));
        recent.push(rgb("#445566"));
        let mut popup_id = egui::Id::NULL;
        harness.frame(vec![], |ui| {
            popup_id = ui.make_persistent_id(("color_popup", "test"));
        });
        let (_, rect) = run(&mut harness, vec![], &mut current, &recent);
        assert!(!egui::Popup::is_id_open(&harness.ctx, popup_id));
        press(&mut harness, rect.center(), &mut current, &recent);
        assert!(egui::Popup::is_id_open(&harness.ctx, popup_id));
        let state = |harness: &Harness| {
            harness
                .ctx
                .data(|d| d.get_temp::<PickerState>(popup_id))
                .expect("open popup")
        };
        let drawn = |harness: &Harness| {
            harness
                .ctx
                .data(|d| d.get_temp::<DrawnSwatches>(popup_id.with("drawn")))
                .expect("drawn popup")
        };
        assert_eq!(state(&harness).old, old);
        // Ten places on the left, the newest colour on top; the popup fits the window.
        let swatches = drawn(&harness);
        assert_eq!(swatches.recent.len(), MAX_RECENT_COLORS);
        assert!(swatches.recent[0].top() < swatches.recent[1].top());
        assert!(swatches.recent[0].right() < swatches.old.left());
        let screen = harness.ctx.content_rect();
        assert!(screen.contains_rect(swatches.old) && screen.contains_rect(swatches.recent[9]));

        let edit = press(
            &mut harness,
            swatches.recent[0].center(),
            &mut current,
            &recent,
        );
        assert_eq!(edit.set, Some(rgb("#445566")));
        assert_eq!(edit.used, None, "the popup is still open");
        assert_eq!(current, rgb("#445566"));
        assert!(egui::Popup::is_id_open(&harness.ctx, popup_id));
        assert_eq!(state(&harness).rgb, rgb("#445566"));
        assert_eq!(state(&harness).old, old, "Old stays what it was");
        // The window draws only when something happens: a long pause between two frames
        // does not make it another popup.
        harness.frame_after(90.0, vec![], |ui| {
            color_button(ui, "test", current, &recent);
        });
        assert_eq!(state(&harness).old, old, "Old survives a pause");
        assert!(egui::Popup::is_id_open(&harness.ctx, popup_id));
        // An empty place does nothing.
        let edit = press(
            &mut harness,
            swatches.recent[5].center(),
            &mut current,
            &recent,
        );
        assert_eq!(edit, ColorEdit::default());

        // A click on Old: the old colour is back, the popup stays open.
        let edit = press(&mut harness, swatches.old.center(), &mut current, &recent);
        assert_eq!(edit.set, Some(old));
        assert_eq!(current, old);
        assert!(egui::Popup::is_id_open(&harness.ctx, popup_id));
        assert_eq!(state(&harness).rgb, old);
        // Once more on Old: nothing to do.
        let edit = press(&mut harness, swatches.old.center(), &mut current, &recent);
        assert_eq!(edit.set, None);

        // The second recent colour, then a click outside: the popup closes and the colour
        // it was closed with counts as used.
        press(
            &mut harness,
            swatches.recent[1].center(),
            &mut current,
            &recent,
        );
        assert_eq!(current, rgb("#112233"));
        let outside = egui::pos2(880.0, 880.0);
        let edit = press(&mut harness, outside, &mut current, &recent);
        assert!(!egui::Popup::is_id_open(&harness.ctx, popup_id));
        assert_eq!((edit.used, edit.finished), (Some(rgb("#112233")), true));
        assert!(harness
            .ctx
            .data(|d| d.get_temp::<PickerState>(popup_id))
            .is_none());

        // Opened and closed without a change: nothing was used.
        press(&mut harness, rect.center(), &mut current, &recent);
        assert!(egui::Popup::is_id_open(&harness.ctx, popup_id));
        assert_eq!(state(&harness).old, rgb("#112233"));
        let edit = press(&mut harness, outside, &mut current, &recent);
        assert_eq!((edit.set, edit.used, edit.finished), (None, None, true));

        // Changed and brought back with Old before closing: nothing was used either.
        press(&mut harness, rect.center(), &mut current, &recent);
        let swatches = drawn(&harness);
        press(
            &mut harness,
            swatches.recent[0].center(),
            &mut current,
            &recent,
        );
        assert_ne!(current, rgb("#112233"));
        press(&mut harness, swatches.old.center(), &mut current, &recent);
        let edit = press(&mut harness, outside, &mut current, &recent);
        assert_eq!((edit.used, edit.finished), (None, true));

        // The colour changes from outside while the popup is open (undo): the picker
        // follows, Old stays.
        press(&mut harness, rect.center(), &mut current, &recent);
        current = rgb("#ff0000");
        run(&mut harness, vec![], &mut current, &recent);
        assert_eq!(state(&harness).rgb, rgb("#ff0000"));
        assert_eq!(state(&harness).old, rgb("#112233"));

        // The tab with the button is switched away while the popup is open: frames without
        // the button. Back on the tab, what is left of that popup does not count as a
        // colour used, whatever the colour is by now.
        for _ in 0..3 {
            harness.frame(vec![], |ui| {
                ui.label("another tab");
            });
        }
        current = rgb("#00ff00");
        let mut edits = ColorEdit::default();
        for _ in 0..3 {
            edits.merge(run(&mut harness, vec![], &mut current, &recent).0);
        }
        assert_eq!(edits.used, None);
        // If the popup is shown again, it is a new one: Old is the colour of now.
        if egui::Popup::is_id_open(&harness.ctx, popup_id) {
            assert_eq!(state(&harness).old, rgb("#00ff00"));
        }
    }
}
