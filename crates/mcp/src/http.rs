//! MCP over HTTP next to the running GUI (`--mcp-port <n>`).
//!
//! A deliberately small HTTP/1.1 server: `POST /mcp` (or `/`) with one JSON-RPC message as
//! the body, the answer as `application/json`. A notification is answered with
//! `202 Accepted` and no body. This is the request/response half of MCP's "Streamable HTTP"
//! transport; the server offers no event stream (`GET` is answered with 405), which the
//! specification allows.
//!
//! # Threads
//!
//! The project belongs to the GUI thread, so no network thread ever touches it:
//!
//! ```text
//! accept thread ──► one short-lived thread per connection
//!                     reads and checks the HTTP request
//!                     sends an HttpRequest into a channel, calls the wake function
//!                     waits for the answer, writes it, closes the connection
//! GUI thread     ──► HttpServer::serve_pending(..) once per frame:
//!                     takes the queued requests, runs them on its own Session and Backend
//! ```
//!
//! The wake function is where the GUI passes `egui::Context::request_repaint`, so a request
//! is handled at once even while the window is idle.
//!
//! # Local only
//!
//! The server binds to `127.0.0.1`, drops connections from other addresses, and refuses
//! requests whose `Host` or `Origin` header names another machine. The last check is what
//! keeps a web page in the user's browser from talking to the server (DNS rebinding).

use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, Shutdown, SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::Duration;

use crate::backend::Backend;
use crate::rpc::McpService;
use crate::session::Session;

/// Called from a network thread whenever a request is waiting.
pub type WakeFn = Arc<dyn Fn() + Send + Sync>;

/// Settings of the HTTP server.
#[derive(Clone)]
pub struct HttpOptions {
    /// How long a connection waits for the GUI thread to answer before it gives up with
    /// `504`. A bake at full resolution takes a while, so the default is ten minutes.
    pub reply_timeout: Duration,
    /// Largest accepted request body in bytes.
    pub max_body: usize,
    /// Called when a request has been queued.
    pub wake: Option<WakeFn>,
}

impl Default for HttpOptions {
    fn default() -> Self {
        Self {
            reply_timeout: Duration::from_secs(600),
            max_body: 32 * 1024 * 1024,
            wake: None,
        }
    }
}

/// Time a client gets to send its request or take the answer.
const IO_TIMEOUT: Duration = Duration::from_secs(15);
/// Largest accepted request head (request line and headers).
const MAX_HEAD: usize = 16 * 1024;
/// Connections handled at the same time; more are answered with `503`.
const MAX_CONNECTIONS: usize = 16;

/// One JSON-RPC message that arrived over HTTP and waits for its answer.
#[derive(Debug)]
pub struct HttpRequest {
    message: String,
    reply: Sender<Option<String>>,
}

impl HttpRequest {
    /// The JSON-RPC message (the request body).
    pub fn message(&self) -> &str {
        &self.message
    }

    /// The tool this message calls, if it is a single `tools/call` request. Lets the
    /// application decide where to run the request before it does (for example the
    /// `tools::BACKGROUND_TOOLS` on a worker thread).
    pub fn tool_name(&self) -> Option<String> {
        let message: serde_json::Value = serde_json::from_str(&self.message).ok()?;
        if message.get("method")?.as_str()? != "tools/call" {
            return None;
        }
        Some(message.get("params")?.get("name")?.as_str()?.to_owned())
    }

    /// Sends the answer back to the client; `None` for a notification. Dropping the request
    /// without answering makes the client get a `500`.
    pub fn respond(self, response: Option<String>) {
        // The connection thread may have given up (timeout); then nobody is listening.
        let _ = self.reply.send(response);
    }

    /// Runs the message through the service and answers it.
    pub fn handle(self, service: &McpService, session: &mut Session, backend: &mut dyn Backend) {
        let response = service.handle_text(&self.message, session, backend);
        self.respond(response);
    }
}

/// The listening server. Dropping it stops the accept thread.
pub struct HttpServer {
    addr: SocketAddr,
    requests: Receiver<HttpRequest>,
    stop: Arc<AtomicBool>,
    accept_thread: Option<JoinHandle<()>>,
}

impl HttpServer {
    /// Starts listening on `127.0.0.1:<port>`. Port 0 picks a free port (see
    /// [`HttpServer::port`]).
    pub fn bind(port: u16) -> io::Result<Self> {
        Self::bind_with(port, HttpOptions::default())
    }

    pub fn bind_with(port: u16, options: HttpOptions) -> io::Result<Self> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, port))?;
        let addr = listener.local_addr()?;
        let (sender, requests) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        let accept_thread = thread::Builder::new()
            .name("fhs-mcp-http".to_owned())
            .spawn({
                let stop = Arc::clone(&stop);
                move || accept_loop(&listener, &sender, &options, &stop)
            })?;
        log::info!("mcp http server listening on http://{addr}/mcp");
        Ok(Self {
            addr,
            requests,
            stop,
            accept_thread: Some(accept_thread),
        })
    }

    pub fn local_addr(&self) -> SocketAddr {
        self.addr
    }

    pub fn port(&self) -> u16 {
        self.addr.port()
    }

    /// The address a client connects to, e.g. `http://127.0.0.1:8765/mcp`.
    pub fn url(&self) -> String {
        format!("http://{}/mcp", self.addr)
    }

    /// The next waiting request, if there is one. Never blocks.
    pub fn try_recv(&self) -> Option<HttpRequest> {
        self.requests.try_recv().ok()
    }

    /// Waits up to `timeout` for a request.
    pub fn recv_timeout(&self, timeout: Duration) -> Option<HttpRequest> {
        self.requests.recv_timeout(timeout).ok()
    }

    /// Handles all requests that are waiting right now and returns how many there were.
    /// This is the call for the GUI's frame loop.
    pub fn serve_pending(
        &self,
        service: &McpService,
        session: &mut Session,
        backend: &mut dyn Backend,
    ) -> usize {
        let mut handled = 0;
        while let Some(request) = self.try_recv() {
            request.handle(service, session, backend);
            handled += 1;
        }
        handled
    }

    /// Handles requests on the calling thread until `stop` becomes true. For a process
    /// without a frame loop.
    pub fn serve_until(
        &self,
        service: &McpService,
        session: &mut Session,
        backend: &mut dyn Backend,
        stop: &AtomicBool,
    ) {
        while !stop.load(Ordering::Relaxed) {
            if let Some(request) = self.recv_timeout(Duration::from_millis(50)) {
                request.handle(service, session, backend);
            }
        }
    }

    /// Stops accepting connections. Requests that are already queued can still be answered.
    pub fn shutdown(&mut self) {
        if self.stop.swap(true, Ordering::SeqCst) {
            return;
        }
        // The accept thread sits in `accept`; a connection from here lets it look at `stop`.
        let _ = TcpStream::connect_timeout(&self.addr, Duration::from_secs(1));
        if let Some(thread) = self.accept_thread.take() {
            let _ = thread.join();
        }
    }
}

impl Drop for HttpServer {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn accept_loop(
    listener: &TcpListener,
    sender: &Sender<HttpRequest>,
    options: &HttpOptions,
    stop: &AtomicBool,
) {
    let active = Arc::new(AtomicUsize::new(0));
    for stream in listener.incoming() {
        if stop.load(Ordering::SeqCst) {
            break;
        }
        let stream = match stream {
            Ok(stream) => stream,
            Err(e) => {
                log::warn!("mcp http: accept failed: {e}");
                thread::sleep(Duration::from_millis(20));
                continue;
            }
        };
        // Bound to the loopback address, so this cannot happen; checked anyway because it
        // is the promise of this module.
        if !stream.peer_addr().is_ok_and(|peer| peer.ip().is_loopback()) {
            continue;
        }
        let _ = stream.set_read_timeout(Some(IO_TIMEOUT));
        let _ = stream.set_write_timeout(Some(IO_TIMEOUT));
        if active.load(Ordering::SeqCst) >= MAX_CONNECTIONS {
            respond_error(&stream, 503, "Service Unavailable", "too many connections");
            continue;
        }
        active.fetch_add(1, Ordering::SeqCst);
        let (sender, options, active_in_thread) =
            (sender.clone(), options.clone(), Arc::clone(&active));
        let spawned = thread::Builder::new()
            .name("fhs-mcp-http-conn".to_owned())
            .spawn(move || {
                handle_connection(&stream, &sender, &options);
                let _ = stream.shutdown(Shutdown::Both);
                active_in_thread.fetch_sub(1, Ordering::SeqCst);
            });
        if spawned.is_err() {
            active.fetch_sub(1, Ordering::SeqCst);
        }
    }
}

/// A request that cannot be served: status line and a short explanation.
struct Rejection {
    status: u16,
    reason: &'static str,
    detail: String,
}

fn reject(status: u16, reason: &'static str, detail: impl Into<String>) -> Rejection {
    Rejection {
        status,
        reason,
        detail: detail.into(),
    }
}

struct ParsedRequest {
    method: String,
    path: String,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

impl ParsedRequest {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.as_str())
    }
}

fn handle_connection(stream: &TcpStream, sender: &Sender<HttpRequest>, options: &HttpOptions) {
    let request = match read_request(stream, options.max_body) {
        Ok(request) => request,
        Err(rejection) => {
            respond_error(
                stream,
                rejection.status,
                rejection.reason,
                &rejection.detail,
            );
            return;
        }
    };
    if let Err(rejection) = check_request(&request) {
        respond_error(
            stream,
            rejection.status,
            rejection.reason,
            &rejection.detail,
        );
        return;
    }
    let Ok(message) = String::from_utf8(request.body) else {
        respond_error(stream, 400, "Bad Request", "the body is not valid UTF-8");
        return;
    };
    let (reply, answer) = mpsc::channel();
    if sender.send(HttpRequest { message, reply }).is_err() {
        respond_error(
            stream,
            503,
            "Service Unavailable",
            "the server is shutting down",
        );
        return;
    }
    if let Some(wake) = &options.wake {
        wake();
    }
    match answer.recv_timeout(options.reply_timeout) {
        Ok(Some(body)) => respond(stream, 200, "OK", &[], Some(body.as_bytes())),
        Ok(None) => respond(stream, 202, "Accepted", &[], None),
        Err(RecvTimeoutError::Timeout) => respond_error(
            stream,
            504,
            "Gateway Timeout",
            "the application did not answer in time",
        ),
        Err(RecvTimeoutError::Disconnected) => respond_error(
            stream,
            500,
            "Internal Server Error",
            "the request was dropped without an answer",
        ),
    }
}

/// Method, path and the headers that show where a request comes from.
fn check_request(request: &ParsedRequest) -> Result<(), Rejection> {
    let path = request.path.split('?').next().unwrap_or("");
    if !matches!(path, "/" | "/mcp" | "/mcp/") {
        return Err(reject(404, "Not Found", "the MCP endpoint is /mcp"));
    }
    if let Some(host) = request.header("host") {
        if !is_local_host(host) {
            return Err(reject(
                403,
                "Forbidden",
                "this server only answers local requests",
            ));
        }
    }
    if let Some(origin) = request.header("origin") {
        // "scheme://host[:port]"; anything else (including "null") is not a local page.
        let host = origin.split_once("://").map(|(_, rest)| rest);
        if !host.is_some_and(is_local_host) {
            return Err(reject(
                403,
                "Forbidden",
                "requests from web pages are not allowed",
            ));
        }
    }
    match request.method.as_str() {
        "POST" => Ok(()),
        _ => Err(reject(
            405,
            "Method Not Allowed",
            "send a JSON-RPC message with POST",
        )),
    }
}

/// `true` for `localhost`, `127.0.0.1` and `[::1]`, with or without a port.
fn is_local_host(host: &str) -> bool {
    let host = host.split('/').next().unwrap_or("").trim();
    let name = if let Some(rest) = host.strip_prefix('[') {
        // IPv6 literal: "[::1]" or "[::1]:8765".
        rest.split(']').next().unwrap_or("")
    } else {
        host.rsplit_once(':').map_or(host, |(name, _port)| name)
    };
    name.eq_ignore_ascii_case("localhost") || name == "127.0.0.1" || name == "::1"
}

fn read_request(stream: &TcpStream, max_body: usize) -> Result<ParsedRequest, Rejection> {
    let bad = |detail: &str| reject(400, "Bad Request", detail);
    let mut reader = BufReader::new(stream);
    let mut head_left = MAX_HEAD;

    let request_line = read_line(&mut reader, &mut head_left)?;
    let mut parts = request_line.split_whitespace();
    let (Some(method), Some(path), Some(version)) = (parts.next(), parts.next(), parts.next())
    else {
        return Err(bad("malformed request line"));
    };
    if !version.starts_with("HTTP/1.") {
        return Err(reject(
            505,
            "HTTP Version Not Supported",
            "only HTTP/1.x is supported",
        ));
    }
    let (method, path) = (method.to_owned(), path.to_owned());

    let mut headers = Vec::new();
    loop {
        let line = read_line(&mut reader, &mut head_left)?;
        if line.is_empty() {
            break;
        }
        let (name, value) = line
            .split_once(':')
            .ok_or_else(|| bad("malformed header"))?;
        headers.push((name.trim().to_ascii_lowercase(), value.trim().to_owned()));
    }
    let mut request = ParsedRequest {
        method,
        path,
        headers,
        body: Vec::new(),
    };
    if request.method != "POST" {
        return Ok(request);
    }

    // curl announces larger bodies and waits for a go-ahead before sending them.
    if request
        .header("expect")
        .is_some_and(|v| v.eq_ignore_ascii_case("100-continue"))
    {
        let mut out = stream;
        let _ = out.write_all(b"HTTP/1.1 100 Continue\r\n\r\n");
    }
    let chunked = request
        .header("transfer-encoding")
        .is_some_and(|v| v.to_ascii_lowercase().contains("chunked"));
    if chunked {
        request.body = read_chunked(&mut reader, max_body)?;
    } else {
        let length: usize = request
            .header("content-length")
            .ok_or_else(|| reject(411, "Length Required", "Content-Length is missing"))?
            .parse()
            .map_err(|_| bad("Content-Length is not a number"))?;
        if length > max_body {
            return Err(reject(
                413,
                "Payload Too Large",
                "the request body is too large",
            ));
        }
        let mut body = vec![0; length];
        reader
            .read_exact(&mut body)
            .map_err(|_| bad("the body is shorter than Content-Length"))?;
        request.body = body;
    }
    Ok(request)
}

/// Reads one line without its line ending. `budget` is what is left of the size limit.
fn read_line(reader: &mut impl BufRead, budget: &mut usize) -> Result<String, Rejection> {
    let mut line = Vec::new();
    let read = reader
        .by_ref()
        .take(*budget as u64 + 1)
        .read_until(b'\n', &mut line)
        .map_err(|_| reject(408, "Request Timeout", "the request did not arrive in time"))?;
    if read > *budget {
        return Err(reject(
            431,
            "Request Header Fields Too Large",
            "the request head is too large",
        ));
    }
    *budget -= read;
    if line.last() != Some(&b'\n') {
        return Err(reject(400, "Bad Request", "the request ended early"));
    }
    line.pop();
    if line.last() == Some(&b'\r') {
        line.pop();
    }
    String::from_utf8(line).map_err(|_| reject(400, "Bad Request", "the request head is not text"))
}

fn read_chunked(reader: &mut impl BufRead, max_body: usize) -> Result<Vec<u8>, Rejection> {
    let bad = |detail: &str| reject(400, "Bad Request", detail);
    let mut body = Vec::new();
    loop {
        let mut budget = 256;
        let line = read_line(reader, &mut budget)?;
        let size = line.split(';').next().unwrap_or("").trim();
        let size = usize::from_str_radix(size, 16).map_err(|_| bad("malformed chunk size"))?;
        if size == 0 {
            // Trailer fields, up to the empty line.
            let mut budget = MAX_HEAD;
            while !read_line(reader, &mut budget)?.is_empty() {}
            return Ok(body);
        }
        if body.len().saturating_add(size) > max_body {
            return Err(reject(
                413,
                "Payload Too Large",
                "the request body is too large",
            ));
        }
        let start = body.len();
        body.resize(start + size, 0);
        reader
            .read_exact(&mut body[start..])
            .map_err(|_| bad("a chunk is shorter than announced"))?;
        let mut budget = 2;
        if !read_line(reader, &mut budget)?.is_empty() {
            return Err(bad("malformed chunk"));
        }
    }
}

fn respond(
    mut stream: &TcpStream,
    status: u16,
    reason: &str,
    extra_headers: &[(&str, &str)],
    body: Option<&[u8]>,
) {
    let body = body.unwrap_or(&[]);
    let mut head = format!("HTTP/1.1 {status} {reason}\r\n");
    if !body.is_empty() {
        head.push_str("Content-Type: application/json\r\n");
    }
    for (name, value) in extra_headers {
        head.push_str(&format!("{name}: {value}\r\n"));
    }
    head.push_str(&format!(
        "Content-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n",
        body.len()
    ));
    // A client that went away is not an error worth reporting.
    let _ = stream
        .write_all(head.as_bytes())
        .and_then(|()| stream.write_all(body))
        .and_then(|()| stream.flush());
}

fn respond_error(stream: &TcpStream, status: u16, reason: &str, detail: &str) {
    log::debug!("mcp http: {status} {reason}: {detail}");
    let body = serde_json::json!({ "error": detail }).to_string();
    let allow: &[(&str, &str)] = if status == 405 {
        &[("Allow", "POST")]
    } else {
        &[]
    };
    respond(stream, status, reason, allow, Some(body.as_bytes()));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_hosts_are_recognised() {
        for host in [
            "localhost",
            "LOCALHOST:8765",
            "127.0.0.1",
            "127.0.0.1:8765",
            "[::1]",
            "[::1]:8765",
            "localhost:8765/mcp",
        ] {
            assert!(is_local_host(host), "{host}");
        }
        for host in [
            "example.com",
            "example.com:8765",
            "127.0.0.1.example.com",
            "localhost.example.com",
            "192.168.1.20:8765",
            "",
        ] {
            assert!(!is_local_host(host), "{host}");
        }
    }

    #[test]
    fn chunked_bodies_are_decoded() {
        let mut input =
            BufReader::new(&b"4\r\nWiki\r\n5;ext=1\r\npedia\r\n0\r\nX-Trailer: 1\r\n\r\n"[..]);
        assert_eq!(read_chunked(&mut input, 100).ok().unwrap(), b"Wikipedia");
        let mut input = BufReader::new(&b"ff\r\nabc"[..]);
        assert!(read_chunked(&mut input, 1000).is_err());
        let mut input = BufReader::new(&b"10\r\n0123456789abcdef\r\n0\r\n\r\n"[..]);
        assert_eq!(read_chunked(&mut input, 8).err().unwrap().status, 413);
    }

    #[test]
    fn long_lines_are_refused() {
        let text = format!("GET /{} HTTP/1.1\r\n", "a".repeat(100));
        let mut budget = 50;
        let error = read_line(&mut BufReader::new(text.as_bytes()), &mut budget)
            .err()
            .unwrap();
        assert_eq!(error.status, 431);
        let mut budget = 500;
        let line = read_line(&mut BufReader::new(text.as_bytes()), &mut budget)
            .ok()
            .unwrap();
        assert!(line.starts_with("GET /aaa") && line.ends_with("HTTP/1.1"));
        assert_eq!(budget, 500 - text.len());
    }
}
