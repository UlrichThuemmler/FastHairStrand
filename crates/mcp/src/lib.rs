//! FastHairStrand as an MCP server and on the command line.
//!
//! This crate knows `fhs-core` only. Everything that needs a GPU or mesh files hangs on the
//! trait [`Backend`], which the application fills with `fhs-render`.
//!
//! | Module | Content |
//! |---|---|
//! | [`rpc`] | [`McpService`]: one JSON-RPC message and a [`Session`] in, the answer out |
//! | [`tools`] | the MCP tools, built on `fhs_core::Command` and `Editor` |
//! | [`backend`] | [`Backend`] (render, bake, export, meshes), [`MockBackend`], [`UnavailableBackend`] |
//! | [`session`] | [`Session`]: project with undo history, project file, presets |
//! | [`stdio`] | transport for `--mcp`: one message per line |
//! | [`http`] | transport for `--mcp-port`: local HTTP server whose requests the GUI thread answers |
//! | [`cli`] | start modes from the command line, `--headless bake` and `render-preview` |
//!
//! A complete exchange without any transport:
//!
//! ```
//! use fhs_mcp::{McpService, MockBackend, Session};
//!
//! let service = McpService::new();
//! let mut session = Session::default();
//! let mut backend = MockBackend::new();
//!
//! let request = r#"{"jsonrpc":"2.0","id":1,"method":"tools/call",
//!                   "params":{"name":"card_add","arguments":{"name":"Fringe"}}}"#;
//! let answer = service.handle_text(request, &mut session, &mut backend).unwrap();
//! assert!(answer.contains("Fringe"));
//! assert_eq!(session.project().card_count(), 1);
//! ```
//!
//! The application wires this up in `crates/app`: `mcp_backend.rs` is its [`Backend`],
//! `main.rs` knows the start modes (`--headless`, `--mcp`, `--mcp-port`).

#![forbid(unsafe_code)]

pub mod backend;
pub mod cli;
pub mod http;
mod png;
pub mod rpc;
pub mod session;
pub mod stdio;
pub mod tools;

pub use backend::{
    AntiAliasing3d, Backend, BackendCall, BackendError, Background3d, BakeSummary, Camera3d,
    CameraUsed, ExportedFile, Image3d, MeshInfo, MeshPart, MeshShading, MockBackend, OpenedScene,
    PreviewImage, PreviewRequest, Render3dRequest, Rendered3d, SlotUvs, UnavailableBackend,
    UvIsland, View3d, ViewDirection,
};
pub use cli::{parse_args, parse_env, run_without_window, CliError, StartMode};
pub use http::{HttpOptions, HttpRequest, HttpServer};
pub use rpc::{McpService, LATEST_PROTOCOL_VERSION, PROTOCOL_VERSIONS};
pub use session::Session;
pub use tools::{Tool, ToolError, ToolOutput};
