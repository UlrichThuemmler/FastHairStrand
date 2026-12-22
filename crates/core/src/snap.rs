//! Snapping (`UV-7`) and mesh UV islands (`OBJ-3`) as pure functions.
//!
//! Cards snap to the document border and to the UV edges of the selected meshes. The core does
//! not read meshes: the caller passes the UV points (already in document units). Ported from
//! `snapVal` and the snapping parts of the drag cases `move`, `edge` and `gedge`, plus
//! `fitIsland`.

use crate::geom::{BoxFrame, Edge, Vec2};

/// A snap line to display while dragging.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Guide {
    /// Vertical line at this x.
    X(f64),
    /// Horizontal line at this y.
    Y(f64),
}

/// The coordinates a card edge can snap to.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct SnapTargets {
    xs: Vec<f64>,
    ys: Vec<f64>,
}

impl SnapTargets {
    /// `border`: the document size if Border snapping is on. `uv_points`: vertices of the UV
    /// edges of the selected meshes in document units if UV snapping is on, otherwise empty.
    pub fn new(border: Option<[f64; 2]>, uv_points: &[Vec2]) -> Self {
        let mut xs: Vec<f64> = uv_points
            .iter()
            .map(|p| p[0])
            .filter(|v| v.is_finite())
            .collect();
        let mut ys: Vec<f64> = uv_points
            .iter()
            .map(|p| p[1])
            .filter(|v| v.is_finite())
            .collect();
        if let Some([w, h]) = border {
            xs.extend([0.0, w]);
            ys.extend([0.0, h]);
        }
        // Sorted, so that large meshes can be searched by bisection.
        for list in [&mut xs, &mut ys] {
            list.sort_by(f64::total_cmp);
            list.dedup();
        }
        Self { xs, ys }
    }

    pub fn is_empty(&self) -> bool {
        self.xs.is_empty() && self.ys.is_empty()
    }

    /// The x coordinate closest to `x` within `tol`.
    pub fn snap_x(&self, x: f64, tol: f64) -> Option<f64> {
        nearest(&self.xs, x, tol)
    }

    pub fn snap_y(&self, y: f64, tol: f64) -> Option<f64> {
        nearest(&self.ys, y, tol)
    }
}

fn nearest(sorted: &[f64], v: f64, tol: f64) -> Option<f64> {
    let i = sorted.partition_point(|&c| c < v);
    let mut best: Option<f64> = None;
    for &c in sorted[i.saturating_sub(1)..].iter().take(2) {
        let d = (c - v).abs();
        if d < tol && best.is_none_or(|b| d < (b - v).abs()) {
            best = Some(c);
        }
    }
    best
}

/// Snaps a card that is being moved by `delta`: its bounding box edges catch on the targets.
/// Returns the corrected delta and the guides to show.
pub fn snap_card_move(
    orig: &BoxFrame,
    delta: Vec2,
    targets: &SnapTargets,
    tol: f64,
) -> (Vec2, Vec<Guide>) {
    let [hx, hy] = orig.half_extents();
    let (cx, cy) = (orig.cx + delta[0], orig.cy + delta[1]);
    let mut sx: Option<(f64, f64)> = None;
    let mut sy: Option<(f64, f64)> = None;
    for sg in [-1.0, 1.0] {
        if let Some(vx) = targets.snap_x(cx + sg * hx, tol) {
            let centre = vx - sg * hx;
            if sx.is_none_or(|(c, _)| (centre - cx).abs() < (c - cx).abs()) {
                sx = Some((centre, vx));
            }
        }
        if let Some(vy) = targets.snap_y(cy + sg * hy, tol) {
            let centre = vy - sg * hy;
            if sy.is_none_or(|(c, _)| (centre - cy).abs() < (c - cy).abs()) {
                sy = Some((centre, vy));
            }
        }
    }
    // An axis that does not snap keeps its delta exactly (no rounding through the centre).
    let mut out = delta;
    let mut guides = Vec::new();
    if let Some((c, g)) = sx {
        out[0] = c - orig.cx;
        guides.push(Guide::X(g));
    }
    if let Some((c, g)) = sy {
        out[1] = c - orig.cy;
        guides.push(Guide::Y(g));
    }
    (out, guides)
}

/// Snaps the edge of a card that is being dragged by `m` along its outward normal. Only edges
/// that are parallel to a document axis snap. Returns the corrected `m`.
pub fn snap_card_edge(
    orig: &BoxFrame,
    edge: Edge,
    m: f64,
    targets: &SnapTargets,
    tol: f64,
) -> (f64, Option<Guide>) {
    let [lx, ly] = edge.dir();
    let n = orig.delta_to_parent(lx, ly);
    let half = if edge.is_lateral() {
        orig.w / 2.0
    } else {
        orig.h / 2.0
    };
    let mid = [orig.cx + n[0] * half, orig.cy + n[1] * half];
    if n[0].abs() > 0.999 {
        if let Some(vx) = targets.snap_x(mid[0] + n[0] * m, tol) {
            return ((vx - mid[0]) / n[0], Some(Guide::X(vx)));
        }
    } else if n[1].abs() > 0.999 {
        if let Some(vy) = targets.snap_y(mid[1] + n[1] * m, tol) {
            return ((vy - mid[1]) / n[1], Some(Guide::Y(vy)));
        }
    }
    (m, None)
}

/// Snaps an edge of the common frame of several cards (the frame is never rotated).
pub fn snap_group_edge(
    group: &BoxFrame,
    edge: Edge,
    m: f64,
    targets: &SnapTargets,
    tol: f64,
) -> (f64, Option<Guide>) {
    snap_card_edge(
        &BoxFrame {
            rot: 0.0,
            mirror: false,
            ..*group
        },
        edge,
        m,
        targets,
        tol,
    )
}

/// A UV island as an oriented rectangle: the corners `(0,0) (1,0) (1,1) (0,1)` of the card
/// that would cover it, in document units (root side first).
pub type IslandQuad = [Vec2; 4];

/// The card frame that covers an island exactly. The rotation is rounded to whole degrees
/// like in the mockup.
pub fn island_frame(q: &IslandQuad) -> BoxFrame {
    BoxFrame {
        cx: (q[0][0] + q[2][0]) / 2.0,
        cy: (q[0][1] + q[2][1]) / 2.0,
        w: (q[1][0] - q[0][0]).hypot(q[1][1] - q[0][1]),
        h: (q[3][0] - q[0][0]).hypot(q[3][1] - q[0][1]),
        rot: (q[1][1] - q[0][1])
            .atan2(q[1][0] - q[0][0])
            .to_degrees()
            .round(),
        mirror: false,
    }
}

/// Index of the island whose centre is closest to a point.
pub fn nearest_island(p: Vec2, islands: &[IslandQuad]) -> Option<usize> {
    islands
        .iter()
        .enumerate()
        .map(|(i, q)| {
            let (cx, cy) = ((q[0][0] + q[2][0]) / 2.0, (q[0][1] + q[2][1]) / 2.0);
            (i, (cx - p[0]).hypot(cy - p[1]))
        })
        .filter(|(_, d)| d.is_finite())
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(i, _)| i)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn targets() -> SnapTargets {
        SnapTargets::new(Some([2.0, 1.0]), &[[0.5, 0.25], [1.25, 0.75]])
    }

    #[test]
    fn nearest_target_within_tolerance() {
        let t = targets();
        assert_eq!(t.snap_x(0.01, 0.02), Some(0.0));
        assert_eq!(t.snap_x(0.03, 0.02), None);
        assert_eq!(t.snap_x(1.26, 0.02), Some(1.25));
        assert_eq!(t.snap_x(2.5, 1.0), Some(2.0));
        assert_eq!(t.snap_y(0.26, 0.02), Some(0.25));
        // Between two candidates the closer one wins.
        assert_eq!(t.snap_y(0.6, 1.0), Some(0.75));
        assert_eq!(t.snap_y(0.4, 1.0), Some(0.25));
        assert!(SnapTargets::new(None, &[]).is_empty());
        assert_eq!(SnapTargets::new(None, &[]).snap_x(0.0, 1.0), None);
    }

    #[test]
    fn moving_card_catches_border_and_uv_edges() {
        let t = targets();
        let card = BoxFrame::new(1.0, 0.5, 0.25, 0.6, 0.0);
        // Left edge lands 0.004 beside the UV edge at x = 0.5; top edge 0.006 above y = 0.25.
        let (d, guides) = snap_card_move(&card, [-0.379, 0.044], &t, 0.01);
        assert!((card.cx + d[0] - 0.125 - 0.5).abs() < 1e-12);
        assert!((card.cy + d[1] - 0.3 - 0.25).abs() < 1e-12);
        assert_eq!(guides, vec![Guide::X(0.5), Guide::Y(0.25)]);
        // Nothing near: delta unchanged, no guides.
        let (d, guides) = snap_card_move(&card, [0.1, 0.0], &t, 0.01);
        assert_eq!((d, guides.len()), ([0.1, 0.0], 0));
        // A rotated card snaps with its bounding box: rot 90 → 0.6 wide.
        let rotated = BoxFrame::new(1.0, 0.5, 0.25, 0.6, 90.0);
        let (d, guides) = snap_card_move(&rotated, [0.695, 0.0], &t, 0.01);
        assert!((rotated.cx + d[0] + 0.3 - 2.0).abs() < 1e-9);
        assert_eq!(guides, vec![Guide::X(2.0)]);
    }

    #[test]
    fn dragged_edges_snap_along_their_normal() {
        let t = targets();
        let card = BoxFrame::new(1.0, 0.5, 0.25, 0.6, 0.0);
        // Right edge at 1.125; dragging it by 0.12 lands near the UV edge at 1.25.
        let (m, g) = snap_card_edge(&card, Edge::Right, 0.12, &t, 0.01);
        assert!((m - 0.125).abs() < 1e-12);
        assert_eq!(g, Some(Guide::X(1.25)));
        // Tip edge at 0.8 towards the document border at 1.0.
        let (m, g) = snap_card_edge(&card, Edge::Tip, 0.195, &t, 0.01);
        assert!((m - 0.2).abs() < 1e-12);
        assert_eq!(g, Some(Guide::Y(1.0)));
        // Rotated by -90° the root edge points left: it snaps in x.
        let rotated = BoxFrame::new(1.0, 0.5, 0.25, 0.6, -90.0);
        let (m, g) = snap_card_edge(&rotated, Edge::Root, 0.195, &t, 0.01);
        assert!((m - 0.2).abs() < 1e-9);
        assert_eq!(g, Some(Guide::X(0.5)));
        // Edges at an odd angle do not snap.
        let skew = BoxFrame::new(1.0, 0.5, 0.25, 0.6, 30.0);
        assert_eq!(
            snap_card_edge(&skew, Edge::Right, 0.12, &t, 0.5),
            (0.12, None)
        );
        let group = BoxFrame::new(1.0, 0.5, 1.0, 0.5, 0.0);
        let (m, g) = snap_group_edge(&group, Edge::Left, 0.495, &t, 0.01);
        assert!((m - 0.5).abs() < 1e-12);
        assert_eq!(g, Some(Guide::X(0.0)));
    }

    #[test]
    fn island_frames() {
        // Islands of the mockup's example mesh, same parametrisation as cards.
        let long = BoxFrame::new(0.75, 0.375, 0.25, 1.5, -90.0);
        let short = BoxFrame::new(1.625, 0.3, 0.25, 0.6, 0.0);
        let islands = [long.corners(), short.corners()];
        let f = island_frame(&islands[0]);
        assert!((f.cx - 0.75).abs() < 1e-9 && (f.cy - 0.375).abs() < 1e-9);
        assert!((f.w - 0.25).abs() < 1e-9 && (f.h - 1.5).abs() < 1e-9);
        assert_eq!(f.rot, -90.0);
        assert_eq!(island_frame(&islands[1]), short);
        assert_eq!(nearest_island([1.5, 0.5], &islands), Some(1));
        assert_eq!(nearest_island([0.2, 0.9], &islands), Some(0));
        assert_eq!(nearest_island([0.0, 0.0], &[]), None);
    }
}
