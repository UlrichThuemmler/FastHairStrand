//! Writes the sample scene: a head with hair cards whose UVs lie on the cards of the sample
//! project (`fhs_render::hair::sample`).
//!
//! ```text
//! cargo run -p fhs-render --example make_head_hair -- [project.fhs.json] [--out <file.glb>]
//! cargo run -p fhs-render --example make_head_hair -- --two-ids
//! ```
//!
//! Without arguments: reads `samples/LongHair_A.fhs.json` and writes `samples/HeadHair.glb`.
//! With `--two-ids`: builds the second sample project from the first one
//! (`sample::two_id_project`: the fringe gets a material ID of its own) and writes
//! `samples/LongHair_TwoIDs.fhs.json` and its scene `samples/HeadHair_TwoIDs.glb`, whose
//! fringe has the UVs of the square UV space of that material ID.

use std::path::{Path, PathBuf};

use fhs_core::Project;
use fhs_render::hair::sample;

fn workspace_root() -> PathBuf {
    // crates/render -> the workspace.
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
    manifest
        .parent()
        .and_then(Path::parent)
        .unwrap_or(manifest)
        .to_path_buf()
}

fn run() -> Result<(), Box<dyn std::error::Error>> {
    let mut project_path = workspace_root().join("samples/LongHair_A.fhs.json");
    let mut out = workspace_root().join("samples/HeadHair.glb");
    let mut two_ids = false;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--two-ids" => two_ids = true,
            "--out" => out = PathBuf::from(args.next().ok_or("--out needs a file name")?),
            other if other.starts_with("--") => {
                return Err(format!("unknown option {other}").into())
            }
            other => project_path = PathBuf::from(other),
        }
    }

    let mut project = Project::load(&project_path)?;
    if two_ids {
        project = sample::two_id_project(&project)?;
        let samples = workspace_root().join("samples");
        let file = samples.join("LongHair_TwoIDs.fhs.json");
        // Like the first sample: the text of the program and a final newline.
        std::fs::write(&file, project.to_json_string() + "\n")?;
        println!("{}", file.display());
        out = samples.join(sample::TWO_IDS_MESH_FILE);
    }
    let islands = sample::CardIslands::from_project(&project)?;
    let meshes = sample::head_with_hair(&islands);
    let bytes = sample::head_with_hair_glb(&project)?;
    std::fs::write(&out, &bytes)?;

    println!("{} ({} bytes)", out.display(), bytes.len());
    for mesh in &meshes {
        println!(
            "  {:<16} {:>5} vertices {:>5} triangles",
            mesh.name,
            mesh.positions.len(),
            mesh.triangle_count()
        );
    }
    Ok(())
}

fn main() {
    if let Err(error) = run() {
        eprintln!("make_head_hair: {error}");
        std::process::exit(1);
    }
}
