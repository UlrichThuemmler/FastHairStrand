//! Writes the splines of the strands of one card as JSON, for looking at what a modifier does
//! to single hairs (used to check how Contain turns hairs in at the border):
//!
//! ```text
//! cargo run -p fhs-core --release --example contain_probe -- <project.fhs.json> <card name> <out.json> [preview|work|render] [key=value ...]
//! ```
//!
//! `key=value` overrides a parameter of every Contain modifier of the card (`soft=0.5`,
//! `depth=0`, `margin=0.2`, `rootMargin=0`, `mode=0`); `contain=off` hides them. The output holds, per strand, the half
//! width and the length of its box and every spline as a list of `[x, y, thickness]` in strand
//! coordinates (x across, 0 = centre; y along, 0 = root end of the strand).

use std::fmt::Write as _;

use fhs_core::{generate_strand, ModifierKind, Project, Quality, StrandContext};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.len() < 3 {
        eprintln!(
            "usage: contain_probe <project.fhs.json> <card name> <out.json> [quality] [key=value ...]"
        );
        std::process::exit(2);
    }
    let mut project = Project::load(&args[0])?;
    let mut quality = Quality::Render;
    let mut overrides: Vec<(String, String)> = Vec::new();
    for a in &args[3..] {
        match a.as_str() {
            "preview" => quality = Quality::Preview,
            "work" => quality = Quality::Work,
            "render" => quality = Quality::Render,
            other => match other.split_once('=') {
                Some((k, v)) => overrides.push((k.to_string(), v.to_string())),
                None => return Err(format!("unknown argument {other}").into()),
            },
        }
    }
    let interpolation = project.doc.interpolation();
    let mut out = String::from("{\"strands\":[");
    let mut first = true;
    for material in &mut project.materials {
        for card in material.cards.iter_mut().filter(|c| c.name == args[1]) {
            for strand in &mut card.strands {
                for m in &mut strand.mods {
                    if !matches!(m.kind, ModifierKind::Contain(_)) {
                        continue;
                    }
                    for (k, v) in &overrides {
                        if k == "contain" {
                            m.visible = v != "off";
                        } else if !m.kind.set(k, v.parse()?) {
                            return Err(format!("Contain has no parameter {k}").into());
                        }
                    }
                }
            }
            let card = &*card;
            for strand in card.strands.iter().filter(|s| s.visible) {
                let ctx = StrandContext::new(card, None, strand).with_interpolation(interpolation);
                let g = generate_strand(strand, &ctx, quality);
                if !first {
                    out.push(',');
                }
                first = false;
                write!(
                    out,
                    "{{\"half\":{},\"length\":{},\"splines\":[",
                    (strand.spread * ctx.width).abs() / 2.0,
                    ctx.length
                )?;
                for s in 0..g.spline_count() {
                    if s > 0 {
                        out.push(',');
                    }
                    write!(out, "{{\"index\":{},\"pts\":[", g.splines[s].index)?;
                    let (p, th) = (g.spline_points(s), g.spline_thickness(s));
                    for k in 0..p.len() {
                        if k > 0 {
                            out.push(',');
                        }
                        // Strand box: the origin is the centre of the box.
                        write!(
                            out,
                            "[{},{},{}]",
                            p[k][0],
                            f64::from(p[k][1]) + ctx.length / 2.0,
                            th[k]
                        )?;
                    }
                    out.push_str("]}");
                }
                out.push_str("]}");
            }
        }
    }
    out.push_str("]}");
    std::fs::write(&args[2], out)?;
    Ok(())
}
