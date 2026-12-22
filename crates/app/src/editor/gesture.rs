//! Pointer interaction of the UV work area as a state machine without egui.
//!
//! The work area feeds it pointer positions (screen points and document units) and
//! modifier keys; it changes selection and project through the [`Session`]. Because nothing
//! here needs a window, every drag is testable (`gesture_tests.rs`).
//!
//! Ported from the `pointerdown` / `pointermove` / `pointerup` / `dblclick` handlers of the
//! mockup's `uvCv` and from `splDown`. One drag is one undo step: the first movement
//! opens a gesture of the editor, every further movement returns to the state at the start
//! (`restart_gesture`) and applies commands with the total movement, releasing the button
//! closes the gesture.

use fhs_core::commands::{CardFrame, Props, StrandBox};
use fhs_core::geom::{self, Aabb, BoxFrame, Edge, Vec2, MIN_BOX_SIZE};
use fhs_core::pick::{self, SplineHitKind};
use fhs_core::snap::{self, Guide, SnapTargets};
use fhs_core::spline::{self, CurvePoint, Handle, SplineSamples};
use fhs_core::{Command, NodeKind, SplinePoint};
use serde_json::json;

use crate::session::{Mode, Session, Tool};

/// Pointer movement below this many points is a click, not a drag.
const DRAG_THRESHOLD: f64 = 3.0;
/// Pick tolerance for edges, points and curves, in points.
const PICK_TOLERANCE: f64 = 7.0;
/// Snap distance, in points.
const SNAP_TOLERANCE: f64 = 8.0;
/// Horizontal pointer travel, in points, that scales tangents by the factor e.
const TANGENT_SCALE_TRAVEL: f64 = 120.0;

/// Pointer state of one event.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pointer {
    /// Position in points, relative to the work area.
    pub screen: Vec2,
    /// The same position in document units.
    pub doc: Vec2,
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
}

impl Pointer {
    #[cfg(test)]
    pub fn at(screen: Vec2, doc: Vec2) -> Self {
        Self {
            screen,
            doc,
            ctrl: false,
            shift: false,
            alt: false,
        }
    }

    /// Ctrl or Shift: add to or remove from the selection.
    fn add(&self) -> bool {
        self.ctrl || self.shift
    }
}

/// What the gestures need to know about the view and the scene.
#[derive(Clone, Copy, Debug)]
pub struct Env<'a> {
    /// Points per document unit (the zoom).
    pub scale: f64,
    /// Snap candidates from the UVs of the selected meshes, in document units. A point
    /// with one coordinate that is not finite only offers the other one.
    pub uv_points: &'a [Vec2],
}

impl Env<'_> {
    fn pick_tolerance(&self) -> f64 {
        PICK_TOLERANCE / self.scale
    }

    fn snap_tolerance(&self) -> f64 {
        SNAP_TOLERANCE / self.scale
    }
}

/// Cursor the work area should show.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cursor {
    Default,
    Move,
    Pointer,
    Rotate,
    Scale,
    ResizeHorizontal,
    ResizeVertical,
}

/// The edge under the pointer while the Edit tool is active: of one entry or of the common
/// frame of several cards.
#[derive(Clone, Debug, PartialEq)]
pub struct HoverEdge {
    /// `None`: the common frame of the selected cards.
    pub id: Option<String>,
    pub edge: Edge,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DragKind {
    Marquee,
    Move,
    Rotate,
    Scale,
    Edge(Edge),
    GroupEdge(Edge),
    /// Selected points of a custom spline follow the pointer.
    SplinePoints,
    SplineHandle(usize, Handle),
    /// E / R with points selected: rotate or scale their tangents.
    SplineTangents,
    SplineMove,
    /// E / R without points: rotate or scale whole splines.
    SplineTransform,
    SplineEmpty,
}

impl DragKind {
    fn is_spline(self) -> bool {
        matches!(
            self,
            DragKind::SplinePoints
                | DragKind::SplineHandle(..)
                | DragKind::SplineTangents
                | DragKind::SplineMove
                | DragKind::SplineTransform
                | DragKind::SplineEmpty
        )
    }

    /// Kinds that change the project and therefore open a gesture of the editor.
    fn edits(self) -> bool {
        !matches!(self, DragKind::Marquee | DragKind::SplineEmpty)
    }
}

/// Placement of a strand on a custom spline at the start of the drag.
#[derive(Clone, Debug)]
struct OnSpline {
    pos: f64,
    off_v: f64,
    spread: f64,
    length: f64,
    /// Curve point nearest to where the drag started.
    grab: CurvePoint,
    total: f64,
}

/// A selected card or strand at the start of the drag.
#[derive(Clone, Debug)]
struct Item {
    id: String,
    /// The card itself, or the card of the strand.
    card: BoxFrame,
    /// Cards: the frame in the document. Strands: the box in card-local units.
    orig: BoxFrame,
    is_card: bool,
    /// -1 for strands in a mirrored card: their rotation runs the other way on screen.
    sign: f64,
    amp_k: f64,
    on_spline: Option<OnSpline>,
}

impl Item {
    /// Centre in document units.
    fn centre(&self) -> Vec2 {
        if self.is_card {
            [self.orig.cx, self.orig.cy]
        } else {
            self.card
                .local_units_to_parent([self.orig.cx, self.orig.cy])
        }
    }

    /// A vector of the document in the space the item lives in.
    fn local(&self, delta: Vec2) -> Vec2 {
        if self.is_card {
            delta
        } else {
            self.card.delta_from_parent(delta[0], delta[1])
        }
    }
}

/// A custom spline at the start of the drag.
#[derive(Clone, Debug)]
struct SplineItem {
    id: String,
    card: BoxFrame,
    orig: Vec<SplinePoint>,
}

#[derive(Clone, Debug)]
struct Drag {
    kind: DragKind,
    start: Pointer,
    moved: bool,
    items: Vec<Item>,
    /// Index of the primary item in `items`.
    prim: usize,
    /// Common frame of several cards.
    group: Option<BoxFrame>,
    /// The pressed entry was already selected.
    was: bool,
    add: bool,
    /// Everything under the pointer when the button went down, front to back.
    cand: Vec<String>,
    id: Option<String>,
    /// The drag started in empty space (Rotation and Scale work from anywhere).
    miss: bool,
    /// Marquee: the selection it extends, and its current corner on screen.
    base: Vec<String>,
    corner: Option<Vec2>,
    splines: Vec<SplineItem>,
    /// Index of the point a spline drag refers to.
    point: Option<usize>,
    /// The reference direction of a tangent rotation was taken (see `SplineTangents`).
    referenced: bool,
}

impl Drag {
    fn new(kind: DragKind, start: Pointer) -> Self {
        Self {
            kind,
            start,
            moved: false,
            items: Vec::new(),
            prim: 0,
            group: None,
            was: false,
            add: false,
            cand: Vec::new(),
            id: None,
            miss: false,
            base: Vec::new(),
            corner: None,
            splines: Vec::new(),
            point: None,
            referenced: false,
        }
    }
}

/// State of the pointer interaction between two frames.
#[derive(Default)]
pub struct Gestures {
    drag: Option<Drag>,
    /// Snap lines of the running drag (`UV-7`).
    pub guides: Vec<Guide>,
    /// Edge under the pointer (Edit tool), for the highlight.
    pub hover_edge: Option<HoverEdge>,
}

fn toggle<T: PartialEq + Clone>(list: &[T], value: &T) -> Vec<T> {
    if list.contains(value) {
        list.iter().filter(|v| *v != value).cloned().collect()
    } else {
        let mut out = list.to_vec();
        out.push(value.clone());
        out
    }
}

fn distance(a: Vec2, b: Vec2) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

fn angle_about(centre: Vec2, p: Vec2) -> f64 {
    (p[1] - centre[1]).atan2(p[0] - centre[0])
}

fn snap_targets(session: &Session, env: &Env<'_>) -> SnapTargets {
    let border = session.snap_border.then(|| session.material().size());
    let uv = if session.snap_uv { env.uv_points } else { &[] };
    SnapTargets::new(border, uv)
}

/// The selected cards or strands as drag items. Other selections have none.
fn selected_items(session: &Session, grab: Vec2) -> Vec<Item> {
    let project = session.material();
    match session.sel.kind {
        Some(NodeKind::Card) => session
            .sel
            .ids
            .iter()
            .filter_map(|id| project.card(id))
            .map(|card| Item {
                id: card.id.clone(),
                card: card.frame(),
                orig: card.frame(),
                is_card: true,
                sign: 1.0,
                amp_k: 1.0,
                on_spline: None,
            })
            .collect(),
        Some(NodeKind::Strand) => session
            .sel
            .ids
            .iter()
            .filter_map(|id| {
                let loc = project.find_strand(id)?;
                let card = &project.cards[loc.card];
                let strand = project.strand_at(loc);
                let frame = card.frame();
                let (orig, on_spline) = match loc.spline {
                    None => (geom::strand_box(card, strand), None),
                    Some(si) => {
                        let samples = pick::sample_spline(card, &card.splines[si]);
                        let outline = samples.strand_outline(card.w, strand);
                        let bounds = Aabb::from_points(outline);
                        let nearest = samples.nearest(frame.to_local_units(grab));
                        let mut b = bounds.to_frame();
                        b.w = b.w.max(1e-4);
                        b.h = b.h.max(1e-4);
                        (
                            b,
                            Some(OnSpline {
                                pos: strand.pos,
                                off_v: strand.off_v,
                                spread: strand.spread,
                                length: strand.length,
                                grab: samples.at(nearest.arc),
                                total: samples.total,
                            }),
                        )
                    }
                };
                Some(Item {
                    id: strand.id.clone(),
                    card: frame,
                    orig,
                    is_card: false,
                    sign: if card.mirror { -1.0 } else { 1.0 },
                    amp_k: strand.amp_k,
                    on_spline,
                })
            })
            .collect(),
        _ => Vec::new(),
    }
}

fn spline_item(session: &Session, id: &str) -> Option<SplineItem> {
    let project = session.material();
    let loc = project.find_spline(id)?;
    let card = &project.cards[loc.card];
    Some(SplineItem {
        id: id.to_owned(),
        card: card.frame(),
        orig: card.splines[loc.index].pts.clone(),
    })
}

/// Applies a command inside the running gesture. A command that fails (a box that would
/// become too small, for example) simply leaves that movement out.
fn run(session: &mut Session, cmd: Command) {
    if let Err(error) = session.editor.apply(&cmd) {
        log::debug!("drag step skipped: {error}");
    }
}

impl Gestures {
    pub fn is_dragging(&self) -> bool {
        self.drag.is_some()
    }

    /// The marquee rectangle on screen while one is being dragged.
    pub fn marquee(&self) -> Option<(Vec2, Vec2)> {
        let drag = self.drag.as_ref()?;
        match (drag.kind, drag.corner) {
            (DragKind::Marquee, Some(corner)) => Some((drag.start.screen, corner)),
            _ => None,
        }
    }

    /// Ends a running drag and discards what it changed (Esc).
    pub fn cancel(&mut self, session: &mut Session) {
        if let Some(drag) = self.drag.take() {
            if drag.moved && drag.kind.edits() {
                session.editor.cancel_gesture();
            }
            if drag.kind == DragKind::Marquee {
                session.set_sel_raw(session.mode.kind(), drag.base);
            }
            session.fix_sel();
        }
        self.guides.clear();
    }

    fn start(&mut self, session: &Session, kind: DragKind, p: &Pointer, prim: Option<&str>) {
        let mut drag = Drag::new(kind, *p);
        drag.items = selected_items(session, p.doc);
        drag.prim = prim
            .and_then(|id| drag.items.iter().position(|item| item.id == id))
            .unwrap_or(drag.items.len().saturating_sub(1));
        if session.mode == Mode::Card && drag.items.len() > 1 {
            let frames: Vec<BoxFrame> = drag.items.iter().map(|item| item.orig).collect();
            drag.group = Some(geom::group_box_of_frames(&frames));
        }
        self.drag = Some(drag);
    }

    /// Left button pressed on the work area.
    pub fn pointer_down(&mut self, session: &mut Session, p: &Pointer, env: &Env<'_>) {
        self.guides.clear();
        self.hover_edge = None;
        if session.mode == Mode::Spline {
            self.spline_down(session, p, env);
            return;
        }
        let kind = session.mode.kind();
        let tol = env.pick_tolerance();
        let item_ids: Vec<String> = match session.sel.kind {
            Some(NodeKind::Card | NodeKind::Strand) => session.sel.ids.clone(),
            _ => Vec::new(),
        };
        if session.tool == Tool::Edit {
            if kind == NodeKind::Card && item_ids.len() > 1 {
                // Several cards: one common frame (`UV-8`).
                let frames: Vec<BoxFrame> = item_ids
                    .iter()
                    .filter_map(|id| session.material().card(id))
                    .map(|c| c.frame())
                    .collect();
                let group = geom::group_box_of_frames(&frames);
                if let Some(edge) = group.hit_edge(p.doc, tol) {
                    self.start(session, DragKind::GroupEdge(edge), p, None);
                    return;
                }
            } else if let Some((id, edge)) =
                pick::edge_at(session.material(), kind, &item_ids, p.doc, tol)
            {
                self.start(session, DragKind::Edge(edge), p, Some(&id));
                return;
            }
        }
        let cand = pick::pick_at(session.material(), p.doc, kind);
        if cand.is_empty() {
            if matches!(session.tool, Tool::Rotate | Tool::Scale)
                && !item_ids.is_empty()
                && !p.add()
            {
                let drag_kind = if session.tool == Tool::Rotate {
                    DragKind::Rotate
                } else {
                    DragKind::Scale
                };
                self.start(session, drag_kind, p, None);
                if let Some(drag) = &mut self.drag {
                    drag.miss = true;
                }
                return;
            }
            let mut drag = Drag::new(DragKind::Marquee, *p);
            drag.add = p.add();
            if p.add() {
                drag.base = session.sel.ids_of(kind).to_vec();
            }
            self.drag = Some(drag);
            return;
        }
        let current: Vec<String> = session.sel.ids_of(kind).to_vec();
        let hit = cand.iter().find(|id| current.contains(id)).cloned();
        let was = hit.is_some();
        let id = hit.unwrap_or_else(|| cand[0].clone());
        if !was {
            let ids = if p.add() {
                let mut ids = current;
                ids.push(id.clone());
                ids
            } else {
                vec![id.clone()]
            };
            session.set_sel(Some(kind), ids, false);
        }
        let drag_kind = match session.tool {
            Tool::Rotate => DragKind::Rotate,
            Tool::Scale => DragKind::Scale,
            _ => DragKind::Move,
        };
        self.start(session, drag_kind, p, Some(&id));
        if let Some(drag) = &mut self.drag {
            drag.was = was;
            drag.add = p.add();
            drag.cand = cand;
            drag.id = Some(id);
        }
    }

    /// Spline mode (3): points, tangent handles and whole splines (`OBJ-8`).
    fn spline_down(&mut self, session: &mut Session, p: &Pointer, env: &Env<'_>) {
        let primary = session.prim_spline();
        let hit = pick::spline_hit(
            session.material(),
            primary.as_deref(),
            p.doc,
            env.pick_tolerance(),
        );
        let transform = matches!(session.tool, Tool::Rotate | Tool::Scale);
        let tangents_or_transform = |session: &Session| {
            if session.pts.is_empty() {
                DragKind::SplineTransform
            } else {
                DragKind::SplineTangents
            }
        };
        let single = |session: &Session, kind: DragKind, id: &str| -> Option<Drag> {
            let mut drag = Drag::new(kind, *p);
            drag.splines = vec![spline_item(session, id)?];
            Some(drag)
        };
        match hit {
            Some(h) => match h.kind {
                SplineHitKind::HandleIn(i) | SplineHitKind::HandleOut(i) => {
                    let which = if matches!(h.kind, SplineHitKind::HandleIn(_)) {
                        Handle::In
                    } else {
                        Handle::Out
                    };
                    self.drag = single(session, DragKind::SplineHandle(i, which), &h.spline_id);
                    if let Some(drag) = &mut self.drag {
                        drag.point = Some(i);
                    }
                }
                SplineHitKind::Point(i) => {
                    let was = session.pts.contains(&i);
                    session.pts = if p.add() {
                        toggle(&session.pts, &i)
                    } else if was {
                        // Stays selected and becomes the primary point.
                        let mut pts: Vec<usize> =
                            session.pts.iter().copied().filter(|x| *x != i).collect();
                        pts.push(i);
                        pts
                    } else {
                        vec![i]
                    };
                    let kind = if transform {
                        DragKind::SplineTangents
                    } else {
                        DragKind::SplinePoints
                    };
                    self.drag = single(session, kind, &h.spline_id);
                    if let Some(drag) = &mut self.drag {
                        drag.point = Some(i);
                        drag.was = was;
                        drag.add = p.add();
                    }
                }
                SplineHitKind::Curve(_) => {
                    let current: Vec<String> = session.sel.ids_of(NodeKind::Spline).to_vec();
                    if !current.contains(&h.spline_id) {
                        let ids = if p.add() {
                            let mut ids = current;
                            ids.push(h.spline_id.clone());
                            ids
                        } else {
                            vec![h.spline_id.clone()]
                        };
                        session.set_sel(Some(NodeKind::Spline), ids, false);
                    }
                    let kind = if transform {
                        tangents_or_transform(session)
                    } else {
                        DragKind::SplineMove
                    };
                    let mut drag = Drag::new(kind, *p);
                    drag.point = session.pts.last().copied();
                    drag.splines = if kind == DragKind::SplineTangents {
                        // Tangents belong to the points of the primary spline.
                        session
                            .prim_spline()
                            .and_then(|id| spline_item(session, &id))
                            .into_iter()
                            .collect()
                    } else {
                        session
                            .sel_splines()
                            .iter()
                            .filter_map(|id| spline_item(session, id))
                            .collect()
                    };
                    self.drag = Some(drag);
                }
            },
            None => {
                if let (Some(id), true) = (&primary, p.ctrl) {
                    // Ctrl+click: append a point at the tip.
                    let Some(item) = spline_item(session, id) else {
                        return;
                    };
                    let [u, v] = item.card.from_parent(p.doc);
                    let cmd = Command::SplineAppendPoint {
                        id: id.clone(),
                        u,
                        v,
                    };
                    if session.apply(&cmd) {
                        session.pts = vec![item.orig.len()];
                    }
                    return;
                }
                if let (Some(id), true) = (&primary, transform) {
                    self.drag = single(session, tangents_or_transform(session), id);
                    if let Some(drag) = &mut self.drag {
                        drag.point = session.pts.last().copied();
                        drag.miss = true;
                    }
                    return;
                }
                self.drag = Some(Drag::new(DragKind::SplineEmpty, *p));
            }
        }
    }

    /// Pointer moved while the left button is down.
    pub fn pointer_move(&mut self, session: &mut Session, p: &Pointer, env: &Env<'_>) {
        let Some(drag) = &mut self.drag else { return };
        if !drag.moved {
            if distance(p.screen, drag.start.screen) < DRAG_THRESHOLD {
                return;
            }
            drag.moved = true;
            if drag.kind.edits() {
                session.editor.begin_gesture();
            }
        }
        self.guides.clear();
        if drag.kind == DragKind::Marquee {
            drag.corner = Some(p.screen);
            let (a, b) = (drag.start.doc, p.doc);
            let rect = Aabb::from_points([a, b]);
            let kind = session.mode.kind();
            let mut ids = drag.base.clone();
            ids.extend(pick::ids_in_rect(session.material(), kind, &rect));
            session.set_sel_raw(kind, ids);
            return;
        }
        if !drag.kind.edits() {
            return;
        }
        // Every step starts from the project as it was when the drag began.
        session.editor.restart_gesture();
        let delta = [p.doc[0] - drag.start.doc[0], p.doc[1] - drag.start.doc[1]];
        let guides = match drag.kind {
            DragKind::Move => move_items(session, drag, delta, env),
            DragKind::Rotate => {
                rotate_items(session, drag, p);
                Vec::new()
            }
            DragKind::Scale => {
                scale_items(session, drag, p);
                Vec::new()
            }
            DragKind::Edge(edge) => drag_edge(session, drag, edge, delta, p, env),
            DragKind::GroupEdge(edge) => drag_group_edge(session, drag, edge, delta, p, env),
            DragKind::SplinePoints => {
                move_points(session, drag, delta);
                Vec::new()
            }
            DragKind::SplineHandle(i, which) => {
                drag_handle(session, drag, i, which, delta, p);
                Vec::new()
            }
            DragKind::SplineTangents => {
                transform_tangents(session, drag, p, env);
                Vec::new()
            }
            DragKind::SplineMove => {
                move_splines(session, drag, delta);
                Vec::new()
            }
            DragKind::SplineTransform => {
                transform_splines(session, drag, p);
                Vec::new()
            }
            DragKind::Marquee | DragKind::SplineEmpty => Vec::new(),
        };
        self.guides = guides;
    }

    /// Left button released.
    pub fn pointer_up(&mut self, session: &mut Session) {
        let Some(drag) = self.drag.take() else { return };
        self.guides.clear();
        if drag.moved && drag.kind.edits() {
            session.editor.end_gesture();
        }
        if drag.kind.is_spline() {
            if !drag.moved {
                if drag.kind == DragKind::SplineEmpty || drag.miss {
                    if session.pts.is_empty() {
                        session.clear_sel();
                    } else {
                        session.pts.clear();
                    }
                } else if drag.kind == DragKind::SplinePoints
                    && drag.was
                    && !drag.add
                    && session.pts.len() > 1
                {
                    // Click on one of several selected points reduces to that point.
                    session.pts = drag.point.into_iter().collect();
                }
            }
            session.fix_sel();
            return;
        }
        let kind = session.mode.kind();
        if drag.kind == DragKind::Marquee {
            if drag.moved {
                let ids = session.sel.ids_of(kind).to_vec();
                session.set_sel(Some(kind), ids, false);
            } else if !drag.add {
                session.clear_sel();
            }
        } else if !drag.moved {
            if drag.miss {
                session.clear_sel();
            } else if let (true, Some(id)) = (drag.was, &drag.id) {
                let current = session.sel.ids.clone();
                let sel_kind = session.sel.kind;
                if drag.add {
                    // Ctrl+click on a selected entry removes it.
                    let ids = current.into_iter().filter(|i| i != id).collect();
                    session.set_sel(sel_kind, ids, false);
                } else if current.len() > 1 {
                    session.set_sel(sel_kind, vec![id.clone()], false);
                } else if drag.cand.len() > 1 {
                    // Click on the same spot again: the next entry underneath (`UV-5`).
                    let at = drag.cand.iter().position(|c| c == id).unwrap_or(0);
                    let next = drag.cand[(at + 1) % drag.cand.len()].clone();
                    session.set_sel(sel_kind, vec![next], false);
                }
            }
        }
        session.fix_sel();
    }

    /// Double click: in spline mode it inserts a point into the primary spline without
    /// changing its shape.
    pub fn double_click(&mut self, session: &mut Session, p: &Pointer, env: &Env<'_>) {
        if session.mode != Mode::Spline {
            return;
        }
        let Some(primary) = session.prim_spline() else {
            return;
        };
        let hit = pick::spline_hit(
            session.material(),
            Some(&primary),
            p.doc,
            env.pick_tolerance(),
        );
        let Some(hit) = hit else { return };
        let SplineHitKind::Curve(nearest) = hit.kind else {
            return;
        };
        if hit.spline_id != primary {
            return;
        }
        let cmd = Command::SplineInsertPoint {
            id: primary,
            seg: nearest.seg,
            t: nearest.t,
        };
        if session.apply(&cmd) {
            session.pts = vec![nearest.seg + 1];
        }
    }

    /// Pointer over the work area without a button: cursor and edge highlight.
    pub fn hover(&mut self, session: &Session, p: &Pointer, env: &Env<'_>) -> Cursor {
        if self.drag.is_some() {
            return Cursor::Default;
        }
        let tol = env.pick_tolerance();
        if session.mode == Mode::Spline {
            self.hover_edge = None;
            let primary = session.prim_spline();
            return match pick::spline_hit(session.material(), primary.as_deref(), p.doc, tol) {
                Some(hit) => match hit.kind {
                    SplineHitKind::Curve(_) => Cursor::Move,
                    _ => Cursor::Pointer,
                },
                None => Cursor::Default,
            };
        }
        let kind = session.mode.kind();
        let mut edge = None;
        let mut cursor = Cursor::Default;
        if session.tool == Tool::Edit {
            let ids: Vec<String> = match session.sel.kind {
                Some(NodeKind::Card | NodeKind::Strand) => session.sel.ids.clone(),
                _ => Vec::new(),
            };
            if kind == NodeKind::Card && ids.len() > 1 {
                let frames: Vec<BoxFrame> = ids
                    .iter()
                    .filter_map(|id| session.material().card(id))
                    .map(|c| c.frame())
                    .collect();
                if let Some(e) = geom::group_box_of_frames(&frames).hit_edge(p.doc, tol) {
                    cursor = if e.is_lateral() {
                        Cursor::ResizeHorizontal
                    } else {
                        Cursor::ResizeVertical
                    };
                    edge = Some(HoverEdge { id: None, edge: e });
                }
            } else if let Some((id, e)) = pick::edge_at(session.material(), kind, &ids, p.doc, tol)
            {
                // Direction of the edge normal on screen decides the cursor.
                let normal = edge_normal_in_doc(session, kind, &id, e);
                cursor = if normal[0].abs() > normal[1].abs() {
                    Cursor::ResizeHorizontal
                } else {
                    Cursor::ResizeVertical
                };
                edge = Some(HoverEdge {
                    id: Some(id),
                    edge: e,
                });
            }
        }
        if edge.is_none() && !pick::pick_at(session.material(), p.doc, kind).is_empty() {
            cursor = match session.tool {
                Tool::Rotate => Cursor::Rotate,
                Tool::Scale => Cursor::Scale,
                _ => Cursor::Move,
            };
        }
        self.hover_edge = edge;
        cursor
    }
}

fn edge_normal_in_doc(session: &Session, kind: NodeKind, id: &str, edge: Edge) -> Vec2 {
    let project = session.material();
    let [lx, ly] = edge.dir();
    match kind {
        NodeKind::Card => project
            .card(id)
            .map(|c| c.frame().delta_to_parent(lx, ly))
            .unwrap_or([lx, ly]),
        _ => project
            .find_strand(id)
            .map(|loc| {
                let card = &project.cards[loc.card];
                let n = geom::strand_box(card, project.strand_at(loc)).delta_to_parent(lx, ly);
                card.frame().delta_to_parent(n[0], n[1])
            })
            .unwrap_or([lx, ly]),
    }
}

fn strand_boxes(boxes: Vec<StrandBox>, clamp: bool) -> Option<Command> {
    (!boxes.is_empty()).then_some(Command::StrandSetBoxes {
        boxes,
        clamp_to_card: clamp,
    })
}

fn card_frames(frames: Vec<CardFrame>) -> Option<Command> {
    (!frames.is_empty()).then_some(Command::CardTransform { frames })
}

fn strand_props(id: &str, props: serde_json::Value) -> Command {
    let props: Props = props.as_object().cloned().unwrap_or_default();
    Command::StrandSet {
        ids: vec![id.to_owned()],
        props,
        clamp_to_card: false,
    }
}

/// Location (W) and plain dragging (`UV-6`). Cards snap with the primary card (`UV-7`).
fn move_items(session: &mut Session, drag: &Drag, delta: Vec2, env: &Env<'_>) -> Vec<Guide> {
    let Some(prim) = drag.items.get(drag.prim) else {
        return Vec::new();
    };
    let mut delta = delta;
    let mut guides = Vec::new();
    if prim.is_card {
        let targets = snap_targets(session, env);
        if !targets.is_empty() {
            (delta, guides) =
                snap::snap_card_move(&prim.orig, delta, &targets, env.snap_tolerance());
        }
    }
    let mut frames = Vec::new();
    let mut boxes = Vec::new();
    let mut on_splines = Vec::new();
    for item in &drag.items {
        let [lx, ly] = item.local(delta);
        if let Some(sp) = &item.on_spline {
            let (pos, off_v) = spline::move_strand_on_spline(
                item.card.w,
                sp.total,
                &sp.grab,
                sp.pos,
                sp.off_v,
                [lx, ly],
            );
            on_splines.push(strand_props(&item.id, json!({ "pos": pos, "offV": off_v })));
            continue;
        }
        let frame = BoxFrame {
            cx: item.orig.cx + lx,
            cy: item.orig.cy + ly,
            ..item.orig
        };
        if item.is_card {
            frames.push(CardFrame {
                id: item.id.clone(),
                frame,
            });
        } else {
            boxes.push(StrandBox {
                id: item.id.clone(),
                frame,
                amp_k: None,
            });
        }
    }
    let clamp = session.snap_border;
    for cmd in card_frames(frames)
        .into_iter()
        .chain(strand_boxes(boxes, clamp))
        .chain(on_splines)
    {
        run(session, cmd);
    }
    guides
}

/// Rotation (E): every item about its own centre (`UV-9`), by the angle the primary item
/// turns. 5° snapping applies to the angle of the primary item; Ctrl inverts it.
fn rotate_items(session: &mut Session, drag: &Drag, p: &Pointer) {
    let Some(prim) = drag.items.get(drag.prim) else {
        return;
    };
    let centre = prim.centre();
    let turned = geom::rotation_delta(centre, drag.start.doc, p.doc);
    let mut rot = prim.orig.rot + turned * prim.sign;
    if session.snap_rot != p.ctrl {
        rot = geom::snap_angle(rot, fhs_core::ranges::ROTATION_SNAP_STEP);
    }
    let delta = (rot - prim.orig.rot) * prim.sign;
    let mut frames = Vec::new();
    let mut boxes = Vec::new();
    for item in drag.items.iter().filter(|i| i.on_spline.is_none()) {
        let frame = BoxFrame {
            rot: geom::norm_rot(item.orig.rot + delta * item.sign),
            ..item.orig
        };
        if item.is_card {
            frames.push(CardFrame {
                id: item.id.clone(),
                frame,
            });
        } else {
            boxes.push(StrandBox {
                id: item.id.clone(),
                frame,
                amp_k: None,
            });
        }
    }
    let clamp = session.snap_border;
    for cmd in card_frames(frames)
        .into_iter()
        .chain(strand_boxes(boxes, clamp))
    {
        run(session, cmd);
    }
}

/// Scale (R): several cards as a group about the centre of their common frame, strands each
/// about their own centre (`UV-9`).
fn scale_items(session: &mut Session, drag: &Drag, p: &Pointer) {
    let Some(prim) = drag.items.get(drag.prim) else {
        return;
    };
    let group = if prim.is_card { drag.group } else { None };
    let centre = group.map_or_else(|| prim.centre(), |g| [g.cx, g.cy]);
    let factor = geom::scale_factor(centre, drag.start.doc, p.doc).max(1e-6);
    let mut cards = Vec::new();
    let mut boxes = Vec::new();
    let mut on_splines = Vec::new();
    for item in &drag.items {
        if let Some(sp) = &item.on_spline {
            on_splines.push(strand_props(
                &item.id,
                json!({
                    "spread": sp.spread * factor,
                    "length": sp.length * factor,
                    "ampK": item.amp_k * factor,
                }),
            ));
        } else if item.is_card {
            cards.push(item.id.clone());
        } else {
            let frame = item.orig.scaled(factor);
            boxes.push(StrandBox {
                id: item.id.clone(),
                frame,
                // Modifier amplitudes are stored in card widths: keep them in step with
                // the width of the strand.
                amp_k: Some(item.amp_k * frame.w / item.orig.w),
            });
        }
    }
    let clamp = session.snap_border;
    let scale_cards = (!cards.is_empty()).then_some(Command::CardScaleGroup { ids: cards, factor });
    for cmd in scale_cards
        .into_iter()
        .chain(strand_boxes(boxes, clamp))
        .chain(on_splines)
    {
        run(session, cmd);
    }
}

/// Edit (T) on one card or on strands: the dragged edge of the primary item sets the
/// amount, every selected strand follows on its own (`UV-8`). Shift: both sides.
fn drag_edge(
    session: &mut Session,
    drag: &Drag,
    edge: Edge,
    delta: Vec2,
    p: &Pointer,
    env: &Env<'_>,
) -> Vec<Guide> {
    let Some(prim) = drag.items.get(drag.prim) else {
        return Vec::new();
    };
    let symmetric = p.shift;
    let mut amount = prim.orig.edge_drag_amount(edge, prim.local(delta));
    let mut guides = Vec::new();
    if prim.is_card {
        let targets = snap_targets(session, env);
        if !targets.is_empty() {
            let (snapped, guide) =
                snap::snap_card_edge(&prim.orig, edge, amount, &targets, env.snap_tolerance());
            amount = snapped;
            guides.extend(guide);
        }
    } else if session.snap_border {
        amount = geom::limit_edge_to_card(
            prim.card.w,
            prim.card.h,
            &prim.orig,
            edge,
            amount,
            symmetric,
        );
    }
    let step = if symmetric { 2.0 } else { 1.0 };
    let mut boxes = Vec::new();
    for item in drag.items.iter().filter(|i| i.on_spline.is_none()) {
        let size = if edge.is_lateral() {
            item.orig.w
        } else {
            item.orig.h
        };
        // Stop at the smallest size instead of jumping back to the original one.
        let m = amount.max((MIN_BOX_SIZE - size) / step);
        if item.is_card {
            run(
                session,
                Command::CardResize {
                    ids: vec![item.id.clone()],
                    edge,
                    delta: m,
                    symmetric,
                },
            );
        } else if let Some(frame) = item.orig.resize_edge(edge, m, symmetric) {
            boxes.push(StrandBox {
                id: item.id.clone(),
                frame,
                amp_k: None,
            });
        }
    }
    if let Some(cmd) = strand_boxes(boxes, false) {
        run(session, cmd);
    }
    guides
}

/// Edit (T) with several cards: an edge of their common frame, the cards follow as a
/// group (`UV-8`).
fn drag_group_edge(
    session: &mut Session,
    drag: &Drag,
    edge: Edge,
    delta: Vec2,
    p: &Pointer,
    env: &Env<'_>,
) -> Vec<Guide> {
    let Some(group) = drag.group else {
        return Vec::new();
    };
    let symmetric = p.shift;
    let [lx, ly] = edge.dir();
    let mut amount = delta[0] * lx + delta[1] * ly;
    let mut guides = Vec::new();
    let targets = snap_targets(session, env);
    if !targets.is_empty() {
        let (snapped, guide) =
            snap::snap_group_edge(&group, edge, amount, &targets, env.snap_tolerance());
        amount = snapped;
        guides.extend(guide);
    }
    let size = if edge.is_lateral() { group.w } else { group.h };
    let step = if symmetric { 2.0 } else { 1.0 };
    let amount = amount.max((2.0 * MIN_BOX_SIZE - size) / step);
    run(
        session,
        Command::CardResize {
            ids: drag.items.iter().map(|i| i.id.clone()).collect(),
            edge,
            delta: amount,
            symmetric,
        },
    );
    guides
}

fn set_points(session: &mut Session, id: &str, pts: Vec<SplinePoint>) {
    run(
        session,
        Command::SplineSetPoints {
            id: id.to_owned(),
            pts,
        },
    );
}

fn move_points(session: &mut Session, drag: &Drag, delta: Vec2) {
    let Some(item) = drag.splines.first() else {
        return;
    };
    let local = item.card.delta_from_parent(delta[0], delta[1]);
    let mut pts = item.orig.clone();
    spline::translate_points(
        item.card.w,
        item.card.h,
        &mut pts,
        &session.pts,
        local,
        session.snap_border,
    );
    set_points(session, &item.id, pts);
}

fn drag_handle(
    session: &mut Session,
    drag: &Drag,
    index: usize,
    which: Handle,
    delta: Vec2,
    p: &Pointer,
) {
    let Some(item) = drag.splines.first() else {
        return;
    };
    let Some(orig) = item.orig.get(index) else {
        return;
    };
    let local = item.card.delta_from_parent(delta[0], delta[1]);
    let mut pts = item.orig.clone();
    pts[index] = spline::drag_handle(item.card.w, item.card.h, orig, which, local, p.shift, p.alt);
    set_points(session, &item.id, pts);
}

/// Angle of a spline rotation in radians, in the local space of the card, with 5° snapping.
fn spline_angle(session: &Session, drag: &Drag, card: &BoxFrame, centre: Vec2, p: &Pointer) -> f64 {
    let mirror = if card.mirror { -1.0 } else { 1.0 };
    let mut angle = (angle_about(centre, p.doc) - angle_about(centre, drag.start.doc)) * mirror;
    if session.snap_rot != p.ctrl {
        let step = fhs_core::ranges::ROTATION_SNAP_STEP.to_radians();
        angle = (angle / step).round() * step;
    }
    angle
}

/// E / R with points selected: rotate their tangents about the primary point, or scale
/// them with horizontal pointer travel.
fn transform_tangents(session: &mut Session, drag: &mut Drag, p: &Pointer, env: &Env<'_>) {
    let Some(item) = drag.splines.first().cloned() else {
        return;
    };
    let Some(origin) = drag.point.and_then(|i| item.orig.get(i)) else {
        return;
    };
    let centre = item
        .card
        .local_units_to_parent([origin.u * item.card.w, origin.v * item.card.h]);
    let (angle, scale) = if session.tool == Tool::Rotate {
        if !drag.referenced {
            drag.referenced = true;
            // Started on the point itself: there is no direction yet, take the first
            // movement as the reference.
            if distance(drag.start.doc, centre) < 10.0 / env.scale {
                drag.start.doc = p.doc;
            }
        }
        (spline_angle(session, drag, &item.card, centre, p), 1.0)
    } else {
        let travel = p.screen[0] - drag.start.screen[0];
        (0.0, (travel / TANGENT_SCALE_TRAVEL).exp())
    };
    let pts = spline::transform_tangents(
        item.card.w,
        item.card.h,
        &item.orig,
        &session.pts,
        angle,
        scale,
    );
    set_points(session, &item.id, pts);
}

fn move_splines(session: &mut Session, drag: &Drag, delta: Vec2) {
    for item in &drag.splines {
        let [lx, ly] = item.card.delta_from_parent(delta[0], delta[1]);
        run(
            session,
            Command::SplineTranslate {
                ids: vec![item.id.clone()],
                du: lx / item.card.w,
                dv: ly / item.card.h,
            },
        );
    }
}

/// E / R without points: every selected spline about the centroid of its points.
fn transform_splines(session: &mut Session, drag: &Drag, p: &Pointer) {
    for item in &drag.splines {
        let (w, h) = (item.card.w, item.card.h);
        let centre = item
            .card
            .local_units_to_parent(spline::centroid(w, h, &item.orig));
        let (angle, scale) = if session.tool == Tool::Rotate {
            (spline_angle(session, drag, &item.card, centre, p), 1.0)
        } else {
            (0.0, geom::scale_factor(centre, drag.start.doc, p.doc))
        };
        let pts = spline::transform_points(w, h, &item.orig, angle, scale);
        set_points(session, &item.id, pts);
    }
}

/// Samples of a custom spline in document units, for drawing.
pub fn spline_polyline(card: &fhs_core::Card, samples: &SplineSamples) -> Vec<Vec2> {
    let frame = card.frame();
    samples
        .x
        .iter()
        .zip(&samples.y)
        .map(|(&x, &y)| frame.local_units_to_parent([x, y]))
        .collect()
}

#[cfg(test)]
#[path = "gesture_tests.rs"]
mod tests;
