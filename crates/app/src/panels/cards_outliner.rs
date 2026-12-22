//! Left panel: the cards outliner (spec `OBJ-1`, `OBJ-2`, `MAT-1` to `MAT-3`).
//!
//! The top level are the material IDs: each one is a **bar across the whole width** (a
//! section head with its name, its layout and a gear on the right), not an indented tree
//! level. The bar of the active material ID, the one the UV editor shows, is highlighted. A
//! click on a bar makes it the active one, a double click renames it, the gear opens its
//! layout (ratio, orientation) and the actions duplicate, move and delete. A bar can be
//! dragged onto another bar to reorder, and onto a material slot in the material window of
//! the 3D viewport to assign it (`MAT-5`).
//!
//! Below a bar lies the tree Card → Strands and Card → CustomSpline → Strands, with the
//! modifiers under every strand, indented exactly as without material IDs. Each row has an
//! eye; strands that sit in a card have a lock (`OBJ-5`).
//! Click selects, Ctrl toggles, Shift selects the range from the row clicked last (rows of
//! the same kind, in the order shown). A double click renames. Strand rows can be dragged
//! onto a card, a custom spline or next to another strand (`OBJ-9`); card rows onto a bar
//! or another card row, which moves them into that material ID or to that place
//! (`MAT-2`); presets can be dropped onto rows (`OBJ-11`).
//!
//! Drawing reads the project, so everything a click does is collected as an [`Action`] and
//! applied afterwards.

use egui::text::{LayoutJob, TextWrapping};
use egui::{
    Align, Align2, Color32, FontId, Layout, PointerButton, Sense, Stroke, StrokeKind, UiBuilder,
};
use fhs_core::{ModifierType, NodeKind, NodeRef, Orient};
use serde_json::Value;

use crate::editor::paint::root_arrow;
use crate::i18n::tr;
use crate::session::{PresetRef, Session};
use crate::theme;
use crate::ui::widgets::{field, read_only, segmented, Segment};

const ROW_HEIGHT: f32 = 23.0;
const INDENT: f32 = 14.0;
const ACTIVE_ROW: Color32 = Color32::from_rgb(0x1d, 0x2a, 0x31);
const CARD_ICON: Color32 = Color32::from_rgb(0x58, 0xb9, 0xee);
const MODIFIER_ICON: Color32 = Color32::from_rgb(0xb7, 0x9b, 0xff);
const LOCK_ON: Color32 = Color32::from_rgb(0xe7, 0xb4, 0x3a);
const LOCK_OFF: Color32 = Color32::from_rgb(0x55, 0x55, 0x5a);
/// Bar of a material ID: a section head, lighter than the rows below it.
const BAR: Color32 = Color32::from_rgb(0x2c, 0x2c, 0x30);
const BAR_HOVER: Color32 = Color32::from_rgb(0x36, 0x36, 0x3b);
/// Bar of the active material ID.
const BAR_ACTIVE: Color32 = Color32::from_rgb(0x12, 0x45, 0x5c);
/// Selectable ratios, long side : short side (`DOC-1`, `MAT-3`).
pub const RATIOS: [u32; 4] = [1, 2, 4, 8];

/// Drag payload: the strands that are being dragged to another place in the tree.
struct RowDrag(Vec<String>);

/// Drag payload: the cards that are being dragged to another place or material ID.
struct CardDrag(Vec<String>);

/// Drag payload: a material ID dragged by its bar (its id). The material window of the 3D
/// viewport accepts it on a slot (`MAT-5`); another bar takes it as a new position.
pub struct MaterialDrag(pub String);

/// What a name that is being edited belongs to.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum RenameTarget {
    Node(NodeKind),
    Material,
}

/// A name that is being edited in place.
struct Rename {
    target: RenameTarget,
    id: String,
    text: String,
    /// The text field still has to take the keyboard.
    focus: bool,
    /// The text field was drawn in this frame. A row that is no longer shown (its parent
    /// was collapsed, the entry deleted) ends the rename.
    drawn: bool,
}

#[derive(Default)]
pub struct CardsOutliner {
    rename: Option<Rename>,
    /// Primary selection the list last scrolled to.
    synced: Option<String>,
}

enum Extra {
    None,
    Text(String),
    /// Root direction of a card (index of the arrow).
    Root(usize),
}

/// One row, collected before drawing.
struct Row {
    level: usize,
    node: NodeRef,
    name: String,
    /// `Some` if the row has children: whether they are shown.
    open: Option<bool>,
    visible: bool,
    /// `Some` for strands that sit in a card.
    lock: Option<bool>,
    selected: bool,
    /// A parent of the selection.
    active: bool,
    dim: bool,
    extra: Extra,
    /// For card rows: the material ID the card lies in and its place there.
    place: Option<(String, usize)>,
}

/// The bar of a material ID, collected before drawing.
struct Bar {
    id: String,
    name: String,
    open: bool,
    /// The material ID the UV editor shows.
    active: bool,
    /// Place among the material IDs and how many there are.
    index: usize,
    count: usize,
    ratio: f64,
    orient: Orient,
    cards: usize,
    /// Texture size at the bake resolution.
    texture: [u32; 2],
    /// The copied settings are those of a material ID: the gear offers to paste them.
    can_paste_settings: bool,
}

/// One line of the list: all have the same height.
enum Line {
    Bar(Bar),
    Row(Row),
}

impl Line {
    #[cfg(test)]
    fn node(&self) -> Option<&NodeRef> {
        match self {
            Line::Row(row) => Some(&row.node),
            Line::Bar(_) => None,
        }
    }
}

enum Action {
    Click(NodeRef, egui::Modifiers),
    ToggleVisible(NodeRef),
    ToggleLock(String),
    SetOpen(NodeRef, bool),
    StartRename(NodeRef, String),
    MoveStrands(Vec<String>, NodeRef),
    Preset(PresetRef, NodeRef),
    /// A click on a bar: its material ID becomes the active one.
    Activate(String),
    SetMaterialOpen(String, bool),
    StartRenameMaterial(String, String),
    /// Cards into a material ID, at a place among its cards or at the end.
    MoveCards(Vec<String>, String, Option<usize>),
    MoveMaterial(String, usize),
    Layout(String, &'static str, Value),
    DuplicateMaterial(String),
    DeleteMaterial(String),
    /// "Copy Settings" / "Paste Settings" of the gear menu (`OBJ-12`).
    CopyMaterialSettings(String),
    PasteMaterialSettings(String),
}

/// The lines of the list: per material ID its bar, then (if it is open) the rows of its
/// cards.
fn lines(session: &Session) -> Vec<Line> {
    let project = session.project();
    let active = session.active_index();
    let count = project.materials.len();
    let mut out = Vec::new();
    for (index, material) in project.materials.iter().enumerate() {
        out.push(Line::Bar(Bar {
            id: material.id.clone(),
            name: material.name.clone(),
            open: material.open,
            active: index == active,
            index,
            count,
            ratio: material.ratio,
            orient: material.orient,
            cards: material.cards.len(),
            texture: material.texture_size(project.bake.res),
            can_paste_settings: session.has_material_settings(),
        }));
        if material.open {
            out.extend(rows(session, material).into_iter().map(Line::Row));
        }
    }
    out
}

/// The rows below the bar of one material ID.
fn rows(session: &Session, material: &fhs_core::Material) -> Vec<Row> {
    let texts = tr();
    let sel = &session.sel;
    let parent_cards = if sel.is(NodeKind::Card) {
        Vec::new()
    } else {
        session.sel_cards()
    };
    let parent_splines = if sel.is(NodeKind::Spline) {
        Vec::new()
    } else {
        session.sel_splines()
    };
    let mut out = Vec::new();
    for (place, card) in material.cards.iter().enumerate() {
        out.push(Row {
            place: Some((material.id.clone(), place)),
            level: 0,
            node: NodeRef::card(card.id.clone()),
            name: card.name.clone(),
            open: (!card.strands.is_empty() || !card.splines.is_empty()).then_some(card.open),
            visible: card.visible,
            lock: None,
            selected: sel.contains(NodeKind::Card, &card.id),
            active: parent_cards.contains(&card.id),
            dim: !card.visible,
            extra: Extra::Root(card.frame().root_direction()),
        });
        if !card.open {
            continue;
        }
        let strand_rows = |out: &mut Vec<Row>,
                           strands: &[fhs_core::Strand],
                           level: usize,
                           on_spline: bool,
                           host_hidden: bool| {
            for strand in strands {
                let dim = host_hidden || !strand.visible;
                out.push(Row {
                    level,
                    node: NodeRef::strand(strand.id.clone()),
                    name: strand.name.clone(),
                    open: (!strand.mods.is_empty()).then_some(strand.open),
                    visible: strand.visible,
                    lock: (!on_spline).then_some(strand.lock),
                    selected: sel.contains(NodeKind::Strand, &strand.id),
                    active: false,
                    dim,
                    extra: Extra::Text(strand.count.to_string()),
                    place: None,
                });
                if !strand.open {
                    continue;
                }
                for modifier in &strand.mods {
                    let name = modifier.modifier_type().map_or_else(
                        || modifier.kind.tag().to_owned(),
                        |ty: ModifierType| texts.label(ty.label()).to_owned(),
                    );
                    out.push(Row {
                        level: level + 1,
                        node: NodeRef::modifier(modifier.id.clone()),
                        name,
                        open: None,
                        visible: modifier.visible,
                        lock: None,
                        selected: sel.contains(NodeKind::Modifier, &modifier.id),
                        active: false,
                        dim: dim || !modifier.visible,
                        extra: Extra::None,
                        place: None,
                    });
                }
            }
        };
        strand_rows(&mut out, &card.strands, 1, false, !card.visible);
        for spline in &card.splines {
            out.push(Row {
                level: 1,
                node: NodeRef::spline(spline.id.clone()),
                name: spline.name.clone(),
                open: (!spline.strands.is_empty()).then_some(spline.open),
                visible: spline.visible,
                lock: None,
                selected: sel.contains(NodeKind::Spline, &spline.id),
                active: parent_splines.contains(&spline.id),
                dim: !card.visible || !spline.visible,
                extra: Extra::Text(texts.outliner_points(spline.pts.len())),
                place: None,
            });
            if spline.open {
                strand_rows(
                    &mut out,
                    &spline.strands,
                    2,
                    true,
                    !card.visible || !spline.visible,
                );
            }
        }
    }
    out
}

/// Ids between two rows of one kind, in the order shown, ending with `to` (`rangeIds` of
/// the mockup).
fn range_ids(order: &[NodeRef], kind: NodeKind, from: &str, to: &str) -> Vec<String> {
    let ids: Vec<&String> = order
        .iter()
        .filter(|n| n.kind == kind)
        .map(|n| &n.id)
        .collect();
    let a = ids.iter().position(|id| *id == from);
    let b = ids.iter().position(|id| *id == to);
    let (Some(a), Some(b)) = (a, b) else {
        return vec![to.to_owned()];
    };
    let mut range: Vec<String> = ids[a.min(b)..=a.max(b)]
        .iter()
        .map(|id| (*id).clone())
        .collect();
    if a > b {
        range.reverse();
    }
    range
}

/// Applies a click on a row to the selection (`OBJ-2`).
pub fn click(session: &mut Session, order: &[NodeRef], node: &NodeRef, shift: bool, ctrl: bool) {
    let current: Vec<String> = session.sel.ids_of(node.kind).to_vec();
    if shift && !current.is_empty() {
        let from = session
            .anchor
            .clone()
            .or_else(|| current.last().cloned())
            .unwrap_or_default();
        let range = range_ids(order, node.kind, &from, &node.id);
        let mut ids: Vec<String> = current
            .into_iter()
            .filter(|id| !range.contains(id))
            .collect();
        ids.extend(range);
        session.set_sel(Some(node.kind), ids, false);
        return;
    }
    session.anchor = Some(node.id.clone());
    if ctrl {
        let ids = if current.contains(&node.id) {
            current.into_iter().filter(|id| *id != node.id).collect()
        } else {
            let mut ids = current;
            ids.push(node.id.clone());
            ids
        };
        session.set_sel(Some(node.kind), ids, false);
    } else {
        session.set_sel(Some(node.kind), vec![node.id.clone()], false);
    }
}

impl CardsOutliner {
    pub fn show(&mut self, ui: &mut egui::Ui, session: &mut Session) {
        let texts = tr();
        ui.spacing_mut().item_spacing.y = 0.0;
        let header = super::panel_header(ui, texts.cards_heading);
        header_buttons(ui, header, session);

        let lines = lines(session);
        let order: Vec<NodeRef> = lines
            .iter()
            .filter_map(|line| match line {
                Line::Row(row) => Some(row.node.clone()),
                Line::Bar(_) => None,
            })
            .collect();
        let primary = session.sel.ids.last().cloned();
        let scroll_to_selection = primary != self.synced;
        let dragging_rows = egui::DragAndDrop::has_payload_of_type::<RowDrag>(ui.ctx());
        let dragging_cards = egui::DragAndDrop::has_payload_of_type::<CardDrag>(ui.ctx());
        let dragging_material = egui::DragAndDrop::has_payload_of_type::<MaterialDrag>(ui.ctx());
        let dragging_preset = egui::DragAndDrop::has_payload_of_type::<PresetRef>(ui.ctx());
        let pointer = ui.input(|i| i.pointer.interact_pos());
        let released = ui.input(|i| i.pointer.any_released());
        let no_cards = session.project().card_count() == 0;
        let mut actions = Vec::new();

        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.add_space(3.0);
                for line in &lines {
                    let row = match line {
                        Line::Row(row) => row,
                        Line::Bar(bar) => {
                            let response = self.bar(ui, bar, &mut actions);
                            if response.drag_started_by(PointerButton::Primary) {
                                egui::DragAndDrop::set_payload(
                                    ui.ctx(),
                                    MaterialDrag(bar.id.clone()),
                                );
                            }
                            // A bar takes cards (into its material ID) and other bars (to
                            // its place).
                            let over = (dragging_cards || dragging_material)
                                && pointer.is_some_and(|p| {
                                    response.rect.contains(p) && ui.clip_rect().contains(p)
                                });
                            if over {
                                ui.painter().rect_stroke(
                                    response.rect.shrink(1.0),
                                    0.0,
                                    Stroke::new(1.0, Color32::WHITE),
                                    StrokeKind::Inside,
                                );
                                if released && dragging_cards {
                                    if let Some(payload) =
                                        egui::DragAndDrop::take_payload::<CardDrag>(ui.ctx())
                                    {
                                        actions.push(Action::MoveCards(
                                            payload.0.clone(),
                                            bar.id.clone(),
                                            None,
                                        ));
                                    }
                                } else if released {
                                    if let Some(payload) =
                                        egui::DragAndDrop::take_payload::<MaterialDrag>(ui.ctx())
                                    {
                                        if payload.0 != bar.id {
                                            actions.push(Action::MoveMaterial(
                                                payload.0.clone(),
                                                bar.index,
                                            ));
                                        }
                                    }
                                }
                            }
                            continue;
                        }
                    };
                    let drawn = self.row(ui, row);
                    if let Some(action) = drawn.action {
                        actions.push(action);
                    }
                    let response = &drawn.response;
                    if response.drag_started_by(PointerButton::Primary)
                        && matches!(row.node.kind, NodeKind::Strand | NodeKind::Card)
                    {
                        // Dragging a selected row takes the whole selection along.
                        let ids = if row.selected {
                            session.sel.ids.clone()
                        } else {
                            vec![row.node.id.clone()]
                        };
                        if row.node.kind == NodeKind::Strand {
                            egui::DragAndDrop::set_payload(ui.ctx(), RowDrag(ids));
                        } else {
                            egui::DragAndDrop::set_payload(ui.ctx(), CardDrag(ids));
                        }
                    }
                    if row.selected && scroll_to_selection && primary.as_ref() == Some(&row.node.id)
                    {
                        response.scroll_to_me(Some(Align::Center));
                    }
                    let accepts_rows = dragging_rows && row.node.kind != NodeKind::Modifier;
                    let accepts_cards = dragging_cards && row.place.is_some();
                    let over = (accepts_rows || accepts_cards || dragging_preset)
                        && pointer.is_some_and(|p| {
                            response.rect.contains(p) && ui.clip_rect().contains(p)
                        });
                    if over {
                        ui.painter().rect_stroke(
                            response.rect.shrink(1.0),
                            0.0,
                            Stroke::new(1.0, Color32::WHITE),
                            StrokeKind::Inside,
                        );
                        if released {
                            // `take_payload` empties the slot whatever its type is: asking
                            // for the wrong type first would swallow the other payload.
                            if dragging_rows {
                                if let Some(payload) =
                                    egui::DragAndDrop::take_payload::<RowDrag>(ui.ctx())
                                {
                                    actions.push(Action::MoveStrands(
                                        payload.0.clone(),
                                        row.node.clone(),
                                    ));
                                }
                            } else if dragging_cards {
                                if let (Some(payload), Some((material, place))) = (
                                    egui::DragAndDrop::take_payload::<CardDrag>(ui.ctx()),
                                    &row.place,
                                ) {
                                    // Onto a card: in front of it, in its material ID.
                                    if !payload.0.contains(&row.node.id) {
                                        actions.push(Action::MoveCards(
                                            payload.0.clone(),
                                            material.clone(),
                                            Some(*place),
                                        ));
                                    }
                                }
                            } else if let Some(preset) =
                                egui::DragAndDrop::take_payload::<PresetRef>(ui.ctx())
                            {
                                actions.push(Action::Preset(*preset, row.node.clone()));
                            }
                        }
                    }
                }
                if no_cards {
                    ui.add_space(20.0);
                    ui.vertical_centered(|ui| {
                        ui.set_max_width(ui.available_width() - 24.0);
                        ui.label(egui::RichText::new(texts.cards_empty).color(theme::TEXT_DIM));
                    });
                }
                ui.add_space(6.0);
            });

        if dragging_rows || dragging_cards || dragging_material {
            drag_label(ui, session, pointer);
        }
        self.finish_rename(ui, session);

        for action in actions {
            match action {
                Action::Click(node, modifiers) => {
                    click(
                        session,
                        &order,
                        &node,
                        modifiers.shift,
                        modifiers.command || modifiers.ctrl,
                    );
                }
                Action::ToggleVisible(node) => session.toggle_visible_of(node.kind, &node.id),
                Action::ToggleLock(id) => session.toggle_lock(&id),
                Action::SetOpen(node, open) => session.editor.set_open(&node, open),
                Action::StartRename(node, name) => {
                    self.rename = Some(Rename {
                        target: RenameTarget::Node(node.kind),
                        id: node.id,
                        text: name,
                        focus: true,
                        drawn: true,
                    });
                }
                Action::MoveStrands(ids, target) => session.move_strands(ids, target),
                Action::Preset(preset, target) => session.apply_preset(preset, &target),
                Action::Activate(id) => session.set_active(&id),
                Action::SetMaterialOpen(id, open) => session.editor.set_material_open(&id, open),
                Action::StartRenameMaterial(id, name) => {
                    self.rename = Some(Rename {
                        target: RenameTarget::Material,
                        id,
                        text: name,
                        focus: true,
                        drawn: true,
                    });
                }
                Action::MoveCards(ids, material, place) => {
                    session.move_cards(ids, &material, place);
                }
                Action::MoveMaterial(id, index) => session.move_material(&id, index),
                Action::Layout(id, key, value) => session.set_material_layout(&id, key, value),
                Action::DuplicateMaterial(id) => session.duplicate_material(&id),
                Action::DeleteMaterial(id) => session.delete_material(&id),
                Action::CopyMaterialSettings(id) => session.copy_material_settings(&id),
                Action::PasteMaterialSettings(id) => session.paste_material_settings(&id),
            }
        }
        self.synced = session.sel.ids.last().cloned();
    }

    /// Draws the bar of a material ID (`MAT-1a`): a section head across the whole width with
    /// a twisty, the name, the layout and a gear. Returns the response of the bar itself.
    fn bar(&mut self, ui: &mut egui::Ui, bar: &Bar, actions: &mut Vec<Action>) -> egui::Response {
        let texts = tr();
        let (rect, response) = ui.allocate_exact_size(
            egui::vec2(ui.available_width(), ROW_HEIGHT),
            Sense::click_and_drag(),
        );
        let centre_y = rect.center().y;
        // Declared after the bar, so these win the click on their own area.
        let twisty_rect = egui::Rect::from_min_size(
            egui::pos2(rect.left() + 6.0, rect.top()),
            egui::vec2(12.0, ROW_HEIGHT),
        );
        let gear_rect = egui::Rect::from_center_size(
            egui::pos2(rect.right() - 13.0, centre_y),
            egui::vec2(20.0, 19.0),
        );
        let twisty = ui.interact(twisty_rect, response.id.with("twisty"), Sense::click());
        let gear = ui
            .interact(gear_rect, response.id.with("gear"), Sense::click())
            .on_hover_text(texts.material_gear_tip);
        let renaming = self
            .rename
            .as_ref()
            .is_some_and(|r| r.target == RenameTarget::Material && r.id == bar.id);
        if twisty.clicked() {
            actions.push(Action::SetMaterialOpen(bar.id.clone(), !bar.open));
        } else if response.double_clicked() {
            actions.push(Action::StartRenameMaterial(
                bar.id.clone(),
                bar.name.clone(),
            ));
        } else if response.clicked() && !renaming {
            actions.push(Action::Activate(bar.id.clone()));
        }
        let menu_open = egui::Popup::menu(&gear)
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .show(|ui| gear_menu(ui, bar, actions))
            .is_some();

        if ui.is_rect_visible(rect) {
            let painter = ui.painter().clone();
            let fill = if bar.active {
                BAR_ACTIVE
            } else if response.hovered() || menu_open {
                BAR_HOVER
            } else {
                BAR
            };
            // One pixel of the panel stays above the bar: it reads as a section head.
            let body = egui::Rect::from_min_max(rect.min + egui::vec2(0.0, 1.0), rect.max);
            painter.rect_filled(body, 0.0, fill);
            if bar.active {
                painter.rect_filled(
                    egui::Rect::from_min_max(
                        body.min,
                        egui::pos2(body.left() + 3.0, body.bottom()),
                    ),
                    0.0,
                    theme::ACCENT_BRIGHT,
                );
            }
            let text = if bar.active {
                Color32::WHITE
            } else {
                theme::TEXT
            };
            let dim = if bar.active {
                Color32::from_rgb(0xb5, 0xd3, 0xe0)
            } else {
                theme::TEXT_DIM
            };
            paint_twisty(&painter, twisty_rect.center(), bar.open, dim);
            let gear_color = if gear.hovered() || menu_open {
                Color32::WHITE
            } else {
                dim
            };
            paint_gear(&painter, gear_rect.center(), gear_color);
            let layout = painter.text(
                egui::pos2(gear_rect.left() - 4.0, centre_y),
                Align2::RIGHT_CENTER,
                texts.material_layout_short(bar.ratio, bar.orient, bar.cards),
                FontId::proportional(11.0),
                dim,
            );
            let name_rect = egui::Rect::from_min_max(
                egui::pos2(twisty_rect.right() + 4.0, rect.top() + 2.0),
                egui::pos2(
                    (layout.left() - 6.0).max(twisty_rect.right() + 24.0),
                    rect.bottom() - 2.0,
                ),
            );
            if renaming {
                self.rename_field(ui, name_rect);
            } else {
                let mut job = LayoutJob::simple_singleline(
                    bar.name.clone(),
                    FontId::proportional(12.5),
                    text,
                );
                job.wrap = TextWrapping::truncate_at_width(name_rect.width().max(0.0));
                let galley = painter.layout_job(job);
                painter.galley(
                    egui::pos2(name_rect.left(), centre_y - galley.size().y * 0.5),
                    galley,
                    text,
                );
            }
        }
        response
    }

    /// Ends the rename when its text field was left: Enter and a click elsewhere keep the
    /// new name, Esc discards it.
    fn finish_rename(&mut self, ui: &egui::Ui, session: &mut Session) {
        let Some(rename) = &mut self.rename else {
            return;
        };
        let drawn = std::mem::replace(&mut rename.drawn, false);
        if rename.focus && drawn {
            return;
        }
        let id = rename_id(&rename.id);
        if drawn && ui.memory(|m| m.has_focus(id)) {
            return;
        }
        let cancelled = ui.input(|i| i.key_pressed(egui::Key::Escape));
        if let Some(rename) = self.rename.take() {
            if !cancelled {
                match rename.target {
                    RenameTarget::Node(kind) => session.rename(kind, &rename.id, &rename.text),
                    RenameTarget::Material => session.rename_material(&rename.id, &rename.text),
                }
            }
        }
    }

    fn row(&mut self, ui: &mut egui::Ui, row: &Row) -> DrawnRow {
        let texts = tr();
        // Strands are dragged onto cards and splines, cards onto bars and other cards.
        let sense = if matches!(row.node.kind, NodeKind::Strand | NodeKind::Card) {
            Sense::click_and_drag()
        } else {
            Sense::click()
        };
        let (rect, response) =
            ui.allocate_exact_size(egui::vec2(ui.available_width(), ROW_HEIGHT), sense);
        let mut x = rect.left() + 6.0 + row.level as f32 * INDENT;
        let centre_y = rect.center().y;
        // Declared after the row, so these win the click on their own area.
        let twisty_rect =
            egui::Rect::from_min_size(egui::pos2(x, rect.top()), egui::vec2(12.0, ROW_HEIGHT));
        x += 12.0 + 4.0;
        let eye_rect =
            egui::Rect::from_center_size(egui::pos2(x + 8.0, centre_y), egui::vec2(18.0, 16.0));
        x += 16.0 + 4.0;
        let lock_rect = row.lock.map(|_| {
            let r =
                egui::Rect::from_center_size(egui::pos2(x + 6.0, centre_y), egui::vec2(14.0, 16.0));
            x += 12.0 + 4.0;
            r
        });
        let icon_centre = egui::pos2(x + 7.0, centre_y);
        x += 14.0 + 4.0;

        let mut action = None;
        if let Some(open) = row.open {
            let twisty = ui.interact(twisty_rect, response.id.with("twisty"), Sense::click());
            if twisty.clicked() {
                action = Some(Action::SetOpen(row.node.clone(), !open));
            }
        }
        let eye = ui
            .interact(eye_rect, response.id.with("eye"), Sense::click())
            .on_hover_text(texts.eye_tip);
        if eye.clicked() {
            action = Some(Action::ToggleVisible(row.node.clone()));
        }
        let mut lock_hovered = false;
        if let (Some(lock_rect), Some(locked)) = (lock_rect, row.lock) {
            let lock = ui
                .interact(lock_rect, response.id.with("lock"), Sense::click())
                .on_hover_text(if locked {
                    texts.lock_on_tip
                } else {
                    texts.lock_off_tip
                });
            lock_hovered = lock.hovered();
            if lock.clicked() {
                action = Some(Action::ToggleLock(row.node.id.clone()));
            }
        }
        let renaming = self
            .rename
            .as_ref()
            .is_some_and(|r| r.target == RenameTarget::Node(row.node.kind) && r.id == row.node.id);
        if action.is_none() {
            // The double click is read from the row itself: nothing is rebuilt between
            // the two clicks (a row rebuilt at the first click would lose the double click).
            if response.double_clicked() && row.node.kind != NodeKind::Modifier {
                action = Some(Action::StartRename(row.node.clone(), row.name.clone()));
            } else if response.clicked() && !renaming {
                action = Some(Action::Click(row.node.clone(), ui.input(|i| i.modifiers)));
            }
        }

        if ui.is_rect_visible(rect) {
            let painter = ui.painter().clone();
            if row.selected {
                painter.rect_filled(rect, 0.0, theme::ACCENT);
            } else if row.active {
                painter.rect_filled(rect, 0.0, ACTIVE_ROW);
            } else if response.hovered() {
                painter.rect_filled(rect, 0.0, theme::ROW_HOVER);
            }
            let dim = if row.dim { 0.4 } else { 1.0 };
            let on_selected = |color: Color32| if row.selected { Color32::WHITE } else { color };
            if let Some(open) = row.open {
                paint_twisty(
                    &painter,
                    twisty_rect.center(),
                    open,
                    on_selected(theme::TEXT_DIM),
                );
            }
            let eye_color = if row.selected || eye.hovered() {
                Color32::WHITE
            } else if row.visible {
                Color32::from_rgb(0xb8, 0xb8, 0xbc)
            } else {
                Color32::from_rgb(0x5a, 0x5a, 0x5f)
            };
            paint_eye(&painter, eye_rect.center(), eye_color, row.visible);
            if let (Some(lock_rect), Some(locked)) = (lock_rect, row.lock) {
                let color = if row.selected || lock_hovered {
                    Color32::WHITE
                } else if locked {
                    LOCK_ON
                } else {
                    LOCK_OFF
                };
                paint_lock(&painter, lock_rect.center(), color, locked);
            }
            paint_icon(&painter, icon_centre, row.node.kind, row.selected, dim);

            let extra_color = on_selected(theme::TEXT_DIM);
            let mut right = rect.right() - 6.0;
            match &row.extra {
                Extra::None => {}
                Extra::Text(text) => {
                    let drawn = painter.text(
                        egui::pos2(right, centre_y),
                        Align2::RIGHT_CENTER,
                        text,
                        FontId::proportional(11.0),
                        extra_color,
                    );
                    right = drawn.left() - 6.0;
                }
                Extra::Root(direction) => {
                    root_arrow(
                        &painter,
                        egui::pos2(right - 5.0, centre_y),
                        *direction,
                        extra_color,
                    );
                    let drawn = painter.text(
                        egui::pos2(right - 13.0, centre_y),
                        Align2::RIGHT_CENTER,
                        "Root",
                        FontId::proportional(11.0),
                        extra_color,
                    );
                    right = drawn.left() - 6.0;
                }
            }
            let name_rect = egui::Rect::from_min_max(
                egui::pos2(x, rect.top() + 2.0),
                egui::pos2(right.max(x + 20.0), rect.bottom() - 2.0),
            );
            if renaming {
                self.rename_field(ui, name_rect);
            } else {
                let color = on_selected(theme::TEXT);
                let mut job = LayoutJob::simple_singleline(
                    row.name.clone(),
                    FontId::proportional(12.5),
                    color.gamma_multiply(dim),
                );
                job.wrap = TextWrapping::truncate_at_width(name_rect.width().max(0.0));
                let galley = painter.layout_job(job);
                painter.galley(
                    egui::pos2(name_rect.left(), centre_y - galley.size().y * 0.5),
                    galley,
                    color,
                );
            }
        }
        DrawnRow { response, action }
    }

    fn rename_field(&mut self, ui: &mut egui::Ui, rect: egui::Rect) {
        let Some(rename) = &mut self.rename else {
            return;
        };
        rename.drawn = true;
        let id = rename_id(&rename.id);
        let response = ui.put(
            rect,
            egui::TextEdit::singleline(&mut rename.text)
                .id(id)
                .margin(egui::Margin::symmetric(3, 0))
                .font(FontId::proportional(12.5)),
        );
        if rename.focus {
            response.request_focus();
            rename.focus = false;
        }
    }
}

struct DrawnRow {
    response: egui::Response,
    action: Option<Action>,
}

fn rename_id(id: &str) -> egui::Id {
    egui::Id::new(("outliner_rename", id))
}

/// The layout and the actions of a material ID, opened by the gear of its bar (`MAT-3`).
fn gear_menu(ui: &mut egui::Ui, bar: &Bar, actions: &mut Vec<Action>) {
    let texts = tr();
    ui.set_width(250.0);
    ui.label(
        egui::RichText::new(texts.material_layout_heading(&bar.name))
            .size(11.0)
            .color(theme::TEXT_DIM),
    );
    ui.add_space(2.0);
    let ratio_labels: Vec<String> = RATIOS.iter().map(|r| format!("{r}:1")).collect();
    field(ui, texts.doc_ratio, |ui| {
        let segments: Vec<Segment<'_, u32>> = RATIOS
            .iter()
            .zip(&ratio_labels)
            .map(|(ratio, label)| Segment::new(*ratio, label).tooltip(texts.doc_ratio_tip))
            .collect();
        let mut ratio = bar.ratio.round() as u32;
        if segmented(ui, &mut ratio, &segments, true) {
            actions.push(Action::Layout(bar.id.clone(), "ratio", Value::from(ratio)));
        }
    });
    field(ui, texts.doc_orientation, |ui| {
        let mut orient = bar.orient;
        let changed = segmented(
            ui,
            &mut orient,
            &[
                Segment::new(Orient::Horizontal, texts.doc_horizontal),
                Segment::new(Orient::Vertical, texts.doc_vertical),
            ],
            true,
        );
        if changed {
            let key = match orient {
                Orient::Horizontal => "h",
                Orient::Vertical => "v",
            };
            actions.push(Action::Layout(bar.id.clone(), "orient", Value::from(key)));
        }
    });
    read_only(
        ui,
        texts.doc_texture_at_bake,
        &format!("{} × {} px", bar.texture[0], bar.texture[1]),
    );
    ui.separator();
    ui.spacing_mut().button_padding = egui::vec2(8.0, 3.0);
    let entry = |ui: &mut egui::Ui, enabled: bool, text: &str, tip: &str| {
        ui.add_enabled(
            enabled,
            egui::Button::new(text)
                .frame(false)
                .min_size(egui::vec2(ui.available_width(), 0.0)),
        )
        .on_disabled_hover_text(tip)
        .clicked()
    };
    // The layout above is what "settings" means for a material ID (`OBJ-12`).
    if entry(ui, true, texts.edit_copy_settings, "") {
        actions.push(Action::CopyMaterialSettings(bar.id.clone()));
        ui.close();
    }
    if entry(
        ui,
        bar.can_paste_settings,
        texts.edit_paste_settings,
        texts.material_paste_settings_tip,
    ) {
        actions.push(Action::PasteMaterialSettings(bar.id.clone()));
        ui.close();
    }
    ui.separator();
    if entry(ui, true, texts.material_rename, "") {
        actions.push(Action::StartRenameMaterial(
            bar.id.clone(),
            bar.name.clone(),
        ));
        ui.close();
    }
    if entry(ui, true, texts.material_duplicate, "") {
        actions.push(Action::DuplicateMaterial(bar.id.clone()));
        ui.close();
    }
    if entry(ui, bar.index > 0, texts.material_move_up, "") {
        actions.push(Action::MoveMaterial(bar.id.clone(), bar.index - 1));
    }
    if entry(ui, bar.index + 1 < bar.count, texts.material_move_down, "") {
        actions.push(Action::MoveMaterial(bar.id.clone(), bar.index + 1));
    }
    if entry(
        ui,
        bar.count > 1,
        &texts.material_delete(bar.cards),
        texts.material_delete_last_tip,
    ) {
        actions.push(Action::DeleteMaterial(bar.id.clone()));
        ui.close();
    }
}

/// Gear pictogram: a ring with eight teeth.
fn paint_gear(painter: &egui::Painter, centre: egui::Pos2, color: Color32) {
    let stroke = Stroke::new(1.3, color);
    painter.circle_stroke(centre, 3.6, stroke);
    painter.circle_filled(centre, 1.2, color);
    for tooth in 0..8 {
        let angle = tooth as f32 * std::f32::consts::TAU / 8.0;
        let direction = egui::vec2(angle.cos(), angle.sin());
        painter.line_segment(
            [centre + direction * 4.4, centre + direction * 6.4],
            Stroke::new(1.8, color),
        );
    }
}

/// The buttons in the header: + ID, + Card, + Spline, + Strand, + Mod.
fn header_buttons(ui: &mut egui::Ui, header: egui::Rect, session: &mut Session) {
    let texts = tr();
    let has_card = session.prim_card().is_some();
    let has_strands = !session.sel_strands().is_empty();
    ui.scope_builder(
        UiBuilder::new()
            .max_rect(header.shrink2(egui::vec2(6.0, 3.0)))
            .layout(Layout::right_to_left(Align::Center)),
        |ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            ui.spacing_mut().button_padding = egui::vec2(4.0, 1.0);
            let small = |text: &str| egui::RichText::new(text).size(11.0);
            ui.add_enabled_ui(has_strands, |ui| {
                ui.menu_button(small(texts.add_mod), |ui| {
                    for ty in ModifierType::ALL {
                        if ui.button(texts.label(ty.label())).clicked() {
                            session.add_modifier(ty.tag());
                            ui.close();
                        }
                    }
                })
                .response
                .on_hover_text(texts.add_mod_tip)
                .on_disabled_hover_text(texts.add_mod_tip);
            });
            if ui
                .add_enabled(has_card, egui::Button::new(small(texts.add_strand)))
                .on_hover_text(texts.add_strand_tip)
                .on_disabled_hover_text(texts.add_strand_tip)
                .clicked()
            {
                session.add_strand();
            }
            if ui
                .add_enabled(has_card, egui::Button::new(small(texts.add_spline)))
                .on_hover_text(texts.add_spline_tip)
                .on_disabled_hover_text(texts.add_spline_tip)
                .clicked()
            {
                session.add_spline();
            }
            if ui
                .button(small(texts.add_card))
                .on_hover_text(texts.add_card_tip)
                .clicked()
            {
                session.add_card();
            }
            if ui
                .button(small(texts.add_material))
                .on_hover_text(texts.add_material_tip)
                .clicked()
            {
                session.add_material();
            }
        },
    );
}

fn paint_twisty(painter: &egui::Painter, centre: egui::Pos2, open: bool, color: Color32) {
    let points = if open {
        vec![
            centre + egui::vec2(-3.5, -2.0),
            centre + egui::vec2(3.5, -2.0),
            centre + egui::vec2(0.0, 2.5),
        ]
    } else {
        vec![
            centre + egui::vec2(-2.0, -3.5),
            centre + egui::vec2(2.5, 0.0),
            centre + egui::vec2(-2.0, 3.5),
        ]
    };
    painter.add(egui::Shape::convex_polygon(points, color, Stroke::NONE));
}

/// Eye pictogram: an almond outline with a pupil; struck through when hidden.
pub fn paint_eye(painter: &egui::Painter, centre: egui::Pos2, color: Color32, open: bool) {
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

/// Padlock: a filled body with a closed shackle, or an outline with an open one.
fn paint_lock(painter: &egui::Painter, centre: egui::Pos2, color: Color32, locked: bool) {
    let body = egui::Rect::from_min_max(
        centre + egui::vec2(-3.7, -0.6),
        centre + egui::vec2(3.7, 4.6),
    );
    let stroke = Stroke::new(1.2, color);
    if locked {
        painter.rect_filled(body, 1.0, color);
        painter.line_segment(
            [
                centre + egui::vec2(-2.0, -0.6),
                centre + egui::vec2(-2.0, -3.0),
            ],
            stroke,
        );
        painter.line_segment(
            [
                centre + egui::vec2(2.0, -0.6),
                centre + egui::vec2(2.0, -3.0),
            ],
            stroke,
        );
        painter.line_segment(
            [
                centre + egui::vec2(-2.0, -3.4),
                centre + egui::vec2(2.0, -3.4),
            ],
            stroke,
        );
    } else {
        painter.rect_stroke(body, 1.0, Stroke::new(1.0, color), StrokeKind::Inside);
        painter.line_segment(
            [
                centre + egui::vec2(-2.0, -0.6),
                centre + egui::vec2(-2.0, -3.0),
            ],
            stroke,
        );
        painter.line_segment(
            [
                centre + egui::vec2(-2.0, -3.4),
                centre + egui::vec2(1.6, -3.4),
            ],
            stroke,
        );
    }
}

/// Icon of a row kind, painted: a rectangle for cards, waves for strands, a curve for
/// custom splines, "fx" for modifiers.
fn paint_icon(
    painter: &egui::Painter,
    centre: egui::Pos2,
    kind: NodeKind,
    selected: bool,
    dim: f32,
) {
    let tint = |color: Color32| {
        if selected {
            Color32::WHITE
        } else {
            color.gamma_multiply(dim)
        }
    };
    match kind {
        NodeKind::Card => {
            painter.rect_stroke(
                egui::Rect::from_center_size(centre, egui::vec2(11.0, 7.0)),
                0.0,
                Stroke::new(1.2, tint(CARD_ICON)),
                StrokeKind::Inside,
            );
        }
        NodeKind::Strand => {
            let stroke = Stroke::new(1.1, tint(theme::STRAND));
            for dy in [-3.0, 0.0, 3.0] {
                let at = |dx: f32, y: f32| centre + egui::vec2(dx, dy + y);
                painter.add(egui::epaint::CubicBezierShape::from_points_stroke(
                    [at(-5.0, 0.8), at(-2.0, -2.0), at(2.0, 2.0), at(5.0, -0.8)],
                    false,
                    Color32::TRANSPARENT,
                    stroke,
                ));
            }
        }
        NodeKind::Spline => {
            let at = |dx: f32, dy: f32| centre + egui::vec2(dx, dy);
            painter.add(egui::epaint::CubicBezierShape::from_points_stroke(
                [at(-5.0, 2.5), at(-2.0, -6.0), at(2.0, 6.0), at(5.0, -2.5)],
                false,
                Color32::TRANSPARENT,
                Stroke::new(1.4, tint(theme::CUSTOM_SPLINE)),
            ));
        }
        NodeKind::Modifier => {
            painter.text(
                centre,
                Align2::CENTER_CENTER,
                "fx",
                FontId::proportional(10.5),
                tint(MODIFIER_ICON),
            );
        }
    }
}

/// Small label at the pointer while rows or a bar are dragged: the first name and how many
/// more.
fn drag_label(ui: &egui::Ui, session: &Session, pointer: Option<egui::Pos2>) {
    let Some(pointer) = pointer else { return };
    let project = session.project();
    let named = |ids: &[String], name: Option<String>| {
        name.map(|name| {
            if ids.len() > 1 {
                format!("{name}  +{}", ids.len() - 1)
            } else {
                name
            }
        })
    };
    let text = if let Some(payload) = egui::DragAndDrop::payload::<RowDrag>(ui.ctx()) {
        let first = payload.0.first().and_then(|id| project.strand(id));
        named(&payload.0, first.map(|strand| strand.name.clone()))
    } else if let Some(payload) = egui::DragAndDrop::payload::<CardDrag>(ui.ctx()) {
        let first = payload.0.first().and_then(|id| project.card(id));
        named(&payload.0, first.map(|card| card.name.clone()))
    } else if let Some(payload) = egui::DragAndDrop::payload::<MaterialDrag>(ui.ctx()) {
        project.material(&payload.0).map(|m| m.name.clone())
    } else {
        None
    };
    let Some(text) = text else { return };
    let painter = ui.ctx().layer_painter(egui::LayerId::new(
        egui::Order::Tooltip,
        egui::Id::new("outliner_drag_label"),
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

#[cfg(test)]
mod tests {
    use super::*;
    use fhs_core::Project;

    const SAMPLE: &str = include_str!("../../../../samples/LongHair_A.fhs.json");

    fn session() -> Session {
        Session::new(
            Project::from_json_str(SAMPLE).expect("sample"),
            fhs_core::PresetLibrary::defaults(),
            None,
        )
    }

    /// The rows of all material IDs, without the bars.
    fn all_rows(session: &Session) -> Vec<Row> {
        lines(session)
            .into_iter()
            .filter_map(|line| match line {
                Line::Row(row) => Some(row),
                Line::Bar(_) => None,
            })
            .collect()
    }

    /// Vertical centre of a line of the list: header 27, a gap of 3, then 23 per line
    /// (bars and rows alike).
    fn line_y(index: usize) -> f32 {
        27.0 + 3.0 + ROW_HEIGHT * index as f32 + ROW_HEIGHT / 2.0
    }

    fn row_line(session: &Session, node: &NodeRef) -> usize {
        lines(session)
            .iter()
            .position(|line| line.node() == Some(node))
            .expect("row is shown")
    }

    fn bar_line(session: &Session, id: &str) -> usize {
        lines(session)
            .iter()
            .position(|line| matches!(line, Line::Bar(bar) if bar.id == id))
            .expect("bar is shown")
    }

    #[test]
    fn rows_follow_the_hierarchy_and_the_open_flags() {
        let mut s = session();
        let all = all_rows(&s);
        let cards = all.iter().filter(|r| r.node.kind == NodeKind::Card).count();
        assert_eq!(cards, s.project().materials[0].cards.len());
        // `MAT-1a`: the material ID is a bar above its cards, not a tree level: the first
        // line is its bar, and the cards below start where they always did.
        let list = lines(&s);
        assert!(matches!(&list[0], Line::Bar(bar) if bar.active && bar.name == "ID_01"));
        assert_eq!(list.len(), all.len() + 1);
        // Every row below a card is indented; modifiers sit one level below their strand.
        let mut last_strand_level = 0;
        for row in &all {
            match row.node.kind {
                NodeKind::Card => assert_eq!(row.level, 0),
                NodeKind::Spline => assert_eq!(row.level, 1),
                NodeKind::Strand => {
                    assert!(row.level == 1 || row.level == 2);
                    last_strand_level = row.level;
                }
                NodeKind::Modifier => assert_eq!(row.level, last_strand_level + 1),
            }
        }
        // Collapsing a card hides everything below it.
        let first = s.project().materials[0].cards[0].id.clone();
        let below_first = s.project().materials[0].cards[0].all_strands().count();
        assert!(below_first > 0);
        s.editor.set_open(&NodeRef::card(first), false);
        assert!(all_rows(&s).len() < all.len());
        // A strand on a spline has no lock, a strand in a card has one.
        let spline_strand = s.project().materials[0]
            .cards
            .iter()
            .flat_map(|c| c.splines.iter())
            .flat_map(|sp| sp.strands.iter())
            .next()
            .map(|st| st.id.clone());
        if let Some(id) = spline_strand {
            // Selecting it expands the rows above it.
            s.set_sel(Some(NodeKind::Strand), vec![id.clone()], false);
            let all = all_rows(&s);
            let row = all.iter().find(|r| r.node.id == id).expect("row");
            assert!(row.lock.is_none() && row.level == 2);
        }
    }

    #[test]
    fn ctrl_toggles_and_shift_selects_a_range_of_the_same_kind() {
        let mut s = session();
        let order: Vec<NodeRef> = all_rows(&s).into_iter().map(|r| r.node).collect();
        let cards: Vec<NodeRef> = order
            .iter()
            .filter(|n| n.kind == NodeKind::Card)
            .cloned()
            .collect();
        click(&mut s, &order, &cards[0], false, false);
        assert_eq!(s.sel.ids, vec![cards[0].id.clone()]);
        click(&mut s, &order, &cards[2], false, true);
        assert_eq!(s.sel.ids, vec![cards[0].id.clone(), cards[2].id.clone()]);
        click(&mut s, &order, &cards[0], false, true);
        assert_eq!(s.sel.ids, vec![cards[2].id.clone()]);
        // Shift from the last clicked row (the anchor) to the fifth card.
        click(&mut s, &order, &cards[2], false, false);
        click(&mut s, &order, &cards[4], true, false);
        let expected: Vec<String> = cards[2..=4].iter().map(|n| n.id.clone()).collect();
        assert_eq!(s.sel.ids, expected);
        // Upwards the range ends with the clicked row, which becomes the primary one.
        click(&mut s, &order, &cards[0], true, false);
        assert_eq!(s.sel.ids.last(), Some(&cards[0].id));
        assert_eq!(s.sel.ids.len(), 5);
        // Another kind starts a new selection.
        let strand = order
            .iter()
            .find(|n| n.kind == NodeKind::Strand)
            .expect("strand");
        click(&mut s, &order, strand, true, false);
        assert_eq!(s.sel.kind, Some(NodeKind::Strand));
        assert_eq!(s.sel.ids, vec![strand.id.clone()]);
    }

    /// The panel itself, run without a window: click, double click with typing, and a
    /// strand row dragged onto a custom spline.
    #[test]
    fn the_panel_selects_renames_and_moves_strands() {
        use crate::ui::test_harness::{button, key, moved, Harness};
        use egui::{pos2, Event, Key, Modifiers};

        let mut harness = Harness::new(282.0, 700.0);
        let mut s = session();
        let mut outliner = CardsOutliner::default();
        let frame = |harness: &mut Harness,
                     outliner: &mut CardsOutliner,
                     s: &mut Session,
                     events: Vec<Event>| {
            harness.frame(events, |ui| {
                let panel = egui::Rect::from_min_size(pos2(0.0, 0.0), egui::vec2(282.0, 700.0));
                ui.scope_builder(egui::UiBuilder::new().max_rect(panel), |ui| {
                    outliner.show(ui, s);
                });
            });
        };
        let row_y = |s: &Session, node: &NodeRef| line_y(row_line(s, node));
        let click = |harness: &mut Harness,
                     outliner: &mut CardsOutliner,
                     s: &mut Session,
                     at: egui::Pos2| {
            frame(harness, outliner, s, vec![moved(at)]);
            frame(harness, outliner, s, vec![button(at, true)]);
            frame(harness, outliner, s, vec![button(at, false)]);
        };

        frame(&mut harness, &mut outliner, &mut s, vec![]);
        let first = pos2(150.0, row_y(&s, &NodeRef::card("n1")));
        click(&mut harness, &mut outliner, &mut s, first);
        assert_eq!(s.sel.ids, vec!["n1".to_owned()]);

        // The second click of a double click starts the rename (`OBJ-2`).
        click(&mut harness, &mut outliner, &mut s, first);
        frame(&mut harness, &mut outliner, &mut s, vec![]);
        assert!(outliner.rename.is_some(), "renaming");
        let select_all = Event::Key {
            key: Key::A,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::COMMAND,
        };
        frame(&mut harness, &mut outliner, &mut s, vec![select_all]);
        frame(
            &mut harness,
            &mut outliner,
            &mut s,
            vec![Event::Text("Back".to_owned())],
        );
        frame(&mut harness, &mut outliner, &mut s, vec![key(Key::Enter)]);
        frame(&mut harness, &mut outliner, &mut s, vec![]);
        assert!(outliner.rename.is_none());
        assert_eq!(s.project().card("n1").unwrap().name, "Back");
        assert_eq!(s.editor.undo_len(), 1);

        // The eye of the second card.
        let eye = pos2(30.0, row_y(&s, &NodeRef::card("n7")));
        click(&mut harness, &mut outliner, &mut s, eye);
        assert!(!s.project().card("n7").unwrap().visible);
        assert_eq!(s.sel.ids, vec!["n1".to_owned()], "the eye does not select");

        // Strand n20 dragged onto the custom spline n22 follows it (`OBJ-9`).
        s.set_sel(Some(NodeKind::Strand), vec!["n20".to_owned()], false);
        frame(&mut harness, &mut outliner, &mut s, vec![]);
        let from = pos2(150.0, row_y(&s, &NodeRef::strand("n20")));
        let to = pos2(150.0, row_y(&s, &NodeRef::spline("n22")));
        frame(&mut harness, &mut outliner, &mut s, vec![moved(from)]);
        frame(
            &mut harness,
            &mut outliner,
            &mut s,
            vec![button(from, true)],
        );
        for step in 1..=6 {
            let at = from + (to - from) * (step as f32 / 6.0);
            frame(&mut harness, &mut outliner, &mut s, vec![moved(at)]);
        }
        frame(&mut harness, &mut outliner, &mut s, vec![button(to, false)]);
        frame(&mut harness, &mut outliner, &mut s, vec![]);
        let on_spline: Vec<&str> = s
            .project()
            .spline("n22")
            .unwrap()
            .strands
            .iter()
            .map(|x| x.id.as_str())
            .collect();
        assert_eq!(on_spline, ["n23", "n20"]);
        assert!(s.project().card("n19").unwrap().strands.is_empty());
    }

    /// A preset chip released over a row (`OBJ-11`). Found with a real mouse: the
    /// row lit up, but the release asked for a row payload first, which emptied the slot.
    #[test]
    fn a_preset_dropped_onto_a_row_is_applied() {
        use crate::ui::test_harness::{button, moved, Harness};
        use egui::{pos2, Event};

        let mut harness = Harness::new(282.0, 700.0);
        let mut s = session();
        let mut outliner = CardsOutliner::default();
        let frame = |harness: &mut Harness,
                     outliner: &mut CardsOutliner,
                     s: &mut Session,
                     events: Vec<Event>| {
            harness.frame(events, |ui| {
                let panel = egui::Rect::from_min_size(pos2(0.0, 0.0), egui::vec2(282.0, 700.0));
                ui.scope_builder(egui::UiBuilder::new().max_rect(panel), |ui| {
                    outliner.show(ui, s);
                });
            });
        };
        frame(&mut harness, &mut outliner, &mut s, vec![]);
        let target = pos2(150.0, line_y(row_line(&s, &NodeRef::card("n15"))));
        // The drag begins on a chip of the property tabs, outside this panel.
        let start = pos2(150.0, 690.0);
        frame(&mut harness, &mut outliner, &mut s, vec![moved(start)]);
        frame(
            &mut harness,
            &mut outliner,
            &mut s,
            vec![button(start, true)],
        );
        egui::DragAndDrop::set_payload(&harness.ctx, PresetRef::Color(2));
        frame(&mut harness, &mut outliner, &mut s, vec![moved(target)]);
        frame(
            &mut harness,
            &mut outliner,
            &mut s,
            vec![button(target, false)],
        );
        frame(&mut harness, &mut outliner, &mut s, vec![]);

        let wanted = s.presets.colors[2].v.col_root.clone().expect("root colour");
        let card = s.project().card("n15").unwrap();
        assert!(card.all_strands().count() > 0);
        for strand in card.all_strands() {
            assert_eq!(strand.col_root, wanted, "{}", strand.name);
        }
        assert_eq!(s.editor.undo_len(), 1);
    }

    /// `MAT-1`, `MAT-1a`: bars are section heads; a collapsed one hides its cards; the bar
    /// of the active material ID is marked; card rows know their place.
    #[test]
    fn material_ids_are_bars_above_their_cards() {
        let mut s = session();
        s.add_material();
        let second = s.active_id();
        s.move_cards(vec!["n19".to_owned(), "n25".to_owned()], &second, None);
        let list = lines(&s);
        let bars: Vec<&Bar> = list
            .iter()
            .filter_map(|line| match line {
                Line::Bar(bar) => Some(bar),
                Line::Row(_) => None,
            })
            .collect();
        assert_eq!(bars.len(), 2);
        assert_eq!((bars[0].index, bars[0].count, bars[0].cards), (0, 2, 4));
        assert_eq!((bars[1].name.as_str(), bars[1].cards), ("ID_02", 2));
        assert!(
            !bars[0].active && bars[1].active,
            "the moved cards took the editor along"
        );
        assert_eq!(
            bars[1].texture,
            [4096, 2048],
            "the layout of the active one was copied"
        );
        // The cards of the second bar follow it, at the same level as all cards.
        let at = bar_line(&s, &second);
        let Line::Row(first_card) = &list[at + 1] else {
            panic!("a card row follows the bar");
        };
        assert_eq!(first_card.node, NodeRef::card("n19"));
        assert_eq!(first_card.level, 0);
        assert_eq!(first_card.place, Some((second.clone(), 0)));
        // n2 is a strand of the first card, which is open in the sample.
        let strand = all_rows(&s)
            .into_iter()
            .find(|row| row.node == NodeRef::strand("n2"))
            .expect("strand row");
        assert_eq!(
            (strand.level, strand.place),
            (1, None),
            "no deeper than before"
        );

        // Collapsed: only the bar remains.
        let before = lines(&s).len();
        s.editor.set_material_open(&second, false);
        let folded = lines(&s);
        assert!(folded.len() < before);
        assert!(matches!(folded.last(), Some(Line::Bar(bar)) if bar.id == second && !bar.open));
    }

    /// The bars with the mouse: click activates, the twisty folds, a double click renames,
    /// a card dragged onto a bar changes its material ID, a bar dragged onto another one
    /// changes the order.
    #[test]
    fn bars_activate_rename_fold_and_take_cards() {
        use crate::ui::test_harness::{button, key, moved, Harness};
        use egui::{pos2, Event, Key, Modifiers};

        let mut harness = Harness::new(282.0, 900.0);
        let mut s = session();
        s.add_material();
        let second = s.active_id();
        let first = s.project().materials[0].id.clone();
        let mut outliner = CardsOutliner::default();
        let frame = |harness: &mut Harness,
                     outliner: &mut CardsOutliner,
                     s: &mut Session,
                     events: Vec<Event>| {
            harness.frame(events, |ui| {
                let panel = egui::Rect::from_min_size(pos2(0.0, 0.0), egui::vec2(282.0, 900.0));
                ui.scope_builder(egui::UiBuilder::new().max_rect(panel), |ui| {
                    outliner.show(ui, s);
                });
            });
        };
        let click = |harness: &mut Harness,
                     outliner: &mut CardsOutliner,
                     s: &mut Session,
                     at: egui::Pos2| {
            frame(harness, outliner, s, vec![moved(at)]);
            frame(harness, outliner, s, vec![button(at, true)]);
            frame(harness, outliner, s, vec![button(at, false)]);
        };
        let drag = |harness: &mut Harness,
                    outliner: &mut CardsOutliner,
                    s: &mut Session,
                    from: egui::Pos2,
                    to: egui::Pos2| {
            frame(harness, outliner, s, vec![moved(from)]);
            frame(harness, outliner, s, vec![button(from, true)]);
            for step in 1..=6 {
                let at = from + (to - from) * (step as f32 / 6.0);
                frame(harness, outliner, s, vec![moved(at)]);
            }
            frame(harness, outliner, s, vec![button(to, false)]);
            frame(harness, outliner, s, vec![]);
        };
        frame(&mut harness, &mut outliner, &mut s, vec![]);

        // A click on the bar of the first material ID makes it the active one.
        assert_eq!(s.active_id(), second);
        let bar_first = pos2(120.0, line_y(bar_line(&s, &first)));
        click(&mut harness, &mut outliner, &mut s, bar_first);
        assert_eq!(s.active_id(), first);
        assert_eq!(s.editor.undo_len(), 1, "activating is no undo step");

        // The twisty folds the section and does not activate.
        let bar_second = pos2(120.0, line_y(bar_line(&s, &second)));
        let twisty = pos2(12.0, bar_second.y);
        click(&mut harness, &mut outliner, &mut s, twisty);
        assert!(!s.project().material(&second).unwrap().open);
        assert_eq!(s.active_id(), first);
        click(&mut harness, &mut outliner, &mut s, twisty);
        assert!(s.project().material(&second).unwrap().open);

        // A card dragged onto the bar of the second material ID moves there (`MAT-2`).
        let card = pos2(150.0, line_y(row_line(&s, &NodeRef::card("n19"))));
        let bar_second = pos2(120.0, line_y(bar_line(&s, &second)));
        drag(&mut harness, &mut outliner, &mut s, card, bar_second);
        assert_eq!(s.project().material_of(&NodeRef::card("n19")), Some(1));
        assert_eq!(s.active_id(), second, "the editor follows the card");
        assert_eq!(s.sel.ids, vec!["n19".to_owned()]);
        assert_eq!(s.editor.undo_len(), 2);
        // Dragged onto a card of the first material ID it lands in front of that card.
        let card = pos2(150.0, line_y(row_line(&s, &NodeRef::card("n19"))));
        let target = pos2(150.0, line_y(row_line(&s, &NodeRef::card("n7"))));
        drag(&mut harness, &mut outliner, &mut s, card, target);
        let ids: Vec<&str> = s.project().materials[0]
            .cards
            .iter()
            .map(|c| c.id.as_str())
            .collect();
        assert_eq!(ids, ["n1", "n19", "n7", "n15", "n25", "n29"]);
        s.undo();
        s.undo();
        assert_eq!(s.project().material_of(&NodeRef::card("n19")), Some(0));

        // The second click of a double click starts renaming the bar (`MAT-1`). A moment
        // passes first: egui would count a third click within 0.6 s as a triple click.
        harness.frame_after(1.0, vec![], |ui| {
            let panel = egui::Rect::from_min_size(pos2(0.0, 0.0), egui::vec2(282.0, 900.0));
            ui.scope_builder(egui::UiBuilder::new().max_rect(panel), |ui| {
                outliner.show(ui, &mut s);
            });
        });
        let bar_second = pos2(120.0, line_y(bar_line(&s, &second)));
        click(&mut harness, &mut outliner, &mut s, bar_second);
        click(&mut harness, &mut outliner, &mut s, bar_second);
        frame(&mut harness, &mut outliner, &mut s, vec![]);
        assert!(
            matches!(&outliner.rename, Some(r) if r.target == RenameTarget::Material),
            "renaming the material ID"
        );
        let select_all = Event::Key {
            key: Key::A,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::COMMAND,
        };
        frame(&mut harness, &mut outliner, &mut s, vec![select_all]);
        frame(
            &mut harness,
            &mut outliner,
            &mut s,
            vec![Event::Text("Fringe".to_owned())],
        );
        frame(&mut harness, &mut outliner, &mut s, vec![key(Key::Enter)]);
        frame(&mut harness, &mut outliner, &mut s, vec![]);
        assert!(outliner.rename.is_none());
        assert_eq!(s.project().material(&second).unwrap().name, "Fringe");

        // A bar dragged onto the other bar takes its place.
        let from = pos2(120.0, line_y(bar_line(&s, &second)));
        let to = pos2(120.0, line_y(bar_line(&s, &first)));
        drag(&mut harness, &mut outliner, &mut s, from, to);
        assert_eq!(s.project().materials[0].id, second);
        assert_eq!(s.project().materials[1].id, first);
    }

    /// The gear opens the layout of its material ID (`MAT-3`): the ratio buttons act on
    /// that material ID only.
    #[test]
    fn the_gear_sets_the_layout_of_its_material_id() {
        use crate::ui::test_harness::{button, moved, Harness};
        use egui::{pos2, Event};

        let mut harness = Harness::new(282.0, 700.0);
        let mut s = session();
        s.add_material();
        let second = s.active_id();
        let mut outliner = CardsOutliner::default();
        let frame = |harness: &mut Harness,
                     outliner: &mut CardsOutliner,
                     s: &mut Session,
                     events: Vec<Event>| {
            harness.frame(events, |ui| {
                let panel = egui::Rect::from_min_size(pos2(0.0, 0.0), egui::vec2(282.0, 700.0));
                ui.scope_builder(egui::UiBuilder::new().max_rect(panel), |ui| {
                    outliner.show(ui, s);
                });
            });
        };
        frame(&mut harness, &mut outliner, &mut s, vec![]);
        // The gear sits 13 points in from the right edge of the bar.
        let gear = pos2(282.0 - 13.0, line_y(bar_line(&s, &second)));
        frame(&mut harness, &mut outliner, &mut s, vec![moved(gear)]);
        frame(
            &mut harness,
            &mut outliner,
            &mut s,
            vec![button(gear, true)],
        );
        frame(
            &mut harness,
            &mut outliner,
            &mut s,
            vec![button(gear, false)],
        );
        frame(&mut harness, &mut outliner, &mut s, vec![]);
        assert_eq!(
            s.active_id(),
            second,
            "the gear does not change the active one"
        );
        assert_eq!(s.project().material(&second).unwrap().ratio, 2.0);

        // The menu is open: its actions arrive as for any other click. What the buttons
        // do is the same call the test makes here directly.
        let mut actions = Vec::new();
        let list = lines(&s);
        let Some(Line::Bar(bar)) = list
            .iter()
            .find(|line| matches!(line, Line::Bar(bar) if bar.id == second))
        else {
            panic!("the bar");
        };
        harness.frame(vec![], |ui| gear_menu(ui, bar, &mut actions));
        assert!(actions.is_empty(), "drawing the menu changes nothing");
        s.set_material_layout(&second, "ratio", 4);
        s.set_material_layout(&second, "orient", "v");
        assert_eq!(s.project().material(&second).unwrap().size(), [1.0, 4.0]);
        assert_eq!(
            s.project().materials[0].size(),
            [2.0, 1.0],
            "the other one stays"
        );
        assert_eq!(s.editor.undo_len(), 3);
        s.undo();
        assert_eq!(s.project().material(&second).unwrap().size(), [4.0, 1.0]);
    }
}
