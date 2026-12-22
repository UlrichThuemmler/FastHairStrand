//! The hair maps of the 3D viewport, rendered live from the project (spec `3D-7`).
//!
//! [`LiveMaps`] owns a [`StrandRenderer`] and turns its document textures into three packed
//! textures with full mip chains, one such set **per material ID that a hair mesh shows**
//! (`MAT-6`):
//!
//! | texture | format | content (all premultiplied by the coverage) |
//! |---|---|---|
//! | [`HairMap::Color`] | `Rgba8UnormSrgb` | rgb = albedo (linear), a = coverage: the alpha map |
//! | [`HairMap::Data`] | `Rgba8Unorm` | r = depth, g = root-tip, b = id, a = specular |
//! | [`HairMap::Flow`] | `Rgba8Unorm` | rg = direction (encoded like the Direction channel), a = coverage |
//!
//! Three textures instead of seven keep the hair shader at three anisotropic samples and the
//! memory at a third. The coverage is the same in every channel (the same geometry is drawn),
//! so one alpha serves all.
//!
//! An update is spread over several calls of [`LiveMaps::update`], by default one source
//! channel per call, so that a frame of the viewport never waits for six strand passes. The
//! work goes into a second set of textures; when the mips are built the sets are swapped, so
//! the hair pass never sees maps of two different project states. A cycle renders a copy of
//! the project taken at its start: while the user drags a slider, each cycle shows one
//! consistent state and the next one starts right after.
//!
//! A cycle renders one material ID. Which one needs it is decided by comparing the material
//! ID as it is now with the copy its visible maps were rendered from: an edit in one UV
//! space re-renders that one only, and a change that touches no material ID at all (a hair
//! shader control, a mesh moved to another group) renders nothing. Material IDs no slot
//! shows have no maps; their memory is freed as soon as the last slot lets go of them. The
//! spare set of textures a cycle swaps with is kept only for the material ID rendered last.

use std::collections::HashMap;

use fhs_core::{DisplayChannel, Material, Project, Quality};

use super::mips::{mip_level_count, MipChain, MipGenerator};
use crate::strands::gpu::{read_texture_level, Region};
use crate::strands::{Background, GpuError, StrandRenderer, StrandSettings};

/// Resolution of the long side of the maps unless the settings say otherwise.
pub const DEFAULT_LONG_SIDE: u32 = 2048;
/// Smaller maps make no sense for hair; also keeps degenerate settings harmless.
pub const MIN_LONG_SIDE: u32 = 64;

const COLOR_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8UnormSrgb;
const VALUE_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

/// How the live maps are rendered.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LiveMapSettings {
    /// Resolution of the long side in pixels; the short side follows from the document.
    /// Clamped to [`MIN_LONG_SIDE`] and the texture limit of the device.
    pub long_side: u32,
    /// Share of the splines and segment count. `Render` shows what a bake would show.
    pub quality: Quality,
    /// How many of the six source channels one [`LiveMaps::update`] renders. 1 costs the
    /// least per frame and takes six frames per update; 6 does everything at once.
    pub channels_per_update: u32,
    /// The same settings as the UV work area and the bake use (occlusion, minimum width),
    /// so the hair in 3D is the hair of the texture.
    pub strands: StrandSettings,
}

impl Default for LiveMapSettings {
    fn default() -> Self {
        Self {
            long_side: DEFAULT_LONG_SIDE,
            quality: Quality::Render,
            channels_per_update: 1,
            strands: StrandSettings::default(),
        }
    }
}

/// One of the three packed textures.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum HairMap {
    Color,
    Data,
    Flow,
}

/// Where a source channel goes.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Slot {
    Color,
    /// Component of the data texture: 0 = r … 3 = a.
    Data(usize),
    Flow,
}

/// The source channels in the order a cycle renders them. The alpha channel of the project
/// is not rendered on its own: it is the coverage that every channel carries in its alpha.
const STEPS: [(DisplayChannel, Slot); 6] = [
    (DisplayChannel::Albedo, Slot::Color),
    (DisplayChannel::Depth, Slot::Data(0)),
    (DisplayChannel::RootTip, Slot::Data(1)),
    (DisplayChannel::Id, Slot::Data(2)),
    (DisplayChannel::Spec, Slot::Data(3)),
    (DisplayChannel::Direction, Slot::Flow),
];

/// Number of calls of [`LiveMaps::update`] one cycle takes with `channels_per_update = 1`.
pub const STEPS_PER_CYCLE: usize = STEPS.len();

struct MapTexture {
    texture: wgpu::Texture,
    /// All mip levels, for sampling.
    view: wgpu::TextureView,
    chain: MipChain,
}

/// One complete set of maps.
pub(crate) struct MapSet {
    /// Unique per created set; the hair pass keys its bind groups on it.
    pub(crate) id: u64,
    pub(crate) size: [u32; 2],
    color: MapTexture,
    data: MapTexture,
    flow: MapTexture,
}

impl MapSet {
    fn new(device: &wgpu::Device, mips: &MipGenerator, id: u64, size: [u32; 2]) -> Self {
        let texture = |label, format| {
            let texture = device.create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d {
                    width: size[0],
                    height: size[1],
                    depth_or_array_layers: 1,
                },
                mip_level_count: mip_level_count(size),
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::TEXTURE_BINDING
                    | wgpu::TextureUsages::COPY_SRC,
                view_formats: &[],
            });
            MapTexture {
                view: texture.create_view(&Default::default()),
                chain: mips.chain(device, &texture),
                texture,
            }
        };
        Self {
            id,
            size,
            color: texture("hair map color", COLOR_FORMAT),
            data: texture("hair map data", VALUE_FORMAT),
            flow: texture("hair map flow", VALUE_FORMAT),
        }
    }

    fn map(&self, map: HairMap) -> &MapTexture {
        match map {
            HairMap::Color => &self.color,
            HairMap::Data => &self.data,
            HairMap::Flow => &self.flow,
        }
    }

    /// The views the hair pass binds: colour, data, flow.
    pub(crate) fn views(&self) -> [&wgpu::TextureView; 3] {
        [&self.color.view, &self.data.view, &self.flow.view]
    }
}

/// Everything besides the material ID itself that changes the picture of its maps.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Key {
    /// Raised by [`LiveMaps::invalidate`].
    epoch: u64,
    long_side: u32,
    quality: Quality,
    strands: StrandSettings,
}

/// The maps of one material ID.
#[derive(Default)]
struct Entry {
    sets: [Option<MapSet>; 2],
    /// Index of the set the hair pass shows.
    front: Option<usize>,
    /// The settings the front set was rendered with …
    shown: Option<Key>,
    /// … and the material ID it was rendered from.
    content: Option<Material>,
}

impl Entry {
    fn front(&self) -> Option<&MapSet> {
        self.sets[self.front?].as_ref()
    }

    fn shows(&self, material: &Material, key: Key) -> bool {
        self.shown == Some(key) && self.content.as_ref() == Some(material)
    }
}

/// An update in progress.
struct Job {
    /// The project as it was when the cycle started.
    project: Project,
    /// Index (in `project`) and id of the material ID that is rendered.
    material: usize,
    id: String,
    key: Key,
    /// Index of the set that is being filled.
    back: usize,
    /// Next entry of [`STEPS`].
    step: usize,
}

/// What [`LiveMaps::update`] last found complete: nothing to do until one of these changes.
#[derive(Debug, Clone, PartialEq)]
struct Settled {
    revision: u64,
    key: Key,
    used: Vec<String>,
}

/// Counters of [`LiveMaps`], for a status line and for tests.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct LiveMapStats {
    /// Completed cycles: how often new maps (of any material ID) became visible.
    pub generation: u64,
    /// Source channels rendered so far.
    pub channels_rendered: u64,
    /// Size in pixels of the maps that became visible last, `None` before the first cycle
    /// is complete.
    pub size: Option<[u32; 2]>,
    /// Number of material IDs that have visible maps.
    pub materials: usize,
}

/// Renders and keeps the hair maps of the 3D viewport. See the module documentation.
///
/// The application normally does not use this type directly: `ViewportRenderer` owns one and
/// forwards `update_hair_maps` and `hair_maps_pending` to it.
pub struct LiveMaps {
    device: wgpu::Device,
    queue: wgpu::Queue,
    strands: StrandRenderer,
    settings: LiveMapSettings,
    mips: MipGenerator,
    pack_color: wgpu::RenderPipeline,
    /// One pipeline per component of the data texture (the write mask selects it).
    pack_value: [wgpu::RenderPipeline; 4],
    pack_flow: wgpu::RenderPipeline,

    /// The maps by id of the material ID.
    entries: HashMap<String, Entry>,
    /// What the last [`LiveMaps::update`] asked for …
    wanted: Option<Settled>,
    /// … and whether the maps show it.
    settled: Option<Settled>,
    job: Option<Job>,
    next_set_id: u64,
    epoch: u64,
    stats: LiveMapStats,
}

impl LiveMaps {
    /// Creates the pipelines and a strand renderer of its own; no textures yet.
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("hair maps shader"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/maps.wgsl").into()),
        });
        let mips = MipGenerator::new(device, &shader, &[COLOR_FORMAT, VALUE_FORMAT]);
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("hair pack pipeline layout"),
            bind_group_layouts: &[Some(mips.layout())],
            immediate_size: 0,
        });
        let pack = |label, entry, format, write_mask| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some("vs_fullscreen"),
                    buffers: &[],
                    compilation_options: Default::default(),
                },
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some(entry),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend: None,
                        write_mask,
                    })],
                    compilation_options: Default::default(),
                }),
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: None,
                multisample: Default::default(),
                multiview_mask: None,
                cache: None,
            })
        };
        let value = |mask| pack("hair pack value", "fs_pack_value", VALUE_FORMAT, mask);
        Self {
            device: device.clone(),
            queue: queue.clone(),
            strands: StrandRenderer::new(device, queue),
            settings: LiveMapSettings::default(),
            pack_color: pack(
                "hair pack color",
                "fs_pack_color",
                COLOR_FORMAT,
                wgpu::ColorWrites::ALL,
            ),
            pack_value: [
                value(wgpu::ColorWrites::RED),
                value(wgpu::ColorWrites::GREEN),
                value(wgpu::ColorWrites::BLUE),
                value(wgpu::ColorWrites::ALPHA),
            ],
            pack_flow: pack(
                "hair pack flow",
                "fs_pack_flow",
                VALUE_FORMAT,
                wgpu::ColorWrites::ALL,
            ),
            mips,
            entries: HashMap::new(),
            wanted: None,
            settled: None,
            job: None,
            next_set_id: 0,
            epoch: 0,
            stats: LiveMapStats::default(),
        }
    }

    pub fn settings(&self) -> &LiveMapSettings {
        &self.settings
    }

    /// Changes resolution, quality, pacing or strand settings. The visible maps stay until
    /// the next cycle with the new settings is complete.
    pub fn set_settings(&mut self, settings: LiveMapSettings) {
        self.settings = settings;
    }

    pub fn stats(&self) -> LiveMapStats {
        self.stats
    }

    /// Brings the maps one step closer to `project`. Call it once per frame while the 3D
    /// viewport is visible, before rendering the viewport.
    ///
    /// `used` lists the ids of the material IDs that hair meshes show; only those have maps.
    /// `revision` identifies the project state (`Editor::revision()`): as long as it, the
    /// list and the settings stay the same and the maps are complete, the call does
    /// nothing. A different project with the same number needs [`LiveMaps::invalidate`]
    /// first.
    ///
    /// Returns `true` when new maps became visible in this call: the viewport has to be
    /// rendered again. Never blocks; all work is handed to the GPU.
    pub fn update(&mut self, project: &Project, revision: u64, used: &[String]) -> bool {
        let wanted = Settled {
            revision,
            key: self.key(),
            used: used.to_vec(),
        };
        if self.settled.as_ref() == Some(&wanted) && self.job.is_none() {
            return false;
        }
        if self.wanted.as_ref().map(|w| &w.used) != Some(&wanted.used) {
            self.forget_unused(used);
        }
        let key = wanted.key;
        self.wanted = Some(wanted.clone());
        if self.job.is_none() {
            match self.next_stale(project, used, key) {
                Some(material) => self.start(project, material, key),
                None => {
                    self.settled = Some(wanted);
                    return false;
                }
            }
        }
        let mut swapped = false;
        for _ in 0..self.settings.channels_per_update.max(1) {
            if self.job.is_none() {
                break;
            }
            swapped |= self.step();
        }
        // The last cycle is done: say so at once, so that nobody waits for another call.
        if self.job.is_none() && self.next_stale(project, used, key).is_none() {
            self.settled = Some(wanted);
        }
        swapped
    }

    /// `true` while the maps do not yet show what the last [`LiveMaps::update`] asked for:
    /// keep calling `update` (the application keeps repainting for that long).
    pub fn pending(&self) -> bool {
        self.job.is_some() || (self.wanted.is_some() && self.settled != self.wanted)
    }

    /// Runs [`LiveMaps::update`] until the maps show `project`. For the headless mode and
    /// for tests; in a window this would do the work of many frames in one.
    pub fn finish(&mut self, project: &Project, revision: u64, used: &[String]) {
        // A cycle takes at most `STEPS_PER_CYCLE` calls and one more call finds out that
        // nothing is left; a cycle for an older state may still have been running.
        let calls = (used.len() + 1) * (STEPS_PER_CYCLE + 1) + 1;
        for _ in 0..calls {
            self.update(project, revision, used);
            if !self.pending() {
                break;
            }
        }
    }

    /// Makes the next [`LiveMaps::update`] render again even if the revision is the same:
    /// for a newly opened project, whose revisions start anew.
    pub fn invalidate(&mut self) {
        self.epoch += 1;
        self.settled = None;
    }

    /// Forgets the maps and frees their memory; the hair pass falls back to its placeholder.
    /// For "no project" and for a closed 3D viewport.
    pub fn clear(&mut self) {
        self.entries.clear();
        self.wanted = None;
        self.settled = None;
        self.job = None;
        self.stats.size = None;
        self.stats.materials = 0;
        self.strands.clear_documents();
    }

    /// The complete set of maps of a material ID, if there is one.
    pub(crate) fn front(&self, material: &str) -> Option<&MapSet> {
        self.entries.get(material)?.front()
    }

    /// Ids of the sets that currently exist (the hair pass drops bind groups of others).
    pub(crate) fn live_set_ids(&self) -> impl Iterator<Item = u64> + '_ {
        self.entries
            .values()
            .flat_map(|entry| entry.sets.iter().flatten())
            .map(|set| set.id)
    }

    /// Ids of the material IDs that have visible maps, sorted.
    pub fn materials(&self) -> Vec<String> {
        let mut ids: Vec<String> = self
            .entries
            .iter()
            .filter(|(_, entry)| entry.front().is_some())
            .map(|(id, _)| id.clone())
            .collect();
        ids.sort();
        ids
    }

    /// Size in pixels of the visible maps of a material ID.
    pub fn size_of(&self, material: &str) -> Option<[u32; 2]> {
        self.front(material).map(|set| set.size)
    }

    /// Number of mip levels of the visible maps of a material ID.
    pub fn level_count(&self, material: &str) -> u32 {
        self.front(material)
            .map_or(0, |set| set.color.chain.level_count())
    }

    /// Reads one mip level of a visible map of a material ID back as tightly packed 8 bit
    /// RGBA rows, exactly as stored (premultiplied; the colour map sRGB-encoded). Blocks
    /// until the GPU is done: for tests and for looking at the maps, not for the UI thread.
    pub fn read_level(
        &self,
        material: &str,
        map: HairMap,
        level: u32,
    ) -> Result<(Vec<u8>, [u32; 2]), GpuError> {
        let set = self
            .front(material)
            .ok_or_else(|| GpuError::Readback("no hair maps were rendered".into()))?;
        let texture = &set.map(map).texture;
        if level >= texture.mip_level_count() {
            return Err(GpuError::Readback(format!(
                "the map has no mip level {level}"
            )));
        }
        let size = super::mips::mip_size(set.size, level);
        let region = Region {
            x: 0,
            y: 0,
            width: size[0],
            height: size[1],
        };
        let bytes = read_texture_level(&self.device, &self.queue, texture, level, region, 4)?;
        Ok((bytes, size))
    }

    fn long_side(&self) -> u32 {
        let max = self.device.limits().max_texture_dimension_2d;
        self.settings.long_side.clamp(MIN_LONG_SIDE.min(max), max)
    }

    fn key(&self) -> Key {
        Key {
            epoch: self.epoch,
            long_side: self.long_side(),
            quality: self.settings.quality,
            strands: self.settings.strands,
        }
    }

    /// Drops the maps of material IDs no slot shows any more, and a cycle that renders one.
    fn forget_unused(&mut self, used: &[String]) {
        self.entries.retain(|id, _| used.contains(id));
        if self.job.as_ref().is_some_and(|job| !used.contains(&job.id)) {
            self.job = None;
            self.strands.clear_documents();
        }
        self.stats.materials = self
            .entries
            .values()
            .filter(|e| e.front().is_some())
            .count();
    }

    /// Index of the first used material ID whose visible maps are not what it is now.
    fn next_stale(&self, project: &Project, used: &[String], key: Key) -> Option<usize> {
        project.materials.iter().position(|material| {
            used.contains(&material.id)
                && !self
                    .entries
                    .get(&material.id)
                    .is_some_and(|entry| entry.shows(material, key))
        })
    }

    /// Begins a cycle for one material ID: copies the project and makes sure the back set
    /// has the right size.
    fn start(&mut self, project: &Project, material: usize, key: Key) {
        let Some(set) = project.materials.get(material) else {
            return;
        };
        let id = set.id.clone();
        // Spare textures are kept for the material ID that is being edited only.
        for (other, entry) in &mut self.entries {
            if *other != id {
                for index in 0..2 {
                    if entry.front != Some(index) {
                        entry.sets[index] = None;
                    }
                }
            }
        }
        let entry = self.entries.entry(id.clone()).or_default();
        let back = match entry.front {
            Some(front) => 1 - front,
            None => 0,
        };
        let size = set.texture_size(key.long_side);
        if !matches!(&entry.sets[back], Some(set) if set.size == size) {
            self.next_set_id += 1;
            entry.sets[back] = Some(MapSet::new(
                &self.device,
                &self.mips,
                self.next_set_id,
                size,
            ));
        }
        self.strands.set_settings(key.strands);
        self.job = Some(Job {
            project: project.clone(),
            material,
            id,
            key,
            back,
            step: 0,
        });
    }

    /// Renders the next source channel of the running cycle into the back set; after the
    /// last one builds the mips and swaps. Returns `true` on the swap.
    fn step(&mut self) -> bool {
        let Some(job) = &mut self.job else {
            return false;
        };
        let Some(entry) = self.entries.get_mut(&job.id) else {
            self.job = None;
            return false;
        };
        let Some(set) = &entry.sets[job.back] else {
            self.job = None;
            return false;
        };
        let (channel, slot) = STEPS[job.step];
        self.strands.render_project_document(
            &job.project,
            job.material,
            job.key.quality,
            channel,
            job.key.long_side,
            Background::Transparent,
        );
        self.stats.channels_rendered += 1;

        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("hair maps encoder"),
            });
        match self.strands.document_output(channel) {
            Some(output) if output.size == set.size => {
                let source = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("hair pack source"),
                    layout: self.mips.layout(),
                    entries: &[wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(output.view),
                    }],
                });
                let (pipeline, target) = match slot {
                    Slot::Color => (&self.pack_color, set.color.chain.base()),
                    Slot::Data(component) => (&self.pack_value[component], set.data.chain.base()),
                    Slot::Flow => (&self.pack_flow, set.flow.chain.base()),
                };
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("hair pack pass"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: target,
                        depth_slice: None,
                        resolve_target: None,
                        // The data texture is filled by four passes, one component each.
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Load,
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    depth_stencil_attachment: None,
                    ..Default::default()
                });
                pass.set_pipeline(pipeline);
                pass.set_bind_group(0, &source, &[]);
                pass.draw(0..3, 0..1);
            }
            other => log::error!(
                "hair maps: channel {channel:?} came out as {:?}, expected {:?}",
                other.map(|o| o.size),
                set.size
            ),
        }

        job.step += 1;
        let done = job.step == STEPS.len();
        if done {
            for map in [&set.color, &set.data, &set.flow] {
                self.mips.generate(&mut encoder, &map.chain);
            }
        }
        self.queue.submit(Some(encoder.finish()));
        if !done {
            return false;
        }

        self.stats.generation += 1;
        self.stats.size = Some(set.size);
        entry.front = Some(job.back);
        entry.shown = Some(job.key);
        entry.content = job.project.materials.get(job.material).cloned();
        self.job = None;
        self.stats.materials = self
            .entries
            .values()
            .filter(|e| e.front().is_some())
            .count();
        // Six 8 bit document textures are only needed while a cycle runs.
        self.strands.clear_documents();
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_packed_component_has_exactly_one_source() {
        let mut data = [false; 4];
        let (mut color, mut flow) = (0, 0);
        for (channel, slot) in STEPS {
            match slot {
                Slot::Color => {
                    assert_eq!(channel, DisplayChannel::Albedo);
                    color += 1;
                }
                Slot::Flow => {
                    assert_eq!(channel, DisplayChannel::Direction);
                    flow += 1;
                }
                Slot::Data(component) => {
                    assert!(!data[component], "component {component} is written twice");
                    data[component] = true;
                }
            }
        }
        assert_eq!((color, flow), (1, 1));
        assert_eq!(data, [true; 4]);
        // `hair.wgsl` reads the components in this order.
        assert_eq!(STEPS[1], (DisplayChannel::Depth, Slot::Data(0)));
        assert_eq!(STEPS[2], (DisplayChannel::RootTip, Slot::Data(1)));
        assert_eq!(STEPS[3], (DisplayChannel::Id, Slot::Data(2)));
        assert_eq!(STEPS[4], (DisplayChannel::Spec, Slot::Data(3)));
    }

    #[test]
    fn default_settings_match_the_task() {
        let s = LiveMapSettings::default();
        assert_eq!(s.long_side, 2048);
        assert_eq!(s.channels_per_update, 1);
        assert_eq!(s.quality, Quality::Render);
    }
}
