//! Tests of the hair shader and the live maps that need a graphics device. Without an adapter
//! every test prints a line and passes.
#![cfg(feature = "hair")]

use std::path::{Path, PathBuf};

use fhs_core::{DisplayChannel, Project, Quality};
use fhs_render::hair::live_maps::{HairMap, STEPS_PER_CYCLE};
use fhs_render::hair::mips::{
    downsample, linear_to_srgb, mip_level_count, mip_size, srgb_to_linear,
};
use fhs_render::hair::{sample, HairParams, HairView, LiveMapSettings, LiveMaps};
use fhs_render::render::environment::EnvironmentSource;
use fhs_render::render::ViewportRenderer;
use fhs_render::scene::import::import_file;
use fhs_render::strands::{Background, HeadlessGpu, StrandRenderer};
use fhs_render::view::{SceneView, ShadingGroup};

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

fn project() -> Project {
    Project::from_json_str(SAMPLE).expect("the sample project loads")
}

/// Id of the one material ID of the sample project.
const FIRST: &str = "m1";

/// What a scene shows whose hair has one material and whose slots are all automatic: the
/// first material ID.
fn first_only() -> Vec<String> {
    vec![FIRST.to_owned()]
}

/// The project with one more spline in its first strand: a change of the material ID.
fn edited(project: &Project) -> Project {
    let mut copy = project.clone();
    copy.materials[0].cards[0].strands[0].count += 10;
    copy
}

/// A folder for files written by tests, inside the target directory.
fn out_dir(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("ap5")
        .join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("the test folder can be created");
    dir
}

fn settings(long_side: u32, channels_per_update: u32) -> LiveMapSettings {
    LiveMapSettings {
        long_side,
        channels_per_update,
        ..LiveMapSettings::default()
    }
}

fn to_f32(bytes: &[u8]) -> Vec<f32> {
    bytes.iter().map(|b| f32::from(*b) / 255.0).collect()
}

#[test]
fn an_update_takes_one_channel_per_call_and_swaps_at_the_end() {
    let Some(gpu) = gpu() else { return };
    let project = project();
    let result = gpu.catch_errors(|| {
        let mut maps = LiveMaps::new(&gpu.device, &gpu.queue);
        maps.set_settings(settings(256, 1));
        assert!(!maps.pending(), "nothing was asked for yet");
        assert_eq!(maps.level_count(FIRST), 0);

        // Six calls render one channel each; only the last one shows new maps.
        for call in 1..=STEPS_PER_CYCLE {
            let swapped = maps.update(&project, 7, &first_only());
            assert_eq!(swapped, call == STEPS_PER_CYCLE, "call {call}");
            assert_eq!(maps.pending(), call != STEPS_PER_CYCLE, "call {call}");
            assert_eq!(maps.stats().channels_rendered, call as u64);
            assert_eq!(maps.stats().generation, u64::from(call == STEPS_PER_CYCLE));
        }
        assert_eq!(maps.stats().size, Some([256, 128]));
        assert_eq!(maps.level_count(FIRST), mip_level_count([256, 128]));

        // The same revision again: no work, no new picture.
        for _ in 0..3 {
            assert!(!maps.update(&project, 7, &first_only()));
        }
        assert_eq!(maps.stats().channels_rendered, 6);
        assert!(!maps.pending());

        // A new revision that leaves the material ID as it is (a hair shader control, a
        // mesh in another group) renders nothing.
        assert!(!maps.update(&project, 8, &first_only()));
        assert!(!maps.pending());
        assert_eq!(maps.stats().channels_rendered, 6);

        // A change of the material ID starts a new cycle; the old maps stay visible until
        // it is done.
        let second = edited(&project);
        assert!(!maps.update(&second, 9, &first_only()));
        assert!(maps.pending());
        assert_eq!(maps.stats().generation, 1);
        // The project changes again in the middle: the running cycle finishes with the
        // state it started with, then the next one begins.
        let third = edited(&second);
        let mut calls = 1;
        while maps.pending() {
            maps.update(&third, 10, &first_only());
            calls += 1;
            assert!(calls <= 2 * STEPS_PER_CYCLE, "the maps never catch up");
        }
        assert_eq!(calls, 2 * STEPS_PER_CYCLE);
        assert_eq!(maps.stats().generation, 3);

        // Same content again: only `invalidate` makes it render again.
        assert!(!maps.update(&third, 10, &first_only()));
        maps.invalidate();
        maps.update(&third, 10, &first_only());
        assert!(maps.pending());
        maps.finish(&third, 10, &first_only());
        assert!(!maps.pending());
        assert_eq!(maps.stats().generation, 4);

        // All channels in one call.
        maps.set_settings(settings(256, 6));
        assert!(maps.update(&project, 11, &first_only()));
        assert!(!maps.pending());

        // A new resolution replaces the textures.
        maps.set_settings(settings(128, 6));
        assert!(maps.pending() || maps.update(&project, 11, &first_only()));
        maps.finish(&project, 11, &first_only());
        assert_eq!(maps.stats().size, Some([128, 64]));

        maps.clear();
        assert!(!maps.pending());
        assert_eq!(maps.stats().size, None);
        assert!(maps.read_level(FIRST, HairMap::Color, 0).is_err());
    });
    result.expect("no GPU validation error");
}

/// `MAT-6`: every material ID a slot shows has maps of its own, in the size of its layout;
/// an edit re-renders the material ID it touches and no other.
#[test]
fn each_material_id_in_use_has_its_own_maps() {
    let Some(gpu) = gpu() else { return };
    let mut project = project();
    // The fringe cards get a material ID of their own, square instead of 2:1.
    let mut fringe = fhs_core::Material {
        id: "m2".into(),
        name: "Fringe".into(),
        ratio: 1.0,
        ..Default::default()
    };
    let at = project.materials[0]
        .cards
        .iter()
        .position(|card| card.name == "Card_Fringe")
        .expect("the sample has a fringe card");
    let mut card = project.materials[0].cards.remove(at);
    // Into the square UV space: where it lay in the 2:1 one is outside of it.
    (card.cx, card.cy) = (0.5, 0.5);
    fringe.cards.push(card);
    project.materials.push(fringe);
    project.materials.push(fhs_core::Material {
        id: "m3".into(),
        name: "Unused".into(),
        ratio: 8.0,
        ..Default::default()
    });
    let both = vec!["m1".to_owned(), "m2".to_owned()];

    let result = gpu.catch_errors(|| {
        let mut maps = LiveMaps::new(&gpu.device, &gpu.queue);
        maps.set_settings(settings(256, 6));
        maps.finish(&project, 1, &both);
        assert!(!maps.pending());
        assert_eq!(
            maps.materials(),
            both,
            "no maps for a material ID no slot shows"
        );
        assert_eq!(maps.size_of("m1"), Some([256, 128]));
        assert_eq!(maps.size_of("m2"), Some([256, 256]));
        assert_eq!(maps.size_of("m3"), None);
        assert_eq!(maps.stats().materials, 2);
        assert_eq!(maps.stats().generation, 2);
        assert_eq!(maps.stats().channels_rendered, 12);

        // The two sets show different hair.
        let (long, _) = maps
            .read_level("m1", HairMap::Color, 0)
            .expect("maps of m1");
        let (short, size) = maps
            .read_level("m2", HairMap::Color, 0)
            .expect("maps of m2");
        assert_eq!(size, [256, 256]);
        assert!(long.iter().any(|b| *b != 0) && short.iter().any(|b| *b != 0));

        // An edit in the fringe renders the fringe only.
        let mut changed = project.clone();
        changed.materials[1].cards[0].strands[0].count += 25;
        maps.finish(&changed, 2, &both);
        assert_eq!(maps.stats().generation, 3);
        assert_eq!(maps.stats().channels_rendered, 18);
        let (long_after, _) = maps
            .read_level("m1", HairMap::Color, 0)
            .expect("maps of m1");
        let (short_after, _) = maps
            .read_level("m2", HairMap::Color, 0)
            .expect("maps of m2");
        assert_eq!(long_after, long, "the other material ID keeps its maps");
        assert_ne!(short_after, short);

        // A layout change gives that material ID maps of another size.
        changed.materials[1].ratio = 4.0;
        changed.materials[1].orient = fhs_core::Orient::Vertical;
        maps.finish(&changed, 3, &both);
        assert_eq!(maps.size_of("m2"), Some([64, 256]));
        assert_eq!(maps.size_of("m1"), Some([256, 128]));

        // The last slot lets go of the fringe: its maps are freed, nothing is rendered.
        let rendered = maps.stats().channels_rendered;
        assert!(!maps.update(&changed, 3, &first_only()));
        assert_eq!(maps.materials(), first_only());
        assert_eq!(maps.stats().channels_rendered, rendered);
        assert!(maps.read_level("m2", HairMap::Color, 0).is_err());
        // A slot takes the third one: only that one is rendered.
        let third = vec!["m1".to_owned(), "m3".to_owned()];
        maps.finish(&changed, 3, &third);
        assert_eq!(maps.stats().channels_rendered, rendered + 6);
        assert_eq!(maps.size_of("m3"), Some([256, 32]));
        // Nothing in use: nothing to do.
        assert!(!maps.update(&changed, 4, &[]));
        assert!(!maps.pending());
        assert!(maps.materials().is_empty());
    });
    result.expect("no GPU validation error");
}

#[test]
fn the_packed_maps_hold_the_channels_of_the_strand_renderer() {
    let Some(gpu) = gpu() else { return };
    let project = project();
    let long_side = 512;
    let mut maps = LiveMaps::new(&gpu.device, &gpu.queue);
    maps.set_settings(settings(long_side, 6));
    gpu.catch_errors(|| maps.finish(&project, 1, &first_only()))
        .expect("no GPU validation error");

    let (color, size) = maps
        .read_level(FIRST, HairMap::Color, 0)
        .expect("colour map");
    let (data, _) = maps.read_level(FIRST, HairMap::Data, 0).expect("data map");
    let (flow, _) = maps.read_level(FIRST, HairMap::Flow, 0).expect("flow map");
    assert_eq!(size, [512, 256]);

    let mut reference = StrandRenderer::new(&gpu.device, &gpu.queue);
    let mut channel = |channel: DisplayChannel| {
        reference.render_project_document(
            &project,
            0,
            Quality::Render,
            channel,
            long_side,
            Background::Transparent,
        );
        let (pixels, channel_size) = reference.read_document(channel).expect("document");
        assert_eq!(channel_size, size);
        pixels
    };
    let albedo = channel(DisplayChannel::Albedo);
    let depth = channel(DisplayChannel::Depth);
    let root_tip = channel(DisplayChannel::RootTip);
    let id = channel(DisplayChannel::Id);
    let spec = channel(DisplayChannel::Spec);
    let direction = channel(DisplayChannel::Direction);

    let mut covered = 0usize;
    for i in 0..(size[0] * size[1]) as usize {
        let at = i * 4;
        // One coverage for all: the alpha of the colour and of the flow map.
        assert_eq!(color[at + 3], albedo[at + 3], "coverage at texel {i}");
        assert_eq!(flow[at + 3], direction[at + 3], "coverage at texel {i}");
        assert_eq!(
            albedo[at + 3],
            depth[at + 3],
            "the channels share their coverage"
        );
        // The data map: one channel per component, premultiplied as rendered.
        assert_eq!(data[at], depth[at], "depth at texel {i}");
        assert_eq!(data[at + 1], root_tip[at], "root-tip at texel {i}");
        assert_eq!(data[at + 2], id[at], "id at texel {i}");
        assert_eq!(data[at + 3], spec[at], "specular at texel {i}");
        assert_eq!(
            &flow[at..at + 2],
            &direction[at..at + 2],
            "direction at texel {i}"
        );

        // Colour: the encoded albedo, linearised, premultiplied, stored sRGB-encoded.
        let a = f32::from(albedo[at + 3]) / 255.0;
        if albedo[at + 3] == 255 {
            covered += 1;
            for c in 0..3 {
                let difference = i32::from(color[at + c]) - i32::from(albedo[at + c]);
                assert!(
                    difference.abs() <= 1,
                    "fully covered hair keeps its encoded colour: {} vs {}",
                    color[at + c],
                    albedo[at + c]
                );
            }
        } else if albedo[at + 3] >= 64 {
            for c in 0..3 {
                let encoded = f32::from(albedo[at + c]) / 255.0 / a;
                let expected = linear_to_srgb(srgb_to_linear(encoded.min(1.0)) * a) * 255.0;
                let difference = f32::from(color[at + c]) - expected;
                // The source has 8 bit of "colour x coverage": the less coverage, the
                // coarser the colour that can be recovered from it.
                assert!(
                    difference.abs() <= 3.0 + 2.0 / a,
                    "{difference} at coverage {a}"
                );
            }
        }
    }
    assert!(
        covered > 1000,
        "the sample has fully covered hair ({covered})"
    );
}

/// Compares every mip level on the GPU with the CPU filter applied to the level above it.
fn check_mips(maps: &LiveMaps, map: HairMap, srgb: bool) {
    let (mut previous, base_size) = maps.read_level(FIRST, map, 0).expect("level 0");
    assert_eq!(maps.level_count(FIRST), mip_level_count(base_size));
    for level in 1..maps.level_count(FIRST) {
        let (pixels, size) = maps.read_level(FIRST, map, level).expect("mip level");
        assert_eq!(size, mip_size(base_size, level), "{map:?} level {level}");

        let mut source = to_f32(&previous);
        if srgb {
            // The GPU filters an sRGB texture in linear light; alpha is never encoded.
            for p in source.chunks_exact_mut(4) {
                for c in &mut p[..3] {
                    *c = srgb_to_linear(*c);
                }
            }
        }
        let (mut expected, expected_size) = downsample(&source, mip_size(base_size, level - 1));
        assert_eq!(expected_size, size);
        if srgb {
            for p in expected.chunks_exact_mut(4) {
                for c in &mut p[..3] {
                    *c = linear_to_srgb(*c);
                }
            }
        }
        let worst = pixels
            .iter()
            .zip(&expected)
            .map(|(gpu, cpu)| (f32::from(*gpu) - cpu * 255.0).abs())
            .fold(0.0f32, f32::max);
        // Rounding to 8 bit, and for sRGB the steep start of the curve.
        let tolerance = if srgb { 2.5 } else { 1.0 };
        assert!(
            worst <= tolerance,
            "{map:?} level {level} ({size:?}): off by {worst}"
        );
        previous = pixels;
    }
}

#[test]
fn gpu_mips_are_the_box_filter_of_the_cpu_reference() {
    let Some(gpu) = gpu() else { return };
    let project = project();
    // 250 x 125 halves to odd sizes (125 x 62, 31 x 15, …): the footprints of three texels.
    for long_side in [256, 250] {
        let mut maps = LiveMaps::new(&gpu.device, &gpu.queue);
        maps.set_settings(settings(long_side, 6));
        gpu.catch_errors(|| maps.finish(&project, 1, &first_only()))
            .expect("no GPU validation error");
        check_mips(&maps, HairMap::Data, false);
        check_mips(&maps, HairMap::Flow, false);
        check_mips(&maps, HairMap::Color, true);
    }
}

#[test]
fn distant_hair_keeps_its_coverage_and_its_colour() {
    let Some(gpu) = gpu() else { return };
    let project = project();
    let mut maps = LiveMaps::new(&gpu.device, &gpu.queue);
    maps.set_settings(settings(1024, 6));
    gpu.catch_errors(|| maps.finish(&project, 1, &first_only()))
        .expect("no GPU validation error");

    // Mean coverage and mean colour of the hair (linear, weighted by coverage) per level.
    let summary = |level: u32| {
        let (pixels, _) = maps
            .read_level(FIRST, HairMap::Color, level)
            .expect("level");
        let mut coverage = 0.0f64;
        let mut colour = [0.0f64; 3];
        for p in pixels.chunks_exact(4) {
            coverage += f64::from(p[3]) / 255.0;
            for c in 0..3 {
                // Premultiplied: the sum of "colour x coverage".
                colour[c] += f64::from(srgb_to_linear(f32::from(p[c]) / 255.0));
            }
        }
        let texels = (pixels.len() / 4) as f64;
        (coverage / texels, colour.map(|c| c / coverage.max(1e-9)))
    };
    let (base_coverage, base_colour) = summary(0);
    assert!(
        base_coverage > 0.1 && base_coverage < 0.9,
        "{base_coverage}"
    );
    for level in [1, 2, 4, 6, maps.level_count(FIRST) - 1] {
        let (coverage, colour) = summary(level);
        // Averaged, not thresholded: the hair does not thin out with the distance …
        assert!(
            (coverage - base_coverage).abs() < 0.01,
            "level {level}: coverage {coverage} instead of {base_coverage}"
        );
        // … and it does not mix with the empty background: no dark fringes.
        for c in 0..3 {
            assert!(
                (colour[c] - base_colour[c]).abs() < 0.02,
                "level {level}: colour {colour:?} instead of {base_colour:?}"
            );
        }
    }
}

/// The sample head as a scene, imported from a `.glb` like the application would.
fn sample_view(name: &str) -> SceneView {
    let bytes = sample::head_with_hair_glb(&project()).expect("the sample scene");
    let path = out_dir(name).join("HeadHair.glb");
    std::fs::write(&path, bytes).expect("write the sample scene");
    let scene = import_file(&path).expect("the importer reads the sample scene");
    let mut view = SceneView::from_scene("HeadHair.glb", None, scene);
    // The import puts every mesh into PBR-Default (`3D-3`); the sample project names the
    // hair meshes.
    assert!(view.apply_project_shading(&project().scene));
    view
}

struct Viewport {
    gpu: HeadlessGpu,
    renderer: ViewportRenderer,
    view: SceneView,
}

impl Viewport {
    const SIZE: [u32; 2] = [320, 320];

    fn new(name: &str) -> Option<Self> {
        let gpu = gpu()?;
        let mut renderer =
            ViewportRenderer::new(&gpu.device, &gpu.queue, EnvironmentSource::Builtin);
        // The environment is computed in a worker thread.
        let started = std::time::Instant::now();
        loop {
            renderer.poll_background(None);
            if !renderer.work_pending() {
                break;
            }
            assert!(
                started.elapsed().as_secs() < 120,
                "the environment never arrived"
            );
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let mut view = sample_view(name);
        // From behind, where the long cards hang.
        view.camera.yaw = 150f32.to_radians();
        view.camera.pitch = 10f32.to_radians();
        view.camera.distance *= 0.62;
        Some(Self {
            gpu,
            renderer,
            view,
        })
    }

    fn with_maps(self) -> Self {
        self.with_maps_of(&project())
    }

    /// Renders the live maps of `project` and assigns them as its slots say.
    fn with_maps_of(mut self, project: &Project) -> Self {
        self.renderer.set_hair_map_settings(settings(1024, 6));
        let renderer = &mut self.renderer;
        // What each slot of the hair meshes shows: its assignment, or the material IDs in
        // turn (`Project::shown_materials`).
        renderer.set_hair_slots(&self.view.hair_slots(project));
        self.gpu
            .catch_errors(|| {
                while {
                    renderer.update_hair_maps(project, 1);
                    renderer.hair_maps_pending()
                } {}
            })
            .expect("no GPU validation error");
        self
    }

    fn hide_head(&mut self) {
        let head = self
            .view
            .scene()
            .and_then(|scene| scene.meshes.iter().find(|m| m.name == "SM_Head"))
            .map(|mesh| mesh.id)
            .expect("the sample has a head");
        self.view.set_mesh_hidden(head, true);
    }

    /// Renders and returns the picture: sRGB-encoded, alpha = share of the pixel drawn.
    fn render(&mut self) -> Vec<u8> {
        let (renderer, view) = (&mut self.renderer, &mut self.view);
        self.gpu
            .catch_errors(|| renderer.render(view, Self::SIZE, None))
            .expect("no GPU validation error")
            .expect("the scene is ready");
        let (pixels, size) = self.renderer.read_output().expect("the picture");
        assert_eq!(size, Self::SIZE);
        pixels
    }
}

/// Sum of the alpha of all pixels in pixels: how much of the picture is covered.
fn coverage(pixels: &[u8]) -> f64 {
    pixels
        .chunks_exact(4)
        .map(|p| f64::from(p[3]) / 255.0)
        .sum()
}

/// Mean absolute difference of the colour channels, in 8 bit steps.
fn difference(a: &[u8], b: &[u8]) -> f64 {
    let sum: f64 = a
        .chunks_exact(4)
        .zip(b.chunks_exact(4))
        .map(|(p, q)| {
            (0..3)
                .map(|c| (f64::from(p[c]) - f64::from(q[c])).abs())
                .sum::<f64>()
        })
        .sum();
    sum / (a.len() / 4) as f64
}

#[test]
fn unlit_hair_is_a_black_silhouette_with_the_same_coverage() {
    let Some(viewport) = Viewport::new("unlit") else {
        return;
    };
    let mut viewport = viewport.with_maps();
    viewport.hide_head();

    let lit = viewport.render();
    viewport.renderer.set_hair_params(HairParams {
        unlit: true,
        ..HairParams::default()
    });
    assert!(viewport.renderer.hair_params().unlit);
    let unlit = viewport.render();

    let mut hair_pixels = 0;
    let mut lit_brightness = 0u64;
    for (p, q) in lit.chunks_exact(4).zip(unlit.chunks_exact(4)) {
        // Only the colour changes: the silhouette is the same in both pictures.
        assert_eq!(p[3], q[3], "unlit changes the coverage");
        assert_eq!(&q[..3], &[0, 0, 0], "unlit hair is black");
        if p[3] == 255 {
            hair_pixels += 1;
            lit_brightness += u64::from(p[0]);
        }
    }
    assert!(
        hair_pixels > 5000,
        "the hair fills part of the picture ({hair_pixels})"
    );
    assert!(
        lit_brightness / hair_pixels > 60,
        "lit hair is not dark ({})",
        lit_brightness / hair_pixels
    );
}

#[test]
fn a_channel_view_shows_the_maps_unlit_with_the_same_silhouette() {
    let Some(viewport) = Viewport::new("channel_view") else {
        return;
    };
    let mut viewport = viewport.with_maps();
    viewport.hide_head();

    let lit = viewport.render();
    let mut pictures = Vec::new();
    for view in [
        HairView::Albedo,
        HairView::Alpha,
        HairView::Depth,
        HairView::RootTip,
        HairView::Id,
        HairView::Direction,
        HairView::Specular,
    ] {
        viewport.renderer.set_hair_view(view);
        assert_eq!(viewport.renderer.hair_view(), view);
        let picture = viewport.render();
        for (p, q) in lit.chunks_exact(4).zip(picture.chunks_exact(4)) {
            assert_eq!(p[3], q[3], "{view:?} changes the coverage");
        }
        assert!(
            difference(&lit, &picture) > 1.0,
            "{view:?} looks like the shaded hair"
        );
        pictures.push((view, picture));
    }
    // No two views show the same picture.
    for (i, (a, picture_a)) in pictures.iter().enumerate() {
        for (b, picture_b) in &pictures[i + 1..] {
            assert!(
                difference(picture_a, picture_b) > 0.5,
                "{a:?} and {b:?} look the same"
            );
        }
    }

    let full = |picture: &[u8]| -> Vec<[u8; 3]> {
        picture
            .chunks_exact(4)
            .filter(|p| p[3] == 255)
            .map(|p| [p[0], p[1], p[2]])
            .collect()
    };
    let of = |view: HairView| -> Vec<[u8; 3]> {
        let picture = &pictures.iter().find(|(v, _)| *v == view).expect("view").1;
        full(picture)
    };
    // Alpha: every hair pixel is white.
    assert!(of(HairView::Alpha).iter().all(|p| *p == [255, 255, 255]));
    // The data channels are grey, the direction channel has no blue.
    for view in [
        HairView::Depth,
        HairView::RootTip,
        HairView::Id,
        HairView::Specular,
    ] {
        assert!(
            of(view).iter().all(|p| p[0] == p[1] && p[1] == p[2]),
            "{view:?} is not grey"
        );
    }
    assert!(of(HairView::Direction).iter().all(|p| p[2] == 0));
    // The depth channel never goes below its back layer (0.2), the hair of the sample is
    // brown: more red than blue.
    assert!(of(HairView::Depth).iter().all(|p| p[0] >= 45));
    let albedo = of(HairView::Albedo);
    let sum = |c: usize| albedo.iter().map(|p| u64::from(p[c])).sum::<u64>();
    assert!(sum(0) > sum(2), "the sample hair is brown");
    // A view wins over Unlit, and Shaded brings back exactly the lit picture.
    viewport.renderer.set_hair_params(HairParams {
        unlit: true,
        ..HairParams::default()
    });
    viewport.renderer.set_hair_view(HairView::Alpha);
    assert_eq!(full(&viewport.render()), of(HairView::Alpha));
    viewport.renderer.set_hair_params(HairParams::default());
    viewport.renderer.set_hair_view(HairView::Shaded);
    assert_eq!(viewport.render(), lit);
}

#[test]
fn the_parameters_change_the_picture_without_changing_the_silhouette() {
    let Some(viewport) = Viewport::new("params") else {
        return;
    };
    let mut viewport = viewport.with_maps();
    viewport.hide_head();

    let default = viewport.render();
    // Nothing changed: the same picture, bit for bit (the dither is fixed, not animated).
    assert_eq!(
        viewport.render(),
        default,
        "rendering twice gives the same picture"
    );

    type Change = fn(&mut HairParams);
    let changes: [(&str, Change); 5] = [
        ("scatter", |p| p.scatter = 0.0),
        ("specular", |p| p.specular = 1.0),
        ("roughness", |p| p.roughness = 0.8),
        ("tangent", |p| p.tangent = 1.0),
        ("backlit", |p| p.backlit = 0.0),
    ];
    for (name, change) in changes {
        let mut params = HairParams::default();
        change(&mut params);
        viewport.renderer.set_hair_params(params);
        let picture = viewport.render();
        assert_eq!(
            coverage(&picture),
            coverage(&default),
            "{name} moves no hair"
        );
        let changed = difference(&picture, &default);
        assert!(changed > 0.05, "{name} changes the shading ({changed})");
    }

    // Back to the defaults gives the first picture again.
    viewport.renderer.set_hair_params(HairParams::default());
    assert_eq!(viewport.render(), default);
}

#[test]
fn the_hair_group_draws_hair_and_the_default_group_whole_cards() {
    let Some(viewport) = Viewport::new("groups") else {
        return;
    };
    let mut viewport = viewport.with_maps();
    viewport.hide_head();
    let hair = viewport.render();
    let hair_coverage = coverage(&hair);

    // Without live maps the placeholder shows the cards as solid sheets.
    viewport.renderer.clear_hair_maps();
    let placeholder = coverage(&viewport.render());
    assert!(
        placeholder > hair_coverage * 1.02,
        "solid cards cover more than hair: {placeholder} vs {hair_coverage}"
    );

    // Moved into PBR-Default the meshes are opaque cards of the PBR pass.
    let ids: Vec<_> = viewport
        .view
        .scene()
        .map(|scene| scene.meshes.iter().map(|m| m.id).collect())
        .unwrap_or_default();
    for id in &ids {
        viewport
            .view
            .set_shading_group(*id, ShadingGroup::PbrDefault);
    }
    let default_group = viewport.render();
    let solid = coverage(&default_group);
    assert!(
        (solid - placeholder).abs() < placeholder * 0.01,
        "{solid} vs {placeholder}"
    );
    assert!(
        difference(&default_group, &hair) > 1.0,
        "the shaders differ"
    );
}

/// `MAT-6`: a mesh with two material slots shows two material IDs at once. The fringe mesh
/// of the sample has the slots `M_Hair_Fringe` (the fringe) and `M_Hair` (two strands beside
/// it); the fringe slot gets a material ID whose hair is bright red.
#[test]
fn each_material_slot_shows_the_maps_of_its_material_id() {
    let Some(mut viewport) = Viewport::new("slots") else {
        return;
    };
    // From the front, where the fringe is.
    viewport.view.camera.yaw = 0.0;
    viewport.hide_head();
    let is_red = |p: &[u8]| p[3] > 128 && p[0] > 90 && p[0] > p[1].saturating_mul(3);
    let red = |pixels: &[u8]| pixels.chunks_exact(4).filter(|p| is_red(p)).count();

    // One material ID, every slot automatic: the hair is brown everywhere.
    let mut viewport = viewport.with_maps_of(&project());
    assert_eq!(viewport.renderer.hair_materials(), ["m1"]);
    let brown = viewport.render();
    assert_eq!(red(&brown), 0);

    // A second material ID: the same cards, all hair red.
    let mut project = project();
    let mut second = project.materials[0].clone();
    second.id = "m2".into();
    second.name = "Red".into();
    for (n, card) in second.cards.iter_mut().enumerate() {
        card.id = format!("r{n}");
        for (k, strand) in card.all_strands_mut().enumerate() {
            strand.id = format!("r{n}s{k}");
            strand.col_root = "#ff0000".into();
            strand.col_tip = "#ff0000".into();
            strand.mods.clear();
        }
        for (k, spline) in card.splines.iter_mut().enumerate() {
            spline.id = format!("r{n}p{k}");
        }
    }
    project.materials.push(second);
    // Nothing is assigned: the slots show the material IDs in turn (A2). The hair has two
    // materials, the fringe has the second, so the fringe slot shows the red material ID;
    // the other slot of the same mesh and the other meshes stay brown.
    let mut viewport = viewport.with_maps_of(&project);
    assert_eq!(viewport.renderer.hair_materials(), ["m1", "m2"]);
    let mixed = viewport.render();
    let red_fringe = red(&mixed);
    assert!(red_fringe > 300, "the fringe is red: {red_fringe} pixels");
    let still_brown = mixed
        .chunks_exact(4)
        .filter(|p| p[3] > 128 && !is_red(p))
        .count();
    assert!(still_brown > red_fringe, "the long hair keeps its texture");

    // Assigning by hand what the slot shows anyway changes nothing in the picture.
    project
        .scene
        .set_slot("Hair_Fringe", sample::SLOT_HAIR_FRINGE, Some("m2"));
    let mut viewport = viewport.with_maps_of(&project);
    assert!(difference(&viewport.render(), &mixed) < 0.01);

    // An assignment goes first: the fringe slot on the first material ID, and the hair is
    // brown everywhere again. Nothing shows the second material ID, so it costs no maps.
    project
        .scene
        .set_slot("Hair_Fringe", sample::SLOT_HAIR_FRINGE, Some("m1"));
    let mut viewport = viewport.with_maps_of(&project);
    assert_eq!(viewport.renderer.hair_materials(), ["m1"]);
    assert!(difference(&viewport.render(), &brown) < 0.01);

    // The other slot of the fringe mesh on the red one by hand, the fringe automatic
    // again: more red than the fringe alone, but not everything.
    project.scene.slots.clear();
    project
        .scene
        .set_slot("Hair_Fringe", sample::SLOT_HAIR, Some("m2"));
    let mut viewport = viewport.with_maps_of(&project);
    let both = red(&viewport.render());
    assert!(both > red_fringe + 50, "{both} vs {red_fringe}");

    // Released again: the automatic picture.
    project.scene.slots.clear();
    let mut viewport = viewport.with_maps_of(&project);
    assert_eq!(viewport.renderer.hair_materials(), ["m1", "m2"]);
    assert!(difference(&viewport.render(), &mixed) < 0.01);
}

/// Mean brightness of each picture over the pixels that show the head (grey, opaque) in
/// all of them, and the number of those pixels.
fn head_brightness(pictures: &[&[u8]]) -> (Vec<f64>, usize) {
    let is_head = |p: &[u8]| p[3] == 255 && p[0].abs_diff(p[1]) < 6 && p[1].abs_diff(p[2]) < 6;
    let pixels = pictures[0].len() / 4;
    let common: Vec<usize> = (0..pixels)
        .filter(|i| pictures.iter().all(|p| is_head(&p[i * 4..i * 4 + 4])))
        .collect();
    let means = pictures
        .iter()
        .map(|p| {
            common.iter().map(|i| f64::from(p[i * 4])).sum::<f64>() / common.len().max(1) as f64
        })
        .collect();
    (means, common.len())
}

#[test]
fn hair_casts_a_shadow_through_its_alpha() {
    let Some(viewport) = Viewport::new("shadow") else {
        return;
    };
    let mut viewport = viewport.with_maps();
    // From the front: the fringe shadows the forehead. Without SSAO, so that the shadow map
    // is the only way the hair can darken the head.
    viewport.view.camera.yaw = 0.0;
    viewport.view.view_modes.ssao = false;
    let hair: Vec<_> = viewport
        .view
        .scene()
        .map(|scene| {
            scene
                .meshes
                .iter()
                .filter(|m| m.name != "SM_Head")
                .map(|m| m.id)
                .collect()
        })
        .unwrap_or_default();
    assert_eq!(hair.len(), 4);
    let pair = |viewport: &mut Viewport| {
        for id in &hair {
            viewport.view.set_mesh_hidden(*id, false);
        }
        let with_hair = viewport.render();
        for id in &hair {
            viewport.view.set_mesh_hidden(*id, true);
        }
        (with_hair, viewport.render())
    };

    let (with_hair, without_hair) = pair(&mut viewport);
    // With the solid placeholder cards the shadow must be darker than with hair: the shadow
    // follows the coverage of the texture.
    viewport.renderer.clear_hair_maps();
    let (with_cards, _) = pair(&mut viewport);
    let (means, count) = head_brightness(&[&with_hair, &with_cards, &without_hair]);
    let (hair_shadow, card_shadow, open) = (means[0], means[1], means[2]);
    assert!(count > 2000, "the face is visible ({count} pixels)");
    assert!(
        hair_shadow < open - 0.5,
        "hair darkens the head below it: {hair_shadow} vs {open}"
    );
    assert!(
        card_shadow < hair_shadow - 0.5,
        "cards shadow more than hair: {card_shadow} vs {hair_shadow}"
    );

    // Shadows off: the hair no longer changes the head.
    viewport.view.view_modes.shadows = false;
    let (with_hair, without_hair) = pair(&mut viewport);
    // Where there is hair, a third picture shows: the same with the hair unlit (black). A
    // pixel that is the same in both holds no hair. (Dark hair with its white highlight is
    // as grey as the head, `3D-11`, so the colour does not tell the two apart.)
    for id in &hair {
        viewport.view.set_mesh_hidden(*id, false);
    }
    viewport.renderer.set_hair_params(HairParams {
        unlit: true,
        ..HairParams::default()
    });
    let black_hair = viewport.render();
    let (mut free, mut changed) = (0u64, 0u64);
    for ((p, q), r) in with_hair
        .chunks_exact(4)
        .zip(black_hair.chunks_exact(4))
        .zip(without_hair.chunks_exact(4))
    {
        if p == q {
            free += 1;
            changed += u64::from(p[0].abs_diff(r[0]));
        }
    }
    assert!(
        free > 20_000,
        "most of the picture is free of hair ({free})"
    );
    assert!(
        (changed as f64 / free as f64) < 0.1,
        "{changed} steps over {free} pixels"
    );
    eprintln!("head under hair {hair_shadow:.1}, under cards {card_shadow:.1}, open {open:.1}");
}

// --- Progressive anti-aliasing of the standing picture (spec `3D-9`) -----------------------

impl Viewport {
    /// Renders until the standing picture has all its samples; returns the picture and the
    /// number of calls of `render` that took.
    fn refine(&mut self) -> (Vec<u8>, u32) {
        let mut pixels = self.render();
        let mut calls = 1;
        while self.renderer.refining() {
            pixels = self.render();
            calls += 1;
            assert!(calls < 200, "the picture never finishes");
        }
        (pixels, calls)
    }

    fn mesh(&self, name: &str) -> fhs_render::scene::MeshId {
        self.view
            .scene()
            .and_then(|scene| scene.meshes.iter().find(|m| m.name == name))
            .map(|mesh| mesh.id)
            .unwrap_or_else(|| panic!("the sample has a mesh {name}"))
    }
}

/// Root mean square difference of two pictures over all four channels, in 8 bit steps.
fn rms(a: &[u8], b: &[u8]) -> f64 {
    let sum: f64 = a
        .iter()
        .zip(b)
        .map(|(p, q)| (f64::from(*p) - f64::from(*q)).powi(2))
        .sum();
    (sum / a.len() as f64).sqrt()
}

/// Centre of the alpha of a picture in pixels: where the drawn part sits.
fn centre(pixels: &[u8], size: [u32; 2]) -> [f64; 2] {
    let (mut x, mut y, mut weight) = (0.0, 0.0, 0.0);
    for (index, p) in pixels.chunks_exact(4).enumerate() {
        let alpha = f64::from(p[3]);
        x += alpha * (index as u32 % size[0]) as f64;
        y += alpha * (index as u32 / size[0]) as f64;
        weight += alpha;
    }
    [x / weight, y / weight]
}

/// How many different alpha values a picture has.
fn alpha_levels(pixels: &[u8]) -> usize {
    let mut seen = [false; 256];
    for p in pixels.chunks_exact(4) {
        seen[usize::from(p[3])] = true;
    }
    seen.iter().filter(|s| **s).count()
}

#[test]
fn a_renderer_refines_only_when_asked_and_the_plain_frame_is_the_same_at_every_level() {
    use fhs_render::render::refine::AntiAliasing;
    let Some(viewport) = Viewport::new("refine_plain") else {
        return;
    };
    let mut viewport = viewport.with_maps();
    assert_eq!(viewport.renderer.anti_aliasing(), AntiAliasing::Off);

    // Off: every call draws the same finished picture anew.
    let plain = viewport.render();
    assert_eq!(viewport.render(), plain);
    assert!(!viewport.renderer.refining());
    assert_eq!(viewport.renderer.refine_progress(), (0, 0));
    assert_eq!(viewport.renderer.refine_memory(), 0);
    let stats = viewport.renderer.render_stats();
    assert_eq!((stats.frames, stats.samples, stats.idle), (2, 0, 0));

    // With a level, the first picture after any change is that plain frame, bit for bit:
    // this is what the viewport shows while something moves.
    for level in [AntiAliasing::Standard, AntiAliasing::High] {
        viewport.renderer.set_anti_aliasing(AntiAliasing::Off);
        viewport.renderer.set_anti_aliasing(level);
        assert!(
            !viewport.renderer.refining(),
            "no picture of this level yet"
        );
        assert_eq!(viewport.render(), plain, "{level:?}");
        assert!(viewport.renderer.refining());
        assert_eq!(viewport.renderer.refine_progress(), (0, level.samples()));
    }
}

#[test]
fn a_standing_picture_gets_its_samples_and_then_costs_nothing() {
    use fhs_render::render::refine::AntiAliasing;
    let Some(viewport) = Viewport::new("refine_idle") else {
        return;
    };
    let mut viewport = viewport.with_maps();
    viewport.renderer.set_anti_aliasing(AntiAliasing::Standard);
    let plain = viewport.render();
    let (refined, calls) = viewport.refine();
    // One call with two pictures (the plain one again and the first shifted one), then one
    // picture per call.
    assert_eq!(calls, 15);
    assert_eq!(viewport.renderer.refine_progress(), (16, 16));
    let stats = viewport.renderer.render_stats();
    assert_eq!((stats.frames, stats.samples, stats.idle), (1, 16, 0));
    assert_ne!(refined, plain);
    assert_eq!(
        viewport.renderer.refine_memory(),
        u64::from(Viewport::SIZE[0] * Viewport::SIZE[1]) * 12
    );

    // Nothing changes: further calls draw nothing and leave the picture alone.
    for _ in 0..5 {
        assert_eq!(viewport.render(), refined);
    }
    let stats = viewport.renderer.render_stats();
    assert_eq!((stats.frames, stats.samples, stats.idle), (1, 16, 5));
    assert!(!viewport.renderer.refining());

    // A higher level adds to what is there; a lower one keeps it.
    viewport.renderer.set_anti_aliasing(AntiAliasing::High);
    assert!(viewport.renderer.refining());
    let (high, calls) = viewport.refine();
    assert_eq!(viewport.renderer.refine_progress(), (64, 64));
    // Two pictures per call at this level.
    assert_eq!(calls, 24);
    assert_eq!(viewport.renderer.render_stats().frames, 1);
    viewport.renderer.set_anti_aliasing(AntiAliasing::Standard);
    assert!(!viewport.renderer.refining());
    assert_eq!(viewport.render(), high);

    // Off gives the textures back and draws the plain frame again.
    viewport.renderer.set_anti_aliasing(AntiAliasing::Off);
    assert_eq!(viewport.renderer.refine_memory(), 0);
    assert_eq!(viewport.render(), plain);
    assert_eq!(viewport.renderer.render_stats().frames, 2);

    // The same picture again from the start: the refinement has no chance in it.
    viewport.renderer.set_anti_aliasing(AntiAliasing::Standard);
    viewport.render();
    assert_eq!(viewport.refine().0, refined);
}

#[test]
fn the_refined_picture_is_smooth_and_sits_where_the_plain_one_sits() {
    use fhs_render::render::refine::AntiAliasing;
    let Some(viewport) = Viewport::new("refine_quality") else {
        return;
    };
    let mut viewport = viewport.with_maps();
    // Hair only and from a distance: most hairs are thinner than a pixel.
    viewport.hide_head();
    viewport.view.camera.distance *= 2.0;

    viewport.renderer.set_anti_aliasing(AntiAliasing::Standard);
    let plain = viewport.render();
    let (standard, _) = viewport.refine();
    viewport.renderer.set_anti_aliasing(AntiAliasing::High);
    let (high, _) = viewport.refine();

    // The plain frame knows five amounts of coverage (0 to 4 samples); the refined one a
    // smooth range.
    assert!(alpha_levels(&plain) <= 5, "{}", alpha_levels(&plain));
    assert!(alpha_levels(&standard) > 40, "{}", alpha_levels(&standard));

    // 64 pictures are the reference: 16 pictures are much closer to it than the plain frame.
    let (plain_error, standard_error) = (rms(&plain, &high), rms(&standard, &high));
    eprintln!("error against 64 pictures: plain {plain_error:.2}, 16 pictures {standard_error:.2}");
    assert!(
        plain_error > 4.0,
        "the plain frame is grainy: {plain_error}"
    );
    assert!(
        standard_error < plain_error / 4.0,
        "{standard_error} vs {plain_error}"
    );

    // The dither keeps the mean coverage, and so does the refinement: the hair is neither
    // thinner nor thicker, and it has not moved.
    let (before, after) = (coverage(&plain), coverage(&high));
    assert!(
        (before - after).abs() < before * 0.01,
        "coverage {before} vs {after}"
    );
    let (a, b) = (
        centre(&plain, Viewport::SIZE),
        centre(&high, Viewport::SIZE),
    );
    assert!(
        (a[0] - b[0]).abs() < 0.05 && (a[1] - b[1]).abs() < 0.05,
        "the picture moved: {a:?} vs {b:?}"
    );
}

#[test]
fn opaque_meshes_keep_their_look_and_get_smoother_edges() {
    use fhs_render::render::refine::AntiAliasing;
    let Some(mut viewport) = Viewport::new("refine_opaque") else {
        return;
    };
    // Every mesh in PBR-Default: the head and the cards as solid sheets, no hair shader.
    let ids: Vec<_> = viewport
        .view
        .scene()
        .map(|scene| scene.meshes.iter().map(|m| m.id).collect())
        .unwrap_or_default();
    for id in ids {
        viewport
            .view
            .set_shading_group(id, ShadingGroup::PbrDefault);
    }
    viewport.renderer.set_anti_aliasing(AntiAliasing::Standard);
    let plain = viewport.render();
    let (refined, _) = viewport.refine();

    // Inside the surfaces nothing changes beyond rounding; the whole picture stays close.
    let size = Viewport::SIZE;
    let at = |pixels: &[u8], x: u32, y: u32| {
        let index = ((y * size[0] + x) * 4) as usize;
        [
            pixels[index],
            pixels[index + 1],
            pixels[index + 2],
            pixels[index + 3],
        ]
    };
    let (mut inside, mut worst) = (0u32, 0i32);
    for y in 2..size[1] - 2 {
        for x in 2..size[0] - 2 {
            // Flat in the plain frame: all neighbours within a few steps.
            let centre = at(&plain, x, y);
            let flat = (-2i32..=2).all(|dy| {
                (-2i32..=2).all(|dx| {
                    let p = at(&plain, (x as i32 + dx) as u32, (y as i32 + dy) as u32);
                    (0..4).all(|c| (i32::from(p[c]) - i32::from(centre[c])).abs() <= 2)
                })
            });
            if flat && centre[3] == 255 {
                inside += 1;
                let q = at(&refined, x, y);
                for c in 0..4 {
                    worst = worst.max((i32::from(q[c]) - i32::from(centre[c])).abs());
                }
            }
        }
    }
    assert!(
        inside > 5000,
        "the head fills part of the picture ({inside})"
    );
    assert!(worst <= 3, "flat surfaces changed by {worst} steps");
    // Edges: 4 samples give five amounts of coverage, 64 a smooth range.
    assert!(alpha_levels(&plain) <= 5);
    assert!(alpha_levels(&refined) > 20, "{}", alpha_levels(&refined));
    let (a, b) = (centre(&plain, size), centre(&refined, size));
    assert!(
        (a[0] - b[0]).abs() < 0.02 && (a[1] - b[1]).abs() < 0.02,
        "{a:?} vs {b:?}"
    );
}

#[test]
fn every_change_of_the_picture_starts_over_with_the_plain_frame() {
    use fhs_render::render::refine::AntiAliasing;
    let Some(viewport) = Viewport::new("refine_restart") else {
        return;
    };
    let mut viewport = viewport.with_maps();
    let head = viewport.mesh("SM_Head");
    let hair = viewport.mesh("Hair_Long_Back");

    // What the viewport shows without refinement, for a state of the scene.
    fn plain_of(viewport: &mut Viewport) -> Vec<u8> {
        viewport.renderer.set_anti_aliasing(AntiAliasing::Off);
        let plain = viewport.render();
        viewport.renderer.set_anti_aliasing(AntiAliasing::Standard);
        plain
    }

    viewport.renderer.set_anti_aliasing(AntiAliasing::Standard);
    viewport.render();
    let (mut last, _) = viewport.refine();
    type Change = (&'static str, Box<dyn Fn(&mut Viewport)>);
    let changes: Vec<Change> = vec![
        ("camera turned", Box::new(|v| v.view.camera.yaw += 0.01)),
        (
            "camera moved",
            Box::new(|v| v.view.camera.target.y += 0.002),
        ),
        ("zoom", Box::new(|v| v.view.camera.distance *= 1.01)),
        ("light turned", Box::new(|v| v.view.light_yaw += 0.3)),
        (
            "shadows off",
            Box::new(|v| v.view.view_modes.shadows = false),
        ),
        ("SSAO off", Box::new(|v| v.view.view_modes.ssao = false)),
        (
            "hair slider",
            Box::new(|v| {
                v.renderer.set_hair_params(HairParams {
                    roughness: 0.6,
                    ..HairParams::default()
                })
            }),
        ),
        (
            "unlit",
            Box::new(|v| {
                v.renderer.set_hair_params(HairParams {
                    unlit: true,
                    ..HairParams::default()
                })
            }),
        ),
        (
            "channel view",
            Box::new(|v| v.renderer.set_hair_view(HairView::Albedo)),
        ),
        (
            "mesh hidden",
            Box::new(move |v| v.view.set_mesh_hidden(hair, true)),
        ),
        (
            "mesh shown",
            Box::new(move |v| v.view.set_mesh_hidden(hair, false)),
        ),
        (
            "mesh into the other group",
            Box::new(move |v| {
                v.view.set_shading_group(hair, ShadingGroup::PbrDefault);
                let slots = v.view.hair_slots(&project());
                v.renderer.set_hair_slots(&slots);
            }),
        ),
        (
            "opaque mesh selected",
            Box::new(move |v| v.view.selection.toggle(head)),
        ),
        (
            "new live maps",
            Box::new(|v| {
                let changed = edited(&project());
                while {
                    v.renderer.update_hair_maps(&changed, 2);
                    v.renderer.hair_maps_pending()
                } {}
            }),
        ),
        ("no live maps", Box::new(|v| v.renderer.clear_hair_maps())),
    ];
    for (name, change) in changes {
        let frames = viewport.renderer.render_stats().frames;
        change(&mut viewport);
        let first = viewport.render();
        assert_eq!(
            viewport.renderer.render_stats().frames,
            frames + 1,
            "{name}: the picture is drawn anew"
        );
        assert_eq!(viewport.renderer.refine_progress().0, 0, "{name}");
        assert!(viewport.renderer.refining(), "{name}");
        assert_ne!(first, last, "{name} changes the picture");
        let (refined, _) = viewport.refine();
        // The first picture after the change is the plain frame of the new state, not a
        // mix with what was there.
        assert_eq!(first, plain_of(&mut viewport), "{name}");
        viewport.render();
        assert_eq!(
            viewport.refine().0,
            refined,
            "{name}: refining gives the same again"
        );
        last = refined;
    }

    // Another environment (the HDRI of the top bar): computed in the background, and the
    // picture starts over when it arrives.
    let frames = viewport.renderer.render_stats().frames;
    viewport
        .renderer
        .set_environment(EnvironmentSource::Hdri("sunset.exr".to_owned()));
    let started = std::time::Instant::now();
    while {
        viewport.renderer.poll_background(None);
        viewport.renderer.work_pending()
    } {
        assert!(
            started.elapsed().as_secs() < 120,
            "the environment never arrived"
        );
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(
        viewport.renderer.take_notices().is_empty(),
        "sunset.exr is there"
    );
    let first = viewport.render();
    assert_eq!(viewport.renderer.render_stats().frames, frames + 1);
    assert_ne!(first, last, "another environment changes the picture");
    viewport.refine();

    // Another size of the viewport: new textures, a new picture.
    let frames = viewport.renderer.render_stats().frames;
    let (renderer, view) = (&mut viewport.renderer, &mut viewport.view);
    viewport
        .gpu
        .catch_errors(|| renderer.render(view, [300, 200], None))
        .expect("no GPU validation error")
        .expect("the scene is ready");
    assert_eq!(viewport.renderer.render_stats().frames, frames + 1);
    assert_eq!(viewport.renderer.refine_progress().0, 0);
    assert_eq!(
        viewport.renderer.refine_memory(),
        0,
        "no samples for this size yet"
    );
}

#[test]
fn selection_and_hover_of_hair_redraw_the_outline_and_keep_the_samples() {
    use fhs_render::render::refine::AntiAliasing;
    let Some(viewport) = Viewport::new("refine_outline") else {
        return;
    };
    let mut viewport = viewport.with_maps();
    let hair = viewport.mesh("Hair_Long_Back");
    // Where two pictures differ.
    let changed = |a: &[u8], b: &[u8]| -> Vec<usize> {
        a.chunks_exact(4)
            .zip(b.chunks_exact(4))
            .enumerate()
            .filter(|(_, (p, q))| p != q)
            .map(|(index, _)| index)
            .collect()
    };

    // The outline in the plain frame: a selected hair mesh is not tinted, so the outline
    // is all that differs. There it must be, with or without refinement.
    let plain = viewport.render();
    viewport.view.selection.toggle(hair);
    let expected = changed(&viewport.render(), &plain);
    assert!(
        expected.len() > 300,
        "the outline is there: {}",
        expected.len()
    );
    viewport.view.selection.toggle(hair);

    viewport.renderer.set_anti_aliasing(AntiAliasing::Standard);
    viewport.render();
    let (refined, _) = viewport.refine();
    let stats = viewport.renderer.render_stats();

    // Only the id picture and the outline are new.
    viewport.view.selection.toggle(hair);
    let selected = viewport.render();
    let after = viewport.renderer.render_stats();
    assert_eq!(after.frames, stats.frames, "the picture is not drawn anew");
    assert_eq!(after.samples, stats.samples, "the samples are kept");
    assert_eq!(after.overlays, stats.overlays + 1);
    assert_eq!(viewport.renderer.refine_progress(), (16, 16));
    assert!(!viewport.renderer.refining());
    // The outline sits exactly where the plain frame has it (the id picture is rendered
    // with the camera that is not shifted), and nothing else of the refined picture changed.
    assert_eq!(changed(&selected, &refined), expected);
    // Once drawn, a standing outline costs nothing either.
    assert_eq!(viewport.render(), selected);
    assert_eq!(viewport.renderer.render_stats().idle, after.idle + 1);

    // In the middle of refining, too: the samples that are there stay.
    viewport.view.camera.yaw += 0.02;
    viewport.render();
    viewport.render();
    let (samples, _) = viewport.renderer.refine_progress();
    assert_eq!(samples, 2);
    viewport.view.selection.toggle(hair);
    let frames = viewport.renderer.render_stats().frames;
    let unselected = viewport.render();
    assert_eq!(viewport.renderer.render_stats().frames, frames);
    assert_eq!(
        viewport.renderer.refine_progress().0,
        3,
        "and one more is added"
    );
    // Without the selection the finished picture is the one of the camera alone.
    let (finished, _) = viewport.refine();
    assert_ne!(unselected, finished);
    viewport.view.camera.yaw += 0.0;
    assert_eq!(viewport.render(), finished);
}

#[test]
fn a_held_refinement_leaves_the_picture_alone_until_it_is_released() {
    use fhs_render::render::refine::AntiAliasing;
    let Some(viewport) = Viewport::new("refine_hold") else {
        return;
    };
    let mut viewport = viewport.with_maps();
    let hair = viewport.mesh("Hair_Long_Back");
    viewport.renderer.set_anti_aliasing(AntiAliasing::Standard);

    // Held (a mouse button is down, the last change is a moment ago): the plain frame
    // stays, and the calls draw nothing.
    viewport.renderer.hold_refinement(true);
    let plain = viewport.render();
    for _ in 0..3 {
        assert_eq!(viewport.render(), plain);
    }
    let stats = viewport.renderer.render_stats();
    assert_eq!((stats.frames, stats.samples, stats.idle), (1, 0, 3));
    assert!(viewport.renderer.refining(), "it still wants its samples");

    // A change is drawn at once, held or not.
    viewport.view.camera.yaw += 0.01;
    let turned = viewport.render();
    assert_ne!(turned, plain);
    assert_eq!(viewport.renderer.render_stats().frames, 2);

    // Selection while held and before any sample: the outline needs the plain frame again.
    viewport.view.selection.toggle(hair);
    let selected = viewport.render();
    assert_ne!(selected, turned);
    let stats = viewport.renderer.render_stats();
    assert_eq!((stats.frames, stats.samples), (3, 0));
    viewport.view.selection.toggle(hair);
    assert_eq!(viewport.render(), turned);

    // Released: the samples come; held again half way: they stay as they are.
    viewport.renderer.hold_refinement(false);
    viewport.render();
    viewport.render();
    assert_eq!(viewport.renderer.refine_progress().0, 3);
    viewport.renderer.hold_refinement(true);
    let half = viewport.render();
    assert_eq!(viewport.render(), half);
    assert_eq!(viewport.renderer.refine_progress().0, 3);
    // The outline over a half refined picture: id picture and outline, no sample.
    let before = viewport.renderer.render_stats();
    viewport.view.selection.toggle(hair);
    assert_ne!(viewport.render(), half);
    let after = viewport.renderer.render_stats();
    assert_eq!(after.frames, before.frames);
    assert_eq!(after.samples, before.samples);
    assert_eq!(after.overlays, before.overlays + 1);
    viewport.view.selection.toggle(hair);
    assert_eq!(viewport.render(), half);

    viewport.renderer.hold_refinement(false);
    viewport.refine();
    assert_eq!(viewport.renderer.refine_progress(), (16, 16));
}
