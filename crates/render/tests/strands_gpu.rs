//! Tests of the strand renderer and the bake on a real graphics device.
//!
//! Every test creates its own device without a window. On a machine without a usable adapter
//! the tests print a note and pass without checking anything.

#![cfg(feature = "strands")]

use std::path::{Path, PathBuf};

use fhs_core::{
    BakeFormat, BakePacking, Card, Channel, DisplayChannel, GeometryCache, Project, Quality, Strand,
};
use fhs_render::bake::layout::BakePlan;
use fhs_render::bake::{
    bake_channel, bake_to_files, bake_to_memory, plan_for, BakeError, BakeJob, BakeProgress,
};
use fhs_render::bake::{BakeRequest, BakeStage};
use fhs_render::strands::{
    Background, HeadlessGpu, Occlusion, StrandRenderer, StrandScene, StrandSettings, StrandView,
};

const SAMPLE: &str = include_str!("../../../samples/LongHair_A.fhs.json");

fn gpu() -> Option<HeadlessGpu> {
    match HeadlessGpu::new() {
        Ok(gpu) => Some(gpu),
        Err(e) => {
            eprintln!("skipped, no graphics device: {e}");
            None
        }
    }
}

fn sample() -> Project {
    Project::from_json_str(SAMPLE).expect("the sample project loads")
}

/// A folder for files written by tests, inside the target directory.
fn out_dir(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("ap3")
        .join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("the test folder can be created");
    dir
}

/// A 1:1 document with one card that is completely covered by one dense strand in a single
/// colour (sRGB 200, 100, 50), wider than the card so that the card edge has to clip it.
fn solid_card(rot: f64, mirror: bool) -> Project {
    let mut project = Project::default();
    project.materials[0].ratio = 1.0;
    let strand = Strand {
        id: "s".into(),
        count: 600,
        spread: 3.0,
        thick_root: 14.0,
        thick_tip: 14.0,
        thick_rand: 0.0,
        root_end: 0.0,
        tip_start: 100.0,
        col_root: "#c86432".into(),
        col_tip: "#c86432".into(),
        val_var: 0.0,
        hue_var: 0.0,
        ..Strand::default()
    };
    project.materials[0].cards.push(Card {
        id: "c".into(),
        cx: 0.5,
        cy: 0.5,
        w: 0.2,
        h: 0.6,
        rot,
        mirror,
        strands: vec![strand],
        ..Card::default()
    });
    project
}

struct Picture {
    pixels: Vec<u8>,
    size: [u32; 2],
}

impl Picture {
    fn at(&self, x: u32, y: u32) -> [u8; 4] {
        let i = ((y * self.size[0] + x) * 4) as usize;
        [
            self.pixels[i],
            self.pixels[i + 1],
            self.pixels[i + 2],
            self.pixels[i + 3],
        ]
    }
}

fn render_document(
    renderer: &mut StrandRenderer,
    project: &Project,
    channel: DisplayChannel,
    long_side: u32,
    background: Background,
) -> Picture {
    renderer.render_project_document(project, 0, Quality::Render, channel, long_side, background);
    let (pixels, size) = renderer
        .read_document(channel)
        .expect("the document texture can be read back");
    Picture { pixels, size }
}

fn close(a: u8, b: u8, tolerance: u8) -> bool {
    a.abs_diff(b) <= tolerance
}

#[test]
fn cards_clip_their_strands_also_when_rotated_and_mirrored() {
    let Some(gpu) = gpu() else { return };
    for (rot, mirror) in [(0.0, false), (30.0, false), (-75.0, true), (180.0, true)] {
        let project = solid_card(rot, mirror);
        let frame = project.materials[0].cards[0].frame();
        let mut renderer = StrandRenderer::new(&gpu.device, &gpu.queue);
        let picture = gpu
            .catch_errors(|| {
                render_document(
                    &mut renderer,
                    &project,
                    DisplayChannel::Albedo,
                    256,
                    Background::Transparent,
                )
            })
            .expect("no validation error");
        assert_eq!(picture.size, [256, 256]);
        let mut inside = 0;
        for y in 0..256u32 {
            for x in 0..256u32 {
                let doc = [(f64::from(x) + 0.5) / 256.0, (f64::from(y) + 0.5) / 256.0];
                let [u, v] = frame.from_parent(doc);
                // Distance to the card edge in pixels (negative outside).
                let edge = ((u.min(1.0 - u)) * frame.w).min(v.min(1.0 - v) * frame.h) * 256.0;
                let p = picture.at(x, y);
                if edge > 1.5 {
                    inside += 1;
                    assert_eq!(p[3], 255, "covered at ({x}, {y}), rot {rot}");
                    assert!(
                        close(p[0], 200, 1) && close(p[1], 100, 1) && close(p[2], 50, 1),
                        "colour {p:?} at ({x}, {y}), rot {rot}"
                    );
                } else if edge < -1.5 {
                    assert_eq!(p, [0, 0, 0, 0], "clipped at ({x}, {y}), rot {rot}");
                }
            }
        }
        assert!(inside > 6000, "the card is {inside} pixels large");
    }
}

#[test]
fn the_gradient_is_evaluated_per_pixel_along_the_hair() {
    let Some(gpu) = gpu() else { return };
    let mut project = solid_card(0.0, false);
    let strand = &mut project.materials[0].cards[0].strands[0];
    strand.col_root = "#000000".into();
    strand.col_tip = "#ffffff".into();
    strand.grad_pos = 0.5;
    strand.grad_len = 1.0;
    let mut renderer = StrandRenderer::new(&gpu.device, &gpu.queue);
    let root_tip = render_document(
        &mut renderer,
        &project,
        DisplayChannel::RootTip,
        256,
        Background::Cards,
    );
    let albedo = render_document(
        &mut renderer,
        &project,
        DisplayChannel::Albedo,
        256,
        Background::Cards,
    );
    // The card runs from y = 0.2 (root) to y = 0.8 (tip) of the document.
    let mut last = 0;
    for step in 1..=19u32 {
        let t = step as f32 / 20.0;
        let y = ((0.2 + 0.6 * t) * 256.0) as u32;
        let value = root_tip.at(128, y)[0];
        assert!(
            close(value, (t * 255.0) as u8, 3),
            "root-tip {value} at t = {t}"
        );
        // Smoothstep of t, the formula of `StrandColor::gradient`.
        let k = t * t * (3.0 - 2.0 * t);
        let colour = albedo.at(128, y)[0];
        assert!(
            close(colour, (k * 255.0) as u8, 4),
            "albedo {colour} at t = {t}"
        );
        assert!(colour >= last, "no banding: monotonic from root to tip");
        last = colour;
    }
}

/// Spec `COL-7`: with the colour given by the pigment, the shader shows what
/// `StrandColor::albedo` computes: the pigment colour of each hair, spread by Melanin
/// variation, times dye and tints, with brightness and hue variation on top. One thick hair
/// per picture, so that the random values of the hair under a pixel are known.
#[test]
fn the_pigment_colour_is_the_same_on_cpu_and_gpu() {
    let Some(gpu) = gpu() else { return };
    let mut renderer = StrandRenderer::new(&gpu.device, &gpu.queue);
    let mut seen_light = false;
    let mut seen_dark = false;
    let mut largest = 0u8;
    for (seed, melanin, redness, plain) in [
        (1, 0.6, 0.8, false),
        (2, 0.6, 0.8, false),
        (3, 0.35, 0.3, false),
        (4, 0.8, 0.0, false),
        (5, 0.2, 1.0, false),
        (6, 0.5, 0.5, true),
        (7, 0.0, 0.5, true),
        (8, 1.0, 0.2, true),
    ] {
        let mut project = solid_card(0.0, false);
        let strand = &mut project.materials[0].cards[0].strands[0];
        *strand = Strand {
            id: "s".into(),
            count: 1,
            seed,
            spread: 0.0,
            thick_root: 60.0,
            thick_tip: 60.0,
            thick_rand: 0.0,
            root_end: 0.0,
            tip_start: 100.0,
            color_mode: fhs_core::ColorMode::Melanin,
            melanin,
            redness,
            grad_pos: 0.5,
            grad_len: 1.0,
            ..Strand::default()
        };
        if !plain {
            // Everything that takes part in the colour at once.
            strand.melanin_var = 1.0;
            strand.val_var = 0.3;
            strand.hue_var = 0.1;
            strand.dye = "#ffd9b0".into();
            strand.tint_root = "#b0b0c0".into();
            strand.tint_tip = "#fff2d0".into();
            // `COL-8`: every second one with less of the colour of the pigment.
            if seed % 2 == 0 {
                strand.saturation = 0.45;
            }
        } else {
            // White dye and white tints: the pigment colour alone.
            strand.melanin_var = 0.0;
            strand.val_var = 0.0;
            strand.hue_var = 0.0;
        }
        let strand = strand.clone();
        let draws = GeometryCache::new().draw_list(&project, 0, Quality::Render);
        assert_eq!(draws.len(), 1);
        let hair = draws[0].geometry.splines[0];
        seen_light |= hair.val > 0.2;
        seen_dark |= hair.val < -0.2;
        let color = fhs_core::StrandColor::from_strand(&strand);
        assert_eq!(color, draws[0].color);
        for (channel, shade) in [
            (DisplayChannel::Albedo, 1.0),
            (
                DisplayChannel::Shaded,
                fhs_core::color::shaded_depth_factor(hair.z),
            ),
        ] {
            let picture = render_document(&mut renderer, &project, channel, 256, Background::Cards);
            // The card runs from y = 0.2 (root) to y = 0.8 (tip) of the document; the hair
            // lies in its middle, 15 pixels wide.
            for step in 1..=19u32 {
                let y = ((0.2 + 0.6 * step as f32 / 20.0) * 256.0) as u32;
                let t = ((y as f32 + 0.5) / 256.0 - 0.2) / 0.6;
                let expected = color
                    .albedo(t, hair.val, hair.hue, shade)
                    .map(|c| (c * 255.0).clamp(0.0, 255.0).round() as u8);
                let got = picture.at(128, y);
                assert_eq!(got[3], 255, "the hair covers the pixel");
                for c in 0..3 {
                    largest = largest.max(got[c].abs_diff(expected[c]));
                    assert!(
                        close(got[c], expected[c], 2),
                        "seed {seed}, {channel:?}, t = {t}: {got:?} on the GPU, {expected:?} on the CPU"
                    );
                }
            }
            if plain && channel == DisplayChannel::Albedo {
                let pigment = fhs_core::color::pigment::color(melanin as f32, redness as f32)
                    .map(|c| (c * 255.0).round() as u8);
                let got = picture.at(128, 128);
                assert!(
                    (0..3).all(|c| close(got[c], pigment[c], 1)),
                    "white dye and tints: {got:?} is the pigment colour {pigment:?}"
                );
            }
        }
    }
    assert!(
        seen_light && seen_dark,
        "the seeds cover a lighter and a darker hair"
    );
    eprintln!("largest difference between CPU and GPU: {largest} of 255");
}

#[test]
fn channels_have_their_background_inside_cards_only() {
    let Some(gpu) = gpu() else { return };
    // One card with a single hair, and a second card without any strand: it is not part of
    // the draw list and still shows the background.
    let mut project = solid_card(0.0, false);
    project.materials[0].cards[0].strands = vec![Strand {
        id: "thin".into(),
        count: 1,
        spread: 0.0,
        ..Strand::default()
    }];
    project.materials[0].cards.push(Card {
        id: "empty".into(),
        cx: 0.85,
        cy: 0.5,
        w: 0.2,
        h: 0.6,
        rot: 20.0,
        ..Card::default()
    });
    let mut renderer = StrandRenderer::new(&gpu.device, &gpu.queue);
    for channel in DisplayChannel::ALL {
        let with = render_document(&mut renderer, &project, channel, 128, Background::Cards);
        // (0.45, 0.5) is inside the card and away from the single hair in the middle.
        let inside = with.at(58, 64);
        let outside = with.at(8, 8);
        // The middle of the card without strands.
        let empty = with.at(108, 64);
        assert_eq!(outside, [0, 0, 0, 0], "{channel:?}: transparent outside");
        match channel.background() {
            Some([r, g, b]) => {
                assert_eq!(inside, [r, g, b, 255], "{channel:?}");
                assert_eq!(empty, [r, g, b, 255], "{channel:?}: card without strands");
            }
            None => {
                assert_eq!(inside, [0, 0, 0, 0], "{channel:?}");
                assert_eq!(empty, [0, 0, 0, 0], "{channel:?}");
            }
        }
        let without = render_document(
            &mut renderer,
            &project,
            channel,
            128,
            Background::Transparent,
        );
        assert_eq!(without.at(58, 64), [0, 0, 0, 0], "{channel:?}");
    }
}

#[test]
fn thin_hair_keeps_a_minimum_width() {
    let Some(gpu) = gpu() else { return };
    let mut project = solid_card(0.0, false);
    let strand = &mut project.materials[0].cards[0].strands[0];
    strand.count = 1;
    strand.spread = 0.0;
    // A hundredth of a pixel wide at this resolution.
    strand.thick_root = 0.05;
    strand.thick_tip = 0.05;
    let coverage = |settings: StrandSettings| {
        let mut renderer = StrandRenderer::new(&gpu.device, &gpu.queue);
        renderer.set_settings(settings);
        let picture = render_document(
            &mut renderer,
            &project,
            DisplayChannel::Alpha,
            256,
            Background::Transparent,
        );
        // Sum of the coverage across the hair, in pixels.
        (0..256u32)
            .map(|x| f32::from(picture.at(x, 128)[3]) / 255.0)
            .sum::<f32>()
    };
    let default = coverage(StrandSettings::default());
    assert!(
        (default - 0.75).abs() < 0.2,
        "0.75 px wide by default, got {default}"
    );
    let wide = coverage(StrandSettings {
        min_width_px: 3.0,
        ..StrandSettings::default()
    });
    assert!((wide - 3.0).abs() < 0.3, "3 px wide, got {wide}");
}

/// One hair, 10 pixels wide, in the middle of the card.
fn one_thick_hair(rot: f64, mirror: bool) -> Project {
    let mut project = solid_card(rot, mirror);
    let strand = &mut project.materials[0].cards[0].strands[0];
    strand.count = 1;
    strand.spread = 0.0;
    strand.thick_root = 40.0;
    strand.thick_tip = 40.0;
    project
}

#[test]
fn normal_and_direction_follow_the_hair() {
    let Some(gpu) = gpu() else { return };
    let render = |project: &Project, channel, settings: StrandSettings| {
        let mut renderer = StrandRenderer::new(&gpu.device, &gpu.queue);
        renderer.set_settings(settings);
        render_document(&mut renderer, project, channel, 256, Background::Cards)
    };
    let default = StrandSettings::default();

    for mirror in [false, true] {
        // The hair runs down the texture (root at the top).
        let down = one_thick_hair(0.0, mirror);
        let normal = render(&down, DisplayChannel::Normal, default);
        let (left, middle, right) = (
            normal.at(124, 128),
            normal.at(128, 128),
            normal.at(132, 128),
        );
        // A round cross-section: the normal leans left on the left side, right on the right.
        assert!(
            left[0] < 60 && right[0] > 195,
            "{left:?} {right:?}, mirror {mirror}"
        );
        assert!(close(left[1], 128, 2) && close(right[1], 128, 2));
        // In the middle it points at the viewer.
        assert!(close(middle[0], 128, 12) && middle[2] > 250, "{middle:?}");
        assert!(left[2] > 128 && left[2] < middle[2]);
        // Away from the hair: the flat normal of the card background.
        assert_eq!(normal.at(110, 128), [128, 128, 255, 255]);
        // Direction: +y of the texture is "down", encoded as green below the middle.
        let direction = render(&down, DisplayChannel::Direction, default).at(128, 128);
        assert_eq!(direction, [128, 1, 0, 255], "mirror {mirror}");

        // The hair runs to the right.
        let right_hair = one_thick_hair(-90.0, mirror);
        let normal = render(&right_hair, DisplayChannel::Normal, default);
        let (above, below) = (normal.at(128, 124), normal.at(128, 132));
        assert!(close(above[0], 128, 2) && close(below[0], 128, 2));
        // DirectX convention: green points down the texture.
        assert!(
            above[1] < 60 && below[1] > 195,
            "{above:?} {below:?}, mirror {mirror}"
        );
        let direction = render(&right_hair, DisplayChannel::Direction, default).at(128, 128);
        assert_eq!(direction, [255, 128, 0, 255], "mirror {mirror}");

        // OpenGL convention on request: green up.
        let green_up = StrandSettings {
            normal_green_up: true,
            ..default
        };
        let normal = render(&right_hair, DisplayChannel::Normal, green_up);
        assert!(normal.at(128, 124)[1] > 195 && normal.at(128, 132)[1] < 60);
    }
}

#[test]
fn moving_and_recolouring_reuse_the_vertex_buffers() {
    let Some(gpu) = gpu() else { return };
    let mut project = sample();
    let mut renderer = StrandRenderer::new(&gpu.device, &gpu.queue);
    let view = StrandView::whole_document([256, 128], DisplayChannel::Shaded);
    renderer.render_project_view(&project, 0, Quality::Work, &view);
    assert_eq!(renderer.stats().uploads, 9);
    assert_eq!(renderer.stats().strands, 9);

    let card = &mut project.materials[0].cards[0];
    (card.cx, card.rot, card.mirror) = (0.8, 12.0, true);
    card.strands[0].col_tip = "#ffffff".into();
    card.strands[0].pos = 0.4;
    assert_eq!(
        renderer.render_project_view(&project, 0, Quality::Work, &view),
        0
    );
    assert_eq!(renderer.stats().uploads, 9, "only uniforms changed");

    project.materials[0].cards[0].strands[0].count += 5;
    assert_eq!(
        renderer.render_project_view(&project, 0, Quality::Work, &view),
        1
    );
    assert_eq!(renderer.stats().uploads, 10, "one mesh was rebuilt");

    // A hidden strand is not drawn and loses its buffers after a while.
    project.materials[0].cards[0].visible = false;
    for _ in 0..12 {
        renderer.render_project_view(&project, 0, Quality::Work, &view);
    }
    assert_eq!(renderer.stats().strands, 7);

    // The view texture keeps its generation until the size changes.
    let first = renderer
        .view_output()
        .expect("a view was rendered")
        .generation;
    renderer.render_project_view(&project, 0, Quality::Work, &view);
    assert_eq!(renderer.view_output().map(|o| o.generation), Some(first));
    let larger = StrandView::whole_document([300, 150], DisplayChannel::Shaded);
    renderer.render_project_view(&project, 0, Quality::Work, &larger);
    let output = renderer.view_output().expect("a view was rendered");
    assert_ne!(output.generation, first);
    assert_eq!(output.size, [300, 150]);
}

/// Largest difference between two pictures and the share of pixels that differ by more than
/// `tolerance`.
fn difference(a: &[[f32; 3]], b: &[[f32; 3]], tolerance: f32) -> (f32, f32) {
    assert_eq!(a.len(), b.len());
    let mut largest = 0.0f32;
    let mut beyond = 0usize;
    for (p, q) in a.iter().zip(b) {
        let d = (0..3).map(|c| (p[c] - q[c]).abs()).fold(0.0, f32::max);
        largest = largest.max(d);
        if d > tolerance {
            beyond += 1;
        }
    }
    (largest, beyond as f32 / a.len().max(1) as f32)
}

/// Spec `BAKE-4`: a bake always renders the quality Render, whatever
/// level the top bar shows. A bake request has no quality at all; this pins down which one
/// the bake picks itself, with the adaptive interpolation and with fixed steps.
#[test]
fn a_bake_always_uses_the_quality_render() {
    let Some(gpu) = gpu() else { return };
    for adaptive in [true, false] {
        let mut project = sample();
        project.doc.adaptive = adaptive;
        (project.bake.res, project.bake.ss, project.bake.pad) = (512, 1, 0);
        for channel in Channel::ALL {
            *project.bake.ch.get_mut(channel) = channel == Channel::Alpha;
        }
        let request = BakeRequest::new(&project, "Quality");
        // What the bake produces on its own …
        let baked = bake_to_memory(
            &gpu.device,
            &gpu.queue,
            &project,
            &request,
            &BakeProgress::new(),
        )
        .expect("the bake succeeds");
        let baked = &baked.image(Channel::Alpha).expect("alpha was baked").values;
        // … against the same channel rendered from the geometry of each quality.
        let mut renderer = StrandRenderer::new(&gpu.device, &gpu.queue);
        let plan = plan_for(
            &renderer,
            project.first_material(),
            &project.bake,
            Channel::Alpha,
        );
        let mut from_quality = |quality: Quality| {
            // A viewport that showed a lower quality before leaves nothing behind either:
            // the bake generates its geometry itself.
            let draws = GeometryCache::new().draw_list(&project, 0, quality);
            let layer = bake_channel(
                &mut renderer,
                &draws,
                project.first_material().size(),
                &plan,
                Channel::Alpha,
                0,
                &BakeProgress::new(),
            )
            .expect("the channel bakes");
            fhs_render::bake::export::ImageData::from_layer(Channel::Alpha, &layer).values
        };
        assert!(
            *baked == from_quality(Quality::Render),
            "adaptive {adaptive}: the bake is the quality Render"
        );
        let covered = |values: &[f32]| values.iter().map(|v| f64::from(*v)).sum::<f64>();
        for lower in [Quality::Preview, Quality::Work] {
            let other = from_quality(lower);
            // Coarser segments: another picture …
            assert!(*baked != other, "adaptive {adaptive}: {lower:?} differs");
            // … of the same hairs (`UV-11`: every quality has all splines), so about as
            // much hair in it. (Under an earlier rule a lower quality had fewer splines.)
            let share = covered(&other) / covered(baked);
            assert!((share - 1.0).abs() < 0.03, "{lower:?}: {share}");
        }
    }
}

/// Spec `BAKE-4`: the view of the UV work area, the document texture and the bake show the
/// same picture.
#[test]
fn view_document_and_bake_show_the_same_picture() {
    let Some(gpu) = gpu() else { return };
    let project = sample();
    let size = [512u32, 256];
    let mut renderer = StrandRenderer::new(&gpu.device, &gpu.queue);
    let mut cache = GeometryCache::new();
    let draws = cache.draw_list(&project, 0, Quality::Render);
    let doc_size = project.materials[0].size();
    let mut settings = project.bake.clone();
    (settings.res, settings.ss, settings.pad) = (512, 1, 0);

    for channel in Channel::ALL {
        let display = DisplayChannel::from(channel);
        // (a) The view, with the transform that shows the whole document.
        let view = StrandView::whole_document(size, display);
        let scene = StrandScene::new(&draws, doc_size);
        renderer.render_view(&scene, &view);
        let (view_pixels, view_size) = renderer.read_view().expect("view readback");
        // (b) The document texture.
        renderer.render_document(&scene, display, size, Background::Cards);
        let (doc_pixels, doc_size_px) = renderer.read_document(display).expect("readback");
        assert_eq!((view_size, doc_size_px), (size, size));
        assert_eq!(view_pixels, doc_pixels, "{channel:?}: view and document");

        // (c) The bake without supersampling and padding. The file holds plain values and
        // the coverage; shown through the coverage on the channel background it is the
        // picture of the view.
        let plan = plan_for(&renderer, project.first_material(), &settings, channel);
        let layer = gpu
            .catch_errors(|| {
                bake_channel(
                    &mut renderer,
                    &draws,
                    doc_size,
                    &plan,
                    channel,
                    0,
                    &BakeProgress::new(),
                )
            })
            .expect("no validation error")
            .expect("the channel bakes");
        let background = display
            .background()
            .unwrap_or([0, 0, 0])
            .map(|c| f32::from(c) / 255.0);
        let baked = layer.composited(background);
        // The view is transparent outside the cards; compare where it shows something.
        let mut shown = Vec::new();
        let mut expected = Vec::new();
        for (i, p) in doc_pixels.chunks_exact(4).enumerate() {
            let opaque = display.background().is_some() && p[3] == 255;
            let hair_only = display.background().is_none();
            if opaque || hair_only {
                shown.push([0, 1, 2].map(|c| f32::from(p[c]) / 255.0));
                expected.push(baked[i]);
            }
        }
        assert!(
            shown.len() > 20_000,
            "{channel:?}: {} pixels compared",
            shown.len()
        );
        if channel == Channel::Alpha {
            // The alpha map is the coverage itself.
            let coverage: Vec<[f32; 3]> = layer.data.chunks_exact(4).map(|p| [p[3]; 3]).collect();
            let alpha: Vec<[f32; 3]> = doc_pixels
                .chunks_exact(4)
                .map(|p| [f32::from(p[0]) / 255.0; 3])
                .collect();
            let (largest, _) = difference(&alpha, &coverage, 0.0);
            assert!(largest <= 0.6 / 255.0, "alpha differs by {largest}");
            continue;
        }
        let (largest, beyond) = difference(&shown, &expected, 1.5 / 255.0);
        if channel == Channel::Ao {
            // Ambient occlusion is baked with a margin around the tile, which shifts the
            // rasterisation by rounding in a few edge pixels. What counts is how few they
            // are; how far the single worst one is off depends on the hair that crosses it
            // (0.27 in this sample since the wave fades in smoothly).
            assert!(
                beyond < 0.005 && largest < 0.35,
                "{channel:?}: {largest}, {beyond}"
            );
        } else {
            assert!(
                largest <= 1.5 / 255.0,
                "{channel:?} differs by {largest} ({beyond})"
            );
        }
    }
}

#[test]
fn tiles_and_supersampling_leave_no_seams() {
    let Some(gpu) = gpu() else { return };
    let project = sample();
    let mut renderer = StrandRenderer::new(&gpu.device, &gpu.queue);
    let mut cache = GeometryCache::new();
    let draws = cache.draw_list(&project, 0, Quality::Render);
    let doc_size = project.materials[0].size();
    let size = [512u32, 256];
    for channel in [Channel::Albedo, Channel::Normal, Channel::Ao] {
        let margin = if channel == Channel::Ao { 9 } else { 0 };
        let mut bake = |plan: &BakePlan| {
            bake_channel(
                &mut renderer,
                &draws,
                doc_size,
                plan,
                channel,
                4,
                &BakeProgress::new(),
            )
            .expect("the channel bakes")
        };
        let whole = BakePlan::new(size, 2, margin, 8192);
        assert_eq!(whole.tiles.len(), 1);
        // A device with tiny textures forces many tiles.
        let tiled = BakePlan::new(size, 2, margin, 256);
        assert!(tiled.tiles.len() >= 8, "{} tiles", tiled.tiles.len());
        let (a, b) = (bake(&whole), bake(&tiled));
        let rgb = |layer: &fhs_render::bake::dilate::Layer| -> Vec<[f32; 3]> {
            layer
                .data
                .chunks_exact(4)
                .map(|p| [p[0], p[1], p[2]])
                .collect()
        };
        let (largest, beyond) = difference(&rgb(&a), &rgb(&b), 2.0 / 255.0);
        assert!(
            beyond < 0.002,
            "{channel:?}: {:.3} % of the pixels differ, at most {largest}",
            beyond * 100.0
        );
        let alpha = |layer: &fhs_render::bake::dilate::Layer| -> Vec<[f32; 3]> {
            layer.data.chunks_exact(4).map(|p| [p[3]; 3]).collect()
        };
        let (largest, beyond) = difference(&alpha(&a), &alpha(&b), 2.0 / 255.0);
        assert!(beyond < 0.002, "{channel:?}: coverage differs by {largest}");
    }
}

#[test]
fn depth_occlusion_mixes_overlapping_strands() {
    let Some(gpu) = gpu() else { return };
    // Two strands in one card: dark hair below, white hair drawn later on top.
    let mut project = solid_card(0.0, false);
    let mut top = project.materials[0].cards[0].strands[0].clone();
    top.id = "top".into();
    top.col_root = "#ffffff".into();
    top.col_tip = "#ffffff".into();
    top.seed = 99;
    project.materials[0].cards[0].strands.push(top);
    let white_share = |occlusion| {
        let mut renderer = StrandRenderer::new(&gpu.device, &gpu.queue);
        renderer.set_settings(StrandSettings {
            occlusion,
            ..StrandSettings::default()
        });
        let picture = render_document(
            &mut renderer,
            &project,
            DisplayChannel::Albedo,
            256,
            Background::Transparent,
        );
        let mut white = 0;
        let mut all = 0;
        for y in 70..186 {
            for x in 110..146 {
                all += 1;
                if picture.at(x, y)[2] > 200 {
                    white += 1;
                }
            }
        }
        white as f32 / all as f32
    };
    // Layered: the later strand covers the earlier one completely.
    assert!(white_share(Occlusion::Layered) > 0.99);
    // Depth: both strands have hairs on every layer, so both stay visible.
    let mixed = white_share(Occlusion::Depth);
    assert!((0.2..0.8).contains(&mixed), "{mixed}");
}

#[test]
fn the_bake_writes_every_channel_and_can_pack() {
    let Some(gpu) = gpu() else { return };
    let project = sample();
    let dir = out_dir("files");
    let mut request = BakeRequest::new(&project, "LongHair_A").with_out_dir(&dir);
    (
        request.settings.res,
        request.settings.ss,
        request.settings.pad,
    ) = (256, 2, 2);

    let progress = BakeProgress::new();
    let report = bake_to_files(&gpu.device, &gpu.queue, &project, &request, &progress)
        .expect("the bake succeeds");
    assert_eq!(report.size, [256, 128]);
    assert_eq!(report.files.len(), 9);
    let status = progress.status();
    assert_eq!(status.stage, BakeStage::Finished);
    assert_eq!(status.done, status.total);
    for (file, channel) in report.files.iter().zip(Channel::ALL) {
        assert_eq!(file.channels, [channel]);
        let image = image::open(&file.path).expect("the file is a readable image");
        assert_eq!((image.width(), image.height()), (256, 128), "{channel:?}");
        let colour = image.color();
        match channel {
            Channel::Albedo => assert_eq!(colour, image::ColorType::Rgba8),
            Channel::Normal | Channel::Direction => assert_eq!(colour, image::ColorType::Rgb8),
            _ => assert_eq!(colour, image::ColorType::L8, "{channel:?}"),
        }
    }
    let names: Vec<String> = report
        .files
        .iter()
        .map(|f| {
            f.path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    assert_eq!(names[0], "T_LongHair_A_ID_01_A.png");
    assert_eq!(names[8], "T_LongHair_A_ID_01_AO.png");
    // The normal map is flat where there is no hair and no padding.
    let normal = image::open(&report.files[4].path)
        .expect("readable")
        .into_rgb8();
    assert_eq!(normal.get_pixel(250, 120).0, [128, 128, 255]);

    // Packed, as TGA and as EXR.
    for format in [BakeFormat::Tga, BakeFormat::Exr] {
        let dir = out_dir(&format!("packed_{format:?}"));
        let mut request = request.clone().with_out_dir(&dir);
        request.settings.pack = BakePacking::Unreal;
        request.settings.fmt = format;
        let report = bake_to_files(
            &gpu.device,
            &gpu.queue,
            &project,
            &request,
            &BakeProgress::new(),
        )
        .expect("the packed bake succeeds");
        assert_eq!(report.files.len(), 6);
        let packed = report.files.last().expect("six files");
        assert_eq!(
            packed.channels,
            [Channel::Depth, Channel::Id, Channel::RootTip, Channel::Ao]
        );
        let image = image::open(&packed.path).expect("readable").into_rgba32f();
        assert_eq!((image.width(), image.height()), (256, 128));
        // Somewhere in the dense card: depth, id and root-tip differ, ao is the alpha.
        let p = image.get_pixel(60, 16).0;
        assert!(p[0] > 0.19 && p[3] > 0.05, "{p:?}");
    }

    // Two channels with the same suffix would overwrite each other.
    let mut clash = request.clone();
    *clash.settings.suffix.get_mut(Channel::Spec) = "_A".into();
    assert!(matches!(
        bake_to_files(
            &gpu.device,
            &gpu.queue,
            &project,
            &clash,
            &BakeProgress::new()
        ),
        Err(BakeError::NameClash(_))
    ));
    // Bake once into memory, export twice in different forms.
    let maps = bake_to_memory(
        &gpu.device,
        &gpu.queue,
        &project,
        &request,
        &BakeProgress::new(),
    )
    .expect("the bake into memory succeeds");
    assert_eq!(maps.size, [256, 128]);
    assert_eq!(maps.channels(), Channel::ALL);
    let on_disk = image::open(&report.files[3].path)
        .expect("readable")
        .into_luma8();
    let in_memory = maps.image(Channel::Depth).expect("depth was baked");
    let same = on_disk
        .pixels()
        .zip(&in_memory.values)
        .all(|(file, value)| file.0[0] == fhs_render::bake::export::to_u8(*value));
    assert!(same, "memory and file hold the same depth map");
    let mut export = request.clone().with_out_dir(out_dir("export_tga"));
    export.settings.fmt = BakeFormat::Tga;
    export.settings.pack = BakePacking::Unreal;
    let files = maps.export(&export).expect("the export succeeds");
    assert_eq!(files.len(), 6);
    assert!(files.iter().all(|f| f.path.exists()));
    // A channel that was not baked cannot be exported.
    let mut fewer = request.clone();
    *fewer.settings.ch.get_mut(Channel::Normal) = false;
    let partial = bake_to_memory(
        &gpu.device,
        &gpu.queue,
        &project,
        &fewer,
        &BakeProgress::new(),
    )
    .expect("the bake into memory succeeds");
    assert!(matches!(
        partial.export(&export),
        Err(BakeError::NotBaked(Channel::Normal))
    ));

    let mut none = request.clone();
    for channel in Channel::ALL {
        *none.settings.ch.get_mut(channel) = false;
    }
    assert!(matches!(
        bake_to_files(
            &gpu.device,
            &gpu.queue,
            &project,
            &none,
            &BakeProgress::new()
        ),
        Err(BakeError::NoChannels)
    ));
}

/// `MAT-7`: a project with two material IDs bakes two texture sets, each in the size of
/// its own layout and with the name of its material ID in the file names.
#[test]
fn every_material_id_is_baked_in_its_own_size() {
    let Some(gpu) = gpu() else { return };
    let mut project = sample();
    project.materials[0].name = "Long".into();
    let mut fringe = fhs_core::Material {
        id: "m2".into(),
        name: "Fringe".into(),
        ratio: 4.0,
        orient: fhs_core::Orient::Vertical,
        ..Default::default()
    };
    let at = project.materials[0]
        .cards
        .iter()
        .position(|card| card.name == "Card_Fringe")
        .expect("the sample has a fringe card");
    let mut card = project.materials[0].cards.remove(at);
    (card.cx, card.cy) = (0.5, 2.0);
    fringe.cards.push(card);
    project.materials.push(fringe);

    let dir = out_dir("two_materials");
    let mut request = BakeRequest::new(&project, "Two").with_out_dir(&dir);
    (request.settings.res, request.settings.ss) = (256, 1);
    for channel in Channel::ALL {
        *request.settings.ch.get_mut(channel) = matches!(channel, Channel::Albedo | Channel::Alpha);
    }
    let requests = request.per_material(&project);
    let progress = BakeProgress::new();
    let reports = gpu
        .catch_errors(|| {
            fhs_render::bake::bake_all_to_files(
                &gpu.device,
                &gpu.queue,
                &project,
                &requests,
                &progress,
            )
        })
        .expect("no GPU validation error")
        .expect("the bake succeeds");
    assert_eq!(reports.len(), 2);
    assert_eq!(progress.status().fraction(), 1.0);
    assert_eq!(
        (reports[0].material_name.as_str(), reports[0].size),
        ("Long", [256, 128])
    );
    assert_eq!(
        (reports[1].material_name.as_str(), reports[1].size),
        ("Fringe", [64, 256])
    );
    let mut names: Vec<String> = std::fs::read_dir(&dir)
        .expect("the folder exists")
        .filter_map(|entry| Some(entry.ok()?.file_name().to_string_lossy().into_owned()))
        .collect();
    names.sort();
    assert_eq!(
        names,
        [
            "T_Two_Fringe_A.png",
            "T_Two_Fringe_O.png",
            "T_Two_Long_A.png",
            "T_Two_Long_O.png"
        ]
    );
    // Each file has the size of its material ID and shows hair.
    for (name, size) in [
        ("T_Two_Long_O.png", (256, 128)),
        ("T_Two_Fringe_O.png", (64, 256)),
    ] {
        let image = image::open(dir.join(name)).expect("a PNG").to_luma8();
        assert_eq!(image.dimensions(), size, "{name}");
        assert!(image.pixels().any(|p| p.0[0] > 128), "{name} is empty");
    }
    // The long set no longer contains the fringe card that moved away.
    let memory = gpu
        .catch_errors(|| {
            fhs_render::bake::bake_all_to_memory(
                &gpu.device,
                &gpu.queue,
                &project,
                &requests,
                &BakeProgress::new(),
            )
        })
        .expect("no GPU validation error")
        .expect("the bake succeeds");
    assert_eq!(memory.len(), 2);
    assert_eq!((memory[0].material, memory[0].size), (0, [256, 128]));
    assert_eq!((memory[1].material, memory[1].size), (1, [64, 256]));
    assert_eq!(memory[1].material_name, "Fringe");
    // A request for a material ID that does not exist is an error, not a crash.
    let missing = request.with_material(&project, 5);
    assert!(matches!(
        bake_to_files(
            &gpu.device,
            &gpu.queue,
            &project,
            &missing,
            &BakeProgress::new()
        ),
        Err(BakeError::NoMaterial(5))
    ));
}

#[test]
fn a_bake_job_runs_in_the_background_and_can_be_cancelled() {
    let Some(gpu) = gpu() else { return };
    let project = sample();
    let mut request = BakeRequest::new(&project, "Job").with_out_dir(out_dir("job"));
    (request.settings.res, request.settings.ss) = (256, 1);
    let job = BakeJob::start(&gpu.device, &gpu.queue, &project, vec![request.clone()]);
    let progress = job.progress();
    let reports = job.wait().expect("the job succeeds");
    assert_eq!(reports.len(), 1);
    assert_eq!(reports[0].files.len(), 9);
    assert_eq!(reports[0].material_name, "ID_01");
    assert_eq!(progress.status().fraction(), 1.0);

    // Cancelled before the first tile: nothing is rendered.
    let mut request = request.with_out_dir(out_dir("job_cancelled"));
    request.settings.res = 2048;
    let mut job = BakeJob::start(&gpu.device, &gpu.queue, &project, vec![request]);
    job.cancel();
    let result = loop {
        if let Some(result) = job.take_result() {
            break result;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    };
    match result {
        Err(BakeError::Cancelled) => {}
        // The job may have finished its first file before the request arrived only if the
        // machine is extremely fast; it must never report anything else.
        other => panic!("expected a cancelled bake, got {other:?}"),
    }
    assert!(job.take_result().is_none(), "the result is handed out once");
}
