//! The editing session of the application: the project with undo (`fhs_core::Editor`), the
//! file it belongs to, and everything the mockup keeps in its `ui` object that is not window
//! chrome: selection, the three selection modes with their remembered selections, the active
//! tool, the snap switches, the clipboard and the preset library.
//!
//! Nothing here knows egui, so the whole behaviour is testable without a window. The panels
//! and the UV work area call the methods below; every change of the project goes through a
//! `fhs_core::Command`. Reference for the rules: `setSel`, `setMode`, `ACT`, `doCopy`,
//! `doPaste` and `applyPreset` in `mockup/index.html`.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use fhs_core::commands::Props;
use fhs_core::presets::ColorValues;
use fhs_core::snap::IslandQuad;
use fhs_core::{
    Clipboard, Command, Editor, GeometryCache, Material, ModifierType, NodeKind, NodeRef, Outcome,
    PresetLibrary, Project, Settings, SettingsKind,
};
use serde_json::{json, Value};

use crate::i18n::tr;
use crate::state::PropertyTab;

/// File name extension of project files (`FILE-1`).
pub const PROJECT_EXTENSION: &str = "fhs.json";

/// Selection mode of the UV work area (`UV-3`), like the sub-object levels of Edit Poly.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Mode {
    Card,
    Strand,
    Spline,
}

impl Mode {
    pub const ALL: [Mode; 3] = [Mode::Card, Mode::Strand, Mode::Spline];

    pub fn kind(self) -> NodeKind {
        match self {
            Mode::Card => NodeKind::Card,
            Mode::Strand => NodeKind::Strand,
            Mode::Spline => NodeKind::Spline,
        }
    }

    fn index(self) -> usize {
        self as usize
    }

    fn of(kind: NodeKind) -> Option<Mode> {
        match kind {
            NodeKind::Card => Some(Mode::Card),
            NodeKind::Strand => Some(Mode::Strand),
            NodeKind::Spline => Some(Mode::Spline),
            NodeKind::Modifier => None,
        }
    }

    /// Tabs that fit a selection of this mode; the first one opens when another tab is shown.
    fn tabs(self) -> &'static [PropertyTab] {
        match self {
            Mode::Card => &[PropertyTab::Card, PropertyTab::Color],
            Mode::Strand => &[PropertyTab::Strand, PropertyTab::Mods, PropertyTab::Color],
            Mode::Spline => &[PropertyTab::Spline, PropertyTab::Color],
        }
    }
}

/// Tool of the UV work area (`UV-4`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Tool {
    Select,
    Move,
    Rotate,
    Scale,
    Edit,
}

impl Tool {
    pub const ALL: [Tool; 5] = [
        Tool::Select,
        Tool::Move,
        Tool::Rotate,
        Tool::Scale,
        Tool::Edit,
    ];

    pub fn key(self) -> &'static str {
        match self {
            Tool::Select => "Q",
            Tool::Move => "W",
            Tool::Rotate => "E",
            Tool::Scale => "R",
            Tool::Edit => "T",
        }
    }
}

/// Which outliner the keyboard acts on (H): the cards outliner or the mesh outliner.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Focus {
    Cards,
    Meshes,
}

/// What is selected: entries of one kind, in the order they were selected. The last one is
/// the primary entry whose values the tabs show (`IN-4`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Selection {
    pub kind: Option<NodeKind>,
    pub ids: Vec<String>,
}

impl Selection {
    pub fn is(&self, kind: NodeKind) -> bool {
        self.kind == Some(kind)
    }

    pub fn contains(&self, kind: NodeKind, id: &str) -> bool {
        self.is(kind) && self.ids.iter().any(|i| i == id)
    }

    /// The ids if the selection is of this kind, otherwise nothing.
    pub fn ids_of(&self, kind: NodeKind) -> &[String] {
        if self.is(kind) {
            &self.ids
        } else {
            &[]
        }
    }
}

/// A message for the user that a method of the session produced.
#[derive(Clone, Debug, PartialEq)]
pub enum Note {
    Info(String),
    Warn(String),
}

/// What a property edit of the tabs applies to (`tgts` of the mockup).
#[derive(Clone, Debug, PartialEq)]
pub enum PropTarget {
    Doc,
    Bake,
    /// The selected cards (or the cards of the selection).
    Card,
    /// The selected strands.
    Strand,
    /// The strands the Color tab edits (`COL-3`).
    Color,
    /// The selected custom splines.
    Spline,
    /// The selected points of the primary custom spline.
    Point,
    /// One modifier.
    Modifier(String),
}

/// What an MCP request did to the project.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct McpChange {
    /// The project is another one than before (also after undo or redo).
    pub changed: bool,
    /// The request replaced the whole project (`project_new`, `project_open`).
    pub replaced: bool,
}

/// A preset of the library, by index.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PresetRef {
    Color(usize),
    Strand(usize),
}

/// Order of the background saves of the presets. The library is two files (`OBJ-11`): a
/// save that was started earlier must neither mix with a later one nor write over it.
#[derive(Default)]
struct PresetSaves {
    /// Number of saves started.
    started: AtomicU64,
    /// The latest save that reached the files; held while a save writes.
    written: Mutex<u64>,
}

pub struct Session {
    pub editor: Editor,
    /// File of the project; `None` for a project that was never saved.
    pub path: Option<PathBuf>,
    /// File name the Save dialog proposes while the project has no file: a sample that was
    /// opened as an untitled project (`FILE-5`) proposes a name of its own.
    save_name: Option<String>,
    pub sel: Selection,
    /// Last selection of each mode (`UV-3`).
    memo: [Vec<String>; 3],
    /// Selected points of the primary custom spline.
    pub pts: Vec<usize>,
    pub mode: Mode,
    /// Row the next Shift+click in the outliner extends from.
    pub anchor: Option<String>,
    pub tool: Tool,
    pub snap_border: bool,
    pub snap_rot: bool,
    pub snap_uv: bool,
    pub focus: Focus,
    /// Open tab of the right panel. It lives here because selecting changes it.
    pub tab: PropertyTab,
    pub clipboard: Option<Clipboard>,
    /// The clipboard holds what Ctrl+X took out and Ctrl+V has not put back yet: the next
    /// paste is a move and keeps the names (`OBJ-13`).
    clipboard_cut: bool,
    /// The settings copied last (Ctrl+Shift+C, `OBJ-12`). A store of its own beside
    /// `clipboard`: neither overwrites the other. It belongs to the program, not to the
    /// project, so it is still there after File → New or Open.
    pub settings: Option<Settings>,
    /// Text the application still has to put on the system clipboard: the settings that
    /// were just copied ([`Session::take_system_text`]).
    system_text: Option<String>,
    pub presets: PresetLibrary,
    /// Where the preset library is stored; `None` in tests (nothing is written).
    presets_path: Option<PathBuf>,
    preset_saves: Arc<PresetSaves>,
    /// The colour preset that was applied last to a strand, by strand id and index in the
    /// library: the "current" preset that "Update Preset" writes back to (`COL-4`). It is
    /// remembered while the program runs and the project stays open, not in the project.
    color_preset_of: HashMap<String, usize>,
    /// The same for strand presets (`OBJ-14`): strand id → index of the strand preset
    /// applied last to it.
    strand_preset_of: HashMap<String, usize>,
    /// Colours an applied colour preset brought (`COL-6`), oldest first, until the
    /// application moves them into its list of the colours used last
    /// ([`Session::take_used_colors`]).
    used_colors: Vec<[u8; 3]>,
    /// Typed values above the slider maximum extend the range of that slider (`IN-3`).
    slider_max: HashMap<String, f64>,
    /// Generated strands for the preview, shared by everything that draws them.
    pub geometry: GeometryCache,
    /// Id of the active material ID: the one the UV editor shows and edits (A1). It follows
    /// the selection; clicking the bar of a material ID in the outliner sets it.
    active: String,
    /// Id of a material ID with cards that waits for the answer to "delete it?" (the popup
    /// of the application, decided 2026-12-15).
    pending_delete: Option<String>,
    notes: Vec<Note>,
}

fn unique(ids: Vec<String>) -> Vec<String> {
    let mut out: Vec<String> = Vec::with_capacity(ids.len());
    for id in ids {
        if !out.contains(&id) {
            out.push(id);
        }
    }
    out
}

fn one(key: &str, value: impl Into<Value>) -> Props {
    let mut props = Props::new();
    props.insert(key.to_owned(), value.into());
    props
}

/// A number that differs from call to call, for the "Random" seed button. The core never
/// rolls dice itself; the range is the mockup's.
fn random_seed() -> i64 {
    use std::time::{SystemTime, UNIX_EPOCH};
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| {
        d.subsec_nanos() as u64 ^ d.as_secs().wrapping_mul(2_654_435_761)
    });
    (nanos % 99_999) as i64
}

impl Default for Session {
    fn default() -> Self {
        Self::new(Project::new_empty(), PresetLibrary::defaults(), None)
    }
}

impl Session {
    pub fn new(project: Project, presets: PresetLibrary, presets_path: Option<PathBuf>) -> Self {
        let active = project
            .materials
            .first()
            .map(|m| m.id.clone())
            .unwrap_or_default();
        Self {
            active,
            pending_delete: None,
            editor: Editor::new(project),
            path: None,
            save_name: None,
            sel: Selection::default(),
            memo: Default::default(),
            pts: Vec::new(),
            mode: Mode::Card,
            anchor: None,
            tool: Tool::Select,
            snap_border: true,
            snap_rot: true,
            snap_uv: true,
            focus: Focus::Cards,
            tab: PropertyTab::Doc,
            clipboard: None,
            clipboard_cut: false,
            settings: None,
            system_text: None,
            presets,
            presets_path,
            preset_saves: Arc::default(),
            color_preset_of: HashMap::new(),
            strand_preset_of: HashMap::new(),
            used_colors: Vec::new(),
            slider_max: HashMap::new(),
            geometry: GeometryCache::new(),
            notes: Vec::new(),
        }
    }

    pub fn project(&self) -> &Project {
        self.editor.project()
    }

    // ------------------------------------------------------------------ material IDs

    /// Index of the active material ID in the project (the first one if the remembered one
    /// is gone).
    pub fn active_index(&self) -> usize {
        self.project().material_index(&self.active).unwrap_or(0)
    }

    /// The active material ID: the UV space the editor shows, with its cards (A1).
    pub fn material(&self) -> &Material {
        &self.project().materials[self.active_index()]
    }

    /// Id of the active material ID.
    pub fn active_id(&self) -> String {
        self.material().id.clone()
    }

    /// Makes a material ID the active one (a click on its bar in the outliner). A selection
    /// in another material ID is dropped: the editor shows one UV space at a time.
    pub fn set_active(&mut self, id: &str) {
        if self.project().material_index(id).is_none() || self.active_id() == id {
            return;
        }
        self.active = id.to_owned();
        let stays = |kind: NodeKind, node: &String| {
            self.project()
                .material(id)
                .is_some_and(|m| m.contains(&NodeRef::new(kind, node.clone())))
        };
        if let Some(kind) = self.sel.kind {
            if !self.sel.ids.iter().all(|node| stays(kind, node)) {
                self.sel = Selection::default();
                self.pts.clear();
                self.anchor = None;
            }
        }
        self.focus = Focus::Cards;
    }

    /// `true` if the entry lies in the active material ID.
    fn in_active(&self, kind: NodeKind, id: &str) -> bool {
        self.material().contains(&NodeRef::new(kind, id))
    }

    /// The active material ID follows the selection: selecting something in another one
    /// switches the UV editor there.
    fn follow_selection(&mut self) {
        let Some(kind) = self.sel.kind else { return };
        let Some(last) = self.sel.ids.last() else {
            return;
        };
        let node = NodeRef::new(kind, last.clone());
        if let Some(index) = self.project().material_of(&node) {
            let id = self.project().materials[index].id.clone();
            if id != self.active {
                self.active = id;
            }
        } else if self.project().material_index(&self.active).is_none() {
            self.active = self.project().materials[0].id.clone();
        }
        // One UV space at a time: entries of other material IDs leave the selection.
        let material = self.material();
        let kept: Vec<String> = self
            .sel
            .ids
            .iter()
            .filter(|id| material.contains(&NodeRef::new(kind, (*id).clone())))
            .cloned()
            .collect();
        if kept.len() != self.sel.ids.len() {
            self.sel.ids = kept;
        }
    }

    /// "+ ID": a new material ID with the layout of the active one, which it then replaces
    /// as the active one (`MAT-1`).
    pub fn add_material(&mut self) {
        let (ratio, orient) = (self.material().ratio, self.material().orient);
        let cmd = Command::MaterialAdd {
            name: None,
            ratio: Some(ratio),
            orient: Some(orient),
            index: None,
        };
        match self.editor.apply(&cmd) {
            Ok(outcome) => {
                if let Some(id) = outcome.materials.first() {
                    self.active = id.clone();
                    let name = self.material().name.clone();
                    self.info(tr().note_material_added(&name));
                }
                self.sel = Selection::default();
                self.pts.clear();
                self.fix_sel();
            }
            Err(error) => self.warn(error.to_string()),
        }
    }

    /// The user asks to delete a material ID (`MAT-1`): an empty one goes at once, one with
    /// cards waits for the answer of the popup ([`Session::delete_question`],
    /// [`Session::answer_delete`]). Every way of the window to delete a material ID comes
    /// through here; MCP and headless use the command and are not asked.
    pub fn delete_material(&mut self, id: &str) {
        let Some(material) = self.project().material(id) else {
            return;
        };
        // The last one cannot go anyway: the command says so, no question first.
        if material.cards.is_empty() || self.project().materials.len() < 2 {
            self.delete_material_now(id);
        } else {
            self.pending_delete = Some(id.to_owned());
        }
    }

    /// Name and number of cards of the material ID the popup asks about. `None` if nothing
    /// waits, or if the material ID is gone by now (an MCP client, undo).
    pub fn delete_question(&mut self) -> Option<(String, usize)> {
        let id = self.pending_delete.as_deref()?;
        let question = self
            .project()
            .material(id)
            .map(|material| (material.name.clone(), material.cards.len()));
        if question.is_none() {
            self.pending_delete = None;
        }
        question
    }

    /// `true` while the popup asks: the hotkeys of the window rest until it is answered.
    pub fn asks_delete(&self) -> bool {
        self.pending_delete.is_some()
    }

    /// The answer of the popup: delete, or leave everything as it is.
    pub fn answer_delete(&mut self, delete: bool) {
        if let Some(id) = self.pending_delete.take() {
            if delete {
                self.delete_material_now(&id);
            }
        }
    }

    /// Deletes a material ID with its cards, without asking. The last one stays. Undo
    /// brings it back, with its cards and the slots that showed it.
    pub fn delete_material_now(&mut self, id: &str) {
        let Some(material) = self.project().material(id) else {
            return;
        };
        let (name, cards) = (material.name.clone(), material.cards.len());
        if self.apply(&Command::MaterialDelete {
            ids: vec![id.to_owned()],
        }) {
            self.info(tr().note_material_deleted(&name, cards));
        }
    }

    pub fn duplicate_material(&mut self, id: &str) {
        match self.editor.apply(&Command::MaterialDuplicate {
            ids: vec![id.to_owned()],
        }) {
            Ok(outcome) => {
                if let Some(copy) = outcome.materials.first() {
                    self.active = copy.clone();
                }
                self.sel = Selection::default();
                self.fix_sel();
            }
            Err(error) => self.warn(error.to_string()),
        }
    }

    /// Renames a material ID (double-click on its bar). An empty name changes nothing.
    pub fn rename_material(&mut self, id: &str, name: &str) {
        let name = name.trim();
        if name.is_empty() || self.project().material(id).is_some_and(|m| m.name == name) {
            return;
        }
        self.apply(&Command::MaterialSet {
            ids: vec![id.to_owned()],
            props: one("name", name),
        });
    }

    /// Moves a material ID to a position in the outliner.
    pub fn move_material(&mut self, id: &str, index: usize) {
        self.apply(&Command::MaterialMove {
            id: id.to_owned(),
            index,
        });
    }

    /// Sets the layout of a material ID (the gear of its bar, `MAT-3`).
    pub fn set_material_layout(&mut self, id: &str, key: &str, value: impl Into<Value>) {
        self.apply(&Command::MaterialSet {
            ids: vec![id.to_owned()],
            props: one(key, value),
        });
    }

    /// Ticks or unticks material IDs for the bake (the list of the Bake tab, `MAT-7`); "All"
    /// passes every id and is one undo step.
    pub fn set_material_bake(&mut self, ids: Vec<String>, on: bool) {
        self.apply(&Command::MaterialSet {
            ids,
            props: one("bake", on),
        });
    }

    /// Moves cards into a material ID (dragged in the outliner, `MAT-2`); `index` is the
    /// place among its cards, `None` the end. The cards stay selected and their material ID
    /// becomes the active one.
    pub fn move_cards(&mut self, ids: Vec<String>, material: &str, index: Option<usize>) {
        let cmd = Command::CardMove {
            ids,
            material: material.to_owned(),
            index,
        };
        if self.apply(&cmd) {
            self.editor.set_material_open(material, true);
        }
    }

    /// Assigns a material ID to a material slot of a hair mesh, or releases the slot with
    /// `None` (`MAT-5`).
    pub fn assign_slot(&mut self, mesh: &str, slot: &str, material: Option<&str>) {
        let current = self.project().scene.slot(mesh, slot).map(str::to_owned);
        if current.as_deref() == material {
            return;
        }
        let cmd = Command::SlotAssign {
            slots: vec![fhs_core::SlotRef::new(mesh, slot)],
            material: material.map(str::to_owned),
        };
        if self.apply(&cmd) {
            let texts = tr();
            match material.and_then(|id| self.project().material(id)) {
                Some(assigned) => {
                    let name = assigned.name.clone();
                    self.info(texts.note_slot_assigned(slot, &name));
                }
                None => self.info(texts.note_slot_released(slot)),
            }
        }
    }

    pub fn info(&mut self, text: impl Into<String>) {
        self.notes.push(Note::Info(text.into()));
    }

    pub fn warn(&mut self, text: impl Into<String>) {
        self.notes.push(Note::Warn(text.into()));
    }

    /// Messages since the last call; the application shows them as notices.
    pub fn take_notes(&mut self) -> Vec<Note> {
        std::mem::take(&mut self.notes)
    }

    // ------------------------------------------------------------------ file

    /// File name shown in the top bar.
    pub fn file_name(&self) -> String {
        self.path
            .as_deref()
            .and_then(Path::file_name)
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| tr().untitled_project.to_owned())
    }

    /// Name of the project for the file name pattern of the bake: the file name without
    /// `.fhs.json`.
    pub fn project_name(&self) -> String {
        let name = self.file_name();
        let lower = name.to_ascii_lowercase();
        for suffix in [".fhs.json", ".json"] {
            if lower.ends_with(suffix) {
                return name[..name.len() - suffix.len()].to_owned();
            }
        }
        name
    }

    fn reset_view_state(&mut self) {
        self.active = self.project().materials[0].id.clone();
        self.pending_delete = None;
        self.sel = Selection::default();
        self.memo = Default::default();
        self.pts.clear();
        self.anchor = None;
        self.slider_max.clear();
        // Strand ids mean other strands in another project.
        self.color_preset_of.clear();
        self.strand_preset_of.clear();
    }

    /// File → New: `project` (an empty one with what the program carries over, see the
    /// caller) replaces the open project. Like opening a file this starts a new undo
    /// history and leaves nothing to save; the popup for unsaved changes (`FILE-3`) has
    /// asked before.
    pub fn new_project(&mut self, project: Project) {
        self.editor.replace_project(project);
        self.path = None;
        self.save_name = None;
        self.reset_view_state();
        self.info(tr().note_new_project);
    }

    /// File → Select Sample (`FILE-5`, decided 2026-12-16): opens the project of `path` as
    /// an **untitled** project, so that Ctrl+S asks for a name instead of writing over the
    /// sample. It has no file, is not modified and has no undo history; `title` is the name
    /// of the sample and `save_name` what the Save dialog proposes.
    ///
    /// `prepare` may adjust the project before it is shown: what the sample named relative
    /// to its own file (its mesh) has to be named so that it is found without that file.
    pub fn open_as_untitled(
        &mut self,
        path: &Path,
        title: &str,
        save_name: &str,
        prepare: impl FnOnce(&mut Project),
    ) -> bool {
        match Project::load_with_info(path) {
            Ok((mut project, _)) => {
                prepare(&mut project);
                self.editor.replace_project(project);
                self.path = None;
                self.save_name = Some(save_name.to_owned());
                self.reset_view_state();
                self.mode = Mode::Card;
                self.info(tr().note_sample_loaded(title));
                true
            }
            Err(error) => {
                let name = path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                self.warn(tr().note_load_failed(&name, &error.to_string()));
                false
            }
        }
    }

    /// The file name the Save dialog starts with: the file of the project, the name a
    /// sample proposes, or "Untitled".
    pub fn save_file_name(&self) -> String {
        match (&self.path, &self.save_name) {
            (None, Some(name)) => name.clone(),
            _ => self.file_name(),
        }
    }

    /// Opens a project file. The undo history starts anew: undoing across two files would
    /// leave the content of one under the name of the other.
    pub fn open(&mut self, path: &Path) -> bool {
        match Project::load_with_info(path) {
            Ok((project, info)) => {
                self.editor.replace_project(project);
                self.path = Some(path.to_owned());
                self.save_name = None;
                self.reset_view_state();
                self.mode = Mode::Card;
                let name = self.file_name();
                let texts = tr();
                self.info(if info.migrated {
                    texts.note_loaded_migrated(&name)
                } else {
                    texts.note_loaded(&name)
                });
                true
            }
            Err(error) => {
                let name = path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                self.warn(tr().note_load_failed(&name, &error.to_string()));
                false
            }
        }
    }

    /// Writes the project to `path` and makes that the file of the session.
    pub fn save_to(&mut self, path: &Path) -> bool {
        match self.project().save(path) {
            Ok(()) => {
                self.path = Some(path.to_owned());
                self.save_name = None;
                self.editor.mark_saved();
                let name = self.file_name();
                self.info(tr().note_saved(&name));
                true
            }
            Err(error) => {
                self.warn(tr().note_save_failed(&error.to_string()));
                false
            }
        }
    }

    // ------------------------------------------------------------------ MCP

    /// Lends project, file and presets to the MCP service for one request
    /// (`--mcp-port`): they are moved into an `fhs_mcp::Session` and back, nothing is
    /// copied. Afterwards the selection is made valid again; entries the request created
    /// are selected without changing the open tab.
    pub fn with_mcp<R>(
        &mut self,
        serve: impl FnOnce(&mut fhs_mcp::Session) -> R,
    ) -> (R, McpChange) {
        let mut mcp =
            fhs_mcp::Session::with_editor(std::mem::take(&mut self.editor), self.path.take());
        mcp.presets = std::mem::take(&mut self.presets);
        mcp.presets_path = self.presets_path.clone();
        // Tools that are not told which material ID work on the one the editor shows.
        mcp.active_material = Some(self.active.clone());
        let revision = mcp.editor.revision();
        let result = serve(&mut mcp);
        self.editor = mcp.editor;
        self.path = mcp.path;
        self.presets = mcp.presets;
        // `material_select` and `material_add` change the active material ID.
        if let Some(active) = mcp.active_material.take() {
            if active != self.active && self.project().material_index(&active).is_some() {
                self.set_active(&active);
            }
        }
        let changed = self.editor.revision() != revision;
        // `project_new` and `project_open` start a new history: no undo, no redo.
        let replaced = changed && self.editor.undo_len() == 0 && self.editor.redo_len() == 0;
        if replaced {
            self.reset_view_state();
            self.mode = Mode::Card;
        } else if let Some(nodes) = mcp.selection_hint.take().filter(|n| !n.is_empty()) {
            if changed && nodes.iter().all(|n| self.project().contains(n)) {
                let kind = nodes[0].kind;
                self.set_sel(Some(kind), nodes.into_iter().map(|n| n.id).collect(), true);
            }
        }
        self.fix_sel();
        (result, McpChange { changed, replaced })
    }

    /// A copy of project, file and presets without the undo history, for the long MCP
    /// calls that run on a worker thread and only read the project.
    pub fn mcp_snapshot(&self) -> fhs_mcp::Session {
        let mut snapshot =
            fhs_mcp::Session::with_editor(Editor::new(self.project().clone()), self.path.clone());
        snapshot.presets = self.presets.clone();
        snapshot.active_material = Some(self.active.clone());
        snapshot
    }

    // ------------------------------------------------------------------ selection

    fn exists(&self, kind: NodeKind, id: &str) -> bool {
        self.project().contains(&NodeRef::new(kind, id))
    }

    /// The card an entry belongs to.
    fn card_of(&self, kind: NodeKind, id: &str) -> Option<String> {
        self.project()
            .card_of(&NodeRef::new(kind, id))
            .map(|card| card.id.clone())
    }

    /// The custom spline a strand (or the strand of a modifier) follows.
    fn spline_of(&self, kind: NodeKind, id: &str) -> Option<String> {
        let p = self.project();
        let strand = match kind {
            NodeKind::Strand => id,
            NodeKind::Modifier => p.strand_of_modifier(id)?.id.as_str(),
            _ => return None,
        };
        p.spline_of_strand(strand).map(|spline| spline.id.clone())
    }

    /// The selected cards, or the cards the selected entries belong to.
    pub fn sel_cards(&self) -> Vec<String> {
        let Some(kind) = self.sel.kind else {
            return Vec::new();
        };
        unique(
            self.sel
                .ids
                .iter()
                .filter_map(|id| self.card_of(kind, id))
                .collect(),
        )
    }

    /// The selected strands, or the strands of the selected modifiers.
    pub fn sel_strands(&self) -> Vec<String> {
        let p = self.project();
        match self.sel.kind {
            Some(NodeKind::Strand) => self
                .sel
                .ids
                .iter()
                .filter(|id| p.strand(id).is_some())
                .cloned()
                .collect(),
            Some(NodeKind::Modifier) => unique(
                self.sel
                    .ids
                    .iter()
                    .filter_map(|id| p.strand_of_modifier(id))
                    .map(|strand| strand.id.clone())
                    .collect(),
            ),
            _ => Vec::new(),
        }
    }

    /// The selected custom splines, or the splines the selected strands follow.
    pub fn sel_splines(&self) -> Vec<String> {
        match self.sel.kind {
            Some(NodeKind::Spline) => self
                .sel
                .ids
                .iter()
                .filter(|id| self.project().spline(id).is_some())
                .cloned()
                .collect(),
            Some(kind @ (NodeKind::Strand | NodeKind::Modifier)) => unique(
                self.sel
                    .ids
                    .iter()
                    .filter_map(|id| self.spline_of(kind, id))
                    .collect(),
            ),
            _ => Vec::new(),
        }
    }

    pub fn prim_card(&self) -> Option<String> {
        self.sel_cards().pop()
    }

    pub fn prim_strand(&self) -> Option<String> {
        self.sel_strands().pop()
    }

    /// The custom spline whose points are shown: the last selected one, in spline selection.
    pub fn prim_spline(&self) -> Option<String> {
        self.sel
            .ids_of(NodeKind::Spline)
            .last()
            .filter(|id| self.project().spline(id).is_some())
            .cloned()
    }

    /// The strands the Color tab edits (`COL-3`): all strands of the selected cards, all
    /// strands on the selected splines, otherwise the selected strands.
    pub fn color_targets(&self) -> Vec<String> {
        let p = self.project();
        match self.sel.kind {
            Some(NodeKind::Card) => self
                .sel_cards()
                .iter()
                .filter_map(|id| p.card(id))
                .flat_map(|c| c.all_strands().map(|s| s.id.clone()))
                .collect(),
            Some(NodeKind::Spline) => self
                .sel_splines()
                .iter()
                .filter_map(|id| p.spline(id))
                .flat_map(|sp| sp.strands.iter().map(|s| s.id.clone()))
                .collect(),
            _ => self.sel_strands(),
        }
    }

    /// Replaces the selection without the side effects of [`Session::set_sel`] (marquee
    /// while it is being dragged).
    pub fn set_sel_raw(&mut self, kind: NodeKind, ids: Vec<String>) {
        let ids = unique(ids);
        self.sel = Selection {
            kind: (!ids.is_empty()).then_some(kind),
            ids,
        };
    }

    pub fn clear_sel(&mut self) {
        self.set_sel(None, Vec::new(), false);
    }

    /// Selects entries (`setSel` of the mockup): switches the mode to their kind, remembers
    /// them for that mode, opens a fitting tab unless `keep_tab`, and expands the outliner
    /// rows above them.
    pub fn set_sel(&mut self, kind: Option<NodeKind>, ids: Vec<String>, keep_tab: bool) {
        let ids = unique(ids);
        let kind = if ids.is_empty() { None } else { kind };
        let same_primary_spline = kind == Some(NodeKind::Spline)
            && self.sel.is(NodeKind::Spline)
            && ids.last() == self.sel.ids.last();
        if !same_primary_spline {
            self.pts.clear();
        }
        self.sel = Selection {
            kind,
            ids: ids.clone(),
        };
        self.follow_selection();
        let ids = self.sel.ids.clone();
        self.focus = Focus::Cards;
        match kind {
            Some(NodeKind::Modifier) => self.mode = Mode::Strand,
            Some(kind) => {
                // Present: `Mode::of` knows every kind but modifiers.
                if let Some(mode) = Mode::of(kind) {
                    self.mode = mode;
                    self.memo[mode.index()] = ids;
                }
            }
            None => self.memo[self.mode.index()].clear(),
        }
        if !keep_tab {
            let fitting: &[PropertyTab] = match kind {
                Some(NodeKind::Modifier) => &[PropertyTab::Mods],
                Some(kind) => Mode::of(kind).map_or(&[], Mode::tabs),
                None => &[],
            };
            if let Some(first) = fitting.first() {
                if !fitting.contains(&self.tab) {
                    self.tab = *first;
                }
            }
        }
        self.open_parents();
    }

    /// Expands the outliner rows above the selection, so that it is visible.
    fn open_parents(&mut self) {
        let Some(kind) = self.sel.kind else { return };
        let mut open = Vec::new();
        if kind != NodeKind::Card {
            open.extend(self.sel_cards().into_iter().map(NodeRef::card));
        }
        if matches!(kind, NodeKind::Strand | NodeKind::Modifier) {
            open.extend(self.sel_splines().into_iter().map(NodeRef::spline));
        }
        if kind == NodeKind::Modifier {
            open.extend(self.sel_strands().into_iter().map(NodeRef::strand));
        }
        for node in open {
            self.editor.set_open(&node, true);
        }
    }

    /// Switches the selection mode (`UV-3`). Mode 1 selects the parent cards of the current
    /// selection, mode 3 the splines of the selected strands; otherwise the selection the
    /// mode had last comes back.
    pub fn set_mode(&mut self, mode: Mode) {
        if self.mode == mode {
            return;
        }
        // What a mode remembers counts only inside the material ID the editor shows.
        let remembered = |s: &Self| -> Vec<String> {
            s.memo[mode.index()]
                .iter()
                .filter(|id| s.in_active(mode.kind(), id))
                .cloned()
                .collect()
        };
        let ids = match mode {
            Mode::Card => Some(self.sel_cards()),
            Mode::Spline => Some(self.sel_splines()),
            Mode::Strand => None,
        }
        .filter(|ids| !ids.is_empty())
        .unwrap_or_else(|| remembered(self));
        self.mode = mode;
        self.pts.clear();
        self.sel = Selection {
            kind: (!ids.is_empty()).then_some(mode.kind()),
            ids: ids.clone(),
        };
        let fitting = mode.tabs();
        if (mode != Mode::Strand || !ids.is_empty()) && !fitting.contains(&self.tab) {
            self.tab = fitting[0];
        }
        self.memo[mode.index()] = ids;
    }

    /// Drops everything from selection and memory that no longer exists (after undo, redo
    /// or any command).
    pub fn fix_sel(&mut self) {
        if self.project().material_index(&self.active).is_none() {
            self.active = self.project().materials[0].id.clone();
        }
        if let Some(kind) = self.sel.kind {
            let ids: Vec<String> = self
                .sel
                .ids
                .iter()
                .filter(|id| self.exists(kind, id))
                .cloned()
                .collect();
            if ids.is_empty() {
                self.sel = Selection::default();
            } else {
                self.sel.ids = ids;
            }
            // A card that undo moved to another material ID takes the editor along.
            self.follow_selection();
        }
        for mode in Mode::ALL {
            let kept: Vec<String> = self.memo[mode.index()]
                .iter()
                .filter(|id| self.exists(mode.kind(), id))
                .cloned()
                .collect();
            self.memo[mode.index()] = kept;
        }
        let points = self
            .prim_spline()
            .and_then(|id| self.project().spline(&id).map(|sp| sp.pts.len()))
            .unwrap_or(0);
        self.pts.retain(|&i| i < points);
    }

    /// Ctrl+A: everything visible in the active mode.
    pub fn select_all(&mut self) {
        let ids = fhs_core::pick::visible_ids(self.material(), self.mode.kind());
        if !ids.is_empty() {
            self.set_sel(Some(self.mode.kind()), ids, false);
        }
    }

    /// Esc: one level up — points → spline → card, modifier → strand → card → nothing.
    pub fn escape(&mut self) {
        match self.sel.kind {
            Some(NodeKind::Spline) => {
                if self.pts.is_empty() {
                    self.set_sel(Some(NodeKind::Card), self.sel_cards(), false);
                } else {
                    self.pts.clear();
                }
            }
            Some(NodeKind::Modifier) => {
                self.set_sel(Some(NodeKind::Strand), self.sel_strands(), false);
            }
            Some(NodeKind::Strand) => {
                self.set_sel(Some(NodeKind::Card), self.sel_cards(), false);
            }
            Some(NodeKind::Card) => self.clear_sel(),
            None => {}
        }
    }

    // ------------------------------------------------------------------ commands

    fn after_command(&mut self, cmd: &Command, outcome: Outcome) {
        // A strand preset dropped onto a strand changes that strand and keeps the selection.
        let keeps_selection =
            matches!(cmd, Command::PresetApplyStrand { .. }) && outcome.created.is_empty();
        if let (Some(nodes), false) = (outcome.selection, keeps_selection) {
            match nodes.first() {
                Some(first) => {
                    let kind = first.kind;
                    self.set_sel(Some(kind), nodes.into_iter().map(|n| n.id).collect(), false);
                }
                None => self.clear_sel(),
            }
        }
        self.fix_sel();
    }

    /// Applies a command as one undo step. A failure becomes a message and changes nothing.
    pub fn apply(&mut self, cmd: &Command) -> bool {
        match self.editor.apply(cmd) {
            Ok(outcome) => {
                self.after_command(cmd, outcome);
                true
            }
            Err(error) => {
                self.warn(error.to_string());
                false
            }
        }
    }

    /// Like [`Session::apply`]; consecutive calls with the same key are one undo step
    /// (a slider drag, typing into a number field).
    pub fn apply_coalesced(&mut self, key: &str, cmd: &Command) -> bool {
        match self.editor.apply_coalesced(key, cmd) {
            Ok(outcome) => {
                self.after_command(cmd, outcome);
                true
            }
            Err(error) => {
                self.warn(error.to_string());
                false
            }
        }
    }

    /// Applies several commands as one undo step.
    fn apply_all(&mut self, cmds: &[Command]) -> bool {
        self.editor.begin_gesture();
        let ok = cmds.iter().all(|cmd| self.apply(cmd));
        if ok {
            self.editor.end_gesture();
        } else {
            self.editor.cancel_gesture();
        }
        ok
    }

    pub fn undo(&mut self) {
        if self.editor.undo() {
            self.fix_sel();
        } else {
            self.info(tr().note_nothing_to_undo);
        }
    }

    pub fn redo(&mut self) {
        if self.editor.redo() {
            self.fix_sel();
        } else {
            self.info(tr().note_nothing_to_redo);
        }
    }

    // ------------------------------------------------------------------ properties

    /// The command that sets `props` on a target of the tabs. `None` if nothing is selected
    /// that the target stands for.
    fn prop_command(&self, target: &PropTarget, props: Props) -> Option<Command> {
        let non_empty = |ids: Vec<String>| (!ids.is_empty()).then_some(ids);
        Some(match target {
            // The grid belongs to the project; a layout would go to the active material ID.
            PropTarget::Doc => Command::DocumentSet {
                props,
                material: Some(self.active_id()),
            },
            PropTarget::Bake => Command::BakeSet { props },
            PropTarget::Card => Command::CardSet {
                ids: non_empty(self.sel_cards())?,
                props,
            },
            PropTarget::Strand => Command::StrandSet {
                ids: non_empty(self.sel_strands())?,
                props,
                // Only has an effect when the position is set: Border keeps the strand in
                // its card.
                clamp_to_card: self.snap_border,
            },
            PropTarget::Color => Command::StrandSet {
                ids: non_empty(self.color_targets())?,
                props,
                clamp_to_card: false,
            },
            PropTarget::Spline => Command::SplineSet {
                ids: non_empty(self.sel.ids_of(NodeKind::Spline).to_vec())?,
                props,
            },
            PropTarget::Point => Command::SplineSetPointProps {
                id: self.prim_spline()?,
                indices: (!self.pts.is_empty()).then(|| self.pts.clone())?,
                props,
                clamp_to_card: false,
            },
            PropTarget::Modifier(id) => Command::ModifierSet {
                ids: vec![id.clone()],
                props,
            },
        })
    }

    /// Sets one property on every element the target stands for (`IN-4`). With `coalesce`
    /// consecutive changes of the same property are one undo step.
    pub fn set_prop(
        &mut self,
        target: &PropTarget,
        key: &str,
        value: impl Into<Value>,
        coalesce: bool,
    ) -> bool {
        let Some(cmd) = self.prop_command(target, one(key, value)) else {
            return false;
        };
        if coalesce {
            self.apply_coalesced(&format!("{target:?}:{key}"), &cmd)
        } else {
            self.apply(&cmd)
        }
    }

    /// Sets one property inside a running gesture (curve widgets): no undo step of its own,
    /// errors are only logged.
    pub fn set_prop_in_gesture(&mut self, target: &PropTarget, key: &str, value: impl Into<Value>) {
        if let Some(cmd) = self.prop_command(target, one(key, value)) {
            if let Err(error) = self.editor.apply(&cmd) {
                log::warn!("{key}: {error}");
            }
        }
    }

    fn slider_key(&self, target: &PropTarget, key: &str) -> String {
        let id = match target {
            PropTarget::Doc | PropTarget::Bake => String::new(),
            PropTarget::Card => self.prim_card().unwrap_or_default(),
            PropTarget::Strand => self.prim_strand().unwrap_or_default(),
            PropTarget::Color => self.color_targets().pop().unwrap_or_default(),
            PropTarget::Spline => self.prim_spline().unwrap_or_default(),
            PropTarget::Point => format!(
                "{}#{}",
                self.prim_spline().unwrap_or_default(),
                self.pts.last().copied().unwrap_or(0)
            ),
            PropTarget::Modifier(id) => id.clone(),
        };
        format!("{id}:{key}")
    }

    /// End of the slider of a property (`IN-3`): the default maximum, a typed value above
    /// it, or the current value if that is larger still.
    pub fn slider_max(&self, target: &PropTarget, key: &str, default_max: f64, value: f64) -> f64 {
        let stored = self
            .slider_max
            .get(&self.slider_key(target, key))
            .copied()
            .unwrap_or(default_max);
        let value = if value.is_finite() {
            value
        } else {
            default_max
        };
        default_max.max(stored).max(value)
    }

    /// Remembers a typed value: above the default maximum it becomes the new end of the
    /// slider, at or below it the slider returns to its default range.
    pub fn note_typed_value(&mut self, target: &PropTarget, key: &str, default_max: f64, v: f64) {
        let slot = self.slider_key(target, key);
        if v > default_max {
            self.slider_max.insert(slot, v);
        } else {
            self.slider_max.remove(&slot);
        }
    }

    // ------------------------------------------------------------------ actions

    pub fn add_card(&mut self) {
        let cmd = Command::CardAdd {
            name: None,
            frame: None,
            with_strand: true,
            material: Some(self.active_id()),
        };
        if self.apply(&cmd) {
            self.info(tr().note_card_added);
        }
    }

    /// "+ Strand": on the selected custom spline (or the spline of the selected strand),
    /// otherwise in the selected card (`OBJ-9`).
    pub fn add_strand(&mut self) {
        let spline = if self.sel.is(NodeKind::Spline) {
            self.sel_splines().pop()
        } else {
            self.prim_strand()
                .and_then(|id| self.spline_of(NodeKind::Strand, &id))
        };
        let parent = match (spline, self.prim_card()) {
            (Some(spline), _) => NodeRef::spline(spline),
            (None, Some(card)) => NodeRef::card(card),
            (None, None) => {
                self.info(tr().note_select_card_first);
                return;
            }
        };
        self.apply(&Command::StrandAdd {
            parent,
            name: None,
            props: Props::new(),
        });
    }

    pub fn add_spline(&mut self) {
        let Some(card) = self.prim_card() else {
            self.info(tr().note_select_card_first);
            return;
        };
        let cmd = Command::SplineAdd {
            card,
            name: None,
            pts: None,
        };
        if self.apply(&cmd) {
            self.info(tr().note_spline_added);
        }
    }

    /// "+ Mod": adds a modifier of the given type to every selected strand.
    pub fn add_modifier(&mut self, tag: &str) {
        let strands = self.sel_strands();
        if strands.is_empty() {
            return;
        }
        self.apply(&Command::ModifierAdd {
            strands,
            kind: tag.to_owned(),
            props: Props::new(),
        });
    }

    pub fn duplicate(&mut self) {
        if let Some(kind) = self.sel.kind {
            self.apply(&Command::Duplicate {
                kind,
                ids: self.sel.ids.clone(),
            });
        }
    }

    /// Del: the selected points of a custom spline, otherwise the selected entries.
    pub fn delete(&mut self) {
        if self.sel.is(NodeKind::Spline) && !self.pts.is_empty() {
            self.delete_points();
        } else {
            self.delete_objects();
        }
    }

    pub fn delete_objects(&mut self) {
        if let Some(kind) = self.sel.kind {
            self.apply(&Command::Delete {
                kind,
                ids: self.sel.ids.clone(),
            });
        }
    }

    pub fn delete_points(&mut self) {
        let Some(id) = self.prim_spline() else { return };
        if self.pts.is_empty() {
            return;
        }
        let cmd = Command::SplineDeletePoints {
            id,
            indices: self.pts.clone(),
        };
        if self.apply(&cmd) {
            self.pts.clear();
        }
    }

    /// Ctrl+C. Returns `false` if nothing is selected.
    pub fn copy(&mut self, quiet: bool) -> bool {
        let Some(kind) = self.sel.kind else {
            self.info(tr().note_nothing_selected);
            return false;
        };
        let Some(clip) = Clipboard::copy(self.project(), kind, &self.sel.ids) else {
            return false;
        };
        if !quiet {
            self.info(tr().note_copied(clip.len(), kind));
        }
        self.clipboard = Some(clip);
        self.clipboard_cut = false;
        true
    }

    /// Ctrl+X: copy, then delete. The paste that follows is a move (`OBJ-13`).
    pub fn cut(&mut self) {
        let (Some(kind), count) = (self.sel.kind, self.sel.ids.len()) else {
            self.info(tr().note_nothing_selected);
            return;
        };
        if self.copy(true) {
            let deleted = self.apply(&Command::Delete {
                kind,
                ids: self.sel.ids.clone(),
            });
            self.clipboard_cut = deleted;
            self.info(tr().note_cut(count, kind));
        }
    }

    /// Clipboard content that came back from the system clipboard with a paste event. What
    /// this session put there itself is already its clipboard; anything else (copied in
    /// another window of the program) replaces it and counts as copied, not as cut.
    pub fn take_system_clipboard(&mut self, clipboard: Clipboard) {
        if self.clipboard.as_ref() != Some(&clipboard) {
            self.clipboard = Some(clipboard);
            self.clipboard_cut = false;
        }
    }

    /// Ctrl+V (`OBJ-10`): modifiers into the selected strands, strands into the selected
    /// cards or custom splines, custom splines into the selected cards, cards as new cards.
    pub fn paste(&mut self) {
        let Some(clipboard) = self.clipboard.clone() else {
            self.info(tr().note_clipboard_empty);
            return;
        };
        let nodes = |ids: Vec<String>, kind: NodeKind| -> Vec<NodeRef> {
            ids.into_iter().map(|id| NodeRef::new(kind, id)).collect()
        };
        let targets = match clipboard.kind() {
            NodeKind::Modifier => nodes(self.sel_strands(), NodeKind::Strand),
            NodeKind::Strand => match self.sel.kind {
                Some(NodeKind::Spline) => nodes(self.sel_splines(), NodeKind::Spline),
                // The core puts the copies next to these strands: into their card or
                // onto their spline.
                Some(NodeKind::Strand | NodeKind::Modifier) => {
                    nodes(self.sel_strands(), NodeKind::Strand)
                }
                _ => nodes(self.sel_cards(), NodeKind::Card),
            },
            NodeKind::Spline => nodes(self.sel_cards(), NodeKind::Card),
            NodeKind::Card => Vec::new(),
        };
        let (count, kind) = (clipboard.len(), clipboard.kind());
        // Cards are pasted into the material ID the editor shows (`MAT-2`).
        let material = Some(self.active_id());
        // What was cut is moved, once: the entries keep their names. If one of them is
        // back in the project (undo after the cut), the paste makes a copy after all.
        let moved = self.clipboard_cut && !clipboard.ids().iter().any(|id| self.exists(kind, id));
        if self.apply(&Command::Paste {
            clipboard,
            targets,
            material,
            moved,
        }) {
            self.clipboard_cut = false;
            self.info(tr().note_pasted(count, kind));
        }
    }

    // ------------------------------------------------------------------ settings (OBJ-12)

    /// What the selection is, for the message of a paste that fits nothing: its kind, how
    /// many entries, and the type all selected modifiers share (if they share one).
    fn selection_summary(&self) -> Option<(NodeKind, usize, Option<ModifierType>)> {
        let kind = self.sel.kind?;
        let mut shared = None;
        if kind == NodeKind::Modifier {
            let mut types = self
                .sel
                .ids
                .iter()
                .map(|id| self.project().modifier(id).and_then(|m| m.modifier_type()));
            shared = types.next().flatten();
            if types.any(|ty| ty != shared) {
                shared = None;
            }
        }
        Some((kind, self.sel.ids.len(), shared))
    }

    fn store_settings(&mut self, settings: Settings) {
        self.system_text = Some(settings.to_json_string());
        self.settings = Some(settings);
    }

    /// Text for the system clipboard, once: the settings copied since the last call. With
    /// text there the system sends a paste event on Ctrl+Shift+V, and a second window of
    /// the program can take the settings over.
    pub fn take_system_text(&mut self) -> Option<String> {
        self.system_text.take()
    }

    /// Ctrl+Shift+C (`OBJ-12`): remembers the settings of the current entry, the one that
    /// was selected last and whose values the tabs show. The project is not touched.
    /// Returns `false` if there was nothing to copy.
    pub fn copy_settings(&mut self) -> bool {
        let texts = tr();
        let (Some(kind), Some(id)) = (self.sel.kind, self.sel.ids.last().cloned()) else {
            self.info(texts.note_nothing_selected);
            return false;
        };
        let node = NodeRef::new(kind, id);
        let Some(settings) = Settings::copy(self.project(), &node) else {
            // The only entry without settings: a modifier of a type this version does not
            // know.
            self.warn(texts.note_settings_unknown_modifier);
            return false;
        };
        let name = match kind {
            NodeKind::Card => self.project().card(&node.id).map(|c| c.name.clone()),
            NodeKind::Strand => self.project().strand(&node.id).map(|s| s.name.clone()),
            NodeKind::Spline => self.project().spline(&node.id).map(|s| s.name.clone()),
            NodeKind::Modifier => None,
        };
        self.info(texts.note_settings_copied(settings.kind(), name.as_deref()));
        self.store_settings(settings);
        true
    }

    /// "Copy Settings" in the gear menu of a material ID: its layout (ratio, orientation).
    pub fn copy_material_settings(&mut self, id: &str) {
        let Some(settings) = Settings::copy_material(self.project(), id) else {
            return;
        };
        let name = self.project().material(id).map(|m| m.name.clone());
        self.info(tr().note_settings_copied(settings.kind(), name.as_deref()));
        self.store_settings(settings);
    }

    /// `true` if the copied settings are those of a material ID (the gear menu offers
    /// "Paste Settings" then).
    pub fn has_material_settings(&self) -> bool {
        self.settings
            .as_ref()
            .is_some_and(|s| s.kind() == SettingsKind::Material)
    }

    /// Ctrl+Shift+V (`OBJ-12`): writes the copied settings over every selected entry of the
    /// same kind, as one undo step. Entries of another kind stay as they are; if none fits,
    /// nothing changes and a message says why.
    pub fn paste_settings(&mut self) {
        let texts = tr();
        let Some(settings) = self.settings.clone() else {
            self.info(texts.note_settings_none);
            return;
        };
        let source = settings.kind();
        if source == SettingsKind::Material {
            self.warn(texts.note_settings_material_hint);
            return;
        }
        let Some((kind, count, shared)) = self.selection_summary() else {
            self.warn(texts.note_settings_no_target(source));
            return;
        };
        let targets: Vec<NodeRef> = self
            .sel
            .ids
            .iter()
            .map(|id| NodeRef::new(kind, id.clone()))
            .collect();
        let fitting = targets
            .iter()
            .filter(|target| settings.fits(self.project(), target))
            .count();
        if fitting == 0 {
            self.warn(texts.note_settings_mismatch(source, kind, count, shared));
            return;
        }
        let cmd = Command::SettingsPaste {
            settings,
            targets,
            materials: Vec::new(),
        };
        match self.editor.apply(&cmd) {
            Ok(outcome) => {
                let skipped = outcome.skipped.len();
                self.after_command(&cmd, outcome);
                if skipped == 0 {
                    self.info(texts.note_settings_pasted(source, fitting));
                } else {
                    self.warn(texts.note_settings_partial(source, fitting, skipped));
                }
            }
            Err(error) => self.warn(error.to_string()),
        }
    }

    /// "Paste Settings" in the gear menu of a material ID: the copied layout goes to it.
    pub fn paste_material_settings(&mut self, id: &str) {
        let Some(settings) = self
            .settings
            .clone()
            .filter(|_| self.has_material_settings())
        else {
            return;
        };
        let name = self.project().material(id).map(|m| m.name.clone());
        if self.apply(&Command::SettingsPaste {
            settings,
            targets: Vec::new(),
            materials: vec![id.to_owned()],
        }) {
            self.info(tr().note_settings_pasted_material(name.as_deref().unwrap_or(id)));
        }
    }

    pub fn mirror(&mut self) {
        let ids = self.sel_cards();
        if ids.is_empty() {
            self.info(tr().note_select_card_first);
            return;
        }
        self.apply(&Command::CardMirror { ids, mirror: None });
    }

    pub fn rotate_cards(&mut self, degrees: f64) {
        let ids = self.sel_cards();
        if !ids.is_empty() {
            self.apply(&Command::CardRotate { ids, degrees });
        }
    }

    /// "Fit to mesh UV island" (`OBJ-3`).
    pub fn fit_to_island(&mut self, islands: &[IslandQuad]) {
        let ids = self.sel_cards();
        if ids.is_empty() {
            return;
        }
        if islands.is_empty() {
            self.info(tr().note_no_islands);
            return;
        }
        let cmd = Command::CardFitToIsland {
            ids,
            islands: islands.to_vec(),
        };
        if self.apply(&cmd) {
            self.info(tr().note_fitted);
        }
    }

    pub fn center_strands(&mut self) {
        let ids = self.sel_strands();
        if !ids.is_empty() {
            self.apply(&Command::StrandCenter { ids });
        }
    }

    pub fn fit_strands_u(&mut self) {
        let ids = self.sel_strands();
        if !ids.is_empty() {
            self.apply(&Command::StrandFitU { ids });
        }
    }

    pub fn fit_strands_v(&mut self) {
        let ids = self.sel_strands();
        if !ids.is_empty() {
            self.apply(&Command::StrandFitV { ids });
        }
    }

    /// "Random" next to the seed.
    pub fn randomize_seed(&mut self) {
        self.set_prop(&PropTarget::Strand, "seed", random_seed(), false);
    }

    fn visible(&self, kind: NodeKind, id: &str) -> Option<bool> {
        let p = self.project();
        match kind {
            NodeKind::Card => p.card(id).map(|c| c.visible),
            NodeKind::Strand => p.strand(id).map(|s| s.visible),
            NodeKind::Spline => p.spline(id).map(|s| s.visible),
            NodeKind::Modifier => p.modifier(id).map(|m| m.visible),
        }
    }

    /// H: shows or hides the selection; the last selected entry decides the direction.
    /// Returns `false` if nothing is selected.
    pub fn toggle_visible(&mut self) -> bool {
        let Some(kind) = self.sel.kind else {
            return false;
        };
        let Some(visible) = self.sel.ids.last().and_then(|id| self.visible(kind, id)) else {
            return false;
        };
        self.apply(&Command::SetVisible {
            kind,
            ids: self.sel.ids.clone(),
            visible: !visible,
        })
    }

    /// The eye of an outliner row.
    pub fn toggle_visible_of(&mut self, kind: NodeKind, id: &str) {
        if let Some(visible) = self.visible(kind, id) {
            self.apply(&Command::SetVisible {
                kind,
                ids: vec![id.to_owned()],
                visible: !visible,
            });
        }
    }

    /// Alt+H for the project. Returns `true` if something was hidden.
    pub fn unhide_all(&mut self) -> bool {
        let before = self.editor.revision();
        self.apply(&Command::ShowAll);
        self.editor.revision() != before
    }

    /// The lock of a strand row (`OBJ-5`).
    pub fn toggle_lock(&mut self, id: &str) {
        if let Some(lock) = self.project().strand(id).map(|s| s.lock) {
            self.apply(&Command::StrandSet {
                ids: vec![id.to_owned()],
                props: one("lock", !lock),
                clamp_to_card: false,
            });
        }
    }

    pub fn rename(&mut self, kind: NodeKind, id: &str, name: &str) {
        let name = name.trim();
        let current = match kind {
            NodeKind::Card => self.project().card(id).map(|c| c.name.clone()),
            NodeKind::Strand => self.project().strand(id).map(|s| s.name.clone()),
            NodeKind::Spline => self.project().spline(id).map(|s| s.name.clone()),
            NodeKind::Modifier => None,
        };
        if name.is_empty() || current.as_deref() == Some(name) || current.is_none() {
            return;
        }
        self.apply(&Command::Rename {
            kind,
            id: id.to_owned(),
            name: name.to_owned(),
        });
    }

    /// Strand rows dropped onto a card, a custom spline or another strand (`OBJ-9`).
    pub fn move_strands(&mut self, ids: Vec<String>, target: NodeRef) {
        let count = ids.len();
        let onto_spline = match target.kind {
            NodeKind::Spline => true,
            NodeKind::Strand => self.spline_of(NodeKind::Strand, &target.id).is_some(),
            _ => false,
        };
        if target.kind == NodeKind::Strand && ids.contains(&target.id) {
            return;
        }
        if self.apply(&Command::StrandMove { ids, target }) {
            self.info(tr().note_strands_moved(count, onto_spline));
        }
    }

    pub fn move_modifier(&mut self, id: &str, index: usize) {
        self.apply(&Command::ModifierMove {
            id: id.to_owned(),
            index,
        });
    }

    /// Deletes one modifier from the Mods tab; a selection of modifiers keeps the others.
    pub fn delete_modifier(&mut self, id: &str) {
        let remaining: Vec<String> = self
            .sel
            .ids_of(NodeKind::Modifier)
            .iter()
            .filter(|i| i.as_str() != id)
            .cloned()
            .collect();
        let was_mod_selection = self.sel.is(NodeKind::Modifier);
        let parent = self
            .project()
            .strand_of_modifier(id)
            .map(|strand| strand.id.clone());
        if self
            .editor
            .apply(&Command::delete(NodeKind::Modifier, &[id]))
            .is_err()
        {
            return;
        }
        if was_mod_selection {
            if remaining.is_empty() {
                self.set_sel(Some(NodeKind::Strand), parent.into_iter().collect(), true);
            } else {
                self.set_sel(Some(NodeKind::Modifier), remaining, true);
            }
        }
        self.fix_sel();
    }

    // ------------------------------------------------------------------ custom splines

    pub fn spline_auto_tangents(&mut self) {
        let cmds: Vec<Command> = self
            .sel_splines()
            .into_iter()
            .map(|id| Command::SplineAutoTangents { id, indices: None })
            .collect();
        if !cmds.is_empty() {
            self.apply_all(&cmds);
        }
    }

    pub fn spline_straighten(&mut self) {
        let ids = self.sel_splines();
        if !ids.is_empty() {
            self.apply(&Command::SplineStraighten { ids });
        }
    }

    pub fn spline_reverse(&mut self) {
        let ids = self.sel_splines();
        if !ids.is_empty() && self.apply(&Command::SplineReverse { ids }) {
            self.pts.clear();
        }
    }

    /// "Auto tangent" for the selected points.
    pub fn point_auto_tangent(&mut self) {
        let Some(id) = self.prim_spline() else { return };
        if !self.pts.is_empty() {
            self.apply(&Command::SplineAutoTangents {
                id,
                indices: Some(self.pts.clone()),
            });
        }
    }

    // ------------------------------------------------------------------ presets

    fn save_presets(&self) {
        let Some(path) = self.presets_path.clone() else {
            return;
        };
        let library = self.presets.clone();
        let saves = Arc::clone(&self.preset_saves);
        let turn = saves.started.fetch_add(1, Ordering::Relaxed) + 1;
        // Never on the UI thread; a failure only reaches the log, like the settings.
        let spawned = std::thread::Builder::new()
            .name("presets save".into())
            .spawn(move || {
                // One save at a time, and never an older state over a newer one.
                let mut written = saves.written.lock().unwrap_or_else(PoisonError::into_inner);
                if *written > turn {
                    return;
                }
                match library.save(&path) {
                    Ok(()) => {
                        *written = turn;
                        log::info!("Presets gespeichert: {}", path.display());
                    }
                    Err(error) => log::warn!("Presets nicht gespeichert: {error}"),
                }
            });
        if let Err(error) = spawned {
            log::warn!("Presets: Speicher-Thread nicht gestartet: {error}");
        }
    }

    /// A preset dropped onto an entry, in the UV space or in the outliner (`OBJ-11`).
    /// Dropped onto a selected entry it applies to the whole selection.
    pub fn apply_preset(&mut self, preset: PresetRef, target: &NodeRef) {
        // A modifier row stands for its strand.
        let target = if target.kind == NodeKind::Modifier {
            match self
                .project()
                .strand_of_modifier(&target.id)
                .map(|strand| strand.id.clone())
            {
                Some(strand) => NodeRef::strand(strand),
                None => return,
            }
        } else {
            target.clone()
        };
        let in_selection = self.sel.contains(target.kind, &target.id);
        let targets: Vec<NodeRef> = if in_selection {
            let ids = match target.kind {
                NodeKind::Card => self.sel_cards(),
                NodeKind::Spline => self.sel_splines(),
                _ => self.sel_strands(),
            };
            ids.into_iter()
                .map(|id| NodeRef::new(target.kind, id))
                .collect()
        } else {
            vec![target.clone()]
        };
        match preset {
            PresetRef::Color(index) => {
                let Some(preset) = self.presets.colors.get(index).cloned() else {
                    return;
                };
                self.apply_color_values(index, &preset.name, preset.v, targets);
            }
            PresetRef::Strand(index) => {
                let Some(preset) = self.presets.strands.get(index).cloned() else {
                    return;
                };
                let new_strand = matches!(target.kind, NodeKind::Card | NodeKind::Spline);
                let count = targets.len();
                let cmd = Command::PresetApplyStrand {
                    name: preset.name.clone(),
                    shape: preset.v,
                    targets,
                };
                if self.apply(&cmd) {
                    // The command selects the strands it changed or created: from now on
                    // this is their current strand preset (`OBJ-14`).
                    for strand in self.sel_strands() {
                        self.strand_preset_of.insert(strand, index);
                    }
                    self.info(tr().note_strand_preset(&preset.name, count, new_strand));
                }
            }
        }
    }

    /// The strands a target of a colour preset stands for: a strand itself, all strands of
    /// a card, all strands on a custom spline.
    fn strands_of(&self, target: &NodeRef) -> Vec<String> {
        let p = self.project();
        match target.kind {
            NodeKind::Strand => vec![target.id.clone()],
            NodeKind::Card => p
                .card(&target.id)
                .map(|c| c.all_strands().map(|s| s.id.clone()).collect())
                .unwrap_or_default(),
            NodeKind::Spline => p
                .spline(&target.id)
                .map(|sp| sp.strands.iter().map(|s| s.id.clone()).collect())
                .unwrap_or_default(),
            NodeKind::Modifier => p
                .strand_of_modifier(&target.id)
                .map(|s| vec![s.id.clone()])
                .unwrap_or_default(),
        }
    }

    fn apply_color_values(
        &mut self,
        index: usize,
        name: &str,
        values: ColorValues,
        targets: Vec<NodeRef>,
    ) {
        let strands: Vec<String> = targets.iter().flat_map(|t| self.strands_of(t)).collect();
        // The two colours of the preset count as used (`COL-6`). The tip goes first, so
        // that the root colour ends up on top of the list, like in the tab.
        // A pigment preset (`COL-7`) brings its dye and its tints, unless they are white
        // ("none"); the colour of the pigment itself is nothing a colour field can take.
        let used: Vec<[u8; 3]> = match values.mode() {
            Some(fhs_core::ColorMode::Melanin) => {
                [&values.tint_tip, &values.tint_root, &values.dye]
                    .into_iter()
                    .filter_map(|color| color.as_deref().and_then(fhs_core::color::parse_hex_color))
                    .filter(|color| *color != [255, 255, 255])
                    .collect()
            }
            _ => [&values.col_tip, &values.col_root]
                .into_iter()
                .filter_map(|color| color.as_deref().and_then(fhs_core::color::parse_hex_color))
                .collect(),
        };
        if self.apply(&Command::PresetApplyColor { values, targets }) {
            // From now on this is the current preset of these strands (`COL-4`).
            for strand in strands {
                self.color_preset_of.insert(strand, index);
            }
            self.used_colors.extend(used);
            self.info(tr().note_color_preset(name));
        }
    }

    /// The colours applied colour presets brought since the last call, oldest first: the
    /// application puts them into the list of the colours used last (`COL-6`).
    pub fn take_used_colors(&mut self) -> Vec<[u8; 3]> {
        std::mem::take(&mut self.used_colors)
    }

    /// The current colour preset of the Color tab (`COL-4`): the one applied last to the
    /// strand whose values the tab shows. `None` if none was applied to it since the
    /// project was opened, or if that preset was deleted.
    pub fn current_color_preset(&self) -> Option<usize> {
        let strand = self.color_targets().pop()?;
        self.color_preset_of
            .get(&strand)
            .copied()
            .filter(|index| *index < self.presets.colors.len())
    }

    /// `true` if the colours the Color tab shows are not those of the current preset any
    /// more: "Update Preset" would change it.
    pub fn color_preset_differs(&self) -> bool {
        let Some(index) = self.current_color_preset() else {
            return false;
        };
        let strand = self
            .color_targets()
            .pop()
            .and_then(|id| self.project().strand(&id).cloned());
        match (strand, self.presets.colors.get(index)) {
            (Some(strand), Some(preset)) => {
                // A preset that holds only some fields (the built-in ones: two colours)
                // would get all of them: that counts only if one it holds has changed.
                preset.v.differs_from(&strand)
            }
            _ => false,
        }
    }

    /// "Update Preset" (`COL-4`): writes the colours the Color tab shows into the current
    /// preset. The project is not changed (presets belong to the program): no undo step.
    /// Returns `false` if there is no current preset.
    pub fn update_color_preset(&mut self) -> bool {
        let Some(index) = self.current_color_preset() else {
            self.info(tr().note_no_current_preset);
            return false;
        };
        let Some(strand) = self
            .color_targets()
            .pop()
            .and_then(|id| self.project().strand(&id).cloned())
        else {
            return false;
        };
        let Some(name) = self
            .presets
            .update_color(index, &strand)
            .map(|preset| preset.name.clone())
        else {
            return false;
        };
        self.save_presets();
        self.info(tr().note_preset_updated(&name));
        true
    }

    /// The strand whose shape the Strand tab shows.
    fn shown_strand(&self) -> Option<fhs_core::Strand> {
        self.prim_strand()
            .and_then(|id| self.project().strand(&id).cloned())
    }

    /// The current strand preset of the Strand tab (`OBJ-14`): the one applied last to the
    /// strand the tab shows. `None` if none was applied to it since the project was
    /// opened, or if that preset was deleted.
    pub fn current_strand_preset(&self) -> Option<usize> {
        let strand = self.prim_strand()?;
        self.strand_preset_of
            .get(&strand)
            .copied()
            .filter(|index| *index < self.presets.strands.len())
    }

    /// `true` if shape or modifiers of the strand the tab shows are not those of the
    /// current strand preset any more: "Update Preset" would change it.
    pub fn strand_preset_differs(&self) -> bool {
        let Some(index) = self.current_strand_preset() else {
            return false;
        };
        match (self.shown_strand(), self.presets.strands.get(index)) {
            (Some(strand), Some(preset)) => preset.v.differs_from(&strand),
            _ => false,
        }
    }

    /// "Update Preset" of the Strand tab (`OBJ-14`): writes shape and modifier stack of the
    /// strand the tab shows into the current strand preset. No undo step: presets belong
    /// to the program. Returns `false` if there is no current preset.
    pub fn update_strand_preset(&mut self) -> bool {
        let Some(index) = self.current_strand_preset() else {
            self.info(tr().note_no_current_strand_preset);
            return false;
        };
        let Some(strand) = self.shown_strand() else {
            return false;
        };
        let Some(name) = self
            .presets
            .update_strand(index, &strand)
            .map(|preset| preset.name.clone())
        else {
            return false;
        };
        self.save_presets();
        self.info(tr().note_preset_updated(&name));
        true
    }

    /// Click on a colour preset: applies it to the strands the Color tab edits.
    pub fn click_color_preset(&mut self, index: usize) {
        let Some(preset) = self.presets.colors.get(index).cloned() else {
            return;
        };
        let targets: Vec<NodeRef> = self
            .color_targets()
            .into_iter()
            .map(NodeRef::strand)
            .collect();
        if targets.is_empty() {
            self.info(tr().note_preset_needs_selection);
            return;
        }
        self.apply_color_values(index, &preset.name, preset.v, targets);
    }

    /// Click on a strand preset: a selected card or spline gets a new strand, selected
    /// strands take over shape and modifiers.
    pub fn click_strand_preset(&mut self, index: usize) {
        let target = match self.sel.kind {
            Some(kind @ (NodeKind::Card | NodeKind::Spline)) => {
                self.sel.ids.last().map(|id| NodeRef::new(kind, id.clone()))
            }
            _ => self.prim_strand().map(NodeRef::strand),
        };
        match target {
            Some(target) => self.apply_preset(PresetRef::Strand(index), &target),
            None => self.info(tr().note_preset_needs_selection),
        }
    }

    pub fn save_color_preset(&mut self, name: &str) {
        let Some(strand) = self
            .color_targets()
            .pop()
            .and_then(|id| self.project().strand(&id).cloned())
        else {
            return;
        };
        let index = self.presets.add_color(name, &strand);
        let name = self.presets.colors[index].name.clone();
        // The new preset holds the colours of this strand: it is its current one now.
        self.color_preset_of.insert(strand.id.clone(), index);
        self.save_presets();
        self.info(tr().note_preset_saved(&name));
    }

    pub fn save_strand_preset(&mut self, name: &str) {
        let Some(strand) = self
            .prim_strand()
            .and_then(|id| self.project().strand(&id).cloned())
        else {
            return;
        };
        let index = self.presets.add_strand(name, &strand);
        let name = self.presets.strands[index].name.clone();
        // The new preset holds the shape of this strand: it is its current one now.
        self.strand_preset_of.insert(strand.id.clone(), index);
        self.save_presets();
        self.info(tr().note_preset_saved(&name));
    }

    pub fn delete_preset(&mut self, preset: PresetRef) {
        let removed = match preset {
            PresetRef::Color(i) => self.presets.remove_color(i).is_some(),
            PresetRef::Strand(i) => self.presets.remove_strand(i).is_some(),
        };
        if removed {
            // The deleted preset is nobody's current one any more; those behind it moved
            // up one place.
            let (current, gone) = match preset {
                PresetRef::Color(gone) => (&mut self.color_preset_of, gone),
                PresetRef::Strand(gone) => (&mut self.strand_preset_of, gone),
            };
            current.retain(|_, index| *index != gone);
            for index in current.values_mut() {
                if *index > gone {
                    *index -= 1;
                }
            }
            self.save_presets();
        }
    }
}

/// Value of a JSON property as a number (tabs read the primary element through this).
pub fn number_of(value: &Value, key: &str) -> f64 {
    value.get(key).and_then(Value::as_f64).unwrap_or(0.0)
}

/// Builds the nested object for one channel switch or suffix of the bake settings.
pub fn channel_prop(channel: fhs_core::Channel, value: impl Into<Value>) -> Value {
    json!({ channel.key(): value.into() })
}

#[cfg(test)]
#[path = "session_tests.rs"]
mod tests;
