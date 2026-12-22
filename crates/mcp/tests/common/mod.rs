//! Shared helpers of the integration tests.
#![allow(dead_code)]

use std::path::PathBuf;

use fhs_mcp::{Backend, McpService, MockBackend, Session};
use serde_json::{json, Value};

/// `samples/LongHair_A.fhs.json`: six cards (n1, n7, n15, n19, n25, n29), nine strands, one
/// custom spline (n22 in card n19); the next free id is n33.
pub fn sample_path() -> PathBuf {
    PathBuf::from(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../samples/LongHair_A.fhs.json"
    ))
}

/// A fresh, empty directory below `target/` for the files of one test.
pub fn tmp_dir(name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join("fhs-mcp")
        .join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("test directory below target/");
    dir
}

/// A path as text with forward slashes, which needs no escaping in JSON.
pub fn slashes(path: &std::path::Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

/// Sends one JSON-RPC request and returns the whole answer.
pub fn request(
    service: &McpService,
    session: &mut Session,
    backend: &mut dyn Backend,
    method: &str,
    params: Value,
) -> Value {
    let message = json!({ "jsonrpc": "2.0", "id": 1, "method": method, "params": params });
    let answer = service
        .handle_text(&message.to_string(), session, backend)
        .expect("a request is answered");
    serde_json::from_str(&answer).expect("the answer is JSON")
}

/// The text of the last content block of a tool result.
pub fn result_text(result: &Value) -> &str {
    result["content"]
        .as_array()
        .and_then(|blocks| blocks.last())
        .and_then(|block| block["text"].as_str())
        .expect("a tool result ends with a text block")
}

/// Service, session and mock backend for one test.
pub struct Fixture {
    pub service: McpService,
    pub session: Session,
    pub backend: MockBackend,
}

impl Fixture {
    /// The sample project, opened from its file.
    pub fn sample() -> Self {
        Self {
            service: McpService::new(),
            session: Session::open(sample_path()).expect("the sample project loads"),
            backend: MockBackend::new(),
        }
    }

    /// An empty, unsaved project.
    pub fn empty() -> Self {
        Self {
            service: McpService::new(),
            session: Session::default(),
            backend: MockBackend::new(),
        }
    }

    pub fn request(&mut self, method: &str, params: Value) -> Value {
        request(
            &self.service,
            &mut self.session,
            &mut self.backend,
            method,
            params,
        )
    }

    /// `tools/call`; returns the `result` object and fails on a protocol error.
    pub fn call_raw(&mut self, tool: &str, arguments: Value) -> Value {
        let answer = self.request(
            "tools/call",
            json!({ "name": tool, "arguments": arguments }),
        );
        assert!(
            answer.get("error").is_none(),
            "{tool}: protocol error {answer}"
        );
        answer["result"].clone()
    }

    /// Calls a tool that must succeed; returns its JSON answer.
    pub fn call(&mut self, tool: &str, arguments: Value) -> Value {
        let result = self.call_raw(tool, arguments);
        let text = result_text(&result);
        assert_eq!(result["isError"], false, "{tool} failed: {text}");
        serde_json::from_str(text).expect("tool answers are JSON")
    }

    /// Calls a tool that must fail; returns the error message.
    pub fn call_err(&mut self, tool: &str, arguments: Value) -> String {
        let result = self.call_raw(tool, arguments);
        let text = result_text(&result).to_owned();
        assert_eq!(result["isError"], true, "{tool} should have failed: {text}");
        text
    }

    pub fn project_json(&self) -> Value {
        self.session.project().to_json_value()
    }
}
