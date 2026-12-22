//! The Doc tab (spec section 3): grid, the ground of the UV-Space, the opacity of the mesh
//! UVs, the interpolation of the hair splines, the scene file and the HDRI of the 3D viewport. Ratio and orientation belong to
//! each material ID (`MAT-3`): the gear on its bar in the cards outliner sets
//! them; this tab only shows the layout of the active one.

use fhs_render::render::environment::{EnvironmentSource, EnvironmentStatus};

use fhs_core::Orient;

use crate::i18n::tr;
use crate::panels::props::slider_with;
use crate::session::{PropTarget, Session};
use crate::settings::DEFAULT_MESH_UV_OPACITY;
use crate::state::Quality;
use crate::theme::UvBackground;
use crate::ui::hdri_picker::{self, HdriPicker};
use crate::ui::slider::{value_slider, SliderEvent, SliderRange};
use crate::ui::widgets::{field, note, read_only, section_heading, segmented, Segment};

/// End of the Steps slider; the number field takes more (up to
/// `fhs_core::Interpolation::MAX_STEPS`, `IN-3`).
const STEPS_SLIDER_MAX: f64 = 96.0;

/// What the Doc tab shows besides the document of the project.
pub struct DocTab<'a> {
    /// Name of the loaded scene file, if any.
    pub scene_file: Option<&'a str>,
    pub hdri_picker: &'a mut HdriPicker,
    pub environment: &'a EnvironmentStatus,
    /// Height the HDRI list may take before it scrolls.
    pub hdri_list_height: f32,
    /// Ground of the UV-Space (`DOC-4`): a setting of the program, changed in place.
    pub uv_background: &'a mut UvBackground,
    /// Opacity of the mesh UVs in the UV-Space in percent (`DOC-5`): a setting of the
    /// program as well, no command and no undo step.
    pub mesh_uv_opacity: &'a mut f32,
}

#[derive(Default)]
pub struct DocTabResult {
    /// The environment the user clicked; the application stores it in the project
    /// (`DOC-3`) and remembers it for new projects.
    pub environment: Option<EnvironmentSource>,
}

pub fn show(ui: &mut egui::Ui, session: &mut Session, tab: DocTab<'_>) -> DocTabResult {
    let texts = tr();
    let mut result = DocTabResult::default();
    let doc = session.project().doc.clone();
    let target = PropTarget::Doc;

    section_heading(ui, texts.doc_heading_uv);
    // The layout of the material ID the UV-Space shows, to read; its gear changes it.
    let material = session.material().clone();
    read_only(ui, texts.doc_material, &material.name);
    let [width, height] = material.size();
    let orientation = match material.orient {
        Orient::Horizontal => texts.doc_horizontal,
        Orient::Vertical => texts.doc_vertical,
    };
    read_only(
        ui,
        texts.doc_document,
        &format!("{width} : {height} · {orientation}"),
    );
    let [tex_w, tex_h] = material.texture_size(session.project().bake.res);
    read_only(
        ui,
        texts.doc_texture_at_bake,
        &format!("{tex_w} × {tex_h} px"),
    );
    note(ui, texts.doc_layout_note);
    note(ui, texts.doc_note);
    field(ui, texts.doc_grid, |ui| {
        let mut grid = doc.grid;
        if ui.checkbox(&mut grid, texts.doc_grid_check).changed() {
            session.set_prop(&target, "grid", grid, false);
        }
    });

    field(ui, texts.doc_background, |ui| {
        segmented(
            ui,
            tab.uv_background,
            &[
                Segment::new(UvBackground::Dark, texts.background_dark)
                    .tooltip(texts.doc_background_tip),
                Segment::new(UvBackground::Mid, texts.background_mid)
                    .tooltip(texts.doc_background_tip),
                Segment::new(UvBackground::Light, texts.background_light)
                    .tooltip(texts.doc_background_tip),
            ],
            true,
        );
    });

    let opacity = value_slider(
        ui,
        "doc mesh uv opacity",
        texts.doc_mesh_uv_opacity,
        Some(texts.doc_mesh_uv_opacity_tip),
        f64::from(*tab.mesh_uv_opacity),
        SliderRange {
            min: 0.0,
            max: 100.0,
            step: 1.0,
        },
    );
    match opacity.event {
        Some(SliderEvent::Dragged(v) | SliderEvent::Clicked(v) | SliderEvent::Typed(v)) => {
            *tab.mesh_uv_opacity = (v as f32).clamp(0.0, 100.0);
        }
        None => {}
    }
    if opacity.reset {
        *tab.mesh_uv_opacity = DEFAULT_MESH_UV_OPACITY;
    }

    // Interpolation of the hair splines (`DOC-6`), as on a spline in 3ds Max: adaptive, or
    // a fixed number of steps.
    section_heading(ui, texts.doc_heading_interpolation);
    field(ui, texts.doc_adaptive, |ui| {
        let mut adaptive = doc.adaptive;
        if ui
            .checkbox(&mut adaptive, texts.doc_adaptive_check)
            .on_hover_text(texts.doc_adaptive_tip)
            .changed()
        {
            session.set_prop(&target, "adaptive", adaptive, false);
        }
    });
    // The steps count only while Adaptive is off.
    ui.add_enabled_ui(!doc.adaptive, |ui| {
        slider_with(
            ui,
            session,
            &target,
            "steps",
            texts.doc_steps,
            Some(texts.doc_steps_tip),
            (1.0, STEPS_SLIDER_MAX, 1.0),
            f64::from(doc.steps),
        );
    });
    note(ui, texts.doc_interpolation_note);

    section_heading(ui, texts.doc_heading_detail);
    for (quality, detail) in [
        (Quality::Preview, texts.doc_detail_preview),
        (Quality::Work, texts.doc_detail_work),
        (Quality::Render, texts.doc_detail_render),
    ] {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            ui.label(
                egui::RichText::new(quality.label(texts))
                    .size(11.5)
                    .strong(),
            );
            note(ui, detail);
        });
    }
    note(ui, texts.doc_detail_note);

    section_heading(ui, texts.doc_heading_scene);
    read_only(
        ui,
        texts.doc_mesh_file,
        tab.scene_file.unwrap_or(texts.doc_no_mesh),
    );
    note(ui, texts.doc_scene_note);

    section_heading(ui, texts.doc_heading_environment);
    result.environment =
        hdri_picker::show(ui, tab.hdri_picker, tab.environment, tab.hdri_list_height);

    result
}
