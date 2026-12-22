//! UV islands and snap candidates of the meshes selected in the mesh outliner (`UV-7`
//! "UV", `OBJ-3` "Fit to mesh UV island").
//!
//! `fhs-render` hands out the meshes as vertex and index buffers; the two things the core
//! asks for are derived here:
//!
//! - **Snap candidates**: the corners of every island rectangle, plus every boundary edge
//!   of the UV layout that runs along a document axis. Inner edges of an island are no
//!   candidates, otherwise a card would catch on every subdivision of a hair card.
//! - **Islands**: connected parts of the UV layout, each as the smallest enclosing
//!   rectangle in document units (so a rotated island gives a rotated card).
//!
//! The root side of an island is a guess, because a mesh file does not say where a hair
//! card starts: the long side is the length; the end that lies higher in 3D (Y up) is the
//! root; if the height says nothing, the root is the top (or left) end in the UV layout.

use std::collections::HashMap;
use std::sync::Arc;

use fhs_core::geom::Vec2;
use fhs_core::snap::IslandQuad;
use fhs_render::scene::analysis::mesh_slots;
use fhs_render::scene::{MaterialId, Mesh, MeshId, Scene};
use fhs_render::view::SceneView;

/// UVs are welded on this grid: vertices that were split for normals or tangents but share
/// a UV position count as one.
const WELD_STEPS: f64 = 65_536.0;
/// A boundary edge counts as axis-parallel below this slope.
const AXIS_SLOPE: f64 = 1e-3;
/// Correlation between position along the island and height in 3D above which the height
/// decides the root side.
const HEIGHT_CORRELATION: f64 = 0.25;

/// What the UV editor needs from the selected meshes, in document units.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MeshUvData {
    /// Candidates for `fhs_core::snap::SnapTargets`. A point with one coordinate that is
    /// not finite only offers the other one.
    pub snap_points: Vec<Vec2>,
    /// Island rectangles: root-left, root-right, tip-right, tip-left.
    pub islands: Vec<IslandQuad>,
}

struct Dsu(Vec<u32>);

impl Dsu {
    fn find(&mut self, mut i: u32) -> u32 {
        while self.0[i as usize] != i {
            let parent = self.0[i as usize];
            self.0[i as usize] = self.0[parent as usize];
            i = parent;
        }
        i
    }

    fn union(&mut self, a: u32, b: u32) {
        let (a, b) = (self.find(a), self.find(b));
        if a != b {
            self.0[a as usize] = b;
        }
    }
}

/// Convex hull (monotone chain), counter-clockwise in a y-up reading; the orientation does
/// not matter to the caller.
fn convex_hull(mut points: Vec<Vec2>) -> Vec<Vec2> {
    points.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
    points.dedup();
    if points.len() < 3 {
        return points;
    }
    let cross =
        |o: Vec2, a: Vec2, b: Vec2| (a[0] - o[0]) * (b[1] - o[1]) - (a[1] - o[1]) * (b[0] - o[0]);
    let mut hull: Vec<Vec2> = Vec::with_capacity(points.len() * 2);
    for pass in 0..2 {
        let start = hull.len();
        let iter: Box<dyn Iterator<Item = &Vec2>> = if pass == 0 {
            Box::new(points.iter())
        } else {
            Box::new(points.iter().rev())
        };
        for &p in iter {
            while hull.len() >= start + 2
                && cross(hull[hull.len() - 2], hull[hull.len() - 1], p) <= 0.0
            {
                hull.pop();
            }
            hull.push(p);
        }
        hull.pop();
    }
    hull
}

/// Smallest enclosing rectangle of a convex hull: centre, unit axis and the half sizes
/// along that axis and across it. A rectangle along the document axes wins unless a
/// rotated one is clearly smaller, so that upright islands give cards with rotation 0.
fn min_area_rect(hull: &[Vec2]) -> Option<(Vec2, Vec2, f64, f64)> {
    if hull.len() < 3 {
        return None;
    }
    let measure = |axis: Vec2| {
        let normal = [-axis[1], axis[0]];
        let (mut a0, mut a1, mut n0, mut n1) = (
            f64::INFINITY,
            f64::NEG_INFINITY,
            f64::INFINITY,
            f64::NEG_INFINITY,
        );
        for p in hull {
            let a = p[0] * axis[0] + p[1] * axis[1];
            let n = p[0] * normal[0] + p[1] * normal[1];
            (a0, a1, n0, n1) = (a0.min(a), a1.max(a), n0.min(n), n1.max(n));
        }
        let (ca, cn) = ((a0 + a1) / 2.0, (n0 + n1) / 2.0);
        let centre = [axis[0] * ca + normal[0] * cn, axis[1] * ca + normal[1] * cn];
        (centre, axis, (a1 - a0) / 2.0, (n1 - n0) / 2.0)
    };
    let area = |r: &(Vec2, Vec2, f64, f64)| r.2 * r.3;
    let mut best = measure([1.0, 0.0]);
    for i in 0..hull.len() {
        let (a, b) = (hull[i], hull[(i + 1) % hull.len()]);
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let len = dx.hypot(dy);
        if len < 1e-12 {
            continue;
        }
        let candidate = measure([dx / len, dy / len]);
        if area(&candidate) < area(&best) * 0.999 {
            best = candidate;
        }
    }
    (best.2 > 1e-9 && best.3 > 1e-9).then_some(best)
}

/// The card rectangle for an island. `points` are its UV positions in document units,
/// `heights` the matching heights in 3D.
fn island_quad(points: &[Vec2], heights: &[f32]) -> Option<IslandQuad> {
    let (centre, axis, half_a, half_n) = min_area_rect(&convex_hull(points.to_vec()))?;
    // The long side is the length of the card (root → tip).
    let (mut along, half_len, half_width) = if half_a >= half_n {
        (axis, half_a, half_n)
    } else {
        ([-axis[1], axis[0]], half_n, half_a)
    };
    // Default: the root is the top end, for a lying island the left end.
    if along[1] < -1e-9 || (along[1].abs() <= 1e-9 && along[0] < 0.0) {
        along = [-along[0], -along[1]];
    }
    // Height in 3D against position along the island: hair hangs down from its root.
    let n = points.len() as f64;
    let mean_h = heights.iter().map(|h| f64::from(*h)).sum::<f64>() / n;
    let (mut cov, mut var_s, mut var_h) = (0.0, 0.0, 0.0);
    for (p, h) in points.iter().zip(heights) {
        let s = (p[0] - centre[0]) * along[0] + (p[1] - centre[1]) * along[1];
        let dh = f64::from(*h) - mean_h;
        cov += s * dh;
        var_s += s * s;
        var_h += dh * dh;
    }
    if var_s > 0.0 && var_h > 0.0 && cov / (var_s * var_h).sqrt() > HEIGHT_CORRELATION {
        // The far end lies higher: that one is the root.
        along = [-along[0], -along[1]];
    }
    // Across the card: a quarter turn against the length, so that (across, along) has the
    // handedness of the document axes (x right, y down).
    let across = [along[1], -along[0]];
    let corner = |u: f64, v: f64| {
        [
            centre[0] + across[0] * half_width * u + along[0] * half_len * v,
            centre[1] + across[1] * half_width * u + along[1] * half_len * v,
        ]
    };
    Some([
        corner(-1.0, -1.0),
        corner(1.0, -1.0),
        corner(1.0, 1.0),
        corner(-1.0, 1.0),
    ])
}

/// A mesh, or the part of it that belongs to some of its material slots.
pub struct MeshPart<'a> {
    pub mesh: &'a Mesh,
    /// Triangle ranges (in triangles) that count; `None` is the whole mesh.
    pub triangles: Option<Vec<std::ops::Range<usize>>>,
}

impl<'a> From<&'a Mesh> for MeshPart<'a> {
    fn from(mesh: &'a Mesh) -> Self {
        Self {
            mesh,
            triangles: None,
        }
    }
}

/// Islands and snap candidates of whole meshes, in document units (`uv * doc_size`).
pub fn compute(meshes: &[&Mesh], doc_size: Vec2) -> MeshUvData {
    let parts: Vec<MeshPart<'_>> = meshes.iter().map(|mesh| MeshPart::from(*mesh)).collect();
    compute_parts(&parts, doc_size)
}

/// Islands and snap candidates of meshes or of some of their material slots (`MAT-4`, A3),
/// in document units (`uv * doc_size`). Vertices no counted triangle uses are left out, so
/// a slot that is not shown contributes neither islands nor snap candidates.
pub fn compute_parts(parts: &[MeshPart<'_>], doc_size: Vec2) -> MeshUvData {
    let mut data = MeshUvData::default();
    for part in parts {
        let mesh = part.mesh;
        if mesh.uvs.len() != mesh.positions.len() || mesh.uvs.is_empty() {
            continue;
        }
        let triangle_count = mesh.indices.len() / 3;
        let ranges: Vec<std::ops::Range<usize>> = match &part.triangles {
            Some(ranges) => ranges
                .iter()
                .map(|range| range.start.min(triangle_count)..range.end.min(triangle_count))
                .collect(),
            None => std::iter::once(0..triangle_count).collect(),
        };
        // The vertices the counted triangles use.
        let mut used = vec![part.triangles.is_none(); mesh.uvs.len()];
        if part.triangles.is_some() {
            for t in ranges.iter().cloned().flatten() {
                for index in &mesh.indices[t * 3..t * 3 + 3] {
                    if let Some(flag) = used.get_mut(*index as usize) {
                        *flag = true;
                    }
                }
            }
        }
        // Weld by UV position.
        let mut welded: HashMap<(i64, i64), u32> = HashMap::new();
        let mut points: Vec<Vec2> = Vec::new();
        let mut heights: Vec<f32> = Vec::new();
        // `u32::MAX` marks a vertex that is not used.
        let ids: Vec<u32> = mesh
            .uvs
            .iter()
            .zip(&mesh.positions)
            .zip(&used)
            .map(|((uv, position), used)| {
                if !used {
                    return u32::MAX;
                }
                let key = (
                    (f64::from(uv.x) * WELD_STEPS).round() as i64,
                    (f64::from(uv.y) * WELD_STEPS).round() as i64,
                );
                *welded.entry(key).or_insert_with(|| {
                    points.push([f64::from(uv.x) * doc_size[0], f64::from(uv.y) * doc_size[1]]);
                    heights.push(position.y);
                    (points.len() - 1) as u32
                })
            })
            .collect();
        let mut dsu = Dsu((0..points.len() as u32).collect());
        let mut edges: HashMap<(u32, u32), u32> = HashMap::new();
        for t in ranges.iter().cloned().flatten() {
            let tri = &mesh.indices[t * 3..t * 3 + 3];
            let Some(corners) = tri
                .iter()
                .map(|i| ids.get(*i as usize).copied().filter(|id| *id != u32::MAX))
                .collect::<Option<Vec<u32>>>()
            else {
                continue;
            };
            for k in 0..3 {
                let (a, b) = (corners[k], corners[(k + 1) % 3]);
                if a == b {
                    continue;
                }
                dsu.union(a, b);
                *edges.entry((a.min(b), a.max(b))).or_insert(0) += 1;
            }
        }
        // Boundary edges along a document axis.
        for (&(a, b), &count) in &edges {
            if count != 1 {
                continue;
            }
            let (p, q) = (points[a as usize], points[b as usize]);
            let (dx, dy) = ((q[0] - p[0]).abs(), (q[1] - p[1]).abs());
            if dx <= dy * AXIS_SLOPE {
                data.snap_points.push([p[0], f64::NAN]);
            } else if dy <= dx * AXIS_SLOPE {
                data.snap_points.push([f64::NAN, p[1]]);
            }
        }
        // Islands.
        let mut groups: HashMap<u32, (Vec<Vec2>, Vec<f32>)> = HashMap::new();
        for i in 0..points.len() as u32 {
            let root = dsu.find(i);
            let entry = groups.entry(root).or_default();
            entry.0.push(points[i as usize]);
            entry.1.push(heights[i as usize]);
        }
        let mut roots: Vec<u32> = groups.keys().copied().collect();
        // A stable order: results must not depend on the hash map.
        roots.sort_unstable();
        for root in roots {
            let (island_points, island_heights) = &groups[&root];
            if let Some(quad) = island_quad(island_points, island_heights) {
                data.snap_points.extend(quad);
                data.islands.push(quad);
            }
        }
    }
    data
}

/// The part of a mesh that is left without the hidden slots; `None` if nothing is.
pub fn shown_part<'a>(mesh: &'a Mesh, hidden: &[(MeshId, MaterialId)]) -> Option<MeshPart<'a>> {
    if !hidden.iter().any(|(id, _)| *id == mesh.id) {
        return Some(MeshPart::from(mesh));
    }
    let triangles: Vec<std::ops::Range<usize>> = mesh_slots(mesh)
        .into_iter()
        .filter(|(material, _)| !hidden.contains(&(mesh.id, *material)))
        .flat_map(|(_, ranges)| ranges)
        .collect();
    (!triangles.is_empty()).then_some(MeshPart {
        mesh,
        triangles: Some(triangles),
    })
}

#[derive(PartialEq)]
struct Key {
    scene: usize,
    selection: Vec<u32>,
    doc_size: [u64; 2],
    hidden: Vec<(u32, u32)>,
}

/// Keeps the result for the current scene, mesh selection, document size and hidden slots.
#[derive(Default)]
pub struct MeshUvCache {
    key: Option<Key>,
    data: Arc<MeshUvData>,
}

impl MeshUvCache {
    /// Islands and snap candidates of the selected meshes. Empty without a scene, without a
    /// selection or with the mesh UVs switched off (as in the mockup).
    ///
    /// `hidden` lists the material slots that do not belong into the picture: the slots of
    /// hair meshes that show another material ID than the active one (`MAT-4`, A3).
    pub fn get(
        &mut self,
        scene_view: Option<&SceneView>,
        show_mesh_uvs: bool,
        doc_size: Vec2,
        hidden: &[(MeshId, MaterialId)],
    ) -> Arc<MeshUvData> {
        let scene: Option<Arc<Scene>> = scene_view
            .filter(|_| show_mesh_uvs)
            .and_then(SceneView::scene_arc);
        let (Some(scene), Some(view)) = (scene, scene_view) else {
            self.key = None;
            self.data = Arc::default();
            return Arc::clone(&self.data);
        };
        let key = Key {
            scene: Arc::as_ptr(&scene) as usize,
            selection: view.selection.iter().map(|id| id.0).collect(),
            doc_size: [doc_size[0].to_bits(), doc_size[1].to_bits()],
            hidden: hidden.iter().map(|(mesh, slot)| (mesh.0, slot.0)).collect(),
        };
        if self.key.as_ref() != Some(&key) {
            let parts: Vec<MeshPart<'_>> = view
                .selection
                .iter()
                .filter_map(|id| scene.mesh(id))
                .filter_map(|mesh| shown_part(mesh, hidden))
                .collect();
            self.data = Arc::new(compute_parts(&parts, doc_size));
            self.key = Some(key);
        }
        Arc::clone(&self.data)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use fhs_core::snap::island_frame;
    use fhs_render::scene::MeshId;
    use glam::{Vec2 as GVec2, Vec3};

    /// A strip of quads: `columns` × `rows`, UVs in the given rectangle, hanging down in 3D
    /// from `top` (the first UV row) to `bottom`.
    fn strip(uv_min: [f32; 2], uv_max: [f32; 2], rows: u32, top: f32, bottom: f32) -> Mesh {
        let mut positions = Vec::new();
        let mut uvs = Vec::new();
        let mut indices = Vec::new();
        for r in 0..=rows {
            let f = r as f32 / rows as f32;
            for c in 0..2 {
                positions.push(Vec3::new(c as f32, top + (bottom - top) * f, 0.0));
                uvs.push(GVec2::new(
                    if c == 0 { uv_min[0] } else { uv_max[0] },
                    uv_min[1] + (uv_max[1] - uv_min[1]) * f,
                ));
            }
        }
        for r in 0..rows {
            let i = r * 2;
            indices.extend([i, i + 1, i + 2, i + 1, i + 3, i + 2]);
        }
        Mesh {
            id: MeshId(0),
            name: "strip".to_owned(),
            normals: vec![Vec3::Z; positions.len()],
            tangents: Vec::new(),
            positions,
            uvs,
            indices,
            sections: Vec::new(),
            edge_flags: Vec::new(),
            polygons: rows,
        }
    }

    #[test]
    fn an_upright_island_gives_an_unrotated_card_with_the_root_on_top() {
        let mesh = strip([0.1, 0.2], [0.2, 0.9], 4, 1.0, 0.0);
        let data = compute(&[&mesh], [2.0, 1.0]);
        assert_eq!(data.islands.len(), 1);
        let frame = island_frame(&data.islands[0]);
        assert!((frame.cx - 0.3).abs() < 1e-6 && (frame.cy - 0.55).abs() < 1e-6);
        assert!((frame.w - 0.2).abs() < 1e-6 && (frame.h - 0.7).abs() < 1e-6);
        assert_eq!(frame.rot, 0.0);
        // Root-left is the top left corner.
        assert!((data.islands[0][0][0] - 0.2).abs() < 1e-6);
        assert!((data.islands[0][0][1] - 0.2).abs() < 1e-6);
    }

    #[test]
    fn the_higher_end_in_3d_is_the_root() {
        // Same layout, but the mesh hangs the other way round: the last UV row is on top.
        let mesh = strip([0.1, 0.2], [0.2, 0.9], 4, 0.0, 1.0);
        let data = compute(&[&mesh], [2.0, 1.0]);
        let frame = island_frame(&data.islands[0]);
        assert_eq!(frame.rot.abs(), 180.0);
        assert!(
            (data.islands[0][0][1] - 0.9).abs() < 1e-6,
            "root at the bottom"
        );
    }

    #[test]
    fn a_lying_island_has_its_length_along_the_long_side() {
        // Flat in 3D: the height says nothing, the root is the left end.
        let mesh = strip([0.1, 0.1], [0.9, 0.2], 1, 0.0, 0.0);
        let data = compute(&[&mesh], [1.0, 1.0]);
        let frame = island_frame(&data.islands[0]);
        assert!((frame.h - 0.8).abs() < 1e-6 && (frame.w - 0.1).abs() < 1e-6);
        assert_eq!(frame.rot, -90.0);
        assert!(
            (data.islands[0][0][0] - 0.1).abs() < 1e-6,
            "root on the left"
        );
    }

    #[test]
    fn inner_rows_are_no_snap_candidates() {
        let mesh = strip([0.25, 0.0], [0.5, 1.0], 4, 1.0, 0.0);
        let data = compute(&[&mesh], [1.0, 1.0]);
        let ys: Vec<f64> = data
            .snap_points
            .iter()
            .map(|p| p[1])
            .filter(|y| y.is_finite())
            .collect();
        assert!(!ys.is_empty());
        assert!(
            ys.iter().all(|y| y.abs() < 1e-6 || (y - 1.0).abs() < 1e-6),
            "{ys:?}"
        );
        let xs: Vec<f64> = data
            .snap_points
            .iter()
            .map(|p| p[0])
            .filter(|x| x.is_finite())
            .collect();
        assert!(xs.iter().any(|x| (x - 0.25).abs() < 1e-6));
        assert!(xs.iter().any(|x| (x - 0.5).abs() < 1e-6));
    }

    #[test]
    fn separate_islands_are_found_and_meshes_without_uvs_are_skipped() {
        let mut two = strip([0.0, 0.0], [0.1, 0.5], 2, 1.0, 0.0);
        let other = strip([0.5, 0.5], [0.6, 1.0], 2, 1.0, 0.0);
        let offset = two.positions.len() as u32;
        two.positions.extend(&other.positions);
        two.normals.extend(&other.normals);
        two.uvs.extend(&other.uvs);
        two.indices.extend(other.indices.iter().map(|i| i + offset));
        let mut no_uvs = strip([0.0, 0.0], [1.0, 1.0], 1, 1.0, 0.0);
        no_uvs.uvs.clear();
        let data = compute(&[&two, &no_uvs], [1.0, 1.0]);
        assert_eq!(data.islands.len(), 2);
    }

    /// A3: of a mesh with two material slots only the islands of the slots that are not
    /// hidden count; a mesh whose slots are all hidden gives nothing.
    #[test]
    fn hidden_material_slots_leave_their_islands_out() {
        use fhs_render::scene::MeshSection;
        let mut two = strip([0.0, 0.0], [0.1, 0.5], 2, 1.0, 0.0);
        let other = strip([0.5, 0.5], [0.6, 1.0], 2, 1.0, 0.0);
        let offset = two.positions.len() as u32;
        let first = two.indices.len() as u32;
        two.positions.extend(&other.positions);
        two.normals.extend(&other.normals);
        two.uvs.extend(&other.uvs);
        two.indices.extend(other.indices.iter().map(|i| i + offset));
        two.sections = vec![
            MeshSection {
                material: MaterialId(1),
                first_index: 0,
                index_count: first,
            },
            MeshSection {
                material: MaterialId(2),
                first_index: first,
                index_count: other.indices.len() as u32,
            },
        ];
        let islands = |hidden: &[(MeshId, MaterialId)]| {
            shown_part(&two, hidden).map(|part| compute_parts(&[part], [1.0, 1.0]).islands)
        };

        // Nothing hidden, or only slots of another mesh: the whole mesh.
        assert_eq!(islands(&[]).expect("shown").len(), 2);
        let elsewhere = [(MeshId(7), MaterialId(1))];
        assert!(shown_part(&two, &elsewhere)
            .expect("shown")
            .triangles
            .is_none());

        // One slot hidden: only the island of the other one, and it is the right one.
        let second = islands(&[(MeshId(0), MaterialId(1))]).expect("one slot is left");
        assert_eq!(second.len(), 1);
        assert!(second[0].iter().all(|p| p[0] > 0.4 && p[1] > 0.4));
        let first_only = islands(&[(MeshId(0), MaterialId(2))]).expect("one slot is left");
        assert_eq!(first_only.len(), 1);
        assert!(first_only[0].iter().all(|p| p[0] < 0.2 && p[1] < 0.6));

        // Both hidden: the mesh shows no UVs at all.
        assert!(islands(&[(MeshId(0), MaterialId(1)), (MeshId(0), MaterialId(2))]).is_none());
    }

    #[test]
    fn a_rotated_island_gives_a_rotated_rectangle() {
        // A 0.6 × 0.2 rectangle turned by 30°.
        let (cs, sn) = (30f64.to_radians().cos(), 30f64.to_radians().sin());
        let points: Vec<Vec2> = [[-0.3, -0.1], [0.3, -0.1], [0.3, 0.1], [-0.3, 0.1]]
            .iter()
            .map(|p: &[f64; 2]| [0.5 + p[0] * cs - p[1] * sn, 0.5 + p[0] * sn + p[1] * cs])
            .collect();
        let quad = island_quad(&points, &[0.0; 4]).expect("rectangle");
        let frame = island_frame(&quad);
        assert!((frame.w - 0.2).abs() < 1e-9 && (frame.h - 0.6).abs() < 1e-9);
        assert_eq!(frame.rot, -60.0);
    }
}
