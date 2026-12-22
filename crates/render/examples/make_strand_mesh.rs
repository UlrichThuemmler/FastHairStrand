//! Writes the scene of a strand sample: a head with hair cards in a basic shape, whose UVs
//! lie on the cards of the project (`fhs_render::hair::forms`).
//!
//! ```text
//! cargo run -p fhs-render --example make_strand_mesh -- <project.fhs.json>=<form>[+<form>] [...]
//! cargo run -p fhs-render --example make_strand_mesh -- --forms
//! ```
//!
//! Every argument names a project and the form of its hair; the scene is written next to the
//! project, as `<name>.glb` for `<name>.fhs.json`. A project with several material IDs can
//! name one form per ID (`hairline+slick`): each form then takes the cards of its ID.
//! `tools/build_strand_samples.py` calls this for the samples in `samples/strands`.
//! `--forms` lists the forms.
//!
//! The project is only read. Which of its meshes are hair (the ones whose names begin with
//! `Hair_`) is said in the project, with the tools `mesh_import` and `mesh_shading_set`.

use std::path::{Path, PathBuf};

use fhs_core::Project;
use fhs_render::hair::forms::{self, Form};

/// `<name>.glb` next to `<name>.fhs.json`.
fn scene_path(project: &Path) -> Result<PathBuf, String> {
    let file = project
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| format!("{} is no file", project.display()))?;
    let stem = file
        .strip_suffix(".fhs.json")
        .ok_or_else(|| format!("{file} is no project file (*.fhs.json)"))?;
    Ok(project.with_file_name(format!("{stem}.glb")))
}

fn run() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let names: Vec<&str> = Form::ALL.iter().map(|form| form.name()).collect();
    if args.is_empty() || args.iter().any(|arg| arg == "--forms") {
        println!("forms: {}", names.join(", "));
        return Ok(());
    }
    for arg in &args {
        let (project_path, given) = arg
            .rsplit_once('=')
            .ok_or_else(|| format!("{arg}: expected <project.fhs.json>=<form>"))?;
        let forms = given
            .split('+')
            .map(|form| {
                Form::parse(form)
                    .ok_or_else(|| format!("unknown form {form} (known: {})", names.join(", ")))
            })
            .collect::<Result<Vec<Form>, String>>()?;
        let project_path = Path::new(project_path);
        let out = scene_path(project_path)?;
        let project = Project::load(project_path)?;
        let meshes = forms::scene(&project, &forms)?;
        let bytes = forms::scene_glb(&project, &forms)?;
        std::fs::write(&out, &bytes)?;
        let triangles: usize = meshes.iter().map(|mesh| mesh.triangle_count()).sum();
        println!(
            "{} ({}, {} bytes, {} triangles; hair: {})",
            out.display(),
            given,
            bytes.len(),
            triangles,
            forms::hair_mesh_names(&meshes).join(" ")
        );
    }
    Ok(())
}

fn main() {
    if let Err(error) = run() {
        eprintln!("make_strand_mesh: {error}");
        std::process::exit(1);
    }
}
