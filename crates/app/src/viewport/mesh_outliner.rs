// Source: MeshInspector, src/ui/outliner.rs (MIT, same author).
// Adapted for FastHairStrand: rows in the look of the mockup (eye, icon, name, triangle
// count), no search and no sorting; new are the two fixed shading groups and dragging
// meshes between them.

//! Mesh outliner on the left edge of the 3D viewport (spec `LAY-3`, `3D-3`, `3D-4`).
//!
//! Two fixed parents, **PBR-Default** and **PBR-Hair**, with the meshes underneath. A mesh
//! dragged onto the other group gets that shading. Click selects, Ctrl toggles, Shift
//! selects the range from the row clicked last, in the order shown. The eye shows or
//! hides a mesh. The panel collapses to a narrow strip.

use egui::text::{LayoutJob, TextWrapping};
use egui::{Align2, Color32, FontId, PointerButton, Sense, Stroke, StrokeKind};
use fhs_render::scene::{Mesh, MeshId};
use fhs_render::view::{SceneView, ShadingGroup};

use crate::i18n::{format_count, tr};
use crate::theme;

pub const WIDTH: f32 = 200.0;
pub const COLLAPSED_WIDTH: f32 = 24.0;
const ROW_HEIGHT: f32 = 23.0;
const INDENT: f32 = 14.0;

/// Drag payload: the meshes that are being dragged onto a shading group.
struct MeshDrag(Vec<MeshId>);

#[derive(Default)]
pub struct MeshOutliner {
    /// Primary selection the list last scrolled to. When it changes from outside (a click
    /// in the viewport), the new row is brought into view.
    synced_selection: Option<MeshId>,
}

/// What happened in the list; applied after drawing, because drawing reads the scene.
enum Action {
    Click(MeshId, egui::Modifiers),
    ToggleVisible(MeshId),
    Assign(Vec<MeshId>, ShadingGroup),
}

impl MeshOutliner {
    /// Draws the outliner into `rect` (its width is [`WIDTH`] or [`COLLAPSED_WIDTH`]).
    /// Returns the meshes that were dragged into a shading group in this frame: the group
    /// belongs to the project (`3D-3`), so the caller turns it into a command.
    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        rect: egui::Rect,
        collapsed: &mut bool,
        scene: Option<&mut SceneView>,
    ) -> Option<(Vec<MeshId>, ShadingGroup)> {
        ui.painter().rect_filled(rect, 0.0, theme::PANEL);
        ui.painter().vline(
            rect.right() - 0.5,
            rect.y_range(),
            Stroke::new(1.0, theme::LINE),
        );
        let builder = egui::UiBuilder::new()
            .max_rect(rect)
            .layout(egui::Layout::top_down(egui::Align::Min));
        ui.scope_builder(builder, |ui| {
            ui.set_clip_rect(rect.intersect(ui.clip_rect()));
            ui.spacing_mut().item_spacing = egui::vec2(0.0, 0.0);
            if *collapsed {
                collapsed_strip(ui, rect, collapsed);
                None
            } else {
                self.expanded(ui, collapsed, scene)
            }
        })
        .inner
    }

    fn expanded(
        &mut self,
        ui: &mut egui::Ui,
        collapsed: &mut bool,
        scene: Option<&mut SceneView>,
    ) -> Option<(Vec<MeshId>, ShadingGroup)> {
        let texts = tr();
        let header = crate::panels::panel_header(ui, texts.meshes_heading);
        let button = egui::Rect::from_center_size(
            egui::pos2(header.right() - 16.0, header.center().y),
            egui::vec2(22.0, 19.0),
        );
        if ui
            .put(button, egui::Button::new("⏴").small())
            .on_hover_text(texts.meshes_collapse_tip)
            .clicked()
        {
            *collapsed = true;
        }

        let Some(scene_view) = scene else {
            sub_line(ui, texts.meshes_empty);
            return None;
        };
        sub_line(ui, &scene_view.title);
        let scene = scene_view.scene_arc()?;
        let mut assigned = None;

        // Rows in the order shown: group by group, inside a group in scene order.
        let grouped: Vec<(ShadingGroup, Vec<&Mesh>)> = ShadingGroup::ALL
            .into_iter()
            .map(|group| {
                let meshes = scene
                    .meshes
                    .iter()
                    .filter(|mesh| scene_view.shading_group(mesh.id) == group)
                    .collect();
                (group, meshes)
            })
            .collect();
        let order: Vec<MeshId> = grouped
            .iter()
            .flat_map(|(_, meshes)| meshes.iter().map(|mesh| mesh.id))
            .collect();

        let primary = scene_view.selection.primary();
        let scroll_to_selection = primary != self.synced_selection;
        let dragging = egui::DragAndDrop::has_payload_of_type::<MeshDrag>(ui.ctx());
        let pointer = ui.input(|i| i.pointer.interact_pos());
        let released = ui.input(|i| i.pointer.any_released());
        let mut actions = Vec::new();

        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.add_space(3.0);
                for (group, meshes) in &grouped {
                    let top = ui.cursor().top();
                    group_row(ui, *group, meshes.len());
                    for mesh in meshes {
                        let row = mesh_row(ui, scene_view, mesh);
                        if row.eye_clicked {
                            actions.push(Action::ToggleVisible(mesh.id));
                        } else if row.response.clicked() {
                            actions.push(Action::Click(mesh.id, ui.input(|i| i.modifiers)));
                        }
                        if row.response.drag_started_by(PointerButton::Primary) {
                            // Dragging a selected row takes the whole selection along.
                            let ids = if scene_view.selection.contains(mesh.id) {
                                scene_view.selection.iter().collect()
                            } else {
                                vec![mesh.id]
                            };
                            egui::DragAndDrop::set_payload(ui.ctx(), MeshDrag(ids));
                        }
                        if primary == Some(mesh.id) && scroll_to_selection {
                            row.response.scroll_to_me(Some(egui::Align::Center));
                        }
                    }
                    if meshes.is_empty() {
                        empty_row(ui);
                    }
                    ui.add_space(4.0);

                    // The whole group — parent row and children — is the drop target.
                    let area = egui::Rect::from_min_max(
                        egui::pos2(ui.max_rect().left(), top),
                        egui::pos2(ui.max_rect().right(), ui.cursor().top()),
                    );
                    let over = dragging
                        && pointer.is_some_and(|p| area.contains(p) && ui.clip_rect().contains(p));
                    if over {
                        ui.painter().rect_stroke(
                            area.shrink(1.0),
                            3.0,
                            Stroke::new(1.0, Color32::WHITE),
                            StrokeKind::Inside,
                        );
                        if released {
                            if let Some(payload) =
                                egui::DragAndDrop::take_payload::<MeshDrag>(ui.ctx())
                            {
                                actions.push(Action::Assign(payload.0.clone(), *group));
                            }
                        }
                    }
                }
            });

        if dragging {
            drag_label(ui, &scene.meshes, pointer);
        }

        for action in actions {
            match action {
                Action::Click(id, modifiers) => {
                    if modifiers.shift {
                        scene_view
                            .selection
                            .select_range(&order, id, modifiers.command);
                    } else if modifiers.command {
                        scene_view.selection.toggle(id);
                    } else {
                        scene_view.selection.click(id);
                    }
                }
                Action::ToggleVisible(id) => {
                    let hide = !scene_view.is_hidden(id);
                    scene_view.set_mesh_hidden(id, hide);
                }
                Action::Assign(ids, group) => assigned = Some((ids, group)),
            }
        }
        self.synced_selection = scene_view.selection.primary();
        assigned
    }
}

/// The collapsed panel: a button to expand it and the title written top to bottom.
fn collapsed_strip(ui: &mut egui::Ui, rect: egui::Rect, collapsed: &mut bool) {
    let texts = tr();
    let button = egui::Rect::from_center_size(
        egui::pos2(rect.center().x, rect.top() + 14.0),
        egui::vec2(20.0, 19.0),
    );
    if ui
        .put(button, egui::Button::new("⏵").small())
        .on_hover_text(texts.meshes_collapse_tip)
        .clicked()
    {
        *collapsed = false;
    }
    let galley = ui.painter().layout_no_wrap(
        texts.meshes_heading.to_owned(),
        FontId::proportional(11.0),
        theme::TEXT_DIM,
    );
    // Rotated by 90°: the text runs downwards, its top edge pointing right.
    let pos = egui::pos2(rect.center().x + galley.size().y * 0.5, rect.top() + 34.0);
    ui.painter().add(
        egui::epaint::TextShape::new(pos, galley, theme::TEXT_DIM)
            .with_angle(std::f32::consts::FRAC_PI_2),
    );
}

/// Line under the header: the file name, or that nothing is loaded.
fn sub_line(ui: &mut egui::Ui, text: &str) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 22.0), Sense::hover());
    let galley = truncated(ui, text, 11.0, theme::TEXT_DIM, rect.width() - 16.0);
    ui.painter().galley(
        egui::pos2(rect.left() + 8.0, rect.center().y - galley.size().y * 0.5),
        galley,
        theme::TEXT_DIM,
    );
    ui.painter().hline(
        rect.x_range(),
        rect.bottom() - 0.5,
        Stroke::new(1.0, theme::LINE),
    );
}

fn truncated(
    ui: &egui::Ui,
    text: &str,
    size: f32,
    color: Color32,
    max_width: f32,
) -> std::sync::Arc<egui::Galley> {
    let mut job = LayoutJob::simple_singleline(text.to_owned(), FontId::proportional(size), color);
    job.wrap = TextWrapping::truncate_at_width(max_width.max(0.0));
    ui.painter().layout_job(job)
}

/// Parent row of a shading group.
fn group_row(ui: &mut egui::Ui, group: ShadingGroup, count: usize) {
    let texts = tr();
    let (rect, response) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), ROW_HEIGHT), Sense::hover());
    let painter = ui.painter();
    // A small sphere stands for the material; the hair group carries the strand colour.
    let color = match group {
        ShadingGroup::PbrDefault => Color32::from_rgb(0xb8, 0xb8, 0xbc),
        ShadingGroup::PbrHair => theme::STRAND,
    };
    let centre = egui::pos2(rect.left() + 14.0, rect.center().y);
    painter.circle_filled(centre, 4.5, color);
    painter.circle_filled(
        centre + egui::vec2(-1.3, -1.3),
        1.4,
        Color32::from_white_alpha(170),
    );
    painter.text(
        egui::pos2(rect.left() + 26.0, rect.center().y),
        Align2::LEFT_CENTER,
        group.label(),
        FontId::proportional(12.5),
        Color32::WHITE,
    );
    painter.text(
        egui::pos2(rect.right() - 8.0, rect.center().y),
        Align2::RIGHT_CENTER,
        count.to_string(),
        FontId::proportional(11.0),
        theme::TEXT_DIM,
    );
    response.on_hover_text(match group {
        ShadingGroup::PbrDefault => texts.group_default_tip,
        ShadingGroup::PbrHair => texts.group_hair_tip,
    });
}

/// Hint under a group without meshes; also keeps the drop target tall enough to hit.
fn empty_row(ui: &mut egui::Ui) {
    let (rect, _) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), ROW_HEIGHT), Sense::hover());
    ui.painter().text(
        egui::pos2(rect.left() + 26.0 + INDENT, rect.center().y),
        Align2::LEFT_CENTER,
        tr().group_empty,
        FontId::proportional(11.5),
        theme::TEXT_DIM.gamma_multiply(0.7),
    );
}

struct MeshRow {
    response: egui::Response,
    eye_clicked: bool,
}

fn mesh_row(ui: &mut egui::Ui, scene_view: &SceneView, mesh: &Mesh) -> MeshRow {
    let (rect, response) = ui.allocate_exact_size(
        egui::vec2(ui.available_width(), ROW_HEIGHT),
        Sense::click_and_drag(),
    );
    // Declared after the row, so the eye wins the click on its own area.
    let eye_rect = egui::Rect::from_center_size(
        egui::pos2(rect.left() + INDENT + 14.0, rect.center().y),
        egui::vec2(18.0, 16.0),
    );
    let eye = ui
        .interact(eye_rect, response.id.with("eye"), Sense::click())
        .on_hover_text(tr().eye_tip);

    let selected = scene_view.selection.contains(mesh.id);
    let hidden = scene_view.is_hidden(mesh.id);
    let hovered_in_viewport = scene_view.hovered == Some(mesh.id);
    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        if selected {
            painter.rect_filled(rect, 0.0, theme::ACCENT);
        } else if response.hovered() || hovered_in_viewport {
            painter.rect_filled(rect, 0.0, theme::ROW_HOVER);
        }
        let dim = if hidden { 0.4 } else { 1.0 };
        let eye_color = if selected {
            Color32::WHITE
        } else if hidden {
            Color32::from_rgb(0x5a, 0x5a, 0x5f)
        } else if eye.hovered() {
            Color32::WHITE
        } else {
            Color32::from_rgb(0xb8, 0xb8, 0xbc)
        };
        paint_eye(painter, eye_rect.center(), eye_color, !hidden);

        // Mesh icon: a small diamond in the mesh colour.
        let icon = egui::pos2(eye_rect.right() + 9.0, rect.center().y);
        let icon_color = if selected {
            Color32::WHITE
        } else {
            theme::MESH_UV
        };
        painter.add(egui::Shape::convex_polygon(
            vec![
                icon + egui::vec2(0.0, -4.0),
                icon + egui::vec2(4.0, 0.0),
                icon + egui::vec2(0.0, 4.0),
                icon + egui::vec2(-4.0, 0.0),
            ],
            icon_color.gamma_multiply(dim),
            Stroke::NONE,
        ));

        let count = format_count(mesh.tri_count() as u64);
        let count_color = if selected {
            Color32::WHITE
        } else {
            theme::TEXT_DIM
        };
        let count_rect = painter.text(
            egui::pos2(rect.right() - 8.0, rect.center().y),
            Align2::RIGHT_CENTER,
            count,
            FontId::proportional(11.0),
            count_color,
        );
        let name_left = icon.x + 10.0;
        let name_color = if selected {
            Color32::WHITE
        } else {
            theme::TEXT
        };
        let galley = truncated(
            ui,
            &mesh.name,
            12.5,
            name_color.gamma_multiply(dim),
            count_rect.left() - 6.0 - name_left,
        );
        painter.galley(
            egui::pos2(name_left, rect.center().y - galley.size().y * 0.5),
            galley,
            name_color,
        );
    }
    MeshRow {
        response,
        eye_clicked: eye.clicked(),
    }
}

/// Eye pictogram: an almond outline with a pupil; struck through when hidden.
fn paint_eye(painter: &egui::Painter, centre: egui::Pos2, color: Color32, open: bool) {
    let stroke = Stroke::new(1.2, color);
    let (half_width, half_height) = (6.5, 3.8);
    let lid = |sign: f32| {
        egui::epaint::QuadraticBezierShape::from_points_stroke(
            [
                centre + egui::vec2(-half_width, 0.0),
                centre + egui::vec2(0.0, sign * half_height * 2.0),
                centre + egui::vec2(half_width, 0.0),
            ],
            false,
            Color32::TRANSPARENT,
            stroke,
        )
    };
    painter.add(lid(-1.0));
    painter.add(lid(1.0));
    if open {
        painter.circle_filled(centre, 1.9, color);
    } else {
        painter.line_segment(
            [
                centre + egui::vec2(-5.0, 4.5),
                centre + egui::vec2(5.0, -4.5),
            ],
            stroke,
        );
    }
}

/// Small label at the pointer while meshes are dragged: the first name and how many more.
fn drag_label(ui: &egui::Ui, meshes: &[Mesh], pointer: Option<egui::Pos2>) {
    let (Some(payload), Some(pointer)) =
        (egui::DragAndDrop::payload::<MeshDrag>(ui.ctx()), pointer)
    else {
        return;
    };
    let Some(first) = payload
        .0
        .first()
        .and_then(|id| meshes.iter().find(|mesh| mesh.id == *id))
    else {
        return;
    };
    let text = if payload.0.len() > 1 {
        format!("{}  +{}", first.name, payload.0.len() - 1)
    } else {
        first.name.clone()
    };
    let painter = ui.ctx().layer_painter(egui::LayerId::new(
        egui::Order::Tooltip,
        egui::Id::new("mesh_drag_label"),
    ));
    let galley = painter.layout_no_wrap(text, FontId::proportional(12.0), Color32::WHITE);
    let rect = egui::Rect::from_min_size(
        pointer + egui::vec2(12.0, 10.0),
        galley.size() + egui::vec2(12.0, 6.0),
    );
    painter.rect_filled(rect, 3.0, theme::ACCENT);
    painter.galley(rect.min + egui::vec2(6.0, 3.0), galley, Color32::WHITE);
    ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
}
