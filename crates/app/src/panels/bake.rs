//! The Bake tab (spec section 10): the bake and export settings of the project, the bake
//! itself and the export of the baked maps.
//!
//! As in the mockup there are two steps. **Bake** renders every channel that is switched
//! on into memory (`fhs_render::bake::bake_to_memory`) on a thread of its own, with a
//! progress bar and a Cancel button; when it is done the tab shows a small picture per
//! channel, and a click on one shows that channel in the viewports. **Export** writes the
//! baked maps with the format, packing, names and folder that the tab shows at that
//! moment, again on its own thread. The UI thread only starts the work and polls it.
//!
//! The renderer settings are the ones of the UV work area, so the files show what the
//! viewport shows at quality Render (`BAKE-4`).
//!
//! Every material ID of the project is a texture set of its own (`MAT-7`): the bake renders
//! all of them, or only the active one, each in the size of its own layout, and the export
//! writes each set with the name of its material ID in the file names. The settings of the
//! tab apply to all of them (A4).

use std::path::PathBuf;
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::Instant;

use egui::{Color32, Sense, Stroke, StrokeKind};
use fhs_core::model::{BakeFormat, BakePacking};
use fhs_core::ranges::BAKE_PARAMS;
use fhs_core::{Channel, Project};
use fhs_render::bake::export::{ImageData, PixelKind};
use fhs_render::bake::{
    self, BakeError, BakeProgress, BakeRequest, BakeStage, BakedFile, BakedMaps,
};
use fhs_render::strands::StrandSettings;
use serde_json::json;

use super::props::{button_row, param, slider, text_field, text_prop, RowButton};
use crate::i18n::tr;
use crate::session::{channel_prop, PropTarget, Session};
use crate::theme;
use crate::ui::slider::row_label;
use crate::ui::widgets::{note, read_only, section_heading, segmented, Segment};

const RESOLUTIONS: [u32; 5] = [512, 1024, 2048, 4096, 8192];
/// Width of a result picture in pixels.
const THUMB_WIDTH: u32 = 240;
const ERROR_TEXT: Color32 = Color32::from_rgb(0xf0, 0x8a, 0x70);

/// What the bake thread hands back: per material ID its maps and their small pictures.
struct BakeOutput {
    sets: Vec<(BakedMaps, Vec<(Channel, egui::ColorImage)>)>,
}

struct Job {
    progress: BakeProgress,
    handle: JoinHandle<Result<BakeOutput, BakeError>>,
    started: Instant,
}

/// The maps of one material ID of the last bake.
struct BakedSet {
    maps: Arc<BakedMaps>,
    thumbs: Vec<(Channel, egui::TextureHandle)>,
}

/// The maps of the last bake.
struct Baked {
    sets: Vec<BakedSet>,
    /// `Editor::revision` of the project when the bake started.
    revision: u64,
    seconds: f64,
}

/// What the application lends the tab.
pub struct BakeContext<'a> {
    pub device: &'a wgpu::Device,
    pub queue: &'a wgpu::Queue,
    pub settings: StrandSettings,
}

/// State of bake and export between frames.
#[derive(Default)]
pub struct BakeUi {
    job: Option<Job>,
    export: Option<JoinHandle<Result<Vec<BakedFile>, BakeError>>>,
    baked: Option<Baked>,
    /// Why the last bake or export did not finish.
    error: Option<String>,
    /// Files of the last export.
    written: Vec<PathBuf>,
    /// `Editor::revision` of the project the running bake was started from.
    pending_revision: u64,
    /// Ctrl+Shift+E (`BAKE-5`): the running bake is followed by the export, with these
    /// renderer settings. `None` after a click on "Bake".
    export_after: Option<StrandSettings>,
}

/// A small picture of one baked channel: nearest sample, values as the file holds them
/// (colour on black where it is transparent).
pub fn thumbnail(image: &ImageData) -> egui::ColorImage {
    let width = THUMB_WIDTH.min(image.width).max(1);
    let height = (u64::from(width) * u64::from(image.height) / u64::from(image.width.max(1)))
        .clamp(1, 4096) as u32;
    let components = image.components();
    let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    let mut rgb = Vec::with_capacity((width * height * 3) as usize);
    for y in 0..height {
        let source_y = (u64::from(y) * u64::from(image.height) / u64::from(height)) as usize;
        for x in 0..width {
            let source_x = (u64::from(x) * u64::from(image.width) / u64::from(width)) as usize;
            let at = (source_y * image.width as usize + source_x) * components;
            let pixel = image.values.get(at..at + components).unwrap_or(&[]);
            let color = match (image.kind, pixel) {
                (PixelKind::Gray, [v]) => [*v; 3],
                (PixelKind::Rgb, [r, g, b]) => [*r, *g, *b],
                (PixelKind::Rgba, [r, g, b, a]) => [r * a, g * a, b * a],
                _ => [0.0; 3],
            };
            rgb.extend(color.map(byte));
        }
    }
    egui::ColorImage::from_rgb([width as usize, height as usize], &rgb)
}

/// The request for the project as the tab shows it: name from the project file, a relative
/// folder resolved against it.
fn request_for(session: &Session, settings: StrandSettings) -> BakeRequest {
    let project = session.project();
    let mut request = match &session.path {
        Some(path) => BakeRequest::for_project_file(project, path),
        None => BakeRequest::new(project, session.project_name()),
    };
    request.strands = settings;
    request
}

/// One request per material ID that is to be baked: those ticked in the list of the tab
/// (`Material::bake`, `MAT-7`). Empty if none is.
fn requests_for(session: &Session, settings: StrandSettings) -> Vec<BakeRequest> {
    request_for(session, settings).selected(session.project())
}

/// State of the "All" box above the list of material IDs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Ticked {
    None,
    Some,
    All,
}

fn ticked(project: &Project) -> Ticked {
    let count = project.baked_materials().len();
    if count == 0 {
        Ticked::None
    } else if count == project.materials.len() {
        Ticked::All
    } else {
        Ticked::Some
    }
}

/// What a click in the list of material IDs asks for: the ids and the new tick.
type TickChange = (Vec<String>, bool);

/// The list of material IDs with their ticks (`MAT-7`): "All" above, one row each with the
/// size of its texture. Returns the change of this frame and, for the tests, the rectangles
/// of the boxes ("All" first).
fn material_ticks(ui: &mut egui::Ui, project: &Project) -> (Option<TickChange>, Vec<egui::Rect>) {
    let texts = tr();
    let mut change = None;
    let mut rects = Vec::with_capacity(project.materials.len() + 1);
    let state = ticked(project);
    let mut all = state == Ticked::All;
    let response = ui
        .add(
            egui::Checkbox::new(&mut all, texts.bake_scope_all)
                .indeterminate(state == Ticked::Some),
        )
        .on_hover_text(texts.bake_scope_tip);
    rects.push(response.rect);
    if response.changed() {
        // A click on the mixed box ticks everything, like in a file manager.
        let on = state != Ticked::All;
        let ids = project.materials.iter().map(|m| m.id.clone()).collect();
        change = Some((ids, on));
    }
    for material in &project.materials {
        ui.horizontal(|ui| {
            let [width, height] = material.texture_size(project.bake.res.max(1));
            let size = format!("{width} × {height} px");
            let size_width = 104.0;
            let label_width = (ui.available_width() - size_width - 8.0).max(40.0);
            let mut on = material.bake;
            let check = ui
                .allocate_ui(egui::vec2(label_width, 22.0), |ui| {
                    ui.set_min_width(label_width);
                    ui.add(egui::Checkbox::new(&mut on, material.name.as_str()))
                })
                .inner;
            rects.push(check.rect);
            if check.changed() {
                change = Some((vec![material.id.clone()], on));
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add_space(8.0);
                ui.label(egui::RichText::new(size).size(11.5).color(theme::TEXT_DIM));
            });
        });
    }
    (change, rects)
}

#[derive(Debug, PartialEq, Eq)]
enum ExportObstacle {
    NoFolder,
    RelativeWithoutFile,
}

/// Why the export cannot start. A relative folder is fine as soon as the project has a
/// file, also when that file itself was given relative to the working directory.
fn export_obstacle(session: &Session, request: &BakeRequest) -> Option<ExportObstacle> {
    if session.project().bake.out.trim().is_empty() {
        return Some(ExportObstacle::NoFolder);
    }
    if session.path.is_none() && request.out_dir.is_relative() {
        // Without a project file there is nothing a relative folder could refer to.
        return Some(ExportObstacle::RelativeWithoutFile);
    }
    None
}

fn obstacle_text(obstacle: &ExportObstacle) -> &'static str {
    let texts = tr();
    match obstacle {
        ExportObstacle::NoFolder => texts.bake_no_folder,
        ExportObstacle::RelativeWithoutFile => texts.bake_relative_folder,
    }
}

fn stage_text(stage: BakeStage) -> String {
    let texts = tr();
    match stage {
        BakeStage::Preparing => texts.bake_preparing.to_owned(),
        BakeStage::Rendering(channel) => texts.bake_rendering(channel.label()),
        BakeStage::Processing(channel) => texts.bake_processing(channel.label()),
        BakeStage::Writing(channel) => texts.bake_writing(channel.label()),
        BakeStage::Finished => texts.bake_finishing.to_owned(),
    }
}

impl BakeUi {
    pub fn is_busy(&self) -> bool {
        self.job.is_some() || self.export.is_some()
    }

    /// Starts the bake of the project as it is now.
    fn start(&mut self, session: &mut Session, context: &BakeContext<'_>) {
        let requests = requests_for(session, context.settings);
        let Some(first) = requests.first() else {
            self.error = Some(tr().bake_none_ticked.to_owned());
            return;
        };
        if first.channels().is_empty() {
            self.error = Some(tr().bake_no_channel.to_owned());
            return;
        }
        self.error = None;
        self.export_after = None;
        self.written.clear();
        let progress = BakeProgress::new();
        let (device, queue) = (context.device.clone(), context.queue.clone());
        let project: Project = session.project().clone();
        let shared = progress.clone();
        let spawned = std::thread::Builder::new()
            .name("fhs-bake".into())
            .spawn(move || {
                let sets = bake::bake_all_to_memory(&device, &queue, &project, &requests, &shared)?
                    .into_iter()
                    .map(|maps| {
                        let thumbs = maps
                            .channels()
                            .into_iter()
                            .filter_map(|channel| {
                                maps.image(channel).map(|i| (channel, thumbnail(i)))
                            })
                            .collect();
                        (maps, thumbs)
                    })
                    .collect();
                Ok(BakeOutput { sets })
            });
        match spawned {
            Ok(handle) => {
                self.baked = None;
                self.job = Some(Job {
                    progress,
                    handle,
                    started: Instant::now(),
                });
                // Remember what was baked; the session's revision moves on with edits.
                self.pending_revision = session.editor.revision();
            }
            Err(error) => self.error = Some(error.to_string()),
        }
    }

    /// Ctrl+Shift+E and File → Bake & Export (`BAKE-5`): bakes what the tab has ticked and
    /// exports the files when the bake is done, like a click on "Bake" followed by one on
    /// "Export files". Whatever stops one of the two stops this as well and is reported
    /// as a message, because the tab need not be open.
    pub fn bake_and_export(&mut self, session: &mut Session, context: &BakeContext<'_>) {
        let texts = tr();
        if self.is_busy() {
            session.warn(texts.bake_export_busy);
            return;
        }
        // What would stop the export is checked first: nobody waits for maps that cannot
        // be written afterwards.
        let request = request_for(session, context.settings);
        if let Some(obstacle) = export_obstacle(session, &request) {
            let text = obstacle_text(&obstacle);
            session.warn(text);
            self.error = Some(text.to_owned());
            return;
        }
        self.start(session, context);
        if self.job.is_some() {
            self.export_after = Some(context.settings);
            let channels = Channel::ALL
                .iter()
                .filter(|c| *session.project().bake.ch.get(**c))
                .count();
            let materials = session.project().baked_materials().len();
            session.info(texts.bake_export_started(channels, materials));
        } else if let Some(error) = &self.error {
            // Nothing ticked, no channel, no thread.
            session.warn(error.clone());
        }
    }

    /// Writes the baked maps with the export settings the tab shows now.
    fn start_export(&mut self, session: &mut Session, context: &BakeContext<'_>) {
        self.export_with(session, context.settings);
    }

    fn export_with(&mut self, session: &mut Session, settings: StrandSettings) {
        let Some(baked) = &self.baked else { return };
        let texts = tr();
        let request = request_for(session, settings);
        if let Some(obstacle) = export_obstacle(session, &request) {
            self.error = Some(obstacle_text(&obstacle).to_owned());
            return;
        }
        self.error = None;
        // Each baked set with the request of its material ID as the project names it now;
        // a material ID that is gone since the bake keeps the name it was baked under.
        let project = session.project();
        let pairs: Vec<(Arc<BakedMaps>, BakeRequest)> = baked
            .sets
            .iter()
            .map(|set| {
                let mut request = request.clone().with_material(project, set.maps.material);
                if request.id_name.is_empty() {
                    request.id_name = set.maps.material_name.clone();
                }
                (Arc::clone(&set.maps), request)
            })
            .collect();
        let requests: Vec<BakeRequest> = pairs.iter().map(|(_, r)| r.clone()).collect();
        if let Err(error) = bake::check_names_of(&requests) {
            self.error = Some(texts.export_failed(&error.to_string()));
            return;
        }
        match std::thread::Builder::new()
            .name("fhs-export".into())
            .spawn(move || {
                let mut files = Vec::new();
                for (maps, request) in &pairs {
                    files.extend(maps.export(request)?);
                }
                Ok(files)
            }) {
            Ok(handle) => self.export = Some(handle),
            Err(error) => self.error = Some(error.to_string()),
        }
    }

    /// Collects finished work. Called every frame, whether the tab is open or not.
    pub fn poll(&mut self, ctx: &egui::Context, session: &mut Session) {
        let texts = tr();
        if self
            .job
            .as_ref()
            .is_some_and(|job| job.handle.is_finished())
        {
            if let Some(job) = self.job.take() {
                // The panel of this frame still shows the progress bar.
                ctx.request_repaint();
                let seconds = job.started.elapsed().as_secs_f64();
                match job.handle.join().unwrap_or(Err(BakeError::Thread)) {
                    Ok(output) => {
                        let sets: Vec<BakedSet> = output
                            .sets
                            .into_iter()
                            .map(|(maps, thumbs)| BakedSet {
                                thumbs: thumbs
                                    .into_iter()
                                    .map(|(channel, image)| {
                                        let name =
                                            format!("bake-{}-{}", maps.material, channel.key());
                                        let texture = ctx.load_texture(
                                            name,
                                            image,
                                            egui::TextureOptions::LINEAR,
                                        );
                                        (channel, texture)
                                    })
                                    .collect(),
                                maps: Arc::new(maps),
                            })
                            .collect();
                        let maps: usize = sets.iter().map(|set| set.thumbs.len()).sum();
                        let export_after = self.export_after.take();
                        // Bake and export in one step ends with one message: the files.
                        if export_after.is_none() {
                            match sets.as_slice() {
                                [single] => {
                                    let [width, height] = single.maps.size;
                                    session.info(texts.bake_finished(maps, width, height, seconds));
                                }
                                _ => session.info(texts.bake_finished_sets(
                                    sets.len(),
                                    maps,
                                    seconds,
                                )),
                            }
                        }
                        self.baked = Some(Baked {
                            sets,
                            revision: self.pending_revision,
                            seconds,
                        });
                        if let Some(settings) = export_after {
                            self.export_with(session, settings);
                            if self.export.is_none() {
                                // The project changed while the bake ran (folder emptied,
                                // two material IDs with the same file names).
                                if let Some(error) = &self.error {
                                    session.warn(error.clone());
                                }
                            }
                        }
                    }
                    Err(BakeError::Cancelled) => {
                        self.export_after = None;
                        self.error = Some(texts.bake_cancelled.to_owned());
                    }
                    Err(error) => {
                        self.export_after = None;
                        let text = texts.bake_failed(&error.to_string());
                        session.warn(text.clone());
                        self.error = Some(text);
                    }
                }
            }
        }
        if self.export.as_ref().is_some_and(JoinHandle::is_finished) {
            if let Some(handle) = self.export.take() {
                ctx.request_repaint();
                match handle.join().unwrap_or(Err(BakeError::Thread)) {
                    Ok(files) => {
                        self.written = files.into_iter().map(|f| f.path).collect();
                        let folder = self
                            .written
                            .first()
                            .and_then(|p| p.parent())
                            .map(|p| p.display().to_string())
                            .unwrap_or_default();
                        session.info(texts.export_finished(self.written.len(), &folder));
                    }
                    Err(error) => {
                        let text = texts.export_failed(&error.to_string());
                        session.warn(text.clone());
                        self.error = Some(text);
                    }
                }
            }
        }
        if self.is_busy() {
            // Keeps the progress bar moving and notices the end of the work.
            ctx.request_repaint_after(std::time::Duration::from_millis(50));
        }
    }
}

/// The settings of the project.
fn settings(ui: &mut egui::Ui, session: &mut Session) {
    let texts = tr();
    let bake = session.project().bake.clone();
    let target = PropTarget::Bake;

    section_heading(ui, texts.heading_bake);
    ui.horizontal(|ui| {
        row_label(ui, texts.field_resolution);
        egui::ComboBox::from_id_salt("bake_resolution")
            .selected_text(bake.res.to_string())
            .width(ui.available_width() - 8.0)
            .show_ui(ui, |ui| {
                for res in RESOLUTIONS {
                    if ui
                        .selectable_label(bake.res == res, res.to_string())
                        .clicked()
                    {
                        session.set_prop(&target, "res", res, false);
                    }
                }
            })
            .response
            .on_hover_text(texts.resolution_tip);
    });
    // The sizes stand in the list of material IDs below: each has the size of its layout.
    ui.horizontal(|ui| {
        row_label(ui, texts.field_supersampling);
        let mut ss = bake.ss;
        let segments = [
            Segment::new(1, "1×"),
            Segment::new(2, "2×"),
            Segment::new(4, "4×"),
        ];
        if segmented(ui, &mut ss, &segments, true) {
            session.set_prop(&target, "ss", ss, false);
        }
    });
    slider(
        ui,
        session,
        &target,
        param(&BAKE_PARAMS, "pad"),
        f64::from(bake.pad),
    );

    section_heading(ui, texts.heading_channels);
    for channel in Channel::ALL {
        ui.horizontal(|ui| {
            let mut on = *bake.ch.get(channel);
            let suffix_width = 56.0;
            let label_width = (ui.available_width() - suffix_width - 8.0).max(40.0);
            let check = ui
                .allocate_ui(egui::vec2(label_width, 22.0), |ui| {
                    ui.set_min_width(label_width);
                    ui.checkbox(&mut on, channel.label())
                })
                .inner;
            if check.changed() {
                session.set_prop(&target, "ch", channel_prop(channel, on), false);
            }
            let (changed, left) = text_field(
                ui,
                ("bake_suffix", channel.key()),
                bake.suffix.get(channel),
                suffix_width,
                None,
            );
            if let Some(text) = changed {
                session.set_prop(&target, "suffix", channel_prop(channel, text), true);
            }
            if left {
                session.editor.break_coalescing();
            }
        });
    }

    section_heading(ui, texts.heading_export);
    ui.horizontal(|ui| {
        row_label(ui, texts.field_packing);
        let name = |packing: BakePacking| match packing {
            BakePacking::Separate => texts.packing_separate,
            BakePacking::Unreal => texts.packing_unreal,
        };
        egui::ComboBox::from_id_salt("bake_packing")
            .selected_text(name(bake.pack))
            .width(ui.available_width() - 8.0)
            .show_ui(ui, |ui| {
                for (packing, key) in [
                    (BakePacking::Separate, "separate"),
                    (BakePacking::Unreal, "unreal"),
                ] {
                    if ui
                        .selectable_label(bake.pack == packing, name(packing))
                        .clicked()
                    {
                        session.set_prop(&target, "pack", key, false);
                    }
                }
            });
    });
    ui.horizontal(|ui| {
        row_label(ui, texts.field_format);
        let mut format = bake.fmt;
        let segments = [
            Segment::new(BakeFormat::Png, "PNG"),
            Segment::new(BakeFormat::Tga, "TGA"),
            Segment::new(BakeFormat::Exr, "EXR"),
        ];
        if segmented(ui, &mut format, &segments, true) {
            let key = match format {
                BakeFormat::Png => "png",
                BakeFormat::Tga => "tga",
                BakeFormat::Exr => "exr",
            };
            session.set_prop(&target, "fmt", json!(key), false);
        }
    });
    text_prop(
        ui,
        session,
        &target,
        "out",
        texts.field_folder,
        &bake.out,
        true,
    );
    text_prop(
        ui,
        session,
        &target,
        "pattern",
        texts.field_file_name,
        &bake.pattern,
        true,
    );
    read_only(
        ui,
        texts.bake_example,
        &format!(
            "{}.{}",
            bake::export::sanitize_file_stem(
                &bake.file_stem(
                    &session.project_name(),
                    // The name of the material ID is always part of its file names.
                    session
                        .project()
                        .material_file_ids()
                        .get(session.active_index())
                        .map_or("", String::as_str),
                    Channel::Albedo
                )
            ),
            bake::export::extension(bake.fmt)
        ),
    );
}

fn progress_bar(ui: &mut egui::Ui, fraction: f32) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 8.0), Sense::hover());
    ui.painter().rect_filled(rect, 4.0, theme::INPUT);
    let fill = egui::Rect::from_min_max(
        rect.min,
        egui::pos2(
            rect.left() + rect.width() * fraction.clamp(0.0, 1.0),
            rect.bottom(),
        ),
    );
    ui.painter().rect_filled(fill, 4.0, theme::ACCENT_BRIGHT);
}

/// Draws the tab. Returns the channel of a result picture that was clicked.
pub fn show(
    ui: &mut egui::Ui,
    session: &mut Session,
    state: &mut BakeUi,
    context: &BakeContext<'_>,
) -> Option<Channel> {
    let texts = tr();
    settings(ui, session);
    let mut clicked = None;

    let channels = Channel::ALL
        .iter()
        .filter(|c| *session.project().bake.ch.get(**c))
        .count();
    // Which material IDs are baked (`MAT-7`): the ticked ones. The ticks belong to the
    // project; while a bake runs the list stands still.
    section_heading(ui, &texts.bake_scope.to_uppercase());
    let change = ui
        .add_enabled_ui(state.job.is_none(), |ui| {
            material_ticks(ui, session.project()).0
        })
        .inner;
    if let Some((ids, on)) = change {
        session.set_material_bake(ids, on);
    }
    let baked_materials = session.project().baked_materials().len();
    if let Some(job) = &state.job {
        let status = job.progress.status();
        ui.add_space(8.0);
        progress_bar(ui, status.fraction());
        note(
            ui,
            &format!(
                "{} ({}/{})",
                stage_text(status.stage),
                status.done,
                status.total
            ),
        );
        let label = if status.cancel_requested {
            texts.bake_cancelling
        } else {
            texts.button_cancel
        };
        if button_row(
            ui,
            &[RowButton::new(label).enabled(!status.cancel_requested)],
        )
        .is_some()
        {
            job.progress.cancel();
        }
    } else {
        let bake_label = if baked_materials > 1 {
            texts.bake_maps_of(channels, baked_materials)
        } else {
            texts.bake_maps(channels)
        };
        let exporting = state.export.is_some();
        let export_label = if exporting {
            texts.export_running
        } else {
            texts.button_export
        };
        match button_row(
            ui,
            &[
                RowButton::new(&bake_label)
                    .accent(true)
                    .enabled(!exporting && baked_materials > 0)
                    .tip(texts.bake_tip),
                RowButton::new(export_label)
                    .enabled(state.baked.is_some() && !exporting)
                    .tip(texts.export_tip),
            ],
        ) {
            Some(0) => state.start(session, context),
            Some(1) => state.start_export(session, context),
            _ => {}
        }
        // `BAKE-5`: both buttons in one step.
        note(ui, texts.bake_export_hint);
    }
    if baked_materials == 0 && state.job.is_none() {
        note(ui, texts.bake_none_ticked);
    }
    if let Some(error) = &state.error {
        ui.label(egui::RichText::new(error).size(11.5).color(ERROR_TEXT));
    }

    if let Some(baked) = &state.baked {
        section_heading(ui, texts.heading_result);
        if let [single] = baked.sets.as_slice() {
            let [width, height] = single.maps.size;
            note(
                ui,
                &texts.bake_result(single.thumbs.len(), width, height, baked.seconds),
            );
        }
        if baked.revision != session.editor.revision() {
            note(ui, texts.bake_outdated);
        }
        let several = baked.sets.len() > 1 || session.project().materials.len() > 1;
        // A click on a picture: (index of the material ID, channel).
        let mut picked: Option<(usize, Channel)> = None;
        for set in &baked.sets {
            if several {
                let [width, height] = set.maps.size;
                ui.add_space(4.0);
                ui.label(
                    egui::RichText::new(texts.bake_set_result(
                        &set.maps.material_name,
                        set.thumbs.len(),
                        width,
                        height,
                    ))
                    .size(11.5)
                    .color(theme::TEXT),
                );
            }
            let columns = 3;
            let gap = 6.0;
            let cell =
                ((ui.available_width() - gap * (columns as f32 - 1.0)) / columns as f32).max(40.0);
            for row in set.thumbs.chunks(columns) {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = gap;
                    for (channel, texture) in row {
                        let aspect = texture.size()[1] as f32 / texture.size()[0].max(1) as f32;
                        // A tall texture set would push everything else out of the tab.
                        let picture = (cell * aspect).clamp(18.0, cell * 2.0);
                        let size = egui::vec2(cell, picture + 16.0);
                        let (rect, response) = ui.allocate_exact_size(size, Sense::click());
                        let width = (picture / aspect.max(1e-3)).min(cell);
                        let image = egui::Rect::from_min_size(
                            rect.min + egui::vec2((cell - width) * 0.5, 0.0),
                            egui::vec2(width, picture),
                        );
                        ui.painter().rect_filled(rect, 3.0, theme::PANEL_DARK);
                        ui.painter().image(
                            texture.id(),
                            image,
                            egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                            Color32::WHITE,
                        );
                        ui.painter().text(
                            egui::pos2(rect.left() + 4.0, rect.bottom() - 8.0),
                            egui::Align2::LEFT_CENTER,
                            channel.label(),
                            egui::FontId::proportional(10.5),
                            theme::TEXT_DIM,
                        );
                        let border = if response.hovered() {
                            theme::ACCENT_BRIGHT
                        } else {
                            theme::LINE
                        };
                        ui.painter().rect_stroke(
                            rect,
                            3.0,
                            Stroke::new(1.0, border),
                            StrokeKind::Inside,
                        );
                        if response.on_hover_text(texts.bake_thumb_tip).clicked() {
                            picked = Some((set.maps.material, *channel));
                        }
                    }
                });
                ui.add_space(2.0);
            }
        }
        note(ui, texts.bake_thumb_tip);
        if let Some((material, channel)) = picked {
            // The viewports show the channel, the UV-Space the material ID it belongs to.
            if let Some(id) = session
                .project()
                .materials
                .get(material)
                .map(|m| m.id.clone())
            {
                session.set_active(&id);
            }
            clicked = Some(channel);
        }
    }

    if !state.written.is_empty() {
        section_heading(ui, texts.heading_written);
        if let Some(folder) = state.written.first().and_then(|p| p.parent()) {
            note(ui, &folder.display().to_string());
        }
        for path in &state.written {
            let name = path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            ui.add(egui::Label::new(egui::RichText::new(name).size(11.5)).truncate())
                .on_hover_text(path.display().to_string());
        }
    }
    clicked
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thumbnails_keep_the_aspect_and_show_colour_on_black() {
        // 480 × 240 grey ramp: left black, right white.
        let (w, h) = (480u32, 240u32);
        let values: Vec<f32> = (0..h)
            .flat_map(|_| (0..w).map(move |x| x as f32 / (w - 1) as f32))
            .collect();
        let gray = ImageData {
            width: w,
            height: h,
            kind: PixelKind::Gray,
            values,
            srgb: false,
        };
        let thumb = thumbnail(&gray);
        assert_eq!(thumb.size, [240, 120]);
        assert_eq!(thumb.pixels[0], Color32::from_rgb(0, 0, 0));
        assert!(thumb.pixels[239].r() > 250);
        // Albedo is RGBA: fully transparent pixels are black, whatever their colour.
        let rgba = ImageData {
            width: 2,
            height: 1,
            kind: PixelKind::Rgba,
            values: vec![1.0, 0.5, 0.0, 1.0, 1.0, 1.0, 1.0, 0.0],
            srgb: true,
        };
        let thumb = thumbnail(&rgba);
        assert_eq!(thumb.size, [2, 1]);
        assert_eq!(thumb.pixels[0], Color32::from_rgb(255, 128, 0));
        assert_eq!(thumb.pixels[1], Color32::from_rgb(0, 0, 0));
    }

    #[test]
    fn the_request_takes_name_and_folder_from_the_project_file() {
        let mut session = Session::default();
        session.set_prop(&PropTarget::Bake, "out", "textures", false);
        let request = request_for(&session, StrandSettings::default());
        assert_eq!(request.project_name, "Untitled");
        assert!(
            request.out_dir.is_relative(),
            "no project file: nothing to resolve against"
        );
        session.path = Some(PathBuf::from("W:/Hair/LongHair_A.fhs.json"));
        let request = request_for(&session, StrandSettings::default());
        assert_eq!(request.project_name, "LongHair_A");
        assert_eq!(request.out_dir, PathBuf::from("W:/Hair").join("textures"));
        // An absolute folder stays as it is.
        session.set_prop(&PropTarget::Bake, "out", "D:/Out", false);
        let request = request_for(&session, StrandSettings::default());
        assert_eq!(request.out_dir, PathBuf::from("D:/Out"));
    }

    /// The whole way of the tab on a real device, without a window: bake in the
    /// background, collect the result, draw the tab with its thumbnails, export.
    #[test]
    fn bake_then_export_writes_the_files_next_to_the_project() {
        use crate::ui::test_harness::Harness;
        use fhs_render::strands::HeadlessGpu;

        let gpu = match HeadlessGpu::new() {
            Ok(gpu) => gpu,
            Err(error) => {
                eprintln!("skipped, no graphics device: {error}");
                return;
            }
        };
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/test-tmp/bake_panel");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("scratch folder");

        let sample = include_str!("../../../../samples/LongHair_A.fhs.json");
        let mut session = Session::default();
        session
            .editor
            .replace_project(Project::from_json_str(sample).expect("sample"));
        session.path = Some(dir.join("Panel.fhs.json"));
        // Never the folder of the sample (`D:/Export/Hair/`): a relative one next to the file.
        assert!(session.set_prop(&PropTarget::Bake, "out", "maps", false));
        assert!(session.set_prop(&PropTarget::Bake, "res", 512, false));

        let context = BakeContext {
            device: &gpu.device,
            queue: &gpu.queue,
            settings: StrandSettings::default(),
        };
        let mut state = BakeUi::default();
        let mut harness = Harness::new(420.0, 1200.0);
        let wait = |state: &mut BakeUi, session: &mut Session, harness: &mut Harness| {
            for _ in 0..3000 {
                harness.frame(vec![], |ui| {
                    show(ui, session, state, &context);
                });
                state.poll(&harness.ctx, session);
                if !state.is_busy() {
                    return;
                }
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            panic!("bake or export did not finish");
        };

        // Export before a bake does nothing.
        state.start_export(&mut session, &context);
        assert!(!state.is_busy());

        state.start(&mut session, &context);
        assert!(state.is_busy(), "{:?}", state.error);
        wait(&mut state, &mut session, &mut harness);
        assert_eq!(state.error, None);
        let baked = state.baked.as_ref().expect("result");
        assert_eq!(baked.sets.len(), 1);
        assert_eq!(baked.sets[0].maps.size, [512, 256]);
        assert_eq!(baked.sets[0].thumbs.len(), 9);
        assert!(!dir.join("maps").exists(), "the bake writes nothing");

        state.start_export(&mut session, &context);
        assert!(state.is_busy(), "{:?}", state.error);
        wait(&mut state, &mut session, &mut harness);
        assert_eq!(state.error, None);
        assert_eq!(state.written.len(), 9);
        for file in &state.written {
            assert!(file.starts_with(dir.join("maps")), "{}", file.display());
            assert!(file.is_file(), "{}", file.display());
        }
        // The name of the material ID is part of the names, also with a single one.
        assert!(dir.join("maps").join("T_Panel_ID_01_A.png").is_file());
        assert!(!dir.join("maps").join("T_Panel_A.png").exists());
        // One more frame draws the list of written files.
        harness.frame(vec![], |ui| {
            show(ui, &mut session, &mut state, &context);
        });

        // `MAT-7`: a second material ID is a texture set of its own. All of them are baked,
        // each in the size of its layout, and each gets its name into its file names.
        session.add_material();
        let fringe = session.active_id();
        session.rename_material(&fringe, "Fringe");
        session.set_material_layout(&fringe, "ratio", 1);
        session.move_cards(vec!["n19".to_owned()], &fringe, None);
        assert!(session.set_prop(&PropTarget::Bake, "res", 256, false));
        let requests = requests_for(&session, context.settings);
        assert_eq!(requests.len(), 2, "both are ticked");
        state.start(&mut session, &context);
        wait(&mut state, &mut session, &mut harness);
        assert_eq!(state.error, None);
        let baked = state.baked.as_ref().expect("result");
        let sizes: Vec<[u32; 2]> = baked.sets.iter().map(|set| set.maps.size).collect();
        assert_eq!(sizes, [[256, 128], [256, 256]]);
        assert_eq!(baked.sets[1].maps.material_name, "Fringe");
        state.start_export(&mut session, &context);
        wait(&mut state, &mut session, &mut harness);
        assert_eq!(state.error, None);
        assert_eq!(state.written.len(), 18);
        for name in [
            "T_Panel_ID_01_A.png",
            "T_Panel_Fringe_A.png",
            "T_Panel_Fringe_AO.png",
        ] {
            assert!(dir.join("maps").join(name).is_file(), "{name}");
        }

        // Only the ticked material IDs: one set, and the export writes only its files.
        let first = session.project().materials[0].id.clone();
        let steps = session.editor.undo_len();
        session.set_material_bake(vec![first.clone()], false);
        assert_eq!(
            session.editor.undo_len(),
            steps + 1,
            "a tick is an undo step"
        );
        let requests = requests_for(&session, context.settings);
        assert_eq!(requests.len(), 1);
        assert_eq!(requests[0].id_name, "Fringe");
        state.start(&mut session, &context);
        wait(&mut state, &mut session, &mut harness);
        let baked = state.baked.as_ref().expect("result");
        assert_eq!(baked.sets.len(), 1);
        assert_eq!(baked.sets[0].maps.material, 1);
        state.start_export(&mut session, &context);
        wait(&mut state, &mut session, &mut harness);
        assert_eq!(state.written.len(), 9);
        assert!(state
            .written
            .iter()
            .all(|path| path.to_string_lossy().contains("_Fringe_")));
        // A click on a result picture of the tab is drawn without trouble.
        harness.frame(vec![], |ui| {
            show(ui, &mut session, &mut state, &context);
        });
        // Nothing ticked: nothing is baked, and the tab says why.
        session.set_material_bake(vec![fringe.clone()], false);
        assert!(requests_for(&session, context.settings).is_empty());
        state.start(&mut session, &context);
        assert!(!state.is_busy());
        assert_eq!(state.error.as_deref(), Some(tr().bake_none_ticked));
        harness.frame(vec![], |ui| {
            show(ui, &mut session, &mut state, &context);
        });
        session.set_material_bake(vec![first, fringe.clone()], true);
        assert_eq!(requests_for(&session, context.settings).len(), 2);

        // Cancel: the running bake ends with a message. The earlier result was given up
        // when the new bake started (its maps are large), so there is nothing to export.
        assert!(session.set_prop(&PropTarget::Bake, "res", 4096, false));
        state.start(&mut session, &context);
        state.job.as_ref().expect("running bake").progress.cancel();
        wait(&mut state, &mut session, &mut harness);
        assert_eq!(state.error.as_deref(), Some(tr().bake_cancelled));
        assert!(state.baked.is_none());
    }

    /// `BAKE-5`: Ctrl+Shift+E bakes what is ticked and exports the files in one step, and
    /// reports whatever stops the bake or the export as a message.
    #[test]
    fn bake_and_export_in_one_step() {
        use crate::session::Note;
        use crate::ui::test_harness::Harness;
        use fhs_render::strands::HeadlessGpu;

        let gpu = match HeadlessGpu::new() {
            Ok(gpu) => gpu,
            Err(error) => {
                eprintln!("skipped, no graphics device: {error}");
                return;
            }
        };
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/test-tmp/bake_and_export");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("scratch folder");
        let context = BakeContext {
            device: &gpu.device,
            queue: &gpu.queue,
            settings: StrandSettings::default(),
        };
        let texts = tr();
        let warned = |session: &mut Session| -> Vec<String> {
            session
                .take_notes()
                .into_iter()
                .filter_map(|note| match note {
                    Note::Warn(text) => Some(text),
                    Note::Info(_) => None,
                })
                .collect()
        };
        let sample = include_str!("../../../../samples/LongHair_A.fhs.json");
        let mut session = Session::default();
        session
            .editor
            .replace_project(Project::from_json_str(sample).expect("sample"));
        assert!(session.set_prop(&PropTarget::Bake, "res", 256, false));
        let mut state = BakeUi::default();
        session.take_notes();

        // A project without a file and a relative folder: save first. Nothing is baked.
        assert!(session.set_prop(&PropTarget::Bake, "out", "maps", false));
        state.bake_and_export(&mut session, &context);
        assert!(!state.is_busy());
        assert_eq!(warned(&mut session), [texts.bake_relative_folder]);
        assert_eq!(state.error.as_deref(), Some(texts.bake_relative_folder));
        // No folder at all.
        assert!(session.set_prop(&PropTarget::Bake, "out", "", false));
        state.bake_and_export(&mut session, &context);
        assert!(!state.is_busy());
        assert_eq!(warned(&mut session), [texts.bake_no_folder]);

        session.path = Some(dir.join("Quick.fhs.json"));
        assert!(session.set_prop(&PropTarget::Bake, "out", "maps", false));
        // No material ID ticked.
        let first = session.project().materials[0].id.clone();
        session.set_material_bake(vec![first.clone()], false);
        state.bake_and_export(&mut session, &context);
        assert!(!state.is_busy());
        assert_eq!(warned(&mut session), [texts.bake_none_ticked]);
        session.set_material_bake(vec![first], true);
        // No channel switched on.
        for channel in Channel::ALL {
            session.set_prop(&PropTarget::Bake, "ch", channel_prop(channel, false), false);
        }
        state.bake_and_export(&mut session, &context);
        assert!(!state.is_busy());
        assert_eq!(warned(&mut session), [texts.bake_no_channel]);
        assert!(!dir.join("maps").exists(), "nothing was written so far");

        // Two channels: one call, two files.
        for channel in [Channel::Albedo, Channel::Alpha] {
            session.set_prop(&PropTarget::Bake, "ch", channel_prop(channel, true), false);
        }
        let mut harness = Harness::new(420.0, 1200.0);
        let wait = |state: &mut BakeUi, session: &mut Session, harness: &mut Harness| {
            for _ in 0..3000 {
                harness.frame(vec![], |ui| {
                    show(ui, session, state, &context);
                });
                state.poll(&harness.ctx, session);
                if !state.is_busy() {
                    return;
                }
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            panic!("bake or export did not finish");
        };
        let undo_steps = session.editor.undo_len();
        state.bake_and_export(&mut session, &context);
        assert!(state.is_busy(), "{:?}", state.error);
        assert_eq!(
            session.take_notes(),
            [Note::Info(texts.bake_export_started(2, 1))]
        );
        // Pressed again while it runs: a message, nothing else.
        state.bake_and_export(&mut session, &context);
        assert_eq!(warned(&mut session), [texts.bake_export_busy]);
        wait(&mut state, &mut session, &mut harness);
        assert_eq!(state.error, None);
        assert_eq!(state.written.len(), 2);
        let folder = dir.join("maps");
        for name in ["T_Quick_ID_01_A.png", "T_Quick_ID_01_O.png"] {
            assert!(folder.join(name).is_file(), "{name}");
        }
        assert_eq!(std::fs::read_dir(&folder).expect("folder").count(), 2);
        // One message at the end: how many files went where.
        let shown = folder.display().to_string();
        assert_eq!(
            session.take_notes(),
            [Note::Info(texts.export_finished(2, &shown))]
        );
        assert_eq!(
            session.editor.undo_len(),
            undo_steps,
            "the project is not changed"
        );
        assert!(state.baked.is_some(), "the maps stay for the tab");

        // A click on "Bake" afterwards is only a bake again.
        state.start(&mut session, &context);
        wait(&mut state, &mut session, &mut harness);
        assert!(state.written.is_empty());
        session.take_notes();

        // Cancelled: no export follows, and the next plain bake does not export either.
        assert!(session.set_prop(&PropTarget::Bake, "res", 4096, false));
        state.bake_and_export(&mut session, &context);
        state.job.as_ref().expect("running bake").progress.cancel();
        wait(&mut state, &mut session, &mut harness);
        assert_eq!(state.error.as_deref(), Some(texts.bake_cancelled));
        assert!(state.export_after.is_none() && state.written.is_empty());
        assert!(session.set_prop(&PropTarget::Bake, "res", 256, false));
        session.take_notes();

        // A folder that cannot be written (its name is taken by a file): the bake runs,
        // the export reports the failure.
        std::fs::write(dir.join("blocked"), b"a file, not a folder").expect("file");
        assert!(session.set_prop(&PropTarget::Bake, "out", "blocked", false));
        state.bake_and_export(&mut session, &context);
        assert!(state.is_busy());
        wait(&mut state, &mut session, &mut harness);
        let warnings = warned(&mut session);
        assert_eq!(warnings.len(), 1, "{warnings:?}");
        assert!(state.error.as_deref() == Some(warnings[0].as_str()));
        assert!(state.written.is_empty());
    }

    /// `MAT-7`: the list of material IDs. A box per material ID ticks it, "All" ticks or
    /// unticks every one and shows a mixed state in between.
    #[test]
    fn the_list_of_material_ids_ticks_one_or_all() {
        use crate::ui::test_harness::{button, moved, Harness};
        let mut session = Session::default();
        session.add_material();
        let second = session.active_id();
        let first = session.project().materials[0].id.clone();
        let mut harness = Harness::new(420.0, 300.0);
        // One frame of the list; a click at `at` if given.
        let mut click = |session: &mut Session, at: Option<usize>| -> Vec<egui::Rect> {
            let mut rects = Vec::new();
            let draw = |session: &mut Session, harness: &mut Harness, events| {
                let mut out = (None, Vec::new());
                harness.frame(events, |ui| out = material_ticks(ui, session.project()));
                if let Some((ids, on)) = out.0 {
                    session.set_material_bake(ids, on);
                }
                out.1
            };
            rects = draw(session, &mut harness, vec![])
                .into_iter()
                .chain(rects)
                .collect();
            if let Some(index) = at {
                let pos = rects[index].left_center() + egui::vec2(8.0, 0.0);
                draw(session, &mut harness, vec![moved(pos)]);
                draw(session, &mut harness, vec![button(pos, true)]);
                draw(session, &mut harness, vec![button(pos, false)]);
            }
            rects
        };
        let rects = click(&mut session, None);
        assert_eq!(rects.len(), 3, "All and one box per material ID");
        assert_eq!(ticked(session.project()), Ticked::All);

        // The box of the second material ID.
        click(&mut session, Some(2));
        assert_eq!(session.project().baked_materials(), [0]);
        assert_eq!(ticked(session.project()), Ticked::Some);
        // "All" in the mixed state ticks everything …
        click(&mut session, Some(0));
        assert_eq!(ticked(session.project()), Ticked::All);
        // … and once more unticks everything.
        click(&mut session, Some(0));
        assert_eq!(ticked(session.project()), Ticked::None);
        assert!(session.project().baked_materials().is_empty());
        // One box again: mixed.
        click(&mut session, Some(1));
        assert_eq!(session.project().baked_materials(), [0]);
        // Each click was one undo step.
        session.undo();
        assert_eq!(ticked(session.project()), Ticked::None);
        session.undo();
        assert_eq!(ticked(session.project()), Ticked::All);
        assert!(session.project().material(&first).unwrap().bake);
        assert!(session.project().material(&second).unwrap().bake);
    }

    #[test]
    fn the_export_needs_a_folder_and_something_a_relative_one_refers_to() {
        let obstacle = |session: &Session| {
            export_obstacle(session, &request_for(session, StrandSettings::default()))
        };
        let mut session = Session::default();
        session.set_prop(&PropTarget::Bake, "out", "  ", false);
        assert_eq!(obstacle(&session), Some(ExportObstacle::NoFolder));
        session.set_prop(&PropTarget::Bake, "out", "textures", false);
        assert_eq!(
            obstacle(&session),
            Some(ExportObstacle::RelativeWithoutFile)
        );
        // Found at the program: a project opened as `target\x\a.fhs.json` (relative to the
        // working directory) was refused although it has a file.
        session.path = Some(PathBuf::from("target/x/a.fhs.json"));
        assert_eq!(obstacle(&session), None);
        session.path = None;
        session.set_prop(&PropTarget::Bake, "out", "D:/Out", false);
        assert_eq!(obstacle(&session), None);
    }

    /// `FILE-5`: a sample is opened as an untitled project. Its folder `export/` counted
    /// from the sample file; without a file the export asks for saving first instead of
    /// writing into the folder of the samples, the program folder or the working directory.
    #[test]
    fn an_untitled_sample_exports_nothing_until_it_is_saved() {
        let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../samples");
        let sample = crate::samples::list(&folder)
            .into_iter()
            .next()
            .expect("a sample");
        let mut session = Session::default();
        assert!(session.open_as_untitled(&sample.project, &sample.title, "X.fhs.json", |_| {}));
        assert_eq!(session.project().bake.out, "export/");
        let request = request_for(&session, StrandSettings::default());
        assert!(request.out_dir.is_relative());
        assert_eq!(
            export_obstacle(&session, &request),
            Some(ExportObstacle::RelativeWithoutFile)
        );
        // The names would not be those of the sample either.
        assert_eq!(request.project_name, "Untitled");
        // Saved: the folder counts from the new place.
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/test-tmp/untitled_export");
        std::fs::create_dir_all(&dir).expect("folder");
        assert!(session.save_to(&dir.join("Mine.fhs.json")));
        let request = request_for(&session, StrandSettings::default());
        assert_eq!(export_obstacle(&session, &request), None);
        assert_eq!(request.out_dir, dir.join("export/"));
        assert_eq!(request.project_name, "Mine");
    }
}
