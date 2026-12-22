//! The MCP service: takes a JSON-RPC 2.0 message and a session, returns the answer.
//!
//! The service knows nothing about how messages travel; [`crate::stdio`] and [`crate::http`]
//! feed it. It keeps no state between messages: everything lives in the [`Session`] the
//! caller passes in, so the GUI can lend its own project for the duration of one request.
//!
//! Supported methods: `initialize`, `ping`, `tools/list`, `tools/call` and every
//! notification (`notifications/initialized`, `notifications/cancelled`, …; they get no
//! answer). Anything else is answered with a JSON-RPC error. No input makes the service
//! panic; a panic inside a tool is caught and reported as an internal error.
//!
//! Errors come in two kinds, as the MCP specification asks:
//!
//! - **Protocol errors** are JSON-RPC error objects: malformed JSON (`-32700`), not a
//!   request (`-32600`), unknown method (`-32601`), unusable `params` or an unknown tool
//!   name (`-32602`), a tool that panicked (`-32603`).
//! - **Tool errors** are normal results with `isError: true` and the message as text: wrong
//!   or missing tool arguments, an id that does not exist, a file that cannot be read, a
//!   backend that failed. The agent reads the message and can correct itself.

use std::panic::{catch_unwind, AssertUnwindSafe};

use serde_json::{json, Map, Value};

use crate::backend::Backend;
use crate::session::Session;
use crate::tools::{self, Tool, ToolError, ToolOutput};

/// MCP protocol revisions this server speaks, newest first. `initialize` answers with the
/// client's revision if it is in this list, otherwise with the newest one.
pub const PROTOCOL_VERSIONS: [&str; 3] = ["2025-06-18", "2025-03-26", "2024-11-05"];

/// The revision the server prefers.
pub const LATEST_PROTOCOL_VERSION: &str = PROTOCOL_VERSIONS[0];

/// Name the server reports in `initialize`.
pub const SERVER_NAME: &str = "fasthairstrand";

/// JSON-RPC 2.0 error codes.
pub mod codes {
    pub const PARSE_ERROR: i64 = -32700;
    pub const INVALID_REQUEST: i64 = -32600;
    pub const METHOD_NOT_FOUND: i64 = -32601;
    pub const INVALID_PARAMS: i64 = -32602;
    pub const INTERNAL_ERROR: i64 = -32603;
}

const INSTRUCTIONS: &str = "FastHairStrand generates textures for hair cards. A project is one \
texture document with cards (rectangles in UV space, one per hair card UV island). A card holds \
strands; a strand generates many hair splines and carries a stack of modifiers (clump, wave, \
frizz, flyaway, cut, taper, bend) and its colours. A card can also hold custom splines \
(Bezier curves) with strands that follow the curve.\n\
Units: the short side of the document is 1, the long side is the ratio; y points down; angles \
are degrees, clockwise. Strand placement is relative to its card (pos and spread in card \
widths, offV and length in card lengths). Thickness is in per mille of the short side.\n\
Every entry has an id like \"n12\". Start with get_state (format \"outline\") to see the ids, \
change things with the *_add / *_set / *_delete tools, look at the result with render_preview, \
and store it with project_save. Every changing tool call is one undo step (undo / redo). \
Tools answer with JSON text; new entries are listed under \"created\".";

/// The MCP service. Cheap to create; holds only the tool descriptions.
#[derive(Debug, Clone)]
pub struct McpService {
    tools: Vec<Tool>,
    version: String,
}

impl Default for McpService {
    fn default() -> Self {
        Self::new()
    }
}

impl McpService {
    pub fn new() -> Self {
        Self {
            tools: tools::all_tools(),
            version: env!("CARGO_PKG_VERSION").to_owned(),
        }
    }

    /// Sets the version reported in `initialize` (the application's own version).
    pub fn with_version(mut self, version: impl Into<String>) -> Self {
        self.version = version.into();
        self
    }

    /// The tools in the order of `tools/list`.
    pub fn tools(&self) -> &[Tool] {
        &self.tools
    }

    pub fn tool(&self, name: &str) -> Option<&Tool> {
        self.tools.iter().find(|t| t.name == name)
    }

    /// Handles one message given as text (one line of the stdio transport, one HTTP body).
    /// Returns the answer as compact JSON without line breaks, or `None` if the message
    /// needs no answer (a notification).
    pub fn handle_text(
        &self,
        text: &str,
        session: &mut Session,
        backend: &mut dyn Backend,
    ) -> Option<String> {
        // A UTF-8 byte order mark in front of the first message is harmless.
        let text = text.strip_prefix('\u{feff}').unwrap_or(text);
        let response = match serde_json::from_str::<Value>(text) {
            Ok(message) => self.handle_value(&message, session, backend)?,
            Err(e) => error_response(
                Value::Null,
                codes::PARSE_ERROR,
                &format!("Parse error: {e}"),
            ),
        };
        Some(response.to_string())
    }

    /// Handles one parsed message: a request, a notification or a batch of them.
    pub fn handle_value(
        &self,
        message: &Value,
        session: &mut Session,
        backend: &mut dyn Backend,
    ) -> Option<Value> {
        match message {
            Value::Array(batch) if batch.is_empty() => Some(error_response(
                Value::Null,
                codes::INVALID_REQUEST,
                "Invalid request: the batch is empty",
            )),
            // Batches were part of MCP up to revision 2025-03-26; answering them costs nothing.
            Value::Array(batch) => {
                let answers: Vec<Value> = batch
                    .iter()
                    .filter_map(|m| self.handle_single(m, session, backend))
                    .collect();
                (!answers.is_empty()).then_some(Value::Array(answers))
            }
            single => self.handle_single(single, session, backend),
        }
    }

    fn handle_single(
        &self,
        message: &Value,
        session: &mut Session,
        backend: &mut dyn Backend,
    ) -> Option<Value> {
        let invalid = |id: Value, why: &str| {
            Some(error_response(
                id,
                codes::INVALID_REQUEST,
                &format!("Invalid request: {why}"),
            ))
        };
        let Value::Object(object) = message else {
            return invalid(Value::Null, "a message must be a JSON object");
        };
        // The id is echoed even in error answers, if it is usable.
        let id = match object.get("id") {
            None => None,
            Some(id @ (Value::String(_) | Value::Number(_))) => Some(id.clone()),
            Some(_) => return invalid(Value::Null, "\"id\" must be a string or a number"),
        };
        let answer_id = || id.clone().unwrap_or(Value::Null);
        if object.get("jsonrpc").and_then(Value::as_str) != Some("2.0") {
            return invalid(answer_id(), "\"jsonrpc\" must be \"2.0\"");
        }
        let method = match object.get("method") {
            Some(Value::String(method)) => method.as_str(),
            // An answer to a request. This server sends no requests, so there is nothing to
            // match it with.
            None if object.contains_key("result") || object.contains_key("error") => return None,
            _ => return invalid(answer_id(), "\"method\" must be a string"),
        };
        let Some(id) = id else {
            // A notification: never answered, whatever it is.
            log::debug!("mcp notification {method}");
            return None;
        };
        let empty = Map::new();
        let params = match object.get("params") {
            None | Some(Value::Null) => &empty,
            Some(Value::Object(params)) => params,
            Some(_) => {
                return Some(error_response(
                    id,
                    codes::INVALID_PARAMS,
                    "Invalid params: \"params\" must be an object",
                ))
            }
        };
        log::debug!("mcp request {method}");
        Some(match self.dispatch(method, params, session, backend) {
            Ok(result) => json!({ "jsonrpc": "2.0", "id": id, "result": result }),
            Err((code, message)) => error_response(id, code, &message),
        })
    }

    fn dispatch(
        &self,
        method: &str,
        params: &Map<String, Value>,
        session: &mut Session,
        backend: &mut dyn Backend,
    ) -> Result<Value, (i64, String)> {
        match method {
            "initialize" => Ok(self.initialize(params)),
            "ping" => Ok(json!({})),
            "tools/list" => Ok(json!({
                "tools": self.tools.iter().map(Tool::to_json).collect::<Vec<_>>(),
            })),
            "tools/call" => self.tools_call(params, session, backend),
            other => Err((
                codes::METHOD_NOT_FOUND,
                format!("Method not found: {other}"),
            )),
        }
    }

    fn initialize(&self, params: &Map<String, Value>) -> Value {
        let requested = params.get("protocolVersion").and_then(Value::as_str);
        let version = PROTOCOL_VERSIONS
            .into_iter()
            .find(|v| Some(*v) == requested)
            .unwrap_or(LATEST_PROTOCOL_VERSION);
        json!({
            "protocolVersion": version,
            "capabilities": { "tools": { "listChanged": false } },
            "serverInfo": {
                "name": SERVER_NAME,
                "title": "FastHairStrand",
                "version": self.version,
            },
            "instructions": INSTRUCTIONS,
        })
    }

    fn tools_call(
        &self,
        params: &Map<String, Value>,
        session: &mut Session,
        backend: &mut dyn Backend,
    ) -> Result<Value, (i64, String)> {
        let invalid = |message: String| (codes::INVALID_PARAMS, message);
        let name = params
            .get("name")
            .and_then(Value::as_str)
            .ok_or_else(|| invalid("Invalid params: \"name\" must be the name of a tool".into()))?;
        let empty = Map::new();
        let arguments = match params.get("arguments") {
            None | Some(Value::Null) => &empty,
            Some(Value::Object(arguments)) => arguments,
            Some(_) => {
                return Err(invalid(
                    "Invalid params: \"arguments\" must be an object".into(),
                ))
            }
        };
        if self.tool(name).is_none() {
            return Err(invalid(format!("Unknown tool: {name}")));
        }
        Ok(
            match self.call_tool_guarded(name, arguments, session, backend)? {
                Ok(output) => output.to_result(),
                Err(error) => json!({
                    "content": [{ "type": "text", "text": error.to_string() }],
                    "isError": true,
                }),
            },
        )
    }

    /// Runs a tool directly, without JSON-RPC around it. This is what `tools/call` does;
    /// the application and the tests may use it as well.
    pub fn call_tool(
        &self,
        name: &str,
        arguments: &Map<String, Value>,
        session: &mut Session,
        backend: &mut dyn Backend,
    ) -> Result<ToolOutput, ToolError> {
        let tool = self
            .tool(name)
            .ok_or_else(|| ToolError::InvalidArguments(format!("Unknown tool: {name}")))?;
        tools::call(tool, arguments, session, backend)
    }

    /// Like [`McpService::call_tool`], but a panic becomes an internal error and the project
    /// is put back to what it was before the call.
    fn call_tool_guarded(
        &self,
        name: &str,
        arguments: &Map<String, Value>,
        session: &mut Session,
        backend: &mut dyn Backend,
    ) -> Result<Result<ToolOutput, ToolError>, (i64, String)> {
        let before = session.editor.project().clone();
        // The session is only used again after it has been repaired below, and a backend
        // that panicked is the backend's own business: nothing here relies on invariants
        // that a panic could have broken.
        let outcome = catch_unwind(AssertUnwindSafe(|| {
            self.call_tool(name, arguments, session, backend)
        }));
        outcome.map_err(|panic| {
            let what = panic
                .downcast_ref::<&str>()
                .map(|s| (*s).to_owned())
                .or_else(|| panic.downcast_ref::<String>().cloned())
                .unwrap_or_else(|| "unknown panic".to_owned());
            log::error!("mcp tool {name} panicked: {what}");
            session.editor.cancel_gesture();
            if *session.editor.project() != before {
                session.editor.edit(|project| *project = before);
            }
            (
                codes::INTERNAL_ERROR,
                format!("Internal error in tool {name}: {what}. The project was not changed."),
            )
        })
    }
}

/// A JSON-RPC error answer. `id` is `Value::Null` if the request's id could not be read.
pub fn error_response(id: Value, code: i64, message: &str) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "error": { "code": code, "message": message },
    })
}
