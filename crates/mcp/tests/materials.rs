//! The tools around material IDs (`MAT-9`) against `samples/LongHair_A.fhs.json` with the
//! mock backend. The sample has one material ID `m1` ("ID_01", 2:1) with six cards; the mock
//! scene has the meshes `Head` (slot `M_Head`) and `HairCards` (slots `M_Hair`,
//! `M_Hair_Fringe`).

mod common;

use common::{slashes, tmp_dir, Fixture};
use fhs_core::{DisplayChannel, Quality};
use fhs_mcp::backend::{BackendCall, PreviewRequest};
use serde_json::{json, Value};

fn names(value: &Value) -> Vec<&str> {
    value
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v["name"].as_str().unwrap())
        .collect()
}

fn ids(value: &Value) -> Vec<&str> {
    value
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().or_else(|| v["id"].as_str()).unwrap())
        .collect()
}

/// The sample with a second, square material ID "Fringe" that holds the fringe card.
fn two_materials() -> (Fixture, String) {
    let mut f = Fixture::sample();
    let added = f.call("material_add", json!({ "name": "Fringe", "select": false }));
    let id = added["materials"][0]["id"].as_str().unwrap().to_owned();
    f.call("card_move", json!({ "ids": ["n19"], "material": id }));
    (f, id)
}

#[test]
fn material_ids_are_listed_added_changed_and_deleted() {
    let mut f = Fixture::sample();
    let list = f.call("material_list", json!({}));
    assert_eq!(list["active_material"], "m1");
    assert_eq!(names(&list["materials"]), ["ID_01"]);
    let first = &list["materials"][0];
    assert_eq!(first["id"], "m1");
    assert_eq!(
        (first["ratio"].as_f64(), first["orient"].as_str()),
        (Some(2.0), Some("h"))
    );
    assert_eq!(first["size"], json!([2.0, 1.0]));
    assert_eq!(first["texture_size"], json!([4096, 2048]));
    assert_eq!(first["cards"], 6);
    assert_eq!(
        ids(&first["card_ids"]),
        ["n1", "n7", "n15", "n19", "n25", "n29"]
    );
    assert_eq!(first["active"], true);
    assert_eq!(
        first["file_id"], "ID_01",
        "the name is part of the file names, also with one material ID"
    );
    assert_eq!(first["bake"], true);

    // A new one is square, empty and active.
    let added = f.call("material_add", json!({}));
    assert_eq!(added["changed"], true);
    assert_eq!(added["materials"][0]["id"], "m2");
    assert_eq!(added["materials"][0]["name"], "ID_02");
    assert_eq!(added["materials"][0]["size"], json!([1.0, 1.0]));
    assert_eq!(added["active_material"], "m2");
    assert_eq!(f.session.active_material.as_deref(), Some("m2"));

    let added = f.call(
        "material_add",
        json!({ "name": "Flyaways", "ratio": 4, "orient": "v", "index": 0, "select": false }),
    );
    assert_eq!(added["materials"][0]["size"], json!([1.0, 4.0]));
    assert_eq!(
        added["active_material"], "m2",
        "select: false keeps the active one"
    );
    let list = f.call("material_list", json!({}));
    assert_eq!(names(&list["materials"]), ["Flyaways", "ID_01", "ID_02"]);
    assert_eq!(list["materials"][0]["file_id"], "Flyaways");

    // Name and layout, by id or by name.
    f.call(
        "material_set",
        json!({ "ids": ["m2"], "props": { "name": "Fringe", "ratio": 2 } }),
    );
    f.call(
        "material_set",
        json!({ "ids": ["Fringe", "ID_01"], "props": { "orient": "v" } }),
    );
    let project = f.session.project();
    assert_eq!(project.material("m2").unwrap().name, "Fringe");
    assert_eq!(project.material("m2").unwrap().size(), [1.0, 2.0]);
    assert_eq!(project.material("m1").unwrap().size(), [1.0, 2.0]);
    let message = f.call_err(
        "material_set",
        json!({ "ids": ["m2"], "props": { "name": "ID_01" } }),
    );
    assert!(message.contains("already called"), "{message}");
    let message = f.call_err("material_set", json!({ "ids": ["nope"], "props": {} }));
    assert!(
        message.contains("material ID \"nope\" does not exist"),
        "{message}"
    );

    f.call("material_move", json!({ "id": "Fringe", "index": 0 }));
    assert_eq!(
        names(&f.call("material_list", json!({}))["materials"]),
        ["Fringe", "Flyaways", "ID_01"]
    );
    let copy = f.call("material_duplicate", json!({ "ids": ["m1"] }));
    assert_eq!(copy["materials"][0]["name"], "ID_01_copy");
    assert_eq!(copy["materials"][0]["cards"], 6);
    assert_eq!(f.session.project().card_count(), 12);

    // Deleting takes the cards along; undo brings them back.
    let deleted = f.call("material_delete", json!({ "ids": ["ID_01_copy"] }));
    assert_eq!(deleted["deleted_cards"], 6);
    assert_eq!(f.session.project().card_count(), 6);
    f.call("undo", json!({}));
    assert_eq!(f.session.project().card_count(), 12);
    f.call("redo", json!({}));
    // The active one is deleted: the first becomes active.
    let deleted = f.call("material_delete", json!({ "ids": ["m2"] }));
    assert_eq!(deleted["active_material"], "m3");
    // The last one stays.
    let message = f.call_err("material_delete", json!({ "ids": ["m3", "m1"] }));
    assert!(message.contains("at least one material ID"), "{message}");
    assert_eq!(f.session.project().materials.len(), 2);
}

#[test]
fn the_active_material_id_is_where_tools_work_without_being_told() {
    let (mut f, fringe) = two_materials();
    // Nothing selected yet: the first.
    let card = f.call("card_add", json!({ "name": "A" }));
    assert_eq!(card["created"][0]["material"], "m1");
    let state = f.call("get_state", json!({}));
    assert_eq!(state["materials"], 2);
    assert_eq!(state["cards"], 7);
    let outline = &state["outline"];
    assert_eq!(outline["active_material"], "m1");
    assert_eq!(outline["doc_size"], json!([2.0, 1.0]));
    assert_eq!(names(&outline["materials"]), ["ID_01", "Fringe"]);
    assert_eq!(ids(&outline["materials"][1]["cards"]), ["n19"]);
    assert_eq!(outline["materials"][1]["size"], json!([1.0, 1.0]));
    assert_eq!(outline["materials"][0]["active"], true);
    assert_eq!(
        ids(&outline["materials"][0]["cards"]).len(),
        6,
        "the cards of the active material ID"
    );
    assert!(
        outline.get("cards").is_none(),
        "the cards are listed once, under their material ID"
    );

    // Selecting changes where the tools work, not the project.
    let revision = f.session.editor.revision();
    let selected = f.call("material_select", json!({ "material": "Fringe" }));
    assert_eq!(selected["active_material"], fringe.as_str());
    assert_eq!(f.session.editor.revision(), revision);
    assert!(!f.session.editor.is_modified() || f.session.editor.can_undo());

    let card = f.call("card_add", json!({ "name": "B" }));
    assert_eq!(card["created"][0]["material"], fringe.as_str());
    let id = card["created"][0]["id"].as_str().unwrap().to_owned();
    let added = f.session.project().card(&id).unwrap();
    assert_eq!(
        (added.cx, added.cy),
        (0.5, 0.5),
        "centre of the square UV space"
    );
    // An explicit material wins over the active one.
    let card = f.call("card_add", json!({ "name": "C", "material": "ID_01" }));
    assert_eq!(card["created"][0]["material"], "m1");

    f.call(
        "document_set",
        json!({ "props": { "ratio": 4, "grid": false } }),
    );
    let project = f.session.project();
    assert_eq!(project.material(&fringe).unwrap().size(), [4.0, 1.0]);
    assert_eq!(project.material("m1").unwrap().size(), [2.0, 1.0]);
    assert!(!project.doc.grid);
    f.call(
        "document_set",
        json!({ "props": { "ratio": 8 }, "material": "m1" }),
    );
    assert_eq!(f.session.project().material("m1").unwrap().ratio, 8.0);

    let outline = f.call("get_state", json!({}))["outline"].clone();
    assert_eq!(outline["active_material"], fringe.as_str());
    assert_eq!(outline["doc_size"], json!([4.0, 1.0]));
    assert_eq!(outline["doc"]["ratio"], 4.0);
    assert_eq!(outline["materials"][1]["active"], true);
    assert_eq!(ids(&outline["materials"][1]["cards"]), ["n19", id.as_str()]);

    // The preview shows the active material ID, or the one asked for.
    f.call("render_preview", json!({ "size": 256 }));
    f.call("render_preview", json!({ "size": 256, "material": "m1" }));
    // (`get_state` asks the backend for the meshes, to say which card lies on which.)
    let previews: Vec<&BackendCall> = f
        .backend
        .calls
        .iter()
        .filter(|call| !matches!(call, BackendCall::Meshes))
        .collect();
    assert_eq!(
        previews,
        [
            &BackendCall::RenderPreview {
                request: PreviewRequest {
                    channel: DisplayChannel::Shaded,
                    size: 256,
                    quality: Quality::Render,
                    material: 1,
                },
                cards: 2,
            },
            &BackendCall::RenderPreview {
                request: PreviewRequest {
                    channel: DisplayChannel::Shaded,
                    size: 256,
                    quality: Quality::Render,
                    material: 0,
                },
                cards: 7,
            },
        ]
    );
    let message = f.call_err("render_preview", json!({ "material": "nope" }));
    assert!(
        message.contains("material ID \"nope\" does not exist"),
        "{message}"
    );
    let message = f.call_err("material_select", json!({ "material": "nope" }));
    assert!(message.contains("does not exist"), "{message}");

    // A new project starts with its first material ID again.
    f.call("project_new", json!({ "discard_changes": true }));
    assert_eq!(f.session.active_material, None);
    assert_eq!(f.call("material_list", json!({}))["active_material"], "m1");
}

#[test]
fn cards_move_between_material_ids() {
    let (mut f, fringe) = two_materials();
    assert_eq!(
        f.session
            .project()
            .material_of(&fhs_core::NodeRef::card("n19")),
        Some(1)
    );
    // The card kept its place in UV: 1.625 of 2 is 0.8125 of 1.
    assert_eq!(f.session.project().card("n19").unwrap().cx, 0.8125);
    let moved = f.call(
        "card_move",
        json!({ "ids": ["n25", "n1"], "material": "Fringe", "index": 0 }),
    );
    assert_eq!(moved["changed"], true);
    let list = f.call("material_list", json!({}));
    assert_eq!(ids(&list["materials"][1]["card_ids"]), ["n25", "n1", "n19"]);
    assert_eq!(ids(&list["materials"][0]["card_ids"]), ["n7", "n15", "n29"]);
    // One undo step per call.
    f.call("undo", json!({}));
    let list = f.call("material_list", json!({}));
    assert_eq!(ids(&list["materials"][1]["card_ids"]), ["n19"]);
    let message = f.call_err("card_move", json!({ "ids": ["n2"], "material": fringe }));
    assert!(message.contains("card \"n2\" does not exist"), "{message}");
    let message = f.call_err("card_move", json!({ "ids": ["n1"] }));
    assert!(
        message.contains("missing argument \"material\""),
        "{message}"
    );
}

#[test]
fn slots_are_assigned_listed_and_released() {
    let (mut f, fringe) = two_materials();
    // Without a scene the names cannot be checked; a slot has to be given.
    let message = f.call_err(
        "slot_assign",
        json!({ "mesh": "HairCards", "material": "Fringe" }),
    );
    assert!(message.contains("pass \"slot\""), "{message}");
    let answer = f.call(
        "slot_assign",
        json!({ "mesh": "Somewhere", "slot": "M_X", "material": "Fringe" }),
    );
    assert_eq!(answer["slots"][0]["material"], fringe.as_str());
    f.call("undo", json!({}));

    f.call("mesh_import", json!({ "path": "D:/Meshes/Head.fbx" }));
    let list = f.call("mesh_list", json!({}));
    assert_eq!(
        list["meshes"][1]["slots"],
        json!(["M_Hair", "M_Hair_Fringe"])
    );
    f.call(
        "mesh_shading_set",
        json!({ "meshes": ["HairCards"], "shading": "pbr_hair" }),
    );
    // A hair mesh lists what each slot shows. Nothing is assigned: the material IDs in
    // turn (A2), the first material the first, the second the second.
    let list = f.call("mesh_list", json!({}));
    // Each slot also says where it lies (`bounds`); that is checked elsewhere.
    // And which cards of its material ID it uses (`cards`): the two strips of the
    // mock's first slot lie on three cards of ID_01, its fringe strip on no card of "Fringe".
    let mut slots = list["meshes"][1]["slots"].clone();
    let mut cards: Vec<Vec<String>> = Vec::new();
    for slot in slots.as_array_mut().unwrap() {
        let slot = slot.as_object_mut().unwrap();
        assert!(slot.remove("bounds").is_some());
        let on = slot.remove("cards").expect("the cards under the slot");
        cards.push(names(&on).into_iter().map(str::to_owned).collect());
        assert!(on
            .as_array()
            .unwrap()
            .iter()
            .all(|card| card["triangles"] == 2));
    }
    assert_eq!(
        cards,
        [
            vec!["Card_Long_Base", "Card_Long_Clumpy", "Card_Long_Thin"],
            vec![]
        ]
    );
    // The outline says the same from the side of the cards; a card no mesh uses says so.
    let outline = f.call("get_state", json!({}))["outline"].clone();
    assert_eq!(
        outline["materials"][0]["cards"][0]["meshes"],
        json!([{ "mesh": "HairCards", "slot": "M_Hair", "triangles": 2 }])
    );
    assert_eq!(outline["materials"][1]["cards"][0]["meshes"], json!([]));
    assert_eq!(
        slots,
        json!([
            { "slot": "M_Hair", "material": "m1", "name": "ID_01", "automatic": true },
            { "slot": "M_Hair_Fringe", "material": fringe, "name": "Fringe", "automatic": true },
        ])
    );
    // `material_list` says the same from the other side.
    let materials = f.call("material_list", json!({}));
    assert_eq!(
        materials["materials"][1]["slots"],
        json!([{ "mesh": "HairCards", "slot": "M_Hair_Fringe", "automatic": true }])
    );
    // Moving the second material ID to the front swaps what the automatic slots show.
    f.call("material_move", json!({ "id": "Fringe", "index": 0 }));
    let list = f.call("mesh_list", json!({}));
    assert_eq!(list["meshes"][1]["slots"][0]["name"], "Fringe");
    assert_eq!(list["meshes"][1]["slots"][1]["name"], "ID_01");
    f.call("undo", json!({}));
    assert_eq!(
        list["meshes"][0]["slots"],
        json!(["M_Head"]),
        "not a hair mesh"
    );

    let answer = f.call(
        "slot_assign",
        json!({ "mesh": "HairCards", "slot": "M_Hair_Fringe", "material": "Fringe" }),
    );
    assert_eq!(answer["changed"], true);
    assert_eq!(
        answer["slots"],
        json!([{ "mesh": "HairCards", "slot": "M_Hair_Fringe", "material": fringe,
                 "name": "Fringe", "automatic": false }])
    );
    assert!(answer.get("note").is_none());
    assert_eq!(
        f.session.project().scene.slot("HairCards", "M_Hair_Fringe"),
        Some(fringe.as_str())
    );
    let list = f.call("mesh_list", json!({}));
    assert_eq!(list["meshes"][1]["slots"][1]["material"], fringe.as_str());
    assert_eq!(list["meshes"][1]["slots"][0]["automatic"], true);
    let materials = f.call("material_list", json!({}));
    assert_eq!(
        materials["materials"][0]["slots"],
        json!([{ "mesh": "HairCards", "slot": "M_Hair", "automatic": true }])
    );
    assert_eq!(
        materials["materials"][1]["slots"],
        json!([{ "mesh": "HairCards", "slot": "M_Hair_Fringe", "automatic": false }])
    );
    assert_eq!(
        f.call("get_state", json!({}))["outline"]["scene"]["slots"],
        json!({ "HairCards": { "M_Hair_Fringe": fringe } })
    );

    // Typing errors are caught against the loaded scene.
    let message = f.call_err(
        "slot_assign",
        json!({ "mesh": "HairCard", "slot": "M_Hair", "material": "Fringe" }),
    );
    assert!(
        message.contains("no mesh \"HairCard\"") && message.contains("HairCards"),
        "{message}"
    );
    let message = f.call_err(
        "slot_assign",
        json!({ "mesh": "HairCards", "slot": "M_Fringe", "material": "Fringe" }),
    );
    assert!(
        message.contains("no material slot \"M_Fringe\"") && message.contains("M_Hair_Fringe"),
        "{message}"
    );
    let message = f.call_err(
        "slot_assign",
        json!({ "mesh": "HairCards", "slot": "M_Hair", "material": "nope" }),
    );
    assert!(message.contains("does not exist"), "{message}");
    // A mesh outside the hair group can be prepared, with a hint.
    let answer = f.call(
        "slot_assign",
        json!({ "mesh": "Head", "slot": "M_Head", "material": "Fringe" }),
    );
    assert!(answer["note"].as_str().unwrap().contains("pbr_hair"));
    assert_eq!(answer["slots"][0]["automatic"], false);
    f.call("undo", json!({}));
    // Released, the answer says what the slot would show in the group: the head comes
    // before the hair in the scene, so its material would be the first one.
    let answer = f.call("slot_assign", json!({ "mesh": "Head", "slot": "M_Head" }));
    assert_eq!(
        answer["slots"],
        json!([{ "mesh": "Head", "slot": "M_Head", "material": "m1", "name": "ID_01",
                 "automatic": true }])
    );
    // As long as it is outside the group it uses up no material ID.
    let list = f.call("mesh_list", json!({}));
    assert_eq!(list["meshes"][1]["slots"][0]["material"], "m1");

    // Without a slot: all slots of the mesh. Without a material: back to automatic.
    let answer = f.call(
        "slot_assign",
        json!({ "mesh": "HairCards", "material": "Fringe" }),
    );
    assert_eq!(answer["slots"].as_array().unwrap().len(), 2);
    assert!(answer["slots"]
        .as_array()
        .unwrap()
        .iter()
        .all(|s| s["automatic"] == false));
    let answer = f.call("slot_assign", json!({ "mesh": "HairCards" }));
    assert!(answer["slots"]
        .as_array()
        .unwrap()
        .iter()
        .all(|s| s["automatic"] == true));
    assert!(f.session.project().scene.slots.is_empty());
    // Each call was one undo step.
    f.call("undo", json!({}));
    assert_eq!(f.session.project().scene.slots["HairCards"].len(), 2);

    // Deleting the material ID releases its slots.
    f.call("material_delete", json!({ "ids": ["Fringe"] }));
    assert!(f.session.project().scene.slots.is_empty());
    let list = f.call("mesh_list", json!({}));
    assert_eq!(list["meshes"][1]["slots"][1]["automatic"], true);
}

#[test]
fn bake_and_export_cover_every_material_id_or_one() {
    let (mut f, fringe) = two_materials();
    let summary = f.call("bake", json!({ "res": 1024 }));
    assert_eq!(summary["materials"].as_array().unwrap().len(), 2);
    assert_eq!(summary["materials"][0]["name"], "ID_01");
    assert_eq!(
        (
            summary["materials"][0]["width"].as_u64(),
            summary["materials"][0]["height"].as_u64()
        ),
        (Some(1024), Some(512))
    );
    assert_eq!(summary["materials"][1]["material"], fringe.as_str());
    assert_eq!(
        (
            summary["materials"][1]["width"].as_u64(),
            summary["materials"][1]["height"].as_u64()
        ),
        (Some(1024), Some(1024)),
        "each in the size of its own layout"
    );
    // The first one also at the top level, as before there were material IDs.
    assert_eq!(summary["width"], 1024);
    assert_eq!(summary["channels"].as_array().unwrap().len(), 9);

    let one = f.call("bake", json!({ "res": 512, "material": "Fringe" }));
    assert_eq!(one["materials"].as_array().unwrap().len(), 1);
    assert_eq!(one["name"], "Fringe");
    assert_eq!(one["width"], 512);
    let asked: Vec<Vec<usize>> = f
        .backend
        .calls
        .iter()
        .filter_map(|call| match call {
            BackendCall::Bake { materials, .. } => Some(materials.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(asked, [vec![0, 1], vec![1]]);

    // Export: the name of the material ID keeps the texture sets apart.
    let dir = tmp_dir("materials_export");
    f.backend.write_files = true;
    let export = f.call(
        "export",
        json!({ "out": slashes(&dir), "ch": { "albedo": true, "alpha": true, "spec": false,
                "depth": false, "normal": false, "direction": false, "roottip": false,
                "id": false, "ao": false } }),
    );
    let files: Vec<String> = export["files"]
        .as_array()
        .unwrap()
        .iter()
        .map(|file| {
            std::path::Path::new(file["path"].as_str().unwrap())
                .file_name()
                .unwrap()
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    assert_eq!(
        files,
        [
            "T_LongHair_A_ID_01_A.png",
            "T_LongHair_A_ID_01_O.png",
            "T_LongHair_A_Fringe_A.png",
            "T_LongHair_A_Fringe_O.png"
        ]
    );
    assert_eq!(export["files"][0]["material"], "m1");
    assert_eq!(export["files"][2]["material"], fringe.as_str());
    assert_eq!(export["files"][2]["width"], 4096);
    assert_eq!(export["files"][2]["height"], 4096);
    assert!(files.iter().all(|name| dir.join(name).is_file()));

    // One material ID, with a pattern that says where its name goes.
    let export = f.call(
        "export",
        json!({ "out": slashes(&dir), "material": "m1", "pattern": "{id}_{project}{suffix}",
                "ch": { "spec": false, "depth": false, "normal": false, "direction": false,
                        "roottip": false, "id": false, "ao": false, "alpha": false } }),
    );
    assert_eq!(export["files"].as_array().unwrap().len(), 1);
    assert!(export["files"][0]["path"]
        .as_str()
        .unwrap()
        .ends_with("ID_01_LongHair_A_A.png"));
    let message = f.call_err(
        "export",
        json!({ "out": slashes(&dir), "material": "nope" }),
    );
    assert!(message.contains("does not exist"), "{message}");
}

/// `MAT-7`: bake and export without `material` take the material IDs that are ticked;
/// `material_set` sets the tick, and a named material ID is baked whether ticked or not.
#[test]
fn bake_and_export_take_the_ticked_material_ids() {
    let (mut f, fringe) = two_materials();
    let listed = f.call("material_list", json!({}));
    assert_eq!(listed["materials"][0]["bake"], true);
    assert_eq!(listed["materials"][1]["bake"], true);

    f.call(
        "material_set",
        json!({ "ids": ["ID_01"], "props": { "bake": false } }),
    );
    let listed = f.call("material_list", json!({}));
    assert_eq!(listed["materials"][0]["bake"], false);
    let summary = f.call("bake", json!({ "res": 512 }));
    assert_eq!(summary["materials"].as_array().unwrap().len(), 1);
    assert_eq!(summary["name"], "Fringe");
    // Named: exactly that one, although it is not ticked.
    let named = f.call("bake", json!({ "res": 512, "material": "ID_01" }));
    assert_eq!(named["materials"].as_array().unwrap().len(), 1);
    assert_eq!(named["name"], "ID_01");

    let dir = tmp_dir("materials_ticked");
    let export = f.call("export", json!({ "out": slashes(&dir) }));
    let files = export["files"].as_array().unwrap();
    assert_eq!(files.len(), 9);
    assert!(files.iter().all(|file| file["material"] == fringe.as_str()));

    // Nothing ticked: nothing to bake, and the answer says what to do.
    f.call(
        "material_set",
        json!({ "ids": [fringe], "props": { "bake": false } }),
    );
    let message = f.call_err("bake", json!({}));
    assert!(message.contains("ticked"), "{message}");
    let message = f.call_err("export", json!({ "out": slashes(&dir) }));
    assert!(message.contains("ticked"), "{message}");
    let named = f.call("bake", json!({ "material": "Fringe" }));
    assert_eq!(named["name"], "Fringe");
    // The tick is an undo step like the layout.
    f.call("undo", json!({}));
    let summary = f.call("bake", json!({}));
    assert_eq!(summary["name"], "Fringe");
}

/// A project with one material ID answers as it did before there were material IDs, except
/// for the file names, which carry the name of the material ID (decided 2026-12-15).
#[test]
fn one_material_id_keeps_the_old_answers() {
    let mut f = Fixture::sample();
    let dir = tmp_dir("materials_single");
    let export = f.call("export", json!({ "out": slashes(&dir) }));
    assert!(export["files"][0]["path"]
        .as_str()
        .unwrap()
        .ends_with("T_LongHair_A_ID_01_A.png"));
    let outline = f.call("get_state", json!({}))["outline"].clone();
    assert_eq!(outline["doc"]["ratio"], 2.0);
    assert_eq!(outline["doc"]["orient"], "h");
    assert_eq!(outline["doc"]["grid"], true);
    assert_eq!(
        outline["materials"][0]["cards"].as_array().unwrap().len(),
        6
    );
    let uvs = {
        f.call("mesh_import", json!({ "path": "D:/Meshes/Head.fbx" }));
        f.call("mesh_uvs", json!({ "mesh": "HairCards" }))
    };
    assert_eq!(uvs["doc_size"], json!([2.0, 1.0]));
    assert_eq!(uvs["material"], "m1");
}

/// `mesh_uvs` gives its rectangles in the document units of the material ID asked for.
#[test]
fn mesh_uvs_follow_the_layout_of_the_material_id() {
    let (mut f, _) = two_materials();
    f.call("mesh_import", json!({ "path": "D:/Meshes/Head.fbx" }));
    let wide = f.call("mesh_uvs", json!({ "mesh": "HairCards" }));
    let square = f.call(
        "mesh_uvs",
        json!({ "mesh": "HairCards", "material": "Fringe" }),
    );
    assert_eq!(wide["doc_size"], json!([2.0, 1.0]));
    assert_eq!(square["doc_size"], json!([1.0, 1.0]));
    assert_eq!(wide["islands"][0]["uv"], square["islands"][0]["uv"]);
    assert_eq!(wide["islands"][0]["quad"][1][0].as_f64(), Some(0.5));
    assert_eq!(square["islands"][0]["quad"][1][0].as_f64(), Some(0.25));
}

/// The command tool reaches the same core commands.
#[test]
fn the_command_tool_takes_material_commands() {
    let mut f = Fixture::sample();
    let answer = f.call(
        "command",
        json!({ "commands": [
            { "cmd": "material_add", "name": "Fringe", "ratio": 1 },
            { "cmd": "card_move", "ids": ["n19", "n25"], "material": "Fringe" },
            { "cmd": "slot_assign", "slots": [{ "mesh": "Hair_Fringe", "slot": "M_Hair_Fringe" }],
              "material": "Fringe" },
        ] }),
    );
    assert_eq!(answer["materials"][0]["name"], "Fringe");
    assert_eq!(answer["materials"][0]["cards"], 2);
    assert_eq!(f.session.editor.undo_len(), 1, "one undo step for the list");
    f.call("undo", json!({}));
    assert_eq!(f.session.project().materials.len(), 1);
    assert!(f.session.project().scene.slots.is_empty());
}

/// `OBJ-13`: a copy carries one copy marker, however often it is copied. Material IDs stay
/// unique by a number behind it; cards, strands and custom splines are not numbered.
#[test]
fn copies_carry_one_copy_marker() {
    let mut f = Fixture::sample();
    let copy = f.call("material_duplicate", json!({ "ids": ["ID_01"] }));
    assert_eq!(copy["materials"][0]["name"], "ID_01_copy");
    let copy = f.call("material_duplicate", json!({ "ids": ["ID_01_copy"] }));
    assert_eq!(copy["materials"][0]["name"], "ID_01_copy2");
    let copy = f.call("material_duplicate", json!({ "ids": ["ID_01"] }));
    assert_eq!(copy["materials"][0]["name"], "ID_01_copy3");
    assert_eq!(
        names(&f.call("material_list", json!({}))["materials"]),
        ["ID_01", "ID_01_copy3", "ID_01_copy", "ID_01_copy2"]
    );

    // A card duplicated twice through the generic command: "Card_Fringe_copy" both times.
    let duplicate = |f: &mut Fixture, kind: &str, id: &str| -> String {
        let out = f.call(
            "command",
            json!({ "command": { "cmd": "duplicate", "kind": kind, "ids": [id] } }),
        );
        out["created"][0]["id"].as_str().unwrap().to_owned()
    };
    let first = duplicate(&mut f, "card", "n19");
    let second = duplicate(&mut f, "card", &first);
    let project = f.session.project();
    assert_eq!(project.card(&first).unwrap().name, "Card_Fringe_copy");
    assert_eq!(project.card(&second).unwrap().name, "Card_Fringe_copy");
    let first = duplicate(&mut f, "strand", "n2");
    let second = duplicate(&mut f, "strand", &first);
    assert_eq!(
        f.session.project().strand(&second).unwrap().name,
        "Base Dense copy"
    );
}
