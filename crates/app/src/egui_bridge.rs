//! Shows textures of `fhs_render` in egui.
//!
//! The render crate knows nothing about egui (it must also run headless): it renders into
//! its own textures and hands out a view plus a generation counter. This bridge registers
//! such a view with the egui renderer and keeps the `TextureId` stable across resizes.

use std::sync::Arc;

use egui::epaint::mutex::RwLock;
use fhs_render::render::Output;

pub struct EguiTexture {
    renderer: Arc<RwLock<egui_wgpu::Renderer>>,
    device: wgpu::Device,
    id: Option<egui::TextureId>,
    /// `Output::generation` the id currently points at.
    generation: u64,
}

impl EguiTexture {
    pub fn new(render_state: &egui_wgpu::RenderState) -> Self {
        Self {
            renderer: render_state.renderer.clone(),
            device: render_state.device.clone(),
            id: None,
            generation: 0,
        }
    }

    /// The egui texture for `output`. Registers the view on first use and re-points the
    /// existing id when the renderer has created a new texture (resize).
    pub fn sync(&mut self, output: Option<Output<'_>>) -> Option<egui::TextureId> {
        let output = output?;
        match self.id {
            Some(id) if self.generation == output.generation => Some(id),
            Some(id) => {
                self.renderer.write().update_egui_texture_from_wgpu_texture(
                    &self.device,
                    output.view,
                    wgpu::FilterMode::Linear,
                    id,
                );
                self.generation = output.generation;
                Some(id)
            }
            None => {
                let id = self.renderer.write().register_native_texture(
                    &self.device,
                    output.view,
                    wgpu::FilterMode::Linear,
                );
                self.id = Some(id);
                self.generation = output.generation;
                Some(id)
            }
        }
    }
}
