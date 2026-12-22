//! The JSON-RPC methods of the service and its behaviour on broken input.

mod common;

use std::path::Path;

use common::Fixture;
use fhs_core::Project;
use fhs_mcp::backend::{
    Backend, BackendError, BakeSummary, ExportedFile, MeshInfo, PreviewImage, PreviewRequest,
    Render3dRequest, Rendered3d, UvIsland,
};
use fhs_mcp::rpc::codes;
use fhs_mcp::{McpService, Session, LATEST_PROTOCOL_VERSION, PROTOCOL_VERSIONS};
use serde_json::{json, Value};

/// Sends raw text and parses the answer.
fn send(fixture: &mut Fixture, text: &str) -> Option<Value> {
    fixture
        .service
        .handle_text(text, &mut fixture.session, &mut fixture.backend)
        .map(|answer| {
            assert!(!answer.contains('\n'), "answers are one line");
            serde_json::from_str(&answer).expect("the answer is JSON")
        })
}

fn error_code(answer: &Value) -> i64 {
    assert_eq!(answer["jsonrpc"], "2.0");
    assert!(answer.get("result").is_none(), "{answer}");
    answer["error"]["code"].as_i64().expect("an error code")
}

#[test]
fn initialize_reports_version_capabilities_and_server_info() {
    let mut f = Fixture::empty();
    let answer = f.request(
        "initialize",
        json!({
            "protocolVersion": "2025-03-26",
            "capabilities": {},
            "clientInfo": { "name": "test", "version": "1" },
        }),
    );
    assert_eq!(answer["jsonrpc"], "2.0");
    assert_eq!(answer["id"], 1);
    let result = &answer["result"];
    assert_eq!(
        result["protocolVersion"], "2025-03-26",
        "a known version is echoed"
    );
    assert_eq!(result["capabilities"]["tools"]["listChanged"], false);
    assert_eq!(result["serverInfo"]["name"], "fasthairstrand");
    assert_eq!(result["serverInfo"]["version"], env!("CARGO_PKG_VERSION"));
    assert!(result["instructions"]
        .as_str()
        .unwrap()
        .contains("get_state"));

    // An unknown or missing version is answered with the newest one this server speaks.
    for params in [json!({ "protocolVersion": "1999-01-01" }), json!({})] {
        let answer = f.request("initialize", params);
        assert_eq!(answer["result"]["protocolVersion"], LATEST_PROTOCOL_VERSION);
    }
    assert_eq!(PROTOCOL_VERSIONS[0], LATEST_PROTOCOL_VERSION);

    let service = McpService::new().with_version("9.8.7");
    let answer = common::request(
        &service,
        &mut Session::default(),
        &mut f.backend,
        "initialize",
        json!({}),
    );
    assert_eq!(answer["result"]["serverInfo"]["version"], "9.8.7");
}

#[test]
fn ping_answers_with_an_empty_result() {
    let mut f = Fixture::empty();
    let answer = send(&mut f, r#"{"jsonrpc":"2.0","id":"abc","method":"ping"}"#).unwrap();
    assert_eq!(
        answer,
        json!({ "jsonrpc": "2.0", "id": "abc", "result": {} })
    );
}

#[test]
fn notifications_and_client_answers_get_no_answer() {
    let mut f = Fixture::empty();
    for text in [
        r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
        r#"{"jsonrpc":"2.0","method":"notifications/cancelled","params":{"requestId":7}}"#,
        // Unknown notifications are ignored as well: there is nobody to tell.
        r#"{"jsonrpc":"2.0","method":"no/such/notification"}"#,
        // A notification never runs a tool, even if it looks like a call.
        r#"{"jsonrpc":"2.0","method":"tools/call","params":{"name":"card_add"}}"#,
        // An answer to a request this server never sent.
        r#"{"jsonrpc":"2.0","id":3,"result":{}}"#,
        r#"{"jsonrpc":"2.0","id":3,"error":{"code":-1,"message":"x"}}"#,
    ] {
        assert_eq!(send(&mut f, text), None, "{text}");
    }
    assert!(f.session.project().materials[0].cards.is_empty());
}

#[test]
fn tools_list_names_every_tool_of_the_specification() {
    let mut f = Fixture::empty();
    let answer = f.request("tools/list", json!({}));
    let tools = answer["result"]["tools"].as_array().unwrap();
    let names: Vec<&str> = tools.iter().map(|t| t["name"].as_str().unwrap()).collect();
    // `MCP-3`, plus undo / redo and the general command tool.
    let expected = [
        "project_new",
        "project_open",
        "project_save",
        "get_state",
        "document_set",
        // Material IDs (`MAT-9`).
        "material_list",
        "material_add",
        "material_set",
        "material_delete",
        "material_move",
        "material_duplicate",
        "material_select",
        "card_move",
        "slot_assign",
        "card_add",
        "card_set",
        "card_delete",
        "card_mirror",
        "spline_add",
        "spline_set_points",
        "spline_delete",
        "strand_add",
        "strand_set",
        "strand_delete",
        "modifier_add",
        "modifier_set",
        "modifier_delete",
        "modifier_move",
        "preset_list",
        "preset_apply",
        "preset_save",
        "settings_copy",
        "set_visible",
        "undo",
        "redo",
        "mesh_import",
        "mesh_list",
        "mesh_shading_set",
        "hair_set",
        "mesh_uvs",
        "render_preview",
        "render_3d",
        "bake",
        "export",
        "command",
    ];
    assert_eq!(names, expected);
    for tool in tools {
        assert_eq!(tool["inputSchema"]["type"], "object", "{}", tool["name"]);
        assert!(tool["description"].as_str().unwrap().len() > 40);
        assert!(tool["annotations"]["readOnlyHint"].is_boolean());
    }
    let read_only: Vec<&str> = tools
        .iter()
        .filter(|t| t["annotations"]["readOnlyHint"] == true)
        .map(|t| t["name"].as_str().unwrap())
        .collect();
    assert_eq!(
        read_only,
        [
            "get_state",
            "material_list",
            "preset_list",
            "mesh_list",
            "mesh_uvs",
            "render_preview",
            "render_3d"
        ]
    );
}

#[test]
fn unknown_methods_are_reported() {
    let mut f = Fixture::empty();
    for method in ["resources/list", "prompts/list", "tools/run", ""] {
        let answer = f.request(method, json!({}));
        assert_eq!(error_code(&answer), codes::METHOD_NOT_FOUND, "{method}");
        assert_eq!(answer["id"], 1);
    }
}

#[test]
fn broken_messages_get_json_rpc_errors() {
    let mut f = Fixture::empty();
    let cases: [(&str, i64); 14] = [
        ("", codes::PARSE_ERROR),
        ("{", codes::PARSE_ERROR),
        ("not json at all", codes::PARSE_ERROR),
        (
            r#"{"jsonrpc":"2.0","id":1,"method":"ping""#,
            codes::PARSE_ERROR,
        ),
        ("42", codes::INVALID_REQUEST),
        ("\"ping\"", codes::INVALID_REQUEST),
        ("null", codes::INVALID_REQUEST),
        ("[]", codes::INVALID_REQUEST),
        ("{}", codes::INVALID_REQUEST),
        (r#"{"id":1,"method":"ping"}"#, codes::INVALID_REQUEST),
        (
            r#"{"jsonrpc":"1.0","id":1,"method":"ping"}"#,
            codes::INVALID_REQUEST,
        ),
        (
            r#"{"jsonrpc":"2.0","id":1,"method":7}"#,
            codes::INVALID_REQUEST,
        ),
        (
            r#"{"jsonrpc":"2.0","id":{"a":1},"method":"ping"}"#,
            codes::INVALID_REQUEST,
        ),
        (
            r#"{"jsonrpc":"2.0","id":1,"method":"ping","params":[1,2]}"#,
            codes::INVALID_PARAMS,
        ),
    ];
    for (text, code) in cases {
        let answer = send(&mut f, text).unwrap_or_else(|| panic!("no answer to {text:?}"));
        assert_eq!(error_code(&answer), code, "{text:?} → {answer}");
        assert!(answer["error"]["message"].is_string());
        assert!(answer.get("id").is_some(), "an error answer carries an id");
    }
    // The id is echoed where it could be read, otherwise it is null.
    let answer = send(&mut f, r#"{"jsonrpc":"1.0","id":"x7","method":"ping"}"#).unwrap();
    assert_eq!(answer["id"], "x7");
    assert_eq!(send(&mut f, "{").unwrap()["id"], Value::Null);
    // A byte order mark in front of a message does not matter.
    let answer = send(
        &mut f,
        "\u{feff}{\"jsonrpc\":\"2.0\",\"id\":5,\"method\":\"ping\"}",
    )
    .unwrap();
    assert_eq!(answer["result"], json!({}));
}

#[test]
fn batches_are_answered_as_batches() {
    let mut f = Fixture::empty();
    let answer = send(
        &mut f,
        r#"[{"jsonrpc":"2.0","id":1,"method":"ping"},
            {"jsonrpc":"2.0","method":"notifications/initialized"},
            {"jsonrpc":"2.0","id":2,"method":"nope"},
            17]"#,
    )
    .unwrap();
    let answers = answer.as_array().unwrap();
    assert_eq!(answers.len(), 3);
    assert_eq!(answers[0]["result"], json!({}));
    assert_eq!(error_code(&answers[1]), codes::METHOD_NOT_FOUND);
    assert_eq!(error_code(&answers[2]), codes::INVALID_REQUEST);
    // A batch of notifications only needs no answer at all.
    assert_eq!(
        send(
            &mut f,
            r#"[{"jsonrpc":"2.0","method":"notifications/initialized"}]"#
        ),
        None
    );
}

#[test]
fn tools_call_separates_protocol_errors_from_tool_errors() {
    let mut f = Fixture::sample();
    // Protocol errors: the call itself is malformed.
    for params in [
        json!({}),
        json!({ "name": 5 }),
        json!({ "name": "no_such_tool" }),
        json!({ "name": "card_add", "arguments": [1] }),
        json!({ "name": "card_add", "arguments": "x" }),
    ] {
        let answer = f.request("tools/call", params.clone());
        assert_eq!(error_code(&answer), codes::INVALID_PARAMS, "{params}");
    }
    let answer = f.request("tools/call", json!({ "name": "no_such_tool" }));
    assert_eq!(answer["error"]["message"], "Unknown tool: no_such_tool");

    // Tool errors: a normal result with isError and a message the agent can act on.
    let message = f.call_err(
        "card_set",
        json!({ "ids": ["n999"], "props": { "w": 0.5 } }),
    );
    assert_eq!(message, "card \"n999\" does not exist");
    let message = f.call_err("card_set", json!({ "ids": ["n1"] }));
    assert_eq!(message, "Invalid arguments: missing argument \"props\"");
    let message = f.call_err("card_set", json!({ "id": "n1", "props": {} }));
    assert!(
        message.contains("unknown argument \"id\" (known: ids, props)"),
        "{message}"
    );

    // Missing or null arguments mean "no arguments".
    assert!(f.call("undo", Value::Null)["steps"].is_number());
    let answer = f.request("tools/call", json!({ "name": "redo" }));
    assert_eq!(answer["result"]["isError"], false);
    // A null for an optional argument is the same as leaving it out.
    let state = f.call("get_state", json!({ "format": null }));
    assert!(state["outline"].is_object());
}

/// A backend whose renderer crashes.
struct PanickingBackend;

impl Backend for PanickingBackend {
    fn render_preview(
        &mut self,
        _project: &Project,
        _request: &PreviewRequest,
    ) -> Result<PreviewImage, BackendError> {
        panic!("shader compiler exploded")
    }
    fn bake(
        &mut self,
        _project: &Project,
        _materials: &[usize],
    ) -> Result<Vec<BakeSummary>, BackendError> {
        panic!("bake exploded")
    }
    fn export(
        &mut self,
        _project: &Project,
        _project_name: &str,
        _materials: &[usize],
    ) -> Result<Vec<ExportedFile>, BackendError> {
        unreachable!()
    }
    fn import_mesh(&mut self, _path: &Path) -> Result<Vec<MeshInfo>, BackendError> {
        unreachable!()
    }
    fn meshes(&mut self) -> Result<Vec<MeshInfo>, BackendError> {
        unreachable!()
    }
    fn uv_islands(&mut self, _mesh: &str) -> Result<Vec<UvIsland>, BackendError> {
        unreachable!()
    }
    fn render_3d(
        &mut self,
        _project: &Project,
        _project_file: Option<&Path>,
        _request: &Render3dRequest,
    ) -> Result<Rendered3d, BackendError> {
        panic!("viewport exploded")
    }
}

#[test]
fn a_panic_inside_a_tool_becomes_an_internal_error() {
    let f = Fixture::sample();
    let (service, mut session) = (f.service, f.session);
    let before = session.project().clone();
    let mut backend = PanickingBackend;
    let answer = common::request(
        &service,
        &mut session,
        &mut backend,
        "tools/call",
        json!({ "name": "render_preview", "arguments": {} }),
    );
    assert_eq!(error_code(&answer), codes::INTERNAL_ERROR);
    let message = answer["error"]["message"].as_str().unwrap();
    assert!(message.contains("render_preview") && message.contains("shader compiler exploded"));
    assert_eq!(*session.project(), before);

    // The service keeps working afterwards.
    let answer = common::request(
        &service,
        &mut session,
        &mut backend,
        "tools/call",
        json!({ "name": "strand_set", "arguments": { "ids": ["n2"], "props": { "count": 12 } } }),
    );
    assert_eq!(answer["result"]["isError"], false);
    assert_eq!(session.project().strand("n2").unwrap().count, 12);
}
