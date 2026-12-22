//! The MCP tools: their descriptions ([`all_tools`]) and what they do.
//!
//! The tools follow the requirement `MCP-3`. Those that change the project are
//! thin wrappers around `fhs_core::Command`: the arguments of `card_set`, `strand_add`, … are
//! exactly the fields of the command with the same JSON name, and each call is one undo step
//! of the session's `Editor`. The tool `command` takes any command as JSON, so nothing in the
//! core is out of reach.

mod handlers;
pub mod inline;
pub(crate) mod render3d;
mod schema;

use std::path::PathBuf;

use fhs_core::{CommandError, ProjectError};
use serde_json::{json, Map, Value};

use crate::backend::{Backend, BackendError};
use crate::session::Session;

pub(crate) use handlers::check_bake_settings;
pub use schema::{all_tools, COMMAND_NAMES};

/// Default long side of a preview in pixels (`render_preview`, `--headless render-preview`).
pub const DEFAULT_PREVIEW_SIZE: u32 = 1024;

/// Default size of a 3D picture in pixels (`render_3d`, `--headless render-3d`).
pub const DEFAULT_3D_SIZE: [u32; 2] = [1600, 1000];
/// Smallest and largest side of a 3D picture in pixels. The viewport keeps about 60 bytes
/// per pixel on the graphics card, so 4096 x 4096 is about a gigabyte.
pub const SIDE_3D: std::ops::RangeInclusive<u32> = 16..=4096;

/// Tools that can take long and only read the session: they render with the backend and
/// change neither project nor undo history. An application whose UI thread owns the session
/// can run these on a worker thread with [`Session::snapshot`] and a backend of that thread
/// (see `HttpRequest::tool_name`), so that a bake does not freeze the window. `render_3d`
/// needs the scene of the window on that thread (`SceneView::twin` in `fhs-render`).
pub const BACKGROUND_TOOLS: [&str; 4] = ["render_preview", "render_3d", "bake", "export"];

/// Description of one tool as `tools/list` reports it.
#[derive(Debug, Clone, PartialEq)]
pub struct Tool {
    pub name: &'static str,
    /// Short human-readable name.
    pub title: &'static str,
    /// What the tool does, written for an agent.
    pub description: String,
    /// JSON Schema of the arguments (an object schema with `additionalProperties: false`).
    pub input_schema: Value,
    /// The tool changes neither the project nor any file.
    pub read_only: bool,
}

impl Tool {
    /// The entry in the answer to `tools/list`.
    pub fn to_json(&self) -> Value {
        json!({
            "name": self.name,
            "title": self.title,
            "description": self.description,
            "inputSchema": self.input_schema,
            "annotations": { "title": self.title, "readOnlyHint": self.read_only },
        })
    }
}

/// Why a tool call failed. The message goes to the agent as the text of an `isError` result.
#[derive(Debug, thiserror::Error)]
pub enum ToolError {
    /// The arguments do not fit the tool.
    #[error("Invalid arguments: {0}")]
    InvalidArguments(String),
    /// The call was understood but not carried out; the message says what to do instead.
    #[error("{0}")]
    Refused(String),
    #[error("{0}")]
    Command(#[from] CommandError),
    #[error("{0}")]
    Project(#[from] ProjectError),
    #[error("{0}")]
    Backend(#[from] BackendError),
    #[error("{}: {source}", path.display())]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
}

/// An image in a tool result.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolImage {
    pub mime_type: &'static str,
    /// The file, Base64 encoded (standard alphabet, with padding).
    pub base64: String,
}

/// What a tool returns.
#[derive(Debug, Clone, PartialEq)]
pub struct ToolOutput {
    /// The answer as JSON. It is sent as compact JSON text.
    pub data: Value,
    /// Images, sent in front of the text.
    pub images: Vec<ToolImage>,
}

impl ToolOutput {
    pub fn new(data: Value) -> Self {
        Self {
            data,
            images: Vec::new(),
        }
    }

    /// The `result` of a `tools/call` answer.
    ///
    /// The JSON goes out as one text block only, without `structuredContent`: every client
    /// revision understands that, and a client that prefers structured content cannot drop
    /// the image blocks.
    pub fn to_result(&self) -> Value {
        let mut content: Vec<Value> = self
            .images
            .iter()
            .map(|image| {
                json!({ "type": "image", "data": image.base64, "mimeType": image.mime_type })
            })
            .collect();
        content.push(json!({ "type": "text", "text": self.data.to_string() }));
        json!({ "content": content, "isError": false })
    }
}

/// Checks the arguments against the tool's schema and runs the tool.
pub(crate) fn call(
    tool: &Tool,
    arguments: &Map<String, Value>,
    session: &mut Session,
    backend: &mut dyn Backend,
) -> Result<ToolOutput, ToolError> {
    // Some clients send `null` for an optional argument they leave out.
    let arguments: Map<String, Value> = arguments
        .iter()
        .filter(|(_, v)| !v.is_null())
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    validate(&tool.input_schema, &arguments).map_err(ToolError::InvalidArguments)?;
    handlers::run(tool.name, &arguments, session, backend)
}

/// Checks the top level of the arguments: unknown names, missing names, and for each
/// argument `type`, `enum`, `minimum`, `maximum` and `minItems`. What lies deeper is checked
/// when the core reads the command.
pub(crate) fn validate(schema: &Value, arguments: &Map<String, Value>) -> Result<(), String> {
    let empty = Map::new();
    let properties = schema
        .get("properties")
        .and_then(Value::as_object)
        .unwrap_or(&empty);
    for key in arguments.keys() {
        if !properties.contains_key(key) {
            let known: Vec<&str> = properties.keys().map(String::as_str).collect();
            return Err(if known.is_empty() {
                format!("unknown argument \"{key}\": this tool takes no arguments")
            } else {
                format!("unknown argument \"{key}\" (known: {})", known.join(", "))
            });
        }
    }
    let required = schema.get("required").and_then(Value::as_array);
    for name in required.into_iter().flatten().filter_map(Value::as_str) {
        if !arguments.contains_key(name) {
            return Err(format!("missing argument \"{name}\""));
        }
    }
    for (key, value) in arguments {
        check_value(key, &properties[key.as_str()], value)?;
    }
    Ok(())
}

fn check_value(key: &str, spec: &Value, value: &Value) -> Result<(), String> {
    let whole =
        |v: &Value| v.is_i64() || v.is_u64() || v.as_f64().is_some_and(|f| f.fract() == 0.0);
    let expected = match spec.get("type").and_then(Value::as_str) {
        Some("string") if !value.is_string() => Some("a string"),
        Some("boolean") if !value.is_boolean() => Some("true or false"),
        Some("number") if !value.is_number() => Some("a number"),
        Some("integer") if !whole(value) => Some("a whole number"),
        Some("array") if !value.is_array() => Some("an array"),
        Some("object") if !value.is_object() => Some("an object"),
        _ => None,
    };
    if let Some(expected) = expected {
        return Err(format!(
            "\"{key}\" must be {expected}, found {}",
            shorten(value)
        ));
    }
    if let Some(options) = spec.get("enum").and_then(Value::as_array) {
        // 2 and 2.0 are the same number to a client.
        let same = |option: &Value| {
            option == value || (option.is_number() && option.as_f64() == value.as_f64())
        };
        if !options.iter().any(same) {
            let list: Vec<String> = options.iter().map(Value::to_string).collect();
            // The views `left` and `right` of render_3d are gone: say what to take instead.
            let hint = Some(value)
                .filter(|_| key == "view")
                .and_then(Value::as_str)
                .and_then(crate::backend::ViewDirection::removed)
                .map(|hint| format!(": {hint}"))
                .unwrap_or_default();
            return Err(format!(
                "\"{key}\" must be one of {}, found {}{hint}",
                list.join(", "),
                shorten(value)
            ));
        }
    }
    if let Some(number) = value.as_f64() {
        let bound = |name: &str| spec.get(name).and_then(Value::as_f64);
        if bound("minimum").is_some_and(|min| number < min)
            || bound("maximum").is_some_and(|max| number > max)
        {
            let range = match (bound("minimum"), bound("maximum")) {
                (Some(min), Some(max)) => format!("between {min} and {max}"),
                (Some(min), None) => format!("at least {min}"),
                (_, Some(max)) => format!("at most {max}"),
                (None, None) => String::new(),
            };
            return Err(format!("\"{key}\" must be {range}, found {number}"));
        }
    }
    if let (Some(items), Some(min)) = (
        value.as_array(),
        spec.get("minItems").and_then(Value::as_u64),
    ) {
        if (items.len() as u64) < min {
            return Err(format!("\"{key}\" must have at least {min} entries"));
        }
    }
    Ok(())
}

/// A value for an error message, cut off if it is long.
fn shorten(value: &Value) -> String {
    let text = value.to_string();
    if text.chars().count() <= 60 {
        text
    } else {
        let head: String = text.chars().take(57).collect();
        format!("{head}...")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(value: Value) -> Map<String, Value> {
        value.as_object().cloned().unwrap()
    }

    #[test]
    fn validation_names_the_problem() {
        let schema = json!({
            "type": "object",
            "properties": {
                "ids": { "type": "array", "minItems": 1 },
                "size": { "type": "integer", "minimum": 16, "maximum": 8192 },
                "kind": { "type": "string", "enum": ["color", "strand"] },
                "props": { "type": "object" },
            },
            "required": ["ids"],
            "additionalProperties": false,
        });
        let check = |value: Value| validate(&schema, &args(value));
        assert_eq!(check(json!({ "ids": ["n1"], "size": 64.0 })), Ok(()));
        assert_eq!(
            check(json!({ "id": "n1" })).unwrap_err(),
            "unknown argument \"id\" (known: ids, kind, props, size)"
        );
        assert_eq!(
            check(json!({ "size": 64 })).unwrap_err(),
            "missing argument \"ids\""
        );
        assert_eq!(
            check(json!({ "ids": "n1" })).unwrap_err(),
            "\"ids\" must be an array, found \"n1\""
        );
        assert_eq!(
            check(json!({ "ids": [] })).unwrap_err(),
            "\"ids\" must have at least 1 entries"
        );
        assert_eq!(
            check(json!({ "ids": ["n1"], "size": 1.5 })).unwrap_err(),
            "\"size\" must be a whole number, found 1.5"
        );
        assert_eq!(
            check(json!({ "ids": ["n1"], "size": 9000 })).unwrap_err(),
            "\"size\" must be between 16 and 8192, found 9000"
        );
        assert_eq!(
            check(json!({ "ids": ["n1"], "kind": "mesh" })).unwrap_err(),
            "\"kind\" must be one of \"color\", \"strand\", found \"mesh\""
        );
        assert!(check(json!({ "ids": ["n1"], "props": [1, 2] })).is_err());
        assert_eq!(
            validate(&json!({ "type": "object" }), &args(json!({ "x": 1 }))).unwrap_err(),
            "unknown argument \"x\": this tool takes no arguments"
        );
    }

    #[test]
    fn long_values_are_cut_in_messages() {
        let long = Value::String("x".repeat(200));
        assert_eq!(shorten(&long).chars().count(), 60);
        assert_eq!(shorten(&json!(12)), "12");
    }
}
