//! Where the document lies in a render target.

/// Document space → clip space: `clip = doc * scale + offset`.
///
/// Document units are the same in x and y (short side = 1), and y points down; clip space has
/// y up, so `scale[1]` is negative.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DocMapping {
    pub scale: [f32; 2],
    pub offset: [f32; 2],
}

impl DocMapping {
    /// From the transform of the mesh UV overlay (`UvOverlay::transform`,
    /// `[sx, sy, ox, oy]` with `clip = uv * s + o`): UV 0–1 spans the whole document, so the
    /// same array places the strands exactly under the mesh UVs.
    pub fn from_uv_transform(transform: [f32; 4], doc_size: [f64; 2]) -> Self {
        let [sx, sy, ox, oy] = transform;
        let w = (doc_size[0] as f32).max(1e-6);
        let h = (doc_size[1] as f32).max(1e-6);
        Self {
            scale: [sx / w, sy / h],
            offset: [ox, oy],
        }
    }

    /// The whole document fills the target.
    pub fn whole_document(doc_size: [f64; 2]) -> Self {
        Self::from_uv_transform([2.0, -2.0, -1.0, 1.0], doc_size)
    }

    /// A pixel rectangle of the document image fills the target: the document is `image`
    /// pixels large as a whole, the target shows the rectangle that starts at `origin`
    /// (may be negative: a margin around the image) and is `size` pixels large.
    pub fn region(doc_size: [f64; 2], image: [u32; 2], origin: [i64; 2], size: [u32; 2]) -> Self {
        let ppu_x = f64::from(image[0]) / doc_size[0].max(1e-9);
        let ppu_y = f64::from(image[1]) / doc_size[1].max(1e-9);
        let (w, h) = (f64::from(size[0].max(1)), f64::from(size[1].max(1)));
        Self {
            scale: [(2.0 * ppu_x / w) as f32, (-2.0 * ppu_y / h) as f32],
            offset: [
                (-2.0 * origin[0] as f64 / w - 1.0) as f32,
                (1.0 + 2.0 * origin[1] as f64 / h) as f32,
            ],
        }
    }

    /// Pixels per document unit in a target of the given size.
    pub fn pixels_per_unit(&self, target: [u32; 2]) -> f32 {
        // x and y agree for every mapping the program builds; the larger one keeps thin hair
        // from getting wider than intended if a caller passes a stretched view.
        let x = self.scale[0].abs() * target[0] as f32 * 0.5;
        let y = self.scale[1].abs() * target[1] as f32 * 0.5;
        x.max(y).max(1e-6)
    }

    /// Clip position of a document point.
    pub fn apply(&self, doc: [f32; 2]) -> [f32; 2] {
        [
            doc[0] * self.scale[0] + self.offset[0],
            doc[1] * self.scale[1] + self.offset[1],
        ]
    }

    /// Pixel position (y down) of a document point in a target of the given size.
    pub fn to_pixels(&self, doc: [f32; 2], target: [u32; 2]) -> [f32; 2] {
        let [x, y] = self.apply(doc);
        [
            (x + 1.0) * 0.5 * target[0] as f32,
            (1.0 - y) * 0.5 * target[1] as f32,
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::uv_space::UvOverlay;
    use glam::Vec2;

    fn close(a: [f32; 2], b: [f32; 2]) -> bool {
        (a[0] - b[0]).abs() < 1e-3 && (a[1] - b[1]).abs() < 1e-3
    }

    #[test]
    fn whole_document_maps_the_corners_to_the_target_corners() {
        let m = DocMapping::whole_document([2.0, 1.0]);
        let size = [1024, 512];
        assert!(close(m.to_pixels([0.0, 0.0], size), [0.0, 0.0]));
        assert!(close(m.to_pixels([2.0, 1.0], size), [1024.0, 512.0]));
        assert!(close(m.to_pixels([0.5, 0.25], size), [256.0, 128.0]));
        assert!((m.pixels_per_unit(size) - 512.0).abs() < 1e-3);
    }

    #[test]
    fn uv_transform_places_strands_under_the_mesh_uvs() {
        // The editor: UV (0, 0) at (150, 90), one UV unit is 640 x 320 points (a 2:1 document).
        let size = Vec2::new(1200.0, 800.0);
        let transform =
            UvOverlay::clip_transform(Vec2::new(150.0, 90.0), Vec2::new(640.0, 320.0), size);
        let m = DocMapping::from_uv_transform(transform, [2.0, 1.0]);
        let target = [1200, 800];
        // Document (1, 0.5) is UV (0.5, 0.5).
        assert!(close(m.to_pixels([1.0, 0.5], target), [470.0, 250.0]));
        assert!(close(m.to_pixels([0.0, 0.0], target), [150.0, 90.0]));
        assert!((m.pixels_per_unit(target) - 320.0).abs() < 1e-2);
    }

    #[test]
    fn a_region_is_a_window_into_the_document_image() {
        let doc = [2.0, 1.0];
        let image = [4096, 2048];
        // The whole image as one region equals the whole-document mapping.
        let all = DocMapping::region(doc, image, [0, 0], image);
        let whole = DocMapping::whole_document(doc);
        assert!(close(all.scale, whole.scale) && close(all.offset, whole.offset));
        // A tile with a margin: image pixel (1000, 500) lands at (1000 - 990, 500 - 480).
        let tile = DocMapping::region(doc, image, [990, 480], [512, 256]);
        let unit = 1.0 / 2048.0;
        assert!(close(
            tile.to_pixels([1000.0 * unit, 500.0 * unit], [512, 256]),
            [10.0, 20.0]
        ));
        // A negative origin is a margin left of and above the image.
        let margin = DocMapping::region(doc, image, [-16, -16], [512, 256]);
        assert!(close(
            margin.to_pixels([0.0, 0.0], [512, 256]),
            [16.0, 16.0]
        ));
        assert!((tile.pixels_per_unit([512, 256]) - 2048.0).abs() < 1e-2);
    }
}
