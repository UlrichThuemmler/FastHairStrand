//! Writes the program icon: the three waves of the logo on a dark tile.
//!
//! ```text
//! cargo run -p fhs-render --example make_icon
//! ```
//!
//! Output: `assets/icon.ico` (16, 24, 32, 48, 64, 128 and 256 pixels; the exe resource, see
//! `crates/app/build.rs`) and `assets/icon.png` (256 pixels; the window and task bar icon,
//! see `crates/app/src/main.rs`). Both files are committed; run this again only when the
//! drawing changes.
//!
//! The waves are the logo of the mockup (the SVG path `M x 1 c 3 4 -2 7 1 14` for
//! x = 3, 8, 13 in a 16 × 16 box), in the bright accent of the application. The top bar of
//! the program showed the same curves until 2026-12-15; the icon is now their only place. Every size is drawn on its own, eight times oversampled, so
//! the small ones stay crisp instead of being a blurred copy of the large one.

use std::path::Path;

/// `theme::ACCENT_BRIGHT` of the application.
const WAVE: [f32; 3] = [0x27 as f32, 0xae as f32, 0xe6 as f32];
/// `theme::PANEL_DARK`, the colour of the bars.
const TILE: [f32; 3] = [0x19 as f32, 0x19 as f32, 0x1b as f32];
/// A hairline around the tile so that it does not sink into a dark task bar.
const RIM: [f32; 3] = [0x3a as f32, 0x3a as f32, 0x3f as f32];

const SIZES: [u32; 7] = [16, 24, 32, 48, 64, 128, 256];
/// Samples per pixel and axis.
const OVERSAMPLING: u32 = 8;

/// The three strands as polylines, in the 16 × 16 box of the logo.
fn strands() -> Vec<Vec<[f32; 2]>> {
    [3.0f32, 8.0, 13.0]
        .into_iter()
        .map(|x| {
            let p = [[x, 1.0], [x + 3.0, 5.0], [x - 2.0, 8.0], [x + 1.0, 15.0]];
            (0..=48)
                .map(|i| {
                    let t = i as f32 / 48.0;
                    let u = 1.0 - t;
                    let w = [u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t];
                    [
                        w[0] * p[0][0] + w[1] * p[1][0] + w[2] * p[2][0] + w[3] * p[3][0],
                        w[0] * p[0][1] + w[1] * p[1][1] + w[2] * p[2][1] + w[3] * p[3][1],
                    ]
                })
                .collect()
        })
        .collect()
}

fn distance_to_segment(p: [f32; 2], a: [f32; 2], b: [f32; 2]) -> f32 {
    let (abx, aby) = (b[0] - a[0], b[1] - a[1]);
    let (apx, apy) = (p[0] - a[0], p[1] - a[1]);
    let length = abx * abx + aby * aby;
    let t = if length > 0.0 {
        ((apx * abx + apy * aby) / length).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let (dx, dy) = (apx - t * abx, apy - t * aby);
    (dx * dx + dy * dy).sqrt()
}

/// Signed distance to a rounded square centred in the icon (negative inside).
fn rounded_square(p: [f32; 2], centre: f32, half: f32, radius: f32) -> f32 {
    let qx = (p[0] - centre).abs() - (half - radius);
    let qy = (p[1] - centre).abs() - (half - radius);
    let outside = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt();
    outside + qx.max(qy).min(0.0) - radius
}

/// One size of the icon as RGBA, not premultiplied.
fn draw(size: u32) -> Vec<u8> {
    let s = size as f32;
    let strands = strands();
    // Small icons use the whole tile and a relatively thicker line; large ones leave air.
    let small = size <= 32;
    let tile_half = s * if small { 0.5 } else { 0.47 };
    let tile_radius = s * 0.2;
    let rim = if small { 0.0 } else { (s / 128.0).max(1.0) };
    // The strands are 14 units tall and about 11.5 wide around (8.6, 8).
    let unit = s * if small { 0.76 } else { 0.64 } / 14.0;
    let stroke = (1.6 * unit).max(if size <= 16 { 1.7 } else { 2.0 });
    let to_logo = |p: [f32; 2]| [(p[0] - s / 2.0) / unit + 8.6, (p[1] - s / 2.0) / unit + 8.0];

    let n = OVERSAMPLING;
    let mut out = Vec::with_capacity((size * size * 4) as usize);
    for y in 0..size {
        for x in 0..size {
            let (mut rgb, mut alpha) = ([0.0f32; 3], 0.0f32);
            for sy in 0..n {
                for sx in 0..n {
                    let p = [
                        x as f32 + (sx as f32 + 0.5) / n as f32,
                        y as f32 + (sy as f32 + 0.5) / n as f32,
                    ];
                    let tile = rounded_square(p, s / 2.0, tile_half, tile_radius);
                    if tile > 0.0 {
                        continue;
                    }
                    let q = to_logo(p);
                    let on_wave = strands.iter().any(|line| {
                        line.windows(2)
                            .any(|ab| distance_to_segment(q, ab[0], ab[1]) * unit <= stroke / 2.0)
                    });
                    let colour = if on_wave {
                        WAVE
                    } else if tile > -rim {
                        RIM
                    } else {
                        TILE
                    };
                    for c in 0..3 {
                        rgb[c] += colour[c];
                    }
                    alpha += 1.0;
                }
            }
            let samples = (n * n) as f32;
            for value in rgb {
                // Not premultiplied: the mean colour of the covered samples.
                out.push(if alpha > 0.0 {
                    (value / alpha).round() as u8
                } else {
                    0
                });
            }
            out.push((alpha / samples * 255.0).round() as u8);
        }
    }
    out
}

fn png(size: u32, rgba: &[u8]) -> Vec<u8> {
    use image::ImageEncoder;
    let mut bytes = Vec::new();
    image::codecs::png::PngEncoder::new(&mut bytes)
        .write_image(rgba, size, size, image::ExtendedColorType::Rgba8)
        .expect("encoding a PNG in memory");
    bytes
}

/// A 32 bit device independent bitmap as an `.ico` holds it: header with twice the height,
/// rows bottom up in BGRA, then the 1 bit mask (all zero: the alpha channel decides).
fn dib(size: u32, rgba: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(&40u32.to_le_bytes());
    out.extend_from_slice(&(size as i32).to_le_bytes());
    out.extend_from_slice(&((size * 2) as i32).to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&32u16.to_le_bytes());
    out.extend_from_slice(&[0u8; 24]);
    for y in (0..size).rev() {
        for x in 0..size {
            let i = ((y * size + x) * 4) as usize;
            out.extend_from_slice(&[rgba[i + 2], rgba[i + 1], rgba[i], rgba[i + 3]]);
        }
    }
    let mask_row = size.div_ceil(32) * 4;
    out.resize(out.len() + (mask_row * size) as usize, 0);
    out
}

/// The `.ico` container: the 256 pixel image as PNG (as Windows expects it), the smaller
/// ones as bitmaps, which every reader of icon files understands.
fn ico(images: &[(u32, Vec<u8>)]) -> Vec<u8> {
    let payloads: Vec<(u32, Vec<u8>)> = images
        .iter()
        .map(|(size, rgba)| {
            let data = if *size >= 256 {
                png(*size, rgba)
            } else {
                dib(*size, rgba)
            };
            (*size, data)
        })
        .collect();
    let mut out = Vec::new();
    out.extend_from_slice(&[0, 0, 1, 0]);
    out.extend_from_slice(&(payloads.len() as u16).to_le_bytes());
    let mut offset = 6 + 16 * payloads.len() as u32;
    for (size, data) in &payloads {
        // 0 stands for 256 in the one byte the directory has for width and height.
        let side = if *size >= 256 { 0 } else { *size as u8 };
        out.extend_from_slice(&[side, side, 0, 0]);
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&32u16.to_le_bytes());
        out.extend_from_slice(&(data.len() as u32).to_le_bytes());
        out.extend_from_slice(&offset.to_le_bytes());
        offset += data.len() as u32;
    }
    for (_, data) in &payloads {
        out.extend_from_slice(data);
    }
    out
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let assets = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets");
    let images: Vec<(u32, Vec<u8>)> = SIZES.iter().map(|size| (*size, draw(*size))).collect();
    std::fs::write(assets.join("icon.ico"), ico(&images))?;
    let (size, largest) = images.last().expect("at least one size");
    std::fs::write(assets.join("icon.png"), png(*size, largest))?;
    println!(
        "wrote {} ({} sizes) and icon.png ({size} px)",
        assets.join("icon.ico").display(),
        images.len()
    );
    Ok(())
}
