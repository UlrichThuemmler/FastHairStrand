//! Loads a project and prints what the strand renderer would draw, with timings.
//!
//! ```text
//! cargo run -p fhs-core --release --example draw_list -- samples/LongHair_A.fhs.json [splines per strand]
//! ```
//!
//! The optional second argument overrides the spline count of every strand, to see how the
//! generation scales (the slider goes up to 4500).

use std::time::Instant;

use fhs_core::scene::DrawStats;
use fhs_core::{GeometryCache, Project, Quality};

fn main() {
    let mut args = std::env::args().skip(1);
    let path = args
        .next()
        .unwrap_or_else(|| "samples/LongHair_A.fhs.json".to_owned());
    let count: Option<u32> = args.next().and_then(|s| s.parse().ok());

    let mut project = match Project::load(&path) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(1);
        }
    };
    if let Some(count) = count {
        for card in &mut project.materials[0].cards {
            for strand in card.all_strands_mut() {
                strand.count = count;
            }
        }
    }

    println!(
        "{path}: {} cards, {} strands",
        project.materials[0].cards.len(),
        project.strand_count()
    );
    let mut cache = GeometryCache::new();
    for quality in Quality::ALL {
        let start = Instant::now();
        let list = cache.draw_list(&project, 0, quality);
        let first = start.elapsed();
        let start = Instant::now();
        cache.draw_list(&project, 0, quality);
        let cached = start.elapsed();
        let s = DrawStats::of(&list);
        println!(
            "{quality:?}: {} splines, {} vertices, {} triangles · generated in {:.2} ms, from cache in {:.3} ms",
            s.splines,
            s.vertices,
            s.triangles,
            first.as_secs_f64() * 1000.0,
            cached.as_secs_f64() * 1000.0
        );
    }
}
