//! Tests of the commands, on the sample project:
//! cards n1 (strands n2, n5), n7 (n8, n12), n15 (n16, locked), n19 (n20 and spline n22 with
//! strand n23), n25 (n26), n29 (n30); modifiers n3 … n32.

use super::*;
use crate::geom::{strand_box_corners_doc, Vec2};
use crate::model::{ColorMode, HairLook, MeshShading, ModifierKind, Orient, ThickPoint};
use serde_json::json;

const SAMPLE: &str = include_str!("../../../samples/LongHair_A.fhs.json");

fn sample() -> Project {
    Project::from_json_str(SAMPLE).unwrap()
}

fn run(p: &mut Project, cmd: Command) -> Outcome {
    apply(p, &cmd).unwrap_or_else(|e| panic!("{cmd:?} failed: {e}"))
}

fn fails(p: &Project, cmd: Command) -> CommandError {
    let mut copy = p.clone();
    apply(&mut copy, &cmd).expect_err("command should fail")
}

fn props(v: Value) -> Props {
    v.as_object().expect("props are an object").clone()
}

fn ids(v: &[&str]) -> Vec<String> {
    owned(v)
}

fn all_ids(p: &Project) -> Vec<String> {
    let mut v = Vec::new();
    p.for_each_id(|id| v.push(id.to_owned()));
    v
}

fn assert_unique_ids(p: &Project) {
    let all = all_ids(p);
    let set: std::collections::HashSet<&String> = all.iter().collect();
    assert_eq!(set.len(), all.len(), "duplicate ids: {all:?}");
    assert!(all.iter().all(|i| !i.is_empty()));
}

fn close(a: Vec2, b: Vec2) -> bool {
    (a[0] - b[0]).abs() < 1e-9 && (a[1] - b[1]).abs() < 1e-9
}

fn strand_corners(p: &Project, id: &str) -> [Vec2; 4] {
    let loc = p.materials[0].find_strand(id).unwrap();
    let card = &p.materials[0].cards[loc.card];
    strand_box_corners_doc(card, &strand_box(card, p.materials[0].strand_at(loc)))
}

#[test]
fn document_bake_and_scene() {
    let mut p = sample();
    run(
        &mut p,
        Command::DocumentSet {
            props: props(json!({"ratio": 4, "orient": "v", "grid": false})),
            material: None,
        },
    );
    assert_eq!(
        (p.materials[0].ratio, p.materials[0].orient, p.doc.grid),
        (4.0, Orient::Vertical, false)
    );
    assert_eq!(p.materials[0].size(), [1.0, 4.0]);
    assert!(matches!(
        fails(
            &p,
            Command::DocumentSet {
                props: props(json!({"orient": "auto"})),
                material: None
            }
        ),
        CommandError::Invalid(_)
    ));
    assert!(matches!(
        fails(
            &p,
            Command::DocumentSet {
                props: props(json!({"ratio": 0})),
                material: None
            }
        ),
        CommandError::Invalid(_)
    ));
    assert!(matches!(
        fails(
            &p,
            Command::DocumentSet {
                props: props(json!({"zoom": 2})),
                material: None
            }
        ),
        CommandError::Invalid(_)
    ));

    run(
        &mut p,
        Command::BakeSet {
            props: props(
                json!({"res": 2048, "fmt": "tga", "pack": "unreal", "ch": {"ao": false}, "suffix": {"albedo": "_C"}}),
            ),
        },
    );
    assert_eq!((p.bake.res, p.bake.ss), (2048, 2));
    assert_eq!(serde_json::to_value(p.bake.fmt).unwrap(), "tga");
    assert!(
        !p.bake.ch.ao && p.bake.ch.albedo,
        "only the named channel changes"
    );
    assert_eq!(
        (p.bake.suffix.albedo.as_str(), p.bake.suffix.ao.as_str()),
        ("_C", "_AO")
    );
    assert!(matches!(
        fails(
            &p,
            Command::BakeSet {
                props: props(json!({"fmt": "bmp"}))
            }
        ),
        CommandError::Invalid(_)
    ));
    assert!(matches!(
        fails(
            &p,
            Command::BakeSet {
                props: props(json!({"ch": true}))
            }
        ),
        CommandError::Invalid(_)
    ));
    assert!(matches!(
        fails(
            &p,
            Command::BakeSet {
                props: props(json!({"res": "big"}))
            }
        ),
        CommandError::Invalid(_)
    ));

    run(
        &mut p,
        Command::SceneSet {
            mesh_file: "Kopf.glb".into(),
        },
    );
    assert_eq!(p.scene.mesh_file, "Kopf.glb");

    let out = run(
        &mut p,
        Command::ProjectReplace {
            project: Box::new(Project::new_empty()),
        },
    );
    assert!(p.materials[0].cards.is_empty() && out.selection == Some(vec![]));
}

#[test]
fn card_add_uses_the_mockup_defaults() {
    let mut p = sample();
    let out = run(
        &mut p,
        Command::CardAdd {
            name: None,
            frame: None,
            with_strand: true,
            material: None,
        },
    );
    assert_eq!(out.created, vec![NodeRef::card("n33")]);
    assert_eq!(out.selection, Some(vec![NodeRef::card("n33")]));
    let c = p.card("n33").unwrap();
    assert_eq!(
        (c.name.as_str(), c.cx, c.cy, c.w, c.h, c.rot, c.open),
        ("Card_07", 1.0, 0.5, 0.25, 0.6, 0.0, true)
    );
    assert_eq!(
        (
            c.strands[0].id.as_str(),
            c.strands[0].name.as_str(),
            c.strands[0].seed
        ),
        ("n34", "Strand 1", 7)
    );
    // Deterministic: the same command on the same project gives the same ids.
    let mut again = sample();
    run(
        &mut again,
        Command::CardAdd {
            name: None,
            frame: None,
            with_strand: true,
            material: None,
        },
    );
    assert_eq!(again, p);

    let frame = BoxFrame {
        cx: 0.2,
        cy: 0.3,
        w: 0.1,
        h: 0.0,
        rot: 45.0,
        mirror: true,
    };
    run(
        &mut p,
        Command::CardAdd {
            name: Some("Pony".into()),
            frame: Some(frame),
            with_strand: false,
            material: None,
        },
    );
    let c = p.materials[0].cards.last().unwrap();
    assert_eq!(
        (c.name.as_str(), c.cx, c.rot, c.mirror, c.strands.len()),
        ("Pony", 0.2, 45.0, true, 0)
    );
    assert_eq!(c.h, MIN_CARD_SIZE, "a card never has zero size");
    // `with_strand` defaults to true when the command comes as JSON.
    let cmd: Command = serde_json::from_value(json!({"cmd": "card_add"})).unwrap();
    assert_eq!(
        cmd,
        Command::CardAdd {
            name: None,
            frame: None,
            with_strand: true,
            material: None
        }
    );
    assert_unique_ids(&p);
}

#[test]
fn card_set_applies_to_all_targets() {
    let mut p = sample();
    run(
        &mut p,
        Command::CardSet {
            ids: ids(&["n19", "n25"]),
            props: props(json!({"rot": 30, "visible": false})),
        },
    );
    assert!(["n19", "n25"]
        .iter()
        .all(|id| p.card(id).unwrap().rot == 30.0 && !p.card(id).unwrap().visible));
    assert_eq!(p.card("n29").unwrap().rot, 0.0);
    run(&mut p, Command::card_set(&["n19"], "name", "Pony"));
    assert_eq!(p.card("n19").unwrap().name, "Pony");
    // Location in UV: 0–1 over the whole texture, here 2 × 1 document units.
    run(
        &mut p,
        Command::CardSet {
            ids: ids(&["n19"]),
            props: props(json!({"u": 0.25, "v": 0.75})),
        },
    );
    assert_eq!(
        (p.card("n19").unwrap().cx, p.card("n19").unwrap().cy),
        (0.5, 0.75)
    );
    run(&mut p, Command::card_set(&["n19"], "w", 0));
    assert_eq!(p.card("n19").unwrap().w, MIN_CARD_SIZE);

    assert!(matches!(
        fails(&p, Command::card_set(&["n19"], "strands", json!([]))),
        CommandError::Invalid(_)
    ));
    assert!(matches!(
        fails(&p, Command::card_set(&["n19"], "w", "wide")),
        CommandError::Invalid(_)
    ));
    assert_eq!(
        fails(&p, Command::card_set(&["n2"], "w", 1)),
        CommandError::NotFound {
            kind: NodeKind::Card,
            id: "n2".into()
        }
    );
}

#[test]
fn locked_strand_survives_card_changes() {
    // n16 "Sparse" in card n15 is locked.
    let start = sample();
    let before = strand_corners(&start, "n16");
    let amp = start.strand("n16").unwrap().amp_k * start.card("n15").unwrap().w;

    // Size through properties: the card stays where it is, so the strand does too.
    let mut p = start.clone();
    run(
        &mut p,
        Command::CardSet {
            ids: ids(&["n15"]),
            props: props(json!({"w": 0.5, "h": 1.0})),
        },
    );
    let after = strand_corners(&p, "n16");
    assert!(before.iter().zip(after).all(|(a, b)| close(*a, b)));
    assert!(
        (p.strand("n16").unwrap().amp_k * 0.5 - amp).abs() < 1e-12,
        "modifier amplitudes stay absolute"
    );
    assert!(
        (p.strand("n16").unwrap().spread - 0.35).abs() < 1e-12,
        "relative width halves when the card doubles"
    );

    // Unlocked: the strand keeps its relative values and scales with the card.
    let mut p = start.clone();
    run(&mut p, Command::strand_set(&["n16"], "lock", false));
    let relative = p.strand("n16").unwrap().clone();
    run(
        &mut p,
        Command::CardSet {
            ids: ids(&["n15"]),
            props: props(json!({"w": 0.5, "h": 1.0})),
        },
    );
    assert_eq!(*p.strand("n16").unwrap(), relative);
    assert!(!before
        .iter()
        .zip(strand_corners(&p, "n16"))
        .all(|(a, b)| close(*a, b)));

    // Edge drag (the centre moves with the edge): the strand stays in the document.
    let mut p = start.clone();
    let frame = start
        .card("n15")
        .unwrap()
        .frame()
        .resize_edge(Edge::Tip, 0.4, false)
        .unwrap();
    run(
        &mut p,
        Command::CardTransform {
            frames: vec![CardFrame {
                id: "n15".into(),
                frame,
            }],
        },
    );
    assert!((p.card("n15").unwrap().h - 1.9).abs() < 1e-12);
    assert!(before
        .iter()
        .zip(strand_corners(&p, "n16"))
        .all(|(a, b)| close(*a, b)));

    // Pure move or rotation: the strand follows its card.
    let mut p = start.clone();
    let mut frame = start.card("n15").unwrap().frame();
    (frame.cx, frame.rot) = (frame.cx + 0.2, 0.0);
    run(
        &mut p,
        Command::CardTransform {
            frames: vec![CardFrame {
                id: "n15".into(),
                frame,
            }],
        },
    );
    assert_eq!(*p.strand("n16").unwrap(), *start.strand("n16").unwrap());
    assert!(!close(before[0], strand_corners(&p, "n16")[0]));

    // Moved and resized in one property change: it follows the move and keeps its size.
    let mut p = start.clone();
    run(
        &mut p,
        Command::CardSet {
            ids: ids(&["n15"]),
            props: props(json!({"cx": 0.95, "w": 0.5})),
        },
    );
    let after = strand_corners(&p, "n16");
    assert!(before
        .iter()
        .zip(after)
        .all(|(a, b)| close([a[0] + 0.2, a[1]], b)));
}

#[test]
fn card_mirror_rotate_and_fit_to_island() {
    let mut p = sample();
    run(
        &mut p,
        Command::CardMirror {
            ids: ids(&["n19", "n25"]),
            mirror: None,
        },
    );
    assert!(p.card("n19").unwrap().mirror && p.card("n25").unwrap().mirror);
    run(
        &mut p,
        Command::CardMirror {
            ids: ids(&["n25"]),
            mirror: None,
        },
    );
    // Toggle follows the last card of the list and is applied to all.
    run(
        &mut p,
        Command::CardMirror {
            ids: ids(&["n19", "n25"]),
            mirror: None,
        },
    );
    assert!(p.card("n19").unwrap().mirror && p.card("n25").unwrap().mirror);
    run(
        &mut p,
        Command::CardMirror {
            ids: ids(&["n19"]),
            mirror: Some(false),
        },
    );
    assert!(!p.card("n19").unwrap().mirror);
    run(
        &mut p,
        Command::CardMirror {
            ids: vec![],
            mirror: None,
        },
    );

    run(
        &mut p,
        Command::CardRotate {
            ids: ids(&["n1"]),
            degrees: -90.0,
        },
    );
    assert_eq!(p.card("n1").unwrap().rot, -180.0);
    run(
        &mut p,
        Command::CardRotate {
            ids: ids(&["n1"]),
            degrees: -90.0,
        },
    );
    assert_eq!(p.card("n1").unwrap().rot, 90.0, "normalised to -180 … 180");

    // Islands of the mockup's example mesh.
    let islands = vec![
        BoxFrame::new(0.75, 0.875, 0.25, 1.5, -90.0).corners(),
        BoxFrame::new(1.875, 0.8, 0.25, 0.4, 0.0).corners(),
    ];
    run(
        &mut p,
        Command::CardSet {
            ids: ids(&["n15"]),
            props: props(json!({"cy": 0.8, "mirror": true, "rot": 12})),
        },
    );
    let size = {
        let c = strand_corners(&p, "n16");
        (
            (c[1][0] - c[0][0]).hypot(c[1][1] - c[0][1]),
            (c[3][0] - c[0][0]).hypot(c[3][1] - c[0][1]),
        )
    };
    run(
        &mut p,
        Command::CardFitToIsland {
            ids: ids(&["n15", "n29"]),
            islands: islands.clone(),
        },
    );
    let c = p.card("n15").unwrap();
    assert!(close([c.cx, c.cy], [0.75, 0.875]) && close([c.w, c.h], [0.25, 1.5]));
    assert_eq!((c.rot, c.mirror), (-90.0, false));
    let c = p.card("n29").unwrap();
    assert!(close([c.cx, c.cy], [1.875, 0.8]) && close([c.w, c.h], [0.25, 0.4]));
    // The locked strand keeps its size (the card size did not change here anyway).
    let cs = strand_corners(&p, "n16");
    assert!(((cs[1][0] - cs[0][0]).hypot(cs[1][1] - cs[0][1]) - size.0).abs() < 1e-9);
    assert!(matches!(
        fails(
            &p,
            Command::CardFitToIsland {
                ids: ids(&["n15"]),
                islands: vec![]
            }
        ),
        CommandError::Invalid(_)
    ));
}

#[test]
fn cards_scale_and_resize_as_a_group() {
    let start = sample();
    let group_of = |p: &Project| {
        group_box_of_frames(&[
            p.card("n19").unwrap().frame(),
            p.card("n29").unwrap().frame(),
        ])
    };
    let g0 = group_of(&start);
    // n19: 1.5–1.75 × 0–0.6, n29: 1.5–1.75 × 0.6–1.0.
    assert!(close([g0.cx, g0.cy], [1.625, 0.5]) && close([g0.w, g0.h], [0.25, 1.0]));

    let mut p = start.clone();
    run(
        &mut p,
        Command::CardScaleGroup {
            ids: ids(&["n19", "n29"]),
            factor: 0.5,
        },
    );
    let g = group_of(&p);
    assert!(close([g.cx, g.cy], [g0.cx, g0.cy]) && close([g.w, g.h], [0.125, 0.5]));
    let c = p.card("n19").unwrap();
    assert!(close([c.w, c.h], [0.125, 0.3]) && close([c.cx, c.cy], [1.625, 0.4]));
    assert!(matches!(
        fails(
            &p,
            Command::CardScaleGroup {
                ids: ids(&["n19"]),
                factor: 0.0
            }
        ),
        CommandError::Invalid(_)
    ));

    // Dragging the tip edge of the common frame by -0.5 halves both cards along v.
    let mut p = start.clone();
    run(
        &mut p,
        Command::CardResize {
            ids: ids(&["n19", "n29"]),
            edge: Edge::Tip,
            delta: -0.5,
            symmetric: false,
        },
    );
    let g = group_of(&p);
    assert!(
        close([g.w, g.h], [0.25, 0.5]) && (g.aabb().y0 - 0.0).abs() < 1e-9,
        "the root edge stays"
    );
    assert!(close(
        [p.card("n19").unwrap().h, p.card("n29").unwrap().h],
        [0.3, 0.2]
    ));
    assert!(close(
        [p.card("n19").unwrap().cy, p.card("n29").unwrap().cy],
        [0.15, 0.4]
    ));
    assert_eq!(p.card("n19").unwrap().w, 0.25);

    // One card: its own edge in its own orientation. n1 is rotated by -90°, so its tip edge
    // points right in the document.
    let mut p = start.clone();
    run(
        &mut p,
        Command::CardResize {
            ids: ids(&["n1"]),
            edge: Edge::Tip,
            delta: 0.25,
            symmetric: false,
        },
    );
    let c = p.card("n1").unwrap();
    assert!(
        (c.h - 1.75).abs() < 1e-12 && (c.cx - 0.875).abs() < 1e-12 && (c.cy - 0.125).abs() < 1e-12
    );
    run(
        &mut p,
        Command::CardResize {
            ids: ids(&["n1"]),
            edge: Edge::Left,
            delta: 0.05,
            symmetric: true,
        },
    );
    assert!(
        (p.card("n1").unwrap().w - 0.35).abs() < 1e-12
            && (p.card("n1").unwrap().cy - 0.125).abs() < 1e-12
    );
    assert!(matches!(
        fails(
            &p,
            Command::CardResize {
                ids: ids(&["n1"]),
                edge: Edge::Left,
                delta: -5.0,
                symmetric: false
            }
        ),
        CommandError::Invalid(_)
    ));
}

#[test]
fn custom_spline_commands() {
    let mut p = sample();
    let out = run(
        &mut p,
        Command::SplineAdd {
            card: "n1".into(),
            name: None,
            pts: None,
        },
    );
    assert_eq!(out.created, vec![NodeRef::spline("n33")]);
    let sp = p.spline("n33").unwrap();
    assert_eq!(
        (sp.name.as_str(), sp.pts.len(), sp.visible),
        ("CustomSpline 1", 3, true)
    );
    assert!(p.card("n1").unwrap().open);
    let one = vec![SplinePoint::default()];
    assert!(matches!(
        fails(
            &p,
            Command::SplineAdd {
                card: "n1".into(),
                name: None,
                pts: Some(one.clone())
            }
        ),
        CommandError::Invalid(_)
    ));
    assert!(matches!(
        fails(
            &p,
            Command::SplineSetPoints {
                id: "n33".into(),
                pts: one
            }
        ),
        CommandError::Invalid(_)
    ));

    run(
        &mut p,
        Command::SplineSet {
            ids: ids(&["n22", "n33"]),
            props: props(json!({"visible": false})),
        },
    );
    assert!(!p.spline("n22").unwrap().visible && !p.spline("n33").unwrap().visible);
    assert!(matches!(
        fails(
            &p,
            Command::SplineSet {
                ids: ids(&["n22"]),
                props: props(json!({"pts": []}))
            }
        ),
        CommandError::Invalid(_)
    ));

    // Insert keeps the shape, append and delete change the point count.
    let before = crate::pick::sample_spline(p.card("n19").unwrap(), p.spline("n22").unwrap());
    run(
        &mut p,
        Command::SplineInsertPoint {
            id: "n22".into(),
            seg: 0,
            t: 0.5,
        },
    );
    assert_eq!(p.spline("n22").unwrap().pts.len(), 4);
    let after = crate::pick::sample_spline(p.card("n19").unwrap(), p.spline("n22").unwrap());
    assert!((after.total - before.total).abs() < 1e-4);
    assert!(matches!(
        fails(
            &p,
            Command::SplineInsertPoint {
                id: "n22".into(),
                seg: 3,
                t: 0.5
            }
        ),
        CommandError::Invalid(_)
    ));
    run(
        &mut p,
        Command::SplineAppendPoint {
            id: "n22".into(),
            u: 0.5,
            v: 1.2,
        },
    );
    assert_eq!(p.spline("n22").unwrap().pts.len(), 5);
    assert_eq!(p.spline("n22").unwrap().pts[4].v, 1.2);
    run(
        &mut p,
        Command::SplineDeletePoints {
            id: "n22".into(),
            indices: vec![1, 4],
        },
    );
    let pts = &p.spline("n22").unwrap().pts;
    assert_eq!((pts.len(), pts[1].u, pts[2].u), (3, 0.68, 0.3));
    assert!(matches!(
        fails(
            &p,
            Command::SplineDeletePoints {
                id: "n22".into(),
                indices: vec![0, 1]
            }
        ),
        CommandError::Invalid(_)
    ));

    // Point properties, including the tangent values of the Spline tab.
    run(
        &mut p,
        Command::SplineSetPointProps {
            id: "n22".into(),
            indices: vec![0, 2],
            props: props(json!({"u": 1.4, "corner": true})),
            clamp_to_card: true,
        },
    );
    let pts = &p.spline("n22").unwrap().pts;
    assert_eq!(
        (pts[0].u, pts[2].u, pts[0].corner, pts[1].corner),
        (1.0, 1.0, true, false)
    );
    run(
        &mut p,
        Command::SplineSetPointProps {
            id: "n22".into(),
            indices: vec![1],
            props: props(json!({"tangentAngle": 90, "tangentOut": 0.25, "tangentIn": 0.1})),
            clamp_to_card: false,
        },
    );
    let (card, q) = (p.card("n19").unwrap(), &p.spline("n22").unwrap().pts[1]);
    assert!(
        q.ou.abs() < 1e-12
            && (q.ov - 0.25).abs() < 1e-12
            && q.iu.abs() < 1e-12
            && (q.iv + 0.1).abs() < 1e-12
    );
    assert_eq!(spline::tangent_angle(card.w, card.h, q), 90.0);
    assert!(matches!(
        fails(
            &p,
            Command::SplineSetPointProps {
                id: "n22".into(),
                indices: vec![9],
                props: props(json!({"u": 0})),
                clamp_to_card: false
            }
        ),
        CommandError::Invalid(_)
    ));
    assert!(matches!(
        fails(
            &p,
            Command::SplineSetPointProps {
                id: "n22".into(),
                indices: vec![0],
                props: props(json!({"x": 0})),
                clamp_to_card: false
            }
        ),
        CommandError::Invalid(_)
    ));

    run(
        &mut p,
        Command::SplineAutoTangents {
            id: "n22".into(),
            indices: Some(vec![0]),
        },
    );
    assert!(!p.spline("n22").unwrap().pts[0].corner && p.spline("n22").unwrap().pts[2].corner);
    run(
        &mut p,
        Command::SplineAutoTangents {
            id: "n22".into(),
            indices: None,
        },
    );
    assert!(p.spline("n22").unwrap().pts.iter().all(|q| !q.corner));
    let first = p.spline("n22").unwrap().pts[0].clone();
    run(&mut p, Command::SplineReverse { ids: ids(&["n22"]) });
    let last = &p.spline("n22").unwrap().pts[2];
    assert_eq!(
        (last.u, last.v, last.iu, last.iv),
        (first.u, first.v, first.ou, first.ov)
    );
    run(
        &mut p,
        Command::SplineTranslate {
            ids: ids(&["n22"]),
            du: 0.5,
            dv: -0.25,
        },
    );
    assert_eq!(
        (
            p.spline("n22").unwrap().pts[2].u,
            p.spline("n22").unwrap().pts[2].v
        ),
        (first.u + 0.5, first.v - 0.25)
    );
    run(&mut p, Command::SplineStraighten { ids: ids(&["n22"]) });
    let pts = &p.spline("n22").unwrap().pts;
    assert!(
        (pts[1].u - (pts[0].u + pts[2].u) / 2.0).abs() < 1e-12
            && (pts[1].v - (pts[0].v + pts[2].v) / 2.0).abs() < 1e-12
    );
    assert_unique_ids(&p);
}

#[test]
fn strand_add_in_cards_and_on_splines() {
    let mut p = sample();
    let out = run(
        &mut p,
        Command::StrandAdd {
            parent: NodeRef::card("n1"),
            name: None,
            props: Props::new(),
        },
    );
    assert_eq!(out.selection, Some(vec![NodeRef::strand("n33")]));
    let s = p.strand("n33").unwrap();
    assert_eq!(
        (s.name.as_str(), s.seed, s.count, s.spread),
        ("Strand 3", 3, 200, 0.85)
    );
    assert_eq!(p.card("n1").unwrap().strands.last().unwrap().id, "n33");

    // On a spline: narrow, fewer splines; card and spline rows open.
    run(
        &mut p,
        Command::SplineSet {
            ids: ids(&["n22"]),
            props: props(json!({"open": false})),
        },
    );
    run(
        &mut p,
        Command::StrandAdd {
            parent: NodeRef::spline("n22"),
            name: Some("Strähne".into()),
            props: props(json!({"count": 12})),
        },
    );
    let s = p.strand("n34").unwrap();
    assert_eq!((s.name.as_str(), s.spread, s.count), ("Strähne", 0.25, 12));
    assert_eq!(p.materials[0].find_strand("n34").unwrap().spline, Some(0));
    assert!(p.card("n19").unwrap().open && p.spline("n22").unwrap().open);
    // A strand or modifier as parent means "next to it".
    run(
        &mut p,
        Command::StrandAdd {
            parent: NodeRef::strand("n23"),
            name: None,
            props: Props::new(),
        },
    );
    assert_eq!(p.materials[0].find_strand("n35").unwrap().spline, Some(0));
    run(
        &mut p,
        Command::StrandAdd {
            parent: NodeRef::modifier("n21"),
            name: None,
            props: Props::new(),
        },
    );
    assert_eq!(p.materials[0].find_strand("n36").unwrap().spline, None);
    assert_eq!(p.strand("n36").unwrap().name, "Strand 5");

    let bad = |props_json: Value| {
        fails(
            &p,
            Command::StrandAdd {
                parent: NodeRef::card("n1"),
                name: None,
                props: props(props_json),
            },
        )
    };
    assert!(matches!(
        bad(json!({"colRoot": "brown"})),
        CommandError::Invalid(_)
    ));
    assert!(matches!(bad(json!({"mods": []})), CommandError::Invalid(_)));
    assert!(matches!(
        bad(json!({"count": "many"})),
        CommandError::Invalid(_)
    ));
    assert_eq!(
        fails(
            &p,
            Command::StrandAdd {
                parent: NodeRef::card("zz"),
                name: None,
                props: Props::new()
            }
        ),
        CommandError::NotFound {
            kind: NodeKind::Card,
            id: "zz".into()
        }
    );
    assert_unique_ids(&p);
}

#[test]
fn strand_set_for_one_and_many() {
    let mut p = sample();
    run(
        &mut p,
        Command::StrandSet {
            ids: ids(&["n2", "n23", "n30"]),
            props: props(
                json!({"count": 77.0, "thickPts": [{"t": 0.5, "v": 3}], "colTip": "#FFF", "tipStart": 50}),
            ),
            clamp_to_card: false,
        },
    );
    for id in ["n2", "n23", "n30"] {
        let s = p.strand(id).unwrap();
        assert_eq!(
            (s.count, s.thick_pts.len(), s.col_tip.as_str(), s.tip_start),
            (77, 1, "#FFF", 50.0)
        );
    }
    assert_eq!(p.strand("n5").unwrap().count, 36);

    // Border snapping: a strand that is positioned stays inside its card.
    run(
        &mut p,
        Command::StrandSet {
            ids: ids(&["n20"]),
            props: props(json!({"spread": 0.5, "length": 0.5})),
            clamp_to_card: true,
        },
    );
    run(
        &mut p,
        Command::StrandSet {
            ids: ids(&["n20"]),
            props: props(json!({"pos": 2.0, "offV": -1.0})),
            clamp_to_card: true,
        },
    );
    let s = p.strand("n20").unwrap();
    assert!((s.pos - 0.75).abs() < 1e-12 && s.off_v.abs() < 1e-12);
    run(
        &mut p,
        Command::StrandSet {
            ids: ids(&["n20"]),
            props: props(json!({"pos": 2.0})),
            clamp_to_card: false,
        },
    );
    assert_eq!(p.strand("n20").unwrap().pos, 2.0);
    // On a spline `pos` is a lateral offset and is not clamped.
    run(
        &mut p,
        Command::StrandSet {
            ids: ids(&["n23"]),
            props: props(json!({"pos": 2.0})),
            clamp_to_card: true,
        },
    );
    assert_eq!(p.strand("n23").unwrap().pos, 2.0);

    assert!(matches!(
        fails(&p, Command::strand_set(&["n2"], "colRoot", "#12345")),
        CommandError::Invalid(_)
    ));
    assert!(matches!(
        fails(&p, Command::strand_set(&["n2"], "id", "x")),
        CommandError::Invalid(_)
    ));
    assert!(matches!(
        fails(&p, Command::strand_set(&["n2"], "count", json!(null))),
        CommandError::Invalid(_)
    ));
    assert!(matches!(
        fails(&p, Command::strand_set(&["n3"], "count", 1)),
        CommandError::NotFound { .. }
    ));
}

#[test]
fn strands_move_between_cards_and_splines() {
    let mut p = sample();
    // Onto a spline: placement is reset, the strand follows the curve from now on.
    run(
        &mut p,
        Command::StrandSet {
            ids: ids(&["n16"]),
            props: props(json!({"pos": 0.2, "rot": 30})),
            clamp_to_card: false,
        },
    );
    let out = run(
        &mut p,
        Command::StrandMove {
            ids: ids(&["n16", "n2"]),
            target: NodeRef::spline("n22"),
        },
    );
    assert_eq!(
        out.selection,
        Some(vec![NodeRef::strand("n16"), NodeRef::strand("n2")])
    );
    let on_spline: Vec<&str> = p
        .spline("n22")
        .unwrap()
        .strands
        .iter()
        .map(|s| s.id.as_str())
        .collect();
    assert_eq!(on_spline, ["n23", "n16", "n2"]);
    let s = p.strand("n16").unwrap();
    assert_eq!((s.pos, s.rot, s.lock), (0.5, 0.0, false));
    assert!(p.card("n15").unwrap().strands.is_empty());
    assert_eq!(p.card("n1").unwrap().strands.len(), 1);
    assert_eq!(s.mods.len(), 2, "modifiers travel with the strand");

    // Behind another strand of the same spline: only the order changes, placement stays.
    run(
        &mut p,
        Command::StrandSet {
            ids: ids(&["n2"]),
            props: props(json!({"pos": 0.7})),
            clamp_to_card: false,
        },
    );
    run(
        &mut p,
        Command::StrandMove {
            ids: ids(&["n2"]),
            target: NodeRef::strand("n23"),
        },
    );
    let on_spline: Vec<&str> = p
        .spline("n22")
        .unwrap()
        .strands
        .iter()
        .map(|s| s.id.as_str())
        .collect();
    assert_eq!(on_spline, ["n23", "n2", "n16"]);
    assert_eq!(p.strand("n2").unwrap().pos, 0.7);

    // Back into a card: appended, values untouched.
    run(
        &mut p,
        Command::StrandMove {
            ids: ids(&["n2"]),
            target: NodeRef::card("n29"),
        },
    );
    let in_card: Vec<&str> = p
        .card("n29")
        .unwrap()
        .strands
        .iter()
        .map(|s| s.id.as_str())
        .collect();
    assert_eq!(in_card, ["n30", "n2"]);
    assert!(p.card("n29").unwrap().open);
    // Next to a strand in a card.
    run(
        &mut p,
        Command::StrandMove {
            ids: ids(&["n16"]),
            target: NodeRef::strand("n8"),
        },
    );
    let in_card: Vec<&str> = p
        .card("n7")
        .unwrap()
        .strands
        .iter()
        .map(|s| s.id.as_str())
        .collect();
    assert_eq!(in_card, ["n8", "n16", "n12"]);

    // Onto itself: nothing happens. Onto a modifier or a missing target: error.
    let before = p.clone();
    let out = run(
        &mut p,
        Command::StrandMove {
            ids: ids(&["n8", "n16"]),
            target: NodeRef::strand("n16"),
        },
    );
    assert_eq!((p == before, out.selection), (true, None));
    assert!(matches!(
        fails(
            &p,
            Command::StrandMove {
                ids: ids(&["n8"]),
                target: NodeRef::modifier("n3")
            }
        ),
        CommandError::Invalid(_)
    ));
    assert!(matches!(
        fails(
            &p,
            Command::StrandMove {
                ids: ids(&["n8", "zz"]),
                target: NodeRef::card("n1")
            }
        ),
        CommandError::NotFound { .. }
    ));
    assert_unique_ids(&p);
    assert_eq!(p.strand_count(), 9);
}

#[test]
fn strand_placement_buttons_and_boxes() {
    let mut p = sample();
    run(
        &mut p,
        Command::StrandSet {
            ids: ids(&["n20", "n23"]),
            props: props(json!({"pos": 0.2, "offV": 0.3, "length": 0.4, "spread": 0.3})),
            clamp_to_card: false,
        },
    );
    run(
        &mut p,
        Command::StrandCenter {
            ids: ids(&["n20", "n23"]),
        },
    );
    let (in_card, on_spline) = (p.strand("n20").unwrap(), p.strand("n23").unwrap());
    assert!(
        (in_card.pos - 0.5).abs() < 1e-12 && (in_card.off_v - 0.3).abs() < 1e-12,
        "centred along the card: (1 - 0.4) / 2"
    );
    assert_eq!(
        (on_spline.pos, on_spline.off_v),
        (0.5, 0.3),
        "on a spline only the lateral offset is centred"
    );
    run(&mut p, Command::StrandFitU { ids: ids(&["n20"]) });
    run(
        &mut p,
        Command::StrandFitV {
            ids: ids(&["n20", "n23"]),
        },
    );
    let s = p.strand("n20").unwrap();
    assert_eq!((s.pos, s.spread, s.off_v, s.length), (0.5, 1.0, 0.0, 1.0));
    assert_eq!(
        (
            p.strand("n23").unwrap().off_v,
            p.strand("n23").unwrap().length,
            p.strand("n23").unwrap().spread
        ),
        (0.0, 1.0, 0.3)
    );

    // Boxes in card-local units (card n19 is 0.25 × 0.6).
    let frame = BoxFrame::new(0.1, 0.3, 0.05, 0.2, 15.0);
    run(
        &mut p,
        Command::StrandSetBoxes {
            boxes: vec![StrandBox {
                id: "n20".into(),
                frame,
                amp_k: Some(0.5),
            }],
            clamp_to_card: false,
        },
    );
    let s = p.strand("n20").unwrap();
    assert!(
        (s.pos - 0.4).abs() < 1e-12
            && (s.spread - 0.2).abs() < 1e-12
            && (s.length - 1.0 / 3.0).abs() < 1e-12
    );
    assert!((s.off_v - (0.5 - 1.0 / 6.0)).abs() < 1e-12);
    assert_eq!((s.rot, s.amp_k), (15.0, 0.5));
    let b = strand_box(p.card("n19").unwrap(), s);
    assert!(close([b.cx, b.cy], [0.1, 0.3]) && close([b.w, b.h], [0.05, 0.2]));
    // Clamped into the card.
    let frame = BoxFrame::new(-1.0, 9.0, 0.05, 0.2, 0.0);
    run(
        &mut p,
        Command::StrandSetBoxes {
            boxes: vec![StrandBox {
                id: "n20".into(),
                frame,
                amp_k: None,
            }],
            clamp_to_card: true,
        },
    );
    let b = strand_box(p.card("n19").unwrap(), p.strand("n20").unwrap());
    assert!(close([b.cx, b.cy], [0.025, 0.5]));
    assert_eq!(p.strand("n20").unwrap().amp_k, 0.5);
    assert!(matches!(
        fails(
            &p,
            Command::StrandSetBoxes {
                boxes: vec![StrandBox {
                    id: "n23".into(),
                    frame,
                    amp_k: None
                }],
                clamp_to_card: false
            }
        ),
        CommandError::Invalid(_)
    ));
}

#[test]
fn modifier_stack_commands() {
    let mut p = sample();
    let out = run(
        &mut p,
        Command::ModifierAdd {
            strands: ids(&["n2", "n23"]),
            kind: "bend".into(),
            props: props(json!({"angle": -45, "visible": false})),
        },
    );
    assert_eq!(
        out.created,
        vec![NodeRef::modifier("n33"), NodeRef::modifier("n34")]
    );
    let m = p.strand("n2").unwrap().mods.last().unwrap();
    assert!(matches!(&m.kind, ModifierKind::Bend(b) if b.angle == -45.0 && b.start == 0.0));
    assert!(!m.visible && p.strand("n2").unwrap().open);
    assert_eq!(p.strand("n23").unwrap().mods.len(), 2);
    assert!(matches!(
        fails(
            &p,
            Command::ModifierAdd {
                strands: ids(&["n2"]),
                kind: "braid".into(),
                props: Props::new()
            }
        ),
        CommandError::Invalid(_)
    ));
    assert!(matches!(
        fails(
            &p,
            Command::ModifierAdd {
                strands: ids(&["n2"]),
                kind: "wave".into(),
                props: props(json!({"angle": 1}))
            }
        ),
        CommandError::Invalid(_)
    ));

    // Several modifiers at once; values above the slider range are taken as they are.
    run(
        &mut p,
        Command::ModifierSet {
            ids: ids(&["n33", "n34"]),
            props: props(json!({"angle": 720, "rand": 0.5, "visible": true})),
        },
    );
    for id in ["n33", "n34"] {
        let m = p.modifier(id).unwrap();
        assert_eq!(
            (m.kind.get("angle"), m.kind.get("rand"), m.visible),
            (Some(720.0), Some(0.5), true)
        );
    }
    run(&mut p, Command::modifier_set(&["n6"], "amp", 9.5));
    assert_eq!(p.modifier("n6").unwrap().kind.get("amp"), Some(9.5));
    assert!(matches!(
        fails(&p, Command::modifier_set(&["n6"], "strength", 1)),
        CommandError::Invalid(_)
    ));
    assert!(matches!(
        fails(&p, Command::modifier_set(&["n6"], "amp", "x")),
        CommandError::Invalid(_)
    ));
    assert!(matches!(
        fails(&p, Command::modifier_set(&["n6"], "visible", 1)),
        CommandError::Invalid(_)
    ));
    assert!(matches!(
        fails(&p, Command::modifier_set(&["n2"], "amp", 1)),
        CommandError::NotFound { .. }
    ));

    // n8 has clump n9, taper n10, bend n11.
    let order = |p: &Project| {
        p.strand("n8")
            .unwrap()
            .mods
            .iter()
            .map(|m| m.id.clone())
            .collect::<Vec<_>>()
    };
    run(
        &mut p,
        Command::ModifierMove {
            id: "n11".into(),
            index: 0,
        },
    );
    assert_eq!(order(&p), ["n11", "n9", "n10"]);
    run(
        &mut p,
        Command::ModifierMove {
            id: "n11".into(),
            index: 1,
        },
    );
    assert_eq!(order(&p), ["n9", "n11", "n10"]);
    run(
        &mut p,
        Command::ModifierMove {
            id: "n9".into(),
            index: 99,
        },
    );
    assert_eq!(order(&p), ["n11", "n10", "n9"]);
    assert_unique_ids(&p);
}

#[test]
fn delete_and_duplicate_every_kind() {
    let mut p = sample();
    let out = run(
        &mut p,
        Command::delete(NodeKind::Modifier, &["n3", "n4", "n6"]),
    );
    assert_eq!(
        out.selection,
        Some(vec![NodeRef::strand("n2"), NodeRef::strand("n5")])
    );
    assert!(p.strand("n2").unwrap().mods.is_empty() && p.modifier("n6").is_none());
    let out = run(&mut p, Command::delete(NodeKind::Strand, &["n2", "n23"]));
    assert_eq!(out.selection, Some(vec![]));
    assert!(p.strand("n2").is_none() && p.spline("n22").unwrap().strands.is_empty());
    run(&mut p, Command::delete(NodeKind::Spline, &["n22"]));
    assert!(p.card("n19").unwrap().splines.is_empty());
    run(&mut p, Command::delete(NodeKind::Card, &["n1", "n29"]));
    assert_eq!(
        p.materials[0]
            .cards
            .iter()
            .map(|c| c.id.as_str())
            .collect::<Vec<_>>(),
        ["n7", "n15", "n19", "n25"]
    );
    assert_eq!(
        fails(&p, Command::delete(NodeKind::Card, &["n7", "n1"])),
        CommandError::NotFound {
            kind: NodeKind::Card,
            id: "n1".into()
        }
    );

    let mut p = sample();
    let out = run(&mut p, Command::duplicate(NodeKind::Card, &["n19"]));
    assert_eq!(out.selection, Some(vec![NodeRef::card("n33")]));
    let (orig, copy) = (p.card("n19").unwrap(), p.card("n33").unwrap());
    assert_eq!(
        p.materials[0].card_index("n33"),
        Some(4),
        "right behind the original"
    );
    assert_eq!(copy.name, "Card_Fringe_copy");
    assert!(close([copy.cx, copy.cy], [orig.cx + 0.04, orig.cy + 0.04]));
    assert_eq!(
        (
            copy.strands.len(),
            copy.splines.len(),
            copy.splines[0].strands.len()
        ),
        (1, 1, 1)
    );
    assert_eq!(copy.strands[0].mods[0].kind, orig.strands[0].mods[0].kind);

    let out = run(&mut p, Command::duplicate(NodeKind::Strand, &["n2", "n23"]));
    let new: Vec<String> = out.created.iter().map(|n| n.id.clone()).collect();
    let (a, b) = (p.strand(&new[0]).unwrap(), p.strand(&new[1]).unwrap());
    assert_eq!((a.name.as_str(), a.seed), ("Base Dense copy", 4));
    assert_eq!(p.card("n1").unwrap().strands[1].id, new[0]);
    assert_eq!((b.name.as_str(), b.seed), ("Swoosh copy", 12));
    assert_eq!(p.spline("n22").unwrap().strands[1].id, new[1]);
    assert_eq!(a.mods.len(), 2);

    let out = run(&mut p, Command::duplicate(NodeKind::Spline, &["n22"]));
    let sp = p.spline(&out.created[0].id).unwrap();
    assert_eq!(sp.name, "CustomSpline 1 copy");
    assert!(
        (sp.pts[0].u - 0.33).abs() < 1e-12,
        "shifted so it does not hide the original"
    );
    assert_eq!(sp.strands.len(), 2);

    let out = run(&mut p, Command::duplicate(NodeKind::Modifier, &["n9"]));
    let mods = &p.strand("n8").unwrap().mods;
    assert_eq!(
        (mods.len(), mods[1].id.as_str()),
        (4, out.created[0].id.as_str())
    );
    assert_eq!(mods[1].kind, mods[0].kind);
    assert_unique_ids(&p);
}

#[test]
fn rename_and_visibility() {
    let mut p = sample();
    run(
        &mut p,
        Command::Rename {
            kind: NodeKind::Card,
            id: "n1".into(),
            name: "  Hinterkopf  ".into(),
        },
    );
    run(
        &mut p,
        Command::Rename {
            kind: NodeKind::Strand,
            id: "n23".into(),
            name: "Locke".into(),
        },
    );
    run(
        &mut p,
        Command::Rename {
            kind: NodeKind::Spline,
            id: "n22".into(),
            name: "Kurve".into(),
        },
    );
    assert_eq!(p.card("n1").unwrap().name, "Hinterkopf");
    assert_eq!(
        (
            p.strand("n23").unwrap().name.as_str(),
            p.spline("n22").unwrap().name.as_str()
        ),
        ("Locke", "Kurve")
    );
    assert!(matches!(
        fails(
            &p,
            Command::Rename {
                kind: NodeKind::Card,
                id: "n1".into(),
                name: "   ".into()
            }
        ),
        CommandError::Invalid(_)
    ));
    assert!(matches!(
        fails(
            &p,
            Command::Rename {
                kind: NodeKind::Modifier,
                id: "n3".into(),
                name: "x".into()
            }
        ),
        CommandError::Invalid(_)
    ));

    run(
        &mut p,
        Command::set_visible(NodeKind::Card, &["n1", "n7"], false),
    );
    run(
        &mut p,
        Command::set_visible(NodeKind::Strand, &["n16", "n23"], false),
    );
    run(
        &mut p,
        Command::set_visible(NodeKind::Spline, &["n22"], false),
    );
    run(
        &mut p,
        Command::set_visible(NodeKind::Modifier, &["n21", "n24"], false),
    );
    assert!(!p.card("n7").unwrap().visible && !p.strand("n23").unwrap().visible);
    assert!(!p.spline("n22").unwrap().visible && !p.modifier("n24").unwrap().visible);
    assert!(
        p.card("n15").unwrap().visible,
        "hiding a strand does not hide its card"
    );
    run(&mut p, Command::set_visible(NodeKind::Card, &["n1"], true));
    assert!(p.card("n1").unwrap().visible && !p.card("n7").unwrap().visible);
    run(&mut p, Command::ShowAll);
    let visible = sample();
    let mut renamed = p.clone();
    renamed.card_mut("n1").unwrap().name = visible.card("n1").unwrap().name.clone();
    renamed.strand_mut("n23").unwrap().name = "Swoosh".into();
    renamed.spline_mut("n22").unwrap().name = "CustomSpline 1".into();
    assert_eq!(
        renamed, visible,
        "everything is visible again, modifiers included"
    );
}

#[test]
fn paste_from_the_clipboard() {
    let start = sample();
    let copy = |kind, list: &[&str]| Clipboard::copy(&start, kind, &ids(list)).unwrap();

    // Modifiers go into every target strand; a modifier target means its strand.
    let mut p = start.clone();
    let clip = copy(NodeKind::Modifier, &["n9", "n11"]);
    let out = run(
        &mut p,
        Command::Paste {
            clipboard: clip.clone(),
            targets: vec![NodeRef::strand("n2"), NodeRef::modifier("n24")],
            material: None,
            moved: false,
        },
    );
    assert_eq!(out.created.len(), 4);
    let kinds = |id: &str| {
        p.strand(id)
            .unwrap()
            .mods
            .iter()
            .map(|m| m.kind.tag().to_owned())
            .collect::<Vec<_>>()
    };
    assert_eq!(kinds("n2"), ["clump", "frizz", "clump", "bend"]);
    assert_eq!(kinds("n23"), ["clump", "clump", "bend"]);
    assert_eq!(
        p.strand("n8").unwrap().mods.len(),
        3,
        "the source is untouched"
    );
    assert!(matches!(
        fails(
            &p,
            Command::Paste {
                clipboard: clip.clone(),
                targets: vec![],
                material: None,
                moved: false,
            }
        ),
        CommandError::Invalid(_)
    ));
    assert!(matches!(
        fails(
            &p,
            Command::Paste {
                clipboard: clip,
                targets: vec![NodeRef::card("n1")],
                material: None,
                moved: false,
            }
        ),
        CommandError::Invalid(_)
    ));
    assert_unique_ids(&p);

    // Strands go into cards, onto splines, or next to the selected strand.
    let mut p = start.clone();
    let clip = copy(NodeKind::Strand, &["n16"]);
    let out = run(
        &mut p,
        Command::Paste {
            clipboard: clip.clone(),
            targets: vec![
                NodeRef::card("n29"),
                NodeRef::spline("n22"),
                NodeRef::strand("n30"),
                NodeRef::modifier("n3"),
            ],
            material: None,
            moved: false,
        },
    );
    // n30 lives in card n29, which is already a target: three hosts, three copies.
    assert_eq!(out.created.len(), 3);
    let in_card = p.card("n29").unwrap().strands.last().unwrap();
    assert_eq!(
        (in_card.name.as_str(), in_card.lock, in_card.mods.len()),
        ("Sparse", true, 2)
    );
    let on_spline = p.spline("n22").unwrap().strands.last().unwrap();
    assert_eq!((on_spline.lock, on_spline.rot), (false, 0.0));
    assert_eq!(p.card("n1").unwrap().strands.len(), 3);
    assert!(matches!(
        fails(
            &p,
            Command::Paste {
                clipboard: clip,
                targets: vec![],
                material: None,
                moved: false,
            }
        ),
        CommandError::Invalid(_)
    ));
    assert_unique_ids(&p);

    // Splines go into the cards of the targets.
    let mut p = start.clone();
    let clip = copy(NodeKind::Spline, &["n22"]);
    let out = run(
        &mut p,
        Command::Paste {
            clipboard: clip.clone(),
            targets: vec![
                NodeRef::card("n1"),
                NodeRef::strand("n2"),
                NodeRef::strand("n26"),
            ],
            material: None,
            moved: false,
        },
    );
    assert_eq!(out.created.len(), 2);
    assert_eq!(
        (
            p.card("n1").unwrap().splines.len(),
            p.card("n25").unwrap().splines.len()
        ),
        (1, 1)
    );
    assert_eq!(p.card("n25").unwrap().splines[0].strands.len(), 1);
    assert!(matches!(
        fails(
            &p,
            Command::Paste {
                clipboard: clip,
                targets: vec![],
                material: None,
                moved: false,
            }
        ),
        CommandError::Invalid(_)
    ));
    assert_unique_ids(&p);

    // Cards become new cards at the end, a little offset.
    let mut p = start.clone();
    let out = run(
        &mut p,
        Command::Paste {
            clipboard: copy(NodeKind::Card, &["n19", "n1"]),
            targets: vec![],
            material: None,
            moved: false,
        },
    );
    assert_eq!(out.selection.unwrap().len(), 2);
    assert_eq!(p.materials[0].cards.len(), 8);
    assert_eq!(
        (
            p.materials[0].cards[6].name.as_str(),
            p.materials[0].cards[7].name.as_str()
        ),
        ("Card_Fringe_copy", "Card_Long_Base_copy")
    );
    assert!(close(
        [p.materials[0].cards[6].cx, p.materials[0].cards[6].cy],
        [1.665, 0.34]
    ));
    assert_unique_ids(&p);

    // Cut = copy + delete, then paste elsewhere.
    let mut p = start.clone();
    let clip = copy(NodeKind::Strand, &["n30"]);
    run(&mut p, Command::delete(NodeKind::Strand, &["n30"]));
    run(
        &mut p,
        Command::Paste {
            clipboard: clip,
            targets: vec![NodeRef::card("n25")],
            material: None,
            moved: false,
        },
    );
    assert_eq!(p.strand_count(), 9);
    assert_eq!(p.card("n25").unwrap().strands[1].name, "Wisps");
}

#[test]
fn presets_apply_to_strands_cards_and_splines() {
    let lib = crate::presets::PresetLibrary::defaults();
    let blonde = lib.colors[1].v.clone();
    let mut p = sample();
    // A card: all its strands, those on splines included.
    run(
        &mut p,
        Command::PresetApplyColor {
            values: blonde.clone(),
            targets: vec![NodeRef::card("n19")],
        },
    );
    assert_eq!(p.strand("n20").unwrap().col_tip, "#f1dcae");
    assert_eq!(p.strand("n23").unwrap().col_root, "#8a6a3a");
    assert_eq!(p.strand("n26").unwrap().col_tip, "#b08352");
    assert_eq!(
        p.strand("n20").unwrap().grad_len,
        0.9,
        "the built-in presets only set the two colours"
    );
    // A spline: the strands on it. A modifier: its strand.
    let red = lib.colors[3].v.clone();
    run(
        &mut p,
        Command::PresetApplyColor {
            values: red,
            targets: vec![NodeRef::spline("n22"), NodeRef::modifier("n3")],
        },
    );
    assert_eq!(
        (
            p.strand("n23").unwrap().col_root.as_str(),
            p.strand("n20").unwrap().col_root.as_str()
        ),
        ("#4a140a", "#8a6a3a")
    );
    assert_eq!(p.strand("n2").unwrap().col_root, "#4a140a");
    // Nothing to colour is an error, so is a broken colour.
    run(
        &mut p,
        Command::CardAdd {
            name: None,
            frame: None,
            with_strand: false,
            material: None,
        },
    );
    let empty = p.materials[0].cards.last().unwrap().id.clone();
    assert!(matches!(
        fails(
            &p,
            Command::PresetApplyColor {
                values: blonde,
                targets: vec![NodeRef::card(empty.clone())]
            }
        ),
        CommandError::Invalid(_)
    ));
    assert!(matches!(
        fails(
            &p,
            Command::PresetApplyColor {
                values: ColorValues::colors("red", "#fff"),
                targets: vec![NodeRef::strand("n2")]
            }
        ),
        CommandError::Invalid(_)
    ));

    // Strand preset on a strand: shape and modifiers are replaced, placement and colour stay.
    let wisps = &lib.strands[1];
    let before = p.strand("n2").unwrap().clone();
    let cmd = |targets| Command::PresetApplyStrand {
        name: wisps.name.clone(),
        shape: wisps.v.clone(),
        targets,
    };
    let out = run(&mut p, cmd(vec![NodeRef::strand("n2")]));
    assert_eq!(
        (out.created.len(), out.selection),
        (0, Some(vec![NodeRef::strand("n2")]))
    );
    let s = p.strand("n2").unwrap();
    assert_eq!(
        (s.count, s.seed, s.fan, s.tip_start, s.thick_root),
        (28, 8, 1.3, 70.0, 1.3)
    );
    assert_eq!(
        s.mods.iter().map(|m| m.kind.tag()).collect::<Vec<_>>(),
        ["frizz", "wave"]
    );
    assert_eq!(
        (s.name.as_str(), s.spread, s.col_root.as_str()),
        ("Base Dense", before.spread, before.col_root.as_str())
    );
    assert_eq!(
        s.thick_pts, before.thick_pts,
        "the preset has no thickness points, so they stay"
    );
    // On a card or a spline: a new strand with the preset's name.
    let out = run(
        &mut p,
        cmd(vec![NodeRef::card(empty.clone()), NodeRef::spline("n22")]),
    );
    assert_eq!(out.created.len(), 2);
    let in_card = p.strand(&out.created[0].id).unwrap();
    assert_eq!(
        (
            in_card.name.as_str(),
            in_card.count,
            in_card.spread,
            in_card.mods.len()
        ),
        ("Thin wisps", 28, 0.85, 2)
    );
    let on_spline = p.strand(&out.created[1].id).unwrap();
    assert_eq!(
        (
            on_spline.spread,
            p.materials[0].find_strand(&on_spline.id).unwrap().spline
        ),
        (0.25, Some(0))
    );
    assert_unique_ids(&p);
}

#[test]
fn command_names_are_stable_json() {
    let b = BoxFrame::new(0.0, 0.0, 1.0, 1.0, 0.0);
    let n = || ids(&["n1"]);
    let all: Vec<(&str, Command)> = vec![
        (
            "document_set",
            Command::DocumentSet {
                props: props(json!({"ratio": 2})),
                material: None,
            },
        ),
        (
            "bake_set",
            Command::BakeSet {
                props: Props::new(),
            },
        ),
        (
            "scene_set",
            Command::SceneSet {
                mesh_file: "a.fbx".into(),
            },
        ),
        (
            "project_replace",
            Command::ProjectReplace {
                project: Box::new(sample()),
            },
        ),
        (
            "card_add",
            Command::CardAdd {
                name: Some("A".into()),
                frame: Some(b),
                with_strand: false,
                material: None,
            },
        ),
        ("card_set", Command::card_set(&["n1"], "w", 0.3)),
        (
            "card_mirror",
            Command::CardMirror {
                ids: n(),
                mirror: Some(true),
            },
        ),
        (
            "card_rotate",
            Command::CardRotate {
                ids: n(),
                degrees: 90.0,
            },
        ),
        (
            "card_fit_to_island",
            Command::CardFitToIsland {
                ids: n(),
                islands: vec![b.corners()],
            },
        ),
        (
            "card_transform",
            Command::CardTransform {
                frames: vec![CardFrame {
                    id: "n1".into(),
                    frame: b,
                }],
            },
        ),
        (
            "card_scale_group",
            Command::CardScaleGroup {
                ids: n(),
                factor: 2.0,
            },
        ),
        (
            "card_resize",
            Command::CardResize {
                ids: n(),
                edge: Edge::Tip,
                delta: 0.1,
                symmetric: true,
            },
        ),
        (
            "spline_add",
            Command::SplineAdd {
                card: "n1".into(),
                name: None,
                pts: Some(CustomSpline::default_points()),
            },
        ),
        (
            "spline_set",
            Command::SplineSet {
                ids: n(),
                props: Props::new(),
            },
        ),
        (
            "spline_set_points",
            Command::SplineSetPoints {
                id: "n22".into(),
                pts: CustomSpline::default_points(),
            },
        ),
        (
            "spline_insert_point",
            Command::SplineInsertPoint {
                id: "n22".into(),
                seg: 0,
                t: 0.5,
            },
        ),
        (
            "spline_append_point",
            Command::SplineAppendPoint {
                id: "n22".into(),
                u: 0.5,
                v: 1.0,
            },
        ),
        (
            "spline_delete_points",
            Command::SplineDeletePoints {
                id: "n22".into(),
                indices: vec![1],
            },
        ),
        (
            "spline_set_point_props",
            Command::SplineSetPointProps {
                id: "n22".into(),
                indices: vec![0],
                props: Props::new(),
                clamp_to_card: true,
            },
        ),
        (
            "spline_auto_tangents",
            Command::SplineAutoTangents {
                id: "n22".into(),
                indices: None,
            },
        ),
        ("spline_straighten", Command::SplineStraighten { ids: n() }),
        ("spline_reverse", Command::SplineReverse { ids: n() }),
        (
            "spline_translate",
            Command::SplineTranslate {
                ids: n(),
                du: 0.1,
                dv: 0.0,
            },
        ),
        (
            "strand_add",
            Command::StrandAdd {
                parent: NodeRef::card("n1"),
                name: None,
                props: Props::new(),
            },
        ),
        ("strand_set", Command::strand_set(&["n2"], "count", 10)),
        (
            "strand_move",
            Command::StrandMove {
                ids: n(),
                target: NodeRef::spline("n22"),
            },
        ),
        ("strand_center", Command::StrandCenter { ids: n() }),
        ("strand_fit_u", Command::StrandFitU { ids: n() }),
        ("strand_fit_v", Command::StrandFitV { ids: n() }),
        (
            "strand_set_boxes",
            Command::StrandSetBoxes {
                boxes: vec![StrandBox {
                    id: "n2".into(),
                    frame: b,
                    amp_k: Some(2.0),
                }],
                clamp_to_card: false,
            },
        ),
        (
            "modifier_add",
            Command::ModifierAdd {
                strands: n(),
                kind: "wave".into(),
                props: Props::new(),
            },
        ),
        ("modifier_set", Command::modifier_set(&["n3"], "count", 3)),
        (
            "modifier_move",
            Command::ModifierMove {
                id: "n3".into(),
                index: 1,
            },
        ),
        ("delete", Command::delete(NodeKind::Strand, &["n2"])),
        ("duplicate", Command::duplicate(NodeKind::Card, &["n1"])),
        (
            "rename",
            Command::Rename {
                kind: NodeKind::Spline,
                id: "n22".into(),
                name: "x".into(),
            },
        ),
        (
            "set_visible",
            Command::set_visible(NodeKind::Modifier, &["n3"], false),
        ),
        ("show_all", Command::ShowAll),
        (
            "paste",
            Command::Paste {
                clipboard: Clipboard::copy(&sample(), NodeKind::Strand, &ids(&["n2"])).unwrap(),
                targets: vec![NodeRef::card("n1")],
                material: None,
                moved: false,
            },
        ),
        (
            "preset_apply_color",
            Command::PresetApplyColor {
                values: ColorValues::colors("#000000", "#ffffff"),
                targets: vec![NodeRef::strand("n2")],
            },
        ),
        (
            "preset_apply_strand",
            Command::PresetApplyStrand {
                name: "P".into(),
                shape: StrandShape::from_strand(&Strand::default()),
                targets: vec![NodeRef::card("n1")],
            },
        ),
        (
            "settings_paste",
            Command::SettingsPaste {
                settings: Settings::copy(&sample(), &NodeRef::modifier("n6")).unwrap(),
                targets: vec![NodeRef::modifier("n17")],
                materials: Vec::new(),
            },
        ),
    ];
    for (name, cmd) in &all {
        let json = serde_json::to_value(cmd).unwrap();
        assert_eq!(json["cmd"], *name);
        let back: Command = serde_json::from_value(json).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(back, *cmd, "{name}");
    }
    // Kinds and node references use lower-case names as well.
    assert_eq!(
        serde_json::to_value(Command::delete(NodeKind::Spline, &["n22"])).unwrap(),
        json!({"cmd": "delete", "kind": "spline", "ids": ["n22"]})
    );
    assert_eq!(
        serde_json::to_value(NodeRef::modifier("n3")).unwrap(),
        json!({"kind": "modifier", "id": "n3"})
    );
    assert!(serde_json::from_value::<Command>(json!({"cmd": "explode"})).is_err());
    assert!(
        serde_json::from_value::<Command>(json!({"cmd": "strand_set"})).is_err(),
        "ids and props are required"
    );
}

#[test]
fn every_command_keeps_ids_unique_and_the_project_saveable() {
    let mut p = sample();
    let clip = Clipboard::copy(&p, NodeKind::Card, &ids(&["n19"])).unwrap();
    for _ in 0..3 {
        run(
            &mut p,
            Command::Paste {
                clipboard: clip.clone(),
                targets: vec![],
                material: None,
                moved: false,
            },
        );
        run(&mut p, Command::duplicate(NodeKind::Card, &["n1"]));
        run(&mut p, Command::duplicate(NodeKind::Strand, &["n2", "n23"]));
        run(
            &mut p,
            Command::ModifierAdd {
                strands: ids(&["n2"]),
                kind: "taper".into(),
                props: Props::new(),
            },
        );
        run(&mut p, Command::delete(NodeKind::Strand, &["n5"]));
        run(
            &mut p,
            Command::StrandAdd {
                parent: NodeRef::card("n1"),
                name: Some("n5".into()),
                props: props(json!({"seed": 5})),
            },
        );
        let fresh = p.card("n1").unwrap().strands.last().unwrap().id.clone();
        run(
            &mut p,
            Command::StrandMove {
                ids: vec![fresh],
                target: NodeRef::card("n7"),
            },
        );
        run(
            &mut p,
            Command::StrandAdd {
                parent: NodeRef::card("n1"),
                name: None,
                props: Props::new(),
            },
        );
        let id = p.card("n1").unwrap().strands.last().unwrap().id.clone();
        run(
            &mut p,
            Command::Rename {
                kind: NodeKind::Strand,
                id: id.clone(),
                name: "tmp".into(),
            },
        );
        // Give the deleted id back so the next round can delete it again.
        p.strand_mut(&id).unwrap().id = "n5".into();
        assert_unique_ids(&p);
    }
    assert!(!p.clone().ensure_ids());
    let text = p.to_json_string();
    assert_eq!(Project::from_json_str(&text).unwrap(), p);
}

/// What the 3D viewport shows is part of the project (`3D-3`, `3D-6`, `DOC-3`).
#[test]
fn the_scene_commands_set_environment_shading_and_hair() {
    let mut p = sample();
    assert_eq!(p.scene.shading.len(), 4);

    run(
        &mut p,
        Command::SceneEnvironmentSet {
            hdri: " city.exr ".into(),
        },
    );
    assert_eq!(p.scene.hdri.as_deref(), Some("city.exr"));
    run(
        &mut p,
        Command::SceneEnvironmentSet {
            hdri: String::new(),
        },
    );
    assert_eq!(p.scene.hdri.as_deref(), Some(""), "the built-in studio");

    // Several meshes at once; PBR-Default removes the entry.
    run(
        &mut p,
        Command::MeshShadingSet {
            meshes: vec!["SM_Head".into(), "Brows".into()],
            shading: MeshShading::PbrHair,
        },
    );
    assert_eq!(p.scene.shading_of("SM_Head"), MeshShading::PbrHair);
    assert_eq!(p.scene.shading.len(), 6);
    run(
        &mut p,
        Command::MeshShadingSet {
            meshes: vec!["SM_Head".into(), "Hair_Fringe".into(), "Unknown".into()],
            shading: MeshShading::PbrDefault,
        },
    );
    assert_eq!(p.scene.shading.len(), 4);
    assert_eq!(p.scene.shading_of("Hair_Fringe"), MeshShading::PbrDefault);
    assert!(matches!(
        fails(
            &p,
            Command::MeshShadingSet {
                meshes: vec![" ".into()],
                shading: MeshShading::PbrHair
            }
        ),
        CommandError::Invalid(_)
    ));

    // Hair controls: only the given ones change, numbers are pulled into their ranges.
    run(
        &mut p,
        Command::HairSet {
            props: props(json!({"scatter": 0.25, "roughness": 0.0, "backlit": 9, "unlit": true})),
        },
    );
    let hair = &p.scene.hair;
    assert_eq!(
        (hair.scatter, hair.roughness, hair.backlit, hair.unlit),
        (0.25, 0.1, 2.0, true)
    );
    assert_eq!(hair.specular, HairLook::default().specular);
    for bad in [
        json!({"shine": 1}),
        json!({"scatter": "a lot"}),
        json!({"unlit": 3}),
    ] {
        assert!(
            matches!(
                fails(
                    &p,
                    Command::HairSet {
                        props: props(bad.clone())
                    }
                ),
                CommandError::Invalid(_)
            ),
            "{bad}"
        );
    }

    // The command form an agent sends.
    let cmd: Command = serde_json::from_value(json!({
        "cmd": "mesh_shading_set", "meshes": ["Hair_Fringe"], "shading": "pbr_hair"
    }))
    .unwrap();
    run(&mut p, cmd);
    assert_eq!(p.scene.shading_of("Hair_Fringe"), MeshShading::PbrHair);
}

/// A new scene file starts with all its meshes in PBR-Default (`3D-3`); naming the same file
/// again, also with a folder in front, keeps the groups.
#[test]
fn another_scene_file_forgets_the_shading_groups() {
    let mut p = sample();
    run(
        &mut p,
        Command::SceneSet {
            mesh_file: "W:/somewhere/else/headhair.GLB".into(),
        },
    );
    assert_eq!(p.scene.shading.len(), 4);
    run(
        &mut p,
        Command::SceneSet {
            mesh_file: "W:\\models\\Other.fbx".into(),
        },
    );
    assert!(p.scene.shading.is_empty());
    // The environment and the hair controls belong to the project, not to the file.
    assert_eq!(p.scene.hdri.as_deref(), Some(""));
}

#[test]
fn scene_changes_are_undo_steps() {
    let mut editor = crate::Editor::new(sample());
    editor
        .apply(&Command::MeshShadingSet {
            meshes: vec!["Hair_Fringe".into()],
            shading: MeshShading::PbrDefault,
        })
        .unwrap();
    editor
        .apply(&Command::HairSet {
            props: props(json!({"unlit": true})),
        })
        .unwrap();
    assert!(editor.project().scene.hair.unlit);
    assert_eq!(editor.undo_len(), 2);
    editor.undo();
    assert!(!editor.project().scene.hair.unlit);
    editor.undo();
    assert_eq!(
        editor.project().scene.shading_of("Hair_Fringe"),
        MeshShading::PbrHair
    );
}

#[test]
fn clump_position_and_mask_curve_are_set_and_undone() {
    // n9 is the clump of strand n8.
    let mut editor = crate::Editor::new(sample());
    let start = editor.project().clone();
    let clump = |p: &Project| p.modifier("n9").unwrap().clone();
    // The sample was saved before the centres of a clump could be placed: random centres,
    // in the middle, no mask.
    assert_eq!(clump(&start).kind.get("centerRand"), Some(1.0));
    assert_eq!(clump(&start).kind.get("translateX"), Some(0.0));

    editor
        .apply(&Command::modifier_set(&["n9"], "translateX", -1))
        .unwrap();
    let mut props = Props::new();
    props.insert("curveLeft".into(), json!(1));
    props.insert("curveRight".into(), json!(0.2));
    props.insert(
        "curvePts".into(),
        json!([{"t": 0.25, "v": 0.9}, {"t": 0.6, "v": 0.4}]),
    );
    editor
        .apply(&Command::ModifierSet {
            ids: vec!["n9".into()],
            props,
        })
        .unwrap();
    let after = clump(editor.project());
    assert_eq!(after.kind.get("translateX"), Some(-1.0));
    assert_eq!(after.kind.get("curveRight"), Some(0.2));
    assert_eq!(
        after.kind.curve("curvePts").unwrap(),
        [ThickPoint::new(0.25, 0.9), ThickPoint::new(0.6, 0.4)]
    );
    assert_eq!(editor.undo_len(), 2);

    // The curve is one step, Translate X another.
    assert!(editor.undo());
    assert_eq!(clump(editor.project()).kind.get("translateX"), Some(-1.0));
    assert!(clump(editor.project())
        .kind
        .curve("curvePts")
        .unwrap()
        .is_empty());
    assert!(editor.undo());
    assert_eq!(*editor.project(), start);
    assert!(editor.redo() && editor.redo());
    assert_eq!(clump(editor.project()), after);

    // Wrong values change nothing and leave no step.
    let before = editor.project().clone();
    for (key, value) in [
        ("curvePts", json!("flat")),
        ("curvePts", json!([{"t": "left"}])),
        ("translateX", json!("left")),
    ] {
        let error = editor
            .apply(&Command::modifier_set(&["n9"], key, value))
            .unwrap_err();
        assert!(matches!(error, CommandError::Invalid(_)), "{error}");
    }
    // A wave has no strength curve.
    assert!(editor
        .apply(&Command::modifier_set(&["n6"], "strengthPts", json!([])))
        .is_err());
    assert_eq!(*editor.project(), before);
    assert_eq!(editor.undo_len(), 2);

    // A new clump lies evenly; one added with values keeps them.
    let mut p = sample();
    let mut props = Props::new();
    props.insert("translateX".into(), json!(0.5));
    props.insert("curvePts".into(), json!([{"t": 0.5, "v": 0.1}]));
    let out = run(
        &mut p,
        Command::ModifierAdd {
            strands: vec!["n30".into()],
            kind: "clump".into(),
            props,
        },
    );
    let id = &out.selection.unwrap()[0].id;
    let added = p.modifier(id).unwrap();
    assert_eq!(added.kind.get("centerRand"), Some(0.0));
    assert_eq!(added.kind.get("translateX"), Some(0.5));
    assert_eq!(added.kind.curve("curvePts").unwrap().len(), 1);
}

/// `COL-7`: the pigment is set like every other property of a strand; values outside 0 … 1
/// and colours that are none are refused, and switching the way the colour is given keeps
/// the values of both ways.
#[test]
fn strands_take_the_pigment_properties() {
    let mut p = sample();
    let before = p.strand("n2").unwrap().clone();
    run(
        &mut p,
        Command::StrandSet {
            ids: ids(&["n2", "n5"]),
            props: props(json!({
                "colorMode": "melanin", "melanin": 0.6, "redness": 0.8, "melaninVar": 0.3,
                "dye": "#ffe0c0", "tintRoot": "#d0d0d0", "tintTip": "#fff",
            })),
            clamp_to_card: false,
        },
    );
    for id in ["n2", "n5"] {
        let s = p.strand(id).unwrap();
        assert_eq!(s.color_mode, ColorMode::Melanin);
        assert_eq!((s.melanin, s.redness, s.melanin_var), (0.6, 0.8, 0.3));
        assert_eq!(
            (s.dye.as_str(), s.tint_root.as_str(), s.tint_tip.as_str()),
            ("#ffe0c0", "#d0d0d0", "#fff")
        );
    }
    // The colours of the other way are still there, and come back with the switch.
    let s = p.strand("n2").unwrap();
    assert_eq!(
        (&s.col_root, &s.col_tip),
        (&before.col_root, &before.col_tip)
    );
    run(&mut p, Command::strand_set(&["n2"], "colorMode", "colors"));
    let s = p.strand("n2").unwrap();
    assert_eq!(s.color_mode, ColorMode::Colors);
    assert_eq!(
        (s.melanin, s.redness, s.dye.as_str()),
        (0.6, 0.8, "#ffe0c0")
    );
    assert_eq!(
        crate::color::StrandColor::from_strand(s),
        crate::color::StrandColor {
            melanin: 0.6,
            redness: 0.8,
            melanin_var: 0.3,
            dye: crate::color::StrandColor::from_strand(s).dye,
            ..crate::color::StrandColor::from_strand(&before)
        },
        "in colours the strand looks as before"
    );
    run(&mut p, Command::strand_set(&["n2"], "colorMode", "melanin"));
    assert_eq!(p.strand("n2").unwrap().melanin, 0.6);

    // The ends of the scale are values, everything beyond is refused with the reason.
    for (key, value) in [("melanin", 0.0), ("melanin", 1.0), ("redness", 1.0)] {
        run(&mut p, Command::strand_set(&["n2"], key, value));
    }
    for (key, value) in [
        ("melanin", json!(1.2)),
        ("melanin", json!(-0.1)),
        ("redness", json!(2)),
        ("melaninVar", json!(1.001)),
    ] {
        let error = fails(&p, Command::strand_set(&["n2"], key, value.clone())).to_string();
        assert!(
            error.contains(&format!("\"{key}\" must be between 0 and 1"))
                && error.contains("found"),
            "{key} {value}: {error}"
        );
    }
    for (key, value) in [
        ("dye", json!("red")),
        ("tintRoot", json!("#12345")),
        ("tintTip", json!(5)),
        ("colorMode", json!("spectral")),
        ("colorMode", json!(1)),
        ("melanin", json!("much")),
    ] {
        assert!(
            matches!(
                fails(&p, Command::strand_set(&["n2"], key, value.clone())),
                CommandError::Invalid(_)
            ),
            "{key} {value}"
        );
    }
    let error = fails(&p, Command::strand_set(&["n2"], "dye", "red")).to_string();
    assert!(error.contains("\"dye\" must be a colour"), "{error}");
    // Nothing of a refused command stays.
    assert_eq!(p.strand("n2").unwrap().melanin, 1.0);

    // A value from a file edited by hand does not lock the strand: only what a command
    // sets is checked.
    p.strand_mut("n5").unwrap().melanin = 3.0;
    run(&mut p, Command::strand_set(&["n5"], "redness", 0.1));
    run(&mut p, Command::strand_set(&["n5"], "count", 12));
    assert!(matches!(
        fails(&p, Command::strand_set(&["n5"], "melanin", 3.0)),
        CommandError::Invalid(_)
    ));

    // A new strand takes the pigment with its other properties.
    let made = run(
        &mut p,
        Command::StrandAdd {
            parent: NodeRef::card("n1"),
            name: Some("Pigment".into()),
            props: props(json!({"colorMode": "melanin", "melanin": 0.25, "redness": 0.4})),
        },
    );
    let id = &made.created[0].id;
    let s = p.strand(id).unwrap();
    assert_eq!(
        (s.color_mode, s.melanin, s.redness),
        (ColorMode::Melanin, 0.25, 0.4)
    );
    assert!(matches!(
        fails(
            &p,
            Command::StrandAdd {
                parent: NodeRef::card("n1"),
                name: None,
                props: props(json!({"melanin": 4})),
            }
        ),
        CommandError::Invalid(_)
    ));
    // A copy of a strand has its pigment.
    let copy = run(&mut p, Command::duplicate(NodeKind::Strand, &[id]));
    let copy = p.strand(&copy.created[0].id).unwrap();
    assert_eq!((copy.color_mode, copy.melanin), (ColorMode::Melanin, 0.25));
    assert_unique_ids(&p);
}

/// `COL-7`: a colour preset sets the way the colour is given along with its values.
#[test]
fn colour_presets_carry_the_way_the_colour_is_given() {
    let mut p = sample();
    let lib = crate::presets::PresetLibrary::defaults();
    let preset = |name: &str| {
        lib.colors
            .iter()
            .find(|c| c.name == name)
            .unwrap_or_else(|| panic!("preset {name}"))
            .v
            .clone()
    };
    let before = p.strand("n2").unwrap().clone();
    run(
        &mut p,
        Command::PresetApplyColor {
            values: preset("Auburn"),
            targets: vec![NodeRef::card("n1")],
        },
    );
    for id in ["n2", "n5"] {
        let s = p.strand(id).unwrap();
        assert_eq!(
            (s.color_mode, s.melanin, s.redness),
            (ColorMode::Melanin, 0.6, 0.8)
        );
        assert_eq!(
            (s.dye.as_str(), s.tint_root.as_str()),
            ("#ffffff", "#ffffff")
        );
    }
    let s = p.strand("n2").unwrap();
    assert_eq!(
        (&s.col_root, s.grad_pos, s.val_var, s.melanin_var),
        (
            &before.col_root,
            before.grad_pos,
            before.val_var,
            before.melanin_var
        ),
        "what the preset does not hold stays"
    );
    // A preset of root and tip colour, as every preset from before the pigment: back to
    // colours.
    run(
        &mut p,
        Command::PresetApplyColor {
            values: preset("Red"),
            targets: vec![NodeRef::strand("n2")],
        },
    );
    let s = p.strand("n2").unwrap();
    assert_eq!(
        (s.color_mode, s.col_root.as_str()),
        (ColorMode::Colors, "#4a140a")
    );
    assert_eq!(s.melanin, 0.6, "the pigment keeps its values");
    assert_eq!(p.strand("n5").unwrap().color_mode, ColorMode::Melanin);
    // Values a preset must not bring are refused before anything changes.
    let mut wrong = preset("Auburn");
    wrong.melanin = Some(1.5);
    let error = fails(
        &p,
        Command::PresetApplyColor {
            values: wrong,
            targets: vec![NodeRef::strand("n2")],
        },
    );
    assert!(error
        .to_string()
        .contains("\"melanin\" must be between 0 and 1"));
    let mut wrong = preset("Auburn");
    wrong.dye = Some("orange".into());
    assert!(matches!(
        fails(
            &p,
            Command::PresetApplyColor {
                values: wrong,
                targets: vec![NodeRef::strand("n2")],
            }
        ),
        CommandError::Invalid(_)
    ));
}
