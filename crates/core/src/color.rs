//! Colour parameters of a strand and the reference formulas of the channels.
//!
//! The renderer evaluates the root → tip gradient per pixel in the fragment shader from the UV
//! length `t` (`COL-2`). The functions here are the same formulas on the CPU: the reference for
//! the shader and for tests. Ported from `albedoAt`, `chanAt`, `splineFill` and `dirColor` in
//! the mockup. All colours are sRGB-encoded values in 0–1, exactly as the mockup computes them
//! on 0–255; a shader that wants the same picture does this arithmetic on the encoded values
//! and writes them to a non-sRGB target (or converts at the end).

use crate::generate::SplineAttrs;
use crate::model::{Channel, ColorMode, Strand};

/// Parses `#rrggbb` (or the short form `#rgb`).
pub fn parse_hex_color(s: &str) -> Option<[u8; 3]> {
    let hex = s.trim().strip_prefix('#')?;
    if !hex.is_ascii() {
        return None;
    }
    let nibble = |i: usize| u8::from_str_radix(&hex[i..=i], 16).ok();
    match hex.len() {
        6 => Some([
            nibble(0)? * 16 + nibble(1)?,
            nibble(2)? * 16 + nibble(3)?,
            nibble(4)? * 16 + nibble(5)?,
        ]),
        3 => Some([nibble(0)? * 17, nibble(1)? * 17, nibble(2)? * 17]),
        _ => None,
    }
}

/// Formats a colour as `#rrggbb`.
pub fn hex_color(rgb: [u8; 3]) -> String {
    format!("#{:02x}{:02x}{:02x}", rgb[0], rgb[1], rgb[2])
}

/// Reads a colour as a person types or pastes it into a hex field (`COL-5`): `#rrggbb`,
/// `rrggbb` without the hash, the short form `#rgb` or `rgb`, in upper or lower case, with
/// blanks around it. Anything else is `None`.
pub fn parse_hex_input(text: &str) -> Option<[u8; 3]> {
    let text = text.trim();
    let digits = text.strip_prefix('#').unwrap_or(text);
    // A second hash, a sign or a blank inside is not a colour.
    if !digits.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    parse_hex_color(&format!("#{digits}"))
}

fn smoothstep01(k: f32) -> f32 {
    let k = k.clamp(0.0, 1.0);
    k * k * (3.0 - 2.0 * k)
}

/// The colour of hair from its pigments (`COL-7`).
///
/// The absorption of a hair fibre follows from the concentrations of its two pigments,
/// eumelanin (brown to black) and pheomelanin (orange to red), as in d'Eon et al., "An
/// Energy-Conserving Hair Reflectance Model" (2011) and Chiang et al., "A Practical and
/// Controllable Hair and Fur Model for Production Path Tracing" (2016). The RGB absorption
/// coefficients of the pigments and the reference concentrations are those of pbrt
/// (`HairBSDF::SigmaAFromConcentration` in pbrt-v3, BSD licence; Pharr, Jakob, Humphreys,
/// "Physically Based Rendering", section "Scattering from Hair"): the absorption is measured
/// per hair diameter, and eumelanin concentrations of roughly 0.3, 1.3 and 8 stand for
/// blonde, brown and black hair.
///
/// ```text
/// m       = clamp(melanin - val * melanin_var * SPREAD, 0, 1)     per hair
/// c       = BLACK * m²                                            pigment concentration
/// sigma_a = c * ((1 - redness) * EUMELANIN + redness * RED_WEIGHT * PHEOMELANIN)
/// T       = exp(-PATH * sigma_a)                                  light through the fibre
/// linear  = SURFACE + (1 - SURFACE) * T
/// rgb     = srgb(linear)
/// rgb     = grey(rgb) * (1 - saturation) + rgb * saturation       `COL-8`
/// ```
///
/// What is ours is the way from the two sliders to the concentrations and from the
/// absorption to a texture colour:
///
/// - Melanin 1 is the concentration of black hair, and the slider acts squared, so that
///   blonde (0.2), brown (0.4 to 0.6) and black share the range evenly.
/// - Redness swaps eumelanin for the amount of pheomelanin that absorbs red light just as
///   much ([`RED_WEIGHT`]). So Redness turns the hue and leaves the brightness to Melanin.
/// - The colour is that of light which crossed the fibre once through its middle (Beer's
///   law over [`PATH`] diameters, the transmittance term of the fibre models above), plus a
///   small share that never entered the fibre and so has no colour ([`SURFACE`]); it keeps
///   black hair from being a hole in the texture.
/// - The melanin of each hair is spread by the brightness random of the hair (`val`): a
///   hair with less pigment is lighter and its hue moves with it.
/// - Light that crossed one fibre is more colourful than a head of hair looks: every brown
///   comes out warm. Saturation (`COL-8`) takes colour out again, towards the grey of the
///   same brightness; at 1 nothing changes.
///
/// A renderer computes with linear light; the textures of this program hold sRGB-encoded
/// values, so the result is encoded at the end.
pub mod pigment {
    /// Absorption of eumelanin per unit of concentration, RGB.
    pub const EUMELANIN: [f32; 3] = [0.419, 0.697, 1.37];
    /// Absorption of pheomelanin per unit of concentration, RGB.
    pub const PHEOMELANIN: [f32; 3] = [0.187, 0.4, 1.05];
    /// Concentration at Melanin 1: black hair.
    pub const BLACK: f32 = 8.0;
    /// Pheomelanin per eumelanin that Redness swaps in: the ratio of their absorption of
    /// red light, `EUMELANIN[0] / PHEOMELANIN[0]`.
    pub const RED_WEIGHT: f32 = 0.419 / 0.187;
    /// Length of the way of the light through the fibre in hair diameters.
    pub const PATH: f32 = 2.0;
    /// Share of the light that is reflected without colour (linear).
    pub const SURFACE: f32 = 0.008;
    /// Half width of the melanin spread at Melanin variation 1.
    pub const SPREAD: f32 = 0.25;

    /// Linear light → sRGB-encoded value.
    pub fn srgb_encode(linear: f32) -> f32 {
        if linear <= 0.003_130_8 {
            12.92 * linear
        } else {
            1.055 * linear.powf(1.0 / 2.4) - 0.055
        }
    }

    /// Absorption per hair diameter for a melanin and a redness value (both 0 … 1).
    pub fn absorption(melanin: f32, redness: f32) -> [f32; 3] {
        let m = melanin.clamp(0.0, 1.0);
        let r = redness.clamp(0.0, 1.0);
        let c = BLACK * m * m;
        std::array::from_fn(|i| c * ((1.0 - r) * EUMELANIN[i] + r * RED_WEIGHT * PHEOMELANIN[i]))
    }

    /// The pigment colour, sRGB 0–1. See the module documentation for the formula.
    pub fn color(melanin: f32, redness: f32) -> [f32; 3] {
        absorption(melanin, redness)
            .map(|sigma| srgb_encode(SURFACE + (1.0 - SURFACE) * (-PATH * sigma).exp()))
    }

    /// A colour with the share `saturation` (0 … 1) of its colourfulness: mixed with the
    /// grey of the same brightness (Rec. 709 weights on the encoded values). Exactly the
    /// colour itself at 1.
    pub fn saturate(rgb: [f32; 3], saturation: f32) -> [f32; 3] {
        let s = saturation.clamp(0.0, 1.0);
        let grey = 0.2126 * rgb[0] + 0.7152 * rgb[1] + 0.0722 * rgb[2];
        rgb.map(|c| grey * (1.0 - s) + c * s)
    }

    /// The melanin of one hair: `melanin` spread by the brightness random `val` (-1 … 1)
    /// of the hair. A hair that is lighter by `val` has less pigment.
    pub fn melanin_of_hair(melanin: f32, melanin_var: f32, val: f32) -> f32 {
        (melanin - val * melanin_var * SPREAD).clamp(0.0, 1.0)
    }
}

/// The colour parameters of one strand, ready to become shader uniforms (`COL-1`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StrandColor {
    /// Root colour, sRGB 0–1. With [`ColorMode::Melanin`]: the root tint.
    pub root: [f32; 3],
    /// Tip colour, sRGB 0–1. With [`ColorMode::Melanin`]: the tip tint.
    pub tip: [f32; 3],
    /// Centre of the blend along the UV length.
    pub grad_pos: f32,
    /// Length of the blend along the UV length.
    pub grad_len: f32,
    /// Brightness variation per spline.
    pub val_var: f32,
    /// Hue variation per spline.
    pub hue_var: f32,
    /// Specular level.
    pub spec: f32,
    /// Colours or pigment (`COL-7`). The four fields below only count with
    /// [`ColorMode::Melanin`].
    pub mode: ColorMode,
    pub melanin: f32,
    pub redness: f32,
    /// Spread of the melanin from hair to hair.
    pub melanin_var: f32,
    /// Dye, sRGB 0–1; multiplied with the pigment colour.
    pub dye: [f32; 3],
    /// How much of the colourfulness of the pigment is left, 0 … 1 (`COL-8`).
    pub saturation: f32,
}

impl StrandColor {
    /// Reads the colour fields of a strand. A colour string that cannot be parsed counts as
    /// black; the property commands only accept valid colours.
    pub fn from_strand(strand: &Strand) -> Self {
        let rgb = |s: &str| {
            parse_hex_color(s)
                .unwrap_or([0, 0, 0])
                .map(|c| f32::from(c) / 255.0)
        };
        let melanin = strand.color_mode == ColorMode::Melanin;
        Self {
            root: rgb(if melanin {
                &strand.tint_root
            } else {
                &strand.col_root
            }),
            tip: rgb(if melanin {
                &strand.tint_tip
            } else {
                &strand.col_tip
            }),
            grad_pos: strand.grad_pos as f32,
            grad_len: strand.grad_len as f32,
            val_var: strand.val_var as f32,
            hue_var: strand.hue_var as f32,
            spec: strand.spec as f32,
            mode: strand.color_mode,
            // Outside 0 … 1 the formula has no meaning; the commands refuse such values, a
            // file edited by hand is read as the nearest end.
            melanin: (strand.melanin as f32).clamp(0.0, 1.0),
            redness: (strand.redness as f32).clamp(0.0, 1.0),
            melanin_var: (strand.melanin_var as f32).clamp(0.0, 1.0),
            dye: rgb(&strand.dye),
            saturation: (strand.saturation as f32).clamp(0.0, 1.0),
        }
    }

    /// The colour of the pigment of a hair with the brightness random `val`, times the dye
    /// (`COL-7`); white with [`ColorMode::Colors`], where root and tip are the colours
    /// themselves.
    pub fn pigment(&self, val: f32) -> [f32; 3] {
        match self.mode {
            ColorMode::Colors => [1.0; 3],
            ColorMode::Melanin => {
                let m = pigment::melanin_of_hair(self.melanin, self.melanin_var, val);
                let c = pigment::saturate(pigment::color(m, self.redness), self.saturation);
                [c[0] * self.dye[0], c[1] * self.dye[1], c[2] * self.dye[2]]
            }
        }
    }

    /// The colour at the root (`tip == false`) or at the tip of a hair without any random,
    /// as 8 bit values: what a swatch or the gradient bar of the Color tab shows.
    pub fn swatch(&self, tip: bool) -> [u8; 3] {
        let p = self.pigment(0.0);
        let c = if tip { self.tip } else { self.root };
        std::array::from_fn(|i| (c[i] * p[i] * 255.0 + 0.5).clamp(0.0, 255.0) as u8)
    }

    /// Blend factor root → tip at UV length `t`: 0 = root colour, 1 = tip colour.
    ///
    /// ```text
    /// k = clamp((t - (grad_pos - grad_len / 2)) / max(grad_len, 0.001), 0, 1)
    /// k = k * k * (3 - 2 * k)
    /// ```
    pub fn gradient(&self, t: f32) -> f32 {
        smoothstep01((t - (self.grad_pos - self.grad_len / 2.0)) / self.grad_len.max(0.001))
    }

    /// Albedo at UV length `t` for a spline with the random values `val` and `hue` (-1 … 1).
    /// `shade` is 1 for the Albedo channel; the Shaded view darkens by depth
    /// ([`shaded_depth_factor`]). Not clamped.
    ///
    /// ```text
    /// base = mix(root, tip, gradient(t)) * (1 + val * val_var) * shade
    /// rgb  = base * (1 + hue * hue_var, 1, 1 - hue * hue_var)
    /// ```
    ///
    /// With [`ColorMode::Melanin`] root and tip are the two tints, and the result is
    /// multiplied with the pigment colour of the hair ([`StrandColor::pigment`]).
    pub fn albedo(&self, t: f32, val: f32, hue: f32, shade: f32) -> [f32; 3] {
        let k = self.gradient(t);
        let m = (1.0 + val * self.val_var) * shade;
        let h = hue * self.hue_var;
        let mix = |i: usize| (self.root[i] + (self.tip[i] - self.root[i]) * k) * m;
        let rgb = [mix(0) * (1.0 + h), mix(1), mix(2) * (1.0 - h)];
        match self.mode {
            ColorMode::Colors => rgb,
            ColorMode::Melanin => {
                let p = self.pigment(val);
                [rgb[0] * p[0], rgb[1] * p[1], rgb[2] * p[2]]
            }
        }
    }

    /// [`StrandColor::albedo`] as 8 bit values, truncated and clamped like a canvas does.
    pub fn albedo_u8(&self, t: f32, val: f32, hue: f32, shade: f32) -> [u8; 3] {
        self.albedo(t, val, hue, shade)
            .map(|c| (c * 255.0).clamp(0.0, 255.0) as u8)
    }

    /// The parameters as a flat array for a uniform buffer:
    /// `root.rgb, grad_pos, tip.rgb, grad_len, val_var, hue_var, spec, mode,
    /// melanin, redness, melanin_var, saturation, dye.rgb, 0`. `mode` is 0 for colours and
    /// 1 for pigment.
    pub fn to_uniform(&self) -> [f32; 20] {
        let mode = match self.mode {
            ColorMode::Colors => 0.0,
            ColorMode::Melanin => 1.0,
        };
        [
            self.root[0],
            self.root[1],
            self.root[2],
            self.grad_pos,
            self.tip[0],
            self.tip[1],
            self.tip[2],
            self.grad_len,
            self.val_var,
            self.hue_var,
            self.spec,
            mode,
            self.melanin,
            self.redness,
            self.melanin_var,
            self.saturation,
            self.dye[0],
            self.dye[1],
            self.dye[2],
            0.0,
        ]
    }
}

/// Depth darkening of the Shaded view: 0.58 at the back, 1 in front.
pub fn shaded_depth_factor(z: f32) -> f32 {
    0.58 + 0.42 * z
}

/// What the UV space shows (`UV-12`): the shaded view or one bake channel.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize, Default,
)]
#[serde(rename_all = "lowercase")]
pub enum DisplayChannel {
    /// Albedo with depth darkening.
    #[default]
    Shaded,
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

impl From<Channel> for DisplayChannel {
    fn from(c: Channel) -> Self {
        match c {
            Channel::Albedo => DisplayChannel::Albedo,
            Channel::Alpha => DisplayChannel::Alpha,
            Channel::Spec => DisplayChannel::Spec,
            Channel::Depth => DisplayChannel::Depth,
            Channel::Normal => DisplayChannel::Normal,
            Channel::Direction => DisplayChannel::Direction,
            Channel::RootTip => DisplayChannel::RootTip,
            Channel::Id => DisplayChannel::Id,
            Channel::Ao => DisplayChannel::Ao,
        }
    }
}

impl DisplayChannel {
    pub const ALL: [DisplayChannel; 10] = [
        DisplayChannel::Shaded,
        DisplayChannel::Albedo,
        DisplayChannel::Alpha,
        DisplayChannel::Spec,
        DisplayChannel::Depth,
        DisplayChannel::Normal,
        DisplayChannel::Direction,
        DisplayChannel::RootTip,
        DisplayChannel::Id,
        DisplayChannel::Ao,
    ];

    /// The bake channel behind this view; `None` for Shaded.
    pub fn channel(self) -> Option<Channel> {
        match self {
            DisplayChannel::Shaded => None,
            DisplayChannel::Albedo => Some(Channel::Albedo),
            DisplayChannel::Alpha => Some(Channel::Alpha),
            DisplayChannel::Spec => Some(Channel::Spec),
            DisplayChannel::Depth => Some(Channel::Depth),
            DisplayChannel::Normal => Some(Channel::Normal),
            DisplayChannel::Direction => Some(Channel::Direction),
            DisplayChannel::RootTip => Some(Channel::RootTip),
            DisplayChannel::Id => Some(Channel::Id),
            DisplayChannel::Ao => Some(Channel::Ao),
        }
    }

    pub fn label(self) -> &'static str {
        self.channel().map_or("Shaded", Channel::label)
    }

    /// Colour of the texture where there is no hair. `None`: transparent (Shaded, Albedo).
    pub fn background(self) -> Option<[u8; 3]> {
        match self {
            DisplayChannel::Shaded | DisplayChannel::Albedo => None,
            DisplayChannel::Normal => Some([128, 128, 255]),
            DisplayChannel::Direction => Some([128, 128, 0]),
            _ => Some([0, 0, 0]),
        }
    }
}

/// Reference value of a channel at one point of a spline, as the mockup draws it.
///
/// `tangent` is the unit direction of the spline in document space (y down); only Normal and
/// Direction use it. Depth, Normal and Ambient Occlusion are the mockup's rough stand-ins;
/// the app computes those three from the geometry (a deliberate difference from the mockup).
pub fn reference_pixel(
    channel: DisplayChannel,
    color: &StrandColor,
    attrs: &SplineAttrs,
    t: f32,
    tangent: [f32; 2],
) -> [f32; 3] {
    let gray = |g: f32| [g.clamp(0.0, 1.0); 3];
    match channel {
        DisplayChannel::Shaded => {
            color.albedo(t, attrs.val, attrs.hue, shaded_depth_factor(attrs.z))
        }
        DisplayChannel::Albedo => color.albedo(t, attrs.val, attrs.hue, 1.0),
        DisplayChannel::Alpha => gray(1.0),
        DisplayChannel::Spec => gray(color.spec * (0.5 + 0.5 * attrs.z) * (1.0 + attrs.val * 0.3)),
        DisplayChannel::Depth => gray(0.2 + 0.8 * attrs.z),
        DisplayChannel::Id => gray(0.12 + 0.88 * attrs.id),
        DisplayChannel::RootTip => gray(t),
        DisplayChannel::Ao => gray((0.3 + 0.7 * attrs.z) * (0.55 + 0.45 * t)),
        DisplayChannel::Direction => [
            (128.0 + tangent[0] * 127.0) / 255.0,
            (128.0 - tangent[1] * 127.0) / 255.0,
            0.0,
        ],
        DisplayChannel::Normal => [
            (128.0 - tangent[1] * 100.0) / 255.0,
            (128.0 + tangent[0] * 100.0) / 255.0,
            230.0 / 255.0,
        ],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn brown() -> StrandColor {
        StrandColor::from_strand(&Strand::default())
    }

    fn attrs(z: f32, id: f32, val: f32, hue: f32) -> SplineAttrs {
        SplineAttrs {
            index: 0,
            z,
            id,
            val,
            hue,
        }
    }

    /// `COL-5`: what a hex field accepts.
    #[test]
    fn hex_input_is_read_with_or_without_hash() {
        assert_eq!(parse_hex_input("#2b1a10"), Some([0x2b, 0x1a, 0x10]));
        assert_eq!(parse_hex_input("2b1a10"), Some([0x2b, 0x1a, 0x10]));
        assert_eq!(parse_hex_input("  #B08352\t"), Some([0xb0, 0x83, 0x52]));
        assert_eq!(parse_hex_input("B08352\r\n"), Some([0xb0, 0x83, 0x52]));
        assert_eq!(parse_hex_input("#fA0"), Some([0xff, 0xaa, 0x00]));
        assert_eq!(parse_hex_input("fa0"), Some([0xff, 0xaa, 0x00]));
        assert_eq!(parse_hex_input("000000"), Some([0, 0, 0]));
        for wrong in [
            "",
            " ",
            "#",
            "##ffffff",
            "#ffff",
            "fffff",
            "#fffffff",
            "#12345g",
            "red",
            "12 34 56",
            "#12 3456",
            "+12345",
            "-12345",
            "0x123456",
            "#ｆｆｆｆｆｆ",
            "#ffffff;",
            "rgb(1,2,3)",
        ] {
            assert_eq!(parse_hex_input(wrong), None, "{wrong:?}");
        }
        // What is read is written back in one form.
        assert_eq!(hex_color(parse_hex_input(" AbC ").unwrap()), "#aabbcc");
    }

    #[test]
    fn hex_colours() {
        assert_eq!(parse_hex_color("#2b1a10"), Some([0x2b, 0x1a, 0x10]));
        assert_eq!(parse_hex_color("#B08352"), Some([0xb0, 0x83, 0x52]));
        assert_eq!(parse_hex_color(" #fff "), Some([255, 255, 255]));
        assert_eq!(parse_hex_color("#1a8"), Some([0x11, 0xaa, 0x88]));
        for bad in ["2b1a10", "#2b1a1", "#gggggg", "", "#", "#ä1a10", "red"] {
            assert_eq!(parse_hex_color(bad), None, "{bad}");
        }
        assert_eq!(hex_color([0x2b, 0x1a, 0x10]), "#2b1a10");
    }

    #[test]
    fn strand_defaults_become_parameters() {
        let c = brown();
        assert_eq!(c.root, [43.0 / 255.0, 26.0 / 255.0, 16.0 / 255.0]);
        assert_eq!(
            (c.grad_pos, c.grad_len, c.val_var, c.hue_var, c.spec),
            (0.5, 0.9, 0.25, 0.04, 0.6)
        );
        let broken = Strand {
            col_root: "nonsense".into(),
            ..Strand::default()
        };
        assert_eq!(StrandColor::from_strand(&broken).root, [0.0; 3]);
        assert_eq!(c.to_uniform()[3], 0.5);
        assert_eq!(c.to_uniform()[4..7], c.tip);
    }

    #[test]
    fn gradient_runs_from_root_to_tip() {
        let c = brown();
        // Position 0.5, length 0.9: the blend covers 0.05 … 0.95.
        assert_eq!(c.gradient(0.0), 0.0);
        assert_eq!(c.gradient(0.05), 0.0);
        assert!((c.gradient(0.5) - 0.5).abs() < 1e-6);
        assert_eq!(c.gradient(0.95), 1.0);
        assert_eq!(c.gradient(1.0), 1.0);
        let steps: Vec<f32> = (0..=100).map(|i| c.gradient(i as f32 / 100.0)).collect();
        assert!(steps.windows(2).all(|w| w[1] >= w[0]), "monotonic");
        assert!(
            steps.windows(2).all(|w| w[1] - w[0] < 0.02),
            "smooth, no steps"
        );
        // Length 0 is a hard edge at the position, not a division by zero.
        let hard = StrandColor { grad_len: 0.0, ..c };
        assert_eq!((hard.gradient(0.49), hard.gradient(0.51)), (0.0, 1.0));
        // Above the slider range the blend is only partly visible.
        let long = StrandColor { grad_len: 5.0, ..c };
        assert!(long.gradient(0.0) > 0.3 && long.gradient(1.0) < 0.7);
    }

    #[test]
    fn albedo_matches_the_mockup_formula() {
        let c = brown();
        // Without variation: plain root and tip colours.
        assert_eq!(c.albedo_u8(0.0, 0.0, 0.0, 1.0), [43, 26, 16]);
        assert_eq!(c.albedo_u8(1.0, 0.0, 0.0, 1.0), [176, 131, 82]);
        // Values of the JavaScript reference: albedoAt(L, {val: 0.5, hue: -0.5}, 0.4, …, 0.79).
        assert_eq!(c.albedo_u8(0.4, 0.5, -0.5, 0.79), [76, 54, 34]);
        // Brightness scales all channels, hue shifts red against blue.
        let plain = c.albedo(0.5, 0.0, 0.0, 1.0);
        let bright = c.albedo(0.5, 1.0, 0.0, 1.0);
        assert!((0..3).all(|i| (bright[i] - plain[i] * 1.25).abs() < 1e-6));
        let warm = c.albedo(0.5, 0.0, 1.0, 1.0);
        assert!(warm[0] > plain[0] && warm[1] == plain[1] && warm[2] < plain[2]);
        // 8 bit output clamps.
        let white = StrandColor {
            root: [1.0; 3],
            tip: [1.0; 3],
            val_var: 1.0,
            ..c
        };
        assert_eq!(white.albedo_u8(0.5, 1.0, 0.0, 1.0), [255, 255, 255]);
    }

    /// The colour formula as it was before there was a second way of giving the colour.
    fn old_albedo(c: &StrandColor, t: f32, val: f32, hue: f32, shade: f32) -> [f32; 3] {
        let k = c.gradient(t);
        let m = (1.0 + val * c.val_var) * shade;
        let h = hue * c.hue_var;
        let mix = |i: usize| (c.root[i] + (c.tip[i] - c.root[i]) * k) * m;
        [mix(0) * (1.0 + h), mix(1), mix(2) * (1.0 - h)]
    }

    fn samples() -> Vec<(f32, f32, f32, f32)> {
        let mut all = Vec::new();
        for t in [0.0, 0.13, 0.5, 0.77, 1.0] {
            for val in [-1.0, -0.4, 0.0, 0.6, 1.0] {
                for hue in [-1.0, 0.0, 0.35, 1.0] {
                    for shade in [0.58, 0.79, 1.0] {
                        all.push((t, val, hue, shade));
                    }
                }
            }
        }
        all
    }

    fn pigment_strand() -> Strand {
        Strand {
            color_mode: ColorMode::Melanin,
            melanin: 0.6,
            redness: 0.8,
            melanin_var: 0.4,
            ..Strand::default()
        }
    }

    /// `COL-7`: a strand of a file without the pigment fields has its old colour, bit for
    /// bit, and the pigment values it keeps for later do not show while it is in colours.
    #[test]
    fn a_strand_without_pigment_fields_has_its_old_colour() {
        let text = r##"{"id":"s","name":"Old","colRoot":"#4a140a","colTip":"#d2703a",
            "gradPos":0.4,"gradLen":0.7,"valVar":0.3,"hueVar":0.08,"spec":0.5}"##;
        let old: Strand = serde_json::from_str(text).unwrap();
        assert_eq!(old.color_mode, ColorMode::Colors);
        let c = StrandColor::from_strand(&old);
        assert_eq!(c.root, [74.0 / 255.0, 20.0 / 255.0, 10.0 / 255.0]);
        // Values that would show at once if the pigment took part.
        let odd = Strand {
            melanin: 0.9,
            redness: 1.0,
            melanin_var: 1.0,
            dye: "#00ff00".into(),
            tint_root: "#0000ff".into(),
            tint_tip: "#ff0000".into(),
            ..old.clone()
        };
        let with_values = StrandColor::from_strand(&odd);
        for (t, val, hue, shade) in samples() {
            let expected = old_albedo(&c, t, val, hue, shade);
            assert_eq!(c.albedo(t, val, hue, shade), expected, "t {t} val {val}");
            assert_eq!(with_values.albedo(t, val, hue, shade), expected);
        }
        assert_eq!(c.pigment(0.7), [1.0; 3]);
        assert_eq!(c.swatch(false), [74, 20, 10]);
        assert_eq!(c.swatch(true), [210, 112, 58]);
        // The uniform says "colours": the shader takes the old way.
        assert_eq!(c.to_uniform()[11], 0.0);
        assert_eq!(c.to_uniform()[..11], with_values.to_uniform()[..11]);
    }

    /// `COL-7`: the scale of the two sliders. The reference values come from the formula
    /// worked out independently (see the documentation of [`pigment`]).
    #[test]
    fn the_pigment_scale_runs_from_white_over_blonde_and_brown_to_black() {
        let rgb = |m: f32, r: f32| pigment::color(m, r).map(|c| (c * 255.0).round() as u8);
        assert_eq!(rgb(0.0, 0.0), [255, 255, 255], "no pigment: white hair");
        assert_eq!(rgb(0.0, 1.0), [255, 255, 255]);
        assert_eq!(rgb(0.25, 0.0), [212, 188, 139], "blonde");
        assert_eq!(rgb(0.5, 0.0), [122, 74, 29], "brown");
        assert_eq!(rgb(0.75, 0.0), [49, 25, 22], "dark brown");
        assert_eq!(rgb(1.0, 0.0), [24, 22, 22], "black, but not a hole");
        assert_eq!(rgb(0.5, 1.0), [122, 53, 22], "copper red");
        assert_eq!(rgb(0.6, 0.8), [88, 33, 22], "auburn");
        // More melanin is darker in every channel, all the way.
        for r in [0.0, 0.3, 1.0] {
            let steps: Vec<[f32; 3]> = (0..=100)
                .map(|i| pigment::color(i as f32 / 100.0, r))
                .collect();
            for pair in steps.windows(2) {
                assert!((0..3).all(|i| pair[1][i] <= pair[0][i]), "redness {r}");
            }
            assert!(steps[60][0] < steps[40][0] - 0.1, "and visibly so");
        }
        // Redness turns the hue and leaves the brightness of red to Melanin: red stays,
        // green and blue fall.
        for m in [0.2, 0.4, 0.6] {
            let (ash, red) = (pigment::color(m, 0.0), pigment::color(m, 1.0));
            assert!((ash[0] - red[0]).abs() < 1e-5, "melanin {m}");
            assert!(red[1] < ash[1] - 0.02 && red[2] < ash[2], "melanin {m}");
        }
        // The concentrations at the ends of the scale are those of the literature.
        assert_eq!(pigment::absorption(1.0, 0.0), [3.352, 5.576, 10.96]);
        let brown = pigment::absorption((1.3f32 / 8.0).sqrt(), 0.0);
        assert!((brown[0] - 1.3 * 0.419).abs() < 1e-5);
        // Values outside the range count as its ends.
        assert_eq!(pigment::color(-1.0, 2.0), pigment::color(0.0, 1.0));
        assert_eq!(pigment::color(3.0, -1.0), pigment::color(1.0, 0.0));
        assert!((pigment::srgb_encode(0.5) - 0.735_357).abs() < 1e-5);
        assert_eq!(pigment::srgb_encode(0.0), 0.0);
        assert!((pigment::srgb_encode(1.0) - 1.0).abs() < 1e-6);
    }

    /// `COL-7`: white dye and white tints change nothing; other colours multiply.
    #[test]
    fn white_dye_and_white_tints_leave_the_pigment_colour() {
        let strand = pigment_strand();
        let c = StrandColor::from_strand(&strand);
        assert_eq!(c.mode, ColorMode::Melanin);
        assert_eq!((c.root, c.tip, c.dye), ([1.0; 3], [1.0; 3], [1.0; 3]));
        assert_eq!(c.to_uniform()[11..15], [1.0, 0.6, 0.8, 0.4]);
        assert_eq!(c.to_uniform()[16..19], [1.0, 1.0, 1.0]);
        // Without variation the albedo is the pigment colour, from root to tip.
        let plain = pigment::color(0.6, 0.8);
        for t in [0.0, 0.3, 1.0] {
            assert_eq!(c.albedo(t, 0.0, 0.0, 1.0), plain);
        }
        assert_eq!(c.swatch(false), [88, 33, 22]);
        assert_eq!(c.swatch(true), [88, 33, 22]);
        // The root and tip colours the strand keeps for the other way do not show.
        let other = Strand {
            col_root: "#00ff00".into(),
            col_tip: "#0000ff".into(),
            ..strand.clone()
        };
        assert_eq!(StrandColor::from_strand(&other), c);

        // A dye multiplies the whole hair, the tints blend from root to tip.
        let dyed = StrandColor::from_strand(&Strand {
            dye: "#ff8000".into(),
            tint_root: "#808080".into(),
            tint_tip: "#ffffff".into(),
            grad_pos: 0.5,
            grad_len: 1.0,
            ..strand.clone()
        });
        let half = 128.0 / 255.0;
        let root = dyed.albedo(0.0, 0.0, 0.0, 1.0);
        let tip = dyed.albedo(1.0, 0.0, 0.0, 1.0);
        let near = |a: f32, b: f32| (a - b).abs() < 1e-6;
        assert!(near(tip[0], plain[0]) && near(tip[1], plain[1] * half) && tip[2] == 0.0);
        assert!(near(root[0], plain[0] * half) && near(root[1], plain[1] * half * half));
        let middle = dyed.albedo(0.5, 0.0, 0.0, 1.0);
        assert!(root[0] < middle[0] && middle[0] < tip[0]);
        // Brightness and hue variation and the depth shading act as with colours.
        let varied = c.albedo(0.5, 0.0, 1.0, 0.79);
        assert!(near(varied[0], plain[0] * 0.79 * (1.0 + c.hue_var)));
        assert!(near(varied[1], plain[1] * 0.79));
    }

    /// `COL-8`: Saturation takes colour out of the pigment and keeps its brightness.
    #[test]
    fn saturation_takes_the_colour_out_of_the_pigment() {
        let full = StrandColor {
            val_var: 0.0,
            ..StrandColor::from_strand(&pigment_strand())
        };
        let brown = pigment::color(0.6, 0.8);
        // At 1 it is the pigment colour to the last bit.
        assert_eq!(full.saturation, 1.0);
        assert_eq!(pigment::saturate(brown, 1.0), brown);
        assert_eq!(full.pigment(0.0), brown);
        let grey_of = |c: [f32; 3]| 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
        // At 0 a grey of the same brightness, in between a brown with less red in it.
        let grey = pigment::saturate(brown, 0.0);
        assert!(grey.iter().all(|c| (c - grey_of(brown)).abs() < 1e-6));
        let half = StrandColor {
            saturation: 0.5,
            ..full
        };
        let neutral = half.pigment(0.0);
        assert!((grey_of(neutral) - grey_of(brown)).abs() < 1e-6);
        assert!(neutral[0] < brown[0] && neutral[2] > brown[2]);
        assert!(
            neutral[0] > neutral[1] && neutral[1] > neutral[2],
            "still a brown"
        );
        // Values outside 0 … 1 are the nearest end.
        assert_eq!(pigment::saturate(brown, 7.0), brown);
        assert_eq!(pigment::saturate(brown, -1.0), grey);
        // The field of the strand: left out of the file at 1, read back otherwise.
        let mut strand = pigment_strand();
        assert!(serde_json::to_value(&strand)
            .unwrap()
            .get("saturation")
            .is_none());
        assert_eq!(strand.to_full_value()["saturation"], 1.0);
        strand.saturation = 0.4;
        let written = serde_json::to_value(&strand).unwrap();
        assert_eq!(written["saturation"], 0.4);
        let back: Strand = serde_json::from_value(written).unwrap();
        assert_eq!(StrandColor::from_strand(&back).saturation, 0.4);
        // The uniform carries it.
        assert_eq!(StrandColor::from_strand(&back).to_uniform()[15], 0.4);
    }

    /// `COL-7`: Melanin variation spreads the pigment from hair to hair. A hair with less
    /// melanin is lighter and its hue moves; brightness variation only scales.
    #[test]
    fn melanin_variation_changes_brightness_and_hue_of_a_hair() {
        let c = StrandColor {
            val_var: 0.0,
            ..StrandColor::from_strand(&pigment_strand())
        };
        let (light, mean, dark) = (c.pigment(1.0), c.pigment(0.0), c.pigment(-1.0));
        assert_eq!(mean, pigment::color(0.6, 0.8));
        // Variation 0.4 spreads by ±0.1 of melanin.
        let same = |a: [f32; 3], b: [f32; 3]| (0..3).all(|i| (a[i] - b[i]).abs() < 1e-5);
        assert!(same(light, pigment::color(0.5, 0.8)), "{light:?}");
        assert!(same(dark, pigment::color(0.7, 0.8)), "{dark:?}");
        assert!((0..3).all(|i| light[i] >= mean[i] && mean[i] >= dark[i]));
        let ratio = |c: [f32; 3]| c[0] / c[1];
        assert!(
            (ratio(light) - ratio(dark)).abs() > 0.2,
            "the hue moves with the melanin: {} against {}",
            ratio(light),
            ratio(dark)
        );
        assert_eq!(c.albedo(0.3, 1.0, 0.0, 1.0), light);
        // Without variation every hair has the same pigment.
        let even = StrandColor {
            melanin_var: 0.0,
            ..c
        };
        assert_eq!(even.pigment(1.0), even.pigment(-1.0));
        // The spread stays inside the scale.
        let pale = StrandColor {
            melanin: 0.05,
            melanin_var: 1.0,
            ..c
        };
        assert_eq!(pale.pigment(1.0), pigment::color(0.0, 0.8));
        // Brightness variation scales all channels alike on top of it.
        let both = StrandColor { val_var: 0.3, ..c };
        let got = both.albedo(0.3, 1.0, 0.0, 1.0);
        assert!((0..3).all(|i| (got[i] - light[i] * 1.3).abs() < 1e-6));
    }

    /// `COL-7`: the pigment fields in the project file. They are optional, a strand in
    /// colours with untouched pigment values is written as before, and fields of another
    /// version survive.
    #[test]
    fn pigment_fields_round_trip_through_json() {
        use crate::model::PIGMENT_KEYS;
        let plain = serde_json::to_value(Strand::default()).unwrap();
        for key in PIGMENT_KEYS {
            assert!(plain.get(key).is_none(), "{key} is not written");
        }
        let full = Strand::default().to_full_value();
        assert_eq!(full["colorMode"], "colors");
        assert_eq!(
            (&full["melanin"], &full["redness"], &full["melaninVar"]),
            (&json!(0.5), &json!(0.2), &json!(0.2))
        );
        assert_eq!(
            (&full["dye"], &full["tintRoot"], &full["tintTip"]),
            (&json!("#ffffff"), &json!("#ffffff"), &json!("#ffffff"))
        );
        // The full form reads back as the same strand.
        assert_eq!(
            serde_json::from_value::<Strand>(full).unwrap(),
            Strand::default()
        );

        let strand = Strand {
            dye: "#ffe0c0".into(),
            tint_tip: "#fff4e0".into(),
            ..pigment_strand()
        };
        let written = serde_json::to_value(&strand).unwrap();
        assert_eq!(written["colorMode"], "melanin");
        assert_eq!(
            (&written["melanin"], &written["redness"]),
            (&json!(0.6), &json!(0.8))
        );
        assert_eq!(written["melaninVar"], 0.4);
        assert_eq!(written["dye"], "#ffe0c0");
        assert_eq!(written["tintTip"], "#fff4e0");
        assert!(written.get("tintRoot").is_none(), "white: not written");
        assert_eq!(
            written["colRoot"], "#2b1a10",
            "the other way keeps its values"
        );
        let back: Strand = serde_json::from_value(written).unwrap();
        assert_eq!(back, strand);

        // A strand in colours keeps pigment values that were set, and a field this
        // version does not know stays.
        let text = r##"{"id":"s","melanin":0.31,"colorMode":"colors","pigmentFuture":7}"##;
        let kept: Strand = serde_json::from_str(text).unwrap();
        assert_eq!((kept.color_mode, kept.melanin), (ColorMode::Colors, 0.31));
        let again = serde_json::to_value(&kept).unwrap();
        assert_eq!(
            (&again["melanin"], &again["pigmentFuture"]),
            (&json!(0.31), &json!(7))
        );
        assert!(again.get("colorMode").is_none());
        // A way of giving the colour this version does not know is an error, not brown.
        assert!(serde_json::from_str::<Strand>(r#"{"colorMode":"spectral"}"#).is_err());
        // Values outside the scale in a file count as its ends when the colour is made.
        let wild: Strand =
            serde_json::from_str(r#"{"colorMode":"melanin","melanin":7,"redness":-2}"#).unwrap();
        let c = StrandColor::from_strand(&wild);
        assert_eq!((c.melanin, c.redness), (1.0, 0.0));
    }

    #[test]
    fn channel_reference_values() {
        let c = brown();
        let a = attrs(0.5, 0.25, 0.0, 0.0);
        let down = [0.0, 1.0];
        assert_eq!(
            reference_pixel(DisplayChannel::Alpha, &c, &a, 0.3, down),
            [1.0; 3]
        );
        assert_eq!(
            reference_pixel(DisplayChannel::RootTip, &c, &a, 0.3, down),
            [0.3; 3]
        );
        assert_eq!(
            reference_pixel(DisplayChannel::Depth, &c, &a, 0.3, down),
            [0.6; 3]
        );
        assert_eq!(
            reference_pixel(DisplayChannel::Id, &c, &a, 0.3, down),
            [0.34; 3]
        );
        assert!((reference_pixel(DisplayChannel::Spec, &c, &a, 0.3, down)[0] - 0.45).abs() < 1e-6);
        assert!((reference_pixel(DisplayChannel::Ao, &c, &a, 1.0, down)[0] - 0.65).abs() < 1e-6);
        let shaded = reference_pixel(DisplayChannel::Shaded, &c, &a, 0.0, down);
        let albedo = reference_pixel(DisplayChannel::Albedo, &c, &a, 0.0, down);
        assert!((0..3).all(|i| (shaded[i] - albedo[i] * 0.79).abs() < 1e-6));
        // Direction: flow down the texture is the neutral red with green below the middle.
        let dir = reference_pixel(DisplayChannel::Direction, &c, &a, 0.5, down);
        assert!(
            (dir[0] - 128.0 / 255.0).abs() < 1e-6
                && (dir[1] - 1.0 / 255.0).abs() < 1e-6
                && dir[2] == 0.0
        );
        let right = reference_pixel(DisplayChannel::Direction, &c, &a, 0.5, [1.0, 0.0]);
        assert!((right[0] - 1.0).abs() < 1e-6 && (right[1] - 128.0 / 255.0).abs() < 1e-6);
        assert_eq!(
            reference_pixel(DisplayChannel::Normal, &c, &a, 0.5, [0.0, 0.0])[2],
            230.0 / 255.0
        );
    }

    #[test]
    fn display_channels_cover_all_bake_channels() {
        for c in Channel::ALL {
            let d = DisplayChannel::from(c);
            assert_eq!(d.channel(), Some(c));
            assert_eq!(d.label(), c.label());
            assert!(DisplayChannel::ALL.contains(&d));
        }
        assert_eq!(DisplayChannel::Shaded.channel(), None);
        assert_eq!(DisplayChannel::Shaded.background(), None);
        assert_eq!(DisplayChannel::Normal.background(), Some([128, 128, 255]));
        assert_eq!(DisplayChannel::Alpha.background(), Some([0, 0, 0]));
        assert_eq!(
            serde_json::to_value(DisplayChannel::RootTip).unwrap(),
            "roottip"
        );
    }
}
