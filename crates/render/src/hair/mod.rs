//! Hair in the 3D viewport: the hair shader for meshes of the group PBR-Hair and the live maps
//! it reads.
//!
//! - [`HairParams`]: the values behind the sliders of spec `3D-6`. Set them with
//!   `ViewportRenderer::set_hair_params`; they live in a uniform, no pipeline is rebuilt.
//! - [`LiveMaps`]: renders the hair maps of a project into three packed textures with mip
//!   chains, a little per frame, and swaps them in when they are complete.
//! - `pass` (crate-internal): pipelines and bind groups of the hair pass inside
//!   `ViewportRenderer`.
//! - [`sample`] and [`glb`]: the sample head with hair cards and the writer of its file.
//! - [`forms`]: the heads of the strand samples, hair cards in a few basic shapes mapped onto
//!   the cards of a project.
//!
//! The shading model is the approximation of the Marschner model that Brian Karis described
//! for Unreal ("Physically Based Hair Shading in Unreal", SIGGRAPH 2016): the lobes R, TT and
//! TRT plus a wrapped term that stands in for multiple scattering. See `shaders/hair.wgsl`.

pub mod forms;
pub mod glb;
pub mod live_maps;
pub mod mips;
pub(crate) mod pass;
pub mod sample;

use std::ops::RangeInclusive;

pub use live_maps::{LiveMapSettings, LiveMaps};

/// Parameters of the hair shader, the same for every mesh of the group PBR-Hair.
///
/// Every field has a `*_RANGE` constant for the slider and a default that looks right on the
/// sample head. Values outside the range are clamped before they reach the shader
/// ([`HairParams::clamped`]).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HairParams {
    /// Weight of the term that stands in for light scattered between the hairs: the soft,
    /// diffuse-looking part. 0 leaves only the highlights and the back light.
    pub scatter: f32,
    /// Strength of the primary (white) highlight R. The specular map of the hair texture
    /// scales it per pixel. 0.5 is the physical reflectance of hair.
    pub specular: f32,
    /// Width of the highlights along the hair. Small values give narrow, glossy bands.
    pub roughness: f32,
    /// Moves the highlights along the hair: negative towards the root, positive towards the
    /// tip. 0 keeps the shift that the cuticle scales cause by themselves.
    pub tangent: f32,
    /// Weight of the transmitted light TT, the glow of hair that is lit from behind.
    pub backlit: f32,
    /// Hair black and unlit, only the alpha of the texture acts: shows the silhouette.
    pub unlit: bool,
}

/// What the hair cards show (spec `UV-12` for the 3D viewport): the shaded hair, or one
/// channel of the live maps without any lighting. The cards keep their coverage in every
/// view, so the silhouette is the same.
///
/// Only the channels the live maps hold can be shown; Normal and AO are not rendered for
/// the 3D viewport (see [`HairView::of_display`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum HairView {
    /// The hair shader with [`HairParams`].
    #[default]
    Shaded,
    /// The hair colour as it is in the texture.
    Albedo,
    /// White hair: what the alpha of the texture covers.
    Alpha,
    /// The depth channel as grey: light in front, dark at the back.
    Depth,
    /// Black at the root, white at the tip.
    RootTip,
    /// One grey value per hair.
    Id,
    /// The direction channel as it is baked (red = right, green = up in the texture).
    Direction,
    /// The specular map as grey.
    Specular,
}

impl HairView {
    /// The view that shows a render view of the UV work area, or `None` for a channel the
    /// live maps do not hold (Normal, AO).
    pub fn of_display(channel: fhs_core::DisplayChannel) -> Option<Self> {
        use fhs_core::DisplayChannel as D;
        match channel {
            D::Shaded => Some(HairView::Shaded),
            D::Albedo => Some(HairView::Albedo),
            D::Alpha => Some(HairView::Alpha),
            D::Depth => Some(HairView::Depth),
            D::RootTip => Some(HairView::RootTip),
            D::Id => Some(HairView::Id),
            D::Direction => Some(HairView::Direction),
            D::Spec => Some(HairView::Specular),
            D::Normal | D::Ao => None,
        }
    }

    /// The number of the view in `struct Hair` of the shader (`modes.z`).
    pub(crate) fn code(self) -> f32 {
        match self {
            HairView::Shaded => 0.0,
            HairView::Albedo => 1.0,
            HairView::Alpha => 2.0,
            HairView::Depth => 3.0,
            HairView::RootTip => 4.0,
            HairView::Id => 5.0,
            HairView::Direction => 6.0,
            HairView::Specular => 7.0,
        }
    }
}

impl Default for HairParams {
    fn default() -> Self {
        Self {
            scatter: 0.6,
            specular: 0.5,
            roughness: 0.3,
            tangent: 0.0,
            backlit: 1.0,
            unlit: false,
        }
    }
}

impl HairParams {
    pub const SCATTER_RANGE: RangeInclusive<f32> = 0.0..=1.0;
    pub const SPECULAR_RANGE: RangeInclusive<f32> = 0.0..=1.0;
    /// Below about 0.1 the highlight is narrower than the variation between the hairs and
    /// starts to sparkle.
    pub const ROUGHNESS_RANGE: RangeInclusive<f32> = 0.1..=1.0;
    pub const TANGENT_RANGE: RangeInclusive<f32> = -1.0..=1.0;
    pub const BACKLIT_RANGE: RangeInclusive<f32> = 0.0..=2.0;

    /// The parameters with every value inside its range; values that are not a number fall
    /// back to the default.
    pub fn clamped(self) -> Self {
        let d = Self::default();
        let fit = |value: f32, range: RangeInclusive<f32>, fallback: f32| {
            if value.is_finite() {
                value.clamp(*range.start(), *range.end())
            } else {
                fallback
            }
        };
        Self {
            scatter: fit(self.scatter, Self::SCATTER_RANGE, d.scatter),
            specular: fit(self.specular, Self::SPECULAR_RANGE, d.specular),
            roughness: fit(self.roughness, Self::ROUGHNESS_RANGE, d.roughness),
            tangent: fit(self.tangent, Self::TANGENT_RANGE, d.tangent),
            backlit: fit(self.backlit, Self::BACKLIT_RANGE, d.backlit),
            unlit: self.unlit,
        }
    }

    /// The two parameter vectors of `struct Hair` in the shaders: `shading` and the first
    /// two components of `modes`.
    pub(crate) fn to_uniform(self) -> ([f32; 4], [f32; 2]) {
        let p = self.clamped();
        (
            [p.scatter, p.specular, p.roughness, p.tangent],
            [p.backlit, if p.unlit { 1.0 } else { 0.0 }],
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_lie_inside_their_ranges() {
        let d = HairParams::default();
        assert!(HairParams::SCATTER_RANGE.contains(&d.scatter));
        assert!(HairParams::SPECULAR_RANGE.contains(&d.specular));
        assert!(HairParams::ROUGHNESS_RANGE.contains(&d.roughness));
        assert!(HairParams::TANGENT_RANGE.contains(&d.tangent));
        assert!(HairParams::BACKLIT_RANGE.contains(&d.backlit));
        assert!(!d.unlit);
        assert_eq!(d.clamped(), d, "clamping the defaults changes nothing");
    }

    #[test]
    fn values_outside_the_ranges_are_clamped() {
        let wild = HairParams {
            scatter: 7.0,
            specular: -1.0,
            roughness: 0.0,
            tangent: -3.0,
            backlit: f32::INFINITY,
            unlit: true,
        }
        .clamped();
        assert_eq!(wild.scatter, 1.0);
        assert_eq!(wild.specular, 0.0);
        assert_eq!(wild.roughness, 0.1);
        assert_eq!(wild.tangent, -1.0);
        assert_eq!(
            wild.backlit,
            HairParams::default().backlit,
            "infinite is not a value a slider can show"
        );
        assert!(wild.unlit, "the switch is not touched");

        let nan = HairParams {
            roughness: f32::NAN,
            ..HairParams::default()
        }
        .clamped();
        assert_eq!(nan.roughness, HairParams::default().roughness);
    }

    #[test]
    fn every_render_view_has_a_hair_view_except_normal_and_ao() {
        use fhs_core::DisplayChannel as D;
        let mut codes = Vec::new();
        for channel in D::ALL {
            match HairView::of_display(channel) {
                Some(view) => codes.push(view.code()),
                None => assert!(matches!(channel, D::Normal | D::Ao), "{channel:?}"),
            }
        }
        assert_eq!(HairView::of_display(D::Shaded), Some(HairView::default()));
        assert_eq!(HairView::default().code(), 0.0, "0 is the shaded hair");
        // Every view has a number of its own.
        codes.sort_by(f32::total_cmp);
        codes.dedup();
        assert_eq!(codes.len(), 8);
    }

    #[test]
    fn the_uniform_carries_the_clamped_values() {
        let (shading, modes) = HairParams {
            scatter: 0.25,
            specular: 2.0,
            roughness: 0.5,
            tangent: 0.5,
            backlit: 1.5,
            unlit: true,
        }
        .to_uniform();
        assert_eq!(shading, [0.25, 1.0, 0.5, 0.5]);
        assert_eq!(modes, [1.5, 1.0]);
        let (_, modes) = HairParams::default().to_uniform();
        assert_eq!(modes[1], 0.0);
    }
}
