//! State of the window chrome: which view is shown and the choices of the top bar. No
//! project data and no selection — those live in `session.rs`.

use crate::i18n::Texts;

/// What the centre of the window shows (spec `UV-1`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ViewMode {
    /// F1
    Uv,
    /// F2
    View3d,
    /// F3: UV on the left, 3D on the right.
    Split,
}

/// Display quality of the strands (spec `UV-11`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Quality {
    Preview,
    Work,
    Render,
}

impl Quality {
    pub const ALL: [Quality; 3] = [Quality::Preview, Quality::Work, Quality::Render];

    pub fn label(self, texts: &Texts) -> &'static str {
        match self {
            Quality::Preview => texts.quality_preview,
            Quality::Work => texts.quality_work,
            Quality::Render => texts.quality_render,
        }
    }

    pub fn tooltip(self, texts: &Texts) -> &'static str {
        match self {
            Quality::Preview => texts.quality_preview_tip,
            Quality::Work => texts.quality_work_tip,
            Quality::Render => texts.quality_render_tip,
        }
    }

    pub fn of_core(quality: fhs_core::Quality) -> Self {
        match quality {
            fhs_core::Quality::Preview => Quality::Preview,
            fhs_core::Quality::Work => Quality::Work,
            fhs_core::Quality::Render => Quality::Render,
        }
    }

    /// The detail level of the core this choice stands for.
    pub fn core(self) -> fhs_core::Quality {
        match self {
            Quality::Preview => fhs_core::Quality::Preview,
            Quality::Work => fhs_core::Quality::Work,
            Quality::Render => fhs_core::Quality::Render,
        }
    }
}

/// Render view of the viewports (spec `UV-12`): shaded or one of the nine bake channels
/// (spec `BAKE-1`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RenderChannel {
    Shaded,
    Albedo,
    Alpha,
    Specular,
    Depth,
    Normal,
    Direction,
    RootTip,
    Id,
    AmbientOcclusion,
}

impl RenderChannel {
    pub const ALL: [RenderChannel; 10] = [
        RenderChannel::Shaded,
        RenderChannel::Albedo,
        RenderChannel::Alpha,
        RenderChannel::Specular,
        RenderChannel::Depth,
        RenderChannel::Normal,
        RenderChannel::Direction,
        RenderChannel::RootTip,
        RenderChannel::Id,
        RenderChannel::AmbientOcclusion,
    ];

    pub fn label(self, texts: &Texts) -> &'static str {
        match self {
            RenderChannel::Shaded => texts.channel_shaded,
            RenderChannel::Albedo => texts.channel_albedo,
            RenderChannel::Alpha => texts.channel_alpha,
            RenderChannel::Specular => texts.channel_specular,
            RenderChannel::Depth => texts.channel_depth,
            RenderChannel::Normal => texts.channel_normal,
            RenderChannel::Direction => texts.channel_direction,
            RenderChannel::RootTip => texts.channel_root_tip,
            RenderChannel::Id => texts.channel_id,
            RenderChannel::AmbientOcclusion => texts.channel_ao,
        }
    }

    /// The channel of the core this choice stands for.
    pub fn display(self) -> fhs_core::DisplayChannel {
        use fhs_core::DisplayChannel as D;
        match self {
            RenderChannel::Shaded => D::Shaded,
            RenderChannel::Albedo => D::Albedo,
            RenderChannel::Alpha => D::Alpha,
            RenderChannel::Specular => D::Spec,
            RenderChannel::Depth => D::Depth,
            RenderChannel::Normal => D::Normal,
            RenderChannel::Direction => D::Direction,
            RenderChannel::RootTip => D::RootTip,
            RenderChannel::Id => D::Id,
            RenderChannel::AmbientOcclusion => D::Ao,
        }
    }

    pub fn of_display(channel: fhs_core::DisplayChannel) -> Self {
        channel
            .channel()
            .map_or(RenderChannel::Shaded, Self::of_channel)
    }

    /// The view that shows a bake channel.
    pub fn of_channel(channel: fhs_core::Channel) -> Self {
        use fhs_core::Channel as C;
        match channel {
            C::Albedo => RenderChannel::Albedo,
            C::Alpha => RenderChannel::Alpha,
            C::Spec => RenderChannel::Specular,
            C::Depth => RenderChannel::Depth,
            C::Normal => RenderChannel::Normal,
            C::Direction => RenderChannel::Direction,
            C::RootTip => RenderChannel::RootTip,
            C::Id => RenderChannel::Id,
            C::Ao => RenderChannel::AmbientOcclusion,
        }
    }
}

/// Tabs of the right panel (spec `LAY-2`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PropertyTab {
    Doc,
    Card,
    Spline,
    Strand,
    Mods,
    Color,
    Bake,
}

impl PropertyTab {
    pub const ALL: [PropertyTab; 7] = [
        PropertyTab::Doc,
        PropertyTab::Card,
        PropertyTab::Spline,
        PropertyTab::Strand,
        PropertyTab::Mods,
        PropertyTab::Color,
        PropertyTab::Bake,
    ];

    pub fn label(self, texts: &Texts) -> &'static str {
        match self {
            PropertyTab::Doc => texts.tab_doc,
            PropertyTab::Card => texts.tab_card,
            PropertyTab::Spline => texts.tab_spline,
            PropertyTab::Strand => texts.tab_strand,
            PropertyTab::Mods => texts.tab_mods,
            PropertyTab::Color => texts.tab_color,
            PropertyTab::Bake => texts.tab_bake,
        }
    }
}

/// Limits of the split divider (spec `UV-1`): share of the UV side.
pub const SPLIT_RANGE: std::ops::RangeInclusive<f32> = 0.15..=0.85;

pub struct UiState {
    pub view: ViewMode,
    /// Share of the centre that the UV side takes in the split view.
    pub split: f32,
    pub quality: Quality,
    pub channel: RenderChannel,
    /// Overlay the UVs of the selected meshes in the UV work area (spec `UV-13`).
    pub show_mesh_uvs: bool,
    /// Tab: only the viewports, no menus, panels or bars.
    pub ui_hidden: bool,
    pub help_open: bool,
    /// Tools → MCP Server & Headless: how to connect an agent.
    pub mcp_info_open: bool,
    /// File → Select Sample: the popup with the sample projects.
    pub samples_open: bool,
    /// Mesh outliner inside the 3D viewport collapsed to a narrow strip.
    pub mesh_outliner_collapsed: bool,
}

impl Default for UiState {
    fn default() -> Self {
        Self {
            view: ViewMode::Split,
            split: 0.5,
            quality: Quality::Work,
            channel: RenderChannel::Shaded,
            show_mesh_uvs: true,
            ui_hidden: false,
            help_open: false,
            mcp_info_open: false,
            samples_open: false,
            mesh_outliner_collapsed: false,
        }
    }
}

impl UiState {
    /// Moves the divider; `share` is the wanted share of the UV side.
    pub fn set_split(&mut self, share: f32) {
        self.split = share.clamp(*SPLIT_RANGE.start(), *SPLIT_RANGE.end());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split_stays_within_its_limits() {
        let mut ui = UiState::default();
        assert_eq!(ui.split, 0.5);
        ui.set_split(0.02);
        assert_eq!(ui.split, 0.15);
        ui.set_split(0.99);
        assert_eq!(ui.split, 0.85);
        ui.set_split(0.4);
        assert_eq!(ui.split, 0.4);
    }

    #[test]
    fn channels_and_qualities_map_to_the_core_and_back() {
        for channel in RenderChannel::ALL {
            assert_eq!(RenderChannel::of_display(channel.display()), channel);
        }
        for quality in Quality::ALL {
            assert_eq!(Quality::of_core(quality.core()), quality);
        }
        assert_eq!(
            RenderChannel::of_channel(fhs_core::Channel::RootTip),
            RenderChannel::RootTip
        );
    }
}
