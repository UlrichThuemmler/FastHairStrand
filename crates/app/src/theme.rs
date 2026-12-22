//! Dark theme and the colours of the mockup (`mockup/index.html`, CSS variables in `:root`).

use egui::{Color32, CornerRadius, Stroke};

pub const PANEL: Color32 = Color32::from_rgb(0x1f, 0x1f, 0x21);
/// Bars and section headers.
pub const PANEL_DARK: Color32 = Color32::from_rgb(0x19, 0x19, 0x1b);
pub const LINE: Color32 = Color32::from_rgb(0x30, 0x30, 0x33);
pub const TEXT: Color32 = Color32::from_rgb(0xd9, 0xd9, 0xd9);
pub const TEXT_DIM: Color32 = Color32::from_rgb(0x8a, 0x8a, 0x8e);
pub const ACCENT: Color32 = Color32::from_rgb(0x0b, 0x6a, 0x93);
pub const ACCENT_BRIGHT: Color32 = Color32::from_rgb(0x27, 0xae, 0xe6);
pub const BUTTON: Color32 = Color32::from_rgb(0x2a, 0x2a, 0x2d);
pub const BUTTON_HOVER: Color32 = Color32::from_rgb(0x38, 0x38, 0x3c);
/// Text fields, segmented controls, slider tracks.
pub const INPUT: Color32 = Color32::from_rgb(0x11, 0x11, 0x13);
pub const ROW_HOVER: Color32 = Color32::from_rgb(0x2a, 0x2a, 0x2d);
pub const POPUP: Color32 = Color32::from_rgb(0x24, 0x24, 0x27);
pub const MCP_OFF: Color32 = Color32::from_rgb(0x8a, 0x8a, 0x8e);
/// The MCP server is listening (the green of the mockup's status pill).
pub const MCP_ON: Color32 = Color32::from_rgb(0x7f, 0xd2, 0x8a);

/// Background of the UV work area around the document.
pub const CANVAS: Color32 = Color32::from_rgb(0x24, 0x24, 0x26);
pub const DOCUMENT: Color32 = Color32::from_rgb(0x13, 0x13, 0x15);
pub const DOCUMENT_BORDER: Color32 = Color32::from_rgb(0x6a, 0x6a, 0x70);
/// Grid lines: every whole unit, every quarter, every eighth.
pub const GRID_UNIT: Color32 = Color32::from_rgb(0x3a, 0x3a, 0x40);
pub const GRID_QUARTER: Color32 = Color32::from_rgb(0x25, 0x25, 0x2a);
pub const GRID_EIGHTH: Color32 = Color32::from_rgb(0x1b, 0x1b, 0x1f);
pub const SPLITTER: Color32 = Color32::from_rgb(0x0b, 0x0b, 0x0c);
pub const SPLITTER_GRIP: Color32 = Color32::from_rgb(0x55, 0x55, 0x5a);
pub const VIEWPORT_LABEL: Color32 = Color32::from_rgb(0xa9, 0xa9, 0xad);

/// Colours with a meaning. Cards, strands and custom splines are
/// drawn by the UV editor, the constants are here so that all of them sit in one place.
#[allow(dead_code)]
pub const CARD: Color32 = Color32::from_rgb(0x27, 0xae, 0xe6);
#[allow(dead_code)]
pub const STRAND: Color32 = Color32::from_rgb(0xff, 0xd3, 0x4d);
#[allow(dead_code)]
pub const CUSTOM_SPLINE: Color32 = Color32::from_rgb(0xff, 0x7a, 0xd9);
pub const MESH_UV: Color32 = Color32::from_rgb(0x8f, 0xd1, 0x9a);

/// 3D viewport background: gradient from top to bottom, as in MeshInspector.
pub const VIEWPORT_TOP: Color32 = Color32::from_rgb(0x16, 0x16, 0x16);
pub const VIEWPORT_BOTTOM: Color32 = Color32::from_rgb(0x4b, 0x4b, 0x4b);

/// Ground the hair lies on in the UV-Space in the views Shaded and Albedo (`DOC-4`): the
/// document and the area of the cards. A setting of the program, without effect on bake
/// and export. Dark is the look of the mockup.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum UvBackground {
    #[default]
    Dark,
    Mid,
    Light,
}

impl UvBackground {
    pub const ALL: [UvBackground; 3] = [UvBackground::Dark, UvBackground::Mid, UvBackground::Light];

    /// Value in `settings.ini`.
    pub fn key(self) -> &'static str {
        match self {
            UvBackground::Dark => "dark",
            UvBackground::Mid => "mid",
            UvBackground::Light => "light",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|b| b.key().eq_ignore_ascii_case(key.trim()))
    }

    /// The document outside the cards.
    pub fn document(self) -> Color32 {
        match self {
            UvBackground::Dark => DOCUMENT,
            UvBackground::Mid => Color32::from_rgb(0x74, 0x74, 0x78),
            UvBackground::Light => Color32::from_rgb(0xc2, 0xc2, 0xc6),
        }
    }

    /// The area of a card, a little darker than the document so that empty cards show.
    pub fn card(self) -> Color32 {
        match self {
            UvBackground::Dark => Color32::from_rgb(0x0c, 0x0c, 0x0e),
            UvBackground::Mid => Color32::from_rgb(0x6a, 0x6a, 0x6e),
            UvBackground::Light => Color32::from_rgb(0xb6, 0xb6, 0xba),
        }
    }

    /// Grid lines: every whole unit, every quarter, every eighth. On the grey grounds they
    /// are darker than the document, on the dark one lighter.
    pub fn grid(self) -> [Color32; 3] {
        match self {
            UvBackground::Dark => [GRID_UNIT, GRID_QUARTER, GRID_EIGHTH],
            UvBackground::Mid => [
                Color32::from_rgb(0x3c, 0x3c, 0x40),
                Color32::from_rgb(0x58, 0x58, 0x5c),
                Color32::from_rgb(0x66, 0x66, 0x6a),
            ],
            UvBackground::Light => [
                Color32::from_rgb(0x72, 0x72, 0x76),
                Color32::from_rgb(0x9c, 0x9c, 0xa0),
                Color32::from_rgb(0xb0, 0xb0, 0xb4),
            ],
        }
    }

    /// Outlines, handles and labels were made for the dark ground; on the grey ones they
    /// get a dark rim so that white, yellow and light blue stay readable.
    pub fn needs_halo(self) -> bool {
        self != UvBackground::Dark
    }

    /// Colour of the mesh UV overlay: the light green disappears on light grey.
    pub fn mesh_uv(self) -> Color32 {
        match self {
            UvBackground::Dark => MESH_UV,
            UvBackground::Mid => Color32::from_rgb(0xb6, 0xf2, 0xc0),
            UvBackground::Light => Color32::from_rgb(0x14, 0x6a, 0x2c),
        }
    }
}

pub fn apply(ctx: &egui::Context) {
    // `set_visuals(Visuals::dark())` alone does not take effect in egui 0.36.
    ctx.set_theme(egui::Theme::Dark);
    ctx.style_mut_of(egui::Theme::Dark, |style| {
        let radius = CornerRadius::same(3);
        let visuals = &mut style.visuals;
        visuals.panel_fill = PANEL;
        visuals.window_fill = POPUP;
        visuals.window_stroke = Stroke::new(1.0, Color32::from_rgb(0x3a, 0x3a, 0x3f));
        visuals.extreme_bg_color = INPUT;
        visuals.faint_bg_color = PANEL_DARK;
        visuals.hyperlink_color = ACCENT_BRIGHT;
        visuals.selection.bg_fill = ACCENT;
        visuals.selection.stroke = Stroke::new(1.0, Color32::WHITE);
        visuals.weak_text_color = Some(TEXT_DIM);
        visuals.menu_corner_radius = CornerRadius::same(4);

        let widgets = &mut visuals.widgets;
        widgets.noninteractive.bg_fill = PANEL;
        widgets.noninteractive.bg_stroke = Stroke::new(1.0, LINE);
        widgets.noninteractive.fg_stroke = Stroke::new(1.0, TEXT);
        widgets.noninteractive.corner_radius = radius;

        widgets.inactive.bg_fill = BUTTON;
        widgets.inactive.weak_bg_fill = BUTTON;
        widgets.inactive.bg_stroke = Stroke::NONE;
        widgets.inactive.fg_stroke = Stroke::new(1.0, TEXT);
        widgets.inactive.corner_radius = radius;

        widgets.hovered.bg_fill = BUTTON_HOVER;
        widgets.hovered.weak_bg_fill = BUTTON_HOVER;
        widgets.hovered.bg_stroke = Stroke::NONE;
        widgets.hovered.fg_stroke = Stroke::new(1.0, Color32::WHITE);
        widgets.hovered.corner_radius = radius;
        widgets.hovered.expansion = 0.0;

        widgets.active.bg_fill = ACCENT;
        widgets.active.weak_bg_fill = ACCENT;
        widgets.active.bg_stroke = Stroke::NONE;
        widgets.active.fg_stroke = Stroke::new(1.0, Color32::WHITE);
        widgets.active.corner_radius = radius;
        widgets.active.expansion = 0.0;

        widgets.open.bg_fill = BUTTON_HOVER;
        widgets.open.weak_bg_fill = BUTTON_HOVER;
        widgets.open.bg_stroke = Stroke::NONE;
        widgets.open.corner_radius = radius;

        style.spacing.item_spacing = egui::vec2(6.0, 4.0);
        style.spacing.button_padding = egui::vec2(8.0, 3.0);
    });
}
