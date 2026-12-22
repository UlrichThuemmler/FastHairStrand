// Layout after MeshInspector, src/ui/material_panel.rs (MIT, same author): a centred
// strip of cards at the lower edge of the viewport that grows upwards in rows. The content
// is FastHairStrand's own: instead of texture slots each card shows the material ID of
// the project its material slot displays.

//! The material window at the bottom of the 3D viewport (spec `MAT-4`, `MAT-5`).
//!
//! It lists the material slots of all meshes that lie under PBR-Hair in the mesh outliner:
//! mesh name, material name and the material ID the slot shows. A material ID is assigned
//! by dragging its bar from the cards outliner onto a card here, or through the menu of the
//! chip; the menu and the small cross release it again. A slot nothing is assigned to says
//! "auto" and shows the material ID the automatic rule gives it (A2: the material IDs in
//! turn, `Project::shown_materials`). A click on a card makes its material ID the
//! active one in the UV editor; cards of the active one have a bright frame.
//!
//! A small arrow at its lower edge folds the window to that arrow and unfolds it again
//! (decided 2026-12-15); the arrow stays where it is. The state is a setting of the program.
//! While the bar of a material ID is dragged, a folded window shows its cards all the same,
//! so that there is something to drop it on.
//!
//! Nothing here changes the project: what the user did comes back as [`SlotAction`]s.

use egui::{pos2, vec2, Align2, Color32, FontId, Rect, Sense, Stroke, StrokeKind};
use fhs_core::Project;
use fhs_render::view::HairSlot;

use crate::i18n::tr;
use crate::panels::cards_outliner::MaterialDrag;
use crate::theme;

const CARD_WIDTH: f32 = 178.0;
const CARD_HEIGHT: f32 = 58.0;
const GAP: f32 = 6.0;
const MARGIN: f32 = 10.0;
/// Room for the label in the lower left corner of the viewport.
const BOTTOM: f32 = 30.0;
/// More rows would cover the hair the window is about; the rest is counted on a last card.
const MAX_ROWS: usize = 3;
/// Height of the row below the cards that holds the arrow.
const FOLD_HEIGHT: f32 = 16.0;
/// Width of the arrow's click area.
const FOLD_WIDTH: f32 = 52.0;

/// What the window shows in one frame.
pub struct MaterialPanelFrame<'a> {
    /// `SceneView::hair_slots`: the slots of the meshes under PBR-Hair.
    pub slots: &'a [HairSlot],
    pub project: &'a Project,
    /// Id of the active material ID.
    pub active: &'a str,
    /// Folded to the arrow at the lower edge (`Settings::material_panel_collapsed`).
    pub collapsed: bool,
}

/// What the user did in the window.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SlotAction {
    /// Assign a material ID (by id) to a slot, or release the slot with `None`.
    Assign {
        mesh: String,
        slot: String,
        material: Option<String>,
    },
    /// Make a material ID the active one of the UV editor.
    Activate(String),
    /// The arrow was clicked: fold (`true`) or unfold the window.
    SetCollapsed(bool),
}

#[derive(Default)]
pub struct MaterialPanel {
    /// Where the strip was drawn last; `None` while it is hidden.
    rect: Option<Rect>,
}

/// How many cards fit into a row and how many rows `count` cards take.
fn grid(width: f32, count: usize) -> (usize, usize) {
    let usable = (width - 2.0 * MARGIN).max(CARD_WIDTH);
    let per_row = (((usable + GAP) / (CARD_WIDTH + GAP)).floor() as usize).clamp(1, count.max(1));
    (per_row, count.div_ceil(per_row))
}

impl MaterialPanel {
    /// Where the strip was drawn last; `None` while it is hidden.
    #[cfg(test)]
    pub fn rect(&self) -> Option<Rect> {
        self.rect
    }

    /// `true` if the point lies on the window: the viewport below does not get the click.
    pub fn contains(&self, point: egui::Pos2) -> bool {
        self.rect.is_some_and(|rect| rect.contains(point))
    }

    pub fn hide(&mut self) {
        self.rect = None;
    }

    /// Draws the cards over the viewport picture. Nothing is drawn without hair slots.
    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        viewport: Rect,
        frame: &MaterialPanelFrame<'_>,
    ) -> Vec<SlotAction> {
        let mut actions = Vec::new();
        self.rect = None;
        if frame.slots.is_empty() || frame.project.materials.is_empty() {
            return actions;
        }
        // Too many slots for the rows: the last card counts the rest.
        let (per_row, wanted_rows) = grid(viewport.width(), frame.slots.len());
        let capacity = per_row * MAX_ROWS;
        let (shown, more) = if wanted_rows > MAX_ROWS {
            (capacity - 1, frame.slots.len() - (capacity - 1))
        } else {
            (frame.slots.len(), 0)
        };
        let count = shown + usize::from(more > 0);
        let rows = count.div_ceil(per_row);
        let strip_height = rows as f32 * CARD_HEIGHT + (rows as f32 - 1.0) * GAP;
        // The cards end above the row of the arrow, which stays where it is when folded.
        let cards_bottom = viewport.max.y - BOTTOM - FOLD_HEIGHT;
        let strip_top = cards_bottom - strip_height;
        let dragging = egui::DragAndDrop::has_payload_of_type::<MaterialDrag>(ui.ctx());
        let fold_rect = Rect::from_min_max(
            pos2(viewport.center().x - FOLD_WIDTH * 0.5, cards_bottom + 2.0),
            pos2(
                viewport.center().x + FOLD_WIDTH * 0.5,
                cards_bottom + FOLD_HEIGHT + 4.0,
            ),
        );
        // Reserved first, so that the backdrop lies under the cards and the arrow.
        let backdrop = ui.painter().add(egui::Shape::Noop);
        if fold_arrow(ui, fold_rect, frame.collapsed) {
            actions.push(SlotAction::SetCollapsed(!frame.collapsed));
        }
        if frame.collapsed && !dragging {
            let strip = fold_rect.expand(3.0);
            ui.painter().set(
                backdrop,
                egui::Shape::rect_filled(strip, 6.0, Color32::from_black_alpha(150)),
            );
            self.rect = Some(strip);
            return actions;
        }
        let place = |index: usize| {
            let (row, col) = (index / per_row, index % per_row);
            // The last row may be shorter and is centred on its own.
            let in_row = if row == rows - 1 {
                count - row * per_row
            } else {
                per_row
            };
            let row_width = in_row as f32 * CARD_WIDTH + (in_row as f32 - 1.0) * GAP;
            let x = viewport.center().x - row_width * 0.5 + col as f32 * (CARD_WIDTH + GAP);
            let y = strip_top + row as f32 * (CARD_HEIGHT + GAP);
            Rect::from_min_size(pos2(x, y), vec2(CARD_WIDTH, CARD_HEIGHT))
        };

        let pointer = ui.input(|i| i.pointer.latest_pos());
        let released = ui.input(|i| i.pointer.any_released());
        let mut bounds = Rect::NOTHING;
        for (index, slot) in frame.slots.iter().take(shown).enumerate() {
            let rect = place(index);
            bounds = bounds.union(rect);
            let over = dragging && pointer.is_some_and(|p| rect.contains(p));
            slot_card(ui, rect, slot, frame, over, &mut actions);
            if over && released {
                if let Some(payload) = egui::DragAndDrop::take_payload::<MaterialDrag>(ui.ctx()) {
                    actions.push(SlotAction::Assign {
                        mesh: slot.mesh_name.clone(),
                        slot: slot.slot_name.clone(),
                        material: Some(payload.0.clone()),
                    });
                }
            }
        }
        if more > 0 {
            let rect = place(shown);
            bounds = bounds.union(rect);
            ui.painter()
                .rect_filled(rect, 5.0, ui.visuals().widgets.inactive.bg_fill);
            ui.painter().text(
                rect.center(),
                Align2::CENTER_CENTER,
                tr().slots_more(more),
                FontId::proportional(12.0),
                theme::TEXT_DIM,
            );
        }
        // The backdrop takes in the row of the arrow.
        let mut strip = bounds.expand(6.0);
        strip.max.y = fold_rect.max.y + 2.0;
        ui.painter().set(
            backdrop,
            egui::Shape::rect_filled(strip, 8.0, Color32::from_black_alpha(150)),
        );
        if dragging {
            // Say where the bar can be dropped.
            ui.painter().text(
                strip.center_top() - vec2(0.0, 6.0),
                Align2::CENTER_BOTTOM,
                tr().slot_drop_hint,
                FontId::proportional(12.0),
                Color32::WHITE,
            );
        }
        self.rect = Some(strip);
        actions
    }
}

/// The arrow that folds and unfolds the window: down while the cards are shown, up while
/// folded. Returns whether it was clicked.
fn fold_arrow(ui: &mut egui::Ui, rect: Rect, collapsed: bool) -> bool {
    let response = ui
        .interact(rect, ui.id().with("material_panel_fold"), Sense::click())
        .on_hover_text(tr().slots_fold_tip);
    if ui.is_rect_visible(rect) {
        let color = if response.hovered() {
            Color32::WHITE
        } else {
            theme::TEXT_DIM
        };
        if response.hovered() {
            ui.painter()
                .rect_filled(rect, 4.0, ui.visuals().widgets.hovered.bg_fill);
        }
        // A flat triangle: its tip shows where the cards go.
        let c = rect.center();
        let (half, height) = (6.0, 3.0);
        let tip = if collapsed { -height } else { height };
        ui.painter().add(egui::Shape::convex_polygon(
            vec![
                c + vec2(-half, -tip),
                c + vec2(half, -tip),
                c + vec2(0.0, tip),
            ],
            color,
            Stroke::NONE,
        ));
    }
    response.clicked()
}

/// Text cut to a width, with an ellipsis.
fn fitted(
    painter: &egui::Painter,
    text: &str,
    font: FontId,
    color: Color32,
    width: f32,
) -> std::sync::Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::simple_singleline(text.to_owned(), font, color);
    job.wrap = egui::text::TextWrapping::truncate_at_width(width.max(0.0));
    painter.layout_job(job)
}

fn slot_card(
    ui: &mut egui::Ui,
    rect: Rect,
    slot: &HairSlot,
    frame: &MaterialPanelFrame<'_>,
    drop_target: bool,
    actions: &mut Vec<SlotAction>,
) {
    let texts = tr();
    let id = ui.id().with(("hair_slot", slot.mesh, slot.material));
    let card = ui
        .interact(rect, id, Sense::click())
        .on_hover_text(texts.slot_card_tip);
    let visuals = ui.visuals().clone();
    let Some(material) = frame.project.materials.get(slot.shown) else {
        return;
    };
    let shows_active = material.id == frame.active;

    // The chip with the material ID and, for an assignment, the cross that releases it.
    let chip_rect = Rect::from_min_max(
        pos2(rect.left() + 8.0, rect.bottom() - 25.0),
        pos2(
            rect.right() - if slot.assigned { 30.0 } else { 8.0 },
            rect.bottom() - 6.0,
        ),
    );
    let chip = ui
        .interact(chip_rect, id.with("chip"), Sense::click())
        .on_hover_text(if slot.assigned {
            texts.slot_chip_tip
        } else {
            texts.slot_automatic_tip
        });
    let release_rect = Rect::from_center_size(
        pos2(rect.right() - 16.0, chip_rect.center().y),
        vec2(18.0, 18.0),
    );
    let release = slot.assigned.then(|| {
        ui.interact(release_rect, id.with("release"), Sense::click())
            .on_hover_text(texts.slot_release_tip)
    });
    let assign = |material: Option<String>| SlotAction::Assign {
        mesh: slot.mesh_name.clone(),
        slot: slot.slot_name.clone(),
        material,
    };
    if release.as_ref().is_some_and(egui::Response::clicked) {
        actions.push(assign(None));
    } else if card.clicked() {
        actions.push(SlotAction::Activate(material.id.clone()));
    }
    egui::Popup::menu(&chip).show(|ui| {
        ui.set_min_width(170.0);
        if ui
            .selectable_label(!slot.assigned, texts.slot_menu_automatic)
            .clicked()
        {
            actions.push(assign(None));
            ui.close();
        }
        ui.separator();
        for candidate in &frame.project.materials {
            let chosen = slot.assigned && candidate.id == material.id;
            if ui.selectable_label(chosen, &candidate.name).clicked() {
                actions.push(assign(Some(candidate.id.clone())));
                ui.close();
            }
        }
    });

    if !ui.is_rect_visible(rect) {
        return;
    }
    let painter = ui.painter().clone();
    let fill = if card.hovered() || drop_target {
        visuals.widgets.hovered.bg_fill
    } else {
        visuals.widgets.inactive.bg_fill
    };
    painter.rect_filled(rect, 5.0, fill);
    let stroke = if drop_target {
        Stroke::new(2.0, Color32::WHITE)
    } else if shows_active {
        Stroke::new(1.5, theme::ACCENT_BRIGHT)
    } else {
        visuals.widgets.inactive.bg_stroke
    };
    painter.rect_stroke(rect, 5.0, stroke, StrokeKind::Inside);

    let width = rect.width() - 16.0;
    let mesh = fitted(
        &painter,
        &slot.mesh_name,
        FontId::proportional(10.5),
        visuals.weak_text_color(),
        width,
    );
    painter.galley(rect.min + vec2(8.0, 5.0), mesh, Color32::WHITE);
    let name = fitted(
        &painter,
        &slot.slot_name,
        FontId::proportional(12.5),
        visuals.strong_text_color(),
        width,
    );
    painter.galley(rect.min + vec2(8.0, 17.0), name, Color32::WHITE);

    // Assigned: a filled chip. Automatic: an outline, the name dimmed and marked.
    let (chip_fill, chip_text) = if slot.assigned {
        (theme::ACCENT, Color32::WHITE)
    } else {
        (theme::INPUT, theme::TEXT_DIM)
    };
    painter.rect_filled(chip_rect, 4.0, chip_fill);
    if chip.hovered() {
        painter.rect_stroke(
            chip_rect,
            4.0,
            Stroke::new(1.0, theme::ACCENT_BRIGHT),
            StrokeKind::Inside,
        );
    }
    let label = if slot.assigned {
        material.name.clone()
    } else {
        texts.slot_automatic(&material.name)
    };
    let label = fitted(
        &painter,
        &label,
        FontId::proportional(11.5),
        chip_text,
        chip_rect.width() - 12.0,
    );
    painter.galley(
        pos2(
            chip_rect.left() + 6.0,
            chip_rect.center().y - label.size().y * 0.5,
        ),
        label,
        chip_text,
    );
    if let Some(release) = release {
        let color = if release.hovered() {
            Color32::WHITE
        } else {
            theme::TEXT_DIM
        };
        let c = release_rect.center();
        let stroke = Stroke::new(1.4, color);
        painter.line_segment([c + vec2(-3.5, -3.5), c + vec2(3.5, 3.5)], stroke);
        painter.line_segment([c + vec2(-3.5, 3.5), c + vec2(3.5, -3.5)], stroke);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::test_harness::{button, moved, Harness};
    use fhs_render::scene::{MaterialId, MeshId};

    #[test]
    fn cards_fill_rows_and_grow_upwards() {
        assert_eq!(grid(1000.0, 3), (3, 1));
        // 1000 wide: (980 + 6) / 184 = five per row.
        assert_eq!(grid(1000.0, 5), (5, 1));
        assert_eq!(grid(1000.0, 6), (5, 2));
        assert_eq!(
            grid(100.0, 4),
            (1, 4),
            "a narrow viewport still shows cards"
        );
        assert_eq!(grid(1000.0, 0), (1, 0));
    }

    fn project() -> Project {
        let mut project = Project::new_empty();
        project.materials[0].name = "Long".into();
        project.materials.push(fhs_core::Material {
            id: "m2".into(),
            name: "Fringe".into(),
            ..Default::default()
        });
        project
    }

    fn slot(index: u32, mesh: &str, name: &str, shown: usize, assigned: bool) -> HairSlot {
        HairSlot {
            mesh: MeshId(index),
            mesh_name: mesh.to_owned(),
            material: MaterialId(index),
            slot_name: name.to_owned(),
            shown,
            shown_id: if shown == 0 { "m1" } else { "m2" }.to_owned(),
            assigned,
        }
    }

    const VIEW: Rect = Rect::from_min_max(pos2(0.0, 0.0), pos2(800.0, 600.0));

    fn run(
        harness: &mut Harness,
        panel: &mut MaterialPanel,
        slots: &[HairSlot],
        events: Vec<egui::Event>,
    ) -> Vec<SlotAction> {
        let project = project();
        let mut actions = Vec::new();
        harness.frame(events, |ui| {
            actions = panel.show(
                ui,
                VIEW,
                &MaterialPanelFrame {
                    slots,
                    project: &project,
                    active: "m1",
                    collapsed: false,
                },
            );
        });
        actions
    }

    fn click(
        harness: &mut Harness,
        panel: &mut MaterialPanel,
        slots: &[HairSlot],
        at: egui::Pos2,
    ) -> Vec<SlotAction> {
        run(harness, panel, slots, vec![moved(at)]);
        run(harness, panel, slots, vec![button(at, true)]);
        let mut actions = run(harness, panel, slots, vec![button(at, false)]);
        actions.extend(run(harness, panel, slots, vec![]));
        actions
    }

    /// The window run without a real window: a bar dropped onto a slot assigns it, the
    /// cross releases it, a click on a card activates its material ID.
    #[test]
    fn a_dropped_bar_assigns_and_the_cross_releases() {
        let mut harness = Harness::new(800.0, 600.0);
        let mut panel = MaterialPanel::default();
        let slots = [
            slot(1, "Hair_Fringe", "M_Hair_Fringe", 0, false),
            slot(2, "Hair_Long", "M_Hair", 1, true),
        ];
        assert!(run(&mut harness, &mut panel, &[], vec![]).is_empty());
        assert!(panel.rect().is_none(), "no hair slots, no window");
        run(&mut harness, &mut panel, &slots, vec![]);
        let strip = panel.rect().expect("the window is shown");
        assert!(strip.bottom() <= VIEW.bottom() - BOTTOM + 6.5);
        assert!((strip.center().x - VIEW.center().x).abs() < 0.5, "centred");

        // Two cards side by side; the first one is 6 points in from the strip.
        let first = pos2(strip.left() + 6.0 + CARD_WIDTH / 2.0, strip.top() + 16.0);
        let second = first + vec2(CARD_WIDTH + GAP, 0.0);

        // A bar of the outliner is dragged here and released over the first card.
        let start = pos2(10.0, 10.0);
        run(&mut harness, &mut panel, &slots, vec![moved(start)]);
        run(&mut harness, &mut panel, &slots, vec![button(start, true)]);
        egui::DragAndDrop::set_payload(&harness.ctx, MaterialDrag("m2".to_owned()));
        run(&mut harness, &mut panel, &slots, vec![moved(first)]);
        let actions = run(&mut harness, &mut panel, &slots, vec![button(first, false)]);
        assert_eq!(
            actions,
            [SlotAction::Assign {
                mesh: "Hair_Fringe".into(),
                slot: "M_Hair_Fringe".into(),
                material: Some("m2".into()),
            }]
        );
        run(&mut harness, &mut panel, &slots, vec![]);

        // The cross of the assigned slot releases it.
        let cross = pos2(
            strip.left() + 6.0 + CARD_WIDTH + GAP + CARD_WIDTH - 16.0,
            strip.top() + 6.0 + CARD_HEIGHT - 15.5,
        );
        let actions = click(&mut harness, &mut panel, &slots, cross);
        assert_eq!(
            actions,
            [SlotAction::Assign {
                mesh: "Hair_Long".into(),
                slot: "M_Hair".into(),
                material: None,
            }]
        );
        // A click on the card itself makes its material ID the active one.
        let actions = click(&mut harness, &mut panel, &slots, second);
        assert_eq!(actions, [SlotAction::Activate("m2".into())]);
    }

    #[test]
    fn many_slots_are_cut_after_three_rows() {
        let mut harness = Harness::new(800.0, 600.0);
        let mut panel = MaterialPanel::default();
        let slots: Vec<HairSlot> = (0..40)
            .map(|i| slot(i, &format!("Hair_{i}"), "M_Hair", 0, false))
            .collect();
        run(&mut harness, &mut panel, &slots, vec![]);
        let strip = panel.rect().expect("shown");
        let rows = MAX_ROWS as f32;
        // The cards, their margin and the row of the arrow below them.
        let height = rows * CARD_HEIGHT + (rows - 1.0) * GAP + 12.0 + FOLD_HEIGHT;
        assert!((strip.height() - height).abs() < 0.5, "{}", strip.height());
    }

    /// The arrow at the lower edge folds the window to itself and unfolds it again; it
    /// stays where it is, and a folded window takes no clicks from the viewport above it.
    #[test]
    fn the_arrow_folds_the_window_to_itself_and_back() {
        let project = project();
        let slots = [
            slot(0, "Hair_Long", "M_Hair", 0, false),
            slot(1, "Hair_Fringe", "M_Fringe", 1, true),
        ];
        let mut harness = Harness::new(800.0, 600.0);
        let mut panel = MaterialPanel::default();
        let mut collapsed = false;
        // One frame in the given state; the answer of the arrow is applied like the
        // application does.
        let mut frame = |panel: &mut MaterialPanel, collapsed: &mut bool, events| {
            let mut actions = Vec::new();
            harness.frame(events, |ui| {
                actions = panel.show(
                    ui,
                    VIEW,
                    &MaterialPanelFrame {
                        slots: &slots,
                        project: &project,
                        active: "m1",
                        collapsed: *collapsed,
                    },
                );
            });
            for action in &actions {
                if let SlotAction::SetCollapsed(value) = action {
                    *collapsed = *value;
                }
            }
            actions
        };
        frame(&mut panel, &mut collapsed, vec![]);
        let open = panel.rect().expect("shown");
        assert!(open.height() > CARD_HEIGHT);
        // The arrow sits in the middle of the row below the cards.
        let arrow = pos2(
            VIEW.center().x,
            VIEW.max.y - BOTTOM - FOLD_HEIGHT * 0.5 + 3.0,
        );
        assert!(open.contains(arrow));
        let card = pos2(
            VIEW.center().x - CARD_WIDTH * 0.5,
            arrow.y - FOLD_HEIGHT - 20.0,
        );
        assert!(panel.contains(card), "a card lies there while open");

        frame(&mut panel, &mut collapsed, vec![moved(arrow)]);
        frame(&mut panel, &mut collapsed, vec![button(arrow, true)]);
        let actions = frame(&mut panel, &mut collapsed, vec![button(arrow, false)]);
        assert_eq!(actions, [SlotAction::SetCollapsed(true)]);
        assert!(collapsed);

        // Folded: only the arrow is left, at the same place.
        let actions = frame(&mut panel, &mut collapsed, vec![]);
        assert!(actions.is_empty());
        let folded = panel.rect().expect("the arrow is still there");
        assert!(
            folded.height() < 30.0 && folded.width() < 70.0,
            "{folded:?}"
        );
        assert!(folded.contains(arrow));
        assert!(!panel.contains(card), "the viewport gets the clicks again");

        frame(&mut panel, &mut collapsed, vec![button(arrow, true)]);
        let actions = frame(&mut panel, &mut collapsed, vec![button(arrow, false)]);
        assert_eq!(actions, [SlotAction::SetCollapsed(false)]);
        frame(&mut panel, &mut collapsed, vec![]);
        assert_eq!(panel.rect(), Some(open));
    }
}
