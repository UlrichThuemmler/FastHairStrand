//! Colour parameters of a strand and the reference formulas of the channels.
//!
//! The renderer evaluates the root → tip gradient per pixel in the fragment shader from the UV
//! length `t` (`COL-2`). The functions here are the same formulas on the CPU: the reference for
//! the shader and for tests. Ported from `albedoAt`, `chanAt`, `splineFill` and `dirColor` in
//! the mockup. All colours are sRGB-encoded values in 0–1, exactly as the mockup computes them
//! on 0–255; a shader that wants the same picture does this arithmetic on the encoded values
//! and writes them to a non-sRGB target (or converts at the end).

use crate::generate::SplineAttrs;
use crate::model::{Channel, Strand};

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

/// The colour parameters of one strand, ready to become shader uniforms (`COL-1`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StrandColor {
    /// Root colour, sRGB 0–1.
    pub root: [f32; 3],
    /// Tip colour, sRGB 0–1.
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
        Self {
            root: rgb(&strand.col_root),
            tip: rgb(&strand.col_tip),
            grad_pos: strand.grad_pos as f32,
            grad_len: strand.grad_len as f32,
            val_var: strand.val_var as f32,
            hue_var: strand.hue_var as f32,
            spec: strand.spec as f32,
        }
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
    pub fn albedo(&self, t: f32, val: f32, hue: f32, shade: f32) -> [f32; 3] {
        let k = self.gradient(t);
        let m = (1.0 + val * self.val_var) * shade;
        let h = hue * self.hue_var;
        let mix = |i: usize| (self.root[i] + (self.tip[i] - self.root[i]) * k) * m;
        [mix(0) * (1.0 + h), mix(1), mix(2) * (1.0 - h)]
    }

    /// [`StrandColor::albedo`] as 8 bit values, truncated and clamped like a canvas does.
    pub fn albedo_u8(&self, t: f32, val: f32, hue: f32, shade: f32) -> [u8; 3] {
        self.albedo(t, val, hue, shade)
            .map(|c| (c * 255.0).clamp(0.0, 255.0) as u8)
    }

    /// The parameters as a flat array for a uniform buffer:
    /// `root.rgb, grad_pos, tip.rgb, grad_len, val_var, hue_var, spec, 0`.
    pub fn to_uniform(&self) -> [f32; 12] {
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
