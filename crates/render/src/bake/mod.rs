//! Bake: renders the channels of a project in full resolution and writes them as files
//! (spec `BAKE-1` to `BAKE-4`).
//!
//! The bake uses the strand renderer of the viewport ([`crate::strands::StrandRenderer`])
//! with the quality `Render`, so it shows the same hair. It needs a `wgpu::Device` and
//! nothing else: no window, no egui.
//!
//! ```no_run
//! use fhs_core::Project;
//! use fhs_render::bake::{bake_to_files, BakeProgress, BakeRequest};
//! use fhs_render::strands::HeadlessGpu;
//!
//! let path = std::path::Path::new("samples/LongHair_A.fhs.json");
//! let project = Project::load(path)?;
//! let gpu = HeadlessGpu::new()?;
//! let request = BakeRequest::for_project_file(&project, path).with_out_dir("target/bake");
//! // One request bakes one material ID (the first); `per_material` gives one for each.
//! let report = bake_to_files(&gpu.device, &gpu.queue, &project, &request, &BakeProgress::new())?;
//! for file in &report.files {
//!     println!("{}", file.path.display());
//! }
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```
//!
//! In the GUI the same work runs on its own thread: [`BakeJob::start`] takes clones of the
//! device and queue of the window and returns at once; [`BakeJob::status`] is polled every
//! frame.
//!
//! Steps per channel: render in tiles (supersampled, 4× MSAA) → average down on the GPU →
//! read back → divide the coverage out → padding (dilation) → background colour of the
//! channel → file.

pub mod dilate;
pub mod export;
pub mod layout;

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Instant;

use fhs_core::StrandDraw;
use fhs_core::{
    Bake, BakePacking, Channel, DisplayChannel, GeometryCache, Material, Project, Quality,
};
use thiserror::Error;

use crate::strands::gpu::{catch_errors, Region};
use crate::strands::{DocMapping, GpuError, StrandRenderer, StrandScene, StrandSettings};
use dilate::Layer;
use export::{ImageData, PACKED_CHANNELS};
use layout::BakePlan;

#[derive(Debug, Error)]
pub enum BakeError {
    #[error("no channel is switched on")]
    NoChannels,
    #[error("two channels would be written to the same file {0}: give them different suffixes")]
    NameClash(String),
    #[error("the project has no material ID number {0}")]
    NoMaterial(usize),
    #[error("the channel {0:?} is not part of the bake")]
    NotBaked(Channel),
    #[error("the bake was cancelled")]
    Cancelled,
    #[error("the output folder {path} could not be created: {message}")]
    OutputFolder { path: PathBuf, message: String },
    #[error("{path} could not be written: {message}")]
    Write { path: PathBuf, message: String },
    #[error(transparent)]
    Gpu(#[from] GpuError),
    #[error("the bake thread stopped unexpectedly")]
    Thread,
}

/// What to bake and where to put it.
#[derive(Debug, Clone, PartialEq)]
pub struct BakeRequest {
    /// Resolution, supersampling, padding, channels, suffixes, format, packing and name
    /// pattern. Start from `project.bake` and change what the caller overrides (`--res`).
    /// The folder in `settings.out` is not used: `out_dir` is.
    pub settings: Bake,
    /// Replaces `{project}` in the name pattern.
    pub project_name: String,
    /// Index of the material ID that is baked (`MAT-7`): one request bakes one texture set.
    /// [`BakeRequest::per_material`] makes one request for each.
    pub material: usize,
    /// Name of the material ID for the file names (`{id}`,
    /// `Project::material_file_ids`); always part of the names.
    pub id_name: String,
    /// Folder the files go to; created if missing.
    pub out_dir: PathBuf,
    /// Renderer settings; the same as in the viewport for the same picture.
    pub strands: StrandSettings,
}

impl BakeRequest {
    /// The settings of the project, with the output folder of the project
    /// (`project.bake.out`), for its first material ID.
    pub fn new(project: &Project, project_name: impl Into<String>) -> Self {
        Self {
            settings: project.bake.clone(),
            project_name: project_name.into(),
            material: 0,
            id_name: String::new(),
            out_dir: PathBuf::from(&project.bake.out),
            strands: StrandSettings::default(),
        }
        .with_material(project, 0)
    }

    /// The same request for another material ID of the project (by index).
    pub fn with_material(mut self, project: &Project, material: usize) -> Self {
        self.material = material;
        self.id_name = project
            .material_file_ids()
            .get(material)
            .cloned()
            .unwrap_or_default();
        self
    }

    /// One request per material ID that is ticked for the bake (`Material::bake`), in
    /// outliner order: what a bake does that names no material ID (`MAT-7`). Empty if none
    /// is ticked.
    pub fn selected(&self, project: &Project) -> Vec<BakeRequest> {
        project
            .baked_materials()
            .into_iter()
            .map(|index| self.clone().with_material(project, index))
            .collect()
    }

    /// One request per material ID of the project, in outliner order, whether ticked or
    /// not. The settings are shared (A4); size and file names differ.
    pub fn per_material(&self, project: &Project) -> Vec<BakeRequest> {
        (0..project.materials.len())
            .map(|index| self.clone().with_material(project, index))
            .collect()
    }

    /// Like [`BakeRequest::new`], with the project name taken from the file name and a
    /// relative output folder resolved against the folder of the project file.
    pub fn for_project_file(project: &Project, path: &Path) -> Self {
        let mut request = Self::new(project, export::project_name(path));
        if request.out_dir.is_relative() {
            let base = path.parent().unwrap_or_else(|| Path::new("."));
            request.out_dir = base.join(&request.out_dir);
        }
        request
    }

    pub fn with_out_dir(mut self, dir: impl Into<PathBuf>) -> Self {
        self.out_dir = dir.into();
        self
    }

    /// The channels that are switched on, in the order of `Channel::ALL`.
    pub fn channels(&self) -> Vec<Channel> {
        Channel::ALL
            .into_iter()
            .filter(|c| *self.settings.ch.get(*c))
            .collect()
    }

    /// The files this request writes, in the order they are written: one per channel, or
    /// with `BakePacking::Unreal` one for the packed channels and one for each other.
    pub fn planned_files(&self) -> Vec<PlannedFile> {
        let packed = self.settings.pack == BakePacking::Unreal;
        let channels = self.channels();
        let mut files: Vec<PlannedFile> = channels
            .iter()
            .filter(|c| !(packed && PACKED_CHANNELS.contains(c)))
            .map(|c| PlannedFile {
                name: export::file_name(&self.settings, &self.project_name, &self.id_name, *c),
                channels: vec![*c],
            })
            .collect();
        if packed {
            // In the order of the planes: R, G, B, A.
            let pack: Vec<Channel> = PACKED_CHANNELS
                .into_iter()
                .filter(|c| channels.contains(c))
                .collect();
            if !pack.is_empty() {
                files.push(PlannedFile {
                    name: export::packed_file_name(
                        &self.settings,
                        &self.project_name,
                        &self.id_name,
                    ),
                    channels: pack,
                });
            }
        }
        files
    }
}

/// A file a bake is going to write.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlannedFile {
    pub name: String,
    /// One channel, or the packed ones that are switched on.
    pub channels: Vec<Channel>,
}

/// A file a bake has written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BakedFile {
    pub path: PathBuf,
    pub channels: Vec<Channel>,
}

/// Result of a finished bake of one material ID.
#[derive(Debug, Clone, PartialEq)]
pub struct BakeReport {
    /// Index and name of the material ID that was baked.
    pub material: usize,
    pub material_name: String,
    /// Size of the textures in pixels.
    pub size: [u32; 2],
    pub files: Vec<BakedFile>,
    pub seconds: f64,
}

/// What a bake is doing right now.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BakeStage {
    #[default]
    Preparing,
    Rendering(Channel),
    /// Padding and conversion of the channel on the CPU.
    Processing(Channel),
    Writing(Channel),
    Finished,
}

/// Snapshot of the progress.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BakeStatus {
    pub stage: BakeStage,
    /// Steps done and steps in total (tiles and files).
    pub done: u32,
    pub total: u32,
    pub cancel_requested: bool,
}

impl BakeStatus {
    /// 0–1.
    pub fn fraction(&self) -> f32 {
        if self.total == 0 {
            0.0
        } else {
            (self.done as f32 / self.total as f32).min(1.0)
        }
    }
}

#[derive(Default)]
struct ProgressState {
    stage: Mutex<BakeStage>,
    done: AtomicU32,
    total: AtomicU32,
    cancel: AtomicBool,
}

/// Shared progress of a bake: the bake writes it, anyone holding a clone reads it or asks
/// the bake to stop.
#[derive(Clone, Default)]
pub struct BakeProgress(Arc<ProgressState>);

impl BakeProgress {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn status(&self) -> BakeStatus {
        BakeStatus {
            stage: self.0.stage.lock().map(|s| *s).unwrap_or_default(),
            done: self.0.done.load(Ordering::Relaxed),
            total: self.0.total.load(Ordering::Relaxed),
            cancel_requested: self.0.cancel.load(Ordering::Relaxed),
        }
    }

    /// Asks the bake to stop. It ends with [`BakeError::Cancelled`] after the tile it is
    /// working on; files already written stay.
    pub fn cancel(&self) {
        self.0.cancel.store(true, Ordering::Relaxed);
    }

    fn begin(&self, total: u32) {
        self.0.done.store(0, Ordering::Relaxed);
        self.0.total.store(total, Ordering::Relaxed);
        self.set_stage(BakeStage::Preparing);
    }

    /// More steps than announced so far (the next material ID of a bake of several).
    fn extend(&self, steps: u32) {
        self.0.total.fetch_add(steps, Ordering::Relaxed);
    }

    fn set_stage(&self, stage: BakeStage) {
        if let Ok(mut s) = self.0.stage.lock() {
            *s = stage;
        }
    }

    fn step(&self) {
        self.0.done.fetch_add(1, Ordering::Relaxed);
    }

    fn check(&self) -> Result<(), BakeError> {
        if self.0.cancel.load(Ordering::Relaxed) {
            Err(BakeError::Cancelled)
        } else {
            Ok(())
        }
    }
}

/// Renders one channel in the size of `plan` and finishes it on the CPU: the returned
/// layer holds the plain values (coverage divided out, padded by `padding` pixels, the
/// background of the channel everywhere else) and the coverage as alpha.
///
/// Blocks; `progress` advances by one step per tile.
pub fn bake_channel(
    renderer: &mut StrandRenderer,
    draws: &[StrandDraw],
    doc_size: [f64; 2],
    plan: &BakePlan,
    channel: Channel,
    padding: u32,
    progress: &BakeProgress,
) -> Result<Layer, BakeError> {
    progress.set_stage(BakeStage::Rendering(channel));
    let mut layer = Layer::new(plan.size[0], plan.size[1]);
    let margin = plan.margin;
    for tile in &plan.tiles {
        progress.check()?;
        let origin = [
            i64::from(tile.x) - i64::from(margin),
            i64::from(tile.y) - i64::from(margin),
        ];
        let mapping = DocMapping::region(doc_size, plan.size, origin, plan.target);
        let region = Region {
            x: margin,
            y: margin,
            width: tile.width,
            height: tile.height,
        };
        let device = renderer.device().clone();
        let rows = catch_errors(&device, || {
            renderer.render_region(
                &StrandScene::new(draws, doc_size),
                mapping,
                plan.target,
                plan.supersampling,
                DisplayChannel::from(channel),
                region,
            )
        })??;
        layer.blit(tile.x, tile.y, tile.width, tile.height, &rows);
        progress.step();
    }
    progress.set_stage(BakeStage::Processing(channel));
    let mut valid = layer.unpremultiply();
    // The alpha map is the coverage; padding it would thicken the hair.
    if channel != Channel::Alpha {
        layer.dilate(&mut valid, padding);
    }
    let background = DisplayChannel::from(channel)
        .background()
        .unwrap_or([0, 0, 0])
        .map(|c| f32::from(c) / 255.0);
    layer.fill_background(&valid, background);
    Ok(layer)
}

/// The plan for a bake of a material ID with the given settings on this renderer's device.
pub fn plan_for(
    renderer: &StrandRenderer,
    material: &Material,
    settings: &Bake,
    channel: Channel,
) -> BakePlan {
    let size = layout::bake_size(material, settings.res);
    let margin = if channel == Channel::Ao {
        // Ambient occlusion looks this far; tiles need that much of their neighbours.
        let pixels_per_unit = size[0] as f32 / material.size()[0] as f32;
        (renderer.settings().ao.radius * pixels_per_unit).ceil() as u32 + 2
    } else {
        0
    };
    BakePlan::new(
        size,
        layout::supersampling(settings.ss),
        margin,
        renderer.max_target_size(),
    )
}

/// What every bake of a request starts with: the renderer, the geometry in full quality and
/// the tile plan of each channel.
struct Setup {
    renderer: StrandRenderer,
    material_name: String,
    draws: Vec<StrandDraw>,
    doc_size: [f64; 2],
    size: [u32; 2],
    plans: Vec<(Channel, BakePlan)>,
}

impl Setup {
    fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        project: &Project,
        request: &BakeRequest,
    ) -> Result<Self, BakeError> {
        let channels = request.channels();
        if channels.is_empty() {
            return Err(BakeError::NoChannels);
        }
        let material = project
            .materials
            .get(request.material)
            .ok_or(BakeError::NoMaterial(request.material))?;
        let mut renderer = StrandRenderer::new(device, queue);
        renderer.set_settings(request.strands);
        let plans = channels
            .iter()
            .map(|c| (*c, plan_for(&renderer, material, &request.settings, *c)))
            .collect();
        // The bake always uses the full quality, whatever the viewport shows.
        let draws = GeometryCache::new().draw_list(project, request.material, Quality::Render);
        Ok(Self {
            renderer,
            material_name: material.name.clone(),
            draws,
            doc_size: material.size(),
            size: layout::bake_size(material, request.settings.res),
            plans,
        })
    }

    fn tiles(&self) -> usize {
        self.plans.iter().map(|(_, p)| p.tiles.len()).sum()
    }

    /// Renders and finishes one channel in the form its file has.
    fn image(
        &mut self,
        channel: Channel,
        padding: u32,
        progress: &BakeProgress,
    ) -> Result<ImageData, BakeError> {
        let plan = self
            .plans
            .iter()
            .find(|(c, _)| *c == channel)
            .map(|(_, plan)| plan)
            .ok_or(BakeError::NotBaked(channel))?;
        let layer = bake_channel(
            &mut self.renderer,
            &self.draws,
            self.doc_size,
            plan,
            channel,
            padding,
            progress,
        )?;
        Ok(ImageData::from_layer(channel, &layer))
    }
}

/// Two channels with the same suffix would overwrite each other.
fn check_names(files: &[PlannedFile]) -> Result<(), BakeError> {
    for (i, file) in files.iter().enumerate() {
        if files[..i]
            .iter()
            .any(|other| other.name.eq_ignore_ascii_case(&file.name))
        {
            return Err(BakeError::NameClash(file.name.clone()));
        }
    }
    Ok(())
}

/// The pixels of one file: the image of its channel, or the packed planes of its channels.
fn file_image(
    request: &BakeRequest,
    file: &PlannedFile,
    size: [u32; 2],
    mut channel_image: impl FnMut(Channel) -> Result<ImageData, BakeError>,
) -> Result<ImageData, BakeError> {
    if !is_packed(request, file) {
        return match file.channels.first() {
            Some(channel) => channel_image(*channel),
            None => Err(BakeError::NoChannels),
        };
    }
    // One gray plane per channel, kept until all of them are there.
    let mut planes: [Option<Vec<f32>>; 4] = [None, None, None, None];
    for (slot, channel) in PACKED_CHANNELS.iter().enumerate() {
        if file.channels.contains(channel) {
            planes[slot] = Some(channel_image(*channel)?.values);
        }
    }
    Ok(export::pack(
        size[0],
        size[1],
        [0, 1, 2, 3].map(|i| planes[i].as_deref()),
    ))
}

fn create_out_dir(request: &BakeRequest) -> Result<(), BakeError> {
    std::fs::create_dir_all(&request.out_dir).map_err(|e| BakeError::OutputFolder {
        path: request.out_dir.clone(),
        message: e.to_string(),
    })
}

/// Bakes all channels that are switched on for the material ID of the request and writes
/// the files. Blocks until done: call it from the headless mode or a worker thread, never
/// from the UI thread (use [`BakeJob`] there).
///
/// One channel is in memory at a time (four with packing), so this is the way for large
/// bakes.
pub fn bake_to_files(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    project: &Project,
    request: &BakeRequest,
    progress: &BakeProgress,
) -> Result<BakeReport, BakeError> {
    progress.begin(0);
    bake_one_to_files(device, queue, project, request, progress)
}

/// Bakes several material IDs one after the other ([`BakeRequest::per_material`]) and writes
/// their files; one report per request. Before anything is rendered the names of all files
/// are checked: no two of them may be the same, whatever material ID they belong to.
pub fn bake_all_to_files(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    project: &Project,
    requests: &[BakeRequest],
    progress: &BakeProgress,
) -> Result<Vec<BakeReport>, BakeError> {
    if requests.is_empty() {
        return Err(BakeError::NoChannels);
    }
    check_names_of(requests)?;
    progress.begin(0);
    let reports = requests
        .iter()
        .map(|request| bake_one_to_files(device, queue, project, request, progress))
        .collect::<Result<Vec<_>, _>>()?;
    progress.set_stage(BakeStage::Finished);
    Ok(reports)
}

/// The files of all requests together must not clash either (two material IDs with a
/// pattern that leaves out both `{id}` and `{suffix}` cannot happen, but two requests for
/// the same folder with different project names can).
pub fn check_names_of(requests: &[BakeRequest]) -> Result<(), BakeError> {
    let mut seen: Vec<(PathBuf, String)> = Vec::new();
    for request in requests {
        let files = request.planned_files();
        check_names(&files)?;
        for file in files {
            let key = (request.out_dir.clone(), file.name.to_ascii_lowercase());
            if seen.contains(&key) {
                return Err(BakeError::NameClash(file.name));
            }
            seen.push(key);
        }
    }
    Ok(())
}

fn bake_one_to_files(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    project: &Project,
    request: &BakeRequest,
    progress: &BakeProgress,
) -> Result<BakeReport, BakeError> {
    let started = Instant::now();
    let mut setup = Setup::new(device, queue, project, request)?;
    let files = request.planned_files();
    check_names(&files)?;
    progress.extend((setup.tiles() + files.len()) as u32);
    progress.check()?;
    create_out_dir(request)?;

    let settings = &request.settings;
    let size = setup.size;
    let mut written = Vec::new();
    for file in &files {
        let image = file_image(request, file, size, |channel| {
            setup.image(channel, settings.pad, progress)
        })?;
        progress.check()?;
        progress.set_stage(BakeStage::Writing(file.channels[0]));
        let path = request.out_dir.join(&file.name);
        export::write_image(&path, settings.fmt, &image)?;
        progress.step();
        written.push(BakedFile {
            path,
            channels: file.channels.clone(),
        });
    }
    progress.set_stage(BakeStage::Finished);
    Ok(BakeReport {
        material: request.material,
        material_name: setup.material_name,
        size,
        files: written,
        seconds: started.elapsed().as_secs_f64(),
    })
}

/// Baked channels kept in memory, for a user interface that separates "Bake" from "Export"
/// (the mockup does) and for showing the result without files.
///
/// The values are `f32`: a 4096 × 2048 bake of all nine channels takes about 540 MB, an
/// 8192 × 8192 one more than 4 GB. For large bakes that only need the files use
/// [`bake_to_files`].
#[derive(Debug, Clone, PartialEq)]
pub struct BakedMaps {
    /// Index and name of the material ID the maps belong to.
    pub material: usize,
    pub material_name: String,
    /// Size of the textures in pixels.
    pub size: [u32; 2],
    images: Vec<(Channel, ImageData)>,
}

impl BakedMaps {
    /// The channels that were baked, in the order of `Channel::ALL`.
    pub fn channels(&self) -> Vec<Channel> {
        self.images.iter().map(|(c, _)| *c).collect()
    }

    /// The finished pixels of a channel (values 0–1, padded, background filled in).
    pub fn image(&self, channel: Channel) -> Option<&ImageData> {
        self.images
            .iter()
            .find(|(c, _)| *c == channel)
            .map(|(_, image)| image)
    }

    /// Writes the files of `request`: format, packing, names and folder come from the
    /// request and may differ from the ones the maps were baked with. Every channel the
    /// request switches on has to be part of the bake ([`BakeError::NotBaked`] otherwise).
    pub fn export(&self, request: &BakeRequest) -> Result<Vec<BakedFile>, BakeError> {
        let files = request.planned_files();
        if files.is_empty() {
            return Err(BakeError::NoChannels);
        }
        check_names(&files)?;
        create_out_dir(request)?;
        let mut written = Vec::new();
        for file in &files {
            let image = file_image(request, file, self.size, |channel| {
                self.image(channel)
                    .cloned()
                    .ok_or(BakeError::NotBaked(channel))
            })?;
            let path = request.out_dir.join(&file.name);
            export::write_image(&path, request.settings.fmt, &image)?;
            written.push(BakedFile {
                path,
                channels: file.channels.clone(),
            });
        }
        Ok(written)
    }
}

/// Bakes all channels that are switched on for the material ID of the request and keeps
/// them in memory ([`BakedMaps`]). Blocks like [`bake_to_files`]; resolution, supersampling,
/// padding and the channel list come from `request.settings`, the folder and the format are
/// not used.
pub fn bake_to_memory(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    project: &Project,
    request: &BakeRequest,
    progress: &BakeProgress,
) -> Result<BakedMaps, BakeError> {
    progress.begin(0);
    let maps = bake_one_to_memory(device, queue, project, request, progress)?;
    progress.set_stage(BakeStage::Finished);
    Ok(maps)
}

/// [`bake_to_memory`] for several material IDs, with one progress over all of them.
pub fn bake_all_to_memory(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    project: &Project,
    requests: &[BakeRequest],
    progress: &BakeProgress,
) -> Result<Vec<BakedMaps>, BakeError> {
    if requests.is_empty() {
        return Err(BakeError::NoChannels);
    }
    progress.begin(0);
    let maps = requests
        .iter()
        .map(|request| bake_one_to_memory(device, queue, project, request, progress))
        .collect::<Result<Vec<_>, _>>()?;
    progress.set_stage(BakeStage::Finished);
    Ok(maps)
}

fn bake_one_to_memory(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    project: &Project,
    request: &BakeRequest,
    progress: &BakeProgress,
) -> Result<BakedMaps, BakeError> {
    let mut setup = Setup::new(device, queue, project, request)?;
    progress.extend(setup.tiles() as u32);
    progress.check()?;
    let mut images = Vec::new();
    for channel in request.channels() {
        images.push((
            channel,
            setup.image(channel, request.settings.pad, progress)?,
        ));
    }
    Ok(BakedMaps {
        material: request.material,
        material_name: setup.material_name,
        size: setup.size,
        images,
    })
}

fn is_packed(request: &BakeRequest, file: &PlannedFile) -> bool {
    request.settings.pack == BakePacking::Unreal
        && file.channels.iter().all(|c| PACKED_CHANNELS.contains(c))
}

/// A bake running on its own thread, for the GUI: the UI thread starts it, polls
/// [`BakeJob::status`] and collects the result when [`BakeJob::is_finished`].
pub struct BakeJob {
    progress: BakeProgress,
    handle: Option<JoinHandle<Result<Vec<BakeReport>, BakeError>>>,
}

impl BakeJob {
    /// Starts the bake of the given requests (one per material ID,
    /// [`BakeRequest::per_material`]) and returns at once. `device` and `queue` may be the
    /// ones of the window (clones are cheap handles); the project is copied, later edits do
    /// not change a running bake.
    pub fn start(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        project: &Project,
        requests: Vec<BakeRequest>,
    ) -> Self {
        let progress = BakeProgress::new();
        let (device, queue, project) = (device.clone(), queue.clone(), project.clone());
        let shared = progress.clone();
        let handle = std::thread::Builder::new()
            .name("fhs-bake".into())
            .spawn(move || bake_all_to_files(&device, &queue, &project, &requests, &shared))
            .ok();
        Self { progress, handle }
    }

    pub fn status(&self) -> BakeStatus {
        self.progress.status()
    }

    /// A handle to the progress, e.g. for a progress bar that outlives the borrow.
    pub fn progress(&self) -> BakeProgress {
        self.progress.clone()
    }

    /// Asks the bake to stop; it ends with [`BakeError::Cancelled`].
    pub fn cancel(&self) {
        self.progress.cancel();
    }

    pub fn is_finished(&self) -> bool {
        self.handle.as_ref().is_none_or(JoinHandle::is_finished)
    }

    /// The result, once the bake has finished; `None` while it runs and after the result
    /// was taken.
    pub fn take_result(&mut self) -> Option<Result<Vec<BakeReport>, BakeError>> {
        if !self.is_finished() {
            return None;
        }
        let handle = self.handle.take()?;
        Some(handle.join().unwrap_or(Err(BakeError::Thread)))
    }

    /// Waits for the bake to finish.
    pub fn wait(mut self) -> Result<Vec<BakeReport>, BakeError> {
        match self.handle.take() {
            Some(handle) => handle.join().unwrap_or(Err(BakeError::Thread)),
            None => Err(BakeError::Thread),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use fhs_core::BakeFormat;

    fn request() -> BakeRequest {
        BakeRequest::new(&Project::default(), "Hair").with_out_dir("out")
    }

    #[test]
    fn separate_files_follow_the_channel_list() {
        let mut r = request();
        let names: Vec<String> = r.planned_files().into_iter().map(|f| f.name).collect();
        assert_eq!(
            names,
            [
                "T_Hair_ID_01_A.png",
                "T_Hair_ID_01_O.png",
                "T_Hair_ID_01_S.png",
                "T_Hair_ID_01_D.png",
                "T_Hair_ID_01_N.png",
                "T_Hair_ID_01_F.png",
                "T_Hair_ID_01_RT.png",
                "T_Hair_ID_01_ID.png",
                "T_Hair_ID_01_AO.png"
            ]
        );
        // Channels can be switched off one by one.
        *r.settings.ch.get_mut(Channel::Spec) = false;
        *r.settings.ch.get_mut(Channel::Ao) = false;
        assert_eq!(r.channels().len(), 7);
        assert!(r.planned_files().iter().all(|f| f.channels.len() == 1));
        assert!(!r
            .planned_files()
            .iter()
            .any(|f| f.name == "T_Hair_ID_01_S.png"));
    }

    #[test]
    fn packing_collects_depth_id_root_tip_and_ao() {
        let mut r = request();
        r.settings.pack = BakePacking::Unreal;
        r.settings.fmt = BakeFormat::Tga;
        let files = r.planned_files();
        let names: Vec<&str> = files.iter().map(|f| f.name.as_str()).collect();
        assert_eq!(
            names,
            [
                "T_Hair_ID_01_A.tga",
                "T_Hair_ID_01_O.tga",
                "T_Hair_ID_01_S.tga",
                "T_Hair_ID_01_N.tga",
                "T_Hair_ID_01_F.tga",
                "T_Hair_ID_01_Pack.tga"
            ]
        );
        assert_eq!(files[5].channels, PACKED_CHANNELS);
        // Only the packed channels that are switched on are baked.
        *r.settings.ch.get_mut(Channel::Id) = false;
        let files = r.planned_files();
        assert_eq!(
            files.last().map(|f| f.channels.clone()),
            Some(vec![Channel::Depth, Channel::RootTip, Channel::Ao])
        );
        // None of them on: no packed file.
        for c in PACKED_CHANNELS {
            *r.settings.ch.get_mut(c) = false;
        }
        assert_eq!(r.planned_files().len(), 5);
    }

    /// `MAT-7`: one request per material ID; the names of the material IDs are always part
    /// of the file names and keep the files apart, whatever the pattern says.
    #[test]
    fn every_material_id_gets_its_own_files() {
        let mut project = Project::default();
        let single = BakeRequest::new(&project, "Hair").per_material(&project);
        assert_eq!(single.len(), 1);
        assert_eq!(
            (single[0].material, single[0].id_name.as_str()),
            (0, "ID_01")
        );
        assert_eq!(single[0].planned_files()[0].name, "T_Hair_ID_01_A.png");
        // A pattern of the time before material IDs gives the same names.
        project.bake.pattern = "T_{project}{suffix}".into();
        let old = BakeRequest::new(&project, "Hair");
        assert_eq!(old.planned_files()[0].name, "T_Hair_ID_01_A.png");
        project.bake.pattern = Bake::default().pattern;

        project.materials[0].name = "Long".into();
        project.materials.push(fhs_core::Material {
            id: "m2".into(),
            name: "Fringe".into(),
            ..Default::default()
        });
        let requests = BakeRequest::new(&project, "Hair")
            .with_out_dir("out")
            .per_material(&project);
        assert_eq!(requests.len(), 2);
        assert_eq!(requests[1].material, 1);
        let names = |r: &BakeRequest| -> Vec<String> {
            r.planned_files().into_iter().map(|f| f.name).collect()
        };
        assert_eq!(names(&requests[0])[0], "T_Hair_Long_A.png");
        assert_eq!(names(&requests[1])[0], "T_Hair_Fringe_A.png");
        assert_eq!(names(&requests[1])[8], "T_Hair_Fringe_AO.png");
        assert!(check_names_of(&requests).is_ok());

        // The pattern may say where the name goes …
        project.bake.pattern = "T_{id}_{project}{suffix}".into();
        let requests = BakeRequest::new(&project, "Hair").per_material(&project);
        assert_eq!(names(&requests[1])[4], "T_Fringe_Hair_N.png");
        // … and a pattern without any placeholder still keeps the texture sets apart; the
        // channels of one set then clash, as they did before there were material IDs.
        project.bake.pattern = "same".into();
        let requests = BakeRequest::new(&project, "Hair").per_material(&project);
        assert_eq!(names(&requests[0])[0], "same_Long.png");
        assert_eq!(names(&requests[1])[0], "same_Fringe.png");
        assert!(matches!(
            check_names_of(&requests),
            Err(BakeError::NameClash(name)) if name == "same_Long.png"
        ));
        // The packed file carries the name as well.
        project.bake = Bake {
            pack: BakePacking::Unreal,
            ..Bake::default()
        };
        let requests = BakeRequest::new(&project, "Hair").per_material(&project);
        assert_eq!(
            names(&requests[1]).last().map(String::as_str),
            Some("T_Hair_Fringe_Pack.png")
        );
        // Two material IDs of the same name do not share files.
        project.materials[1].name = "Long".into();
        let requests = BakeRequest::new(&project, "Hair")
            .with_out_dir("out")
            .per_material(&project);
        assert_eq!(requests[1].id_name, "Long_2");
        // Only the ticked material IDs are baked when none is named.
        project.materials[0].bake = false;
        let ticked = BakeRequest::new(&project, "Hair").selected(&project);
        assert_eq!(ticked.len(), 1);
        assert_eq!(
            (ticked[0].material, ticked[0].id_name.as_str()),
            (1, "Long_2")
        );
        project.materials[1].bake = false;
        assert!(BakeRequest::new(&project, "Hair")
            .selected(&project)
            .is_empty());
        project.materials[0].bake = true;
        project.materials[1].bake = true;
        assert!(check_names_of(&requests).is_ok());
        // The same request twice would write the same files twice.
        let twice = vec![requests[0].clone(), requests[0].clone()];
        assert!(matches!(
            check_names_of(&twice),
            Err(BakeError::NameClash(_))
        ));
    }

    #[test]
    fn output_folder_comes_from_the_project_or_the_caller() {
        let mut project = Project::default();
        project.bake.out = "export/hair".into();
        let path = Path::new("projects/LongHair_A.fhs.json");
        let r = BakeRequest::for_project_file(&project, path);
        assert_eq!(r.project_name, "LongHair_A");
        assert_eq!(r.out_dir, Path::new("projects").join("export/hair"));
        assert_eq!(r.clone().with_out_dir("x").out_dir, Path::new("x"));
        // An absolute folder stays as it is.
        project.bake.out = "C:/Export/Hair/".into();
        let r = BakeRequest::for_project_file(&project, path);
        assert_eq!(r.out_dir, Path::new("C:/Export/Hair/"));
    }

    #[test]
    fn progress_counts_and_cancels() {
        let progress = BakeProgress::new();
        assert_eq!(progress.status().fraction(), 0.0);
        progress.begin(4);
        progress.step();
        progress.set_stage(BakeStage::Rendering(Channel::Normal));
        let status = progress.status();
        assert_eq!((status.done, status.total), (1, 4));
        assert_eq!(status.fraction(), 0.25);
        assert_eq!(status.stage, BakeStage::Rendering(Channel::Normal));
        assert!(progress.check().is_ok());
        // A clone is the same progress.
        progress.clone().cancel();
        assert!(progress.status().cancel_requested);
        assert!(matches!(progress.check(), Err(BakeError::Cancelled)));
    }
}
