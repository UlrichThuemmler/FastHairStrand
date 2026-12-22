//! What a rendering tool puts into its answer as an image (`inline`), the same for
//! `render_preview` and `render_3d`.
//!
//! An agent should always be able to look at what it rendered, without large pictures filling
//! its context unasked. So: without `path` the picture itself is the answer; with `path` the
//! file has the picture and the answer carries a small preview of it. `inline` says otherwise.

use base64::engine::general_purpose::STANDARD as BASE64;
use base64::Engine as _;
use serde_json::{json, Map, Value};

use super::{ToolError, ToolImage};
use crate::backend::Backend;

/// Longest side of a preview in pixels.
pub const PREVIEW_SIDE: u32 = 512;

/// The names of the argument `inline`.
pub const INLINE_NAMES: [&str; 3] = ["full", "preview", "none"];

/// What the answer carries as an image.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Inline {
    /// The picture in its full size.
    Full,
    /// A copy with the longest side at [`PREVIEW_SIDE`] pixels (the picture itself if it is
    /// not larger).
    Preview,
    /// No image: the file is the result.
    None,
}

impl Inline {
    pub fn name(self) -> &'static str {
        match self {
            Inline::Full => "full",
            Inline::Preview => "preview",
            Inline::None => "none",
        }
    }
}

/// The description of the argument for a tool schema.
pub fn schema() -> Value {
    json!({
        "type": "string",
        "enum": INLINE_NAMES,
        "description": format!(
            "What the answer carries as an image. full: the picture in its full size (default \
             without path). preview: a small copy, longest side {PREVIEW_SIDE} px, enough to \
             judge the result without filling the context (default with path: the file has \
             the full size). none: no image, only the file (needs path)."
        ),
    })
}

/// Reads `inline`. Without it: the full picture, or a preview next to a file.
pub fn inline_arg(args: &Map<String, Value>) -> Result<Inline, ToolError> {
    let has_path = args.contains_key("path");
    let inline = match args.get("inline").and_then(Value::as_str) {
        None if has_path => Inline::Preview,
        None => Inline::Full,
        Some("full") => Inline::Full,
        Some("preview") => Inline::Preview,
        Some("none") => Inline::None,
        Some(other) => {
            return Err(ToolError::InvalidArguments(format!(
                "\"inline\" must be one of full, preview, none, found \"{other}\""
            )))
        }
    };
    if inline == Inline::None && !has_path {
        return Err(ToolError::InvalidArguments(
            "\"inline\": \"none\" without \"path\" would return nothing: pass path (the file \
             to write), or leave inline out to get the picture in the answer"
                .to_owned(),
        ));
    }
    Ok(inline)
}

/// The image block for one rendered picture and what the answer says about it: `inline`
/// (what was sent) and, for a preview, `inline_size`.
pub fn inline_image(
    backend: &mut dyn Backend,
    png: &[u8],
    size: [u32; 2],
    inline: Inline,
) -> (Option<ToolImage>, Inline, Option<[u32; 2]>) {
    let block = |png: &[u8]| ToolImage {
        mime_type: "image/png",
        base64: BASE64.encode(png),
    };
    match inline {
        Inline::None => (None, Inline::None, None),
        Inline::Full => (Some(block(png)), Inline::Full, None),
        Inline::Preview => {
            // A picture that is small already is its own preview; so is one the backend
            // cannot shrink.
            if size[0].max(size[1]) <= PREVIEW_SIDE {
                return (Some(block(png)), Inline::Full, None);
            }
            match backend.shrink_png(png, PREVIEW_SIDE) {
                Some(small) => (
                    Some(block(&small.png)),
                    Inline::Preview,
                    Some([small.width, small.height]),
                ),
                None => (Some(block(png)), Inline::Full, None),
            }
        }
    }
}

/// The sentence that tells a reader that the image it sees is not the full picture.
pub fn preview_note(preview: [u32; 2], full: [u32; 2]) -> String {
    format!(
        "The image in this answer is a preview of {} x {} px. The file has the full {} x {} px; \
         pass inline \"full\" to get that in the answer.",
        preview[0], preview[1], full[0], full[1]
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::MockBackend;

    fn args(value: Value) -> Map<String, Value> {
        value.as_object().cloned().unwrap()
    }

    #[test]
    fn the_default_is_the_picture_or_a_preview_next_to_a_file() {
        assert_eq!(inline_arg(&args(json!({}))).unwrap(), Inline::Full);
        assert_eq!(
            inline_arg(&args(json!({ "path": "a.png" }))).unwrap(),
            Inline::Preview
        );
        assert_eq!(
            inline_arg(&args(json!({ "path": "a.png", "inline": "full" }))).unwrap(),
            Inline::Full
        );
        assert_eq!(
            inline_arg(&args(json!({ "inline": "preview" }))).unwrap(),
            Inline::Preview
        );
        assert_eq!(
            inline_arg(&args(json!({ "path": "a.png", "inline": "none" }))).unwrap(),
            Inline::None
        );
        let error = inline_arg(&args(json!({ "inline": "none" })))
            .unwrap_err()
            .to_string();
        assert!(
            error.contains("would return nothing") && error.contains("pass path"),
            "{error}"
        );
        for name in INLINE_NAMES {
            let inline = inline_arg(&args(json!({ "path": "a", "inline": name }))).unwrap();
            assert_eq!(inline.name(), name);
        }
    }

    #[test]
    fn a_preview_is_smaller_unless_the_picture_is_small_already() {
        let mut backend = MockBackend::new();
        let large = crate::png::solid_rgb_png(1600, 1000, [1, 2, 3]);
        let (image, sent, size) = inline_image(&mut backend, &large, [1600, 1000], Inline::Preview);
        assert_eq!((sent, size), (Inline::Preview, Some([512, 320])));
        let preview = BASE64.decode(image.unwrap().base64).unwrap();
        assert!(preview.len() < large.len());
        assert_eq!(&preview[..8], b"\x89PNG\r\n\x1a\n");

        let small = crate::png::solid_rgb_png(320, 200, [1, 2, 3]);
        let (image, sent, size) = inline_image(&mut backend, &small, [320, 200], Inline::Preview);
        assert_eq!((sent, size), (Inline::Full, None));
        assert_eq!(BASE64.decode(image.unwrap().base64).unwrap(), small);

        let (image, sent, _) = inline_image(&mut backend, &large, [1600, 1000], Inline::Full);
        assert_eq!(sent, Inline::Full);
        assert_eq!(BASE64.decode(image.unwrap().base64).unwrap(), large);
        let (image, sent, _) = inline_image(&mut backend, &large, [1600, 1000], Inline::None);
        assert!(image.is_none() && sent == Inline::None);
        assert_eq!(
            preview_note([512, 320], [1600, 1000]),
            "The image in this answer is a preview of 512 x 320 px. The file has the full \
             1600 x 1000 px; pass inline \"full\" to get that in the answer."
        );
    }
}
