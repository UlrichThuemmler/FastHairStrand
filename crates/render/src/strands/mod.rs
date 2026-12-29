//! The strand renderer: draws the hair ribbons of `fhs_core` into textures.
//!
//! The same code produces the picture in the UV work area, the live maps for the 3D viewport
//! and the bake (`crate::bake`), so all three show the same hair (spec `BAKE-4`). Nothing here
//! knows egui or a window: the renderer takes a `wgpu::Device` and hands out texture views.
//!
//! ```no_run
//! use fhs_core::{DisplayChannel, GeometryCache, Project, Quality};
//! use fhs_render::strands::{HeadlessGpu, StrandRenderer, StrandScene, StrandView};
//!
//! let project = Project::load("samples/LongHair_A.fhs.json")?;
//! let gpu = HeadlessGpu::new()?;
//! let mut renderer = StrandRenderer::new(&gpu.device, &gpu.queue);
//! let mut cache = GeometryCache::new();
//! // A project has one or more material IDs, each a UV space of its own; 0 is the first.
//! let draws = cache.draw_list(&project, 0, Quality::Work);
//! // The whole document in a 1024 x 512 target; the editor passes its pan/zoom transform.
//! let view = StrandView::whole_document([1024, 512], DisplayChannel::Shaded);
//! let size = project.first_material().size();
//! renderer.render_view(&StrandScene::new(&draws, size), &view);
//! let output = renderer.view_output().expect("rendered above");
//! # let _ = output;
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```
//!
//! How a picture is made (`shaders/strand.wgsl`, `shaders/post.wgsl`):
//!
//! 1. **Geometry pass** with 4× MSAA into a float target: card by card, the card rectangle
//!    marks the stencil (the clip for its strands, exact for rotated and mirrored cards and
//!    antialiased), then the ribbons are drawn back to front ([`Occlusion`]).
//!    The target holds "value × coverage" and the coverage for the selected channel.
//! 2. **Reduce** (bake only): box filter of the supersampled image.
//! 3. **Ambient occlusion** (that channel only): computed from the depth image.
//! 4. **Present** (display targets only): the card background of the channel goes under the
//!    hair and the result is written as 8 bit.

pub mod gpu;
pub mod mapping;

use std::collections::HashMap;
use std::sync::Arc;

use bytemuck::{Pod, Zeroable};
use fhs_core::ribbon::VERTEX_STRIDE;
use fhs_core::{
    BoxFrame, DisplayChannel, GeometryCache, Material, Project, Quality, RibbonMesh, StrandDraw,
};
use wgpu::util::DeviceExt;

use crate::render::Output;
use gpu::{read_texture, Region};
pub use gpu::{GpuError, HeadlessGpu};
pub use mapping::DocMapping;

/// "Value × coverage" images. Float, so that thin coverage (1/64 with 4× supersampling) can be
/// divided out again without banding, and without sRGB encoding: the colour arithmetic runs
/// on encoded values like in the mockup.
const VALUE_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;
const MASK_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::R8Unorm;
const DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth24PlusStencil8;
/// What the UI shows. Not an sRGB format: the values are already encoded and the UI samples
/// native textures raw.
const DISPLAY_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
const MSAA_SAMPLES: u32 = 4;
/// GPU buffers of a strand are dropped when it was not drawn for this many render calls.
const KEEP_UNUSED_FOR: u64 = 8;
/// Geometry targets (MSAA colour, depth, resolve) kept for different sizes at once: the view,
/// the live maps and one more.
const MAX_GEOMETRY_TARGETS: usize = 3;

/// Ambient occlusion parameters (see `fs_ao` in `shaders/post.wgsl`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AoSettings {
    /// Radius of the neighbourhood in document units (short side of the texture = 1). Given
    /// in document units so that the viewport and a bake of any resolution agree.
    pub radius: f32,
    /// Difference of the depth value from which a neighbouring hair occludes fully.
    pub range: f32,
    /// Darkening when the whole neighbourhood lies higher.
    pub strength: f32,
    /// Darkest value the channel reaches.
    pub floor: f32,
}

impl Default for AoSettings {
    fn default() -> Self {
        Self {
            radius: 0.012,
            range: 0.3,
            strength: 0.9,
            floor: 0.1,
        }
    }
}

/// Which hair covers which where strands overlap.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Occlusion {
    /// Like the mockup: strands lie on top of each other in the order of the outliner, a
    /// later strand covers an earlier one completely. Inside a strand the hairs are sorted
    /// by their layer `z`.
    #[default]
    Layered,
    /// One depth test over all strands of a card: the hairs of overlapping strands mix by
    /// their layer `z`, whatever the order in the outliner.
    Depth,
}

/// Settings that are the same for the viewport and the bake.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StrandSettings {
    pub occlusion: Occlusion,
    /// Minimum hair width in output pixels, so that thin hair does not break up
    /// (the mockup uses 0.75 in the UV space as well).
    pub min_width_px: f32,
    /// `false`: DirectX normal maps (green points down the texture), the convention of the
    /// rest of the pipeline. `true`: OpenGL (green up).
    pub normal_green_up: bool,
    pub ao: AoSettings,
}

impl Default for StrandSettings {
    fn default() -> Self {
        Self {
            occlusion: Occlusion::default(),
            min_width_px: 0.75,
            normal_green_up: false,
            ao: AoSettings::default(),
        }
    }
}

/// What the UV work area shows in one frame.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StrandView {
    /// Size of the work area in pixels.
    pub size: [u32; 2],
    /// `[sx, sy, ox, oy]` with clip = UV · s + o: the same array as `UvOverlay::transform`
    /// (`UvOverlay::clip_transform` builds it from pan and zoom).
    pub transform: [f32; 4],
    pub channel: DisplayChannel,
}

impl StrandView {
    /// The whole document fills the target.
    pub fn whole_document(size: [u32; 2], channel: DisplayChannel) -> Self {
        Self {
            size,
            transform: [2.0, -2.0, -1.0, 1.0],
            channel,
        }
    }
}

/// What a render call draws.
#[derive(Debug, Clone, Copy)]
pub struct StrandScene<'a> {
    /// `GeometryCache::draw_list(&project, material, quality)`.
    pub draws: &'a [StrandDraw],
    /// The visible cards that have no visible strand. They are not part of the draw list
    /// but still show the background of the channel ([`empty_cards`] collects them).
    pub empty_cards: &'a [BoxFrame],
    /// `Material::size()` of the material ID that is drawn.
    pub doc_size: [f64; 2],
}

impl<'a> StrandScene<'a> {
    pub fn new(draws: &'a [StrandDraw], doc_size: [f64; 2]) -> Self {
        Self {
            draws,
            empty_cards: &[],
            doc_size,
        }
    }

    pub fn with_empty_cards(mut self, cards: &'a [BoxFrame]) -> Self {
        self.empty_cards = cards;
        self
    }
}

/// The frames of the visible cards of a material ID that do not appear in `draws`.
pub fn empty_cards(material: &Material, draws: &[StrandDraw]) -> Vec<BoxFrame> {
    material
        .cards
        .iter()
        .filter(|c| c.visible && !draws.iter().any(|d| d.card_id == c.id))
        .map(|c| c.frame())
        .collect()
}

/// Turns premultiplied 8 bit RGBA pixels (what [`StrandRenderer::read_document`] and
/// [`StrandRenderer::read_view`] return) into plain ones, as image files want them.
pub fn unpremultiply_rgba8(pixels: &mut [u8]) {
    for p in pixels.chunks_exact_mut(4) {
        let a = u32::from(p[3]);
        if a > 0 && a < 255 {
            for c in &mut p[..3] {
                *c = ((u32::from(*c) * 255 + a / 2) / a).min(255) as u8;
            }
        }
    }
}

/// What lies behind the hair in a document texture.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Background {
    /// Nothing: rgb = value × coverage, alpha = coverage (premultiplied). A shader divides
    /// by alpha to get the value.
    #[default]
    Transparent,
    /// The background colour of the channel inside the cards (`DisplayChannel::background`),
    /// transparent outside; the same picture as in the UV work area.
    Cards,
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct FrameUniform {
    clip: [f32; 4],
    params: [f32; 4],
    modes: [u32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct StrandUniform {
    matrix: [f32; 4],
    offset: [f32; 4],
    root: [f32; 4],
    tip: [f32; 4],
    vary: [f32; 4],
    pigment: [f32; 4],
    dye: [f32; 4],
}

impl StrandUniform {
    fn new(draw: &StrandDraw) -> Self {
        let m = draw.local_to_doc.to_f32();
        let c = draw.color.to_uniform();
        Self {
            matrix: [m[0], m[1], m[2], m[3]],
            offset: [m[4], m[5], 0.0, 0.0],
            root: [c[0], c[1], c[2], c[3]],
            tip: [c[4], c[5], c[6], c[7]],
            vary: [c[8], c[9], c[10], c[11]],
            pigment: [c[12], c[13], c[14], c[15]],
            dye: [c[16], c[17], c[18], c[19]],
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct PostUniform {
    background: [f32; 4],
    ao: [f32; 4],
    modes: [u32; 4],
}

/// The vertex layout of `fhs_core::ribbon::VERTEX_LAYOUT` for wgpu; the shader locations are
/// the positions in that list (a test keeps the two in step).
const RIBBON_ATTRIBUTES: [wgpu::VertexAttribute; 6] = [
    wgpu::VertexAttribute {
        format: wgpu::VertexFormat::Float32x2,
        offset: 0,
        shader_location: 0,
    },
    wgpu::VertexAttribute {
        format: wgpu::VertexFormat::Float32x2,
        offset: 8,
        shader_location: 1,
    },
    wgpu::VertexAttribute {
        format: wgpu::VertexFormat::Float32,
        offset: 16,
        shader_location: 2,
    },
    wgpu::VertexAttribute {
        format: wgpu::VertexFormat::Float32,
        offset: 20,
        shader_location: 3,
    },
    wgpu::VertexAttribute {
        format: wgpu::VertexFormat::Float32,
        offset: 24,
        shader_location: 4,
    },
    wgpu::VertexAttribute {
        format: wgpu::VertexFormat::Float32x4,
        offset: 28,
        shader_location: 5,
    },
];

const CARD_ATTRIBUTES: [wgpu::VertexAttribute; 1] = [wgpu::VertexAttribute {
    format: wgpu::VertexFormat::Float32x2,
    offset: 0,
    shader_location: 0,
}];

/// Counters of a [`StrandRenderer`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct RendererStats {
    /// Strands that currently have vertex buffers.
    pub strands: usize,
    /// Mesh uploads since the renderer was created.
    pub uploads: u64,
}

/// Number of the channel in the shader: its position in `DisplayChannel::ALL`.
fn channel_index(channel: DisplayChannel) -> u32 {
    DisplayChannel::ALL
        .iter()
        .position(|c| *c == channel)
        .unwrap_or(0) as u32
}

/// Vertex and index buffer of one strand plus its uniform (matrix and colour).
struct GpuStrand {
    /// The mesh the buffers were built from. Compared by pointer: the generation number
    /// alone would not tell two geometry caches apart.
    mesh: Arc<RibbonMesh>,
    vertices: wgpu::Buffer,
    indices: wgpu::Buffer,
    index_count: u32,
    uniform: wgpu::Buffer,
    bind_group: wgpu::BindGroup,
    last_used: u64,
}

type StrandKey = (String, u64);

/// The strands of one card in drawing order, and where its rectangle lies in the card
/// vertex buffer.
struct CardBatch {
    first_vertex: u32,
    strands: Vec<StrandKey>,
}

struct FloatTarget {
    size: [u32; 2],
    texture: wgpu::Texture,
    view: wgpu::TextureView,
}

impl FloatTarget {
    fn new(device: &wgpu::Device, label: &str, size: [u32; 2]) -> Self {
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some(label),
            size: extent(size),
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: VALUE_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = texture.create_view(&Default::default());
        Self {
            size,
            texture,
            view,
        }
    }
}

struct GeometryTargets {
    size: [u32; 2],
    msaa_value: wgpu::TextureView,
    msaa_mask: wgpu::TextureView,
    depth: wgpu::TextureView,
    value: FloatTarget,
    mask: wgpu::TextureView,
    last_used: u64,
}

impl GeometryTargets {
    fn new(device: &wgpu::Device, size: [u32; 2]) -> Self {
        let texture = |label, format, samples, usage| {
            device
                .create_texture(&wgpu::TextureDescriptor {
                    label: Some(label),
                    size: extent(size),
                    mip_level_count: 1,
                    sample_count: samples,
                    dimension: wgpu::TextureDimension::D2,
                    format,
                    usage,
                    view_formats: &[],
                })
                .create_view(&Default::default())
        };
        let attachment = wgpu::TextureUsages::RENDER_ATTACHMENT;
        Self {
            size,
            msaa_value: texture("strand msaa value", VALUE_FORMAT, MSAA_SAMPLES, attachment),
            msaa_mask: texture("strand msaa mask", MASK_FORMAT, MSAA_SAMPLES, attachment),
            depth: texture(
                "strand depth stencil",
                DEPTH_FORMAT,
                MSAA_SAMPLES,
                attachment,
            ),
            value: FloatTarget::new(device, "strand value", size),
            mask: texture(
                "strand card mask",
                MASK_FORMAT,
                1,
                attachment | wgpu::TextureUsages::TEXTURE_BINDING,
            ),
            last_used: 0,
        }
    }
}

struct DisplayTarget {
    size: [u32; 2],
    texture: wgpu::Texture,
    view: wgpu::TextureView,
    generation: u64,
}

fn extent(size: [u32; 2]) -> wgpu::Extent3d {
    wgpu::Extent3d {
        width: size[0],
        height: size[1],
        depth_or_array_layers: 1,
    }
}

/// Where the finished "value × coverage" image of a render call lies.
#[derive(Clone, Copy)]
enum Slot {
    Geometry(usize),
    Reduced,
    Ao,
}

/// One render call, encoded but not yet submitted.
struct Produced {
    encoder: wgpu::CommandEncoder,
    slot: Slot,
    geometry: usize,
}

/// Draws strands into textures. One instance per consumer that renders regularly (the UV
/// work area has one, a bake creates its own): each keeps vertex buffers and targets of its
/// own, so they do not evict each other's.
pub struct StrandRenderer {
    device: wgpu::Device,
    queue: wgpu::Queue,
    settings: StrandSettings,

    /// Ribbons without a depth test (painter's order, `Occlusion::Layered`).
    ribbon_layered_pipeline: wgpu::RenderPipeline,
    /// Ribbons depth-tested by their layer (`Occlusion::Depth`).
    ribbon_depth_pipeline: wgpu::RenderPipeline,
    card_pipeline: wgpu::RenderPipeline,
    reduce_pipeline: wgpu::RenderPipeline,
    ao_pipeline: wgpu::RenderPipeline,
    present_pipeline: wgpu::RenderPipeline,
    strand_layout: wgpu::BindGroupLayout,
    post_layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,

    frame_buffer: wgpu::Buffer,
    frame_bind_group: wgpu::BindGroup,
    reduce_buffer: wgpu::Buffer,
    ao_buffer: wgpu::Buffer,
    present_buffer: wgpu::Buffer,

    strands: HashMap<StrandKey, GpuStrand>,
    batches: Vec<CardBatch>,
    card_buffer: Option<wgpu::Buffer>,
    card_capacity: usize,
    /// Counts render calls; the age of buffers and targets is measured in it.
    tick: u64,
    uploads: u64,

    geometry: Vec<GeometryTargets>,
    reduced: Option<FloatTarget>,
    ao: Option<FloatTarget>,
    view: Option<DisplayTarget>,
    documents: HashMap<DisplayChannel, DisplayTarget>,
    next_generation: u64,

    /// Geometry for the `render_project_*` calls.
    cache: GeometryCache,
}

impl StrandRenderer {
    /// Creates pipelines and uniform buffers; no targets yet (they depend on the size).
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue) -> Self {
        let strand_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("strand shader"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/strand.wgsl").into()),
        });
        let post_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("strand post shader"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/post.wgsl").into()),
        });

        let uniform = |binding, visibility| wgpu::BindGroupLayoutEntry {
            binding,
            visibility,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Uniform,
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        };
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
        let frame_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("strand frame layout"),
            entries: &[uniform(0, wgpu::ShaderStages::VERTEX_FRAGMENT)],
        });
        let strand_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("strand layout"),
            entries: &[uniform(0, wgpu::ShaderStages::VERTEX_FRAGMENT)],
        });
        let post_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("strand post layout"),
            entries: &[
                uniform(0, wgpu::ShaderStages::FRAGMENT),
                texture(1),
                texture(2),
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });

        let ribbon_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("strand ribbon pipeline layout"),
            bind_group_layouts: &[Some(&frame_layout), Some(&strand_layout)],
            immediate_size: 0,
        });
        let card_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("strand card pipeline layout"),
            bind_group_layouts: &[Some(&frame_layout)],
            immediate_size: 0,
        });
        let post_pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("strand post pipeline layout"),
            bind_group_layouts: &[Some(&post_layout)],
            immediate_size: 0,
        });

        let multisample = wgpu::MultisampleState {
            count: MSAA_SAMPLES,
            ..Default::default()
        };
        let target = |format, write_mask| {
            Some(wgpu::ColorTargetState {
                format,
                blend: None,
                write_mask,
            })
        };
        // Ribbons only pass where the stencil carries the mark of their card.
        let inside_card = wgpu::StencilFaceState {
            compare: wgpu::CompareFunction::Equal,
            fail_op: wgpu::StencilOperation::Keep,
            depth_fail_op: wgpu::StencilOperation::Keep,
            pass_op: wgpu::StencilOperation::Keep,
        };
        // No culling anywhere: mirrored cards flip the winding of their triangles.
        let ribbon = |label, depth_compare| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&ribbon_layout),
                vertex: wgpu::VertexState {
                    module: &strand_shader,
                    entry_point: Some("vs_ribbon"),
                    buffers: &[Some(wgpu::VertexBufferLayout {
                        array_stride: VERTEX_STRIDE as u64,
                        step_mode: wgpu::VertexStepMode::Vertex,
                        attributes: &RIBBON_ATTRIBUTES,
                    })],
                    compilation_options: Default::default(),
                },
                fragment: Some(wgpu::FragmentState {
                    module: &strand_shader,
                    entry_point: Some("fs_ribbon"),
                    targets: &[
                        target(VALUE_FORMAT, wgpu::ColorWrites::ALL),
                        target(MASK_FORMAT, wgpu::ColorWrites::empty()),
                    ],
                    compilation_options: Default::default(),
                }),
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: DEPTH_FORMAT,
                    depth_write_enabled: Some(true),
                    depth_compare: Some(depth_compare),
                    stencil: wgpu::StencilState {
                        front: inside_card,
                        back: inside_card,
                        read_mask: 0xff,
                        write_mask: 0,
                    },
                    bias: Default::default(),
                }),
                multisample,
                multiview_mask: None,
                cache: None,
            })
        };
        // The hairs of a strand arrive sorted back to front, and the strands in the order of
        // the outliner: drawing everything in that order is the painter's algorithm of the
        // mockup, and MSAA blends the edges of later hair over earlier hair.
        let ribbon_layered_pipeline =
            ribbon("strand ribbon pipeline", wgpu::CompareFunction::Always);
        // Larger z is in front. "Equal" passes too, so that of two hairs on the same layer
        // the one drawn later wins.
        let ribbon_depth_pipeline = ribbon(
            "strand ribbon pipeline (depth)",
            wgpu::CompareFunction::GreaterEqual,
        );
        // The card rectangle writes its stencil reference (1 = mark, 0 = take back), resets
        // the depth and writes the card mask; it never touches the value target.
        let mark_card = wgpu::StencilFaceState {
            compare: wgpu::CompareFunction::Always,
            fail_op: wgpu::StencilOperation::Keep,
            depth_fail_op: wgpu::StencilOperation::Keep,
            pass_op: wgpu::StencilOperation::Replace,
        };
        let card_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("strand card pipeline"),
            layout: Some(&card_layout),
            vertex: wgpu::VertexState {
                module: &strand_shader,
                entry_point: Some("vs_card"),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: 8,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &CARD_ATTRIBUTES,
                })],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &strand_shader,
                entry_point: Some("fs_card"),
                targets: &[
                    target(VALUE_FORMAT, wgpu::ColorWrites::empty()),
                    target(MASK_FORMAT, wgpu::ColorWrites::ALL),
                ],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: Some(wgpu::DepthStencilState {
                format: DEPTH_FORMAT,
                depth_write_enabled: Some(true),
                depth_compare: Some(wgpu::CompareFunction::Always),
                stencil: wgpu::StencilState {
                    front: mark_card,
                    back: mark_card,
                    read_mask: 0xff,
                    write_mask: 0xff,
                },
                bias: Default::default(),
            }),
            multisample,
            multiview_mask: None,
            cache: None,
        });

        let post = |label, entry, format| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&post_pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &post_shader,
                    entry_point: Some("vs_fullscreen"),
                    buffers: &[],
                    compilation_options: Default::default(),
                },
                fragment: Some(wgpu::FragmentState {
                    module: &post_shader,
                    entry_point: Some(entry),
                    targets: &[target(format, wgpu::ColorWrites::ALL)],
                    compilation_options: Default::default(),
                }),
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: None,
                multisample: Default::default(),
                multiview_mask: None,
                cache: None,
            })
        };
        let reduce_pipeline = post("strand reduce pipeline", "fs_reduce", VALUE_FORMAT);
        let ao_pipeline = post("strand ao pipeline", "fs_ao", VALUE_FORMAT);
        let present_pipeline = post("strand present pipeline", "fs_present", DISPLAY_FORMAT);

        let uniform_buffer = |label, size| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        };
        let frame_buffer = uniform_buffer(
            "strand frame uniform",
            std::mem::size_of::<FrameUniform>() as u64,
        );
        let frame_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("strand frame bind group"),
            layout: &frame_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: frame_buffer.as_entire_binding(),
            }],
        });
        let post_size = std::mem::size_of::<PostUniform>() as u64;
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("strand linear sampler"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });

        Self {
            device: device.clone(),
            queue: queue.clone(),
            settings: StrandSettings::default(),
            ribbon_layered_pipeline,
            ribbon_depth_pipeline,
            card_pipeline,
            reduce_pipeline,
            ao_pipeline,
            present_pipeline,
            strand_layout,
            post_layout,
            sampler,
            frame_buffer,
            frame_bind_group,
            reduce_buffer: uniform_buffer("strand reduce uniform", post_size),
            ao_buffer: uniform_buffer("strand ao uniform", post_size),
            present_buffer: uniform_buffer("strand present uniform", post_size),
            strands: HashMap::new(),
            batches: Vec::new(),
            card_buffer: None,
            card_capacity: 0,
            tick: 0,
            uploads: 0,
            geometry: Vec::new(),
            reduced: None,
            ao: None,
            view: None,
            documents: HashMap::new(),
            next_generation: 0,
            cache: GeometryCache::new(),
        }
    }

    pub fn device(&self) -> &wgpu::Device {
        &self.device
    }

    pub fn queue(&self) -> &wgpu::Queue {
        &self.queue
    }

    pub fn settings(&self) -> &StrandSettings {
        &self.settings
    }

    pub fn set_settings(&mut self, settings: StrandSettings) {
        self.settings = settings;
    }

    /// Draws the strands into the view target of the UV work area; the picture is then
    /// available from [`Self::view_output`]. Inside the cards the hair lies on the background
    /// of the channel (`DisplayChannel::background`, none for Shaded and Albedo), everything
    /// else is transparent. The alpha is premultiplied, as the UI expects.
    pub fn render_view(&mut self, scene: &StrandScene, view: &StrandView) {
        let size = self.clamp_size(view.size);
        let mapping = DocMapping::from_uv_transform(view.transform, scene.doc_size);
        self.prepare(scene);
        let produced = self.produce(mapping, size, 1, view.channel);
        if !matches!(&self.view, Some(t) if t.size == size) {
            self.view = Some(self.display_target("strand view", size));
        }
        let Some(target) = &self.view else { return };
        self.present(produced, &target.view, view.channel, Background::Cards);
    }

    /// [`Self::render_view`] straight from a project, with the geometry cache of the
    /// renderer: the material ID with the index `material` (nothing is drawn if it does not
    /// exist). Returns how many strands had to be generated anew.
    pub fn render_project_view(
        &mut self,
        project: &Project,
        material: usize,
        quality: Quality,
        view: &StrandView,
    ) -> usize {
        let Some(set) = project.materials.get(material) else {
            return 0;
        };
        let draws = self.cache.draw_list(project, material, quality);
        let rebuilt = self.cache.last_rebuilt();
        let empty = empty_cards(set, &draws);
        let scene = StrandScene::new(&draws, set.size()).with_empty_cards(&empty);
        self.render_view(&scene, view);
        rebuilt
    }

    /// The picture of the last [`Self::render_view`]. A new `generation` means a new texture
    /// (the size changed): register it anew.
    pub fn view_output(&self) -> Option<Output<'_>> {
        self.view.as_ref().map(output)
    }

    /// Draws the whole document into the texture of `channel` in a fixed size (the live maps
    /// of the 3D viewport). One texture per channel is kept; it is available from
    /// [`Self::document_output`] and [`Self::document_texture`].
    pub fn render_document(
        &mut self,
        scene: &StrandScene,
        channel: DisplayChannel,
        size: [u32; 2],
        background: Background,
    ) {
        let size = self.clamp_size(size);
        self.prepare(scene);
        let mapping = DocMapping::whole_document(scene.doc_size);
        let produced = self.produce(mapping, size, 1, channel);
        if !matches!(self.documents.get(&channel), Some(t) if t.size == size) {
            let target = self.display_target("strand document", size);
            self.documents.insert(channel, target);
        }
        let Some(target) = self.documents.get(&channel) else {
            return;
        };
        self.present(produced, &target.view, channel, background);
    }

    /// [`Self::render_document`] straight from a project: the material ID with the index
    /// `material`. `long_side` is the resolution of the long side in pixels, the aspect
    /// comes from the layout of the material ID.
    pub fn render_project_document(
        &mut self,
        project: &Project,
        material: usize,
        quality: Quality,
        channel: DisplayChannel,
        long_side: u32,
        background: Background,
    ) {
        let Some(set) = project.materials.get(material) else {
            return;
        };
        let draws = self.cache.draw_list(project, material, quality);
        let size = set.texture_size(long_side.max(1));
        let empty = empty_cards(set, &draws);
        let scene = StrandScene::new(&draws, set.size()).with_empty_cards(&empty);
        self.render_document(&scene, channel, size, background);
    }

    /// The document texture of a channel as rendered last.
    pub fn document_output(&self, channel: DisplayChannel) -> Option<Output<'_>> {
        self.documents.get(&channel).map(output)
    }

    /// The texture behind [`Self::document_output`] (`Rgba8Unorm`, usable as a binding and as
    /// a copy source).
    pub fn document_texture(&self, channel: DisplayChannel) -> Option<&wgpu::Texture> {
        self.documents.get(&channel).map(|t| &t.texture)
    }

    /// Reads the document texture of a channel back as 8 bit RGBA rows, exactly as it lies
    /// on the GPU (premultiplied). Blocks until the GPU is done: for the headless preview and
    /// for tests, not for the UI thread.
    pub fn read_document(&self, channel: DisplayChannel) -> Result<(Vec<u8>, [u32; 2]), GpuError> {
        let target = self
            .documents
            .get(&channel)
            .ok_or_else(|| GpuError::Readback("the channel was not rendered".into()))?;
        let region = Region {
            x: 0,
            y: 0,
            width: target.size[0],
            height: target.size[1],
        };
        let bytes = read_texture(&self.device, &self.queue, &target.texture, region, 4)?;
        Ok((bytes, target.size))
    }

    /// Reads the view target back, like [`Self::read_document`]. For tests and the headless
    /// preview of a part of the document.
    pub fn read_view(&self) -> Result<(Vec<u8>, [u32; 2]), GpuError> {
        let target = self
            .view
            .as_ref()
            .ok_or_else(|| GpuError::Readback("no view was rendered".into()))?;
        let region = Region {
            x: 0,
            y: 0,
            width: target.size[0],
            height: target.size[1],
        };
        let bytes = read_texture(&self.device, &self.queue, &target.texture, region, 4)?;
        Ok((bytes, target.size))
    }

    /// How many strands have buffers on the GPU and how often a mesh was uploaded so far.
    /// Moving, rotating and recolouring must not raise `uploads`.
    pub fn stats(&self) -> RendererStats {
        RendererStats {
            strands: self.strands.len(),
            uploads: self.uploads,
        }
    }

    /// Forgets the document textures (frees their memory when the 3D viewport is closed).
    pub fn clear_documents(&mut self) {
        self.documents.clear();
    }

    /// Renders a rectangle of the document image and reads it back: the building block of
    /// the bake. `mapping` places the document in a target of `size` output pixels; the pass
    /// renders `supersampling` times as large and averages down. Returned is `region` of
    /// the output as RGBA `f32` rows holding value × coverage and coverage.
    ///
    /// Blocks until the GPU is done.
    pub(crate) fn render_region(
        &mut self,
        scene: &StrandScene,
        mapping: DocMapping,
        size: [u32; 2],
        supersampling: u32,
        channel: DisplayChannel,
        region: Region,
    ) -> Result<Vec<f32>, GpuError> {
        self.prepare(scene);
        let produced = self.produce(mapping, size, supersampling.max(1), channel);
        let slot = produced.slot;
        self.queue.submit(Some(produced.encoder.finish()));
        let texture = match slot {
            Slot::Geometry(index) => &self.geometry[index].value.texture,
            Slot::Reduced => match &self.reduced {
                Some(t) => &t.texture,
                None => return Err(GpuError::Readback("no reduced target".into())),
            },
            Slot::Ao => match &self.ao {
                Some(t) => &t.texture,
                None => return Err(GpuError::Readback("no ambient occlusion target".into())),
            },
        };
        let bytes = read_texture(&self.device, &self.queue, texture, region, 8)?;
        let halves: &[half::f16] = bytemuck::try_cast_slice(&bytes)
            .map_err(|e| GpuError::Readback(format!("unexpected readback layout: {e}")))?;
        Ok(halves.iter().map(|h| h.to_f32()).collect())
    }

    /// Largest render target edge of the device.
    pub(crate) fn max_target_size(&self) -> u32 {
        self.device.limits().max_texture_dimension_2d
    }

    fn clamp_size(&self, size: [u32; 2]) -> [u32; 2] {
        let max = self.max_target_size();
        [size[0].clamp(1, max), size[1].clamp(1, max)]
    }

    fn display_target(&mut self, label: &str, size: [u32; 2]) -> DisplayTarget {
        let texture = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some(label),
            size: extent(size),
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: DISPLAY_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        self.next_generation += 1;
        DisplayTarget {
            size,
            view: texture.create_view(&Default::default()),
            texture,
            generation: self.next_generation,
        }
    }

    /// Uploads what changed and sorts the draws into cards.
    ///
    /// Vertex and index buffers are kept as long as the mesh of a strand stays the same
    /// (`StrandDraw::generation`); moving, rotating and recolouring only rewrites the small
    /// uniform. Strands that are not drawn for a while lose their buffers.
    fn prepare(&mut self, scene: &StrandScene) {
        self.tick += 1;
        self.batches.clear();
        let mut quads: Vec<[f32; 2]> = Vec::new();
        let mut current_card: Option<&str> = None;
        let mut add_card = |batches: &mut Vec<CardBatch>, frame: &BoxFrame| {
            let c = frame.corners().map(|p| [p[0] as f32, p[1] as f32]);
            batches.push(CardBatch {
                first_vertex: quads.len() as u32,
                strands: Vec::new(),
            });
            quads.extend_from_slice(&[c[0], c[1], c[2], c[0], c[2], c[3]]);
        };

        // Cards without hair only contribute their rectangle (the card mask).
        for frame in scene.empty_cards {
            add_card(&mut self.batches, frame);
        }
        for draw in scene.draws {
            if current_card != Some(draw.card_id.as_str()) {
                current_card = Some(draw.card_id.as_str());
                add_card(&mut self.batches, &draw.clip);
            }
            if draw.mesh.indices.is_empty() || draw.mesh.vertices.is_empty() {
                continue;
            }
            let key: StrandKey = (draw.strand_id.clone(), draw.generation);
            let uniform = StrandUniform::new(draw);
            let fresh =
                matches!(self.strands.get(&key), Some(s) if Arc::ptr_eq(&s.mesh, &draw.mesh));
            if fresh {
                if let Some(strand) = self.strands.get_mut(&key) {
                    strand.last_used = self.tick;
                    self.queue
                        .write_buffer(&strand.uniform, 0, bytemuck::bytes_of(&uniform));
                }
            } else {
                let strand = self.upload(draw, &uniform);
                self.uploads += 1;
                self.strands.insert(key.clone(), strand);
            }
            if let Some(batch) = self.batches.last_mut() {
                batch.strands.push(key);
            }
        }

        let tick = self.tick;
        self.strands
            .retain(|_, s| tick - s.last_used <= KEEP_UNUSED_FOR);

        if !quads.is_empty() {
            if quads.len() > self.card_capacity {
                self.card_capacity = quads.len().next_power_of_two().max(64);
                self.card_buffer = Some(self.device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("strand card rectangles"),
                    size: (self.card_capacity * 8) as u64,
                    usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                }));
            }
            if let Some(buffer) = &self.card_buffer {
                self.queue
                    .write_buffer(buffer, 0, bytemuck::cast_slice(&quads));
            }
        }
    }

    fn upload(&self, draw: &StrandDraw, uniform: &StrandUniform) -> GpuStrand {
        let vertices = self
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("strand vertices"),
                contents: bytemuck::cast_slice(&draw.mesh.vertices),
                usage: wgpu::BufferUsages::VERTEX,
            });
        let indices = self
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("strand indices"),
                contents: bytemuck::cast_slice(&draw.mesh.indices),
                usage: wgpu::BufferUsages::INDEX,
            });
        let uniform = self
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("strand uniform"),
                contents: bytemuck::bytes_of(uniform),
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            });
        let bind_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("strand bind group"),
            layout: &self.strand_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: uniform.as_entire_binding(),
            }],
        });
        GpuStrand {
            mesh: Arc::clone(&draw.mesh),
            vertices,
            indices,
            index_count: draw.mesh.indices.len() as u32,
            uniform,
            bind_group,
            last_used: self.tick,
        }
    }

    /// Index of the geometry targets of the given size, created if needed.
    fn geometry_targets(&mut self, size: [u32; 2]) -> usize {
        let index = match self.geometry.iter().position(|t| t.size == size) {
            Some(index) => index,
            None => {
                if self.geometry.len() >= MAX_GEOMETRY_TARGETS {
                    // Drop the one that was not used for the longest time.
                    if let Some(oldest) = self
                        .geometry
                        .iter()
                        .enumerate()
                        .min_by_key(|(_, t)| t.last_used)
                        .map(|(i, _)| i)
                    {
                        self.geometry.swap_remove(oldest);
                    }
                }
                self.geometry.push(GeometryTargets::new(&self.device, size));
                self.geometry.len() - 1
            }
        };
        self.geometry[index].last_used = self.tick;
        index
    }

    /// Encodes the passes that end in the "value × coverage" image of `channel`:
    /// geometry, then the reduction of the supersampled image, then ambient occlusion.
    /// `size` is the output size; the geometry pass renders `supersampling` times as large.
    fn produce(
        &mut self,
        mapping: DocMapping,
        size: [u32; 2],
        supersampling: u32,
        channel: DisplayChannel,
    ) -> Produced {
        let render_size = [size[0] * supersampling, size[1] * supersampling];
        let geometry = self.geometry_targets(render_size);
        if supersampling > 1 && !matches!(&self.reduced, Some(t) if t.size == size) {
            self.reduced = Some(FloatTarget::new(&self.device, "strand reduced", size));
        }
        let is_ao = channel == DisplayChannel::Ao;
        if is_ao && !matches!(&self.ao, Some(t) if t.size == size) {
            self.ao = Some(FloatTarget::new(&self.device, "strand ao", size));
        }

        // Ambient occlusion is derived from the depth image.
        let drawn = if is_ao {
            DisplayChannel::Depth
        } else {
            channel
        };
        let pixels_per_unit = mapping.pixels_per_unit(size);
        self.queue.write_buffer(
            &self.frame_buffer,
            0,
            bytemuck::bytes_of(&FrameUniform {
                clip: [
                    mapping.scale[0],
                    mapping.scale[1],
                    mapping.offset[0],
                    mapping.offset[1],
                ],
                params: [
                    self.settings.min_width_px.max(0.0) / pixels_per_unit,
                    if self.settings.normal_green_up {
                        1.0
                    } else {
                        0.0
                    },
                    0.0,
                    0.0,
                ],
                modes: [channel_index(drawn), 0, 0, 0],
            }),
        );

        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("strand encoder"),
            });
        let targets = &self.geometry[geometry];
        self.draw_geometry(&mut encoder, targets);

        let mut slot = Slot::Geometry(geometry);
        let mut source = &targets.value.view;
        if supersampling > 1 {
            if let Some(reduced) = &self.reduced {
                self.queue.write_buffer(
                    &self.reduce_buffer,
                    0,
                    bytemuck::bytes_of(&PostUniform {
                        background: [0.0; 4],
                        ao: [0.0; 4],
                        modes: [supersampling, 0, 0, 0],
                    }),
                );
                self.post_pass(
                    &mut encoder,
                    &self.reduce_pipeline,
                    &self.reduce_buffer,
                    source,
                    source,
                    &reduced.view,
                );
                source = &reduced.view;
                slot = Slot::Reduced;
            }
        }
        if is_ao {
            if let Some(ao) = &self.ao {
                let s = self.settings.ao;
                self.queue.write_buffer(
                    &self.ao_buffer,
                    0,
                    bytemuck::bytes_of(&PostUniform {
                        background: [0.0; 4],
                        ao: [
                            (s.radius * pixels_per_unit).max(1.0),
                            s.range.max(1e-4),
                            s.strength,
                            s.floor,
                        ],
                        modes: [0; 4],
                    }),
                );
                self.post_pass(
                    &mut encoder,
                    &self.ao_pipeline,
                    &self.ao_buffer,
                    source,
                    source,
                    &ao.view,
                );
                slot = Slot::Ao;
            }
        }
        Produced {
            encoder,
            slot,
            geometry,
        }
    }

    fn draw_geometry(&self, encoder: &mut wgpu::CommandEncoder, targets: &GeometryTargets) {
        let clear = wgpu::Operations {
            load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
            store: wgpu::StoreOp::Discard,
        };
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("strand geometry pass"),
            color_attachments: &[
                Some(wgpu::RenderPassColorAttachment {
                    view: &targets.msaa_value,
                    depth_slice: None,
                    resolve_target: Some(&targets.value.view),
                    ops: clear,
                }),
                Some(wgpu::RenderPassColorAttachment {
                    view: &targets.msaa_mask,
                    depth_slice: None,
                    resolve_target: Some(&targets.mask),
                    ops: clear,
                }),
            ],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &targets.depth,
                depth_ops: Some(wgpu::Operations {
                    load: wgpu::LoadOp::Clear(0.0),
                    store: wgpu::StoreOp::Discard,
                }),
                stencil_ops: Some(wgpu::Operations {
                    load: wgpu::LoadOp::Clear(0),
                    store: wgpu::StoreOp::Discard,
                }),
            }),
            ..Default::default()
        });
        let Some(cards) = &self.card_buffer else {
            return;
        };
        pass.set_bind_group(0, &self.frame_bind_group, &[]);
        for batch in &self.batches {
            let quad = batch.first_vertex..batch.first_vertex + 6;
            pass.set_pipeline(&self.card_pipeline);
            pass.set_vertex_buffer(0, cards.slice(..));
            pass.set_stencil_reference(1);
            pass.draw(quad.clone(), 0..1);

            pass.set_pipeline(match self.settings.occlusion {
                Occlusion::Layered => &self.ribbon_layered_pipeline,
                Occlusion::Depth => &self.ribbon_depth_pipeline,
            });
            for key in &batch.strands {
                let Some(strand) = self.strands.get(key) else {
                    continue;
                };
                pass.set_bind_group(1, &strand.bind_group, &[]);
                pass.set_vertex_buffer(0, strand.vertices.slice(..));
                pass.set_index_buffer(strand.indices.slice(..), wgpu::IndexFormat::Uint32);
                pass.draw_indexed(0..strand.index_count, 0, 0..1);
            }

            // Take the mark back, so that the strands of the next card cannot draw here.
            pass.set_pipeline(&self.card_pipeline);
            pass.set_vertex_buffer(0, cards.slice(..));
            pass.set_stencil_reference(0);
            pass.draw(quad, 0..1);
        }
    }

    fn post_pass(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        pipeline: &wgpu::RenderPipeline,
        uniform: &wgpu::Buffer,
        source: &wgpu::TextureView,
        mask: &wgpu::TextureView,
        target: &wgpu::TextureView,
    ) {
        let bind_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("strand post bind group"),
            layout: &self.post_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: uniform.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(source),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(mask),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::Sampler(&self.sampler),
                },
            ],
        });
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("strand post pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target,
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
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, &bind_group, &[]);
        pass.draw(0..3, 0..1);
    }

    /// Writes the produced image into a display target and submits everything.
    fn present(
        &self,
        produced: Produced,
        target: &wgpu::TextureView,
        channel: DisplayChannel,
        background: Background,
    ) {
        let Produced {
            mut encoder,
            slot,
            geometry,
        } = produced;
        let color = match background {
            Background::Cards => channel.background(),
            Background::Transparent => None,
        };
        let background = match color {
            Some([r, g, b]) => [
                f32::from(r) / 255.0,
                f32::from(g) / 255.0,
                f32::from(b) / 255.0,
                1.0,
            ],
            None => [0.0; 4],
        };
        self.queue.write_buffer(
            &self.present_buffer,
            0,
            bytemuck::bytes_of(&PostUniform {
                background,
                ao: [0.0; 4],
                modes: [0; 4],
            }),
        );
        let targets = &self.geometry[geometry];
        let source = match slot {
            Slot::Geometry(_) => Some(&targets.value.view),
            Slot::Reduced => self.reduced.as_ref().map(|t| &t.view),
            Slot::Ao => self.ao.as_ref().map(|t| &t.view),
        };
        if let Some(source) = source {
            self.post_pass(
                &mut encoder,
                &self.present_pipeline,
                &self.present_buffer,
                source,
                &targets.mask,
                target,
            );
        }
        self.queue.submit(Some(encoder.finish()));
    }
}

fn output(target: &DisplayTarget) -> Output<'_> {
    Output {
        view: &target.view,
        size: target.size,
        generation: target.generation,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use fhs_core::ribbon::{FLOATS_PER_VERTEX, VERTEX_LAYOUT};

    #[test]
    fn vertex_attributes_follow_the_core_layout() {
        // The shader reads the attributes by position in this list.
        let names = ["position", "normal", "t", "side", "width", "spline"];
        assert_eq!(VERTEX_LAYOUT.len(), RIBBON_ATTRIBUTES.len());
        for (i, (core, gpu)) in VERTEX_LAYOUT.iter().zip(&RIBBON_ATTRIBUTES).enumerate() {
            assert_eq!(core.name, names[i]);
            assert_eq!(gpu.shader_location, i as u32);
            assert_eq!(gpu.offset, (core.offset * 4) as u64, "{}", core.name);
            assert_eq!(
                gpu.format.size(),
                (core.components * 4) as u64,
                "{}",
                core.name
            );
        }
        assert_eq!(VERTEX_STRIDE, FLOATS_PER_VERTEX * 4);
    }

    #[test]
    fn channel_numbers_match_the_shader() {
        // `strand.wgsl` switches on these numbers.
        let expected = [
            (DisplayChannel::Shaded, 0),
            (DisplayChannel::Albedo, 1),
            (DisplayChannel::Alpha, 2),
            (DisplayChannel::Spec, 3),
            (DisplayChannel::Depth, 4),
            (DisplayChannel::Normal, 5),
            (DisplayChannel::Direction, 6),
            (DisplayChannel::RootTip, 7),
            (DisplayChannel::Id, 8),
            (DisplayChannel::Ao, 9),
        ];
        for (channel, number) in expected {
            assert_eq!(channel_index(channel), number, "{channel:?}");
        }
    }

    #[test]
    fn premultiplied_pixels_become_plain_ones() {
        let mut pixels = [
            100, 50, 25, 128, 7, 7, 7, 0, 200, 100, 50, 255, 255, 255, 255, 1,
        ];
        unpremultiply_rgba8(&mut pixels);
        assert_eq!(&pixels[..4], &[199, 100, 50, 128]);
        assert_eq!(&pixels[4..8], &[7, 7, 7, 0], "nothing to divide by");
        assert_eq!(&pixels[8..12], &[200, 100, 50, 255]);
        assert_eq!(&pixels[12..], &[255, 255, 255, 1], "clamped");
    }

    #[test]
    fn uniform_sizes_match_the_shader_structs() {
        assert_eq!(std::mem::size_of::<FrameUniform>(), 48);
        assert_eq!(std::mem::size_of::<StrandUniform>(), 112);
        assert_eq!(std::mem::size_of::<PostUniform>(), 48);
    }
}
