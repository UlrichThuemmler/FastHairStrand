//! The settings of an outliner entry, copied apart from the entry itself (`OBJ-12`).
//!
//! Ctrl+C copies whole entries ([`crate::clipboard::Clipboard`]); this is the other store:
//! [`Settings::copy`] takes what the property tab of an entry sets and what makes its look,
//! and [`crate::commands::Command::SettingsPaste`] writes it over entries of the same kind.
//! What makes an entry this one entry stays with it: id, name, visibility, the expanded
//! flag, its children and its place.
//!
//! Which fields count per kind is said in one place, the lists below:
//!
//! - strand: shape and colour ([`STRAND_SETTINGS`], the fields of a strand preset and of a
//!   colour preset together, with both ways of giving the colour, `COL-7`). Not the placement (`pos`, `spread`, `offV`, `length`, `rot`),
//!   not `lock` and `ampK`, which belong to the placement, and not the modifiers, which are
//!   entries of their own. Because the placement stays, a strand in a card and a strand on a
//!   custom spline exchange settings without further rules: the fields that mean something
//!   else on a spline are exactly the ones that are left out.
//! - modifier: all parameters of its type, numbers and curves; never between two types.
//! - card: size, rotation and mirror ([`CARD_SETTINGS`]), not the position.
//! - custom spline: its points ([`SPLINE_SETTINGS`]).
//! - material ID: ratio and orientation ([`MATERIAL_SETTINGS`]).
//!
//! The values are kept under the field names of the project file, so they are checked by the
//! same rules as a project file when they are pasted, and they serialise to JSON:
//! `{"of": "strand", "values": {"count": 240, …}}`, for a modifier
//! `{"of": "modifier", "type": "wave", "values": {"amp": 0.04, …}}`.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::commands::Props;
use crate::model::{ModifierType, NodeKind, NodeRef, Project};

/// The strand fields that are settings: the shape of a strand preset (without its modifiers)
/// and the colour of a colour preset (`presets::SHAPE_KEYS`, `presets::COLOR_KEYS`), then
/// the pigment (`model::PIGMENT_KEYS`).
pub const STRAND_SETTINGS: [&str; 26] = [
    "count",
    "seed",
    "fan",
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
/// The card fields that are settings: width, length, rotation and mirror.
pub const CARD_SETTINGS: [&str; 4] = ["w", "h", "rot", "mirror"];
/// The fields of a custom spline that are settings: the course of the curve.
pub const SPLINE_SETTINGS: [&str; 1] = ["pts"];
/// The fields of a material ID that are settings: the layout of its UV space.
pub const MATERIAL_SETTINGS: [&str; 2] = ["ratio", "orient"];

/// What settings were copied from, and so what they can be pasted to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SettingsKind {
    Material,
    Card,
    Strand,
    Spline,
    /// A modifier of this type; settings never go from one type to another.
    Modifier(ModifierType),
}

impl SettingsKind {
    /// The kind of an entry. `None` if it does not exist, or if it is a modifier of a type
    /// this version does not know (it has no parameters here).
    pub fn of_node(project: &Project, node: &NodeRef) -> Option<Self> {
        match node.kind {
            NodeKind::Card => project.card(&node.id).map(|_| SettingsKind::Card),
            NodeKind::Strand => project.strand(&node.id).map(|_| SettingsKind::Strand),
            NodeKind::Spline => project.spline(&node.id).map(|_| SettingsKind::Spline),
            NodeKind::Modifier => project
                .modifier(&node.id)?
                .modifier_type()
                .map(SettingsKind::Modifier),
        }
    }

    /// The kind of outliner entry these settings belong to; `None` for a material ID, which
    /// is no outliner entry in that sense.
    pub fn node_kind(self) -> Option<NodeKind> {
        match self {
            SettingsKind::Material => None,
            SettingsKind::Card => Some(NodeKind::Card),
            SettingsKind::Strand => Some(NodeKind::Strand),
            SettingsKind::Spline => Some(NodeKind::Spline),
            SettingsKind::Modifier(_) => Some(NodeKind::Modifier),
        }
    }

    /// The field names settings of this kind may hold.
    pub fn keys(self) -> Vec<&'static str> {
        match self {
            SettingsKind::Material => MATERIAL_SETTINGS.to_vec(),
            SettingsKind::Card => CARD_SETTINGS.to_vec(),
            SettingsKind::Strand => STRAND_SETTINGS.to_vec(),
            SettingsKind::Spline => SPLINE_SETTINGS.to_vec(),
            SettingsKind::Modifier(ty) => ty
                .params()
                .iter()
                .map(|p| p.key)
                .chain(ty.curves().iter().map(|c| c.key))
                .collect(),
        }
    }

    /// English name with article for messages: "a strand", "a modifier \"wave\"".
    pub fn label(self) -> String {
        match self {
            SettingsKind::Material => "a material ID".to_owned(),
            SettingsKind::Card => "a card".to_owned(),
            SettingsKind::Strand => "a strand".to_owned(),
            SettingsKind::Spline => "a custom spline".to_owned(),
            SettingsKind::Modifier(ty) => format!("a modifier \"{}\"", ty.tag()),
        }
    }

    fn tag(self) -> &'static str {
        match self {
            SettingsKind::Material => "material",
            SettingsKind::Card => "card",
            SettingsKind::Strand => "strand",
            SettingsKind::Spline => "spline",
            SettingsKind::Modifier(_) => "modifier",
        }
    }
}

/// The JSON form of [`Settings`].
#[derive(Serialize, Deserialize)]
struct Wire {
    of: String,
    /// Type of the modifier (`"wave"`, …); only with `of: "modifier"`.
    #[serde(rename = "type", default, skip_serializing_if = "Option::is_none")]
    modifier: Option<String>,
    #[serde(default)]
    values: Props,
}

/// Copied settings of one entry.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "Wire", into = "Wire")]
pub struct Settings {
    kind: SettingsKind,
    values: Props,
}

impl TryFrom<Wire> for Settings {
    type Error = String;

    fn try_from(wire: Wire) -> Result<Self, String> {
        let kind = match (wire.of.as_str(), wire.modifier.as_deref()) {
            ("material", None) => SettingsKind::Material,
            ("card", None) => SettingsKind::Card,
            ("strand", None) => SettingsKind::Strand,
            ("spline", None) => SettingsKind::Spline,
            ("modifier", Some(tag)) => {
                SettingsKind::Modifier(ModifierType::from_tag(tag).ok_or_else(|| {
                    let known: Vec<&str> = ModifierType::ALL.iter().map(|t| t.tag()).collect();
                    format!(
                        "unknown modifier type \"{tag}\" (known: {})",
                        known.join(", ")
                    )
                })?)
            }
            ("modifier", None) => {
                return Err("settings of a modifier need its \"type\"".to_owned())
            }
            ("material" | "card" | "strand" | "spline", Some(_)) => {
                return Err("\"type\" is only for the settings of a modifier".to_owned())
            }
            (other, _) => {
                return Err(format!(
                    "settings of \"{other}\" are not known (known: material, card, strand, spline, modifier)"
                ))
            }
        };
        Ok(Settings {
            kind,
            values: wire.values,
        })
    }
}

impl From<Settings> for Wire {
    fn from(settings: Settings) -> Self {
        Wire {
            of: settings.kind.tag().to_owned(),
            modifier: match settings.kind {
                SettingsKind::Modifier(ty) => Some(ty.tag().to_owned()),
                _ => None,
            },
            values: settings.values,
        }
    }
}

/// The fields `keys` of the JSON form of `source`, in the order of `keys`.
fn pick<T: Serialize>(source: &T, keys: &[&str]) -> Props {
    let value = serde_json::to_value(source).unwrap_or(Value::Null);
    keys.iter()
        .filter_map(|key| Some(((*key).to_owned(), value.get(*key)?.clone())))
        .collect()
}

impl Settings {
    /// Settings with the given values. The keys are checked when they are pasted.
    pub fn new(kind: SettingsKind, values: Props) -> Self {
        Self { kind, values }
    }

    /// The settings of a card, strand, custom spline or modifier. `None` if the entry does
    /// not exist or is a modifier of a type this version does not know.
    pub fn copy(project: &Project, node: &NodeRef) -> Option<Self> {
        let kind = SettingsKind::of_node(project, node)?;
        let values = match kind {
            SettingsKind::Card => pick(project.card(&node.id)?, &CARD_SETTINGS),
            // The full form: the project file leaves out pigment fields at their starting
            // values, but pasting must set them on the target all the same.
            SettingsKind::Strand => {
                pick(&project.strand(&node.id)?.to_full_value(), &STRAND_SETTINGS)
            }
            SettingsKind::Spline => pick(project.spline(&node.id)?, &SPLINE_SETTINGS),
            SettingsKind::Modifier(_) => project.modifier(&node.id)?.values(),
            SettingsKind::Material => return None,
        };
        Some(Self { kind, values })
    }

    /// The settings of a material ID, given by its id or its name.
    pub fn copy_material(project: &Project, key: &str) -> Option<Self> {
        let index = project.material_by_id_or_name(key)?;
        Some(Self {
            kind: SettingsKind::Material,
            values: pick(&project.materials[index], &MATERIAL_SETTINGS),
        })
    }

    pub fn kind(&self) -> SettingsKind {
        self.kind
    }

    /// Field name of the project file → value.
    pub fn values(&self) -> &Props {
        &self.values
    }

    /// `true` if the entry exists and is of the kind these settings were copied from.
    pub fn fits(&self, project: &Project, node: &NodeRef) -> bool {
        SettingsKind::of_node(project, node) == Some(self.kind)
    }

    pub fn to_json_string(&self) -> String {
        serde_json::to_string(self).expect("settings serialise to JSON")
    }

    /// Reads settings; `None` if the text is something else (the clipboard for whole
    /// entries, for example, or any other text).
    pub fn from_json_str(text: &str) -> Option<Self> {
        serde_json::from_str(text).ok()
    }
}

#[cfg(test)]
#[path = "settings_tests.rs"]
mod tests;
