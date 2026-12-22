// Source: MeshInspector, src/render/uv_space.rs, type `UvView` (MIT, same author).
// Adapted for FastHairStrand: the view works in document units (short side = 1)
// instead of UV units and frames arbitrary rectangles with margins, as `frameRect` in
// `mockup/index.html` does.

//! View transform of the UV work area: document units ↔ screen.
//!
//! This is the only place that knows pan and zoom. Input, drawing, the status bar and the
//! mesh UV overlay all go through it. Screen coordinates are in points relative to the top
//! left corner of the work area, y pointing down — like the document, whose origin is its
//! top left corner.

use glam::Vec2;

/// Factor per mouse wheel step.
const ZOOM_STEP: f32 = 1.15;
/// Points per document unit. The lower bound keeps the document findable, the upper one
/// is far enough to separate single texels of an 8k texture.
const MIN_SCALE: f32 = 20.0;
const MAX_SCALE: f32 = 400_000.0;
/// Scale shown as 100 % in the status bar (as in the mockup).
const SCALE_AT_100_PERCENT: f32 = 300.0;

/// Free space kept around a framed rectangle, in points.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Margins {
    pub left: f32,
    pub right: f32,
    pub top: f32,
    pub bottom: f32,
}

impl Margins {
    /// With the tool bar above and the statistics box below (values of the mockup).
    pub const WITH_UI: Margins = Margins {
        left: 24.0,
        right: 24.0,
        top: 60.0,
        bottom: 96.0,
    };
    /// "Viewport only" (Tab): nothing covers the work area.
    pub const BARE: Margins = Margins {
        left: 24.0,
        right: 24.0,
        top: 24.0,
        bottom: 24.0,
    };
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CanvasView {
    /// Screen position of the document origin.
    pub offset: Vec2,
    /// Points per document unit.
    pub scale: f32,
}

impl Default for CanvasView {
    fn default() -> Self {
        Self {
            offset: Vec2::ZERO,
            scale: SCALE_AT_100_PERCENT,
        }
    }
}

impl CanvasView {
    pub fn doc_to_screen(&self, point: Vec2) -> Vec2 {
        point * self.scale + self.offset
    }

    pub fn screen_to_doc(&self, point: Vec2) -> Vec2 {
        (point - self.offset) / self.scale
    }

    /// Zooms by `steps` mouse wheel steps; the document point under `cursor` stays put.
    pub fn zoom_at(&mut self, cursor: Vec2, steps: f32) {
        let anchor = self.screen_to_doc(cursor);
        self.scale = (self.scale * ZOOM_STEP.powf(steps)).clamp(MIN_SCALE, MAX_SCALE);
        self.offset = cursor - anchor * self.scale;
    }

    /// Moves the content by `delta` on screen (dragging with the mouse).
    pub fn pan(&mut self, delta: Vec2) {
        self.offset += delta;
    }

    /// Shows the document rectangle `min`..`max` as large as it fits into a work area of
    /// `size`, centred inside the margins.
    pub fn frame(&mut self, min: Vec2, max: Vec2, size: Vec2, margins: Margins) {
        let extent = (max - min).max(Vec2::splat(1e-6));
        let free = Vec2::new(
            size.x - margins.left - margins.right,
            size.y - margins.top - margins.bottom,
        )
        .max(Vec2::splat(1.0));
        self.scale = (free.x / extent.x)
            .min(free.y / extent.y)
            .clamp(MIN_SCALE, MAX_SCALE);
        let top_left = Vec2::new(margins.left, margins.top);
        self.offset = top_left + (free - extent * self.scale) * 0.5 - min * self.scale;
    }

    /// Zoom for the status bar.
    pub fn zoom_percent(&self) -> u32 {
        (self.scale / SCALE_AT_100_PERCENT * 100.0).round() as u32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIZE: Vec2 = Vec2::new(1200.0, 800.0);

    fn close(a: Vec2, b: Vec2) -> bool {
        (a - b).abs().max_element() < 1e-2
    }

    #[test]
    fn framing_centres_the_document_inside_the_margins() {
        let mut view = CanvasView::default();
        // A 2:1 document: the width decides.
        view.frame(Vec2::ZERO, Vec2::new(2.0, 1.0), SIZE, Margins::WITH_UI);
        let top_left = view.doc_to_screen(Vec2::ZERO);
        let bottom_right = view.doc_to_screen(Vec2::new(2.0, 1.0));
        assert!((top_left.x - 24.0).abs() < 1e-2);
        assert!((bottom_right.x - (1200.0 - 24.0)).abs() < 1e-2);
        // Vertically centred between the top and the bottom margin.
        let free_centre = 60.0 + (800.0 - 60.0 - 96.0) / 2.0;
        assert!(((top_left.y + bottom_right.y) / 2.0 - free_centre).abs() < 1e-2);
        // The origin is top left, y grows downwards.
        assert!(bottom_right.y > top_left.y);
    }

    #[test]
    fn a_tall_document_is_limited_by_the_height() {
        let mut view = CanvasView::default();
        view.frame(Vec2::ZERO, Vec2::new(1.0, 8.0), SIZE, Margins::BARE);
        let top = view.doc_to_screen(Vec2::ZERO).y;
        let bottom = view.doc_to_screen(Vec2::new(1.0, 8.0)).y;
        assert!((top - 24.0).abs() < 1e-2 && (bottom - (800.0 - 24.0)).abs() < 1e-2);
    }

    #[test]
    fn screen_and_document_round_trip_under_zoom_and_pan() {
        let mut view = CanvasView::default();
        view.zoom_at(Vec2::new(900.0, 150.0), 7.0);
        view.pan(Vec2::new(-130.0, 55.0));
        for point in [Vec2::ZERO, Vec2::new(0.3, 0.9), Vec2::new(-2.0, 4.5)] {
            let back = view.screen_to_doc(view.doc_to_screen(point));
            assert!(
                (back - point).abs().max_element() < 1e-4,
                "{point} → {back}"
            );
        }
    }

    #[test]
    fn zoom_keeps_the_point_under_the_cursor() {
        let mut view = CanvasView::default();
        view.frame(Vec2::ZERO, Vec2::ONE, SIZE, Margins::WITH_UI);
        let cursor = Vec2::new(320.0, 610.0);
        let before = view.screen_to_doc(cursor);
        view.zoom_at(cursor, 5.0);
        assert!(close(view.doc_to_screen(before), cursor));
        view.zoom_at(cursor, -12.0);
        assert!(close(view.doc_to_screen(before), cursor));
        // The limits hold even for absurd steps.
        view.zoom_at(cursor, 1e4);
        assert_eq!(view.scale, MAX_SCALE);
        view.zoom_at(cursor, -1e4);
        assert_eq!(view.scale, MIN_SCALE);
    }

    #[test]
    fn pan_moves_the_content_with_the_pointer() {
        let mut view = CanvasView::default();
        view.zoom_at(SIZE * 0.5, 3.0);
        let grabbed = Vec2::new(500.0, 300.0);
        let point = view.screen_to_doc(grabbed);
        let delta = Vec2::new(40.0, -25.0);
        view.pan(delta);
        assert!(close(view.doc_to_screen(point), grabbed + delta));
    }

    #[test]
    fn zoom_percent_is_relative_to_the_reference_scale() {
        let view = CanvasView {
            offset: Vec2::ZERO,
            scale: 198.0,
        };
        assert_eq!(view.zoom_percent(), 66);
    }
}
