//! FHS: Progressive anti-aliasing of the 3D viewport (spec `3D-9`).
//!
//! The picture of a frame has 4x MSAA, and the hair shader turns partial coverage into a
//! dither over these four samples. A hair thinner than a pixel therefore dissolves into
//! dots, and every soft edge is grainy. More samples per frame would cost every frame; the
//! viewport of a tool, however, stands still most of the time. So the samples are spread over
//! time: **while nothing changes**, the colour pass is rendered again with the camera shifted
//! by a fraction of a pixel and with another dither, and the pictures are averaged. After
//! [`AntiAliasing::samples`] pictures the viewport shows 4 x that many samples per pixel and
//! stops rendering. Anything that changes the picture starts over with the plain frame, so
//! there is nothing to reproject and nothing that can smear.
//!
//! - [`AntiAliasing`]: the setting.
//! - [`jitter`]: the sub-pixel shift of each sample.
//! - [`LitKey`], [`OverlayKey`]: what the renderer compares to know that nothing changed.
//! - [`RefinePass`], [`RefineTarget`]: the two fullscreen passes and their textures.

use super::gpu_scene::MeshParams;

/// The sum of the samples: linear, premultiplied, 16 bit float (blendable on every backend).
pub(crate) const ACCUM_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;

/// How the 3D viewport refines its picture once nothing changes any more.
///
/// The default is the default of the **setting** of the application. A renderer starts with
/// [`AntiAliasing::Off`]: whoever only calls `render` gets one finished picture per call, as
/// before; refining is something the caller asks for (`ViewportRenderer::set_anti_aliasing`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum AntiAliasing {
    /// The plain frame: 4x MSAA, hair coverage as a fixed dither. What the viewport showed
    /// before this setting existed, and what every level shows while something moves.
    Off,
    /// 16 pictures (64 samples per pixel): thin hair becomes a clean line.
    #[default]
    Standard,
    /// 64 pictures (256 samples per pixel), for the last bit of noise in soft gradients.
    High,
}

impl AntiAliasing {
    pub const ALL: [AntiAliasing; 3] = [
        AntiAliasing::Off,
        AntiAliasing::Standard,
        AntiAliasing::High,
    ];

    /// Number of pictures that are averaged; 0 = no refinement.
    pub fn samples(self) -> u32 {
        match self {
            AntiAliasing::Off => 0,
            AntiAliasing::Standard => 16,
            AntiAliasing::High => 64,
        }
    }

    /// Pictures added per call of `render` while the viewport refines. The first call adds
    /// one more: the plain frame again, which is the first sample.
    pub(crate) fn batch(self) -> u32 {
        match self {
            AntiAliasing::Off => 0,
            AntiAliasing::Standard => 1,
            AntiAliasing::High => 2,
        }
    }

    /// Name in `settings.ini` and on the command line.
    pub fn key(self) -> &'static str {
        match self {
            AntiAliasing::Off => "off",
            AntiAliasing::Standard => "standard",
            AntiAliasing::High => "high",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|level| level.key().eq_ignore_ascii_case(key.trim()))
    }
}

/// Van der Corput sequence: the digits of `index` in `base`, mirrored at the point.
fn radical_inverse(mut index: u32, base: u32) -> f32 {
    let mut result = 0.0f64;
    let mut fraction = 1.0 / f64::from(base);
    while index > 0 {
        result += f64::from(index % base) * fraction;
        index /= base;
        fraction /= f64::from(base);
    }
    result as f32
}

/// Shift of the camera for sample `index` of `samples`, in pixels (x to the right, y down).
///
/// Sample 0 is not shifted: it is the plain frame. The others are a Halton sequence over the
/// pixel, moved so that all shifts of the set add up to zero: the finished picture sits
/// exactly where the plain frame sits, and nothing seems to move while it refines.
pub fn jitter(samples: u32, index: u32) -> [f32; 2] {
    if index == 0 || samples < 2 || index >= samples {
        return [0.0, 0.0];
    }
    let point = |i: u32| [radical_inverse(i, 2) - 0.5, radical_inverse(i, 3) - 0.5];
    let mut mean = [0.0f32; 2];
    for i in 1..samples {
        let p = point(i);
        mean[0] += p[0];
        mean[1] += p[1];
    }
    let count = (samples - 1) as f32;
    let p = point(index);
    [p[0] - mean[0] / count, p[1] - mean[1] / count]
}

/// Moves a projection so that the picture shifts by `pixels` on a target of `size`.
pub(crate) fn jittered(view_proj: glam::Mat4, pixels: [f32; 2], size: [u32; 2]) -> glam::Mat4 {
    // Clip space spans two units over the target; y points up there and down in pixels.
    let shift = glam::Vec3::new(
        2.0 * pixels[0] / size[0].max(1) as f32,
        -2.0 * pixels[1] / size[1].max(1) as f32,
        0.0,
    );
    glam::Mat4::from_translation(shift) * view_proj
}

/// What one draw contributes to the lit picture.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum DrawKey {
    Hidden,
    /// PBR-Default: `tint` tells a selected or hovered mesh apart (the shader tints it).
    Opaque {
        tint: u32,
    },
    /// PBR-Hair: the set of live maps it is drawn with (0 = placeholder).
    Hair {
        maps: u64,
    },
}

impl DrawKey {
    /// The part of the draw flags that changes the colour of an opaque mesh: selected wins
    /// over hovered in the shader.
    pub(crate) fn tint_of(flags: u32) -> u32 {
        if flags & MeshParams::FLAG_SELECTED != 0 {
            MeshParams::FLAG_SELECTED
        } else {
            flags & MeshParams::FLAG_HOVERED
        }
    }
}

/// Everything the colour pass depends on. Two frames with equal keys show the same picture,
/// so the second one may add a sample to the first instead of replacing it.
///
/// The key is built from what `render` is about to hand to the GPU (uniforms as written,
/// versions of everything that is uploaded elsewhere), not from the settings behind it: a
/// new source of change that reaches the picture through one of them is covered without
/// knowing about it.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct LitKey {
    /// Generation of the target textures: changes with the size of the viewport.
    pub target: u64,
    /// Which scene is on the GPU (`GpuScene::serial`).
    pub scene: u64,
    /// Textures of the materials (`SceneView::materials_version`).
    pub materials: u64,
    /// Line overlay of the application.
    pub lines: u64,
    /// Counts the environments that were uploaded.
    pub environment: u64,
    /// The camera uniform as written: view, eye, rotation of the light, shadows, SSAO.
    pub camera: Vec<u8>,
    /// The hair uniform as written (sliders, Unlit, channel view) and the cycle of the live
    /// maps; empty without hair.
    pub hair: Vec<u8>,
    pub draws: Vec<DrawKey>,
}

/// What only the id picture and the outline depend on: selection and hover. A change here
/// redraws the outline over the refined picture; the samples are kept.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct OverlayKey {
    /// Selected / hovered per draw, hidden ones as 0.
    pub flags: Vec<u32>,
    /// Mesh id + 1 of the hovered mesh.
    pub hovered: u32,
}

/// Where the refinement of the picture on screen stands.
pub(crate) struct RefineState {
    pub level: AntiAliasing,
    /// Key of the picture the output shows; `None` = no picture yet, or one that must not be
    /// refined (rendered with the level Off).
    pub lit: Option<LitKey>,
    pub overlay: Option<OverlayKey>,
    /// Samples in the sum; 0 = the output is the plain frame.
    pub samples: u32,
    /// No further samples for now (`ViewportRenderer::hold_refinement`).
    pub hold: bool,
}

impl Default for RefineState {
    fn default() -> Self {
        Self {
            level: AntiAliasing::Off,
            lit: None,
            overlay: None,
            samples: 0,
            hold: false,
        }
    }
}

impl RefineState {
    /// Forgets the picture: the next `render` draws the plain frame.
    pub fn reset(&mut self) {
        self.lit = None;
        self.overlay = None;
        self.samples = 0;
    }

    /// True while the picture on screen wants more samples, held back or not.
    pub fn refining(&self) -> bool {
        self.lit.is_some() && self.samples < self.level.samples()
    }
}

/// The textures of the refinement for one size of the viewport.
pub(crate) struct RefineTarget {
    /// Resolve target of one sample, in the format of the output.
    pub sample_view: wgpu::TextureView,
    accum_view: wgpu::TextureView,
    sample_group: wgpu::BindGroup,
    accum_group: wgpu::BindGroup,
}

/// Pipelines of the two fullscreen passes of `shaders/accumulate.wgsl`.
pub(crate) struct RefinePass {
    layout: wgpu::BindGroupLayout,
    accumulate: wgpu::RenderPipeline,
    present: wgpu::RenderPipeline,
    color_format: wgpu::TextureFormat,
}

impl RefinePass {
    pub fn new(device: &wgpu::Device, color_format: wgpu::TextureFormat) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("accumulate shader"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/accumulate.wgsl").into()),
        });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("accumulate layout"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: true },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            }],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("accumulate pipeline layout"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = |label, format, blend| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some("vs_main"),
                    buffers: &[],
                    compilation_options: Default::default(),
                },
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some("fs_main"),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                    compilation_options: Default::default(),
                }),
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleList,
                    ..Default::default()
                },
                depth_stencil: None,
                multisample: Default::default(),
                multiview_mask: None,
                cache: None,
            })
        };
        // mean = sample x (1 / n) + mean x (1 - 1 / n), the factor set per pass.
        let running_mean = wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::Constant,
            dst_factor: wgpu::BlendFactor::OneMinusConstant,
            operation: wgpu::BlendOperation::Add,
        };
        let accumulate = pipeline(
            "accumulate pipeline",
            ACCUM_FORMAT,
            Some(wgpu::BlendState {
                color: running_mean,
                alpha: running_mean,
            }),
        );
        let present = pipeline("present pipeline", color_format, None);
        Self {
            layout,
            accumulate,
            present,
            color_format,
        }
    }

    /// Bytes the textures of [`RefinePass::target`] take for a viewport of `size`.
    pub fn memory(size: [u32; 2]) -> u64 {
        // 4 bytes per pixel for the sample, 8 for the sum.
        u64::from(size[0]) * u64::from(size[1]) * 12
    }

    pub fn target(&self, device: &wgpu::Device, size: [u32; 2]) -> RefineTarget {
        let texture = |label, format| {
            device.create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d {
                    width: size[0],
                    height: size[1],
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            })
        };
        let sample_view =
            texture("viewport sample", self.color_format).create_view(&Default::default());
        let accum_view = texture("viewport sum", ACCUM_FORMAT).create_view(&Default::default());
        let group = |label, view: &wgpu::TextureView| {
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some(label),
                layout: &self.layout,
                entries: &[wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(view),
                }],
            })
        };
        RefineTarget {
            sample_group: group("viewport sample bind group", &sample_view),
            accum_group: group("viewport sum bind group", &accum_view),
            sample_view,
            accum_view,
        }
    }

    /// Adds the sample in `target.sample_view` to the mean as its `count`-th picture
    /// (1 = the mean becomes this picture).
    pub fn accumulate(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        target: &RefineTarget,
        count: u32,
    ) {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("accumulate pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &target.accum_view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: if count <= 1 {
                        wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT)
                    } else {
                        wgpu::LoadOp::Load
                    },
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            ..Default::default()
        });
        let weight = 1.0 / f64::from(count.max(1));
        pass.set_pipeline(&self.accumulate);
        pass.set_blend_constant(wgpu::Color {
            r: weight,
            g: weight,
            b: weight,
            a: weight,
        });
        pass.set_bind_group(0, &target.sample_group, &[]);
        pass.draw(0..3, 0..1);
    }

    /// Writes the mean into the output texture.
    pub fn present(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        target: &RefineTarget,
        output: &wgpu::TextureView,
    ) {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("present pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: output,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            ..Default::default()
        });
        pass.set_pipeline(&self.present);
        pass.set_bind_group(0, &target.accum_group, &[]);
        pass.draw(0..3, 0..1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_levels_have_keys_that_read_back() {
        for level in AntiAliasing::ALL {
            assert_eq!(AntiAliasing::from_key(level.key()), Some(level));
            assert_eq!(
                AntiAliasing::from_key(&level.key().to_uppercase()),
                Some(level)
            );
        }
        assert_eq!(AntiAliasing::from_key(" high "), Some(AntiAliasing::High));
        assert_eq!(AntiAliasing::from_key("taa"), None);
        assert_eq!(AntiAliasing::from_key(""), None);
        assert_eq!(AntiAliasing::Off.samples(), 0, "off adds nothing");
        assert!(AntiAliasing::Standard.samples() < AntiAliasing::High.samples());
        assert_eq!(AntiAliasing::default(), AntiAliasing::Standard);
    }

    #[test]
    fn the_first_sample_is_the_plain_frame_and_the_shifts_add_up_to_zero() {
        for level in [AntiAliasing::Standard, AntiAliasing::High] {
            let samples = level.samples();
            assert_eq!(jitter(samples, 0), [0.0, 0.0]);
            let mut sum = [0.0f64; 2];
            let mut seen = Vec::new();
            for index in 0..samples {
                let [x, y] = jitter(samples, index);
                // Inside the pixel, with the little room the centring takes.
                assert!(x.abs() <= 0.56 && y.abs() <= 0.56, "{index}: {x} {y}");
                sum[0] += f64::from(x);
                sum[1] += f64::from(y);
                seen.push((x.to_bits(), y.to_bits()));
            }
            assert!(sum[0].abs() < 1e-4 && sum[1].abs() < 1e-4, "{sum:?}");
            seen.sort_unstable();
            seen.dedup();
            assert_eq!(seen.len() as u32, samples, "no shift is used twice");
        }
        // Nothing to shift without refinement, and nothing outside the set.
        assert_eq!(jitter(0, 3), [0.0, 0.0]);
        assert_eq!(jitter(1, 0), [0.0, 0.0]);
        assert_eq!(jitter(16, 16), [0.0, 0.0]);
    }

    #[test]
    fn the_shifts_cover_the_pixel_evenly() {
        // Each quarter of the pixel gets about a quarter of the samples.
        for level in [AntiAliasing::Standard, AntiAliasing::High] {
            let samples = level.samples();
            let mut quarters = [0u32; 4];
            for index in 1..samples {
                let [x, y] = jitter(samples, index);
                quarters[usize::from(x > 0.0) + 2 * usize::from(y > 0.0)] += 1;
            }
            let expected = (samples - 1) as f32 / 4.0;
            for count in quarters {
                assert!(
                    (count as f32 - expected).abs() <= expected * 0.4 + 1.0,
                    "{level:?}: {quarters:?}"
                );
            }
        }
    }

    #[test]
    fn a_shifted_projection_moves_the_picture_by_that_many_pixels() {
        let view_proj = glam::camera::rh::proj::directx::perspective(0.8, 1.5, 0.1, 100.0)
            * glam::camera::rh::view::look_at_mat4(
                glam::Vec3::new(0.3, 0.2, 3.0),
                glam::Vec3::ZERO,
                glam::Vec3::Y,
            );
        let size = [600u32, 400];
        let to_pixels = |m: glam::Mat4, p: glam::Vec3| {
            let clip = m * p.extend(1.0);
            let ndc = clip.truncate() / clip.w;
            [
                (ndc.x * 0.5 + 0.5) * size[0] as f32,
                (0.5 - ndc.y * 0.5) * size[1] as f32,
                ndc.z,
            ]
        };
        let shifted = jittered(view_proj, [0.25, -0.4], size);
        for point in [
            glam::Vec3::ZERO,
            glam::Vec3::new(0.7, -0.4, 0.5),
            glam::Vec3::new(-1.0, 0.8, -2.0),
        ] {
            let before = to_pixels(view_proj, point);
            let after = to_pixels(shifted, point);
            assert!((after[0] - before[0] - 0.25).abs() < 1e-3, "{point}");
            assert!((after[1] - before[1] + 0.4).abs() < 1e-3, "{point}");
            assert!((after[2] - before[2]).abs() < 1e-6, "depth is untouched");
        }
        assert_eq!(jittered(view_proj, [0.0, 0.0], size), view_proj);
    }

    #[test]
    fn only_what_tints_an_opaque_mesh_is_part_of_its_key() {
        let selected = MeshParams::FLAG_SELECTED;
        let hovered = MeshParams::FLAG_HOVERED;
        assert_eq!(DrawKey::tint_of(0), 0);
        assert_eq!(DrawKey::tint_of(hovered), hovered);
        // The shader tints a selected mesh the same whether it is hovered or not.
        assert_eq!(
            DrawKey::tint_of(selected),
            DrawKey::tint_of(selected | hovered)
        );
        assert_ne!(DrawKey::tint_of(selected), DrawKey::tint_of(hovered));
    }

    #[test]
    fn the_state_refines_only_a_picture_it_knows() {
        let mut state = RefineState::default();
        assert_eq!(
            state.level,
            AntiAliasing::Off,
            "a renderer does not refine unasked"
        );
        state.level = AntiAliasing::Standard;
        assert!(!state.refining(), "nothing rendered yet");
        state.lit = Some(LitKey {
            target: 1,
            scene: 1,
            materials: 0,
            lines: 0,
            environment: 0,
            camera: vec![1, 2, 3],
            hair: Vec::new(),
            draws: vec![DrawKey::Opaque { tint: 0 }],
        });
        assert!(state.refining());
        state.samples = state.level.samples();
        assert!(!state.refining(), "enough samples");
        state.level = AntiAliasing::High;
        assert!(state.refining(), "a higher level wants more");
        state.level = AntiAliasing::Off;
        assert!(!state.refining());
        state.level = AntiAliasing::Standard;
        state.reset();
        assert!(!state.refining());
        assert_eq!(state.samples, 0);
    }

    #[test]
    fn the_extra_memory_is_twelve_bytes_per_pixel() {
        assert_eq!(RefinePass::memory([2260, 1400]), 2260 * 1400 * 12);
    }
}
