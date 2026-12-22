//! The scenes of the strand samples (`samples/strands`): a head with hair cards in one of a
//! few basic shapes ([`Form`]), mapped onto the cards of a project.
//! `examples/make_strand_mesh.rs` writes them as `<project>.glb` next to the project.
//!
//! Every hair card is a strip of quads whose UVs are one card rectangle of the project: the
//! root side of the card lies where the strip starts on the head. Unlike the sample head of
//! `sample.rs` nothing here knows the cards by name: a form takes the cards in the order of
//! the project and says which of them it uses where (the first ones for the dense layers
//! close to the head, the last ones for loose strands on top). Every card is used by at
//! least one strip, or building the scene fails.
//!
//! A project with several material IDs can have one form per ID (`hairline+slick`: baby
//! hairs from the first ID over hair of the second that is combed back into a tail). The
//! hair of every ID then has a material of its own, `M_Hair_<name of the ID>`, in the order
//! of the IDs, so the automatic material slots of the program show each ID on its cards.
//!
//! The head is the one of `sample.rs` with fewer segments and a nose, so one can see where
//! it looks. It stays in the group PBR-Default; the meshes whose names begin with
//! [`HAIR_PREFIX`] are the hair. Forms for short hair cover the scalp with cards that lie on
//! it like shingles ([`cap`]): the viewport draws every mesh of PBR-Default in the same
//! grey, so a painted scalp under the cards would not show.

use fhs_core::Project;
use glam::Vec3;

use super::glb::{write_glb, GlbMaterial, GlbMesh};
use super::sample::{add_nose, head_with, on_head, Island, SampleError, SampleMesh, HEAD_AXES};

/// Material indices of these scenes.
pub const MATERIAL_HEAD: usize = 0;
pub const MATERIAL_HAIR: usize = 1;
/// Name of the hair material: the one material slot of every hair mesh.
pub const SLOT_HAIR: &str = "M_Hair";
/// The names of the hair meshes begin with this; a project puts them into PBR-Hair.
pub const HAIR_PREFIX: &str = "Hair_";

/// The basic shapes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Form {
    /// Long hair with a parting: strips from the parting down both sides and from the crown
    /// down the back, in two layers, and a few loose strands on top.
    Long,
    /// The same, ending at the shoulders.
    Medium,
    /// A bob: short strips all around that end at the jaw, and a fringe.
    Bob,
    /// A fringe over the forehead and nothing else.
    Fringe,
    /// Curtain bangs: wide cards that wrap around the forehead and hang down both sides of
    /// the face. A card holds the lock of the left and of the right side.
    Curtain,
    /// Short hanging coils all over the scalp.
    Coils,
    /// Tufts that stand off the scalp all around.
    Afro,
    /// Baby hairs along the hairline and a few flyaways on top.
    Hairline,
    /// Hair combed back from the hairline into a knot at the back of the head, and a tail
    /// that hangs from it. The last card is for the outer strands of the tail.
    Slick,
    /// Stubble on the cheeks, a beard at the chin, brows and short curly hair on top. The
    /// cards are taken in four equal groups, in this order.
    BeardBrow,
}

impl Form {
    pub const ALL: [Form; 10] = [
        Form::Long,
        Form::Medium,
        Form::Bob,
        Form::Fringe,
        Form::Curtain,
        Form::Coils,
        Form::Afro,
        Form::Hairline,
        Form::Slick,
        Form::BeardBrow,
    ];

    /// The name on the command line of `make_strand_mesh`.
    pub fn name(self) -> &'static str {
        match self {
            Form::Long => "long",
            Form::Medium => "medium",
            Form::Bob => "bob",
            Form::Fringe => "fringe",
            Form::Curtain => "curtain",
            Form::Coils => "coils",
            Form::Afro => "afro",
            Form::Hairline => "hairline",
            Form::Slick => "slick",
            Form::BeardBrow => "beard_brow",
        }
    }

    pub fn parse(name: &str) -> Option<Form> {
        Form::ALL.into_iter().find(|form| form.name() == name)
    }
}

/// One row of a strip across the hair: its points from the left to the right edge, each
/// with the direction that counts as "away from the head" there.
type Row = Vec<(Vec3, Vec3)>;

/// Appends a strip to `mesh`, mapped onto `card`: the first row is the root side of the
/// card. `mirror` swaps left and right of the card.
fn sheet(mesh: &mut SampleMesh, card: &Island, rows: &[Row], mirror: bool) {
    let columns = rows[0].len();
    let middle = |row: &Row| row.iter().map(|(p, _)| *p).sum::<Vec3>() / columns as f32;
    let mut lengths = vec![0.0f32];
    for pair in rows.windows(2) {
        let step = (middle(&pair[1]) - middle(&pair[0])).length();
        lengths.push(lengths[lengths.len() - 1] + step);
    }
    let total = lengths[lengths.len() - 1].max(1e-6);

    let base = mesh.positions.len() as u32;
    for (i, row) in rows.iter().enumerate() {
        let before = &rows[i.saturating_sub(1)];
        let after = &rows[(i + 1).min(rows.len() - 1)];
        for (k, (point, away)) in row.iter().enumerate() {
            let along = after[k].0 - before[k].0;
            let across = row[(k + 1).min(columns - 1)].0 - row[k.saturating_sub(1)].0;
            let mut normal = along.cross(across).normalize_or(*away);
            if normal.dot(*away) < 0.0 {
                normal = -normal;
            }
            let s = k as f32 / (columns - 1) as f32;
            let s = if mirror { 1.0 - s } else { s };
            mesh.push(*point, normal, card.uv(s, lengths[i] / total));
        }
    }
    let columns = columns as u32;
    for i in 0..rows.len() as u32 - 1 {
        for k in 0..columns - 1 {
            let a = base + i * columns + k;
            mesh.quad(a, a + 1, a + columns + 1, a + columns);
        }
    }
}

/// Direction away from the head at a point of its surface.
fn away_at(azimuth: f32, elevation: f32) -> Vec3 {
    let (sa, ca) = azimuth.sin_cos();
    let (se, ce) = elevation.sin_cos();
    Vec3::new(ce * sa, se, ce * ca)
}

/// Lets a centre line fall from its last point: `length` down, swinging slightly outwards.
fn hang(line: &mut Vec<(Vec3, Vec3)>, outward: Vec3, length: f32) {
    if length <= 0.0 {
        return;
    }
    let last = line[line.len() - 1].0;
    let steps = ((length / 0.35).ceil() as usize).clamp(1, 5);
    for i in 1..=steps {
        let f = i as f32 / steps as f32;
        let swing = 0.12 * f * f * length;
        line.push((last + outward * swing - Vec3::Y * (length * f), outward));
    }
}

/// A flat strip along a meridian of the head.
struct Meridian {
    /// Direction around the head in degrees (0 = front, 90 = the head's left side, +X).
    azimuth: f32,
    /// Distance from the head surface as a factor of its radius at the start, and how much
    /// it grows until the strip leaves the head: overlapping strips lie like shingles.
    radius: f32,
    lift: f32,
    /// Elevation where the strip starts and where it leaves the head (radians, 0 = the
    /// equator, π/2 = the crown). `from` below `to` runs upwards.
    from: f32,
    to: f32,
    /// Length of the free-hanging part.
    hang: f32,
    width: f32,
}

fn meridian(m: &Meridian) -> Vec<Row> {
    let azimuth = m.azimuth.to_radians();
    let (sa, ca) = azimuth.sin_cos();
    let outward = Vec3::new(sa, 0.0, ca);
    // Across the strip: horizontal and tangential to the head.
    let across = Vec3::new(ca, 0.0, -sa);
    let steps = (((m.from - m.to).abs() / 0.3).ceil() as usize).clamp(2, 6);
    let mut line: Vec<(Vec3, Vec3)> = (0..=steps)
        .map(|i| {
            let f = i as f32 / steps as f32;
            let e = m.from + (m.to - m.from) * f;
            (
                on_head(azimuth, e, m.radius + m.lift * f),
                away_at(azimuth, e),
            )
        })
        .collect();
    hang(&mut line, outward, m.hang);
    line.iter()
        .map(|(point, away)| {
            vec![
                (*point - across * (m.width / 2.0), *away),
                (*point + across * (m.width / 2.0), *away),
            ]
        })
        .collect()
}

/// A strip from the parting on top of the head down one side. Its middle lies in the plane
/// `z = const` across the head; across its width it follows the head.
struct Slab {
    /// 1 = the head's left side (+X), -1 = its right side.
    side: f32,
    /// Where the plane lies, in head units (0 = through the ears, positive = towards the
    /// face).
    z: f32,
    radius: f32,
    /// Angle from the top at which the strip leaves the head (radians; π/2 = at the height
    /// of the widest place).
    to: f32,
    hang: f32,
    width: f32,
}

fn slab(s: &Slab) -> Vec<Row> {
    // Three columns, each in its own plane: the left edge of the card lies towards the face
    // on the head's left side and towards the back on its right side, as seen from outside.
    let columns: Vec<Vec<(Vec3, Vec3)>> = [0.5f32, 0.0, -0.5]
        .into_iter()
        .map(|offset| {
            let z = s.z + offset * s.side * s.width;
            let rho = (1.0 - (z / HEAD_AXES.z).powi(2)).max(0.0).sqrt();
            let steps = 6;
            let mut line: Vec<(Vec3, Vec3)> = (0..=steps)
                .map(|i| {
                    let theta = s.to * i as f32 / steps as f32;
                    let (st, ct) = theta.sin_cos();
                    let on = Vec3::new(s.side * HEAD_AXES.x * rho * st, HEAD_AXES.y * rho * ct, z);
                    let away = (on / (HEAD_AXES * HEAD_AXES)).normalize_or(Vec3::Y);
                    (on * s.radius, away)
                })
                .collect();
            hang(&mut line, Vec3::new(s.side, 0.0, 0.0), s.hang);
            line
        })
        .collect();
    (0..columns[0].len())
        .map(|i| columns.iter().map(|column| column[i]).collect())
        .collect()
}

/// A wide strip that follows the head around: every column runs down its own meridian.
struct Wrap {
    /// Middle of the strip and its width, in degrees around the head.
    azimuth: f32,
    span: f32,
    radius: f32,
    from: f32,
    to: f32,
    hang: f32,
    columns: usize,
}

fn wrap(w: &Wrap) -> Vec<Row> {
    let azimuths: Vec<f32> = (0..=w.columns)
        .map(|k| (w.azimuth + w.span * (k as f32 / w.columns as f32 - 0.5)).to_radians())
        .collect();
    let steps = 5;
    let mut rows: Vec<Row> = (0..=steps)
        .map(|i| {
            let e = w.from + (w.to - w.from) * i as f32 / steps as f32;
            azimuths
                .iter()
                .map(|azimuth| (on_head(*azimuth, e, w.radius), away_at(*azimuth, e)))
                .collect()
        })
        .collect();
    if w.hang > 0.0 {
        let last = rows[steps].clone();
        let falling = ((w.hang / 0.35).ceil() as usize).clamp(1, 5);
        for i in 1..=falling {
            let f = i as f32 / falling as f32;
            rows.push(
                last.iter()
                    .zip(&azimuths)
                    .map(|((point, _), azimuth)| {
                        let (sa, ca) = azimuth.sin_cos();
                        let outward = Vec3::new(sa, 0.0, ca);
                        let swing = 0.12 * f * f * w.hang;
                        (*point + outward * swing - Vec3::Y * (w.hang * f), outward)
                    })
                    .collect(),
            );
        }
    }
    rows
}

/// A strip that stands off the scalp and droops.
struct Tuft {
    azimuth: f32,
    elevation: f32,
    length: f32,
    width: f32,
    /// 0 = stands straight off the head, 1 = falls over right away.
    droop: f32,
    /// Turn of the strip around its own axis, in radians.
    twist: f32,
}

fn tuft(t: &Tuft) -> Vec<Row> {
    let azimuth = t.azimuth.to_radians();
    let (sa, ca) = azimuth.sin_cos();
    // The root lies a little inside the head.
    let root = on_head(azimuth, t.elevation, 0.985);
    let normal = (root / (HEAD_AXES * HEAD_AXES)).normalize_or(Vec3::Y);
    let flat = Vec3::new(sa, 0.0, ca);
    let side = Vec3::new(ca, 0.0, -sa);
    let up = normal.cross(side).normalize_or(Vec3::Y);
    let across = side * t.twist.cos() + up * t.twist.sin();

    let steps = 4;
    let mut point = root;
    let mut rows: Vec<Row> = Vec::new();
    let mut facing: Option<Vec3> = None;
    for i in 0..=steps {
        let k = (t.droop * i as f32 / steps as f32).min(1.0);
        let along = (normal * (1.0 - k) + (flat * 0.5 - Vec3::Y) * k).normalize_or(normal);
        // The side the strip faces: kept from row to row.
        let mut away = along.cross(across).normalize_or(up);
        let reference = facing.unwrap_or(Vec3::new(0.31, 0.83, 0.47));
        if away.dot(reference) < 0.0 {
            away = -away;
        }
        facing = Some(away);
        rows.push(vec![
            (point - across * (t.width / 2.0), away),
            (point + across * (t.width / 2.0), away),
        ]);
        point += along * (t.length / steps as f32);
    }
    rows
}

/// Elevation of the hairline at a direction around the head (degrees, 0 = front): high over
/// the forehead, down in front of the ears, low at the nape.
fn hairline(azimuth: f32) -> f32 {
    const LINE: [(f32, f32); 7] = [
        (0.0, 0.68),
        (30.0, 0.64),
        (52.0, 0.44),
        (72.0, 0.14),
        (96.0, -0.12),
        (130.0, -0.36),
        (180.0, -0.44),
    ];
    let a = azimuth.rem_euclid(360.0);
    let a = if a > 180.0 { 360.0 - a } else { a };
    for pair in LINE.windows(2) {
        let ((a0, e0), (a1, e1)) = (pair[0], pair[1]);
        if a <= a1 {
            let f = ((a - a0) / (a1 - a0)).clamp(0.0, 1.0);
            // Smooth between the corners.
            let f = f * f * (3.0 - 2.0 * f);
            return e0 + (e1 - e0) * f;
        }
    }
    LINE[LINE.len() - 1].1
}

/// The head of the strand samples: fewer segments than the sample head, with its nose.
fn head() -> SampleMesh {
    let mut mesh = head_with(32, 20, 16);
    add_nose(&mut mesh, 8, 6);
    mesh
}

/// A number between 0 and 1 that depends on `n` only: the same scene every time.
fn noise(n: u32) -> f32 {
    let mut x = n.wrapping_mul(0x9E37_79B9) ^ 0x85EB_CA6B;
    x ^= x >> 15;
    x = x.wrapping_mul(0x2C1B_3C6D);
    x ^= x >> 12;
    x = x.wrapping_mul(0x297A_2D39);
    x ^= x >> 15;
    (x >> 8) as f32 / (1u32 << 24) as f32
}

/// The cards a form works with, in the order of the project.
struct Cards<'a>(&'a [Island]);

impl Cards<'_> {
    /// The card at `index`; an index past the end starts again at the first card.
    fn at(&self, index: usize) -> &Island {
        &self.0[index % self.0.len()]
    }

    /// The card at `index` counted from the last one.
    fn counted_from_end(&self, index: usize) -> &Island {
        &self.0[self.0.len() - 1 - index % self.0.len()]
    }

    fn len(&self) -> usize {
        self.0.len()
    }

    /// The card of the n-th strip of a layer that shows all cards: every third card, and
    /// one further after each round, so that every card has its turn whatever their number.
    fn in_turn(&self, n: usize) -> &Island {
        self.at(n * 3 + n / self.0.len())
    }
}

fn hair(name: &str) -> SampleMesh {
    SampleMesh::new(&format!("{HAIR_PREFIX}{name}"), MATERIAL_HAIR)
}

/// Long hair with a parting. `length` is the free-hanging part of the longest strips.
fn long(cards: &Cards, length: f32) -> Vec<SampleMesh> {
    let mut top = hair("Top");
    let mut back = hair("Back");
    let mut outer = hair("Outer");
    let mut strays = hair("Strays");
    // How many cards the layers share; the last card is for the loose strands on top.
    let layers = cards.len().saturating_sub(1).max(1);

    // From the parting down both sides, from the forehead to behind the ears.
    for (i, z) in [0.54f32, 0.3, 0.06, -0.18].into_iter().enumerate() {
        for side in [1.0f32, -1.0] {
            let turn = i + usize::from(side < 0.0);
            sheet(
                &mut top,
                cards.at(turn % layers),
                &slab(&Slab {
                    side,
                    z,
                    radius: 1.035 + 0.012 * (i % 2) as f32,
                    to: 1.75,
                    hang: length * (0.8 + 0.07 * i as f32),
                    width: 0.42,
                }),
                false,
            );
        }
    }
    // The back of the head, from the crown: a layer close to the head …
    for step in 0..11 {
        sheet(
            &mut back,
            cards.at(step % layers.min(2)),
            &meridian(&Meridian {
                azimuth: 100.0 + step as f32 * 16.0,
                radius: 1.03,
                lift: 0.0,
                from: 1.5,
                to: -0.2,
                hang: length,
                width: 0.42,
            }),
            false,
        );
    }
    // … and one over it that starts lower.
    for step in 0..9 {
        sheet(
            &mut outer,
            cards.at((step + 1) % layers),
            &meridian(&Meridian {
                azimuth: 108.0 + step as f32 * 18.0,
                radius: 1.075,
                lift: 0.0,
                from: 1.05,
                to: -0.25,
                hang: length * 0.9,
                width: 0.42,
            }),
            false,
        );
    }
    // A few thin strands that stand off all around.
    for (i, azimuth) in [58.0f32, 112.0, 160.0, 205.0, 250.0, 302.0]
        .into_iter()
        .enumerate()
    {
        sheet(
            &mut strays,
            cards.counted_from_end(0),
            &meridian(&Meridian {
                azimuth,
                radius: 1.12,
                lift: 0.0,
                from: 1.2,
                to: 0.05,
                hang: length * (0.45 + 0.1 * (i % 2) as f32),
                width: 0.38,
            }),
            i % 2 == 1,
        );
    }
    vec![top, back, outer, strays]
}

/// A bob: the first half of the cards (blunt ends) close to the head, the second half
/// (soft ends) over it and as the fringe, the last card as loose ends.
fn bob(cards: &Cards) -> Vec<SampleMesh> {
    let mut under = hair("Under");
    let mut over = hair("Over");
    let mut fringe = hair("Fringe");
    let mut ends = hair("Ends");
    let half = (cards.len() / 2).max(1);
    let soft = cards.len().saturating_sub(half + 1).max(1);

    for step in 0..15 {
        sheet(
            &mut under,
            cards.at(step % half),
            &meridian(&Meridian {
                azimuth: 54.0 + step as f32 * 18.0,
                radius: 1.03,
                lift: 0.0,
                from: 1.5,
                to: -0.3,
                hang: 0.3,
                width: 0.44,
            }),
            false,
        );
    }
    for step in 0..14 {
        sheet(
            &mut over,
            cards.at(half + step % soft),
            &meridian(&Meridian {
                azimuth: 63.0 + step as f32 * 18.0,
                radius: 1.075,
                lift: 0.0,
                from: 1.1,
                to: -0.2,
                hang: 0.22,
                width: 0.44,
            }),
            false,
        );
    }
    for step in 0..6 {
        sheet(
            &mut fringe,
            cards.at(half + (step + 1) % soft),
            &meridian(&Meridian {
                azimuth: -42.5 + step as f32 * 17.0,
                radius: 1.04 + 0.012 * (step % 2) as f32,
                lift: 0.0,
                from: 1.52,
                to: 0.4,
                hang: 0.14,
                width: 0.36,
            }),
            false,
        );
    }
    for (i, azimuth) in [70.0f32, 130.0, 180.0, 230.0, 290.0]
        .into_iter()
        .enumerate()
    {
        sheet(
            &mut ends,
            cards.counted_from_end(0),
            &meridian(&Meridian {
                azimuth,
                radius: 1.115,
                lift: 0.0,
                from: 1.0,
                to: -0.1,
                hang: 0.2,
                width: 0.4,
            }),
            i % 2 == 1,
        );
    }
    vec![under, over, fringe, ends]
}

/// A fringe over the forehead: two layers, the cards in turn. Behind it the same cards lie
/// on the scalp as short hair, so the head is not bald behind its fringe.
fn fringe(cards: &Cards) -> Vec<SampleMesh> {
    let mut under = hair("Fringe_Under");
    let mut over = hair("Fringe_Over");
    let mut short = hair("Short");
    cap(
        &mut short,
        |n| cards.at(n),
        &Shingles {
            length: 0.7,
            width: 0.4,
            lift: 0.06,
            step: 0.55,
            hang: 0.0,
            spacing: 0.72,
        },
    );
    for step in 0..7 {
        sheet(
            &mut under,
            cards.at(step),
            &meridian(&Meridian {
                azimuth: -51.0 + step as f32 * 17.0,
                radius: 1.04,
                lift: 0.03,
                from: 1.46,
                to: 0.34,
                hang: 0.16,
                width: 0.4,
            }),
            false,
        );
    }
    for step in 0..6 {
        sheet(
            &mut over,
            cards.at(step + 1),
            &meridian(&Meridian {
                azimuth: -42.5 + step as f32 * 17.0,
                radius: 1.08,
                lift: 0.03,
                from: 1.53,
                to: 0.48,
                hang: 0.1,
                width: 0.4,
            }),
            false,
        );
    }
    vec![under, over, short]
}

/// Curtain bangs: every card once in the middle of the forehead, the widest one closest to
/// the head, and the last cards again further back on both sides.
fn curtain(cards: &Cards) -> Vec<SampleMesh> {
    let mut bangs = hair("Curtain");
    let layers = cards.len();
    for layer in 0..layers {
        let f = layer as f32 / layers.max(2) as f32;
        sheet(
            &mut bangs,
            cards.at(layer),
            &wrap(&Wrap {
                azimuth: 0.0,
                span: 116.0 - 30.0 * f,
                // Clear of the layers of long hair, which may lie under the bangs.
                radius: 1.095 + 0.03 * layer as f32,
                from: 1.3 + 0.2 * f,
                // Along the head to below its widest place, so the free ends clear the cheeks.
                to: -0.12 + 0.1 * f,
                hang: 0.5 - 0.2 * f,
                columns: 8,
            }),
            false,
        );
    }
    vec![bangs]
}

/// How the strips of a [`cap`] lie.
struct Shingles {
    /// Length of a strip along the head, as an angle of elevation, and its width.
    length: f32,
    width: f32,
    /// How far the end of a strip stands off the head, as a share of its radius.
    lift: f32,
    /// Distance from one ring of strips to the next, as a share of the length: small for
    /// cards whose hair is short or thin, so that the rings cover each other.
    step: f32,
    /// A strip that reaches the hairline before its length is used up hangs free from
    /// there, by this share of what is left.
    hang: f32,
    /// Distance between neighbouring strips of a ring, as a share of the width.
    spacing: f32,
}

/// Short strips that lie on the scalp like shingles, in rings from the crown down to the
/// hairline: a cap of hair. `pick` says which card the n-th strip shows.
fn cap<'a>(mesh: &mut SampleMesh, pick: impl Fn(usize) -> &'a Island, shape: &Shingles) {
    let mut count = 0usize;
    let mut ring = 0u32;
    let mut elevation = 1.36f32;
    while elevation > -0.5 {
        let around = std::f32::consts::TAU * elevation.cos() * 0.9;
        let strips = ((around / (shape.width * shape.spacing)).ceil() as u32).max(4);
        for i in 0..strips {
            let seed = ring * 211 + i;
            let azimuth = (i as f32 + 0.5 * (ring % 2) as f32 + 0.3 * (noise(seed) - 0.5)) * 360.0
                / strips as f32;
            let from = elevation + 0.1 + 0.08 * (noise(seed + 17) - 0.5);
            // Not far over the hairline.
            let to = (from - shape.length).max(hairline(azimuth) - 0.1);
            let on_head = from - to;
            if on_head < shape.length * 0.3 {
                continue;
            }
            let share = on_head / shape.length;
            sheet(
                mesh,
                pick(count),
                &meridian(&Meridian {
                    azimuth,
                    radius: 1.012 + 0.012 * noise(seed + 31),
                    lift: shape.lift * share,
                    from,
                    to,
                    hang: shape.hang * (shape.length - on_head),
                    width: shape.width,
                }),
                count % 2 == 1,
            );
            count += 1;
        }
        elevation -= shape.length * shape.step;
        ring += 1;
    }
}

/// Tufts all over the scalp, two crossed strips each, about `spacing` apart. `droop` 0 lets
/// them stand, 1 and more lets them fall. `pick` says which card the n-th strip shows.
fn tufts<'a>(
    mesh: &mut SampleMesh,
    pick: impl Fn(usize) -> &'a Island,
    spacing: f32,
    length: f32,
    width: f32,
    droop: f32,
) {
    let mut count = 0u32;
    let mut ring = 0u32;
    let mut elevation = 1.38f32;
    while elevation > -0.5 {
        let around = std::f32::consts::TAU * elevation.cos() * 0.9;
        let tufts = ((around / spacing).round() as u32).max(3);
        for i in 0..tufts {
            let seed = ring * 97 + i;
            let azimuth = (i as f32 + 0.5 * (ring % 2) as f32 + 0.5 * (noise(seed) - 0.5)) * 360.0
                / tufts as f32;
            let elevation = elevation + 0.3 * spacing * (noise(seed + 7) - 0.5);
            // Only where hair grows.
            if elevation < hairline(azimuth) + 0.04 {
                continue;
            }
            let twist = (noise(count * 3 + 11) - 0.5) * 1.2;
            for (turn, mirror) in [(0.0, false), (std::f32::consts::FRAC_PI_2, true)] {
                sheet(
                    mesh,
                    pick(count as usize * 2 + usize::from(mirror)),
                    &tuft(&Tuft {
                        azimuth,
                        elevation,
                        length: length * (0.85 + 0.3 * noise(count * 5 + 3)),
                        width,
                        droop,
                        twist: twist + turn,
                    }),
                    mirror,
                );
            }
            count += 1;
        }
        elevation -= spacing / 0.95;
        ring += 1;
    }
}

/// Baby hairs along the hairline. The cards in pairs: short ones for the forehead, curved
/// ones for the temples, long ones in front of the ears and at the nape, the last ones as
/// single flyaways on top.
fn hairline_wisps(cards: &Cards) -> Vec<SampleMesh> {
    let mut front = hair("Hairline_Front");
    let mut sides = hair("Hairline_Sides");
    let mut nape = hair("Hairline_Nape");
    let mut flyaways = hair("Flyaways");
    let pair = |index: usize, turn: usize| cards.at(index * 2 + turn % 2);

    // Forehead: short hairs that lie forwards, over the edge of the scalp.
    for step in 0..7 {
        let azimuth = -39.0 + step as f32 * 13.0;
        let line = hairline(azimuth);
        sheet(
            &mut front,
            pair(0, step),
            &meridian(&Meridian {
                azimuth,
                radius: 1.012,
                lift: 0.09,
                from: line + 0.12,
                to: line - 0.34,
                hang: 0.0,
                width: 0.34,
            }),
            step % 2 == 1,
        );
    }
    // Temples: the curved hairs, each curving towards the face.
    for side in [1.0f32, -1.0] {
        for step in 0..2 {
            let azimuth = side * (50.0 + step as f32 * 13.0);
            let line = hairline(azimuth);
            sheet(
                &mut sides,
                pair(1, usize::from(side < 0.0)),
                &meridian(&Meridian {
                    azimuth,
                    radius: 1.014,
                    lift: 0.09,
                    from: line + 0.14,
                    to: line - 0.38,
                    hang: 0.0,
                    width: 0.34,
                }),
                false,
            );
        }
        // In front of the ears: long wisps that hang.
        for step in 0..2 {
            let azimuth = side * (76.0 + step as f32 * 12.0);
            let line = hairline(azimuth);
            sheet(
                &mut sides,
                pair(2, step + usize::from(side < 0.0)),
                &meridian(&Meridian {
                    azimuth,
                    radius: 1.016,
                    lift: 0.07,
                    from: line + 0.16,
                    to: line - 0.2,
                    hang: 0.36,
                    width: 0.32,
                }),
                side < 0.0,
            );
        }
    }
    // Nape: wisps that hang down the neck.
    for step in 0..9 {
        let azimuth = 108.0 + step as f32 * 18.0;
        let line = hairline(azimuth);
        sheet(
            &mut nape,
            if step % 3 == 0 {
                pair(2, step)
            } else {
                pair(3, step)
            },
            &meridian(&Meridian {
                azimuth,
                radius: 1.014,
                lift: 0.07,
                from: line + 0.16,
                to: line - 0.12,
                hang: 0.34,
                width: 0.32,
            }),
            step % 2 == 1,
        );
    }
    // Single hairs that stand off the top of the head.
    for (i, (azimuth, elevation)) in [
        (20.0f32, 1.15f32),
        (150.0, 1.0),
        (250.0, 1.2),
        (320.0, 0.95),
    ]
    .into_iter()
    .enumerate()
    {
        sheet(
            &mut flyaways,
            if i % 2 == 0 {
                pair(3, i / 2)
            } else {
                pair(2, i / 2)
            },
            &tuft(&Tuft {
                azimuth,
                elevation,
                length: 0.5,
                width: 0.28,
                droop: 0.75,
                twist: 0.3 * i as f32,
            }),
            false,
        );
    }
    // A project with more cards than these four pairs: the others stand on top as well.
    for index in 8..cards.len() {
        let n = index as u32;
        sheet(
            &mut flyaways,
            cards.at(index),
            &tuft(&Tuft {
                azimuth: 360.0 * noise(n * 5 + 1),
                elevation: 0.8 + 0.5 * noise(n * 5 + 2),
                length: 0.5,
                width: 0.28,
                droop: 0.75,
                twist: noise(n * 5 + 3),
            }),
            false,
        );
    }
    vec![front, sides, nape, flyaways]
}

/// A small card on the head: rooted at a point of its surface, it grows along the surface.
struct Patch {
    azimuth: f32,
    elevation: f32,
    /// Direction of growth in degrees: 0 = down the head, positive = turned towards the
    /// head's left side.
    turn: f32,
    length: f32,
    width: f32,
    radius: f32,
    /// How far the tip stands off the head, as a share of its radius.
    lift: f32,
}

fn patch(p: &Patch) -> Vec<Row> {
    let azimuth = p.azimuth.to_radians();
    let root = on_head(azimuth, p.elevation, 1.0);
    let normal_at = |on: Vec3| (on / (HEAD_AXES * HEAD_AXES)).normalize_or(Vec3::Y);
    let away = normal_at(root);
    let down = (on_head(azimuth, p.elevation - 0.01, 1.0) - root).normalize_or(-Vec3::Y);
    let side = away.cross(down).normalize_or(Vec3::X);
    let (st, ct) = p.turn.to_radians().sin_cos();
    let along = down * ct + side * st;
    let across = along.cross(away).normalize_or(side);
    let steps = 2;
    (0..=steps)
        .map(|i| {
            let f = i as f32 / steps as f32;
            // Back onto the ellipsoid: the card follows the head.
            let on = ((root + along * (p.length * f)) / HEAD_AXES).normalize() * HEAD_AXES;
            // The root lies just under the skin: the edge of the card, where all its hairs
            // begin in one line, is hidden, and the hair grows out of the head.
            let sunk = if i == 0 { 0.018 } else { 0.0 };
            let point = on * (p.radius + p.lift * f - sunk);
            let away = normal_at(on);
            vec![
                (point - across * (p.width / 2.0), away),
                (point + across * (p.width / 2.0), away),
            ]
        })
        .collect()
}

/// How deep a place of the face lies inside the beard: `None` outside of it, 0 at its edge,
/// 1 well inside. The beard covers the chin and the jaw, the cheeks below a line from the
/// corner of the mouth up to the ear, and the sideburns; the mouth and the upper lip (the
/// moustache has cards of its own) stay free.
fn beard_depth(azimuth: f32, elevation: f32) -> Option<f32> {
    const TOP: f32 = 0.06;
    const BOTTOM: f32 = -1.2;
    // Height of the corners of the mouth.
    const MOUTH: f32 = -0.48;
    let a = azimuth.abs();
    if !(BOTTOM..=TOP).contains(&elevation) || a > 86.0 {
        return None;
    }
    let from_cheek_line = if elevation > MOUTH {
        // The cheek line: 24 degrees beside the mouth, 70 degrees at the top of the sideburn.
        let up = (elevation - MOUTH) / (TOP - MOUTH);
        let line = 24.0 + 46.0 * up;
        if a < line {
            return None;
        }
        (a - line) / 7.0
    } else {
        // Under the mouth the beard closes; it narrows towards the neck.
        let down = (MOUTH - elevation) / (MOUTH - BOTTOM);
        if a > 86.0 - 30.0 * down {
            return None;
        }
        // The lips stay free.
        if a < 15.0 && elevation > -0.66 {
            return None;
        }
        1.0
    };
    let from_top = (TOP - elevation) / 0.2;
    let from_neck = (elevation - BOTTOM) / 0.2;
    Some(from_cheek_line.min(from_top).min(from_neck).clamp(0.0, 1.0))
}

/// Stubble, beard, short curly hair and brows: the cards in four groups. A quarter of them
/// each for stubble, beard and (the last ones) brows; the hair on top takes what is left.
fn beard_brow(cards: &Cards) -> Vec<SampleMesh> {
    let group = (cards.len() / 4).max(1);
    let top_cards = cards.len().saturating_sub(3 * group).max(1);
    let of = |g: usize, i: usize| match g {
        2 => cards.at(2 * group + i % top_cards),
        3 => cards.counted_from_end(group - 1 - i % group),
        _ => cards.at(g * group + i % group),
    };
    let mut stubble = hair("Stubble");
    let mut beard = hair("Beard");
    let mut brows = hair("Brows");

    // The beard: small cards scattered over the beard zone, each a little turned, so that
    // their roots form no lines. Deep inside the zone the dense beard cards, towards its
    // edges (the cheek line, the neck) the thin ones and then the stubble, which is shorter.
    let mut n = 0u32;
    let mut row = 0u32;
    let mut elevation = 0.06f32;
    while elevation > -1.2 {
        let around = (elevation.cos() * 0.9).max(0.2);
        let step = (0.105 / around).to_degrees();
        let mut azimuth = -86.0 + step * noise(row * 53 + 9);
        while azimuth <= 86.0 {
            n += 1;
            let a = azimuth + step * 0.4 * (noise(n * 13) - 0.5);
            let e = elevation + 0.05 * (noise(n * 7 + 1) - 0.5);
            azimuth += step;
            let Some(depth) = beard_depth(a, e) else {
                continue;
            };
            // Down the face; on the cheeks a little towards the chin.
            let lean = if e > -0.6 { -18.0 * a.signum() } else { 0.0 };
            let turn = lean + 26.0 * (noise(n * 3 + 2) - 0.5);
            let pick = n as usize;
            let (mesh, card, length, lift) = if depth < 0.18 {
                (&mut stubble, of(0, 2 + pick % 2), 0.16, 0.012)
            } else if depth < 0.4 {
                (&mut stubble, of(0, pick % 2), 0.18, 0.015)
            } else if depth < 0.65 || pick.is_multiple_of(6) {
                (&mut beard, of(1, 2 + pick % 2), 0.24, 0.03)
            } else {
                (&mut beard, of(1, pick % 2), 0.26, 0.04)
            };
            sheet(
                mesh,
                card,
                &patch(&Patch {
                    azimuth: a,
                    elevation: e,
                    turn,
                    length,
                    width: 0.21,
                    radius: 1.006 + 0.008 * noise(n * 5 + 4),
                    lift,
                }),
                n % 2 == 1,
            );
        }
        elevation -= 0.06;
        row += 1;
    }
    // The moustache: from under the nose outwards and down, on both sides. The cards of a
    // group lean to one side and to the other in turn; only those that lean the same way are
    // used here, mirrored on one side, so the hair of both halves sweeps outwards.
    for side in [1.0f32, -1.0] {
        for step in 0..5usize {
            sheet(
                &mut beard,
                of(1, (step % 2) * 2),
                &patch(&Patch {
                    azimuth: side * (2.5 + 4.6 * step as f32),
                    elevation: -0.375 - 0.012 * step as f32,
                    turn: side * (22.0 + 9.0 * step as f32),
                    length: 0.2,
                    width: 0.16,
                    radius: 1.008 + 0.004 * step as f32,
                    lift: 0.04,
                }),
                side < 0.0,
            );
        }
    }
    // Brows: four cards each, from the nose outwards, the hair growing upwards. The cards
    // of the last group lean to one side and to the other in turn; each is laid so that it
    // leans outwards.
    for side in [1.0f32, -1.0] {
        for step in 0..4 {
            let azimuth = side * (8.5 + step as f32 * 7.0);
            // A slight arc: highest in the middle of the brow.
            let low = 0.3 - 0.022 * (step as f32 - 1.5).powi(2);
            let leans_right = step % 2 == 0;
            sheet(
                &mut brows,
                of(3, step),
                &meridian(&Meridian {
                    azimuth,
                    radius: 1.008 + 0.004 * step as f32,
                    lift: 0.012,
                    from: low,
                    to: low + 0.17,
                    hang: 0.0,
                    width: 0.2,
                }),
                leans_right != (side > 0.0),
            );
        }
    }
    // Short curly hair on top: the third group, as a cap on the scalp.
    let mut top = hair("Top");
    cap(
        &mut top,
        // Mostly the dense cards of the group: the thin ones alone would leave the scalp bare.
        |n| {
            if top_cards <= 4 {
                of(2, [0, 0, 1, 0, 1, 2, 0, 1, 3][n % 9])
            } else {
                of(2, n)
            }
        },
        &Shingles {
            length: 0.42,
            width: 0.4,
            lift: 0.1,
            step: 0.2,
            hang: 0.0,
            spacing: 0.6,
        },
    );
    vec![stubble, beard, brows, top]
}

/// Short coils: cards that lie on the scalp in layers, their ends standing off; where the
/// hair ends at the nape and over the forehead they hang free.
fn coils(cards: &Cards) -> Vec<SampleMesh> {
    let mut mesh = hair("Coils");
    cap(
        &mut mesh,
        |n| cards.in_turn(n),
        &Shingles {
            length: 0.85,
            width: 0.4,
            lift: 0.2,
            step: 0.3,
            hang: 0.6,
            spacing: 0.5,
        },
    );
    vec![mesh]
}

/// Kinky hair: a cap of cards whose ends stand far off the scalp, and tufts that stand
/// straight off it for the round outline.
fn afro(cards: &Cards) -> Vec<SampleMesh> {
    let mut under = hair("Cap");
    let mut over = hair("Tufts");
    cap(
        &mut under,
        |n| cards.in_turn(n),
        &Shingles {
            length: 0.6,
            width: 0.42,
            lift: 0.3,
            step: 0.4,
            hang: 0.0,
            spacing: 0.6,
        },
    );
    tufts(&mut over, |n| cards.in_turn(n + 1), 0.42, 0.42, 0.42, 0.25);
    vec![under, over]
}

/// A strip on the head from one point of its surface to another, along the shortest way.
fn across_head(from: Vec3, to: Vec3, radius: f32, width: f32) -> Vec<Row> {
    // The way is a great circle of the sphere the head ellipsoid is a stretched copy of.
    let (a, b) = ((from / HEAD_AXES).normalize(), (to / HEAD_AXES).normalize());
    let angle = a.dot(b).clamp(-1.0, 1.0).acos();
    let steps = ((angle / 0.3).ceil() as usize).clamp(2, 8);
    let line: Vec<Vec3> = (0..=steps)
        .map(|i| {
            let f = i as f32 / steps as f32;
            let on = if angle < 1e-4 {
                a
            } else {
                (a * ((1.0 - f) * angle).sin() + b * (f * angle).sin()) / angle.sin()
            };
            on * HEAD_AXES
        })
        .collect();
    line.iter()
        .enumerate()
        .map(|(i, on)| {
            let away = (*on / (HEAD_AXES * HEAD_AXES)).normalize_or(Vec3::Y);
            let along = line[(i + 1).min(steps)] - line[i.saturating_sub(1)];
            let side = along.cross(away).normalize_or(Vec3::X);
            let point = *on * radius;
            vec![
                (point - side * (width / 2.0), away),
                (point + side * (width / 2.0), away),
            ]
        })
        .collect()
}

/// Hair combed back: strips from the hairline all around to a knot at the back of the
/// head, and a tail that hangs from the knot. The cards in turn; the last card is for the
/// outer strands of the tail.
fn slick(cards: &Cards) -> Vec<SampleMesh> {
    let mut back = hair("Slick");
    let mut tail = hair("Tail");
    let layers = cards.len().saturating_sub(1).max(1);
    let knot = on_head(std::f32::consts::PI, 0.5, 1.0);

    // Many narrow strips: the hairline is a slanted line, and every strip starts square.
    for step in 0..40u32 {
        let azimuth = -175.5 + step as f32 * 9.0;
        let start = on_head(azimuth.to_radians(), hairline(azimuth) + 0.02, 1.0);
        sheet(
            &mut back,
            cards.at(step as usize % layers),
            &across_head(start, knot, 1.022 + 0.014 * noise(step * 7 + 5), 0.27),
            step % 2 == 1,
        );
    }
    // The tail: a bundle of strips around the knot that face outwards and fall.
    let behind = Vec3::new(0.0, 0.0, -1.0);
    for i in 0..6usize {
        let (st, ct) = (i as f32 * 60.0 + 30.0).to_radians().sin_cos();
        // The side the strip faces, and the direction across it.
        let away = Vec3::new(ct, 0.0, -st.abs() * 0.6 - 0.4).normalize();
        let side = Vec3::Y.cross(away).normalize();
        let centre = knot * 1.03 + behind * 0.16 + Vec3::new(ct, 0.0, st) * 0.07;
        let mut line = vec![
            (knot * 1.03 + (centre - knot * 1.03) * 0.3, away),
            (centre, away),
        ];
        hang(&mut line, away * 0.5, 1.3 - 0.1 * (i % 3) as f32);
        let rows: Vec<Row> = line
            .iter()
            .map(|(point, away)| vec![(*point - side * 0.12, *away), (*point + side * 0.12, *away)])
            .collect();
        // Two of the six show the last card, the loose strands.
        let card = if i % 3 == 2 {
            cards.counted_from_end(0)
        } else {
            cards.at(i % layers)
        };
        sheet(&mut tail, card, &rows, i % 2 == 1);
    }
    vec![back, tail]
}

/// The card rectangles of the material IDs of a project in its order, with their names.
fn islands_of(project: &Project) -> Vec<Vec<(String, Island)>> {
    project
        .materials
        .iter()
        .map(|material| {
            material
                .cards
                .iter()
                .map(|card| {
                    (
                        card.name.clone(),
                        Island {
                            frame: card.frame(),
                            doc_size: material.size(),
                        },
                    )
                })
                .collect()
        })
        .collect()
}

/// Name of the hair material of the `index`-th form of a scene with `forms` forms.
fn slot_name(project: &Project, forms: usize, index: usize) -> String {
    if forms == 1 {
        SLOT_HAIR.to_owned()
    } else {
        format!("{SLOT_HAIR}_{}", project.materials[index].name)
    }
}

/// Builds the head and the hair meshes for the cards of `project`. With one form, all
/// cards of the project are its cards; with one form per material ID, each form takes the
/// cards of its ID and its meshes get the hair material of that ID (`MATERIAL_HAIR` plus
/// the index of the ID). Fails if the project has no cards, if the number of forms fits
/// neither, or if a card is used by no hair card.
pub fn scene(project: &Project, forms: &[Form]) -> Result<Vec<SampleMesh>, SampleError> {
    let by_id = islands_of(project);
    if by_id.iter().all(Vec::is_empty) {
        return Err(SampleError::NoCards);
    }
    let groups: Vec<Vec<(String, Island)>> = match forms.len() {
        1 => vec![by_id.into_iter().flatten().collect()],
        n if n == by_id.len() => by_id,
        n => return Err(SampleError::Forms(n, by_id.len())),
    };
    let mut meshes = vec![head()];
    for (index, (form, named)) in forms.iter().zip(&groups).enumerate() {
        if named.is_empty() {
            return Err(SampleError::NoCards);
        }
        let islands: Vec<Island> = named.iter().map(|(_, island)| *island).collect();
        let cards = Cards(&islands);
        let mut hair = match form {
            Form::Long => long(&cards, 1.6),
            Form::Medium => long(&cards, 0.95),
            Form::Bob => bob(&cards),
            Form::Fringe => fringe(&cards),
            Form::Curtain => curtain(&cards),
            Form::Coils => coils(&cards),
            Form::Afro => afro(&cards),
            Form::Hairline => hairline_wisps(&cards),
            Form::Slick => slick(&cards),
            Form::BeardBrow => beard_brow(&cards),
        };
        for (name, island) in named {
            let used = hair.iter().flat_map(|mesh| &mesh.uvs).any(|uv| {
                island.frame.contains([
                    f64::from(uv.x) * island.doc_size[0],
                    f64::from(uv.y) * island.doc_size[1],
                ])
            });
            if !used {
                return Err(SampleError::UnusedCard(name.clone()));
            }
        }
        for mesh in &mut hair {
            mesh.material = MATERIAL_HAIR + index;
        }
        meshes.extend(hair.into_iter().filter(|mesh| !mesh.indices.is_empty()));
    }
    // Two forms may name a mesh alike: the later one gets a number.
    for i in 1..meshes.len() {
        let same = meshes[..i]
            .iter()
            .filter(|m| m.name == meshes[i].name)
            .count();
        if same > 0 {
            meshes[i].name = format!("{}_{}", meshes[i].name, same + 1);
        }
    }
    Ok(meshes)
}

/// The materials of these scenes: [`MATERIAL_HEAD`], then from [`MATERIAL_HAIR`] on one
/// hair material per form.
pub fn materials(project: &Project, forms: usize) -> Vec<GlbMaterial> {
    let mut materials = vec![GlbMaterial {
        name: "M_Head".to_owned(),
        base_color: [0.6, 0.58, 0.56, 1.0],
        roughness: 0.6,
        double_sided: false,
    }];
    for index in 0..forms.max(1) {
        materials.push(GlbMaterial {
            name: slot_name(project, forms.max(1), index),
            base_color: [0.2, 0.12, 0.07, 1.0],
            roughness: 0.4,
            double_sided: true,
        });
    }
    materials
}

/// The scene as the bytes of a `.glb` file.
pub fn scene_glb(project: &Project, forms: &[Form]) -> Result<Vec<u8>, SampleError> {
    let meshes = scene(project, forms)?;
    let glb: Vec<GlbMesh> = meshes
        .iter()
        .map(|mesh| GlbMesh {
            name: &mesh.name,
            material: mesh.material,
            positions: &mesh.positions,
            normals: &mesh.normals,
            uvs: &mesh.uvs,
            indices: &mesh.indices,
            more: &[],
        })
        .collect();
    Ok(write_glb(&glb, &materials(project, forms.len()))?)
}

/// Names of the hair meshes of a scene, the ones a project puts into PBR-Hair.
pub fn hair_mesh_names(meshes: &[SampleMesh]) -> Vec<&str> {
    meshes
        .iter()
        .map(|mesh| mesh.name.as_str())
        .filter(|name| name.starts_with(HAIR_PREFIX))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use fhs_core::MeshShading;
    use glam::Vec2;

    const SAMPLE: &str = include_str!("../../../../samples/LongHair_A.fhs.json");

    fn sample() -> Project {
        Project::from_json_str(SAMPLE).expect("the sample project loads")
    }

    /// The first vertex of every strip of the scene: a strip has `rows * columns` vertices,
    /// and a new one starts where the UV jumps back to the root side of a card.
    fn inside(uv: Vec2, island: &Island) -> bool {
        island.frame.contains([
            f64::from(uv.x) * island.doc_size[0],
            f64::from(uv.y) * island.doc_size[1],
        ])
    }

    #[test]
    fn form_names_read_back() {
        for form in Form::ALL {
            assert_eq!(Form::parse(form.name()), Some(form));
        }
        assert_eq!(Form::parse("mohawk"), None);
    }

    /// Every form builds from any project with cards: the head first, then hair meshes whose
    /// names say so, with UVs inside the cards and every card in use.
    #[test]
    fn every_form_builds_a_head_with_hair_on_the_cards_of_the_project() {
        let project = sample();
        let islands: Vec<Island> = islands_of(&project)
            .into_iter()
            .flatten()
            .map(|(_, i)| i)
            .collect();
        for form in Form::ALL {
            let meshes = scene(&project, &[form]).unwrap_or_else(|e| panic!("{form:?}: {e}"));
            assert_eq!(meshes[0].name, "SM_Head", "{form:?}");
            assert_eq!(meshes[0].material, MATERIAL_HEAD);
            let hair = hair_mesh_names(&meshes);
            assert_eq!(hair.len(), meshes.len() - 1, "{form:?}: {hair:?}");
            for mesh in &meshes[1..] {
                assert_eq!(mesh.material, MATERIAL_HAIR, "{}", mesh.name);
                assert!(!mesh.indices.is_empty() && mesh.indices.len() % 3 == 0);
                assert_eq!(mesh.positions.len(), mesh.normals.len());
                assert_eq!(mesh.positions.len(), mesh.uvs.len());
                for normal in &mesh.normals {
                    assert!((normal.length() - 1.0).abs() < 1e-4, "{}", mesh.name);
                }
                for uv in &mesh.uvs {
                    assert!(
                        islands.iter().any(|island| inside(*uv, island)),
                        "{form:?} {}: {uv} lies in no card",
                        mesh.name
                    );
                }
                for tri in mesh.indices.chunks_exact(3) {
                    let [a, b, c] = [tri[0], tri[1], tri[2]].map(|i| mesh.positions[i as usize]);
                    let normal: Vec3 = tri.iter().map(|i| mesh.normals[*i as usize]).sum();
                    assert!((b - a).cross(c - a).dot(normal) > 0.0, "{}", mesh.name);
                }
            }
            // The same scene every time.
            assert!(
                scene_glb(&project, &[form]).expect("glb")
                    == scene_glb(&project, &[form]).expect("glb")
            );
        }
    }

    /// The root side of a card lies where the strip starts on the head: at the parting for
    /// long hair, and the free end hangs far below.
    #[test]
    fn the_root_of_a_card_lies_at_the_start_of_its_strip() {
        let project = sample();
        let islands: Vec<Island> = islands_of(&project)
            .into_iter()
            .flatten()
            .map(|(_, i)| i)
            .collect();
        let meshes = scene(&project, &[Form::Long]).expect("the scene builds");
        let top = &meshes[1];
        assert_eq!(top.name, "Hair_Top");
        let card = islands
            .iter()
            .find(|island| inside(top.uvs[0], island))
            .expect("the strip lies in a card");
        let along = |uv: Vec2| {
            card.frame.from_parent([
                f64::from(uv.x) * card.doc_size[0],
                f64::from(uv.y) * card.doc_size[1],
            ])[1]
        };
        // The first strip of the top: three columns, the first row at the parting.
        let last_row = top
            .uvs
            .iter()
            .position(|uv| !inside(*uv, card) || along(*uv) > 0.95)
            .expect("the strip ends");
        assert!(
            along(top.uvs[0]) < 0.05 && along(top.uvs[2]) < 0.05,
            "root at the parting"
        );
        // On the parting: in the middle of the head, high up.
        assert!(top.positions[0].x.abs() < 1e-5, "{}", top.positions[0]);
        assert!(top.positions[0].y > 0.05, "{}", top.positions[0]);
        assert!(
            top.positions[last_row].y < -0.1,
            "{}",
            top.positions[last_row]
        );
    }

    /// One form per material ID: each takes the cards of its ID, in the UV space of that
    /// ID, and its meshes get a hair material of their own, in the order of the IDs.
    #[test]
    fn a_form_per_material_id_uses_the_cards_of_that_id() {
        let base = sample();
        let project = crate::hair::sample::two_id_project(&base).expect("the commands apply");
        let by_id = islands_of(&project);
        assert_eq!(by_id.len(), 2);
        let forms = [Form::Slick, Form::Fringe];
        let meshes = scene(&project, &forms).expect("the scene builds");
        let names: Vec<String> = materials(&project, 2).into_iter().map(|m| m.name).collect();
        assert_eq!(names, ["M_Head", "M_Hair_Hair_Long", "M_Hair_Hair_Fringe"]);
        let mut last = MATERIAL_HAIR;
        for mesh in &meshes[1..] {
            // The meshes of the first ID come first.
            assert!(mesh.material >= last, "{}", mesh.name);
            last = mesh.material;
            let cards = &by_id[mesh.material - MATERIAL_HAIR];
            for uv in &mesh.uvs {
                assert!(
                    cards.iter().any(|(_, island)| inside(*uv, island)),
                    "{}: {uv} lies in no card of its material ID",
                    mesh.name
                );
            }
        }
        assert_eq!(last, MATERIAL_HAIR + 1);
        // One form takes all cards; any other number of forms fits no project.
        assert!(scene(&project, &[Form::Long]).is_ok());
        let error = scene(&project, &[Form::Long, Form::Bob, Form::Afro]).expect_err("three forms");
        assert!(matches!(error, SampleError::Forms(3, 2)));
    }

    #[test]
    fn a_project_without_cards_is_an_error() {
        let mut project = sample();
        for material in &mut project.materials {
            material.cards.clear();
        }
        assert!(matches!(
            scene(&project, &[Form::Long]),
            Err(SampleError::NoCards)
        ));
    }

    /// The forms take the cards in turn, so a project with a few more cards than the
    /// samples have still has every card in use. A form with fewer strips of a kind than
    /// the project has cards for it says which card is left over.
    #[test]
    fn a_card_no_strip_uses_is_an_error() {
        let mut project = sample();
        let extra = project.materials[0].cards[0].clone();
        let add = |project: &mut Project, count: usize| {
            for _ in 0..count {
                let n = project.materials[0].cards.len();
                let mut card = extra.clone();
                card.id = format!("extra{n}");
                card.name = format!("Card_Extra_{n}");
                // A place of its own, so that it is not used through the card it copies.
                (card.cx, card.cy, card.w, card.h) = (0.02 * n as f64, 0.97, 0.015, 0.04);
                project.materials[0].cards.push(card);
            }
        };
        add(&mut project, 3);
        for form in Form::ALL {
            assert!(scene(&project, &[form]).is_ok(), "{form:?}");
        }
        add(&mut project, 31);
        let error = scene(&project, &[Form::Bob]).expect_err("more cards than strips");
        assert!(matches!(error, SampleError::UnusedCard(_)));
    }

    /// The strand samples of the repository (`samples/strands`): each names a scene that
    /// lies next to it, its hair meshes are the ones the project puts into PBR-Hair, their
    /// UVs lie inside the cards of the project, and every card is used. A sample whose cards
    /// were moved without building its scene again fails here: run
    /// `python tools/build_strand_samples.py`.
    #[test]
    fn the_scenes_of_the_strand_samples_fit_their_projects() {
        let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../samples/strands");
        let mut projects: Vec<std::path::PathBuf> = std::fs::read_dir(&folder)
            .expect("samples/strands")
            .filter_map(|entry| Some(entry.ok()?.path()))
            .filter(|path| path.to_string_lossy().ends_with(".fhs.json"))
            .collect();
        projects.sort();
        assert!(projects.len() >= 18, "{}", projects.len());
        for path in projects {
            let name = path
                .file_name()
                .expect("a file")
                .to_string_lossy()
                .into_owned();
            let project = Project::load(&path).unwrap_or_else(|e| panic!("{name}: {e}"));
            assert_eq!(
                project.scene.mesh_file,
                name.replace(".fhs.json", ".glb"),
                "{name} names its scene by the file name"
            );
            let scene = crate::scene::import::import_file(&folder.join(&project.scene.mesh_file))
                .unwrap_or_else(|e| panic!("{name}: {e}"));
            let islands = islands_of(&project);
            let mut used: Vec<Vec<bool>> = islands.iter().map(|id| vec![false; id.len()]).collect();
            let mut hair = 0;
            // The hair materials in the order of the meshes show the material IDs in turn.
            let mut slots: Vec<u32> = Vec::new();
            for mesh in &scene.meshes {
                let is_hair = project.scene.shading_of(&mesh.name) == MeshShading::PbrHair;
                assert_eq!(
                    is_hair,
                    mesh.name.starts_with(HAIR_PREFIX),
                    "{name}: {}",
                    mesh.name
                );
                if !is_hair {
                    continue;
                }
                hair += 1;
                assert_eq!(mesh.sections.len(), 1, "{name}: {}", mesh.name);
                let material = mesh.sections[0].material.0;
                if !slots.contains(&material) {
                    slots.push(material);
                }
                let slot = slots
                    .iter()
                    .position(|m| *m == material)
                    .expect("just added");
                assert!(slot < islands.len(), "{name}: more hair materials than IDs");
                for uv in &mesh.uvs {
                    let card = islands[slot]
                        .iter()
                        .position(|(_, island)| inside(*uv, island));
                    let card = card.unwrap_or_else(|| {
                        panic!(
                            "{name}, {}: {uv} lies in no card of {}",
                            mesh.name, project.materials[slot].name
                        )
                    });
                    used[slot][card] = true;
                }
            }
            assert_eq!(
                slots.len(),
                islands.len(),
                "{name}: every material ID has hair"
            );
            assert!(hair >= 1, "{name} has no hair mesh");
            // Nothing is named that the scene does not have.
            for mesh in project.scene.shading.keys() {
                assert!(
                    scene.meshes.iter().any(|m| &m.name == mesh),
                    "{name} names the mesh {mesh}, which its scene does not have"
                );
            }
            for (id, used) in islands.iter().zip(&used) {
                for ((card, _), used) in id.iter().zip(used) {
                    assert!(used, "{name}: no hair card uses {card}");
                }
            }
        }
    }
}
