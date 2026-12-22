//! Hit tests in the UV space as pure functions (`UV-5`, `UV-8`, `OBJ-8`).
//!
//! Every function works on one material ID (one UV space with its cards), the one the UV
//! editor shows. All points are in document units. Tolerances are passed in document units as well; the
//! editor converts its pixel tolerance with the current zoom (the mockup uses 7 px for edges,
//! points and curves). Ported from `pickAt`, `allIds`, `itemAABB`, `edgeAt`, `splHit` and
//! `dropTargetAt`.

use crate::geom::{in_poly, strand_box, strand_box_aabb_doc, Aabb, Edge, Vec2};
use crate::model::{Card, CustomSpline, Material, NodeKind, NodeRef, Strand};
use crate::spline::{Nearest, SplineSamples};

/// Samples of a custom spline in the card-local units of its card.
pub fn sample_spline(card: &Card, spline: &CustomSpline) -> SplineSamples {
    SplineSamples::new(card.w, card.h, &spline.pts)
}

/// Ids under a point, front to back: cards (mode `Card`) or strands (mode `Strand`). Hidden
/// entries are skipped. Later cards lie in front; inside a card, strands on splines lie in
/// front of the direct strands. Other modes give an empty list (custom splines are picked
/// with [`spline_hit`]).
pub fn pick_at(material: &Material, p: Vec2, mode: NodeKind) -> Vec<String> {
    let mut out = Vec::new();
    for card in material.cards.iter().rev().filter(|c| c.visible) {
        let frame = card.frame();
        match mode {
            NodeKind::Card => {
                if frame.contains(p) {
                    out.push(card.id.clone());
                }
            }
            NodeKind::Strand => {
                let local = frame.to_local_units(p);
                for spline in card.splines.iter().rev().filter(|s| s.visible) {
                    let samples = sample_spline(card, spline);
                    for strand in spline.strands.iter().rev().filter(|s| s.visible) {
                        if in_poly(local, &samples.strand_outline(card.w, strand)) {
                            out.push(strand.id.clone());
                        }
                    }
                }
                for strand in card.strands.iter().rev().filter(|s| s.visible) {
                    if strand_box(card, strand).contains(local) {
                        out.push(strand.id.clone());
                    }
                }
            }
            NodeKind::Spline | NodeKind::Modifier => {}
        }
    }
    out
}

/// All visible ids of a kind in outliner order (Ctrl+A, marquee). Modifiers are not listed.
pub fn visible_ids(material: &Material, kind: NodeKind) -> Vec<String> {
    let cards = material.cards.iter().filter(|c| c.visible);
    match kind {
        NodeKind::Card => cards.map(|c| c.id.clone()).collect(),
        NodeKind::Spline => cards
            .flat_map(|c| c.splines.iter().filter(|s| s.visible).map(|s| s.id.clone()))
            .collect(),
        NodeKind::Strand => cards
            .flat_map(|c| {
                let direct = c.strands.iter().filter(|s| s.visible);
                let on_splines = c
                    .splines
                    .iter()
                    .filter(|sp| sp.visible)
                    .flat_map(|sp| sp.strands.iter().filter(|s| s.visible));
                direct.chain(on_splines).map(|s| s.id.clone())
            })
            .collect(),
        NodeKind::Modifier => Vec::new(),
    }
}

/// Bounding box of a strand in document space, whether it sits in the card or on a spline.
pub fn strand_aabb(card: &Card, spline: Option<&CustomSpline>, strand: &Strand) -> Aabb {
    match spline {
        None => strand_box_aabb_doc(card, &strand_box(card, strand)),
        Some(sp) => {
            let frame = card.frame();
            let outline = sample_spline(card, sp).strand_outline(card.w, strand);
            Aabb::from_points(outline.into_iter().map(|q| frame.local_units_to_parent(q)))
        }
    }
}

/// Bounding box of a card, strand or custom spline in document space (framing with F,
/// marquee selection, common frame of a selection). `None` for unknown ids and modifiers.
pub fn node_aabb(material: &Material, node: &NodeRef) -> Option<Aabb> {
    match node.kind {
        NodeKind::Card => material.card(&node.id).map(|c| c.frame().aabb()),
        NodeKind::Strand => {
            let loc = material.find_strand(&node.id)?;
            let card = &material.cards[loc.card];
            Some(strand_aabb(
                card,
                loc.spline.map(|i| &card.splines[i]),
                material.strand_at(loc),
            ))
        }
        NodeKind::Spline => {
            let loc = material.find_spline(&node.id)?;
            let card = &material.cards[loc.card];
            let frame = card.frame();
            let s = sample_spline(card, &card.splines[loc.index]);
            Some(Aabb::from_points(
                s.x.iter()
                    .zip(&s.y)
                    .map(|(&x, &y)| frame.local_units_to_parent([x, y])),
            ))
        }
        NodeKind::Modifier => None,
    }
}

/// Visible ids of a kind whose bounding box touches a rectangle (marquee selection).
pub fn ids_in_rect(material: &Material, kind: NodeKind, rect: &Aabb) -> Vec<String> {
    visible_ids(material, kind)
        .into_iter()
        .filter(|id| {
            node_aabb(material, &NodeRef::new(kind, id.clone())).is_some_and(|a| a.intersects(rect))
        })
        .collect()
}

/// The edge of one of the given cards or strands under a point (Edit tool). The last id wins,
/// like the selection order of the mockup. Hidden items and strands on splines have no edges.
pub fn edge_at(
    material: &Material,
    kind: NodeKind,
    ids: &[String],
    p: Vec2,
    tol: f64,
) -> Option<(String, Edge)> {
    for id in ids.iter().rev() {
        let edge = match kind {
            NodeKind::Card => material
                .card(id)
                .filter(|c| c.visible)
                .and_then(|c| c.frame().hit_edge(p, tol)),
            NodeKind::Strand => material
                .find_strand(id)
                .filter(|loc| loc.spline.is_none())
                .and_then(|loc| {
                    let card = &material.cards[loc.card];
                    let strand = material.strand_at(loc);
                    if !card.visible || !strand.visible {
                        return None;
                    }
                    strand_box(card, strand).hit_edge(card.frame().to_local_units(p), tol)
                }),
            NodeKind::Spline | NodeKind::Modifier => None,
        };
        if let Some(edge) = edge {
            return Some((id.clone(), edge));
        }
    }
    None
}

/// What of a custom spline lies under the pointer.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SplineHitKind {
    /// A Bezier point.
    Point(usize),
    /// The outgoing tangent handle of a point.
    HandleOut(usize),
    /// The incoming tangent handle of a point.
    HandleIn(usize),
    /// The curve itself.
    Curve(Nearest),
}

#[derive(Debug, Clone, PartialEq)]
pub struct SplineHit {
    pub card_id: String,
    pub spline_id: String,
    pub kind: SplineHitKind,
}

/// Hit test in spline mode. Points and handles are only tested on the `primary` spline (the
/// one whose points are shown); its points win over its handles, its handles over any curve.
/// After that every visible spline is tested for its curve, front to back.
pub fn spline_hit(
    material: &Material,
    primary: Option<&str>,
    p: Vec2,
    tol: f64,
) -> Option<SplineHit> {
    if let Some(loc) = primary.and_then(|id| material.find_spline(id)) {
        let card = &material.cards[loc.card];
        let spline = &card.splines[loc.index];
        if card.visible && spline.visible {
            let hit = |kind| {
                Some(SplineHit {
                    card_id: card.id.clone(),
                    spline_id: spline.id.clone(),
                    kind,
                })
            };
            let q = card.frame().to_local_units(p);
            let near = |x: f64, y: f64| (q[0] - x).hypot(q[1] - y) < tol;
            let n = spline.pts.len();
            for (i, pt) in spline.pts.iter().enumerate().rev() {
                if near(pt.u * card.w, pt.v * card.h) {
                    return hit(SplineHitKind::Point(i));
                }
            }
            for (i, pt) in spline.pts.iter().enumerate().rev() {
                let (x, y) = (pt.u * card.w, pt.v * card.h);
                if i + 1 < n && near(x + pt.ou * card.w, y + pt.ov * card.h) {
                    return hit(SplineHitKind::HandleOut(i));
                }
                if i > 0 && near(x + pt.iu * card.w, y + pt.iv * card.h) {
                    return hit(SplineHitKind::HandleIn(i));
                }
            }
            let nearest = sample_spline(card, spline).nearest(q);
            if nearest.distance < tol {
                return hit(SplineHitKind::Curve(nearest));
            }
        }
    }
    for card in material.cards.iter().rev().filter(|c| c.visible) {
        let q = card.frame().to_local_units(p);
        for spline in card.splines.iter().rev().filter(|s| s.visible) {
            let nearest = sample_spline(card, spline).nearest(q);
            if nearest.distance < tol {
                return Some(SplineHit {
                    card_id: card.id.clone(),
                    spline_id: spline.id.clone(),
                    kind: SplineHitKind::Curve(nearest),
                });
            }
        }
    }
    None
}

/// Where a preset dropped at a point lands: the top strand there if strands are being edited,
/// otherwise the top card (`OBJ-11`).
pub fn drop_target_at(material: &Material, p: Vec2, strand_mode: bool) -> Option<NodeRef> {
    if strand_mode {
        if let Some(id) = pick_at(material, p, NodeKind::Strand).into_iter().next() {
            return Some(NodeRef::strand(id));
        }
    }
    pick_at(material, p, NodeKind::Card)
        .into_iter()
        .next()
        .map(NodeRef::card)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = include_str!("../../../samples/LongHair_A.fhs.json");

    /// The one material ID of the sample: hit tests work on one UV space.
    fn sample() -> Material {
        crate::Project::from_json_str(SAMPLE)
            .unwrap()
            .materials
            .remove(0)
    }

    #[test]
    fn picks_cards_front_to_back_and_skips_hidden_ones() {
        let mut p = sample();
        // Card_Fringe (n19) is at 1.625 / 0.3, 0.25 × 0.6.
        assert_eq!(pick_at(&p, [1.625, 0.3], NodeKind::Card), vec!["n19"]);
        assert!(pick_at(&p, [1.74, 0.01], NodeKind::Card).contains(&"n19".to_owned()));
        assert!(pick_at(&p, [1.1, 0.95], NodeKind::Card).is_empty());
        // Overlap: a copy on top is hit first.
        let mut top = p.cards[3].clone();
        top.id = "top".into();
        p.cards.push(top);
        assert_eq!(
            pick_at(&p, [1.625, 0.3], NodeKind::Card),
            vec!["top", "n19"]
        );
        p.cards[6].visible = false;
        assert_eq!(pick_at(&p, [1.625, 0.3], NodeKind::Card), vec!["n19"]);
    }

    #[test]
    fn picks_strands_in_cards_and_on_splines() {
        let p = sample();
        // Rotated card n1 (rot -90): its centre is covered by both strands; the later one is on top.
        assert_eq!(
            pick_at(&p, [0.75, 0.125], NodeKind::Strand),
            vec!["n5", "n2"]
        );
        // Base Dense is wider (0.92) than Highlights (0.8): near the card edge only it is hit.
        assert_eq!(
            pick_at(&p, [0.75, 0.125 + 0.11], NodeKind::Strand),
            vec!["n2"]
        );
        // Fringe card: the strand on the spline lies in front of the direct strand.
        let card = &p.cards[3];
        let on_curve = sample_spline(card, &card.splines[0]).at(0.5);
        let doc = card.frame().local_units_to_parent([on_curve.x, on_curve.y]);
        assert_eq!(pick_at(&p, doc, NodeKind::Strand), vec!["n23", "n20"]);
        assert_eq!(drop_target_at(&p, doc, true), Some(NodeRef::strand("n23")));
        assert_eq!(drop_target_at(&p, doc, false), Some(NodeRef::card("n19")));
        assert_eq!(drop_target_at(&p, [1.1, 0.95], true), None);
    }

    #[test]
    fn lists_visible_ids_and_marquee() {
        let mut p = sample();
        assert_eq!(visible_ids(&p, NodeKind::Card).len(), 6);
        assert_eq!(visible_ids(&p, NodeKind::Strand).len(), 9);
        assert_eq!(visible_ids(&p, NodeKind::Spline), vec!["n22"]);
        p.cards[3].splines[0].visible = false;
        assert_eq!(visible_ids(&p, NodeKind::Strand).len(), 8);
        assert!(visible_ids(&p, NodeKind::Spline).is_empty());
        p.cards[0].visible = false;
        assert_eq!(visible_ids(&p, NodeKind::Strand).len(), 6);

        // The right half of the document holds the three short cards.
        let rect = Aabb {
            x0: 1.55,
            y0: 0.0,
            x1: 2.0,
            y1: 1.0,
        };
        assert_eq!(
            ids_in_rect(&p, NodeKind::Card, &rect),
            vec!["n19", "n25", "n29"]
        );
        let rect = Aabb {
            x0: 1.8,
            y0: 0.05,
            x1: 1.9,
            y1: 0.1,
        };
        assert_eq!(ids_in_rect(&p, NodeKind::Strand, &rect), vec!["n26"]);
    }

    #[test]
    fn bounding_boxes_of_nodes() {
        let p = sample();
        let a = node_aabb(&p, &NodeRef::card("n1")).unwrap();
        assert!(
            (a.x0 - 0.0).abs() < 1e-9
                && (a.x1 - 1.5).abs() < 1e-9
                && (a.y0 - 0.0).abs() < 1e-9
                && (a.y1 - 0.25).abs() < 1e-9
        );
        // "Sparse" (n16): spread 0.7 of a 0.25 wide card rotated by -90°.
        let s = node_aabb(&p, &NodeRef::strand("n16")).unwrap();
        assert!((s.height() - 0.7 * 0.25).abs() < 1e-9 && (s.width() - 1.5).abs() < 1e-9);
        let on_spline = node_aabb(&p, &NodeRef::strand("n23")).unwrap();
        let card = node_aabb(&p, &NodeRef::card("n19")).unwrap();
        assert!(on_spline.intersects(&card) && on_spline.width() < card.width());
        let sp = node_aabb(&p, &NodeRef::spline("n22")).unwrap();
        assert!(sp.x0 >= card.x0 && sp.x1 <= card.x1 && sp.height() > 0.5);
        assert!(node_aabb(&p, &NodeRef::modifier("n3")).is_none());
        assert!(node_aabb(&p, &NodeRef::card("nope")).is_none());
    }

    #[test]
    fn finds_edges_of_selected_items() {
        let p = sample();
        let ids = vec!["n19".to_owned(), "n25".to_owned()];
        // Left edge of n25 (x = 1.75) is also the right edge of n19; the last selected wins.
        assert_eq!(
            edge_at(&p, NodeKind::Card, &ids, [1.752, 0.3], 0.01),
            Some(("n25".to_owned(), Edge::Left))
        );
        assert_eq!(
            edge_at(&p, NodeKind::Card, &ids[..1], [1.752, 0.3], 0.01),
            Some(("n19".to_owned(), Edge::Right))
        );
        assert_eq!(
            edge_at(&p, NodeKind::Card, &ids, [1.625, 0.002], 0.01),
            Some(("n19".to_owned(), Edge::Root))
        );
        assert_eq!(edge_at(&p, NodeKind::Card, &ids, [1.625, 0.3], 0.01), None);
        // Strand "Fringe" (n20): spread 0.85 → left edge at u = 0.075 of the card.
        let x = 1.5 + 0.075 * 0.25;
        assert_eq!(
            edge_at(&p, NodeKind::Strand, &["n20".to_owned()], [x, 0.3], 0.004),
            Some(("n20".to_owned(), Edge::Left))
        );
        // Strands on splines have no box edges.
        assert_eq!(
            edge_at(&p, NodeKind::Strand, &["n23".to_owned()], [x, 0.3], 1.0),
            None
        );
    }

    #[test]
    fn spline_hits_points_handles_and_curve() {
        let p = sample();
        let card = &p.cards[3];
        let frame = card.frame();
        let pts = &card.splines[0].pts;
        let doc = |u: f64, v: f64| frame.to_parent(u, v);
        let tol = 0.005;

        let hit = spline_hit(&p, Some("n22"), doc(pts[1].u, pts[1].v), tol).unwrap();
        assert_eq!(hit.kind, SplineHitKind::Point(1));
        assert_eq!(
            (hit.card_id.as_str(), hit.spline_id.as_str()),
            ("n19", "n22")
        );
        let hit = spline_hit(
            &p,
            Some("n22"),
            doc(pts[1].u + pts[1].ou, pts[1].v + pts[1].ov),
            tol,
        )
        .unwrap();
        assert_eq!(hit.kind, SplineHitKind::HandleOut(1));
        let hit = spline_hit(
            &p,
            Some("n22"),
            doc(pts[2].u + pts[2].iu, pts[2].v + pts[2].iv),
            tol,
        )
        .unwrap();
        assert_eq!(hit.kind, SplineHitKind::HandleIn(2));

        let on_curve = sample_spline(card, &card.splines[0]).at(0.3);
        let q = frame.local_units_to_parent([on_curve.x, on_curve.y]);
        // Without a primary spline only the curve can be hit, even at a point.
        assert!(
            matches!(spline_hit(&p, None, q, tol).unwrap().kind, SplineHitKind::Curve(n) if (n.arc - 0.3).abs() < 1e-3)
        );
        assert!(matches!(
            spline_hit(&p, None, doc(pts[1].u, pts[1].v), tol)
                .unwrap()
                .kind,
            SplineHitKind::Curve(_)
        ));
        assert!(spline_hit(&p, Some("n22"), [0.2, 0.9], tol).is_none());
    }
}
