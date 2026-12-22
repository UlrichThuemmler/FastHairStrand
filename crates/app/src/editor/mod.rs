//! UV work area (spec section 4): the document, the strand preview, the cards, strands and
//! custom splines with their handles, and the mesh UVs of the selected meshes.
//!
//! This file is the egui side only: it turns the pointer of one `Response` into calls of
//! the gesture state machine ([`gesture::Gestures`]) and paints. What a drag does is in
//! `gesture.rs`, what things look like in `paint.rs`, the strands behind
//! [`preview::StrandLayer`] (GPU texture in `gpu_layer.rs`, CPU fallback in `preview.rs`),
//! and everything that maps between document and screen in
//! [`canvas::CanvasView`].
//!
//! Drawing order as in the mockup: background, document, grid, border, strands (card by
//! card), mesh UVs, outlines and gizmos, snap lines, marquee, labels, tool buttons.

pub mod canvas;
pub mod gesture;
pub mod gpu_layer;
pub mod mesh_uv;
pub mod paint;
pub mod preview;

use egui::{
    Align, Align2, Color32, FontId, Layout, PointerButton, Sense, Shape, Stroke, StrokeKind,
};
use fhs_core::color::DisplayChannel;
use fhs_core::{pick, NodeRef, Quality};
use fhs_render::render::uv_space::UvOverlay;
use fhs_render::render::ViewportRenderer;
use fhs_render::scene::{MaterialId, MeshId};
use fhs_render::view::SceneView;
use glam::Vec2;

use crate::egui_bridge::EguiTexture;
use crate::i18n::{format_count, tr};
use crate::session::{Mode, PresetRef, Session, Tool};
use crate::theme;
use crate::ui::widgets::overlay_button;
use crate::viewport::input::wheel_steps;
use canvas::{CanvasView, Margins};
use gesture::{Cursor, Env, Gestures, Pointer};
use mesh_uv::{MeshUvCache, MeshUvData};
use paint::{Overlay, ToScreen};
use preview::{LayerFrame, LayerStats, LinePreview, StrandLayer};

/// Grid step in document units (spec `DOC-2`).
pub const GRID_STEPS_PER_UNIT: u32 = 8;
/// Free space around a framed selection, in document units (as in the mockup).
const FRAME_MARGIN: f64 = 0.06;

/// What the work area needs from the application for one frame.
pub struct WorkArea<'a> {
    pub session: &'a mut Session,
    pub quality: Quality,
    pub channel: DisplayChannel,
    /// "Viewport only" (Tab): smaller margins when framing, no tool buttons.
    pub ui_hidden: bool,
    pub show_mesh_uvs: bool,
    /// Text in the lower left corner.
    pub label: String,
    /// Islands and snap candidates of the selected meshes.
    pub mesh_uv: &'a MeshUvData,
    /// Settings of the strand renderer, the same as for the bake.
    pub strand_settings: fhs_render::strands::StrandSettings,
    /// Ground of the document and the cards in the views Shaded and Albedo (`DOC-4`).
    pub background: theme::UvBackground,
    /// Opacity of the mesh UV overlay, 0 to 1 (`DOC-5`). Only the lines: snapping to the
    /// mesh UVs works at 0 as well.
    pub mesh_uv_opacity: f32,
    /// Material slots of hair meshes that show another material ID than the active one:
    /// their UVs stay out of the picture (`MAT-4`, A3).
    pub hidden_slots: &'a [(MeshId, MaterialId)],
    pub scene: Option<&'a mut SceneView>,
    pub renderer: &'a mut ViewportRenderer,
}

/// How the mesh UV overlay is drawn in one frame.
struct MeshUvLook<'a> {
    /// Colour and opacity.
    tint: MeshUvTint,
    /// Material slots whose UVs are left out (`WorkArea::hidden_slots`).
    hidden_slots: &'a [(MeshId, MaterialId)],
}

pub struct UvEditor {
    pub view: CanvasView,
    /// Keep the framed rectangle framed until the user pans or zooms. Set again by F.
    auto_frame: bool,
    /// Area size, document size and UI state the view was last framed for.
    framed_for: Option<(egui::Vec2, Vec2, bool)>,
    /// What F framed last; `None` is the whole document.
    framed_rect: Option<(Vec2, Vec2)>,
    /// UV coordinate under the pointer, for the status bar.
    pub hover_uv: Option<Vec2>,
    /// The pointer was over the work area in the last frame (decides where F applies).
    pub hovered: bool,
    mesh_uvs: EguiTexture,
    pub mesh_uv: MeshUvCache,
    pub gestures: Gestures,
    /// What draws the strands: the GPU texture, or the CPU preview with `--cpu-preview`.
    strands: Box<dyn StrandLayer>,
    stats: LayerStats,
    /// Entry a dragged preset would land on.
    drop_target: Option<NodeRef>,
}

impl UvEditor {
    /// `renderer` lends its device and queue to the strand renderer; with `cpu_preview`
    /// the strands are drawn as lines on the CPU instead.
    pub fn new(
        render_state: &egui_wgpu::RenderState,
        renderer: &ViewportRenderer,
        cpu_preview: bool,
    ) -> Self {
        let strands: Box<dyn StrandLayer> = if cpu_preview {
            Box::new(LinePreview::default())
        } else {
            Box::new(gpu_layer::GpuStrandLayer::new(
                render_state,
                renderer.device(),
                renderer.queue(),
            ))
        };
        Self {
            view: CanvasView::default(),
            auto_frame: true,
            framed_for: None,
            framed_rect: None,
            hover_uv: None,
            hovered: false,
            mesh_uvs: EguiTexture::new(render_state),
            mesh_uv: MeshUvCache::default(),
            gestures: Gestures::default(),
            strands,
            stats: LayerStats::default(),
            drop_target: None,
        }
    }

    /// Frames the whole document (new project, changed ratio).
    pub fn frame_all(&mut self) {
        self.auto_frame = true;
        self.framed_for = None;
        self.framed_rect = None;
    }

    /// Hotkey F (`UV-2`): frames the selection, without one the whole document.
    pub fn frame_selection(&mut self, session: &Session) {
        self.frame_all();
        let project = session.material();
        let mut bounds = fhs_core::geom::Aabb::EMPTY;
        if let Some(kind) = session.sel.kind {
            for id in &session.sel.ids {
                if let Some(aabb) = pick::node_aabb(project, &NodeRef::new(kind, id.clone())) {
                    bounds = bounds.union(aabb);
                }
            }
        }
        if bounds.is_empty() {
            // Modifiers have no place of their own: frame their card.
            if let Some(card) = session.prim_card().and_then(|id| project.card(&id)) {
                bounds = card.frame().aabb();
            }
        }
        if !bounds.is_empty() {
            let m = FRAME_MARGIN;
            self.framed_rect = Some((
                Vec2::new((bounds.x0 - m) as f32, (bounds.y0 - m) as f32),
                Vec2::new((bounds.x1 + m) as f32, (bounds.y1 + m) as f32),
            ));
        }
    }

    pub fn show(&mut self, ui: &mut egui::Ui, rect: egui::Rect, area: WorkArea<'_>) {
        let WorkArea {
            session,
            quality,
            channel,
            ui_hidden,
            show_mesh_uvs,
            label,
            mesh_uv,
            strand_settings,
            background,
            mesh_uv_opacity,
            hidden_slots,
            scene,
            renderer,
        } = area;
        let response = ui.allocate_rect(rect, Sense::click_and_drag());
        let size = Vec2::new(rect.width(), rect.height());
        let [doc_w, doc_h] = session.material().size();
        let doc_size = Vec2::new(doc_w as f32, doc_h as f32);

        if self
            .framed_for
            .is_some_and(|(_, framed_doc, _)| framed_doc != doc_size)
        {
            // The ratio or orientation changed: show the new document.
            self.frame_all();
        }
        let frame_key = (rect.size(), doc_size, ui_hidden);
        if self.auto_frame && self.framed_for != Some(frame_key) {
            let margins = if ui_hidden {
                Margins::BARE
            } else {
                Margins::WITH_UI
            };
            let (min, max) = self.framed_rect.unwrap_or((Vec2::ZERO, doc_size));
            self.view.frame(min, max, size, margins);
            self.framed_for = Some(frame_key);
        }

        let local = |pos: egui::Pos2| Vec2::new(pos.x - rect.min.x, pos.y - rect.min.y);
        if response.dragged_by(PointerButton::Middle) {
            let delta = response.drag_delta();
            if delta != egui::Vec2::ZERO {
                self.view.pan(Vec2::new(delta.x, delta.y));
                self.auto_frame = false;
            }
        }
        if let Some(pos) = response.hover_pos() {
            for (steps, _) in wheel_steps(ui) {
                self.view.zoom_at(local(pos), steps);
                self.auto_frame = false;
            }
        }
        self.hovered = response.contains_pointer();
        self.hover_uv = response
            .hover_pos()
            .map(|pos| self.view.screen_to_doc(local(pos)) / doc_size);

        drive_gestures(
            &mut self.gestures,
            &self.view,
            ui,
            rect,
            &response,
            session,
            mesh_uv,
        );
        self.drop_target = preset_drop(&self.view, &response, rect, session);

        // ---------------------------------------------------------------- painting
        let painter = ui.painter_at(rect);
        let to_screen = |point: Vec2| {
            let s = self.view.doc_to_screen(point);
            egui::pos2(rect.min.x + s.x, rect.min.y + s.y)
        };
        painter.rect_filled(rect, 0.0, theme::CANVAS);
        let doc_rect = egui::Rect::from_min_max(to_screen(Vec2::ZERO), to_screen(doc_size));
        // The chosen ground only shows where the hair has no background of its own; the
        // channel views (Alpha, Depth, Normal …) keep their look.
        let background = if channel.background().is_none() {
            background
        } else {
            theme::UvBackground::Dark
        };
        painter.rect_filled(doc_rect, 0.0, background.document());
        if session.project().doc.grid {
            paint_grid(&painter, doc_rect, doc_size, background.grid());
        }
        painter.rect_stroke(
            doc_rect,
            0.0,
            Stroke::new(1.5, theme::DOCUMENT_BORDER),
            StrokeKind::Middle,
        );

        let material = session.active_index();
        self.stats = self.strands.paint(
            &painter,
            &mut session.geometry,
            &LayerFrame {
                project: session.editor.project(),
                material,
                revision: session.editor.revision(),
                quality,
                channel,
                view: self.view,
                origin: rect.min,
                rect,
                pixels_per_point: ui.ctx().pixels_per_point(),
                settings: strand_settings,
                card_background: background.card(),
            },
        );

        // At 0 % there is nothing to draw (and nothing to render for it).
        if show_mesh_uvs && mesh_uv_opacity > 0.0 {
            if let Some(scene) = scene {
                let tint = mesh_uv_tint(background.mesh_uv(), mesh_uv_opacity);
                let look = MeshUvLook { tint, hidden_slots };
                self.paint_mesh_uvs(ui, rect, doc_size, scene, renderer, look);
            }
        }

        let to = ToScreen {
            origin: rect.min,
            offset: egui::vec2(self.view.offset.x, self.view.offset.y),
            scale: self.view.scale,
        };
        let texts = tr();
        let overlay = Overlay {
            to: &to,
            gestures: &self.gestures,
            drop_target: self.drop_target.as_ref(),
            mirrored_text: texts.card_mirrored,
        };
        // On the grey grounds every overlay shape gets a dark rim underneath (`DOC-4`):
        // one slot is reserved before the overlays and filled with their rims afterwards.
        let rim_slot = painter.add(Shape::Noop);
        paint::outlines(&painter, session, &overlay);
        if let Some((a, b)) = self.gestures.marquee() {
            paint::marquee(&painter, rect.min, a, b);
        }
        paint::card_labels(&painter, session, &overlay);
        if background.needs_halo() {
            let layer = painter.layer_id();
            let rims: Vec<Shape> = ui.ctx().graphics(|graphics| {
                graphics
                    .get(layer)
                    .map(|list| {
                        list.all_entries()
                            .skip(rim_slot.0 + 1)
                            .map(|entry| paint::halo(&entry.shape))
                            .collect()
                    })
                    .unwrap_or_default()
            });
            painter.set(rim_slot, Shape::Vec(rims));
        }

        let [tex_w, tex_h] = session.material().texture_size(session.project().bake.res);
        painter.text(
            doc_rect.left_bottom() + egui::vec2(2.0, 5.0),
            Align2::LEFT_TOP,
            format!("UV 0–1  ·  {doc_w}:{doc_h}  ·  {tex_w} × {tex_h} px"),
            FontId::proportional(11.5),
            Color32::from_rgb(0x77, 0x77, 0x7d),
        );
        crate::ui::viewport_label(&painter, rect, &label);

        if !ui_hidden {
            self.stats_box(&painter, rect, session, quality);
            tool_bar(ui, rect, session);
        }
    }

    /// Statistics in the lower left corner, as in the mockup.
    fn stats_box(
        &self,
        painter: &egui::Painter,
        rect: egui::Rect,
        session: &Session,
        quality: Quality,
    ) {
        let texts = tr();
        let project = session.material();
        let draw = self.stats.draw;
        let quality_name = match quality {
            Quality::Preview => texts.quality_preview,
            Quality::Work => texts.quality_work,
            Quality::Render => texts.quality_render,
        };
        let mut lines = vec![
            // Of the material ID the work area shows.
            format!(
                "{} Cards · {} Strands",
                project.cards.len(),
                project.strand_count()
            ),
            format!(
                "{} Splines · {} {}",
                format_count(draw.splines as u64),
                format_count(draw.segments as u64),
                texts.stats_segments
            ),
            quality_name.to_owned(),
        ];
        if self.stats.thinning > 1 {
            lines[2] = format!(
                "{quality_name} · {}",
                texts.stats_thinned(self.stats.thinning)
            );
        }
        let font = FontId::proportional(11.5);
        let galleys: Vec<_> = lines
            .into_iter()
            .map(|line| painter.layout_no_wrap(line, font.clone(), Color32::from_gray(0xc9)))
            .collect();
        let width = galleys.iter().map(|g| g.size().x).fold(0.0, f32::max);
        let line_height = 17.0;
        let size = egui::vec2(width + 20.0, galleys.len() as f32 * line_height + 12.0);
        let min = egui::pos2(rect.left() + 10.0, rect.bottom() - 30.0 - size.y);
        painter.rect_filled(
            egui::Rect::from_min_size(min, size),
            5.0,
            Color32::from_rgba_unmultiplied(0x15, 0x15, 0x17, 0xdd),
        );
        for (i, galley) in galleys.into_iter().enumerate() {
            painter.galley(
                min + egui::vec2(10.0, 6.0 + i as f32 * line_height),
                galley,
                Color32::WHITE,
            );
        }
    }

    /// Lays the UVs of the selected meshes over the document. The edges come from the GPU
    /// (`fhs_render::render::uv_space`), rendered into a texture of the size of the work
    /// area with the same view transform. `tint` carries colour and opacity.
    fn paint_mesh_uvs(
        &mut self,
        ui: &egui::Ui,
        rect: egui::Rect,
        doc_size: Vec2,
        scene: &mut SceneView,
        renderer: &mut ViewportRenderer,
        look: MeshUvLook<'_>,
    ) {
        let MeshUvLook { tint, hidden_slots } = look;
        let painter = ui.painter_at(rect);
        if !scene.is_ready() || scene.selection.is_empty() {
            return;
        }
        let pixels_per_point = ui.ctx().pixels_per_point();
        let pixels = [
            (rect.width() * pixels_per_point).round() as u32,
            (rect.height() * pixels_per_point).round() as u32,
        ];
        let overlay = UvOverlay {
            // UV 0–1 spans the whole document: one UV unit is the document size on screen.
            transform: UvOverlay::clip_transform(
                self.view.offset,
                doc_size * self.view.scale,
                Vec2::new(rect.width(), rect.height()),
            ),
            color: tint.line,
        };
        // Only the slots that show the active material ID (`MAT-4`, A3).
        let shown = |mesh: MeshId, material: MaterialId| !hidden_slots.contains(&(mesh, material));
        if renderer
            .render_uv_overlay(scene, &overlay, pixels, Some(&shown))
            .is_some()
        {
            if let Some(texture) = self.mesh_uvs.sync(renderer.uv_output()) {
                painter.image(
                    texture,
                    rect,
                    egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                    tint.texture,
                );
            }
        }
        // The edges are computed in the background on first use; show them when ready.
        if scene.analysis_pending() {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(16));
        }
    }
}

/// Alpha of the mesh UV lines at 100 % opacity: a little of the hair shows through.
const MESH_UV_LINE_ALPHA: u8 = 235;

/// Colour and opacity of the mesh UV overlay (`DOC-5`).
#[derive(Clone, Copy, Debug, PartialEq)]
struct MeshUvTint {
    /// What the GPU draws the lines with (not premultiplied).
    line: [u8; 4],
    /// What the finished overlay is multiplied with when it is laid over the document.
    texture: Color32,
}

/// The overlay texture is premultiplied in gamma space, so the opacity has to scale all
/// four channels: a tint that only lowered alpha would leave the lines as bright as before
/// and turn them into a glow.
fn mesh_uv_tint(color: Color32, opacity: f32) -> MeshUvTint {
    let [r, g, b, _] = color.to_array();
    let level = (opacity.clamp(0.0, 1.0) * 255.0).round() as u8;
    MeshUvTint {
        line: [r, g, b, MESH_UV_LINE_ALPHA],
        texture: Color32::from_rgba_premultiplied(level, level, level, level),
    }
}

/// Feeds the pointer of this frame into the gesture state machine. A function of its own,
/// without the GPU parts of the work area, so that tests can run it without a window.
fn drive_gestures(
    gestures: &mut Gestures,
    view: &CanvasView,
    ui: &egui::Ui,
    rect: egui::Rect,
    response: &egui::Response,
    session: &mut Session,
    mesh_uv: &MeshUvData,
) {
    let (modifiers, pressed, down, released, position) = ui.input(|i| {
        (
            i.modifiers,
            i.pointer.primary_pressed(),
            i.pointer.primary_down(),
            i.pointer.primary_released(),
            i.pointer.latest_pos(),
        )
    });
    let env = Env {
        scale: f64::from(view.scale),
        uv_points: &mesh_uv.snap_points,
    };
    let pointer = position.map(|pos| {
        let screen = Vec2::new(pos.x - rect.min.x, pos.y - rect.min.y);
        let doc = view.screen_to_doc(screen);
        Pointer {
            screen: [f64::from(screen.x), f64::from(screen.y)],
            doc: [f64::from(doc.x), f64::from(doc.y)],
            ctrl: modifiers.command || modifiers.ctrl,
            shift: modifiers.shift,
            alt: modifiers.alt,
        }
    });
    let Some(pointer) = pointer else {
        if gestures.is_dragging() && !down {
            gestures.pointer_up(session);
        }
        return;
    };
    // The press itself selects (as in the mockup), so it cannot wait for egui to
    // decide between click and drag. Buttons drawn over the work area win the press.
    if pressed && response.is_pointer_button_down_on() {
        gestures.pointer_down(session, &pointer, &env);
    }
    if gestures.is_dragging() {
        gestures.pointer_move(session, &pointer, &env);
        if released || !down {
            gestures.pointer_up(session);
        }
        ui.ctx().request_repaint();
    }
    // Not an alternative to the branch above: the second release of a double click
    // also ends the (empty) drag its press began.
    if response.double_clicked() {
        gestures.double_click(session, &pointer, &env);
    } else if gestures.is_dragging() {
    } else if response.hovered() {
        let icon = match gestures.hover(session, &pointer, &env) {
            Cursor::Default => egui::CursorIcon::Default,
            Cursor::Move => egui::CursorIcon::Move,
            Cursor::Pointer => egui::CursorIcon::PointingHand,
            Cursor::Rotate => egui::CursorIcon::Alias,
            Cursor::Scale => egui::CursorIcon::ResizeNwSe,
            Cursor::ResizeHorizontal => egui::CursorIcon::ResizeHorizontal,
            Cursor::ResizeVertical => egui::CursorIcon::ResizeVertical,
        };
        ui.ctx().set_cursor_icon(icon);
    } else {
        gestures.hover_edge = None;
    }
}

/// Presets dragged from the tabs onto the work area (`OBJ-11`): onto the strand under the
/// pointer in strand mode, otherwise onto the card. Returns the entry a preset that is
/// still being dragged would land on, for the highlight.
fn preset_drop(
    view: &CanvasView,
    response: &egui::Response,
    rect: egui::Rect,
    session: &mut Session,
) -> Option<NodeRef> {
    let target_at = |pos: egui::Pos2, session: &Session| {
        let doc = view.screen_to_doc(Vec2::new(pos.x - rect.min.x, pos.y - rect.min.y));
        pick::drop_target_at(
            session.material(),
            [f64::from(doc.x), f64::from(doc.y)],
            session.mode == Mode::Strand,
        )
    };
    // Not `hover_pos`: nothing counts as hovered while another widget is being dragged.
    let pointer = response.ctx.pointer_latest_pos();
    if let Some(preset) = response.dnd_release_payload::<PresetRef>() {
        match pointer.and_then(|pos| target_at(pos, session)) {
            Some(target) => session.apply_preset(*preset, &target),
            None => session.info(tr().note_drop_preset_on_card),
        }
        return None;
    }
    if response.dnd_hover_payload::<PresetRef>().is_some() {
        return pointer.and_then(|pos| target_at(pos, session));
    }
    None
}

/// Tool and mode buttons top left, snap buttons top right (`UV-4`).
fn tool_bar(ui: &mut egui::Ui, rect: egui::Rect, session: &mut Session) {
    let texts = tr();
    let bar = egui::Rect::from_min_max(
        rect.min + egui::vec2(8.0, 8.0),
        egui::pos2(rect.right() - 8.0, rect.top() + 8.0 + 27.0),
    );
    if bar.width() < 60.0 {
        return;
    }
    let right_width = 118.0;
    // The tool buttons wrap into further rows when the work area is narrow (split view).
    let left = egui::Rect::from_min_max(
        bar.min,
        egui::pos2(
            (bar.right() - right_width).max(bar.left()),
            rect.bottom().min(bar.bottom() + 62.0),
        ),
    );
    ui.scope_builder(
        egui::UiBuilder::new()
            .max_rect(left)
            .layout(Layout::left_to_right(Align::Min).with_main_wrap(true)),
        |ui| {
            ui.set_clip_rect(rect.intersect(ui.clip_rect()));
            ui.spacing_mut().item_spacing = egui::vec2(4.0, 4.0);
            for tool in Tool::ALL {
                let (label, tip) = texts.tool_name(tool);
                if overlay_button(ui, session.tool == tool, label, Some(tool.key()), None)
                    .on_hover_text(tip)
                    .clicked()
                {
                    session.tool = tool;
                }
            }
            ui.add_space(6.0);
            for (mode, key, color) in [
                (Mode::Card, "1", theme::CARD),
                (Mode::Strand, "2", theme::STRAND),
                (Mode::Spline, "3", theme::CUSTOM_SPLINE),
            ] {
                let (label, tip) = texts.mode_name(mode);
                if overlay_button(ui, session.mode == mode, label, Some(key), Some(color))
                    .on_hover_text(tip)
                    .clicked()
                {
                    session.set_mode(mode);
                }
            }
        },
    );
    let right = egui::Rect::from_min_max(egui::pos2(left.right(), bar.top()), bar.max);
    ui.scope_builder(
        egui::UiBuilder::new()
            .max_rect(right)
            .layout(Layout::right_to_left(Align::Min)),
        |ui| {
            ui.set_clip_rect(rect.intersect(ui.clip_rect()));
            ui.spacing_mut().item_spacing.x = 4.0;
            // Right to left: UV, 5°, Border.
            if overlay_button(ui, session.snap_uv, "UV", None, None)
                .on_hover_text(texts.snap_uv_tip)
                .clicked()
            {
                session.snap_uv = !session.snap_uv;
            }
            if overlay_button(ui, session.snap_rot, "5°", None, None)
                .on_hover_text(texts.snap_rot_tip)
                .clicked()
            {
                session.snap_rot = !session.snap_rot;
            }
            // The square stands for the border; it is painted, not a glyph.
            let border = overlay_button(ui, session.snap_border, "    ", None, None)
                .on_hover_text(texts.snap_border_tip);
            let icon = egui::Rect::from_center_size(border.rect.center(), egui::vec2(10.0, 10.0));
            ui.painter().rect_stroke(
                icon,
                0.0,
                Stroke::new(1.6, Color32::WHITE),
                StrokeKind::Middle,
            );
            if border.clicked() {
                session.snap_border = !session.snap_border;
            }
        },
    );
}

/// Grid in 1/8 steps of the document unit; whole units and quarters are brighter.
/// `colors`: whole units, quarters, eighths.
fn paint_grid(painter: &egui::Painter, doc_rect: egui::Rect, doc_size: Vec2, colors: [Color32; 3]) {
    let color = |i: u32| {
        if i.is_multiple_of(GRID_STEPS_PER_UNIT) {
            colors[0]
        } else if i.is_multiple_of(2) {
            colors[1]
        } else {
            colors[2]
        }
    };
    let step = doc_rect.width() / (doc_size.x * GRID_STEPS_PER_UNIT as f32);
    // Lines closer than a few pixels would only fill the document with grey.
    let visible = |i: u32| step >= 4.0 || i.is_multiple_of(GRID_STEPS_PER_UNIT);
    let columns = (doc_size.x * GRID_STEPS_PER_UNIT as f32).round() as u32;
    for i in (1..columns).filter(|i| visible(*i)) {
        let x = doc_rect.left() + i as f32 * step;
        painter.vline(x, doc_rect.y_range(), Stroke::new(1.0, color(i)));
    }
    let rows = (doc_size.y * GRID_STEPS_PER_UNIT as f32).round() as u32;
    for i in (1..rows).filter(|i| visible(*i)) {
        let y = doc_rect.top() + i as f32 * step;
        painter.hline(doc_rect.x_range(), y, Stroke::new(1.0, color(i)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The overlay is premultiplied: the opacity has to reach colour and alpha alike.
    #[test]
    fn the_mesh_uv_opacity_scales_all_four_channels_of_the_overlay() {
        let color = Color32::from_rgb(10, 200, 90);
        let full = mesh_uv_tint(color, 1.0);
        assert_eq!(full.line, [10, 200, 90, MESH_UV_LINE_ALPHA]);
        assert_eq!(full.texture, Color32::WHITE);
        let default = mesh_uv_tint(color, 0.3);
        // The lines themselves are rendered as before; only the finished overlay fades.
        assert_eq!(default.line, full.line);
        assert_eq!(default.texture.to_array(), [77, 77, 77, 77]);
        assert_eq!(mesh_uv_tint(color, 0.0).texture, Color32::TRANSPARENT);
        // Out of range: clamped.
        assert_eq!(mesh_uv_tint(color, 7.0).texture, Color32::WHITE);
        assert_eq!(mesh_uv_tint(color, -1.0).texture, Color32::TRANSPARENT);
    }
    use crate::ui::test_harness::{button, moved, Harness};
    use egui::{pos2, Event};
    use fhs_core::{NodeKind, PresetLibrary, Project};

    const SAMPLE: &str = include_str!("../../../../samples/LongHair_A.fhs.json");

    /// The work area without its GPU parts: one response over the whole screen, the view at
    /// 400 points per document unit with the origin at 20 / 20.
    struct Area {
        harness: Harness,
        gestures: Gestures,
        view: CanvasView,
        session: Session,
    }

    impl Area {
        fn new() -> Self {
            Self {
                harness: Harness::new(900.0, 500.0),
                gestures: Gestures::default(),
                view: CanvasView {
                    offset: Vec2::new(20.0, 20.0),
                    scale: 400.0,
                },
                session: Session::new(
                    Project::from_json_str(SAMPLE).expect("sample"),
                    PresetLibrary::defaults(),
                    None,
                ),
            }
        }

        fn frame(&mut self, events: Vec<Event>) {
            let Self {
                harness,
                gestures,
                view,
                session,
            } = self;
            harness.frame(events, |ui| {
                let rect = egui::Rect::from_min_size(pos2(0.0, 0.0), egui::vec2(900.0, 500.0));
                let response = ui.allocate_rect(rect, Sense::click_and_drag());
                let none = MeshUvData::default();
                drive_gestures(gestures, view, ui, rect, &response, session, &none);
            });
        }

        /// Screen position of a document point.
        fn at(&self, x: f32, y: f32) -> egui::Pos2 {
            pos2(20.0 + x * 400.0, 20.0 + y * 400.0)
        }

        fn click(&mut self, at: egui::Pos2) {
            self.frame(vec![moved(at)]);
            self.frame(vec![button(at, true)]);
            self.frame(vec![button(at, false)]);
        }
    }

    #[test]
    fn egui_pointer_events_drive_selection_and_drags() {
        let mut area = Area::new();
        area.frame(vec![]);
        // A click selects on the press; the release leaves it.
        let on_card = area.at(1.625, 0.3);
        area.frame(vec![moved(on_card)]);
        area.frame(vec![button(on_card, true)]);
        assert_eq!(area.session.sel.ids, vec!["n19".to_owned()]);
        assert!(area.gestures.is_dragging());
        area.frame(vec![button(on_card, false)]);
        assert!(!area.gestures.is_dragging());
        assert_eq!(area.session.editor.undo_len(), 0);

        // Press, move in several frames, release: the card moved, one undo step (`UV-14`).
        area.frame(vec![button(on_card, true)]);
        for step in 1..=5 {
            let at = area.at(1.625 - 0.04 * step as f32, 0.3 + 0.02 * step as f32);
            area.frame(vec![moved(at)]);
        }
        let end = area.at(1.425, 0.4);
        area.frame(vec![button(end, false)]);
        let card = area.session.project().card("n19").unwrap();
        assert!((card.cx - 1.425).abs() < 1e-4 && (card.cy - 0.4).abs() < 1e-4);
        assert_eq!(area.session.editor.undo_len(), 1);
        assert!(!area.gestures.is_dragging());
        area.session.undo();

        // A click on another card replaces the selection.
        let other = area.at(1.875, 0.3);
        area.click(other);
        assert_eq!(area.session.sel.ids, vec!["n25".to_owned()]);

        // A click into empty space deselects.
        let empty = area.at(1.2, 0.9);
        area.click(empty);
        assert_eq!(area.session.sel.kind, None);

        // A marquee from empty space.
        let from = area.at(1.52, -0.02);
        area.frame(vec![moved(from)]);
        area.frame(vec![button(from, true)]);
        let to = area.at(2.02, 0.55);
        area.frame(vec![moved(area.at(1.8, 0.3))]);
        area.frame(vec![moved(to)]);
        assert!(area.gestures.marquee().is_some());
        area.frame(vec![button(to, false)]);
        assert_eq!(
            area.session.sel.ids,
            vec!["n19".to_owned(), "n25".to_owned()]
        );
    }

    #[test]
    fn a_double_click_on_the_curve_inserts_a_point() {
        let mut area = Area::new();
        area.session
            .set_sel(Some(NodeKind::Spline), vec!["n22".to_owned()], false);
        area.frame(vec![]);
        // A place on the curve between the first two points.
        let on_curve = {
            let project = area.session.project();
            let loc = project.materials[0].find_spline("n22").unwrap();
            let card = &project.materials[0].cards[loc.card];
            let q = pick::sample_spline(card, &card.splines[loc.index]).at(0.25);
            let p = card.frame().local_units_to_parent([q.x, q.y]);
            area.at(p[0] as f32, p[1] as f32)
        };
        area.click(on_curve);
        assert_eq!(area.session.project().spline("n22").unwrap().pts.len(), 3);
        area.click(on_curve);
        area.frame(vec![]);
        assert_eq!(
            area.session.project().spline("n22").unwrap().pts.len(),
            4,
            "the second click of a double click inserts"
        );
        assert_eq!(area.session.pts, vec![1]);
        assert_eq!(area.session.editor.undo_len(), 1);
    }

    #[test]
    fn a_preset_chip_is_dragged_onto_a_card_in_the_work_area() {
        let mut harness = Harness::new(900.0, 700.0);
        let view = CanvasView {
            offset: Vec2::new(20.0, 220.0),
            scale: 400.0,
        };
        let mut session = Session::new(
            Project::from_json_str(SAMPLE).expect("sample"),
            PresetLibrary::defaults(),
            None,
        );
        let mut name = String::new();
        // Shared with the frame closure, which stays alive between the checks below.
        let highlighted: std::cell::RefCell<Vec<Option<NodeRef>>> = Default::default();
        let mut frame = |harness: &mut Harness, session: &mut Session, events: Vec<Event>| {
            harness.frame(events, |ui| {
                // The colour presets on top, the work area below.
                let chips = egui::Rect::from_min_size(pos2(0.0, 0.0), egui::vec2(322.0, 200.0));
                ui.scope_builder(egui::UiBuilder::new().max_rect(chips), |ui| {
                    crate::panels::props::preset_chips(ui, session, false, false, &mut name);
                });
                let rect = egui::Rect::from_min_size(pos2(0.0, 200.0), egui::vec2(900.0, 500.0));
                let response = ui.allocate_rect(rect, Sense::click_and_drag());
                let target = preset_drop(&view, &response, rect, session);
                highlighted.borrow_mut().push(target);
            });
        };
        frame(&mut harness, &mut session, vec![]);
        // The chips sit in a row under the heading: "Brown" (the colours the sample already
        // has), then "Blonde".
        let chip = pos2(140.0, 45.0);
        frame(&mut harness, &mut session, vec![moved(chip)]);
        frame(&mut harness, &mut session, vec![button(chip, true)]);
        // Over the card n25 (centre 1.875 / 0.3 in the document); the view offset counts
        // from the top left corner of the work area at 0 / 200.
        let card = pos2(20.0 + 1.875 * 400.0, 200.0 + 220.0 + 0.3 * 400.0);
        for step in 1..=6 {
            let at = chip + (card - chip) * (step as f32 / 6.0);
            frame(&mut harness, &mut session, vec![moved(at)]);
        }
        assert_eq!(
            highlighted.borrow().last(),
            Some(&Some(NodeRef::card("n25"))),
            "the card under the pointer is highlighted"
        );
        let before = session.project().strand("n26").unwrap().col_tip.clone();
        frame(&mut harness, &mut session, vec![button(card, false)]);
        frame(&mut harness, &mut session, vec![]);
        let after = session.project().strand("n26").unwrap().col_tip.clone();
        assert_ne!(after, before, "the colour of the preset arrived");
        assert_eq!(after, "#f1dcae", "Blonde");
        assert_eq!(session.editor.undo_len(), 1);
        assert!(session
            .presets
            .colors
            .iter()
            .any(|p| p.v.col_tip.as_deref() == Some(after.as_str())));
    }
}
