// Source: MeshInspector, src/main.rs (MIT, same author).
// Adapted for FastHairStrand: module list, window title and size, icon path; the start
// modes without a window come from `fhs_mcp::cli`.

//! FastHairStrand application entry point: an `eframe` window on wgpu, or one of the
//! modes without a window (`--headless bake`, `--headless render-preview`,
//! `--headless render-3d`, `--mcp`, `--help`; spec `MCP-1`, `MCP-2`, `MCP-4`).

// No console window next to the application in release builds. Debug builds keep the
// console for log output.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod bench;
mod editor;
mod egui_bridge;
mod i18n;
mod mcp_backend;
mod panels;
mod samples;
mod session;
mod settings;
mod state;
mod theme;
mod ui;
mod viewport;

use std::sync::Arc;

/// Start-up switches for graphics experiments, so that presentation problems can be
/// compared without a rebuild (`--vsync`, `--latency=2`, `--backend=vulkan|dx12|gl`).
///
/// The default is **no VSync**: with VSync every present blocks in the modal move loop of
/// Windows until the vertical blank and the window stutters behind the cursor (compared
/// for MeshInspector on 2026-09-18, Vulkan and DX12 alike). `app.rs` limits the frame
/// rate to the monitor frequency itself (`FramePacer`). The remaining arguments are
/// evaluated by `app.rs` (files, `--hdri=`, `--light-yaw=`).
struct GraphicsFlags {
    backends: wgpu::Backends,
    present_mode: wgpu::PresentMode,
    latency: u32,
}

impl GraphicsFlags {
    fn from_args(args: &[String]) -> Self {
        let mut flags = Self {
            backends: wgpu::Backends::from_env()
                .unwrap_or(wgpu::Backends::DX12 | wgpu::Backends::GL),
            present_mode: wgpu::PresentMode::AutoNoVsync,
            latency: 1,
        };
        for arg in args {
            if arg == "--vsync" {
                flags.present_mode = wgpu::PresentMode::AutoVsync;
            } else if let Some(value) = arg.strip_prefix("--latency=") {
                flags.latency = value.parse().unwrap_or(1).clamp(1, 3);
            } else if let Some(value) = arg.strip_prefix("--backend=") {
                flags.backends = match value {
                    "vulkan" => wgpu::Backends::VULKAN,
                    "gl" => wgpu::Backends::GL,
                    _ => wgpu::Backends::DX12,
                };
            }
        }
        flags
    }
}

/// Window and task bar icon from `assets/icon.png` (the exe resource is set by `build.rs`).
fn window_icon() -> Option<egui::IconData> {
    let png = include_bytes!("../../../assets/icon.png");
    let image = image::load_from_memory(png).ok()?.into_rgba8();
    let (width, height) = image.dimensions();
    Some(egui::IconData {
        rgba: image.into_raw(),
        width,
        height,
    })
}

/// Process start for measuring the start-up time; `app.rs` logs the difference at the
/// first frame.
pub static PROCESS_START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();

/// What `--help` prints after the usage of the start modes (`fhs_mcp::cli::usage`): the
/// switches of the window and how output behaves in a release build.
const HELP_NOTES: &str = "\
Examples:
  fasthairstrand.exe samples\\LongHair_A.fhs.json
  fasthairstrand.exe --headless bake samples\\LongHair_A.fhs.json --out textures --res 2048
  fasthairstrand.exe --headless render-preview samples\\LongHair_A.fhs.json --channel albedo --out preview.png
  fasthairstrand.exe --headless render-3d samples\\LongHair_A.fhs.json --out head.png --view front --view back --aa high
  fasthairstrand.exe samples\\LongHair_A.fhs.json --mcp-port 47600

A relative --out is taken from the current folder.

Window options (for visual checks and measurements):
  --hdri=<file>         environment from the hdri folder for this start
  --light-yaw=<deg>     rotation of light and environment
  --cpu-preview         draw the strands on the CPU instead of the GPU (comparison)
  --view=uv|3d|split, --quality=preview|work|render, --channel=<name>
                        what the window shows at start
  --hair=<name>=<value>,...   start values of the hair controls: scatter, specular,
                        roughness, tangent, backlit, unlit (for this start, not saved)
  --hair-bar=open|collapsed   the hair controls unfolded or folded
  --aa=off|standard|high      anti-aliasing of the 3D viewport (for this start)
  --presets=<file>      read and write this file instead of presets.json next to the
                        exe (with --settings alone: presets.json next to that file);
                        changes to built-in presets go to <file>-overrides.json beside it
  --settings=<file>     read and write this file instead of settings.ini next to the
                        program (checks: keeps their projects out of Open Recent)
  --samples=<folder>    show this folder under File > Select Sample instead of the
                        folder samples next to the program
  --shading=<mesh>:hair|default   shading group of a mesh of the loaded scene
  --camera=<yaw>,<pitch>,<zoom>   3D camera in degrees, zoom as a factor on the distance
                        at which the meshes fill the viewport (1 = as after the key F)
  --bench-drag=<seconds>[,free]   plays a slider drag on the first strand, logs the frame
                        times (RUST_LOG=info, stderr) and closes the window; `free`
                        runs without the frame limit and shows what a frame costs
  --vsync, --latency=<1-3>, --backend=dx12|vulkan|gl   presentation experiments

--backend=<name> also selects the graphics backend of the modes without a window.

Output: the release build is a Windows GUI program without a console. Its output
arrives when it is redirected or piped (an MCP client, a script, `... --help | more`,
`... > files.txt`); typed into a plain console window it prints nothing. Exit codes
work in both cases.";

/// Runs a start mode that needs no window and ends the process.
fn run_without_window(mode: &fhs_mcp::StartMode, pass_through: &[String]) -> ! {
    use fhs_mcp::cli;
    // The MCP mode talks JSON-RPC on stdout: everything else goes to stderr, where
    // `env_logger` writes.
    env_logger::init();
    if matches!(mode, fhs_mcp::StartMode::Help) {
        println!("{}\n\n{HELP_NOTES}", cli::usage());
        std::process::exit(cli::EXIT_OK);
    }
    // `HeadlessGpu` reads the backend from the environment; no other thread runs yet.
    if let Some(backend) = pass_through
        .iter()
        .filter_map(|arg| arg.strip_prefix("--backend="))
        .next_back()
    {
        std::env::set_var("WGPU_BACKEND", backend);
    }
    let mut scene = None;
    let mut backend = mcp_backend::RenderBackend::headless(&mut scene);
    let presets = settings::presets_path();
    let code = cli::run_without_window(mode, &mut backend, presets.as_deref());
    std::process::exit(code.unwrap_or(cli::EXIT_OK));
}

fn main() -> eframe::Result {
    PROCESS_START.get_or_init(std::time::Instant::now);
    use fhs_mcp::StartMode;
    let mode = match fhs_mcp::cli::parse_env() {
        Ok(mode) => mode,
        Err(error) => {
            eprintln!("fasthairstrand: {error}\n\n{}", fhs_mcp::cli::usage());
            std::process::exit(fhs_mcp::cli::EXIT_USAGE);
        }
    };
    let gui = match mode {
        StartMode::Gui(gui) => gui,
        StartMode::Bake(ref args) => run_without_window(&mode, &args.pass_through),
        StartMode::RenderPreview(ref args) => run_without_window(&mode, &args.pass_through),
        StartMode::Render3d(ref args) => run_without_window(&mode, &args.pass_through),
        StartMode::Mcp(ref args) => run_without_window(&mode, &args.pass_through),
        StartMode::Help => run_without_window(&mode, &[]),
    };
    env_logger::init();
    let flags = GraphicsFlags::from_args(&gui.args);

    let mut setup = egui_wgpu::WgpuSetupCreateNew::without_display_handle();
    // DX12 instead of Vulkan: Vulkan swapchains present past the compositor on Windows
    // and the frame stutters visibly while the window is moved. wgpu picks from several
    // backends in a fixed order (Vulkan first), so only DX12 is left; GL as a last resort.
    // `WGPU_BACKEND=vulkan` overrides this for comparison.
    setup.instance_descriptor.backends = flags.backends;
    // eframe creates the device, not we. Every feature needed later has to be requested
    // here — after creation it is too late.
    setup.device_descriptor = Arc::new(|adapter| {
        // BC compression for DDS textures. Request only what the adapter can do,
        // otherwise creating the device fails.
        let wanted = wgpu::Features::TEXTURE_COMPRESSION_BC;
        let required_features = adapter.features() & wanted;
        if !required_features.contains(wanted) {
            log::warn!(
                "Adapter {:?} unterstützt keine BC-Texturkompression, DDS wird nicht verfügbar sein",
                adapter.get_info().name
            );
        }

        wgpu::DeviceDescriptor {
            label: Some("fasthairstrand device"),
            required_features,
            required_limits: wgpu::Limits {
                // 4k displays plus offscreen viewports at full resolution, and bakes up
                // to 8192 on the long side (spec `BAKE-2`).
                max_texture_dimension_2d: 8192,
                ..wgpu::Limits::default()
            },
            ..Default::default()
        }
    });

    let mut viewport = egui::ViewportBuilder::default().with_title("FastHairStrand");
    if let Some(icon) = window_icon() {
        viewport = viewport.with_icon(icon);
    }
    let options = eframe::NativeOptions {
        viewport: viewport
            .with_inner_size([1500.0, 900.0])
            .with_min_inner_size([1000.0, 600.0])
            .with_drag_and_drop(true),
        wgpu_options: egui_wgpu::WgpuConfiguration {
            wgpu_setup: egui_wgpu::WgpuSetup::CreateNew(setup),
            // Without VSync (see `GraphicsFlags`); `FramePacer` caps the frame rate.
            // Frame latency 1 keeps input crisp — more important for a tool than
            // throughput.
            surface: egui_wgpu::SurfaceConfig {
                present_mode: flags.present_mode,
                desired_maximum_frame_latency: Some(flags.latency),
            },
            ..Default::default()
        },
        ..Default::default()
    };

    eframe::run_native(
        "FastHairStrand",
        options,
        Box::new(move |cc| Ok(Box::new(app::FastHairStrandApp::new(cc, &gui)))),
    )
}
