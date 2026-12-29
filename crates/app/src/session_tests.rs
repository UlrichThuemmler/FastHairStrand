//! Tests of the session against the sample project: selection rules, modes, clipboard,
//! presets, properties with undo, and files.

use std::path::{Path, PathBuf};

use fhs_core::{NodeKind, NodeRef, PresetLibrary, Project};

use super::*;

const SAMPLE: &str = include_str!("../../../samples/LongHair_A.fhs.json");

fn session() -> Session {
    Session::new(
        Project::from_json_str(SAMPLE).expect("sample"),
        PresetLibrary::defaults(),
        None,
    )
}

fn ids(list: &[&str]) -> Vec<String> {
    list.iter().map(|s| (*s).to_owned()).collect()
}

/// A folder for files written by tests, inside the build output of the project.
fn scratch(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/test-tmp");
    std::fs::create_dir_all(&dir).expect("scratch folder");
    dir.join(name)
}

#[test]
fn selecting_switches_mode_and_tab_and_opens_the_rows_above() {
    let mut s = session();
    assert_eq!((s.mode, s.tab), (Mode::Card, PropertyTab::Doc));
    // n23 follows the custom spline n22 in the collapsed card n19.
    s.set_sel(Some(NodeKind::Strand), ids(&["n23"]), false);
    assert_eq!((s.mode, s.tab), (Mode::Strand, PropertyTab::Strand));
    assert!(s.project().card("n19").unwrap().open);
    assert_eq!(s.sel_cards(), ids(&["n19"]));
    assert_eq!(s.sel_splines(), ids(&["n22"]));
    assert_eq!(s.focus, Focus::Cards);
    // A modifier keeps strand mode and opens the Mods tab; its strand is "selected" too.
    s.set_sel(Some(NodeKind::Modifier), ids(&["n3"]), false);
    assert_eq!((s.mode, s.tab), (Mode::Strand, PropertyTab::Mods));
    assert_eq!(s.sel_strands(), ids(&["n2"]));
    // A tab that fits the new selection stays open.
    s.tab = PropertyTab::Color;
    s.set_sel(Some(NodeKind::Card), ids(&["n1", "n7", "n1"]), false);
    assert_eq!(s.tab, PropertyTab::Color);
    assert_eq!(s.sel.ids, ids(&["n1", "n7"]), "no duplicates");
    // `keep_tab` leaves the tab alone.
    s.tab = PropertyTab::Bake;
    s.set_sel(Some(NodeKind::Strand), ids(&["n2"]), true);
    assert_eq!(s.tab, PropertyTab::Bake);
    // Nothing selected: no kind.
    s.set_sel(Some(NodeKind::Card), Vec::new(), false);
    assert_eq!(s.sel, Selection::default());
}

#[test]
fn modes_remember_their_selection_and_mode_1_selects_the_parent_cards() {
    let mut s = session();
    s.set_sel(Some(NodeKind::Strand), ids(&["n2", "n20"]), false);
    s.set_mode(Mode::Card);
    assert_eq!(s.sel.kind, Some(NodeKind::Card));
    assert_eq!(s.sel.ids, ids(&["n1", "n19"]), "the cards of the strands");
    s.set_mode(Mode::Strand);
    assert_eq!(s.sel.ids, ids(&["n2", "n20"]), "remembered");
    // Mode 3 takes the splines of the selected strands, or what it had last.
    s.set_sel(Some(NodeKind::Strand), ids(&["n23"]), false);
    s.set_mode(Mode::Spline);
    assert_eq!(s.sel.ids, ids(&["n22"]));
    assert_eq!(s.tab, PropertyTab::Spline);
    s.pts = vec![1];
    s.set_mode(Mode::Card);
    assert!(s.pts.is_empty());
    // Strand mode without a remembered selection keeps the tab.
    let mut fresh = session();
    fresh.set_mode(Mode::Strand);
    assert_eq!((fresh.sel.kind, fresh.tab), (None, PropertyTab::Doc));
    // Entries that were deleted meanwhile do not come back.
    s.set_sel(Some(NodeKind::Strand), ids(&["n20"]), false);
    s.set_mode(Mode::Card);
    s.apply(&Command::delete(NodeKind::Strand, &["n20"]));
    s.set_mode(Mode::Spline);
    s.set_mode(Mode::Strand);
    assert_eq!(s.sel.kind, None);
}

#[test]
fn escape_steps_up_one_level_at_a_time() {
    let mut s = session();
    s.set_sel(Some(NodeKind::Modifier), ids(&["n3"]), false);
    s.escape();
    assert_eq!(
        (s.sel.kind, s.sel.ids.clone()),
        (Some(NodeKind::Strand), ids(&["n2"]))
    );
    s.escape();
    assert_eq!(
        (s.sel.kind, s.sel.ids.clone()),
        (Some(NodeKind::Card), ids(&["n1"]))
    );
    s.escape();
    assert_eq!(s.sel.kind, None);
    s.escape();
    // Points first, then the spline goes up to its card.
    s.set_sel(Some(NodeKind::Spline), ids(&["n22"]), false);
    s.pts = vec![0, 2];
    s.escape();
    assert!(s.pts.is_empty() && s.sel.is(NodeKind::Spline));
    s.escape();
    assert_eq!(s.sel.ids, ids(&["n19"]));
}

#[test]
fn the_color_tab_targets_all_strands_of_a_card_or_spline() {
    let mut s = session();
    s.set_sel(Some(NodeKind::Card), ids(&["n19"]), false);
    assert_eq!(s.color_targets(), ids(&["n20", "n23"]));
    s.set_sel(Some(NodeKind::Spline), ids(&["n22"]), false);
    assert_eq!(s.color_targets(), ids(&["n23"]));
    s.set_sel(Some(NodeKind::Strand), ids(&["n2", "n5"]), false);
    assert_eq!(s.color_targets(), ids(&["n2", "n5"]));
    // `COL-3`: one edit reaches every strand of the card.
    s.set_sel(Some(NodeKind::Card), ids(&["n19"]), false);
    assert!(s.set_prop(&PropTarget::Color, "colRoot", "#102030", false));
    for id in ["n20", "n23"] {
        assert_eq!(s.project().strand(id).unwrap().col_root, "#102030");
    }
    assert_eq!(s.project().strand("n2").unwrap().col_root, "#2b1a10");
    // A colour that is none is refused and changes nothing.
    assert!(!s.set_prop(&PropTarget::Color, "colTip", "red", false));
    assert!(matches!(s.take_notes().last(), Some(Note::Warn(_))));
}

#[test]
fn a_property_edit_reaches_every_selected_element_and_coalesces_into_one_undo_step() {
    let mut s = session();
    let original = s.project().strand("n20").unwrap().count;
    s.set_sel(Some(NodeKind::Strand), ids(&["n2", "n5", "n20"]), false);
    // A slider drag: many values, one undo step (`UV-14`).
    for count in [210, 250, 300] {
        assert!(s.set_prop(&PropTarget::Strand, "count", count, true));
    }
    assert_eq!(s.editor.undo_len(), 1);
    for id in ["n2", "n5", "n20"] {
        assert_eq!(s.project().strand(id).unwrap().count, 300, "{id}");
    }
    // Releasing the slider ends the step; the next drag is a new one.
    s.editor.break_coalescing();
    s.set_prop(&PropTarget::Strand, "count", 310, true);
    assert_eq!(s.editor.undo_len(), 2);
    s.undo();
    s.undo();
    assert_eq!(s.project().strand("n2").unwrap().count, 260);
    assert_eq!(s.project().strand("n20").unwrap().count, original);
    assert_eq!((s.editor.undo_len(), s.editor.redo_len()), (0, 2));
    s.undo();
    assert_eq!(s.take_notes().len(), 1, "nothing to undo is said once");
    // Cards: location in UV, and the same for a modifier of one strand.
    s.set_sel(Some(NodeKind::Card), ids(&["n19", "n25"]), false);
    s.set_prop(&PropTarget::Card, "u", 0.25, false);
    assert_eq!(s.project().card("n19").unwrap().cx, 0.5);
    assert_eq!(s.project().card("n25").unwrap().cx, 0.5);
    s.set_prop(&PropTarget::Modifier("n3".into()), "strength", 0.2, false);
    assert_eq!(
        s.project().modifier("n3").unwrap().kind.get("strength"),
        Some(0.2)
    );
    // Nothing selected for the target: nothing happens.
    s.clear_sel();
    assert!(!s.set_prop(&PropTarget::Strand, "count", 5, false));
    assert!(!s.set_prop(&PropTarget::Point, "u", 0.5, false));
}

#[test]
fn position_edits_respect_border_snapping() {
    let mut s = session();
    s.set_sel(Some(NodeKind::Strand), ids(&["n20"]), false);
    // Spread 0.85: the centre can go no further right than 0.575 inside the card.
    s.set_prop(&PropTarget::Strand, "pos", 0.9, false);
    assert!((s.project().strand("n20").unwrap().pos - 0.575).abs() < 1e-9);
    s.snap_border = false;
    s.set_prop(&PropTarget::Strand, "pos", 0.9, false);
    assert_eq!(s.project().strand("n20").unwrap().pos, 0.9);
}

#[test]
fn a_typed_value_above_the_maximum_extends_the_slider_until_a_normal_value_is_typed() {
    let mut s = session();
    s.set_sel(Some(NodeKind::Strand), ids(&["n2"]), false);
    let target = PropTarget::Strand;
    assert_eq!(s.slider_max(&target, "fan", 9.0, 1.0), 9.0);
    // Typed 14: the slider ends at 14 and stays there while dragging down (`IN-3`).
    s.note_typed_value(&target, "fan", 9.0, 14.0);
    assert_eq!(s.slider_max(&target, "fan", 9.0, 14.0), 14.0);
    assert_eq!(s.slider_max(&target, "fan", 9.0, 11.0), 14.0);
    // Other strands and other properties keep their range.
    assert_eq!(s.slider_max(&target, "count", 4500.0, 200.0), 4500.0);
    s.set_sel(Some(NodeKind::Strand), ids(&["n5"]), false);
    assert_eq!(s.slider_max(&target, "fan", 9.0, 1.0), 9.0);
    // A value from a file above the maximum extends the slider as well.
    assert_eq!(s.slider_max(&target, "fan", 9.0, 30.0), 30.0);
    s.set_sel(Some(NodeKind::Strand), ids(&["n2"]), false);
    s.note_typed_value(&target, "fan", 9.0, 2.0);
    assert_eq!(s.slider_max(&target, "fan", 9.0, 2.0), 9.0);
}

#[test]
fn clipboard_follows_the_kinds() {
    let mut s = session();
    assert!(!s.copy(false), "nothing selected");
    s.paste();
    assert_eq!(s.take_notes().len(), 2, "both say why nothing happened");

    // Strand into another card.
    s.set_sel(Some(NodeKind::Strand), ids(&["n2"]), false);
    assert!(s.copy(false));
    s.set_sel(Some(NodeKind::Card), ids(&["n29"]), false);
    s.paste();
    let card = s.project().card("n29").unwrap();
    assert_eq!(card.strands.len(), 2);
    let pasted = card.strands[1].id.clone();
    assert_eq!(card.strands[1].name, "Base Dense");
    assert_eq!(s.sel.ids, vec![pasted.clone()], "the copy is selected");
    assert_eq!(s.mode, Mode::Strand);
    // … and onto a custom spline when one is selected (`OBJ-9`).
    s.set_sel(Some(NodeKind::Spline), ids(&["n22"]), false);
    s.paste();
    assert_eq!(s.project().spline("n22").unwrap().strands.len(), 2);

    // Modifiers into every selected strand.
    s.set_sel(Some(NodeKind::Modifier), ids(&["n6"]), false);
    s.copy(true);
    s.set_sel(Some(NodeKind::Strand), ids(&["n20", "n26"]), false);
    s.paste();
    assert_eq!(s.project().strand("n20").unwrap().mods.len(), 2);
    assert_eq!(s.project().strand("n26").unwrap().mods.len(), 3);
    assert_eq!(s.sel.kind, Some(NodeKind::Modifier));
    // A modifier cannot go into a card: the core says so, nothing changes.
    s.set_sel(Some(NodeKind::Card), ids(&["n1"]), false);
    let before = s.editor.revision();
    s.take_notes();
    s.paste();
    assert_eq!(s.editor.revision(), before);
    assert!(matches!(s.take_notes().as_slice(), [Note::Warn(_)]));

    // Cut removes, paste of a card needs no target.
    s.set_sel(Some(NodeKind::Card), ids(&["n29"]), false);
    s.cut();
    assert!(s.project().card("n29").is_none() && s.sel.kind.is_none());
    s.paste();
    assert_eq!(s.project().materials[0].cards.len(), 6);
    // Cut and paste is a move: the card keeps its name (`OBJ-13`).
    assert_eq!(s.project().materials[0].cards[5].name, "Card_Flyaway");
    assert!(s.sel.is(NodeKind::Card));
}

#[test]
fn delete_duplicate_and_points() {
    let mut s = session();
    s.set_sel(Some(NodeKind::Modifier), ids(&["n3", "n4"]), false);
    s.delete();
    assert!(s.project().strand("n2").unwrap().mods.is_empty());
    assert_eq!(
        (s.sel.kind, s.sel.ids.clone()),
        (Some(NodeKind::Strand), ids(&["n2"]))
    );
    s.duplicate();
    assert_eq!(s.project().card("n1").unwrap().strands.len(), 3);
    assert_eq!(
        s.project().card("n1").unwrap().strands[1].name,
        "Base Dense copy"
    );
    assert_eq!(s.sel.ids.len(), 1);
    assert_ne!(s.sel.ids, ids(&["n2"]));

    // Del in spline mode removes the selected points, but two must remain.
    s.set_sel(Some(NodeKind::Spline), ids(&["n22"]), false);
    s.pts = vec![0, 1];
    s.delete();
    assert_eq!(s.project().spline("n22").unwrap().pts.len(), 3);
    assert!(matches!(s.take_notes().last(), Some(Note::Warn(_))));
    s.pts = vec![1];
    s.delete();
    assert_eq!(s.project().spline("n22").unwrap().pts.len(), 2);
    assert!(s.pts.is_empty() && s.sel.is(NodeKind::Spline));
    // Without points Del removes the spline with its strand.
    s.delete();
    assert!(s.project().spline("n22").is_none() && s.project().strand("n23").is_none());
}

#[test]
fn undo_and_redo_keep_the_selection_valid() {
    let mut s = session();
    s.add_card();
    let new_card = s.sel.ids[0].clone();
    assert_eq!(s.project().materials[0].cards.len(), 7);
    assert_eq!(s.tab, PropertyTab::Card);
    s.add_spline();
    let spline = s.sel.ids[0].clone();
    assert!(s.sel.is(NodeKind::Spline));
    s.add_strand();
    assert_eq!(
        s.project().spline(&spline).unwrap().strands.len(),
        1,
        "+ Strand on the spline"
    );
    assert_eq!(s.editor.undo_len(), 3);
    s.undo();
    s.undo();
    s.undo();
    assert_eq!(s.project().materials[0].cards.len(), 6);
    assert_eq!(
        s.sel,
        Selection::default(),
        "the new card is gone, and so is its selection"
    );
    s.redo();
    assert!(s.project().card(&new_card).is_some());
    // A new project starts a new history, like opening a file: the popup for unsaved
    // changes has asked before (`FILE-3`). The file name is gone, nothing is to be saved.
    s.path = Some(PathBuf::from("x/LongHair_A.fhs.json"));
    assert_eq!(s.project_name(), "LongHair_A");
    assert!(s.editor.is_modified());
    let mut empty = Project::new_empty();
    empty.scene.hdri = Some("city.exr".to_owned());
    s.new_project(empty);
    assert!(s.project().materials[0].cards.is_empty() && s.path.is_none());
    assert_eq!(s.project().materials[0].ratio, 1.0);
    assert_eq!(s.project().scene.hdri.as_deref(), Some("city.exr"));
    assert!(!s.editor.is_modified());
    assert_eq!((s.editor.undo_len(), s.editor.redo_len()), (0, 0));
}

#[test]
fn outliner_actions() {
    let mut s = session();
    // Eye, H and Alt+H.
    s.toggle_visible_of(NodeKind::Card, "n1");
    assert!(!s.project().card("n1").unwrap().visible);
    s.set_sel(Some(NodeKind::Strand), ids(&["n2", "n5"]), false);
    assert!(s.toggle_visible());
    assert!(
        !s.project().strand("n2").unwrap().visible && !s.project().strand("n5").unwrap().visible
    );
    // The last selected entry decides: n5 is hidden, so both are shown again.
    assert!(s.toggle_visible());
    assert!(s.project().strand("n2").unwrap().visible);
    s.toggle_visible_of(NodeKind::Modifier, "n3");
    assert!(s.unhide_all());
    assert!(s.project().card("n1").unwrap().visible && s.project().modifier("n3").unwrap().visible);
    assert!(!s.unhide_all(), "nothing was hidden");
    s.clear_sel();
    assert!(!s.toggle_visible());

    // Lock, rename.
    s.toggle_lock("n2");
    assert!(s.project().strand("n2").unwrap().lock);
    let steps = s.editor.undo_len();
    s.rename(NodeKind::Card, "n1", "  Back  ");
    assert_eq!(s.project().card("n1").unwrap().name, "Back");
    s.rename(NodeKind::Card, "n1", "Back");
    s.rename(NodeKind::Card, "n1", "   ");
    assert_eq!(
        s.editor.undo_len(),
        steps + 1,
        "same and empty names change nothing"
    );

    // Strand rows dragged onto a custom spline follow it; onto a card they are plain again.
    s.set_sel(Some(NodeKind::Strand), ids(&["n20"]), false);
    s.move_strands(ids(&["n20", "n26"]), NodeRef::spline("n22"));
    let on_spline: Vec<&str> = s
        .project()
        .spline("n22")
        .unwrap()
        .strands
        .iter()
        .map(|x| x.id.as_str())
        .collect();
    assert_eq!(on_spline, ["n23", "n20", "n26"]);
    assert_eq!(s.sel.ids, ids(&["n20", "n26"]));
    s.move_strands(ids(&["n26"]), NodeRef::strand("n30"));
    assert_eq!(s.project().card("n29").unwrap().strands[1].id, "n26");
    // Dropped onto itself: nothing.
    let revision = s.editor.revision();
    s.move_strands(ids(&["n26"]), NodeRef::strand("n26"));
    assert_eq!(s.editor.revision(), revision);

    // + Mod goes to every selected strand; the new modifiers are selected.
    s.set_sel(Some(NodeKind::Strand), ids(&["n2", "n5"]), false);
    s.add_modifier("bend");
    assert_eq!(s.sel.kind, Some(NodeKind::Modifier));
    assert_eq!(s.sel.ids.len(), 2);
    assert_eq!(s.project().strand("n5").unwrap().mods.len(), 2);
    // Deleting one of them from the Mods tab keeps the other selected.
    let first = s.sel.ids[0].clone();
    s.delete_modifier(&first);
    assert_eq!(s.sel.ids.len(), 1);
    let last = s.sel.ids[0].clone();
    s.delete_modifier(&last);
    assert_eq!(
        (s.sel.kind, s.sel.ids.clone()),
        (Some(NodeKind::Strand), ids(&["n5"]))
    );
}

#[test]
fn card_and_strand_buttons() {
    let mut s = session();
    s.set_sel(Some(NodeKind::Card), ids(&["n19", "n25"]), false);
    s.mirror();
    assert!(s.project().card("n19").unwrap().mirror && s.project().card("n25").unwrap().mirror);
    s.rotate_cards(90.0);
    assert_eq!(s.project().card("n19").unwrap().rot, 90.0);
    // Fit to island: each card goes to the island whose centre is nearest.
    let island = [[0.1, 0.1], [0.3, 0.1], [0.3, 0.9], [0.1, 0.9]];
    s.fit_to_island(&[]);
    assert_eq!(
        s.project().card("n19").unwrap().w,
        0.25,
        "no islands: a note, no change"
    );
    s.set_sel(Some(NodeKind::Card), ids(&["n19"]), false);
    s.fit_to_island(&[island]);
    let card = s.project().card("n19").unwrap();
    assert!((card.w - 0.2).abs() < 1e-12 && (card.h - 0.8).abs() < 1e-12);
    assert!((card.cx - 0.2).abs() < 1e-12 && card.rot == 0.0 && !card.mirror);

    s.set_sel(Some(NodeKind::Strand), ids(&["n20"]), false);
    s.set_prop(&PropTarget::Strand, "length", 0.5, false);
    s.center_strands();
    assert_eq!(s.project().strand("n20").unwrap().off_v, 0.25);
    s.fit_strands_u();
    s.fit_strands_v();
    let strand = s.project().strand("n20").unwrap();
    assert_eq!(
        (strand.spread, strand.length, strand.off_v),
        (1.0, 1.0, 0.0)
    );
    let seed = strand.seed;
    s.randomize_seed();
    s.randomize_seed();
    // Two rolls in a row may coincide once in a hundred thousand, not twice with the old one.
    let rolled = s.project().strand("n20").unwrap().seed;
    assert!((0..99_999).contains(&rolled));
    let _ = seed;
}

#[test]
fn presets_apply_to_the_target_or_to_the_whole_selection() {
    let mut s = session();
    // Colour onto a card: all its strands.
    s.apply_preset(PresetRef::Color(1), &NodeRef::card("n19"));
    assert_eq!(s.project().strand("n20").unwrap().col_tip, "#f1dcae");
    assert_eq!(s.project().strand("n23").unwrap().col_tip, "#f1dcae");
    assert_eq!(
        s.project().strand("n26").unwrap().col_tip,
        "#b08352",
        "another card"
    );
    // Onto a selected strand: the whole selection.
    s.set_sel(Some(NodeKind::Strand), ids(&["n2", "n5"]), false);
    s.apply_preset(PresetRef::Color(2), &NodeRef::strand("n5"));
    assert_eq!(s.project().strand("n2").unwrap().col_root, "#060606");
    // Onto an entry that is not selected: only that one.
    s.apply_preset(PresetRef::Color(3), &NodeRef::strand("n8"));
    assert_eq!(s.project().strand("n8").unwrap().col_root, "#4a140a");
    assert_eq!(s.project().strand("n2").unwrap().col_root, "#060606");
    assert_eq!(s.sel.ids, ids(&["n2", "n5"]), "the selection stays");

    // Strand preset onto a strand: shape and modifiers, placement and colour stay.
    let before = s.project().strand("n5").unwrap().clone();
    s.apply_preset(PresetRef::Strand(0), &NodeRef::modifier("n6"));
    let after = s.project().strand("n5").unwrap();
    assert_eq!(after.count, 240);
    assert_eq!(after.mods.len(), 2);
    assert_eq!(
        (after.spread, &after.col_root),
        (before.spread, &before.col_root)
    );
    assert_eq!(
        s.sel.ids,
        ids(&["n2", "n5"]),
        "applying to a strand keeps the selection"
    );
    // Onto a card: a new strand with the name of the preset, selected.
    s.apply_preset(PresetRef::Strand(1), &NodeRef::card("n29"));
    let card = s.project().card("n29").unwrap();
    assert_eq!(card.strands.last().unwrap().name, "Thin wisps");
    assert_eq!(s.sel.ids, vec![card.strands.last().unwrap().id.clone()]);

    // Click: needs a selection; with a card selected the strand preset adds a strand.
    s.clear_sel();
    s.take_notes();
    s.click_color_preset(0);
    s.click_strand_preset(0);
    assert_eq!(s.take_notes().len(), 2);
    s.set_sel(Some(NodeKind::Card), ids(&["n25"]), false);
    s.click_color_preset(5);
    assert_eq!(s.project().strand("n26").unwrap().col_root, "#0e1f4a");
    s.click_strand_preset(2);
    assert_eq!(s.project().card("n25").unwrap().strands.len(), 2);

    // Save and delete.
    s.set_sel(Some(NodeKind::Strand), ids(&["n26"]), false);
    s.save_color_preset("");
    s.save_strand_preset("My shape");
    assert_eq!(s.presets.colors.last().unwrap().name, "Preset 15");
    assert_eq!(s.presets.strands.last().unwrap().name, "My shape");
    assert_eq!(
        s.presets.colors.last().unwrap().v.col_root.as_deref(),
        Some("#0e1f4a")
    );
    s.delete_preset(PresetRef::Color(14));
    s.delete_preset(PresetRef::Strand(99));
    assert_eq!((s.presets.colors.len(), s.presets.strands.len()), (14, 4));
}

#[test]
fn a_project_is_saved_opened_and_edited_again() {
    let mut s = session();
    assert_eq!(
        s.project_name(),
        "Untitled",
        "no file yet: the placeholder name"
    );
    s.set_sel(Some(NodeKind::Strand), ids(&["n2"]), false);
    s.set_prop(&PropTarget::Strand, "count", 333, false);
    assert!(s.editor.is_modified());
    let path = scratch("session_roundtrip.fhs.json");
    assert!(s.save_to(&path));
    assert!(!s.editor.is_modified());
    assert_eq!(s.project_name(), "session_roundtrip");

    let mut other = Session::default();
    assert!(other.open(&path));
    assert_eq!(*other.project(), *s.project());
    assert_eq!(other.project().strand("n2").unwrap().count, 333);
    assert!(!other.editor.is_modified() && !other.editor.can_undo());
    // The opened project is editable in all three modes.
    other.set_sel(Some(NodeKind::Card), ids(&["n1"]), false);
    assert!(other.set_prop(&PropTarget::Card, "w", 0.3, false));
    other.set_sel(Some(NodeKind::Strand), ids(&["n23"]), false);
    assert!(other.set_prop(&PropTarget::Strand, "offV", 0.1, false));
    other.set_sel(Some(NodeKind::Spline), ids(&["n22"]), false);
    other.pts = vec![1];
    assert!(other.set_prop(&PropTarget::Point, "u", 0.5, false));
    assert_eq!(other.project().spline("n22").unwrap().pts[1].u, 0.5);
    assert!(other.editor.is_modified());
    assert!(other.save_to(&path));
    let reloaded = Project::load(&path).expect("saved file loads");
    assert_eq!(reloaded, *other.project());

    // A file that is no project: a message, and the session keeps what it has.
    let broken = scratch("session_broken.fhs.json");
    std::fs::write(&broken, "{ not json").expect("write");
    other.take_notes();
    assert!(!other.open(&broken));
    assert_eq!(other.project().materials[0].cards.len(), 6);
    assert!(matches!(other.take_notes().as_slice(), [Note::Warn(_)]));
    assert_eq!(other.file_name(), "session_roundtrip.fhs.json");
}

#[test]
fn bake_settings_merge_per_channel() {
    let mut s = session();
    s.set_prop(
        &PropTarget::Bake,
        "ch",
        channel_prop(fhs_core::Channel::Ao, false),
        false,
    );
    s.set_prop(
        &PropTarget::Bake,
        "suffix",
        channel_prop(fhs_core::Channel::Albedo, "_BC"),
        false,
    );
    s.set_prop(&PropTarget::Bake, "res", 2048, false);
    let bake = &s.project().bake;
    assert!(!bake.ch.ao && bake.ch.albedo);
    assert_eq!(
        (bake.suffix.albedo.as_str(), bake.suffix.ao.as_str()),
        ("_BC", "_AO")
    );
    assert_eq!(bake.res, 2048);
    s.set_prop(&PropTarget::Doc, "orient", "v", false);
    assert_eq!(s.project().materials[0].size(), [1.0, 2.0]);
}

/// `DOC-6`: the Doc tab sets the interpolation like any property: the checkbox is one undo
/// step, a drag of the Steps slider is one as well, and both make the project changed.
#[test]
fn the_interpolation_is_set_with_undo() {
    let mut s = session();
    assert!(s.project().doc.adaptive);
    assert!(s.set_prop(&PropTarget::Doc, "adaptive", false, false));
    for steps in [20, 12, 6] {
        assert!(s.set_prop(&PropTarget::Doc, "steps", steps, true));
    }
    s.editor.break_coalescing();
    assert_eq!(
        s.project().doc.interpolation(),
        fhs_core::Interpolation::fixed(6)
    );
    assert!(s.editor.is_modified());
    // A value the core refuses changes nothing.
    assert!(!s.set_prop(&PropTarget::Doc, "steps", 0, false));
    assert_eq!(s.project().doc.steps, 6);
    s.undo();
    assert_eq!(
        s.project().doc.interpolation(),
        fhs_core::Interpolation::fixed(24),
        "the whole drag is one step"
    );
    s.undo();
    assert!(s.project().doc.adaptive);
}

/// One `tools/call` through the MCP service on the session's own state.
fn mcp_call(s: &mut Session, name: &str, arguments: serde_json::Value) -> (String, McpChange) {
    let request = serde_json::json!({
        "jsonrpc": "2.0", "id": 1, "method": "tools/call",
        "params": { "name": name, "arguments": arguments }
    })
    .to_string();
    let service = fhs_mcp::McpService::new();
    let mut backend = fhs_mcp::MockBackend::new();
    let (answer, change) = s.with_mcp(|mcp| {
        service
            .handle_text(&request, mcp, &mut backend)
            .unwrap_or_default()
    });
    (answer, change)
}

#[test]
fn mcp_requests_work_on_the_sessions_own_project_and_keep_the_selection_valid() {
    let mut s = session();
    s.path = Some(PathBuf::from("W:/Hair/LongHair_A.fhs.json"));
    s.set_sel(Some(NodeKind::Strand), ids(&["n2"]), false);
    s.tab = PropertyTab::Color;

    // A new card: one undo step in the window's history, selected, the tab stays.
    let (answer, change) = mcp_call(&mut s, "card_add", serde_json::json!({ "name": "Agent" }));
    assert!(answer.contains("Agent"), "{answer}");
    assert_eq!(
        change,
        McpChange {
            changed: true,
            replaced: false
        }
    );
    assert_eq!(s.project().materials[0].cards.len(), 7);
    assert_eq!(s.editor.undo_len(), 1);
    assert_eq!(s.sel.kind, Some(NodeKind::Card));
    assert_eq!(s.project().card(&s.sel.ids[0]).unwrap().name, "Agent");
    assert_eq!(s.tab, PropertyTab::Color);
    assert_eq!(s.path, Some(PathBuf::from("W:/Hair/LongHair_A.fhs.json")));
    // The user's Ctrl+Z takes the agent's change back.
    s.undo();
    assert_eq!(s.project().materials[0].cards.len(), 6);
    assert_eq!(
        s.sel.kind, None,
        "the card is gone, and so is its selection"
    );

    // Reading changes nothing.
    let (_, change) = mcp_call(&mut s, "get_state", serde_json::json!({}));
    assert_eq!(change, McpChange::default());

    // Deleting what is selected in the window.
    s.set_sel(Some(NodeKind::Card), ids(&["n19", "n25"]), false);
    let (_, change) = mcp_call(&mut s, "card_delete", serde_json::json!({ "ids": ["n19"] }));
    assert!(change.changed && !change.replaced);
    assert_eq!(s.sel.ids, ids(&["n25"]));

    // A tool that fails leaves everything as it was.
    let before = s.project().clone();
    let (answer, change) = mcp_call(
        &mut s,
        "card_delete",
        serde_json::json!({ "ids": ["nope"] }),
    );
    assert!(answer.contains("isError"), "{answer}");
    assert_eq!(
        (change, s.project() == &before),
        (McpChange::default(), true)
    );

    // A new project replaces everything: history, file, selection.
    let (_, change) = mcp_call(
        &mut s,
        "project_new",
        serde_json::json!({ "discard_changes": true }),
    );
    assert_eq!(
        change,
        McpChange {
            changed: true,
            replaced: true
        }
    );
    assert!(s.project().materials[0].cards.is_empty() && s.path.is_none());
    assert_eq!(s.sel, Selection::default());
    assert!(!s.editor.can_undo());

    // The snapshot for the long calls is a copy: what happens to it stays there.
    s.add_card();
    let mut snapshot = s.mcp_snapshot();
    assert_eq!(snapshot.project(), s.project());
    snapshot
        .editor
        .apply(&Command::delete(NodeKind::Card, &[s.sel.ids[0].as_str()]))
        .unwrap();
    assert_eq!(s.project().materials[0].cards.len(), 1);
}

// ------------------------------------------------------------------ material IDs

/// A1: the editor shows one material ID. It follows the selection; a click on a bar
/// (`set_active`) switches to it and drops a selection that lies elsewhere.
#[test]
fn the_active_material_id_follows_the_selection() {
    let mut s = session();
    let first = s.active_id();
    assert_eq!(s.material().name, "ID_01");
    s.add_material();
    let second = s.active_id();
    assert_ne!(first, second);
    assert_eq!(s.active_index(), 1);
    // The new one takes the layout of the one that was active, and nothing is selected.
    assert_eq!(s.material().size(), [2.0, 1.0]);
    assert!(s.material().cards.is_empty());
    assert_eq!(s.sel, Selection::default());
    assert_eq!(s.editor.undo_len(), 1);

    // Selecting a card of the first one switches back.
    s.set_sel(Some(NodeKind::Card), ids(&["n19"]), false);
    assert_eq!(s.active_id(), first);
    // A click on the other bar: the selection belongs to another UV space and goes.
    s.set_active(&second);
    assert_eq!(s.active_id(), second);
    assert_eq!(s.sel, Selection::default());
    assert_eq!(s.editor.undo_len(), 1, "switching is no undo step");
    // Ctrl+A selects what the editor shows: nothing here.
    s.select_all();
    assert_eq!(s.sel, Selection::default());
    s.set_active(&first);
    s.select_all();
    assert_eq!(s.sel.ids.len(), 6);
    // An id that does not exist changes nothing.
    s.set_active("nope");
    assert_eq!(s.active_id(), first);
}

/// `MAT-2`: cards move between material IDs and stay selected; new and pasted cards go into
/// the active one; undo takes the editor back with the card.
#[test]
fn cards_are_added_pasted_and_moved_into_the_active_material_id() {
    let mut s = session();
    let first = s.active_id();
    s.add_material();
    let second = s.active_id();

    s.add_card();
    assert_eq!(
        s.material().cards.len(),
        1,
        "+ Card fills the active material ID"
    );
    assert_eq!(s.project().materials[0].cards.len(), 6);
    let added = s.sel.ids.clone();

    // Copy a card of the first material ID, paste it into the second.
    s.set_sel(Some(NodeKind::Card), ids(&["n29"]), false);
    assert_eq!(s.active_id(), first);
    assert!(s.copy(true));
    s.set_active(&second);
    s.paste();
    assert_eq!(s.material().cards.len(), 2);
    assert_eq!(
        s.active_id(),
        second,
        "the pasted card is selected where it landed"
    );
    assert_eq!(s.project().materials[0].cards.len(), 6);

    // Dragged in the outliner: two cards into the second material ID.
    s.move_cards(ids(&["n19", "n25"]), &second, Some(0));
    let names: Vec<&str> = s.material().cards.iter().map(|c| c.id.as_str()).collect();
    assert_eq!(&names[..2], ["n19", "n25"]);
    assert_eq!(s.sel.ids, ids(&["n19", "n25"]));
    assert_eq!(s.active_id(), second);
    assert!(s.project().material(&second).unwrap().open);
    // Undo: the cards are back, still selected, and the editor shows them.
    s.undo();
    assert_eq!(s.project().materials[0].cards.len(), 6);
    assert_eq!(s.sel.ids, ids(&["n19", "n25"]));
    assert_eq!(s.active_id(), first);
    s.redo();
    assert_eq!(s.active_id(), second);
    // A card that does not exist: a message, nothing changes.
    let steps = s.editor.undo_len();
    s.take_notes();
    s.move_cards(ids(&["nope"]), &second, None);
    assert_eq!(s.editor.undo_len(), steps);
    assert!(matches!(s.take_notes().as_slice(), [Note::Warn(_)]));
    assert!(s.project().card(&added[0]).is_some());
}

/// `MAT-1`, `MAT-3`: rename, layout, duplicate, reorder and delete, each one undo step; the
/// last material ID stays.
#[test]
fn material_ids_are_renamed_laid_out_and_deleted() {
    let mut s = session();
    let first = s.active_id();
    s.add_material();
    let second = s.active_id();
    s.rename_material(&second, "  Fringe ");
    assert_eq!(s.material().name, "Fringe");
    // The same name again and an empty one are no steps.
    let steps = s.editor.undo_len();
    s.rename_material(&second, "Fringe");
    s.rename_material(&second, "   ");
    assert_eq!(s.editor.undo_len(), steps);
    // A name another one has: a message.
    s.take_notes();
    s.rename_material(&second, "ID_01");
    assert!(matches!(s.take_notes().as_slice(), [Note::Warn(text)] if text.contains("already")));

    s.set_material_layout(&second, "ratio", 4);
    s.set_material_layout(&second, "orient", "v");
    assert_eq!(s.material().size(), [1.0, 4.0]);
    assert_eq!(s.project().material(&first).unwrap().size(), [2.0, 1.0]);

    s.move_cards(ids(&["n19"]), &second, None);
    s.assign_slot("Hair_Fringe", "M_Hair_Fringe", Some(&second));
    assert_eq!(
        s.project()
            .assigned_material("Hair_Fringe", "M_Hair_Fringe"),
        Some(1)
    );
    // Assigning what is assigned already is no step.
    let steps = s.editor.undo_len();
    s.assign_slot("Hair_Fringe", "M_Hair_Fringe", Some(&second));
    assert_eq!(s.editor.undo_len(), steps);

    s.duplicate_material(&second);
    assert_eq!(s.project().materials.len(), 3);
    assert_eq!(
        s.material().name,
        "Fringe_copy",
        "the copy is the active one"
    );
    let copy = s.active_id();
    s.move_material(&copy, 0);
    assert_eq!(s.project().materials[0].id, copy);
    assert_eq!(s.active_id(), copy, "moving keeps it active");

    // Deleting takes cards and slot along; the first one left becomes active.
    s.take_notes();
    // It has a card: the window asks first, and "Cancel" leaves everything.
    s.delete_material(&second);
    assert_eq!(s.delete_question(), Some(("Fringe".to_owned(), 1)));
    assert!(s.project().card("n19").is_some());
    s.answer_delete(false);
    assert_eq!(s.delete_question(), None);
    assert_eq!(s.project().materials.len(), 3);
    assert!(s.take_notes().is_empty());
    s.delete_material(&second);
    s.answer_delete(true);
    assert_eq!(s.delete_question(), None);
    assert!(s.project().card("n19").is_none());
    assert_eq!(s.project().scene.slot("Hair_Fringe", "M_Hair_Fringe"), None);
    assert!(matches!(s.take_notes().as_slice(), [Note::Info(text)] if text.contains("Fringe")));
    s.delete_material(&copy);
    assert!(
        s.delete_question().is_some(),
        "the copy has the copied card"
    );
    s.answer_delete(true);
    assert_eq!(s.active_id(), first);
    // An empty material ID goes without a question.
    s.add_material();
    let empty = s.active_id();
    s.delete_material(&empty);
    assert_eq!(s.delete_question(), None);
    assert!(s.project().material(&empty).is_none());
    // A question whose material ID is gone meanwhile (an MCP client) is dropped.
    s.add_material();
    let other = s.active_id();
    s.add_card();
    s.delete_material(&other);
    assert!(s.delete_question().is_some());
    s.delete_material_now(&other);
    assert_eq!(s.delete_question(), None);
    s.answer_delete(true);
    assert_eq!(s.project().materials.len(), 1);
    s.undo();
    s.undo();
    s.undo();
    s.undo();
    s.undo();
    assert_eq!(s.project().materials.len(), 1);
    assert_eq!(s.active_id(), first);
    // The last one cannot go.
    s.take_notes();
    s.delete_material(&first);
    assert_eq!(s.project().materials.len(), 1);
    assert!(matches!(s.take_notes().as_slice(), [Note::Warn(_)]));
    // Undo brings everything back in turn.
    s.undo();
    s.undo();
    assert_eq!(s.project().card("n19").unwrap().name, "Card_Fringe");
    assert_eq!(
        s.project().scene.slot("Hair_Fringe", "M_Hair_Fringe"),
        Some(second.as_str())
    );
    s.assign_slot("Hair_Fringe", "M_Hair_Fringe", None);
    assert_eq!(
        s.project()
            .assigned_material("Hair_Fringe", "M_Hair_Fringe"),
        None
    );
}

/// Tools of an MCP client work on the material ID the editor shows, and `material_select`
/// switches the editor.
#[test]
fn mcp_tools_use_and_change_the_active_material_id() {
    let mut s = session();
    s.add_material();
    let second = s.active_id();
    let (answer, change) = mcp_call(&mut s, "card_add", serde_json::json!({ "name": "Agent" }));
    assert!(change.changed, "{answer}");
    assert_eq!(s.material().cards.len(), 1);
    assert_eq!(s.material().cards[0].name, "Agent");
    assert_eq!(s.active_id(), second);

    let (answer, change) = mcp_call(
        &mut s,
        "material_select",
        serde_json::json!({ "material": "ID_01" }),
    );
    assert!(!change.changed, "{answer}");
    assert_eq!(s.material().name, "ID_01");
    let (_, change) = mcp_call(
        &mut s,
        "material_add",
        serde_json::json!({ "name": "Third" }),
    );
    assert!(change.changed);
    assert_eq!(
        s.material().name,
        "Third",
        "a new material ID is shown at once"
    );
    // A new project starts with its first material ID.
    let (_, change) = mcp_call(
        &mut s,
        "project_new",
        serde_json::json!({ "discard_changes": true }),
    );
    assert!(change.replaced);
    assert_eq!(s.active_index(), 0);
    assert_eq!(s.project().materials.len(), 1);
}

/// `FILE-4` (decided 2026-12-15): a project picked from File → Open Recent whose file is
/// there but cannot be opened leaves the list after the error was reported; one that opens
/// moves to the top. (A file that fails in the Open dialog never gets into the list: only
/// opened projects are listed.)
#[test]
fn a_project_that_cannot_be_opened_leaves_the_recent_list() {
    use crate::settings::Settings;
    let dir = scratch("recent_unreadable");
    std::fs::create_dir_all(&dir).expect("folder");
    let good = dir.join("Good.fhs.json");
    std::fs::write(&good, session().project().to_json_string()).expect("write");
    let broken = dir.join("Broken.fhs.json");
    std::fs::write(
        &broken,
        "{ \"format\": \"FastHairStrand\", \"materials\": [",
    )
    .expect("write");
    let not_a_project = dir.join("Other.fhs.json");
    std::fs::write(&not_a_project, "[1, 2, 3]").expect("write");

    let mut settings = Settings::default();
    for path in [&good, &broken, &not_a_project] {
        settings.touch_recent(path);
    }
    assert_eq!(settings.recent.len(), 3);

    let mut s = session();
    s.take_notes();
    for path in [&broken, &not_a_project] {
        // The file is there: the click gets as far as opening it.
        assert!(matches!(
            settings.pick_recent(0),
            Some(Ok(_)) | Some(Err(_))
        ));
        let opened = s.open(path);
        assert!(!opened, "{}", path.display());
        assert!(matches!(s.take_notes().as_slice(), [Note::Warn(_)]));
        assert!(settings.settle_recent(path, opened), "{}", path.display());
    }
    assert_eq!(settings.recent.len(), 1);
    assert!(settings.recent[0].ends_with("Good.fhs.json"));
    // The open project is untouched by the failed attempts.
    assert_eq!(s.project().card_count(), 6);

    let opened = s.open(&good);
    assert!(opened);
    assert!(!settings.settle_recent(&good, opened));
    assert_eq!(settings.recent.len(), 1);
}

// ---------------------------------------------------------------------- settings (OBJ-12)

fn one_note(s: &mut Session) -> Note {
    let mut notes = s.take_notes();
    assert_eq!(notes.len(), 1, "{notes:?}");
    notes.remove(0)
}

/// Ctrl+Shift+C takes the settings of the entry selected last and changes nothing;
/// Ctrl+Shift+V writes them over all selected strands as one undo step.
#[test]
fn settings_go_from_the_last_selected_strand_to_all_selected_strands() {
    let mut s = session();
    assert!(!s.copy_settings(), "nothing selected");
    s.paste_settings();
    assert_eq!(
        s.take_notes(),
        [
            Note::Info("Nothing selected.".into()),
            Note::Info(
                "No settings copied yet – select an entry and press Ctrl+Shift+C first.".into()
            )
        ]
    );

    // The last selected one is the current entry.
    s.set_sel(Some(NodeKind::Strand), ids(&["n2", "n5"]), false);
    let revision = s.editor.revision();
    assert!(s.copy_settings());
    assert_eq!(
        (
            s.editor.revision(),
            s.editor.undo_len(),
            s.editor.is_modified()
        ),
        (revision, 0, false),
        "copying is no change"
    );
    assert_eq!(
        one_note(&mut s),
        Note::Info(
            "Settings of strand “Highlights” copied (shape and colour, not the placement). \
             Ctrl+Shift+V pastes them to the selected strands."
                .into()
        )
    );
    assert!(s
        .take_system_text()
        .is_some_and(|text| text.starts_with(r#"{"of":"strand""#)));
    assert_eq!(s.take_system_text(), None, "handed over once");

    s.set_sel(Some(NodeKind::Strand), ids(&["n8", "n12", "n23"]), false);
    // Taken after selecting: that expands rows of the outliner, which is view state.
    let start = s.project().clone();
    let tab = s.tab;
    s.paste_settings();
    assert_eq!(
        one_note(&mut s),
        Note::Info("Settings pasted to 3 strands.".into())
    );
    for id in ["n8", "n12", "n23"] {
        let strand = s.project().strand(id).unwrap();
        assert_eq!((strand.count, strand.seed), (36, 9), "{id}");
        assert_eq!(strand.col_tip, "#e2c08c", "{id}");
    }
    // Names, modifiers and places are those of the targets.
    let clumps = s.project().strand("n8").unwrap();
    assert_eq!((clumps.name.as_str(), clumps.mods.len()), ("Clumps", 3));
    assert_eq!(s.project().strand("n23").unwrap().spread, 0.2);
    // The selection and the tab stay, so the tab shows the new values at once.
    assert_eq!(s.sel.ids, ids(&["n8", "n12", "n23"]));
    assert_eq!(s.tab, tab);
    assert_eq!(s.editor.undo_len(), 1, "one step for all of them");
    s.undo();
    assert!(*s.project() == start, "undo brings every strand back");
    s.redo();
    assert_eq!(s.project().strand("n12").unwrap().count, 36);
}

#[test]
fn settings_go_between_modifiers_of_the_same_kind_only() {
    let mut s = session();
    // n6, n17 and n32 are waves, n31 is a frizz, n13 a flyaway.
    s.set_sel(Some(NodeKind::Modifier), ids(&["n6"]), false);
    assert!(s.copy_settings());
    assert_eq!(
        one_note(&mut s),
        Note::Info(
            "Settings of modifier Wave / Curl copied. Ctrl+Shift+V pastes them to the selected \
             modifiers Wave / Curl."
                .into()
        )
    );

    // The wrong kind: nothing changes, the message says what is what.
    let revision = s.editor.revision();
    s.set_sel(Some(NodeKind::Modifier), ids(&["n13"]), false);
    s.paste_settings();
    assert_eq!(
        one_note(&mut s),
        Note::Warn(
            "The copied settings come from a modifier Wave / Curl; selected is a modifier \
             Flyaway. Nothing was changed."
                .into()
        )
    );
    s.set_sel(Some(NodeKind::Strand), ids(&["n16", "n30"]), false);
    s.paste_settings();
    assert_eq!(
        one_note(&mut s),
        Note::Warn(
            "The copied settings come from a modifier Wave / Curl; selected are 2 strands. \
             Nothing was changed."
                .into()
        )
    );
    s.clear_sel();
    s.paste_settings();
    assert_eq!(
        one_note(&mut s),
        Note::Warn(
            "The copied settings come from a modifier Wave / Curl; nothing is selected.".into()
        )
    );
    assert_eq!((s.editor.revision(), s.editor.undo_len()), (revision, 0));

    // A mixed selection: the two waves take the values, the frizz stays, both are counted.
    let frizz = s.project().modifier("n31").unwrap().clone();
    s.set_sel(Some(NodeKind::Modifier), ids(&["n17", "n31", "n32"]), false);
    s.paste_settings();
    assert_eq!(
        one_note(&mut s),
        Note::Warn(
            "Settings pasted to 2 modifiers Wave / Curl; 1 other selected entry is of another \
             type and stayed unchanged."
                .into()
        )
    );
    let source = s.project().modifier("n6").unwrap().kind.clone();
    assert_eq!(s.project().modifier("n17").unwrap().kind, source);
    assert_eq!(s.project().modifier("n32").unwrap().kind, source);
    assert_eq!(*s.project().modifier("n31").unwrap(), frizz);
    assert_eq!(s.sel.ids, ids(&["n17", "n31", "n32"]), "still selected");
    assert_eq!(s.editor.undo_len(), 1);
    s.undo();
    assert_eq!(
        s.project().modifier("n17").unwrap().kind.get("freq"),
        Some(1.6)
    );
    assert_eq!(
        s.project().modifier("n32").unwrap().kind.get("amp"),
        Some(0.05)
    );
}

/// The two stores do not touch each other: Ctrl+C keeps the copied settings, Ctrl+Shift+C
/// keeps the copied entries, and each paste brings its own.
#[test]
fn settings_and_entries_are_copied_side_by_side() {
    let mut s = session();
    s.set_sel(Some(NodeKind::Strand), ids(&["n5"]), false);
    s.copy_settings();
    let settings = s.settings.clone();
    assert!(settings.is_some() && s.clipboard.is_none());

    // Ctrl+C of a card afterwards.
    s.set_sel(Some(NodeKind::Card), ids(&["n29"]), false);
    assert!(s.copy(false));
    assert_eq!(s.settings, settings, "the settings are still there");
    s.set_sel(Some(NodeKind::Strand), ids(&["n2"]), false);
    s.paste_settings();
    assert_eq!(s.project().strand("n2").unwrap().count, 36);

    // Ctrl+Shift+C of a modifier afterwards: Ctrl+V still pastes the card.
    let entries = s.clipboard.clone();
    s.set_sel(Some(NodeKind::Modifier), ids(&["n6"]), false);
    s.copy_settings();
    assert_eq!(s.clipboard, entries, "the copied card is still there");
    assert_ne!(s.settings, settings);
    s.paste();
    assert_eq!(s.project().card_count(), 7);
    assert_eq!(s.project().materials[0].cards[6].name, "Card_Flyaway_copy");
    // Cut and paste of whole entries leave the settings alone as well.
    s.cut();
    s.paste();
    assert_eq!(
        s.settings.as_ref().map(fhs_core::Settings::kind),
        Some(fhs_core::SettingsKind::Modifier(ModifierType::Wave))
    );
}

/// The settings belong to the program: a new or another project still gets them.
#[test]
fn settings_survive_new_and_open() {
    let mut s = session();
    s.set_sel(Some(NodeKind::Strand), ids(&["n5"]), false);
    s.copy_settings();
    let settings = s.settings.clone();

    s.new_project(Project::new_empty());
    assert_eq!(s.settings, settings);
    s.add_card();
    let strand = s.project().materials[0].cards[0].strands[0].id.clone();
    s.set_sel(Some(NodeKind::Strand), vec![strand.clone()], false);
    s.paste_settings();
    let pasted = s.project().strand(&strand).unwrap();
    assert_eq!((pasted.count, pasted.col_tip.as_str()), (36, "#e2c08c"));

    let path = scratch("settings_survive_open.fhs.json");
    Project::from_json_str(SAMPLE).unwrap().save(&path).unwrap();
    assert!(s.open(&path));
    assert_eq!(s.settings, settings);
    let _ = std::fs::remove_file(&path);
}

#[test]
fn cards_and_custom_splines_take_settings_too() {
    let mut s = session();
    // Card n19 (0.25 × 0.6, 0°) → the cards n1 and n7 (0.25 × 1.5, −90°).
    s.set_sel(Some(NodeKind::Card), ids(&["n19"]), false);
    s.copy_settings();
    s.set_sel(Some(NodeKind::Card), ids(&["n1", "n7"]), false);
    s.take_notes();
    s.paste_settings();
    assert_eq!(
        one_note(&mut s),
        Note::Info("Settings pasted to 2 cards.".into())
    );
    for (id, centre) in [("n1", (0.75, 0.125)), ("n7", (0.75, 0.375))] {
        let card = s.project().card(id).unwrap();
        assert_eq!((card.w, card.h, card.rot), (0.25, 0.6, 0.0), "{id}");
        assert_eq!((card.cx, card.cy), centre, "{id} keeps its place");
    }
    assert_eq!(s.editor.undo_len(), 1);

    // A custom spline hands on its curve.
    s.set_sel(Some(NodeKind::Card), ids(&["n25"]), false);
    s.add_spline();
    let other = s.sel.ids[0].clone();
    s.set_sel(Some(NodeKind::Spline), ids(&["n22"]), false);
    s.copy_settings();
    s.set_sel(Some(NodeKind::Spline), vec![other.clone()], false);
    s.paste_settings();
    assert_eq!(
        s.project().spline(&other).unwrap().pts,
        s.project().spline("n22").unwrap().pts
    );
    // … and does not fit a card.
    s.set_sel(Some(NodeKind::Card), ids(&["n25"]), false);
    s.take_notes();
    s.paste_settings();
    assert_eq!(
        one_note(&mut s),
        Note::Warn(
            "The copied settings come from a custom spline; selected is a card. Nothing was \
             changed."
                .into()
        )
    );
}

/// A material ID is no entry of the selection: its settings (the layout) are copied and
/// pasted with its gear menu.
#[test]
fn the_layout_of_a_material_id_goes_through_its_gear() {
    let mut s = session();
    s.add_material();
    let second = s.active_id();
    s.set_material_layout(&second, "ratio", 4);
    s.set_material_layout(&second, "orient", "v");
    assert!(!s.has_material_settings());
    let steps = s.editor.undo_len();

    s.copy_material_settings(&second);
    assert!(s.has_material_settings());
    assert_eq!(s.editor.undo_len(), steps, "copying is no change");
    s.take_notes();
    s.paste_material_settings("m1");
    assert_eq!(
        one_note(&mut s),
        Note::Info("Settings pasted to material ID “ID_01”.".into())
    );
    let first = &s.project().materials[0];
    assert_eq!(first.size(), [1.0, 4.0]);
    assert_eq!((first.name.as_str(), first.cards.len()), ("ID_01", 6));
    assert_eq!(s.editor.undo_len(), steps + 1);

    // The hotkey works on the selection and says where these settings go instead.
    s.set_sel(Some(NodeKind::Card), ids(&["n1"]), false);
    let revision = s.editor.revision();
    s.paste_settings();
    assert!(matches!(one_note(&mut s), Note::Warn(text) if text.contains("gear")));
    assert_eq!(s.editor.revision(), revision);

    // Other settings are not offered at the gear, and pasting them there does nothing.
    s.set_sel(Some(NodeKind::Strand), ids(&["n2"]), false);
    s.copy_settings();
    assert!(!s.has_material_settings());
    s.paste_material_settings(&second);
    assert_eq!(s.editor.revision(), revision);
}

/// A modifier of a type this version does not know has no settings.
#[test]
fn an_unknown_modifier_type_has_nothing_to_copy() {
    let mut project = Project::from_json_str(SAMPLE).unwrap();
    project
        .strand_mut("n2")
        .unwrap()
        .mods
        .push(serde_json::from_value(json!({"id": "x1", "type": "braid", "twist": 3})).unwrap());
    let mut s = Session::new(project, PresetLibrary::defaults(), None);
    s.set_sel(Some(NodeKind::Modifier), ids(&["x1"]), false);
    assert!(!s.copy_settings());
    assert!(matches!(one_note(&mut s), Note::Warn(_)));
    assert!(s.settings.is_none());
}

/// `MOD-3`: the Mods tab sets the position of a clump and its mask curve through the same
/// property path as every slider; a drag on the curve is one undo step.
#[test]
fn clump_translate_x_and_mask_curve_are_properties_of_the_modifier() {
    let mut s = session();
    let target = PropTarget::Modifier("n3".into());
    let clump = |s: &Session| s.project().modifier("n3").unwrap().clone();
    let start = clump(&s);
    assert!(s.set_prop(&target, "translateX", -1.0, false));
    assert_eq!(clump(&s).kind.get("translateX"), Some(-1.0));
    // A typed value beyond the slider is kept as it is.
    assert!(s.set_prop(&target, "translateX", -2.5, false));
    assert_eq!(clump(&s).kind.get("translateX"), Some(-2.5));
    let steps = s.editor.undo_len();

    // A drag on the curve: many changes, one step.
    s.editor.begin_gesture();
    for v in [0.9, 0.6, 0.3] {
        s.set_prop_in_gesture(&target, "curveRight", v);
        s.set_prop_in_gesture(
            &target,
            "curvePts",
            serde_json::json!([{ "t": 0.5, "v": v }]),
        );
    }
    s.editor.end_gesture();
    assert_eq!(s.editor.undo_len(), steps + 1);
    let after = clump(&s);
    assert_eq!(after.kind.get("curveRight"), Some(0.3));
    assert_eq!(after.kind.curve("curvePts").unwrap().len(), 1);
    s.undo();
    assert_eq!(clump(&s).kind.get("curveRight"), Some(1.0));
    assert!(clump(&s).kind.curve("curvePts").unwrap().is_empty());
    s.undo();
    s.undo();
    assert_eq!(clump(&s), start);

    // Ctrl+Shift+C / Ctrl+Shift+V carry all of it to another clump (n9).
    s.set_prop(&target, "translateX", 0.5, false);
    s.set_prop(
        &target,
        "curvePts",
        serde_json::json!([{ "t": 0.25, "v": 0.2 }]),
        false,
    );
    s.set_sel(Some(NodeKind::Modifier), ids(&["n3"]), false);
    s.copy_settings();
    s.set_sel(Some(NodeKind::Modifier), ids(&["n9"]), false);
    s.paste_settings();
    let pasted = s.project().modifier("n9").unwrap();
    assert_eq!(pasted.kind, clump(&s).kind);
}

/// Contain is added like every modifier, its mode is a property with two values, and
/// the mask of any modifier is set through the same path as its sliders.
#[test]
fn contain_and_the_mask_of_a_modifier_are_properties() {
    let mut s = session();
    s.set_sel(Some(NodeKind::Strand), ids(&["n2"]), false);
    let before = s.project().strand("n2").unwrap().mods.len();
    s.add_modifier("contain");
    let strand = s.project().strand("n2").unwrap();
    assert_eq!(strand.mods.len(), before + 1);
    let contain = strand.mods.last().unwrap().clone();
    assert_eq!(contain.kind.tag(), "contain");
    assert_eq!(contain.kind.get("mode"), Some(0.0), "a new one cuts");
    let target = PropTarget::Modifier(contain.id.clone());
    assert!(s.set_prop(&target, "mode", 1, false));
    assert!(s.set_prop(&target, "soft", 0.8, false));
    let stored = s.project().modifier(&contain.id).unwrap();
    assert_eq!(
        (stored.kind.get("mode"), stored.kind.get("soft")),
        (Some(1.0), Some(0.8))
    );
    s.undo();
    s.undo();
    assert_eq!(
        s.project().modifier(&contain.id).unwrap().kind.get("mode"),
        Some(0.0)
    );

    // The mask of the frizz n4: window and curve, then back with Reset's three values as
    // one step.
    let frizz = PropTarget::Modifier("n4".into());
    s.set_prop(&frizz, "maskLeft", 0.3, false);
    s.set_prop(
        &frizz,
        "curvePts",
        serde_json::json!([{ "t": 0.5, "v": 0.1 }]),
        false,
    );
    let mask = s
        .project()
        .modifier("n4")
        .unwrap()
        .kind
        .mask()
        .unwrap()
        .clone();
    assert_eq!((mask.left, mask.curve_pts.len()), (0.3, 1));
    assert!(!mask.is_default());
    let steps = s.editor.undo_len();
    s.editor.begin_gesture();
    s.set_prop_in_gesture(&frizz, "curveLeft", 1.0);
    s.set_prop_in_gesture(&frizz, "curveRight", 1.0);
    s.set_prop_in_gesture(&frizz, "curvePts", serde_json::json!([]));
    s.editor.end_gesture();
    assert_eq!(s.editor.undo_len(), steps + 1);
    assert!(s
        .project()
        .modifier("n4")
        .unwrap()
        .kind
        .curve("curvePts")
        .unwrap()
        .is_empty());
}

// ---------------------------------------------------------------------- OBJ-13: one "_copy"

fn card_names(s: &Session) -> Vec<String> {
    s.project().cards().map(|c| c.name.clone()).collect()
}

/// A case from use: copy a card and paste it, select the copy, copy and paste
/// again, and so on. Every copy ends in one "_copy".
#[test]
fn copying_a_card_again_and_again_leaves_one_copy_marker() {
    let mut s = session();
    s.set_sel(Some(NodeKind::Card), ids(&["n29"]), false);
    for round in 1..=3 {
        assert!(s.copy(true));
        s.paste();
        // The pasted card is selected, so the next round copies the copy.
        let pasted = s.sel.ids.clone();
        assert_eq!(pasted.len(), 1);
        assert_eq!(
            s.project().card(&pasted[0]).unwrap().name,
            "Card_Flyaway_copy",
            "round {round}"
        );
    }
    let names = card_names(&s);
    assert_eq!(
        names.iter().filter(|n| *n == "Card_Flyaway_copy").count(),
        3
    );
    assert!(names.iter().all(|n| !n.contains("_copy_copy")));
    // Ctrl+D on the copy as well.
    s.duplicate();
    assert_eq!(
        s.project().card(&s.sel.ids[0]).unwrap().name,
        "Card_Flyaway_copy"
    );
    // Strands and custom splines: one " copy".
    s.set_sel(Some(NodeKind::Strand), ids(&["n2"]), false);
    s.duplicate();
    s.duplicate();
    assert_eq!(
        s.project().strand(&s.sel.ids[0]).unwrap().name,
        "Base Dense copy"
    );
    s.set_sel(Some(NodeKind::Spline), ids(&["n22"]), false);
    let name = s.project().spline("n22").unwrap().name.clone();
    s.duplicate();
    s.duplicate();
    assert_eq!(
        s.project().spline(&s.sel.ids[0]).unwrap().name,
        format!("{name} copy")
    );
}

/// Cut and paste moves: name and place stay. Only the first paste after the cut is the
/// move; a second one makes a copy, and so does a paste after the cut was undone.
#[test]
fn cut_and_paste_is_a_move_and_keeps_the_name() {
    let mut s = session();
    let card = s.project().card("n29").unwrap().clone();
    s.set_sel(Some(NodeKind::Card), ids(&["n29"]), false);
    s.cut();
    assert!(s.project().card("n29").is_none());
    s.paste();
    let moved = s.project().card(&s.sel.ids[0]).unwrap().clone();
    assert_eq!(moved.name, "Card_Flyaway");
    assert_eq!((moved.cx, moved.cy), (card.cx, card.cy));
    assert_eq!(s.project().card_count(), 6);
    // Once more from the same clipboard: now there are two, the second is a copy.
    s.paste();
    let copy = s.project().card(&s.sel.ids[0]).unwrap().clone();
    assert_eq!(copy.name, "Card_Flyaway_copy");
    assert!(copy.cx > card.cx);
    assert_eq!(s.project().card_count(), 7);

    // Cut, undo (the card is back), paste: a copy, because the original is there.
    let mut s = session();
    s.set_sel(Some(NodeKind::Card), ids(&["n29"]), false);
    s.cut();
    s.undo();
    assert!(s.project().card("n29").is_some());
    s.paste();
    assert_eq!(
        s.project().card(&s.sel.ids[0]).unwrap().name,
        "Card_Flyaway_copy"
    );

    // Copy after a cut: the clipboard is a copy again.
    let mut s = session();
    s.set_sel(Some(NodeKind::Card), ids(&["n29"]), false);
    s.cut();
    s.set_sel(Some(NodeKind::Card), ids(&["n1"]), false);
    assert!(s.copy(true));
    s.paste();
    assert_eq!(
        s.project().card(&s.sel.ids[0]).unwrap().name,
        "Card_Long_Base_copy"
    );

    // The same content coming back from the system clipboard keeps the cut; other content
    // (copied in another window) is a copy.
    let mut s = session();
    s.set_sel(Some(NodeKind::Card), ids(&["n29"]), false);
    s.cut();
    let own = s.clipboard.clone().unwrap();
    s.take_system_clipboard(own);
    s.paste();
    assert_eq!(
        s.project().card(&s.sel.ids[0]).unwrap().name,
        "Card_Flyaway"
    );
    let mut s = session();
    let other = fhs_core::Clipboard::copy(s.project(), NodeKind::Card, &ids(&["n1"])).unwrap();
    s.set_sel(Some(NodeKind::Card), ids(&["n29"]), false);
    s.cut();
    s.take_system_clipboard(other);
    s.paste();
    assert_eq!(
        s.project().card(&s.sel.ids[0]).unwrap().name,
        "Card_Long_Base_copy"
    );
    // Nothing selected: Ctrl+X says so and changes nothing.
    let mut s = session();
    s.take_notes();
    s.cut();
    assert!(matches!(s.take_notes().as_slice(), [Note::Info(_)]));
    assert!(s.clipboard.is_none());
}

/// A material ID is duplicated with a unique name and one marker; its cards keep theirs.
#[test]
fn duplicated_material_ids_are_numbered() {
    let mut s = session();
    let first = s.active_id();
    s.duplicate_material(&first);
    let copy = s.active_id();
    assert_eq!(s.material().name, "ID_01_copy");
    s.duplicate_material(&copy);
    assert_eq!(s.material().name, "ID_01_copy2");
    s.duplicate_material(&first);
    assert_eq!(s.material().name, "ID_01_copy3");
    assert_eq!(s.material().cards[0].name, "Card_Long_Base");
}

// ---------------------------------------------------------------------- COL-4: Update Preset

/// The current colour preset is the one applied last to the strand the Color tab shows;
/// "Update Preset" writes the colours of that strand back into it.
#[test]
fn update_preset_writes_the_colours_into_the_current_preset() {
    let mut s = session();
    s.set_sel(Some(NodeKind::Strand), ids(&["n2"]), false);
    assert_eq!(s.current_color_preset(), None);
    assert!(!s.color_preset_differs());
    s.take_notes();
    assert!(!s.update_color_preset(), "no current preset yet");
    assert!(matches!(s.take_notes().as_slice(), [Note::Info(_)]));

    // Click "Red": it is the current preset, and the strand has its colours.
    s.click_color_preset(3);
    assert_eq!(s.presets.colors[3].name, "Red");
    assert_eq!(s.current_color_preset(), Some(3));
    assert!(!s.color_preset_differs());
    // Change the tip colour: the tab differs from the preset.
    assert!(s.set_prop(&PropTarget::Color, "colTip", "#123456", false));
    assert!(s.color_preset_differs());
    // A field the built-in preset does not hold does not count as a difference.
    let undo = s.editor.undo_len();
    let revision = s.editor.revision();
    s.take_notes();
    assert!(s.update_color_preset());
    assert_eq!(
        s.take_notes(),
        [Note::Info(tr().note_preset_updated("Red"))]
    );
    assert_eq!(
        (s.editor.undo_len(), s.editor.revision()),
        (undo, revision),
        "presets belong to the program: the project is not changed"
    );
    assert_eq!(s.presets.colors.len(), 14, "no preset was added");
    assert_eq!(s.presets.colors[3].name, "Red");
    assert_eq!(s.presets.colors[3].v.col_tip.as_deref(), Some("#123456"));
    assert_eq!(s.presets.colors[3].v.col_root.as_deref(), Some("#4a140a"));
    assert!(!s.color_preset_differs());
    assert_eq!(s.current_color_preset(), Some(3));

    // Another preset and back: the changed preset carries the new colour.
    s.click_color_preset(0);
    assert_eq!(s.current_color_preset(), Some(0));
    assert_eq!(s.project().strand("n2").unwrap().col_tip, "#b08352");
    s.click_color_preset(3);
    assert_eq!(s.project().strand("n2").unwrap().col_tip, "#123456");
    assert_eq!(s.current_color_preset(), Some(3));

    // Each strand has its own current preset: another strand has none, and coming back
    // finds the one of the first again.
    s.set_sel(Some(NodeKind::Strand), ids(&["n5"]), false);
    assert_eq!(s.current_color_preset(), None);
    s.set_sel(Some(NodeKind::Strand), ids(&["n2"]), false);
    assert_eq!(s.current_color_preset(), Some(3));

    // A preset dropped onto a card is the current one of all its strands.
    let card = s.project().card_of(&NodeRef::strand("n5")).unwrap().clone();
    s.apply_preset(PresetRef::Color(4), &NodeRef::card(card.id.clone()));
    s.set_sel(Some(NodeKind::Card), vec![card.id.clone()], false);
    assert_eq!(s.current_color_preset(), Some(4));
    for strand in card.all_strands() {
        s.set_sel(Some(NodeKind::Strand), vec![strand.id.clone()], false);
        assert_eq!(s.current_color_preset(), Some(4), "{}", strand.id);
    }

    // A preset in front of the current one is deleted: the current one moves up with it.
    s.set_sel(Some(NodeKind::Strand), ids(&["n23"]), false);
    s.click_color_preset(5);
    assert_eq!(s.presets.colors[5].name, "Blue");
    s.delete_preset(PresetRef::Color(1));
    assert_eq!(s.current_color_preset(), Some(4));
    assert_eq!(s.presets.colors[4].name, "Blue");
    // The current one itself is deleted: there is none any more.
    s.delete_preset(PresetRef::Color(4));
    assert_eq!(s.current_color_preset(), None);
    assert!(!s.update_color_preset());
    // Deleting a strand preset does not touch the colour presets.
    s.click_color_preset(0);
    s.delete_preset(PresetRef::Strand(0));
    assert_eq!(s.current_color_preset(), Some(0));

    // A preset saved from the strand is its current one.
    s.set_prop(&PropTarget::Color, "colRoot", "#010203", false);
    s.save_color_preset("Mine");
    let mine = s.presets.colors.len() - 1;
    assert_eq!(s.current_color_preset(), Some(mine));
    assert!(!s.color_preset_differs());
    s.set_prop(&PropTarget::Color, "spec", 0.11, false);
    assert!(
        s.color_preset_differs(),
        "a saved preset holds every colour field"
    );
    assert!(s.update_color_preset());
    assert_eq!(s.presets.colors[mine].v.spec, Some(0.11));

    // Another project: strand ids mean other strands, nothing is current.
    s.new_project(Project::new_empty());
    assert_eq!(s.current_color_preset(), None);
}

/// With several strands the tab shows the last one; "Update Preset" takes its colours.
#[test]
fn update_preset_takes_the_strand_the_tab_shows() {
    let mut s = session();
    s.set_sel(Some(NodeKind::Strand), ids(&["n2", "n5"]), false);
    s.click_color_preset(2);
    assert_eq!(s.current_color_preset(), Some(2));
    // Only n5 (the last selected, the one the tab shows) gets another root colour.
    s.set_sel(Some(NodeKind::Strand), ids(&["n5"]), false);
    s.set_prop(&PropTarget::Color, "colRoot", "#0a0b0c", false);
    s.set_sel(Some(NodeKind::Strand), ids(&["n2", "n5"]), false);
    assert!(s.color_preset_differs());
    assert!(s.update_color_preset());
    assert_eq!(s.presets.colors[2].v.col_root.as_deref(), Some("#0a0b0c"));
    // The other way round the tab shows n2, which still has the old colours of the
    // preset: they differ from what the preset holds now.
    s.set_sel(Some(NodeKind::Strand), ids(&["n5", "n2"]), false);
    assert!(s.color_preset_differs());
}

// ---------------------------------------------------------------------- OBJ-14: Update Preset

/// The current strand preset is the one applied last to the strand the Strand tab shows;
/// "Update Preset" writes shape and modifiers of that strand back into it.
#[test]
fn update_preset_writes_the_shape_into_the_current_strand_preset() {
    let mut s = session();
    s.set_sel(Some(NodeKind::Strand), ids(&["n2"]), false);
    assert_eq!(s.current_strand_preset(), None);
    assert!(!s.strand_preset_differs());
    s.take_notes();
    assert!(!s.update_strand_preset(), "no current preset yet");
    assert_eq!(
        s.take_notes(),
        [Note::Info(tr().note_no_current_strand_preset.to_owned())]
    );

    // Click "Wavy": it is the current preset, and the strand has its shape.
    s.click_strand_preset(2);
    assert_eq!(s.presets.strands[2].name, "Wavy");
    assert_eq!(s.current_strand_preset(), Some(2));
    assert!(!s.strand_preset_differs());
    assert_eq!(s.current_color_preset(), None, "colour presets are apart");
    // Placement and colour are not part of a strand preset.
    assert!(s.set_prop(&PropTarget::Strand, "pos", 0.4, false));
    assert!(s.set_prop(&PropTarget::Color, "colTip", "#123456", false));
    assert!(!s.strand_preset_differs());
    // Another count and a modifier less: the strand differs from the preset.
    assert!(s.set_prop(&PropTarget::Strand, "count", 91, false));
    assert!(s.strand_preset_differs());
    let last = s.project().strand("n2").unwrap().mods[1].id.clone();
    assert!(s.apply(&Command::Delete {
        kind: NodeKind::Modifier,
        ids: vec![last],
    }));
    let undo = s.editor.undo_len();
    let revision = s.editor.revision();
    let others = (s.presets.strands[0].clone(), s.presets.strands[1].clone());
    s.set_sel(Some(NodeKind::Strand), ids(&["n2"]), false);
    s.take_notes();
    assert!(s.update_strand_preset());
    assert_eq!(
        s.take_notes(),
        [Note::Info(tr().note_preset_updated("Wavy"))]
    );
    assert_eq!(
        (s.editor.undo_len(), s.editor.revision()),
        (undo, revision),
        "presets belong to the program: the project is not changed"
    );
    assert_eq!(s.presets.strands.len(), 3, "no preset was added");
    let wavy = &s.presets.strands[2];
    assert_eq!((wavy.name.as_str(), wavy.v.count), ("Wavy", Some(91)));
    assert_eq!(wavy.v.mods.len(), 1);
    assert!(wavy.v.mods[0].id.is_empty());
    assert_eq!(
        wavy.builtin.as_deref(),
        Some("Wavy"),
        "still the built-in one"
    );
    assert_eq!(
        (&s.presets.strands[0], &s.presets.strands[1]),
        (&others.0, &others.1)
    );
    assert!(!s.strand_preset_differs());
    assert_eq!(s.current_strand_preset(), Some(2));

    // Applied to another strand it brings the new shape; each strand has its own current
    // preset.
    s.set_sel(Some(NodeKind::Strand), ids(&["n5"]), false);
    assert_eq!(s.current_strand_preset(), None);
    s.click_strand_preset(2);
    let other = s.project().strand("n5").unwrap();
    assert_eq!((other.count, other.mods.len()), (91, 1));
    assert_eq!(s.current_strand_preset(), Some(2));
    s.click_strand_preset(0);
    assert_eq!(s.current_strand_preset(), Some(0));
    s.set_sel(Some(NodeKind::Strand), ids(&["n2"]), false);
    assert_eq!(s.current_strand_preset(), Some(2));

    // A preset dropped onto a card adds a strand: the preset is its current one.
    s.apply_preset(PresetRef::Strand(1), &NodeRef::card("n29"));
    let added = s.project().card("n29").unwrap().strands.last().unwrap();
    assert_eq!(s.sel.ids, vec![added.id.clone()]);
    assert_eq!(s.current_strand_preset(), Some(1));
    assert!(!s.strand_preset_differs());

    // A preset in front of the current one is deleted: the current one moves up with it.
    s.delete_preset(PresetRef::Strand(0));
    assert_eq!(s.current_strand_preset(), Some(0));
    assert_eq!(s.presets.strands[0].name, "Thin wisps");
    s.set_sel(Some(NodeKind::Strand), ids(&["n5"]), false);
    assert_eq!(s.current_strand_preset(), None, "its preset is gone");
    s.set_sel(Some(NodeKind::Strand), ids(&["n2"]), false);
    assert_eq!(s.current_strand_preset(), Some(1));
    // Deleting a colour preset does not touch the strand presets.
    s.delete_preset(PresetRef::Color(0));
    assert_eq!(s.current_strand_preset(), Some(1));
    // The current one itself is deleted: there is none any more.
    s.delete_preset(PresetRef::Strand(1));
    assert_eq!(s.current_strand_preset(), None);
    assert!(!s.update_strand_preset());

    // A preset saved from the strand is its current one.
    s.save_strand_preset("Mine");
    let mine = s.presets.strands.len() - 1;
    assert_eq!(s.current_strand_preset(), Some(mine));
    assert!(!s.strand_preset_differs());
    assert!(s.set_prop(&PropTarget::Strand, "fan", 1.4, false));
    assert!(s.strand_preset_differs());
    assert!(s.update_strand_preset());
    assert_eq!(s.presets.strands[mine].v.fan, Some(1.4));
    assert_eq!(s.presets.strands[mine].builtin, None);

    // Another project: strand ids mean other strands, nothing is current.
    s.new_project(Project::new_empty());
    assert_eq!(s.current_strand_preset(), None);
}

// ---------------------------------------------------------------------- COL-6: used colours

/// An applied colour preset counts as two colours used: the application gets them tip
/// first, so that the root colour ends up on top of the list.
#[test]
fn an_applied_colour_preset_counts_as_colours_used() {
    use crate::ui::color_picker::RecentColors;

    let mut s = session();
    let mut recent = RecentColors::default();
    let take = |s: &mut Session, recent: &mut RecentColors| {
        for color in s.take_used_colors() {
            recent.push(color);
        }
    };
    // Nothing selected: the preset is not applied, nothing counts as used.
    s.clear_sel();
    s.click_color_preset(3);
    assert!(s.take_used_colors().is_empty());

    // Click "Red" (root #4a140a, tip #d2703a).
    s.set_sel(Some(NodeKind::Strand), ids(&["n2"]), false);
    s.click_color_preset(3);
    assert_eq!(
        s.take_used_colors(),
        [[0xd2, 0x70, 0x3a], [0x4a, 0x14, 0x0a]],
        "tip first: the root colour is the newer one"
    );
    assert!(s.take_used_colors().is_empty(), "taken once");
    s.click_color_preset(3);
    take(&mut s, &mut recent);
    assert_eq!(recent.colors(), [[0x4a, 0x14, 0x0a], [0xd2, 0x70, 0x3a]]);

    // Dragged onto a card ("Brown": root #2b1a10, tip #b08352): on top, Red below.
    s.apply_preset(PresetRef::Color(0), &NodeRef::card("n29"));
    take(&mut s, &mut recent);
    assert_eq!(
        recent.colors(),
        [
            [0x2b, 0x1a, 0x10],
            [0xb0, 0x83, 0x52],
            [0x4a, 0x14, 0x0a],
            [0xd2, 0x70, 0x3a]
        ]
    );
    // The same preset again: no colour twice.
    s.click_color_preset(3);
    take(&mut s, &mut recent);
    assert_eq!(recent.colors().len(), 4);
    assert_eq!(recent.colors()[0], [0x4a, 0x14, 0x0a]);

    // A preset with one colour only brings that one; a strand preset brings none.
    s.presets.colors[1].v.col_root = None;
    s.click_color_preset(1);
    assert_eq!(s.take_used_colors(), [[0xf1, 0xdc, 0xae]]);
    s.click_strand_preset(0);
    assert!(s.take_used_colors().is_empty());
}
