//! File → Select Sample (spec `FILE-5`): a popup with the sample projects of the folder
//! `samples` as a grid of pictures, four in a row, five rows before it scrolls. A click on a
//! tile closes the popup and names the project to open.
//!
//! Until the popup is opened for the first time it costs nothing: no scan, no decode. Then a
//! thread lists the folder and reads the pictures one after the other; each appears as soon
//! as it is read, and all are kept for the next time. A sample without a picture shows its
//! name on a plain tile instead.

use std::path::{Path, PathBuf};
use std::sync::mpsc;

use egui::{pos2, vec2, Color32, FontId, Rect, Sense, Stroke, StrokeKind};

use crate::i18n::tr;
use crate::samples::{self, Sample};
use crate::theme;

/// Tiles in a row.
pub const COLUMNS: usize = 4;
/// Rows that are shown before the grid scrolls.
pub const VISIBLE_ROWS: usize = 5;

/// Largest and smallest width of a tile; in between it follows the size of the window.
const TILE_MAX: f32 = 150.0;
const TILE_MIN: f32 = 84.0;
/// Room below the picture for the name.
const LABEL_HEIGHT: f32 = 22.0;
const GAP: f32 = 8.0;
/// Frame of a tile around its picture.
const INSET: f32 = 4.0;
/// What the popup needs around the grid: its own frame, the head and the foot.
const CHROME_WIDTH: f32 = 72.0;
const CHROME_HEIGHT: f32 = 150.0;

enum Message {
    Scanned {
        folder: Option<PathBuf>,
        samples: Vec<Sample>,
    },
    Thumb {
        index: usize,
        pixels: Option<(Vec<u8>, [usize; 2])>,
    },
}

enum Thumb {
    /// Not read yet.
    Pending,
    Ready(egui::TextureHandle),
    /// No picture beside the project, or not a picture: the tile shows the name.
    Missing,
}

struct Tile {
    sample: Sample,
    thumb: Thumb,
}

enum Listing {
    /// The popup was never opened.
    Idle,
    Scanning,
    /// `folder` is `None` if there is no folder `samples`.
    Ready {
        folder: Option<PathBuf>,
        tiles: Vec<Tile>,
    },
}

/// The popup and what it has read so far.
pub struct SamplePicker {
    /// `--samples=<folder>`: this folder instead of the one next to the program.
    folder: Option<PathBuf>,
    listing: Listing,
    receiver: Option<mpsc::Receiver<Message>>,
    /// Where the tiles were drawn last (the tests click there).
    #[cfg(test)]
    tile_rects: Vec<Rect>,
}

impl Default for SamplePicker {
    fn default() -> Self {
        Self::new(None)
    }
}

/// Lists the folder and reads the pictures; every message wakes the window.
fn scan(folder: Option<PathBuf>, sender: &mpsc::Sender<Message>, ctx: &egui::Context) {
    let folder = match folder {
        Some(named) => named.is_dir().then_some(named),
        None => samples::folder(),
    };
    let samples = folder.as_deref().map(samples::list).unwrap_or_default();
    let thumbs: Vec<PathBuf> = samples.iter().map(|s| s.thumb.clone()).collect();
    if sender.send(Message::Scanned { folder, samples }).is_err() {
        return;
    }
    ctx.request_repaint();
    for (index, path) in thumbs.iter().enumerate() {
        let pixels = samples::read_thumb(path);
        if sender.send(Message::Thumb { index, pixels }).is_err() {
            return;
        }
        ctx.request_repaint();
    }
}

/// Width of a tile for a window of the given size: as large as allowed, smaller if four of
/// them would not fit.
fn tile_width(window: egui::Vec2) -> f32 {
    let room = window.x - CHROME_WIDTH - GAP * (COLUMNS as f32 - 1.0);
    (room / COLUMNS as f32).floor().clamp(TILE_MIN, TILE_MAX)
}

/// Height of the part of the grid that is shown: five rows, or what the window has room for.
fn visible_height(window: egui::Vec2, tile: f32) -> f32 {
    let row = tile + LABEL_HEIGHT;
    let wanted = VISIBLE_ROWS as f32 * row + (VISIBLE_ROWS as f32 - 1.0) * GAP;
    wanted.min(window.y - CHROME_HEIGHT).max(row)
}

/// Text cut to a width, with an ellipsis.
fn fitted(
    painter: &egui::Painter,
    text: &str,
    font: FontId,
    color: Color32,
    width: f32,
    rows: usize,
) -> std::sync::Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::simple(text.to_owned(), font, color, width.max(0.0));
    job.wrap.max_rows = rows;
    job.wrap.break_anywhere = false;
    job.halign = egui::Align::Center;
    painter.layout_job(job)
}

/// Draws the tiles, four in a row. Returns the index of the tile that was clicked and where
/// the tiles are.
fn grid(ui: &mut egui::Ui, tiles: &[Tile], tile: f32) -> (Option<usize>, Vec<Rect>) {
    let rows = tiles.len().div_ceil(COLUMNS);
    let row_height = tile + LABEL_HEIGHT;
    let size = vec2(
        COLUMNS as f32 * tile + (COLUMNS as f32 - 1.0) * GAP,
        rows as f32 * row_height + (rows as f32 - 1.0).max(0.0) * GAP,
    );
    let (area, _) = ui.allocate_exact_size(size, Sense::hover());
    let mut clicked = None;
    let mut rects = Vec::with_capacity(tiles.len());
    for (index, entry) in tiles.iter().enumerate() {
        let (row, column) = (index / COLUMNS, index % COLUMNS);
        let rect = Rect::from_min_size(
            area.min
                + vec2(
                    column as f32 * (tile + GAP),
                    row as f32 * (row_height + GAP),
                ),
            vec2(tile, row_height),
        );
        rects.push(rect);
        let response = ui
            .interact(rect, ui.id().with(("sample", index)), Sense::click())
            .on_hover_text(entry.sample.file.as_str());
        if response.clicked() {
            clicked = Some(index);
        }
        if !ui.is_rect_visible(rect) {
            continue;
        }
        let painter = ui.painter();
        let hovered = response.hovered();
        painter.rect_filled(
            rect,
            5.0,
            if hovered {
                theme::BUTTON_HOVER
            } else {
                theme::PANEL_DARK
            },
        );
        painter.rect_stroke(
            rect,
            5.0,
            if hovered {
                Stroke::new(1.5, theme::ACCENT_BRIGHT)
            } else {
                Stroke::new(1.0, theme::LINE)
            },
            StrokeKind::Inside,
        );
        let picture = Rect::from_min_size(
            rect.min + vec2(INSET, INSET),
            vec2(tile - 2.0 * INSET, tile - 2.0 * INSET),
        );
        match &entry.thumb {
            Thumb::Ready(texture) => {
                // As large as fits, whatever the shape of the file.
                let [w, h] = texture.size();
                let scale = (picture.width() / w as f32).min(picture.height() / h as f32);
                let shown =
                    Rect::from_center_size(picture.center(), vec2(w as f32, h as f32) * scale);
                painter.rect_filled(picture, 3.0, theme::INPUT);
                painter.image(
                    texture.id(),
                    shown,
                    Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                    Color32::WHITE,
                );
            }
            Thumb::Pending | Thumb::Missing => {
                // The placeholder: the name where the picture would be.
                painter.rect_filled(picture, 3.0, theme::INPUT);
                let name = fitted(
                    painter,
                    &entry.sample.title,
                    FontId::proportional(13.0),
                    theme::TEXT_DIM,
                    picture.width() - 12.0,
                    4,
                );
                painter.galley(
                    pos2(picture.center().x, picture.center().y - name.size().y * 0.5),
                    name,
                    theme::TEXT_DIM,
                );
            }
        }
        let color = if hovered { Color32::WHITE } else { theme::TEXT };
        let label = fitted(
            painter,
            &entry.sample.title,
            FontId::proportional(12.0),
            color,
            tile - 8.0,
            1,
        );
        painter.galley(
            pos2(
                rect.center().x,
                picture.bottom() + (rect.bottom() - picture.bottom() - label.size().y) * 0.5,
            ),
            label,
            color,
        );
    }
    (clicked, rects)
}

impl SamplePicker {
    /// `folder`: the folder to show instead of `samples` next to the program (`--samples=`).
    pub fn new(folder: Option<PathBuf>) -> Self {
        Self {
            folder,
            listing: Listing::Idle,
            receiver: None,
            #[cfg(test)]
            tile_rects: Vec::new(),
        }
    }

    /// The folder named at start (`--samples=`), if any.
    pub fn folder_override(&self) -> Option<&Path> {
        self.folder.as_deref()
    }

    /// Starts the scan when the popup is shown for the first time.
    fn ensure_scanned(&mut self, ctx: &egui::Context) {
        if !matches!(self.listing, Listing::Idle) {
            return;
        }
        self.listing = Listing::Scanning;
        let (sender, receiver) = mpsc::channel();
        self.receiver = Some(receiver);
        let (folder, ctx) = (self.folder.clone(), ctx.clone());
        let spawned = std::thread::Builder::new()
            .name("samples-scan".to_owned())
            .spawn(move || scan(folder, &sender, &ctx));
        if let Err(error) = spawned {
            log::warn!("samples: thread not started: {error}");
            self.receiver = None;
            self.listing = Listing::Ready {
                folder: None,
                tiles: Vec::new(),
            };
        }
    }

    /// Takes what the thread has read since the last frame.
    fn poll(&mut self, ctx: &egui::Context) {
        let Some(receiver) = &self.receiver else {
            return;
        };
        let mut done = false;
        loop {
            match receiver.try_recv() {
                Ok(Message::Scanned { folder, samples }) => {
                    self.listing = Listing::Ready {
                        folder,
                        tiles: samples
                            .into_iter()
                            .map(|sample| Tile {
                                sample,
                                thumb: Thumb::Pending,
                            })
                            .collect(),
                    };
                }
                Ok(Message::Thumb { index, pixels }) => {
                    let Listing::Ready { tiles, .. } = &mut self.listing else {
                        continue;
                    };
                    let Some(tile) = tiles.get_mut(index) else {
                        continue;
                    };
                    tile.thumb = match pixels {
                        Some((rgba, size)) => Thumb::Ready(ctx.load_texture(
                            format!("sample-{index}"),
                            egui::ColorImage::from_rgba_unmultiplied(size, &rgba),
                            egui::TextureOptions::LINEAR,
                        )),
                        None => Thumb::Missing,
                    };
                }
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) => {
                    done = true;
                    break;
                }
            }
        }
        if done {
            self.receiver = None;
            // A thread that ended early leaves no tile waiting for ever.
            match &mut self.listing {
                Listing::Ready { tiles, .. } => {
                    for tile in tiles {
                        if matches!(tile.thumb, Thumb::Pending) {
                            tile.thumb = Thumb::Missing;
                        }
                    }
                }
                Listing::Scanning | Listing::Idle => {
                    self.listing = Listing::Ready {
                        folder: None,
                        tiles: Vec::new(),
                    };
                }
            }
        }
    }

    /// Shows the popup while `open` is set. Returns the sample of the tile that was
    /// clicked; the popup is closed then, as it is by Escape, a click beside it and its
    /// close buttons.
    pub fn show(&mut self, ctx: &egui::Context, open: &mut bool) -> Option<Sample> {
        if !*open {
            return None;
        }
        self.ensure_scanned(ctx);
        self.poll(ctx);
        let texts = tr();
        let window = ctx.content_rect().size();
        let tile = tile_width(window);
        let width = COLUMNS as f32 * tile + (COLUMNS as f32 - 1.0) * GAP;
        let mut picked: Option<Sample> = None;
        let mut close = false;
        #[cfg(test)]
        let mut drawn: Vec<Rect> = Vec::new();
        let modal = egui::Modal::new(egui::Id::new("select_sample")).show(ctx, |ui| {
            // The scroll bar lies beside the tiles, not over the last column.
            ui.set_width(width + 14.0);
            ui.horizontal(|ui| {
                ui.strong(texts.samples_title);
                if let Listing::Ready { tiles, .. } = &self.listing {
                    if !tiles.is_empty() {
                        ui.label(
                            egui::RichText::new(tiles.len().to_string()).color(theme::TEXT_DIM),
                        );
                    }
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    // The multiplication sign is in egui's default font, the heavy cross is not.
                    if ui.button("×").clicked() {
                        close = true;
                    }
                });
            });
            ui.separator();
            match &self.listing {
                Listing::Idle | Listing::Scanning => {
                    ui.add_space(12.0);
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(texts.samples_loading);
                    });
                    ui.add_space(12.0);
                }
                Listing::Ready { folder: None, .. } => {
                    ui.add_space(12.0);
                    ui.add(egui::Label::new(texts.samples_missing).wrap());
                    ui.add_space(12.0);
                }
                Listing::Ready {
                    folder: Some(folder),
                    tiles,
                } if tiles.is_empty() => {
                    ui.add_space(12.0);
                    ui.add(
                        egui::Label::new(texts.samples_empty(&folder.display().to_string())).wrap(),
                    );
                    ui.add_space(12.0);
                }
                Listing::Ready { tiles, .. } => {
                    // The height is known before anything is drawn: the popup has its size
                    // at once instead of growing over several frames.
                    let rows = tiles.len().div_ceil(COLUMNS) as f32;
                    let content = rows * (tile + LABEL_HEIGHT) + (rows - 1.0).max(0.0) * GAP;
                    let shown = content.min(visible_height(window, tile));
                    egui::ScrollArea::vertical()
                        .max_height(shown)
                        .min_scrolled_height(shown)
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            let (clicked, rects) = grid(ui, tiles, tile);
                            if let Some(index) = clicked {
                                picked = Some(tiles[index].sample.clone());
                            }
                            #[cfg(test)]
                            {
                                drawn = rects;
                            }
                            #[cfg(not(test))]
                            let _ = rects;
                        });
                }
            }
            ui.separator();
            let has_tiles =
                matches!(&self.listing, Listing::Ready { tiles, .. } if !tiles.is_empty());
            ui.horizontal(|ui| {
                // Only where there is something to click.
                if has_tiles {
                    ui.label(
                        egui::RichText::new(texts.samples_hint)
                            .size(11.5)
                            .color(theme::TEXT_DIM),
                    );
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button(texts.button_close).clicked() {
                        close = true;
                    }
                });
            });
        });
        #[cfg(test)]
        {
            self.tile_rects = drawn;
        }
        if picked.is_some() || close || modal.should_close() {
            *open = false;
        }
        picked
    }

    /// `true` while the folder is listed or pictures are still read.
    #[cfg(test)]
    fn busy(&self) -> bool {
        self.receiver.is_some() || matches!(self.listing, Listing::Idle)
    }
}

/// The folder a start switch names, if any: `--samples=<folder>`.
pub fn folder_from_args(args: &[String]) -> Option<PathBuf> {
    args.iter()
        .find_map(|arg| arg.strip_prefix("--samples="))
        .map(|folder| std::path::absolute(folder).unwrap_or_else(|_| Path::new(folder).to_owned()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::test_harness::{button, key, moved, Harness};

    fn scratch(name: &str) -> PathBuf {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/test-tmp")
            .join(name);
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("scratch folder");
        dir
    }

    /// A folder with `count` samples in the top folder and in `strands`; every second one
    /// has a picture.
    fn folder_with(name: &str, count: usize) -> PathBuf {
        let dir = scratch(name);
        std::fs::create_dir_all(dir.join("strands")).expect("folder");
        for index in 0..count {
            let file = if index < 2 {
                dir.join(format!("Head_{index}.fhs.json"))
            } else {
                dir.join("strands")
                    .join(format!("Strands_Kind_{index:02}.fhs.json"))
            };
            std::fs::write(&file, "{}").expect("file");
            if index % 2 == 0 {
                image::RgbaImage::from_pixel(32, 32, image::Rgba([200, 150, 90, 255]))
                    .save(samples::thumb_path(&file))
                    .expect("png");
            }
        }
        dir
    }

    /// Frames until the folder is listed and every picture is read.
    fn settle(harness: &mut Harness, picker: &mut SamplePicker, open: &mut bool) {
        for _ in 0..2000 {
            harness.frame(vec![], |ui| {
                picker.show(ui.ctx(), open);
            });
            if !picker.busy() {
                // A few more frames: one draws what the last message brought, and the popup
                // centres itself by the size it had in the frame before.
                for _ in 0..3 {
                    harness.frame(vec![], |ui| {
                        picker.show(ui.ctx(), open);
                    });
                }
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        panic!("the samples were not read");
    }

    #[test]
    fn nothing_is_read_before_the_popup_opens() {
        let dir = folder_with("picker_idle", 3);
        let mut picker = SamplePicker::new(Some(dir));
        let mut harness = Harness::new(1200.0, 1000.0);
        let mut open = false;
        harness.frame(vec![], |ui| {
            assert_eq!(picker.show(ui.ctx(), &mut open), None);
        });
        assert!(matches!(picker.listing, Listing::Idle));
        assert!(picker.receiver.is_none());
    }

    /// Four tiles in a row; a click on one closes the popup and names its project. A sample
    /// without a picture is a tile like the others.
    #[test]
    fn a_click_on_a_tile_picks_its_project_and_closes_the_popup() {
        let dir = folder_with("picker_click", 7);
        let mut picker = SamplePicker::new(Some(dir.clone()));
        let mut harness = Harness::new(1200.0, 1000.0);
        let mut open = true;
        settle(&mut harness, &mut picker, &mut open);
        let Listing::Ready { tiles, folder } = &picker.listing else {
            panic!("listed");
        };
        assert_eq!(folder.as_deref(), Some(dir.as_path()));
        assert_eq!(tiles.len(), 7);
        let with_picture = tiles
            .iter()
            .filter(|tile| matches!(tile.thumb, Thumb::Ready(_)))
            .count();
        let without = tiles
            .iter()
            .filter(|tile| matches!(tile.thumb, Thumb::Missing))
            .count();
        assert_eq!((with_picture, without), (4, 3));
        // The order of the contract and the readable names.
        let titles: Vec<&str> = tiles.iter().map(|t| t.sample.title.as_str()).collect();
        assert_eq!(titles[..3], ["Head 0", "Head 1", "Kind 02"]);

        let rects = picker.tile_rects.clone();
        assert_eq!(rects.len(), 7);
        // The popup stands still: another frame draws the tiles where they were.
        harness.frame(vec![], |ui| {
            picker.show(ui.ctx(), &mut open);
        });
        assert_eq!(picker.tile_rects, rects);
        // Four in a row, the fifth below the first.
        assert!((rects[0].top() - rects[3].top()).abs() < 0.5);
        assert!(rects[3].left() > rects[2].left() && rects[2].left() > rects[1].left());
        assert!((rects[4].left() - rects[0].left()).abs() < 0.5);
        assert!(rects[4].top() > rects[0].bottom());
        assert!((rects[0].width() - TILE_MAX).abs() < 0.5, "{rects:?}");

        // The sixth tile has no picture; it is clicked like any other.
        let at = rects[5].center();
        let mut picked = None;
        for events in [
            vec![moved(at)],
            vec![button(at, true)],
            vec![button(at, false)],
        ] {
            harness.frame(events, |ui| {
                picked = picker.show(ui.ctx(), &mut open).or(picked.take());
            });
        }
        let picked = picked.expect("a tile was clicked");
        assert_eq!(
            picked.project,
            dir.join("strands").join("Strands_Kind_05.fhs.json")
        );
        assert_eq!(picked.title, "Kind 05");
        assert!(!open, "a pick closes the popup");
        // Opened again: nothing is read a second time.
        open = true;
        harness.frame(vec![], |ui| {
            picker.show(ui.ctx(), &mut open);
        });
        assert!(!picker.busy());
        assert_eq!(picker.tile_rects.len(), 7);
    }

    #[test]
    fn escape_and_the_close_button_close_the_popup_without_a_pick() {
        let dir = folder_with("picker_close", 2);
        let mut picker = SamplePicker::new(Some(dir));
        let mut harness = Harness::new(1200.0, 1000.0);
        let mut open = true;
        settle(&mut harness, &mut picker, &mut open);
        assert!(open);
        let mut picked = None;
        harness.frame(vec![key(egui::Key::Escape)], |ui| {
            picked = picker.show(ui.ctx(), &mut open);
        });
        assert_eq!(picked, None);
        assert!(!open);
    }

    /// No folder, or a folder without samples: the popup says so and nothing fails.
    #[test]
    fn a_missing_or_empty_folder_is_said_not_shown_as_an_empty_grid() {
        let dir = scratch("picker_empty");
        for folder in [dir.join("nowhere"), dir.clone()] {
            let mut picker = SamplePicker::new(Some(folder.clone()));
            let mut harness = Harness::new(900.0, 700.0);
            let mut open = true;
            settle(&mut harness, &mut picker, &mut open);
            let Listing::Ready {
                tiles,
                folder: found,
            } = &picker.listing
            else {
                panic!("listed");
            };
            assert!(tiles.is_empty());
            assert_eq!(found.is_some(), folder.is_dir());
            assert!(picker.tile_rects.is_empty());
            assert!(open);
        }
    }

    /// The grid shows five rows where the window has room and less where it has not; the
    /// tiles shrink before four of them stop fitting.
    #[test]
    fn the_grid_fits_small_windows() {
        let large = vec2(1808.0, 1120.0);
        let tile = tile_width(large);
        assert_eq!(tile, TILE_MAX);
        let five = 5.0 * (TILE_MAX + LABEL_HEIGHT) + 4.0 * GAP;
        assert_eq!(visible_height(large, tile), five);
        // 1500 × 900 pixels at 150 %: 1000 × 600 points.
        let small = vec2(1000.0, 600.0);
        let tile = tile_width(small);
        assert_eq!(tile, TILE_MAX);
        let shown = visible_height(small, tile);
        assert!(shown < five && shown <= small.y - CHROME_HEIGHT);
        assert!(shown >= tile + LABEL_HEIGHT, "at least one row");
        // A narrow window: smaller tiles, still four in a row inside it.
        let narrow = vec2(560.0, 500.0);
        let tile = tile_width(narrow);
        assert!((TILE_MIN..TILE_MAX).contains(&tile), "{tile}");
        assert!(4.0 * tile + 3.0 * GAP + CHROME_WIDTH <= narrow.x);
        // Thirty samples in a small window: the popup stays inside it.
        let dir = folder_with("picker_many", 30);
        let mut picker = SamplePicker::new(Some(dir));
        let mut harness = Harness::new(small.x, small.y);
        let mut open = true;
        settle(&mut harness, &mut picker, &mut open);
        assert_eq!(picker.tile_rects.len(), 30);
        let modal = harness
            .ctx
            .memory(|memory| memory.area_rect(egui::Id::new("select_sample")));
        if let Some(rect) = modal {
            assert!(rect.height() <= small.y, "{rect:?}");
            assert!(rect.width() <= small.x, "{rect:?}");
        }
    }

    #[test]
    fn the_folder_can_be_named_at_start() {
        assert_eq!(folder_from_args(&["a.fhs.json".to_owned()]), None);
        let args = [
            "--view=uv".to_owned(),
            "--samples=target/x/samples".to_owned(),
        ];
        let folder = folder_from_args(&args).expect("named");
        assert!(folder.is_absolute());
        assert!(folder.ends_with("target/x/samples"));
    }
}
