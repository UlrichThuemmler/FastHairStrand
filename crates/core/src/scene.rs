//! What the strand renderer draws: one entry per visible strand with its cached geometry.
//!
//! Generating and tessellating a strand is the expensive part, so the result is cached per
//! strand and quality. The cache key contains only what changes the generated points: moving or
//! rotating a strand or its card, hiding other things and all colour changes reuse the cached
//! mesh (the renderer then only updates a matrix or a uniform). Strands that do need new
//! geometry are generated in parallel with `rayon`.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use rayon::prelude::*;

use crate::color::StrandColor;
use crate::generate::{generate_strand, Quality, StrandContext, StrandGeometry};
use crate::geom::{card_local_to_doc, strand_local_to_doc, Affine2, BoxFrame};
use crate::model::{Card, CustomSpline, Interpolation, ModifierKind, Project, Strand};
use crate::ribbon::{tessellate, RibbonMesh};

/// Everything that determines the generated geometry of a strand, as comparable data.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct GeometryKey(Vec<u64>);

impl GeometryKey {
    /// Builds the key of a strand. `spline` is the custom spline it follows, if any.
    ///
    /// Included: quality, the interpolation, the shape fields of the strand, its visible modifiers (with their
    /// ids, which seed their randomness), card width and strand length in document units.
    /// For a strand on a spline also the curve and the placement on it. Not included:
    /// position and rotation of a straight strand and of the card, mirroring, colours, names.
    pub fn new(
        card: &Card,
        spline: Option<&CustomSpline>,
        strand: &Strand,
        quality: Quality,
        interpolation: Interpolation,
    ) -> Self {
        let mut k = KeyWriter(Vec::with_capacity(48));
        k.int(quality as u64);
        // The steps only count when they are used.
        k.int(if interpolation.adaptive {
            0
        } else {
            quality.fixed_segments(interpolation.steps) as u64
        });
        k.int(quality.spline_count(strand.count) as u64);
        k.int(strand.seed as u64);
        for v in [
            strand.spread,
            strand.fan,
            strand.amp_k,
            strand.root_end,
            strand.tip_start,
            strand.root_bias,
            strand.tip_bias,
            strand.thick_root,
            strand.thick_tip,
            strand.thick_rand,
            card.w,
        ] {
            k.num(v);
        }
        k.int(strand.thick_pts.len() as u64);
        for p in &strand.thick_pts {
            k.num(p.t);
            k.num(p.v);
        }
        for m in strand
            .mods
            .iter()
            .filter(|m| m.visible && !matches!(m.kind, ModifierKind::Unknown(_)))
        {
            k.text(m.kind.tag());
            k.text(&m.id);
            for (_, v) in m.params() {
                k.num(v);
            }
            for (_, points) in m.curves() {
                k.int(points.len() as u64);
                for p in points {
                    k.num(p.t);
                    k.num(p.v);
                }
            }
        }
        match spline {
            None => {
                k.int(0);
                // Only the absolute length matters, not how it splits into card and strand.
                k.num(strand.length * card.h);
            }
            Some(sp) => {
                k.int(1);
                for v in [card.h, strand.length, strand.pos, strand.off_v] {
                    k.num(v);
                }
                k.int(sp.pts.len() as u64);
                for p in &sp.pts {
                    for v in [p.u, p.v, p.iu, p.iv, p.ou, p.ov] {
                        k.num(v);
                    }
                }
            }
        }
        GeometryKey(k.0)
    }
}

struct KeyWriter(Vec<u64>);

impl KeyWriter {
    fn int(&mut self, v: u64) {
        self.0.push(v);
    }

    fn num(&mut self, v: f64) {
        // 0.0 and -0.0 generate the same geometry.
        self.0.push(if v == 0.0 { 0 } else { v.to_bits() });
    }

    fn text(&mut self, s: &str) {
        self.0.push(s.len() as u64);
        for chunk in s.as_bytes().chunks(8) {
            let mut b = [0u8; 8];
            b[..chunk.len()].copy_from_slice(chunk);
            self.0.push(u64::from_le_bytes(b));
        }
    }
}

/// Generates and tessellates one strand without a cache.
pub fn build_strand(
    card: &Card,
    spline: Option<&CustomSpline>,
    strand: &Strand,
    quality: Quality,
    interpolation: Interpolation,
) -> (StrandGeometry, RibbonMesh) {
    let ctx = StrandContext::new(card, spline, strand).with_interpolation(interpolation);
    let geometry = generate_strand(strand, &ctx, quality);
    let mesh = tessellate(&geometry);
    (geometry, mesh)
}

/// Local space of a strand's geometry → document space.
pub fn local_to_doc(card: &Card, spline: Option<&CustomSpline>, strand: &Strand) -> Affine2 {
    match spline {
        Some(_) => card_local_to_doc(card),
        None => strand_local_to_doc(card, strand),
    }
}

/// One strand to draw.
#[derive(Debug, Clone)]
pub struct StrandDraw {
    pub card_id: String,
    pub strand_id: String,
    /// The custom spline the strand follows, if any.
    pub spline_id: Option<String>,
    /// Maps the mesh into document space. Mirrored cards have a negative determinant, which
    /// flips the triangle winding: draw without back-face culling.
    pub local_to_doc: Affine2,
    /// The card rectangle in document space. Splines end at the card edge: clip to it.
    pub clip: BoxFrame,
    pub color: StrandColor,
    pub geometry: Arc<StrandGeometry>,
    pub mesh: Arc<RibbonMesh>,
    /// Changes whenever the mesh of this strand was rebuilt. A renderer keeps its vertex
    /// buffer as long as this number stays the same.
    pub generation: u64,
}

struct Entry {
    key: GeometryKey,
    geometry: Arc<StrandGeometry>,
    mesh: Arc<RibbonMesh>,
    generation: u64,
}

/// Cache of generated strands, per strand id and quality.
#[derive(Default)]
pub struct GeometryCache {
    entries: HashMap<(String, Quality), Entry>,
    next_generation: u64,
    last_rebuilt: usize,
}

struct Visit<'a> {
    card: &'a Card,
    spline: Option<&'a CustomSpline>,
    strand: &'a Strand,
    key: GeometryKey,
}

impl GeometryCache {
    pub fn new() -> Self {
        Self::default()
    }

    /// The visible strands of one material ID of the project (`material` is its index) in
    /// drawing order: cards in order; in each card first the direct strands, then the strands
    /// on its custom splines. Hidden cards, splines and strands are left out. Geometry is
    /// taken from the cache or generated (in parallel). Entries of strands that no longer
    /// exist anywhere in the project are dropped, so one cache serves all material IDs.
    /// An index that does not exist gives an empty list.
    pub fn draw_list(
        &mut self,
        project: &Project,
        material: usize,
        quality: Quality,
    ) -> Vec<StrandDraw> {
        let interpolation = project.doc.interpolation();
        let mut visits = Vec::new();
        let mut alive: HashSet<&str> = HashSet::new();
        for card in project.cards() {
            for strand in card.all_strands() {
                alive.insert(&strand.id);
            }
        }
        let cards = project
            .materials
            .get(material)
            .map_or(&[][..], |m| m.cards.as_slice());
        for card in cards {
            if !card.visible {
                continue;
            }
            for strand in card.strands.iter().filter(|s| s.visible) {
                visits.push(Visit {
                    card,
                    spline: None,
                    strand,
                    key: GeometryKey::new(card, None, strand, quality, interpolation),
                });
            }
            for spline in card.splines.iter().filter(|s| s.visible) {
                for strand in spline.strands.iter().filter(|s| s.visible) {
                    let key = GeometryKey::new(card, Some(spline), strand, quality, interpolation);
                    visits.push(Visit {
                        card,
                        spline: Some(spline),
                        strand,
                        key,
                    });
                }
            }
        }
        self.entries
            .retain(|(id, _), _| alive.contains(id.as_str()));

        let stale: Vec<&Visit> = visits
            .iter()
            .filter(|v| {
                self.entries
                    .get(&(v.strand.id.clone(), quality))
                    .is_none_or(|e| e.key != v.key)
            })
            .collect();
        let built: Vec<(StrandGeometry, RibbonMesh)> = stale
            .par_iter()
            .map(|v| build_strand(v.card, v.spline, v.strand, quality, interpolation))
            .collect();
        self.last_rebuilt = built.len();
        for (visit, (geometry, mesh)) in stale.into_iter().zip(built) {
            self.next_generation += 1;
            self.entries.insert(
                (visit.strand.id.clone(), quality),
                Entry {
                    key: visit.key.clone(),
                    geometry: Arc::new(geometry),
                    mesh: Arc::new(mesh),
                    generation: self.next_generation,
                },
            );
        }

        visits
            .iter()
            .map(|v| {
                // Present: every visit was either found fresh or inserted above.
                let entry = &self.entries[&(v.strand.id.clone(), quality)];
                StrandDraw {
                    card_id: v.card.id.clone(),
                    strand_id: v.strand.id.clone(),
                    spline_id: v.spline.map(|s| s.id.clone()),
                    local_to_doc: local_to_doc(v.card, v.spline, v.strand),
                    clip: v.card.frame(),
                    color: StrandColor::from_strand(v.strand),
                    geometry: Arc::clone(&entry.geometry),
                    mesh: Arc::clone(&entry.mesh),
                    generation: entry.generation,
                }
            })
            .collect()
    }

    /// How many strands the last [`GeometryCache::draw_list`] had to generate.
    pub fn last_rebuilt(&self) -> usize {
        self.last_rebuilt
    }

    /// Number of cached meshes (all qualities).
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn clear(&mut self) {
        self.entries.clear();
    }
}

/// Totals of a draw list, for the statistics in the status bar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct DrawStats {
    pub strands: usize,
    pub splines: usize,
    pub segments: usize,
    pub vertices: usize,
    pub triangles: usize,
}

impl DrawStats {
    pub fn of(list: &[StrandDraw]) -> Self {
        list.iter().fold(Self::default(), |mut s, d| {
            s.strands += 1;
            s.splines += d.geometry.spline_count();
            s.segments += d.geometry.segment_count();
            s.vertices += d.mesh.vertex_count();
            s.triangles += d.mesh.triangle_count();
            s
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = include_str!("../../../samples/LongHair_A.fhs.json");

    fn sample() -> Project {
        Project::from_json_str(SAMPLE).unwrap()
    }

    fn rebuilt_after(cache: &mut GeometryCache, p: &Project) -> usize {
        cache.draw_list(p, 0, Quality::Work);
        cache.last_rebuilt()
    }

    /// One cache serves all material IDs: drawing one of them neither lists the strands of
    /// another nor throws their geometry away.
    #[test]
    fn each_material_id_has_its_own_draw_list() {
        let mut p = sample();
        let mut second = crate::model::Material {
            id: "m2".into(),
            name: "Fringe".into(),
            ..Default::default()
        };
        second.cards.push(p.materials[0].cards.remove(3)); // n19 with n20 and n23
        p.materials.push(second);
        let mut cache = GeometryCache::new();
        let ids = |list: &[StrandDraw]| -> Vec<String> {
            list.iter().map(|d| d.strand_id.clone()).collect()
        };
        let first = cache.draw_list(&p, 0, Quality::Work);
        assert_eq!(first.len(), 7);
        assert!(!ids(&first).contains(&"n20".to_owned()));
        assert_eq!(cache.last_rebuilt(), 7);
        let fringe = cache.draw_list(&p, 1, Quality::Work);
        assert_eq!(ids(&fringe), ["n20", "n23"]);
        assert_eq!(cache.last_rebuilt(), 2);
        // Back to the first: everything is still cached.
        cache.draw_list(&p, 0, Quality::Work);
        assert_eq!(cache.last_rebuilt(), 0);
        assert_eq!(cache.len(), 9);
        // An index that does not exist draws nothing and keeps the cache.
        assert!(cache.draw_list(&p, 7, Quality::Work).is_empty());
        assert_eq!(cache.len(), 9);
        // A strand that is gone from the whole project is dropped.
        p.materials[1].cards.clear();
        cache.draw_list(&p, 0, Quality::Work);
        assert_eq!(cache.len(), 7);
    }

    #[test]
    fn draw_list_follows_the_outliner_and_visibility() {
        let mut p = sample();
        // Evenly spaced segments, so that the totals below are known.
        p.doc.adaptive = false;
        let mut cache = GeometryCache::new();
        let list = cache.draw_list(&p, 0, Quality::Work);
        let ids: Vec<&str> = list.iter().map(|d| d.strand_id.as_str()).collect();
        assert_eq!(
            ids,
            ["n2", "n5", "n8", "n12", "n16", "n20", "n23", "n26", "n30"]
        );
        assert_eq!(list[6].spline_id.as_deref(), Some("n22"));
        assert_eq!(list[6].card_id, "n19");
        assert_eq!(list[6].clip, p.materials[0].cards[3].frame());
        assert_eq!(cache.last_rebuilt(), 9);
        let stats = DrawStats::of(&list);
        // All splines of the strands (`UV-11`), 12 segments each at Work.
        assert_eq!(stats.splines, 260 + 36 + 190 + 22 + 80 + 170 + 40 + 70 + 22);
        assert_eq!(stats.segments, stats.splines * 12);
        assert_eq!(stats.vertices, stats.splines * 13 * 2);
        assert_eq!(stats.triangles, stats.segments * 2);

        p.materials[0].cards[0].visible = false;
        p.materials[0].cards[3].splines[0].visible = false;
        p.materials[0].cards[1].strands[1].visible = false;
        let list = cache.draw_list(&p, 0, Quality::Work);
        let ids: Vec<&str> = list.iter().map(|d| d.strand_id.as_str()).collect();
        assert_eq!(ids, ["n8", "n16", "n20", "n26", "n30"]);
        assert_eq!(cache.last_rebuilt(), 0, "hiding generates nothing");
    }

    /// `DOC-6`: the interpolation of the document reaches every strand, and changing it
    /// generates all of them again.
    #[test]
    fn the_interpolation_of_the_document_is_used() {
        let mut p = sample();
        let mut cache = GeometryCache::new();
        let adaptive = cache.draw_list(&p, 0, Quality::Render);
        assert!(p.doc.adaptive, "the default");
        // Every hair has its own number of points: "Fringe" (n20) is nearly straight,
        // "Wisps" (n30) is wavy and frizzy.
        let segments = |list: &[StrandDraw], id: &str| {
            let d = list.iter().find(|d| d.strand_id == id).unwrap();
            d.geometry.segment_count() as f64 / d.geometry.spline_count() as f64
        };
        assert!(segments(&adaptive, "n20") < 16.0);
        assert!(segments(&adaptive, "n30") > 48.0);
        assert!(adaptive
            .iter()
            .all(|d| d.geometry.uniform_segments().is_none()));
        let stats = DrawStats::of(&adaptive);
        assert_eq!(stats.vertices, (stats.segments + stats.splines) * 2);
        assert_eq!(stats.triangles, stats.segments * 2);

        p.doc.adaptive = false;
        p.doc.steps = 10;
        let fixed = cache.draw_list(&p, 0, Quality::Render);
        assert_eq!(cache.last_rebuilt(), 9);
        assert!(fixed
            .iter()
            .all(|d| d.geometry.uniform_segments() == Some(10)));
        let work = cache.draw_list(&p, 0, Quality::Work);
        assert!(work
            .iter()
            .all(|d| d.geometry.uniform_segments() == Some(5)));
        // Other steps: again. The same steps: nothing.
        p.doc.steps = 11;
        cache.draw_list(&p, 0, Quality::Render);
        assert_eq!(cache.last_rebuilt(), 9);
        cache.draw_list(&p, 0, Quality::Render);
        assert_eq!(cache.last_rebuilt(), 0);
        // Back to adaptive: the steps no longer matter.
        p.doc.adaptive = true;
        cache.draw_list(&p, 0, Quality::Render);
        assert_eq!(cache.last_rebuilt(), 9);
        p.doc.steps = 300;
        cache.draw_list(&p, 0, Quality::Render);
        assert_eq!(cache.last_rebuilt(), 0);
    }

    #[test]
    fn moving_and_colouring_do_not_regenerate() {
        let mut p = sample();
        let mut cache = GeometryCache::new();
        let before = cache.draw_list(&p, 0, Quality::Work);

        // Card: move, rotate, mirror. Strand: move and rotate inside the card. Colours, names.
        let card = &mut p.materials[0].cards[0];
        (card.cx, card.cy, card.rot, card.mirror) = (0.3, 0.6, 45.0, true);
        card.name = "Renamed".into();
        let s = &mut card.strands[0];
        (s.pos, s.off_v, s.rot) = (0.4, 0.05, 10.0);
        (s.col_root, s.col_tip) = ("#000000".into(), "#ffffff".into());
        (s.grad_pos, s.grad_len, s.val_var, s.hue_var, s.spec) = (0.2, 0.3, 0.0, 0.1, 1.0);
        s.lock = true;
        s.name = "Other".into();
        assert_eq!(rebuilt_after(&mut cache, &p), 0);

        let after = cache.draw_list(&p, 0, Quality::Work);
        assert!(Arc::ptr_eq(&before[0].mesh, &after[0].mesh));
        assert_eq!(before[0].generation, after[0].generation);
        // What did change is the matrix and the colour.
        assert_ne!(before[0].local_to_doc, after[0].local_to_doc);
        assert!(after[0].local_to_doc.determinant() < 0.0, "mirrored");
        assert_eq!(after[0].color.root, [0.0; 3]);
        assert_eq!(after[0].color.spec, 1.0);
    }

    #[test]
    fn shape_changes_regenerate_only_the_affected_strand() {
        let mut p = sample();
        let mut cache = GeometryCache::new();
        let first = cache.draw_list(&p, 0, Quality::Work);

        p.materials[0].cards[0].strands[0].count += 10;
        assert_eq!(rebuilt_after(&mut cache, &p), 1);
        p.materials[0].cards[0].strands[0].seed += 1;
        assert_eq!(rebuilt_after(&mut cache, &p), 1);
        p.materials[0].cards[0].strands[0].thick_pts[0].v = 3.0;
        assert_eq!(rebuilt_after(&mut cache, &p), 1);
        p.materials[0].cards[0].strands[0].mods[0]
            .kind
            .set("strength", 0.2);
        assert_eq!(rebuilt_after(&mut cache, &p), 1);
        // Hiding a modifier changes the shape, hiding it again restores the key.
        p.materials[0].cards[0].strands[0].mods[1].visible = false;
        assert_eq!(rebuilt_after(&mut cache, &p), 1);
        // Reordering the stack as well.
        p.materials[0].cards[0].strands[0].mods.swap(0, 1);
        p.materials[0].cards[0].strands[0].mods[0].visible = true;
        assert_eq!(rebuilt_after(&mut cache, &p), 1);
        // Card size: both strands of the card depend on it.
        p.materials[0].cards[0].w *= 1.5;
        assert_eq!(rebuilt_after(&mut cache, &p), 2);
        p.materials[0].cards[0].h *= 0.5;
        assert_eq!(rebuilt_after(&mut cache, &p), 2);
        // Strand length changes the absolute length.
        p.materials[0].cards[0].strands[1].length = 0.5;
        assert_eq!(rebuilt_after(&mut cache, &p), 1);
        assert_eq!(rebuilt_after(&mut cache, &p), 0);

        let last = cache.draw_list(&p, 0, Quality::Work);
        assert!(last[0].generation > first[0].generation);
        assert!(!Arc::ptr_eq(&first[0].mesh, &last[0].mesh));
        assert!(
            Arc::ptr_eq(&first[2].mesh, &last[2].mesh),
            "other cards are untouched"
        );
    }

    #[test]
    fn strands_on_splines_depend_on_curve_and_placement() {
        let mut p = sample();
        let mut cache = GeometryCache::new();
        cache.draw_list(&p, 0, Quality::Work);
        // Moving the card: nothing.
        p.materials[0].cards[3].cx += 0.1;
        assert_eq!(rebuilt_after(&mut cache, &p), 0);
        // Editing the curve or moving the strand along it: only the strand on the spline.
        p.materials[0].cards[3].splines[0].pts[1].u += 0.05;
        assert_eq!(rebuilt_after(&mut cache, &p), 1);
        p.materials[0].cards[3].splines[0].strands[0].off_v = 0.1;
        assert_eq!(rebuilt_after(&mut cache, &p), 1);
        p.materials[0].cards[3].splines[0].strands[0].pos = 0.6;
        assert_eq!(rebuilt_after(&mut cache, &p), 1);
        let list = cache.draw_list(&p, 0, Quality::Work);
        let on_spline = list.iter().find(|d| d.strand_id == "n23").unwrap();
        assert_eq!(
            on_spline.local_to_doc,
            card_local_to_doc(&p.materials[0].cards[3])
        );
    }

    #[test]
    fn qualities_are_cached_side_by_side_and_dead_strands_are_dropped() {
        let mut p = sample();
        let mut cache = GeometryCache::new();
        cache.draw_list(&p, 0, Quality::Work);
        cache.draw_list(&p, 0, Quality::Render);
        assert_eq!(cache.last_rebuilt(), 9);
        assert_eq!(cache.len(), 18);
        cache.draw_list(&p, 0, Quality::Work);
        assert_eq!(cache.last_rebuilt(), 0, "switching back costs nothing");

        p.materials[0].cards.remove(0);
        cache.draw_list(&p, 0, Quality::Work);
        assert_eq!(
            cache.len(),
            14,
            "both qualities of the two deleted strands are gone"
        );
        // A hidden strand stays cached: showing it again is free.
        p.materials[0].cards[0].visible = false;
        cache.draw_list(&p, 0, Quality::Work);
        assert_eq!(cache.len(), 14);
        p.materials[0].cards[0].visible = true;
        assert_eq!(rebuilt_after(&mut cache, &p), 0);
        cache.clear();
        assert!(cache.is_empty());
    }

    #[test]
    fn parallel_generation_equals_direct_generation() {
        let p = sample();
        let mut cache = GeometryCache::new();
        for quality in Quality::ALL {
            let list = cache.draw_list(&p, 0, quality);
            for d in &list {
                let loc = p.materials[0].find_strand(&d.strand_id).unwrap();
                let card = &p.materials[0].cards[loc.card];
                let spline = loc.spline.map(|i| &card.splines[i]);
                let (geometry, mesh) = build_strand(
                    card,
                    spline,
                    p.materials[0].strand_at(loc),
                    quality,
                    p.doc.interpolation(),
                );
                assert_eq!(*d.geometry, geometry);
                assert_eq!(*d.mesh, mesh);
            }
        }
        // A second cache gives the same result: nothing depends on the order of the threads.
        let again = GeometryCache::new().draw_list(&p, 0, Quality::Render);
        let first = cache.draw_list(&p, 0, Quality::Render);
        assert!(first
            .iter()
            .zip(&again)
            .all(|(a, b)| a.mesh == b.mesh && a.local_to_doc == b.local_to_doc));
    }

    #[test]
    fn key_ignores_what_does_not_change_the_shape() {
        let p = sample();
        let card = &p.materials[0].cards[0];
        let strand = &card.strands[0];
        let adaptive = Interpolation::default();
        let key = |c: &Card, s: &Strand| GeometryKey::new(c, None, s, Quality::Work, adaptive);
        let base = key(card, strand);
        // Same absolute length from a different split between card and strand.
        let mut c2 = card.clone();
        let mut s2 = strand.clone();
        c2.h *= 2.0;
        s2.length /= 2.0;
        assert_eq!(key(&c2, &s2), base);
        // A hidden or unknown modifier is not part of the key.
        let mut s3 = strand.clone();
        s3.mods.push(crate::model::Modifier {
            visible: false,
            ..crate::model::Modifier::new("x", crate::model::ModifierType::Wave)
        });
        assert_eq!(key(card, &s3), base);
        // Quality is.
        assert_ne!(
            GeometryKey::new(card, None, strand, Quality::Render, adaptive),
            base
        );
        // The interpolation is: adaptive or not, and the steps when they are used.
        let fixed = |steps| {
            GeometryKey::new(
                card,
                None,
                strand,
                Quality::Work,
                Interpolation::fixed(steps),
            )
        };
        assert_ne!(fixed(24), base);
        assert_ne!(fixed(24), fixed(48));
        // 23 and 24 steps are both 12 segments at Work.
        assert_eq!(fixed(23), fixed(24));
        let other_steps = Interpolation {
            steps: 99,
            ..adaptive
        };
        assert_eq!(
            GeometryKey::new(card, None, strand, Quality::Work, other_steps),
            base,
            "the steps do not count while the interpolation is adaptive"
        );
        // On a spline the same strand has a different key.
        assert_ne!(
            GeometryKey::new(
                &p.materials[0].cards[3],
                Some(&p.materials[0].cards[3].splines[0]),
                strand,
                Quality::Work,
                adaptive
            ),
            base
        );
    }
}
