//! Tests of the strand generation: determinism, quality levels, every modifier with its
//! limits (0, slider maximum, far above the slider range), Position/Range, Bend geometry and
//! the thickness profile. Parity with the mockup is tested in `tests/mockup_parity.rs`.

use super::*;
use crate::model::{Interpolation, ModifierType, SplinePoint};

const W: f64 = 0.25;
const H: f64 = 1.5;

fn card() -> Card {
    Card {
        id: "c".into(),
        w: W,
        h: H,
        ..Card::default()
    }
}

fn modifier(id: &str, ty: ModifierType, params: &[(&str, f64)]) -> Modifier {
    let mut m = Modifier::new(id, ty);
    for (k, v) in params {
        assert!(m.kind.set(k, *v), "{k} is not a parameter of {}", ty.tag());
    }
    m
}

/// A strand without random zones: every spline runs the full length.
fn strand(mods: Vec<Modifier>) -> Strand {
    Strand {
        id: "s".into(),
        count: 40,
        seed: 5,
        root_end: 0.0,
        tip_start: 100.0,
        mods,
        ..Strand::default()
    }
}

/// One straight hair, for comparing a single hair with and without a modifier.
fn strand_of_one() -> Strand {
    Strand {
        count: 1,
        ..strand(Vec::new())
    }
}

/// The grid of the mockup: 24 evenly spaced segments at Render, 12 at Work, 6 at Preview.
/// The tests of the shape look at the hair at these places.
const GRID: Interpolation = Interpolation {
    adaptive: false,
    steps: 24,
};

fn gen_q(s: &Strand, q: Quality) -> StrandGeometry {
    generate_strand(
        s,
        &StrandContext::in_card(&card(), s).with_interpolation(GRID),
        q,
    )
}

/// On the grid at render quality: point `k` of a spline is at UV length `k / 24`.
fn gen(s: &Strand) -> StrandGeometry {
    gen_q(s, Quality::Render)
}

/// With the adaptive interpolation, the default of a project.
fn adaptive_q(s: &Strand, q: Quality) -> StrandGeometry {
    generate_strand(s, &StrandContext::in_card(&card(), s), q)
}

fn adaptive(s: &Strand) -> StrandGeometry {
    adaptive_q(s, Quality::Render)
}

/// Angles between consecutive segments of spline `s`, in degrees, with the UV length of the
/// point they are at.
fn joints(g: &StrandGeometry, s: usize) -> Vec<(f32, f64)> {
    let (p, t) = (g.spline_points(s), g.spline_t(s));
    (1..p.len() - 1)
        .map(|k| {
            let u = [
                f64::from(p[k][0]) - f64::from(p[k - 1][0]),
                f64::from(p[k][1]) - f64::from(p[k - 1][1]),
            ];
            let v = [
                f64::from(p[k + 1][0]) - f64::from(p[k][0]),
                f64::from(p[k + 1][1]) - f64::from(p[k][1]),
            ];
            let angle = (u[0] * v[1] - u[1] * v[0]).atan2(u[0] * v[0] + u[1] * v[1]);
            (t[k], angle.abs().to_degrees())
        })
        .collect()
}

fn all_finite(g: &StrandGeometry) -> bool {
    g.positions
        .iter()
        .all(|p| p[0].is_finite() && p[1].is_finite())
        && g.thickness.iter().all(|t| t.is_finite() && *t >= 0.0)
}

/// Largest difference of the positions of two geometries with the same layout.
fn max_diff(a: &StrandGeometry, b: &StrandGeometry) -> f32 {
    assert_eq!(a.positions.len(), b.positions.len());
    a.positions
        .iter()
        .zip(&b.positions)
        .map(|(p, q)| (p[0] - q[0]).abs().max((p[1] - q[1]).abs()))
        .fold(0.0, f32::max)
}

/// Points per spline in index order (undoes the depth sort), so two geometries can be compared
/// spline by spline even if a modifier changed the depth.
fn by_index(g: &StrandGeometry) -> Vec<Vec<[f32; 2]>> {
    let mut v: Vec<_> = (0..g.spline_count())
        .map(|s| (g.splines[s].index, g.spline_points(s).to_vec()))
        .collect();
    v.sort_by_key(|e| e.0);
    v.into_iter().map(|e| e.1).collect()
}

fn all_modifiers() -> Vec<Modifier> {
    vec![
        modifier("m1", ModifierType::Clump, &[]),
        modifier("m2", ModifierType::Wave, &[("amp", 0.1)]),
        modifier("m3", ModifierType::Frizz, &[("amp", 0.05)]),
        modifier("m4", ModifierType::Flyaway, &[("percent", 0.3)]),
        modifier("m5", ModifierType::Cut, &[("amount", 1.4)]),
        modifier("m6", ModifierType::Taper, &[]),
        modifier(
            "m7",
            ModifierType::Bend,
            &[("angle", 35.0), ("start", 0.3), ("rand", 0.5)],
        ),
    ]
}

#[test]
fn same_input_gives_same_output() {
    let s = Strand {
        root_end: 10.0,
        tip_start: 80.0,
        ..strand(all_modifiers())
    };
    for q in Quality::ALL {
        assert_eq!(gen_q(&s, q), gen_q(&s.clone(), q));
    }
    let other = Strand {
        seed: 6,
        ..s.clone()
    };
    assert_ne!(gen(&s), gen(&other));
    // The id of a modifier is part of its randomness (as in the mockup).
    let mut renamed = s.clone();
    renamed.mods[1].id = "other".into();
    assert_ne!(gen(&s), gen(&renamed));
}

#[test]
fn quality_changes_the_segments_not_the_count_or_the_shape() {
    let s = Strand {
        root_end: 10.0,
        tip_start: 80.0,
        ..strand(all_modifiers())
    };
    // `UV-11`: every quality shows every hair (under an earlier rule Preview had a quarter
    // of them and Work 60 %).
    for q in Quality::ALL {
        assert_eq!(q.spline_count(40), 40);
        assert_eq!(q.spline_count(190), 190);
        assert_eq!(q.spline_count(0), 1);
        assert_eq!(q.spline_count(u32::MAX), MAX_SPLINES_PER_STRAND);
    }

    let render = gen_q(&s, Quality::Render);
    assert!(render.spline_count() < 40, "the cut removes some splines");
    assert_eq!(render.uniform_segments(), Some(24));
    for q in [Quality::Preview, Quality::Work] {
        let g = gen_q(&s, q);
        // On the grid a lower quality has half or a quarter of the segments, and its points
        // are points of the render quality.
        let segments = g.uniform_segments().unwrap();
        assert_eq!(segments, q.fixed_segments(24));
        let step = 24 / segments;
        // The same hairs in the same order, attribute for attribute.
        assert_eq!(g.spline_count(), render.spline_count());
        assert_eq!(g.splines, render.splines);
        for sp in 0..render.spline_count() {
            for k in 0..=segments {
                assert_eq!(g.spline_points(sp)[k], render.spline_points(sp)[k * step]);
                assert_eq!(
                    g.spline_thickness(sp)[k],
                    render.spline_thickness(sp)[k * step]
                );
            }
        }
    }

    // Adaptive: the points of a quality are its own, but the splines are the same ones and
    // they start and end at the same places; a lower quality never has more points.
    let render = adaptive_q(&s, Quality::Render);
    for q in [Quality::Preview, Quality::Work] {
        let g = adaptive_q(&s, q);
        assert_eq!(g.spline_count(), gen_q(&s, q).spline_count());
        for low in 0..g.spline_count() {
            let full = render.find_spline(g.splines[low].index).unwrap();
            assert_eq!(g.splines[low], render.splines[full]);
            let (a, b) = (g.spline_points(low), render.spline_points(full));
            assert_eq!((a[0], a[a.len() - 1]), (b[0], b[b.len() - 1]));
            assert!(a.len() <= b.len());
        }
    }
}

#[test]
fn plain_strand_is_straight_and_fills_its_box() {
    let g = gen(&strand(vec![]));
    assert_eq!(g.space, GeometrySpace::StrandBox);
    assert_eq!(
        (g.spline_count(), g.uniform_segments(), g.positions.len()),
        (40, Some(24), 40 * 25)
    );
    assert_eq!(g.segment_count(), 40 * 24);
    let half = (Strand::default().spread * W / 2.0) as f32;
    for s in 0..g.spline_count() {
        let p = g.spline_points(s);
        assert!(p.iter().all(|q| q[0] == p[0][0]), "parallel: x is constant");
        assert!(p[0][0].abs() <= half);
        assert!(
            (p[0][1] + (H / 2.0) as f32).abs() < 1e-6 && (p[24][1] - (H / 2.0) as f32).abs() < 1e-6
        );
    }
    let t = g.spline_t(7);
    assert_eq!((t[0], t[12], t[24]), (0.0, 0.5, 1.0));
    // Sorted back to front, every index once.
    assert!(g.splines.windows(2).all(|w| w[0].z <= w[1].z));
    let mut idx: Vec<u32> = g.splines.iter().map(|a| a.index).collect();
    idx.sort_unstable();
    assert_eq!(idx, (0..40).collect::<Vec<_>>());
    assert!(g.splines.iter().all(|a| (0.0..1.0).contains(&a.id)
        && (-1.0..=1.0).contains(&a.val)
        && (-1.0..=1.0).contains(&a.hue)));
}

#[test]
fn tip_spread_fans_the_splines() {
    let g = gen(&Strand {
        fan: 2.0,
        ..strand(vec![])
    });
    for i in 0..g.spline_count() {
        let p = g.spline_points(i);
        assert!((p[24][0] - 2.0 * p[0][0]).abs() < 1e-6);
        assert!((p[12][0] - 1.5 * p[0][0]).abs() < 1e-6);
    }
    let g = gen(&Strand {
        fan: 0.0,
        ..strand(vec![])
    });
    assert!((0..g.spline_count()).all(|i| g.spline_points(i)[24][0].abs() < 1e-7));
}

/// Root and tip positions as fractions of the strand length.
fn ends(g: &StrandGeometry) -> (Vec<f64>, Vec<f64>) {
    let k = g.uniform_segments().unwrap();
    let f = |y: f32| f64::from(y) / H + 0.5;
    (
        (0..g.spline_count())
            .map(|i| f(g.spline_points(i)[0][1]))
            .collect(),
        (0..g.spline_count())
            .map(|i| f(g.spline_points(i)[k][1]))
            .collect(),
    )
}

#[test]
fn root_and_tip_zones_limit_the_random_length() {
    let s = Strand {
        root_end: 20.0,
        tip_start: 70.0,
        ..strand(vec![])
    };
    let (roots, tips) = ends(&gen(&s));
    assert!(roots.iter().all(|v| (-1e-6..=0.2 + 1e-6).contains(v)));
    assert!(tips.iter().all(|v| (0.7 - 1e-6..=1.0 + 1e-6).contains(v)));
    let spread =
        |v: &[f64]| v.iter().copied().fold(0.0, f64::max) - v.iter().copied().fold(1.0, f64::min);
    assert!(spread(&roots) > 0.1 && spread(&tips) > 0.15);

    // A bias above 1 moves the roots towards the start and the tips towards the full length.
    let mean = |v: &[f64]| v.iter().sum::<f64>() / v.len() as f64;
    let (roots_b, tips_b) = ends(&gen(&Strand {
        root_bias: 4.0,
        tip_bias: 4.0,
        ..s
    }));
    assert!(mean(&roots_b) < mean(&roots) && mean(&tips_b) > mean(&tips));

    // Both zones off: no variation at all is forced (the FiberShop problem, OBJ-6).
    let (roots, tips) = ends(&gen(&strand(vec![])));
    assert!(roots.iter().all(|v| *v == roots[0]) && tips.iter().all(|v| *v == tips[0]));
    assert!(roots[0].abs() < 1e-6 && (tips[0] - 1.0).abs() < 1e-6);
}

#[test]
fn thickness_profile_is_linear_without_points() {
    let p = ThicknessProfile::new(2.2, 0.6, &[]);
    for i in 0..=20 {
        let t = f64::from(i) / 20.0;
        assert!((p.at(t) - (2.2 + (0.6 - 2.2) * t)).abs() < 1e-12, "t = {t}");
    }
    assert_eq!(p.at(-1.0), 2.2);
    assert_eq!(p.at(2.0), 0.6);
}

#[test]
fn thickness_profile_passes_through_its_points() {
    // Given out of order: they are sorted by position.
    let pts = [ThickPoint::new(0.7, 1.0), ThickPoint::new(0.35, 2.8)];
    let p = ThicknessProfile::new(2.2, 0.6, &pts);
    assert!((p.at(0.0) - 2.2).abs() < 1e-12 && (p.at(1.0) - 0.6).abs() < 1e-12);
    assert!((p.at(0.35) - 2.8).abs() < 1e-12 && (p.at(0.7) - 1.0).abs() < 1e-12);
    // Smooth: no jump around a point.
    assert!((p.at(0.35 - 1e-6) - p.at(0.35 + 1e-6)).abs() < 1e-4);
    // Never negative, even where the curve overshoots below zero.
    let dip = ThicknessProfile::new(
        3.0,
        3.0,
        &[ThickPoint::new(0.45, 0.0), ThickPoint::new(0.55, 0.0)],
    );
    assert!((0..=100).all(|i| dip.at(f64::from(i) / 100.0) >= 0.0));
    // Two points at the same position do not divide by zero.
    let step = ThicknessProfile::new(
        1.0,
        1.0,
        &[ThickPoint::new(0.5, 2.0), ThickPoint::new(0.5, 3.0)],
    );
    assert!((0..=100).all(|i| step.at(f64::from(i) / 100.0).is_finite()));
}

#[test]
fn thickness_reaches_the_output_in_document_units() {
    let s = Strand {
        thick_rand: 0.0,
        thick_pts: vec![ThickPoint::new(0.5, 4.0)],
        ..strand(vec![])
    };
    let g = gen(&s);
    let profile = ThicknessProfile::for_strand(&s);
    for i in 0..g.spline_count() {
        for k in 0..=24 {
            // ‰ of the short document side.
            let want = profile.at(k as f64 / 24.0) * 0.001;
            assert!((f64::from(g.spline_thickness(i)[k]) - want).abs() < 1e-9);
        }
    }
    // Random thickness scales whole splines: between 1 - rand and 1 + rand.
    let g = gen(&Strand {
        thick_rand: 0.5,
        ..s.clone()
    });
    let ratios: Vec<f64> = (0..g.spline_count())
        .map(|i| f64::from(g.spline_thickness(i)[0]) / (s.thick_root * 0.001))
        .collect();
    assert!(ratios.iter().all(|r| (0.5 - 1e-6..=1.5 + 1e-6).contains(r)));
    assert!(ratios.iter().any(|r| (r - 1.0).abs() > 0.1));
}

#[test]
fn envelope_of_position_and_range() {
    // Position 0.5 with range 2 = the whole strand.
    assert!((0..=10).all(|i| mod_envelope(0.5, 2.0, f64::from(i) / 10.0) == 1.0));
    // Range 1 around 0.5: full within ±0.25, zero from ±0.5 on, fading in between.
    assert_eq!(mod_envelope(0.5, 1.0, 0.5), 1.0);
    assert_eq!(mod_envelope(0.5, 1.0, 0.25), 1.0);
    assert_eq!(mod_envelope(0.5, 1.0, 0.0), 0.0);
    assert_eq!(mod_envelope(0.5, 1.0, 1.0), 0.0);
    assert!((mod_envelope(0.5, 1.0, 0.125) - 0.5).abs() < 1e-12);
    let fade: Vec<f64> = (0..=10)
        .map(|i| mod_envelope(0.5, 1.0, 0.25 - 0.025 * f64::from(i)))
        .collect();
    assert!(fade.windows(2).all(|w| w[1] <= w[0]));
    // Range 0 and negative ranges switch the modifier off, also exactly at the position.
    assert_eq!(mod_envelope(0.3, 0.0, 0.31), 0.0);
    assert_eq!(mod_envelope(0.3, 0.0, 0.3), 0.0);
    assert_eq!(mod_envelope(0.3, -1.0, 0.31), 0.0);
    assert_eq!(mod_envelope(0.3, f64::NAN, 0.3), 0.0);
    // Above the slider range it simply covers everything.
    assert_eq!(mod_envelope(0.0, 40.0, 1.0), 1.0);
}

#[test]
fn wave_limits_and_position_range() {
    let base = gen(&strand(vec![]));
    let wave =
        |params: &[(&str, f64)]| gen(&strand(vec![modifier("w", ModifierType::Wave, params)]));
    assert_eq!(wave(&[("amp", 0.0)]), base);

    // Amplitude in card widths, at most amp · (1 + amp random).
    let g = wave(&[("amp", 0.1), ("ampRand", 0.5)]);
    let d = max_diff(&g, &base);
    assert!(d > 0.01 && f64::from(d) <= 0.1 * W * 1.5 + 1e-6, "{d}");
    // amp_k scales the amplitude.
    let mut doubled = strand(vec![modifier(
        "w",
        ModifierType::Wave,
        &[("amp", 0.1), ("ampRand", 0.5)],
    )]);
    doubled.amp_k = 2.0;
    let g2 = gen(&doubled);
    for (i, p) in g.positions.iter().enumerate() {
        let (d1, d2) = (
            p[0] - base.positions[i][0],
            g2.positions[i][0] - base.positions[i][0],
        );
        assert!((d2 - 2.0 * d1).abs() < 1e-5);
    }
    // The wave fades in over the first quarter: the root does not move.
    assert!((0..g.spline_count()).all(|s| g.spline_points(s)[0] == base.spline_points(s)[0]));
    // The fade is smooth (`wave_fade`): nothing at the root, a flat start, half of the wave
    // after half the stretch, all of it from a quarter of the hair on, and never more.
    assert_eq!((wave_fade(0.0), wave_fade(0.125)), (0.0, 0.5));
    assert_eq!(
        (wave_fade(0.25), wave_fade(0.7), wave_fade(9.0)),
        (1.0, 1.0, 1.0)
    );
    assert_eq!((wave_fade(-1.0), wave_fade(f64::NAN)), (0.0, 0.0));
    assert!(wave_fade(0.01) < 0.01 && wave_fade(0.24) > 0.99);
    assert!((1..=100).all(|k| wave_fade(k as f64 / 400.0) > wave_fade((k - 1) as f64 / 400.0)));
    // Beyond the fade the hair is the wave itself, as it was with the straight fade of the
    // mockup: amplitude times the sine, for one hair without randomness.
    let plain = Strand {
        count: 1,
        ..strand(vec![modifier(
            "w",
            ModifierType::Wave,
            &[
                ("amp", 0.1),
                ("freq", 3.0),
                ("ampRand", 0.0),
                ("phaseRand", 0.0),
            ],
        )])
    };
    let (waved, straight) = (fine_in(&card(), &plain), fine_in(&card(), &strand_of_one()));
    let mut seen = 0;
    for k in 0..=512 {
        let s = k as f64 / 512.0;
        let moved = f64::from(waved.positions[k][0] - straight.positions[k][0]);
        let whole = 0.1 * W * (TAU_MOCKUP * 3.0 * s).sin();
        assert!((moved - whole * wave_fade(s)).abs() < 1e-6, "at {s}");
        if s >= 0.25 {
            assert!((moved - whole).abs() < 1e-6, "at {s}");
            seen += 1;
        }
    }
    assert!(seen > 380);
    // No corner where the fade ends: at 512 steps the sharpest joint of the hair is the turn
    // of the wave at a crest, and the joint at a quarter is no sharper than its neighbours.
    // (With the straight fade the joint at 0.25 was the sharpest of the hair by far.)
    let turns = joints(&waved, 0);
    let at = |t: f32| {
        turns
            .iter()
            .find(|(u, _)| (u - t).abs() < 1e-4)
            .map(|(_, a)| *a)
            .unwrap()
    };
    let crest = turns.iter().map(|(_, a)| *a).fold(0.0, f64::max);
    assert!(at(0.25) <= at(0.25 + 1.0 / 512.0).max(at(0.25 - 1.0 / 512.0)) * 1.2 + 1e-3);
    assert!(at(0.25) <= crest);
    // The hair leaves the root in its own direction: the first joints are nearly flat.
    assert!(at(1.0 / 512.0) < crest * 0.2);

    // Maximum of the slider and far above it: still finite.
    assert!(all_finite(&wave(&[
        ("amp", 4.0),
        ("freq", 20.0),
        ("phaseRand", 20.0),
        ("range", 4.0)
    ])));
    assert!(all_finite(&wave(&[
        ("amp", 400.0),
        ("freq", 1e6),
        ("phase", 1e9),
        ("ampRand", 50.0)
    ])));

    // Position 0 with range 0.5 acts on the first quarter only.
    let g = wave(&[("amp", 0.2), ("pos", 0.0), ("range", 0.5)]);
    for s in 0..g.spline_count() {
        assert!((6..=24).all(|k| g.spline_points(s)[k] == base.spline_points(s)[k]));
    }
    assert!(max_diff(&g, &base) > 1e-4);
    // Range 0 switches it off.
    assert_eq!(wave(&[("amp", 0.2), ("range", 0.0)]), base);

    // Phase moves the crests; a whole phase gives the same wave again.
    let a = wave(&[("amp", 0.1), ("phase", 0.0)]);
    let b = wave(&[("amp", 0.1), ("phase", 0.3)]);
    let c = wave(&[("amp", 0.1), ("phase", 1.0)]);
    assert!(max_diff(&a, &b) > 1e-3);
    assert!(max_diff(&a, &c) < 1e-5);
    // Without phase and amplitude random all splines swing in step.
    let g = wave(&[("amp", 0.1), ("phaseRand", 0.0), ("ampRand", 0.0)]);
    let d0 = g.spline_points(0)[12][0] - base.spline_points(0)[12][0];
    assert!((1..g.spline_count()).all(|s| (g.spline_points(s)[12][0]
        - base.spline_points(s)[12][0]
        - d0)
        .abs()
        < 1e-6));
}

#[test]
fn frizz_limits_tip_bias_and_position_range() {
    let base = gen(&strand(vec![]));
    let frizz =
        |params: &[(&str, f64)]| gen(&strand(vec![modifier("f", ModifierType::Frizz, params)]));
    assert_eq!(frizz(&[("amp", 0.0)]), base);
    let g = frizz(&[("amp", 1.0), ("freq", 40.0), ("tipBias", 0.0)]);
    assert!(f64::from(max_diff(&g, &base)) <= W + 1e-6);
    // Tip bias 0 = everywhere: even the root moves. A high bias = only towards the tip.
    assert!((0..g.spline_count()).any(|s| g.spline_points(s)[0] != base.spline_points(s)[0]));
    let g = frizz(&[("amp", 1.0), ("tipBias", 50.0)]);
    for s in 0..g.spline_count() {
        assert!(
            (0..=12).all(|k| (g.spline_points(s)[k][0] - base.spline_points(s)[k][0]).abs() < 1e-7)
        );
    }
    assert!(max_diff(&g, &base) > 1e-3);
    assert!(all_finite(&frizz(&[
        ("amp", 100.0),
        ("freq", 1e7),
        ("tipBias", 500.0),
        ("range", 99.0)
    ])));
    assert!(
        all_finite(&frizz(&[("amp", 1.0), ("tipBias", -3.0)])),
        "negative bias: t^bias is infinite at the root"
    );

    // Position 1 with range 0.5: only the last quarter.
    let g = frizz(&[("amp", 0.5), ("tipBias", 0.0), ("pos", 1.0), ("range", 0.5)]);
    for s in 0..g.spline_count() {
        assert!((0..=18).all(|k| g.spline_points(s)[k] == base.spline_points(s)[k]));
    }
    assert!(max_diff(&g, &base) > 1e-4);
}

#[test]
fn clump_pulls_tips_to_the_centres() {
    let base = gen(&strand(vec![]));
    let clump =
        |params: &[(&str, f64)]| gen(&strand(vec![modifier("c", ModifierType::Clump, params)]));
    assert_eq!(clump(&[("strength", 0.0)]), base);

    // Full strength without randomness: every tip sits exactly on a centre.
    let tips = |g: &StrandGeometry| {
        let mut v: Vec<i64> = (0..g.spline_count())
            .map(|s| (f64::from(g.spline_points(s)[24][0]) * 1e6).round() as i64)
            .collect();
        v.sort_unstable();
        v.dedup();
        v
    };
    let g = clump(&[("count", 3.0), ("strength", 1.0), ("rand", 0.0)]);
    assert!(tips(&g).len() <= 3 && !tips(&g).is_empty());
    assert_eq!(
        tips(&clump(&[("count", 1.0), ("strength", 1.0), ("rand", 0.0)])).len(),
        1
    );
    // The roots stay where they are (t^bias is 0 there).
    assert!((0..g.spline_count()).all(|s| g.spline_points(s)[0] == base.spline_points(s)[0]));
    // No centres: everything is pulled to the middle of the strand.
    assert_eq!(
        tips(&clump(&[("count", 0.0), ("strength", 1.0), ("rand", 0.0)])),
        vec![0]
    );
    // A larger bias keeps the strand open for longer.
    let early = clump(&[("strength", 1.0), ("rand", 0.0), ("bias", 0.2)]);
    let late = clump(&[("strength", 1.0), ("rand", 0.0), ("bias", 4.0)]);
    let mid_gap = |g: &StrandGeometry| {
        (0..g.spline_count())
            .map(|s| (g.spline_points(s)[12][0] - g.spline_points(s)[24][0]).abs())
            .sum::<f32>()
    };
    assert!(mid_gap(&early) < mid_gap(&late));
    // Slider maximum and far above.
    assert!(all_finite(&clump(&[
        ("count", 40.0),
        ("strength", 1.0),
        ("bias", 4.0),
        ("rand", 1.0)
    ])));
    assert!(all_finite(&clump(&[
        ("count", 1e9),
        ("strength", 50.0),
        ("bias", -2.0),
        ("rand", 9.0)
    ])));
}

#[test]
fn flyaway_lifts_a_share_of_the_splines() {
    let base = gen(&strand(vec![]));
    let fly =
        |params: &[(&str, f64)]| gen(&strand(vec![modifier("f", ModifierType::Flyaway, params)]));
    assert_eq!(fly(&[("percent", 0.0), ("amp", 5.0)]), base);

    let g = fly(&[("percent", 1.0), ("amp", 0.3)]);
    assert!(
        g.splines.iter().all(|a| a.z == 1.0),
        "all flyaways lie on top"
    );
    // Same depth for all: the stable sort keeps the index order.
    assert!(g.splines.windows(2).all(|w| w[0].index < w[1].index));
    for (plain, lifted) in by_index(&base).iter().zip(&by_index(&g)) {
        assert_eq!(plain[0], lifted[0], "roots stay");
        let d = f64::from((lifted[24][0] - plain[24][0]).abs());
        assert!((0.3 * W * 0.4 - 1e-6..=0.3 * W + 1e-6).contains(&d), "{d}");
    }
    // About a third of the splines with percent 0.3.
    let g = fly(&[("percent", 0.3), ("amp", 0.3)]);
    let lifted = g.splines.iter().filter(|a| a.z == 1.0).count();
    assert!((4..=22).contains(&lifted), "{lifted}");
    assert!(all_finite(&fly(&[("percent", 5.0), ("amp", 1000.0)])));
}

#[test]
fn length_cut_shortens_and_removes_splines() {
    let base = gen(&strand(vec![]));
    let cut = |params: &[(&str, f64)]| gen(&strand(vec![modifier("x", ModifierType::Cut, params)]));
    assert_eq!(cut(&[("amount", 0.0)]), base);

    // Without randomness every spline loses the same share.
    let g = cut(&[("amount", 0.5), ("rand", 0.0)]);
    assert_eq!(g.spline_count(), 40);
    assert!(
        (0..40).all(|s| g.spline_points(s)[24][1].abs() < 1e-6),
        "tips at half the length"
    );
    // With randomness the cut differs per spline but never exceeds the amount.
    let g = cut(&[("amount", 0.5), ("rand", 1.0)]);
    let tips: Vec<f32> = (0..40).map(|s| g.spline_points(s)[24][1]).collect();
    assert!(tips
        .iter()
        .all(|y| *y >= -1e-6 && f64::from(*y) <= H / 2.0 + 1e-6));
    assert!(tips.iter().any(|y| (y - tips[0]).abs() > 0.05));

    // Exactly 1 without randomness: every spline is cut away completely.
    assert_eq!(cut(&[("amount", 1.0), ("rand", 0.0)]).spline_count(), 0);
    // Above 1 more and more splines fall away.
    let n2 = cut(&[("amount", 2.0), ("rand", 0.8)]).spline_count();
    let n4 = cut(&[("amount", 4.0), ("rand", 0.8)]).spline_count();
    assert!(n2 > 0 && n2 < 40 && n4 < n2, "{n2} {n4}");
    assert_eq!(cut(&[("amount", 10.0), ("rand", 0.8)]).spline_count(), 0);
    // The survivors are complete splines of at least the minimum length.
    let g = cut(&[("amount", 2.0), ("rand", 0.8)]);
    assert_eq!(g.positions.len(), n2 * 25);
    assert!((0..n2).all(|s| g.spline_points(s)[24][1] > g.spline_points(s)[0][1]));
    assert!(all_finite(&cut(&[("amount", 1e12), ("rand", 77.0)])));
    assert!(all_finite(&cut(&[("amount", -5.0), ("rand", 1.0)])));
}

#[test]
fn taper_thins_out_towards_the_tip() {
    let base = gen(&strand(vec![]));
    let taper =
        |params: &[(&str, f64)]| gen(&strand(vec![modifier("t", ModifierType::Taper, params)]));
    let g = taper(&[("start", 0.5), ("power", 1.0)]);
    assert_eq!(g.positions, base.positions, "taper does not move points");
    for s in 0..g.spline_count() {
        let (a, b) = (g.spline_thickness(s), base.spline_thickness(s));
        assert!((0..=12).all(|k| a[k] == b[k]), "unchanged up to Start");
        assert!(a[24] < 1e-8, "zero at the tip");
        // Linear with power 1: half way between Start and the tip it is half as thick.
        assert!((a[18] / b[18] - 0.5).abs() < 1e-4);
    }
    // A higher power thins out earlier.
    let strong = taper(&[("start", 0.5), ("power", 4.0)]);
    assert!(strong.spline_thickness(0)[18] < g.spline_thickness(0)[18]);
    // Limits: start 0 tapers everything, 0.99 only the very end, values outside still work.
    assert!(taper(&[("start", 0.0)]).spline_thickness(0)[12] < base.spline_thickness(0)[12]);
    assert_eq!(
        taper(&[("start", 0.99)]).spline_thickness(0)[23],
        base.spline_thickness(0)[23]
    );
    assert!(all_finite(&taper(&[("start", 5.0), ("power", 100.0)])));
    assert!(all_finite(&taper(&[("start", -3.0), ("power", -2.0)])));
    assert!(all_finite(&taper(&[("start", 1.0), ("power", 0.0)])));
}

/// A strand whose splines all run down the centre line, so the Bend can be measured.
fn centre_line(mods: Vec<Modifier>) -> Strand {
    Strand {
        spread: 0.0,
        count: 4,
        ..strand(mods)
    }
}

#[test]
fn bend_is_a_true_circular_arc() {
    let g = gen(&centre_line(vec![modifier(
        "b",
        ModifierType::Bend,
        &[("angle", 90.0), ("start", 0.0)],
    )]));
    // Quarter circle of arc length H: radius H / (π/2), centre at (R, 0) seen from the root.
    let r = H / std::f64::consts::FRAC_PI_2;
    let p = g.spline_points(0);
    for (k, q) in p.iter().enumerate() {
        let (x, y) = (f64::from(q[0]), f64::from(q[1]) + H / 2.0);
        assert!(
            ((x - r).hypot(y) - r).abs() < 1e-6,
            "point {k} is on the circle"
        );
    }
    // Equal steps along the strand are equal steps along the arc: the length is kept.
    let chord = 2.0 * r * (std::f64::consts::FRAC_PI_2 / 24.0 / 2.0).sin();
    for k in 0..24 {
        let d = f64::from(p[k + 1][0] - p[k][0]).hypot(f64::from(p[k + 1][1] - p[k][1]));
        assert!((d - chord).abs() < 1e-6);
    }
    // The tip has turned by 90°: it ends at (R, R).
    assert!(
        (f64::from(p[24][0]) - r).abs() < 1e-6 && (f64::from(p[24][1]) + H / 2.0 - r).abs() < 1e-6
    );
}

#[test]
fn bend_start_angle_sign_and_limits() {
    let straight = gen(&centre_line(vec![]));
    let bend = |params: &[(&str, f64)]| {
        gen(&centre_line(vec![modifier(
            "b",
            ModifierType::Bend,
            params,
        )]))
    };
    assert_eq!(bend(&[("angle", 0.0)]), straight);

    // Start 0.5: the first half stays straight, the rest is an arc of 60°.
    let g = bend(&[("angle", 60.0), ("start", 0.5)]);
    let p = g.spline_points(0);
    assert!((0..=12).all(|k| p[k] == straight.spline_points(0)[k]));
    let a = 60f64.to_radians();
    let r = (H / 2.0) / a;
    // Start is at y = 0 in strand space (the middle of the box).
    assert!((f64::from(p[24][0]) - r * (1.0 - a.cos())).abs() < 1e-6);
    assert!((f64::from(p[24][1]) - r * a.sin()).abs() < 1e-6);
    // The last segment points in the bent direction (chord of the last step).
    let (dx, dy) = (
        f64::from(p[24][0] - p[23][0]),
        f64::from(p[24][1] - p[23][1]),
    );
    assert!((dx.atan2(dy).to_degrees() - (60.0 - 60.0 / 24.0)).abs() < 0.01);
    // Negative angle: the other side.
    let n = bend(&[("angle", -60.0), ("start", 0.5)]);
    let q = n.spline_points(0);
    assert!((0..=24).all(|k| (q[k][0] + p[k][0]).abs() < 1e-6 && (q[k][1] - p[k][1]).abs() < 1e-6));
    // 360°: a closed circle, the tip returns to where the bend starts.
    let full = bend(&[("angle", 360.0), ("start", 0.0)]);
    let f = full.spline_points(0);
    assert!(f64::from(f[24][0]).abs() < 1e-5 && (f64::from(f[24][1]) + H / 2.0).abs() < 1e-5);
    // Above the slider range and odd values.
    assert!(all_finite(&bend(&[
        ("angle", 3600.0),
        ("start", 0.99),
        ("rand", 1.0)
    ])));
    assert!(all_finite(&bend(&[("angle", 1e12), ("start", 0.0)])));
    assert!(all_finite(&bend(&[("angle", 90.0), ("start", 7.0)])));
    assert_eq!(
        bend(&[("angle", 90.0), ("start", 1.0)]),
        straight,
        "nothing left to bend"
    );

    // Randomness varies the angle per spline; without it all splines bend alike.
    let same = bend(&[("angle", 40.0)]);
    assert!((1..same.spline_count()).all(|s| same.spline_points(s) == same.spline_points(0)));
    let varied = bend(&[("angle", 40.0), ("rand", 1.0)]);
    assert!((1..varied.spline_count()).any(|s| varied.spline_points(s) != varied.spline_points(0)));
}

#[test]
fn bend_keeps_the_width_of_the_strand() {
    // Splines left and right of the centre run on concentric arcs.
    let flat = gen(&Strand {
        spread: 0.8,
        ..strand(vec![])
    });
    let bent = gen(&Strand {
        spread: 0.8,
        ..strand(vec![modifier("b", ModifierType::Bend, &[("angle", 90.0)])])
    });
    let r = H / std::f64::consts::FRAC_PI_2;
    for i in 0..bent.spline_count() {
        let off = f64::from(flat.spline_points(i)[0][0]);
        for q in bent.spline_points(i) {
            let (x, y) = (f64::from(q[0]), f64::from(q[1]) + H / 2.0);
            assert!(((x - r).hypot(y) - (r - off)).abs() < 1e-5);
        }
    }
}

#[test]
fn modifiers_act_in_stack_order_including_bend() {
    let wave = || modifier("w", ModifierType::Wave, &[("amp", 0.3)]);
    let bend = || modifier("b", ModifierType::Bend, &[("angle", 80.0)]);
    let a = gen(&strand(vec![wave(), bend()]));
    let b = gen(&strand(vec![bend(), wave()]));
    assert!(
        max_diff(&a, &b) > 1e-3,
        "the position of Bend in the stack matters"
    );

    // Bend first, wave second: the wave is added along the strand's own cross axis.
    let only_bend = gen(&strand(vec![bend()]));
    let only_wave = gen(&strand(vec![wave()]));
    let plain = gen(&strand(vec![]));
    for i in 0..b.positions.len() {
        let dx = only_wave.positions[i][0] - plain.positions[i][0];
        assert!((b.positions[i][0] - (only_bend.positions[i][0] + dx)).abs() < 1e-5);
        assert_eq!(b.positions[i][1], only_bend.positions[i][1]);
    }
    // Wave first, bend second: the waved strand is bent as a whole, so the distance of every
    // point from the centre of the arc is the radius minus its waved offset.
    let r = H / 80f64.to_radians();
    for i in 0..a.positions.len() {
        let (x, y) = (
            f64::from(a.positions[i][0]),
            f64::from(a.positions[i][1]) + H / 2.0,
        );
        let off = f64::from(only_wave.positions[i][0]);
        assert!(((x - r).hypot(y) - (r - off)).abs() < 1e-5);
    }
    // Two bends in a row are applied one after the other.
    let twice = gen(&centre_line(vec![
        modifier("b1", ModifierType::Bend, &[("angle", 30.0)]),
        modifier("b2", ModifierType::Bend, &[("angle", 30.0)]),
    ]));
    let once = gen(&centre_line(vec![modifier(
        "b1",
        ModifierType::Bend,
        &[("angle", 30.0)],
    )]));
    assert!(max_diff(&twice, &once) > 1e-3);
    // Taper only changes the thickness, wherever it stands.
    let t = || modifier("t", ModifierType::Taper, &[]);
    assert_eq!(
        gen(&strand(vec![t(), wave(), bend()])).thickness,
        gen(&strand(vec![wave(), bend(), t()])).thickness
    );
}

#[test]
fn hidden_and_unknown_modifiers_are_not_applied() {
    let base = gen(&strand(vec![]));
    let mut hidden = all_modifiers();
    for m in &mut hidden {
        m.visible = false;
    }
    assert_eq!(gen(&strand(hidden)), base);
    let unknown = Modifier {
        id: "u".into(),
        visible: true,
        kind: ModifierKind::Unknown("braid".into()),
        extra: Default::default(),
    };
    assert_eq!(gen(&strand(vec![unknown])), base);
}

#[test]
fn strand_on_a_spline_follows_the_curve() {
    let card = Card {
        id: "c".into(),
        w: 0.25,
        h: 0.6,
        ..Card::default()
    };
    let spline = CustomSpline {
        id: "sp".into(),
        pts: vec![
            SplinePoint::new(0.25, 0.04, 0.0, 0.0, 0.0, 0.16),
            SplinePoint::new(0.68, 0.48, -0.06, -0.16, 0.06, 0.16),
            SplinePoint::new(0.3, 0.96, 0.14, -0.18, 0.0, 0.0),
        ],
        ..CustomSpline::default()
    };
    let samples = SplineSamples::new(card.w, card.h, &spline.pts);

    // Width 0: every point lies on the curve; start and length are fractions of the arc.
    let s = Strand {
        spread: 0.0,
        off_v: 0.2,
        length: 0.5,
        ..strand(vec![])
    };
    let ctx = StrandContext::on_spline(&card, &spline, &s).with_interpolation(GRID);
    assert!((ctx.length - 0.5 * samples.total).abs() < 1e-12);
    let g = generate_strand(&s, &ctx, Quality::Render);
    assert_eq!(g.space, GeometrySpace::CardLocal);
    for (k, q) in g.spline_points(0).iter().enumerate() {
        // The point lies on the Bezier curve itself; `nearest` measures against the sample
        // polyline, which cuts the curve short by up to its sagitta.
        let near = samples.nearest([f64::from(q[0]), f64::from(q[1])]);
        assert!(near.distance < 2e-4, "point {k}: {}", near.distance);
        assert!((near.arc - (0.2 + 0.5 * k as f64 / 24.0)).abs() < 1e-3);
        // … and exactly on it where the arc length falls on a sample.
        let on_curve = samples.at(0.2 + 0.5 * k as f64 / 24.0);
        assert!(
            (f64::from(q[0]) - on_curve.x).abs() < 1e-7
                && (f64::from(q[1]) - on_curve.y).abs() < 1e-7
        );
    }

    // A lateral offset runs beside the curve: never further away than the offset, and exactly
    // that far wherever the curve is not bent more tightly than the offset.
    let s = Strand {
        spread: 0.0,
        pos: 0.7,
        ..strand(vec![])
    };
    let g = generate_strand(
        &s,
        &StrandContext::on_spline(&card, &spline, &s).with_interpolation(GRID),
        Quality::Render,
    );
    let dist: Vec<f64> = g
        .spline_points(0)
        .iter()
        .map(|q| samples.nearest([f64::from(q[0]), f64::from(q[1])]).distance)
        .collect();
    // (Measured against the sample polyline, which lies inside the curve by its sagitta.)
    assert!(dist.iter().all(|d| *d <= 0.2 * card.w + 2e-4));
    assert!(
        dist.iter()
            .filter(|d| (**d - 0.2 * card.w).abs() < 2e-4)
            .count()
            >= 12,
        "{dist:?}"
    );

    // Beyond the ends the strand continues straight.
    let s = Strand {
        spread: 0.0,
        off_v: -0.5,
        length: 2.0,
        ..strand(vec![])
    };
    let g = generate_strand(
        &s,
        &StrandContext::on_spline(&card, &spline, &s),
        Quality::Render,
    );
    assert!(all_finite(&g));
    let first = g.spline_points(0)[0];
    let want = samples.at(-0.5);
    assert!(
        (f64::from(first[0]) - want.x).abs() < 1e-6 && (f64::from(first[1]) - want.y).abs() < 1e-6
    );

    // Modifiers work on a spline as well.
    let s = Strand {
        spread: 0.2,
        ..strand(all_modifiers())
    };
    let g = generate_strand(
        &s,
        &StrandContext::on_spline(&card, &spline, &s),
        Quality::Work,
    );
    assert!(all_finite(&g) && g.spline_count() > 0);
}

#[test]
fn extreme_values_never_produce_nan() {
    let cases = [
        Strand {
            spread: 0.0,
            length: 0.0,
            ..strand(all_modifiers())
        },
        Strand {
            spread: 1e9,
            fan: -50.0,
            amp_k: 1e12,
            ..strand(all_modifiers())
        },
        Strand {
            root_end: 500.0,
            tip_start: -300.0,
            root_bias: -4.0,
            tip_bias: 0.0,
            ..strand(all_modifiers())
        },
        Strand {
            thick_root: -5.0,
            thick_tip: 1e300,
            thick_rand: 40.0,
            ..strand(all_modifiers())
        },
        Strand {
            spread: 1e300,
            amp_k: 1e300,
            ..strand(all_modifiers())
        },
        Strand {
            count: 0,
            seed: i64::MAX,
            ..strand(all_modifiers())
        },
        Strand {
            seed: -99_999,
            ..strand(all_modifiers())
        },
    ];
    for s in &cases {
        for q in Quality::ALL {
            assert!(all_finite(&gen_q(s, q)));
        }
        let zero = Card {
            id: "c".into(),
            w: 0.0,
            h: 0.0,
            ..Card::default()
        };
        assert!(all_finite(&generate_strand(
            s,
            &StrandContext::in_card(&zero, s),
            Quality::Work
        )));
        let flat = CustomSpline {
            pts: vec![],
            ..CustomSpline::default()
        };
        assert!(all_finite(&generate_strand(
            s,
            &StrandContext::on_spline(&card(), &flat, s),
            Quality::Work
        )));
    }
    // An absurd spline count is capped instead of exhausting the memory.
    assert_eq!(
        Quality::Render.spline_count(u32::MAX),
        MAX_SPLINES_PER_STRAND
    );
}

fn wave_strand(freq: f64, amp: f64) -> Strand {
    strand(vec![modifier(
        "w",
        ModifierType::Wave,
        &[("amp", amp), ("freq", freq)],
    )])
}

/// Segments per spline: fewest and most.
fn segment_range(g: &StrandGeometry) -> (usize, usize) {
    let counts = (0..g.spline_count()).map(|s| g.spline_segments(s));
    (counts.clone().min().unwrap(), counts.max().unwrap())
}

#[test]
fn adaptive_straight_hair_is_one_segment() {
    // Nothing curves and the thickness runs straight from root to tip: two points per hair.
    let g = adaptive(&strand(vec![]));
    assert_eq!(g.uniform_segments(), Some(1));
    assert_eq!(g.positions.len(), 40 * 2);
    assert_eq!(g.spline_t(0), [0.0, 1.0]);
    // Tip spread keeps a hair straight, so does a strand that is longer or thicker.
    let fanned = adaptive(&Strand {
        fan: 3.0,
        thick_root: 9.0,
        ..strand(vec![])
    });
    assert_eq!(fanned.uniform_segments(), Some(1));
    // The same at every quality, and the ends are those of the grid.
    let grid = gen(&strand(vec![]));
    for q in Quality::ALL {
        assert_eq!(adaptive_q(&strand(vec![]), q).uniform_segments(), Some(1));
    }
    for s in 0..g.spline_count() {
        assert_eq!(g.spline_points(s)[0], grid.spline_points(s)[0]);
        assert_eq!(g.spline_points(s)[1], grid.spline_points(s)[24]);
        assert_eq!(g.spline_thickness(s)[1], grid.spline_thickness(s)[24]);
    }
}

#[test]
fn adaptive_thickness_gets_points_where_it_bends() {
    // A thickness curve through a point is not straight: the hair stays a line, but the
    // width needs points in between.
    let curved = adaptive(&Strand {
        thick_pts: vec![ThickPoint {
            t: 0.35,
            v: 6.0,
            ..ThickPoint::default()
        }],
        ..strand(vec![])
    });
    let (fewest, _) = segment_range(&curved);
    assert!(fewest >= 4, "{fewest}");
    let profile = ThicknessProfile::new(
        2.2,
        0.6,
        &[ThickPoint {
            t: 0.35,
            v: 6.0,
            ..ThickPoint::default()
        }],
    );
    for s in 0..curved.spline_count() {
        let (t, w) = (curved.spline_t(s), curved.spline_thickness(s));
        // Halfway between two points the straight line is close to the true width
        // (half width, document units; the limit is 5e-5).
        let scale = f64::from(w[0]) / profile.at(0.0);
        for k in 0..t.len() - 1 {
            let mid = profile.at(f64::from(t[k] + t[k + 1]) / 2.0) * scale;
            let line = f64::from(w[k] + w[k + 1]) / 2.0;
            assert!((mid - line).abs() / 2.0 < 1.0e-4, "spline {s} segment {k}");
        }
    }
    // A taper has a corner where it starts: a point lies exactly there.
    let taper = adaptive(&strand(vec![modifier(
        "t",
        ModifierType::Taper,
        &[("start", 0.6), ("power", 1.0)],
    )]));
    assert!(taper.spline_t(0).contains(&0.6));
}

#[test]
fn adaptive_points_follow_the_curvature() {
    // A Bend is an arc: the points are spread evenly and no joint is sharper than the limit.
    let bend = |angle: f64| {
        adaptive(&strand(vec![modifier(
            "b",
            ModifierType::Bend,
            &[("angle", angle), ("start", 0.0), ("rand", 0.0)],
        )]))
    };
    let limit = Quality::Render.tolerance().max_angle;
    let (gentle, strong) = (bend(10.0), bend(180.0));
    assert!(segment_range(&strong).0 > segment_range(&gentle).1 * 2);
    for g in [&gentle, &strong] {
        for s in 0..g.spline_count() {
            assert!(joints(g, s).iter().all(|(_, a)| *a <= limit));
        }
    }
    // The chord limit: no point of the true arc is further from its segment than 5e-5. For
    // an arc the distance in the middle of a segment is length * turn / 8.
    for s in 0..strong.spline_count() {
        let p = strong.spline_points(s);
        for (k, (_, angle)) in joints(&strong, s).iter().enumerate() {
            let len = f64::from((p[k + 1][0] - p[k][0]).hypot(p[k + 1][1] - p[k][1]));
            assert!(len * angle.to_radians() / 8.0 < 1.0e-4);
        }
    }
    // Bend from the middle on: the straight half is one segment, the points sit in the arc.
    let half = adaptive(&strand(vec![modifier(
        "b",
        ModifierType::Bend,
        &[("angle", 90.0), ("start", 0.5), ("rand", 0.0)],
    )]));
    for s in 0..half.spline_count() {
        let t = half.spline_t(s);
        let straight = t.iter().filter(|t| **t < 0.45).count();
        assert!(straight <= 3, "{straight} points on the straight half");
        assert!(t.len() > 12);
    }

    // A wave: more points for more periods and for more amplitude, most of them near the
    // crests where the hair turns.
    let (slow, fast) = (
        adaptive(&wave_strand(2.0, 0.1)),
        adaptive(&wave_strand(6.0, 0.1)),
    );
    let (flat, tall) = (adaptive(&wave_strand(6.0, 0.01)), fast.clone());
    assert!(fast.segment_count() > slow.segment_count() * 2);
    assert!(tall.segment_count() > flat.segment_count());
    // No joint is above the limit, also not at 0.25, where the fade of the wave ends (with
    // the earlier linear fade the wave had a corner there).
    for s in 0..fast.spline_count() {
        for (t, angle) in joints(&fast, s) {
            assert!(angle <= limit * 1.05, "spline {s}: {angle} at {t}");
        }
    }
    // A lower quality is coarser.
    let work = adaptive_q(&wave_strand(6.0, 0.1), Quality::Work);
    let preview = adaptive_q(&wave_strand(6.0, 0.1), Quality::Preview);
    let per_spline = |g: &StrandGeometry| g.segment_count() as f64 / g.spline_count() as f64;
    assert!(per_spline(&work) < per_spline(&fast) * 0.9);
    assert!(per_spline(&preview) < per_spline(&work) * 0.9);
}

#[test]
fn adaptive_points_lie_on_the_curve_of_the_grid() {
    // More points do not move the hair: wherever the adaptive interpolation has a point at
    // a place of a fine grid, it is that very point.
    let s = Strand {
        root_end: 10.0,
        tip_start: 80.0,
        ..strand(all_modifiers())
    };
    let fine = generate_strand(
        &s,
        &StrandContext::in_card(&card(), &s).with_interpolation(Interpolation::fixed(512)),
        Quality::Render,
    );
    let g = adaptive(&s);
    assert_eq!(g.splines, fine.splines);
    let mut shared = 0;
    for sp in 0..g.spline_count() {
        let (t, p, w) = (g.spline_t(sp), g.spline_points(sp), g.spline_thickness(sp));
        assert_eq!((t[0], t[t.len() - 1]), (0.0, 1.0));
        assert!(t.windows(2).all(|w| w[0] < w[1]), "UV length rises");
        for k in 0..t.len() {
            let at = f64::from(t[k]) * 512.0;
            if at.fract() == 0.0 {
                shared += 1;
                assert_eq!(p[k], fine.spline_points(sp)[at as usize]);
                assert_eq!(w[k], fine.spline_thickness(sp)[at as usize]);
            }
        }
    }
    assert!(shared > g.spline_count() * 8, "{shared}");
    // And the same input gives the same output.
    assert_eq!(g, adaptive(&s.clone()));
}

#[test]
fn adaptive_strand_on_a_curved_spline_is_smooth() {
    // A custom spline with a tight turn, and a strand beside it: the hairs get their points
    // from the curve of the spline, and no joint is sharper than the limit.
    let card = Card {
        id: "c".into(),
        w: 0.25,
        h: 0.6,
        ..Card::default()
    };
    let spline = CustomSpline {
        id: "sp".into(),
        pts: vec![
            SplinePoint::new(0.2, 0.05, 0.0, 0.0, 0.0, 0.25),
            SplinePoint::new(0.8, 0.45, 0.0, -0.25, 0.0, 0.25),
            SplinePoint::new(0.25, 0.9, 0.3, 0.0, 0.0, 0.0),
        ],
        ..CustomSpline::default()
    };
    let s = Strand {
        spread: 0.5,
        ..strand(vec![])
    };
    let ctx = StrandContext::on_spline(&card, &spline, &s);
    let g = generate_strand(&s, &ctx, Quality::Render);
    let limit = Quality::Render.tolerance().max_angle;
    for sp in 0..g.spline_count() {
        assert!(g.spline_segments(sp) > 24, "more than the old 24 segments");
        for (t, angle) in joints(&g, sp) {
            assert!(angle <= limit, "spline {sp}: {angle} at {t}");
        }
    }
    // The grid of 24 steps cuts the same curve into a polygon with visible kinks.
    let grid = generate_strand(&s, &ctx.clone().with_interpolation(GRID), Quality::Render);
    let sharpest = (0..grid.spline_count())
        .flat_map(|sp| joints(&grid, sp))
        .map(|(_, a)| a)
        .fold(0.0, f64::max);
    assert!(sharpest > 15.0, "{sharpest}");
    // A straight spline costs next to nothing: the four segments of its start grid.
    let straight = CustomSpline {
        id: "st".into(),
        pts: vec![
            SplinePoint::new(0.5, 0.1, 0.0, 0.0, 0.0, 0.2),
            SplinePoint::new(0.5, 0.9, 0.0, -0.2, 0.0, 0.0),
        ],
        ..CustomSpline::default()
    };
    let g = generate_strand(
        &s,
        &StrandContext::on_spline(&card, &straight, &s),
        Quality::Render,
    );
    assert_eq!(g.uniform_segments(), Some(4));
}

#[test]
fn adaptive_has_an_upper_limit() {
    // Degenerate values end at the limit per spline and never produce bad numbers.
    for freq in [1e6, f64::NAN, f64::INFINITY, -1e9] {
        let g = adaptive(&wave_strand(freq, 0.1));
        assert!(all_finite(&g), "{freq}");
        let (_, most) = segment_range(&g);
        assert!(most <= MAX_SEGMENTS_PER_SPLINE, "{freq}: {most}");
    }
    let wild = adaptive(&strand(vec![
        modifier("w", ModifierType::Wave, &[("amp", 5.0), ("freq", 500.0)]),
        modifier("f", ModifierType::Frizz, &[("amp", 5.0), ("freq", 1e5)]),
        modifier("b", ModifierType::Bend, &[("angle", 1e7)]),
    ]));
    assert!(all_finite(&wild));
    assert!(segment_range(&wild).1 <= MAX_SEGMENTS_PER_SPLINE);
    assert!(segment_range(&wild).0 >= 256, "it does use what it may");
    // A strand with very many splines shares one budget: the limit per spline shrinks.
    let many = adaptive(&Strand {
        count: 20_000,
        ..wave_strand(500.0, 5.0)
    });
    assert_eq!(many.spline_count(), 20_000);
    assert!(many.segment_count() <= MAX_SEGMENTS_PER_STRAND + 20_000 * 4);
    assert!(segment_range(&many).1 <= MIN_SPLINE_BUDGET + 4);
    // A wave that does nothing, or is hidden, costs nothing.
    assert_eq!(
        adaptive(&wave_strand(20.0, 0.0)).uniform_segments(),
        Some(1)
    );
    let mut hidden = wave_strand(20.0, 0.1);
    hidden.mods[0].visible = false;
    assert_eq!(adaptive(&hidden).uniform_segments(), Some(1));
}

#[test]
fn fixed_steps_give_every_spline_the_same_segments() {
    let s = wave_strand(6.0, 0.1);
    let fixed = |steps: u32, q: Quality| {
        generate_strand(
            &s,
            &StrandContext::in_card(&card(), &s).with_interpolation(Interpolation::fixed(steps)),
            q,
        )
    };
    for (steps, want) in [
        (24, [6, 12, 24]),
        (6, [2, 3, 6]),
        (1, [1, 1, 1]),
        (100, [25, 50, 100]),
    ] {
        for (q, n) in Quality::ALL.into_iter().zip(want) {
            assert_eq!(q.fixed_segments(steps), n);
            let g = fixed(steps, q);
            assert_eq!(g.uniform_segments(), Some(n), "{steps} steps at {q:?}");
            let t = g.spline_t(0);
            assert!((0..=n).all(|k| t[k] == k as f32 / n as f32));
        }
    }
    // Out of range: at least one segment, at most the limit.
    assert_eq!(fixed(0, Quality::Render).uniform_segments(), Some(1));
    assert_eq!(
        fixed(u32::MAX, Quality::Render).uniform_segments(),
        Some(Interpolation::MAX_STEPS as usize)
    );
    // Few steps cut the corners of the wave; the adaptive hair has no such kinks.
    let coarse = fixed(12, Quality::Render);
    let sharpest = |g: &StrandGeometry| {
        (0..g.spline_count())
            .flat_map(|s| joints(g, s))
            .map(|(_, a)| a)
            .fold(0.0, f64::max)
    };
    assert!(sharpest(&coarse) > 45.0);
    assert!(sharpest(&adaptive(&s)) < 20.0);
}

#[test]
fn many_splines_are_generated_in_blocks_with_the_same_result() {
    // More splines than one block: every spline is the one a smaller strand has at the same
    // index, whichever thread generated it.
    let big = Strand {
        count: 700,
        ..strand(all_modifiers())
    };
    let small = Strand {
        count: 90,
        ..big.clone()
    };
    for generate in [adaptive as fn(&Strand) -> StrandGeometry, gen] {
        let (a, b) = (generate(&big), generate(&small));
        assert!(a.splines.windows(2).all(|w| w[0].z <= w[1].z));
        assert_eq!(a.starts.len(), a.spline_count() + 1);
        assert_eq!(*a.starts.last().unwrap() as usize, a.positions.len());
        for s in 0..b.spline_count() {
            let at = a.find_spline(b.splines[s].index).unwrap();
            assert_eq!(a.splines[at], b.splines[s]);
            assert_eq!(a.spline_points(at), b.spline_points(s));
            assert_eq!(a.spline_thickness(at), b.spline_thickness(s));
            assert_eq!(a.spline_t(at), b.spline_t(s));
        }
        assert_eq!(a, generate(&big));
    }
}

// ---------------------------------------------------------------------------------------
// Clump: Translate X, even centres, mask window and mask curve (`MOD-3`).

/// One clump at full strength without randomness: every tip lies on its centre.
fn clump_with(params: &[(&str, f64)], points: &[(f64, f64)]) -> Strand {
    let mut m = modifier(
        "c",
        ModifierType::Clump,
        &[("count", 1.0), ("strength", 1.0), ("rand", 0.0)],
    );
    for (k, v) in params {
        assert!(m.kind.set(k, *v), "{k}");
    }
    assert!(m.kind.set_curve(
        "curvePts",
        points
            .iter()
            .map(|(t, v)| ThickPoint::new(*t, *v))
            .collect()
    ));
    strand(vec![m])
}

/// Tip of every spline across the strand, in index order.
fn tip_x(g: &StrandGeometry) -> Vec<f64> {
    by_index(g)
        .iter()
        .map(|p| f64::from(p[p.len() - 1][0]))
        .collect()
}

fn root_x(g: &StrandGeometry) -> Vec<f64> {
    by_index(g).iter().map(|p| f64::from(p[0][0])).collect()
}

#[test]
fn translate_x_puts_a_single_clump_on_the_left_edge_the_middle_or_the_right_edge() {
    let half = Strand::default().spread * W / 2.0;
    for (tx, want) in [
        (-1.0, -half),
        (-0.5, -half / 2.0),
        (0.0, 0.0),
        (1.0, half),
        // Beyond the slider range: outside the strand.
        (2.0, 2.0 * half),
    ] {
        let g = gen(&clump_with(&[("translateX", tx)], &[]));
        for x in tip_x(&g) {
            assert!((x - want).abs() < 1e-6, "translateX {tx}: tip at {x}");
        }
    }
    // The edges are the edges of the hair: no root lies outside them.
    let base = gen(&strand(vec![]));
    assert!(root_x(&base).iter().all(|x| x.abs() <= half + 1e-9));
    assert!(root_x(&base).iter().any(|x| x.abs() > half * 0.9));
    // A new clump lies in the middle without being told to.
    let m = Modifier::new("c", ModifierType::Clump);
    assert_eq!(
        (m.kind.get("translateX"), m.kind.get("centerRand")),
        (Some(0.0), Some(0.0))
    );
}

#[test]
fn several_clumps_lie_evenly_and_translate_x_shifts_them_all() {
    let width = Strand::default().spread * W;
    let centres = |tx: f64| {
        let g = gen(&clump_with(&[("count", 3.0), ("translateX", tx)], &[]));
        let mut tips: Vec<i64> = tip_x(&g)
            .iter()
            .map(|x| (x / width * 1e5).round() as i64)
            .collect();
        tips.sort_unstable();
        tips.dedup();
        tips
    };
    // Three clumps: at one sixth, the middle and five sixths of the width.
    assert_eq!(centres(0.0), vec![-33333, 0, 33333]);
    // Half a unit to the right is a quarter of the width, for every centre.
    assert_eq!(centres(0.5), vec![-8333, 25000, 58333]);
    // Every hair goes to the centre nearest to its root.
    let g = gen(&clump_with(&[("count", 3.0), ("translateX", 0.5)], &[]));
    for (root, tip) in root_x(&g).iter().zip(tip_x(&g)) {
        let nearest = [-1.0 / 3.0 + 0.25, 0.25, 1.0 / 3.0 + 0.25]
            .map(|c| c * width)
            .into_iter()
            .min_by(|a, b| (a - root).abs().total_cmp(&(b - root).abs()))
            .unwrap();
        assert!((tip - nearest).abs() < 1e-6, "root {root} tip {tip}");
    }
}

#[test]
fn center_random_moves_the_centres_from_even_to_their_old_random_places() {
    let s = clump_with(&[("count", 4.0), ("centerRand", 1.0)], &[]);
    let width = s.spread * W;
    // The centres of the earlier rule (random): a hash of index, seed and modifier id.
    let hs = f64::from(hash_str("c") % 1000);
    let random: Vec<f64> = (0..4)
        .map(|j| (hash1(j as f64 * 13.37 + s.seed as f64 + hs) - 0.5) * width)
        .collect();
    let on = |g: &StrandGeometry, centres: &[f64]| {
        tip_x(g)
            .iter()
            .all(|x| centres.iter().any(|c| (c - x).abs() < 1e-6))
    };
    assert!(on(&gen(&s), &random));
    // Half way between the even and the random place.
    let half: Vec<f64> = (0..4)
        .map(|j| {
            let even = ((j as f64 + 0.5) / 4.0 - 0.5) * width;
            (even + random[j]) / 2.0
        })
        .collect();
    let g = gen(&clump_with(&[("count", 4.0), ("centerRand", 0.5)], &[]));
    assert!(on(&g, &half));
    assert!(!on(&g, &random));
    // Below zero each centre goes the same way to the other side of its even place: a
    // single clump that Center random carries to the left at 1 lies as far right at -1.
    let mirrored: Vec<f64> = (0..4)
        .map(|j| {
            let even = ((j as f64 + 0.5) / 4.0 - 0.5) * width;
            2.0 * even - random[j]
        })
        .collect();
    let g = gen(&clump_with(&[("count", 4.0), ("centerRand", -1.0)], &[]));
    assert!(on(&g, &mirrored));
    let one = |r: f64| tip_x(&gen(&clump_with(&[("centerRand", r)], &[])))[0];
    assert!((one(1.0) + one(-1.0)).abs() < 1e-6 && one(1.0).abs() > 1e-4);
    assert!((one(0.5) + one(-0.5)).abs() < 1e-6);
    assert!(one(0.0).abs() < 1e-6);
    let info = ModifierType::Clump
        .params()
        .iter()
        .find(|p| p.key == "centerRand")
        .unwrap();
    assert_eq!((info.min, info.max), (-1.0, 1.0));
    // Translate X shifts random centres as well.
    let shifted: Vec<f64> = random.iter().map(|c| c + width / 2.0).collect();
    let g = gen(&clump_with(
        &[("count", 4.0), ("centerRand", 1.0), ("translateX", 1.0)],
        &[],
    ));
    assert!(on(&g, &shifted));
}

#[test]
fn a_clump_from_a_file_without_center_random_is_generated_as_before() {
    // What a project saved before the centres could be placed holds for a clump …
    let old: Modifier = serde_json::from_value(serde_json::json!(
        {"id": "c", "type": "clump", "visible": true,
         "count": 3, "strength": 0.7, "bias": 1.4, "rand": 0.3}
    ))
    .unwrap();
    assert_eq!(old.kind.get("centerRand"), Some(1.0));
    // … and the rule of that program, written out here.
    let s = strand(vec![old]);
    let g = gen(&s);
    let hs = f64::from(hash_str("c") % 1000);
    let seed = s.seed as f64;
    let centres: Vec<f64> = (0..3)
        .map(|j| (hash1(j as f64 * 13.37 + seed + hs) - 0.5) * s.spread)
        .collect();
    for (i, points) in by_index(&g).iter().enumerate() {
        let fi = i as f64;
        let mut r = Mulberry32::from_f64(seed * 7919.0 + fi * 104_729.0 + 17.0);
        let off = (r.next_f64() - 0.5) * s.spread;
        let mut mr = Mulberry32::from_f64(seed * 31.0 + fi * 977.0 + hs);
        let (_, b) = (mr.next_f64(), mr.next_f64());
        let centre = centres
            .iter()
            .copied()
            .min_by(|x, y| (x - off).abs().total_cmp(&(y - off).abs()))
            .unwrap();
        for (k, p) in points.iter().enumerate() {
            let t = k as f64 / 24.0;
            let mut x = off * W;
            x += (centre * W - x) * 0.7 * t.powf(1.4) * (1.0 - 0.3 * b);
            assert_eq!(p[0], x as f32, "spline {i} point {k}");
        }
    }
}

#[test]
fn the_mask_window_leaves_hairs_outside_it_alone() {
    let base = gen(&strand(vec![]));
    let half = Strand::default().spread * W / 2.0;
    // Only the right half is pulled to the middle.
    let g = gen(&clump_with(&[("maskLeft", 0.5)], &[]));
    let (mut left, mut right) = (0, 0);
    for (i, (root, tip)) in root_x(&g).iter().zip(tip_x(&g)).enumerate() {
        if *root < 0.0 {
            assert_eq!(by_index(&g)[i], by_index(&base)[i], "left of the window");
            left += 1;
        } else {
            assert!(tip.abs() < 1e-6, "root {root} tip {tip}");
            right += 1;
        }
    }
    assert!(left > 5 && right > 5);
    // Only the left half; and with a clump on the left edge those hairs travel there.
    let g = gen(&clump_with(
        &[("maskRight", 0.5), ("translateX", -1.0)],
        &[],
    ));
    for (root, tip) in root_x(&g).iter().zip(tip_x(&g)) {
        let want = if *root <= 0.0 { -half } else { *root };
        assert!((tip - want).abs() < 1e-6, "root {root} tip {tip}");
    }
    // An empty or reversed window: nothing is pulled.
    for params in [
        [("maskLeft", 1.0), ("maskRight", 1.0)],
        [("maskLeft", 0.7), ("maskRight", 0.3)],
        [("maskLeft", f64::NAN), ("maskRight", 1.0)],
    ] {
        assert_eq!(gen(&clump_with(&params, &[])), base, "{params:?}");
    }
}

#[test]
fn the_mask_curve_says_how_much_each_hair_is_pulled_across_the_window() {
    let width = Strand::default().spread * W;
    let u = |root: f64| root / width + 0.5;
    // Straight from 0 on the left to 1 on the right: the left edge stays, the right edge
    // goes all the way, in between in proportion.
    let g = gen(&clump_with(&[("curveLeft", 0.0), ("curveRight", 1.0)], &[]));
    for (root, tip) in root_x(&g).iter().zip(tip_x(&g)) {
        assert!((tip - root * (1.0 - u(*root))).abs() < 1e-6, "root {root}");
    }
    // The other way round it widens to the right.
    let g = gen(&clump_with(&[("curveLeft", 1.0), ("curveRight", 0.0)], &[]));
    for (root, tip) in root_x(&g).iter().zip(tip_x(&g)) {
        assert!((tip - root * u(*root)).abs() < 1e-6, "root {root}");
    }
    // The curve runs across the window, not across the strand: with a window over the
    // right half, the hair in the middle of the strand is at the start of the curve.
    let g = gen(&clump_with(
        &[
            ("maskLeft", 0.5),
            ("curveLeft", 0.0),
            ("curveRight", 1.0),
            ("translateX", -1.0),
        ],
        &[],
    ));
    for (root, tip) in root_x(&g).iter().zip(tip_x(&g)) {
        let want = if *root < 0.0 {
            *root
        } else {
            let k = (u(*root) - 0.5) / 0.5;
            root + (-width / 2.0 - root) * k
        };
        assert!(
            (tip - want).abs() < 1e-6,
            "root {root} tip {tip} want {want}"
        );
    }
    // A point in between: down to zero in the middle, smooth, never below zero or above one.
    let g = gen(&clump_with(&[], &[(0.5, 0.0)]));
    let curve = ThicknessProfile::new(1.0, 1.0, &[ThickPoint::new(0.5, 0.0)]);
    let mut moved_least = f64::MAX;
    for (root, tip) in root_x(&g).iter().zip(tip_x(&g)) {
        let k = curve.at(u(*root)).clamp(0.0, 1.0);
        assert!((tip - root * (1.0 - k)).abs() < 1e-6, "root {root}");
        if root.abs() > 0.02 {
            moved_least = moved_least.min((root - tip).abs() / root.abs());
        }
    }
    assert!(
        moved_least < 0.5,
        "hairs near the middle stay: {moved_least}"
    );
    // Values outside 0 … 1 are cut off: a curve at 3 pulls no further than the centre.
    let over = gen(&clump_with(&[("curveLeft", 3.0), ("curveRight", 3.0)], &[]));
    assert_eq!(over, gen(&clump_with(&[], &[])));
    // The default mask changes nothing: 1 everywhere.
    let plain = gen(&strand(vec![modifier(
        "c",
        ModifierType::Clump,
        &[("count", 1.0), ("strength", 1.0), ("rand", 0.0)],
    )]));
    assert_eq!(plain, gen(&clump_with(&[], &[])));
}

#[test]
fn a_translated_clump_is_smooth_at_adaptive_interpolation() {
    // The hairs of a clump on the edge travel up to the whole width of the strand, twice as
    // far as before: the adaptive interpolation gives them the points for it.
    for bias in [1.4, 3.0] {
        let s = Strand {
            spread: 1.0,
            ..clump_with(
                &[
                    ("translateX", 1.0),
                    ("bias", bias),
                    ("curveLeft", 1.0),
                    ("curveRight", 0.3),
                ],
                &[(0.4, 0.9)],
            )
        };
        let g = adaptive(&s);
        let limit = Quality::Render.tolerance().max_angle;
        let mut most = 0;
        for sp in 0..g.spline_count() {
            most = most.max(g.spline_segments(sp));
            for (t, angle) in joints(&g, sp) {
                assert!(angle <= limit * 1.05, "bias {bias}: {angle}° at {t}");
            }
        }
        assert!(most > 8, "bias {bias}: {most} segments");
        // And the points lie on the curve of a fine grid.
        let fine = generate_strand(
            &s,
            &StrandContext::in_card(&card(), &s).with_interpolation(Interpolation::fixed(512)),
            Quality::Render,
        );
        for sp in 0..g.spline_count() {
            let (t, p) = (g.spline_t(sp), g.spline_points(sp));
            for k in 0..t.len() {
                let at = f64::from(t[k]) * 512.0;
                if at.fract() == 0.0 {
                    assert_eq!(p[k], fine.spline_points(sp)[at as usize]);
                }
            }
        }
    }
}

#[test]
fn a_mirrored_spread_keeps_left_and_right_of_the_mask() {
    // A negative width draws the strand mirrored; "left" of the mask is still the left of
    // what is drawn.
    let s = Strand {
        spread: -0.85,
        ..clump_with(&[("maskLeft", 0.5), ("translateX", 1.0)], &[])
    };
    let g = gen(&s);
    let half = 0.85 * W / 2.0;
    for (root, tip) in root_x(&g).iter().zip(tip_x(&g)) {
        let want = if *root < 0.0 { *root } else { half };
        assert!((tip - want).abs() < 1e-6, "root {root} tip {tip}");
    }
}

// ---------------------------------------------------------------------------------------
// The mask on every modifier (`MOD-4`), strength curve of Clump, shared noise of
// Frizz, End of Bend, Freq random of Wave, and Contain (`MOD-5`).

/// Half the width of the box of the test strand, and its length.
fn box_of(s: &Strand) -> (f64, f64) {
    let ctx = StrandContext::in_card(&card(), s);
    ((s.spread * ctx.width).abs() / 2.0, ctx.length)
}

/// Thickness of every spline at its points, in index order.
fn widths_by_index(g: &StrandGeometry) -> Vec<Vec<f32>> {
    let mut v: Vec<_> = (0..g.spline_count())
        .map(|s| (g.splines[s].index, g.spline_thickness(s).to_vec()))
        .collect();
    v.sort_by_key(|e| e.0);
    v.into_iter().map(|e| e.1).collect()
}

#[test]
fn the_mask_limits_every_modifier_to_its_window() {
    // Each modifier with a mask over the right half: hairs rooted on the left are as if the
    // modifier were not there, hairs on the right as with the modifier in full.
    let cases: Vec<(ModifierType, Vec<(&str, f64)>)> = vec![
        (ModifierType::Clump, vec![("strength", 1.0), ("count", 1.0)]),
        (ModifierType::Wave, vec![("amp", 0.2)]),
        (ModifierType::Frizz, vec![("amp", 0.2), ("tipBias", 0.0)]),
        (ModifierType::Flyaway, vec![("percent", 1.0), ("amp", 2.0)]),
        (ModifierType::Cut, vec![("amount", 0.5), ("rand", 0.0)]),
        (ModifierType::Taper, vec![("start", 0.2)]),
        (ModifierType::Bend, vec![("angle", 60.0)]),
        (ModifierType::Contain, vec![("mode", 1.0), ("soft", 1.0)]),
    ];
    for (ty, params) in cases {
        // Contain needs something to hold back: a flyaway above it.
        let above = if ty == ModifierType::Contain {
            vec![modifier(
                "f",
                ModifierType::Flyaway,
                &[("percent", 1.0), ("amp", 3.0)],
            )]
        } else {
            Vec::new()
        };
        let with = |extra: &[(&str, f64)]| {
            let mut all = params.clone();
            all.extend_from_slice(extra);
            let mut mods = above.clone();
            mods.push(modifier("m", ty, &all));
            gen(&strand(mods))
        };
        let (none, full, masked) = (
            gen(&strand(above.clone())),
            with(&[]),
            with(&[("maskLeft", 0.5)]),
        );
        assert_ne!(none, full, "{}", ty.tag());
        let (roots, mut left, mut right) = (root_x(&none), 0, 0);
        let (p_none, p_full, p_masked) = (by_index(&none), by_index(&full), by_index(&masked));
        let (w_none, w_full, w_masked) = (
            widths_by_index(&none),
            widths_by_index(&full),
            widths_by_index(&masked),
        );
        for i in 0..roots.len() {
            if roots[i] < 0.0 {
                assert_eq!(p_masked[i], p_none[i], "{}: left hair {i}", ty.tag());
                assert_eq!(w_masked[i], w_none[i], "{}: left hair {i}", ty.tag());
                left += 1;
            } else {
                assert_eq!(p_masked[i], p_full[i], "{}: right hair {i}", ty.tag());
                assert_eq!(w_masked[i], w_full[i], "{}: right hair {i}", ty.tag());
                right += 1;
            }
        }
        assert!(left > 5 && right > 5);
        // The default mask is no mask: the same geometry as without the fields.
        assert_eq!(
            full,
            with(&[
                ("maskLeft", 0.0),
                ("maskRight", 1.0),
                ("curveLeft", 1.0),
                ("curveRight", 1.0)
            ]),
            "{}",
            ty.tag()
        );
    }
}

#[test]
fn the_mask_curve_scales_a_wave_and_a_cut() {
    // Half strength on the mask curve: half the amplitude of a wave …
    let base = gen(&strand(vec![]));
    let wave = |params: &[(&str, f64)]| {
        let mut all = vec![("amp", 0.2), ("ampRand", 0.0)];
        all.extend_from_slice(params);
        gen(&strand(vec![modifier("w", ModifierType::Wave, &all)]))
    };
    let (full, half) = (wave(&[]), wave(&[("curveLeft", 0.5), ("curveRight", 0.5)]));
    for ((b, f), h) in by_index(&base)
        .iter()
        .zip(by_index(&full))
        .zip(by_index(&half))
    {
        for k in 0..b.len() {
            let (want, got) = ((f[k][0] - b[k][0]) / 2.0, h[k][0] - b[k][0]);
            assert!((want - got).abs() < 1e-6, "point {k}: {want} {got}");
        }
    }
    // … and half the amount of a length cut.
    let cut = |params: &[(&str, f64)]| {
        let mut all = vec![("amount", 0.6), ("rand", 0.0)];
        all.extend_from_slice(params);
        gen(&strand(vec![modifier("c", ModifierType::Cut, &all)]))
    };
    let length = |g: &StrandGeometry| {
        let p = &by_index(g)[0];
        f64::from(p[24][1] - p[0][1])
    };
    let whole = length(&base);
    assert!((length(&cut(&[])) - whole * 0.4).abs() < 1e-6);
    let masked = cut(&[("curveLeft", 0.5), ("curveRight", 0.5)]);
    assert!((length(&masked) - whole * 0.7).abs() < 1e-6);
    // A taper under half a mask thins half as much.
    let taper = |params: &[(&str, f64)]| {
        let mut all = vec![("start", 0.0), ("power", 1.0)];
        all.extend_from_slice(params);
        widths_by_index(&gen(&strand(vec![modifier(
            "t",
            ModifierType::Taper,
            &all,
        )])))
    };
    let plain = widths_by_index(&base);
    let (full, half) = (
        taper(&[]),
        taper(&[("curveLeft", 0.5), ("curveRight", 0.5)]),
    );
    for k in [6, 12, 18] {
        let want = (plain[0][k] + full[0][k]) / 2.0;
        assert!((half[0][k] - want).abs() < 1e-7, "point {k}");
    }
}

#[test]
fn the_strength_curve_of_a_clump_shapes_the_pull_along_the_hair() {
    let clump = |params: &[(&str, f64)], points: &[(f64, f64)]| {
        let mut m = modifier(
            "c",
            ModifierType::Clump,
            &[
                ("count", 1.0),
                ("strength", 1.0),
                ("rand", 0.0),
                ("bias", 1.0),
            ],
        );
        for (k, v) in params {
            assert!(m.kind.set(k, *v), "{k}");
        }
        assert!(m.kind.set_curve(
            "strengthPts",
            points
                .iter()
                .map(|(t, v)| ThickPoint::new(*t, *v))
                .collect()
        ));
        gen(&strand(vec![m]))
    };
    let base = by_index(&gen(&strand(vec![])));
    // How much of the way to the centre (0) a hair has gone at point `k`.
    let pulled = |g: &StrandGeometry, k: usize| {
        let p = by_index(g);
        let i = (0..p.len())
            .find(|&i| base[i][0][0].abs() > 0.02)
            .expect("a hair off the centre");
        1.0 - f64::from(p[i][k][0]) / f64::from(base[i][k][0])
    };
    // The default: a straight line from 0 at the root to 1 at the tip, to the power bias.
    let line = clump(&[], &[]);
    for k in [0, 6, 12, 24] {
        assert!((pulled(&line, k) - k as f64 / 24.0).abs() < 1e-5, "{k}");
    }
    let biased = clump(&[("bias", 2.0)], &[]);
    assert!((pulled(&biased, 12) - 0.25).abs() < 1e-5);
    // A point holds the clump open until late: 0.1 at half the length.
    let late = clump(&[], &[(0.5, 0.1)]);
    assert!((pulled(&late, 12) - 0.1).abs() < 1e-5);
    assert!((pulled(&late, 24) - 1.0).abs() < 1e-5);
    assert!(pulled(&late, 6) < 0.1);
    // Bias is a power on the curve as drawn.
    let squared = clump(&[("bias", 2.0)], &[(0.5, 0.1)]);
    assert!((pulled(&squared, 12) - 0.01).abs() < 1e-5);
    // The ends are free: a clump that is closed at the root and opens towards the tip.
    let opening = clump(&[("strengthRoot", 1.0), ("strengthTip", 0.0)], &[]);
    assert!((pulled(&opening, 0) - 1.0).abs() < 1e-5);
    assert!(pulled(&opening, 24).abs() < 1e-5);
    // A smooth curve stays smooth in the hair at adaptive interpolation.
    let mut m = modifier(
        "c",
        ModifierType::Clump,
        &[
            ("count", 1.0),
            ("strength", 1.0),
            ("rand", 0.0),
            ("bias", 1.0),
        ],
    );
    m.kind.set_curve(
        "strengthPts",
        vec![ThickPoint::new(0.3, 0.02), ThickPoint::new(0.6, 0.9)],
    );
    let g = adaptive(&strand(vec![m]));
    let limit = Quality::Render.tolerance().max_angle;
    for sp in 0..g.spline_count() {
        for (t, angle) in joints(&g, sp) {
            assert!(angle <= limit * 1.05, "{angle}° at {t}");
        }
    }
}

#[test]
fn shared_noise_lets_all_hairs_of_a_frizz_move_together() {
    let base = by_index(&gen(&strand(vec![])));
    let frizz = |params: &[(&str, f64)]| {
        let mut all = vec![("amp", 0.2), ("tipBias", 0.0)];
        all.extend_from_slice(params);
        by_index(&gen(&strand(vec![modifier(
            "f",
            ModifierType::Frizz,
            &all,
        )])))
    };
    // What the frizz adds to hair `i` at point `k`.
    let moved = |g: &[Vec<[f32; 2]>], i: usize, k: usize| f64::from(g[i][k][0] - base[i][k][0]);
    // On its own (as always): two hairs move differently.
    let own = frizz(&[]);
    assert!((1..25).any(|k| (moved(&own, 0, k) - moved(&own, 1, k)).abs() > 1e-3));
    // Shared in full: every hair moves like the first.
    let shared = frizz(&[("shared", 1.0)]);
    for i in 1..shared.len() {
        for k in 0..25 {
            assert!(
                (moved(&shared, i, k) - moved(&shared, 0, k)).abs() < 1e-6,
                "hair {i} point {k}"
            );
        }
    }
    assert!((1..25).any(|k| moved(&shared, 0, k).abs() > 1e-3));
    // Half: half of each.
    let half = frizz(&[("shared", 0.5)]);
    for k in [5, 12, 20] {
        let want = (moved(&own, 3, k) + moved(&shared, 3, k)) / 2.0;
        assert!((moved(&half, 3, k) - want).abs() < 1e-6, "point {k}");
    }
    // Two frizz modifiers do not share their noise with each other.
    let other = by_index(&gen(&strand(vec![modifier(
        "g",
        ModifierType::Frizz,
        &[("amp", 0.2), ("tipBias", 0.0), ("shared", 1.0)],
    )])));
    assert!((1..25).any(|k| (moved(&other, 0, k) - moved(&shared, 0, k)).abs() > 1e-3));
    // Amp random: the same course, another size for each hair.
    let sized = frizz(&[("shared", 1.0), ("ampRand", 1.0)]);
    let ratio = |i: usize| moved(&sized, i, 12) / moved(&shared, i, 12);
    let ratios: Vec<f64> = (0..sized.len()).map(ratio).collect();
    assert!(ratios.iter().all(|r| (0.0..=2.0).contains(r)), "{ratios:?}");
    assert!(ratios.iter().any(|r| (r - ratios[0]).abs() > 0.2));
    for (i, r) in ratios.iter().enumerate().take(4) {
        assert!((moved(&sized, i, 20) - moved(&shared, i, 20) * r).abs() < 1e-6);
    }
}

#[test]
fn a_bend_ends_and_the_hair_runs_on_straight() {
    let bend = |params: &[(&str, f64)]| {
        let mut all = vec![("angle", 90.0), ("rand", 0.0)];
        all.extend_from_slice(params);
        by_index(&gen(&strand(vec![modifier("b", ModifierType::Bend, &all)])))
    };
    let direction = |p: &[[f32; 2]], k: usize| {
        let (dx, dy) = (
            f64::from(p[k + 1][0] - p[k][0]),
            f64::from(p[k + 1][1] - p[k][1]),
        );
        dx.atan2(dy).to_degrees()
    };
    // End at half the strand: 90° are reached there, and the rest is a straight line.
    let half = bend(&[("end", 0.5)]);
    for hair in half.iter().take(8) {
        for k in 12..24 {
            assert!((direction(hair, k) - 90.0).abs() < 1e-3, "segment {k}");
        }
        assert!(direction(hair, 0) < 10.0);
        assert!((direction(hair, 6) - 45.0).abs() < 5.0);
    }
    // Start and End: straight, arc, straight.
    let middle = bend(&[("start", 0.25), ("end", 0.75), ("angle", -60.0)]);
    for hair in middle.iter().take(8) {
        for k in 0..6 {
            assert!(direction(hair, k).abs() < 1e-3, "segment {k}");
        }
        for k in 18..24 {
            assert!((direction(hair, k) + 60.0).abs() < 1e-3, "segment {k}");
        }
    }
    // The hair keeps its length whatever End is (a bend moves, it does not stretch).
    let length = |p: &[[f32; 2]]| {
        (0..24)
            .map(|k| {
                let (dx, dy) = (
                    f64::from(p[k + 1][0] - p[k][0]),
                    f64::from(p[k + 1][1] - p[k][1]),
                );
                dx.hypot(dy)
            })
            .sum::<f64>()
    };
    let straight = by_index(&gen(&strand(vec![])));
    // (The centre line keeps it; a hair beside it is on the inside or outside of the arc.)
    let i = (0..straight.len())
        .min_by(|&a, &b| straight[a][0][0].abs().total_cmp(&straight[b][0][0].abs()))
        .unwrap();
    assert!((length(&half[i]) - length(&straight[i])).abs() < 0.01 * length(&straight[i]));
    // End at 1 is the bend as it always was; End before Start bends nothing.
    assert_eq!(bend(&[]), bend(&[("end", 1.0)]));
    assert_eq!(bend(&[("start", 0.6), ("end", 0.4)]), straight);
    assert!(all_finite(&gen(&strand(vec![modifier(
        "b",
        ModifierType::Bend,
        &[("angle", 720.0), ("end", 1e-9), ("rand", 1.0)]
    )]))));
}

#[test]
fn freq_random_gives_every_hair_of_a_wave_its_own_wave_length() {
    let wave = |params: &[(&str, f64)]| {
        let mut all = vec![
            ("amp", 0.2),
            ("freq", 2.0),
            ("ampRand", 0.0),
            ("phaseRand", 0.0),
        ];
        all.extend_from_slice(params);
        let s = strand(vec![modifier("w", ModifierType::Wave, &all)]);
        let g = generate_strand(
            &s,
            &StrandContext::in_card(&card(), &s).with_interpolation(Interpolation::fixed(240)),
            Quality::Render,
        );
        by_index(&g)
    };
    // Where a hair crosses its own straight line for the first time after the start: half
    // a wave length.
    let first_crossing = |hair: &[[f32; 2]]| {
        let x0 = hair[0][0];
        (60..240)
            .find(|&k| (hair[k][0] - x0) * (hair[k + 1][0] - x0) <= 0.0)
            .unwrap_or(240)
    };
    let even = wave(&[]);
    let crossings: Vec<usize> = even.iter().map(|h| first_crossing(h)).collect();
    assert!(
        crossings.iter().all(|c| *c == crossings[0]),
        "{crossings:?}"
    );
    assert_eq!(wave(&[("freqRand", 0.0)]), even);
    let varied = wave(&[("freqRand", 0.5)]);
    let crossings: Vec<usize> = varied.iter().map(|h| first_crossing(h)).collect();
    let (least, most) = (
        *crossings.iter().min().unwrap(),
        *crossings.iter().max().unwrap(),
    );
    // Frequencies between 1 and 3: half waves between a sixth and a half of the hair.
    assert!(most > least + 20, "{crossings:?}");
    assert!(least >= 38 && most <= 122, "{crossings:?}");
    // Smooth at adaptive interpolation as well: the start grid knows the shortest wave.
    let s = strand(vec![modifier(
        "w",
        ModifierType::Wave,
        &[("amp", 0.05), ("freq", 6.0), ("freqRand", 1.0)],
    )]);
    let g = adaptive(&s);
    let limit = Quality::Render.tolerance().max_angle;
    for sp in 0..g.spline_count() {
        for (t, angle) in joints(&g, sp) {
            assert!(angle <= limit * 1.05, "{angle}° at {t}");
        }
    }
}

/// A strand whose hairs leave its box: flyaways to both sides and a bend to the right.
fn leaving(contain: &[(&str, f64)]) -> Strand {
    let mut mods = vec![
        modifier("b", ModifierType::Bend, &[("angle", 25.0)]),
        modifier(
            "f",
            ModifierType::Flyaway,
            &[("percent", 0.5), ("amp", 1.5)],
        ),
    ];
    if !contain.is_empty() {
        mods.push(modifier("k", ModifierType::Contain, contain));
    }
    strand(mods)
}

/// `true` if every point of the geometry lies in the box of the strand.
fn inside_box(g: &StrandGeometry, s: &Strand, slack: f64) -> bool {
    let (half, h) = box_of(s);
    g.positions
        .iter()
        .all(|p| f64::from(p[0]).abs() <= half + slack && f64::from(p[1]).abs() <= h / 2.0 + slack)
}

#[test]
fn contain_bends_the_hairs_so_that_none_leaves_the_box() {
    let free = leaving(&[]);
    assert!(
        !inside_box(&gen(&free), &free, 1e-6),
        "the test strand leaves"
    );
    for soft in [0.0, 0.3, 1.0] {
        let s = leaving(&[("mode", 1.0), ("soft", soft)]);
        let (g, a) = (gen(&s), adaptive(&s));
        assert!(inside_box(&g, &s, 1e-6), "soft {soft}");
        assert!(inside_box(&a, &s, 1e-6), "soft {soft}, adaptive");
        // No hair is lost and none is cut short: the roots and the count stay.
        assert_eq!(g.spline_count(), gen(&free).spline_count());
        assert_eq!(root_x(&g), root_x(&gen(&free)));
    }
    // A hair that stays well inside is not touched.
    let calm = strand(vec![modifier(
        "w",
        ModifierType::Wave,
        &[("amp", 0.01), ("ampRand", 0.0)],
    )]);
    let mut held = calm.clone();
    held.mods.push(modifier(
        "k",
        ModifierType::Contain,
        &[("mode", 1.0), ("soft", 0.2)],
    ));
    let (half, _) = box_of(&calm);
    let (free_g, held_g) = (by_index(&gen(&calm)), by_index(&gen(&held)));
    let mut untouched = 0;
    for (a, b) in free_g.iter().zip(&held_g) {
        // Within 80 % of the room to both edges all the way.
        let room = half - f64::from(a[0][0]).abs();
        if a.iter()
            .all(|p| f64::from((p[0] - a[0][0]).abs()) < room * 0.8)
        {
            assert_eq!(a, b);
            untouched += 1;
        }
    }
    assert!(untouched > 10, "{untouched}");
    // With softness the turn has no kink: the angle limit of the adaptive interpolation
    // holds along every hair.
    let s = Strand {
        count: 60,
        ..leaving(&[("mode", 1.0), ("soft", 0.6)])
    };
    let g = adaptive(&s);
    let limit = Quality::Render.tolerance().max_angle;
    let mut most = 0.0f64;
    for sp in 0..g.spline_count() {
        for (_, angle) in joints(&g, sp) {
            most = most.max(angle);
        }
    }
    assert!(most <= limit * 1.05, "{most}°");
    // It holds what the modifiers above it did; a flyaway below it is free again.
    let mut below = leaving(&[("mode", 1.0)]);
    below.mods.swap(1, 2);
    assert!(!inside_box(&gen(&below), &below, 1e-6));
}

/// Distance of a point from a polyline.
fn distance_to(line: &[[f32; 2]], p: [f32; 2]) -> f64 {
    let (px, py) = (f64::from(p[0]), f64::from(p[1]));
    line.windows(2)
        .map(|w| {
            let (ax, ay) = (f64::from(w[0][0]), f64::from(w[0][1]));
            let (bx, by) = (f64::from(w[1][0]), f64::from(w[1][1]));
            let (dx, dy) = (bx - ax, by - ay);
            let len2 = dx * dx + dy * dy;
            let k = if len2 > 0.0 {
                (((px - ax) * dx + (py - ay) * dy) / len2).clamp(0.0, 1.0)
            } else {
                0.0
            };
            (px - ax - dx * k).hypot(py - ay - dy * k)
        })
        .fold(f64::MAX, f64::min)
}

#[test]
fn contain_cuts_the_hairs_where_they_leave_the_box() {
    let free = leaving(&[]);
    let (half, h) = box_of(&free);
    let fine = |s: &Strand| {
        generate_strand(
            s,
            &StrandContext::in_card(&card(), s).with_interpolation(Interpolation::fixed(480)),
            Quality::Render,
        )
    };
    let uncut = by_index(&fine(&free));
    let leaves = |hair: &[[f32; 2]]| {
        hair.iter()
            .any(|p| f64::from(p[0]).abs() > half + 1e-7 || f64::from(p[1]).abs() > h / 2.0 + 1e-7)
    };
    assert!(uncut.iter().filter(|hair| leaves(hair)).count() > 10);
    assert!(uncut.iter().filter(|hair| !leaves(hair)).count() > 3);

    // Without randomness: every hair that leaves ends on the border, on its own course.
    let s = leaving(&[("mode", 0.0), ("rand", 0.0)]);
    let g = gen(&s);
    assert!(inside_box(&g, &s, 1e-5));
    assert_eq!(g.spline_count(), uncut.len(), "no hair is lost here");
    let cut = by_index(&g);
    let widths = widths_by_index(&g);
    let whole = widths_by_index(&gen(&free));
    for (i, hair) in cut.iter().enumerate() {
        if leaves(&uncut[i]) {
            let end = hair[24];
            let on_border = (f64::from(end[0]).abs() - half).abs() < 2e-5
                || (f64::from(end[1]).abs() - h / 2.0).abs() < 2e-5;
            assert!(on_border, "hair {i} ends at {end:?}");
            for p in hair {
                assert!(
                    distance_to(&uncut[i], *p) < 2e-5,
                    "hair {i} leaves its course"
                );
            }
            // The hair is shorter, with its whole thickness profile: the tip is the tip.
            assert_eq!(widths[i][0], whole[i][0]);
            assert_eq!(widths[i][24], whole[i][24]);
        } else {
            // A hair that stays inside is the hair it was.
            assert_eq!(*hair, by_index(&gen(&free))[i], "hair {i}");
        }
    }
    // With randomness the cut hairs end earlier, each by another share, never later. (A
    // hair that is left with almost nothing is dropped, so look the hairs up by index.)
    let g = gen(&leaving(&[("mode", 0.0), ("rand", 1.0)]));
    let random: std::collections::HashMap<u32, Vec<[f32; 2]>> = (0..g.spline_count())
        .map(|sp| (g.splines[sp].index, g.spline_points(sp).to_vec()))
        .collect();
    let reach = |hair: &[[f32; 2]]| f64::from(hair[24][1] - hair[0][1]);
    let mut shares = Vec::new();
    for i in 0..cut.len() {
        let Some(hair) = random.get(&(i as u32)) else {
            assert!(leaves(&uncut[i]), "only a cut hair can be dropped");
            shares.push(0.0);
            continue;
        };
        if leaves(&uncut[i]) {
            assert!(reach(hair) <= reach(&cut[i]) + 1e-6);
            shares.push(reach(hair) / reach(&cut[i]));
            for p in hair {
                assert!(distance_to(&uncut[i], *p) < 2e-5);
            }
        } else {
            assert_eq!(*hair, cut[i]);
        }
    }
    let (least, most) = shares
        .iter()
        .fold((f64::MAX, 0.0f64), |(a, b), s| (a.min(*s), b.max(*s)));
    assert!(least < 0.5 && most > 0.7, "{least} … {most}");
    // The mask: only hairs rooted in the right half are cut.
    let masked = by_index(&gen(&leaving(&[
        ("mode", 0.0),
        ("rand", 0.0),
        ("maskLeft", 0.5),
    ])));
    let whole_hairs = by_index(&gen(&free));
    for i in 0..masked.len() {
        if whole_hairs[i][0][0] < 0.0 {
            assert_eq!(masked[i], whole_hairs[i]);
        } else {
            assert_eq!(masked[i], cut[i]);
        }
    }
    // Cut and Bend are the two values of one parameter.
    let info = ModifierType::Contain.params()[0];
    assert_eq!((info.key, info.choices), ("mode", &["Cut", "Bend"][..]));
}

#[test]
fn contain_is_stable_with_extreme_values_and_on_a_custom_spline() {
    // Hairs that shoot out of the box at once: what is left of each is short, inside, and
    // still a hair.
    let mut s = strand(vec![
        modifier(
            "f",
            ModifierType::Flyaway,
            &[("percent", 1.0), ("amp", 400.0)],
        ),
        modifier("k", ModifierType::Contain, &[("mode", 0.0), ("rand", 0.0)]),
    ]);
    let g = gen(&s);
    assert!(g.spline_count() > 30 && all_finite(&g));
    assert!(inside_box(&g, &s, 1e-5));
    let (_, h) = box_of(&s);
    for sp in 0..g.spline_count() {
        let p = g.spline_points(sp);
        let length = f64::from(p[24][1] - p[0][1]);
        assert!(length > 0.0 && length < h * 0.2, "{length}");
    }
    // A hair that would be cut down to nothing is dropped, not left as a dot.
    s.mods[0] = modifier(
        "f",
        ModifierType::Flyaway,
        &[("percent", 1.0), ("amp", 1e7)],
    );
    assert_eq!(gen(&s).spline_count(), 0);
    s.mods[0] = modifier(
        "f",
        ModifierType::Flyaway,
        &[("percent", 1.0), ("amp", 400.0)],
    );
    // The same strand, bent instead: every hair is there and inside.
    s.mods[1] = modifier("k", ModifierType::Contain, &[("mode", 1.0)]);
    let g = gen(&s);
    assert_eq!(g.spline_count(), 40);
    assert!(inside_box(&g, &s, 1e-6) && all_finite(&g));
    // Values far outside their ranges.
    for params in [
        [("mode", 7.0), ("rand", -3.0), ("soft", 50.0)],
        [("mode", -1.0), ("rand", 1e9), ("soft", f64::NAN)],
        [("mode", f64::NAN), ("rand", f64::NAN), ("soft", -4.0)],
    ] {
        s.mods[1] = modifier("k", ModifierType::Contain, &params);
        assert!(all_finite(&gen(&s)), "{params:?}");
        assert!(all_finite(&adaptive(&s)), "{params:?}");
    }
    // On a custom spline the box is the strand along the curve: offsets across it and the
    // length along it. The hairs stay within the width of the strand beside the curve.
    let c = Card {
        id: "c".into(),
        w: 0.25,
        h: 1.5,
        ..Card::default()
    };
    let spline = CustomSpline {
        pts: vec![
            SplinePoint {
                u: 0.3,
                v: 0.0,
                ..SplinePoint::default()
            },
            SplinePoint {
                u: 0.7,
                v: 1.0,
                ..SplinePoint::default()
            },
        ],
        ..CustomSpline::default()
    };
    let on = |contain: bool| {
        let mut st = leaving(if contain { &[("mode", 1.0)] } else { &[] });
        st.spread = 0.25;
        let ctx = StrandContext::on_spline(&c, &spline, &st);
        (generate_strand(&st, &ctx, Quality::Render), ctx)
    };
    let (free, ctx) = on(false);
    let (held, _) = on(true);
    assert!(all_finite(&held));
    let path = ctx.path.as_ref().unwrap();
    // Distance of every point from the curve of the spline.
    let line: Vec<[f32; 2]> = (0..=400)
        .map(|k| {
            let p = path.samples.at(k as f64 / 400.0).offset(0.0);
            [p[0] as f32, p[1] as f32]
        })
        .collect();
    let widest = |g: &StrandGeometry| {
        g.positions
            .iter()
            .map(|p| distance_to(&line, *p))
            .fold(0.0, f64::max)
    };
    let half = 0.25 * 0.25 / 2.0;
    assert!(widest(&free) > half * 1.5, "{}", widest(&free));
    assert!(widest(&held) <= half + 1e-4, "{}", widest(&held));
}

// ------------------------------------------------------------------------------------------
// Contain in mode Bend turns a hair in instead of pressing it onto the border, and the
// margin (`MOD-5`).

/// The card and the strand of `Card_01_Problem` in the project the fault was reported with
/// (2026-12-21): flyaways and frizz that carry the hairs far out of a long, narrow strand.
fn wild(contain: &[(&str, f64)]) -> (Card, Strand) {
    let c = Card {
        id: "c".into(),
        w: 0.1654,
        h: 1.9692,
        ..Card::default()
    };
    let mut mods = vec![
        modifier(
            "n33",
            ModifierType::Flyaway,
            &[("percent", 0.6), ("amp", 0.45)],
        ),
        modifier("n34", ModifierType::Frizz, &[("amp", 0.298), ("freq", 8.0)]),
    ];
    if !contain.is_empty() {
        mods.push(modifier("n86", ModifierType::Contain, contain));
    }
    let s = Strand {
        id: "n4".into(),
        count: 60,
        seed: 1,
        spread: 1.0,
        root_end: 0.0,
        tip_start: 87.949,
        root_bias: 0.677,
        tip_bias: 0.594,
        mods,
        ..Strand::default()
    };
    (c, s)
}

/// The strand in its card with 512 even steps: fine enough to see every turn.
fn fine_in(c: &Card, s: &Strand) -> StrandGeometry {
    generate_strand(
        s,
        &StrandContext::in_card(c, s).with_interpolation(Interpolation::fixed(512)),
        Quality::Render,
    )
}

/// Largest distance of a point from the centre line of the strand, across.
fn widest_x(g: &StrandGeometry) -> f64 {
    g.positions
        .iter()
        .map(|p| f64::from(p[0]).abs())
        .fold(0.0, f64::max)
}

/// The longest stretch a hair runs on the border at `half` (within `eps`), in document units.
fn longest_run_on_border(g: &StrandGeometry, half: f64, eps: f64) -> f64 {
    let mut longest = 0.0f64;
    for sp in 0..g.spline_count() {
        let p = g.spline_points(sp);
        let mut run = 0.0;
        for k in 1..p.len() {
            let near = |q: [f32; 2]| f64::from(q[0]).abs() >= half - eps;
            if near(p[k]) && near(p[k - 1]) {
                run += f64::from(p[k][0] - p[k - 1][0]).hypot(f64::from(p[k][1] - p[k - 1][1]));
                longest = longest.max(run);
            } else {
                run = 0.0;
            }
        }
    }
    longest
}

fn sharpest_joint(g: &StrandGeometry) -> f64 {
    (0..g.spline_count())
        .flat_map(|sp| joints(g, sp))
        .map(|(_, angle)| angle)
        .fold(0.0, f64::max)
}

#[test]
fn contain_bend_turns_a_hair_in_and_never_presses_it_onto_the_border() {
    let (c, free) = wild(&[]);
    let half = free.spread * c.w / 2.0;
    let raw = fine_in(&c, &free);
    // The hairs leave by more than half the width of the strand, for long stretches.
    assert!(widest_x(&raw) > half * 1.5, "{}", widest_x(&raw));
    assert!(longest_run_on_border(&raw, half, 0.0) > 0.2 * c.h);
    let raw_hairs = by_index(&raw);
    let stays = |hair: &[[f32; 2]]| hair.iter().all(|p| f64::from(p[0]).abs() < half);
    assert!(raw_hairs.iter().filter(|h| stays(h)).count() >= 10);
    assert!(raw_hairs.iter().filter(|h| !stays(h)).count() >= 10);

    for soft in [0.0, 0.5, 1.0] {
        let (_, s) = wild(&[("mode", 1.0), ("rand", 0.731), ("soft", soft)]);
        let g = fine_in(&c, &s);
        assert_eq!(g.spline_count(), raw.spline_count());
        // No point is outside.
        assert!(widest_x(&g) <= half + 1e-7, "soft {soft}: {}", widest_x(&g));
        // The hairs still come close to the border: they are held, not pulled to the middle.
        assert!(widest_x(&g) > half * 0.9, "soft {soft}: {}", widest_x(&g));
        // None runs along the border. (The earlier rule pressed hairs onto it for a
        // quarter of the strand length at soft 0 and for 8 % at soft 1.)
        let run = longest_run_on_border(&g, half, half * 2e-4);
        assert!(run < 0.005 * c.h, "soft {soft}: {run}");
        // No kink: the sharpest joint is what the hairs have of their own. (Earlier rule:
        // 16 to 17 degrees at these steps, against 1.8 of the free hairs.)
        let (bent, own) = (sharpest_joint(&g), sharpest_joint(&raw));
        assert!(bent < own + 1.5, "soft {soft}: {bent}° against {own}°");
        // The roots stay, and a hair that never leaves is the hair it was.
        assert_eq!(root_x(&g), root_x(&raw));
        for (a, b) in raw_hairs.iter().zip(&by_index(&g)) {
            if stays(a) {
                assert_eq!(a, b, "soft {soft}");
            }
        }
    }
    // The softness is the reach: at 1 a hair gives way over a longer stretch than at 0, so
    // more of it differs from the free hair.
    let moved = |soft: f64| {
        let (_, s) = wild(&[("mode", 1.0), ("soft", soft)]);
        fine_in(&c, &s)
            .positions
            .iter()
            .zip(&raw.positions)
            .filter(|(p, q)| (p[0] - q[0]).abs() > 1e-6)
            .count()
    };
    let (tight, wide) = (moved(0.0), moved(1.0));
    assert!(wide as f64 > tight as f64 * 1.3, "{tight} / {wide}");
}

/// How far the 512-step curve of a hair is from its polyline `hair`, at most.
fn off_the_hair(fine: &[[f32; 2]], hair: &[[f32; 2]]) -> f64 {
    fine.iter()
        .map(|p| distance_to(hair, *p))
        .fold(0.0, f64::max)
}

#[test]
fn contain_bend_has_one_shape_in_every_quality() {
    // Flyaways alone are smooth arcs: every turn of the held hair beyond that comes from
    // Contain. The wild strand has frizz on top.
    let smooth = |contain: &[(&str, f64)]| {
        let (c, mut s) = wild(contain);
        s.mods.remove(1);
        s.mods[0] = modifier(
            "f",
            ModifierType::Flyaway,
            &[("percent", 1.0), ("amp", 1.2)],
        );
        (c, s)
    };
    for soft in [0.0, 0.5, 1.0] {
        let params = [("mode", 1.0), ("soft", soft)];
        for (name, (c, s), (_, free)) in [
            ("smooth", smooth(&params), smooth(&[])),
            ("wild", wild(&params), wild(&[])),
        ] {
            let reference = by_index(&fine_in(&c, &s));
            let free_reference = by_index(&fine_in(&c, &free));
            let half = s.spread * c.w / 2.0;
            assert!(widest_x(&fine_in(&c, &free)) > half * 1.5);
            for q in Quality::ALL {
                let what = format!("{name}, {q:?}, soft {soft}");
                let g = generate_strand(&s, &StrandContext::in_card(&c, &s), q);
                assert!(widest_x(&g) <= half + 1e-7, "{what}");
                let chord = q.tolerance().chord;
                // What the adaptive subdivision makes of the free hairs of this strand.
                let free_g = generate_strand(&free, &StrandContext::in_card(&c, &free), q);
                let free_off = (0..free_g.spline_count())
                    .map(|sp| {
                        let fine = &free_reference[free_g.splines[sp].index as usize];
                        off_the_hair(fine, free_g.spline_points(sp))
                    })
                    .fold(0.0, f64::max);
                for sp in 0..g.spline_count() {
                    let fine = &reference[g.splines[sp].index as usize];
                    let hair = g.spline_points(sp);
                    // Every point of the hair lies on the one curve …
                    for p in hair {
                        let d = distance_to(fine, *p);
                        assert!(d < 2e-5, "{what}: {d} off the curve");
                    }
                    // … and the adaptive subdivision has seen every turn Contain gave it:
                    // the hair is as close to its curve as the free hairs are to theirs.
                    let d = off_the_hair(fine, hair);
                    assert!(
                        d < (chord * 3.0).max(free_off * 1.05),
                        "{what}: {d} off the hair, {free_off} without Contain"
                    );
                    if name == "smooth" {
                        assert!(d < chord * 3.0, "{what}: {d} off the hair");
                    }
                }
                // The angle limit of the quality holds at every joint.
                let limit = q.tolerance().max_angle;
                assert!(sharpest_joint(&g) <= limit * 1.05, "{what}");
            }
        }
    }
}

#[test]
fn contain_bend_holds_a_hair_that_leaves_again_and_again() {
    // A wave three times as wide as the strand: every hair leaves on both sides, five times.
    let wave = modifier(
        "w",
        ModifierType::Wave,
        &[("amp", 1.5), ("freq", 5.0), ("ampRand", 0.3)],
    );
    let free = strand(vec![wave.clone()]);
    let (half, _) = box_of(&free);
    let fine = |s: &Strand| fine_in(&card(), s);
    assert!(widest_x(&fine(&free)) > half * 4.0);
    for soft in [0.0, 0.5, 1.0] {
        let s = strand(vec![
            wave.clone(),
            modifier("k", ModifierType::Contain, &[("mode", 1.0), ("soft", soft)]),
        ]);
        let g = fine(&s);
        assert!(all_finite(&g));
        assert!(widest_x(&g) <= half + 1e-7, "soft {soft}");
        assert!(longest_run_on_border(&g, half, half * 2e-4) < 0.005 * H);
        // The wave is still a wave, turning no faster than the free one.
        assert!(sharpest_joint(&g) <= sharpest_joint(&fine(&free)) + 1.0);
        assert_eq!(root_x(&g), root_x(&fine(&free)));
        assert!(inside_box(&adaptive(&s), &s, 1e-7));
    }
    // Two Contain in one stack, and Bend after Cut: each sees what the one above left.
    for first in [0.0, 1.0] {
        let s = strand(vec![
            wave.clone(),
            modifier("k1", ModifierType::Contain, &[("mode", first)]),
            modifier(
                "f",
                ModifierType::Flyaway,
                &[("percent", 1.0), ("amp", 2.0)],
            ),
            modifier("k2", ModifierType::Contain, &[("mode", 1.0)]),
        ]);
        for g in [fine(&s), adaptive(&s)] {
            assert!(all_finite(&g) && g.spline_count() > 0);
            assert!(inside_box(&g, &s, 1e-7), "first mode {first}");
        }
    }
}

#[test]
fn the_margin_of_contain_keeps_a_strip_along_both_edges_free() {
    // Without a margin and without a hair that leaves, Contain changes nothing.
    let calm = strand(vec![modifier(
        "w",
        ModifierType::Wave,
        &[("amp", 0.01), ("ampRand", 0.0)],
    )]);
    let (half, _) = box_of(&calm);
    let with = |base: &Strand, params: &[(&str, f64)]| {
        let mut s = base.clone();
        s.mods.push(modifier("k", ModifierType::Contain, params));
        s
    };
    let plain = strand(Vec::new());
    for mode in [0.0, 1.0] {
        let held = with(&plain, &[("mode", mode), ("margin", 0.0)]);
        assert_eq!(gen(&held), gen(&plain));
        assert_eq!(adaptive(&held), adaptive(&plain));
        // With a margin the strand is squeezed across into the narrower box: straight
        // hairs stay straight, evenly spread, and keep their length.
        let squeezed = gen(&with(&plain, &[("mode", mode), ("margin", 0.25)]));
        let whole = gen(&plain);
        assert_eq!(squeezed.spline_count(), whole.spline_count());
        for (p, q) in squeezed.positions.iter().zip(&whole.positions) {
            assert!((p[0] - q[0] * 0.75).abs() < 1e-7 && p[1] == q[1]);
        }
        assert!(widest_x(&squeezed) > half * 0.75 * 0.9);
    }
    // Hairs that leave: none reaches into the strip, in both modes.
    let (c, free) = wild(&[]);
    let half = free.spread * c.w / 2.0;
    for margin in [0.2, 0.5] {
        let inner = half * (1.0 - margin);
        for mode in [0.0, 1.0] {
            let (_, s) = wild(&[("mode", mode), ("rand", 0.0), ("margin", margin)]);
            for g in [
                fine_in(&c, &s),
                generate_strand(&s, &StrandContext::in_card(&c, &s), Quality::Render),
            ] {
                let widest = widest_x(&g);
                // Mode Cut finds the place where a hair leaves to within a hair's breadth.
                let slack = if mode == 0.0 { 1e-5 } else { 1e-7 };
                assert!(widest <= inner + slack, "mode {mode}, margin {margin}");
                assert!(widest > inner * 0.9, "mode {mode}, margin {margin}");
            }
            // The same hairs as without a margin, squeezed.
            let (_, without) = wild(&[("mode", mode), ("rand", 0.0)]);
            let (a, b) = (fine_in(&c, &without), fine_in(&c, &s));
            assert_eq!(a.spline_count(), b.spline_count());
            for (p, q) in b.positions.iter().zip(&a.positions) {
                assert!((f64::from(p[0]) - f64::from(q[0]) * (1.0 - margin)).abs() < 1e-7);
                assert_eq!(p[1], q[1]);
            }
        }
        // Mode Cut ends a hair on the narrower border.
        let (_, s) = wild(&[("mode", 0.0), ("rand", 0.0), ("margin", margin)]);
        let cut = by_index(&fine_in(&c, &s));
        let whole = by_index(&fine_in(&c, &free));
        let mut ended = 0;
        for (hair, was) in cut.iter().zip(&whole) {
            if was.iter().any(|p| f64::from(p[0]).abs() > half + 1e-6) {
                let end = f64::from(hair[hair.len() - 1][0]).abs();
                assert!((end - inner).abs() < 2e-5, "{end} against {inner}");
                ended += 1;
            }
        }
        assert!(ended >= 10, "{ended}");
    }
    // The mask: only hairs rooted in the right half are squeezed.
    let masked = by_index(&gen(&with(
        &calm,
        &[("mode", 1.0), ("margin", 0.5), ("maskLeft", 0.5)],
    )));
    let whole = by_index(&gen(&calm));
    let all = by_index(&gen(&with(&calm, &[("mode", 1.0), ("margin", 0.5)])));
    let (mut left, mut right) = (0, 0);
    for i in 0..whole.len() {
        if whole[i][0][0] < 0.0 {
            assert_eq!(masked[i], whole[i]);
            left += 1;
        } else {
            assert_eq!(masked[i], all[i]);
            assert_ne!(masked[i], whole[i]);
            right += 1;
        }
    }
    assert!(left > 5 && right > 5);
    // Values outside the slider: above 1 the strand is a line, below 0 there is no margin.
    assert!(widest_x(&gen(&with(&calm, &[("mode", 1.0), ("margin", 7.0)]))) < 1e-9);
    for margin in [-3.0, f64::NAN] {
        assert_eq!(
            gen(&with(&calm, &[("mode", 1.0), ("margin", margin)])),
            gen(&with(&calm, &[("mode", 1.0)]))
        );
    }
}

/// Largest distance from the centre line of the strand, per hair.
fn widest_per_hair(g: &StrandGeometry) -> Vec<f64> {
    by_index(g)
        .iter()
        .map(|hair| {
            hair.iter()
                .map(|p| f64::from(p[0]).abs())
                .fold(0.0, f64::max)
        })
        .collect()
}

#[test]
fn the_depth_of_contain_bend_sets_how_close_a_hair_comes_to_the_border() {
    let (c, free) = wild(&[]);
    let half = free.spread * c.w / 2.0;
    let raw = fine_in(&c, &free);
    let wanted = widest_per_hair(&raw);
    let held = |depth: f64| {
        let (_, s) = wild(&[("mode", 1.0), ("soft", 0.5), ("depth", depth)]);
        fine_in(&c, &s)
    };
    // The default is the depth Bend had before the slider "Bend depth" existed.
    let (_, plain) = wild(&[("mode", 1.0), ("soft", 0.5)]);
    assert_eq!(held(0.15), fine_in(&c, &plain));

    let (touching, default, deep) = (held(0.0), held(0.15), held(1.0));
    let (mut leaving, mut deeper) = (0, 0);
    for (i, want) in wanted.iter().enumerate() {
        let at = |g: &StrandGeometry| widest_per_hair(g)[i];
        if *want <= half {
            // A hair that never leaves is the hair it was, whatever the depth.
            for g in [&touching, &default, &deep] {
                assert_eq!(by_index(g)[i], by_index(&raw)[i]);
            }
            continue;
        }
        leaving += 1;
        // At 0 the hair touches the border where it wanted out furthest …
        assert!(at(&touching) <= half + 1e-7);
        assert!(at(&touching) > half * 0.995, "hair {i}: {}", at(&touching));
        // … and the deeper, the further it stays off (unless its root is its widest place:
        // the root stays).
        assert!(at(&default) <= at(&touching) && at(&deep) <= at(&default));
        if at(&deep) < at(&default) && at(&default) < at(&touching) {
            deeper += 1;
        }
    }
    assert!(
        leaving >= 10 && deeper >= leaving * 2 / 3,
        "{deeper} of {leaving}"
    );
    for g in [&touching, &deep] {
        // Touching is not lying on the border, and there is no kink at any depth.
        // (A hair that touches is near the border for as long as its own turn is flat.)
        assert!(longest_run_on_border(g, half, half * 2e-4) < 0.01 * c.h);
        assert!(sharpest_joint(g) < sharpest_joint(&raw) + 1.5);
        assert_eq!(root_x(g), root_x(&raw));
    }
    // At 1 a hair that wanted out a little on one side is, at that place, as far inside as
    // it wanted out (less the little the band is squeezed by).
    let (raw_hairs, deep_hairs) = (by_index(&raw), by_index(&deep));
    let mut checked = 0;
    for (was, hair) in raw_hairs.iter().zip(&deep_hairs) {
        let x = |p: &[f32; 2]| f64::from(p[0]);
        let (mut k, mut most) = (0, 0.0);
        for (j, p) in was.iter().enumerate() {
            if x(p).abs() > most {
                (k, most) = (j, x(p).abs());
            }
        }
        let side = x(&was[k]).signum();
        let out = most - half;
        let one_sided = was.iter().all(|p| side * x(p) > -half);
        if one_sided && out > half * 0.02 && out < half * 0.2 {
            let inside = half - side * x(&hair[k]);
            let want = out * 2.0 * half / (2.0 * half + 2.0 * out);
            assert!((inside / want - 1.0).abs() < 0.1, "{inside} / {want}");
            checked += 1;
        }
    }
    assert!(checked >= 1, "{checked}");
    // Values outside the slider: below 0 the hair touches, far above 1 it is the largest
    // depth that counts, and nothing leaves the box.
    for depth in [-2.0, f64::NAN] {
        assert_eq!(held(depth), touching);
    }
    assert_eq!(held(1e9), held(4.0));
    assert!(all_finite(&held(1e9)) && widest_x(&held(1e9)) <= half + 1e-7);
    // The adaptive subdivision sees the hair of every depth.
    for depth in [0.0, 1.0] {
        let (_, s) = wild(&[("mode", 1.0), ("depth", depth)]);
        let g = generate_strand(&s, &StrandContext::in_card(&c, &s), Quality::Render);
        assert!(widest_x(&g) <= half + 1e-7, "depth {depth}");
    }
}

#[test]
fn the_margin_of_contain_can_leave_the_roots_where_they_are() {
    let with = |base: &Strand, params: &[(&str, f64)]| {
        let mut s = base.clone();
        s.mods.push(modifier("k", ModifierType::Contain, params));
        s
    };
    let plain = strand(Vec::new());
    let (half, _) = box_of(&plain);
    let fine = |s: &Strand| fine_in(&card(), s);
    for mode in [0.0, 1.0] {
        // On is what a Contain without the switch does.
        assert_eq!(
            fine(&with(
                &plain,
                &[("mode", mode), ("margin", 0.25), ("rootMargin", 1.0)]
            )),
            fine(&with(&plain, &[("mode", mode), ("margin", 0.25)]))
        );
        // Without a margin the switch changes nothing.
        assert_eq!(
            fine(&with(&plain, &[("mode", mode), ("rootMargin", 0.0)])),
            fine(&plain)
        );
        // Off: straight hairs start where they are and run into the narrow box. Softness
        // 0.5 is a run of 27 % of the strand length.
        let off = with(
            &plain,
            &[("mode", mode), ("margin", 0.25), ("rootMargin", 0.0)],
        );
        let (whole, run) = (by_index(&fine(&plain)), by_index(&fine(&off)));
        assert_eq!(whole.len(), run.len());
        for (was, hair) in whole.iter().zip(&run) {
            assert_eq!(was[0], hair[0]);
            let last = hair.len() - 1;
            for k in 0..=last {
                let (x, x0) = (f64::from(hair[k][0]), f64::from(was[k][0]));
                assert_eq!(hair[k][1], was[k][1]);
                // Between its own place and the squeezed one, moving in and never back.
                assert!(x.abs() <= x0.abs() + 1e-9 && x.abs() >= x0.abs() * 0.75 - 1e-7);
                if k > 0 {
                    assert!(x.abs() <= f64::from(hair[k - 1][0]).abs() + 1e-7);
                }
                let along = k as f64 / last as f64;
                if along >= 0.27 {
                    assert!((x - x0 * 0.75).abs() < 1e-7, "at {along}");
                } else if along > 0.02 && along < 0.2 && x0.abs() > half * 0.1 {
                    assert!(x.abs() > x0.abs() * 0.75 + 1e-7, "at {along}");
                }
            }
        }
        // It leaves the root in its own direction: no kink there or where the run ends.
        assert!(sharpest_joint(&fine(&off)) < 0.5);
        // The softness sets the run: 4 % of the length at 0, half the length at 1.
        for (soft, end) in [(0.0, 0.04), (1.0, 0.5)] {
            let s = with(
                &plain,
                &[
                    ("mode", mode),
                    ("soft", soft),
                    ("margin", 0.25),
                    ("rootMargin", 0.0),
                ],
            );
            for (was, hair) in whole.iter().zip(&by_index(&fine(&s))) {
                let last = hair.len() - 1;
                for k in 0..=last {
                    let (x, x0) = (f64::from(hair[k][0]), f64::from(was[k][0]));
                    let along = k as f64 / last as f64;
                    let there = (x - x0 * 0.75).abs() < 1e-7;
                    if along >= end {
                        assert!(there, "soft {soft} at {along}");
                    } else if along < end * 0.7 && x0.abs() > half * 0.1 && k > 0 {
                        assert!(!there, "soft {soft} at {along}");
                    }
                }
            }
        }
        // The adaptive subdivision sees the run: a straight hair has more than two points,
        // in every quality, and is as close to its curve as the quality asks for.
        for q in Quality::ALL {
            let g = adaptive_q(&off, q);
            assert!(inside_box(&g, &off, 1e-7));
            for sp in 0..g.spline_count() {
                let reference = &run[g.splines[sp].index as usize];
                let hair = g.spline_points(sp);
                if f64::from(hair[0][0]).abs() > half * 0.1 {
                    assert!(hair.len() > 4, "{q:?}: {}", hair.len());
                }
                let d = off_the_hair(reference, hair);
                assert!(d < q.tolerance().chord * 3.0, "{q:?}: {d} off the hair");
            }
        }
    }
    // Hairs that leave: held (or cut) at the full box first, then run into the margin.
    let (c, _) = wild(&[]);
    for mode in [0.0, 1.0] {
        let geometry = |margin: f64, root: f64| {
            let (_, s) = wild(&[
                ("mode", mode),
                ("rand", 0.0),
                ("margin", margin),
                ("rootMargin", root),
            ]);
            fine_in(&c, &s)
        };
        let (none, on, off) = (geometry(0.0, 1.0), geometry(0.3, 1.0), geometry(0.3, 0.0));
        assert_eq!(root_x(&off), root_x(&none));
        assert_eq!(none.positions.len(), off.positions.len());
        let (mut same_as_on, mut between) = (0, 0);
        for ((p, q), r) in off.positions.iter().zip(&none.positions).zip(&on.positions) {
            assert_eq!(p[1], q[1]);
            let (x, full, narrow) = (f64::from(p[0]), f64::from(q[0]), f64::from(r[0]));
            assert!(x.abs() <= full.abs() + 1e-7 && x.abs() >= narrow.abs() - 1e-7);
            if (x - narrow).abs() < 1e-7 {
                same_as_on += 1;
            } else {
                between += 1;
            }
        }
        // Most of a hair lies beyond the run; the part within it is not squeezed in full.
        assert!(
            same_as_on > between && between > 100,
            "{same_as_on} / {between}"
        );
    }
    // The mask scales the margin, with the switch off as with it on.
    let calm = strand(Vec::new());
    let masked = by_index(&fine(&with(
        &calm,
        &[
            ("mode", 1.0),
            ("margin", 0.5),
            ("rootMargin", 0.0),
            ("maskLeft", 0.5),
        ],
    )));
    let whole = by_index(&fine(&calm));
    let mut left = 0;
    for i in 0..whole.len() {
        if whole[i][0][0] < 0.0 {
            assert_eq!(masked[i], whole[i]);
            left += 1;
        }
    }
    assert!(left > 5);
    // A switch that is not a number counts as on.
    assert_eq!(
        fine(&with(&plain, &[("margin", 0.25), ("rootMargin", f64::NAN)])),
        fine(&with(&plain, &[("margin", 0.25)]))
    );
}

// ---------------------------------------------------------------- MOD-7 … MOD-12, COL-9

/// The splines in index order with their attributes.
fn attrs_by_index(g: &StrandGeometry) -> Vec<SplineAttrs> {
    let mut v = g.splines.clone();
    v.sort_by_key(|a| a.index);
    v
}

#[test]
fn slant_gives_every_hair_a_straight_course_of_its_own() {
    let plain = by_index(&gen(&strand(Vec::new())));
    let slanted = |amount: f64, bow: f64| {
        by_index(&gen(&strand(vec![modifier(
            "m",
            ModifierType::Slant,
            &[("amount", amount), ("bow", bow)],
        )])))
    };
    let straight = slanted(0.4, 0.0);
    let (mut left, mut right) = (0, 0);
    for (p, q) in plain.iter().zip(&straight) {
        // The root stays; the tip arrives at most `amount` card widths beside its place.
        assert_eq!(p[0], q[0]);
        let moved = f64::from(q[24][0] - p[24][0]);
        assert!(moved.abs() <= 0.4 * W + 1e-6, "{moved}");
        if moved < 0.0 {
            left += 1;
        } else {
            right += 1;
        }
        // A straight line: every point lies on the way from root to tip.
        for k in 0..=24 {
            let on = f64::from(q[0][0]) + f64::from(q[24][0] - q[0][0]) * k as f64 / 24.0;
            assert!((f64::from(q[k][0]) - on).abs() < 1e-6);
        }
    }
    assert!(left > 8 && right > 8, "{left} / {right}");

    // The bow leaves root and tip where they are and moves the middle, by up to
    // amount x bow card widths.
    let bowed = slanted(0.4, 0.5);
    let mut most: f64 = 0.0;
    for (p, q) in straight.iter().zip(&bowed) {
        assert_eq!(p[0], q[0]);
        assert!((p[24][0] - q[24][0]).abs() < 1e-6);
        most = most.max(f64::from(q[12][0] - p[12][0]).abs());
    }
    assert!(most > 0.1 * W && most <= 0.4 * 0.5 * W + 1e-6, "{most}");

    // Nothing at 0, and the mask holds.
    assert_eq!(slanted(0.0, 0.5), plain);
    let half = by_index(&gen(&strand(vec![modifier(
        "m",
        ModifierType::Slant,
        &[("amount", 0.4), ("maskLeft", 0.5)],
    )])));
    assert!(plain
        .iter()
        .zip(&half)
        .all(|(p, q)| p[0][0] >= 0.0 || p == q));
}

#[test]
fn a_wave_can_count_its_periods_along_the_strand_or_the_card() {
    // Hairs that start and end at different heights.
    let waved = |per: f64, off_v: f64, length: f64| Strand {
        root_end: 40.0,
        tip_start: 60.0,
        off_v,
        length,
        ..strand(vec![modifier(
            "w",
            ModifierType::Wave,
            &[
                ("amp", 0.1),
                ("freq", 2.0),
                ("phaseRand", 0.0),
                ("ampRand", 0.0),
                ("per", per),
            ],
        )])
    };
    // How far the hairs are from the one wave `place` would give all of them, at the points
    // beyond the fade of each hair.
    let off_step = |s: &Strand, place: &dyn Fn(f64) -> f64| {
        let h = s.length * H;
        let mut worst: f64 = 0.0;
        for p in by_index(&gen(s)) {
            for k in 6..=24 {
                let along = (f64::from(p[k][1]) + h / 2.0) / h;
                let wave = 0.1 * W * (TAU_MOCKUP * 2.0 * place(along)).sin();
                worst = worst.max((f64::from(p[k][0] - p[0][0]) - wave).abs());
            }
        }
        worst
    };
    // Per hair (as always) the hairs are out of step.
    assert!(off_step(&waved(0.0, 0.0, 1.0), &|u| u) > 0.05 * W);
    // Per strand all hairs lie on one wave over the length of the strand.
    assert!(off_step(&waved(1.0, 0.0, 1.0), &|u| u) < 1e-6);
    // Per card a strand of half the length that starts a quarter down lies on the wave of
    // the card.
    assert!(off_step(&waved(2.0, 0.25, 0.5), &|u| 0.25 + 0.5 * u) < 1e-6);
    assert!(off_step(&waved(1.0, 0.25, 0.5), &|u| 0.25 + 0.5 * u) > 0.05 * W);
}

#[test]
fn length_cut_limits_the_length_of_a_hair() {
    let scattered = |params: &[(&str, f64)]| Strand {
        root_end: 100.0,
        tip_start: 95.0,
        count: 200,
        ..strand(vec![modifier("c", ModifierType::Cut, params)])
    };
    let lengths = |s: &Strand| -> Vec<f64> {
        by_index(&gen(s))
            .iter()
            .map(|p| f64::from(p[24][1] - p[0][1]) / H)
            .collect()
    };
    // No limit at 1: as without the parameter.
    let free = lengths(&scattered(&[("amount", 0.0)]));
    assert!(free.iter().any(|l| *l > 0.5));
    // With a limit no hair is longer, and the roots still lie all over the strand.
    let s = scattered(&[("amount", 0.0), ("rand", 0.5), ("maxLen", 0.2)]);
    let short = lengths(&s);
    assert_eq!(short.len(), free.len());
    assert!(short.iter().all(|l| *l <= 0.2 + 1e-6), "{short:?}");
    assert!(short.iter().any(|l| *l < 0.12) && short.iter().any(|l| *l > 0.18));
    let (roots, _) = ends(&gen(&s));
    assert!(roots.iter().any(|v| *v < 0.2) && roots.iter().any(|v| *v > 0.7));
    // Randomness 0: every hair that was longer is exactly as long as the limit.
    let even = lengths(&scattered(&[
        ("amount", 0.0),
        ("rand", 0.0),
        ("maxLen", 0.2),
    ]));
    for (l, was) in even.iter().zip(&free) {
        assert!((l - was.min(0.2)).abs() < 1e-6, "{l} / {was}");
    }
}

#[test]
fn the_clumps_of_a_strand_can_differ_in_length_height_sway_and_colour() {
    let with = |params: &[(&str, f64)]| {
        let mut all = vec![("count", 4.0), ("rand", 0.0), ("centerRand", 0.0)];
        all.extend_from_slice(params);
        strand(vec![modifier("c", ModifierType::Clump, &all)])
    };
    let base = gen(&with(&[]));
    // Which clump a hair belongs to: the nearest of four even centres.
    let clump_of = |x: f64| ((x / (0.85 * W) + 0.5) * 4.0).floor().clamp(0.0, 3.0) as usize;
    let roots = root_x(&base);

    // Length random: the hairs of a clump end together, the clumps at different lengths.
    let g = gen(&with(&[("lengthRand", 0.6)]));
    let tips: Vec<f64> = by_index(&g)
        .iter()
        .map(|p| f64::from(p[24][1]) + H / 2.0)
        .collect();
    let mut ends_of = [f64::NAN; 4];
    for (x, tip) in roots.iter().zip(&tips) {
        let c = clump_of(*x);
        if ends_of[c].is_nan() {
            ends_of[c] = *tip;
        }
        assert!((ends_of[c] - tip).abs() < 1e-6, "one length per clump");
        assert!(*tip >= 0.4 * H - 1e-6 && *tip <= H + 1e-6);
    }
    assert!(ends_of.windows(2).any(|w| (w[0] - w[1]).abs() > 0.02 * H));

    // Curve random: with the straight strength curve the pull at half the length is 0.5;
    // each clump now has its own.
    let share_at_half = |g: &StrandGeometry| -> Vec<f64> {
        by_index(g)
            .iter()
            .map(|p| {
                let (root, mid, tip) =
                    (f64::from(p[0][0]), f64::from(p[12][0]), f64::from(p[24][0]));
                (mid - root) / (tip - root)
            })
            .collect()
    };
    let even = with(&[("strength", 1.0), ("bias", 1.0)]);
    assert!(share_at_half(&gen(&even))
        .iter()
        .all(|s| !s.is_finite() || (s - 0.5).abs() < 1e-4));
    let moved = gen(&with(&[
        ("strength", 1.0),
        ("bias", 1.0),
        ("curveRand", 0.6),
    ]));
    assert_eq!(root_x(&moved), roots);
    assert_ne!(moved.positions, gen(&even).positions);

    // Sway: a single clump that holds all hairs on its centre from the root on leaves the
    // straight line, all hairs together.
    let one = |wander: f64| {
        gen(&strand(vec![modifier(
            "c",
            ModifierType::Clump,
            &[
                ("count", 1.0),
                ("strength", 1.0),
                ("rand", 0.0),
                ("strengthRoot", 1.0),
                ("wander", wander),
            ],
        )]))
    };
    assert!(one(0.0).positions.iter().all(|p| p[0].abs() < 1e-7));
    let swaying = by_index(&one(0.3));
    let mut most: f64 = 0.0;
    for p in &swaying {
        assert!(p[0][0].abs() < 1e-7, "the root stays");
        for k in 0..=24 {
            assert!((p[k][0] - swaying[0][k][0]).abs() < 1e-6, "one way for all");
            assert!(f64::from(p[k][0]).abs() <= 0.3 * W * k as f64 / 24.0 + 1e-6);
            most = most.max(f64::from(p[k][0]).abs());
        }
    }
    assert!(most > 0.02 * W, "{most}");

    // Clump colour: the hairs of a clump share brightness and hue random.
    let own = attrs_by_index(&base);
    let shared = attrs_by_index(&gen(&with(&[("colorVar", 1.0)])));
    let half = attrs_by_index(&gen(&with(&[("colorVar", 0.5)])));
    let mut of_clump = [(f32::NAN, f32::NAN); 4];
    for (i, x) in roots.iter().enumerate() {
        let c = clump_of(*x);
        if of_clump[c].0.is_nan() {
            of_clump[c] = (shared[i].val, shared[i].hue);
        }
        assert_eq!((shared[i].val, shared[i].hue), of_clump[c]);
        assert!((half[i].val - (own[i].val + shared[i].val) / 2.0).abs() < 1e-6);
        // Depth and id stay the hair's own.
        assert_eq!((shared[i].z, shared[i].id), (own[i].z, own[i].id));
    }
    assert!(of_clump.windows(2).any(|w| w[0] != w[1]));
    assert!(own.windows(2).all(|w| w[0].val != w[1].val));
}

#[test]
fn a_tightened_bend_is_a_spiral_of_the_same_angle_and_length() {
    let bent = |tighten: f64| {
        let s = centre_line(vec![modifier(
            "b",
            ModifierType::Bend,
            &[("angle", 180.0), ("start", 0.0), ("tighten", tighten)],
        )]);
        gen(&s).spline_points(0).to_vec()
    };
    let turns = |p: &[[f32; 2]]| -> Vec<f64> {
        (1..24)
            .map(|k| {
                let (a, b) = (
                    [p[k][0] - p[k - 1][0], p[k][1] - p[k - 1][1]],
                    [p[k + 1][0] - p[k][0], p[k + 1][1] - p[k][1]],
                );
                f64::from(a[0] * b[1] - a[1] * b[0]).atan2(f64::from(a[0] * b[0] + a[1] * b[1]))
            })
            .collect()
    };
    let (arc, roll, unroll) = (bent(0.0), bent(1.0), bent(-1.0));
    for p in [&arc, &roll, &unroll] {
        // The length along the hair is kept (the chords are a little shorter than the arc).
        let length: f64 = (0..24)
            .map(|k| f64::from(p[k + 1][0] - p[k][0]).hypot(f64::from(p[k + 1][1] - p[k][1])))
            .sum();
        assert!(length <= H + 1e-6 && length > 0.99 * H, "{length}");
        // The hair turns one way, by half a turn in all.
        let t = turns(p);
        assert!(t.iter().all(|a| *a <= 1e-9), "{t:?}");
        let total: f64 = t.iter().sum();
        assert!(total.abs() > 170f64.to_radians() && total.abs() < 180f64.to_radians());
    }
    // The arc turns evenly, the spiral more and more (or less and less).
    let (even, more, less) = (turns(&arc), turns(&roll), turns(&unroll));
    assert!(even.windows(2).all(|w| (w[0] - w[1]).abs() < 1e-5));
    assert!(more.windows(2).all(|w| w[1].abs() > w[0].abs()));
    assert!(less.windows(2).all(|w| w[1].abs() < w[0].abs()));
    assert!(more[22].abs() > 1.8 * even[0].abs() && more[0].abs() < 0.2 * even[0].abs());
    // It starts along the strand and ends against it, like the arc.
    let end = [roll[24][0] - roll[23][0], roll[24][1] - roll[23][1]];
    assert!(end[1] < 0.0 && end[0].abs() < 0.2 * end[1].abs());
    // Adaptive: smooth where it is tight.
    let s = centre_line(vec![modifier(
        "b",
        ModifierType::Bend,
        &[("angle", 250.0), ("start", 0.6), ("tighten", 1.0)],
    )]);
    let g = adaptive(&s);
    let limit = Quality::Render.tolerance().max_angle as f32 + 0.5;
    assert!(joints(&g, 0).iter().all(|(a, _)| *a <= limit));
    assert!(all_finite(&g));
}

#[test]
fn contain_can_take_the_card_as_its_frame() {
    // A narrow strand whose wave is wider than its own box and wider than the card.
    let wild = |params: &[(&str, f64)]| Strand {
        spread: 0.2,
        pos: 0.4,
        ..strand(vec![
            modifier(
                "w",
                ModifierType::Wave,
                &[("amp", 0.9), ("freq", 1.5), ("phaseRand", 1.0)],
            ),
            modifier("k", ModifierType::Contain, params),
        ])
    };
    // Across the card, from its left edge: 0 … 1.
    let across = |s: &Strand| -> Vec<f64> {
        gen(s)
            .positions
            .iter()
            .map(|p| f64::from(p[0]) / W + s.pos)
            .collect()
    };
    for mode in [0.0, 1.0] {
        // Mode Cut looks at a hair in places: between two of them it may be out by a little.
        let slack = if mode == 0.0 { 0.01 } else { 1e-6 };
        let own = across(&wild(&[("mode", mode)]));
        assert!(own.iter().all(|u| (u - 0.4).abs() <= 0.1 + slack));
        let card = across(&wild(&[("mode", mode), ("frame", 1.0)]));
        assert!(card.iter().all(|u| *u >= -slack && *u <= 1.0 + slack));
        // It uses the room of the card, on both sides of its own box.
        assert!(card.iter().any(|u| *u < 0.2) && card.iter().any(|u| *u > 0.8));
        // The margin is a strip along both edges of the card.
        let inset = across(&wild(&[("mode", mode), ("frame", 1.0), ("margin", 0.2)]));
        assert!(inset.iter().all(|u| *u >= 0.1 - slack && *u <= 0.9 + slack));
        assert!(inset.iter().any(|u| *u < 0.25) && inset.iter().any(|u| *u > 0.75));
    }
    // A rotated strand keeps its own box.
    let turned = |frame: f64| Strand {
        rot: 20.0,
        ..wild(&[("mode", 1.0), ("frame", frame)])
    };
    assert_eq!(gen(&turned(1.0)), gen(&turned(0.0)));

    // On a custom spline that runs close to the edge of its card.
    let card = Card {
        id: "c".into(),
        w: 0.25,
        h: 0.6,
        ..Card::default()
    };
    let spline = CustomSpline {
        id: "sp".into(),
        pts: vec![
            SplinePoint::new(0.25, 0.04, 0.0, 0.0, 0.0, 0.16),
            SplinePoint::new(0.9, 0.48, -0.06, -0.16, 0.06, 0.16),
            SplinePoint::new(0.3, 0.96, 0.14, -0.18, 0.0, 0.0),
        ],
        ..CustomSpline::default()
    };
    let on_curve = |params: &[(&str, f64)]| {
        let s = Strand {
            spread: 0.3,
            ..strand(vec![
                modifier(
                    "w",
                    ModifierType::Wave,
                    &[("amp", 0.5), ("freq", 2.0), ("phaseRand", 1.0)],
                ),
                modifier("k", ModifierType::Contain, params),
            ])
        };
        let ctx = StrandContext::on_spline(&card, &spline, &s);
        generate_strand(&s, &ctx, Quality::Render)
    };
    let inside = |g: &StrandGeometry, margin: f64, slack: f64| {
        g.positions.iter().all(|p| {
            let (x, y) = (f64::from(p[0]), f64::from(p[1]));
            x >= margin - slack
                && x <= card.w - margin + slack
                && y >= -slack
                && y <= card.h + slack
        })
    };
    // Bent into its own box, the strand reaches over the edge of the card with its curve.
    assert!(!inside(&on_curve(&[("mode", 1.0)]), 0.0, 1e-5));
    for mode in [0.0, 1.0] {
        let slack = if mode == 0.0 { 0.01 * card.w } else { 1e-5 };
        let held = on_curve(&[("mode", mode), ("frame", 1.0)]);
        assert!(inside(&held, 0.0, slack) && all_finite(&held));
        assert!(held.spline_count() > 20);
        let inset = on_curve(&[("mode", mode), ("frame", 1.0), ("margin", 0.2)]);
        assert!(inside(&inset, 0.1 * card.w, slack));
    }
    // Mode Bend keeps every hair whole and smooth.
    let held = on_curve(&[("mode", 1.0), ("frame", 1.0)]);
    assert_eq!(held.spline_count(), 40);
    let limit = Quality::Render.tolerance().max_angle as f32 + 0.5;
    for s in 0..held.spline_count() {
        assert!(joints(&held, s).iter().all(|(a, _)| *a <= limit));
    }
}
