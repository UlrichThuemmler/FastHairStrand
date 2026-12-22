//! Sizes of a bake: texture size, supersampling and the tiles it is rendered in.

use fhs_core::Material;

/// Largest edge of a render target in supersampled pixels, margins included. Larger bakes are
/// split into tiles: 8192 px with 4× supersampling would otherwise need a 32768 px target,
/// far beyond what a device offers, and gigabytes of MSAA memory.
pub const MAX_RENDER_EDGE: u32 = 4096;
/// Resolutions outside this range are clamped (the UI offers 512–8192, spec `BAKE-2`).
pub const MIN_RESOLUTION: u32 = 16;
pub const MAX_RESOLUTION: u32 = 16384;
/// Smallest tile edge in output pixels, whatever the margin.
const MIN_TILE_EDGE: u32 = 64;

/// Texture size in pixels: `res` is the long side, the aspect comes from the layout of the
/// material ID.
pub fn bake_size(material: &Material, res: u32) -> [u32; 2] {
    material.texture_size(res.clamp(MIN_RESOLUTION, MAX_RESOLUTION))
}

/// The supersampling factors the renderer offers are 1, 2 and 4 (spec `BAKE-2`); any other
/// number from a file becomes the next lower one.
pub fn supersampling(requested: u32) -> u32 {
    match requested {
        0 | 1 => 1,
        2 | 3 => 2,
        _ => 4,
    }
}

/// A rectangle of the output image, in pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Tile {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

/// How a bake is split up.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BakePlan {
    /// Size of the finished texture.
    pub size: [u32; 2],
    pub supersampling: u32,
    /// Pixels rendered around every tile and thrown away: what a filter that looks at the
    /// neighbourhood (ambient occlusion) needs to see across the tile border.
    pub margin: u32,
    /// Size of the render target in output pixels, the same for every tile (margin
    /// included), so that all tiles share one set of targets.
    pub target: [u32; 2],
    pub tiles: Vec<Tile>,
}

impl BakePlan {
    /// `max_target` is the largest texture edge of the device.
    pub fn new(size: [u32; 2], supersampling: u32, margin: u32, max_target: u32) -> Self {
        let ss = supersampling.max(1);
        let limit = (MAX_RENDER_EDGE.min(max_target.max(1)) / ss).max(1);
        // The margin may not eat the whole target.
        let margin = margin.min(limit.saturating_sub(MIN_TILE_EDGE.min(limit)) / 2);
        let edge = (limit - 2 * margin).max(1);
        let tile_w = edge.min(size[0].max(1));
        let tile_h = edge.min(size[1].max(1));
        let mut tiles = Vec::new();
        let mut y = 0;
        while y < size[1] {
            let height = tile_h.min(size[1] - y);
            let mut x = 0;
            while x < size[0] {
                let width = tile_w.min(size[0] - x);
                tiles.push(Tile {
                    x,
                    y,
                    width,
                    height,
                });
                x += width;
            }
            y += height;
        }
        Self {
            size,
            supersampling: ss,
            margin,
            target: [tile_w + 2 * margin, tile_h + 2 * margin],
            tiles,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use fhs_core::Orient;

    fn doc(ratio: f64, orient: Orient) -> Material {
        Material {
            ratio,
            orient,
            ..Material::default()
        }
    }

    #[test]
    fn size_follows_ratio_and_orientation() {
        assert_eq!(bake_size(&doc(2.0, Orient::Horizontal), 4096), [4096, 2048]);
        assert_eq!(bake_size(&doc(2.0, Orient::Vertical), 4096), [2048, 4096]);
        assert_eq!(bake_size(&doc(1.0, Orient::Horizontal), 512), [512, 512]);
        assert_eq!(bake_size(&doc(8.0, Orient::Horizontal), 8192), [8192, 1024]);
        assert_eq!(bake_size(&doc(4.0, Orient::Vertical), 1024), [256, 1024]);
        // Nonsense from a file does not produce a zero-sized or gigantic texture.
        assert_eq!(bake_size(&doc(2.0, Orient::Horizontal), 0), [16, 8]);
        assert_eq!(
            bake_size(&doc(1.0, Orient::Horizontal), 1_000_000),
            [16384, 16384]
        );
    }

    #[test]
    fn supersampling_is_one_two_or_four() {
        assert_eq!(
            [0, 1, 2, 3, 4, 8, 100].map(supersampling),
            [1, 1, 2, 2, 4, 4, 4]
        );
    }

    fn assert_covers(plan: &BakePlan) {
        // Every pixel belongs to exactly one tile.
        let area: u64 = plan
            .tiles
            .iter()
            .map(|t| u64::from(t.width) * u64::from(t.height))
            .sum();
        assert_eq!(area, u64::from(plan.size[0]) * u64::from(plan.size[1]));
        for (i, a) in plan.tiles.iter().enumerate() {
            assert!(a.width > 0 && a.height > 0);
            assert!(a.x + a.width <= plan.size[0] && a.y + a.height <= plan.size[1]);
            for b in &plan.tiles[i + 1..] {
                let apart = a.x + a.width <= b.x
                    || b.x + b.width <= a.x
                    || a.y + a.height <= b.y
                    || b.y + b.height <= a.y;
                assert!(apart, "{a:?} overlaps {b:?}");
            }
            // The tile fits the shared target, margin on both sides.
            assert!(a.width + 2 * plan.margin <= plan.target[0]);
            assert!(a.height + 2 * plan.margin <= plan.target[1]);
        }
        let ss = plan.supersampling;
        assert!(plan.target[0] * ss <= MAX_RENDER_EDGE && plan.target[1] * ss <= MAX_RENDER_EDGE);
    }

    #[test]
    fn small_bakes_are_one_tile() {
        let plan = BakePlan::new([2048, 1024], 2, 0, 8192);
        assert_eq!(plan.tiles.len(), 1);
        assert_eq!(plan.target, [2048, 1024]);
        assert_covers(&plan);
    }

    #[test]
    fn large_bakes_are_split() {
        let plan = BakePlan::new([8192, 8192], 4, 0, 8192);
        assert_eq!(plan.tiles.len(), 64, "1024 px tiles");
        assert_covers(&plan);
        // With a margin the tiles shrink so that the target keeps its size.
        let plan = BakePlan::new([8192, 4096], 4, 100, 8192);
        assert_eq!(plan.margin, 100);
        assert_eq!(plan.target, [1024, 1024]);
        assert_eq!(plan.tiles[0].width, 824);
        assert_covers(&plan);
        // Sizes that are not a multiple of the tile edge.
        let plan = BakePlan::new([5000, 700], 2, 16, 8192);
        assert_covers(&plan);
        assert_eq!(plan.target[1], 700 + 32);
    }

    #[test]
    fn a_weak_device_gets_smaller_tiles() {
        let plan = BakePlan::new([4096, 4096], 2, 0, 2048);
        assert_eq!(plan.target, [1024, 1024]);
        assert_eq!(plan.tiles.len(), 16);
        assert_covers(&BakePlan::new([4096, 2048], 4, 500, 1024));
    }
}
