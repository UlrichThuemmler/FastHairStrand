//! Names, descriptions and argument schemas of the tools.
//!
//! Ranges, defaults and parameter names in the descriptions come from the tables of the core
//! (`fhs_core::ranges`, `ModifierType::params`), so they cannot drift away from what the
//! commands accept.

use fhs_core::modifier::{ParamGroup, ParamInfo, MASK_CURVE, MASK_PARAMS};
use fhs_core::settings::{CARD_SETTINGS, MATERIAL_SETTINGS, STRAND_SETTINGS};
use fhs_core::{ranges, ModifierType};
use serde_json::{json, Value};

use super::Tool;
use crate::backend::{channel_3d_names, display_channel_names, AntiAliasing3d, ViewDirection};

/// JSON names of all commands of `fhs_core::Command`, for the description of the tool
/// `command`. A test checks that the core knows each of them.
pub const COMMAND_NAMES: [&str; 52] = [
    "document_set",
    "material_add",
    "material_set",
    "material_delete",
    "material_move",
    "material_duplicate",
    "card_move",
    "slot_assign",
    "bake_set",
    "scene_set",
    "scene_environment_set",
    "mesh_shading_set",
    "hair_set",
    "project_replace",
    "card_add",
    "card_set",
    "card_mirror",
    "card_rotate",
    "card_fit_to_island",
    "card_transform",
    "card_scale_group",
    "card_resize",
    "spline_add",
    "spline_set",
    "spline_set_points",
    "spline_insert_point",
    "spline_append_point",
    "spline_delete_points",
    "spline_set_point_props",
    "spline_auto_tangents",
    "spline_straighten",
    "spline_reverse",
    "spline_translate",
    "strand_add",
    "strand_set",
    "strand_move",
    "strand_center",
    "strand_fit_u",
    "strand_fit_v",
    "strand_set_boxes",
    "modifier_add",
    "modifier_set",
    "modifier_move",
    "delete",
    "duplicate",
    "rename",
    "set_visible",
    "show_all",
    "paste",
    "preset_apply_color",
    "preset_apply_strand",
    "settings_paste",
];

/// "key (Label, min–max, default d); …" for a parameter table of the core.
fn param_list(params: &[ParamInfo]) -> String {
    params
        .iter()
        .map(|p| {
            if p.choices.is_empty() {
                format!(
                    "{} ({}, {}–{}, default {})",
                    p.key, p.label, p.min, p.max, p.default
                )
            } else {
                let choices: Vec<String> = p
                    .choices
                    .iter()
                    .enumerate()
                    .map(|(value, name)| format!("{value} = {name}"))
                    .collect();
                format!(
                    "{} ({}: {}, default {})",
                    p.key,
                    p.label,
                    choices.join(", "),
                    p.default
                )
            }
        })
        .collect::<Vec<_>>()
        .join("; ")
}

/// The parameters of a modifier type without the mask, which every type has and which is
/// described once.
fn own_params(ty: ModifierType) -> Vec<ParamInfo> {
    ty.params()
        .iter()
        .filter(|p| p.group == ParamGroup::Main)
        .copied()
        .collect()
}

fn modifier_tags() -> Vec<&'static str> {
    ModifierType::ALL.iter().map(|t| t.tag()).collect()
}

fn modifier_list() -> String {
    ModifierType::ALL
        .iter()
        .map(|t| {
            let curves: String = t
                .curves()
                .iter()
                .filter(|c| c.group == ParamGroup::Main)
                .map(|c| {
                    format!(
                        "; {} ({}: points between {} and {}, [{{\"t\": 0–1, \"v\": 0–1}}], \
                         empty = a straight line)",
                        c.key, c.label, c.start, c.end
                    )
                })
                .collect();
            format!(
                "\"{}\" ({}): {}{}",
                t.tag(),
                t.label(),
                param_list(&own_params(*t)),
                curves
            )
        })
        .collect::<Vec<_>>()
        .join(". ")
}

fn strand_props_doc() -> String {
    format!(
        "Strand properties (field names of the project file). Shape: {shape}; seed (whole \
         number: another seed, another random arrangement); thickPts (thickness curve between \
         root and tip: [{{\"t\": 0–1 along the strand, \"v\": thickness}}], empty = linear). \
         Thickness is in per mille of the short document side. Placement in a card: {in_card} \
         (pos and spread in card widths, offV and length in card lengths, 0 = root edge). \
         Placement on a custom spline: {on_spline}. Colour: colorMode says how it is given. \
         \"colors\" (default): colRoot, colTip (\"#rrggbb\"), blended from root to tip. \
         \"melanin\": the colour follows from the pigment of the hair, {pigment} (melanin 0 = \
         white, 0.25 = blonde, 0.5 = brown, 1 = black; redness 0 = brown tones, 1 = copper \
         and red; melaninVar spreads the melanin from hair to hair; saturation below 1 takes \
         colour out of the pigment, towards the grey of the same brightness: 0.5 turns its \
         warm brown into a neutral one), times dye (\"#rrggbb\", \
         white = none), times tintRoot blended to tintTip (\"#rrggbb\", white = none). These \
         four numbers must lie in 0–1. Each way keeps its values while the other is active. \
         Both ways: {colour} (gradPos and gradLen place the root → tip blend). Other: name, \
         visible, lock (true: the strand keeps size and place when its card is resized), \
         open, ampK. The other ranges are slider ranges, not limits.",
        shape = param_list(&ranges::STRAND_SHAPE_PARAMS),
        in_card = param_list(&ranges::STRAND_IN_CARD_PARAMS),
        on_spline = param_list(&ranges::STRAND_ON_SPLINE_PARAMS),
        colour = param_list(&ranges::COLOR_PARAMS),
        pigment = param_list(&ranges::PIGMENT_PARAMS),
    )
}

fn ids_schema(what: &str) -> Value {
    json!({
        "type": "array",
        "items": { "type": "string" },
        "minItems": 1,
        "description": format!("Ids of the {what}, e.g. [\"n12\"]. See get_state."),
    })
}

fn node_ref_schema(description: &str, kinds: &[&str]) -> Value {
    json!({
        "type": "object",
        "description": description,
        "properties": {
            "kind": { "type": "string", "enum": kinds },
            "id": { "type": "string" },
        },
        "required": ["kind", "id"],
    })
}

fn points_schema(description: &str) -> Value {
    json!({
        "type": "array",
        "minItems": 2,
        "description": description,
        "items": {
            "type": "object",
            "properties": {
                "u": { "type": "number", "description": "Across the card, 0–1." },
                "v": { "type": "number", "description": "Along the card, 0 = root, 1 = tip." },
                "iu": { "type": "number" },
                "iv": { "type": "number" },
                "ou": { "type": "number" },
                "ov": { "type": "number" },
                "corner": { "type": "boolean" },
            },
            "required": ["u", "v"],
        },
    })
}

const POINTS_DOC: &str = "Bezier points from root to tip in card units (u across 0–1, v along \
0–1). iu/iv is the incoming handle (towards the root) and ou/ov the outgoing handle, both \
relative to the point; corner = true lets the two handles differ in direction. Handles of 0 \
give straight segments.";

/// The arguments that override bake settings for one call.
fn bake_override_properties(keys: &[&str]) -> serde_json::Map<String, Value> {
    let all = json!({
        "res": { "type": "integer", "minimum": 16, "maximum": 16384,
                 "description": "Resolution of the long side in pixels (512–8192 in the UI)." },
        "ss": { "type": "integer", "enum": [1, 2, 4], "description": "Supersampling factor." },
        "pad": { "type": "integer", "minimum": 0, "description": "Padding (dilation) in pixels." },
        "ch": { "type": "object",
                "description": "Channels to switch on or off, e.g. {\"ao\": false}. Keys: albedo, alpha, spec, depth, normal, direction, roottip, id, ao." },
        "fmt": { "type": "string", "enum": ["png", "tga", "exr"] },
        "pack": { "type": "string", "enum": ["separate", "unreal"],
                  "description": "\"unreal\" packs depth / id / root-tip / ao into one RGBA file." },
        "out": { "type": "string",
                 "description": "Output folder. A relative folder is resolved against the folder of the project file." },
        "pattern": { "type": "string",
                     "description": "File name pattern with {project}, {id} (name of the material ID) and {suffix}, e.g. \"T_{project}_{id}{suffix}\". With several material IDs and no {id} in the pattern, the name is put in front of the suffix." },
        "suffix": { "type": "object", "description": "File name suffix per channel, e.g. {\"albedo\": \"_A\"}." },
    });
    let all = all.as_object().cloned().unwrap_or_default();
    keys.iter()
        .filter_map(|key| all.get(*key).map(|spec| ((*key).to_owned(), spec.clone())))
        .collect()
}

/// `properties` with the optional argument `material`.
fn with_material(
    mut properties: serde_json::Map<String, Value>,
    description: &str,
) -> serde_json::Map<String, Value> {
    properties.insert(
        "material".to_owned(),
        json!({ "type": "string", "description": description }),
    );
    properties
}

fn tool(
    name: &'static str,
    title: &'static str,
    description: impl Into<String>,
    properties: Value,
    required: &[&str],
) -> Tool {
    Tool {
        name,
        title,
        description: description.into(),
        input_schema: json!({
            "type": "object",
            "properties": properties,
            "required": required,
            "additionalProperties": false,
        }),
        read_only: false,
    }
}

fn read_only(mut tool: Tool) -> Tool {
    tool.read_only = true;
    tool
}

/// All tools in the order of `tools/list`.
pub fn all_tools() -> Vec<Tool> {
    let discard = json!({
        "type": "boolean",
        "description": "Drop unsaved changes of the current project (default false).",
    });
    let steps =
        json!({ "type": "integer", "minimum": 1, "description": "Number of steps (default 1)." });
    let node_kinds = ["card", "strand", "spline", "modifier"];
    // What settings can be copied from and to.
    let entry_kinds = ["card", "strand", "spline", "modifier", "material"];
    // The optional argument of the tools that work on one material ID.
    let material = |what: &str| {
        json!({
            "type": "string",
            "description": format!(
                "Id or name of the material ID {what} (see material_list). Default: the \
                 active one, which is the first unless material_select or the user chose \
                 another."
            ),
        })
    };

    vec![
        // ---------------------------------------------------------------- project
        tool(
            "project_new",
            "New project",
            "Replaces the current project with an empty one (no cards) and clears the undo \
             history. The new project has no file until project_save is called with a path. \
             Refused while the current project has unsaved changes, unless discard_changes is \
             true.",
            json!({
                "ratio": { "type": "number", "minimum": 1,
                           "description": "Long side : short side of the texture: 1, 2, 4 or 8 (default 1)." },
                "orient": { "type": "string", "enum": ["h", "v"],
                            "description": "\"h\" = wide texture (default), \"v\" = tall texture." },
                "discard_changes": discard,
            }),
            &[],
        ),
        tool(
            "project_open",
            "Open project",
            "Loads a project file (*.fhs.json) and makes it the current project. The undo \
             history is cleared. Older files are migrated while loading. Refused while the \
             current project has unsaved changes, unless discard_changes is true. Without a \
             window the mesh file the project names is loaded with it, as the window does \
             (found as written or next to the project file): mesh_list, mesh_uvs and \
             render_3d know it without a mesh_import. The answer names mesh_file and, once \
             they are known, the meshes; mesh_note says if the file is missing (the project \
             is then open without a scene) or still loading in the window.",
            json!({
                "path": { "type": "string", "description": "Path of the project file." },
                "discard_changes": discard,
            }),
            &["path"],
        ),
        tool(
            "project_save",
            "Save project",
            "Writes the current project as one readable JSON file. Without path it overwrites \
             the file the project was opened from or last saved to.",
            json!({
                "path": { "type": "string",
                          "description": "Target file, e.g. \"D:/Hair/LongHair_A.fhs.json\". Needed for a project that has no file yet." },
            }),
            &[],
        ),
        read_only(tool(
            "get_state",
            "Get project state",
            "Returns the current project together with its file path, whether it has unsaved \
             changes and whether undo / redo are possible. format \"outline\" (default) lists \
             the material IDs (texture sets, each with its own UV space) and below each the \
             tree of cards, custom splines, strands (with their colour: colorMode \"colors\" \
             with colRoot and colTip, or colorMode \"melanin\" with melanin, redness, dye, \
             tintRoot, tintTip and melaninVar) and modifiers with their ids, names and \
             visibility. The cards are listed \
             once, under their material ID; active marks the material ID the tools work in \
             and doc_size is its size. With a mesh loaded every card has meshes: the hair \
             meshes and material slots whose UVs lie on it, with the number of triangles \
             (empty: no mesh uses the card, so it is not seen on the head). format \"full\" returns the whole project as in the project file, with every \
             parameter.",
            json!({
                "format": { "type": "string", "enum": ["outline", "full"] },
            }),
            &[],
        )),
        tool(
            "document_set",
            "Set document",
            "Sets properties of the texture document: ratio (long side : short side: 1, 2, 4 \
             or 8), orient (\"h\" wide, \"v\" tall), grid (show the 1/8 grid), adaptive and \
             steps (interpolation of the hair splines). UVs always run 0–1; the ratio only \
             sets the pixel aspect. In document units the short side is 1 and the long side \
             is the ratio. ratio and orient are the layout of one material ID (the same as \
             material_set); grid, adaptive and steps belong to the whole project. \
             Interpolation: with adaptive true (the default) every hair gets its points where \
             it turns, many in a curl and two on a straight hair, so the baked hair is smooth \
             without wasted segments. With adaptive false every hair gets the same number of \
             evenly spaced segments: steps (1–512, default 24) at render quality and in the \
             bake, half at work, a quarter at preview; few steps make curls angular.",
            json!({
                "props": { "type": "object",
                           "description": "E.g. {\"ratio\": 2, \"orient\": \"h\"} or \
                                           {\"adaptive\": false, \"steps\": 48}." },
                "material": material("whose layout is set"),
            }),
            &["props"],
        ),
        // ---------------------------------------------------------------- material IDs
        read_only(tool(
            "material_list",
            "List material IDs",
            "Lists the material IDs of the project. A material ID is a texture set: it has its \
             own UV space (ratio, orient), its own cards and its own exported files, and the \
             material slots of the hair meshes show it in the 3D viewport. Each entry has id, \
             name, ratio, orient, size (document units), texture_size (pixels at the bake \
             resolution), card_ids, the slots that show it (automatic: nothing is assigned; \
             automatic slots show the material IDs in turn, see slot_assign), whether it is the active one, bake \
             (ticked: bake and export take it when they name no material ID) and file_id \
             (its name as it appears in the names of the exported files).",
            json!({}),
            &[],
        )),
        tool(
            "material_add",
            "Add material ID",
            "Adds a material ID: a further texture set with its own UV space, for hair meshes \
             that have more than one material. It starts without cards; card_add with material \
             puts cards into it, card_move moves existing ones. Without a layout it is square. \
             The new material ID becomes the active one unless select is false. Answers with \
             its id.",
            json!({
                "name": { "type": "string",
                          "description": "Name, unique in the project; it appears in the names of the exported files. Default: ID_02, ID_03, …" },
                "ratio": { "type": "number", "minimum": 1,
                           "description": "Long side : short side of the texture: 1, 2, 4 or 8 (default 1)." },
                "orient": { "type": "string", "enum": ["h", "v"],
                            "description": "\"h\" = wide texture (default), \"v\" = tall texture." },
                "index": { "type": "integer", "minimum": 0,
                           "description": "Position in the outliner, 0 = first (default: at the end). Slots without an assignment show the material IDs in this order." },
                "select": { "type": "boolean", "description": "Make it the active material ID (default true)." },
            }),
            &[],
        ),
        tool(
            "material_set",
            "Set material ID",
            "Sets name, layout and bake tick of material IDs. props: name (unique; one \
             material ID at a time), ratio (1, 2, 4 or 8), orient (\"h\" or \"v\"), open \
             (outliner section expanded), bake (true or false: ticked in the list of the Bake \
             tab; bake and export without material take the ticked ones). A new layout leaves \
             the cards where they are in document units.",
            json!({
                "ids": { "type": "array", "items": { "type": "string" }, "minItems": 1,
                         "description": "Ids or names of the material IDs, see material_list." },
                "props": { "type": "object", "description": "E.g. {\"name\": \"Fringe\", \"ratio\": 1}." },
            }),
            &["ids", "props"],
        ),
        tool(
            "material_delete",
            "Delete material IDs",
            "Deletes material IDs together with their cards. A project always keeps at least \
             one. Slots that showed a deleted material ID fall back to the first one. undo \
             brings everything back.",
            json!({
                "ids": { "type": "array", "items": { "type": "string" }, "minItems": 1,
                         "description": "Ids or names of the material IDs." },
            }),
            &["ids"],
        ),
        tool(
            "material_move",
            "Reorder material IDs",
            "Moves a material ID to a position in the outliner. The order matters for one \
             thing: slots without an assignment show the material IDs in this order (the \
             first material of the hair the first one, the second the second, …), so moving \
             a material ID changes what those slots show.",
            json!({
                "id": { "type": "string", "description": "Id or name of the material ID." },
                "index": { "type": "integer", "minimum": 0, "description": "New position, 0 = first." },
            }),
            &["id", "index"],
        ),
        tool(
            "material_duplicate",
            "Duplicate material IDs",
            "Duplicates material IDs with their cards, strands and modifiers. Each copy gets \
             new ids and is placed behind its original. Its name is unique and ends in one \
             \"_copy\": \"Hair_copy\", then \"Hair_copy2\", \"Hair_copy3\"; a copy of \
             \"Hair_copy\" is named like a further copy of \"Hair\". Answers with the new \
             material IDs.",
            json!({
                "ids": { "type": "array", "items": { "type": "string" }, "minItems": 1,
                         "description": "Ids or names of the material IDs." },
            }),
            &["ids"],
        ),
        tool(
            "material_select",
            "Select the active material ID",
            "Makes a material ID the active one: the one document_set, card_add, mesh_uvs and \
             render_preview work on when they are not told which, and the one the UV editor \
             of the window shows. Changes nothing in the project.",
            json!({
                "material": { "type": "string", "description": "Id or name of the material ID." },
            }),
            &["material"],
        ),
        tool(
            "card_move",
            "Move cards to a material ID",
            "Moves cards into a material ID, with everything in them. A card that changes to \
             a UV space of another size keeps its place in UV (0–1); its size in document \
             units stays. Also reorders cards inside their material ID.",
            json!({
                "ids": ids_schema("cards"),
                "material": { "type": "string", "description": "Id or name of the target material ID." },
                "index": { "type": "integer", "minimum": 0,
                           "description": "Position among the cards of the target (default: at the end)." },
            }),
            &["ids", "material"],
        ),
        tool(
            "slot_assign",
            "Assign a material ID to material slots",
            "Says which material ID a material slot of a hair mesh shows in the 3D viewport. \
             A mesh with several materials has several slots (see mesh_list) and can show \
             several material IDs; one material ID may serve many slots. Without material the \
             assignment is removed and the slot is \"automatic\" again. Automatic slots show \
             the material IDs in turn: the distinct material names of the meshes in pbr_hair \
             are counted in scene order (slots of a mesh in file order); the first shows the \
             first material ID, the second the second, names beyond the number of material \
             IDs the first. The same material name shows the same material ID on every mesh; \
             assigned slots keep their place in the count. Without slot, all slots of the mesh are set. The assignment is \
             stored in the project by mesh name and slot name; it shows on meshes of the \
             group pbr_hair.",
            json!({
                "mesh": { "type": "string", "description": "Name of the mesh, see mesh_list." },
                "slot": { "type": "string", "description": "Name of the material slot, see mesh_list. Default: all slots of the mesh." },
                "material": { "type": "string",
                              "description": "Id or name of the material ID. Leave out to remove the assignment." },
            }),
            &["mesh"],
        ),
        // ---------------------------------------------------------------- cards
        tool(
            "card_add",
            "Add card",
            "Adds a card: the rectangle in UV space that corresponds to the UV island of one \
             hair card. Without frame it lies in the centre of the UV space of its material \
             ID. It gets one default strand unless with_strand is false. Answers with the ids \
             of the card and of its strand.",
            json!({
                "name": { "type": "string" },
                "material": material("the card goes into"),
                "frame": {
                    "type": "object",
                    "description": "Rectangle in document units (short side of the document = 1, y down): centre cx, cy; w = width across the hair; h = length from root to tip; rot in degrees clockwise (0: root at the top, tip at the bottom; -90: root on the left); mirror flips the content sideways. mesh_uvs returns ready-made frames for the UV islands of a mesh.",
                    "properties": {
                        "cx": { "type": "number" },
                        "cy": { "type": "number" },
                        "w": { "type": "number" },
                        "h": { "type": "number" },
                        "rot": { "type": "number" },
                        "mirror": { "type": "boolean" },
                    },
                    "required": ["cx", "cy", "w", "h"],
                },
                "with_strand": { "type": "boolean", "description": "Default true." },
            }),
            &[],
        ),
        tool(
            "card_set",
            "Set card properties",
            format!(
                "Sets properties of one or more cards; every given property is applied to all \
                 of them. The answer names under previous what each card held before. \
                 Properties: name, cx, cy (centre in document units), u, v (centre in \
                 UV 0–1 instead of cx / cy), w (width), h (length root to tip), rot (degrees), \
                 mirror, visible, open. Slider ranges: {}. When the size changes, strands with \
                 lock = true keep their size; the others scale with the card.",
                param_list(&ranges::CARD_PARAMS)
            ),
            json!({
                "ids": ids_schema("cards"),
                "props": { "type": "object", "description": "E.g. {\"u\": 0.25, \"rot\": -90}." },
            }),
            &["ids", "props"],
        ),
        tool(
            "card_delete",
            "Delete cards",
            "Deletes cards with everything in them (strands, custom splines, modifiers).",
            json!({ "ids": ids_schema("cards") }),
            &["ids"],
        ),
        tool(
            "card_mirror",
            "Mirror cards",
            "Mirrors cards sideways together with their content. Without mirror the state of \
             the last card in ids is toggled and applied to all.",
            json!({
                "ids": ids_schema("cards"),
                "mirror": { "type": "boolean" },
            }),
            &["ids"],
        ),
        // ---------------------------------------------------------------- custom splines
        tool(
            "spline_add",
            "Add custom spline",
            format!(
                "Adds a custom spline (a Bezier curve) to a card. Strands added to the spline \
                 follow the curve instead of a straight line. Without pts it starts as a \
                 straight line down the middle of the card. {POINTS_DOC} Answers with the id of the spline."
            ),
            json!({
                "card": { "type": "string", "description": "Id of the card." },
                "name": { "type": "string" },
                "pts": points_schema("Optional points, at least two."),
            }),
            &["card"],
        ),
        tool(
            "spline_set_points",
            "Set spline points",
            format!("Replaces all points of a custom spline. {POINTS_DOC}"),
            json!({
                "id": { "type": "string", "description": "Id of the custom spline." },
                "pts": points_schema("The new points, at least two."),
            }),
            &["id", "pts"],
        ),
        tool(
            "spline_delete",
            "Delete custom splines",
            "Deletes custom splines together with the strands on them.",
            json!({ "ids": ids_schema("custom splines") }),
            &["ids"],
        ),
        // ---------------------------------------------------------------- strands
        tool(
            "strand_add",
            "Add strand",
            "Adds a strand: a lock of hair that generates many splines. parent is the card or \
             the custom spline it goes into (a strand or modifier as parent puts it next to \
             that strand). props override the defaults; they are the strand properties that \
             strand_set describes (count, seed, pos, spread, offV, length, rot, thickRoot, \
             thickTip, colRoot, colTip, …). Answers with the id of the strand.",
            json!({
                "parent": node_ref_schema(
                    "Where the strand goes, e.g. {\"kind\": \"card\", \"id\": \"n1\"}.",
                    &node_kinds,
                ),
                "name": { "type": "string" },
                "props": { "type": "object",
                           "description": "E.g. {\"count\": 120, \"spread\": 0.6, \"colRoot\": \"#2b1a10\"}." },
            }),
            &["parent"],
        ),
        tool(
            "strand_set",
            "Set strand properties",
            format!(
                "Sets properties of one or more strands; every given property is applied to \
                 all of them. The answer names under previous what each strand held before \
                 (per id), so the old values need no extra call. For a before picture call \
                 render_3d before the change (or undo, render, redo). To see the change on the \
                 head call render_3d, in the texture render_preview. {}",
                strand_props_doc()
            ),
            json!({
                "ids": ids_schema("strands"),
                "props": { "type": "object", "description": "E.g. {\"count\": 300}." },
                "clamp_to_card": { "type": "boolean",
                                   "description": "Keep a strand whose position is set inside its card (default false)." },
            }),
            &["ids", "props"],
        ),
        tool(
            "strand_delete",
            "Delete strands",
            "Deletes strands together with their modifiers.",
            json!({ "ids": ids_schema("strands") }),
            &["ids"],
        ),
        // ---------------------------------------------------------------- modifiers
        tool(
            "modifier_add",
            "Add modifier",
            format!(
                "Appends a modifier to the stack of each given strand. Modifiers deform the \
                 splines of a strand and are applied from the top of the stack (index 0) down. \
                 props override the defaults. Answers with the ids of the new modifiers. \
                 Types and parameters (slider ranges, not limits): {}. For wave and frizz, pos \
                 and range limit the effect to a part of the strand (pos 0.5 with range 2 = \
                 the whole strand). Amplitudes are in card widths. Clump: the centres lie \
                 evenly across the strand (one clump: in the middle); centerRand moves them \
                 towards random places (1 = the centres of projects saved before this \
                 parameter existed, below 0 = towards the mirrored random places); translateX shifts all centres, -1 = left edge of the \
                 strand, 0 = middle, 1 = right edge; along the hair the pull follows the \
                 strength curve from strengthRoot through strengthPts to strengthTip, raised \
                 to the power bias (1 = as drawn). Each clump can go its own way: lengthRand \
                 ends the hairs of a clump earlier by a random share per clump, curveRand \
                 moves its strength curve along the length (each clump gathers at its own \
                 height), wander lets its centre sway (amplitude in card widths, growing from \
                 the root; wanderFreq = turns of the noise per hair length), colorVar gives \
                 its hairs a brightness and hue random in common (streaks: raise valVar or \
                 melaninVar of the strand to see them). A lock that fans out into pointed \
                 tails is a strand with fan above 1 and a clump with a strength curve that \
                 rises to 1, lengthRand and wander. Wave: per says what freq counts its \
                 periods along, 0 = each hair from its own root to its own tip, 1 = the \
                 length of the strand, 2 = the length of the card; with 1 or 2 hairs that \
                 start and end at different heights stay in step. Frizz: shared 1 lets all \
                 hairs follow the same noise. Cut: maxLen limits the length of a hair to a \
                 share of the strand length (1 = no limit); with rootEnd 100 on the strand \
                 that gives short hairs scattered over its length. Bend: beyond end the hair \
                 runs on straight; tighten above 0 turns the arc into a spiral that is \
                 tightest at end (a lock that rolls in), below 0 tightest at start. Slant \
                 gives every hair a slant of its own, straight to a place up to amount card \
                 widths beside its own, plus an arc of its own (bow, a share of amount); it \
                 belongs below the clumps of the stack. Contain keeps the \
                 hairs inside the box of the strand (its width and length), as the modifiers \
                 above it left them: mode 0 cuts a hair where it leaves the box and earlier by \
                 a random share (rand), mode 1 turns it in before the border so that it stays \
                 inside (soft: how far along the strand it gives way, 0 = a tight turn, 1 = a \
                 wide one; depth: how far it stays off the border where it comes closest, as \
                 a share of how far it would have left, 0 = it touches); margin keeps a strip \
                 along both edges free in both modes, as a share of half the strand width, \
                 and squeezes the strand into the rest; with rootMargin 0 the roots stay \
                 where they are and the hairs run into the margin from there; frame 1 takes \
                 the card as the box instead of the strand (also for a strand on a custom \
                 spline; the margin is then a share of half the card width). Every \
                 modifier also has a mask: {}; {} ({}: points between {} and {}, \
                 [{{\"t\": 0–1, \"v\": 0–1}}], empty = a straight line). The mask says which \
                 hairs the modifier acts on, by where their roots lie across the strand (0 = \
                 left edge, 1 = right edge): only hairs between maskLeft and maskRight, and \
                 across that window as much as the mask curve says (1 = in full, 0 = not at \
                 all), from curveLeft at the left end through curvePts to curveRight at the \
                 right end. Example for clump: {{\"count\": 1, \"curveLeft\": 1, \
                 \"curveRight\": 0}} gathers the left side and lets the clump widen to the \
                 right.",
                modifier_list(),
                param_list(&MASK_PARAMS),
                MASK_CURVE.key,
                MASK_CURVE.label,
                MASK_CURVE.start,
                MASK_CURVE.end
            ),
            json!({
                "strands": ids_schema("strands"),
                "kind": { "type": "string", "enum": modifier_tags(), "description": "Modifier type." },
                "props": { "type": "object", "description": "E.g. {\"amp\": 0.05, \"freq\": 2}." },
            }),
            &["strands", "kind"],
        ),
        tool(
            "modifier_set",
            "Set modifier parameters",
            "Sets parameters of one or more modifiers: the parameters of their type as \
             modifier_add lists them (e.g. strength and translateX for clump, amp and freq for \
             wave, angle for bend), curves as lists of points (curvePts of clump: \
             [{\"t\": 0.5, \"v\": 0.2}], [] = straight), and visible (a hidden modifier is \
             not applied). The answer names under previous what each modifier held before.",
            json!({
                "ids": ids_schema("modifiers"),
                "props": { "type": "object", "description": "E.g. {\"strength\": 0.8}." },
            }),
            &["ids", "props"],
        ),
        tool(
            "modifier_delete",
            "Delete modifiers",
            "Removes modifiers from the stacks of their strands. The strands themselves stay.",
            json!({ "ids": ids_schema("modifiers") }),
            &["ids"],
        ),
        tool(
            "modifier_move",
            "Move modifier in the stack",
            "Moves a modifier to another position in the stack of its strand. Index 0 is the \
             top and is applied first; an index beyond the end means the last position.",
            json!({
                "id": { "type": "string", "description": "Id of the modifier." },
                "index": { "type": "integer", "minimum": 0 },
            }),
            &["id", "index"],
        ),
        // ---------------------------------------------------------------- presets
        read_only(tool(
            "preset_list",
            "List presets",
            "Lists the presets of the program. Colour presets hold colour values of a strand \
             (root and tip colour, or with colorMode \"melanin\" the pigment: melanin, redness, \
             dye and tints; gradient, variation, specular level). Strand presets hold \
             the shape of a strand and its modifier stack, without placement and colour. \
             builtin marks the presets that came with the program; what the user changed \
             about those is stored in overrides_file, the user's own presets in file.",
            json!({}),
            &[],
        )),
        tool(
            "preset_apply",
            "Apply preset",
            "Applies a preset by name. A colour preset sets the colours of the target strands \
             and the way they are given (colorMode: a preset of root and tip colour switches \
             to \"colors\", a pigment preset to \"melanin\"); \
             a card or custom spline as target means all strands in it. A strand preset \
             replaces shape and modifiers of a target strand; on a card or custom spline it \
             adds a new strand with the preset's name (its id is in the answer).",
            json!({
                "kind": { "type": "string", "enum": ["color", "strand"] },
                "name": { "type": "string", "description": "Name of the preset, see preset_list." },
                "targets": {
                    "type": "array",
                    "minItems": 1,
                    "description": "Entries to apply it to, e.g. [{\"kind\": \"strand\", \"id\": \"n2\"}].",
                    "items": node_ref_schema("An outliner entry.", &node_kinds),
                },
            }),
            &["kind", "name", "targets"],
        ),
        tool(
            "preset_save",
            "Save preset",
            "Stores the colours (kind \"color\": the values of the strand's colorMode, so \
             either root and tip colour or the pigment) or the shape and modifiers (kind \
             \"strand\") of a strand as a preset of the program. Presets are not part of the project. \
             Without overwrite a new preset is added, also when one of that name exists. With \
             overwrite the preset called name takes the values and keeps its name and place \
             (\"Update Preset\" of the Color and Strand tabs); if there is none of that name, \
             a new one is added. The answer says which under updated, and under file where \
             the preset is stored: a changed built-in preset in the overrides file.",
            json!({
                "kind": { "type": "string", "enum": ["color", "strand"] },
                "strand": { "type": "string", "description": "Id of the strand to take the values from." },
                "name": { "type": "string", "description": "Name of the preset. Default: \"Preset N\" for colours, the strand's name for strands. Required with overwrite." },
                "overwrite": { "type": "boolean", "description": "Write over the preset of this name instead of adding a new one. Default false." },
            }),
            &["kind", "strand"],
        ),
        // ---------------------------------------------------------------- settings
        tool(
            "settings_copy",
            "Copy settings to other entries",
            format!(
                "Copies the settings of one entry to other entries of the same type, as one \
                 undo step: what Ctrl+Shift+C and Ctrl+Shift+V do in the window, without a \
                 clipboard. The targets keep their id, name, visibility, children and place. \
                 Strand to strands: shape and colour ({strand}); not the placement (pos, \
                 spread, offV, length, rot), not lock and ampK, not the modifiers. This also \
                 works between a strand in a card and a strand on a custom spline. Modifier to \
                 modifiers of the same type: all its parameters. Card to cards: {card} (not \
                 the position). Custom spline to custom splines: its points. Material ID to \
                 material IDs: {material}. Targets of another type are left alone and listed \
                 under skipped; if no target fits, the call fails and nothing changes. The \
                 answer has the copied values under settings. To paste values of your own, \
                 use command with {{\"cmd\": \"settings_paste\", \"settings\": {{\"of\": \
                 \"strand\", \"values\": {{…}}}}, \"targets\": […]}}.",
                strand = STRAND_SETTINGS.join(", "),
                card = CARD_SETTINGS.join(", "),
                material = MATERIAL_SETTINGS.join(", "),
            ),
            json!({
                "from": node_ref_schema(
                    "The entry to take the settings from, e.g. {\"kind\": \"strand\", \"id\": \"n2\"}. For a material ID, id is its id or its name.",
                    &entry_kinds,
                ),
                "to": {
                    "type": "array",
                    "minItems": 1,
                    "description": "The entries to write them to, e.g. [{\"kind\": \"strand\", \"id\": \"n5\"}].",
                    "items": node_ref_schema("An outliner entry or a material ID.", &entry_kinds),
                },
            }),
            &["from", "to"],
        ),
        // ---------------------------------------------------------------- visibility, undo
        tool(
            "set_visible",
            "Show or hide entries",
            "Shows or hides cards, strands, custom splines or modifiers. Hidden cards and \
             strands are not rendered and not baked; a hidden modifier is not applied.",
            json!({
                "kind": { "type": "string", "enum": node_kinds },
                "ids": ids_schema("entries of that kind"),
                "visible": { "type": "boolean" },
            }),
            &["kind", "ids", "visible"],
        ),
        tool(
            "undo",
            "Undo",
            "Takes back the last change of the project. Every changing tool call is one step.",
            json!({ "steps": steps }),
            &[],
        ),
        tool(
            "redo",
            "Redo",
            "Restores the change that the last undo took back.",
            json!({ "steps": steps }),
            &[],
        ),
        // ---------------------------------------------------------------- meshes
        tool(
            "mesh_import",
            "Import mesh",
            "Loads an FBX, glTF or GLB file into the 3D viewport. It replaces the scene that \
             was loaded before. The file is remembered in the project. Answers with the list \
             of meshes. Meshes are only a reference for placing cards and for judging the \
             hair in 3D; the program never writes meshes.",
            json!({
                "path": { "type": "string", "description": "Path of the mesh file." },
            }),
            &["path"],
        ),
        read_only(tool(
            "mesh_list",
            "List meshes",
            "Lists the meshes of the loaded scene with name, material slots, vertex and \
             triangle counts, bounds (smallest and largest corner in mesh units, y up: the \
             space of eye and target of render_3d), shading group (pbr_default or pbr_hair) \
             and visibility, and the hair shader controls of the project. For meshes of the group pbr_hair, slots says which material ID each \
             material slot shows (automatic: nothing assigned, the material IDs in turn, see \
             slot_assign; slot_assign changes that), where the slot lies (bounds) and cards: \
             the cards of that material ID the slot uses in the texture, each with the number \
             of triangles on it. That is how to find the strand to change for a place on the \
             head: the slot there, its cards, their strands (get_state).",
            json!({}),
            &[],
        )),
        tool(
            "mesh_shading_set",
            "Set the shading group of meshes",
            "Puts meshes of the scene into a shading group: pbr_hair draws them with the hair \
             shader and the textures of this project, pbr_default with the standard shader. \
             An imported mesh starts in pbr_default; the hair cards have to be named. The \
             groups are stored in the project by mesh name.",
            json!({
                "meshes": { "type": "array", "items": { "type": "string" }, "minItems": 1,
                            "description": "Names of the meshes, see mesh_list." },
                "shading": { "type": "string", "enum": ["pbr_default", "pbr_hair"] },
            }),
            &["meshes", "shading"],
        ),
        tool(
            "hair_set",
            "Set hair shader controls",
            format!(
                "Sets the controls of the hair shader in the 3D viewport; they are stored in \
                 the project. Numbers are pulled into their range. props: {}; unlit (true: \
                 hair black and unlit, to judge the silhouette).",
                param_list(&ranges::HAIR_PARAMS)
            ),
            json!({
                "props": { "type": "object", "description": "E.g. {\"roughness\": 0.2, \"unlit\": false}." },
            }),
            &["props"],
        ),
        read_only(tool(
            "mesh_uvs",
            "Get UV islands of a mesh",
            "Returns the UV islands of a mesh as oriented rectangles, for placing cards. Each \
             island has uv (four corners in UV 0–1: root-left, root-right, tip-right, \
             tip-left), quad (the same corners in document units) and frame (the card \
             rectangle that covers the island: pass it to card_add as frame, or pass the quads \
             to the command card_fit_to_island).",
            json!({
                "mesh": { "type": "string", "description": "Name of the mesh, see mesh_list." },
                "material": material("whose UV space the document units refer to"),
            }),
            &["mesh"],
        )),
        // ---------------------------------------------------------------- render, bake
        read_only(tool(
            "render_preview",
            "Render preview",
            "Renders the whole UV space of one material ID and returns it as a PNG image, so \
             that the result of the changes can be looked at. channel \"shaded\" (default) is albedo \
             with depth darkening; the others are the bake channels. quality \"render\" \
             (default) is identical to the bake; \"work\" and \"preview\" draw fewer splines \
             and are faster. With path the PNG is written to that file and the answer carries \
             a small preview of it (see inline). This is the flat texture; render_3d shows \
             the hair on the head.",
            json!({
                "channel": { "type": "string", "enum": display_channel_names() },
                "size": { "type": "integer", "minimum": 16, "maximum": 8192,
                          "description": "Long side in pixels (default 1024)." },
                "quality": { "type": "string", "enum": ["preview", "work", "render"] },
                "path": { "type": "string", "description": "Optional file to write the PNG to." },
                "inline": super::inline::schema(),
                "material": material("to render"),
            }),
            &[],
        )),
        read_only(tool(
            "render_3d",
            "Render 3D viewport",
            "Renders the 3D viewport as a PNG picture, without showing it: the mesh of the \
             project with the hair of this project on the meshes of the group pbr_hair, lit by \
             the environment of the project, exactly as the window shows it once it stands \
             still. Use it to look at the hair on the head. It changes neither the project nor \
             the window. It needs a mesh: the one of the window, or without a window the mesh \
             file the project names (project_open and mesh_import load it); without one the \
             call fails and says what to do.\n\n\
             CAMERA. Give view (a direction by name), or eye and target (a free camera), or \
             views (several pictures in one call). To see a side of the figure use view \
             figure_left or figure_right (its own left and right; there is no view left or \
             right). A named view is fitted to the visible meshes (frame); \
             distance below 1 moves closer (a close-up), focus aims the fitting at single \
             meshes, orbit_yaw and orbit_pitch turn the camera.\n\n\
             ANSWER. Per picture under images: shows (a sentence: which side of a figure that \
             faces +Z the picture shows; if the mesh faces another way, judge by the picture), \
             camera (eye, target, fov: pass these three as arguments to get the same picture \
             again; yaw and pitch are the absolute direction in degrees, yaw 0 = camera in \
             front on +Z, 90 = on +X, the figure's left; distance from eye to target), path, \
             inline. For the scene: bounds (min and max corner of the visible meshes in mesh \
             units, y up: the space eye and target are measured in), meshes (the visible \
             ones), mesh_file, environment, hair (the controls used), aa_pictures (how many \
             pictures were averaged for the anti-aliasing: 1, 16 or 64).\n\n\
             COLOURS. The hair shader lights the hair, so colours look brighter and glossier \
             than the values of a strand. To check the colours themselves use channel albedo \
             here, or render_preview for the flat texture.",
            json!({
                "path": { "type": "string",
                          "description": "PNG file to write (the folder must exist). A relative path counts from the folder the program was started in. Several views get the name of the view in the file name (shot.png becomes shot_front.png, shot_back.png). Without path the pictures are returned as images." },
                "inline": super::inline::schema(),
                "width": { "type": "integer", "minimum": 16, "maximum": 4096,
                           "description": "Width in pixels (default 1600)." },
                "height": { "type": "integer", "minimum": 16, "maximum": 4096,
                            "description": "Height in pixels (default 1000)." },
                "view": { "type": "string", "enum": ViewDirection::names(),
                          "description": "Camera direction by name; what each shows is said for a figure that faces +Z (y up), as the heads of the samples do. figure_left: the figure's own left side. figure_right: the figure's own right side. front: the face (camera on +Z). back: the back of the head (camera on -Z). three_quarter (default): the front and the figure's right side, slightly from above; what the window shows after loading. top: from above. There is no view left or right (as sides of the world they showed the opposite side of the figure): figure_left is the camera on +X, figure_right the camera on -X. current: the direction of the window's camera (without a window: three_quarter)." },
                "frame": { "type": "boolean",
                           "description": "Fit the visible meshes into the picture (default true), as the key F does in the window: they fill it up to a margin of 5 % and sit in its middle. false keeps the point the camera looks at and its distance: those of the window's camera, or of a freshly loaded scene. view current with frame false is exactly what the window shows." },
                "focus": { "type": "array", "minItems": 1,
                           "description": "What to fit into the picture instead of everything visible; all visible meshes are still drawn. Each entry is a mesh name (the whole mesh with all its material slots) or one material slot of a mesh: {\"mesh\": \"Hair_Fringe\", \"slot\": \"M_Hair_Fringe\"}. Use the slot form when a mesh holds more than the part you want (mesh_list gives the slots of a mesh and the bounds of each): a mesh named after the fringe may also carry side strips, and fitting the whole mesh then centres on something else. The fitted part fills the picture; with distance below 1 you get closer to its middle." },
                "orbit_yaw": { "type": "number", "minimum": -360, "maximum": 360,
                               "description": "Degrees the camera is turned around the vertical axis, added to view (positive: from the front towards +X, the figure's left)." },
                "orbit_pitch": { "type": "number", "minimum": -180, "maximum": 180,
                                 "description": "Degrees the camera is turned upwards, added to view." },
                "distance": { "type": "number", "minimum": 0.01, "maximum": 100,
                              "description": "Factor on the distance of the camera after fitting (default 1). Below 1 is a close-up of the MIDDLE of what was fitted: 0.5 shows about half of its height and width, the rest is cut off. With long hair the middle of the whole scene lies below the head; to get close to one part, fit that part with focus first. A tall subject fills a picture better with a tall format (width, height)." },
                "eye": { "type": "array", "items": { "type": "number" },
                         "description": "Position of a free camera as [x, y, z] in the units of the mesh, y up (see bounds in the answer of an earlier call, or in mesh_list). Needs target; not together with view, frame, focus, orbit_yaw, orbit_pitch or distance. The camera has no roll, and it cannot look straight down (its pitch ends at 88.8 degrees)." },
                "target": { "type": "array", "items": { "type": "number" },
                            "description": "The point a free camera looks at, [x, y, z]." },
                "fov": { "type": "number", "minimum": 1, "maximum": 150,
                         "description": "Vertical opening angle in degrees (default 45, the angle of the viewport)." },
                "light_yaw": { "type": "number", "minimum": -3600, "maximum": 3600,
                               "description": "Rotation of light and environment around the vertical axis in degrees, as with Alt + middle mouse button in the window. Default: the rotation of the window, 0 without a window." },
                "views": { "type": "array", "minItems": 1, "maxItems": 16,
                           "description": "Several pictures in one call, at most 16. Each entry is a view name (\"front\") or an object with a camera of its own: name (for the file name), view, frame, orbit_yaw, orbit_pitch, distance, or eye and target, and fov, light_yaw. What an entry does not say is taken from the arguments of the call. Not together with view, eye or target. Good for before/after: the same views give the same cameras." },
                "aa": { "type": "string", "enum": AntiAliasing3d::names(),
                        "description": "Anti-aliasing of the standing picture: off = one plain frame (grainy hair), standard (default) = 16 pictures averaged, high = 64, as in the window." },
                "channel": { "type": "string", "enum": channel_3d_names(),
                             "description": "What the hair cards show. shaded (default): the lit hair. The others show one hair map without light: albedo = the hair colour as it is in the texture, alpha = white where there is hair, spec = the specular map, depth = light in front and dark at the back, direction = the flow of the hair as colours, roottip = black at the root to white at the tip, id = one grey value per single hair. Other meshes stay shaded." },
                "hair": { "type": "object",
                          "description": "Hair shader controls for this call only, e.g. {\"unlit\": true} (hair black: the silhouette) or {\"roughness\": 0.2}; the same keys as the props of hair_set, which changes them in the project." },
                "background": { "type": "string",
                                "description": "What lies behind the scene: viewport (default, the grey gradient of the window), transparent (PNG with alpha) or a colour as #rrggbb. The environment itself is never visible, as in the window." },
                "meshes": { "type": "array", "minItems": 1,
                            "description": "Show only these, the rest is not drawn. Each entry is a mesh name (the whole mesh, names as in mesh_list) or one material slot of a mesh: {\"mesh\": \"Hair_Fringe\", \"slot\": \"M_Hair_Fringe\"}; of a mesh that is only named with slots the other slots are left out. Example, only the fringe on the head: [\"SM_Head\", {\"mesh\": \"Hair_Fringe\", \"slot\": \"M_Hair_Fringe\"}]. frame fits what is drawn; bounds in the answer is the box around it. Default: what the window shows, without a window all meshes." },
            }),
            &[],
        )),
        tool(
            "bake",
            "Bake",
            "Bakes all channels that are switched on, with the bake settings of the project \
             (resolution, supersampling, padding, channels), for the material IDs that are \
             ticked for the bake (material_list: bake) or with material for exactly that one, \
             ticked or not. Each material ID is a texture set of its own, in the size of \
             its layout. The arguments override single settings for this call only; to store \
             settings in the project use the command bake_set. Writes no files: export does \
             that. Answers with one entry per material ID in materials.",
            Value::Object(with_material(
                bake_override_properties(&["res", "ss", "pad", "ch"]),
                "Id or name of the material ID to bake. Default: the ticked ones.",
            )),
            &[],
        ),
        tool(
            "export",
            "Export textures",
            "Writes the baked channels as texture files to the output folder and answers with \
             the list of written files. Bakes first if necessary. Uses the bake settings of \
             the project (folder out, name pattern, format, packing, suffix per channel); the \
             arguments override single settings for this call only. Every ticked material \
             ID gets its own files (with material: exactly that one); its name is always \
             part of the file names ({id} in the pattern, added in front of the suffix if \
             the pattern does not have it).",
            Value::Object(with_material(
                bake_override_properties(&[
                    "res", "ss", "pad", "ch", "fmt", "pack", "out", "pattern", "suffix",
                ]),
                "Id or name of the material ID to export. Default: the ticked ones.",
            )),
            &[],
        ),
        // ---------------------------------------------------------------- everything else
        tool(
            "command",
            "Run core command",
            format!(
                "Runs any command of the FastHairStrand core, for everything the other tools \
                 do not cover (rename, duplicate, rotate, fit to UV island, edit single spline \
                 points, move strands between cards, store bake settings, …). A command is a \
                 JSON object with \"cmd\" and its fields, e.g. {{\"cmd\": \"rename\", \"kind\": \
                 \"card\", \"id\": \"n1\", \"name\": \"Fringe\"}} or {{\"cmd\": \"bake_set\", \
                 \"props\": {{\"res\": 2048}}}}. A wrong or incomplete command is answered \
                 with the name of the missing field. Pass one command, or commands for \
                 several that succeed or fail together and are one undo step. Commands: {}.",
                COMMAND_NAMES.join(", ")
            ),
            json!({
                "command": { "type": "object", "description": "One command." },
                "commands": { "type": "array", "minItems": 1, "items": { "type": "object" },
                              "description": "Several commands as one undo step." },
            }),
            &[],
        ),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use fhs_core::Command;

    #[test]
    fn the_core_knows_every_listed_command() {
        for name in COMMAND_NAMES {
            // A known command either parses or misses a field; an unknown one is reported as
            // an unknown variant.
            if let Err(e) = serde_json::from_value::<Command>(json!({ "cmd": name })) {
                let text = e.to_string();
                assert!(text.contains("missing field"), "{name}: {text}");
            }
        }
        let unknown = serde_json::from_value::<Command>(json!({ "cmd": "no_such_command" }))
            .unwrap_err()
            .to_string();
        // The core's own list of names must be the one advertised here.
        for name in COMMAND_NAMES {
            assert!(
                unknown.contains(&format!("`{name}`")),
                "{name} missing in: {unknown}"
            );
        }
        assert_eq!(unknown.matches('`').count(), 2 * (COMMAND_NAMES.len() + 1));
    }

    #[test]
    fn tools_are_well_formed() {
        let tools = all_tools();
        let mut names: Vec<&str> = tools.iter().map(|t| t.name).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), tools.len(), "tool names are unique");
        for tool in &tools {
            assert!(tool.description.len() > 40, "{}", tool.name);
            assert!(!tool.title.is_empty());
            assert_eq!(tool.input_schema["type"], "object");
            assert_eq!(tool.input_schema["additionalProperties"], false);
            let properties = tool.input_schema["properties"].as_object().unwrap();
            for required in tool.input_schema["required"].as_array().unwrap() {
                assert!(
                    properties.contains_key(required.as_str().unwrap()),
                    "{}: {required}",
                    tool.name
                );
            }
        }
    }

    #[test]
    fn descriptions_take_ranges_from_the_core() {
        let tools = all_tools();
        let find = |name: &str| tools.iter().find(|t| t.name == name).unwrap();
        assert!(find("strand_set")
            .description
            .contains("count (Splines, 1–4500, default 200)"));
        assert!(find("modifier_add")
            .description
            .contains("\"bend\" (Bend): angle (Angle °, -360–360, default 10)"));
        let clump = &find("modifier_add").description;
        for part in [
            "translateX (Translate X, -1–1, default 0)",
            "centerRand (Center random, -1–1, default 0)",
            "strengthPts (Strength curve: points between strengthRoot and strengthTip",
            "maskLeft (Mask left, 0–1, default 0)",
            "curvePts (Mask curve: points between curveLeft and curveRight",
            "-1 = left edge of the strand, 0 = middle, 1 = right edge",
            "\"contain\" (Contain): mode (Mode: 0 = Cut, 1 = Bend, default 0); rand (Cut random",
            "margin (Margin, 0–1, default 0)",
            "margin keeps a strip along both edges free in both modes",
            "depth (Bend depth, 0–1, default 0.15)",
            "rootMargin (Margin at root: 0 = Off, 1 = On, default 1)",
            "with rootMargin 0 the roots stay where they are",
            "shared (Shared noise, 0–1, default 0)",
            "end (End, 0–1, default 1)",
            "freqRand (Freq random, 0–1, default 0)",
            "per (Periods per: 0 = Hair, 1 = Strand, 2 = Card, default 0)",
            "lengthRand (Length random, 0–1, default 0)",
            "colorVar (Clump color, 0–1, default 0)",
            "maxLen (Max length, 0.02–1, default 1)",
            "tighten (Tighten, -1–1, default 0)",
            "frame (Frame: 0 = Strand, 1 = Card, default 0)",
            "\"slant\" (Slant): amount (Amount, 0–1, default 0.2); bow (Bow, 0–1, default 0.3)",
        ] {
            assert!(clump.contains(part), "{part}");
        }
        assert_eq!(
            clump.matches("maskLeft (").count(),
            1,
            "the mask is described once"
        );
        assert_eq!(
            find("modifier_add").input_schema["properties"]["kind"]["enum"],
            json!([
                "clump", "wave", "frizz", "flyaway", "cut", "taper", "bend", "contain", "slant"
            ])
        );
        assert_eq!(
            find("render_preview").input_schema["properties"]["channel"]["enum"][0],
            "shaded"
        );
    }
}
