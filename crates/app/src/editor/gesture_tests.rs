//! Tests of the pointer state machine against the sample project. Positions are document
//! units; the view shows 400 points per unit, so the pick tolerance is 0.0175 and the snap
//! distance 0.02.

use fhs_core::geom::MIN_BOX_SIZE;
use fhs_core::{pick, NodeRef, PresetLibrary, Project};

use super::*;

const SAMPLE: &str = include_str!("../../../../samples/LongHair_A.fhs.json");
const SCALE: f64 = 400.0;
const NO_UVS: &[Vec2] = &[];

fn session() -> Session {
    Session::new(
        Project::from_json_str(SAMPLE).expect("sample"),
        PresetLibrary::defaults(),
        None,
    )
}

fn env() -> Env<'static> {
    Env {
        scale: SCALE,
        uv_points: NO_UVS,
    }
}

fn at(x: f64, y: f64) -> Pointer {
    Pointer::at([x * SCALE, y * SCALE], [x, y])
}

fn ctrl(mut p: Pointer) -> Pointer {
    p.ctrl = true;
    p
}

fn shift(mut p: Pointer) -> Pointer {
    p.shift = true;
    p
}

fn click(g: &mut Gestures, s: &mut Session, p: Pointer) {
    g.pointer_down(s, &p, &env());
    g.pointer_up(s);
}

/// Press at `from`, move in two steps to `to` (with the modifiers of `to`), release.
fn drag(g: &mut Gestures, s: &mut Session, from: Pointer, to: Pointer) {
    g.pointer_down(s, &from, &env());
    let mut half = to;
    half.doc = [
        (from.doc[0] + to.doc[0]) / 2.0,
        (from.doc[1] + to.doc[1]) / 2.0,
    ];
    half.screen = [half.doc[0] * SCALE, half.doc[1] * SCALE];
    g.pointer_move(s, &half, &env());
    g.pointer_move(s, &to, &env());
    g.pointer_up(s);
}

fn ids(list: &[&str]) -> Vec<String> {
    list.iter().map(|s| (*s).to_owned()).collect()
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-9
}

fn card(s: &Session, id: &str) -> fhs_core::BoxFrame {
    s.project().card(id).expect("card").frame()
}

/// A point of the custom spline n22 in document units, at a fraction of its arc length.
fn on_curve(s: &Session, arc: f64) -> Pointer {
    let project = s.project();
    let loc = project.materials[0].find_spline("n22").expect("spline");
    let card = &project.materials[0].cards[loc.card];
    let q = pick::sample_spline(card, &card.splines[loc.index]).at(arc);
    let p = card.frame().local_units_to_parent([q.x, q.y]);
    at(p[0], p[1])
}

/// Point `i` of n22 in document units.
fn spline_point(s: &Session, i: usize) -> Pointer {
    let project = s.project();
    let loc = project.materials[0].find_spline("n22").expect("spline");
    let card = &project.materials[0].cards[loc.card];
    let q = &card.splines[loc.index].pts[i];
    let p = card.frame().to_parent(q.u, q.v);
    at(p[0], p[1])
}

#[test]
fn clicks_select_add_remove_and_cycle_through_overlapping_cards() {
    let (mut g, mut s) = (Gestures::default(), session());
    click(&mut g, &mut s, at(1.625, 0.3));
    assert_eq!(s.sel.ids, ids(&["n19"]));
    assert_eq!(s.tab, crate::state::PropertyTab::Card);
    assert_eq!(s.editor.undo_len(), 0, "a click is no undo step");
    // Ctrl (or Shift) adds, on a selected card it removes.
    click(&mut g, &mut s, ctrl(at(1.875, 0.3)));
    assert_eq!(s.sel.ids, ids(&["n19", "n25"]));
    click(&mut g, &mut s, shift(at(1.625, 0.8)));
    assert_eq!(s.sel.ids, ids(&["n19", "n25", "n29"]));
    click(&mut g, &mut s, ctrl(at(1.625, 0.3)));
    assert_eq!(s.sel.ids, ids(&["n25", "n29"]));
    // A plain click inside a multi selection reduces to that card.
    click(&mut g, &mut s, at(1.875, 0.3));
    assert_eq!(s.sel.ids, ids(&["n25"]));
    // Empty space clears.
    click(&mut g, &mut s, at(1.1, 0.95));
    assert_eq!(s.sel.kind, None);

    // Two cards on top of each other: the front one first, the same spot again gives the
    // one underneath (`UV-5`).
    s.set_sel(Some(NodeKind::Card), ids(&["n19"]), false);
    s.duplicate();
    let copy = s.sel.ids[0].clone();
    s.clear_sel();
    click(&mut g, &mut s, at(1.66, 0.3));
    assert_eq!(s.sel.ids, vec![copy.clone()]);
    click(&mut g, &mut s, at(1.66, 0.3));
    assert_eq!(s.sel.ids, ids(&["n19"]));
    click(&mut g, &mut s, at(1.66, 0.3));
    assert_eq!(s.sel.ids, vec![copy]);
}

#[test]
fn dragging_moves_the_selection_as_one_undo_step() {
    let (mut g, mut s) = (Gestures::default(), session());
    let before = s.project().clone();
    drag(&mut g, &mut s, at(1.625, 0.3), at(1.725, 0.5));
    let moved = card(&s, "n19");
    assert!(close(moved.cx, 1.725) && close(moved.cy, 0.5));
    assert_eq!(s.sel.ids, ids(&["n19"]), "the press selected the card");
    assert_eq!(s.editor.undo_len(), 1, "two pointer moves, one step");
    assert!(!g.is_dragging() && g.guides.is_empty());
    s.undo();
    assert_eq!(*s.project(), before);

    // Movement below three points is a click.
    g.pointer_down(&mut s, &at(1.625, 0.3), &env());
    g.pointer_move(&mut s, &at(1.629, 0.3), &env());
    g.pointer_up(&mut s);
    assert_eq!(*s.project(), before);
    assert!(!s.editor.can_undo());

    // Several cards move together; strands come along unchanged.
    s.set_sel(Some(NodeKind::Card), ids(&["n19", "n29"]), false);
    drag(&mut g, &mut s, at(1.625, 0.8), at(1.425, 0.75));
    assert!(close(card(&s, "n19").cx, 1.425) && close(card(&s, "n29").cy, 0.75));
    assert_eq!(s.project().strand("n20"), before.strand("n20"));
    assert_eq!(s.editor.undo_len(), 1);
}

#[test]
fn moved_cards_snap_to_the_border_and_to_mesh_uvs() {
    let (mut g, mut s) = (Gestures::default(), session());
    // The right edge comes within the snap distance of the document border (x = 2).
    g.pointer_down(&mut s, &at(1.625, 0.3), &env());
    g.pointer_move(&mut s, &at(1.885, 0.5), &env());
    assert_eq!(
        g.guides,
        vec![Guide::X(2.0)],
        "the snap line is shown while dragging"
    );
    assert!(close(card(&s, "n19").cx, 1.875));
    g.pointer_up(&mut s);
    assert!(g.guides.is_empty());
    s.undo();

    // Without Border the card moves freely.
    s.snap_border = false;
    drag(&mut g, &mut s, at(1.625, 0.3), at(1.885, 0.5));
    assert!(close(card(&s, "n19").cx, 1.885));
    s.undo();

    // UV edge of a selected mesh at x = 1.2; the left card edge catches on it.
    let uv = [[1.2, f64::NAN]];
    let with_uv = Env {
        scale: SCALE,
        uv_points: &uv,
    };
    g.pointer_down(&mut s, &at(1.625, 0.3), &with_uv);
    g.pointer_move(&mut s, &at(1.335, 0.5), &with_uv);
    assert!(close(card(&s, "n19").cx, 1.325));
    assert_eq!(g.guides, vec![Guide::X(1.2)]);
    g.pointer_up(&mut s);
    s.undo();
    s.snap_uv = false;
    g.pointer_down(&mut s, &at(1.625, 0.3), &with_uv);
    g.pointer_move(&mut s, &at(1.335, 0.5), &with_uv);
    g.pointer_up(&mut s);
    assert!(close(card(&s, "n19").cx, 1.335));
}

#[test]
fn a_marquee_selects_what_it_touches() {
    let (mut g, mut s) = (Gestures::default(), session());
    g.pointer_down(&mut s, &at(1.52, -0.05), &env());
    g.pointer_move(&mut s, &at(2.05, 0.55), &env());
    assert!(g.marquee().is_some());
    assert_eq!(s.sel.ids, ids(&["n19", "n25"]), "selected while dragging");
    g.pointer_up(&mut s);
    assert_eq!(s.sel.ids, ids(&["n19", "n25"]));
    assert!(g.marquee().is_none());
    assert_eq!(s.editor.undo_len(), 0);
    // Shift extends the selection.
    drag(&mut g, &mut s, shift(at(1.9, 1.05)), shift(at(1.55, 0.95)));
    assert_eq!(s.sel.ids, ids(&["n19", "n25", "n29"]));
    // In strand mode the same rectangle selects strands, also those on a spline.
    s.set_mode(Mode::Strand);
    drag(&mut g, &mut s, at(1.52, -0.05), at(2.05, 0.55));
    assert_eq!(s.sel.kind, Some(NodeKind::Strand));
    assert_eq!(s.sel.ids, ids(&["n20", "n23", "n26"]));
    // A marquee over nothing clears; Esc during a marquee restores what was selected.
    drag(&mut g, &mut s, at(1.2, 0.9), at(1.3, 0.95));
    assert_eq!(s.sel.kind, None);
    s.set_sel(Some(NodeKind::Strand), ids(&["n2"]), false);
    g.pointer_down(&mut s, &shift(at(1.52, -0.05)), &env());
    g.pointer_move(&mut s, &shift(at(2.05, 0.55)), &env());
    assert_eq!(s.sel.ids.len(), 4);
    g.cancel(&mut s);
    assert_eq!(s.sel.ids, ids(&["n2"]));
}

#[test]
fn rotation_snaps_to_five_degrees_and_turns_every_card_about_its_own_centre() {
    let (mut g, mut s) = (Gestures::default(), session());
    s.tool = Tool::Rotate;
    // From straight above the centre to its right: a quarter turn clockwise.
    drag(&mut g, &mut s, at(1.625, 0.1), at(1.825, 0.3));
    assert!(close(card(&s, "n19").rot, 90.0));
    s.undo();
    // 47° lands on 45°; Ctrl switches the snapping off for this drag.
    let a = (-90.0f64 + 47.0).to_radians();
    let target = at(1.625 + 0.2 * a.cos(), 0.3 + 0.2 * a.sin());
    drag(&mut g, &mut s, at(1.625, 0.1), target);
    assert!(close(card(&s, "n19").rot, 45.0));
    s.undo();
    drag(&mut g, &mut s, at(1.625, 0.1), ctrl(target));
    assert!((card(&s, "n19").rot - 47.0).abs() < 1e-6);
    s.undo();
    // With the snap switch off, Ctrl turns it on.
    s.snap_rot = false;
    drag(&mut g, &mut s, at(1.625, 0.1), ctrl(target));
    assert!(close(card(&s, "n19").rot, 45.0));
    s.undo();
    s.snap_rot = true;

    // Two cards: both turn by the same angle, each about its own centre (`UV-9`).
    s.set_sel(Some(NodeKind::Card), ids(&["n25", "n19"]), false);
    drag(&mut g, &mut s, at(1.625, 0.1), at(1.825, 0.3));
    for (id, cx) in [("n19", 1.625), ("n25", 1.875)] {
        let frame = card(&s, id);
        assert!(close(frame.rot, 90.0) && close(frame.cx, cx) && close(frame.cy, 0.3));
    }
    assert_eq!(s.editor.undo_len(), 1);

    // The Rotation tool also works from empty space; a click there deselects.
    drag(&mut g, &mut s, at(1.2, 0.9), at(1.2, 0.5));
    assert_eq!(s.sel.ids.len(), 2, "still selected");
    assert!(card(&s, "n19").rot != 90.0);
    click(&mut g, &mut s, at(1.2, 0.9));
    assert_eq!(s.sel.kind, None);
}

#[test]
fn scale_treats_several_cards_as_a_group_and_keeps_locked_strands() {
    let (mut g, mut s) = (Gestures::default(), session());
    s.tool = Tool::Scale;
    // One card: about its own centre.
    drag(&mut g, &mut s, at(1.725, 0.8), at(1.825, 0.8));
    let single = card(&s, "n29");
    assert!(close(single.w, 0.5) && close(single.h, 0.8));
    assert!(close(single.cx, 1.625) && close(single.cy, 0.8));
    s.undo();

    // Two cards: about the centre of their common frame (1.75 / 0.3), positions included.
    s.set_sel(Some(NodeKind::Card), ids(&["n25", "n19"]), false);
    drag(&mut g, &mut s, at(1.625, 0.3), at(1.5, 0.3));
    let (left, right) = (card(&s, "n19"), card(&s, "n25"));
    assert!(close(left.cx, 1.5) && close(left.w, 0.5) && close(left.h, 1.2));
    assert!(close(right.cx, 2.0) && close(right.w, 0.5) && close(left.cy, 0.3));
    assert_eq!(s.editor.undo_len(), 1);
    s.undo();

    // n16 is locked: when its card grows it keeps its place and size in the document, and
    // its modifier amplitudes stay absolute (`OBJ-5`).
    let strand = NodeRef::strand("n16");
    let before = pick::node_aabb(s.material(), &strand).expect("strand");
    s.set_sel(Some(NodeKind::Card), ids(&["n15"]), false);
    drag(&mut g, &mut s, at(0.85, 0.625), at(0.95, 0.625));
    assert!(close(card(&s, "n15").w, 0.5));
    let after = pick::node_aabb(s.material(), &strand).expect("strand");
    for (a, b) in [
        (before.x0, after.x0),
        (before.y0, after.y0),
        (before.x1, after.x1),
        (before.y1, after.y1),
    ] {
        assert!(close(a, b), "{before:?} → {after:?}");
    }
    assert!(close(s.project().strand("n16").unwrap().amp_k, 0.5));
}

#[test]
fn edit_drags_an_edge_of_a_card_or_of_the_common_frame() {
    let (mut g, mut s) = (Gestures::default(), session());
    s.tool = Tool::Edit;
    s.set_sel(Some(NodeKind::Card), ids(&["n19"]), false);
    // The right edge of n19 is at x = 1.75.
    assert_eq!(
        g.hover(&s, &at(1.75, 0.3), &env()),
        Cursor::ResizeHorizontal
    );
    assert_eq!(
        g.hover_edge,
        Some(HoverEdge {
            id: Some("n19".into()),
            edge: Edge::Right
        })
    );
    assert_eq!(g.hover(&s, &at(1.625, 0.3), &env()), Cursor::Move);
    assert_eq!(g.hover_edge, None);
    assert_eq!(g.hover(&s, &at(1.2, 0.9), &env()), Cursor::Default);

    drag(&mut g, &mut s, at(1.75, 0.3), at(1.85, 0.3));
    let wider = card(&s, "n19");
    assert!(close(wider.w, 0.35) && close(wider.cx, 1.675) && close(wider.h, 0.6));
    s.undo();
    // Shift: both sides from the centre (`UV-8`).
    drag(&mut g, &mut s, at(1.75, 0.3), shift(at(1.85, 0.3)));
    let both = card(&s, "n19");
    assert!(close(both.w, 0.45) && close(both.cx, 1.625));
    s.undo();
    // The edge catches on the document border.
    drag(&mut g, &mut s, at(1.75, 0.3), at(1.99, 0.3));
    assert!(close(card(&s, "n19").w, 0.5));
    s.undo();
    // Dragged past the opposite edge it stops at the smallest size.
    drag(&mut g, &mut s, at(1.75, 0.3), at(1.0, 0.3));
    assert!(close(card(&s, "n19").w, MIN_BOX_SIZE));
    s.undo();

    // Two cards: the left edge of their common frame (x = 1.5) is dragged to 1.25; the
    // frame grows from 0.5 to 0.75 and both cards scale along x about the right edge.
    s.set_sel(Some(NodeKind::Card), ids(&["n19", "n25"]), false);
    assert_eq!(g.hover(&s, &at(1.5, 0.3), &env()), Cursor::ResizeHorizontal);
    assert_eq!(
        g.hover_edge,
        Some(HoverEdge {
            id: None,
            edge: Edge::Left
        })
    );
    drag(&mut g, &mut s, at(1.5, 0.3), at(1.25, 0.3));
    let (left, right) = (card(&s, "n19"), card(&s, "n25"));
    assert!(close(left.cx, 1.4375) && close(left.w, 0.375) && close(left.h, 0.6));
    assert!(close(right.cx, 1.8125) && close(right.w, 0.375));
    assert_eq!(s.editor.undo_len(), 1);
}

#[test]
fn strands_move_inside_their_card_and_resize_each_on_its_own() {
    let (mut g, mut s) = (Gestures::default(), session());
    s.set_mode(Mode::Strand);
    click(&mut g, &mut s, at(1.625, 0.3));
    assert_eq!(s.sel.ids, ids(&["n20"]));
    assert_eq!(s.tab, crate::state::PropertyTab::Strand);
    // Border keeps the strand in its card: 0.85 wide, so the centre stops at 0.575.
    drag(&mut g, &mut s, at(1.625, 0.3), at(1.725, 0.3));
    assert!(close(s.project().strand("n20").unwrap().pos, 0.575));
    s.undo();
    s.snap_border = false;
    drag(&mut g, &mut s, at(1.625, 0.3), at(1.725, 0.3));
    assert!(close(s.project().strand("n20").unwrap().pos, 0.9));
    s.undo();
    s.snap_border = true;

    // In a card turned by -90° "down" on screen is "left" in the card.
    click(&mut g, &mut s, at(0.75, 0.125));
    assert_eq!(s.sel.ids, ids(&["n5"]), "the strand in front");
    drag(&mut g, &mut s, at(0.75, 0.125), at(0.75, 0.145));
    assert!(close(s.project().strand("n5").unwrap().pos, 0.42));
    s.undo();

    // Edit with two strands: the dragged edge of one sets the amount, each strand grows
    // on its own (`UV-8`). The right edge of n26 is at 1.96875.
    s.tool = Tool::Edit;
    s.set_sel(Some(NodeKind::Strand), ids(&["n20", "n26"]), false);
    drag(&mut g, &mut s, at(1.96875, 0.3), at(1.98875, 0.3));
    assert!(close(s.project().strand("n26").unwrap().spread, 0.83));
    assert!(close(s.project().strand("n20").unwrap().spread, 0.93));
    assert!(close(
        s.project().strand("n26").unwrap().pos,
        0.79 / 2.0 + 0.145
    ));
    s.undo();
    // With Border the edge stops at the card edge.
    drag(&mut g, &mut s, at(1.96875, 0.3), at(2.2, 0.3));
    assert!(close(s.project().strand("n26").unwrap().spread, 0.875));
    s.undo();

    // Scale: every strand about its own centre, amplitudes follow the width.
    s.tool = Tool::Scale;
    s.snap_border = false;
    s.set_sel(Some(NodeKind::Strand), ids(&["n26"]), false);
    drag(&mut g, &mut s, at(1.925, 0.3), at(1.975, 0.3));
    let scaled = s.project().strand("n26").unwrap();
    assert!(close(scaled.spread, 1.5) && close(scaled.length, 2.0) && close(scaled.amp_k, 2.0));
    assert!(close(scaled.pos, 0.5) && close(scaled.off_v, -0.5));
}

#[test]
fn a_strand_on_a_spline_moves_along_and_across_its_curve() {
    let (mut g, mut s) = (Gestures::default(), session());
    s.set_mode(Mode::Strand);
    let grab = spline_point(&s, 1);
    click(&mut g, &mut s, grab);
    assert_eq!(s.sel.ids, ids(&["n23"]), "strands on splines lie in front");
    let mut to = grab;
    to.doc = [grab.doc[0] + 0.03, grab.doc[1] + 0.05];
    to.screen = [to.doc[0] * SCALE, to.doc[1] * SCALE];
    drag(&mut g, &mut s, grab, to);
    let moved = s.project().strand("n23").unwrap();
    assert!(
        moved.pos != 0.5 && moved.off_v > 0.0,
        "{} {}",
        moved.pos,
        moved.off_v
    );
    assert_eq!(moved.rot, 0.0);
    assert_eq!(s.editor.undo_len(), 1);
    s.undo();
    // Scale changes width and length along the curve.
    s.tool = Tool::Scale;
    let centre = {
        let aabb = pick::node_aabb(s.material(), &NodeRef::strand("n23")).unwrap();
        aabb.center()
    };
    let from = at(grab.doc[0], grab.doc[1]);
    let d0 = (from.doc[0] - centre[0]).hypot(from.doc[1] - centre[1]);
    let to = at(
        centre[0] + (from.doc[0] - centre[0]) * 0.5,
        centre[1] + (from.doc[1] - centre[1]) * 0.5,
    );
    assert!(d0 > 0.01, "the grab point is off the centre of the outline");
    drag(&mut g, &mut s, from, to);
    let scaled = s.project().strand("n23").unwrap();
    assert!(close(scaled.spread, 0.1) && close(scaled.length, 0.5));
}

#[test]
fn spline_mode_selects_and_drags_points() {
    let (mut g, mut s) = (Gestures::default(), session());
    s.set_mode(Mode::Spline);
    // A click on the curve selects the spline; its points appear.
    let on = on_curve(&s, 0.3);
    assert_eq!(g.hover(&s, &on, &env()), Cursor::Move);
    click(&mut g, &mut s, on);
    assert_eq!(
        (s.sel.kind, s.sel.ids.clone()),
        (Some(NodeKind::Spline), ids(&["n22"]))
    );
    assert_eq!(s.tab, crate::state::PropertyTab::Spline);
    // Points: click selects, Shift adds, a click on one of several reduces to it.
    let (p0, p1) = (spline_point(&s, 0), spline_point(&s, 1));
    assert_eq!(g.hover(&s, &p1, &env()), Cursor::Pointer);
    click(&mut g, &mut s, p1);
    assert_eq!(s.pts, vec![1]);
    click(&mut g, &mut s, shift(p0));
    assert_eq!(s.pts, vec![1, 0]);
    click(&mut g, &mut s, p1);
    assert_eq!(s.pts, vec![1]);
    // Dragging moves the selected point (in card units: 0.02 / 0.25 and 0.03 / 0.6).
    let before = s.project().spline("n22").unwrap().pts.clone();
    drag(&mut g, &mut s, p1, at(p1.doc[0] + 0.02, p1.doc[1] + 0.03));
    let pts = &s.project().spline("n22").unwrap().pts;
    assert!(close(pts[1].u, before[1].u + 0.08) && close(pts[1].v, before[1].v + 0.05));
    assert_eq!(pts[0], before[0]);
    assert_eq!(s.editor.undo_len(), 1);
    // Border keeps points inside the card.
    let p1 = spline_point(&s, 1);
    drag(&mut g, &mut s, p1, at(p1.doc[0] + 0.5, p1.doc[1]));
    assert_eq!(s.project().spline("n22").unwrap().pts[1].u, 1.0);
    s.undo();
    s.undo();

    // A click into empty space first drops the points, then the spline.
    click(&mut g, &mut s, at(1.2, 0.9));
    assert!(s.pts.is_empty() && s.sel.is(NodeKind::Spline));
    click(&mut g, &mut s, at(1.2, 0.9));
    assert_eq!(s.sel.kind, None);
}

#[test]
fn tangent_handles_rotate_scale_and_break() {
    let (mut g, mut s) = (Gestures::default(), session());
    s.set_sel(Some(NodeKind::Spline), ids(&["n22"]), false);
    let card_frame = card(&s, "n19");
    let before = s.project().spline("n22").unwrap().pts[1].clone();
    let handle = {
        let p = card_frame.to_parent(before.u + before.ou, before.v + before.ov);
        at(p[0], p[1])
    };
    let length = |u: f64, v: f64| (u * 0.25).hypot(v * 0.6);
    // Plain drag: the handle follows, the opposite one turns along and keeps its length.
    drag(
        &mut g,
        &mut s,
        handle,
        at(handle.doc[0] + 0.02, handle.doc[1]),
    );
    let q = s.project().spline("n22").unwrap().pts[1].clone();
    assert!(close(q.ou, before.ou + 0.08) && close(q.ov, before.ov));
    assert!(close(length(q.iu, q.iv), length(before.iu, before.iv)));
    let cross = q.ou * 0.25 * q.iv * 0.6 - q.ov * 0.6 * q.iu * 0.25;
    assert!(
        cross.abs() < 1e-12 && !q.corner,
        "still one straight tangent"
    );
    s.undo();
    // Shift: rotate only.
    drag(
        &mut g,
        &mut s,
        handle,
        shift(at(handle.doc[0] + 0.02, handle.doc[1])),
    );
    let q = s.project().spline("n22").unwrap().pts[1].clone();
    assert!(close(length(q.ou, q.ov), length(before.ou, before.ov)));
    assert!(q.ou > before.ou);
    s.undo();
    // Alt: break the tangent; the other handle stays.
    let mut alt = at(handle.doc[0] + 0.02, handle.doc[1]);
    alt.alt = true;
    drag(&mut g, &mut s, handle, alt);
    let q = s.project().spline("n22").unwrap().pts[1].clone();
    assert!(q.corner && q.iu == before.iu && q.iv == before.iv);
    s.undo();

    // E with a point selected: its tangents turn about the point, in 5° steps.
    s.tool = Tool::Rotate;
    s.pts = vec![1];
    let centre = spline_point(&s, 1);
    drag(
        &mut g,
        &mut s,
        at(centre.doc[0] + 0.1, centre.doc[1]),
        at(centre.doc[0], centre.doc[1] + 0.1),
    );
    let q = s.project().spline("n22").unwrap().pts[1].clone();
    // A quarter turn clockwise: (x, y) → (−y, x) in card-local units.
    assert!(close(q.ou * 0.25, -before.ov * 0.6) && close(q.ov * 0.6, before.ou * 0.25));
    assert!(
        close(q.u, before.u) && close(q.v, before.v),
        "the point stays"
    );
    s.undo();
    // R scales them with horizontal travel: 120 points are a factor of e.
    s.tool = Tool::Scale;
    let start = at(1.2, 0.9);
    let mut end = start;
    end.screen = [start.screen[0] + 120.0, start.screen[1]];
    end.doc = [start.doc[0] + 0.3, start.doc[1]];
    drag(&mut g, &mut s, start, end);
    let q = s.project().spline("n22").unwrap().pts[1].clone();
    assert!((q.ou - before.ou * std::f64::consts::E).abs() < 1e-9);
    assert_eq!(s.pts, vec![1], "a drag from empty space keeps the points");
}

#[test]
fn points_are_inserted_appended_and_whole_splines_transformed() {
    let (mut g, mut s) = (Gestures::default(), session());
    s.set_sel(Some(NodeKind::Spline), ids(&["n22"]), false);
    // Double click on the curve: a new point, selected.
    let on = on_curve(&s, 0.25);
    g.double_click(&mut s, &on, &env());
    let pts = s.project().spline("n22").unwrap().pts.clone();
    assert_eq!(pts.len(), 4);
    assert_eq!(s.pts, vec![1]);
    let inserted = spline_point(&s, 1);
    assert!((inserted.doc[0] - on.doc[0]).hypot(inserted.doc[1] - on.doc[1]) < 2e-3);
    // Ctrl+click into empty space appends at the tip.
    click(&mut g, &mut s, ctrl(at(1.7, 0.59)));
    let pts = s.project().spline("n22").unwrap().pts.clone();
    assert_eq!(pts.len(), 5);
    assert!(close(pts[4].u, 0.8) && s.pts == vec![4]);
    assert_eq!(s.editor.undo_len(), 2);
    // A double click anywhere else does nothing.
    g.double_click(&mut s, &at(1.2, 0.9), &env());
    assert_eq!(s.project().spline("n22").unwrap().pts.len(), 5);
    s.undo();
    s.undo();
    s.pts.clear();

    // Dragging the curve moves the whole spline.
    let before = s.project().spline("n22").unwrap().pts.clone();
    let on = on_curve(&s, 0.3);
    drag(&mut g, &mut s, on, at(on.doc[0] + 0.025, on.doc[1] - 0.06));
    let pts = s.project().spline("n22").unwrap().pts.clone();
    for (a, b) in pts.iter().zip(&before) {
        assert!(close(a.u, b.u + 0.1) && close(a.v, b.v - 0.1));
        assert!(a.ou == b.ou && a.iv == b.iv);
    }
    s.undo();
    // R without points: the whole spline about the centroid of its points.
    s.tool = Tool::Scale;
    let (w, h) = (0.25, 0.6);
    let centroid = fhs_core::spline::centroid(w, h, &before);
    let centre = card(&s, "n19").local_units_to_parent(centroid);
    let from = on_curve(&s, 0.3);
    let to = at(
        centre[0] + (from.doc[0] - centre[0]) * 2.0,
        centre[1] + (from.doc[1] - centre[1]) * 2.0,
    );
    drag(&mut g, &mut s, from, to);
    let pts = s.project().spline("n22").unwrap().pts.clone();
    assert!(close(pts[0].ov, before[0].ov * 2.0));
    assert!(close(
        (pts[2].v - pts[0].v) * h,
        (before[2].v - before[0].v) * h * 2.0
    ));
    assert_eq!(s.editor.undo_len(), 1);
}

#[test]
fn escape_during_a_drag_restores_the_project() {
    let (mut g, mut s) = (Gestures::default(), session());
    let before = s.project().clone();
    g.pointer_down(&mut s, &at(1.625, 0.3), &env());
    g.pointer_move(&mut s, &at(1.4, 0.5), &env());
    assert!(g.is_dragging() && *s.project() != before);
    g.cancel(&mut s);
    assert!(!g.is_dragging());
    assert_eq!(*s.project(), before);
    assert!(!s.editor.can_undo() && !s.editor.in_gesture());
    // The next drag works as usual.
    drag(&mut g, &mut s, at(1.625, 0.3), at(1.725, 0.5));
    assert_eq!(s.editor.undo_len(), 1);
}

#[test]
fn hidden_entries_are_neither_picked_nor_dragged() {
    let (mut g, mut s) = (Gestures::default(), session());
    s.toggle_visible_of(NodeKind::Card, "n19");
    click(&mut g, &mut s, at(1.625, 0.3));
    assert_eq!(s.sel.kind, None);
    s.set_mode(Mode::Strand);
    click(&mut g, &mut s, at(1.625, 0.3));
    assert_eq!(s.sel.kind, None, "strands of a hidden card are hidden too");
    s.set_mode(Mode::Spline);
    let on = on_curve(&s, 0.3);
    click(&mut g, &mut s, on);
    assert_eq!(s.sel.kind, None);
}
