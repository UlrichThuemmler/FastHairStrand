//! File round trips and the whole path from a project file to vertex data. These live in an
//! integration test because only those get a scratch directory inside the target folder
//! (`CARGO_TARGET_TMPDIR`); nothing is written outside the project.

use std::path::{Path, PathBuf};

use fhs_core::commands::Command;
use fhs_core::ribbon::FLOATS_PER_VERTEX;
use fhs_core::scene::DrawStats;
use fhs_core::{
    Editor, GeometryCache, NodeKind, PresetLibrary, Project, ProjectError, Quality, MIN_CARD_SIZE,
};

fn sample_path() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../samples/LongHair_A.fhs.json")
}

fn scratch(name: &str) -> PathBuf {
    Path::new(env!("CARGO_TARGET_TMPDIR")).join(name)
}

#[test]
fn sample_loads_from_disk_and_saves_identically() {
    let project = Project::load(sample_path()).unwrap();
    let out = scratch("fhs-core-round-trip.fhs.json");
    project.save(&out).unwrap();
    assert_eq!(Project::load(&out).unwrap(), project);

    let original = std::fs::read_to_string(sample_path())
        .unwrap()
        .replace("\r\n", "\n");
    let written = std::fs::read_to_string(&out).unwrap();
    assert_eq!(written.trim_end(), original.trim_end());
    std::fs::remove_file(&out).unwrap();
}

#[test]
fn missing_file_is_an_error() {
    assert!(matches!(
        Project::load(scratch("does-not-exist.fhs.json")),
        Err(ProjectError::Io { .. })
    ));
}

#[test]
fn file_with_a_byte_order_mark_and_a_zero_sized_card_loads() {
    let path = scratch("fhs-core-bom.fhs.json");
    let text = "\u{feff}{\"format\":\"FastHairStrand\",\"version\":3,\"cards\":[{\"id\":\"c\",\"w\":0,\"h\":-2}]}";
    std::fs::write(&path, text).unwrap();
    let (project, info) = Project::load_with_info(&path).unwrap();
    assert!(info.migrated);
    assert_eq!(
        (
            project.materials[0].cards[0].w,
            project.materials[0].cards[0].h
        ),
        (MIN_CARD_SIZE, MIN_CARD_SIZE)
    );
    std::fs::remove_file(&path).unwrap();
}

#[test]
fn preset_library_file() {
    let path = scratch("fhs-core-presets.json");
    let _ = std::fs::remove_file(&path);
    let _ = std::fs::remove_file(PresetLibrary::overrides_path(&path));
    // No file yet: the built-in presets.
    let mut lib = PresetLibrary::load_or_default(&path).unwrap();
    assert_eq!(lib, PresetLibrary::defaults());

    let project = Project::load(sample_path()).unwrap();
    lib.add_strand("", project.strand("n8").unwrap());
    lib.add_color("Highlights", project.strand("n5").unwrap());
    lib.save(&path).unwrap();
    let back = PresetLibrary::load_or_default(&path).unwrap();
    assert_eq!(back, lib);
    assert_eq!(back.strands.last().unwrap().name, "Clumps");
    assert_eq!(back.strands.last().unwrap().v.mods.len(), 3);
    assert_eq!(
        back.colors.last().unwrap().v.col_tip.as_deref(),
        Some("#e2c08c")
    );

    // Only presets of the user so far: there is no overrides file.
    let overrides = PresetLibrary::overrides_path(&path);
    assert_eq!(
        overrides.file_name().unwrap(),
        "fhs-core-presets-overrides.json"
    );
    assert!(!overrides.exists());
    let own = std::fs::read_to_string(&path).unwrap();
    assert!(own.contains("Highlights") && !own.contains("Brown"));

    // A built-in preset is changed and one is deleted: that goes to the overrides file.
    lib.update_color(3, project.strand("n5").unwrap());
    lib.remove_strand(0);
    lib.save(&path).unwrap();
    assert!(overrides.exists());
    assert_eq!(std::fs::read_to_string(&path).unwrap(), own);
    let back = PresetLibrary::load_or_default(&path).unwrap();
    assert_eq!(back, lib);
    assert_eq!(back.colors[3].name, "Red");
    assert_eq!(back.colors[3].v.col_tip.as_deref(), Some("#e2c08c"));
    assert_eq!(back.strands.len(), 3);

    // A broken overrides file does not hide the presets of the user.
    std::fs::write(&overrides, "not json").unwrap();
    assert!(matches!(
        PresetLibrary::load_or_default(&path),
        Err(ProjectError::Json(_))
    ));
    let (lenient, errors) = PresetLibrary::load_lenient(&path);
    assert_eq!(errors.len(), 1);
    assert_eq!(lenient.colors.last().unwrap().name, "Highlights");
    assert_eq!(lenient.colors[3], PresetLibrary::defaults().colors[3]);

    // Deleting the overrides file brings the originals back; the user's presets stay.
    std::fs::remove_file(&overrides).unwrap();
    let reset = PresetLibrary::load_or_default(&path).unwrap();
    let defaults = PresetLibrary::defaults();
    assert_eq!(reset.colors[..defaults.colors.len()], defaults.colors[..]);
    assert_eq!(reset.strands[..3], defaults.strands[..]);
    assert_eq!(reset.colors.last().unwrap().name, "Highlights");
    assert_eq!(reset.strands.last().unwrap().name, "Clumps");
    let (lenient, errors) = PresetLibrary::load_lenient(&path);
    assert!(errors.is_empty());
    assert_eq!(lenient, reset);

    // A file of the old layout (everything in one list) is read as it is and only
    // rewritten when a preset is stored.
    let old = r##"{"colors":[
        {"name":"Brown","v":{"colRoot":"#2b1a10","colTip":"#b08352"}},
        {"name":"Red","v":{"colRoot":"#4a140a","colTip":"#00ff00"}},
        {"name":"Pony","v":{"colRoot":"#1b1512","colTip":"#594430","spec":0.6}}
    ],"strands":[]}"##;
    std::fs::write(&path, old).unwrap();
    let mut lib = PresetLibrary::load_or_default(&path).unwrap();
    assert_eq!(std::fs::read_to_string(&path).unwrap(), old);
    assert!(!overrides.exists());
    let names: Vec<&str> = lib.colors.iter().map(|p| p.name.as_str()).collect();
    // The pigment presets came with a later version than such a file: it does not list
    // them, and they are there all the same.
    assert_eq!(
        names,
        [
            "Brown",
            "Red",
            "Platinum",
            "Golden Blonde",
            "Light Brown",
            "Medium Brown",
            "Dark Brown",
            "Jet Black",
            "Auburn",
            "Copper",
            "Pony"
        ]
    );
    assert_eq!(lib.colors[1].v.col_tip.as_deref(), Some("#00ff00"));
    assert!(lib.strands.is_empty());
    lib.add_color("Second", project.strand("n5").unwrap());
    lib.save(&path).unwrap();
    assert_eq!(PresetLibrary::load_or_default(&path).unwrap(), lib);
    let own = std::fs::read_to_string(&path).unwrap();
    assert!(own.contains("Pony") && own.contains("Second") && !own.contains("Red"));
    let changes = std::fs::read_to_string(&overrides).unwrap();
    assert!(changes.contains("#00ff00") && !changes.contains("Pony"));

    std::fs::write(&path, "not json").unwrap();
    assert!(matches!(
        PresetLibrary::load_or_default(&path),
        Err(ProjectError::Json(_))
    ));
    let (lenient, errors) = PresetLibrary::load_lenient(&path);
    assert_eq!(errors.len(), 1);
    assert_eq!(lenient.colors[1].v.col_tip.as_deref(), Some("#00ff00"));
    std::fs::remove_file(&path).unwrap();
    std::fs::remove_file(&overrides).unwrap();
}

/// Load → edit through commands → draw list → vertex data → save → load: what the GUI, the
/// headless mode and the MCP server do with this crate.
#[test]
fn edit_session_from_file_to_vertex_data() {
    let mut editor = Editor::new(Project::load(sample_path()).unwrap());
    let mut cache = GeometryCache::new();

    let list = cache.draw_list(editor.project(), 0, Quality::Render);
    assert_eq!(list.len(), 9);
    let before = DrawStats::of(&list);
    // Render quality = all splines: 260 + 36 + 190 + 22 + 80 + 170 + 40 + 70 + 22.
    assert_eq!(before.splines, 890);
    for draw in &list {
        assert_eq!(
            draw.mesh.vertices.len(),
            draw.mesh.vertex_count() * FLOATS_PER_VERTEX
        );
        assert!(draw.mesh.vertices.iter().all(|v| v.is_finite()));
        // Every vertex lies in or near its card once mapped into the document.
        let clip = draw.clip.aabb();
        for i in 0..draw.mesh.vertex_count() {
            let v = draw.mesh.vertex(i);
            let p = draw
                .local_to_doc
                .apply([f64::from(v.position[0]), f64::from(v.position[1])]);
            assert!(
                p[0] > clip.x0 - 0.3
                    && p[0] < clip.x1 + 0.3
                    && p[1] > clip.y0 - 0.3
                    && p[1] < clip.y1 + 0.3
            );
        }
    }

    // A colour change and a move reuse the meshes; a shape change rebuilds one strand.
    editor
        .apply(&Command::strand_set(&["n2"], "colTip", "#ffffff"))
        .unwrap();
    editor
        .apply(&Command::card_set(&["n1"], "cx", 0.8))
        .unwrap();
    cache.draw_list(editor.project(), 0, Quality::Render);
    assert_eq!(cache.last_rebuilt(), 0);
    editor
        .apply(&Command::modifier_set(&["n3"], "strength", 0.9))
        .unwrap();
    editor
        .apply(&Command::delete(NodeKind::Strand, &["n30"]))
        .unwrap();
    let list = cache.draw_list(editor.project(), 0, Quality::Render);
    assert_eq!((cache.last_rebuilt(), list.len()), (1, 8));

    // Undo brings the old picture back without generating anything new for the deleted
    // strand's neighbours.
    assert!(editor.undo() && editor.undo());
    let list = cache.draw_list(editor.project(), 0, Quality::Render);
    assert_eq!(DrawStats::of(&list), before);

    let out = scratch("fhs-core-session.fhs.json");
    editor.project().save(&out).unwrap();
    assert_eq!(Project::load(&out).unwrap(), *editor.project());
    std::fs::remove_file(&out).unwrap();
}
