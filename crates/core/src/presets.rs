//! Colour and strand presets (`OBJ-11`).
//!
//! Presets belong to the program, not to a project. The built-in presets are part of the
//! program ([`PresetLibrary::defaults`]); what the user adds and changes lives in two small
//! JSON documents next to the settings of the application:
//!
//! - `presets.json`: the presets the user made, in the layout of the mockup's preset store,
//!   `{ "format": 2, "colors": [{name, v}], "strands": [{name, v}] }`.
//! - `presets-overrides.json` ([`PresetLibrary::overrides_path`]): what the user changed
//!   about the built-in presets, `{ "colors": [{preset, v}, {preset, deleted}], "strands":
//!   [...] }`. Deleting this file brings the originals back and leaves the user's own
//!   presets alone.
//!
//! Older versions kept everything in `presets.json`, the built-in presets included (no
//! `format`).
//! Such a file is taken over without loss when it is read: see
//! [`PresetLibrary::from_documents`].
//!
//! A colour preset holds colour fields of a strand; a strand preset holds shape and modifiers,
//! but neither placement nor colour.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Map, Value};

use crate::color::{parse_hex_color, StrandColor};
use crate::ids::IdAlloc;
use crate::io::ProjectError;
use crate::model::{ColorMode, Modifier, Strand, ThickPoint, NO_TINT};

/// The strand fields a colour preset of root and tip colour can set (`COLKEYS` of the
/// mockup). A preset of the pigment (`COL-7`) holds `model::PIGMENT_KEYS` in place of the two
/// colours.
pub const COLOR_KEYS: [&str; 7] = [
    "colRoot", "colTip", "gradPos", "gradLen", "valVar", "hueVar", "spec",
];

/// The strand fields a strand preset can set besides the modifiers (`SHAPEKEYS`).
pub const SHAPE_KEYS: [&str; 11] = [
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
];

fn opt_u32<'de, D: Deserializer<'de>>(d: D) -> Result<Option<u32>, D::Error> {
    Ok(Option::<f64>::deserialize(d)?.map(|v| v.round().clamp(0.0, f64::from(u32::MAX)) as u32))
}

fn opt_i64<'de, D: Deserializer<'de>>(d: D) -> Result<Option<i64>, D::Error> {
    Ok(Option::<f64>::deserialize(d)?.map(|v| {
        v.round()
            .clamp(-9_007_199_254_740_992.0, 9_007_199_254_740_992.0) as i64
    }))
}

/// Colour values; fields that are `None` leave the strand as it is.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct ColorValues {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub col_root: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub col_tip: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub grad_pos: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub grad_len: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub val_var: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hue_var: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub spec: Option<f64>,
    /// How the colour is given (`COL-7`). A preset without it that holds a root or a tip
    /// colour is one of colours: see [`ColorValues::mode`].
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color_mode: Option<ColorMode>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub melanin: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub redness: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dye: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tint_root: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tint_tip: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub melanin_var: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub saturation: Option<f64>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl ColorValues {
    /// Only root and tip colour, like the built-in presets of colours.
    pub fn colors(root: &str, tip: &str) -> Self {
        Self {
            col_root: Some(root.to_owned()),
            col_tip: Some(tip.to_owned()),
            ..Self::default()
        }
    }

    /// A pigment without dye and tints, like the built-in presets of the pigment
    /// (`COL-7`).
    pub fn pigment(melanin: f64, redness: f64) -> Self {
        Self {
            color_mode: Some(ColorMode::Melanin),
            melanin: Some(melanin),
            redness: Some(redness),
            dye: Some(NO_TINT.to_owned()),
            tint_root: Some(NO_TINT.to_owned()),
            tint_tip: Some(NO_TINT.to_owned()),
            ..Self::default()
        }
    }

    /// The colour of a strand ("Save colour as preset"): the fields of the way its colour
    /// is given, and the ones both ways share (blend, variation, specular). The values the
    /// strand keeps for the other way are not part of the preset, so applying it leaves
    /// them alone. A preset of colours is written without `colorMode`, as before there
    /// was a second way.
    pub fn from_strand(s: &Strand) -> Self {
        let shared = Self {
            grad_pos: Some(s.grad_pos),
            grad_len: Some(s.grad_len),
            val_var: Some(s.val_var),
            hue_var: Some(s.hue_var),
            spec: Some(s.spec),
            ..Self::default()
        };
        match s.color_mode {
            ColorMode::Colors => Self {
                col_root: Some(s.col_root.clone()),
                col_tip: Some(s.col_tip.clone()),
                ..shared
            },
            ColorMode::Melanin => Self {
                color_mode: Some(ColorMode::Melanin),
                melanin: Some(s.melanin),
                redness: Some(s.redness),
                dye: Some(s.dye.clone()),
                tint_root: Some(s.tint_root.clone()),
                tint_tip: Some(s.tint_tip.clone()),
                melanin_var: Some(s.melanin_var),
                saturation: Some(s.saturation),
                ..shared
            },
        }
    }

    /// The way of giving the colour a strand has after this preset: the one the preset
    /// names; without one, colours if the preset holds a root or a tip colour (every
    /// preset from before there was a second way); otherwise `None`, the strand keeps its
    /// own.
    pub fn mode(&self) -> Option<ColorMode> {
        self.color_mode.or_else(|| {
            (self.col_root.is_some() || self.col_tip.is_some()).then_some(ColorMode::Colors)
        })
    }

    /// Checks the values as the property commands check those of a strand: colours must be
    /// colours, the pigment values lie in 0 … 1.
    pub fn check(&self) -> Result<(), String> {
        for (key, value) in [
            ("colRoot", &self.col_root),
            ("colTip", &self.col_tip),
            ("dye", &self.dye),
            ("tintRoot", &self.tint_root),
            ("tintTip", &self.tint_tip),
        ] {
            if let Some(v) = value {
                if parse_hex_color(v).is_none() {
                    return Err(format!(
                        "\"{key}\" must be a colour like #2b1a10, found \"{v}\""
                    ));
                }
            }
        }
        for (key, value) in [
            ("melanin", self.melanin),
            ("redness", self.redness),
            ("melaninVar", self.melanin_var),
            ("saturation", self.saturation),
        ] {
            if value.is_some_and(|v| !(0.0..=1.0).contains(&v)) {
                return Err(format!(
                    "\"{key}\" must be between 0 and 1, found {}",
                    value.unwrap_or_default()
                ));
            }
        }
        Ok(())
    }

    /// The colours at root and tip a default strand shows with this preset, for a swatch.
    pub fn swatch(&self) -> ([u8; 3], [u8; 3]) {
        let mut strand = Strand::default();
        self.apply_to(&mut strand);
        let color = StrandColor::from_strand(&strand);
        (color.swatch(false), color.swatch(true))
    }

    /// `true` if applying these values would change the strand: one of the fields the
    /// preset holds has another value there. Colours are compared as colours, so `#FFF`
    /// and `#ffffff` are the same.
    pub fn differs_from(&self, s: &Strand) -> bool {
        let color_differs = |mine: &Option<String>, theirs: &str| {
            mine.as_deref().is_some_and(|mine| {
                match (parse_hex_color(mine), parse_hex_color(theirs)) {
                    (Some(a), Some(b)) => a != b,
                    _ => mine != theirs,
                }
            })
        };
        self.mode().is_some_and(|mode| mode != s.color_mode)
            || color_differs(&self.col_root, &s.col_root)
            || color_differs(&self.col_tip, &s.col_tip)
            || color_differs(&self.dye, &s.dye)
            || color_differs(&self.tint_root, &s.tint_root)
            || color_differs(&self.tint_tip, &s.tint_tip)
            || [
                (self.grad_pos, s.grad_pos),
                (self.grad_len, s.grad_len),
                (self.val_var, s.val_var),
                (self.hue_var, s.hue_var),
                (self.spec, s.spec),
                (self.melanin, s.melanin),
                (self.redness, s.redness),
                (self.melanin_var, s.melanin_var),
                (self.saturation, s.saturation),
            ]
            .into_iter()
            .any(|(mine, theirs)| mine.is_some_and(|mine| mine != theirs))
    }

    pub fn apply_to(&self, s: &mut Strand) {
        if let Some(mode) = self.mode() {
            s.color_mode = mode;
        }
        for (src, dst) in [
            (&self.col_root, &mut s.col_root),
            (&self.col_tip, &mut s.col_tip),
            (&self.dye, &mut s.dye),
            (&self.tint_root, &mut s.tint_root),
            (&self.tint_tip, &mut s.tint_tip),
        ] {
            if let Some(v) = src {
                dst.clone_from(v);
            }
        }
        for (src, dst) in [
            (self.grad_pos, &mut s.grad_pos),
            (self.grad_len, &mut s.grad_len),
            (self.val_var, &mut s.val_var),
            (self.hue_var, &mut s.hue_var),
            (self.spec, &mut s.spec),
            (self.melanin, &mut s.melanin),
            (self.redness, &mut s.redness),
            (self.melanin_var, &mut s.melanin_var),
            (self.saturation, &mut s.saturation),
        ] {
            if let Some(v) = src {
                *dst = v;
            }
        }
    }
}

/// Shape of a strand: spline count, seed, tip spread, root/tip zones, thickness and the
/// modifier stack. No placement, no colour. Modifiers are stored without ids.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct StrandShape {
    #[serde(skip_serializing_if = "Option::is_none", deserialize_with = "opt_u32")]
    pub count: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none", deserialize_with = "opt_i64")]
    pub seed: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fan: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub root_end: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tip_start: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub root_bias: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tip_bias: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub thick_root: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub thick_tip: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub thick_rand: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub thick_pts: Option<Vec<ThickPoint>>,
    pub mods: Vec<Modifier>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl StrandShape {
    /// The shape of a strand ("Save strand as preset").
    pub fn from_strand(s: &Strand) -> Self {
        Self {
            count: Some(s.count),
            seed: Some(s.seed),
            fan: Some(s.fan),
            root_end: Some(s.root_end),
            tip_start: Some(s.tip_start),
            root_bias: Some(s.root_bias),
            tip_bias: Some(s.tip_bias),
            thick_root: Some(s.thick_root),
            thick_tip: Some(s.thick_tip),
            thick_rand: Some(s.thick_rand),
            thick_pts: Some(s.thick_pts.clone()),
            mods: s
                .mods
                .iter()
                .map(|m| Modifier {
                    id: String::new(),
                    ..m.clone()
                })
                .collect(),
            extra: Map::new(),
        }
    }

    /// Replaces shape and modifier stack of a strand; placement, colour, name and lock stay.
    /// The modifiers get new ids from `ids`.
    pub fn apply_to(&self, s: &mut Strand, ids: &mut IdAlloc) {
        if let Some(v) = self.count {
            s.count = v;
        }
        if let Some(v) = self.seed {
            s.seed = v;
        }
        for (src, dst) in [
            (self.fan, &mut s.fan),
            (self.root_end, &mut s.root_end),
            (self.tip_start, &mut s.tip_start),
            (self.root_bias, &mut s.root_bias),
            (self.tip_bias, &mut s.tip_bias),
            (self.thick_root, &mut s.thick_root),
            (self.thick_tip, &mut s.thick_tip),
            (self.thick_rand, &mut s.thick_rand),
        ] {
            if let Some(v) = src {
                *dst = v;
            }
        }
        if let Some(v) = &self.thick_pts {
            s.thick_pts = v.clone();
        }
        s.mods = self.mods.clone();
        for m in &mut s.mods {
            ids.reid_modifier(m);
        }
    }
}

impl StrandShape {
    /// `true` if applying this shape would change the strand: one of the fields the preset
    /// holds has another value there, or the modifier stack is another one (the ids of the
    /// modifiers do not count).
    pub fn differs_from(&self, s: &Strand) -> bool {
        self.count.is_some_and(|v| v != s.count)
            || self.seed.is_some_and(|v| v != s.seed)
            || [
                (self.fan, s.fan),
                (self.root_end, s.root_end),
                (self.tip_start, s.tip_start),
                (self.root_bias, s.root_bias),
                (self.tip_bias, s.tip_bias),
                (self.thick_root, s.thick_root),
                (self.thick_tip, s.thick_tip),
                (self.thick_rand, s.thick_rand),
            ]
            .into_iter()
            .any(|(mine, theirs)| mine.is_some_and(|mine| mine != theirs))
            || self.thick_pts.as_ref().is_some_and(|v| *v != s.thick_pts)
            || self.mods.len() != s.mods.len()
            || self
                .mods
                .iter()
                .zip(&s.mods)
                .any(|(a, b)| a.visible != b.visible || a.kind != b.kind || a.extra != b.extra)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct ColorPreset {
    pub name: String,
    pub v: ColorValues,
    /// The built-in preset this one is, by the name it has in the program: `None` for a
    /// preset the user made. A built-in preset keeps this mark when the user changes it;
    /// what was changed is stored apart from the user's own presets.
    #[serde(skip)]
    pub builtin: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct StrandPreset {
    pub name: String,
    pub v: StrandShape,
    /// Like [`ColorPreset::builtin`].
    #[serde(skip)]
    pub builtin: Option<String>,
}

/// `format` of a `presets.json` that holds only the presets of the user.
const OWN_FORMAT: u32 = 2;

/// The number of built-in colour presets a `presets.json` without `"format"` can hold: the
/// versions that wrote such files had these and no more. A built-in preset that came later
/// is not "deleted" just because such a file does not list it.
const LEGACY_COLORS: usize = 6;

/// What `presets.json` holds in format 2: the presets the user made.
#[derive(Serialize, Deserialize, Default)]
#[serde(default)]
struct OwnFile {
    format: u32,
    colors: Vec<ColorPreset>,
    strands: Vec<StrandPreset>,
    #[serde(flatten)]
    extra: Map<String, Value>,
}

/// One entry of the overrides file: what the user changed about one built-in preset.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
struct Override<V> {
    /// Name of the built-in preset in the program.
    preset: String,
    /// The name the user gave it.
    #[serde(skip_serializing_if = "Option::is_none")]
    name: Option<String>,
    /// The values the user gave it.
    #[serde(skip_serializing_if = "Option::is_none")]
    v: Option<V>,
    /// The user deleted it.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    deleted: bool,
    #[serde(flatten)]
    extra: Map<String, Value>,
}

/// Explains the overrides file to whoever opens it.
const OVERRIDES_ABOUT: &str = "Changes to the presets that come with FastHairStrand. Delete \
this file to get the original presets back; your own presets (presets.json) stay.";

/// The overrides file: `presets-overrides.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
struct OverridesFile {
    about: String,
    colors: Vec<Override<ColorValues>>,
    strands: Vec<Override<StrandShape>>,
    #[serde(flatten)]
    extra: Map<String, Value>,
}

impl OverridesFile {
    fn is_empty(&self) -> bool {
        self.colors.is_empty() && self.strands.is_empty() && self.extra.is_empty()
    }
}

/// The two JSON documents a library is stored as ([`PresetLibrary::to_documents`]).
#[derive(Debug, Clone, PartialEq)]
pub struct PresetDocuments {
    /// `presets.json`: the presets the user made.
    pub own: String,
    /// `presets-overrides.json`: the changes to built-in presets.
    pub overrides: String,
    /// `false` if `overrides` holds no change: the file need not exist.
    pub has_overrides: bool,
}

/// What a preset list needs to be split into built-in presets and the user's own.
trait Entry: Sized {
    type Values: Clone + PartialEq;
    fn name(&self) -> &str;
    fn values(&self) -> &Self::Values;
    fn builtin(&self) -> Option<&str>;
    fn make(name: String, v: Self::Values, builtin: Option<String>) -> Self;
}

impl Entry for ColorPreset {
    type Values = ColorValues;
    fn name(&self) -> &str {
        &self.name
    }
    fn values(&self) -> &ColorValues {
        &self.v
    }
    fn builtin(&self) -> Option<&str> {
        self.builtin.as_deref()
    }
    fn make(name: String, v: ColorValues, builtin: Option<String>) -> Self {
        Self { name, v, builtin }
    }
}

impl Entry for StrandPreset {
    type Values = StrandShape;
    fn name(&self) -> &str {
        &self.name
    }
    fn values(&self) -> &StrandShape {
        &self.v
    }
    fn builtin(&self) -> Option<&str> {
        self.builtin.as_deref()
    }
    fn make(name: String, v: StrandShape, builtin: Option<String>) -> Self {
        Self { name, v, builtin }
    }
}

/// Splits the list of a `presets.json` without `"format"` into the built-in presets it holds
/// (by index into `defaults`) and the presets the user made.
///
/// New presets were always added at the end and nothing could be reordered, so the
/// built-in ones are the entries at the start whose names are those of `defaults`, in
/// their order. A later entry with such a name is a preset of the user.
fn split_legacy<P: Entry>(list: Vec<P>, defaults: &[P]) -> (Vec<(usize, P)>, Vec<P>) {
    let mut builtin = Vec::new();
    let mut own = Vec::new();
    let mut next = 0;
    for preset in list {
        let found = if own.is_empty() {
            (next..defaults.len()).find(|&i| defaults[i].name() == preset.name())
        } else {
            None
        };
        match found {
            Some(index) => {
                next = index + 1;
                builtin.push((index, preset));
            }
            None => own.push(preset),
        }
    }
    (builtin, own)
}

/// The overrides that turn `defaults` into the built-in presets found in an old file.
fn legacy_overrides<P: Entry>(found: &[(usize, P)], defaults: &[P]) -> Vec<Override<P::Values>> {
    defaults
        .iter()
        .enumerate()
        .filter_map(|(index, default)| {
            let preset = default.name().to_owned();
            match found.iter().find(|(i, _)| *i == index) {
                None => Some(Override {
                    preset,
                    name: None,
                    v: None,
                    deleted: true,
                    extra: Map::new(),
                }),
                Some((_, p)) if p.values() != default.values() => Some(Override {
                    preset,
                    name: None,
                    v: Some(p.values().clone()),
                    deleted: false,
                    extra: Map::new(),
                }),
                Some(_) => None,
            }
        })
        .collect()
}

/// The built-in presets with the user's changes, then the user's own. Returns the list and
/// the overrides it did not use (for built-in presets this version does not have).
fn merge<P: Entry>(
    defaults: Vec<P>,
    overrides: Vec<Override<P::Values>>,
    own: Vec<P>,
) -> (Vec<P>, Vec<Override<P::Values>>) {
    let mut unused = Vec::new();
    let mut by_default: Vec<Option<Override<P::Values>>> = defaults.iter().map(|_| None).collect();
    for entry in overrides {
        match defaults.iter().position(|d| d.name() == entry.preset) {
            // The first entry for a preset counts.
            Some(index) if by_default[index].is_none() => by_default[index] = Some(entry),
            Some(_) => {}
            None => unused.push(entry),
        }
    }
    let mut list = Vec::with_capacity(defaults.len() + own.len());
    for (default, entry) in defaults.into_iter().zip(by_default) {
        let key = default.name().to_owned();
        match entry {
            Some(entry) if entry.deleted => {}
            Some(entry) => list.push(P::make(
                entry.name.unwrap_or_else(|| key.clone()),
                entry.v.unwrap_or_else(|| default.values().clone()),
                Some(key),
            )),
            None => list.push(default),
        }
    }
    list.extend(
        own.into_iter()
            .map(|p| P::make(p.name().to_owned(), p.values().clone(), None)),
    );
    (list, unused)
}

/// The reverse of [`merge`]: what the list says about the built-in presets, and the presets
/// of the user.
fn split<P: Entry>(
    list: &[P],
    defaults: &[P],
    kept: &[Override<P::Values>],
) -> (Vec<Override<P::Values>>, Vec<P>) {
    let mut overrides: Vec<Override<P::Values>> = defaults
        .iter()
        .filter_map(|default| {
            let key = default.name();
            let preset = key.to_owned();
            match list.iter().find(|p| p.builtin() == Some(key)) {
                None => Some(Override {
                    preset,
                    name: None,
                    v: None,
                    deleted: true,
                    extra: Map::new(),
                }),
                Some(p) => {
                    let name = (p.name() != key).then(|| p.name().to_owned());
                    let v = (p.values() != default.values()).then(|| p.values().clone());
                    (name.is_some() || v.is_some()).then(|| Override {
                        preset,
                        name,
                        v,
                        deleted: false,
                        extra: Map::new(),
                    })
                }
            }
        })
        .collect();
    overrides.extend(kept.iter().cloned());
    let own = list
        .iter()
        .filter(|p| {
            !p.builtin()
                .is_some_and(|key| defaults.iter().any(|d| d.name() == key))
        })
        .map(|p| P::make(p.name().to_owned(), p.values().clone(), None))
        .collect();
    (overrides, own)
}

/// The preset library of the program: the built-in presets (with what the user changed
/// about them) first, then the presets the user made.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct PresetLibrary {
    pub colors: Vec<ColorPreset>,
    pub strands: Vec<StrandPreset>,
    /// Fields of `presets.json` this version does not know; written back unchanged.
    pub extra: Map<String, Value>,
    /// Entries and fields of the overrides file this version cannot use (a built-in preset
    /// it does not have); written back unchanged.
    kept: OverridesFile,
}

fn parse<T: serde::de::DeserializeOwned>(text: &str) -> Result<T, ProjectError> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let value: Value = serde_json::from_str(text).map_err(ProjectError::Json)?;
    serde_json::from_value(value).map_err(ProjectError::Invalid)
}

fn read_optional(path: &Path) -> Result<Option<String>, ProjectError> {
    match std::fs::read_to_string(path) {
        Ok(text) => Ok(Some(text)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(source) => Err(ProjectError::Io {
            path: path.to_owned(),
            source,
        }),
    }
}

fn write(path: &Path, text: &str) -> Result<(), ProjectError> {
    std::fs::write(path, text).map_err(|source| ProjectError::Io {
        path: path.to_owned(),
        source,
    })
}

impl PresetLibrary {
    /// The presets a fresh installation starts with (`defLib` of the mockup).
    pub fn defaults() -> Self {
        const COLORS: [(&str, &str, &str); 6] = [
            ("Brown", "#2b1a10", "#b08352"),
            ("Blonde", "#8a6a3a", "#f1dcae"),
            ("Black", "#060606", "#3a3632"),
            ("Red", "#4a140a", "#d2703a"),
            ("Grey", "#55575c", "#e4e6ea"),
            ("Blue", "#0e1f4a", "#59c4e8"),
        ];
        // Written as JSON so that the modifier defaults come from the modifier table.
        const STRANDS: &str = r#"[
          {"name":"Dense clumps","v":{"count":240,"seed":3,"fan":1,"rootEnd":0,"tipStart":95,"rootBias":1,"tipBias":1,"thickRoot":2.2,"thickTip":0.6,"thickRand":0.3,
            "mods":[{"type":"clump","count":8,"strength":0.75,"bias":1.3,"rand":0.3},{"type":"frizz","amp":0.012,"freq":8,"tipBias":1}]}},
          {"name":"Thin wisps","v":{"count":28,"seed":8,"fan":1.3,"rootEnd":4,"tipStart":70,"rootBias":1,"tipBias":1.6,"thickRoot":1.3,"thickTip":0.4,"thickRand":0.4,
            "mods":[{"type":"frizz","amp":0.06,"freq":5,"tipBias":1},{"type":"wave","amp":0.04,"freq":2,"phaseRand":1,"ampRand":0.5}]}},
          {"name":"Wavy","v":{"count":150,"seed":6,"fan":1,"rootEnd":0,"tipStart":90,"rootBias":1,"tipBias":1,"thickRoot":2,"thickTip":0.6,"thickRand":0.3,
            "mods":[{"type":"wave","amp":0.04,"freq":2.4,"phaseRand":0.35,"ampRand":0.3},{"type":"clump","count":5,"strength":0.5,"bias":1.4,"rand":0.3}]}}
        ]"#;
        // Pigment presets (`COL-7`): name, melanin, redness. They come after the presets of
        // colours and have names of their own; `LEGACY_COLORS` counts on that.
        const PIGMENTS: [(&str, f64, f64); 8] = [
            ("Platinum", 0.1, 0.1),
            ("Golden Blonde", 0.25, 0.4),
            ("Light Brown", 0.4, 0.2),
            ("Medium Brown", 0.5, 0.15),
            ("Dark Brown", 0.7, 0.1),
            ("Jet Black", 0.95, 0.0),
            ("Auburn", 0.6, 0.8),
            ("Copper", 0.42, 1.0),
        ];
        let color = |name: &str, v: ColorValues| ColorPreset {
            name: name.to_owned(),
            v,
            builtin: Some(name.to_owned()),
        };
        Self {
            colors: COLORS
                .iter()
                .map(|(name, root, tip)| color(name, ColorValues::colors(root, tip)))
                .chain(
                    PIGMENTS
                        .iter()
                        .map(|(name, m, r)| color(name, ColorValues::pigment(*m, *r))),
                )
                .collect(),
            strands: serde_json::from_str::<Vec<StrandPreset>>(STRANDS)
                .expect("built-in strand presets are valid JSON")
                .into_iter()
                .map(|preset| StrandPreset {
                    builtin: Some(preset.name.clone()),
                    ..preset
                })
                .collect(),
            extra: Map::new(),
            kept: OverridesFile::default(),
        }
    }

    /// The file with the changes to the built-in presets that belongs to a preset file:
    /// next to it, `presets.json` → `presets-overrides.json`.
    pub fn overrides_path(path: impl AsRef<Path>) -> PathBuf {
        let path = path.as_ref();
        let stem = path
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| "presets".to_owned());
        let name = match path.extension() {
            Some(ext) => format!("{stem}-overrides.{}", ext.to_string_lossy()),
            None => format!("{stem}-overrides"),
        };
        path.with_file_name(name)
    }

    /// The library two documents stand for: `own` is the text of `presets.json`,
    /// `overrides` that of the overrides file; `None` means the file does not exist.
    ///
    /// A `presets.json` of the old layout (no `"format"`) holds everything. Its entries at
    /// the start that carry the names of built-in presets are the built-in ones: one with
    /// other values than the program's is a preset the user changed, a missing one was
    /// deleted, and both go to the overrides when the library is stored the next time.
    /// Everything else in the file is a preset of the user. If there is an overrides
    /// document next to such an old file, it is the newer word about the built-in presets.
    pub fn from_documents(
        own: Option<&str>,
        overrides: Option<&str>,
    ) -> Result<Self, ProjectError> {
        let defaults = Self::defaults();
        let mut kept = match overrides {
            Some(text) => parse::<OverridesFile>(text)?,
            None => OverridesFile::default(),
        };
        let own = match own {
            Some(text) => parse::<OwnFile>(text)?,
            None => OwnFile {
                format: OWN_FORMAT,
                ..OwnFile::default()
            },
        };
        let (own_colors, own_strands) = if own.format >= OWN_FORMAT {
            (own.colors, own.strands)
        } else {
            let known = LEGACY_COLORS.min(defaults.colors.len());
            let (builtin_colors, own_colors) = split_legacy(own.colors, &defaults.colors[..known]);
            let (builtin_strands, own_strands) = split_legacy(own.strands, &defaults.strands);
            if overrides.is_none() {
                let known = LEGACY_COLORS.min(defaults.colors.len());
                kept.colors = legacy_overrides(&builtin_colors, &defaults.colors[..known]);
                kept.strands = legacy_overrides(&builtin_strands, &defaults.strands);
            }
            (own_colors, own_strands)
        };
        let (colors, unused_colors) = merge(defaults.colors, kept.colors, own_colors);
        let (strands, unused_strands) = merge(defaults.strands, kept.strands, own_strands);
        Ok(Self {
            colors,
            strands,
            extra: own.extra,
            kept: OverridesFile {
                about: String::new(),
                colors: unused_colors,
                strands: unused_strands,
                extra: kept.extra,
            },
        })
    }

    /// The library a `presets.json` alone stands for (no overrides file).
    pub fn from_json_str(text: &str) -> Result<Self, ProjectError> {
        Self::from_documents(Some(text), None)
    }

    /// The two documents the library is stored as.
    pub fn to_documents(&self) -> PresetDocuments {
        let defaults = Self::defaults();
        let (colors, own_colors) = split(&self.colors, &defaults.colors, &self.kept.colors);
        let (strands, own_strands) = split(&self.strands, &defaults.strands, &self.kept.strands);
        let overrides = OverridesFile {
            about: OVERRIDES_ABOUT.to_owned(),
            colors,
            strands,
            extra: self.kept.extra.clone(),
        };
        let own = OwnFile {
            format: OWN_FORMAT,
            colors: own_colors,
            strands: own_strands,
            extra: self.extra.clone(),
        };
        PresetDocuments {
            own: serde_json::to_string_pretty(&own).expect("presets serialise to JSON"),
            has_overrides: !overrides.is_empty(),
            overrides: serde_json::to_string_pretty(&overrides)
                .expect("preset overrides serialise to JSON"),
        }
    }

    /// `true` if the preset at `index` came with the program (changed by the user or not).
    pub fn is_builtin_color(&self, index: usize) -> bool {
        self.colors.get(index).is_some_and(|p| p.builtin.is_some())
    }

    /// Like [`PresetLibrary::is_builtin_color`].
    pub fn is_builtin_strand(&self, index: usize) -> bool {
        self.strands.get(index).is_some_and(|p| p.builtin.is_some())
    }

    /// Loads the library from `path` (`presets.json`) and the overrides file next to it
    /// ([`PresetLibrary::overrides_path`]). A missing file is not an error: without both
    /// the program starts with the built-in presets.
    pub fn load_or_default(path: impl AsRef<Path>) -> Result<Self, ProjectError> {
        let path = path.as_ref();
        let own = read_optional(path)?;
        let overrides = read_optional(&Self::overrides_path(path))?;
        Self::from_documents(own.as_deref(), overrides.as_deref())
    }

    /// Like [`PresetLibrary::load_or_default`], but a file that cannot be read or
    /// understood counts as missing instead of spoiling the other one: a broken overrides
    /// file must not hide the user's own presets. Returns the errors along.
    pub fn load_lenient(path: impl AsRef<Path>) -> (Self, Vec<ProjectError>) {
        let path = path.as_ref();
        let mut errors = Vec::new();
        let mut read =
            |file: &Path, check: fn(&str) -> Result<(), ProjectError>| match read_optional(file)
                .and_then(|text| match &text {
                    Some(t) => check(t).map(|()| text),
                    None => Ok(None),
                }) {
                Ok(text) => text,
                Err(error) => {
                    errors.push(error);
                    None
                }
            };
        let own = read(path, |t| parse::<OwnFile>(t).map(|_| ()));
        let overrides = read(&Self::overrides_path(path), |t| {
            parse::<OverridesFile>(t).map(|_| ())
        });
        let library = Self::from_documents(own.as_deref(), overrides.as_deref())
            .expect("both documents were parsed before");
        (library, errors)
    }

    /// Stores the library: the presets of the user in `path`, the changes to built-in
    /// presets in the overrides file next to it. That file is only created once there is
    /// such a change. It is written first: should the program end in between, an old
    /// `presets.json` still holds everything.
    pub fn save(&self, path: impl AsRef<Path>) -> Result<(), ProjectError> {
        let path = path.as_ref();
        let documents = self.to_documents();
        let overrides_path = Self::overrides_path(path);
        if documents.has_overrides || overrides_path.exists() {
            write(&overrides_path, &documents.overrides)?;
        }
        write(path, &documents.own)
    }

    /// Stores the colour of a strand. An empty name becomes "Preset N". Returns the index.
    pub fn add_color(&mut self, name: &str, strand: &Strand) -> usize {
        let name = match name.trim() {
            "" => format!("Preset {}", self.colors.len() + 1),
            n => n.to_owned(),
        };
        self.colors.push(ColorPreset {
            name,
            v: ColorValues::from_strand(strand),
            builtin: None,
        });
        self.colors.len() - 1
    }

    /// Stores the shape of a strand. An empty name becomes the name of the strand.
    pub fn add_strand(&mut self, name: &str, strand: &Strand) -> usize {
        let name = match name.trim() {
            "" => strand.name.clone(),
            n => n.to_owned(),
        };
        self.strands.push(StrandPreset {
            name,
            v: StrandShape::from_strand(strand),
            builtin: None,
        });
        self.strands.len() - 1
    }

    /// "Update Preset" (`COL-4`): writes the colour of a strand over the values of an
    /// existing colour preset. Name and place stay, and so do fields of a newer version;
    /// like a new preset it holds all colour fields afterwards. Returns the preset, `None`
    /// if there is none at `index`.
    pub fn update_color(&mut self, index: usize, strand: &Strand) -> Option<&ColorPreset> {
        let preset = self.colors.get_mut(index)?;
        let extra = std::mem::take(&mut preset.v.extra);
        preset.v = ColorValues {
            extra,
            ..ColorValues::from_strand(strand)
        };
        Some(preset)
    }

    /// Writes shape and modifiers of a strand over an existing strand preset; its name and
    /// place stay.
    pub fn update_strand(&mut self, index: usize, strand: &Strand) -> Option<&StrandPreset> {
        let preset = self.strands.get_mut(index)?;
        let extra = std::mem::take(&mut preset.v.extra);
        preset.v = StrandShape {
            extra,
            ..StrandShape::from_strand(strand)
        };
        Some(preset)
    }

    pub fn remove_color(&mut self, index: usize) -> Option<ColorPreset> {
        (index < self.colors.len()).then(|| self.colors.remove(index))
    }

    pub fn remove_strand(&mut self, index: usize) -> Option<StrandPreset> {
        (index < self.strands.len()).then(|| self.strands.remove(index))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{ModifierKind, ModifierType, Project};

    #[test]
    fn defaults_match_the_mockup() {
        let lib = PresetLibrary::defaults();
        assert_eq!(lib.colors.len(), 6 + PIGMENTS);
        assert_eq!(lib.colors[1].name, "Blonde");
        assert_eq!(lib.colors[1].v.col_tip.as_deref(), Some("#f1dcae"));
        assert_eq!(lib.colors[1].v.grad_pos, None);
        assert_eq!(lib.strands.len(), 3);
        let wisps = &lib.strands[1];
        assert_eq!(
            (wisps.v.count, wisps.v.fan, wisps.v.tip_bias),
            (Some(28), Some(1.3), Some(1.6))
        );
        assert_eq!(wisps.v.thick_pts, None);
        // Parameters the preset does not list come from the modifier table.
        let ModifierKind::Frizz(f) = &wisps.v.mods[0].kind else {
            panic!()
        };
        assert_eq!((f.amp, f.freq, f.pos, f.range), (0.06, 5.0, 0.5, 2.0));
        assert!(wisps.v.mods.iter().all(|m| m.id.is_empty() && m.visible));
    }

    #[test]
    fn library_round_trips_through_json() {
        let mut lib = PresetLibrary::defaults();
        let strand = Strand {
            name: "Source".into(),
            thick_pts: vec![ThickPoint::new(0.4, 3.0)],
            mods: vec![Modifier::new("n77", ModifierType::Bend)],
            ..Strand::default()
        };
        assert_eq!(lib.add_color("", &strand), 14);
        assert_eq!(lib.colors[14].name, "Preset 15");
        assert_eq!(lib.add_strand("  ", &strand), 3);
        assert_eq!(lib.strands[3].name, "Source");
        assert_eq!(lib.add_strand(" Mine ", &strand), 4);
        assert_eq!(lib.strands[4].name, "Mine");

        let text = lib.to_documents().own;
        assert!(!text.contains("\"id\""), "presets carry no ids");
        assert!(!text.contains("gradPos\": null"));
        assert!(
            !text.contains("builtin"),
            "the mark is not part of the file"
        );
        let back = PresetLibrary::from_json_str(&text).unwrap();
        assert_eq!(back, lib);

        assert!(lib.remove_color(99).is_none());
        assert_eq!(lib.remove_strand(3).unwrap().name, "Source");
        assert_eq!(lib.strands.len(), 4);
        // The mockup's stored library loads as it is, unknown fields included.
        let mock = r##"{"colors":[{"name":"X","v":{"colRoot":"#000000","colTip":"#ffffff","future":1}}],"strands":[],"version":2}"##;
        let lib = PresetLibrary::from_json_str(mock).unwrap();
        assert_eq!(lib.colors.last().unwrap().v.extra["future"], 1);
        assert_eq!(lib.extra["version"], 2);
        assert!(PresetLibrary::from_json_str("{").is_err());
        assert!(PresetLibrary::from_json_str(r#"{"colors": 5}"#).is_err());
    }

    /// `COL-4`: "Update Preset" replaces the values of a preset and nothing else.
    #[test]
    fn a_preset_is_updated_in_place() {
        let mock = r##"{"colors":[
            {"name":"Brown","v":{"colRoot":"#2b1a10","colTip":"#b08352"}},
            {"name":"Mine","v":{"colRoot":"#000000","colTip":"#ffffff","future":1},"pinned":true}
        ],"strands":[{"name":"Wavy","v":{"count":10,"mods":[],"later":2}}]}"##;
        let mut lib = PresetLibrary::from_json_str(mock).unwrap();
        let mut strand = Strand {
            col_root: "#112233".into(),
            col_tip: "#445566".into(),
            grad_pos: 0.3,
            spec: 0.9,
            count: 77,
            mods: vec![Modifier::new("n5", ModifierType::Wave)],
            ..Strand::default()
        };
        // The file is of the old layout: the pigment presets, which it cannot know, stand
        // between its built-in preset and the preset of the user.
        let mine = 1 + PIGMENTS;
        // Differs: the colours of the strand are not those of the preset.
        assert!(lib.colors[mine].v.differs_from(&strand));
        let updated = lib.update_color(mine, &strand).expect("preset");
        assert_eq!(updated.name, "Mine");
        assert_eq!(updated.v.col_root.as_deref(), Some("#112233"));
        assert_eq!(updated.v.col_tip.as_deref(), Some("#445566"));
        // All colour fields, like a preset saved anew; unknown fields stay.
        assert_eq!((updated.v.grad_pos, updated.v.spec), (Some(0.3), Some(0.9)));
        assert_eq!(updated.v.extra["future"], 1);
        assert_eq!(lib.colors.len(), mine + 1, "no preset was added");
        assert_eq!(
            lib.colors[0],
            PresetLibrary::from_json_str(mock).unwrap().colors[0]
        );
        assert!(!lib.colors[mine].v.differs_from(&strand));
        // A preset that holds only two colours does not mind the other fields.
        strand.col_root = "#2B1A10".into();
        strand.col_tip = "#b08352".into();
        assert!(
            !lib.colors[0].v.differs_from(&strand),
            "case does not count"
        );
        strand.grad_len = 0.9;
        assert!(!lib.colors[0].v.differs_from(&strand));
        assert!(lib.colors[mine].v.differs_from(&strand));
        strand.col_tip = "#b08353".into();
        assert!(lib.colors[0].v.differs_from(&strand));
        assert!(lib.update_color(mine + 1, &strand).is_none());

        // Strand presets: shape and modifiers, without ids.
        let updated = lib.update_strand(0, &strand).expect("preset");
        assert_eq!((updated.name.as_str(), updated.v.count), ("Wavy", Some(77)));
        assert_eq!(updated.v.mods.len(), 1);
        assert!(updated.v.mods[0].id.is_empty());
        assert_eq!(updated.v.extra["later"], 2);
        assert!(lib.update_strand(1, &strand).is_none());
        // The file keeps what it had besides.
        let documents = lib.to_documents();
        let back = PresetLibrary::from_documents(Some(&documents.own), Some(&documents.overrides))
            .unwrap();
        assert_eq!(back, lib);
    }

    fn color_names(lib: &PresetLibrary) -> Vec<&str> {
        lib.colors.iter().map(|p| p.name.as_str()).collect()
    }

    /// Number of the built-in pigment presets (`COL-7`). They follow the six presets of
    /// colours, and a file of the old layout never lists them.
    const PIGMENTS: usize = 8;

    /// The names of the pigment presets, for lists of expected names.
    fn pigment_names() -> Vec<&'static str> {
        vec![
            "Platinum",
            "Golden Blonde",
            "Light Brown",
            "Medium Brown",
            "Dark Brown",
            "Jet Black",
            "Auburn",
            "Copper",
        ]
    }

    /// `names` with the pigment presets put in after the first `at` of them.
    fn with_pigments(names: &[&'static str], at: usize) -> Vec<&'static str> {
        let mut all = names[..at].to_vec();
        all.extend(pigment_names());
        all.extend(&names[at..]);
        all
    }

    /// The library a version without pigment presets started with: what a file of the old
    /// layout was written from.
    fn legacy_defaults() -> PresetLibrary {
        let mut lib = PresetLibrary::defaults();
        lib.colors.truncate(LEGACY_COLORS);
        lib
    }

    fn strand_names(lib: &PresetLibrary) -> Vec<&str> {
        lib.strands.iter().map(|p| p.name.as_str()).collect()
    }

    /// The file in the old layout (no `"format"`): everything in one list.
    fn legacy_text(lib: &PresetLibrary) -> String {
        serde_json::to_string_pretty(&serde_json::json!({
            "colors": lib.colors,
            "strands": lib.strands,
        }))
        .unwrap()
    }

    /// A `presets.json` of the old layout is taken over without loss: changed built-in
    /// presets, deleted ones and the user's own.
    #[test]
    fn an_old_preset_file_is_taken_over() {
        let mut old = legacy_defaults();
        let strand = Strand {
            name: "Pony".into(),
            col_root: "#1b1512".into(),
            col_tip: "#594430".into(),
            grad_pos: 1.0,
            count: 77,
            mods: vec![Modifier::new("n5", ModifierType::Bend)],
            ..Strand::default()
        };
        // "Update Preset" on Red (`COL-4`), Grey deleted, two presets of the user: one of
        // them carries the name of a built-in preset.
        old.update_color(3, &strand);
        old.remove_color(4);
        old.add_color("Pony", &strand);
        old.add_color("Blonde", &Strand::default());
        old.update_strand(2, &strand);
        old.remove_strand(0);
        old.add_strand("", &strand);
        let text = legacy_text(&old);
        assert!(!text.contains("format"));

        let lib = PresetLibrary::from_json_str(&text).unwrap();
        // The pigment presets came with a later version: the old file does not list
        // them, and that does not delete them.
        assert_eq!(
            color_names(&lib),
            with_pigments(
                &["Brown", "Blonde", "Black", "Red", "Blue", "Pony", "Blonde"],
                5
            )
        );
        assert_eq!(strand_names(&lib), ["Thin wisps", "Wavy", "Pony"]);
        // Nothing is lost: every preset has the values of the old file.
        let taken_over = lib.colors[..5].iter().chain(&lib.colors[5 + PIGMENTS..]);
        for (new, old) in taken_over.zip(&old.colors) {
            assert_eq!((&new.name, &new.v), (&old.name, &old.v));
        }
        for (new, old) in lib.strands.iter().zip(&old.strands) {
            assert_eq!((&new.name, &new.v), (&old.name, &old.v));
        }
        let builtin: Vec<bool> = (0..7 + PIGMENTS).map(|i| lib.is_builtin_color(i)).collect();
        assert_eq!(builtin[..5 + PIGMENTS], [true; 5 + PIGMENTS]);
        assert_eq!(builtin[5 + PIGMENTS..], [false, false]);
        assert!(lib.is_builtin_strand(1) && !lib.is_builtin_strand(2));

        // Stored again, each preset is in its file.
        let documents = lib.to_documents();
        assert!(documents.has_overrides);
        let own: Value = serde_json::from_str(&documents.own).unwrap();
        assert_eq!(own["format"], 2);
        let names = |list: &Value| -> Vec<String> {
            list.as_array()
                .unwrap()
                .iter()
                .map(|p| p["name"].as_str().unwrap().to_owned())
                .collect()
        };
        assert_eq!(names(&own["colors"]), ["Pony", "Blonde"]);
        assert_eq!(names(&own["strands"]), ["Pony"]);
        let overrides: Value = serde_json::from_str(&documents.overrides).unwrap();
        assert!(overrides["about"].as_str().unwrap().contains("Delete"));
        assert_eq!(
            overrides["colors"],
            serde_json::json!([
                {"preset": "Red", "v": lib.colors[3].v},
                {"preset": "Grey", "deleted": true},
            ])
        );
        assert_eq!(
            overrides["strands"],
            serde_json::json!([
                {"preset": "Dense clumps", "deleted": true},
                {"preset": "Wavy", "v": lib.strands[1].v},
            ])
        );
        let back = PresetLibrary::from_documents(Some(&documents.own), Some(&documents.overrides))
            .unwrap();
        assert_eq!(back, lib);

        // Without the overrides the originals are back, and the user's presets stay.
        let reset = PresetLibrary::from_documents(Some(&documents.own), None).unwrap();
        let defaults = PresetLibrary::defaults();
        assert_eq!(reset.colors[..6 + PIGMENTS], defaults.colors[..]);
        assert_eq!(reset.strands[..3], defaults.strands[..]);
        assert_eq!(reset.colors[6 + PIGMENTS..], lib.colors[5 + PIGMENTS..]);
        assert_eq!(reset.strands[3..], lib.strands[2..]);
        assert!(!reset.to_documents().has_overrides);
    }

    /// An old file with untouched built-in presets needs no overrides, whatever fields the
    /// version that wrote it knew.
    #[test]
    fn an_old_file_without_changes_has_no_overrides() {
        let mut old = legacy_defaults();
        old.add_color("Mine", &Strand::default());
        let lib = PresetLibrary::from_json_str(&legacy_text(&old)).unwrap();
        let mut now = PresetLibrary::defaults();
        now.add_color("Mine", &Strand::default());
        assert_eq!(lib, now);
        let documents = lib.to_documents();
        assert!(!documents.has_overrides);
        assert!(!documents.own.contains("Brown"));
        // The built-in presets as the mockup stored them: two colours, short modifiers.
        let short = r##"{"colors":[{"name":"Brown","v":{"colRoot":"#2b1a10","colTip":"#b08352"}}],
          "strands":[{"name":"Thin wisps","v":{"count":28,"seed":8,"fan":1.3,"rootEnd":4,"tipStart":70,
            "rootBias":1,"tipBias":1.6,"thickRoot":1.3,"thickTip":0.4,"thickRand":0.4,
            "mods":[{"type":"frizz","amp":0.06,"freq":5,"tipBias":1},{"type":"wave","amp":0.04,"freq":2,"phaseRand":1,"ampRand":0.5}]}}]}"##;
        let lib = PresetLibrary::from_json_str(short).unwrap();
        assert_eq!(color_names(&lib), with_pigments(&["Brown"], 1));
        assert_eq!(lib.colors[0], PresetLibrary::defaults().colors[0]);
        assert_eq!(lib.strands[0], PresetLibrary::defaults().strands[1]);
        // No file at all: the built-in presets.
        assert_eq!(
            PresetLibrary::from_documents(None, None).unwrap(),
            PresetLibrary::defaults()
        );
    }

    /// A changed built-in preset goes to the overrides, a preset of the user to
    /// `presets.json`; an override this version cannot use is kept.
    #[test]
    fn changes_to_builtin_presets_are_stored_apart() {
        let mut lib = PresetLibrary::defaults();
        assert!(!lib.to_documents().has_overrides);
        let strand = Strand {
            col_tip: "#123456".into(),
            ..Strand::default()
        };
        lib.update_color(3, &strand);
        lib.add_color("Mine", &strand);
        let documents = lib.to_documents();
        assert!(documents.has_overrides);
        let overrides: Value = serde_json::from_str(&documents.overrides).unwrap();
        assert_eq!(overrides["colors"].as_array().unwrap().len(), 1);
        assert_eq!(overrides["colors"][0]["preset"], "Red");
        assert_eq!(overrides["colors"][0]["v"]["colTip"], "#123456");
        assert_eq!(overrides["strands"], serde_json::json!([]));
        assert!(!documents.own.contains("Red"));
        assert!(documents.own.contains("Mine"));

        // Written back to the original values, the override is gone.
        let mut same = lib.clone();
        same.colors[3].v = PresetLibrary::defaults().colors[3].v.clone();
        assert!(!same.to_documents().has_overrides);

        // A renamed built-in preset and one of a later version of the program.
        let later = r##"{"colors":[
            {"preset":"Blue","name":"Sky"},
            {"preset":"Neon","v":{"colRoot":"#00ff00","colTip":"#ff00ff"},"pinned":true},
            {"preset":"Blue","deleted":true}
          ],"strands":[],"schema":7}"##;
        let lib = PresetLibrary::from_documents(None, Some(later)).unwrap();
        assert_eq!(
            color_names(&lib),
            with_pigments(&["Brown", "Blonde", "Black", "Red", "Grey", "Sky"], 6)
        );
        assert_eq!(lib.colors[5].builtin.as_deref(), Some("Blue"));
        assert_eq!(lib.colors[5].v, PresetLibrary::defaults().colors[5].v);
        let overrides: Value = serde_json::from_str(&lib.to_documents().overrides).unwrap();
        assert_eq!(
            overrides["colors"],
            serde_json::json!([
                {"preset": "Blue", "name": "Sky"},
                {"preset": "Neon", "v": {"colRoot": "#00ff00", "colTip": "#ff00ff"}, "pinned": true},
            ])
        );
        assert_eq!(overrides["schema"], 7);

        // An old file next to an overrides file: the overrides are the newer word about
        // the built-in presets, the old file gives the user's own.
        let mut old = legacy_defaults();
        old.add_color("Mine", &strand);
        let lib = PresetLibrary::from_documents(Some(&legacy_text(&old)), Some(later)).unwrap();
        assert_eq!(
            color_names(&lib),
            with_pigments(
                &["Brown", "Blonde", "Black", "Red", "Grey", "Sky", "Mine"],
                6
            )
        );
        assert!(PresetLibrary::from_documents(None, Some("{")).is_err());
    }

    /// `OBJ-14`: a strand preset knows whether a strand still has its shape.
    #[test]
    fn a_strand_shape_knows_whether_a_strand_differs() {
        let lib = PresetLibrary::defaults();
        let mut ids = IdAlloc::for_project(&Project::new_empty());
        let mut strand = Strand {
            pos: 0.3,
            col_root: "#123456".into(),
            ..Strand::default()
        };
        let wavy = &lib.strands[2].v;
        assert!(wavy.differs_from(&strand));
        wavy.apply_to(&mut strand, &mut ids);
        assert!(
            !wavy.differs_from(&strand),
            "the ids of the modifiers do not count"
        );
        // Placement and colour are not part of a strand preset.
        strand.pos = 0.7;
        strand.col_tip = "#abcdef".into();
        assert!(!wavy.differs_from(&strand));
        let same = strand.clone();
        strand.count += 1;
        assert!(wavy.differs_from(&strand));
        strand = same.clone();
        strand.mods[0].visible = false;
        assert!(wavy.differs_from(&strand));
        strand = same.clone();
        strand.mods.pop();
        assert!(wavy.differs_from(&strand));
        strand = same.clone();
        strand.mods.swap(0, 1);
        assert!(wavy.differs_from(&strand));
        strand = same.clone();
        strand.thick_pts = vec![ThickPoint::new(0.5, 2.0)];
        // The built-in preset holds no thickness points: it leaves them alone.
        assert!(!wavy.differs_from(&strand));
        assert!(StrandShape::from_strand(&same).differs_from(&strand));
        assert!(!StrandShape::from_strand(&strand).differs_from(&strand));
    }

    #[test]
    fn colour_values_set_only_what_they_hold() {
        let mut s = Strand::default();
        ColorValues::colors("#000000", "#ffffff").apply_to(&mut s);
        assert_eq!(
            (s.col_root.as_str(), s.col_tip.as_str(), s.grad_pos, s.spec),
            ("#000000", "#ffffff", 0.5, 0.6)
        );
        let full = ColorValues {
            grad_len: Some(0.2),
            spec: Some(1.0),
            ..ColorValues::default()
        };
        full.apply_to(&mut s);
        assert_eq!(
            (s.col_root.as_str(), s.grad_len, s.spec),
            ("#000000", 0.2, 1.0)
        );
        let all = ColorValues::from_strand(&s);
        let keys = serde_json::to_value(&all).unwrap();
        for k in COLOR_KEYS {
            assert!(keys.get(k).is_some(), "{k}");
        }
    }

    #[test]
    fn strand_shape_keeps_placement_and_colour() {
        let source = Strand {
            count: 33,
            seed: 9,
            fan: 1.5,
            root_end: 5.0,
            tip_start: 60.0,
            thick_root: 4.0,
            thick_pts: vec![ThickPoint::new(0.5, 1.0)],
            mods: vec![
                Modifier::new("n5", ModifierType::Wave),
                Modifier::new("n6", ModifierType::Taper),
            ],
            ..Strand::default()
        };
        let shape = StrandShape::from_strand(&source);
        let json = serde_json::to_value(&shape).unwrap();
        for k in SHAPE_KEYS {
            assert!(json.get(k).is_some(), "{k}");
        }

        let mut target = Strand {
            id: "t".into(),
            name: "Target".into(),
            pos: 0.2,
            spread: 0.3,
            off_v: 0.1,
            length: 0.5,
            rot: 12.0,
            lock: true,
            col_root: "#123456".into(),
            mods: vec![Modifier::new("old", ModifierType::Clump)],
            ..Strand::default()
        };
        let mut ids = IdAlloc::for_project(&Project::new_empty());
        shape.apply_to(&mut target, &mut ids);
        assert_eq!(
            (
                target.count,
                target.seed,
                target.fan,
                target.tip_start,
                target.thick_root
            ),
            (33, 9, 1.5, 60.0, 4.0)
        );
        assert_eq!(target.thick_pts, source.thick_pts);
        assert_eq!(target.mods.len(), 2);
        assert_eq!(
            (target.mods[0].id.as_str(), target.mods[1].id.as_str()),
            ("n1", "n2")
        );
        assert_eq!(target.mods[0].modifier_type(), Some(ModifierType::Wave));
        // Untouched: placement, colour, name, lock.
        assert_eq!(
            (
                target.pos,
                target.spread,
                target.off_v,
                target.length,
                target.rot
            ),
            (0.2, 0.3, 0.1, 0.5, 12.0)
        );
        assert_eq!(
            (target.name.as_str(), target.lock, target.col_root.as_str()),
            ("Target", true, "#123456")
        );
    }

    #[test]
    fn integer_fields_accept_floats() {
        let shape: StrandShape = serde_json::from_str(r#"{"count": 12.0, "seed": 3.2}"#).unwrap();
        assert_eq!((shape.count, shape.seed), (Some(12), Some(3)));
    }

    /// `COL-7`: a colour preset remembers the way the colour is given and the values of
    /// that way; the values the strand keeps for the other way are not its business.
    #[test]
    fn a_colour_preset_remembers_the_pigment() {
        let source = Strand {
            color_mode: ColorMode::Melanin,
            melanin: 0.35,
            redness: 0.6,
            melanin_var: 0.5,
            dye: "#ffd0b0".into(),
            tint_root: "#c0c0c0".into(),
            col_root: "#123456".into(),
            spec: 0.9,
            ..Strand::default()
        };
        let values = ColorValues::from_strand(&source);
        assert_eq!(values.mode(), Some(ColorMode::Melanin));
        assert_eq!(
            (values.melanin, values.redness, values.melanin_var),
            (Some(0.35), Some(0.6), Some(0.5))
        );
        assert_eq!(values.dye.as_deref(), Some("#ffd0b0"));
        assert_eq!(values.tint_tip.as_deref(), Some("#ffffff"));
        assert_eq!(
            (values.col_root.as_deref(), values.col_tip.as_deref()),
            (None, None)
        );
        assert_eq!(
            values.spec,
            Some(0.9),
            "blend, variation and specular are shared"
        );
        let json = serde_json::to_value(&values).unwrap();
        assert_eq!(json["colorMode"], "melanin");
        for key in crate::model::PIGMENT_KEYS {
            assert!(json.get(key).is_some(), "{key}");
        }
        assert!(json.get("colRoot").is_none());
        assert_eq!(serde_json::from_value::<ColorValues>(json).unwrap(), values);

        // Applied: the target takes the pigment and keeps its own two colours.
        let mut target = Strand {
            col_root: "#abcdef".into(),
            ..Strand::default()
        };
        assert!(values.differs_from(&target));
        values.apply_to(&mut target);
        assert_eq!(target.color_mode, ColorMode::Melanin);
        assert_eq!((target.melanin, target.redness), (0.35, 0.6));
        assert_eq!(
            (target.dye.as_str(), target.col_root.as_str()),
            ("#ffd0b0", "#abcdef")
        );
        assert!(!values.differs_from(&target));
        // The way alone is a difference, and so is each pigment value.
        target.color_mode = ColorMode::Colors;
        assert!(values.differs_from(&target));
        target.color_mode = ColorMode::Melanin;
        target.redness = 0.61;
        assert!(values.differs_from(&target));
        target.redness = 0.6;
        target.dye = "#FFD0B0".into();
        assert!(!values.differs_from(&target), "case does not count");

        // A preset of colours is written as before the pigment, and switches back.
        let colours = ColorValues::from_strand(&Strand::default());
        let json = serde_json::to_value(&colours).unwrap();
        for key in crate::model::PIGMENT_KEYS {
            assert!(json.get(key).is_none(), "{key}");
        }
        assert_eq!(colours.mode(), Some(ColorMode::Colors));
        assert!(colours.differs_from(&target));
        colours.apply_to(&mut target);
        assert_eq!(target.color_mode, ColorMode::Colors);
        assert_eq!(
            (target.melanin, target.col_root.as_str()),
            (0.35, "#2b1a10")
        );
        // A preset without colours and without a way leaves the way alone.
        let only = ColorValues {
            spec: Some(0.1),
            ..ColorValues::default()
        };
        assert_eq!(only.mode(), None);
        target.color_mode = ColorMode::Melanin;
        only.apply_to(&mut target);
        assert_eq!((target.color_mode, target.spec), (ColorMode::Melanin, 0.1));

        // What a preset must not hold.
        assert!(values.check().is_ok() && colours.check().is_ok());
        let wrong = ColorValues {
            redness: Some(-0.5),
            ..values.clone()
        };
        assert!(wrong
            .check()
            .unwrap_err()
            .contains("\"redness\" must be between 0 and 1"));
        let wrong = ColorValues {
            tint_tip: Some("pale".into()),
            ..values.clone()
        };
        assert!(wrong.check().unwrap_err().contains("\"tintTip\""));

        // "Update Preset" with a strand of the other way turns the preset around.
        let mut lib = PresetLibrary::defaults();
        let updated = lib.update_color(0, &source).expect("preset").clone();
        assert_eq!(updated.name, "Brown");
        assert_eq!(updated.v.mode(), Some(ColorMode::Melanin));
        assert_eq!(updated.v.col_root, None);
        let documents = lib.to_documents();
        let overrides: Value = serde_json::from_str(&documents.overrides).unwrap();
        assert_eq!(overrides["colors"][0]["v"]["colorMode"], "melanin");
        let back = PresetLibrary::from_documents(Some(&documents.own), Some(&documents.overrides))
            .unwrap();
        assert_eq!(back, lib);
    }

    /// `COL-7`: the pigment presets that come with the program.
    #[test]
    fn the_builtin_pigment_presets() {
        let lib = PresetLibrary::defaults();
        assert_eq!(color_names(&lib)[6..], pigment_names()[..]);
        for preset in &lib.colors[..6] {
            assert_eq!(
                preset.v.color_mode, None,
                "{}: as it always was",
                preset.name
            );
            assert_eq!(preset.v.mode(), Some(ColorMode::Colors));
            let json = serde_json::to_value(&preset.v).unwrap();
            assert_eq!(json.as_object().unwrap().len(), 2, "{}", preset.name);
        }
        let mut last = 256;
        for preset in &lib.colors[6..12] {
            assert_eq!(preset.v.mode(), Some(ColorMode::Melanin), "{}", preset.name);
            assert!(preset.v.check().is_ok() && preset.builtin.is_some());
            // From Platinum to Jet Black they get darker.
            let (root, tip) = preset.v.swatch();
            assert_eq!(root, tip, "no tint: one colour from root to tip");
            let red = i32::from(root[0]);
            assert!(red < last, "{}: {root:?}", preset.name);
            last = red;
        }
        // Auburn and Copper are red: clearly more red than green.
        for preset in &lib.colors[12..] {
            let (root, _) = preset.v.swatch();
            assert!(root[0] > root[1] * 3 / 2, "{}: {root:?}", preset.name);
        }
        assert_eq!(lib.colors[12].v.swatch().0, [88, 33, 22]);
        // A preset of colours shows its two colours.
        assert_eq!(lib.colors[0].v.swatch(), ([43, 26, 16], [176, 131, 82]));
        // Their names are their own: none hides a preset of colours.
        let mut names = color_names(&lib);
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), lib.colors.len());
        assert!(!lib.to_documents().has_overrides);
    }

    /// A `presets.json` of the old layout was written before the pigment presets existed:
    /// that it does not list them does not delete them, and a preset of the user with one
    /// of their names stays a preset of the user.
    #[test]
    fn an_old_file_does_not_delete_the_pigment_presets() {
        let old = r##"{"colors":[
            {"name":"Brown","v":{"colRoot":"#2b1a10","colTip":"#b08352"}},
            {"name":"Blonde","v":{"colRoot":"#8a6a3a","colTip":"#f1dcae"}},
            {"name":"Black","v":{"colRoot":"#060606","colTip":"#3a3632"}},
            {"name":"Red","v":{"colRoot":"#4a140a","colTip":"#d2703a"}},
            {"name":"Grey","v":{"colRoot":"#55575c","colTip":"#e4e6ea"}},
            {"name":"Blue","v":{"colRoot":"#0e1f4a","colTip":"#59c4e8"}},
            {"name":"Auburn","v":{"colRoot":"#5a2a12","colTip":"#a8623a"}}
        ],"strands":[]}"##;
        let lib = PresetLibrary::from_json_str(old).unwrap();
        assert_eq!(
            color_names(&lib),
            with_pigments(
                &["Brown", "Blonde", "Black", "Red", "Grey", "Blue", "Auburn"],
                6
            )
        );
        let own = lib.colors.last().unwrap();
        assert_eq!(
            (own.builtin.as_deref(), own.v.mode()),
            (None, Some(ColorMode::Colors))
        );
        assert_eq!(own.v.col_root.as_deref(), Some("#5a2a12"));
        assert_eq!(lib.colors[12].builtin.as_deref(), Some("Auburn"));
        assert_eq!(lib.colors[12].v.mode(), Some(ColorMode::Melanin));
        let documents = lib.to_documents();
        let overrides: Value = serde_json::from_str(&documents.overrides).unwrap();
        assert_eq!(overrides["colors"], serde_json::json!([]));
        let own: Value = serde_json::from_str(&documents.own).unwrap();
        assert_eq!(own["colors"].as_array().unwrap().len(), 1);
        // Deleting a pigment preset is remembered like any other deletion.
        let mut lib = lib;
        lib.remove_color(6);
        let documents = lib.to_documents();
        let overrides: Value = serde_json::from_str(&documents.overrides).unwrap();
        assert_eq!(
            overrides["colors"],
            serde_json::json!([{"preset": "Platinum", "deleted": true}])
        );
        let back = PresetLibrary::from_documents(Some(&documents.own), Some(&documents.overrides))
            .unwrap();
        assert_eq!(back, lib);
    }
}
