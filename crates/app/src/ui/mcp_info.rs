//! Tools → "MCP Server & Headless…": whether the MCP server next to the window runs, and
//! how an agent or a script reaches the program (spec section 13).

use crate::i18n::tr;
use crate::theme;

/// A block of text to copy: monospace on the input colour, with a Copy button.
fn code(ui: &mut egui::Ui, text: &str) {
    egui::Frame::NONE
        .fill(theme::INPUT)
        .stroke(egui::Stroke::new(1.0, theme::LINE))
        .corner_radius(4)
        .inner_margin(egui::Margin::same(8))
        .show(ui, |ui| {
            ui.horizontal_top(|ui| {
                let width = (ui.available_width() - 64.0).max(80.0);
                ui.allocate_ui(egui::vec2(width, 0.0), |ui| {
                    ui.add(
                        egui::Label::new(egui::RichText::new(text).monospace().size(11.5)).wrap(),
                    );
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                    if ui.small_button(tr().button_copy).clicked() {
                        ui.ctx().copy_text(text.to_owned());
                    }
                });
            });
        });
    ui.add_space(4.0);
}

/// The path of this exe with forward slashes, as it goes into a JSON configuration.
fn exe_path() -> String {
    std::env::current_exe()
        .map(|p| p.to_string_lossy().replace('\\', "/"))
        .unwrap_or_else(|_| "fasthairstrand.exe".to_owned())
}

/// Configuration entry for a client that connects to the running window.
pub fn http_config(url: &str) -> String {
    format!(r#"{{"mcpServers": {{"fasthairstrand": {{"type": "http", "url": "{url}"}}}}}}"#)
}

/// Configuration entry for a client that starts the program itself, without a window.
pub fn stdio_config(exe: &str) -> String {
    format!(r#"{{"mcpServers": {{"fasthairstrand": {{"command": "{exe}", "args": ["--mcp"]}}}}}}"#)
}

/// Shows the window while `open` is set. `url` is the address of the server next to this
/// window, if it runs.
pub fn show(ctx: &egui::Context, open: &mut bool, url: Option<&str>) {
    if !*open {
        return;
    }
    let texts = tr();
    let exe = exe_path();
    let modal = egui::Modal::new(egui::Id::new("mcp_info")).show(ctx, |ui| {
        ui.set_max_width(720.0);
        ui.horizontal(|ui| {
            ui.strong(texts.mcp_title);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("×").clicked() {
                    ui.close();
                }
            });
        });
        ui.separator();
        ui.label(egui::RichText::new(texts.mcp_intro).color(theme::TEXT_DIM));
        ui.add_space(6.0);

        ui.strong(texts.mcp_window_heading);
        match url {
            Some(url) => {
                ui.label(egui::RichText::new(texts.mcp_running(url)).color(theme::MCP_ON));
                code(ui, &http_config(url));
            }
            None => {
                ui.label(texts.mcp_not_running);
                code(ui, &format!("\"{exe}\" --mcp-port 8765"));
                code(ui, &http_config("http://127.0.0.1:8765/mcp"));
            }
        }

        ui.strong(texts.mcp_stdio_heading);
        ui.label(egui::RichText::new(texts.mcp_stdio_note).color(theme::TEXT_DIM));
        code(ui, &stdio_config(&exe));

        ui.strong(texts.mcp_headless_heading);
        code(
            ui,
            "fasthairstrand.exe --headless bake <project.json> --out <folder> --res 4096\n\
             fasthairstrand.exe --headless render-preview <project.json> --channel albedo --out preview.png\n\
             fasthairstrand.exe --headless render-3d <project.json> --out head.png --view front\n\
             fasthairstrand.exe --help | more",
        );
        ui.label(
            egui::RichText::new(texts.mcp_console_note)
                .size(11.5)
                .color(theme::TEXT_DIM),
        );
    });
    if modal.should_close() {
        *open = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_configuration_snippets_are_valid_json() {
        let http: serde_json::Value =
            serde_json::from_str(&http_config("http://127.0.0.1:8765/mcp")).expect("json");
        assert_eq!(
            http["mcpServers"]["fasthairstrand"]["url"],
            "http://127.0.0.1:8765/mcp"
        );
        let stdio: serde_json::Value =
            serde_json::from_str(&stdio_config("W:/x/fasthairstrand.exe")).expect("json");
        assert_eq!(stdio["mcpServers"]["fasthairstrand"]["args"][0], "--mcp");
        // A Windows path keeps working inside JSON once its backslashes are turned.
        assert!(!exe_path().contains('\\'));
    }
}
