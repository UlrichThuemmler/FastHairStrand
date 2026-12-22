// Source: MeshInspector, src/app.rs, function `viewport` (MIT, same author).
// Adapted for FastHairStrand: one scene instead of tabs, no plugin tools and no
// statistics overlay; the renderer output is registered with egui through `EguiTexture`.
// The material bar at the lower edge is FastHairStrand's own (`material_panel`).

//! The 3D viewport (spec section 9) and, in `mesh_outliner`, the mesh outliner that sits
//! on its left edge.
//!
//! The hair controls (spec `3D-6`: Scatter, Specular, Roughness, Tangent, Backlit, Unlit)
//! sit in the top left corner of this viewport, like the tool bar of the UV space
//! (`hair_bar`). The material window (spec `MAT-4`: the material slots of the hair meshes
//! and the material ID each shows) sits at its lower edge (`material_panel`).
//!
//! Anti-aliasing (spec `3D-9`): the renderer refines a picture that did not change with
//! every further call of `render`. This module keeps calling it, one frame after the other,
//! until the picture has its samples, and then stops asking for frames: an idle window
//! stays idle.

pub mod hair_bar;
pub mod input;
pub mod material_panel;
pub mod mesh_outliner;

use egui::{Align2, Color32, FontId, Sense};
use fhs_render::render::ViewportRenderer;
use fhs_render::view::{FrameWhat, LoadState, SceneView};

use self::hair_bar::{HairBar, HairBarFrame};
use self::material_panel::{MaterialPanel, MaterialPanelFrame, SlotAction};
use crate::egui_bridge::EguiTexture;
use crate::i18n::tr;
use crate::theme;

/// What the viewport needs from the application for one frame.
pub struct Frame3d<'a> {
    pub scene: Option<&'a mut SceneView>,
    /// File name of an import that is running and will replace the scene.
    pub incoming: Option<&'a str>,
    pub renderer: &'a mut ViewportRenderer,
    /// False without focus, minimised or while the window is moved: then the last image is
    /// shown instead of rendering a new one.
    pub render_allowed: bool,
    /// The picture is out of date for a reason the viewport cannot see (new hair maps,
    /// other hair parameters): render even without focus.
    pub force_render: bool,
    /// The standing picture may be refined (`3D-9`), also without focus: false while the
    /// window is moved or minimised.
    pub refine_allowed: bool,
    /// The picture is about to change without a mouse button being down (the live maps are
    /// being rendered anew): no refinement until that is over.
    pub changing: bool,
    /// The hair controls; `None` hides them (Tab).
    pub hair: Option<HairBarFrame<'a>>,
    /// The material window; `None` hides it (Tab).
    pub materials: Option<MaterialPanelFrame<'a>>,
    /// Text in the lower left corner.
    pub label: String,
}

/// How long a picture has to stand before it is refined (`3D-9`). Long enough that turning
/// the wheel, key repeats and the cycles of the live maps do not start a refinement that the
/// next change throws away: a picture that gets smoother for a few frames and grainy again
/// flickers more than one that stays grainy.
const REFINE_DELAY: f64 = 0.12;

pub struct Viewport3d {
    texture: EguiTexture,
    /// The pointer was over the viewport in the last frame (decides where F applies).
    pub hovered: bool,
    /// Width / height of the viewport in the last frame, for framing with F.
    pub aspect: f32,
    hair_bar: HairBar,
    material_panel: MaterialPanel,
    /// When the picture on screen was drawn anew for the last time (time of egui): the
    /// refinement waits [`REFINE_DELAY`] from there, and the log line counts from there.
    drawn_at: Option<f64>,
    /// The framing this viewport gave a loaded scene by itself, while nobody has moved the
    /// camera since (`3D-10`): if the viewport changes its shape, the scene is framed again.
    auto_frame: Option<AutoFrame>,
}

/// See [`Viewport3d::auto_frame`].
#[derive(Clone, Copy, Debug, PartialEq)]
struct AutoFrame {
    /// Width / height the scene was framed for.
    aspect: f32,
    /// The camera right after framing; any other camera means somebody moved it.
    camera: [f32; 6],
    /// Factor on the framed distance (`--camera=`, otherwise 1).
    zoom: f32,
}

/// What tells two cameras apart.
fn camera_key(camera: &fhs_render::render::camera::OrbitCamera) -> [f32; 6] {
    [
        camera.target.x,
        camera.target.y,
        camera.target.z,
        camera.yaw,
        camera.pitch,
        camera.distance,
    ]
}

impl Viewport3d {
    pub fn new(render_state: &egui_wgpu::RenderState) -> Self {
        Self {
            texture: EguiTexture::new(render_state),
            hovered: false,
            aspect: 1.0,
            hair_bar: HairBar::default(),
            material_panel: MaterialPanel::default(),
            drawn_at: None,
            auto_frame: None,
        }
    }

    /// Frames the visible meshes for this viewport (`3D-10`) and remembers that it did:
    /// until somebody moves the camera, a change of the viewport's shape frames them again.
    /// A scene is loaded before the layout around the viewport has settled, and in the split
    /// view the width decides how close the camera can stand.
    fn frame_by_itself(&mut self, scene: &mut SceneView, zoom: f32) {
        scene.frame(FrameWhat::Visible, self.aspect);
        scene.camera.scale_distance(zoom);
        self.auto_frame = Some(AutoFrame {
            aspect: self.aspect,
            camera: camera_key(&scene.camera),
            zoom,
        });
    }

    /// `--camera=<yaw>,<pitch>,<zoom>`: the direction in degrees and a factor on the distance
    /// that frames the scene from there.
    pub fn start_camera(&mut self, scene: &mut SceneView, yaw: f32, pitch: f32, zoom: f32) {
        scene.camera.yaw = yaw.to_radians();
        scene.camera.pitch = pitch.to_radians();
        self.frame_by_itself(scene, zoom);
    }

    /// Rectangle of the hair controls as drawn last, for overlays that should keep clear
    /// of them.
    pub fn hair_bar_rect(&self) -> Option<egui::Rect> {
        self.hair_bar.rect()
    }

    /// Returns what the user did in the material window in this frame. The hair controls
    /// work on the values the frame lends them.
    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        rect: egui::Rect,
        frame: Frame3d<'_>,
    ) -> Vec<SlotAction> {
        let response = ui.allocate_rect(rect, Sense::click_and_drag());
        self.hovered = response.contains_pointer();
        self.aspect = rect.width() / rect.height().max(1.0);
        let painter = ui.painter_at(rect);
        paint_background(&painter, rect);
        let pixels_per_point = ui.ctx().pixels_per_point();
        let texts = tr();
        let mut scene_ready = false;

        match frame.scene {
            Some(scene) => {
                let mut cursor = None;
                if frame.render_allowed {
                    let input = input::handle(ui, &response, scene, rect.height());
                    if input.clicked {
                        if ui.input(|i| i.modifiers.command) {
                            // Ctrl+click toggles; a click into empty space changes nothing.
                            if let Some(id) = scene.hovered {
                                scene.selection.toggle(id);
                            }
                        } else {
                            // A click takes the hovered mesh; into empty space = none.
                            scene.selection.set(scene.hovered);
                        }
                    }
                    // Under the material window nothing of the scene is hovered.
                    let over_scene = input
                        .hover_pos
                        .filter(|pos| !self.material_panel.contains(*pos));
                    cursor = over_scene.map(|pos| {
                        let local = (pos - rect.min) * pixels_per_point;
                        [local.x.max(0.0) as u32, local.y.max(0.0) as u32]
                    });
                }

                // A scene that has not been drawn yet was framed by the import without
                // knowing this viewport; in the split view it is often taller than wide.
                // Framed with the rule of the key F (`3D-10`): the meshes fill the viewport.
                // Framed again when the viewport changes its shape, as long as the camera is
                // still the one this framing set.
                let mut reframed = false;
                if scene.is_ready() {
                    if scene.gpu.is_none() {
                        self.frame_by_itself(scene, 1.0);
                    } else if let Some(auto) = self.auto_frame {
                        if camera_key(&scene.camera) != auto.camera {
                            self.auto_frame = None;
                        } else if (self.aspect - auto.aspect).abs() > 0.002 * auto.aspect {
                            self.frame_by_itself(scene, auto.zoom);
                            reframed = true;
                        }
                    }
                }
                match &scene.state {
                    LoadState::Ready(_) => {
                        scene_ready = true;
                        // Fresh content always gets a first image, even without focus —
                        // otherwise the viewport stays empty after a drop from another
                        // window. The same while textures or the environment lighting
                        // still arrive.
                        let first_frame = scene.gpu.is_none()
                            || scene.textures_pending()
                            || frame.renderer.work_pending();
                        // A picture that stands gets its samples, with or without focus;
                        // not while more changes are to be expected.
                        let now = ui.input(|i| i.time);
                        let busy = ui.input(|i| i.pointer.any_down()) || frame.changing;
                        let wait = self
                            .drawn_at
                            .map_or(0.0, |drawn| REFINE_DELAY - (now - drawn))
                            .max(0.0);
                        let hold = !frame.refine_allowed || busy || wait > 0.0;
                        frame.renderer.hold_refinement(hold);
                        let refine = !hold && frame.renderer.refining();
                        if frame.render_allowed
                            || first_frame
                            || frame.force_render
                            || refine
                            || reframed
                        {
                            let size = [
                                (rect.width() * pixels_per_point).round() as u32,
                                (rect.height() * pixels_per_point).round() as u32,
                            ];
                            let before = frame.renderer.render_stats();
                            frame.renderer.render(scene, size, cursor);
                            let after = frame.renderer.render_stats();
                            self.keep_refining(
                                ui,
                                frame.renderer,
                                after.frames != before.frames,
                                after.samples != before.samples,
                            );
                        }
                        // Held back only by the delay: one wake-up when it is over. A mouse
                        // button or the live maps bring their own frames.
                        if frame.refine_allowed && !busy && frame.renderer.refining() {
                            let left = self
                                .drawn_at
                                .map_or(0.0, |drawn| REFINE_DELAY - (now - drawn));
                            if left > 0.0 {
                                ui.ctx()
                                    .request_repaint_after(std::time::Duration::from_secs_f64(
                                        left + 0.005,
                                    ));
                            }
                        }
                        if let Some(texture) = self.texture.sync(frame.renderer.output()) {
                            painter.image(
                                texture,
                                rect,
                                egui::Rect::from_min_max(
                                    egui::pos2(0.0, 0.0),
                                    egui::pos2(1.0, 1.0),
                                ),
                                Color32::WHITE,
                            );
                        }
                    }
                    LoadState::Loading(_) => {
                        loading(ui, &painter, rect.center(), &scene.title);
                    }
                    LoadState::Failed(error) => {
                        painter.text(
                            rect.center(),
                            Align2::CENTER_CENTER,
                            format!("⚠ {error}"),
                            FontId::proportional(15.0),
                            ui.visuals().warn_fg_color,
                        );
                    }
                }
            }
            None => {
                if frame.incoming.is_none() {
                    painter.text(
                        rect.center(),
                        Align2::CENTER_CENTER,
                        texts.viewport_empty_hint,
                        FontId::proportional(16.0),
                        theme::TEXT_DIM,
                    );
                }
            }
        }

        // The new file loads while the old scene stays visible; say so.
        if let Some(name) = frame.incoming {
            loading(
                ui,
                &painter,
                rect.center_top() + egui::vec2(0.0, 44.0),
                name,
            );
        }
        crate::ui::viewport_label(&painter, rect, &frame.label);

        // Last, so that the controls lie on top of the viewport and take the pointer.
        let slots = match &frame.materials {
            Some(materials) if scene_ready => self.material_panel.show(ui, rect, materials),
            _ => {
                self.material_panel.hide();
                Vec::new()
            }
        };
        match frame.hair {
            Some(hair) if scene_ready => {
                self.hair_bar.show(ui, rect, hair);
            }
            _ => self.hair_bar.hide(),
        }
        slots
    }
}

impl Viewport3d {
    /// After a call of `render`: asks for the next frame while the picture gets samples
    /// (`3D-9`), and writes one log line when it has them all. `drawn` says that the call
    /// drew the picture anew, `sampled` that it added samples to it.
    fn keep_refining(
        &mut self,
        ui: &egui::Ui,
        renderer: &ViewportRenderer,
        drawn: bool,
        sampled: bool,
    ) {
        let now = ui.input(|i| i.time);
        if drawn {
            self.drawn_at = Some(now);
        }
        if renderer.refining() {
            // Only a call that added samples asks for the next one: whatever keeps the
            // renderer from refining must not turn into a frame per monitor interval.
            if sampled {
                ui.ctx().request_repaint();
            }
        } else if sampled {
            let (samples, wanted) = renderer.refine_progress();
            if samples == wanted {
                log::info!(
                    "3D-Bild verfeinert: {samples} Bilder, {:.0} ms nach der letzten Änderung, \
                     {:.1} MB Zwischenbilder",
                    self.drawn_at.map_or(0.0, |drawn| (now - drawn) * 1000.0),
                    renderer.refine_memory() as f64 / (1024.0 * 1024.0)
                );
            }
        }
    }
}

/// Spinner with "Loading <file>…" underneath, centred on `center`.
fn loading(ui: &egui::Ui, painter: &egui::Painter, center: egui::Pos2, name: &str) {
    let text = tr().loading_file(name);
    let galley = painter.layout_no_wrap(text, FontId::proportional(14.0), Color32::WHITE);
    let size = egui::vec2(galley.size().x.max(24.0) + 24.0, galley.size().y + 44.0);
    let rect = egui::Rect::from_center_size(center, size);
    painter.rect_filled(rect, 6.0, Color32::from_black_alpha(150));
    egui::Spinner::new().paint_at(
        ui,
        egui::Rect::from_center_size(
            egui::pos2(center.x, rect.top() + 18.0),
            egui::vec2(18.0, 18.0),
        ),
    );
    painter.galley(
        egui::pos2(
            center.x - galley.size().x * 0.5,
            rect.bottom() - galley.size().y - 8.0,
        ),
        galley,
        Color32::WHITE,
    );
}

/// Gradient from top to bottom under the rendered image, whose background is transparent.
fn paint_background(painter: &egui::Painter, rect: egui::Rect) {
    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(rect.left_top(), theme::VIEWPORT_TOP);
    mesh.colored_vertex(rect.right_top(), theme::VIEWPORT_TOP);
    mesh.colored_vertex(rect.right_bottom(), theme::VIEWPORT_BOTTOM);
    mesh.colored_vertex(rect.left_bottom(), theme::VIEWPORT_BOTTOM);
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    painter.add(egui::Shape::mesh(mesh));
}
