//! The two side panels (spec `LAY-2`): the cards outliner on the left and the property
//! tabs Doc, Card, Spline, Strand, Mods, Color, Bake on the right.
//!
//! Each tab has its own file in this folder; `props.rs` holds what they share (sliders
//! bound to the selection, button rows, preset chips).

pub mod bake;
pub mod card;
pub mod cards_outliner;
pub mod color;
pub mod doc;
pub mod mods;
pub mod props;
pub mod spline;
pub mod strand;

use egui::{Align2, Color32, FontId, Sense, Stroke};
use fhs_core::snap::IslandQuad;

use crate::i18n::tr;
use crate::session::Session;
use crate::state::PropertyTab;
use crate::theme;

/// State of the tabs that is neither project nor selection: the names typed for new
/// presets.
#[derive(Default)]
pub struct PanelState {
    pub color_preset_name: String,
    pub strand_preset_name: String,
    /// The colours used last in the colour popup and the hex fields (`COL-6`). The
    /// application reads them from the settings file at start and writes them back.
    pub recent_colors: crate::ui::color_picker::RecentColors,
    /// Running bake or export and the maps of the last bake.
    pub bake: bake::BakeUi,
}

/// What the tabs report back to the application.
#[derive(Default)]
pub struct PropertiesResult {
    pub doc: doc::DocTabResult,
    /// A result picture of the Bake tab was clicked: show this channel in the viewports.
    pub show_channel: Option<fhs_core::Channel>,
}

pub const LEFT_WIDTH: f32 = 282.0;
pub const RIGHT_WIDTH: f32 = 322.0;

/// Section header of a side panel: dim capitals on the darker bar colour. Returns the
/// rectangle so that the caller can put buttons into it.
pub fn panel_header(ui: &mut egui::Ui, title: &str) -> egui::Rect {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 27.0), Sense::hover());
    ui.painter().rect_filled(rect, 0.0, theme::PANEL_DARK);
    ui.painter().hline(
        rect.x_range(),
        rect.bottom() - 0.5,
        Stroke::new(1.0, theme::LINE),
    );
    ui.painter().text(
        rect.left_center() + egui::vec2(8.0, 0.0),
        Align2::LEFT_CENTER,
        title,
        FontId::proportional(11.0),
        theme::TEXT_DIM,
    );
    rect
}

/// The row of tabs at the top of the right panel.
fn tab_row(ui: &mut egui::Ui, tab: &mut PropertyTab) {
    let texts = tr();
    let (row, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 30.0), Sense::hover());
    ui.painter().rect_filled(row, 0.0, theme::PANEL_DARK);
    ui.painter().hline(
        row.x_range(),
        row.bottom() - 0.5,
        Stroke::new(1.0, theme::LINE),
    );
    let width = row.width() / PropertyTab::ALL.len() as f32;
    for (i, entry) in PropertyTab::ALL.into_iter().enumerate() {
        let rect = egui::Rect::from_min_size(
            egui::pos2(row.left() + i as f32 * width, row.top()),
            egui::vec2(width, row.height()),
        );
        let response = ui.interact(rect, ui.id().with(("tab", i)), Sense::click());
        if response.clicked() {
            *tab = entry;
        }
        let selected = *tab == entry;
        if selected {
            ui.painter().rect_filled(rect, 0.0, theme::PANEL);
            ui.painter().hline(
                rect.x_range(),
                rect.bottom() - 1.0,
                Stroke::new(2.0, theme::ACCENT_BRIGHT),
            );
        }
        let color = if selected || response.hovered() {
            Color32::WHITE
        } else {
            theme::TEXT_DIM
        };
        ui.painter().text(
            rect.center(),
            Align2::CENTER_CENTER,
            entry.label(texts),
            FontId::proportional(12.5),
            color,
        );
    }
}

/// Right panel: tab row, then the content of the open tab. Returns what the tabs report
/// (an HDRI that was clicked, a baked channel to show).
pub fn properties(
    ui: &mut egui::Ui,
    session: &mut Session,
    state: &mut PanelState,
    islands: &[IslandQuad],
    bake_context: &bake::BakeContext<'_>,
    doc_tab: doc::DocTab<'_>,
) -> PropertiesResult {
    let mut result = PropertiesResult::default();
    ui.spacing_mut().item_spacing.y = 0.0;
    tab_row(ui, &mut session.tab);
    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            egui::Frame::NONE
                .inner_margin(egui::Margin {
                    left: 10,
                    right: 10,
                    top: 2,
                    bottom: 20,
                })
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing = egui::vec2(6.0, 4.0);
                    match session.tab {
                        PropertyTab::Doc => result.doc = doc::show(ui, session, doc_tab),
                        PropertyTab::Card => card::show(ui, session, islands),
                        PropertyTab::Spline => spline::show(ui, session),
                        PropertyTab::Strand => strand::show(ui, session, state),
                        PropertyTab::Mods => mods::show(ui, session),
                        PropertyTab::Color => color::show(ui, session, state),
                        PropertyTab::Bake => {
                            result.show_channel =
                                bake::show(ui, session, &mut state.bake, bake_context);
                        }
                    }
                });
        });
    result
}
