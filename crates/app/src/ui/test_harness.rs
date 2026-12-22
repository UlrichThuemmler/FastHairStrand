//! Runs egui without a window, for tests of widgets and panels: frames are fed with
//! synthetic pointer and key events. This covers what a test without a window could not
//! check otherwise (dragging, double clicks, typing).

use egui::{Event, Modifiers, PointerButton, Pos2, RawInput};

pub struct Harness {
    pub ctx: egui::Context,
    time: f64,
    size: egui::Vec2,
}

impl Harness {
    pub fn new(width: f32, height: f32) -> Self {
        Self {
            ctx: egui::Context::default(),
            time: 0.0,
            size: egui::vec2(width, height),
        }
    }

    /// One frame with the given events; `dt` seconds after the previous one.
    pub fn frame_after(&mut self, dt: f64, events: Vec<Event>, ui: impl FnMut(&mut egui::Ui)) {
        self.time += dt;
        let input = RawInput {
            screen_rect: Some(egui::Rect::from_min_size(Pos2::ZERO, self.size)),
            time: Some(self.time),
            events,
            focused: true,
            ..RawInput::default()
        };
        self.ctx.run_ui(input, ui).drop_without_applying_deltas();
    }

    pub fn frame(&mut self, events: Vec<Event>, ui: impl FnMut(&mut egui::Ui)) {
        self.frame_after(1.0 / 60.0, events, ui);
    }
}

pub fn moved(pos: Pos2) -> Event {
    Event::PointerMoved(pos)
}

pub fn button(pos: Pos2, pressed: bool) -> Event {
    Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    }
}

pub fn key(key: egui::Key) -> Event {
    Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::NONE,
    }
}
