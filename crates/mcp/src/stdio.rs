//! MCP over stdio: one JSON-RPC message per line in, one per line out (`--mcp`).
//!
//! The transport is generic over `BufRead` and `Write`, so it runs against buffers in tests
//! and against the process streams in the application. In MCP mode **nothing but protocol
//! messages may appear on stdout**; diagnostics go through the `log` crate, which the
//! application sends to stderr.

use std::io::{self, BufRead, Write};

use serde_json::Value;

use crate::backend::Backend;
use crate::rpc::{codes, error_response, McpService};
use crate::session::Session;

/// Serves messages from `input` until it ends (the client closed the pipe).
///
/// Every answer is written as one line and flushed at once. Empty lines are skipped; a line
/// that is not JSON is answered with a parse error and the loop goes on. Only a failing
/// stream ends the function with an error.
pub fn serve<R: BufRead, W: Write>(
    service: &McpService,
    session: &mut Session,
    backend: &mut dyn Backend,
    mut input: R,
    mut output: W,
) -> io::Result<()> {
    let mut line = Vec::new();
    loop {
        line.clear();
        if input.read_until(b'\n', &mut line)? == 0 {
            return Ok(());
        }
        let answer = match std::str::from_utf8(&line) {
            Ok(text) if text.trim().is_empty() => continue,
            Ok(text) => service.handle_text(text.trim(), session, backend),
            Err(_) => Some(
                error_response(
                    Value::Null,
                    codes::PARSE_ERROR,
                    "Parse error: the message is not valid UTF-8",
                )
                .to_string(),
            ),
        };
        if let Some(answer) = answer {
            // Compact JSON never contains a line break, so one line is one message.
            output.write_all(answer.as_bytes())?;
            output.write_all(b"\n")?;
            output.flush()?;
        }
    }
}
