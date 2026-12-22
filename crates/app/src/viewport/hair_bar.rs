//! The hair controls in the top left corner of the 3D viewport (spec `3D-6`): Scatter,
//! Specular, Roughness, Tangent and Backlit as sliders, and the switch Unlit.
//!
//! They look like the tool bar of the UV work area: a row of overlay buttons, and under the
//! first one a panel with the sliders that folds away so that it does not cover the model.
//! Under the sliders sits the anti-aliasing of the viewport (spec `3D-9`): it is not a value of
//! the hair shader, but it is the hair that needs it, and this is where one looks for it.
//! The values are program settings (`settings.ini`), not part of the project (spec 15.15 is
//! open); this module only edits a [`HairParams`], the application stores and applies it.

use std::ops::RangeInclusive;

use egui::{Align, Color32, CornerRadius, Layout, Sense};
use fhs_render::hair::HairParams;
use fhs_render::render::refine::AntiAliasing;

use crate::i18n::tr;
use crate::theme;
use crate::ui::slider::{value_slider, SliderEvent, SliderRange, LABEL_WIDTH};
use crate::ui::widgets::{note, overlay_button, segmented, Segment};

/// Distance from the corner of the viewport, the same as the tool bar of the UV work area.
const MARGIN: f32 = 8.0;
const PANEL_WIDTH: f32 = 316.0;
/// Narrower than this the slider tracks are too short to use; only the buttons stay.
const MIN_PANEL_WIDTH: f32 = 236.0;
/// Two decimals are as fine as the picture reacts.
const STEP: f64 = 0.01;
/// The fill of the overlay buttons, so that bar and panel read as one.
const PANEL_FILL: Color32 = Color32::from_rgba_premultiplied(0x14, 0x14, 0x16, 0xee);

/// One slider of the bar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HairControl {
    Scatter,
    Specular,
    Roughness,
    Tangent,
    Backlit,
}

impl HairControl {
    pub const ALL: [HairControl; 5] = [
        HairControl::Scatter,
        HairControl::Specular,
        HairControl::Roughness,
        HairControl::Tangent,
        HairControl::Backlit,
    ];

    pub fn range(self) -> RangeInclusive<f32> {
        match self {
            HairControl::Scatter => HairParams::SCATTER_RANGE,
            HairControl::Specular => HairParams::SPECULAR_RANGE,
            HairControl::Roughness => HairParams::ROUGHNESS_RANGE,
            HairControl::Tangent => HairParams::TANGENT_RANGE,
            HairControl::Backlit => HairParams::BACKLIT_RANGE,
        }
    }

    pub fn get(self, params: &HairParams) -> f32 {
        match self {
            HairControl::Scatter => params.scatter,
            HairControl::Specular => params.specular,
            HairControl::Roughness => params.roughness,
            HairControl::Tangent => params.tangent,
            HairControl::Backlit => params.backlit,
        }
    }

    /// Sets the value, pulled into the range of the control. Not a number changes nothing.
    pub fn set(self, params: &mut HairParams, value: f32) {
        if !value.is_finite() {
            return;
        }
        let range = self.range();
        let value = value.clamp(*range.start(), *range.end());
        match self {
            HairControl::Scatter => params.scatter = value,
            HairControl::Specular => params.specular = value,
            HairControl::Roughness => params.roughness = value,
            HairControl::Tangent => params.tangent = value,
            HairControl::Backlit => params.backlit = value,
        }
    }

    pub fn reset(self, params: &mut HairParams) {
        self.set(params, self.get(&HairParams::default()));
    }

    /// Name of the control in the project file (`scene.hair`) and in `--hair=`.
    pub fn key(self) -> &'static str {
        match self {
            HairControl::Scatter => "scatter",
            HairControl::Specular => "specular",
            HairControl::Roughness => "roughness",
            HairControl::Tangent => "tangent",
            HairControl::Backlit => "backlit",
        }
    }
}

/// What the bar needs for one frame.
pub struct HairBarFrame<'a> {
    pub params: &'a mut HairParams,
    pub collapsed: &'a mut bool,
    /// At least one mesh is in the group PBR-Hair; otherwise the panel says so.
    pub has_hair: bool,
    /// Anti-aliasing of the standing picture, a setting of the program (`settings.ini`).
    pub anti_aliasing: &'a mut AntiAliasing,
}

#[derive(Default)]
pub struct HairBar {
    /// Where the bar was drawn in the last frame. The viewport underneath must not react to
    /// clicks, drags and the wheel there, also not between the controls.
    rect: Option<egui::Rect>,
}

impl HairBar {
    /// The bar is not drawn in this frame: nothing of it blocks the viewport any more.
    pub fn hide(&mut self) {
        self.rect = None;
    }

    /// Where the bar was drawn last, if it is shown.
    pub fn rect(&self) -> Option<egui::Rect> {
        self.rect
    }

    /// Draws the bar into the top left corner of `viewport`. Returns whether a value
    /// changed in this frame.
    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        viewport: egui::Rect,
        frame: HairBarFrame<'_>,
    ) -> bool {
        let texts = tr();
        let HairBarFrame {
            params,
            collapsed,
            has_hair,
            anti_aliasing,
        } = frame;
        let before = (*params, *collapsed, *anti_aliasing);
        let width = PANEL_WIDTH.min(viewport.width() - 2.0 * MARGIN);
        if width < 60.0 || viewport.height() < 27.0 + 2.0 * MARGIN {
            self.rect = None;
            return false;
        }
        if let Some(last) = self.rect {
            // Before the controls, so that they lie on top of it.
            ui.interact(
                last.intersect(viewport),
                ui.id().with("hair_bar_backdrop"),
                Sense::click_and_drag(),
            );
        }
        let max_rect = egui::Rect::from_min_max(
            viewport.min + egui::vec2(MARGIN, MARGIN),
            egui::pos2(viewport.left() + MARGIN + width, viewport.bottom() - MARGIN),
        );
        let inner = ui.scope_builder(
            egui::UiBuilder::new()
                .max_rect(max_rect)
                .layout(Layout::top_down(Align::Min)),
            |ui| {
                ui.set_clip_rect(viewport.intersect(ui.clip_rect()));
                ui.spacing_mut().item_spacing = egui::vec2(4.0, 4.0);
                ui.horizontal(|ui| {
                    if overlay_button(
                        ui,
                        !*collapsed,
                        texts.hair_bar_title,
                        None,
                        Some(theme::STRAND),
                    )
                    .on_hover_text(texts.hair_bar_tip)
                    .clicked()
                    {
                        *collapsed = !*collapsed;
                    }
                    // Outside the panel: the silhouette check is one click, also when the
                    // sliders are folded away.
                    if overlay_button(ui, params.unlit, texts.hair_unlit, None, None)
                        .on_hover_text(texts.hair_unlit_tip)
                        .clicked()
                    {
                        params.unlit = !params.unlit;
                    }
                });
                if !*collapsed && width >= MIN_PANEL_WIDTH {
                    panel(ui, width, params, has_hair, anti_aliasing);
                }
            },
        );
        self.rect = Some(inner.response.rect);
        let changed = (*params, *collapsed, *anti_aliasing) != before;
        if changed {
            // A click or a typed number: the picture follows without waiting for the mouse.
            ui.ctx().request_repaint();
        }
        changed
    }
}

/// The row under the sliders: Off, Standard, High, in the columns of the sliders.
fn anti_aliasing_row(ui: &mut egui::Ui, level: &mut AntiAliasing) {
    let texts = tr();
    ui.horizontal(|ui| {
        let (rect, response) =
            ui.allocate_exact_size(egui::vec2(LABEL_WIDTH, 22.0), Sense::hover());
        ui.painter().text(
            rect.left_center(),
            egui::Align2::LEFT_CENTER,
            texts.hair_aa,
            egui::FontId::proportional(12.5),
            Color32::from_rgb(0xbd, 0xbd, 0xc1),
        );
        response.on_hover_text(texts.hair_aa_tip);
        let segments = AntiAliasing::ALL.map(|value| {
            let (label, tip) = texts.anti_aliasing(value);
            Segment::new(value, label).tooltip(tip)
        });
        segmented(ui, level, &segments, true);
    });
}

/// The folding part: the five sliders, the anti-aliasing and the reset button.
fn panel(
    ui: &mut egui::Ui,
    width: f32,
    params: &mut HairParams,
    has_hair: bool,
    anti_aliasing: &mut AntiAliasing,
) {
    let texts = tr();
    egui::Frame::NONE
        .fill(PANEL_FILL)
        .corner_radius(CornerRadius::same(4))
        .inner_margin(egui::Margin::symmetric(8, 6))
        .show(ui, |ui| {
            ui.set_width(width - 16.0);
            ui.spacing_mut().item_spacing = egui::vec2(6.0, 3.0);
            for control in HairControl::ALL {
                let (label, tip) = texts.hair_control(control);
                let range = control.range();
                let output = value_slider(
                    ui,
                    ("hair_bar", control.key()),
                    label,
                    Some(tip),
                    f64::from(control.get(params)),
                    SliderRange {
                        min: f64::from(*range.start()),
                        max: f64::from(*range.end()),
                        step: STEP,
                    },
                );
                if output.reset {
                    control.reset(params);
                } else if let Some(
                    SliderEvent::Dragged(value)
                    | SliderEvent::Clicked(value)
                    | SliderEvent::Typed(value),
                ) = output.event
                {
                    control.set(params, value as f32);
                }
            }
            anti_aliasing_row(ui, anti_aliasing);
            ui.add_space(2.0);
            ui.horizontal(|ui| {
                let defaults = HairParams {
                    unlit: params.unlit,
                    ..HairParams::default()
                };
                let reset = ui
                    .add_enabled(*params != defaults, egui::Button::new(texts.hair_reset))
                    .on_hover_text(texts.hair_reset_tip);
                if reset.clicked() {
                    *params = defaults;
                }
                if !has_hair {
                    note(ui, texts.hair_no_mesh);
                }
            });
        });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::test_harness::{button, moved, Harness};

    #[test]
    fn every_control_reads_and_writes_its_own_value_inside_its_range() {
        let mut params = HairParams::default();
        for (index, control) in HairControl::ALL.into_iter().enumerate() {
            let range = control.range();
            assert!(range.contains(&control.get(&params)));
            control.set(&mut params, 99.0);
            assert_eq!(control.get(&params), *range.end(), "{control:?}");
            control.set(&mut params, -99.0);
            assert_eq!(control.get(&params), *range.start(), "{control:?}");
            control.set(&mut params, f32::NAN);
            assert_eq!(
                control.get(&params),
                *range.start(),
                "not a number is ignored"
            );
            // The others are untouched.
            for other in &HairControl::ALL[index + 1..] {
                assert_eq!(other.get(&params), other.get(&HairParams::default()));
            }
            control.reset(&mut params);
            assert_eq!(control.get(&params), control.get(&HairParams::default()));
        }
        assert_eq!(params, HairParams::default());
        assert_eq!(params, params.clamped());
    }

    const VIEWPORT: egui::Rect =
        egui::Rect::from_min_max(egui::pos2(100.0, 50.0), egui::pos2(900.0, 650.0));

    struct Bench {
        harness: Harness,
        bar: HairBar,
        params: HairParams,
        collapsed: bool,
        anti_aliasing: AntiAliasing,
    }

    impl Bench {
        fn new() -> Self {
            Self {
                harness: Harness::new(1000.0, 700.0),
                bar: HairBar::default(),
                params: HairParams::default(),
                collapsed: false,
                anti_aliasing: AntiAliasing::default(),
            }
        }

        /// One frame; returns whether the bar reported a change.
        fn frame(&mut self, events: Vec<egui::Event>) -> bool {
            let mut changed = false;
            let (bar, params, collapsed) = (&mut self.bar, &mut self.params, &mut self.collapsed);
            let anti_aliasing = &mut self.anti_aliasing;
            self.harness.frame(events, |ui| {
                changed = bar.show(
                    ui,
                    VIEWPORT,
                    HairBarFrame {
                        params,
                        collapsed,
                        has_hair: true,
                        anti_aliasing,
                    },
                );
            });
            changed
        }

        fn click(&mut self, pos: egui::Pos2) -> bool {
            self.frame(vec![moved(pos)]);
            let down = self.frame(vec![button(pos, true)]);
            let up = self.frame(vec![button(pos, false)]);
            self.frame(vec![]);
            down || up
        }
    }

    #[test]
    fn unlit_and_the_fold_are_one_click_each_and_the_panel_takes_room_only_when_open() {
        let mut bench = Bench::new();
        bench.frame(vec![]);
        let open = bench.bar.rect.expect("drawn");
        assert_eq!(open.min, VIEWPORT.min + egui::vec2(MARGIN, MARGIN));
        assert!(open.height() > 150.0, "five sliders: {open:?}");
        assert!(VIEWPORT.contains_rect(open));

        // The first button folds the panel away.
        let title = open.min + egui::vec2(20.0, 13.0);
        assert!(bench.click(title));
        assert!(bench.collapsed);
        let folded = bench.bar.rect.expect("drawn");
        assert!(folded.height() < 30.0, "only the buttons: {folded:?}");
        assert_eq!(bench.params, HairParams::default());

        // The second one is Unlit; it sits right of the title, whatever the language.
        let unlit = egui::pos2(folded.right() - 12.0, folded.center().y);
        assert!(bench.click(unlit));
        assert!(bench.params.unlit);
        assert!(bench.click(unlit));
        assert!(!bench.params.unlit);
        assert!(bench.click(title));
        assert!(!bench.collapsed);
    }

    #[test]
    fn a_click_on_a_track_sets_the_value_and_a_double_click_on_the_label_resets_it() {
        let mut bench = Bench::new();
        bench.frame(vec![]);
        let open = bench.bar.rect.expect("drawn");
        // First row of the panel: label column, then the track.
        let row_y = open.top() + 27.0 + 4.0 + 6.0 + 11.0;
        let track_end = egui::pos2(open.right() - 8.0 - 66.0 - 6.0 - 3.0, row_y);
        assert!(
            bench.click(track_end),
            "a click on the track changes the value"
        );
        assert!(
            bench.params.scatter > 0.9,
            "near the end of the track: {}",
            bench.params.scatter
        );
        assert_eq!(bench.params.specular, HairParams::default().specular);

        // Two clicks in quick succession on the label bring the default back.
        let label = egui::pos2(open.left() + 8.0 + 30.0, row_y);
        bench.frame(vec![moved(label)]);
        for _ in 0..2 {
            bench.frame(vec![button(label, true)]);
            bench.frame(vec![button(label, false)]);
        }
        bench.frame(vec![]);
        assert_eq!(bench.params.scatter, HairParams::default().scatter);
    }

    #[test]
    fn the_anti_aliasing_row_sets_each_level_with_one_click_and_nothing_else() {
        let mut bench = Bench::new();
        bench.frame(vec![]);
        let open = bench.bar.rect.expect("drawn");
        assert_eq!(bench.anti_aliasing, AntiAliasing::Standard);
        // The row under the five sliders: the label column, then three equal columns.
        let row_y = open.top() + 27.0 + 4.0 + 6.0 + 5.0 * 25.0 + 13.0;
        let left = open.left() + 8.0 + LABEL_WIDTH + 6.0;
        let right = open.right() - 8.0;
        let column = |index: f32| egui::pos2(left + (right - left) * (index + 0.5) / 3.0, row_y);
        for (index, level) in [
            (2.0, AntiAliasing::High),
            (0.0, AntiAliasing::Off),
            (1.0, AntiAliasing::Standard),
        ] {
            assert!(bench.click(column(index)), "{level:?} reports a change");
            assert_eq!(bench.anti_aliasing, level);
            assert!(
                !bench.click(column(index)),
                "a second click changes nothing"
            );
        }
        assert_eq!(bench.params, HairParams::default(), "no slider moved");
        assert!(!bench.collapsed);
    }

    #[test]
    fn a_narrow_viewport_keeps_the_buttons_and_drops_the_sliders() {
        let mut harness = Harness::new(1000.0, 700.0);
        let mut bar = HairBar::default();
        let mut params = HairParams::default();
        let mut collapsed = false;
        let mut anti_aliasing = AntiAliasing::default();
        let narrow = egui::Rect::from_min_size(VIEWPORT.min, egui::vec2(200.0, 400.0));
        harness.frame(vec![], |ui| {
            bar.show(
                ui,
                narrow,
                HairBarFrame {
                    params: &mut params,
                    collapsed: &mut collapsed,
                    has_hair: true,
                    anti_aliasing: &mut anti_aliasing,
                },
            );
        });
        let rect = bar.rect.expect("the buttons are drawn");
        assert!(
            rect.height() < 30.0 && narrow.contains_rect(rect),
            "{rect:?}"
        );
        // Too small for anything: nothing is drawn and nothing blocks the viewport.
        let tiny = egui::Rect::from_min_size(VIEWPORT.min, egui::vec2(50.0, 400.0));
        harness.frame(vec![], |ui| {
            bar.show(
                ui,
                tiny,
                HairBarFrame {
                    params: &mut params,
                    collapsed: &mut collapsed,
                    has_hair: true,
                    anti_aliasing: &mut anti_aliasing,
                },
            );
        });
        assert!(bar.rect.is_none());
    }
}
