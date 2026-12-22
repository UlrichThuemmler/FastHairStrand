//! The tool `render_3d` (`MCP-4`): reads its arguments into a [`Render3dRequest`], lets the
//! backend render and answers with the pictures or the files they were written to.
//!
//! `--headless render-3d` goes through the same function (`cli::run_render_3d` builds the
//! arguments from its options), so both read, check and answer alike.

use std::path::{Path, PathBuf};

use fhs_core::commands::{self, Props};
use fhs_core::{Command, DisplayChannel};
use serde_json::{json, Map, Value};

use super::inline::{inline_arg, inline_image, preview_note, Inline};
use super::{ToolError, ToolOutput, DEFAULT_3D_SIZE, SIDE_3D};
use crate::backend::{
    channel_3d_names, display_channel_name, parse_display_channel, AntiAliasing3d, Backend,
    Background3d, Camera3d, MeshPart, Render3dRequest, View3d, ViewDirection, CHANNELS_3D,
};
use crate::session::Session;

type Args = Map<String, Value>;

/// Most pictures one call renders.
pub const MAX_VIEWS: usize = 16;

/// The arguments that describe the camera of one picture by a direction.
const DIRECTION_KEYS: [&str; 5] = ["view", "frame", "orbit_yaw", "orbit_pitch", "distance"];
/// What an entry of `views` may say.
const VIEW_KEYS: [&str; 10] = [
    "name",
    "view",
    "frame",
    "orbit_yaw",
    "orbit_pitch",
    "distance",
    "eye",
    "target",
    "fov",
    "light_yaw",
];

fn invalid(message: impl Into<String>) -> ToolError {
    ToolError::InvalidArguments(message.into())
}

/// A number argument within `range`; the limits are part of the message.
fn number(
    args: &Args,
    key: &str,
    range: std::ops::RangeInclusive<f64>,
) -> Result<Option<f32>, ToolError> {
    let Some(value) = args.get(key) else {
        return Ok(None);
    };
    let number = value
        .as_f64()
        .filter(|n| n.is_finite())
        .ok_or_else(|| invalid(format!("\"{key}\" must be a number, found {value}")))?;
    if !range.contains(&number) {
        return Err(invalid(format!(
            "\"{key}\" must be between {} and {}, found {number}",
            range.start(),
            range.end()
        )));
    }
    Ok(Some(number as f32))
}

/// A point `[x, y, z]`.
fn point(args: &Args, key: &str) -> Result<Option<[f32; 3]>, ToolError> {
    let Some(value) = args.get(key) else {
        return Ok(None);
    };
    let wrong = || {
        invalid(format!(
            "\"{key}\" must be three numbers [x, y, z], found {value}"
        ))
    };
    let list = value
        .as_array()
        .filter(|l| l.len() == 3)
        .ok_or_else(wrong)?;
    let mut point = [0.0f32; 3];
    for (slot, item) in point.iter_mut().zip(list) {
        let number = item
            .as_f64()
            .filter(|n| n.is_finite() && n.abs() <= 1e6)
            .ok_or_else(wrong)?;
        *slot = number as f32;
    }
    Ok(Some(point))
}

/// The camera of one picture. `own` is what the picture itself says (the arguments of the
/// call, or one entry of `views`), `shared` the arguments of the call an entry falls back to.
fn view_of(own: &Args, shared: Option<&Args>, fallback_name: &str) -> Result<View3d, ToolError> {
    // What the picture says itself wins; a free camera takes no direction from the call.
    let with_shared = |key: &str| -> Args {
        let mut args = Args::new();
        if let Some(value) = own.get(key).or_else(|| shared.and_then(|s| s.get(key))) {
            args.insert(key.to_owned(), value.clone());
        }
        args
    };
    let fov = number(&with_shared("fov"), "fov", 1.0..=150.0)?;
    let light_yaw = number(&with_shared("light_yaw"), "light_yaw", -3600.0..=3600.0)?;

    let free = own.contains_key("eye") || own.contains_key("target");
    let (camera, default_name) = if free {
        if let Some(key) = DIRECTION_KEYS.iter().find(|key| own.contains_key(**key)) {
            return Err(invalid(format!(
                "eye and target fix the camera: \"{key}\" cannot be combined with them"
            )));
        }
        let (Some(eye), Some(target)) = (point(own, "eye")?, point(own, "target")?) else {
            return Err(invalid(
                "a free camera needs both \"eye\" and \"target\", each as [x, y, z]",
            ));
        };
        if eye == target {
            return Err(invalid(format!(
                "\"eye\" and \"target\" are the same point {eye:?}: the camera has no direction"
            )));
        }
        (Camera3d::LookAt { eye, target }, None)
    } else {
        let direction = match with_shared("view").get("view") {
            None => ViewDirection::ThreeQuarter,
            Some(value) => value
                .as_str()
                .and_then(ViewDirection::parse)
                .ok_or_else(|| {
                    let known = ViewDirection::names().join(", ");
                    match value.as_str().and_then(ViewDirection::removed) {
                        Some(hint) => invalid(format!("{hint} (known views: {known})")),
                        None => invalid(format!("unknown view {value} (known: {known})")),
                    }
                })?,
        };
        let frame = match with_shared("frame").get("frame") {
            None => true,
            Some(value) => value.as_bool().ok_or_else(|| {
                invalid(format!("\"frame\" must be true or false, found {value}"))
            })?,
        };
        let turn = |key: &str, limit: f64| number(&with_shared(key), key, -limit..=limit);
        let camera = Camera3d::Direction {
            direction,
            frame,
            orbit_yaw: turn("orbit_yaw", 360.0)?.unwrap_or(0.0),
            orbit_pitch: turn("orbit_pitch", 180.0)?.unwrap_or(0.0),
            distance: number(&with_shared("distance"), "distance", 0.01..=100.0)?.unwrap_or(1.0),
        };
        (camera, Some(direction.name()))
    };
    let name = match own.get("name") {
        None => default_name.unwrap_or(fallback_name).to_owned(),
        Some(value) => value
            .as_str()
            .map(file_part)
            .filter(|name| !name.is_empty())
            .ok_or_else(|| {
                invalid(format!(
                    "\"name\" of a view must be text with at least one letter or digit, found {value}"
                ))
            })?,
    };
    Ok(View3d {
        name,
        camera,
        fov,
        light_yaw,
    })
}

/// A name as part of a file name: letters, digits, `-` and `_`; anything else becomes `_`.
fn file_part(name: &str) -> String {
    let part: String = name
        .trim()
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    if part.chars().any(char::is_alphanumeric) {
        part
    } else {
        String::new()
    }
}

/// Makes the names of the views unique: `front`, `front_2`, `front_3`.
fn unique_names(views: &mut [View3d]) {
    let mut seen: Vec<String> = Vec::with_capacity(views.len());
    for view in views {
        let base = view.name.clone();
        let mut n = 2;
        while seen
            .iter()
            .any(|name| name.eq_ignore_ascii_case(&view.name))
        {
            view.name = format!("{base}_{n}");
            n += 1;
        }
        seen.push(view.name.clone());
    }
}

/// Reads the arguments of `render_3d`. The top level has passed `tools::validate`.
pub(crate) fn request_from(args: &Args) -> Result<Render3dRequest, ToolError> {
    let side = |key: &str, default: u32| -> Result<u32, ToolError> {
        let range = f64::from(*SIDE_3D.start())..=f64::from(*SIDE_3D.end());
        Ok(number(args, key, range)?.map_or(default, |n| n as u32))
    };
    let anti_aliasing = match args.get("aa") {
        None => AntiAliasing3d::default(),
        Some(value) => value
            .as_str()
            .and_then(AntiAliasing3d::parse)
            .ok_or_else(|| {
                invalid(format!(
                    "unknown aa {value} (known: {})",
                    AntiAliasing3d::names().join(", ")
                ))
            })?,
    };
    let channel = match args.get("channel").and_then(Value::as_str) {
        None => DisplayChannel::Shaded,
        Some(name) => {
            let channel = parse_display_channel(name)
                .ok_or_else(|| invalid(format!("unknown channel \"{name}\"")))?;
            if !CHANNELS_3D.contains(&channel) {
                return Err(invalid(format!(
                    "the 3D viewport cannot show the channel \"{}\" on the hair (it holds no \
                     such map); it can show: {}. render_preview shows every channel in the UV \
                     space",
                    display_channel_name(channel),
                    channel_3d_names().join(", ")
                )));
            }
            channel
        }
    };
    let background = match args.get("background").and_then(Value::as_str) {
        None => Background3d::default(),
        Some(text) => Background3d::parse(text).ok_or_else(|| {
            invalid(format!(
                "\"background\" must be viewport, transparent or a colour as #rrggbb, found \"{text}\""
            ))
        })?,
    };
    // A mesh by name, or one of its material slots: {"mesh": ..., "slot": ...}.
    let parts = |key: &str| -> Result<Option<Vec<MeshPart>>, ToolError> {
        let Some(list) = args.get(key).and_then(Value::as_array) else {
            return Ok(None);
        };
        list.iter()
            .map(|item| {
                let part = match item {
                    Value::String(mesh) => Some(MeshPart {
                        mesh: mesh.clone(),
                        slot: None,
                    }),
                    Value::Object(entry)
                        if entry.keys().all(|key| key == "mesh" || key == "slot") =>
                    {
                        let text = |key: &str| entry.get(key).and_then(Value::as_str);
                        match (text("mesh"), entry.get("slot")) {
                            (Some(mesh), None) => Some(MeshPart {
                                mesh: mesh.to_owned(),
                                slot: None,
                            }),
                            (Some(mesh), Some(Value::String(slot))) => Some(MeshPart {
                                mesh: mesh.to_owned(),
                                slot: Some(slot.clone()),
                            }),
                            _ => None,
                        }
                    }
                    _ => None,
                };
                part.ok_or_else(|| {
                    invalid(format!(
                        "an entry of \"{key}\" must be a mesh name or {{\"mesh\": name, \
                         \"slot\": name of one of its material slots}} (see mesh_list), \
                         found {item}"
                    ))
                })
            })
            .collect::<Result<Vec<_>, _>>()
            .map(Some)
    };
    let meshes = parts("meshes")?;
    let focus = parts("focus")?;

    let mut views = match args.get("views").and_then(Value::as_array) {
        None => vec![view_of(args, None, "view")?],
        Some(list) => {
            if let Some(key) = ["view", "eye", "target"]
                .iter()
                .find(|key| args.contains_key(**key))
            {
                return Err(invalid(format!(
                    "\"{key}\" describes one picture and \"views\" several: pass one of them"
                )));
            }
            if list.len() > MAX_VIEWS {
                return Err(invalid(format!(
                    "\"views\" has {} entries, at most {MAX_VIEWS} pictures are rendered per call",
                    list.len()
                )));
            }
            list.iter()
                .enumerate()
                .map(|(index, entry)| {
                    let fallback = format!("view{}", index + 1);
                    match entry {
                        Value::String(name) => {
                            let mut own = Args::new();
                            own.insert("view".to_owned(), Value::String(name.clone()));
                            view_of(&own, Some(args), &fallback)
                        }
                        Value::Object(own) => {
                            if let Some(key) =
                                own.keys().find(|key| !VIEW_KEYS.contains(&key.as_str()))
                            {
                                return Err(invalid(format!(
                                    "unknown key \"{key}\" in an entry of \"views\" (known: {})",
                                    VIEW_KEYS.join(", ")
                                )));
                            }
                            view_of(own, Some(args), &fallback)
                        }
                        other => Err(invalid(format!(
                            "an entry of \"views\" must be a view name or an object, found {other}"
                        ))),
                    }
                })
                .collect::<Result<Vec<_>, _>>()?
        }
    };
    unique_names(&mut views);
    Ok(Render3dRequest {
        width: side("width", DEFAULT_3D_SIZE[0])?,
        height: side("height", DEFAULT_3D_SIZE[1])?,
        anti_aliasing,
        channel,
        background,
        meshes,
        focus,
        views,
    })
}

/// A path as text with forward slashes: one spelling in every answer, and nothing a client
/// has to escape.
fn slashes(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

/// The file of one picture: `path` itself for a single one, otherwise with the name of the
/// view in front of the extension (`shot.png` → `shot_front.png`).
pub(crate) fn picture_path(path: &Path, name: &str, several: bool) -> PathBuf {
    if !several {
        return path.to_owned();
    }
    let stem = path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let file = match path.extension() {
        Some(extension) => format!("{stem}_{name}.{}", extension.to_string_lossy()),
        None => format!("{stem}_{name}"),
    };
    path.with_file_name(file)
}

/// What a picture shows, in words: which side of a figure that faces +Z (as the sample heads
/// do) the camera looks at, from its direction in degrees (yaw 0 = the camera stands in front
/// on +Z, 90 = on +X, which is the figure's left; pitch up). So that nobody has to work out
/// what "left" means.
pub(crate) fn describe_view(yaw: f32, pitch: f32) -> String {
    if pitch >= 75.0 {
        return "the top of the scene, seen from above".to_owned();
    }
    if pitch <= -75.0 {
        return "the underside of the scene, seen from below".to_owned();
    }
    // Into -180..180.
    let yaw = (yaw % 360.0 + 540.0) % 360.0 - 180.0;
    // The figure's left hand is on +X, where a positive yaw puts the camera.
    let side = if yaw > 0.0 { "left" } else { "right" };
    let seen = match yaw.abs() {
        a if a <= 22.5 => "the front".to_owned(),
        a if a < 67.5 => format!("the front and the {side} side"),
        a if a <= 112.5 => format!("the {side} side"),
        a if a < 157.5 => format!("the back and the {side} side"),
        _ => "the back".to_owned(),
    };
    let height = match pitch {
        p if p >= 40.0 => ", from high above",
        p if p >= 10.0 => ", from slightly above",
        p if p <= -40.0 => ", from far below",
        p if p <= -10.0 => ", from slightly below",
        _ => "",
    };
    format!("{seen} of a figure that faces +Z{height}")
}

pub(crate) fn render_3d(
    args: &Args,
    session: &Session,
    backend: &mut dyn Backend,
) -> Result<ToolOutput, ToolError> {
    let request = request_from(args)?;
    let inline = inline_arg(args)?;
    // Hair controls for this call only: on a copy, the project of the session stays.
    let mut project = session.editor.project().clone();
    if let Some(props) = args.get("hair").and_then(Value::as_object) {
        let props: Props = props.clone().into_iter().collect();
        commands::apply(&mut project, &Command::HairSet { props })?;
    }
    let rendered = backend.render_3d(&project, session.path.as_deref(), &request)?;

    let path = args.get("path").and_then(Value::as_str).map(PathBuf::from);
    let several = rendered.images.len() > 1;
    let mut images = Vec::new();
    let mut listed = Vec::with_capacity(rendered.images.len());
    let mut preview = None;
    for image in &rendered.images {
        let mut entry = json!({
            "name": image.name,
            "width": image.width,
            "height": image.height,
            "bytes": image.png.len(),
            "camera": image.camera,
            "shows": describe_view(image.camera.yaw, image.camera.pitch),
            "light_yaw": image.light_yaw,
        });
        if let Some(path) = &path {
            let file = picture_path(path, &image.name, several);
            std::fs::write(&file, &image.png).map_err(|source| ToolError::Io {
                path: file.clone(),
                source,
            })?;
            entry["path"] = json!(slashes(&file));
        }
        let size = [image.width, image.height];
        let (block, sent, small) = inline_image(backend, &image.png, size, inline);
        entry["inline"] = json!(sent.name());
        if let Some(small) = small {
            entry["inline_size"] = json!(small);
            preview = Some(small);
        }
        images.extend(block);
        listed.push(entry);
    }
    let mut data = json!({
        "width": request.width,
        "height": request.height,
        "aa": request.anti_aliasing.name(),
        "aa_pictures": rendered.pictures,
        "channel": display_channel_name(request.channel),
        "background": request.background.name(),
        // The name of the HDRI file, or what lights the scene without one.
        "environment": if rendered.environment.is_empty() {
            "built-in studio"
        } else {
            rendered.environment.as_str()
        },
        // As the project names it (the same text as in mesh_list), and where it was found.
        "mesh_file": project.scene.mesh_file,
        "mesh_path": rendered.mesh_file.replace('\\', "/"),
        "meshes": rendered.meshes,
        "bounds": { "min": rendered.bounds[0], "max": rendered.bounds[1] },
        "hair": project.scene.hair,
        "images": listed,
        "setup_ms": rendered.setup_ms,
        "render_ms": rendered.render_ms,
    });
    if !rendered.notices.is_empty() {
        data["notices"] = json!(rendered.notices);
    }
    if let Some(small) = preview {
        data["note"] = json!(preview_note(small, [request.width, request.height]));
    }
    debug_assert!(inline != Inline::None || images.is_empty());
    Ok(ToolOutput { data, images })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(value: Value) -> Args {
        value.as_object().cloned().unwrap()
    }

    fn request(value: Value) -> Result<Render3dRequest, String> {
        request_from(&args(value)).map_err(|e| e.to_string())
    }

    #[test]
    fn the_defaults_are_one_framed_three_quarter_view() {
        let request = request(json!({})).unwrap();
        assert_eq!(
            request,
            Render3dRequest {
                width: 1600,
                height: 1000,
                anti_aliasing: AntiAliasing3d::Standard,
                channel: DisplayChannel::Shaded,
                background: Background3d::Viewport,
                meshes: None,
                focus: None,
                views: vec![View3d {
                    name: "three_quarter".to_owned(),
                    camera: Camera3d::Direction {
                        direction: ViewDirection::ThreeQuarter,
                        frame: true,
                        orbit_yaw: 0.0,
                        orbit_pitch: 0.0,
                        distance: 1.0,
                    },
                    fov: None,
                    light_yaw: None,
                }],
            }
        );
    }

    #[test]
    fn a_free_camera_takes_eye_target_and_fov() {
        // `meshes` takes single material slots, like `focus`.
        let parts = request(json!({
            "meshes": ["Head", {"mesh": "HairCards", "slot": "M_Hair_Fringe"}],
            "focus": [{"mesh": "HairCards"}],
        }))
        .unwrap();
        assert_eq!(
            parts.meshes,
            Some(vec![
                MeshPart::whole("Head"),
                MeshPart::slot("HairCards", "M_Hair_Fringe")
            ])
        );
        assert_eq!(parts.focus, Some(vec![MeshPart::whole("HairCards")]));
        let request = request(json!({
            "eye": [0, 1.5, 3], "target": [0, 1.5, 0], "fov": 30, "light_yaw": 45,
            "width": 640, "height": 480, "aa": "high", "channel": "alpha",
            "background": "#102030", "meshes": ["Head"],
        }))
        .unwrap();
        assert_eq!((request.width, request.height), (640, 480));
        assert_eq!(request.anti_aliasing, AntiAliasing3d::High);
        assert_eq!(request.channel, DisplayChannel::Alpha);
        assert_eq!(request.background, Background3d::Color([0x10, 0x20, 0x30]));
        assert_eq!(request.meshes, Some(vec![MeshPart::whole("Head")]));
        assert_eq!(
            request.views,
            vec![View3d {
                name: "view".to_owned(),
                camera: Camera3d::LookAt {
                    eye: [0.0, 1.5, 3.0],
                    target: [0.0, 1.5, 0.0],
                },
                fov: Some(30.0),
                light_yaw: Some(45.0),
            }]
        );
    }

    #[test]
    fn a_camera_that_cannot_exist_is_an_error_that_names_the_argument() {
        for (arguments, part) in [
            (
                json!({"eye": [1, 2, 3], "target": [1, 2, 3]}),
                "\"eye\" and \"target\" are the same point",
            ),
            (
                json!({"eye": [1, 2, 3]}),
                "needs both \"eye\" and \"target\"",
            ),
            (
                json!({"target": [1, 2, 3]}),
                "needs both \"eye\" and \"target\"",
            ),
            (
                json!({"eye": [1, 2], "target": [0, 0, 0]}),
                "\"eye\" must be three numbers [x, y, z]",
            ),
            (
                json!({"eye": [1, "a", 3], "target": [0, 0, 0]}),
                "\"eye\" must be three numbers",
            ),
            (
                json!({"eye": [1, 2, 3], "target": [0, 0, 0], "view": "front"}),
                "\"view\" cannot be combined",
            ),
            (
                json!({"eye": [1, 2, 3], "target": [0, 0, 0], "distance": 2}),
                "\"distance\" cannot be combined",
            ),
            (
                json!({"fov": 0}),
                "\"fov\" must be between 1 and 150, found 0",
            ),
            (
                json!({"fov": 180}),
                "\"fov\" must be between 1 and 150, found 180",
            ),
            (
                json!({"width": 0}),
                "\"width\" must be between 16 and 4096, found 0",
            ),
            (
                json!({"height": 5000}),
                "\"height\" must be between 16 and 4096",
            ),
            (
                json!({"distance": 0}),
                "\"distance\" must be between 0.01 and 100",
            ),
            (
                json!({"view": "bottom"}),
                "unknown view \"bottom\" (known: front, back",
            ),
            (
                json!({"aa": "ultra"}),
                "unknown aa \"ultra\" (known: off, standard, high)",
            ),
            (
                json!({"channel": "normal"}),
                "cannot show the channel \"normal\"",
            ),
            (json!({"channel": "ao"}), "cannot show the channel \"ao\""),
            (json!({"channel": "glow"}), "unknown channel \"glow\""),
            (
                json!({"background": "sky"}),
                "\"background\" must be viewport, transparent",
            ),
            (
                json!({"meshes": ["Head", 3]}),
                "an entry of \"meshes\" must be a mesh name or {\"mesh\": name, \"slot\"",
            ),
            (
                json!({"focus": [{"mesh": "Head", "part": "M_Head"}]}),
                "an entry of \"focus\" must be a mesh name or",
            ),
            // `left` and `right` are gone; the error names the view to take instead.
            (
                json!({"view": "left"}),
                "Use \"figure_left\" for the figure's own left side, or \"figure_right\" for the picture \"left\" used to give",
            ),
            (
                json!({"views": ["front", "right"]}),
                "\"figure_left\" for the picture \"right\" used to give",
            ),
            (
                json!({"views": ["front"], "view": "back"}),
                "\"view\" describes one picture and \"views\" several",
            ),
            (json!({"views": [3]}), "must be a view name or an object"),
            (
                json!({"views": [{"zoom": 2}]}),
                "unknown key \"zoom\" in an entry of \"views\"",
            ),
            (
                json!({"views": [{"name": "..."}]}),
                "\"name\" of a view must be text",
            ),
        ] {
            let error = request(arguments.clone()).expect_err(&arguments.to_string());
            assert!(error.contains(part), "{arguments}: {error}");
        }
        let many: Vec<&str> = std::iter::repeat_n("front", MAX_VIEWS + 1).collect();
        let error = request(json!({ "views": many })).unwrap_err();
        assert!(error.contains("at most 16 pictures"), "{error}");
    }

    #[test]
    fn views_fall_back_to_the_arguments_of_the_call_and_get_unique_names() {
        let request = request(json!({
            "fov": 30, "light_yaw": 90, "distance": 0.5, "orbit_pitch": 10,
            "views": [
                "front",
                "front",
                {"view": "back", "distance": 2, "name": "Hinten links!"},
                {"eye": [0, 0, 5], "target": [0, 0, 0], "fov": 60},
                {"frame": false},
            ],
        }))
        .unwrap();
        let names: Vec<&str> = request.views.iter().map(|v| v.name.as_str()).collect();
        assert_eq!(
            names,
            [
                "front",
                "front_2",
                "Hinten_links_",
                "view4",
                "three_quarter"
            ]
        );
        let direction = |direction, frame, distance| Camera3d::Direction {
            direction,
            frame,
            orbit_yaw: 0.0,
            orbit_pitch: 10.0,
            distance,
        };
        assert_eq!(
            request.views[0].camera,
            direction(ViewDirection::Front, true, 0.5)
        );
        assert_eq!(
            request.views[2].camera,
            direction(ViewDirection::Back, true, 2.0)
        );
        // A free camera takes no direction from the call, but fov and light.
        assert_eq!(
            request.views[3].camera,
            Camera3d::LookAt {
                eye: [0.0, 0.0, 5.0],
                target: [0.0; 3],
            }
        );
        assert_eq!(request.views[3].fov, Some(60.0));
        assert_eq!(request.views[3].light_yaw, Some(90.0));
        assert_eq!(request.views[0].fov, Some(30.0));
        assert_eq!(
            request.views[4].camera,
            direction(ViewDirection::ThreeQuarter, false, 0.5)
        );
    }

    /// Nobody should have to work out which side "left" is: the answer says what is seen.
    #[test]
    fn the_answer_says_which_side_of_the_figure_a_picture_shows() {
        for (yaw, pitch, text) in [
            (0.0, 0.0, "the front of a figure that faces +Z"),
            (180.0, 0.0, "the back of a figure that faces +Z"),
            (-180.0, 5.0, "the back of a figure that faces +Z"),
            // The camera on +X looks at the figure's left side, the one on -X at its right.
            (90.0, 0.0, "the left side of a figure that faces +Z"),
            (-90.0, 0.0, "the right side of a figure that faces +Z"),
            (270.0, 0.0, "the right side of a figure that faces +Z"),
            (
                -34.4,
                20.1,
                "the front and the right side of a figure that faces +Z, from slightly above",
            ),
            (
                140.0,
                -15.0,
                "the back and the left side of a figure that faces +Z, from slightly below",
            ),
            (
                30.0,
                50.0,
                "the front and the left side of a figure that faces +Z, from high above",
            ),
            (0.0, 88.8, "the top of the scene, seen from above"),
            (120.0, -80.0, "the underside of the scene, seen from below"),
        ] {
            assert_eq!(describe_view(yaw, pitch), text, "{yaw} {pitch}");
        }
    }

    #[test]
    fn several_pictures_carry_the_view_in_the_file_name() {
        let path = Path::new("out/shot.png");
        assert_eq!(picture_path(path, "front", false), path);
        assert_eq!(
            picture_path(path, "front", true),
            Path::new("out/shot_front.png")
        );
        assert_eq!(
            picture_path(Path::new("shot"), "top", true),
            Path::new("shot_top")
        );
        assert_eq!(file_part(" a b/c.d "), "a_b_c_d");
        assert_eq!(file_part("../.."), "");
    }
}
