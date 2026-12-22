//! Prints how the strands of a project are segmented and how long generating them takes:
//!
//! ```text
//! cargo run -p fhs-core --release --example strand_stats -- <project.fhs.json> [quality]
//! ```
//!
//! Per visible strand: splines, segments per spline (mean and largest), the largest and the 99th percentile of
//! the angle between consecutive segments (the kink a viewer sees) and the mean segment
//! length. Then the time for generating and tessellating everything without a cache. Used for
//! the measurements behind the limits of the adaptive interpolation.

use std::time::Instant;

use fhs_core::{generate_strand, GeometryCache, Project, Quality, StrandContext, StrandGeometry};

/// Angles between consecutive segments of all splines, in degrees, and the mean segment
/// length in document units.
fn joints(g: &StrandGeometry) -> (Vec<f64>, f64) {
    let mut angles = Vec::new();
    let (mut length, mut count) = (0.0, 0usize);
    for s in 0..g.spline_count() {
        let p = g.spline_points(s);
        let mut before: Option<(f64, f64)> = None;
        for k in 0..g.spline_segments(s) {
            let d = (
                f64::from(p[k + 1][0]) - f64::from(p[k][0]),
                f64::from(p[k + 1][1]) - f64::from(p[k][1]),
            );
            let l = d.0.hypot(d.1);
            if l <= 0.0 {
                continue;
            }
            length += l;
            count += 1;
            if let Some(b) = before {
                let cross = b.0 * d.1 - b.1 * d.0;
                let dot = b.0 * d.0 + b.1 * d.1;
                angles.push(cross.atan2(dot).abs().to_degrees());
            }
            before = Some(d);
        }
    }
    (angles, length / count.max(1) as f64)
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let Some(path) = args.next() else {
        eprintln!("usage: strand_stats <project.fhs.json> [preview|work|render]");
        std::process::exit(2);
    };
    let quality = match args.next().as_deref() {
        Some("preview") => Quality::Preview,
        Some("work") => Quality::Work,
        _ => Quality::Render,
    };
    let project = Project::load(&path)?;
    println!("{path}, quality {quality:?}");
    println!(
        "{:<8} {:<22} {:>7} {:>7} {:>5} {:>9} {:>9} {:>11}",
        "id", "name", "splines", "segs", "most", "max deg", "p99 deg", "seg length"
    );
    let (mut splines, mut segments) = (0usize, 0usize);
    for material in 0..project.materials.len() {
        let draws = GeometryCache::new().draw_list(&project, material, quality);
        for d in &draws {
            let (mut angles, length) = joints(&d.geometry);
            angles.sort_by(f64::total_cmp);
            let max = angles.last().copied().unwrap_or(0.0);
            let p99 = angles
                .get(angles.len().saturating_sub(1) * 99 / 100)
                .copied()
                .unwrap_or(0.0);
            let name = project.materials[material]
                .find_strand(&d.strand_id)
                .map(|loc| project.materials[material].strand_at(loc).name.clone())
                .unwrap_or_default();
            println!(
                "{:<8} {:<22} {:>7} {:>7.1} {:>5} {:>9.2} {:>9.2} {:>11.5}",
                d.strand_id,
                name,
                d.geometry.spline_count(),
                d.geometry.segment_count() as f64 / d.geometry.spline_count().max(1) as f64,
                (0..d.geometry.spline_count())
                    .map(|s| d.geometry.spline_segments(s))
                    .max()
                    .unwrap_or(0),
                max,
                p99,
                length
            );
            splines += d.geometry.spline_count();
            segments += d.geometry.segment_count();
        }
    }
    println!("total: {splines} splines, {segments} segments");

    // Best of several runs, every run with an empty cache.
    let mut best = f64::INFINITY;
    for _ in 0..15 {
        let start = Instant::now();
        for material in 0..project.materials.len() {
            let list = GeometryCache::new().draw_list(&project, material, quality);
            std::hint::black_box(&list);
        }
        best = best.min(start.elapsed().as_secs_f64());
    }
    println!(
        "generate + tessellate, no cache: {:.2} ms (best of 15)",
        best * 1000.0
    );

    // The two halves on their own, strand after strand on this thread: what a single strand
    // costs while a slider is dragged.
    let interpolation = project.doc.interpolation();
    let (mut generate, mut tessellate) = (f64::INFINITY, f64::INFINITY);
    for _ in 0..15 {
        let (mut g, mut t) = (0.0, 0.0);
        for material in &project.materials {
            for card in material.cards.iter().filter(|c| c.visible) {
                let direct = card.strands.iter().map(|s| (None, s));
                let on_splines = card
                    .splines
                    .iter()
                    .filter(|sp| sp.visible)
                    .flat_map(|sp| sp.strands.iter().map(move |s| (Some(sp), s)));
                for (spline, strand) in direct.chain(on_splines).filter(|(_, s)| s.visible) {
                    let ctx =
                        StrandContext::new(card, spline, strand).with_interpolation(interpolation);
                    let start = Instant::now();
                    let geometry = generate_strand(strand, &ctx, quality);
                    g += start.elapsed().as_secs_f64();
                    let start = Instant::now();
                    std::hint::black_box(fhs_core::tessellate(&geometry));
                    t += start.elapsed().as_secs_f64();
                }
            }
        }
        generate = generate.min(g);
        tessellate = tessellate.min(t);
    }
    println!(
        "strand after strand: generate {:.2} ms, tessellate {:.2} ms (best of 15)",
        generate * 1000.0,
        tessellate * 1000.0
    );
    Ok(())
}
