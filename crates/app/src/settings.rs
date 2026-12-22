// Source: MeshInspector, src/settings.rs (MIT, same author).
// Adapted for FastHairStrand: same file name, place and format; the keys are `language`,
// `hdri`, `hair_bar`, `material_panel`, `uv_background`, `mesh_uv_opacity`, `last_colors`
// and `recent1` … `recent5`. Wire
// colour, field of view and normal length of the original are gone.

//! `settings.ini` next to the exe: program-wide preferences that are not part of a project
//! file — the UI language, the HDRI used last (a new project starts with it, `DOC-3`),
//! whether the hair controls are folded, the anti-aliasing of the 3D viewport (`3D-9`, key
//! `viewport_aa`), the ground of the UV-Space (`DOC-4`) and the
//! opacity of the mesh UVs there (`DOC-5`) and the projects opened or saved last
//! (File → Open Recent, `FILE-4`). The
//! values of the hair controls and the HDRI of a project live in the project file since
//! 2026-12-15; old keys `hair_scatter` … in the file are ignored.
//!
//! `--settings=<file>` makes one run read and write another file ([`use_file`]): visual
//! checks and tests must not fill the list of recent projects of the real file.
//!
//! Format: one setting per line, `key=value`. Empty lines and lines starting with `#` or
//! `;` are comments. Unknown keys, lines without `=` and invalid values are skipped — a
//! broken file costs the setting at most, never the start.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use fhs_render::render::refine::AntiAliasing;

use crate::i18n::Language;
use crate::theme::UvBackground;
use crate::ui::color_picker::RecentColors;

pub const FILE_NAME: &str = "settings.ini";

/// Opacity of the mesh UVs in the UV-Space when the file says nothing, in percent.
pub const DEFAULT_MESH_UV_OPACITY: f32 = 30.0;

/// How many projects File → Open Recent remembers (`FILE-4`).
pub const MAX_RECENT: usize = 5;

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub language: Language,
    /// The HDRI chosen last, for new projects: a file name in the HDRI folder; `None` =
    /// built-in studio HDRI.
    pub hdri: Option<String>,
    /// The hair controls are folded to their title.
    pub hair_bar_collapsed: bool,
    /// The material window at the bottom of the 3D viewport is folded to its arrow.
    pub material_panel_collapsed: bool,
    /// Ground of the UV-Space in the views Shaded and Albedo.
    pub uv_background: UvBackground,
    /// Opacity of the mesh UVs in the UV-Space (`DOC-5`), 0 to 100 percent.
    pub mesh_uv_opacity: f32,
    /// Anti-aliasing of the standing picture in the 3D viewport (`3D-9`): key
    /// `viewport_aa`, `off`, `standard` or `high`.
    pub viewport_aa: AntiAliasing,
    /// The projects opened or saved last, the newest first (`FILE-4`): absolute paths, at
    /// most [`MAX_RECENT`], none twice. Changed only by [`Settings::touch_recent`],
    /// [`Settings::forget_recent`] and [`Settings::clear_recent`].
    pub recent: Vec<PathBuf>,
    /// The colours used last in the colour popup and the hex fields (`COL-6`), the newest
    /// first: key `last_colors`, one line `#rrggbb,#rrggbb,…`.
    pub recent_colors: RecentColors,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            language: Language::default(),
            hdri: None,
            hair_bar_collapsed: false,
            material_panel_collapsed: false,
            uv_background: UvBackground::default(),
            mesh_uv_opacity: DEFAULT_MESH_UV_OPACITY,
            viewport_aa: AntiAliasing::default(),
            recent: Vec::new(),
            recent_colors: RecentColors::default(),
        }
    }
}

/// What two paths of the recent list are compared by: Windows minds neither the case nor
/// the direction of the slashes.
fn recent_key(path: &Path) -> String {
    path.to_string_lossy().replace('/', "\\").to_lowercase()
}

/// A path as the list keeps it: absolute, and writable as one line of text. `None` for a
/// path that cannot be written to the file (not Unicode, a control character) or that
/// names nothing.
fn recent_path(path: &Path) -> Option<PathBuf> {
    // Relative to the current folder (a project named on the command line); neither needs
    // the file to exist nor touches the disk.
    let absolute = std::path::absolute(path).ok()?;
    let text = absolute.to_str()?;
    let writable = !text.is_empty() && text.trim() == text && !text.chars().any(char::is_control);
    writable.then_some(absolute)
}

/// An entry of the file: an absolute path, possibly in quotes. Anything else is a broken
/// entry and is skipped.
fn recent_from_file(value: &str) -> Option<PathBuf> {
    let value = value
        .strip_prefix('"')
        .and_then(|rest| rest.strip_suffix('"'))
        .unwrap_or(value)
        .trim();
    if value.is_empty() || value.chars().any(char::is_control) {
        return None;
    }
    let path = PathBuf::from(value);
    if !path.is_absolute() {
        return None;
    }
    // As the program writes it itself: a hand-written "C:/a/b" shows up as "C:\\a\\b".
    std::path::absolute(&path).ok()
}

/// `recent3` → 3; only the places 1 to [`MAX_RECENT`] count.
fn recent_slot(key: &str) -> Option<usize> {
    let slot: usize = key.strip_prefix("recent")?.parse().ok()?;
    (1..=MAX_RECENT).contains(&slot).then_some(slot)
}

/// A percentage as the file may give it: clamped to 0–100; not a number means the default.
fn opacity_percent(value: &str) -> f32 {
    match value.trim_end_matches('%').trim().parse::<f32>() {
        Ok(percent) if percent.is_finite() => percent.clamp(0.0, 100.0),
        _ => DEFAULT_MESH_UV_OPACITY,
    }
}

impl Settings {
    /// Reads `settings.ini` next to the exe. If the file is missing or unreadable the
    /// defaults apply. Runs once in the start path: a few bytes, and the language has to
    /// be known before the first frame.
    pub fn load() -> Settings {
        let Some(path) = path() else {
            return Settings::default();
        };
        match std::fs::read_to_string(&path) {
            Ok(text) => parse(&text),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Settings::default(),
            Err(error) => {
                log::warn!("{} nicht lesbar: {error}", path.display());
                Settings::default()
            }
        }
    }

    /// Writes the settings in a thread of its own, never on the UI thread. Errors (a
    /// write-protected program folder, for example) only reach the log; the setting then
    /// holds for this session only.
    pub fn save_in_background(&self) {
        let Some(path) = path() else {
            log::warn!("{FILE_NAME}: Ordner der Exe unbekannt, nicht gespeichert");
            return;
        };
        let text = self.to_ini();
        let spawned = std::thread::Builder::new()
            .name("settings save".into())
            .spawn(move || match std::fs::write(&path, text) {
                Ok(()) => log::info!("Einstellungen gespeichert: {}", path.display()),
                Err(error) => log::warn!("{} nicht geschrieben: {error}", path.display()),
            });
        if let Err(error) = spawned {
            log::warn!("{FILE_NAME}: Speicher-Thread nicht gestartet: {error}");
        }
    }

    /// Puts a project at the top of the recent list (`FILE-4`): it was opened or saved.
    /// The same file under another spelling (case, direction of the slashes) is not listed
    /// twice; the sixth entry falls out.
    pub fn touch_recent(&mut self, path: &Path) {
        let Some(path) = recent_path(path) else {
            return;
        };
        let key = recent_key(&path);
        self.recent.retain(|other| recent_key(other) != key);
        self.recent.insert(0, path);
        self.recent.truncate(MAX_RECENT);
    }

    /// Takes a project out of the recent list (its file is gone).
    pub fn forget_recent(&mut self, path: &Path) {
        // As the list keeps it: absolute and without "..", however the caller spells it.
        let absolute = std::path::absolute(path).unwrap_or_else(|_| path.to_owned());
        let key = recent_key(&absolute);
        self.recent.retain(|other| recent_key(other) != key);
    }

    pub fn clear_recent(&mut self) {
        self.recent.clear();
    }

    /// After a click on a project of File → Open Recent: one that opened moves to the top,
    /// one that did not open (unreadable, broken, gone meanwhile) leaves the list (decided
    /// 2026-12-15). Returns whether the entry was removed.
    pub fn settle_recent(&mut self, path: &Path, opened: bool) -> bool {
        if opened {
            self.touch_recent(path);
            return false;
        }
        let before = self.recent.len();
        self.forget_recent(path);
        self.recent.len() < before
    }

    /// A click on entry `index` of File → Open Recent: `Ok` with the path if the file is
    /// still there; `Err` with the path if it is not, and the entry is gone from the list.
    /// `None`: there is no such entry.
    pub fn pick_recent(&mut self, index: usize) -> Option<Result<PathBuf, PathBuf>> {
        let path = self.recent.get(index)?.clone();
        if path.is_file() {
            Some(Ok(path))
        } else {
            self.recent.remove(index);
            Some(Err(path))
        }
    }

    pub fn to_ini(&self) -> String {
        let mut text = self.to_ini_head();
        // Anti-aliasing of the 3D viewport (`3D-9`).
        text.push_str(&format!("viewport_aa={}\n", self.viewport_aa.key()));
        // The colours used last (`COL-6`); no line while there are none.
        if !self.recent_colors.is_empty() {
            text.push_str(&format!(
                "last_colors={}\n",
                self.recent_colors.to_setting()
            ));
        }
        // One line per project, the newest first. The value is everything behind the first
        // "=": spaces, umlauts and further "=" in a path need no escaping (the file is
        // UTF-8).
        for (index, path) in self.recent.iter().take(MAX_RECENT).enumerate() {
            text.push_str(&format!("recent{}={}\n", index + 1, path.display()));
        }
        text
    }

    fn to_ini_head(&self) -> String {
        format!(
            "# FastHairStrand\nlanguage={}\nhdri={}\nhair_bar={}\nmaterial_panel={}\nuv_background={}\nmesh_uv_opacity={}\n",
            self.language.code(),
            self.hdri.as_deref().unwrap_or(""),
            if self.hair_bar_collapsed {
                "collapsed"
            } else {
                "open"
            },
            if self.material_panel_collapsed {
                "collapsed"
            } else {
                "open"
            },
            self.uv_background.key(),
            // Two decimals are more than the slider gives; the shortest form that reads
            // back as the same number.
            (self.mesh_uv_opacity.clamp(0.0, 100.0) * 100.0).round() / 100.0,
        )
    }
}

/// The file of `--settings=<file>`, if this run was started with it.
static FILE_OVERRIDE: OnceLock<PathBuf> = OnceLock::new();

/// `--settings=<file>`: this run reads and writes `file` instead of `settings.ini` next to
/// the exe. Call before [`Settings::load`]; only the first call counts.
pub fn use_file(file: &Path) {
    let file = std::path::absolute(file).unwrap_or_else(|_| file.to_owned());
    if FILE_OVERRIDE.set(file).is_err() {
        log::warn!("--settings: mehr als einmal angegeben, das erste gilt");
    }
}

/// `settings.ini` in the folder of the exe, or the file of `--settings=`.
fn path() -> Option<PathBuf> {
    if let Some(file) = FILE_OVERRIDE.get() {
        return Some(file.clone());
    }
    let exe = std::env::current_exe().ok()?;
    Some(exe.parent()?.join(FILE_NAME))
}

/// File of the preset library (`OBJ-11`): next to `settings.ini`, because presets belong to
/// the program and not to a project. It holds the presets the user made; what the user
/// changed about the built-in ones is in `presets-overrides.json` next to it
/// (`fhs_core::PresetLibrary::overrides_path`), wherever this file is.
pub const PRESETS_FILE_NAME: &str = "presets.json";

/// The file of `--presets=<file>`, if this run was started with it.
static PRESETS_OVERRIDE: OnceLock<PathBuf> = OnceLock::new();

/// `--presets=<file>`: this run reads and writes `file` instead of `presets.json` next to
/// the exe, so that visual checks and tests leave the real presets alone. Call before
/// [`presets_path`]; only the first call counts.
pub fn use_presets_file(file: &Path) {
    let file = std::path::absolute(file).unwrap_or_else(|_| file.to_owned());
    if PRESETS_OVERRIDE.set(file).is_err() {
        log::warn!("--presets: mehr als einmal angegeben, das erste gilt");
    }
}

/// Where the presets of a run are stored: the file of `--presets=`; with `--settings=`
/// alone a `presets.json` next to that settings file (a run with settings of its own is a
/// check, and its presets must not be the real ones either); otherwise next to the exe.
fn presets_file(
    presets: Option<&Path>,
    settings: Option<&Path>,
    exe_folder: Option<&Path>,
) -> Option<PathBuf> {
    if let Some(file) = presets {
        return Some(file.to_owned());
    }
    if let Some(file) = settings {
        return Some(file.with_file_name(PRESETS_FILE_NAME));
    }
    Some(exe_folder?.join(PRESETS_FILE_NAME))
}

pub fn presets_path() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok();
    presets_file(
        PRESETS_OVERRIDE.get().map(PathBuf::as_path),
        FILE_OVERRIDE.get().map(PathBuf::as_path),
        exe.as_deref().and_then(Path::parent),
    )
}

pub fn parse(text: &str) -> Settings {
    let mut settings = Settings::default();
    // (place, path) of the recent projects as the file gives them.
    let mut recent: Vec<(usize, PathBuf)> = Vec::new();
    // A BOM at the start of the file (Windows editors) is not part of the first key.
    for line in text.trim_start_matches('\u{feff}').lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let value = value.trim();
        match key.trim().to_ascii_lowercase().as_str() {
            "language" => settings.language = Language::from_code(value).unwrap_or_default(),
            "hdri" => settings.hdri = valid_hdri(value),
            "hair_bar" => settings.hair_bar_collapsed = value.eq_ignore_ascii_case("collapsed"),
            "material_panel" => {
                settings.material_panel_collapsed = value.eq_ignore_ascii_case("collapsed");
            }
            "uv_background" => {
                settings.uv_background = UvBackground::from_key(value).unwrap_or_default();
            }
            "mesh_uv_opacity" => settings.mesh_uv_opacity = opacity_percent(value),
            // An unknown level (a file of a later version) means the default.
            "viewport_aa" => {
                settings.viewport_aa = AntiAliasing::from_key(value).unwrap_or_default();
            }
            "last_colors" => settings.recent_colors = RecentColors::from_setting(value),
            key => {
                if let (Some(slot), Some(path)) = (recent_slot(key), recent_from_file(value)) {
                    recent.push((slot, path));
                }
            }
        }
    }
    // By place, whatever the order of the lines; a path named twice counts once, at its
    // better place.
    recent.sort_by_key(|(slot, _)| *slot);
    for (_, path) in recent {
        let key = recent_key(&path);
        if settings.recent.len() < MAX_RECENT
            && !settings.recent.iter().any(|other| recent_key(other) == key)
        {
            settings.recent.push(path);
        }
    }
    settings
}

/// Only a plain file name: an entry must not point out of the HDRI folder.
pub fn valid_hdri(value: &str) -> Option<String> {
    let plain =
        !value.is_empty() && !value.contains(['/', '\\', ':']) && value != "." && value != "..";
    plain.then(|| value.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An absolute project path for the tests of the recent list; nothing is read or
    /// written there.
    fn project(name: &str) -> PathBuf {
        let folder = if cfg!(windows) {
            "C:\\Projekte\\Haar"
        } else {
            "/projekte/haar"
        };
        Path::new(folder).join(name)
    }

    #[test]
    fn missing_or_empty_file_gives_defaults() {
        assert_eq!(parse(""), Settings::default());
        assert_eq!(Settings::default().language, Language::En);
        assert_eq!(Settings::default().hdri, None);
    }

    #[test]
    fn reads_known_keys() {
        let settings = parse("\u{feff}# comment\n language = de \nhdri=studio_small.hdr\n");
        assert_eq!(settings.language, Language::De);
        assert_eq!(settings.hdri.as_deref(), Some("studio_small.hdr"));
    }

    #[test]
    fn unknown_values_fall_back_to_defaults() {
        let settings = parse("language=fr\nhdri=\n");
        assert_eq!(settings, Settings::default());
        // Nothing outside the HDRI folder.
        assert_eq!(parse("hdri=..\\evil.hdr").hdri, None);
        assert_eq!(parse("hdri=C:/x.hdr").hdri, None);
    }

    #[test]
    fn broken_lines_and_unknown_keys_are_skipped() {
        let settings = parse("garbage\n=de\nfuture_key=1\n;language=en\nLANGUAGE=de\n\0\0\n");
        assert_eq!(settings.language, Language::De);
        assert_eq!(settings.hdri, None);
    }

    #[test]
    fn round_trip() {
        for settings in [
            Settings::default(),
            Settings {
                language: Language::De,
                hdri: Some("sunset.hdr".to_owned()),
                hair_bar_collapsed: true,
                material_panel_collapsed: true,
                uv_background: UvBackground::Light,
                mesh_uv_opacity: 12.5,
                viewport_aa: AntiAliasing::High,
                recent: vec![project("Kurz.fhs.json"), project("Über Haar = 2.fhs.json")],
                recent_colors: RecentColors::from_setting("#102030,#fff"),
            },
            Settings {
                mesh_uv_opacity: 0.0,
                ..Settings::default()
            },
            Settings {
                mesh_uv_opacity: 100.0,
                ..Settings::default()
            },
        ] {
            assert_eq!(parse(&settings.to_ini()), settings);
        }
    }

    #[test]
    fn the_anti_aliasing_of_the_viewport_is_read_and_unknown_values_mean_the_default() {
        assert_eq!(parse("language=de\n").viewport_aa, AntiAliasing::Standard);
        assert_eq!(parse("viewport_aa=off\n").viewport_aa, AntiAliasing::Off);
        assert_eq!(
            parse("viewport_aa= High \n").viewport_aa,
            AntiAliasing::High
        );
        assert_eq!(
            parse("viewport_aa=taa\n").viewport_aa,
            AntiAliasing::Standard
        );
        assert_eq!(parse("viewport_aa=\n").viewport_aa, AntiAliasing::Standard);
        for level in AntiAliasing::ALL {
            let settings = Settings {
                viewport_aa: level,
                ..Settings::default()
            };
            assert!(settings
                .to_ini()
                .contains(&format!("viewport_aa={}\n", level.key())));
            assert_eq!(parse(&settings.to_ini()).viewport_aa, level);
        }
    }

    #[test]
    fn the_uv_background_is_read_and_unknown_values_mean_dark() {
        assert_eq!(parse("language=de\n").uv_background, UvBackground::Dark);
        assert_eq!(
            parse("uv_background=Mid\n").uv_background,
            UvBackground::Mid
        );
        assert_eq!(
            parse("uv_background= light \n").uv_background,
            UvBackground::Light
        );
        assert_eq!(
            parse("uv_background=pink\n").uv_background,
            UvBackground::Dark
        );
        assert!(parse("hair_bar=Collapsed\n").hair_bar_collapsed);
        assert!(!parse("hair_bar=open\n").hair_bar_collapsed);
        // The material window: open unless the file says otherwise.
        assert!(!parse("language=de\n").material_panel_collapsed);
        assert!(parse("material_panel=collapsed\n").material_panel_collapsed);
        assert!(!parse("material_panel=whatever\n").material_panel_collapsed);
        assert!(Settings::default()
            .to_ini()
            .contains("material_panel=open\n"));
    }

    #[test]
    fn the_mesh_uv_opacity_defaults_to_thirty_percent_and_stays_in_its_range() {
        // No entry (a file of an older version): the default.
        assert_eq!(parse("language=de\n").mesh_uv_opacity, 30.0);
        assert_eq!(Settings::default().mesh_uv_opacity, 30.0);
        assert_eq!(parse("mesh_uv_opacity=55\n").mesh_uv_opacity, 55.0);
        assert_eq!(parse("mesh_uv_opacity= 12.5 % \n").mesh_uv_opacity, 12.5);
        assert_eq!(parse("mesh_uv_opacity=0\n").mesh_uv_opacity, 0.0);
        // Out of range: clamped. Not a number: the default.
        assert_eq!(parse("mesh_uv_opacity=250\n").mesh_uv_opacity, 100.0);
        assert_eq!(parse("mesh_uv_opacity=-3\n").mesh_uv_opacity, 0.0);
        assert_eq!(parse("mesh_uv_opacity=half\n").mesh_uv_opacity, 30.0);
        assert_eq!(parse("mesh_uv_opacity=NaN\n").mesh_uv_opacity, 30.0);
        assert_eq!(parse("mesh_uv_opacity=inf\n").mesh_uv_opacity, 30.0);
        assert!(Settings::default()
            .to_ini()
            .contains("mesh_uv_opacity=30\n"));
    }

    /// The hair values moved into the project (`3D-6`): their old keys do no harm.
    #[test]
    fn keys_of_older_versions_are_ignored() {
        let old = "language=de\nhair_scatter=0.25\nhair_unlit=1\nhair_bar=collapsed\n";
        let settings = parse(old);
        assert_eq!(settings.language, Language::De);
        assert!(settings.hair_bar_collapsed);
        assert!(!settings.to_ini().contains("hair_scatter"));
    }

    /// `FILE-4`: the newest project is on top, a project that is touched again moves up
    /// and is not listed twice, and the sixth falls out.
    #[test]
    fn recent_projects_are_ordered_capped_and_listed_once() {
        let mut settings = Settings::default();
        for name in ["A", "B", "C"] {
            settings.touch_recent(&project(name));
        }
        assert_eq!(settings.recent, [project("C"), project("B"), project("A")]);
        // Opened again: up, not twice.
        settings.touch_recent(&project("A"));
        assert_eq!(settings.recent, [project("A"), project("C"), project("B")]);
        // The one on top again: nothing changes.
        let before = settings.clone();
        settings.touch_recent(&project("A"));
        assert_eq!(settings, before);
        for name in ["D", "E", "F"] {
            settings.touch_recent(&project(name));
        }
        assert_eq!(settings.recent.len(), MAX_RECENT);
        assert_eq!(
            settings.recent,
            [
                project("F"),
                project("E"),
                project("D"),
                project("A"),
                project("C")
            ]
        );
        settings.forget_recent(&project("D"));
        assert_eq!(settings.recent.len(), 4);
        assert!(!settings.recent.contains(&project("D")));
        settings.clear_recent();
        assert!(settings.recent.is_empty());
    }

    /// The same file under another spelling is the same entry; the newest spelling stays.
    #[test]
    fn recent_projects_are_compared_without_case_and_slash_direction() {
        let mut settings = Settings::default();
        settings.touch_recent(Path::new("C:\\Hair\\Long Hair.fhs.json"));
        settings.touch_recent(Path::new("C:\\Other\\B.fhs.json"));
        settings.touch_recent(Path::new("c:/hair/LONG HAIR.fhs.json"));
        assert_eq!(settings.recent.len(), 2);
        assert_eq!(
            recent_key(&settings.recent[0]),
            "c:\\hair\\long hair.fhs.json"
        );
        assert_eq!(
            recent_key(Path::new("C:/Hair/Ä.JSON")),
            recent_key(Path::new("c:\\hair\\ä.json"))
        );
        // Forgetting does not mind the spelling either, nor a detour in the path.
        settings.forget_recent(Path::new("C:/HAIR/long hair.fhs.json"));
        assert_eq!(settings.recent.len(), 1);
        settings.forget_recent(Path::new("C:/Other/sub/../B.fhs.json"));
        assert!(settings.recent.is_empty());
    }

    /// A project named relative to the current folder is listed with its whole path.
    #[test]
    fn recent_projects_are_kept_as_absolute_paths() {
        let mut settings = Settings::default();
        settings.touch_recent(Path::new("some/Project.fhs.json"));
        assert_eq!(settings.recent.len(), 1);
        assert!(settings.recent[0].is_absolute());
        assert!(settings.recent[0].ends_with("some/Project.fhs.json"));
        // Nothing to list.
        settings.touch_recent(Path::new(""));
        settings.touch_recent(Path::new("C:\\a\nb.json"));
        assert_eq!(settings.recent.len(), 1);
    }

    /// Umlauts, spaces and "=" in a path survive writing and reading.
    #[test]
    fn recent_projects_survive_the_file() {
        let mut settings = Settings {
            language: Language::De,
            ..Settings::default()
        };
        let names = [
            "Über Haar.fhs.json",
            "Größe = 2 (final).fhs.json",
            "плохо 髪 #1;x.fhs.json",
            "plain.json",
        ];
        for name in names {
            settings.touch_recent(&project(name));
        }
        let text = settings.to_ini();
        assert!(text.contains("recent1="), "{text}");
        assert!(text.contains("Über Haar.fhs.json"), "{text}");
        let read = parse(&text);
        assert_eq!(read, settings);
        assert_eq!(read.recent[0], project("plain.json"));
        assert_eq!(read.recent[3], project("Über Haar.fhs.json"));
        // With a BOM and Windows line ends, as an editor may save the file.
        let edited = format!("\u{feff}{}", text.replace('\n', "\r\n"));
        assert_eq!(parse(&edited), settings);
        // An empty list writes no entry.
        assert!(!Settings::default().to_ini().contains("recent"));
    }

    /// A file without entries or with broken ones: what can be read is kept, nothing fails.
    #[test]
    fn broken_recent_entries_are_skipped() {
        assert!(parse("language=de\n").recent.is_empty());
        let a = project("A.fhs.json");
        let b = project("B.fhs.json");
        let (a_text, b_text) = (a.display().to_string(), b.display().to_string());
        let text = format!(
            "recent3={b_text}\n\
             recent1=\n\
             recent2=relative\\Project.fhs.json\n\
             recent0={a_text}\n\
             recent6={a_text}\n\
             recentx={a_text}\n\
             recent={a_text}\n\
             recent-1={a_text}\n\
             recent99999999999999999999999={a_text}\n\
             recent4 = \"{a_text}\" \n\
             recent5={}\n\
             recent2\n\
             \0recent1=\0\n",
            a_text.to_uppercase()
        );
        let settings = parse(&text);
        // By place: B (3) before A (4); A in capitals (5) is the same file.
        assert_eq!(settings.recent, [b.clone(), a.clone()]);
        // More entries than places, in any order of the lines.
        let many: String = (1..=9)
            .rev()
            .map(|n| format!("recent{n}={}\n", project(&format!("P{n}")).display()))
            .collect();
        let settings = parse(&many);
        assert_eq!(settings.recent.len(), MAX_RECENT);
        assert_eq!(settings.recent[0], project("P1"));
        assert_eq!(settings.recent[4], project("P5"));
        // Written by hand with the other slashes: listed as the program writes it.
        #[cfg(windows)]
        assert_eq!(
            parse("recent1=C:/Projekte/Haar/A.fhs.json\n").recent,
            std::slice::from_ref(&a)
        );
        // The same place twice: both count, in the order of the lines, up to the limit.
        let twice = format!("recent1={a_text}\nrecent1={b_text}\n");
        assert_eq!(parse(&twice).recent, [a, b]);
    }

    /// A project picked from the list that does not open leaves the list; one that opens
    /// moves to the top.
    #[test]
    fn a_recent_project_is_settled_by_whether_it_opened() {
        let mut settings = Settings::default();
        for name in ["A", "B", "C"] {
            settings.touch_recent(&project(name));
        }
        assert!(!settings.settle_recent(&project("A"), true));
        assert_eq!(settings.recent, [project("A"), project("C"), project("B")]);
        assert!(settings.settle_recent(&project("C"), false));
        assert_eq!(settings.recent, [project("A"), project("B")]);
        // Not listed (any more): nothing to remove.
        assert!(!settings.settle_recent(&project("C"), false));
        assert_eq!(settings.recent.len(), 2);
    }

    /// `COL-6`: the colours used last are one line of the file and survive it.
    #[test]
    fn the_colours_used_last_survive_the_file() {
        let mut settings = Settings {
            language: Language::De,
            ..Settings::default()
        };
        assert!(!settings.to_ini().contains("last_colors"), "no line yet");
        for color in [[0x2b, 0x1a, 0x10], [0xb0, 0x83, 0x52], [255, 255, 255]] {
            settings.recent_colors.push(color);
        }
        settings.touch_recent(&project("A.fhs.json"));
        let text = settings.to_ini();
        assert!(
            text.contains("last_colors=#ffffff,#b08352,#2b1a10\n"),
            "{text}"
        );
        let read = parse(&text);
        assert_eq!(read, settings);
        assert_eq!(read.recent_colors.colors()[0], [255, 255, 255]);
        // The key is not taken for a recent project, and the projects not for colours.
        assert_eq!(read.recent, [project("A.fhs.json")]);
        // A file of an older version has no such line; a broken one costs only the list.
        assert!(parse("language=de\n").recent_colors.is_empty());
        assert!(parse("last_colors=\n").recent_colors.is_empty());
        let broken = parse("last_colors=red, #12, #ABCDEF ,#abcdef\nlanguage=de\n");
        assert_eq!(broken.recent_colors.colors(), [[0xab, 0xcd, 0xef]]);
        assert_eq!(broken.language, Language::De);
    }

    /// `--presets=` names the preset file of a run; `--settings=` alone puts it next to
    /// that settings file; without either it lies next to the exe.
    #[test]
    fn the_preset_file_follows_the_switches() {
        let exe = Path::new("C:/Program/FastHairStrand");
        let settings = Path::new("W:/x/target/check/settings.ini");
        let presets = Path::new("W:/x/target/check/my-presets.json");
        assert_eq!(
            presets_file(None, None, Some(exe)),
            Some(exe.join(PRESETS_FILE_NAME))
        );
        assert_eq!(
            presets_file(None, Some(settings), Some(exe)),
            Some(PathBuf::from("W:/x/target/check").join(PRESETS_FILE_NAME))
        );
        assert_eq!(
            presets_file(Some(presets), Some(settings), Some(exe)),
            Some(presets.to_owned())
        );
        assert_eq!(
            presets_file(Some(presets), None, None),
            Some(presets.to_owned())
        );
        assert_eq!(presets_file(None, None, None), None);
    }

    /// A click on an entry whose file is gone takes the entry out of the list.
    #[test]
    fn picking_a_recent_project_drops_it_when_its_file_is_gone() {
        let here = Path::new(env!("CARGO_MANIFEST_DIR"));
        let existing = here.join("Cargo.toml");
        let gone = here.join("no such project.fhs.json");
        let mut settings = Settings::default();
        settings.touch_recent(&gone);
        settings.touch_recent(&existing);
        assert_eq!(
            settings.pick_recent(0),
            Some(Ok(settings.recent[0].clone()))
        );
        assert_eq!(settings.recent.len(), 2);
        let listed = settings.recent[1].clone();
        assert_eq!(settings.pick_recent(1), Some(Err(listed)));
        assert_eq!(settings.recent.len(), 1);
        assert_eq!(settings.pick_recent(1), None);
        assert_eq!(settings.pick_recent(7), None);
    }
}
