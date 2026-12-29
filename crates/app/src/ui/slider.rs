//! The value slider of the property tabs (`IN-1` to `IN-3`).
//!
//! - Dragging is **relative**: slow movement gives fine steps (about 3 % of the range per
//!   track width), fast movement coarse ones (up to 200 %). A click without movement jumps
//!   to the clicked position.
//! - The number field has no arrow buttons and shows as many decimals as the step has
//!   (0.001 for all continuous values).
//! - A typed value above the slider maximum is accepted; the caller makes it the new end of
//!   the slider (`Session::note_typed_value`).
//!
//! The arithmetic of the drag is [`SliderDrag`], without egui, ported from the `sld` logic
//! of the mockup.

use egui::{Align, Align2, Color32, FontId, Sense, Stroke, StrokeKind};

use crate::theme;

/// Width of the label column of a property row (shared with `widgets::field`).
pub const LABEL_WIDTH: f32 = 104.0;
/// Width of the number field.
pub const NUMBER_WIDTH: f32 = 66.0;
const TRACK_HEIGHT: f32 = 18.0;
/// Pointer travel in points below which a press on the track is a click.
const CLICK_SLOP: f64 = 2.0;

const FILL: Color32 = Color32::from_rgba_premultiplied(0x08, 0x49, 0x66, 0xb0);
const LABEL: Color32 = Color32::from_rgb(0xbd, 0xbd, 0xc1);

/// Range and step of a slider. `max` is the effective end (it may lie above the default).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SliderRange {
    pub min: f64,
    pub max: f64,
    pub step: f64,
}

/// Rounds to a multiple of the step, without the binary noise of the division.
pub fn round_to_step(value: f64, step: f64) -> f64 {
    if step <= 0.0 {
        return value;
    }
    (((value / step).round() * step) * 1e6).round() / 1e6
}

/// Decimals the number field shows for a step: 1 → 0, 0.5 → 1, 0.001 → 3.
pub fn decimals_of(step: f64) -> usize {
    let mut decimals = 0;
    let mut scaled = step.abs();
    while decimals < 6 && (scaled - scaled.round()).abs() > 1e-9 {
        scaled *= 10.0;
        decimals += 1;
    }
    decimals
}

/// Text of a value in a number field. Continuous values show three decimals (`IN-2`), or
/// more if their step is finer; values with a whole-number step show none, unless a typed
/// or dragged value lies between two steps.
pub fn format_value(value: f64, step: f64) -> String {
    let whole_step = step.fract() == 0.0;
    let decimals = if whole_step && (value - value.round()).abs() < 5e-4 {
        0
    } else {
        decimals_of(step).max(3)
    };
    format!("{value:.decimals$}")
}

/// State of a running slider drag.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SliderDrag {
    /// Pointer position at the press and at the last movement, in points.
    x0: f64,
    x: f64,
    /// Time of the last movement in milliseconds.
    time: f64,
    /// The unrounded value the drag has reached.
    value: f64,
    /// Smoothed pointer speed in points per millisecond.
    speed: f64,
    pub moved: bool,
}

impl SliderDrag {
    pub fn start(x: f64, time_ms: f64, value: f64, range: &SliderRange) -> Self {
        Self {
            x0: x,
            x,
            time: time_ms,
            value: value.clamp(range.min, range.max),
            speed: 0.0,
            moved: false,
        }
    }

    /// Pointer moved to `x`. Returns the new value once the slider is being dragged.
    pub fn advance(
        &mut self,
        x: f64,
        time_ms: f64,
        track_width: f64,
        range: &SliderRange,
    ) -> Option<f64> {
        if !self.moved {
            if (x - self.x0).abs() < CLICK_SLOP {
                return None;
            }
            // The first movement only starts the drag, so that the slop does not jump.
            self.moved = true;
            self.x = x;
            self.time = time_ms;
            return None;
        }
        let dx = x - self.x;
        if dx == 0.0 {
            return None;
        }
        let dt = (time_ms - self.time).max(1.0);
        self.x = x;
        self.time = time_ms;
        self.speed = self.speed * 0.55 + dx.abs() / dt * 0.45;
        // Slow = 3 % of the range per track width, fast = up to 200 %.
        let gain = (self.speed / 0.8).powf(1.5).clamp(0.03, 2.0);
        let span = range.max - range.min;
        self.value =
            (self.value + dx / track_width.max(1.0) * span * gain).clamp(range.min, range.max);
        Some(round_to_step(self.value, range.step))
    }
}

/// Value for a click at `fraction` of the track.
pub fn click_value(fraction: f64, range: &SliderRange) -> f64 {
    let value = range.min + fraction.clamp(0.0, 1.0) * (range.max - range.min);
    round_to_step(value, range.step)
}

/// What the user did with a slider row in this frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SliderEvent {
    /// The slider is being dragged to this value.
    Dragged(f64),
    /// A click on the track jumped to this value.
    Clicked(f64),
    /// A number was typed into the field.
    Typed(f64),
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SliderOutput {
    pub event: Option<SliderEvent>,
    /// The interaction ended (button released, field left): the next change is a new undo
    /// step.
    pub finished: bool,
    /// The label was double-clicked: callers that know a default set it.
    pub reset: bool,
}

/// Text of a number field while it has the keyboard.
#[derive(Clone, Default)]
struct NumberEdit(String);

/// A number field without arrow buttons. `min` is the smallest value it accepts. Returns
/// the typed value and whether the field was left.
pub fn number_field(
    ui: &mut egui::Ui,
    id: egui::Id,
    value: f64,
    min: Option<f64>,
    step: f64,
    width: f32,
    align: Align,
) -> (Option<f64>, bool) {
    let mut text = ui
        .data(|d| d.get_temp::<NumberEdit>(id))
        .map_or_else(|| format_value(value, step), |edit| edit.0);
    let response = ui.add(
        egui::TextEdit::singleline(&mut text)
            .id(id)
            .desired_width(width - 10.0)
            .margin(egui::Margin::symmetric(5, 2))
            .horizontal_align(align)
            .font(FontId::proportional(12.5)),
    );
    let mut typed = None;
    if response.has_focus() || response.lost_focus() {
        if response.changed() {
            // A comma is a decimal separator on a German keyboard.
            if let Ok(parsed) = text.trim().replace(',', ".").parse::<f64>() {
                if parsed.is_finite() {
                    typed = Some(min.map_or(parsed, |m| parsed.max(m)));
                }
            }
        }
        if response.lost_focus() {
            ui.data_mut(|d| d.remove_temp::<NumberEdit>(id));
        } else {
            ui.data_mut(|d| d.insert_temp(id, NumberEdit(text)));
        }
    }
    (typed, response.lost_focus())
}

/// One property row: label, slider track and number field.
pub fn value_slider(
    ui: &mut egui::Ui,
    id_salt: impl std::hash::Hash + std::fmt::Debug,
    label: &str,
    hint: Option<&str>,
    value: f64,
    range: SliderRange,
) -> SliderOutput {
    let mut output = SliderOutput::default();
    let id = ui.make_persistent_id(id_salt);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        let (label_rect, label_response) =
            ui.allocate_exact_size(egui::vec2(LABEL_WIDTH, 22.0), Sense::click());
        // egui counts a third quick click anywhere as a triple click, not as a double one.
        output.reset = label_response.double_clicked() || label_response.triple_clicked();
        let galley = {
            let mut job = egui::text::LayoutJob::simple_singleline(
                label.to_owned(),
                FontId::proportional(12.5),
                LABEL,
            );
            job.wrap = egui::text::TextWrapping::truncate_at_width(LABEL_WIDTH);
            ui.painter().layout_job(job)
        };
        ui.painter().galley(
            egui::pos2(
                label_rect.left(),
                label_rect.center().y - galley.size().y * 0.5,
            ),
            galley,
            LABEL,
        );
        if let Some(hint) = hint {
            label_response.on_hover_text(hint);
        }

        let track_width = (ui.available_width() - NUMBER_WIDTH - 6.0).max(24.0);
        let (track, response) =
            ui.allocate_exact_size(egui::vec2(track_width, TRACK_HEIGHT), Sense::drag());
        let now_ms = ui.input(|i| i.time) * 1000.0;
        let pointer_x = response.interact_pointer_pos().map(|p| f64::from(p.x));
        let drag_id = id.with("drag");
        if response.drag_started() {
            if let Some(x) = pointer_x {
                let drag = SliderDrag::start(x, now_ms, value, &range);
                ui.data_mut(|d| d.insert_temp(drag_id, drag));
            }
        }
        let mut drag = ui.data(|d| d.get_temp::<SliderDrag>(drag_id));
        if let (Some(state), Some(x), true) = (&mut drag, pointer_x, response.dragged()) {
            if let Some(v) = state.advance(x, now_ms, f64::from(track.width()), &range) {
                output.event = Some(SliderEvent::Dragged(v));
            }
            ui.data_mut(|d| d.insert_temp(drag_id, *state));
        }
        if response.drag_stopped() {
            if let Some(state) = drag {
                if !state.moved {
                    // A click without movement jumps to the clicked position.
                    let x = pointer_x.unwrap_or(state.x0) as f32;
                    let fraction = (x - track.left()) / track.width().max(1.0);
                    output.event = Some(SliderEvent::Clicked(click_value(
                        f64::from(fraction),
                        &range,
                    )));
                }
            }
            ui.data_mut(|d| d.remove_temp::<SliderDrag>(drag_id));
            output.finished = true;
        }
        if response.hovered() || response.dragged() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
        }

        if ui.is_rect_visible(track) {
            let painter = ui.painter();
            let shown = match output.event {
                Some(SliderEvent::Dragged(v) | SliderEvent::Clicked(v)) => v,
                _ => value,
            };
            let span = (range.max - range.min).max(1e-12);
            let fraction = ((shown - range.min) / span).clamp(0.0, 1.0) as f32;
            painter.rect_filled(track, 3.0, theme::INPUT);
            let fill = egui::Rect::from_min_max(
                track.min,
                egui::pos2(track.left() + track.width() * fraction, track.bottom()),
            );
            painter.rect_filled(fill, 3.0, FILL);
            painter.vline(
                fill.right().clamp(track.left() + 1.0, track.right() - 1.0),
                track.y_range(),
                Stroke::new(2.0, theme::ACCENT_BRIGHT),
            );
            let border = if response.hovered() || response.dragged() {
                theme::ACCENT_BRIGHT
            } else {
                theme::LINE
            };
            painter.rect_stroke(track, 3.0, Stroke::new(1.0, border), StrokeKind::Inside);
        }

        // A two-sided slider (lower end below zero) takes any typed value, like every slider
        // does above its upper end (`IN-3`).
        let typed_min = (range.min >= 0.0).then_some(range.min);
        let (typed, left) = number_field(
            ui,
            id.with("number"),
            value,
            typed_min,
            range.step,
            NUMBER_WIDTH,
            Align::RIGHT,
        );
        if let Some(v) = typed {
            output.event = Some(SliderEvent::Typed(v));
        }
        output.finished |= left;
    });
    output
}

/// A row with a label and nothing else on the left, for controls that are not sliders.
pub fn row_label(ui: &mut egui::Ui, label: &str) {
    row_label_hint(ui, label, None);
}

/// [`row_label`] with a tooltip on the label.
pub fn row_label_hint(ui: &mut egui::Ui, label: &str, hint: Option<&str>) {
    let (rect, response) = ui.allocate_exact_size(egui::vec2(LABEL_WIDTH, 22.0), Sense::hover());
    if let Some(hint) = hint {
        response.on_hover_text(hint);
    }
    ui.painter().text(
        rect.left_center(),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(12.5),
        LABEL,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    const RANGE: SliderRange = SliderRange {
        min: 0.0,
        max: 1.0,
        step: 0.001,
    };

    /// Drags `distance` points to the right in steps of `step_px` every `step_ms`.
    fn drag(distance: f64, step_px: f64, step_ms: f64, range: &SliderRange, start: f64) -> f64 {
        let mut state = SliderDrag::start(100.0, 0.0, start, range);
        let (mut x, mut t, mut value) = (100.0, 0.0, start);
        // The first movement beyond the slop only starts the drag.
        x += CLICK_SLOP;
        assert_eq!(state.advance(x, t, 200.0, range), None);
        let origin = x;
        while x - origin < distance - 1e-9 {
            x += step_px;
            t += step_ms;
            if let Some(v) = state.advance(x, t, 200.0, range) {
                value = v;
            }
        }
        value
    }

    #[test]
    fn slow_dragging_is_fine_and_fast_dragging_is_coarse() {
        // One track width (200 pt) slowly: about 3 % of the range.
        let slow = drag(200.0, 1.0, 50.0, &RANGE, 0.0);
        assert!((0.025..=0.04).contains(&slow), "slow: {slow}");
        // The same distance quickly: far more than the slider would move 1:1 … up to 200 %.
        let fast = drag(200.0, 40.0, 8.0, &RANGE, 0.0);
        assert!(fast >= 0.99, "fast: {fast}");
        // In between the gain grows with the speed.
        let medium = drag(200.0, 4.0, 8.0, &RANGE, 0.0);
        assert!(slow < medium && medium < fast, "{slow} {medium} {fast}");
    }

    #[test]
    fn a_press_without_movement_is_a_click() {
        let mut state = SliderDrag::start(50.0, 0.0, 0.3, &RANGE);
        assert_eq!(state.advance(51.0, 5.0, 200.0, &RANGE), None);
        assert!(!state.moved);
        assert_eq!(click_value(0.25, &RANGE), 0.25);
        assert_eq!(click_value(-1.0, &RANGE), 0.0);
        assert_eq!(click_value(2.0, &RANGE), 1.0);
    }

    #[test]
    fn dragging_continues_from_an_extended_maximum() {
        // A typed 7.5 made the slider end at 7.5 (`IN-3`): dragging starts there and does
        // not fall back to the default maximum of 1.
        let extended = SliderRange { max: 7.5, ..RANGE };
        let value = drag(40.0, 1.0, 50.0, &extended, 7.5);
        assert_eq!(value, 7.5, "clamped at the extended end");
        let mut state = SliderDrag::start(100.0, 0.0, 7.5, &extended);
        state.advance(97.0, 10.0, 200.0, &extended);
        let down = state
            .advance(90.0, 400.0, 200.0, &extended)
            .expect("dragging");
        assert!(down < 7.5 && down > 7.0, "{down}");
    }

    #[test]
    fn values_are_rounded_to_the_step_and_formatted_with_its_decimals() {
        assert_eq!(round_to_step(0.123_456, 0.001), 0.123);
        assert_eq!(round_to_step(12.4, 5.0), 10.0);
        assert_eq!(round_to_step(299.6, 1.0), 300.0);
        assert_eq!(decimals_of(1.0), 0);
        assert_eq!(decimals_of(0.5), 1);
        assert_eq!(decimals_of(0.01), 2);
        assert_eq!(decimals_of(0.001), 3);
        assert_eq!(format_value(0.5, 0.001), "0.500");
        assert_eq!(format_value(300.0, 1.0), "300");
        assert_eq!(format_value(-12.5, 0.1), "-12.500");
        assert_eq!(
            format_value(1.4, 0.01),
            "1.400",
            "three decimals for every continuous value"
        );
        assert_eq!(format_value(45.0, 5.0), "45");
        assert_eq!(format_value(47.25, 5.0), "47.250", "between two snap steps");
    }

    /// The widget itself, run without a window: drag, click and typing.
    #[test]
    fn the_widget_reports_drags_clicks_and_typed_values() {
        use crate::ui::test_harness::{button, key, moved, Harness};
        use egui::{pos2, Event, Key, Modifiers};

        struct State {
            value: f64,
            seen: Vec<SliderEvent>,
            finished: usize,
        }
        // Label 0–104, track 110–250, number field 256–322.
        fn frame(harness: &mut Harness, state: &mut State, dt: f64, events: Vec<Event>) {
            harness.frame_after(dt, events, |ui| {
                let row = egui::Rect::from_min_size(pos2(0.0, 0.0), egui::vec2(322.0, 24.0));
                ui.scope_builder(egui::UiBuilder::new().max_rect(row), |ui| {
                    let output = value_slider(ui, "test", "Width", None, state.value, RANGE);
                    if let Some(event) = output.event {
                        let (SliderEvent::Dragged(v)
                        | SliderEvent::Clicked(v)
                        | SliderEvent::Typed(v)) = event;
                        state.value = v;
                        state.seen.push(event);
                    }
                    state.finished += usize::from(output.finished);
                });
            });
        }
        let mut harness = Harness::new(322.0, 60.0);
        let mut state = State {
            value: 0.5,
            seen: Vec::new(),
            finished: 0,
        };
        let tick = 1.0 / 60.0;
        frame(&mut harness, &mut state, tick, vec![]);
        frame(
            &mut harness,
            &mut state,
            tick,
            vec![moved(pos2(150.0, 11.0))],
        );
        frame(
            &mut harness,
            &mut state,
            tick,
            vec![button(pos2(150.0, 11.0), true)],
        );
        for step in 1..=8 {
            let x = 150.0 + step as f32 * 8.0;
            frame(&mut harness, &mut state, tick, vec![moved(pos2(x, 11.0))]);
        }
        frame(
            &mut harness,
            &mut state,
            tick,
            vec![button(pos2(214.0, 11.0), false)],
        );
        let drags = state
            .seen
            .iter()
            .filter(|e| matches!(e, SliderEvent::Dragged(_)))
            .count();
        assert!(drags >= 5, "{:?}", state.seen);
        assert!(state.value > 0.5 && state.value <= 1.0, "{}", state.value);
        assert_eq!(state.finished, 1, "one drag, one end");

        // A press without movement jumps to that place: (215 − 110) / 140 = 0.75.
        state.seen.clear();
        frame(
            &mut harness,
            &mut state,
            1.0,
            vec![moved(pos2(215.0, 11.0))],
        );
        frame(
            &mut harness,
            &mut state,
            tick,
            vec![button(pos2(215.0, 11.0), true)],
        );
        frame(
            &mut harness,
            &mut state,
            tick,
            vec![button(pos2(215.0, 11.0), false)],
        );
        assert_eq!(state.seen, vec![SliderEvent::Clicked(0.75)]);
        assert_eq!(state.finished, 2);

        // Typing: any value, also above the end of the slider; Enter leaves the field.
        state.seen.clear();
        frame(
            &mut harness,
            &mut state,
            1.0,
            vec![moved(pos2(290.0, 11.0))],
        );
        frame(
            &mut harness,
            &mut state,
            tick,
            vec![button(pos2(290.0, 11.0), true)],
        );
        frame(
            &mut harness,
            &mut state,
            tick,
            vec![button(pos2(290.0, 11.0), false)],
        );
        let select_all = Event::Key {
            key: Key::A,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::COMMAND,
        };
        frame(&mut harness, &mut state, tick, vec![select_all]);
        frame(
            &mut harness,
            &mut state,
            tick,
            vec![Event::Text("2,5".to_owned())],
        );
        assert_eq!(
            state.seen,
            vec![SliderEvent::Typed(2.5)],
            "a comma is a decimal point"
        );
        frame(&mut harness, &mut state, tick, vec![key(Key::Enter)]);
        frame(&mut harness, &mut state, tick, vec![]);
        assert!(state.finished >= 3, "leaving the field ends the input");
        assert_eq!(format_value(state.value, RANGE.step), "2.500");
    }

    /// Types `text` into the number field of a slider with the given range and returns
    /// what the slider reports.
    fn typed_into(range: SliderRange, start: f64, text: &str) -> Vec<SliderEvent> {
        use crate::ui::test_harness::{button, moved, Harness};
        use egui::{pos2, Event, Key, Modifiers};

        let mut harness = Harness::new(322.0, 60.0);
        let mut seen = Vec::new();
        let mut value = start;
        let tick = 1.0 / 60.0;
        let mut frame = |harness: &mut Harness, events: Vec<Event>| {
            harness.frame_after(tick, events, |ui| {
                let row = egui::Rect::from_min_size(pos2(0.0, 0.0), egui::vec2(322.0, 24.0));
                ui.scope_builder(egui::UiBuilder::new().max_rect(row), |ui| {
                    let mut range = range;
                    if range.min < 0.0 {
                        range.min = range.min.min(value);
                    }
                    let output = value_slider(ui, "test", "Translate X", None, value, range);
                    if let Some(event) = output.event {
                        let (SliderEvent::Dragged(v)
                        | SliderEvent::Clicked(v)
                        | SliderEvent::Typed(v)) = event;
                        value = v;
                        seen.push(event);
                    }
                });
            });
        };
        let field = pos2(290.0, 11.0);
        frame(&mut harness, vec![]);
        frame(&mut harness, vec![moved(field)]);
        frame(&mut harness, vec![button(field, true)]);
        frame(&mut harness, vec![button(field, false)]);
        frame(
            &mut harness,
            vec![Event::Key {
                key: Key::A,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::COMMAND,
            }],
        );
        // Key by key, as a person types; the lower end of a two-sided slider follows the
        // value in between, as the property tabs do it.
        for ch in text.chars() {
            frame(&mut harness, vec![Event::Text(ch.to_string())]);
        }
        seen
    }

    #[test]
    fn a_two_sided_slider_takes_typed_values_below_its_lower_end() {
        // Translate X of Clump: -1 … 1. A typed -2.5 is taken, as 2.5 is (`IN-3`).
        let two_sided = SliderRange {
            min: -1.0,
            max: 1.0,
            step: 0.001,
        };
        assert_eq!(
            typed_into(two_sided, 0.0, "-2.5").last(),
            Some(&SliderEvent::Typed(-2.5))
        );
        assert_eq!(
            typed_into(two_sided, 0.0, "2.5").last(),
            Some(&SliderEvent::Typed(2.5))
        );
        // A slider that starts at zero keeps zero as its smallest value.
        assert_eq!(
            typed_into(RANGE, 0.5, "-2.5").last(),
            Some(&SliderEvent::Typed(0.0))
        );
    }
}
