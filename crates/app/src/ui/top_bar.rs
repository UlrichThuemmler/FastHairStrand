//! Top bar (spec `LAY-1`): the menus on the left; centred and always visible the view
//! switch, quality, render view, "Mesh UVs" and "?"; the project name on the right.

use std::path::{Path, PathBuf};

use egui::{Align, Layout, UiBuilder};

use crate::i18n::{tr, Language};
use crate::session::{Mode, Session};
use crate::state::{Quality, RenderChannel, UiState, ViewMode};
use crate::theme;
use crate::ui::widgets::{segmented, toggle_button, Segment};

pub const HEIGHT: f32 = 34.0;

/// What a click in the top bar asks the application to do. Pure view state is changed
/// directly in [`UiState`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Action {
    New,
    Open,
    /// File → Select Sample: open the popup with the sample projects (`FILE-5`).
    SelectSample,
    /// File → Open Recent: the entry with this index of the list of recent projects.
    OpenRecent(usize),
    /// File → Open Recent → Clear Recent.
    ClearRecent,
    Save,
    SaveAs,
    ImportMesh,
    /// Bake what the Bake tab has ticked and export the files (`BAKE-5`). `show_tab`: open
    /// the Bake tab first (the entry of the File menu; Ctrl+Shift+E leaves the tab alone).
    BakeExport {
        show_tab: bool,
    },
    Undo,
    Redo,
    Cut,
    Copy,
    Paste,
    /// Ctrl+Shift+C: remember the settings of the current entry (`OBJ-12`).
    CopySettings,
    /// Ctrl+Shift+V: write them over the selected entries of the same type.
    PasteSettings,
    Duplicate,
    Delete,
    Mode(Mode),
    SelectAll,
    Mirror,
    /// F: frame the selection or everything, in the viewport under the pointer.
    Frame,
    /// H
    ToggleVisible,
    /// Alt+H
    UnhideAll,
    Language(Language),
}

#[derive(Default)]
pub struct TopBar {
    /// Width of the centre group in the last frame; needed to centre it in this one.
    centre_width: f32,
}

impl TopBar {
    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        state: &mut UiState,
        session: &Session,
        project_name: &str,
        recent: &[PathBuf],
    ) -> Vec<Action> {
        let mut actions = Vec::new();
        let bar = ui.max_rect();

        // Left: the menus. Neither logo nor program name stand in front of them:
        // the title bar of the window shows both. The menu bar claims the
        // whole width for itself, so the right edge of the last menu is what counts for
        // the layout. No extra space on the left: the padding of the first menu button puts
        // "File" in line with the headings of the panel below.
        let mut menus_right = bar.left();
        ui.scope_builder(UiBuilder::new().max_rect(bar), |ui| {
            ui.horizontal_centered(|ui| {
                egui::MenuBar::new().ui(ui, |ui| {
                    menus_right = menus(ui, state, session, recent, &mut actions);
                });
            });
        });

        // Centre: centred in the window as long as the menus leave room for it.
        let centre_left = (bar.center().x - self.centre_width * 0.5).max(menus_right + 12.0);
        let centre_rect = egui::Rect::from_min_max(
            egui::pos2(centre_left, bar.top()),
            egui::pos2(bar.right().max(centre_left), bar.bottom()),
        );
        let centre = ui.scope_builder(
            UiBuilder::new()
                .max_rect(centre_rect)
                .layout(Layout::left_to_right(Align::Center)),
            |ui| centre_controls(ui, state),
        );
        let width = centre.response.rect.width();
        if (width - self.centre_width).abs() > 0.5 {
            // Known only after layout: one more frame puts the group in its place.
            self.centre_width = width;
            ui.ctx().request_repaint();
        }

        // Right: project name, cut off when the window is narrow.
        let right_rect = egui::Rect::from_min_max(
            egui::pos2(centre.response.rect.right() + 12.0, bar.top()),
            egui::pos2(bar.right() - 8.0, bar.bottom()),
        );
        if right_rect.width() > 30.0 {
            ui.scope_builder(
                UiBuilder::new()
                    .max_rect(right_rect)
                    .layout(Layout::right_to_left(Align::Center)),
                |ui| {
                    ui.add(
                        egui::Label::new(egui::RichText::new(project_name).color(theme::TEXT_DIM))
                            .truncate(),
                    );
                },
            );
        }
        actions
    }
}

/// A menu entry with an optional shortcut. A disabled entry has nothing to act on at the
/// moment (nothing selected, nothing to undo).
fn item(ui: &mut egui::Ui, label: &str, shortcut: Option<&str>, enabled: bool) -> bool {
    let mut button = egui::Button::new(label);
    if let Some(shortcut) = shortcut {
        button = button.shortcut_text(shortcut);
    }
    ui.add_enabled(enabled, button).clicked()
}

/// Longest folder text beside a recent project, in characters.
const RECENT_FOLDER_CHARS: usize = 34;

/// The folder of a recent project for the menu: whole if it is short, otherwise its last
/// parts behind "…". The whole path is the hover text of the entry.
fn short_folder(path: &Path, max_chars: usize) -> String {
    let folder = path
        .parent()
        .map(|folder| folder.to_string_lossy().into_owned())
        .unwrap_or_default();
    if folder.chars().count() <= max_chars {
        return folder;
    }
    let separator = std::path::MAIN_SEPARATOR;
    // Whole parts from the right, as many as fit behind "…\".
    let mut kept: Vec<&str> = Vec::new();
    let mut length = 1;
    for part in folder.rsplit(['\\', '/']).filter(|part| !part.is_empty()) {
        let more = part.chars().count() + 1;
        if length + more > max_chars {
            break;
        }
        kept.push(part);
        length += more;
    }
    if kept.is_empty() {
        // Even the last folder is too long: its end.
        let skip = folder
            .chars()
            .count()
            .saturating_sub(max_chars.saturating_sub(1));
        return format!("…{}", folder.chars().skip(skip).collect::<String>());
    }
    kept.reverse();
    format!("…{separator}{}", kept.join(&separator.to_string()))
}

/// File → Open Recent (`FILE-4`): the projects opened or saved last, the newest first,
/// and "Clear Recent" below them. An empty list shows a greyed note instead.
fn recent_menu(ui: &mut egui::Ui, recent: &[PathBuf], actions: &mut Vec<Action>) {
    let texts = tr();
    ui.set_min_width(250.0);
    if recent.is_empty() {
        ui.add_enabled(false, egui::Button::new(texts.file_recent_empty));
    }
    for (index, path) in recent.iter().enumerate() {
        let name = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.display().to_string());
        let button = egui::Button::new(name).shortcut_text(short_folder(path, RECENT_FOLDER_CHARS));
        let response = ui.add(button);
        // The whole path, beside the menu: below the entry it would cover the next ones.
        let mut tip = egui::Tooltip::for_enabled(&response);
        tip.popup = tip.popup.align(egui::RectAlign::RIGHT);
        tip.show(|ui| {
            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
            ui.label(path.display().to_string());
        });
        if response.clicked() {
            actions.push(Action::OpenRecent(index));
        }
    }
    ui.separator();
    if ui
        .add_enabled(
            !recent.is_empty(),
            egui::Button::new(texts.file_recent_clear),
        )
        .clicked()
    {
        actions.push(Action::ClearRecent);
    }
}

/// Draws the four menus and returns the right edge of the last one.
fn menus(
    ui: &mut egui::Ui,
    state: &mut UiState,
    session: &Session,
    recent: &[PathBuf],
    actions: &mut Vec<Action>,
) -> f32 {
    let texts = tr();
    let has_selection = session.sel.kind.is_some();
    // The actions of a frame: the menus are drawn one after the other, a click is in one.
    let pushed = std::cell::RefCell::new(Vec::new());
    let entry =
        |ui: &mut egui::Ui, label: &str, shortcut: Option<&str>, enabled: bool, action: Action| {
            if item(ui, label, shortcut, enabled) {
                pushed.borrow_mut().push(action);
            }
        };
    ui.menu_button(texts.menu_file, |ui| {
        ui.set_min_width(250.0);
        entry(ui, texts.file_new, None, true, Action::New);
        entry(ui, texts.file_open, Some("Ctrl+O"), true, Action::Open);
        ui.menu_button(texts.file_open_recent, |ui| {
            recent_menu(ui, recent, &mut pushed.borrow_mut());
        });
        entry(
            ui,
            texts.file_select_sample,
            None,
            true,
            Action::SelectSample,
        );
        entry(ui, texts.file_save, Some("Ctrl+S"), true, Action::Save);
        entry(
            ui,
            texts.file_save_as,
            Some("Ctrl+Shift+S"),
            true,
            Action::SaveAs,
        );
        ui.separator();
        entry(
            ui,
            texts.file_import_mesh,
            Some(texts.file_import_hint),
            true,
            Action::ImportMesh,
        );
        entry(
            ui,
            texts.file_bake,
            Some("Ctrl+Shift+E"),
            true,
            Action::BakeExport { show_tab: true },
        );
    });
    ui.menu_button(texts.menu_edit, |ui| {
        ui.set_min_width(250.0);
        let undo = session.editor.can_undo();
        let redo = session.editor.can_redo();
        entry(ui, texts.edit_undo, Some("Ctrl+Z"), undo, Action::Undo);
        entry(ui, texts.edit_redo, Some("Ctrl+Y"), redo, Action::Redo);
        ui.separator();
        entry(
            ui,
            texts.edit_cut,
            Some("Ctrl+X"),
            has_selection,
            Action::Cut,
        );
        entry(
            ui,
            texts.edit_copy,
            Some("Ctrl+C"),
            has_selection,
            Action::Copy,
        );
        let paste = session.clipboard.is_some();
        entry(ui, texts.edit_paste, Some("Ctrl+V"), paste, Action::Paste);
        entry(
            ui,
            texts.edit_copy_settings,
            Some("Ctrl+Shift+C"),
            has_selection,
            Action::CopySettings,
        );
        entry(
            ui,
            texts.edit_paste_settings,
            Some("Ctrl+Shift+V"),
            session.settings.is_some(),
            Action::PasteSettings,
        );
        entry(
            ui,
            texts.edit_duplicate,
            Some("Ctrl+D"),
            has_selection,
            Action::Duplicate,
        );
        entry(
            ui,
            texts.edit_delete,
            Some(texts.key_delete),
            has_selection,
            Action::Delete,
        );
        ui.separator();
        for (mode, label, key) in [
            (Mode::Card, texts.edit_mode_cards, "1"),
            (Mode::Strand, texts.edit_mode_strands, "2"),
            (Mode::Spline, texts.edit_mode_splines, "3"),
        ] {
            entry(ui, label, Some(key), true, Action::Mode(mode));
        }
        entry(
            ui,
            texts.edit_select_all,
            Some("Ctrl+A"),
            true,
            Action::SelectAll,
        );
        ui.separator();
        let cards = !session.sel_cards().is_empty();
        entry(ui, texts.edit_mirror, None, cards, Action::Mirror);
        entry(
            ui,
            texts.edit_toggle_visible,
            Some("H"),
            true,
            Action::ToggleVisible,
        );
        entry(
            ui,
            texts.edit_unhide_all,
            Some("Alt+H"),
            true,
            Action::UnhideAll,
        );
    });
    ui.menu_button(texts.menu_view, |ui| {
        ui.set_min_width(250.0);
        if item(ui, texts.view_uv, Some("F1"), true) {
            state.view = ViewMode::Uv;
        }
        if item(ui, texts.view_3d, Some("F2"), true) {
            state.view = ViewMode::View3d;
        }
        if item(ui, texts.view_split, Some("F3"), true) {
            state.view = ViewMode::Split;
        }
        ui.separator();
        if item(ui, texts.view_frame, Some("F"), true) {
            pushed.borrow_mut().push(Action::Frame);
        }
        if item(ui, texts.view_only, Some("Tab"), true) {
            state.ui_hidden = true;
        }
    });
    let tools = ui.menu_button(texts.menu_tools, |ui| {
        ui.set_min_width(220.0);
        if item(ui, texts.tools_mcp, None, true) {
            state.mcp_info_open = true;
        }
        ui.separator();
        ui.menu_button(texts.tools_language, |ui| {
            let current = crate::i18n::language();
            for language in Language::ALL {
                // Each language labelled in itself, so that it can be found even when the
                // current one cannot be read.
                if ui
                    .radio(current == language, language.native_name())
                    .clicked()
                {
                    pushed.borrow_mut().push(Action::Language(language));
                    ui.close();
                }
            }
        });
    });
    actions.append(&mut pushed.into_inner());
    tools.response.rect.right()
}

fn centre_controls(ui: &mut egui::Ui, state: &mut UiState) {
    let texts = tr();
    ui.spacing_mut().item_spacing.x = 6.0;

    segmented(
        ui,
        &mut state.view,
        &[
            Segment::new(ViewMode::Uv, texts.seg_uv).key("F1"),
            Segment::new(ViewMode::View3d, texts.seg_3d).key("F2"),
            Segment::new(ViewMode::Split, texts.seg_split).key("F3"),
        ],
        false,
    );

    let qualities: Vec<Segment<'_, Quality>> = Quality::ALL
        .into_iter()
        .map(|q| Segment::new(q, q.label(texts)).tooltip(q.tooltip(texts)))
        .collect();
    segmented(ui, &mut state.quality, &qualities, false);

    egui::ComboBox::from_id_salt("render_view")
        .selected_text(state.channel.label(texts))
        .width(128.0)
        .show_ui(ui, |ui| {
            for channel in RenderChannel::ALL {
                ui.selectable_value(&mut state.channel, channel, channel.label(texts));
            }
        })
        .response
        .on_hover_text(texts.render_view_tip);

    toggle_button(ui, &mut state.show_mesh_uvs, texts.mesh_uvs).on_hover_text(texts.mesh_uvs_tip);
    toggle_button(ui, &mut state.help_open, "?").on_hover_text(texts.help_tip);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `FILE-4`: a short folder is shown whole, a long one by its last parts.
    #[test]
    fn the_folder_of_a_recent_project_is_cut_from_the_left() {
        let sep = std::path::MAIN_SEPARATOR;
        let join = |parts: &[&str]| parts.join(&sep.to_string());
        let short = PathBuf::from(join(&["C:", "Hair", "A.fhs.json"]));
        assert_eq!(short_folder(&short, 34), join(&["C:", "Hair"]));

        let long = PathBuf::from(join(&[
            "C:",
            "Users",
            "Somebody",
            "Documents",
            "Projekte",
            "Haar Größe",
            "Lang.fhs.json",
        ]));
        let cut = short_folder(&long, 34);
        assert_eq!(
            cut,
            format!("…{sep}{}", join(&["Documents", "Projekte", "Haar Größe"]))
        );
        assert!(cut.chars().count() <= 34);
        // Never longer than allowed, whatever the limit.
        for max in 2..60 {
            assert!(short_folder(&long, max).chars().count() <= max, "{max}");
        }
        // One folder that is too long on its own: its end.
        let deep = PathBuf::from(join(&[
            "C:",
            "AVeryLongFolderNameWithoutAnyBreak",
            "x.json",
        ]));
        let cut = short_folder(&deep, 12);
        assert!(cut.starts_with('…') && cut.ends_with("AnyBreak"), "{cut}");
        // No folder at all.
        assert_eq!(short_folder(Path::new("x.json"), 34), "");
    }
}
