//! Recovers quads from triangle pairs for meshes that come without polygon information
//! (glTF knows only triangles; an FBX may be triangulated on export), so that the mesh UVs
//! in the UV-Space show polygons instead of the triangulation (`UV-13`).
//!
//! The result goes into `Mesh::edge_flags`, the same place the FBX import fills from the
//! real polygons: whoever draws edges has one source.
//!
//! The rules are careful on purpose — a diagonal that stays visible is a blemish, a real
//! edge that disappears is wrong. Only an edge that exactly two triangles of the mesh share
//! with the same two vertices can be a diagonal (so it is also connected in the UVs: the
//! import welds corners that agree in position, normal, UV and tangent), and only if the two
//! triangles lie nearly in one plane, face the same way and lie on opposite sides of the
//! edge. Shapes are measured in UV space, where they are drawn, or in 3D where the UVs of a
//! triangle have no area. Two rules then find the diagonals:
//!
//! 1. **The edge is the longest of both triangles** by a clear margin. That is the diagonal
//!    of every quad that is roughly a rectangle, and it is unambiguous: a triangle has one
//!    longest edge, so it never ends up in two quads, and the quad is convex. Only a
//!    sliver is ruled out: no corner may be flatter than `MAX_FLAT_CORNER_DEVIATION` allows
//!    (a thin triangle lying along the longest edge of its neighbour is no half of a quad).
//! 2. **For the triangles left over** (irregular quads of an organic model, where the
//!    diagonal is shorter than a side): the two triangles form a convex quad whose corners
//!    stay within `MAX_CORNER_DEVIATION` of a right angle, each is the other's best partner
//!    by that measure, and no other neighbour of either comes close (`PARTNER_MARGIN`). A
//!    fan or a net of similar triangles offers every triangle several equally good
//!    partners and therefore keeps all its edges. Such a quad also has to sit among quads:
//!    at least `MIN_QUAD_SIDES` of its four sides are a border of the mesh or the side of
//!    another quad. The rule fills gaps in a mesh of quads; it does not pick pairs out of a
//!    mesh of triangles.
//!
//! What no rule can tell apart: two real triangles that together look like a quad. A net of
//! stretched triangles (a finely subdivided icosphere) therefore loses edges where two
//! triangles form a diamond with a clearly longest diagonal. Measured against the same
//! scenes exported as FBX with their real polygons, no real edge was hidden.

use std::collections::HashMap;

use glam::{Vec2, Vec3};

use super::Mesh;

/// The diagonal has to be this much longer than the other two edges of each triangle. A
/// regular fan has spokes of equal length and so keeps all of them; a quad as thin as
/// 20 : 1 still has a diagonal 0.12 % longer than its long side.
const LENGTH_MARGIN: f32 = 1.001;
/// Cosine of the largest angle between the normals of the two triangles (30°). Hair cards
/// bend and twist along their length; a crease of a hard-edged model has split vertices
/// and never gets here.
const MIN_NORMAL_COS: f32 = 0.866;
/// UV area below which a triangle counts as having no UVs.
const MIN_UV_AREA: f32 = 1e-12;
/// First rule: how far a corner of the quad may be from a right angle, in degrees. Wide,
/// because a quad seen at a slant in the UVs is sheared a lot; it only keeps out slivers.
const MAX_FLAT_CORNER_DEVIATION: f32 = 75.0;
/// Second rule: how far a corner of the quad may be from a right angle, in degrees.
const MAX_CORNER_DEVIATION: f32 = 40.0;
/// Second rule: every other partner of the two triangles has to be worse by this many
/// degrees.
const PARTNER_MARGIN: f32 = 10.0;
/// Second rule: how many of the four sides of the quad have to be a border of the mesh or
/// the side of another quad.
const MIN_QUAD_SIDES: usize = 3;

/// Fills `edge_flags` and `polygons` of a mesh without polygon information from its
/// triangle pairs. A mesh that already has polygon edges (any flag cleared) is left alone.
/// Returns the number of quads found.
pub fn recover_quads(mesh: &mut Mesh) -> u32 {
    let tri_count = mesh.indices.len() / 3;
    mesh.edge_flags.resize(tri_count, 0b111);
    if mesh.edge_flags.iter().any(|flags| *flags != 0b111) {
        return 0;
    }
    let diagonals = find_diagonals(mesh);
    for &(first, second) in &diagonals {
        for (tri, bit) in [first, second] {
            mesh.edge_flags[tri] &= !(1 << bit);
        }
    }
    let quads = diagonals.len() as u32;
    mesh.polygons = (tri_count as u32).saturating_sub(quads);
    quads
}

/// A triangle and the bit of one of its edges (bit 0 = v0–v1, 1 = v1–v2, 2 = v2–v0).
type TriEdge = (usize, usize);

/// The diagonals of the quads of a mesh, each as its edge in the two triangles it joins.
fn find_diagonals(mesh: &Mesh) -> Vec<(TriEdge, TriEdge)> {
    let has_uvs = mesh.uvs.len() == mesh.positions.len();
    let tri_count = mesh.indices.len() / 3;
    let corners = |tri: usize| {
        [
            mesh.indices[tri * 3] as usize,
            mesh.indices[tri * 3 + 1] as usize,
            mesh.indices[tri * 3 + 2] as usize,
        ]
    };
    let valid: Vec<bool> = (0..tri_count)
        .map(|tri| corners(tri).iter().all(|i| *i < mesh.positions.len()))
        .collect();

    // The longest edge of every triangle, if one stands out.
    let longest: Vec<Option<usize>> = (0..tri_count)
        .map(|tri| {
            if !valid[tri] {
                return None;
            }
            let lengths = edge_lengths(mesh, corners(tri), has_uvs);
            (0..3).find(|&bit| {
                (0..3)
                    .filter(|other| *other != bit)
                    .all(|other| lengths[bit] > lengths[other] * LENGTH_MARGIN)
            })
        })
        .collect();

    // Edges by their two vertices, with the triangles that use them.
    let mut by_edge: HashMap<(u32, u32), (u32, [TriEdge; 2])> = HashMap::new();
    for tri in (0..tri_count).filter(|tri| valid[*tri]) {
        let v = corners(tri);
        for bit in 0..3 {
            let (a, b) = (v[bit] as u32, v[(bit + 1) % 3] as u32);
            let entry = by_edge
                .entry((a.min(b), a.max(b)))
                .or_insert((0, [(0, 0); 2]));
            if entry.0 < 2 {
                entry.1[entry.0 as usize] = (tri, bit);
            }
            entry.0 += 1;
        }
    }
    // The triangle on the other side of every edge; `NONE` at a border and where more than
    // two triangles meet.
    const NONE: usize = usize::MAX;
    let mut across = vec![[NONE; 3]; tri_count];
    for (count, tris) in by_edge.values() {
        if *count == 2 {
            across[tris[0].0][tris[0].1] = tris[1].0;
            across[tris[1].0][tris[1].1] = tris[0].0;
        }
    }
    // Only an edge of exactly two triangles can be a diagonal. Sorted, because hash maps
    // iterate in no fixed order and the result should not depend on it.
    let mut shared: Vec<(TriEdge, TriEdge)> = by_edge
        .into_values()
        .filter(|(count, _)| *count == 2)
        .map(|(_, tris)| (tris[0], tris[1]))
        .collect();
    shared.sort_unstable();

    let mut paired = vec![false; tri_count];
    let mut diagonals = Vec::new();
    // Corner measure of every pair that could be a quad, for the second rule.
    let mut candidates: Vec<((TriEdge, TriEdge), f32)> = Vec::new();
    for (first, second) in shared {
        let Some(flat) = flat_pair(mesh, first, second, has_uvs) else {
            continue;
        };
        let deviation = corner_deviation(flat);
        // First rule: the longest edge of both.
        if longest[first.0] == Some(first.1)
            && longest[second.0] == Some(second.1)
            && deviation.is_some_and(|d| d <= MAX_FLAT_CORNER_DEVIATION)
        {
            paired[first.0] = true;
            paired[second.0] = true;
            diagonals.push((first, second));
        }
        if let Some(deviation) = deviation {
            candidates.push(((first, second), deviation));
        }
    }

    // Second rule: best and second-best partner of every triangle. All neighbours compete,
    // also those the first rule has already paired: that a neighbour would fit as well is
    // what makes a pair doubtful.
    let mut best: Vec<(f32, usize)> = vec![(f32::INFINITY, usize::MAX); tri_count];
    let mut second_best = vec![f32::INFINITY; tri_count];
    for (index, ((first, second), deviation)) in candidates.iter().enumerate() {
        for tri in [first.0, second.0] {
            if *deviation < best[tri].0 {
                second_best[tri] = best[tri].0;
                best[tri] = (*deviation, index);
            } else if *deviation < second_best[tri] {
                second_best[tri] = *deviation;
            }
        }
    }
    let mut filled: Vec<(TriEdge, TriEdge)> = Vec::new();
    for (index, ((first, second), deviation)) in candidates.iter().enumerate() {
        let clear = |tri: usize| {
            !paired[tri] && best[tri].1 == index && second_best[tri] >= deviation + PARTNER_MARGIN
        };
        if *deviation <= MAX_CORNER_DEVIATION && clear(first.0) && clear(second.0) {
            filled.push((*first, *second));
        }
    }
    // Such a quad has to sit among quads. Counted once, against everything found so far:
    // dropping one must not take its neighbours with it.
    let mut in_quad = paired;
    for (first, second) in &filled {
        in_quad[first.0] = true;
        in_quad[second.0] = true;
    }
    diagonals.extend(filled.into_iter().filter(|(first, second)| {
        let sides = [*first, *second]
            .into_iter()
            .flat_map(|(tri, diagonal)| {
                (0..3)
                    .filter(move |bit| *bit != diagonal)
                    .map(move |bit| (tri, bit))
            })
            .filter(|(tri, bit)| {
                let other = across[*tri][*bit];
                other == NONE || in_quad[other]
            })
            .count();
        sides >= MIN_QUAD_SIDES
    }));
    diagonals.sort_unstable();
    diagonals
}

/// Lengths of the edges v0–v1, v1–v2, v2–v0: in UV space, or in 3D if the triangle has no
/// area there (no UVs, or all corners on one point or line).
fn edge_lengths(mesh: &Mesh, v: [usize; 3], has_uvs: bool) -> [f32; 3] {
    if has_uvs {
        let uv = v.map(|i| mesh.uvs[i]);
        let area = (uv[1] - uv[0]).perp_dot(uv[2] - uv[0]).abs() * 0.5;
        if area > MIN_UV_AREA {
            return [
                uv[0].distance(uv[1]),
                uv[1].distance(uv[2]),
                uv[2].distance(uv[0]),
            ];
        }
    }
    let p = v.map(|i| mesh.positions[i]);
    [
        p[0].distance(p[1]),
        p[1].distance(p[2]),
        p[2].distance(p[0]),
    ]
}

/// The outline of two triangles that share an edge, flattened: one end of the edge, the
/// far corner of the first triangle, the other end, the far corner of the second. `None`
/// if the two are not nearly in one plane, do not face the same way or lie on the same side
/// of the edge.
fn flat_pair(mesh: &Mesh, first: TriEdge, second: TriEdge, has_uvs: bool) -> Option<[Vec2; 4]> {
    let tri = |(t, _): TriEdge| {
        [
            mesh.indices[t * 3] as usize,
            mesh.indices[t * 3 + 1] as usize,
            mesh.indices[t * 3 + 2] as usize,
        ]
    };
    let (a, b) = (tri(first), tri(second));
    // The shared edge and the corner opposite to it in each triangle.
    let (e0, e1) = (a[first.1], a[(first.1 + 1) % 3]);
    let (apex_a, apex_b) = (a[(first.1 + 2) % 3], b[(second.1 + 2) % 3]);
    if apex_a == apex_b {
        // The same triangle twice (front and back): no quad.
        return None;
    }

    // Nearly one plane, facing the same way.
    let normal = |t: [usize; 3]| {
        let p = t.map(|i| mesh.positions[i]);
        (p[1] - p[0]).cross(p[2] - p[0]).normalize_or_zero()
    };
    let (na, nb) = (normal(a), normal(b));
    if na == Vec3::ZERO || nb == Vec3::ZERO || na.dot(nb) < MIN_NORMAL_COS {
        return None;
    }

    // Flattened where the lengths are measured: in the UVs, or in 3D in the plane of the
    // first triangle.
    let ids = [e0, apex_a, e1, apex_b];
    let uv_area = |t: [usize; 3]| {
        let uv = t.map(|i| mesh.uvs[i]);
        (uv[1] - uv[0]).perp_dot(uv[2] - uv[0]).abs() * 0.5
    };
    let flat = if has_uvs && uv_area(a) > MIN_UV_AREA && uv_area(b) > MIN_UV_AREA {
        ids.map(|i| mesh.uvs[i])
    } else {
        let origin = mesh.positions[e0];
        let x = (mesh.positions[e1] - origin).normalize_or_zero();
        let y = na.cross(x);
        ids.map(|i| {
            let d = mesh.positions[i] - origin;
            Vec2::new(d.dot(x), d.dot(y))
        })
    };
    // The far corners lie on opposite sides of the shared edge (in the UVs two triangles
    // may be mapped on top of each other).
    let side = |p: Vec2| (flat[2] - flat[0]).perp_dot(p - flat[0]);
    (side(flat[1]) * side(flat[3]) < 0.0).then_some(flat)
}

/// How far the corners of an outline are from right angles: the largest difference in
/// degrees. `None` if the outline is not convex.
fn corner_deviation(outline: [Vec2; 4]) -> Option<f32> {
    let mut turn = 0.0f32;
    let mut worst = 0.0f32;
    for i in 0..4 {
        let (before, here, after) = (outline[(i + 3) % 4], outline[i], outline[(i + 1) % 4]);
        let (to_before, to_after) = (before - here, after - here);
        let cross = to_after.perp_dot(to_before);
        // All corners turn the same way, none is flat.
        if cross == 0.0 || (turn != 0.0 && cross.signum() != turn) {
            return None;
        }
        turn = cross.signum();
        let angle = cross.abs().atan2(to_after.dot(to_before)).to_degrees();
        worst = worst.max((angle - 90.0).abs());
    }
    Some(worst)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::MeshId;

    fn mesh(positions: Vec<Vec3>, uvs: Vec<Vec2>, indices: Vec<u32>) -> Mesh {
        let tri_count = indices.len() / 3;
        Mesh {
            id: MeshId(0),
            name: "test".to_owned(),
            normals: vec![Vec3::Z; positions.len()],
            tangents: Vec::new(),
            positions,
            uvs,
            indices,
            sections: Vec::new(),
            edge_flags: vec![0b111; tri_count],
            polygons: tri_count as u32,
        }
    }

    /// A grid of `columns` × `rows` quads, each split along one diagonal. `bend` curls the
    /// grid along its length like a hair card (radians per row); `flip` alternates the
    /// direction of the diagonal from quad to quad.
    fn grid(columns: u32, rows: u32, size: Vec2, bend: f32, flip: bool) -> Mesh {
        let mut positions = Vec::new();
        let mut uvs = Vec::new();
        for r in 0..=rows {
            for c in 0..=columns {
                let (u, v) = (c as f32 / columns as f32, r as f32 / rows as f32);
                let angle = bend * r as f32;
                // Rows stay straight; the card curls around the x axis.
                let (y, z) = if bend == 0.0 {
                    (v * size.y, 0.0)
                } else {
                    let radius = size.y / (bend * rows as f32);
                    (radius * angle.sin(), radius * (1.0 - angle.cos()))
                };
                positions.push(Vec3::new(u * size.x, y, z));
                uvs.push(Vec2::new(0.1 + u * 0.2, 0.1 + v * 0.8));
            }
        }
        let mut indices = Vec::new();
        let at = |c: u32, r: u32| r * (columns + 1) + c;
        for r in 0..rows {
            for c in 0..columns {
                let (a, b, d, e) = (at(c, r), at(c + 1, r), at(c, r + 1), at(c + 1, r + 1));
                if flip && (r + c) % 2 == 1 {
                    indices.extend([a, b, e, a, e, d]);
                } else {
                    indices.extend([a, b, d, b, e, d]);
                }
            }
        }
        mesh(positions, uvs, indices)
    }

    /// Edges that are still polygon edges, as sorted vertex pairs.
    fn polygon_edges(mesh: &Mesh) -> Vec<(u32, u32)> {
        let mut edges = Vec::new();
        for (t, tri) in mesh.indices.chunks_exact(3).enumerate() {
            for (bit, (a, b)) in [(0, 1), (1, 2), (2, 0)].into_iter().enumerate() {
                if mesh.edge_flags[t] & (1 << bit) != 0 {
                    edges.push((tri[a].min(tri[b]), tri[a].max(tri[b])));
                }
            }
        }
        edges.sort_unstable();
        edges.dedup();
        edges
    }

    /// Number of edges of a `columns` × `rows` grid of quads.
    fn grid_edge_count(columns: u32, rows: u32) -> usize {
        (columns * (rows + 1) + rows * (columns + 1)) as usize
    }

    #[test]
    fn a_strip_of_quads_loses_only_its_diagonals() {
        let mut strip = grid(1, 6, Vec2::new(0.02, 0.3), 0.0, false);
        assert_eq!(recover_quads(&mut strip), 6);
        assert_eq!(strip.polygons, 6);
        assert_eq!(polygon_edges(&strip).len(), grid_edge_count(1, 6));
        // Every triangle keeps two edges.
        assert!(strip.edge_flags.iter().all(|f| f.count_ones() == 2));
    }

    #[test]
    fn a_flat_grid_keeps_every_grid_line() {
        for flip in [false, true] {
            let mut flat = grid(5, 4, Vec2::new(1.0, 1.0), 0.0, flip);
            assert_eq!(recover_quads(&mut flat), 20, "flip {flip}");
            let edges = polygon_edges(&flat);
            assert_eq!(edges.len(), grid_edge_count(5, 4));
            // Only horizontal and vertical neighbours are left: 1 apart in a row, 6 apart
            // from row to row.
            assert!(edges.iter().all(|(a, b)| b - a == 1 || b - a == 6));
        }
    }

    #[test]
    fn a_single_triangle_and_two_separate_ones_keep_everything() {
        let p = vec![Vec3::ZERO, Vec3::X, Vec3::Y];
        let uv = vec![Vec2::ZERO, Vec2::X, Vec2::Y];
        let mut single = mesh(p.clone(), uv.clone(), vec![0, 1, 2]);
        assert_eq!(recover_quads(&mut single), 0);
        assert_eq!(single.edge_flags, [0b111]);
        assert_eq!(single.polygons, 1);

        // Two triangles that only touch in the positions (own vertices, a UV seam): the
        // edge is not shared by index, so it stays.
        let positions = vec![
            Vec3::ZERO,
            Vec3::X,
            Vec3::Y,
            Vec3::X,
            Vec3::new(1.0, 1.0, 0.0),
            Vec3::Y,
        ];
        let uvs = vec![
            Vec2::ZERO,
            Vec2::X,
            Vec2::Y,
            Vec2::new(2.0, 0.0),
            Vec2::new(2.0, 1.0),
            Vec2::new(3.0, 1.0),
        ];
        let mut seam = mesh(positions, uvs, vec![0, 1, 2, 3, 4, 5]);
        assert_eq!(recover_quads(&mut seam), 0);
        assert_eq!(seam.edge_flags, [0b111, 0b111]);
    }

    #[test]
    fn a_fan_keeps_all_its_spokes() {
        for segments in [5u32, 6, 8, 16] {
            let mut positions = vec![Vec3::ZERO];
            let mut uvs = vec![Vec2::splat(0.5)];
            for i in 0..segments {
                let angle = i as f32 / segments as f32 * std::f32::consts::TAU;
                let rim = Vec2::new(angle.cos(), angle.sin());
                positions.push(rim.extend(0.0));
                uvs.push(Vec2::splat(0.5) + rim * 0.4);
            }
            let indices = (0..segments)
                .flat_map(|i| [0, 1 + i, 1 + (i + 1) % segments])
                .collect();
            let mut fan = mesh(positions, uvs, indices);
            assert_eq!(recover_quads(&mut fan), 0, "{segments} segments");
            assert!(fan.edge_flags.iter().all(|f| *f == 0b111));
        }
    }

    /// A hair card that curls along its length: the quads are bent from row to row, the
    /// two triangles of one quad still lie in a plane.
    #[test]
    fn a_bent_hair_card_shows_quads() {
        let mut card = grid(2, 8, Vec2::new(0.03, 0.4), 0.3, false);
        assert_eq!(recover_quads(&mut card), 16);
        assert_eq!(polygon_edges(&card).len(), grid_edge_count(2, 8));
        // Twisted as well (every row turned a little further about the length axis).
        let mut twisted = grid(2, 8, Vec2::new(0.03, 0.4), 0.2, false);
        for (i, p) in twisted.positions.iter_mut().enumerate() {
            let row = (i / 3) as f32;
            let (sin, cos) = (row * 0.12).sin_cos();
            let x = p.x - 0.015;
            *p = Vec3::new(0.015 + x * cos, p.y, p.z + x * sin);
        }
        assert_eq!(recover_quads(&mut twisted), 16);
    }

    #[test]
    fn a_sharp_fold_and_triangles_overlapping_in_the_uvs_are_not_quads() {
        // Two triangles folded by 90° along their longest edge.
        let positions = vec![
            Vec3::ZERO,
            Vec3::new(1.0, 1.0, 0.0),
            Vec3::new(0.0, 1.0, 0.0),
            Vec3::new(1.0, 0.0, 1.0),
        ];
        let uvs = vec![Vec2::ZERO, Vec2::ONE, Vec2::Y, Vec2::X];
        let mut fold = mesh(positions, uvs, vec![0, 1, 2, 0, 3, 1]);
        assert_eq!(recover_quads(&mut fold), 0);

        // A flat quad in 3D whose two halves are mapped onto the same place of the texture
        // (a mirrored layout): in the UV-Space the two triangles lie on top of each other.
        let positions = vec![Vec3::ZERO, Vec3::X, Vec3::Y, Vec3::new(1.0, 1.0, 0.0)];
        // The triangles 0-3-2 and 0-1-3 share the edge 0-3; vertex 1 is mapped onto the
        // same side of it as vertex 2.
        let uvs = vec![
            Vec2::new(0.0, 0.0),
            Vec2::new(0.02, 0.29),
            Vec2::new(0.0, 0.3),
            Vec2::new(0.3, 0.3),
        ];
        let mut mirrored = mesh(positions, uvs, vec![0, 3, 2, 0, 1, 3]);
        assert_eq!(recover_quads(&mut mirrored), 0);
        assert!(mirrored.edge_flags.iter().all(|f| *f == 0b111));
    }

    #[test]
    fn thin_quads_are_found_and_no_uvs_means_measuring_in_3d() {
        // 20 : 1, as a single long hair card has it.
        let mut thin = grid(1, 1, Vec2::new(0.05, 1.0), 0.0, false);
        thin.uvs = vec![
            Vec2::new(0.0, 0.0),
            Vec2::new(0.05, 0.0),
            Vec2::new(0.0, 1.0),
            Vec2::new(0.05, 1.0),
        ];
        assert_eq!(recover_quads(&mut thin), 1);

        // All UVs on one point: the lengths come from the positions.
        let mut blank = grid(3, 3, Vec2::new(1.0, 1.0), 0.0, false);
        blank.uvs = vec![Vec2::ZERO; blank.positions.len()];
        assert_eq!(recover_quads(&mut blank), 9);
        // No UVs at all.
        let mut none = grid(3, 3, Vec2::new(1.0, 1.0), 0.0, false);
        none.uvs.clear();
        assert_eq!(recover_quads(&mut none), 9);
    }

    /// The sample scene comes from a glTF file, which knows only triangles: its hair cards
    /// are strips of quads and have to appear as such.
    #[test]
    fn the_hair_cards_of_the_sample_scene_are_all_quads() {
        let path =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../samples/HeadHair.glb");
        let scene = crate::scene::import::import_file(&path).expect("the sample scene loads");
        let hair: Vec<&Mesh> = scene
            .meshes
            .iter()
            .filter(|mesh| mesh.name.starts_with("Hair_"))
            .collect();
        assert_eq!(hair.len(), 4);
        for mesh in hair {
            assert!(
                mesh.edge_flags.iter().all(|f| f.count_ones() == 2),
                "{}: every triangle is half of a quad",
                mesh.name
            );
            assert_eq!(mesh.polygons * 2, mesh.tri_count(), "{}", mesh.name);
        }
        // The head is a sphere of quads with triangles at the poles; most of it is quads.
        let head = &scene.meshes[0];
        assert!(head.polygons < head.tri_count() * 6 / 10, "{}", head.name);
    }

    /// An icosahedron, each face split `level` times, pushed out to the unit sphere.
    fn icosphere(level: u32) -> Mesh {
        let t = (1.0 + 5.0f32.sqrt()) / 2.0;
        let mut positions: Vec<Vec3> = [
            (-1.0, t, 0.0),
            (1.0, t, 0.0),
            (-1.0, -t, 0.0),
            (1.0, -t, 0.0),
            (0.0, -1.0, t),
            (0.0, 1.0, t),
            (0.0, -1.0, -t),
            (0.0, 1.0, -t),
            (t, 0.0, -1.0),
            (t, 0.0, 1.0),
            (-t, 0.0, -1.0),
            (-t, 0.0, 1.0),
        ]
        .into_iter()
        .map(|(x, y, z)| Vec3::new(x, y, z).normalize())
        .collect();
        let mut faces: Vec<[u32; 3]> = vec![
            [0, 11, 5],
            [0, 5, 1],
            [0, 1, 7],
            [0, 7, 10],
            [0, 10, 11],
            [1, 5, 9],
            [5, 11, 4],
            [11, 10, 2],
            [10, 7, 6],
            [7, 1, 8],
            [3, 9, 4],
            [3, 4, 2],
            [3, 2, 6],
            [3, 6, 8],
            [3, 8, 9],
            [4, 9, 5],
            [2, 4, 11],
            [6, 2, 10],
            [8, 6, 7],
            [9, 8, 1],
        ];
        for _ in 0..level {
            let mut midpoints: HashMap<(u32, u32), u32> = HashMap::new();
            let mut next = Vec::with_capacity(faces.len() * 4);
            for [a, b, c] in faces {
                let mut mid = |x: u32, y: u32| {
                    *midpoints.entry((x.min(y), x.max(y))).or_insert_with(|| {
                        let p = (positions[x as usize] + positions[y as usize]).normalize();
                        positions.push(p);
                        positions.len() as u32 - 1
                    })
                };
                let (ab, bc, ca) = (mid(a, b), mid(b, c), mid(c, a));
                next.extend([[a, ab, ca], [b, bc, ab], [c, ca, bc], [ab, bc, ca]]);
            }
            faces = next;
        }
        let indices = faces.into_iter().flatten().collect();
        mesh(positions, Vec::new(), indices)
    }

    /// Real triangle meshes without a longest edge to go by.
    #[test]
    fn an_icosahedron_and_its_first_subdivision_keep_everything() {
        for level in 0..2 {
            let mut sphere = icosphere(level);
            assert_eq!(recover_quads(&mut sphere), 0, "level {level}");
            assert!(sphere.edge_flags.iter().all(|f| *f == 0b111));
        }
    }

    /// A ring of quads between two circles, each split along the diagonal that is shorter
    /// than the outer side: the first rule finds nothing, the second finds every quad.
    fn ring(cells: u32) -> Mesh {
        let mut positions = Vec::new();
        let mut uvs = Vec::new();
        for i in 0..cells {
            let angle = i as f32 / cells as f32 * std::f32::consts::TAU;
            let direction = Vec2::new(angle.cos(), angle.sin());
            for radius in [1.0, 1.3] {
                positions.push((direction * radius).extend(0.0));
                uvs.push(Vec2::splat(0.5) + direction * radius * 0.3);
            }
        }
        let mut indices = Vec::new();
        for i in 0..cells {
            let (inner, outer) = (i * 2, i * 2 + 1);
            let (next_inner, next_outer) = ((i + 1) % cells * 2, (i + 1) % cells * 2 + 1);
            indices.extend([inner, outer, next_outer, inner, next_outer, next_inner]);
        }
        mesh(positions, uvs, indices)
    }

    #[test]
    fn irregular_quads_among_quads_are_found_by_their_corners() {
        let mut twelve = ring(12);
        // The diagonal is not the longest edge of the outer triangle.
        let lengths = edge_lengths(&twelve, [0, 1, 3], true);
        assert!(
            lengths[1] > lengths[2],
            "outer side {} > diagonal {}",
            lengths[1],
            lengths[2]
        );
        assert_eq!(recover_quads(&mut twelve), 12);
        assert!(twelve.edge_flags.iter().all(|f| f.count_ones() == 2));
        // 12 inner, 12 outer and 12 radial edges are left.
        assert_eq!(polygon_edges(&twelve).len(), 36);
    }

    #[test]
    fn an_irregular_fan_keeps_all_its_spokes() {
        // Six triangles around a centre with unequal angles: every triangle has two
        // partners that fit about equally well.
        let angles = [50.0f32, 70.0, 45.0, 75.0, 55.0, 65.0];
        let mut positions = vec![Vec3::ZERO];
        let mut uvs = vec![Vec2::splat(0.5)];
        let mut at = 0.0f32;
        for step in angles {
            let rim = Vec2::new(at.to_radians().cos(), at.to_radians().sin());
            positions.push(rim.extend(0.0));
            uvs.push(Vec2::splat(0.5) + rim * 0.4);
            at += step;
        }
        let indices = (0..6u32)
            .flat_map(|i| [0, 1 + i, 1 + (i + 1) % 6])
            .collect();
        let mut fan = mesh(positions, uvs, indices);
        assert_eq!(recover_quads(&mut fan), 0);
        assert!(fan.edge_flags.iter().all(|f| *f == 0b111));
    }

    #[test]
    fn the_second_rule_only_fills_gaps_among_quads() {
        // One cell of the ring: alone it has four borders and is a quad.
        let cell = ring(12);
        let corners: Vec<Vec3> = cell.positions[..4].to_vec();
        let uv = |p: &Vec3| Vec2::splat(0.5) + p.truncate() * 0.3;
        let alone = |positions: Vec<Vec3>, indices: Vec<u32>| {
            let uvs = positions.iter().map(uv).collect();
            mesh(positions, uvs, indices)
        };
        let mut single = alone(corners.clone(), vec![0, 1, 3, 0, 3, 2]);
        assert_eq!(recover_quads(&mut single), 1);

        // The same cell with a flat triangle on each side: no border, no quad next to it.
        // The flat triangles are no partners (a corner of nearly 180°), so only the
        // neighbourhood speaks against the pair.
        let mut positions = corners;
        let centre = positions.iter().copied().sum::<Vec3>() / 4.0;
        let sides = [(0usize, 1usize), (1, 3), (3, 2), (2, 0)];
        let mut indices = vec![0, 1, 3, 0, 3, 2];
        for (a, b) in sides {
            let middle = (positions[a] + positions[b]) / 2.0;
            positions.push(middle + (middle - centre).normalize() * 0.01);
            // Wound against the cell's own triangle on that side.
            indices.extend([b as u32, a as u32, positions.len() as u32 - 1]);
        }
        let mut hemmed = alone(positions, indices);
        assert_eq!(recover_quads(&mut hemmed), 0);
        assert!(hemmed.edge_flags.iter().all(|f| *f == 0b111));
    }

    #[test]
    fn real_polygon_information_is_left_alone() {
        let mut quads = grid(2, 2, Vec2::ONE, 0.0, false);
        // As the FBX import marks one diagonal by itself.
        quads.edge_flags[0] = 0b101;
        let before = quads.edge_flags.clone();
        assert_eq!(recover_quads(&mut quads), 0);
        assert_eq!(quads.edge_flags, before);
    }

    #[test]
    fn an_edge_of_three_triangles_is_never_a_diagonal() {
        // A quad with a third triangle standing on its diagonal (a fin).
        let positions = vec![
            Vec3::ZERO,
            Vec3::X,
            Vec3::Y,
            Vec3::new(1.0, 1.0, 0.0),
            Vec3::new(0.5, 0.5, 0.2),
        ];
        let uvs = vec![
            Vec2::ZERO,
            Vec2::X,
            Vec2::Y,
            Vec2::ONE,
            Vec2::new(0.5, 0.52),
        ];
        let mut fin = mesh(positions, uvs, vec![0, 1, 2, 1, 3, 2, 1, 2, 4]);
        assert_eq!(recover_quads(&mut fin), 0);
        assert!(fin.edge_flags.iter().all(|f| *f == 0b111));
    }
}
