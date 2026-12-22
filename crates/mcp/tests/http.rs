//! The HTTP transport with real local connections on a free port.

mod common;

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use common::{result_text, Fixture};
use fhs_mcp::{HttpOptions, HttpServer};
use serde_json::{json, Value};

/// Sends raw bytes and returns status code, head and body of the answer.
fn exchange(addr: SocketAddr, request: &[u8]) -> (u16, String, String) {
    let mut stream = TcpStream::connect(addr).expect("the server accepts local connections");
    stream
        .set_read_timeout(Some(Duration::from_secs(20)))
        .unwrap();
    stream.write_all(request).unwrap();
    let mut answer = String::new();
    // The server closes the connection after its answer.
    stream.read_to_string(&mut answer).unwrap();
    let (head, body) = answer
        .split_once("\r\n\r\n")
        .expect("an HTTP answer has a head");
    let status = head
        .split_whitespace()
        .nth(1)
        .and_then(|code| code.parse().ok())
        .expect("a status code");
    (status, head.to_owned(), body.to_owned())
}

fn post_bytes(path: &str, extra_headers: &str, body: &str) -> Vec<u8> {
    format!(
        "POST {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Type: application/json\r\n\
         Accept: application/json, text/event-stream\r\n{extra_headers}Content-Length: {}\r\n\r\n{body}",
        body.len()
    )
    .into_bytes()
}

/// A server with the session on this thread, like the GUI has it.
struct Gui {
    fixture: Fixture,
    server: HttpServer,
    wakes: Arc<AtomicUsize>,
}

impl Gui {
    fn start() -> Self {
        let wakes = Arc::new(AtomicUsize::new(0));
        let options = HttpOptions {
            wake: Some(Arc::new({
                let wakes = Arc::clone(&wakes);
                move || {
                    wakes.fetch_add(1, Ordering::SeqCst);
                }
            })),
            ..HttpOptions::default()
        };
        Self {
            fixture: Fixture::sample(),
            server: HttpServer::bind_with(0, options).expect("a free local port"),
            wakes,
        }
    }

    /// Sends a request from a client thread while this thread plays the GUI frame loop.
    fn round_trip(&mut self, request: Vec<u8>) -> (u16, String, String) {
        let addr = self.server.local_addr();
        let client = thread::spawn(move || exchange(addr, &request));
        while !client.is_finished() {
            let f = &mut self.fixture;
            self.server
                .serve_pending(&f.service, &mut f.session, &mut f.backend);
            thread::sleep(Duration::from_millis(2));
        }
        client.join().expect("the client thread finished")
    }

    fn rpc(&mut self, method: &str, params: Value) -> Value {
        let message = json!({ "jsonrpc": "2.0", "id": 1, "method": method, "params": params });
        let (status, head, body) = self.round_trip(post_bytes("/mcp", "", &message.to_string()));
        assert_eq!(status, 200, "{head}\n{body}");
        assert!(
            head.to_ascii_lowercase()
                .contains("content-type: application/json"),
            "{head}"
        );
        serde_json::from_str(&body).expect("the body is JSON")
    }
}

#[test]
fn requests_are_answered_on_the_gui_thread() {
    let mut gui = Gui::start();
    assert!(gui.server.local_addr().ip().is_loopback());
    assert_ne!(gui.server.port(), 0);
    assert_eq!(
        gui.server.url(),
        format!("http://127.0.0.1:{}/mcp", gui.server.port())
    );

    let answer = gui.rpc("initialize", json!({ "protocolVersion": "2025-06-18" }));
    assert_eq!(answer["result"]["serverInfo"]["name"], "fasthairstrand");
    assert_eq!(
        gui.rpc("tools/list", json!({}))["result"]["tools"]
            .as_array()
            .unwrap()
            .len(),
        45
    );

    // A change made over HTTP lands in the session of this thread; the revision tells the
    // GUI that it has to redraw.
    let revision = gui.fixture.session.editor.revision();
    let answer = gui.rpc(
        "tools/call",
        json!({ "name": "strand_set", "arguments": { "ids": ["n2"], "props": { "count": 321 } } }),
    );
    assert_eq!(answer["result"]["isError"], false);
    assert_eq!(
        gui.fixture.session.project().strand("n2").unwrap().count,
        321
    );
    assert!(gui.fixture.session.editor.revision() > revision);
    assert!(gui.fixture.session.editor.can_undo());

    let answer = gui.rpc(
        "tools/call",
        json!({ "name": "render_preview", "arguments": { "size": 64 } }),
    );
    assert_eq!(answer["result"]["content"][0]["type"], "image");
    assert_eq!(gui.fixture.backend.calls.len(), 1);

    // Tool errors and protocol errors travel as normal answers.
    let answer = gui.rpc(
        "tools/call",
        json!({ "name": "card_delete", "arguments": { "ids": ["n404"] } }),
    );
    assert_eq!(
        result_text(&answer["result"]),
        "card \"n404\" does not exist"
    );
    assert_eq!(
        gui.rpc("no/such/method", json!({}))["error"]["code"],
        -32601
    );

    // Every request woke the GUI once.
    assert_eq!(gui.wakes.load(Ordering::SeqCst), 6);
}

#[test]
fn notifications_and_odd_bodies() {
    let mut gui = Gui::start();
    // A notification is accepted without a body.
    let (status, _, body) = gui.round_trip(post_bytes(
        "/mcp",
        "",
        r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
    ));
    assert_eq!((status, body.as_str()), (202, ""));

    // The root path works as well; a body that is not JSON gets a JSON-RPC error.
    let (status, _, body) = gui.round_trip(post_bytes("/", "", "this is not json"));
    assert_eq!(status, 200);
    let answer: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(answer["error"]["code"], -32700);

    // A chunked body, as some HTTP clients send it.
    let message = r#"{"jsonrpc":"2.0","id":9,"method":"ping"}"#;
    let (first, second) = message.split_at(10);
    let request = format!(
        "POST /mcp HTTP/1.1\r\nHost: localhost:{}\r\nTransfer-Encoding: chunked\r\n\r\n{:x}\r\n{first}\r\n{:x}\r\n{second}\r\n0\r\n\r\n",
        gui.server.port(),
        first.len(),
        second.len()
    );
    let (status, _, body) = gui.round_trip(request.into_bytes());
    assert_eq!(status, 200);
    assert_eq!(serde_json::from_str::<Value>(&body).unwrap()["id"], 9);

    // curl asks before it sends a large body.
    let (status, head, body) =
        gui.round_trip(post_bytes("/mcp", "Expect: 100-continue\r\n", message));
    assert_eq!(status, 100, "the go-ahead comes first: {head}");
    assert!(
        body.contains("200 OK") && body.contains("\"result\":{}"),
        "{body}"
    );

    // A query string does not matter.
    let (status, _, _) = gui.round_trip(post_bytes("/mcp?session=1", "", message));
    assert_eq!(status, 200);
}

#[test]
fn only_local_json_rpc_posts_are_served() {
    let gui = Gui::start();
    let addr = gui.server.local_addr();
    let message = r#"{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"card_delete","arguments":{"ids":["n1"]}}}"#;

    // These are refused by the network thread; the GUI thread never sees them.
    let (status, head, _) = exchange(addr, b"GET /mcp HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n");
    assert_eq!(status, 405);
    assert!(head.contains("Allow: POST"), "{head}");
    let (status, _, _) = exchange(addr, b"DELETE /mcp HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n");
    assert_eq!(status, 405);
    let (status, _, _) = exchange(addr, &post_bytes("/other", "", message));
    assert_eq!(status, 404);
    // A page in the user's browser must not reach the server.
    let (status, _, body) = exchange(
        addr,
        &post_bytes("/mcp", "Origin: https://evil.example\r\n", message),
    );
    assert_eq!(status, 403, "{body}");
    let (status, _, _) = exchange(addr, &post_bytes("/mcp", "Origin: null\r\n", message));
    assert_eq!(status, 403);
    // DNS rebinding: the browser thinks it talks to another host.
    let rebound = format!(
        "POST /mcp HTTP/1.1\r\nHost: evil.example:{}\r\nContent-Length: {}\r\n\r\n{message}",
        addr.port(),
        message.len()
    );
    let (status, _, _) = exchange(addr, rebound.as_bytes());
    assert_eq!(status, 403);
    // Malformed requests.
    let (status, _, _) = exchange(addr, b"POST /mcp HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n");
    assert_eq!(status, 411);
    let (status, _, _) = exchange(addr, b"nonsense\r\n\r\n");
    assert_eq!(status, 400);
    let (status, _, _) = exchange(addr, b"POST /mcp HTTP/2\r\n\r\n");
    assert_eq!(status, 505);
    let (status, _, _) = exchange(
        addr,
        b"POST /mcp HTTP/1.1\r\nContent-Length: 99999999999\r\n\r\n",
    );
    assert_eq!(status, 413);

    assert!(
        gui.server.try_recv().is_none(),
        "nothing reached the application"
    );
    assert_eq!(gui.wakes.load(Ordering::SeqCst), 0);
    assert_eq!(gui.fixture.session.project().materials[0].cards.len(), 6);

    // A local page (a tool served from localhost) is allowed through.
    let mut gui = gui;
    let (status, _, _) = gui.round_trip(post_bytes(
        "/mcp",
        "Origin: http://localhost:5173\r\n",
        r#"{"jsonrpc":"2.0","id":1,"method":"ping"}"#,
    ));
    assert_eq!(status, 200);
}

#[test]
fn slow_and_missing_answers_end_the_request() {
    let options = HttpOptions {
        reply_timeout: Duration::from_millis(150),
        ..HttpOptions::default()
    };
    let server = HttpServer::bind_with(0, options).unwrap();
    let addr = server.local_addr();
    let ping = post_bytes("/mcp", "", r#"{"jsonrpc":"2.0","id":1,"method":"ping"}"#);

    // The application does not answer in time.
    let (status, _, _) = exchange(addr, &ping);
    assert_eq!(status, 504);
    // An answer that comes too late goes nowhere and does no harm.
    let late = server.try_recv().expect("the request was queued");
    assert!(late.message().contains("ping"));
    late.respond(Some("{}".to_owned()));

    // The application drops the request without answering.
    let client = thread::spawn(move || exchange(addr, &ping));
    drop(
        server
            .recv_timeout(Duration::from_secs(10))
            .expect("the request arrives"),
    );
    assert_eq!(client.join().unwrap().0, 500);
}

#[test]
fn a_blocking_loop_serves_until_told_to_stop() {
    // A process without a frame loop lets its own thread serve.
    let server = HttpServer::bind(0).unwrap();
    let addr = server.local_addr();
    let stop = Arc::new(AtomicBool::new(false));
    let client = thread::spawn({
        let stop = Arc::clone(&stop);
        move || {
            let message = r#"{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"card_add","arguments":{"name":"Remote"}}}"#;
            let answer = exchange(addr, &post_bytes("/mcp", "", message));
            stop.store(true, Ordering::SeqCst);
            answer
        }
    });
    let mut f = Fixture::empty();
    server.serve_until(&f.service, &mut f.session, &mut f.backend, &stop);
    let (status, _, body) = client.join().unwrap();
    assert_eq!(status, 200);
    assert!(body.contains("Remote"));
    assert_eq!(f.session.project().materials[0].cards[0].name, "Remote");
}

#[test]
fn long_calls_can_run_on_a_worker_thread() {
    // The GUI takes the request, sees that it is a bake, and hands it to a worker together
    // with a snapshot of the project. Its own session stays free for the next frame.
    let server = HttpServer::bind(0).unwrap();
    let addr = server.local_addr();
    let message = r#"{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"bake","arguments":{"res":512}}}"#;
    let client = thread::spawn(move || exchange(addr, &post_bytes("/mcp", "", message)));

    let mut f = Fixture::sample();
    let request = server
        .recv_timeout(Duration::from_secs(10))
        .expect("the request arrives");
    let tool = request.tool_name().expect("a tool call");
    assert!(fhs_mcp::tools::BACKGROUND_TOOLS.contains(&tool.as_str()));
    let (service, mut snapshot) = (f.service.clone(), f.session.snapshot());
    let worker = thread::spawn(move || {
        let mut backend = fhs_mcp::MockBackend::new();
        request.handle(&service, &mut snapshot, &mut backend);
        backend.calls.len()
    });
    // Meanwhile the GUI thread keeps editing.
    f.call("card_add", json!({}));

    assert_eq!(worker.join().unwrap(), 1);
    let (status, _, body) = client.join().unwrap();
    assert_eq!(status, 200);
    let answer: Value = serde_json::from_str(&body).unwrap();
    let summary: Value = serde_json::from_str(result_text(&answer["result"])).unwrap();
    assert_eq!(summary["width"], 512);
    assert_eq!(f.session.project().materials[0].cards.len(), 7);

    // Other messages are not tool calls.
    let client = thread::spawn(move || {
        exchange(
            addr,
            &post_bytes("/mcp", "", r#"{"jsonrpc":"2.0","id":2,"method":"ping"}"#),
        )
    });
    let request = server.recv_timeout(Duration::from_secs(10)).unwrap();
    assert_eq!(request.tool_name(), None);
    request.handle(&f.service, &mut f.session, &mut f.backend);
    assert_eq!(client.join().unwrap().0, 200);
}

#[test]
fn shutdown_closes_the_port() {
    let mut server = HttpServer::bind(0).unwrap();
    let addr = server.local_addr();
    assert!(TcpStream::connect(addr).is_ok());
    server.shutdown();
    server.shutdown();
    assert!(
        TcpStream::connect_timeout(&addr, Duration::from_millis(500)).is_err(),
        "nobody listens any more"
    );
    // Binding the same port twice fails with an error, not a panic.
    let first = HttpServer::bind(0).unwrap();
    assert!(HttpServer::bind(first.port()).is_err());
}
