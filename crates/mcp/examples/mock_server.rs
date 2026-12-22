//! The command line of `fasthairstrand.exe` with the mock backend instead of a renderer.
//!
//! For trying the MCP server and the headless commands before the application wires them up,
//! and as a template for the application's `main`:
//!
//! ```text
//! cargo run -p fhs-mcp --example mock_server -- --mcp samples/LongHair_A.fhs.json
//! cargo run -p fhs-mcp --example mock_server -- --mcp-port 8765
//! cargo run -p fhs-mcp --example mock_server -- --headless bake samples/LongHair_A.fhs.json --out target/ap6/tmp/bake
//! ```
//!
//! Previews are images in one colour and a bake writes small stand-in PNG files. With
//! `--mcp-port` there is no window here; the main thread plays the GUI's frame loop.

use std::sync::atomic::AtomicBool;

use fhs_mcp::cli::{self, StartMode, EXIT_FAILURE, EXIT_USAGE};
use fhs_mcp::{HttpServer, McpService, MockBackend, Session};

fn main() {
    let mode = match cli::parse_env() {
        Ok(mode) => mode,
        Err(error) => {
            eprintln!("fasthairstrand: {error}\n\n{}", cli::usage());
            std::process::exit(EXIT_USAGE);
        }
    };
    let mut backend = MockBackend::writing_files();
    if let Some(code) = cli::run_without_window(&mode, &mut backend, None) {
        std::process::exit(code);
    }

    // The window mode. The real application opens its window here and calls
    // `server.serve_pending(..)` once per frame.
    let StartMode::Gui(gui) = mode else {
        unreachable!("run_without_window handles every other mode");
    };
    let Some(port) = gui.mcp_port else {
        eprintln!("This example has no window. Use --mcp, --mcp-port <n> or --headless.");
        std::process::exit(EXIT_USAGE);
    };
    let server = match HttpServer::bind(port) {
        Ok(server) => server,
        Err(error) => {
            eprintln!("fasthairstrand: cannot listen on 127.0.0.1:{port}: {error}");
            std::process::exit(EXIT_FAILURE);
        }
    };
    eprintln!(
        "MCP server (mock backend) on {} - stop with Ctrl+C",
        server.url()
    );
    let mut session = Session::default();
    let never = AtomicBool::new(false);
    server.serve_until(&McpService::new(), &mut session, &mut backend, &never);
}
