//! Modifiers of a strand.
//!
//! All modifier types are declared in one table (`modifier_types!` below). Adding a modifier
//! means adding one entry there and one arm in `generate.rs`; JSON, defaults, the parameter list
//! for the UI and the property commands follow from the table (`MOD-2`).
//!
//! A parameter is a number, or a curve: a list of points between two numbers of the same
//! modifier (`@curve` in the table, [`CurveInfo`]). A number can be a choice between named
//! values (`choices [...]`, the mode of Contain).
//!
//! Every modifier also has a mask ([`MaskParams`]): the same five parameters for all types,
//! which the table adds by itself.

use serde::de::Error as _;
use serde::ser::SerializeMap;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::{Map, Value};

use crate::model::CurvePoint;

/// Static description of one modifier parameter.
///
/// `min`/`max` are the slider range. The number field accepts values above `max` (`IN-3`), so
/// nothing in the core clamps to this range.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ParamInfo {
    /// Field name in the project JSON and in property commands.
    pub key: &'static str,
    /// English label of the mockup (the app translates through its i18n module).
    pub label: &'static str,
    pub min: f64,
    pub max: f64,
    pub step: f64,
    pub default: f64,
    /// Value of a modifier whose JSON does not hold this key: a file written before the
    /// parameter existed. The same as `default`, unless the default would change how such a
    /// file looks (`centerRand` of Clump).
    pub missing: f64,
    /// Where the parameter is shown: with the modifier's own sliders or under its mask.
    pub group: ParamGroup,
    /// Names of the values 0, 1, 2 … if the parameter is a choice and not a slider (the mode
    /// of Contain); empty for a number.
    pub choices: &'static [&'static str],
}

/// The part of a modifier a parameter belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ParamGroup {
    /// What the modifier does.
    Main,
    /// Which hairs it acts on ([`MaskParams`]).
    Mask,
}

/// Static description of a curve parameter of a modifier: points between two numeric
/// parameters of the same modifier, which are its values at the two ends.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CurveInfo {
    /// Field name of the points in the project JSON and in property commands.
    pub key: &'static str,
    /// English label.
    pub label: &'static str,
    /// Key of the numeric parameter that is the value at the start (position 0).
    pub start: &'static str,
    /// Key of the numeric parameter that is the value at the end (position 1).
    pub end: &'static str,
    /// English words for the two ends of its axis: "Left" / "Right" across the strand,
    /// "Root" / "Tip" along it.
    pub axis: (&'static str, &'static str),
    pub group: ParamGroup,
}

/// The mask of a modifier: which hairs it acts on, by where their roots lie across the
/// strand (0 = left edge, 1 = right edge), and how much (`MOD-4`).
///
/// Only hairs between `left` and `right`, and across that window as much as the mask curve
/// says, from `curve_left` through `curve_pts` to `curve_right` (1 = fully, 0 = not at all).
/// The default lets the modifier act on every hair in full.
#[derive(Debug, Clone, PartialEq)]
pub struct MaskParams {
    pub left: f64,
    pub right: f64,
    pub curve_left: f64,
    pub curve_right: f64,
    pub curve_pts: Vec<CurvePoint>,
}

impl Default for MaskParams {
    fn default() -> Self {
        Self {
            left: 0.0,
            right: 1.0,
            curve_left: 1.0,
            curve_right: 1.0,
            curve_pts: Vec::new(),
        }
    }
}

const fn mask_param(key: &'static str, label: &'static str, default: f64) -> ParamInfo {
    ParamInfo {
        key,
        label,
        min: 0.0,
        max: 1.0,
        step: 0.001,
        default,
        missing: default,
        group: ParamGroup::Mask,
        choices: &[],
    }
}

/// The parameters of the mask, the same for every modifier type.
pub const MASK_PARAMS: [ParamInfo; 4] = [
    mask_param("maskLeft", "Mask left", 0.0),
    mask_param("maskRight", "Mask right", 1.0),
    mask_param("curveLeft", "Curve left", 1.0),
    mask_param("curveRight", "Curve right", 1.0),
];

/// The curve of the mask.
pub const MASK_CURVE: CurveInfo = CurveInfo {
    key: "curvePts",
    label: "Mask curve",
    start: "curveLeft",
    end: "curveRight",
    axis: ("Left", "Right"),
    group: ParamGroup::Mask,
};

impl MaskParams {
    /// `true` if the mask lets the modifier act on every hair in full.
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }

    fn get(&self, key: &str) -> Option<f64> {
        match key {
            "maskLeft" => Some(self.left),
            "maskRight" => Some(self.right),
            "curveLeft" => Some(self.curve_left),
            "curveRight" => Some(self.curve_right),
            _ => None,
        }
    }

    fn set(&mut self, key: &str, value: f64) -> bool {
        let field = match key {
            "maskLeft" => &mut self.left,
            "maskRight" => &mut self.right,
            "curveLeft" => &mut self.curve_left,
            "curveRight" => &mut self.curve_right,
            _ => return false,
        };
        *field = value;
        true
    }
}

/// Picks the value for a missing key: the one given in the table, else the default.
macro_rules! missing_value {
    ($default:expr) => {
        $default
    };
    ($default:expr, $missing:expr) => {
        $missing
    };
}

macro_rules! modifier_types {
    ($(
        $(#[$meta:meta])*
        $variant:ident / $params:ident = $tag:literal, $label:literal {
            $( $field:ident : $key:literal, $plabel:literal, $min:expr, $max:expr, $step:expr, $default:expr $(, missing $missing:expr)? $(, choices [ $( $choice:literal ),* ])? ; )*
            $( @curve $cfield:ident : $ckey:literal, $clabel:literal, $cstart:literal, $cend:literal, $cfrom:literal, $cto:literal ; )*
        }
    )*) => {
        /// The kinds of modifiers the core knows.
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        pub enum ModifierType { $( $variant, )* }

        impl ModifierType {
            /// All types in the order of the "+ Mod" menu.
            pub const ALL: &'static [ModifierType] = &[ $( ModifierType::$variant, )* ];

            /// Value of the `type` field in the project JSON.
            pub fn tag(self) -> &'static str {
                match self { $( ModifierType::$variant => $tag, )* }
            }

            /// English display name.
            pub fn label(self) -> &'static str {
                match self { $( ModifierType::$variant => $label, )* }
            }

            pub fn from_tag(tag: &str) -> Option<Self> {
                match tag { $( $tag => Some(ModifierType::$variant), )* _ => None }
            }

            /// Parameters in display order, with slider ranges and defaults: the type's own,
            /// then the mask ([`MASK_PARAMS`]).
            pub fn params(self) -> &'static [ParamInfo] {
                match self {
                    $( ModifierType::$variant => &[ $( ParamInfo {
                        key: $key, label: $plabel, min: $min, max: $max, step: $step, default: $default,
                        missing: missing_value!($default $(, $missing)?),
                        group: ParamGroup::Main,
                        choices: &[ $( $( $choice ),* )? ],
                    }, )* MASK_PARAMS[0], MASK_PARAMS[1], MASK_PARAMS[2], MASK_PARAMS[3] ], )*
                }
            }

            /// Curve parameters in display order: the type's own, then the mask curve.
            pub fn curves(self) -> &'static [CurveInfo] {
                match self {
                    $( ModifierType::$variant => &[ $( CurveInfo {
                        key: $ckey, label: $clabel, start: $cstart, end: $cend,
                        axis: ($cfrom, $cto), group: ParamGroup::Main,
                    }, )* MASK_CURVE ], )*
                }
            }
        }

        $(
            $(#[$meta])*
            #[derive(Debug, Clone, PartialEq)]
            pub struct $params {
                $( pub $field: f64, )*
                $( pub $cfield: Vec<CurvePoint>, )*
                /// Which hairs the modifier acts on.
                pub mask: MaskParams,
            }

            impl Default for $params {
                fn default() -> Self {
                    Self {
                        $( $field: $default, )*
                        $( $cfield: Vec::new(), )*
                        mask: MaskParams::default(),
                    }
                }
            }

            impl $params {
                fn get(&self, key: &str) -> Option<f64> {
                    match key { $( $key => Some(self.$field), )* _ => self.mask.get(key) }
                }
                fn set(&mut self, key: &str, value: f64) -> bool {
                    match key { $( $key => { self.$field = value; true } )* _ => self.mask.set(key, value) }
                }
                fn curve(&self, key: &str) -> Option<&[CurvePoint]> {
                    match key {
                        $( $ckey => Some(&self.$cfield), )*
                        "curvePts" => Some(&self.mask.curve_pts),
                        _ => None,
                    }
                }
                fn set_curve(&mut self, key: &str, points: Vec<CurvePoint>) -> bool {
                    match key {
                        $( $ckey => { self.$cfield = points; true } )*
                        "curvePts" => { self.mask.curve_pts = points; true }
                        _ => false,
                    }
                }
            }
        )*

        /// Type and parameters of a modifier.
        #[derive(Debug, Clone, PartialEq)]
        pub enum ModifierKind {
            $( $variant($params), )*
            /// A type this version does not know (file from a newer version). It is kept as it
            /// is, with its parameters in [`Modifier::extra`], and is not applied.
            Unknown(String),
        }

        impl ModifierKind {
            /// A modifier of the given type with default parameters.
            pub fn new(ty: ModifierType) -> Self {
                match ty { $( ModifierType::$variant => ModifierKind::$variant($params::default()), )* }
            }

            pub fn modifier_type(&self) -> Option<ModifierType> {
                match self {
                    $( ModifierKind::$variant(_) => Some(ModifierType::$variant), )*
                    ModifierKind::Unknown(_) => None,
                }
            }

            /// Value of the `type` field in the project JSON.
            pub fn tag(&self) -> &str {
                match self {
                    $( ModifierKind::$variant(_) => $tag, )*
                    ModifierKind::Unknown(tag) => tag,
                }
            }

            /// The mask of the modifier; `None` for a type this version does not know.
            pub fn mask(&self) -> Option<&MaskParams> {
                match self {
                    $( ModifierKind::$variant(p) => Some(&p.mask), )*
                    ModifierKind::Unknown(_) => None,
                }
            }

            /// Reads a parameter by its JSON key.
            pub fn get(&self, key: &str) -> Option<f64> {
                match self {
                    $( ModifierKind::$variant(p) => p.get(key), )*
                    ModifierKind::Unknown(_) => None,
                }
            }

            /// Writes a parameter by its JSON key. Returns `false` if this type has no such key.
            pub fn set(&mut self, key: &str, value: f64) -> bool {
                match self {
                    $( ModifierKind::$variant(p) => p.set(key, value), )*
                    ModifierKind::Unknown(_) => false,
                }
            }

            /// Reads the points of a curve by its JSON key.
            pub fn curve(&self, key: &str) -> Option<&[CurvePoint]> {
                match self {
                    $( ModifierKind::$variant(p) => p.curve(key), )*
                    ModifierKind::Unknown(_) => None,
                }
            }

            /// Writes the points of a curve by its JSON key. Returns `false` if this type has
            /// no such curve.
            pub fn set_curve(&mut self, key: &str, points: Vec<CurvePoint>) -> bool {
                match self {
                    $( ModifierKind::$variant(p) => p.set_curve(key, points), )*
                    ModifierKind::Unknown(_) => false,
                }
            }
        }
    };
}

modifier_types! {
    /// Pulls splines towards a number of clump centres (`MOD-3`).
    ///
    /// The centres lie evenly across the strand (one clump: in the middle) and move towards
    /// random places with `center_rand` (below zero: towards the mirrored random places, so
    /// the slider goes both ways); `translate_x` shifts them all, -1 = left edge of the
    /// strand, 1 = right edge. Along the hair the pull follows the strength curve, from
    /// `strength_root` through `strength_pts` to `strength_tip`, raised to the power `bias`
    /// (1 = as drawn); the default curve is a straight line from 0 to 1. A new Clump has
    /// `bias` 2: the hairs hang evenly below the root and run together further down, the
    /// soft default curve of FiberShop, which is the square of the length (chosen from
    /// pictures of five shapes; 1.4 before that, as in the mockup).
    ///
    /// A file without `centerRand` was written before the centres could be placed: it keeps
    /// its random centres (1).
    ///
    /// Each clump can go its own way (`MOD-7`): `length_rand` ends the hairs of a clump
    /// earlier by a random share per clump, `curve_rand` moves its strength curve along the
    /// length (each clump gathers at its own height; root and tip keep their values), `wander` lets its centre sway
    /// (amplitude in card widths, growing from the root; `wander_freq` in turns of the noise
    /// per hair length), and `color_var` gives its hairs a brightness and hue random in
    /// common (`COL-9`). All four are 0 in a new Clump and in every older file.
    Clump / ClumpParams = "clump", "Clump" {
        count: "count", "Clumps", 1.0, 40.0, 1.0, 6.0;
        strength: "strength", "Strength", 0.0, 1.0, 0.001, 0.7;
        bias: "bias", "Root→Tip bias", 0.2, 4.0, 0.01, 2.0, missing 1.4;
        rand: "rand", "Randomness", 0.0, 1.0, 0.001, 0.3;
        center_rand: "centerRand", "Center random", -1.0, 1.0, 0.001, 0.0, missing 1.0;
        translate_x: "translateX", "Translate X", -1.0, 1.0, 0.001, 0.0;
        strength_root: "strengthRoot", "Curve root", 0.0, 1.0, 0.001, 0.0;
        strength_tip: "strengthTip", "Curve tip", 0.0, 1.0, 0.001, 1.0;
        length_rand: "lengthRand", "Length random", 0.0, 1.0, 0.001, 0.0;
        curve_rand: "curveRand", "Curve random", 0.0, 1.0, 0.001, 0.0;
        wander: "wander", "Clump sway", 0.0, 1.0, 0.001, 0.0;
        wander_freq: "wanderFreq", "Sway frequency", 0.2, 8.0, 0.01, 1.5;
        color_var: "colorVar", "Clump color", 0.0, 1.0, 0.001, 0.0;
        @curve strength_pts: "strengthPts", "Strength curve", "strengthRoot", "strengthTip", "Root", "Tip";
    }
    /// Sine wave across the strand. Amplitude in card widths. `freq_rand` gives every hair
    /// its own wave length. `per` says what the frequency counts its periods along (`MOD-8`):
    /// each hair from its own root to its own tip (0, as always), the length of the strand
    /// (1) or the length of the card (2). Along the strand or the card, hairs that start and
    /// end at different heights stay in step; along the card, so do strands of different
    /// length and place.
    Wave / WaveParams = "wave", "Wave / Curl" {
        amp: "amp", "Amplitude", 0.0, 4.0, 0.001, 0.03;
        freq: "freq", "Frequency", 0.2, 20.0, 0.01, 3.0;
        phase: "phase", "Phase", 0.0, 1.0, 0.001, 0.0;
        phase_rand: "phaseRand", "Phase random", 0.0, 20.0, 0.001, 1.0;
        amp_rand: "ampRand", "Amp random", 0.0, 1.0, 0.001, 0.5;
        freq_rand: "freqRand", "Freq random", 0.0, 1.0, 0.001, 0.0;
        pos: "pos", "Position", 0.0, 1.0, 0.001, 0.5;
        range: "range", "Range", 0.0, 4.0, 0.001, 2.0;
        per: "per", "Periods per", 0.0, 2.0, 1.0, 0.0, choices ["Hair", "Strand", "Card"];
    }
    /// Value noise across the strand. Amplitude in card widths. With `shared` at 0 every
    /// hair has its own noise; at 1 all hairs follow the same one and the strand kinks as a
    /// whole.
    Frizz / FrizzParams = "frizz", "Frizz (Noise)" {
        amp: "amp", "Amplitude", 0.0, 1.0, 0.001, 0.02;
        freq: "freq", "Frequency", 0.5, 40.0, 0.01, 8.0;
        tip_bias: "tipBias", "Tip bias", 0.0, 50.0, 0.01, 1.0;
        shared: "shared", "Shared noise", 0.0, 1.0, 0.001, 0.0;
        amp_rand: "ampRand", "Amp random", 0.0, 1.0, 0.001, 0.0;
        pos: "pos", "Position", 0.0, 1.0, 0.001, 0.5;
        range: "range", "Range", 0.0, 4.0, 0.001, 2.0;
    }
    /// A share of the splines leaves the strand sideways and lies on top.
    Flyaway / FlyawayParams = "flyaway", "Flyaway" {
        percent: "percent", "Strands", 0.0, 1.0, 0.001, 0.1;
        amp: "amp", "Amount", 0.0, 10.0, 0.001, 0.3;
    }
    /// Shortens splines; above 1 more and more splines are removed completely. `max_len`
    /// limits how long a hair is at most, as a share of the strand length, shorter by a
    /// random share (`rand`); 1 = no limit. With roots that start all along the strand (Root
    /// zone) that gives short hairs scattered over its length (`MOD-9`).
    Cut / CutParams = "cut", "Length Cut" {
        amount: "amount", "Amount", 0.0, 10.0, 0.001, 0.25;
        rand: "rand", "Randomness", 0.0, 1.0, 0.001, 0.8;
        max_len: "maxLen", "Max length", 0.02, 1.0, 0.001, 1.0;
    }
    /// Thins the splines out towards the tip.
    Taper / TaperParams = "taper", "Taper" {
        start: "start", "Start", 0.0, 0.99, 0.001, 0.6;
        power: "power", "Power", 0.2, 4.0, 0.01, 1.2;
    }
    /// Bends the strand into a circular arc between Start and End; beyond End the hair runs
    /// on straight. Angle in degrees over that stretch. `tighten` turns the arc into a spiral
    /// (`MOD-10`): above 0 the turn grows towards End (at 1 it starts straight and ends twice
    /// as tight), so that a lock rolls in at its end; below 0 it is tightest at Start.
    Bend / BendParams = "bend", "Bend" {
        angle: "angle", "Angle °", -360.0, 360.0, 0.1, 10.0;
        start: "start", "Start", 0.0, 0.99, 0.001, 0.0;
        end: "end", "End", 0.0, 1.0, 0.001, 1.0;
        rand: "rand", "Randomness", 0.0, 1.0, 0.001, 0.0;
        tighten: "tighten", "Tighten", -1.0, 1.0, 0.001, 0.0;
    }
    /// Keeps the splines inside the box of the strand (`MOD-5`): the width of the strand and
    /// its length. Mode Cut ends a spline where it leaves the box, and shorter by a random
    /// share (`rand`); mode Bend turns it smoothly so that it never leaves (`soft`: how far
    /// along the strand it gives way, from a tight turn at 0 to a wide one at 1; `depth`: how
    /// far it stays off the border where it comes closest, as a share of how far it would have
    /// left, 0 = it touches). `margin` makes the box narrower on both sides, as a share of half
    /// the strand width, and squeezes the strand into it: a strip along both edges that no hair
    /// reaches. With `rootMargin` off the roots stay where they are and the strand runs from
    /// its full width into the narrow box (over twice the stretch `soft` stands for, in both
    /// modes). It sees the hair as the modifiers above it left it.
    ///
    /// `frame` 1 takes the card as the box instead of the strand (`MOD-11`): a narrow strand
    /// keeps the room of its card, and a strand on a custom spline is held inside the card
    /// wherever its curve runs. The margin is then a share of half the card width that stays
    /// free along both long edges; nothing is squeezed. A strand that is rotated in its card
    /// keeps its own box.
    Contain / ContainParams = "contain", "Contain" {
        mode: "mode", "Mode", 0.0, 1.0, 1.0, 0.0, choices ["Cut", "Bend"];
        rand: "rand", "Cut random", 0.0, 1.0, 0.001, 0.3;
        soft: "soft", "Bend softness", 0.0, 1.0, 0.001, 0.5;
        depth: "depth", "Bend depth", 0.0, 1.0, 0.001, 0.15;
        margin: "margin", "Margin", 0.0, 1.0, 0.001, 0.0;
        root_margin: "rootMargin", "Margin at root", 0.0, 1.0, 1.0, 1.0, choices ["Off", "On"];
        frame: "frame", "Frame", 0.0, 1.0, 1.0, 0.0, choices ["Strand", "Card"];
    }
    /// Gives every hair a slant of its own (`MOD-12`): it runs straight from its root to a
    /// place up to `amount` card widths beside where it would have ended, to either side.
    /// `bow` adds a long arc of its own to every hair, as a share of `amount`. For the hairs
    /// of a lock that belong to no clump and cross the others; it stands below the clumps of
    /// the stack, or they pull the hairs back.
    Slant / SlantParams = "slant", "Slant" {
        amount: "amount", "Amount", 0.0, 1.0, 0.001, 0.2;
        bow: "bow", "Bow", 0.0, 1.0, 0.001, 0.3;
    }
}

/// One entry of a strand's modifier stack.
///
/// In presets and clipboard-free templates `id` is empty and is left out of the JSON.
#[derive(Debug, Clone, PartialEq)]
pub struct Modifier {
    pub id: String,
    /// A hidden modifier is not applied (`OBJ-1`).
    pub visible: bool,
    pub kind: ModifierKind,
    /// Fields this version does not know; written back unchanged.
    pub extra: Map<String, Value>,
}

impl Modifier {
    /// A visible modifier of the given type with default parameters.
    pub fn new(id: impl Into<String>, ty: ModifierType) -> Self {
        Self {
            id: id.into(),
            visible: true,
            kind: ModifierKind::new(ty),
            extra: Map::new(),
        }
    }

    pub fn modifier_type(&self) -> Option<ModifierType> {
        self.kind.modifier_type()
    }

    /// Parameter keys and values in display order.
    pub fn params(&self) -> Vec<(&'static str, f64)> {
        match self.kind.modifier_type() {
            Some(ty) => ty
                .params()
                .iter()
                .filter_map(|p| self.kind.get(p.key).map(|v| (p.key, v)))
                .collect(),
            None => Vec::new(),
        }
    }

    /// The points of the curve parameters, by key, in display order.
    pub fn curves(&self) -> Vec<(&'static str, &[CurvePoint])> {
        match self.kind.modifier_type() {
            Some(ty) => ty
                .curves()
                .iter()
                .filter_map(|c| self.kind.curve(c.key).map(|pts| (c.key, pts)))
                .collect(),
            None => Vec::new(),
        }
    }

    /// All parameters as they stand in the project JSON: the numbers, then the curves.
    pub fn values(&self) -> Map<String, Value> {
        let mut values = Map::new();
        for (key, value) in self.params() {
            values.insert(key.to_owned(), Value::from(value));
        }
        for (key, points) in self.curves() {
            values.insert(
                key.to_owned(),
                serde_json::to_value(points).unwrap_or(Value::Null),
            );
        }
        values
    }

    /// Sets one parameter from its JSON value: a number, or the points of a curve. The error
    /// is a sentence for the user.
    pub fn set_value(&mut self, key: &str, value: &Value) -> Result<(), String> {
        let tag = self.kind.tag().to_owned();
        if self.kind.curve(key).is_some() {
            let points: Vec<CurvePoint> = serde_json::from_value(value.clone()).map_err(|e| {
                format!("modifier \"{tag}\": \"{key}\" must be a list of points like [{{\"t\": 0.5, \"v\": 0.3}}] ({e})")
            })?;
            self.kind.set_curve(key, points);
            return Ok(());
        }
        // An unknown key first: "must be a number" would be the wrong thing to say about it.
        if self.kind.get(key).is_none() {
            let known: Vec<&str> = self.modifier_type().map_or(Vec::new(), |t| {
                t.params()
                    .iter()
                    .map(|p| p.key)
                    .chain(t.curves().iter().map(|c| c.key))
                    .collect()
            });
            return Err(format!(
                "modifier \"{tag}\" has no parameter \"{key}\" (known: {})",
                known.join(", ")
            ));
        }
        let n = value
            .as_f64()
            .ok_or_else(|| format!("\"{key}\" must be a number, found {value}"))?;
        self.kind.set(key, n);
        Ok(())
    }

    /// Builds a modifier from a JSON object. Missing parameters get the value of
    /// [`ParamInfo::missing`] (their defaults, with the exceptions named there), which is
    /// also how older files are migrated; unknown fields are kept in `extra`.
    pub fn from_map(mut map: Map<String, Value>) -> Result<Self, String> {
        let id = match map.remove("id") {
            Some(Value::String(s)) => s,
            None | Some(Value::Null) => String::new(),
            Some(other) => return Err(format!("modifier id must be a string, found {other}")),
        };
        let tag = match map.remove("type") {
            Some(Value::String(s)) => s,
            _ => return Err("modifier without a \"type\" string".to_owned()),
        };
        let visible = match map.remove("visible") {
            Some(Value::Bool(b)) => b,
            None | Some(Value::Null) => true,
            Some(other) => {
                return Err(format!(
                    "modifier \"visible\" must be true or false, found {other}"
                ))
            }
        };
        let kind = match ModifierType::from_tag(&tag) {
            Some(ty) => {
                let mut kind = ModifierKind::new(ty);
                for p in ty.params() {
                    match map.remove(p.key) {
                        None | Some(Value::Null) => {
                            kind.set(p.key, p.missing);
                        }
                        Some(v) => {
                            let n = v.as_f64().ok_or_else(|| {
                                format!(
                                    "modifier \"{tag}\": \"{}\" must be a number, found {v}",
                                    p.key
                                )
                            })?;
                            kind.set(p.key, n);
                        }
                    }
                }
                for c in ty.curves() {
                    match map.remove(c.key) {
                        None | Some(Value::Null) => {}
                        Some(v) => {
                            let points: Vec<CurvePoint> =
                                serde_json::from_value(v).map_err(|e| {
                                    format!(
                                        "modifier \"{tag}\": \"{}\" must be a list of points ({e})",
                                        c.key
                                    )
                                })?;
                            kind.set_curve(c.key, points);
                        }
                    }
                }
                kind
            }
            None => ModifierKind::Unknown(tag),
        };
        Ok(Self {
            id,
            visible,
            kind,
            extra: map,
        })
    }
}

impl Serialize for Modifier {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        // Written by hand to keep the field order of the mockup: id, type, visible, parameters.
        let mut map = serializer.serialize_map(None)?;
        if !self.id.is_empty() {
            map.serialize_entry("id", &self.id)?;
        }
        map.serialize_entry("type", self.kind.tag())?;
        map.serialize_entry("visible", &self.visible)?;
        for (key, value) in self.params() {
            map.serialize_entry(key, &value)?;
        }
        for (key, points) in self.curves() {
            map.serialize_entry(key, points)?;
        }
        for (key, value) in &self.extra {
            map.serialize_entry(key, value)?;
        }
        map.end()
    }
}

impl<'de> Deserialize<'de> for Modifier {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let map = Map::<String, Value>::deserialize(deserializer)?;
        Modifier::from_map(map).map_err(D::Error::custom)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn defaults_match_the_mockup_table() {
        let m = Modifier::new("n1", ModifierType::Wave);
        assert_eq!(
            m.params(),
            vec![
                ("amp", 0.03),
                ("freq", 3.0),
                ("phase", 0.0),
                ("phaseRand", 1.0),
                ("ampRand", 0.5),
                ("freqRand", 0.0),
                ("pos", 0.5),
                ("range", 2.0),
                ("per", 0.0),
                // The mask every modifier has.
                ("maskLeft", 0.0),
                ("maskRight", 1.0),
                ("curveLeft", 1.0),
                ("curveRight", 1.0)
            ]
        );
        for ty in ModifierType::ALL {
            assert_eq!(ModifierType::from_tag(ty.tag()), Some(*ty));
            assert!(!ty.params().is_empty());
        }
    }

    #[test]
    fn missing_parameters_get_defaults() {
        let m: Modifier =
            serde_json::from_value(json!({"id": "a", "type": "frizz", "amp": 0.5})).unwrap();
        let ModifierKind::Frizz(p) = m.kind else {
            panic!("wrong kind")
        };
        assert_eq!(p.amp, 0.5);
        assert_eq!(p.freq, 8.0);
        assert_eq!(p.range, 2.0);
        assert!(m.visible);
    }

    #[test]
    fn unknown_type_and_fields_survive_a_round_trip() {
        let src = json!({"id": "x", "type": "braid", "visible": false, "twist": 3, "nested": {"a": [1, 2]}});
        let m: Modifier = serde_json::from_value(src.clone()).unwrap();
        assert_eq!(m.kind, ModifierKind::Unknown("braid".into()));
        assert_eq!(serde_json::to_value(&m).unwrap(), src);

        // A known type keeps fields it does not know, and writes the ones a file from an
        // older version did not have yet (the mask).
        let src = json!({"id": "y", "type": "taper", "visible": true, "start": 0.5, "power": 2.0, "future": "yes"});
        let m: Modifier = serde_json::from_value(src.clone()).unwrap();
        assert_eq!(m.extra.get("future"), Some(&json!("yes")));
        let written = serde_json::to_value(&m).unwrap();
        assert_eq!(
            written,
            json!({"id": "y", "type": "taper", "visible": true, "start": 0.5, "power": 2.0,
                "maskLeft": 0.0, "maskRight": 1.0, "curveLeft": 1.0, "curveRight": 1.0,
                "curvePts": [], "future": "yes"})
        );
        assert_eq!(serde_json::from_value::<Modifier>(written).unwrap(), m);
    }

    #[test]
    fn wrong_types_are_errors_not_panics() {
        assert!(serde_json::from_value::<Modifier>(json!({"type": "wave", "amp": "big"})).is_err());
        assert!(serde_json::from_value::<Modifier>(json!({"id": "a"})).is_err());
        assert!(serde_json::from_value::<Modifier>(json!([1, 2])).is_err());
    }

    #[test]
    fn get_and_set_by_key() {
        let mut k = ModifierKind::new(ModifierType::Bend);
        assert_eq!(k.get("angle"), Some(10.0));
        assert!(k.set("angle", -720.0));
        assert_eq!(k.get("angle"), Some(-720.0));
        assert!(!k.set("freq", 1.0));
        assert_eq!(k.get("freq"), None);
    }

    #[test]
    fn a_clump_without_center_random_keeps_its_random_centres() {
        // A file from before the centres could be placed has no "centerRand": the
        // clump keeps the random centres it was saved with. A new clump lies evenly.
        let old: Modifier =
            serde_json::from_value(json!({"id": "a", "type": "clump", "count": 3})).unwrap();
        let ModifierKind::Clump(p) = &old.kind else {
            panic!("wrong kind")
        };
        assert_eq!((p.center_rand, p.translate_x), (1.0, 0.0));
        assert!(p.mask.is_default());
        assert_eq!((p.mask.left, p.mask.right), (0.0, 1.0));
        assert_eq!((p.mask.curve_left, p.mask.curve_right), (1.0, 1.0));
        // The strength curve of such a file is the straight line the program always used.
        assert_eq!((p.strength_root, p.strength_tip), (0.0, 1.0));
        assert!(p.strength_pts.is_empty());
        assert_eq!(
            Modifier::new("b", ModifierType::Clump)
                .kind
                .get("centerRand"),
            Some(0.0)
        );
        // Once written the value is in the file and stays what it is.
        let text = serde_json::to_value(&old).unwrap();
        assert_eq!(text["centerRand"], json!(1.0));
        assert_eq!(serde_json::from_value::<Modifier>(text).unwrap(), old);
        // Only two parameters differ between "missing" and "new": the centres of a Clump,
        // and its bias (below).
        for ty in ModifierType::ALL {
            for info in ty.params() {
                let differs =
                    *ty == ModifierType::Clump && ["centerRand", "bias"].contains(&info.key);
                assert_eq!(info.missing == info.default, !differs, "{}", info.key);
            }
        }
    }

    #[test]
    fn a_new_clump_gathers_late_and_an_old_one_stays_as_it_was() {
        // A new Clump starts with bias 2 (the soft default curve of FiberShop, the
        // square of the length) on the straight strength curve …
        let new = Modifier::new("a", ModifierType::Clump);
        let ModifierKind::Clump(p) = &new.kind else {
            unreachable!()
        };
        assert_eq!(p.bias, 2.0);
        assert_eq!((p.strength_root, p.strength_tip), (0.0, 1.0));
        assert!(p.strength_pts.is_empty());
        assert_eq!((p.count, p.strength, p.rand), (6.0, 0.7, 0.3));
        // … and writes it, so the file says what the clump is.
        assert_eq!(serde_json::to_value(&new).unwrap()["bias"], json!(2.0));
        // A clump in a file keeps its bias. Every file the program wrote holds one; one
        // written by hand without it gets the value that was the default when it could
        // only have been left out (1.4), so it looks as it always did.
        let kept: Modifier =
            serde_json::from_value(json!({"id": "b", "type": "clump", "bias": 1.4})).unwrap();
        let left_out: Modifier =
            serde_json::from_value(json!({"id": "c", "type": "clump"})).unwrap();
        assert_eq!(kept.kind.get("bias"), Some(1.4));
        assert_eq!(left_out.kind.get("bias"), Some(1.4));
        // The slider still starts where it did and covers the same range.
        let info = ModifierType::Clump
            .params()
            .iter()
            .find(|i| i.key == "bias")
            .unwrap();
        assert_eq!(
            (info.min, info.max, info.default, info.missing),
            (0.2, 4.0, 2.0, 1.4)
        );
    }

    #[test]
    fn a_contain_without_margin_has_none() {
        // A file from before the margin existed: Contain keeps the hairs in
        // the whole box of the strand, as it did.
        let old: Modifier = serde_json::from_value(
            json!({"id": "a", "type": "contain", "mode": 1, "rand": 0.731, "soft": 1}),
        )
        .unwrap();
        assert_eq!(
            (
                old.kind.get("mode"),
                old.kind.get("soft"),
                old.kind.get("margin")
            ),
            (Some(1.0), Some(1.0), Some(0.0))
        );
        // A new one has none either, and the value is written from now on.
        assert_eq!(
            Modifier::new("b", ModifierType::Contain).kind.get("margin"),
            Some(0.0)
        );
        let text = serde_json::to_value(&old).unwrap();
        assert_eq!(text["margin"], json!(0.0));
        assert_eq!(serde_json::from_value::<Modifier>(text).unwrap(), old);
        // The margin is a slider from 0 to 1, shown after what belongs to the mode Bend.
        let keys: Vec<_> = ModifierType::Contain
            .params()
            .iter()
            .filter(|p| p.group == ParamGroup::Main)
            .map(|p| (p.key, p.min, p.max, p.default))
            .collect();
        assert_eq!(
            keys,
            [
                ("mode", 0.0, 1.0, 0.0),
                ("rand", 0.0, 1.0, 0.3),
                ("soft", 0.0, 1.0, 0.5),
                ("depth", 0.0, 1.0, 0.15),
                ("margin", 0.0, 1.0, 0.0),
                ("rootMargin", 0.0, 1.0, 1.0),
                ("frame", 0.0, 1.0, 0.0)
            ]
        );
    }

    #[test]
    fn a_contain_from_ap17_keeps_its_depth_and_its_margin_at_the_root() {
        // A file written before "Bend depth" and "Margin at root" existed has neither field:
        // a bent hair stays 15 % of its excess off the border, and the margin holds at the
        // root too.
        let old: Modifier = serde_json::from_value(
            json!({"id": "a", "type": "contain", "mode": 1, "rand": 0.3, "soft": 0.5, "margin": 0.2}),
        )
        .unwrap();
        assert_eq!(
            (old.kind.get("depth"), old.kind.get("rootMargin")),
            (Some(0.15), Some(1.0))
        );
        // A new one starts the same, and both are written from now on.
        let new = Modifier::new("b", ModifierType::Contain);
        assert_eq!(
            (new.kind.get("depth"), new.kind.get("rootMargin")),
            (Some(0.15), Some(1.0))
        );
        let text = serde_json::to_value(&old).unwrap();
        assert_eq!(
            (&text["depth"], &text["rootMargin"]),
            (&json!(0.15), &json!(1.0))
        );
        assert_eq!(serde_json::from_value::<Modifier>(text).unwrap(), old);
        // The margin at the root is a choice between off and on, shown as a checkbox.
        let root = ModifierType::Contain
            .params()
            .iter()
            .find(|p| p.key == "rootMargin")
            .unwrap();
        assert_eq!(root.choices, ["Off", "On"]);
    }

    #[test]
    fn curves_are_parameters_with_points() {
        // A clump has two: its strength along the hair and, like every modifier, the mask.
        let clump = ModifierType::Clump;
        let keys: Vec<_> = clump
            .curves()
            .iter()
            .map(|c| (c.key, c.start, c.end, c.axis, c.group))
            .collect();
        assert_eq!(
            keys,
            [
                (
                    "strengthPts",
                    "strengthRoot",
                    "strengthTip",
                    ("Root", "Tip"),
                    ParamGroup::Main
                ),
                (
                    "curvePts",
                    "curveLeft",
                    "curveRight",
                    ("Left", "Right"),
                    ParamGroup::Mask
                ),
            ]
        );
        // The ends of a curve are numeric parameters of the same type.
        for ty in ModifierType::ALL {
            for c in ty.curves() {
                let keys: Vec<&str> = ty.params().iter().map(|p| p.key).collect();
                assert!(
                    keys.contains(&c.start) && keys.contains(&c.end),
                    "{}",
                    c.key
                );
            }
        }
        // Every type has the mask, with the same parameters at the end of its list.
        for ty in ModifierType::ALL {
            assert_eq!(ty.curves().last(), Some(&MASK_CURVE), "{}", ty.tag());
            let params = ty.params();
            assert_eq!(params[params.len() - 4..], MASK_PARAMS, "{}", ty.tag());
            let own = &params[..params.len() - 4];
            assert!(own.iter().all(|p| p.group == ParamGroup::Main));
            let m = Modifier::new("m", *ty);
            assert!(m.kind.mask().unwrap().is_default());
        }
        assert_eq!(ModifierType::Wave.curves(), [MASK_CURVE]);
        assert_eq!(ModifierKind::Unknown("braid".into()).mask(), None);

        let src = json!({"id": "c", "type": "clump", "visible": true,
            "count": 1.0, "strength": 1.0, "bias": 1.4, "rand": 0.0,
            "centerRand": 0.0, "translateX": -0.5,
            "strengthRoot": 0.0, "strengthTip": 1.0,
            "lengthRand": 0.0, "curveRand": 0.0, "wander": 0.0, "wanderFreq": 1.5,
            "colorVar": 0.0,
            "maskLeft": 0.1, "maskRight": 0.9,
            "curveLeft": 1.0, "curveRight": 0.2,
            "strengthPts": [{"t": 0.5, "v": 0.2}],
            "curvePts": [{"t": 0.3, "v": 0.6}, {"t": 0.7, "v": 0.25}]});
        let mut m: Modifier = serde_json::from_value(src.clone()).unwrap();
        assert_eq!(m.kind.curve("curvePts").unwrap().len(), 2);
        assert_eq!(m.kind.curve("amp"), None);
        // Field order of the file: numbers, then curves.
        assert_eq!(serde_json::to_value(&m).unwrap(), src);
        let text = serde_json::to_string(&m).unwrap();
        let at = |key: &str| text.find(&format!("\"{key}\"")).unwrap();
        assert!(at("rand") < at("centerRand") && at("curveRight") < at("strengthPts"));
        assert!(at("strengthPts") < at("curvePts"));
        assert_eq!(m.values().len(), 19);
        assert_eq!(m.kind.curve("strengthPts").unwrap().len(), 1);

        // Set by key, with errors that say what is wrong.
        m.set_value("curvePts", &json!([{"t": 0.5, "v": 0.0}]))
            .unwrap();
        assert_eq!(m.curves()[1].1, [CurvePoint::new(0.5, 0.0)]);
        assert!(!m.kind.mask().unwrap().is_default());
        m.set_value("curvePts", &json!([])).unwrap();
        assert!(m.curves()[1].1.is_empty());
        m.set_value("translateX", &json!(1)).unwrap();
        assert_eq!(m.kind.get("translateX"), Some(1.0));
        let error = m.set_value("curvePts", &json!(3)).unwrap_err();
        assert!(error.contains("list of points"), "{error}");
        let error = m.set_value("translateX", &json!([])).unwrap_err();
        assert!(error.contains("must be a number"), "{error}");
        let error = m.set_value("twist", &json!(1)).unwrap_err();
        assert!(
            error.contains("translateX") && error.contains("curvePts"),
            "{error}"
        );
        // A wave has the mask curve, but no strength curve.
        let mut wave = Modifier::new("w", ModifierType::Wave);
        assert!(wave
            .kind
            .set_curve("curvePts", vec![CurvePoint::new(0.5, 0.5)]));
        assert!(!wave.kind.set_curve("strengthPts", Vec::new()));
        assert!(wave.set_value("strengthPts", &json!([])).is_err());
        assert!(wave.kind.set("maskLeft", 0.25));
        assert_eq!(wave.kind.mask().unwrap().left, 0.25);
        // Broken points in a file are an error, not a panic.
        assert!(
            serde_json::from_value::<Modifier>(json!({"type": "clump", "curvePts": "none"}))
                .is_err()
        );
    }
}
