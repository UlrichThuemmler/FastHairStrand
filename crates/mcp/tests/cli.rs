//! The command line: start modes, error messages and the headless commands.

mod common;

use std::path::PathBuf;

use common::{sample_path, slashes, tmp_dir};
use fhs_core::{DisplayChannel, Quality};
use fhs_mcp::backend::{BackendCall, PreviewRequest};
use fhs_mcp::cli::{
    parse_args, run_with_streams, usage, BakeArgs, CliError, GuiArgs, McpArgs, PreviewArgs,
    Render3dArgs, StartMode, Streams, EXIT_FAILURE, EXIT_OK,
};
use fhs_mcp::{MockBackend, UnavailableBackend};
use serde_json::{json, Value};

fn parse(args: &[&str]) -> Result<StartMode, CliError> {
    parse_args(args.iter().copied())
}

fn error(args: &[&str]) -> String {
    parse(args)
        .expect_err("the command line should be refused")
        .to_string()
}

#[test]
fn gui_arguments_pass_through_unchanged() {
    assert_eq!(parse(&[]), Ok(StartMode::Gui(GuiArgs::default())));
    let args = [
        "D:/Hair/LongHair_A.fhs.json",
        "--vsync",
        "--backend=vulkan",
        "W:/Meshes/head.fbx",
        "--hdri=studio",
        "--light-yaw=40",
        "--some-future-switch",
    ];
    let StartMode::Gui(gui) = parse(&args).unwrap() else {
        panic!("expected the GUI");
    };
    assert_eq!(gui.args, args);
    assert_eq!(gui.mcp_port, None);

    // --mcp-port is taken out, in both spellings; the rest stays in order.
    for port_args in [&["--mcp-port", "8765"][..], &["--mcp-port=8765"][..]] {
        let mut all = vec!["a.fhs.json"];
        all.extend_from_slice(port_args);
        all.push("--vsync");
        assert_eq!(
            parse(&all),
            Ok(StartMode::Gui(GuiArgs {
                args: vec!["a.fhs.json".to_owned(), "--vsync".to_owned()],
                mcp_port: Some(8765),
            }))
        );
    }
    // Options of the headless commands mean nothing to the GUI and are handed on as they are.
    let StartMode::Gui(gui) = parse(&["--out", "x"]).unwrap() else {
        panic!("expected the GUI");
    };
    assert_eq!(gui.args, ["--out", "x"]);
}

#[test]
fn mcp_port_needs_a_valid_port() {
    assert_eq!(
        error(&["--mcp-port"]),
        "--mcp-port needs a value: --mcp-port <port>"
    );
    assert_eq!(
        error(&["--mcp-port", "--vsync"]),
        "--mcp-port needs a value: --mcp-port <port>"
    );
    assert_eq!(
        error(&["--mcp-port="]),
        "--mcp-port needs a value: --mcp-port <port>"
    );
    for bad in ["0", "70000", "-1", "http", "80.5"] {
        assert_eq!(
            error(&["--mcp-port", bad]),
            format!("--mcp-port must be a whole number between 1 and 65535, found \"{bad}\"")
        );
    }
}

#[test]
fn headless_bake_is_parsed() {
    let expected = StartMode::Bake(BakeArgs {
        project: PathBuf::from("LongHair_A.fhs.json"),
        out: PathBuf::from("target/export/hair"),
        res: Some(4096),
        id: None,
        pass_through: Vec::new(),
    });
    // The line of the specification (MCP-1) with a folder inside the project, and other
    // orders and spellings of it. Tests never name an output folder outside the project.
    for args in [
        &[
            "--headless",
            "bake",
            "LongHair_A.fhs.json",
            "--out",
            "target/export/hair",
            "--res",
            "4096",
        ][..],
        &[
            "--headless",
            "bake",
            "--res=4096",
            "--out=target/export/hair",
            "LongHair_A.fhs.json",
        ][..],
        &[
            "LongHair_A.fhs.json",
            "--out",
            "target/export/hair",
            "--headless",
            "bake",
            "--res",
            "4096",
        ][..],
    ] {
        assert_eq!(parse(args).as_ref(), Ok(&expected), "{args:?}");
    }
    let StartMode::Bake(bake) = parse(&[
        "--headless",
        "bake",
        "a.json",
        "--out",
        "out",
        "--backend=vulkan",
    ])
    .unwrap() else {
        panic!("expected a bake");
    };
    assert_eq!(bake.res, None);
    assert_eq!(bake.pass_through, ["--backend=vulkan"]);

    assert_eq!(
        error(&["--headless", "bake", "--out", "x"]),
        "--headless bake needs a project file: --headless bake <project.json> --out <folder>"
    );
    assert_eq!(
        error(&["--headless", "bake", "a.json"]),
        "--headless bake needs an output folder: --out <folder>"
    );
    assert_eq!(
        error(&["--headless", "bake", "a.json", "--out"]),
        "--out needs a value: --out <path>"
    );
    assert_eq!(
        error(&["--headless", "bake", "a.json", "--out", "x", "--res", "big"]),
        "--res must be a whole number between 16 and 16384, found \"big\""
    );
    assert_eq!(
        error(&["--headless", "bake", "a.json", "--out", "x", "--ress=1"]),
        "--headless bake does not know the option \"--ress=1\""
    );
    assert_eq!(
        error(&["--headless", "bake", "a.json", "b.json", "--out", "x"]),
        "--headless bake takes one project file, found a second one: \"b.json\""
    );
    assert_eq!(
        error(&[
            "--headless",
            "bake",
            "a.json",
            "--out",
            "x",
            "--channel",
            "albedo"
        ]),
        "--headless bake does not know the option \"--channel\""
    );
}

#[test]
fn headless_render_preview_is_parsed() {
    assert_eq!(
        parse(&[
            "--headless",
            "render-preview",
            "LongHair_A.fhs.json",
            "--channel",
            "albedo",
            "--out",
            "preview.png"
        ]),
        Ok(StartMode::RenderPreview(PreviewArgs {
            project: PathBuf::from("LongHair_A.fhs.json"),
            channel: DisplayChannel::Albedo,
            out: PathBuf::from("preview.png"),
            size: None,
            id: None,
            pass_through: Vec::new(),
        }))
    );
    let StartMode::RenderPreview(preview) = parse(&[
        "--headless",
        "render-preview",
        "--size=256",
        "--channel=Root-Tip",
        "p.json",
        "--out=o.png",
    ])
    .unwrap() else {
        panic!("expected a preview");
    };
    assert_eq!(
        (preview.channel, preview.size),
        (DisplayChannel::RootTip, Some(256))
    );

    assert_eq!(
        error(&["--headless", "render-preview", "p.json", "--out", "o.png"]),
        "--headless render-preview needs a channel: --channel <name> (e.g. albedo)"
    );
    assert_eq!(
        error(&[
            "--headless",
            "render-preview",
            "p.json",
            "--channel",
            "albedo"
        ]),
        "--headless render-preview needs an output file: --out <file.png>"
    );
    assert_eq!(
        error(&["--headless", "render-preview", "p.json", "--channel", "glow", "--out", "o.png"]),
        "--channel must be one of shaded, albedo, alpha, spec, depth, normal, direction, roottip, id, ao, found \"glow\""
    );
    assert_eq!(
        error(&[
            "--headless",
            "render-preview",
            "p.json",
            "--channel",
            "ao",
            "--out",
            "o.png",
            "--size",
            "5"
        ]),
        "--size must be a whole number between 16 and 8192, found \"5\""
    );
}

/// `MCP-4`: the options of `--headless render-3d` become the arguments of the tool
/// `render_3d`.
#[test]
fn headless_render_3d_is_parsed() {
    let arguments = |value: Value| value.as_object().cloned().unwrap();
    assert_eq!(
        parse(&["--headless", "render-3d", "p.fhs.json", "--out", "head.png"]),
        Ok(StartMode::Render3d(Render3dArgs {
            project: PathBuf::from("p.fhs.json"),
            out: PathBuf::from("head.png"),
            arguments: arguments(json!({})),
            pass_through: Vec::new(),
        }))
    );
    let StartMode::Render3d(render) = parse(&[
        "--headless",
        "render-3d",
        "p.fhs.json",
        "--out=head.png",
        "--size",
        "1920x1080",
        "--view",
        "Three-Quarter",
        "--orbit-yaw",
        "-30",
        "--orbit-pitch=10.5",
        "--distance",
        "0.5",
        "--no-frame",
        "--fov",
        "30",
        "--light-yaw",
        "-45",
        "--aa",
        "high",
        "--channel",
        "Root-Tip",
        "--hair",
        "unlit,roughness=0.2,backlit=0",
        "--background",
        "#1A2B3C",
        "--mesh",
        "Hair_Long_Back",
        "--mesh",
        "SM_Head",
        "--focus",
        "SM_Head",
        "--focus",
        "Hair_Fringe:M_Hair_Fringe",
        "--backend=vulkan",
    ])
    .unwrap() else {
        panic!("expected a 3D picture");
    };
    assert_eq!(render.pass_through, ["--backend=vulkan"]);
    assert_eq!(
        render.arguments,
        arguments(json!({
            "width": 1920, "height": 1080, "view": "three_quarter",
            "orbit_yaw": -30.0, "orbit_pitch": 10.5, "distance": 0.5, "frame": false,
            "fov": 30.0, "light_yaw": -45.0, "aa": "high", "channel": "roottip",
            "hair": { "unlit": true, "roughness": 0.2, "backlit": 0.0 },
            "background": "#1a2b3c", "meshes": ["Hair_Long_Back", "SM_Head"],
            "focus": ["SM_Head", { "mesh": "Hair_Fringe", "slot": "M_Hair_Fringe" }],
        }))
    );

    // Several --view are several pictures; a free camera takes three numbers each.
    let StartMode::Render3d(render) = parse(&[
        "--headless",
        "render-3d",
        "p.json",
        "--out",
        "o.png",
        "--view",
        "front",
        "--view",
        "back",
        "--size",
        "900",
    ])
    .unwrap() else {
        panic!("expected a 3D picture");
    };
    assert_eq!(
        render.arguments,
        arguments(json!({ "views": ["front", "back"], "width": 900, "height": 900 }))
    );
    let StartMode::Render3d(render) = parse(&[
        "--headless",
        "render-3d",
        "p.json",
        "--out",
        "o.png",
        "--eye",
        "0,1.5,-3",
        "--target",
        "0, 1.5, 0",
    ])
    .unwrap() else {
        panic!("expected a 3D picture");
    };
    assert_eq!(
        render.arguments,
        arguments(json!({ "eye": [0.0, 1.5, -3.0], "target": [0.0, 1.5, 0.0] }))
    );

    let base = ["--headless", "render-3d", "p.json", "--out", "o.png"];
    let with = |more: &[&str]| error(&[&base[..], more].concat());
    assert_eq!(
        error(&["--headless", "render-3d", "p.json"]),
        "--headless render-3d needs an output file: --out <file.png>"
    );
    assert_eq!(
        error(&["--headless", "render-3d", "--out", "o.png"]),
        "--headless render-3d needs a project file: --headless render-3d <project.json> --out <file.png>"
    );
    assert_eq!(
        with(&["--view", "bottom"]),
        "--view must be one of front, back, figure_left, figure_right, top, three_quarter, current, found \"bottom\""
    );
    assert_eq!(
        with(&["--size", "0x1000"]),
        "--size must be <width>x<height> in pixels, each between 16 and 4096, found \"0x1000\""
    );
    assert_eq!(
        with(&["--aa", "ultra"]),
        "--aa must be one of off, standard, high, found \"ultra\""
    );
    assert_eq!(
        with(&["--channel", "normal"]),
        "--channel must be one of shaded, albedo, alpha, spec, depth, direction, roottip, id, found \"normal\""
    );
    assert_eq!(
        with(&["--eye", "1,2"]),
        "--eye must be three numbers x,y,z, found \"1,2\""
    );
    assert_eq!(
        with(&["--fov", "wide"]),
        "--fov must be a number, found \"wide\""
    );
    assert_eq!(
        with(&["--background", "sky"]),
        "--background must be viewport, transparent or a colour as #rrggbb, found \"sky\""
    );
    assert_eq!(
        with(&["--hair", "roughness"]),
        "--hair must be a list like unlit,roughness=0.2, found \"roughness\""
    );
    assert_eq!(
        with(&["--accumulate", "16"]),
        "--headless render-3d does not know the option \"--accumulate\""
    );
    assert_eq!(with(&["--fov"]), "--fov needs a value: --fov <degrees>");
}

/// The command line and the MCP tool are one piece of code: the same request reaches the
/// renderer, and the files are the ones the tool writes.
#[test]
fn headless_render_3d_writes_one_png_per_view() {
    let dir = tmp_dir("cli_render3d");
    let file = dir.join("head.png");
    let project = slashes(&sample_path());
    let mode = parse(&[
        "--headless",
        "render-3d",
        &project,
        "--out",
        &slashes(&file),
        "--size",
        "96x64",
        "--view",
        "front",
        "--view",
        "back",
        "--aa",
        "high",
        "--hair",
        "unlit",
    ])
    .unwrap();
    let mut backend = MockBackend::new();
    let (code, stdout, stderr) = run(&mode, &mut backend, "");
    assert_eq!(code, Some(EXIT_OK), "{stderr}");
    // One path per line (compared as paths: the separators may be mixed on Windows).
    let written: Vec<PathBuf> = stdout.lines().map(PathBuf::from).collect();
    assert_eq!(
        written,
        [dir.join("head_front.png"), dir.join("head_back.png")]
    );
    for path in &written {
        let png = std::fs::read(path).unwrap();
        assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
    }
    assert!(
        stderr.contains("Rendered 2 picture(s) of HeadHair.glb at 96 x 64 px, 64 averaged each"),
        "{stderr}"
    );

    // What an MCP client gets for the same arguments: the same request at the renderer.
    let mut f = common::Fixture::sample();
    f.call(
        "render_3d",
        json!({ "width": 96, "height": 64, "views": ["front", "back"], "aa": "high",
                "hair": { "unlit": true }, "path": slashes(&dir.join("mcp.png")) }),
    );
    assert_eq!(backend.calls, f.backend.calls);
    assert_eq!(
        std::fs::read(dir.join("mcp_front.png")).unwrap(),
        std::fs::read(dir.join("head_front.png")).unwrap()
    );

    // One view: exactly the file that was named.
    let mode = parse(&[
        "--headless",
        "render-3d",
        &project,
        "--out",
        &slashes(&file),
    ])
    .unwrap();
    let (code, stdout, stderr) = run(&mode, &mut MockBackend::new(), "");
    assert_eq!(code, Some(EXIT_OK), "{stderr}");
    assert_eq!(PathBuf::from(stdout.trim()), file);
    assert!(file.is_file());

    // What the tool refuses is a failure with its message, not a crash.
    for (options, part) in [
        (
            &["--eye", "1,2,3", "--target", "1,2,3"][..],
            "are the same point",
        ),
        (
            &["--fov", "0"][..],
            "\"fov\" must be between 1 and 150, found 0",
        ),
        (
            &["--fov", "180"][..],
            "\"fov\" must be between 1 and 150, found 180",
        ),
        (&["--mesh", "Beard"][..], "there is no mesh \"Beard\""),
        (
            &["--view", "front", "--eye", "0,0,1", "--target", "0,0,0"][..],
            "cannot be combined",
        ),
    ] {
        let mut args = vec![
            "--headless",
            "render-3d",
            &project,
            "--out",
            "target/never.png",
        ];
        args.extend_from_slice(options);
        let (code, stdout, stderr) = run(&parse(&args).unwrap(), &mut MockBackend::new(), "");
        assert_eq!(code, Some(EXIT_FAILURE), "{options:?}");
        assert!(stdout.is_empty());
        assert!(
            stderr.starts_with("fasthairstrand: ") && stderr.contains(part),
            "{stderr}"
        );
    }
    // No renderer, no project file.
    let (code, _, stderr) = run(
        &parse(&[
            "--headless",
            "render-3d",
            &project,
            "--out",
            "target/never.png",
        ])
        .unwrap(),
        &mut UnavailableBackend::new("no graphics adapter was found"),
        "",
    );
    assert_eq!(code, Some(EXIT_FAILURE));
    assert_eq!(
        stderr.trim(),
        "fasthairstrand: Rendering the 3D viewport is not available: no graphics adapter was found"
    );
    let (code, _, stderr) = run(
        &parse(&[
            "--headless",
            "render-3d",
            "target/no/such.fhs.json",
            "--out",
            "x.png",
        ])
        .unwrap(),
        &mut MockBackend::new(),
        "",
    );
    assert_eq!(code, Some(EXIT_FAILURE));
    assert!(stderr.contains("such.fhs.json"), "{stderr}");
    assert!(!std::path::Path::new("target/never.png").exists());
}

#[test]
fn headless_needs_a_known_command() {
    assert_eq!(
        error(&["--headless"]),
        "--headless needs a command: bake, render-preview or render-3d"
    );
    assert_eq!(
        error(&["--headless", "--out", "x"]),
        "--headless needs a command: bake, render-preview or render-3d"
    );
    assert_eq!(
        error(&["--headless", "export", "a.json"]),
        "unknown headless command \"export\" (known: bake, render-preview, render-3d)"
    );
}

#[test]
fn mcp_and_help_are_parsed() {
    assert_eq!(parse(&["--mcp"]), Ok(StartMode::Mcp(McpArgs::default())));
    assert_eq!(
        parse(&["--mcp", "a.fhs.json", "--backend=dx12"]),
        Ok(StartMode::Mcp(McpArgs {
            project: Some(PathBuf::from("a.fhs.json")),
            pass_through: vec!["--backend=dx12".to_owned()],
        }))
    );
    assert_eq!(
        error(&["--mcp", "--verbose"]),
        "--mcp does not know the option \"--verbose\""
    );
    assert_eq!(
        error(&["--mcp", "a.json", "b.json"]),
        "--mcp takes one project file, found a second one: \"b.json\""
    );
    assert_eq!(
        error(&["--mcp", "--mcp-port", "8765"]),
        "--mcp and --mcp-port cannot be combined"
    );
    assert_eq!(
        error(&["--headless", "bake", "a.json", "--out", "x", "--mcp"]),
        "--headless and --mcp cannot be combined"
    );
    assert_eq!(
        error(&["--headless", "bake", "a.json", "--out", "x", "--mcp-port=1"]),
        "--headless and --mcp-port cannot be combined"
    );

    // --help wins over everything else, even over mistakes.
    for args in [
        &["--help"][..],
        &["-h"][..],
        &["--headless", "--help"][..],
        &["a.json", "/?"][..],
    ] {
        assert_eq!(parse(args), Ok(StartMode::Help), "{args:?}");
    }
    let text = usage();
    for needle in [
        "--headless bake",
        "--headless render-preview",
        "--mcp-port <n>",
        "--mcp [",
        "roottip",
        "Exit codes",
    ] {
        assert!(text.contains(needle), "usage lacks {needle}");
    }
}

/// Runs a start mode on in-memory streams; returns exit code, stdout and stderr.
fn run(
    mode: &StartMode,
    backend: &mut dyn fhs_mcp::Backend,
    stdin: &str,
) -> (Option<i32>, String, String) {
    let (mut input, mut out, mut err) = (stdin.as_bytes(), Vec::new(), Vec::new());
    let code = run_with_streams(
        mode,
        backend,
        None,
        &mut Streams {
            stdin: &mut input,
            stdout: &mut out,
            stderr: &mut err,
        },
    );
    (
        code,
        String::from_utf8(out).unwrap(),
        String::from_utf8(err).unwrap(),
    )
}

/// `MAT-9`: `--id` names one material ID for the bake and for the preview; without it the
/// bake covers all of them and the preview shows the first.
#[test]
fn headless_commands_take_a_material_id() {
    let StartMode::Bake(bake) = parse(&[
        "--headless",
        "bake",
        "a.fhs.json",
        "--out",
        "target/x",
        "--id",
        "Hair_Fringe",
    ])
    .unwrap() else {
        panic!("a bake");
    };
    assert_eq!(bake.id.as_deref(), Some("Hair_Fringe"));
    let StartMode::RenderPreview(preview) = parse(&[
        "--headless",
        "render-preview",
        "a.fhs.json",
        "--channel=albedo",
        "--out=target/x.png",
        "--id=m2",
    ])
    .unwrap() else {
        panic!("a preview");
    };
    assert_eq!(preview.id.as_deref(), Some("m2"));
    assert_eq!(
        parse(&[
            "--headless",
            "bake",
            "a.fhs.json",
            "--out",
            "target/x",
            "--id"
        ]),
        Err(CliError::MissingValue {
            option: "--id",
            placeholder: "<name>"
        })
    );
    assert!(usage().contains("--id <name>"));

    // A project with two material IDs: all of them, one of them, one that does not exist.
    let dir = tmp_dir("cli_material");
    let project_file = dir.join("Two.fhs.json");
    let mut project = fhs_core::Project::load(sample_path()).unwrap();
    fhs_core::commands::apply(
        &mut project,
        &fhs_core::Command::MaterialAdd {
            name: Some("Fringe".into()),
            ratio: Some(1.0),
            orient: None,
            index: None,
        },
    )
    .unwrap();
    project.save(&project_file).unwrap();
    let file = slashes(&project_file);
    let out = slashes(&dir.join("textures"));

    let mut backend = MockBackend::writing_files();
    let mode = parse(&["--headless", "bake", &file, "--out", &out, "--res", "512"]).unwrap();
    let (code, stdout, stderr) = run(&mode, &mut backend, "");
    assert_eq!(code, Some(EXIT_OK), "{stderr}");
    assert_eq!(stdout.lines().count(), 18);
    assert!(stdout.contains("T_Two_ID_01_A.png") && stdout.contains("T_Two_Fringe_A.png"));
    assert!(stderr.contains("of \"ID_01\" at 512 x 256 px"), "{stderr}");
    assert!(stderr.contains("of \"Fringe\" at 512 x 512 px"), "{stderr}");
    assert!(stderr.contains("Wrote 18 file(s)"), "{stderr}");

    let mut backend = MockBackend::writing_files();
    let mode = parse(&[
        "--headless",
        "bake",
        &file,
        "--out",
        &out,
        "--res",
        "512",
        "--id",
        "Fringe",
    ])
    .unwrap();
    let (code, stdout, stderr) = run(&mode, &mut backend, "");
    assert_eq!(code, Some(EXIT_OK), "{stderr}");
    assert_eq!(stdout.lines().count(), 9);
    assert!(
        stdout.lines().all(|line| line.contains("T_Two_Fringe_")),
        "{stdout}"
    );
    assert!(matches!(
        &backend.calls[0],
        BackendCall::Bake { materials, .. } if materials == &[1]
    ));

    let mode = parse(&["--headless", "bake", &file, "--out", &out, "--id", "Nope"]).unwrap();
    let (code, stdout, stderr) = run(&mode, &mut MockBackend::new(), "");
    assert_eq!(code, Some(EXIT_FAILURE));
    assert!(stdout.is_empty());
    assert!(
        stderr.contains("no material ID \"Nope\"") && stderr.contains("ID_01, Fringe"),
        "{stderr}"
    );

    // The preview of the second material ID is square.
    let png = slashes(&dir.join("fringe.png"));
    let mut backend = MockBackend::new();
    let mode = parse(&[
        "--headless",
        "render-preview",
        &file,
        "--channel",
        "albedo",
        "--out",
        &png,
        "--size",
        "128",
        "--id",
        "m2",
    ])
    .unwrap();
    let (code, _, stderr) = run(&mode, &mut backend, "");
    assert_eq!(code, Some(EXIT_OK), "{stderr}");
    assert!(stderr.contains("128 x 128 px"), "{stderr}");
    assert!(matches!(
        &backend.calls[0],
        BackendCall::RenderPreview { request, .. } if request.material == 1
    ));
}

#[test]
fn headless_bake_bakes_and_exports() {
    let dir = tmp_dir("cli_bake");
    let out = dir.join("textures");
    let project = slashes(&sample_path());
    let mode = parse(&[
        "--headless",
        "bake",
        &project,
        "--out",
        &slashes(&out),
        "--res",
        "2048",
    ])
    .unwrap();
    let mut backend = MockBackend::writing_files();
    let (code, stdout, stderr) = run(&mode, &mut backend, "");
    assert_eq!(code, Some(EXIT_OK), "{stderr}");

    // stdout lists the files, one per line; the summary for people is on stderr.
    let files: Vec<&str> = stdout.lines().collect();
    assert_eq!(files.len(), 9);
    for file in &files {
        assert!(std::path::Path::new(file).is_file(), "{file}");
    }
    assert!(out.join("T_LongHair_A_ID_01_A.png").is_file());
    assert!(out.join("T_LongHair_A_ID_01_RT.png").is_file());
    assert!(
        stderr.contains("Baked 9 channel(s) at 2048 x 1024 px, wrote 9 file(s)"),
        "{stderr}"
    );

    // The project's own folder and resolution are replaced by the arguments.
    assert_eq!(backend.calls.len(), 2);
    let BackendCall::Bake { settings, .. } = &backend.calls[0] else {
        panic!("expected a bake first");
    };
    assert_eq!(settings.res, 2048);
    let BackendCall::Export {
        settings,
        project_name,
        ..
    } = &backend.calls[1]
    else {
        panic!("expected an export second");
    };
    assert_eq!(settings.out, slashes(&out));
    assert_eq!(project_name, "LongHair_A");

    // Without --res the resolution of the project is used.
    let mode = parse(&["--headless", "bake", &project, "--out", &slashes(&out)]).unwrap();
    let (code, _, stderr) = run(&mode, &mut MockBackend::new(), "");
    assert_eq!(code, Some(EXIT_OK));
    assert!(stderr.contains("4096 x 2048"), "{stderr}");
}

#[test]
fn headless_failures_exit_with_one() {
    let dir = tmp_dir("cli_fail");
    let out = slashes(&dir);
    let project = slashes(&sample_path());

    // The project file is missing.
    let mode = parse(&[
        "--headless",
        "bake",
        "target/no/such.fhs.json",
        "--out",
        &out,
    ])
    .unwrap();
    let mut backend = MockBackend::new();
    let (code, stdout, stderr) = run(&mode, &mut backend, "");
    assert_eq!(code, Some(EXIT_FAILURE));
    assert!(stdout.is_empty());
    assert!(
        stderr.starts_with("fasthairstrand: ") && stderr.contains("such.fhs.json"),
        "{stderr}"
    );
    assert!(backend.calls.is_empty());

    // No renderer.
    let mode = parse(&["--headless", "bake", &project, "--out", &out]).unwrap();
    let (code, stdout, stderr) = run(
        &mode,
        &mut UnavailableBackend::new("no graphics adapter was found"),
        "",
    );
    assert_eq!(code, Some(EXIT_FAILURE));
    assert!(stdout.is_empty());
    assert_eq!(
        stderr.trim(),
        "fasthairstrand: Baking is not available: no graphics adapter was found"
    );

    // The renderer fails.
    let mode = parse(&[
        "--headless",
        "render-preview",
        &project,
        "--channel",
        "ao",
        "--out",
        &format!("{out}/p.png"),
    ])
    .unwrap();
    let mut backend = MockBackend::new();
    backend.fail_with = Some("out of GPU memory".to_owned());
    let (code, _, stderr) = run(&mode, &mut backend, "");
    assert_eq!(code, Some(EXIT_FAILURE));
    assert_eq!(stderr.trim(), "fasthairstrand: out of GPU memory");
    assert!(!dir.join("p.png").exists());

    // The output file cannot be written.
    let mode = parse(&[
        "--headless",
        "render-preview",
        &project,
        "--channel",
        "ao",
        "--out",
        &format!("{out}/missing/p.png"),
    ])
    .unwrap();
    let (code, stdout, stderr) = run(&mode, &mut MockBackend::new(), "");
    assert_eq!(code, Some(EXIT_FAILURE));
    assert!(stdout.is_empty() && stderr.contains("p.png"), "{stderr}");
}

#[test]
fn headless_render_preview_writes_a_png() {
    let dir = tmp_dir("cli_preview");
    let file = dir.join("preview.png");
    let mode = parse(&[
        "--headless",
        "render-preview",
        &slashes(&sample_path()),
        "--channel",
        "albedo",
        "--out",
        &slashes(&file),
        "--size",
        "128",
    ])
    .unwrap();
    let mut backend = MockBackend::new();
    let (code, stdout, stderr) = run(&mode, &mut backend, "");
    assert_eq!(code, Some(EXIT_OK), "{stderr}");
    assert_eq!(stdout.trim(), file.display().to_string().replace('\\', "/"));
    assert!(
        stderr.contains("Rendered albedo at 128 x 64 px"),
        "{stderr}"
    );
    let png = std::fs::read(&file).unwrap();
    assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
    assert_eq!(
        backend.calls,
        [BackendCall::RenderPreview {
            // The headless preview is what the bake would give.
            request: PreviewRequest {
                channel: DisplayChannel::Albedo,
                size: 128,
                quality: Quality::Render,
                material: 0,
            },
            cards: 6,
        }]
    );
}

#[test]
fn mcp_mode_serves_stdio_and_help_prints_usage() {
    let request = |id: u64, tool: &str, arguments: Value| {
        json!({ "jsonrpc": "2.0", "id": id, "method": "tools/call", "params": { "name": tool, "arguments": arguments } }).to_string()
    };
    let stdin = format!(
        "{}\n{}\n",
        request(1, "get_state", json!({})),
        request(2, "render_preview", json!({ "size": 32 })),
    );
    // With a project on the command line the session starts with it.
    let mode = parse(&["--mcp", &slashes(&sample_path())]).unwrap();
    let (code, stdout, stderr) = run(&mode, &mut MockBackend::new(), &stdin);
    assert_eq!(code, Some(EXIT_OK));
    assert!(stderr.is_empty(), "{stderr}");
    let answers: Vec<Value> = stdout
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert_eq!(answers.len(), 2, "stdout carries protocol messages only");
    let state: Value = serde_json::from_str(common::result_text(&answers[0]["result"])).unwrap();
    assert_eq!(
        (state["cards"].as_u64(), state["name"].as_str()),
        (Some(6), Some("LongHair_A"))
    );
    assert_eq!(answers[1]["result"]["content"][0]["type"], "image");

    // The project of the command line brings its mesh (decided 2026-12-22): the backend is
    // told, and the mesh tools know the scene without a mesh_import.
    let mut backend = MockBackend::new();
    let (code, stdout, stderr) = run(
        &mode,
        &mut backend,
        &format!("{}\n", request(1, "mesh_list", json!({}))),
    );
    assert_eq!(code, Some(EXIT_OK), "{stderr}");
    assert_eq!(backend.opened, [Some(sample_path())]);
    let answer: Value = serde_json::from_str(stdout.trim()).unwrap();
    let list: Value = serde_json::from_str(common::result_text(&answer["result"])).unwrap();
    assert_eq!(list["meshes"].as_array().map(Vec::len), Some(2));

    // Without one it starts empty.
    let mode = parse(&["--mcp"]).unwrap();
    let (code, stdout, _) = run(
        &mode,
        &mut MockBackend::new(),
        &format!("{}\n", request(1, "get_state", json!({}))),
    );
    assert_eq!(code, Some(EXIT_OK));
    let answer: Value = serde_json::from_str(stdout.trim()).unwrap();
    let state: Value = serde_json::from_str(common::result_text(&answer["result"])).unwrap();
    assert_eq!(state["cards"], 0);

    // A project that cannot be opened ends the process before anything is written to stdout.
    let mode = parse(&["--mcp", "target/no/such.fhs.json"]).unwrap();
    let (code, stdout, stderr) = run(&mode, &mut MockBackend::new(), &stdin);
    assert_eq!(code, Some(EXIT_FAILURE));
    assert!(stdout.is_empty());
    assert!(stderr.contains("such.fhs.json"), "{stderr}");

    let (code, stdout, stderr) = run(&StartMode::Help, &mut MockBackend::new(), "");
    assert_eq!(code, Some(EXIT_OK));
    assert_eq!(stdout.trim_end(), usage());
    assert!(stderr.is_empty());

    // The GUI is not this crate's business.
    let (code, stdout, _) = run(
        &StartMode::Gui(GuiArgs::default()),
        &mut MockBackend::new(),
        "",
    );
    assert_eq!(code, None);
    assert!(stdout.is_empty());
}
