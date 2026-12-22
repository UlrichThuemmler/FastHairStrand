// Source: MeshInspector, src/render/uv_space.rs (MIT, same author).
// Adapted for FastHairStrand: in MeshInspector the UV view replaces the 3D view and draws
// its own background, fill and id pass. Here it is an overlay for the UV work area of the
// editor: only the edges of the selected meshes, in one colour, into its own transparent
// target that the application lays over the document. Pan and zoom belong to the editor
// (`crates/app/src/uv_canvas.rs`), this file only receives the resulting clip transform.

//! Mesh UVs as an overlay for the UV work area (spec `UV-13`).
//!
//! Drawn on the GPU from the vertex buffer of the scene — the UV coordinate serves as the
//! position — because a scene can have millions of triangles. The edges are the polygon
//! edges of the import (`scene::analysis::wire_edges`), computed in the background when
//! the overlay is first shown. Pipeline and target are created on first use as well.
//!
//! The UV origin is top left, as everywhere in the program.

use bytemuck::{Pod, Zeroable};
use glam::Vec2;

use super::gpu_scene::Vertex;
use super::{uniform_entry, Output, ViewportRenderer, MSAA_SAMPLES};
use crate::scene::{MaterialId, MeshId};
use crate::view::SceneView;

/// The overlay is blended by the UI in gamma space with premultiplied alpha. A linear
/// (non-sRGB) target lets the shader write exactly those values: gamma colour × coverage.
const OVERLAY_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

/// What the overlay shows in one frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct UvOverlay {
    /// `[sx, sy, ox, oy]` with clip = UV · s + o, see [`UvOverlay::clip_transform`].
    pub transform: [f32; 4],
    /// Line colour as sRGB bytes plus opacity.
    pub color: [u8; 4],
}

impl UvOverlay {
    /// Clip transform for a view in which UV (0, 0) lies at `origin` and one UV unit is
    /// `units` long on screen (x and y differ when the document is not square). `origin`,
    /// `units` and `size` share one unit (points or pixels), with y pointing down.
    /// `sy` is negative: v grows downwards, clip y upwards.
    pub fn clip_transform(origin: Vec2, units: Vec2, size: Vec2) -> [f32; 4] {
        let size = size.max(Vec2::splat(1e-6));
        [
            2.0 * units.x / size.x,
            -2.0 * units.y / size.y,
            2.0 * origin.x / size.x - 1.0,
            1.0 - 2.0 * origin.y / size.y,
        ]
    }
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct UvUniform {
    transform: [f32; 4],
    /// Gamma-space colour, not premultiplied; the shader multiplies.
    color: [f32; 4],
}

struct UvTarget {
    size: [u32; 2],
    msaa_view: wgpu::TextureView,
    resolve_view: wgpu::TextureView,
    generation: u64,
}

/// Pipeline, uniform and target of the overlay.
pub(super) struct UvOverlayPass {
    buffer: wgpu::Buffer,
    bind_group: wgpu::BindGroup,
    lines: wgpu::RenderPipeline,
    target: Option<UvTarget>,
}

impl UvOverlayPass {
    fn new(device: &wgpu::Device) -> Self {
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("uv space shader"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/uv_space.wgsl").into()),
        });
        let view_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("uv space layout"),
            entries: &[uniform_entry(0, wgpu::ShaderStages::VERTEX_FRAGMENT)],
        });
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("uv space uniform"),
            size: std::mem::size_of::<UvUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("uv space bind group"),
            layout: &view_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: buffer.as_entire_binding(),
            }],
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("uv lines pipeline layout"),
            bind_group_layouts: &[Some(&view_layout)],
            immediate_size: 0,
        });
        // No depth: the UV area has none. The shader reads only location 2 (uv) of the
        // scene vertex layout.
        let lines = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("uv lines pipeline"),
            layout: Some(&layout),
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vs_line"),
                buffers: &[Some(Vertex::LAYOUT)],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fs_line"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: OVERLAY_FORMAT,
                    blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::LineList,
                ..Default::default()
            },
            depth_stencil: None,
            multisample: wgpu::MultisampleState {
                count: MSAA_SAMPLES,
                ..Default::default()
            },
            multiview_mask: None,
            cache: None,
        });
        Self {
            buffer,
            bind_group,
            lines,
            target: None,
        }
    }

    fn ensure_target(&mut self, device: &wgpu::Device, size: [u32; 2], generation: &mut u64) {
        if matches!(&self.target, Some(t) if t.size == size) {
            return;
        }
        let texture = |label, samples, usage| {
            device.create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d {
                    width: size[0],
                    height: size[1],
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: samples,
                dimension: wgpu::TextureDimension::D2,
                format: OVERLAY_FORMAT,
                usage,
                view_formats: &[],
            })
        };
        let msaa = texture(
            "uv overlay msaa",
            MSAA_SAMPLES,
            wgpu::TextureUsages::RENDER_ATTACHMENT,
        );
        let resolve = texture(
            "uv overlay resolve",
            1,
            wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
        );
        *generation += 1;
        self.target = Some(UvTarget {
            size,
            msaa_view: msaa.create_view(&Default::default()),
            resolve_view: resolve.create_view(&Default::default()),
            generation: *generation,
        });
    }
}

impl ViewportRenderer {
    /// Draws the UV edges of the selected meshes of `tab` into the overlay target of the
    /// given pixel size; the image is then available from [`Self::uv_output`]. Without a
    /// selection the target is cleared. `None` if there is no ready scene.
    ///
    /// `shown` narrows the selection down to material slots (`MAT-4`, A3): it gets a mesh and
    /// one of its materials and says whether the UVs of that slot belong into the picture.
    /// `None` draws every slot of the selected meshes.
    ///
    /// The edges are computed in the background on first use; until they arrive the
    /// overlay stays empty and `SceneView::analysis_pending` is true.
    pub fn render_uv_overlay(
        &mut self,
        tab: &mut SceneView,
        overlay: &UvOverlay,
        size: [u32; 2],
        shown: Option<&dyn Fn(MeshId, MaterialId) -> bool>,
    ) -> Option<()> {
        let scene = tab.scene_arc()?;
        self.prepare_scene(tab, true);

        if self.uv_space.is_none() {
            let started = std::time::Instant::now();
            self.uv_space = Some(UvOverlayPass::new(&self.device));
            log::info!(
                "UV-Space: Pipelines in {:.0} ms",
                started.elapsed().as_secs_f64() * 1000.0
            );
        }
        let size = [size[0].max(1), size[1].max(1)];
        let mut generation = self.next_generation;
        let pass_data = self.uv_space.as_mut()?;
        pass_data.ensure_target(&self.device, size, &mut generation);
        self.next_generation = generation;
        let pass_data = self.uv_space.as_ref()?;
        let target = pass_data.target.as_ref()?;
        let gpu = tab.gpu.as_ref()?;

        let [r, g, b, a] = overlay.color.map(|c| c as f32 / 255.0);
        self.queue.write_buffer(
            &pass_data.buffer,
            0,
            bytemuck::bytes_of(&UvUniform {
                transform: overlay.transform,
                color: [r, g, b, a],
            }),
        );

        // The edge buffers are sectioned per mesh and material slot (in scene order):
        // everything that is not selected counts as hidden, and so does a slot the caller
        // does not want.
        let not_selected = |index: usize, material: MaterialId| {
            scene.meshes.get(index).is_none_or(|mesh| {
                !tab.selection.contains(mesh.id) || shown.is_some_and(|f| !f(mesh.id, material))
            })
        };

        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("uv overlay encoder"),
            });
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("uv overlay pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &target.msaa_view,
                    depth_slice: None,
                    resolve_target: Some(&target.resolve_view),
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Discard,
                    },
                })],
                depth_stencil_attachment: None,
                ..Default::default()
            });
            // Polygon edges as in 3ds Max and Blender (`UV-13`). Without polygon information
            // (glTF) the import has recovered the quads from triangle pairs
            // (`scene::quads`); what it could not pair stays as triangles.
            let edges = gpu.polygon_edges.as_ref().or(gpu.edges.as_ref());
            if let (Some(edges), false) = (edges, tab.selection.is_empty()) {
                pass.set_pipeline(&pass_data.lines);
                pass.set_bind_group(0, &pass_data.bind_group, &[]);
                pass.set_vertex_buffer(0, gpu.vertex_buffer.slice(..));
                pass.set_index_buffer(edges.buffer.slice(..), wgpu::IndexFormat::Uint32);
                for range in edges.visible_slot_ranges(&not_selected) {
                    pass.draw_indexed(range, 0, 0..1);
                }
            }
        }
        self.queue.submit(Some(encoder.finish()));
        Some(())
    }

    /// The overlay rendered last. Its alpha is premultiplied in gamma space, which is what
    /// egui expects of a native texture.
    pub fn uv_output(&self) -> Option<Output<'_>> {
        let target = self.uv_space.as_ref()?.target.as_ref()?;
        Some(Output {
            view: &target.resolve_view,
            size: target.size,
            generation: target.generation,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIZE: Vec2 = Vec2::new(1200.0, 800.0);

    fn close(a: Vec2, b: Vec2) -> bool {
        (a - b).abs().max_element() < 1e-3
    }

    #[test]
    fn clip_transform_matches_the_screen_mapping() {
        // A 2:1 document: one UV unit is twice as long in x as in y.
        let origin = Vec2::new(150.0, 90.0);
        let units = Vec2::new(640.0, 320.0);
        let [sx, sy, ox, oy] = UvOverlay::clip_transform(origin, units, SIZE);
        assert!(sy < 0.0, "v down means clip y is mirrored");
        for uv in [Vec2::ZERO, Vec2::ONE, Vec2::new(0.25, 0.75)] {
            let clip = Vec2::new(uv.x * sx + ox, uv.y * sy + oy);
            // Clip (-1..1, y up) → screen (0..size, y down).
            let screen = Vec2::new((clip.x + 1.0) * 0.5, (1.0 - clip.y) * 0.5) * SIZE;
            assert!(close(screen, origin + uv * units), "{uv}");
        }
    }

    #[test]
    fn clip_transform_survives_an_empty_viewport() {
        let transform = UvOverlay::clip_transform(Vec2::ZERO, Vec2::ONE, Vec2::ZERO);
        assert!(transform.iter().all(|v| v.is_finite()));
    }
}
