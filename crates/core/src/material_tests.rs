//! Tests of the commands around material IDs (`MAT-1` to `MAT-5`, `MAT-8`), on the sample
//! project: one material ID `m1` ("ID_01", 2:1 horizontal) with the cards n1, n7, n15, n19,
//! n25 and n29.

use super::*;
use crate::clipboard::Clipboard;
use crate::model::{Orient, FIRST_MATERIAL_ID};
use crate::Editor;
use serde_json::json;

const SAMPLE: &str = include_str!("../../../samples/LongHair_A.fhs.json");

fn sample() -> Project {
    Project::from_json_str(SAMPLE).unwrap()
}

fn run(p: &mut Project, cmd: Command) -> Outcome {
    apply(p, &cmd).unwrap_or_else(|e| panic!("{cmd:?} failed: {e}"))
}

fn fails(p: &Project, cmd: Command) -> CommandError {
    let mut copy = p.clone();
    apply(&mut copy, &cmd).expect_err("command should fail")
}

fn props(v: Value) -> Props {
    v.as_object().expect("props are an object").clone()
}

fn add(p: &mut Project, name: &str) -> String {
    run(
        p,
        Command::MaterialAdd {
            name: Some(name.to_owned()),
            ratio: None,
            orient: None,
            index: None,
        },
    )
    .materials
    .remove(0)
}

fn names(p: &Project) -> Vec<&str> {
    p.materials.iter().map(|m| m.name.as_str()).collect()
}

fn card_ids(p: &Project, material: &str) -> Vec<String> {
    p.material(material)
        .unwrap()
        .cards
        .iter()
        .map(|c| c.id.clone())
        .collect()
}

fn move_cards(ids: &[&str], material: &str, index: Option<usize>) -> Command {
    Command::CardMove {
        ids: owned(ids),
        material: material.to_owned(),
        index,
    }
}

#[test]
fn material_ids_are_added_with_names_and_layouts() {
    let mut p = sample();
    let out = run(
        &mut p,
        Command::MaterialAdd {
            name: None,
            ratio: None,
            orient: None,
            index: None,
        },
    );
    assert_eq!(out.materials, vec!["m2"]);
    assert!(out.created.is_empty());
    assert_eq!(names(&p), ["ID_01", "ID_02"]);
    let m = &p.materials[1];
    assert_eq!((m.ratio, m.orient, m.open), (1.0, Orient::Horizontal, true));
    assert!(m.cards.is_empty());

    let out = run(
        &mut p,
        Command::MaterialAdd {
            name: Some("  Fringe ".into()),
            ratio: Some(4.0),
            orient: Some(Orient::Vertical),
            index: Some(0),
        },
    );
    assert_eq!(out.materials, vec!["m3"]);
    assert_eq!(names(&p), ["Fringe", "ID_01", "ID_02"]);
    assert_eq!(p.materials[0].size(), [1.0, 4.0]);
    // The ids of cards and strands are untouched by material ids.
    assert_eq!(IdAlloc::for_project(&p).next_id(), "n33");

    assert!(matches!(
        fails(
            &p,
            Command::MaterialAdd {
                name: Some("Fringe".into()),
                ratio: None,
                orient: None,
                index: None
            }
        ),
        CommandError::Invalid(m) if m.contains("already called")
    ));
    for bad in [0.5, f64::NAN] {
        fails(
            &p,
            Command::MaterialAdd {
                name: None,
                ratio: Some(bad),
                orient: None,
                index: None,
            },
        );
    }
    fails(
        &p,
        Command::MaterialAdd {
            name: Some(" ".into()),
            ratio: None,
            orient: None,
            index: None,
        },
    );
}

#[test]
fn material_set_renames_and_sets_the_layout() {
    let mut p = sample();
    let second = add(&mut p, "Fringe");
    run(
        &mut p,
        Command::MaterialSet {
            ids: vec![second.clone()],
            props: props(json!({"name": " Bangs ", "ratio": 8, "orient": "v"})),
        },
    );
    let m = p.material(&second).unwrap();
    assert_eq!(m.name, "Bangs");
    assert_eq!(m.size(), [1.0, 8.0]);
    assert_eq!(m.texture_size(4096), [512, 4096]);
    assert_eq!(p.first_material().size(), [2.0, 1.0], "the other one stays");

    // Several at once: the layout, but not a name.
    run(
        &mut p,
        Command::MaterialSet {
            ids: vec![FIRST_MATERIAL_ID.into(), second.clone()],
            props: props(json!({"ratio": 4, "orient": "h"})),
        },
    );
    assert!(p.materials.iter().all(|m| m.size() == [4.0, 1.0]));
    fails(
        &p,
        Command::MaterialSet {
            ids: vec![FIRST_MATERIAL_ID.into(), second.clone()],
            props: props(json!({"name": "Same"})),
        },
    );
    // By name instead of id, for scripts.
    run(
        &mut p,
        Command::MaterialSet {
            ids: vec!["Bangs".into()],
            props: props(json!({"open": false})),
        },
    );
    assert!(!p.material(&second).unwrap().open);

    for bad in [
        json!({"name": "ID_01"}),
        json!({"name": ""}),
        json!({"name": 3}),
        json!({"ratio": 0.5}),
        json!({"orient": "auto"}),
        json!({"cards": []}),
        json!({"id": "m9"}),
    ] {
        fails(
            &p,
            Command::MaterialSet {
                ids: vec![second.clone()],
                props: props(bad),
            },
        );
    }
    // Keeping its own name is no clash.
    run(
        &mut p,
        Command::MaterialSet {
            ids: vec![second.clone()],
            props: props(json!({"name": "Bangs"})),
        },
    );
    assert!(matches!(
        fails(
            &p,
            Command::MaterialSet {
                ids: vec!["nope".into()],
                props: Props::new()
            }
        ),
        CommandError::NoMaterial(id) if id == "nope"
    ));
}

/// `document_set` of projects with one UV space still works: the layout goes to the first
/// material ID, or to the one the call names.
#[test]
fn document_set_reaches_the_layout_of_a_material_id() {
    let mut p = sample();
    let second = add(&mut p, "Fringe");
    run(
        &mut p,
        Command::DocumentSet {
            props: props(json!({"ratio": 4, "orient": "v", "grid": false})),
            material: None,
        },
    );
    assert_eq!(p.first_material().size(), [1.0, 4.0]);
    assert!(!p.doc.grid);
    assert_eq!(p.material(&second).unwrap().size(), [1.0, 1.0]);
    run(
        &mut p,
        Command::DocumentSet {
            props: props(json!({"ratio": 2})),
            material: Some("Fringe".into()),
        },
    );
    assert_eq!(p.material(&second).unwrap().size(), [2.0, 1.0]);
    assert_eq!(p.first_material().size(), [1.0, 4.0]);
    fails(
        &p,
        Command::DocumentSet {
            props: props(json!({"grid": true})),
            material: Some("nope".into()),
        },
    );
}

/// `DOC-6`: the interpolation of the hair splines is a document property with an undo step.
#[test]
fn document_set_changes_the_interpolation() {
    use crate::{Editor, Interpolation};
    let mut editor = Editor::new(sample());
    assert_eq!(
        editor.project().doc.interpolation(),
        Interpolation::default()
    );
    let set = |values: serde_json::Value| Command::DocumentSet {
        props: props(values),
        material: None,
    };
    editor
        .apply(&set(json!({"adaptive": false, "steps": 8})))
        .unwrap();
    assert_eq!(
        editor.project().doc.interpolation(),
        Interpolation::fixed(8)
    );
    // The steps alone, while adaptive stays off.
    editor.apply(&set(json!({"steps": 512}))).unwrap();
    assert_eq!(editor.project().doc.steps, 512);
    assert!(editor.undo());
    assert!(editor.undo());
    assert_eq!(
        editor.project().doc.interpolation(),
        Interpolation::default()
    );
    assert!(editor.redo());
    assert!(!editor.project().doc.adaptive);
    // Out of range or not a whole number: refused, nothing changes.
    for bad in [json!(0), json!(513), json!(2.5), json!(-3), json!("many")] {
        assert!(editor.apply(&set(json!({"steps": bad}))).is_err());
    }
    assert!(editor.apply(&set(json!({"adaptive": "yes"}))).is_err());
    assert_eq!(editor.project().doc.steps, 8);
    // It is written to the file and read back.
    let saved = editor.project().to_json_string();
    let again = Project::from_json_str(&saved).unwrap();
    assert_eq!(again.doc.interpolation(), Interpolation::fixed(8));
}

/// A file from before the interpolation existed has none of its fields: adaptive, 24 steps.
#[test]
fn a_file_without_interpolation_is_adaptive() {
    let p = Project::from_json_str(
        r#"{"format":"FastHairStrand","version":5,"doc":{"grid":false},
            "materials":[{"id":"m1","name":"ID_01"}]}"#,
    )
    .unwrap();
    assert!(p.doc.adaptive);
    assert_eq!(p.doc.steps, 24);
    assert_eq!(p.version, 5, "no new format version");
    // Only one of the two fields: the other gets its default.
    let p = Project::from_json_str(
        r#"{"format":"FastHairStrand","version":5,"doc":{"adaptive":false},
            "materials":[{"id":"m1","name":"ID_01"}]}"#,
    )
    .unwrap();
    assert_eq!(p.doc.interpolation(), crate::Interpolation::fixed(24));
}

#[test]
fn material_ids_are_deleted_but_never_the_last() {
    let mut p = sample();
    let second = add(&mut p, "Fringe");
    let third = add(&mut p, "Flyaways");
    run(&mut p, move_cards(&["n19"], &second, None));
    for (slot, material) in [("M_A", &second), ("M_B", &third)] {
        run(
            &mut p,
            Command::SlotAssign {
                slots: vec![SlotRef::new("Hair", slot)],
                material: Some(material.clone()),
            },
        );
    }

    let out = run(
        &mut p,
        Command::MaterialDelete {
            ids: vec![second.clone()],
        },
    );
    assert_eq!(out.selection, Some(Vec::new()));
    assert_eq!(names(&p), ["ID_01", "Flyaways"]);
    assert!(p.card("n19").is_none(), "its cards go with it");
    assert!(p.strand("n23").is_none());
    // The slot that showed it is automatic again; the other assignment stays.
    assert_eq!(p.scene.slot("Hair", "M_A"), None);
    assert_eq!(p.scene.slot("Hair", "M_B"), Some(third.as_str()));
    assert_eq!(p.assigned_material("Hair", "M_A"), None);

    // Both at once would leave none.
    let err = fails(
        &p,
        Command::MaterialDelete {
            ids: vec![FIRST_MATERIAL_ID.into(), third.clone()],
        },
    );
    assert!(matches!(err, CommandError::Invalid(m) if m.contains("at least one")));
    // The first one may go as long as another remains; it then is the first.
    run(
        &mut p,
        Command::MaterialDelete {
            ids: vec![FIRST_MATERIAL_ID.into(), FIRST_MATERIAL_ID.into()],
        },
    );
    assert_eq!(names(&p), ["Flyaways"]);
    assert_eq!(p.card_count(), 0);
    fails(&p, Command::MaterialDelete { ids: vec![third] });
    fails(
        &p,
        Command::MaterialDelete {
            ids: vec!["nope".into()],
        },
    );
}

#[test]
fn material_ids_move_and_duplicate() {
    let mut p = sample();
    let second = add(&mut p, "Fringe");
    add(&mut p, "Flyaways");
    run(
        &mut p,
        Command::MaterialMove {
            id: second.clone(),
            index: 0,
        },
    );
    assert_eq!(names(&p), ["Fringe", "ID_01", "Flyaways"]);
    run(
        &mut p,
        Command::MaterialMove {
            id: second.clone(),
            index: 99,
        },
    );
    assert_eq!(names(&p), ["ID_01", "Flyaways", "Fringe"]);

    run(
        &mut p,
        Command::MaterialSet {
            ids: vec![FIRST_MATERIAL_ID.into()],
            props: props(json!({"ratio": 4, "orient": "v"})),
        },
    );
    let out = run(
        &mut p,
        Command::MaterialDuplicate {
            ids: vec![FIRST_MATERIAL_ID.into()],
        },
    );
    assert_eq!(out.materials.len(), 1);
    assert_eq!(names(&p), ["ID_01", "ID_01_copy", "Flyaways", "Fringe"]);
    let copy = p.material(&out.materials[0]).unwrap();
    assert_eq!(copy.size(), [1.0, 4.0]);
    assert_eq!(copy.cards.len(), 6);
    assert_eq!(copy.cards[0].name, "Card_Long_Base");
    assert_eq!(p.card_count(), 12);
    assert_eq!(p.strand_count(), 18);
    // Every copied entry has an id of its own.
    let mut all = Vec::new();
    p.for_each_id(|id| all.push(id.to_owned()));
    let unique: std::collections::HashSet<&String> = all.iter().collect();
    assert_eq!(unique.len(), all.len());
    // A second copy gets another name, with one copy marker (`OBJ-13`).
    run(
        &mut p,
        Command::MaterialDuplicate {
            ids: vec![FIRST_MATERIAL_ID.into()],
        },
    );
    assert_eq!(p.materials[1].name, "ID_01_copy2");
}

#[test]
fn cards_move_between_material_ids_and_keep_their_place_in_uv() {
    let mut p = sample();
    let second = add(&mut p, "Fringe"); // 1:1, the sample is 2:1
    let before = p.card("n19").unwrap().clone();
    let out = run(&mut p, move_cards(&["n19", "n25"], &second, None));
    assert_eq!(
        out.selection,
        Some(vec![NodeRef::card("n19"), NodeRef::card("n25")])
    );
    assert_eq!(card_ids(&p, "m1"), ["n1", "n7", "n15", "n29"]);
    assert_eq!(card_ids(&p, &second), ["n19", "n25"]);
    let moved = p.card("n19").unwrap();
    // Same UV: 1.625 of 2 wide becomes 0.8125 of 1 wide; the height is the same.
    assert!((moved.cx - before.cx / 2.0).abs() < 1e-12);
    assert_eq!(moved.cy, before.cy);
    assert_eq!(
        (moved.w, moved.h, moved.rot),
        (before.w, before.h, before.rot)
    );
    assert_eq!(
        moved.strands, before.strands,
        "the content moves along unchanged"
    );
    assert_eq!(moved.splines, before.splines);
    assert_eq!(p.material_of(&NodeRef::strand("n23")), Some(1));
    assert_eq!(p.material_of(&NodeRef::card("n1")), Some(0));

    // To a position; `index` counts among the cards of the target.
    run(&mut p, move_cards(&["n1"], &second, Some(1)));
    assert_eq!(card_ids(&p, &second), ["n19", "n1", "n25"]);
    // Reordering inside one material ID changes no coordinates.
    let at = (p.card("n25").unwrap().cx, p.card("n25").unwrap().cy);
    run(&mut p, move_cards(&["n25"], &second, Some(0)));
    assert_eq!(card_ids(&p, &second), ["n25", "n19", "n1"]);
    assert_eq!((p.card("n25").unwrap().cx, p.card("n25").unwrap().cy), at);
    // A card dropped onto its own place stays there.
    run(&mut p, move_cards(&["n19"], &second, Some(1)));
    assert_eq!(card_ids(&p, &second), ["n25", "n19", "n1"]);
    // Back, by name of the material ID.
    run(&mut p, move_cards(&["n19"], "ID_01", Some(0)));
    assert!((p.card("n19").unwrap().cx - before.cx).abs() < 1e-12);
    assert_eq!(card_ids(&p, "m1")[0], "n19");

    assert!(matches!(
        fails(&p, move_cards(&["n2"], &second, None)),
        CommandError::NotFound {
            kind: NodeKind::Card,
            ..
        }
    ));
    assert!(matches!(
        fails(&p, move_cards(&["n7"], "nope", None)),
        CommandError::NoMaterial(_)
    ));
}

#[test]
fn new_and_pasted_cards_go_into_the_named_material_id() {
    let mut p = sample();
    let second = add(&mut p, "Fringe");
    let out = run(
        &mut p,
        Command::CardAdd {
            name: None,
            frame: None,
            with_strand: true,
            material: Some(second.clone()),
        },
    );
    let id = out.created[0].id.clone();
    assert_eq!(card_ids(&p, &second), std::slice::from_ref(&id));
    let card = p.card(&id).unwrap();
    // Centred in the square UV space of that material ID, not in the 2:1 one.
    assert_eq!((card.cx, card.cy), (0.5, 0.5));
    assert_eq!(
        card.name, "Card_07",
        "cards are numbered across the project"
    );
    // Without a material ID: the first, as before.
    let out = run(
        &mut p,
        Command::CardAdd {
            name: None,
            frame: None,
            with_strand: false,
            material: None,
        },
    );
    assert_eq!(p.material_of(&out.created[0]), Some(0));

    let clipboard = Clipboard::copy(&p, NodeKind::Card, &owned(&["n29"])).unwrap();
    let out = run(
        &mut p,
        Command::Paste {
            clipboard: clipboard.clone(),
            targets: Vec::new(),
            material: Some(second.clone()),
            moved: false,
        },
    );
    assert_eq!(p.material_of(&out.created[0]), Some(1));
    let pasted = p.card(&out.created[0].id).unwrap();
    assert!(pasted.cx <= 1.0, "inside the smaller UV space");
    let out = run(
        &mut p,
        Command::Paste {
            clipboard,
            targets: Vec::new(),
            material: None,
            moved: false,
        },
    );
    assert_eq!(p.material_of(&out.created[0]), Some(0));
    // Strands are pasted into cards wherever those lie.
    let strands = Clipboard::copy(&p, NodeKind::Strand, &owned(&["n2"])).unwrap();
    let out = run(
        &mut p,
        Command::Paste {
            clipboard: strands,
            targets: vec![NodeRef::card(id)],
            material: None,
            moved: false,
        },
    );
    assert_eq!(p.material_of(&out.created[0]), Some(1));
}

/// Everything that addresses entries by id works in every material ID.
#[test]
fn commands_reach_entries_of_every_material_id() {
    let mut p = sample();
    let second = add(&mut p, "Fringe");
    run(&mut p, move_cards(&["n19"], &second, None));

    run(&mut p, Command::strand_set(&["n23", "n2"], "count", 77));
    assert_eq!(p.strand("n23").unwrap().count, 77);
    assert_eq!(p.strand("n2").unwrap().count, 77);
    run(&mut p, Command::card_set(&["n19", "n1"], "u", 0.5));
    assert_eq!(p.card("n19").unwrap().cx, 0.5, "u of a 1:1 UV space");
    assert_eq!(p.card("n1").unwrap().cx, 1.0, "u of a 2:1 UV space");
    run(
        &mut p,
        Command::SplineTranslate {
            ids: owned(&["n22"]),
            du: 0.1,
            dv: 0.0,
        },
    );
    let out = run(
        &mut p,
        Command::StrandAdd {
            parent: NodeRef::spline("n22"),
            name: None,
            props: Props::new(),
        },
    );
    assert_eq!(p.material_of(&out.created[0]), Some(1));
    // A strand moves between cards of different material IDs.
    run(
        &mut p,
        Command::StrandMove {
            ids: owned(&["n2"]),
            target: NodeRef::card("n19"),
        },
    );
    assert_eq!(p.material_of(&NodeRef::strand("n2")), Some(1));
    let out = run(&mut p, Command::duplicate(NodeKind::Card, &["n19"]));
    assert_eq!(
        p.material_of(&out.created[0]),
        Some(1),
        "next to its original"
    );
    run(
        &mut p,
        Command::set_visible(NodeKind::Card, &["n19", "n7"], false),
    );
    run(&mut p, Command::ShowAll);
    assert!(p.cards().all(|c| c.visible));
    run(&mut p, Command::delete(NodeKind::Card, &["n19", "n7"]));
    assert!(p.card("n19").is_none() && p.card("n7").is_none());
    assert_eq!(p.materials.len(), 2, "an empty material ID stays");
}

#[test]
fn slots_are_assigned_and_released() {
    let mut p = sample();
    let second = add(&mut p, "Fringe");
    run(
        &mut p,
        Command::SlotAssign {
            slots: vec![
                SlotRef::new("Hair_Fringe", "M_Fringe"),
                SlotRef::new("Hair_Long_Back", "M_Fringe"),
            ],
            material: Some("Fringe".into()),
        },
    );
    assert_eq!(
        p.scene.slot("Hair_Fringe", "M_Fringe"),
        Some(second.as_str())
    );
    assert_eq!(p.assigned_material("Hair_Long_Back", "M_Fringe"), Some(1));
    assert_eq!(p.assigned_material("Hair_Long_Back", "M_Long"), None);
    // One material ID may serve several slots; a slot shows exactly one.
    run(
        &mut p,
        Command::SlotAssign {
            slots: vec![SlotRef::new("Hair_Fringe", "M_Fringe")],
            material: Some(FIRST_MATERIAL_ID.into()),
        },
    );
    assert_eq!(p.assigned_material("Hair_Fringe", "M_Fringe"), Some(0));
    run(
        &mut p,
        Command::SlotAssign {
            slots: vec![SlotRef::new("Hair_Fringe", "M_Fringe")],
            material: None,
        },
    );
    assert_eq!(p.assigned_material("Hair_Fringe", "M_Fringe"), None);
    assert!(!p.scene.slots.contains_key("Hair_Fringe"));
    fails(
        &p,
        Command::SlotAssign {
            slots: vec![SlotRef::new("Hair_Fringe", "M_Fringe")],
            material: Some("nope".into()),
        },
    );
    fails(
        &p,
        Command::SlotAssign {
            slots: vec![SlotRef::new(" ", "M")],
            material: None,
        },
    );
    // Another scene file: the names mean other meshes.
    run(
        &mut p,
        Command::SceneSet {
            mesh_file: "Other.glb".into(),
        },
    );
    assert!(p.scene.slots.is_empty());
}

#[test]
fn material_commands_are_stable_json() {
    let cases = [
        (
            json!({"cmd": "material_add"}),
            Command::MaterialAdd {
                name: None,
                ratio: None,
                orient: None,
                index: None,
            },
        ),
        (
            json!({"cmd": "material_add", "name": "Fringe", "ratio": 4, "orient": "v", "index": 0}),
            Command::MaterialAdd {
                name: Some("Fringe".into()),
                ratio: Some(4.0),
                orient: Some(Orient::Vertical),
                index: Some(0),
            },
        ),
        (
            json!({"cmd": "material_set", "ids": ["m1"], "props": {"ratio": 8}}),
            Command::MaterialSet {
                ids: owned(&["m1"]),
                props: props(json!({"ratio": 8})),
            },
        ),
        (
            json!({"cmd": "material_delete", "ids": ["m2"]}),
            Command::MaterialDelete {
                ids: owned(&["m2"]),
            },
        ),
        (
            json!({"cmd": "material_move", "id": "m2", "index": 0}),
            Command::MaterialMove {
                id: "m2".into(),
                index: 0,
            },
        ),
        (
            json!({"cmd": "material_duplicate", "ids": ["m1"]}),
            Command::MaterialDuplicate {
                ids: owned(&["m1"]),
            },
        ),
        (
            json!({"cmd": "card_move", "ids": ["n1"], "material": "m2"}),
            move_cards(&["n1"], "m2", None),
        ),
        (
            json!({"cmd": "slot_assign", "slots": [{"mesh": "Hair", "slot": "M_A"}], "material": "m2"}),
            Command::SlotAssign {
                slots: vec![SlotRef::new("Hair", "M_A")],
                material: Some("m2".into()),
            },
        ),
        (
            json!({"cmd": "slot_assign", "slots": [{"mesh": "Hair", "slot": "M_A"}]}),
            Command::SlotAssign {
                slots: vec![SlotRef::new("Hair", "M_A")],
                material: None,
            },
        ),
        (
            json!({"cmd": "document_set", "props": {"ratio": 2}, "material": "m2"}),
            Command::DocumentSet {
                props: props(json!({"ratio": 2})),
                material: Some("m2".into()),
            },
        ),
        (
            json!({"cmd": "card_add", "material": "Fringe"}),
            Command::CardAdd {
                name: None,
                frame: None,
                with_strand: true,
                material: Some("Fringe".into()),
            },
        ),
    ];
    for (text, command) in cases {
        let parsed: Command = serde_json::from_value(text.clone()).unwrap();
        assert_eq!(parsed, command, "{text}");
    }
    // Calls written before there were material IDs read as before, and are written without
    // the new field.
    let old: Command =
        serde_json::from_value(json!({"cmd": "document_set", "props": {"grid": false}})).unwrap();
    assert_eq!(
        serde_json::to_value(&old).unwrap(),
        json!({"cmd": "document_set", "props": {"grid": false}})
    );
    let outcome = serde_json::to_value(Outcome::default()).unwrap();
    assert!(outcome.get("materials").is_none());
}

#[test]
fn material_changes_are_undo_steps() {
    let mut e = Editor::new(sample());
    let start = e.project().clone();
    let second = e
        .apply(&Command::MaterialAdd {
            name: Some("Fringe".into()),
            ratio: Some(4.0),
            orient: None,
            index: None,
        })
        .unwrap()
        .materials
        .remove(0);
    e.apply(&move_cards(&["n19", "n25"], &second, None))
        .unwrap();
    e.apply(&Command::SlotAssign {
        slots: vec![SlotRef::new("Hair_Fringe", "M_Fringe")],
        material: Some(second.clone()),
    })
    .unwrap();
    e.apply(&Command::MaterialSet {
        ids: vec![second.clone()],
        props: props(json!({"name": "Bangs", "orient": "v"})),
    })
    .unwrap();
    e.apply(&Command::MaterialMove {
        id: second.clone(),
        index: 0,
    })
    .unwrap();
    e.apply(&Command::MaterialDuplicate {
        ids: vec![second.clone()],
    })
    .unwrap();
    let full = e.project().clone();
    e.apply(&Command::MaterialDelete {
        ids: vec![second.clone()],
    })
    .unwrap();
    assert_eq!(e.undo_len(), 7);
    assert!(e.project().card("n19").is_none());
    assert_eq!(e.project().scene.slot("Hair_Fringe", "M_Fringe"), None);

    // Undo brings the deleted material ID back with its cards and its slot.
    assert!(e.undo());
    assert_eq!(*e.project(), full);
    assert_eq!(e.project().card("n19").unwrap().name, "Card_Fringe");
    assert_eq!(
        e.project().scene.slot("Hair_Fringe", "M_Fringe"),
        Some(second.as_str())
    );
    for _ in 0..6 {
        assert!(e.undo());
    }
    assert_eq!(*e.project(), start);
    assert!(!e.undo());
    for _ in 0..7 {
        assert!(e.redo());
    }
    assert!(e.project().material(&second).is_none());

    // A failed command leaves the project as it was and no undo step.
    let steps = e.undo_len();
    let before = e.project().clone();
    let last = e.project().materials[0].id.clone();
    let others: Vec<String> = e.project().materials.iter().map(|m| m.id.clone()).collect();
    assert!(e.apply(&Command::MaterialDelete { ids: others }).is_err());
    assert_eq!(*e.project(), before);
    assert_eq!(e.undo_len(), steps);
    // Folding a section is view state: no undo step, not modified.
    let revision = e.revision();
    e.set_material_open(&last, false);
    assert!(!e.project().material(&last).unwrap().open);
    assert_eq!((e.undo_len(), e.revision()), (steps, revision));
}

/// Replacing the project (File → New as a command) keeps the rule of one material ID.
#[test]
fn a_replaced_project_always_has_a_material_id() {
    let mut p = sample();
    let mut empty = Project::new_empty();
    empty.materials.clear();
    run(
        &mut p,
        Command::ProjectReplace {
            project: Box::new(empty),
        },
    );
    assert_eq!(p.materials.len(), 1);
    assert_eq!(p.first_material().size(), [1.0, 1.0]);
}

/// `MAT-7`: the tick of the Bake tab is a property of the material ID, set by
/// `MaterialSet` for one or several at once, and an undo step like any other.
#[test]
fn the_bake_tick_is_set_per_material_id_and_can_be_undone() {
    let mut e = Editor::new(sample());
    let second = e
        .apply(&Command::MaterialAdd {
            name: Some("Fringe".to_owned()),
            ratio: None,
            orient: None,
            index: None,
        })
        .unwrap()
        .materials[0]
        .clone();
    assert_eq!(e.project().baked_materials(), [0, 1]);
    e.apply(&Command::material_set(&[second.as_str()], "bake", false))
        .unwrap();
    assert_eq!(e.project().baked_materials(), [0]);
    assert!(e.is_modified());
    // "All" of the list: every material ID in one step.
    let all: Vec<String> = e.project().materials.iter().map(|m| m.id.clone()).collect();
    let steps = e.undo_len();
    e.apply(&Command::MaterialSet {
        ids: all,
        props: props(json!({"bake": false})),
    })
    .unwrap();
    assert!(e.project().baked_materials().is_empty());
    assert_eq!(e.undo_len(), steps + 1);
    e.undo();
    assert_eq!(e.project().baked_materials(), [0]);
    e.undo();
    assert_eq!(e.project().baked_materials(), [0, 1]);
    // Only true or false.
    let before = e.project().clone();
    assert!(e
        .apply(&Command::material_set(&[second.as_str()], "bake", "yes"))
        .is_err());
    assert_eq!(*e.project(), before);
    // The tick survives the file.
    e.apply(&Command::material_set(&[second.as_str()], "bake", false))
        .unwrap();
    let again = Project::from_json_str(&e.project().to_json_string()).unwrap();
    assert_eq!(again.baked_materials(), [0]);
}
