//! Compares the strand generation with values produced by the JavaScript of the mockup
//! (`tests/data/make_reference.js` → `tests/data/mockup_reference.json`).
//!
//! The mockup stores its intermediate values as 32 bit floats and so does the output here, so
//! the comparison uses a small tolerance instead of exact equality.

use fhs_core::generate::{generate_strand, Quality, StrandContext};
use fhs_core::{Interpolation, Project};
use serde_json::Value;

const SAMPLE: &str = include_str!("../../../samples/LongHair_A.fhs.json");
const REFERENCE: &str = include_str!("data/mockup_reference.json");

fn floats(v: &Value) -> Vec<f64> {
    v.as_array()
        .unwrap()
        .iter()
        .map(|x| x.as_f64().unwrap())
        .collect()
}

#[test]
fn sample_strands_match_the_mockup() {
    let project = Project::from_json_str(SAMPLE).unwrap();
    let reference: Value = serde_json::from_str(REFERENCE).unwrap();
    assert_eq!(reference["quality"], "work");
    let strands = reference["strands"].as_array().unwrap();
    assert_eq!(strands.len(), 9);

    for want in strands {
        let id = want["id"].as_str().unwrap();
        let name = want["name"].as_str().unwrap();
        let loc = project.materials[0].find_strand(id).unwrap();
        let card = &project.materials[0].cards[loc.card];
        let spline = loc.spline.map(|i| &card.splines[i]);
        assert_eq!(spline.is_some(), want["onSpline"].as_bool().unwrap());
        let strand = project.materials[0].strand_at(loc);
        // The mockup always uses 12 evenly spaced segments at this quality: the fixed
        // interpolation with 24 steps evaluates the hair at the places of the mockup. (The
        // adaptive interpolation puts its points elsewhere on the same curve, see
        // `adaptive_points_lie_on_the_curve_of_the_grid` in `generate_tests.rs`.)
        let segments = want["segments"].as_u64().unwrap() as usize;
        let ctx =
            StrandContext::new(card, spline, strand).with_interpolation(Interpolation::fixed(24));
        let g = generate_strand(strand, &ctx, Quality::Work);
        assert_eq!(g.uniform_segments(), Some(segments), "{name}");
        assert_eq!(
            g.spline_count() as u64,
            want["count"].as_u64().unwrap(),
            "{name}: spline count"
        );

        // A strand on a custom spline lies on the Bezier curve itself, the mockup puts it on
        // a polyline of 24 samples per piece of the curve and takes the direction of the
        // polyline segment for the offset to the side (a deliberate difference). The two
        // differ by the sagitta of a polyline segment and by the offset times half the turn
        // between two samples: up to 1e-3 document units in this sample (2 px in its
        // 4096 x 2048 texture) for the outermost hairs at the root, far less on average. Everything
        // else matches the mockup to its 32 bit precision.
        let (mean_tol, point_tol) = if spline.is_some() {
            (1e-4, 1.2e-3)
        } else {
            (2e-6, 2e-5)
        };

        // Sums over all points catch a difference in any spline.
        let n = g.positions.len() as f64;
        let sum = |f: &dyn Fn(usize) -> f64| (0..g.positions.len()).map(f).sum::<f64>();
        let sx = sum(&|i| f64::from(g.positions[i][0]));
        let sy = sum(&|i| f64::from(g.positions[i][1]));
        let st = sum(&|i| f64::from(g.thickness[i]));
        let sz: f64 = g.splines.iter().map(|a| f64::from(a.z)).sum();
        assert!(
            (sx - want["sumX"].as_f64().unwrap()).abs() < n * mean_tol,
            "{name}: sum x {sx}"
        );
        assert!(
            (sy - want["sumY"].as_f64().unwrap()).abs() < n * mean_tol,
            "{name}: sum y {sy}"
        );
        assert!(
            (st - want["sumTh"].as_f64().unwrap()).abs() < n * 1e-8,
            "{name}: sum thickness {st}"
        );
        assert!(
            (sz - want["sumZ"].as_f64().unwrap()).abs() < 1e-4,
            "{name}: sum z {sz}"
        );

        for sample in want["samples"].as_array().unwrap() {
            let at = sample["at"].as_u64().unwrap() as usize;
            let a = g.splines[at];
            for (got, key) in [(a.z, "z"), (a.id, "id"), (a.val, "val"), (a.hue, "hue")] {
                assert!(
                    (f64::from(got) - sample[key].as_f64().unwrap()).abs() < 1e-6,
                    "{name}[{at}].{key}"
                );
            }
            let (x, y, th) = (
                floats(&sample["x"]),
                floats(&sample["y"]),
                floats(&sample["th"]),
            );
            let pts = g.spline_points(at);
            let widths = g.spline_thickness(at);
            assert_eq!(pts.len(), x.len());
            for k in 0..pts.len() {
                assert!(
                    (f64::from(pts[k][0]) - x[k]).abs() < point_tol,
                    "{name}[{at}] x[{k}]: {} vs {}",
                    pts[k][0],
                    x[k]
                );
                assert!(
                    (f64::from(pts[k][1]) - y[k]).abs() < point_tol,
                    "{name}[{at}] y[{k}]: {} vs {}",
                    pts[k][1],
                    y[k]
                );
                assert!(
                    (f64::from(widths[k]) - th[k]).abs() < 1e-7,
                    "{name}[{at}] th[{k}]: {} vs {}",
                    widths[k],
                    th[k]
                );
            }
        }
    }
}
