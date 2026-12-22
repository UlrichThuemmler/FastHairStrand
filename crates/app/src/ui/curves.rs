//! The curve widgets of the Strand tab, and the mask curve of the Clump modifier, which is
//! the thickness widget with other limits ([`CurveSpec`]).
//!
//! - **Root / tip random** (`OBJ-6`): shows how many splines exist along the strand, with
//!   two handles for "root zone ends" and "tip zone starts". Shift makes dragging ten
//!   times finer. Both zones may be zero.
//! - **Thickness** (`OBJ-7`): root point, tip point and any number of points in between.
//!   Drag a point (Shift: fine), double-click the curve to add one, double-click or
//!   right-click a point to remove it.
//!
//! Each widget only reports what the user did; the Strand tab turns that into commands
//! (one drag = one undo step). The arithmetic is free of egui and tested. Ported from
//! `drawCurve`, `curveMove`, `drawTCurve`, `tcMove` and the `tcurve` pointer handler of
//! the mockup.

use egui::{Align2, Color32, FontId, Pos2, Sense, Stroke, StrokeKind};
use fhs_core::generate::ThicknessProfile;
use fhs_core::ThickPoint;

use crate::theme;

const HEIGHT: f32 = 92.0;
const ROOT_COLOR: Color32 = Color32::from_rgb(0xff, 0x8a, 0x70);
const TIP_COLOR: Color32 = Color32::from_rgb(0x27, 0xae, 0xe6);
const CURVE: Color32 = Color32::from_rgb(0xe2, 0xc0, 0x8c);
const CURVE_FILL: Color32 = Color32::from_rgba_premultiplied(0x37, 0x29, 0x1a, 0x50);
const GRID: Color32 = Color32::from_rgb(0x2c, 0x2c, 0x30);
/// Steps the curves are drawn with.
const STEPS: usize = 120;
/// Distance in points within which a point of the thickness curve is hit.
const HIT_RADIUS: f32 = 10.0;

fn round3(v: f64) -> f64 {
    (v * 1000.0).round() / 1000.0
}

/// Share of the splines that exists at `t` (0 = root, 1 = tip) for the given zones in
/// percent and their curve shapes.
pub fn zone_density(t: f64, root_end: f64, tip_start: f64, root_bias: f64, tip_bias: f64) -> f64 {
    let (a, b) = (root_end / 100.0, tip_start / 100.0);
    let mut f = 1.0;
    if a > 0.0 && t < a {
        f *= (t / a).powf(1.0 / root_bias);
    }
    if b < 1.0 && t > b {
        f *= ((1.0 - t) / (1.0 - b)).powf(1.0 / tip_bias);
    }
    f
}

/// Which handle of the zone curve.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ZoneHandle {
    #[default]
    RootEnd,
    TipStart,
}

impl ZoneHandle {
    /// Property of the strand this handle sets.
    pub fn key(self) -> &'static str {
        match self {
            ZoneHandle::RootEnd => "rootEnd",
            ZoneHandle::TipStart => "tipStart",
        }
    }
}

/// A running drag of a zone handle.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ZoneDrag {
    pub handle: ZoneHandle,
    /// Pointer position of the last step; `None` before the first one.
    x: Option<f64>,
    /// Unclamped value in percent.
    value: f64,
}

impl ZoneDrag {
    /// Starts a drag at a position in percent of the curve width: the nearer handle follows.
    pub fn start(percent: f64, root_end: f64, tip_start: f64) -> Self {
        let handle = if (percent - root_end).abs() <= (percent - tip_start).abs() {
            ZoneHandle::RootEnd
        } else {
            ZoneHandle::TipStart
        };
        Self {
            handle,
            x: None,
            value: 0.0,
        }
    }

    /// Pointer at `x` (points) on a curve of `width` points starting at `left`. The first
    /// step puts the handle under the pointer, later ones move it relatively; `fine` is
    /// Shift. Returns the value in percent, kept on its side of the other handle.
    pub fn advance(
        &mut self,
        x: f64,
        left: f64,
        width: f64,
        fine: bool,
        root_end: f64,
        tip_start: f64,
    ) -> f64 {
        let width = width.max(1.0);
        self.value = match self.x {
            None => ((x - left) / width).clamp(0.0, 1.0) * 100.0,
            Some(last) => {
                let k = if fine { 0.1 } else { 1.0 };
                (self.value + (x - last) / width * 100.0 * k).clamp(0.0, 100.0)
            }
        };
        self.x = Some(x);
        let v = round3(self.value);
        round3(match self.handle {
            ZoneHandle::RootEnd => v.min(tip_start - 0.001),
            ZoneHandle::TipStart => v.max(root_end + 0.001),
        })
    }
}

/// Values the zone curve shows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ZoneCurve {
    pub root_end: f64,
    pub tip_start: f64,
    pub root_bias: f64,
    pub tip_bias: f64,
}

/// What happened on a curve widget in this frame.
#[derive(Clone, Debug, PartialEq)]
pub enum CurveEvent {
    /// A drag begins: open one undo step.
    Begin,
    /// Set a numeric property of the strand (or of the modifier the curve belongs to).
    Set(&'static str, f64),
    /// Replace the points in between of the curve.
    SetPoints(Vec<ThickPoint>),
    /// The drag ended.
    End,
}

fn frame(ui: &mut egui::Ui, sense: Sense) -> (egui::Rect, egui::Response) {
    let (rect, response) = ui.allocate_exact_size(egui::vec2(ui.available_width(), HEIGHT), sense);
    ui.painter().rect_filled(rect, 3.0, theme::INPUT);
    ui.painter()
        .rect_stroke(rect, 3.0, Stroke::new(1.0, theme::LINE), StrokeKind::Inside);
    (rect, response)
}

fn area(painter: &egui::Painter, points: &[Pos2], base_y: f32) {
    // A strip per step: the area under the curve is not convex.
    let mut mesh = egui::Mesh::default();
    for p in points {
        mesh.colored_vertex(*p, CURVE_FILL);
        mesh.colored_vertex(egui::pos2(p.x, base_y), CURVE_FILL);
    }
    for i in 0..points.len().saturating_sub(1) as u32 {
        let a = i * 2;
        mesh.add_triangle(a, a + 1, a + 3);
        mesh.add_triangle(a, a + 3, a + 2);
    }
    painter.add(egui::Shape::mesh(mesh));
}

/// The root / tip random curve.
pub fn zone_curve(
    ui: &mut egui::Ui,
    id_salt: impl std::hash::Hash + std::fmt::Debug,
    curve: ZoneCurve,
    hint: &str,
    labels: (String, String),
) -> Vec<CurveEvent> {
    let mut events = Vec::new();
    let id = ui.make_persistent_id(id_salt);
    let (rect, response) = frame(ui, Sense::drag());
    let response = response.on_hover_text(hint);
    let (pad_left, pad_top, pad_bottom) = (8.0, 8.0, 28.0);
    let plot = egui::Rect::from_min_max(
        rect.min + egui::vec2(pad_left, pad_top),
        rect.max - egui::vec2(pad_left, pad_bottom),
    );
    let (left, width) = (f64::from(plot.left()), f64::from(plot.width()));
    let pointer_x = response.interact_pointer_pos().map(|p| f64::from(p.x));
    let fine = ui.input(|i| i.modifiers.shift);

    if response.drag_started() {
        if let Some(x) = pointer_x {
            let percent = ((x - left) / width.max(1.0)).clamp(0.0, 1.0) * 100.0;
            let drag = ZoneDrag::start(percent, curve.root_end, curve.tip_start);
            ui.data_mut(|d| d.insert_temp(id, drag));
            events.push(CurveEvent::Begin);
        }
    }
    let mut drag = ui.data(|d| d.get_temp::<ZoneDrag>(id));
    let (mut root_end, mut tip_start) = (curve.root_end, curve.tip_start);
    if let (Some(state), Some(x), true) = (&mut drag, pointer_x, response.dragged()) {
        let moved = state.x != Some(x);
        if moved {
            let v = state.advance(x, left, width, fine, root_end, tip_start);
            match state.handle {
                ZoneHandle::RootEnd => root_end = v,
                ZoneHandle::TipStart => tip_start = v,
            }
            events.push(CurveEvent::Set(state.handle.key(), v));
            ui.data_mut(|d| d.insert_temp(id, *state));
        }
    }
    if response.drag_stopped() {
        ui.data_mut(|d| d.remove_temp::<ZoneDrag>(id));
        if drag.is_some() {
            events.push(CurveEvent::End);
        }
    }
    if response.hovered() || response.dragged() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
    }

    if ui.is_rect_visible(rect) {
        let painter = ui.painter_at(rect);
        let x_at = |t: f64| plot.left() + (t as f32) * plot.width();
        let y_at = |v: f64| plot.top() + (1.0 - v as f32) * plot.height();
        let (a, b) = (root_end / 100.0, tip_start / 100.0);
        painter.rect_filled(
            egui::Rect::from_min_max(
                egui::pos2(x_at(0.0), plot.top()),
                egui::pos2(x_at(a), plot.bottom()),
            ),
            0.0,
            ROOT_COLOR.gamma_multiply(0.18),
        );
        painter.rect_filled(
            egui::Rect::from_min_max(
                egui::pos2(x_at(b), plot.top()),
                egui::pos2(x_at(1.0), plot.bottom()),
            ),
            0.0,
            TIP_COLOR.gamma_multiply(0.18),
        );
        for t in [0.25, 0.5, 0.75] {
            painter.vline(x_at(t), plot.y_range(), Stroke::new(1.0, GRID));
        }
        let points: Vec<Pos2> = (0..=STEPS)
            .map(|i| {
                let t = i as f64 / STEPS as f64;
                let density = zone_density(t, root_end, tip_start, curve.root_bias, curve.tip_bias);
                egui::pos2(x_at(t), y_at(density))
            })
            .collect();
        area(&painter, &points, y_at(0.0));
        painter.add(egui::Shape::line(points, Stroke::new(1.6, CURVE)));
        for (t, color) in [(a, ROOT_COLOR), (b, TIP_COLOR)] {
            let x = x_at(t);
            painter.vline(
                x,
                (plot.top() - 3.0)..=(plot.bottom() + 2.0),
                Stroke::new(1.5, color),
            );
            painter.add(egui::Shape::convex_polygon(
                vec![
                    egui::pos2(x - 5.0, plot.bottom() + 9.0),
                    egui::pos2(x + 5.0, plot.bottom() + 9.0),
                    egui::pos2(x, plot.bottom() + 2.0),
                ],
                color,
                Stroke::NONE,
            ));
        }
        let font = FontId::proportional(10.5);
        painter.text(
            egui::pos2(rect.left() + pad_left, rect.bottom() - 1.0),
            Align2::LEFT_BOTTOM,
            labels.0,
            font.clone(),
            ROOT_COLOR,
        );
        painter.text(
            egui::pos2(rect.right() - pad_left, rect.bottom() - 1.0),
            Align2::RIGHT_BOTTOM,
            labels.1,
            font,
            Color32::from_rgb(0x58, 0xb9, 0xee),
        );
    }
    events
}

/// What a curve of a start value, points in between and an end value sets and allows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CurveSpec {
    /// Property of the value at the left end (position 0) and at the right end.
    pub start_key: &'static str,
    pub end_key: &'static str,
    /// Smallest value of the left end.
    pub start_min: f64,
    /// Largest value of any point.
    pub value_max: f64,
    /// Upper end of the value axis. `None`: a little above the largest value of the curve.
    pub axis_max: Option<f64>,
}

/// The thickness curve of a strand: root and tip in ‰, the root never zero.
pub const THICKNESS: CurveSpec = CurveSpec {
    start_key: "thickRoot",
    end_key: "thickTip",
    start_min: 0.01,
    value_max: f64::INFINITY,
    axis_max: None,
};

impl CurveSpec {
    /// A curve of values from 0 to 1 between two parameters of a modifier (the mask curve
    /// of Clump).
    pub const fn unit(start_key: &'static str, end_key: &'static str) -> Self {
        Self {
            start_key,
            end_key,
            start_min: 0.0,
            value_max: 1.0,
            // Room above 1 for the captions.
            axis_max: Some(1.2),
        }
    }
}

/// A point of the thickness curve: root, tip or the n-th point in between.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ThickHandle {
    #[default]
    Root,
    Tip,
    Between(usize),
}

/// Upper end of the thickness axis: a little above the largest value, at least 1 ‰.
pub fn thickness_axis_max(root: f64, tip: f64, between: &[ThickPoint]) -> f64 {
    between
        .iter()
        .map(|p| p.v)
        .fold(1f64.max(root).max(tip), f64::max)
        * 1.3
}

/// Plot area of the thickness curve and its value axis.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ThickPlot {
    pub left: f32,
    pub top: f32,
    pub width: f32,
    pub height: f32,
    pub y_max: f64,
}

impl ThickPlot {
    pub fn pos(&self, t: f64, v: f64) -> Pos2 {
        let y = 1.0 - (v.min(self.y_max) / self.y_max) as f32;
        egui::pos2(
            self.left + t as f32 * self.width,
            self.top + y * self.height,
        )
    }

    /// The handle under a position, if one is within reach; the nearest wins.
    pub fn hit(
        &self,
        at: Pos2,
        root: f64,
        tip: f64,
        between: &[ThickPoint],
    ) -> Option<ThickHandle> {
        let candidates = std::iter::once((ThickHandle::Root, 0.0, root))
            .chain(
                between
                    .iter()
                    .enumerate()
                    .map(|(i, p)| (ThickHandle::Between(i), p.t, p.v)),
            )
            .chain(std::iter::once((ThickHandle::Tip, 1.0, tip)));
        let mut best: Option<(ThickHandle, f32)> = None;
        for (handle, t, v) in candidates {
            let distance = self.pos(t, v).distance(at);
            if distance < HIT_RADIUS && best.is_none_or(|(_, d)| distance < d) {
                best = Some((handle, distance));
            }
        }
        best.map(|(handle, _)| handle)
    }

    /// A new point for a double click at a position.
    pub fn point_at(&self, at: Pos2) -> ThickPoint {
        let t = f64::from((at.x - self.left) / self.width.max(1.0)).clamp(0.01, 0.99);
        let v = self.y_max * f64::from(1.0 - (at.y - self.top) / self.height.max(1.0));
        ThickPoint::new(round3(t), round3(v).max(0.0))
    }
}

/// A running drag of a thickness point.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ThickDrag {
    pub handle: ThickHandle,
    /// Unrounded position and value the drag has reached.
    t: f64,
    v: f64,
    /// The value axis stays as it was when the drag began.
    pub y_max: f64,
}

impl ThickDrag {
    pub fn start(handle: ThickHandle, t: f64, v: f64, y_max: f64) -> Self {
        Self {
            handle,
            t,
            v,
            y_max,
        }
    }

    /// Pointer moved by `delta` points on a plot of the given size; `fine` is Shift.
    /// Returns what to set.
    pub fn advance(
        &mut self,
        delta: egui::Vec2,
        plot: &ThickPlot,
        fine: bool,
        between: &[ThickPoint],
        spec: &CurveSpec,
    ) -> CurveEvent {
        let k = if fine { 0.1 } else { 1.0 };
        self.t += f64::from(delta.x / plot.width.max(1.0)) * k;
        self.v -= f64::from(delta.y / plot.height.max(1.0)) * self.y_max * k;
        let v = round3(self.v).clamp(0.0, spec.value_max);
        match self.handle {
            ThickHandle::Root => CurveEvent::Set(spec.start_key, v.max(spec.start_min)),
            ThickHandle::Tip => CurveEvent::Set(spec.end_key, v),
            ThickHandle::Between(i) => {
                let mut points = between.to_vec();
                // A point stays between its neighbours.
                let low = if i > 0 { points[i - 1].t + 0.01 } else { 0.01 };
                let high = points.get(i + 1).map_or(0.99, |next| next.t - 0.01);
                if let Some(point) = points.get_mut(i) {
                    point.t = round3(self.t.clamp(low, high.max(low)));
                    point.v = v;
                }
                CurveEvent::SetPoints(points)
            }
        }
    }
}

/// The thickness curve. `root`, `tip` and the points in between are in ‰.
pub fn thickness_curve(
    ui: &mut egui::Ui,
    id_salt: impl std::hash::Hash + std::fmt::Debug,
    root: f64,
    tip: f64,
    between: &[ThickPoint],
    hint: &str,
) -> Vec<CurveEvent> {
    let y_max = thickness_axis_max(root, tip, between);
    point_curve(
        ui,
        id_salt,
        &THICKNESS,
        (root, tip),
        between,
        hint,
        |y_max| {
            (
                format!("Root {} ‰", trim(root)),
                format!("Tip {} ‰ · max {y_max:.1}", trim(tip)),
            )
        },
        y_max,
    )
}

/// The mask curve of a Clump: how much of the clump reaches the hairs from the left end of
/// the mask window to its right end, 0 … 1. `labels` are the words for left and right.
pub fn unit_curve(
    ui: &mut egui::Ui,
    id_salt: impl std::hash::Hash + std::fmt::Debug,
    spec: &CurveSpec,
    (start, end): (f64, f64),
    between: &[ThickPoint],
    hint: &str,
    labels: (&str, &str),
) -> Vec<CurveEvent> {
    point_curve(
        ui,
        id_salt,
        spec,
        (start, end),
        between,
        hint,
        |_| {
            (
                format!("{} {}", labels.0, trim(start)),
                format!("{} {}", labels.1, trim(end)),
            )
        },
        spec.axis_max.unwrap_or(1.0),
    )
}

/// A curve of a start value, points in between and an end value: drag a point (Shift:
/// fine), double-click the curve to add one, double-click or right-click a point to remove
/// it. `texts` gives the two captions for the value axis it is drawn with; `axis_max` is the
/// upper end of that axis while no drag runs.
#[allow(clippy::too_many_arguments)]
fn point_curve(
    ui: &mut egui::Ui,
    id_salt: impl std::hash::Hash + std::fmt::Debug,
    spec: &CurveSpec,
    (root, tip): (f64, f64),
    between: &[ThickPoint],
    hint: &str,
    texts: impl Fn(f64) -> (String, String),
    axis_max: f64,
) -> Vec<CurveEvent> {
    let mut events = Vec::new();
    let id = ui.make_persistent_id(id_salt);
    let (rect, response) = frame(ui, Sense::click_and_drag());
    let response = response.on_hover_text(hint);
    let mut drag = ui.data(|d| d.get_temp::<ThickDrag>(id));
    let y_max = drag.map_or(axis_max, |d| d.y_max);
    let plot = ThickPlot {
        left: rect.left() + 10.0,
        top: rect.top() + 9.0,
        width: rect.width() - 20.0,
        height: rect.height() - 19.0,
        y_max,
    };
    let fine = ui.input(|i| i.modifiers.shift);
    let pointer = response.interact_pointer_pos();
    let mut travel_before_drag = None;

    if response.double_clicked() {
        if let Some(at) = pointer {
            match plot.hit(at, root, tip, between) {
                Some(ThickHandle::Between(i)) => {
                    let mut points = between.to_vec();
                    points.remove(i);
                    events.push(CurveEvent::SetPoints(points));
                }
                Some(_) => {}
                None => {
                    let mut points = between.to_vec();
                    let mut point = plot.point_at(at);
                    point.v = point.v.min(spec.value_max);
                    points.push(point);
                    points.sort_by(|a, b| a.t.total_cmp(&b.t));
                    events.push(CurveEvent::SetPoints(points));
                }
            }
        }
    } else if response.secondary_clicked() {
        if let Some(ThickHandle::Between(i)) =
            pointer.and_then(|at| plot.hit(at, root, tip, between))
        {
            let mut points = between.to_vec();
            points.remove(i);
            events.push(CurveEvent::SetPoints(points));
        }
    } else if response.drag_started_by(egui::PointerButton::Primary) {
        // The press position decides which point is grabbed, not where the pointer is
        // once egui has recognised the drag.
        let origin = ui.input(|i| i.pointer.press_origin()).or(pointer);
        // egui recognises a drag only after a few points of travel. That travel belongs
        // to the drag, otherwise the point trails behind the pointer by that much.
        travel_before_drag = origin.zip(pointer).map(|(from, to)| to - from);
        if let Some(handle) = origin.and_then(|at| plot.hit(at, root, tip, between)) {
            let (t, v) = match handle {
                ThickHandle::Root => (0.0, root),
                ThickHandle::Tip => (1.0, tip),
                ThickHandle::Between(i) => (between[i].t, between[i].v),
            };
            let state = ThickDrag::start(handle, t, v, y_max);
            ui.data_mut(|d| d.insert_temp(id, state));
            drag = Some(state);
            events.push(CurveEvent::Begin);
        }
    }
    if let (Some(state), true) = (&mut drag, response.dragged()) {
        let delta = travel_before_drag.unwrap_or_else(|| response.drag_delta());
        if delta != egui::Vec2::ZERO {
            events.push(state.advance(delta, &plot, fine, between, spec));
            ui.data_mut(|d| d.insert_temp(id, *state));
        }
    }
    if response.drag_stopped() {
        ui.data_mut(|d| d.remove_temp::<ThickDrag>(id));
        if drag.is_some() {
            events.push(CurveEvent::End);
        }
    }
    if response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
    }

    if ui.is_rect_visible(rect) {
        let painter = ui.painter_at(rect);
        for t in [0.25, 0.5, 0.75] {
            painter.vline(
                plot.left + t * plot.width,
                plot.top..=(plot.top + plot.height),
                Stroke::new(1.0, GRID),
            );
        }
        let profile = ThicknessProfile::new(root, tip, between);
        let points: Vec<Pos2> = (0..=STEPS)
            .map(|i| {
                let t = i as f64 / STEPS as f64;
                // What the generator uses: never above the largest value.
                plot.pos(t, profile.at(t).min(spec.value_max))
            })
            .collect();
        area(&painter, &points, plot.top + plot.height);
        painter.add(egui::Shape::line(points, Stroke::new(1.6, CURVE)));
        let handles = std::iter::once((0.0, root, ROOT_COLOR))
            .chain(between.iter().map(|p| (p.t, p.v, Color32::WHITE)))
            .chain(std::iter::once((1.0, tip, TIP_COLOR)));
        for (t, v, color) in handles {
            let centre = plot.pos(t, v);
            painter.circle(
                centre,
                4.2,
                color,
                Stroke::new(1.0, Color32::from_gray(0x11)),
            );
        }
        let font = FontId::proportional(10.5);
        let (left_text, right_text) = texts(y_max);
        painter.text(
            egui::pos2(plot.left + 8.0, rect.top() + 1.0),
            Align2::LEFT_TOP,
            left_text,
            font.clone(),
            theme::TEXT_DIM,
        );
        painter.text(
            egui::pos2(plot.left + plot.width - 8.0, rect.top() + 1.0),
            Align2::RIGHT_TOP,
            right_text,
            font,
            theme::TEXT_DIM,
        );
    }
    events
}

/// A number with at most three decimals and without trailing zeros.
pub fn trim(value: f64) -> String {
    let text = format!("{value:.3}");
    let text = text.trim_end_matches('0').trim_end_matches('.');
    if text.is_empty() || text == "-" {
        "0".to_owned()
    } else {
        text.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn density_is_full_between_the_zones_and_fades_inside_them() {
        let d = |t| zone_density(t, 20.0, 80.0, 1.0, 1.0);
        assert_eq!(d(0.5), 1.0);
        assert!((d(0.1) - 0.5).abs() < 1e-12);
        assert!((d(0.9) - 0.5).abs() < 1e-12);
        assert_eq!(d(0.0), 0.0);
        // A bias above 1 lets most roots start early.
        assert!(zone_density(0.1, 20.0, 80.0, 3.0, 1.0) > 0.5);
        // No zones: nothing is forced (`OBJ-6`).
        for t in [0.0, 0.3, 1.0] {
            assert_eq!(zone_density(t, 0.0, 100.0, 1.0, 1.0), 1.0);
        }
    }

    #[test]
    fn the_nearer_zone_handle_follows_and_shift_is_ten_times_finer() {
        // Root zone ends at 10 %, tip zone starts at 90 %; press at 20 % of a 200 pt curve.
        let mut drag = ZoneDrag::start(20.0, 10.0, 90.0);
        assert_eq!(drag.handle, ZoneHandle::RootEnd);
        // The first step puts the handle under the pointer.
        assert_eq!(drag.advance(40.0, 0.0, 200.0, false, 10.0, 90.0), 20.0);
        // 20 pt further: 10 % more; with Shift only 1 %.
        assert_eq!(drag.advance(60.0, 0.0, 200.0, false, 20.0, 90.0), 30.0);
        assert_eq!(drag.advance(80.0, 0.0, 200.0, true, 30.0, 90.0), 31.0);
        // The root zone cannot pass the tip zone.
        assert_eq!(drag.advance(400.0, 0.0, 200.0, false, 31.0, 90.0), 89.999);

        let mut tip = ZoneDrag::start(70.0, 10.0, 90.0);
        assert_eq!(tip.handle, ZoneHandle::TipStart);
        assert_eq!(tip.advance(0.0, 0.0, 200.0, false, 10.0, 90.0), 10.001);
        assert_eq!(tip.handle.key(), "tipStart");
    }

    fn plot() -> ThickPlot {
        ThickPlot {
            left: 10.0,
            top: 10.0,
            width: 200.0,
            height: 100.0,
            y_max: 4.0,
        }
    }

    #[test]
    fn thickness_points_are_hit_added_and_dragged() {
        let between = vec![ThickPoint::new(0.5, 3.0)];
        let plot = plot();
        assert_eq!(plot.pos(0.5, 3.0), egui::pos2(110.0, 35.0));
        assert_eq!(
            plot.hit(egui::pos2(112.0, 38.0), 2.0, 1.0, &between),
            Some(ThickHandle::Between(0))
        );
        assert_eq!(
            plot.hit(egui::pos2(10.0, 60.0), 2.0, 1.0, &between),
            Some(ThickHandle::Root)
        );
        assert_eq!(plot.hit(egui::pos2(60.0, 100.0), 2.0, 1.0, &between), None);
        let added = plot.point_at(egui::pos2(60.0, 60.0));
        assert_eq!((added.t, added.v), (0.25, 2.0));

        // Dragging the point in between: it stays between its neighbours.
        let mut drag = ThickDrag::start(ThickHandle::Between(0), 0.5, 3.0, 4.0);
        let event = drag.advance(egui::vec2(20.0, 25.0), &plot, false, &between, &THICKNESS);
        let CurveEvent::SetPoints(points) = event else {
            panic!("points expected");
        };
        assert_eq!((points[0].t, points[0].v), (0.6, 2.0));
        let event = drag.advance(egui::vec2(2000.0, 0.0), &plot, false, &between, &THICKNESS);
        let CurveEvent::SetPoints(points) = event else {
            panic!("points expected");
        };
        assert_eq!(points[0].t, 0.99);

        // Root never reaches zero; Shift is ten times finer.
        let mut root = ThickDrag::start(ThickHandle::Root, 0.0, 2.0, 4.0);
        assert_eq!(
            root.advance(egui::vec2(0.0, 25.0), &plot, true, &between, &THICKNESS),
            CurveEvent::Set("thickRoot", 1.9)
        );
        assert_eq!(
            root.advance(egui::vec2(0.0, 5000.0), &plot, false, &between, &THICKNESS),
            CurveEvent::Set("thickRoot", 0.01)
        );
    }

    #[test]
    fn the_thickness_axis_leaves_room_above_the_largest_value() {
        assert!((thickness_axis_max(0.5, 0.2, &[]) - 1.3).abs() < 1e-12);
        let between = [ThickPoint::new(0.5, 10.0)];
        assert!((thickness_axis_max(2.0, 1.0, &between) - 13.0).abs() < 1e-12);
        assert_eq!(trim(2.200), "2.2");
        assert_eq!(trim(0.0), "0");
        assert_eq!(trim(95.0), "95");
    }

    #[test]
    fn a_unit_curve_stays_between_zero_and_one() {
        // The mask curve of Clump: values 0 … 1, both ends may be zero.
        let spec = CurveSpec::unit("curveLeft", "curveRight");
        let plot = ThickPlot {
            y_max: 1.2,
            ..plot()
        };
        let mut left = ThickDrag::start(ThickHandle::Root, 0.0, 1.0, 1.2);
        // 25 of 100 points down on an axis of 1.2: 0.3 less.
        assert_eq!(
            left.advance(egui::vec2(0.0, 25.0), &plot, false, &[], &spec),
            CurveEvent::Set("curveLeft", 0.7)
        );
        assert_eq!(
            left.advance(egui::vec2(0.0, 5000.0), &plot, false, &[], &spec),
            CurveEvent::Set("curveLeft", 0.0)
        );
        let mut right = ThickDrag::start(ThickHandle::Tip, 1.0, 0.5, 1.2);
        assert_eq!(
            right.advance(egui::vec2(0.0, -5000.0), &plot, false, &[], &spec),
            CurveEvent::Set("curveRight", 1.0)
        );
        // A point in between: not above 1 either.
        let between = vec![ThickPoint::new(0.5, 0.5)];
        let mut drag = ThickDrag::start(ThickHandle::Between(0), 0.5, 0.5, 1.2);
        let CurveEvent::SetPoints(points) =
            drag.advance(egui::vec2(20.0, -5000.0), &plot, false, &between, &spec)
        else {
            panic!("points expected");
        };
        assert_eq!((points[0].t, points[0].v), (0.6, 1.0));
    }

    /// The mask curve as a widget: drag an end, add a point with a double click, remove it
    /// with a right click.
    #[test]
    fn the_unit_curve_widget_reports_what_the_pointer_did() {
        use crate::ui::test_harness::{button, moved, Harness};
        use egui::{pos2, Event, Modifiers, PointerButton};

        struct State {
            ends: (f64, f64),
            between: Vec<ThickPoint>,
            log: Vec<CurveEvent>,
        }
        fn frame(harness: &mut Harness, state: &mut State, events: Vec<Event>) {
            harness.frame(events, |ui| {
                let area = egui::Rect::from_min_size(pos2(0.0, 0.0), egui::vec2(322.0, 92.0));
                let reported = ui
                    .scope_builder(egui::UiBuilder::new().max_rect(area), |ui| {
                        unit_curve(
                            ui,
                            "mask",
                            &CurveSpec::unit("curveLeft", "curveRight"),
                            state.ends,
                            &state.between,
                            "",
                            ("Left", "Right"),
                        )
                    })
                    .inner;
                for event in reported {
                    match &event {
                        CurveEvent::Set("curveLeft", v) => state.ends.0 = *v,
                        CurveEvent::Set("curveRight", v) => state.ends.1 = *v,
                        CurveEvent::SetPoints(points) => state.between = points.clone(),
                        _ => {}
                    }
                    state.log.push(event);
                }
            });
        }
        let mut harness = Harness::new(322.0, 100.0);
        let mut state = State {
            ends: (1.0, 1.0),
            between: Vec::new(),
            log: Vec::new(),
        };
        frame(&mut harness, &mut state, vec![]);
        // Plot from x = 10 to 312, y = 9 to 82, value axis up to 1.2.
        let plot = ThickPlot {
            left: 10.0,
            top: 9.0,
            width: 302.0,
            height: 73.0,
            y_max: 1.2,
        };
        // Drag the right end down by half the plot: 0.6 less.
        let right = plot.pos(1.0, 1.0);
        frame(&mut harness, &mut state, vec![moved(right)]);
        frame(&mut harness, &mut state, vec![button(right, true)]);
        for step in 1..=5 {
            let at = right + egui::vec2(0.0, 7.3 * step as f32);
            frame(&mut harness, &mut state, vec![moved(at)]);
        }
        let end = right + egui::vec2(0.0, 36.5);
        frame(&mut harness, &mut state, vec![button(end, false)]);
        assert_eq!(state.log.first(), Some(&CurveEvent::Begin));
        assert_eq!(state.log.last(), Some(&CurveEvent::End));
        assert!((state.ends.1 - 0.4).abs() < 0.01, "{}", state.ends.1);
        assert_eq!(state.ends.0, 1.0, "the other end stays");

        // A double click adds a point, a right click on it removes it.
        state.log.clear();
        let free = pos2(100.0, 60.0);
        frame(&mut harness, &mut state, vec![moved(free)]);
        for _ in 0..2 {
            frame(&mut harness, &mut state, vec![button(free, true)]);
            frame(&mut harness, &mut state, vec![button(free, false)]);
        }
        frame(&mut harness, &mut state, vec![]);
        assert_eq!(state.between.len(), 1, "{:?}", state.log);
        assert!(state.between[0].v > 0.0 && state.between[0].v <= 1.0);
        let secondary = |pressed| Event::PointerButton {
            pos: free,
            button: PointerButton::Secondary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        frame(&mut harness, &mut state, vec![secondary(true)]);
        frame(&mut harness, &mut state, vec![secondary(false)]);
        frame(&mut harness, &mut state, vec![]);
        assert!(state.between.is_empty(), "{:?}", state.log);
    }

    /// Both widgets run without a window and are operated with pointer events.
    #[test]
    fn the_widgets_report_drags_double_clicks_and_right_clicks() {
        use crate::ui::test_harness::{button, moved, Harness};
        use egui::{pos2, Event, Modifiers, PointerButton};

        struct State {
            curve: ZoneCurve,
            root: f64,
            tip: f64,
            between: Vec<ThickPoint>,
            log: Vec<CurveEvent>,
        }
        fn frame(harness: &mut Harness, state: &mut State, events: Vec<Event>) {
            harness.frame(events, |ui| {
                // Zone curve at 0–92, thickness curve at 100–192, both 322 wide.
                let top = egui::Rect::from_min_size(pos2(0.0, 0.0), egui::vec2(322.0, 92.0));
                let zone = ui
                    .scope_builder(egui::UiBuilder::new().max_rect(top), |ui| {
                        zone_curve(ui, "zone", state.curve, "", (String::new(), String::new()))
                    })
                    .inner;
                let bottom = egui::Rect::from_min_size(pos2(0.0, 100.0), egui::vec2(322.0, 92.0));
                let thick = ui
                    .scope_builder(egui::UiBuilder::new().max_rect(bottom), |ui| {
                        thickness_curve(ui, "thick", state.root, state.tip, &state.between, "")
                    })
                    .inner;
                for event in zone.into_iter().chain(thick) {
                    match &event {
                        CurveEvent::Set("rootEnd", v) => state.curve.root_end = *v,
                        CurveEvent::Set("tipStart", v) => state.curve.tip_start = *v,
                        CurveEvent::Set("thickRoot", v) => state.root = *v,
                        CurveEvent::Set("thickTip", v) => state.tip = *v,
                        CurveEvent::SetPoints(points) => state.between = points.clone(),
                        _ => {}
                    }
                    state.log.push(event);
                }
            });
        }
        let mut harness = Harness::new(322.0, 200.0);
        let mut state = State {
            curve: ZoneCurve {
                root_end: 10.0,
                tip_start: 90.0,
                root_bias: 1.0,
                tip_bias: 1.0,
            },
            root: 2.2,
            tip: 0.6,
            between: Vec::new(),
            log: Vec::new(),
        };
        frame(&mut harness, &mut state, vec![]);

        // Zone curve: the plot runs from x = 8 to 314. A press at 20 % takes the root handle
        // there; dragging on moves it; the release ends the undo step.
        let x_at = |percent: f32| 8.0 + percent / 100.0 * 306.0;
        let press = pos2(x_at(20.0), 40.0);
        frame(&mut harness, &mut state, vec![moved(press)]);
        frame(&mut harness, &mut state, vec![button(press, true)]);
        frame(
            &mut harness,
            &mut state,
            vec![moved(pos2(x_at(20.0) + 0.5, 40.0))],
        );
        assert_eq!(state.log.first(), Some(&CurveEvent::Begin));
        assert!(
            (state.curve.root_end - 20.0).abs() < 0.5,
            "{}",
            state.curve.root_end
        );
        frame(
            &mut harness,
            &mut state,
            vec![moved(pos2(x_at(35.0), 40.0))],
        );
        assert!(
            (state.curve.root_end - 35.0).abs() < 0.5,
            "{}",
            state.curve.root_end
        );
        frame(
            &mut harness,
            &mut state,
            vec![button(pos2(x_at(35.0), 40.0), false)],
        );
        assert_eq!(state.log.last(), Some(&CurveEvent::End));
        assert_eq!(state.curve.tip_start, 90.0, "the other handle stays");

        // Thickness curve: plot from x = 10 to 312, y = 109 to 182; the root point is on
        // the left edge. Dragging it down makes the root thinner.
        state.log.clear();
        let plot = ThickPlot {
            left: 10.0,
            top: 109.0,
            width: 302.0,
            height: 73.0,
            y_max: thickness_axis_max(2.2, 0.6, &[]),
        };
        let root_point = plot.pos(0.0, 2.2);
        frame(&mut harness, &mut state, vec![moved(root_point)]);
        frame(&mut harness, &mut state, vec![button(root_point, true)]);
        for step in 1..=5 {
            let at = root_point + egui::vec2(0.0, 4.0 * step as f32);
            frame(&mut harness, &mut state, vec![moved(at)]);
        }
        let end = root_point + egui::vec2(0.0, 20.0);
        frame(&mut harness, &mut state, vec![button(end, false)]);
        assert_eq!(state.log.first(), Some(&CurveEvent::Begin));
        assert_eq!(state.log.last(), Some(&CurveEvent::End));
        assert!(state.root < 2.2 && state.root > 1.0, "{}", state.root);
        // The point follows the pointer all the way: the travel before egui recognised
        // the drag counts too (with a real mouse the point trailed behind).
        let expected = 2.2 - 20.0 / f64::from(plot.height) * plot.y_max;
        assert!((state.root - expected).abs() < 0.01, "{}", state.root);

        // A double click on the curve adds a point; a right click on it removes it again.
        state.log.clear();
        let free = pos2(160.0, 150.0);
        frame(&mut harness, &mut state, vec![moved(free)]);
        for _ in 0..2 {
            frame(&mut harness, &mut state, vec![button(free, true)]);
            frame(&mut harness, &mut state, vec![button(free, false)]);
        }
        frame(&mut harness, &mut state, vec![]);
        assert_eq!(state.between.len(), 1, "{:?}", state.log);
        let secondary = |pressed| Event::PointerButton {
            pos: free,
            button: PointerButton::Secondary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        frame(&mut harness, &mut state, vec![secondary(true)]);
        frame(&mut harness, &mut state, vec![secondary(false)]);
        frame(&mut harness, &mut state, vec![]);
        assert!(state.between.is_empty(), "{:?}", state.log);
    }
}
