// Source: MeshInspector, src/tab.rs (MIT, same author).
// Adapted for FastHairStrand: one scene instead of tabs, no scene variants, no wire or
// normal display modes, no texture drop dialog. New: the shading group of every mesh
// (PBR-Default / PBR-Hair) and showing or hiding single meshes.

//! Everything that belongs to one loaded scene file: camera, light rotation, selection,
//! hidden meshes, shading groups, the GPU copy of the scene and the texture assignments of
//! its material ids. The renderer reads this state; it holds no UI types, so a headless
//! caller can fill it just as well as the application.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::render::camera::OrbitCamera;
use crate::render::gpu_scene::GpuScene;
use crate::scene::analysis::{Lazy, LineVertex, WireEdges};
use crate::scene::import::{ImportError, ImportJob};
use crate::scene::{Aabb, MaterialId, MeshId, Scene};
use crate::selection::Selection;
use crate::texture::{auto, Channel, MaterialTextures, TextureJob};

pub enum LoadState {
    /// The import runs in a worker thread; `SceneView::poll` collects the result.
    Loading(ImportJob),
    /// Scenes are immutable and shared with analysis threads.
    Ready(Arc<Scene>),
    /// The error itself, not its text: it is formatted when shown, in the language active
    /// at that moment.
    Failed(ImportError),
}

/// Which shader a mesh is drawn with. The two groups are the fixed parent entries of the
/// mesh outliner (spec `3D-3`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ShadingGroup {
    #[default]
    PbrDefault,
    /// Hair shader. Without the feature `hair` these meshes render like `PbrDefault`.
    PbrHair,
}

impl ShadingGroup {
    pub const ALL: [ShadingGroup; 2] = [ShadingGroup::PbrDefault, ShadingGroup::PbrHair];

    /// Product term, the same in every UI language.
    pub fn label(self) -> &'static str {
        match self {
            ShadingGroup::PbrDefault => "PBR-Default",
            ShadingGroup::PbrHair => "PBR-Hair",
        }
    }
}

/// Names of the meshes as the project and the MCP tools use them: the mesh name, made unique
/// within the scene ("Mesh", "Mesh #2" for meshes of the same name).
pub fn unique_mesh_names(scene: &Scene) -> Vec<String> {
    let mut names: Vec<String> = Vec::with_capacity(scene.meshes.len());
    for mesh in &scene.meshes {
        let base = if mesh.name.is_empty() {
            "Mesh".to_owned()
        } else {
            mesh.name.clone()
        };
        let mut name = base.clone();
        let mut n = 2;
        while names.contains(&name) {
            name = format!("{base} #{n}");
            n += 1;
        }
        names.push(name);
    }
    names
}

/// Names of the materials of a scene as the project and the MCP tools use them for material
/// slots: the material name, made unique within the scene like the mesh names.
pub fn unique_material_names(scene: &Scene) -> Vec<String> {
    let mut names: Vec<String> = Vec::with_capacity(scene.materials.len());
    for material in &scene.materials {
        let base = if material.name.is_empty() {
            "Material".to_owned()
        } else {
            material.name.clone()
        };
        let mut name = base.clone();
        let mut n = 2;
        while names.contains(&name) {
            name = format!("{base} #{n}");
            n += 1;
        }
        names.push(name);
    }
    names
}

/// A material slot of a mesh under PBR-Hair and the material ID of the project it shows
/// (`MAT-4`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HairSlot {
    pub mesh: MeshId,
    /// Unique mesh name ([`unique_mesh_names`]).
    pub mesh_name: String,
    pub material: MaterialId,
    /// Unique material name ([`unique_material_names`]).
    pub slot_name: String,
    /// Index and id of the material ID the slot shows.
    pub shown: usize,
    pub shown_id: String,
    /// `false`: nothing is assigned ("automatic"); the slot shows the material ID its
    /// material name comes to when the material IDs are dealt out in turn
    /// (`Project::shown_materials`).
    pub assigned: bool,
}

/// The material slots of the meshes of `scene` that `is_hair` accepts, in scene order, with
/// the material ID each shows in `project`. Whether a mesh is hidden does not matter: the
/// list, and with it what the automatic slots show, stays the same when meshes are hidden.
pub fn hair_slots_of(
    scene: &Scene,
    project: &fhs_core::Project,
    is_hair: impl Fn(MeshId) -> bool,
) -> Vec<HairSlot> {
    if project.materials.is_empty() {
        return Vec::new();
    }
    let mesh_names = unique_mesh_names(scene);
    let material_names = unique_material_names(scene);
    let mut slots = Vec::new();
    for (mesh, mesh_name) in scene.meshes.iter().zip(mesh_names) {
        if !is_hair(mesh.id) {
            continue;
        }
        for (material, _) in crate::scene::analysis::mesh_slots(mesh) {
            let slot_name = material_names
                .get(material.0 as usize)
                .cloned()
                .unwrap_or_else(|| "Material".to_owned());
            slots.push(HairSlot {
                mesh: mesh.id,
                mesh_name: mesh_name.clone(),
                material,
                slot_name,
                shown: 0,
                shown_id: String::new(),
                assigned: false,
            });
        }
    }
    // The one rule (`MAT-5`, A2): assigned slots show their material ID, the others the
    // material IDs in turn.
    let shown = project.shown_materials(
        slots
            .iter()
            .map(|slot| (slot.mesh_name.as_str(), slot.slot_name.as_str())),
    );
    for (slot, (index, assigned)) in slots.iter_mut().zip(shown) {
        slot.shown = index;
        slot.shown_id = project.materials[index].id.clone();
        slot.assigned = assigned;
    }
    slots
}

/// What the camera frames (`3D-10`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FrameWhat {
    /// The key F: the selected meshes, without a selection the visible ones.
    Selection,
    /// The visible meshes: a freshly loaded scene, `frame` of `render_3d`.
    Visible,
}

#[derive(Clone, Copy, Debug)]
pub struct ViewModes {
    /// Shadow map of the key light.
    pub shadows: bool,
    /// Screen-space ambient occlusion.
    pub ssao: bool,
}

impl Default for ViewModes {
    fn default() -> Self {
        Self {
            shadows: true,
            ssao: true,
        }
    }
}

pub struct SceneView {
    /// File name for display.
    pub title: String,
    pub path: Option<PathBuf>,
    pub state: LoadState,
    pub camera: OrbitCamera,
    /// Rotation of light rig and environment around the Y axis, in radians.
    pub light_yaw: f32,
    pub view_modes: ViewModes,
    pub selection: Selection,
    /// Hidden meshes: not drawn and not clickable in the viewport, dimmed in the outliner.
    /// Change only through the methods below so that `visibility_version` follows.
    hidden: BTreeSet<MeshId>,
    /// Material slots of visible meshes that are not drawn (`MCP-4`: `meshes` of `render_3d`
    /// names single slots). The window has no control for it.
    hidden_slots: BTreeSet<(MeshId, MaterialId)>,
    /// Counts every change of `hidden` and `hidden_slots`; the renderer then asks for a new pick even when
    /// cursor and camera rest.
    pub visibility_version: u64,
    pub hovered: Option<MeshId>,
    /// Filled by the renderer on the first frame and kept on the GPU afterwards.
    pub gpu: Option<GpuScene>,
    /// Edges for the UV overlay, computed when the overlay is first shown.
    pub wire_edges: Lazy<WireEdges>,
    /// Texture assignment per material id, indexed by `MaterialId.0`.
    pub materials: Vec<MaterialTextures>,
    /// Counts every change of `materials`; the renderer then rebuilds the bind groups.
    pub materials_version: u64,
    pub texture_jobs: Vec<TextureJob>,
    /// Messages from background work (textures) that the application shows and drains.
    pub notices: Vec<String>,
    /// Line overlay drawn into the 3D viewport (line list, depth tested).
    pub overlay_lines: Vec<LineVertex>,
    /// Counts every change of `overlay_lines`; the renderer then uploads again.
    pub overlay_lines_version: u64,
    /// Shading group per mesh, in the order of `Scene::meshes`.
    shading: Vec<ShadingGroup>,
    /// Counts every change of `shading`.
    pub shading_version: u64,
}

impl SceneView {
    fn new(title: String, path: Option<PathBuf>, state: LoadState, camera: OrbitCamera) -> Self {
        Self {
            title,
            path,
            state,
            camera,
            light_yaw: 0.0,
            view_modes: ViewModes::default(),
            selection: Selection::default(),
            hidden: BTreeSet::new(),
            hidden_slots: BTreeSet::new(),
            visibility_version: 0,
            hovered: None,
            gpu: None,
            wire_edges: Lazy::NotStarted,
            materials: Vec::new(),
            materials_version: 0,
            texture_jobs: Vec::new(),
            notices: Vec::new(),
            overlay_lines: Vec::new(),
            overlay_lines_version: 0,
            shading: Vec::new(),
            shading_version: 0,
        }
    }

    fn title_from_path(path: &Path) -> String {
        path.file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default()
    }

    pub fn from_scene(title: impl Into<String>, path: Option<PathBuf>, scene: Scene) -> Self {
        let camera = OrbitCamera::framing(&scene.bounds);
        let scene = Arc::new(scene);
        let mut view = Self::new(
            title.into(),
            path,
            LoadState::Ready(Arc::clone(&scene)),
            camera,
        );
        view.reset_shading(&scene);
        view.reset_materials();
        view
    }

    /// A second view of the same loaded scene for another renderer (a still of the 3D
    /// viewport next to the window, spec `MCP-4`): the same file, camera, light rotation,
    /// shading groups and hidden meshes, but nothing selected and its own copy on the
    /// graphics card, because that and the textures belong to the renderer that draws them.
    /// The textures next to the file are looked up and decoded again, in the background.
    /// `None` while the scene is loading or failed to load.
    pub fn twin(&self) -> Option<Self> {
        let scene = self.scene_arc()?;
        let mut twin = Self::new(
            self.title.clone(),
            self.path.clone(),
            LoadState::Ready(scene),
            self.camera,
        );
        twin.light_yaw = self.light_yaw;
        twin.view_modes = self.view_modes;
        twin.shading = self.shading.clone();
        twin.hidden = self.hidden.clone();
        twin.hidden_slots = self.hidden_slots.clone();
        twin.reset_materials();
        Some(twin)
    }

    /// Starts the import in the background right away.
    pub fn loading(path: PathBuf) -> Self {
        let title = Self::title_from_path(&path);
        let job = ImportJob::spawn(path.clone());
        Self::new(
            title,
            Some(path),
            LoadState::Loading(job),
            OrbitCamera::default(),
        )
    }

    pub fn is_loading(&self) -> bool {
        matches!(self.state, LoadState::Loading(_))
    }

    pub fn is_ready(&self) -> bool {
        matches!(self.state, LoadState::Ready(_))
    }

    /// True while an analysis for a display mode runs in the background.
    pub fn analysis_pending(&self) -> bool {
        self.wire_edges.is_pending()
    }

    pub fn textures_pending(&self) -> bool {
        !self.texture_jobs.is_empty()
    }

    /// Empty assignments for all material ids of the scene, then automatic assignment by
    /// naming convention from the folders next to the file.
    fn reset_materials(&mut self) {
        let count = self.scene().map(|s| s.materials.len()).unwrap_or(0);
        self.materials = vec![MaterialTextures::default(); count];
        self.materials_version += 1;
        self.texture_jobs.clear();

        if let Some(path) = &self.path {
            let matches = auto::find_textures(path, count);
            if !matches.is_empty() {
                log::info!(
                    "{}: {} Texturen automatisch zugeordnet",
                    self.title,
                    matches.len()
                );
            }
            for m in matches {
                self.texture_jobs.push(TextureJob::spawn(
                    m.path,
                    MaterialId(m.material_index as u32),
                    m.channel,
                ));
            }
        }
    }

    fn reset_shading(&mut self, scene: &Scene) {
        self.shading = scene
            .meshes
            .iter()
            // Every imported mesh starts in PBR-Default (`3D-3`); which ones are hair is
            // said by the project (`apply_project_shading`).
            .map(|_| ShadingGroup::PbrDefault)
            .collect();
        self.shading_version += 1;
    }

    /// Loads a texture in the background and assigns it after decoding.
    pub fn assign_texture(&mut self, material: MaterialId, channel: Channel, path: PathBuf) {
        // An older request for the same slot is obsolete now.
        self.texture_jobs
            .retain(|j| !(j.material == material && j.channel == channel));
        self.texture_jobs
            .push(TextureJob::spawn(path, material, channel));
    }

    /// Takes over a finished import. Returns `true` if the state changed.
    pub fn poll(&mut self) -> bool {
        let LoadState::Loading(job) = &self.state else {
            return false;
        };
        let Some(result) = job.poll() else {
            return false;
        };
        match result {
            Ok(scene) => {
                self.camera = OrbitCamera::framing(&scene.bounds);
                self.gpu = None;
                self.selection.clear();
                self.set_hidden(BTreeSet::new());
                self.wire_edges = Lazy::NotStarted;
                let scene = Arc::new(scene);
                self.reset_shading(&scene);
                self.state = LoadState::Ready(scene);
                self.reset_materials();
            }
            Err(error) => {
                log::warn!("{}: {error}", self.title);
                self.state = LoadState::Failed(error);
            }
        }
        true
    }

    /// Replaces the line overlay; an empty list removes it.
    pub fn set_overlay_lines(&mut self, lines: Vec<LineVertex>) {
        if lines.is_empty() && self.overlay_lines.is_empty() {
            return;
        }
        self.overlay_lines = lines;
        self.overlay_lines_version += 1;
    }

    /// Puts every mesh into the group the project names for it (by unique mesh name; a
    /// mesh the project does not name lies in PBR-Default). Returns `true` if a mesh moved.
    pub fn apply_project_shading(&mut self, project_scene: &fhs_core::Scene) -> bool {
        let Some(scene) = self.scene_arc() else {
            return false;
        };
        let mut changed = false;
        for (mesh, name) in scene.meshes.iter().zip(unique_mesh_names(&scene)) {
            let group = match project_scene.shading_of(&name) {
                fhs_core::MeshShading::PbrDefault => ShadingGroup::PbrDefault,
                fhs_core::MeshShading::PbrHair => ShadingGroup::PbrHair,
            };
            changed |= self.set_shading_group(mesh.id, group);
        }
        changed
    }

    /// The material slots of the meshes under PBR-Hair and the material ID each shows
    /// (`MAT-4`): what the material window lists and what the hair shader draws.
    pub fn hair_slots(&self, project: &fhs_core::Project) -> Vec<HairSlot> {
        match self.scene() {
            Some(scene) => hair_slots_of(scene, project, |id| {
                self.shading_group(id) == ShadingGroup::PbrHair
            }),
            None => Vec::new(),
        }
    }

    pub fn shading_group(&self, id: MeshId) -> ShadingGroup {
        self.mesh_index(id)
            .and_then(|index| self.shading.get(index).copied())
            .unwrap_or_default()
    }

    /// Moves a mesh into another shading group. Returns `true` if something changed.
    pub fn set_shading_group(&mut self, id: MeshId, group: ShadingGroup) -> bool {
        let Some(slot) = self
            .mesh_index(id)
            .and_then(|index| self.shading.get_mut(index))
        else {
            return false;
        };
        if *slot == group {
            return false;
        }
        *slot = group;
        self.shading_version += 1;
        true
    }

    fn mesh_index(&self, id: MeshId) -> Option<usize> {
        self.scene()?.meshes.iter().position(|mesh| mesh.id == id)
    }

    pub fn is_hidden(&self, id: MeshId) -> bool {
        self.hidden.contains(&id)
    }

    pub fn any_hidden(&self) -> bool {
        !self.hidden.is_empty()
    }

    /// `true` if the triangles of this material slot are not drawn: the mesh is hidden, or
    /// the slot alone is.
    pub fn is_slot_hidden(&self, id: MeshId, material: MaterialId) -> bool {
        self.hidden.contains(&id) || self.hidden_slots.contains(&(id, material))
    }

    /// Shows or hides one material slot of a mesh; the other slots of the mesh stay.
    pub fn set_slot_hidden(&mut self, id: MeshId, material: MaterialId, hide: bool) {
        let changed = if hide {
            self.hidden_slots.insert((id, material))
        } else {
            self.hidden_slots.remove(&(id, material))
        };
        if changed {
            self.visibility_version += 1;
        }
    }

    fn set_hidden(&mut self, hidden: BTreeSet<MeshId>) {
        if hidden != self.hidden {
            self.hidden = hidden;
            self.visibility_version += 1;
        }
    }

    /// Eye icon in the outliner: shows or hides one mesh.
    pub fn set_mesh_hidden(&mut self, id: MeshId, hide: bool) {
        let mut hidden = self.hidden.clone();
        if hide {
            hidden.insert(id);
        } else {
            hidden.remove(&id);
        }
        self.set_hidden(hidden);
    }

    /// Hotkey H: toggles the visibility of the selected meshes. As in the mockup the
    /// primary (last clicked) mesh decides the direction, and the selection stays: the
    /// outliner still shows the rows, dimmed.
    pub fn toggle_selection_hidden(&mut self) {
        let Some(primary) = self.selection.primary() else {
            return;
        };
        let hide = !self.hidden.contains(&primary);
        let mut hidden = self.hidden.clone();
        for id in self.selection.iter() {
            if hide {
                hidden.insert(id);
            } else {
                hidden.remove(&id);
            }
        }
        self.set_hidden(hidden);
    }

    /// Hotkey Alt+H: shows everything again. The selection stays as it is.
    pub fn unhide_all(&mut self) {
        self.set_hidden(BTreeSet::new());
        if !self.hidden_slots.is_empty() {
            self.hidden_slots.clear();
            self.visibility_version += 1;
        }
    }

    /// The points framing fits into the picture: every vertex of the selected meshes (only
    /// for [`FrameWhat::Selection`], and only if something is selected), otherwise of the
    /// visible meshes; if every mesh is hidden, of all of them.
    pub fn frame_points(&self, what: FrameWhat) -> Vec<glam::Vec3> {
        let Some(scene) = self.scene() else {
            return Vec::new();
        };
        let of = |keep: &dyn Fn(MeshId) -> bool| -> Vec<glam::Vec3> {
            scene
                .meshes
                .iter()
                .filter(|mesh| keep(mesh.id))
                .flat_map(|mesh| mesh.positions.iter().copied())
                .collect()
        };
        let mut points = Vec::new();
        if what == FrameWhat::Selection {
            points = of(&|id| self.selection.contains(id));
        }
        if points.is_empty() && !self.hidden_slots.is_empty() {
            // With single slots hidden only the vertices of the drawn triangles count.
            points = scene
                .meshes
                .iter()
                .filter(|mesh| !self.is_hidden(mesh.id))
                .flat_map(|mesh| {
                    crate::scene::analysis::mesh_slots(mesh)
                        .into_iter()
                        .filter(|(material, _)| !self.is_slot_hidden(mesh.id, *material))
                        .flat_map(|(_, ranges)| ranges)
                        .flat_map(|triangles| {
                            mesh.indices[triangles.start * 3..triangles.end * 3].iter()
                        })
                        .filter_map(|index| mesh.positions.get(*index as usize).copied())
                        .collect::<Vec<_>>()
                })
                .collect();
        }
        if points.is_empty() {
            points = of(&|id| !self.is_hidden(id));
        }
        if points.is_empty() {
            points = of(&|_| true);
        }
        points
    }

    /// Frames the scene in a viewport of the given `aspect` (width / height), from the
    /// direction the camera looks from: the one rule for the key F, for the first picture of
    /// a loaded scene and for `frame` of `render_3d` (`3D-10`, `OrbitCamera::frame_points`).
    /// The meshes fill the picture up to a small margin and sit in its middle.
    pub fn frame(&mut self, what: FrameWhat, aspect: f32) {
        let points = self.frame_points(what);
        self.camera.frame_points(&points, aspect);
    }

    /// Bounds of all selected meshes; `None` without a selection.
    pub fn selection_bounds(&self) -> Option<Aabb> {
        let scene = self.scene()?;
        let bounds = self
            .selection
            .iter()
            .filter_map(|id| scene.mesh(id))
            .fold(Aabb::EMPTY, |b, mesh| b.union(mesh.bounds()));
        (!bounds.is_empty()).then_some(bounds)
    }

    pub fn scene(&self) -> Option<&Scene> {
        match &self.state {
            LoadState::Ready(scene) => Some(scene),
            _ => None,
        }
    }

    pub fn scene_arc(&self) -> Option<Arc<Scene>> {
        match &self.state {
            LoadState::Ready(scene) => Some(Arc::clone(scene)),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::{primitives, MaterialSlot};

    fn mesh_ids(view: &SceneView) -> Vec<MeshId> {
        view.scene()
            .map(|s| s.meshes.iter().map(|m| m.id).collect())
            .unwrap_or_default()
    }

    #[test]
    fn hide_toggles_the_selection_and_unhide_brings_all_back() {
        let mut view = SceneView::from_scene("t", None, primitives::test_scene());
        let ids = mesh_ids(&view);
        assert!(ids.len() >= 3);

        // Nothing selected: nothing happens, no new pick either.
        view.toggle_selection_hidden();
        assert_eq!((view.any_hidden(), view.visibility_version), (false, 0));

        view.selection.set(Some(ids[0]));
        view.selection.toggle(ids[2]);
        view.toggle_selection_hidden();
        assert!(view.is_hidden(ids[0]) && view.is_hidden(ids[2]) && !view.is_hidden(ids[1]));
        assert!(view.selection.contains(ids[0]), "the selection stays");
        assert_eq!(view.visibility_version, 1);

        // H again shows them.
        view.toggle_selection_hidden();
        assert!(!view.any_hidden());

        view.set_mesh_hidden(ids[1], true);
        view.set_mesh_hidden(ids[1], true);
        assert_eq!(view.visibility_version, 3);
        view.unhide_all();
        assert!(!view.any_hidden());
        view.unhide_all();
        assert_eq!(view.visibility_version, 4);
    }

    /// `MCP-4`: a still next to the window works on a twin of the window's scene.
    #[test]
    fn a_twin_shares_the_scene_and_what_the_window_set_but_not_the_selection() {
        let mut view = SceneView::from_scene("t", None, primitives::test_scene());
        let ids = mesh_ids(&view);
        view.selection.set(Some(ids[0]));
        view.set_mesh_hidden(ids[1], true);
        view.set_shading_group(ids[2], ShadingGroup::PbrHair);
        view.light_yaw = 0.75;
        view.camera.yaw = 2.0;
        view.camera.distance = 12.5;

        let twin = view.twin().expect("a loaded scene");
        assert!(Arc::ptr_eq(
            &twin.scene_arc().expect("ready"),
            &view.scene_arc().expect("ready")
        ));
        assert!(twin.is_hidden(ids[1]) && !twin.is_hidden(ids[0]));
        assert_eq!(twin.shading_group(ids[2]), ShadingGroup::PbrHair);
        assert_eq!(twin.shading_group(ids[0]), ShadingGroup::PbrDefault);
        assert_eq!(
            (twin.light_yaw, twin.camera.yaw, twin.camera.distance),
            (0.75, 2.0, 12.5)
        );
        assert!(twin.selection.is_empty(), "nothing is selected in a still");
        assert!(twin.gpu.is_none(), "its own copy on the graphics card");
        assert_eq!(twin.materials.len(), view.materials.len());

        // A scene that is still loading has no twin.
        let loading = SceneView::loading(PathBuf::from("target/does_not_exist.glb"));
        assert!(loading.twin().is_none());
    }

    /// `3D-10`: the key F frames the selected meshes, without a selection the visible ones;
    /// a loaded scene and `render_3d` frame the visible ones. Framing fills the viewport.
    #[test]
    fn framing_fits_the_selection_or_what_is_visible() {
        let mut view = SceneView::from_scene("t", None, primitives::test_scene());
        let ids = mesh_ids(&view);
        let count = |id: MeshId| {
            view.scene()
                .and_then(|s| s.mesh(id))
                .map_or(0, |m| m.positions.len())
        };
        let (first, second) = (count(ids[0]), count(ids[1]));
        let all: usize = ids.iter().map(|id| count(*id)).sum();
        assert_eq!(view.frame_points(FrameWhat::Selection).len(), all);
        assert_eq!(view.frame_points(FrameWhat::Visible).len(), all);

        view.selection.set(Some(ids[0]));
        assert_eq!(view.frame_points(FrameWhat::Selection).len(), first);
        assert_eq!(view.frame_points(FrameWhat::Visible).len(), all);
        view.selection.clear();
        view.set_mesh_hidden(ids[1], true);
        assert_eq!(view.frame_points(FrameWhat::Selection).len(), all - second);
        // Everything hidden: there is still something to look at.
        for id in &ids {
            view.set_mesh_hidden(*id, true);
        }
        assert_eq!(view.frame_points(FrameWhat::Visible).len(), all);
        view.unhide_all();

        // Framing keeps the direction and puts the outermost vertex 5 % from the edge that
        // limits, in a wide and in a tall viewport (the split view).
        for aspect in [1.6f32, 0.45] {
            view.camera.yaw = 0.8;
            view.camera.pitch = 0.3;
            view.frame(FrameWhat::Visible, aspect);
            assert_eq!((view.camera.yaw, view.camera.pitch), (0.8, 0.3));
            let view_proj = view.camera.projection(aspect) * view.camera.view();
            let reach = view
                .frame_points(FrameWhat::Visible)
                .iter()
                .map(|point| {
                    let clip = view_proj * point.extend(1.0);
                    (clip.x / clip.w).abs().max((clip.y / clip.w).abs())
                })
                .fold(0.0f32, f32::max);
            assert!(
                (reach - OrbitCamera::FRAME_FILL).abs() < 2e-3,
                "{aspect}: {reach}"
            );
        }
        // F on a selection frames that mesh alone: the smallest one from closer than all.
        let all_distance = view.camera.distance;
        let closest = ids
            .iter()
            .map(|id| {
                view.selection.set(Some(*id));
                view.frame(FrameWhat::Selection, 0.45);
                view.camera.distance
            })
            .fold(f32::INFINITY, f32::min);
        assert!(closest < 0.9 * all_distance, "{closest} {all_distance}");
    }

    /// `MCP-4`: one material slot of a mesh can be left out of the picture. The mesh itself
    /// stays visible, framing counts only what is drawn, and Alt+H brings the slot back.
    #[test]
    fn a_single_material_slot_can_be_hidden() {
        let mut view = SceneView::from_scene("t", None, primitives::test_scene());
        let scene = view.scene_arc().expect("scene");
        let mesh = &scene.meshes[0];
        let slots = crate::scene::analysis::mesh_slots(mesh);
        let (material, ranges) = slots[0].clone();
        let in_slot: usize = ranges.iter().map(|r| (r.end - r.start) * 3).sum();
        let indices: usize = scene.meshes.iter().map(|m| m.indices.len()).sum();

        let version = view.visibility_version;
        assert!(!view.is_slot_hidden(mesh.id, material));
        view.set_slot_hidden(mesh.id, material, true);
        assert!(view.is_slot_hidden(mesh.id, material));
        assert!(!view.is_hidden(mesh.id), "the mesh itself stays");
        assert_eq!(view.visibility_version, version + 1);
        view.set_slot_hidden(mesh.id, material, true);
        assert_eq!(view.visibility_version, version + 1, "nothing changed");
        // Framing takes the corners of the triangles that are drawn.
        assert_eq!(
            view.frame_points(FrameWhat::Visible).len(),
            indices - in_slot
        );
        // A twin for another renderer shows the same.
        assert!(view
            .twin()
            .is_some_and(|twin| twin.is_slot_hidden(mesh.id, material)));
        // A hidden mesh hides its slots, whatever is set for them.
        view.set_slot_hidden(mesh.id, material, false);
        assert!(!view.is_slot_hidden(mesh.id, material));
        view.set_mesh_hidden(mesh.id, true);
        assert!(view.is_slot_hidden(mesh.id, material));
        view.set_slot_hidden(mesh.id, material, true);
        view.unhide_all();
        assert!(!view.is_slot_hidden(mesh.id, material));
        let all: usize = scene.meshes.iter().map(|m| m.positions.len()).sum();
        assert_eq!(view.frame_points(FrameWhat::Visible).len(), all);
    }

    #[test]
    fn selection_bounds_cover_all_selected_meshes() {
        let mut view = SceneView::from_scene("t", None, primitives::test_scene());
        assert!(view.selection_bounds().is_none());
        let ids = mesh_ids(&view);
        view.selection.set(Some(ids[0]));
        view.selection.toggle(ids[1]);
        let expected = view
            .scene()
            .map(|s| s.meshes[0].bounds().union(s.meshes[1].bounds()));
        let bounds = view.selection_bounds();
        assert_eq!(
            bounds.map(|b| (b.min, b.max)),
            expected.map(|b| (b.min, b.max))
        );
    }

    /// `3D-3`: nothing is guessed from names; the project says which meshes are hair.
    /// `MAT-4`, A2: every material slot of a hair mesh is listed; without an assignment the
    /// slots show the material IDs in turn, and an assignment to an ID that is gone counts
    /// as none.
    #[test]
    fn hair_slots_show_the_material_ids_in_turn_until_one_is_assigned() {
        use crate::scene::MeshSection;
        let base = primitives::test_scene();
        let mut meshes = base.meshes.clone();
        meshes[0].name = "SM_Head".to_owned();
        meshes[1].name = "Hair".to_owned();
        // The second mesh gets two material slots: the first triangle and the rest.
        let indices = meshes[1].indices.len() as u32;
        meshes[1].sections = vec![
            MeshSection {
                material: MaterialId(1),
                first_index: 0,
                index_count: 3,
            },
            MeshSection {
                material: MaterialId(2),
                first_index: 3,
                index_count: indices - 3,
            },
        ];
        // The head has the skin, a third mesh the fringe material once more.
        let whole = |mesh: &crate::scene::Mesh, material: u32| {
            vec![MeshSection {
                material: MaterialId(material),
                first_index: 0,
                index_count: mesh.indices.len() as u32,
            }]
        };
        meshes[0].sections = whole(&meshes[0], 0);
        meshes[2].name = "Hair_Other".to_owned();
        meshes[2].sections = whole(&meshes[2], 2);
        let (head, hair, other) = (meshes[0].id, meshes[1].id, meshes[2].id);
        let materials = vec![
            MaterialSlot::empty(MaterialId(0), "M_Skin"),
            MaterialSlot::empty(MaterialId(1), "M_Hair"),
            MaterialSlot::empty(MaterialId(2), "M_Fringe"),
        ];
        let scene = Scene::new(meshes, materials);
        let mut project = fhs_core::Project::default();
        project.materials.push(fhs_core::Material {
            id: "m2".into(),
            name: "Fringe".into(),
            ..Default::default()
        });

        let slots = hair_slots_of(&scene, &project, |id| id == hair);
        let seen: Vec<_> = slots
            .iter()
            .map(|s| {
                (
                    s.mesh_name.as_str(),
                    s.slot_name.as_str(),
                    s.shown,
                    s.assigned,
                )
            })
            .collect();
        // Nothing assigned: the first material shows the first material ID, the second the
        // second (A2 as decided on 2026-12-16).
        assert_eq!(
            seen,
            [("Hair", "M_Hair", 0, false), ("Hair", "M_Fringe", 1, false)]
        );
        assert_eq!(slots[1].shown_id, "m2");
        // The same material on another mesh shows the same material ID.
        let both = hair_slots_of(&scene, &project, |id| id == hair || id == other);
        let shown: Vec<(&str, usize)> = both
            .iter()
            .map(|s| (s.mesh_name.as_str(), s.shown))
            .collect();
        assert_eq!(shown, [("Hair", 0), ("Hair", 1), ("Hair_Other", 1)]);
        // A mesh that joins the group in front of the others is counted first: the head
        // takes the first material ID, and the third material is beyond the two there are.
        let with_head = hair_slots_of(&scene, &project, |_| true);
        let shown: Vec<(&str, &str, usize)> = with_head
            .iter()
            .map(|s| (s.mesh_name.as_str(), s.slot_name.as_str(), s.shown))
            .collect();
        assert_eq!(
            shown,
            [
                ("SM_Head", "M_Skin", 0),
                ("Hair", "M_Hair", 1),
                ("Hair", "M_Fringe", 0),
                ("Hair_Other", "M_Fringe", 0),
            ]
        );
        // Only the fringe mesh in the group: its material is the first one then.
        let alone = hair_slots_of(&scene, &project, |id| id == other);
        assert_eq!((alone[0].shown, alone[0].assigned), (0, false));
        let _ = head;

        // An assignment goes first and does not move the automatic slot beside it.
        project.scene.set_slot("Hair", "M_Fringe", Some("m1"));
        let slots = hair_slots_of(&scene, &project, |id| id == hair);
        assert_eq!((slots[0].shown, slots[0].assigned), (0, false));
        assert_eq!((slots[1].shown, slots[1].assigned), (0, true));
        assert_eq!(slots[1].shown_id, "m1");
        assert_eq!(slots[1].material, MaterialId(2));
        project.scene.set_slot("Hair", "M_Fringe", Some("m2"));
        let slots = hair_slots_of(&scene, &project, |id| id == hair);
        assert_eq!((slots[1].shown, slots[1].assigned), (1, true));

        // The material ID is gone, the entry still stands: the slot is automatic again, and
        // with one material ID left it shows that one.
        project.materials.pop();
        let slots = hair_slots_of(&scene, &project, |id| id == hair);
        assert_eq!((slots[1].shown, slots[1].assigned), (0, false));
        // No hair mesh, no slot.
        assert!(hair_slots_of(&scene, &project, |_| false).is_empty());
    }

    #[test]
    fn imported_meshes_start_in_pbr_default_and_the_project_names_the_hair() {
        let base = primitives::test_scene();
        let mut meshes = base.meshes.clone();
        meshes[0].name = "SM_Head".to_owned();
        meshes[1].name = "HAIR_Long_Back".to_owned();
        meshes[2].name = "HAIR_Long_Back".to_owned();
        let materials = vec![
            MaterialSlot::empty(MaterialId(0), "M_Skin"),
            MaterialSlot::empty(MaterialId(1), "M_Cards"),
            MaterialSlot::empty(MaterialId(2), "MI_Hair_Fringe"),
        ];
        let mut view = SceneView::from_scene("t", None, Scene::new(meshes, materials));
        let ids = mesh_ids(&view);
        for id in &ids {
            assert_eq!(view.shading_group(*id), ShadingGroup::PbrDefault);
        }
        let scene = view.scene_arc().expect("ready");
        assert_eq!(
            unique_mesh_names(&scene)[..3],
            ["SM_Head", "HAIR_Long_Back", "HAIR_Long_Back #2"]
        );

        // The second of two meshes with the same name is addressed by its unique name.
        let mut project = fhs_core::Scene::default();
        project.set_shading("HAIR_Long_Back #2", fhs_core::MeshShading::PbrHair);
        project.set_shading("Not in this file", fhs_core::MeshShading::PbrHair);
        assert!(view.apply_project_shading(&project));
        assert_eq!(view.shading_group(ids[1]), ShadingGroup::PbrDefault);
        assert_eq!(view.shading_group(ids[2]), ShadingGroup::PbrHair);
        assert!(
            !view.apply_project_shading(&project),
            "nothing left to move"
        );
        // Taken out of the project, the mesh is back in PBR-Default.
        assert!(view.apply_project_shading(&fhs_core::Scene::default()));
        assert_eq!(view.shading_group(ids[2]), ShadingGroup::PbrDefault);
    }

    #[test]
    fn moving_a_mesh_between_groups_bumps_the_version_once() {
        let mut view = SceneView::from_scene("t", None, primitives::test_scene());
        let ids = mesh_ids(&view);
        let before = view.shading_version;
        assert_eq!(view.shading_group(ids[0]), ShadingGroup::PbrDefault);
        assert!(view.set_shading_group(ids[0], ShadingGroup::PbrHair));
        assert!(!view.set_shading_group(ids[0], ShadingGroup::PbrHair));
        assert_eq!(view.shading_group(ids[0]), ShadingGroup::PbrHair);
        assert_eq!(view.shading_version, before + 1);
        // Unknown ids change nothing.
        assert!(!view.set_shading_group(MeshId(999), ShadingGroup::PbrHair));
        assert_eq!(view.shading_group(MeshId(999)), ShadingGroup::PbrDefault);
    }

    #[test]
    fn overlay_changes_bump_the_version_once() {
        let mut view = SceneView::from_scene("t", None, primitives::test_scene());
        let line = |x: f32| LineVertex {
            position: [x, 0.0, 0.0],
            color: [1.0; 4],
        };
        // Clearing an empty overlay is no event: no upload, no new frame.
        view.set_overlay_lines(Vec::new());
        assert_eq!(view.overlay_lines_version, 0);
        view.set_overlay_lines(vec![line(0.0), line(1.0)]);
        assert_eq!(
            (view.overlay_lines.len(), view.overlay_lines_version),
            (2, 1)
        );
        view.set_overlay_lines(Vec::new());
        assert_eq!(
            (view.overlay_lines.len(), view.overlay_lines_version),
            (0, 2)
        );
    }
}
