//! What the tools do. The arguments have passed the top-level check in `tools::validate`.

use std::path::{Path, PathBuf};

use fhs_core::commands::{self, Props, BAKE_PROPS};
use fhs_core::snap::island_frame;
use fhs_core::{
    ColorMode, Command, Material, NodeKind, NodeRef, Outcome, Project, Quality, Settings, Strand,
};
use serde_json::{json, Map, Value};

use super::inline::{inline_arg, inline_image, preview_note};
use super::{ToolError, ToolOutput, DEFAULT_PREVIEW_SIZE};
use crate::backend::{
    display_channel_name, parse_display_channel, parse_quality, quality_name, Backend,
    PreviewRequest,
};
use crate::session::Session;

type Args = Map<String, Value>;
type ToolResult = Result<ToolOutput, ToolError>;

pub(crate) fn run(
    name: &str,
    args: &Args,
    session: &mut Session,
    backend: &mut dyn Backend,
) -> ToolResult {
    match name {
        "project_new" => project_new(args, session),
        "project_open" => project_open(args, session, backend),
        "project_save" => project_save(args, session),
        "get_state" => get_state(args, session, backend),
        // These answer with the values they replaced, so that "before" is known.
        "card_set" | "strand_set" | "modifier_set" => {
            let command = command_from(name, args)?;
            let previous = previous_values(session.editor.project(), name, args);
            let mut data = apply(session, &command)?;
            if let Some(previous) = previous {
                data["previous"] = previous;
            }
            Ok(ToolOutput::new(data))
        }
        // The arguments of these tools are the fields of the core command of the same name.
        "card_mirror" | "spline_add" | "spline_set_points" | "strand_add" | "modifier_add"
        | "modifier_move" | "set_visible" | "hair_set" | "material_set" | "material_move"
        | "card_move" => {
            let command = command_from(name, args)?;
            apply(session, &command).map(ToolOutput::new)
        }
        // The same, on the active material ID unless the call names another (`MAT-9`).
        "document_set" | "card_add" => {
            let command = command_from(name, &with_active_material(args, session))?;
            apply(session, &command).map(ToolOutput::new)
        }
        "material_list" => material_list(session, backend),
        "material_add" => material_add(args, session),
        "material_delete" => material_delete(args, session),
        "material_duplicate" => material_duplicate(args, session),
        "material_select" => material_select(args, session),
        "slot_assign" => slot_assign(args, session, backend),
        "card_delete" => delete(NodeKind::Card, args, session),
        "spline_delete" => delete(NodeKind::Spline, args, session),
        "strand_delete" => delete(NodeKind::Strand, args, session),
        "modifier_delete" => delete(NodeKind::Modifier, args, session),
        "preset_list" => Ok(preset_list(session)),
        "preset_apply" => preset_apply(args, session),
        "preset_save" => preset_save(args, session),
        "settings_copy" => settings_copy(args, session),
        "undo" => Ok(step_history(args, session, true)),
        "redo" => Ok(step_history(args, session, false)),
        "mesh_import" => mesh_import(args, session, backend),
        "mesh_list" => mesh_list(session, backend),
        "mesh_shading_set" => mesh_shading_set(args, session, backend),
        "mesh_uvs" => mesh_uvs(args, session, backend),
        "render_preview" => render_preview(args, session, backend),
        "render_3d" => super::render3d::render_3d(args, session, backend),
        "bake" => bake(args, session, backend),
        "export" => export(args, session, backend),
        "command" => command(args, session),
        other => Err(invalid(format!("Unknown tool: {other}"))),
    }
}

fn invalid(message: impl Into<String>) -> ToolError {
    ToolError::InvalidArguments(message.into())
}

fn str_arg<'a>(args: &'a Args, key: &str) -> Result<&'a str, ToolError> {
    args.get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| invalid(format!("missing argument \"{key}\"")))
}

fn opt_str<'a>(args: &'a Args, key: &str) -> Option<&'a str> {
    args.get(key).and_then(Value::as_str)
}

fn flag(args: &Args, key: &str) -> bool {
    args.get(key).and_then(Value::as_bool).unwrap_or(false)
}

/// A whole number argument; the schema check has made sure it has no fraction.
fn opt_u32(args: &Args, key: &str) -> Option<u32> {
    let number = args.get(key)?.as_f64()?;
    Some(number.clamp(0.0, f64::from(u32::MAX)) as u32)
}

/// The arguments with the given names, as properties for a core command.
fn pick(args: &Args, keys: &[&str]) -> Props {
    args.iter()
        .filter(|(key, _)| keys.contains(&key.as_str()))
        .map(|(key, value)| (key.clone(), value.clone()))
        .collect()
}

/// A path as JSON text. Paths that are not valid Unicode are written with replacement
/// characters instead of failing.
fn lossy(path: Option<&Path>) -> Option<String> {
    path.map(|p| p.to_string_lossy().into_owned())
}

/// Index of the material ID a call works on: the one it names (`material`: id or name),
/// otherwise the active one of the session, which is the first unless something selected
/// another.
fn material_arg(args: &Args, session: &Session) -> Result<usize, ToolError> {
    match opt_str(args, "material") {
        Some(key) => session
            .editor
            .project()
            .material_by_id_or_name(key)
            .ok_or_else(|| commands::CommandError::NoMaterial(key.to_owned()).into()),
        None => Ok(session.active_material_index()),
    }
}

/// The arguments with `material` filled in from the active material ID, for the core
/// commands that would otherwise take the first one.
fn with_active_material(args: &Args, session: &Session) -> Args {
    let mut args = args.clone();
    if !args.contains_key("material") {
        let index = session.active_material_index();
        if index != 0 {
            let id = session.editor.project().materials[index].id.clone();
            args.insert("material".to_owned(), Value::String(id));
        }
    }
    args
}

/// The material IDs a bake or export covers: the one the call names (ticked or not),
/// otherwise those that are ticked for the bake (`Material::bake`, `MAT-7`).
fn materials_arg(args: &Args, session: &Session) -> Result<Vec<usize>, ToolError> {
    if opt_str(args, "material").is_some() {
        return Ok(vec![material_arg(args, session)?]);
    }
    let ticked = session.editor.project().baked_materials();
    if ticked.is_empty() {
        return Err(ToolError::Refused(NOTHING_TICKED.to_owned()));
    }
    Ok(ticked)
}

/// A bake or export that names no material ID finds none ticked.
const NOTHING_TICKED: &str = "No material ID is ticked for the bake. Name one with material, \
     or tick one with material_set and props {\"bake\": true} (material_list shows the ticks).";

fn kind_name(kind: NodeKind) -> &'static str {
    match kind {
        NodeKind::Card => "card",
        NodeKind::Strand => "strand",
        NodeKind::Spline => "spline",
        NodeKind::Modifier => "modifier",
    }
}

/// Builds the core command `cmd` from tool arguments.
fn command_from(cmd: &str, args: &Args) -> Result<Command, ToolError> {
    let mut object = args.clone();
    object.insert("cmd".to_owned(), Value::String(cmd.to_owned()));
    parse_command(Value::Object(object))
}

fn parse_command(value: Value) -> Result<Command, ToolError> {
    read_command(value).map_err(invalid)
}

/// Reads a core command; the error is serde's message (it names the missing field or lists
/// the known commands).
fn read_command(value: Value) -> Result<Command, String> {
    serde_json::from_value(value).map_err(|e| e.to_string())
}

/// Applies a command as one undo step and describes what it did.
fn apply(session: &mut Session, command: &Command) -> Result<Value, ToolError> {
    let revision = session.editor.revision();
    let outcome = session.editor.apply(command)?;
    Ok(outcome_json(session, &[outcome], revision))
}

fn outcome_json(session: &mut Session, outcomes: &[Outcome], revision_before: u64) -> Value {
    if let Some(selection) = outcomes.iter().rev().find_map(|o| o.selection.clone()) {
        session.selection_hint = Some(selection);
    }
    let editor = &session.editor;
    let mut data = json!({
        "changed": editor.revision() != revision_before,
        "revision": editor.revision(),
        "can_undo": editor.can_undo(),
    });
    let created: Vec<Value> = outcomes
        .iter()
        .flat_map(|o| &o.created)
        .map(|node| describe_node(editor.project(), node))
        .collect();
    if !created.is_empty() {
        data["created"] = Value::Array(created);
    }
    let materials: Vec<Value> = outcomes
        .iter()
        .flat_map(|o| &o.materials)
        .filter_map(|id| editor.project().material(id))
        .map(material_json)
        .collect();
    if !materials.is_empty() {
        data["materials"] = Value::Array(materials);
    }
    data
}

/// A material ID without its cards: id, name, layout and size.
fn material_json(material: &Material) -> Value {
    json!({
        "id": material.id,
        "name": material.name,
        "ratio": material.ratio,
        "orient": material.orient,
        "size": material.size(),
        "cards": material.cards.len(),
        "bake": material.bake,
    })
}

/// Id of the material ID an entry lies in.
fn material_id_of(project: &Project, node: &NodeRef) -> Option<String> {
    project
        .material_of(node)
        .map(|index| project.materials[index].id.clone())
}

fn ids_of<'a>(strands: impl IntoIterator<Item = &'a Strand>) -> Vec<&'a str> {
    strands.into_iter().map(|s| s.id.as_str()).collect()
}

/// A new entry with the ids an agent needs next: the strand that came with a card, the
/// modifiers that came with a preset, the place an entry went to.
fn describe_node(project: &Project, node: &NodeRef) -> Value {
    let described = match node.kind {
        NodeKind::Card => project.card(&node.id).map(|card| {
            json!({
                "kind": "card",
                "id": card.id,
                "name": card.name,
                "material": material_id_of(project, node),
                "strands": ids_of(&card.strands),
                "splines": card.splines.iter().map(|s| s.id.as_str()).collect::<Vec<_>>(),
            })
        }),
        NodeKind::Spline => project.card_of(node).and_then(|card| {
            let spline = card.splines.iter().find(|s| s.id == node.id)?;
            Some(json!({
                "kind": "spline",
                "id": spline.id,
                "name": spline.name,
                "card": card.id,
                "points": spline.pts.len(),
                "strands": ids_of(&spline.strands),
            }))
        }),
        NodeKind::Strand => project.card_of(node).and_then(|card| {
            let strand = card.all_strands().find(|s| s.id == node.id)?;
            let on_spline = card
                .splines
                .iter()
                .find(|spline| spline.strands.iter().any(|s| s.id == node.id));
            let parent = match on_spline {
                Some(spline) => json!({ "kind": "spline", "id": spline.id }),
                None => json!({ "kind": "card", "id": card.id }),
            };
            Some(json!({
                "kind": "strand",
                "id": strand.id,
                "name": strand.name,
                "card": card.id,
                "parent": parent,
                "modifiers": strand.mods.iter().map(modifier_json).collect::<Vec<_>>(),
            }))
        }),
        NodeKind::Modifier => project.card_of(node).and_then(|card| {
            let (strand, index) = card.all_strands().find_map(|strand| {
                let index = strand.mods.iter().position(|m| m.id == node.id)?;
                Some((strand, index))
            })?;
            let modifier = &strand.mods[index];
            Some(json!({
                "kind": "modifier",
                "id": modifier.id,
                "type": modifier.kind.tag(),
                "strand": strand.id,
                "index": index,
            }))
        }),
    };
    // An entry that a later command of the same call removed again.
    described.unwrap_or_else(|| json!({ "kind": kind_name(node.kind), "id": node.id }))
}

fn modifier_json(modifier: &fhs_core::Modifier) -> Value {
    json!({ "id": modifier.id, "type": modifier.kind.tag(), "visible": modifier.visible })
}

/// What the entries a `*_set` call names hold now, for the properties the call sets:
/// `{"n2": {"colRoot": "#2b1a10"}}`. Read before the change, it is the "before" of a
/// before/after. Properties an entry does not store under that name are left out.
fn previous_values(project: &Project, tool: &str, args: &Args) -> Option<Value> {
    let ids = args.get("ids")?.as_array()?;
    let props = args.get("props")?.as_object()?;
    let mut all = Map::new();
    for id in ids.iter().filter_map(Value::as_str) {
        let entry = match tool {
            "card_set" => project.card(id).map(serde_json::to_value),
            // The full form: the project file leaves out pigment fields at their
            // starting values, but they are what the strand held all the same.
            "strand_set" => project.strand(id).map(|strand| Ok(strand.to_full_value())),
            _ => project.modifier(id).map(serde_json::to_value),
        }?
        .ok()?;
        let held: Map<String, Value> = props
            .keys()
            .filter_map(|key| entry.get(key).map(|value| (key.clone(), value.clone())))
            .collect();
        all.insert(id.to_owned(), Value::Object(held));
    }
    Some(Value::Object(all))
}

/// A strand in the outline: with the colour values of the way its colour is given (`COL-7`),
/// so that a reader sees what it shows without the values the other way keeps.
fn strand_outline(strand: &Strand) -> Value {
    let mut entry = json!({
        "id": strand.id,
        "name": strand.name,
        "visible": strand.visible,
        "lock": strand.lock,
        "count": strand.count,
        "colorMode": strand.color_mode.key(),
    });
    let colour = match strand.color_mode {
        ColorMode::Colors => json!({
            "colRoot": strand.col_root,
            "colTip": strand.col_tip,
        }),
        ColorMode::Melanin => json!({
            "melanin": strand.melanin,
            "redness": strand.redness,
            "dye": strand.dye,
            "tintRoot": strand.tint_root,
            "tintTip": strand.tint_tip,
            "melaninVar": strand.melanin_var,
            "saturation": strand.saturation,
        }),
    };
    if let (Value::Object(entry), Value::Object(colour)) = (&mut entry, colour) {
        entry.extend(colour);
        entry.insert(
            "modifiers".to_owned(),
            strand.mods.iter().map(modifier_json).collect(),
        );
    }
    entry
}

/// The cards of one material ID with ids and names, without the parameters.
fn cards_outline(material: &Material) -> Vec<Value> {
    material
        .cards
        .iter()
        .map(|card| {
            let splines: Vec<Value> = card
                .splines
                .iter()
                .map(|spline| {
                    json!({
                        "id": spline.id,
                        "name": spline.name,
                        "visible": spline.visible,
                        "points": spline.pts.len(),
                        "strands": spline.strands.iter().map(strand_outline).collect::<Vec<_>>(),
                    })
                })
                .collect();
            json!({
                "id": card.id,
                "name": card.name,
                "visible": card.visible,
                "cx": card.cx,
                "cy": card.cy,
                "w": card.w,
                "h": card.h,
                "rot": card.rot,
                "mirror": card.mirror,
                "strands": card.strands.iter().map(strand_outline).collect::<Vec<_>>(),
                "splines": splines,
            })
        })
        .collect()
}

/// The tree of the project with ids and names, without the parameters.
///
/// `materials` lists every material ID with its layout and its cards; `active` marks the one
/// the tools work in. `doc_size` is the size of that one. The cards are listed once, under
/// their material ID (earlier those of the active one stood a second time at the top,
/// which read like more cards).
fn outline(session: &Session) -> Value {
    let project = session.editor.project();
    let active = session.active_material_index();
    let materials: Vec<Value> = project
        .materials
        .iter()
        .enumerate()
        .map(|(index, material)| {
            json!({
                "id": material.id,
                "name": material.name,
                "ratio": material.ratio,
                "orient": material.orient,
                "size": material.size(),
                "active": index == active,
                "cards": cards_outline(material),
            })
        })
        .collect();
    let current = &project.materials[active];
    // The layout of the active material ID next to the grid, where it was before version 5.
    let mut doc = json!(project.doc);
    doc["ratio"] = json!(current.ratio);
    doc["orient"] = json!(current.orient);
    json!({
        "doc": doc,
        "active_material": current.id,
        "doc_size": current.size(),
        "mesh_file": project.scene.mesh_file,
        // Environment, shading group per mesh, material ID per slot and hair shader controls
        // (`3D-3`, `3D-6`, `MAT-5`).
        "scene": project.scene,
        "materials": materials,
    })
}

/// File, name and history state of the session.
fn session_state(session: &Session) -> Value {
    let editor = &session.editor;
    json!({
        "path": lossy(session.path.as_deref()),
        "name": session.project_name(),
        "modified": editor.is_modified(),
        "revision": editor.revision(),
        "can_undo": editor.can_undo(),
        "can_redo": editor.can_redo(),
        "materials": editor.project().materials.len(),
        "cards": editor.project().card_count(),
        "strands": editor.project().strand_count(),
    })
}

fn refuse_unsaved(args: &Args, session: &Session) -> Result<(), ToolError> {
    if session.editor.is_modified() && !flag(args, "discard_changes") {
        return Err(ToolError::Refused(
            "The current project has unsaved changes. Save it with project_save first, or \
             pass discard_changes: true to drop them."
                .to_owned(),
        ));
    }
    Ok(())
}

fn project_new(args: &Args, session: &mut Session) -> ToolResult {
    refuse_unsaved(args, session)?;
    let mut project = Project::new_empty();
    let props = pick(args, &["ratio", "orient"]);
    if !props.is_empty() {
        commands::apply(
            &mut project,
            &Command::DocumentSet {
                props,
                material: None,
            },
        )?;
    }
    session.editor.replace_project(project);
    session.path = None;
    session.active_material = None;
    session.selection_hint = Some(Vec::new());
    Ok(ToolOutput::new(session_state(session)))
}

fn project_open(args: &Args, session: &mut Session, backend: &mut dyn Backend) -> ToolResult {
    let path = PathBuf::from(str_arg(args, "path")?);
    refuse_unsaved(args, session)?;
    let (project, info) = Project::load_with_info(&path)?;
    session.editor.replace_project(project);
    session.path = Some(path);
    session.active_material = None;
    session.selection_hint = Some(Vec::new());
    // Without a window the mesh the project names becomes the scene, as in the window.
    let opened = backend.project_opened(session.editor.project(), session.path.as_deref());
    let mut data = session_state(session);
    // What the project brings for the 3D viewport, so that nobody has to infer it.
    data["mesh_file"] = json!(session.editor.project().scene.mesh_file);
    if let Some(meshes) = opened.meshes {
        data["meshes"] = json!(meshes);
    }
    if let Some(note) = opened.note {
        data["mesh_note"] = json!(note);
    }
    data["migrated"] = json!(info.migrated);
    if info.newer_format {
        data["warning"] = json!(
            "The file comes from a newer version of FastHairStrand. Unknown fields are kept \
             but not interpreted."
        );
    }
    Ok(ToolOutput::new(data))
}

fn project_save(args: &Args, session: &mut Session) -> ToolResult {
    let path = match (opt_str(args, "path"), &session.path) {
        (Some(path), _) => PathBuf::from(path),
        (None, Some(path)) => path.clone(),
        (None, None) => {
            return Err(ToolError::Refused(
                "The project has no file yet. Pass path, e.g. \"D:/Hair/LongHair_A.fhs.json\"."
                    .to_owned(),
            ))
        }
    };
    session.editor.project().save(&path)?;
    session.path = Some(path);
    session.editor.mark_saved();
    Ok(ToolOutput::new(session_state(session)))
}

fn get_state(args: &Args, session: &Session, backend: &mut dyn Backend) -> ToolResult {
    let mut data = session_state(session);
    let project = session.editor.project();
    match opt_str(args, "format") {
        Some("full") => data["project"] = project.to_json_value(),
        _ => {
            let mut outline = outline(session);
            // With a scene every card says which hair meshes use it.
            let meshes = backend.meshes().unwrap_or_default();
            if let Some(on_slots) = cards_on_slots(project, &meshes, backend) {
                for (index, material) in project.materials.iter().enumerate() {
                    for (at, card) in material.cards.iter().enumerate() {
                        outline["materials"][index]["cards"][at]["meshes"] = json!(on_slots
                            .iter()
                            .filter(|on| on.material == index && on.card == card.id)
                            .map(|on| json!({
                                "mesh": on.mesh,
                                "slot": on.slot,
                                "triangles": on.triangles,
                            }))
                            .collect::<Vec<_>>());
                    }
                }
            }
            data["outline"] = outline;
        }
    }
    Ok(ToolOutput::new(data))
}

/// A card that lies under the UVs of a material slot of a hair mesh.
struct CardOnSlot {
    mesh: String,
    slot: String,
    /// Index of the material ID the slot shows.
    material: usize,
    /// Id and name of the card.
    card: String,
    name: String,
    /// How many triangles of the slot lie on the card (their middle counts).
    triangles: usize,
}

/// Which card is seen where on the head: for every material slot of the hair meshes the
/// cards of the material ID it shows ([`shown_slots`]) whose rectangle holds triangles of
/// the slot in the texture. `None` without a scene (or without a backend that knows the UVs).
fn cards_on_slots(
    project: &Project,
    meshes: &[crate::backend::MeshInfo],
    backend: &mut dyn Backend,
) -> Option<Vec<CardOnSlot>> {
    if meshes.is_empty() {
        return None;
    }
    let uvs = backend.slot_uvs().ok().filter(|uvs| !uvs.is_empty())?;
    let mut list = Vec::new();
    for (mesh, slot, index, _) in shown_slots(project, meshes, None) {
        let Some(slot_uvs) = uvs.iter().find(|u| u.mesh == mesh && u.slot == slot) else {
            continue;
        };
        let material = &project.materials[index];
        let size = material.size();
        for card in &material.cards {
            let frame = card.frame();
            let triangles = slot_uvs
                .triangles
                .iter()
                .filter(|uv| frame.contains([uv[0] * size[0], uv[1] * size[1]]))
                .count();
            if triangles > 0 {
                list.push(CardOnSlot {
                    mesh: mesh.clone(),
                    slot: slot.clone(),
                    material: index,
                    card: card.id.clone(),
                    name: card.name.clone(),
                    triangles,
                });
            }
        }
    }
    Some(list)
}

fn delete(kind: NodeKind, args: &Args, session: &mut Session) -> ToolResult {
    let ids: Vec<String> = args
        .get("ids")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .map(|id| {
            id.as_str()
                .map(str::to_owned)
                .ok_or_else(|| invalid(format!("an id must be a string, found {id}")))
        })
        .collect::<Result<_, _>>()?;
    let mut data = apply(
        session,
        &Command::Delete {
            kind,
            ids: ids.clone(),
        },
    )?;
    data["deleted"] = json!(ids);
    Ok(ToolOutput::new(data))
}

/// A material slot of a hair mesh and what it shows: mesh name, slot name, index of the
/// material ID, and whether that is an assignment.
type ShownSlot = (String, String, usize, bool);

/// What the material slots of the scene's hair meshes show: the same rule as in the window
/// (`Project::shown_materials`), over the meshes of the group pbr_hair in scene order. A slot
/// nothing is assigned to is "automatic" and shows the material IDs in turn (A2).
///
/// `also` names a mesh that is counted although it is not in the group (yet): the answer
/// for it says what its slots will show once it is.
fn shown_slots(
    project: &Project,
    meshes: &[crate::backend::MeshInfo],
    also: Option<&str>,
) -> Vec<ShownSlot> {
    let listed: Vec<(&str, &str)> = meshes
        .iter()
        .filter(|mesh| {
            project.scene.shading_of(&mesh.name) == fhs_core::MeshShading::PbrHair
                || also == Some(mesh.name.as_str())
        })
        .flat_map(|mesh| {
            mesh.slots
                .iter()
                .map(|slot| (mesh.name.as_str(), slot.as_str()))
        })
        .collect();
    let shown = project.shown_materials(listed.iter().copied());
    listed
        .into_iter()
        .zip(shown)
        .map(|((mesh, slot), (index, assigned))| {
            (mesh.to_owned(), slot.to_owned(), index, assigned)
        })
        .collect()
}

/// The material slots of the scene's hair meshes with the material ID each shows, by
/// material ID ([`shown_slots`]).
fn slots_by_material(
    session: &Session,
    backend: &mut dyn Backend,
) -> Result<Vec<Vec<Value>>, ToolError> {
    let project = session.editor.project();
    let mut slots = vec![Vec::new(); project.materials.len()];
    // A backend without a scene (or without a renderer) simply has no slots to report.
    let meshes = backend.meshes().unwrap_or_default();
    for (mesh, slot, index, assigned) in shown_slots(project, &meshes, None) {
        slots[index].push(json!({
            "mesh": mesh,
            "slot": slot,
            "automatic": !assigned,
        }));
    }
    Ok(slots)
}

/// `material_list`: every material ID with its layout, its cards and the slots it serves.
fn material_list(session: &Session, backend: &mut dyn Backend) -> ToolResult {
    let project = session.editor.project();
    let active = session.active_material_index();
    let slots = slots_by_material(session, backend)?;
    let file_ids = project.material_file_ids();
    let materials: Vec<Value> = project
        .materials
        .iter()
        .enumerate()
        .map(|(index, material)| {
            let mut data = material_json(material);
            data["active"] = json!(index == active);
            data["texture_size"] = json!(material.texture_size(project.bake.res.max(1)));
            data["file_id"] = json!(file_ids[index]);
            data["card_ids"] = json!(material
                .cards
                .iter()
                .map(|card| card.id.as_str())
                .collect::<Vec<_>>());
            data["slots"] = json!(slots[index]);
            data
        })
        .collect();
    Ok(ToolOutput::new(json!({
        "active_material": project.materials[active].id,
        "materials": materials,
    })))
}

/// `material_add`: the core command; `select` (default true) makes the new one active.
fn material_add(args: &Args, session: &mut Session) -> ToolResult {
    let mut fields = args.clone();
    let select = fields
        .remove("select")
        .and_then(|v| v.as_bool())
        .unwrap_or(true);
    let command = command_from("material_add", &fields)?;
    let revision = session.editor.revision();
    let outcome = session.editor.apply(&command)?;
    if let (true, Some(id)) = (select, outcome.materials.first()) {
        session.active_material = Some(id.clone());
    }
    let mut data = outcome_json(session, &[outcome], revision);
    data["active_material"] = json!(active_id(session));
    Ok(ToolOutput::new(data))
}

fn active_id(session: &Session) -> String {
    session.editor.project().materials[session.active_material_index()]
        .id
        .clone()
}

/// `material_delete`: the core command; says what went with the material IDs.
fn material_delete(args: &Args, session: &mut Session) -> ToolResult {
    let command = command_from("material_delete", args)?;
    let before = session.editor.project().card_count();
    let mut data = apply(session, &command)?;
    data["deleted_cards"] = json!(before - session.editor.project().card_count());
    data["active_material"] = json!(active_id(session));
    data["note"] = json!("undo brings the material IDs back with their cards and slots");
    Ok(ToolOutput::new(data))
}

fn material_duplicate(args: &Args, session: &mut Session) -> ToolResult {
    let command = command_from("material_duplicate", args)?;
    apply(session, &command).map(ToolOutput::new)
}

/// `material_select`: makes a material ID the active one. No change of the project.
fn material_select(args: &Args, session: &mut Session) -> ToolResult {
    let index = material_arg(args, session)?;
    let material = &session.editor.project().materials[index];
    let data = json!({ "active_material": material.id, "name": material.name });
    session.active_material = Some(material.id.clone());
    Ok(ToolOutput::new(data))
}

/// `slot_assign`: the core command of the same name, after a look at the loaded scene: a
/// mesh or slot that is not in it is most likely a typing error.
fn slot_assign(args: &Args, session: &mut Session, backend: &mut dyn Backend) -> ToolResult {
    let mesh = str_arg(args, "mesh")?;
    let known = backend.meshes().unwrap_or_default();
    let slots: Vec<String> = match (opt_str(args, "slot"), known.is_empty()) {
        (Some(slot), _) => vec![slot.to_owned()],
        // Without a slot: every slot of the mesh.
        (None, false) => known
            .iter()
            .find(|m| m.name == mesh)
            .map(|m| m.slots.clone())
            .unwrap_or_default(),
        (None, true) => {
            return Err(invalid(
                "pass \"slot\": no scene is loaded, so the slots of the mesh are not known",
            ))
        }
    };
    if !known.is_empty() {
        let Some(info) = known.iter().find(|m| m.name == mesh) else {
            let names: Vec<&str> = known.iter().map(|m| m.name.as_str()).collect();
            return Err(invalid(format!(
                "The scene has no mesh \"{mesh}\" (meshes: {})",
                names.join(", ")
            )));
        };
        if let Some(unknown) = slots.iter().find(|slot| !info.slots.contains(slot)) {
            return Err(invalid(format!(
                "The mesh \"{mesh}\" has no material slot \"{unknown}\" (slots: {})",
                info.slots.join(", ")
            )));
        }
    }
    let command = Command::SlotAssign {
        slots: slots
            .iter()
            .map(|slot| fhs_core::SlotRef::new(mesh, slot.as_str()))
            .collect(),
        material: opt_str(args, "material").map(str::to_owned),
    };
    let mut data = apply(session, &command)?;
    let project = session.editor.project();
    // What the slots show now, by the rule of the window. Without a scene the other slots
    // are not known: an automatic slot is then answered as the only one there is.
    let shown = if known.is_empty() {
        let listed: Vec<(&str, &str)> = slots.iter().map(|slot| (mesh, slot.as_str())).collect();
        project
            .shown_materials(listed.iter().copied())
            .into_iter()
            .zip(&slots)
            .map(|((index, assigned), slot)| (mesh.to_owned(), slot.clone(), index, assigned))
            .collect()
    } else {
        shown_slots(project, &known, Some(mesh))
    };
    data["slots"] = json!(shown
        .iter()
        .filter(|(of_mesh, slot, _, _)| of_mesh == mesh && slots.contains(slot))
        .map(|(_, slot, index, assigned)| {
            json!({
                "mesh": mesh,
                "slot": slot,
                "material": project.materials[*index].id,
                "name": project.materials[*index].name,
                "automatic": !assigned,
            })
        })
        .collect::<Vec<_>>());
    if project.scene.shading_of(mesh) != fhs_core::MeshShading::PbrHair {
        data["note"] = json!(
            "the mesh is not in the group pbr_hair yet: its slots show a material ID only \
             there (mesh_shading_set)"
        );
    }
    Ok(ToolOutput::new(data))
}

fn preset_list(session: &Session) -> ToolOutput {
    let colors: Vec<Value> = session
        .presets
        .colors
        .iter()
        .map(|preset| {
            json!({
                "name": preset.name,
                "values": preset.v,
                // Came with the program (changed by the user or not).
                "builtin": preset.builtin.is_some(),
            })
        })
        .collect();
    let strands: Vec<Value> = session
        .presets
        .strands
        .iter()
        .map(|preset| {
            json!({
                "name": preset.name,
                "shape": preset.v,
                "builtin": preset.builtin.is_some(),
            })
        })
        .collect();
    let overrides = session
        .presets_path
        .as_deref()
        .map(fhs_core::PresetLibrary::overrides_path);
    ToolOutput::new(json!({
        "colors": colors,
        "strands": strands,
        // The presets the user made.
        "file": lossy(session.presets_path.as_deref()),
        // The changes to built-in presets; deleting this file brings the originals back.
        "overrides_file": lossy(overrides.as_deref()),
    }))
}

/// Index of the preset with this name: exact match first, then without regard to case.
fn find_preset<'a>(
    kind: &str,
    name: &str,
    names: impl Iterator<Item = &'a str> + Clone,
) -> Result<usize, ToolError> {
    let wanted = name.trim();
    names
        .clone()
        .position(|n| n == wanted)
        .or_else(|| names.clone().position(|n| n.eq_ignore_ascii_case(wanted)))
        .ok_or_else(|| {
            let known: Vec<&str> = names.collect();
            invalid(format!(
                "there is no {kind} preset \"{name}\" (known: {})",
                known.join(", ")
            ))
        })
}

fn preset_apply(args: &Args, session: &mut Session) -> ToolResult {
    let name = str_arg(args, "name")?;
    let targets: Vec<NodeRef> = serde_json::from_value(args["targets"].clone())
        .map_err(|e| invalid(format!("\"targets\": {e}")))?;
    let command = match str_arg(args, "kind")? {
        "color" => {
            let presets = &session.presets.colors;
            let index = find_preset("colour", name, presets.iter().map(|p| p.name.as_str()))?;
            Command::PresetApplyColor {
                values: presets[index].v.clone(),
                targets,
            }
        }
        _ => {
            let presets = &session.presets.strands;
            let index = find_preset("strand", name, presets.iter().map(|p| p.name.as_str()))?;
            Command::PresetApplyStrand {
                name: presets[index].name.clone(),
                shape: presets[index].v.clone(),
                targets,
            }
        }
    };
    apply(session, &command).map(ToolOutput::new)
}

fn preset_save(args: &Args, session: &mut Session) -> ToolResult {
    let kind = str_arg(args, "kind")?;
    let id = str_arg(args, "strand")?;
    let name = opt_str(args, "name").unwrap_or("");
    let overwrite = args
        .get("overwrite")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let strand =
        session
            .editor
            .project()
            .strand(id)
            .ok_or_else(|| commands::CommandError::NotFound {
                kind: NodeKind::Strand,
                id: id.to_owned(),
            })?;
    let is_color = kind == "color";
    // "Update Preset" (`COL-4`): with overwrite the preset of this name takes the values;
    // only if there is none yet a new one is added.
    let existing = if !overwrite {
        None
    } else if name.trim().is_empty() {
        return Err(invalid(
            "\"overwrite\" needs the \"name\" of the preset to write over (see preset_list)",
        ));
    } else if is_color {
        let names = session.presets.colors.iter().map(|p| p.name.as_str());
        find_preset("colour", name, names).ok()
    } else {
        let names = session.presets.strands.iter().map(|p| p.name.as_str());
        find_preset("strand", name, names).ok()
    };
    // What the library was, to take the change back if it cannot be stored.
    let before = session.presets.clone();
    let index = match (existing, is_color) {
        (Some(index), true) => {
            session.presets.update_color(index, strand);
            index
        }
        (Some(index), false) => {
            session.presets.update_strand(index, strand);
            index
        }
        (None, true) => session.presets.add_color(name, strand),
        (None, false) => session.presets.add_strand(name, strand),
    };
    if let Some(path) = &session.presets_path {
        if let Err(e) = session.presets.save(path) {
            // Not stored: do not leave a preset behind that is gone after a restart.
            session.presets = before;
            return Err(e.into());
        }
    }
    let (saved_name, builtin) = if is_color {
        let preset = &session.presets.colors[index];
        (&preset.name, preset.builtin.is_some())
    } else {
        let preset = &session.presets.strands[index];
        (&preset.name, preset.builtin.is_some())
    };
    // A changed built-in preset is stored in the overrides file, a preset of the user in
    // the preset file.
    let file = session.presets_path.as_deref().map(|path| {
        if builtin {
            fhs_core::PresetLibrary::overrides_path(path)
        } else {
            path.to_owned()
        }
    });
    Ok(ToolOutput::new(json!({
        "kind": kind,
        "name": saved_name,
        // `true`: an existing preset took the values; `false`: a new preset was added.
        "updated": existing.is_some(),
        // `true`: the preset came with the program.
        "builtin": builtin,
        // Without a preset file the preset lives until the program ends.
        "persisted": session.presets_path.is_some(),
        "file": lossy(file.as_deref()),
    })))
}

/// An entry settings are copied from or to: an outliner entry, or a material ID by its id or
/// name.
enum Entry {
    Node(NodeRef),
    Material(String),
}

fn entry_arg(value: &Value, argument: &str) -> Result<Entry, ToolError> {
    if value.get("kind").and_then(Value::as_str) == Some("material") {
        return value
            .get("id")
            .and_then(Value::as_str)
            .map(|id| Entry::Material(id.to_owned()))
            .ok_or_else(|| invalid(format!("\"{argument}\": a material ID needs its \"id\"")));
    }
    serde_json::from_value(value.clone())
        .map(Entry::Node)
        .map_err(|e| invalid(format!("\"{argument}\": {e}")))
}

/// Copies the settings of one entry to others of the same type (`OBJ-12`): `Settings::copy`
/// and the core command `settings_paste` in one call.
fn settings_copy(args: &Args, session: &mut Session) -> ToolResult {
    let project = session.editor.project();
    let settings = match entry_arg(&args["from"], "from")? {
        Entry::Material(key) => {
            Settings::copy_material(project, &key).ok_or(commands::CommandError::NoMaterial(key))?
        }
        Entry::Node(node) => {
            if !project.contains(&node) {
                return Err(commands::CommandError::NotFound {
                    kind: node.kind,
                    id: node.id,
                }
                .into());
            }
            Settings::copy(project, &node).ok_or_else(|| {
                invalid(format!(
                    "modifier \"{}\" is of a type this version does not know; it has no \
                     settings to copy",
                    node.id
                ))
            })?
        }
    };
    let mut targets = Vec::new();
    let mut materials = Vec::new();
    let to = args["to"].as_array().map(Vec::as_slice).unwrap_or_default();
    for value in to {
        match entry_arg(value, "to")? {
            Entry::Node(node) => targets.push(node),
            Entry::Material(key) => materials.push(key),
        }
    }
    let given = targets.len() + materials.len();
    let command = Command::SettingsPaste {
        settings: settings.clone(),
        targets,
        materials,
    };
    let revision = session.editor.revision();
    let outcome = session.editor.apply(&command)?;
    let skipped: Vec<Value> = outcome
        .skipped
        .iter()
        .map(|node| json!({ "kind": kind_name(node.kind), "id": node.id }))
        .collect();
    let mut data = outcome_json(session, &[outcome], revision);
    data["settings"] = json!(settings);
    data["applied"] = json!(given - skipped.len());
    if !skipped.is_empty() {
        data["skipped"] = Value::Array(skipped);
    }
    Ok(ToolOutput::new(data))
}

fn step_history(args: &Args, session: &mut Session, undo: bool) -> ToolOutput {
    let wanted = opt_u32(args, "steps").unwrap_or(1).max(1);
    let mut done = 0;
    while done < wanted {
        let stepped = if undo {
            session.editor.undo()
        } else {
            session.editor.redo()
        };
        if !stepped {
            break;
        }
        done += 1;
    }
    let editor = &session.editor;
    let mut data = json!({
        "steps": done,
        "revision": editor.revision(),
        "can_undo": editor.can_undo(),
        "can_redo": editor.can_redo(),
    });
    if done == 0 {
        data["note"] = json!(if undo {
            "Nothing to undo."
        } else {
            "Nothing to redo."
        });
    }
    ToolOutput::new(data)
}

/// The meshes of the backend with the shading group the project names for each, and for the
/// hair meshes the material ID each of their material slots shows. A backend without a
/// window knows nothing of the groups; next to a window both agree anyway.
fn meshes_of(session: &Session, backend: &mut dyn Backend) -> Result<Value, ToolError> {
    let project = session.editor.project();
    let mut meshes = backend.meshes()?;
    let shown = shown_slots(project, &meshes, None);
    let on_slots = cards_on_slots(project, &meshes, backend);
    let mut list = Vec::with_capacity(meshes.len());
    for mesh in &mut meshes {
        mesh.shading = project.scene.shading_of(&mesh.name);
        let mut data = json!(mesh);
        if mesh.shading == fhs_core::MeshShading::PbrHair {
            data["slots"] = json!(shown
                .iter()
                .filter(|(of_mesh, _, _, _)| *of_mesh == mesh.name)
                .enumerate()
                .map(|(at, (_, slot, index, assigned))| {
                    let mut entry = json!({
                        "slot": slot,
                        "material": project.materials[*index].id,
                        "name": project.materials[*index].name,
                        "automatic": !assigned,
                    });
                    // Where this slot lies: a mesh often holds more than its name says.
                    if let Some(bounds) = mesh.slot_bounds.get(at) {
                        entry["bounds"] = json!(bounds);
                    }
                    // Which cards of that material ID the slot uses: what is seen there.
                    if let Some(on_slots) = &on_slots {
                        entry["cards"] = json!(on_slots
                            .iter()
                            .filter(|on| on.mesh == mesh.name && &on.slot == slot)
                            .map(|on| json!({
                                "id": on.card,
                                "name": on.name,
                                "triangles": on.triangles,
                            }))
                            .collect::<Vec<_>>());
                    }
                    entry
                })
                .collect::<Vec<_>>());
        }
        list.push(data);
    }
    Ok(Value::Array(list))
}

fn mesh_import(args: &Args, session: &mut Session, backend: &mut dyn Backend) -> ToolResult {
    let path = str_arg(args, "path")?;
    backend.import_mesh(Path::new(path))?;
    // The project remembers its scene file, like after a drop into the window. Another file
    // starts with all its meshes in pbr_default.
    let mut data = apply(
        session,
        &Command::SceneSet {
            mesh_file: path.to_owned(),
        },
    )?;
    data["mesh_file"] = json!(path);
    data["meshes"] = meshes_of(session, backend)?;
    Ok(ToolOutput::new(data))
}

fn mesh_list(session: &Session, backend: &mut dyn Backend) -> ToolResult {
    let scene = &session.editor.project().scene;
    Ok(ToolOutput::new(json!({
        "mesh_file": scene.mesh_file,
        "meshes": meshes_of(session, backend)?,
        "hair": scene.hair,
    })))
}

/// `mesh_shading_set`: the core command of the same name, after a look at the loaded scene:
/// a name that is not in it is most likely a typing error.
fn mesh_shading_set(args: &Args, session: &mut Session, backend: &mut dyn Backend) -> ToolResult {
    let command = command_from("mesh_shading_set", args)?;
    let known: Vec<String> = backend.meshes()?.into_iter().map(|m| m.name).collect();
    if let (Command::MeshShadingSet { meshes, .. }, false) = (&command, known.is_empty()) {
        if let Some(unknown) = meshes.iter().find(|name| !known.contains(name)) {
            return Err(invalid(format!(
                "The scene has no mesh \"{unknown}\" (meshes: {})",
                known.join(", ")
            )));
        }
    }
    let mut data = apply(session, &command)?;
    data["meshes"] = meshes_of(session, backend)?;
    Ok(ToolOutput::new(data))
}

fn mesh_uvs(args: &Args, session: &Session, backend: &mut dyn Backend) -> ToolResult {
    let mesh = str_arg(args, "mesh")?;
    let material = &session.editor.project().materials[material_arg(args, session)?];
    let [doc_w, doc_h] = material.size();
    let islands: Vec<Value> = backend
        .uv_islands_for(mesh, [doc_w, doc_h])?
        .iter()
        .enumerate()
        .map(|(index, island)| {
            // UV 0–1 spans the whole document; document units have the short side as 1.
            let quad = island.quad.map(|[u, v]| [u * doc_w, v * doc_h]);
            json!({
                "index": index,
                "uv": island.quad,
                "quad": quad,
                "frame": island_frame(&quad),
            })
        })
        .collect();
    Ok(ToolOutput::new(json!({
        "mesh": mesh,
        "material": material.id,
        "doc_size": [doc_w, doc_h],
        "islands": islands,
    })))
}

fn render_preview(args: &Args, session: &Session, backend: &mut dyn Backend) -> ToolResult {
    let channel = match opt_str(args, "channel") {
        Some(name) => parse_display_channel(name)
            .ok_or_else(|| invalid(format!("unknown channel \"{name}\"")))?,
        None => fhs_core::DisplayChannel::Shaded,
    };
    let quality = match opt_str(args, "quality") {
        Some(name) => {
            parse_quality(name).ok_or_else(|| invalid(format!("unknown quality \"{name}\"")))?
        }
        None => Quality::Render,
    };
    let request = PreviewRequest {
        channel,
        size: opt_u32(args, "size").unwrap_or(DEFAULT_PREVIEW_SIZE),
        quality,
        material: material_arg(args, session)?,
    };
    let inline = inline_arg(args)?;
    let image = backend.render_preview(session.editor.project(), &request)?;
    let mut data = json!({
        "material": session.editor.project().materials[request.material].id,
        "channel": display_channel_name(channel),
        "quality": quality_name(quality),
        "width": image.width,
        "height": image.height,
        "bytes": image.png.len(),
    });
    if let Some(path) = opt_str(args, "path") {
        std::fs::write(path, &image.png).map_err(|source| ToolError::Io {
            path: PathBuf::from(path),
            source,
        })?;
        data["path"] = json!(path);
    }
    // What the answer shows: the picture, or next to a file a small preview of it.
    let size = [image.width, image.height];
    let (block, sent, small) = inline_image(backend, &image.png, size, inline);
    data["inline"] = json!(sent.name());
    if let Some(small) = small {
        data["inline_size"] = json!(small);
        data["note"] = json!(preview_note(small, size));
    }
    Ok(ToolOutput {
        data,
        images: block.into_iter().collect(),
    })
}

/// The project with the bake settings of this call: the stored ones, overridden by the
/// arguments. The session's project stays as it is.
fn project_for_bake(args: &Args, session: &Session) -> Result<Project, ToolError> {
    let mut project = session.editor.project().clone();
    let props = pick(args, &BAKE_PROPS);
    if !props.is_empty() {
        commands::apply(&mut project, &Command::BakeSet { props })?;
    }
    check_bake_settings(&project)?;
    Ok(project)
}

/// Refuses settings no renderer can work with, before a long bake starts.
pub(crate) fn check_bake_settings(project: &Project) -> Result<(), ToolError> {
    let bake = &project.bake;
    if !(16..=16384).contains(&bake.res) {
        return Err(invalid(format!(
            "the resolution must be between 16 and 16384 pixels, found {}",
            bake.res
        )));
    }
    if ![1, 2, 4].contains(&bake.ss) {
        return Err(invalid(format!(
            "supersampling must be 1, 2 or 4, found {}",
            bake.ss
        )));
    }
    if !fhs_core::Channel::ALL.into_iter().any(|c| *bake.ch.get(c)) {
        return Err(ToolError::Refused(
            "No channel is switched on, so there is nothing to bake.".to_owned(),
        ));
    }
    Ok(())
}

fn bake(args: &Args, session: &Session, backend: &mut dyn Backend) -> ToolResult {
    let project = project_for_bake(args, session)?;
    let materials = materials_arg(args, session)?;
    let summaries = backend.bake(&project, &materials)?;
    // The first one also at the top level, as the answer was when a project had one
    // texture set.
    let mut data = summaries.first().map_or_else(|| json!({}), |s| json!(s));
    data["materials"] = json!(summaries);
    Ok(ToolOutput::new(data))
}

fn export(args: &Args, session: &Session, backend: &mut dyn Backend) -> ToolResult {
    let mut project = project_for_bake(args, session)?;
    if project.bake.out.trim().is_empty() {
        return Err(ToolError::Refused(
            "There is no output folder. Pass out, or store one with the command bake_set."
                .to_owned(),
        ));
    }
    // A relative folder belongs to the project file, not to wherever the program was
    // started from (the same rule as `BakeRequest::for_project_file` in fhs-render).
    let project_dir = session.path.as_deref().and_then(Path::parent);
    match (Path::new(&project.bake.out).is_relative(), project_dir) {
        (true, Some(dir)) => {
            project.bake.out = dir.join(&project.bake.out).to_string_lossy().into_owned();
        }
        // A project without a file (new, or a sample opened in the window) has nothing a
        // relative folder could count from; the working directory would be a surprise.
        (true, None) => {
            return Err(ToolError::Refused(format!(
                "The output folder \"{}\" is relative and the project has no file yet. Save \
                 the project first (project_save with path) or pass out with a full path.",
                project.bake.out
            )));
        }
        (false, _) => {}
    }
    let materials = materials_arg(args, session)?;
    let files = backend.export(&project, &session.project_name(), &materials)?;
    Ok(ToolOutput::new(json!({
        "folder": project.bake.out,
        "files": files,
    })))
}

fn command(args: &Args, session: &mut Session) -> ToolResult {
    match (args.get("command"), args.get("commands")) {
        (Some(single), None) => {
            let command = parse_command(single.clone())?;
            apply(session, &command).map(ToolOutput::new)
        }
        (None, Some(Value::Array(list))) => {
            // Read all of them first, so that a typo in the last one changes nothing.
            let commands: Vec<Command> = list
                .iter()
                .enumerate()
                .map(|(i, value)| {
                    read_command(value.clone())
                        .map_err(|e| invalid(format!("command {}: {e}", i + 1)))
                })
                .collect::<Result<_, _>>()?;
            let revision = session.editor.revision();
            // A gesture of the editor makes everything in between one undo step.
            session.editor.begin_gesture();
            let mut outcomes = Vec::with_capacity(commands.len());
            for (i, command) in commands.iter().enumerate() {
                match session.editor.apply(command) {
                    Ok(outcome) => outcomes.push(outcome),
                    Err(e) => {
                        session.editor.cancel_gesture();
                        return Err(ToolError::Refused(format!(
                            "Command {} of {} failed: {e}. Nothing was changed.",
                            i + 1,
                            commands.len()
                        )));
                    }
                }
            }
            session.editor.end_gesture();
            Ok(ToolOutput::new(outcome_json(session, &outcomes, revision)))
        }
        _ => Err(invalid(
            "pass either \"command\" (one command) or \"commands\" (a list)",
        )),
    }
}
