//! Everything the MCP tools and headless commands need from the GPU and from mesh files.
//!
//! This crate knows `fhs-core` only. Rendering, baking and mesh import live in `fhs-render`;
//! the application implements [`Backend`] with it and hands the implementation to the
//! service. Two implementations come with this crate:
//!
//! - [`MockBackend`] records every call and answers with small, valid stand-in data. It is
//!   what the tests use, and it lets the wiring be tried before a renderer exists.
//! - [`UnavailableBackend`] refuses every call with a clear message. It is for a start mode
//!   or build in which no renderer can be created.

use std::path::{Path, PathBuf};

use fhs_core::model::{Bake, BakeFormat};
use fhs_core::{Channel, DisplayChannel, Project, Quality};
use serde::{Serialize, Serializer};

use crate::png::solid_rgb_png;

/// Why a backend could not do what was asked.
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum BackendError {
    /// The feature does not exist in this start mode or build.
    #[error("{what} is not available: {reason}")]
    Unavailable { what: String, reason: String },
    /// There is no mesh with this name.
    #[error("there is no mesh \"{name}\" (known: {})", list_or_none(.known))]
    UnknownMesh { name: String, known: Vec<String> },
    /// Anything else: file not found, GPU error, write error.
    #[error("{0}")]
    Failed(String),
}

fn list_or_none(names: &[String]) -> String {
    if names.is_empty() {
        "none, import a mesh first".to_owned()
    } else {
        names.join(", ")
    }
}

/// What a preview should show.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PreviewRequest {
    pub channel: DisplayChannel,
    /// Long side of the image in pixels; the short side follows from the layout of the
    /// material ID (`Material::texture_size`).
    pub size: u32,
    pub quality: Quality,
    /// Index of the material ID to render (`Project::materials`).
    pub material: usize,
}

/// A rendered preview.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreviewImage {
    /// The encoded PNG file.
    pub png: Vec<u8>,
    pub width: u32,
    pub height: u32,
}

/// What the bake of one material ID produced.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct BakeSummary {
    /// Id and name of the material ID.
    pub material: String,
    pub name: String,
    pub width: u32,
    pub height: u32,
    /// The channels that were rendered, in the order of `Channel::ALL`.
    pub channels: Vec<Channel>,
}

/// One file written by an export.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ExportedFile {
    #[serde(serialize_with = "lossy_path")]
    pub path: PathBuf,
    /// The channels in this file: one, or several for a packed texture.
    pub channels: Vec<Channel>,
    pub width: u32,
    pub height: u32,
    /// Id of the material ID the file belongs to.
    pub material: String,
}

/// Writes a path as text even if it is not valid Unicode, instead of failing.
fn lossy_path<P: AsRef<Path>, S: Serializer>(path: &P, serializer: S) -> Result<S::Ok, S::Error> {
    serializer.serialize_str(&path.as_ref().to_string_lossy())
}

/// Where the camera of a 3D picture looks from (`render_3d`, `MCP-4`): a direction by name.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ViewDirection {
    Front,
    Back,
    /// The figure's own left side: the camera stands on +X, named by what it shows of a
    /// figure that faces +Z. For a request like "from the left side". There is no `left`
    /// and no `right`: as sides of the world they showed the opposite side of the figure
    /// and were removed ([`ViewDirection::removed`]).
    FigureLeft,
    /// The figure's own right side: the camera stands on -X.
    FigureRight,
    Top,
    ThreeQuarter,
    /// The direction of the camera the scene has before the call: next to a window the
    /// camera of the 3D viewport, otherwise the one of a freshly loaded scene.
    Current,
}

impl ViewDirection {
    pub const ALL: [ViewDirection; 7] = [
        ViewDirection::Front,
        ViewDirection::Back,
        ViewDirection::FigureLeft,
        ViewDirection::FigureRight,
        ViewDirection::Top,
        ViewDirection::ThreeQuarter,
        ViewDirection::Current,
    ];

    /// Name in tool arguments and on the command line.
    pub fn name(self) -> &'static str {
        match self {
            ViewDirection::Front => "front",
            ViewDirection::Back => "back",
            ViewDirection::FigureLeft => "figure_left",
            ViewDirection::FigureRight => "figure_right",
            ViewDirection::Top => "top",
            ViewDirection::ThreeQuarter => "three_quarter",
            ViewDirection::Current => "current",
        }
    }

    /// Reads a name; case, `-`, `_` and spaces do not matter (`three-quarter`).
    pub fn parse(name: &str) -> Option<Self> {
        let plain = |text: &str| -> String {
            text.chars()
                .filter(|c| !matches!(c, '-' | '_' | ' '))
                .flat_map(char::to_lowercase)
                .collect()
        };
        let key = plain(name);
        Self::ALL.into_iter().find(|d| plain(d.name()) == key)
    }

    /// What to say to a caller that still asks for the views `left` or `right`: they were
    /// sides of the world and showed the opposite side of the figure, so they are gone.
    /// `None` for every other name.
    pub fn removed(name: &str) -> Option<String> {
        let (old, same, other) = match name.trim().to_ascii_lowercase().as_str() {
            "left" => ("left", "figure_right", "figure_left"),
            "right" => ("right", "figure_left", "figure_right"),
            _ => return None,
        };
        let side = |view: &str| {
            if view == "figure_left" {
                "left"
            } else {
                "right"
            }
        };
        Some(format!(
            "the view \"{old}\" was removed because it was a side of the world and showed the \
             opposite side of the figure. Use \"{other}\" for the figure's own {} side, or \
             \"{same}\" for the picture \"{old}\" used to give (the figure's {} side)",
            side(other),
            side(same)
        ))
    }

    pub fn names() -> Vec<&'static str> {
        Self::ALL.into_iter().map(Self::name).collect()
    }
}

/// How far a 3D picture is refined: the levels of the 3D viewport (`3D-9`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum AntiAliasing3d {
    /// The plain frame.
    Off,
    /// 16 pictures averaged: what a viewport that stands still shows by default.
    #[default]
    Standard,
    /// 64 pictures averaged.
    High,
}

impl AntiAliasing3d {
    pub const ALL: [AntiAliasing3d; 3] = [
        AntiAliasing3d::Off,
        AntiAliasing3d::Standard,
        AntiAliasing3d::High,
    ];

    pub fn name(self) -> &'static str {
        match self {
            AntiAliasing3d::Off => "off",
            AntiAliasing3d::Standard => "standard",
            AntiAliasing3d::High => "high",
        }
    }

    pub fn parse(name: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|level| level.name().eq_ignore_ascii_case(name.trim()))
    }

    pub fn names() -> Vec<&'static str> {
        Self::ALL.into_iter().map(Self::name).collect()
    }
}

/// What lies behind the scene in a 3D picture.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Background3d {
    /// The grey gradient the window paints under its 3D viewport.
    #[default]
    Viewport,
    /// Nothing: a PNG with an alpha channel.
    Transparent,
    /// One colour (sRGB, 8 bit).
    Color([u8; 3]),
}

impl Background3d {
    /// `viewport`, `transparent` or a colour as `#rrggbb`.
    pub fn parse(text: &str) -> Option<Self> {
        let text = text.trim();
        if text.eq_ignore_ascii_case("viewport") {
            return Some(Background3d::Viewport);
        }
        if text.eq_ignore_ascii_case("transparent") {
            return Some(Background3d::Transparent);
        }
        let hex = text.strip_prefix('#')?;
        if hex.len() != 6 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        let byte = |at: usize| u8::from_str_radix(&hex[at..at + 2], 16).ok();
        Some(Background3d::Color([byte(0)?, byte(2)?, byte(4)?]))
    }

    /// The text [`Background3d::parse`] reads.
    pub fn name(self) -> String {
        match self {
            Background3d::Viewport => "viewport".to_owned(),
            Background3d::Transparent => "transparent".to_owned(),
            Background3d::Color([r, g, b]) => format!("#{r:02x}{g:02x}{b:02x}"),
        }
    }
}

/// The channels a 3D picture can show on the hair cards: the shaded hair, or one channel of
/// the hair maps without light. Normal and AO are missing because the 3D viewport holds no
/// such maps.
pub const CHANNELS_3D: [DisplayChannel; 8] = [
    DisplayChannel::Shaded,
    DisplayChannel::Albedo,
    DisplayChannel::Alpha,
    DisplayChannel::Spec,
    DisplayChannel::Depth,
    DisplayChannel::Direction,
    DisplayChannel::RootTip,
    DisplayChannel::Id,
];

/// The names of [`CHANNELS_3D`].
pub fn channel_3d_names() -> Vec<&'static str> {
    CHANNELS_3D.into_iter().map(display_channel_name).collect()
}

/// Where the camera of one 3D picture stands.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Camera3d {
    /// A direction by name, turned and moved from there.
    Direction {
        direction: ViewDirection,
        /// Fit the visible meshes into the picture: the camera looks at their middle from
        /// the distance at which they fill the picture up to a small margin (tighter than
        /// the key F of the window). `false` keeps the point the camera looked at and its
        /// distance.
        frame: bool,
        /// Degrees added to the direction: around the vertical axis (positive turns the
        /// camera towards +X seen from the front) and upwards.
        orbit_yaw: f32,
        orbit_pitch: f32,
        /// Factor on the distance (0.5 = half as far away).
        distance: f32,
    },
    /// The camera stands at `eye` and looks at `target` (world units of the mesh, y up).
    LookAt { eye: [f32; 3], target: [f32; 3] },
}

/// One picture of a `render_3d` call.
#[derive(Debug, Clone, PartialEq)]
pub struct View3d {
    /// Name of the picture: part of the file name when several are written.
    pub name: String,
    pub camera: Camera3d,
    /// Vertical opening angle in degrees; `None` keeps the one of the viewport (45).
    pub fov: Option<f32>,
    /// Rotation of light and environment in degrees; `None` keeps the one of the window
    /// (0 without a window).
    pub light_yaw: Option<f32>,
}

/// What `render_3d` should render.
#[derive(Debug, Clone, PartialEq)]
pub struct Render3dRequest {
    pub width: u32,
    pub height: u32,
    pub anti_aliasing: AntiAliasing3d,
    /// One of [`CHANNELS_3D`].
    pub channel: DisplayChannel,
    pub background: Background3d,
    /// Show only these meshes, or single material slots of them (of a mesh that is only
    /// named with slots the other slots are not drawn); `None` shows what the scene shows
    /// (without a window: all meshes).
    pub meshes: Option<Vec<MeshPart>>,
    /// Frame these meshes, or single material slots of them, instead of everything that is
    /// visible (all visible meshes are still drawn): a close-up of the fringe with the head
    /// around it.
    pub focus: Option<Vec<MeshPart>>,
    /// At least one.
    pub views: Vec<View3d>,
}

/// A mesh of the scene, or one material slot of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MeshPart {
    /// Name of the mesh, as `mesh_list` gives it.
    pub mesh: String,
    /// Name of a material slot of that mesh; `None` is the whole mesh.
    pub slot: Option<String>,
}

impl MeshPart {
    /// The whole mesh.
    pub fn whole(mesh: impl Into<String>) -> Self {
        MeshPart {
            mesh: mesh.into(),
            slot: None,
        }
    }

    /// One material slot of the mesh.
    pub fn slot(mesh: impl Into<String>, slot: impl Into<String>) -> Self {
        MeshPart {
            mesh: mesh.into(),
            slot: Some(slot.into()),
        }
    }
}

/// The camera a 3D picture was rendered with. `eye`, `target` and `fov` are enough to
/// render the same picture again.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct CameraUsed {
    pub eye: [f32; 3],
    pub target: [f32; 3],
    /// Vertical opening angle in degrees.
    pub fov: f32,
    /// Direction in degrees, as the orbit camera of the viewport counts it.
    pub yaw: f32,
    pub pitch: f32,
    pub distance: f32,
}

/// One rendered 3D picture.
#[derive(Debug, Clone, PartialEq)]
pub struct Image3d {
    pub name: String,
    /// The encoded PNG file.
    pub png: Vec<u8>,
    pub width: u32,
    pub height: u32,
    pub camera: CameraUsed,
    /// Rotation of light and environment in degrees.
    pub light_yaw: f32,
}

/// The answer of [`Backend::render_3d`].
#[derive(Debug, Clone, PartialEq)]
pub struct Rendered3d {
    /// One per view of the request, in its order.
    pub images: Vec<Image3d>,
    /// Number of pictures each image was averaged from (1, 16 or 64).
    pub pictures: u32,
    /// File name of the HDRI that lit the scene; empty for the built-in studio.
    pub environment: String,
    /// The mesh file that was rendered.
    pub mesh_file: String,
    /// Names of the meshes that were visible.
    pub meshes: Vec<String>,
    /// Smallest and largest corner of the box around the visible meshes, in the units of
    /// the mesh (y up): what `eye` and `target` are measured in.
    pub bounds: [[f32; 3]; 2],
    /// What the renderer had to say (an HDRI that is missing, a texture that did not load).
    pub notices: Vec<String>,
    /// Time before the first picture: graphics device, mesh file, environment, textures,
    /// hair maps.
    pub setup_ms: u64,
    /// Time for all pictures: rendering, reading back, encoding.
    pub render_ms: u64,
}

/// What [`Backend::project_opened`] says about the scene of a project that was opened.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct OpenedScene {
    /// Something the client should read: the mesh file of the project is missing, or the
    /// window is still loading it.
    pub note: Option<String>,
    /// The names of the meshes of the scene, if the backend knows them now (`Some(vec![])`:
    /// there is no scene). `None` next to a window that is still loading the file.
    pub meshes: Option<Vec<String>>,
}

/// The shading group of a mesh in the 3D viewport (`3D-3`), as the project stores it.
pub use fhs_core::MeshShading;

/// One mesh of the imported scene.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct MeshInfo {
    /// The name the other mesh tools take. The backend makes it unique within the scene.
    pub name: String,
    /// Name of the first material slot.
    pub material: String,
    /// Names of all material slots of the mesh, unique within the scene (`MAT-4`). Each can
    /// show a material ID of the project (`slot_assign`).
    pub slots: Vec<String>,
    pub vertices: usize,
    pub triangles: usize,
    /// Smallest and largest corner of the box around the mesh, in its own units (y up).
    pub bounds: [[f32; 3]; 2],
    /// The same per material slot, in the order of `slots`: a mesh often holds more than
    /// its name says (a fringe with side strips).
    pub slot_bounds: Vec<[[f32; 3]; 2]>,
    /// What the backend shows. The tools answer with the group the project names for the
    /// mesh (`Scene::shading_of`), which is the same next to a window.
    pub shading: MeshShading,
    pub visible: bool,
    pub has_uvs: bool,
}

/// A UV island of a mesh as an oriented rectangle.
///
/// The corners are in UV space (0–1 over the whole texture, v down) in the order root-left,
/// root-right, tip-right, tip-left: the corners `(0,0) (1,0) (1,1) (0,1)` of the card that
/// would cover the island. Which side is the root is the importer's decision.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct UvIsland {
    pub quad: [[f64; 2]; 4],
}

/// Where the triangles of one material slot of a mesh lie in the texture: the middle of each
/// triangle in UV space (0–1 over the whole texture, v down). Enough to say which cards of a
/// material ID a slot uses (`mesh_list`, `get_state`).
#[derive(Debug, Clone, PartialEq)]
pub struct SlotUvs {
    /// Name of the mesh, as [`MeshInfo::name`].
    pub mesh: String,
    /// Name of the material slot, as in [`MeshInfo::slots`].
    pub slot: String,
    pub triangles: Vec<[f64; 2]>,
}

/// The renderer and the scene behind the MCP tools and headless commands.
///
/// Every method gets the project it should work on; the backend keeps no project of its own.
/// Calls come from one thread at a time (the thread that owns the session). A call may take
/// long (a bake at 8192 px); the caller waits for it.
pub trait Backend {
    /// Renders the whole UV space of one material ID (`request.material`) in one channel and
    /// returns it as a PNG file.
    fn render_preview(
        &mut self,
        project: &Project,
        request: &PreviewRequest,
    ) -> Result<PreviewImage, BackendError>;

    /// Bakes every channel that is switched on in `project.bake` at `project.bake.res` with
    /// its supersampling and padding, for each of the given material IDs (indices into
    /// `Project::materials`), and keeps the maps for a following [`Backend::export`]. One
    /// summary per material ID, in the order given.
    fn bake(
        &mut self,
        project: &Project,
        materials: &[usize],
    ) -> Result<Vec<BakeSummary>, BackendError>;

    /// Writes the baked maps of the given material IDs to `project.bake.out` in the format,
    /// packing and file names of `project.bake`; `{project}` in the name pattern is
    /// `project_name`, `{id}` the name of the material ID (`Bake::file_stem`). Creates the
    /// folder if it is missing. Bakes first if there is no bake of exactly this project.
    fn export(
        &mut self,
        project: &Project,
        project_name: &str,
        materials: &[usize],
    ) -> Result<Vec<ExportedFile>, BackendError>;

    /// Loads an FBX or glTF file. It replaces the scene (`3D-1`). Returns the new meshes.
    fn import_mesh(&mut self, path: &Path) -> Result<Vec<MeshInfo>, BackendError>;

    /// The meshes of the scene; empty if nothing is loaded.
    fn meshes(&mut self) -> Result<Vec<MeshInfo>, BackendError>;

    /// The UV islands of one mesh, addressed by [`MeshInfo::name`].
    fn uv_islands(&mut self, mesh: &str) -> Result<Vec<UvIsland>, BackendError>;

    /// Like [`Backend::uv_islands`], for a UV space of the given size (document units,
    /// `Material::size`). A backend that fits its rectangles in document space overrides this:
    /// on a document that is not square, the smallest rectangle around a rotated island and
    /// the choice of its long side differ between UV space and document space. The result
    /// is in UV all the same. The default ignores the size.
    fn uv_islands_for(
        &mut self,
        mesh: &str,
        doc_size: [f64; 2],
    ) -> Result<Vec<UvIsland>, BackendError> {
        let _ = doc_size;
        self.uv_islands(mesh)
    }

    /// Where the triangles of every material slot of every mesh with UVs lie in the texture.
    /// Empty if nothing is loaded; the default knows nothing.
    fn slot_uvs(&mut self) -> Result<Vec<SlotUvs>, BackendError> {
        Ok(Vec::new())
    }

    /// Tells the backend that the session has opened a project file (`--mcp <project>`, the
    /// tool `project_open`). A backend without a window makes the mesh file the project names
    /// its scene, as the window does when it opens a project (looked for as written and next
    /// to `project_file`); the import may run in the background, the mesh tools wait for it.
    /// A project that names no mesh leaves the backend without a scene. The answer says
    /// what a client should know about the scene of the project it opened. The default does
    /// nothing and knows nothing.
    fn project_opened(&mut self, project: &Project, project_file: Option<&Path>) -> OpenedScene {
        let _ = (project, project_file);
        OpenedScene::default()
    }

    /// A smaller copy of a PNG file, its longest side `longest` pixels: the preview a
    /// rendering tool sends next to a file it wrote (`tools::inline`). `None` if the backend
    /// cannot scale pictures; the tool then sends the picture as it is.
    fn shrink_png(&mut self, png: &[u8], longest: u32) -> Option<PreviewImage> {
        let _ = (png, longest);
        None
    }

    /// Renders the 3D viewport without showing it (`MCP-4`): the scene with the hair shader
    /// and the hair of `project` on the meshes of the group PBR-Hair, lit by the environment
    /// of the project, one PNG per view of the request. The picture is the one the window
    /// shows once it stands still; neither the project nor a window changes.
    ///
    /// The scene is the one of the window; without a window it is the mesh file the project
    /// names, looked for as written and next to `project_file`, and loaded if it is not the
    /// loaded one. A project without a mesh is an error that says so.
    fn render_3d(
        &mut self,
        project: &Project,
        project_file: Option<&Path>,
        request: &Render3dRequest,
    ) -> Result<Rendered3d, BackendError>;
}

/// Name of a display channel in tool arguments and on the command line: `shaded` or the key
/// of the bake channel in the project file (`albedo`, `alpha`, `spec`, `depth`, `normal`,
/// `direction`, `roottip`, `id`, `ao`).
pub fn display_channel_name(channel: DisplayChannel) -> &'static str {
    channel.channel().map_or("shaded", Channel::key)
}

/// All display channel names, in the order of `DisplayChannel::ALL`.
pub fn display_channel_names() -> Vec<&'static str> {
    DisplayChannel::ALL
        .into_iter()
        .map(display_channel_name)
        .collect()
}

/// Reads a display channel name. Case, `-` and `_` do not matter, and a few longer spellings
/// are accepted (`specular`, `root-tip`, `color`, `opacity`).
pub fn parse_display_channel(name: &str) -> Option<DisplayChannel> {
    let key: String = name
        .chars()
        .filter(|c| !matches!(c, '-' | '_' | ' '))
        .flat_map(char::to_lowercase)
        .collect();
    let key = match key.as_str() {
        "specular" => "spec",
        "color" | "colour" => "albedo",
        "opacity" => "alpha",
        "height" => "depth",
        "flow" => "direction",
        "ambientocclusion" => "ao",
        other => other,
    };
    DisplayChannel::ALL
        .into_iter()
        .find(|c| display_channel_name(*c) == key)
}

/// Name of a quality level in tool arguments: `preview`, `work`, `render`.
pub fn quality_name(quality: Quality) -> &'static str {
    match quality {
        Quality::Preview => "preview",
        Quality::Work => "work",
        Quality::Render => "render",
    }
}

pub fn parse_quality(name: &str) -> Option<Quality> {
    Quality::ALL
        .into_iter()
        .find(|q| quality_name(*q).eq_ignore_ascii_case(name))
}

/// File extension of an export format.
pub fn format_extension(format: BakeFormat) -> &'static str {
    match format {
        BakeFormat::Png => "png",
        BakeFormat::Tga => "tga",
        BakeFormat::Exr => "exr",
    }
}

/// A backend for a start mode or build without a renderer: every call fails with a message
/// that says what is missing and why.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnavailableBackend {
    reason: String,
}

impl UnavailableBackend {
    /// `reason` completes the sentence "… is not available: ", e.g. "no graphics adapter was
    /// found".
    pub fn new(reason: impl Into<String>) -> Self {
        Self {
            reason: reason.into(),
        }
    }

    fn refuse<T>(&self, what: &str) -> Result<T, BackendError> {
        Err(BackendError::Unavailable {
            what: what.to_owned(),
            reason: self.reason.clone(),
        })
    }
}

impl Default for UnavailableBackend {
    fn default() -> Self {
        Self::new("this FastHairStrand process runs without a renderer")
    }
}

impl Backend for UnavailableBackend {
    fn render_preview(
        &mut self,
        _project: &Project,
        _request: &PreviewRequest,
    ) -> Result<PreviewImage, BackendError> {
        self.refuse("Rendering a preview")
    }

    fn bake(
        &mut self,
        _project: &Project,
        _materials: &[usize],
    ) -> Result<Vec<BakeSummary>, BackendError> {
        self.refuse("Baking")
    }

    fn export(
        &mut self,
        _project: &Project,
        _project_name: &str,
        _materials: &[usize],
    ) -> Result<Vec<ExportedFile>, BackendError> {
        self.refuse("Exporting textures")
    }

    fn import_mesh(&mut self, _path: &Path) -> Result<Vec<MeshInfo>, BackendError> {
        self.refuse("Importing meshes")
    }

    fn meshes(&mut self) -> Result<Vec<MeshInfo>, BackendError> {
        self.refuse("The mesh list")
    }

    fn uv_islands(&mut self, _mesh: &str) -> Result<Vec<UvIsland>, BackendError> {
        self.refuse("Reading mesh UVs")
    }

    fn render_3d(
        &mut self,
        _project: &Project,
        _project_file: Option<&Path>,
        _request: &Render3dRequest,
    ) -> Result<Rendered3d, BackendError> {
        self.refuse("Rendering the 3D viewport")
    }
}

/// One recorded call of the [`MockBackend`].
#[derive(Debug, Clone, PartialEq)]
pub enum BackendCall {
    RenderPreview {
        request: PreviewRequest,
        /// Number of cards of the project that was passed in.
        cards: usize,
    },
    Bake {
        settings: Bake,
        /// Indices of the material IDs that were asked for.
        materials: Vec<usize>,
    },
    Export {
        settings: Bake,
        project_name: String,
        materials: Vec<usize>,
    },
    ImportMesh {
        path: PathBuf,
    },
    Meshes,
    UvIslands {
        mesh: String,
    },
    Render3d {
        request: Render3dRequest,
        project_file: Option<PathBuf>,
        /// The hair controls of the project that was passed in.
        hair: fhs_core::HairLook,
    },
}

/// A stand-in backend: records what it was asked and answers with plausible data.
///
/// - Previews are valid PNG files of the requested size in one colour per channel.
/// - A bake reports the size and channels of the settings. An export lists one file per
///   channel; with [`MockBackend::write_files`] it also writes them (as small PNG files,
///   whatever the format says), otherwise it touches no file.
/// - The scene is empty until [`Backend::import_mesh`] is called; then it holds a head and a
///   set of hair cards with three UV islands and two material slots. No file is read.
/// - A 3D picture is a valid PNG of the requested size in the colour of its channel. Like
///   the real backend without a window it takes the mesh the project names as its scene.
#[derive(Debug, Clone, Default)]
pub struct MockBackend {
    /// Every call in order.
    pub calls: Vec<BackendCall>,
    /// Write the exported files to disk.
    pub write_files: bool,
    /// If set, every call fails with this message (after being recorded).
    pub fail_with: Option<String>,
    /// The project files [`Backend::project_opened`] was told about, in order. Not part of
    /// `calls`: it is a notice, not something a tool asked for.
    pub opened: Vec<Option<PathBuf>>,
    scene: Option<PathBuf>,
}

impl MockBackend {
    pub fn new() -> Self {
        Self::default()
    }

    /// A mock that writes the files of an export.
    pub fn writing_files() -> Self {
        Self {
            write_files: true,
            ..Self::default()
        }
    }

    /// The file given to the last `import_mesh`.
    pub fn scene_file(&self) -> Option<&Path> {
        self.scene.as_deref()
    }

    fn record(&mut self, call: BackendCall) -> Result<(), BackendError> {
        self.calls.push(call);
        match &self.fail_with {
            Some(message) => Err(BackendError::Failed(message.clone())),
            None => Ok(()),
        }
    }

    fn scene_meshes(&self) -> Vec<MeshInfo> {
        if self.scene.is_none() {
            return Vec::new();
        }
        vec![
            MeshInfo {
                name: "Head".to_owned(),
                material: "M_Head".to_owned(),
                slots: vec!["M_Head".to_owned()],
                vertices: 1280,
                triangles: 2400,
                bounds: [[-0.1, -0.2, -0.1], [0.1, 0.1, 0.1]],
                slot_bounds: vec![[[-0.1, -0.2, -0.1], [0.1, 0.1, 0.1]]],
                shading: MeshShading::PbrDefault,
                visible: true,
                has_uvs: true,
            },
            MeshInfo {
                name: "HairCards".to_owned(),
                material: "M_Hair".to_owned(),
                slots: vec!["M_Hair".to_owned(), "M_Hair_Fringe".to_owned()],
                vertices: 96,
                triangles: 48,
                bounds: [[-0.12, -0.3, -0.12], [0.12, 0.12, 0.12]],
                slot_bounds: vec![
                    [[-0.12, -0.3, -0.12], [0.12, 0.12, 0.12]],
                    [[-0.08, 0.02, 0.0], [0.08, 0.12, 0.12]],
                ],
                shading: MeshShading::PbrHair,
                visible: true,
                has_uvs: true,
            },
        ]
    }

    fn enabled_channels(settings: &Bake) -> Vec<Channel> {
        Channel::ALL
            .into_iter()
            .filter(|c| *settings.ch.get(*c))
            .collect()
    }
}

/// The colour the mock fills a preview with, so that tests can tell the channels apart.
fn mock_colour(channel: DisplayChannel) -> [u8; 3] {
    channel.background().unwrap_or([43, 26, 16])
}

/// The message for a material slot a mesh does not have.
pub fn unknown_slot(mesh: &str, slot: &str, slots: &[String]) -> String {
    format!(
        "the mesh \"{mesh}\" has no material slot \"{slot}\" (its slots: {}; see mesh_list)",
        slots.join(", ")
    )
}

/// The material ID with this index, or the error a backend answers with.
pub fn material_at(project: &Project, index: usize) -> Result<&fhs_core::Material, BackendError> {
    project.materials.get(index).ok_or_else(|| {
        BackendError::Failed(format!(
            "the project has no material ID number {index} (it has {})",
            project.materials.len()
        ))
    })
}

impl Backend for MockBackend {
    fn render_preview(
        &mut self,
        project: &Project,
        request: &PreviewRequest,
    ) -> Result<PreviewImage, BackendError> {
        let material = material_at(project, request.material)?;
        self.record(BackendCall::RenderPreview {
            request: *request,
            cards: material.cards.len(),
        })?;
        let [width, height] = material.texture_size(request.size.max(1));
        Ok(PreviewImage {
            png: solid_rgb_png(width, height, mock_colour(request.channel)),
            width,
            height,
        })
    }

    fn bake(
        &mut self,
        project: &Project,
        materials: &[usize],
    ) -> Result<Vec<BakeSummary>, BackendError> {
        self.record(BackendCall::Bake {
            settings: project.bake.clone(),
            materials: materials.to_vec(),
        })?;
        materials
            .iter()
            .map(|index| {
                let material = material_at(project, *index)?;
                let [width, height] = material.texture_size(project.bake.res.max(1));
                Ok(BakeSummary {
                    material: material.id.clone(),
                    name: material.name.clone(),
                    width,
                    height,
                    channels: Self::enabled_channels(&project.bake),
                })
            })
            .collect()
    }

    fn export(
        &mut self,
        project: &Project,
        project_name: &str,
        materials: &[usize],
    ) -> Result<Vec<ExportedFile>, BackendError> {
        self.record(BackendCall::Export {
            settings: project.bake.clone(),
            project_name: project_name.to_owned(),
            materials: materials.to_vec(),
        })?;
        let settings = &project.bake;
        let folder = PathBuf::from(&settings.out);
        let file_ids = project.material_file_ids();
        let mut files: Vec<ExportedFile> = Vec::new();
        for index in materials {
            let material = material_at(project, *index)?;
            let id = file_ids.get(*index).cloned().unwrap_or_default();
            let [width, height] = material.texture_size(settings.res.max(1));
            files.extend(Self::enabled_channels(settings).into_iter().map(|channel| {
                ExportedFile {
                    path: folder.join(format!(
                        "{}.{}",
                        settings.file_stem(project_name, &id, channel),
                        format_extension(settings.fmt)
                    )),
                    channels: vec![channel],
                    width,
                    height,
                    material: material.id.clone(),
                }
            }));
        }
        if self.write_files {
            let failed = |e: std::io::Error, path: &Path| {
                BackendError::Failed(format!("{}: {e}", path.display()))
            };
            std::fs::create_dir_all(&folder).map_err(|e| failed(e, &folder))?;
            for file in &files {
                // Stand-in content: a tiny image, not the real size.
                let png = solid_rgb_png(4, 4, mock_colour(file.channels[0].into()));
                std::fs::write(&file.path, png).map_err(|e| failed(e, &file.path))?;
            }
        }
        Ok(files)
    }

    fn import_mesh(&mut self, path: &Path) -> Result<Vec<MeshInfo>, BackendError> {
        self.record(BackendCall::ImportMesh {
            path: path.to_owned(),
        })?;
        self.scene = Some(path.to_owned());
        Ok(self.scene_meshes())
    }

    fn meshes(&mut self) -> Result<Vec<MeshInfo>, BackendError> {
        self.record(BackendCall::Meshes)?;
        Ok(self.scene_meshes())
    }

    fn uv_islands(&mut self, mesh: &str) -> Result<Vec<UvIsland>, BackendError> {
        self.record(BackendCall::UvIslands {
            mesh: mesh.to_owned(),
        })?;
        let strip = |u0: f64, u1: f64| UvIsland {
            quad: [[u0, 0.1], [u1, 0.1], [u1, 0.9], [u0, 0.9]],
        };
        match mesh {
            "HairCards" if self.scene.is_some() => {
                Ok(vec![strip(0.05, 0.25), strip(0.3, 0.5), strip(0.55, 0.75)])
            }
            "Head" if self.scene.is_some() => Ok(vec![UvIsland {
                quad: [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]],
            }]),
            _ => Err(BackendError::UnknownMesh {
                name: mesh.to_owned(),
                known: self.scene_meshes().into_iter().map(|m| m.name).collect(),
            }),
        }
    }

    /// The hair cards mesh of the mock: its slot `M_Hair` lies on the first two strips of
    /// [`Backend::uv_islands`], `M_Hair_Fringe` on the third.
    fn slot_uvs(&mut self) -> Result<Vec<SlotUvs>, BackendError> {
        if self.scene.is_none() {
            return Ok(Vec::new());
        }
        let strip = |u0: f64, u1: f64| -> Vec<[f64; 2]> {
            let u = (u0 + u1) / 2.0;
            vec![[u, 0.2], [u, 0.4], [u, 0.6], [u, 0.8]]
        };
        let slot = |mesh: &str, slot: &str, triangles: Vec<[f64; 2]>| SlotUvs {
            mesh: mesh.to_owned(),
            slot: slot.to_owned(),
            triangles,
        };
        Ok(vec![
            slot("Head", "M_Head", vec![[0.5, 0.5]]),
            slot(
                "HairCards",
                "M_Hair",
                [strip(0.05, 0.25), strip(0.3, 0.5)].concat(),
            ),
            slot("HairCards", "M_Hair_Fringe", strip(0.55, 0.75)),
        ])
    }

    /// Like the real backend without a window: the scene becomes the mesh the project names
    /// (no file is read), or none.
    fn project_opened(&mut self, project: &Project, project_file: Option<&Path>) -> OpenedScene {
        self.opened.push(project_file.map(Path::to_owned));
        let named = project.scene.mesh_file.trim();
        self.scene = (!named.is_empty()).then(|| PathBuf::from(named));
        OpenedScene {
            note: None,
            meshes: Some(self.scene_meshes().into_iter().map(|m| m.name).collect()),
        }
    }

    /// A solid picture in the size a real preview would have (the size is read from the
    /// header of the PNG).
    fn shrink_png(&mut self, png: &[u8], longest: u32) -> Option<PreviewImage> {
        // Signature (8), length and type of IHDR (8), then width and height, big endian.
        let side = |at: usize| -> Option<u32> {
            Some(u32::from_be_bytes(png.get(at..at + 4)?.try_into().ok()?))
        };
        let (width, height) = (side(16)?, side(20)?);
        let scale = f64::from(longest) / f64::from(width.max(height).max(1));
        let scaled = |value: u32| ((f64::from(value) * scale).round() as u32).max(1);
        let (width, height) = (scaled(width), scaled(height));
        Some(PreviewImage {
            png: solid_rgb_png(width, height, [128, 128, 128]),
            width,
            height,
        })
    }

    /// One solid picture per view, in the colour of the channel. The camera in the answer
    /// is the one asked for; a named direction stands at the distance of its factor on the
    /// axis its turn names, which is enough to tell the views apart.
    fn render_3d(
        &mut self,
        project: &Project,
        project_file: Option<&Path>,
        request: &Render3dRequest,
    ) -> Result<Rendered3d, BackendError> {
        self.record(BackendCall::Render3d {
            request: request.clone(),
            project_file: project_file.map(Path::to_owned),
            hair: project.scene.hair.clone(),
        })?;
        // Like the real backend without a window: the scene is the mesh the project names.
        if self.scene.is_none() && !project.scene.mesh_file.trim().is_empty() {
            self.scene = Some(PathBuf::from(&project.scene.mesh_file));
        }
        let Some(scene) = self.scene.clone() else {
            return Err(BackendError::Failed(
                "The project names no mesh, so there is nothing to render in 3D. Import one \
                 with mesh_import."
                    .to_owned(),
            ));
        };
        let known: Vec<String> = self.scene_meshes().into_iter().map(|m| m.name).collect();
        let slots_of = |mesh: &str| -> Vec<String> {
            self.scene_meshes()
                .into_iter()
                .find(|info| info.name == mesh)
                .map(|info| info.slots)
                .unwrap_or_default()
        };
        let visible = match &request.meshes {
            Some(parts) => {
                if let Some(unknown) = parts.iter().find(|part| !known.contains(&part.mesh)) {
                    return Err(BackendError::UnknownMesh {
                        name: unknown.mesh.clone(),
                        known,
                    });
                }
                for part in parts {
                    let slots = slots_of(&part.mesh);
                    if let Some(slot) = part.slot.as_ref().filter(|slot| !slots.contains(slot)) {
                        return Err(BackendError::Failed(unknown_slot(&part.mesh, slot, &slots)));
                    }
                }
                let mut names: Vec<String> = Vec::new();
                for part in parts {
                    if !names.contains(&part.mesh) {
                        names.push(part.mesh.clone());
                    }
                }
                names
            }
            None => known,
        };
        for part in request.focus.iter().flatten() {
            if !visible.contains(&part.mesh) {
                return Err(BackendError::UnknownMesh {
                    name: part.mesh.clone(),
                    known: visible,
                });
            }
            let slots = self
                .scene_meshes()
                .into_iter()
                .find(|mesh| mesh.name == part.mesh)
                .map(|mesh| mesh.slots)
                .unwrap_or_default();
            if let Some(slot) = part.slot.as_ref().filter(|slot| !slots.contains(slot)) {
                return Err(BackendError::Failed(unknown_slot(&part.mesh, slot, &slots)));
            }
        }
        let images = request
            .views
            .iter()
            .map(|view| {
                let camera = match view.camera {
                    Camera3d::LookAt { eye, target } => CameraUsed {
                        eye,
                        target,
                        fov: view.fov.unwrap_or(45.0),
                        yaw: 0.0,
                        pitch: 0.0,
                        distance: (0..3)
                            .map(|i| (eye[i] - target[i]).powi(2))
                            .sum::<f32>()
                            .sqrt(),
                    },
                    Camera3d::Direction {
                        orbit_yaw,
                        orbit_pitch,
                        distance,
                        ..
                    } => CameraUsed {
                        eye: [0.0, 0.0, distance],
                        target: [0.0; 3],
                        fov: view.fov.unwrap_or(45.0),
                        yaw: orbit_yaw,
                        pitch: orbit_pitch,
                        distance,
                    },
                };
                Image3d {
                    name: view.name.clone(),
                    png: solid_rgb_png(request.width, request.height, mock_colour(request.channel)),
                    width: request.width,
                    height: request.height,
                    camera,
                    light_yaw: view.light_yaw.unwrap_or(0.0),
                }
            })
            .collect();
        Ok(Rendered3d {
            images,
            pictures: match request.anti_aliasing {
                AntiAliasing3d::Off => 1,
                AntiAliasing3d::Standard => 16,
                AntiAliasing3d::High => 64,
            },
            environment: project.scene.hdri.clone().unwrap_or_default(),
            mesh_file: scene.to_string_lossy().into_owned(),
            meshes: visible,
            bounds: [[-0.12, -0.3, -0.12], [0.12, 0.12, 0.12]],
            notices: Vec::new(),
            setup_ms: 0,
            render_ms: 0,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn channel_names_round_trip() {
        for channel in DisplayChannel::ALL {
            assert_eq!(
                parse_display_channel(display_channel_name(channel)),
                Some(channel)
            );
        }
        assert_eq!(
            parse_display_channel("Root-Tip"),
            Some(DisplayChannel::RootTip)
        );
        assert_eq!(
            parse_display_channel("specular"),
            Some(DisplayChannel::Spec)
        );
        assert_eq!(parse_display_channel("ID"), Some(DisplayChannel::Id));
        assert_eq!(parse_display_channel("glow"), None);
        for quality in Quality::ALL {
            assert_eq!(parse_quality(quality_name(quality)), Some(quality));
        }
        assert_eq!(parse_quality("best"), None);
    }

    #[test]
    fn names_of_the_3d_arguments_round_trip() {
        for direction in ViewDirection::ALL {
            assert_eq!(ViewDirection::parse(direction.name()), Some(direction));
        }
        assert_eq!(
            ViewDirection::parse("Three-Quarter"),
            Some(ViewDirection::ThreeQuarter)
        );
        assert_eq!(ViewDirection::parse("bottom"), None);
        // `left` and `right` are gone; the caller is told which view to take instead.
        for (old, same, other) in [
            ("left", "figure_right", "figure_left"),
            ("Right", "figure_left", "figure_right"),
        ] {
            assert_eq!(ViewDirection::parse(old), None);
            let hint = ViewDirection::removed(old).expect("hint");
            assert!(
                hint.contains(&format!("\"{same}\" for the picture")),
                "{hint}"
            );
            assert!(hint.contains(&format!("Use \"{other}\"")), "{hint}");
        }
        assert_eq!(ViewDirection::removed("front"), None);
        assert!(!ViewDirection::names().contains(&"left"));
        for level in AntiAliasing3d::ALL {
            assert_eq!(AntiAliasing3d::parse(level.name()), Some(level));
        }
        assert_eq!(AntiAliasing3d::parse("ultra"), None);
        assert_eq!(AntiAliasing3d::default(), AntiAliasing3d::Standard);
        for background in [
            Background3d::Viewport,
            Background3d::Transparent,
            Background3d::Color([0x2b, 0x1a, 0xff]),
        ] {
            assert_eq!(Background3d::parse(&background.name()), Some(background));
        }
        assert_eq!(Background3d::Color([0x2b, 0x1a, 0xff]).name(), "#2b1aff");
        for wrong in ["#fff", "2b1aff", "#2b1agg", "sky", ""] {
            assert_eq!(Background3d::parse(wrong), None, "{wrong}");
        }
        // The 3D viewport holds no normal and no AO map.
        assert_eq!(
            channel_3d_names(),
            [
                "shaded",
                "albedo",
                "alpha",
                "spec",
                "depth",
                "direction",
                "roottip",
                "id"
            ]
        );
    }

    #[test]
    fn unavailable_backend_says_what_is_missing() {
        let mut backend = UnavailableBackend::new("no graphics adapter was found");
        let error = backend.bake(&Project::new_empty(), &[0]).unwrap_err();
        assert_eq!(
            error.to_string(),
            "Baking is not available: no graphics adapter was found"
        );
        assert!(backend.meshes().is_err());
        assert!(backend.uv_islands("Head").is_err());
        assert!(backend.import_mesh(Path::new("a.fbx")).is_err());
    }

    #[test]
    fn mock_records_calls_and_can_fail() {
        let mut mock = MockBackend::new();
        assert!(mock.meshes().unwrap().is_empty());
        let error = mock.uv_islands("HairCards").unwrap_err();
        assert!(error.to_string().contains("import a mesh first"), "{error}");
        mock.import_mesh(Path::new("head.fbx")).unwrap();
        assert_eq!(mock.uv_islands("HairCards").unwrap().len(), 3);
        assert_eq!(mock.calls.len(), 4);
        assert_eq!(mock.calls[0], BackendCall::Meshes);

        mock.fail_with = Some("device lost".to_owned());
        assert_eq!(
            mock.bake(&Project::new_empty(), &[0]),
            Err(BackendError::Failed("device lost".to_owned()))
        );
        assert_eq!(mock.calls.len(), 5, "failed calls are recorded too");
    }

    /// A backend that fits its islands in document space gets the document size from the
    /// `mesh_uvs` tool; one that does not override the method keeps working.
    #[test]
    fn mesh_uvs_passes_the_document_size_to_backends_that_want_it() {
        struct Sized {
            inner: MockBackend,
            seen: Vec<[f64; 2]>,
        }
        impl Backend for Sized {
            fn render_preview(
                &mut self,
                project: &Project,
                request: &PreviewRequest,
            ) -> Result<PreviewImage, BackendError> {
                self.inner.render_preview(project, request)
            }
            fn bake(
                &mut self,
                project: &Project,
                materials: &[usize],
            ) -> Result<Vec<BakeSummary>, BackendError> {
                self.inner.bake(project, materials)
            }
            fn export(
                &mut self,
                project: &Project,
                project_name: &str,
                materials: &[usize],
            ) -> Result<Vec<ExportedFile>, BackendError> {
                self.inner.export(project, project_name, materials)
            }
            fn import_mesh(&mut self, path: &Path) -> Result<Vec<MeshInfo>, BackendError> {
                self.inner.import_mesh(path)
            }
            fn meshes(&mut self) -> Result<Vec<MeshInfo>, BackendError> {
                self.inner.meshes()
            }
            fn uv_islands(&mut self, mesh: &str) -> Result<Vec<UvIsland>, BackendError> {
                self.inner.uv_islands(mesh)
            }
            fn uv_islands_for(
                &mut self,
                mesh: &str,
                doc_size: [f64; 2],
            ) -> Result<Vec<UvIsland>, BackendError> {
                self.seen.push(doc_size);
                self.inner.uv_islands(mesh)
            }
            fn render_3d(
                &mut self,
                project: &Project,
                project_file: Option<&Path>,
                request: &Render3dRequest,
            ) -> Result<Rendered3d, BackendError> {
                self.inner.render_3d(project, project_file, request)
            }
        }

        // The default: the size is ignored, the call is the plain one.
        let mut mock = MockBackend::new();
        mock.import_mesh(Path::new("head.fbx")).unwrap();
        let name = mock.meshes().unwrap()[0].name.clone();
        let plain = mock.uv_islands(&name).unwrap();
        assert_eq!(mock.uv_islands_for(&name, [2.0, 1.0]).unwrap(), plain);
        assert!(matches!(
            mock.calls.last(),
            Some(BackendCall::UvIslands { .. })
        ));

        // Through the tool: the size of the session's document arrives.
        let mut backend = Sized {
            inner: mock,
            seen: Vec::new(),
        };
        let mut session = crate::Session::default();
        let request = format!(
            r#"{{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{{"name":"mesh_uvs","arguments":{{"mesh":"{name}"}}}}}}"#
        );
        let answer = crate::McpService::new()
            .handle_text(&request, &mut session, &mut backend)
            .expect("an answer");
        assert!(answer.contains("islands"), "{answer}");
        assert_eq!(
            backend.seen,
            vec![session.project().first_material().size()]
        );
    }
}
