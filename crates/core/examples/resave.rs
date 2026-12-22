//! Loads a project file and writes it back in the current format version:
//!
//! ```text
//! cargo run -p fhs-core --example resave -- <in.fhs.json> [out.fhs.json]
//! ```
//!
//! Without a second path the file is replaced. Used to bring the sample projects to a new
//! format version.

use fhs_core::Project;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let Some(input) = args.next() else {
        eprintln!("usage: resave <in.fhs.json> [out.fhs.json]");
        std::process::exit(2);
    };
    let output = args.next().unwrap_or_else(|| input.clone());
    let (project, info) = Project::load_with_info(&input)?;
    // The sample files end with a newline; `to_json_string` writes none.
    std::fs::write(&output, project.to_json_string() + "\n")?;
    println!(
        "{input} (version {:?}{}) -> {output} (version {})",
        info.file_version,
        if info.migrated { ", migrated" } else { "" },
        project.version
    );
    Ok(())
}
