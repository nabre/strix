//! Painting the sheet: the view's coordinates, snap markers, grips, previews and ghosts, the
//! cursor, the drawing's primitives, the selection, and dashes cut to the visible area.

use super::{
    Align2, Anchor, CadEditor, Color32, Drawing, Entity, FontId, Grip, Kind, Num, Order, P, Pos2, Prim, Pt, Rect, Rendered, SelectOption, Shape,
    SnapKind, Stroke, Tool, arc_of, cad_dim_parts, circle_of, kernel, picked_path, placed_angle, placed_dim, pos2, tangent_line, vec2,
};

/// Screen ↔ drawing coordinates for the view in `rect`.
#[derive(Clone, Copy)]
pub(super) struct View {
    pub(super) rect: Rect,
    pub(super) center: Pt,
    pub(super) zoom: f64,
}

impl View {
    pub(super) fn to_screen(self, p: Pt) -> Pos2 {
        let c = self.rect.center();
        pos2(c.x + ((p.x - self.center.x) * self.zoom) as f32, c.y - ((p.y - self.center.y) * self.zoom) as f32)
    }
    pub(super) fn to_drawing(self, s: Pos2) -> Pt {
        let c = self.rect.center();
        Pt::new(self.center.x + f64::from(s.x - c.x) / self.zoom, self.center.y - f64::from(s.y - c.y) / self.zoom)
    }
}

/// A primitive's paper point (mm, y down) as a drawing point.
pub(super) fn paper_to_drawing(r: &Rendered, (x, y): (f64, f64)) -> Pt {
    let k = if r.scale > 0.0 { r.scale } else { 1.0 };
    Pt::new((x + r.origin.0) / k, (r.origin.1 - y) / k)
}

/// A grid step (1, 2 or 5 × 10ⁿ drawing units) at least 18 px apart.
pub(super) fn grid_step(zoom: f64) -> f64 {
    let raw = 18.0 / zoom.max(1e-9);
    let p = 10f64.powf(raw.log10().floor());
    [1.0, 2.0, 5.0, 10.0].iter().map(|m| m * p).find(|s| *s >= raw).unwrap_or(10.0 * p)
}

/// The marker of a snap kind at `s` (AutoCAD's symbols).
fn snap_marker(painter: &egui::Painter, s: Pos2, kind: SnapKind) {
    let mark = Stroke::new(1.8, Color32::from_rgb(0xD9, 0x77, 0x06));
    let h = 6.0;
    let sq = Rect::from_center_size(s, vec2(2.0 * h, 2.0 * h));
    match kind {
        SnapKind::End => {
            painter.rect_stroke(sq, 0.0, mark, egui::StrokeKind::Middle);
        }
        SnapKind::Mid => {
            painter.add(Shape::closed_line(vec![pos2(s.x, s.y - h), pos2(s.x + h, s.y + h * 0.8), pos2(s.x - h, s.y + h * 0.8)], mark));
        }
        SnapKind::Center => {
            painter.circle_stroke(s, h, mark);
        }
        SnapKind::Node => {
            painter.circle_stroke(s, h, mark);
            painter.line_segment([pos2(s.x - h * 0.7, s.y - h * 0.7), pos2(s.x + h * 0.7, s.y + h * 0.7)], mark);
            painter.line_segment([pos2(s.x - h * 0.7, s.y + h * 0.7), pos2(s.x + h * 0.7, s.y - h * 0.7)], mark);
        }
        SnapKind::Quadrant => {
            painter.add(Shape::closed_line(vec![pos2(s.x, s.y - h), pos2(s.x + h, s.y), pos2(s.x, s.y + h), pos2(s.x - h, s.y)], mark));
        }
        SnapKind::Intersection => {
            painter.line_segment([pos2(s.x - h, s.y - h), pos2(s.x + h, s.y + h)], mark);
            painter.line_segment([pos2(s.x - h, s.y + h), pos2(s.x + h, s.y - h)], mark);
        }
        SnapKind::Perpendicular => {
            painter.line_segment([pos2(s.x - h, s.y + h), pos2(s.x + h, s.y + h)], mark);
            painter.line_segment([pos2(s.x - h, s.y + h), pos2(s.x - h, s.y - h)], mark);
            painter.line_segment([pos2(s.x - h, s.y), pos2(s.x, s.y)], mark);
            painter.line_segment([pos2(s.x, s.y), pos2(s.x, s.y + h)], mark);
        }
        SnapKind::Tangent => {
            painter.circle_stroke(pos2(s.x, s.y + h * 0.3), h * 0.7, mark);
            painter.line_segment([pos2(s.x - h, s.y - h * 0.4), pos2(s.x + h, s.y - h * 0.4)], mark);
        }
        SnapKind::Nearest => {
            painter
                .add(Shape::closed_line(vec![pos2(s.x - h, s.y - h), pos2(s.x + h, s.y - h), pos2(s.x - h, s.y + h), pos2(s.x + h, s.y + h)], mark));
        }
        SnapKind::DimLine => {
            // A dimension line between two ticks, the point on it.
            painter.line_segment([pos2(s.x - h, s.y), pos2(s.x + h, s.y)], mark);
            painter.line_segment([pos2(s.x - h - 2.0, s.y + 3.0), pos2(s.x - h + 2.0, s.y - 3.0)], mark);
            painter.line_segment([pos2(s.x + h - 2.0, s.y + 3.0), pos2(s.x + h + 2.0, s.y - 3.0)], mark);
            painter.circle_filled(s, 2.0, mark.color);
        }
    }
}

/// A snap kind's name (the marker's label).
pub(super) fn snap_name(kind: SnapKind) -> &'static str {
    match kind {
        SnapKind::End => "Endpoint",
        SnapKind::Mid => "Midpoint",
        SnapKind::Center => "Centre",
        SnapKind::Node => "Node",
        SnapKind::Quadrant => "Quadrant",
        SnapKind::Intersection => "Intersection",
        SnapKind::Perpendicular => "Perpendicular",
        SnapKind::Tangent => "Tangent",
        SnapKind::Nearest => "Nearest",
        SnapKind::DimLine => "Dimension line",
    }
}

/// Grip squares: half side, and how near the pointer takes one, in screen points.
const GRIP_HALF: f32 = 4.0;
pub(super) const GRIP_HIT: f32 = 7.0;
/// Grips are shown for at most this many selected objects.
const MAX_GRIPPED: usize = 50;

/// The grips of the selection, with their screen points.
pub(super) fn shown_grips(ed: &CadEditor, view: View) -> Vec<(usize, Grip, Pt, Pos2)> {
    if ed.tool != Tool::Select || !ed.points.is_empty() || ed.selection.len() > MAX_GRIPPED {
        return Vec::new();
    }
    // A hatch's boundaries' grips with its own (a solid fill is reshaped by them), each once.
    let mut out: Vec<(usize, Grip, Pt, Pos2)> = Vec::new();
    for (i, g, p) in ed.selection.iter().flat_map(|&i| ed.drawing.grip_targets(i)) {
        if !out.iter().any(|o| o.0 == i && o.1 == g) {
            out.push((i, g, p, view.to_screen(p)));
        }
    }
    out
}

pub(super) fn rgb(c: [u8; 3]) -> Color32 {
    Color32::from_rgb(c[0], c[1], c[2])
}

/// The object a click would take, haloed (red when the click would remove it).
pub(super) fn paint_candidate(ed: &CadEditor, painter: &egui::Painter, view: View, e: &Entity, removing: bool) {
    let halo = if removing { Color32::from_rgba_unmultiplied(0xE1, 0x1D, 0x48, 90) } else { Color32::from_rgba_unmultiplied(0x10, 0xB9, 0x81, 90) };
    for line in ed.drawing.shape(e) {
        let screen: Vec<Pos2> = line.iter().map(|&p| view.to_screen(p)).collect();
        if let [only] = screen.as_slice() {
            painter.circle_filled(*only, 6.0, halo);
        } else {
            painter.add(Shape::line(screen, Stroke::new(7.0, halo)));
        }
    }
}

/// The linear dimension under `p` (within a few pixels), for Continue and Baseline to go on from.
pub(super) fn picked_dim(ed: &CadEditor, p: Pt) -> Option<usize> {
    let tol = 8.0 / ed.zoom.max(1e-9);
    ed.drawing.hits(p, tol).into_iter().find(|&i| matches!(ed.drawing.entities.get(i).map(|e| &e.kind), Some(Kind::Dim { .. })))
}

/// The object-picking tools, before the click at `p`: Trim's piece to take away (red), Extend's
/// stretch to add, the object Offset, Fillet, Chamfer or Match Properties would take (haloed,
/// with the first pick kept haloed) and the result Offset, Fillet or Chamfer would make (dashed).
pub(super) fn paint_pick_preview(ed: &CadEditor, painter: &egui::Painter, view: View, p: Pt, accent: Color32) {
    let screen = |line: &[Pt]| -> Vec<Pos2> { line.iter().map(|&q| view.to_screen(q)).collect() };
    let halo = |i: usize| {
        if let Some(e) = ed.drawing.entities.get(i) {
            paint_candidate(ed, painter, view, e, false);
        }
    };
    let pts = ed.points.as_slice();
    match ed.tool {
        Tool::Trim => {
            let Some(line) = picked_path(ed, p).and_then(|i| ed.drawing.trim_preview(i, p).ok()) else { return };
            let line = screen(&line);
            if line.len() > 1 {
                let red = Color32::from_rgb(0xE1, 0x1D, 0x48);
                painter.add(Shape::line(line.clone(), Stroke::new(7.0, Color32::from_rgba_unmultiplied(0xE1, 0x1D, 0x48, 90))));
                painter.extend(clipped_dashes(painter.clip_rect(), &line, Stroke::new(1.5, red), 5.0, 3.0));
            }
        }
        Tool::Extend => {
            let Some(i) = picked_path(ed, p) else { return };
            halo(i);
            if let Ok(line) = ed.drawing.extend_preview(i, p) {
                let line = screen(&line);
                if line.len() > 1 {
                    painter.add(Shape::line(line.clone(), Stroke::new(7.0, accent.gamma_multiply(0.35))));
                    painter.extend(clipped_dashes(painter.clip_rect(), &line, Stroke::new(1.5, accent), 5.0, 3.0));
                }
            }
        }
        Tool::Offset => match pts {
            [] => picked_path(ed, p).into_iter().for_each(halo),
            [first, ..] => {
                let Some((i, _)) = ed.drawing.nearest_path(*first) else { return };
                halo(i);
                if let Some(e) = ed.drawing.offset_entity(i, ed.offset_dist, p) {
                    paint_ghost_entity(ed, painter, view, &e, accent);
                }
            }
        },
        Tool::Fillet | Tool::Chamfer => match pts {
            [] => picked_path(ed, p).into_iter().for_each(halo),
            [first, ..] => {
                let Some(i) = picked_path(ed, *first) else { return };
                halo(i);
                let Some(j) = picked_path(ed, p) else { return };
                halo(j);
                let mut ghost = ed.drawing.clone();
                let made = if ed.tool == Tool::Fillet {
                    ghost.fillet(i, *first, j, p, ed.fillet_radius)
                } else {
                    ghost.chamfer(i, *first, j, p, ed.chamfer_dist, ed.chamfer_dist)
                };
                if made.is_ok() {
                    // What the edit changed or made, as it would become.
                    for e in ghost.entities.iter().filter(|g| !ed.drawing.entities.iter().any(|o| o == *g)) {
                        paint_ghost_entity(ed, painter, view, e, accent);
                    }
                }
            }
        },
        Tool::DimContinue | Tool::DimBaseline => match ed.chain_base {
            Some(i) => halo(i),
            None => picked_dim(ed, p).into_iter().for_each(halo),
        },
        Tool::MatchProp => {
            let tol = 8.0 / ed.zoom.max(1e-9);
            let source = pts.first().and_then(|&q| ed.drawing.hit(q, tol));
            source.into_iter().for_each(halo);
            if let Some(i) = ed.drawing.hit(p, tol).filter(|&i| ed.drawing.selectable(i) && Some(i) != source) {
                halo(i);
            }
        }
        _ => {}
    }
}

/// An object as an edit would make it: dashed in the accent colour.
fn paint_ghost_entity(ed: &CadEditor, painter: &egui::Painter, view: View, e: &Entity, accent: Color32) {
    for line in ed.drawing.shape(e) {
        let screen: Vec<Pos2> = line.iter().map(|&q| view.to_screen(q)).collect();
        if screen.len() > 1 {
            painter.add(clipped_dashes(painter.clip_rect(), &screen, Stroke::new(1.5, accent), 5.0, 3.0));
        }
    }
}

/// How far outside the visible area a dashed line is still drawn as given.
const DASH_MARGIN: f32 = 4096.0;

/// `a`–`b` cut to `rect` (Liang–Barsky); `None` when nothing of it is inside or a coordinate is
/// not a number.
pub(super) fn clip_segment(rect: Rect, a: Pos2, b: Pos2) -> Option<[Pos2; 2]> {
    if !(a.x.is_finite() && a.y.is_finite() && b.x.is_finite() && b.y.is_finite()) {
        return None;
    }
    let d = b - a;
    let (mut t0, mut t1) = (0.0f32, 1.0f32);
    for (p, q) in [(-d.x, a.x - rect.min.x), (d.x, rect.max.x - a.x), (-d.y, a.y - rect.min.y), (d.y, rect.max.y - a.y)] {
        if p == 0.0 {
            if q < 0.0 {
                return None;
            }
        } else {
            let r = q / p;
            if p < 0.0 {
                t0 = t0.max(r);
            } else {
                t1 = t1.min(r);
            }
        }
    }
    (t0 <= t1).then(|| [a + d * t0, a + d * t1])
}

/// `Shape::dashed_line` for a path that may reach far outside the visible area `clip`: zoomed in
/// on a detail, a guide or a selected object is millions of points long on screen, and a dash
/// every few points of it would take the memory (and, past what an `f32` can step along, never
/// end). Such a path is cut to what is near `clip` first, each stretch dashed on its own.
pub(crate) fn clipped_dashes(clip: Rect, path: &[Pos2], stroke: impl Into<Stroke>, dash: f32, gap: f32) -> Vec<Shape> {
    let near = clip.expand(DASH_MARGIN);
    let stroke = stroke.into();
    if !(near.min.x.is_finite() && near.min.y.is_finite() && near.max.x.is_finite() && near.max.y.is_finite()) {
        return Vec::new();
    }
    if path.iter().all(|p| near.contains(*p)) {
        return Shape::dashed_line(path, stroke, dash, gap);
    }
    path.windows(2)
        .filter_map(|w| match w {
            [a, b] => clip_segment(near, *a, *b),
            _ => None,
        })
        .flat_map(|piece| Shape::dashed_line(&piece, stroke, dash, gap))
        .collect()
}

/// The cursor at `s` tells the state, as in AutoCAD: idle, the crosshair with the pickbox; asking
/// for a point, the crosshair; asking for objects, the pickbox (in the accent over something
/// to pick). A snap shows its marker and name.
pub(super) fn paint_cursor(
    ed: &CadEditor,
    painter: &egui::Painter,
    s: Pos2,
    selecting: bool,
    over_pick: bool,
    snapped: Option<(Pt, SnapKind)>,
    accent: Color32,
) {
    let hair = Stroke::new(1.0, Color32::from_gray(90));
    if !ed.picking || !selecting {
        painter.line_segment([pos2(s.x - 14.0, s.y), pos2(s.x + 14.0, s.y)], hair);
        painter.line_segment([pos2(s.x, s.y - 14.0), pos2(s.x, s.y + 14.0)], hair);
    }
    if selecting {
        let pick = if over_pick { Stroke::new(1.4, accent) } else { hair };
        painter.rect_stroke(Rect::from_center_size(s, vec2(8.0, 8.0)), 0.0, pick, egui::StrokeKind::Middle);
    }
    if let Some((_, kind)) = snapped {
        snap_marker(painter, s, kind);
        painter.text(
            pos2(s.x + 10.0, s.y - 10.0),
            Align2::LEFT_BOTTOM,
            tl!(snap_name(kind)),
            FontId::proportional(11.0),
            Color32::from_rgb(0xB4, 0x53, 0x09),
        );
    }
}

/// The selection as Move, Copy, Scale, Rotate or Mirror would leave it with `p` as the next
/// point (after the base point): dashed in the accent colour, as a hot grip's ghost, dimensions
/// with their distance's parts.
fn paint_transform_ghost(ed: &CadEditor, painter: &egui::Painter, view: View, p: Pt, accent: Color32) {
    let [base] = ed.points.as_slice() else { return };
    if ed.selection.is_empty() || ed.picking {
        return;
    }
    let d = p.minus(*base);
    let mut ghost = ed.drawing.clone();
    match ed.tool {
        Tool::Move | Tool::Copy => ghost.translate(&ed.selection, d),
        Tool::Scale => {
            let k = d.len();
            if !(k.is_finite() && k > 1e-9) {
                return;
            }
            ghost.transform(&ed.selection, &strix_cad::Affine::scaling(*base, k));
        }
        Tool::Rotate => {
            if d.len() <= 1e-9 {
                return;
            }
            ghost.transform(&ed.selection, &strix_cad::Affine::rotation(*base, kernel::deg(kernel::direction(d))));
        }
        Tool::Mirror => match strix_cad::Affine::mirror(*base, p) {
            Some(m) => ghost.transform(&ed.selection, &m),
            None => return,
        },
        _ => return,
    }
    let units = strix_cad::Units::of(&ghost);
    for e in ed.selection.iter().filter_map(|&i| ghost.entities.get(i)) {
        for line in ghost.shape(e) {
            let screen: Vec<Pos2> = line.iter().map(|&q| view.to_screen(q)).collect();
            if screen.len() > 1 {
                painter.add(clipped_dashes(painter.clip_rect(), &screen, Stroke::new(1.5, accent), 5.0, 3.0));
            }
        }
        if let Some(parts) = ghost.dim_parts(e) {
            cad_dim_parts::paint(painter, |q| view.to_screen(q), &parts, units);
        }
    }
}

/// What the next click would do: a hot grip's band and ghost, the rubber band from the last
/// point, and a selection window, lasso or polygon in progress. `p` is the point in the drawing,
/// `s` its place on the screen and `h` the pointer.
pub(super) fn paint_previews(ed: &CadEditor, painter: &egui::Painter, view: View, (p, s, h): (Pt, Pos2, Pos2), accent: Color32) {
    // A hot grip: the band from where it was, and the object as it would become.
    if let Some((i, g, from)) = ed.grip {
        let band = Stroke::new(1.2, accent);
        painter.line_segment([view.to_screen(from), s], band);
        let mut ghost = ed.drawing.clone();
        if ghost.move_grip(i, g, p)
            && let Some(e) = ghost.entities.get(i)
        {
            for line in ed.drawing.shape(e) {
                let screen: Vec<Pos2> = line.iter().map(|&q| view.to_screen(q)).collect();
                if screen.len() > 1 {
                    painter.add(clipped_dashes(painter.clip_rect(), &screen, Stroke::new(1.5, accent), 5.0, 3.0));
                }
            }
            // A dimension's distance as it would become, in its scaled and annotative parts.
            if let Some(parts) = ghost.dim_parts(e) {
                cad_dim_parts::paint(painter, |q| view.to_screen(q), &parts, strix_cad::Units::of(&ghost));
            }
        }
    }
    // Move, Copy, Scale, Rotate, Mirror after the base point: the selection as the next click
    // would leave it, following the pointer.
    paint_transform_ghost(ed, painter, view, p, accent);
    // A dimension being placed: as the next click would put it, with its distance's parts.
    let placing = match (ed.tool, ed.points.as_slice()) {
        (Tool::Dim(orient), &[a, b]) => Some(placed_dim(ed, orient, a, b, p)),
        (Tool::DimAngle, &[c, a, b]) => placed_angle(ed, c, a, b, p).ok(),
        _ => None,
    };
    if let Some(e) = placing.map(Entity::new) {
        for line in ed.drawing.shape(&e) {
            let screen: Vec<Pos2> = line.iter().map(|&q| view.to_screen(q)).collect();
            if screen.len() > 1 {
                painter.add(clipped_dashes(painter.clip_rect(), &screen, Stroke::new(1.5, accent), 5.0, 3.0));
            }
        }
        if let Some(parts) = ed.drawing.dim_parts(&e) {
            cad_dim_parts::paint(painter, |q| view.to_screen(q), &parts, strix_cad::Units::of(&ed.drawing));
        }
    }
    // Rubber band from the last point.
    if let Some(&last) = ed.points.last() {
        let band = Stroke::new(1.2, accent);
        let a = view.to_screen(last);
        match ed.tool {
            Tool::Rect | Tool::Stretch if ed.points.len() == 1 => {
                let r = Rect::from_two_pos(a, s);
                painter.rect_stroke(r, 0.0, band, egui::StrokeKind::Middle);
            }
            // The circle or line the next click would make.
            Tool::Circle(mode) => {
                let mut pts = ed.points.clone();
                pts.push(p);
                match circle_of(&ed.drawing, mode, &pts) {
                    Ok(Some((c, r))) => {
                        painter.circle_stroke(view.to_screen(c), (r * ed.zoom) as f32, band);
                    }
                    _ => {
                        painter.line_segment([a, s], band);
                    }
                }
            }
            // The arc the next click would make.
            Tool::Arc(mode) => {
                let mut pts = ed.points.clone();
                pts.push(p);
                match arc_of(mode, &pts) {
                    Ok(Some((c, r, start, end))) => {
                        let sweep = (end - start).rem_euclid(360.0);
                        let steps = 48usize;
                        let line: Vec<Pos2> = (0..=steps)
                            .map(|i| {
                                let a = (start + sweep * i as f64 / steps as f64).to_radians();
                                view.to_screen(Pt::new(c.x + r * a.cos(), c.y + r * a.sin()))
                            })
                            .collect();
                        painter.add(Shape::line(line, band));
                    }
                    _ => {
                        painter.line_segment([a, s], band);
                    }
                }
            }
            Tool::LineTan => {
                if let Ok((t1, t2)) = tangent_line(&ed.drawing, last, p) {
                    painter.line_segment([view.to_screen(t1), view.to_screen(t2)], band);
                }
            }
            _ => {
                painter.line_segment([a, s], band);
            }
        }
    }
    // A window (blue, whole objects) to the right; a crossing (green, dashed) to the left.
    let window_look = |crossing: bool| {
        if crossing {
            (Color32::from_rgba_unmultiplied(40, 160, 80, 30), Color32::from_rgb(0x16, 0xA3, 0x4A))
        } else {
            (Color32::from_rgba_unmultiplied(40, 90, 200, 30), Color32::from_rgb(0x25, 0x63, 0xEB))
        }
    };
    if let Some(w) = ed.win {
        let from = view.to_screen(w);
        let crossing = h.x < from.x;
        let (fill, edge) = window_look(crossing);
        let r = Rect::from_two_pos(from, h);
        painter.rect_filled(r, 0.0, fill);
        let corners = vec![r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom(), r.left_top()];
        if crossing {
            painter.add(clipped_dashes(painter.clip_rect(), &corners, Stroke::new(1.0, edge), 5.0, 3.0));
        } else {
            painter.add(Shape::line(corners, Stroke::new(1.0, edge)));
        }
    }
    if let Some(&first) = ed.lasso.first() {
        let crossing = ed.lasso.iter().find(|q| (q.x - first.x).abs() > 2.0).is_some_and(|q| q.x < first.x);
        let (_, edge) = window_look(crossing);
        let mut path = ed.lasso.clone();
        path.push(h);
        painter.add(Shape::closed_line(path, Stroke::new(1.0, edge)));
    }
    if let Some((mode, pts)) = &ed.poly {
        let mut path: Vec<Pos2> = pts.iter().map(|&q| view.to_screen(q)).collect();
        path.push(h);
        let (_, edge) = window_look(*mode == SelectOption::CPolygon);
        if *mode == SelectOption::Fence {
            painter.add(clipped_dashes(painter.clip_rect(), &path, Stroke::new(1.2, edge), 5.0, 3.0));
        } else {
            painter.add(Shape::closed_line(path, Stroke::new(1.2, edge)));
        }
    }
}

/// The sheet under the drawing: its grid, the picture's frame (the area outside shaded) and the
/// drawing as it renders.
pub(super) fn paint_sheet(ed: &CadEditor, painter: &egui::Painter, view: View, unit: Color32) {
    let rect = view.rect;
    // Grid.
    if ed.grid {
        let step = grid_step(ed.zoom);
        let a = view.to_drawing(rect.left_bottom());
        let b = view.to_drawing(rect.right_top());
        let light = Stroke::new(0.5, Color32::from_gray(232));
        let mut x = (a.x / step).floor() * step;
        for _ in 0..400 {
            if x > b.x {
                break;
            }
            let s = view.to_screen(Pt::new(x, 0.0)).x;
            painter.line_segment([pos2(s, rect.top()), pos2(s, rect.bottom())], light);
            x += step;
        }
        let mut y = (a.y / step).floor() * step;
        for _ in 0..400 {
            if y > b.y {
                break;
            }
            let s = view.to_screen(Pt::new(0.0, y)).y;
            painter.line_segment([pos2(rect.left(), s), pos2(rect.right(), s)], light);
            y += step;
        }
        let o = view.to_screen(Pt::default());
        painter.line_segment([pos2(o.x, rect.top()), pos2(o.x, rect.bottom())], Stroke::new(0.8, Color32::from_gray(205)));
        painter.line_segment([pos2(rect.left(), o.y), pos2(rect.right(), o.y)], Stroke::new(0.8, Color32::from_gray(205)));
    }
    // The picture's frame (the drawing's size with its padding); the area outside it shaded.
    if ed.frame {
        let a = view.to_screen(paper_to_drawing(&ed.rendered, (0.0, 0.0)));
        let b = view.to_screen(paper_to_drawing(&ed.rendered, ed.rendered.size));
        let frame = Rect::from_two_pos(a, b);
        let shade = Color32::from_rgba_unmultiplied(60, 60, 60, 26);
        for r in [
            Rect::from_min_max(rect.min, pos2(rect.max.x, frame.min.y.max(rect.min.y))),
            Rect::from_min_max(pos2(rect.min.x, frame.max.y.min(rect.max.y)), rect.max),
            Rect::from_min_max(pos2(rect.min.x, frame.min.y.max(rect.min.y)), pos2(frame.min.x.max(rect.min.x), frame.max.y.min(rect.max.y))),
            Rect::from_min_max(pos2(frame.max.x.min(rect.max.x), frame.min.y.max(rect.min.y)), pos2(rect.max.x, frame.max.y.min(rect.max.y))),
        ] {
            if r.is_positive() {
                painter.rect_filled(r, 0.0, shade);
            }
        }
        painter.rect_stroke(frame, 0.0, Stroke::new(1.0, Color32::from_gray(150)), egui::StrokeKind::Middle);
    }
    // The space where the drawing sits (its column's width, down to the page's bottom margin),
    // from the picture's top left: a dashed guide, not a limit.
    if let Some(sp) = ed.space.filter(|_| ed.frame) {
        let a = view.to_screen(paper_to_drawing(&ed.rendered, (0.0, 0.0)));
        let b = view.to_screen(paper_to_drawing(&ed.rendered, (sp.width, sp.height)));
        let r = Rect::from_two_pos(a, b);
        let guide = Stroke::new(1.0, Color32::from_rgb(0x3B, 0x82, 0xC4));
        let corners = [r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom(), r.left_top()];
        for w in corners.windows(2) {
            painter.extend(clipped_dashes(painter.clip_rect(), w, guide, 6.0, 4.0));
        }
        painter.text(r.right_top() + vec2(-4.0, 4.0), Align2::RIGHT_TOP, tl!("Space here"), FontId::proportional(11.0), guide.color);
    }
    // The underlay, under the drawing.
    if let Some((_, r)) = &ed.underlay {
        paint_prims(r, ed.zoom, painter, view, unit);
    }
    // The drawing.
    if ed.student_preview {
        let student = ed.drawing.render_for(None, true, false);
        paint_prims(&student, ed.zoom, painter, view, unit);
    } else {
        paint_prims(&ed.rendered, ed.zoom, painter, view, unit);
    }
}

/// A line's width on the screen, points, from its width on paper (mm) and the screen points a
/// paper mm takes: true to the page at every zoom, as it prints, a hairline at the thinnest so
/// a far-off line still shows, and never wider than a lot of the screen.
pub(super) fn stroke_px(width_mm: f64, px_per_mm: f64) -> f32 {
    const HAIRLINE: f32 = 0.5;
    let px = (width_mm * px_per_mm) as f32;
    if px.is_finite() { px.clamp(HAIRLINE, 200.0) } else { HAIRLINE }
}

/// The primitives of rendering `rd` on the sheet (each point back in drawing coordinates).
fn paint_prims(rd: &Rendered, zoom: f64, painter: &egui::Painter, view: View, unit: Color32) {
    let k = if rd.scale > 0.0 { rd.scale } else { 1.0 };
    for prim in &rd.prims {
        match prim {
            Prim::Path { pts, color, width, fill, .. } => {
                let to_screen = |q: &(f64, f64)| view.to_screen(paper_to_drawing(rd, *q));
                let stroke = Stroke::new(stroke_px(*width, zoom / k), rgb(*color));
                if *fill {
                    painter.add(Shape::convex_polygon(pts.iter().map(to_screen).collect(), rgb(*color), stroke));
                } else {
                    // Its linetype's dashes, as on the page (a solid path is one piece).
                    for piece in prim.pieces() {
                        painter.add(Shape::line(piece.iter().map(to_screen).collect(), stroke));
                    }
                }
            }
            Prim::Dot { at, r, color } => {
                painter.circle_filled(view.to_screen(paper_to_drawing(rd, *at)), (*r * zoom / k).clamp(2.0, 12.0) as f32, rgb(*color));
            }
            Prim::Text { at, text, height, anchor, color, angle, look } => {
                let size = ((*height / 0.7) * zoom / k).clamp(6.0, 200.0) as f32;
                let align = match anchor {
                    Anchor::BottomCenter | Anchor::BaselineCenter => Align2::CENTER_BOTTOM,
                    Anchor::TopCenter => Align2::CENTER_TOP,
                    Anchor::BaselineLeft => Align2::LEFT_BOTTOM,
                    Anchor::BaselineRight => Align2::RIGHT_BOTTOM,
                    Anchor::MiddleLeft => Align2::LEFT_CENTER,
                    Anchor::MiddleRight => Align2::RIGHT_CENTER,
                };
                let pos = view.to_screen(paper_to_drawing(rd, *at));
                let galley = painter.layout_job(text_job(text, size, rgb(*color), unit, look));
                // Turned about its anchor: counter-clockwise on paper is clockwise on the
                // screen (y down).
                let turn = if angle.is_finite() { -(angle.to_radians() as f32) } else { 0.0 };
                // A baseline anchor holds the text's baseline, as on the page, not its line's
                // bottom (below the descenders), so it sits in its box.
                let baseline = matches!(anchor, Anchor::BaselineLeft | Anchor::BaselineCenter | Anchor::BaselineRight)
                    .then(|| galley_baseline(&galley))
                    .flatten();
                let anchor_in = vec2(galley.size().x * align.x().to_factor(), baseline.unwrap_or(galley.size().y * align.y().to_factor()));
                let rot = egui::emath::Rot2::from_angle(turn);
                painter.add(egui::epaint::TextShape::new(pos - rot * anchor_in, galley, rgb(*color)).with_angle(rot.angle()));
            }
        }
    }
}

/// The selection, highlighted; the objects the Properties pane works on (when not all of the
/// selection) in orange.
pub(super) fn paint_selection(ed: &CadEditor, painter: &egui::Painter, view: View, accent: Color32) {
    let (_, scope) = ed.focus.scope(&ed.drawing, &ed.selection);
    let partial = scope.len() < ed.selection.len();
    let orange = Color32::from_rgb(0xEA, 0x58, 0x0C);
    for &i in &ed.selection {
        let color = if partial && scope.contains(&i) { orange } else { accent };
        if let Some(e) = ed.drawing.entities.get(i) {
            for line in ed.drawing.shape(e) {
                let screen: Vec<Pos2> = line.iter().map(|&p| view.to_screen(p)).collect();
                if let [only] = screen.as_slice() {
                    painter.circle_stroke(*only, 5.0, Stroke::new(2.0, color));
                } else {
                    if partial && scope.contains(&i) {
                        painter.add(Shape::line(screen.clone(), Stroke::new(6.0, color.gamma_multiply(0.3))));
                    }
                    painter.add(clipped_dashes(painter.clip_rect(), &screen, Stroke::new(2.5, color), 6.0, 3.0));
                }
            }
        }
    }
    // Grips of the selection: idle, under the pointer, or taken (hot).
}

/// The selected dimensions' distances in their two parts (docs/cad.md): the reference line or
/// arc at the scaled distance, the scaled and the annotative stretch. Not the one a hot grip is
/// dragging while the pointer is on the sheet: its preview shows them as they would become.
pub(super) fn paint_dim_parts(ed: &CadEditor, painter: &egui::Painter, view: View, previewing: bool) {
    if ed.selection.len() > MAX_GRIPPED {
        return;
    }
    for &i in &ed.selection {
        if previewing && ed.grip.is_some_and(|(g, _, _)| g == i) {
            continue;
        }
        if let Some(parts) = ed.drawing.entities.get(i).and_then(|e| ed.drawing.dim_parts(e)) {
            cad_dim_parts::paint(painter, |q| view.to_screen(q), &parts, strix_cad::Units::of(&ed.drawing));
        }
    }
}

/// Grips of the selection: idle, under the pointer, or taken (hot).
pub(super) fn paint_grips(ed: &CadEditor, painter: &egui::Painter, grips: &[(usize, Grip, Pt, Pos2)], hovering: Option<Pos2>) {
    for &(i, g, _, at) in grips {
        let hot = ed.grip.is_some_and(|(hi, hg, _)| hi == i && hg == g);
        let under = hovering.is_some_and(|h| at.distance(h) <= GRIP_HIT);
        let fill = if hot {
            Color32::from_rgb(0xE1, 0x1D, 0x48)
        } else if under {
            Color32::from_rgb(0x2D, 0xD4, 0xBF)
        } else {
            Color32::from_rgb(0x0F, 0x76, 0x6E)
        };
        let r = Rect::from_center_size(at, vec2(2.0 * GRIP_HALF, 2.0 * GRIP_HALF));
        painter.rect_filled(r, 0.0, fill);
        painter.rect_stroke(r, 0.0, Stroke::new(1.0, Color32::WHITE), egui::StrokeKind::Outside);
    }
}

/// The drawing with `e` added.
pub(super) fn with(ed: &CadEditor, mut e: Entity) -> Option<Drawing> {
    let mut d = ed.drawing.clone();
    // New objects go on the current layer.
    if d.layers.iter().any(|l| l.name == ed.current_layer) {
        e.layer = ed.current_layer.clone();
    }
    // New texts take the current text style, new dimensions the current dimension style.
    e.style = match e.kind {
        Kind::Text { .. } => d.current_text_style.clone(),
        Kind::Dim { .. } | Kind::Angle { .. } | Kind::Level { .. } => d.current_dim_style.clone(),
        _ => e.style,
    };
    // Hatches go behind everything else, as they fill around it.
    let hatch = matches!(e.kind, Kind::Strip { .. } | Kind::Hatch { .. });
    d.add(e).ok()?;
    if hatch {
        d.reorder(&[d.entities.len().saturating_sub(1)], Order::Back);
    }
    Some(d)
}

pub(super) fn pt(p: Pt) -> P {
    P(Num::new(p.x), Num::new(p.y))
}

/// A drawing text laid out for the canvas: a parameter's symbol in italics, its subscript
/// smaller and lowered, a missing parameter in red (`strix_cad::spans`).
/// On screen a text style's bold is the interface's semibold and its italic slanted; its font
/// family shows on the page and in print, where the document's fonts are.
pub(super) fn text_job(text: &str, size: f32, color: Color32, unit: Color32, look: &strix_cad::TextLook) -> egui::text::LayoutJob {
    let mut job = egui::text::LayoutJob::default();
    for p in strix_cad::spans(text) {
        let sub = p.sub;
        let px = if sub { size * 0.7 } else { size };
        let font = if look.bold { FontId::new(px, egui::FontFamily::Name("semibold".into())) } else { FontId::proportional(px) };
        let format = egui::TextFormat {
            font_id: font,
            color: match p.kind {
                strix_cad::SpanKind::Missing => rgb(strix_cad::MISSING_COLOR),
                strix_cad::SpanKind::Unit => unit,
                strix_cad::SpanKind::Plain => color,
            },
            italics: p.symbol || look.italic,
            // A subscript's line, shorter than the text's, sits at the bottom: the subscript drops.
            line_height: sub.then_some(size * 0.6),
            ..Default::default()
        };
        job.append(&p.text, 0.0, format);
    }
    job
}

/// How far below the galley's top its first line's baseline is, px: the baseline of its
/// largest characters (a subscript's drops below it).
pub(super) fn galley_baseline(galley: &egui::Galley) -> Option<f32> {
    let row = galley.rows.first()?;
    let glyph = row.row.glyphs.iter().filter(|g| g.font_height.is_finite()).max_by(|a, b| a.font_height.total_cmp(&b.font_height))?;
    let y = row.pos.y + glyph.pos.y;
    (y.is_finite() && y >= 0.0).then_some(y)
}

/// The size texts are measured at, px: large enough for their widths to be the font's own.
const MEASURE_PX: f32 = 100.0;

/// Measures the drawing's texts as they are drawn (filled, in their font, bold and italic), so
/// they are picked and gripped at their real size ([`strix_cad::TextWidths`]). The layouts are
/// cached by egui: a frame measures again only what changed.
pub(super) fn measure_texts(ed: &mut CadEditor, painter: &egui::Painter) {
    if ed.rendered.texts.is_empty() {
        return;
    }
    let texts: std::collections::HashMap<&str, &Entity> =
        ed.drawing.entities.iter().filter(|e| matches!(e.kind, Kind::Text { .. })).map(|e| (e.id.as_str(), e)).collect();
    let mut measured = Vec::new();
    for (id, shown) in ed.rendered.texts.iter().take(strix_cad::MAX_ENTITIES) {
        let Some(e) = texts.get(id.as_str()) else { continue };
        let Kind::Text { value, .. } = &e.kind else { continue };
        let look = ed.drawing.text_look(e.style.as_deref());
        let galley = painter.layout_job(text_job(shown, MEASURE_PX, Color32::BLACK, Color32::BLACK, &look));
        measured.push((id.clone(), value.clone(), f64::from(galley.size().x / MEASURE_PX)));
    }
    for (id, value, ems) in measured {
        ed.drawing.text_widths.set(&id, &value, ems);
    }
}
