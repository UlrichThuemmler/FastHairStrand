//! The real backend behind the MCP tools and the headless commands: `fhs_mcp::Backend`
//! filled with `fhs-render`.
//!
//! One type serves three situations:
//!
//! - **without a window** (`--headless`, `--mcp`): the graphics device is created on first
//!   use, so `--help` and an MCP session that only edits a project never touch the GPU.
//!   Without a graphics adapter the rendering tools answer with a clear message.
//! - **next to the window, on the UI thread** (`--mcp-port`): device and queue are the ones
//!   of the window, the scene is the one shown in the 3D viewport.
//! - **next to the window, on a worker thread** for the long calls (`render_preview`,
//!   `bake`, `export`): clones of the window's device and queue, no scene.
//!
//! `render_3d` (`MCP-4`) is the 3D viewport as a picture. Without a window the scene is the
//! mesh the project names; next to the window it is a twin of the window's scene
//! (`SceneView::twin`) that the application hands to the worker thread. Both render with
//! `fhs_render::render::still`, which drives the renderer of the viewport itself.
//!
//! A bake keeps its maps in a cache that all backends of a process share, so that an
//! `export` after a `bake` of the same project only writes files. Every material ID of the
//! project is a texture set of its own (`MAT-7`): bake and export take the list of the ones
//! that are meant.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use fhs_core::{Project, Quality};
use fhs_mcp::{
    AntiAliasing3d, Backend, BackendError, Background3d, BakeSummary, Camera3d, CameraUsed,
    ExportedFile, Image3d, MeshInfo, MeshPart, MeshShading, OpenedScene, PreviewImage,
    PreviewRequest, Render3dRequest, Rendered3d, SlotUvs, UvIsland, View3d, ViewDirection,
};
use fhs_render::bake::{self, BakeProgress, BakeRequest, BakedMaps};
use fhs_render::hair::HairView;
use fhs_render::render::camera::OrbitCamera;
use fhs_render::render::environment::EnvironmentSource;
use fhs_render::render::refine::AntiAliasing;
use fhs_render::render::still::{self, Backdrop, Direction, Shot, StillRenderer, StillSetup};
use fhs_render::scene::analysis::mesh_slots;
use fhs_render::scene::{Aabb, Mesh, Scene};
use fhs_render::strands::{
    unpremultiply_rgba8, Background, GpuError, HeadlessGpu, StrandRenderer, StrandSettings,
};
use fhs_render::view::{
    unique_material_names, unique_mesh_names, FrameWhat, LoadState, SceneView, ShadingGroup,
};
use image::ImageEncoder;

use crate::editor::mesh_uv;

/// The maps of the last bake together with the project they were baked from.
pub struct CachedBake {
    /// The project with everything removed that only matters to the export.
    project: Project,
    settings: StrandSettings,
    /// One set per material ID that was baked (`BakedMaps::material` is its index).
    maps: Vec<Arc<BakedMaps>>,
}

/// Shared by all backends of a process.
pub type BakeCache = Arc<Mutex<Option<CachedBake>>>;

enum Gpu {
    /// Created on first use; `None` until then.
    Headless(Option<Box<HeadlessGpu>>),
    /// Device and queue of the window.
    Shared(wgpu::Device, wgpu::Queue),
}

pub struct RenderBackend<'a> {
    gpu: Gpu,
    strands: Option<StrandRenderer>,
    /// The same settings as the UV work area, so that preview, bake and viewport agree.
    pub settings: StrandSettings,
    cache: BakeCache,
    /// The imported scene: the application's own in the window, a private one otherwise.
    scene: &'a mut Option<SceneView>,
    /// A scene the application has loaded ahead of a `mesh_import` call, so that the call
    /// itself does not have to wait on the UI thread.
    preloaded: Option<SceneView>,
    /// The renderer of `render_3d`, created with the first call and kept: an MCP session
    /// without a window pays for pipelines and environment once.
    still: Option<StillRenderer>,
    /// Next to the window: the environment the window shows where the project does not
    /// decide it (`--hdri=`, or a project that names none).
    window_environment: Option<EnvironmentSource>,
}

/// The project as far as it decides what a bake looks like: folder, format, packing and
/// file names only matter when the files are written.
fn bake_identity(project: &Project) -> Project {
    let mut copy = project.clone();
    let defaults = fhs_core::Bake::default();
    copy.bake.out = defaults.out;
    copy.bake.fmt = defaults.fmt;
    copy.bake.pack = defaults.pack;
    copy.bake.pattern = defaults.pattern;
    copy.bake.suffix = defaults.suffix;
    copy
}

fn failed(error: impl std::fmt::Display) -> BackendError {
    BackendError::Failed(error.to_string())
}

/// The names of the material slots of a mesh, unique within the scene: what the project
/// stores slot assignments under (`MAT-5`).
fn slot_names(names: &[String], mesh: &Mesh) -> Vec<String> {
    mesh_slots(mesh)
        .into_iter()
        .map(|(material, _)| {
            names
                .get(material.0 as usize)
                .cloned()
                .unwrap_or_else(|| "Material".to_owned())
        })
        .collect()
}

/// The vertices the triangles of one material slot of a mesh use (`slot` counts as
/// `mesh_slots` lists them).
fn slot_points(mesh: &Mesh, slot: usize) -> Vec<glam::Vec3> {
    let slots = mesh_slots(mesh);
    let Some((_, ranges)) = slots.get(slot) else {
        return Vec::new();
    };
    ranges
        .iter()
        .flat_map(|triangles| mesh.indices[triangles.start * 3..triangles.end * 3].iter())
        .filter_map(|index| mesh.positions.get(*index as usize).copied())
        .collect()
}

/// The vertices of a mesh that are drawn in `view`: all of them, or with single material
/// slots left out (`SceneView::set_slot_hidden`) those of the slots that remain.
fn drawn_points(view: &SceneView, mesh: &Mesh) -> Vec<glam::Vec3> {
    let slots = mesh_slots(mesh);
    if !slots
        .iter()
        .any(|(material, _)| view.is_slot_hidden(mesh.id, *material))
    {
        return mesh.positions.clone();
    }
    (0..slots.len())
        .filter(|at| !view.is_slot_hidden(mesh.id, slots[*at].0))
        .flat_map(|at| slot_points(mesh, at))
        .collect()
}

/// Encodes 8 bit RGBA rows as a PNG file.
pub fn encode_png(rgba: &[u8], size: [u32; 2]) -> Result<Vec<u8>, BackendError> {
    let mut png = Vec::new();
    image::codecs::png::PngEncoder::new(&mut png)
        .write_image(rgba, size[0], size[1], image::ExtendedColorType::Rgba8)
        .map_err(failed)?;
    Ok(png)
}

impl<'a> RenderBackend<'a> {
    /// For the modes without a window. The device is created when a tool first needs it.
    pub fn headless(scene: &'a mut Option<SceneView>) -> Self {
        Self {
            gpu: Gpu::Headless(None),
            strands: None,
            settings: StrandSettings::default(),
            cache: BakeCache::default(),
            scene,
            preloaded: None,
            still: None,
            window_environment: None,
        }
    }

    /// Hands over a scene that is already loading or loaded: `import_mesh` of the same
    /// path takes it instead of starting the import again.
    pub fn with_preloaded(mut self, view: SceneView) -> Self {
        self.preloaded = Some(view);
        self
    }

    /// Next to the window: with its device and queue (cheap handles) and the bake cache of
    /// the application.
    pub fn shared(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        scene: &'a mut Option<SceneView>,
        cache: BakeCache,
        settings: StrandSettings,
    ) -> Self {
        Self {
            gpu: Gpu::Shared(device.clone(), queue.clone()),
            strands: None,
            settings,
            cache,
            scene,
            preloaded: None,
            still: None,
            window_environment: None,
        }
    }

    /// Next to the window: the environment `render_3d` uses instead of the one the project
    /// names, because the window shows it too (`App::environment_for_stills`).
    pub fn with_window_environment(mut self, environment: Option<EnvironmentSource>) -> Self {
        self.window_environment = environment;
        self
    }

    /// Device and queue, created now if this is the first call without a window.
    fn device(&mut self, what: &str) -> Result<(wgpu::Device, wgpu::Queue), BackendError> {
        match &mut self.gpu {
            Gpu::Shared(device, queue) => Ok((device.clone(), queue.clone())),
            Gpu::Headless(slot) => {
                if slot.is_none() {
                    let gpu = HeadlessGpu::new().map_err(|error| match error {
                        GpuError::NoAdapter(_) | GpuError::NoDevice(_) => {
                            BackendError::Unavailable {
                                what: what.to_owned(),
                                reason: format!(
                                    "no usable graphics adapter was found ({error}). \
                                     Editing and saving projects works without one"
                                ),
                            }
                        }
                        other => failed(other),
                    })?;
                    log::info!(
                        "Grafik ohne Fenster: {} ({:?})",
                        gpu.info.name,
                        gpu.info.backend
                    );
                    *slot = Some(Box::new(gpu));
                }
                // Present: filled just above.
                let gpu = slot.as_ref().ok_or_else(|| failed("no graphics device"))?;
                Ok((gpu.device.clone(), gpu.queue.clone()))
            }
        }
    }

    /// Without a window: makes the mesh file the project names the loaded scene, as the
    /// window does when it opens a project. Nothing is loaded twice.
    fn load_project_mesh(
        &mut self,
        project: &Project,
        project_file: Option<&Path>,
    ) -> Result<(), BackendError> {
        let named = project.scene.mesh_file.trim();
        if named.is_empty() {
            return Err(failed(
                "The project names no mesh, so there is nothing to render in 3D. Import one \
                 with mesh_import, or open the project in the window, drop a mesh into it \
                 and save.",
            ));
        }
        let Some(path) = project_mesh(named, project_file) else {
            return Err(failed(format!(
                "{} Without it there is nothing to render in 3D.",
                mesh_not_found(named, project_file)
            )));
        };
        // A scene that `project_opened` started to load is this one.
        self.finish_loading();
        if !self.shows(&path, true) {
            self.import_mesh(&path)?;
        }
        Ok(())
    }

    /// Whether the scene is the file `path`; with `ready` only if it has loaded.
    fn shows(&self, path: &Path, ready: bool) -> bool {
        self.scene
            .as_ref()
            .filter(|view| {
                if ready {
                    view.is_ready()
                } else {
                    view.is_ready() || view.is_loading()
                }
            })
            .and_then(|view| view.path.as_deref())
            .is_some_and(|loaded| {
                loaded == path
                    || matches!(
                        (loaded.canonicalize(), path.canonicalize()),
                        (Ok(a), Ok(b)) if a == b
                    )
            })
    }

    /// Without a window: waits for a scene that is still being imported, because the mesh
    /// tools answer with what is in it. Next to the window nothing waits: the scene is the
    /// window's, and its import is the window's business.
    fn finish_loading(&mut self) {
        if !matches!(self.gpu, Gpu::Headless(_)) {
            return;
        }
        if let Some(view) = self.scene.as_mut() {
            while view.is_loading() {
                if !view.poll() {
                    std::thread::sleep(std::time::Duration::from_millis(2));
                }
            }
        }
    }

    fn ready_scene(&self) -> Option<(&SceneView, &Scene)> {
        let view = self.scene.as_ref()?;
        view.scene().map(|scene| (view, scene))
    }

    fn mesh_infos(&self) -> Vec<MeshInfo> {
        let Some((view, scene)) = self.ready_scene() else {
            return Vec::new();
        };
        let materials = unique_material_names(scene);
        scene
            .meshes
            .iter()
            .zip(unique_mesh_names(scene))
            .map(|(mesh, name)| (mesh, name, slot_names(&materials, mesh)))
            .map(|(mesh, name, slots)| MeshInfo {
                name,
                material: slots.first().cloned().unwrap_or_default(),
                vertices: mesh.vertex_count() as usize,
                triangles: mesh.tri_count() as usize,
                bounds: corners(&mesh.bounds()),
                slot_bounds: (0..slots.len())
                    .map(|slot| {
                        corners(
                            &slot_points(mesh, slot)
                                .into_iter()
                                .fold(Aabb::EMPTY, Aabb::including),
                        )
                    })
                    .collect(),
                slots,
                shading: match view.shading_group(mesh.id) {
                    ShadingGroup::PbrDefault => MeshShading::PbrDefault,
                    ShadingGroup::PbrHair => MeshShading::PbrHair,
                },
                visible: !view.is_hidden(mesh.id),
                has_uvs: mesh.uvs.len() == mesh.positions.len() && !mesh.uvs.is_empty(),
            })
            .collect()
    }

    /// The islands of one mesh, fitted in a document of the given size and returned in UV.
    fn islands(&self, mesh: &str, doc_size: [f64; 2]) -> Result<Vec<UvIsland>, BackendError> {
        let known = || -> Vec<String> {
            self.ready_scene()
                .map(|(_, scene)| unique_mesh_names(scene))
                .unwrap_or_default()
        };
        let Some((_, scene)) = self.ready_scene() else {
            return Err(BackendError::UnknownMesh {
                name: mesh.to_owned(),
                known: Vec::new(),
            });
        };
        let names = unique_mesh_names(scene);
        let Some(index) = names.iter().position(|n| n == mesh) else {
            return Err(BackendError::UnknownMesh {
                name: mesh.to_owned(),
                known: known(),
            });
        };
        let data = mesh_uv::compute(&[&scene.meshes[index]], doc_size);
        Ok(data
            .islands
            .iter()
            .map(|quad| UvIsland {
                quad: quad.map(|[x, y]| [x / doc_size[0], y / doc_size[1]]),
            })
            .collect())
    }
}

/// The mesh file a project names, if it can be found: as the window looks for it (as
/// written, next to the project file); for a project without a file the name as it is.
fn project_mesh(named: &str, project_file: Option<&Path>) -> Option<PathBuf> {
    match project_file {
        Some(file) => crate::app::resolve_mesh_file(file, named),
        None => Some(PathBuf::from(named)).filter(|path| path.is_file()),
    }
}

fn mesh_not_found(named: &str, project_file: Option<&Path>) -> String {
    let beside = project_file
        .and_then(Path::parent)
        .map(|dir| format!(" nor in {}", dir.display()))
        .unwrap_or_default();
    format!("The mesh file \"{named}\" of the project was not found, neither as written{beside}.")
}

impl Backend for RenderBackend<'_> {
    /// Without a window the project brings its mesh, as it does when the window opens it
    /// (decided 2026-12-22), and the answer names its meshes. Next to the window the
    /// application loads it (`App::answer_mcp`); the answer then says that it is loading.
    fn project_opened(&mut self, project: &Project, project_file: Option<&Path>) -> OpenedScene {
        let named = project.scene.mesh_file.trim();
        let found = (!named.is_empty())
            .then(|| project_mesh(named, project_file))
            .flatten();
        let names = |backend: &Self| -> Vec<String> {
            backend.mesh_infos().into_iter().map(|m| m.name).collect()
        };
        if !matches!(self.gpu, Gpu::Headless(_)) {
            // The window loads the mesh itself (`App::answer_mcp`) and keeps the scene it
            // shows if the project brings none. Here only what the client should know.
            return match found {
                Some(path) if self.shows(&path, true) => OpenedScene {
                    note: None,
                    meshes: Some(names(self)),
                },
                Some(path) => OpenedScene {
                    note: Some(format!(
                        "The window is loading the mesh of the project ({}). Calls after this \
                         one wait until it is there; mesh_list then lists its meshes.",
                        path.display()
                    )),
                    meshes: None,
                },
                None if named.is_empty() => OpenedScene {
                    note: None,
                    meshes: Some(names(self)),
                },
                None => OpenedScene {
                    note: Some(format!(
                        "{} The window keeps the scene it shows; mesh_import loads another one.",
                        mesh_not_found(named, project_file)
                    )),
                    meshes: Some(names(self)),
                },
            };
        }
        let Some(path) = found else {
            // The meshes of the project before are not the meshes of this one.
            *self.scene = None;
            return OpenedScene {
                note: (!named.is_empty()).then(|| {
                    format!(
                        "{} The project is open without a scene; mesh_import loads one.",
                        mesh_not_found(named, project_file)
                    )
                }),
                meshes: Some(Vec::new()),
            };
        };
        if !self.shows(&path, false) {
            *self.scene = Some(SceneView::loading(path.clone()));
        }
        // The answer names the meshes, so it waits for the import (a fraction of a second
        // for a head with hair cards).
        self.finish_loading();
        let failed = match self.scene.as_ref().map(|view| &view.state) {
            Some(LoadState::Failed(error)) => Some(format!(
                "The mesh file {} of the project could not be loaded: {error}. The project is \
                 open without a scene; mesh_import loads one.",
                path.display()
            )),
            _ => None,
        };
        if failed.is_some() {
            *self.scene = None;
        }
        OpenedScene {
            note: failed,
            meshes: Some(names(self)),
        }
    }

    fn render_preview(
        &mut self,
        project: &Project,
        request: &PreviewRequest,
    ) -> Result<PreviewImage, BackendError> {
        let (device, queue) = self.device("Rendering a preview")?;
        let settings = self.settings;
        let strands = self.strands.get_or_insert_with(|| {
            let mut renderer = StrandRenderer::new(&device, &queue);
            renderer.set_settings(settings);
            renderer
        });
        let quality: Quality = request.quality;
        fhs_mcp::backend::material_at(project, request.material)?;
        strands.render_project_document(
            project,
            request.material,
            quality,
            request.channel,
            request.size,
            Background::Cards,
        );
        let (mut rgba, size) = strands.read_document(request.channel).map_err(failed)?;
        // The texture is premultiplied, a PNG file is not.
        unpremultiply_rgba8(&mut rgba);
        Ok(PreviewImage {
            png: encode_png(&rgba, size)?,
            width: size[0],
            height: size[1],
        })
    }

    fn bake(
        &mut self,
        project: &Project,
        materials: &[usize],
    ) -> Result<Vec<BakeSummary>, BackendError> {
        for index in materials {
            fhs_mcp::backend::material_at(project, *index)?;
        }
        let (device, queue) = self.device("Baking")?;
        let mut base = BakeRequest::new(project, "bake");
        base.strands = self.settings;
        let requests: Vec<BakeRequest> = materials
            .iter()
            .map(|index| base.clone().with_material(project, *index))
            .collect();
        let maps =
            bake::bake_all_to_memory(&device, &queue, project, &requests, &BakeProgress::new())
                .map_err(failed)?;
        let summaries = maps
            .iter()
            .map(|set| BakeSummary {
                material: project.materials[set.material].id.clone(),
                name: set.material_name.clone(),
                width: set.size[0],
                height: set.size[1],
                channels: set.channels(),
            })
            .collect();
        if let Ok(mut cache) = self.cache.lock() {
            *cache = Some(CachedBake {
                project: bake_identity(project),
                settings: self.settings,
                maps: maps.into_iter().map(Arc::new).collect(),
            });
        }
        Ok(summaries)
    }

    fn export(
        &mut self,
        project: &Project,
        project_name: &str,
        materials: &[usize],
    ) -> Result<Vec<ExportedFile>, BackendError> {
        if project.bake.out.trim().is_empty() {
            return Err(failed(
                "no output folder is set (bake setting \"out\" or the argument \"out\")",
            ));
        }
        for index in materials {
            fhs_mcp::backend::material_at(project, *index)?;
        }
        let mut base = BakeRequest::new(project, project_name);
        base.strands = self.settings;
        let requests: Vec<BakeRequest> = materials
            .iter()
            .map(|index| base.clone().with_material(project, *index))
            .collect();
        // No file of one material ID may overwrite a file of another.
        bake::check_names_of(&requests).map_err(failed)?;
        // A bake of exactly this project is only written; otherwise bake straight into
        // the files, which needs far less memory than keeping every channel.
        let cached: Vec<Arc<BakedMaps>> = self
            .cache
            .lock()
            .ok()
            .and_then(|cache| {
                cache
                    .as_ref()
                    .filter(|c| c.settings == self.settings && c.project == bake_identity(project))
                    .map(|c| c.maps.clone())
            })
            .unwrap_or_default();
        let mut exported = Vec::new();
        for request in &requests {
            let baked = cached.iter().find(|maps| maps.material == request.material);
            let (files, size) = match baked {
                Some(maps) => (maps.export(request).map_err(failed)?, maps.size),
                None => {
                    let (device, queue) = self.device("Exporting textures")?;
                    let report = bake::bake_to_files(
                        &device,
                        &queue,
                        project,
                        request,
                        &BakeProgress::new(),
                    )
                    .map_err(failed)?;
                    (report.files, report.size)
                }
            };
            let material = &project.materials[request.material].id;
            exported.extend(files.into_iter().map(|file| ExportedFile {
                path: file.path,
                channels: file.channels,
                width: size[0],
                height: size[1],
                material: material.clone(),
            }));
        }
        Ok(exported)
    }

    fn import_mesh(&mut self, path: &Path) -> Result<Vec<MeshInfo>, BackendError> {
        if !path.is_file() {
            return Err(failed(format!("{} does not exist", path.display())));
        }
        // The import runs in a thread of the render crate; wait for it here, because the
        // tool answers with the list of meshes. Next to the window the application has
        // waited already (`preloaded`), so nothing blocks its UI thread.
        let mut view = match self.preloaded.take() {
            Some(view) if view.path.as_deref() == Some(path) => view,
            _ => SceneView::loading(path.to_owned()),
        };
        while view.is_loading() {
            if !view.poll() {
                std::thread::sleep(std::time::Duration::from_millis(2));
            }
        }
        if let LoadState::Failed(error) = &view.state {
            return Err(failed(format!(
                "{} could not be loaded: {error}",
                path.display()
            )));
        }
        // Light rotation belongs to the session, not to the file. The scene that was
        // loaded before is replaced (`3D-1`).
        if let Some(old) = self.scene.as_ref() {
            view.light_yaw = old.light_yaw;
        }
        *self.scene = Some(view);
        Ok(self.mesh_infos())
    }

    fn meshes(&mut self) -> Result<Vec<MeshInfo>, BackendError> {
        self.finish_loading();
        Ok(self.mesh_infos())
    }

    fn uv_islands(&mut self, mesh: &str) -> Result<Vec<UvIsland>, BackendError> {
        self.finish_loading();
        self.islands(mesh, [1.0, 1.0])
    }

    fn uv_islands_for(
        &mut self,
        mesh: &str,
        doc_size: [f64; 2],
    ) -> Result<Vec<UvIsland>, BackendError> {
        self.finish_loading();
        self.islands(mesh, doc_size)
    }

    fn slot_uvs(&mut self) -> Result<Vec<SlotUvs>, BackendError> {
        self.finish_loading();
        let Some((_, scene)) = self.ready_scene() else {
            return Ok(Vec::new());
        };
        let materials = unique_material_names(scene);
        let mut list = Vec::new();
        for (mesh, name) in scene.meshes.iter().zip(unique_mesh_names(scene)) {
            if mesh.uvs.len() != mesh.positions.len() || mesh.uvs.is_empty() {
                continue;
            }
            let slots = mesh_slots(mesh);
            for ((_, ranges), slot) in slots.iter().zip(slot_names(&materials, mesh)) {
                let triangles = ranges
                    .iter()
                    .flat_map(|range| range.clone())
                    .filter_map(|triangle| {
                        let corners = mesh.indices.get(triangle * 3..triangle * 3 + 3)?;
                        let mut middle = [0.0f64; 2];
                        for index in corners {
                            let uv = mesh.uvs.get(*index as usize)?;
                            middle[0] += f64::from(uv.x) / 3.0;
                            middle[1] += f64::from(uv.y) / 3.0;
                        }
                        Some(middle)
                    })
                    .collect();
                list.push(SlotUvs {
                    mesh: name.clone(),
                    slot,
                    triangles,
                });
            }
        }
        Ok(list)
    }

    fn shrink_png(&mut self, png: &[u8], longest: u32) -> Option<PreviewImage> {
        let picture = image::load_from_memory(png).ok()?;
        let scale = f64::from(longest) / f64::from(picture.width().max(picture.height()).max(1));
        let side = |value: u32| ((f64::from(value) * scale).round() as u32).max(1);
        let (width, height) = (side(picture.width()), side(picture.height()));
        // A picture with an alpha channel keeps it; the others stay RGB.
        let filter = image::imageops::FilterType::Triangle;
        let mut small = Vec::new();
        let encoder = image::codecs::png::PngEncoder::new(&mut small);
        if picture.color().has_alpha() {
            let pixels = image::imageops::resize(&picture.to_rgba8(), width, height, filter);
            encoder
                .write_image(&pixels, width, height, image::ExtendedColorType::Rgba8)
                .ok()?;
        } else {
            let pixels = image::imageops::resize(&picture.to_rgb8(), width, height, filter);
            encoder
                .write_image(&pixels, width, height, image::ExtendedColorType::Rgb8)
                .ok()?;
        }
        Some(PreviewImage {
            png: small,
            width,
            height,
        })
    }

    fn render_3d(
        &mut self,
        project: &Project,
        project_file: Option<&Path>,
        request: &Render3dRequest,
    ) -> Result<Rendered3d, BackendError> {
        let headless = matches!(self.gpu, Gpu::Headless(_));
        let rendered = self.render_still(project, project_file, request);
        // Without a window the scene stays for the mesh tools: everything is visible again,
        // also after a call that failed half way.
        if headless {
            if let Some(view) = self.scene.as_mut() {
                view.unhide_all();
            }
        }
        rendered
    }
}

impl RenderBackend<'_> {
    /// The work of `render_3d`.
    fn render_still(
        &mut self,
        project: &Project,
        project_file: Option<&Path>,
        request: &Render3dRequest,
    ) -> Result<Rendered3d, BackendError> {
        let started = Instant::now();
        let headless = matches!(self.gpu, Gpu::Headless(_));
        if headless {
            self.load_project_mesh(project, project_file)?;
        }
        let hair_view = HairView::of_display(request.channel).ok_or_else(|| {
            failed("the 3D viewport holds no map of this channel (normal, ao) to show on the hair")
        })?;
        let (device, queue) = self.device("Rendering the 3D viewport")?;
        let Some(view) = self.scene.as_mut().filter(|view| view.is_ready()) else {
            return Err(failed(
                "The 3D viewport of the window shows no mesh (none is loaded, or one is still \
                 loading). Drop a mesh into the window or call mesh_import, then try again.",
            ));
        };
        let scene = view.scene_arc().ok_or_else(|| failed("no scene"))?;
        let names = unique_mesh_names(&scene);

        // Which meshes the picture shows: the ones asked for, otherwise what the window
        // shows; without a window all of them.
        // An entry is a whole mesh or one material slot of it; of a mesh that is only named
        // with slots, the other slots are not drawn.
        if let Some(wanted) = &request.meshes {
            if let Some(unknown) = wanted.iter().find(|part| !names.contains(&part.mesh)) {
                return Err(BackendError::UnknownMesh {
                    name: unknown.mesh.clone(),
                    known: names,
                });
            }
            let materials = unique_material_names(&scene);
            // Check everything before anything is hidden: an error leaves the scene as it was.
            for (mesh, name) in scene.meshes.iter().zip(&names) {
                let slots = slot_names(&materials, mesh);
                for part in wanted.iter().filter(|part| part.mesh == *name) {
                    if let Some(slot) = part.slot.as_ref().filter(|slot| !slots.contains(slot)) {
                        return Err(failed(fhs_mcp::backend::unknown_slot(name, slot, &slots)));
                    }
                }
            }
            view.unhide_all();
            for (mesh, name) in scene.meshes.iter().zip(&names) {
                let parts: Vec<&MeshPart> =
                    wanted.iter().filter(|part| part.mesh == *name).collect();
                view.set_mesh_hidden(mesh.id, parts.is_empty());
                if parts.is_empty() || parts.iter().any(|part| part.slot.is_none()) {
                    continue;
                }
                let slots = slot_names(&materials, mesh);
                for ((material, _), slot) in mesh_slots(mesh).into_iter().zip(&slots) {
                    let named = parts.iter().any(|part| part.slot.as_ref() == Some(slot));
                    view.set_slot_hidden(mesh.id, material, !named);
                }
            }
        } else if headless {
            view.unhide_all();
        }
        let shown: Vec<(&Mesh, &String)> = scene
            .meshes
            .iter()
            .zip(&names)
            .filter(|(mesh, _)| !view.is_hidden(mesh.id))
            .collect();
        if shown.is_empty() {
            return Err(failed(
                "Every mesh of the scene is hidden, so the picture would be empty. Name the \
                 meshes to show with meshes.",
            ));
        }
        // What `frame` fits into the picture: the visible meshes, as the key F does; or the
        // meshes the call names as its focus (they must be among the visible ones).
        let points = match &request.focus {
            None => view.frame_points(FrameWhat::Visible),
            Some(focus) => {
                let materials = unique_material_names(&scene);
                let mut points = Vec::new();
                for part in focus {
                    let Some((mesh, _)) = shown.iter().find(|(_, name)| **name == part.mesh) else {
                        return Err(BackendError::UnknownMesh {
                            name: part.mesh.clone(),
                            known: shown.iter().map(|(_, name)| (*name).clone()).collect(),
                        });
                    };
                    match &part.slot {
                        None => points.extend(drawn_points(view, mesh)),
                        Some(slot) => {
                            let slots = slot_names(&materials, mesh);
                            let Some(at) = slots.iter().position(|name| name == slot) else {
                                return Err(failed(fhs_mcp::backend::unknown_slot(
                                    &part.mesh, slot, &slots,
                                )));
                            };
                            if mesh_slots(mesh).get(at).is_some_and(|(material, _)| {
                                view.is_slot_hidden(mesh.id, *material)
                            }) {
                                return Err(failed(format!(
                                    "the material slot \"{slot}\" of the mesh \"{}\" is not in \
                                     the picture: \"meshes\" leaves it out. Name it there too, \
                                     or drop it from \"focus\".",
                                    part.mesh
                                )));
                            }
                            points.extend(slot_points(mesh, at));
                        }
                    }
                }
                points
            }
        };
        // The box around what is drawn (without the slots that are left out).
        let bounds = corners(
            &shown
                .iter()
                .flat_map(|(mesh, _)| drawn_points(view, mesh))
                .fold(Aabb::EMPTY, Aabb::including),
        );
        let visible: Vec<String> = shown.iter().map(|(_, name)| (*name).clone()).collect();

        // The camera a view starts from: the one of the window; without a window the one a
        // freshly loaded scene has in a viewport of this shape.
        let size = [request.width, request.height];
        let aspect = request.width as f32 / request.height.max(1) as f32;
        let (base, base_light) = if headless {
            // All meshes, framed from the direction a loaded scene is first shown from.
            let all: Vec<glam::Vec3> = scene
                .meshes
                .iter()
                .flat_map(|mesh| mesh.positions.iter().copied())
                .collect();
            let mut fresh = OrbitCamera::framing(&scene.bounds);
            fresh.frame_points(&all, aspect);
            (fresh, 0.0)
        } else {
            (view.camera, view.light_yaw)
        };
        let shots: Vec<Shot> = request
            .views
            .iter()
            .map(|wanted| shot_for(wanted, &base, base_light, &points, aspect))
            .collect::<Result<_, _>>()?;

        let mut notices = Vec::new();
        let environment = match (&self.window_environment, &project.scene.hdri) {
            (Some(shown), _) => shown.clone(),
            (None, Some(name)) => {
                let (source, missing) = crate::app::project_environment(name);
                if missing {
                    notices.push(format!(
                        "The environment \"{name}\" of the project is not in the hdri folder; \
                         the built-in studio lights the scene instead."
                    ));
                }
                source
            }
            (None, None) => EnvironmentSource::Builtin,
        };
        let setup = StillSetup {
            project,
            environment,
            hair: crate::app::hair_params(&project.scene.hair),
            hair_view,
            strands: self.settings,
            anti_aliasing: match request.anti_aliasing {
                AntiAliasing3d::Off => AntiAliasing::Off,
                AntiAliasing3d::Standard => AntiAliasing::Standard,
                AntiAliasing3d::High => AntiAliasing::High,
            },
        };
        let still = self
            .still
            .get_or_insert_with(|| StillRenderer::new(&device, &queue));
        still.prepare(view, &setup).map_err(failed)?;
        notices.extend(still.take_notices());
        notices.append(&mut view.notices);
        let setup_ms = started.elapsed().as_millis() as u64;

        let rendering = Instant::now();
        let backdrop = match request.background {
            Background3d::Viewport => {
                let rgb = |colour: egui::Color32| [colour.r(), colour.g(), colour.b()];
                Backdrop::Gradient {
                    top: rgb(crate::theme::VIEWPORT_TOP),
                    bottom: rgb(crate::theme::VIEWPORT_BOTTOM),
                }
            }
            Background3d::Transparent => Backdrop::Transparent,
            Background3d::Color(colour) => Backdrop::Solid(colour),
        };
        let mut images = Vec::with_capacity(shots.len());
        for (wanted, shot) in request.views.iter().zip(&shots) {
            let mut pixels = still.render(view, shot, size).map_err(failed)?;
            still::compose(&mut pixels, size, backdrop);
            images.push(Image3d {
                name: wanted.name.clone(),
                png: encode_picture(&pixels, size, backdrop == Backdrop::Transparent)?,
                width: size[0],
                height: size[1],
                camera: CameraUsed {
                    // A number that was given comes back as given, not through radians.
                    fov: wanted.fov.unwrap_or(shot.camera.fov_y.to_degrees()),
                    ..camera_used(&shot.camera)
                },
                light_yaw: wanted.light_yaw.unwrap_or(shot.light_yaw.to_degrees()),
            });
        }
        let pictures = still.pictures();
        let environment = still.environment().to_setting().unwrap_or_default();
        let mesh_file = view
            .path
            .as_ref()
            .map(|path| path.to_string_lossy().into_owned())
            .unwrap_or_else(|| view.title.clone());
        Ok(Rendered3d {
            images,
            pictures,
            environment,
            mesh_file,
            meshes: visible,
            bounds,
            notices,
            setup_ms,
            render_ms: rendering.elapsed().as_millis() as u64,
        })
    }
}

/// The camera and light of one view of `render_3d`.
///
/// `base` is the camera the view starts from (its direction is `current`, its target and
/// distance are what `frame: false` keeps), `points` what `frame` fits into a picture of
/// the given `aspect`: the vertices of the visible meshes, with the rule of the key F
/// (`OrbitCamera::frame_points`, `3D-10`).
pub fn shot_for(
    view: &View3d,
    base: &OrbitCamera,
    base_light: f32,
    points: &[glam::Vec3],
    aspect: f32,
) -> Result<Shot, BackendError> {
    let fov = view.fov.map_or(base.fov_y, f32::to_radians);
    let camera = match view.camera {
        Camera3d::LookAt { eye, target } => OrbitCamera::looking_at(eye.into(), target.into(), fov)
            .ok_or_else(|| {
                failed("eye and target are the same point: the camera has no direction")
            })?,
        Camera3d::Direction {
            direction,
            frame,
            orbit_yaw,
            orbit_pitch,
            distance,
        } => {
            let mut camera = *base;
            camera.fov_y = fov;
            let named = match direction {
                ViewDirection::Front => Some(Direction::Front),
                ViewDirection::Back => Some(Direction::Back),
                ViewDirection::Top => Some(Direction::Top),
                ViewDirection::ThreeQuarter => Some(Direction::ThreeQuarter),
                // Named by what a figure that faces +Z shows: its left hand is on +X.
                ViewDirection::FigureLeft => Some(Direction::Right),
                ViewDirection::FigureRight => Some(Direction::Left),
                ViewDirection::Current => None,
            };
            if let Some(named) = named {
                (camera.yaw, camera.pitch) = named.angles();
            }
            camera.turn(orbit_yaw.to_radians(), orbit_pitch.to_radians());
            if frame {
                camera.frame_points(points, aspect);
            }
            camera.scale_distance(distance);
            camera
        }
    };
    Ok(Shot {
        camera,
        light_yaw: view.light_yaw.map_or(base_light, f32::to_radians),
    })
}

/// The corners of a box as an answer carries them: smallest, largest.
fn corners(bounds: &fhs_render::scene::Aabb) -> [[f32; 3]; 2] {
    [bounds.min.to_array(), bounds.max.to_array()]
}

/// The camera as the answer of `render_3d` names it.
fn camera_used(camera: &OrbitCamera) -> CameraUsed {
    CameraUsed {
        eye: camera.eye().to_array(),
        target: camera.target.to_array(),
        fov: camera.fov_y.to_degrees(),
        yaw: camera.yaw.to_degrees(),
        pitch: camera.pitch.to_degrees(),
        distance: camera.distance,
    }
}

/// Encodes a composed 3D picture: with its alpha channel, or as RGB when a background fills
/// it (a third less to compress and to send).
fn encode_picture(rgba: &[u8], size: [u32; 2], alpha: bool) -> Result<Vec<u8>, BackendError> {
    if alpha {
        return encode_png(rgba, size);
    }
    let rgb: Vec<u8> = rgba
        .chunks_exact(4)
        .flat_map(|pixel| [pixel[0], pixel[1], pixel[2]])
        .collect();
    let mut png = Vec::new();
    image::codecs::png::PngEncoder::new(&mut png)
        .write_image(&rgb, size[0], size[1], image::ExtendedColorType::Rgb8)
        .map_err(failed)?;
    Ok(png)
}

#[cfg(test)]
mod tests {
    use super::*;
    use fhs_core::{Channel, DisplayChannel};
    use std::path::PathBuf;

    const SAMPLE: &str = include_str!("../../../samples/LongHair_A.fhs.json");

    fn sample() -> Project {
        Project::from_json_str(SAMPLE).expect("sample")
    }

    fn scratch(name: &str) -> PathBuf {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/test-tmp")
            .join(name);
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("scratch folder");
        dir
    }

    /// `true` if this machine has no graphics adapter; the GPU tests then only check the
    /// message.
    fn without_gpu(error: &BackendError) -> bool {
        matches!(error, BackendError::Unavailable { .. })
    }

    /// Next to the window the application loads the file of a `mesh_import` ahead and
    /// hands the scene over; the tool then takes it instead of importing again.
    #[test]
    fn import_takes_a_scene_that_was_loaded_ahead() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../samples/HeadHair.glb");
        let mut ahead = SceneView::loading(path.clone());
        while ahead.is_loading() {
            if !ahead.poll() {
                std::thread::sleep(std::time::Duration::from_millis(2));
            }
        }
        // A mark that only this scene carries.
        ahead.light_yaw = 1.25;
        let mut scene = None;
        let meshes = RenderBackend::headless(&mut scene)
            .with_preloaded(ahead)
            .import_mesh(&path)
            .expect("the sample head loads");
        assert_eq!(meshes.len(), 5);
        assert_eq!(scene.as_ref().map(|view| view.light_yaw), Some(1.25));

        // A scene of another file is not taken for this one.
        let mut other = SceneView::loading(path.clone());
        other.path = Some(PathBuf::from("somewhere/else.glb"));
        other.light_yaw = 2.5;
        let mut scene = None;
        RenderBackend::headless(&mut scene)
            .with_preloaded(other)
            .import_mesh(&path)
            .expect("the sample head loads");
        assert_eq!(scene.as_ref().map(|view| view.light_yaw), Some(0.0));
    }

    #[test]
    fn nothing_touches_the_gpu_until_a_tool_needs_it() {
        let mut scene = None;
        let mut backend = RenderBackend::headless(&mut scene);
        assert!(matches!(backend.gpu, Gpu::Headless(None)));
        assert_eq!(backend.meshes().expect("mesh list"), Vec::new());
        let error = backend.uv_islands("Head").expect_err("no scene");
        assert!(error.to_string().contains("import a mesh first"), "{error}");
        let missing = backend
            .import_mesh(Path::new("target/does_not_exist.fbx"))
            .expect_err("missing file");
        assert!(missing.to_string().contains("does not exist"), "{missing}");
        assert!(matches!(backend.gpu, Gpu::Headless(None)));
    }

    #[test]
    fn export_without_a_folder_says_so() {
        let mut scene = None;
        let mut backend = RenderBackend::headless(&mut scene);
        let mut project = sample();
        project.bake.out.clear();
        let error = backend.export(&project, "x", &[0]).expect_err("no folder");
        assert!(error.to_string().contains("output folder"), "{error}");
    }

    #[test]
    fn the_bake_identity_ignores_what_only_the_export_needs() {
        let project = sample();
        let mut other = project.clone();
        other.bake.out = "elsewhere".into();
        other.bake.fmt = fhs_core::model::BakeFormat::Tga;
        other.bake.pattern = "X_{project}{suffix}".into();
        other.bake.suffix.albedo = "_BC".into();
        assert_eq!(bake_identity(&project), bake_identity(&other));
        other.bake.res = 1024;
        assert_ne!(bake_identity(&project), bake_identity(&other));
        let mut edited = project.clone();
        edited.materials[0].cards[0].cx += 0.1;
        assert_ne!(bake_identity(&project), bake_identity(&edited));
    }

    #[test]
    fn preview_bake_and_export_run_on_a_device_without_a_window() {
        let mut scene = None;
        let mut backend = RenderBackend::headless(&mut scene);
        let mut project = sample();
        let request = PreviewRequest {
            channel: DisplayChannel::Shaded,
            size: 256,
            quality: Quality::Render,
            material: 0,
        };
        let image = match backend.render_preview(&project, &request) {
            Ok(image) => image,
            Err(error) if without_gpu(&error) => {
                assert!(error.to_string().contains("graphics adapter"), "{error}");
                return;
            }
            Err(error) => panic!("{error}"),
        };
        assert_eq!((image.width, image.height), (256, 128));
        let decoded = image::load_from_memory(&image.png)
            .expect("a PNG file")
            .into_rgba8();
        assert_eq!(decoded.dimensions(), (256, 128));
        // There is hair in the picture and nothing outside the cards.
        assert!(decoded.pixels().any(|p| p[3] == 255));
        assert!(decoded.pixels().any(|p| p[3] == 0));

        // Bake three channels small, then export: the files come from the cache.
        project.bake.res = 256;
        project.bake.ss = 1;
        project.bake.pad = 2;
        for channel in Channel::ALL {
            *project.bake.ch.get_mut(channel) =
                matches!(channel, Channel::Albedo | Channel::Alpha | Channel::Id);
        }
        let summaries = backend.bake(&project, &[0]).expect("bake");
        assert_eq!(summaries.len(), 1);
        let summary = &summaries[0];
        assert_eq!(
            (summary.material.as_str(), summary.name.as_str()),
            ("m1", "ID_01")
        );
        assert_eq!((summary.width, summary.height), (256, 128));
        assert_eq!(
            summary.channels,
            vec![Channel::Albedo, Channel::Alpha, Channel::Id]
        );
        let out = scratch("backend_export");
        project.bake.out = out.to_string_lossy().into_owned();
        let files = backend.export(&project, "Check", &[0]).expect("export");
        let names: Vec<String> = files
            .iter()
            .map(|f| f.path.file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        assert_eq!(
            names,
            [
                "T_Check_ID_01_A.png",
                "T_Check_ID_01_O.png",
                "T_Check_ID_01_ID.png"
            ]
        );
        for file in &files {
            assert!(file.path.is_file(), "{}", file.path.display());
            assert_eq!((file.width, file.height), (256, 128));
        }
        // A changed project is baked anew by the export itself.
        project.materials[0].cards[0].cx += 0.05;
        project.bake.pattern = "T2_{project}{suffix}".into();
        let again = backend
            .export(&project, "Check", &[0])
            .expect("export after an edit");
        assert_eq!(again.len(), 3);
        assert!(out.join("T2_Check_ID_01_A.png").is_file());

        // `MAT-7`: a second material ID is a texture set of its own, in its own size and
        // with its name in the file names. One of the two comes from the cache of a bake,
        // the other is baked by the export.
        project.bake.pattern = "T_{project}{suffix}".into();
        project.materials.push(fhs_core::Material {
            id: "m2".into(),
            name: "Fringe".into(),
            ratio: 1.0,
            ..Default::default()
        });
        let card = project.materials[0].cards.remove(3);
        project.materials[1].cards.push(card);
        let summaries = backend
            .bake(&project, &[1])
            .expect("bake of one material ID");
        assert_eq!(summaries.len(), 1);
        assert_eq!((summaries[0].width, summaries[0].height), (256, 256));
        assert_eq!(summaries[0].name, "Fringe");
        let both = backend
            .export(&project, "Check", &[0, 1])
            .expect("export of both");
        let names: Vec<String> = both
            .iter()
            .map(|f| f.path.file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        assert_eq!(
            names,
            [
                "T_Check_ID_01_A.png",
                "T_Check_ID_01_O.png",
                "T_Check_ID_01_ID.png",
                "T_Check_Fringe_A.png",
                "T_Check_Fringe_O.png",
                "T_Check_Fringe_ID.png"
            ]
        );
        assert_eq!((both[0].width, both[0].height), (256, 128));
        assert_eq!((both[3].width, both[3].height), (256, 256));
        assert_eq!(both[3].material, "m2");
        assert!(both.iter().all(|file| file.path.is_file()));
        let preview = backend
            .render_preview(
                &project,
                &PreviewRequest {
                    material: 1,
                    ..request
                },
            )
            .expect("preview of the second material ID");
        assert_eq!((preview.width, preview.height), (256, 256));
        let missing = backend
            .bake(&project, &[7])
            .expect_err("no such material ID");
        assert!(
            missing.to_string().contains("no material ID number 7"),
            "{missing}"
        );
    }

    // ------------------------------------------------------------------ render_3d (`MCP-4`)

    fn repo(file: &str) -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../samples")
            .join(file)
    }

    fn loaded(path: &Path) -> SceneView {
        let mut view = SceneView::loading(path.to_owned());
        while view.is_loading() {
            if !view.poll() {
                std::thread::sleep(std::time::Duration::from_millis(2));
            }
        }
        assert!(view.is_ready(), "{} loads", path.display());
        view
    }

    fn direction(direction: ViewDirection, frame: bool) -> Camera3d {
        Camera3d::Direction {
            direction,
            frame,
            orbit_yaw: 0.0,
            orbit_pitch: 0.0,
            distance: 1.0,
        }
    }

    fn view_3d(name: &str, camera: Camera3d) -> View3d {
        View3d {
            name: name.to_owned(),
            camera,
            fov: None,
            light_yaw: None,
        }
    }

    fn request_3d(size: [u32; 2], views: Vec<View3d>) -> Render3dRequest {
        Render3dRequest {
            width: size[0],
            height: size[1],
            anti_aliasing: AntiAliasing3d::Standard,
            channel: fhs_core::DisplayChannel::Shaded,
            background: Background3d::Transparent,
            meshes: None,
            focus: None,
            views,
        }
    }

    fn decoded(image: &Image3d) -> Vec<u8> {
        let picture = image::load_from_memory(&image.png)
            .expect("a PNG file")
            .into_rgba8();
        assert_eq!(picture.dimensions(), (image.width, image.height));
        picture.into_raw()
    }

    /// Share of the pixels in which two pictures differ by more than `levels` in a channel.
    fn share_apart(a: &[u8], b: &[u8], levels: u8) -> f64 {
        assert_eq!(a.len(), b.len());
        let apart = a
            .chunks_exact(4)
            .zip(b.chunks_exact(4))
            .filter(|(a, b)| a.iter().zip(*b).any(|(a, b)| a.abs_diff(*b) > levels))
            .count();
        apart as f64 / (a.len() / 4) as f64
    }

    /// The cameras of the named views, without a graphics card.
    #[test]
    fn the_views_of_render_3d_place_the_camera() {
        let bounds = Aabb {
            min: glam::Vec3::new(-1.0, 0.0, -1.0),
            max: glam::Vec3::new(1.0, 2.0, 1.0),
        };
        // The window's camera: somewhere else, looking at something else, light turned.
        let mut base = OrbitCamera::framing(&bounds);
        base.target = glam::Vec3::new(5.0, 5.0, 5.0);
        base.yaw = 1.0;
        base.pitch = -0.4;
        base.distance = 42.0;
        // What is visible: the corners of the box.
        let points: Vec<glam::Vec3> = (0..8)
            .map(|i| {
                let pick = |bit: u32, low: f32, high: f32| if i & bit == 0 { low } else { high };
                glam::Vec3::new(
                    pick(1, bounds.min.x, bounds.max.x),
                    pick(2, bounds.min.y, bounds.max.y),
                    pick(4, bounds.min.z, bounds.max.z),
                )
            })
            .collect();
        let shot = |view: &View3d| shot_for(view, &base, 0.5, &points, 1.6).expect("a camera");
        let eye_axis = |shot: &Shot| (shot.camera.eye() - shot.camera.target).normalize();
        let close = |a: glam::Vec3, b: glam::Vec3| (a - b).length() < 1e-3;

        // A named view is framed with the rule of the key F, whatever the window's camera
        // did: it looks at the middle of what is visible from the distance `frame_points`
        // gives, which is much closer than fitting the sphere around it (`focus_in`).
        let front = shot(&view_3d("front", direction(ViewDirection::Front, true)));
        assert!(close(eye_axis(&front), glam::Vec3::Z));
        assert!(close(front.camera.target, bounds.center()));
        let mut fitted = base;
        (fitted.yaw, fitted.pitch) = (0.0, 0.0);
        fitted.frame_points(&points, 1.6);
        assert_eq!(front.camera.distance, fitted.distance);
        let mut framed = base;
        framed.focus_in(&bounds, 1.6);
        assert!(front.camera.distance < 0.8 * framed.distance);
        assert_eq!(front.light_yaw, 0.5, "the light of the window");
        assert!(close(
            eye_axis(&shot(&view_3d("b", direction(ViewDirection::Back, true)))),
            -glam::Vec3::Z
        ));
        assert!(close(
            eye_axis(&shot(&view_3d(
                "l",
                direction(ViewDirection::FigureLeft, true)
            ))),
            glam::Vec3::X
        ));
        assert!(close(
            eye_axis(&shot(&view_3d(
                "r",
                direction(ViewDirection::FigureRight, true)
            ))),
            -glam::Vec3::X
        ));
        let top = shot(&view_3d("t", direction(ViewDirection::Top, true)));
        assert_eq!(top.camera.pitch, OrbitCamera::PITCH_LIMIT);

        // `current` without framing is the window's camera itself.
        let current = shot(&view_3d("c", direction(ViewDirection::Current, false)));
        assert_eq!(
            (
                current.camera.yaw,
                current.camera.pitch,
                current.camera.distance
            ),
            (1.0, -0.4, 42.0)
        );
        assert_eq!(current.camera.target, base.target);

        // Turned, closer, another lens, another light.
        let mut turned = view_3d(
            "turned",
            Camera3d::Direction {
                direction: ViewDirection::Front,
                frame: true,
                orbit_yaw: 90.0,
                orbit_pitch: 30.0,
                distance: 0.5,
            },
        );
        turned.fov = Some(30.0);
        turned.light_yaw = Some(90.0);
        let turned = shot(&turned);
        assert!((turned.camera.yaw - std::f32::consts::FRAC_PI_2).abs() < 1e-6);
        assert!((turned.camera.pitch - 30f32.to_radians()).abs() < 1e-6);
        assert!((turned.camera.fov_y - 30f32.to_radians()).abs() < 1e-6);
        assert!((turned.light_yaw - std::f32::consts::FRAC_PI_2).abs() < 1e-6);
        // A narrower lens stands further away; the factor halves that distance.
        let mut narrow = base;
        (narrow.yaw, narrow.pitch) = (turned.camera.yaw, turned.camera.pitch);
        narrow.fov_y = 30f32.to_radians();
        narrow.frame_points(&points, 1.6);
        assert!((turned.camera.distance - narrow.distance * 0.5).abs() < 1e-4);
        assert!(narrow.distance > fitted.distance);

        // A free camera stands where it is put; the answer names it.
        let free = shot(&view_3d(
            "free",
            Camera3d::LookAt {
                eye: [0.0, 1.5, 3.0],
                target: [0.0, 1.0, 0.0],
            },
        ));
        let used = camera_used(&free.camera);
        for (found, wanted) in used.eye.iter().zip([0.0, 1.5, 3.0]) {
            assert!((found - wanted).abs() < 1e-5, "{:?}", used.eye);
        }
        assert_eq!(used.target, [0.0, 1.0, 0.0]);
        assert!((used.fov - 45.0).abs() < 1e-4);
        let same_point = view_3d(
            "x",
            Camera3d::LookAt {
                eye: [1.0; 3],
                target: [1.0; 3],
            },
        );
        let error = shot_for(&same_point, &base, 0.0, &points, 1.0).expect_err("no direction");
        assert!(error.to_string().contains("same point"), "{error}");
    }

    /// Without a window an opened project brings its mesh, as in the window (decided
    /// 2026-12-22): the mesh tools know it without a `mesh_import`. No graphics device is
    /// needed for that, and next to a window nothing happens.
    #[test]
    fn a_project_opened_without_a_window_brings_its_mesh() {
        let project_file = repo("LongHair_A.fhs.json");
        let project = sample();
        let mut scene = None;
        let mut backend = RenderBackend::headless(&mut scene);
        assert_eq!(backend.meshes().expect("mesh list"), Vec::new());
        // The answer names the meshes of the project, so nobody has to infer that it loaded.
        let opened = backend.project_opened(&project, Some(&project_file));
        assert_eq!(opened.note, None);
        assert_eq!(opened.meshes.as_ref().map(Vec::len), Some(5));
        assert_eq!(opened.meshes.unwrap()[0], "SM_Head");
        let meshes = backend.meshes().expect("mesh list");
        assert_eq!(meshes.len(), 5);
        assert_eq!(meshes[0].name, "SM_Head");
        assert_eq!(backend.uv_islands("SM_Head").expect("islands").len(), 1);
        assert!(
            matches!(backend.gpu, Gpu::Headless(None)),
            "no graphics device yet"
        );

        // The same project again: nothing is loaded twice (the scene keeps its mark).
        if let Some(view) = backend.scene.as_mut() {
            view.light_yaw = 1.5;
        }
        assert_eq!(
            backend.project_opened(&project, Some(&project_file)).note,
            None
        );
        assert_eq!(backend.scene.as_ref().map(|view| view.light_yaw), Some(1.5));

        // A project whose mesh is missing opens without a scene and says so; one that
        // names none opens without a scene and without a note.
        let mut missing = project.clone();
        missing.scene.mesh_file = "NoSuchHead.glb".into();
        let opened = backend.project_opened(&missing, Some(&project_file));
        assert_eq!(opened.meshes, Some(Vec::new()));
        let note = opened.note.expect("a note");
        assert!(
            note.contains("The mesh file \"NoSuchHead.glb\" of the project was not found")
                && note.contains("mesh_import"),
            "{note}"
        );
        assert_eq!(backend.meshes().expect("mesh list"), Vec::new());
        backend.project_opened(&project, Some(&project_file));
        assert_eq!(backend.meshes().expect("mesh list").len(), 5);
        let mut none = project.clone();
        none.scene.mesh_file.clear();
        assert_eq!(
            backend.project_opened(&none, Some(&project_file)),
            OpenedScene {
                note: None,
                meshes: Some(Vec::new()),
            }
        );
        assert_eq!(backend.meshes().expect("mesh list"), Vec::new());
        drop(backend);
        assert!(scene.is_none());

        // Next to a window the window loads the mesh (`App::answer_mcp`); the backend only
        // says that it is on its way, or that the file is missing.
        let Ok(gpu) = HeadlessGpu::new() else { return };
        let mut scene = None;
        let mut backend = RenderBackend::shared(
            &gpu.device,
            &gpu.queue,
            &mut scene,
            BakeCache::default(),
            StrandSettings::default(),
        );
        let opened = backend.project_opened(&project, Some(&project_file));
        assert_eq!(opened.meshes, None);
        assert!(opened
            .note
            .is_some_and(|note| note.contains("The window is loading the mesh")),);
        let opened = backend.project_opened(&missing, Some(&project_file));
        assert!(
            opened.note.is_some_and(
                |note| note.contains("was not found") && note.contains("keeps the scene")
            )
        );
        drop(backend);
        assert!(scene.is_none());
    }

    /// The preview a rendering tool sends next to a file: the same picture, smaller, with
    /// its alpha channel if it has one.
    #[test]
    fn a_png_is_shrunk_to_a_preview() {
        let mut scene = None;
        let mut backend = RenderBackend::headless(&mut scene);
        // Left half red and opaque, right half empty.
        let (width, height) = (800u32, 500u32);
        let rgba: Vec<u8> = (0..width * height)
            .flat_map(|i| {
                if i % width < width / 2 {
                    [200, 0, 0, 255]
                } else {
                    [0, 0, 0, 0]
                }
            })
            .collect();
        let png = encode_png(&rgba, [width, height]).expect("png");
        let small = backend.shrink_png(&png, 512).expect("a preview");
        assert_eq!((small.width, small.height), (512, 320));
        let picture = image::load_from_memory(&small.png)
            .expect("png")
            .into_rgba8();
        assert_eq!(picture.dimensions(), (512, 320));
        assert_eq!(picture.get_pixel(10, 10).0, [200, 0, 0, 255]);
        assert_eq!(picture.get_pixel(500, 300).0[3], 0);
        // A picture without alpha stays RGB.
        let opaque = encode_picture(&rgba, [width, height], false).expect("png");
        let small = backend.shrink_png(&opaque, 256).expect("a preview");
        assert_eq!((small.width, small.height), (256, 160));
        let picture = image::load_from_memory(&small.png).expect("png");
        assert!(!picture.color().has_alpha());
        assert!(backend.shrink_png(b"not a png", 256).is_none());
        assert!(matches!(backend.gpu, Gpu::Headless(None)));
    }

    /// A project without a mesh, or with one that is not there, is answered with a message
    /// before any graphics device is created.
    #[test]
    fn render_3d_without_a_mesh_says_so() {
        let request = request_3d(
            [64, 64],
            vec![view_3d("v", direction(ViewDirection::Front, true))],
        );
        let mut scene = None;
        let mut backend = RenderBackend::headless(&mut scene);
        let mut project = sample();
        project.scene.mesh_file.clear();
        let error = backend
            .render_3d(&project, Some(&repo("LongHair_A.fhs.json")), &request)
            .expect_err("no mesh");
        assert!(
            error.to_string().contains("The project names no mesh")
                && error.to_string().contains("mesh_import"),
            "{error}"
        );

        project.scene.mesh_file = "NoSuchHead.glb".into();
        let error = backend
            .render_3d(&project, Some(&repo("LongHair_A.fhs.json")), &request)
            .expect_err("missing file");
        assert!(
            error
                .to_string()
                .contains("The mesh file \"NoSuchHead.glb\" of the project was not found"),
            "{error}"
        );
        // Without a project file there is nothing to look next to.
        let error = backend
            .render_3d(&project, None, &request)
            .expect_err("missing file");
        assert!(error.to_string().contains("was not found"), "{error}");
        assert!(matches!(backend.gpu, Gpu::Headless(None)));
        drop(backend);
        assert!(scene.is_none());

        // Next to a window that shows no mesh.
        let Ok(gpu) = HeadlessGpu::new() else { return };
        let mut scene = None;
        let mut backend = RenderBackend::shared(
            &gpu.device,
            &gpu.queue,
            &mut scene,
            BakeCache::default(),
            StrandSettings::default(),
        );
        let error = backend
            .render_3d(&sample(), None, &request)
            .expect_err("no scene in the window");
        assert!(error.to_string().contains("shows no mesh"), "{error}");
    }

    /// The heart of `MCP-4`: `render_3d` is the picture the window shows once it stands
    /// still. The window is played here as `app.rs` drives its renderer, frame by frame
    /// (one channel of the live maps per frame, refinement once nothing changes); the
    /// tool renders a twin of that scene on the same device. The two pictures are the same
    /// bytes. Then the same view without a window, from the project file alone and with
    /// the camera of the answer: the same picture again.
    #[test]
    fn render_3d_is_the_standing_picture_of_the_window() {
        use fhs_render::hair::LiveMapSettings;
        use fhs_render::render::ViewportRenderer;

        let Ok(gpu) = HeadlessGpu::new() else { return };
        let project_file = repo("LongHair_A.fhs.json");
        let project = Project::load(&project_file).expect("sample");
        let size = [400u32, 300];
        let aspect = size[0] as f32 / size[1] as f32;

        // The window: the scene of the project, the camera turned by the user, the light
        // rotated, one mesh hidden with H, another one selected.
        let mut window = loaded(&repo("HeadHair.glb"));
        window.apply_project_shading(&project.scene);
        let scene = window.scene_arc().expect("ready");
        window.frame(FrameWhat::Visible, aspect);
        window.camera.yaw = 2.5;
        window.camera.pitch = 0.2;
        window.camera.distance *= 0.8;
        window.light_yaw = 0.7;
        let names = unique_mesh_names(&scene);
        let hidden = names
            .iter()
            .position(|n| n == "Hair_Flyaways")
            .expect("mesh");
        window.set_mesh_hidden(scene.meshes[hidden].id, true);

        let (environment, missing) =
            crate::app::project_environment(project.scene.hdri.as_deref().unwrap_or(""));
        assert!(!missing);
        let mut renderer = ViewportRenderer::new(&gpu.device, &gpu.queue, environment);
        renderer.set_hair_params(crate::app::hair_params(&project.scene.hair));
        renderer.set_hair_map_settings(LiveMapSettings {
            strands: StrandSettings::default(),
            ..LiveMapSettings::default()
        });
        renderer.set_anti_aliasing(AntiAliasing::Standard);
        let mut frames = 0;
        loop {
            renderer.poll_background(Some(&mut window));
            renderer.set_hair_slots(&window.hair_slots(&project));
            renderer.update_hair_maps(&project, 3);
            renderer.render(&mut window, size, None);
            frames += 1;
            let busy = renderer.work_pending()
                || window.textures_pending()
                || renderer.hair_maps_pending()
                || renderer.refining();
            if !busy {
                break;
            }
            assert!(frames < 100_000, "the window never comes to rest");
            if renderer.work_pending() || renderer.hair_maps_pending() {
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
        }
        assert_eq!(renderer.refine_progress(), (16, 16));
        let (mut expected, read) = renderer.read_output().expect("read back");
        assert_eq!(read, size);
        assert!(expected.chunks_exact(4).any(|p| p[3] == 255));
        assert!(expected.chunks_exact(4).any(|p| p[3] == 0));
        still::compose(&mut expected, size, Backdrop::Transparent);

        // The tool next to this window: a twin of the scene, the device of the window.
        let window_camera = window.camera;
        let mut twin = window.twin();
        let mut backend = RenderBackend::shared(
            &gpu.device,
            &gpu.queue,
            &mut twin,
            BakeCache::default(),
            StrandSettings::default(),
        );
        let request = request_3d(
            size,
            vec![
                view_3d("window", direction(ViewDirection::Current, false)),
                view_3d("front", direction(ViewDirection::Front, true)),
            ],
        );
        let rendered = backend
            .render_3d(&project, Some(&project_file), &request)
            .expect("a picture");
        assert_eq!(rendered.pictures, 16);
        assert_eq!(rendered.environment, "");
        assert_eq!(rendered.meshes.len(), names.len() - 1);
        assert!(!rendered.meshes.contains(&"Hair_Flyaways".to_owned()));
        assert_eq!(rendered.images.len(), 2);
        let from_tool = decoded(&rendered.images[0]);
        assert_eq!(
            share_apart(&from_tool, &expected, 0),
            0.0,
            "render_3d and the window show the same bytes"
        );
        let used = rendered.images[0].camera;
        assert_eq!(used.eye, window_camera.eye().to_array());
        assert!((rendered.images[0].light_yaw - 0.7f32.to_degrees()).abs() < 1e-4);
        // Another view is another picture.
        let front = decoded(&rendered.images[1]);
        assert!(share_apart(&front, &expected, 8) > 0.05);
        drop(backend);
        // The window was not touched: its camera, its hidden mesh.
        assert_eq!(window.camera.yaw, 2.5);
        assert!(window.is_hidden(scene.meshes[hidden].id));

        // Without a window: the project file alone, the camera and the light of the answer,
        // the meshes the window showed. A device of its own, the mesh loaded anew.
        let mut scene = None;
        let mut headless = RenderBackend::headless(&mut scene);
        let mut again = view_3d(
            "again",
            Camera3d::LookAt {
                eye: used.eye,
                target: used.target,
            },
        );
        again.fov = Some(used.fov);
        again.light_yaw = Some(rendered.images[0].light_yaw);
        let mut request = request_3d(size, vec![again]);
        request.meshes = Some(rendered.meshes.iter().map(MeshPart::whole).collect());
        let repeated = headless
            .render_3d(&project, Some(&project_file), &request)
            .expect("a picture without a window");
        let repeated_pixels = decoded(&repeated.images[0]);
        // The camera went through degrees and a look-at: the last bit of its matrix may
        // differ, and with it single pixels on edges.
        let apart = share_apart(&repeated_pixels, &expected, 2);
        assert!(apart < 0.002, "{apart}");
        // The same call again is the same file, byte for byte; and the scene it loaded
        // serves the mesh tools, with every mesh visible again.
        let once_more = headless
            .render_3d(&project, Some(&project_file), &request)
            .expect("a picture");
        assert_eq!(once_more.images[0].png, repeated.images[0].png);
        let listed = headless.meshes().expect("mesh list");
        assert_eq!(listed.len(), names.len());
        assert!(listed.iter().all(|mesh| mesh.visible));

        // On the gradient of the window the picture is opaque, and the hair controls of
        // the call (unlit) change it.
        let mut on_gradient = request.clone();
        on_gradient.background = Background3d::Viewport;
        let lit = headless
            .render_3d(&project, Some(&project_file), &on_gradient)
            .expect("a picture");
        let lit_pixels = decoded(&lit.images[0]);
        assert!(lit_pixels.chunks_exact(4).all(|p| p[3] == 255));
        let top_row = &lit_pixels[..4];
        assert_eq!(top_row[..3], [0x16, 0x16, 0x16]);
        let mut unlit_project = project.clone();
        unlit_project.scene.hair.unlit = true;
        let unlit = headless
            .render_3d(&unlit_project, Some(&project_file), &on_gradient)
            .expect("a picture");
        assert!(share_apart(&decoded(&unlit.images[0]), &lit_pixels, 8) > 0.02);

        // The figure's own sides by name: `figure_left` is the camera on +X. `focus` frames
        // one mesh while the others stay in the picture, which brings the camera closer;
        // the answer names the box around what is visible.
        let mut sides = request_3d(
            size,
            vec![
                view_3d("l", direction(ViewDirection::FigureLeft, true)),
                view_3d("r", direction(ViewDirection::FigureRight, true)),
            ],
        );
        let both = headless
            .render_3d(&project, Some(&project_file), &sides)
            .expect("pictures");
        assert_ne!(both.images[0].png, both.images[1].png);
        assert!((both.images[0].camera.yaw - 90.0).abs() < 1e-3);
        assert!((both.images[1].camera.yaw + 90.0).abs() < 1e-3);
        assert!(both.bounds[0][1] < both.bounds[1][1]);
        let part = |mesh: &str, slot: Option<&str>| MeshPart {
            mesh: mesh.to_owned(),
            slot: slot.map(str::to_owned),
        };
        sides.focus = Some(vec![part("Hair_Fringe", None)]);
        let focused = headless
            .render_3d(&project, Some(&project_file), &sides)
            .expect("pictures");
        assert!(focused.images[0].camera.distance < 0.7 * both.images[0].camera.distance);
        assert_eq!(
            focused.meshes.len(),
            names.len(),
            "the others are still drawn"
        );
        // The fringe mesh also carries side strips in a second slot: the slot of the fringe
        // alone is a smaller thing to frame (found by the probe with an agent).
        sides.focus = Some(vec![part("Hair_Fringe", Some("M_Hair_Fringe"))]);
        let slot = headless
            .render_3d(&project, Some(&project_file), &sides)
            .expect("pictures");
        assert!(slot.images[0].camera.distance < 0.8 * focused.images[0].camera.distance);
        assert!(slot.images[0].camera.target[1] > focused.images[0].camera.target[1]);
        let listed = headless.meshes().expect("mesh list");
        let fringe = listed
            .iter()
            .find(|m| m.name == "Hair_Fringe")
            .expect("mesh");
        assert_eq!(fringe.slot_bounds.len(), fringe.slots.len());
        assert!(
            fringe.slot_bounds[0][0][1] > fringe.bounds[0][1],
            "{fringe:?}"
        );
        // `meshes` can name a single slot: the fringe without the side strips of its mesh.
        // The picture differs, the box around what is drawn is the one of the slot, and the
        // scene shows everything again afterwards.
        let mut only = request_3d(
            size,
            vec![view_3d("f", direction(ViewDirection::Front, false))],
        );
        only.meshes = Some(vec![
            MeshPart::whole("SM_Head"),
            MeshPart::whole("Hair_Fringe"),
        ]);
        let whole = headless
            .render_3d(&project, Some(&project_file), &only)
            .expect("pictures");
        only.meshes = Some(vec![
            MeshPart::whole("SM_Head"),
            MeshPart::slot("Hair_Fringe", "M_Hair_Fringe"),
        ]);
        let without_sides = headless
            .render_3d(&project, Some(&project_file), &only)
            .expect("pictures");
        assert_eq!(without_sides.meshes, ["SM_Head", "Hair_Fringe"]);
        assert_eq!(without_sides.images[0].camera, whole.images[0].camera);
        assert!(
            share_apart(
                &decoded(&whole.images[0]),
                &decoded(&without_sides.images[0]),
                8
            ) > 0.002
        );
        only.meshes = Some(vec![MeshPart::slot("Hair_Fringe", "M_Hair_Fringe")]);
        only.views = vec![view_3d("f", direction(ViewDirection::Front, true))];
        let alone = headless
            .render_3d(&project, Some(&project_file), &only)
            .expect("pictures");
        assert_eq!(alone.bounds, fringe.slot_bounds[0]);
        assert!(alone.images[0].camera.distance < 0.8 * whole.images[0].camera.distance);
        only.focus = Some(vec![MeshPart::slot("Hair_Fringe", "M_Hair")]);
        let error = headless
            .render_3d(&project, Some(&project_file), &only)
            .expect_err("a slot that is left out cannot be framed");
        assert!(
            error.to_string().contains("is not in the picture"),
            "{error}"
        );
        only.focus = None;
        only.meshes = Some(vec![MeshPart::slot("Hair_Fringe", "M_Head")]);
        let error = headless
            .render_3d(&project, Some(&project_file), &only)
            .expect_err("unknown slot");
        assert!(
            error
                .to_string()
                .contains("has no material slot \"M_Head\""),
            "{error}"
        );
        assert!(headless
            .meshes()
            .expect("mesh list")
            .iter()
            .all(|m| m.visible));

        sides.focus = Some(vec![part("Hair_Fringe", Some("M_Head"))]);
        let error = headless
            .render_3d(&project, Some(&project_file), &sides)
            .expect_err("unknown slot");
        assert_eq!(
            error.to_string(),
            "the mesh \"Hair_Fringe\" has no material slot \"M_Head\" (its slots: \
             M_Hair_Fringe, M_Hair; see mesh_list)"
        );
        sides.focus = Some(vec![part("Beard", None)]);
        let error = headless
            .render_3d(&project, Some(&project_file), &sides)
            .expect_err("unknown mesh");
        assert!(
            error.to_string().contains("there is no mesh \"Beard\""),
            "{error}"
        );

        // A mesh that is not in the scene, and a picture too large for the renderer.
        let mut unknown = request.clone();
        unknown.meshes = Some(vec![MeshPart::whole("Beard")]);
        let error = headless
            .render_3d(&project, Some(&project_file), &unknown)
            .expect_err("unknown mesh");
        assert!(
            error.to_string().contains("there is no mesh \"Beard\""),
            "{error}"
        );
        let mut huge = request.clone();
        huge.width = 9000;
        let error = headless
            .render_3d(&project, Some(&project_file), &huge)
            .expect_err("too large");
        assert!(error.to_string().contains("between 16 and"), "{error}");
    }

    #[test]
    fn meshes_list_their_material_slots() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../samples/HeadHair.glb");
        let mut scene = None;
        let meshes = RenderBackend::headless(&mut scene)
            .import_mesh(&path)
            .expect("the sample head loads");
        let fringe = meshes
            .iter()
            .find(|mesh| mesh.name == "Hair_Fringe")
            .expect("the fringe mesh");
        assert_eq!(fringe.slots, ["M_Hair_Fringe", "M_Hair"]);
        assert_eq!(fringe.material, "M_Hair_Fringe");
        assert_eq!(meshes[0].slots, ["M_Head"]);
    }
}
