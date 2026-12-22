//! Strand preview of the UV work area, drawn on the CPU.
//!
//! The fallback for the GPU strand texture (`gpu_layer.rs`), and what `--cpu-preview`
//! shows: the splines of `fhs_core::GeometryCache::draw_list` drawn as thin bands with egui: colour from the
//! core's reference formulas per vertex (so the root → tip blend is smooth), cut off at the
//! card rectangle, thinned out when there are very many. The quality of the top bar picks
//! the detail level of the core; the render view picks the channel formula.
//!
//! The work area only talks to [`StrandLayer`]; [`super::gpu_layer::GpuStrandLayer`] is
//! the other implementation.

use std::sync::Arc;

use egui::epaint::{Mesh, Vertex, WHITE_UV};
use egui::{Color32, Pos2};
use fhs_core::color::{reference_pixel, DisplayChannel};
use fhs_core::geom::BoxFrame;
use fhs_core::scene::{DrawStats, StrandDraw};
use fhs_core::{GeometryCache, Project, Quality};

use super::canvas::CanvasView;

/// Segments drawn at most. Above that only every n-th spline is drawn: the mesh is rebuilt
/// and uploaded whenever the view moves.
const SEGMENT_BUDGET: usize = 48_000;
/// Thinnest hair on screen in points (the mockup uses 0.75 px).
const MIN_WIDTH: f32 = 0.75;
/// Width of the soft edge on each side of a band, in points.
const FEATHER: f32 = 0.5;

/// What a strand layer needs for one frame.
pub struct LayerFrame<'a> {
    pub project: &'a Project,
    /// Index of the material ID the work area shows (A1).
    pub material: usize,
    /// `Editor::revision`: changes with every change of the project.
    pub revision: u64,
    pub quality: Quality,
    pub channel: DisplayChannel,
    pub view: CanvasView,
    /// Top left corner of the work area on screen.
    pub origin: Pos2,
    /// The work area on screen; a texture layer covers it.
    pub rect: egui::Rect,
    pub pixels_per_point: f32,
    /// Renderer settings, the same as for the bake.
    pub settings: fhs_render::strands::StrandSettings,
    /// Fill of a card in the views without a background of their own (Shaded, Albedo;
    /// `DOC-4`).
    pub card_background: Color32,
}

impl LayerFrame<'_> {
    /// The cards the work area shows: those of the active material ID.
    pub fn cards(&self) -> &[fhs_core::Card] {
        self.project
            .materials
            .get(self.material)
            .map_or(&[], |m| m.cards.as_slice())
    }

    /// Size of the UV space of the active material ID in document units.
    pub fn doc_size(&self) -> [f64; 2] {
        self.project
            .materials
            .get(self.material)
            .map_or([1.0, 1.0], fhs_core::Material::size)
    }
}

/// What the layer reports back for the statistics box.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LayerStats {
    pub draw: DrawStats,
    /// Only every n-th spline was drawn (1 = all).
    pub thinning: usize,
}

/// Draws the strands of the project under the outlines of the work area.
pub trait StrandLayer {
    fn paint(
        &mut self,
        painter: &egui::Painter,
        geometry: &mut GeometryCache,
        frame: &LayerFrame<'_>,
    ) -> LayerStats;
}

#[derive(Clone, Copy, PartialEq)]
struct Key {
    revision: u64,
    material: usize,
    quality: Quality,
    channel: DisplayChannel,
    offset: [u32; 2],
    scale: u32,
    origin: [u32; 2],
}

/// The CPU preview: bands as one egui mesh, rebuilt only when project, view or channel
/// change.
#[derive(Default)]
pub struct LinePreview {
    key: Option<Key>,
    mesh: Arc<Mesh>,
    stats: LayerStats,
}

impl StrandLayer for LinePreview {
    fn paint(
        &mut self,
        painter: &egui::Painter,
        geometry: &mut GeometryCache,
        frame: &LayerFrame<'_>,
    ) -> LayerStats {
        let key = Key {
            revision: frame.revision,
            material: frame.material,
            quality: frame.quality,
            channel: frame.channel,
            offset: [frame.view.offset.x.to_bits(), frame.view.offset.y.to_bits()],
            scale: frame.view.scale.to_bits(),
            origin: [frame.origin.x.to_bits(), frame.origin.y.to_bits()],
        };
        if self.key != Some(key) {
            let draws = geometry.draw_list(frame.project, frame.material, frame.quality);
            let (mesh, stats) = build(frame, &draws);
            self.mesh = Arc::new(mesh);
            self.stats = stats;
            self.key = Some(key);
        }
        if !self.mesh.is_empty() {
            painter.add(egui::Shape::mesh(Arc::clone(&self.mesh)));
        }
        self.stats
    }
}

fn to_color(rgb: [f32; 3]) -> Color32 {
    let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    Color32::from_rgb(byte(rgb[0]), byte(rgb[1]), byte(rgb[2]))
}

/// Clips the segment `a → b`, given in box coordinates (0–1), against the box. Returns the
/// parameters of the part inside.
pub fn clip_to_unit_box(a: [f64; 2], b: [f64; 2]) -> Option<(f64, f64)> {
    let (mut t0, mut t1) = (0.0f64, 1.0f64);
    for axis in 0..2 {
        let d = b[axis] - a[axis];
        // Liang–Barsky: entering and leaving parameter per boundary.
        for (p, q) in [(-d, a[axis]), (d, 1.0 - a[axis])] {
            if p.abs() < 1e-12 {
                if q < 0.0 {
                    return None;
                }
            } else {
                let r = q / p;
                if p < 0.0 {
                    t0 = t0.max(r);
                } else {
                    t1 = t1.min(r);
                }
            }
        }
    }
    (t0 < t1).then_some((t0, t1))
}

/// One point of a spline on screen.
#[derive(Clone, Copy)]
struct BandPoint {
    pos: Pos2,
    /// Box coordinates in the card, for clipping.
    uv: [f64; 2],
    color: Color32,
    half_width: f32,
}

struct Builder {
    mesh: Mesh,
}

impl Builder {
    fn quad(&mut self, corners: [Pos2; 4], color: Color32) {
        let base = self.mesh.vertices.len() as u32;
        for pos in corners {
            self.mesh.vertices.push(Vertex {
                pos,
                uv: WHITE_UV,
                color,
            });
        }
        self.mesh
            .indices
            .extend([base, base + 1, base + 2, base, base + 2, base + 3]);
    }

    /// One segment of a band between two points, with a soft edge on both sides.
    fn segment(&mut self, a: &BandPoint, b: &BandPoint) {
        let dir = b.pos - a.pos;
        let len = dir.length();
        if len < 1e-4 {
            return;
        }
        let normal = egui::vec2(-dir.y, dir.x) / len;
        let base = self.mesh.vertices.len() as u32;
        for point in [a, b] {
            // Bands thinner than a pixel keep one pixel and fade instead, like egui's
            // own thin lines.
            let (inner, color) = if point.half_width < FEATHER {
                (0.0, point.color.gamma_multiply(point.half_width / FEATHER))
            } else {
                (point.half_width - FEATHER, point.color)
            };
            let outer = inner + 2.0 * FEATHER;
            for (offset, vertex_color) in [
                (-outer, Color32::TRANSPARENT),
                (-inner, color),
                (inner, color),
                (outer, Color32::TRANSPARENT),
            ] {
                self.mesh.vertices.push(Vertex {
                    pos: point.pos + normal * offset,
                    uv: WHITE_UV,
                    color: vertex_color,
                });
            }
        }
        // Three strips between the four vertices of `a` (base..base+3) and `b`.
        for strip in 0..3 {
            let (a0, a1) = (base + strip, base + strip + 1);
            let (b0, b1) = (a0 + 4, a1 + 4);
            self.mesh.indices.extend([a0, a1, b1, a0, b1, b0]);
        }
    }
}

fn lerp_point(a: &BandPoint, b: &BandPoint, t: f64) -> BandPoint {
    let f = t as f32;
    BandPoint {
        pos: a.pos + (b.pos - a.pos) * f,
        uv: [
            a.uv[0] + (b.uv[0] - a.uv[0]) * t,
            a.uv[1] + (b.uv[1] - a.uv[1]) * t,
        ],
        color: Color32::from_rgb(
            (f32::from(a.color.r()) + (f32::from(b.color.r()) - f32::from(a.color.r())) * f) as u8,
            (f32::from(a.color.g()) + (f32::from(b.color.g()) - f32::from(a.color.g())) * f) as u8,
            (f32::from(a.color.b()) + (f32::from(b.color.b()) - f32::from(a.color.b())) * f) as u8,
        ),
        half_width: a.half_width + (b.half_width - a.half_width) * f,
    }
}

fn build(frame: &LayerFrame<'_>, draws: &[StrandDraw]) -> (Mesh, LayerStats) {
    let stats = DrawStats::of(draws);
    let thinning = stats.segments.div_ceil(SEGMENT_BUDGET).max(1);
    let mut builder = Builder {
        mesh: Mesh::default(),
    };
    let scale = f64::from(frame.view.scale);
    let to_screen = |p: [f64; 2]| {
        Pos2::new(
            frame.origin.x + frame.view.offset.x + (p[0] * scale) as f32,
            frame.origin.y + frame.view.offset.y + (p[1] * scale) as f32,
        )
    };
    let background = frame
        .channel
        .background()
        .map_or(frame.card_background, |[r, g, b]| {
            Color32::from_rgb(r, g, b)
        });

    // Card by card, as the mockup draws: the background of a card, then its strands; a
    // later card covers an earlier one.
    let mut next = 0;
    for card in frame.cards().iter().filter(|c| c.visible) {
        let card_frame: BoxFrame = card.frame();
        builder.quad(card_frame.corners().map(to_screen), background);
        while let Some(draw) = draws.get(next).filter(|d| d.card_id == card.id) {
            next += 1;
            let geometry = &draw.geometry;
            let mut points: Vec<BandPoint> = Vec::new();
            for s in (0..geometry.spline_count()).step_by(thinning) {
                let positions = geometry.spline_points(s);
                let widths = geometry.spline_thickness(s);
                let lengths = geometry.spline_t(s);
                let attrs = &geometry.splines[s];
                // Every spline has its own number of points (at least two).
                let segments = geometry.spline_segments(s);
                points.clear();
                for k in 0..=segments {
                    let here = draw
                        .local_to_doc
                        .apply([f64::from(positions[k][0]), f64::from(positions[k][1])]);
                    // Direction of the spline in the document, for Normal and Direction.
                    let (before, after) = (k.saturating_sub(1), (k + 1).min(segments));
                    let tangent = draw.local_to_doc.apply_vec([
                        f64::from(positions[after][0] - positions[before][0]),
                        f64::from(positions[after][1] - positions[before][1]),
                    ]);
                    let length = tangent[0].hypot(tangent[1]).max(1e-12);
                    let rgb = reference_pixel(
                        frame.channel,
                        &draw.color,
                        attrs,
                        lengths[k],
                        [(tangent[0] / length) as f32, (tangent[1] / length) as f32],
                    );
                    points.push(BandPoint {
                        pos: to_screen(here),
                        uv: card_frame.from_parent(here),
                        color: to_color(rgb),
                        half_width: (widths[k] * frame.view.scale).max(MIN_WIDTH) / 2.0,
                    });
                }
                for pair in points.windows(2) {
                    let (a, b) = (&pair[0], &pair[1]);
                    let inside = |p: &BandPoint| {
                        (0.0..=1.0).contains(&p.uv[0]) && (0.0..=1.0).contains(&p.uv[1])
                    };
                    if inside(a) && inside(b) {
                        builder.segment(a, b);
                    } else if let Some((t0, t1)) = clip_to_unit_box(a.uv, b.uv) {
                        // Splines end at the card edge.
                        builder.segment(&lerp_point(a, b, t0), &lerp_point(a, b, t1));
                    }
                }
            }
        }
    }
    (
        builder.mesh,
        LayerStats {
            draw: stats,
            thinning,
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::Vec2;

    const SAMPLE: &str = include_str!("../../../../samples/LongHair_A.fhs.json");

    #[test]
    fn segments_are_clipped_to_the_card() {
        assert_eq!(clip_to_unit_box([0.2, 0.2], [0.8, 0.8]), Some((0.0, 1.0)));
        let (t0, t1) = clip_to_unit_box([-0.5, 0.5], [1.5, 0.5]).expect("crosses");
        assert!((t0 - 0.25).abs() < 1e-12 && (t1 - 0.75).abs() < 1e-12);
        let (t0, t1) = clip_to_unit_box([0.5, 0.5], [0.5, 2.0]).expect("leaves");
        assert!(t0 == 0.0 && (t1 - 1.0 / 3.0).abs() < 1e-12);
        assert_eq!(clip_to_unit_box([1.2, 0.0], [1.2, 1.0]), None);
        assert_eq!(clip_to_unit_box([-1.0, -1.0], [-0.1, 2.0]), None);
    }

    fn frame(project: &Project, quality: Quality) -> LayerFrame<'_> {
        LayerFrame {
            project,
            material: 0,
            revision: 0,
            quality,
            channel: DisplayChannel::Shaded,
            view: CanvasView {
                offset: Vec2::new(10.0, 20.0),
                scale: 400.0,
            },
            origin: Pos2::new(300.0, 40.0),
            rect: egui::Rect::from_min_size(Pos2::new(300.0, 40.0), egui::vec2(900.0, 500.0)),
            pixels_per_point: 1.0,
            settings: Default::default(),
            card_background: crate::theme::UvBackground::Dark.card(),
        }
    }

    #[test]
    fn the_sample_project_gives_a_mesh_inside_its_cards() {
        let project = Project::from_json_str(SAMPLE).expect("sample");
        let mut cache = GeometryCache::new();
        let layer = frame(&project, Quality::Work);
        let draws = cache.draw_list(&project, 0, Quality::Work);
        let (mesh, stats) = build(&layer, &draws);
        assert!(stats.draw.splines > 500 && stats.thinning == 1);
        assert!(mesh.indices.len() % 3 == 0 && !mesh.vertices.is_empty());
        assert!(mesh
            .indices
            .iter()
            .all(|i| (*i as usize) < mesh.vertices.len()));
        // Everything lies within the cards (plus the width of a hair and its soft edge).
        let mut bounds = egui::Rect::NOTHING;
        for card in &project.materials[0].cards {
            for corner in card.frame().corners() {
                bounds.extend_with(Pos2::new(
                    310.0 + corner[0] as f32 * 400.0,
                    60.0 + corner[1] as f32 * 400.0,
                ));
            }
        }
        let bounds = bounds.expand(6.0);
        assert!(mesh.vertices.iter().all(|v| bounds.contains(v.pos)));
    }

    #[test]
    fn quality_changes_the_segments_and_many_splines_are_thinned() {
        let mut project = Project::from_json_str(SAMPLE).expect("sample");
        let mut cache = GeometryCache::new();
        let count = |project: &Project, cache: &mut GeometryCache, quality| {
            let draws = cache.draw_list(project, 0, quality);
            build(&frame(project, quality), &draws)
        };
        // `UV-11`: every quality draws every spline; a lower one with fewer segments.
        let (preview, preview_stats) = count(&project, &mut cache, Quality::Preview);
        let (work, work_stats) = count(&project, &mut cache, Quality::Work);
        assert_eq!(preview_stats.draw.splines, work_stats.draw.splines);
        assert!(work.vertices.len() > preview.vertices.len());

        for card in &mut project.materials[0].cards {
            for strand in card.all_strands_mut() {
                strand.count = 4000;
            }
        }
        let (heavy, stats) = count(&project, &mut cache, Quality::Render);
        assert!(stats.thinning > 1);
        // Eight vertices per segment, and no more segments than the budget allows.
        assert!(heavy.vertices.len() <= (SEGMENT_BUDGET + 30_000) * 8);
    }

    #[test]
    fn the_render_view_picks_the_channel_formula_and_background() {
        let project = Project::from_json_str(SAMPLE).expect("sample");
        let mut cache = GeometryCache::new();
        let draws = cache.draw_list(&project, 0, Quality::Preview);
        let mut layer = frame(&project, Quality::Preview);
        let (shaded, _) = build(&layer, &draws);
        layer.channel = DisplayChannel::RootTip;
        let (root_tip, _) = build(&layer, &draws);
        assert_eq!(shaded.vertices.len(), root_tip.vertices.len());
        // The first quad is the background of the first card: dark in the shaded view,
        // black in a channel view.
        assert_eq!(shaded.vertices[0].color, layer.card_background);
        assert_eq!(root_tip.vertices[0].color, Color32::BLACK);
        // Root-Tip is grey everywhere (UV length), the shaded view has the hair colour.
        let opaque = |mesh: &Mesh| -> Vec<Color32> {
            mesh.vertices[4..]
                .iter()
                .map(|v| v.color)
                .filter(|c| c.a() == 255)
                .collect()
        };
        assert!(opaque(&root_tip)
            .iter()
            .all(|c| c.r() == c.g() && c.g() == c.b()));
        assert!(opaque(&shaded).iter().any(|c| c.r() > c.b()));
    }
}
