//! A whole agent session over the stdio transport, in memory.

mod common;

use std::io::Cursor;

use common::{result_text, sample_path, slashes, tmp_dir};
use fhs_core::Project;
use fhs_mcp::{stdio, McpService, MockBackend, Session};
use serde_json::{json, Value};

/// Builds the input of a session line by line and remembers which lines expect an answer.
#[derive(Default)]
struct Script {
    input: String,
    next_id: u64,
}

impl Script {
    fn request(&mut self, method: &str, params: Value) -> u64 {
        self.next_id += 1;
        let message =
            json!({ "jsonrpc": "2.0", "id": self.next_id, "method": method, "params": params });
        self.raw(&message.to_string());
        self.next_id
    }

    fn call(&mut self, tool: &str, arguments: Value) -> u64 {
        self.request(
            "tools/call",
            json!({ "name": tool, "arguments": arguments }),
        )
    }

    fn raw(&mut self, line: &str) {
        self.input.push_str(line);
        self.input.push('\n');
    }
}

/// Runs the script and returns the answers in order.
fn run(script: &Script, session: &mut Session, backend: &mut MockBackend) -> Vec<Value> {
    let mut output = Vec::new();
    stdio::serve(
        &McpService::new(),
        session,
        backend,
        Cursor::new(script.input.as_bytes()),
        &mut output,
    )
    .expect("in-memory streams do not fail");
    let text = String::from_utf8(output).expect("answers are UTF-8");
    assert!(text.is_empty() || text.ends_with('\n'));
    text.lines()
        .map(|line| serde_json::from_str(line).expect("one JSON message per line"))
        .collect()
}

fn answer_to(answers: &[Value], id: u64) -> &Value {
    answers
        .iter()
        .find(|a| a["id"] == id)
        .unwrap_or_else(|| panic!("no answer with id {id}"))
}

/// The JSON a successful tool call answered with.
fn tool_json(answers: &[Value], id: u64) -> Value {
    let result = &answer_to(answers, id)["result"];
    assert_eq!(result["isError"], false, "{}", result_text(result));
    serde_json::from_str(result_text(result)).expect("tool answers are JSON")
}

#[test]
fn an_agent_edits_and_saves_a_project_over_stdio() {
    let dir = tmp_dir("stdio_flow");
    let saved = dir.join("LongHair_B.fhs.json");

    let mut s = Script::default();
    let init = s.request(
        "initialize",
        json!({
            "protocolVersion": "2025-06-18",
            "capabilities": {},
            "clientInfo": { "name": "test-agent", "version": "0.1" },
        }),
    );
    s.raw(r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#);
    let ping = s.request("ping", json!({}));
    let list = s.request("tools/list", json!({}));
    let open = s.call("project_open", json!({ "path": slashes(&sample_path()) }));
    let outline = s.call("get_state", json!({}));
    // A new card with a second strand and a modifier on it. Ids are deterministic: the
    // sample ends at n32, so the card is n33, its first strand n34, and so on.
    let card = s.call(
        "card_add",
        json!({ "name": "Card_Agent", "frame": { "cx": 1.5, "cy": 0.5, "w": 0.2, "h": 0.6 } }),
    );
    let strand = s.call(
        "strand_add",
        json!({ "parent": { "kind": "card", "id": "n33" }, "name": "Agent strand", "props": { "count": 80 } }),
    );
    let modifier = s.call(
        "modifier_add",
        json!({ "strands": ["n35"], "kind": "wave", "props": { "freq": 4 } }),
    );
    // Change values, look at the result, then take the last change back.
    let set_strand = s.call(
        "strand_set",
        json!({ "ids": ["n35"], "props": { "count": 150, "colTip": "#c0a070" } }),
    );
    let set_modifier = s.call(
        "modifier_set",
        json!({ "ids": ["n36"], "props": { "amp": 0.25 } }),
    );
    let preview = s.call("render_preview", json!({ "channel": "albedo", "size": 64 }));
    let undo = s.call("undo", json!({}));
    let wrong = s.call(
        "strand_set",
        json!({ "ids": ["n999"], "props": { "count": 1 } }),
    );
    let save = s.call("project_save", json!({ "path": slashes(&saved) }));
    let state = s.call("get_state", json!({ "format": "full" }));

    let mut session = Session::default();
    let mut backend = MockBackend::new();
    let answers = run(&s, &mut session, &mut backend);
    assert_eq!(
        answers.len() as u64,
        s.next_id,
        "one answer per request, none for the notification"
    );
    for (i, answer) in answers.iter().enumerate() {
        assert_eq!(
            answer["id"],
            i as u64 + 1,
            "answers come in the order of the requests"
        );
        assert_eq!(answer["jsonrpc"], "2.0");
    }

    assert_eq!(
        answer_to(&answers, init)["result"]["protocolVersion"],
        "2025-06-18"
    );
    assert_eq!(answer_to(&answers, ping)["result"], json!({}));
    assert_eq!(
        answer_to(&answers, list)["result"]["tools"]
            .as_array()
            .unwrap()
            .len(),
        45
    );
    assert_eq!(tool_json(&answers, open)["cards"], 6);
    assert_eq!(
        tool_json(&answers, outline)["outline"]["materials"][0]["cards"]
            .as_array()
            .unwrap()
            .len(),
        6
    );

    let created = tool_json(&answers, card);
    assert_eq!(created["created"][0]["id"], "n33");
    assert_eq!(created["created"][0]["strands"], json!(["n34"]));
    assert_eq!(tool_json(&answers, strand)["created"][0]["id"], "n35");
    assert_eq!(
        tool_json(&answers, modifier)["created"][0],
        json!({ "kind": "modifier", "id": "n36", "type": "wave", "strand": "n35", "index": 0 })
    );
    assert_eq!(tool_json(&answers, set_strand)["changed"], true);
    assert_eq!(tool_json(&answers, set_modifier)["changed"], true);
    let preview = &answer_to(&answers, preview)["result"];
    assert_eq!(preview["content"][0]["type"], "image");
    assert_eq!(tool_json(&answers, undo)["steps"], 1);
    let wrong = &answer_to(&answers, wrong)["result"];
    assert_eq!(wrong["isError"], true);
    assert_eq!(result_text(wrong), "strand \"n999\" does not exist");
    assert_eq!(tool_json(&answers, save)["modified"], false);

    // The saved file holds the work: the card with both strands, the changed strand values,
    // and the modifier with its amplitude from before the undone change.
    let project = Project::load(&saved).expect("the saved project loads");
    assert_eq!(project.materials[0].cards.len(), 7);
    let card = project.card("n33").unwrap();
    assert_eq!(card.name, "Card_Agent");
    assert_eq!((card.cx, card.w, card.h), (1.5, 0.2, 0.6));
    assert_eq!(card.strands.len(), 2);
    let strand = project.strand("n35").unwrap();
    assert_eq!(strand.name, "Agent strand");
    assert_eq!((strand.count, strand.col_tip.as_str()), (150, "#c0a070"));
    let wave = project.modifier("n36").unwrap();
    assert_eq!(wave.kind.tag(), "wave");
    assert_eq!(wave.kind.get("freq"), Some(4.0));
    assert_eq!(
        wave.kind.get("amp"),
        Some(0.03),
        "the change to 0.25 was undone"
    );
    // What get_state reported last is what was saved.
    assert_eq!(
        tool_json(&answers, state)["project"],
        project.to_json_value()
    );

    assert_eq!(session.path.as_deref(), Some(saved.as_path()));
    assert!(!session.editor.is_modified());
    assert!(
        session.editor.can_redo(),
        "the undone step can still be redone"
    );
    // `get_state` asks for the meshes (to say which card lies on which mesh); nothing else.
    let work = backend
        .calls
        .iter()
        .filter(|call| !matches!(call, fhs_mcp::BackendCall::Meshes))
        .count();
    assert_eq!(work, 1, "only the preview needed the renderer");
}

#[test]
fn broken_lines_do_not_end_the_session() {
    let mut s = Script::default();
    s.raw("");
    s.raw("   ");
    s.raw("this is not json");
    let first = s.request("ping", json!({}));
    s.raw(r#"{"jsonrpc":"2.0","id":"x","method":"does/not/exist"}"#);
    s.raw(r#"[{"jsonrpc":"2.0","id":"b1","method":"ping"},{"jsonrpc":"2.0","method":"notifications/initialized"}]"#);
    s.raw("{\"jsonrpc\":\"2.0\",\"id\":77,\"method\":\"ping\"}\r");
    let mut input = s.input.into_bytes();
    // Bytes that are not UTF-8, and a last message without a line ending.
    input.extend_from_slice(b"\xff\xfe{\"jsonrpc\"\n");
    input.extend_from_slice(br#"{"jsonrpc":"2.0","id":99,"method":"ping"}"#);

    let mut output = Vec::new();
    stdio::serve(
        &McpService::new(),
        &mut Session::default(),
        &mut MockBackend::new(),
        &input[..],
        &mut output,
    )
    .unwrap();
    let answers: Vec<Value> = String::from_utf8(output)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert_eq!(answers.len(), 7);
    assert_eq!(answers[0]["error"]["code"], -32700);
    assert_eq!(answers[0]["id"], Value::Null);
    assert_eq!(
        answers[1],
        json!({ "jsonrpc": "2.0", "id": first, "result": {} })
    );
    assert_eq!(answers[2]["error"]["code"], -32601);
    assert_eq!(answers[2]["id"], "x");
    assert_eq!(
        answers[3],
        json!([{ "jsonrpc": "2.0", "id": "b1", "result": {} }])
    );
    assert_eq!(answers[4]["id"], 77, "Windows line endings are fine");
    assert_eq!(answers[5]["error"]["code"], -32700);
    assert!(answers[5]["error"]["message"]
        .as_str()
        .unwrap()
        .contains("UTF-8"));
    assert_eq!(answers[6]["id"], 99);
}

/// A writer that fails, like a pipe whose reader has gone away.
struct ClosedPipe;

impl std::io::Write for ClosedPipe {
    fn write(&mut self, _buf: &[u8]) -> std::io::Result<usize> {
        Err(std::io::ErrorKind::BrokenPipe.into())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[test]
fn a_closed_output_ends_the_loop_with_an_error() {
    let input = b"{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"ping\"}\n";
    let result = stdio::serve(
        &McpService::new(),
        &mut Session::default(),
        &mut MockBackend::new(),
        &input[..],
        ClosedPipe,
    );
    assert_eq!(result.unwrap_err().kind(), std::io::ErrorKind::BrokenPipe);
}
