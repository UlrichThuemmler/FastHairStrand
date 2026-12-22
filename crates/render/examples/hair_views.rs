//! Renders the 3D viewport with the hair shader, without a window, for looking at the result.
//!
//! ```text
//! cargo run -p fhs-render --example hair_views -- [--mesh <file>] [--project <file>]
//!     [--out <folder>] [--size <pixels>|<width>x<height>] [--maps <long side>]
//!     [--only <name part>] [--bench] [--around] [--aa off|standard|high] [--samples <n>]
//!     [--shot <name>,<yaw>,<pitch>,<distance>,<lift>[,<light>]] [--scale <k>]
//!     [--sweep <pictures>,<degrees>]
//! ```
//!
//! Without arguments: `samples/HeadHair.glb` with `samples/LongHair_A.fhs.json` into
//! `target/hair_views/`, one PNG per view (camera angles, parameters, environments), plus the
//! packed hair maps at two mip levels. `--bench` measures instead of writing pictures.
//! `--around` writes four pictures around the head instead (front, side, back, from above),
//! for checking the scene of a sample (`tools/build_strand_samples.py`).
//!
//! `--aa` is the anti-aliasing of the standing picture (spec `3D-9`, default `off`: the plain
//! frame). With `standard` or `high` every view is rendered until it is refined, as the
//! viewport does when nothing moves; `--samples n` stops after n pictures instead. `--shot`
//! names views of its own (repeatable), `--scale k` renders k times as large and averages down
//! (a reference picture), `--sweep n,d` writes n pictures per view with the camera turned by
//! d degrees each time (what a moving camera shows).

use std::path::{Path, PathBuf};
use std::time::Instant;

use fhs_core::Project;
use fhs_render::hair::live_maps::HairMap;
use fhs_render::hair::mips::{linear_to_srgb, srgb_to_linear};
use fhs_render::hair::{HairParams, LiveMapSettings};
use fhs_render::render::environment::EnvironmentSource;
use fhs_render::render::refine::AntiAliasing;
use fhs_render::render::ViewportRenderer;
use fhs_render::scene::import::import_file;
use fhs_render::strands::HeadlessGpu;
use fhs_render::view::SceneView;

/// Prints warnings and errors of the crate (GPU validation errors arrive as log lines).
struct StderrLog;

impl log::Log for StderrLog {
    fn enabled(&self, metadata: &log::Metadata) -> bool {
        metadata.level() <= log::max_level()
    }

    fn log(&self, record: &log::Record) {
        if self.enabled(record.metadata()) {
            eprintln!("[{}] {}", record.level(), record.args());
        }
    }

    fn flush(&self) {}
}

fn workspace_root() -> PathBuf {
    // crates/render -> the workspace.
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
    manifest
        .parent()
        .and_then(Path::parent)
        .unwrap_or(manifest)
        .to_path_buf()
}

struct Args {
    mesh: PathBuf,
    project: PathBuf,
    out: PathBuf,
    /// Width and height of the pictures; `--size 900` or `--size 2260x1400`.
    size: [u32; 2],
    maps: u32,
    only: Option<String>,
    bench: bool,
    around: bool,
    /// `--shot name,yaw,pitch,distance,lift[,light]`: these views instead of the built-in ones.
    custom: Vec<Shot>,
    /// `--scale k`: render k times as large and average down, as a reference picture.
    scale: u32,
    /// `--sweep n,step`: n pictures per view, the camera turned by `step` degrees each time.
    sweep: Option<(u32, f32)>,
    /// `--aa`: anti-aliasing of the standing picture.
    aa: AntiAliasing,
    /// `--samples n`: stop refining after n pictures.
    samples: Option<u32>,
}

fn parse_args() -> Result<Args, String> {
    let root = workspace_root();
    let mut args = Args {
        mesh: root.join("samples/HeadHair.glb"),
        project: root.join("samples/LongHair_A.fhs.json"),
        out: root.join("target/hair_views"),
        size: [900, 900],
        maps: LiveMapSettings::default().long_side,
        only: None,
        bench: false,
        around: false,
        custom: Vec::new(),
        scale: 1,
        sweep: None,
        aa: AntiAliasing::Off,
        samples: None,
    };
    let mut it = std::env::args().skip(1);
    while let Some(arg) = it.next() {
        let mut value = |name: &str| it.next().ok_or_else(|| format!("{name} needs a value"));
        match arg.as_str() {
            "--mesh" => args.mesh = PathBuf::from(value("--mesh")?),
            "--project" => args.project = PathBuf::from(value("--project")?),
            "--out" => args.out = PathBuf::from(value("--out")?),
            "--size" => args.size = parse_size(&value("--size")?)?,
            "--maps" => {
                args.maps = value("--maps")?
                    .parse()
                    .map_err(|e| format!("--maps: {e}"))?
            }
            "--only" => args.only = Some(value("--only")?),
            "--bench" => args.bench = true,
            "--around" => args.around = true,
            "--shot" => args.custom.push(parse_shot(&value("--shot")?)?),
            "--scale" => {
                args.scale = value("--scale")?
                    .parse::<u32>()
                    .map_err(|e| format!("--scale: {e}"))?
                    .clamp(1, 8)
            }
            "--aa" => {
                let text = value("--aa")?;
                args.aa = AntiAliasing::from_key(&text)
                    .ok_or_else(|| format!("--aa: {text} is not off, standard or high"))?;
            }
            "--samples" => {
                args.samples = Some(
                    value("--samples")?
                        .parse()
                        .map_err(|e| format!("--samples: {e}"))?,
                )
            }
            "--sweep" => {
                let text = value("--sweep")?;
                let (count, step) = text
                    .split_once(',')
                    .ok_or("--sweep needs <pictures>,<degrees>")?;
                args.sweep = Some((
                    count.parse().map_err(|e| format!("--sweep: {e}"))?,
                    step.parse().map_err(|e| format!("--sweep: {e}"))?,
                ));
            }
            other => return Err(format!("unknown argument {other}")),
        }
    }
    Ok(args)
}

/// `900` (square) or `2260x1400`.
fn parse_size(text: &str) -> Result<[u32; 2], String> {
    let number = |part: &str| part.parse::<u32>().map_err(|e| format!("--size: {e}"));
    let (width, height) = match text.split_once('x') {
        Some((width, height)) => (number(width)?, number(height)?),
        None => (number(text)?, number(text)?),
    };
    Ok([width.max(16), height.max(16)])
}

/// `name,yaw,pitch,distance,lift[,light]`, the numbers as in [`Shot`].
fn parse_shot(text: &str) -> Result<Shot, String> {
    let mut parts = text.split(',');
    let name = parts.next().filter(|name| !name.is_empty());
    let name = name.ok_or("--shot needs name,yaw,pitch,distance,lift[,light]")?;
    let numbers: Vec<f32> = parts
        .map(|part| {
            part.trim()
                .parse::<f32>()
                .map_err(|e| format!("--shot: {e}"))
        })
        .collect::<Result<_, _>>()?;
    let (&[yaw, pitch, distance, lift], light) = (match numbers.len() {
        4 => Some((&numbers[..4], 0.0)),
        5 => Some((&numbers[..4], numbers[4])),
        _ => None,
    })
    .and_then(|(four, light)| Some((<&[f32; 4]>::try_from(four).ok()?, light)))
    .ok_or("--shot needs name,yaw,pitch,distance,lift[,light]")?;
    // The name lives as long as the program: a handful of views at most.
    let name: &'static str = Box::leak(name.to_owned().into_boxed_str());
    Ok(Shot::new(name)
        .camera(yaw, pitch)
        .zoom(distance, lift)
        .light(light))
}

/// Averages a picture (premultiplied, sRGB-encoded) down by `scale` in linear light.
fn downsample(pixels: &[u8], size: [u32; 2], scale: u32) -> (Vec<u8>, [u32; 2]) {
    let out = [size[0] / scale, size[1] / scale];
    let mut result = Vec::with_capacity((out[0] * out[1] * 4) as usize);
    let weight = 1.0 / (scale * scale) as f32;
    for y in 0..out[1] {
        for x in 0..out[0] {
            let mut sum = [0.0f32; 4];
            for sy in 0..scale {
                for sx in 0..scale {
                    let at = (((y * scale + sy) * size[0] + x * scale + sx) * 4) as usize;
                    for c in 0..3 {
                        sum[c] += srgb_to_linear(f32::from(pixels[at + c]) / 255.0);
                    }
                    sum[3] += f32::from(pixels[at + 3]) / 255.0;
                }
            }
            for value in &sum[..3] {
                result.push((linear_to_srgb(value * weight) * 255.0).round() as u8);
            }
            result.push((sum[3] * weight * 255.0).round() as u8);
        }
    }
    (result, out)
}

/// One picture: where the camera stands, how the light is turned, which parameters.
#[derive(Clone)]
struct Shot {
    name: &'static str,
    /// Camera direction around the head in degrees: 0 = front, 90 = from the head's left.
    yaw: f32,
    pitch: f32,
    /// Distance as a factor of the distance that frames the scene.
    distance: f32,
    /// Shift of the look-at point in scene radii (y up).
    lift: f32,
    /// Rotation of the light rig and the environment in degrees.
    light: f32,
    params: HairParams,
    environment: EnvironmentSource,
    /// Background grey behind the picture (sRGB 0–1).
    background: f32,
    /// Hair shown with the placeholder instead of the live maps.
    placeholder: bool,
    /// All hair meshes selected (outline).
    selected: bool,
}

impl Shot {
    fn new(name: &'static str) -> Self {
        Self {
            name,
            yaw: 25.0,
            pitch: 8.0,
            distance: 0.62,
            lift: 0.0,
            light: 0.0,
            params: HairParams::default(),
            environment: EnvironmentSource::Builtin,
            background: 0.17,
            placeholder: false,
            selected: false,
        }
    }

    fn camera(mut self, yaw: f32, pitch: f32) -> Self {
        self.yaw = yaw;
        self.pitch = pitch;
        self
    }

    fn zoom(mut self, distance: f32, lift: f32) -> Self {
        self.distance = distance;
        self.lift = lift;
        self
    }

    fn light(mut self, degrees: f32) -> Self {
        self.light = degrees;
        self
    }

    fn params(mut self, change: impl FnOnce(&mut HairParams)) -> Self {
        change(&mut self.params);
        self
    }

    fn hdri(mut self, name: &str) -> Self {
        self.environment = EnvironmentSource::Hdri(name.to_owned());
        self
    }

    fn background(mut self, grey: f32) -> Self {
        self.background = grey;
        self
    }
}

/// Four pictures around the head with the default parameters.
fn around() -> Vec<Shot> {
    vec![
        Shot::new("front").camera(0.0, 4.0),
        Shot::new("side").camera(72.0, 4.0),
        Shot::new("back").camera(180.0, 8.0),
        Shot::new("top").camera(20.0, 50.0),
    ]
}

fn shots() -> Vec<Shot> {
    vec![
        // Camera angles, default parameters, built-in studio.
        Shot::new("01_front"),
        Shot::new("02_side").camera(90.0, 5.0),
        Shot::new("03_back").camera(180.0, 10.0),
        Shot::new("04_top").camera(40.0, 55.0),
        Shot::new("05_close").camera(140.0, 5.0).zoom(0.22, -0.15),
        Shot::new("06_far").camera(150.0, 10.0).zoom(3.0, 0.0),
        // Light from behind: the key light of the rig stands behind the head.
        Shot::new("10_backlight_default")
            .camera(20.0, 5.0)
            .light(180.0),
        Shot::new("11_backlight_backlit0")
            .camera(20.0, 5.0)
            .light(180.0)
            .params(|p| p.backlit = 0.0),
        Shot::new("12_backlight_backlit2")
            .camera(20.0, 5.0)
            .light(180.0)
            .params(|p| p.backlit = 2.0),
        // Silhouette.
        Shot::new("20_unlit")
            .camera(150.0, 8.0)
            .background(0.6)
            .params(|p| p.unlit = true),
        Shot::new("21_unlit_close")
            .camera(140.0, 5.0)
            .zoom(0.22, -0.15)
            .background(0.6)
            .params(|p| p.unlit = true),
        // Parameters, seen from the back where the long cards hang.
        Shot::new("30_tangent_minus")
            .camera(150.0, 12.0)
            .params(|p| p.tangent = -1.0),
        Shot::new("31_tangent_plus")
            .camera(150.0, 12.0)
            .params(|p| p.tangent = 1.0),
        Shot::new("32_roughness_low")
            .camera(150.0, 12.0)
            .params(|p| p.roughness = 0.15),
        Shot::new("33_roughness_high")
            .camera(150.0, 12.0)
            .params(|p| p.roughness = 0.8),
        Shot::new("34_scatter0")
            .camera(150.0, 12.0)
            .params(|p| p.scatter = 0.0),
        Shot::new("35_specular0")
            .camera(150.0, 12.0)
            .params(|p| p.specular = 0.0),
        Shot::new("36_specular1")
            .camera(150.0, 12.0)
            .params(|p| p.specular = 1.0),
        Shot::new("37_default").camera(150.0, 12.0),
        // Other environments.
        Shot::new("40_hdri_sunset")
            .camera(150.0, 12.0)
            .hdri("sunset.exr"),
        Shot::new("41_hdri_forest")
            .camera(30.0, 8.0)
            .hdri("forest.exr"),
        Shot::new("42_hdri_night")
            .camera(150.0, 12.0)
            .hdri("night.exr"),
        Shot::new("43_hdri_sunset_against")
            .camera(20.0, 5.0)
            .light(180.0)
            .hdri("sunset.exr"),
        // Selected: the outline runs around the cards, the hair itself is not tinted.
        {
            let mut shot = Shot::new("60_selected").camera(150.0, 12.0);
            shot.selected = true;
            shot
        },
        // Without live maps.
        {
            let mut shot = Shot::new("50_placeholder").camera(150.0, 12.0);
            shot.placeholder = true;
            shot
        },
    ]
}

/// Puts the picture of the viewport (premultiplied, sRGB-encoded) on a grey background.
fn on_background(pixels: &mut [u8], grey: f32) {
    let background = srgb_to_linear(grey);
    for p in pixels.chunks_exact_mut(4) {
        let alpha = f32::from(p[3]) / 255.0;
        for c in &mut p[..3] {
            let linear = srgb_to_linear(f32::from(*c) / 255.0) + background * (1.0 - alpha);
            *c = (linear_to_srgb(linear.clamp(0.0, 1.0)) * 255.0).round() as u8;
        }
        p[3] = 255;
    }
}

/// Polls the renderer until the environment is computed.
fn wait_for_environment(gpu: &HeadlessGpu, renderer: &mut ViewportRenderer) {
    let started = Instant::now();
    loop {
        renderer.poll_background(None);
        for notice in renderer.take_notices() {
            eprintln!("{notice}");
        }
        if !renderer.work_pending() || started.elapsed().as_secs() > 120 {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let _ = gpu.device.poll(wgpu::PollType::wait_indefinitely());
}

fn save_png(path: &Path, pixels: &[u8], size: [u32; 2]) -> Result<(), Box<dyn std::error::Error>> {
    image::save_buffer(path, pixels, size[0], size[1], image::ColorType::Rgba8)?;
    Ok(())
}

/// Writes the packed maps as they lie on the GPU (colour un-premultiplied for viewing).
fn write_maps(renderer: &ViewportRenderer, out: &Path) -> Result<(), Box<dyn std::error::Error>> {
    let Some(maps) = renderer.hair_maps() else {
        return Ok(());
    };
    // One set of maps per material ID that a hair slot shows; with several the id of the
    // material ID is part of the file name.
    let materials = maps.materials();
    for (material, (map, name)) in materials.iter().flat_map(|material| {
        [
            (HairMap::Color, "color"),
            (HairMap::Data, "data"),
            (HairMap::Flow, "flow"),
        ]
        .map(|entry| (material, entry))
    }) {
        let name = if materials.len() > 1 {
            format!("{material}_{name}")
        } else {
            name.to_owned()
        };
        for level in [0, 3] {
            if level >= maps.level_count(material) {
                continue;
            }
            let (mut pixels, size) = maps.read_level(material, map, level)?;
            if map != HairMap::Data {
                // The data map has specular in its alpha; the others their coverage.
                fhs_render::strands::unpremultiply_rgba8(&mut pixels);
            } else {
                for p in pixels.chunks_exact_mut(4) {
                    p[3] = 255;
                }
            }
            save_png(
                &out.join(format!("map_{name}_mip{level}.png")),
                &pixels,
                size,
            )?;
        }
    }
    Ok(())
}

fn apply(shot: &Shot, view: &mut SceneView, framing: &fhs_render::render::camera::OrbitCamera) {
    let radius = view.scene().map_or(1.0, |scene| scene.bounds.radius());
    view.camera = *framing;
    view.camera.yaw = shot.yaw.to_radians();
    view.camera.pitch = shot.pitch.to_radians();
    view.camera.distance = framing.distance * shot.distance;
    view.camera.target.y += shot.lift * radius;
    view.light_yaw = shot.light.to_radians();
    view.selection.clear();
    if shot.selected {
        let hair: Vec<_> = view
            .scene()
            .map(|scene| {
                scene
                    .meshes
                    .iter()
                    .filter(|m| m.name.to_lowercase().contains("hair"))
                    .map(|m| m.id)
                    .collect()
            })
            .unwrap_or_default();
        for id in hair {
            if !view.selection.contains(id) {
                view.selection.toggle(id);
            }
        }
    }
}

fn run() -> Result<(), Box<dyn std::error::Error>> {
    let args = parse_args()?;
    static LOGGER: StderrLog = StderrLog;
    let _ = log::set_logger(&LOGGER);
    // The bench also shows the start-up lines of the renderer.
    log::set_max_level(if args.bench {
        log::LevelFilter::Info
    } else {
        log::LevelFilter::Warn
    });

    let project = Project::load(&args.project)?;
    let scene = import_file(&args.mesh)?;
    let stats = scene.stats();
    let gpu = HeadlessGpu::new()?;
    println!(
        "{} ({:?}), {}: {} meshes, {} triangles",
        gpu.info.name,
        gpu.info.backend,
        args.mesh.display(),
        stats.meshes,
        stats.tris
    );

    let mut renderer = ViewportRenderer::new(&gpu.device, &gpu.queue, EnvironmentSource::Builtin);
    let title = args
        .mesh
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let mut view = SceneView::from_scene(title, Some(args.mesh.clone()), scene);
    // Which meshes are hair is said by the project, not guessed from names; so is the
    // material ID each of their material slots shows.
    view.apply_project_shading(&project.scene);
    renderer.set_hair_slots(&view.hair_slots(&project));
    let framing = view.camera;
    let scale = args.scale;
    let size = [args.size[0] * scale, args.size[1] * scale];

    renderer.set_hair_map_settings(LiveMapSettings {
        long_side: args.maps,
        ..LiveMapSettings::default()
    });
    renderer.set_anti_aliasing(args.aa);

    if args.bench {
        return bench(&gpu, &mut renderer, &mut view, &project, size);
    }

    std::fs::create_dir_all(&args.out)?;
    let mut environment = EnvironmentSource::Builtin;
    wait_for_environment(&gpu, &mut renderer);

    let mut maps_shown = false;
    let mut shots = if !args.custom.is_empty() {
        args.custom.clone()
    } else if args.around {
        around()
    } else {
        shots()
    };
    // The placeholder first, while there are no maps yet.
    shots.sort_by_key(|shot| !shot.placeholder);
    for shot in shots {
        if let Some(only) = &args.only {
            if !shot.name.contains(only.as_str()) {
                continue;
            }
        }
        if !shot.placeholder && !maps_shown {
            // One channel per call, as in the application; count the calls that render one
            // (the first calls only wait for the thread that creates the live maps).
            let started = Instant::now();
            let result = gpu.catch_errors(|| loop {
                let before = renderer.hair_map_stats().channels_rendered;
                renderer.update_hair_maps(&project, 0);
                if !renderer.hair_maps_pending() {
                    break;
                }
                if renderer.hair_map_stats().channels_rendered == before {
                    std::thread::sleep(std::time::Duration::from_millis(1));
                }
            });
            let calls = renderer.hair_map_stats().channels_rendered;
            let _ = gpu.device.poll(wgpu::PollType::wait_indefinitely());
            if let Err(error) = result {
                eprintln!("live maps: {error}");
            }
            let stats = renderer.hair_map_stats();
            println!(
                "live maps: {:?} after {calls} calls, {:.0} ms",
                stats.size,
                started.elapsed().as_secs_f64() * 1000.0
            );
            write_maps(&renderer, &args.out)?;
            maps_shown = true;
        }
        if shot.environment != environment {
            renderer.set_environment(shot.environment.clone());
            wait_for_environment(&gpu, &mut renderer);
            environment = shot.environment.clone();
        }
        renderer.set_hair_params(shot.params);
        let (pictures, step) = args.sweep.unwrap_or((1, 0.0));
        for index in 0..pictures.max(1) {
            let mut turned = shot.clone();
            turned.yaw += index as f32 * step;
            apply(&turned, &mut view, &framing);
            let rendered = gpu.catch_errors(|| {
                let first = renderer.render(&mut view, size, None);
                // Nothing changes from here on: every further call refines the picture, as
                // the standing viewport does.
                while renderer.refining()
                    && args
                        .samples
                        .is_none_or(|n| renderer.refine_progress().0 < n)
                {
                    renderer.render(&mut view, size, None);
                }
                first
            });
            match rendered {
                Ok(Some(())) => {}
                Ok(None) => return Err("the scene is not ready".into()),
                Err(error) => eprintln!("{}: {error}", shot.name),
            }
            let (pixels, size) = renderer.read_output()?;
            let (mut pixels, size) = if scale > 1 {
                downsample(&pixels, size, scale)
            } else {
                (pixels, size)
            };
            on_background(&mut pixels, shot.background);
            let name = if args.sweep.is_some() {
                format!("{}_{index:03}.png", shot.name)
            } else {
                format!("{}.png", shot.name)
            };
            let path = args.out.join(name);
            save_png(&path, &pixels, size)?;
            println!("{}", path.display());
        }
    }
    Ok(())
}

/// Times the viewport with hair and the update of the live maps.
fn bench(
    gpu: &HeadlessGpu,
    renderer: &mut ViewportRenderer,
    view: &mut SceneView,
    project: &Project,
    size: [u32; 2],
) -> Result<(), Box<dyn std::error::Error>> {
    let wait = || {
        let _ = gpu.device.poll(wgpu::PollType::wait_indefinitely());
    };
    wait_for_environment(gpu, renderer);

    // What the very first update pays once: the pipelines of the strand renderer and of the
    // map passes (compiled by the driver), measured here on an instance that is not used.
    let started = Instant::now();
    let unused = fhs_render::hair::LiveMaps::new(&gpu.device, &gpu.queue);
    wait();
    println!(
        "creating the live maps (pipelines): {:.1} ms",
        started.elapsed().as_secs_f64() * 1000.0
    );
    drop(unused);

    // Live maps: the first cycle generates the strands, later ones only draw.
    for (label, revision) in [
        ("first cycle", 1u64),
        ("second cycle", 2),
        ("third cycle", 3),
    ] {
        let mut total = 0.0f64;
        let mut slowest = 0.0f64;
        let mut calls = 0;
        loop {
            let before = renderer.hair_map_stats().channels_rendered;
            let call = Instant::now();
            if calls == 0 {
                // The project is the same in every cycle: ask for new maps all the same.
                renderer.invalidate_hair_maps();
            }
            renderer.update_hair_maps(project, revision);
            wait();
            if renderer.hair_map_stats().channels_rendered == before {
                // The thread that creates the live maps is not done yet.
                std::thread::sleep(std::time::Duration::from_millis(1));
            } else {
                let elapsed = call.elapsed().as_secs_f64() * 1000.0;
                total += elapsed;
                slowest = slowest.max(elapsed);
                calls += 1;
            }
            if !renderer.hair_maps_pending() {
                break;
            }
        }
        println!(
            "live maps {:?}, {label}: {calls} calls, {total:.1} ms in total, slowest call {slowest:.1} ms",
            renderer.hair_map_stats().size
        );
    }

    let frames = 200;
    for (label, hair) in [("PBR-Hair", true), ("all PBR-Default", false)] {
        let ids: Vec<_> = view
            .scene()
            .map(|scene| {
                scene
                    .meshes
                    .iter()
                    .map(|m| (m.id, m.name.clone()))
                    .collect()
            })
            .unwrap_or_default();
        for (id, name) in ids {
            let group = if hair && name.to_lowercase().contains("hair") {
                fhs_render::view::ShadingGroup::PbrHair
            } else {
                fhs_render::view::ShadingGroup::PbrDefault
            };
            view.set_shading_group(id, group);
        }
        renderer.set_hair_slots(&view.hair_slots(project));
        renderer.render(view, size, None);
        wait();
        let started = Instant::now();
        for frame in 0..frames {
            view.camera.yaw = frame as f32 * 0.03;
            renderer.render(view, size, None);
        }
        wait();
        println!(
            "viewport {} x {}, {label}: {:.2} ms per frame",
            size[0],
            size[1],
            started.elapsed().as_secs_f64() * 1000.0 / f64::from(frames)
        );

        // Anti-aliasing of the standing picture (`3D-9`). In motion every frame is the plain
        // one, whatever the level; standing, every call adds pictures until there are enough.
        for level in [AntiAliasing::Standard, AntiAliasing::High] {
            renderer.set_anti_aliasing(level);
            renderer.render(view, size, None);
            wait();
            let started = Instant::now();
            for frame in 0..frames {
                view.camera.yaw = frame as f32 * 0.03;
                renderer.render(view, size, None);
            }
            wait();
            let moving = started.elapsed().as_secs_f64() * 1000.0 / f64::from(frames);
            // The same picture ten times, from the plain frame to the last sample.
            let (mut calls, mut slowest, mut standing) = (0u32, 0.0f64, 0.0f64);
            let runs = 10;
            for run in 0..runs {
                view.camera.yaw = 2.0 + run as f32 * 0.1;
                renderer.render(view, size, None);
                wait();
                while renderer.refining() {
                    let call = Instant::now();
                    renderer.render(view, size, None);
                    wait();
                    let elapsed = call.elapsed().as_secs_f64() * 1000.0;
                    slowest = slowest.max(elapsed);
                    standing += elapsed;
                    calls += 1;
                }
            }
            let idle = Instant::now();
            for _ in 0..frames {
                renderer.render(view, size, None);
            }
            wait();
            println!(
                "  {level:?}: moving {moving:.2} ms per frame; standing {} calls for {} pictures, \
                 {:.2} ms per call, slowest {slowest:.2} ms, {:.1} ms in all; then {:.3} ms per \
                 call; {:.1} MB for the samples",
                calls / runs,
                level.samples(),
                standing / f64::from(calls.max(1)),
                standing / f64::from(runs),
                idle.elapsed().as_secs_f64() * 1000.0 / f64::from(frames),
                renderer.refine_memory() as f64 / (1024.0 * 1024.0),
            );
        }
        renderer.set_anti_aliasing(AntiAliasing::Off);
    }
    Ok(())
}

fn main() {
    if let Err(error) = run() {
        eprintln!("hair_views: {error}");
        std::process::exit(1);
    }
}
