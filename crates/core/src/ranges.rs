//! Slider ranges, steps and English labels of the numeric properties, as in the mockup.
//!
//! The ranges are for sliders and for the tool descriptions of the MCP server. They are not
//! limits: the number field accepts values above the slider maximum (`IN-3`) and no command
//! clamps to them. Modifier parameters have their own table (`ModifierType::params`).

use crate::modifier::ParamInfo;

const fn p(
    key: &'static str,
    label: &'static str,
    min: f64,
    max: f64,
    step: f64,
    default: f64,
) -> ParamInfo {
    ParamInfo {
        key,
        label,
        min,
        max,
        step,
        default,
        missing: default,
        group: crate::modifier::ParamGroup::Main,
        choices: &[],
    }
}

/// Card tab. `u`, `v`: location in UV; the default of a new card is the document centre.
pub const CARD_PARAMS: [ParamInfo; 5] = [
    p("u", "Location U", -0.5, 1.5, 0.001, 0.5),
    p("v", "Location V", -0.5, 1.5, 0.001, 0.5),
    p("rot", "Rotation °", -180.0, 180.0, 0.1, 0.0),
    p("w", "Width", 0.02, 2.0, 0.001, 0.25),
    p("h", "Length", 0.02, 8.0, 0.001, 0.6),
];

/// Strand tab: shape, the same for strands in a card and on a spline.
pub const STRAND_SHAPE_PARAMS: [ParamInfo; 9] = [
    p("count", "Splines", 1.0, 4500.0, 1.0, 200.0),
    p("fan", "Tip spread", 0.0, 9.0, 0.001, 1.0),
    p("rootEnd", "Root zone ends %", 0.0, 100.0, 0.001, 0.0),
    p("tipStart", "Tip zone starts %", 0.0, 100.0, 0.001, 95.0),
    p("rootBias", "Root curve", 0.2, 5.0, 0.001, 1.0),
    p("tipBias", "Tip curve", 0.2, 5.0, 0.001, 1.0),
    p("thickRoot", "Root", 0.01, 36.0, 0.001, 2.2),
    p("thickTip", "Tip", 0.0, 36.0, 0.001, 0.6),
    p("thickRand", "Random", 0.0, 1.0, 0.001, 0.3),
];

/// Strand tab: placement of a strand that sits in a card.
pub const STRAND_IN_CARD_PARAMS: [ParamInfo; 5] = [
    p("pos", "Position U", -1.0, 2.0, 0.001, 0.5),
    p("spread", "Width", 0.01, 3.0, 0.001, 0.85),
    p("offV", "Position V", -1.5, 3.0, 0.001, 0.0),
    p("length", "Length", 0.05, 4.5, 0.001, 1.0),
    p("rot", "Rotation °", -180.0, 180.0, 0.1, 0.0),
];

/// Strand tab: placement of a strand on a custom spline (`OBJ-9`).
pub const STRAND_ON_SPLINE_PARAMS: [ParamInfo; 4] = [
    p("pos", "Offset", -1.0, 2.0, 0.001, 0.5),
    p("spread", "Width", 0.01, 3.0, 0.001, 0.25),
    p("offV", "Start on spline", -0.5, 1.0, 0.001, 0.0),
    p("length", "Length on spline", 0.05, 2.0, 0.001, 1.0),
];

/// Color tab.
pub const COLOR_PARAMS: [ParamInfo; 5] = [
    p("gradPos", "Gradient position", 0.0, 1.0, 0.001, 0.5),
    p("gradLen", "Gradient length", 0.0, 2.0, 0.001, 0.9),
    p("valVar", "Brightness", 0.0, 1.0, 0.001, 0.25),
    p("hueVar", "Hue shift", 0.0, 0.3, 0.001, 0.04),
    p("spec", "Level", 0.0, 1.0, 0.001, 0.6),
];

/// Color tab, the pigment (`COL-7`). Unlike most tables these are limits: the formula of the
/// pigment is made for 0 … 1, and the strand commands refuse a value outside.
pub const PIGMENT_PARAMS: [ParamInfo; 4] = [
    p("melanin", "Melanin", 0.0, 1.0, 0.001, 0.5),
    p("redness", "Redness", 0.0, 1.0, 0.001, 0.2),
    p("melaninVar", "Melanin variation", 0.0, 1.0, 0.001, 0.2),
    p("saturation", "Saturation", 0.0, 1.0, 0.001, 1.0),
];

/// Spline tab: a point of a custom spline.
pub const POINT_PARAMS: [ParamInfo; 5] = [
    p("u", "Position U", -0.5, 1.5, 0.001, 0.5),
    p("v", "Position V", -0.5, 1.5, 0.001, 0.5),
    p("tangentAngle", "Tangent angle °", -180.0, 180.0, 0.5, 90.0),
    p("tangentIn", "Tangent in", 0.0, 1.0, 0.001, 0.15),
    p("tangentOut", "Tangent out", 0.0, 1.0, 0.001, 0.15),
];

/// Bake tab.
pub const BAKE_PARAMS: [ParamInfo; 1] = [p("pad", "Padding px", 0.0, 32.0, 1.0, 8.0)];

/// Controls of the hair shader in the 3D viewport (`3D-6`). Unlike the other tables these
/// are limits: `Command::HairSet` clamps to them, because the shader does.
pub const HAIR_PARAMS: [ParamInfo; 5] = [
    p("scatter", "Scatter", 0.0, 1.0, 0.01, 0.6),
    p("specular", "Specular", 0.0, 1.0, 0.01, 0.5),
    p("roughness", "Roughness", 0.1, 1.0, 0.01, 0.3),
    p("tangent", "Tangent", -1.0, 1.0, 0.01, 0.0),
    p("backlit", "Backlit", 0.0, 2.0, 0.01, 1.0),
];

/// Step of rotation fields while 5° snapping is on.
pub const ROTATION_SNAP_STEP: f64 = 5.0;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::{BAKE_PROPS, CARD_PROPS, HAIR_PROPS, POINT_PROPS, STRAND_PROPS};
    use crate::model::{Bake, HairLook, Strand};

    #[test]
    fn every_range_belongs_to_a_settable_property() {
        let check = |params: &[ParamInfo], props: &[&str]| {
            for p in params {
                assert!(props.contains(&p.key), "{}", p.key);
                assert!(p.min < p.max && p.step > 0.0 && !p.label.is_empty());
            }
        };
        check(&CARD_PARAMS, &CARD_PROPS);
        check(&STRAND_SHAPE_PARAMS, &STRAND_PROPS);
        check(&STRAND_IN_CARD_PARAMS, &STRAND_PROPS);
        check(&STRAND_ON_SPLINE_PARAMS, &STRAND_PROPS);
        check(&COLOR_PARAMS, &STRAND_PROPS);
        check(&PIGMENT_PARAMS, &STRAND_PROPS);
        check(&POINT_PARAMS, &POINT_PROPS);
        check(&BAKE_PARAMS, &BAKE_PROPS);
        check(&HAIR_PARAMS, &HAIR_PROPS);
    }

    #[test]
    fn defaults_agree_with_the_model() {
        // The full form: the project file leaves out the pigment at its starting values.
        let strand = Strand::default().to_full_value();
        for p in STRAND_SHAPE_PARAMS
            .iter()
            .chain(&STRAND_IN_CARD_PARAMS)
            .chain(&COLOR_PARAMS)
            .chain(&PIGMENT_PARAMS)
        {
            assert_eq!(strand[p.key].as_f64(), Some(p.default), "{}", p.key);
        }
        assert_eq!(
            serde_json::to_value(Bake::default()).unwrap()["pad"].as_f64(),
            Some(BAKE_PARAMS[0].default)
        );
        let hair = serde_json::to_value(HairLook::default()).unwrap();
        for p in &HAIR_PARAMS {
            assert_eq!(hair[p.key].as_f64(), Some(p.default), "{}", p.key);
        }
    }
}
