//! Outlines, handles, gizmos and labels of the UV work area (`UV-10`), drawn with egui over
//! the strand layer. Colours and line widths are those of `drawUV`, `drawSpline` and
//! `handles` in the mockup.

use egui::{Align2, Color32, FontId, Pos2, Shape, Stroke};
use fhs_core::geom::{self, BoxFrame, Edge, Vec2, ROOT_ARROWS};
use fhs_core::pick;
use fhs_core::snap::Guide;
use fhs_core::{Card, NodeKind, NodeRef};

use super::gesture::{Gestures, HoverEdge};
use crate::session::{Mode, Session, Tool};
use crate::theme;

const CARD_IDLE: Color32 = Color32::from_rgb(0x2b, 0x6f, 0x96);
const CARD_LABEL: Color32 = Color32::from_rgb(0x8d, 0x9a, 0xa3);
const CARD_LABEL_ACTIVE: Color32 = Color32::from_rgb(0x7f, 0xd4, 0xff);
const AXIS_X: Color32 = Color32::from_rgb(0xff, 0x5a, 0x5a);
const AXIS_Y: Color32 = Color32::from_rgb(0x7d, 0xdc, 0x5a);
const POINT_FILL: Color32 = Color32::from_rgb(0x1a, 0x1a, 0x1c);

/// Maps document units to the screen.
pub struct ToScreen {
    pub origin: Pos2,
    pub offset: egui::Vec2,
    pub scale: f32,
}

impl ToScreen {
    pub fn point(&self, p: Vec2) -> Pos2 {
        Pos2::new(
            self.origin.x + self.offset.x + p[0] as f32 * self.scale,
            self.origin.y + self.offset.y + p[1] as f32 * self.scale,
        )
    }

    /// One point on screen in document units.
    fn px(&self) -> f64 {
        1.0 / f64::from(self.scale)
    }
}

/// A box with a way to get from its own axes (origin at its centre, document scale) to
/// the document: a card, a strand box inside a card, or the common frame of several cards.
struct BoxOnScreen<'a> {
    frame: BoxFrame,
    /// The card a strand box lives in.
    card: Option<&'a Card>,
}

impl BoxOnScreen<'_> {
    fn doc(&self, x: f64, y: f64) -> Vec2 {
        let d = self.frame.delta_to_parent(x, y);
        let p = [self.frame.cx + d[0], self.frame.cy + d[1]];
        match self.card {
            Some(card) => card.frame().local_units_to_parent(p),
            None => p,
        }
    }

    fn corners(&self, to: &ToScreen) -> Vec<Pos2> {
        let (hw, hh) = (self.frame.w / 2.0, self.frame.h / 2.0);
        [(-hw, -hh), (hw, -hh), (hw, hh), (-hw, hh)]
            .into_iter()
            .map(|(x, y)| to.point(self.doc(x, y)))
            .collect()
    }

    /// A small rectangle in the axes of the box, centred at `(x, y)`.
    fn quad(&self, to: &ToScreen, x: f64, y: f64, half_w: f64, half_h: f64) -> Vec<Pos2> {
        [
            (-half_w, -half_h),
            (half_w, -half_h),
            (half_w, half_h),
            (-half_w, half_h),
        ]
        .into_iter()
        .map(|(dx, dy)| to.point(self.doc(x + dx, y + dy)))
        .collect()
    }
}

fn dashed(painter: &egui::Painter, points: &[Pos2], stroke: Stroke) {
    let mut closed = points.to_vec();
    if let Some(first) = points.first() {
        closed.push(*first);
    }
    painter.extend(Shape::dashed_line(&closed, stroke, 6.0, 4.0));
}

/// Handles of the Edit tool (bars on the edges) and the Scale tool (squares on the corners).
fn handles(
    painter: &egui::Painter,
    to: &ToScreen,
    b: &BoxOnScreen<'_>,
    tool: Tool,
    color: Color32,
    hover: Option<Edge>,
) {
    let px = to.px();
    let (hw, hh) = (b.frame.w / 2.0, b.frame.h / 2.0);
    match tool {
        Tool::Edit => {
            let size = 5.0 * px;
            for edge in Edge::ALL {
                let [lx, ly] = edge.dir();
                let fill = if hover == Some(edge) {
                    Color32::WHITE
                } else {
                    color
                };
                let (half_w, half_h) = if edge.is_lateral() {
                    (size * 0.6, size * 2.4)
                } else {
                    (size * 2.4, size * 0.6)
                };
                let quad = b.quad(to, lx * hw, ly * hh, half_w, half_h);
                painter.add(Shape::convex_polygon(quad, fill, Stroke::NONE));
            }
        }
        Tool::Scale => {
            let size = 4.0 * px;
            for (u, v) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
                let quad = b.quad(to, u * hw, v * hh, size, size);
                painter.add(Shape::convex_polygon(quad, color, Stroke::NONE));
            }
        }
        _ => {}
    }
}

fn hover_for(hover: &Option<HoverEdge>, id: Option<&str>) -> Option<Edge> {
    hover
        .as_ref()
        .filter(|h| h.id.as_deref() == id)
        .map(|h| h.edge)
}

/// A custom spline: the curve with an arrow at its tip; for the primary spline in spline
/// mode also its points and tangent handles.
fn spline(
    painter: &egui::Painter,
    to: &ToScreen,
    card: &Card,
    sp: &fhs_core::CustomSpline,
    session: &Session,
    selected: bool,
    primary: bool,
) {
    let samples = pick::sample_spline(card, sp);
    let points: Vec<Pos2> = super::gesture::spline_polyline(card, &samples)
        .into_iter()
        .map(|p| to.point(p))
        .collect();
    let n = points.len();
    if n < 2 {
        return;
    }
    let active = session.mode == Mode::Spline;
    let (width, color) = if selected {
        (2.2, theme::CUSTOM_SPLINE)
    } else if active {
        (1.5, theme::CUSTOM_SPLINE.gamma_multiply(0.69))
    } else {
        (1.0, theme::CUSTOM_SPLINE.gamma_multiply(0.38))
    };
    let (end, before) = (points[n - 1], points[n - 2]);
    painter.add(Shape::line(points, Stroke::new(width, color)));
    let direction = (end - before).normalized();
    let side = egui::vec2(-direction.y, direction.x);
    painter.add(Shape::convex_polygon(
        vec![end + direction * 8.0, end + side * 4.4, end - side * 4.4],
        color,
        Stroke::NONE,
    ));
    if !primary || !active {
        return;
    }
    let frame = card.frame();
    let at = |x: f64, y: f64| to.point(frame.local_units_to_parent([x, y]));
    let count = sp.pts.len();
    for (i, q) in sp.pts.iter().enumerate() {
        let (x, y) = (q.u * card.w, q.v * card.h);
        let centre = at(x, y);
        let handle_stroke = Stroke::new(1.0, Color32::from_white_alpha(0xb0));
        for (hu, hv, shown) in [(q.ou, q.ov, i + 1 < count), (q.iu, q.iv, i > 0)] {
            if !shown || (hu == 0.0 && hv == 0.0) {
                continue;
            }
            let end = at(x + hu * card.w, y + hv * card.h);
            painter.line_segment([centre, end], handle_stroke);
            painter.circle_filled(end, 3.4, Color32::WHITE);
        }
        let point_selected = session.pts.contains(&i);
        let half = if point_selected { 5.5 } else { 4.2 };
        let rect = egui::Rect::from_center_size(centre, egui::vec2(half * 2.0, half * 2.0));
        painter.rect_filled(
            rect,
            0.0,
            if point_selected {
                Color32::WHITE
            } else {
                POINT_FILL
            },
        );
        painter.rect_stroke(
            rect,
            0.0,
            Stroke::new(1.7, theme::CUSTOM_SPLINE),
            egui::StrokeKind::Middle,
        );
    }
}

/// Small arrow for the root direction of a card (index into `ROOT_ARROWS`: 0 = up,
/// clockwise in steps of 45°). Painted, because not every arrow is in egui's fonts.
pub fn root_arrow(painter: &egui::Painter, centre: Pos2, direction: usize, color: Color32) {
    let angle = (direction % ROOT_ARROWS.len()) as f32 * std::f32::consts::FRAC_PI_4;
    let forward = egui::vec2(angle.sin(), -angle.cos());
    let side = egui::vec2(-forward.y, forward.x);
    let (tip, tail) = (centre + forward * 4.5, centre - forward * 4.5);
    let stroke = Stroke::new(1.3, color);
    painter.line_segment([tail, tip], stroke);
    painter.line_segment([tip, tip - forward * 3.4 + side * 2.8], stroke);
    painter.line_segment([tip, tip - forward * 3.4 - side * 2.8], stroke);
}

/// Everything the overlay needs besides the session.
pub struct Overlay<'a> {
    pub to: &'a ToScreen,
    pub gestures: &'a Gestures,
    /// Entry a dragged preset would land on.
    pub drop_target: Option<&'a NodeRef>,
    pub mirrored_text: &'a str,
}

/// Cards, strands, custom splines, handles, gizmo and snap lines.
pub fn outlines(painter: &egui::Painter, session: &Session, overlay: &Overlay<'_>) {
    let to = overlay.to;
    let project = session.material();
    let selected_cards = session.sel.ids_of(NodeKind::Card);
    let parent_cards = session.sel_cards();
    let selected_strands = session.sel_strands();
    let primary_spline = session.prim_spline();
    let group = session.mode == Mode::Card
        && matches!(session.tool, Tool::Edit | Tool::Scale)
        && selected_cards.len() > 1;
    let drop = overlay.drop_target;
    let dropped_on = |kind: NodeKind, id: &str| drop.is_some_and(|t| t.kind == kind && t.id == id);

    for card in project.cards.iter().filter(|c| c.visible) {
        let on = selected_cards.contains(&card.id);
        let parent = parent_cards.contains(&card.id);
        let card_box = BoxOnScreen {
            frame: card.frame(),
            card: None,
        };
        let corners = card_box.corners(to);
        let (width, color) = if on {
            (2.4, theme::CARD)
        } else if parent {
            (1.5, theme::CARD)
        } else {
            (1.0, CARD_IDLE)
        };
        painter.add(Shape::closed_line(
            corners.clone(),
            Stroke::new(width, color),
        ));
        if dropped_on(NodeKind::Card, &card.id) {
            dashed(painter, &corners, Stroke::new(2.0, Color32::WHITE));
        }
        for sp in card.splines.iter().filter(|s| s.visible) {
            spline(
                painter,
                to,
                card,
                sp,
                session,
                session.sel.contains(NodeKind::Spline, &sp.id),
                primary_spline.as_deref() == Some(sp.id.as_str()),
            );
        }
        match session.mode {
            Mode::Card => {
                if on && !group {
                    let hover = hover_for(&overlay.gestures.hover_edge, Some(&card.id));
                    handles(painter, to, &card_box, session.tool, theme::CARD, hover);
                }
            }
            Mode::Strand => {
                let style = |id: &str| {
                    let selected = selected_strands.iter().any(|s| s == id);
                    let highlighted = dropped_on(NodeKind::Strand, id);
                    let color = if highlighted {
                        Color32::WHITE
                    } else if selected {
                        theme::STRAND
                    } else {
                        theme::STRAND.gamma_multiply(0.4)
                    };
                    let width = if selected || highlighted { 2.2 } else { 1.0 };
                    (selected, Stroke::new(width, color))
                };
                for strand in card.strands.iter().filter(|s| s.visible) {
                    let (selected, stroke) = style(&strand.id);
                    let strand_box = BoxOnScreen {
                        frame: geom::strand_box(card, strand),
                        card: Some(card),
                    };
                    painter.add(Shape::closed_line(strand_box.corners(to), stroke));
                    if selected && session.sel.is(NodeKind::Strand) {
                        let hover = hover_for(&overlay.gestures.hover_edge, Some(&strand.id));
                        handles(painter, to, &strand_box, session.tool, stroke.color, hover);
                    }
                }
                let frame = card.frame();
                for sp in card.splines.iter().filter(|s| s.visible) {
                    let samples = pick::sample_spline(card, sp);
                    for strand in sp.strands.iter().filter(|s| s.visible) {
                        let (_, stroke) = style(&strand.id);
                        let outline: Vec<Pos2> = samples
                            .strand_outline(card.w, strand)
                            .into_iter()
                            .map(|p| to.point(frame.local_units_to_parent(p)))
                            .collect();
                        painter.add(Shape::closed_line(outline, stroke));
                    }
                }
            }
            Mode::Spline => {}
        }
    }

    if group {
        let frames: Vec<BoxFrame> = selected_cards
            .iter()
            .filter_map(|id| project.card(id))
            .map(Card::frame)
            .collect();
        let group_box = BoxOnScreen {
            frame: geom::group_box_of_frames(&frames),
            card: None,
        };
        dashed(
            painter,
            &group_box.corners(to),
            Stroke::new(1.3, theme::CARD),
        );
        let hover = hover_for(&overlay.gestures.hover_edge, None);
        handles(painter, to, &group_box, session.tool, theme::CARD, hover);
    }

    gizmo(painter, session, to);

    let [doc_w, doc_h] = project.size();
    let guide_stroke = Stroke::new(1.2, Color32::WHITE);
    for guide in &overlay.gestures.guides {
        let (a, b) = match *guide {
            Guide::X(x) => ([x, -0.2], [x, doc_h + 0.2]),
            Guide::Y(y) => ([-0.2, y], [doc_w + 0.2, y]),
        };
        painter.extend(Shape::dashed_line(
            &[to.point(a), to.point(b)],
            guide_stroke,
            6.0,
            4.0,
        ));
    }
}

/// Gizmo of the primary selected card or strand: axes for Location, a ring for Rotation.
fn gizmo(painter: &egui::Painter, session: &Session, to: &ToScreen) {
    let project = session.material();
    let Some(id) = session.sel.ids.last() else {
        return;
    };
    let (frame, card, on_spline) = match session.sel.kind {
        Some(NodeKind::Card) => match project.card(id).filter(|c| c.visible) {
            Some(card) => (card.frame(), None, false),
            None => return,
        },
        Some(NodeKind::Strand) => {
            let Some(loc) = project.find_strand(id) else {
                return;
            };
            let card = &project.cards[loc.card];
            let strand = project.strand_at(loc);
            let spline = loc.spline.map(|i| &card.splines[i]);
            if !card.visible || !strand.visible || spline.is_some_and(|s| !s.visible) {
                return;
            }
            match spline {
                None => (geom::strand_box(card, strand), Some(card), false),
                Some(sp) => {
                    let outline = pick::sample_spline(card, sp).strand_outline(card.w, strand);
                    let frame = geom::Aabb::from_points(outline).to_frame();
                    (frame, Some(card), true)
                }
            }
        }
        _ => return,
    };
    let on_screen = BoxOnScreen { frame, card };
    let centre = to.point(on_screen.doc(0.0, 0.0));
    match session.tool {
        Tool::Move => {
            let length = 44.0;
            painter.line_segment(
                [centre, centre + egui::vec2(length, 0.0)],
                Stroke::new(2.0, AXIS_X),
            );
            painter.line_segment(
                [centre, centre - egui::vec2(0.0, length)],
                Stroke::new(2.0, AXIS_Y),
            );
            painter.rect_filled(
                egui::Rect::from_center_size(centre, egui::vec2(8.0, 8.0)),
                0.0,
                Color32::WHITE,
            );
        }
        Tool::Rotate if !on_spline => {
            let radius = (frame.w.min(frame.h) * 0.5) as f32 * to.scale + 18.0;
            let stroke = Stroke::new(1.5, Color32::WHITE);
            painter.circle_stroke(centre, radius, stroke);
            // The spoke points to the root side.
            let root = to.point(on_screen.doc(0.0, -frame.h / 2.0));
            let direction = (root - centre).normalized();
            painter.line_segment([centre, centre + direction * radius], stroke);
        }
        _ => {}
    }
}

/// Name and root direction above every card (`UV-10`), in screen space.
pub fn card_labels(painter: &egui::Painter, session: &Session, overlay: &Overlay<'_>) {
    let parents = session.sel_cards();
    let font = FontId::proportional(11.0);
    for card in session.material().cards.iter().filter(|c| c.visible) {
        let frame = card.frame();
        let bounds = frame.aabb();
        let anchor = overlay.to.point([bounds.x0, bounds.y0]) + egui::vec2(2.0, -3.0);
        let color = if parents.contains(&card.id) {
            CARD_LABEL_ACTIVE
        } else {
            CARD_LABEL
        };
        let text = format!("{}  ·  Root", card.name);
        let rect = painter.text(anchor, Align2::LEFT_BOTTOM, text, font.clone(), color);
        let arrow = egui::pos2(rect.right() + 8.0, rect.center().y);
        root_arrow(painter, arrow, frame.root_direction(), color);
        if card.mirror {
            painter.text(
                egui::pos2(arrow.x + 8.0, anchor.y),
                Align2::LEFT_BOTTOM,
                format!("·  {}", overlay.mirrored_text),
                font.clone(),
                color,
            );
        }
    }
}

/// The marquee while it is being dragged; corners in points relative to the work area.
pub fn marquee(painter: &egui::Painter, origin: Pos2, a: Vec2, b: Vec2) {
    let rect = egui::Rect::from_two_pos(
        origin + egui::vec2(a[0] as f32, a[1] as f32),
        origin + egui::vec2(b[0] as f32, b[1] as f32),
    );
    painter.rect_filled(rect, 0.0, Color32::from_white_alpha(0x14));
    let corners = [
        rect.left_top(),
        rect.right_top(),
        rect.right_bottom(),
        rect.left_bottom(),
        rect.left_top(),
    ];
    painter.extend(Shape::dashed_line(
        &corners,
        Stroke::new(1.0, Color32::WHITE),
        4.0,
        3.0,
    ));
}

/// Colour of the rim that keeps overlays readable on the grey grounds (`DOC-4`).
const HALO: Color32 = Color32::from_rgba_premultiplied(0, 0, 0, 0xb4);

/// The dark rim of one overlay shape: the same shape, a little larger and dark, to be
/// painted underneath it. Outlines, handles and labels were designed for the dark ground;
/// with the rim white, yellow and light blue also read on mid and light grey.
pub fn halo(shape: &Shape) -> Shape {
    let wider = |width: f32| width + 2.4;
    match shape {
        Shape::Vec(shapes) => Shape::Vec(shapes.iter().map(halo).collect()),
        Shape::LineSegment { points, stroke } if stroke.width > 0.0 => Shape::LineSegment {
            points: *points,
            stroke: Stroke::new(wider(stroke.width), HALO),
        },
        Shape::Path(path) => {
            let mut rim = path.clone();
            let filled = path.fill != Color32::TRANSPARENT;
            if filled {
                rim.fill = HALO;
                rim.closed = true;
            }
            let width = if path.stroke.width > 0.0 {
                wider(path.stroke.width)
            } else {
                // A filled handle or arrow head without an outline of its own.
                2.4
            };
            rim.stroke = egui::epaint::PathStroke::new(width, HALO);
            Shape::Path(rim)
        }
        Shape::Circle(circle) => {
            let mut rim = *circle;
            if circle.fill != Color32::TRANSPARENT {
                rim.fill = HALO;
                rim.radius += 1.4;
            }
            if circle.stroke.width > 0.0 {
                rim.stroke = Stroke::new(wider(circle.stroke.width), HALO);
            }
            Shape::Circle(rim)
        }
        Shape::Rect(rect) => {
            let mut rim = rect.clone();
            if rect.fill != Color32::TRANSPARENT && rect.fill.a() > 0x40 {
                rim.fill = HALO;
                rim.rect = rect.rect.expand(1.4);
            } else {
                rim.fill = Color32::TRANSPARENT;
            }
            if rect.stroke.width > 0.0 {
                rim.stroke = Stroke::new(wider(rect.stroke.width), HALO);
            }
            Shape::Rect(rim)
        }
        Shape::Text(text) => {
            // A dark plate behind the text: light labels on light grey need more than a rim.
            let plate = text
                .galley
                .rect
                .translate(text.pos.to_vec2())
                .expand2(egui::vec2(3.0, 1.0));
            Shape::rect_filled(plate, 3.0, HALO)
        }
        _ => Shape::Noop,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_halo_is_the_same_shape_wider_and_dark() {
        let line = Shape::line_segment(
            [Pos2::new(0.0, 0.0), Pos2::new(10.0, 0.0)],
            Stroke::new(1.0, Color32::WHITE),
        );
        let Shape::LineSegment { points, stroke } = halo(&line) else {
            panic!("a line stays a line");
        };
        assert_eq!(points[1], Pos2::new(10.0, 0.0));
        assert!(stroke.width > 3.0 && stroke.color == HALO);

        // An outline keeps its points and gets no fill; a filled handle gets a dark body.
        let outline = Shape::closed_line(
            vec![Pos2::ZERO, Pos2::new(4.0, 0.0), Pos2::new(4.0, 4.0)],
            Stroke::new(2.0, Color32::YELLOW),
        );
        let Shape::Path(rim) = halo(&outline) else {
            panic!("a path stays a path");
        };
        assert_eq!(rim.points.len(), 3);
        assert_eq!(rim.fill, Color32::TRANSPARENT);
        assert!(rim.stroke.width > 4.0);
        let handle = Shape::convex_polygon(
            vec![Pos2::ZERO, Pos2::new(4.0, 0.0), Pos2::new(4.0, 4.0)],
            Color32::WHITE,
            Stroke::NONE,
        );
        let Shape::Path(rim) = halo(&handle) else {
            panic!("a path stays a path");
        };
        assert_eq!(rim.fill, HALO);
        assert!(rim.stroke.width > 2.0);

        // The faint fill of the marquee gets no dark body, only its outline counts.
        let marquee = Shape::rect_filled(
            egui::Rect::from_min_size(Pos2::ZERO, egui::vec2(10.0, 10.0)),
            0.0,
            Color32::from_white_alpha(0x14),
        );
        let Shape::Rect(rim) = halo(&marquee) else {
            panic!("a rectangle stays a rectangle");
        };
        assert_eq!(rim.fill, Color32::TRANSPARENT);
        // A label gets a dark plate that is a little larger than its text.
        let mut harness = crate::ui::test_harness::Harness::new(200.0, 100.0);
        let mut text = Shape::Noop;
        harness.frame(vec![], |ui| {
            let galley = ui.painter().layout_no_wrap(
                "Card_01".to_owned(),
                FontId::proportional(11.0),
                Color32::WHITE,
            );
            text = Shape::galley(Pos2::new(20.0, 30.0), galley, Color32::WHITE);
        });
        let Shape::Text(label) = &text else {
            panic!("a text");
        };
        let label_rect = label.galley.rect.translate(label.pos.to_vec2());
        let Shape::Rect(plate) = halo(&text) else {
            panic!("the rim of a text is a plate");
        };
        assert!(plate.rect.contains_rect(label_rect) && plate.fill == HALO);
        // Groups are followed, images and meshes are left alone.
        assert!(matches!(halo(&Shape::Vec(vec![line])), Shape::Vec(v) if v.len() == 1));
        assert!(matches!(halo(&Shape::Noop), Shape::Noop));
    }
}
