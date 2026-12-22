//! The strand texture of the UV work area: the GPU strand renderer of `fhs-render` behind
//! [`StrandLayer`] (`UV-11`, `UV-12`, `COL-2`).
//!
//! The renderer draws into a texture of the size of the work area, with the same view
//! transform as the mesh UV overlay; egui shows it like that overlay (`EguiTexture`). It
//! renders only when project, view, size, channel, quality or settings changed — an idle
//! window costs nothing. Device and queue are the window's.
//!
//! Shaded and Albedo have no background of their own: the cards are filled underneath the
//! texture with the ground the user chose (`DOC-4`; dark as in the mockup by default). If the renderer has no picture, the CPU
//! preview draws instead.

use egui::{Color32, Stroke};
use fhs_core::scene::DrawStats;
use fhs_core::GeometryCache;
use fhs_render::render::uv_space::UvOverlay;
use fhs_render::strands::{self, StrandRenderer, StrandScene, StrandSettings, StrandView};
use glam::Vec2;

use super::preview::{LayerFrame, LayerStats, LinePreview, StrandLayer};
use crate::egui_bridge::EguiTexture;

#[derive(Clone, Copy, PartialEq)]
struct Key {
    revision: u64,
    /// The material ID the work area shows: switching to another one is a new picture.
    material: usize,
    quality: fhs_core::Quality,
    channel: fhs_core::DisplayChannel,
    offset: [u32; 2],
    scale: u32,
    pixels: [u32; 2],
    settings: StrandSettings,
}

pub struct GpuStrandLayer {
    renderer: StrandRenderer,
    texture: EguiTexture,
    key: Option<Key>,
    stats: LayerStats,
    /// Draws when the renderer has nothing to show.
    fallback: LinePreview,
}

impl GpuStrandLayer {
    pub fn new(
        render_state: &egui_wgpu::RenderState,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
    ) -> Self {
        Self {
            renderer: StrandRenderer::new(device, queue),
            texture: EguiTexture::new(render_state),
            key: None,
            stats: LayerStats::default(),
            fallback: LinePreview::default(),
        }
    }
}

/// Size of the work area in pixels.
pub fn pixel_size(rect: egui::Rect, pixels_per_point: f32) -> [u32; 2] {
    [
        (rect.width() * pixels_per_point).round().max(0.0) as u32,
        (rect.height() * pixels_per_point).round().max(0.0) as u32,
    ]
}

impl StrandLayer for GpuStrandLayer {
    fn paint(
        &mut self,
        painter: &egui::Painter,
        geometry: &mut GeometryCache,
        frame: &LayerFrame<'_>,
    ) -> LayerStats {
        let pixels = pixel_size(frame.rect, frame.pixels_per_point);
        if pixels[0] == 0 || pixels[1] == 0 {
            return self.stats;
        }
        let key = Key {
            revision: frame.revision,
            material: frame.material,
            quality: frame.quality,
            channel: frame.channel,
            offset: [frame.view.offset.x.to_bits(), frame.view.offset.y.to_bits()],
            scale: frame.view.scale.to_bits(),
            pixels,
            settings: frame.settings,
        };
        if self.key != Some(key) {
            if *self.renderer.settings() != frame.settings {
                self.renderer.set_settings(frame.settings);
            }
            // The draw list comes from the cache the whole application shares, so a strand
            // is generated once, whoever draws it.
            let draws = geometry.draw_list(frame.project, frame.material, frame.quality);
            let empty = match frame.project.materials.get(frame.material) {
                Some(material) => strands::empty_cards(material, &draws),
                None => Vec::new(),
            };
            let [doc_w, doc_h] = frame.doc_size();
            let scene = StrandScene::new(&draws, [doc_w, doc_h]).with_empty_cards(&empty);
            let view = StrandView {
                size: pixels,
                // UV 0–1 spans the whole document: one UV unit is the document on screen.
                transform: UvOverlay::clip_transform(
                    frame.view.offset,
                    Vec2::new(doc_w as f32, doc_h as f32) * frame.view.scale,
                    Vec2::new(frame.rect.width(), frame.rect.height()),
                ),
                channel: frame.channel,
            };
            self.renderer.render_view(&scene, &view);
            self.stats = LayerStats {
                draw: DrawStats::of(&draws),
                thinning: 1,
            };
            self.key = Some(key);
        }

        let Some(texture) = self.texture.sync(self.renderer.view_output()) else {
            return self.fallback.paint(painter, geometry, frame);
        };
        if frame.channel.background().is_none() {
            // Shaded and Albedo: the card itself is the ground the hair lies on.
            for card in frame.cards().iter().filter(|c| c.visible) {
                let corners: Vec<egui::Pos2> = card
                    .frame()
                    .corners()
                    .into_iter()
                    .map(|p| {
                        egui::pos2(
                            frame.origin.x + frame.view.offset.x + p[0] as f32 * frame.view.scale,
                            frame.origin.y + frame.view.offset.y + p[1] as f32 * frame.view.scale,
                        )
                    })
                    .collect();
                painter.add(egui::Shape::convex_polygon(
                    corners,
                    frame.card_background,
                    Stroke::NONE,
                ));
            }
        }
        painter.image(
            texture,
            frame.rect,
            egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
            Color32::WHITE,
        );
        self.stats
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_texture_has_the_size_of_the_work_area_in_pixels() {
        let rect = egui::Rect::from_min_size(egui::pos2(240.0, 54.0), egui::vec2(990.4, 853.0));
        assert_eq!(pixel_size(rect, 1.5), [1486, 1280]);
        assert_eq!(pixel_size(rect, 1.0), [990, 853]);
        let empty = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(0.2, 10.0));
        assert_eq!(pixel_size(empty, 1.0), [0, 10]);
    }
}
