//! Mip chains for the hair maps.
//!
//! The maps hold **premultiplied** values: "value × coverage" in the colour channels and the
//! coverage itself in one alpha channel. That makes an ordinary box filter the right filter
//! for hair: a texel of a smaller level is the coverage-weighted mean of the hair it covers,
//! and its coverage is the mean coverage. Dividing by the coverage in the shader gives the
//! colour of the hair, never a mix with the empty background, so distant hair does not turn
//! dark; and because the coverage is averaged and not thresholded, it does not thin out.
//!
//! The functions in the first half work on CPU buffers: they define the filter and are what
//! the tests check the GPU against. [`MipGenerator`] is the same filter as a render pass
//! (`shaders/maps.wgsl`, `fs_downsample`).

/// Number of mip levels of a full chain down to 1 × 1.
pub fn mip_level_count(size: [u32; 2]) -> u32 {
    let longest = size[0].max(size[1]).max(1);
    32 - longest.leading_zeros()
}

/// Size of a mip level: every level halves, rounded down, never below one texel.
pub fn mip_size(size: [u32; 2], level: u32) -> [u32; 2] {
    let shrink = |v: u32| v.checked_shr(level).unwrap_or(0).max(1);
    [shrink(size[0]), shrink(size[1])]
}

/// Most source texels one target texel reads along one axis.
///
/// Halving an odd size makes a target texel cover between two and three source texels, of
/// which up to three are touched, plus one as a reserve against rounding in the shader.
pub const FOOTPRINT_TAPS: usize = 4;

/// Which source texels the target texel `index` covers along one axis, and how much of each:
/// the first texel and the weights of it and its successors. The weights sum to 1.
///
/// The target texel covers the source interval `[index, index + 1) · src / dst`; a weight is
/// the covered part of a source texel. This is an exact box filter for every size, also the
/// odd ones, where simply averaging 2 × 2 texels would drop a row or a column.
pub fn footprint(index: u32, src: u32, dst: u32) -> (u32, [f32; FOOTPRINT_TAPS]) {
    let (src, dst) = (src.max(1), dst.max(1));
    let ratio = f64::from(src) / f64::from(dst);
    let start = f64::from(index) * ratio;
    let end = start + ratio;
    let first = start.floor();
    let mut weights = [0.0; FOOTPRINT_TAPS];
    for (k, weight) in weights.iter_mut().enumerate() {
        let texel = first + k as f64;
        *weight = ((end.min(texel + 1.0) - start.max(texel)).max(0.0) / ratio) as f32;
    }
    (first as u32, weights)
}

/// The next smaller mip level of an RGBA image with premultiplied values (four `f32` per
/// texel, rows from the top). Returns the pixels and their size.
pub fn downsample(src: &[f32], size: [u32; 2]) -> (Vec<f32>, [u32; 2]) {
    let dst_size = mip_size(size, 1);
    let (sw, sh) = (size[0] as usize, size[1] as usize);
    let mut out = Vec::with_capacity(dst_size[0] as usize * dst_size[1] as usize * 4);
    for y in 0..dst_size[1] {
        let (first_y, wy) = footprint(y, size[1], dst_size[1]);
        for x in 0..dst_size[0] {
            let (first_x, wx) = footprint(x, size[0], dst_size[0]);
            let mut sum = [0.0f32; 4];
            for (j, wy) in wy.iter().enumerate() {
                for (i, wx) in wx.iter().enumerate() {
                    let weight = wx * wy;
                    if weight <= 0.0 {
                        continue;
                    }
                    let sx = (first_x as usize + i).min(sw.saturating_sub(1));
                    let sy = (first_y as usize + j).min(sh.saturating_sub(1));
                    let at = (sy * sw + sx) * 4;
                    for (c, value) in sum.iter_mut().enumerate() {
                        *value += src.get(at + c).copied().unwrap_or(0.0) * weight;
                    }
                }
            }
            out.extend_from_slice(&sum);
        }
    }
    (out, dst_size)
}

/// The whole chain: level 0 is `base`, every further level the [`downsample`] of the one
/// before, down to 1 × 1.
pub fn build_chain(base: Vec<f32>, size: [u32; 2]) -> Vec<(Vec<f32>, [u32; 2])> {
    let mut chain = vec![(base, size)];
    for _ in 1..mip_level_count(size) {
        let (pixels, size) = &chain[chain.len() - 1];
        let next = downsample(pixels, *size);
        chain.push(next);
    }
    chain
}

/// Divides the coverage out of a premultiplied texel, as the hair shader does after
/// sampling. Without coverage there is no value: the result is all zero.
pub fn unpremultiply(texel: [f32; 4]) -> [f32; 4] {
    let a = texel[3];
    if a <= 1e-6 {
        return [0.0; 4];
    }
    [texel[0] / a, texel[1] / a, texel[2] / a, a]
}

/// sRGB transfer function, encoded → linear, as the GPU applies it to `Rgba8UnormSrgb`.
pub fn srgb_to_linear(c: f32) -> f32 {
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

/// sRGB transfer function, linear → encoded.
pub fn linear_to_srgb(c: f32) -> f32 {
    if c <= 0.003_130_8 {
        c * 12.92
    } else {
        1.055 * c.powf(1.0 / 2.4) - 0.055
    }
}

/// Views and bind groups to fill the mip levels of one texture.
pub(crate) struct MipChain {
    format: wgpu::TextureFormat,
    /// One view per level, each a render target for its level.
    levels: Vec<wgpu::TextureView>,
    /// `sources[i]` binds level `i` as the input for level `i + 1`.
    sources: Vec<wgpu::BindGroup>,
}

impl MipChain {
    /// View of level 0 only, the target of the passes that fill the texture.
    pub(crate) fn base(&self) -> &wgpu::TextureView {
        &self.levels[0]
    }

    pub(crate) fn level_count(&self) -> u32 {
        self.levels.len() as u32
    }
}

/// Fills the mip levels of a texture on the GPU with the box filter of [`downsample`].
pub(crate) struct MipGenerator {
    layout: wgpu::BindGroupLayout,
    /// One pipeline per target format.
    pipelines: Vec<(wgpu::TextureFormat, wgpu::RenderPipeline)>,
}

impl MipGenerator {
    pub(crate) fn new(
        device: &wgpu::Device,
        shader: &wgpu::ShaderModule,
        formats: &[wgpu::TextureFormat],
    ) -> Self {
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("hair mip layout"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: true },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            }],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("hair mip pipeline layout"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pipelines = formats
            .iter()
            .map(|&format| {
                let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                    label: Some("hair mip pipeline"),
                    layout: Some(&pipeline_layout),
                    vertex: wgpu::VertexState {
                        module: shader,
                        entry_point: Some("vs_fullscreen"),
                        buffers: &[],
                        compilation_options: Default::default(),
                    },
                    fragment: Some(wgpu::FragmentState {
                        module: shader,
                        entry_point: Some("fs_downsample"),
                        targets: &[Some(wgpu::ColorTargetState {
                            format,
                            blend: None,
                            write_mask: wgpu::ColorWrites::ALL,
                        })],
                        compilation_options: Default::default(),
                    }),
                    primitive: wgpu::PrimitiveState::default(),
                    depth_stencil: None,
                    multisample: Default::default(),
                    multiview_mask: None,
                    cache: None,
                });
                (format, pipeline)
            })
            .collect();
        Self { layout, pipelines }
    }

    /// The layout of the single-texture bind group; the passes that fill level 0 read their
    /// source through the same layout.
    pub(crate) fn layout(&self) -> &wgpu::BindGroupLayout {
        &self.layout
    }

    /// Prepares the views of a texture that was created with a full mip chain and the usages
    /// `RENDER_ATTACHMENT | TEXTURE_BINDING`.
    pub(crate) fn chain(&self, device: &wgpu::Device, texture: &wgpu::Texture) -> MipChain {
        let levels: Vec<wgpu::TextureView> = (0..texture.mip_level_count())
            .map(|level| {
                texture.create_view(&wgpu::TextureViewDescriptor {
                    label: Some("hair map level"),
                    base_mip_level: level,
                    mip_level_count: Some(1),
                    ..Default::default()
                })
            })
            .collect();
        let sources = levels
            .iter()
            .take(levels.len().saturating_sub(1))
            .map(|view| {
                device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("hair mip source"),
                    layout: &self.layout,
                    entries: &[wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(view),
                    }],
                })
            })
            .collect();
        MipChain {
            format: texture.format(),
            levels,
            sources,
        }
    }

    /// Encodes one pass per level, each reading the level before it.
    pub(crate) fn generate(&self, encoder: &mut wgpu::CommandEncoder, chain: &MipChain) {
        let Some((_, pipeline)) = self.pipelines.iter().find(|(f, _)| *f == chain.format) else {
            log::error!("no mip pipeline for {:?}", chain.format);
            return;
        };
        for (source, target) in chain.sources.iter().zip(chain.levels.iter().skip(1)) {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("hair mip pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: target,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                ..Default::default()
            });
            pass.set_pipeline(pipeline);
            pass.set_bind_group(0, source, &[]);
            pass.draw(0..3, 0..1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn level_counts_and_sizes_follow_the_gpu_rule() {
        assert_eq!(mip_level_count([1, 1]), 1);
        assert_eq!(mip_level_count([2, 1]), 2);
        assert_eq!(mip_level_count([2048, 1024]), 12);
        assert_eq!(mip_level_count([1000, 500]), 10);
        assert_eq!(mip_level_count([256, 2048]), 12);
        assert_eq!(
            mip_level_count([0, 0]),
            1,
            "an empty size counts as one texel"
        );

        assert_eq!(mip_size([2048, 1024], 0), [2048, 1024]);
        assert_eq!(mip_size([2048, 1024], 1), [1024, 512]);
        assert_eq!(mip_size([2048, 1024], 11), [1, 1]);
        assert_eq!(mip_size([1000, 500], 3), [125, 62]);
        assert_eq!(mip_size([1000, 500], 4), [62, 31]);
        assert_eq!(mip_size([5, 3], 1), [2, 1]);
        assert_eq!(mip_size([5, 3], 40), [1, 1], "far beyond the chain");

        // The last level of every chain is one texel.
        for size in [[2048, 1024], [1000, 500], [7, 3], [1, 9], [2048, 256]] {
            let last = mip_level_count(size) - 1;
            assert_eq!(mip_size(size, last), [1, 1], "{size:?}");
            if last > 0 {
                assert_ne!(mip_size(size, last - 1), [1, 1], "{size:?}");
            }
        }
    }

    #[test]
    fn footprints_cover_the_source_exactly_once() {
        for (src, dst) in [(8, 4), (7, 3), (5, 2), (3, 1), (2, 1), (1, 1), (125, 62)] {
            let mut covered = vec![0.0f64; src as usize];
            let ratio = f64::from(src) / f64::from(dst);
            for i in 0..dst {
                let (first, weights) = footprint(i, src, dst);
                let sum: f32 = weights.iter().sum();
                assert!((sum - 1.0).abs() < 1e-5, "{src}->{dst} texel {i}: {sum}");
                for (k, w) in weights.iter().enumerate() {
                    if *w > 0.0 {
                        let texel = first as usize + k;
                        assert!(texel < src as usize, "{src}->{dst} texel {i} reads {texel}");
                        covered[texel] += f64::from(*w) * ratio;
                    }
                }
            }
            // Every source texel contributes with the same total weight.
            for (texel, total) in covered.iter().enumerate() {
                assert!(
                    (total - 1.0).abs() < 1e-4,
                    "{src}->{dst}: texel {texel} counted {total} times"
                );
            }
        }
        // Even sizes are the plain 2 x 2 average.
        assert_eq!(footprint(3, 8, 4), (6, [0.5, 0.5, 0.0, 0.0]));
    }

    fn solid(size: [u32; 2], texel: [f32; 4]) -> Vec<f32> {
        (0..size[0] * size[1]).flat_map(|_| texel).collect()
    }

    #[test]
    fn a_constant_image_stays_constant_at_every_level() {
        let texel = [0.2, 0.4, 0.1, 0.5];
        for size in [[8, 4], [7, 5], [13, 1], [1000, 3]] {
            let chain = build_chain(solid(size, texel), size);
            assert_eq!(chain.len() as u32, mip_level_count(size));
            for (level, (pixels, level_size)) in chain.iter().enumerate() {
                assert_eq!(*level_size, mip_size(size, level as u32));
                assert_eq!(pixels.len() as u32, level_size[0] * level_size[1] * 4);
                for p in pixels.chunks_exact(4) {
                    for c in 0..4 {
                        assert!((p[c] - texel[c]).abs() < 1e-5, "{size:?} level {level}");
                    }
                }
            }
        }
    }

    #[test]
    fn thin_hair_keeps_its_colour_and_its_mean_coverage() {
        // One fully covered red hair, one texel wide, on an empty 8 x 8 image: value x
        // coverage is (1, 0, 0) with alpha 1 in the column, zero everywhere else.
        let size = [8, 8];
        let mut base = vec![0.0f32; 8 * 8 * 4];
        for y in 0..8 {
            let at = (y * 8 + 3) * 4;
            base[at] = 1.0;
            base[at + 3] = 1.0;
        }
        let chain = build_chain(base, size);
        for (level, (pixels, level_size)) in chain.iter().enumerate() {
            // Mean coverage of the whole level: always one column of eight.
            let texels = (level_size[0] * level_size[1]) as f32;
            let mean: f32 = pixels.chunks_exact(4).map(|p| p[3]).sum::<f32>() / texels;
            assert!((mean - 0.125).abs() < 1e-6, "level {level}: {mean}");
            for p in pixels.chunks_exact(4) {
                let [r, g, b, a] = unpremultiply([p[0], p[1], p[2], p[3]]);
                if a > 0.0 {
                    // Divided by its coverage the texel is still pure red, however little
                    // of it the hair covers: nothing of the black background mixed in.
                    assert!(
                        (r - 1.0).abs() < 1e-5 && g == 0.0 && b == 0.0,
                        "level {level}"
                    );
                }
            }
        }
        // The smallest level is the hair spread over everything.
        let (last, _) = &chain[chain.len() - 1];
        assert!((last[0] - 0.125).abs() < 1e-6 && (last[3] - 0.125).abs() < 1e-6);
    }

    #[test]
    fn two_hairs_mix_by_their_coverage() {
        // A fully covered white texel next to a quarter covered black one: the mix is
        // weighted 4 : 1, not 1 : 1.
        let base = vec![1.0, 1.0, 1.0, 1.0, 0.0, 0.0, 0.0, 0.25];
        let (pixels, size) = downsample(&base, [2, 1]);
        assert_eq!(size, [1, 1]);
        let [r, _, _, a] = unpremultiply([pixels[0], pixels[1], pixels[2], pixels[3]]);
        assert!((a - 0.625).abs() < 1e-6);
        assert!((r - 0.8).abs() < 1e-6, "{r}");
    }

    #[test]
    fn odd_sizes_lose_no_row_and_no_column() {
        // 3 x 1 -> 1 x 1: all three texels count a third each.
        let base = vec![
            0.3, 0.0, 0.0, 1.0, //
            0.6, 0.0, 0.0, 1.0, //
            0.9, 0.0, 0.0, 1.0,
        ];
        let (pixels, size) = downsample(&base, [3, 1]);
        assert_eq!(size, [1, 1]);
        assert!((pixels[0] - 0.6).abs() < 1e-6);

        // 5 x 1 -> 2 x 1: each target texel covers 2.5 source texels.
        let base: Vec<f32> = (0..5).flat_map(|i| [i as f32, 0.0, 0.0, 1.0]).collect();
        let (pixels, size) = downsample(&base, [5, 1]);
        assert_eq!(size, [2, 1]);
        assert!((pixels[0] - (0.0 + 1.0 + 0.5 * 2.0) / 2.5).abs() < 1e-6);
        assert!((pixels[4] - (0.5 * 2.0 + 3.0 + 4.0) / 2.5).abs() < 1e-6);
    }

    #[test]
    fn nothing_covered_gives_no_value() {
        assert_eq!(unpremultiply([0.0, 0.0, 0.0, 0.0]), [0.0; 4]);
        assert_eq!(unpremultiply([0.1, 0.2, 0.3, 0.5]), [0.2, 0.4, 0.6, 0.5]);
    }

    #[test]
    fn the_srgb_curve_round_trips() {
        for i in 0..=255 {
            let c = i as f32 / 255.0;
            let back = linear_to_srgb(srgb_to_linear(c));
            assert!((back - c).abs() < 1e-5, "{c} -> {back}");
        }
        assert!((srgb_to_linear(0.5) - 0.214).abs() < 1e-3);
    }
}
