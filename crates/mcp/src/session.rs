//! The state one client works on: the project with its undo history, the file it belongs to
//! and the preset library of the program.

use std::path::{Path, PathBuf};

use fhs_core::{Editor, NodeRef, PresetLibrary, Project, ProjectError};

/// Project name used where there is no file yet (`{project}` in the export name pattern).
pub const UNTITLED: &str = "Untitled";

/// What the MCP tools and headless commands work on.
///
/// All fields are public on purpose: in the GUI (`--mcp-port`) the application owns this
/// state and the service only borrows it for the duration of one request. An application
/// that keeps its `Editor` elsewhere can move it in and out with `std::mem::take`
/// (`Editor` implements `Default`), which copies nothing.
#[derive(Debug, Clone)]
pub struct Session {
    /// The project and its undo history. A tool call that changes the project is one undo
    /// step; compare `editor.revision()` before and after a request to see whether anything
    /// has to be redrawn.
    pub editor: Editor,
    /// The project file; `None` for a project that has not been saved yet.
    pub path: Option<PathBuf>,
    /// Colour and strand presets (`OBJ-11`). They belong to the program, not to the project.
    pub presets: PresetLibrary,
    /// Where `preset_save` stores the library. `None`: presets live only in this session.
    pub presets_path: Option<PathBuf>,
    /// The selection the mockup would show after the last changing tool call
    /// (`Outcome::selection` of the core). A GUI may `take()` it and select these entries;
    /// nothing in this crate reads it.
    pub selection_hint: Option<Vec<NodeRef>>,
    /// Id of the active material ID: the one tools work on that are not told which
    /// (`MAT-9`). `None` is the first one. Next to a window it is the material ID the UV
    /// editor shows; the tool `material_select` changes it.
    pub active_material: Option<String>,
}

impl Default for Session {
    fn default() -> Self {
        Self::new(Project::new_empty())
    }
}

impl Session {
    /// A session with an unsaved project and the built-in presets.
    pub fn new(project: Project) -> Self {
        Self::with_editor(Editor::new(project), None)
    }

    /// A session around an existing editor (the GUI's own).
    pub fn with_editor(editor: Editor, path: Option<PathBuf>) -> Self {
        Self {
            editor,
            path,
            presets: PresetLibrary::defaults(),
            presets_path: None,
            selection_hint: None,
            active_material: None,
        }
    }

    /// Index of the active material ID: the one named by `active_material` if it still
    /// exists, otherwise the first.
    pub fn active_material_index(&self) -> usize {
        self.active_material
            .as_deref()
            .and_then(|id| self.project().material_index(id))
            .unwrap_or(0)
    }

    /// Loads a project file.
    pub fn open(path: impl AsRef<Path>) -> Result<Self, ProjectError> {
        let path = path.as_ref();
        let project = Project::load(path)?;
        Ok(Self::with_editor(
            Editor::new(project),
            Some(path.to_owned()),
        ))
    }

    /// Uses the preset file of the program: loads it and the overrides file next to it (a
    /// missing file means the built-in presets) and lets `preset_save` write to them.
    pub fn with_presets_file(mut self, path: impl AsRef<Path>) -> Result<Self, ProjectError> {
        let path = path.as_ref();
        self.presets = PresetLibrary::load_or_default(path)?;
        self.presets_path = Some(path.to_owned());
        Ok(self)
    }

    /// A copy with the current project but without the undo history.
    ///
    /// For running a long, read-only tool call (see `tools::BACKGROUND_TOOLS`) on another
    /// thread while the owner of the session goes on: the copy is cheap, and whatever the
    /// call does to it is thrown away.
    pub fn snapshot(&self) -> Self {
        Self {
            editor: Editor::new(self.project().clone()),
            path: self.path.clone(),
            presets: self.presets.clone(),
            presets_path: None,
            selection_hint: None,
            active_material: self.active_material.clone(),
        }
    }

    pub fn project(&self) -> &Project {
        self.editor.project()
    }

    /// Name of the project for file names: the file name without `.fhs.json` (or `.json`).
    pub fn project_name(&self) -> String {
        self.path
            .as_deref()
            .map_or_else(|| UNTITLED.to_owned(), project_name_of)
    }
}

/// Name of a project file without its extension: `D:/Hair/LongHair_A.fhs.json` → `LongHair_A`.
pub fn project_name_of(path: &Path) -> String {
    let Some(file) = path.file_name().map(|n| n.to_string_lossy().into_owned()) else {
        return UNTITLED.to_owned();
    };
    let lower = file.to_lowercase();
    let stem_len = [".fhs.json", ".json", ".fhs"]
        .iter()
        .find(|ext| lower.ends_with(**ext))
        .map_or(file.len(), |ext| file.len() - ext.len());
    // The extensions are ASCII, so cutting them off stays on a character boundary even if
    // lowercasing changed the length of other characters; fall back to the whole name if not.
    match file.get(..stem_len) {
        Some(stem) if !stem.is_empty() => stem.to_owned(),
        _ => file,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn project_name_drops_the_extension() {
        assert_eq!(
            project_name_of(Path::new("D:/Hair/LongHair_A.fhs.json")),
            "LongHair_A"
        );
        assert_eq!(project_name_of(Path::new("fringe.JSON")), "fringe");
        assert_eq!(project_name_of(Path::new("a.b.txt")), "a.b.txt");
        assert_eq!(project_name_of(Path::new(".json")), ".json");
        assert_eq!(Session::default().project_name(), UNTITLED);
    }
}
