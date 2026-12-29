//! Runs egui without a window, for tests of widgets and panels: frames are fed with
//! synthetic pointer and key events. This covers what a test without a window could not
//! check otherwise (dragging, double clicks, typing).

use egui::{Event, Modifiers, PointerButton, Pos2, RawInput};

pub struct Harness {
    pub ctx: egui::Context,
    time: f64,
    size: egui::Vec2,
}

impl Harness {
    pub fn new(width: f32, height: f32) -> Self {
        Self {
            ctx: egui::Context::default(),
            time: 0.0,
            size: egui::vec2(width, height),
        }
    }

    /// One frame with the given events; `dt` seconds after the previous one.
    pub fn frame_after(&mut self, dt: f64, events: Vec<Event>, ui: impl FnMut(&mut egui::Ui)) {
        self.time += dt;
        let input = RawInput {
            screen_rect: Some(egui::Rect::from_min_size(Pos2::ZERO, self.size)),
            time: Some(self.time),
            events,
            focused: true,
            ..RawInput::default()
        };
        self.ctx.run_ui(input, ui).drop_without_applying_deltas();
    }

    pub fn frame(&mut self, events: Vec<Event>, ui: impl FnMut(&mut egui::Ui)) {
        self.frame_after(1.0 / 60.0, events, ui);
    }
}

pub fn moved(pos: Pos2) -> Event {
    Event::PointerMoved(pos)
}

pub fn button(pos: Pos2, pressed: bool) -> Event {
    Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    }
}

pub fn key(key: egui::Key) -> Event {
    Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::NONE,
    }
}

/// Draws a piece of the interface into a picture, without a window and without a graphics
/// device: `frames` frames of `ui` on a fresh context with the theme of the application,
/// the last one rasterised here on the CPU. For a look at a panel where no window can be
/// opened; text and colours are those of the program, the antialiasing is cruder.
pub fn picture(
    width: f32,
    height: f32,
    frames: usize,
    mut ui: impl FnMut(&mut egui::Ui),
) -> image::RgbaImage {
    const SCALE: f32 = 2.0;
    let ctx = egui::Context::default();
    crate::theme::apply(&ctx);
    let mut atlas: std::collections::HashMap<egui::TextureId, egui::ColorImage> =
        std::collections::HashMap::new();
    let mut shapes = Vec::new();
    for frame in 0..frames.max(1) {
        let input = RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                Pos2::ZERO,
                egui::vec2(width, height),
            )),
            time: Some(frame as f64 / 60.0),
            focused: true,
            viewports: std::iter::once((
                egui::ViewportId::ROOT,
                egui::ViewportInfo {
                    native_pixels_per_point: Some(SCALE),
                    ..Default::default()
                },
            ))
            .collect(),
            ..RawInput::default()
        };
        let mut output = ctx.run_ui(input, |root| {
            egui::Frame::NONE
                .fill(crate::theme::PANEL)
                .inner_margin(egui::Margin::same(8))
                .show(root, &mut ui);
        });
        // The font atlas arrives whole at first and in patches afterwards.
        for (id, deltas) in &output.textures_delta.set {
            for delta in deltas {
                let egui::ImageData::Color(image) = &delta.image;
                match delta.pos {
                    None => {
                        atlas.insert(*id, egui::ColorImage::clone(image.as_ref()));
                    }
                    Some([x, y]) => {
                        if let Some(whole) = atlas.get_mut(id) {
                            for row in 0..image.size[1] {
                                for column in 0..image.size[0] {
                                    let to = (y + row) * whole.size[0] + x + column;
                                    whole.pixels[to] = image.pixels[row * image.size[0] + column];
                                }
                            }
                        }
                    }
                }
            }
        }
        shapes = std::mem::take(&mut output.shapes);
        // The deltas are applied to the atlas above.
        output.drop_without_applying_deltas();
    }
    let (w, h) = ((width * SCALE) as u32, (height * SCALE) as u32);
    let mut out = image::RgbaImage::from_pixel(w, h, image::Rgba([0, 0, 0, 255]));
    for clipped in ctx.tessellate(shapes, SCALE) {
        let egui::epaint::Primitive::Mesh(mesh) = &clipped.primitive else {
            continue;
        };
        let Some(texture) = atlas.get(&mesh.texture_id) else {
            continue;
        };
        let clip = clipped.clip_rect;
        let texel = |u: f32, v: f32| {
            let x = ((u * texture.size[0] as f32) as usize).min(texture.size[0] - 1);
            let y = ((v * texture.size[1] as f32) as usize).min(texture.size[1] - 1);
            texture.pixels[y * texture.size[0] + x]
                .to_array()
                .map(f32::from)
        };
        for triangle in mesh.indices.chunks_exact(3) {
            let [a, b, c] = [0, 1, 2].map(|i| mesh.vertices[triangle[i] as usize]);
            let p = [a, b, c].map(|v| [v.pos.x * SCALE, v.pos.y * SCALE]);
            let area = (p[1][0] - p[0][0]) * (p[2][1] - p[0][1])
                - (p[2][0] - p[0][0]) * (p[1][1] - p[0][1]);
            if area.abs() < 1e-6 {
                continue;
            }
            let bound = |k: usize, low: f32, high: f32| {
                let min = p[0][k].min(p[1][k]).min(p[2][k]).max(low).floor();
                let max = p[0][k].max(p[1][k]).max(p[2][k]).min(high).ceil();
                (min.max(0.0) as u32, max.max(0.0) as u32)
            };
            let (x0, x1) = bound(0, clip.left() * SCALE, clip.right() * SCALE);
            let (y0, y1) = bound(1, clip.top() * SCALE, clip.bottom() * SCALE);
            for y in y0..y1.min(h) {
                for x in x0..x1.min(w) {
                    let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
                    let edge = |i: usize, j: usize| {
                        (p[j][0] - p[i][0]) * (py - p[i][1]) - (p[j][1] - p[i][1]) * (px - p[i][0])
                    };
                    let weights = [edge(1, 2) / area, edge(2, 0) / area, edge(0, 1) / area];
                    if weights.iter().any(|k| *k < 0.0) {
                        continue;
                    }
                    let mix = |f: &dyn Fn(&egui::epaint::Vertex) -> f32| {
                        f(&a) * weights[0] + f(&b) * weights[1] + f(&c) * weights[2]
                    };
                    let tex = texel(mix(&|v| v.uv.x), mix(&|v| v.uv.y));
                    // Vertex colour times texel, both premultiplied, over what is there.
                    let source: [f32; 4] = std::array::from_fn(|i| {
                        mix(&|v| f32::from(v.color.to_array()[i])) * tex[i] / 255.0
                    });
                    let pixel = out.get_pixel_mut(x, y);
                    for i in 0..3 {
                        let below = f32::from(pixel.0[i]) * (1.0 - source[3] / 255.0);
                        pixel.0[i] = (source[i] + below).clamp(0.0, 255.0) as u8;
                    }
                }
            }
        }
    }
    out
}

/// Where the pictures of [`picture`] go: `target/test-pictures/<name>.png` of the workspace.
pub fn save_picture(name: &str, picture: &image::RgbaImage) -> std::path::PathBuf {
    let folder =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/test-pictures");
    std::fs::create_dir_all(&folder).expect("the folder for test pictures");
    let path = folder.join(format!("{name}.png"));
    picture.save(&path).expect("the picture can be written");
    path
}
