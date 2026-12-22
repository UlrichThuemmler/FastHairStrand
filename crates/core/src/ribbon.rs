//! Ribbon tessellation: turns the splines of a strand into triangles for the GPU renderer.
//!
//! Every spline point becomes two vertices, one per edge of the ribbon (as `ribbon` in the
//! mockup). A vertex does not store the edge position itself but the centre line position, the
//! unit side direction and the width. The vertex shader computes
//! `position + normal * side * max(width, min_width) / 2`, so the renderer can enforce a
//! minimum width in pixels (thin hair must not flicker) without a new
//! tessellation when the zoom changes.

use std::ops::Range;

use rayon::prelude::*;

use crate::generate::StrandGeometry;
use crate::geom::Affine2;

/// Number of `f32` per vertex in [`RibbonMesh::vertices`].
pub const FLOATS_PER_VERTEX: usize = 11;
/// Size of a vertex in bytes.
pub const VERTEX_STRIDE: usize = FLOATS_PER_VERTEX * 4;

/// One attribute of the vertex layout.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VertexAttribute {
    pub name: &'static str,
    /// Offset in `f32` units from the start of the vertex.
    pub offset: usize,
    /// Number of `f32` components.
    pub components: usize,
}

/// The vertex layout, in order. The renderer builds its `wgpu::VertexBufferLayout` from this.
pub const VERTEX_LAYOUT: [VertexAttribute; 6] = [
    // Centre line position in the local space of the geometry (document units).
    VertexAttribute {
        name: "position",
        offset: 0,
        components: 2,
    },
    // Unit vector from the centre line towards the edge with side = +1.
    VertexAttribute {
        name: "normal",
        offset: 2,
        components: 2,
    },
    // UV length: 0 at the root of the spline, 1 at its tip.
    VertexAttribute {
        name: "t",
        offset: 4,
        components: 1,
    },
    // Cross coordinate: +1 on one edge, -1 on the other.
    VertexAttribute {
        name: "side",
        offset: 5,
        components: 1,
    },
    // Full width of the hair in document units.
    VertexAttribute {
        name: "width",
        offset: 6,
        components: 1,
    },
    // Per spline: depth z, id, brightness random, hue random.
    VertexAttribute {
        name: "spline",
        offset: 7,
        components: 4,
    },
];

/// A vertex read back from a [`RibbonMesh`] (for tests and CPU-side consumers).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RibbonVertex {
    pub position: [f32; 2],
    pub normal: [f32; 2],
    pub t: f32,
    pub side: f32,
    pub width: f32,
    pub z: f32,
    pub id: f32,
    pub val: f32,
    pub hue: f32,
}

impl RibbonVertex {
    /// Position of the ribbon edge, the same formula as in the vertex shader.
    pub fn edge_position(&self, min_width: f32) -> [f32; 2] {
        let half = self.side * self.width.max(min_width) / 2.0;
        [
            self.position[0] + self.normal[0] * half,
            self.position[1] + self.normal[1] * half,
        ]
    }
}

/// Triangles of all splines of one strand.
///
/// Vertices are stored as a flat `f32` array ([`VERTEX_LAYOUT`]) so that a renderer can upload
/// them as bytes without copying (`bytemuck::cast_slice`). Spline `s` owns the vertices
/// [`RibbonMesh::spline_vertices`]`(s)`; within a spline the vertices come in pairs per point:
/// side +1, then side -1. The order of the splines is back to front, as in the geometry.
/// Every spline has its own number of points, as in the geometry.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct RibbonMesh {
    pub vertices: Vec<f32>,
    pub indices: Vec<u32>,
    pub spline_count: usize,
    /// Index of the first point of every spline, and one more entry: the number of points
    /// (`StrandGeometry::starts`).
    pub starts: Vec<u32>,
}

impl RibbonMesh {
    pub fn vertex_count(&self) -> usize {
        self.vertices.len() / FLOATS_PER_VERTEX
    }

    pub fn triangle_count(&self) -> usize {
        self.indices.len() / 3
    }

    /// Segments of all splines together.
    pub fn segment_count(&self) -> usize {
        self.indices.len() / 6
    }

    /// Vertex indices of spline `s`.
    pub fn spline_vertices(&self, s: usize) -> Range<usize> {
        self.starts[s] as usize * 2..self.starts[s + 1] as usize * 2
    }

    /// Range in [`RibbonMesh::indices`] that draws spline `s`.
    pub fn spline_indices(&self, s: usize) -> Range<usize> {
        // A spline with n points has n - 1 segments: one less per spline before it.
        (self.starts[s] as usize - s) * 6..(self.starts[s + 1] as usize - s - 1) * 6
    }

    pub fn vertex(&self, i: usize) -> RibbonVertex {
        let v = &self.vertices[i * FLOATS_PER_VERTEX..(i + 1) * FLOATS_PER_VERTEX];
        RibbonVertex {
            position: [v[0], v[1]],
            normal: [v[2], v[3]],
            t: v[4],
            side: v[5],
            width: v[6],
            z: v[7],
            id: v[8],
            val: v[9],
            hue: v[10],
        }
    }

    /// The mesh with positions and normals transformed, e.g. into document space with
    /// `geom::strand_local_to_doc`. A renderer normally keeps the mesh local and applies the
    /// matrix in the vertex shader instead, so that moving a strand needs no new buffer.
    pub fn transformed(&self, m: &Affine2) -> RibbonMesh {
        let mut out = self.clone();
        for v in out.vertices.chunks_exact_mut(FLOATS_PER_VERTEX) {
            let p = m.apply([f64::from(v[0]), f64::from(v[1])]);
            let n = m.apply_vec([f64::from(v[2]), f64::from(v[3])]);
            let l = n[0].hypot(n[1]);
            let l = if l > 0.0 { l } else { 1.0 };
            v[0] = p[0] as f32;
            v[1] = p[1] as f32;
            v[2] = (n[0] / l) as f32;
            v[3] = (n[1] / l) as f32;
        }
        out
    }
}

/// Points that are tessellated together on one thread; a strand with fewer is not split.
const PARALLEL_POINTS: usize = 8192;

/// Builds the ribbon mesh of a strand.
///
/// The side direction at a point is the bisector of its two segments, so both get the same
/// share of a kink whatever their lengths (the points of a spline are not evenly spaced).
/// A large strand is tessellated in parallel, in blocks of consecutive splines that write
/// into their own part of the buffers, so the result does not depend on the threads.
pub fn tessellate(g: &StrandGeometry) -> RibbonMesh {
    let n = g.spline_count();
    let mut vertices = vec![0.0f32; g.positions.len() * 2 * FLOATS_PER_VERTEX];
    let mut indices = vec![0u32; g.segment_count() * 6];

    // Blocks of splines with about `PARALLEL_POINTS` points each, with their share of the
    // two buffers.
    let mut blocks: Vec<(Range<usize>, &mut [f32], &mut [u32])> = Vec::new();
    let (mut rest_v, mut rest_i) = (vertices.as_mut_slice(), indices.as_mut_slice());
    let mut first = 0;
    while first < n {
        let mut last = first + 1;
        while last < n && (g.starts[last] - g.starts[first]) as usize <= PARALLEL_POINTS {
            last += 1;
        }
        let points = (g.starts[last] - g.starts[first]) as usize;
        let (v, tail_v) = rest_v.split_at_mut(points * 2 * FLOATS_PER_VERTEX);
        let (i, tail_i) = rest_i.split_at_mut((points - (last - first)) * 6);
        (rest_v, rest_i) = (tail_v, tail_i);
        blocks.push((first..last, v, i));
        first = last;
    }
    if blocks.len() > 1 {
        blocks
            .into_par_iter()
            .for_each(|(splines, v, i)| tessellate_splines(g, splines, v, i));
    } else {
        for (splines, v, i) in blocks {
            tessellate_splines(g, splines, v, i);
        }
    }
    RibbonMesh {
        vertices,
        indices,
        spline_count: n,
        starts: g.starts.clone(),
    }
}

/// Writes the vertices and indices of some consecutive splines into their part of the
/// buffers.
fn tessellate_splines(
    g: &StrandGeometry,
    splines: Range<usize>,
    vertices: &mut [f32],
    indices: &mut [u32],
) {
    // Unit direction of a segment, `None` where its two points coincide.
    let direction = |a: [f32; 2], b: [f32; 2]| {
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let l = (dx * dx + dy * dy).sqrt();
        (l > 0.0 && l.is_finite()).then(|| [dx / l, dy / l])
    };
    let mut vertex = vertices.chunks_exact_mut(FLOATS_PER_VERTEX);
    let mut index = indices.chunks_exact_mut(6);
    for s in splines {
        let p = g.spline_points(s);
        let w = g.spline_thickness(s);
        let t = g.spline_t(s);
        let a = g.splines[s];
        let last = p.len() - 1;
        // Used where neighbouring points coincide and there is no tangent.
        let mut normal = [1.0f32, 0.0];
        let mut before: Option<[f32; 2]> = None;
        for k in 0..p.len() {
            let after = (k < last).then(|| direction(p[k], p[k + 1])).flatten();
            let tangent = match (before, after) {
                (Some(u), Some(v)) => {
                    // Opposite directions have no bisector: follow the hair onwards.
                    direction([0.0, 0.0], [u[0] + v[0], u[1] + v[1]]).or(Some(v))
                }
                (u, v) => u.or(v),
            };
            if let Some([tx, ty]) = tangent {
                normal = [-ty, tx];
            }
            for side in [1.0f32, -1.0] {
                if let Some(out) = vertex.next() {
                    out.copy_from_slice(&[
                        p[k][0], p[k][1], normal[0], normal[1], t[k], side, w[k], a.z, a.id, a.val,
                        a.hue,
                    ]);
                }
            }
            before = after;
        }
        let base = g.starts[s] * 2;
        for k in 0..last as u32 {
            let i = base + k * 2;
            if let Some(out) = index.next() {
                out.copy_from_slice(&[i, i + 1, i + 2, i + 1, i + 3, i + 2]);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::generate::{generate_strand, Quality, StrandContext};
    use crate::model::{Card, Interpolation, Strand};

    fn mesh(quality: Quality) -> (StrandGeometry, RibbonMesh) {
        let card = Card {
            id: "c".into(),
            w: 0.25,
            h: 1.5,
            ..Card::default()
        };
        let strand = Strand {
            id: "s".into(),
            count: 20,
            root_end: 0.0,
            tip_start: 100.0,
            thick_rand: 0.0,
            ..Strand::default()
        };
        // Evenly spaced segments, so that the counts below are known.
        let ctx =
            StrandContext::in_card(&card, &strand).with_interpolation(Interpolation::fixed(24));
        let g = generate_strand(&strand, &ctx, quality);
        let m = tessellate(&g);
        (g, m)
    }

    #[test]
    fn layout_is_contiguous() {
        let mut next = 0;
        for a in VERTEX_LAYOUT {
            assert_eq!(a.offset, next, "{}", a.name);
            next += a.components;
        }
        assert_eq!(next, FLOATS_PER_VERTEX);
        assert_eq!(VERTEX_STRIDE, 44);
    }

    #[test]
    fn counts_and_index_ranges() {
        for q in Quality::ALL {
            let (g, m) = mesh(q);
            let k = q.fixed_segments(24);
            assert_eq!(m.spline_count, g.spline_count());
            assert_eq!(m.vertex_count(), g.spline_count() * (k + 1) * 2);
            assert_eq!(m.triangle_count(), g.spline_count() * k * 2);
            assert!(m.indices.iter().all(|i| (*i as usize) < m.vertex_count()));
            for s in 0..m.spline_count {
                let verts = m.spline_vertices(s);
                assert!(m.indices[m.spline_indices(s)]
                    .iter()
                    .all(|i| verts.contains(&(*i as usize))));
            }
        }
    }

    #[test]
    fn vertices_carry_centre_normal_and_attributes() {
        let (g, m) = mesh(Quality::Render);
        for s in 0..m.spline_count {
            let range = m.spline_vertices(s);
            for (j, i) in range.enumerate() {
                let v = m.vertex(i);
                let k = j / 2;
                assert_eq!(v.position, g.spline_points(s)[k]);
                assert_eq!(v.t, g.spline_t(s)[k]);
                assert_eq!(v.side, if j % 2 == 0 { 1.0 } else { -1.0 });
                assert_eq!(v.width, g.spline_thickness(s)[k]);
                assert_eq!(
                    (v.z, v.id, v.val, v.hue),
                    (
                        g.splines[s].z,
                        g.splines[s].id,
                        g.splines[s].val,
                        g.splines[s].hue
                    )
                );
                // Straight spline running down (+y): the side direction is -x.
                assert_eq!(v.normal, [-1.0, 0.0]);
            }
        }
        // The two edges are one hair width apart; a minimum width widens thin hair.
        let (a, b) = (m.vertex(0), m.vertex(1));
        let (pa, pb) = (a.edge_position(0.0), b.edge_position(0.0));
        assert!(((pa[0] - pb[0]).abs() - a.width).abs() < 1e-7 && pa[1] == pb[1]);
        let (pa, pb) = (a.edge_position(0.01), b.edge_position(0.01));
        assert!(((pa[0] - pb[0]).abs() - 0.01).abs() < 1e-7);
    }

    #[test]
    fn triangles_cover_the_ribbon_without_gaps() {
        let (g, m) = mesh(Quality::Work);
        // Sum of the triangle areas of one spline = area of its outline (trapezoids).
        let s = 3;
        let area: f32 = m.indices[m.spline_indices(s)]
            .chunks(3)
            .map(|t| {
                let [a, b, c] = [0, 1, 2].map(|j| m.vertex(t[j] as usize).edge_position(0.0));
                ((b[0] - a[0]) * (c[1] - a[1]) - (c[0] - a[0]) * (b[1] - a[1])).abs() / 2.0
            })
            .sum();
        let verts: Vec<RibbonVertex> = m.spline_vertices(s).map(|i| m.vertex(i)).collect();
        let mut want = 0.0;
        for k in 0..g.spline_segments(s) {
            let (v0, v1) = (verts[k * 2], verts[(k + 1) * 2]);
            want += (v0.width + v1.width) / 2.0 * (v1.position[1] - v0.position[1]);
        }
        assert!((area - want).abs() < 1e-7, "{area} vs {want}");
    }

    #[test]
    fn transform_moves_positions_and_turns_normals() {
        let (_, m) = mesh(Quality::Preview);
        let card = Card {
            id: "c".into(),
            cx: 0.75,
            cy: 0.125,
            w: 0.25,
            h: 1.5,
            rot: -90.0,
            mirror: true,
            ..Card::default()
        };
        let strand = Strand::default();
        let matrix = crate::geom::strand_local_to_doc(&card, &strand);
        let t = m.transformed(&matrix);
        assert_eq!(t.indices, m.indices);
        for i in 0..m.vertex_count() {
            let (a, b) = (m.vertex(i), t.vertex(i));
            let want = matrix.apply([f64::from(a.position[0]), f64::from(a.position[1])]);
            assert!(
                (f64::from(b.position[0]) - want[0]).abs() < 1e-6
                    && (f64::from(b.position[1]) - want[1]).abs() < 1e-6
            );
            assert!((b.normal[0].hypot(b.normal[1]) - 1.0).abs() < 1e-6);
            // The edge of the transformed vertex is the transformed edge.
            let (ea, eb) = (a.edge_position(0.0), b.edge_position(0.0));
            let want = matrix.apply([f64::from(ea[0]), f64::from(ea[1])]);
            assert!(
                (f64::from(eb[0]) - want[0]).abs() < 1e-6
                    && (f64::from(eb[1]) - want[1]).abs() < 1e-6
            );
            assert_eq!((a.t, a.side, a.width, a.z), (b.t, b.side, b.width, b.z));
        }
    }

    /// A strand large enough to be tessellated in blocks gives the mesh its splines give
    /// one by one.
    #[test]
    fn large_strands_are_tessellated_in_blocks_with_the_same_result() {
        let card = Card {
            id: "c".into(),
            w: 0.25,
            h: 1.5,
            ..Card::default()
        };
        let mut wave = crate::model::Modifier::new("w", crate::model::ModifierType::Wave);
        assert!(wave.kind.set("amp", 0.1) && wave.kind.set("freq", 6.0));
        let strand = Strand {
            id: "s".into(),
            count: 600,
            mods: vec![wave],
            ..Strand::default()
        };
        let g = generate_strand(
            &strand,
            &StrandContext::in_card(&card, &strand),
            Quality::Render,
        );
        assert!(g.positions.len() > 4 * PARALLEL_POINTS, "several blocks");
        assert!(
            g.uniform_segments().is_none(),
            "splines of different lengths"
        );
        let m = tessellate(&g);
        assert_eq!(m.vertex_count(), g.positions.len() * 2);
        assert_eq!(m.segment_count(), g.segment_count());
        for s in (0..g.spline_count()).step_by(37) {
            // The same spline alone.
            let range = g.spline_range(s);
            let single = StrandGeometry {
                space: g.space,
                starts: vec![0, range.len() as u32],
                positions: g.positions[range.clone()].to_vec(),
                thickness: g.thickness[range.clone()].to_vec(),
                t: g.t[range.clone()].to_vec(),
                splines: vec![g.splines[s]],
            };
            let alone = tessellate(&single);
            let verts = m.spline_vertices(s);
            assert_eq!(
                m.vertices[verts.start * FLOATS_PER_VERTEX..verts.end * FLOATS_PER_VERTEX],
                alone.vertices[..]
            );
            let base = verts.start as u32;
            assert!(m.indices[m.spline_indices(s)]
                .iter()
                .zip(&alone.indices)
                .all(|(a, b)| *a == *b + base));
        }
    }

    #[test]
    fn empty_and_degenerate_geometry() {
        let empty = StrandGeometry::empty(crate::generate::GeometrySpace::StrandBox);
        let m = tessellate(&empty);
        assert_eq!((m.vertex_count(), m.indices.len()), (0, 0));
        // All points on one spot: no tangent, but still valid numbers.
        let card = Card {
            id: "c".into(),
            w: 0.0,
            h: 0.0,
            ..Card::default()
        };
        let strand = Strand {
            count: 3,
            ..Strand::default()
        };
        let g = generate_strand(
            &strand,
            &StrandContext::in_card(&card, &strand),
            Quality::Preview,
        );
        let m = tessellate(&g);
        assert!(m.vertices.iter().all(|v| v.is_finite()));
    }
}
