// Source: MeshInspector, src/scene/analysis.rs (MIT, same author).
// Copied for FastHairStrand; comments are kept in the original German so that later
// fixes stay easy to transfer. Changes against the original are marked with `FHS:`.

// FHS: Normalen-Linien (Show Splitted Vertex Normals) entfernt; geblieben sind die Kanten für
// die UV-Überlagerung und das Hintergrund-Gerüst (`AnalysisJob`, `Lazy`).

//! Nachgelagerte Analysen für die Anzeige-Modi. Laufen lazy im Hintergrund, wenn ein
//! Modus zum ersten Mal eingeschaltet wird — wer nur kurz hinschaut, zahlt nichts.

use std::collections::HashSet;
use std::ops::Range;
use std::sync::mpsc;
use std::sync::Arc;
use std::thread;

use bytemuck::{Pod, Zeroable};

use super::{MaterialId, Scene};

/// Vertex für Linien-Overlays.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct LineVertex {
    pub position: [f32; 3],
    pub color: [f32; 4],
}

/// Kantenlisten für Show Wire als Line-List-Indizes in die szenenweite
/// Vertex-Reihenfolge (alle Meshes hintereinander, wie sie auch der GPU-Vertex-Buffer
/// hält). Jede Kante genau einmal; verschweißte Duplikate an harten Kanten liegen
/// deckungsgleich und stören nicht.
pub struct WireEdges {
    /// Alle Dreieckskanten (Triangulierung).
    pub triangles: Vec<u32>,
    /// Nur die Kanten der Original-Polygone (Quads, N-Gons) — wie 3ds Max und Blender.
    /// FHS: Ohne Polygon-Information (glTF) stehen hier die aus Dreieckspaaren
    /// zurückgewonnenen Quads (`scene::quads`); der Rest sind Dreiecke.
    pub polygons: Vec<u32>,
    /// Ende des Abschnitts jedes Meshes in `triangles` bzw. `polygons` (Reihenfolge von
    /// `Scene::meshes`). Damit lassen sich versteckte Meshes beim Zeichnen auslassen,
    /// ohne die Buffer neu zu bauen.
    pub triangle_ends: Vec<u32>,
    pub polygon_ends: Vec<u32>,
    /// FHS: Innerhalb eines Meshes liegen die Kanten nach Material-Slot geordnet
    /// (`MAT-4`, A3): `slots[i]` nennt Mesh-Index und Material, `*_slot_ends[i]` das Ende
    /// seines Abschnitts. Eine Kante zwischen zwei Slots steht in beiden.
    pub slots: Vec<(usize, MaterialId)>,
    pub triangle_slot_ends: Vec<u32>,
    pub polygon_slot_ends: Vec<u32>,
}

/// FHS: Die Material-Slots eines Meshes in der Reihenfolge ihres ersten Abschnitts, je mit
/// den Dreiecksbereichen (in Dreiecken, nicht Indizes), die sie belegen. Ein Mesh ohne
/// Abschnitte zählt als ein Slot ohne Material.
// A slot usually is one range, and a list of ranges is what is meant.
#[allow(clippy::single_range_in_vec_init)]
pub fn mesh_slots(mesh: &super::Mesh) -> Vec<(MaterialId, Vec<Range<usize>>)> {
    let triangles = mesh.indices.len() / 3;
    if mesh.sections.is_empty() {
        return vec![(MaterialId(u32::MAX), vec![0..triangles])];
    }
    let mut slots: Vec<(MaterialId, Vec<Range<usize>>)> = Vec::new();
    for section in &mesh.sections {
        let start = (section.first_index / 3) as usize;
        let end = (((section.first_index + section.index_count) / 3) as usize).min(triangles);
        if end <= start {
            continue;
        }
        match slots.iter_mut().find(|(m, _)| *m == section.material) {
            Some((_, ranges)) => ranges.push(start..end),
            None => slots.push((section.material, vec![start..end])),
        }
    }
    slots
}

/// Die zusammenhängenden Bereiche eines je Mesh gegliederten Buffers, die zu sichtbaren
/// Meshes gehören. `ends[i]` ist das Ende des Abschnitts von Mesh `i`; benachbarte
/// sichtbare Meshes verschmelzen zu einem Bereich und damit zu einem Draw-Call.
pub fn visible_ranges(ends: &[u32], hidden: impl Fn(usize) -> bool) -> Vec<Range<u32>> {
    let mut ranges: Vec<Range<u32>> = Vec::new();
    let mut start = 0;
    for (i, &end) in ends.iter().enumerate() {
        if !hidden(i) && end > start {
            match ranges.last_mut() {
                Some(last) if last.end == start => last.end = end,
                _ => ranges.push(start..end),
            }
        }
        start = end;
    }
    ranges
}

pub fn wire_edges(scene: &Scene) -> WireEdges {
    let total: usize = scene.meshes.iter().map(|m| m.indices.len()).sum();
    let mut edges = WireEdges {
        triangles: Vec::with_capacity(total),
        polygons: Vec::with_capacity(total),
        triangle_ends: Vec::with_capacity(scene.meshes.len()),
        polygon_ends: Vec::with_capacity(scene.meshes.len()),
        slots: Vec::new(),
        triangle_slot_ends: Vec::new(),
        polygon_slot_ends: Vec::new(),
    };
    let mut base = 0u32;
    for (mesh_index, mesh) in scene.meshes.iter().enumerate() {
        // Kanten verbinden nie zwei Meshes; je Mesh zu sammeln hält die Abschnitte
        // zusammenhängend. FHS: Innerhalb des Meshes je Material-Slot.
        for (material, ranges) in mesh_slots(mesh) {
            let mut all: HashSet<(u32, u32)> = HashSet::new();
            let mut polygon: HashSet<(u32, u32)> = HashSet::new();
            for t in ranges.into_iter().flatten() {
                let Some(tri) = mesh.indices.get(t * 3..t * 3 + 3) else {
                    continue;
                };
                let flags = mesh.edge_flags.get(t).copied().unwrap_or(0b111);
                for (bit, (a, b)) in [(0, 1), (1, 2), (2, 0)].into_iter().enumerate() {
                    let x = tri[a] + base;
                    let y = tri[b] + base;
                    let edge = (x.min(y), x.max(y));
                    all.insert(edge);
                    if flags & (1 << bit) != 0 {
                        polygon.insert(edge);
                    }
                }
            }
            edges
                .triangles
                .extend(all.into_iter().flat_map(|(a, b)| [a, b]));
            edges
                .polygons
                .extend(polygon.into_iter().flat_map(|(a, b)| [a, b]));
            edges.slots.push((mesh_index, material));
            edges.triangle_slot_ends.push(edges.triangles.len() as u32);
            edges.polygon_slot_ends.push(edges.polygons.len() as u32);
        }
        base += mesh.positions.len() as u32;
        edges.triangle_ends.push(edges.triangles.len() as u32);
        edges.polygon_ends.push(edges.polygons.len() as u32);
    }
    edges
}

/// Hintergrund-Berechnung mit Ergebnis über einen Channel.
pub struct AnalysisJob<T> {
    receiver: mpsc::Receiver<T>,
}

impl<T: Send + 'static> AnalysisJob<T> {
    pub fn spawn(
        name: &str,
        scene: Arc<Scene>,
        compute: impl FnOnce(&Scene) -> T + Send + 'static,
    ) -> Self {
        let (sender, receiver) = mpsc::channel();
        let name = name.to_owned();
        let spawned = thread::Builder::new()
            .name(format!("analysis {name}"))
            .spawn(move || {
                let started = std::time::Instant::now();
                let result = compute(&scene);
                log::info!(
                    "Analyse {name}: {:.0} ms",
                    started.elapsed().as_secs_f64() * 1000.0
                );
                // Empfänger weg heißt: Tab wurde geschlossen. Kein Fehler.
                let _ = sender.send(result);
            });
        if spawned.is_err() {
            log::error!("Analyse-Thread konnte nicht gestartet werden");
        }
        Self { receiver }
    }

    pub fn poll(&self) -> Option<T> {
        self.receiver.try_recv().ok()
    }
}

/// Zustand einer lazy berechneten Zusatzinformation.
pub enum Lazy<T> {
    NotStarted,
    Pending(AnalysisJob<T>),
    Done,
}

impl<T: Send + 'static> Lazy<T> {
    /// Startet die Berechnung beim ersten Aufruf und liefert das Ergebnis genau einmal,
    /// sobald es da ist.
    pub fn advance(&mut self, start: impl FnOnce() -> AnalysisJob<T>) -> Option<T> {
        match self {
            Lazy::NotStarted => {
                *self = Lazy::Pending(start());
                None
            }
            Lazy::Pending(job) => {
                let result = job.poll();
                if result.is_some() {
                    *self = Lazy::Done;
                }
                result
            }
            Lazy::Done => None,
        }
    }

    pub fn is_pending(&self) -> bool {
        matches!(self, Lazy::Pending(_))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::primitives;
    use glam::Vec3;

    #[test]
    fn cube_has_twelve_unique_edges_per_face_pair() {
        let scene = primitives::test_scene();
        let cube = &scene.meshes[1];
        let single = Scene::new(
            vec![primitives::cube(
                cube.id,
                "c",
                cube.sections[0].material,
                1.0,
                Vec3::ZERO,
            )],
            vec![],
        );
        // 6 Seiten × (4 Rand- + 1 Diagonalkante) = 30 Kanten, weil die Seiten eigene
        // Vertices haben und Randkanten pro Seite einmal zählen.
        let edges = wire_edges(&single);
        assert_eq!(edges.triangles.len(), 30 * 2);
        // Die Testwürfel-Seiten sind als Dreiecke gebaut: keine Polygon-Information.
        assert_eq!(edges.polygons.len(), 30 * 2);
    }

    #[test]
    fn per_mesh_sections_cover_the_buffers_in_scene_order() {
        let scene = primitives::test_scene();
        let edges = wire_edges(&scene);
        assert_eq!(edges.triangle_ends.len(), scene.meshes.len());
        assert_eq!(
            edges.triangle_ends.last().copied(),
            Some(edges.triangles.len() as u32)
        );
        assert_eq!(
            edges.polygon_ends.last().copied(),
            Some(edges.polygons.len() as u32)
        );
        // Jede Kante eines Abschnitts zeigt in die Vertices ihres Meshes.
        let (mut start, mut base) = (0usize, 0u32);
        for (mesh, end) in scene.meshes.iter().zip(&edges.triangle_ends) {
            let vertices = base..base + mesh.positions.len() as u32;
            assert!(edges.triangles[start..*end as usize]
                .iter()
                .all(|v| vertices.contains(v)));
            start = *end as usize;
            base = vertices.end;
        }
    }

    /// FHS: Ein Mesh mit zwei Material-Slots hat zwei Abschnitte; die Kante zwischen den
    /// Slots gehört zu beiden.
    #[test]
    fn edges_are_grouped_by_material_slot_inside_a_mesh() {
        use crate::scene::{Mesh, MeshSection};
        // Two quads side by side (shared edge 1-4), the left one material 0, the right 1.
        let positions: Vec<Vec3> = [
            [0.0, 0.0],
            [1.0, 0.0],
            [2.0, 0.0],
            [0.0, 1.0],
            [1.0, 1.0],
            [2.0, 1.0],
        ]
        .iter()
        .map(|p: &[f32; 2]| Vec3::new(p[0], p[1], 0.0))
        .collect();
        let indices = vec![0, 1, 4, 0, 4, 3, 1, 2, 5, 1, 5, 4];
        let mesh = Mesh {
            id: crate::scene::MeshId(1),
            name: "two".into(),
            normals: vec![Vec3::Z; positions.len()],
            tangents: Vec::new(),
            uvs: Vec::new(),
            positions,
            sections: vec![
                MeshSection {
                    material: MaterialId(0),
                    first_index: 0,
                    index_count: 6,
                },
                MeshSection {
                    material: MaterialId(1),
                    first_index: 6,
                    index_count: 6,
                },
            ],
            // The diagonals 0-4 and 1-5 are no polygon edges.
            edge_flags: vec![0b011, 0b110, 0b011, 0b110],
            polygons: 2,
            indices,
        };
        let slots = mesh_slots(&mesh);
        assert_eq!(slots.len(), 2);
        assert_eq!(slots[1].0, MaterialId(1));
        assert_eq!(slots[1].1.len(), 1);
        assert_eq!((slots[1].1[0].start, slots[1].1[0].end), (2, 4));
        let scene = Scene::new(vec![mesh], vec![]);
        let edges = wire_edges(&scene);
        assert_eq!(edges.slots, [(0, MaterialId(0)), (0, MaterialId(1))]);
        // Five edges per quad with its diagonal, four without.
        assert_eq!(edges.triangle_slot_ends, [10, 20]);
        assert_eq!(edges.polygon_slot_ends, [8, 16]);
        assert_eq!(edges.triangle_ends, [20]);
        assert_eq!(edges.polygon_ends, [16]);
        let has = |list: &[u32], a: u32, b: u32| {
            list.chunks_exact(2)
                .any(|e| (e[0], e[1]) == (a, b) || (e[0], e[1]) == (b, a))
        };
        // The shared edge 1-4 is drawn with either slot.
        assert!(has(&edges.polygons[..8], 1, 4) && has(&edges.polygons[8..], 1, 4));
        assert!(!has(&edges.polygons, 0, 4) && !has(&edges.polygons, 1, 5));
        // Hiding by slot: only the right quad.
        let only_second = visible_ranges(&edges.polygon_slot_ends, |i| i == 0);
        assert_eq!(only_second, vec![8..16]);
    }

    #[test]
    fn visible_ranges_skip_hidden_meshes_and_merge_neighbours() {
        let ends = [10, 10, 30, 60, 100];
        let runs = |hidden: &dyn Fn(usize) -> bool| -> Vec<(u32, u32)> {
            visible_ranges(&ends, hidden)
                .into_iter()
                .map(|r| (r.start, r.end))
                .collect()
        };
        assert_eq!(runs(&|_| false), [(0, 100)]);
        assert_eq!(runs(&|i| i == 2), [(0, 10), (30, 100)]);
        assert_eq!(runs(&|i| i == 0 || i == 4), [(10, 60)]);
        assert!(runs(&|_| true).is_empty());
        // Mesh 1 hat keine Kanten: Sein leerer Abschnitt trennt die Nachbarn nicht.
        assert_eq!(runs(&|i| i == 1), [(0, 100)]);
    }
}
