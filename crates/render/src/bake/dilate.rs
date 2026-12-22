//! CPU post-processing of a baked channel: dividing the coverage out and the padding
//! (dilation) around the hair.
//!
//! The GPU delivers "value × coverage" and the coverage. A texture file wants the plain
//! value: where a hair covers a pixel only partly, the pixel still has to carry the full
//! colour of the hair, or mip-mapping and bilinear filtering pull the background colour into
//! the hair edge. The padding continues the values a few pixels beyond the hair for the same
//! reason (`BAKE-2`). The alpha channel is the coverage and is never padded.

/// Coverage below this counts as "no hair": too little to divide by.
pub const MIN_COVERAGE: f32 = 1.0 / 1024.0;

/// An RGBA `f32` image. After [`Layer::unpremultiply`]: rgb = value, a = coverage.
#[derive(Debug, Clone, PartialEq)]
pub struct Layer {
    pub width: u32,
    pub height: u32,
    /// `width * height * 4` values, rows top to bottom.
    pub data: Vec<f32>,
}

impl Layer {
    pub fn new(width: u32, height: u32) -> Self {
        Self {
            width,
            height,
            data: vec![0.0; width as usize * height as usize * 4],
        }
    }

    pub fn pixel(&self, x: u32, y: u32) -> [f32; 4] {
        let i = (y as usize * self.width as usize + x as usize) * 4;
        [
            self.data[i],
            self.data[i + 1],
            self.data[i + 2],
            self.data[i + 3],
        ]
    }

    pub fn set_pixel(&mut self, x: u32, y: u32, value: [f32; 4]) {
        let i = (y as usize * self.width as usize + x as usize) * 4;
        self.data[i..i + 4].copy_from_slice(&value);
    }

    /// Copies a block of RGBA rows (a rendered tile) to `(x, y)`.
    pub fn blit(&mut self, x: u32, y: u32, width: u32, height: u32, rows: &[f32]) {
        let row_len = width as usize * 4;
        for (j, row) in rows.chunks_exact(row_len).take(height as usize).enumerate() {
            let start = ((y as usize + j) * self.width as usize + x as usize) * 4;
            self.data[start..start + row_len].copy_from_slice(row);
        }
    }

    /// "Value × coverage" → value. Returns which pixels carry a value (1) and which are
    /// empty (0); empty pixels become black with coverage 0.
    pub fn unpremultiply(&mut self) -> Vec<u8> {
        let mut valid = vec![0u8; self.width as usize * self.height as usize];
        for (pixel, valid) in self.data.chunks_exact_mut(4).zip(&mut valid) {
            let a = pixel[3];
            if a >= MIN_COVERAGE {
                for c in &mut pixel[..3] {
                    *c /= a;
                }
                pixel[3] = a.min(1.0);
                *valid = 1;
            } else {
                pixel.copy_from_slice(&[0.0; 4]);
            }
        }
        valid
    }

    /// Continues the values `padding` pixels into the empty area. Each ring of new pixels
    /// takes the mean of its neighbours that already have a value, so colours run outwards
    /// from the hair without mixing with the background. Coverage stays untouched. `valid`
    /// is updated: padded pixels count as carrying a value afterwards.
    pub fn dilate(&mut self, valid: &mut [u8], padding: u32) {
        let (w, h) = (self.width as usize, self.height as usize);
        if padding == 0 || w == 0 || h == 0 {
            return;
        }
        const NEIGHBOURS: [(isize, isize); 8] = [
            (-1, -1),
            (0, -1),
            (1, -1),
            (-1, 0),
            (1, 0),
            (-1, 1),
            (0, 1),
            (1, 1),
        ];
        let neighbours = |index: usize| {
            let (x, y) = ((index % w) as isize, (index / w) as isize);
            NEIGHBOURS.iter().filter_map(move |(dx, dy)| {
                let (nx, ny) = (x + dx, y + dy);
                (nx >= 0 && ny >= 0 && (nx as usize) < w && (ny as usize) < h)
                    .then(|| ny as usize * w + nx as usize)
            })
        };

        // 0 = empty, 1 = has a value, 2 = in the ring that is being filled.
        let mut ring: Vec<usize> = (0..w * h)
            .filter(|&i| valid[i] == 0 && neighbours(i).any(|n| valid[n] == 1))
            .collect();
        for &i in &ring {
            valid[i] = 2;
        }
        for _ in 0..padding {
            if ring.is_empty() {
                break;
            }
            let colours: Vec<[f32; 3]> = ring
                .iter()
                .map(|&i| {
                    let mut sum = [0.0f32; 3];
                    let mut count = 0.0f32;
                    for n in neighbours(i).filter(|&n| valid[n] == 1) {
                        for (s, v) in sum.iter_mut().zip(&self.data[n * 4..n * 4 + 3]) {
                            *s += v;
                        }
                        count += 1.0;
                    }
                    sum.map(|s| s / count.max(1.0))
                })
                .collect();
            for (&i, colour) in ring.iter().zip(&colours) {
                self.data[i * 4..i * 4 + 3].copy_from_slice(colour);
            }
            for &i in &ring {
                valid[i] = 1;
            }
            let mut next = Vec::new();
            for &i in &ring {
                for n in neighbours(i) {
                    if valid[n] == 0 {
                        valid[n] = 2;
                        next.push(n);
                    }
                }
            }
            ring = next;
        }
        // Pixels queued for a ring beyond the padding stay empty.
        for &i in &ring {
            valid[i] = 0;
        }
    }

    /// Gives every pixel without a value the colour `background` (the neutral value of the
    /// channel: flat normal, black, …).
    pub fn fill_background(&mut self, valid: &[u8], background: [f32; 3]) {
        for (pixel, valid) in self.data.chunks_exact_mut(4).zip(valid) {
            if *valid == 0 {
                pixel[..3].copy_from_slice(&background);
            }
        }
    }

    /// The picture a viewer sees when the values are shown through their coverage on
    /// `background`: `value * a + background * (1 - a)`. This is what the UV work area
    /// displays, and the yardstick for "bake and viewport show the same" (`BAKE-4`).
    pub fn composited(&self, background: [f32; 3]) -> Vec<[f32; 3]> {
        self.data
            .chunks_exact(4)
            .map(|p| {
                let a = p[3];
                [0, 1, 2].map(|c| p[c] * a + background[c] * (1.0 - a))
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn layer_with(width: u32, height: u32, pixels: &[(u32, u32, [f32; 4])]) -> Layer {
        let mut layer = Layer::new(width, height);
        for (x, y, value) in pixels {
            layer.set_pixel(*x, *y, *value);
        }
        layer
    }

    #[test]
    fn coverage_is_divided_out() {
        let mut layer = layer_with(
            3,
            1,
            &[
                (0, 0, [0.2, 0.1, 0.05, 0.25]),
                (1, 0, [0.5, 0.5, 0.5, 1.0]),
                // Too little coverage to carry a colour.
                (2, 0, [0.0001, 0.0, 0.0, 0.0002]),
            ],
        );
        let valid = layer.unpremultiply();
        assert_eq!(valid, [1, 1, 0]);
        let p = layer.pixel(0, 0);
        assert!(
            (p[0] - 0.8).abs() < 1e-6 && (p[1] - 0.4).abs() < 1e-6 && (p[2] - 0.2).abs() < 1e-6
        );
        assert_eq!(p[3], 0.25, "coverage stays");
        assert_eq!(layer.pixel(1, 0), [0.5, 0.5, 0.5, 1.0]);
        assert_eq!(layer.pixel(2, 0), [0.0; 4]);
    }

    #[test]
    fn padding_grows_ring_by_ring() {
        // One red pixel in the middle of a 9 x 9 image.
        let mut layer = layer_with(9, 9, &[(4, 4, [1.0, 0.0, 0.0, 1.0])]);
        let mut valid = layer.unpremultiply();
        layer.dilate(&mut valid, 2);
        for y in 0..9u32 {
            for x in 0..9u32 {
                let distance = (x as i32 - 4).abs().max((y as i32 - 4).abs());
                let p = layer.pixel(x, y);
                if distance <= 2 {
                    assert_eq!(&p[..3], &[1.0, 0.0, 0.0], "({x}, {y})");
                    assert_eq!(valid[(y * 9 + x) as usize], 1);
                } else {
                    assert_eq!(&p[..3], &[0.0; 3], "({x}, {y})");
                    assert_eq!(valid[(y * 9 + x) as usize], 0);
                }
                // Coverage is never padded.
                assert_eq!(p[3], if distance == 0 { 1.0 } else { 0.0 });
            }
        }
    }

    #[test]
    fn padding_takes_the_mean_of_the_neighbours_with_a_value() {
        // Red on the left, blue on the right, one empty column between them.
        let mut layer = layer_with(
            3,
            1,
            &[(0, 0, [1.0, 0.0, 0.0, 1.0]), (2, 0, [0.0, 0.0, 1.0, 1.0])],
        );
        let mut valid = layer.unpremultiply();
        layer.dilate(&mut valid, 4);
        assert_eq!(layer.pixel(1, 0), [0.5, 0.0, 0.5, 0.0]);
        assert_eq!(valid, [1, 1, 1]);
    }

    #[test]
    fn zero_padding_and_empty_images_change_nothing() {
        let mut layer = layer_with(4, 4, &[(1, 1, [0.3, 0.3, 0.3, 0.5])]);
        let mut valid = layer.unpremultiply();
        let before = layer.clone();
        layer.dilate(&mut valid, 0);
        assert_eq!(layer, before);
        let mut empty = Layer::new(4, 4);
        let mut valid = empty.unpremultiply();
        empty.dilate(&mut valid, 8);
        assert!(empty.data.iter().all(|v| *v == 0.0));
        assert!(valid.iter().all(|v| *v == 0));
        let mut none = Layer::new(0, 0);
        let mut valid = none.unpremultiply();
        none.dilate(&mut valid, 8);
    }

    #[test]
    fn padding_reaches_the_image_border_without_wrapping() {
        let mut layer = layer_with(4, 2, &[(0, 0, [0.0, 1.0, 0.0, 1.0])]);
        let mut valid = layer.unpremultiply();
        layer.dilate(&mut valid, 1);
        assert_eq!(valid, [1, 1, 0, 0, 1, 1, 0, 0]);
        // The pixel at the right end of the row above is not a neighbour of the left end.
        assert_eq!(layer.pixel(3, 0)[1], 0.0);
    }

    #[test]
    fn background_fills_only_what_has_no_value() {
        let mut layer = layer_with(3, 1, &[(0, 0, [0.9, 0.2, 0.1, 1.0])]);
        let mut valid = layer.unpremultiply();
        layer.dilate(&mut valid, 1);
        layer.fill_background(&valid, [0.5, 0.5, 1.0]);
        assert_eq!(&layer.pixel(0, 0)[..3], &[0.9, 0.2, 0.1]);
        assert_eq!(&layer.pixel(1, 0)[..3], &[0.9, 0.2, 0.1], "padded");
        assert_eq!(layer.pixel(2, 0), [0.5, 0.5, 1.0, 0.0]);
    }

    #[test]
    fn tiles_are_copied_to_their_place() {
        let mut layer = Layer::new(4, 3);
        let tile: Vec<f32> = (0..2 * 2 * 4).map(|i| i as f32).collect();
        layer.blit(2, 1, 2, 2, &tile);
        assert_eq!(layer.pixel(2, 1), [0.0, 1.0, 2.0, 3.0]);
        assert_eq!(layer.pixel(3, 2), [12.0, 13.0, 14.0, 15.0]);
        assert_eq!(layer.pixel(1, 1), [0.0; 4]);
    }

    #[test]
    fn compositing_shows_the_value_through_its_coverage() {
        let layer = layer_with(2, 1, &[(0, 0, [1.0, 0.5, 0.0, 0.5])]);
        let shown = layer.composited([0.0, 0.0, 1.0]);
        assert_eq!(shown[0], [0.5, 0.25, 0.5]);
        assert_eq!(shown[1], [0.0, 0.0, 1.0]);
    }
}
