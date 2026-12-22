// Source: MeshInspector, src/i18n.rs (MIT, same author).
// Adapted for FastHairStrand: only the texts that the render crate formats itself
// (import, textures, HDRI) live here. The application keeps its own UI texts in
// `crates/app/src/i18n.rs` and reads the language from this module.

//! Language switch and the messages this crate formats in background threads.
//!
//! The active language is a process-wide atomic rather than UI state, because import,
//! texture and IBL threads word their own error messages. It is read through [`tr`] every
//! time, never cached, so that switching takes effect immediately.
//!
//! Fixed texts are fields of [`Texts`], texts with placeholders are methods with a `match`
//! over the language. `EN` and `DE` are `const`: a missing translation fails the build.

use std::sync::atomic::{AtomicU8, Ordering};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Language {
    /// Default and fallback for every unknown value.
    #[default]
    En,
    De,
}

impl Language {
    pub const ALL: [Language; 2] = [Language::En, Language::De];

    /// Key in the settings file.
    pub fn code(self) -> &'static str {
        match self {
            Language::En => "en",
            Language::De => "de",
        }
    }

    /// Unknown codes give `None`; the caller then falls back to English.
    pub fn from_code(code: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|l| l.code().eq_ignore_ascii_case(code.trim()))
    }

    /// Name of the language in itself, so it can be found without reading the current one.
    pub fn native_name(self) -> &'static str {
        match self {
            Language::En => "English",
            Language::De => "Deutsch",
        }
    }
}

static ACTIVE: AtomicU8 = AtomicU8::new(Language::En as u8);

pub fn set_language(language: Language) {
    ACTIVE.store(language as u8, Ordering::Relaxed);
}

pub fn language() -> Language {
    match ACTIVE.load(Ordering::Relaxed) {
        x if x == Language::De as u8 => Language::De,
        _ => Language::En,
    }
}

/// Texts of the active language. Do not hold on to it across frames.
pub fn tr() -> &'static Texts {
    texts(language())
}

pub fn texts(language: Language) -> &'static Texts {
    match language {
        Language::En => &EN,
        Language::De => &DE,
    }
}

pub struct Texts {
    pub lang: Language,
    pub import_empty: &'static str,
    pub import_aborted: &'static str,
    pub glb_without_bin: &'static str,
    pub data_uri_without_payload: &'static str,
    pub image_empty: &'static str,
    pub mip_data_short: &'static str,
    pub decode_thread_ended: &'static str,
    pub environment_builtin: &'static str,
    pub hdri_not_plain_name: &'static str,
    pub hdri_dir_missing: &'static str,
    pub hdri_missing_in_dir: &'static str,
}

pub const EN: Texts = Texts {
    lang: Language::En,
    import_empty: "The file contains no geometry",
    import_aborted: "The import was aborted unexpectedly",
    glb_without_bin: "GLB without BIN chunk",
    data_uri_without_payload: "data URI without payload",
    image_empty: "image is empty",
    mip_data_short: "mip data shorter than declared",
    decode_thread_ended: "decode thread ended unexpectedly",
    environment_builtin: "Studio (built-in)",
    hdri_not_plain_name: "not a plain file name in the \"hdri\" folder",
    hdri_dir_missing: "\"hdri\" folder not found",
    hdri_missing_in_dir: "missing from the \"hdri\" folder",
};

pub const DE: Texts = Texts {
    lang: Language::De,
    import_empty: "Die Datei enthält keine Geometrie",
    import_aborted: "Der Import wurde unerwartet abgebrochen",
    glb_without_bin: "GLB ohne BIN-Chunk",
    data_uri_without_payload: "data-URI ohne Nutzdaten",
    image_empty: "Bild ist leer",
    mip_data_short: "Mip-Daten kürzer als angegeben",
    decode_thread_ended: "Decode-Thread wurde unerwartet beendet",
    environment_builtin: "Studio (eingebaut)",
    hdri_not_plain_name: "kein schlichter Dateiname im Ordner „hdri\"",
    hdri_dir_missing: "Ordner „hdri\" nicht gefunden",
    hdri_missing_in_dir: "fehlt im Ordner „hdri\"",
};

impl Texts {
    pub fn texture_over_gpu_limit(&self, file: &str, width: u32, height: u32, max: u32) -> String {
        match self.lang {
            Language::En => {
                format!("{file}: {width}×{height} pixels exceed the GPU limit of {max}")
            }
            Language::De => {
                format!("{file}: {width}×{height} Pixel übersteigt das GPU-Limit von {max}")
            }
        }
    }

    /// A file (model or texture) could not be read.
    pub fn file_unreadable(&self, error: &str) -> String {
        match self.lang {
            Language::En => format!("File could not be read: {error}"),
            Language::De => format!("Datei konnte nicht gelesen werden: {error}"),
        }
    }

    pub fn unsupported_format(&self, extension: &str) -> String {
        match self.lang {
            Language::En => format!("Unsupported format: .{extension}"),
            Language::De => format!("Nicht unterstütztes Format: .{extension}"),
        }
    }

    pub fn gltf_index_out_of_range(&self, mesh: &str) -> String {
        match self.lang {
            Language::En => format!("{mesh}: index outside the vertex data"),
            Language::De => format!("{mesh}: Index außerhalb der Vertex-Daten"),
        }
    }

    pub fn buffer_too_short(&self, index: usize, actual: usize, declared: usize) -> String {
        match self.lang {
            Language::En => {
                format!("buffer {index} is shorter than declared ({actual} < {declared} bytes)")
            }
            Language::De => {
                format!("Buffer {index} ist kürzer als angegeben ({actual} < {declared} Byte)")
            }
        }
    }

    pub fn image_not_decodable(&self, error: &str) -> String {
        match self.lang {
            Language::En => format!("Image could not be decoded: {error}"),
            Language::De => format!("Bild konnte nicht dekodiert werden: {error}"),
        }
    }

    pub fn dds_unsupported_format(&self, found: &str) -> String {
        match self.lang {
            Language::En => format!("only BC1–BC7 are supported, found: {found}"),
            Language::De => format!("nur BC1–BC7 werden unterstützt, gefunden: {found}"),
        }
    }

    /// HDRI file above the size limit; `what` is "123 MB" or "20000 × 10000".
    pub fn hdri_too_large(&self, what: &str) -> String {
        match self.lang {
            Language::En => format!("too large ({what})"),
            Language::De => format!("zu groß ({what})"),
        }
    }

    pub fn hdri_unsupported_type(&self, extension: &str) -> String {
        match self.lang {
            Language::En => format!(".{extension} not supported (HDR, EXR)"),
            Language::De => format!(".{extension} nicht unterstützt (HDR, EXR)"),
        }
    }

    /// The HDRI could not be loaded; the previous environment stays.
    pub fn hdri_failed(&self, name: &str, error: &str) -> String {
        format!("HDRI {name}: {error}")
    }

    /// The stored HDRI could not be loaded at start-up.
    pub fn hdri_fallback(&self, name: &str, error: &str) -> String {
        match self.lang {
            Language::En => format!("HDRI {name}: {error} — using the built-in studio"),
            Language::De => format!("HDRI {name}: {error} — nutze eingebautes Studio"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn language_codes_round_trip_and_fall_back() {
        for language in Language::ALL {
            assert_eq!(Language::from_code(language.code()), Some(language));
        }
        assert_eq!(Language::from_code(" DE "), Some(Language::De));
        assert_eq!(Language::from_code("fr"), None);
        assert_eq!(Language::default(), Language::En);
    }

    #[test]
    fn formatted_texts_exist_in_both_languages() {
        let formatters: [fn(&Texts) -> String; 6] = [
            |t| t.file_unreadable("ARG"),
            |t| t.unsupported_format("ARG"),
            |t| t.gltf_index_out_of_range("ARG"),
            |t| t.image_not_decodable("ARG"),
            |t| t.dds_unsupported_format("ARG"),
            |t| t.hdri_too_large("ARG"),
        ];
        for format in formatters {
            let (en, de) = (format(&EN), format(&DE));
            assert!(en.contains("ARG") && de.contains("ARG"), "{en} / {de}");
            assert_ne!(en, de);
        }
        assert!(EN.buffer_too_short(1, 2, 3).contains("2 < 3"));
        assert!(DE.buffer_too_short(1, 2, 3).contains("2 < 3"));
        assert_eq!(texts(Language::De).lang, Language::De);
    }
}
