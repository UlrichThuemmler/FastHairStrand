// Source: MeshInspector, src/app.rs (MIT, same author).
// Adapted for FastHairStrand: the frame pacing, window tracking and the polling of
// background work are taken over; the layout (top bar, side panels, UV work area and 3D
// viewport with a divider, status bar) is new and follows `mockup/index.html`.

//! Application state and layout. Top bar, panels, UV work area and 3D viewport meet here.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use egui::{Align2, Color32, FontId, Sense, Stroke, StrokeKind};
use fhs_render::hair::{HairParams, HairView, LiveMapSettings};
use fhs_render::render::environment::EnvironmentSource;
use fhs_render::render::ViewportRenderer;
use fhs_render::scene::{MaterialId, MeshId};
use fhs_render::view::{
    unique_mesh_names, FrameWhat, HairSlot, LoadState, SceneView, ShadingGroup,
};

use fhs_core::{Clipboard, Command, HairLook, MeshShading, Orient, PresetLibrary, Project};
use fhs_mcp::{HttpOptions, HttpRequest, HttpServer, McpService};
use fhs_render::strands::StrandSettings;

use crate::bench::DragBench;
use crate::editor::mesh_uv::MeshUvData;
use crate::editor::{UvEditor, WorkArea};
use crate::i18n::{self, format_count, tr};
use crate::mcp_backend::{BakeCache, RenderBackend};
use crate::panels::bake::BakeContext;
use crate::panels::cards_outliner::CardsOutliner;
use crate::panels::{self, doc::DocTab, PanelState};
use crate::samples::{self, Sample};
use crate::session::{Focus, Mode, Note, Session, Tool, PROJECT_EXTENSION};
use crate::settings::{self, Settings};
use crate::state::{PropertyTab, RenderChannel, UiState, ViewMode};
use crate::theme;
use crate::ui::confirm_delete;
use crate::ui::hdri_picker::HdriPicker;
use crate::ui::help;
use crate::ui::mcp_info;
use crate::ui::notices::Notices;
use crate::ui::sample_picker::{self, SamplePicker};
use crate::ui::status_bar::{self, Status};
use crate::ui::top_bar::{self, Action, TopBar};
use crate::ui::unsaved::{self, Answer};
use crate::viewport::hair_bar::{HairBarFrame, HairControl};
use crate::viewport::material_panel::{MaterialPanelFrame, SlotAction};
use crate::viewport::mesh_outliner::{self, MeshOutliner};
use crate::viewport::{Frame3d, Viewport3d};

/// So long after the last change of window position or size the 3D scene is not rendered
/// anew. Windows drags the window in a modal loop; every present blocks there and makes
/// the frame stutter behind the cursor.
const GEOMETRY_SETTLE_SECONDS: f64 = 0.15;
/// Width of the divider between UV work area and 3D viewport.
const SPLITTER_WIDTH: f32 = 6.0;

/// Pause between two mesh files given on the command line.
const QUEUED_LOAD_PAUSE_SECONDS: f64 = 1.0;

const MODEL_EXTENSIONS: [&str; 3] = ["fbx", "gltf", "glb"];
/// How long the live maps of the hair shader are kept while no hair is on screen (3D
/// viewport closed with F1, no mesh in PBR-Hair). Switching back within this time shows
/// the hair at once; after it the textures are freed.
const HAIR_MAPS_KEEP_SECONDS: f64 = 30.0;

/// Limits the frame rate to the monitor frequency, because presenting runs without VSync
/// (see `GraphicsFlags` in `main.rs`). egui only draws on demand, so idling costs nothing;
/// while orbiting there would otherwise be as many frames as mouse events arrive.
struct FramePacer {
    interval: Duration,
    last_frame: Instant,
}

impl FramePacer {
    fn new() -> Self {
        let hz = primary_refresh_hz().unwrap_or(60.0);
        log::info!("Bildrate begrenzt auf {hz:.0} Hz (Monitor)");
        Self {
            interval: Duration::from_secs_f64(1.0 / hz),
            last_frame: Instant::now(),
        }
    }

    /// Waits for the rest of the frame interval. Not while the window is moved — there
    /// every millisecond counts that the move loop of Windows is not blocked.
    fn pace(&mut self, window_moving: bool) {
        let elapsed = self.last_frame.elapsed();
        if !window_moving && elapsed < self.interval {
            std::thread::sleep(self.interval - elapsed);
        }
        self.last_frame = Instant::now();
    }
}

/// Refresh rate of the primary monitor through GDI (`GetDeviceCaps(VREFRESH)`).
#[cfg(windows)]
fn primary_refresh_hz() -> Option<f64> {
    #[link(name = "user32")]
    extern "system" {
        fn GetDC(hwnd: *mut core::ffi::c_void) -> *mut core::ffi::c_void;
        fn ReleaseDC(hwnd: *mut core::ffi::c_void, hdc: *mut core::ffi::c_void) -> i32;
    }
    #[link(name = "gdi32")]
    extern "system" {
        fn GetDeviceCaps(hdc: *mut core::ffi::c_void, index: i32) -> i32;
    }
    const VREFRESH: i32 = 116;
    // SAFETY: plain Win32 queries without pointers to our own data; the DC is released
    // again. Taken over from MeshInspector (`primary_refresh_hz` in its `app.rs`).
    unsafe {
        let hdc = GetDC(std::ptr::null_mut());
        if hdc.is_null() {
            return None;
        }
        let hz = GetDeviceCaps(hdc, VREFRESH);
        ReleaseDC(std::ptr::null_mut(), hdc);
        // 0 and 1 mean "default rate of the hardware" according to the documentation.
        (hz > 1).then_some(hz as f64)
    }
}

#[cfg(not(windows))]
fn primary_refresh_hz() -> Option<f64> {
    None
}

fn is_model_path(path: &Path) -> bool {
    has_extension(path, &MODEL_EXTENSIONS)
}

fn is_project_path(path: &Path) -> bool {
    has_extension(path, &["json"])
}

/// The mesh file a project names, if it can be found: as written, or next to the project
/// file. Projects of the mockup only carry a file name.
pub(crate) fn resolve_mesh_file(project_file: &Path, mesh_file: &str) -> Option<PathBuf> {
    if mesh_file.trim().is_empty() {
        return None;
    }
    let direct = PathBuf::from(mesh_file);
    let folder = project_file.parent();
    let beside = folder.map(|dir| dir.join(mesh_file));
    // A path that was valid where the project was made (another working folder, another
    // computer): the file of that name next to the project.
    let by_name = folder
        .zip(direct.file_name())
        .map(|(dir, name)| dir.join(name));
    [Some(direct), beside, by_name]
        .into_iter()
        .flatten()
        .find(|path| is_model_path(path) && path.is_file())
}

/// `--hair=scatter=0.2,roughness=0.1,unlit`: sets the named hair controls, clamped to
/// their ranges. Unknown names and broken numbers are skipped.
fn apply_hair_switch(list: &str, params: &mut HairParams) {
    for part in list.split(',') {
        let (name, value) = part.split_once('=').unwrap_or((part, "1"));
        let number = value.trim().parse::<f32>().ok();
        let name = name.trim();
        if name.eq_ignore_ascii_case("unlit") {
            params.unlit = number != Some(0.0);
            continue;
        }
        let control = HairControl::ALL
            .into_iter()
            .find(|c| format!("{c:?}").eq_ignore_ascii_case(name));
        if let (Some(control), Some(number)) = (control, number) {
            control.set(params, number);
        }
    }
}

/// The hair controls of a project as the shader takes them.
pub(crate) fn hair_params(hair: &HairLook) -> HairParams {
    HairParams {
        scatter: hair.scatter as f32,
        specular: hair.specular as f32,
        roughness: hair.roughness as f32,
        tangent: hair.tangent as f32,
        backlit: hair.backlit as f32,
        unlit: hair.unlit,
    }
    .clamped()
}

/// The properties of `Command::HairSet` for what differs between two states of the hair
/// controls. Numbers are rounded to three decimals: the controls work in `f32`, and
/// 0.6000000238 has no business in a project file.
fn hair_changes(before: &HairParams, after: &HairParams) -> fhs_core::Props {
    let mut props = fhs_core::Props::new();
    for control in HairControl::ALL {
        let (old, new) = (control.get(before), control.get(after));
        if old != new {
            let rounded = (f64::from(new) * 1000.0).round() / 1000.0;
            props.insert(control.key().to_owned(), rounded.into());
        }
    }
    if before.unlit != after.unlit {
        props.insert("unlit".to_owned(), after.unlit.into());
    }
    props
}

/// What waits for the answer of the popup for unsaved changes (`FILE-3`).
#[derive(Clone, Debug, PartialEq)]
enum PendingAction {
    /// Close the window.
    Close,
    /// File → New.
    New,
    /// File → Open: the file dialog comes after the question.
    OpenDialog,
    /// A project file that was dropped into the window.
    Open(PathBuf),
    /// A project picked from File → Open Recent: if it does not open, it leaves the list.
    OpenRecent(PathBuf),
    /// File → Select Sample: the sample that was picked.
    OpenSample(Sample),
}

/// The environment a project names (`scene.hdri`, `DOC-3`): empty is the built-in studio,
/// otherwise a file of the hdri folder. A name that is not there gives the built-in studio
/// and `true`: the caller says so. One rule for the window and for stills (`MCP-4`).
pub(crate) fn project_environment(hdri: &str) -> (EnvironmentSource, bool) {
    if hdri.is_empty() {
        return (EnvironmentSource::Builtin, false);
    }
    let known = settings::valid_hdri(hdri).is_some_and(|name| {
        fhs_render::hdri::resolve(fhs_render::hdri::dir().as_deref(), &name).is_ok()
    });
    if known {
        (EnvironmentSource::Hdri(hdri.to_owned()), false)
    } else {
        (EnvironmentSource::Builtin, true)
    }
}

/// At least one visible mesh of the scene is in the group PBR-Hair.
/// A path without `.` and `..` that does not depend on the working directory.
fn absolute(path: &Path) -> PathBuf {
    std::path::absolute(path).unwrap_or_else(|_| path.to_owned())
}

/// The file name the Save dialog proposes for a sample: its readable name with underscores
/// (`Curly_Copper.fhs.json`), not the file name inside the folder `samples`.
fn sample_save_name(sample: &Sample) -> String {
    format!("{}.{PROJECT_EXTENSION}", sample.title.replace(' ', "_"))
}

/// A sample is opened without its file (as an untitled project), so what it names relative
/// to that file has to be named in full: writes the whole path of its mesh into the project
/// and returns it. `None` if the sample names no mesh or one that is not there (the name
/// then stays as written). Nothing is copied.
fn name_sample_mesh(sample_file: &Path, project: &mut Project) -> Option<PathBuf> {
    let mesh = absolute(&resolve_mesh_file(sample_file, &project.scene.mesh_file)?);
    project.scene.mesh_file = mesh.to_string_lossy().into_owned();
    Some(mesh)
}

/// What `scene.meshFile` has to say so that a project saved to `target` finds its mesh
/// again. `None`: the name as written is right (or there is nothing to find).
///
/// `mesh_file` is the name as the project has it, `project_file` the file it counted from
/// so far (`None` for a project without a file), `loaded` the mesh the 3D viewport shows.
/// A mesh in the folder of `target` is named by its file name, so that the two can be moved
/// together; any other by its whole path. Nothing is copied.
fn mesh_reference_for(
    target: &Path,
    mesh_file: &str,
    project_file: Option<&Path>,
    loaded: Option<&Path>,
) -> Option<String> {
    if mesh_file.trim().is_empty() {
        return None;
    }
    let written = Path::new(mesh_file);
    // Where the mesh is: as the project found it so far, as an own full path, or the mesh
    // on screen if it has that file name.
    let actual = project_file
        .and_then(|file| resolve_mesh_file(file, mesh_file))
        .or_else(|| (written.is_absolute() && written.is_file()).then(|| written.to_owned()))
        .or_else(|| {
            loaded
                .filter(|shown| shown.file_name() == written.file_name())
                .map(Path::to_path_buf)
        })?;
    let actual = absolute(&actual);
    let target = absolute(target);
    let file_name = actual.file_name()?.to_string_lossy().into_owned();
    let beside = actual.parent() == target.parent();
    let found = resolve_mesh_file(&target, mesh_file).map(|path| absolute(&path));
    let wanted = if found.as_ref() == Some(&actual) && !(beside && mesh_file != file_name) {
        // The name as written leads to the mesh from the new place too.
        return None;
    } else if beside {
        file_name
    } else {
        actual.to_string_lossy().into_owned()
    };
    (wanted != mesh_file).then_some(wanted)
}

/// Where the Save dialog starts for a project without a file: the folder of the project
/// that was opened or saved last, otherwise the documents folder; never inside the folder
/// `samples` (a sample is saved as a file of one's own, somewhere else). `None`: the
/// system decides.
fn save_dialog_folder(
    recent: &[PathBuf],
    samples: Option<&Path>,
    documents: Option<PathBuf>,
) -> Option<PathBuf> {
    let key = |path: &Path| path.to_string_lossy().replace('/', "\\").to_lowercase();
    let samples = samples.map(|folder| key(&absolute(folder)));
    let inside_samples = |dir: &Path| {
        samples.as_ref().is_some_and(|folder| {
            let dir = key(&absolute(dir));
            dir == *folder || dir.starts_with(&format!("{folder}\\"))
        })
    };
    recent
        .iter()
        .filter_map(|file| file.parent())
        .find(|dir| dir.is_dir() && !inside_samples(dir))
        .map(Path::to_path_buf)
        .or_else(|| documents.filter(|dir| dir.is_dir() && !inside_samples(dir)))
}

/// The documents folder of the user, if there is one.
fn documents_folder() -> Option<PathBuf> {
    let home = std::env::var_os("USERPROFILE")?;
    Some(PathBuf::from(home).join("Documents"))
}

/// The mesh file a project names and that is there (see [`resolve_mesh_file`]).
#[cfg(test)]
fn named_mesh_of(project_file: &Path, project: &Project) -> Option<PathBuf> {
    resolve_mesh_file(project_file, &project.scene.mesh_file)
}

fn scene_has_hair(view: &SceneView) -> bool {
    view.scene().is_some_and(|scene| {
        scene.meshes.iter().any(|mesh| {
            view.shading_group(mesh.id) == ShadingGroup::PbrHair && !view.is_hidden(mesh.id)
        })
    })
}

/// What the hair cards show for a render view of the top bar. The live maps hold no Normal
/// and no AO channel: those stay shaded (the label of the viewport says so).
fn hair_view(channel: RenderChannel) -> HairView {
    HairView::of_display(channel.display()).unwrap_or_default()
}

/// Takes the Tab key out of the events before egui sees them and says whether it was
/// pressed. egui moves the keyboard focus on Tab before any code of the application
/// runs; a focused widget then counts as "typing", and Tab and every letter hotkey stop
/// working. Alt+Tab belongs to Windows and stays untouched.
fn take_tab(events: &mut Vec<egui::Event>) -> bool {
    let mut pressed = false;
    events.retain(|event| match event {
        egui::Event::Key {
            key: egui::Key::Tab,
            pressed: down,
            modifiers,
            ..
        } if !modifiers.alt && !modifiers.command => {
            pressed |= *down && !modifiers.shift;
            false
        }
        _ => true,
    });
    pressed
}

fn has_extension(path: &Path, extensions: &[&str]) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| extensions.iter().any(|x| x.eq_ignore_ascii_case(e)))
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// Environment at start-up: `--hdri=<file name in the hdri folder>` beats the key `hdri`
/// of the settings (empty = built-in studio). Only the name is read here; finding the
/// folder and loading the file is the job of the IBL worker.
fn startup_environment(settings: &Settings, args: &[String]) -> EnvironmentSource {
    let argument = args
        .iter()
        .filter_map(|arg| arg.strip_prefix("--hdri=").map(str::to_owned))
        .next_back();
    match argument {
        Some(name) => EnvironmentSource::from_setting(Some(&name)),
        None => EnvironmentSource::from_setting(settings.hdri.as_deref()),
    }
}

/// Rectangles of the centre for one frame.
struct CentreLayout {
    uv: Option<egui::Rect>,
    splitter: Option<egui::Rect>,
    mesh_outliner: Option<egui::Rect>,
    view3d: Option<egui::Rect>,
}

fn centre_layout(rect: egui::Rect, state: &UiState) -> CentreLayout {
    let (uv, splitter, pane3d) = match state.view {
        ViewMode::Uv => (Some(rect), None, None),
        ViewMode::View3d => (None, None, Some(rect)),
        ViewMode::Split => {
            let uv_width = ((rect.width() - SPLITTER_WIDTH) * state.split).max(0.0);
            let (uv, rest) = rect.split_left_right_at_x(rect.left() + uv_width);
            let (splitter, pane3d) = rest.split_left_right_at_x(rest.left() + SPLITTER_WIDTH);
            (Some(uv), Some(splitter), Some(pane3d))
        }
    };
    // The mesh outliner belongs to the 3D pane: it disappears with it (F1) and with the
    // rest of the UI (Tab).
    let (mesh_outliner, view3d) = match pane3d {
        Some(pane) if !state.ui_hidden => {
            let wanted = if state.mesh_outliner_collapsed {
                mesh_outliner::COLLAPSED_WIDTH
            } else {
                mesh_outliner::WIDTH
            };
            let width = wanted.min(pane.width() * 0.6);
            let (outliner, view) = pane.split_left_right_at_x(pane.left() + width);
            (Some(outliner), Some(view))
        }
        pane => (None, pane),
    };
    CentreLayout {
        uv,
        splitter,
        mesh_outliner,
        view3d,
    }
}

/// The MCP server next to the window (`--mcp-port`, spec `MCP-2`). Its network threads
/// only queue the requests; this application answers them on the UI thread.
struct McpLink {
    server: HttpServer,
    service: McpService,
    url: String,
}

/// A `mesh_import` call of an MCP client whose file is still loading. The import runs in
/// a thread of the render crate; the call is answered on the UI thread once it is done, so
/// the window stays usable while a large file loads.
struct PendingImport {
    request: HttpRequest,
    service: McpService,
    view: SceneView,
}

/// The file a `tools/call` of `mesh_import` names, if `message` is such a call.
fn mesh_import_path(message: &str) -> Option<PathBuf> {
    let message: serde_json::Value = serde_json::from_str(message).ok()?;
    let params = message.get("params")?;
    if message.get("method")?.as_str()? != "tools/call"
        || params.get("name")?.as_str()? != "mesh_import"
    {
        return None;
    }
    let path = params.get("arguments")?.get("path")?.as_str()?;
    Some(PathBuf::from(path))
}

pub struct FastHairStrandApp {
    renderer: ViewportRenderer,
    /// The scene shown in the 3D viewport.
    scene: Option<SceneView>,
    /// An import that is running. When it is ready it replaces `scene` (spec `3D-1`); if
    /// it fails, the scene that was there stays.
    incoming: Option<SceneView>,
    /// The project with its undo history, the selection, the tools and the presets.
    session: Session,
    state: UiState,
    top_bar: TopBar,
    editor: UvEditor,
    viewport: Viewport3d,
    mesh_outliner: MeshOutliner,
    /// The material slots of the meshes under PBR-Hair with the material ID each shows
    /// (`MAT-4`), for the material window, the hair shader and the mesh UVs; brought up to
    /// date by `refresh_hair_slots`.
    hair_slots: Vec<HairSlot>,
    /// What `hair_slots` was computed for: project revision, shading version and scene.
    hair_slots_key: Option<(u64, u64, usize)>,
    outliner: CardsOutliner,
    panel_state: PanelState,
    /// Settings of the strand renderer: the same for the work area, the bake and the MCP
    /// tools, so that they all show the same picture (`BAKE-4`).
    strand_settings: StrandSettings,
    /// Maps of the last bake an MCP client asked for, kept for its export.
    bake_cache: BakeCache,
    /// The live maps of the hair shader hold textures (they were updated since the last
    /// `clear_hair_maps`).
    hair_maps_live: bool,
    /// Since when the 3D viewport shows no hair although the maps are held; after
    /// `HAIR_MAPS_KEEP_SECONDS` they are freed.
    hair_idle_since: Option<f64>,
    mcp: Option<McpLink>,
    /// A `mesh_import` of an MCP client that waits for its file; later calls wait behind it.
    mcp_import: Option<PendingImport>,
    /// A `project_open` of an MCP client has started to load the mesh of its project
    /// (`incoming`); later calls wait until it is there, so that the client can go on with
    /// `mesh_list` or `render_3d` at once.
    mcp_scene_pending: bool,
    /// Mesh selection of the last frame: when it changes, H acts on the meshes.
    mesh_selection: Vec<u32>,
    /// Title the window currently has (project name, `*` when modified).
    window_title: String,
    /// HDRI selection. Empty until it is drawn for the first time: no scan, no decode.
    hdri_picker: HdriPicker,
    /// File → Select Sample. Reads nothing until the popup is opened for the first time.
    sample_picker: SamplePicker,
    /// Short-lived messages in the top right corner of the centre.
    notices: Notices,
    /// Content of `settings.ini`, read once at start-up.
    settings: Settings,
    /// State of the file: when `settings` differs it is saved as soon as no mouse button
    /// is down any more.
    settings_saved: Settings,
    /// Rotation of light and environment given by `--light-yaw=`, for visual checks.
    startup_light_yaw: f32,
    /// Environment lighting or textures were still arriving in the last frame. The frame
    /// in which they are complete renders the 3D viewport even without focus; otherwise
    /// the picture would keep the half-loaded state until the window is used.
    was_loading: bool,
    /// `--bench-drag=<seconds>`: the played slider drag that measures frame times.
    bench: Option<DragBench>,
    /// `--camera=<yaw>,<pitch>,<zoom>` in degrees and as a factor on the framed distance,
    /// applied once to the first scene after its first picture: the visual check cannot
    /// orbit.
    startup_camera: Option<[f32; 3]>,
    /// The environment of the project that was handed to the renderer last (`DOC-3`). When
    /// the project names another one (opened, undone, set by an agent), it is applied.
    env_applied: Option<String>,
    /// `--hdri=` was given: the environment of this start, whatever a project says.
    hdri_override: bool,
    /// The popup for unsaved changes is open and this waits for its answer (`FILE-3`).
    unsaved: Option<PendingAction>,
    /// The window may close: nothing is unsaved, or the user said so.
    close_confirmed: bool,
    /// Mesh files from the command line that are still to be loaded. Several files load
    /// one after the other, each replacing the one before — which is also how the
    /// replacement can be checked without a drag & drop.
    load_queue: std::collections::VecDeque<PathBuf>,
    /// Earliest time for the next file of `load_queue`, so that each one gets shown.
    next_queued_load_at: f64,
    pacer: FramePacer,
    /// Outer window geometry seen last, to detect moving and resizing.
    last_window_rect: Option<egui::Rect>,
    /// Until this time the window counts as "in motion".
    window_settled_at: f64,
    /// Counts frames; the first one logs the start-up time.
    frames: u64,
    /// Tab was pressed without a text field having the keyboard (set by
    /// `raw_input_hook`, used up by `handle_global_input`).
    tab_pressed: bool,
}

impl FastHairStrandApp {
    /// `gui` are the arguments of the window mode as `fhs_mcp::cli` sorted them: files and
    /// switches in `args`, the port of `--mcp-port` apart.
    pub fn new(cc: &eframe::CreationContext<'_>, gui: &fhs_mcp::cli::GuiArgs) -> Self {
        // `main.rs` configures the wgpu backend; without a render state there would be no
        // application. That is an invariant, not a runtime error.
        let render_state = cc
            .wgpu_render_state
            .as_ref()
            .expect("eframe is configured with the wgpu backend");

        theme::apply(&cc.egui_ctx);

        // `--settings=<file>`: visual checks keep their own file, so that their projects do
        // not show up under File → Open Recent of the real one.
        if let Some(file) = gui.args.iter().find_map(|a| a.strip_prefix("--settings=")) {
            settings::use_file(Path::new(file));
        }
        // `--presets=<file>`: the same for the presets (`presets.json`).
        if let Some(file) = gui.args.iter().find_map(|a| a.strip_prefix("--presets=")) {
            settings::use_presets_file(Path::new(file));
        }
        // Before the renderer and before any text: language and HDRI are fixed before the
        // first frame. The only file I/O on the UI thread, a few bytes.
        let settings = Settings::load();
        i18n::set_language(settings.language);
        log::info!(
            "Einstellungen: language={}, hdri={}",
            settings.language.code(),
            settings.hdri.as_deref().unwrap_or("-")
        );

        let renderer = ViewportRenderer::new(
            &render_state.device,
            &render_state.queue,
            startup_environment(&settings, &gui.args),
        );
        // Presets live next to the settings (`OBJ-11`); a missing file means the built-in
        // ones, a broken file is reported and left alone until a preset is saved.
        let presets_path = settings::presets_path();
        let mut presets_error = None;
        let presets = match &presets_path {
            // Two files (`OBJ-11`): the user's presets and the changes to the built-in
            // ones. One that cannot be read does not take the other one along.
            Some(path) => {
                let (presets, errors) = PresetLibrary::load_lenient(path);
                presets_error = errors.first().map(ToString::to_string);
                presets
            }
            None => PresetLibrary::defaults(),
        };
        let cpu_preview = gui.args.iter().any(|arg| arg == "--cpu-preview");
        let hdri_override = gui.args.iter().any(|arg| arg.starts_with("--hdri="));
        let editor = UvEditor::new(render_state, &renderer, cpu_preview);
        // A new project starts with the environment that was used last (`DOC-3`).
        let mut first_project = Project::new_empty();
        first_project.scene.hdri = Some(settings.hdri.clone().unwrap_or_default());
        let first_hdri = first_project.scene.hdri.clone();
        let mut app = Self {
            renderer,
            scene: None,
            incoming: None,
            session: Session::new(first_project, presets, presets_path),
            state: UiState::default(),
            top_bar: TopBar::default(),
            editor,
            viewport: Viewport3d::new(render_state),
            mesh_outliner: MeshOutliner::default(),
            hair_slots: Vec::new(),
            hair_slots_key: None,
            outliner: CardsOutliner::default(),
            panel_state: PanelState {
                // The colours used last come from the settings file (`COL-6`).
                recent_colors: settings.recent_colors.clone(),
                ..PanelState::default()
            },
            strand_settings: StrandSettings::default(),
            bake_cache: BakeCache::default(),
            hair_maps_live: false,
            hair_idle_since: None,
            mcp: None,
            mcp_import: None,
            mcp_scene_pending: false,
            mesh_selection: Vec::new(),
            window_title: String::new(),
            hdri_picker: HdriPicker::default(),
            sample_picker: SamplePicker::new(sample_picker::folder_from_args(&gui.args)),
            notices: Notices::default(),
            settings_saved: settings.clone(),
            settings,
            startup_light_yaw: 0.0,
            was_loading: false,
            bench: None,
            startup_camera: None,
            // The renderer was started with exactly this environment.
            env_applied: first_hdri,
            hdri_override,
            unsaved: None,
            close_confirmed: false,
            load_queue: std::collections::VecDeque::new(),
            next_queued_load_at: 0.0,
            pacer: FramePacer::new(),
            last_window_rect: None,
            window_settled_at: 0.0,
            frames: 0,
            tab_pressed: false,
        };

        // `--hair=` and `--shading=` change the project that is open after all arguments
        // are read (see below), without an undo step.
        let mut startup_hair: Vec<String> = Vec::new();
        let mut startup_shading: Vec<(String, MeshShading)> = Vec::new();
        // Files from the command line (double click, "open with") load right away.
        // `--light-yaw=<degrees>` rotates rig and environment in advance — for the visual
        // check, which cannot perform mouse drags.
        for text in &gui.args {
            if let Some(degrees) = text.strip_prefix("--light-yaw=") {
                app.startup_light_yaw = degrees.parse::<f32>().unwrap_or(0.0).to_radians();
            } else if let Some(name) = text.strip_prefix("--channel=") {
                // Start-up state for visual checks, which cannot operate the drop-down.
                if let Some(channel) = fhs_mcp::backend::parse_display_channel(name) {
                    app.state.channel = RenderChannel::of_display(channel);
                }
            } else if let Some(name) = text.strip_prefix("--quality=") {
                if let Some(quality) = fhs_mcp::backend::parse_quality(name) {
                    app.state.quality = crate::state::Quality::of_core(quality);
                }
            } else if let Some(list) = text.strip_prefix("--hair=") {
                startup_hair.push(list.to_owned());
            } else if let Some(state) = text.strip_prefix("--hair-bar=") {
                app.settings.hair_bar_collapsed = state == "collapsed";
                app.settings_saved.hair_bar_collapsed = app.settings.hair_bar_collapsed;
            } else if let Some(level) = text.strip_prefix("--aa=") {
                // Anti-aliasing of the 3D viewport for this start (checks, measurements);
                // like `--hair-bar=` it is not written back by itself.
                if let Some(level) = fhs_render::render::refine::AntiAliasing::from_key(level) {
                    app.settings.viewport_aa = level;
                    app.settings_saved.viewport_aa = level;
                }
            } else if let Some(seconds) = text.strip_prefix("--bench-drag=") {
                app.bench = DragBench::parse(seconds);
            } else if let Some(list) = text.strip_prefix("--camera=") {
                let numbers: Vec<f32> = list.split(',').filter_map(|n| n.parse().ok()).collect();
                if let [yaw, pitch, zoom] = numbers[..] {
                    app.startup_camera = Some([yaw, pitch, zoom]);
                }
            } else if let Some(pair) = text.strip_prefix("--shading=") {
                if let Some((mesh, group)) = pair.rsplit_once(':') {
                    let group = if group.eq_ignore_ascii_case("hair") {
                        MeshShading::PbrHair
                    } else {
                        MeshShading::PbrDefault
                    };
                    startup_shading.push((mesh.to_owned(), group));
                }
            } else if let Some(name) = text.strip_prefix("--view=") {
                app.state.view = match name {
                    "uv" => ViewMode::Uv,
                    "3d" => ViewMode::View3d,
                    _ => ViewMode::Split,
                };
            } else if text.starts_with("--") {
                // Graphics switches and `--hdri=`, evaluated elsewhere.
            } else {
                let path = PathBuf::from(text);
                if is_model_path(&path) {
                    app.load_queue.push_back(path);
                } else if is_project_path(&path) {
                    app.open_project(&path);
                } else {
                    app.notices
                        .warn(tr().unsupported_drop(&file_name(&path)), 0.0);
                }
            }
        }
        // Start values for visual checks, which cannot drag a control or a mesh. They become
        // the state of the project as opened: no undo step, nothing to save.
        if !startup_hair.is_empty() || !startup_shading.is_empty() {
            let mut project = app.session.project().clone();
            let before = hair_params(&project.scene.hair);
            let mut params = before;
            for list in &startup_hair {
                apply_hair_switch(list, &mut params);
            }
            // Only what the switch names, as rounded numbers (see `hair_changes`).
            let props = hair_changes(&before, &params);
            if let Err(error) = fhs_core::commands::apply(&mut project, &Command::HairSet { props })
            {
                log::warn!("--hair: {error}");
            }
            for (mesh, group) in &startup_shading {
                project.scene.set_shading(mesh, *group);
            }
            app.session.editor.replace_project(project);
        }
        if let Some(error) = presets_error {
            app.notices.warn(tr().presets_load_failed(&error), 0.0);
        }
        if let Some(port) = gui.mcp_port {
            app.start_mcp(&cc.egui_ctx, port);
        }
        app
    }

    /// Starts the MCP server next to the window. A port that is taken is reported; the
    /// window works without the server.
    fn start_mcp(&mut self, ctx: &egui::Context, port: u16) {
        let wake = ctx.clone();
        let options = HttpOptions {
            // A request should not wait for the next mouse movement.
            wake: Some(std::sync::Arc::new(move || wake.request_repaint())),
            ..HttpOptions::default()
        };
        match HttpServer::bind_with(port, options) {
            Ok(server) => {
                let url = server.url();
                log::info!("MCP-Server: {url}");
                self.mcp = Some(McpLink {
                    server,
                    service: McpService::new().with_version(env!("CARGO_PKG_VERSION")),
                    url,
                });
            }
            Err(error) => {
                self.notices
                    .warn(tr().mcp_bind_failed(port, &error.to_string()), 0.0);
            }
        }
    }

    /// Answers the MCP requests that are waiting.
    ///
    /// Tools that change the project run here, on the UI thread, with the scene of the 3D
    /// viewport. The long, read-only ones (`render_preview`, `bake`, `export`) get a copy
    /// of the project and their own thread, so the window never freezes for a bake.
    fn serve_mcp(&mut self, ctx: &egui::Context) {
        if self.mcp.is_none() {
            return;
        }
        // Not in the middle of a mouse drag: the change would become part of the drag.
        // The requests stay queued; the client waits.
        if self.editor.gestures.is_dragging() || self.session.editor.in_gesture() {
            return;
        }
        // A mesh that an agent imports loads in the background; its call and the ones
        // behind it wait for the file, the window does not.
        if let Some(pending) = &mut self.mcp_import {
            pending.view.poll();
            if pending.view.is_loading() {
                ctx.request_repaint_after(Duration::from_millis(16));
                return;
            }
        }
        // The same for the mesh of a project an agent opened (`poll_import` collects it).
        if self.mcp_scene_pending {
            if self.incoming.is_some() {
                ctx.request_repaint_after(Duration::from_millis(16));
                return;
            }
            self.mcp_scene_pending = false;
        }
        if let Some(pending) = self.mcp_import.take() {
            self.answer_mcp(ctx, pending.request, &pending.service, Some(pending.view));
        }
        while let Some((request, service)) = self
            .mcp
            .as_ref()
            .and_then(|link| Some((link.server.try_recv()?, link.service.clone())))
        {
            let background = request
                .tool_name()
                .is_some_and(|name| fhs_mcp::tools::BACKGROUND_TOOLS.contains(&name.as_str()));
            if background {
                let (device, queue) = (
                    self.renderer.device().clone(),
                    self.renderer.queue().clone(),
                );
                let (cache, settings) = (self.bake_cache.clone(), self.strand_settings);
                let mut snapshot = self.session.mcp_snapshot();
                // A still of the 3D viewport (`MCP-4`) renders the scene of this window on
                // the worker thread: a twin with the camera, the light rotation and the
                // hidden meshes of this moment. The window keeps its own and does not wait.
                let still = request.tool_name().as_deref() == Some("render_3d");
                let mut scene = still
                    .then(|| self.scene.as_ref().and_then(SceneView::twin))
                    .flatten();
                let environment = self.environment_for_stills();
                let wake = ctx.clone();
                let spawned = std::thread::Builder::new()
                    .name("fhs-mcp-call".into())
                    .spawn(move || {
                        let mut backend =
                            RenderBackend::shared(&device, &queue, &mut scene, cache, settings)
                                .with_window_environment(environment);
                        request.handle(&service, &mut snapshot, &mut backend);
                        wake.request_repaint();
                    });
                if let Err(error) = spawned {
                    // The request went down with the closure; its client gets an error.
                    log::warn!("MCP: kein Thread für einen langen Aufruf: {error}");
                }
                continue;
            }
            // A file that does not exist is answered at once, by the tool itself.
            if let Some(path) = mesh_import_path(request.message()).filter(|path| path.is_file()) {
                self.mcp_import = Some(PendingImport {
                    request,
                    service,
                    view: SceneView::loading(path),
                });
                ctx.request_repaint();
                return;
            }
            self.answer_mcp(ctx, request, &service, None);
        }
    }

    /// Runs one MCP call on the UI thread, with the scene of the 3D viewport. `preloaded`
    /// is the scene a `mesh_import` has waited for.
    fn answer_mcp(
        &mut self,
        ctx: &egui::Context,
        request: HttpRequest,
        service: &McpService,
        preloaded: Option<SceneView>,
    ) {
        let (device, queue) = (
            self.renderer.device().clone(),
            self.renderer.queue().clone(),
        );
        let (cache, settings) = (self.bake_cache.clone(), self.strand_settings);
        let loaded = self.scene.as_ref().and_then(|s| s.path.clone());
        let Self { session, scene, .. } = self;
        let ((), change) = session.with_mcp(|mcp| {
            let mut backend = RenderBackend::shared(&device, &queue, scene, cache, settings);
            if let Some(view) = preloaded {
                backend = backend.with_preloaded(view);
            }
            request.handle(service, mcp, &mut backend);
        });
        if change.replaced {
            self.renderer.invalidate_hair_maps();
            self.editor.frame_all();
            // A project an agent opened brings its mesh, as File → Open does
            // (`load_project`; decided 2026-12-22: both servers behave alike). A project
            // without a mesh, or whose mesh file is gone, keeps the scene that is shown.
            let mesh = self.session.path.clone().and_then(|project| {
                resolve_mesh_file(&project, &self.session.project().scene.mesh_file)
            });
            if let Some(mesh) = mesh {
                if loaded.as_deref() != Some(mesh.as_path()) {
                    self.load_scene(mesh);
                    self.mcp_scene_pending = true;
                }
            }
        }
        // A mesh the agent imported should be seen, as after a drop into the window.
        let now_loaded = self.scene.as_ref().and_then(|s| s.path.clone());
        if now_loaded != loaded && self.state.view == ViewMode::Uv {
            self.state.view = ViewMode::Split;
        }
        ctx.request_repaint();
    }

    /// Opens a project file the user named (dialog, Open Recent, drop, command line) and
    /// puts it at the top of File → Open Recent (`FILE-4`). Whoever calls this has asked
    /// about unsaved changes (`request`), because opening starts a new undo history.
    fn open_project(&mut self, path: &Path) {
        if self.load_project(path) {
            self.settings.touch_recent(path);
        } else if !path.is_file() {
            // Gone while the popup for unsaved changes was asking: no entry for it either.
            self.settings.forget_recent(path);
        }
    }

    /// Opens a project picked from File → Open Recent. One that cannot be opened (broken,
    /// not a project, not readable, gone while the popup asked) leaves the list, after the
    /// session has said why (decided 2026-12-15).
    fn open_recent(&mut self, path: &Path) {
        let opened = self.load_project(path);
        if self.settings.settle_recent(path, opened) {
            self.session.warn(tr().recent_removed(&file_name(path)));
        }
    }

    /// Opens a project file with its path, without touching Open Recent (the caller decides
    /// about the list). Returns whether it is open now; if not, the session has said why.
    fn load_project(&mut self, path: &Path) -> bool {
        if !self.session.open(path) {
            return false;
        }
        // The revisions of the new project start anew.
        self.renderer.invalidate_hair_maps();
        self.editor.frame_all();
        // The mesh the project names, if it is still where the project says.
        let mesh_file = self.session.project().scene.mesh_file.clone();
        if let Some(mesh) = resolve_mesh_file(path, &mesh_file) {
            let loaded = self.scene.as_ref().and_then(|s| s.path.as_deref());
            if loaded != Some(mesh.as_path()) {
                self.load_scene(mesh);
            }
        }
        true
    }

    /// File → Select Sample (`FILE-5`): opens a sample as an **untitled** project (decided
    /// 2026-12-16), so that Ctrl+S asks for a name and never writes over the sample. It is
    /// not listed under Open Recent until it is saved, and it brings its own scene: the mesh
    /// its project names, or none. A sample without a mesh does not keep the head of the
    /// project that was open before.
    fn open_sample(&mut self, sample: &Sample) {
        let mut named = None;
        let opened = self.session.open_as_untitled(
            &sample.project,
            &sample.title,
            &sample_save_name(sample),
            |project| named = name_sample_mesh(&sample.project, project),
        );
        if !opened {
            // Not readable; the session has said why.
            return;
        }
        // The revisions of the new project start anew.
        self.renderer.invalidate_hair_maps();
        self.editor.frame_all();
        // Meshes that were waiting to be loaded belong to what was open before.
        self.load_queue.clear();
        let loaded = self.scene.as_ref().and_then(|s| s.path.clone());
        match named {
            // It is shown already: nothing else may take its place.
            Some(mesh) if loaded.as_deref() == Some(mesh.as_path()) => self.incoming = None,
            Some(mesh) => {
                self.load_scene(mesh);
                if self.state.view == ViewMode::Uv {
                    self.state.view = ViewMode::Split;
                }
            }
            None => {
                self.incoming = None;
                self.scene = None;
            }
        }
    }

    /// Brings the hair shader and its live maps up to date for this frame (spec `3D-5`,
    /// `3D-7`); `visible` says whether the 3D viewport is shown. Returns whether the 3D
    /// picture is out of date and has to be rendered even without focus.
    ///
    /// The maps follow the project a little per frame (one channel, about a millisecond),
    /// only while a mesh of the group PBR-Hair is on screen, and repaints are requested
    /// only while a cycle is running: an idle window stays idle.
    fn sync_hair(&mut self, ctx: &egui::Context, visible: bool) -> bool {
        let mut stale = false;
        let params = hair_params(&self.session.project().scene.hair);
        if self.renderer.hair_params() != params {
            self.renderer.set_hair_params(params);
            stale = true;
        }
        let view = hair_view(self.state.channel);
        if self.renderer.hair_view() != view {
            self.renderer.set_hair_view(view);
            stale = true;
        }

        let (now, minimized) = ctx.input(|i| (i.time, i.viewport().minimized.unwrap_or(false)));
        let has_hair = self.scene.as_ref().is_some_and(scene_has_hair);
        if visible && has_hair && !minimized {
            self.hair_idle_since = None;
            self.hair_maps_live = true;
            // The same strand settings as the UV work area and the bake; always the detail
            // of the bake, whatever the top bar says.
            let wanted = LiveMapSettings {
                strands: self.strand_settings,
                ..LiveMapSettings::default()
            };
            if self.renderer.hair_map_settings() != wanted {
                self.renderer.set_hair_map_settings(wanted);
            }
            let revision = self.session.editor.revision();
            // Which material ID each material slot shows (`MAT-6`): only those get maps.
            let slots_before = self.renderer.hair_materials().len();
            self.renderer.set_hair_slots(&self.hair_slots);
            stale |= slots_before != self.renderer.hair_materials().len();
            stale |= self
                .renderer
                .update_hair_maps(self.session.project(), revision);
            if self.renderer.hair_maps_pending() {
                ctx.request_repaint();
            }
        } else if self.hair_maps_live {
            // Nobody looks at the hair: keep the maps for a while (F1 and back is common),
            // then give their memory back.
            let since = *self.hair_idle_since.get_or_insert(now);
            let left = HAIR_MAPS_KEEP_SECONDS - (now - since);
            if left <= 0.0 {
                self.renderer.clear_hair_maps();
                self.hair_maps_live = false;
                self.hair_idle_since = None;
                log::info!(
                    "Live-Maps freigegeben: {HAIR_MAPS_KEEP_SECONDS:.0} s kein Haar im 3D-Viewport"
                );
            } else {
                // One wake-up when the time is over, not a repaint per frame.
                ctx.request_repaint_after(Duration::from_secs_f64(left + 0.05));
            }
        }
        stale
    }

    /// `--bench-drag`: one step of the played slider drag; logs the result and closes the
    /// window when it is over.
    fn run_bench(&mut self, ctx: &egui::Context) {
        let Some(bench) = &mut self.bench else {
            return;
        };
        if bench.finished() {
            return;
        }
        let ready = self.frames > 20
            && self.incoming.is_none()
            && self.load_queue.is_empty()
            && !self.renderer.work_pending()
            && !self.renderer.hair_maps_pending();
        let now = ctx.input(|i| i.time);
        let target_ms = self.pacer.interval.as_secs_f32() * 1000.0;
        let cycles = self.renderer.hair_map_stats().generation;
        let report = bench.frame(now, ready, target_ms, cycles, &mut self.session);
        // The run needs a frame per monitor interval, with or without mouse movement.
        ctx.request_repaint();
        if let Some(r) = report {
            log::info!(
                "bench-drag{}: {} Bilder in {:.1} s, Ziel {:.2} ms; Abstand Mittel {:.2} ms, \
                 Median {:.2}, p95 {:.2}, p99 {:.2}, max {:.2}; {} Bilder über dem \
                 1,5-fachen Ziel; {} Zyklen der Live-Maps ({:.1} je s); Ansicht {:?}",
                if bench.free { " (ohne Takt)" } else { "" },
                r.frames,
                r.seconds,
                target_ms,
                r.mean,
                r.median,
                r.p95,
                r.p99,
                r.max,
                r.late,
                r.map_cycles,
                r.map_cycles as f64 / r.seconds.max(1e-6),
                self.state.view,
            );
            self.close_confirmed = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }

    fn open_project_dialog(&mut self) {
        let picked = rfd::FileDialog::new()
            .add_filter(tr().file_filter_projects, &["json"])
            .pick_file();
        if let Some(path) = picked {
            self.open_project(&path);
        }
    }

    /// Ctrl+S: writes the project to its file; without one, or with `ask`, a dialog asks
    /// for the place. Returns whether the project is saved now (`false` also when the
    /// dialog was cancelled).
    fn save_project(&mut self, ask: bool) -> bool {
        let path = match (&self.session.path, ask) {
            (Some(path), false) => Some(path.clone()),
            _ => {
                let mut dialog = rfd::FileDialog::new()
                    .add_filter(tr().file_filter_projects, &["json"])
                    .set_file_name(self.session.save_file_name());
                // Beside the project; a project without a file (new, or a sample) starts
                // where the user worked last, never in the folder of the samples.
                let folder = match self.session.path.as_deref().and_then(Path::parent) {
                    Some(dir) => Some(dir.to_owned()),
                    None => {
                        let samples = self
                            .sample_picker
                            .folder_override()
                            .map(Path::to_path_buf)
                            .or_else(samples::folder);
                        save_dialog_folder(
                            &self.settings.recent,
                            samples.as_deref(),
                            documents_folder(),
                        )
                    }
                };
                if let Some(dir) = folder {
                    dialog = dialog.set_directory(dir);
                }
                dialog.save_file().map(|path| {
                    // "Name" becomes "Name.fhs.json"; a name that already ends in .json stays.
                    if has_extension(&path, &["json"]) {
                        path
                    } else {
                        let mut name = path.file_name().unwrap_or_default().to_os_string();
                        name.push(format!(".{PROJECT_EXTENSION}"));
                        path.with_file_name(name)
                    }
                })
            }
        };
        match path {
            Some(path) => {
                // Saved somewhere else, the project still has to find its mesh: a name
                // that counted from the old place is written anew (nothing is copied).
                let loaded = self.scene.as_ref().and_then(|s| s.path.clone());
                if let Some(reference) = mesh_reference_for(
                    &path,
                    &self.session.project().scene.mesh_file,
                    self.session.path.as_deref(),
                    loaded.as_deref(),
                ) {
                    self.session.editor.set_mesh_reference(&reference);
                }
                let saved = self.session.save_to(&path);
                if saved {
                    self.settings.touch_recent(&path);
                }
                saved
            }
            None => false,
        }
    }

    /// Does `action`, after asking if it would lose unsaved changes (`FILE-3`).
    fn request(&mut self, ctx: &egui::Context, action: PendingAction) {
        if self.session.editor.is_modified() {
            self.unsaved = Some(action);
            ctx.request_repaint();
        } else {
            self.perform(ctx, action);
        }
    }

    /// Does what `request` was asked for; unsaved changes are settled by now.
    fn perform(&mut self, ctx: &egui::Context, action: PendingAction) {
        match action {
            PendingAction::Close => {
                self.close_confirmed = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            PendingAction::New => {
                // An empty project with what the program carries over: the environment used
                // last (`DOC-3`) and the mesh that stays in the 3D viewport.
                let mut project = Project::new_empty();
                project.scene.hdri = Some(self.settings.hdri.clone().unwrap_or_default());
                if let Some(path) = self.scene.as_ref().and_then(|s| s.path.as_ref()) {
                    project.scene.mesh_file = path.to_string_lossy().into_owned();
                }
                self.session.new_project(project);
                self.renderer.invalidate_hair_maps();
                self.editor.frame_all();
            }
            PendingAction::OpenDialog => self.open_project_dialog(),
            PendingAction::Open(path) => self.open_project(&path),
            PendingAction::OpenRecent(path) => self.open_recent(&path),
            PendingAction::OpenSample(sample) => self.open_sample(&sample),
        }
    }

    /// The popup for unsaved changes, while something waits for its answer.
    fn unsaved_popup(&mut self, ctx: &egui::Context) {
        let Some(action) = self.unsaved.clone() else {
            return;
        };
        let Some(answer) = unsaved::show(ctx, &self.session.file_name()) else {
            return;
        };
        self.unsaved = None;
        match answer {
            // Without a file name this asks for one; if that is cancelled, nothing is
            // saved and so nothing goes on: the window stays open.
            Answer::Save => {
                if self.save_project(false) {
                    self.perform(ctx, action);
                }
            }
            Answer::Discard => self.perform(ctx, action),
            Answer::Cancel => {}
        }
    }

    /// Closing the window with unsaved changes asks first (`FILE-3`).
    fn guard_close(&mut self, ctx: &egui::Context) {
        if !ctx.input(|i| i.viewport().close_requested()) || self.close_confirmed {
            return;
        }
        if self.session.editor.is_modified() {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.unsaved = Some(PendingAction::Close);
        }
    }

    /// Brings the 3D viewport in line with what the project says about it: the shading
    /// group of every mesh (`3D-3`) and the environment (`DOC-3`). The project is the
    /// source, so this also covers undo, opening a file and changes by an agent.
    fn sync_scene_with_project(&mut self, now: f64) {
        if let Some(scene) = &mut self.scene {
            scene.apply_project_shading(&self.session.project().scene);
        }
        if self.hdri_override {
            return;
        }
        // A file written before version 4 does not say: the environment stays as it is.
        let Some(wanted) = self.session.project().scene.hdri.clone() else {
            return;
        };
        if self.env_applied.as_ref() == Some(&wanted) {
            return;
        }
        self.env_applied = Some(wanted.clone());
        let (source, missing) = project_environment(&wanted);
        if missing {
            // Not in the hdri folder (another computer, a renamed file): the built-in
            // studio, and say so. The project keeps the name.
            self.notices.warn(tr().hdri_missing(&wanted), now);
        }
        self.renderer.set_environment(source);
    }

    /// The environment a still of the 3D viewport gets if the project does not decide it
    /// (`MCP-4`): the one this window shows, when `--hdri=` fixed it for this start or the
    /// project does not name one.
    fn environment_for_stills(&self) -> Option<EnvironmentSource> {
        let project_decides = !self.hdri_override && self.session.project().scene.hdri.is_some();
        if project_decides {
            return None;
        }
        self.renderer.environment_status().selected().cloned()
    }

    /// Brings `hair_slots` up to date: which material slots the meshes under PBR-Hair have
    /// and which material ID of the project each shows (`MAT-4`). Computed anew only when
    /// the project, the shading groups or the scene changed.
    fn refresh_hair_slots(&mut self) {
        let key = self.scene.as_ref().and_then(|view| {
            let scene = view.scene_arc()?;
            Some((
                self.session.editor.revision(),
                view.shading_version,
                Arc::as_ptr(&scene) as usize,
            ))
        });
        if key == self.hair_slots_key {
            return;
        }
        self.hair_slots = match &self.scene {
            Some(view) if key.is_some() => view.hair_slots(self.session.project()),
            _ => Vec::new(),
        };
        self.hair_slots_key = key;
    }

    /// The slots whose UVs stay out of the UV-Space: those of hair meshes that show another
    /// material ID than the active one (`MAT-4`, A3). Meshes under PBR-Default have no
    /// slots here and always show their UVs.
    fn hidden_slots(&self) -> Vec<(MeshId, MaterialId)> {
        let active = self.session.active_index();
        self.hair_slots
            .iter()
            .filter(|slot| slot.shown != active)
            .map(|slot| (slot.mesh, slot.material))
            .collect()
    }

    /// Meshes dragged into a shading group of the mesh outliner: stored in the project by
    /// mesh name, one undo step (`3D-3`).
    fn assign_shading(&mut self, ids: &[fhs_render::scene::MeshId], group: ShadingGroup) {
        let Some(scene) = self.scene.as_ref().and_then(SceneView::scene_arc) else {
            return;
        };
        let meshes: Vec<String> = scene
            .meshes
            .iter()
            .zip(unique_mesh_names(&scene))
            .filter(|(mesh, _)| ids.contains(&mesh.id))
            .map(|(_, name)| name)
            .collect();
        if meshes.is_empty() {
            return;
        }
        let shading = match group {
            ShadingGroup::PbrDefault => MeshShading::PbrDefault,
            ShadingGroup::PbrHair => MeshShading::PbrHair,
        };
        self.session
            .apply(&Command::MeshShadingSet { meshes, shading });
    }

    /// The hair controls were moved: into the project, a drag of one control as one undo
    /// step (`3D-6`).
    fn set_hair(&mut self, before: &HairParams, after: &HairParams) {
        let props = hair_changes(before, after);
        let mut keys = props.keys();
        let (Some(first), None) = (keys.next().cloned(), keys.next()) else {
            // Nothing, or several at once (Reset).
            if !props.is_empty() {
                self.session.apply(&Command::HairSet { props });
            }
            return;
        };
        let cmd = Command::HairSet { props };
        if first == "unlit" {
            self.session.apply(&cmd);
        } else {
            self.session.apply_coalesced(&format!("hair:{first}"), &cmd);
        }
    }

    /// Starts the import of a mesh file. The scene in the viewport stays until the new
    /// one is ready.
    fn load_scene(&mut self, path: PathBuf) {
        self.incoming = Some(SceneView::loading(path));
    }

    fn import_mesh_dialog(&mut self) {
        let picked = rfd::FileDialog::new()
            .add_filter(tr().file_filter_models, &MODEL_EXTENSIONS)
            .add_filter("FBX", &["fbx"])
            .add_filter("glTF", &["gltf", "glb"])
            .pick_file();
        if let Some(path) = picked {
            self.load_scene(path);
        }
    }

    /// Collects a finished import: on success it replaces the scene, on failure the scene
    /// stays and the error becomes a notice.
    fn poll_import(&mut self, now: f64) {
        let Some(incoming) = &mut self.incoming else {
            return;
        };
        if !incoming.poll() {
            return;
        }
        let Some(mut incoming) = self.incoming.take() else {
            return;
        };
        self.next_queued_load_at = now + QUEUED_LOAD_PAUSE_SECONDS;
        match &incoming.state {
            LoadState::Ready(scene) => {
                let stats = scene.stats();
                self.notices.info(
                    tr().scene_loaded(&incoming.title, stats.meshes, &format_count(stats.tris)),
                    now,
                );
                // Light rotation is a property of the session, not of the file.
                incoming.light_yaw = self
                    .scene
                    .as_ref()
                    .map_or(self.startup_light_yaw, |old| old.light_yaw);
                // The project remembers its scene file (`FILE-1`), as in the mockup.
                let mesh_file = incoming
                    .path
                    .as_ref()
                    .map(|p| p.to_string_lossy().into_owned())
                    .unwrap_or_else(|| incoming.title.clone());
                // A mesh the project already names (opened together with it) changes
                // nothing: the project keeps the name as written and stays unmodified.
                let named = self.session.path.as_deref().and_then(|project| {
                    resolve_mesh_file(project, &self.session.project().scene.mesh_file)
                });
                let is_named = named.is_some() && named.as_deref() == incoming.path.as_deref();
                if !is_named && self.session.project().scene.mesh_file != mesh_file {
                    // Another file: all its meshes lie in PBR-Default (`3D-3`).
                    self.session.apply(&Command::SceneSet { mesh_file });
                }
                // Which meshes are hair is said by the project.
                incoming.apply_project_shading(&self.session.project().scene);
                self.scene = Some(incoming);
                // A freshly loaded mesh should be seen (as in the mockup).
                if self.state.view == ViewMode::Uv {
                    self.state.view = ViewMode::Split;
                }
            }
            LoadState::Failed(error) => {
                self.notices
                    .warn(tr().import_failed(&incoming.title, &error.to_string()), now);
            }
            LoadState::Loading(_) => self.incoming = Some(incoming),
        }
    }

    /// Hotkey F: frame the selection, otherwise everything — in the viewport under the
    /// pointer; in both when the pointer is over neither (menu entry).
    fn frame(&mut self) {
        let (uv, view3d) = match self.state.view {
            ViewMode::Uv => (true, false),
            ViewMode::View3d => (false, true),
            ViewMode::Split if self.viewport.hovered => (false, true),
            ViewMode::Split if self.editor.hovered => (true, false),
            ViewMode::Split => (true, true),
        };
        if uv {
            self.editor.frame_selection(&self.session);
        }
        if view3d {
            // The selected meshes, otherwise the visible ones, fill the viewport (`3D-10`).
            if let Some(scene_view) = &mut self.scene {
                scene_view.frame(FrameWhat::Selection, self.viewport.aspect);
            }
        }
    }

    fn apply(&mut self, ctx: &egui::Context, action: Action) {
        match action {
            Action::New => self.request(ctx, PendingAction::New),
            Action::SelectSample => self.state.samples_open = true,
            Action::Open => self.request(ctx, PendingAction::OpenDialog),
            Action::OpenRecent(index) => match self.settings.pick_recent(index) {
                // Like File → Open: asks first if changes would be lost.
                Some(Ok(path)) => self.request(ctx, PendingAction::OpenRecent(path)),
                // The file is gone, and so is its entry by now.
                Some(Err(path)) => self
                    .session
                    .warn(tr().recent_missing(&path.display().to_string())),
                None => {}
            },
            Action::ClearRecent => self.settings.clear_recent(),
            Action::Save => {
                self.save_project(false);
            }
            Action::SaveAs => {
                self.save_project(true);
            }
            Action::ImportMesh => self.import_mesh_dialog(),
            Action::BakeExport { show_tab } => {
                // From the File menu the Bake tab opens, so that the user sees what
                // happens (decided 2026-12-22); the hotkey leaves the open tab alone.
                if show_tab {
                    self.session.tab = PropertyTab::Bake;
                }
                self.panel_state.bake.bake_and_export(
                    &mut self.session,
                    &BakeContext {
                        device: self.renderer.device(),
                        queue: self.renderer.queue(),
                        settings: self.strand_settings,
                    },
                );
            }
            Action::Undo => {
                self.editor.gestures.cancel(&mut self.session);
                self.session.undo();
            }
            Action::Redo => {
                self.editor.gestures.cancel(&mut self.session);
                self.session.redo();
            }
            Action::Copy => {
                if self.session.copy(false) {
                    self.copy_to_system_clipboard(ctx);
                }
            }
            Action::Cut => {
                self.session.cut();
                self.copy_to_system_clipboard(ctx);
            }
            Action::Paste => self.session.paste(),
            // The settings reach the system clipboard in `after_frame`, like those copied
            // with the gear of a material ID.
            Action::CopySettings => {
                self.session.copy_settings();
            }
            Action::PasteSettings => self.session.paste_settings(),
            Action::Duplicate => self.session.duplicate(),
            Action::Delete => self.session.delete(),
            Action::Mode(mode) => self.session.set_mode(mode),
            Action::SelectAll => self.session.select_all(),
            Action::Mirror => self.session.mirror(),
            Action::Frame => self.frame(),
            Action::ToggleVisible => {
                // H acts on the outliner that was used last; without a selection there,
                // on the other one.
                let meshes_selected = self.scene.as_ref().is_some_and(|s| !s.selection.is_empty());
                let on_meshes = self.session.focus == Focus::Meshes && meshes_selected;
                if on_meshes || !self.session.toggle_visible() {
                    if let Some(scene) = &mut self.scene {
                        scene.toggle_selection_hidden();
                    }
                }
            }
            Action::UnhideAll => {
                let cards = self.session.unhide_all();
                let meshes = self.scene.as_ref().is_some_and(SceneView::any_hidden);
                if let Some(scene) = &mut self.scene {
                    scene.unhide_all();
                }
                if !cards && !meshes {
                    self.session.info(tr().note_nothing_hidden);
                }
            }
            Action::Language(language) => {
                self.settings.language = language;
                // Takes effect at once, also for the rest of this frame.
                i18n::set_language(language);
            }
        }
    }

    /// Puts the clipboard of the session on the system clipboard as JSON. That also makes
    /// the system send a paste event on Ctrl+V.
    fn copy_to_system_clipboard(&self, ctx: &egui::Context) {
        if let Some(clipboard) = &self.session.clipboard {
            ctx.copy_text(clipboard.to_json_string());
        }
    }

    /// Remembers position and size of the window. While either changes, the 3D viewport
    /// shows the last image (stretched when resizing) and renders again only after
    /// `GEOMETRY_SETTLE_SECONDS` of rest.
    fn track_window_geometry(&mut self, ctx: &egui::Context) -> bool {
        let (rect, now) = ctx.input(|i| (i.viewport().outer_rect, i.time));
        if let Some(rect) = rect {
            if self.last_window_rect.is_some_and(|last| last != rect) {
                self.window_settled_at = now + GEOMETRY_SETTLE_SECONDS;
            }
            self.last_window_rect = Some(rect);
        }
        let moving = now < self.window_settled_at;
        if moving {
            ctx.request_repaint_after(Duration::from_secs_f64(self.window_settled_at - now));
        }
        moving
    }

    fn handle_global_input(&mut self, ctx: &egui::Context) {
        use egui::{Key, Modifiers};

        // Letter hotkeys only when no text field has the keyboard.
        let typing = ctx.egui_wants_keyboard_input();
        let now = ctx.input(|i| i.time);

        // `ß` and `?` arrive as text, not as a key: egui does not know `ß` as a `Key` and
        // reports the physical key (minus) on a German layout. The text is right on every
        // layout.
        let help_text = !typing
            && ctx.input(|i| {
                i.events
                    .iter()
                    .any(|e| matches!(e, egui::Event::Text(text) if text == "ß" || text == "?"))
            });

        // Ctrl+C / X / V arrive as events of their own, not as keys. A text field that has
        // the keyboard keeps them for itself.
        let mut actions: Vec<Action> = Vec::new();
        let asking = self.unsaved.is_some() || self.session.asks_delete();
        if !typing && !self.state.help_open && !self.state.samples_open && !asking {
            let (events, shift) = ctx.input(|i| (i.events.clone(), i.modifiers.shift));
            for event in clipboard_events(&events, shift) {
                match event {
                    ClipboardEvent::Copy => actions.push(Action::Copy),
                    ClipboardEvent::Cut => actions.push(Action::Cut),
                    ClipboardEvent::Paste(text) => {
                        // Content copied here (also in another instance) comes back as JSON.
                        if let Some(clipboard) = Clipboard::from_json_str(&text) {
                            self.session.take_system_clipboard(clipboard);
                        }
                        actions.push(Action::Paste);
                    }
                    ClipboardEvent::CopySettings => actions.push(Action::CopySettings),
                    ClipboardEvent::PasteSettings(text) => {
                        // Settings copied in another window of the program come back as
                        // JSON; any other text leaves the store as it is.
                        if let Some(settings) = fhs_core::Settings::from_json_str(&text) {
                            self.session.settings = Some(settings);
                        }
                        actions.push(Action::PasteSettings);
                    }
                }
            }
        }

        let editing = !typing
            && !self.state.help_open
            && !self.state.mcp_info_open
            && !self.state.samples_open
            && !asking;
        // Tab never reaches egui (`raw_input_hook`): it would move the keyboard focus.
        let tab = std::mem::take(&mut self.tab_pressed);
        let keys = ctx.input_mut(|i| {
            let mut consume = |m, k| i.consume_key(m, k);
            let ctrl = Modifiers::COMMAND;
            let mut out = Vec::new();
            let on = |pressed: bool, action: Action, out: &mut Vec<Action>| {
                if pressed {
                    out.push(action);
                }
            };
            // Shortcuts with Ctrl first: a pattern without Shift also takes the key with
            // Shift held.
            // While the popup for unsaved changes asks, only it is answered.
            if !asking {
                on(
                    consume(ctrl | Modifiers::SHIFT, Key::S),
                    Action::SaveAs,
                    &mut out,
                );
                on(consume(ctrl, Key::S), Action::Save, &mut out);
                on(consume(ctrl, Key::O), Action::Open, &mut out);
            }
            if editing {
                on(consume(ctrl, Key::Z), Action::Undo, &mut out);
                on(consume(ctrl, Key::Y), Action::Redo, &mut out);
                // Ctrl+Shift+E: bake and export (`BAKE-5`). E alone is the Rotate tool.
                on(
                    consume(ctrl | Modifiers::SHIFT, Key::E),
                    Action::BakeExport { show_tab: false },
                    &mut out,
                );
                on(consume(ctrl, Key::D), Action::Duplicate, &mut out);
                on(consume(ctrl, Key::A), Action::SelectAll, &mut out);
                on(
                    consume(Modifiers::NONE, Key::Delete),
                    Action::Delete,
                    &mut out,
                );
                // Alt+H before H: `consume_key` takes Alt+H for a pattern without Alt too.
                on(consume(Modifiers::ALT, Key::H), Action::UnhideAll, &mut out);
                on(
                    consume(Modifiers::NONE, Key::H),
                    Action::ToggleVisible,
                    &mut out,
                );
                on(consume(Modifiers::NONE, Key::F), Action::Frame, &mut out);
                for (key, mode) in [
                    (Key::Num1, Mode::Card),
                    (Key::Num2, Mode::Strand),
                    (Key::Num3, Mode::Spline),
                ] {
                    on(consume(Modifiers::NONE, key), Action::Mode(mode), &mut out);
                }
            }
            let tool = if editing {
                [
                    (Key::Q, Tool::Select),
                    (Key::W, Tool::Move),
                    (Key::E, Tool::Rotate),
                    (Key::R, Tool::Scale),
                    (Key::T, Tool::Edit),
                ]
                .into_iter()
                .find(|(key, _)| consume(Modifiers::NONE, *key))
                .map(|(_, tool)| tool)
            } else {
                None
            };
            (
                consume(Modifiers::NONE, Key::F1),
                consume(Modifiers::NONE, Key::F2),
                consume(Modifiers::NONE, Key::F3),
                consume(Modifiers::NONE, Key::F10),
                // Esc in a text field belongs to the field: it ends the input; in the popup
                // for unsaved changes it means Cancel (the popup reads it itself).
                !typing && !asking && consume(Modifiers::NONE, Key::Escape),
                tool,
                out,
            )
        });
        let (f1, f2, f3, f10, escape, tool, key_actions) = keys;
        actions.extend(key_actions);

        if tab {
            self.state.ui_hidden = !self.state.ui_hidden;
        }
        if f1 {
            self.state.view = ViewMode::Uv;
        }
        if f2 {
            self.state.view = ViewMode::View3d;
        }
        if f3 {
            self.state.view = ViewMode::Split;
        }
        if f10 || help_text {
            self.state.help_open = !self.state.help_open;
        }
        if escape {
            // One level at a time: the help, a running drag, then the selection.
            if self.state.help_open {
                self.state.help_open = false;
            } else if self.state.samples_open {
                // The key is taken here, before the popup could see it.
                self.state.samples_open = false;
            } else if self.state.mcp_info_open {
                self.state.mcp_info_open = false;
            } else if self.editor.gestures.is_dragging() {
                self.editor.gestures.cancel(&mut self.session);
            } else {
                self.session.escape();
            }
        }
        if let Some(tool) = tool {
            self.session.tool = tool;
        }
        for action in actions {
            self.apply(ctx, action);
        }

        // A mesh file replaces the scene; anything else is reported.
        let dropped = ctx.input(|i| i.raw.dropped_files.clone());
        for file in dropped {
            let path = file.path().to_path_buf();
            if is_model_path(&path) {
                self.load_scene(path);
            } else if is_project_path(&path) {
                self.request(ctx, PendingAction::Open(path));
            } else {
                self.notices
                    .warn(tr().unsupported_drop(&file_name(&path)), now);
            }
        }

        self.poll_import(now);
        if self.incoming.is_none() && now >= self.next_queued_load_at {
            if let Some(path) = self.load_queue.pop_front() {
                self.load_scene(path);
            }
        }
        if let Some(scene) = &mut self.scene {
            for text in scene.notices.drain(..) {
                self.notices.warn(text, now);
            }
        }

        // HDRI selection (folder, thumbnails) and environment changes: messages about
        // broken or missing files.
        self.hdri_picker.poll(ctx);
        for text in self
            .hdri_picker
            .take_notices()
            .into_iter()
            .chain(self.renderer.take_notices())
        {
            self.notices.warn(text, now);
        }

        // Collect finished background work every frame, whether a viewport renders or
        // not — otherwise it counts as pending forever and the window keeps repainting.
        self.renderer.poll_background(self.scene.as_mut());
        let scene_pending = self
            .scene
            .as_ref()
            .is_some_and(|s| s.analysis_pending() || s.textures_pending());
        if self.incoming.is_some()
            || !self.load_queue.is_empty()
            || scene_pending
            || self.renderer.work_pending()
            || self.hdri_picker.busy()
        {
            ctx.request_repaint_after(Duration::from_millis(16));
        }
    }

    fn orientation_name(&self) -> &'static str {
        match self.session.material().orient {
            Orient::Horizontal => tr().doc_horizontal,
            Orient::Vertical => tr().doc_vertical,
        }
    }

    /// H acts on the meshes once the mesh selection changed, on the cards once something
    /// was selected there (`Session::set_sel` sets the focus back).
    fn track_focus(&mut self) {
        let selection: Vec<u32> = self
            .scene
            .as_ref()
            .map(|s| s.selection.iter().map(|id| id.0).collect())
            .unwrap_or_default();
        if selection != self.mesh_selection {
            self.mesh_selection = selection;
            self.session.focus = Focus::Meshes;
        }
    }

    /// Shows what the session has to say and keeps the window title in step with the file.
    fn after_frame(&mut self, ctx: &egui::Context) {
        let now = ctx.input(|i| i.time);
        self.panel_state.bake.poll(ctx, &mut self.session);
        // Copied settings go to the system clipboard as JSON. Only with text there does the
        // system send a paste event on Ctrl+Shift+V; the store of the session itself does
        // not depend on what the system clipboard holds afterwards.
        if let Some(text) = self.session.take_system_text() {
            ctx.copy_text(text);
        }
        for note in self.session.take_notes() {
            match note {
                Note::Info(text) => self.notices.info(text, now),
                Note::Warn(text) => self.notices.warn(text, now),
            }
        }
        // A slider drag or a run of typing is one undo step; it ends when neither a
        // button is held nor a field has the keyboard.
        if !ctx.input(|i| i.pointer.any_down()) && !ctx.egui_wants_keyboard_input() {
            self.session.editor.break_coalescing();
        }
        let title = format!("{} – FastHairStrand", self.project_label());
        if title != self.window_title {
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title.clone()));
            self.window_title = title;
        }
    }

    /// File name of the project, with a star while it has unsaved changes.
    fn project_label(&self) -> String {
        let name = self.session.file_name();
        if self.session.editor.is_modified() {
            format!("{name} *")
        } else {
            name
        }
    }

    /// The centre of the window: UV work area and/or 3D viewport with its mesh outliner.
    fn centre(
        &mut self,
        ui: &mut egui::Ui,
        window_moving: bool,
        mesh_uv: &MeshUvData,
        hidden_slots: &[(MeshId, MaterialId)],
    ) {
        let rect = ui.available_rect_before_wrap();
        let now = ui.input(|i| i.time);
        let texts = tr();

        // Without focus or minimised the 3D scene is not rendered anew; the last image is
        // shown and the GPU stays idle. Input counts like focus: when key or mouse events
        // arrive the window is active in fact, even if the focus message of the system
        // lags behind.
        let has_input = ui.input(|i| {
            i.events.iter().any(|e| {
                matches!(
                    e,
                    egui::Event::Key { .. }
                        | egui::Event::PointerMoved(_)
                        | egui::Event::PointerButton { .. }
                        | egui::Event::MouseWheel { .. }
                )
            })
        });
        // The played drag of `--bench-drag` counts like a drag by hand: with focus.
        let benching = self.bench.as_ref().is_some_and(DragBench::running);
        let render_allowed = !window_moving
            && ui.input(|i| {
                (i.focused || has_input || benching) && !i.viewport().minimized.unwrap_or(false)
            });

        let layout = centre_layout(rect, &self.state);
        let channel = self.state.channel.label(texts);

        if let Some(uv_rect) = layout.uv {
            let label = texts.uv_label(
                &self.session.material().name,
                self.session.material().ratio,
                self.orientation_name(),
                channel,
                self.session.mode,
            );
            self.editor.show(
                ui,
                uv_rect,
                WorkArea {
                    session: &mut self.session,
                    quality: self.state.quality.core(),
                    channel: self.state.channel.display(),
                    ui_hidden: self.state.ui_hidden,
                    show_mesh_uvs: self.state.show_mesh_uvs,
                    label,
                    mesh_uv,
                    strand_settings: self.strand_settings,
                    background: self.settings.uv_background,
                    mesh_uv_opacity: self.settings.mesh_uv_opacity / 100.0,
                    hidden_slots,
                    scene: self.scene.as_mut(),
                    renderer: &mut self.renderer,
                },
            );
        } else {
            self.editor.hovered = false;
            self.editor.hover_uv = None;
        }

        if let Some(outliner_rect) = layout.mesh_outliner {
            let assigned = self.mesh_outliner.show(
                ui,
                outliner_rect,
                &mut self.state.mesh_outliner_collapsed,
                self.scene.as_mut(),
            );
            if let Some((ids, group)) = assigned {
                self.assign_shading(&ids, group);
                // Shown in this frame already, not one later.
                self.sync_scene_with_project(now);
                self.refresh_hair_slots();
            }
        }

        // Anti-aliasing of the 3D viewport (`3D-9`): the setting of the hair bar reaches the
        // renderer here. A standing picture is refined also without focus, but not while the
        // window is moved or minimised.
        let aa_changed = self.renderer.anti_aliasing() != self.settings.viewport_aa;
        self.renderer.set_anti_aliasing(self.settings.viewport_aa);
        let refine_allowed =
            !window_moving && !ui.input(|i| i.viewport().minimized.unwrap_or(false));

        // Hair shader and live maps follow the project before the 3D picture is rendered.
        let hair_stale = self.sync_hair(ui.ctx(), layout.view3d.is_some());
        // While the live maps are rendered anew the 3D picture is about to change.
        let maps_changing = self.renderer.hair_maps_pending();
        let loading = self.renderer.work_pending()
            || self.scene.as_ref().is_some_and(SceneView::textures_pending);
        let settled = self.was_loading && !loading;
        self.was_loading = loading;
        if let Some(view_rect) = layout.view3d {
            let incoming = self.incoming.as_ref().map(|s| s.title.as_str());
            let has_hair = self.scene.as_ref().is_some_and(scene_has_hair);
            // A render view the live maps do not hold leaves the hair shaded; say so.
            let shows_channel = self.state.channel == RenderChannel::Shaded
                || hair_view(self.state.channel) != HairView::Shaded;
            let label = if shows_channel || !has_hair {
                texts.label_3d(channel)
            } else {
                texts.label_3d_shaded_instead(channel, RenderChannel::Shaded.label(texts))
            };
            // The controls work on a copy of the values of the project; what they change
            // goes back as a command (`3D-6`).
            let hair_before = hair_params(&self.session.project().scene.hair);
            let mut hair_now = hair_before;
            let hair = (!self.state.ui_hidden).then_some(HairBarFrame {
                params: &mut hair_now,
                collapsed: &mut self.settings.hair_bar_collapsed,
                has_hair,
                anti_aliasing: &mut self.settings.viewport_aa,
            });
            let active = self.session.active_id();
            let materials = (!self.state.ui_hidden).then_some(MaterialPanelFrame {
                slots: &self.hair_slots,
                project: self.session.project(),
                active: &active,
                collapsed: self.settings.material_panel_collapsed,
            });
            let result = self.viewport.show(
                ui,
                view_rect,
                Frame3d {
                    scene: self.scene.as_mut(),
                    incoming,
                    renderer: &mut self.renderer,
                    render_allowed,
                    force_render: hair_stale || settled || aa_changed,
                    refine_allowed,
                    changing: maps_changing,
                    hair,
                    materials,
                    label,
                },
            );
            if hair_now != hair_before {
                self.set_hair(&hair_before, &hair_now);
            }
            // The material window: assignments are commands (`MAT-5`), a click on a card
            // shows its material ID in the UV-Space.
            for action in result {
                match action {
                    SlotAction::Assign {
                        mesh,
                        slot,
                        material,
                    } => self.session.assign_slot(&mesh, &slot, material.as_deref()),
                    SlotAction::Activate(id) => self.session.set_active(&id),
                    // A setting of the program, saved like the others.
                    SlotAction::SetCollapsed(collapsed) => {
                        self.settings.material_panel_collapsed = collapsed;
                    }
                }
                ui.ctx().request_repaint();
            }
            // `--camera=`: once the scene was framed and drawn for the first time.
            if let (Some([yaw, pitch, zoom]), Some(scene)) = (self.startup_camera, &mut self.scene)
            {
                if scene.gpu.is_some() {
                    // The zoom is a factor on the distance that frames the scene from this
                    // direction (`3D-10`).
                    self.viewport
                        .start_camera(scene, yaw, pitch, zoom.clamp(0.05, 20.0));
                    self.startup_camera = None;
                    ui.ctx().request_repaint();
                }
            }
        } else {
            self.viewport.hovered = false;
        }

        // After the viewports: the divider reaches two points into both and must win the
        // pointer there.
        if let Some(splitter_rect) = layout.splitter {
            self.splitter(ui, rect, splitter_rect);
        }

        // Below the tool and snap buttons of the work area, and clear of the hair controls
        // in the 3D viewport.
        let hair_bar = layout
            .view3d
            .and_then(|_| self.viewport.hair_bar_rect())
            .filter(|_| !self.state.ui_hidden);
        if self
            .notices
            .show(ui, rect, rect.top() + 44.0, now, hair_bar)
        {
            ui.ctx().request_repaint_after(Duration::from_millis(100));
        }

        if ui.input(|i| !i.raw.hovered_files.is_empty()) {
            let area = rect.shrink(10.0);
            ui.painter()
                .rect_filled(area, 8.0, theme::ACCENT.gamma_multiply(0.25));
            ui.painter().rect_stroke(
                area,
                8.0,
                Stroke::new(2.0, theme::ACCENT_BRIGHT),
                StrokeKind::Inside,
            );
            ui.painter().text(
                area.center(),
                Align2::CENTER_CENTER,
                texts.drop_overlay,
                FontId::proportional(16.0),
                Color32::WHITE,
            );
        }
    }

    /// Divider of the split view (spec `UV-1`): dragging changes the share of the UV side
    /// within its limits, a double click resets it to 50 / 50.
    fn splitter(&mut self, ui: &mut egui::Ui, centre: egui::Rect, rect: egui::Rect) {
        let response = ui
            .interact(
                rect.expand2(egui::vec2(2.0, 0.0)),
                ui.id().with("splitter"),
                Sense::click_and_drag(),
            )
            .on_hover_text(tr().splitter_tip);
        if response.double_clicked() {
            self.state.set_split(0.5);
        } else if response.dragged() {
            if let Some(pos) = response.interact_pointer_pos() {
                let usable = (centre.width() - SPLITTER_WIDTH).max(1.0);
                self.state
                    .set_split((pos.x - SPLITTER_WIDTH * 0.5 - centre.left()) / usable);
            }
        }
        let active = response.hovered() || response.dragged();
        if active {
            ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
        }
        let fill = if active {
            theme::ACCENT
        } else {
            theme::SPLITTER
        };
        ui.painter().rect_filled(rect, 0.0, fill);
        ui.painter().rect_filled(
            egui::Rect::from_center_size(rect.center(), egui::vec2(2.0, 32.0)),
            1.0,
            theme::SPLITTER_GRIP,
        );
    }
}

/// Frame of the bars at the top and bottom.
fn bar_frame() -> egui::Frame {
    egui::Frame::NONE
        .fill(theme::PANEL_DARK)
        .inner_margin(egui::Margin::symmetric(6, 0))
}

fn panel_frame() -> egui::Frame {
    egui::Frame::NONE.fill(theme::PANEL)
}

/// What the clipboard keys of a frame ask for.
#[derive(Debug, PartialEq)]
enum ClipboardEvent {
    Copy,
    Cut,
    /// Ctrl+V with the text of the system clipboard.
    Paste(String),
    /// Ctrl+Shift+C (`OBJ-12`).
    CopySettings,
    /// Ctrl+Shift+V with the text of the system clipboard.
    PasteSettings(String),
}

/// Sorts the clipboard events of a frame. Ctrl+C and Ctrl+V reach egui as events of their
/// own, not as keys, and they do so with Shift held as well: then they mean the settings
/// of an entry instead of the entry, and never both.
fn clipboard_events(events: &[egui::Event], shift: bool) -> Vec<ClipboardEvent> {
    events
        .iter()
        .filter_map(|event| match event {
            egui::Event::Copy if shift => Some(ClipboardEvent::CopySettings),
            egui::Event::Paste(text) if shift => Some(ClipboardEvent::PasteSettings(text.clone())),
            egui::Event::Copy => Some(ClipboardEvent::Copy),
            egui::Event::Cut => Some(ClipboardEvent::Cut),
            egui::Event::Paste(text) => Some(ClipboardEvent::Paste(text.clone())),
            _ => None,
        })
        .collect()
}

impl eframe::App for FastHairStrandApp {
    fn raw_input_hook(&mut self, ctx: &egui::Context, raw_input: &mut egui::RawInput) {
        if !take_tab(&mut raw_input.events) {
            return;
        }
        // In a text field Tab ends the input, like Enter; anywhere else it hides or shows
        // the user interface (`UV-1`).
        match ctx.memory(|memory| memory.focused()) {
            Some(id) => ctx.memory_mut(|memory| memory.surrender_focus(id)),
            None => self.tab_pressed = true,
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        if self.frames == 0 {
            log::info!(
                "Erstes Bild {:.0} ms nach Prozessstart",
                crate::PROCESS_START
                    .get()
                    .map(|t| t.elapsed().as_secs_f64() * 1000.0)
                    .unwrap_or(0.0)
            );
        }
        self.frames += 1;
        let ctx = ui.ctx().clone();
        self.guard_close(&ctx);
        self.handle_global_input(&ctx);
        let window_moving = self.track_window_geometry(&ctx);
        // `--bench-drag=<s>,free` measures what a frame costs: no waiting during the run.
        let unpaced = self
            .bench
            .as_ref()
            .is_some_and(|bench| bench.free && bench.running());
        if !unpaced {
            self.pacer.pace(window_moving);
        }

        self.track_focus();
        self.serve_mcp(&ctx);
        self.run_bench(&ctx);
        let now = ctx.input(|i| i.time);
        self.sync_scene_with_project(now);
        self.refresh_hair_slots();
        // Islands and snap candidates of the selected meshes, for the Card tab and the
        // work area alike: in the UV space of the active material ID and only of the
        // slots that show it (A3).
        let hidden_slots = self.hidden_slots();
        let mesh_uv = self.editor.mesh_uv.get(
            self.scene.as_ref(),
            self.state.show_mesh_uvs,
            self.session.material().size(),
            &hidden_slots,
        );

        if !self.state.ui_hidden {
            let project_name = self.project_label();
            let mut actions = Vec::new();
            egui::Panel::top("top_bar")
                .exact_size(top_bar::HEIGHT)
                .frame(bar_frame())
                .show(ui, |ui| {
                    actions = self.top_bar.show(
                        ui,
                        &mut self.state,
                        &self.session,
                        &project_name,
                        &self.settings.recent,
                    );
                });
            for action in actions {
                self.apply(&ctx, action);
            }

            let hint = tr().status_hint(self.session.mode, self.session.tool);
            egui::Panel::bottom("status_bar")
                .exact_size(status_bar::HEIGHT)
                .frame(bar_frame().inner_margin(egui::Margin::symmetric(10, 0)))
                .show(ui, |ui| {
                    status_bar::show(
                        ui,
                        &Status {
                            hint: &hint,
                            uv: self.editor.hover_uv,
                            zoom_percent: self.editor.view.zoom_percent(),
                            undo: self.session.editor.undo_len(),
                            redo: self.session.editor.redo_len(),
                            mcp: self.mcp.as_ref().map(|link| link.url.as_str()),
                        },
                    );
                });

            egui::Panel::left("cards_outliner")
                .default_size(panels::LEFT_WIDTH)
                .min_size(200.0)
                .frame(panel_frame())
                .show(ui, |ui| self.outliner.show(ui, &mut self.session));

            let environment = self.renderer.environment_status().clone();
            let mut picked = None;
            let mut show_channel = None;
            egui::Panel::right("properties")
                .default_size(panels::RIGHT_WIDTH)
                .min_size(260.0)
                .frame(panel_frame())
                .show(ui, |ui| {
                    let result = panels::properties(
                        ui,
                        &mut self.session,
                        &mut self.panel_state,
                        &mesh_uv.islands,
                        &BakeContext {
                            device: self.renderer.device(),
                            queue: self.renderer.queue(),
                            settings: self.strand_settings,
                        },
                        DocTab {
                            scene_file: self.scene.as_ref().map(|s| s.title.as_str()),
                            hdri_picker: &mut self.hdri_picker,
                            environment: &environment,
                            // The tab scrolls as a whole; no second scroll area inside.
                            hdri_list_height: f32::INFINITY,
                            uv_background: &mut self.settings.uv_background,
                            mesh_uv_opacity: &mut self.settings.mesh_uv_opacity,
                        },
                    );
                    picked = result.doc.environment;
                    show_channel = result.show_channel;
                });
            if let Some(channel) = show_channel {
                // A click on a baked map shows that channel in the viewports.
                self.state.channel = RenderChannel::of_channel(channel);
            }
            if let Some(source) = picked {
                // Into the project (`DOC-3`, an undo step) and remembered for new projects;
                // `sync_scene_with_project` hands it to the renderer.
                self.settings.hdri = source.to_setting();
                self.hdri_override = false;
                self.session.apply(&Command::SceneEnvironmentSet {
                    hdri: source.to_setting().unwrap_or_default(),
                });
            }
        }

        egui::CentralPanel::default()
            .frame(egui::Frame::NONE)
            .show(ui, |ui| {
                self.centre(ui, window_moving, &mesh_uv, &hidden_slots)
            });

        self.after_frame(&ctx);
        self.unsaved_popup(&ctx);
        // The question before a material ID with cards is deleted (decided 2026-12-15).
        if let Some((name, cards)) = self.session.delete_question() {
            if let Some(delete) = confirm_delete::show(&ctx, &name, cards) {
                self.session.answer_delete(delete);
            }
        }
        help::show(&ctx, &mut self.state.help_open);
        // File → Select Sample: a click on a tile opens that sample like File → Open does,
        // with the question about unsaved changes first (`FILE-3`).
        if let Some(sample) = self.sample_picker.show(&ctx, &mut self.state.samples_open) {
            self.request(&ctx, PendingAction::OpenSample(sample));
        }
        mcp_info::show(
            &ctx,
            &mut self.state.mcp_info_open,
            self.mcp.as_ref().map(|link| link.url.as_str()),
        );

        // An applied colour preset counts as two colours used (`COL-6`).
        for color in self.session.take_used_colors() {
            self.panel_state.recent_colors.push(color);
        }
        // The colour popup keeps its list in the panel state; the settings file follows it.
        if self.settings.recent_colors != self.panel_state.recent_colors {
            self.settings.recent_colors = self.panel_state.recent_colors.clone();
        }
        // Saved as soon as the mouse is released, in a background thread; a change made
        // while a button is held (dragging) is written once at the end.
        if self.settings != self.settings_saved && !ctx.input(|i| i.pointer.any_down()) {
            self.settings.save_in_background();
            self.settings_saved = self.settings.clone();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CENTRE: egui::Rect =
        egui::Rect::from_min_max(egui::pos2(300.0, 34.0), egui::pos2(1100.0, 834.0));

    #[test]
    fn split_view_places_uv_left_and_3d_right_of_the_divider() {
        let mut state = UiState::default();
        let layout = centre_layout(CENTRE, &state);
        let (uv, splitter, outliner, view) = (
            layout.uv.expect("uv"),
            layout.splitter.expect("splitter"),
            layout.mesh_outliner.expect("outliner"),
            layout.view3d.expect("3d"),
        );
        assert_eq!(uv.left(), CENTRE.left());
        assert_eq!(uv.right(), splitter.left());
        assert!((splitter.width() - SPLITTER_WIDTH).abs() < 1e-3);
        assert_eq!(splitter.right(), outliner.left());
        assert_eq!(outliner.right(), view.left());
        assert_eq!(view.right(), CENTRE.right());
        assert!((uv.width() - (800.0 - SPLITTER_WIDTH) * 0.5).abs() < 1e-3);
        assert!((outliner.width() - mesh_outliner::WIDTH).abs() < 1e-3);

        state.mesh_outliner_collapsed = true;
        let collapsed = centre_layout(CENTRE, &state).mesh_outliner.expect("strip");
        assert!((collapsed.width() - mesh_outliner::COLLAPSED_WIDTH).abs() < 1e-3);
    }

    #[test]
    fn single_views_take_the_whole_centre_and_f1_hides_the_mesh_outliner() {
        let mut state = UiState {
            view: ViewMode::Uv,
            ..UiState::default()
        };
        let layout = centre_layout(CENTRE, &state);
        assert_eq!(layout.uv, Some(CENTRE));
        assert!(layout.view3d.is_none() && layout.mesh_outliner.is_none());
        assert!(layout.splitter.is_none());

        state.view = ViewMode::View3d;
        let layout = centre_layout(CENTRE, &state);
        assert!(layout.uv.is_none() && layout.splitter.is_none());
        assert!(layout.mesh_outliner.is_some());

        // Tab hides the outliner with the rest of the UI; the viewport takes its place.
        state.ui_hidden = true;
        let layout = centre_layout(CENTRE, &state);
        assert!(layout.mesh_outliner.is_none());
        assert_eq!(layout.view3d, Some(CENTRE));
    }

    #[test]
    fn the_hair_switch_sets_named_controls_and_skips_what_it_does_not_know() {
        let mut params = HairParams::default();
        apply_hair_switch("scatter=0.2, Roughness=0.15,backlit=9,unlit", &mut params);
        assert_eq!(params.scatter, 0.2);
        assert_eq!(params.roughness, 0.15);
        assert_eq!(params.backlit, 2.0, "clamped to the range");
        assert!(params.unlit);
        assert_eq!(params.specular, HairParams::default().specular);
        apply_hair_switch("unlit=0,shine=3,tangent=abc,specular", &mut params);
        assert!(!params.unlit);
        assert_eq!(params.tangent, 0.0);
        assert_eq!(params.specular, 1.0, "a bare name means 1");
    }

    #[test]
    fn render_views_without_a_live_map_leave_the_hair_shaded() {
        for channel in RenderChannel::ALL {
            let view = hair_view(channel);
            let shaded = matches!(
                channel,
                RenderChannel::Shaded | RenderChannel::Normal | RenderChannel::AmbientOcclusion
            );
            assert_eq!(view == HairView::Shaded, shaded, "{channel:?}");
        }
    }

    fn tab(pressed: bool, modifiers: egui::Modifiers) -> egui::Event {
        egui::Event::Key {
            key: egui::Key::Tab,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers,
        }
    }

    /// `OBJ-12`: with Shift held, the copy and paste keys mean the settings of an entry and
    /// do not also copy or paste the entry.
    #[test]
    fn shift_turns_copy_and_paste_into_the_settings_commands() {
        let events = [
            egui::Event::Copy,
            egui::Event::PointerGone,
            egui::Event::Paste("text".into()),
            egui::Event::Cut,
        ];
        assert_eq!(
            clipboard_events(&events, false),
            [
                ClipboardEvent::Copy,
                ClipboardEvent::Paste("text".into()),
                ClipboardEvent::Cut
            ]
        );
        assert_eq!(
            clipboard_events(&events, true),
            [
                ClipboardEvent::CopySettings,
                ClipboardEvent::PasteSettings("text".into()),
                // Ctrl+Shift+X stays what it was.
                ClipboardEvent::Cut
            ]
        );
        assert!(clipboard_events(&[egui::Event::PointerGone], true).is_empty());
    }

    #[test]
    fn tab_is_taken_out_of_the_events_before_egui_sees_it() {
        use egui::Modifiers;
        let text = egui::Event::Text("a".to_owned());
        let mut events = vec![
            tab(true, Modifiers::NONE),
            text.clone(),
            tab(false, Modifiers::NONE),
        ];
        assert!(take_tab(&mut events));
        assert_eq!(events, vec![text.clone()]);
        // Shift+Tab would walk the focus backwards: gone as well, but no hotkey.
        let mut events = vec![tab(true, Modifiers::SHIFT), text.clone()];
        assert!(!take_tab(&mut events));
        assert_eq!(events, vec![text.clone()]);
        // Alt+Tab is none of our business.
        let mut events = vec![tab(true, Modifiers::ALT)];
        assert!(!take_tab(&mut events));
        assert_eq!(events.len(), 1);
        assert!(!take_tab(&mut vec![text]));
    }

    /// Why `take_tab` exists (found with a real keyboard at the running program): one Tab
    /// that reaches egui focuses a widget, and from then on the application believes the
    /// user is typing.
    #[test]
    fn a_tab_that_reaches_egui_focuses_a_widget_and_one_that_is_taken_does_not() {
        use crate::ui::test_harness::Harness;
        let widget = |ui: &mut egui::Ui| {
            let _ = ui.button("focusable");
        };
        let mut harness = Harness::new(300.0, 200.0);
        harness.frame(vec![], widget);
        harness.frame(vec![tab(true, egui::Modifiers::NONE)], widget);
        harness.frame(vec![], widget);
        assert!(harness.ctx.egui_wants_keyboard_input());

        let mut harness = Harness::new(300.0, 200.0);
        harness.frame(vec![], widget);
        let mut events = vec![tab(true, egui::Modifiers::NONE)];
        assert!(take_tab(&mut events));
        harness.frame(events, widget);
        harness.frame(vec![], widget);
        assert!(!harness.ctx.egui_wants_keyboard_input());
    }

    /// `3D-6`: what the hair controls change goes into the project as plain numbers.
    #[test]
    fn hair_changes_name_only_what_moved_and_are_rounded() {
        let before = hair_params(&HairLook::default());
        assert_eq!(before, HairParams::default());
        assert!(hair_changes(&before, &before).is_empty());

        let mut after = before;
        after.scatter = 0.6 + 0.07;
        let props = hair_changes(&before, &after);
        assert_eq!(props.len(), 1);
        // 0.67 as `f32` is 0.6700000166893005 as `f64`; the file gets 0.67.
        assert_eq!(props["scatter"], serde_json::json!(0.67));

        after.unlit = true;
        after.tangent = -0.25;
        let props = hair_changes(&before, &after);
        assert_eq!(props.len(), 3);
        assert_eq!(props["unlit"], serde_json::json!(true));
        assert_eq!(props["tangent"], serde_json::json!(-0.25));

        // A project file with values outside the ranges does not reach the shader as such.
        let wild = HairLook {
            roughness: 0.0,
            backlit: 40.0,
            ..HairLook::default()
        };
        let params = hair_params(&wild);
        assert_eq!((params.roughness, params.backlit), (0.1, 2.0));
    }

    #[test]
    fn only_a_mesh_import_call_names_a_file_to_load_ahead() {
        let call = |name: &str, arguments: &str| {
            format!(
                r#"{{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{{"name":"{name}","arguments":{arguments}}}}}"#
            )
        };
        assert_eq!(
            mesh_import_path(&call("mesh_import", r#"{"path":"W:/a/Head.glb"}"#)),
            Some(PathBuf::from("W:/a/Head.glb"))
        );
        assert_eq!(mesh_import_path(&call("mesh_import", "{}")), None);
        assert_eq!(
            mesh_import_path(&call("mesh_list", r#"{"path":"x.glb"}"#)),
            None
        );
        assert_eq!(
            mesh_import_path(r#"{"jsonrpc":"2.0","id":1,"method":"tools/list"}"#),
            None
        );
        assert_eq!(mesh_import_path("not json"), None);
    }

    #[test]
    fn model_files_are_recognised_by_extension_only() {
        assert!(is_model_path(Path::new("a/Head.FBX")));
        assert!(is_model_path(Path::new("x.glb")) && is_model_path(Path::new("x.gltf")));
        assert!(!is_model_path(Path::new("project.fhs.json")));
        assert!(!is_model_path(Path::new("fbx")));
        assert!(is_project_path(Path::new("a/LongHair_A.fhs.json")));
        assert!(is_project_path(Path::new("plain.JSON")) && !is_project_path(Path::new("a.fbx")));
    }

    #[test]
    fn the_mesh_file_of_a_project_is_only_used_when_it_exists() {
        let project = Path::new("W:/nowhere/project.fhs.json");
        assert_eq!(resolve_mesh_file(project, ""), None);
        // Projects that come from the mockup name a file that is not on disk.
        assert_eq!(resolve_mesh_file(project, "SK_Head_Hair.fbx"), None);
        assert_eq!(resolve_mesh_file(project, "notes.txt"), None);
        // A path from somewhere else: the file of that name next to the project is taken.
        let samples = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../samples");
        assert_eq!(
            resolve_mesh_file(
                &samples.join("LongHair_A.fhs.json"),
                "D:/somewhere/else/HeadHair.glb"
            ),
            Some(samples.join("HeadHair.glb"))
        );
    }

    /// The second sample: two material IDs and the head whose fringe has their UVs.
    #[test]
    fn the_two_id_sample_names_its_own_head() {
        let samples = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../samples");
        let file = samples.join("LongHair_TwoIDs.fhs.json");
        let project = Project::load(&file).expect("the second sample project loads");
        assert_eq!(project.materials.len(), 2);
        assert_eq!(project.scene.mesh_file, "HeadHair_TwoIDs.glb");
        assert_eq!(
            named_mesh_of(&file, &project),
            Some(samples.join("HeadHair_TwoIDs.glb"))
        );
        // The two materials of the hair come to the two material IDs in turn (A2), the
        // fringe to the second. That one slot is assigned by hand as well, so the
        // sample shows both kinds of slot; it shows what it would show by itself.
        assert_eq!(project.scene.slots.len(), 1);
        assert_eq!(
            project.shown_materials([
                ("Hair_Long_Back", "M_Hair"),
                ("Hair_Fringe", "M_Hair_Fringe"),
                ("Hair_Fringe", "M_Hair"),
            ]),
            [(0, false), (1, true), (0, false)]
        );
    }

    #[test]
    fn the_sample_project_names_the_head_that_lies_next_to_it() {
        let samples = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../samples");
        let file = samples.join("LongHair_A.fhs.json");
        let project = Project::load(&file).expect("the sample project loads");
        // Opening the sample loads its mesh without further ado.
        assert_eq!(project.scene.mesh_file, "HeadHair.glb");
        assert_eq!(
            named_mesh_of(&file, &project),
            Some(samples.join("HeadHair.glb"))
        );
    }

    /// `FILE-5`: every sample of the folder loads, and each brings its own scene: it names
    /// a mesh that lies beside it, and its project says which meshes of that scene are hair
    /// (PBR-Hair), so the 3D viewport shows the hair of the project right after opening.
    /// The head stays in PBR-Default. No sample is known by name.
    #[test]
    fn every_sample_loads_and_shows_its_hair_on_a_mesh_beside_it() {
        let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../samples");
        let samples = crate::samples::list(&folder);
        assert!(samples.len() >= 20, "{}", samples.len());
        for sample in &samples {
            let project = Project::load(&sample.project)
                .unwrap_or_else(|error| panic!("{}: {error}", sample.file));
            assert!(project.card_count() > 0, "{}", sample.file);
            assert!(
                !project.scene.mesh_file.trim().is_empty(),
                "{} names no mesh",
                sample.file
            );
            let mesh = named_mesh_of(&sample.project, &project).unwrap_or_else(|| {
                panic!(
                    "{} names {}, which is missing",
                    sample.file, project.scene.mesh_file
                )
            });
            assert_eq!(
                mesh.parent(),
                sample.project.parent(),
                "{}: the mesh lies beside the project",
                sample.file
            );
            // Named by the file name alone: the two can be moved together.
            assert_eq!(
                Path::new(&project.scene.mesh_file).file_name(),
                Some(std::ffi::OsStr::new(&project.scene.mesh_file)),
                "{}",
                sample.file
            );
            let scene = fhs_render::scene::import::import_file(&mesh)
                .unwrap_or_else(|error| panic!("{}: {error}", sample.file));
            let mut view = SceneView::from_scene("sample", Some(mesh.clone()), scene);
            assert!(
                view.apply_project_shading(&project.scene),
                "{}: no mesh of the scene is named as hair",
                sample.file
            );
            let scene = view.scene().expect("ready");
            let hair = scene
                .meshes
                .iter()
                .filter(|mesh| view.shading_group(mesh.id) == ShadingGroup::PbrHair)
                .count();
            assert!(hair >= 1, "{}", sample.file);
            assert!(
                hair < scene.meshes.len(),
                "{}: the head stays in PBR-Default",
                sample.file
            );
            // Every name the project gives is a mesh of the scene.
            for name in project.scene.shading.keys() {
                assert!(
                    scene.meshes.iter().any(|mesh| &mesh.name == name),
                    "{}: the scene has no mesh {name}",
                    sample.file
                );
            }
            // Every material slot of the hair shows a material ID of the project.
            assert!(!view.hair_slots(&project).is_empty(), "{}", sample.file);
        }
    }

    /// A fresh folder for a test, inside the build output of the project.
    fn scratch(name: &str) -> PathBuf {
        let dir = absolute(
            &Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../target/test-tmp")
                .join(name),
        );
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("scratch folder");
        dir
    }

    /// The sample of the repository with this file name, and its bytes.
    fn repo_sample(file: &str) -> (Sample, Vec<u8>) {
        let folder = absolute(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../samples"));
        let sample = samples::list(&folder)
            .into_iter()
            .find(|sample| sample.file.ends_with(file))
            .unwrap_or_else(|| panic!("no sample {file}"));
        let bytes = std::fs::read(&sample.project).expect("readable");
        (sample, bytes)
    }

    /// Opens a sample the way File → Select Sample does, without the window.
    fn open_sample_in(session: &mut Session, sample: &Sample) -> Option<PathBuf> {
        let mut named = None;
        assert!(session.open_as_untitled(
            &sample.project,
            &sample.title,
            &sample_save_name(sample),
            |project| named = name_sample_mesh(&sample.project, project),
        ));
        named
    }

    /// `FILE-5` (decided 2026-12-16): a sample opens as an untitled project. It has no
    /// file, proposes a name of its own for saving, and is not modified: closing, New or
    /// another sample ask nothing until something was changed.
    #[test]
    fn a_sample_opens_as_an_untitled_project_that_is_not_modified() {
        let (sample, before) = repo_sample("LongHair_TwoIDs.fhs.json");
        let mut session = Session::default();
        let named = open_sample_in(&mut session, &sample);
        assert_eq!(session.path, None);
        assert_eq!(session.file_name(), tr().untitled_project);
        assert_eq!(session.project_name(), "Untitled");
        assert_eq!(session.save_file_name(), "LongHair_TwoIDs.fhs.json");
        assert!(!session.editor.is_modified());
        assert_eq!(session.editor.undo_len(), 0);
        // The project is the sample, except for how it names its mesh: in full, because
        // there is no project file any more the name could count from.
        let mesh = named.expect("the sample names its head");
        assert!(mesh.is_absolute() && mesh.is_file(), "{}", mesh.display());
        assert!(mesh.ends_with("samples/HeadHair_TwoIDs.glb"));
        assert_eq!(session.project().scene.mesh_file, mesh.to_string_lossy());
        let mut original = Project::load(&sample.project).expect("loads");
        assert_eq!(original.scene.mesh_file, "HeadHair_TwoIDs.glb");
        original.scene.mesh_file = session.project().scene.mesh_file.clone();
        assert_eq!(*session.project(), original);
        // A change makes it modified like any project; the sample file is untouched.
        session.add_material();
        assert!(session.editor.is_modified());
        assert_eq!(std::fs::read(&sample.project).expect("readable"), before);

        // A strand sample: a readable name to save under, and its own head beside it.
        let (strands, _) = repo_sample("Strands_Curly_Copper.fhs.json");
        let named = open_sample_in(&mut session, &strands).expect("the sample names its head");
        assert!(
            named.is_absolute() && named.is_file(),
            "{}",
            named.display()
        );
        assert!(named.ends_with("samples/strands/Strands_Curly_Copper.glb"));
        assert_eq!(session.project().scene.mesh_file, named.to_string_lossy());
        assert_eq!(session.save_file_name(), "Curly_Copper.fhs.json");
        assert!(!session.editor.is_modified());
        // File → New and opening a file forget the proposed name.
        session.new_project(Project::new_empty());
        assert_eq!(session.save_file_name(), tr().untitled_project);
    }

    /// A sample saved somewhere else finds its mesh when it is opened again, although
    /// nothing is copied; and the sample itself is not written to.
    #[test]
    fn a_saved_sample_finds_its_mesh_from_its_new_place() {
        let (sample, before) = repo_sample("LongHair_TwoIDs.fhs.json");
        let mut session = Session::default();
        let mesh = open_sample_in(&mut session, &sample).expect("its head");
        let dir = scratch("sample_saved");
        let target = dir.join("Mein Haar.fhs.json");
        // What `save_project` does before it writes.
        let reference = mesh_reference_for(
            &target,
            &session.project().scene.mesh_file,
            session.path.as_deref(),
            Some(&mesh),
        );
        assert_eq!(reference, None, "the full path is right from anywhere");
        assert!(session.save_to(&target));
        assert_eq!(session.path.as_deref(), Some(target.as_path()));
        assert_eq!(session.save_file_name(), "Mein Haar.fhs.json");
        assert!(!session.editor.is_modified());

        let saved = Project::load(&target).expect("the saved project loads");
        assert_eq!(named_mesh_of(&target, &saved), Some(mesh.clone()));
        assert_eq!(saved.materials.len(), 2);
        // Relative settings of the sample now count from the new place.
        assert_eq!(saved.bake.out, "export/");
        let entries: Vec<_> = std::fs::read_dir(&dir)
            .expect("folder")
            .flatten()
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(entries, ["Mein Haar.fhs.json"], "nothing is copied");
        assert_eq!(std::fs::read(&sample.project).expect("readable"), before);

        // Saved beside its mesh it names it by the file name alone, so that the two can
        // be moved together (only asked here, nothing is written into `samples`).
        let beside = mesh.with_file_name("Kopie.fhs.json");
        assert_eq!(
            mesh_reference_for(&beside, &saved.scene.mesh_file, Some(&target), Some(&mesh)),
            Some("HeadHair_TwoIDs.glb".to_owned())
        );
    }

    /// Save As of any project with a mesh: the name of the mesh is written anew where the
    /// old one would not lead to it from the new place.
    #[test]
    fn the_mesh_reference_follows_the_project_to_another_folder() {
        let dir = scratch("mesh_reference");
        let (a, b) = (dir.join("a"), dir.join("b"));
        for folder in [&a, &b, &a.join("meshes")] {
            std::fs::create_dir_all(folder).expect("folder");
        }
        let head = a.join("Head.glb");
        let inner = a.join("meshes").join("Head.glb");
        for file in [&head, &inner] {
            std::fs::write(file, "glb").expect("file");
        }
        let project = a.join("p.fhs.json");
        let full = |path: &Path| path.to_string_lossy().into_owned();

        // Beside the project, by name: saved again in that folder nothing changes …
        let same = mesh_reference_for(&a.join("q.fhs.json"), "Head.glb", Some(&project), None);
        assert_eq!(same, None);
        // … saved elsewhere the whole path is written.
        let moved = mesh_reference_for(&b.join("q.fhs.json"), "Head.glb", Some(&project), None);
        assert_eq!(moved, Some(full(&head)));
        // A whole path that points beside the new file becomes the name alone.
        assert_eq!(
            mesh_reference_for(&a.join("q.fhs.json"), &full(&head), None, None),
            Some("Head.glb".to_owned())
        );
        // A whole path stays right from anywhere else.
        assert_eq!(
            mesh_reference_for(&b.join("q.fhs.json"), &full(&head), Some(&project), None),
            None
        );
        // A subfolder: right as long as the project stays in its folder.
        let relative = "meshes/Head.glb";
        assert_eq!(
            mesh_reference_for(&a.join("q.fhs.json"), relative, Some(&project), None),
            None
        );
        assert_eq!(
            mesh_reference_for(&b.join("q.fhs.json"), relative, Some(&project), None),
            Some(full(&absolute(&inner)))
        );
        // Another file of the same name beside the new place is not the mesh of the project.
        std::fs::write(b.join("Head.glb"), "another").expect("file");
        assert_eq!(
            mesh_reference_for(&b.join("q.fhs.json"), "Head.glb", Some(&project), None),
            Some(full(&head))
        );
        // Nothing to find: no mesh named, or a name that leads nowhere and is not on screen.
        assert_eq!(
            mesh_reference_for(&b.join("q.fhs.json"), "", Some(&project), None),
            None
        );
        assert_eq!(
            mesh_reference_for(
                &b.join("q.fhs.json"),
                "Gone.glb",
                Some(&project),
                Some(&head)
            ),
            None
        );
        // A project without a file whose mesh is on screen (imported into a new project).
        assert_eq!(
            mesh_reference_for(&b.join("q.fhs.json"), "Head.glb", None, Some(&head)),
            Some(full(&head))
        );
    }

    /// The Save dialog of a project without a file starts where the user worked last and
    /// never inside the folder of the samples.
    #[test]
    fn the_save_dialog_does_not_start_in_the_samples_folder() {
        let dir = scratch("save_folder");
        let (work, samples_dir, docs) = (dir.join("work"), dir.join("samples"), dir.join("docs"));
        for folder in [&work, &samples_dir.join("strands"), &docs] {
            std::fs::create_dir_all(folder).expect("folder");
        }
        let recent = vec![
            samples_dir.join("strands").join("Saved_Here.fhs.json"),
            dir.join("gone").join("Old.fhs.json"),
            work.join("Mine.fhs.json"),
        ];
        // The newest entries lie in the samples folder or in a folder that is gone.
        assert_eq!(
            save_dialog_folder(&recent, Some(&samples_dir), Some(docs.clone())),
            Some(work.clone())
        );
        // Without the samples folder known the newest existing folder counts.
        assert_eq!(
            save_dialog_folder(&recent, None, Some(docs.clone())),
            Some(samples_dir.join("strands"))
        );
        // Nothing usable in the list: the documents folder, unless that is the samples.
        assert_eq!(
            save_dialog_folder(&recent[..2], Some(&samples_dir), Some(docs.clone())),
            Some(docs.clone())
        );
        let upper = PathBuf::from(samples_dir.to_string_lossy().to_uppercase());
        assert_eq!(
            save_dialog_folder(&[], Some(&upper), Some(samples_dir.join("strands"))),
            None
        );
        assert_eq!(save_dialog_folder(&[], Some(&samples_dir), None), None);
        // A folder that only starts with the same letters is not inside it.
        let other = dir.join("samples_mine");
        std::fs::create_dir_all(&other).expect("folder");
        assert_eq!(
            save_dialog_folder(&[other.join("X.fhs.json")], Some(&samples_dir), None),
            Some(other)
        );
    }
}
