//! File names, pixel formats, packing and writing of the baked channels (`BAKE-3`).

use std::path::Path;

use fhs_core::{Bake, BakeFormat, Channel};

use super::dilate::Layer;
use super::BakeError;

/// The channels of the packed texture, in the order R, G, B, A (`BakePacking::Unreal`:
/// "Depth / ID / Root-Tip / AO → RGBA").
pub const PACKED_CHANNELS: [Channel; 4] =
    [Channel::Depth, Channel::Id, Channel::RootTip, Channel::Ao];
/// Suffix of the packed file. The project file has no field for it.
pub const PACKED_SUFFIX: &str = "_Pack";

/// What a channel looks like in a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PixelKind {
    /// One value per pixel.
    Gray,
    Rgb,
    /// Colour plus the coverage as alpha.
    Rgba,
}

pub fn pixel_kind(channel: Channel) -> PixelKind {
    match channel {
        // The albedo carries the coverage as alpha: the file works on its own as a
        // cut-out texture, and the padded colour is there for whoever uses the alpha map.
        Channel::Albedo => PixelKind::Rgba,
        Channel::Normal | Channel::Direction => PixelKind::Rgb,
        Channel::Alpha
        | Channel::Spec
        | Channel::Depth
        | Channel::RootTip
        | Channel::Id
        | Channel::Ao => PixelKind::Gray,
    }
}

/// Pixels of one file, values 0–1.
#[derive(Debug, Clone, PartialEq)]
pub struct ImageData {
    pub width: u32,
    pub height: u32,
    pub kind: PixelKind,
    /// 1, 3 or 4 values per pixel, rows top to bottom.
    pub values: Vec<f32>,
    /// `true` for colour (albedo): sRGB-encoded values. Data channels are plain numbers.
    pub srgb: bool,
}

impl ImageData {
    pub fn components(&self) -> usize {
        match self.kind {
            PixelKind::Gray => 1,
            PixelKind::Rgb => 3,
            PixelKind::Rgba => 4,
        }
    }

    /// The finished layer of a channel in the form its file has.
    pub fn from_layer(channel: Channel, layer: &Layer) -> Self {
        let kind = pixel_kind(channel);
        let values = match (channel, kind) {
            // The alpha map is the coverage itself.
            (Channel::Alpha, _) => layer.data.chunks_exact(4).map(|p| p[3]).collect(),
            (_, PixelKind::Gray) => layer.data.chunks_exact(4).map(|p| p[0]).collect(),
            (_, PixelKind::Rgb) => layer
                .data
                .chunks_exact(4)
                .flat_map(|p| [p[0], p[1], p[2]])
                .collect(),
            (_, PixelKind::Rgba) => layer.data.clone(),
        };
        Self {
            width: layer.width,
            height: layer.height,
            kind,
            values,
            srgb: channel == Channel::Albedo,
        }
    }
}

/// Packs four gray planes into one RGBA image. A missing plane (channel switched off)
/// becomes 0, a missing alpha plane 1 so that the file is not fully transparent.
pub fn pack(width: u32, height: u32, planes: [Option<&[f32]>; 4]) -> ImageData {
    let count = width as usize * height as usize;
    let mut values = vec![0.0f32; count * 4];
    for (c, plane) in planes.iter().enumerate() {
        match plane {
            Some(plane) => {
                for (pixel, v) in values.chunks_exact_mut(4).zip(plane.iter()) {
                    pixel[c] = *v;
                }
            }
            None if c == 3 => {
                for pixel in values.chunks_exact_mut(4) {
                    pixel[3] = 1.0;
                }
            }
            None => {}
        }
    }
    ImageData {
        width,
        height,
        kind: PixelKind::Rgba,
        values,
        srgb: false,
    }
}

pub fn extension(format: BakeFormat) -> &'static str {
    match format {
        BakeFormat::Png => "png",
        BakeFormat::Tga => "tga",
        BakeFormat::Exr => "exr",
    }
}

/// Makes a file name out of what the pattern produced: no path separators, no characters
/// Windows refuses. A pattern from a project file must not be able to leave the output
/// folder.
pub fn sanitize_file_stem(stem: &str) -> String {
    let cleaned: String = stem
        .chars()
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '_',
            c if c.is_control() => '_',
            c => c,
        })
        .collect();
    let cleaned = cleaned.trim().trim_end_matches('.').to_owned();
    if cleaned.is_empty() || cleaned.chars().all(|c| c == '.') {
        "T_".to_owned()
    } else {
        cleaned
    }
}

/// File name of a channel: the pattern of the project with `{project}`, `{id}` and
/// `{suffix}` filled in, plus the extension of the format. `id` is the name of the material
/// ID; it is always part of the name (`Bake::file_stem`).
pub fn file_name(bake: &Bake, project: &str, id: &str, channel: Channel) -> String {
    format!(
        "{}.{}",
        sanitize_file_stem(&bake.file_stem(project, id, channel)),
        extension(bake.fmt)
    )
}

/// File name of the packed texture.
pub fn packed_file_name(bake: &Bake, project: &str, id: &str) -> String {
    let stem = bake.stem_with_suffix(project, id, PACKED_SUFFIX);
    format!("{}.{}", sanitize_file_stem(&stem), extension(bake.fmt))
}

/// Project name for `{project}` from the path of a project file: `LongHair_A.fhs.json`
/// → `LongHair_A`.
pub fn project_name(path: &Path) -> String {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let lower = name.to_lowercase();
    let stem = [".fhs.json", ".json"]
        .iter()
        .find(|ext| lower.ends_with(*ext))
        .map_or(name.as_str(), |ext| &name[..name.len() - ext.len()]);
    if stem.is_empty() {
        "Untitled".to_owned()
    } else {
        stem.to_owned()
    }
}

/// 0–1 → 0–255, rounded.
pub fn to_u8(v: f32) -> u8 {
    (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8
}

/// sRGB-encoded value → linear.
pub fn srgb_to_linear(v: f32) -> f32 {
    let v = v.clamp(0.0, 1.0);
    if v <= 0.04045 {
        v / 12.92
    } else {
        ((v + 0.055) / 1.055).powf(2.4)
    }
}

/// Writes one image. PNG and TGA are 8 bit per channel; EXR is 32 bit float and linear:
/// colour is converted from sRGB, data channels are written as they are. EXR has no
/// single-channel variant in the `image` crate, gray is written as RGB.
pub fn write_image(path: &Path, format: BakeFormat, image: &ImageData) -> Result<(), BakeError> {
    let (w, h) = (image.width, image.height);
    let result = match format {
        BakeFormat::Png | BakeFormat::Tga => {
            let bytes: Vec<u8> = image.values.iter().map(|v| to_u8(*v)).collect();
            let color = match image.kind {
                PixelKind::Gray => image::ExtendedColorType::L8,
                PixelKind::Rgb => image::ExtendedColorType::Rgb8,
                PixelKind::Rgba => image::ExtendedColorType::Rgba8,
            };
            if format == BakeFormat::Png {
                image::save_buffer_with_format(path, &bytes, w, h, color, image::ImageFormat::Png)
            } else {
                write_tga(path, &bytes, w, h, color)
            }
        }
        BakeFormat::Exr => {
            let n = image.components();
            let colour = |v: f32| if image.srgb { srgb_to_linear(v) } else { v };
            let (values, color): (Vec<f32>, _) = match image.kind {
                PixelKind::Gray => (
                    image.values.iter().flat_map(|v| [*v; 3]).collect(),
                    image::ExtendedColorType::Rgb32F,
                ),
                PixelKind::Rgb => (
                    image.values.iter().map(|v| colour(*v)).collect(),
                    image::ExtendedColorType::Rgb32F,
                ),
                PixelKind::Rgba => (
                    image
                        .values
                        .chunks_exact(n)
                        // Alpha is never colour.
                        .flat_map(|p| [colour(p[0]), colour(p[1]), colour(p[2]), p[3]])
                        .collect(),
                    image::ExtendedColorType::Rgba32F,
                ),
            };
            image::save_buffer_with_format(
                path,
                bytemuck::cast_slice(&values),
                w,
                h,
                color,
                image::ImageFormat::OpenExr,
            )
        }
    };
    result.map_err(|source| BakeError::Write {
        path: path.to_path_buf(),
        message: source.to_string(),
    })
}

/// TGA without run-length compression. The encoder of the `image` crate lets its runs
/// continue across the end of a scanline, which the TGA 2.0 specification forbids;
/// strict readers (Pillow among them) refuse such files. Plain TGA opens everywhere.
fn write_tga(
    path: &Path,
    bytes: &[u8],
    width: u32,
    height: u32,
    color: image::ExtendedColorType,
) -> image::ImageResult<()> {
    let file = std::io::BufWriter::new(std::fs::File::create(path)?);
    image::codecs::tga::TgaEncoder::new(file)
        .disable_rle()
        .encode(bytes, width, height, color)
}

#[cfg(test)]
mod tests {
    use super::*;
    use fhs_core::BakePacking;

    #[test]
    fn file_names_follow_pattern_suffix_and_format() {
        let mut bake = Bake::default();
        assert_eq!(
            file_name(&bake, "LongHair_A", "ID_01", Channel::Albedo),
            "T_LongHair_A_ID_01_A.png"
        );
        assert_eq!(
            file_name(&bake, "LongHair_A", "ID_01", Channel::RootTip),
            "T_LongHair_A_ID_01_RT.png"
        );
        bake.fmt = BakeFormat::Tga;
        bake.pattern = "{project}_hair{suffix}".into();
        *bake.suffix.get_mut(Channel::Normal) = "_Normal".into();
        assert_eq!(
            file_name(&bake, "Bob", "ID_01", Channel::Normal),
            "Bob_hair_ID_01_Normal.tga"
        );
        bake.fmt = BakeFormat::Exr;
        assert_eq!(
            file_name(&bake, "Bob", "ID_01", Channel::Ao),
            "Bob_hair_ID_01_AO.exr"
        );
        bake.pack = BakePacking::Unreal;
        assert_eq!(
            packed_file_name(&bake, "Bob", "ID_01"),
            "Bob_hair_ID_01_Pack.exr"
        );
        // `MAT-7`: the name of the material ID is part of its file names, in front of the
        // suffix if the pattern does not say where.
        assert_eq!(
            file_name(&bake, "Bob", "Fringe", Channel::Ao),
            "Bob_hair_Fringe_AO.exr"
        );
        assert_eq!(
            packed_file_name(&bake, "Bob", "Fringe"),
            "Bob_hair_Fringe_Pack.exr"
        );
        bake.pattern = "{id}/{project}{suffix}".into();
        assert_eq!(
            file_name(&bake, "Bob", "a/b", Channel::Ao),
            "a_b_Bob_AO.exr",
            "a name cannot leave the folder either"
        );
        // A pattern without placeholders still gives a name (all channels would collide,
        // which the bake reports).
        bake.pattern = "fixed".into();
        assert_eq!(
            file_name(&bake, "Bob", "ID_01", Channel::Ao),
            "fixed_ID_01.exr"
        );
    }

    #[test]
    fn patterns_cannot_leave_the_output_folder() {
        let bake = Bake {
            pattern: "../../{project}/x:{suffix}?".into(),
            ..Bake::default()
        };
        assert_eq!(
            file_name(&bake, "a\\b", "", Channel::Id),
            ".._.._a_b_x__ID_.png"
        );
        assert_eq!(sanitize_file_stem(""), "T_");
        assert_eq!(sanitize_file_stem(" .. "), "T_");
        assert_eq!(sanitize_file_stem("name."), "name");
        assert_eq!(sanitize_file_stem("tab\there"), "tab_here");
    }

    #[test]
    fn project_names_come_from_the_file_name() {
        assert_eq!(
            project_name(Path::new("samples/LongHair_A.fhs.json")),
            "LongHair_A"
        );
        assert_eq!(project_name(Path::new("C:\\x\\Bob.FHS.JSON")), "Bob");
        assert_eq!(project_name(Path::new("plain.json")), "plain");
        assert_eq!(project_name(Path::new("other.txt")), "other.txt");
        assert_eq!(project_name(Path::new("")), "Untitled");
    }

    #[test]
    fn channels_have_the_right_pixel_kind() {
        assert_eq!(pixel_kind(Channel::Albedo), PixelKind::Rgba);
        assert_eq!(pixel_kind(Channel::Normal), PixelKind::Rgb);
        assert_eq!(pixel_kind(Channel::Direction), PixelKind::Rgb);
        for c in [
            Channel::Alpha,
            Channel::Spec,
            Channel::Depth,
            Channel::RootTip,
            Channel::Id,
            Channel::Ao,
        ] {
            assert_eq!(pixel_kind(c), PixelKind::Gray, "{c:?}");
        }
        // Everything that is packed is a single value.
        assert!(PACKED_CHANNELS
            .iter()
            .all(|c| pixel_kind(*c) == PixelKind::Gray));
    }

    #[test]
    fn layers_become_file_pixels() {
        let mut layer = Layer::new(2, 1);
        layer.set_pixel(0, 0, [0.8, 0.4, 0.2, 0.5]);
        layer.set_pixel(1, 0, [0.1, 0.1, 0.1, 0.0]);
        let albedo = ImageData::from_layer(Channel::Albedo, &layer);
        assert_eq!((albedo.kind, albedo.srgb), (PixelKind::Rgba, true));
        assert_eq!(albedo.values, layer.data);
        let alpha = ImageData::from_layer(Channel::Alpha, &layer);
        assert_eq!(alpha.values, [0.5, 0.0], "the alpha map is the coverage");
        let depth = ImageData::from_layer(Channel::Depth, &layer);
        assert_eq!(depth.values, [0.8, 0.1]);
        let normal = ImageData::from_layer(Channel::Normal, &layer);
        assert_eq!(normal.values, [0.8, 0.4, 0.2, 0.1, 0.1, 0.1]);
        assert!(!normal.srgb);
    }

    #[test]
    fn packing_puts_the_planes_into_rgba() {
        let (depth, id, root_tip, ao) = ([0.1, 0.2], [0.3, 0.4], [0.5, 0.6], [0.7, 0.8]);
        let packed = pack(2, 1, [Some(&depth), Some(&id), Some(&root_tip), Some(&ao)]);
        assert_eq!(packed.kind, PixelKind::Rgba);
        assert_eq!(packed.values, [0.1, 0.3, 0.5, 0.7, 0.2, 0.4, 0.6, 0.8]);
        assert!(!packed.srgb);
        // Channels that are switched off: colour planes 0, alpha 1.
        let packed = pack(2, 1, [None, Some(&id), None, None]);
        assert_eq!(packed.values, [0.0, 0.3, 0.0, 1.0, 0.0, 0.4, 0.0, 1.0]);
    }

    #[test]
    fn eight_bit_values_are_rounded_and_clamped() {
        assert_eq!(
            [-1.0, 0.0, 0.5, 1.0, 2.0, f32::NAN].map(to_u8),
            [0, 0, 128, 255, 255, 0]
        );
        assert_eq!(to_u8(43.0 / 255.0), 43);
        assert!((srgb_to_linear(0.5) - 0.214).abs() < 1e-3);
        assert_eq!((srgb_to_linear(0.0), srgb_to_linear(1.0)), (0.0, 1.0));
    }

    #[test]
    fn files_can_be_read_back() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/ap3-tests/export");
        std::fs::create_dir_all(&dir).unwrap();
        let image = ImageData {
            width: 2,
            height: 2,
            kind: PixelKind::Rgba,
            values: vec![
                1.0, 0.0, 0.0, 1.0, 0.0, 1.0, 0.0, 0.5, 0.0, 0.0, 1.0, 0.0, 0.5, 0.5, 0.5, 1.0,
            ],
            srgb: true,
        };
        for format in [BakeFormat::Png, BakeFormat::Tga, BakeFormat::Exr] {
            let path = dir.join(format!("rgba.{}", extension(format)));
            write_image(&path, format, &image).unwrap();
            let read = image::open(&path).unwrap().into_rgba32f();
            assert_eq!((read.width(), read.height()), (2, 2));
            let p = read.get_pixel(1, 0).0;
            assert!(
                (p[1] - 1.0).abs() < 1e-3 && (p[3] - 0.5).abs() < 3e-3,
                "{format:?}"
            );
            // EXR holds linear colour, the 8 bit formats the encoded value.
            let gray = read.get_pixel(1, 1).0[0];
            let expected = if format == BakeFormat::Exr {
                0.214
            } else {
                0.5
            };
            assert!((gray - expected).abs() < 3e-3, "{format:?}: {gray}");
        }
        let gray = ImageData {
            width: 2,
            height: 1,
            kind: PixelKind::Gray,
            values: vec![0.25, 1.0],
            srgb: false,
        };
        for format in [BakeFormat::Png, BakeFormat::Tga, BakeFormat::Exr] {
            let path = dir.join(format!("gray.{}", extension(format)));
            write_image(&path, format, &gray).unwrap();
            let read = image::open(&path).unwrap().into_rgba32f();
            assert!(
                (read.get_pixel(0, 0).0[0] - 0.25).abs() < 3e-3,
                "{format:?}"
            );
        }
    }

    /// Long runs of one value (the usual case in a hair texture) must not make the TGA
    /// one that strict readers refuse: it is written without run-length compression.
    #[test]
    fn tga_files_are_written_uncompressed() {
        // Inside the project, like the other tests that write files.
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/ap3-tests/export");
        std::fs::create_dir_all(&dir).unwrap();
        for (kind, n, image_type) in [
            (PixelKind::Gray, 1, 3u8),
            (PixelKind::Rgb, 3, 2),
            (PixelKind::Rgba, 4, 2),
        ] {
            let image = ImageData {
                width: 64,
                height: 8,
                kind,
                values: vec![0.5; 64 * 8 * n],
                srgb: false,
            };
            let path = dir.join(format!("flat{n}.tga"));
            write_image(&path, BakeFormat::Tga, &image).unwrap();
            let bytes = std::fs::read(&path).unwrap();
            // Header field 3 is the image type: 2 = true colour, 3 = gray, 10 / 11 = RLE.
            assert_eq!(bytes[2], image_type, "{kind:?}");
            assert!(bytes.len() >= 18 + 64 * 8 * n, "{kind:?}: {}", bytes.len());
            let read = image::open(&path).unwrap().into_rgba8();
            assert_eq!(read.get_pixel(63, 7).0[0], 128);
        }
    }
}
