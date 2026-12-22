//! Box geometry of cards and strands as pure functions.
//!
//! Cards live in document space (short side of the texture = 1, y down). Strands live in the
//! local space of their card, in "card-local units": origin at the card corner on the root side
//! (`u = 0, v = 0`), x across the card, y from root to tip, same scale as the document.
//!
//! Ported from the mockup: `cardToDoc`, `docToCard`, `localDelta`, `localToDocVec`, `halfExt`,
//! `aabb`, `sBox`, `setSBox`, `clampToCard`, `relock`, `groupBox` and the drag cases `edge`,
//! `gedge` and `scale`.

use serde::{Deserialize, Serialize};

use crate::model::{Card, Strand};

/// A point or vector `[x, y]`.
pub type Vec2 = [f64; 2];

/// Smallest size a box can be dragged to (document units), as in the mockup.
pub const MIN_BOX_SIZE: f64 = 0.01;

/// Normalises an angle in degrees to `[-180, 180)`.
pub fn norm_rot(r: f64) -> f64 {
    ((r + 180.0) % 360.0 + 360.0) % 360.0 - 180.0
}

/// Rounds an angle to a multiple of `step` degrees (rotation snapping, `UV-7`).
pub fn snap_angle(deg: f64, step: f64) -> f64 {
    if step > 0.0 {
        (deg / step).round() * step
    } else {
        deg
    }
}

/// Axis-aligned bounding box.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Aabb {
    pub x0: f64,
    pub y0: f64,
    pub x1: f64,
    pub y1: f64,
}

impl Aabb {
    /// An empty box that any point extends.
    pub const EMPTY: Aabb = Aabb {
        x0: f64::INFINITY,
        y0: f64::INFINITY,
        x1: f64::NEG_INFINITY,
        y1: f64::NEG_INFINITY,
    };

    pub fn from_points(points: impl IntoIterator<Item = Vec2>) -> Self {
        let mut b = Self::EMPTY;
        for p in points {
            b.add(p);
        }
        b
    }

    pub fn add(&mut self, p: Vec2) {
        self.x0 = self.x0.min(p[0]);
        self.y0 = self.y0.min(p[1]);
        self.x1 = self.x1.max(p[0]);
        self.y1 = self.y1.max(p[1]);
    }

    pub fn union(self, o: Aabb) -> Aabb {
        Aabb {
            x0: self.x0.min(o.x0),
            y0: self.y0.min(o.y0),
            x1: self.x1.max(o.x1),
            y1: self.y1.max(o.y1),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.x1 < self.x0 || self.y1 < self.y0
    }

    pub fn center(&self) -> Vec2 {
        [(self.x0 + self.x1) / 2.0, (self.y0 + self.y1) / 2.0]
    }

    pub fn width(&self) -> f64 {
        self.x1 - self.x0
    }

    pub fn height(&self) -> f64 {
        self.y1 - self.y0
    }

    pub fn intersects(&self, o: &Aabb) -> bool {
        self.x0 <= o.x1 && self.x1 >= o.x0 && self.y0 <= o.y1 && self.y1 >= o.y0
    }

    /// The box as an unrotated frame (the common frame of several cards, `UV-8`).
    pub fn to_frame(&self) -> BoxFrame {
        let c = self.center();
        BoxFrame {
            cx: c[0],
            cy: c[1],
            w: self.width(),
            h: self.height(),
            rot: 0.0,
            mirror: false,
        }
    }
}

/// One of the four edges of a box, in its local orientation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Edge {
    /// `u = 0`.
    Left,
    /// `u = 1`.
    Right,
    /// `v = 0`, the root side.
    Root,
    /// `v = 1`, the tip side.
    Tip,
}

impl Edge {
    pub const ALL: [Edge; 4] = [Edge::Left, Edge::Right, Edge::Root, Edge::Tip];

    /// Outward normal in local coordinates.
    pub fn dir(self) -> Vec2 {
        match self {
            Edge::Left => [-1.0, 0.0],
            Edge::Right => [1.0, 0.0],
            Edge::Root => [0.0, -1.0],
            Edge::Tip => [0.0, 1.0],
        }
    }

    /// `true` for the edges that change the width.
    pub fn is_lateral(self) -> bool {
        matches!(self, Edge::Left | Edge::Right)
    }
}

/// A rotated rectangle: centre, size, rotation in degrees (clockwise, y down) and an optional
/// mirroring across its width. Cards are frames in document space, strand boxes are frames in
/// card-local units.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct BoxFrame {
    pub cx: f64,
    pub cy: f64,
    pub w: f64,
    pub h: f64,
    #[serde(default)]
    pub rot: f64,
    #[serde(default)]
    pub mirror: bool,
}

impl BoxFrame {
    pub fn new(cx: f64, cy: f64, w: f64, h: f64, rot: f64) -> Self {
        Self {
            cx,
            cy,
            w,
            h,
            rot,
            mirror: false,
        }
    }

    fn cos_sin(&self) -> (f64, f64) {
        let a = self.rot.to_radians();
        (a.cos(), a.sin())
    }

    /// Box coordinates (`u`, `v` in 0–1, root at `v = 0`) → parent space.
    pub fn to_parent(&self, u: f64, v: f64) -> Vec2 {
        let mut x = (u - 0.5) * self.w;
        let y = (v - 0.5) * self.h;
        if self.mirror {
            x = -x;
        }
        let (cs, sn) = self.cos_sin();
        [self.cx + x * cs - y * sn, self.cy + x * sn + y * cs]
    }

    /// Parent space → box coordinates (`u`, `v`).
    pub fn from_parent(&self, p: Vec2) -> Vec2 {
        let [x, y] = self.delta_from_parent(p[0] - self.cx, p[1] - self.cy);
        [x / self.w + 0.5, y / self.h + 0.5]
    }

    /// A vector of the parent space in the local axes of the box (same scale).
    pub fn delta_from_parent(&self, dx: f64, dy: f64) -> Vec2 {
        let (cs, sn) = self.cos_sin();
        // Rotation by -rot.
        let mut x = dx * cs + dy * sn;
        let y = -dx * sn + dy * cs;
        if self.mirror {
            x = -x;
        }
        [x, y]
    }

    /// A vector in the local axes of the box in parent space (same scale).
    pub fn delta_to_parent(&self, x: f64, y: f64) -> Vec2 {
        let x = if self.mirror { -x } else { x };
        let (cs, sn) = self.cos_sin();
        [x * cs - y * sn, x * sn + y * cs]
    }

    /// Parent space → local units (origin at the `u = 0, v = 0` corner, scale of the parent).
    pub fn to_local_units(&self, p: Vec2) -> Vec2 {
        let [u, v] = self.from_parent(p);
        [u * self.w, v * self.h]
    }

    /// Local units → parent space.
    pub fn local_units_to_parent(&self, p: Vec2) -> Vec2 {
        self.to_parent(p[0] / self.w, p[1] / self.h)
    }

    /// Half size of the axis-aligned bounding box.
    pub fn half_extents(&self) -> Vec2 {
        let (cs, sn) = self.cos_sin();
        let (cs, sn) = (cs.abs(), sn.abs());
        [
            self.w / 2.0 * cs + self.h / 2.0 * sn,
            self.w / 2.0 * sn + self.h / 2.0 * cs,
        ]
    }

    pub fn aabb(&self) -> Aabb {
        let [hx, hy] = self.half_extents();
        Aabb {
            x0: self.cx - hx,
            y0: self.cy - hy,
            x1: self.cx + hx,
            y1: self.cy + hy,
        }
    }

    /// Corners in parent space, in the order `(0,0) (1,0) (1,1) (0,1)` of box coordinates.
    pub fn corners(&self) -> [Vec2; 4] {
        [
            self.to_parent(0.0, 0.0),
            self.to_parent(1.0, 0.0),
            self.to_parent(1.0, 1.0),
            self.to_parent(0.0, 1.0),
        ]
    }

    /// `true` if the point of the parent space lies inside the box.
    pub fn contains(&self, p: Vec2) -> bool {
        let [u, v] = self.from_parent(p);
        (0.0..=1.0).contains(&u) && (0.0..=1.0).contains(&v)
    }

    /// The edge under a point of the parent space, with a tolerance in parent units.
    /// Order of the test as in the mockup: left, right, root, tip.
    pub fn hit_edge(&self, p: Vec2, tol: f64) -> Option<Edge> {
        let [u, v] = self.from_parent(p);
        let tu = tol / self.w;
        let tv = tol / self.h;
        let in_u = u > -tu && u < 1.0 + tu;
        let in_v = v > -tv && v < 1.0 + tv;
        if in_v && u.abs() < tu {
            Some(Edge::Left)
        } else if in_v && (u - 1.0).abs() < tu {
            Some(Edge::Right)
        } else if in_u && v.abs() < tv {
            Some(Edge::Root)
        } else if in_u && (v - 1.0).abs() < tv {
            Some(Edge::Tip)
        } else {
            None
        }
    }

    /// How far a drag (vector in parent space) moves an edge along its outward normal.
    pub fn edge_drag_amount(&self, edge: Edge, delta: Vec2) -> f64 {
        let [ex, ey] = self.delta_from_parent(delta[0], delta[1]);
        let [lx, ly] = edge.dir();
        ex * lx + ey * ly
    }

    /// Moves one edge by `m` along its outward normal (Edit tool, `UV-8`). With `symmetric`
    /// the opposite edge moves the same way and the centre stays. `None` if the box would
    /// become smaller than [`MIN_BOX_SIZE`].
    pub fn resize_edge(&self, edge: Edge, m: f64, symmetric: bool) -> Option<BoxFrame> {
        let [lx, ly] = edge.dir();
        let old = if edge.is_lateral() { self.w } else { self.h };
        let size = old + if symmetric { 2.0 * m } else { m };
        if size < MIN_BOX_SIZE {
            return None;
        }
        let mut b = *self;
        if edge.is_lateral() {
            b.w = size;
        } else {
            b.h = size;
        }
        if !symmetric {
            let n = self.delta_to_parent(lx, ly);
            b.cx += n[0] * m / 2.0;
            b.cy += n[1] * m / 2.0;
        }
        Some(b)
    }

    /// Scales the box about its own centre (Scale tool on a single item).
    pub fn scaled(&self, f: f64) -> BoxFrame {
        BoxFrame {
            w: (self.w * f).max(MIN_BOX_SIZE),
            h: (self.h * f).max(MIN_BOX_SIZE),
            ..*self
        }
    }

    /// Direction of the root side as one of eight compass steps: 0 = up, 1 = up-right, 2 =
    /// right, … clockwise. Index into [`ROOT_ARROWS`].
    pub fn root_direction(&self) -> usize {
        let r = ((self.rot / 45.0).round() * 45.0 % 360.0 + 360.0) % 360.0;
        ((r / 45.0).round() as usize) % 8
    }
}

/// Arrow characters for [`BoxFrame::root_direction`] (card label, `UV-10`).
pub const ROOT_ARROWS: [&str; 8] = ["↑", "↗", "→", "↘", "↓", "↙", "←", "↖"];

impl Card {
    /// The card rectangle in document space.
    pub fn frame(&self) -> BoxFrame {
        BoxFrame {
            cx: self.cx,
            cy: self.cy,
            w: self.w,
            h: self.h,
            rot: self.rot,
            mirror: self.mirror,
        }
    }

    /// Takes position, size and rotation from a frame (not the mirror flag).
    pub fn set_frame(&mut self, f: &BoxFrame) {
        self.cx = f.cx;
        self.cy = f.cy;
        self.w = f.w;
        self.h = f.h;
        self.rot = f.rot;
    }
}

/// The box of a strand that sits directly in a card, in card-local units.
pub fn strand_box(card: &Card, strand: &Strand) -> BoxFrame {
    BoxFrame {
        cx: strand.pos * card.w,
        cy: (strand.off_v + strand.length / 2.0) * card.h,
        w: strand.spread * card.w,
        h: strand.length * card.h,
        rot: strand.rot,
        mirror: false,
    }
}

/// Writes a box in card-local units back into the card-relative fields of a strand.
pub fn set_strand_box(card: &Card, strand: &mut Strand, b: &BoxFrame) {
    strand.pos = b.cx / card.w;
    strand.spread = b.w / card.w;
    strand.length = b.h / card.h;
    strand.off_v = b.cy / card.h - strand.length / 2.0;
    strand.rot = b.rot;
}

/// Keeps a strand box (card-local units) inside its card (Border snapping, `UV-7`). A box
/// that is larger than the card is centred.
pub fn clamp_to_card(card_w: f64, card_h: f64, b: &mut BoxFrame) {
    let [hx, hy] = b.half_extents();
    b.cx = if hx * 2.0 >= card_w {
        card_w / 2.0
    } else {
        b.cx.clamp(hx, card_w - hx)
    };
    b.cy = if hy * 2.0 >= card_h {
        card_h / 2.0
    } else {
        b.cy.clamp(hy, card_h - hy)
    };
}

/// Corners of a strand box in document space.
pub fn strand_box_corners_doc(card: &Card, b: &BoxFrame) -> [Vec2; 4] {
    let frame = card.frame();
    b.corners().map(|p| frame.local_units_to_parent(p))
}

/// Bounding box of a strand box in document space.
pub fn strand_box_aabb_doc(card: &Card, b: &BoxFrame) -> Aabb {
    Aabb::from_points(strand_box_corners_doc(card, b))
}

/// Restores the locked strands of a card after the card changed (`OBJ-5`).
///
/// `old` is the card before the change. A locked strand keeps its size and its position in the
/// document; `amp_k` is adjusted so that the modifier amplitudes, which are stored in card
/// widths, stay absolute as well (otherwise the shape would change). Strands on custom
/// splines have no lock and follow the card.
pub fn relock(card: &mut Card, old: &Card) {
    let new_frame = card.frame();
    let old_frame = old.frame();
    let (w, h) = (card.w, card.h);
    for strand in card.strands.iter_mut().filter(|s| s.lock) {
        let Some(before) = old.strands.iter().find(|s| s.id == strand.id) else {
            continue;
        };
        let b = strand_box(old, before);
        let centre = new_frame.to_local_units(old_frame.local_units_to_parent([b.cx, b.cy]));
        strand.pos = centre[0] / w;
        strand.spread = b.w / w;
        strand.length = b.h / h;
        strand.off_v = centre[1] / h - strand.length / 2.0;
        strand.rot = b.rot;
        strand.amp_k = before.amp_k * old.w / w;
    }
}

/// The common frame of several boxes (their bounding box in document space).
pub fn group_box(aabbs: impl IntoIterator<Item = Aabb>) -> BoxFrame {
    aabbs.into_iter().fold(Aabb::EMPTY, Aabb::union).to_frame()
}

/// The common frame of several cards.
pub fn group_box_of_frames(frames: &[BoxFrame]) -> BoxFrame {
    group_box(frames.iter().map(BoxFrame::aabb))
}

/// Resizes several cards as one group by moving an edge of their common frame (`UV-8`).
///
/// `m` is the movement of the edge along its outward normal in document units. Positions and
/// sizes of all frames scale along that axis; rotated frames change width and length according
/// to their angle. `None` if the group would become smaller than twice [`MIN_BOX_SIZE`].
pub fn group_resize(
    group: &BoxFrame,
    edge: Edge,
    m: f64,
    symmetric: bool,
    originals: &[BoxFrame],
) -> Option<Vec<BoxFrame>> {
    let lateral = edge.is_lateral();
    let [lx, ly] = edge.dir();
    let sg = if lateral { lx } else { ly };
    let s0 = if lateral { group.w } else { group.h };
    let s1 = s0 + if symmetric { 2.0 * m } else { m };
    if s1 < 2.0 * MIN_BOX_SIZE || s0 <= 0.0 {
        return None;
    }
    let f = s1 / s0;
    let centre = if lateral { group.cx } else { group.cy };
    // The anchor stays where it is: the centre, or the opposite edge.
    let anchor = centre - if symmetric { 0.0 } else { sg * s0 / 2.0 };
    let (fx, fy) = if lateral { (f, 1.0) } else { (1.0, f) };
    Some(
        originals
            .iter()
            .map(|o| {
                let a = o.rot.to_radians();
                let mut b = *o;
                if lateral {
                    b.cx = anchor + (o.cx - anchor) * f;
                } else {
                    b.cy = anchor + (o.cy - anchor) * f;
                }
                b.w = o.w * (a.cos() * fx).hypot(a.sin() * fy);
                b.h = o.h * (a.sin() * fx).hypot(a.cos() * fy);
                b
            })
            .collect(),
    )
}

/// Scales several cards as a group about a centre, normally the centre of their common frame
/// (`UV-9`): positions and sizes scale by `f`.
pub fn group_scale(centre: Vec2, f: f64, originals: &[BoxFrame]) -> Vec<BoxFrame> {
    originals
        .iter()
        .map(|o| BoxFrame {
            cx: centre[0] + (o.cx - centre[0]) * f,
            cy: centre[1] + (o.cy - centre[1]) * f,
            w: (o.w * f).max(MIN_BOX_SIZE),
            h: (o.h * f).max(MIN_BOX_SIZE),
            ..*o
        })
        .collect()
}

/// Scale factor of a Scale drag: distance of the pointer from the centre now and at the start.
pub fn scale_factor(centre: Vec2, start: Vec2, current: Vec2) -> f64 {
    let d0 = (start[0] - centre[0])
        .hypot(start[1] - centre[1])
        .max(0.001);
    (current[0] - centre[0]).hypot(current[1] - centre[1]) / d0
}

/// Angle in degrees a Rotation drag has turned about a centre.
pub fn rotation_delta(centre: Vec2, start: Vec2, current: Vec2) -> f64 {
    let a0 = (start[1] - centre[1]).atan2(start[0] - centre[0]);
    let a1 = (current[1] - centre[1]).atan2(current[0] - centre[0]);
    (a1 - a0).to_degrees()
}

/// Limits the movement `m` of a strand-box edge so that the box stays inside its card
/// (Border snapping with the Edit tool). Only unrotated boxes are limited, as in the mockup.
pub fn limit_edge_to_card(
    card_w: f64,
    card_h: f64,
    b: &BoxFrame,
    edge: Edge,
    m: f64,
    symmetric: bool,
) -> f64 {
    if b.rot != 0.0 {
        return m;
    }
    let (before, after) = if edge.is_lateral() {
        (b.cx - b.w / 2.0, card_w - (b.cx + b.w / 2.0))
    } else {
        (b.cy - b.h / 2.0, card_h - (b.cy + b.h / 2.0))
    };
    let room = if symmetric {
        before.min(after)
    } else if matches!(edge, Edge::Right | Edge::Tip) {
        after
    } else {
        before
    };
    m.min(room.max(0.0))
}

/// Even-odd point-in-polygon test.
pub fn in_poly(p: Vec2, poly: &[Vec2]) -> bool {
    let mut inside = false;
    let n = poly.len();
    if n < 3 {
        return false;
    }
    let mut j = n - 1;
    for i in 0..n {
        let (a, b) = (poly[i], poly[j]);
        if (a[1] > p[1]) != (b[1] > p[1])
            && p[0] < (b[0] - a[0]) * (p[1] - a[1]) / (b[1] - a[1]) + a[0]
        {
            inside = !inside;
        }
        j = i;
    }
    inside
}

/// A 2D affine transform `p' = M·p + t`, column-major like a shader matrix:
/// `x' = m[0]·x + m[2]·y + m[4]`, `y' = m[1]·x + m[3]·y + m[5]`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Affine2 {
    pub m: [f64; 6],
}

impl Affine2 {
    pub const IDENTITY: Affine2 = Affine2 {
        m: [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
    };

    pub fn translation(x: f64, y: f64) -> Self {
        Self {
            m: [1.0, 0.0, 0.0, 1.0, x, y],
        }
    }

    pub fn rotation_deg(deg: f64) -> Self {
        let a = deg.to_radians();
        let (cs, sn) = (a.cos(), a.sin());
        Self {
            m: [cs, sn, -sn, cs, 0.0, 0.0],
        }
    }

    pub fn scale(x: f64, y: f64) -> Self {
        Self {
            m: [x, 0.0, 0.0, y, 0.0, 0.0],
        }
    }

    /// `self` after `first`: `(self.then_after(first))(p) = self(first(p))`.
    pub fn then_after(&self, first: &Affine2) -> Affine2 {
        let a = &self.m;
        let b = &first.m;
        Affine2 {
            m: [
                a[0] * b[0] + a[2] * b[1],
                a[1] * b[0] + a[3] * b[1],
                a[0] * b[2] + a[2] * b[3],
                a[1] * b[2] + a[3] * b[3],
                a[0] * b[4] + a[2] * b[5] + a[4],
                a[1] * b[4] + a[3] * b[5] + a[5],
            ],
        }
    }

    pub fn apply(&self, p: Vec2) -> Vec2 {
        let m = &self.m;
        [
            m[0] * p[0] + m[2] * p[1] + m[4],
            m[1] * p[0] + m[3] * p[1] + m[5],
        ]
    }

    /// Transforms a direction (no translation).
    pub fn apply_vec(&self, v: Vec2) -> Vec2 {
        let m = &self.m;
        [m[0] * v[0] + m[2] * v[1], m[1] * v[0] + m[3] * v[1]]
    }

    /// Negative for transforms that mirror (triangle winding flips).
    pub fn determinant(&self) -> f64 {
        self.m[0] * self.m[3] - self.m[2] * self.m[1]
    }

    /// The matrix as `f32` for a shader uniform (two columns and the translation).
    pub fn to_f32(&self) -> [f32; 6] {
        self.m.map(|v| v as f32)
    }
}

/// Card-local units → document space (the `cardXform` of the mockup).
pub fn card_local_to_doc(card: &Card) -> Affine2 {
    let mirror = if card.mirror { -1.0 } else { 1.0 };
    Affine2::translation(card.cx, card.cy)
        .then_after(&Affine2::rotation_deg(card.rot))
        .then_after(&Affine2::scale(mirror, 1.0))
        .then_after(&Affine2::translation(-card.w / 2.0, -card.h / 2.0))
}

/// Strand space (origin at the centre of the strand box, x across, y along) → document space.
pub fn strand_local_to_doc(card: &Card, strand: &Strand) -> Affine2 {
    let b = strand_box(card, strand);
    card_local_to_doc(card)
        .then_after(&Affine2::translation(b.cx, b.cy))
        .then_after(&Affine2::rotation_deg(b.rot))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close<const N: usize>(a: [f64; N], b: [f64; N]) -> bool {
        a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-9)
    }

    fn card(cx: f64, cy: f64, w: f64, h: f64, rot: f64, mirror: bool) -> Card {
        Card {
            id: "c".into(),
            cx,
            cy,
            w,
            h,
            rot,
            mirror,
            ..Card::default()
        }
    }

    #[test]
    fn box_coordinates_round_trip_with_rotation_and_mirror() {
        for (rot, mirror) in [(0.0, false), (-90.0, false), (37.5, true), (180.0, true)] {
            let f = BoxFrame {
                cx: 0.75,
                cy: 0.125,
                w: 0.25,
                h: 1.5,
                rot,
                mirror,
            };
            for (u, v) in [(0.0, 0.0), (1.0, 0.0), (0.3, 0.8), (1.4, -0.2)] {
                let p = f.to_parent(u, v);
                assert!(close(f.from_parent(p), [u, v]), "rot {rot} mirror {mirror}");
                let q = f.local_units_to_parent(f.to_local_units(p));
                assert!(close(p, q));
            }
            let d = f.delta_to_parent(0.3, -0.2);
            assert!(close(f.delta_from_parent(d[0], d[1]), [0.3, -0.2]));
        }
    }

    #[test]
    fn rotation_is_clockwise_with_y_down() {
        // rot -90: the root (local top) points to the left of the document, as in the sample.
        let f = BoxFrame::new(0.75, 0.125, 0.25, 1.5, -90.0);
        assert!(close(f.to_parent(0.5, 0.0), [0.0, 0.125]));
        assert!(close(f.to_parent(0.5, 1.0), [1.5, 0.125]));
        assert_eq!(ROOT_ARROWS[f.root_direction()], "←");
        assert_eq!(
            ROOT_ARROWS[BoxFrame::new(0.0, 0.0, 1.0, 1.0, 0.0).root_direction()],
            "↑"
        );
        assert_eq!(
            ROOT_ARROWS[BoxFrame::new(0.0, 0.0, 1.0, 1.0, 90.0).root_direction()],
            "→"
        );
        assert_eq!(
            ROOT_ARROWS[BoxFrame::new(0.0, 0.0, 1.0, 1.0, -135.0).root_direction()],
            "↙"
        );
        let a = f.aabb();
        assert!(
            (a.x0 - 0.0).abs() < 1e-9
                && (a.x1 - 1.5).abs() < 1e-9
                && (a.height() - 0.25).abs() < 1e-9
        );
    }

    #[test]
    fn mirror_flips_across_the_width() {
        let plain = BoxFrame::new(1.0, 1.0, 0.4, 1.0, 0.0);
        let mirrored = BoxFrame {
            mirror: true,
            ..plain
        };
        assert!(close(plain.to_parent(0.0, 0.25), [0.8, 0.75]));
        assert!(close(mirrored.to_parent(0.0, 0.25), [1.2, 0.75]));
    }

    #[test]
    fn affine_matches_frame_functions() {
        let c = card(0.9, 0.4, 0.3, 0.8, 30.0, true);
        let m = card_local_to_doc(&c);
        for p in [[0.0, 0.0], [0.3, 0.8], [0.1, 0.5]] {
            assert!(close(m.apply(p), c.frame().local_units_to_parent(p)));
        }
        assert!(m.determinant() < 0.0);
        let s = Strand {
            pos: 0.4,
            spread: 0.5,
            off_v: 0.1,
            length: 0.6,
            rot: 20.0,
            ..Strand::default()
        };
        let b = strand_box(&c, &s);
        let ms = strand_local_to_doc(&c, &s);
        // Strand space has its origin at the box centre.
        assert!(close(
            ms.apply([0.0, 0.0]),
            c.frame().local_units_to_parent([b.cx, b.cy])
        ));
        let corner = b.to_parent(1.0, 1.0);
        assert!(close(
            ms.apply([b.w / 2.0, b.h / 2.0]),
            c.frame().local_units_to_parent(corner)
        ));
    }

    #[test]
    fn strand_box_round_trip_and_clamp() {
        let c = card(0.5, 0.5, 0.25, 1.5, 0.0, false);
        let mut s = Strand {
            pos: 0.3,
            spread: 0.5,
            off_v: 0.2,
            length: 0.6,
            rot: 15.0,
            ..Strand::default()
        };
        let b = strand_box(&c, &s);
        let before = s.clone();
        set_strand_box(&c, &mut s, &b);
        assert!((s.pos - before.pos).abs() < 1e-12 && (s.off_v - before.off_v).abs() < 1e-12);
        assert!(
            (s.spread - before.spread).abs() < 1e-12 && (s.length - before.length).abs() < 1e-12
        );

        let mut b = BoxFrame::new(-1.0, 5.0, 0.1, 0.5, 0.0);
        clamp_to_card(c.w, c.h, &mut b);
        assert!(close([b.cx, b.cy], [0.05, 1.25]));
        // Larger than the card: centred.
        let mut b = BoxFrame::new(0.0, 0.0, 1.0, 4.0, 0.0);
        clamp_to_card(c.w, c.h, &mut b);
        assert!(close([b.cx, b.cy], [0.125, 0.75]));
    }

    #[test]
    fn locked_strand_keeps_size_position_and_amplitude() {
        let mut c = card(0.75, 0.625, 0.25, 1.5, -90.0, false);
        c.strands.push(Strand {
            id: "locked".into(),
            lock: true,
            pos: 0.4,
            spread: 0.7,
            off_v: 0.1,
            length: 0.8,
            amp_k: 1.0,
            ..Strand::default()
        });
        c.strands.push(Strand {
            id: "free".into(),
            lock: false,
            pos: 0.4,
            spread: 0.7,
            off_v: 0.1,
            length: 0.8,
            ..Strand::default()
        });
        let old = c.clone();
        let old_box = strand_box(&old, &old.strands[0]);
        let old_corners = strand_box_corners_doc(&old, &old_box);

        // The card becomes wider, longer and moves.
        c.w = 0.5;
        c.h = 2.0;
        c.cx = 0.9;
        relock(&mut c, &old);

        let b = strand_box(&c, &c.strands[0]);
        let corners = strand_box_corners_doc(&c, &b);
        for (a, b) in old_corners.iter().zip(corners) {
            assert!(close(*a, b), "{a:?} != {b:?}");
        }
        assert!((b.w - old_box.w).abs() < 1e-12 && (b.h - old_box.h).abs() < 1e-12);
        // Amplitudes are stored in card widths: amp_k · card width stays constant.
        assert!((c.strands[0].amp_k * c.w - old.strands[0].amp_k * old.w).abs() < 1e-12);
        // The unlocked strand keeps its relative values and therefore scales with the card.
        assert_eq!(c.strands[1], old.strands[1]);
    }

    #[test]
    fn relock_in_two_steps_equals_one_step() {
        let mut c = card(0.5, 0.5, 0.25, 1.0, 20.0, true);
        c.strands.push(Strand {
            id: "s".into(),
            lock: true,
            pos: 0.3,
            spread: 0.4,
            off_v: 0.2,
            length: 0.5,
            ..Strand::default()
        });
        let start = c.clone();
        let mut direct = c.clone();
        direct.w = 0.6;
        direct.h = 0.7;
        relock(&mut direct, &start);

        c.w = 0.4;
        relock(&mut c, &start);
        let mid = c.clone();
        c.w = 0.6;
        c.h = 0.7;
        relock(&mut c, &mid);
        let (a, b) = (&c.strands[0], &direct.strands[0]);
        for (x, y) in [
            (a.pos, b.pos),
            (a.spread, b.spread),
            (a.off_v, b.off_v),
            (a.length, b.length),
            (a.amp_k, b.amp_k),
        ] {
            assert!((x - y).abs() < 1e-12);
        }
    }

    #[test]
    fn edge_resize_moves_one_side_or_both() {
        let f = BoxFrame::new(1.0, 1.0, 0.4, 1.0, 0.0);
        let r = f.resize_edge(Edge::Right, 0.2, false).unwrap();
        assert!(close([r.cx, r.w], [1.1, 0.6]));
        assert!((r.aabb().x0 - f.aabb().x0).abs() < 1e-12, "left edge stays");
        let r = f.resize_edge(Edge::Root, 0.2, true).unwrap();
        assert!(close([r.cy, r.h], [1.0, 1.4]));
        assert!(f.resize_edge(Edge::Left, -0.395, false).is_none());

        // Rotated by 90°: the local right edge points down in the document.
        let f = BoxFrame::new(1.0, 1.0, 0.4, 1.0, 90.0);
        assert!((f.edge_drag_amount(Edge::Right, [0.0, 0.3]) - 0.3).abs() < 1e-12);
        let r = f.resize_edge(Edge::Right, 0.3, false).unwrap();
        assert!(close([r.cx, r.cy], [1.0, 1.15]));

        let f = BoxFrame::new(1.0, 1.0, 0.4, 1.0, 0.0);
        assert_eq!(f.hit_edge([0.8, 1.0], 0.01), Some(Edge::Left));
        assert_eq!(f.hit_edge([1.0, 1.505], 0.01), Some(Edge::Tip));
        assert_eq!(f.hit_edge([1.0, 1.0], 0.01), None);
    }

    #[test]
    fn group_frame_and_group_resize() {
        let a = BoxFrame::new(0.5, 0.5, 0.2, 0.6, 0.0);
        let b = BoxFrame::new(1.5, 0.5, 0.6, 0.2, 90.0); // rotated: 0.2 wide, 0.6 high in the document
        let g = group_box_of_frames(&[a, b]);
        assert!(close([g.cx, g.cy], [1.0, 0.5]) && close([g.w, g.h], [1.2, 0.6]));

        // Drag the right edge of the group by 1.2: everything doubles along x, the left edge stays.
        let out = group_resize(&g, Edge::Right, 1.2, false, &[a, b]).unwrap();
        assert!(close([out[0].cx, out[0].w, out[0].h], [0.6, 0.4, 0.6]));
        // The rotated card's document width is its local length.
        assert!(close([out[1].cx, out[1].w, out[1].h], [2.6, 0.6, 0.4]));
        let g2 = group_box_of_frames(&out);
        assert!(
            (g2.w - 2.4).abs() < 1e-9
                && (g2.aabb().x0 - g.aabb().x0).abs() < 1e-9
                && (g2.h - g.h).abs() < 1e-9
        );

        // Symmetric: the centre of the group stays.
        let out = group_resize(&g, Edge::Root, 0.3, true, &[a, b]).unwrap();
        let g3 = group_box_of_frames(&out);
        assert!(
            close([g3.cx, g3.cy], [g.cx, g.cy])
                && (g3.h - 1.2).abs() < 1e-9
                && (g3.w - g.w).abs() < 1e-9
        );

        assert!(group_resize(&g, Edge::Left, -1.19, false, &[a, b]).is_none());
    }

    #[test]
    fn group_scale_scales_positions_and_sizes() {
        let a = BoxFrame::new(0.5, 0.5, 0.2, 0.6, 10.0);
        let b = BoxFrame::new(1.5, 0.7, 0.6, 0.2, 90.0);
        let g = group_box_of_frames(&[a, b]);
        let out = group_scale([g.cx, g.cy], 0.5, &[a, b]);
        assert!(close([out[0].w, out[0].h], [0.1, 0.3]));
        assert!(close(
            [out[0].cx - g.cx, out[0].cy - g.cy],
            [(a.cx - g.cx) * 0.5, (a.cy - g.cy) * 0.5]
        ));
        assert_eq!(out[1].rot, 90.0);
        let g2 = group_box_of_frames(&out);
        assert!(close([g2.cx, g2.cy], [g.cx, g.cy]) && (g2.w - g.w * 0.5).abs() < 1e-9);
        assert!((scale_factor([0.0, 0.0], [1.0, 0.0], [0.0, 3.0]) - 3.0).abs() < 1e-12);
        assert!((rotation_delta([0.0, 0.0], [1.0, 0.0], [0.0, 1.0]) - 90.0).abs() < 1e-12);
    }

    #[test]
    fn edge_limit_keeps_strand_inside_card() {
        let b = BoxFrame::new(0.1, 0.5, 0.1, 0.4, 0.0);
        assert!((limit_edge_to_card(0.25, 1.0, &b, Edge::Right, 0.5, false) - 0.1).abs() < 1e-12);
        assert!((limit_edge_to_card(0.25, 1.0, &b, Edge::Left, 0.5, false) - 0.05).abs() < 1e-12);
        assert!((limit_edge_to_card(0.25, 1.0, &b, Edge::Right, 0.5, true) - 0.05).abs() < 1e-12);
        assert_eq!(
            limit_edge_to_card(0.25, 1.0, &b, Edge::Tip, -0.2, false),
            -0.2
        );
        let rotated = BoxFrame { rot: 10.0, ..b };
        assert_eq!(
            limit_edge_to_card(0.25, 1.0, &rotated, Edge::Right, 0.5, false),
            0.5
        );
    }

    #[test]
    fn angles_and_polygons() {
        assert_eq!(norm_rot(190.0), -170.0);
        assert_eq!(norm_rot(-180.0), -180.0);
        assert_eq!(norm_rot(180.0), -180.0);
        assert_eq!(norm_rot(-450.0), -90.0);
        assert_eq!(snap_angle(12.4, 5.0), 10.0);
        assert_eq!(snap_angle(12.6, 5.0), 15.0);
        let tri = [[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]];
        assert!(in_poly([0.2, 0.2], &tri));
        assert!(!in_poly([0.8, 0.8], &tri));
        assert!(!in_poly([0.2, 0.2], &tri[..2]));
    }
}
