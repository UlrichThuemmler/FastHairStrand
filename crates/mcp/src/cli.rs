//! The command line of `fasthairstrand.exe`: which start mode the arguments ask for
//! ([`parse_args`]) and the modes that run without a window ([`run_without_window`]).
//!
//! ```text
//! fasthairstrand.exe [files and GUI switches] [--mcp-port <n>]
//! fasthairstrand.exe --headless bake <project.json> --out <folder> [--res <n>]
//! fasthairstrand.exe --headless render-preview <project.json> --channel <name> --out <file.png> [--size <n>]
//! fasthairstrand.exe --headless render-3d <project.json> --out <file.png> [--size <w>x<h>] [--view <name>] ...
//! fasthairstrand.exe --mcp [<project.json>]
//! fasthairstrand.exe --help
//! ```
//!
//! Options with a value are accepted as `--out <folder>` and as `--out=<folder>`.

use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};

use fhs_core::commands::{self, Props};
use fhs_core::{Command, DisplayChannel, Project, Quality};
use serde_json::{json, Map, Value};

use crate::backend::{
    channel_3d_names, display_channel_name, display_channel_names, parse_display_channel,
    AntiAliasing3d, Backend, Background3d, PreviewRequest, ViewDirection, CHANNELS_3D,
};
use crate::rpc::McpService;
use crate::session::{project_name_of, Session};
use crate::stdio;
use crate::tools::ToolError;

/// Exit code: everything worked.
pub const EXIT_OK: i32 = 0;
/// Exit code: the command was understood but failed (file not found, renderer error, …).
pub const EXIT_FAILURE: i32 = 1;
/// Exit code: the command line was wrong.
pub const EXIT_USAGE: i32 = 2;

/// Default long side of `--headless render-preview` in pixels.
pub const DEFAULT_PREVIEW_SIZE: u32 = crate::tools::DEFAULT_PREVIEW_SIZE;

/// Switches of the application that the window-less modes do not interpret but hand on,
/// because the renderer behind them needs them (choice of the graphics API).
const PASS_THROUGH_PREFIXES: [&str; 1] = ["--backend="];

/// What the process should do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StartMode {
    /// Open the window.
    Gui(GuiArgs),
    /// `--headless bake`: bake and export, then exit.
    Bake(BakeArgs),
    /// `--headless render-preview`: write one PNG, then exit.
    RenderPreview(PreviewArgs),
    /// `--headless render-3d`: write one PNG per view of the 3D viewport, then exit.
    Render3d(Render3dArgs),
    /// `--mcp`: MCP server over stdio, no window.
    Mcp(McpArgs),
    /// `--help`: print [`usage`] and exit.
    Help,
}

/// Arguments of the GUI.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct GuiArgs {
    /// Everything this crate does not interpret, unchanged and in order: files to open and
    /// the application's own switches (`--vsync`, `--backend=…`, `--hdri=…`, …).
    pub args: Vec<String>,
    /// `--mcp-port <n>`: serve MCP over HTTP on `127.0.0.1:<n>` next to the window.
    pub mcp_port: Option<u16>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BakeArgs {
    pub project: PathBuf,
    /// Output folder; replaces `bake.out` of the project.
    pub out: PathBuf,
    /// Resolution of the long side; replaces `bake.res` of the project.
    pub res: Option<u32>,
    /// `--id <name>`: bake only this material ID (its name or id); `None` bakes the ones
    /// that are ticked in the project.
    pub id: Option<String>,
    /// Application switches handed on (see [`GuiArgs::args`]); only `--backend=…`.
    pub pass_through: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreviewArgs {
    pub project: PathBuf,
    pub channel: DisplayChannel,
    /// The PNG file to write.
    pub out: PathBuf,
    /// Long side in pixels; default [`DEFAULT_PREVIEW_SIZE`].
    pub size: Option<u32>,
    /// `--id <name>`: the material ID to render (its name or id); `None` is the first.
    pub id: Option<String>,
    pub pass_through: Vec<String>,
}

/// `--headless render-3d` (`MCP-4`): the options are the arguments of the tool `render_3d`,
/// so the command line and an MCP client get the same picture from the same code.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Render3dArgs {
    pub project: PathBuf,
    /// The PNG file to write. With several views each file gets the name of its view
    /// (`shot.png` → `shot_front.png`).
    pub out: PathBuf,
    /// The arguments of the tool `render_3d`, without `path`.
    pub arguments: Map<String, Value>,
    pub pass_through: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct McpArgs {
    /// A project to open at the start.
    pub project: Option<PathBuf>,
    pub pass_through: Vec<String>,
}

/// A command line that cannot be understood. The message is meant for the user.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CliError {
    #[error("{option} needs a value: {option} {placeholder}")]
    MissingValue {
        option: &'static str,
        placeholder: &'static str,
    },
    #[error("{option} must be {expected}, found \"{value}\"")]
    InvalidValue {
        option: &'static str,
        expected: String,
        value: String,
    },
    #[error("--headless needs a command: bake, render-preview or render-3d")]
    MissingHeadlessCommand,
    #[error("unknown headless command \"{0}\" (known: bake, render-preview, render-3d)")]
    UnknownHeadlessCommand(String),
    #[error("{mode} needs {what}")]
    Missing {
        mode: &'static str,
        what: &'static str,
    },
    #[error("{mode} does not know the option \"{option}\"")]
    UnknownOption { mode: &'static str, option: String },
    #[error("{mode} takes one project file, found a second one: \"{argument}\"")]
    UnexpectedArgument {
        mode: &'static str,
        argument: String,
    },
    #[error("{first} and {second} cannot be combined")]
    Conflict {
        first: &'static str,
        second: &'static str,
    },
}

/// The text for `--help`.
pub fn usage() -> String {
    format!(
        "FastHairStrand - hair texture generator for hair cards\n\
         \n\
         Usage:\n\
         \x20 fasthairstrand.exe [file ...] [--mcp-port <n>]\n\
         \x20     Opens the window. Files: a project (*.fhs.json) and/or a mesh (FBX, glTF, GLB).\n\
         \x20     --mcp-port <n>   serve MCP over HTTP on http://127.0.0.1:<n>/mcp next to the\n\
         \x20                      window; changes made by an agent show up at once\n\
         \n\
         \x20 fasthairstrand.exe --headless bake <project.json> --out <folder> [--res <n>] [--id <name>]\n\
         \x20     Bakes all channels that are switched on in the project and writes the textures,\n\
         \x20     one set per material ID.\n\
         \x20     --out <folder>   output folder (replaces the one stored in the project)\n\
         \x20     --res <n>        resolution of the long side in pixels, e.g. 4096\n\
         \x20     --id <name>      only this material ID (default: the ticked ones)\n\
         \n\
         \x20 fasthairstrand.exe --headless render-preview <project.json> --channel <name> --out <file.png> [--size <n>] [--id <name>]\n\
         \x20     Renders the UV space of a material ID in one channel into a PNG file.\n\
         \x20     --channel <name> {channels}\n\
         \x20     --size <n>       long side in pixels (default {size})\n\
         \x20     --id <name>      the material ID (default: the first)\n\
         \n\
         \x20 fasthairstrand.exe --headless render-3d <project.json> --out <file.png> [options]\n\
         \x20     Renders the 3D viewport without a window: the mesh the project names with the\n\
         \x20     hair shader and the hair of the project, as the window shows it once it\n\
         \x20     stands still. One PNG per view.\n\
         \x20     --size <w>x<h>   size in pixels (default {width}x{height})\n\
         \x20     --view <name>    {views} (default three_quarter);\n\
         \x20                      figure_left / figure_right show that side of a figure that\n\
         \x20                      faces +Z (camera on +X / -X);\n\
         \x20                      several --view write several files (shot_front.png, ...)\n\
         \x20     --orbit-yaw <deg>, --orbit-pitch <deg>   turn the camera from the view\n\
         \x20     --distance <f>   factor on the camera distance (0.5 = close-up)\n\
         \x20     --no-frame       do not fit the meshes into the picture (they fill it up to\n\
         \x20                      a margin of 5 % otherwise)\n\
         \x20     --eye <x,y,z> --target <x,y,z>   a free camera instead of --view\n\
         \x20     --fov <deg>      vertical opening angle (default 45)\n\
         \x20     --light-yaw <deg>   rotation of light and environment\n\
         \x20     --aa <level>     {levels}: 1, 16 or 64 pictures averaged (default standard)\n\
         \x20     --channel <name> what the hair shows: {channels_3d}\n\
         \x20     --hair <list>    hair controls for this picture, e.g. unlit or roughness=0.2,backlit=0\n\
         \x20     --background <b> viewport (default), transparent or a colour as #rrggbb\n\
         \x20     --mesh <name>    show only this mesh (repeatable); <mesh>:<slot> shows only\n\
         \x20                      that material slot of it, e.g. the fringe without the\n\
         \x20                      side strands of the same mesh\n\
         \x20     --focus <name>   fit this mesh into the picture, the others stay visible\n\
         \x20                      (repeatable); <mesh>:<slot> fits one material slot of it;\n\
         \x20                      with --distance a close-up of one part\n\
         \n\
         \x20 fasthairstrand.exe --mcp [<project.json>]\n\
         \x20     MCP server over stdio (JSON-RPC, one message per line), no window. A project\n\
         \x20     brings the mesh it names.\n\
         \n\
         \x20 fasthairstrand.exe --help\n\
         \n\
         Exit codes: 0 success, 1 the command failed, 2 wrong command line.",
        channels = display_channel_names().join(", "),
        size = DEFAULT_PREVIEW_SIZE,
        width = crate::tools::DEFAULT_3D_SIZE[0],
        height = crate::tools::DEFAULT_3D_SIZE[1],
        views = ViewDirection::names().join(", "),
        levels = AntiAliasing3d::names().join(", "),
        channels_3d = channel_3d_names().join(", "),
    )
}

/// The value options this crate interprets.
const VALUE_OPTIONS: [(&str, &str); 19] = [
    ("--out", "<path>"),
    ("--res", "<pixels>"),
    ("--channel", "<name>"),
    ("--size", "<pixels>"),
    ("--id", "<name>"),
    ("--mcp-port", "<port>"),
    ("--view", "<name>"),
    ("--orbit-yaw", "<degrees>"),
    ("--orbit-pitch", "<degrees>"),
    ("--distance", "<factor>"),
    ("--eye", "<x,y,z>"),
    ("--target", "<x,y,z>"),
    ("--fov", "<degrees>"),
    ("--light-yaw", "<degrees>"),
    ("--aa", "<level>"),
    ("--hair", "<name=value,...>"),
    ("--background", "<viewport|transparent|#rrggbb>"),
    ("--mesh", "<name>"),
    ("--focus", "<name>"),
];

/// One argument after the split into option and value.
enum Item {
    /// A known value option with its value.
    Value(&'static str, String),
    /// Anything else, as it was written.
    Other(String),
}

/// Joins `--out <x>` and `--out=<x>` into one form.
fn split_options(args: Vec<String>, known: &[&'static str]) -> Result<Vec<Item>, CliError> {
    let mut items = Vec::with_capacity(args.len());
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        let option = VALUE_OPTIONS.iter().find(|(name, _)| {
            known.contains(name)
                && (arg == *name || arg.strip_prefix(name).is_some_and(|r| r.starts_with('=')))
        });
        let Some(&(name, placeholder)) = option else {
            items.push(Item::Other(arg));
            continue;
        };
        let missing = CliError::MissingValue {
            option: name,
            placeholder,
        };
        let value = match arg.split_once('=') {
            Some((_, value)) => value.to_owned(),
            // The next argument is the value, unless it is another option.
            None => match args.next() {
                Some(value) if !value.starts_with("--") => value,
                _ => return Err(missing),
            },
        };
        if value.is_empty() {
            return Err(missing);
        }
        items.push(Item::Value(name, value));
    }
    Ok(items)
}

fn number(
    option: &'static str,
    value: &str,
    range: std::ops::RangeInclusive<u32>,
) -> Result<u32, CliError> {
    value
        .parse::<u32>()
        .ok()
        .filter(|n| range.contains(n))
        .ok_or_else(|| CliError::InvalidValue {
            option,
            expected: format!(
                "a whole number between {} and {}",
                range.start(),
                range.end()
            ),
            value: value.to_owned(),
        })
}

/// Reads the arguments of the process (without the program name).
pub fn parse_args<I, S>(args: I) -> Result<StartMode, CliError>
where
    I: IntoIterator<Item = S>,
    S: Into<String>,
{
    let args: Vec<String> = args.into_iter().map(Into::into).collect();
    if args
        .iter()
        .any(|a| matches!(a.as_str(), "--help" | "-h" | "/?"))
    {
        return Ok(StartMode::Help);
    }
    let has = |name: &str| args.iter().any(|a| a == name);
    let has_port = args
        .iter()
        .any(|a| a == "--mcp-port" || a.starts_with("--mcp-port="));
    match (has("--headless"), has("--mcp"), has_port) {
        (true, true, _) => Err(CliError::Conflict {
            first: "--headless",
            second: "--mcp",
        }),
        (true, _, true) => Err(CliError::Conflict {
            first: "--headless",
            second: "--mcp-port",
        }),
        (_, true, true) => Err(CliError::Conflict {
            first: "--mcp",
            second: "--mcp-port",
        }),
        (true, false, false) => parse_headless(args),
        (false, true, false) => parse_mcp(args),
        (false, false, _) => parse_gui(args),
    }
}

/// Reads the arguments of the running process.
pub fn parse_env() -> Result<StartMode, CliError> {
    parse_args(
        std::env::args_os()
            .skip(1)
            .map(|arg| arg.to_string_lossy().into_owned()),
    )
}

fn parse_gui(args: Vec<String>) -> Result<StartMode, CliError> {
    let mut gui = GuiArgs::default();
    for item in split_options(args, &["--mcp-port"])? {
        match item {
            Item::Value(_, value) => gui.mcp_port = Some(port(&value)?),
            Item::Other(arg) => gui.args.push(arg),
        }
    }
    Ok(StartMode::Gui(gui))
}

fn port(value: &str) -> Result<u16, CliError> {
    // Port 0 would let the system pick one, and nobody could tell the client which.
    number("--mcp-port", value, 1..=65535).map(|n| n as u16)
}

/// Positional arguments and handed-on switches of a window-less mode.
struct Positional {
    mode: &'static str,
    project: Option<PathBuf>,
    pass_through: Vec<String>,
}

impl Positional {
    fn new(mode: &'static str) -> Self {
        Self {
            mode,
            project: None,
            pass_through: Vec::new(),
        }
    }

    fn take(&mut self, arg: String) -> Result<(), CliError> {
        if PASS_THROUGH_PREFIXES.iter().any(|p| arg.starts_with(p)) {
            self.pass_through.push(arg);
        } else if arg.starts_with("--") {
            return Err(CliError::UnknownOption {
                mode: self.mode,
                option: arg,
            });
        } else if self.project.is_some() {
            return Err(CliError::UnexpectedArgument {
                mode: self.mode,
                argument: arg,
            });
        } else {
            self.project = Some(PathBuf::from(arg));
        }
        Ok(())
    }
}

fn parse_mcp(args: Vec<String>) -> Result<StartMode, CliError> {
    let mut rest = Positional::new("--mcp");
    for arg in args.into_iter().filter(|a| a != "--mcp") {
        rest.take(arg)?;
    }
    Ok(StartMode::Mcp(McpArgs {
        project: rest.project,
        pass_through: rest.pass_through,
    }))
}

fn parse_headless(args: Vec<String>) -> Result<StartMode, CliError> {
    // The command is the argument right after --headless.
    let at = args.iter().position(|a| a == "--headless").unwrap_or(0);
    let command = match args.get(at + 1) {
        Some(command) if !command.starts_with("--") => command.clone(),
        _ => return Err(CliError::MissingHeadlessCommand),
    };
    let rest: Vec<String> = args
        .into_iter()
        .enumerate()
        .filter(|(i, _)| *i != at && *i != at + 1)
        .map(|(_, arg)| arg)
        .collect();
    match command.as_str() {
        "bake" => {
            const MODE: &str = "--headless bake";
            let (mut positional, mut out, mut res) = (Positional::new(MODE), None, None);
            let mut id = None;
            for item in split_options(rest, &["--out", "--res", "--id"])? {
                match item {
                    Item::Value("--out", value) => out = Some(PathBuf::from(value)),
                    Item::Value("--id", value) => id = Some(value),
                    Item::Value(_, value) => res = Some(number("--res", &value, 16..=16384)?),
                    Item::Other(arg) => positional.take(arg)?,
                }
            }
            Ok(StartMode::Bake(BakeArgs {
                project: positional.project.ok_or(CliError::Missing {
                    mode: MODE,
                    what: "a project file: --headless bake <project.json> --out <folder>",
                })?,
                out: out.ok_or(CliError::Missing {
                    mode: MODE,
                    what: "an output folder: --out <folder>",
                })?,
                res,
                id,
                pass_through: positional.pass_through,
            }))
        }
        "render-preview" => {
            const MODE: &str = "--headless render-preview";
            let mut positional = Positional::new(MODE);
            let (mut out, mut channel, mut size) = (None, None, None);
            let mut id = None;
            for item in split_options(rest, &["--out", "--channel", "--size", "--id"])? {
                match item {
                    Item::Value("--out", value) => out = Some(PathBuf::from(value)),
                    Item::Value("--id", value) => id = Some(value),
                    Item::Value("--channel", value) => {
                        channel = Some(parse_display_channel(&value).ok_or_else(|| {
                            CliError::InvalidValue {
                                option: "--channel",
                                expected: format!("one of {}", display_channel_names().join(", ")),
                                value,
                            }
                        })?);
                    }
                    Item::Value(_, value) => size = Some(number("--size", &value, 16..=8192)?),
                    Item::Other(arg) => positional.take(arg)?,
                }
            }
            Ok(StartMode::RenderPreview(PreviewArgs {
                project: positional.project.ok_or(CliError::Missing {
                    mode: MODE,
                    what: "a project file: --headless render-preview <project.json> --channel <name> --out <file.png>",
                })?,
                channel: channel.ok_or(CliError::Missing {
                    mode: MODE,
                    what: "a channel: --channel <name> (e.g. albedo)",
                })?,
                out: out.ok_or(CliError::Missing {
                    mode: MODE,
                    what: "an output file: --out <file.png>",
                })?,
                size,
                id,
                pass_through: positional.pass_through,
            }))
        }
        "render-3d" => parse_render_3d(rest),
        _ => Err(CliError::UnknownHeadlessCommand(command)),
    }
}

/// The options of `--headless render-3d`, read into the arguments of the tool `render_3d`.
/// Names are checked here (a wrong one is a wrong command line); whether the numbers make a
/// camera is the tool's business, with its messages.
fn parse_render_3d(rest: Vec<String>) -> Result<StartMode, CliError> {
    const MODE: &str = "--headless render-3d";
    const OPTIONS: [&str; 14] = [
        "--out",
        "--size",
        "--view",
        "--orbit-yaw",
        "--orbit-pitch",
        "--distance",
        "--eye",
        "--target",
        "--fov",
        "--light-yaw",
        "--aa",
        "--channel",
        "--hair",
        "--background",
    ];
    let known: Vec<&'static str> = OPTIONS.into_iter().chain(["--mesh", "--focus"]).collect();
    let mut positional = Positional::new(MODE);
    let mut out = None;
    let mut arguments = Map::new();
    let (mut views, mut meshes): (Vec<Value>, Vec<Value>) = (Vec::new(), Vec::new());
    let mut focus: Vec<Value> = Vec::new();
    let invalid = |option: &'static str, expected: &str, value: &str| CliError::InvalidValue {
        option,
        expected: expected.to_owned(),
        value: value.to_owned(),
    };
    let decimal = |option: &'static str, value: &str| -> Result<Value, CliError> {
        value
            .trim()
            .parse::<f64>()
            .ok()
            .filter(|n| n.is_finite())
            .map(|n| json!(n))
            .ok_or_else(|| invalid(option, "a number", value))
    };
    for item in split_options(rest, &known)? {
        let (option, value) = match item {
            Item::Value(option, value) => (option, value),
            // The one switch without a value.
            Item::Other(arg) if arg == "--no-frame" => {
                arguments.insert("frame".to_owned(), json!(false));
                continue;
            }
            Item::Other(arg) => {
                positional.take(arg)?;
                continue;
            }
        };
        match option {
            "--out" => out = Some(PathBuf::from(value)),
            "--size" => {
                let side = |text: &str| {
                    number(
                        "--size",
                        text,
                        *crate::tools::SIDE_3D.start()..=*crate::tools::SIDE_3D.end(),
                    )
                    .map_err(|_| {
                        invalid(
                            "--size",
                            &format!(
                                "<width>x<height> in pixels, each between {} and {}",
                                crate::tools::SIDE_3D.start(),
                                crate::tools::SIDE_3D.end()
                            ),
                            &value,
                        )
                    })
                };
                // `900` is a square picture.
                let (width, height) = match value.split_once(['x', 'X']) {
                    Some((width, height)) => (side(width)?, side(height)?),
                    None => (side(&value)?, side(&value)?),
                };
                arguments.insert("width".to_owned(), json!(width));
                arguments.insert("height".to_owned(), json!(height));
            }
            "--view" => {
                let direction = ViewDirection::parse(&value).ok_or_else(|| {
                    let known = format!("one of {}", ViewDirection::names().join(", "));
                    match ViewDirection::removed(&value) {
                        Some(hint) => invalid("--view", &format!("{known}; {hint}"), &value),
                        None => invalid("--view", &known, &value),
                    }
                })?;
                views.push(json!(direction.name()));
            }
            "--aa" => {
                let level = AntiAliasing3d::parse(&value).ok_or_else(|| {
                    invalid(
                        "--aa",
                        &format!("one of {}", AntiAliasing3d::names().join(", ")),
                        &value,
                    )
                })?;
                arguments.insert("aa".to_owned(), json!(level.name()));
            }
            "--channel" => {
                let channel = parse_display_channel(&value)
                    .filter(|channel| CHANNELS_3D.contains(channel))
                    .ok_or_else(|| {
                        invalid(
                            "--channel",
                            &format!("one of {}", channel_3d_names().join(", ")),
                            &value,
                        )
                    })?;
                arguments.insert("channel".to_owned(), json!(display_channel_name(channel)));
            }
            "--background" => {
                let background = Background3d::parse(&value).ok_or_else(|| {
                    invalid(
                        "--background",
                        "viewport, transparent or a colour as #rrggbb",
                        &value,
                    )
                })?;
                arguments.insert("background".to_owned(), json!(background.name()));
            }
            "--eye" | "--target" => {
                let numbers: Vec<Value> = value
                    .split(',')
                    .map(|part| decimal(option, part))
                    .collect::<Result<_, _>>()
                    .map_err(|_| invalid(option, "three numbers x,y,z", &value))?;
                if numbers.len() != 3 {
                    return Err(invalid(option, "three numbers x,y,z", &value));
                }
                arguments.insert(option[2..].to_owned(), Value::Array(numbers));
            }
            "--hair" => {
                let props = hair_props(&value)
                    .ok_or_else(|| invalid("--hair", "a list like unlit,roughness=0.2", &value))?;
                arguments.insert("hair".to_owned(), Value::Object(props));
            }
            // A mesh, or one material slot of it as <mesh>:<slot>.
            "--mesh" | "--focus" => {
                let part = match value.rsplit_once(':') {
                    Some((mesh, slot)) if !mesh.is_empty() && !slot.is_empty() => {
                        json!({ "mesh": mesh, "slot": slot })
                    }
                    _ => json!(value),
                };
                if option == "--mesh" {
                    meshes.push(part);
                } else {
                    focus.push(part);
                }
            }
            // --orbit-yaw, --orbit-pitch, --distance, --fov, --light-yaw: one number each,
            // under the name of the argument (`--orbit-yaw` → `orbit_yaw`).
            _ => {
                arguments.insert(option[2..].replace('-', "_"), decimal(option, &value)?);
            }
        }
    }
    match views.len() {
        0 => {}
        1 => {
            arguments.insert("view".to_owned(), views.remove(0));
        }
        _ => {
            arguments.insert("views".to_owned(), Value::Array(views));
        }
    }
    if !meshes.is_empty() {
        arguments.insert("meshes".to_owned(), Value::Array(meshes));
    }
    if !focus.is_empty() {
        arguments.insert("focus".to_owned(), Value::Array(focus));
    }
    Ok(StartMode::Render3d(Render3dArgs {
        project: positional.project.ok_or(CliError::Missing {
            mode: MODE,
            what: "a project file: --headless render-3d <project.json> --out <file.png>",
        })?,
        out: out.ok_or(CliError::Missing {
            mode: MODE,
            what: "an output file: --out <file.png>",
        })?,
        arguments,
        pass_through: positional.pass_through,
    }))
}

/// `unlit,roughness=0.2,backlit=0` as the properties of the hair controls: a name alone is
/// a switch that is on, `name=0` or `name=false` switches it off, anything else is a number.
fn hair_props(list: &str) -> Option<Map<String, Value>> {
    let mut props = Map::new();
    for part in list.split(',').map(str::trim).filter(|p| !p.is_empty()) {
        let (name, value) = match part.split_once('=') {
            Some((name, value)) => (name.trim(), Some(value.trim())),
            None => (part, None),
        };
        if name.is_empty() {
            return None;
        }
        let value = if name == "unlit" {
            json!(!matches!(value, Some("0" | "false" | "off")))
        } else {
            json!(value?.parse::<f64>().ok().filter(|n| n.is_finite())?)
        };
        props.insert(name.to_owned(), value);
    }
    (!props.is_empty()).then_some(props)
}

/// The streams a window-less mode talks to. `stdout` carries results only (file names, or
/// the MCP messages); everything for a human goes to `stderr`.
pub struct Streams<'a> {
    pub stdin: &'a mut dyn BufRead,
    pub stdout: &'a mut dyn Write,
    pub stderr: &'a mut dyn Write,
}

/// Runs a start mode that needs no window, on the process streams, and returns the exit
/// code. Returns `None` for [`StartMode::Gui`]: opening the window is the application's job.
///
/// `presets_file` is the preset file of the program (next to its settings); the MCP mode
/// reads it and `preset_save` writes it.
pub fn run_without_window(
    mode: &StartMode,
    backend: &mut dyn Backend,
    presets_file: Option<&Path>,
) -> Option<i32> {
    let (stdin, stdout, stderr) = (std::io::stdin(), std::io::stdout(), std::io::stderr());
    let mut streams = Streams {
        stdin: &mut stdin.lock(),
        stdout: &mut stdout.lock(),
        stderr: &mut stderr.lock(),
    };
    run_with_streams(mode, backend, presets_file, &mut streams)
}

/// Like [`run_without_window`], on streams of the caller's choice.
pub fn run_with_streams(
    mode: &StartMode,
    backend: &mut dyn Backend,
    presets_file: Option<&Path>,
    streams: &mut Streams<'_>,
) -> Option<i32> {
    Some(match mode {
        StartMode::Gui(_) => return None,
        StartMode::Help => {
            let _ = writeln!(streams.stdout, "{}", usage());
            EXIT_OK
        }
        StartMode::Bake(args) => run_bake(args, backend, streams),
        StartMode::RenderPreview(args) => run_render_preview(args, backend, streams),
        StartMode::Render3d(args) => run_render_3d(args, backend, streams),
        StartMode::Mcp(args) => run_mcp(args, backend, presets_file, streams),
    })
}

/// Reports a failure on stderr and returns the exit code for it.
fn fail(streams: &mut Streams<'_>, error: &dyn std::fmt::Display) -> i32 {
    let _ = writeln!(streams.stderr, "fasthairstrand: {error}");
    EXIT_FAILURE
}

/// `--headless bake`: loads the project, bakes, exports, prints the written files to stdout
/// (one path per line).
pub fn run_bake(args: &BakeArgs, backend: &mut dyn Backend, streams: &mut Streams<'_>) -> i32 {
    let mut run = || -> Result<_, ToolError> {
        let mut project = Project::load(&args.project)?;
        let mut props = Props::new();
        props.insert("out".to_owned(), json!(args.out.to_string_lossy()));
        if let Some(res) = args.res {
            props.insert("res".to_owned(), json!(res));
        }
        commands::apply(&mut project, &Command::BakeSet { props })?;
        crate::tools::check_bake_settings(&project)?;
        let materials = match &args.id {
            Some(key) => vec![material_named(&project, key)?],
            None => project.baked_materials(),
        };
        if materials.is_empty() {
            return Err(ToolError::Refused(
                "No material ID of the project is ticked for the bake. Name one with --id."
                    .to_owned(),
            ));
        }
        let summaries = backend.bake(&project, &materials)?;
        let files = backend.export(&project, &project_name_of(&args.project), &materials)?;
        Ok((summaries, files))
    };
    match run() {
        Ok((summaries, files)) => {
            for file in &files {
                let _ = writeln!(streams.stdout, "{}", file.path.display());
            }
            match summaries.as_slice() {
                // A project with one material ID reads as it always did.
                [summary] if args.id.is_none() => {
                    let _ = writeln!(
                        streams.stderr,
                        "Baked {} channel(s) at {} x {} px, wrote {} file(s) to {}",
                        summary.channels.len(),
                        summary.width,
                        summary.height,
                        files.len(),
                        args.out.display()
                    );
                }
                _ => {
                    for summary in &summaries {
                        let _ = writeln!(
                            streams.stderr,
                            "Baked {} channel(s) of \"{}\" at {} x {} px",
                            summary.channels.len(),
                            summary.name,
                            summary.width,
                            summary.height,
                        );
                    }
                    let _ = writeln!(
                        streams.stderr,
                        "Wrote {} file(s) to {}",
                        files.len(),
                        args.out.display()
                    );
                }
            }
            EXIT_OK
        }
        Err(error) => fail(streams, &error),
    }
}

/// Index of the material ID with this name or id (`--id`).
fn material_named(project: &Project, key: &str) -> Result<usize, ToolError> {
    project.material_by_id_or_name(key).ok_or_else(|| {
        let known: Vec<&str> = project.materials.iter().map(|m| m.name.as_str()).collect();
        ToolError::Refused(format!(
            "The project has no material ID \"{key}\" (known: {})",
            known.join(", ")
        ))
    })
}

/// `--headless render-preview`: loads the project, renders one channel in bake quality and
/// writes the PNG. Prints the file name to stdout.
pub fn run_render_preview(
    args: &PreviewArgs,
    backend: &mut dyn Backend,
    streams: &mut Streams<'_>,
) -> i32 {
    let mut run = || -> Result<_, ToolError> {
        let project = Project::load(&args.project)?;
        let request = PreviewRequest {
            channel: args.channel,
            size: args.size.unwrap_or(DEFAULT_PREVIEW_SIZE),
            quality: Quality::Render,
            material: match &args.id {
                Some(key) => material_named(&project, key)?,
                None => 0,
            },
        };
        let image = backend.render_preview(&project, &request)?;
        std::fs::write(&args.out, &image.png).map_err(|source| ToolError::Io {
            path: args.out.clone(),
            source,
        })?;
        Ok(image)
    };
    match run() {
        Ok(image) => {
            let _ = writeln!(streams.stdout, "{}", args.out.display());
            let _ = writeln!(
                streams.stderr,
                "Rendered {} at {} x {} px",
                display_channel_name(args.channel),
                image.width,
                image.height
            );
            EXIT_OK
        }
        Err(error) => fail(streams, &error),
    }
}

/// `--headless render-3d`: opens the project and calls the tool `render_3d` with the
/// arguments of the command line and `--out` as its `path`. Prints the written files to
/// stdout (one path per line).
pub fn run_render_3d(
    args: &Render3dArgs,
    backend: &mut dyn Backend,
    streams: &mut Streams<'_>,
) -> i32 {
    let mut run = || -> Result<Value, ToolError> {
        let mut session = Session::open(&args.project)?;
        let mut arguments = args.arguments.clone();
        arguments.insert("path".to_owned(), json!(args.out.to_string_lossy()));
        // The files are the result; nobody looks at a preview here.
        arguments.insert("inline".to_owned(), json!("none"));
        let tool = crate::tools::all_tools()
            .into_iter()
            .find(|tool| tool.name == "render_3d")
            .ok_or_else(|| ToolError::Refused("The tool render_3d is missing.".to_owned()))?;
        Ok(crate::tools::call(&tool, &arguments, &mut session, backend)?.data)
    };
    match run() {
        Ok(data) => {
            let images = data["images"].as_array().cloned().unwrap_or_default();
            for image in &images {
                if let Some(path) = image["path"].as_str() {
                    let _ = writeln!(streams.stdout, "{path}");
                }
            }
            for notice in data["notices"].as_array().into_iter().flatten() {
                let _ = writeln!(
                    streams.stderr,
                    "fasthairstrand: {}",
                    notice.as_str().unwrap_or_default()
                );
            }
            let _ = writeln!(
                streams.stderr,
                "Rendered {} picture(s) of {} at {} x {} px, {} averaged each \
                 (setup {} ms, pictures {} ms)",
                images.len(),
                data["mesh_file"].as_str().unwrap_or_default(),
                data["width"],
                data["height"],
                data["aa_pictures"],
                data["setup_ms"],
                data["render_ms"],
            );
            EXIT_OK
        }
        Err(error) => fail(streams, &error),
    }
}

/// `--mcp`: serves MCP on the given streams until the input ends.
pub fn run_mcp(
    args: &McpArgs,
    backend: &mut dyn Backend,
    presets_file: Option<&Path>,
    streams: &mut Streams<'_>,
) -> i32 {
    let session = match &args.project {
        Some(path) => Session::open(path),
        None => Ok(Session::default()),
    };
    let session = session.and_then(|session| match presets_file {
        Some(path) => session.with_presets_file(path),
        None => Ok(session),
    });
    let mut session = match session {
        Ok(session) => session,
        Err(error) => return fail(streams, &error),
    };
    // The project of the command line brings its mesh, as it does in the window.
    if args.project.is_some() {
        let opened = backend.project_opened(session.project(), session.path.as_deref());
        if let Some(note) = opened.note {
            let _ = writeln!(streams.stderr, "fasthairstrand: {note}");
        }
    }
    let service = McpService::new();
    match stdio::serve(
        &service,
        &mut session,
        backend,
        &mut *streams.stdin,
        &mut *streams.stdout,
    ) {
        Ok(()) => EXIT_OK,
        Err(error) => fail(streams, &error),
    }
}
