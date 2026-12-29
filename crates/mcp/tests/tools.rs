//! Every tool against `samples/LongHair_A.fhs.json` with the mock backend.

mod common;

use base64::engine::general_purpose::STANDARD as BASE64;
use base64::Engine as _;
use common::{result_text, sample_path, slashes, tmp_dir, Fixture};
use fhs_core::model::BakeFormat;
use fhs_core::{DisplayChannel, NodeRef, Project, Quality};
use fhs_mcp::backend::{BackendCall, PreviewRequest};
use fhs_mcp::{
    AntiAliasing3d, Background3d, Camera3d, Render3dRequest, Session, UnavailableBackend, View3d,
    ViewDirection,
};
use serde_json::{json, Value};

fn images_of(info: &Value) -> &Vec<Value> {
    info["images"].as_array().expect("images")
}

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

// ------------------------------------------------------------------ project

#[test]
fn project_new_replaces_the_project() {
    let mut f = Fixture::sample();
    let state = f.call("project_new", json!({ "ratio": 4, "orient": "v" }));
    assert_eq!(state["cards"], 0);
    assert_eq!(state["path"], Value::Null);
    assert_eq!(state["name"], "Untitled");
    assert_eq!(state["modified"], false);
    assert_eq!(state["can_undo"], false);
    assert_eq!(f.session.project().materials[0].size(), [1.0, 4.0]);
    assert!(f.session.path.is_none());

    // Unsaved work is not thrown away silently.
    f.call("card_add", json!({}));
    let message = f.call_err("project_new", json!({}));
    assert!(message.contains("unsaved changes") && message.contains("discard_changes"));
    assert_eq!(f.session.project().materials[0].cards.len(), 1);
    let state = f.call("project_new", json!({ "discard_changes": true }));
    assert_eq!(state["cards"], 0);
    assert_eq!(f.session.project().materials[0].ratio, 1.0);

    let message = f.call_err("project_new", json!({ "ratio": 0.5 }));
    assert!(
        message.contains("\"ratio\" must be at least 1"),
        "{message}"
    );
}

#[test]
fn project_open_loads_a_file() {
    let mut f = Fixture::empty();
    let state = f.call("project_open", json!({ "path": slashes(&sample_path()) }));
    assert_eq!(state["cards"], 6);
    assert_eq!(state["strands"], 9);
    assert_eq!(state["name"], "LongHair_A");
    assert_eq!(state["modified"], false);
    assert_eq!(state["migrated"], false);
    assert_eq!(f.session.path.as_deref(), Some(sample_path().as_path()));
    assert_eq!(f.session.selection_hint, Some(Vec::new()));

    let message = f.call_err(
        "project_open",
        json!({ "path": "target/no/such/file.fhs.json" }),
    );
    assert!(message.contains("file.fhs.json"), "{message}");
    assert_eq!(
        f.session.project().materials[0].cards.len(),
        6,
        "a failed open changes nothing"
    );

    f.call("card_delete", json!({ "ids": ["n1"] }));
    let message = f.call_err("project_open", json!({ "path": slashes(&sample_path()) }));
    assert!(message.contains("unsaved changes"));
    let state = f.call(
        "project_open",
        json!({ "path": slashes(&sample_path()), "discard_changes": true }),
    );
    assert_eq!(state["cards"], 6);

    // A file that is no project is an error, not a crash.
    let dir = tmp_dir("open_broken");
    let broken = dir.join("broken.fhs.json");
    std::fs::write(&broken, "{ \"format\": \"Something else\" }").unwrap();
    let message = f.call_err("project_open", json!({ "path": slashes(&broken) }));
    assert!(
        message.contains("not a FastHairStrand project"),
        "{message}"
    );
}

/// Decided 2026-12-22: opening a project tells the backend, which without a window loads
/// the mesh the project names. The mesh tools then know it without a `mesh_import`.
#[test]
fn project_open_brings_the_mesh_of_the_project() {
    let mut f = Fixture::empty();
    assert_eq!(f.call("mesh_list", json!({}))["meshes"], json!([]));
    let state = f.call("project_open", json!({ "path": slashes(&sample_path()) }));
    assert!(state.get("mesh_note").is_none());
    // The answer says what the project brings for the 3D viewport.
    assert_eq!(state["mesh_file"], "HeadHair.glb");
    assert_eq!(state["meshes"], json!(["Head", "HairCards"]));
    assert_eq!(f.backend.opened, [Some(sample_path())]);
    let list = f.call("mesh_list", json!({}));
    assert_eq!(list["mesh_file"], "HeadHair.glb");
    assert_eq!(names(&list["meshes"]), ["Head", "HairCards"]);
    // Opening is not a change of the project.
    assert_eq!(state["modified"], false);
    assert_eq!(f.session.editor.undo_len(), 0);
}

#[test]
fn project_save_writes_the_project_file() {
    let dir = tmp_dir("save");
    let mut f = Fixture::empty();
    let message = f.call_err("project_save", json!({}));
    assert!(message.contains("no file yet"), "{message}");

    f.call("card_add", json!({ "name": "Fringe" }));
    let target = dir.join("Fringe.fhs.json");
    let state = f.call("project_save", json!({ "path": slashes(&target) }));
    assert_eq!(state["modified"], false);
    assert_eq!(state["name"], "Fringe");
    assert_eq!(
        std::fs::read_to_string(&target).unwrap(),
        f.session.project().to_json_string()
    );

    // Later saves go to the same file without naming it.
    f.call("card_add", json!({ "name": "Second" }));
    assert_eq!(f.call("get_state", json!({}))["modified"], true);
    f.call("project_save", json!({}));
    assert_eq!(Project::load(&target).unwrap().materials[0].cards.len(), 2);

    let message = f.call_err(
        "project_save",
        json!({ "path": slashes(&dir.join("missing/folder/x.fhs.json")) }),
    );
    assert!(message.contains("x.fhs.json"), "{message}");
}

#[test]
fn get_state_returns_outline_or_whole_project() {
    let mut f = Fixture::sample();
    let state = f.call("get_state", json!({}));
    assert_eq!(state["modified"], false);
    assert_eq!(state["path"], json!(sample_path().to_string_lossy()));
    let outline = &state["outline"];
    assert_eq!(outline["doc"]["ratio"], 2.0);
    assert_eq!(outline["doc_size"], json!([2.0, 1.0]));
    assert!(
        outline.get("cards").is_none(),
        "listed once, under materials"
    );
    let cards = &outline["materials"][0]["cards"];
    assert_eq!(ids(cards), ["n1", "n7", "n15", "n19", "n25", "n29"]);
    let card = &cards[3];
    assert!(
        card.get("meshes").is_none(),
        "without a scene nobody knows which mesh uses a card"
    );
    assert_eq!(card["name"], "Card_Fringe");
    assert_eq!(ids(&card["strands"]), ["n20"]);
    assert_eq!(ids(&card["splines"]), ["n22"]);
    assert_eq!(ids(&card["splines"][0]["strands"]), ["n23"]);
    assert_eq!(card["splines"][0]["points"], 3);
    let strand = &cards[0]["strands"][0];
    assert_eq!(strand["count"], 260);
    assert_eq!(
        strand["modifiers"],
        json!([
            { "id": "n3", "type": "clump", "visible": true },
            { "id": "n4", "type": "frizz", "visible": true },
        ])
    );
    assert!(state.get("project").is_none());

    let state = f.call("get_state", json!({ "format": "full" }));
    assert_eq!(state["project"], f.project_json());
    assert!(state.get("outline").is_none());

    let message = f.call_err("get_state", json!({ "format": "tree" }));
    assert!(
        message.contains("\"format\" must be one of \"outline\", \"full\""),
        "{message}"
    );
}

#[test]
fn document_set_changes_the_document() {
    let mut f = Fixture::sample();
    let answer = f.call(
        "document_set",
        json!({ "props": { "ratio": 4, "orient": "v" } }),
    );
    assert_eq!(answer["changed"], true);
    assert_eq!(answer["can_undo"], true);
    assert_eq!(f.session.project().materials[0].size(), [1.0, 4.0]);

    let message = f.call_err("document_set", json!({ "props": { "colour": "red" } }));
    assert!(message.contains("no property \"colour\""), "{message}");
    let message = f.call_err("document_set", json!({ "props": { "orient": "auto" } }));
    assert!(message.contains("expected `h` or `v`"), "{message}");
    assert_eq!(f.session.project().materials[0].size(), [1.0, 4.0]);
}

/// `DOC-6`: the interpolation of the hair splines is set like any document property.
#[test]
fn document_set_changes_the_interpolation() {
    let mut f = Fixture::sample();
    let outline = f.call("get_state", json!({}))["outline"].clone();
    assert_eq!(outline["doc"]["adaptive"], true);
    assert_eq!(outline["doc"]["steps"], 24);

    let answer = f.call(
        "document_set",
        json!({ "props": { "adaptive": false, "steps": 48 } }),
    );
    assert_eq!(answer["changed"], true);
    let outline = f.call("get_state", json!({}))["outline"].clone();
    assert_eq!(outline["doc"]["adaptive"], false);
    assert_eq!(outline["doc"]["steps"], 48);
    assert_eq!(
        f.session.project().doc.interpolation(),
        fhs_core::Interpolation::fixed(48)
    );

    let message = f.call_err("document_set", json!({ "props": { "steps": 0 } }));
    assert!(message.contains("whole number from 1 to 512"), "{message}");
    let message = f.call_err("document_set", json!({ "props": { "steps": 12.5 } }));
    assert!(message.contains("whole number"), "{message}");
    assert_eq!(f.session.project().doc.steps, 48);

    // One undo step, like every change.
    f.call("undo", json!({}));
    assert!(f.session.project().doc.adaptive);
    // The description of the tool tells an agent what the two properties do.
    let tools = fhs_mcp::tools::all_tools();
    let tool = tools
        .iter()
        .find(|t| t.name == "document_set")
        .expect("document_set is listed");
    let text = &tool.description;
    assert!(
        text.contains("adaptive") && text.contains("steps"),
        "{text}"
    );
}

// ------------------------------------------------------------------ cards

#[test]
fn card_add_reports_the_ids_of_card_and_strand() {
    let mut f = Fixture::sample();
    let answer = f.call("card_add", json!({ "name": "Extra" }));
    assert_eq!(
        answer["created"],
        json!([{ "kind": "card", "id": "n33", "name": "Extra", "material": "m1",
                 "strands": ["n34"], "splines": [] }])
    );
    let card = f.session.project().card("n33").unwrap();
    assert_eq!((card.cx, card.cy), (1.0, 0.5), "centre of the 2:1 document");
    assert_eq!(f.session.selection_hint, Some(vec![NodeRef::card("n33")]));

    let answer = f.call(
        "card_add",
        json!({
            "frame": { "cx": 0.4, "cy": 0.3, "w": 0.2, "h": 0.5, "rot": -90, "mirror": true },
            "with_strand": false,
        }),
    );
    assert_eq!(answer["created"][0]["id"], "n35");
    assert_eq!(answer["created"][0]["strands"], json!([]));
    let card = f.session.project().card("n35").unwrap();
    assert_eq!(
        (card.w, card.h, card.rot, card.mirror),
        (0.2, 0.5, -90.0, true)
    );

    let message = f.call_err("card_add", json!({ "frame": { "cx": 0.4 } }));
    assert!(message.contains("missing field"), "{message}");
    let message = f.call_err("card_add", json!({ "cx": 0.4 }));
    assert!(message.contains("unknown argument \"cx\""), "{message}");
    assert_eq!(f.session.project().materials[0].cards.len(), 8);
}

#[test]
fn card_set_delete_and_mirror() {
    let mut f = Fixture::sample();
    let answer = f.call(
        "card_set",
        json!({ "ids": ["n1", "n7"], "props": { "u": 0.25, "v": 0.5, "rot": 0, "name": "Both" } }),
    );
    assert_eq!(answer["changed"], true);
    for id in ["n1", "n7"] {
        let card = f.session.project().card(id).unwrap();
        assert_eq!((card.cx, card.cy, card.rot), (0.5, 0.5, 0.0));
        assert_eq!(card.name, "Both");
    }
    // Setting the same values again changes nothing and leaves no undo step.
    let steps = f.session.editor.undo_len();
    let answer = f.call("card_set", json!({ "ids": ["n1"], "props": { "rot": 0 } }));
    assert_eq!(answer["changed"], false);
    assert_eq!(f.session.editor.undo_len(), steps);

    let message = f.call_err(
        "card_set",
        json!({ "ids": ["n1"], "props": { "width": 1 } }),
    );
    assert!(message.contains("no property \"width\""), "{message}");

    let answer = f.call("card_mirror", json!({ "ids": ["n1", "n7"] }));
    assert_eq!(answer["changed"], true);
    assert!(f.session.project().card("n1").unwrap().mirror);
    assert!(f.session.project().card("n7").unwrap().mirror);
    f.call("card_mirror", json!({ "ids": ["n1"], "mirror": false }));
    assert!(!f.session.project().card("n1").unwrap().mirror);

    let answer = f.call("card_delete", json!({ "ids": ["n1", "n29"] }));
    assert_eq!(answer["deleted"], json!(["n1", "n29"]));
    assert_eq!(f.session.project().materials[0].cards.len(), 4);
    assert!(
        f.session.project().strand("n2").is_none(),
        "its strands are gone too"
    );
    let message = f.call_err("card_delete", json!({ "ids": ["n1"] }));
    assert_eq!(message, "card \"n1\" does not exist");
    let message = f.call_err("card_delete", json!({ "ids": [] }));
    assert!(message.contains("at least 1"), "{message}");
}

// ------------------------------------------------------------------ custom splines

#[test]
fn spline_add_set_points_and_delete() {
    let mut f = Fixture::sample();
    let answer = f.call("spline_add", json!({ "card": "n1" }));
    assert_eq!(
        answer["created"],
        json!([{ "kind": "spline", "id": "n33", "name": "CustomSpline 1", "card": "n1", "points": 3, "strands": [] }])
    );

    let answer = f.call(
        "spline_add",
        json!({
            "card": "n1",
            "name": "Sweep",
            "pts": [{ "u": 0.2, "v": 0.0 }, { "u": 0.8, "v": 1.0, "iu": -0.1, "iv": -0.2 }],
        }),
    );
    assert_eq!(answer["created"][0]["id"], "n34");
    assert_eq!(answer["created"][0]["points"], 2);

    f.call(
        "spline_set_points",
        json!({
            "id": "n34",
            "pts": [
                { "u": 0.5, "v": 0.0 },
                { "u": 0.3, "v": 0.5, "corner": true },
                { "u": 0.5, "v": 1.0 },
            ],
        }),
    );
    let spline = f.session.project().spline("n34").unwrap();
    assert_eq!(spline.pts.len(), 3);
    assert!(spline.pts[1].corner);
    assert_eq!(spline.pts[1].u, 0.3);

    let message = f.call_err(
        "spline_set_points",
        json!({ "id": "n34", "pts": [{ "u": 0, "v": 0 }] }),
    );
    assert!(message.contains("at least 2"), "{message}");
    let message = f.call_err("spline_add", json!({ "card": "n2" }));
    assert_eq!(message, "card \"n2\" does not exist");

    // Deleting a spline takes its strands along.
    let answer = f.call("spline_delete", json!({ "ids": ["n22"] }));
    assert_eq!(answer["deleted"], json!(["n22"]));
    assert!(f.session.project().spline("n22").is_none());
    assert!(f.session.project().strand("n23").is_none());
}

// ------------------------------------------------------------------ strands

#[test]
fn strand_add_set_and_delete() {
    let mut f = Fixture::sample();
    let answer = f.call(
        "strand_add",
        json!({
            "parent": { "kind": "card", "id": "n15" },
            "name": "Top layer",
            "props": { "count": 40, "spread": 0.5, "colRoot": "#102030" },
        }),
    );
    assert_eq!(
        answer["created"],
        json!([{
            "kind": "strand", "id": "n33", "name": "Top layer", "card": "n15",
            "parent": { "kind": "card", "id": "n15" }, "modifiers": [],
        }])
    );
    let strand = f.session.project().strand("n33").unwrap();
    assert_eq!((strand.count, strand.spread), (40, 0.5));
    assert_eq!(strand.col_root, "#102030");

    // On a custom spline the strand follows the curve.
    let answer = f.call(
        "strand_add",
        json!({ "parent": { "kind": "spline", "id": "n22" } }),
    );
    assert_eq!(
        answer["created"][0]["parent"],
        json!({ "kind": "spline", "id": "n22" })
    );
    assert_eq!(answer["created"][0]["card"], "n19");
    assert_eq!(f.session.project().spline("n22").unwrap().strands.len(), 2);

    let answer = f.call(
        "strand_set",
        json!({ "ids": ["n2", "n5"], "props": { "count": 300, "lock": true, "thickPts": [] } }),
    );
    assert_eq!(answer["changed"], true);
    for id in ["n2", "n5"] {
        let strand = f.session.project().strand(id).unwrap();
        assert_eq!(strand.count, 300);
        assert!(strand.lock && strand.thick_pts.is_empty());
    }

    // A wrong value changes nothing, not even the strands before it in the list.
    let before = f.session.project().clone();
    let message = f.call_err(
        "strand_set",
        json!({ "ids": ["n2", "n5"], "props": { "count": 10, "colTip": "blue" } }),
    );
    assert!(
        message.contains("\"colTip\" must be a colour like"),
        "{message}"
    );
    let message = f.call_err(
        "strand_set",
        json!({ "ids": ["n2", "n404"], "props": { "count": 10 } }),
    );
    assert_eq!(message, "strand \"n404\" does not exist");
    assert_eq!(*f.session.project(), before);

    // Border snapping keeps a strand inside its card.
    f.call(
        "strand_set",
        json!({ "ids": ["n20"], "props": { "pos": 5.0 }, "clamp_to_card": true }),
    );
    assert!(f.session.project().strand("n20").unwrap().pos <= 1.0);

    let answer = f.call("strand_delete", json!({ "ids": ["n33", "n23"] }));
    assert_eq!(answer["deleted"], json!(["n33", "n23"]));
    assert!(f.session.project().strand("n33").is_none());
    assert!(
        f.session.project().modifier("n24").is_none(),
        "its modifiers are gone too"
    );
}

// ------------------------------------------------------------------ modifiers

#[test]
fn modifier_add_set_move_and_delete() {
    let mut f = Fixture::sample();
    let answer = f.call(
        "modifier_add",
        json!({ "strands": ["n2", "n5"], "kind": "wave", "props": { "amp": 0.08, "freq": 5 } }),
    );
    assert_eq!(
        answer["created"],
        json!([
            { "kind": "modifier", "id": "n33", "type": "wave", "strand": "n2", "index": 2 },
            { "kind": "modifier", "id": "n34", "type": "wave", "strand": "n5", "index": 1 },
        ])
    );
    let wave = f.session.project().modifier("n33").unwrap();
    assert_eq!(wave.kind.get("amp"), Some(0.08));
    assert_eq!(wave.kind.get("freq"), Some(5.0));
    assert_eq!(wave.kind.get("range"), Some(2.0), "the rest are defaults");

    f.call(
        "modifier_set",
        json!({ "ids": ["n33", "n34"], "props": { "amp": 0.2, "visible": false } }),
    );
    for id in ["n33", "n34"] {
        let wave = f.session.project().modifier(id).unwrap();
        assert_eq!(wave.kind.get("amp"), Some(0.2));
        assert!(!wave.visible);
    }
    let message = f.call_err(
        "modifier_set",
        json!({ "ids": ["n33"], "props": { "strength": 1 } }),
    );
    assert!(message.contains("no parameter \"strength\""), "{message}");
    let message = f.call_err("modifier_add", json!({ "strands": ["n2"], "kind": "curl" }));
    assert!(
        message.contains("\"kind\" must be one of \"clump\", \"wave\""),
        "{message}"
    );

    // n2 holds clump n3, frizz n4, wave n33.
    let stack = |f: &Fixture| -> Vec<String> {
        let strand = f.session.project().strand("n2").unwrap();
        strand.mods.iter().map(|m| m.id.clone()).collect()
    };
    f.call("modifier_move", json!({ "id": "n33", "index": 0 }));
    assert_eq!(stack(&f), ["n33", "n3", "n4"]);
    f.call("modifier_move", json!({ "id": "n33", "index": 99 }));
    assert_eq!(stack(&f), ["n3", "n4", "n33"]);
    let message = f.call_err("modifier_move", json!({ "id": "n33", "index": -1 }));
    assert!(
        message.contains("\"index\" must be at least 0"),
        "{message}"
    );

    let answer = f.call("modifier_delete", json!({ "ids": ["n3", "n33"] }));
    assert_eq!(answer["deleted"], json!(["n3", "n33"]));
    assert_eq!(stack(&f), ["n4"]);
    assert_eq!(f.session.selection_hint, Some(vec![NodeRef::strand("n2")]));
}

/// `MOD-3`: position of a clump across the strand and its mask curve.
#[test]
fn clump_translate_x_and_mask_curve() {
    let mut f = Fixture::sample();
    let answer = f.call(
        "modifier_add",
        json!({ "strands": ["n30"], "kind": "clump", "props": {
            "count": 1, "strength": 1, "translateX": -1,
            "curveLeft": 1, "curveRight": 0.2,
            "curvePts": [{ "t": 0.4, "v": 0.8 }],
        } }),
    );
    let id = answer["created"][0]["id"].as_str().unwrap().to_owned();
    let clump = f.session.project().modifier(&id).unwrap().clone();
    assert_eq!(clump.kind.get("translateX"), Some(-1.0));
    assert_eq!(clump.kind.get("curveRight"), Some(0.2));
    assert_eq!(
        clump.kind.get("centerRand"),
        Some(0.0),
        "a new clump lies evenly"
    );
    assert_eq!(clump.kind.curve("curvePts").unwrap().len(), 1);

    f.call(
        "modifier_set",
        json!({ "ids": [id], "props": { "translateX": 0.5, "maskLeft": 0.25, "curvePts": [] } }),
    );
    let clump = f.session.project().modifier(&id).unwrap().clone();
    assert_eq!(clump.kind.get("translateX"), Some(0.5));
    assert_eq!(clump.kind.get("maskLeft"), Some(0.25));
    assert!(clump.kind.curve("curvePts").unwrap().is_empty());

    let message = f.call_err(
        "modifier_set",
        json!({ "ids": [id], "props": { "curvePts": 1 } }),
    );
    assert!(message.contains("list of points"), "{message}");
    // The clumps of the sample were saved before: they keep their random centres.
    assert_eq!(
        f.session
            .project()
            .modifier("n3")
            .unwrap()
            .kind
            .get("centerRand"),
        Some(1.0)
    );
    // The full state names every parameter, the curve included.
    let state = f.call("get_state", json!({ "format": "full" }));
    let text = state.to_string();
    assert!(
        text.contains("\"translateX\":0.5") && text.contains("\"curvePts\":[]"),
        "{text}"
    );
    // Settings go from clump to clump with the curve.
    f.call(
        "modifier_set",
        json!({ "ids": [id], "props": { "curvePts": [{ "t": 0.5, "v": 0.1 }] } }),
    );
    f.call(
        "settings_copy",
        json!({ "from": { "kind": "modifier", "id": id },
                "to": [{ "kind": "modifier", "id": "n3" }] }),
    );
    let target = f.session.project().modifier("n3").unwrap();
    assert_eq!(target.kind.get("translateX"), Some(0.5));
    assert_eq!(target.kind.curve("curvePts").unwrap().len(), 1);
}

/// `MOD-4` to `MOD-6`: the mask on every modifier, the new parameters and the modifier
/// Contain.
#[test]
fn masks_new_parameters_and_contain() {
    let mut f = Fixture::sample();
    // A wave only on the right half of the strand, each hair with its own wave length.
    let answer = f.call(
        "modifier_add",
        json!({ "strands": ["n30"], "kind": "wave", "props": {
            "amp": 0.05, "freqRand": 0.4, "maskLeft": 0.5,
            "curveLeft": 0.2, "curvePts": [{ "t": 0.5, "v": 0.9 }],
        } }),
    );
    let wave = answer["created"][0]["id"].as_str().unwrap().to_owned();
    let stored = f.session.project().modifier(&wave).unwrap().clone();
    assert_eq!(stored.kind.get("freqRand"), Some(0.4));
    let mask = stored.kind.mask().unwrap();
    assert_eq!(
        (mask.left, mask.curve_left, mask.curve_pts.len()),
        (0.5, 0.2, 1)
    );

    // Contain at the end of the stack, first cutting, then bending.
    let answer = f.call(
        "modifier_add",
        json!({ "strands": ["n30"], "kind": "contain", "props": { "mode": 0, "rand": 0.5 } }),
    );
    let contain = answer["created"][0]["id"].as_str().unwrap().to_owned();
    assert_eq!(answer["created"][0]["type"], "contain");
    f.call(
        "modifier_set",
        json!({ "ids": [contain], "props": { "mode": 1, "soft": 0.7 } }),
    );
    let stored = f.session.project().modifier(&contain).unwrap();
    assert_eq!(
        (stored.kind.get("mode"), stored.kind.get("soft")),
        (Some(1.0), Some(0.7))
    );
    // The other new parameters, each on a modifier of the sample.
    // n3 clump, n4 frizz, n11 bend.
    f.call(
        "modifier_set",
        json!({ "ids": ["n3"], "props": {
            "strengthRoot": 0, "strengthTip": 1, "strengthPts": [{ "t": 0.6, "v": 0.2 }],
        } }),
    );
    f.call(
        "modifier_set",
        json!({ "ids": ["n4"], "props": { "shared": 1, "ampRand": 0.5 } }),
    );
    f.call(
        "modifier_set",
        json!({ "ids": ["n11"], "props": { "end": 0.6 } }),
    );
    let project = f.session.project();
    assert_eq!(
        project
            .modifier("n3")
            .unwrap()
            .kind
            .curve("strengthPts")
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        project.modifier("n4").unwrap().kind.get("shared"),
        Some(1.0)
    );
    assert_eq!(project.modifier("n11").unwrap().kind.get("end"), Some(0.6));
    // A wave has no strength curve; the message names what it has.
    let message = f.call_err(
        "modifier_set",
        json!({ "ids": [wave], "props": { "strengthPts": [] } }),
    );
    assert!(
        message.contains("freqRand") && message.contains("curvePts"),
        "{message}"
    );
    // Undo takes the last change back.
    f.call("undo", json!({}));
    assert_eq!(
        f.session.project().modifier("n11").unwrap().kind.get("end"),
        Some(1.0)
    );
}

// ------------------------------------------------------------------ presets

#[test]
fn preset_list_apply_and_save() {
    let mut f = Fixture::sample();
    let list = f.call("preset_list", json!({}));
    assert_eq!(
        names(&list["colors"]),
        [
            "Brown",
            "Blonde",
            "Black",
            "Red",
            "Grey",
            "Blue",
            "Platinum",
            "Golden Blonde",
            "Light Brown",
            "Medium Brown",
            "Dark Brown",
            "Jet Black",
            "Auburn",
            "Copper"
        ]
    );
    // A pigment preset (`COL-7`) names its way of giving the colour.
    assert_eq!(
        list["colors"][12]["values"],
        json!({
            "colorMode": "melanin", "melanin": 0.6, "redness": 0.8,
            "dye": "#ffffff", "tintRoot": "#ffffff", "tintTip": "#ffffff"
        })
    );
    assert_eq!(
        list["colors"][1]["values"],
        json!({ "colRoot": "#8a6a3a", "colTip": "#f1dcae" })
    );
    assert_eq!(list["strands"][2]["name"], "Wavy");
    assert_eq!(list["strands"][2]["shape"]["mods"][0]["type"], "wave");
    assert_eq!(list["file"], Value::Null);

    // A colour preset on a card colours all its strands.
    f.call(
        "preset_apply",
        json!({ "kind": "color", "name": "blonde", "targets": [{ "kind": "card", "id": "n1" }] }),
    );
    for id in ["n2", "n5"] {
        let strand = f.session.project().strand(id).unwrap();
        assert_eq!(
            (strand.col_root.as_str(), strand.col_tip.as_str()),
            ("#8a6a3a", "#f1dcae")
        );
    }

    // A strand preset on a card adds a strand; on a strand it replaces shape and modifiers.
    let answer = f.call(
        "preset_apply",
        json!({ "kind": "strand", "name": "Wavy", "targets": [{ "kind": "card", "id": "n15" }] }),
    );
    let created = &answer["created"][0];
    assert_eq!(
        (created["kind"].as_str(), created["name"].as_str()),
        (Some("strand"), Some("Wavy"))
    );
    assert_eq!(created["modifiers"].as_array().unwrap().len(), 2);
    assert_eq!(created["modifiers"][0]["type"], "wave");
    f.call(
        "preset_apply",
        json!({ "kind": "strand", "name": "Thin wisps", "targets": [{ "kind": "strand", "id": "n2" }] }),
    );
    let strand = f.session.project().strand("n2").unwrap();
    assert_eq!(strand.count, 28);
    assert_eq!(
        strand.col_root, "#8a6a3a",
        "a strand preset leaves the colour alone"
    );

    let message = f.call_err(
        "preset_apply",
        json!({ "kind": "color", "name": "Pink", "targets": [{ "kind": "card", "id": "n1" }] }),
    );
    assert!(
        message.contains("no colour preset \"Pink\" (known: Brown, Blonde"),
        "{message}"
    );
    let message = f.call_err(
        "preset_apply",
        json!({ "kind": "color", "name": "Red", "targets": [{ "kind": "mesh", "id": "n1" }] }),
    );
    assert!(message.contains("\"targets\""), "{message}");

    // Without a preset file a new preset lives in the session only.
    let answer = f.call("preset_save", json!({ "kind": "color", "strand": "n2" }));
    assert_eq!(
        answer,
        json!({ "kind": "color", "name": "Preset 15", "updated": false, "builtin": false, "persisted": false, "file": null })
    );
    assert_eq!(
        f.session.presets.colors[14].v.col_root.as_deref(),
        Some("#8a6a3a")
    );
    let message = f.call_err("preset_save", json!({ "kind": "strand", "strand": "n1" }));
    assert_eq!(message, "strand \"n1\" does not exist");

    // With a preset file it is written at once.
    let file = tmp_dir("presets").join("presets.json");
    f.session = Session::open(sample_path())
        .unwrap()
        .with_presets_file(&file)
        .unwrap();
    let answer = f.call(
        "preset_save",
        json!({ "kind": "strand", "strand": "n8", "name": "My clumps" }),
    );
    assert_eq!(answer["persisted"], true);
    assert_eq!(answer["name"], "My clumps");
    let stored = fhs_core::PresetLibrary::load_or_default(&file).unwrap();
    assert_eq!(stored.strands.last().unwrap().name, "My clumps");
    assert_eq!(stored.strands.last().unwrap().v.mods.len(), 3);
    assert_eq!(
        f.call("preset_list", json!({}))["strands"][3]["name"],
        "My clumps"
    );

    // If the file cannot be written, the preset is not kept either.
    f.session.presets_path = Some(file.with_file_name("missing").join("presets.json"));
    f.call_err(
        "preset_save",
        json!({ "kind": "color", "strand": "n8", "name": "Lost" }),
    );
    assert_eq!(f.session.presets.colors.len(), 14);
}

/// `COL-4`: `preset_save` with `overwrite` is "Update Preset": the preset of that name takes
/// the values of the strand and keeps its name and place.
#[test]
fn preset_save_overwrites_a_preset_by_name() {
    let mut f = Fixture::sample();
    f.call(
        "strand_set",
        json!({ "ids": ["n2"], "props": { "colRoot": "#102030", "colTip": "#405060", "spec": 0.25 } }),
    );
    let answer = f.call(
        "preset_save",
        json!({ "kind": "color", "strand": "n2", "name": "blonde", "overwrite": true }),
    );
    assert_eq!(
        (answer["name"].as_str(), answer["updated"].as_bool()),
        (Some("Blonde"), Some(true)),
        "found without regard to case, its name stays"
    );
    assert_eq!(f.session.presets.colors.len(), 14, "none was added");
    let blonde = &f.session.presets.colors[1];
    assert_eq!(blonde.name, "Blonde");
    assert_eq!(blonde.v.col_root.as_deref(), Some("#102030"));
    assert_eq!(blonde.v.col_tip.as_deref(), Some("#405060"));
    assert_eq!(blonde.v.spec, Some(0.25));
    assert_eq!(
        f.session.presets.colors[0].v.col_root.as_deref(),
        Some("#2b1a10"),
        "the others stay"
    );
    // The project is not touched: nothing to undo beyond the strand_set.
    assert_eq!(f.session.editor.undo_len(), 1);

    // No preset of that name: a new one, and the answer says so.
    let answer = f.call(
        "preset_save",
        json!({ "kind": "color", "strand": "n2", "name": "Ash", "overwrite": true }),
    );
    assert_eq!(answer["updated"], false);
    assert_eq!(f.session.presets.colors.len(), 15);
    // Without overwrite a second preset of the same name is added, as before.
    f.call(
        "preset_save",
        json!({ "kind": "color", "strand": "n2", "name": "Ash" }),
    );
    assert_eq!(f.session.presets.colors.len(), 16);
    // Overwrite needs a name.
    let message = f.call_err(
        "preset_save",
        json!({ "kind": "color", "strand": "n2", "overwrite": true }),
    );
    assert!(message.contains("needs the \"name\""), "{message}");
    assert_eq!(f.session.presets.colors.len(), 16);

    // Strand presets as well.
    let answer = f.call(
        "preset_save",
        json!({ "kind": "strand", "strand": "n8", "name": "Wavy", "overwrite": true }),
    );
    assert_eq!(answer["updated"], true);
    assert_eq!(f.session.presets.strands.len(), 3);
    let count = f.session.project().strand("n8").unwrap().count;
    assert_eq!(f.session.presets.strands[2].v.count, Some(count));

    // With a preset file the change is written; if it cannot be written, it is taken back.
    let file = tmp_dir("presets_overwrite").join("presets.json");
    f.session = Session::open(sample_path())
        .unwrap()
        .with_presets_file(&file)
        .unwrap();
    let answer = f.call(
        "preset_save",
        json!({ "kind": "color", "strand": "n2", "name": "Red", "overwrite": true }),
    );
    assert_eq!(answer["persisted"], true);
    let stored = fhs_core::PresetLibrary::load_or_default(&file).unwrap();
    let root = f.session.project().strand("n2").unwrap().col_root.clone();
    assert_eq!(stored.colors[3].name, "Red");
    assert_eq!(stored.colors[3].v.col_root.as_deref(), Some(root.as_str()));
    assert_eq!(stored.colors.len(), 14);
    // Red came with the program: the change is in the overrides file, and the answer and
    // preset_list say so. A preset of the user goes to the preset file.
    let overrides = fhs_core::PresetLibrary::overrides_path(&file);
    assert_eq!(answer["builtin"], true);
    assert_eq!(answer["file"], overrides.to_string_lossy().as_ref());
    assert!(std::fs::read_to_string(&overrides).unwrap().contains(&root));
    assert!(!std::fs::read_to_string(&file).unwrap().contains("Red"));
    let answer = f.call(
        "preset_save",
        json!({ "kind": "color", "strand": "n2", "name": "Mine" }),
    );
    assert_eq!(answer["builtin"], false);
    assert_eq!(answer["file"], file.to_string_lossy().as_ref());
    assert!(std::fs::read_to_string(&file).unwrap().contains("Mine"));
    let list = f.call("preset_list", json!({}));
    assert_eq!(list["colors"][3]["builtin"], true);
    assert_eq!(list["colors"][14]["builtin"], false);
    assert_eq!(list["file"], file.to_string_lossy().as_ref());
    assert_eq!(list["overrides_file"], overrides.to_string_lossy().as_ref());
    // Without the overrides file the original is back, and the user's preset stays.
    std::fs::remove_file(&overrides).unwrap();
    let reset = fhs_core::PresetLibrary::load_or_default(&file).unwrap();
    assert_eq!(reset.colors[3].v.col_root.as_deref(), Some("#4a140a"));
    assert_eq!(reset.colors[14].name, "Mine");
    f.session.presets_path = Some(file.with_file_name("missing").join("presets.json"));
    let before = f.session.presets.clone();
    f.call_err(
        "preset_save",
        json!({ "kind": "color", "strand": "n8", "name": "Black", "overwrite": true }),
    );
    assert_eq!(f.session.presets, before);
}

// ------------------------------------------------------------------ visibility, undo

#[test]
fn set_visible_hides_and_shows() {
    let mut f = Fixture::sample();
    f.call(
        "set_visible",
        json!({ "kind": "strand", "ids": ["n2", "n5"], "visible": false }),
    );
    assert!(!f.session.project().strand("n2").unwrap().visible);
    assert!(!f.session.project().strand("n5").unwrap().visible);
    f.call(
        "set_visible",
        json!({ "kind": "modifier", "ids": ["n3"], "visible": false }),
    );
    assert!(!f.session.project().modifier("n3").unwrap().visible);
    f.call(
        "set_visible",
        json!({ "kind": "card", "ids": ["n1"], "visible": false }),
    );
    f.call(
        "set_visible",
        json!({ "kind": "spline", "ids": ["n22"], "visible": false }),
    );
    assert!(!f.session.project().card("n1").unwrap().visible);
    assert!(!f.session.project().spline("n22").unwrap().visible);
    f.call(
        "set_visible",
        json!({ "kind": "strand", "ids": ["n2"], "visible": true }),
    );
    assert!(f.session.project().strand("n2").unwrap().visible);

    let message = f.call_err(
        "set_visible",
        json!({ "kind": "card", "ids": ["n2"], "visible": true }),
    );
    assert_eq!(message, "card \"n2\" does not exist");
    let message = f.call_err(
        "set_visible",
        json!({ "kind": "mesh", "ids": ["n2"], "visible": true }),
    );
    assert!(message.contains("\"kind\" must be one of"), "{message}");
}

#[test]
fn every_changing_tool_call_is_one_undo_step() {
    let mut f = Fixture::sample();
    let start = f.session.project().clone();
    let calls = [
        ("document_set", json!({ "props": { "grid": false } })),
        ("card_add", json!({})),
        (
            "card_set",
            json!({ "ids": ["n1", "n7"], "props": { "w": 0.3 } }),
        ),
        ("card_mirror", json!({ "ids": ["n1"] })),
        ("spline_add", json!({ "card": "n1" })),
        (
            "strand_add",
            json!({ "parent": { "kind": "card", "id": "n1" } }),
        ),
        (
            "strand_set",
            json!({ "ids": ["n2", "n5"], "props": { "count": 77 } }),
        ),
        (
            "modifier_add",
            json!({ "strands": ["n2", "n5"], "kind": "bend" }),
        ),
        (
            "modifier_set",
            json!({ "ids": ["n3"], "props": { "strength": 0.1 } }),
        ),
        ("modifier_move", json!({ "id": "n3", "index": 1 })),
        (
            "set_visible",
            json!({ "kind": "card", "ids": ["n7"], "visible": false }),
        ),
        (
            "preset_apply",
            json!({ "kind": "color", "name": "Red", "targets": [{ "kind": "card", "id": "n7" }] }),
        ),
        ("mesh_import", json!({ "path": "D:/Meshes/Head.fbx" })),
        (
            "command",
            json!({ "command": { "cmd": "card_rotate", "ids": ["n1"], "degrees": 90 } }),
        ),
        ("modifier_delete", json!({ "ids": ["n3"] })),
        ("strand_delete", json!({ "ids": ["n5"] })),
        ("spline_delete", json!({ "ids": ["n22"] })),
        ("card_delete", json!({ "ids": ["n29"] })),
    ];
    for (i, (tool, arguments)) in calls.iter().enumerate() {
        let answer = f.call(tool, arguments.clone());
        assert_eq!(answer["changed"], true, "{tool}");
        assert_eq!(f.session.editor.undo_len(), i + 1, "{tool}");
    }
    let end = f.session.project().clone();

    let answer = f.call("undo", json!({}));
    assert_eq!(answer["steps"], 1);
    assert_eq!(
        f.session.project().materials[0].cards.len(),
        start.materials[0].cards.len() + 1,
        "card n29 is back"
    );
    let answer = f.call("redo", json!({}));
    assert_eq!(
        (answer["steps"].as_u64(), answer["can_redo"].as_bool()),
        (Some(1), Some(false))
    );
    assert_eq!(*f.session.project(), end);

    // More steps than there are: as many as possible, no error.
    let answer = f.call("undo", json!({ "steps": 100 }));
    assert_eq!(answer["steps"], calls.len());
    assert_eq!(answer["can_undo"], false);
    assert_eq!(*f.session.project(), start);
    let answer = f.call("undo", json!({}));
    assert_eq!(
        (answer["steps"].as_u64(), answer["note"].as_str()),
        (Some(0), Some("Nothing to undo."))
    );
    let answer = f.call("redo", json!({ "steps": calls.len() }));
    assert_eq!(answer["steps"], calls.len());
    assert_eq!(*f.session.project(), end);
    assert_eq!(f.call("redo", json!({}))["note"], "Nothing to redo.");
    let message = f.call_err("undo", json!({ "steps": 0 }));
    assert!(
        message.contains("\"steps\" must be at least 1"),
        "{message}"
    );
}

// ------------------------------------------------------------------ meshes

#[test]
fn mesh_import_list_and_uvs() {
    let mut f = Fixture::sample();
    let list = f.call("mesh_list", json!({}));
    assert_eq!(list["meshes"], json!([]));
    assert_eq!(
        list["mesh_file"], "HeadHair.glb",
        "the file the project remembers"
    );

    let answer = f.call("mesh_import", json!({ "path": "D:/Meshes/Head.fbx" }));
    assert_eq!(answer["mesh_file"], "D:/Meshes/Head.fbx");
    assert_eq!(names(&answer["meshes"]), ["Head", "HairCards"]);
    // Another file: all its meshes start in pbr_default, whatever the backend shows and
    // whatever the project said about the scene before (`3D-3`).
    assert_eq!(answer["meshes"][1]["shading"], "pbr_default");
    assert!(f.session.project().scene.shading.is_empty());
    assert_eq!(answer["meshes"][1]["triangles"], 48);
    assert_eq!(f.session.project().scene.mesh_file, "D:/Meshes/Head.fbx");
    assert_eq!(
        f.backend.calls[1],
        BackendCall::ImportMesh {
            path: "D:/Meshes/Head.fbx".into()
        }
    );
    assert_eq!(
        f.call("mesh_list", json!({}))["meshes"]
            .as_array()
            .unwrap()
            .len(),
        2
    );

    // The hair cards are named by the agent; the group is stored in the project, shows in
    // the list and is an undo step.
    let set = f.call(
        "mesh_shading_set",
        json!({ "meshes": ["HairCards"], "shading": "pbr_hair" }),
    );
    assert_eq!(set["changed"], true);
    assert_eq!(set["meshes"][1]["shading"], "pbr_hair");
    assert_eq!(
        f.session.project().scene.shading_of("HairCards"),
        fhs_core::MeshShading::PbrHair
    );
    let list = f.call("mesh_list", json!({}));
    assert_eq!(list["meshes"][0]["shading"], "pbr_default");
    assert_eq!(list["meshes"][1]["shading"], "pbr_hair");
    assert_eq!(list["hair"]["roughness"], 0.3);
    let error = f.call_err(
        "mesh_shading_set",
        json!({ "meshes": ["Hairs"], "shading": "pbr_hair" }),
    );
    assert!(
        error.contains("no mesh \"Hairs\"") && error.contains("HairCards"),
        "{error}"
    );
    f.call("undo", json!({}));
    assert_eq!(
        f.call("mesh_list", json!({}))["meshes"][1]["shading"],
        "pbr_default"
    );

    // Hair shader controls: stored in the project, clamped, one undo step.
    let hair = f.call(
        "hair_set",
        json!({ "props": { "roughness": 0.05, "scatter": 0.25, "unlit": true } }),
    );
    assert_eq!(hair["changed"], true);
    let state = f.call("get_state", json!({}));
    let scene = &state["outline"]["scene"];
    assert_eq!(scene["hair"]["roughness"], 0.1);
    assert_eq!(scene["hair"]["scatter"], 0.25);
    assert_eq!(scene["hair"]["unlit"], true);
    let error = f.call_err("hair_set", json!({ "props": { "gloss": 1 } }));
    assert!(error.contains("gloss"), "{error}");
    // The environment goes through the generic tool.
    f.call(
        "command",
        json!({ "command": { "cmd": "scene_environment_set", "hdri": "city.exr" } }),
    );
    assert_eq!(f.session.project().scene.hdri.as_deref(), Some("city.exr"));

    // The document is 2 × 1 units: UV 0–1 maps to x 0–2.
    let uvs = f.call("mesh_uvs", json!({ "mesh": "HairCards" }));
    assert_eq!(uvs["doc_size"], json!([2.0, 1.0]));
    let islands = uvs["islands"].as_array().unwrap();
    assert_eq!(islands.len(), 3);
    assert_eq!(
        islands[0]["uv"],
        json!([[0.05, 0.1], [0.25, 0.1], [0.25, 0.9], [0.05, 0.9]])
    );
    assert_eq!(
        islands[0]["quad"],
        json!([[0.1, 0.1], [0.5, 0.1], [0.5, 0.9], [0.1, 0.9]])
    );
    let frame = &islands[0]["frame"];
    let near = |value: &Value, expected: f64| (value.as_f64().unwrap() - expected).abs() < 1e-9;
    assert!(
        near(&frame["cx"], 0.3) && near(&frame["cy"], 0.5),
        "{frame}"
    );
    assert!(
        near(&frame["w"], 0.4) && near(&frame["h"], 0.8) && near(&frame["rot"], 0.0),
        "{frame}"
    );

    // The frame goes straight into card_add, the quads into card_fit_to_island.
    let answer = f.call("card_add", json!({ "frame": frame, "name": "On island" }));
    let id = answer["created"][0]["id"].as_str().unwrap().to_owned();
    let card = f.session.project().card(&id).unwrap();
    assert!((card.w - 0.4).abs() < 1e-9 && (card.h - 0.8).abs() < 1e-9);
    let quads: Vec<Value> = islands.iter().map(|i| i["quad"].clone()).collect();
    f.call(
        "command",
        json!({ "command": { "cmd": "card_fit_to_island", "ids": ["n1"], "islands": quads } }),
    );
    let card = f.session.project().card("n1").unwrap();
    // n1 sits at (0.75, 0.125); the island with its centre at x 0.8 is the nearest.
    assert!(
        (card.cx - 0.8).abs() < 1e-9 && (card.w - 0.4).abs() < 1e-9,
        "{}",
        card.cx
    );

    let message = f.call_err("mesh_uvs", json!({ "mesh": "Eyebrows" }));
    assert_eq!(
        message,
        "there is no mesh \"Eyebrows\" (known: Head, HairCards)"
    );
    let message = f.call_err("mesh_uvs", json!({}));
    assert!(message.contains("missing argument \"mesh\""), "{message}");
}

// ------------------------------------------------------------------ render, bake, export

#[test]
fn render_preview_returns_an_image() {
    let mut f = Fixture::sample();
    let result = f.call_raw("render_preview", json!({}));
    assert_eq!(result["isError"], false);
    let content = result["content"].as_array().unwrap();
    assert_eq!(content.len(), 2);
    assert_eq!(content[0]["type"], "image");
    assert_eq!(content[0]["mimeType"], "image/png");
    let png = BASE64.decode(content[0]["data"].as_str().unwrap()).unwrap();
    assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
    let info: Value = serde_json::from_str(result_text(&result)).unwrap();
    assert_eq!(
        info,
        json!({ "material": "m1", "channel": "shaded", "quality": "render", "width": 1024,
                "height": 512, "bytes": png.len(), "inline": "full" })
    );
    assert_eq!(
        f.backend.calls,
        [BackendCall::RenderPreview {
            request: PreviewRequest {
                channel: DisplayChannel::Shaded,
                size: 1024,
                quality: Quality::Render,
                material: 0,
            },
            cards: 6,
        }]
    );

    let file = tmp_dir("preview").join("roottip.png");
    let info = f.call(
        "render_preview",
        json!({ "channel": "roottip", "size": 64, "quality": "preview", "path": slashes(&file) }),
    );
    assert_eq!(
        (info["width"].as_u64(), info["height"].as_u64()),
        (Some(64), Some(32))
    );
    assert_eq!(info["path"], slashes(&file));
    assert_eq!(
        std::fs::read(&file).unwrap().len() as u64,
        info["bytes"].as_u64().unwrap()
    );
    assert_eq!(
        f.backend.calls[1],
        BackendCall::RenderPreview {
            request: PreviewRequest {
                channel: DisplayChannel::RootTip,
                size: 64,
                quality: Quality::Preview,
                material: 0,
            },
            cards: 6,
        }
    );

    // Next to a file the answer carries a preview, not the whole picture again; `inline`
    // says otherwise. A picture that is small already is its own preview (the one above).
    assert_eq!(info["inline"], "full");
    let large = tmp_dir("preview_inline").join("large.png");
    let result = f.call_raw("render_preview", json!({ "path": slashes(&large) }));
    let content = result["content"].as_array().unwrap();
    assert_eq!(content.len(), 2);
    let preview = BASE64.decode(content[0]["data"].as_str().unwrap()).unwrap();
    let written = std::fs::read(&large).unwrap();
    assert!(preview.len() < written.len() / 3);
    let info: Value = serde_json::from_str(result_text(&result)).unwrap();
    assert_eq!(info["inline"], "preview");
    assert_eq!(info["inline_size"], json!([512, 256]));
    assert_eq!(
        (info["width"].as_u64(), info["bytes"].as_u64()),
        (Some(1024), Some(written.len() as u64))
    );
    assert!(info["note"]
        .as_str()
        .unwrap()
        .contains("preview of 512 x 256 px"));
    let result = f.call_raw(
        "render_preview",
        json!({ "path": slashes(&large), "inline": "full" }),
    );
    let full = BASE64
        .decode(result["content"][0]["data"].as_str().unwrap())
        .unwrap();
    assert_eq!(full, written);
    let result = f.call_raw(
        "render_preview",
        json!({ "path": slashes(&large), "inline": "none" }),
    );
    assert_eq!(
        result["content"].as_array().unwrap().len(),
        1,
        "only the text"
    );
    let result = f.call_raw("render_preview", json!({ "inline": "preview" }));
    let info: Value = serde_json::from_str(result_text(&result)).unwrap();
    assert_eq!(info["inline_size"], json!([512, 256]));
    let message = f.call_err("render_preview", json!({ "inline": "none" }));
    assert!(message.contains("would return nothing"), "{message}");
    f.backend.calls.truncate(2);

    let message = f.call_err("render_preview", json!({ "channel": "glow" }));
    assert!(
        message.contains("\"channel\" must be one of \"shaded\", \"albedo\""),
        "{message}"
    );
    let message = f.call_err("render_preview", json!({ "size": 4 }));
    assert!(
        message.contains("\"size\" must be between 16 and 8192"),
        "{message}"
    );
    assert_eq!(
        f.backend.calls.len(),
        2,
        "wrong arguments never reach the backend"
    );

    f.backend.fail_with = Some("the GPU device was lost".to_owned());
    assert_eq!(
        f.call_err("render_preview", json!({})),
        "the GPU device was lost"
    );
}

/// `MCP-4`: one framed three-quarter view of 1600 x 1000 pixels unless the call says more,
/// returned as an image.
#[test]
fn render_3d_returns_the_picture_of_the_3d_viewport() {
    let mut f = Fixture::sample();
    let result = f.call_raw("render_3d", json!({}));
    assert_eq!(result["isError"], false, "{}", result_text(&result));
    let content = result["content"].as_array().unwrap();
    assert_eq!(content.len(), 2, "one image and the text");
    assert_eq!(content[0]["type"], "image");
    assert_eq!(content[0]["mimeType"], "image/png");
    let png = BASE64.decode(content[0]["data"].as_str().unwrap()).unwrap();
    assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
    let info: Value = serde_json::from_str(result_text(&result)).unwrap();
    assert_eq!(
        (info["width"].as_u64(), info["height"].as_u64()),
        (Some(1600), Some(1000))
    );
    assert_eq!(info["aa"], "standard");
    assert_eq!(info["aa_pictures"], 16);
    assert_eq!(info["environment"], "built-in studio");
    assert_eq!(info["mesh_path"], "HeadHair.glb");
    assert_eq!(info["bounds"]["min"].as_array().map(Vec::len), Some(3));
    // In words, from the camera the backend answered with (the mock's stands in front).
    assert_eq!(
        images_of(&info)[0]["shows"],
        "the front of a figure that faces +Z"
    );
    assert_eq!(info["channel"], "shaded");
    assert_eq!(info["background"], "viewport");
    assert_eq!(info["mesh_file"], "HeadHair.glb");
    assert_eq!(info["meshes"], json!(["Head", "HairCards"]));
    assert_eq!(info["hair"]["unlit"], false);
    let images = info["images"].as_array().unwrap();
    assert_eq!(images.len(), 1);
    assert_eq!(images[0]["name"], "three_quarter");
    assert_eq!(images[0]["bytes"].as_u64(), Some(png.len() as u64));
    assert!(images[0].get("path").is_none());
    // The camera that was used comes back, so that the picture can be repeated.
    for key in ["eye", "target"] {
        assert_eq!(images[0]["camera"][key].as_array().map(Vec::len), Some(3));
    }
    assert_eq!(images[0]["camera"]["fov"], 45.0);
    assert_eq!(
        f.backend.calls,
        [BackendCall::Render3d {
            request: Render3dRequest {
                width: 1600,
                height: 1000,
                anti_aliasing: AntiAliasing3d::Standard,
                channel: DisplayChannel::Shaded,
                background: Background3d::Viewport,
                meshes: None,
                focus: None,
                views: vec![View3d {
                    name: "three_quarter".to_owned(),
                    camera: Camera3d::Direction {
                        direction: ViewDirection::ThreeQuarter,
                        frame: true,
                        orbit_yaw: 0.0,
                        orbit_pitch: 0.0,
                        distance: 1.0,
                    },
                    fov: None,
                    light_yaw: None,
                }],
            },
            // Meshes are looked for next to the project file.
            project_file: Some(sample_path()),
            hair: f.session.project().scene.hair.clone(),
        }]
    );
    // The tool is listed as one that only reads.
    let listed = f.request("tools/list", Value::Null);
    let tool = listed["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .find(|tool| tool["name"] == "render_3d")
        .expect("render_3d is listed")
        .clone();
    assert_eq!(tool["annotations"]["readOnlyHint"], true);
    assert!(fhs_mcp::tools::BACKGROUND_TOOLS.contains(&"render_3d"));
}

/// The `*_set` tools answer with what they replaced, and the outline names the colours of a
/// strand: a before/after needs no extra call (found by a probe with an AI agent).
#[test]
fn set_tools_answer_with_the_previous_values() {
    let mut f = Fixture::sample();
    let outline = f.call("get_state", json!({}));
    let strand = &outline["outline"]["materials"][0]["cards"][0]["strands"][0];
    assert_eq!(strand["id"], "n2");
    let (root, tip) = (strand["colRoot"].clone(), strand["colTip"].clone());
    assert!(root.as_str().is_some_and(|c| c.starts_with('#')));
    let answer = f.call(
        "strand_set",
        json!({ "ids": ["n2", "n5"], "props": { "colRoot": "#7a0c0c", "colTip": "#e03030" } }),
    );
    assert_eq!(
        answer["previous"]["n2"],
        json!({ "colRoot": root, "colTip": tip })
    );
    assert!(answer["previous"]["n5"]["colTip"].is_string());
    let answer = f.call(
        "strand_set",
        json!({ "ids": ["n2"], "props": { "colRoot": "#000000" } }),
    );
    assert_eq!(
        answer["previous"],
        json!({ "n2": { "colRoot": "#7a0c0c" } })
    );
    let answer = f.call("card_set", json!({ "ids": ["n1"], "props": { "rot": 0 } }));
    assert_eq!(answer["previous"]["n1"]["rot"], -90.0);
    let answer = f.call(
        "modifier_set",
        json!({ "ids": ["n3"], "props": { "strength": 0.25 } }),
    );
    assert!(answer["previous"]["n3"]["strength"].is_number());
}

/// `COL-7`: the colour by pigment through the tools: `strand_set` and `strand_add` take the
/// fields, values outside 0–1 are refused with the reason, the outline names the way the
/// colour is given with its values, and the presets know both ways.
#[test]
fn the_tools_know_the_colour_by_pigment() {
    let mut f = Fixture::sample();
    // The tool list explains the fields.
    let tools = f.request("tools/list", json!({}));
    let text = tools["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .find(|tool| tool["name"] == "strand_set")
        .map(|tool| tool.to_string())
        .unwrap();
    for word in [
        "colorMode",
        "melanin",
        "redness",
        "melaninVar",
        "dye",
        "tintRoot",
        "tintTip",
    ] {
        assert!(text.contains(word), "strand_set explains {word}");
    }

    let answer = f.call(
        "strand_set",
        json!({ "ids": ["n2"], "props": {
            "colorMode": "melanin", "melanin": 0.6, "redness": 0.8, "melaninVar": 0.2,
            "dye": "#ffe8d0",
        } }),
    );
    // What the strand held before, also where the project file does not store it.
    assert_eq!(
        answer["previous"]["n2"],
        json!({
            "colorMode": "colors", "melanin": 0.5, "redness": 0.2, "melaninVar": 0.2,
            "dye": "#ffffff",
        })
    );
    let strand = f.session.project().strand("n2").unwrap();
    assert_eq!(strand.color_mode, fhs_core::ColorMode::Melanin);
    assert_eq!((strand.melanin, strand.redness), (0.6, 0.8));

    // The outline: each strand with the values of its own way.
    let outline = f.call("get_state", json!({}));
    let strands = &outline["outline"]["materials"][0]["cards"][0]["strands"];
    assert_eq!(strands[0]["id"], "n2");
    assert_eq!(strands[0]["colorMode"], "melanin");
    assert_eq!(
        (
            &strands[0]["melanin"],
            &strands[0]["redness"],
            &strands[0]["melaninVar"]
        ),
        (&json!(0.6), &json!(0.8), &json!(0.2))
    );
    assert_eq!(
        (
            &strands[0]["dye"],
            &strands[0]["tintRoot"],
            &strands[0]["tintTip"]
        ),
        (&json!("#ffe8d0"), &json!("#ffffff"), &json!("#ffffff"))
    );
    assert!(strands[0].get("colRoot").is_none());
    assert!(strands[0]["modifiers"].is_array());
    assert_eq!(strands[1]["colorMode"], "colors");
    assert!(strands[1]["colRoot"].is_string() && strands[1].get("melanin").is_none());
    // The full project holds the fields under the names of the project file.
    let full = f.call("get_state", json!({ "format": "full" }));
    let text = full.to_string();
    assert!(text.contains("\"colorMode\":\"melanin\"") && text.contains("\"redness\":0.8"));

    // Outside the scale: an error that says which field and what range, and no change.
    let undo = f.session.editor.undo_len();
    for (key, value) in [
        ("melanin", json!(1.4)),
        ("redness", json!(-0.2)),
        ("melaninVar", json!(3)),
    ] {
        let message = f.call_err(
            "strand_set",
            json!({ "ids": ["n2"], "props": { key: value } }),
        );
        assert!(
            message.contains(&format!("\"{key}\" must be between 0 and 1")),
            "{key}: {message}"
        );
    }
    let message = f.call_err(
        "strand_set",
        json!({ "ids": ["n2"], "props": { "colorMode": "pigment" } }),
    );
    assert!(
        message.contains("colors") && message.contains("melanin"),
        "{message}"
    );
    let message = f.call_err(
        "strand_set",
        json!({ "ids": ["n2"], "props": { "tintTip": "light" } }),
    );
    assert!(
        message.contains("\"tintTip\" must be a colour"),
        "{message}"
    );
    assert_eq!(f.session.editor.undo_len(), undo);
    assert_eq!(f.session.project().strand("n2").unwrap().melanin, 0.6);

    // A new strand with a pigment.
    let answer = f.call(
        "strand_add",
        json!({ "parent": { "kind": "card", "id": "n1" }, "name": "Light", "props": {
            "colorMode": "melanin", "melanin": 0.2, "redness": 0.4, "tintTip": "#fff4e0",
        } }),
    );
    let id = answer["created"][0]["id"]
        .as_str()
        .expect("id of the strand")
        .to_owned();
    let made = f.session.project().strand(&id).unwrap();
    assert_eq!(
        (made.color_mode, made.melanin),
        (fhs_core::ColorMode::Melanin, 0.2)
    );
    assert_eq!(made.tint_tip, "#fff4e0");
    f.call_err(
        "strand_add",
        json!({ "parent": { "kind": "card", "id": "n1" }, "props": { "melanin": 2 } }),
    );

    // Presets: a pigment preset switches a strand of colours over, a preset of colours
    // switches back, and a saved preset holds the way of its strand.
    f.call(
        "preset_apply",
        json!({ "kind": "color", "name": "Copper", "targets": [{ "kind": "strand", "id": "n5" }] }),
    );
    let strand = f.session.project().strand("n5").unwrap();
    assert_eq!(
        (strand.color_mode, strand.melanin, strand.redness),
        (fhs_core::ColorMode::Melanin, 0.42, 1.0)
    );
    f.call(
        "preset_apply",
        json!({ "kind": "color", "name": "Blonde", "targets": [{ "kind": "strand", "id": "n5" }] }),
    );
    let strand = f.session.project().strand("n5").unwrap();
    assert_eq!(
        (strand.color_mode, strand.col_root.as_str(), strand.melanin),
        (fhs_core::ColorMode::Colors, "#8a6a3a", 0.42)
    );
    let answer = f.call(
        "preset_save",
        json!({ "kind": "color", "strand": "n2", "name": "My auburn" }),
    );
    assert_eq!(answer["builtin"], false);
    let list = f.call("preset_list", json!({}));
    let saved = list["colors"].as_array().unwrap().last().unwrap().clone();
    assert_eq!(saved["name"], "My auburn");
    assert_eq!(saved["values"]["colorMode"], "melanin");
    assert_eq!(
        (&saved["values"]["melanin"], &saved["values"]["dye"]),
        (&json!(0.6), &json!("#ffe8d0"))
    );
    assert!(saved["values"].get("colRoot").is_none());
    // "Update Preset" on a built-in pigment preset.
    f.call(
        "strand_set",
        json!({ "ids": ["n2"], "props": { "redness": 0.9 } }),
    );
    let answer = f.call(
        "preset_save",
        json!({ "kind": "color", "strand": "n2", "name": "Auburn", "overwrite": true }),
    );
    assert_eq!(
        (&answer["updated"], &answer["builtin"]),
        (&json!(true), &json!(true))
    );
    assert_eq!(f.session.presets.colors[12].v.redness, Some(0.9));

    // Copied settings bring the way and its values to another strand.
    f.call(
        "settings_copy",
        json!({ "from": { "kind": "strand", "id": "n2" }, "to": [{ "kind": "strand", "id": "n8" }] }),
    );
    let pasted = f.session.project().strand("n8").unwrap();
    assert_eq!(
        (
            pasted.color_mode,
            pasted.melanin,
            pasted.redness,
            pasted.dye.as_str()
        ),
        (fhs_core::ColorMode::Melanin, 0.6, 0.9, "#ffe8d0")
    );
}

/// Several views go to several files, a free camera is passed on as given, and hair
/// controls of the call do not reach the project: no undo step, nothing to save.
#[test]
fn render_3d_writes_files_and_leaves_the_project_alone() {
    let mut f = Fixture::sample();
    let before = f.session.project().clone();
    let revision = f.session.editor.revision();
    let file = tmp_dir("render3d").join("shot.png");
    let result = f.call_raw(
        "render_3d",
        json!({
            "views": ["front", { "view": "back", "name": "hinten", "distance": 0.5 },
                      { "eye": [0, 1.5, 3], "target": [0, 1.5, 0], "fov": 30 }],
            "path": slashes(&file),
            "width": 64, "height": 48, "aa": "off", "channel": "alpha",
            "background": "transparent", "light_yaw": 45, "meshes": ["HairCards"],
            "hair": { "unlit": true, "roughness": 0.2 },
        }),
    );
    assert_eq!(result["isError"], false, "{}", result_text(&result));
    // With a path the pictures are files, and the answer carries a preview of each. These
    // are small already (64 x 48), so they are their own previews.
    assert_eq!(result["content"].as_array().unwrap().len(), 4);
    let info: Value = serde_json::from_str(result_text(&result)).unwrap();
    assert!(info.get("note").is_none());
    assert_eq!(info["aa_pictures"], 1);
    assert_eq!(info["meshes"], json!(["HairCards"]));
    assert_eq!(info["background"], "transparent");
    let images = info["images"].as_array().unwrap();
    let dir = file.parent().unwrap();
    for (image, name) in images.iter().zip(["front", "hinten", "view3"]) {
        assert_eq!(image["name"], name);
        let written = dir.join(format!("shot_{name}.png"));
        // Compared as paths: the separators may be mixed on Windows.
        assert_eq!(
            std::path::Path::new(image["path"].as_str().unwrap()),
            written
        );
        assert_eq!(
            std::fs::read(&written).unwrap().len() as u64,
            image["bytes"].as_u64().unwrap()
        );
        assert_eq!(image["light_yaw"], 45.0);
        assert_eq!(image["inline"], "full");
        assert_eq!(
            (image["width"].as_u64(), image["height"].as_u64()),
            (Some(64), Some(48))
        );
    }
    assert!(!file.exists(), "several views: every file carries its view");
    assert_eq!(images[2]["camera"]["eye"], json!([0.0, 1.5, 3.0]));
    assert_eq!(images[2]["camera"]["target"], json!([0.0, 1.5, 0.0]));
    assert_eq!(images[2]["camera"]["fov"], 30.0);
    assert_eq!(images[2]["camera"]["distance"], 3.0);

    // The answer and the renderer got the controls of the call ...
    assert_eq!(info["hair"]["unlit"], true);
    assert_eq!(info["hair"]["roughness"], 0.2);
    let BackendCall::Render3d { request, hair, .. } = &f.backend.calls[0] else {
        panic!("expected a 3D picture: {:?}", f.backend.calls);
    };
    assert!(hair.unlit && hair.roughness == 0.2);
    assert_eq!(request.views.len(), 3);
    assert_eq!(
        request.meshes,
        Some(vec![fhs_mcp::MeshPart::whole("HairCards")])
    );
    // ... the project did not: nothing to undo, nothing to save.
    assert_eq!(*f.session.project(), before);
    assert_eq!(f.session.editor.revision(), revision);
    assert_eq!(f.session.editor.undo_len(), 0);
    assert_eq!(f.call("get_state", json!({}))["modified"], false);

    // The views `left` and `right` are gone (they showed the opposite side of the figure);
    // the error says which view to take.
    let error = f.call_err("render_3d", json!({ "view": "right" }));
    assert!(
        error.contains("\"view\" must be one of")
            && error.contains("\"figure_left\" for the picture \"right\" used to give"),
        "{error}"
    );

    // A picture of the default size next to a file: a preview in the answer, the file in
    // full; `inline` asks for the whole picture or for none.
    let large = dir.join("large.png");
    let result = f.call_raw(
        "render_3d",
        json!({ "path": slashes(&large), "view": "figure_left" }),
    );
    let content = result["content"].as_array().unwrap();
    assert_eq!(content.len(), 2);
    let preview = BASE64.decode(content[0]["data"].as_str().unwrap()).unwrap();
    let written = std::fs::read(&large).unwrap();
    assert!(preview.len() < written.len() / 3);
    let info: Value = serde_json::from_str(result_text(&result)).unwrap();
    assert_eq!(info["images"][0]["inline"], "preview");
    assert_eq!(info["images"][0]["inline_size"], json!([512, 320]));
    assert_eq!(
        info["images"][0]["bytes"].as_u64(),
        Some(written.len() as u64)
    );
    assert_eq!(
        info["note"],
        "The image in this answer is a preview of 512 x 320 px. The file has the full 1600 x \
         1000 px; pass inline \"full\" to get that in the answer."
    );
    let result = f.call_raw(
        "render_3d",
        json!({ "path": slashes(&large), "inline": "none" }),
    );
    assert_eq!(
        result["content"].as_array().unwrap().len(),
        1,
        "only the text"
    );
    let result = f.call_raw(
        "render_3d",
        json!({ "path": slashes(&large), "inline": "full" }),
    );
    let full = BASE64
        .decode(result["content"][0]["data"].as_str().unwrap())
        .unwrap();
    assert_eq!(full, written);
    let message = f.call_err("render_3d", json!({ "inline": "none" }));
    assert!(message.contains("would return nothing"), "{message}");

    // The sides of the figure by name, and a close-up that aims at one mesh.
    let info = f.call(
        "render_3d",
        json!({ "views": ["figure_left", "figure_right"], "focus": ["HairCards"],
                "distance": 0.6, "width": 64, "height": 64 }),
    );
    assert_eq!(images_of(&info)[0]["name"], "figure_left");
    let BackendCall::Render3d { request, .. } = f.backend.calls.last().unwrap() else {
        panic!("expected a 3D picture");
    };
    assert_eq!(
        request.focus,
        Some(vec![fhs_mcp::MeshPart {
            mesh: "HairCards".to_owned(),
            slot: None,
        }])
    );
    assert_eq!(
        request.views[1].camera,
        Camera3d::Direction {
            direction: ViewDirection::FigureRight,
            frame: true,
            orbit_yaw: 0.0,
            orbit_pitch: 0.0,
            distance: 0.6,
        }
    );
    let message = f.call_err("render_3d", json!({ "focus": ["Beard"] }));
    assert_eq!(
        message,
        "there is no mesh \"Beard\" (known: Head, HairCards)"
    );
    // One material slot of a mesh: a mesh often holds more than its name says.
    f.call(
        "render_3d",
        json!({ "focus": [{ "mesh": "HairCards", "slot": "M_Hair_Fringe" }], "width": 64, "height": 64 }),
    );
    let BackendCall::Render3d { request, .. } = f.backend.calls.last().unwrap() else {
        panic!("expected a 3D picture");
    };
    assert_eq!(
        request.focus.as_ref().unwrap()[0].slot.as_deref(),
        Some("M_Hair_Fringe")
    );
    let message = f.call_err(
        "render_3d",
        json!({ "focus": [{ "mesh": "HairCards", "slot": "M_Head" }] }),
    );
    assert_eq!(
        message,
        "the mesh \"HairCards\" has no material slot \"M_Head\" (its slots: M_Hair, \
         M_Hair_Fringe; see mesh_list)"
    );
    let message = f.call_err("render_3d", json!({ "focus": [{ "slot": "M_Hair" }] }));
    assert!(
        message.contains("an entry of \"focus\" must be a mesh name or"),
        "{message}"
    );
    // mesh_list says where each slot of a hair mesh lies.
    f.call(
        "mesh_shading_set",
        json!({ "meshes": ["HairCards"], "shading": "pbr_hair" }),
    );
    let list = f.call("mesh_list", json!({}));
    let slots = list["meshes"][1]["slots"].as_array().unwrap();
    assert_eq!(slots[1]["slot"], "M_Hair_Fringe");
    assert_eq!(slots[1]["bounds"][0].as_array().map(Vec::len), Some(3));
    assert_eq!(
        list["meshes"][0]["bounds"][1].as_array().map(Vec::len),
        Some(3)
    );

    // One picture with a path is written to exactly that file.
    let single = dir.join("one.png");
    let info = f.call(
        "render_3d",
        json!({ "view": "top", "path": slashes(&single), "width": 32, "height": 32 }),
    );
    assert_eq!(info["images"][0]["path"], slashes(&single));
    assert!(single.is_file());
}

/// A camera that cannot exist, a size that is none, a mesh that is not there and a project
/// without a mesh are answered with a message; nothing reaches the renderer and nothing
/// crashes.
#[test]
fn render_3d_refuses_what_it_cannot_render() {
    let mut f = Fixture::sample();
    for (arguments, part) in [
        (
            json!({ "eye": [1, 2, 3], "target": [1, 2, 3] }),
            "\"eye\" and \"target\" are the same point",
        ),
        (
            json!({ "eye": [1, 2, 3] }),
            "needs both \"eye\" and \"target\"",
        ),
        (
            json!({ "fov": 0 }),
            "\"fov\" must be between 1 and 150, found 0",
        ),
        (
            json!({ "fov": 180 }),
            "\"fov\" must be between 1 and 150, found 180",
        ),
        (
            json!({ "width": 0 }),
            "\"width\" must be between 16 and 4096, found 0",
        ),
        (
            json!({ "height": 0 }),
            "\"height\" must be between 16 and 4096, found 0",
        ),
        (json!({ "width": 1.5 }), "\"width\" must be a whole number"),
        (
            json!({ "view": "bottom" }),
            "\"view\" must be one of \"front\"",
        ),
        (
            json!({ "aa": "ultra" }),
            "\"aa\" must be one of \"off\", \"standard\", \"high\"",
        ),
        (
            json!({ "channel": "normal" }),
            "\"channel\" must be one of \"shaded\"",
        ),
        (
            json!({ "accumulate": 16 }),
            "unknown argument \"accumulate\"",
        ),
        (
            json!({ "views": [] }),
            "\"views\" must have at least 1 entries",
        ),
        (
            json!({ "views": ["front"], "eye": [0, 0, 1], "target": [0, 0, 0] }),
            "pass one of them",
        ),
        (json!({ "hair": { "gloss": 1 } }), "gloss"),
    ] {
        let message = f.call_err("render_3d", arguments.clone());
        assert!(message.contains(part), "{arguments}: {message}");
    }
    assert!(
        f.backend.calls.is_empty(),
        "wrong arguments never reach the backend"
    );

    // A mesh the scene does not have.
    let message = f.call_err("render_3d", json!({ "meshes": ["Beard"] }));
    assert_eq!(
        message,
        "there is no mesh \"Beard\" (known: Head, HairCards)"
    );

    // The renderer fails.
    f.backend.fail_with = Some("the GPU device was lost".to_owned());
    assert_eq!(
        f.call_err("render_3d", json!({})),
        "the GPU device was lost"
    );

    // A project that names no mesh.
    let mut empty = Fixture::empty();
    let message = empty.call_err("render_3d", json!({}));
    assert!(
        message.contains("The project names no mesh") && message.contains("mesh_import"),
        "{message}"
    );
    // After an import there is something to render.
    empty.call("mesh_import", json!({ "path": "head.fbx" }));
    let info = empty.call("render_3d", json!({ "width": 32, "height": 32 }));
    assert_eq!(info["mesh_file"], "head.fbx");
}

#[test]
fn bake_uses_project_settings_with_overrides() {
    let mut f = Fixture::sample();
    let before = f.session.project().clone();
    let summary = f.call("bake", json!({}));
    assert_eq!(
        (summary["width"].as_u64(), summary["height"].as_u64()),
        (Some(4096), Some(2048))
    );
    assert_eq!(summary["channels"].as_array().unwrap().len(), 9);
    assert_eq!(summary["channels"][6], "roottip");

    let summary = f.call(
        "bake",
        json!({ "res": 1024, "ss": 4, "pad": 2, "ch": { "ao": false, "id": false } }),
    );
    assert_eq!(
        (summary["width"].as_u64(), summary["height"].as_u64()),
        (Some(1024), Some(512))
    );
    assert_eq!(summary["channels"].as_array().unwrap().len(), 7);
    let BackendCall::Bake { settings, .. } = &f.backend.calls[1] else {
        panic!("expected a bake call, got {:?}", f.backend.calls[1]);
    };
    assert_eq!((settings.res, settings.ss, settings.pad), (1024, 4, 2));
    assert!(!settings.ch.ao && !settings.ch.id && settings.ch.albedo);
    assert_eq!(
        *f.session.project(),
        before,
        "overrides do not change the project"
    );
    assert_eq!(f.session.editor.undo_len(), 0);

    let message = f.call_err("bake", json!({ "ss": 3 }));
    assert!(
        message.contains("\"ss\" must be one of 1, 2, 4"),
        "{message}"
    );
    let message = f.call_err("bake", json!({ "out": "target/x" }));
    assert!(message.contains("unknown argument \"out\""), "{message}");
    let all_off: serde_json::Map<String, Value> = fhs_core::Channel::ALL
        .iter()
        .map(|c| (c.key().to_owned(), json!(false)))
        .collect();
    let message = f.call_err("bake", json!({ "ch": all_off }));
    assert!(message.contains("No channel is switched on"), "{message}");
    // Settings stored in the project are checked as well.
    f.call(
        "command",
        json!({ "command": { "cmd": "bake_set", "props": { "ss": 3 } } }),
    );
    let message = f.call_err("bake", json!({}));
    assert!(
        message.contains("supersampling must be 1, 2 or 4"),
        "{message}"
    );
    assert_eq!(f.backend.calls.len(), 2);
}

#[test]
fn export_lists_the_written_files() {
    let mut f = Fixture::sample();
    // The sample names the relative folder `export/`: it is resolved against the folder of
    // the project file, so nothing can land outside the project. (The mock writes nothing
    // unless it is told to.)
    let sample_export = sample_path().parent().unwrap().join("export");
    let path_of = |value: &Value| std::path::PathBuf::from(value.as_str().unwrap());
    let answer = f.call("export", json!({}));
    assert_eq!(path_of(&answer["folder"]), sample_export);
    let files = answer["files"].as_array().unwrap();
    assert_eq!(files.len(), 9);
    assert_eq!(
        path_of(&files[0]["path"]),
        sample_export.join("T_LongHair_A_ID_01_A.png")
    );
    assert_eq!(files[0]["channels"], json!(["albedo"]));
    assert_eq!(
        (files[0]["width"].as_u64(), files[0]["height"].as_u64()),
        (Some(4096), Some(2048))
    );
    assert_eq!(
        path_of(&files[8]["path"]),
        sample_export.join("T_LongHair_A_ID_01_AO.png")
    );

    // Overrides for one call; the mock writes real files when asked to.
    f.backend.write_files = true;
    let dir = tmp_dir("export");
    let answer = f.call(
        "export",
        json!({
            "out": slashes(&dir),
            "res": 512,
            "fmt": "tga",
            "pattern": "{project}_hair{suffix}",
            "suffix": { "albedo": "_Color" },
            "ch": { "normal": false },
        }),
    );
    let files = answer["files"].as_array().unwrap();
    assert_eq!(files.len(), 8);
    assert!(dir.join("LongHair_A_hair_ID_01_Color.tga").is_file());
    assert!(dir.join("LongHair_A_hair_ID_01_RT.tga").is_file());
    assert!(!dir.join("LongHair_A_hair_ID_01_N.tga").exists());
    let BackendCall::Export {
        settings,
        project_name,
        ..
    } = f.backend.calls.last().unwrap()
    else {
        panic!("expected an export call");
    };
    assert_eq!(project_name, "LongHair_A");
    assert_eq!((settings.res, settings.fmt), (512, BakeFormat::Tga));
    assert_eq!(
        f.session.project().bake.out,
        "export/",
        "the project keeps its settings"
    );

    let message = f.call_err("export", json!({ "fmt": "jpg" }));
    assert!(
        message.contains("\"fmt\" must be one of \"png\", \"tga\", \"exr\""),
        "{message}"
    );

    // A relative folder is meant relative to the project file.
    let project_dir = tmp_dir("export_relative");
    let project_file = project_dir.join("Fringe.fhs.json");
    f.call("project_save", json!({ "path": slashes(&project_file) }));
    let answer = f.call(
        "export",
        json!({ "out": "textures", "ch": { "normal": false } }),
    );
    assert_eq!(
        std::path::Path::new(answer["folder"].as_str().unwrap()),
        project_dir.join("textures")
    );
    assert!(project_dir
        .join("textures")
        .join("T_Fringe_ID_01_A.png")
        .is_file());

    // A new project has no output folder.
    let mut f = Fixture::empty();
    f.call("card_add", json!({}));
    let message = f.call_err("export", json!({}));
    assert!(message.contains("no output folder"), "{message}");
    // Without a project file a relative folder has nothing to count from: nothing is
    // written into the working directory.
    let message = f.call_err("export", json!({ "out": "textures" }));
    assert!(
        message.contains("relative") && message.contains("project_save"),
        "{message}"
    );
    assert!(!std::path::Path::new("textures").exists());
    // Without a project file an absolute folder is taken as it is.
    let dir = tmp_dir("export_untitled");
    let answer = f.call("export", json!({ "out": slashes(&dir) }));
    assert_eq!(
        std::path::PathBuf::from(answer["files"][0]["path"].as_str().unwrap()),
        dir.join("T_Untitled_ID_01_A.png")
    );
}

#[test]
fn without_a_renderer_the_gpu_tools_say_so() {
    let f = Fixture::sample();
    let (service, mut session) = (f.service, f.session);
    let mut backend = UnavailableBackend::new("this build has no renderer yet");
    for (tool, arguments, what) in [
        ("render_preview", json!({}), "Rendering a preview"),
        ("render_3d", json!({}), "Rendering the 3D viewport"),
        ("bake", json!({}), "Baking"),
        ("export", json!({}), "Exporting textures"),
        (
            "mesh_import",
            json!({ "path": "a.fbx" }),
            "Importing meshes",
        ),
        ("mesh_list", json!({}), "The mesh list"),
        ("mesh_uvs", json!({ "mesh": "Head" }), "Reading mesh UVs"),
    ] {
        let answer = common::request(
            &service,
            &mut session,
            &mut backend,
            "tools/call",
            json!({ "name": tool, "arguments": arguments }),
        );
        let result = &answer["result"];
        assert_eq!(result["isError"], true, "{tool}");
        assert_eq!(
            result_text(result),
            format!("{what} is not available: this build has no renderer yet")
        );
    }
    // A failed import does not touch the project.
    assert_eq!(session.project().scene.mesh_file, "HeadHair.glb");
    assert_eq!(session.editor.undo_len(), 0);
    // Everything else works without a renderer.
    let answer = common::request(
        &service,
        &mut session,
        &mut backend,
        "tools/call",
        json!({ "name": "card_add", "arguments": {} }),
    );
    assert_eq!(answer["result"]["isError"], false);
}

// ------------------------------------------------------------------ general command

#[test]
fn command_runs_any_core_command() {
    let mut f = Fixture::sample();
    f.call(
        "command",
        json!({ "command": { "cmd": "rename", "kind": "card", "id": "n1", "name": "Base" } }),
    );
    assert_eq!(f.session.project().card("n1").unwrap().name, "Base");

    let answer = f.call(
        "command",
        json!({ "command": { "cmd": "duplicate", "kind": "strand", "ids": ["n2"] } }),
    );
    assert_eq!(answer["created"][0]["kind"], "strand");
    assert_eq!(answer["created"][0]["name"], "Base Dense copy");
    assert_eq!(
        answer["created"][0]["modifiers"].as_array().unwrap().len(),
        2
    );

    // Several commands are one undo step …
    let steps = f.session.editor.undo_len();
    let answer = f.call(
        "command",
        json!({ "commands": [
            { "cmd": "card_add", "name": "Batch" },
            { "cmd": "strand_set", "ids": ["n2"], "props": { "count": 11 } },
            { "cmd": "show_all" },
        ] }),
    );
    assert_eq!(answer["changed"], true);
    assert_eq!(answer["created"][0]["name"], "Batch");
    assert_eq!(f.session.editor.undo_len(), steps + 1);
    f.call("undo", json!({}));
    assert_eq!(f.session.project().strand("n2").unwrap().count, 260);
    assert!(f.session.project().materials[0]
        .cards
        .iter()
        .all(|c| c.name != "Batch"));
    f.call("redo", json!({}));

    // … and succeed or fail together.
    let before = f.session.project().clone();
    let steps = f.session.editor.undo_len();
    let message = f.call_err(
        "command",
        json!({ "commands": [
            { "cmd": "strand_set", "ids": ["n2"], "props": { "count": 5 } },
            { "cmd": "card_set", "ids": ["n404"], "props": { "w": 1 } },
        ] }),
    );
    assert_eq!(
        message,
        "Command 2 of 2 failed: card \"n404\" does not exist. Nothing was changed."
    );
    assert_eq!(*f.session.project(), before);
    assert_eq!(f.session.editor.undo_len(), steps);
    assert!(!f.session.editor.in_gesture());

    // Unreadable commands name what is wrong; nothing is applied.
    let message = f.call_err("command", json!({ "command": { "cmd": "explode" } }));
    assert!(
        message.contains("unknown variant `explode`") && message.contains("`card_rotate`"),
        "{message}"
    );
    let message = f.call_err(
        "command",
        json!({ "command": { "cmd": "rename", "kind": "card" } }),
    );
    assert!(message.contains("missing field `id`"), "{message}");
    let message = f.call_err(
        "command",
        json!({ "commands": [{ "cmd": "show_all" }, { "cmd": "card_rotate", "ids": ["n1"] }] }),
    );
    assert!(
        message.contains("command 2: missing field `degrees`"),
        "{message}"
    );
    let message = f.call_err("command", json!({}));
    assert!(message.contains("either \"command\""), "{message}");
    let message = f.call_err(
        "command",
        json!({ "command": { "cmd": "show_all" }, "commands": [{ "cmd": "show_all" }] }),
    );
    assert!(message.contains("either \"command\""), "{message}");
    assert_eq!(*f.session.project(), before);
}

// ------------------------------------------------------------------ settings (OBJ-12)

/// `settings_copy` carries the settings of one entry to others of the same type: one undo
/// step, the targets keep name, place and children.
#[test]
fn settings_copy_goes_from_one_entry_to_others_of_its_type() {
    let mut f = Fixture::sample();
    let before = f.session.project().strand("n8").unwrap().clone();
    let answer = f.call(
        "settings_copy",
        json!({
            "from": { "kind": "strand", "id": "n5" },
            "to": [
                { "kind": "strand", "id": "n8" },
                { "kind": "strand", "id": "n23" },
            ],
        }),
    );
    assert_eq!(answer["changed"], true);
    assert_eq!(answer["applied"], 2);
    assert!(answer.get("skipped").is_none());
    assert_eq!(answer["settings"]["of"], "strand");
    assert_eq!(answer["settings"]["values"]["count"], 36);
    assert_eq!(answer["settings"]["values"]["colTip"], "#e2c08c");
    assert!(
        answer["settings"]["values"].get("pos").is_none(),
        "the placement is no setting"
    );
    let project = f.session.project();
    let strand = project.strand("n8").unwrap();
    assert_eq!((strand.count, strand.seed), (36, 9));
    assert_eq!(strand.col_tip, "#e2c08c");
    assert_eq!(
        (strand.name.as_str(), strand.spread, strand.mods.len()),
        (before.name.as_str(), before.spread, before.mods.len())
    );
    // The strand on the custom spline took them too and stays where it is.
    let on_spline = project.strand("n23").unwrap();
    assert_eq!((on_spline.count, on_spline.spread), (36, 0.2));
    assert_eq!(project.spline_of_strand("n23").unwrap().id, "n22");

    // One undo step for both.
    let undone = f.call("undo", json!({}));
    assert_eq!(undone["steps"], 1);
    assert_eq!(f.session.project().strand("n8").unwrap().count, 190);
    assert_eq!(f.session.project().strand("n23").unwrap().count, 40);
    assert_eq!(undone["can_undo"], false);
}

#[test]
fn settings_copy_keeps_to_the_type() {
    let mut f = Fixture::sample();
    // Wave n6 to the waves n17 and n32; the frizz n31 is skipped and reported.
    let answer = f.call(
        "settings_copy",
        json!({
            "from": { "kind": "modifier", "id": "n6" },
            "to": [
                { "kind": "modifier", "id": "n17" },
                { "kind": "modifier", "id": "n31" },
                { "kind": "modifier", "id": "n32" },
            ],
        }),
    );
    assert_eq!(answer["applied"], 2);
    assert_eq!(
        answer["skipped"],
        json!([{ "kind": "modifier", "id": "n31" }])
    );
    assert_eq!(
        answer["settings"],
        json!({
            "of": "modifier",
            "type": "wave",
            "values": {
                "amp": 0.025, "freq": 2.2, "phase": 0.0, "phaseRand": 1.0,
                "ampRand": 0.5, "freqRand": 0.0, "pos": 0.5, "range": 2.0, "per": 0.0,
                // The mask of the modifier goes with its settings.
                "maskLeft": 0.0, "maskRight": 1.0, "curveLeft": 1.0, "curveRight": 1.0,
                "curvePts": [],
            },
        })
    );
    let project = f.session.project();
    assert_eq!(project.modifier("n17").unwrap().kind.get("freq"), Some(2.2));
    assert_eq!(
        project.modifier("n32").unwrap().kind.get("amp"),
        Some(0.025)
    );
    assert_eq!(project.modifier("n31").unwrap().kind.get("amp"), Some(0.07));

    // Nothing fits: the call fails, says why, and changes nothing.
    let revision = f.session.editor.revision();
    let message = f.call_err(
        "settings_copy",
        json!({
            "from": { "kind": "strand", "id": "n2" },
            "to": [{ "kind": "modifier", "id": "n6" }],
        }),
    );
    assert_eq!(
        message,
        "The settings come from a strand; the target is not a strand."
    );
    let message = f.call_err(
        "settings_copy",
        json!({
            "from": { "kind": "modifier", "id": "n13" },
            "to": [{ "kind": "modifier", "id": "n6" }, { "kind": "card", "id": "n1" }],
        }),
    );
    assert_eq!(
        message,
        "The settings come from a modifier \"flyaway\"; none of the 2 targets is a modifier \"flyaway\"."
    );
    assert_eq!(f.session.editor.revision(), revision);

    // Entries that do not exist, and arguments that are no entries.
    let message = f.call_err(
        "settings_copy",
        json!({ "from": { "kind": "strand", "id": "nope" }, "to": [{ "kind": "strand", "id": "n2" }] }),
    );
    assert_eq!(message, "strand \"nope\" does not exist");
    let message = f.call_err(
        "settings_copy",
        json!({ "from": { "kind": "strand", "id": "n2" }, "to": [{ "kind": "strand", "id": "nope" }] }),
    );
    assert_eq!(message, "strand \"nope\" does not exist");
    let message = f.call_err(
        "settings_copy",
        json!({ "from": { "kind": "mesh", "id": "n2" }, "to": [{ "kind": "strand", "id": "n5" }] }),
    );
    assert!(message.contains("from"), "{message}");
    f.call_err(
        "settings_copy",
        json!({ "from": { "kind": "strand", "id": "n2" }, "to": [] }),
    );
    f.call_err(
        "settings_copy",
        json!({ "from": { "kind": "strand", "id": "n2" } }),
    );
    assert_eq!(f.session.editor.revision(), revision);
}

#[test]
fn settings_copy_covers_cards_splines_and_material_ids() {
    let mut f = Fixture::sample();
    // Card n19 (0.25 × 0.6, 0°) to n1: size and rotation, not the position.
    let answer = f.call(
        "settings_copy",
        json!({ "from": { "kind": "card", "id": "n19" }, "to": [{ "kind": "card", "id": "n1" }] }),
    );
    assert_eq!(
        answer["settings"]["values"],
        json!({ "w": 0.25, "h": 0.6, "rot": 0.0, "mirror": false })
    );
    let card = f.session.project().card("n1").unwrap();
    assert_eq!((card.w, card.h, card.rot), (0.25, 0.6, 0.0));
    assert_eq!((card.cx, card.cy), (0.75, 0.125));

    // A custom spline hands on its points.
    let added = f.call("spline_add", json!({ "card": "n25" }));
    let other = added["created"][0]["id"].as_str().unwrap().to_owned();
    f.call(
        "settings_copy",
        json!({ "from": { "kind": "spline", "id": "n22" }, "to": [{ "kind": "spline", "id": other }] }),
    );
    let project = f.session.project();
    assert_eq!(
        project.spline(&other).unwrap().pts,
        project.spline("n22").unwrap().pts
    );

    // A material ID hands on its layout, by id or by name.
    let added = f.call(
        "material_add",
        json!({ "name": "Fringe", "ratio": 4, "orient": "v" }),
    );
    let second = added["materials"][0]["id"].as_str().unwrap().to_owned();
    let answer = f.call(
        "settings_copy",
        json!({ "from": { "kind": "material", "id": "Fringe" }, "to": [{ "kind": "material", "id": "m1" }] }),
    );
    assert_eq!(answer["applied"], 1);
    assert_eq!(
        answer["settings"],
        json!({ "of": "material", "values": { "ratio": 4.0, "orient": "v" } })
    );
    assert_eq!(f.session.project().materials[0].size(), [1.0, 4.0]);
    assert_eq!(f.session.project().materials[0].name, "ID_01");
    let message = f.call_err(
        "settings_copy",
        json!({ "from": { "kind": "strand", "id": "n2" }, "to": [{ "kind": "material", "id": second }] }),
    );
    assert_eq!(
        message,
        "The settings come from a strand and cannot be pasted to a material ID."
    );
    let message = f.call_err(
        "settings_copy",
        json!({ "from": { "kind": "material", "id": "Nope" }, "to": [{ "kind": "material", "id": "m1" }] }),
    );
    assert_eq!(message, "material ID \"Nope\" does not exist");
}

/// The core command takes values of the caller's own through the tool `command`.
#[test]
fn settings_paste_runs_through_the_command_tool() {
    let mut f = Fixture::sample();
    let answer = f.call(
        "command",
        json!({ "command": {
            "cmd": "settings_paste",
            "settings": { "of": "modifier", "type": "wave", "values": { "amp": 0.2, "freq": 4 } },
            "targets": [{ "kind": "modifier", "id": "n6" }, { "kind": "modifier", "id": "n17" }],
        }}),
    );
    assert_eq!(answer["changed"], true);
    for id in ["n6", "n17"] {
        let kind = &f.session.project().modifier(id).unwrap().kind;
        assert_eq!(
            (kind.get("amp"), kind.get("freq")),
            (Some(0.2), Some(4.0)),
            "{id}"
        );
    }
    assert_eq!(
        f.session
            .project()
            .modifier("n17")
            .unwrap()
            .kind
            .get("phaseRand"),
        Some(1.0),
        "a value that is not named stays"
    );
    let message = f.call_err(
        "command",
        json!({ "command": {
            "cmd": "settings_paste",
            "settings": { "of": "strand", "values": { "pos": 0.1 } },
            "targets": [{ "kind": "strand", "id": "n2" }],
        }}),
    );
    assert!(
        message.contains("The settings of a strand have no field \"pos\""),
        "{message}"
    );
}
