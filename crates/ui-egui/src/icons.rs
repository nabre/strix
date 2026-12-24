// Modified by the Strix contributors (fork of WordCraft); see NOTICE.
//! WordCraft's icon set, drawn in code (original artwork; no external icon assets).
//!
//! Icons are designed on a 20×20 grid in two colours: line work (`c`) and an accent (`a`).

use egui::{Color32, FontId, Painter, Pos2, Rect, Shape, Stroke, pos2, vec2};

struct Pen<'a> {
    p: &'a Painter,
    r: Rect,
    c: Color32,
    a: Color32,
    w: f32,
}

impl Pen<'_> {
    fn s(&self) -> f32 {
        self.r.width().min(self.r.height()) / 20.0
    }
    fn pt(&self, x: f32, y: f32) -> Pos2 {
        let s = self.s();
        let o = self.r.center() - vec2(10.0 * s, 10.0 * s);
        pos2(o.x + x * s, o.y + y * s)
    }
    fn stroke(&self, c: Color32) -> Stroke {
        Stroke::new(self.w * self.s(), c)
    }
    fn line(&self, pts: &[(f32, f32)]) {
        self.line_c(pts, self.c);
    }
    fn line_c(&self, pts: &[(f32, f32)], c: Color32) {
        let v: Vec<Pos2> = pts.iter().map(|&(x, y)| self.pt(x, y)).collect();
        self.p.add(Shape::line(v, self.stroke(c)));
    }
    fn closed(&self, pts: &[(f32, f32)], c: Color32) {
        let v: Vec<Pos2> = pts.iter().map(|&(x, y)| self.pt(x, y)).collect();
        self.p.add(Shape::closed_line(v, self.stroke(c)));
    }
    fn fill(&self, pts: &[(f32, f32)], c: Color32) {
        let v: Vec<Pos2> = pts.iter().map(|&(x, y)| self.pt(x, y)).collect();
        self.p.add(Shape::convex_polygon(v, c, Stroke::NONE));
    }
    fn rect(&self, x0: f32, y0: f32, x1: f32, y1: f32, c: Color32) {
        self.p.rect_stroke(Rect::from_min_max(self.pt(x0, y0), self.pt(x1, y1)), 1.0, self.stroke(c), egui::StrokeKind::Middle);
    }
    fn frect(&self, x0: f32, y0: f32, x1: f32, y1: f32, c: Color32) {
        self.p.rect_filled(Rect::from_min_max(self.pt(x0, y0), self.pt(x1, y1)), 0.5, c);
    }
    fn circle(&self, x: f32, y: f32, r: f32, c: Color32) {
        self.p.circle_stroke(self.pt(x, y), r * self.s(), self.stroke(c));
    }
    fn fcircle(&self, x: f32, y: f32, r: f32, c: Color32) {
        self.p.circle_filled(self.pt(x, y), r * self.s(), c);
    }
    fn text(&self, x: f32, y: f32, size: f32, t: &str, c: Color32, bold: bool) {
        let font = if bold { crate::theme::semibold(size * self.s()) } else { FontId::proportional(size * self.s()) };
        self.p.text(self.pt(x, y), egui::Align2::CENTER_CENTER, t, font, c);
    }
    /// Horizontal text lines (a paragraph).
    fn lines(&self, x0: f32, x1: f32, ys: &[f32]) {
        for y in ys {
            self.line(&[(x0, *y), (x1, *y)]);
        }
    }
    /// A page outline with a folded corner.
    fn page(&self, x0: f32, y0: f32, x1: f32, y1: f32) {
        self.closed(&[(x0, y0), (x1 - 4.0, y0), (x1, y0 + 4.0), (x1, y1), (x0, y1)], self.c);
        self.line(&[(x1 - 4.0, y0), (x1 - 4.0, y0 + 4.0), (x1, y0 + 4.0)]);
    }
    fn arrow_down(&self, x: f32, y: f32, c: Color32) {
        self.fill(&[(x - 2.5, y - 1.2), (x + 2.5, y - 1.2), (x, y + 1.5)], c);
    }
}

/// Paint icon `name` into `r`. `c` is the line colour; the accent comes from the theme.
pub fn paint(p: &Painter, r: Rect, name: &str, c: Color32, accent: Color32) {
    let pen = Pen { p, r, c, a: accent, w: 1.25 };
    if let Some(kind) = name.strip_prefix("shape.")
        && shape(&pen, kind)
    {
        return;
    }
    if paint_clipboard_to_insert(&pen, name)
        || paint_draw_to_review(&pen, name)
        || paint_view_and_tables(&pen, name)
        || paint_file_and_tools(&pen, name)
        || paint_structures(&pen, name)
        || paint_constraints(&pen, name)
    {
        return;
    }
    // Fallback: a rounded tile with the first letter.
    p.rect_stroke(r.shrink(r.width() * 0.12), 3.0, Stroke::new(1.0, c), egui::StrokeKind::Middle);
    let ch = name.chars().next().map(|x| x.to_ascii_uppercase().to_string()).unwrap_or_default();
    p.text(r.center(), egui::Align2::CENTER_CENTER, ch, FontId::proportional(r.height() * 0.45), accent);
}

/// The CAD editor's constraint icons (Strix's own, drawn here): the Constraints group's tools
/// and the symbols beside the geometry; false when `name` is not one of them.
fn paint_constraints(pen: &Pen, name: &str) -> bool {
    let (c, a) = (pen.c, pen.a);
    match name {
        // A level segment between two points, a short ground line under it.
        "cadConHorizontal" => {
            pen.line_c(&[(4.0, 9.0), (16.0, 9.0)], a);
            pen.fcircle(4.0, 9.0, 1.8, c);
            pen.fcircle(16.0, 9.0, 1.8, c);
            pen.line_c(&[(6.0, 14.5), (14.0, 14.5)], c);
        }
        // A plumb segment between two points, a short wall line beside it.
        "cadConVertical" => {
            pen.line_c(&[(9.0, 4.0), (9.0, 16.0)], a);
            pen.fcircle(9.0, 4.0, 1.8, c);
            pen.fcircle(9.0, 16.0, 1.8, c);
            pen.line_c(&[(14.5, 6.0), (14.5, 14.0)], c);
        }
        // Two slanted lines side by side.
        "cadConParallel" => {
            pen.line_c(&[(3.5, 15.0), (10.5, 4.0)], a);
            pen.line_c(&[(9.5, 16.0), (16.5, 5.0)], a);
        }
        // An upright on a base, the right angle marked.
        "cadConPerpendicular" => {
            pen.line_c(&[(3.0, 16.0), (17.0, 16.0)], c);
            pen.line_c(&[(9.0, 4.0), (9.0, 16.0)], a);
            pen.line_c(&[(9.0, 12.0), (13.0, 12.0), (13.0, 16.0)], c);
        }
        // Two lines meeting at one point, the point filled.
        "cadConCoincident" => {
            pen.line_c(&[(3.0, 16.0), (10.0, 9.0)], c);
            pen.line_c(&[(17.0, 15.0), (10.0, 9.0)], c);
            pen.fcircle(10.0, 9.0, 2.6, a);
        }
        // A circle under a line touching it, the touching point filled.
        "cadConTangent" => {
            pen.circle(10.0, 12.0, 5.0, c);
            pen.line_c(&[(2.5, 7.0), (17.5, 7.0)], a);
            pen.fcircle(10.0, 7.0, 1.4, a);
        }
        // Two equal bars.
        "cadConEqual" => {
            pen.line_c(&[(4.5, 8.0), (15.5, 8.0)], a);
            pen.line_c(&[(4.5, 12.5), (15.5, 12.5)], a);
        }
        // A point held on a grounded triangle (hatched ground).
        "cadConFixed" => {
            pen.fcircle(10.0, 5.0, 1.8, a);
            pen.closed(&[(10.0, 6.5), (5.5, 13.0), (14.5, 13.0)], c);
            pen.line_c(&[(3.5, 13.0), (16.5, 13.0)], c);
            for x in [5.0, 8.5, 12.0, 15.5] {
                pen.line_c(&[(x, 13.0), (x - 2.5, 16.5)], c);
            }
        }
        // Two points and the dimension line between them.
        "cadConDistance" => {
            pen.fcircle(4.0, 6.0, 1.8, a);
            pen.fcircle(16.0, 6.0, 1.8, a);
            pen.line_c(&[(4.0, 9.0), (4.0, 16.0)], c);
            pen.line_c(&[(16.0, 9.0), (16.0, 16.0)], c);
            pen.line_c(&[(4.0, 13.0), (16.0, 13.0)], c);
            pen.fill(&[(4.0, 13.0), (7.0, 11.5), (7.0, 14.5)], c);
            pen.fill(&[(16.0, 13.0), (13.0, 11.5), (13.0, 14.5)], c);
        }
        // A circle and its radius from the centre.
        "cadConRadius" => {
            pen.circle(9.0, 11.0, 6.5, c);
            pen.line_c(&[(9.0, 11.0), (14.0, 6.8)], a);
            pen.fcircle(9.0, 11.0, 1.3, a);
            pen.fill(&[(14.8, 6.2), (11.8, 7.0), (13.4, 8.9)], a);
        }
        // Two lines from a vertex, the arc between them.
        "cadConAngle" => {
            pen.line_c(&[(3.0, 16.0), (17.5, 16.0)], c);
            pen.line_c(&[(3.0, 16.0), (13.0, 4.0)], c);
            pen.line_c(&[(12.0, 16.0), (11.7, 13.6), (10.8, 11.5), (9.4, 9.7)], a);
        }
        // Show Constraints: a line with a symbol beside it.
        "cadConShow" => {
            pen.line_c(&[(2.5, 15.5), (12.0, 15.5)], c);
            pen.rect(10.0, 3.5, 18.0, 11.0, a);
            pen.line_c(&[(11.8, 6.2), (16.2, 6.2)], a);
            pen.line_c(&[(11.8, 8.6), (16.2, 8.6)], a);
        }
        _ => return false,
    }
    true
}

/// The Structures tab's icons (Strix's own); false when `name` is not one of them.
fn paint_structures(pen: &Pen, name: &str) -> bool {
    let (c, a) = (pen.c, pen.a);
    match name {
        // A structure: a beam on a pin and a roller, loads coming down on it.
        "structure" => {
            pen.line_c(&[(3.0, 12.0), (17.0, 12.0)], c);
            pen.closed(&[(4.0, 12.0), (2.5, 15.0), (5.5, 15.0)], c);
            pen.closed(&[(16.0, 12.0), (14.5, 14.5), (17.5, 14.5)], c);
            pen.circle(15.0, 15.8, 0.8, c);
            pen.circle(17.0, 15.8, 0.8, c);
            pen.line(&[(2.0, 17.5), (6.0, 17.5)]);
            pen.line(&[(14.0, 17.5), (18.0, 17.5)]);
            for x in [6.0, 10.0, 14.0] {
                pen.line_c(&[(x, 4.0), (x, 9.5)], a);
                pen.fill(&[(x - 1.3, 9.0), (x + 1.3, 9.0), (x, 11.0)], a);
            }
            pen.line_c(&[(5.0, 4.0), (15.0, 4.0)], a);
        }
        // The structure editor: a frame of members with a pencil.
        "structureEditor" => {
            pen.line_c(&[(4.0, 17.0), (4.0, 7.0), (14.0, 7.0), (14.0, 17.0)], c);
            pen.circle(4.0, 7.0, 1.1, c);
            pen.circle(14.0, 7.0, 1.1, c);
            pen.line_c(&[(9.0, 15.0), (17.0, 7.0)], a);
            pen.fill(&[(16.0, 5.5), (18.5, 8.0), (17.0, 9.5), (14.5, 7.0)], a);
        }
        // Structure mode: a beam on its supports above, a numbered question below, arrows both ways.
        "structureMode" => {
            pen.line_c(&[(3.0, 5.0), (12.0, 5.0)], c);
            pen.closed(&[(3.5, 5.0), (2.3, 7.5), (4.7, 7.5)], c);
            pen.closed(&[(11.5, 5.0), (10.3, 7.5), (12.7, 7.5)], c);
            pen.circle(4.0, 14.0, 1.0, c);
            pen.line_c(&[(6.5, 14.0), (12.0, 14.0)], c);
            pen.line_c(&[(6.5, 17.0), (10.5, 17.0)], c);
            pen.line_c(&[(16.0, 4.0), (16.0, 16.0)], a);
            pen.fill(&[(14.3, 6.0), (17.7, 6.0), (16.0, 3.5)], a);
            pen.fill(&[(14.3, 14.0), (17.7, 14.0), (16.0, 16.5)], a);
        }
        // Edit Structure: a beam on its supports in a full sheet, a pencil over it.
        "structureEdit" => {
            pen.line_c(&[(2.5, 3.5), (17.5, 3.5), (17.5, 17.5), (2.5, 17.5), (2.5, 3.5)], c);
            pen.line_c(&[(5.0, 12.0), (15.0, 12.0)], c);
            pen.closed(&[(5.5, 12.0), (4.3, 14.5), (6.7, 14.5)], c);
            pen.closed(&[(14.5, 12.0), (13.3, 14.5), (15.7, 14.5)], c);
            pen.line_c(&[(7.0, 10.0), (14.5, 5.5)], a);
            pen.fill(&[(14.0, 4.5), (16.0, 6.5), (15.0, 7.2), (13.2, 5.6)], a);
        }
        // Dimensions: a beam with a dimension line under it, ticks at its ends.
        "structureDimensions" => {
            pen.line_c(&[(3.0, 7.0), (17.0, 7.0)], c);
            pen.line_c(&[(3.0, 9.0), (3.0, 16.0)], c);
            pen.line_c(&[(17.0, 9.0), (17.0, 16.0)], c);
            pen.line_c(&[(3.0, 14.0), (17.0, 14.0)], a);
            pen.line_c(&[(2.0, 15.0), (4.0, 13.0)], a);
            pen.line_c(&[(16.0, 15.0), (18.0, 13.0)], a);
        }
        // Stations: a diagram's axis with ticks and a dotted ordinate up to its curve.
        "structureStations" => {
            pen.line_c(&[(2.0, 13.0), (18.0, 13.0)], c);
            pen.line_c(&[(2.0, 13.0), (10.0, 4.0), (18.0, 13.0)], a);
            for x in [6.0, 10.0, 14.0] {
                pen.line_c(&[(x, 12.0), (x, 14.5)], c);
            }
            for y in [5.5, 8.0, 10.5] {
                pen.line_c(&[(10.0, y), (10.0, y + 1.2)], c);
            }
        }
        // Reactions: a beam's end on a pin with an arrow pushing up into it.
        "structureReactions" => {
            pen.line_c(&[(3.0, 6.0), (17.0, 6.0)], c);
            pen.closed(&[(10.0, 6.0), (7.5, 10.0), (12.5, 10.0)], c);
            pen.line_c(&[(10.0, 18.5), (10.0, 12.5)], a);
            pen.fill(&[(8.5, 13.0), (11.5, 13.0), (10.0, 10.8)], a);
        }
        // N: a constant diagram over its axis, hatched, the letter beside.
        "diagramN" => {
            pen.line_c(&[(2.0, 14.0), (18.0, 14.0)], c);
            pen.line_c(&[(2.0, 14.0), (2.0, 8.0), (18.0, 8.0), (18.0, 14.0)], a);
            for x in [5.0, 8.0, 11.0, 14.0] {
                pen.line_c(&[(x, 8.5), (x, 13.5)], a.linear_multiply(0.5));
            }
        }
        // T: a shear diagram crossing its axis.
        "diagramT" => {
            pen.line_c(&[(2.0, 10.0), (18.0, 10.0)], c);
            pen.line_c(&[(2.0, 10.0), (2.0, 4.5), (18.0, 15.5), (18.0, 10.0)], a);
        }
        // M: a parabola below its axis.
        "diagramM" => {
            pen.line_c(&[(2.0, 6.0), (18.0, 6.0)], c);
            let curve: Vec<(f32, f32)> = (0..=12)
                .map(|i| {
                    let t = i as f32 / 12.0;
                    (2.0 + 16.0 * t, 6.0 + 40.0 * t * (1.0 - t) * 0.3)
                })
                .collect();
            pen.line_c(&curve, a);
        }
        // Positive side: an axis with arrows up and down.
        "diagramSide" => {
            pen.line_c(&[(2.0, 10.0), (18.0, 10.0)], c);
            pen.line_c(&[(10.0, 8.5), (10.0, 4.0)], a);
            pen.fill(&[(8.5, 5.0), (11.5, 5.0), (10.0, 2.5)], a);
            pen.line_c(&[(10.0, 11.5), (10.0, 16.0)], c);
            pen.fill(&[(8.5, 15.0), (11.5, 15.0), (10.0, 17.5)], c);
        }
        // The Italian convention: a moment diagram on the stretched side, a check mark.
        "structureItalian" => {
            pen.line_c(&[(2.0, 7.0), (14.0, 7.0)], c);
            pen.line_c(&[(2.0, 7.0), (8.0, 13.0), (14.0, 7.0)], a);
            pen.line_c(&[(13.0, 15.0), (15.0, 17.0), (18.5, 12.5)], a);
        }
        // Hatching: lines across an area.
        "structureHatch" => {
            pen.line_c(&[(2.0, 15.0), (18.0, 15.0)], c);
            pen.line_c(&[(2.0, 15.0), (2.0, 6.0), (18.0, 11.0), (18.0, 15.0)], a);
            for x in [5.0, 8.0, 11.0, 14.0] {
                let top = 6.0 + 5.0 * (x - 2.0) / 16.0;
                pen.line_c(&[(x, top + 0.5), (x, 14.5)], c);
            }
        }
        // Node: a point on the grid's crossing.
        "structureNode" => {
            pen.line_c(&[(3.0, 10.0), (17.0, 10.0)], c.linear_multiply(0.45));
            pen.line_c(&[(10.0, 3.0), (10.0, 17.0)], c.linear_multiply(0.45));
            pen.fcircle(10.0, 10.0, 2.6, a);
            pen.circle(10.0, 10.0, 2.6, c);
        }
        // Member: a bar between two nodes.
        "structureMember" => {
            pen.line_c(&[(4.5, 15.5), (15.5, 4.5)], a);
            pen.line_c(&[(5.2, 16.2), (16.2, 5.2)], a);
            pen.fcircle(4.5, 15.5, 2.0, c);
            pen.fcircle(15.5, 4.5, 2.0, c);
        }
        // Fixed support: a bar's end into a hatched wall.
        "structureFixed" => {
            pen.line_c(&[(10.0, 3.0), (10.0, 12.0)], a);
            pen.line_c(&[(4.0, 12.0), (16.0, 12.0)], c);
            for x in [5.0, 8.0, 11.0, 14.0] {
                pen.line_c(&[(x + 2.0, 12.5), (x, 16.0)], c);
            }
        }
        // Pin: a triangle on the ground.
        "structurePin" => {
            pen.line_c(&[(10.0, 3.0), (10.0, 8.0)], a);
            pen.circle(10.0, 8.0, 1.0, c);
            pen.closed(&[(10.0, 8.0), (6.0, 14.0), (14.0, 14.0)], c);
            pen.line_c(&[(4.0, 14.0), (16.0, 14.0)], c);
            for x in [5.0, 9.0, 13.0] {
                pen.line_c(&[(x + 2.0, 14.5), (x, 17.0)], c);
            }
        }
        // Roller: a triangle on wheels.
        "structureRoller" => {
            pen.line_c(&[(10.0, 3.0), (10.0, 7.0)], a);
            pen.closed(&[(10.0, 7.0), (6.0, 12.5), (14.0, 12.5)], c);
            pen.circle(7.5, 14.0, 1.2, c);
            pen.circle(12.5, 14.0, 1.2, c);
            pen.line_c(&[(4.0, 15.8), (16.0, 15.8)], c);
        }
        // Roller drawn as a circle: a wheel under the node on the ground.
        "structureRollerCircle" => {
            pen.line_c(&[(10.0, 3.0), (10.0, 7.5)], a);
            pen.circle(10.0, 11.5, 4.0, c);
            pen.line_c(&[(4.0, 15.8), (16.0, 15.8)], c);
        }
        // Link: a bar hinged at both ends down to the ground.
        "structureLink" => {
            pen.line_c(&[(10.0, 3.0), (10.0, 5.5)], a);
            pen.circle(10.0, 6.5, 1.0, c);
            pen.line_c(&[(10.0, 7.5), (10.0, 13.0)], c);
            pen.circle(10.0, 14.0, 1.0, c);
            pen.line_c(&[(5.0, 15.5), (15.0, 15.5)], c);
            for x in [6.0, 10.0, 14.0] {
                pen.line_c(&[(x + 1.5, 16.0), (x - 0.5, 18.0)], c);
            }
        }
        // Slider: a bar's end in a guide of two parallel lines.
        "structureSlider" => {
            pen.line_c(&[(10.0, 3.0), (10.0, 11.0)], a);
            pen.line_c(&[(6.5, 11.0), (13.5, 11.0)], a);
            pen.line_c(&[(4.0, 13.0), (16.0, 13.0)], c);
            pen.line_c(&[(4.0, 15.5), (16.0, 15.5)], c);
        }
        // Internal hinge: two bars meeting at an open circle.
        "structureHinge" => {
            pen.line_c(&[(2.5, 14.0), (8.0, 10.6)], c);
            pen.line_c(&[(12.0, 10.6), (17.5, 14.0)], c);
            pen.circle(10.0, 9.5, 2.2, a);
        }
        // Force: an arrow coming down on a beam.
        "structureForce" => {
            pen.line_c(&[(3.0, 15.0), (17.0, 15.0)], c);
            pen.line_c(&[(10.0, 3.0), (10.0, 11.5)], a);
            pen.fill(&[(7.8, 10.5), (12.2, 10.5), (10.0, 14.2)], a);
        }
        // Rotate vector: an inclined force on a beam with a protractor arc turning it.
        "structureRotate" => {
            pen.line_c(&[(2.5, 16.0), (17.5, 16.0)], c);
            pen.fcircle(9.0, 16.0, 1.4, c);
            pen.line_c(&[(16.0, 4.0), (10.3, 13.8)], a);
            pen.fill(&[(9.3, 11.8), (12.6, 13.7), (9.2, 15.4)], a);
            let arc: Vec<(f32, f32)> = (0..=10)
                .map(|i| {
                    let t = std::f32::consts::PI * (0.36 + 0.50 * i as f32 / 10.0);
                    (9.0 + 9.5 * t.cos(), 16.0 - 9.5 * t.sin())
                })
                .collect();
            pen.line_c(&arc, c.linear_multiply(0.75));
            if let Some(&(x, y)) = arc.last() {
                pen.fill(&[(x - 1.2, y - 1.8), (x + 2.2, y - 0.8), (x - 0.4, y + 1.8)], c);
            }
        }
        // Couple: a curved arrow round a point of a beam.
        "structureCouple" => {
            pen.line_c(&[(3.0, 12.0), (17.0, 12.0)], c);
            let arc: Vec<(f32, f32)> = (0..=14)
                .map(|i| {
                    let t = std::f32::consts::PI * (0.15 + 1.1 * i as f32 / 14.0);
                    (10.0 + 5.0 * t.cos(), 12.0 - 5.0 * t.sin())
                })
                .collect();
            pen.line_c(&arc, a);
            if let Some(&(x, y)) = arc.last() {
                pen.fill(&[(x - 2.0, y - 1.4), (x + 1.6, y - 1.8), (x, y + 1.6)], a);
            }
        }
        // Distributed load: arrows under a line, on a beam.
        "structureDistributed" => {
            pen.line_c(&[(3.0, 16.0), (17.0, 16.0)], c);
            pen.line_c(&[(3.5, 5.0), (16.5, 5.0)], a);
            for x in [4.0, 8.0, 12.0, 16.0] {
                pen.line_c(&[(x, 5.0), (x, 12.5)], a);
                pen.fill(&[(x - 1.4, 12.0), (x + 1.4, 12.0), (x, 14.5)], a);
            }
        }
        // Signs: a circled plus and a circled minus.
        "structureSigns" => {
            pen.circle(6.5, 10.0, 4.0, c);
            pen.line_c(&[(4.5, 10.0), (8.5, 10.0)], a);
            pen.line_c(&[(6.5, 8.0), (6.5, 12.0)], a);
            pen.circle(14.5, 10.0, 4.0, c);
            pen.line_c(&[(12.5, 10.0), (16.5, 10.0)], a);
        }
        _ => return false,
    }
    true
}

/// Icons of one section of the set; false when `name` is not one of them.
fn paint_clipboard_to_insert(pen: &Pen, name: &str) -> bool {
    let (c, a) = (pen.c, pen.a);
    let red = Color32::from_rgb(0xD1, 0x3B, 0x3B);
    let yellow = Color32::from_rgb(0xF2, 0xC8, 0x11);
    let green = Color32::from_rgb(0x2E, 0x8B, 0x57);
    let orange = Color32::from_rgb(0xE0, 0x7B, 0x1F);
    match name {
        // Clipboard
        "paste" => {
            pen.rect(4.0, 3.5, 14.0, 17.0, c);
            pen.frect(7.0, 2.0, 11.0, 5.0, a);
            pen.frect(9.0, 8.0, 17.5, 18.5, pen.a.linear_multiply(0.18));
            pen.rect(9.0, 8.0, 17.5, 18.5, a);
            pen.lines(10.8, 15.8, &[11.0, 13.5, 16.0]);
        }
        "cut" => {
            pen.circle(6.0, 15.0, 2.5, c);
            pen.circle(14.0, 15.0, 2.5, c);
            pen.line(&[(7.5, 13.0), (14.0, 3.0)]);
            pen.line(&[(12.5, 13.0), (6.0, 3.0)]);
        }
        "copy" => {
            pen.rect(3.5, 3.0, 12.5, 14.0, c);
            pen.frect(7.5, 6.5, 16.5, 17.5, Color32::TRANSPARENT);
            pen.rect(7.5, 6.5, 16.5, 17.5, a);
        }
        "painter" => {
            pen.frect(4.0, 3.0, 16.0, 8.0, yellow);
            pen.rect(4.0, 3.0, 16.0, 8.0, c);
            pen.line(&[(16.0, 5.5), (17.5, 5.5), (17.5, 10.0), (10.0, 10.0), (10.0, 12.0)]);
            pen.frect(8.8, 12.0, 11.2, 18.0, c);
        }
        // Font
        "bold" => pen.text(10.0, 10.5, 15.0, "B", c, true),
        "italic" => pen.text(10.0, 10.5, 15.0, "I", c, false),
        "underline" => {
            pen.text(10.0, 9.0, 14.0, "U", c, false);
            pen.line(&[(5.0, 17.0), (15.0, 17.0)]);
        }
        "strike" => {
            pen.text(10.0, 10.0, 12.0, "ab", c, false);
            pen.line_c(&[(3.0, 10.5), (17.0, 10.5)], c);
        }
        "charborder" => {
            pen.rect(3.0, 3.0, 17.0, 17.0, a);
            pen.text(10.0, 6.0, 9.0, "A", c, false);
        }
        "enclose" => {
            pen.circle(10.0, 10.5, 7.5, a);
            pen.text(10.0, 10.5, 9.0, "A", c, false);
        }
        "subscript" => {
            pen.text(8.0, 9.0, 13.0, "x", c, false);
            pen.text(15.0, 14.5, 8.0, "2", a, true);
        }
        "superscript" => {
            pen.text(8.0, 11.0, 13.0, "x", c, false);
            pen.text(15.0, 5.0, 8.0, "2", a, true);
        }
        "grow" => {
            pen.text(8.0, 11.0, 15.0, "A", c, false);
            pen.fill(&[(14.5, 6.0), (18.5, 6.0), (16.5, 3.0)], a);
        }
        "shrink" => {
            pen.text(8.0, 12.0, 11.0, "A", c, false);
            pen.fill(&[(14.5, 4.0), (18.5, 4.0), (16.5, 7.0)], a);
        }
        "case" => pen.text(10.0, 10.5, 12.0, "Aa", c, false),
        "clear" => {
            pen.text(8.0, 9.0, 13.0, "A", c, false);
            pen.fill(&[(10.0, 15.0), (14.0, 11.0), (18.0, 15.0), (14.0, 19.0)], Color32::from_rgb(0xE8, 0x6F, 0xA0));
        }
        // Small letters over a large one: text with a reading above it.
        "phonetic" => {
            pen.text(10.0, 5.0, 7.5, "abc", a, false);
            pen.text(10.0, 13.5, 12.5, "A", c, false);
        }
        "highlight" => {
            pen.fill(&[(5.0, 12.0), (11.0, 4.0), (14.0, 7.0), (8.0, 15.0)], c);
            pen.line(&[(5.0, 12.0), (3.5, 15.0), (8.0, 15.0)]);
            pen.frect(2.0, 16.5, 18.0, 19.0, yellow);
        }
        "highlightNoColor" => {
            pen.fill(&[(5.0, 12.0), (11.0, 4.0), (14.0, 7.0), (8.0, 15.0)], c);
            pen.line(&[(5.0, 12.0), (3.5, 15.0), (8.0, 15.0)]);
        }
        "fontcolor" => {
            pen.text(10.0, 9.0, 14.0, "A", c, false);
            pen.frect(2.0, 16.5, 18.0, 19.0, red);
        }
        "effects" => {
            pen.text(10.0, 10.0, 15.0, "A", a, true);
            pen.text(10.5, 10.5, 15.0, "A", Color32::from_rgba_unmultiplied(0, 0, 0, 40), true);
        }
        "fontdialog" => pen.line(&[(13.0, 13.0), (17.0, 17.0), (17.0, 13.0)]),
        // Paragraph
        "bullets" => {
            for (i, y) in [5.0, 10.0, 15.0].iter().enumerate() {
                pen.fcircle(4.0, *y, 1.4, if i == 0 { a } else { c });
                pen.line(&[(7.5, *y), (17.0, *y)]);
            }
        }
        "numbering" => {
            for (i, y) in [5.0, 10.0, 15.0].iter().enumerate() {
                pen.text(4.0, *y, 6.0, &(i + 1).to_string(), if i == 0 { a } else { c }, true);
                pen.line(&[(7.5, *y), (17.0, *y)]);
            }
        }
        "multilevel" => {
            pen.text(3.5, 4.5, 5.5, "1", a, true);
            pen.line(&[(6.5, 4.5), (17.0, 4.5)]);
            pen.text(6.5, 10.0, 5.5, "a", c, true);
            pen.line(&[(9.5, 10.0), (17.0, 10.0)]);
            pen.text(9.5, 15.5, 5.5, "i", c, true);
            pen.line(&[(12.0, 15.5), (17.0, 15.5)]);
        }
        "outdent" | "indent" => {
            pen.lines(9.0, 17.0, &[7.0, 10.0, 13.0]);
            pen.lines(3.0, 17.0, &[3.5, 16.5]);
            if name == "indent" {
                pen.fill(&[(3.0, 7.0), (3.0, 13.0), (6.5, 10.0)], a);
            } else {
                pen.fill(&[(6.5, 7.0), (6.5, 13.0), (3.0, 10.0)], a);
            }
        }
        "sort" => {
            pen.text(6.0, 5.5, 7.0, "A", c, true);
            pen.text(6.0, 14.5, 7.0, "Z", c, true);
            pen.line_c(&[(14.0, 3.0), (14.0, 17.0)], a);
            pen.line_c(&[(11.5, 14.5), (14.0, 17.0), (16.5, 14.5)], a);
        }
        "pilcrow" => pen.text(10.0, 10.5, 15.0, "¶", c, false),
        "alignLeft" => {
            pen.lines(3.0, 17.0, &[4.0, 10.0, 16.0]);
            ().then_lines(pen, 3.0, 12.0, &[7.0, 13.0])
        }
        "alignCenter" => {
            pen.lines(3.0, 17.0, &[4.0, 10.0, 16.0]);
            ().then_lines(pen, 6.0, 14.0, &[7.0, 13.0])
        }
        "alignRight" => {
            pen.lines(3.0, 17.0, &[4.0, 10.0, 16.0]);
            ().then_lines(pen, 8.0, 17.0, &[7.0, 13.0])
        }
        "justify" => pen.lines(3.0, 17.0, &[4.0, 7.0, 10.0, 13.0, 16.0]),
        // Text direction: lines set from the start edge, an arrow in the reading direction.
        "textLtr" => {
            pen.lines(3.0, 14.0, &[4.0, 8.0]);
            pen.lines(3.0, 10.0, &[12.0]);
            pen.line_c(&[(3.0, 16.5), (16.5, 16.5)], a);
            pen.line_c(&[(13.5, 14.0), (16.5, 16.5), (13.5, 19.0)], a);
        }
        "textRtl" => {
            pen.lines(6.0, 17.0, &[4.0, 8.0]);
            pen.lines(10.0, 17.0, &[12.0]);
            pen.line_c(&[(17.0, 16.5), (3.5, 16.5)], a);
            pen.line_c(&[(6.5, 14.0), (3.5, 16.5), (6.5, 19.0)], a);
        }
        "lineSpacing" => {
            pen.lines(9.0, 17.0, &[5.0, 10.0, 15.0]);
            pen.line_c(&[(4.5, 3.0), (4.5, 17.0)], a);
            pen.line_c(&[(2.5, 5.0), (4.5, 3.0), (6.5, 5.0)], a);
            pen.line_c(&[(2.5, 15.0), (4.5, 17.0), (6.5, 15.0)], a);
        }
        "shading" => {
            pen.fill(&[(4.0, 9.0), (10.0, 3.0), (16.0, 9.0), (10.0, 15.0)], Color32::TRANSPARENT);
            pen.closed(&[(4.0, 9.0), (10.0, 3.0), (16.0, 9.0), (10.0, 15.0)], c);
            pen.fcircle(16.5, 13.5, 1.6, a);
            pen.frect(2.0, 16.5, 18.0, 19.0, yellow);
        }
        // The Shading buttons draw the last colour as their own bar, so this has no bar of its own.
        "shadingNoBar" => {
            pen.fill(&[(4.0, 9.0), (10.0, 3.0), (16.0, 9.0), (10.0, 15.0)], Color32::TRANSPARENT);
            pen.closed(&[(4.0, 9.0), (10.0, 3.0), (16.0, 9.0), (10.0, 15.0)], c);
            pen.fcircle(16.5, 13.5, 1.6, a);
        }
        "borders" => {
            for y in [3.0, 10.0, 17.0] {
                for x in [3.0, 6.5, 10.0, 13.5, 17.0] {
                    pen.fcircle(x, y, 0.6, c);
                }
            }
            for x in [3.0, 10.0, 17.0] {
                for y in [6.5, 13.5] {
                    pen.fcircle(x, y, 0.6, c);
                }
            }
            pen.line_c(&[(3.0, 17.0), (17.0, 17.0)], a);
        }
        // Editing
        "find" => {
            pen.circle(8.0, 8.0, 5.0, c);
            pen.line_c(&[(11.5, 11.5), (17.0, 17.0)], a);
        }
        "replace" => {
            pen.text(6.0, 6.0, 8.0, "ab", c, false);
            pen.text(13.0, 15.0, 8.0, "ac", a, false);
            pen.line(&[(13.0, 3.5), (16.0, 3.5), (16.0, 8.5)]);
            pen.line(&[(14.5, 7.0), (16.0, 8.5), (17.5, 7.0)]);
        }
        "select" => {
            // Overlapping convex pieces keep the concave arrow intact without antialiasing seams.
            pen.fill(&[(5.0, 3.0), (5.0, 16.0), (14.0, 12.0)], c);
            pen.fill(&[(8.0, 13.0), (10.5, 18.0), (12.5, 17.0), (10.0, 12.0)], c);
        }
        "dictate" => {
            pen.rect(7.5, 2.5, 12.5, 12.0, c);
            pen.line(&[(5.0, 9.5), (5.0, 11.0), (10.0, 15.0), (15.0, 11.0), (15.0, 9.5)]);
            pen.line(&[(10.0, 15.0), (10.0, 18.0)]);
        }
        "editor" | "spelling" => {
            pen.text(8.0, 7.0, 9.0, "abc", c, true);
            pen.line_c(&[(5.0, 13.0), (8.5, 16.5), (16.0, 9.0)], green);
        }
        "styles" => {
            pen.text(10.0, 10.0, 14.0, "A", a, false);
            pen.line(&[(13.0, 15.0), (17.0, 11.0)]);
        }
        "stylesPane" => {
            pen.rect(3.0, 3.0, 17.0, 17.0, c);
            pen.line(&[(11.0, 3.0), (11.0, 17.0)]);
            pen.text(7.0, 10.0, 8.0, "A", a, false);
        }
        // Insert
        "coverPage" => {
            pen.page(4.0, 2.0, 16.0, 18.0);
            pen.frect(5.5, 7.0, 14.5, 10.0, a);
        }
        "blankPage" => {
            pen.page(4.0, 2.0, 16.0, 18.0);
            pen.line_c(&[(10.0, 7.0), (10.0, 13.0)], a);
            pen.line_c(&[(7.0, 10.0), (13.0, 10.0)], a);
        }
        "pageBreak" => {
            pen.line(&[(4.0, 2.0), (4.0, 7.0), (16.0, 7.0), (16.0, 2.0)]);
            pen.line(&[(4.0, 18.0), (4.0, 13.0), (16.0, 13.0), (16.0, 18.0)]);
            pen.line_c(&[(2.0, 10.0), (18.0, 10.0)], a);
        }
        "drawTable" => {
            pen.rect(2.5, 3.0, 14.0, 14.5, c);
            pen.line(&[(2.5, 8.5), (14.0, 8.5)]);
            pen.line(&[(8.0, 3.0), (8.0, 14.5)]);
            pen.line(&[(9.5, 18.0), (17.0, 10.5), (18.5, 12.0), (11.0, 19.5), (9.0, 19.8), (9.5, 18.0)]);
            pen.fill(&[(17.0, 10.5), (18.0, 9.5), (19.5, 11.0), (18.5, 12.0)], a);
        }
        "table" => {
            pen.frect(3.0, 3.0, 17.0, 7.0, a);
            pen.rect(3.0, 3.0, 17.0, 17.0, c);
            pen.line(&[(3.0, 7.0), (17.0, 7.0)]);
            pen.line(&[(3.0, 12.0), (17.0, 12.0)]);
            pen.line(&[(8.0, 3.0), (8.0, 17.0)]);
            pen.line(&[(12.5, 3.0), (12.5, 17.0)]);
        }
        "picture" => {
            pen.rect(2.5, 4.0, 17.5, 16.0, c);
            pen.fill(&[(4.0, 14.5), (8.5, 8.0), (12.0, 14.5)], a);
            pen.fill(&[(9.5, 14.5), (13.0, 10.0), (16.0, 14.5)], green);
            pen.fcircle(13.5, 7.0, 1.5, yellow);
        }
        "onlinePicture" => {
            paint(pen.p, Rect::from_min_size(pen.r.min, pen.r.size() * 0.8), "picture", c, a);
            pen.circle(15.0, 15.0, 3.5, a);
        }
        "shapes" => {
            pen.rect(3.0, 3.0, 11.0, 11.0, c);
            pen.fcircle(13.0, 13.0, 4.5, a);
        }
        // Shape Effects: a square casting a soft shadow down and to the right.
        "shapeEffects" => {
            for (k, alpha) in [(2.0, 30), (1.0, 50), (0.0, 80)] {
                pen.frect(7.0 - k, 7.0 - k, 18.0 + k, 18.0 + k, Color32::from_rgba_unmultiplied(0, 0, 0, alpha));
            }
            pen.frect(3.0, 3.0, 14.0, 14.0, a);
            pen.rect(3.0, 3.0, 14.0, 14.0, c);
        }
        "icons" => {
            pen.circle(10.0, 10.0, 7.5, c);
            pen.fcircle(7.5, 8.0, 1.0, c);
            pen.fcircle(12.5, 8.0, 1.0, c);
            pen.line_c(&[(6.5, 12.0), (10.0, 14.5), (13.5, 12.0)], a);
        }
        "models3d" => {
            pen.closed(&[(10.0, 2.5), (17.0, 6.0), (17.0, 14.0), (10.0, 17.5), (3.0, 14.0), (3.0, 6.0)], c);
            pen.line_c(&[(3.0, 6.0), (10.0, 9.5), (17.0, 6.0)], a);
            pen.line_c(&[(10.0, 9.5), (10.0, 17.5)], a);
        }
        "smartArt" => {
            pen.frect(7.0, 2.5, 13.0, 6.5, a);
            pen.rect(2.5, 13.0, 8.0, 17.0, c);
            pen.rect(12.0, 13.0, 17.5, 17.0, c);
            pen.line(&[(10.0, 6.5), (10.0, 10.0), (5.0, 10.0), (5.0, 13.0)]);
            pen.line(&[(10.0, 10.0), (15.0, 10.0), (15.0, 13.0)]);
        }
        "addShape" => {
            pen.frect(2.5, 3.0, 9.5, 8.0, a);
            pen.rect(2.5, 12.0, 9.5, 17.0, c);
            pen.line(&[(6.0, 8.0), (6.0, 12.0)]);
            pen.line_c(&[(14.5, 10.5), (14.5, 17.5)], green);
            pen.line_c(&[(11.0, 14.0), (18.0, 14.0)], green);
        }
        "promote" => {
            pen.lines(9.0, 17.5, &[5.0, 10.0, 15.0]);
            pen.line_c(&[(6.5, 7.5), (3.0, 10.0), (6.5, 12.5)], a);
        }
        "demote" => {
            pen.lines(9.0, 17.5, &[5.0, 10.0, 15.0]);
            pen.line_c(&[(3.0, 7.5), (6.5, 10.0), (3.0, 12.5)], a);
        }
        "textPane" => {
            pen.rect(2.5, 3.0, 17.5, 17.0, c);
            pen.line(&[(9.0, 3.0), (9.0, 17.0)]);
            pen.lines(4.0, 7.5, &[6.5, 10.0, 13.5]);
            pen.frect(11.0, 6.0, 16.0, 9.0, a);
            pen.frect(11.0, 11.5, 16.0, 14.5, a);
        }
        "smartArtColors" => {
            pen.fcircle(7.0, 7.5, 4.0, a);
            pen.fcircle(13.0, 7.5, 4.0, orange);
            pen.fcircle(10.0, 13.0, 4.0, green);
            pen.circle(10.0, 10.0, 8.0, c);
        }
        "resetGraphic" => {
            pen.rect(7.5, 6.5, 16.5, 15.5, c);
            pen.frect(9.5, 8.5, 14.5, 13.5, a);
            pen.line(&[(3.5, 13.0), (3.5, 4.0), (11.0, 4.0)]);
            pen.line(&[(1.5, 6.0), (3.5, 4.0), (5.5, 6.0)]);
        }
        "chart" => {
            pen.frect(3.5, 11.0, 6.5, 17.0, a);
            pen.frect(8.5, 6.0, 11.5, 17.0, orange);
            pen.frect(13.5, 9.0, 16.5, 17.0, green);
            pen.line(&[(2.0, 17.5), (18.0, 17.5)]);
        }
        "changeChartType" => {
            pen.frect(3.0, 11.0, 5.5, 17.0, a);
            pen.frect(7.0, 7.0, 9.5, 17.0, orange);
            pen.line(&[(2.0, 17.5), (11.0, 17.5)]);
            pen.fill(&[(15.0, 10.0), (15.0, 5.0), (19.0, 8.5)], green);
            pen.circle(15.0, 10.0, 4.0, c);
            pen.line_c(&[(4.0, 5.0), (9.0, 2.5), (12.0, 4.5)], a);
        }
        "chartData" => {
            pen.rect(2.5, 3.0, 17.5, 17.0, c);
            pen.frect(2.5, 3.0, 17.5, 6.5, a);
            pen.line(&[(2.5, 10.0), (17.5, 10.0)]);
            pen.line(&[(2.5, 13.5), (17.5, 13.5)]);
            pen.line(&[(7.5, 3.0), (7.5, 17.0)]);
            pen.line(&[(12.5, 3.0), (12.5, 17.0)]);
            pen.frect(9.0, 14.5, 11.0, 16.0, orange);
        }
        "chartTitle" => {
            pen.frect(5.0, 2.5, 15.0, 4.5, a);
            pen.frect(4.0, 11.0, 7.0, 17.0, c);
            pen.frect(8.5, 8.0, 11.5, 17.0, c);
            pen.frect(13.0, 12.5, 16.0, 17.0, c);
            pen.line(&[(2.5, 17.5), (17.5, 17.5)]);
        }
        "legend" => {
            for (k, col) in [a, orange, green].into_iter().enumerate() {
                let y = 5.0 + 5.0 * k as f32;
                pen.frect(3.0, y - 1.5, 6.0, y + 1.5, col);
                pen.line(&[(8.0, y), (17.0, y)]);
            }
        }
        "dataLabels" => {
            pen.frect(3.5, 11.0, 7.0, 17.5, a);
            pen.frect(12.0, 8.0, 15.5, 17.5, orange);
            pen.rect(2.5, 5.5, 8.0, 9.0, c);
            pen.rect(11.0, 2.5, 16.5, 6.0, c);
        }
        "screenshot" => {
            pen.line(&[(3.0, 7.0), (3.0, 3.0), (7.0, 3.0)]);
            pen.line(&[(13.0, 3.0), (17.0, 3.0), (17.0, 7.0)]);
            pen.line(&[(17.0, 13.0), (17.0, 17.0), (13.0, 17.0)]);
            pen.line(&[(7.0, 17.0), (3.0, 17.0), (3.0, 13.0)]);
            pen.fcircle(10.0, 10.0, 3.0, a);
        }
        "video" => {
            pen.rect(2.5, 5.0, 14.0, 15.0, c);
            pen.fill(&[(14.0, 10.0), (18.0, 6.5), (18.0, 13.5)], a);
        }
        "link" => {
            pen.closed(
                &[(3.0, 10.0), (7.0, 6.0), (9.5, 6.0), (9.5, 8.0), (7.5, 8.0), (5.0, 10.5), (7.5, 13.0), (9.5, 13.0), (9.5, 15.0), (7.0, 15.0)],
                c,
            );
            pen.line_c(&[(7.5, 10.5), (12.5, 10.5)], a);
            pen.closed(
                &[
                    (17.0, 10.5),
                    (13.0, 14.5),
                    (10.5, 14.5),
                    (10.5, 12.5),
                    (12.5, 12.5),
                    (15.0, 10.0),
                    (12.5, 7.5),
                    (10.5, 7.5),
                    (10.5, 5.5),
                    (13.0, 5.5),
                ],
                c,
            );
        }
        "bookmark" => {
            pen.closed(&[(5.5, 2.5), (14.5, 2.5), (14.5, 17.5), (10.0, 13.5), (5.5, 17.5)], c);
            pen.fill(&[(7.0, 4.0), (13.0, 4.0), (13.0, 8.0), (7.0, 8.0)], a);
        }
        "crossRef" => {
            pen.page(3.0, 2.0, 12.0, 14.0);
            pen.line_c(&[(9.0, 12.0), (17.0, 17.0)], a);
            pen.line_c(&[(14.0, 17.5), (17.0, 17.0), (16.5, 14.0)], a);
        }
        "comment" | "newComment" => {
            pen.closed(&[(2.5, 3.5), (17.5, 3.5), (17.5, 13.5), (9.0, 13.5), (5.0, 17.0), (5.0, 13.5), (2.5, 13.5)], c);
            if name == "newComment" {
                pen.line_c(&[(10.0, 6.0), (10.0, 11.0)], a);
                pen.line_c(&[(7.5, 8.5), (12.5, 8.5)], a);
            } else {
                pen.lines(5.5, 14.5, &[7.0, 10.0]);
            }
        }
        "header" => {
            pen.page(4.0, 2.0, 16.0, 18.0);
            pen.frect(5.5, 5.0, 14.5, 7.5, a);
            pen.lines(6.0, 14.0, &[11.0, 13.5]);
        }
        "footer" => {
            pen.page(4.0, 2.0, 16.0, 18.0);
            pen.lines(6.0, 14.0, &[6.5, 9.0]);
            pen.frect(5.5, 13.0, 14.5, 15.5, a);
        }
        "pageNumber" => {
            pen.page(4.0, 2.0, 16.0, 18.0);
            pen.text(10.0, 13.0, 7.0, "#", a, true);
        }
        "textBox" => {
            pen.rect(3.0, 3.0, 17.0, 17.0, c);
            pen.text(10.0, 10.0, 10.0, "A", a, false);
        }
        "quickParts" => {
            pen.rect(3.0, 3.0, 9.0, 9.0, c);
            pen.frect(11.0, 3.0, 17.0, 9.0, a);
            pen.rect(3.0, 11.0, 9.0, 17.0, c);
            pen.rect(11.0, 11.0, 17.0, 17.0, c);
        }
        "wordArt" => {
            pen.text(10.0, 10.5, 15.0, "A", a, true);
            pen.line_c(&[(3.0, 17.5), (17.0, 17.5)], orange);
        }
        "textFill" => {
            pen.text(10.0, 8.5, 13.0, "A", c, true);
            pen.frect(3.0, 15.0, 17.0, 18.5, a);
        }
        "textOutline" => {
            pen.text(10.0, 8.5, 13.0, "A", a, false);
            pen.rect(3.0, 15.0, 17.0, 18.5, c);
        }
        "transform" => {
            // Letters along an arch.
            let arc: Vec<(f32, f32)> = (0..=12)
                .map(|i| {
                    let t = std::f32::consts::PI * (1.0 - i as f32 / 12.0);
                    (10.0 + 7.5 * t.cos(), 15.0 - 9.0 * t.sin())
                })
                .collect();
            pen.line_c(&arc, a);
            pen.text(10.0, 13.0, 8.0, "A", c, true);
            pen.line(&[(2.5, 17.5), (17.5, 17.5)]);
        }
        "dropCap" => {
            pen.text(6.0, 8.0, 12.0, "A", a, true);
            pen.lines(11.0, 17.0, &[4.0, 8.0, 12.0]);
            pen.lines(3.0, 17.0, &[16.0]);
        }
        "signature" => {
            pen.line_c(&[(3.0, 13.0), (6.0, 7.0), (8.0, 12.0), (11.0, 6.0), (13.0, 12.0)], a);
            pen.line(&[(3.0, 16.5), (17.0, 16.5)]);
        }
        "dateTime" => {
            pen.rect(3.0, 4.0, 17.0, 17.0, c);
            pen.frect(3.0, 4.0, 17.0, 7.5, a);
            pen.lines(5.0, 15.0, &[11.0, 14.0]);
        }
        "object" => {
            pen.rect(3.0, 3.0, 17.0, 17.0, c);
            pen.fcircle(10.0, 10.0, 3.5, a);
        }
        "equation" => pen.text(10.0, 10.0, 17.0, "π", a, false),
        "symbol" => pen.text(10.0, 10.0, 17.0, "Ω", c, false),
        _ => return false,
    }
    true
}

/// Icons of one section of the set; false when `name` is not one of them.
fn paint_draw_to_review(pen: &Pen, name: &str) -> bool {
    let (c, a) = (pen.c, pen.a);
    let red = Color32::from_rgb(0xD1, 0x3B, 0x3B);
    let yellow = Color32::from_rgb(0xF2, 0xC8, 0x11);
    let green = Color32::from_rgb(0x2E, 0x8B, 0x57);
    let orange = Color32::from_rgb(0xE0, 0x7B, 0x1F);
    match name {
        // Draw
        "pen" => {
            pen.line(&[(4.0, 16.0), (14.0, 6.0), (16.0, 8.0), (6.0, 18.0), (3.5, 18.5), (4.0, 16.0)]);
            pen.fill(&[(14.0, 6.0), (15.5, 4.5), (17.5, 6.5), (16.0, 8.0)], a);
        }
        "pencil" => {
            pen.line(&[(4.0, 16.0), (14.0, 6.0), (16.0, 8.0), (6.0, 18.0), (3.5, 18.5), (4.0, 16.0)]);
            pen.fill(&[(14.0, 6.0), (15.5, 4.5), (17.5, 6.5), (16.0, 8.0)], orange);
        }
        "eraser" => {
            pen.closed(&[(3.0, 13.0), (11.0, 5.0), (17.0, 11.0), (11.0, 17.0), (7.0, 17.0)], c);
            pen.fill(&[(3.0, 13.0), (7.0, 9.0), (13.0, 15.0), (11.0, 17.0), (7.0, 17.0)], Color32::from_rgb(0xE8, 0x6F, 0xA0));
        }
        // Ink thickness: three strokes, thin to thick.
        "thickness" => {
            pen.frect(3.0, 4.5, 17.0, 5.5, c);
            pen.frect(3.0, 9.0, 17.0, 11.0, c);
            pen.frect(3.0, 14.0, 17.0, 17.0, a);
        }
        "lasso" => {
            pen.closed(&[(4.0, 7.0), (9.0, 3.0), (16.0, 5.0), (16.0, 11.0), (10.0, 13.0), (4.0, 11.0)], c);
            pen.line_c(&[(6.0, 12.5), (5.0, 17.5)], a);
        }
        "inkToShape" => {
            pen.line_c(&[(3.0, 10.0), (5.0, 6.0), (8.0, 12.0), (10.0, 7.0)], a);
            pen.rect(11.0, 9.0, 17.0, 15.0, c);
        }
        "inkToMath" => {
            pen.line_c(&[(3.0, 12.0), (5.0, 7.0), (7.0, 12.0)], a);
            pen.text(13.5, 10.0, 11.0, "√", c, false);
        }
        "canvas" => {
            pen.rect(2.5, 4.0, 17.5, 16.0, c);
            pen.line_c(&[(5.0, 13.0), (9.0, 8.0), (12.0, 11.0), (15.0, 7.0)], a);
        }
        "replay" => {
            pen.circle(10.0, 10.0, 6.5, c);
            pen.fill(&[(8.5, 7.0), (8.5, 13.0), (13.0, 10.0)], a);
        }
        // Add Pen: a pen with a plus.
        "addPen" => {
            pen.line(&[(3.0, 17.0), (11.0, 9.0), (13.0, 11.0), (5.0, 19.0), (2.5, 19.5), (3.0, 17.0)]);
            pen.fill(&[(11.0, 9.0), (12.5, 7.5), (14.5, 9.5), (13.0, 11.0)], a);
            pen.line_c(&[(15.0, 2.0), (15.0, 8.0)], a);
            pen.line_c(&[(12.0, 5.0), (18.0, 5.0)], a);
        }
        // Ink Replay's controls.
        "replayRewind" => {
            pen.frect(4.0, 5.0, 5.5, 15.0, c);
            pen.fill(&[(16.0, 5.0), (16.0, 15.0), (6.5, 10.0)], c);
        }
        "replayPlay" => pen.fill(&[(6.0, 4.0), (6.0, 16.0), (16.0, 10.0)], a),
        "replayPause" => {
            pen.frect(5.5, 4.5, 8.5, 15.5, a);
            pen.frect(11.5, 4.5, 14.5, 15.5, a);
        }
        "replayForward" => {
            pen.fill(&[(4.0, 5.0), (4.0, 15.0), (13.5, 10.0)], c);
            pen.frect(14.5, 5.0, 16.0, 15.0, c);
        }
        // Design
        "themes" => {
            pen.frect(3.0, 3.0, 10.0, 10.0, a);
            pen.frect(10.0, 3.0, 17.0, 10.0, orange);
            pen.frect(3.0, 10.0, 10.0, 17.0, green);
            pen.frect(10.0, 10.0, 17.0, 17.0, yellow);
        }
        "colors" => {
            pen.fcircle(7.0, 7.5, 3.5, red);
            pen.fcircle(13.0, 7.5, 3.5, a);
            pen.fcircle(10.0, 13.0, 3.5, green);
        }
        "fonts" => pen.text(10.0, 10.0, 13.0, "Aa", a, false),
        "paraSpacing" => {
            pen.lines(8.0, 17.0, &[4.0, 7.0, 13.0, 16.0]);
            pen.line_c(&[(4.0, 8.0), (4.0, 12.0)], a);
            pen.line_c(&[(2.5, 9.5), (4.0, 8.0), (5.5, 9.5)], a);
            pen.line_c(&[(2.5, 10.5), (4.0, 12.0), (5.5, 10.5)], a);
        }
        "effectsDesign" => {
            pen.fcircle(10.0, 10.0, 6.0, a.linear_multiply(0.5));
            pen.circle(10.0, 10.0, 6.0, c);
        }
        "setDefault" => {
            pen.line_c(&[(4.0, 10.5), (8.5, 15.0), (16.5, 5.0)], green);
        }
        "watermark" => {
            pen.page(4.0, 2.0, 16.0, 18.0);
            pen.text(10.0, 11.0, 7.0, "W", a.linear_multiply(0.6), true);
        }
        "pageColor" => {
            pen.page(4.0, 2.0, 16.0, 18.0);
            pen.frect(5.0, 9.0, 15.0, 17.0, a.linear_multiply(0.5));
        }
        "pageBorders" => {
            pen.page(4.0, 2.0, 16.0, 18.0);
            pen.rect(6.0, 6.5, 14.0, 15.5, a);
        }
        // Layout
        "margins" => {
            pen.page(4.0, 2.0, 16.0, 18.0);
            pen.frect(6.0, 4.5, 14.0, 15.5, a.linear_multiply(0.3));
        }
        "orientation" => {
            pen.page(3.0, 3.0, 11.0, 15.0);
            pen.rect(9.0, 10.0, 18.0, 17.0, a);
        }
        "size" => {
            pen.page(5.0, 2.0, 15.0, 18.0);
            pen.line_c(&[(2.5, 2.5), (2.5, 17.5)], a);
            pen.line_c(&[(5.0, 19.0), (15.0, 19.0)], a);
        }
        "columns" => {
            pen.lines(3.0, 9.0, &[4.0, 7.0, 10.0, 13.0, 16.0]);
            pen.lines(11.0, 17.0, &[4.0, 7.0, 10.0, 13.0]);
        }
        "breaks" => {
            pen.page(4.0, 1.5, 16.0, 8.5);
            pen.page(4.0, 11.5, 16.0, 18.5);
            pen.line_c(&[(2.0, 10.0), (18.0, 10.0)], a);
        }
        "lineNumbers" => {
            for (i, y) in [4.0, 8.0, 12.0, 16.0].iter().enumerate() {
                pen.text(4.0, *y, 5.0, &(i + 1).to_string(), a, true);
                pen.line(&[(7.0, *y), (17.0, *y)]);
            }
        }
        "hyphenation" => {
            pen.text(7.0, 7.0, 8.0, "ab-", c, false);
            pen.text(9.0, 14.5, 8.0, "cd", a, false);
        }
        "fitOnePage" => {
            pen.page(4.0, 2.0, 16.0, 18.0);
            pen.lines(6.5, 13.5, &[6.0, 8.5, 11.0]);
            pen.line_c(&[(10.0, 16.5), (10.0, 13.0)], a);
            pen.line_c(&[(8.0, 14.5), (10.0, 13.0), (12.0, 14.5)], a);
        }
        "position" | "wrapText" => {
            pen.lines(3.0, 17.0, &[3.0, 17.0]);
            pen.lines(3.0, 6.0, &[7.0, 10.0, 13.0]);
            pen.frect(7.5, 6.0, 12.5, 14.0, a);
            pen.lines(14.0, 17.0, &[7.0, 10.0, 13.0]);
        }
        "bringForward" => {
            pen.rect(3.0, 3.0, 12.0, 12.0, c);
            pen.frect(8.0, 8.0, 17.0, 17.0, a);
        }
        "sendBackward" => {
            pen.frect(3.0, 3.0, 12.0, 12.0, a);
            pen.rect(8.0, 8.0, 17.0, 17.0, c);
        }
        "selectionPane" => {
            pen.rect(3.0, 3.0, 17.0, 17.0, c);
            pen.lines(6.0, 14.0, &[7.0, 10.0, 13.0]);
        }
        "align" => {
            pen.line_c(&[(3.0, 2.0), (3.0, 18.0)], a);
            pen.rect(4.5, 4.0, 15.0, 8.0, c);
            pen.rect(4.5, 11.0, 11.0, 15.0, c);
        }
        "group" => {
            pen.rect(2.5, 2.5, 17.5, 17.5, a);
            pen.rect(5.0, 5.0, 11.0, 11.0, c);
            pen.fcircle(13.0, 13.0, 3.0, c);
        }
        "rotate" => {
            pen.circle(10.0, 10.0, 6.0, c);
            pen.fill(&[(14.5, 3.0), (17.5, 6.0), (13.5, 7.0)], a);
        }
        "indentLeft" | "indentRight" | "spaceBefore" | "spaceAfter" => {
            pen.lines(3.0, 17.0, &[6.0, 10.0, 14.0]);
            pen.fcircle(if name.contains("Right") { 15.0 } else { 5.0 }, 10.0, 1.6, a);
        }
        // References
        "toc" => {
            pen.page(4.0, 2.0, 16.0, 18.0);
            pen.lines(6.0, 11.0, &[7.0, 10.0, 13.0]);
            for y in [7.0, 10.0, 13.0] {
                pen.fcircle(13.5, y, 0.8, a);
            }
        }
        "addText" => {
            pen.lines(3.0, 13.0, &[5.0, 9.0, 13.0]);
            pen.line_c(&[(15.0, 11.0), (15.0, 17.0)], a);
            pen.line_c(&[(12.0, 14.0), (18.0, 14.0)], a);
        }
        "updateTable" | "update" => {
            pen.circle(10.0, 10.0, 6.0, c);
            pen.fill(&[(14.5, 3.0), (17.5, 6.0), (13.5, 7.0)], green);
        }
        "footnote" => {
            pen.text(6.5, 7.0, 10.0, "ab", c, false);
            pen.text(13.5, 4.5, 6.0, "1", a, true);
            pen.line(&[(3.0, 13.0), (9.0, 13.0)]);
            pen.lines(3.0, 17.0, &[16.0]);
        }
        "endnote" => {
            pen.text(6.5, 7.0, 10.0, "ab", c, false);
            pen.text(13.5, 4.5, 6.0, "i", a, true);
            pen.lines(3.0, 17.0, &[13.0, 16.0]);
        }
        "nextFootnote" => {
            pen.text(7.0, 7.0, 8.0, "ab", c, false);
            pen.text(13.0, 5.0, 6.0, "1", a, true);
            pen.line_c(&[(6.0, 15.0), (14.0, 15.0)], a);
            pen.line_c(&[(11.5, 12.5), (14.0, 15.0), (11.5, 17.5)], a);
        }
        "showNotes" => {
            pen.page(4.0, 2.0, 16.0, 18.0);
            pen.frect(5.5, 13.0, 14.5, 16.5, a.linear_multiply(0.5));
        }
        "researcher" => {
            pen.circle(9.0, 9.0, 5.0, c);
            pen.line_c(&[(12.5, 12.5), (17.0, 17.0)], a);
            pen.lines(6.5, 11.5, &[8.0, 10.0]);
        }
        // Zotero
        "docPrefs" => {
            pen.page(3.0, 2.5, 13.0, 17.5);
            pen.lines(5.0, 10.0, &[7.5, 10.0]);
            // A small gear: ring and teeth.
            pen.circle(14.0, 14.0, 2.2, a);
            for k in 0..6 {
                let t = k as f32 * std::f32::consts::PI / 3.0;
                let (dx, dy) = (t.cos(), t.sin());
                pen.line_c(&[(14.0 + 2.8 * dx, 14.0 + 2.8 * dy), (14.0 + 4.2 * dx, 14.0 + 4.2 * dy)], a);
            }
        }
        "unlinkCitations" => {
            // Two chain links pulled apart, with a break between them.
            pen.closed(
                &[(2.5, 12.5), (6.0, 9.0), (8.5, 9.0), (8.5, 10.8), (6.8, 10.8), (4.6, 13.0), (6.8, 15.2), (8.5, 15.2), (8.5, 17.0), (6.0, 17.0)],
                c,
            );
            pen.closed(
                &[(17.5, 7.5), (14.0, 11.0), (11.5, 11.0), (11.5, 9.2), (13.2, 9.2), (15.4, 7.0), (13.2, 4.8), (11.5, 4.8), (11.5, 3.0), (14.0, 3.0)],
                c,
            );
            pen.line_c(&[(9.0, 6.5), (7.5, 5.0)], a);
            pen.line_c(&[(11.0, 13.5), (12.5, 15.0)], a);
            pen.line_c(&[(10.0, 5.5), (10.0, 3.5)], a);
            pen.line_c(&[(10.0, 14.5), (10.0, 16.5)], a);
        }
        "addNote" => {
            pen.closed(&[(3.0, 3.0), (17.0, 3.0), (17.0, 12.5), (12.5, 17.0), (3.0, 17.0)], c);
            pen.line(&[(12.5, 17.0), (12.5, 12.5), (17.0, 12.5)]);
            pen.line_c(&[(6.0, 8.0), (11.0, 8.0)], a);
            pen.line_c(&[(8.5, 5.5), (8.5, 10.5)], a);
            pen.lines(6.0, 11.0, &[13.5]);
        }
        "hideWords" => {
            pen.lines(3.0, 17.0, &[5.0, 15.0]);
            pen.line(&[(3.0, 10.0), (6.0, 10.0)]);
            pen.line_c(&[(7.5, 11.5), (12.5, 11.5)], a);
            pen.line(&[(14.0, 10.0), (17.0, 10.0)]);
        }
        "citation" => {
            pen.text(6.0, 9.0, 14.0, "“", a, true);
            pen.lines(9.0, 17.0, &[6.0, 10.0, 14.0]);
        }
        "sources" | "bibliography" => {
            pen.rect(4.0, 3.0, 9.0, 17.0, c);
            pen.rect(9.0, 3.0, 13.0, 17.0, a);
            pen.closed(&[(13.5, 4.0), (16.5, 3.5), (18.0, 16.5), (15.0, 17.0)], c);
        }
        "caption" => {
            pen.rect(3.0, 2.5, 17.0, 11.5, c);
            pen.fill(&[(4.5, 10.0), (8.0, 5.5), (11.0, 10.0)], a);
            pen.lines(3.0, 13.0, &[15.0, 17.5]);
        }
        "tableOfFigures" => {
            pen.page(4.0, 2.0, 16.0, 18.0);
            pen.frect(6.0, 5.0, 10.0, 8.0, a);
            pen.lines(6.0, 14.0, &[11.0, 14.0]);
        }
        "markEntry" | "index" | "markCitation" | "tableOfAuthorities" => {
            pen.page(4.0, 2.0, 16.0, 18.0);
            pen.text(10.0, 10.0, 8.0, if name == "index" || name == "markEntry" { "A" } else { "§" }, a, true);
        }
        // Mailings
        "envelope" => {
            pen.rect(2.5, 5.0, 17.5, 15.5, c);
            pen.line_c(&[(2.5, 5.0), (10.0, 11.0), (17.5, 5.0)], a);
        }
        "labels" => {
            pen.rect(3.0, 3.0, 17.0, 17.0, c);
            pen.frect(5.0, 5.0, 9.5, 9.0, a);
            pen.frect(10.5, 5.0, 15.0, 9.0, a);
            pen.frect(5.0, 11.0, 9.5, 15.0, a);
            pen.frect(10.5, 11.0, 15.0, 15.0, a);
        }
        "mailMerge" | "recipients" | "editRecipients" => {
            pen.fcircle(7.0, 7.0, 2.5, a);
            pen.line(&[(3.0, 15.0), (3.0, 13.0), (7.0, 10.5), (11.0, 13.0), (11.0, 15.0)]);
            pen.fcircle(13.5, 6.0, 2.0, c);
            pen.line(&[(11.5, 10.0), (13.5, 9.0), (17.0, 11.0), (17.0, 14.0)]);
        }
        "mergeField" | "addressBlock" | "greetingLine" | "rules" | "matchFields" | "highlightFields" => {
            pen.rect(2.5, 6.0, 17.5, 14.0, c);
            pen.text(10.0, 10.0, 7.0, "«»", a, true);
        }
        "preview" => {
            pen.text(10.0, 10.0, 8.0, "ABC", a, true);
            pen.rect(2.5, 5.0, 17.5, 15.0, c);
        }
        "next" | "previous" | "first" | "last" => {
            let pts: &[(f32, f32)] =
                if name == "next" || name == "last" { &[(7.0, 4.0), (13.0, 10.0), (7.0, 16.0)] } else { &[(13.0, 4.0), (7.0, 10.0), (13.0, 16.0)] };
            pen.line_c(pts, a);
            // First and Last: a bar at the end the chevron points to.
            match name {
                "first" => pen.line_c(&[(5.0, 4.0), (5.0, 16.0)], a),
                "last" => pen.line_c(&[(15.0, 4.0), (15.0, 16.0)], a),
                _ => {}
            }
        }
        "finish" => {
            pen.page(3.0, 2.0, 13.0, 15.0);
            pen.line_c(&[(10.0, 15.0), (13.0, 18.0), (18.0, 11.0)], green);
        }
        "checkErrors" => {
            pen.page(4.0, 2.0, 16.0, 18.0);
            pen.fcircle(14.0, 14.0, 3.5, red);
        }
        // Review
        "thesaurus" => {
            pen.rect(3.5, 2.5, 16.5, 17.5, c);
            pen.text(10.0, 9.5, 8.0, "Aa", a, true);
        }
        "wordCount" => pen.text(10.0, 10.0, 9.0, "123", a, true),
        "readAloud" => {
            pen.text(6.0, 10.0, 10.0, "A", c, false);
            pen.line_c(&[(12.0, 7.0), (13.5, 10.0), (12.0, 13.0)], a);
            pen.line_c(&[(14.5, 5.0), (17.0, 10.0), (14.5, 15.0)], a);
        }
        "accessibility" => {
            pen.fcircle(10.0, 4.0, 1.6, a);
            pen.line(&[(4.0, 7.0), (16.0, 7.0)]);
            pen.line(&[(10.0, 7.0), (10.0, 12.0), (7.0, 17.5)]);
            pen.line(&[(10.0, 12.0), (13.0, 17.5)]);
        }
        "altText" => {
            // A small picture with lines of text beside and below it.
            pen.rect(2.5, 3.5, 11.5, 11.0, c);
            pen.line_c(&[(3.5, 10.0), (6.0, 6.5), (8.0, 8.5), (9.0, 7.5), (10.5, 10.0)], a);
            for (x0, x1, y) in [(13.5, 17.5, 5.0), (13.5, 17.5, 8.0), (2.5, 17.5, 14.0), (2.5, 13.0, 17.0)] {
                pen.line_c(&[(x0, y), (x1, y)], c);
            }
        }
        "translate" | "language" => {
            pen.text(6.5, 7.0, 9.0, "A", c, true);
            // あ drawn as strokes, like the rest of the icon set: the interface fonts need not
            // carry Japanese (craft-fonts is optional), and a letter without a glyph drew a box.
            pen.line_c(&[(11.6, 10.8), (15.4, 10.8)], a);
            pen.line_c(&[(13.5, 8.8), (13.5, 13.9)], a);
            pen.line_c(&[(11.0, 13.9), (16.2, 13.9)], a);
            pen.circle(13.5, 16.1, 1.8, a);
            pen.line_c(&[(15.0, 17.1), (15.8, 18.0)], a);
        }
        "deleteComment" => {
            pen.closed(&[(2.5, 3.5), (17.5, 3.5), (17.5, 13.5), (9.0, 13.5), (5.0, 17.0), (5.0, 13.5), (2.5, 13.5)], c);
            pen.line_c(&[(7.5, 6.0), (12.5, 11.0)], red);
            pen.line_c(&[(12.5, 6.0), (7.5, 11.0)], red);
        }
        "prevComment" | "nextComment" => {
            pen.closed(&[(2.5, 3.5), (17.5, 3.5), (17.5, 13.5), (9.0, 13.5), (5.0, 17.0), (5.0, 13.5), (2.5, 13.5)], c);
            let pts: &[(f32, f32)] =
                if name == "nextComment" { &[(8.0, 6.0), (12.0, 8.5), (8.0, 11.0)] } else { &[(12.0, 6.0), (8.0, 8.5), (12.0, 11.0)] };
            pen.line_c(pts, a);
        }
        "showComments" => {
            pen.rect(3.0, 3.0, 17.0, 17.0, c);
            pen.frect(12.0, 3.0, 17.0, 17.0, a.linear_multiply(0.4));
        }
        "resolve" => {
            pen.closed(&[(2.5, 3.5), (17.5, 3.5), (17.5, 13.5), (9.0, 13.5), (5.0, 17.0), (5.0, 13.5), (2.5, 13.5)], c);
            pen.line_c(&[(6.5, 8.5), (9.0, 11.0), (13.5, 6.0)], green);
        }
        "trackChanges" => {
            pen.page(4.0, 2.0, 16.0, 18.0);
            pen.line_c(&[(6.0, 7.0), (14.0, 7.0)], red);
            pen.line_c(&[(6.0, 11.0), (14.0, 11.0)], a);
            pen.lines(6.0, 11.0, &[15.0]);
        }
        "markup" | "reviewingPane" => {
            pen.page(4.0, 2.0, 16.0, 18.0);
            pen.line_c(&[(6.0, 8.0), (13.0, 8.0)], red);
            pen.lines(6.0, 13.0, &[12.0]);
        }
        "accept" => {
            pen.page(4.0, 2.0, 15.0, 17.0);
            pen.line_c(&[(10.0, 14.5), (12.5, 17.0), (18.0, 11.0)], green);
        }
        "reject" => {
            pen.page(4.0, 2.0, 15.0, 17.0);
            pen.line_c(&[(11.0, 12.0), (17.0, 18.0)], red);
            pen.line_c(&[(17.0, 12.0), (11.0, 18.0)], red);
        }
        "prevChange" | "nextChange" => {
            pen.page(4.0, 2.0, 16.0, 18.0);
            let pts: &[(f32, f32)] =
                if name == "nextChange" { &[(8.5, 7.0), (11.5, 10.0), (8.5, 13.0)] } else { &[(11.5, 7.0), (8.5, 10.0), (11.5, 13.0)] };
            pen.line_c(pts, a);
        }
        "compare" | "combine" => {
            pen.page(2.0, 3.0, 10.0, 15.0);
            pen.page(10.0, 5.0, 18.0, 17.0);
            pen.line_c(&[(6.0, 18.5), (14.0, 18.5)], a);
        }
        "protect" | "restrict" | "blockAuthors" => {
            pen.rect(5.0, 9.0, 15.0, 17.5, c);
            pen.line_c(&[(7.0, 9.0), (7.0, 6.0), (10.0, 3.0), (13.0, 6.0), (13.0, 9.0)], a);
        }
        "hideInk" => {
            pen.line_c(&[(3.0, 13.0), (6.0, 8.0), (9.0, 13.0), (12.0, 8.0)], a);
            pen.line(&[(3.0, 3.0), (17.0, 17.0)]);
        }
        _ => return false,
    }
    true
}

/// Icons of one section of the set; false when `name` is not one of them.
fn paint_view_and_tables(pen: &Pen, name: &str) -> bool {
    let (c, a) = (pen.c, pen.a);
    let red = Color32::from_rgb(0xD1, 0x3B, 0x3B);
    match name {
        // View
        "readMode" => {
            pen.closed(&[(2.0, 4.0), (9.5, 5.0), (9.5, 17.0), (2.0, 16.0)], c);
            pen.closed(&[(18.0, 4.0), (10.5, 5.0), (10.5, 17.0), (18.0, 16.0)], a);
        }
        "printLayout" => {
            pen.page(4.0, 2.0, 16.0, 18.0);
            pen.lines(6.0, 14.0, &[7.0, 10.0, 13.0]);
        }
        "webLayout" => {
            pen.circle(10.0, 10.0, 7.0, c);
            pen.line_c(&[(3.0, 10.0), (17.0, 10.0)], a);
            pen.line_c(&[(10.0, 3.0), (7.0, 10.0), (10.0, 17.0)], a);
            pen.line_c(&[(10.0, 3.0), (13.0, 10.0), (10.0, 17.0)], a);
        }
        "outline" => {
            pen.fcircle(4.0, 4.5, 1.2, a);
            pen.line(&[(6.5, 4.5), (17.0, 4.5)]);
            pen.fcircle(7.0, 10.0, 1.2, a);
            pen.line(&[(9.5, 10.0), (17.0, 10.0)]);
            pen.fcircle(10.0, 15.5, 1.2, a);
            pen.line(&[(12.5, 15.5), (17.0, 15.5)]);
        }
        "draft" => pen.lines(3.0, 17.0, &[4.0, 7.0, 10.0, 13.0, 16.0]),
        // A heading mark, then lines of text.
        "markdownSource" => {
            pen.line_c(&[(4.0, 3.0), (4.0, 9.0)], a);
            pen.line_c(&[(7.5, 3.0), (7.5, 9.0)], a);
            pen.line_c(&[(2.5, 5.0), (9.0, 5.0)], a);
            pen.line_c(&[(2.5, 7.0), (9.0, 7.0)], a);
            pen.lines(3.0, 17.0, &[12.0, 15.0]);
            pen.lines(11.0, 17.0, &[4.0, 7.0]);
        }
        "focus" => {
            pen.line(&[(3.0, 7.0), (3.0, 3.0), (7.0, 3.0)]);
            pen.line(&[(13.0, 3.0), (17.0, 3.0), (17.0, 7.0)]);
            pen.line(&[(17.0, 13.0), (17.0, 17.0), (13.0, 17.0)]);
            pen.line(&[(7.0, 17.0), (3.0, 17.0), (3.0, 13.0)]);
            pen.lines(7.0, 13.0, &[8.5, 11.5]);
        }
        "immersive" => {
            pen.closed(&[(2.0, 4.0), (9.5, 5.0), (9.5, 17.0), (2.0, 16.0)], c);
            pen.closed(&[(18.0, 4.0), (10.5, 5.0), (10.5, 17.0), (18.0, 16.0)], c);
            pen.fcircle(14.0, 10.0, 2.0, a);
        }
        "vertical" => {
            pen.page(5.0, 1.0, 15.0, 9.0);
            pen.page(5.0, 11.0, 15.0, 19.0);
        }
        "sideToSide" => {
            pen.page(1.5, 4.0, 9.5, 16.0);
            pen.page(10.5, 4.0, 18.5, 16.0);
        }
        "ruler" => {
            pen.rect(2.0, 7.0, 18.0, 13.0, c);
            for x in [4.5, 7.0, 9.5, 12.0, 14.5] {
                pen.line_c(&[(x, 7.0), (x, 10.0)], a);
            }
        }
        "gridlines" => {
            pen.rect(3.0, 3.0, 17.0, 17.0, c);
            for k in [6.5, 10.0, 13.5] {
                pen.line_c(&[(k, 3.0), (k, 17.0)], a.linear_multiply(0.6));
                pen.line_c(&[(3.0, k), (17.0, k)], a.linear_multiply(0.6));
            }
        }
        "navPane" => {
            pen.rect(3.0, 3.0, 17.0, 17.0, c);
            pen.frect(3.0, 3.0, 8.0, 17.0, a.linear_multiply(0.5));
        }
        "zoom" => {
            pen.circle(8.5, 8.5, 5.5, c);
            pen.line_c(&[(12.5, 12.5), (17.5, 17.5)], a);
            pen.line(&[(6.0, 8.5), (11.0, 8.5)]);
            pen.line(&[(8.5, 6.0), (8.5, 11.0)]);
        }
        "zoomIn" | "zoomOut" => {
            pen.circle(8.5, 8.5, 5.5, c);
            pen.line_c(&[(12.5, 12.5), (17.5, 17.5)], a);
            pen.line(&[(6.0, 8.5), (11.0, 8.5)]);
            if name == "zoomIn" {
                pen.line(&[(8.5, 6.0), (8.5, 11.0)]);
            }
        }
        "zoom100" => pen.text(10.0, 10.0, 7.5, "100", a, true),
        "onePage" => pen.page(5.0, 2.0, 15.0, 18.0),
        "multiplePages" => {
            pen.page(1.5, 4.0, 9.5, 16.0);
            pen.page(10.5, 4.0, 18.5, 16.0);
        }
        "pageWidth" => {
            pen.page(4.0, 2.0, 16.0, 18.0);
            pen.line_c(&[(1.5, 10.0), (18.5, 10.0)], a);
        }
        "darkMode" => {
            pen.fcircle(10.0, 10.0, 7.0, c);
            pen.fcircle(13.0, 8.0, 6.0, Color32::from_rgba_unmultiplied(255, 255, 255, 230));
        }
        "interfaceTheme" => {
            // A window, its right half dark: light, dark or both (follow the system).
            pen.frect(10.0, 3.5, 17.5, 16.5, c);
            pen.rect(2.5, 3.5, 17.5, 16.5, c);
            pen.line_c(&[(2.5, 6.5), (10.0, 6.5)], a);
        }
        "newWindow" => {
            pen.rect(2.5, 5.0, 13.0, 15.0, c);
            pen.rect(7.0, 2.5, 17.5, 12.5, a);
        }
        "arrangeAll" => {
            pen.rect(3.0, 2.5, 17.0, 9.0, c);
            pen.rect(3.0, 11.0, 17.0, 17.5, a);
        }
        "split" => {
            pen.rect(3.0, 3.0, 17.0, 17.0, c);
            pen.line_c(&[(3.0, 10.0), (17.0, 10.0)], a);
        }
        "fullScreen" => {
            // A screen with arrows out to its four corners.
            pen.rect(2.0, 3.5, 18.0, 16.5, c);
            pen.line_c(&[(5.0, 8.5), (5.0, 6.0), (7.5, 6.0)], a);
            pen.line_c(&[(12.5, 6.0), (15.0, 6.0), (15.0, 8.5)], a);
            pen.line_c(&[(15.0, 11.5), (15.0, 14.0), (12.5, 14.0)], a);
            pen.line_c(&[(7.5, 14.0), (5.0, 14.0), (5.0, 11.5)], a);
            pen.line_c(&[(5.0, 6.0), (8.0, 8.5)], a);
            pen.line_c(&[(15.0, 6.0), (12.0, 8.5)], a);
            pen.line_c(&[(15.0, 14.0), (12.0, 11.5)], a);
            pen.line_c(&[(5.0, 14.0), (8.0, 11.5)], a);
        }
        "sideBySide" => {
            pen.rect(2.0, 4.0, 9.5, 16.0, c);
            pen.rect(10.5, 4.0, 18.0, 16.0, a);
        }
        "syncScroll" => {
            // Two windows side by side, both scrolling down.
            pen.rect(2.0, 3.0, 9.5, 17.0, c);
            pen.rect(10.5, 3.0, 18.0, 17.0, c);
            for x in [5.75, 14.25] {
                pen.line_c(&[(x, 6.0), (x, 12.0)], a);
                pen.fill(&[(x - 2.0, 11.0), (x + 2.0, 11.0), (x, 14.0)], a);
            }
        }
        "switchWindows" => {
            // A window behind another, with a title bar each.
            pen.rect(2.5, 7.0, 13.0, 17.5, c);
            pen.line_c(&[(2.5, 9.5), (13.0, 9.5)], c);
            pen.rect(7.0, 2.5, 17.5, 13.0, a);
            pen.line_c(&[(7.0, 5.0), (17.5, 5.0)], a);
        }
        "macros" => {
            pen.rect(3.0, 3.0, 17.0, 17.0, c);
            pen.fill(&[(8.0, 6.5), (8.0, 13.5), (14.0, 10.0)], a);
        }
        // A page with a filled band at the top and a style mark: the document's template.
        "documentTemplate" => {
            pen.page(4.0, 2.0, 16.0, 18.0);
            pen.frect(6.0, 5.0, 11.5, 7.0, a);
            pen.text(10.0, 13.0, 8.0, "A", a, false);
        }
        "properties" | "info" => {
            pen.circle(10.0, 10.0, 7.0, c);
            pen.line_c(&[(10.0, 9.0), (10.0, 14.5)], a);
            pen.fcircle(10.0, 6.3, 1.0, a);
        }
        // Table tools
        "insertAbove" | "insertBelow" | "insertLeft" | "insertRight" => {
            pen.rect(3.0, 3.0, 17.0, 17.0, c);
            match name {
                "insertAbove" => pen.frect(3.0, 3.0, 17.0, 8.0, a),
                "insertBelow" => pen.frect(3.0, 12.0, 17.0, 17.0, a),
                "insertLeft" => pen.frect(3.0, 3.0, 8.0, 17.0, a),
                _ => pen.frect(12.0, 3.0, 17.0, 17.0, a),
            }
        }
        "deleteTable" => {
            pen.rect(3.0, 3.0, 15.0, 15.0, c);
            pen.line(&[(3.0, 9.0), (15.0, 9.0)]);
            pen.line(&[(9.0, 3.0), (9.0, 15.0)]);
            pen.line_c(&[(12.0, 12.0), (18.0, 18.0)], red);
            pen.line_c(&[(18.0, 12.0), (12.0, 18.0)], red);
        }
        "merge" => {
            pen.rect(3.0, 5.0, 17.0, 15.0, c);
            pen.line_c(&[(5.0, 10.0), (15.0, 10.0)], a);
            pen.line_c(&[(7.0, 8.0), (5.0, 10.0), (7.0, 12.0)], a);
            pen.line_c(&[(13.0, 8.0), (15.0, 10.0), (13.0, 12.0)], a);
        }
        "splitCells" | "splitTable" => {
            pen.rect(3.0, 5.0, 17.0, 15.0, c);
            pen.line_c(&[(10.0, 5.0), (10.0, 15.0)], a);
        }
        "autofit" | "distributeRows" | "distributeCols" | "rowHeight" | "colWidth" => {
            pen.rect(3.0, 4.0, 17.0, 16.0, c);
            pen.line_c(&[(5.0, 10.0), (15.0, 10.0)], a);
            pen.line_c(&[(7.0, 8.0), (5.0, 10.0), (7.0, 12.0)], a);
            pen.line_c(&[(13.0, 8.0), (15.0, 10.0), (13.0, 12.0)], a);
        }
        "cellAlign" => {
            pen.rect(3.0, 3.0, 17.0, 17.0, c);
            pen.lines(6.0, 14.0, &[8.5, 11.5]);
        }
        "textDirection" => {
            pen.text(9.0, 10.0, 10.0, "A", c, false);
            pen.line_c(&[(15.5, 4.0), (15.5, 16.0)], a);
            pen.line_c(&[(13.5, 14.0), (15.5, 16.0), (17.5, 14.0)], a);
        }
        "cellMargins" => {
            pen.rect(3.0, 3.0, 17.0, 17.0, c);
            pen.rect(6.0, 6.0, 14.0, 14.0, a);
        }
        "repeatHeader" => {
            pen.frect(3.0, 3.0, 17.0, 7.0, a);
            pen.rect(3.0, 3.0, 17.0, 17.0, c);
            pen.line(&[(3.0, 12.0), (17.0, 12.0)]);
        }
        "toText" => {
            pen.rect(3.0, 3.0, 11.0, 11.0, c);
            pen.lines(9.0, 17.0, &[14.0, 17.0]);
        }
        "formula" => pen.text(10.0, 10.0, 12.0, "fx", a, false),
        // A calculated table: a grid whose last column is totalled.
        "calcTable" => {
            pen.rect(2.5, 3.0, 13.0, 13.5, c);
            pen.line(&[(2.5, 6.5), (13.0, 6.5)]);
            pen.line(&[(2.5, 10.0), (13.0, 10.0)]);
            pen.line(&[(7.75, 3.0), (7.75, 13.5)]);
            pen.text(15.0, 15.5, 10.0, "Σ", a, true);
        }
        // An exercise: a sheet with a title bar, lettered questions and a check mark.
        "exercise" => {
            pen.rect(4.0, 2.5, 16.0, 17.5, c);
            pen.frect(4.0, 2.5, 16.0, 5.5, a);
            pen.lines(6.0, 14.0, &[8.5, 11.0]);
            pen.line_c(&[(6.5, 14.5), (8.0, 16.0), (11.5, 12.5)], a);
        }
        "addQuestion" => {
            pen.text(8.0, 10.0, 12.0, "?", c, true);
            pen.line_c(&[(14.0, 12.0), (14.0, 18.0)], a);
            pen.line_c(&[(11.0, 15.0), (17.0, 15.0)], a);
        }
        // Exercise properties: a sheet with a data grid.
        "exerciseProperties" => {
            pen.rect(3.0, 3.0, 17.0, 17.0, c);
            pen.line(&[(3.0, 7.5), (17.0, 7.5)]);
            pen.line(&[(8.0, 3.0), (8.0, 17.0)]);
            pen.lines(10.0, 15.0, &[11.0, 14.0]);
            pen.fcircle(5.5, 11.0, 0.9, a);
            pen.fcircle(5.5, 14.0, 0.9, a);
        }
        "addSubQuestion" => {
            pen.text(6.0, 7.0, 9.0, "?", c, true);
            pen.text(12.0, 14.0, 9.0, "?", a, true);
            pen.line_c(&[(6.0, 11.0), (6.0, 14.0), (9.0, 14.0)], c);
        }
        "resultOf" => {
            pen.text(9.0, 9.0, 10.0, "x=", c, false);
            pen.line_c(&[(12.0, 15.0), (14.0, 17.0), (18.0, 12.0)], a);
        }
        "inlineExpr" => {
            pen.text(4.5, 10.0, 11.0, "{", a, true);
            pen.text(10.0, 10.0, 9.5, "x", c, false);
            pen.text(15.5, 10.0, 11.0, "}", a, true);
        }
        "gradingScale" => {
            pen.rect(3.0, 2.5, 17.0, 17.5, c);
            pen.line(&[(10.0, 2.5), (10.0, 17.5)]);
            pen.line_c(&[(3.0, 6.5), (17.0, 6.5)], a);
            pen.lines(4.8, 8.2, &[9.5, 12.5, 15.2]);
            pen.lines(11.8, 15.2, &[9.5, 12.5, 15.2]);
        }
        // DSA, reading: widely spaced letters over a reading ruler.
        "dsaReading" => {
            pen.text(5.5, 8.5, 11.0, "A", c, true);
            pen.text(14.0, 9.5, 11.0, "a", c, true);
            pen.line_c(&[(2.5, 16.0), (17.5, 16.0)], a);
        }
        // DSA, writing: graph paper with a pen stroke across it.
        "dsaWriting" => {
            pen.rect(3.0, 3.0, 17.0, 17.0, c);
            pen.line(&[(3.0, 10.0), (17.0, 10.0)]);
            pen.line(&[(10.0, 3.0), (10.0, 17.0)]);
            pen.line_c(&[(5.0, 14.5), (7.5, 12.0), (9.5, 14.5), (12.0, 12.0), (14.5, 14.5)], a);
        }
        // DSA, maths and memory: the data in a frame.
        "dsaMath" => {
            pen.rect(2.5, 4.5, 17.5, 15.5, a);
            pen.text(10.0, 10.0, 8.5, "1+2", c, true);
        }
        "checkAssessment" => {
            let green = Color32::from_rgb(0x2E, 0x8B, 0x57);
            pen.page(3.5, 2.0, 15.0, 17.5);
            pen.lines(5.5, 12.5, &[6.5, 9.5]);
            pen.line_c(&[(9.5, 14.0), (12.0, 16.5), (17.5, 10.5)], green);
        }
        "exportPack" => {
            pen.rect(2.5, 4.5, 11.5, 16.5, c);
            pen.rect(5.0, 2.5, 14.0, 14.5, c);
            pen.line_c(&[(10.5, 12.0), (18.0, 12.0)], a);
            pen.line_c(&[(15.0, 9.0), (18.0, 12.0), (15.0, 15.0)], a);
        }
        // Questions going out: a page with a question mark, an arrow leaving it.
        "exportMoodle" => {
            pen.rect(2.5, 3.5, 12.5, 16.5, c);
            pen.text(7.5, 10.0, 9.0, "?", a, true);
            pen.line_c(&[(11.0, 12.5), (18.0, 12.5)], a);
            pen.line_c(&[(15.0, 9.5), (18.0, 12.5), (15.0, 15.5)], a);
        }
        "generateVariants" => {
            pen.rect(2.5, 4.0, 9.5, 13.0, c);
            pen.text(6.0, 8.5, 7.5, "A", c, true);
            pen.rect(10.5, 7.0, 17.5, 16.0, a);
            pen.text(14.0, 11.5, 7.5, "B", a, true);
        }
        // A new calculation: an equals sign beside x.
        "calculation" => pen.text(10.0, 10.0, 12.0, "x=", a, false),
        // Steps: three aligned lines, the last one a result.
        "steps" => {
            pen.lines(4.0, 16.0, &[5.5, 10.0]);
            pen.line_c(&[(4.0, 14.5), (16.0, 14.5)], a);
            pen.text(9.5, 10.0, 7.0, "=", c, false);
        }
        "numberFormat" => pen.text(10.0, 10.0, 9.0, "0.00", a, false),
        // The result of one calculation: its `=` and its unit.
        "calcResult" => {
            pen.text(5.0, 10.0, 9.0, "=", c, false);
            pen.text(13.0, 10.0, 8.5, "m³", a, false);
        }
        "moreDigits" => {
            pen.text(8.0, 7.0, 8.0, ".0", c, false);
            pen.text(11.0, 15.0, 8.0, ".00", a, false);
        }
        "fewerDigits" => {
            pen.text(11.0, 7.0, 8.0, ".00", c, false);
            pen.text(8.0, 15.0, 8.0, ".0", a, false);
        }
        // CAD editor tools (docs/cad.md).
        "cadLine" => {
            pen.line_c(&[(3.0, 16.0), (17.0, 4.0)], c);
            pen.fcircle(3.0, 16.0, 1.6, a);
            pen.fcircle(17.0, 4.0, 1.6, a);
        }
        // Tangent line: a line along the top of two circles, touching each.
        "cadLineTan" => {
            pen.circle(6.0, 12.0, 3.5, c);
            pen.circle(14.0, 12.0, 3.5, c);
            pen.line_c(&[(2.0, 8.5), (18.0, 8.5)], a);
            pen.fcircle(6.0, 8.5, 1.3, a);
            pen.fcircle(14.0, 8.5, 1.3, a);
        }
        "cadPolyline" => {
            pen.line_c(&[(3.0, 15.0), (7.0, 5.0), (13.0, 13.0), (17.0, 4.0)], c);
            pen.fcircle(7.0, 5.0, 1.3, a);
            pen.fcircle(13.0, 13.0, 1.3, a);
        }
        "cadRect" => {
            pen.rect(3.5, 5.0, 16.5, 15.0, c);
            pen.fcircle(3.5, 15.0, 1.4, a);
            pen.fcircle(16.5, 5.0, 1.4, a);
        }
        "cadCircle" => {
            pen.circle(10.0, 10.0, 6.5, c);
            pen.fcircle(10.0, 10.0, 1.3, a);
            pen.line_c(&[(10.0, 10.0), (16.5, 10.0)], a);
        }
        // The Circle ways (the Circle split button's menu): what each is given, in the accent.
        // Centre and diameter: the whole diameter through the centre, ticked at its ends.
        "cadCircleD" => {
            pen.circle(10.0, 10.0, 6.5, c);
            pen.line_c(&[(3.5, 10.0), (16.5, 10.0)], a);
            pen.fcircle(10.0, 10.0, 1.3, a);
            pen.line_c(&[(3.5, 8.0), (3.5, 12.0)], a);
            pen.line_c(&[(16.5, 8.0), (16.5, 12.0)], a);
        }
        // Two points: the ends of a diameter, no centre given.
        "cadCircle2P" => {
            pen.circle(10.0, 10.0, 6.5, c);
            pen.fcircle(5.4, 14.6, 1.8, a);
            pen.fcircle(14.6, 5.4, 1.8, a);
        }
        // Three points on the circle.
        "cadCircle3P" => {
            pen.circle(10.0, 10.0, 6.5, c);
            pen.fcircle(10.0, 3.5, 1.8, a);
            pen.fcircle(4.4, 13.3, 1.8, a);
            pen.fcircle(15.6, 13.3, 1.8, a);
        }
        // Tangent, tangent, radius: in a corner, touching both sides, with its radius.
        "cadCircleTTR" => {
            pen.line_c(&[(3.0, 2.5), (3.0, 17.5)], c);
            pen.line_c(&[(2.0, 16.5), (18.0, 16.5)], c);
            pen.circle(9.0, 10.5, 6.0, c);
            pen.line_c(&[(9.0, 10.5), (13.2, 6.3)], a);
            pen.fcircle(3.0, 10.5, 1.5, a);
            pen.fcircle(9.0, 16.5, 1.5, a);
        }
        // Tangent, tangent, tangent: inside a triangle, touching its three sides.
        "cadCircleTTT" => {
            pen.closed(&[(2.0, 17.0), (18.0, 17.0), (10.0, 3.0)], c);
            pen.circle(10.0, 12.36, 4.64, c);
            pen.fcircle(10.0, 17.0, 1.4, a);
            pen.fcircle(5.97, 10.06, 1.4, a);
            pen.fcircle(14.03, 10.06, 1.4, a);
        }
        // Arc, by its ways.
        "cadArc" | "cadArc3P" | "cadArcSCE" | "cadArcSER" => arc_icon(pen, name),
        "cadPoint" => {
            pen.fcircle(10.0, 10.0, 2.2, a);
            pen.line_c(&[(4.0, 10.0), (7.0, 10.0)], c);
            pen.line_c(&[(13.0, 10.0), (16.0, 10.0)], c);
        }
        "cadText" => pen.text(10.0, 10.0, 13.0, "A", c, true),
        "cadDim" | "cadDimH" | "cadDimV" => {
            pen.line_c(&[(3.0, 13.0), (17.0, 13.0)], c);
            pen.line_c(&[(3.0, 9.0), (3.0, 16.0)], c);
            pen.line_c(&[(17.0, 9.0), (17.0, 16.0)], c);
            pen.text(
                10.0,
                7.0,
                8.0,
                if name == "cadDimV" {
                    "V"
                } else if name == "cadDimH" {
                    "H"
                } else {
                    "↔"
                },
                a,
                false,
            );
        }
        // Continue: two dimensions end to end on one line; Baseline: two stacked from one start.
        "cadDimCont" => {
            pen.line_c(&[(2.0, 10.0), (18.0, 10.0)], c);
            for x in [2.0, 9.0, 18.0] {
                pen.line_c(&[(x, 6.0), (x, 17.0)], c);
            }
            pen.line_c(&[(7.5, 11.5), (10.5, 8.5)], a);
        }
        // Total Row: a table whose last row is marked with a sum sign.
        "calcTotal" => {
            pen.line_c(&[(2.0, 3.0), (18.0, 3.0), (18.0, 17.0), (2.0, 17.0), (2.0, 3.0)], c);
            pen.line_c(&[(2.0, 7.0), (18.0, 7.0)], c);
            pen.line_c(&[(2.0, 12.0), (18.0, 12.0)], c);
            pen.text(10.0, 14.5, 6.5, "Σ", a, false);
        }
        // Column Total: a table with one column picked out, a sum sign at its foot.
        "calcColumnTotal" => {
            pen.line_c(&[(2.0, 3.0), (18.0, 3.0), (18.0, 17.0), (2.0, 17.0), (2.0, 3.0)], c);
            pen.line_c(&[(2.0, 7.0), (18.0, 7.0)], c);
            pen.line_c(&[(7.5, 3.0), (7.5, 17.0)], c);
            pen.line_c(&[(12.5, 3.0), (12.5, 17.0), (18.0, 17.0), (18.0, 3.0), (12.5, 3.0)], a);
            pen.text(15.25, 14.0, 6.0, "Σ", a, false);
        }
        // A level mark: the triangle on its tip, half filled, the line and a value over it.
        "cadLevel" => {
            pen.line_c(&[(2.0, 16.0), (10.0, 16.0)], c);
            pen.line_c(&[(6.0, 16.0), (3.0, 11.0), (9.0, 11.0), (6.0, 16.0)], c);
            pen.line_c(&[(6.0, 16.0), (8.0, 12.0), (6.0, 12.0)], a);
            pen.line_c(&[(3.0, 11.0), (18.0, 11.0)], c);
            pen.text(13.0, 7.0, 7.0, "±", a, false);
        }
        // Flip: a dimension above a line, an arrow round to its place below.
        "cadFlip" => {
            pen.line_c(&[(3.0, 10.0), (13.0, 10.0)], c);
            pen.line_c(&[(3.0, 5.0), (13.0, 5.0)], c);
            pen.line_c(&[(3.0, 3.0), (3.0, 7.0)], c);
            pen.line_c(&[(13.0, 3.0), (13.0, 7.0)], c);
            pen.line_c(&[(16.0, 5.0), (17.5, 8.0), (17.5, 12.0), (16.0, 15.0)], a);
            pen.line_c(&[(14.0, 13.5), (16.0, 15.0), (17.5, 13.0)], a);
            pen.line_c(&[(3.0, 15.0), (13.0, 15.0)], a);
        }
        "cadDimBase" => {
            pen.line_c(&[(3.0, 13.0), (11.0, 13.0)], c);
            pen.line_c(&[(3.0, 7.0), (17.0, 7.0)], c);
            pen.line_c(&[(3.0, 4.0), (3.0, 17.0)], a);
            pen.line_c(&[(11.0, 11.0), (11.0, 17.0)], c);
            pen.line_c(&[(17.0, 5.0), (17.0, 17.0)], c);
        }
        // Layer states: shown (an eye) or hidden (crossed out), locked or not, printed or not.
        "cadEye" | "cadEyeOff" => {
            pen.line_c(&[(2.0, 10.0), (5.0, 6.5), (10.0, 5.0), (15.0, 6.5), (18.0, 10.0), (15.0, 13.5), (10.0, 15.0), (5.0, 13.5), (2.0, 10.0)], c);
            pen.fcircle(10.0, 10.0, 2.6, a);
            if name == "cadEyeOff" {
                pen.line_c(&[(3.5, 16.5), (16.5, 3.5)], c);
            }
        }
        "cadLock" | "cadUnlock" => {
            pen.rect(4.5, 9.0, 15.5, 17.0, c);
            let right = if name == "cadLock" { 13.0 } else { 17.5 };
            let top = if name == "cadLock" { 9.0 } else { 6.5 };
            pen.line_c(&[(7.0, 9.0), (7.0, 6.0), (8.5, 3.5), (11.5, 3.5), (13.0, 6.0), (13.0, top)], c);
            if name == "cadUnlock" {
                pen.line_c(&[(13.0, 6.0), (right, 6.0)], c);
            }
            pen.fcircle(10.0, 12.5, 1.2, a);
        }
        "cadNoPrint" => {
            pen.rect(6.0, 2.5, 14.0, 7.0, c);
            pen.rect(2.5, 7.0, 17.5, 14.0, c);
            pen.line_c(&[(3.5, 18.0), (16.5, 2.0)], a);
        }
        // Modify: rotate (an arc with its arrowhead), scale (a small and a large square),
        // mirror (a shape, its axis and its image), offset (a line and its parallel).
        "cadRotate" => {
            pen.line_c(
                &[(15.5, 6.0), (12.5, 4.0), (9.0, 3.8), (5.5, 5.5), (3.5, 9.0), (3.8, 12.5), (6.0, 15.5), (9.5, 17.0), (13.0, 16.2), (15.8, 13.5)],
                c,
            );
            pen.fill(&[(17.5, 3.5), (17.0, 8.5), (12.5, 6.5)], a);
            pen.fcircle(10.0, 10.5, 1.3, a);
        }
        "cadScale" => {
            pen.rect(3.0, 11.0, 9.0, 17.0, c);
            pen.rect(3.0, 3.0, 17.0, 17.0, a);
            pen.line_c(&[(9.0, 11.0), (14.5, 5.5)], c);
        }
        "cadMirror" => {
            pen.line_c(&[(10.0, 2.0), (10.0, 18.0)], a);
            pen.closed(&[(8.0, 5.0), (8.0, 15.0), (3.0, 15.0)], c);
            pen.closed(&[(12.0, 5.0), (12.0, 15.0), (17.0, 15.0)], c);
        }
        // Offset: a rounded corner and its copy at a distance, parallel all along (the arc
        // round the same centre), the distance between them marked with an arrow.
        "cadOffset" => {
            pen.line_c(&[(9.0, 18.0), (9.0, 13.0), (9.3, 11.5), (10.2, 10.2), (11.5, 9.3), (13.0, 9.0), (18.0, 9.0)], c);
            pen.line_c(&[(3.0, 18.0), (3.0, 13.0), (3.8, 9.2), (5.9, 5.9), (9.2, 3.8), (13.0, 3.0), (18.0, 3.0)], a);
            pen.line_c(&[(16.0, 9.0), (16.0, 6.5)], a);
            pen.fill(&[(16.0, 4.0), (14.4, 6.6), (17.6, 6.6)], a);
        }
        // Trim (a cutting edge, the line kept up to it, the piece cut away dashed), extend (a
        // line running on to a boundary), fillet (a corner rounded), chamfer (a corner cut).
        "cadTrim" => {
            pen.line_c(&[(11.0, 2.5), (11.0, 17.5)], c);
            pen.line_c(&[(2.5, 10.0), (11.0, 10.0)], c);
            pen.line_c(&[(13.0, 10.0), (14.5, 10.0)], a);
            pen.line_c(&[(16.0, 10.0), (17.5, 10.0)], a);
            pen.line_c(&[(13.5, 6.5), (17.0, 13.5)], a);
            pen.line_c(&[(13.5, 13.5), (17.0, 6.5)], a);
        }
        "cadExtend" => {
            pen.line_c(&[(16.5, 2.5), (16.5, 17.5)], c);
            pen.line_c(&[(2.5, 10.0), (8.0, 10.0)], c);
            pen.line_c(&[(8.0, 10.0), (15.0, 10.0)], a);
            pen.fill(&[(16.0, 10.0), (12.5, 8.0), (12.5, 12.0)], a);
        }
        "cadFillet" => {
            pen.line_c(&[(3.0, 4.0), (3.0, 10.0)], c);
            pen.line_c(&[(3.0, 10.0), (3.5, 12.6), (5.0, 14.9), (7.4, 16.5), (10.0, 17.0)], a);
            pen.line_c(&[(10.0, 17.0), (17.0, 17.0)], c);
        }
        // Stretch (a shape with one side pulled out, the window dashed), explode (pieces flying
        // apart), join (two pieces meeting at a dot), match (a brush over a line), arrays (a grid
        // of squares; dots round a centre).
        "cadStretch" => {
            pen.line_c(&[(3.0, 6.0), (3.0, 15.0), (8.0, 15.0)], c);
            pen.line_c(&[(3.0, 6.0), (8.0, 6.0)], c);
            pen.line_c(&[(8.0, 6.0), (16.0, 6.0), (16.0, 15.0), (8.0, 15.0)], a);
            pen.line_c(&[(12.0, 3.0), (13.5, 3.0)], c);
            pen.line_c(&[(15.5, 3.0), (17.5, 3.0), (17.5, 5.0)], c);
            pen.line_c(&[(17.5, 16.0), (17.5, 18.0), (15.5, 18.0)], c);
            pen.line_c(&[(13.5, 18.0), (12.0, 18.0)], c);
        }
        "cadExplode" => {
            pen.line_c(&[(3.0, 8.0), (8.0, 3.0)], c);
            pen.line_c(&[(12.0, 3.0), (17.0, 8.0)], c);
            pen.line_c(&[(17.0, 12.0), (12.0, 17.0)], c);
            pen.line_c(&[(8.0, 17.0), (3.0, 12.0)], c);
            pen.fcircle(10.0, 10.0, 1.6, a);
        }
        "cadJoin" => {
            pen.line_c(&[(2.5, 15.0), (10.0, 10.0)], c);
            pen.line_c(&[(10.0, 10.0), (17.5, 5.0)], c);
            pen.fcircle(10.0, 10.0, 2.0, a);
        }
        "cadMatch" => {
            pen.line_c(&[(2.5, 17.0), (17.5, 17.0)], a);
            pen.fill(&[(9.0, 9.0), (14.0, 9.0), (14.0, 13.5), (9.0, 13.5)], a);
            pen.line_c(&[(11.5, 9.0), (11.5, 3.0)], c);
            pen.rect(9.0, 9.0, 14.0, 13.5, c);
        }
        "cadArrayRect" => {
            for (x, y) in [(3.0, 3.0), (11.0, 3.0), (3.0, 11.0), (11.0, 11.0)] {
                pen.rect(x, y, x + 6.0, y + 6.0, if x == 3.0 && y == 3.0 { a } else { c });
            }
        }
        "cadArrayPolar" => {
            pen.circle(10.0, 10.0, 6.5, c);
            for k in 0..6 {
                let t = k as f32 * std::f32::consts::TAU / 6.0;
                pen.fcircle(10.0 + 6.5 * t.cos(), 10.0 + 6.5 * t.sin(), 1.7, if k == 0 { a } else { c });
            }
        }
        // Blocks: objects (a circle and a line) gathered in a frame with their base point;
        // the frame placed by its base point at the end of an arrow.
        "cadBlockCreate" => {
            pen.rect(2.5, 2.5, 17.5, 17.5, a);
            pen.circle(8.0, 8.0, 3.2, c);
            pen.line_c(&[(6.0, 15.0), (15.0, 6.0)], c);
            pen.fcircle(2.5, 17.5, 1.8, a);
        }
        "cadBlockInsert" => {
            pen.rect(8.0, 2.5, 17.5, 12.0, c);
            pen.circle(12.75, 7.25, 2.5, c);
            pen.line_c(&[(2.5, 17.5), (7.0, 13.0)], a);
            pen.line_c(&[(4.0, 13.0), (7.0, 13.0), (7.0, 16.0)], a);
            pen.fcircle(8.0, 12.0, 1.6, a);
        }
        "cadChamfer" => {
            pen.line_c(&[(3.0, 4.0), (3.0, 11.0)], c);
            pen.line_c(&[(3.0, 11.0), (9.0, 17.0)], a);
            pen.line_c(&[(9.0, 17.0), (17.0, 17.0)], c);
        }
        // A hatch: a square region filled with slanted lines.
        "cadHatch" => {
            pen.rect(3.0, 3.0, 17.0, 17.0, c);
            for k in [0.0, 4.5, 9.0] {
                pen.line_c(&[(3.0 + k, 17.0), (17.0, 3.0 + k)], a);
                if k > 0.0 {
                    pen.line_c(&[(3.0, 17.0 - k), (17.0 - k, 3.0)], a);
                }
            }
        }
        // A hatched strip: a line with short slanted strokes along one side.
        "cadStrip" => {
            pen.line_c(&[(2.0, 7.0), (18.0, 7.0)], c);
            for x in [3.0, 6.5, 10.0, 13.5] {
                pen.line_c(&[(x, 8.0), (x + 3.5, 13.0)], a);
            }
        }
        // Underlay: a sheet behind (dimmed), a sheet in front drawn over it.
        "cadUnderlay" => {
            pen.rect(2.0, 2.0, 13.0, 13.0, c.gamma_multiply(0.45));
            pen.line_c(&[(4.0, 10.0), (9.0, 5.0)], c.gamma_multiply(0.45));
            pen.rect(7.0, 7.0, 18.0, 18.0, c);
            pen.line_c(&[(9.0, 15.0), (14.0, 10.0)], a);
        }
        // Slope ticks (a cut's crest): a line with ticks square to it on one side, long and
        // short in turn.
        "cadSlope" => {
            pen.line_c(&[(2.0, 6.0), (18.0, 6.0)], c);
            for (i, x) in [3.0, 6.5, 10.0, 13.5, 17.0].into_iter().enumerate() {
                let len = if i % 2 == 0 { 9.0 } else { 4.5 };
                pen.line_c(&[(x, 7.0), (x, 7.0 + len)], a);
            }
        }
        // Flip a strip to the other side: a line, slanted strokes above it, an arrow round to
        // the side below.
        "cadStripFlip" => {
            pen.line_c(&[(2.0, 10.0), (13.0, 10.0)], c);
            for x in [3.0, 6.5, 10.0] {
                pen.line_c(&[(x, 9.0), (x + 2.5, 5.0)], c);
            }
            pen.line_c(&[(15.5, 5.0), (17.5, 8.0), (17.5, 12.0), (15.5, 15.0)], a);
            pen.line_c(&[(13.5, 13.5), (15.5, 15.0), (17.5, 13.0)], a);
            for x in [3.0, 6.5, 10.0] {
                pen.line_c(&[(x, 11.0), (x + 2.5, 15.0)], a);
            }
        }
        // Layers: three sheets stacked, the top one in the accent.
        "cadLayers" => {
            pen.line_c(&[(2.0, 13.0), (10.0, 17.0), (18.0, 13.0)], c);
            pen.line_c(&[(2.0, 10.0), (10.0, 14.0), (18.0, 10.0)], c);
            pen.fill(&[(10.0, 3.0), (18.0, 7.0), (10.0, 11.0), (2.0, 7.0)], a);
        }
        // The drawing editor's pointer: the crosshair with the pickbox, not an arrow.
        "cadSelect" => {
            pen.line_c(&[(2.0, 10.0), (7.0, 10.0)], c);
            pen.line_c(&[(13.0, 10.0), (18.0, 10.0)], c);
            pen.line_c(&[(10.0, 2.0), (10.0, 7.0)], c);
            pen.line_c(&[(10.0, 13.0), (10.0, 18.0)], c);
            pen.rect(7.0, 7.0, 13.0, 13.0, a);
        }
        "cadMove" => {
            pen.line_c(&[(10.0, 3.0), (10.0, 17.0)], c);
            pen.line_c(&[(3.0, 10.0), (17.0, 10.0)], c);
            pen.fill(&[(10.0, 2.0), (8.0, 5.0), (12.0, 5.0)], a);
            pen.fill(&[(10.0, 18.0), (8.0, 15.0), (12.0, 15.0)], a);
            pen.fill(&[(2.0, 10.0), (5.0, 8.0), (5.0, 12.0)], a);
            pen.fill(&[(18.0, 10.0), (15.0, 8.0), (15.0, 12.0)], a);
        }
        "cadCopy" => {
            pen.rect(3.0, 3.0, 12.0, 12.0, c);
            pen.rect(8.0, 8.0, 17.0, 17.0, a);
        }
        "cadDelete" => {
            pen.line_c(&[(5.0, 5.0), (15.0, 15.0)], a);
            pen.line_c(&[(15.0, 5.0), (5.0, 15.0)], a);
        }
        "cadSnap" => {
            pen.rect(6.0, 6.0, 14.0, 14.0, a);
            pen.line_c(&[(2.0, 10.0), (18.0, 10.0)], c);
            pen.line_c(&[(10.0, 2.0), (10.0, 18.0)], c);
        }
        // Object snaps: their markers (an accent symbol on a grey line).
        "cadSnapEnd" => {
            pen.line_c(&[(2.0, 15.0), (10.0, 10.0)], c);
            pen.rect(7.0, 7.0, 13.0, 13.0, a);
        }
        "cadSnapMid" => {
            pen.line_c(&[(2.0, 14.0), (18.0, 14.0)], c);
            pen.line_c(&[(10.0, 5.0), (15.0, 14.0), (5.0, 14.0), (10.0, 5.0)], a);
        }
        "cadSnapCenter" => {
            pen.circle(10.0, 10.0, 7.0, c);
            pen.circle(10.0, 10.0, 2.5, a);
        }
        "cadSnapInt" => {
            pen.line_c(&[(3.0, 17.0), (17.0, 3.0)], c);
            pen.line_c(&[(3.0, 3.0), (17.0, 17.0)], c);
            pen.line_c(&[(7.0, 7.0), (13.0, 13.0)], a);
            pen.line_c(&[(13.0, 7.0), (7.0, 13.0)], a);
        }
        "cadSnapPerp" => {
            pen.line_c(&[(3.0, 16.0), (17.0, 16.0)], c);
            pen.line_c(&[(7.0, 4.0), (7.0, 16.0)], a);
            pen.line_c(&[(7.0, 12.0), (11.0, 12.0), (11.0, 16.0)], a);
        }
        "cadSnapTan" => {
            pen.circle(10.0, 12.0, 5.0, c);
            pen.line_c(&[(3.0, 7.0), (17.0, 7.0)], a);
        }
        "cadSnapQuad" => {
            pen.circle(10.0, 10.0, 7.0, c);
            pen.line_c(&[(17.0, 7.0), (19.0, 10.0), (17.0, 13.0), (15.0, 10.0), (17.0, 7.0)], a);
        }
        "cadSnapNode" => {
            pen.circle(10.0, 10.0, 5.0, a);
            pen.line_c(&[(7.0, 7.0), (13.0, 13.0)], a);
            pen.line_c(&[(13.0, 7.0), (7.0, 13.0)], a);
        }
        "cadSnapNear" => {
            pen.line_c(&[(2.0, 16.0), (18.0, 4.0)], c);
            pen.line_c(&[(6.0, 6.0), (14.0, 6.0), (6.0, 14.0), (14.0, 14.0), (6.0, 6.0)], a);
        }
        // The picture's frame: a dashed edge with the outside shaded.
        "cadFrame" => {
            pen.rect(2.0, 2.0, 18.0, 18.0, c);
            pen.rect(6.0, 6.0, 14.0, 14.0, a);
            pen.line_c(&[(2.0, 4.0), (6.0, 4.0)], c);
            pen.line_c(&[(14.0, 16.0), (18.0, 16.0)], c);
        }
        "cadOrtho" => {
            pen.line_c(&[(4.0, 4.0), (4.0, 16.0), (16.0, 16.0)], a);
            pen.line_c(&[(4.0, 12.0), (8.0, 12.0), (8.0, 16.0)], c);
        }
        "cadGrid" => {
            pen.lines(3.0, 17.0, &[5.0, 10.0, 15.0]);
            pen.line_c(&[(5.0, 3.0), (5.0, 17.0)], c);
            pen.line_c(&[(10.0, 3.0), (10.0, 17.0)], c);
            pen.line_c(&[(15.0, 3.0), (15.0, 17.0)], c);
        }
        "cadFit" => {
            pen.rect(3.0, 3.0, 17.0, 17.0, c);
            pen.rect(7.0, 7.0, 13.0, 13.0, a);
        }
        "cadClose" => {
            pen.rect(3.0, 3.0, 17.0, 17.0, c);
            pen.line_c(&[(7.0, 7.0), (13.0, 13.0)], a);
            pen.line_c(&[(13.0, 7.0), (7.0, 13.0)], a);
        }
        "cadEdit" => {
            pen.rect(3.0, 7.0, 13.0, 17.0, c);
            pen.line_c(&[(9.0, 13.0), (17.0, 5.0)], a);
            pen.fill(&[(16.0, 3.5), (18.5, 6.0), (17.0, 7.5), (14.5, 5.0)], a);
        }
        // Graph paper: a sheet ruled in squares, every third line heavier.
        "graphPaper" => {
            let faint = a.linear_multiply(0.55);
            for k in 1..6 {
                let at = 3.0 + 2.5 * k as f32;
                let col = if k == 3 { a } else { faint };
                pen.line_c(&[(at, 3.5), (at, 18.0)], col);
                pen.line_c(&[(4.0, at + 0.5), (16.0, at + 0.5)], col);
            }
            pen.rect(4.0, 3.0, 16.0, 18.5, c);
        }
        // Graph paper properties: a corner of the grid with a slider beside it.
        "graphPaperProperties" => {
            let faint = a.linear_multiply(0.55);
            for at in [6.0, 9.0, 12.0] {
                pen.line_c(&[(at, 3.0), (at, 14.0)], faint);
                pen.line_c(&[(3.0, at), (14.0, at)], faint);
            }
            pen.rect(3.0, 3.0, 14.0, 14.0, c);
            pen.line(&[(3.0, 17.5), (17.0, 17.5)]);
            pen.frect(11.0, 15.5, 13.0, 19.5, a);
        }
        // A CAD drawing: a part with a dimension line and its ticks.
        "cad" => {
            pen.rect(4.0, 8.0, 16.0, 17.0, c);
            pen.circle(10.0, 12.5, 2.0, c);
            pen.line(&[(4.0, 4.0), (16.0, 4.0)]);
            pen.line(&[(4.0, 2.5), (4.0, 6.5)]);
            pen.line(&[(16.0, 2.5), (16.0, 6.5)]);
            pen.line(&[(3.0, 5.0), (5.0, 3.0)]);
            pen.line(&[(15.0, 5.0), (17.0, 3.0)]);
        }
        // Student preview in the CAD editor: a frame with the base line solid and the solution trace dashed.
        "studentPreview" => {
            pen.rect(3.0, 3.0, 17.0, 17.0, c);
            pen.line_c(&[(5.5, 13.5), (14.5, 13.5)], c);
            pen.line_c(&[(5.5, 13.5), (7.5, 10.5)], a);
            pen.line_c(&[(9.0, 8.2), (10.5, 6.0)], a);
            pen.line_c(&[(11.8, 8.2), (13.8, 12.0)], a);
        }
        // A scientific Cartesian plot: orthogonal axes with arrowheads and a smooth curve in accent.
        "plot" => {
            pen.line_c(&[(3.5, 16.5), (17.5, 16.5)], c);
            pen.line_c(&[(4.5, 17.5), (4.5, 3.0)], c);
            pen.line_c(&[(15.5, 15.0), (17.5, 16.5), (15.5, 18.0)], c);
            pen.line_c(&[(3.0, 5.0), (4.5, 3.0), (6.0, 5.0)], c);
            let curve: Vec<(f32, f32)> = (0..=16)
                .map(|i| {
                    let t = i as f32 / 16.0;
                    let x = 5.0 + 11.5 * t;
                    let y = 13.5 - 7.5 * (t * std::f32::consts::PI * 1.15).sin() - 2.0 * t;
                    (x, y)
                })
                .collect();
            pen.line_c(&curve, a);
        }
        // Plot properties: axes and curve above a small slider bar.
        "plotProperties" => {
            pen.line_c(&[(3.5, 13.5), (16.5, 13.5)], c);
            pen.line_c(&[(4.5, 14.5), (4.5, 3.0)], c);
            pen.line_c(&[(5.0, 12.0), (8.0, 6.5), (11.5, 9.5), (15.5, 4.5)], a);
            pen.line(&[(3.0, 17.5), (17.0, 17.5)]);
            pen.frect(10.5, 15.5, 12.5, 19.5, a);
        }
        "selectTable" => {
            pen.rect(3.0, 3.0, 17.0, 17.0, c);
            pen.fill(&[(8.0, 7.0), (8.0, 15.0), (10.0, 13.0), (11.5, 16.0), (12.5, 15.5), (11.0, 12.5), (13.5, 12.5)], a);
        }
        "draw" => {
            pen.rect(3.0, 3.0, 13.0, 13.0, c);
            pen.line_c(&[(10.0, 17.0), (17.0, 10.0)], a);
        }
        "borderPainter" => {
            pen.line(&[(4.0, 16.0), (14.0, 6.0), (16.0, 8.0), (6.0, 18.0), (3.5, 18.5), (4.0, 16.0)]);
            pen.line_c(&[(3.0, 3.0), (11.0, 3.0)], a);
        }
        // Chrome
        "save" => {
            pen.closed(&[(3.0, 3.0), (14.0, 3.0), (17.0, 6.0), (17.0, 17.0), (3.0, 17.0)], c);
            pen.frect(6.0, 3.0, 13.0, 7.5, a);
            pen.rect(6.0, 11.0, 14.0, 17.0, c);
        }
        "undo" => {
            pen.line(&[(5.0, 8.0), (13.0, 8.0)]);
            pen.p.add(Shape::line(
                (0..=12)
                    .map(|i| {
                        let t = -std::f32::consts::FRAC_PI_2 + std::f32::consts::PI * i as f32 / 12.0;
                        pen.pt(13.0 + 4.5 * t.cos(), 12.5 + 4.5 * t.sin())
                    })
                    .collect(),
                pen.stroke(c),
            ));
            pen.line(&[(13.0, 17.0), (8.0, 17.0)]);
            pen.fill(&[(2.5, 8.0), (6.5, 4.5), (6.5, 11.5)], a);
        }
        "redo" => {
            pen.line(&[(15.0, 8.0), (7.0, 8.0)]);
            pen.p.add(Shape::line(
                (0..=12)
                    .map(|i| {
                        let t = std::f32::consts::FRAC_PI_2 + std::f32::consts::PI * i as f32 / 12.0;
                        pen.pt(7.0 + 4.5 * t.cos(), 12.5 - 4.5 * t.sin())
                    })
                    .collect(),
                pen.stroke(c),
            ));
            pen.line(&[(7.0, 17.0), (12.0, 17.0)]);
            pen.fill(&[(17.5, 8.0), (13.5, 4.5), (13.5, 11.5)], a);
        }
        "search" => {
            pen.circle(8.5, 8.5, 5.0, c);
            pen.line(&[(12.0, 12.0), (16.5, 16.5)]);
        }
        "share" => {
            pen.line(&[(10.0, 3.0), (10.0, 12.0)]);
            pen.line(&[(6.5, 6.5), (10.0, 3.0), (13.5, 6.5)]);
            pen.line(&[(5.0, 9.0), (3.5, 9.0), (3.5, 17.0), (16.5, 17.0), (16.5, 9.0), (15.0, 9.0)]);
        }
        "user" => {
            pen.fcircle(10.0, 7.0, 3.5, a);
            pen.p.add(Shape::convex_polygon(
                (0..=16)
                    .map(|i| {
                        let t = std::f32::consts::PI * i as f32 / 16.0;
                        pen.pt(10.0 - 6.5 * t.cos(), 18.0 - 6.0 * t.sin())
                    })
                    .collect(),
                a,
                Stroke::NONE,
            ));
        }
        "close" => {
            pen.line(&[(5.0, 5.0), (15.0, 15.0)]);
            pen.line(&[(15.0, 5.0), (5.0, 15.0)]);
        }
        // A triangle filling most of its box: it is drawn at 9–12 pt beside combos and split
        // buttons, where a smaller one shrank to a dot (#535).
        "dropdown" => pen.fill(&[(3.0, 7.0), (17.0, 7.0), (10.0, 14.0)], c),
        "more" => {
            for x in [5.0, 10.0, 15.0] {
                pen.fcircle(x, 10.0, 1.3, c);
            }
        }
        "launcher" => {
            pen.line(&[(5.0, 5.0), (5.0, 15.0), (15.0, 15.0)]);
            pen.line(&[(8.0, 8.0), (15.0, 15.0)]);
            pen.line(&[(11.0, 15.0), (15.0, 15.0), (15.0, 11.0)]);
        }
        "pin" => {
            pen.line(&[(10.0, 12.0), (10.0, 18.0)]);
            pen.rect(7.0, 2.0, 13.0, 9.0, c);
            pen.line(&[(5.0, 12.0), (15.0, 12.0)]);
        }
        "plus" => {
            pen.line(&[(10.0, 4.0), (10.0, 16.0)]);
            pen.line(&[(4.0, 10.0), (16.0, 10.0)]);
        }
        "minus" => pen.line(&[(4.0, 10.0), (16.0, 10.0)]),
        "check" => pen.line_c(&[(4.0, 10.5), (8.5, 15.0), (16.5, 5.0)], c),
        "chevronLeft" => pen.line(&[(13.0, 4.0), (7.0, 10.0), (13.0, 16.0)]),
        "chevronRight" => pen.line(&[(7.0, 4.0), (13.0, 10.0), (7.0, 16.0)]),
        "chevronUp" => pen.line(&[(4.0, 13.0), (10.0, 7.0), (16.0, 13.0)]),
        "chevronDown" => pen.line(&[(4.0, 7.0), (10.0, 13.0), (16.0, 7.0)]),
        // Read Aloud player
        "mediaPlay" => pen.fill(&[(6.0, 4.0), (16.0, 10.0), (6.0, 16.0)], c),
        "mediaPause" => {
            pen.frect(5.5, 4.0, 8.5, 16.0, c);
            pen.frect(11.5, 4.0, 14.5, 16.0, c);
        }
        "mediaStop" => pen.frect(5.0, 5.0, 15.0, 15.0, c),
        "mediaPrev" => {
            pen.frect(4.0, 5.0, 6.0, 15.0, c);
            pen.fill(&[(16.0, 5.0), (7.0, 10.0), (16.0, 15.0)], c);
        }
        "mediaNext" => {
            pen.frect(14.0, 5.0, 16.0, 15.0, c);
            pen.fill(&[(4.0, 5.0), (13.0, 10.0), (4.0, 15.0)], c);
        }
        // Move past citation: a bracketed citation with an arrow hopping over it to the caret.
        "pastCitation" => {
            pen.line_c(&[(4.5, 9.0), (3.0, 9.0), (3.0, 17.0), (4.5, 17.0)], c);
            pen.line_c(&[(11.5, 9.0), (13.0, 9.0), (13.0, 17.0), (11.5, 17.0)], c);
            pen.lines(5.5, 10.5, &[12.0, 14.5]);
            pen.line_c(&[(4.0, 6.0), (8.0, 2.5), (14.0, 2.5), (16.5, 7.0)], a);
            pen.line_c(&[(14.0, 6.0), (16.5, 7.0), (17.5, 4.5)], a);
            pen.line_c(&[(17.0, 9.0), (17.0, 17.5)], a);
        }
        "chevronDoubleRight" => {
            pen.line(&[(4.0, 4.0), (9.0, 10.0), (4.0, 16.0)]);
            pen.line(&[(11.0, 4.0), (16.0, 10.0), (11.0, 16.0)]);
        }
        "addins" => {
            pen.rect(3.0, 3.0, 9.0, 9.0, c);
            pen.rect(11.0, 3.0, 17.0, 9.0, c);
            pen.rect(3.0, 11.0, 9.0, 17.0, c);
            pen.line_c(&[(14.0, 11.0), (14.0, 17.0)], a);
            pen.line_c(&[(11.0, 14.0), (17.0, 14.0)], a);
        }
        _ => return false,
    }
    true
}

/// Icons of one section of the set; false when `name` is not one of them.
fn paint_file_and_tools(pen: &Pen, name: &str) -> bool {
    let (c, a) = (pen.c, pen.a);
    let red = Color32::from_rgb(0xD1, 0x3B, 0x3B);
    let yellow = Color32::from_rgb(0xF2, 0xC8, 0x11);
    match name {
        // Open: a folder with its flap lifted.
        "open" => {
            pen.closed(&[(2.5, 5.0), (7.5, 5.0), (9.0, 6.5), (15.5, 6.5), (15.5, 9.0)], c);
            pen.line(&[(2.5, 5.0), (2.5, 16.0)]);
            pen.closed(&[(2.5, 16.0), (5.0, 9.0), (18.0, 9.0), (15.5, 16.0)], a);
        }
        // Print: a printer with a sheet coming out.
        "print" => {
            pen.rect(6.0, 2.5, 14.0, 7.0, c);
            pen.rect(2.5, 7.0, 17.5, 14.0, c);
            pen.closed(&[(6.0, 11.5), (14.0, 11.5), (14.0, 17.5), (6.0, 17.5)], a);
            pen.fcircle(15.0, 9.5, 0.8, c);
        }
        "alignText" => {
            // A box with its text lines in the middle, arrows to the top and bottom edges.
            pen.rect(3.0, 2.5, 17.0, 17.5, c);
            pen.lines(5.5, 11.0, &[9.0, 11.5]);
            pen.line_c(&[(14.0, 5.0), (14.0, 15.0)], a);
            pen.line_c(&[(12.5, 6.5), (14.0, 5.0), (15.5, 6.5)], a);
            pen.line_c(&[(12.5, 13.5), (14.0, 15.0), (15.5, 13.5)], a);
        }
        "crop" => {
            // Two right angles overlapping: the crop marks.
            pen.line_c(&[(6.0, 2.0), (6.0, 14.0), (18.0, 14.0)], c);
            pen.line_c(&[(2.0, 6.0), (14.0, 6.0), (14.0, 18.0)], a);
        }
        "textBoxLink" | "textBoxUnlink" => {
            // Two boxes, the text running from the first into the second (broken: cut through).
            pen.rect(2.0, 3.0, 8.5, 11.0, c);
            pen.rect(11.5, 9.0, 18.0, 17.0, c);
            pen.lines(3.5, 7.0, &[5.5, 8.0]);
            pen.line_c(&[(5.0, 11.0), (5.0, 14.0), (11.5, 14.0)], a);
            pen.line_c(&[(9.5, 12.5), (11.5, 14.0), (9.5, 15.5)], a);
            if name == "textBoxUnlink" {
                pen.line_c(&[(6.5, 16.5), (9.0, 11.5)], c);
            }
        }

        // The built-in file browser (#576): a folder, a file and the home folder.
        "folder" => {
            pen.frect(2.5, 4.5, 8.5, 7.0, yellow);
            pen.frect(2.5, 6.5, 17.5, 16.0, yellow);
            pen.closed(&[(2.5, 4.5), (8.0, 4.5), (9.5, 6.5), (17.5, 6.5), (17.5, 16.0), (2.5, 16.0)], c);
        }
        "file" => {
            pen.page(4.5, 2.0, 15.5, 18.0);
            pen.lines(7.0, 13.0, &[9.0, 12.0, 15.0]);
        }
        "homeFolder" => {
            pen.closed(&[(3.0, 9.5), (10.0, 3.5), (17.0, 9.5)], c);
            pen.closed(&[(5.0, 8.5), (5.0, 17.0), (15.0, 17.0), (15.0, 8.5)], c);
            pen.frect(8.5, 12.0, 11.5, 17.0, a);
        }
        // File (Backstage) side menu (#1714). Save As: the save disk with a pencil across its corner.
        "saveAs" => {
            pen.closed(&[(2.5, 2.5), (11.5, 2.5), (14.5, 5.5), (14.5, 14.5), (2.5, 14.5)], c);
            pen.frect(5.0, 2.5, 10.5, 6.0, a);
            pen.rect(5.0, 9.5, 12.0, 14.5, c);
            pen.fill(&[(11.0, 17.0), (17.0, 11.0), (18.5, 12.5), (12.5, 18.5)], a);
            pen.fill(&[(11.0, 17.0), (12.5, 18.5), (10.0, 19.5)], c);
        }
        // Export: a page with an arrow leaving it.
        "export" => {
            pen.page(2.5, 2.0, 12.5, 18.0);
            pen.line_c(&[(7.5, 10.0), (18.0, 10.0)], a);
            pen.line_c(&[(15.0, 7.0), (18.0, 10.0), (15.0, 13.0)], a);
        }
        // Options: a gear.
        "options" => {
            for k in 0..8 {
                let t = k as f32 * std::f32::consts::FRAC_PI_4;
                let at = |radius: f32, dt: f32| (10.0 + radius * (t + dt).cos(), 10.0 + radius * (t + dt).sin());
                pen.fill(&[at(5.0, -0.28), at(8.2, -0.17), at(8.2, 0.17), at(5.0, 0.28)], c);
            }
            pen.circle(10.0, 10.0, 5.5, c);
            pen.circle(10.0, 10.0, 2.2, a);
        }
        // Recover: a page with a turning arrow, a copy brought back.
        "recover" => {
            pen.page(2.5, 2.0, 12.5, 15.5);
            pen.p.add(Shape::line(
                (0..=14)
                    .map(|i| {
                        let t = -std::f32::consts::FRAC_PI_2 + 1.5 * std::f32::consts::PI * i as f32 / 14.0;
                        pen.pt(13.5 + 4.0 * t.cos(), 13.5 + 4.0 * t.sin())
                    })
                    .collect(),
                pen.stroke(a),
            ));
            pen.fill(&[(11.0, 9.5), (14.5, 7.3), (14.5, 11.7)], a);
        }

        // Outlining tab: arrows moving a paragraph between outline levels and along the outline.
        "outlinePromote" | "outlineDemote" => {
            pen.lines(9.0, 17.0, &[6.0, 10.0, 14.0]);
            if name == "outlinePromote" {
                pen.line_c(&[(7.0, 10.0), (2.5, 10.0)], a);
                pen.line_c(&[(5.0, 7.5), (2.5, 10.0), (5.0, 12.5)], a);
            } else {
                pen.line_c(&[(2.5, 10.0), (7.0, 10.0)], a);
                pen.line_c(&[(4.5, 7.5), (7.0, 10.0), (4.5, 12.5)], a);
            }
        }
        "outlineTop" | "outlineBody" => {
            pen.lines(11.0, 17.0, &[6.0, 10.0, 14.0]);
            let (x, d) = if name == "outlineTop" { (3.0, 1.0) } else { (9.0, -1.0) };
            for k in [0.0, 3.5] {
                pen.line_c(&[(x + d * k + d * 2.5, 7.0), (x + d * k, 10.0), (x + d * k + d * 2.5, 13.0)], a);
            }
        }
        "outlineUp" | "outlineDown" => {
            pen.lines(3.0, 11.0, &[6.0, 10.0, 14.0]);
            let up = name == "outlineUp";
            let (tip, tail) = if up { (3.0, 17.0) } else { (17.0, 3.0) };
            pen.line_c(&[(15.0, tail), (15.0, tip)], a);
            let wing = if up { tip + 3.0 } else { tip - 3.0 };
            pen.line_c(&[(12.0, wing), (15.0, tip), (18.0, wing)], a);
        }
        "outlineExpand" | "outlineCollapse" => {
            pen.fcircle(10.0, 10.0, 6.5, c);
            pen.line_c(&[(6.5, 10.0), (13.5, 10.0)], Color32::WHITE);
            if name == "outlineExpand" {
                pen.line_c(&[(10.0, 6.5), (10.0, 13.5)], Color32::WHITE);
            }
        }
        // Master Document: a page holding a smaller linked page.
        // The Subdocuments pane: a list of linked files.
        "subdocPane" => {
            for (k, y) in [5.0_f32, 10.0, 15.0].into_iter().enumerate() {
                pen.rect(3.0, y - 1.5, 6.0, y + 1.5, if k == 0 { a } else { c });
                pen.line_c(&[(8.5, y), (17.0, y)], c);
            }
        }
        // The Variables pane: `x =` over parameter rows.
        "variables" => {
            pen.rect(2.5, 2.5, 17.5, 17.5, c);
            pen.text(6.2, 7.2, 8.5, "x", a, true);
            pen.line_c(&[(9.8, 6.3), (14.8, 6.3)], c);
            pen.line_c(&[(9.8, 8.3), (14.8, 8.3)], c);
            pen.lines(4.8, 15.2, &[12.0, 14.8]);
        }
        "subdocInsert" | "subdocCreate" | "subdocUnlink" | "subdocRefresh" | "subdocOpen" => {
            pen.page(3.0, 2.0, 14.0, 17.0);
            pen.rect(6.0, 8.0, 14.0, 15.0, a);
            match name {
                "subdocInsert" => pen.line_c(&[(10.0, 9.5), (10.0, 13.5)], c),
                "subdocCreate" => pen.line_c(&[(8.0, 11.5), (12.0, 11.5)], c),
                "subdocUnlink" => pen.line_c(&[(8.0, 9.5), (12.0, 13.5)], red),
                "subdocRefresh" => pen.circle(10.0, 11.5, 2.0, c),
                _ => pen.line_c(&[(8.0, 13.5), (12.0, 9.5)], c),
            }
            if name == "subdocInsert" {
                pen.line_c(&[(8.0, 11.5), (12.0, 11.5)], c);
            }
        }
        "closeOutline" => {
            pen.page(4.0, 2.0, 16.0, 18.0);
            pen.line_c(&[(7.0, 8.0), (13.0, 14.0)], red);
            pen.line_c(&[(13.0, 8.0), (7.0, 14.0)], red);
        }
        "help" => {
            pen.circle(10.0, 10.0, 7.0, c);
            pen.text(10.0, 10.0, 10.0, "?", a, true);
        }
        // Developer › Controls: a field's frame with what it holds.
        "ccRichText" => {
            pen.rect(2.5, 5.0, 17.5, 15.0, a);
            pen.text(7.5, 10.0, 8.0, "A", c, true);
            pen.text(13.0, 10.5, 7.0, "a", c, false);
        }
        "ccPlainText" => {
            pen.rect(2.5, 5.0, 17.5, 15.0, a);
            pen.text(8.0, 10.0, 8.0, "A", c, false);
            pen.line(&[(12.0, 7.5), (12.0, 12.5)]);
        }
        "ccPicture" => {
            pen.rect(2.5, 4.0, 17.5, 16.0, a);
            pen.line(&[(4.5, 14.0), (8.5, 9.5), (11.5, 12.5), (13.5, 10.5), (15.5, 14.0)]);
            pen.fcircle(13.5, 7.0, 1.2, c);
        }
        "ccGallery" => {
            pen.rect(2.5, 3.0, 17.5, 17.0, a);
            pen.frect(5.0, 5.5, 9.0, 9.5, c);
            pen.frect(11.0, 5.5, 15.0, 9.5, c);
            pen.lines(5.0, 15.0, &[12.5, 15.0]);
        }
        "ccCheckBox" => {
            pen.rect(4.0, 4.0, 16.0, 16.0, c);
            pen.line_c(&[(6.5, 10.0), (9.0, 13.0), (14.0, 6.5)], a);
        }
        "ccComboBox" => {
            pen.rect(2.5, 6.0, 17.5, 14.0, c);
            pen.line(&[(13.0, 6.0), (13.0, 14.0)]);
            pen.lines(4.5, 10.5, &[10.0]);
            pen.arrow_down(15.25, 10.0, a);
        }
        "ccDropDown" => {
            pen.rect(2.5, 3.0, 17.5, 9.0, c);
            pen.line(&[(13.0, 3.0), (13.0, 9.0)]);
            pen.arrow_down(15.25, 6.0, a);
            pen.rect(2.5, 9.0, 13.0, 17.0, c);
            pen.lines(4.5, 11.0, &[11.5, 14.5]);
        }
        "ccDate" => {
            pen.rect(3.0, 4.5, 17.0, 17.0, c);
            pen.frect(3.0, 4.5, 17.0, 8.0, a);
            pen.line(&[(6.5, 3.0), (6.5, 6.0)]);
            pen.line(&[(13.5, 3.0), (13.5, 6.0)]);
            for (x, y) in [(6.5, 11.0), (10.0, 11.0), (13.5, 11.0), (6.5, 14.5), (10.0, 14.5)] {
                pen.fcircle(x, y, 0.9, c);
            }
        }
        "ccRepeat" => {
            pen.rect(2.5, 3.0, 17.5, 17.0, a);
            pen.rect(5.0, 5.5, 15.0, 9.5, c);
            pen.rect(5.0, 11.0, 15.0, 15.0, c);
            pen.line_c(&[(10.0, 15.0), (10.0, 18.5)], a);
        }
        // A warning triangle: a document font that isn't installed (shown in another font).
        "fontMissing" => {
            pen.fill(&[(10.0, 2.5), (18.5, 17.5), (1.5, 17.5)], Color32::from_rgb(0xE0, 0x7B, 0x1F));
            pen.line_c(&[(10.0, 7.5), (10.0, 12.5)], Color32::WHITE);
            pen.fcircle(10.0, 15.0, 1.0, Color32::WHITE);
        }
        "designMode" => {
            pen.line(&[(4.0, 16.0), (16.0, 16.0), (4.0, 4.0), (4.0, 16.0)]);
            pen.line_c(&[(4.0, 12.0), (8.0, 16.0)], a);
            pen.line(&[(7.0, 13.0), (7.0, 12.0)]);
        }
        _ => return false,
    }
    true
}

/// The Insert › Shapes menu's icons: each shape kind (`insert.shape` ids) as a small outline.
fn shape(pen: &Pen, kind: &str) -> bool {
    let (c, a) = (pen.c, pen.a);
    let tint = a.linear_multiply(0.25);
    let solid = |pts: &[(f32, f32)]| {
        pen.fill(pts, tint);
        pen.closed(pts, c);
    };
    let head = |tip: (f32, f32), from: (f32, f32)| {
        let (dx, dy) = (tip.0 - from.0, tip.1 - from.1);
        let len = (dx * dx + dy * dy).sqrt().max(0.01);
        let (ux, uy) = (dx / len, dy / len);
        let back = (tip.0 - ux * 4.5, tip.1 - uy * 4.5);
        pen.fill(&[tip, (back.0 - uy * 2.5, back.1 + ux * 2.5), (back.0 + uy * 2.5, back.1 - ux * 2.5)], c);
    };
    let ends = |pts: &[(f32, f32)], arrow: bool| {
        pen.line(pts);
        if let Some(&first) = pts.first() {
            pen.fcircle(first.0, first.1, 1.6, a);
        }
        if let [.., from, tip] = pts {
            if arrow {
                head(*tip, *from);
            } else {
                pen.fcircle(tip.0, tip.1, 1.6, a);
            }
        }
    };
    let curve = || -> Vec<(f32, f32)> {
        let (p0, p1, p2, p3) = ((4.0, 15.0), (12.0, 15.0), (8.0, 5.0), (16.0, 5.0));
        (0..=16)
            .map(|i| {
                let s = i as f32 / 16.0;
                let m = 1.0 - s;
                let w = [m * m * m, 3.0 * m * m * s, 3.0 * m * s * s, s * s * s];
                (w[0] * p0.0 + w[1] * p1.0 + w[2] * p2.0 + w[3] * p3.0, w[0] * p0.1 + w[1] * p1.1 + w[2] * p2.1 + w[3] * p3.1)
            })
            .collect()
    };
    match kind {
        "rectangle" => solid(&[(3.0, 5.0), (17.0, 5.0), (17.0, 15.0), (3.0, 15.0)]),
        "roundedRectangle" => {
            let r = Rect::from_min_max(pen.pt(3.0, 5.0), pen.pt(17.0, 15.0));
            let radius = 3.0 * pen.s();
            pen.p.rect_filled(r, radius, tint);
            pen.p.rect_stroke(r, radius, pen.stroke(c), egui::StrokeKind::Middle);
        }
        "ellipse" => {
            let (center, radius) = (pen.pt(10.0, 10.0), vec2(7.5, 5.5) * pen.s());
            pen.p.add(Shape::ellipse_filled(center, radius, tint));
            pen.p.add(Shape::ellipse_stroke(center, radius, pen.stroke(c)));
        }
        "triangle" => solid(&[(10.0, 3.5), (17.0, 16.5), (3.0, 16.5)]),
        "diamond" => solid(&[(10.0, 3.0), (17.0, 10.0), (10.0, 17.0), (3.0, 10.0)]),
        "line" => pen.line(&[(4.0, 16.0), (16.0, 4.0)]),
        // The block arrow the tile inserts (#6768), from the outline the document draws it with.
        "arrow" => {
            let (x0, y0, w, h) = (3.0, 5.0, 14.0, 10.0);
            let pts: Vec<(f32, f32)> = wordcraft_doc::wrap::arrow_outline(wordcraft_doc::para::ShapeKind::Arrow, w, h)
                .iter()
                .map(|&(u, v)| (x0 + u * w, y0 + v * h))
                .collect();
            // Concave: the shaft and the head are tinted apart, then the outline.
            if let [tail_top, neck_top, barb_top, tip, barb_bottom, neck_bottom, tail_bottom] = pts[..] {
                pen.fill(&[tail_top, neck_top, neck_bottom, tail_bottom], tint);
                pen.fill(&[barb_top, tip, barb_bottom], tint);
            }
            pen.closed(&pts, c);
        }
        "star" => {
            let pts: Vec<(f32, f32)> = (0..10)
                .map(|i| {
                    let ang = -std::f32::consts::FRAC_PI_2 + i as f32 * std::f32::consts::PI / 5.0;
                    let rad = if i % 2 == 0 { 8.0 } else { 3.3 };
                    (10.0 + rad * ang.cos(), 10.8 + rad * ang.sin())
                })
                .collect();
            // Concave: the tinted core, then the outline.
            pen.fill(&pts.iter().skip(1).step_by(2).copied().collect::<Vec<_>>(), tint);
            pen.closed(&pts, c);
        }
        "heart" => {
            let pts: Vec<(f32, f32)> = (0..32)
                .map(|i| {
                    let s = i as f32 / 32.0 * std::f32::consts::TAU;
                    let x = 16.0 * s.sin().powi(3);
                    let y = 13.0 * s.cos() - 5.0 * (2.0 * s).cos() - 2.0 * (3.0 * s).cos() - (4.0 * s).cos();
                    (10.0 + x * 0.44, 9.6 - y * 0.44)
                })
                .collect();
            pen.closed(&pts, c);
        }
        "straightConnector" => ends(&[(4.0, 15.0), (16.0, 5.0)], false),
        "straightArrowConnector" => ends(&[(4.0, 15.0), (16.0, 5.0)], true),
        "elbowConnector" => ends(&[(4.0, 15.0), (10.0, 15.0), (10.0, 5.0), (16.0, 5.0)], false),
        "elbowArrowConnector" => ends(&[(4.0, 15.0), (10.0, 15.0), (10.0, 5.0), (16.0, 5.0)], true),
        "curvedConnector" => ends(&curve(), false),
        "curvedArrowConnector" => ends(&curve(), true),
        _ => return false,
    }
    true
}

trait ThenLines {
    fn then_lines(self, pen: &Pen, x0: f32, x1: f32, ys: &[f32]);
}

impl ThenLines for () {
    fn then_lines(self, pen: &Pen, x0: f32, x1: f32, ys: &[f32]) {
        pen.lines(x0, x1, ys);
    }
}

/// Draw an Insert › Icons library icon into `r` in `c`, from the same path data the inserted
/// picture is rendered from (`wordcraft_render::icon_lib`).
pub fn library(p: &Painter, r: Rect, icon: &wordcraft_render::icon_lib::Icon, c: Color32) {
    use wordcraft_render::icon_lib::{GRID, STROKE};
    let s = r.width().min(r.height()) / GRID;
    let o = r.center() - vec2(GRID / 2.0 * s, GRID / 2.0 * s);
    let stroke = Stroke::new(STROKE * s, c);
    for piece in icon.pieces() {
        let pts: Vec<Pos2> = piece.points.iter().map(|q| pos2(o.x + q[0] * s, o.y + q[1] * s)).collect();
        if piece.fill {
            p.add(Shape::convex_polygon(pts, c, Stroke::NONE));
        } else if piece.closed {
            p.add(Shape::closed_line(pts, stroke));
        } else {
            // Round caps, as on the inserted picture.
            for end in [pts.first(), pts.last()].into_iter().flatten() {
                p.circle_filled(*end, stroke.width / 2.0, c);
            }
            p.add(Shape::line(pts, stroke));
        }
    }
}

/// The Arc button's icons: the same arc (round 10, 14) with the points each way asks for.
fn arc_icon(pen: &Pen, name: &str) {
    let (c, a) = (pen.c, pen.a);
    let arc: Vec<(f32, f32)> = (0..=10)
        .map(|i| {
            let t = (20.0 + 14.0 * i as f32).to_radians();
            (10.0 + 7.0 * t.cos(), 14.0 - 7.0 * t.sin())
        })
        .collect();
    pen.line_c(&arc, c);
    let (start, end, top) = ((16.6, 11.6), (3.4, 11.6), (10.0, 7.0));
    match name {
        "cadArc3P" => {
            for (x, y) in [start, top, end] {
                pen.fcircle(x, y, 1.6, a);
            }
        }
        "cadArcSCE" => {
            pen.line_c(&[(10.0, 14.0), start], a);
            pen.fcircle(start.0, start.1, 1.6, a);
            pen.fcircle(10.0, 14.0, 1.2, a);
        }
        "cadArcSER" => {
            pen.line_c(&[(10.0, 14.0), top], a);
            pen.fcircle(start.0, start.1, 1.6, a);
            pen.fcircle(end.0, end.1, 1.6, a);
        }
        _ => {
            pen.line_c(&[(10.0, 14.0), start], a);
            pen.fcircle(10.0, 14.0, 1.6, a);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn has_default_highlight_bar(name: &str) -> bool {
        let ctx = egui::Context::default();
        let output = ctx.run_ui(egui::RawInput::default(), |ui| {
            paint(ui.painter(), Rect::from_min_size(Pos2::ZERO, egui::vec2(20.0, 20.0)), name, Color32::BLACK, Color32::BLACK);
        });
        let yellow = Color32::from_rgb(0xF2, 0xC8, 0x11);
        let found = output.shapes.iter().any(|shape| matches!(&shape.shape, Shape::Rect(rect) if rect.fill == yellow));
        output.drop_without_applying_deltas();
        found
    }

    /// #4087: No Color uses the pen-only icon, not the ordinary icon's yellow fallback bar.
    #[test]
    fn no_colour_highlight_icon_has_no_yellow_bar() {
        assert!(has_default_highlight_bar("highlight"));
        assert!(!has_default_highlight_bar("highlightNoColor"));
    }

    /// #4412: the Shading buttons paint the last colour as their bar, so their icon has none of its own.
    #[test]
    fn the_shading_button_icon_has_no_bar_of_its_own() {
        assert!(has_default_highlight_bar("shading"));
        assert!(!has_default_highlight_bar("shadingNoBar"));
    }

    /// #6768: the Insert › Shapes Arrow tile is the block arrow that tile inserts, outlined as the
    /// document draws it, not a thin line with a head.
    #[test]
    fn the_arrow_tile_is_the_block_arrow_it_inserts() {
        let ctx = egui::Context::default();
        let output = ctx.run_ui(egui::RawInput::default(), |ui| {
            paint(ui.painter(), Rect::from_min_size(Pos2::ZERO, egui::vec2(20.0, 20.0)), "shape.arrow", Color32::BLACK, Color32::BLUE);
        });
        let outline: Vec<Pos2> = output
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                // The outline, not the tinted fills (closed too, but without a stroke).
                Shape::Path(path) if path.closed && path.stroke.width > 0.0 => Some(path.points.clone()),
                _ => None,
            })
            .expect("the arrow is outlined");
        output.drop_without_applying_deltas();
        let want = wordcraft_doc::wrap::arrow_outline(wordcraft_doc::para::ShapeKind::Arrow, 14.0, 10.0);
        assert_eq!(outline.len(), want.len(), "{outline:?}");
        for (got, (u, v)) in outline.iter().zip(want) {
            let expected = pos2(3.0 + u * 14.0, 5.0 + v * 10.0);
            assert!(got.distance(expected) < 0.01, "{got:?} vs {expected:?}");
        }
    }

    /// Verify that the fitOnePage vector icon renders without panics and emits shapes.
    #[test]
    fn fit_one_page_icon_paints_without_panic() {
        let ctx = egui::Context::default();
        let key = "fitOnePage";
        let output = ctx.run_ui(egui::RawInput::default(), |ui| {
            paint(ui.painter(), Rect::from_min_size(Pos2::ZERO, egui::vec2(20.0, 20.0)), key, Color32::BLACK, Color32::BLUE);
        });
        assert!(!output.shapes.is_empty(), "{key} icon must emit shapes");
        output.drop_without_applying_deltas();
    }
}
