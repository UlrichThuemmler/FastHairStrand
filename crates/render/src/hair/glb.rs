//! A minimal writer for binary glTF 2.0 (`.glb`): triangle meshes with positions, normals,
//! one UV set and named materials. Written by hand, without a JSON library, for the sample
//! head (`sample.rs`); what it writes is read back by the importer of this crate.
//!
//! Layout of the file: a 12 byte header, a JSON chunk (padded with spaces) and one binary
//! chunk (padded with zeros). Every mesh becomes a node with one mesh of one primitive; its
//! four accessors (indices, positions, normals, UVs) each have a buffer view of their own.
//! Coordinates are written as they are: glTF is Y-up, right-handed, in metres, with the UV
//! origin at the top left, exactly like the scenes of this crate.

use glam::{Vec2, Vec3};

/// One mesh to write. The three attribute slices must have the same length.
#[derive(Debug, Clone, Copy)]
pub struct GlbMesh<'a> {
    pub name: &'a str,
    /// Index into the material list.
    pub material: usize,
    pub positions: &'a [Vec3],
    pub normals: &'a [Vec3],
    pub uvs: &'a [Vec2],
    /// Triangle list.
    pub indices: &'a [u32],
    /// Further primitives of the same mesh on the same vertices, each with a material of
    /// its own: the importer reads them as further material slots of the mesh.
    pub more: &'a [GlbPart<'a>],
}

/// A further primitive of a [`GlbMesh`].
#[derive(Debug, Clone, Copy)]
pub struct GlbPart<'a> {
    /// Index into the material list.
    pub material: usize,
    /// Triangle list into the vertices of the mesh.
    pub indices: &'a [u32],
}

/// A material: only what a viewer needs to tell the parts apart.
#[derive(Debug, Clone, PartialEq)]
pub struct GlbMaterial {
    pub name: String,
    /// Linear RGBA.
    pub base_color: [f32; 4],
    pub roughness: f32,
    pub double_sided: bool,
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum GlbError {
    #[error("mesh \"{0}\" has {1} positions but {2} normals and {3} UVs")]
    AttributeLengths(String, usize, usize, usize),
    #[error("mesh \"{0}\" has an index list that is no triangle list or points past its vertices")]
    Indices(String),
    #[error("mesh \"{0}\" names material {1}, but there are only {2}")]
    Material(String, usize, usize),
    #[error("mesh \"{0}\" is empty")]
    Empty(String),
    #[error("the file would be larger than 4 GiB")]
    TooLarge,
}

const GLB_MAGIC: u32 = 0x4654_6C67; // "glTF"
const CHUNK_JSON: u32 = 0x4E4F_534A; // "JSON"
const CHUNK_BIN: u32 = 0x004E_4942; // "BIN\0"
const FLOAT: u32 = 5126;
const UNSIGNED_INT: u32 = 5125;
const ARRAY_BUFFER: u32 = 34962;
const ELEMENT_ARRAY_BUFFER: u32 = 34963;

/// A JSON string literal, quotes included.
fn json_string(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('"');
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// A JSON number. Rust prints the shortest text that reads back as the same `f32`; values
/// that JSON cannot express become 0.
fn json_number(value: f32) -> String {
    if value.is_finite() {
        format!("{value}")
    } else {
        "0".to_owned()
    }
}

fn json_numbers(values: &[f32]) -> String {
    let parts: Vec<String> = values.iter().map(|v| json_number(*v)).collect();
    format!("[{}]", parts.join(","))
}

/// The binary chunk while it grows, and the buffer views and accessors that describe it.
#[derive(Default)]
struct Buffer {
    bytes: Vec<u8>,
    views: Vec<String>,
    accessors: Vec<String>,
}

impl Buffer {
    /// Appends a block and returns the index of its accessor. `extra` is appended to the
    /// accessor object (the bounds of positions).
    fn push(
        &mut self,
        data: &[u8],
        target: u32,
        component: u32,
        count: usize,
        kind: &str,
        extra: &str,
    ) -> usize {
        // Every block holds 4 byte components, so the offsets stay aligned by themselves.
        let offset = self.bytes.len();
        self.bytes.extend_from_slice(data);
        self.views.push(format!(
            "{{\"buffer\":0,\"byteOffset\":{offset},\"byteLength\":{},\"target\":{target}}}",
            data.len()
        ));
        self.accessors.push(format!(
            "{{\"bufferView\":{},\"componentType\":{component},\"count\":{count},\"type\":\"{kind}\"{extra}}}",
            self.views.len() - 1
        ));
        self.accessors.len() - 1
    }
}

/// Writes the meshes as one `.glb` file.
pub fn write_glb(meshes: &[GlbMesh], materials: &[GlbMaterial]) -> Result<Vec<u8>, GlbError> {
    let mut buffer = Buffer::default();
    let mut mesh_json = Vec::new();
    let mut node_json = Vec::new();

    for (index, mesh) in meshes.iter().enumerate() {
        let name = mesh.name.to_owned();
        let count = mesh.positions.len();
        if count == 0 || mesh.indices.is_empty() {
            return Err(GlbError::Empty(name));
        }
        if mesh.normals.len() != count || mesh.uvs.len() != count {
            return Err(GlbError::AttributeLengths(
                name,
                count,
                mesh.normals.len(),
                mesh.uvs.len(),
            ));
        }
        // The first primitive and the further ones: material and triangle list each.
        let parts: Vec<(usize, &[u32])> = std::iter::once((mesh.material, mesh.indices))
            .chain(mesh.more.iter().map(|part| (part.material, part.indices)))
            .collect();
        for (material, indices) in &parts {
            if indices.is_empty() {
                return Err(GlbError::Empty(name));
            }
            if indices.len() % 3 != 0 || indices.iter().any(|i| *i as usize >= count) {
                return Err(GlbError::Indices(name));
            }
            if *material >= materials.len() {
                return Err(GlbError::Material(name, *material, materials.len()));
            }
        }
        let index_accessors: Vec<usize> = parts
            .iter()
            .map(|(_, indices)| {
                buffer.push(
                    bytemuck::cast_slice(indices),
                    ELEMENT_ARRAY_BUFFER,
                    UNSIGNED_INT,
                    indices.len(),
                    "SCALAR",
                    "",
                )
            })
            .collect();
        // glTF requires the bounds of every position accessor.
        let (min, max) = mesh.positions.iter().fold(
            (Vec3::splat(f32::INFINITY), Vec3::splat(f32::NEG_INFINITY)),
            |(min, max), p| (min.min(*p), max.max(*p)),
        );
        let bounds = format!(
            ",\"min\":{},\"max\":{}",
            json_numbers(&min.to_array()),
            json_numbers(&max.to_array())
        );
        let positions: Vec<[f32; 3]> = mesh.positions.iter().map(|p| p.to_array()).collect();
        let positions = buffer.push(
            bytemuck::cast_slice(&positions),
            ARRAY_BUFFER,
            FLOAT,
            count,
            "VEC3",
            &bounds,
        );
        let normals: Vec<[f32; 3]> = mesh.normals.iter().map(|n| n.to_array()).collect();
        let normals = buffer.push(
            bytemuck::cast_slice(&normals),
            ARRAY_BUFFER,
            FLOAT,
            count,
            "VEC3",
            "",
        );
        let uvs: Vec<[f32; 2]> = mesh.uvs.iter().map(|uv| uv.to_array()).collect();
        let uvs = buffer.push(
            bytemuck::cast_slice(&uvs),
            ARRAY_BUFFER,
            FLOAT,
            count,
            "VEC2",
            "",
        );

        let name = json_string(mesh.name);
        let primitives: Vec<String> = parts
            .iter()
            .zip(&index_accessors)
            .map(|((material, _), indices)| {
                format!(
                    "{{\"attributes\":{{\"POSITION\":{positions},\"NORMAL\":{normals},\"TEXCOORD_0\":{uvs}}},\"indices\":{indices},\"material\":{material},\"mode\":4}}"
                )
            })
            .collect();
        mesh_json.push(format!(
            "{{\"name\":{name},\"primitives\":[{}]}}",
            primitives.join(",")
        ));
        node_json.push(format!("{{\"name\":{name},\"mesh\":{index}}}"));
    }

    let material_json: Vec<String> = materials
        .iter()
        .map(|m| {
            format!(
                "{{\"name\":{},\"pbrMetallicRoughness\":{{\"baseColorFactor\":{},\"metallicFactor\":0,\"roughnessFactor\":{}}},\"doubleSided\":{}}}",
                json_string(&m.name),
                json_numbers(&m.base_color),
                json_number(m.roughness),
                m.double_sided
            )
        })
        .collect();
    let scene_nodes: Vec<String> = (0..meshes.len()).map(|i| i.to_string()).collect();

    let mut json =
        String::from("{\"asset\":{\"version\":\"2.0\",\"generator\":\"FastHairStrand\"}");
    json.push_str(&format!(
        ",\"scene\":0,\"scenes\":[{{\"nodes\":[{}]}}]",
        scene_nodes.join(",")
    ));
    // Empty arrays are not allowed in glTF: leave the property out instead.
    let mut list = |key: &str, items: &[String]| {
        if !items.is_empty() {
            json.push_str(&format!(",\"{key}\":[{}]", items.join(",")));
        }
    };
    list("nodes", &node_json);
    list("meshes", &mesh_json);
    list("materials", &material_json);
    list("accessors", &buffer.accessors);
    list("bufferViews", &buffer.views);
    if !buffer.bytes.is_empty() {
        json.push_str(&format!(
            ",\"buffers\":[{{\"byteLength\":{}}}]",
            buffer.bytes.len()
        ));
    }
    json.push('}');

    // Both chunks are padded to four bytes: JSON with spaces, binary data with zeros.
    let mut json = json.into_bytes();
    while json.len() % 4 != 0 {
        json.push(b' ');
    }
    let mut bin = buffer.bytes;
    while bin.len() % 4 != 0 {
        bin.push(0);
    }

    let bin_chunk = if bin.is_empty() { 0 } else { 8 + bin.len() };
    let total = u32::try_from(12 + 8 + json.len() + bin_chunk).map_err(|_| GlbError::TooLarge)?;
    let mut out = Vec::with_capacity(total as usize);
    out.extend_from_slice(&GLB_MAGIC.to_le_bytes());
    out.extend_from_slice(&2u32.to_le_bytes());
    out.extend_from_slice(&total.to_le_bytes());
    out.extend_from_slice(&(json.len() as u32).to_le_bytes());
    out.extend_from_slice(&CHUNK_JSON.to_le_bytes());
    out.extend_from_slice(&json);
    if !bin.is_empty() {
        out.extend_from_slice(&(bin.len() as u32).to_le_bytes());
        out.extend_from_slice(&CHUNK_BIN.to_le_bytes());
        out.extend_from_slice(&bin);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::import;

    fn material(name: &str) -> GlbMaterial {
        GlbMaterial {
            name: name.to_owned(),
            base_color: [0.5, 0.25, 0.125, 1.0],
            roughness: 0.5,
            double_sided: true,
        }
    }

    /// A quad in the XY plane facing +Z, with the UV origin at its top left corner.
    fn quad() -> (Vec<Vec3>, Vec<Vec3>, Vec<Vec2>, Vec<u32>) {
        let positions = vec![
            Vec3::new(-1.0, 1.0, 0.25),
            Vec3::new(1.0, 1.0, 0.25),
            Vec3::new(1.0, -1.0, 0.25),
            Vec3::new(-1.0, -1.0, 0.25),
        ];
        let normals = vec![Vec3::Z; 4];
        let uvs = vec![
            Vec2::new(0.0, 0.0),
            Vec2::new(0.5, 0.0),
            Vec2::new(0.5, 1.0),
            Vec2::new(0.0, 1.0),
        ];
        (positions, normals, uvs, vec![0, 2, 1, 0, 3, 2])
    }

    fn import_bytes(name: &str, bytes: &[u8]) -> crate::scene::Scene {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/ap5-tests")
            // One folder per file: the tests run side by side and each removes its own.
            .join(format!("glb-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("test folder under target/");
        let path = dir.join(name);
        std::fs::write(&path, bytes).expect("write the test file");
        let scene = import::import_file(&path);
        let _ = std::fs::remove_file(&path);
        let _ = std::fs::remove_dir(&dir);
        scene.unwrap_or_else(|e| panic!("{name} does not import: {e}"))
    }

    #[test]
    fn the_file_has_the_glb_framing() {
        let (p, n, uv, i) = quad();
        let mesh = GlbMesh {
            name: "Quad",
            material: 0,
            positions: &p,
            normals: &n,
            uvs: &uv,
            indices: &i,
            more: &[],
        };
        let bytes = write_glb(&[mesh], &[material("M")]).expect("valid input");
        let word = |at: usize| u32::from_le_bytes(bytes[at..at + 4].try_into().expect("4 bytes"));
        assert_eq!(&bytes[..4], b"glTF");
        assert_eq!(word(4), 2);
        assert_eq!(word(8) as usize, bytes.len());
        let json_len = word(12) as usize;
        assert_eq!(&bytes[16..20], b"JSON");
        assert_eq!(json_len % 4, 0);
        let json = std::str::from_utf8(&bytes[20..20 + json_len]).expect("JSON is UTF-8");
        assert!(json.starts_with('{') && json.trim_end().ends_with('}'));
        let bin_at = 20 + json_len;
        let bin_len = word(bin_at) as usize;
        assert_eq!(&bytes[bin_at + 4..bin_at + 8], b"BIN\0");
        assert_eq!(bin_len % 4, 0);
        assert_eq!(bin_at + 8 + bin_len, bytes.len());
        // Indices, positions, normals, UVs.
        assert_eq!(bin_len, 6 * 4 + 4 * 12 + 4 * 12 + 4 * 8);
        assert!(json.contains("\"min\":[-1,-1,0.25]"), "{json}");
        assert!(json.contains("\"max\":[1,1,0.25]"), "{json}");
    }

    #[test]
    fn the_importer_reads_back_what_was_written() {
        let (p, n, uv, i) = quad();
        let shifted: Vec<Vec3> = p.iter().map(|v| *v + Vec3::new(5.0, 0.0, 0.0)).collect();
        let meshes = [
            GlbMesh {
                name: "SM_Head",
                material: 0,
                positions: &p,
                normals: &n,
                uvs: &uv,
                indices: &i,
                more: &[],
            },
            GlbMesh {
                name: "Hair \"Long\" \\ Back",
                material: 1,
                positions: &shifted,
                normals: &n,
                uvs: &uv,
                indices: &i,
                more: &[],
            },
        ];
        let bytes = write_glb(&meshes, &[material("M_Head"), material("M_Hair")]).expect("valid");
        let scene = import_bytes("roundtrip.glb", &bytes);

        assert_eq!(scene.meshes.len(), 2);
        assert_eq!(scene.meshes[0].name, "SM_Head");
        assert_eq!(
            scene.meshes[1].name, "Hair \"Long\" \\ Back",
            "names are escaped"
        );
        assert_eq!(scene.materials.len(), 2);
        assert_eq!(scene.materials[1].name, "M_Hair");
        assert_eq!(scene.meshes[1].sections[0].material.0, 1);

        for (mesh, source) in scene.meshes.iter().zip([&p, &shifted]) {
            // The importer welds corners: the quad comes back with its four vertices.
            assert_eq!(mesh.positions.len(), 4);
            assert_eq!(mesh.indices.len(), 6);
            for (k, index) in mesh.indices.iter().enumerate() {
                let original = i[k] as usize;
                let v = *index as usize;
                assert_eq!(mesh.positions[v], source[original]);
                assert_eq!(mesh.normals[v], Vec3::Z);
                assert_eq!(mesh.uvs[v], uv[original]);
            }
        }
        assert!(scene.has_uvs);
        // The bounds cover both quads.
        assert_eq!(scene.bounds.min, Vec3::new(-1.0, -1.0, 0.25));
        assert_eq!(scene.bounds.max, Vec3::new(6.0, 1.0, 0.25));
    }

    /// A mesh with two primitives comes back as one mesh with two material slots.
    #[test]
    fn further_primitives_become_material_slots() {
        let (p, n, uv, i) = quad();
        let mesh = GlbMesh {
            name: "Hair",
            material: 1,
            positions: &p,
            normals: &n,
            uvs: &uv,
            indices: &i[..3],
            more: &[GlbPart {
                material: 0,
                indices: &i[3..],
            }],
        };
        let materials = [material("M_A"), material("M_B")];
        let bytes = write_glb(&[mesh], &materials).expect("valid");
        let scene = import_bytes("two_slots.glb", &bytes);
        assert_eq!(scene.meshes.len(), 1);
        let sections = &scene.meshes[0].sections;
        assert_eq!(sections.len(), 2);
        assert_eq!((sections[0].material.0, sections[0].index_count), (1, 3));
        assert_eq!((sections[1].material.0, sections[1].index_count), (0, 3));
        assert_eq!(scene.meshes[0].indices.len(), 6);

        // Each part is checked like the first one.
        let broken = |part: GlbPart| {
            write_glb(
                &[GlbMesh {
                    more: &[part],
                    ..mesh
                }],
                &materials,
            )
        };
        assert_eq!(
            broken(GlbPart {
                material: 2,
                indices: &i[3..]
            }),
            Err(GlbError::Material("Hair".into(), 2, 2))
        );
        assert_eq!(
            broken(GlbPart {
                material: 0,
                indices: &[0, 1, 9]
            }),
            Err(GlbError::Indices("Hair".into()))
        );
        assert_eq!(
            broken(GlbPart {
                material: 0,
                indices: &[]
            }),
            Err(GlbError::Empty("Hair".into()))
        );
    }

    #[test]
    fn broken_input_is_an_error_not_a_broken_file() {
        let (p, n, uv, i) = quad();
        let base = GlbMesh {
            name: "Q",
            material: 0,
            positions: &p,
            normals: &n,
            uvs: &uv,
            indices: &i,
            more: &[],
        };
        let materials = [material("M")];
        assert_eq!(
            write_glb(
                &[GlbMesh {
                    normals: &n[..3],
                    ..base
                }],
                &materials
            ),
            Err(GlbError::AttributeLengths("Q".into(), 4, 3, 4))
        );
        assert_eq!(
            write_glb(
                &[GlbMesh {
                    indices: &[0, 1, 4],
                    ..base
                }],
                &materials
            ),
            Err(GlbError::Indices("Q".into()))
        );
        assert_eq!(
            write_glb(
                &[GlbMesh {
                    indices: &[0, 1],
                    ..base
                }],
                &materials
            ),
            Err(GlbError::Indices("Q".into()))
        );
        assert_eq!(
            write_glb(
                &[GlbMesh {
                    material: 1,
                    ..base
                }],
                &materials
            ),
            Err(GlbError::Material("Q".into(), 1, 1))
        );
        assert_eq!(
            write_glb(
                &[GlbMesh {
                    positions: &[],
                    normals: &[],
                    uvs: &[],
                    ..base
                }],
                &materials
            ),
            Err(GlbError::Empty("Q".into()))
        );
    }

    #[test]
    fn strings_and_numbers_are_valid_json() {
        assert_eq!(json_string("a\"b\\c\n\u{1}"), "\"a\\\"b\\\\c\\n\\u0001\"");
        assert_eq!(json_string("Müller"), "\"Müller\"");
        assert_eq!(json_number(1.0), "1");
        assert_eq!(json_number(-0.25), "-0.25");
        assert_eq!(json_number(f32::NAN), "0");
        assert_eq!(json_number(f32::INFINITY), "0");
        assert_eq!(json_numbers(&[0.5, 2.0]), "[0.5,2]");
    }
}
