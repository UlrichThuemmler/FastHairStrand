//! Prints the colours of the pigment model (`COL-7`) as a table: melanin across, redness
//! down, one `#rrggbb` per cell. For a look at the scale of the two sliders, or to draw a
//! colour chart from.
//!
//! ```text
//! cargo run -p fhs-core --example pigment_table            # 11 x 11 values, steps of 0.1
//! cargo run -p fhs-core --example pigment_table -- 21      # steps of 0.05
//! cargo run -p fhs-core --example pigment_table -- 11 csv  # melanin,redness,#rrggbb per line
//! ```

use fhs_core::color::{hex_color, pigment};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let steps: usize = args
        .first()
        .and_then(|a| a.parse().ok())
        .filter(|n| *n >= 2)
        .unwrap_or(11);
    let csv = args.get(1).is_some_and(|a| a == "csv");
    let at = |i: usize| i as f32 / (steps - 1) as f32;
    let cell = |melanin: f32, redness: f32| {
        hex_color(pigment::color(melanin, redness).map(|c| (c * 255.0 + 0.5) as u8))
    };
    if csv {
        for r in 0..steps {
            for m in 0..steps {
                println!("{:.3},{:.3},{}", at(m), at(r), cell(at(m), at(r)));
            }
        }
        return;
    }
    print!("redness \\ melanin");
    for m in 0..steps {
        print!("  {:>7.2}", at(m));
    }
    println!();
    for r in 0..steps {
        print!("{:>17.2}", at(r));
        for m in 0..steps {
            print!("  {}", cell(at(m), at(r)));
        }
        println!();
    }
}
