//! Loading and saving the project file (`*.fhs.json`, `FILE-1`, `FILE-2`).
//!
//! Loading goes text → JSON value → migration → typed model. Migrating on the JSON value (as the
//! mockup's `migrate` does) lets old field names disappear cleanly instead of ending up in the
//! `extra` maps. Saving writes the same layout as the mockup (`JSON.stringify(state, null, 1)`):
//! one space of indentation and whole numbers without a decimal point, so a file that is only
//! loaded and saved again does not change.

use std::io;
use std::path::{Path, PathBuf};

use serde::Serialize;
use serde_json::ser::{Formatter, PrettyFormatter};
use serde_json::{Map, Value};

use crate::ids::IdAlloc;
use crate::model::{
    Project, DEFAULT_MATERIAL_NAME, FIRST_MATERIAL_ID, FORMAT_NAME, FORMAT_VERSION, MIN_CARD_SIZE,
};

/// Errors of loading and saving a project.
#[derive(Debug, thiserror::Error)]
pub enum ProjectError {
    #[error("the file is not valid JSON: {0}")]
    Json(#[source] serde_json::Error),
    #[error("not a FastHairStrand project (\"format\" is {0})")]
    WrongFormat(String),
    #[error("the project has neither a \"materials\" nor a \"cards\" list")]
    MissingCards,
    #[error("invalid project data: {0}")]
    Invalid(#[source] serde_json::Error),
    #[error("{}: {source}", path.display())]
    Io {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
}

/// What happened while loading.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct LoadInfo {
    /// `version` field of the file, if it had one.
    pub file_version: Option<u32>,
    /// Old fields were converted or missing ids were assigned.
    pub migrated: bool,
    /// The file comes from a newer version of the format. Unknown fields are kept, but they
    /// are not interpreted.
    pub newer_format: bool,
}

impl Project {
    /// Parses a project. Missing fields get default values, older files are migrated, unknown
    /// fields are kept.
    pub fn from_json_str(text: &str) -> Result<Self, ProjectError> {
        Self::from_json_str_with_info(text).map(|(p, _)| p)
    }

    pub fn from_json_str_with_info(text: &str) -> Result<(Self, LoadInfo), ProjectError> {
        // A UTF-8 byte order mark is common in files written on Windows.
        let text = text.strip_prefix('\u{feff}').unwrap_or(text);
        let value: Value = serde_json::from_str(text).map_err(ProjectError::Json)?;
        Self::from_json_value(value)
    }

    pub fn from_json_value(mut value: Value) -> Result<(Self, LoadInfo), ProjectError> {
        let root = match &value {
            Value::Object(map) => map,
            other => return Err(ProjectError::WrongFormat(kind_name(other).to_owned())),
        };
        match root.get("format") {
            Some(Value::String(s)) if s == FORMAT_NAME => {}
            Some(other) => return Err(ProjectError::WrongFormat(other.to_string())),
            None => return Err(ProjectError::WrongFormat("missing".to_owned())),
        }
        // Since version 5 the cards lie below `materials`; older files have them at the top.
        let has_list = |key: &str| matches!(root.get(key), Some(Value::Array(_)));
        if !has_list("materials") && !has_list("cards") {
            return Err(ProjectError::MissingCards);
        }
        let file_version = root
            .get("version")
            .and_then(Value::as_f64)
            .map(|v| v.max(0.0) as u32);

        let mut migrated = migrate_value(&mut value);
        let mut project: Project = serde_json::from_value(value).map_err(ProjectError::Invalid)?;
        migrated |= project.ensure_materials();
        migrated |= project.ensure_ids();
        migrated |= project.repair_card_sizes();
        let newer_format = project.version > FORMAT_VERSION;
        if project.version < FORMAT_VERSION {
            project.version = FORMAT_VERSION;
            migrated = true;
        }
        Ok((
            project,
            LoadInfo {
                file_version,
                migrated,
                newer_format,
            },
        ))
    }

    /// The project as JSON text in the layout of the mockup (no trailing newline).
    pub fn to_json_string(&self) -> String {
        let mut out = Vec::with_capacity(16 * 1024);
        let formatter = JsFormatter {
            inner: PrettyFormatter::with_indent(b" "),
        };
        let mut ser = serde_json::Serializer::with_formatter(&mut out, formatter);
        // Writing our own model into a Vec cannot fail: all map keys are strings and the
        // writer has no I/O errors.
        self.serialize(&mut ser)
            .expect("project model serialises to JSON");
        String::from_utf8(out).expect("serde_json writes UTF-8")
    }

    /// The project as a JSON value (for `get_state` of the MCP server).
    pub fn to_json_value(&self) -> Value {
        serde_json::to_value(self).expect("project model serialises to JSON")
    }

    pub fn load(path: impl AsRef<Path>) -> Result<Self, ProjectError> {
        Self::load_with_info(path).map(|(p, _)| p)
    }

    pub fn load_with_info(path: impl AsRef<Path>) -> Result<(Self, LoadInfo), ProjectError> {
        let path = path.as_ref();
        let text = std::fs::read_to_string(path).map_err(|source| ProjectError::Io {
            path: path.to_owned(),
            source,
        })?;
        Self::from_json_str_with_info(&text)
    }

    pub fn save(&self, path: impl AsRef<Path>) -> Result<(), ProjectError> {
        let path = path.as_ref();
        std::fs::write(path, self.to_json_string()).map_err(|source| ProjectError::Io {
            path: path.to_owned(),
            source,
        })
    }

    /// Cards with a width or length of zero or below get the minimum size: strand placement
    /// divides by the card size. Returns `true` if something was changed.
    pub fn repair_card_sizes(&mut self) -> bool {
        let mut changed = false;
        for card in self.cards_mut() {
            for v in [&mut card.w, &mut card.h] {
                if v.is_nan() || *v < MIN_CARD_SIZE {
                    *v = MIN_CARD_SIZE;
                    changed = true;
                }
            }
        }
        changed
    }

    /// Gives every entry a unique, non-empty id. Hand-written or generated files may lack
    /// ids or repeat them; selection, caches and the modifier randomness all rely on them.
    /// Returns `true` if something was changed.
    pub fn ensure_ids(&mut self) -> bool {
        let mut seen = std::collections::HashSet::new();
        let mut clashes = false;
        self.for_each_id(|id| clashes |= id.is_empty() || !seen.insert(id.to_owned()));
        if !clashes {
            return false;
        }
        let mut alloc = IdAlloc::for_project(self);
        let mut seen = std::collections::HashSet::new();
        let mut fix = |id: &mut String| {
            if id.is_empty() || !seen.insert(id.clone()) {
                *id = alloc.next_id();
                seen.insert(id.clone());
            }
        };
        for card in self.cards_mut() {
            fix(&mut card.id);
            for spline in &mut card.splines {
                fix(&mut spline.id);
            }
            for strand in card.all_strands_mut() {
                fix(&mut strand.id);
                for m in &mut strand.mods {
                    fix(&mut m.id);
                }
            }
        }
        true
    }
}

fn kind_name(v: &Value) -> &'static str {
    match v {
        Value::Null => "null",
        Value::Bool(_) => "a boolean",
        Value::Number(_) => "a number",
        Value::String(_) => "a string",
        Value::Array(_) => "a list",
        Value::Object(_) => "an object",
    }
}

/// Removes `null` members of objects. The mockup treats `null` like a missing field
/// (`x == null`), and the typed model fills missing fields with defaults.
fn strip_nulls(v: &mut Value) -> bool {
    let mut changed = false;
    match v {
        Value::Object(map) => {
            let before = map.len();
            map.retain(|_, x| !x.is_null());
            changed |= map.len() != before;
            for x in map.values_mut() {
                changed |= strip_nulls(x);
            }
        }
        Value::Array(list) => {
            for x in list {
                changed |= strip_nulls(x);
            }
        }
        _ => {}
    }
    changed
}

fn num(map: &Map<String, Value>, key: &str) -> Option<f64> {
    map.get(key).and_then(Value::as_f64)
}

/// Converts older mockup files in place (port of `migrate`). Returns `true` if it changed
/// anything. Missing fields are not touched here: the typed model supplies their defaults.
pub fn migrate_value(root: &mut Value) -> bool {
    let mut changed = strip_nulls(root);

    changed |= cards_into_materials(root);

    let Some(Value::Array(materials)) = root.get_mut("materials") else {
        return changed;
    };
    for material in materials {
        let Value::Object(material) = material else {
            continue;
        };
        // Orientation "auto" was dropped; everything that is not vertical is horizontal.
        if let Some(orient) = material.get("orient") {
            if orient != "v" && orient != "h" {
                material.insert("orient".to_owned(), Value::from("h"));
                changed = true;
            }
        }
        let Some(Value::Array(cards)) = material.get_mut("cards") else {
            continue;
        };
        for card in cards {
            let Value::Object(card) = card else { continue };
            if let Some(Value::Array(strands)) = card.get_mut("strands") {
                for s in strands {
                    changed |= migrate_strand(s);
                }
            }
            if let Some(Value::Array(splines)) = card.get_mut("splines") {
                for spline in splines {
                    if let Some(Value::Array(strands)) = spline.get_mut("strands") {
                        for s in strands {
                            changed |= migrate_strand(s);
                        }
                    }
                }
            }
        }
    }
    changed
}

/// Files up to version 4 have one UV space: `doc.ratio`, `doc.orient` and the list `cards`.
/// They become one material ID with all the cards (`MAT-8`); `doc.grid` stays where it is.
/// A file that already has `materials` is left alone, whatever else it contains.
fn cards_into_materials(root: &mut Value) -> bool {
    let Value::Object(root) = root else {
        return false;
    };
    if matches!(root.get("materials"), Some(Value::Array(_))) {
        return false;
    }
    let Some(cards) = root.remove("cards") else {
        return false;
    };
    let mut material = Map::new();
    material.insert("id".to_owned(), Value::from(FIRST_MATERIAL_ID));
    material.insert("name".to_owned(), Value::from(DEFAULT_MATERIAL_NAME));
    if let Some(Value::Object(doc)) = root.get_mut("doc") {
        for key in ["ratio", "orient"] {
            if let Some(value) = doc.remove(key) {
                material.insert(key.to_owned(), value);
            }
        }
    }
    material.insert("open".to_owned(), Value::from(true));
    material.insert("cards".to_owned(), cards);
    root.insert(
        "materials".to_owned(),
        Value::Array(vec![Value::Object(material)]),
    );
    true
}

/// Files before the root/tip zones stored absolute random lengths (`rootRand`, `tipRand`, in
/// card lengths). They become zone borders in percent of the strand length.
fn migrate_strand(strand: &mut Value) -> bool {
    let Value::Object(s) = strand else {
        return false;
    };
    if s.contains_key("tipStart") {
        return false;
    }
    let had_old = s.contains_key("tipRand") || s.contains_key("rootRand");
    let len = match num(s, "length") {
        Some(l) if l != 0.0 => l,
        _ => 1.0,
    };
    let tip_rand = num(s, "tipRand").unwrap_or(0.0);
    let root_rand = num(s, "rootRand").unwrap_or(0.0);
    s.remove("tipRand");
    s.remove("rootRand");
    if !had_old {
        // Neither the new nor the old fields: leave it to the model defaults.
        return false;
    }
    s.insert(
        "tipStart".to_owned(),
        Value::from((100.0 - tip_rand / len * 100.0).clamp(0.0, 100.0)),
    );
    s.insert(
        "rootEnd".to_owned(),
        Value::from((root_rand / len * 100.0).clamp(0.0, 100.0)),
    );
    true
}

/// Pretty printer that writes whole numbers like JavaScript does (`2`, not `2.0`).
struct JsFormatter<'a> {
    inner: PrettyFormatter<'a>,
}

impl Formatter for JsFormatter<'_> {
    fn write_f64<W: ?Sized + io::Write>(&mut self, writer: &mut W, value: f64) -> io::Result<()> {
        // 2^53: the largest range in which every whole f64 is an exact integer.
        if value.fract() == 0.0 && value.abs() < 9_007_199_254_740_992.0 {
            write!(writer, "{}", value as i64)
        } else {
            self.inner.write_f64(writer, value)
        }
    }

    fn begin_array<W: ?Sized + io::Write>(&mut self, writer: &mut W) -> io::Result<()> {
        self.inner.begin_array(writer)
    }

    fn end_array<W: ?Sized + io::Write>(&mut self, writer: &mut W) -> io::Result<()> {
        self.inner.end_array(writer)
    }

    fn begin_array_value<W: ?Sized + io::Write>(
        &mut self,
        writer: &mut W,
        first: bool,
    ) -> io::Result<()> {
        self.inner.begin_array_value(writer, first)
    }

    fn end_array_value<W: ?Sized + io::Write>(&mut self, writer: &mut W) -> io::Result<()> {
        self.inner.end_array_value(writer)
    }

    fn begin_object<W: ?Sized + io::Write>(&mut self, writer: &mut W) -> io::Result<()> {
        self.inner.begin_object(writer)
    }

    fn end_object<W: ?Sized + io::Write>(&mut self, writer: &mut W) -> io::Result<()> {
        self.inner.end_object(writer)
    }

    fn begin_object_key<W: ?Sized + io::Write>(
        &mut self,
        writer: &mut W,
        first: bool,
    ) -> io::Result<()> {
        self.inner.begin_object_key(writer, first)
    }

    fn begin_object_value<W: ?Sized + io::Write>(&mut self, writer: &mut W) -> io::Result<()> {
        self.inner.begin_object_value(writer)
    }

    fn end_object_value<W: ?Sized + io::Write>(&mut self, writer: &mut W) -> io::Result<()> {
        self.inner.end_object_value(writer)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{
        HairLook, MeshShading, ModifierKind, Orient, DEFAULT_MATERIAL_NAME, FIRST_MATERIAL_ID,
    };
    use serde_json::json;

    const SAMPLE: &str = include_str!("../../../samples/LongHair_A.fhs.json");

    #[test]
    fn sample_loads() {
        let (p, info) = Project::from_json_str_with_info(SAMPLE).unwrap();
        assert_eq!(
            info,
            LoadInfo {
                file_version: Some(5),
                migrated: false,
                newer_format: false
            }
        );
        // One material ID with all the cards, as the file had them before version 5.
        assert_eq!(p.materials.len(), 1);
        assert_eq!(p.first_material().id, FIRST_MATERIAL_ID);
        assert_eq!(p.first_material().name, DEFAULT_MATERIAL_NAME);
        assert!(p.scene.slots.is_empty());
        // The sample opens with its hair: the four hair meshes of `HeadHair.glb` are named.
        assert_eq!(p.scene.shading.len(), 4);
        assert_eq!(p.scene.shading_of("Hair_Fringe"), MeshShading::PbrHair);
        assert_eq!(p.scene.shading_of("SM_Head"), MeshShading::PbrDefault);
        assert_eq!(p.scene.hdri.as_deref(), Some(""));
        assert_eq!(p.scene.hair, HairLook::default());
        assert_eq!(p.materials[0].cards.len(), 6);
        assert_eq!(p.strand_count(), 9);
        assert_eq!(p.materials[0].cards[3].splines.len(), 1);
        assert_eq!(p.materials[0].cards[3].splines[0].pts.len(), 3);
        assert_eq!(p.materials[0].cards[0].strands[0].thick_pts.len(), 1);
        assert!(p.materials[0].cards[2].strands[0].lock);
        assert_eq!(p.materials[0].size(), [2.0, 1.0]);
        assert_eq!(p.bake.suffix.roottip, "_RT");
        assert!(
            matches!(&p.materials[0].cards[1].strands[0].mods[2].kind, ModifierKind::Bend(b) if b.angle == 8.0)
        );
    }

    #[test]
    fn sample_round_trip_is_lossless() {
        let p = Project::from_json_str(SAMPLE).unwrap();
        let out = p.to_json_string();
        // Same data …
        let a: Value = serde_json::from_str(SAMPLE).unwrap();
        let b: Value = serde_json::from_str(&out).unwrap();
        assert_eq!(a, b);
        // … and the same text, so a load/save cycle leaves no diff in version control.
        assert_eq!(out.trim_end(), SAMPLE.replace("\r\n", "\n").trim_end());
        // Loading the output again gives the same model.
        assert_eq!(Project::from_json_str(&out).unwrap(), p);
    }

    #[test]
    fn unknown_fields_are_kept_everywhere() {
        let src = json!({
            "format": "FastHairStrand", "version": 3, "future": {"a": 1},
            "doc": {"ratio": 1, "orient": "v", "grid": false, "guides": [0.5]},
            "cards": [{
                "id": "c", "name": "C", "tag": "x",
                "strands": [{"id": "s", "name": "S", "curl": 2.5,
                    "thickPts": [{"t": 0.5, "v": 1, "smooth": true}],
                    "mods": [{"id": "m", "type": "wave", "visible": true, "octaves": 3}]}],
                "splines": [{"id": "p", "name": "P", "closed": false,
                    "pts": [{"u": 0, "v": 0, "weight": 2}, {"u": 1, "v": 1}], "strands": []}]
            }],
            "scene": {"meshFile": "a.fbx", "scale": 100},
            "bake": {"res": 1024, "ch": {"albedo": false, "curvature": true}, "suffix": {"curvature": "_C"}, "dither": true}
        });
        let (p, _) = Project::from_json_value(src).unwrap();
        let out: Value = serde_json::from_str(&p.to_json_string()).unwrap();
        assert_eq!(out["future"], json!({"a": 1}));
        assert_eq!(out["doc"]["guides"], json!([0.5]));
        assert_eq!(out["doc"]["grid"], false);
        let cards = &out["materials"][0]["cards"];
        assert_eq!(cards[0]["tag"], "x");
        assert_eq!(cards[0]["strands"][0]["curl"], 2.5);
        assert_eq!(cards[0]["strands"][0]["thickPts"][0]["smooth"], true);
        assert_eq!(cards[0]["strands"][0]["mods"][0]["octaves"], 3);
        assert_eq!(cards[0]["splines"][0]["closed"], false);
        assert_eq!(cards[0]["splines"][0]["pts"][0]["weight"], 2);
        assert_eq!(out["scene"]["scale"], 100);
        assert_eq!(out["bake"]["ch"]["curvature"], true);
        assert_eq!(out["bake"]["suffix"]["curvature"], "_C");
        assert_eq!(out["bake"]["dither"], true);
        // Known fields next to them still work and missing ones have defaults.
        assert_eq!(p.materials[0].orient, Orient::Vertical);
        assert!(!p.bake.ch.albedo);
        assert!(p.bake.ch.alpha);
        assert_eq!(p.bake.ss, 2);
        assert_eq!(p.materials[0].cards[0].strands[0].count, 200);
        assert_eq!(p.materials[0].cards[0].w, 0.25);
    }

    /// Version 3 (the mockup, and this program before 2026-12-15) has only `meshFile` in
    /// `scene`: every mesh lies in PBR-Default, the hair shader has its defaults, and the
    /// environment is left to the program.
    #[test]
    fn version_3_files_load_with_the_scene_defaults() {
        let src = json!({
            "format": "FastHairStrand", "version": 3,
            "cards": [], "scene": {"meshFile": "Head.glb"}
        });
        let (p, info) = Project::from_json_value(src).unwrap();
        assert_eq!(info.file_version, Some(3));
        assert!(info.migrated && !info.newer_format);
        assert_eq!(p.version, FORMAT_VERSION);
        assert_eq!(p.scene.mesh_file, "Head.glb");
        assert_eq!(p.scene.hdri, None);
        assert!(p.scene.shading.is_empty());
        assert_eq!(p.scene.hair, HairLook::default());
        // Written back, the file states the defaults; the environment stays unsaid.
        let out: Value = serde_json::from_str(&p.to_json_string()).unwrap();
        assert_eq!(out["version"], json!(5));
        assert_eq!(
            out["scene"],
            json!({
                "meshFile": "Head.glb",
                "shading": {},
                "slots": {},
                "hair": {"scatter": 0.6, "specular": 0.5, "roughness": 0.3,
                         "tangent": 0, "backlit": 1, "unlit": false}
            })
        );
    }

    #[test]
    fn the_scene_of_version_4_survives_a_round_trip() {
        let src = json!({
            "format": "FastHairStrand", "version": 4, "cards": [],
            "scene": {
                "meshFile": "Head.glb", "hdri": "city.exr",
                "shading": {"Hair_Back": "pbr_hair", "SM_Head": "pbr_default",
                            "Lashes": "pbr_glass_of_a_later_version"},
                "hair": {"scatter": 0.2, "roughness": 0.15, "unlit": true, "later": 1},
                "camera": [1, 2, 3]
            }
        });
        let (p, info) = Project::from_json_value(src).unwrap();
        assert!(info.migrated, "version 4 has no material IDs yet");
        assert_eq!(p.scene.hdri.as_deref(), Some("city.exr"));
        // Only meshes outside PBR-Default are kept; an unknown group counts as default.
        assert_eq!(p.scene.shading.len(), 1);
        assert_eq!(p.scene.shading_of("Hair_Back"), MeshShading::PbrHair);
        assert_eq!(p.scene.shading_of("Lashes"), MeshShading::PbrDefault);
        assert_eq!(p.scene.hair.scatter, 0.2);
        assert_eq!(p.scene.hair.roughness, 0.15);
        assert_eq!(p.scene.hair.specular, 0.5, "missing values get the default");
        assert!(p.scene.hair.unlit);
        let again = Project::from_json_str(&p.to_json_string()).unwrap();
        assert_eq!(again, p);
        // Fields of a newer version stay in the file.
        assert_eq!(again.scene.extra["camera"], json!([1, 2, 3]));
        assert_eq!(again.scene.hair.extra["later"], json!(1));
    }

    /// `MAT-8`: a file of version 4 (one UV space) becomes one material ID with all its
    /// cards and the ratio and orientation the document had; the grid stays with the document.
    #[test]
    fn version_4_files_become_one_material_id() {
        const V4: &str = include_str!("../tests/data/LongHair_A.v4.fhs.json");
        let (old, info) = Project::from_json_str_with_info(V4).unwrap();
        assert_eq!(info.file_version, Some(4));
        assert!(info.migrated && !info.newer_format);
        assert_eq!(old.version, 5);
        // A pattern of that time stays as the user wrote it; the file names get the name of
        // the material ID all the same (`Bake::file_stem`).
        assert_eq!(old.bake.pattern, "T_{project}{suffix}");
        assert!(old.materials[0].bake);
        // The sample of this version is that very file, loaded and saved by the program,
        // with the name pattern of new projects.
        let mut old = old;
        old.bake.pattern = crate::model::Bake::default().pattern;
        assert_eq!(old, Project::from_json_str(SAMPLE).unwrap());
        assert_eq!(
            old.to_json_string().trim_end(),
            SAMPLE.replace("\r\n", "\n").trim_end()
        );

        let src = json!({
            "format": "FastHairStrand", "version": 4,
            "doc": {"ratio": 4, "orient": "v", "grid": false},
            "cards": [{"id": "n1", "name": "A"}, {"id": "n2", "name": "B"}],
            "scene": {"meshFile": "Head.glb", "shading": {"Hair": "pbr_hair"}}
        });
        let (p, _) = Project::from_json_value(src).unwrap();
        assert_eq!(p.materials.len(), 1);
        let m = p.first_material();
        assert_eq!((m.id.as_str(), m.name.as_str()), ("m1", "ID_01"));
        assert_eq!((m.ratio, m.orient, m.open), (4.0, Orient::Vertical, true));
        assert_eq!(m.size(), [1.0, 4.0]);
        assert_eq!(m.cards.len(), 2);
        assert!(!p.doc.grid);
        assert!(p.scene.slots.is_empty());
        let out: Value = serde_json::from_str(&p.to_json_string()).unwrap();
        // The interpolation is new in the file: an older one gets the default (`DOC-6`).
        assert_eq!(
            out["doc"],
            json!({"grid": false, "adaptive": true, "steps": 24})
        );
        assert!(out.get("cards").is_none());
        assert_eq!(out["materials"][0]["cards"][1]["name"], "B");
        // A file without ratio and orientation gets the defaults the document had.
        let (p, _) = Project::from_json_str_with_info(
            r#"{"format":"FastHairStrand","version":3,"cards":[]}"#,
        )
        .unwrap();
        assert_eq!(p.first_material().size(), [2.0, 1.0]);
    }

    /// Version 5: several material IDs with their own layout, and the slots that show them.
    #[test]
    fn material_ids_and_slots_survive_a_round_trip() {
        let src = json!({
            "format": "FastHairStrand", "version": 5,
            "doc": {"grid": true},
            "materials": [
                {"id": "m1", "name": "Long", "ratio": 2, "orient": "h", "open": false,
                 "cards": [{"id": "n1", "name": "A"}], "later": 1},
                {"id": "m2", "name": "Fringe", "ratio": 1, "orient": "auto",
                 "cards": [{"id": "n2", "name": "B", "strands": [{"id": "n3", "tipRand": 0.5}]}]}
            ],
            "scene": {"meshFile": "Head.glb",
                      "slots": {"Hair": {"M_Long": "m1", "M_Fringe": "m2"}}}
        });
        let (p, info) = Project::from_json_value(src).unwrap();
        assert_eq!(info.file_version, Some(5));
        assert!(
            info.migrated,
            "\"auto\" and tipRand are converted in every material ID"
        );
        assert_eq!(p.materials.len(), 2);
        assert!(!p.materials[0].open);
        assert_eq!(p.materials[1].orient, Orient::Horizontal);
        assert_eq!(p.materials[1].size(), [1.0, 1.0]);
        assert_eq!(p.strand("n3").unwrap().tip_start, 50.0);
        assert_eq!(p.assigned_material("Hair", "M_Fringe"), Some(1));
        assert_eq!(p.assigned_material("Hair", "M_Other"), None);
        assert_eq!(p.card_count(), 2);
        let again = Project::from_json_str(&p.to_json_string()).unwrap();
        assert_eq!(again, p);
        assert_eq!(again.materials[0].extra["later"], json!(1));
        let out: Value = serde_json::from_str(&p.to_json_string()).unwrap();
        assert_eq!(out["scene"]["slots"]["Hair"]["M_Long"], "m1");
        assert_eq!(out["materials"][1]["name"], "Fringe");
    }

    /// A project always has a material ID, and they have ids of their own.
    #[test]
    fn missing_material_ids_are_repaired() {
        let (p, info) = Project::from_json_str_with_info(
            r#"{"format":"FastHairStrand","version":5,"materials":[]}"#,
        )
        .unwrap();
        assert!(info.migrated);
        assert_eq!(p.materials.len(), 1);
        let (p, _) = Project::from_json_str_with_info(
            r#"{"format":"FastHairStrand","version":5,
                "materials":[{"name":"A","cards":[{"id":"n1"}]},{"id":"m1","cards":[{"id":"n1"}]}]}"#,
        )
        .unwrap();
        let ids: Vec<&str> = p.materials.iter().map(|m| m.id.as_str()).collect();
        assert_eq!(ids.len(), 2);
        assert!(ids[0] != ids[1] && ids.iter().all(|id| !id.is_empty()));
        assert_eq!(p.materials[1].name, "ID_02");
        // Card ids are unique across material IDs.
        assert_ne!(p.materials[0].cards[0].id, p.materials[1].cards[0].id);
    }

    #[test]
    fn old_files_are_migrated() {
        let src = json!({
            "format": "FastHairStrand", "version": 1,
            "doc": {"ratio": 2, "orient": "auto"},
            "cards": [{
                "id": "c1", "name": "Old", "cx": 0.5, "cy": 0.5, "w": 0.25, "h": 1.5,
                "strands": [
                    {"id": "s1", "name": "A", "length": 0.5, "tipRand": 0.1, "rootRand": 0.05,
                     "mods": [{"id": "m1", "type": "wave", "amp": 0.1, "freq": 2}, {"id": "m2", "type": "bend"}]},
                    {"id": "s2", "name": "B", "tipRand": 3, "lock": null},
                    {"id": "s3", "name": "C"}
                ]
            }]
        });
        let (p, info) = Project::from_json_value(src).unwrap();
        assert!(info.migrated);
        assert_eq!(info.file_version, Some(1));
        assert_eq!(p.version, FORMAT_VERSION);
        assert_eq!(p.materials[0].orient, Orient::Horizontal);
        let c = &p.materials[0].cards[0];
        assert!(c.splines.is_empty());
        let a = &c.strands[0];
        assert!((a.tip_start - 80.0).abs() < 1e-9);
        assert!((a.root_end - 10.0).abs() < 1e-9);
        assert!(!a.extra.contains_key("tipRand") && !a.extra.contains_key("rootRand"));
        assert_eq!(
            (a.rot, a.amp_k, a.root_bias, a.tip_bias, a.lock),
            (0.0, 1.0, 1.0, 1.0, false)
        );
        assert!(a.thick_pts.is_empty());
        let ModifierKind::Wave(w) = &a.mods[0].kind else {
            panic!()
        };
        assert_eq!(
            (
                w.amp,
                w.freq,
                w.phase,
                w.phase_rand,
                w.amp_rand,
                w.pos,
                w.range
            ),
            (0.1, 2.0, 0.0, 1.0, 0.5, 0.5, 2.0)
        );
        let ModifierKind::Bend(b) = &a.mods[1].kind else {
            panic!()
        };
        assert_eq!((b.angle, b.start, b.rand), (10.0, 0.0, 0.0));
        // Random length longer than the strand is clamped; null counts as missing.
        assert_eq!(c.strands[1].tip_start, 0.0);
        assert_eq!(c.strands[1].root_end, 0.0);
        assert!(!c.strands[1].lock);
        // Neither old nor new zone fields: defaults of a new strand.
        assert_eq!((c.strands[2].root_end, c.strands[2].tip_start), (0.0, 95.0));
    }

    #[test]
    fn broken_files_give_errors() {
        assert!(matches!(
            Project::from_json_str("{ not json"),
            Err(ProjectError::Json(_))
        ));
        assert!(matches!(
            Project::from_json_str("[]"),
            Err(ProjectError::WrongFormat(_))
        ));
        assert!(matches!(
            Project::from_json_str(r#"{"format":"Other","cards":[]}"#),
            Err(ProjectError::WrongFormat(_))
        ));
        assert!(matches!(
            Project::from_json_str(r#"{"format":"FastHairStrand"}"#),
            Err(ProjectError::MissingCards)
        ));
        assert!(matches!(
            Project::from_json_str(r#"{"format":"FastHairStrand","cards":[{"w":"wide"}]}"#),
            Err(ProjectError::Invalid(_))
        ));
        assert!(matches!(
            Project::from_json_str(
                r#"{"format":"FastHairStrand","cards":[],"bake":{"fmt":"bmp"}}"#
            ),
            Err(ProjectError::Invalid(_))
        ));
    }

    #[test]
    fn missing_and_duplicate_ids_are_repaired() {
        let src = json!({"format": "FastHairStrand", "cards": [
            {"id": "n1", "strands": [{"id": "n1"}, {"mods": [{"type": "clump"}, {"type": "clump"}]}]},
            {"id": "n1"}
        ]});
        let (p, info) = Project::from_json_value(src).unwrap();
        assert!(info.migrated);
        let mut ids = Vec::new();
        p.for_each_id(|id| ids.push(id.to_owned()));
        assert!(ids.iter().all(|i| !i.is_empty()));
        let unique: std::collections::HashSet<_> = ids.iter().collect();
        assert_eq!(unique.len(), ids.len());
        assert_eq!(p.materials[0].cards[0].id, "n1");
    }

    #[test]
    fn newer_versions_load_and_keep_their_version() {
        let (p, info) = Project::from_json_str_with_info(
            r#"{"format":"FastHairStrand","version":7,"cards":[]}"#,
        )
        .unwrap();
        assert!(info.newer_format);
        assert_eq!(p.version, 7);
    }

    #[test]
    fn numbers_are_written_like_javascript() {
        let mut p = Project::new_empty();
        p.materials[0].ratio = 4.0;
        p.scene.mesh_file = "Kopf \"A\".fbx".into();
        let text = p.to_json_string();
        assert!(text.contains("\"ratio\": 4,"), "{text}");
        assert!(text.starts_with("{\n \"format\": \"FastHairStrand\",\n \"version\": 5,"));
        assert!(text.contains(r#""meshFile": "Kopf \"A\".fbx""#));
    }
}
