//! Project data model. Field names and units are those of the mockup's project file
//! (format version 3); version 4 adds what the 3D viewport shows to `scene` (environment,
//! shading group per mesh, hair shader controls); version 5 puts the cards below material
//! IDs (`materials`, each a texture set with its own UV space) and stores which material
//! slot of which mesh shows which of them (`scene.slots`).
//! Example: `samples/LongHair_A.fhs.json`.
//!
//! Units: card position and size in document units (short side of the texture = 1); strand
//! placement relative to its card (`pos`, `spread` in card widths, `off_v`, `length` in card
//! lengths); spline points in card units 0–1; thickness in ‰ of the short document side; angles
//! in degrees, clockwise positive (y points down).
//!
//! Every struct keeps the fields it does not know in `extra` and writes them back unchanged, so
//! files of newer versions survive a load/save cycle.

use std::collections::BTreeMap;

use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Map, Value};

pub use crate::modifier::{Modifier, ModifierKind, ModifierType};

/// Value of the `format` field of a project file.
pub const FORMAT_NAME: &str = "FastHairStrand";
/// Format version this crate writes. 3 is the format of the mockup; 4 (2026-12-15) stores the
/// environment, the shading group per mesh and the hair shader controls in `scene`. All of
/// them are optional when reading, so a version 3 file loads with their defaults. 5
/// (2026-12-16) has the list `materials` instead of `cards` and of `doc.ratio` / `doc.orient`
/// (`MAT-8`); older files load as one material ID with all their cards.
pub const FORMAT_VERSION: u32 = 5;
/// Name of the material ID an older file or a new project starts with.
pub const DEFAULT_MATERIAL_NAME: &str = "ID_01";
/// Id of the first material ID of a project. Material ids count on their own (`m1`, `m2`, …),
/// so that the ids of cards, strands and modifiers stay what they were.
pub const FIRST_MATERIAL_ID: &str = "m1";
/// Smallest width or length of a card, in document units. Strand placement is relative to
/// the card size, so a card must never have a size of zero.
pub const MIN_CARD_SIZE: f64 = 0.001;

/// Accepts any JSON number for an integer field (`200.0` from a script is as good as `200`).
fn lenient_u32<'de, D: Deserializer<'de>>(d: D) -> Result<u32, D::Error> {
    let v = f64::deserialize(d)?;
    Ok(v.round().clamp(0.0, f64::from(u32::MAX)) as u32)
}

fn lenient_i64<'de, D: Deserializer<'de>>(d: D) -> Result<i64, D::Error> {
    let v = f64::deserialize(d)?;
    // 2^53: beyond that a JSON number is no exact integer any more.
    Ok(v.round()
        .clamp(-9_007_199_254_740_992.0, 9_007_199_254_740_992.0) as i64)
}

/// The kinds of entries in the cards outliner.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NodeKind {
    Card,
    Strand,
    Spline,
    Modifier,
}

impl NodeKind {
    pub fn label(self) -> &'static str {
        match self {
            NodeKind::Card => "card",
            NodeKind::Strand => "strand",
            NodeKind::Spline => "custom spline",
            NodeKind::Modifier => "modifier",
        }
    }
}

/// Reference to an outliner entry.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct NodeRef {
    pub kind: NodeKind,
    pub id: String,
}

impl NodeRef {
    pub fn new(kind: NodeKind, id: impl Into<String>) -> Self {
        Self {
            kind,
            id: id.into(),
        }
    }
    pub fn card(id: impl Into<String>) -> Self {
        Self::new(NodeKind::Card, id)
    }
    pub fn strand(id: impl Into<String>) -> Self {
        Self::new(NodeKind::Strand, id)
    }
    pub fn spline(id: impl Into<String>) -> Self {
        Self::new(NodeKind::Spline, id)
    }
    pub fn modifier(id: impl Into<String>) -> Self {
        Self::new(NodeKind::Modifier, id)
    }
}

/// A whole project: its material IDs (texture sets) with their cards, the scene of the 3D
/// viewport and the bake settings.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Project {
    pub format: String,
    pub version: u32,
    pub doc: Doc,
    /// The material IDs in outliner order. Never empty: loading and every command keep at
    /// least one (`MAT-1`).
    pub materials: Vec<Material>,
    pub scene: Scene,
    pub bake: Bake,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Default for Project {
    fn default() -> Self {
        Self {
            format: FORMAT_NAME.to_owned(),
            version: FORMAT_VERSION,
            doc: Doc::default(),
            materials: vec![Material::first()],
            scene: Scene::default(),
            bake: Bake::default(),
            extra: Map::new(),
        }
    }
}

/// Orientation of a UV space. There is no "auto" (`DOC-1`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum Orient {
    #[default]
    #[serde(rename = "h")]
    Horizontal,
    #[serde(rename = "v")]
    Vertical,
}

/// Settings of the whole document. Ratio and orientation belong to each material ID since
/// format version 5.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Doc {
    /// Show the 1/8 grid.
    pub grid: bool,
    /// Interpolation of the hair splines (`DOC-6`): `true` places the points of every hair
    /// where it turns, `false` gives every hair the same number of segments (`steps`). A file
    /// without the field means `true`.
    pub adaptive: bool,
    /// Segments per hair at render quality when `adaptive` is off (Work: half, Preview: a
    /// quarter). 1 to [`Interpolation::MAX_STEPS`].
    pub steps: u32,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Default for Doc {
    fn default() -> Self {
        let interpolation = Interpolation::default();
        Self {
            grid: true,
            adaptive: interpolation.adaptive,
            steps: interpolation.steps,
            extra: Map::new(),
        }
    }
}

impl Doc {
    /// How the hair splines of the project are segmented.
    pub fn interpolation(&self) -> Interpolation {
        Interpolation {
            adaptive: self.adaptive,
            steps: self.steps,
        }
    }
}

/// How the splines of a strand are segmented (`DOC-6`), like the interpolation of a spline in
/// 3ds Max: adaptive, or a fixed number of steps. It changes the baked picture, so it is part
/// of the project (`Doc::adaptive`, `Doc::steps`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Interpolation {
    /// Points where the hair turns: many in a curl, two on a straight hair
    /// (`generate::Tolerance`).
    pub adaptive: bool,
    /// Used when `adaptive` is off: segments per hair at render quality, evenly spaced.
    pub steps: u32,
}

impl Interpolation {
    /// Steps of a new project; with `adaptive` off this is the grid of the mockup (6 / 12 /
    /// 24 segments at Preview / Work / Render).
    pub const DEFAULT_STEPS: u32 = 24;
    /// Largest number of steps. Values above are treated as this one.
    pub const MAX_STEPS: u32 = 512;

    /// Evenly spaced segments, `steps` at render quality.
    pub fn fixed(steps: u32) -> Self {
        Self {
            adaptive: false,
            steps,
        }
    }
}

impl Default for Interpolation {
    fn default() -> Self {
        Self {
            adaptive: true,
            steps: Self::DEFAULT_STEPS,
        }
    }
}

/// A material ID of the UV space outliner (`MAT-1`): a texture set with its own UV space
/// (ratio, orientation), its own cards and its own export files. Material slots of the hair
/// meshes show it in the 3D viewport (`Scene::slots`).
///
/// UVs run 0–1; the ratio only sets the pixel aspect. Everything that concerns one UV space
/// (hit tests, snapping, the draw list, the strand renderer) works on one `Material`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Material {
    pub id: String,
    /// Shown in the outliner and written into the names of the baked files (`{id}`).
    pub name: String,
    /// Long side : short side (1, 2, 4 or 8).
    pub ratio: f64,
    pub orient: Orient,
    /// Outliner section expanded (UI state that may stay in the file).
    pub open: bool,
    /// Ticked in the list of the Bake tab: a bake without a named material ID writes the
    /// texture sets of the ticked ones (`MAT-7`). A file without the field means `true`.
    pub bake: bool,
    pub cards: Vec<Card>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Default for Material {
    fn default() -> Self {
        Self {
            id: String::new(),
            name: String::new(),
            ratio: 2.0,
            orient: Orient::Horizontal,
            open: true,
            bake: true,
            cards: Vec::new(),
            extra: Map::new(),
        }
    }
}

impl Material {
    /// The material ID a project starts with.
    pub fn first() -> Self {
        Self {
            id: FIRST_MATERIAL_ID.to_owned(),
            name: DEFAULT_MATERIAL_NAME.to_owned(),
            ..Self::default()
        }
    }

    /// Size of the UV space in document units: the short side is 1, the long side is the
    /// ratio.
    pub fn size(&self) -> [f64; 2] {
        let r = if self.ratio.is_finite() && self.ratio > 0.0 {
            self.ratio
        } else {
            1.0
        };
        match self.orient {
            Orient::Vertical => [1.0, r],
            Orient::Horizontal => [r, 1.0],
        }
    }

    /// Texture size in pixels for a resolution given as the long side.
    pub fn texture_size(&self, res: u32) -> [u32; 2] {
        let [w, h] = self.size();
        let r = f64::from(res);
        if w >= h {
            [res, (r * h / w).round().max(1.0) as u32]
        } else {
            [(r * w / h).round().max(1.0) as u32, res]
        }
    }
}

/// Shading of a mesh in the 3D viewport (`3D-3`): one of the two groups of the mesh outliner.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum MeshShading {
    #[default]
    PbrDefault,
    PbrHair,
}

/// Controls of the hair shader (`3D-6`). The ranges are in `ranges::HAIR_PARAMS`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct HairLook {
    /// Weight of the soft, diffuse-looking part (light scattered between the hairs).
    pub scatter: f64,
    /// Strength of the primary highlight.
    pub specular: f64,
    /// Width of the highlights along the hair.
    pub roughness: f64,
    /// Moves the highlights along the hair: negative towards the root, positive to the tip.
    pub tangent: f64,
    /// Weight of the light that shines through hair lit from behind.
    pub backlit: f64,
    /// Hair black and unlit, to judge the silhouette.
    pub unlit: bool,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Default for HairLook {
    fn default() -> Self {
        Self {
            scatter: 0.6,
            specular: 0.5,
            roughness: 0.3,
            tangent: 0.0,
            backlit: 1.0,
            unlit: false,
            extra: Map::new(),
        }
    }
}

/// Reads the shading groups of a file. Only meshes outside PBR-Default are kept; a value
/// this version does not know (a group of a newer version) counts as PBR-Default instead of
/// making the whole file unreadable.
fn lenient_shading<'de, D: Deserializer<'de>>(
    d: D,
) -> Result<BTreeMap<String, MeshShading>, D::Error> {
    let raw = BTreeMap::<String, Value>::deserialize(d)?;
    Ok(raw
        .into_iter()
        .filter_map(|(name, value)| {
            let shading: MeshShading = serde_json::from_value(value).ok()?;
            (shading != MeshShading::PbrDefault).then_some((name, shading))
        })
        .collect())
}

/// Material slot name → id of the material ID it shows, for one mesh.
pub type MeshSlots = BTreeMap<String, String>;

/// What the 3D viewport shows: the imported scene file, its environment, which meshes are
/// hair, which material ID each of their material slots shows and how the hair shader is set
/// (`3D-3`, `3D-6`, `DOC-3`, `MAT-5`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct Scene {
    pub mesh_file: String,
    /// Environment image: a file name of the `hdri` folder, empty for the built-in studio.
    /// `None` in files that do not say (written before version 4): the program keeps the
    /// environment it shows.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hdri: Option<String>,
    /// Shading group per mesh name. Only meshes outside PBR-Default are listed; a mesh that
    /// is not named lies in PBR-Default.
    #[serde(deserialize_with = "lenient_shading")]
    pub shading: BTreeMap<String, MeshShading>,
    /// Mesh name → material slot name → id of a material ID (`MAT-5`). A slot that is not
    /// listed is "automatic": such slots show the material IDs in turn
    /// (`Project::shown_materials`).
    pub slots: BTreeMap<String, MeshSlots>,
    pub hair: HairLook,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Scene {
    /// Shading group of the mesh with this name.
    pub fn shading_of(&self, mesh: &str) -> MeshShading {
        self.shading.get(mesh).copied().unwrap_or_default()
    }

    /// Puts a mesh into a group. PBR-Default removes its entry.
    pub fn set_shading(&mut self, mesh: &str, shading: MeshShading) {
        if shading == MeshShading::PbrDefault {
            self.shading.remove(mesh);
        } else {
            self.shading.insert(mesh.to_owned(), shading);
        }
    }

    /// Id of the material ID assigned to a material slot of a mesh, if one is.
    pub fn slot(&self, mesh: &str, slot: &str) -> Option<&str> {
        self.slots.get(mesh)?.get(slot).map(String::as_str)
    }

    /// Assigns a material ID to a slot; `None` removes the assignment.
    pub fn set_slot(&mut self, mesh: &str, slot: &str, material: Option<&str>) {
        match material {
            Some(id) => {
                self.slots
                    .entry(mesh.to_owned())
                    .or_default()
                    .insert(slot.to_owned(), id.to_owned());
            }
            None => {
                if let Some(of_mesh) = self.slots.get_mut(mesh) {
                    of_mesh.remove(slot);
                    if of_mesh.is_empty() {
                        self.slots.remove(mesh);
                    }
                }
            }
        }
    }

    /// Removes every assignment to the given material ID.
    pub fn forget_material(&mut self, material: &str) {
        for of_mesh in self.slots.values_mut() {
            of_mesh.retain(|_, id| id != material);
        }
        self.slots.retain(|_, of_mesh| !of_mesh.is_empty());
    }
}

/// A rectangle in UV space that corresponds to the UV island of one hair card.
/// The root is the local top edge (`v = 0`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Card {
    pub id: String,
    pub name: String,
    /// Centre in document units.
    pub cx: f64,
    pub cy: f64,
    /// Width across the hair, in document units.
    pub w: f64,
    /// Length root → tip, in document units.
    pub h: f64,
    /// Degrees, clockwise positive.
    pub rot: f64,
    /// Mirrors the content across the card.
    pub mirror: bool,
    pub visible: bool,
    /// Outliner row expanded (UI state that may stay in the file).
    pub open: bool,
    /// Strands placed straight in the card.
    pub strands: Vec<Strand>,
    pub splines: Vec<CustomSpline>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Default for Card {
    fn default() -> Self {
        Self {
            id: String::new(),
            name: String::new(),
            cx: 0.5,
            cy: 0.5,
            w: 0.25,
            h: 0.6,
            rot: 0.0,
            mirror: false,
            visible: true,
            open: false,
            strands: Vec::new(),
            splines: Vec::new(),
            extra: Map::new(),
        }
    }
}

impl Card {
    /// All strands of the card: the direct ones first, then those on custom splines.
    pub fn all_strands(&self) -> impl Iterator<Item = &Strand> {
        self.strands
            .iter()
            .chain(self.splines.iter().flat_map(|s| s.strands.iter()))
    }

    pub fn all_strands_mut(&mut self) -> impl Iterator<Item = &mut Strand> {
        self.strands
            .iter_mut()
            .chain(self.splines.iter_mut().flat_map(|s| s.strands.iter_mut()))
    }
}

/// One Bezier point of a custom spline. Position and handles in card units 0–1; the handles
/// are relative to the point.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct SplinePoint {
    pub u: f64,
    pub v: f64,
    /// Incoming handle (towards the root).
    pub iu: f64,
    pub iv: f64,
    /// Outgoing handle (towards the tip).
    pub ou: f64,
    pub ov: f64,
    /// Broken tangent: the two handles move independently.
    pub corner: bool,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl SplinePoint {
    pub fn new(u: f64, v: f64, iu: f64, iv: f64, ou: f64, ov: f64) -> Self {
        Self {
            u,
            v,
            iu,
            iv,
            ou,
            ov,
            corner: false,
            extra: Map::new(),
        }
    }
}

/// A Bezier curve inside a card. Strands below it follow the curve.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CustomSpline {
    pub id: String,
    pub name: String,
    pub visible: bool,
    pub open: bool,
    pub strands: Vec<Strand>,
    pub pts: Vec<SplinePoint>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl CustomSpline {
    /// The points a new spline starts with: a straight line down the middle of the card.
    pub fn default_points() -> Vec<SplinePoint> {
        vec![
            SplinePoint::new(0.5, 0.04, 0.0, 0.0, 0.0, 0.15),
            SplinePoint::new(0.5, 0.5, 0.0, -0.15, 0.0, 0.15),
            SplinePoint::new(0.5, 0.96, 0.0, -0.15, 0.0, 0.0),
        ]
    }
}

impl Default for CustomSpline {
    fn default() -> Self {
        Self {
            id: String::new(),
            name: String::new(),
            visible: true,
            open: true,
            strands: Vec::new(),
            pts: Self::default_points(),
            extra: Map::new(),
        }
    }
}

/// A point of the thickness curve between root and tip.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct ThickPoint {
    /// Position along the strand, 0 (root) … 1 (tip).
    pub t: f64,
    /// Thickness in ‰ of the short document side.
    pub v: f64,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// A point of a curve parameter of a modifier (the mask curve of Clump): position 0 … 1 and
/// value. The same shape as a point of the thickness curve.
pub type CurvePoint = ThickPoint;

impl ThickPoint {
    pub fn new(t: f64, v: f64) -> Self {
        Self {
            t,
            v,
            extra: Map::new(),
        }
    }
}

/// A strand of hair inside a card. It generates many splines (single hairs).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Strand {
    pub id: String,
    pub name: String,
    pub visible: bool,
    pub open: bool,
    /// Locked: keeps size, position and shape when the card changes (`OBJ-5`).
    pub lock: bool,
    /// Number of splines at quality Render.
    #[serde(deserialize_with = "lenient_u32")]
    pub count: u32,
    #[serde(deserialize_with = "lenient_i64")]
    pub seed: i64,
    /// Centre across the card in card widths (0.5 = middle). On a custom spline: lateral
    /// offset, 0.5 = on the curve.
    pub pos: f64,
    /// Width in card widths.
    pub spread: f64,
    /// Tip spread: 1 = parallel, below 1 converging, above 1 fanning out.
    pub fan: f64,
    /// Root of the strand along the card in card lengths. On a custom spline: start along
    /// the curve as a fraction of its arc length.
    pub off_v: f64,
    /// Length in card lengths. On a custom spline: fraction of the arc length.
    pub length: f64,
    /// Rotation inside the card in degrees (not used on a custom spline).
    pub rot: f64,
    /// Scales the modifier amplitudes; keeps them absolute when a locked strand changes its
    /// card-relative width (see `geom::relock`).
    pub amp_k: f64,
    /// Roots start randomly between 0 % and this position of the strand length.
    pub root_end: f64,
    /// Tips end randomly between this position and 100 %.
    pub tip_start: f64,
    /// Curve shape of the root zone (1 = linear).
    pub root_bias: f64,
    pub tip_bias: f64,
    /// Thickness in ‰ of the short document side.
    pub thick_root: f64,
    pub thick_tip: f64,
    /// Random thickness variation per spline, 0–1.
    pub thick_rand: f64,
    /// Points of the thickness curve between root and tip. Empty = linear.
    pub thick_pts: Vec<ThickPoint>,
    /// `#rrggbb`.
    pub col_root: String,
    pub col_tip: String,
    /// Centre of the root → tip blend along the UV length.
    pub grad_pos: f64,
    pub grad_len: f64,
    /// Brightness variation per spline.
    pub val_var: f64,
    /// Hue variation per spline.
    pub hue_var: f64,
    /// Specular level.
    pub spec: f64,
    /// How the colour is given (`COL-7`): by root and tip colour, or by pigment. The fields
    /// below belong to the pigment; they keep their values while the mode is `Colors`, so
    /// switching back and forth loses nothing. The project file leaves out each of them
    /// while it has its starting value ([`Strand::to_full_value`] has them all).
    #[serde(skip_serializing_if = "ColorMode::is_colors")]
    pub color_mode: ColorMode,
    /// Amount of pigment, 0 (white) … 1 (black).
    #[serde(skip_serializing_if = "is_start_melanin")]
    pub melanin: f64,
    /// Share of the red pigment (pheomelanin) in the pigment, 0 … 1.
    #[serde(skip_serializing_if = "is_start_redness")]
    pub redness: f64,
    /// Dye, `#rrggbb`: multiplied with the pigment colour. White = none.
    #[serde(skip_serializing_if = "is_white")]
    pub dye: String,
    /// Tints over the pigment colour at the root and at the tip, `#rrggbb`; the root → tip
    /// blend (`grad_pos`, `grad_len`) runs between them. White = none.
    #[serde(skip_serializing_if = "is_white")]
    pub tint_root: String,
    #[serde(skip_serializing_if = "is_white")]
    pub tint_tip: String,
    /// Spread of the melanin from hair to hair, 0 … 1.
    #[serde(skip_serializing_if = "is_start_melanin_var")]
    pub melanin_var: f64,
    /// How much of the colour of the pigment is left, 0 (a grey of the same brightness) … 1
    /// (as the pigment gives it): for brown without a red cast (`COL-8`).
    #[serde(skip_serializing_if = "is_start_saturation")]
    pub saturation: f64,
    pub mods: Vec<Modifier>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// How the colour of a strand is given (`COL-7`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum ColorMode {
    /// Root colour and tip colour (`colRoot`, `colTip`).
    #[default]
    Colors,
    /// Pigment: melanin, redness and dye, with two tints (`tintRoot`, `tintTip`).
    Melanin,
}

impl ColorMode {
    pub const ALL: [ColorMode; 2] = [ColorMode::Colors, ColorMode::Melanin];

    /// The value in the project file.
    pub fn key(self) -> &'static str {
        match self {
            ColorMode::Colors => "colors",
            ColorMode::Melanin => "melanin",
        }
    }

    fn is_colors(&self) -> bool {
        *self == ColorMode::Colors
    }
}

/// What the pigment fields of a strand are in a file that does not hold them. These values
/// are part of the file format: a file written while a field had this value does not hold
/// the field, so changing one of them would change what such files mean.
pub const START_MELANIN: f64 = 0.5;
pub const START_REDNESS: f64 = 0.2;
pub const START_MELANIN_VAR: f64 = 0.2;
pub const START_SATURATION: f64 = 1.0;
pub const NO_TINT: &str = "#ffffff";

fn is_start_melanin(v: &f64) -> bool {
    *v == START_MELANIN
}

fn is_start_redness(v: &f64) -> bool {
    *v == START_REDNESS
}

fn is_start_melanin_var(v: &f64) -> bool {
    *v == START_MELANIN_VAR
}

fn is_start_saturation(v: &f64) -> bool {
    *v == START_SATURATION
}

fn is_white(v: &String) -> bool {
    v == NO_TINT
}

/// The strand fields of the pigment (`COL-7`), in the order of the Color tab. The project
/// file leaves out those that have their starting value.
pub const PIGMENT_KEYS: [&str; 8] = [
    "colorMode",
    "melanin",
    "redness",
    "dye",
    "tintRoot",
    "tintTip",
    "melaninVar",
    "saturation",
];

impl Strand {
    /// The JSON form of the strand with every field, also the pigment fields the project
    /// file leaves out while they have their starting values. For everything that reads a
    /// property by its name: the property tabs, copied settings, the answers to scripts.
    pub fn to_full_value(&self) -> Value {
        let mut value = serde_json::to_value(self).expect("strand serialises to JSON");
        if let Value::Object(map) = &mut value {
            for (key, held) in [
                ("colorMode", Value::from(self.color_mode.key())),
                ("melanin", Value::from(self.melanin)),
                ("redness", Value::from(self.redness)),
                ("dye", Value::from(self.dye.as_str())),
                ("tintRoot", Value::from(self.tint_root.as_str())),
                ("tintTip", Value::from(self.tint_tip.as_str())),
                ("melaninVar", Value::from(self.melanin_var)),
                ("saturation", Value::from(self.saturation)),
            ] {
                map.entry(key).or_insert(held);
            }
        }
        value
    }
}

impl Default for Strand {
    fn default() -> Self {
        Self {
            id: String::new(),
            name: String::new(),
            visible: true,
            open: true,
            lock: false,
            count: 200,
            seed: 1,
            pos: 0.5,
            spread: 0.85,
            fan: 1.0,
            off_v: 0.0,
            length: 1.0,
            rot: 0.0,
            amp_k: 1.0,
            root_end: 0.0,
            tip_start: 95.0,
            root_bias: 1.0,
            tip_bias: 1.0,
            thick_root: 2.2,
            thick_tip: 0.6,
            thick_rand: 0.3,
            thick_pts: Vec::new(),
            col_root: "#2b1a10".to_owned(),
            col_tip: "#b08352".to_owned(),
            grad_pos: 0.5,
            grad_len: 0.9,
            val_var: 0.25,
            hue_var: 0.04,
            spec: 0.6,
            color_mode: ColorMode::Colors,
            melanin: START_MELANIN,
            redness: START_REDNESS,
            dye: NO_TINT.to_owned(),
            tint_root: NO_TINT.to_owned(),
            tint_tip: NO_TINT.to_owned(),
            melanin_var: START_MELANIN_VAR,
            saturation: START_SATURATION,
            mods: Vec::new(),
            extra: Map::new(),
        }
    }
}

/// The bake channels (`BAKE-1`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Channel {
    Albedo,
    Alpha,
    Spec,
    Depth,
    Normal,
    Direction,
    RootTip,
    Id,
    Ao,
}

impl Channel {
    pub const ALL: [Channel; 9] = [
        Channel::Albedo,
        Channel::Alpha,
        Channel::Spec,
        Channel::Depth,
        Channel::Normal,
        Channel::Direction,
        Channel::RootTip,
        Channel::Id,
        Channel::Ao,
    ];

    /// Key in the project JSON (`bake.ch`, `bake.suffix`).
    pub fn key(self) -> &'static str {
        match self {
            Channel::Albedo => "albedo",
            Channel::Alpha => "alpha",
            Channel::Spec => "spec",
            Channel::Depth => "depth",
            Channel::Normal => "normal",
            Channel::Direction => "direction",
            Channel::RootTip => "roottip",
            Channel::Id => "id",
            Channel::Ao => "ao",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|c| c.key() == key)
    }

    pub fn label(self) -> &'static str {
        match self {
            Channel::Albedo => "Albedo (Color)",
            Channel::Alpha => "Alpha (Opacity)",
            Channel::Spec => "Specular",
            Channel::Depth => "Depth (Height)",
            Channel::Normal => "Normal",
            Channel::Direction => "Direction (Flow)",
            Channel::RootTip => "Root-Tip",
            Channel::Id => "ID",
            Channel::Ao => "Ambient Occlusion",
        }
    }

    pub fn default_suffix(self) -> &'static str {
        match self {
            Channel::Albedo => "_A",
            Channel::Alpha => "_O",
            Channel::Spec => "_S",
            Channel::Depth => "_D",
            Channel::Normal => "_N",
            Channel::Direction => "_F",
            Channel::RootTip => "_RT",
            Channel::Id => "_ID",
            Channel::Ao => "_AO",
        }
    }
}

macro_rules! per_channel {
    ($(#[$meta:meta])* $name:ident, $ty:ty, $default:expr) => {
        $(#[$meta])*
        #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
        #[serde(default)]
        pub struct $name {
            pub albedo: $ty,
            pub alpha: $ty,
            pub spec: $ty,
            pub depth: $ty,
            pub normal: $ty,
            pub direction: $ty,
            pub roottip: $ty,
            pub id: $ty,
            pub ao: $ty,
            #[serde(flatten)]
            pub extra: Map<String, Value>,
        }

        impl Default for $name {
            fn default() -> Self {
                let f: fn(Channel) -> $ty = $default;
                Self {
                    albedo: f(Channel::Albedo),
                    alpha: f(Channel::Alpha),
                    spec: f(Channel::Spec),
                    depth: f(Channel::Depth),
                    normal: f(Channel::Normal),
                    direction: f(Channel::Direction),
                    roottip: f(Channel::RootTip),
                    id: f(Channel::Id),
                    ao: f(Channel::Ao),
                    extra: Map::new(),
                }
            }
        }

        impl $name {
            pub fn get(&self, channel: Channel) -> &$ty {
                match channel {
                    Channel::Albedo => &self.albedo,
                    Channel::Alpha => &self.alpha,
                    Channel::Spec => &self.spec,
                    Channel::Depth => &self.depth,
                    Channel::Normal => &self.normal,
                    Channel::Direction => &self.direction,
                    Channel::RootTip => &self.roottip,
                    Channel::Id => &self.id,
                    Channel::Ao => &self.ao,
                }
            }

            pub fn get_mut(&mut self, channel: Channel) -> &mut $ty {
                match channel {
                    Channel::Albedo => &mut self.albedo,
                    Channel::Alpha => &mut self.alpha,
                    Channel::Spec => &mut self.spec,
                    Channel::Depth => &mut self.depth,
                    Channel::Normal => &mut self.normal,
                    Channel::Direction => &mut self.direction,
                    Channel::RootTip => &mut self.roottip,
                    Channel::Id => &mut self.id,
                    Channel::Ao => &mut self.ao,
                }
            }
        }
    };
}

per_channel!(
    /// Which channels are baked.
    ChannelFlags,
    bool,
    |_| true
);
per_channel!(
    /// File name suffix per channel.
    ChannelSuffixes,
    String,
    |c| c.default_suffix().to_owned()
);

/// Export file format.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum BakeFormat {
    #[default]
    Png,
    Tga,
    Exr,
}

/// Export packing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum BakePacking {
    /// One file per channel.
    #[default]
    Separate,
    /// Depth / ID / Root-Tip / AO packed into RGBA.
    Unreal,
}

/// Bake and export settings (`BAKE-1` to `BAKE-3`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Bake {
    /// Resolution of the long side in pixels.
    #[serde(deserialize_with = "lenient_u32")]
    pub res: u32,
    /// Supersampling factor (1, 2 or 4).
    #[serde(deserialize_with = "lenient_u32")]
    pub ss: u32,
    /// Padding (dilation) in pixels.
    #[serde(deserialize_with = "lenient_u32")]
    pub pad: u32,
    pub fmt: BakeFormat,
    pub pack: BakePacking,
    /// Output folder.
    pub out: String,
    /// File name pattern with `{project}`, `{id}` (name of the material ID) and `{suffix}`.
    pub pattern: String,
    pub ch: ChannelFlags,
    pub suffix: ChannelSuffixes,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Default for Bake {
    fn default() -> Self {
        Self {
            res: 4096,
            ss: 2,
            pad: 8,
            fmt: BakeFormat::Png,
            pack: BakePacking::Separate,
            out: String::new(),
            pattern: "T_{project}_{id}{suffix}".to_owned(),
            ch: ChannelFlags::default(),
            suffix: ChannelSuffixes::default(),
            extra: Map::new(),
        }
    }
}

impl Bake {
    /// File name (without extension) of a channel for the given project name.
    ///
    /// `id` is the name of the material ID the file belongs to
    /// ([`Project::material_file_ids`]). It is always part of the name, also in a project
    /// with a single material ID (`MAT-7`, decided 2026-12-15): a pattern that does not
    /// mention `{id}` gets it in front of the suffix (`T_{project}_{id}{suffix}`), so that
    /// the texture sets of two material IDs never overwrite each other.
    pub fn file_stem(&self, project: &str, id: &str, channel: Channel) -> String {
        self.stem_with_suffix(project, id, self.suffix.get(channel))
    }

    /// [`Bake::file_stem`] with a suffix of the caller (the packed file).
    pub fn stem_with_suffix(&self, project: &str, id: &str, suffix: &str) -> String {
        let mut pattern = self.pattern.clone();
        if id.is_empty() {
            // No name to write (a caller without a project): no separator is left behind.
            for with_separator in ["_{id}", "{id}_", "-{id}", "{id}-", "{id}"] {
                if pattern.contains(with_separator) {
                    pattern = pattern.replacen(with_separator, "", 1);
                    break;
                }
            }
            pattern = pattern.replace("{id}", "");
        } else if !pattern.contains("{id}") {
            if pattern.contains("{suffix}") {
                pattern = pattern.replacen("{suffix}", "_{id}{suffix}", 1);
            } else {
                pattern.push_str("_{id}");
            }
        }
        pattern
            .replace("{project}", project)
            .replace("{id}", id)
            .replace("{suffix}", suffix)
    }
}

/// Where a strand sits in its material ID ([`Material::find_strand`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StrandLoc {
    pub card: usize,
    /// `Some` if the strand follows a custom spline.
    pub spline: Option<usize>,
    pub index: usize,
}

/// Where a custom spline sits in its material ID.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SplineLoc {
    pub card: usize,
    pub index: usize,
}

/// Where a modifier sits in its material ID.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ModifierLoc {
    pub strand: StrandLoc,
    pub index: usize,
}

impl Project {
    /// An empty project with one material ID and a square UV space (File → New).
    pub fn new_empty() -> Self {
        Self {
            materials: vec![Material {
                ratio: 1.0,
                ..Material::first()
            }],
            ..Self::default()
        }
    }

    /// The first material ID: the one commands without a material ID work on, and the one
    /// the first material of the hair shows when nothing is assigned.
    ///
    /// Panics on a project without material IDs; loading and the commands never leave one.
    pub fn first_material(&self) -> &Material {
        &self.materials[0]
    }

    pub fn material_index(&self, id: &str) -> Option<usize> {
        self.materials.iter().position(|m| m.id == id)
    }

    pub fn material(&self, id: &str) -> Option<&Material> {
        self.materials.iter().find(|m| m.id == id)
    }

    pub fn material_mut(&mut self, id: &str) -> Option<&mut Material> {
        self.materials.iter_mut().find(|m| m.id == id)
    }

    /// Finds a material ID by its id or, failing that, by its name (for scripts and agents).
    pub fn material_by_id_or_name(&self, key: &str) -> Option<usize> {
        self.material_index(key)
            .or_else(|| self.materials.iter().position(|m| m.name == key))
    }

    /// Index of the material ID an outliner entry lies in.
    pub fn material_of(&self, node: &NodeRef) -> Option<usize> {
        self.materials.iter().position(|m| m.contains(node))
    }

    /// Index of the material ID that is assigned to a slot of a mesh (`MAT-5`). `None`:
    /// nothing is assigned, or the assigned material ID is gone; the slot is "automatic"
    /// then, and what it shows depends on the other slots ([`Project::shown_materials`]).
    pub fn assigned_material(&self, mesh: &str, slot: &str) -> Option<usize> {
        self.scene
            .slot(mesh, slot)
            .and_then(|id| self.material_index(id))
    }

    /// The material ID each material slot of the hair meshes shows, as (index, assigned):
    /// **the one rule** for the hair shader, the material window, the mesh UVs of the active
    /// material ID and the MCP tools.
    ///
    /// `hair_slots` are the slots of the meshes under PBR-Hair as (mesh name, material
    /// name), in the order of the material window: meshes in scene order, the slots of each
    /// in file order.
    ///
    /// - A slot with an assignment shows the assigned material ID (`true`).
    /// - Every other slot is "automatic" (`false`) and shows the material IDs **in turn**
    ///   (A2 as decided on 2026-12-16): the distinct material names are counted in the
    ///   order they first appear in `hair_slots`; the first shows the first material ID,
    ///   the second the second, and so on. The same material name shows the same material
    ///   ID on every mesh. Names beyond the number of material IDs show the first one.
    /// - Assigned slots keep their place in that count: it depends on the material names
    ///   only, so assigning one slot never moves what the automatic ones show.
    ///
    /// Meshes outside PBR-Hair (the head) are not in the list and use up no material ID.
    pub fn shown_materials<'a>(
        &self,
        hair_slots: impl IntoIterator<Item = (&'a str, &'a str)>,
    ) -> Vec<(usize, bool)> {
        let mut names: Vec<&str> = Vec::new();
        hair_slots
            .into_iter()
            .map(|(mesh, slot)| {
                let rank = names
                    .iter()
                    .position(|name| *name == slot)
                    .unwrap_or_else(|| {
                        names.push(slot);
                        names.len() - 1
                    });
                match self.assigned_material(mesh, slot) {
                    Some(index) => (index, true),
                    None if rank < self.materials.len() => (rank, false),
                    None => (0, false),
                }
            })
            .collect()
    }

    /// Makes sure there is at least one material ID and that their ids are unique and not
    /// empty. Returns `true` if something was changed.
    pub fn ensure_materials(&mut self) -> bool {
        let mut changed = false;
        if self.materials.is_empty() {
            self.materials.push(Material {
                ratio: 1.0,
                ..Material::first()
            });
            changed = true;
        }
        let mut seen = std::collections::HashSet::new();
        for i in 0..self.materials.len() {
            let id = self.materials[i].id.clone();
            if id.is_empty() || !seen.insert(id) {
                let fresh = self.next_material_id();
                seen.insert(fresh.clone());
                self.materials[i].id = fresh;
                changed = true;
            }
            if self.materials[i].name.trim().is_empty() {
                self.materials[i].name = self.free_material_name();
                changed = true;
            }
        }
        changed
    }

    /// An id for a new material ID: `m<n>` after the highest number in use.
    pub fn next_material_id(&self) -> String {
        let max = self
            .materials
            .iter()
            .filter_map(|m| m.id.strip_prefix('m')?.parse::<u64>().ok())
            .max()
            .unwrap_or(0);
        let mut n = max.saturating_add(1);
        loop {
            let id = format!("m{n}");
            if self.material_index(&id).is_none() {
                return id;
            }
            n = n.saturating_add(1);
        }
    }

    /// A name for a new material ID that no other one has: `ID_01`, `ID_02`, …
    pub fn free_material_name(&self) -> String {
        let mut n = self.materials.len().max(1);
        loop {
            let name = format!("ID_{n:02}");
            if !self.materials.iter().any(|m| m.name == name) {
                return name;
            }
            n += 1;
        }
    }

    /// `base` if no other material ID has that name, otherwise `base_2`, `base_3`, …
    pub fn unique_material_name(&self, base: &str, except: Option<&str>) -> String {
        let taken = |name: &str| {
            self.materials
                .iter()
                .any(|m| m.name == name && Some(m.id.as_str()) != except)
        };
        if !taken(base) {
            return base.to_owned();
        }
        let mut n = 2;
        loop {
            let name = format!("{base}_{n}");
            if !taken(&name) {
                return name;
            }
            n += 1;
        }
    }

    /// All cards of the project, material IDs in order.
    pub fn cards(&self) -> impl Iterator<Item = &Card> {
        self.materials.iter().flat_map(|m| m.cards.iter())
    }

    pub fn cards_mut(&mut self) -> impl Iterator<Item = &mut Card> {
        self.materials.iter_mut().flat_map(|m| m.cards.iter_mut())
    }

    pub fn card(&self, id: &str) -> Option<&Card> {
        self.cards().find(|c| c.id == id)
    }

    pub fn card_mut(&mut self, id: &str) -> Option<&mut Card> {
        self.cards_mut().find(|c| c.id == id)
    }

    pub fn strand(&self, id: &str) -> Option<&Strand> {
        self.materials.iter().find_map(|m| m.strand(id))
    }

    pub fn strand_mut(&mut self, id: &str) -> Option<&mut Strand> {
        self.materials.iter_mut().find_map(|m| m.strand_mut(id))
    }

    pub fn spline(&self, id: &str) -> Option<&CustomSpline> {
        self.materials.iter().find_map(|m| m.spline(id))
    }

    pub fn spline_mut(&mut self, id: &str) -> Option<&mut CustomSpline> {
        self.materials.iter_mut().find_map(|m| m.spline_mut(id))
    }

    pub fn modifier(&self, id: &str) -> Option<&Modifier> {
        self.materials.iter().find_map(|m| m.modifier(id))
    }

    pub fn modifier_mut(&mut self, id: &str) -> Option<&mut Modifier> {
        self.materials.iter_mut().find_map(|m| m.modifier_mut(id))
    }

    /// The card an outliner entry belongs to (a card is its own).
    pub fn card_of(&self, node: &NodeRef) -> Option<&Card> {
        self.materials.iter().find_map(|m| {
            let index = match node.kind {
                NodeKind::Card => m.card_index(&node.id)?,
                NodeKind::Strand => m.find_strand(&node.id)?.card,
                NodeKind::Spline => m.find_spline(&node.id)?.card,
                NodeKind::Modifier => m.find_modifier(&node.id)?.strand.card,
            };
            Some(&m.cards[index])
        })
    }

    /// The strand a modifier belongs to.
    pub fn strand_of_modifier(&self, id: &str) -> Option<&Strand> {
        self.materials.iter().find_map(|m| {
            let loc = m.find_modifier(id)?;
            Some(m.strand_at(loc.strand))
        })
    }

    /// The custom spline a strand follows, if it follows one.
    pub fn spline_of_strand(&self, id: &str) -> Option<&CustomSpline> {
        self.materials.iter().find_map(|m| {
            let loc = m.find_strand(id)?;
            loc.spline.map(|si| &m.cards[loc.card].splines[si])
        })
    }

    /// `true` if an entry of that kind with that id exists.
    pub fn contains(&self, node: &NodeRef) -> bool {
        self.materials.iter().any(|m| m.contains(node))
    }

    /// Calls `f` for every id below the material IDs (cards, splines, strands, modifiers).
    /// The ids of the material IDs themselves count on their own and are not included.
    pub fn for_each_id(&self, mut f: impl FnMut(&str)) {
        for m in &self.materials {
            m.for_each_id(&mut f);
        }
    }

    /// Number of cards in the whole project.
    pub fn card_count(&self) -> usize {
        self.materials.iter().map(|m| m.cards.len()).sum()
    }

    /// Number of strands in the whole project.
    pub fn strand_count(&self) -> usize {
        self.materials.iter().map(Material::strand_count).sum()
    }

    /// Indices of the material IDs that are ticked for the bake (`Material::bake`), in
    /// outliner order: what a bake writes that names no material ID.
    pub fn baked_materials(&self) -> Vec<usize> {
        (0..self.materials.len())
            .filter(|index| self.materials[*index].bake)
            .collect()
    }

    /// The names of the material IDs as they appear in file names (`{id}`), one each, also
    /// for a project with a single material ID; made unique where two share a name.
    pub fn material_file_ids(&self) -> Vec<String> {
        let mut out: Vec<String> = Vec::with_capacity(self.materials.len());
        for m in &self.materials {
            let base = if m.name.trim().is_empty() {
                m.id.clone()
            } else {
                m.name.trim().to_owned()
            };
            let mut name = base.clone();
            let mut n = 2;
            while out.iter().any(|o| o.eq_ignore_ascii_case(&name)) {
                name = format!("{base}_{n}");
                n += 1;
            }
            out.push(name);
        }
        out
    }
}

impl Material {
    pub fn card_index(&self, id: &str) -> Option<usize> {
        self.cards.iter().position(|c| c.id == id)
    }

    pub fn card(&self, id: &str) -> Option<&Card> {
        self.cards.iter().find(|c| c.id == id)
    }

    pub fn card_mut(&mut self, id: &str) -> Option<&mut Card> {
        self.cards.iter_mut().find(|c| c.id == id)
    }

    pub fn find_strand(&self, id: &str) -> Option<StrandLoc> {
        for (ci, card) in self.cards.iter().enumerate() {
            if let Some(index) = card.strands.iter().position(|s| s.id == id) {
                return Some(StrandLoc {
                    card: ci,
                    spline: None,
                    index,
                });
            }
            for (si, spline) in card.splines.iter().enumerate() {
                if let Some(index) = spline.strands.iter().position(|s| s.id == id) {
                    return Some(StrandLoc {
                        card: ci,
                        spline: Some(si),
                        index,
                    });
                }
            }
        }
        None
    }

    pub fn find_spline(&self, id: &str) -> Option<SplineLoc> {
        for (ci, card) in self.cards.iter().enumerate() {
            if let Some(index) = card.splines.iter().position(|s| s.id == id) {
                return Some(SplineLoc { card: ci, index });
            }
        }
        None
    }

    pub fn find_modifier(&self, id: &str) -> Option<ModifierLoc> {
        for (ci, card) in self.cards.iter().enumerate() {
            let direct = card.strands.iter().enumerate().map(|(i, s)| (None, i, s));
            let on_splines = card.splines.iter().enumerate().flat_map(|(si, sp)| {
                sp.strands
                    .iter()
                    .enumerate()
                    .map(move |(i, s)| (Some(si), i, s))
            });
            for (spline, index, strand) in direct.chain(on_splines) {
                if let Some(mi) = strand.mods.iter().position(|m| m.id == id) {
                    return Some(ModifierLoc {
                        strand: StrandLoc {
                            card: ci,
                            spline,
                            index,
                        },
                        index: mi,
                    });
                }
            }
        }
        None
    }

    /// The list a strand lives in (its card's direct strands or a spline's strands).
    pub fn strand_list(&self, loc: StrandLoc) -> &Vec<Strand> {
        match loc.spline {
            Some(si) => &self.cards[loc.card].splines[si].strands,
            None => &self.cards[loc.card].strands,
        }
    }

    pub fn strand_list_mut(&mut self, loc: StrandLoc) -> &mut Vec<Strand> {
        match loc.spline {
            Some(si) => &mut self.cards[loc.card].splines[si].strands,
            None => &mut self.cards[loc.card].strands,
        }
    }

    /// Panics if `loc` is stale; use it right after `find_strand`.
    pub fn strand_at(&self, loc: StrandLoc) -> &Strand {
        &self.strand_list(loc)[loc.index]
    }

    pub fn strand_at_mut(&mut self, loc: StrandLoc) -> &mut Strand {
        &mut self.strand_list_mut(loc)[loc.index]
    }

    pub fn strand(&self, id: &str) -> Option<&Strand> {
        self.find_strand(id).map(|loc| self.strand_at(loc))
    }

    pub fn strand_mut(&mut self, id: &str) -> Option<&mut Strand> {
        self.find_strand(id).map(|loc| self.strand_at_mut(loc))
    }

    pub fn spline(&self, id: &str) -> Option<&CustomSpline> {
        self.find_spline(id)
            .map(|loc| &self.cards[loc.card].splines[loc.index])
    }

    pub fn spline_mut(&mut self, id: &str) -> Option<&mut CustomSpline> {
        self.find_spline(id)
            .map(|loc| &mut self.cards[loc.card].splines[loc.index])
    }

    pub fn modifier(&self, id: &str) -> Option<&Modifier> {
        self.find_modifier(id)
            .map(|loc| &self.strand_at(loc.strand).mods[loc.index])
    }

    pub fn modifier_mut(&mut self, id: &str) -> Option<&mut Modifier> {
        self.find_modifier(id)
            .map(|loc| &mut self.strand_at_mut(loc.strand).mods[loc.index])
    }

    /// `true` if an entry of that kind with that id exists.
    pub fn contains(&self, node: &NodeRef) -> bool {
        match node.kind {
            NodeKind::Card => self.card_index(&node.id).is_some(),
            NodeKind::Strand => self.find_strand(&node.id).is_some(),
            NodeKind::Spline => self.find_spline(&node.id).is_some(),
            NodeKind::Modifier => self.find_modifier(&node.id).is_some(),
        }
    }

    /// Calls `f` for every id below the material ID (cards, splines, strands, modifiers).
    pub fn for_each_id(&self, f: &mut impl FnMut(&str)) {
        for card in &self.cards {
            f(&card.id);
            for spline in &card.splines {
                f(&spline.id);
            }
            for strand in card.all_strands() {
                f(&strand.id);
                for m in &strand.mods {
                    f(&m.id);
                }
            }
        }
    }

    /// Number of strands of the material ID.
    pub fn strand_count(&self) -> usize {
        self.cards.iter().map(|c| c.all_strands().count()).sum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn document_size_follows_ratio_and_orientation() {
        let mut d = Material::default();
        assert_eq!(d.size(), [2.0, 1.0]);
        assert_eq!(d.texture_size(4096), [4096, 2048]);
        d.orient = Orient::Vertical;
        d.ratio = 4.0;
        assert_eq!(d.size(), [1.0, 4.0]);
        assert_eq!(d.texture_size(4096), [1024, 4096]);
        d.ratio = 0.0;
        assert_eq!(d.size(), [1.0, 1.0]);
    }

    #[test]
    fn channel_keys_round_trip() {
        for c in Channel::ALL {
            assert_eq!(Channel::from_key(c.key()), Some(c));
            assert_eq!(serde_json::to_value(c).unwrap(), serde_json::json!(c.key()));
        }
        let bake = Bake::default();
        assert_eq!(
            bake.file_stem("LongHair_A", "ID_01", Channel::RootTip),
            "T_LongHair_A_ID_01_RT"
        );
    }

    /// `MAT-7`: the name of the material ID is always part of the file name, also when the
    /// pattern does not ask for it and also in a project with one material ID.
    #[test]
    fn file_names_carry_the_material_id() {
        let mut bake = Bake::default();
        assert_eq!(bake.pattern, "T_{project}_{id}{suffix}");
        let stem = |bake: &Bake, id| bake.file_stem("Hair", id, Channel::Normal);
        assert_eq!(stem(&bake, "Long"), "T_Hair_Long_N");
        // The pattern of older projects: the name is put in front of the suffix.
        bake.pattern = "T_{project}{suffix}".into();
        assert_eq!(stem(&bake, "Long"), "T_Hair_Long_N");
        assert_eq!(stem(&bake, "ID_01"), "T_Hair_ID_01_N");
        bake.pattern = "T_{id}_{project}{suffix}".into();
        assert_eq!(stem(&bake, "Long"), "T_Long_Hair_N");
        bake.pattern = "{project}".into();
        assert_eq!(stem(&bake, "Long"), "Hair_Long");
        bake.pattern = "{id}".into();
        assert_eq!(stem(&bake, "Long"), "Long");
        // Without a name (no project at hand) the placeholder goes with its separator.
        bake.pattern = "T_{project}_{id}{suffix}".into();
        assert_eq!(stem(&bake, ""), "T_Hair_N");
        assert_eq!(
            Bake::default().stem_with_suffix("Hair", "Fringe", "_Pack"),
            "T_Hair_Fringe_Pack"
        );
    }

    /// The tick of the Bake tab: on by default, also for a file that does not have it.
    #[test]
    fn material_ids_are_ticked_for_the_bake_by_default() {
        let mut p = Project::new_empty();
        assert!(p.first_material().bake);
        assert_eq!(p.baked_materials(), [0]);
        p.materials.push(Material {
            id: "m2".into(),
            name: "Fringe".into(),
            bake: false,
            ..Material::default()
        });
        assert_eq!(p.baked_materials(), [0]);
        p.materials[0].bake = false;
        assert!(p.baked_materials().is_empty());
        let read: Material =
            serde_json::from_str(r#"{"id": "m9", "name": "Old", "cards": []}"#).unwrap();
        assert!(read.bake);
        let written = serde_json::to_value(&p.materials[1]).unwrap();
        assert_eq!(written["bake"], serde_json::json!(false));
    }

    #[test]
    fn material_ids_and_names_are_made_unique() {
        let mut p = Project::new_empty();
        assert_eq!(p.materials.len(), 1);
        assert_eq!(p.first_material().id, FIRST_MATERIAL_ID);
        assert_eq!(p.first_material().size(), [1.0, 1.0]);
        assert_eq!(p.material_file_ids(), [DEFAULT_MATERIAL_NAME]);
        p.materials.push(Material {
            id: "m1".into(),
            name: "ID_01".into(),
            ..Material::default()
        });
        p.materials.push(Material::default());
        assert!(p.ensure_materials());
        let ids: Vec<&str> = p.materials.iter().map(|m| m.id.as_str()).collect();
        assert_eq!(ids, ["m1", "m2", "m3"]);
        assert_eq!(p.materials[2].name, "ID_03");
        assert!(!p.ensure_materials());
        // Two material IDs of the same name still get files of their own.
        assert_eq!(p.material_file_ids(), ["ID_01", "ID_01_2", "ID_03"]);
        assert_eq!(p.unique_material_name("ID_01", None), "ID_01_2");
        assert_eq!(p.unique_material_name("ID_01", Some("m1")), "ID_01_2");
        assert_eq!(p.unique_material_name("ID_03", Some("m3")), "ID_03");
        p.materials.clear();
        assert!(p.ensure_materials());
        assert_eq!(p.materials.len(), 1);
    }

    #[test]
    fn an_assignment_to_a_material_id_that_is_gone_counts_as_none() {
        let mut p = Project::new_empty();
        p.materials.push(Material {
            id: "m2".into(),
            name: "Fringe".into(),
            ..Material::default()
        });
        assert_eq!(p.assigned_material("Hair", "M_A"), None);
        p.scene.set_slot("Hair", "M_A", Some("m2"));
        p.scene.set_slot("Hair", "M_B", Some("gone"));
        assert_eq!(p.assigned_material("Hair", "M_A"), Some(1));
        assert_eq!(p.assigned_material("Hair", "M_B"), None);
        // "gone" is the second material name: automatic, it shows the second material ID.
        assert_eq!(
            p.shown_materials([("Hair", "M_A"), ("Hair", "M_B")]),
            [(1, true), (1, false)]
        );
        p.scene.forget_material("m2");
        assert_eq!(p.scene.slot("Hair", "M_A"), None);
        p.scene.set_slot("Hair", "M_B", None);
        assert!(p.scene.slots.is_empty());
    }

    /// A project with `names.len()` material IDs called as given, ids `m1`, `m2`, ….
    fn with_material_ids(names: &[&str]) -> Project {
        let mut p = Project::new_empty();
        p.materials = names
            .iter()
            .enumerate()
            .map(|(index, name)| Material {
                id: format!("m{}", index + 1),
                name: (*name).to_owned(),
                ..Material::default()
            })
            .collect();
        p
    }

    /// A2 as decided on 2026-12-16: slots without an assignment show the material IDs in
    /// turn, by the order in which their material names first appear.
    #[test]
    fn automatic_slots_show_the_material_ids_in_turn() {
        // Two materials, two material IDs: a mesh with two slots fits without a drag.
        let p = with_material_ids(&["Long", "Fringe"]);
        assert_eq!(
            p.shown_materials([("Hair", "M_Long"), ("Hair", "M_Fringe")]),
            [(0, false), (1, false)]
        );
        // The order of the slots decides, not the names.
        assert_eq!(
            p.shown_materials([("Hair", "M_Fringe"), ("Hair", "M_Long")]),
            [(0, false), (1, false)]
        );
        // The same material name shows the same material ID, also on another mesh.
        let slots = [
            ("Back", "M_Hair"),
            ("Sides", "M_Hair"),
            ("Fringe", "M_Fringe"),
            ("Fringe", "M_Hair"),
            ("Flyaways", "M_Hair"),
        ];
        assert_eq!(
            p.shown_materials(slots),
            [(0, false), (0, false), (1, false), (0, false), (0, false)]
        );
        // One material ID: everything shows it, as before.
        let one = with_material_ids(&["ID_01"]);
        assert!(one
            .shown_materials(slots)
            .iter()
            .all(|shown| *shown == (0, false)));
        // No hair slot, no answer; no panic without material names.
        assert!(p.shown_materials(std::iter::empty()).is_empty());
    }

    /// More materials than material IDs: the ones beyond the count show the first.
    #[test]
    fn materials_beyond_the_material_ids_show_the_first() {
        let p = with_material_ids(&["A", "B"]);
        assert_eq!(
            p.shown_materials([
                ("Hair", "M_1"),
                ("Hair", "M_2"),
                ("Hair", "M_3"),
                ("Other", "M_4"),
                ("Other", "M_2"),
            ]),
            [(0, false), (1, false), (0, false), (0, false), (1, false)]
        );
    }

    /// Moving a material ID in the outliner moves what the automatic slots show with it:
    /// they follow the position, an assignment follows the material ID.
    #[test]
    fn automatic_slots_follow_the_order_of_the_material_ids() {
        let mut p = with_material_ids(&["A", "B", "C"]);
        p.scene.set_slot("Hair", "M_3", Some("m1"));
        let slots = [("Hair", "M_1"), ("Hair", "M_2"), ("Hair", "M_3")];
        assert_eq!(
            p.shown_materials(slots),
            [(0, false), (1, false), (0, true)]
        );
        // "A" (m1) goes to the end.
        let first = p.materials.remove(0);
        p.materials.push(first);
        let shown = p.shown_materials(slots);
        assert_eq!(shown, [(0, false), (1, false), (2, true)]);
        let ids: Vec<&str> = shown
            .iter()
            .map(|(index, _)| p.materials[*index].id.as_str())
            .collect();
        assert_eq!(
            ids,
            ["m2", "m3", "m1"],
            "automatic by place, assigned by id"
        );
    }

    /// An assignment takes its slot out of the automatic rule but not out of the count: the
    /// other slots show what they showed before.
    #[test]
    fn an_assignment_does_not_move_the_automatic_slots() {
        let mut p = with_material_ids(&["A", "B", "C"]);
        let slots = [
            ("Hair", "M_1"),
            ("Hair", "M_2"),
            ("Hair", "M_3"),
            ("Other", "M_2"),
        ];
        let before = p.shown_materials(slots);
        assert_eq!(before, [(0, false), (1, false), (2, false), (1, false)]);
        // The first material gets the third material ID by hand.
        p.scene.set_slot("Hair", "M_1", Some("m3"));
        assert_eq!(
            p.shown_materials(slots),
            [(2, true), (1, false), (2, false), (1, false)]
        );
        // An assignment belongs to one slot of one mesh: the same material name on the other
        // mesh stays automatic.
        p.scene.set_slot("Hair", "M_2", Some("m1"));
        assert_eq!(
            p.shown_materials(slots),
            [(2, true), (0, true), (2, false), (1, false)]
        );
    }

    /// A mesh that leaves the group PBR-Hair leaves the list, and the count starts with what
    /// is left: the automatic slots may show another material ID then, assigned ones not.
    #[test]
    fn the_count_runs_over_the_hair_meshes_only() {
        let mut p = with_material_ids(&["A", "B"]);
        let all = [
            ("Head", "M_Skin"),
            ("Long", "M_Long"),
            ("Fringe", "M_Fringe"),
        ];
        // The head under PBR-Default is not in the list and uses up no material ID.
        assert_eq!(
            p.shown_materials(all[1..].iter().copied()),
            [(0, false), (1, false)]
        );
        // The long hair leaves the group: the fringe is the first material now.
        assert_eq!(p.shown_materials(all[2..].iter().copied()), [(0, false)]);
        // With an assignment it stays where it was.
        p.scene.set_slot("Fringe", "M_Fringe", Some("m2"));
        assert_eq!(p.shown_materials(all[2..].iter().copied()), [(1, true)]);
        // The head joins the group (by mistake): it is the first material then.
        assert_eq!(p.shown_materials(all), [(0, false), (1, false), (1, true)]);
    }

    #[test]
    fn integer_fields_accept_floats() {
        let s: Strand =
            serde_json::from_value(serde_json::json!({"count": 12.0, "seed": 7.4})).unwrap();
        assert_eq!((s.count, s.seed), (12, 7));
        let s: Strand = serde_json::from_value(serde_json::json!({"count": -3})).unwrap();
        assert_eq!(s.count, 0);
    }
}
