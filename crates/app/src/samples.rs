//! The sample projects of the folder `samples` (File → Select Sample, spec `FILE-5`).
//!
//! The contract with whoever fills the folder:
//!
//! - A sample is every file `*.fhs.json` directly in `samples` and in its direct subfolders
//!   (`samples/strands/`). Order: first the files of `samples` itself, then the subfolders by
//!   name, the files of each by file name.
//! - Its picture lies beside it under the same name with `.thumb.png` instead of `.fhs.json`
//!   (square, 256 × 256). A sample without a picture is still a sample.
//! - Its mesh is what its project names in `scene.meshFile`, relative to the project file;
//!   a sample that names none is shown without a mesh.
//!
//! Nothing here knows single samples by name: the folder may hold 8 or 30.

use std::path::{Path, PathBuf};

/// Name of the folder, next to the program.
pub const FOLDER: &str = "samples";

/// What a project file of a sample ends with.
pub const PROJECT_SUFFIX: &str = ".fhs.json";

/// What its picture ends with instead.
pub const THUMB_SUFFIX: &str = ".thumb.png";

/// Longest side a picture is kept in; larger files are scaled down when they are read.
pub const THUMB_SIZE: u32 = 256;

/// A sample project of the folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sample {
    /// The project file.
    pub project: PathBuf,
    /// Where its picture would lie; the file may be missing.
    pub thumb: PathBuf,
    /// Name for the tile: the file name made readable ([`title`]).
    pub title: String,
    /// The file as the tooltip names it: relative to the folder `samples`.
    pub file: String,
}

/// The folder `samples`: next to the exe (installed program), up to four folders above it
/// (`target/debug` in the source tree), or in the working directory.
pub fn folder() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok();
    let from_exe = exe
        .as_deref()
        .into_iter()
        .flat_map(|exe| exe.ancestors().skip(1).take(4))
        .map(Path::to_path_buf);
    let cwd = std::env::current_dir().ok();
    from_exe
        .chain(cwd)
        .map(|dir| dir.join(FOLDER))
        .find(|path| path.is_dir())
}

/// `true` for a file name that ends in `.fhs.json`, whatever the case.
fn is_project_name(name: &str) -> bool {
    name.len() > PROJECT_SUFFIX.len()
        && name
            .get(name.len() - PROJECT_SUFFIX.len()..)
            .is_some_and(|end| end.eq_ignore_ascii_case(PROJECT_SUFFIX))
}

/// The file name without `.fhs.json`.
fn stem(name: &str) -> &str {
    if is_project_name(name) {
        &name[..name.len() - PROJECT_SUFFIX.len()]
    } else {
        name
    }
}

/// The name a tile shows: the file name without `.fhs.json`, underscores as spaces. A file
/// in a subfolder that starts with the name of that folder loses this prefix, because all
/// its neighbours carry it too: `strands/Strands_Curly_Copper.fhs.json` is "Curly Copper".
pub fn title(file_name: &str, subfolder: Option<&str>) -> String {
    let mut name = stem(file_name);
    if let Some(folder) = subfolder {
        let prefixed = name.len() > folder.len() + 1
            && name
                .get(..folder.len())
                .is_some_and(|start| start.eq_ignore_ascii_case(folder))
            && name[folder.len()..].starts_with(['_', '-', ' ']);
        if prefixed {
            name = &name[folder.len() + 1..];
        }
    }
    let readable = name.replace('_', " ");
    let readable = readable.trim();
    if readable.is_empty() {
        stem(file_name).to_owned()
    } else {
        readable.to_owned()
    }
}

/// Where the picture of a project file lies.
pub fn thumb_path(project: &Path) -> PathBuf {
    let name = project
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    project.with_file_name(format!("{}{THUMB_SUFFIX}", stem(&name)))
}

/// The entries of a folder as (name, path, is a folder), sorted by name without regard to
/// case. An unreadable folder has none.
fn entries(dir: &Path) -> Vec<(String, PathBuf, bool)> {
    let mut list: Vec<(String, PathBuf, bool)> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().into_owned();
            let is_dir = path.is_dir();
            (name, path, is_dir)
        })
        .collect();
    list.sort_by(|a, b| {
        a.0.to_lowercase()
            .cmp(&b.0.to_lowercase())
            .then_with(|| a.0.cmp(&b.0))
    });
    list
}

/// The samples of the folder `dir` in the order of the contract: its own project files, then
/// those of its direct subfolders.
pub fn list(dir: &Path) -> Vec<Sample> {
    let top = entries(dir);
    let mut samples = Vec::new();
    let mut add = |name: &str, path: &Path, subfolder: Option<&str>| {
        if !is_project_name(name) || !path.is_file() {
            return;
        }
        samples.push(Sample {
            project: path.to_owned(),
            thumb: thumb_path(path),
            title: title(name, subfolder),
            file: match subfolder {
                Some(folder) => format!("{folder}{}{name}", std::path::MAIN_SEPARATOR),
                None => name.to_owned(),
            },
        });
    };
    for (name, path, is_dir) in &top {
        if !is_dir {
            add(name, path, None);
        }
    }
    for (folder, path, is_dir) in &top {
        if *is_dir {
            for (name, file, inner_dir) in entries(path) {
                if !inner_dir {
                    add(&name, &file, Some(folder));
                }
            }
        }
    }
    samples
}

/// Reads the picture of a sample as RGBA pixels with its size. `None` if the file is
/// missing or is no picture; a larger picture is scaled down to [`THUMB_SIZE`].
pub fn read_thumb(path: &Path) -> Option<(Vec<u8>, [usize; 2])> {
    let image = image::open(path).ok()?;
    let image = if image.width() > THUMB_SIZE || image.height() > THUMB_SIZE {
        image.thumbnail(THUMB_SIZE, THUMB_SIZE)
    } else {
        image
    };
    let rgba = image.to_rgba8();
    let size = [rgba.width() as usize, rgba.height() as usize];
    (size[0] > 0 && size[1] > 0).then(|| (rgba.into_raw(), size))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A fresh folder for a test, inside the build output of the project.
    fn scratch(name: &str) -> PathBuf {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/test-tmp")
            .join(name);
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("scratch folder");
        dir
    }

    fn touch(path: &Path) {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).expect("folder");
        }
        std::fs::write(path, "{}").expect("file");
    }

    #[test]
    fn titles_are_the_file_names_made_readable() {
        assert_eq!(title("LongHair_A.fhs.json", None), "LongHair A");
        assert_eq!(title("LongHair_TwoIDs.FHS.JSON", None), "LongHair TwoIDs");
        // In its folder the prefix all neighbours share goes.
        assert_eq!(
            title("Strands_Curly_Copper.fhs.json", Some("strands")),
            "Curly Copper"
        );
        assert_eq!(title("Strands_Wet.fhs.json", Some("Strands")), "Wet");
        // Only a whole prefix, and never the whole name.
        assert_eq!(
            title("Strandsome_Thing.fhs.json", Some("strands")),
            "Strandsome Thing"
        );
        assert_eq!(title("Strands.fhs.json", Some("strands")), "Strands");
        assert_eq!(title("Strands_.fhs.json", Some("strands")), "Strands");
        assert_eq!(
            title("Übergang_Hell.fhs.json", Some("strands")),
            "Übergang Hell"
        );
        assert_eq!(title("___.fhs.json", None), "___");
    }

    #[test]
    fn the_picture_lies_beside_the_project() {
        assert_eq!(
            thumb_path(Path::new("samples/strands/Strands_Curly_Copper.fhs.json")),
            Path::new("samples/strands/Strands_Curly_Copper.thumb.png")
        );
        assert_eq!(
            thumb_path(Path::new("LongHair_A.fhs.json")),
            Path::new("LongHair_A.thumb.png")
        );
    }

    /// The order of the contract: the files of the folder itself, then the subfolders by
    /// name, each by file name. Only `*.fhs.json` counts, and only one level down.
    #[test]
    fn samples_are_listed_folder_first_then_subfolders_by_name() {
        let dir = scratch("samples_list");
        for file in [
            "LongHair_TwoIDs.fhs.json",
            "LongHair_A.fhs.json",
            "HeadHair.glb",
            "README.md",
            "LongHair_A.thumb.png",
            "notes.json",
            "strands/Strands_Wavy.fhs.json",
            "strands/Strands_Curly.fhs.json",
            "strands/strands_coils.fhs.json",
            "strands/overview.jpg",
            "strands/deeper/Hidden.fhs.json",
            "bob/Bob_Short.fhs.json",
            "export/T_LongHair_A_ID_01_A.png",
        ] {
            touch(&dir.join(file));
        }
        let samples = list(&dir);
        let titles: Vec<&str> = samples.iter().map(|s| s.title.as_str()).collect();
        assert_eq!(
            titles,
            [
                "LongHair A",
                "LongHair TwoIDs",
                "Short",
                "coils",
                "Curly",
                "Wavy"
            ]
        );
        let sep = std::path::MAIN_SEPARATOR;
        assert_eq!(samples[0].file, "LongHair_A.fhs.json");
        assert_eq!(samples[2].file, format!("bob{sep}Bob_Short.fhs.json"));
        assert_eq!(samples[0].project, dir.join("LongHair_A.fhs.json"));
        assert_eq!(samples[0].thumb, dir.join("LongHair_A.thumb.png"));
        assert_eq!(
            samples[4].thumb,
            dir.join("strands").join("Strands_Curly.thumb.png")
        );
        // A folder that is not there, or empty, has no samples.
        assert!(list(&dir.join("nowhere")).is_empty());
        assert!(list(&dir.join("export")).is_empty());
    }

    /// The folder of the repository follows the contract: the two head samples first.
    #[test]
    fn the_samples_of_the_repository_are_found() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../samples");
        let samples = list(&dir);
        assert!(samples.len() >= 2, "{}", samples.len());
        assert_eq!(samples[0].file, "LongHair_A.fhs.json");
        assert_eq!(samples[1].file, "LongHair_TwoIDs.fhs.json");
        for sample in &samples {
            assert!(sample.project.is_file(), "{}", sample.project.display());
            assert!(!sample.title.is_empty());
        }
    }

    #[test]
    fn a_picture_is_read_and_a_missing_or_broken_one_is_none() {
        let dir = scratch("samples_thumb");
        let good = dir.join("Good.thumb.png");
        image::RgbaImage::from_pixel(64, 64, image::Rgba([10, 20, 30, 255]))
            .save(&good)
            .expect("png");
        let (pixels, size) = read_thumb(&good).expect("readable");
        assert_eq!(size, [64, 64]);
        assert_eq!(pixels.len(), 64 * 64 * 4);
        assert_eq!(pixels[..4], [10, 20, 30, 255]);
        // Larger than a tile needs: scaled down, the shape kept.
        let large = dir.join("Large.thumb.png");
        image::RgbaImage::from_pixel(1024, 512, image::Rgba([200, 0, 0, 255]))
            .save(&large)
            .expect("png");
        assert_eq!(read_thumb(&large).expect("readable").1, [256, 128]);
        assert!(read_thumb(&dir.join("Missing.thumb.png")).is_none());
        let broken = dir.join("Broken.thumb.png");
        std::fs::write(&broken, "not a picture").expect("file");
        assert!(read_thumb(&broken).is_none());
    }
}
