//! CustomSpline geometry: Bezier sampling with arc length, editing of points and tangents.
//!
//! Points are stored in card units 0–1 (`SplinePoint`). All geometry here works in card-local
//! units (x across, y along the card, scale of the document), so a spline in a 0.25 × 1.5 card
//! has the proportions seen on screen. Ported from the mockup: `sampleSpline`, `splAt`,
//! `splNearest`, `splInsert`, `splAuto`, `splAppend`, `splStrandOutline` and the drag cases
//! `sh`, `stan`, `sxf`.

use crate::geom::Vec2;
use crate::model::{SplinePoint, Strand};

/// Samples per Bezier segment. Fixed, so that the arc-length parametrisation (and with it the
/// shape of the strands on the spline) does not depend on the display quality.
pub const SAMPLES_PER_SEGMENT: usize = 24;

/// Segments of the outline of a strand on a spline.
const OUTLINE_STEPS: usize = 32;

/// A position on the curve with its unit tangent.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CurvePoint {
    pub x: f64,
    pub y: f64,
    pub tx: f64,
    pub ty: f64,
}

impl CurvePoint {
    /// The point `lateral` units to the side of the curve. Positive is the side that lies at
    /// larger `u` for a spline running down the card.
    pub fn offset(&self, lateral: f64) -> Vec2 {
        [self.x + self.ty * lateral, self.y - self.tx * lateral]
    }
}

/// Result of [`SplineSamples::nearest`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Nearest {
    /// Distance from the query point, in card-local units.
    pub distance: f64,
    /// Fraction of the arc length, 0–1.
    pub arc: f64,
    /// Bezier segment (index of its first point).
    pub seg: usize,
    /// Bezier parameter within that segment, 0–1.
    pub t: f64,
}

/// A custom spline sampled into a polyline with cumulative arc length.
///
/// The polyline measures the arc length and answers hit tests. [`SplineSamples::at`] does not
/// return points of the polyline but of the Bezier curve itself, so a strand on the spline is
/// as smooth as the curve however finely it is segmented.
#[derive(Debug, Clone, PartialEq)]
pub struct SplineSamples {
    pub x: Vec<f64>,
    pub y: Vec<f64>,
    /// Bezier segment each sample belongs to.
    pub seg: Vec<u32>,
    /// Bezier parameter of each sample within its segment.
    pub st: Vec<f64>,
    /// Arc length from the first sample.
    pub len: Vec<f64>,
    /// Total arc length in card-local units (never zero).
    pub total: f64,
    /// Control points of every Bezier piece in card-local units: start, its out handle, the
    /// in handle of the end, end. Empty for a degenerate spline (fewer than two points).
    pieces: Vec<[Vec2; 4]>,
}

impl SplineSamples {
    /// Samples the curve through `pts` in a card of the given size.
    ///
    /// A spline needs two points; with fewer the result is a degenerate curve at the single
    /// point (or the card origin), so that callers never index out of bounds.
    pub fn new(card_w: f64, card_h: f64, pts: &[SplinePoint]) -> Self {
        let n = SAMPLES_PER_SEGMENT;
        let mut s = SplineSamples {
            x: Vec::with_capacity(pts.len().max(2) * n),
            y: Vec::new(),
            seg: Vec::new(),
            st: Vec::new(),
            len: Vec::new(),
            total: 0.0,
            pieces: Vec::new(),
        };
        if pts.len() < 2 {
            let (x, y) = pts
                .first()
                .map_or((0.0, 0.0), |p| (p.u * card_w, p.v * card_h));
            s.x = vec![x, x];
            s.y = vec![y, y];
            s.seg = vec![0, 0];
            s.st = vec![0.0, 1.0];
        } else {
            for i in 0..pts.len() - 1 {
                s.pieces
                    .push(control_points(card_w, card_h, &pts[i], &pts[i + 1]));
                // The first sample of every later segment is the last one of the segment before.
                for j in usize::from(i > 0)..=n {
                    let t = j as f64 / n as f64;
                    let p = bezier_point(card_w, card_h, &pts[i], &pts[i + 1], t);
                    s.x.push(p[0]);
                    s.y.push(p[1]);
                    s.seg.push(i as u32);
                    s.st.push(t);
                }
            }
        }
        s.len.push(0.0);
        for i in 1..s.x.len() {
            let d = (s.x[i] - s.x[i - 1]).hypot(s.y[i] - s.y[i - 1]);
            s.len.push(s.len[i - 1] + d);
        }
        let total = s.len[s.len.len() - 1];
        s.total = if total > 0.0 && total.is_finite() {
            total
        } else {
            1e-6
        };
        s
    }

    /// Number of Bezier pieces (one less than the points of the spline, at least one).
    pub fn pieces(&self) -> usize {
        self.pieces.len().max(1)
    }

    /// Position and tangent at a fraction of the arc length, on the Bezier curve itself.
    /// Outside 0–1 the curve continues straight along its end tangent, so strands may start
    /// before or end after the spline.
    ///
    /// The arc length is the one of the sample polyline: between two samples the Bezier
    /// parameter runs evenly. The mockup returns the point on the polyline and the direction
    /// of its segment instead; with 24 samples per piece the two differ by a fraction of a
    /// pixel in position, but the direction of the polyline jumps at every sample, which
    /// shows as steps in the hairs that run beside the curve (a deliberate difference).
    pub fn at(&self, arc: f64) -> CurvePoint {
        let n = self.x.len();
        let d = arc * self.total;
        if d <= 0.0 || d >= self.total || self.pieces.is_empty() {
            let before = d <= 0.0;
            let i = if before { 0 } else { n - 2 };
            let chord = unit(self.x[i + 1] - self.x[i], self.y[i + 1] - self.y[i]);
            let (tx, ty) = match self.pieces.as_slice() {
                [] => chord,
                [first, ..] if before => bezier_tangent(first, 0.0, chord),
                [.., last] => bezier_tangent(last, 1.0, chord),
            };
            let e = if before { d } else { d - self.total };
            let k = if before { 0 } else { n - 1 };
            return CurvePoint {
                x: self.x[k] + tx * e,
                y: self.y[k] + ty * e,
                tx,
                ty,
            };
        }
        let (mut lo, mut hi) = (0, n - 1);
        while hi - lo > 1 {
            let m = (lo + hi) / 2;
            if self.len[m] <= d {
                lo = m;
            } else {
                hi = m;
            }
        }
        let f = (d - self.len[lo]) / (self.len[hi] - self.len[lo]).max(1e-9);
        // At a piece border the earlier sample has parameter 1 of the piece before.
        let t0 = if self.seg[lo] == self.seg[hi] {
            self.st[lo]
        } else {
            0.0
        };
        let piece = &self.pieces[self.seg[hi] as usize];
        let t = t0 + (self.st[hi] - t0) * f;
        let p = bezier(piece, t);
        let chord = unit(self.x[hi] - self.x[lo], self.y[hi] - self.y[lo]);
        let (tx, ty) = bezier_tangent(piece, t, chord);
        CurvePoint {
            x: p[0],
            y: p[1],
            tx,
            ty,
        }
    }

    /// The point of the curve closest to `p` (card-local units).
    pub fn nearest(&self, p: Vec2) -> Nearest {
        let (mut best_d, mut bi, mut bf) = (f64::INFINITY, 0usize, 0.0f64);
        for i in 0..self.x.len() - 1 {
            let (ax, ay) = (self.x[i], self.y[i]);
            let (dx, dy) = (self.x[i + 1] - ax, self.y[i + 1] - ay);
            let l2 = dx * dx + dy * dy;
            let l2 = if l2 > 0.0 { l2 } else { 1e-12 };
            let f = (((p[0] - ax) * dx + (p[1] - ay) * dy) / l2).clamp(0.0, 1.0);
            let d = (p[0] - ax - dx * f).hypot(p[1] - ay - dy * f);
            if d < best_d {
                best_d = d;
                bi = i;
                bf = f;
            }
        }
        // At a segment border the earlier sample has parameter 1 of the segment before.
        let t0 = if self.seg[bi] == self.seg[bi + 1] {
            self.st[bi]
        } else {
            0.0
        };
        Nearest {
            distance: best_d,
            arc: (self.len[bi] + (self.len[bi + 1] - self.len[bi]) * bf) / self.total,
            seg: self.seg[bi + 1] as usize,
            t: t0 + (self.st[bi + 1] - t0) * bf,
        }
    }

    /// Outline of a strand that follows this spline, as a closed polygon in card-local units
    /// (left side root → tip, then right side tip → root).
    pub fn strand_outline(&self, card_w: f64, strand: &Strand) -> Vec<Vec2> {
        let o = (strand.pos - 0.5) * card_w;
        let h = strand.spread * card_w / 2.0;
        let mut left = Vec::with_capacity(2 * (OUTLINE_STEPS + 1));
        let mut right = Vec::with_capacity(OUTLINE_STEPS + 1);
        for i in 0..=OUTLINE_STEPS {
            let q = self.at(strand.off_v + strand.length * i as f64 / OUTLINE_STEPS as f64);
            left.push(q.offset(o - h));
            right.push(q.offset(o + h));
        }
        left.extend(right.into_iter().rev());
        left
    }
}

/// Control points of the Bezier piece between two spline points, in card-local units.
fn control_points(card_w: f64, card_h: f64, a: &SplinePoint, b: &SplinePoint) -> [Vec2; 4] {
    let (x0, y0) = (a.u * card_w, a.v * card_h);
    let (x3, y3) = (b.u * card_w, b.v * card_h);
    [
        [x0, y0],
        [x0 + a.ou * card_w, y0 + a.ov * card_h],
        [x3 + b.iu * card_w, y3 + b.iv * card_h],
        [x3, y3],
    ]
}

fn bezier(c: &[Vec2; 4], t: f64) -> Vec2 {
    let m = 1.0 - t;
    let (w0, w1, w2, w3) = (m * m * m, 3.0 * m * m * t, 3.0 * m * t * t, t * t * t);
    [
        w0 * c[0][0] + w1 * c[1][0] + w2 * c[2][0] + w3 * c[3][0],
        w0 * c[0][1] + w1 * c[1][1] + w2 * c[2][1] + w3 * c[3][1],
    ]
}

/// Unit tangent of a Bezier piece. Where the derivative vanishes (a handle of length zero at
/// an end) the direction of the sample polyline is used.
fn bezier_tangent(c: &[Vec2; 4], t: f64, fallback: (f64, f64)) -> (f64, f64) {
    let m = 1.0 - t;
    let (w0, w1, w2) = (3.0 * m * m, 6.0 * m * t, 3.0 * t * t);
    let d =
        |k: usize| w0 * (c[1][k] - c[0][k]) + w1 * (c[2][k] - c[1][k]) + w2 * (c[3][k] - c[2][k]);
    let (dx, dy) = (d(0), d(1));
    let l = dx.hypot(dy);
    // Relative to the size of the piece, so that a tiny card behaves like a large one.
    let size = (c[3][0] - c[0][0]).hypot(c[3][1] - c[0][1])
        + (c[1][0] - c[0][0]).hypot(c[1][1] - c[0][1])
        + (c[3][0] - c[2][0]).hypot(c[3][1] - c[2][1]);
    if l.is_finite() && l > size * 1e-6 && l > 0.0 {
        (dx / l, dy / l)
    } else {
        fallback
    }
}

/// Point of the Bezier segment between two spline points at parameter `t`, in card-local
/// units.
pub fn bezier_point(card_w: f64, card_h: f64, a: &SplinePoint, b: &SplinePoint, t: f64) -> Vec2 {
    bezier(&control_points(card_w, card_h, a, b), t)
}

fn unit(x: f64, y: f64) -> (f64, f64) {
    let l = x.hypot(y);
    if l > 0.0 {
        (x / l, y / l)
    } else {
        (x, y)
    }
}

fn lerp(a: Vec2, b: Vec2, t: f64) -> Vec2 {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]
}

/// Inserts a point into segment `seg` at Bezier parameter `t` without changing the shape of
/// the curve (de Casteljau split). Returns the index of the new point, or `None` if `seg` is
/// not a segment of the spline.
pub fn insert_point(
    card_w: f64,
    card_h: f64,
    pts: &mut Vec<SplinePoint>,
    seg: usize,
    t: f64,
) -> Option<usize> {
    if seg + 1 >= pts.len() {
        return None;
    }
    let t = t.clamp(0.0, 1.0);
    let (a, b) = (&pts[seg], &pts[seg + 1]);
    let p0 = [a.u * card_w, a.v * card_h];
    let p1 = [p0[0] + a.ou * card_w, p0[1] + a.ov * card_h];
    let p3 = [b.u * card_w, b.v * card_h];
    let p2 = [p3[0] + b.iu * card_w, p3[1] + b.iv * card_h];
    let (q0, q1, q2) = (lerp(p0, p1, t), lerp(p1, p2, t), lerp(p2, p3, t));
    let (r0, r1) = (lerp(q0, q1, t), lerp(q1, q2, t));
    let m = lerp(r0, r1, t);
    pts[seg].ou = (q0[0] - p0[0]) / card_w;
    pts[seg].ov = (q0[1] - p0[1]) / card_h;
    pts[seg + 1].iu = (q2[0] - p3[0]) / card_w;
    pts[seg + 1].iv = (q2[1] - p3[1]) / card_h;
    let new = SplinePoint::new(
        m[0] / card_w,
        m[1] / card_h,
        (r0[0] - m[0]) / card_w,
        (r0[1] - m[1]) / card_h,
        (r1[0] - m[0]) / card_w,
        (r1[1] - m[1]) / card_h,
    );
    pts.insert(seg + 1, new);
    Some(seg + 1)
}

/// Smooth tangents for the given points: each handle is a sixth of the distance between the
/// neighbours (a third at the ends). The first point has no incoming, the last no outgoing
/// handle. Indices outside the spline are ignored.
pub fn auto_tangents(pts: &mut [SplinePoint], indices: &[usize]) {
    let n = pts.len();
    for &i in indices {
        if i >= n {
            continue;
        }
        let a = &pts[i.saturating_sub(1)];
        let b = &pts[(i + 1).min(n - 1)];
        let k = if i == 0 || i == n - 1 { 3.0 } else { 6.0 };
        let (tu, tv) = ((b.u - a.u) / k, (b.v - a.v) / k);
        let q = &mut pts[i];
        (q.ou, q.ov) = if i < n - 1 { (tu, tv) } else { (0.0, 0.0) };
        (q.iu, q.iv) = if i > 0 { (-tu, -tv) } else { (0.0, 0.0) };
        q.corner = false;
    }
}

/// Smooth tangents for all points.
pub fn auto_tangents_all(pts: &mut [SplinePoint]) {
    let all: Vec<usize> = (0..pts.len()).collect();
    auto_tangents(pts, &all);
}

/// Appends a point at the tip (Ctrl+click) and smooths the last two points. `u`, `v` in card
/// units. Returns the index of the new point.
pub fn append_point(pts: &mut Vec<SplinePoint>, u: f64, v: f64) -> usize {
    pts.push(SplinePoint::new(u, v, 0.0, 0.0, 0.0, 0.0));
    let n = pts.len();
    auto_tangents(pts, &[n.saturating_sub(2), n - 1]);
    n - 1
}

/// Swaps root and tip: reverses the points and exchanges their handles.
pub fn reverse(pts: &mut [SplinePoint]) {
    pts.reverse();
    for q in pts {
        std::mem::swap(&mut q.iu, &mut q.ou);
        std::mem::swap(&mut q.iv, &mut q.ov);
    }
}

/// Puts all points on the straight line from the first to the last point, evenly spaced, with
/// smooth tangents.
pub fn straighten(pts: &mut [SplinePoint]) {
    let n = pts.len();
    if n < 2 {
        return;
    }
    let (au, av) = (pts[0].u, pts[0].v);
    let (bu, bv) = (pts[n - 1].u, pts[n - 1].v);
    for (i, q) in pts.iter_mut().enumerate() {
        let f = i as f64 / (n - 1) as f64;
        q.u = au + (bu - au) * f;
        q.v = av + (bv - av) * f;
    }
    auto_tangents_all(pts);
}

/// Which tangent handle of a point.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Handle {
    /// Towards the root.
    In,
    /// Towards the tip.
    Out,
}

/// Result of dragging a tangent handle (`OBJ-8`).
///
/// `orig` is the point at the start of the drag, `delta` the drag in card-local units.
/// The handle rotates and scales; with `rotate_only` (Shift) it keeps its length; with
/// `break_tangent` (Alt) the point becomes a corner. Unless the point is a corner, the
/// opposite handle turns along and keeps its own length.
pub fn drag_handle(
    card_w: f64,
    card_h: f64,
    orig: &SplinePoint,
    which: Handle,
    delta: Vec2,
    rotate_only: bool,
    break_tangent: bool,
) -> SplinePoint {
    let mut q = orig.clone();
    let out = which == Handle::Out;
    let (h0x, h0y) = if out {
        (orig.ou * card_w, orig.ov * card_h)
    } else {
        (orig.iu * card_w, orig.iv * card_h)
    };
    let (mut hx, mut hy) = (h0x + delta[0], h0y + delta[1]);
    if rotate_only {
        let l = hx.hypot(hy);
        let l = if l > 0.0 { l } else { 1.0 };
        let l0 = h0x.hypot(h0y);
        hx *= l0 / l;
        hy *= l0 / l;
    }
    if out {
        (q.ou, q.ov) = (hx / card_w, hy / card_h);
    } else {
        (q.iu, q.iv) = (hx / card_w, hy / card_h);
    }
    if break_tangent {
        q.corner = true;
    }
    if !q.corner {
        let (ox, oy) = if out {
            (orig.iu * card_w, orig.iv * card_h)
        } else {
            (orig.ou * card_w, orig.ov * card_h)
        };
        let ol = ox.hypot(oy);
        let l = hx.hypot(hy);
        let l = if l > 0.0 { l } else { 1.0 };
        let (mx, my) = (-hx / l * ol / card_w, -hy / l * ol / card_h);
        if out {
            (q.iu, q.iv) = (mx, my);
        } else {
            (q.ou, q.ov) = (mx, my);
        }
    }
    q
}

fn rotate_scale(x: f64, y: f64, cs: f64, sn: f64, f: f64) -> (f64, f64) {
    ((x * cs - y * sn) * f, (x * sn + y * cs) * f)
}

/// Rotates (radians, in card-local space) and scales the tangents of the given points
/// (E / R with points selected). `orig` are the points at the start of the drag.
pub fn transform_tangents(
    card_w: f64,
    card_h: f64,
    orig: &[SplinePoint],
    indices: &[usize],
    angle: f64,
    scale: f64,
) -> Vec<SplinePoint> {
    let (cs, sn) = (angle.cos(), angle.sin());
    let mut out = orig.to_vec();
    for &i in indices {
        let Some(o) = orig.get(i) else { continue };
        let (ix, iy) = rotate_scale(o.iu * card_w, o.iv * card_h, cs, sn, scale);
        let (ox, oy) = rotate_scale(o.ou * card_w, o.ov * card_h, cs, sn, scale);
        let q = &mut out[i];
        (q.iu, q.iv, q.ou, q.ov) = (ix / card_w, iy / card_h, ox / card_w, oy / card_h);
    }
    out
}

/// Centroid of the points in card-local units (pivot of [`transform_points`]).
pub fn centroid(card_w: f64, card_h: f64, pts: &[SplinePoint]) -> Vec2 {
    if pts.is_empty() {
        return [0.0, 0.0];
    }
    let n = pts.len() as f64;
    let (sx, sy) = pts
        .iter()
        .fold((0.0, 0.0), |(x, y), p| (x + p.u * card_w, y + p.v * card_h));
    [sx / n, sy / n]
}

/// Rotates (radians) and scales a whole spline about the centroid of its points (E / R with
/// no point selected). `orig` are the points at the start of the drag.
pub fn transform_points(
    card_w: f64,
    card_h: f64,
    orig: &[SplinePoint],
    angle: f64,
    scale: f64,
) -> Vec<SplinePoint> {
    let (cs, sn) = (angle.cos(), angle.sin());
    let [mx, my] = centroid(card_w, card_h, orig);
    orig.iter()
        .map(|o| {
            let (px, py) = rotate_scale(o.u * card_w - mx, o.v * card_h - my, cs, sn, scale);
            let (ix, iy) = rotate_scale(o.iu * card_w, o.iv * card_h, cs, sn, scale);
            let (ox, oy) = rotate_scale(o.ou * card_w, o.ov * card_h, cs, sn, scale);
            SplinePoint {
                u: (mx + px) / card_w,
                v: (my + py) / card_h,
                iu: ix / card_w,
                iv: iy / card_h,
                ou: ox / card_w,
                ov: oy / card_h,
                ..o.clone()
            }
        })
        .collect()
}

/// Moves points by a vector in card-local units; with `clamp` they stay inside the card
/// (Border snapping).
pub fn translate_points(
    card_w: f64,
    card_h: f64,
    pts: &mut [SplinePoint],
    indices: &[usize],
    delta: Vec2,
    clamp: bool,
) {
    for &i in indices {
        let Some(q) = pts.get_mut(i) else { continue };
        q.u += delta[0] / card_w;
        q.v += delta[1] / card_h;
        if clamp {
            q.u = q.u.clamp(0.0, 1.0);
            q.v = q.v.clamp(0.0, 1.0);
        }
    }
}

/// Tangent angle of a point in degrees (90° points along the card towards the tip), rounded
/// to 0.1° as shown in the Spline tab.
pub fn tangent_angle(card_w: f64, card_h: f64, q: &SplinePoint) -> f64 {
    let (mut x, mut y) = (q.ou * card_w, q.ov * card_h);
    if x == 0.0 && y == 0.0 {
        x = -q.iu * card_w;
        y = -q.iv * card_h;
    }
    (y.atan2(x).to_degrees() * 10.0).round() / 10.0
}

/// Sets the tangent angle in degrees, keeping the handle lengths. A corner point only turns
/// its outgoing handle.
pub fn set_tangent_angle(card_w: f64, card_h: f64, q: &mut SplinePoint, deg: f64) {
    let a = deg.to_radians();
    let lo = (q.ou * card_w).hypot(q.ov * card_h);
    let li = (q.iu * card_w).hypot(q.iv * card_h);
    q.ou = a.cos() * lo / card_w;
    q.ov = a.sin() * lo / card_h;
    if !q.corner {
        q.iu = -a.cos() * li / card_w;
        q.iv = -a.sin() * li / card_h;
    }
}

/// Length of a handle in card lengths.
pub fn tangent_length(card_w: f64, card_h: f64, q: &SplinePoint, which: Handle) -> f64 {
    let (x, y) = match which {
        Handle::Out => (q.ou * card_w, q.ov * card_h),
        Handle::In => (q.iu * card_w, q.iv * card_h),
    };
    x.hypot(y) / card_h
}

/// Sets the length of a handle in card lengths, keeping its direction. A handle of length
/// zero takes the direction opposite to the other handle, or straight along the card.
pub fn set_tangent_length(card_w: f64, card_h: f64, q: &mut SplinePoint, which: Handle, len: f64) {
    let out = which == Handle::Out;
    let (mut x, mut y) = if out {
        (q.ou * card_w, q.ov * card_h)
    } else {
        (q.iu * card_w, q.iv * card_h)
    };
    let mut l = x.hypot(y);
    if l < 1e-9 {
        (x, y) = if out {
            (-q.iu * card_w, -q.iv * card_h)
        } else {
            (-q.ou * card_w, -q.ov * card_h)
        };
        l = x.hypot(y);
    }
    if l < 1e-9 {
        (x, y, l) = (0.0, if out { 1.0 } else { -1.0 }, 1.0);
    }
    let (hu, hv) = (x / l * len * card_h / card_w, y / l * len);
    if out {
        (q.ou, q.ov) = (hu, hv);
    } else {
        (q.iu, q.iv) = (hu, hv);
    }
}

/// New `pos` and `off_v` of a strand on a spline after it was dragged by `delta` (card-local
/// units). `grab` is the curve point nearest to where the drag started: movement across the
/// curve changes the lateral offset, movement along it the start on the spline.
pub fn move_strand_on_spline(
    card_w: f64,
    total: f64,
    grab: &CurvePoint,
    pos: f64,
    off_v: f64,
    delta: Vec2,
) -> (f64, f64) {
    let lateral = delta[0] * grab.ty - delta[1] * grab.tx;
    let along = delta[0] * grab.tx + delta[1] * grab.ty;
    (pos + lateral / card_w, off_v + along / total)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::CustomSpline;

    const W: f64 = 0.25;
    const H: f64 = 0.6;

    fn sample_pts() -> Vec<SplinePoint> {
        vec![
            SplinePoint::new(0.25, 0.04, 0.0, 0.0, 0.0, 0.16),
            SplinePoint::new(0.68, 0.48, -0.06, -0.16, 0.06, 0.16),
            SplinePoint::new(0.3, 0.96, 0.14, -0.18, 0.0, 0.0),
        ]
    }

    #[test]
    fn sampling_has_monotonic_arc_length() {
        let s = SplineSamples::new(W, H, &sample_pts());
        assert_eq!(s.x.len(), 2 * SAMPLES_PER_SEGMENT + 1);
        assert!(s.len.windows(2).all(|w| w[1] >= w[0]));
        assert!((s.total - s.len[s.len.len() - 1]).abs() < 1e-15);
        // Ends are the first and last point.
        assert!((s.x[0] - 0.25 * W).abs() < 1e-12 && (s.y[0] - 0.04 * H).abs() < 1e-12);
        let last = s.x.len() - 1;
        assert!((s.x[last] - 0.3 * W).abs() < 1e-12 && (s.y[last] - 0.96 * H).abs() < 1e-12);
    }

    /// `at` returns points of the Bezier curve itself with its tangent: the direction turns
    /// smoothly along the curve and does not jump from one sample to the next, which would
    /// show as steps in the hairs that run beside the curve.
    #[test]
    fn at_follows_the_bezier_curve_without_jumps() {
        let pts = sample_pts();
        let s = SplineSamples::new(W, H, &pts);
        assert_eq!(s.pieces(), 2);
        // At the arc length of a sample the point is that sample: a point of the curve.
        for i in (0..s.x.len()).step_by(5) {
            let q = s.at(s.len[i] / s.total);
            assert!((q.x - s.x[i]).abs() < 1e-9 && (q.y - s.y[i]).abs() < 1e-9);
        }
        // Between two samples it lies on the curve, not on the straight line between them.
        let (a, b) = (s.len[3] / s.total, s.len[4] / s.total);
        let mid = s.at((a + b) / 2.0);
        let on_curve = bezier_point(W, H, &pts[0], &pts[1], 3.5 / SAMPLES_PER_SEGMENT as f64);
        assert!((mid.x - on_curve[0]).abs() < 1e-12 && (mid.y - on_curve[1]).abs() < 1e-12);
        let chord = [(s.x[3] + s.x[4]) / 2.0, (s.y[3] + s.y[4]) / 2.0];
        assert!((mid.x - chord[0]).hypot(mid.y - chord[1]) > 1e-6);
        // The tangent turns by about the same small angle from step to step, also across
        // the samples and across the point where the two pieces meet.
        let steps = 2000;
        let mut largest: f64 = 0.0;
        let mut before = s.at(0.0);
        for i in 1..=steps {
            let q = s.at(i as f64 / steps as f64);
            let turn = (before.tx * q.ty - before.ty * q.tx).abs();
            largest = largest.max(turn);
            before = q;
        }
        // The polyline of the samples turns by up to 0.09 rad at one sample.
        assert!(largest < 0.004, "{largest}");
        // Beyond the ends the curve runs on along its end tangent.
        let (first, far) = (s.at(0.0), s.at(-0.3));
        assert!((first.tx - far.tx).abs() < 1e-12 && (first.ty - far.ty).abs() < 1e-12);
        assert!(
            (first.tx, first.ty) == (0.0, 1.0),
            "the out handle of the first point"
        );
    }

    #[test]
    fn arc_fraction_is_uniform_in_length() {
        let s = SplineSamples::new(W, H, &sample_pts());
        let mut prev = s.at(0.0);
        let step = 1.0 / 200.0;
        for i in 1..=200 {
            let q = s.at(i as f64 * step);
            let d = (q.x - prev.x).hypot(q.y - prev.y);
            // The arc length is the one of the sample polyline and the Bezier parameter runs
            // evenly between two samples: the steps are even within one percent.
            assert!((d / (s.total * step) - 1.0).abs() < 0.01, "step {i}: {d}");
            assert!(((q.tx * q.tx + q.ty * q.ty).sqrt() - 1.0).abs() < 1e-9);
            prev = q;
        }
    }

    #[test]
    fn curve_continues_straight_outside_its_range() {
        let s = SplineSamples::new(W, H, &CustomSpline::default_points());
        // The default spline runs straight down the middle of the card.
        let before = s.at(-0.5);
        let after = s.at(1.25);
        assert!(
            (before.x - 0.5 * W).abs() < 1e-12
                && (before.y - (0.04 * H - 0.5 * s.total)).abs() < 1e-9
        );
        assert!((after.y - (0.96 * H + 0.25 * s.total)).abs() < 1e-9);
        assert!((after.tx).abs() < 1e-12 && (after.ty - 1.0).abs() < 1e-12);
        assert!((s.total - 0.92 * H).abs() < 1e-9);
    }

    #[test]
    fn nearest_finds_arc_segment_and_parameter() {
        let s = SplineSamples::new(W, H, &sample_pts());
        for a in [0.0, 0.13, 0.5, 0.77, 1.0] {
            let q = s.at(a);
            let n = s.nearest(q.offset(0.003));
            assert!((n.arc - a).abs() < 2e-3, "arc {a} -> {}", n.arc);
            assert!((n.distance - 0.003).abs() < 2e-4);
        }
        let mid = s.nearest([0.68 * W, 0.48 * H]);
        assert!(mid.distance < 1e-9);
        assert!((mid.seg == 0 && mid.t > 0.999) || (mid.seg == 1 && mid.t < 0.001));
    }

    #[test]
    fn inserting_a_point_keeps_the_shape() {
        let before = SplineSamples::new(W, H, &sample_pts());
        for (seg, t) in [(0, 0.5), (1, 0.2), (0, 0.9), (1, 0.999)] {
            let mut pts = sample_pts();
            let idx = insert_point(W, H, &mut pts, seg, t).unwrap();
            assert_eq!(idx, seg + 1);
            assert_eq!(pts.len(), 4);
            let after = SplineSamples::new(W, H, &pts);
            assert!((after.total - before.total).abs() < 1e-4 * before.total);
            // The two halves trace exactly the old segment: parameter s of the first half is
            // s·t of the old segment, parameter s of the second half is t + s·(1 - t).
            let old = sample_pts();
            for k in 0..=20 {
                let s = f64::from(k) / 20.0;
                let first = bezier_point(W, H, &pts[seg], &pts[seg + 1], s);
                let want = bezier_point(W, H, &old[seg], &old[seg + 1], s * t);
                assert!(
                    (first[0] - want[0]).abs() < 1e-12 && (first[1] - want[1]).abs() < 1e-12,
                    "seg {seg} t {t}"
                );
                let second = bezier_point(W, H, &pts[seg + 1], &pts[seg + 2], s);
                let want = bezier_point(W, H, &old[seg], &old[seg + 1], t + s * (1.0 - t));
                assert!(
                    (second[0] - want[0]).abs() < 1e-12 && (second[1] - want[1]).abs() < 1e-12,
                    "seg {seg} t {t}"
                );
            }
            // The other segment is untouched.
            let other = 1 - seg;
            let shifted = if other > seg { other + 1 } else { other };
            for k in 0..=4 {
                let s = f64::from(k) / 4.0;
                let a = bezier_point(W, H, &pts[shifted], &pts[shifted + 1], s);
                let b = bezier_point(W, H, &old[other], &old[other + 1], s);
                assert!((a[0] - b[0]).abs() < 1e-12 && (a[1] - b[1]).abs() < 1e-12);
            }
        }
        let mut pts = sample_pts();
        assert_eq!(insert_point(W, H, &mut pts, 2, 0.5), None);
        assert_eq!(pts.len(), 3);
    }

    #[test]
    fn auto_tangents_append_reverse_straighten() {
        let mut pts = sample_pts();
        auto_tangents_all(&mut pts);
        assert_eq!((pts[0].iu, pts[0].iv), (0.0, 0.0));
        assert!((pts[0].ou - (0.68 - 0.25) / 3.0).abs() < 1e-12);
        assert!(
            (pts[1].ou - (0.3 - 0.25) / 6.0).abs() < 1e-12 && (pts[1].iu + pts[1].ou).abs() < 1e-12
        );
        assert_eq!((pts[2].ou, pts[2].ov), (0.0, 0.0));

        let i = append_point(&mut pts, 0.9, 1.2);
        assert_eq!(i, 3);
        assert!(
            pts[2].ou != 0.0 || pts[2].ov != 0.0,
            "the former tip gets an outgoing handle"
        );
        assert_eq!((pts[3].ou, pts[3].ov), (0.0, 0.0));

        let orig = sample_pts();
        let mut rev = orig.clone();
        reverse(&mut rev);
        assert_eq!((rev[0].u, rev[0].ou, rev[0].ov), (0.3, 0.14, -0.18));
        let (a, b) = (
            SplineSamples::new(W, H, &orig),
            SplineSamples::new(W, H, &rev),
        );
        assert!((a.total - b.total).abs() < 1e-12);
        let (p, q) = (a.at(0.3), b.at(0.7));
        assert!((p.x - q.x).abs() < 1e-9 && (p.y - q.y).abs() < 1e-9 && (p.tx + q.tx).abs() < 1e-6);

        let mut pts = sample_pts();
        straighten(&mut pts);
        assert!((pts[1].u - 0.275).abs() < 1e-12 && (pts[1].v - 0.5).abs() < 1e-12);
        let s = SplineSamples::new(W, H, &pts);
        let chord = ((0.3 - 0.25) * W).hypot((0.96 - 0.04) * H);
        assert!((s.total - chord).abs() < 1e-9);
    }

    #[test]
    fn handle_drag_mirrors_rotates_and_breaks() {
        let p = SplinePoint::new(0.5, 0.5, 0.0, -0.1, 0.0, 0.2);
        // Smooth point: the opposite handle turns along and keeps its length.
        let q = drag_handle(W, H, &p, Handle::Out, [0.2 * H, -0.2 * H], false, false);
        assert!((q.ou * W - 0.2 * H).abs() < 1e-12 && q.ov.abs() < 1e-12);
        assert!((q.iu * W + 0.1 * H).abs() < 1e-12 && q.iv.abs() < 1e-12);
        // Shift: the dragged handle keeps its length.
        let q = drag_handle(W, H, &p, Handle::Out, [1.0, -0.2 * H], true, false);
        assert!(((q.ou * W).hypot(q.ov * H) - 0.2 * H).abs() < 1e-12);
        // Alt: the tangent breaks, the other handle stays.
        let q = drag_handle(W, H, &p, Handle::In, [0.05, 0.0], false, true);
        assert!(q.corner);
        assert_eq!((q.ou, q.ov), (p.ou, p.ov));
        assert!((q.iu * W - 0.05).abs() < 1e-12);
    }

    #[test]
    fn transforms_and_tangent_properties() {
        let pts = sample_pts();
        let scaled = transform_tangents(W, H, &pts, &[1], 0.0, 2.0);
        assert!((scaled[1].ou - 0.12).abs() < 1e-12 && (scaled[1].iv + 0.32).abs() < 1e-12);
        assert_eq!(scaled[0], pts[0]);
        let turned = transform_tangents(W, H, &pts, &[0], std::f64::consts::FRAC_PI_2, 1.0);
        // (0, 0.16·H) turned by 90° clockwise on screen → (-0.16·H, 0).
        assert!((turned[0].ou * W + 0.16 * H).abs() < 1e-12 && turned[0].ov.abs() < 1e-12);

        let before = SplineSamples::new(W, H, &pts);
        let moved = transform_points(W, H, &pts, 1.0, 1.5);
        let after = SplineSamples::new(W, H, &moved);
        assert!((after.total - before.total * 1.5).abs() < 1e-9);
        let (c0, c1) = (centroid(W, H, &pts), centroid(W, H, &moved));
        assert!((c0[0] - c1[0]).abs() < 1e-12 && (c0[1] - c1[1]).abs() < 1e-12);

        let mut q = SplinePoint::new(0.5, 0.5, 0.0, -0.1, 0.0, 0.2);
        assert_eq!(tangent_angle(W, H, &q), 90.0);
        assert!((tangent_length(W, H, &q, Handle::Out) - 0.2).abs() < 1e-12);
        set_tangent_angle(W, H, &mut q, 0.0);
        assert!(
            (q.ou * W - 0.2 * H).abs() < 1e-12
                && q.ov.abs() < 1e-12
                && (q.iu * W + 0.1 * H).abs() < 1e-12
        );
        set_tangent_length(W, H, &mut q, Handle::In, 0.3);
        assert!((tangent_length(W, H, &q, Handle::In) - 0.3).abs() < 1e-12);
        assert_eq!(tangent_angle(W, H, &q), 0.0);
        let mut flat = SplinePoint::new(0.5, 0.5, 0.0, 0.0, 0.0, 0.0);
        set_tangent_length(W, H, &mut flat, Handle::Out, 0.1);
        assert_eq!((flat.ou, flat.ov), (0.0, 0.1));

        let mut pts = sample_pts();
        translate_points(W, H, &mut pts, &[0, 9], [-1.0, 0.03], true);
        assert_eq!(pts[0].u, 0.0);
        assert!((pts[0].v - 0.09).abs() < 1e-12);
    }

    #[test]
    fn degenerate_splines_do_not_panic() {
        for pts in [
            vec![],
            vec![SplinePoint::new(0.5, 0.5, 0.0, 0.0, 0.0, 0.0)],
            vec![SplinePoint::default(), SplinePoint::default()],
        ] {
            let s = SplineSamples::new(W, H, &pts);
            assert!(s.total > 0.0);
            for a in [-1.0, 0.0, 0.5, 1.0, 2.0] {
                let q = s.at(a);
                assert!(q.x.is_finite() && q.y.is_finite() && q.tx.is_finite());
            }
            assert!(s.nearest([0.1, 0.1]).distance.is_finite());
            assert_eq!(
                s.strand_outline(W, &Strand::default()).len(),
                2 * (OUTLINE_STEPS + 1)
            );
        }
        let mut one = vec![SplinePoint::default()];
        auto_tangents_all(&mut one);
        straighten(&mut one);
        assert_eq!(append_point(&mut one, 1.0, 1.0), 1);
    }

    #[test]
    fn strand_outline_and_move_on_spline() {
        let s = SplineSamples::new(W, H, &CustomSpline::default_points());
        let strand = Strand {
            pos: 0.5,
            spread: 0.2,
            off_v: 0.0,
            length: 1.0,
            ..Strand::default()
        };
        let poly = s.strand_outline(W, &strand);
        // Straight spline down the middle: a rectangle 0.2 card widths wide.
        let xs: Vec<f64> = poly.iter().map(|p| p[0]).collect();
        let (lo, hi) = (
            xs.iter().copied().fold(f64::INFINITY, f64::min),
            xs.iter().copied().fold(0.0, f64::max),
        );
        assert!((lo - 0.4 * W).abs() < 1e-12 && (hi - 0.6 * W).abs() < 1e-12);
        assert!(crate::geom::in_poly([0.5 * W, 0.5 * H], &poly));
        assert!(!crate::geom::in_poly([0.2 * W, 0.5 * H], &poly));

        let grab = s.at(0.5);
        let (pos, off) =
            move_strand_on_spline(W, s.total, &grab, 0.5, 0.0, [0.1 * W, 0.2 * s.total]);
        // The spline runs down the card: moving right increases the lateral offset.
        assert!((pos - 0.6).abs() < 1e-12 && (off - 0.2).abs() < 1e-12);
    }
}
