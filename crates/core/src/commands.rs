//! Commands: every change of a project goes through [`apply`].
//!
//! The same commands serve the GUI and the MCP server (`MCP-3`), so their names and
//! parameters are meant to stay stable. A command serialises to JSON as
//! `{"cmd": "strand_set", "ids": ["n2"], "props": {"count": 300}}`.
//!
//! Properties are set through JSON objects (`props`) with the field names of the project
//! file, so one command covers every field and any number of targets (`IN-4`). The allowed
//! keys per kind are listed in [`CARD_PROPS`], [`STRAND_PROPS`], [`SPLINE_PROPS`],
//! [`POINT_PROPS`], [`DOC_PROPS`], [`MATERIAL_PROPS`], [`BAKE_PROPS`] and [`HAIR_PROPS`];
//! modifiers take the keys of their type (`ModifierType::params`) plus `visible`.
//!
//! Cards, strands, custom splines and modifiers are addressed by their ids, which are unique
//! in the whole project, whatever material ID they lie in. Commands that need a material ID
//! (`card_add`, `paste` of cards, `document_set` with a layout) take it as an optional
//! `material` (its id or its name) and work on the first one without it.
//!
//! [`apply`] changes the project in place and may leave it partly changed when it returns an
//! error. [`crate::editor::Editor`] wraps it with rollback and undo.

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::clipboard::Clipboard;
use crate::color::parse_hex_color;
use crate::geom::{
    clamp_to_card, group_box_of_frames, group_resize, group_scale, norm_rot, relock,
    set_strand_box, strand_box, BoxFrame, Edge,
};
use crate::ids::IdAlloc;
use crate::model::{
    Card, CustomSpline, Interpolation, Material, MeshShading, Modifier, ModifierLoc, ModifierType,
    NodeKind, NodeRef, Orient, Project, SplineLoc, SplinePoint, Strand, StrandLoc,
};
use crate::naming::{copy_name, material_copy_name, MARKER_SPACE, MARKER_UNDERSCORE};
use crate::presets::{ColorValues, StrandShape};
use crate::settings::{Settings, SettingsKind};
use crate::snap::{island_frame, nearest_island, IslandQuad};
use crate::spline::{self, Handle};

/// A set of properties: field name of the project file → new value.
pub type Props = Map<String, Value>;

/// Properties of a card. `u` and `v` are the location in UV (0–1 over the whole texture)
/// instead of `cx`, `cy` in document units.
pub const CARD_PROPS: [&str; 11] = [
    "name", "cx", "cy", "w", "h", "rot", "mirror", "visible", "open", "u", "v",
];
/// Properties of a strand.
pub const STRAND_PROPS: [&str; 36] = [
    "name",
    "visible",
    "open",
    "lock",
    "count",
    "seed",
    "pos",
    "spread",
    "fan",
    "offV",
    "length",
    "rot",
    "ampK",
    "rootEnd",
    "tipStart",
    "rootBias",
    "tipBias",
    "thickRoot",
    "thickTip",
    "thickRand",
    "thickPts",
    "colRoot",
    "colTip",
    "gradPos",
    "gradLen",
    "valVar",
    "hueVar",
    "spec",
    "colorMode",
    "melanin",
    "redness",
    "dye",
    "tintRoot",
    "tintTip",
    "melaninVar",
    "saturation",
];
/// Properties of a custom spline (its points have their own commands).
pub const SPLINE_PROPS: [&str; 3] = ["name", "visible", "open"];
/// Properties of a spline point. `tangentAngle` (degrees, 90 = along the card towards the
/// tip), `tangentIn` and `tangentOut` (handle lengths in card lengths) are the values of the
/// Spline tab.
pub const POINT_PROPS: [&str; 10] = [
    "u",
    "v",
    "iu",
    "iv",
    "ou",
    "ov",
    "corner",
    "tangentAngle",
    "tangentIn",
    "tangentOut",
];
/// Properties of the document. `ratio` and `orient` are the layout of a material ID (the
/// one named by the command, otherwise the first); they are kept here so that calls written
/// for projects with one UV space still work. `adaptive` and `steps` are the interpolation of
/// the hair splines (`DOC-6`).
pub const DOC_PROPS: [&str; 5] = ["ratio", "orient", "grid", "adaptive", "steps"];
/// Properties of a material ID (`MAT-1`, `MAT-3`).
pub const MATERIAL_PROPS: [&str; 5] = ["name", "ratio", "orient", "open", "bake"];
/// Properties of the bake settings. `ch` and `suffix` are objects per channel and are merged,
/// so `{"ch": {"ao": false}}` switches one channel.
pub const BAKE_PROPS: [&str; 9] = [
    "res", "ss", "pad", "fmt", "pack", "out", "pattern", "ch", "suffix",
];
/// Controls of the hair shader (`scene.hair`). The numbers are clamped to
/// `ranges::HAIR_PARAMS`.
pub const HAIR_PROPS: [&str; 6] = [
    "scatter",
    "specular",
    "roughness",
    "tangent",
    "backlit",
    "unlit",
];

pub use crate::model::MIN_CARD_SIZE;

fn yes() -> bool {
    true
}

/// A card and its new rectangle.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CardFrame {
    pub id: String,
    pub frame: BoxFrame,
}

/// A strand and its new box in card-local units.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StrandBox {
    pub id: String,
    pub frame: BoxFrame,
    /// New `ampK`, e.g. scaled along with the width by the Scale tool.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub amp_k: Option<f64>,
}

/// A material slot of a mesh in the 3D viewport, by the names the scene file gives them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SlotRef {
    pub mesh: String,
    pub slot: String,
}

impl SlotRef {
    pub fn new(mesh: impl Into<String>, slot: impl Into<String>) -> Self {
        Self {
            mesh: mesh.into(),
            slot: slot.into(),
        }
    }
}

/// A change of the project.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "cmd", rename_all = "snake_case")]
pub enum Command {
    /// Sets document properties ([`DOC_PROPS`]). `ratio` and `orient` go to the material ID
    /// `material`, without one to the first.
    DocumentSet {
        props: Props,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        material: Option<String>,
    },
    /// Adds a material ID (`MAT-1`): a texture set with its own UV space. Without a layout it
    /// is square; `index` is its place in the outliner (default: at the end).
    MaterialAdd {
        #[serde(default)]
        name: Option<String>,
        #[serde(default)]
        ratio: Option<f64>,
        #[serde(default)]
        orient: Option<Orient>,
        #[serde(default)]
        index: Option<usize>,
    },
    /// Sets properties of material IDs ([`MATERIAL_PROPS`]): name and layout (`MAT-3`).
    MaterialSet { ids: Vec<String>, props: Props },
    /// Deletes material IDs with their cards. At least one has to remain. Slots that showed
    /// a deleted one fall back to the first ("automatic").
    MaterialDelete { ids: Vec<String> },
    /// Moves a material ID to a position in the outliner (0 = top).
    MaterialMove { id: String, index: usize },
    /// Duplicates material IDs with their cards; each copy is placed behind its original.
    MaterialDuplicate { ids: Vec<String> },
    /// Moves cards into a material ID (`MAT-2`), to `index` among its cards or to the end.
    /// Also reorders cards inside their material ID. A card that changes to a UV space of
    /// another size keeps its place in UV.
    CardMove {
        ids: Vec<String>,
        material: String,
        #[serde(default)]
        index: Option<usize>,
    },
    /// Assigns a material ID to material slots of meshes (`MAT-5`); without `material` the
    /// slots go back to "automatic" (the material IDs in turn, `Project::shown_materials`).
    SlotAssign {
        slots: Vec<SlotRef>,
        #[serde(default)]
        material: Option<String>,
    },
    /// Sets bake settings ([`BAKE_PROPS`]).
    BakeSet { props: Props },
    /// Sets the scene file shown in the 3D viewport. Another file starts with all its meshes
    /// in PBR-Default (`3D-3`); the same file name keeps the shading groups.
    SceneSet { mesh_file: String },
    /// Sets the environment of the 3D viewport (`DOC-3`): a file name of the `hdri` folder,
    /// empty for the built-in studio.
    SceneEnvironmentSet { hdri: String },
    /// Puts meshes of the scene into a shading group (`3D-3`), by mesh name.
    MeshShadingSet {
        meshes: Vec<String>,
        shading: MeshShading,
    },
    /// Sets controls of the hair shader ([`HAIR_PROPS`], `3D-6`).
    HairSet { props: Props },
    /// Replaces the whole project (File → New / Open as an undoable step).
    ProjectReplace { project: Box<Project> },

    /// Adds a card to a material ID (default: the first), by default in the centre of its
    /// UV space and with one strand.
    CardAdd {
        #[serde(default)]
        name: Option<String>,
        #[serde(default)]
        frame: Option<BoxFrame>,
        #[serde(default = "yes")]
        with_strand: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        material: Option<String>,
    },
    /// Sets properties of cards ([`CARD_PROPS`]). A change of size keeps locked strands.
    CardSet { ids: Vec<String>, props: Props },
    /// Mirrors cards. Without `mirror` the state of the last card is toggled for all.
    CardMirror {
        ids: Vec<String>,
        #[serde(default)]
        mirror: Option<bool>,
    },
    /// Rotates cards by an angle in degrees (the ±90° buttons).
    CardRotate { ids: Vec<String>, degrees: f64 },
    /// Puts each card on the UV island whose centre is nearest (`OBJ-3`).
    CardFitToIsland {
        ids: Vec<String>,
        islands: Vec<IslandQuad>,
    },
    /// Sets the rectangles of cards (move, rotate, scale and edit drags). Where the size
    /// changes, locked strands keep their place in the document.
    CardTransform { frames: Vec<CardFrame> },
    /// Scales cards as a group about the centre of their common frame (`UV-9`).
    CardScaleGroup { ids: Vec<String>, factor: f64 },
    /// Moves an edge by `delta` along its outward normal (`UV-8`). One card: its own edge.
    /// Several cards: the edge of their common frame, the cards follow as a group.
    CardResize {
        ids: Vec<String>,
        edge: Edge,
        delta: f64,
        #[serde(default)]
        symmetric: bool,
    },

    /// Adds a custom spline to a card.
    SplineAdd {
        card: String,
        #[serde(default)]
        name: Option<String>,
        #[serde(default)]
        pts: Option<Vec<SplinePoint>>,
    },
    /// Sets properties of custom splines ([`SPLINE_PROPS`]).
    SplineSet { ids: Vec<String>, props: Props },
    /// Replaces the points of a spline (at least two).
    SplineSetPoints { id: String, pts: Vec<SplinePoint> },
    /// Inserts a point without changing the shape (double-click on the curve).
    SplineInsertPoint { id: String, seg: usize, t: f64 },
    /// Appends a point at the tip (Ctrl+click). `u`, `v` in card units.
    SplineAppendPoint { id: String, u: f64, v: f64 },
    /// Deletes points; at least two must remain.
    SplineDeletePoints { id: String, indices: Vec<usize> },
    /// Sets properties of points ([`POINT_PROPS`]).
    SplineSetPointProps {
        id: String,
        indices: Vec<usize>,
        props: Props,
        #[serde(default)]
        clamp_to_card: bool,
    },
    /// Smooth tangents for the given points, or for all without `indices`.
    SplineAutoTangents {
        id: String,
        #[serde(default)]
        indices: Option<Vec<usize>>,
    },
    /// Straight line from the first to the last point.
    SplineStraighten { ids: Vec<String> },
    /// Swaps root and tip.
    SplineReverse { ids: Vec<String> },
    /// Moves whole splines by a vector in card units.
    SplineTranslate { ids: Vec<String>, du: f64, dv: f64 },

    /// Adds a strand. `parent` is a card or a custom spline (or a strand or modifier, then
    /// the new strand goes next to it). `props` override the defaults ([`STRAND_PROPS`]).
    StrandAdd {
        parent: NodeRef,
        #[serde(default)]
        name: Option<String>,
        #[serde(default)]
        props: Props,
    },
    /// Sets properties of strands ([`STRAND_PROPS`]). With `clamp_to_card` (Border snapping) a
    /// strand whose position is set stays inside its card.
    StrandSet {
        ids: Vec<String>,
        props: Props,
        #[serde(default)]
        clamp_to_card: bool,
    },
    /// Moves strands in the outliner: into a card, onto a custom spline or behind another
    /// strand (`OBJ-9`).
    StrandMove { ids: Vec<String>, target: NodeRef },
    /// Centres strands in their card or on their spline.
    StrandCenter { ids: Vec<String> },
    /// Makes strands fill the card width.
    StrandFitU { ids: Vec<String> },
    /// Makes strands fill the card length or the whole spline.
    StrandFitV { ids: Vec<String> },
    /// Sets the boxes of strands in card-local units (move, rotate, scale and edit drags).
    StrandSetBoxes {
        boxes: Vec<StrandBox>,
        #[serde(default)]
        clamp_to_card: bool,
    },

    /// Adds a modifier of the given type (`"wave"`, `"bend"`, …) to each strand.
    ModifierAdd {
        strands: Vec<String>,
        kind: String,
        #[serde(default)]
        props: Props,
    },
    /// Sets parameters of modifiers.
    ModifierSet { ids: Vec<String>, props: Props },
    /// Moves a modifier to a position in its stack (0 = top, applied first).
    ModifierMove { id: String, index: usize },

    /// Deletes cards, strands, custom splines or modifiers.
    Delete { kind: NodeKind, ids: Vec<String> },
    /// Duplicates entries; each copy is placed behind its original.
    Duplicate { kind: NodeKind, ids: Vec<String> },
    /// Renames a card, strand or custom spline.
    Rename {
        kind: NodeKind,
        id: String,
        name: String,
    },
    /// Shows or hides entries. A hidden modifier is not applied.
    SetVisible {
        kind: NodeKind,
        ids: Vec<String>,
        visible: bool,
    },
    /// Shows everything that is hidden (Alt+H).
    ShowAll,

    /// Pastes the clipboard (`OBJ-10`): modifiers into the target strands, strands into the
    /// target cards or splines, splines into the target cards, cards as new cards of the
    /// material ID `material` (default: the first).
    ///
    /// A pasted card is a copy: its name gets one copy marker ([`crate::naming`]) and it is
    /// set off a little from its original. With `moved` the clipboard holds what was cut
    /// (cut and paste is a move): cards keep their name and their place.
    Paste {
        clipboard: Clipboard,
        #[serde(default)]
        targets: Vec<NodeRef>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        material: Option<String>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        moved: bool,
    },
    /// Applies colour values to strands; a card or spline target means all its strands.
    PresetApplyColor {
        values: ColorValues,
        targets: Vec<NodeRef>,
    },
    /// Applies a strand preset: a strand target takes over shape and modifiers, a card or
    /// spline target gets a new strand with the preset's name.
    PresetApplyStrand {
        name: String,
        shape: StrandShape,
        targets: Vec<NodeRef>,
    },
    /// Writes copied settings over entries of the same kind (`OBJ-12`): strand → strands,
    /// modifier → modifiers of the same type, card → cards, custom spline → custom splines;
    /// the settings of a material ID go to `materials` (ids or names). Name, visibility,
    /// children and place of the targets stay ([`crate::settings`]).
    ///
    /// Targets of another kind are left alone and listed in [`Outcome::skipped`]; if no
    /// target fits, the command fails and says what the settings come from. `materials` is
    /// only for the settings of a material ID.
    SettingsPaste {
        settings: Settings,
        #[serde(default)]
        targets: Vec<NodeRef>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        materials: Vec<String>,
    },
}

impl Command {
    /// Sets one property of cards.
    pub fn card_set(ids: &[&str], key: &str, value: impl Into<Value>) -> Self {
        Command::CardSet {
            ids: owned(ids),
            props: one(key, value),
        }
    }

    /// Sets one property of material IDs (`"name"`, `"ratio"`, `"orient"`, `"open"`).
    pub fn material_set(ids: &[&str], key: &str, value: impl Into<Value>) -> Self {
        Command::MaterialSet {
            ids: owned(ids),
            props: one(key, value),
        }
    }

    /// Sets one property of strands.
    pub fn strand_set(ids: &[&str], key: &str, value: impl Into<Value>) -> Self {
        Command::StrandSet {
            ids: owned(ids),
            props: one(key, value),
            clamp_to_card: false,
        }
    }

    /// Sets one parameter of modifiers.
    pub fn modifier_set(ids: &[&str], key: &str, value: impl Into<Value>) -> Self {
        Command::ModifierSet {
            ids: owned(ids),
            props: one(key, value),
        }
    }

    pub fn delete(kind: NodeKind, ids: &[&str]) -> Self {
        Command::Delete {
            kind,
            ids: owned(ids),
        }
    }

    pub fn duplicate(kind: NodeKind, ids: &[&str]) -> Self {
        Command::Duplicate {
            kind,
            ids: owned(ids),
        }
    }

    pub fn set_visible(kind: NodeKind, ids: &[&str], visible: bool) -> Self {
        Command::SetVisible {
            kind,
            ids: owned(ids),
            visible,
        }
    }
}

fn owned(ids: &[&str]) -> Vec<String> {
    ids.iter().map(|s| (*s).to_owned()).collect()
}

fn one(key: &str, value: impl Into<Value>) -> Props {
    let mut m = Map::new();
    m.insert(key.to_owned(), value.into());
    m
}

/// Why a command could not be applied.
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum CommandError {
    #[error("{} \"{id}\" does not exist", kind.label())]
    NotFound { kind: NodeKind, id: String },
    #[error("material ID \"{0}\" does not exist")]
    NoMaterial(String),
    #[error("{0}")]
    Invalid(String),
}

fn invalid(msg: impl Into<String>) -> CommandError {
    CommandError::Invalid(msg.into())
}

/// What a command did.
#[derive(Debug, Clone, PartialEq, Default, Serialize)]
pub struct Outcome {
    /// Entries the command created (top level only: a pasted card, not its strands).
    pub created: Vec<NodeRef>,
    /// The selection the mockup shows after this command, if it changes it: the new entries
    /// after add, paste and duplicate; the parent strands after deleting modifiers; nothing
    /// after deleting anything else.
    pub selection: Option<Vec<NodeRef>>,
    /// Ids of the material IDs the command created.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub materials: Vec<String>,
    /// Targets the command left alone because they are of another kind than what it brings
    /// (`SettingsPaste`).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub skipped: Vec<NodeRef>,
}

impl Outcome {
    fn none() -> Self {
        Self::default()
    }

    fn created(kind: NodeKind, ids: Vec<String>) -> Self {
        let nodes: Vec<NodeRef> = ids.into_iter().map(|id| NodeRef::new(kind, id)).collect();
        Self {
            created: nodes.clone(),
            selection: Some(nodes),
            ..Self::default()
        }
    }

    /// Nothing created, but the selection changes.
    fn select(nodes: Vec<NodeRef>) -> Self {
        Self {
            selection: Some(nodes),
            ..Self::default()
        }
    }
}

fn not_found(kind: NodeKind, id: &str) -> CommandError {
    CommandError::NotFound {
        kind,
        id: id.to_owned(),
    }
}

/// Index of a material ID given by its id or its name.
fn need_material(p: &Project, key: &str) -> Result<usize, CommandError> {
    p.material_by_id_or_name(key)
        .ok_or_else(|| CommandError::NoMaterial(key.to_owned()))
}

/// The material ID a command names, or the first one.
fn material_or_first(p: &Project, key: &Option<String>) -> Result<usize, CommandError> {
    match key {
        Some(key) => need_material(p, key),
        None if p.materials.is_empty() => Err(invalid("The project has no material ID.")),
        None => Ok(0),
    }
}

/// Material index and card index.
fn need_card(p: &Project, id: &str) -> Result<(usize, usize), CommandError> {
    p.materials
        .iter()
        .enumerate()
        .find_map(|(mi, m)| Some((mi, m.card_index(id)?)))
        .ok_or_else(|| not_found(NodeKind::Card, id))
}

fn need_strand(p: &Project, id: &str) -> Result<(usize, StrandLoc), CommandError> {
    p.materials
        .iter()
        .enumerate()
        .find_map(|(mi, m)| Some((mi, m.find_strand(id)?)))
        .ok_or_else(|| not_found(NodeKind::Strand, id))
}

fn need_spline(p: &Project, id: &str) -> Result<(usize, SplineLoc), CommandError> {
    p.materials
        .iter()
        .enumerate()
        .find_map(|(mi, m)| Some((mi, m.find_spline(id)?)))
        .ok_or_else(|| not_found(NodeKind::Spline, id))
}

fn need_modifier(p: &Project, id: &str) -> Result<(usize, ModifierLoc), CommandError> {
    p.materials
        .iter()
        .enumerate()
        .find_map(|(mi, m)| Some((mi, m.find_modifier(id)?)))
        .ok_or_else(|| not_found(NodeKind::Modifier, id))
}

fn card_mut<'a>(p: &'a mut Project, id: &str) -> Result<&'a mut Card, CommandError> {
    let (mi, ci) = need_card(p, id)?;
    Ok(&mut p.materials[mi].cards[ci])
}

/// The card of a custom spline and the index of the spline in it.
fn spline_card_mut<'a>(
    p: &'a mut Project,
    id: &str,
) -> Result<(&'a mut Card, usize), CommandError> {
    let (mi, loc) = need_spline(p, id)?;
    Ok((&mut p.materials[mi].cards[loc.card], loc.index))
}

fn spline_mut<'a>(p: &'a mut Project, id: &str) -> Result<&'a mut CustomSpline, CommandError> {
    let (card, index) = spline_card_mut(p, id)?;
    Ok(&mut card.splines[index])
}

fn strand_mut<'a>(p: &'a mut Project, id: &str) -> Result<&'a mut Strand, CommandError> {
    let (mi, loc) = need_strand(p, id)?;
    Ok(p.materials[mi].strand_at_mut(loc))
}

fn modifier_mut<'a>(p: &'a mut Project, id: &str) -> Result<&'a mut Modifier, CommandError> {
    let (mi, loc) = need_modifier(p, id)?;
    Ok(&mut p.materials[mi].strand_at_mut(loc.strand).mods[loc.index])
}

fn need_node(p: &Project, node: &NodeRef) -> Result<(), CommandError> {
    if p.contains(node) {
        Ok(())
    } else {
        Err(not_found(node.kind, &node.id))
    }
}

fn check_keys(props: &Props, allowed: &[&str], what: &str) -> Result<(), CommandError> {
    match props.keys().find(|k| !allowed.contains(&k.as_str())) {
        Some(k) => Err(invalid(format!(
            "{what} has no property \"{k}\" (known: {})",
            allowed.join(", ")
        ))),
        None => Ok(()),
    }
}

/// Writes `props` over the JSON form of `target` and reads it back, so every value is checked
/// by the same rules as a project file.
fn patch<T: Serialize + DeserializeOwned>(
    target: &mut T,
    props: &Props,
    what: &str,
) -> Result<(), CommandError> {
    if props.is_empty() {
        return Ok(());
    }
    let Ok(Value::Object(mut map)) = serde_json::to_value(&*target) else {
        return Err(invalid(format!("{what} cannot be edited")));
    };
    for (k, v) in props {
        map.insert(k.clone(), v.clone());
    }
    *target =
        serde_json::from_value(Value::Object(map)).map_err(|e| invalid(format!("{what}: {e}")))?;
    Ok(())
}

fn number(props: &Props, key: &str) -> Result<Option<f64>, CommandError> {
    match props.get(key) {
        None => Ok(None),
        Some(v) => v
            .as_f64()
            .map(Some)
            .ok_or_else(|| invalid(format!("\"{key}\" must be a number, found {v}"))),
    }
}

/// The last component of two paths is the same file name (case ignored, `/` or `\\`).
fn same_file_name(a: &str, b: &str) -> bool {
    let name = |path: &str| {
        path.rsplit(['/', '\\'])
            .next()
            .unwrap_or_default()
            .to_lowercase()
    };
    !a.trim().is_empty() && name(a) == name(b)
}

fn without(props: &Props, keys: &[&str]) -> Props {
    props
        .iter()
        .filter(|(k, _)| !keys.contains(&k.as_str()))
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect()
}

/// Where strands can live: straight in a card or on one of its custom splines.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Host {
    material: usize,
    card: usize,
    spline: Option<usize>,
}

impl Host {
    fn of_strand(material: usize, loc: StrandLoc) -> Self {
        Self {
            material,
            card: loc.card,
            spline: loc.spline,
        }
    }

    fn card(self, p: &mut Project) -> &mut Card {
        &mut p.materials[self.material].cards[self.card]
    }

    fn strands(self, p: &mut Project) -> &mut Vec<Strand> {
        let card = self.card(p);
        match self.spline {
            Some(si) => &mut card.splines[si].strands,
            None => &mut card.strands,
        }
    }

    /// Expands the outliner rows so that the strands are visible.
    fn open(self, p: &mut Project) {
        p.materials[self.material].open = true;
        let card = self.card(p);
        card.open = true;
        if let Some(si) = self.spline {
            card.splines[si].open = true;
        }
    }
}

/// The card or spline a node stands for when strands are added or pasted.
fn host_of(p: &Project, node: &NodeRef) -> Result<Host, CommandError> {
    Ok(match node.kind {
        NodeKind::Card => {
            let (material, card) = need_card(p, &node.id)?;
            Host {
                material,
                card,
                spline: None,
            }
        }
        NodeKind::Spline => {
            let (material, loc) = need_spline(p, &node.id)?;
            Host {
                material,
                card: loc.card,
                spline: Some(loc.index),
            }
        }
        NodeKind::Strand => {
            let (material, loc) = need_strand(p, &node.id)?;
            Host::of_strand(material, loc)
        }
        NodeKind::Modifier => {
            let (material, loc) = need_modifier(p, &node.id)?;
            Host::of_strand(material, loc.strand)
        }
    })
}

/// The strands a list of targets stands for: a card means all its strands, a spline all the
/// strands on it, a modifier its strand. Without duplicates, in order.
fn strand_targets(p: &Project, targets: &[NodeRef]) -> Result<Vec<String>, CommandError> {
    let mut out: Vec<String> = Vec::new();
    let mut push = |id: &str| {
        if !out.iter().any(|x| x == id) {
            out.push(id.to_owned());
        }
    };
    for t in targets {
        match t.kind {
            NodeKind::Card => {
                let (mi, ci) = need_card(p, &t.id)?;
                p.materials[mi].cards[ci]
                    .all_strands()
                    .for_each(|s| push(&s.id));
            }
            NodeKind::Spline => {
                let (mi, loc) = need_spline(p, &t.id)?;
                p.materials[mi].cards[loc.card].splines[loc.index]
                    .strands
                    .iter()
                    .for_each(|s| push(&s.id));
            }
            NodeKind::Strand => {
                need_strand(p, &t.id)?;
                push(&t.id);
            }
            NodeKind::Modifier => {
                let (mi, loc) = need_modifier(p, &t.id)?;
                push(&p.materials[mi].strand_at(loc.strand).id);
            }
        }
    }
    Ok(out)
}

/// Sets name and layout of a material ID and checks them.
fn set_material_props(p: &mut Project, mi: usize, props: &Props) -> Result<(), CommandError> {
    check_keys(props, &MATERIAL_PROPS, "a material ID")?;
    let mut props = props.clone();
    if let Some(name) = props.get("name") {
        let name = name
            .as_str()
            .map(str::trim)
            .ok_or_else(|| invalid("\"name\" must be a text"))?
            .to_owned();
        if name.is_empty() {
            return Err(invalid("The name must not be empty."));
        }
        let id = &p.materials[mi].id;
        if p.materials.iter().any(|m| m.name == name && m.id != *id) {
            return Err(invalid(format!(
                "Another material ID is already called \"{name}\"."
            )));
        }
        props.insert("name".to_owned(), Value::from(name));
    }
    let material = &mut p.materials[mi];
    patch(material, &props, "material ID")?;
    if !(material.ratio.is_finite() && material.ratio >= 1.0) {
        return Err(invalid(
            "\"ratio\" must be 1 or larger (long side : short side)",
        ));
    }
    Ok(())
}

fn clamp_card_size(card: &mut Card) {
    for v in [&mut card.w, &mut card.h] {
        if v.is_nan() || *v < MIN_CARD_SIZE {
            *v = MIN_CARD_SIZE;
        }
    }
}

/// Sets the rectangle of a card. If its size changes, locked strands keep their size and
/// their place in the document (the mockup's `relock` against the card before the drag).
fn set_card_frame(card: &mut Card, frame: &BoxFrame) {
    let old = card.clone();
    card.set_frame(frame);
    clamp_card_size(card);
    if card.w != old.w || card.h != old.h {
        relock(card, &old);
    }
}

/// Like [`relock`], but only compensates the change of size: locked strands keep their offset
/// from the card centre, so they follow when the card is also moved or rotated (property
/// edits, Fit to island).
fn relock_size_only(card: &mut Card, old: &Card) {
    if card.w == old.w && card.h == old.h {
        return;
    }
    let mut reference = old.clone();
    (reference.cx, reference.cy, reference.rot, reference.mirror) =
        (card.cx, card.cy, card.rot, card.mirror);
    relock(card, &reference);
}

/// Checks a strand after `props` were written to it: every colour must be one, and the
/// pigment values (`COL-7`) a command sets must lie in 0 … 1, the range their formula is
/// made for. Only the values of this command are checked, so a strand that got another
/// value from a file edited by hand can still be edited.
fn validate_strand(s: &Strand, props: &Props) -> Result<(), CommandError> {
    for (key, value) in [
        ("colRoot", &s.col_root),
        ("colTip", &s.col_tip),
        ("dye", &s.dye),
        ("tintRoot", &s.tint_root),
        ("tintTip", &s.tint_tip),
    ] {
        if parse_hex_color(value).is_none() {
            return Err(invalid(format!(
                "\"{key}\" must be a colour like #2b1a10, found \"{value}\""
            )));
        }
    }
    for (key, value) in [
        ("melanin", s.melanin),
        ("redness", s.redness),
        ("melaninVar", s.melanin_var),
        ("saturation", s.saturation),
    ] {
        if props.contains_key(key) && !(0.0..=1.0).contains(&value) {
            return Err(invalid(format!(
                "\"{key}\" must be between 0 and 1, found {value}"
            )));
        }
    }
    Ok(())
}

fn set_modifier_props(m: &mut Modifier, props: &Props) -> Result<(), CommandError> {
    for (k, v) in props {
        if k == "visible" {
            m.visible = v
                .as_bool()
                .ok_or_else(|| invalid(format!("\"visible\" must be true or false, found {v}")))?;
            continue;
        }
        m.set_value(k, v).map_err(invalid)?;
    }
    Ok(())
}

fn valid_points(pts: &[SplinePoint]) -> Result<(), CommandError> {
    if pts.len() < 2 {
        Err(invalid("A spline needs at least two points."))
    } else {
        Ok(())
    }
}

/// Applies a command to a project. See the module documentation.
pub fn apply(p: &mut Project, cmd: &Command) -> Result<Outcome, CommandError> {
    match cmd {
        Command::DocumentSet { props, material } => {
            check_keys(props, &DOC_PROPS, "the document")?;
            let mi = material_or_first(p, material)?;
            if let Some(steps) = number(props, "steps")? {
                let max = f64::from(Interpolation::MAX_STEPS);
                if !(steps.fract() == 0.0 && (1.0..=max).contains(&steps)) {
                    return Err(invalid(format!(
                        "\"steps\" must be a whole number from 1 to {max}"
                    )));
                }
            }
            patch(
                &mut p.doc,
                &without(props, &["ratio", "orient"]),
                "document",
            )?;
            let layout: Props = props
                .iter()
                .filter(|(k, _)| matches!(k.as_str(), "ratio" | "orient"))
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect();
            set_material_props(p, mi, &layout)?;
            Ok(Outcome::none())
        }
        Command::MaterialAdd {
            name,
            ratio,
            orient,
            index,
        } => {
            let id = p.next_material_id();
            let name = match name.as_deref().map(str::trim) {
                Some("") => return Err(invalid("The name must not be empty.")),
                Some(name) if p.materials.iter().any(|m| m.name == name) => {
                    return Err(invalid(format!(
                        "Another material ID is already called \"{name}\"."
                    )))
                }
                Some(name) => name.to_owned(),
                None => p.free_material_name(),
            };
            let ratio = ratio.unwrap_or(1.0);
            if !(ratio.is_finite() && ratio >= 1.0) {
                return Err(invalid(
                    "\"ratio\" must be 1 or larger (long side : short side)",
                ));
            }
            let at = index.unwrap_or(usize::MAX).min(p.materials.len());
            p.materials.insert(
                at,
                Material {
                    id: id.clone(),
                    name,
                    ratio,
                    orient: orient.unwrap_or_default(),
                    ..Material::default()
                },
            );
            Ok(Outcome {
                materials: vec![id],
                selection: Some(Vec::new()),
                ..Outcome::default()
            })
        }
        Command::MaterialSet { ids, props } => {
            if props.contains_key("name") && ids.len() > 1 {
                return Err(invalid("Only one material ID can get a name at a time."));
            }
            for id in ids {
                let mi = need_material(p, id)?;
                set_material_props(p, mi, props)?;
            }
            Ok(Outcome::none())
        }
        Command::MaterialDelete { ids } => {
            let mut gone = Vec::new();
            for id in ids {
                let material = p.materials[need_material(p, id)?].id.clone();
                if !gone.contains(&material) {
                    gone.push(material);
                }
            }
            if gone.len() >= p.materials.len() {
                return Err(invalid(
                    "A project needs at least one material ID; the last one cannot be deleted.",
                ));
            }
            p.materials.retain(|m| !gone.contains(&m.id));
            for id in &gone {
                p.scene.forget_material(id);
            }
            Ok(Outcome::select(Vec::new()))
        }
        Command::MaterialMove { id, index } => {
            let from = need_material(p, id)?;
            let material = p.materials.remove(from);
            let at = (*index).min(p.materials.len());
            p.materials.insert(at, material);
            Ok(Outcome::none())
        }
        Command::MaterialDuplicate { ids } => {
            let mut alloc = IdAlloc::for_project(p);
            let mut created = Vec::new();
            for id in ids {
                let mi = need_material(p, id)?;
                let mut copy = p.materials[mi].clone();
                copy.id = p.next_material_id();
                // Unique, because the name is part of the file names of the export, and
                // with one copy marker at most: `Hair_copy`, `Hair_copy2`, …
                copy.name = material_copy_name(&copy.name, |name| {
                    p.materials.iter().any(|m| m.name == name)
                });
                copy.cards.iter_mut().for_each(|c| alloc.reid_card(c));
                created.push(copy.id.clone());
                p.materials.insert(mi + 1, copy);
            }
            Ok(Outcome {
                materials: created,
                selection: Some(Vec::new()),
                ..Outcome::default()
            })
        }
        Command::CardMove {
            ids,
            material,
            index,
        } => {
            let target = p.materials[need_material(p, material)?].id.clone();
            for id in ids {
                need_card(p, id)?;
            }
            // The card the others are inserted in front of; it must not move itself.
            let before: Option<String> = index.and_then(|i| {
                let cards = &p.material(&target)?.cards;
                cards[i.min(cards.len())..]
                    .iter()
                    .find(|c| !ids.contains(&c.id))
                    .map(|c| c.id.clone())
            });
            let mut moved = Vec::with_capacity(ids.len());
            for id in ids {
                // Present: checked above; a repeated id is simply skipped.
                let Ok((mi, ci)) = need_card(p, id) else {
                    continue;
                };
                let from = p.materials[mi].size();
                moved.push((p.materials[mi].cards.remove(ci), from));
            }
            let ti = need_material(p, &target)?;
            let to = p.materials[ti].size();
            let cards = &mut p.materials[ti].cards;
            let at = before
                .and_then(|id| cards.iter().position(|c| c.id == id))
                .unwrap_or(cards.len());
            for (offset, (mut card, from)) in moved.into_iter().enumerate() {
                if from != to {
                    card.cx = card.cx / from[0] * to[0];
                    card.cy = card.cy / from[1] * to[1];
                }
                cards.insert(at + offset, card);
            }
            p.materials[ti].open = true;
            Ok(Outcome::select(
                ids.iter().cloned().map(NodeRef::card).collect(),
            ))
        }
        Command::SlotAssign { slots, material } => {
            let target = match material {
                Some(key) => Some(p.materials[need_material(p, key)?].id.clone()),
                None => None,
            };
            for slot in slots {
                if slot.mesh.trim().is_empty() {
                    return Err(invalid("a mesh name must not be empty"));
                }
                p.scene.set_slot(&slot.mesh, &slot.slot, target.as_deref());
            }
            Ok(Outcome::none())
        }
        Command::BakeSet { props } => {
            check_keys(props, &BAKE_PROPS, "the bake settings")?;
            let mut flat = without(props, &["ch", "suffix"]);
            let Ok(Value::Object(current)) = serde_json::to_value(&p.bake) else {
                return Err(invalid("bake settings cannot be edited"));
            };
            for key in ["ch", "suffix"] {
                let Some(v) = props.get(key) else { continue };
                let Value::Object(changes) = v else {
                    return Err(invalid(format!(
                        "\"{key}\" must be an object with one entry per channel"
                    )));
                };
                let mut merged = current
                    .get(key)
                    .and_then(Value::as_object)
                    .cloned()
                    .unwrap_or_default();
                for (k, v) in changes {
                    merged.insert(k.clone(), v.clone());
                }
                flat.insert(key.to_owned(), Value::Object(merged));
            }
            patch(&mut p.bake, &flat, "bake settings")?;
            Ok(Outcome::none())
        }
        Command::SceneSet { mesh_file } => {
            // The groups go by mesh name. A file of another name is another scene; the same
            // name (also under another folder, as an agent may give it) keeps them.
            if !same_file_name(&p.scene.mesh_file, mesh_file) {
                p.scene.shading.clear();
                p.scene.slots.clear();
            }
            p.scene.mesh_file = mesh_file.clone();
            Ok(Outcome::none())
        }
        Command::SceneEnvironmentSet { hdri } => {
            p.scene.hdri = Some(hdri.trim().to_owned());
            Ok(Outcome::none())
        }
        Command::MeshShadingSet { meshes, shading } => {
            if meshes.iter().any(|name| name.trim().is_empty()) {
                return Err(invalid("a mesh name must not be empty"));
            }
            for name in meshes {
                p.scene.set_shading(name, *shading);
            }
            Ok(Outcome::none())
        }
        Command::HairSet { props } => {
            check_keys(props, &HAIR_PROPS, "the hair shader")?;
            let mut clamped = props.clone();
            for info in &crate::ranges::HAIR_PARAMS {
                if let Some(value) = number(props, info.key)? {
                    if !value.is_finite() {
                        return Err(invalid(format!("\"{}\" must be a number", info.key)));
                    }
                    clamped.insert(info.key.to_owned(), value.clamp(info.min, info.max).into());
                }
            }
            patch(&mut p.scene.hair, &clamped, "hair shader")?;
            Ok(Outcome::none())
        }
        Command::ProjectReplace { project } => {
            *p = (**project).clone();
            p.ensure_materials();
            p.ensure_ids();
            Ok(Outcome::select(Vec::new()))
        }

        Command::CardAdd {
            name,
            frame,
            with_strand,
            material,
        } => {
            let mi = material_or_first(p, material)?;
            let mut ids = IdAlloc::for_project(p);
            let [dw, dh] = p.materials[mi].size();
            let n = p.card_count() + 1;
            let frame = frame.unwrap_or(BoxFrame::new(
                dw / 2.0,
                dh / 2.0,
                0.25,
                (dh * 0.8).min(0.6),
                0.0,
            ));
            let mut card = Card {
                id: ids.next_id(),
                name: name.clone().unwrap_or_else(|| format!("Card_{n:02}")),
                mirror: frame.mirror,
                open: true,
                ..Card::default()
            };
            card.set_frame(&frame);
            clamp_card_size(&mut card);
            if *with_strand {
                card.strands.push(Strand {
                    id: ids.next_id(),
                    name: "Strand 1".to_owned(),
                    seed: n as i64,
                    ..Strand::default()
                });
            }
            let id = card.id.clone();
            p.materials[mi].cards.push(card);
            p.materials[mi].open = true;
            Ok(Outcome::created(NodeKind::Card, vec![id]))
        }
        Command::CardSet { ids, props } => {
            check_keys(props, &CARD_PROPS, "a card")?;
            let (u, v) = (number(props, "u")?, number(props, "v")?);
            let rest = without(props, &["u", "v"]);
            for id in ids {
                let (mi, ci) = need_card(p, id)?;
                let [dw, dh] = p.materials[mi].size();
                let card = &mut p.materials[mi].cards[ci];
                let old = card.clone();
                patch(card, &rest, "card")?;
                if let Some(u) = u {
                    card.cx = u * dw;
                }
                if let Some(v) = v {
                    card.cy = v * dh;
                }
                clamp_card_size(card);
                relock_size_only(card, &old);
            }
            Ok(Outcome::none())
        }
        Command::CardMirror { ids, mirror } => {
            let Some(last) = ids.last() else {
                return Ok(Outcome::none());
            };
            let value = match mirror {
                Some(m) => *m,
                None => !card_mut(p, last)?.mirror,
            };
            for id in ids {
                card_mut(p, id)?.mirror = value;
            }
            Ok(Outcome::none())
        }
        Command::CardRotate { ids, degrees } => {
            for id in ids {
                let card = card_mut(p, id)?;
                card.rot = norm_rot(card.rot + degrees);
            }
            Ok(Outcome::none())
        }
        Command::CardFitToIsland { ids, islands } => {
            if islands.is_empty() {
                return Err(invalid(
                    "There are no mesh UV islands to fit to. Select a mesh first.",
                ));
            }
            for id in ids {
                let card = card_mut(p, id)?;
                let Some(best) = nearest_island([card.cx, card.cy], islands) else {
                    continue;
                };
                let old = card.clone();
                card.set_frame(&island_frame(&islands[best]));
                card.mirror = false;
                clamp_card_size(card);
                relock_size_only(card, &old);
            }
            Ok(Outcome::none())
        }
        Command::CardTransform { frames } => {
            for f in frames {
                set_card_frame(card_mut(p, &f.id)?, &f.frame);
            }
            Ok(Outcome::none())
        }
        Command::CardScaleGroup { ids, factor } => {
            if !(factor.is_finite() && *factor > 0.0) {
                return Err(invalid("\"factor\" must be larger than 0"));
            }
            let cards = ids
                .iter()
                .map(|id| need_card(p, id))
                .collect::<Result<Vec<_>, _>>()?;
            let frames: Vec<BoxFrame> = cards
                .iter()
                .map(|&(mi, ci)| p.materials[mi].cards[ci].frame())
                .collect();
            let group = group_box_of_frames(&frames);
            for (&(mi, ci), frame) in
                cards
                    .iter()
                    .zip(group_scale([group.cx, group.cy], *factor, &frames))
            {
                set_card_frame(&mut p.materials[mi].cards[ci], &frame);
            }
            Ok(Outcome::none())
        }
        Command::CardResize {
            ids,
            edge,
            delta,
            symmetric,
        } => {
            let cards = ids
                .iter()
                .map(|id| need_card(p, id))
                .collect::<Result<Vec<_>, _>>()?;
            let frames: Vec<BoxFrame> = cards
                .iter()
                .map(|&(mi, ci)| p.materials[mi].cards[ci].frame())
                .collect();
            let too_small = || invalid("The cards cannot become that small.");
            let new_frames = match frames.as_slice() {
                [] => Vec::new(),
                [single] => vec![single
                    .resize_edge(*edge, *delta, *symmetric)
                    .ok_or_else(too_small)?],
                _ => group_resize(
                    &group_box_of_frames(&frames),
                    *edge,
                    *delta,
                    *symmetric,
                    &frames,
                )
                .ok_or_else(too_small)?,
            };
            for (&(mi, ci), frame) in cards.iter().zip(&new_frames) {
                set_card_frame(&mut p.materials[mi].cards[ci], frame);
            }
            Ok(Outcome::none())
        }

        Command::SplineAdd { card, name, pts } => {
            let (mi, ci) = need_card(p, card)?;
            if let Some(pts) = pts {
                valid_points(pts)?;
            }
            let id = IdAlloc::for_project(p).next_id();
            p.materials[mi].open = true;
            let card = &mut p.materials[mi].cards[ci];
            card.splines.push(CustomSpline {
                id: id.clone(),
                name: name
                    .clone()
                    .unwrap_or_else(|| format!("CustomSpline {}", card.splines.len() + 1)),
                pts: pts.clone().unwrap_or_else(CustomSpline::default_points),
                ..CustomSpline::default()
            });
            card.open = true;
            Ok(Outcome::created(NodeKind::Spline, vec![id]))
        }
        Command::SplineSet { ids, props } => {
            check_keys(props, &SPLINE_PROPS, "a custom spline")?;
            for id in ids {
                patch(spline_mut(p, id)?, props, "custom spline")?;
            }
            Ok(Outcome::none())
        }
        Command::SplineSetPoints { id, pts } => {
            valid_points(pts)?;
            spline_mut(p, id)?.pts = pts.clone();
            Ok(Outcome::none())
        }
        Command::SplineInsertPoint { id, seg, t } => {
            let (card, index) = spline_card_mut(p, id)?;
            let (w, h) = (card.w, card.h);
            spline::insert_point(w, h, &mut card.splines[index].pts, *seg, *t)
                .ok_or_else(|| invalid(format!("The spline has no segment {seg}.")))?;
            Ok(Outcome::none())
        }
        Command::SplineAppendPoint { id, u, v } => {
            spline::append_point(&mut spline_mut(p, id)?.pts, *u, *v);
            Ok(Outcome::none())
        }
        Command::SplineDeletePoints { id, indices } => {
            let pts = &mut spline_mut(p, id)?.pts;
            let remaining = (0..pts.len()).filter(|i| !indices.contains(i)).count();
            if remaining < 2 {
                return Err(invalid("A spline needs at least two points."));
            }
            let mut i = 0;
            pts.retain(|_| {
                let keep = !indices.contains(&i);
                i += 1;
                keep
            });
            Ok(Outcome::none())
        }
        Command::SplineSetPointProps {
            id,
            indices,
            props,
            clamp_to_card,
        } => {
            check_keys(props, &POINT_PROPS, "a spline point")?;
            let (card, index) = spline_card_mut(p, id)?;
            let (w, h) = (card.w, card.h);
            let pts = &mut card.splines[index].pts;
            let (angle, t_in, t_out) = (
                number(props, "tangentAngle")?,
                number(props, "tangentIn")?,
                number(props, "tangentOut")?,
            );
            let rest = without(props, &["tangentAngle", "tangentIn", "tangentOut"]);
            for &i in indices {
                let n = pts.len();
                let q = pts
                    .get_mut(i)
                    .ok_or_else(|| invalid(format!("The spline has no point {i} (it has {n}).")))?;
                patch(q, &rest, "spline point")?;
                if let Some(a) = angle {
                    spline::set_tangent_angle(w, h, q, a);
                }
                if let Some(l) = t_in {
                    spline::set_tangent_length(w, h, q, Handle::In, l.max(0.0));
                }
                if let Some(l) = t_out {
                    spline::set_tangent_length(w, h, q, Handle::Out, l.max(0.0));
                }
                if *clamp_to_card {
                    q.u = q.u.clamp(0.0, 1.0);
                    q.v = q.v.clamp(0.0, 1.0);
                }
            }
            Ok(Outcome::none())
        }
        Command::SplineAutoTangents { id, indices } => {
            let pts = &mut spline_mut(p, id)?.pts;
            match indices {
                Some(list) => spline::auto_tangents(pts, list),
                None => spline::auto_tangents_all(pts),
            }
            Ok(Outcome::none())
        }
        Command::SplineStraighten { ids } => {
            for id in ids {
                spline::straighten(&mut spline_mut(p, id)?.pts);
            }
            Ok(Outcome::none())
        }
        Command::SplineReverse { ids } => {
            for id in ids {
                spline::reverse(&mut spline_mut(p, id)?.pts);
            }
            Ok(Outcome::none())
        }
        Command::SplineTranslate { ids, du, dv } => {
            for id in ids {
                for q in &mut spline_mut(p, id)?.pts {
                    q.u += du;
                    q.v += dv;
                }
            }
            Ok(Outcome::none())
        }

        Command::StrandAdd {
            parent,
            name,
            props,
        } => {
            check_keys(props, &STRAND_PROPS, "a strand")?;
            let host = host_of(p, parent)?;
            let id = IdAlloc::for_project(p).next_id();
            let n = host.card(p).all_strands().count() + 1;
            let mut strand = Strand {
                id: id.clone(),
                name: name.clone().unwrap_or_else(|| format!("Strand {n}")),
                seed: n as i64,
                ..Strand::default()
            };
            if host.spline.is_some() {
                // A strand on a spline starts narrow, so the curve stays readable.
                strand.spread = 0.25;
                strand.count = 60;
            }
            patch(&mut strand, props, "strand")?;
            validate_strand(&strand, props)?;
            host.strands(p).push(strand);
            host.open(p);
            Ok(Outcome::created(NodeKind::Strand, vec![id]))
        }
        Command::StrandSet {
            ids,
            props,
            clamp_to_card: clamp,
        } => {
            check_keys(props, &STRAND_PROPS, "a strand")?;
            let moves = props.contains_key("pos") || props.contains_key("offV");
            for id in ids {
                let (mi, loc) = need_strand(p, id)?;
                let m = &mut p.materials[mi];
                let (w, h) = (m.cards[loc.card].w, m.cards[loc.card].h);
                let strand = m.strand_at_mut(loc);
                patch(strand, props, "strand")?;
                validate_strand(strand, props)?;
                if *clamp && moves && loc.spline.is_none() {
                    let card = &mut m.cards[loc.card];
                    let mut b = strand_box(card, &card.strands[loc.index]);
                    clamp_to_card(w, h, &mut b);
                    let mut s = std::mem::take(&mut card.strands[loc.index]);
                    set_strand_box(card, &mut s, &b);
                    card.strands[loc.index] = s;
                }
            }
            Ok(Outcome::none())
        }
        Command::StrandMove { ids, target } => {
            if target.kind == NodeKind::Strand && ids.contains(&target.id) {
                return Ok(Outcome::none());
            }
            if target.kind == NodeKind::Modifier {
                return Err(invalid(
                    "Strands can be moved into a card, onto a custom spline or next to a strand.",
                ));
            }
            host_of(p, target)?;
            for id in ids {
                need_strand(p, id)?;
            }
            // Take the strands out first; the target is looked up again afterwards because
            // the indices shift.
            let mut moved = Vec::with_capacity(ids.len());
            for id in ids {
                let Ok((mi, loc)) = need_strand(p, id) else {
                    continue;
                };
                let from = Host::of_strand(mi, loc);
                let strand = p.materials[mi].strand_list_mut(loc).remove(loc.index);
                moved.push((strand, from));
            }
            let host = host_of(p, target)?;
            let is_spline = host.spline.is_some();
            let mut at = host.strands(p).len();
            if target.kind == NodeKind::Strand {
                if let Some(i) = host.strands(p).iter().position(|s| s.id == target.id) {
                    at = i + 1;
                }
            }
            let moved_ids: Vec<String> = moved.iter().map(|(s, _)| s.id.clone()).collect();
            for (offset, (mut strand, from)) in moved.into_iter().enumerate() {
                if is_spline && from != host {
                    // Placement in a card means something else on a spline: start centred.
                    strand.pos = 0.5;
                    strand.rot = 0.0;
                    strand.lock = false;
                }
                host.strands(p).insert(at + offset, strand);
            }
            host.open(p);
            Ok(Outcome::select(
                moved_ids.into_iter().map(NodeRef::strand).collect(),
            ))
        }
        Command::StrandCenter { ids } => {
            for id in ids {
                let (mi, loc) = need_strand(p, id)?;
                let s = p.materials[mi].strand_at_mut(loc);
                s.pos = 0.5;
                if loc.spline.is_none() {
                    s.off_v = (1.0 - s.length) / 2.0;
                }
            }
            Ok(Outcome::none())
        }
        Command::StrandFitU { ids } => {
            for id in ids {
                let s = strand_mut(p, id)?;
                s.pos = 0.5;
                s.spread = 1.0;
            }
            Ok(Outcome::none())
        }
        Command::StrandFitV { ids } => {
            for id in ids {
                let s = strand_mut(p, id)?;
                s.off_v = 0.0;
                s.length = 1.0;
            }
            Ok(Outcome::none())
        }
        Command::StrandSetBoxes {
            boxes,
            clamp_to_card: clamp,
        } => {
            for b in boxes {
                let (mi, loc) = need_strand(p, &b.id)?;
                if loc.spline.is_some() {
                    return Err(invalid(format!(
                        "Strand \"{}\" follows a custom spline and has no box; set pos, spread, offV and length instead.",
                        b.id
                    )));
                }
                let card = &mut p.materials[mi].cards[loc.card];
                let mut frame = BoxFrame {
                    mirror: false,
                    ..b.frame
                };
                if *clamp {
                    clamp_to_card(card.w, card.h, &mut frame);
                }
                let mut s = std::mem::take(&mut card.strands[loc.index]);
                set_strand_box(card, &mut s, &frame);
                if let Some(k) = b.amp_k {
                    s.amp_k = k;
                }
                card.strands[loc.index] = s;
            }
            Ok(Outcome::none())
        }

        Command::ModifierAdd {
            strands,
            kind,
            props,
        } => {
            let ty = ModifierType::from_tag(kind).ok_or_else(|| {
                let known: Vec<&str> = ModifierType::ALL.iter().map(|t| t.tag()).collect();
                invalid(format!(
                    "Unknown modifier type \"{kind}\" (known: {})",
                    known.join(", ")
                ))
            })?;
            let mut ids = IdAlloc::for_project(p);
            let mut created = Vec::new();
            for sid in strands {
                need_strand(p, sid)?;
                let mut m = Modifier::new(ids.next_id(), ty);
                set_modifier_props(&mut m, props)?;
                created.push(m.id.clone());
                let s = strand_mut(p, sid)?;
                s.mods.push(m);
                s.open = true;
            }
            Ok(Outcome::created(NodeKind::Modifier, created))
        }
        Command::ModifierSet { ids, props } => {
            for id in ids {
                set_modifier_props(modifier_mut(p, id)?, props)?;
            }
            Ok(Outcome::none())
        }
        Command::ModifierMove { id, index } => {
            let (mi, loc) = need_modifier(p, id)?;
            let mods = &mut p.materials[mi].strand_at_mut(loc.strand).mods;
            let m = mods.remove(loc.index);
            let at = (*index).min(mods.len());
            mods.insert(at, m);
            Ok(Outcome::none())
        }

        Command::Delete { kind, ids } => {
            for id in ids {
                need_node(p, &NodeRef::new(*kind, id.clone()))?;
            }
            let gone = |id: &String| ids.contains(id);
            let mut selection = Vec::new();
            match kind {
                NodeKind::Card => p
                    .materials
                    .iter_mut()
                    .for_each(|m| m.cards.retain(|c| !gone(&c.id))),
                NodeKind::Spline => p
                    .cards_mut()
                    .for_each(|c| c.splines.retain(|s| !gone(&s.id))),
                NodeKind::Strand => {
                    for c in p.cards_mut() {
                        c.strands.retain(|s| !gone(&s.id));
                        c.splines
                            .iter_mut()
                            .for_each(|sp| sp.strands.retain(|s| !gone(&s.id)));
                    }
                }
                NodeKind::Modifier => {
                    for c in p.cards_mut() {
                        for s in c.all_strands_mut() {
                            if s.mods.iter().any(|m| gone(&m.id)) {
                                selection.push(NodeRef::strand(s.id.clone()));
                                s.mods.retain(|m| !gone(&m.id));
                            }
                        }
                    }
                }
            }
            Ok(Outcome::select(selection))
        }
        Command::Duplicate { kind, ids } => {
            let mut alloc = IdAlloc::for_project(p);
            let mut created = Vec::new();
            for id in ids {
                match kind {
                    NodeKind::Card => {
                        let (mi, ci) = need_card(p, id)?;
                        let cards = &mut p.materials[mi].cards;
                        let mut c = cards[ci].clone();
                        alloc.reid_card(&mut c);
                        c.name = copy_name(&c.name, MARKER_UNDERSCORE);
                        c.cx += 0.04;
                        c.cy += 0.04;
                        created.push(c.id.clone());
                        cards.insert(ci + 1, c);
                    }
                    NodeKind::Strand => {
                        let (mi, loc) = need_strand(p, id)?;
                        let m = &mut p.materials[mi];
                        let mut s = m.strand_at(loc).clone();
                        alloc.reid_strand(&mut s);
                        s.name = copy_name(&s.name, MARKER_SPACE);
                        // A different seed, so the copy does not lie exactly on the original.
                        s.seed = s.seed.wrapping_add(1);
                        created.push(s.id.clone());
                        m.strand_list_mut(loc).insert(loc.index + 1, s);
                    }
                    NodeKind::Spline => {
                        let (card, index) = spline_card_mut(p, id)?;
                        let mut sp = card.splines[index].clone();
                        alloc.reid_spline(&mut sp);
                        sp.name = copy_name(&sp.name, MARKER_SPACE);
                        sp.pts.iter_mut().for_each(|q| q.u += 0.08);
                        created.push(sp.id.clone());
                        card.splines.insert(index + 1, sp);
                    }
                    NodeKind::Modifier => {
                        let (mi, loc) = need_modifier(p, id)?;
                        let mods = &mut p.materials[mi].strand_at_mut(loc.strand).mods;
                        let mut m = mods[loc.index].clone();
                        alloc.reid_modifier(&mut m);
                        created.push(m.id.clone());
                        mods.insert(loc.index + 1, m);
                    }
                }
            }
            Ok(Outcome::created(*kind, created))
        }
        Command::Rename { kind, id, name } => {
            let name = name.trim();
            if name.is_empty() {
                return Err(invalid("The name must not be empty."));
            }
            match kind {
                NodeKind::Card => card_mut(p, id)?.name = name.to_owned(),
                NodeKind::Strand => strand_mut(p, id)?.name = name.to_owned(),
                NodeKind::Spline => spline_mut(p, id)?.name = name.to_owned(),
                NodeKind::Modifier => return Err(invalid("Modifiers have no name.")),
            }
            Ok(Outcome::none())
        }
        Command::SetVisible { kind, ids, visible } => {
            for id in ids {
                match kind {
                    NodeKind::Card => card_mut(p, id)?.visible = *visible,
                    NodeKind::Strand => strand_mut(p, id)?.visible = *visible,
                    NodeKind::Spline => spline_mut(p, id)?.visible = *visible,
                    NodeKind::Modifier => modifier_mut(p, id)?.visible = *visible,
                }
            }
            Ok(Outcome::none())
        }
        Command::ShowAll => {
            for c in p.cards_mut() {
                c.visible = true;
                c.splines.iter_mut().for_each(|sp| sp.visible = true);
                for s in c.all_strands_mut() {
                    s.visible = true;
                    s.mods.iter_mut().for_each(|m| m.visible = true);
                }
            }
            Ok(Outcome::none())
        }

        Command::Paste {
            clipboard,
            targets,
            material,
            moved,
        } => paste(p, clipboard, targets, material, *moved),
        Command::PresetApplyColor { values, targets } => {
            values.check().map_err(invalid)?;
            let ids = strand_targets(p, targets)?;
            if ids.is_empty() {
                return Err(invalid("There are no strands yet."));
            }
            for id in &ids {
                if let Some(s) = p.strand_mut(id) {
                    values.apply_to(s);
                }
            }
            Ok(Outcome::none())
        }
        Command::PresetApplyStrand {
            name,
            shape,
            targets,
        } => {
            let mut alloc = IdAlloc::for_project(p);
            let mut created = Vec::new();
            let mut changed = Vec::new();
            for t in targets {
                match t.kind {
                    NodeKind::Strand | NodeKind::Modifier => {
                        for id in strand_targets(p, std::slice::from_ref(t))? {
                            if let Some(s) = p.strand_mut(&id) {
                                shape.apply_to(s, &mut alloc);
                                changed.push(NodeRef::strand(id));
                            }
                        }
                    }
                    NodeKind::Card | NodeKind::Spline => {
                        let host = host_of(p, t)?;
                        let mut s = Strand {
                            id: alloc.next_id(),
                            name: name.clone(),
                            ..Strand::default()
                        };
                        if host.spline.is_some() {
                            s.spread = 0.25;
                        }
                        shape.apply_to(&mut s, &mut alloc);
                        created.push(NodeRef::strand(s.id.clone()));
                        host.strands(p).push(s);
                        host.open(p);
                    }
                }
            }
            let selection = if created.is_empty() {
                changed
            } else {
                created.clone()
            };
            Ok(Outcome {
                created,
                selection: Some(selection),
                ..Outcome::default()
            })
        }
        Command::SettingsPaste {
            settings,
            targets,
            materials,
        } => paste_settings(p, settings, targets, materials),
    }
}

/// `SettingsPaste`: see the command.
fn paste_settings(
    p: &mut Project,
    settings: &Settings,
    targets: &[NodeRef],
    materials: &[String],
) -> Result<Outcome, CommandError> {
    let kind = settings.kind();
    let values = settings.values();
    let source = kind.label();
    let known = kind.keys();
    if let Some(key) = values.keys().find(|key| !known.contains(&key.as_str())) {
        return Err(invalid(format!(
            "The settings of {source} have no field \"{key}\" (known: {})",
            known.join(", ")
        )));
    }
    for target in targets {
        need_node(p, target)?;
    }
    let mut skipped: Vec<NodeRef> = Vec::new();
    let mut applied = 0usize;
    if kind == SettingsKind::Material {
        let mut done: Vec<usize> = Vec::new();
        for key in materials {
            let mi = need_material(p, key)?;
            if !done.contains(&mi) {
                set_material_props(p, mi, values)?;
                done.push(mi);
            }
        }
        applied = done.len();
        skipped.extend(targets.iter().cloned());
    } else {
        if !materials.is_empty() {
            return Err(invalid(format!(
                "The settings come from {source} and cannot be pasted to a material ID."
            )));
        }
        let mut done: Vec<&NodeRef> = Vec::new();
        for target in targets {
            if done.contains(&target) {
                continue;
            }
            done.push(target);
            if !settings.fits(p, target) {
                skipped.push(target.clone());
                continue;
            }
            match kind {
                SettingsKind::Strand => {
                    let strand = strand_mut(p, &target.id)?;
                    patch(strand, values, "strand")?;
                    validate_strand(strand, values)?;
                }
                SettingsKind::Card => {
                    // Like `CardSet`: a new size keeps locked strands where they are.
                    let card = card_mut(p, &target.id)?;
                    let old = card.clone();
                    patch(card, values, "card")?;
                    clamp_card_size(card);
                    relock_size_only(card, &old);
                }
                SettingsKind::Spline => {
                    let spline = spline_mut(p, &target.id)?;
                    patch(spline, values, "custom spline")?;
                    valid_points(&spline.pts)?;
                }
                SettingsKind::Modifier(_) => {
                    set_modifier_props(modifier_mut(p, &target.id)?, values)?;
                }
                // Handled above.
                SettingsKind::Material => {}
            }
            applied += 1;
        }
    }
    if applied == 0 {
        let given = targets.len() + materials.len();
        return Err(invalid(match given {
            0 => format!("The settings come from {source}; name the entries to paste them to."),
            1 => format!("The settings come from {source}; the target is not {source}."),
            n => format!("The settings come from {source}; none of the {n} targets is {source}."),
        }));
    }
    Ok(Outcome {
        skipped,
        ..Outcome::none()
    })
}

fn paste(
    p: &mut Project,
    clipboard: &Clipboard,
    targets: &[NodeRef],
    material: &Option<String>,
    moved: bool,
) -> Result<Outcome, CommandError> {
    let mut alloc = IdAlloc::for_project(p);
    let mut created = Vec::new();
    match clipboard {
        Clipboard::Modifier(items) => {
            if targets
                .iter()
                .any(|t| matches!(t.kind, NodeKind::Card | NodeKind::Spline))
            {
                return Err(invalid(
                    "Select the strand(s) the modifier should be pasted into.",
                ));
            }
            let strands = strand_targets(p, targets)?;
            if strands.is_empty() {
                return Err(invalid(
                    "Select the strand(s) the modifier should be pasted into.",
                ));
            }
            for sid in &strands {
                let Some(s) = p.strand_mut(sid) else { continue };
                for m in items {
                    let mut m = m.clone();
                    alloc.reid_modifier(&mut m);
                    created.push(m.id.clone());
                    s.mods.push(m);
                }
                s.open = true;
            }
            Ok(Outcome::created(NodeKind::Modifier, created))
        }
        Clipboard::Strand(items) => {
            let mut hosts: Vec<Host> = Vec::new();
            for t in targets {
                let h = host_of(p, t)?;
                if !hosts.contains(&h) {
                    hosts.push(h);
                }
            }
            if hosts.is_empty() {
                return Err(invalid(
                    "Select the card(s) or custom spline(s) the strand should be pasted into.",
                ));
            }
            for host in hosts {
                for s in items {
                    let mut s = s.clone();
                    alloc.reid_strand(&mut s);
                    if host.spline.is_some() {
                        s.rot = 0.0;
                        s.lock = false;
                    }
                    created.push(s.id.clone());
                    host.strands(p).push(s);
                }
                host.open(p);
            }
            Ok(Outcome::created(NodeKind::Strand, created))
        }
        Clipboard::Spline(items) => {
            let mut cards: Vec<Host> = Vec::new();
            for t in targets {
                let c = Host {
                    spline: None,
                    ..host_of(p, t)?
                };
                if !cards.contains(&c) {
                    cards.push(c);
                }
            }
            if cards.is_empty() {
                return Err(invalid(
                    "Select the card(s) the custom spline should be pasted into.",
                ));
            }
            for host in cards {
                for sp in items {
                    let mut sp = sp.clone();
                    alloc.reid_spline(&mut sp);
                    created.push(sp.id.clone());
                    host.card(p).splines.push(sp);
                }
                host.open(p);
            }
            Ok(Outcome::created(NodeKind::Spline, created))
        }
        Clipboard::Card(items) => {
            let mi = material_or_first(p, material)?;
            let size = p.materials[mi].size();
            for c in items {
                let mut c = c.clone();
                alloc.reid_card(&mut c);
                // What was cut is moved: same name, same place. A copy is marked (once)
                // and set off from its original.
                if !moved {
                    c.name = copy_name(&c.name, MARKER_UNDERSCORE);
                    c.cx += 0.04;
                    c.cy += 0.04;
                }
                // A card copied from a larger UV space would land outside this one.
                c.cx = c.cx.min(size[0]);
                c.cy = c.cy.min(size[1]);
                created.push(c.id.clone());
                p.materials[mi].cards.push(c);
            }
            p.materials[mi].open = true;
            Ok(Outcome::created(NodeKind::Card, created))
        }
    }
}

#[cfg(test)]
#[path = "commands_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "material_tests.rs"]
mod material_tests;
