//! The hair pass inside `ViewportRenderer`: pipelines for the colour pass, the shadow map and
//! the id pass, the uniform with the [`HairParams`] and the bind group with the hair maps.
//!
//! The PBR pass uses all four bind groups wgpu allows (camera, draw parameters, lighting,
//! material). The hair pipelines keep the first three and put their own group in the place of
//! the material: parameters, the three packed maps and an anisotropic sampler. The same group
//! serves the depth-only pipelines, which only read the coverage.

use std::cell::Cell;
use std::collections::HashMap;
use std::sync::mpsc;

use bytemuck::{Pod, Zeroable};
use fhs_core::Project;

use super::live_maps::{LiveMapSettings, LiveMapStats, LiveMaps};
use super::{HairParams, HairView};
use crate::render::gpu_scene::Vertex;
use crate::scene::{MaterialId, MeshId};

/// `struct Hair` of `hair.wgsl` and `hair_depth.wgsl`.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable, PartialEq, Debug)]
struct HairUniform {
    /// x = scatter, y = specular, z = roughness, w = tangent
    shading: [f32; 4],
    /// x = backlit, y = 1 for unlit, z = `HairView::code`, w = sample of the progressive
    /// anti-aliasing (0 = the plain frame)
    modes: [f32; 4],
}

/// Bind group layouts of the viewport renderer that the hair pipelines share (handles, cheap
/// to clone).
pub(crate) struct SharedLayouts {
    pub camera: wgpu::BindGroupLayout,
    pub params: wgpu::BindGroupLayout,
    pub lighting: wgpu::BindGroupLayout,
    pub shadow: wgpu::BindGroupLayout,
}

/// Formats of the targets the hair is drawn into.
#[derive(Clone, Copy)]
pub(crate) struct TargetFormats {
    pub color: wgpu::TextureFormat,
    pub depth: wgpu::TextureFormat,
    pub id: wgpu::TextureFormat,
    pub normal: wgpu::TextureFormat,
    pub samples: u32,
}

/// What the hair looks like while there are no live maps: solid grey cards with the hair
/// running down the texture, so that light and parameters can be judged anyway.
struct Placeholder {
    _textures: [wgpu::Texture; 3],
    bind_group: wgpu::BindGroup,
}

/// Everything of the hair pass that lives on the GPU and takes time to create: the shader
/// with its loops over the shadow map takes the DX12 compiler well over 100 ms.
pub(crate) struct HairGpu {
    pub(crate) pipeline: wgpu::RenderPipeline,
    pub(crate) shadow_pipeline: wgpu::RenderPipeline,
    /// Whole cards into the id target (picking, outline); tests depth, writes none.
    pub(crate) id_card_pipeline: wgpu::RenderPipeline,
    /// Depth and normals where there is hair (SSAO); leaves the id target alone.
    pub(crate) id_hair_pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    uniform: wgpu::Buffer,
    sampler: wgpu::Sampler,
    placeholder: Placeholder,
}

pub(crate) struct HairPass {
    /// The pipelines, once the thread that builds them is done.
    gpu: Option<HairGpu>,
    /// Receives the pipelines from the thread started in [`HairPass::new`].
    building: Option<mpsc::Receiver<HairGpu>>,
    /// Kept in case the thread could not be started or died.
    shared: SharedLayouts,
    formats: TargetFormats,
    /// Bind groups of the live map sets, by set id.
    groups: Vec<(u64, wgpu::BindGroup)>,
    /// Which material ID each material slot of a hair mesh shows (`MAT-6`), by mesh and
    /// material of the scene. A slot that is not listed draws with the placeholder.
    slots: HashMap<(MeshId, MaterialId), String>,
    /// The material IDs of `slots`, each once: the ones that need live maps.
    used: Vec<String>,
    /// Set of live maps each material ID is drawn with in this frame.
    current: HashMap<String, u64>,
    /// Created with the first update: a strand renderer costs pipelines and memory that a
    /// session without a project does not need.
    live: Option<LiveMaps>,
    /// Receives the live maps from the thread that creates them (their pipelines take the
    /// driver the better part of 100 ms, too long for a frame).
    live_building: Option<mpsc::Receiver<LiveMaps>>,
    map_settings: LiveMapSettings,
    params: HairParams,
    view: HairView,
    /// What the uniform buffer holds. A cell, because the samples of the progressive
    /// anti-aliasing rewrite it while the passes of the frame borrow the pass.
    written: Cell<Option<HairUniform>>,
}

impl HairGpu {
    fn build(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        shared: &SharedLayouts,
        formats: &TargetFormats,
    ) -> Self {
        let started = std::time::Instant::now();
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("hair shader"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/hair.wgsl").into()),
        });
        let depth_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("hair depth shader"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/hair_depth.wgsl").into()),
        });

        let texture = |binding| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable: true },
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("hair layout"),
            entries: &[
                // Also read by the vertex shader of the colour pass (the sample of the
                // progressive anti-aliasing changes the dither seed).
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                texture(1),
                texture(2),
                texture(3),
                wgpu::BindGroupLayoutEntry {
                    binding: 4,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let uniform = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("hair uniform"),
            size: std::mem::size_of::<HairUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        // Anisotropic: hair cards are mostly seen at a slant, and their texture is all thin
        // lines. Clamped: a card never repeats its texture.
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("hair map sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            anisotropy_clamp: 16,
            ..Default::default()
        });

        let color_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("hair pipeline layout"),
            bind_group_layouts: &[
                Some(&shared.camera),
                Some(&shared.params),
                Some(&shared.lighting),
                Some(&layout),
            ],
            immediate_size: 0,
        });
        let shadow_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("hair shadow pipeline layout"),
            bind_group_layouts: &[Some(&shared.shadow), Some(&shared.params), Some(&layout)],
            immediate_size: 0,
        });
        let id_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("hair id pipeline layout"),
            bind_group_layouts: &[Some(&shared.camera), Some(&shared.params), Some(&layout)],
            immediate_size: 0,
        });

        // No culling: cards are seen from both sides.
        let triangles = wgpu::PrimitiveState {
            topology: wgpu::PrimitiveTopology::TriangleList,
            front_face: wgpu::FrontFace::Ccw,
            cull_mode: None,
            ..Default::default()
        };
        let depth_write = wgpu::DepthStencilState {
            format: formats.depth,
            depth_write_enabled: Some(true),
            depth_compare: Some(wgpu::CompareFunction::Less),
            stencil: Default::default(),
            bias: Default::default(),
        };
        let target = |format| {
            Some(wgpu::ColorTargetState {
                format,
                blend: None,
                write_mask: wgpu::ColorWrites::ALL,
            })
        };

        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("hair pipeline"),
            layout: Some(&color_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                buffers: &[Some(Vertex::LAYOUT)],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_main"),
                targets: &[target(formats.color)],
                compilation_options: Default::default(),
            }),
            primitive: triangles,
            depth_stencil: Some(depth_write.clone()),
            // The shader writes the sample mask itself (dithered coverage).
            multisample: wgpu::MultisampleState {
                count: formats.samples,
                ..Default::default()
            },
            multiview_mask: None,
            cache: None,
        });
        let shadow_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("hair shadow pipeline"),
            layout: Some(&shadow_layout),
            vertex: wgpu::VertexState {
                module: &depth_shader,
                entry_point: Some("vs_shadow"),
                buffers: &[Some(Vertex::LAYOUT)],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &depth_shader,
                entry_point: Some("fs_shadow"),
                targets: &[],
                compilation_options: Default::default(),
            }),
            primitive: triangles,
            // Same bias as the shadow pipeline of the opaque meshes.
            depth_stencil: Some(wgpu::DepthStencilState {
                bias: wgpu::DepthBiasState {
                    constant: 2,
                    slope_scale: 2.0,
                    clamp: 0.0,
                },
                ..depth_write.clone()
            }),
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
        });
        let id_pipeline = |label, entry, id_mask, normal_mask, depth_stencil| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&id_layout),
                vertex: wgpu::VertexState {
                    module: &depth_shader,
                    entry_point: Some("vs_id"),
                    buffers: &[Some(Vertex::LAYOUT)],
                    compilation_options: Default::default(),
                },
                fragment: Some(wgpu::FragmentState {
                    module: &depth_shader,
                    entry_point: Some(entry),
                    targets: &[
                        Some(wgpu::ColorTargetState {
                            format: formats.id,
                            blend: None,
                            write_mask: id_mask,
                        }),
                        Some(wgpu::ColorTargetState {
                            format: formats.normal,
                            blend: None,
                            write_mask: normal_mask,
                        }),
                    ],
                    compilation_options: Default::default(),
                }),
                primitive: triangles,
                depth_stencil: Some(depth_stencil),
                multisample: Default::default(),
                multiview_mask: None,
                cache: None,
            })
        };
        let id_card_pipeline = id_pipeline(
            "hair id pipeline (cards)",
            "fs_id_card",
            wgpu::ColorWrites::ALL,
            wgpu::ColorWrites::empty(),
            wgpu::DepthStencilState {
                depth_write_enabled: Some(false),
                depth_compare: Some(wgpu::CompareFunction::LessEqual),
                ..depth_write.clone()
            },
        );
        let id_hair_pipeline = id_pipeline(
            "hair id pipeline (hair)",
            "fs_id_hair",
            wgpu::ColorWrites::empty(),
            wgpu::ColorWrites::ALL,
            depth_write,
        );

        let placeholder = Self::placeholder(device, queue, &layout, &uniform, &sampler);
        log::info!(
            "Haar-Pipelines in {:.0} ms",
            started.elapsed().as_secs_f64() * 1000.0
        );
        Self {
            pipeline,
            shadow_pipeline,
            id_card_pipeline,
            id_hair_pipeline,
            layout,
            uniform,
            sampler,
            placeholder,
        }
    }

    fn placeholder(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        layout: &wgpu::BindGroupLayout,
        uniform: &wgpu::Buffer,
        sampler: &wgpu::Sampler,
    ) -> Placeholder {
        let one = wgpu::Extent3d {
            width: 1,
            height: 1,
            depth_or_array_layers: 1,
        };
        let make = |label, format, pixel: [u8; 4]| {
            let texture = device.create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: one,
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            });
            queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &texture,
                    mip_level: 0,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                &pixel,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(4),
                    rows_per_image: Some(1),
                },
                one,
            );
            texture
        };
        let textures = [
            make(
                "hair placeholder color",
                wgpu::TextureFormat::Rgba8UnormSrgb,
                PLACEHOLDER_COLOR,
            ),
            make(
                "hair placeholder data",
                wgpu::TextureFormat::Rgba8Unorm,
                PLACEHOLDER_DATA,
            ),
            make(
                "hair placeholder flow",
                wgpu::TextureFormat::Rgba8Unorm,
                PLACEHOLDER_FLOW,
            ),
        ];
        let views = [
            textures[0].create_view(&Default::default()),
            textures[1].create_view(&Default::default()),
            textures[2].create_view(&Default::default()),
        ];
        let bind_group = bind_group(
            device,
            layout,
            uniform,
            sampler,
            [&views[0], &views[1], &views[2]],
        );
        Placeholder {
            _textures: textures,
            bind_group,
        }
    }
}

impl HairPass {
    /// Starts building the pipelines in a thread of their own, so that they cost neither
    /// start-up time nor a frame: by the time a scene with hair is loaded they are there.
    pub(crate) fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        shared: SharedLayouts,
        formats: TargetFormats,
    ) -> Self {
        let (sender, receiver) = mpsc::channel();
        let thread = {
            let (device, queue) = (device.clone(), queue.clone());
            let shared = SharedLayouts {
                camera: shared.camera.clone(),
                params: shared.params.clone(),
                lighting: shared.lighting.clone(),
                shadow: shared.shadow.clone(),
            };
            std::thread::Builder::new()
                .name("hair pipelines".to_owned())
                .spawn(move || {
                    // The receiver is gone if the renderer was dropped meanwhile.
                    let _ = sender.send(HairGpu::build(&device, &queue, &shared, &formats));
                })
        };
        if let Err(error) = &thread {
            log::warn!("Haar-Pipelines entstehen beim ersten Gebrauch: {error}");
        }
        Self {
            gpu: None,
            building: thread.is_ok().then_some(receiver),
            shared,
            formats,
            groups: Vec::new(),
            slots: HashMap::new(),
            used: Vec::new(),
            current: HashMap::new(),
            live: None,
            live_building: None,
            map_settings: LiveMapSettings::default(),
            params: HairParams::default(),
            view: HairView::default(),
            written: Cell::new(None),
        }
    }

    /// The pipelines; `None` until [`HairPass::prepare`] has run once.
    pub(crate) fn gpu(&self) -> Option<&HairGpu> {
        self.gpu.as_ref()
    }

    pub(crate) fn params(&self) -> HairParams {
        self.params
    }

    pub(crate) fn set_params(&mut self, params: HairParams) {
        self.params = params.clamped();
    }

    pub(crate) fn view(&self) -> HairView {
        self.view
    }

    pub(crate) fn set_view(&mut self, view: HairView) {
        self.view = view;
    }

    pub(crate) fn map_settings(&self) -> LiveMapSettings {
        self.map_settings
    }

    pub(crate) fn set_map_settings(&mut self, settings: LiveMapSettings) {
        self.map_settings = settings;
        if let Some(live) = &mut self.live {
            live.set_settings(settings);
        }
    }

    /// Says which material ID each material slot of the hair meshes shows. The list is what
    /// `SceneView::hair_slots` gives.
    pub(crate) fn set_slots(&mut self, slots: HashMap<(MeshId, MaterialId), String>) {
        if self.slots == slots {
            return;
        }
        let mut used: Vec<String> = slots.values().cloned().collect();
        used.sort();
        used.dedup();
        self.used = used;
        self.slots = slots;
    }

    /// The material IDs the hair meshes show.
    pub(crate) fn used_materials(&self) -> &[String] {
        &self.used
    }

    /// One step of the live maps; see [`LiveMaps::update`]. The first call only starts the
    /// thread that creates them; until it is done the calls return at once.
    pub(crate) fn update_maps(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        project: &Project,
        revision: u64,
    ) -> bool {
        if self.live.is_none() {
            match self.live_building.take() {
                None => {
                    let (sender, receiver) = mpsc::channel();
                    let (thread_device, thread_queue) = (device.clone(), queue.clone());
                    let spawned = std::thread::Builder::new()
                        .name("hair live maps".to_owned())
                        .spawn(move || {
                            let _ = sender.send(LiveMaps::new(&thread_device, &thread_queue));
                        });
                    match spawned {
                        Ok(_) => self.live_building = Some(receiver),
                        // No thread to be had: pay for the pipelines here.
                        Err(_) => self.live = Some(LiveMaps::new(device, queue)),
                    }
                }
                Some(receiver) => match receiver.try_recv() {
                    Ok(live) => self.live = Some(live),
                    Err(mpsc::TryRecvError::Empty) => self.live_building = Some(receiver),
                    Err(mpsc::TryRecvError::Disconnected) => {
                        self.live = Some(LiveMaps::new(device, queue));
                    }
                },
            }
        }
        let settings = self.map_settings;
        match &mut self.live {
            Some(live) => {
                live.set_settings(settings);
                live.update(project, revision, &self.used)
            }
            None => false,
        }
    }

    pub(crate) fn maps_pending(&self) -> bool {
        self.live_building.is_some() || self.live.as_ref().is_some_and(LiveMaps::pending)
    }

    pub(crate) fn invalidate_maps(&mut self) {
        if let Some(live) = &mut self.live {
            live.invalidate();
        }
    }

    pub(crate) fn clear_maps(&mut self) {
        if let Some(live) = &mut self.live {
            live.clear();
        }
        // Maps that are still being created are no longer wanted.
        self.live_building = None;
        self.groups.clear();
        self.current.clear();
    }

    pub(crate) fn map_stats(&self) -> LiveMapStats {
        self.live.as_ref().map(LiveMaps::stats).unwrap_or_default()
    }

    pub(crate) fn live_maps(&self) -> Option<&LiveMaps> {
        self.live.as_ref()
    }

    /// Brings pipelines, uniform and bind group up to date; call before the passes of a
    /// frame that draws hair. Waits for the pipelines if their thread is not done yet (only
    /// when hair is drawn within the first moments after the renderer was created).
    pub(crate) fn prepare(&mut self, device: &wgpu::Device, queue: &wgpu::Queue) {
        if self.gpu.is_none() {
            let built = self
                .building
                .take()
                .and_then(|receiver| receiver.recv().ok());
            self.gpu = Some(
                built.unwrap_or_else(|| HairGpu::build(device, queue, &self.shared, &self.formats)),
            );
        }
        // The plain frame; the samples of the anti-aliasing follow with `write_sample`.
        self.write_sample(queue, 0);
        let Some(gpu) = &self.gpu else { return };

        // Bind groups only for the sets that still exist (one per material ID in use and
        // a spare one).
        self.current.clear();
        let Some(live) = &self.live else {
            self.groups.clear();
            return;
        };
        self.groups
            .retain(|(id, _)| live.live_set_ids().any(|live_id| live_id == *id));
        for material in &self.used {
            let Some(set) = live.front(material) else {
                continue;
            };
            self.current.insert(material.clone(), set.id);
            if !self.groups.iter().any(|(id, _)| *id == set.id) {
                let group =
                    bind_group(device, &gpu.layout, &gpu.uniform, &gpu.sampler, set.views());
                self.groups.push((set.id, group));
            }
        }
    }

    /// The uniform for sample `sample` of the progressive anti-aliasing: parameters and view
    /// as set, and the number that makes the shader dither differently (0 = the plain frame).
    fn uniform(&self, sample: u32) -> HairUniform {
        let (shading, modes) = self.params.to_uniform();
        HairUniform {
            shading,
            modes: [modes[0], modes[1], self.view.code(), sample as f32],
        }
    }

    /// Writes the uniform for `sample` if the buffer holds something else. Call before the
    /// passes of that sample are submitted.
    pub(crate) fn write_sample(&self, queue: &wgpu::Queue, sample: u32) {
        let Some(gpu) = &self.gpu else { return };
        let uniform = self.uniform(sample);
        if self.written.get() != Some(uniform) {
            queue.write_buffer(&gpu.uniform, 0, bytemuck::bytes_of(&uniform));
            self.written.set(Some(uniform));
        }
    }

    /// What the picture of the hair depends on besides the maps each slot is drawn with:
    /// the uniform of the plain frame and the number of finished cycles of the live maps
    /// (the two sets of a material ID take turns, so a set id alone comes back).
    pub(crate) fn picture_key(&self) -> Vec<u8> {
        let mut key = bytemuck::bytes_of(&self.uniform(0)).to_vec();
        key.extend_from_slice(&self.map_stats().generation.to_le_bytes());
        key
    }

    /// The bind group a material slot of a hair mesh is drawn with (group 3 of the colour
    /// pass, group 2 of the depth passes) and a number that tells the groups apart: the
    /// live maps of the material ID the slot shows, the placeholder (0) while there are
    /// none.
    pub(crate) fn bind_group<'a>(
        &'a self,
        gpu: &'a HairGpu,
        mesh: MeshId,
        material: MaterialId,
    ) -> (u64, &'a wgpu::BindGroup) {
        self.slots
            .get(&(mesh, material))
            .and_then(|id| self.current.get(id))
            .and_then(|set| self.groups.iter().find(|(group_id, _)| group_id == set))
            .map(|(id, group)| (*id, group))
            .unwrap_or((0, &gpu.placeholder.bind_group))
    }
}

/// Linear 0.05 grey (sRGB 63), fully covered: the scattering term shows the square root of
/// the colour, so this reads as a mid grey.
const PLACEHOLDER_COLOR: [u8; 4] = [63, 63, 63, 255];
/// Front layer, middle of the hair, middle id, specular 0.5.
const PLACEHOLDER_DATA: [u8; 4] = [255, 153, 143, 128];
/// Direction "down the texture": x = 0 is 128, y = +1 is 1 (see `strand.wgsl`, channel 6).
const PLACEHOLDER_FLOW: [u8; 4] = [128, 1, 0, 255];

fn bind_group(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    uniform: &wgpu::Buffer,
    sampler: &wgpu::Sampler,
    views: [&wgpu::TextureView; 3],
) -> wgpu::BindGroup {
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("hair bind group"),
        layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: uniform.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::TextureView(views[0]),
            },
            wgpu::BindGroupEntry {
                binding: 2,
                resource: wgpu::BindingResource::TextureView(views[1]),
            },
            wgpu::BindGroupEntry {
                binding: 3,
                resource: wgpu::BindingResource::TextureView(views[2]),
            },
            wgpu::BindGroupEntry {
                binding: 4,
                resource: wgpu::BindingResource::Sampler(sampler),
            },
        ],
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_uniform_has_the_size_of_the_shader_struct() {
        // Two vec4<f32>.
        assert_eq!(std::mem::size_of::<HairUniform>(), 32);
    }

    #[test]
    fn the_placeholder_flow_points_down_the_texture() {
        // The decoding of `hair.wgsl` (the encoding of `strand.wgsl`, channel 6).
        let [r, g, _, a] = PLACEHOLDER_FLOW.map(f32::from);
        assert_eq!(a, 255.0, "fully covered, nothing to divide out");
        let right = (r - 128.0) / 127.0;
        let down = (128.0 - g) / 127.0;
        assert_eq!((right, down), (0.0, 1.0));
        assert_eq!(PLACEHOLDER_COLOR[3], 255);
    }
}
