//! Bakes a project without a window.
//!
//! ```text
//! cargo run -p fhs-render --release --features strands --example bake_sample -- \
//!     [project.fhs.json] [--out <folder>] [--res <long side>] [--ss 1|2|4] [--pad <px>] \
//!     [--fmt png|tga|exr] [--packed] [--preview <long side>] [--transparent]
//!     [--depth-occlusion] [--bench]
//! ```
//!
//! Without arguments: `samples/LongHair_A.fhs.json` into `target/bake_sample/`, with the
//! bake settings of the project file. Every material ID of the project gets its texture set
//! (`MAT-7`); with more than one the name of the material ID is part of the file names.
//! `--preview` additionally writes one picture per render view as the UV work area shows it
//! (hair on the card background of the channel), for the comparison with the mockup.

use std::path::{Path, PathBuf};
use std::time::Instant;

use fhs_core::{BakeFormat, BakePacking, DisplayChannel, Project, Quality};
use fhs_render::bake::{BakeJob, BakeRequest};
use fhs_render::strands::{
    unpremultiply_rgba8, Background, HeadlessGpu, Occlusion, StrandRenderer, StrandSettings,
    StrandView,
};

struct Args {
    project: PathBuf,
    out: PathBuf,
    res: Option<u32>,
    ss: Option<u32>,
    pad: Option<u32>,
    fmt: Option<BakeFormat>,
    packed: bool,
    preview: Option<u32>,
    transparent: bool,
    depth_occlusion: bool,
    bench: bool,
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

fn parse_args() -> Result<Args, String> {
    let mut args = Args {
        project: workspace_root().join("samples/LongHair_A.fhs.json"),
        out: workspace_root().join("target/bake_sample"),
        res: None,
        ss: None,
        pad: None,
        fmt: None,
        packed: false,
        preview: None,
        transparent: false,
        depth_occlusion: false,
        bench: false,
    };
    let mut it = std::env::args().skip(1);
    while let Some(arg) = it.next() {
        let mut value = |name: &str| it.next().ok_or_else(|| format!("{name} needs a value"));
        let mut number = |name: &str| -> Result<u32, String> {
            value(name)?.parse().map_err(|e| format!("{name}: {e}"))
        };
        match arg.as_str() {
            "--out" => args.out = PathBuf::from(value("--out")?),
            "--res" => args.res = Some(number("--res")?),
            "--ss" => args.ss = Some(number("--ss")?),
            "--pad" => args.pad = Some(number("--pad")?),
            "--preview" => args.preview = Some(number("--preview")?),
            "--packed" => args.packed = true,
            // Measures the view of the UV work area instead of baking.
            "--bench" => args.bench = true,
            // Previews without the card background (hair on transparent).
            "--transparent" => args.transparent = true,
            // Mixes overlapping strands by depth instead of the outliner order.
            "--depth-occlusion" => args.depth_occlusion = true,
            "--fmt" => {
                args.fmt = Some(match value("--fmt")?.as_str() {
                    "png" => BakeFormat::Png,
                    "tga" => BakeFormat::Tga,
                    "exr" => BakeFormat::Exr,
                    other => return Err(format!("unknown format {other}")),
                })
            }
            other if other.starts_with("--") => return Err(format!("unknown option {other}")),
            other => args.project = PathBuf::from(other),
        }
    }
    Ok(args)
}

fn channel_file_name(channel: DisplayChannel) -> String {
    format!("{channel:?}").to_lowercase()
}

/// Writes the views of the UV work area as PNG files.
fn write_previews(
    gpu: &HeadlessGpu,
    project: &Project,
    out: &Path,
    long_side: u32,
    settings: StrandSettings,
    background: Background,
) -> Result<(), Box<dyn std::error::Error>> {
    let mut renderer = StrandRenderer::new(&gpu.device, &gpu.queue);
    renderer.set_settings(settings);
    // One set of pictures per material ID, with its name in the file name.
    for (material, id) in project.material_file_ids().into_iter().enumerate() {
        let id = format!("{id}_");
        for channel in DisplayChannel::ALL {
            let started = Instant::now();
            renderer.render_project_document(
                project,
                material,
                Quality::Render,
                channel,
                long_side,
                background,
            );
            let (mut pixels, size) = renderer.read_document(channel)?;
            // The texture is premultiplied, a PNG is not.
            unpremultiply_rgba8(&mut pixels);
            let path = out.join(format!("preview_{id}{}.png", channel_file_name(channel)));
            image::save_buffer(&path, &pixels, size[0], size[1], image::ColorType::Rgba8)?;
            println!(
                "{:<40} {} x {}  {:.0} ms",
                path.file_name().unwrap_or_default().to_string_lossy(),
                size[0],
                size[1],
                started.elapsed().as_secs_f64() * 1000.0
            );
        }
    }
    Ok(())
}

/// Times the view of the UV work area: a 2260 x 1400 target, all qualities, first frame
/// (geometry and upload) and the following ones (uniforms only).
fn bench(gpu: &HeadlessGpu, project: &Project) {
    let size = [2260, 1400];
    let wait = || {
        let _ = gpu.device.poll(wgpu::PollType::wait_indefinitely());
    };
    for quality in Quality::ALL {
        for channel in [DisplayChannel::Shaded, DisplayChannel::Ao] {
            let mut renderer = StrandRenderer::new(&gpu.device, &gpu.queue);
            let view = StrandView::whole_document(size, channel);
            let started = Instant::now();
            renderer.render_project_view(project, 0, quality, &view);
            wait();
            let first = started.elapsed().as_secs_f64() * 1000.0;
            let frames = 50;
            let started = Instant::now();
            for _ in 0..frames {
                renderer.render_project_view(project, 0, quality, &view);
            }
            wait();
            let each = started.elapsed().as_secs_f64() * 1000.0 / f64::from(frames);
            println!(
                "{quality:?} {channel:?}: first frame {first:.1} ms, then {each:.2} ms ({} strands)",
                renderer.stats().strands
            );
        }
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args = parse_args()?;
    let project = Project::load(&args.project)?;
    std::fs::create_dir_all(&args.out)?;
    let gpu = HeadlessGpu::new()?;
    println!("{} ({:?})", gpu.info.name, gpu.info.backend);
    let mut settings = StrandSettings::default();
    if args.depth_occlusion {
        settings.occlusion = Occlusion::Depth;
    }
    if args.bench {
        bench(&gpu, &project);
        return Ok(());
    }
    if let Some(long_side) = args.preview {
        let background = if args.transparent {
            Background::Transparent
        } else {
            Background::Cards
        };
        write_previews(&gpu, &project, &args.out, long_side, settings, background)?;
    }

    // The output folder of the project file is ignored on purpose: this example only ever
    // writes below the folder given here.
    let mut request =
        BakeRequest::for_project_file(&project, &args.project).with_out_dir(&args.out);
    request.strands = settings;
    let bake = &mut request.settings;
    bake.res = args.res.unwrap_or(bake.res);
    bake.ss = args.ss.unwrap_or(bake.ss);
    bake.pad = args.pad.unwrap_or(bake.pad);
    bake.fmt = args.fmt.unwrap_or(bake.fmt);
    if args.packed {
        bake.pack = BakePacking::Unreal;
    }
    println!(
        "bake: {} px, {}x supersampling, {} px padding, {:?}, {:?}",
        bake.res, bake.ss, bake.pad, bake.fmt, bake.pack
    );

    // The same way the GUI runs it: on its own thread, polled for progress. One request per
    // material ID that is ticked for the bake.
    let requests = request.selected(&project);
    if requests.is_empty() {
        return Err("no material ID of the project is ticked for the bake".into());
    }
    let mut job = BakeJob::start(&gpu.device, &gpu.queue, &project, requests);
    let mut last = None;
    let reports = loop {
        if let Some(result) = job.take_result() {
            break result?;
        }
        let status = job.status();
        if last != Some(status.stage) {
            println!("  {:>3.0} %  {:?}", status.fraction() * 100.0, status.stage);
            last = Some(status.stage);
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    };
    for report in &reports {
        println!(
            "{}: {} files, {} x {} px, {:.2} s",
            report.material_name,
            report.files.len(),
            report.size[0],
            report.size[1],
            report.seconds
        );
        for file in &report.files {
            println!("  {}", file.path.display());
        }
    }
    Ok(())
}
