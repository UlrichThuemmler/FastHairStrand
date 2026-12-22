//! The editing session: a project with undo and redo (`UV-14`).
//!
//! Undo keeps snapshots of the whole project, like the mockup; projects are small. What makes
//! one undo step:
//!
//! - [`Editor::apply`]: one command, one step.
//! - [`Editor::apply_coalesced`]: consecutive calls with the same key are one step. This is for
//!   value fields and sliders that send a command per change; the front end calls
//!   [`Editor::break_coalescing`] when the interaction ends (pointer released, field left, or
//!   a pause of about 0.7 s as in the mockup).
//! - [`Editor::begin_gesture`] … [`Editor::end_gesture`]: everything in between is one step,
//!   whatever commands are used. This is for mouse drags. A drag usually computes its result
//!   from the state at its start: [`Editor::gesture_origin`] gives that state, and
//!   [`Editor::restart_gesture`] returns to it, so each pointer move can apply one command
//!   with the total movement instead of accumulating small ones.
//!
//! Commands that change nothing leave no undo step. A command that fails leaves the project
//! exactly as it was.

use crate::commands::{apply, Command, CommandError, Outcome};
use crate::model::{NodeKind, NodeRef, Project};

/// Default number of undo steps (the specification asks for at least 100).
pub const DEFAULT_UNDO_LIMIT: usize = 100;

/// A project being edited.
#[derive(Debug, Clone)]
pub struct Editor {
    project: Project,
    undo: Vec<Project>,
    redo: Vec<Project>,
    limit: usize,
    /// Key of the running coalesced interaction and whether it has recorded its undo step.
    coalesce: Option<(String, bool)>,
    gesture: Option<Project>,
    revision: u64,
    saved_revision: u64,
}

impl Default for Editor {
    fn default() -> Self {
        Self::new(Project::new_empty())
    }
}

impl Editor {
    pub fn new(project: Project) -> Self {
        Self {
            project,
            undo: Vec::new(),
            redo: Vec::new(),
            limit: DEFAULT_UNDO_LIMIT,
            coalesce: None,
            gesture: None,
            revision: 0,
            saved_revision: 0,
        }
    }

    pub fn project(&self) -> &Project {
        &self.project
    }

    /// Counts every change of the project, including undo, redo and the steps of a gesture.
    /// A renderer compares it with the revision it last drew.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// `true` if the project differs from the last [`Editor::mark_saved`] (or from the project
    /// the editor started with).
    pub fn is_modified(&self) -> bool {
        self.revision != self.saved_revision
    }

    pub fn mark_saved(&mut self) {
        self.saved_revision = self.revision;
    }

    /// Replaces the project and forgets the history (opening another file).
    pub fn replace_project(&mut self, project: Project) {
        *self = Self {
            limit: self.limit,
            revision: self.revision + 1,
            ..Self::new(project)
        };
        self.saved_revision = self.revision;
    }

    pub fn undo_len(&self) -> usize {
        self.undo.len()
    }

    pub fn redo_len(&self) -> usize {
        self.redo.len()
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty() || self.gesture_changed()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    /// Sets how many undo steps are kept (at least 1).
    pub fn set_undo_limit(&mut self, limit: usize) {
        self.limit = limit.max(1);
        self.trim();
    }

    fn trim(&mut self) {
        if self.undo.len() > self.limit {
            let excess = self.undo.len() - self.limit;
            self.undo.drain(..excess);
        }
    }

    fn push_undo(&mut self, before: Project) {
        self.undo.push(before);
        self.trim();
        self.redo.clear();
    }

    /// Applies a command as one undo step. Inside a gesture it becomes part of the gesture.
    pub fn apply(&mut self, cmd: &Command) -> Result<Outcome, CommandError> {
        self.coalesce = None;
        self.run(cmd, true).map(|(outcome, _)| outcome)
    }

    /// Applies a command; consecutive calls with the same `key` share one undo step.
    /// A typical key is target and property, e.g. `"strand:count"`.
    pub fn apply_coalesced(&mut self, key: &str, cmd: &Command) -> Result<Outcome, CommandError> {
        // Merge only into a step that this run itself has recorded, never into an older one.
        let has_step = matches!(&self.coalesce, Some((k, true)) if k == key);
        let (outcome, changed) = self.run(cmd, !has_step)?;
        self.coalesce = Some((
            key.to_owned(),
            has_step || (changed && self.gesture.is_none()),
        ));
        Ok(outcome)
    }

    /// Ends a run of coalesced commands: the next one starts a new undo step.
    pub fn break_coalescing(&mut self) {
        self.coalesce = None;
    }

    /// Runs a command with rollback. Returns the outcome and whether the project changed.
    fn run(&mut self, cmd: &Command, new_step: bool) -> Result<(Outcome, bool), CommandError> {
        let before = self.project.clone();
        match apply(&mut self.project, cmd) {
            Ok(outcome) => {
                let changed = self.project != before;
                if changed {
                    self.revision += 1;
                    if self.gesture.is_none() && new_step {
                        self.push_undo(before);
                    } else if self.gesture.is_none() {
                        // Merged into the previous step, but the project moved on: redo is stale.
                        self.redo.clear();
                    }
                }
                Ok((outcome, changed))
            }
            Err(e) => {
                self.project = before;
                Err(e)
            }
        }
    }

    /// Changes the project directly as one undo step, for the rare change no command covers.
    /// Prefer commands: they are what the MCP server exposes.
    pub fn edit<R>(&mut self, f: impl FnOnce(&mut Project) -> R) -> R {
        self.coalesce = None;
        let before = self.project.clone();
        let result = f(&mut self.project);
        if self.project != before {
            self.revision += 1;
            if self.gesture.is_none() {
                self.push_undo(before);
            }
        }
        result
    }

    /// Expands or collapses an outliner row. This is view state: no undo step, and the
    /// project does not count as modified.
    pub fn set_open(&mut self, node: &NodeRef, open: bool) {
        let flag = match node.kind {
            NodeKind::Card => self.project.card_mut(&node.id).map(|c| &mut c.open),
            NodeKind::Strand => self.project.strand_mut(&node.id).map(|s| &mut s.open),
            NodeKind::Spline => self.project.spline_mut(&node.id).map(|s| &mut s.open),
            NodeKind::Modifier => None,
        };
        if let Some(flag) = flag {
            *flag = open;
        }
    }

    /// Rewrites how the project names its mesh file (`scene.meshFile`): the same file,
    /// written so that the project finds it from where it is saved now. No undo step, and
    /// the project does not count as modified by it; the shading groups and slots stay.
    /// Not for another mesh: that is the command `SceneSet`.
    pub fn set_mesh_reference(&mut self, mesh_file: &str) {
        self.project.scene.mesh_file = mesh_file.to_owned();
    }

    /// Expands or collapses the outliner section of a material ID; view state like
    /// [`Editor::set_open`].
    pub fn set_material_open(&mut self, id: &str, open: bool) {
        if let Some(material) = self.project.material_mut(id) {
            material.open = open;
        }
    }

    /// Starts a gesture (mouse drag): all changes until [`Editor::end_gesture`] are one undo
    /// step. A gesture that is still open is ended first.
    pub fn begin_gesture(&mut self) {
        self.end_gesture();
        self.coalesce = None;
        self.gesture = Some(self.project.clone());
    }

    pub fn in_gesture(&self) -> bool {
        self.gesture.is_some()
    }

    /// The project as it was when the gesture began.
    pub fn gesture_origin(&self) -> Option<&Project> {
        self.gesture.as_ref()
    }

    fn gesture_changed(&self) -> bool {
        self.gesture
            .as_ref()
            .is_some_and(|origin| *origin != self.project)
    }

    /// Returns to the state at the start of the gesture and keeps the gesture open.
    pub fn restart_gesture(&mut self) {
        if let Some(origin) = &self.gesture {
            if *origin != self.project {
                self.project = origin.clone();
                self.revision += 1;
            }
        }
    }

    /// Ends the gesture. Returns `true` if it changed the project (and left an undo step).
    pub fn end_gesture(&mut self) -> bool {
        match self.gesture.take() {
            Some(origin) if origin != self.project => {
                self.push_undo(origin);
                true
            }
            _ => false,
        }
    }

    /// Ends the gesture and discards its changes (Esc during a drag).
    pub fn cancel_gesture(&mut self) {
        if let Some(origin) = self.gesture.take() {
            if origin != self.project {
                self.project = origin;
                self.revision += 1;
            }
        }
    }

    /// Undoes the last step. An open gesture is ended first and is then that step.
    pub fn undo(&mut self) -> bool {
        self.end_gesture();
        self.coalesce = None;
        match self.undo.pop() {
            Some(previous) => {
                self.redo
                    .push(std::mem::replace(&mut self.project, previous));
                self.revision += 1;
                true
            }
            None => false,
        }
    }

    pub fn redo(&mut self) -> bool {
        self.end_gesture();
        self.coalesce = None;
        match self.redo.pop() {
            Some(next) => {
                self.undo.push(std::mem::replace(&mut self.project, next));
                self.trim();
                self.revision += 1;
                true
            }
            None => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::CardFrame;
    use crate::geom::BoxFrame;
    use serde_json::json;

    const SAMPLE: &str = include_str!("../../../samples/LongHair_A.fhs.json");

    fn editor() -> Editor {
        Editor::new(Project::from_json_str(SAMPLE).unwrap())
    }

    fn count(e: &Editor) -> u32 {
        e.project().strand("n2").unwrap().count
    }

    #[test]
    fn undo_and_redo_restore_the_project_exactly() {
        let mut e = editor();
        let start = e.project().clone();
        assert!(!e.can_undo() && !e.undo());

        e.apply(&Command::strand_set(&["n2"], "count", 300))
            .unwrap();
        let after_first = e.project().clone();
        e.apply(&Command::delete(NodeKind::Card, &["n19"])).unwrap();
        let after_second = e.project().clone();
        assert_eq!((e.undo_len(), e.redo_len()), (2, 0));
        assert!(e.is_modified());

        assert!(e.undo());
        assert_eq!(*e.project(), after_first);
        assert!(e.undo());
        assert_eq!(*e.project(), start);
        assert!(!e.undo());
        assert_eq!((e.undo_len(), e.redo_len()), (0, 2));

        assert!(e.redo() && e.redo() && !e.redo());
        assert_eq!(*e.project(), after_second);
        // A new change after an undo discards the redo branch.
        e.undo();
        e.apply(&Command::strand_set(&["n2"], "seed", 99)).unwrap();
        assert!(!e.can_redo());
        assert_eq!(
            e.project().materials[0].cards.len(),
            6,
            "the deleted card is back"
        );
    }

    #[test]
    fn failed_and_empty_commands_leave_no_trace() {
        let mut e = editor();
        let start = e.project().clone();
        let rev = e.revision();
        // Fails half way: the first strand was already changed, then the second id is missing.
        let err = e
            .apply(&Command::strand_set(&["n2", "nope"], "count", 5))
            .unwrap_err();
        assert_eq!(
            err,
            CommandError::NotFound {
                kind: NodeKind::Strand,
                id: "nope".into()
            }
        );
        assert_eq!(*e.project(), start);
        assert_eq!((e.undo_len(), e.revision()), (0, rev));
        // Succeeds but changes nothing.
        e.apply(&Command::strand_set(&["n2"], "count", 260))
            .unwrap();
        e.apply(&Command::ShowAll).unwrap();
        assert_eq!((e.undo_len(), e.revision()), (0, rev));
        assert!(!e.is_modified());
    }

    #[test]
    fn a_slider_drag_is_one_step() {
        let mut e = editor();
        for v in [261, 270, 290, 320] {
            e.apply_coalesced("strand:count", &Command::strand_set(&["n2"], "count", v))
                .unwrap();
        }
        assert_eq!((count(&e), e.undo_len()), (320, 1));
        // Another property: a new step.
        e.apply_coalesced("strand:seed", &Command::strand_set(&["n2"], "seed", 4))
            .unwrap();
        assert_eq!(e.undo_len(), 2);
        // The same property again after the interaction ended: a new step.
        e.break_coalescing();
        e.apply_coalesced("strand:seed", &Command::strand_set(&["n2"], "seed", 5))
            .unwrap();
        e.apply_coalesced("strand:seed", &Command::strand_set(&["n2"], "seed", 6))
            .unwrap();
        assert_eq!(e.undo_len(), 3);

        e.undo();
        assert_eq!(e.project().strand("n2").unwrap().seed, 4);
        e.undo();
        assert_eq!(
            (count(&e), e.project().strand("n2").unwrap().seed),
            (320, 3)
        );
        e.undo();
        assert_eq!(count(&e), 260);
        // After an undo the key does not merge into an older step.
        e.apply_coalesced("strand:count", &Command::strand_set(&["n2"], "count", 100))
            .unwrap();
        assert_eq!(e.undo_len(), 1);
        // A plain apply in between also separates.
        e.apply(&Command::strand_set(&["n5"], "count", 40)).unwrap();
        e.apply_coalesced("strand:count", &Command::strand_set(&["n2"], "count", 101))
            .unwrap();
        assert_eq!(e.undo_len(), 3);
        // A failed command does not start a run.
        e.break_coalescing();
        assert!(e
            .apply_coalesced("x", &Command::strand_set(&["nope"], "count", 1))
            .is_err());
        e.apply_coalesced("x", &Command::strand_set(&["n2"], "count", 102))
            .unwrap();
        assert_eq!(e.undo_len(), 4);
        // A run that starts without a change must not merge into the step before it.
        e.break_coalescing();
        e.apply_coalesced("y", &Command::strand_set(&["n2"], "count", 102))
            .unwrap();
        assert_eq!(e.undo_len(), 4);
        e.apply_coalesced("y", &Command::strand_set(&["n2"], "count", 103))
            .unwrap();
        e.apply_coalesced("y", &Command::strand_set(&["n2"], "count", 104))
            .unwrap();
        assert_eq!(e.undo_len(), 5);
        e.undo();
        assert_eq!(count(&e), 102);
    }

    fn move_card(e: &mut Editor, dx: f64) {
        let origin = e
            .gesture_origin()
            .expect("inside a gesture")
            .card("n19")
            .unwrap()
            .frame();
        let frame = BoxFrame {
            cx: origin.cx + dx,
            ..origin
        };
        e.restart_gesture();
        e.apply(&Command::CardTransform {
            frames: vec![CardFrame {
                id: "n19".into(),
                frame,
            }],
        })
        .unwrap();
    }

    #[test]
    fn a_mouse_drag_is_one_step() {
        let mut e = editor();
        let start = e.project().clone();
        let x0 = start.card("n19").unwrap().cx;

        e.begin_gesture();
        assert!(e.in_gesture());
        for dx in [0.01, 0.05, 0.12, 0.1] {
            move_card(&mut e, dx);
        }
        assert_eq!(e.undo_len(), 0, "nothing is recorded while dragging");
        assert!(e.can_undo());
        assert!(e.end_gesture());
        assert!((e.project().card("n19").unwrap().cx - (x0 + 0.1)).abs() < 1e-12);
        assert_eq!(e.undo_len(), 1);
        e.undo();
        assert_eq!(*e.project(), start);
        e.redo();
        assert!((e.project().card("n19").unwrap().cx - (x0 + 0.1)).abs() < 1e-12);

        // A click without movement leaves no step.
        e.begin_gesture();
        assert!(!e.end_gesture());
        assert_eq!(e.undo_len(), 1);
        // Dragging back to the start leaves none either.
        e.begin_gesture();
        move_card(&mut e, 0.2);
        move_card(&mut e, 0.0);
        assert!(!e.end_gesture());
        // Esc discards the drag.
        let before = e.project().clone();
        e.begin_gesture();
        move_card(&mut e, 0.3);
        e.cancel_gesture();
        assert_eq!(*e.project(), before);
        assert_eq!(e.undo_len(), 1);
        assert!(!e.in_gesture());
        // Undo during a drag ends the drag first and undoes it.
        e.begin_gesture();
        move_card(&mut e, 0.3);
        assert!(e.undo());
        assert_eq!(*e.project(), before);
        assert_eq!(e.redo_len(), 1);
    }

    #[test]
    fn revision_follows_every_change() {
        let mut e = editor();
        let r0 = e.revision();
        e.apply(&Command::strand_set(&["n2"], "count", 1)).unwrap();
        let r1 = e.revision();
        assert!(r1 > r0);
        e.mark_saved();
        assert!(!e.is_modified());
        e.undo();
        assert!(e.revision() > r1 && e.is_modified());
        let r2 = e.revision();
        e.begin_gesture();
        move_card(&mut e, 0.1);
        assert!(e.revision() > r2);
        e.cancel_gesture();
        // Loading another project resets the history and counts as saved.
        e.replace_project(Project::new_empty());
        assert_eq!((e.undo_len(), e.redo_len()), (0, 0));
        assert!(!e.is_modified() && e.project().materials[0].cards.is_empty());
    }

    #[test]
    fn undo_limit_drops_the_oldest_steps() {
        let mut e = editor();
        assert_eq!(DEFAULT_UNDO_LIMIT, 100);
        for i in 0..130 {
            e.apply(&Command::strand_set(&["n2"], "count", 1000 + i))
                .unwrap();
        }
        assert_eq!(e.undo_len(), 100);
        while e.undo() {}
        assert_eq!(count(&e), 1029, "the 30 oldest steps are gone");
        e.set_undo_limit(3);
        for i in 0..10 {
            e.apply(&Command::strand_set(&["n2"], "count", i)).unwrap();
        }
        assert_eq!(e.undo_len(), 3);
        e.set_undo_limit(0);
        assert_eq!(e.undo_len(), 1);
    }

    #[test]
    fn direct_edits_and_outliner_state() {
        let mut e = editor();
        let n = e.edit(|p| {
            p.materials[0].cards[0].name = "Edited".into();
            p.materials[0].cards.len()
        });
        assert_eq!((n, e.undo_len()), (6, 1));
        e.undo();
        assert_eq!(e.project().materials[0].cards[0].name, "Card_Long_Base");

        // Expanding rows is view state: no undo step, not modified.
        let (rev, undo) = (e.revision(), e.undo_len());
        e.set_open(&NodeRef::card("n7"), true);
        e.set_open(&NodeRef::strand("n2"), false);
        e.set_open(&NodeRef::spline("n22"), false);
        e.set_open(&NodeRef::modifier("n3"), true);
        assert!(e.project().card("n7").unwrap().open && !e.project().strand("n2").unwrap().open);
        assert_eq!((e.revision(), e.undo_len()), (rev, undo));
    }

    #[test]
    fn commands_work_from_json() {
        let mut e = editor();
        let cmd: Command =
            serde_json::from_value(json!({"cmd": "strand_set", "ids": ["n2", "n5"], "props": {"count": 12, "colTip": "#ffffff"}}))
                .unwrap();
        e.apply(&cmd).unwrap();
        assert_eq!(
            (
                count(&e),
                e.project().strand("n5").unwrap().col_tip.as_str()
            ),
            (12, "#ffffff")
        );
        assert_eq!(e.undo_len(), 1);
    }
}
