//! The sample scene: a head with hair cards, after `buildScene` of the mockup
//! (`mockup/index.html`). `examples/make_head_hair.rs` writes it as `samples/HeadHair.glb`.
//!
//! The head is an ellipsoid with a neck and a nose. The hair consists of flat ribbons that run from the
//! crown over the head and hang down from where they leave it. Every ribbon is mapped onto
//! one card rectangle of the sample project (`samples/LongHair_A.fhs.json`): the root of the
//! card lies at the crown, its tip at the free end, so the texture drawn in the UV work area
//! appears on the head as it is. The sample project names the four hair meshes as PBR-Hair.
//!
//! The hair has two materials (`MAT-4`): `M_Hair` for the long hair and the flyaways,
//! `M_Hair_Fringe` for the fringe. The mesh `Hair_Fringe` has both: the fringe itself and two
//! longer strands that frame the face, so one mesh shows two material slots. In a project
//! with one material ID both slots show the same texture; `samples/LongHair_TwoIDs.fhs.json`
//! gives the fringe a texture set of its own. Every ribbon takes its UVs from the UV space
//! of the material ID its card lies in.

use fhs_core::{BoxFrame, Command, CommandError, MeshShading, Project, SlotRef};
use glam::{Vec2, Vec3};

use super::glb::{write_glb, GlbError, GlbMaterial, GlbMesh, GlbPart};

/// The mockup models the head with a radius of about one unit. glTF counts in metres.
const SCALE: f32 = 0.1;
/// Half axes of the head ellipsoid in mockup units.
pub(super) const HEAD_AXES: Vec3 = Vec3::new(0.85, 1.05, 0.95);
/// Margin of the UVs inside a card, in card units: bilinear filtering at the edge of a
/// ribbon then never reaches into the neighbouring card.
const UV_MARGIN: f32 = 0.01;

/// Names of the cards of the sample project the ribbons are mapped onto.
pub const LONG_CARDS: [&str; 3] = ["Card_Long_Base", "Card_Long_Clumpy", "Card_Long_Thin"];
pub const FRINGE_CARDS: [&str; 2] = ["Card_Fringe", "Card_Fringe_Thin"];
pub const FLYAWAY_CARDS: [&str; 1] = ["Card_Flyaway"];

/// Material indices of the sample scene.
pub const MATERIAL_HEAD: usize = 0;
pub const MATERIAL_HAIR: usize = 1;
pub const MATERIAL_HAIR_FRINGE: usize = 2;
/// Names of the two hair materials: the material slots of the hair meshes.
pub const SLOT_HAIR: &str = "M_Hair";
pub const SLOT_HAIR_FRINGE: &str = "M_Hair_Fringe";

/// Names of the two material IDs of the second sample project and of its scene file.
pub const ID_LONG: &str = "Hair_Long";
pub const ID_FRINGE: &str = "Hair_Fringe";
pub const TWO_IDS_MESH_FILE: &str = "HeadHair_TwoIDs.glb";
/// The one slot of the second sample project that is assigned by hand, as (mesh, material
/// slot): the fringe shows [`ID_FRINGE`]. All other slots are automatic.
pub const FIXED_SLOT: (&str, &str) = ("Hair_Fringe", SLOT_HAIR_FRINGE);
/// Names of the hair meshes of the sample scene.
pub const HAIR_MESHES: [&str; 4] = [
    "Hair_Long_Back",
    "Hair_Long_Sides",
    "Hair_Fringe",
    "Hair_Flyaways",
];

/// The second sample project (`samples/LongHair_TwoIDs.fhs.json`), made from the first one
/// (`MAT-1` to `MAT-5`): the fringe gets a material ID of its own with a square UV space.
/// The hair has two materials, `M_Hair` first and `M_Hair_Fringe` second, and automatic
/// slots show the material IDs in turn (A2), so the long hair and the second slot of the
/// fringe mesh show the first material ID and the fringe would show the second by itself.
/// That one slot, the fringe, is assigned by hand all the same ([`FIXED_SLOT`]): the sample
/// shows both kinds of slot side by side in the material window, and the fringe, whose UVs
/// fit no other UV space, keeps its texture when the material IDs are put in another
/// order. Built with the commands a user or an agent would use, so it also is a walk
/// through them.
pub fn two_id_project(base: &Project) -> Result<Project, CommandError> {
    let mut project = base.clone();
    let mut run = |command: Command| fhs_core::commands::apply(&mut project, &command);
    let first = base.first_material().id.clone();
    run(Command::material_set(&[&first], "name", ID_LONG))?;
    run(Command::MaterialAdd {
        name: Some(ID_FRINGE.to_owned()),
        ratio: Some(1.0),
        orient: None,
        index: None,
    })?;
    let fringe_cards: Vec<String> = base
        .cards()
        .filter(|card| FRINGE_CARDS.contains(&card.name.as_str()))
        .map(|card| card.id.clone())
        .collect();
    run(Command::CardMove {
        ids: fringe_cards.clone(),
        material: ID_FRINGE.to_owned(),
        index: None,
    })?;
    // The two cards side by side fill the square.
    for (id, u) in fringe_cards.iter().zip([0.27, 0.73]) {
        for (key, value) in [("u", u), ("v", 0.5), ("w", 0.42), ("h", 0.94)] {
            run(Command::card_set(&[id], key, value))?;
        }
    }
    // Another scene file: its meshes are named anew. The two materials of the hair come to
    // the two material IDs in turn; the slot of the fringe is assigned on top of that.
    run(Command::SceneSet {
        mesh_file: TWO_IDS_MESH_FILE.to_owned(),
    })?;
    run(Command::MeshShadingSet {
        meshes: HAIR_MESHES.map(str::to_owned).to_vec(),
        shading: MeshShading::PbrHair,
    })?;
    run(Command::SlotAssign {
        slots: vec![SlotRef::new(FIXED_SLOT.0, FIXED_SLOT.1)],
        material: Some(ID_FRINGE.to_owned()),
    })?;
    Ok(project)
}

#[derive(Debug, thiserror::Error)]
pub enum SampleError {
    #[error("the project has no card named \"{0}\"")]
    MissingCard(String),
    #[error("the project has no cards")]
    NoCards,
    #[error("no hair card of the scene uses the card \"{0}\"")]
    UnusedCard(String),
    #[error("{0} forms for {1} material IDs: give one form for all cards, or one per material ID")]
    Forms(usize, usize),
    #[error(transparent)]
    Glb(#[from] GlbError),
}

/// A card rectangle and the size of the UV space it lies in (document units; UV 0–1 spans
/// it).
#[derive(Debug, Clone, Copy)]
pub struct Island {
    pub frame: BoxFrame,
    pub doc_size: [f64; 2],
}

impl Island {
    /// UV of the point (`s` across, `t` along, root at `t = 0`) of the card.
    pub(super) fn uv(&self, s: f32, t: f32) -> Vec2 {
        let inset = |x: f32| UV_MARGIN + x * (1.0 - 2.0 * UV_MARGIN);
        let p = self
            .frame
            .to_parent(f64::from(inset(s)), f64::from(inset(t)));
        Vec2::new(
            (p[0] / self.doc_size[0]) as f32,
            (p[1] / self.doc_size[1]) as f32,
        )
    }
}

/// The card rectangles the ribbons use.
#[derive(Debug, Clone)]
pub struct CardIslands {
    pub long: Vec<Island>,
    pub fringe: Vec<Island>,
    pub flyaway: Vec<Island>,
}

impl CardIslands {
    /// Looks the cards up by the names of the sample project, in whatever material ID they
    /// lie.
    pub fn from_project(project: &Project) -> Result<Self, SampleError> {
        let find = |names: &[&str]| -> Result<Vec<Island>, SampleError> {
            names
                .iter()
                .map(|name| {
                    project
                        .materials
                        .iter()
                        .find_map(|material| {
                            let card = material.cards.iter().find(|card| card.name == *name)?;
                            Some(Island {
                                frame: card.frame(),
                                doc_size: material.size(),
                            })
                        })
                        .ok_or_else(|| SampleError::MissingCard((*name).to_owned()))
                })
                .collect()
        };
        Ok(Self {
            long: find(&LONG_CARDS)?,
            fringe: find(&FRINGE_CARDS)?,
            flyaway: find(&FLYAWAY_CARDS)?,
        })
    }
}

/// One mesh of the sample scene, in metres.
#[derive(Debug, Clone, Default)]
pub struct SampleMesh {
    pub name: String,
    pub material: usize,
    pub positions: Vec<Vec3>,
    pub normals: Vec<Vec3>,
    pub uvs: Vec<Vec2>,
    pub indices: Vec<u32>,
    /// A second material slot on the same vertices: material index and triangle list.
    pub second: Option<(usize, Vec<u32>)>,
}

impl SampleMesh {
    pub(super) fn new(name: &str, material: usize) -> Self {
        Self {
            name: name.to_owned(),
            material,
            ..Self::default()
        }
    }

    /// The triangles added from now on belong to a second material slot.
    fn begin_second(&mut self, material: usize) {
        self.second.get_or_insert((material, Vec::new()));
    }

    /// Number of triangles of all material slots.
    pub fn triangle_count(&self) -> usize {
        (self.indices.len() + self.second.as_ref().map_or(0, |(_, i)| i.len())) / 3
    }

    pub(super) fn push(&mut self, position: Vec3, normal: Vec3, uv: Vec2) -> u32 {
        self.positions.push(position * SCALE);
        self.normals.push(normal.normalize_or(Vec3::Y));
        self.uvs.push(uv);
        (self.positions.len() - 1) as u32
    }

    /// Adds a triangle so that it winds counter-clockwise seen from the side its normals
    /// point to; triangles without area (the poles of the head) are left out.
    fn triangle(&mut self, a: u32, b: u32, c: u32) {
        let [pa, pb, pc] = [a, b, c].map(|i| self.positions[i as usize]);
        let face = (pb - pa).cross(pc - pa);
        if face.length_squared() < 1e-14 {
            return;
        }
        let normal = [a, b, c]
            .iter()
            .map(|i| self.normals[*i as usize])
            .sum::<Vec3>();
        let indices = match &mut self.second {
            Some((_, indices)) => indices,
            None => &mut self.indices,
        };
        if face.dot(normal) >= 0.0 {
            indices.extend([a, b, c]);
        } else {
            indices.extend([a, c, b]);
        }
    }

    pub(super) fn quad(&mut self, a: u32, b: u32, c: u32, d: u32) {
        self.triangle(a, b, c);
        self.triangle(a, c, d);
    }
}

/// Point on the head ellipsoid scaled by `radius`: `azimuth` around Y (0 = front, +Z),
/// `elevation` from the equator towards the crown.
pub(super) fn on_head(azimuth: f32, elevation: f32, radius: f32) -> Vec3 {
    let (sa, ca) = azimuth.sin_cos();
    let (se, ce) = elevation.sin_cos();
    Vec3::new(ce * sa, se, ce * ca) * HEAD_AXES * radius
}

fn head() -> SampleMesh {
    let mut mesh = head_with(48, 32, 24);
    add_nose(&mut mesh, 12, 8);
    mesh
}

/// Adds a nose to the head, so one can see where it looks: an ellipsoid on the front with
/// `nu` segments around and `nv` from its lower to its upper end.
pub(super) fn add_nose(mesh: &mut SampleMesh, nu: u32, nv: u32) {
    let centre = Vec3::new(0.0, -0.1, HEAD_AXES.z * 0.975);
    let radii = Vec3::new(0.1, 0.2, 0.15);
    let base = mesh.positions.len() as u32;
    for j in 0..=nv {
        for i in 0..=nu {
            let azimuth = i as f32 / nu as f32 * std::f32::consts::TAU;
            let elevation = (j as f32 / nv as f32 - 0.5) * std::f32::consts::PI;
            let (sa, ca) = azimuth.sin_cos();
            let (se, ce) = elevation.sin_cos();
            let unit = Vec3::new(ce * sa, se, ce * ca);
            let uv = Vec2::new(i as f32 / nu as f32, 1.0 - j as f32 / nv as f32);
            mesh.push(centre + unit * radii, unit / radii, uv);
        }
    }
    for j in 0..nv {
        for i in 0..nu {
            let a = base + j * (nu + 1) + i;
            mesh.quad(a, a + 1, a + nu + 2, a + nu + 1);
        }
    }
}

/// The head with `nu` segments around and `nv` from the chin to the crown, and a neck of
/// `nc` segments.
pub(super) fn head_with(nu: u32, nv: u32, nc: u32) -> SampleMesh {
    let mut mesh = SampleMesh::new("SM_Head", MATERIAL_HEAD);
    for j in 0..=nv {
        for i in 0..=nu {
            let azimuth = i as f32 / nu as f32 * std::f32::consts::TAU;
            let elevation = (j as f32 / nv as f32 - 0.5) * std::f32::consts::PI;
            let p = on_head(azimuth, elevation, 1.0);
            // Normal of an ellipsoid: the position divided by the squared half axes.
            let n = p / (HEAD_AXES * HEAD_AXES);
            let uv = Vec2::new(i as f32 / nu as f32, 1.0 - j as f32 / nv as f32);
            mesh.push(p, n, uv);
        }
    }
    for j in 0..nv {
        for i in 0..nu {
            let a = j * (nu + 1) + i;
            mesh.quad(a, a + 1, a + nu + 2, a + nu + 1);
        }
    }

    // Neck: a cylinder from inside the head downwards.
    let base = mesh.positions.len() as u32;
    for j in 0..=1u32 {
        for i in 0..=nc {
            let angle = i as f32 / nc as f32 * std::f32::consts::TAU;
            let (s, c) = angle.sin_cos();
            let p = Vec3::new(s * 0.36, -0.75 - j as f32 * 1.5, c * 0.36 - 0.06);
            mesh.push(
                p,
                Vec3::new(s, 0.0, c),
                Vec2::new(i as f32 / nc as f32, j as f32),
            );
        }
    }
    for i in 0..nc {
        let a = base + i;
        mesh.quad(a, a + 1, a + nc + 2, a + nc + 1);
    }
    mesh
}

/// Shape of one ribbon.
struct Ribbon {
    /// Direction around the head in degrees (0 = front, 90 = the head's left side, +X).
    azimuth: f32,
    /// Distance from the head surface as a factor of its radius; layers use different ones.
    radius: f32,
    /// Elevation where the ribbon starts (near the crown) and where it leaves the head.
    from: f32,
    to: f32,
    /// Length of the free-hanging part.
    hang: f32,
    width: f32,
}

/// Appends a ribbon to `mesh`, mapped onto `card`.
fn add_ribbon(mesh: &mut SampleMesh, card: &Island, ribbon: &Ribbon) {
    const ON_HEAD: usize = 10;
    const HANGING: usize = 8;
    let azimuth = ribbon.azimuth.to_radians();
    let (sa, ca) = azimuth.sin_cos();
    let outward = Vec3::new(sa, 0.0, ca);

    // The centre line: an arc over the head, then a fall that swings slightly outwards.
    // With each point the direction that counts as "away from the head" there.
    let mut line: Vec<(Vec3, Vec3)> = (0..=ON_HEAD)
        .map(|i| {
            let e = ribbon.from + (ribbon.to - ribbon.from) * i as f32 / ON_HEAD as f32;
            let (se, ce) = e.sin_cos();
            (
                on_head(azimuth, e, ribbon.radius),
                Vec3::new(ce * sa, se, ce * ca),
            )
        })
        .collect();
    if ribbon.hang > 0.0 {
        let last = line[ON_HEAD].0;
        for i in 1..=HANGING {
            let f = i as f32 / HANGING as f32;
            let swing = 0.12 * f * f * ribbon.hang;
            line.push((
                last + outward * swing - Vec3::Y * (ribbon.hang * f),
                outward,
            ));
        }
    }

    let mut lengths = vec![0.0f32];
    for pair in line.windows(2) {
        lengths.push(lengths[lengths.len() - 1] + (pair[1].0 - pair[0].0).length());
    }
    let total = lengths[lengths.len() - 1].max(1e-6);
    // Across the ribbon: horizontal and tangential to the head.
    let across = Vec3::new(ca, 0.0, -sa);

    let base = mesh.positions.len() as u32;
    for (i, (point, away)) in line.iter().enumerate() {
        let next = line[(i + 1).min(line.len() - 1)].0;
        let previous = line[i.saturating_sub(1)].0;
        let along = (next - previous).normalize_or(-Vec3::Y);
        let mut normal = along.cross(across).normalize_or(*away);
        if normal.dot(*away) < 0.0 {
            normal = -normal;
        }
        let t = lengths[i] / total;
        for s in [0.0f32, 1.0] {
            let offset = (s - 0.5) * ribbon.width;
            mesh.push(*point + across * offset, normal, card.uv(s, t));
        }
    }
    for i in 0..line.len() as u32 - 1 {
        let a = base + i * 2;
        mesh.quad(a, a + 1, a + 3, a + 2);
    }
}

/// Builds the head and its four hair meshes.
pub fn head_with_hair(islands: &CardIslands) -> Vec<SampleMesh> {
    let mut back = SampleMesh::new("Hair_Long_Back", MATERIAL_HAIR);
    let mut sides = SampleMesh::new("Hair_Long_Sides", MATERIAL_HAIR);
    let mut fringe = SampleMesh::new("Hair_Fringe", MATERIAL_HAIR_FRINGE);
    let mut flyaways = SampleMesh::new("Hair_Flyaways", MATERIAL_HAIR);

    // The cards take turns, so that neighbouring ribbons do not show the same texture.
    let mut turn = 0usize;
    let mut next = |cards: &[Island]| {
        turn += 1;
        cards[(turn * 7 + turn / 3) % cards.len().max(1)]
    };

    // Back of the head: two layers, the outer one starting lower.
    for step in 0..16 {
        let azimuth = 104.0 + step as f32 * 10.0;
        let card = next(&islands.long);
        add_ribbon(
            &mut back,
            &card,
            &Ribbon {
                azimuth,
                radius: 1.03,
                from: 1.52,
                to: -0.2,
                hang: 1.75,
                width: 0.36,
            },
        );
        let card = next(&islands.long);
        add_ribbon(
            &mut back,
            &card,
            &Ribbon {
                azimuth: azimuth + 5.0,
                radius: 1.075,
                from: 1.05,
                to: -0.25,
                hang: 1.6,
                width: 0.36,
            },
        );
    }
    // Both sides.
    for sign in [1.0f32, -1.0] {
        for step in 0..5 {
            let azimuth = 52.0 + step as f32 * 11.0;
            let card = next(&islands.long);
            add_ribbon(
                &mut sides,
                &card,
                &Ribbon {
                    azimuth: sign * azimuth,
                    radius: 1.03,
                    from: 1.52,
                    to: -0.2,
                    hang: 1.7,
                    width: 0.36,
                },
            );
            let card = next(&islands.long);
            add_ribbon(
                &mut sides,
                &card,
                &Ribbon {
                    azimuth: sign * (azimuth + 5.0),
                    radius: 1.075,
                    from: 1.0,
                    to: -0.25,
                    hang: 1.5,
                    width: 0.36,
                },
            );
        }
    }
    // Fringe over the forehead.
    for step in 0..9 {
        let card = next(&islands.fringe);
        add_ribbon(
            &mut fringe,
            &card,
            &Ribbon {
                azimuth: -44.0 + step as f32 * 11.0,
                radius: 1.04,
                from: 1.53,
                to: 0.5,
                hang: 0.14,
                width: 0.3,
            },
        );
    }
    // A few short strands that stand off all around.
    for azimuth in [30.0f32, 75.0, 128.0, 170.0, 214.0, 262.0, 300.0, 338.0] {
        let card = next(&islands.flyaway);
        add_ribbon(
            &mut flyaways,
            &card,
            &Ribbon {
                azimuth,
                radius: 1.13,
                from: 1.25,
                to: 0.15,
                hang: 0.25,
                width: 0.3,
            },
        );
    }
    // Two longer strands beside the fringe that frame the face. They belong to the fringe
    // mesh but carry the material of the long hair: one mesh, two material slots.
    fringe.begin_second(MATERIAL_HAIR);
    for azimuth in [-49.0f32, 49.0] {
        let card = next(&islands.long);
        add_ribbon(
            &mut fringe,
            &card,
            &Ribbon {
                azimuth,
                radius: 1.095,
                from: 1.4,
                to: 0.2,
                hang: 0.95,
                width: 0.3,
            },
        );
    }
    vec![head(), back, sides, fringe, flyaways]
}

/// The materials of the sample scene, indexed by [`MATERIAL_HEAD`], [`MATERIAL_HAIR`] and
/// [`MATERIAL_HAIR_FRINGE`].
pub fn materials() -> Vec<GlbMaterial> {
    vec![
        GlbMaterial {
            name: "M_Head".to_owned(),
            base_color: [0.6, 0.58, 0.56, 1.0],
            roughness: 0.6,
            double_sided: false,
        },
        GlbMaterial {
            name: SLOT_HAIR.to_owned(),
            base_color: [0.2, 0.12, 0.07, 1.0],
            roughness: 0.4,
            double_sided: true,
        },
        GlbMaterial {
            name: SLOT_HAIR_FRINGE.to_owned(),
            base_color: [0.24, 0.14, 0.08, 1.0],
            roughness: 0.4,
            double_sided: true,
        },
    ]
}

/// The sample scene as the bytes of a `.glb` file.
pub fn head_with_hair_glb(project: &Project) -> Result<Vec<u8>, SampleError> {
    let islands = CardIslands::from_project(project)?;
    let meshes = head_with_hair(&islands);
    let more: Vec<Vec<GlbPart>> = meshes
        .iter()
        .map(|mesh| {
            mesh.second
                .iter()
                .map(|(material, indices)| GlbPart {
                    material: *material,
                    indices,
                })
                .collect()
        })
        .collect();
    let glb: Vec<GlbMesh> = meshes
        .iter()
        .zip(&more)
        .map(|(mesh, more)| GlbMesh {
            name: &mesh.name,
            material: mesh.material,
            positions: &mesh.positions,
            normals: &mesh.normals,
            uvs: &mesh.uvs,
            indices: &mesh.indices,
            more,
        })
        .collect();
    Ok(write_glb(&glb, &materials())?)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = include_str!("../../../../samples/LongHair_A.fhs.json");

    fn islands() -> CardIslands {
        let project = Project::from_json_str(SAMPLE).expect("the sample project loads");
        CardIslands::from_project(&project).expect("the sample has the cards")
    }

    #[test]
    fn the_scene_has_a_head_and_four_hair_meshes() {
        let meshes = head_with_hair(&islands());
        let names: Vec<&str> = meshes.iter().map(|m| m.name.as_str()).collect();
        assert_eq!(
            names,
            [
                "SM_Head",
                "Hair_Long_Back",
                "Hair_Long_Sides",
                "Hair_Fringe",
                "Hair_Flyaways"
            ]
        );
        for mesh in &meshes {
            assert!(!mesh.indices.is_empty(), "{}", mesh.name);
            assert_eq!(mesh.indices.len() % 3, 0);
            assert_eq!(mesh.positions.len(), mesh.normals.len());
            assert_eq!(mesh.positions.len(), mesh.uvs.len());
            assert!(all_indices(mesh).all(|i| (i as usize) < mesh.positions.len()));
            for n in &mesh.normals {
                assert!((n.length() - 1.0).abs() < 1e-4, "{}", mesh.name);
            }
            let is_hair = mesh.name.to_lowercase().contains("hair");
            let hair_material = [MATERIAL_HAIR, MATERIAL_HAIR_FRINGE].contains(&mesh.material);
            assert_eq!(is_hair, hair_material, "{}", mesh.name);
        }
        // 32 + 20 + (9 + 2) + 8 ribbons.
        let ribbons = |mesh: &SampleMesh, rows: usize| mesh.positions.len() / (rows * 2);
        assert_eq!(ribbons(&meshes[1], 19), 32);
        assert_eq!(ribbons(&meshes[2], 19), 20);
        assert_eq!(ribbons(&meshes[3], 19), 11);
        assert_eq!(ribbons(&meshes[4], 19), 8);
    }

    fn all_indices(mesh: &SampleMesh) -> impl Iterator<Item = u32> + '_ {
        mesh.indices
            .iter()
            .chain(mesh.second.iter().flat_map(|(_, indices)| indices.iter()))
            .copied()
    }

    /// `MAT-4`: the fringe mesh has two material slots, the fringe itself and the two
    /// strands beside it with the material of the long hair; the others have one.
    #[test]
    fn the_fringe_mesh_has_two_material_slots() {
        let meshes = head_with_hair(&islands());
        for mesh in &meshes {
            assert_eq!(
                mesh.second.is_some(),
                mesh.name == "Hair_Fringe",
                "{}",
                mesh.name
            );
        }
        let fringe = &meshes[3];
        assert_eq!(fringe.material, MATERIAL_HAIR_FRINGE);
        let (material, indices) = fringe.second.as_ref().expect("checked above");
        assert_eq!(*material, MATERIAL_HAIR);
        // 18 quads per ribbon: nine ribbons of the fringe, two beside it.
        assert_eq!(fringe.indices.len(), 9 * 18 * 6);
        assert_eq!(indices.len(), 2 * 18 * 6);
        assert_eq!(fringe.triangle_count(), 11 * 18 * 2);
        // The second slot uses the last two ribbons and nothing of the fringe.
        let first_vertex = 9 * 19 * 2;
        assert!(indices.iter().all(|i| *i as usize >= first_vertex));
        assert!(fringe.indices.iter().all(|i| (*i as usize) < first_vertex));
        let names: Vec<String> = materials().into_iter().map(|m| m.name).collect();
        assert_eq!(names, ["M_Head", SLOT_HAIR, SLOT_HAIR_FRINGE]);
    }

    /// The ribbons take their UVs from the UV space of the material ID their card lies in:
    /// the same scene fits a project that gives the fringe a material ID of its own.
    #[test]
    fn uvs_follow_the_material_id_of_the_card() {
        let mut project = Project::from_json_str(SAMPLE).expect("the sample project loads");
        let mut fringe = fhs_core::Material {
            id: "m2".into(),
            name: "Fringe".into(),
            ratio: 1.0,
            ..Default::default()
        };
        for name in FRINGE_CARDS {
            let cards = &mut project.materials[0].cards;
            let at = cards.iter().position(|c| c.name == name).expect("a card");
            let mut card = cards.remove(at);
            // Somewhere else in the square UV space.
            (card.cx, card.cy) = (0.3 + 0.4 * fringe.cards.len() as f64, 0.5);
            fringe.cards.push(card);
        }
        project.materials.push(fringe);
        let islands = CardIslands::from_project(&project).expect("all cards are found");
        assert!(islands.fringe.iter().all(|i| i.doc_size == [1.0, 1.0]));
        assert!(islands.long.iter().all(|i| i.doc_size == [2.0, 1.0]));
        let meshes = head_with_hair(&islands);
        let fringe = &meshes[3];
        for index in &fringe.indices {
            let uv = fringe.uvs[*index as usize];
            assert!(inside(uv, &islands.fringe), "{uv} lies in no fringe card");
        }
        let (_, second) = fringe.second.as_ref().expect("two slots");
        for index in second {
            let uv = fringe.uvs[*index as usize];
            assert!(inside(uv, &islands.long), "{uv} lies in no long card");
        }
    }

    /// `uv` lies in one of the cards, each measured in its own UV space.
    fn inside(uv: Vec2, cards: &[Island]) -> bool {
        cards.iter().any(|card| {
            card.frame.contains([
                f64::from(uv.x) * card.doc_size[0],
                f64::from(uv.y) * card.doc_size[1],
            ])
        })
    }

    #[test]
    fn hair_uvs_lie_inside_the_cards_they_use() {
        let islands = islands();
        let meshes = head_with_hair(&islands);
        // The fringe mesh uses the fringe cards and, for the strands beside it, long ones.
        let fringe_and_long: Vec<Island> = islands
            .fringe
            .iter()
            .chain(&islands.long)
            .copied()
            .collect();
        for (mesh, cards) in [
            (&meshes[1], &islands.long),
            (&meshes[2], &islands.long),
            (&meshes[3], &fringe_and_long),
            (&meshes[4], &islands.flyaway),
        ] {
            for uv in &mesh.uvs {
                assert!(
                    (0.0..=1.0).contains(&uv.x) && (0.0..=1.0).contains(&uv.y),
                    "{}: {uv}",
                    mesh.name
                );
                assert!(inside(*uv, cards), "{}: {uv} lies in no card", mesh.name);
            }
        }
    }

    #[test]
    fn the_root_of_a_card_lies_at_the_crown() {
        let islands = islands();
        let meshes = head_with_hair(&islands);
        let back = &meshes[1];
        // First ribbon of the back: its first row is the start near the crown, its last row
        // the free end far below. In the card, the first row lies at the root (v near 0).
        let rows = 19;
        let (top, bottom) = (back.positions[0], back.positions[(rows - 1) * 2]);
        assert!(top.y > 0.09 && bottom.y < -0.15, "{top} {bottom}");
        let card = islands
            .long
            .iter()
            .find(|card| inside(back.uvs[0], std::slice::from_ref(card)))
            .expect("the ribbon lies in a long card");
        let v_of = |uv: Vec2| {
            card.frame.from_parent([
                f64::from(uv.x) * card.doc_size[0],
                f64::from(uv.y) * card.doc_size[1],
            ])[1]
        };
        assert!(v_of(back.uvs[0]) < 0.05, "root at the crown");
        assert!(v_of(back.uvs[(rows - 1) * 2]) > 0.95, "tip at the free end");
    }

    #[test]
    fn triangles_face_the_way_their_normals_point() {
        for mesh in head_with_hair(&islands()) {
            let indices: Vec<u32> = all_indices(&mesh).collect();
            for tri in indices.chunks_exact(3) {
                let [a, b, c] = [tri[0], tri[1], tri[2]].map(|i| mesh.positions[i as usize]);
                let face = (b - a).cross(c - a);
                let normal: Vec3 = tri.iter().map(|i| mesh.normals[*i as usize]).sum();
                assert!(face.dot(normal) > 0.0, "{}", mesh.name);
            }
        }
    }

    #[test]
    fn the_head_is_about_the_size_of_a_head() {
        let meshes = head_with_hair(&islands());
        let head = &meshes[0];
        let top = head.positions.iter().map(|p| p.y).fold(f32::MIN, f32::max);
        let width = head.positions.iter().map(|p| p.x).fold(f32::MIN, f32::max);
        assert!((top - 0.105).abs() < 1e-4, "{top}");
        assert!((width - 0.085).abs() < 1e-3, "{width}");
    }

    /// The second sample: two material IDs, the fringe in a square UV space of its own, one
    /// slot assigned. Both files in the repository are what the generator writes.
    #[test]
    fn the_two_id_sample_is_what_the_generator_writes() {
        let base = Project::from_json_str(SAMPLE).expect("the sample project loads");
        let project = two_id_project(&base).expect("the commands apply");
        let names: Vec<&str> = project.materials.iter().map(|m| m.name.as_str()).collect();
        assert_eq!(names, [ID_LONG, ID_FRINGE]);
        assert_eq!(project.materials[0].size(), [2.0, 1.0]);
        assert_eq!(project.materials[1].size(), [1.0, 1.0]);
        assert_eq!(project.materials[0].cards.len(), 4);
        let fringe: Vec<&str> = project.materials[1]
            .cards
            .iter()
            .map(|card| card.name.as_str())
            .collect();
        assert_eq!(fringe, FRINGE_CARDS);
        // The cards lie inside their square.
        for card in &project.materials[1].cards {
            let aabb = card.frame().aabb();
            assert!(aabb.x0 >= 0.0 && aabb.x1 <= 1.0 && aabb.y0 >= 0.0 && aabb.y1 <= 1.0);
        }
        assert_eq!(project.scene.mesh_file, TWO_IDS_MESH_FILE);
        assert_eq!(project.scene.shading.len(), 4);
        // One slot is assigned by hand, the fringe; the others are automatic and show the
        // two material IDs in turn (A2), in the order of the material window.
        let slots = [
            ("Hair_Long_Back", SLOT_HAIR),
            ("Hair_Long_Sides", SLOT_HAIR),
            ("Hair_Fringe", SLOT_HAIR_FRINGE),
            ("Hair_Fringe", SLOT_HAIR),
            ("Hair_Flyaways", SLOT_HAIR),
        ];
        assert_eq!(FIXED_SLOT, slots[2]);
        assert_eq!(project.scene.slots.len(), 1);
        assert_eq!(
            project.assigned_material(FIXED_SLOT.0, FIXED_SLOT.1),
            Some(1)
        );
        assert_eq!(
            project.shown_materials(slots),
            [(0, false), (0, false), (1, true), (0, false), (0, false)]
        );
        // The assignment changes no picture: without it every slot shows the same material
        // ID, so the scene file is the one it was.
        let mut automatic = project.clone();
        fhs_core::commands::apply(
            &mut automatic,
            &Command::SlotAssign {
                slots: vec![SlotRef::new(FIXED_SLOT.0, FIXED_SLOT.1)],
                material: None,
            },
        )
        .expect("the slot goes back to automatic");
        assert!(automatic.scene.slots.is_empty());
        let shown =
            |p: &Project| -> Vec<usize> { p.shown_materials(slots).iter().map(|s| s.0).collect() };
        assert_eq!(shown(&automatic), shown(&project));
        // What it is for: with the material IDs in the other order the automatic slots
        // follow the order, the assigned one keeps the fringe.
        let mut swapped = project.clone();
        swapped.materials.swap(0, 1);
        assert_eq!(
            swapped.shown_materials(slots),
            [(0, false), (0, false), (0, true), (0, false), (0, false)]
        );
        assert_eq!(swapped.materials[0].name, ID_FRINGE);

        let committed = include_str!("../../../../samples/LongHair_TwoIDs.fhs.json");
        assert_eq!(
            project.to_json_string().trim_end(),
            committed.replace("\r\n", "\n").trim_end(),
            "samples/LongHair_TwoIDs.fhs.json is out of date: run make_head_hair --two-ids"
        );
        let bytes = head_with_hair_glb(&project).expect("the scene can be written");
        let scene: &[u8] = include_bytes!("../../../../samples/HeadHair_TwoIDs.glb");
        assert!(
            bytes == scene,
            "samples/HeadHair_TwoIDs.glb is out of date: run make_head_hair --two-ids"
        );
        // Not the scene of the first sample: the fringe has other UVs.
        let one: &[u8] = include_bytes!("../../../../samples/HeadHair.glb");
        assert!(bytes != one);
    }

    #[test]
    fn a_project_without_the_cards_is_an_error() {
        let mut project = Project::from_json_str(SAMPLE).expect("the sample project loads");
        project.materials[0]
            .cards
            .retain(|card| card.name != "Card_Fringe");
        let error = CardIslands::from_project(&project).expect_err("a card is missing");
        assert!(matches!(error, SampleError::MissingCard(name) if name == "Card_Fringe"));
    }

    #[test]
    fn the_file_in_the_repository_is_what_the_generator_writes() {
        // `samples/HeadHair.glb` is written by `examples/make_head_hair.rs`. If this fails,
        // the generator changed: run the example again and commit the file.
        let project = Project::from_json_str(SAMPLE).expect("the sample project loads");
        let bytes = head_with_hair_glb(&project).expect("the sample scene can be written");
        let committed: &[u8] = include_bytes!("../../../../samples/HeadHair.glb");
        assert!(bytes == committed, "samples/HeadHair.glb is out of date");
    }

    #[test]
    fn the_sample_project_names_the_hair_meshes_of_its_scene() {
        use crate::view::{SceneView, ShadingGroup};

        let project = Project::from_json_str(SAMPLE).expect("the sample project loads");
        let bytes = head_with_hair_glb(&project).expect("the sample scene can be written");
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/ap5-tests")
            .join(format!("sample-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("test folder under target/");
        let path = dir.join("HeadHair.glb");
        std::fs::write(&path, &bytes).expect("write the test file");
        let scene = crate::scene::import::import_file(&path);
        let _ = std::fs::remove_file(&path);
        let _ = std::fs::remove_dir(&dir);
        let scene = scene.expect("the importer reads the sample file");

        assert_eq!(scene.meshes.len(), 5);
        assert!(scene.has_uvs);
        // Three materials; the fringe mesh uses both hair materials.
        assert_eq!(scene.materials.len(), 3);
        let fringe = scene
            .meshes
            .iter()
            .find(|mesh| mesh.name == "Hair_Fringe")
            .expect("the fringe mesh");
        let slots: Vec<u32> = fringe.sections.iter().map(|s| s.material.0).collect();
        assert_eq!(slots, [MATERIAL_HAIR_FRINGE as u32, MATERIAL_HAIR as u32]);
        let mut view = SceneView::from_scene("HeadHair.glb", None, scene);
        assert!(view.hair_slots(&project).is_empty(), "no hair mesh yet");
        // The import guesses nothing (`3D-3`) …
        let all_default = view.scene().is_some_and(|scene| {
            scene
                .meshes
                .iter()
                .all(|mesh| view.shading_group(mesh.id) == ShadingGroup::PbrDefault)
        });
        assert!(all_default);
        // … the sample project says which meshes are hair.
        assert!(view.apply_project_shading(&project.scene));
        let scene = view.scene().expect("ready");
        let groups: Vec<ShadingGroup> = scene
            .meshes
            .iter()
            .map(|mesh| view.shading_group(mesh.id))
            .collect();
        assert_eq!(
            groups[0],
            ShadingGroup::PbrDefault,
            "{}",
            scene.meshes[0].name
        );
        assert!(groups[1..].iter().all(|g| *g == ShadingGroup::PbrHair));

        // `MAT-4`: five material slots on the four hair meshes; nothing is assigned, and
        // with one material ID all of them show it (A2).
        let slots = view.hair_slots(&project);
        let listed: Vec<(&str, &str)> = slots
            .iter()
            .map(|slot| (slot.mesh_name.as_str(), slot.slot_name.as_str()))
            .collect();
        assert_eq!(
            listed,
            [
                ("Hair_Long_Back", SLOT_HAIR),
                ("Hair_Long_Sides", SLOT_HAIR),
                ("Hair_Fringe", SLOT_HAIR_FRINGE),
                ("Hair_Fringe", SLOT_HAIR),
                ("Hair_Flyaways", SLOT_HAIR),
            ]
        );
        assert!(slots.iter().all(|slot| !slot.assigned && slot.shown == 0));
        assert!(slots.iter().all(|slot| slot.shown_id == "m1"));
        // A second material ID: the second material of the hair (the fringe) shows it,
        // without an assignment.
        let mut project = project;
        project.materials.push(fhs_core::Material {
            id: "m2".into(),
            name: "Fringe".into(),
            ..Default::default()
        });
        let shown_by = |project: &Project| -> Vec<(usize, bool)> {
            view.hair_slots(project)
                .iter()
                .map(|s| (s.shown, s.assigned))
                .collect()
        };
        assert_eq!(
            shown_by(&project),
            [(0, false), (0, false), (1, false), (0, false), (0, false)]
        );
        assert_eq!(view.hair_slots(&project)[2].shown_id, "m2");
        // An assignment in the project reaches exactly its slot and leaves the others.
        project.scene.set_slot("Hair_Fringe", SLOT_HAIR, Some("m2"));
        assert_eq!(
            shown_by(&project),
            [(0, false), (0, false), (1, false), (1, true), (0, false)]
        );
    }
}
