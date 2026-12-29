//! Strand generation: turns a strand into its splines (single hairs).
//!
//! Port of `genStrand`, `thickProfile`, `modEnv` and the Bend loop of `drawStrandLayer` in the
//! mockup, with one deliberate difference: modifiers act in stack
//! order, **including Bend**. To make that possible every point is kept in absolute strand
//! coordinates while the stack runs: `x` across the strand (document units, 0 = strand centre),
//! `y` along it (document units, 0 = root of the strand). Clump, Wave, Frizz and Flyaway move
//! points along `x`, Bend maps `(x, y)` onto a circular arc. A modifier that follows a Bend
//! therefore still acts along the strand's own cross axis, not along the bent curve. With Bend
//! as the last modifier the result is the same as in the mockup.
//!
//! Everything is deterministic: the random numbers depend only on the seed of the strand, the
//! index of the spline and the id of the modifier.

use rayon::prelude::*;

use crate::geom::Vec2;
use crate::model::{Card, CustomSpline, Interpolation, Modifier, ModifierKind, Strand, ThickPoint};
use crate::modifier::{ClumpParams, ContainParams, MaskParams};
use crate::rng::{hash1, hash_str, vnoise, Mulberry32};
use crate::spline::SplineSamples;

/// Upper limit of splines per strand. The slider ends at 4500; this only protects against
/// absurd values in hand-written files.
pub const MAX_SPLINES_PER_STRAND: usize = 200_000;

/// Upper limit of clump centres that are evaluated.
const MAX_CLUMPS: usize = 4096;

/// Places along a hair at which Contain (mode Cut) looks whether it has left the box of the
/// strand. A hair that leaves and returns between two of them is not noticed; with 48 places
/// that needs a wave of more than 24 periods.
const EXIT_SAMPLES: usize = 48;
/// A hair that Contain cut to less than this share of the strand length is dropped: it would
/// be a dot on the border.
const MIN_CUT_LENGTH: f64 = 0.01;

/// Contain (mode Bend): how far along the strand a hair turns before and after the place where
/// it would leave the box, as a share of the strand length, at `soft` 0 and at `soft` 1.
const BEND_REACH: (f64, f64) = (0.02, 0.25);
/// Contain (mode Bend): the largest `depth` that counts. `depth` is how much further than
/// needed a hair is pushed in, as a share of how far it would have left; above 0 it keeps the
/// hairs from all touching the border on the same line.
const BEND_DEPTH_MAX: f64 = 4.0;
/// Contain with a margin that does not hold at the root: the strand runs from its full width
/// into the narrow box over this many reaches (the stretch before and the one after a turn).
const MARGIN_RUN: f64 = 2.0;
/// Start points per run for the adaptive subdivision of such a hair.
const MARGIN_MARKS: usize = 4;
/// Contain (mode Bend) looks at a hair in this many places at least and at most.
const BEND_SAMPLES: (usize, usize) = (64, 1024);

/// A wave grows from nothing at the root to its full height over this share of the hair.
const WAVE_FADE: f64 = 0.25;

/// The mockup writes 2π like this; kept for the same wave positions.
#[allow(clippy::approx_constant)]
const TAU_MOCKUP: f64 = 6.2832;

/// Upper limit of segments of one spline, whatever the interpolation asks for. Protects
/// against degenerate values (a wave frequency of 1e6).
pub const MAX_SEGMENTS_PER_SPLINE: usize = 1024;
/// Upper limit of segments of a whole strand at adaptive interpolation: with many splines the
/// limit per spline shrinks to this number divided by the spline count (never below
/// [`MIN_SPLINE_BUDGET`]).
pub const MAX_SEGMENTS_PER_STRAND: usize = 1_000_000;
/// The limit per spline never falls below this, however many splines a strand has.
pub const MIN_SPLINE_BUDGET: usize = 48;
/// Evenly spaced segments the adaptive subdivision starts from, at most. See
/// [`initial_grid`].
const MAX_INITIAL_SEGMENTS: usize = 256;
/// When a piece of a hair is fine enough at adaptive interpolation (`DOC-6`).
///
/// Two conditions, both must hold. The angle limits the kink between two segments, which is
/// what a viewer sees in a tight curl and what the Direction and Normal channels show. The
/// chord error limits how far the straight segment leaves the true curve, which is what makes
/// a wide, slow arc look like a polygon although its kinks are small. Straight pieces satisfy
/// both with a single segment.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Tolerance {
    /// Largest angle between two consecutive segments, in degrees.
    pub max_angle: f64,
    /// Largest distance between a segment and the curve, in document units (short side of
    /// the texture = 1). Also used for the half width of the hair between two points.
    pub chord: f64,
}

impl Tolerance {
    /// Segments shorter than this are never split: finer detail is below what any bake
    /// resolves.
    fn min_length(&self) -> f64 {
        self.chord * 8.0
    }
}

/// Display quality (`UV-11`). It changes how finely the splines are segmented, never how many
/// there are or what shape they have: every level shows every hair, so the user sees the
/// result in all of them. Preview and Work are for weak hardware.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize, Default,
)]
#[serde(rename_all = "lowercase")]
pub enum Quality {
    /// Coarse segments.
    Preview,
    /// Medium segments.
    #[default]
    Work,
    /// Fine segments. Identical to the bake.
    Render,
}

impl Quality {
    pub const ALL: [Quality; 3] = [Quality::Preview, Quality::Work, Quality::Render];

    /// Fineness of the adaptive interpolation at this quality.
    ///
    /// Render: no kink above 4 degrees and no segment further than 1/40000 of the short side
    /// from the curve. That is 0.05 px in a 4096 x 2048 texture and 0.2 px in a square 8192
    /// one, below what antialiased hair shows; the values are chosen from pictures.
    /// Work and Preview are two and four times coarser.
    pub fn tolerance(self) -> Tolerance {
        match self {
            Quality::Preview => Tolerance {
                max_angle: 24.0,
                chord: 2.0e-4,
            },
            Quality::Work => Tolerance {
                max_angle: 16.0,
                chord: 1.0e-4,
            },
            Quality::Render => Tolerance {
                max_angle: 12.0,
                chord: 5.0e-5,
            },
        }
    }

    /// Segments per spline at fixed interpolation: `steps` at Render, half of it at Work, a
    /// quarter at Preview (24 steps: 6 / 12 / 24, the grid of the mockup).
    pub fn fixed_segments(self, steps: u32) -> usize {
        let steps = steps.clamp(1, Interpolation::MAX_STEPS) as usize;
        match self {
            Quality::Preview => steps.div_ceil(4),
            Quality::Work => steps.div_ceil(2),
            Quality::Render => steps,
        }
    }

    /// Number of splines generated for a strand with `count` splines: all of them, at every
    /// quality (an earlier rule had Preview generate a quarter and Work 60 %).
    pub fn spline_count(self, count: u32) -> usize {
        (count as usize).clamp(1, MAX_SPLINES_PER_STRAND)
    }
}

/// Thickness along a strand: root value, optional points in between, tip value. Smooth
/// (Hermite) through the points; with no points in between it is exactly linear (`OBJ-7`).
///
/// The mask curve of Clump is the same kind of curve (start value, points, end value) and is
/// evaluated with this type as well.
#[derive(Debug, Clone, PartialEq)]
pub struct ThicknessProfile {
    pts: Vec<(f64, f64)>,
    slopes: Vec<f64>,
}

impl ThicknessProfile {
    pub fn new(root: f64, tip: f64, between: &[ThickPoint]) -> Self {
        let mut mid: Vec<(f64, f64)> = between.iter().map(|p| (p.t, p.v)).collect();
        mid.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut pts = Vec::with_capacity(mid.len() + 2);
        pts.push((0.0, root));
        pts.extend(mid);
        pts.push((1.0, tip));
        let n = pts.len();
        let slopes = (0..n)
            .map(|i| {
                let a = pts[i.saturating_sub(1)];
                let b = pts[(i + 1).min(n - 1)];
                if b.0 > a.0 {
                    (b.1 - a.1) / (b.0 - a.0)
                } else {
                    0.0
                }
            })
            .collect();
        Self { pts, slopes }
    }

    pub fn for_strand(strand: &Strand) -> Self {
        Self::new(strand.thick_root, strand.thick_tip, &strand.thick_pts)
    }

    /// Thickness at `t` (0 = root, 1 = tip), in the unit of the inputs (‰). Never negative.
    pub fn at(&self, t: f64) -> f64 {
        let n = self.pts.len();
        let mut i = 0;
        while i < n - 2 && t > self.pts[i + 1].0 {
            i += 1;
        }
        let (a, b) = (self.pts[i], self.pts[i + 1]);
        let h = b.0 - a.0;
        if h <= 1e-6 {
            return b.1.max(0.0);
        }
        let x = ((t - a.0) / h).clamp(0.0, 1.0);
        let (x2, x3) = (x * x, x * x * x);
        let v = (2.0 * x3 - 3.0 * x2 + 1.0) * a.1
            + (x3 - 2.0 * x2 + x) * h * self.slopes[i]
            + (-2.0 * x3 + 3.0 * x2) * b.1
            + (x3 - x2) * h * self.slopes[i + 1];
        v.max(0.0)
    }
}

/// Position / Range of a modifier (`MOD-1`): full effect within half the range around the
/// position, fading out to zero at the full range. Position 0.5 with range 2 covers the whole
/// strand.
///
/// A range of zero (or below) switches the modifier off. The mockup still applies it to a point
/// that lies exactly on the position, which shows as a single spike; that is not carried over.
pub fn mod_envelope(pos: f64, range: f64, t: f64) -> f64 {
    let r = range / 2.0;
    if r.is_nan() || r <= 0.0 {
        return 0.0;
    }
    let d = (t - pos).abs();
    if d <= r * 0.5 {
        1.0
    } else if d >= r {
        0.0
    } else {
        let x = (d - r * 0.5) / (r * 0.5);
        1.0 - x * x * (3.0 - 2.0 * x)
    }
}

/// How much of a Wave a hair has at `s` along it: nothing at the root, all of it from
/// [`WAVE_FADE`] on, and smoothly in between (smoothstep), so the hair leaves the root in its
/// own direction and has no corner where the fade ends. The mockup fades in along a straight
/// line over the same stretch, which gives a corner there (a deliberate difference).
pub fn wave_fade(s: f64) -> f64 {
    let u = s / WAVE_FADE;
    if u >= 1.0 {
        1.0
    } else if u > 0.0 {
        u * u * (3.0 - 2.0 * u)
    } else {
        // Also for a place that is not a number.
        0.0
    }
}

/// Maps strand coordinates onto a custom spline.
#[derive(Debug, Clone, PartialEq)]
pub struct PathPlacement {
    pub samples: SplineSamples,
    /// Lateral offset of the strand centre from the curve, in document units.
    pub lateral: f64,
    /// Start of the strand as a fraction of the arc length.
    pub start: f64,
    /// Length of the card in document units: with its width the frame of a Contain that
    /// holds the hairs inside the card (`MOD-11`).
    pub card_length: f64,
}

/// The surroundings a strand is generated in.
#[derive(Debug, Clone, PartialEq)]
pub struct StrandContext {
    /// Width of the card in document units. Offsets and amplitudes are stored in card widths.
    pub width: f64,
    /// Length of the strand in document units.
    pub length: f64,
    /// `Some` if the strand follows a custom spline.
    pub path: Option<PathPlacement>,
    /// How the splines are segmented (`Doc::interpolation`). Adaptive unless set otherwise.
    pub interpolation: Interpolation,
}

impl StrandContext {
    /// A strand that sits straight in its card.
    pub fn in_card(card: &Card, strand: &Strand) -> Self {
        Self {
            width: card.w,
            length: strand.length * card.h,
            path: None,
            interpolation: Interpolation::default(),
        }
    }

    /// A strand that follows a custom spline of its card.
    pub fn on_spline(card: &Card, spline: &CustomSpline, strand: &Strand) -> Self {
        let samples = SplineSamples::new(card.w, card.h, &spline.pts);
        Self {
            width: card.w,
            length: strand.length * samples.total,
            path: Some(PathPlacement {
                lateral: (strand.pos - 0.5) * card.w,
                start: strand.off_v,
                card_length: card.h,
                samples,
            }),
            interpolation: Interpolation::default(),
        }
    }

    pub fn new(card: &Card, spline: Option<&CustomSpline>, strand: &Strand) -> Self {
        match spline {
            Some(sp) => Self::on_spline(card, sp, strand),
            None => Self::in_card(card, strand),
        }
    }

    /// The same surroundings with another interpolation.
    pub fn with_interpolation(mut self, interpolation: Interpolation) -> Self {
        self.interpolation = interpolation;
        self
    }
}

/// Per-spline attributes for the renderer.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SplineAttrs {
    /// Index of the spline within its strand before sorting by depth. Stable across the
    /// quality levels: spline 7 at Preview is spline 7 at Render.
    pub index: u32,
    /// Depth 0–1; larger is in front. Flyaways have 1.
    pub z: f32,
    /// Random id 0–1 (ID channel, Bend randomness).
    pub id: f32,
    /// Brightness random, -1 … 1 (scaled by the strand's `val_var` when shading).
    pub val: f32,
    /// Hue random, -1 … 1 (scaled by `hue_var`).
    pub hue: f32,
}

/// Which space the points of a [`StrandGeometry`] are in. Both spaces have the scale of the
/// document; `geom::strand_local_to_doc` / `geom::card_local_to_doc` map them into it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GeometrySpace {
    /// Origin at the centre of the strand box, x across, y from root to tip. Moving or
    /// rotating the strand or its card does not change these points.
    StrandBox,
    /// Card-local units (origin at the card corner on the root side). Used for strands on a
    /// custom spline.
    CardLocal,
}

/// The generated splines of one strand, sorted back to front by depth.
///
/// Every spline has its own number of points (at least two): at adaptive interpolation a
/// curl has many and a straight hair two. The points of spline `s` are
/// [`StrandGeometry::spline_range`]`(s)` in `positions`, `thickness` and `t`.
#[derive(Debug, Clone, PartialEq)]
pub struct StrandGeometry {
    pub space: GeometrySpace,
    /// Index of the first point of every spline, and one more entry: the number of points.
    pub starts: Vec<u32>,
    /// Centre line positions in document units (see `space`).
    pub positions: Vec<[f32; 2]>,
    /// Full width of the hair at each point, in document units.
    pub thickness: Vec<f32>,
    /// UV length of each point: 0 at the root of its spline, 1 at its tip, rising in between.
    pub t: Vec<f32>,
    /// One entry per spline.
    pub splines: Vec<SplineAttrs>,
}

impl StrandGeometry {
    /// A geometry without splines.
    pub fn empty(space: GeometrySpace) -> Self {
        Self {
            space,
            starts: vec![0],
            positions: Vec::new(),
            thickness: Vec::new(),
            t: Vec::new(),
            splines: Vec::new(),
        }
    }

    pub fn spline_count(&self) -> usize {
        self.splines.len()
    }

    /// The indices of the points of spline `s`.
    pub fn spline_range(&self, s: usize) -> std::ops::Range<usize> {
        self.starts[s] as usize..self.starts[s + 1] as usize
    }

    /// The points of spline `s`.
    pub fn spline_points(&self, s: usize) -> &[[f32; 2]] {
        &self.positions[self.spline_range(s)]
    }

    /// The widths of spline `s`.
    pub fn spline_thickness(&self, s: usize) -> &[f32] {
        &self.thickness[self.spline_range(s)]
    }

    /// The UV lengths of the points of spline `s`.
    pub fn spline_t(&self, s: usize) -> &[f32] {
        &self.t[self.spline_range(s)]
    }

    /// Segments of spline `s`: one less than its points.
    pub fn spline_segments(&self, s: usize) -> usize {
        self.spline_range(s).len().saturating_sub(1)
    }

    /// Segments of all splines together.
    pub fn segment_count(&self) -> usize {
        self.positions.len().saturating_sub(self.splines.len())
    }

    /// The segment count if every spline has the same one (fixed interpolation), else `None`.
    pub fn uniform_segments(&self) -> Option<usize> {
        let first = (self.spline_count() > 0).then(|| self.spline_segments(0))?;
        (1..self.spline_count())
            .all(|s| self.spline_segments(s) == first)
            .then_some(first)
    }

    /// Position of the spline with the given original index, if it exists at this quality.
    pub fn find_spline(&self, index: u32) -> Option<usize> {
        self.splines.iter().position(|a| a.index == index)
    }
}

/// A modifier with the values that are fixed per spline.
struct ModState<'a> {
    kind: &'a ModifierKind,
    a: f64,
    b: f64,
    c: f64,
    /// Clump: centre this spline is pulled to, in card widths.
    clump: f64,
    /// Clump: the power on the place along the hair at which the strength curve of the
    /// spline's clump is read (below 1: it gathers earlier, above 1: later), and where in the
    /// noise the sway of its centre begins (`MOD-7`).
    curve_power: f64,
    sway: f64,
    /// How much of the modifier reaches this spline, 0 … 1 (its mask, `MOD-4`).
    mask: f64,
    /// `hashStr(id) % 1000` of the modifier.
    hs: f64,
    /// Clump: its strength curve from root to tip; `None` for the straight line from 0 to 1.
    shape: Option<&'a ThicknessProfile>,
    /// Contain, mode Bend: which of the hair's [`BendTable`]s belongs to it.
    slot: usize,
}

/// What is the same for all splines of a strand.
struct ModSetup<'a> {
    modifier: &'a Modifier,
    /// `hashStr(id) % 1000`: makes two modifiers of the same type behave differently.
    hs: f64,
    /// Clump centres in card widths.
    centres: Vec<f64>,
    /// The mask; `None` if the modifier acts on every hair in full.
    mask: Option<Mask>,
    /// Clump: the strength curve, if it is not the straight line from 0 to 1.
    shape: Option<ThicknessProfile>,
}

/// The mask of a modifier, prepared for a strand (`MOD-4`).
struct Mask {
    left: f64,
    right: f64,
    curve: ThicknessProfile,
}

impl Mask {
    /// `None` for the default mask, which changes nothing.
    fn new(p: &MaskParams) -> Option<Self> {
        (!p.is_default()).then(|| Self {
            left: p.left,
            right: p.right,
            curve: ThicknessProfile::new(p.curve_left, p.curve_right, &p.curve_pts),
        })
    }

    /// How much of the modifier reaches a spline whose root lies at `u` across the strand
    /// (0 = left edge, 1 = right edge): nothing outside the window from `maskLeft` to
    /// `maskRight`, inside it the value of the mask curve, which runs from one end of the
    /// window to the other.
    fn at(&self, u: f64) -> f64 {
        if !(u >= self.left && u <= self.right) {
            // Also for a window that is not a number.
            return 0.0;
        }
        let width = self.right - self.left;
        let x = if width > 1e-12 {
            (u - self.left) / width
        } else {
            0.5
        };
        finite_or(self.curve.at(x), 1.0).clamp(0.0, 1.0)
    }
}

/// The strength curve of a Clump from root to tip; `None` for the default, a straight line
/// from 0 to 1, which is the UV length itself (and so exactly what a project saved before
/// the curve existed uses).
fn clump_shape(p: &ClumpParams) -> Option<ThicknessProfile> {
    (p.strength_root != 0.0 || p.strength_tip != 1.0 || !p.strength_pts.is_empty())
        .then(|| ThicknessProfile::new(p.strength_root, p.strength_tip, &p.strength_pts))
}

/// What Contain (mode Bend) knows about one hair: how far the hair, as the modifiers above it
/// left it, is outside the box of the strand, smoothed along the hair (`MOD-5`).
///
/// The hair is looked at in evenly spaced places from root to tip. Where it is outside the
/// box, its distance from the border is its excess on that side. The table holds an envelope
/// of the excess for each side: never below the excess, zero where the hair stays inside for
/// some distance, and smooth along the hair ([`envelope`]). [`BendTable::hold`] then maps the
/// band "box plus envelopes" onto the box. That moves the hair in by an amount that changes
/// slowly along it: the hair turns before it reaches the border, comes closest where it
/// wanted out furthest and keeps its small shapes on the way.
///
/// A limit that only looks at one point of the hair cannot do that. It has to press
/// everything beyond the border onto the border, which shows as a straight line with a kink at
/// both ends (that was the earlier rule of Contain in mode Bend).
#[derive(Default)]
struct BendTable {
    /// The hair leaves the box somewhere.
    active: bool,
    /// Samples per unit of `s`, the place along the untrimmed hair.
    scale: f64,
    /// The reach in samples.
    reach: f64,
    /// Envelopes of the excess beyond the two sides and the two ends of the box, one value per
    /// sample; empty where the hair never leaves.
    x_hi: Vec<f64>,
    x_lo: Vec<f64>,
    y_hi: Vec<f64>,
    y_lo: Vec<f64>,
    /// Working memory.
    xs: Vec<f64>,
    ys: Vec<f64>,
    /// How far each sample lies beyond a border that changes along the hair (the card as
    /// the frame of a strand on a curve).
    beyond: Vec<f64>,
    excess: Vec<f64>,
    work: Vec<f64>,
    sums: Vec<f64>,
    queue: Vec<usize>,
}

impl BendTable {
    /// The place `(x, y)` of the hair at `s`, in strand coordinates, moved into the box: `x`
    /// between the two values of `across`, `y` between those of `along` (the box of the
    /// strand: `-half … half` and `0 … h`). A place inside a hair that never leaves comes back
    /// unchanged.
    fn hold(&self, s: f64, x: f64, y: f64, across: (f64, f64), along: (f64, f64)) -> (f64, f64) {
        if !self.active {
            return (
                hold_axis(x, across.0, across.1, 0.0, 0.0),
                hold_axis(y, along.0, along.1, 0.0, 0.0),
            );
        }
        let u = s * self.scale;
        (
            hold_axis(
                x,
                across.0,
                across.1,
                envelope_at(&self.x_lo, u),
                envelope_at(&self.x_hi, u),
            ),
            hold_axis(
                y,
                along.0,
                along.1,
                envelope_at(&self.y_lo, u),
                envelope_at(&self.y_hi, u),
            ),
        )
    }

    /// UV lengths at which a hair that ends at `trim` needs start points for the adaptive
    /// subdivision: four per reach wherever an envelope is not zero. An envelope rises and
    /// falls over twice the reach, bending one way in the first half and the other way in
    /// the second; with four points in each half the subdivision sees both.
    fn marks(&self, trim: f64, out: &mut Vec<f64>) {
        // Also for a length that is not a number.
        if !self.active || trim.partial_cmp(&0.0) != Some(std::cmp::Ordering::Greater) {
            return;
        }
        let step = ((self.reach / 4.0).floor() as usize).max(1);
        let n = self.xs.len();
        let lifted = |j: usize| {
            [&self.x_hi, &self.x_lo, &self.y_hi, &self.y_lo]
                .iter()
                .any(|v| v.get(j).is_some_and(|e| *e > 0.0))
        };
        let mut before = false;
        for j in (0..n).step_by(step) {
            let here = lifted(j);
            let after = lifted((j + step).min(n - 1));
            if before || here || after {
                let t = j as f64 / self.scale / trim;
                if t > 0.0 && t < 1.0 {
                    out.push(t);
                }
            }
            before = here;
        }
    }
}

/// One coordinate of a hair, moved from the band `lo - below … hi + above` onto `lo … hi`.
/// With nothing below and above it is unchanged (and held at the two limits, which catches
/// what the samples of the table missed).
fn hold_axis(v: f64, lo: f64, hi: f64, below: f64, above: f64) -> f64 {
    let moved = if below > 0.0 || above > 0.0 {
        let width = hi - lo;
        lo + (v - lo + below) * width / (width + below + above)
    } else {
        v
    };
    // Not `clamp`: that panics for a box of negative size.
    moved.min(hi).max(lo)
}

/// Value of an envelope at the sample position `u`: a smooth curve through the samples that
/// never leaves the range of the two samples around `u` (monotone cubic), so it has no dips
/// that would let the hair out.
fn envelope_at(v: &[f64], u: f64) -> f64 {
    let Some(last) = v.len().checked_sub(1) else {
        return 0.0;
    };
    // Also for a position that is not a number.
    if last == 0 || u.partial_cmp(&0.0) != Some(std::cmp::Ordering::Greater) {
        return v[0];
    }
    if u >= last as f64 {
        return v[last];
    }
    let i = u as usize;
    let f = u - i as f64;
    let (a, b) = (v[i], v[i + 1]);
    let d = b - a;
    // Slope at a sample: the harmonic mean of the slopes on its two sides, zero at a peak.
    let slope = |before: f64, after: f64| {
        if before * after > 0.0 {
            2.0 * before * after / (before + after)
        } else {
            0.0
        }
    };
    let ma = if i == 0 { d } else { slope(a - v[i - 1], d) };
    let mb = if i + 1 == last {
        d
    } else {
        slope(d, v[i + 2] - b)
    };
    let (f2, f3) = (f * f, f * f * f);
    (2.0 * f3 - 3.0 * f2 + 1.0) * a
        + (f3 - 2.0 * f2 + f) * ma
        + (-2.0 * f3 + 3.0 * f2) * b
        + (f3 - f2) * mb
}

/// How far the values `sign * v` rise above `limit`, per sample; false if nowhere. A sample
/// that is a peak counts with the top of the parabola through it and its neighbours, so a peak
/// between two samples is not taken for lower than it is.
fn excess_beyond(v: &[f64], sign: f64, limit: f64, out: &mut Vec<f64>) -> bool {
    out.clear();
    let mut any = false;
    for j in 0..v.len() {
        let b = sign * v[j];
        let mut top = b;
        if j > 0 && j + 1 < v.len() {
            let (a, c) = (sign * v[j - 1], sign * v[j + 1]);
            let bend = 2.0 * b - a - c;
            if b >= a && b >= c && bend > 0.0 {
                top = b + (a - c) * (a - c) / (8.0 * bend);
            }
        }
        let e = finite_or(top - limit, 0.0).max(0.0);
        any |= e > 0.0;
        out.push(e);
    }
    any
}

/// Turns the excess of a hair beyond one side of the box (one value per sample) into its
/// envelope. `reach` is in samples.
///
/// First the largest excess within the reach on both sides of every sample, then the average
/// of that over the reach, taken in two passes of half the reach each. The result is smooth,
/// it is zero where the hair stays inside for twice the reach, and it is never below the
/// excess: every value that enters the average at a sample comes from a window that held
/// that sample. Towards the root both windows shrink to nothing, so the root of a hair stays
/// where it is. At the end the envelope is raised by the share `extra` (the depth of the
/// modifier): with 0 the hair touches the border where it wanted out furthest.
fn envelope(
    excess: &[f64],
    reach: f64,
    extra: f64,
    out: &mut Vec<f64>,
    work: &mut Vec<f64>,
    sums: &mut Vec<f64>,
    queue: &mut Vec<usize>,
) {
    let n = excess.len();
    // The largest excess in a window that moves along the hair: the queue holds the samples
    // of the window that are larger than everything after them.
    work.clear();
    queue.clear();
    let (mut head, mut next) = (0usize, 0usize);
    for i in 0..n {
        let fi = i as f64;
        // Two samples more than the reach: the averages below read between the samples.
        let half = reach.min(fi / 2.0) + 2.0 * fi.min(1.0);
        let whole = half.floor() as usize;
        let (lo, hi) = (i.saturating_sub(whole), (i + whole).min(n - 1));
        while next <= hi {
            while queue.len() > head && excess[queue[queue.len() - 1]] <= excess[next] {
                queue.pop();
            }
            queue.push(next);
            next += 1;
        }
        while queue[head] < lo {
            head += 1;
        }
        let mut most = excess[queue[head]];
        // The samples just outside the window count in part, so the result follows the
        // reach without steps.
        let part = half - whole as f64;
        if lo > 0 {
            most = most.max(excess[lo - 1] * part);
        }
        if hi + 1 < n {
            most = most.max(excess[hi + 1] * part);
        }
        work.push(most);
    }
    for _ in 0..2 {
        // Integral of the straight lines through the samples, up to every sample.
        sums.clear();
        sums.push(0.0);
        for k in 1..n {
            sums.push(sums[k - 1] + (work[k - 1] + work[k]) / 2.0);
        }
        let integral = |u: f64| {
            let i = (u as usize).min(n.saturating_sub(2));
            let f = u - i as f64;
            match work.get(i + 1) {
                Some(b) => sums[i] + f * work[i] + f * f * (b - work[i]) / 2.0,
                None => sums[i],
            }
        };
        out.clear();
        for (j, value) in work.iter().enumerate() {
            let fj = j as f64;
            let half = reach.min(fj / 4.0) / 2.0;
            let (from, to) = ((fj - half).max(0.0), (fj + half).min((n - 1) as f64));
            out.push(if to - from > 1e-9 {
                (integral(to) - integral(from)) / (to - from)
            } else {
                *value
            });
        }
        std::mem::swap(out, work);
    }
    out.clear();
    out.extend(work.iter().map(|e| e * (1.0 + extra)));
}

/// Contain: the stretch `soft` stands for, as a share of the strand length.
fn bend_reach(soft: f64) -> f64 {
    let soft = finite_or(soft, 0.5).clamp(0.0, 4.0);
    BEND_REACH.0 + (BEND_REACH.1 - BEND_REACH.0) * soft
}

/// Contain: the stretch from its root over which a hair runs into the margin, if the margin
/// does not hold at the root; `None` if it holds there (also for a switch that is not a
/// number). As a share of the strand length.
fn margin_run(soft: f64, root_margin: f64) -> Option<f64> {
    (root_margin < 0.5).then(|| bend_reach(soft) * MARGIN_RUN)
}

/// In how many pieces Contain (mode Bend) has to look at a hair of this strand, at least, so
/// that it misses none of its turns: the finest shape a modifier gives it, as in
/// [`initial_grid`].
fn stack_detail(strand: &Strand) -> f64 {
    let window = |range: f64| if range < 2.0 { 8.0 / range.abs() } else { 0.0 };
    let mut need: f64 = 4.0;
    for m in strand.mods.iter().filter(|m| m.visible) {
        let want = match &m.kind {
            ModifierKind::Wave(p) if p.amp != 0.0 => {
                (p.freq.abs() * (1.0 + p.freq_rand.abs()) * 4.0).max(window(p.range))
            }
            ModifierKind::Frizz(p) if p.amp != 0.0 => (p.freq.abs() * 2.0).max(window(p.range)),
            ModifierKind::Bend(p) if p.angle != 0.0 => {
                p.angle.abs() * (1.0 + p.rand.abs()) / 360.0 * 8.0 * tightest(p.tighten)
            }
            ModifierKind::Clump(p) if p.strength != 0.0 => 2.0 * (p.strength_pts.len() + 1) as f64,
            _ => 0.0,
        };
        need = if want.is_finite() {
            need.max(want)
        } else {
            f64::INFINITY
        };
    }
    need
}

/// Bend: how much tighter than a circular arc of the same angle the spiral of `tighten` is
/// where it turns most (1 for the arc).
fn tightest(tighten: f64) -> f64 {
    1.0 + finite_or(tighten, 0.0).abs().min(1.0)
}

/// Bend with `tighten`: the centre line of a spiral that turns by `total` radians over a
/// stretch of length 1, at the share `u` of that stretch: how far it has gone across and
/// along, and its direction there.
///
/// The direction is `total * ((1 - t) * u + t * u²)`: the turn per length grows evenly from
/// `1 - t` times that of the circular arc at the start to `1 + t` times at the end. The place
/// is the integral of its sine and cosine (Simpson's rule, in steps of at most 0.2 radians
/// of turn).
fn spiral(total: f64, tighten: f64, u: f64) -> (f64, f64, f64) {
    let t = finite_or(tighten, 0.0).clamp(-1.0, 1.0);
    let angle = |v: f64| total * ((1.0 - t) * v + t * v * v);
    let end = angle(u);
    let n = 2 * ((end.abs() * (1.0 + t.abs()) / 0.4).ceil() as usize).clamp(2, 256);
    let step = u / n as f64;
    let (mut across, mut along) = (0.0, 0.0);
    for k in 0..=n {
        let weight = if k == 0 || k == n {
            1.0
        } else if k % 2 == 1 {
            4.0
        } else {
            2.0
        };
        let (sn, cs) = angle(step * k as f64).sin_cos();
        across += weight * sn;
        along += weight * cs;
    }
    (across * step / 3.0, along * step / 3.0, end)
}

/// The centres of a Clump across the strand, in card widths (`MOD-3`).
///
/// Evenly spaced over the width of the strand, one clump in the middle; `centerRand` moves
/// each towards its random place, which is where it lay before the centres could be placed
/// (1 = exactly there; below zero the same distance to the other side of its even place); `translateX` shifts them all by half the width per unit, so a single
/// clump at -1 lies on the left edge of the strand and at 1 on the right edge.
fn clump_centres(p: &ClumpParams, strand: &Strand, hs: f64) -> Vec<f64> {
    let count = if p.count.is_finite() {
        p.count.ceil().clamp(0.0, MAX_CLUMPS as f64) as usize
    } else {
        0
    };
    let seed = strand.seed as f64;
    let shift = finite_or(p.translate_x, 0.0) * strand.spread.abs() / 2.0;
    let rand = finite_or(p.center_rand, 0.0);
    (0..count)
        .map(|j| {
            let random = (hash1(j as f64 * 13.37 + seed + hs) - 0.5) * strand.spread;
            // Exactly the random place at 1: a file from before `centerRand` keeps its
            // centres to the last bit.
            let centre = if rand == 1.0 {
                random
            } else {
                let even = ((j as f64 + 0.5) / count as f64 - 0.5) * strand.spread;
                even + (random - even) * rand
            };
            centre + shift
        })
        .collect()
}

/// Narrows to `f32` without producing infinity (values beyond the `f32` range are clamped).
fn to_f32(v: f64) -> f32 {
    if v.is_nan() {
        0.0
    } else {
        v.clamp(f64::from(f32::MIN), f64::from(f32::MAX)) as f32
    }
}

fn finite_or(v: f64, fallback: f64) -> f64 {
    if v.is_finite() {
        v
    } else {
        fallback
    }
}

/// Where the adaptive subdivision of a strand starts: UV lengths from 0 to 1, the same for
/// all its splines, with a flag for points where the curve has a real corner (no modifier
/// gives a hair one at present: the wave had one where its fade ended, until it got its
/// smooth fade).
///
/// The subdivision halves a segment when its midpoint is off the chord. That test is blind
/// for a shape that returns to the chord at the midpoint (a full wave period, a full turn of
/// a Bend, an S between two points of a custom spline), so the start grid has to be fine
/// enough that no segment holds such a shape: four segments per wave period and per cell of
/// the frizz noise, eight per full turn of a Bend, four per piece of a custom spline, the
/// points of the thickness curve. A strand with nothing that curves starts with one segment.
/// This replaces the former rule of twelve segments per wave period over the whole strand:
/// here it only makes sure that nothing is missed, the tolerance decides how fine a hair gets.
fn initial_grid(strand: &Strand, ctx: &StrandContext, most: usize) -> Vec<(f64, bool)> {
    let mut need: f64 = 1.0;
    let mut breaks: Vec<(f64, bool)> = Vec::new();
    // A window of Position / Range narrower than the strand: its two flanks need points.
    let window = |range: f64| if range < 2.0 { 8.0 / range.abs() } else { 0.0 };
    for m in strand.mods.iter().filter(|m| m.visible) {
        let want = match &m.kind {
            ModifierKind::Wave(p) if p.amp != 0.0 => {
                // The wave fades in over the first quarter and has its full height from
                // there on: a point where the fade ends.
                breaks.push((WAVE_FADE, false));
                // The shortest wave any hair has.
                (p.freq.abs() * (1.0 + p.freq_rand.abs()) * 4.0)
                    .max(window(p.range))
                    .max(4.0)
            }
            ModifierKind::Frizz(p) if p.amp != 0.0 => {
                (p.freq.abs() * 2.0).max(window(p.range)).max(2.0)
            }
            ModifierKind::Bend(p) if p.angle != 0.0 => {
                // Where the arc ends and the hair runs on straight.
                breaks.push((p.end, false));
                (p.angle.abs() * (1.0 + p.rand.abs()) / 360.0 * 8.0 * tightest(p.tighten)).max(2.0)
            }
            ModifierKind::Taper(p) => {
                // The thickness has a corner where the taper starts.
                breaks.push((p.start, false));
                2.0
            }
            ModifierKind::Clump(p) if p.strength != 0.0 => {
                // The strength curve is smooth through its points, like the thickness curve:
                // each piece gets its ends and its middle.
                let mut knots: Vec<f64> = p.strength_pts.iter().map(|q| q.t).collect();
                knots.retain(|t| t.is_finite());
                if !knots.is_empty() && knots.len() <= MAX_INITIAL_SEGMENTS {
                    knots.push(0.0);
                    knots.push(1.0);
                    knots.sort_by(f64::total_cmp);
                    for pair in knots.windows(2) {
                        breaks.push((pair[0], false));
                        breaks.push(((pair[0] + pair[1]) / 2.0, false));
                    }
                }
                2.0
            }
            ModifierKind::Flyaway(p) if p.amp != 0.0 && p.percent > 0.0 => 2.0,
            // A straight slant needs nothing; its bow is one arc over the whole hair.
            ModifierKind::Slant(p) if p.amount != 0.0 && p.bow != 0.0 => 2.0,
            _ => 0.0,
        };
        // Not a number or infinite: the limit.
        need = if want.is_finite() {
            need.max(want)
        } else {
            f64::INFINITY
        };
    }
    if let Some(path) = &ctx.path {
        need = need.max(path.samples.pieces() as f64 * 4.0);
    }
    // The thickness curve is smooth through its points; each piece gets its ends and middle.
    let mut knots: Vec<f64> = strand.thick_pts.iter().map(|p| p.t).collect();
    knots.push(0.0);
    knots.push(1.0);
    knots.retain(|t| t.is_finite());
    knots.sort_by(f64::total_cmp);
    if !strand.thick_pts.is_empty() && strand.thick_pts.len() <= MAX_INITIAL_SEGMENTS {
        for pair in knots.windows(2) {
            breaks.push((pair[0], false));
            breaks.push(((pair[0] + pair[1]) / 2.0, false));
        }
    }

    let n = need
        .ceil()
        .clamp(1.0, most.clamp(1, MAX_INITIAL_SEGMENTS) as f64) as usize;
    let mut grid: Vec<(f64, bool)> = (0..=n).map(|k| (k as f64 / n as f64, false)).collect();
    grid.extend(
        breaks
            .into_iter()
            .filter(|(t, _)| t.is_finite() && *t > 0.0 && *t < 1.0),
    );
    grid.sort_by(|a, b| a.0.total_cmp(&b.0));
    // Points closer than this are one point; a corner flag survives the merge.
    let mut merged: Vec<(f64, bool)> = Vec::with_capacity(grid.len());
    for (t, corner) in grid {
        match merged.last_mut() {
            Some(last) if t - last.0 < 1e-6 => last.1 |= corner,
            _ => merged.push((t, corner)),
        }
    }
    // The tip is exactly 1, whatever was merged into it.
    if let Some(last) = merged.last_mut() {
        last.0 = 1.0;
    }
    merged
}

/// One evaluated point of a hair.
#[derive(Debug, Clone, Copy)]
struct HairPoint {
    t: f64,
    /// Strand coordinates after the modifier stack (the fallback of the next point).
    x: f64,
    y: f64,
    /// Final position in the space of the geometry.
    p: Vec2,
    /// Thickness in per mille.
    th: f64,
    /// The curve has a real corner here: the angle of this joint says nothing about how
    /// the hair turns next to it.
    corner: bool,
    /// The segment that starts here was judged by its midpoint and found fine.
    tested: bool,
    /// The segment that starts here needs no more points, as far as its two ends tell.
    settled: bool,
    /// A segment next to this point is new: measure the joint again (and, while a pass
    /// runs, the same for the pass after it).
    dirty: bool,
    dirty_next: bool,
    /// Length of the segment that starts here.
    len: f64,
    /// What `measure` found at this point.
    turn: f64,
    bend: f64,
}

/// One spline of a strand as a function of the UV length.
struct Hair<'a> {
    strand: &'a Strand,
    ctx: &'a StrandContext,
    profile: &'a ThicknessProfile,
    states: &'a [ModState<'a>],
    off: f64,
    root_v: f64,
    tip_v: f64,
    thick_mul: f64,
    id: f64,
    /// Share of the hair that is left after Contain cut it where it leaves the box of the
    /// strand; 1 for a whole hair. The hair keeps its course and ends earlier.
    trim: f64,
    /// What the Contain modifiers in mode Bend know about this hair, in stack order
    /// ([`ModState::slot`]); filled one after the other, each from the hair as the tables
    /// before it left it.
    tables: Vec<BendTable>,
}

impl Hair<'_> {
    /// Strand coordinates and thickness of the hair after the first `upto` modifiers of the
    /// stack. `s` is the place along the untrimmed hair its course is taken from, `t` the UV
    /// length its thickness is taken from (the two differ for a hair that Contain cut).
    /// `last` are the values of a point before it: non-finite intermediate values fall back
    /// to them.
    fn stack(&self, s: f64, t: f64, upto: usize, last: (f64, f64, f64)) -> (f64, f64, f64) {
        let (strand, ctx) = (self.strand, self.ctx);
        let (w, h) = (ctx.width, ctx.length);
        let amp = strand.amp_k;
        let (last_x, last_y, last_th) = last;
        let fan = 1.0 + (strand.fan - 1.0) * s;
        let mut x = self.off * fan * w;
        // Where the hair is along the strand before anything bends it.
        let along = (self.root_v + (self.tip_v - self.root_v) * s) * h;
        let mut y = along;
        let mut th = self.profile.at(t) * self.thick_mul;
        for st in &self.states[..upto] {
            match st.kind {
                ModifierKind::Clump(p) => {
                    // Each clump may gather at its own height (`curveRand`): its curve is read
                    // earlier or later along the hair, root and tip stay what they are.
                    let at = if p.curve_rand != 0.0 {
                        finite_or(s.powf(st.curve_power), s).clamp(0.0, 1.0)
                    } else {
                        s
                    };
                    let shape = match st.shape {
                        None => at,
                        Some(curve) => curve.at(at).clamp(0.0, 1.0),
                    };
                    let mut centre = st.clump * fan * w;
                    if p.wander != 0.0 {
                        // The centre of the clump sways, more the further from the root.
                        centre += amp
                            * p.wander
                            * w
                            * s
                            * (vnoise(s * p.wander_freq + st.sway) - 0.5)
                            * 2.0;
                    }
                    x += (centre - x)
                        * p.strength
                        * shape.powf(p.bias)
                        * (1.0 - p.rand * st.b)
                        * st.mask;
                }
                ModifierKind::Wave(p) => {
                    let freq = p.freq * (1.0 + (st.c - 0.5) * 2.0 * p.freq_rand);
                    // What the periods are counted along: the hair itself, the strand or
                    // the card (on a custom spline: the whole curve).
                    let place = if p.per >= 1.5 {
                        strand.off_v + along / h * strand.length
                    } else if p.per >= 0.5 {
                        along / h
                    } else {
                        s
                    };
                    x += amp
                        * p.amp
                        * w
                        * (1.0 + (st.a - 0.5) * 2.0 * p.amp_rand)
                        * (TAU_MOCKUP * (freq * place - p.phase + st.b * p.phase_rand)).sin()
                        * wave_fade(s)
                        * mod_envelope(p.pos, p.range, s)
                        * st.mask;
                }
                ModifierKind::Frizz(p) => {
                    let own = vnoise(s * p.freq + st.a * 100.0);
                    // The noise all hairs of the strand have in common.
                    let noise = if p.shared == 0.0 {
                        own
                    } else {
                        own * (1.0 - p.shared) + vnoise(s * p.freq + st.hs + 0.37) * p.shared
                    };
                    x += amp
                        * p.amp
                        * w
                        * s.powf(p.tip_bias)
                        * (noise - 0.5)
                        * 2.0
                        * mod_envelope(p.pos, p.range, s)
                        * (1.0 + (st.b - 0.5) * 2.0 * p.amp_rand)
                        * st.mask;
                }
                ModifierKind::Flyaway(p) => {
                    if st.a < p.percent {
                        let side = if st.b < 0.5 { -1.0 } else { 1.0 };
                        x += amp * w * side * p.amp * s * s * (0.4 + 0.6 * st.c) * st.mask;
                    }
                }
                ModifierKind::Taper(p) => {
                    if t > p.start {
                        let factor = (1.0 - (t - p.start) / (1.0 - p.start + 1e-6))
                            .max(0.0)
                            .powf(p.power);
                        if st.mask == 1.0 {
                            th *= factor;
                        } else {
                            th *= 1.0 + (factor - 1.0) * st.mask;
                        }
                    }
                }
                ModifierKind::Bend(p) => {
                    // Circular arc from Start to End of the strand; the angle is the total
                    // turn over that stretch. Beyond End the hair runs on straight.
                    let s0 = p.start * h;
                    let s1 = p.end * h;
                    let len = s1 - s0;
                    if y > s0 && len >= 1e-9 {
                        let kk = p.angle.to_radians() * (1.0 + (self.id - 0.5) * 2.0 * p.rand)
                            / len
                            * st.mask;
                        if kk.abs() >= 1e-9 {
                            // End at 1 is the arc without an end, as before End existed.
                            let beyond = if p.end < 1.0 { (y - s1).max(0.0) } else { 0.0 };
                            if p.tighten == 0.0 {
                                let ka = kk * (y - beyond - s0);
                                let (sn, cs) = ka.sin_cos();
                                let nx = (1.0 - cs) / kk + x * cs + beyond * sn;
                                y = s0 + sn / kk - x * sn + beyond * cs;
                                x = nx;
                            } else {
                                // A spiral instead of the arc: the same turn in all, spread
                                // unevenly over the stretch.
                                let (across, on, turn) =
                                    spiral(kk * len, p.tighten, (y - beyond - s0) / len);
                                let (sn, cs) = turn.sin_cos();
                                let nx = across * len + x * cs + beyond * sn;
                                y = s0 + on * len - x * sn + beyond * cs;
                                x = nx;
                            }
                        }
                    }
                }
                ModifierKind::Slant(p) => {
                    // Straight to a place beside the hair's own, and an arc on the way.
                    x += amp
                        * p.amount
                        * w
                        * ((st.a - 0.5) * 2.0 * s + p.bow * (st.b - 0.5) * 8.0 * s * (1.0 - s))
                        * st.mask;
                }
                ModifierKind::Contain(p) => {
                    let (mut nx, mut ny) = (x, y);
                    let card = self.card_framed(p);
                    // Mode Bend moves the hair into the box of the strand; mode Cut has
                    // shortened it before it is evaluated (`Hair::trim`).
                    if let Some(table) = self.tables.get(st.slot) {
                        if card {
                            let (across, on) = self.card_frame(p, y);
                            (nx, ny) = table.hold(s, x, y, across, on);
                        } else {
                            let half = (strand.spread * w).abs() / 2.0;
                            (nx, ny) = table.hold(s, x, y, (-half, half), (0.0, h));
                        }
                    }
                    // The margin: the box Contain keeps the hair in is narrower on both
                    // sides, and the strand is squeezed into it across. Squeezing after
                    // holding (or cutting) at the full box is the same as holding at the
                    // narrow one. If the margin does not hold at the root, the hair starts
                    // where it is and runs into the narrow box from there: smoothly, so it
                    // leaves its root in its own direction.
                    let margin = finite_or(p.margin, 0.0).clamp(0.0, 1.0);
                    // With the card as the frame the margin is part of the frame itself.
                    if margin != 0.0 && !card {
                        let share = match margin_run(p.soft, p.root_margin) {
                            Some(run) => {
                                let d = ((self.tip_v - self.root_v) * s / run).abs();
                                if d >= 1.0 {
                                    1.0
                                } else {
                                    // Also for a place that is not a number.
                                    let d = d.max(0.0);
                                    d * d * (3.0 - 2.0 * d)
                                }
                            }
                            None => 1.0,
                        };
                        nx *= 1.0 - margin * share;
                    }
                    if nx != x || ny != y {
                        x += (nx - x) * st.mask;
                        y += (ny - y) * st.mask;
                    }
                }
                ModifierKind::Cut(_) | ModifierKind::Unknown(_) => {}
            }
            // Keep the stack going with sane numbers after an overflow.
            x = finite_or(x, last_x);
            y = finite_or(y, last_y);
        }
        x = finite_or(x, last_x);
        y = finite_or(y, last_y);
        th = finite_or(th, last_th).max(0.0);
        (x, y, th)
    }

    /// Share of the hair, as it is now, at which it leaves the box of the strand after the
    /// first `upto` modifiers; `None` if it stays inside. The hair is looked at in
    /// [`EXIT_SAMPLES`] places, and the place between the last one inside and the first one
    /// outside is narrowed down.
    fn exit(&self, upto: usize, p: &ContainParams) -> Option<f64> {
        let (w, h) = (self.ctx.width, self.ctx.length);
        let half = (self.strand.spread * w).abs() / 2.0;
        let card = self.card_framed(p);
        // A hair that lies on the border is inside.
        let eps = 1e-7 * (w.abs() + h.abs()) + 1e-12;
        let outside = |u: f64| {
            let (x, y, _) = self.stack(u * self.trim, u, upto, (0.0, 0.0, 0.0));
            if card {
                let (across, on) = self.card_frame(p, y);
                return x < across.0 - eps
                    || x > across.1 + eps
                    || y > on.1 + eps
                    || y < on.0 - eps;
            }
            x.abs() > half + eps || y > h + eps || y < -eps
        };
        if outside(0.0) {
            return Some(0.0);
        }
        let mut inside = 0.0;
        for k in 1..=EXIT_SAMPLES {
            let u = k as f64 / EXIT_SAMPLES as f64;
            if outside(u) {
                let mut out = u;
                for _ in 0..20 {
                    let mid = (inside + out) / 2.0;
                    if outside(mid) {
                        out = mid;
                    } else {
                        inside = mid;
                    }
                }
                return Some(inside);
            }
            inside = u;
        }
        None
    }

    /// Contain: the card is the frame, not the box of the strand (`MOD-11`). A strand that
    /// is rotated in its card keeps its own box: the edges of the card do not run along it.
    fn card_framed(&self, p: &ContainParams) -> bool {
        let card_length = match &self.ctx.path {
            Some(path) => path.card_length,
            None => self.ctx.length / self.strand.length,
        };
        p.frame >= 0.5
            && (self.ctx.path.is_some() || self.strand.rot == 0.0)
            && card_length.is_finite()
            && card_length > 0.0
            && self.ctx.width > 0.0
    }

    /// Contain with the card as the frame: where the hair may be at the place `y` along the
    /// strand, in strand coordinates: from … to across, from … to along. The margin of the
    /// modifier keeps a strip along both long edges of the card free.
    ///
    /// A strand in its card has the same limits everywhere: the edges of the card as seen
    /// from the middle of the strand. On a custom spline the hair lies across the curve, so
    /// the limits are where the line across the curve at `y` meets the edges of the card;
    /// along the curve the strand keeps its own length.
    fn card_frame(&self, p: &ContainParams, y: f64) -> ((f64, f64), (f64, f64)) {
        let (strand, ctx) = (self.strand, self.ctx);
        let (w, h) = (ctx.width, ctx.length);
        let inset = finite_or(p.margin, 0.0).clamp(0.0, 1.0) * w / 2.0;
        let Some(path) = &ctx.path else {
            let card_length = h / strand.length;
            let middle = strand.pos * w;
            return (
                (inset - middle, w - inset - middle),
                (
                    -strand.off_v * card_length,
                    (1.0 - strand.off_v) * card_length,
                ),
            );
        };
        let at = path.samples.at(path.start + y / path.samples.total);
        // The point `d` beside the curve is (at.x + at.ty * d, at.y - at.tx * d).
        let (mut lo, mut hi) = (f64::NEG_INFINITY, f64::INFINITY);
        for (from, step, low, high) in [
            (at.x, at.ty, inset, w - inset),
            (at.y, -at.tx, 0.0, path.card_length),
        ] {
            // An edge the line runs along does not limit it.
            if step.abs() > 1e-6 {
                let (a, b) = ((low - from) / step, (high - from) / step);
                lo = lo.max(a.min(b));
                hi = hi.min(a.max(b));
            }
        }
        let half = (strand.spread * w).abs() / 2.0;
        if !(lo.is_finite() && hi.is_finite() && lo < hi) {
            // The curve itself is outside the card here: the box of the strand.
            return ((-half, half), (0.0, h));
        }
        ((lo - path.lateral, hi - path.lateral), (0.0, h))
    }

    /// Contain, mode Bend: looks at the hair as the first `upto` modifiers left it, from its
    /// root to where it ends now, and fills `table` with what it takes to hold it inside the
    /// box of the strand. `detail` is [`stack_detail`] of the strand.
    ///
    /// `soft` sets the reach: how far along the strand the hair gives way before and after a
    /// place where it would leave, from [`BEND_REACH`].0 of the strand length at 0 to
    /// [`BEND_REACH`].1 at 1. The places it is looked at do not depend on the quality or the
    /// interpolation, so the hair has the same shape in all of them. `depth` is how far the
    /// hair stays off the border where it comes closest, as a share of how far it would have
    /// left (0 = it touches).
    fn bend_table(&self, upto: usize, p: &ContainParams, detail: f64, table: &mut BendTable) {
        let (soft, depth) = (p.soft, p.depth);
        table.active = false;
        let (w, h) = (self.ctx.width, self.ctx.length);
        let half = (self.strand.spread * w).abs() / 2.0;
        let end = self.trim;
        if !(end > 0.0 && end.is_finite()) {
            return;
        }
        let reach = bend_reach(soft);
        let extra = finite_or(depth, 0.0).clamp(0.0, BEND_DEPTH_MAX);
        // As a share of this hair, which covers only a part of the strand length.
        let span = ((self.tip_v - self.root_v) * end).abs().max(1e-6);
        let reach = (reach / span).min(1.0);
        let n = finite_or(detail * 8.0, f64::MAX)
            .max(4.0 / reach)
            .ceil()
            .clamp(BEND_SAMPLES.0 as f64, BEND_SAMPLES.1 as f64) as usize;
        table.scale = n as f64 / end;
        table.reach = reach * n as f64;
        table.xs.clear();
        table.ys.clear();
        let mut last = (0.0, 0.0, 0.0);
        for j in 0..=n {
            let s = end * j as f64 / n as f64;
            last = self.stack(s, s, upto, last);
            table.xs.push(last.0);
            table.ys.push(last.1);
        }
        let BendTable {
            active,
            reach,
            x_hi,
            x_lo,
            y_hi,
            y_lo,
            xs,
            ys,
            beyond,
            excess,
            work,
            sums,
            queue,
            ..
        } = table;
        let mut side = |out: &mut Vec<f64>, values: &[f64], sign: f64, limit: f64| {
            if excess_beyond(values, sign, limit, excess) {
                envelope(excess, *reach, extra, out, work, sums, queue);
                *active = true;
            } else {
                out.clear();
            }
        };
        if !self.card_framed(p) {
            side(x_hi, xs, 1.0, half);
            side(x_lo, xs, -1.0, half);
            side(y_hi, ys, 1.0, h);
            side(y_lo, ys, -1.0, 0.0);
            return;
        }
        // The card as the frame. On a custom spline its borders change along the hair: each
        // sample is measured against the borders at its own place.
        let (_, on) = self.card_frame(p, 0.0);
        for (k, sign) in [(1usize, 1.0), (0, -1.0)] {
            beyond.clear();
            beyond.extend(xs.iter().zip(ys.iter()).map(|(x, y)| {
                let (across, _) = self.card_frame(p, *y);
                x - if k == 1 { across.1 } else { across.0 }
            }));
            side(
                if k == 1 { &mut *x_hi } else { &mut *x_lo },
                beyond,
                sign,
                0.0,
            );
        }
        side(y_hi, ys, 1.0, on.1);
        side(y_lo, ys, -1.0, -on.0);
    }

    /// The hair at UV length `t`. `last` are the strand coordinates and the thickness of a
    /// point before it: non-finite intermediate values fall back to them.
    fn eval(&self, t: f64, last: (f64, f64, f64)) -> HairPoint {
        let ctx = self.ctx;
        let h = ctx.length;
        let (x, y, th) = self.stack(t * self.trim, t, self.states.len(), last);

        let p: Vec2 = match &ctx.path {
            Some(path) => path
                .samples
                .at(path.start + y / path.samples.total)
                .offset(path.lateral + x),
            None => [x, y - h / 2.0],
        };
        HairPoint {
            t,
            x,
            y,
            p,
            th,
            corner: false,
            tested: false,
            settled: false,
            dirty: true,
            dirty_next: true,
            len: 0.0,
            turn: -1.0,
            bend: 0.0,
        }
    }
}

/// The limits of [`Tolerance`] in the form the tests need.
struct Limits {
    /// Distance from the chord, and difference of the half width, in document units.
    chord: f64,
    min_length: f64,
    /// The angle limit in radians.
    angle: f64,
    /// Tangent of half the angle limit: the turn at the midpoint of a segment.
    tan_half: f64,
}

impl Limits {
    fn new(tolerance: Tolerance) -> Self {
        let angle = tolerance.max_angle.clamp(0.1, 80.0).to_radians();
        Self {
            chord: tolerance.chord.max(1e-9),
            min_length: tolerance.min_length(),
            angle,
            tan_half: (angle / 2.0).tan(),
        }
    }
}

fn sub(a: Vec2, b: Vec2) -> Vec2 {
    [a[0] - b[0], a[1] - b[1]]
}

fn length(v: Vec2) -> f64 {
    // Not `hypot`: its protection against overflow costs more than the rest of the test.
    (v[0] * v[0] + v[1] * v[1]).sqrt()
}

/// The segment `a`–`b` is fine enough, judged by the true point `m` in its middle. Used where
/// a segment has no neighbour to judge it by.
fn flat(a: &HairPoint, m: &HairPoint, b: &HairPoint, limits: &Limits) -> bool {
    let (am, mb, ab) = (sub(m.p, a.p), sub(b.p, m.p), sub(b.p, a.p));
    let (l_am, l_mb) = (length(am), length(mb));
    if l_am + l_mb <= limits.min_length {
        return true;
    }
    // ‰ of the short side → half width in document units.
    if (m.th - (a.th + b.th) / 2.0).abs() * 0.0005 > limits.chord {
        return false;
    }
    let l_ab = length(ab);
    let off = if l_ab > 1e-12 {
        (ab[0] * am[1] - ab[1] * am[0]).abs() / l_ab
    } else {
        l_am
    };
    if off > limits.chord {
        return false;
    }
    let dot = am[0] * mb[0] + am[1] * mb[1];
    let cross = (am[0] * mb[1] - am[1] * mb[0]).abs();
    !(l_am > 1e-12 && l_mb > 1e-12 && (dot <= 0.0 || cross > limits.tan_half * dot))
}

/// The angle whose sine and cosine are proportional to `cross` (not negative) and `dot`, in
/// radians, within 0.005: enough to count pieces, and far cheaper than the arc tangent.
fn angle_between(cross: f64, dot: f64) -> f64 {
    let approx = |r: f64| r / (1.0 + 0.28 * r * r);
    if dot >= cross {
        if dot > 0.0 {
            approx(cross / dot)
        } else {
            0.0
        }
    } else if dot >= -cross {
        std::f64::consts::FRAC_PI_2 - approx(dot / cross)
    } else {
        std::f64::consts::PI + approx(cross / dot)
    }
}

/// Working memory of [`refine`], reused from hair to hair.
#[derive(Default)]
struct RefineScratch {
    next: Vec<HairPoint>,
}

/// Most pieces one segment is cut into in one pass; the next pass looks again.
const MAX_PIECES_PER_PASS: usize = 8;
/// Passes of the adaptive subdivision, at most. A smooth hair needs two or three: the last
/// one only confirms. A real corner in the curve never calms down, so this needs an end.
const MAX_PASSES: usize = 6;

/// What the hair does at point `m` between its neighbours: how fast its direction turns
/// (radians per document unit; negative: unknown, a corner) and how fast the half width bends
/// (document units per UV length squared).
fn measure(a: &HairPoint, m: &HairPoint, b: &HairPoint, with_width: bool) -> (f64, f64) {
    let bend = if with_width {
        let (dt_a, dt_b) = (m.t - a.t, b.t - m.t);
        // The half width against the straight line between the neighbours.
        let between = a.th + (b.th - a.th) * dt_a / (dt_a + dt_b);
        (m.th - between).abs() * 0.0005 / (dt_a * dt_b)
    } else {
        0.0
    };
    if m.corner {
        return (-1.0, bend);
    }
    let (lu, lv) = (a.len, m.len);
    if lu <= 1e-12 || lv <= 1e-12 {
        return (0.0, bend);
    }
    let (u, v) = (sub(m.p, a.p), sub(b.p, m.p));
    let dot = u[0] * v[0] + u[1] * v[1];
    let cross = (u[0] * v[1] - u[1] * v[0]).abs();
    (angle_between(cross, dot) * 2.0 / (lu + lv), bend)
}

/// Adaptive subdivision of one hair. `pts` holds the evaluated start grid and receives the
/// result. `with_width` is false for a strand whose thickness runs straight from root to
/// tip: then only the curve asks for points.
///
/// Every pass measures the hair at its points: the angle between the two segments at a point
/// says how fast the hair turns there, the difference between its width and the width halfway
/// between its neighbours says how the thickness bends. From that follows for every segment
/// how many pieces it needs to stay inside the tolerance: its turn divided by the angle
/// limit, and the square root of its distance from the curve divided by the chord limit (the
/// distance falls with the square of the piece count). The pieces are added and the next pass
/// measures again where something changed, until no segment asks for more. No evaluated
/// point is thrown away, except the midpoint of a segment that turned out to be straight.
fn refine(
    hair: &Hair<'_>,
    pts: &mut Vec<HairPoint>,
    scratch: &mut RefineScratch,
    limits: &Limits,
    max_points: usize,
    with_width: bool,
) {
    // A single segment has no joint to measure: judge it by its midpoint.
    if pts.len() == 2 {
        let (a, b) = (pts[0], pts[1]);
        let m = hair.eval((a.t + b.t) / 2.0, (a.x, a.y, a.th));
        if flat(&a, &m, &b, limits) {
            return;
        }
        pts.insert(1, m);
    }
    for i in 0..pts.len() - 1 {
        pts[i].len = length(sub(pts[i + 1].p, pts[i].p));
    }
    // Everything is measured in the first pass; after that only what a pass changed.
    for p in pts.iter_mut() {
        (p.dirty, p.dirty_next) = (true, false);
    }
    let (inv_angle, inv_chord) = (1.0 / limits.angle, 1.0 / limits.chord);
    for _ in 0..MAX_PASSES {
        let n = pts.len();
        // Measure where a neighbouring segment is new.
        for i in 1..n - 1 {
            if pts[i].dirty {
                let (turn, bend) = measure(&pts[i - 1], &pts[i], &pts[i + 1], with_width);
                pts[i].turn = turn;
                pts[i].bend = bend;
            }
        }

        let mut added = false;
        let mut room = max_points.saturating_sub(n);
        scratch.next.clear();
        for i in 0..n - 1 {
            let (mut a, b) = (pts[i], pts[i + 1]);
            // Nothing new at either end: the verdict of the last pass stands.
            if a.settled && !a.dirty && !b.dirty {
                scratch.next.push(a);
                continue;
            }
            let (l, dt) = (a.len, b.t - a.t);
            // How fast the hair turns along this segment, judged by its two ends. Where they
            // agree it is their mean: the turn of a smooth curve over the segment. The ends
            // of the hair have no joint and count as "unknown", like a corner.
            let ta = if i == 0 { -1.0 } else { a.turn };
            let tb = if i + 2 == n { -1.0 } else { b.turn };
            let agree = ta.min(tb) >= 0.25 * ta.max(tb);
            let turn = if agree { (ta + tb) / 2.0 } else { ta.max(tb) };
            // Pieces the segment needs, as far as they can be told without a square root:
            // by the angle, and the squares of those by the chord and by the width.
            let total = turn * l;
            let (by_angle, by_chord) = (total * inv_angle, total * l * 0.125 * inv_chord);
            let by_width = a.bend.max(b.bend) * dt * dt * 0.25 * inv_chord;
            let curve_fine = turn >= 0.0 && by_angle <= 1.0 && by_chord <= 1.0;
            let mut pieces = 1.0f64;
            if by_width > 1.0 {
                pieces = by_width.sqrt();
            }
            if l > limits.min_length && !curve_fine {
                if agree {
                    pieces = pieces.max(by_angle).max(by_chord.sqrt());
                } else if !a.tested {
                    // The ends disagree: the hair is straight at one and curved at the other
                    // (the start of a Bend, the flank of a wave), or one of them is the end
                    // of the hair or a corner and says nothing. The midpoint tells whether
                    // the segment bends at all; cutting it by its curved end alone would fill
                    // a straight piece with points.
                    let m = (room > 0).then(|| hair.eval((a.t + b.t) / 2.0, (a.x, a.y, a.th)));
                    match m {
                        Some(mut m) if !flat(&a, &m, &b, limits) => {
                            a.len = length(sub(m.p, a.p));
                            m.len = length(sub(b.p, m.p));
                            (a.dirty_next, a.settled) = (true, false);
                            scratch.next.push(a);
                            scratch.next.push(m);
                            pts[i + 1].dirty_next = true;
                            room -= 1;
                            added = true;
                            continue;
                        }
                        _ => a.tested = true,
                    }
                }
            }
            let pieces = (pieces - 1e-9)
                .ceil()
                .clamp(1.0, MAX_PIECES_PER_PASS as f64) as usize;
            let pieces = pieces.min(room + 1);
            if pieces == 1 {
                a.settled = true;
                scratch.next.push(a);
                continue;
            }
            (a.dirty_next, a.settled) = (true, false);
            let first = scratch.next.len();
            scratch.next.push(a);
            let mut last = (a.x, a.y, a.th);
            for k in 1..pieces {
                let m = hair.eval(a.t + dt * k as f64 / pieces as f64, last);
                last = (m.x, m.y, m.th);
                scratch.next.push(m);
            }
            for k in first..scratch.next.len() {
                let end = if k + 1 < scratch.next.len() {
                    scratch.next[k + 1].p
                } else {
                    b.p
                };
                scratch.next[k].len = length(sub(end, scratch.next[k].p));
            }
            // The joint at the far end has a new neighbour as well.
            pts[i + 1].dirty_next = true;
            room -= pieces - 1;
            added = true;
        }
        scratch.next.push(pts[n - 1]);
        // What changed in this pass is what the next one measures.
        for p in scratch.next.iter_mut() {
            p.dirty = p.dirty_next;
            p.dirty_next = false;
        }
        std::mem::swap(pts, &mut scratch.next);
        if !added {
            return;
        }
    }
}

/// Points of the start grid that are generated together on one thread when a strand is
/// generated in parallel: the splines of a block times the points each starts with.
const PARALLEL_POINTS: usize = 1024;

/// The splines of one block, in index order.
#[derive(Default)]
struct Block {
    attrs: Vec<SplineAttrs>,
    depths: Vec<f64>,
    /// Points of every spline.
    counts: Vec<u32>,
    pos: Vec<[f32; 2]>,
    thick: Vec<f32>,
    ts: Vec<f32>,
}

/// Generates the splines of a strand.
///
/// Hidden modifiers and modifiers of unknown type are not applied. Non-finite intermediate
/// values (possible with extreme parameters such as a negative bias) are replaced by the last
/// finite value, so the result never contains NaN or infinity.
///
/// The interpolation of the context decides where the points of a spline lie, never what
/// curve it follows: every point is the hair evaluated at its UV length, so a finer
/// interpolation adds points on the same curve.
pub fn generate_strand(strand: &Strand, ctx: &StrandContext, quality: Quality) -> StrandGeometry {
    let n = quality.spline_count(strand.count);
    let seed = strand.seed as f64;
    let profile = ThicknessProfile::for_strand(strand);

    let setups: Vec<ModSetup> = strand
        .mods
        .iter()
        .filter(|m| m.visible && m.kind.modifier_type().is_some())
        .map(|m| {
            let hs = f64::from(hash_str(&m.id) % 1000);
            let (centres, shape) = match &m.kind {
                ModifierKind::Clump(p) => (clump_centres(p, strand, hs), clump_shape(p)),
                _ => (Vec::new(), None),
            };
            ModSetup {
                modifier: m,
                hs,
                centres,
                mask: m.kind.mask().and_then(Mask::new),
                shape,
            }
        })
        .collect();

    // UV lengths every spline starts with: the even grid of the fixed interpolation, or the
    // start grid of the adaptive one.
    let adaptive = ctx.interpolation.adaptive;
    let budget = (MAX_SEGMENTS_PER_STRAND / n).clamp(MIN_SPLINE_BUDGET, MAX_SEGMENTS_PER_SPLINE);
    let grid: Vec<(f64, bool)> = if adaptive {
        initial_grid(strand, ctx, budget)
    } else {
        let k_seg = quality.fixed_segments(ctx.interpolation.steps);
        (0..=k_seg)
            .map(|k| (k as f64 / k_seg as f64, false))
            .collect()
    };
    let limits = Limits::new(quality.tolerance());
    let detail = stack_detail(strand);
    // Without points on the thickness curve and without a Taper the width of a hair runs
    // straight from root to tip and needs no points of its own.
    let with_width = !strand.thick_pts.is_empty()
        || setups
            .iter()
            .any(|s| matches!(s.modifier.kind, ModifierKind::Taper(_)));
    // The few points the start grid has for corners and the thickness curve come on top.
    let max_points = budget.max(grid.len() - 1) + 1;

    // Generated in index order, then copied out sorted by depth. A strand with many splines
    // is generated in parallel, in blocks of consecutive splines that are joined in order, so
    // the result does not depend on the threads.
    let block = |range: std::ops::Range<usize>| -> Block {
        let mut out = Block::default();
        let mut states: Vec<ModState> = Vec::with_capacity(setups.len());
        let mut pts: Vec<HairPoint> = Vec::with_capacity(grid.len() * 2);
        let mut scratch = RefineScratch::default();
        // Contain, mode Bend: the tables of the hair at hand and those not in use.
        let mut tables: Vec<BendTable> = Vec::new();
        let mut spare: Vec<BendTable> = Vec::new();
        let (mut marks, mut own_grid): (Vec<f64>, Vec<(f64, bool)>) = (Vec::new(), Vec::new());
        for i in range {
            let fi = i as f64;
            let mut r = Mulberry32::from_f64(seed * 7919.0 + fi * 104_729.0 + 17.0);
            let across = r.next_f64();
            let off = (across - 0.5) * strand.spread;
            // Where the root lies across the strand as it is drawn: 0 = left, 1 = right.
            let across = if strand.spread < 0.0 {
                1.0 - across
            } else {
                across
            };
            let root_v = strand.root_end / 100.0 * r.next_f64().powf(strand.root_bias);
            let mut tip_v =
                1.0 - (1.0 - strand.tip_start / 100.0) * r.next_f64().powf(strand.tip_bias);
            let mut z = r.next_f64();
            let id = r.next_f64();
            let mut val = (r.next_f64() - 0.5) * 2.0;
            let mut hue = (r.next_f64() - 0.5) * 2.0;
            let thick_mul = 1.0 + (r.next_f64() - 0.5) * 2.0 * strand.thick_rand;
            let root_v = finite_or(root_v, 0.0);
            tip_v = finite_or(tip_v, 1.0);

            let mut dead = false;
            let mut slots = 0;
            states.clear();
            for setup in &setups {
                let mut mr = Mulberry32::from_f64(seed * 31.0 + fi * 977.0 + setup.hs);
                let mut st = ModState {
                    kind: &setup.modifier.kind,
                    a: mr.next_f64(),
                    b: mr.next_f64(),
                    c: mr.next_f64(),
                    clump: 0.0,
                    curve_power: 1.0,
                    sway: 0.0,
                    mask: setup.mask.as_ref().map_or(1.0, |m| m.at(across)),
                    hs: setup.hs,
                    shape: setup.shape.as_ref(),
                    slot: usize::MAX,
                };
                match st.kind {
                    ModifierKind::Clump(p) => {
                        // Nearest centre; the mockup starts with distance 9, so centres
                        // further away than that are ignored.
                        let mut best_d = 9.0;
                        let mut best = None;
                        for (j, &cu) in setup.centres.iter().enumerate() {
                            let d = (cu - off).abs();
                            if d < best_d {
                                best_d = d;
                                st.clump = cu;
                                best = Some(j);
                            }
                        }
                        // What the hairs of one clump have in common (`MOD-7`, `COL-9`).
                        let own_way = p.length_rand != 0.0
                            || p.curve_rand != 0.0
                            || p.wander != 0.0
                            || p.color_var != 0.0;
                        if let (Some(j), true) = (best, own_way) {
                            let own = |k: f64| hash1(j as f64 * 7.77 + seed * 0.731 + setup.hs + k);
                            // Its hairs end earlier together.
                            let keep = 1.0 - p.length_rand * own(11.0) * st.mask;
                            if keep.is_finite() {
                                tip_v = root_v + (tip_v - root_v) * keep.clamp(0.0, 1.0);
                            }
                            st.curve_power =
                                finite_or(((own(23.0) - 0.5) * p.curve_rand * 3.0).exp(), 1.0);
                            st.sway = own(37.0) * 100.0;
                            // Its hairs share a brightness and a hue random.
                            let share = finite_or(p.color_var * st.mask, 0.0).clamp(0.0, 1.0);
                            val += ((own(41.0) - 0.5) * 2.0 - val) * share;
                            hue += ((own(53.0) - 0.5) * 2.0 - hue) * share;
                        }
                    }
                    ModifierKind::Cut(p) => {
                        let k = 1.0 - p.amount * st.mask * (1.0 - p.rand * st.a);
                        if k <= 0.0 {
                            dead = true;
                        } else if k.is_finite() {
                            tip_v = root_v + (tip_v - root_v) * k;
                        }
                        if p.max_len < 1.0 {
                            // No hair longer than this share of the strand, most shorter.
                            let most = p.max_len * (1.0 - p.rand * st.c);
                            let most = 1.0 + (most - 1.0) * st.mask;
                            if most.is_finite() && tip_v - root_v > most {
                                tip_v = root_v + most.max(0.0);
                            }
                        }
                    }
                    // Flyaways lie on top of everything else.
                    ModifierKind::Flyaway(p) if st.a < p.percent && st.mask > 0.0 => z = 1.0,
                    ModifierKind::Contain(p) if p.mode >= 0.5 => {
                        st.slot = slots;
                        slots += 1;
                    }
                    _ => {}
                }
                states.push(st);
            }
            if dead {
                // Length Cut above 1 removes the spline completely.
                continue;
            }
            if tip_v < root_v + 0.01 {
                tip_v = root_v + 0.01;
            }

            let mut hair = Hair {
                strand,
                ctx,
                profile: &profile,
                states: &states,
                off,
                root_v,
                tip_v,
                thick_mul,
                id,
                trim: 1.0,
                tables: std::mem::take(&mut tables),
            };
            // Contain, one after the other, each on the hair as the modifiers above left it.
            // Mode Cut: the hair ends where it leaves the box of the strand, and a random
            // share earlier. Mode Bend: the hair is measured against the box.
            for (k, st) in states.iter().enumerate() {
                let ModifierKind::Contain(p) = st.kind else {
                    continue;
                };
                if p.mode >= 0.5 {
                    let mut table = spare.pop().unwrap_or_default();
                    table.active = false;
                    if st.mask > 0.0 {
                        hair.bend_table(k, p, detail, &mut table);
                    }
                    hair.tables.push(table);
                } else if st.mask > 0.0 {
                    if let Some(at) = hair.exit(k, p) {
                        let kept = at * (1.0 - p.rand.clamp(0.0, 1.0) * st.a);
                        hair.trim *= 1.0 - (1.0 - kept) * st.mask;
                    }
                }
            }
            // A whole hair is never dropped here, however short it is.
            if hair.trim != 1.0
                && !(hair.trim.is_finite() && (tip_v - root_v) * hair.trim >= MIN_CUT_LENGTH)
            {
                spare.append(&mut hair.tables);
                tables = std::mem::take(&mut hair.tables);
                continue;
            }
            // Where Contain bends this hair, the hair has turns no other hair of the strand
            // has: it gets start points of its own there.
            marks.clear();
            if adaptive {
                for table in &hair.tables {
                    table.marks(hair.trim, &mut marks);
                }
                // So does a hair that runs from its root into a margin: an S over the run.
                let span = (tip_v - root_v) * hair.trim;
                for st in states.iter() {
                    let ModifierKind::Contain(p) = st.kind else {
                        continue;
                    };
                    let margin = finite_or(p.margin, 0.0).clamp(0.0, 1.0);
                    let Some(run) = margin_run(p.soft, p.root_margin) else {
                        continue;
                    };
                    if margin * st.mask == 0.0
                        || span.partial_cmp(&0.0) != Some(std::cmp::Ordering::Greater)
                        || hair.card_framed(p)
                    {
                        continue;
                    }
                    for k in 1..=MARGIN_MARKS {
                        let t = run * k as f64 / MARGIN_MARKS as f64 / span;
                        if t < 1.0 {
                            marks.push(t);
                        }
                    }
                }
            }
            let start: &[(f64, bool)] = if marks.is_empty() {
                &grid
            } else {
                own_grid.clear();
                own_grid.extend_from_slice(&grid);
                own_grid.extend(marks.iter().map(|t| (*t, false)));
                // Stable: of two points at the same place the one of the grid comes first.
                own_grid.sort_by(|a, b| a.0.total_cmp(&b.0));
                own_grid.dedup_by(|b, a| b.0 - a.0 < 1e-6);
                // The tip stays the last point, exactly at 1.
                if let Some(tip) = own_grid.last_mut() {
                    tip.0 = 1.0;
                }
                &own_grid
            };
            pts.clear();
            let mut last = (0.0, 0.0, 0.0);
            for &(t, corner) in start {
                let mut point = hair.eval(t, last);
                point.corner = corner;
                last = (point.x, point.y, point.th);
                pts.push(point);
            }
            if adaptive {
                refine(
                    &hair,
                    &mut pts,
                    &mut scratch,
                    &limits,
                    max_points,
                    with_width,
                );
            }

            out.counts.push(pts.len() as u32);
            for point in &pts {
                out.pos.push([to_f32(point.p[0]), to_f32(point.p[1])]);
                // ‰ of the short document side → document units.
                out.thick.push(to_f32(point.th * 0.001));
                out.ts.push(point.t as f32);
            }
            out.depths.push(z);
            out.attrs.push(SplineAttrs {
                index: i as u32,
                z: z as f32,
                id: id as f32,
                val: val as f32,
                hue: hue as f32,
            });
            spare.append(&mut hair.tables);
            tables = std::mem::take(&mut hair.tables);
        }
        out
    };
    // Splines per block: few for a strand whose splines are expensive (a long start grid
    // means waves), many for straight hair, where a block must be worth a thread.
    let per_block = (PARALLEL_POINTS / grid.len()).clamp(8, 512);
    let blocks: Vec<Block> = if n <= per_block {
        vec![block(0..n)]
    } else {
        (0..n.div_ceil(per_block))
            .into_par_iter()
            .map(|b| block(b * per_block..((b + 1) * per_block).min(n)))
            .collect()
    };
    let total: usize = blocks.iter().map(|b| b.pos.len()).sum();
    let mut attrs: Vec<SplineAttrs> = Vec::with_capacity(n);
    let mut depths: Vec<f64> = Vec::with_capacity(n);
    let mut starts: Vec<u32> = Vec::with_capacity(n + 1);
    let mut pos: Vec<[f32; 2]> = Vec::with_capacity(total);
    let mut thick: Vec<f32> = Vec::with_capacity(total);
    let mut ts: Vec<f32> = Vec::with_capacity(total);
    for b in blocks {
        let mut at = pos.len() as u32;
        for count in &b.counts {
            starts.push(at);
            at += count;
        }
        pos.extend_from_slice(&b.pos);
        thick.extend_from_slice(&b.thick);
        ts.extend_from_slice(&b.ts);
        attrs.extend_from_slice(&b.attrs);
        depths.extend_from_slice(&b.depths);
    }
    starts.push(pos.len() as u32);

    // Back to front, like the painter's order of the mockup. The sort is stable, so splines
    // with the same depth (all flyaways) keep their index order.
    let mut order: Vec<usize> = (0..attrs.len()).collect();
    order.sort_by(|&a, &b| depths[a].total_cmp(&depths[b]));
    let mut geometry = StrandGeometry {
        space: if ctx.path.is_some() {
            GeometrySpace::CardLocal
        } else {
            GeometrySpace::StrandBox
        },
        starts: Vec::with_capacity(starts.len()),
        positions: Vec::with_capacity(pos.len()),
        thickness: Vec::with_capacity(thick.len()),
        t: Vec::with_capacity(ts.len()),
        splines: Vec::with_capacity(attrs.len()),
    };
    for s in order {
        let range = starts[s] as usize..starts[s + 1] as usize;
        geometry.starts.push(geometry.positions.len() as u32);
        geometry.positions.extend_from_slice(&pos[range.clone()]);
        geometry.thickness.extend_from_slice(&thick[range.clone()]);
        geometry.t.extend_from_slice(&ts[range]);
        geometry.splines.push(attrs[s]);
    }
    geometry.starts.push(geometry.positions.len() as u32);
    geometry
}

#[cfg(test)]
#[path = "generate_tests.rs"]
mod tests;
