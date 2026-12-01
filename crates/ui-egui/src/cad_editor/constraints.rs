//! Constraints in the CAD editor (docs/cad.md, Constraints and driving dimensions): the
//! Constraints group's tools (Horizontal, Vertical, Parallel, Perpendicular, Coincident,
//! Tangent, Equal, Fix, and the driving dimensions Distance, Radius, Angle) pick the geometry
//! with clicks, a driving dimension then takes its value (a number, or a parameter of the
//! calculations such as `L`); each constraint shows as a symbol beside its geometry, in the
//! editor only (never on the page, in the PDF or in the picture); a symbol picked selects the
//! constraint (Delete removes it, the Properties pane changes a driving value); the status line
//! says whether the drawing is solved, or names the constraints that aren't met.
//!
//! The editor never solves: every change runs `cad.constrain`, `cad.setConstraint` or
//! `cad.unconstrain` through the command channel after the frame, and the check comes from
//! `cad.constraints`. References are written in the model's explicit form for parts (`=e1.a`).

use std::collections::HashMap;
use std::sync::Arc;

use egui::{Color32, FontId, Pos2, Rect, Shape, Stroke, Ui, pos2, vec2};
use serde_json::{Value, json};
use strix_cad::{ConstraintKind, Drawing, Kind, Pt};

use super::{CadEditor, Tool, View};
use crate::WordApp;

/// What a constraint tool makes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Make {
    Horizontal,
    Vertical,
    Parallel,
    Perpendicular,
    Coincident,
    Tangent,
    Equal,
    Fixed,
    Distance,
    Radius,
    Angle,
}

/// What a reference names, as the model classes it: a point, a line, a circle (or arc), any
/// other entity whole (only Fix takes it).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Class {
    P,
    L,
    C,
    W,
}

use Class::{C, L, P};

impl Make {
    /// Every tool, in the order the group shows them.
    pub const ALL: [Make; 11] = [
        Make::Horizontal,
        Make::Vertical,
        Make::Coincident,
        Make::Parallel,
        Make::Perpendicular,
        Make::Tangent,
        Make::Equal,
        Make::Fixed,
        Make::Distance,
        Make::Radius,
        Make::Angle,
    ];

    /// Its constraint type (`cad.constrain`'s `type`), also its `ui.cadTool` name.
    pub fn name(self) -> &'static str {
        match self {
            Make::Horizontal => "horizontal",
            Make::Vertical => "vertical",
            Make::Parallel => "parallel",
            Make::Perpendicular => "perpendicular",
            Make::Coincident => "coincident",
            Make::Tangent => "tangent",
            Make::Equal => "equal",
            Make::Fixed => "fixed",
            Make::Distance => "distance",
            Make::Radius => "radius",
            Make::Angle => "angle",
        }
    }

    /// The tool named `name` (its type, as `ui.cadTool` and the command line take it).
    pub fn parse(name: &str) -> Option<Make> {
        Make::ALL.into_iter().find(|m| m.name().eq_ignore_ascii_case(name.trim())).or_else(|| (name.trim() == "fix").then_some(Make::Fixed))
    }

    /// Its name as the interface shows it (English; translated where shown).
    pub fn label(self) -> &'static str {
        match self {
            Make::Horizontal => "Horizontal",
            Make::Vertical => "Vertical",
            Make::Parallel => "Parallel",
            Make::Perpendicular => "Perpendicular",
            Make::Coincident => "Coincident",
            Make::Tangent => "Tangent",
            Make::Equal => "Equal",
            Make::Fixed => "Fix",
            Make::Distance => "Distance",
            Make::Radius => "Radius",
            Make::Angle => "Angle",
        }
    }

    /// The icon drawn for it (in the ribbon and beside the geometry).
    pub fn icon(self) -> &'static str {
        match self {
            Make::Horizontal => "cadConHorizontal",
            Make::Vertical => "cadConVertical",
            Make::Parallel => "cadConParallel",
            Make::Perpendicular => "cadConPerpendicular",
            Make::Coincident => "cadConCoincident",
            Make::Tangent => "cadConTangent",
            Make::Equal => "cadConEqual",
            Make::Fixed => "cadConFixed",
            Make::Distance => "cadConDistance",
            Make::Radius => "cadConRadius",
            Make::Angle => "cadConAngle",
        }
    }

    /// The ribbon button's tooltip (its accessible name too).
    fn tip(self) -> &'static str {
        match self {
            Make::Horizontal => "Horizontal constraint: a line, or two points, kept level",
            Make::Vertical => "Vertical constraint: a line, or two points, kept plumb",
            Make::Parallel => "Parallel constraint: two lines kept parallel",
            Make::Perpendicular => "Perpendicular constraint: two lines kept at a right angle",
            Make::Coincident => "Coincident constraint: two points together, or a point on a line or circle",
            Make::Tangent => "Tangent constraint: a line and a circle, or two circles, touching",
            Make::Equal => "Equal constraint: two lines of the same length, or two circles of the same radius",
            Make::Fixed => "Fix constraint: a point or an object held where it is",
            Make::Distance => "Driving distance: two points, a point and a line, or a line's length; a number or a parameter",
            Make::Radius => "Driving radius: a circle or arc; a number or a parameter",
            Make::Angle => "Driving angle: a line from the x axis, or two lines; degrees or a parameter",
        }
    }

    /// The kind a saved constraint is.
    pub fn of(kind: &ConstraintKind) -> Make {
        match kind {
            ConstraintKind::Horizontal => Make::Horizontal,
            ConstraintKind::Vertical => Make::Vertical,
            ConstraintKind::Parallel => Make::Parallel,
            ConstraintKind::Perpendicular => Make::Perpendicular,
            ConstraintKind::Coincident => Make::Coincident,
            ConstraintKind::Tangent => Make::Tangent,
            ConstraintKind::Equal => Make::Equal,
            ConstraintKind::Fixed => Make::Fixed,
            ConstraintKind::Distance { .. } => Make::Distance,
            ConstraintKind::Radius { .. } => Make::Radius,
            ConstraintKind::Angle { .. } => Make::Angle,
        }
    }

    /// A driving dimension: it takes a value.
    pub fn driving(self) -> bool {
        matches!(self, Make::Distance | Make::Radius | Make::Angle)
    }

    /// The geometry it takes, as the model's contract lists it (Fix takes anything, one pick).
    fn patterns(self) -> &'static [&'static [Class]] {
        match self {
            Make::Horizontal | Make::Vertical => &[&[L], &[P, P]],
            Make::Parallel | Make::Perpendicular => &[&[L, L]],
            Make::Coincident => &[&[P, P], &[P, L], &[L, P], &[P, C], &[C, P]],
            Make::Tangent => &[&[L, C], &[C, L], &[C, C]],
            Make::Equal => &[&[L, L], &[C, C]],
            Make::Fixed => &[&[P], &[L], &[C], &[Class::W]],
            Make::Distance => &[&[P, P], &[P, L], &[L, P], &[L]],
            Make::Radius => &[&[C]],
            Make::Angle => &[&[L], &[L, L]],
        }
    }

    /// Whether the next pick, after `picked`, may be of class `next`.
    fn accepts(self, picked: &[Class], next: Class) -> bool {
        let n = picked.len();
        self.patterns().iter().any(|p| p.len() > n && p.get(..n) == Some(picked) && p.get(n) == Some(&next))
    }

    /// Whether `picked` is geometry it takes as it is.
    fn complete(self, picked: &[Class]) -> bool {
        self.patterns().contains(&picked)
    }

    /// Whether more picks could still follow `picked`.
    fn extends(self, picked: &[Class]) -> bool {
        [P, L, C, Class::W].into_iter().any(|c| self.accepts(picked, c))
    }

    /// What the command line asks for after `picked`.
    fn prompt(self, picked: &[Class]) -> &'static str {
        match (self, picked) {
            (Make::Horizontal, []) => "Horizontal: pick a line, or its first point",
            (Make::Horizontal, _) => "Horizontal: pick the second point",
            (Make::Vertical, []) => "Vertical: pick a line, or its first point",
            (Make::Vertical, _) => "Vertical: pick the second point",
            (Make::Parallel, []) => "Parallel: pick the first line",
            (Make::Parallel, _) => "Parallel: pick the line to keep parallel to it",
            (Make::Perpendicular, []) => "Perpendicular: pick the first line",
            (Make::Perpendicular, _) => "Perpendicular: pick the second line",
            (Make::Coincident, []) => "Coincident: pick a point, or the line or circle a point goes on",
            (Make::Coincident, [P]) => "Coincident: pick the other point, or the line or circle it goes on",
            (Make::Coincident, _) => "Coincident: pick the point that goes on it",
            (Make::Tangent, []) => "Tangent: pick a line, circle or arc",
            (Make::Tangent, [L]) => "Tangent: pick the circle or arc it touches",
            (Make::Tangent, _) => "Tangent: pick the line, circle or arc it touches",
            (Make::Equal, []) => "Equal: pick a line, circle or arc",
            (Make::Equal, [L]) => "Equal: pick the line of the same length",
            (Make::Equal, _) => "Equal: pick the circle or arc of the same radius",
            (Make::Fixed, _) => "Fix: pick a point or an object to hold where it is",
            (Make::Distance, []) => "Distance: pick a point or a line",
            (Make::Distance, [P]) => "Distance: pick the second point, or a line",
            (Make::Distance, _) => "Distance: pick a point (Enter: the line's length)",
            (Make::Radius, _) => "Radius: pick a circle or arc",
            (Make::Angle, []) => "Angle: pick a line",
            (Make::Angle, _) => "Angle: pick the second line (Enter: from the x axis)",
        }
    }
}

/// A change the editor asks the document for, run after the frame (a click or a key only has
/// the editor; the commands need the app).
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Request {
    /// `cad.constrain`.
    Add { make: Make, on: Vec<String>, value: Option<Value> },
    /// `cad.setConstraint`: a driving dimension's new value.
    Set { id: String, value: Value },
    /// `cad.unconstrain`.
    Remove { id: String },
}

/// What `cad.constraints` said about the drawing as it is now.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Check {
    pub unsatisfied: Vec<String>,
    pub unchecked: Vec<String>,
}

/// The last constraint the document refused because it couldn't be met: its kind, and the
/// constraints in conflict (its own id among them, a constraint never saved).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Conflict {
    pub make: Make,
    pub id: String,
    pub with: Vec<String>,
}

/// The editor's constraint state.
pub(crate) struct State {
    /// The references the tool has picked so far, with their class.
    picks: Vec<(String, Class)>,
    /// A driving dimension's geometry is picked: its value is waited for.
    waiting: bool,
    /// The constraint selected (its symbol picked): Delete removes it, the Properties pane shows it.
    pub selected: Option<String>,
    /// The symbols shown beside the geometry (the group's Show button).
    pub show: bool,
    /// The change asked for this frame.
    pub(crate) request: Option<Request>,
    /// The symbols drawn last frame: where, and which constraint (a click picks them).
    badges: Vec<(Rect, String)>,
    /// The check of the drawing, and the source it was made for.
    checked: Option<(Arc<str>, Check)>,
    pub(crate) conflict: Option<Conflict>,
    /// The sheet's view last frame (where a drawing point is on screen).
    view: Option<View>,
}

impl Default for State {
    fn default() -> Self {
        State {
            picks: Vec::new(),
            waiting: false,
            selected: None,
            show: true,
            request: None,
            badges: Vec::new(),
            checked: None,
            conflict: None,
            view: None,
        }
    }
}

impl State {
    /// A tool was started: the picks of the last one are dropped.
    pub(super) fn restart(&mut self) {
        self.picks.clear();
        self.waiting = false;
    }

    fn classes(&self) -> Vec<Class> {
        self.picks.iter().map(|(_, c)| *c).collect()
    }

    /// The check, when it is for `source`.
    pub(crate) fn check(&self) -> Option<&Check> {
        self.checked.as_ref().map(|(_, c)| c)
    }
}

// ---- Geometry references ------------------------------------------------------------------

/// What a reference names, where it is now.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Geo {
    Point(Pt),
    Line(Pt, Pt),
    /// Centre, radius, and an arc's start and end angles (degrees, counter-clockwise).
    Circle(Pt, f64, Option<(f64, f64)>),
    /// Any other entity whole.
    Whole(usize),
}

impl Geo {
    fn class(&self) -> Class {
        match self {
            Geo::Point(_) => P,
            Geo::Line(..) => L,
            Geo::Circle(..) => C,
            Geo::Whole(_) => Class::W,
        }
    }
}

/// How a reference to entity `id` (and `part`) is written: the short form for a whole entity
/// whose id can be read no other way, the explicit form (`=id.part`, `.` and `\` escaped)
/// otherwise, as the model saves it.
fn write_ref(id: &str, part: Option<&str>) -> String {
    match part {
        None if !id.contains(['.', '\\']) && !id.starts_with('=') => id.to_string(),
        _ => {
            let mut out = String::from("=");
            for c in id.chars() {
                if c == '.' || c == '\\' {
                    out.push('\\');
                }
                out.push(c);
            }
            if let Some(p) = part {
                out.push('.');
                out.push_str(p);
            }
            out
        }
    }
}

/// The entity (its index) and part a reference names, read as the model reads it (docs/cad.md,
/// References): explicit when it starts with `=`, else an entity's id whole, else `id.part`.
pub(crate) fn read_ref(d: &Drawing, r: &str) -> Option<(usize, Option<String>)> {
    let find = |id: &str| d.entities.iter().position(|e| e.id == id);
    if let Some(rest) = r.strip_prefix('=') {
        let mut id = String::new();
        let mut chars = rest.char_indices();
        while let Some((i, c)) = chars.next() {
            match c {
                '\\' => id.push(chars.next()?.1),
                '.' => return Some((find(&id)?, Some(rest.get(i + 1..)?.to_string()))),
                other => id.push(other),
            }
        }
        return Some((find(&id)?, None));
    }
    if let Some(i) = find(r) {
        return Some((i, None));
    }
    let (id, part) = r.rsplit_once('.')?;
    Some((find(id)?, Some(part.to_string())))
}

fn arc_point(c: Pt, r: f64, deg: f64) -> Pt {
    c.polar(r.abs(), deg)
}

/// Where the geometry a reference names is now.
pub(crate) fn geo(d: &Drawing, r: &str) -> Option<Geo> {
    let (i, part) = read_ref(d, r)?;
    let kind = &d.entities.get(i)?.kind;
    Some(match (kind, part.as_deref()) {
        (Kind::Line { a, b }, None) => Geo::Line(a.pt(), b.pt()),
        (Kind::Circle { c, r }, None) => Geo::Circle(c.pt(), r.value.abs(), None),
        (Kind::Arc { c, r, start, end }, None) => Geo::Circle(c.pt(), r.value.abs(), Some((start.value, end.value))),
        (Kind::Point { p }, None) => Geo::Point(p.pt()),
        (Kind::Strip { .. } | Kind::Hatch { .. }, None) => return None,
        (_, None) => Geo::Whole(i),
        (Kind::Line { a, .. } | Kind::Dim { a, .. }, Some("a")) => Geo::Point(a.pt()),
        (Kind::Line { b, .. } | Kind::Dim { b, .. }, Some("b")) => Geo::Point(b.pt()),
        (Kind::Circle { c, .. } | Kind::Arc { c, .. } | Kind::Angle { c, .. }, Some("c")) => Geo::Point(c.pt()),
        (Kind::Arc { c, r, start, .. }, Some("a")) => Geo::Point(arc_point(c.pt(), r.value, start.value)),
        (Kind::Arc { c, r, end, .. }, Some("b")) => Geo::Point(arc_point(c.pt(), r.value, end.value)),
        (Kind::Angle { a, .. }, Some("a")) => Geo::Point(a.pt()),
        (Kind::Angle { b, .. }, Some("b")) => Geo::Point(b.pt()),
        (Kind::Point { p } | Kind::Text { p, .. } | Kind::Level { p, .. }, Some("p")) => Geo::Point(p.pt()),
        (Kind::Polyline { pts, closed, .. }, Some(part)) => {
            let index = |t: &str| (!t.is_empty() && t.len() <= 6 && t.bytes().all(|b| b.is_ascii_digit())).then(|| t.parse::<usize>().ok()).flatten();
            let n = pts.len();
            if let Some(k) = part.strip_prefix('s') {
                let k = index(k)?;
                let segments = if *closed && n > 2 { n } else { n.saturating_sub(1) };
                if k >= segments {
                    return None;
                }
                Geo::Line(pts.get(k)?.pt(), pts.get((k + 1) % n.max(1))?.pt())
            } else {
                Geo::Point(pts.get(index(part)?)?.pt())
            }
        }
        _ => return None,
    })
}

/// What a reference names, in words: `e1`, `e1 start`, `e4 vertex 2`.
pub(crate) fn ref_label(d: &Drawing, r: &str) -> String {
    let Some((i, part)) = read_ref(d, r) else { return r.to_string() };
    let id = d.entities.get(i).map(|e| e.id.clone()).unwrap_or_default();
    let Some(part) = part else { return id };
    let polyline = matches!(d.entities.get(i).map(|e| &e.kind), Some(Kind::Polyline { .. }));
    let what = match part.as_str() {
        "a" => tl!("start").to_string(),
        "b" => tl!("end").to_string(),
        "c" => tl!("centre").to_string(),
        "p" => tl!("point").to_string(),
        s if polyline && s.starts_with('s') => format!("{} {}", tl!("segment"), s.trim_start_matches('s').parse::<usize>().map_or(0, |k| k + 1)),
        s if polyline => format!("{} {}", tl!("vertex"), s.parse::<usize>().map_or(0, |k| k + 1)),
        s => s.to_string(),
    };
    format!("{id} {what}")
}

/// The geometry of entity `i` a constraint can name: its points, then its lines or circle.
fn parts(d: &Drawing, i: usize) -> Vec<(String, Geo)> {
    let Some(e) = d.entities.get(i) else { return Vec::new() };
    let id = e.id.as_str();
    let part = |p: &str, g: Geo| (write_ref(id, Some(p)), g);
    match &e.kind {
        Kind::Line { a, b } => vec![part("a", Geo::Point(a.pt())), part("b", Geo::Point(b.pt())), (write_ref(id, None), Geo::Line(a.pt(), b.pt()))],
        Kind::Circle { c, r } => vec![part("c", Geo::Point(c.pt())), (write_ref(id, None), Geo::Circle(c.pt(), r.value.abs(), None))],
        Kind::Arc { c, r, start, end } => vec![
            part("a", Geo::Point(arc_point(c.pt(), r.value, start.value))),
            part("b", Geo::Point(arc_point(c.pt(), r.value, end.value))),
            part("c", Geo::Point(c.pt())),
            (write_ref(id, None), Geo::Circle(c.pt(), r.value.abs(), Some((start.value, end.value)))),
        ],
        Kind::Point { p } => vec![(write_ref(id, None), Geo::Point(p.pt()))],
        Kind::Polyline { pts, closed, .. } => {
            let n = pts.len();
            let segments = if *closed && n > 2 { n } else { n.saturating_sub(1) };
            // At most what a pick can look at in a frame (a hostile polyline may be huge).
            let mut out: Vec<(String, Geo)> = pts.iter().take(4096).enumerate().map(|(k, p)| part(&k.to_string(), Geo::Point(p.pt()))).collect();
            for k in 0..segments.min(4096) {
                if let (Some(a), Some(b)) = (pts.get(k), pts.get((k + 1) % n.max(1))) {
                    out.push(part(&format!("s{k}"), Geo::Line(a.pt(), b.pt())));
                }
            }
            out
        }
        Kind::Dim { a, b, .. } => vec![part("a", Geo::Point(a.pt())), part("b", Geo::Point(b.pt()))],
        Kind::Text { p, .. } | Kind::Level { p, .. } => vec![part("p", Geo::Point(p.pt()))],
        Kind::Angle { .. } | Kind::Strip { .. } | Kind::Hatch { .. } => Vec::new(),
    }
}

fn seg_dist(p: Pt, a: Pt, b: Pt) -> f64 {
    let ab = b.minus(a);
    let l2 = ab.x * ab.x + ab.y * ab.y;
    let t = if l2 > 0.0 { ((p.x - a.x) * ab.x + (p.y - a.y) * ab.y) / l2 } else { 0.0 };
    p.minus(a.plus(ab.scale(t.clamp(0.0, 1.0)))).len()
}

/// Whether `deg` is within an arc from `start` counter-clockwise to `end`.
fn in_span(deg: f64, (start, end): (f64, f64)) -> bool {
    let span = (end - start).rem_euclid(360.0);
    (deg - start).rem_euclid(360.0) <= span + 1e-9
}

/// How far `p` is from the geometry.
fn distance(p: Pt, g: &Geo) -> f64 {
    match *g {
        Geo::Point(q) => p.minus(q).len(),
        Geo::Line(a, b) => seg_dist(p, a, b),
        Geo::Circle(c, r, span) => {
            let v = p.minus(c);
            let deg = v.y.atan2(v.x).to_degrees();
            match span {
                Some(s) if !in_span(deg, s) => {
                    let (a, b) = (arc_point(c, r, s.0), arc_point(c, r, s.1));
                    p.minus(a).len().min(p.minus(b).len())
                }
                _ => (v.len() - r).abs(),
            }
        }
        Geo::Whole(_) => f64::INFINITY,
    }
}

/// The geometry under `p` (within `tol`) a pick of these classes takes: a point when one is
/// that near, else the nearest line or circle; Fix also takes any other object whole.
fn pick(d: &Drawing, p: Pt, tol: f64, picked: &[(String, Class)], accept: impl Fn(Class) -> bool) -> Option<(String, Class)> {
    let already_picked = |reference: &str| picked.iter().any(|(r, _)| r == reference);
    let mut best_point: Option<(f64, String)> = None;
    let mut best_curve: Option<(f64, String, Class)> = None;
    for i in (0..d.entities.len()).filter(|&i| d.selectable(i)) {
        for (r, g) in parts(d, i) {
            let class = g.class();
            if !accept(class) || already_picked(&r) {
                continue;
            }
            let dist = distance(p, &g);
            // NaN never counts as near.
            if dist.partial_cmp(&tol).is_none_or(|o| o == std::cmp::Ordering::Greater) {
                continue;
            }
            if class == P {
                if best_point.as_ref().is_none_or(|(b, _)| dist < *b) {
                    best_point = Some((dist, r));
                }
            } else if best_curve.as_ref().is_none_or(|(b, _, _)| dist < *b) {
                best_curve = Some((dist, r, class));
            }
        }
    }
    if let Some((_, r)) = best_point {
        return Some((r, P));
    }
    if let Some((_, r, class)) = best_curve {
        return Some((r, class));
    }
    if accept(Class::W) {
        let whole =
            |i: usize| d.entities.get(i).map(|e| write_ref(&e.id, None)).filter(|r| !already_picked(r) && matches!(geo(d, r), Some(Geo::Whole(_))));
        return d.hits(p, tol).into_iter().find_map(whole).map(|r| (r, Class::W));
    }
    None
}

/// The pick tolerance on the sheet, drawing units.
fn tolerance(ed: &CadEditor) -> f64 {
    6.0 / ed.zoom.max(1e-12)
}

/// What a click at `p` would pick with the tool now.
fn candidate(ed: &CadEditor, make: Make, p: Pt) -> Option<(String, Class)> {
    if ed.constraint.waiting {
        return None;
    }
    let picked = ed.constraint.classes();
    pick(&ed.drawing, p, tolerance(ed), &ed.constraint.picks, |c| make.accepts(&picked, c))
}

// ---- Measuring (a driving dimension's value as the geometry has it) -----------------------

/// An undirected direction in degrees, in [0, 180).
fn direction(a: Pt, b: Pt) -> f64 {
    let v = b.minus(a);
    v.y.atan2(v.x).to_degrees().rem_euclid(180.0)
}

/// The value a driving dimension on `on` has in the geometry as it is: what Enter keeps.
pub(crate) fn measured(d: &Drawing, make: Make, on: &[String]) -> Option<f64> {
    let g: Vec<Geo> = on.iter().map(|r| geo(d, r)).collect::<Option<_>>()?;
    let to_line = |p: Pt, a: Pt, b: Pt| {
        let ab = b.minus(a);
        let l = ab.len();
        (l > 0.0).then(|| ((p.x - a.x) * ab.y - (p.y - a.y) * ab.x).abs() / l)
    };
    let v = match (make, g.as_slice()) {
        (Make::Distance, [Geo::Point(a), Geo::Point(b)]) => a.minus(*b).len(),
        (Make::Distance, [Geo::Point(p), Geo::Line(a, b)] | [Geo::Line(a, b), Geo::Point(p)]) => to_line(*p, *a, *b)?,
        (Make::Distance, [Geo::Line(a, b)]) => b.minus(*a).len(),
        (Make::Radius, [Geo::Circle(_, r, _)]) => *r,
        (Make::Angle, [Geo::Line(a, b)]) => direction(*a, *b),
        (Make::Angle, [Geo::Line(a, b), Geo::Line(c, e)]) => (direction(*c, *e) - direction(*a, *b)).rem_euclid(180.0),
        _ => return None,
    };
    v.is_finite().then_some(v)
}

/// A number as shown: up to three decimals, no trailing zeros.
fn shown(v: f64) -> String {
    let s = format!("{v:.3}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s.is_empty() || s == "-0" { "0".into() } else { s.to_string() }
}

/// A driving value as the interface shows it: lengths in the input unit, angles in degrees, an
/// expression as typed (`L`), with what it comes to.
pub(crate) fn value_text(d: &Drawing, make: Make, v: &strix_cad::Num) -> String {
    let number = if make == Make::Angle { format!("{}°", shown(v.value)) } else { shown(strix_cad::Units::of(d).shown(v.value)) };
    match &v.expr {
        Some(e) if e.trim() != number => format!("{e} = {number}"),
        _ => number,
    }
}

/// A driving value as typed (in the command line or the Properties pane) as `cad.constrain` and
/// `cad.setConstraint` take it: a length in the input unit (or its own: `2.5m`) or an angle in
/// degrees is a number in the drawing's unit; anything else is an expression of the
/// calculations (`L`, `b/2`, `{L}` with its braces dropped).
pub(crate) fn value_param(d: &Drawing, make: Make, typed: &str) -> Result<Value, String> {
    let t = typed.trim();
    let t = t.strip_prefix('{').and_then(|s| s.strip_suffix('}')).map_or(t, str::trim);
    if t.is_empty() {
        return Err(tl!("Type a number or a parameter of the calculations").to_string());
    }
    let number = if make == Make::Angle {
        t.trim_end_matches('°').replace(',', ".").trim().parse::<f64>().ok().filter(|v| v.is_finite())
    } else {
        strix_cad::parse_length(t, strix_cad::Units::of(d))
    };
    Ok(number.map_or_else(|| json!(t), |v| json!(v)))
}

// ---- The tool -------------------------------------------------------------------------------

/// The prompt while a constraint tool runs.
pub(super) fn prompt(ed: &CadEditor) -> Option<String> {
    let Tool::Constrain(make) = ed.tool else { return None };
    let st = &ed.constraint;
    if st.waiting {
        let on: Vec<String> = st.picks.iter().map(|(r, _)| r.clone()).collect();
        let now = measured(&ed.drawing, make, &on).map(|v| value_text(&ed.drawing, make, &strix_cad::Num::new(v))).unwrap_or_default();
        return Some(format!(
            "{}: {} · {} {now}",
            tl!(make.label()),
            tl!("type the value, a number or a parameter of the calculations (L, b/2)"),
            tl!("Enter keeps")
        ));
    }
    Some(tl!(make.prompt(&st.classes())).to_string())
}

/// The picks are geometry the tool takes: a driving dimension asks for its value, a
/// geometric constraint is asked for.
fn finish(ed: &mut CadEditor, make: Make) {
    if make.driving() {
        ed.constraint.waiting = true;
        return;
    }
    let on: Vec<String> = ed.constraint.picks.drain(..).map(|(r, _)| r).collect();
    ed.constraint.request = Some(Request::Add { make, on, value: None });
}

/// A click (or a typed point) at `p` with a constraint tool: the geometry there picked, the
/// constraint asked for once the picks are complete.
pub(super) fn feed(ed: &mut CadEditor, make: Make, p: Pt) {
    ed.message.clear();
    if ed.constraint.waiting {
        ed.message = tl!("Type the value, or press Enter to keep the measured one").to_string();
        return;
    }
    let Some((r, class)) = candidate(ed, make, p) else {
        ed.message = tl!("Nothing there that this constraint takes").to_string();
        return;
    };
    ed.constraint.picks.push((r, class));
    let picked = ed.constraint.classes();
    if make.complete(&picked) && !make.extends(&picked) {
        finish(ed, make);
    }
}

/// Enter (or Space) with nothing typed: a driving dimension takes its measured value; a line
/// picked for a Distance or an Angle is taken alone (its length, its angle from the x axis).
/// True when the tool took it.
pub(super) fn enter(ed: &mut CadEditor) -> bool {
    let Tool::Constrain(make) = ed.tool else { return false };
    if ed.constraint.waiting {
        let on: Vec<String> = ed.constraint.picks.iter().map(|(r, _)| r.clone()).collect();
        match measured(&ed.drawing, make, &on) {
            Some(v) => add_with_value(ed, make, json!(v)),
            None => ed.message = tl!("Type the value: this geometry has no measure").to_string(),
        }
        return true;
    }
    if !ed.constraint.picks.is_empty() && make.complete(&ed.constraint.classes()) {
        finish(ed, make);
        return true;
    }
    false
}

fn add_with_value(ed: &mut CadEditor, make: Make, value: Value) {
    let on: Vec<String> = ed.constraint.picks.drain(..).map(|(r, _)| r).collect();
    ed.constraint.waiting = false;
    ed.constraint.request = Some(Request::Add { make, on, value: Some(value) });
}

/// Text typed in the command line with Enter while a driving dimension waits for its value (or
/// has geometry it takes): the value. True when it was taken.
pub(super) fn typed(ed: &mut CadEditor, typed: &str) -> bool {
    let Tool::Constrain(make) = ed.tool else { return false };
    let complete = !ed.constraint.picks.is_empty() && make.complete(&ed.constraint.classes());
    if !make.driving() || !(ed.constraint.waiting || complete) {
        return false;
    }
    match value_param(&ed.drawing, make, typed) {
        Ok(v) => add_with_value(ed, make, v),
        Err(e) => ed.message = e,
    }
    true
}

/// Esc: the value waited for, then the picks; the selected constraint at the idle prompt. True
/// when it took the key.
pub(super) fn escape(ed: &mut CadEditor) -> bool {
    let st = &mut ed.constraint;
    if st.waiting || !st.picks.is_empty() {
        st.restart();
        return true;
    }
    ed.tool == Tool::Select && ed.selection.is_empty() && st.selected.take().is_some()
}

/// A click on the sheet at the idle prompt: a constraint's symbol there selects it (and nothing
/// else). True when one was.
pub(super) fn click(ed: &mut CadEditor, resp: &egui::Response, hover: Option<Pos2>) -> bool {
    if !resp.clicked_by(egui::PointerButton::Primary) || ed.tool != Tool::Select || ed.picking || ed.grip.is_some() {
        return false;
    }
    let Some(h) = hover else { return false };
    let Some(id) = ed.constraint.badges.iter().rev().find(|(r, _)| r.contains(h)).map(|(_, id)| id.clone()) else { return false };
    ed.clear_selection();
    ed.constraint.selected = Some(id);
    true
}

/// Delete with a constraint selected (and no objects): it is removed. True when one was.
pub(super) fn delete_selected(app: &mut WordApp) -> bool {
    let Some(ed) = app.cad.as_mut() else { return false };
    if !ed.selection.is_empty() {
        return false;
    }
    let Some(id) = ed.constraint.selected.take() else { return false };
    ed.constraint.request = Some(Request::Remove { id });
    flush(app);
    true
}

// ---- Running the commands -------------------------------------------------------------------

/// After the frame: the change asked for is run, the drawing's check brought up to date.
pub(super) fn after_frame(app: &mut WordApp) {
    flush(app);
    refresh_check(app);
}

/// Runs the change asked for, if any, through the command channel, and reads the drawing back.
pub(crate) fn flush(app: &mut WordApp) {
    let Some(request) = app.cad.as_mut().and_then(|e| e.constraint.request.take()) else { return };
    let Some(ed) = app.cad.as_ref() else { return };
    let pos = ed.pos.clone();
    // The editor shows millimetres, while the commands use the saved drawing's unit.
    // Translate numeric lengths before dispatch so the constraint is the only edit.
    let value_in_source = |make: Make, value: &Value| {
        if matches!(make, Make::Distance | Make::Radius)
            && let Some(number) = value.as_f64()
            && let Some(source) = super::current_source(app, &pos)
            && let Ok(drawing) = Drawing::from_json(&source)
        {
            json!(number * (ed.drawing.unit.mm() / drawing.unit.mm()))
        } else {
            value.clone()
        }
    };
    let (command, params) = match &request {
        Request::Add { make, on, value } => {
            let mut p = json!({"type": make.name(), "on": on});
            if let Some(v) = value {
                p["value"] = value_in_source(*make, v);
            }
            ("cad.constrain", p)
        }
        Request::Set { id, value } => {
            let kind = ed.drawing.constraints.iter().find(|constraint| constraint.id == *id).map(|constraint| &constraint.kind);
            let value = kind.map_or_else(|| value.clone(), |kind| value_in_source(Make::of(kind), value));
            ("cad.setConstraint", json!({"id": id, "value": value}))
        }
        Request::Remove { id } => ("cad.unconstrain", json!({"id": id})),
    };
    super::select_drawing(app, &pos);
    let result = app.run(command, params);
    super::reload(app);
    let Some(ed) = app.cad.as_mut() else { return };
    match result {
        Ok(out) if out["report"]["converged"] == json!(false) => {
            let with: Vec<String> = out["report"]["unsatisfied"]
                .as_array()
                .map(|a| a.iter().filter_map(|v| v.as_str().map(str::to_string)).collect())
                .unwrap_or_default();
            let id = out["id"].as_str().unwrap_or_default().to_string();
            let make = match &request {
                Request::Add { make, .. } => *make,
                _ => ed.drawing.constraints.iter().find(|c| c.id == id).map_or(Make::Distance, |c| Make::of(&c.kind)),
            };
            ed.constraint.conflict = Some(Conflict { make, id, with });
            ed.message = conflict_text(ed).unwrap_or_default();
        }
        Ok(_) => {
            ed.constraint.conflict = None;
            ed.message.clear();
        }
        Err(e) => {
            ed.constraint.conflict = None;
            ed.message = e;
        }
    }
}

/// Updates the source on reload and dismisses a refusal about a previous drawing version.
pub(super) fn sync_source(ed: &mut CadEditor, source: Option<Arc<str>>) {
    let same = ed.source.as_ref().zip(source.as_ref()).is_some_and(|(old, new)| Arc::ptr_eq(old, new));
    if !same && ed.constraint.conflict.is_some() {
        if conflict_text(ed).as_deref() == Some(ed.message.as_str()) {
            ed.message.clear();
        }
        ed.constraint.conflict = None;
    }
    ed.source = source;
}

/// Asks `cad.constraints` about the drawing when its source changed since the last check.
fn refresh_check(app: &mut WordApp) {
    let Some(ed) = app.cad.as_ref() else { return };
    let Some(source) = ed.source.clone() else { return };
    if ed.constraint.checked.as_ref().is_some_and(|(s, _)| Arc::ptr_eq(s, &source)) {
        return;
    }
    let pos = ed.pos.clone();
    let check = if ed.drawing.constraints.is_empty() {
        Check::default()
    } else {
        super::select_drawing(app, &pos);
        let out = app.run("cad.constraints", json!({})).unwrap_or_default();
        let list = |k: &str| -> Vec<String> {
            out["report"][k].as_array().map(|a| a.iter().filter_map(|v| v.as_str().map(str::to_string)).collect()).unwrap_or_default()
        };
        Check { unsatisfied: list("unsatisfied"), unchecked: list("unchecked") }
    };
    if let Some(ed) = app.cad.as_mut() {
        ed.constraint.checked = Some((source, check));
        // A selected constraint that is gone (undone, removed with its geometry) is let go.
        if ed.constraint.selected.as_ref().is_some_and(|id| !ed.drawing.constraints.iter().any(|c| c.id == *id)) {
            ed.constraint.selected = None;
        }
    }
}

/// `ui.cadConstraint`: {"select": id | null} picks a constraint (as a click on its symbol),
/// {"show": bool} shows or hides the symbols, {"delete": true} removes the selected one;
/// returns the selection, whether the symbols show and the status line's words.
pub(super) fn command(app: &mut WordApp, p: &Value) -> Result<Value, String> {
    let Some(ed) = app.cad.as_mut() else { return Err("no CAD drawing is open".into()) };
    if let Some(v) = p.get("select") {
        ed.constraint.selected = match v {
            Value::Null => None,
            Value::String(id) if ed.drawing.constraints.iter().any(|c| c.id == *id) => {
                ed.clear_selection();
                Some(id.clone())
            }
            _ => return Err("select: the id of one of the drawing's constraints, or null".into()),
        };
    }
    if let Some(v) = p.get("show") {
        ed.constraint.show = v.as_bool().ok_or("show: true or false")?;
    }
    if p.get("delete").and_then(Value::as_bool) == Some(true) && !delete_selected(app) {
        return Err("select a constraint first".into());
    }
    refresh_check(app);
    let Some(ed) = app.cad.as_ref() else { return Ok(json!({})) };
    Ok(json!({"selected": ed.constraint.selected, "show": ed.constraint.show, "status": status_text(ed).map(|(t, _)| t)}))
}

// ---- The status line ------------------------------------------------------------------------

/// A constraint named for the status line: `c1 Horizontal`.
fn named(ed: &CadEditor, id: &str) -> String {
    let make = ed.drawing.constraints.iter().find(|c| c.id == id).map(|c| Make::of(&c.kind));
    let make = make.or_else(|| ed.constraint.conflict.as_ref().filter(|c| c.id == id).map(|c| c.make));
    match make {
        Some(m) => format!("{id} {}", tl!(m.label())),
        None => id.to_string(),
    }
}

/// The last refusal in words: the constraints in conflict, named.
fn conflict_text(ed: &CadEditor) -> Option<String> {
    let c = ed.constraint.conflict.as_ref()?;
    let names: Vec<String> = c.with.iter().map(|id| named(ed, id)).collect();
    Some(format!("{}: {} · {}", tl!("Constraints in conflict"), names.join(", "), tl!("not added, nothing moved")))
}

/// What the status line says about the constraints, and whether it is good news: solved, the
/// constraints not met, or the last one refused. None when the drawing has none.
pub(crate) fn status_text(ed: &CadEditor) -> Option<(String, bool)> {
    if let Some(t) = conflict_text(ed) {
        return Some((t, false));
    }
    let n = ed.drawing.constraints.len();
    if n == 0 {
        return None;
    }
    let check = ed.constraint.check().cloned().unwrap_or_default();
    let bad: Vec<String> = check.unsatisfied.iter().chain(&check.unchecked).map(|id| named(ed, id)).collect();
    if bad.is_empty() {
        Some((format!("{} ({n})", tl!("Constraints: solved")), true))
    } else {
        Some((format!("{}: {}", tl!("Constraints not met"), bad.join(", ")), false))
    }
}

/// The constraints' word in the status line (right to left layout: placed before the
/// coordinates).
pub(super) fn status(ed: &CadEditor, ui: &mut Ui) {
    let Some((text, good)) = status_text(ed) else { return };
    let color = if good { Color32::from_rgb(0x15, 0x80, 0x3D) } else { ui.visuals().error_fg_color };
    let mark = if good { "✓" } else { "⚠" };
    ui.add(egui::Label::new(egui::RichText::new(format!("{mark} {text}")).color(color)).truncate()).on_hover_text(&text);
}

// ---- The symbols ----------------------------------------------------------------------------

const BADGE: f32 = 16.0;
/// The symbols' ink and paper (the sheet is white in both themes).
const INK: Color32 = Color32::from_rgb(0x1D, 0x4E, 0xD8);
const PAPER: Color32 = Color32::from_rgb(0xEF, 0xF4, 0xFF);
const UNMET: Color32 = Color32::from_rgb(0xDC, 0x26, 0x26);
/// At most this many constraints get symbols in a frame (a hostile drawing holds 2000).
const MAX_SHOWN: usize = 400;

/// Where a symbol goes beside geometry `g` (screen), and the way further symbols there stack.
fn anchor(view: View, g: &Geo, d: &Drawing) -> Option<(Pos2, egui::Vec2)> {
    Some(match *g {
        Geo::Point(p) => (view.to_screen(p) + vec2(12.0, -12.0), vec2(BADGE + 2.0, 0.0)),
        Geo::Line(a, b) => {
            let (sa, sb) = (view.to_screen(a), view.to_screen(b));
            let along = (sb - sa).normalized();
            let along = if along.x < 0.0 || (along.x == 0.0 && along.y > 0.0) { -along } else { along };
            // Above the line (screen up), or to its right when it is plumb.
            let normal = vec2(along.y, -along.x);
            let normal = if normal.y > 0.0 { -normal } else { normal };
            let mid = sa + (sb - sa) * 0.5;
            (mid + normal * 13.0, along * (BADGE + 2.0))
        }
        Geo::Circle(c, r, span) => {
            let deg = span.map_or(45.0, |(s, e)| s + (e - s).rem_euclid(360.0) / 2.0);
            let on = view.to_screen(arc_point(c, r, deg));
            let out = (on - view.to_screen(c)).normalized();
            let out = if out.is_finite() { out } else { vec2(0.7, -0.7) };
            (on + out * 13.0, vec2(BADGE + 2.0, 0.0))
        }
        Geo::Whole(i) => {
            let e = d.entities.get(i)?;
            let first = d.shape(e).into_iter().flatten().next()?;
            (view.to_screen(first) + vec2(12.0, -12.0), vec2(BADGE + 2.0, 0.0))
        }
    })
}

/// Geometry `g` drawn over the sheet in `color` (what a symbol holds, what a click would pick).
fn highlight(painter: &egui::Painter, view: View, g: &Geo, d: &Drawing, color: Color32) {
    let stroke = Stroke::new(3.0, color);
    match *g {
        Geo::Point(p) => {
            painter.circle_stroke(view.to_screen(p), 5.0, stroke);
        }
        Geo::Line(a, b) => {
            painter.line_segment([view.to_screen(a), view.to_screen(b)], stroke);
        }
        Geo::Circle(c, r, span) => {
            let (s, sweep) = span.map_or((0.0, 360.0), |(s, e)| (s, (e - s).rem_euclid(360.0)));
            let n = 64usize;
            let pts: Vec<Pos2> = (0..=n).map(|k| view.to_screen(arc_point(c, r, s + sweep * k as f64 / n as f64))).collect();
            painter.add(Shape::line(pts, stroke));
        }
        Geo::Whole(i) => {
            if let Some(e) = d.entities.get(i) {
                for line in d.shape(e) {
                    let pts: Vec<Pos2> = line.iter().map(|&q| view.to_screen(q)).collect();
                    if pts.len() > 1 {
                        painter.add(Shape::line(pts, stroke));
                    }
                }
            }
        }
    }
}

/// How wide a symbol is with a driving value's `text`.
fn badge_width(painter: &egui::Painter, text: Option<&str>) -> f32 {
    BADGE + text.map_or(0.0, |t| painter.layout_no_wrap(t.to_string(), FontId::proportional(11.0), INK).size().x + 4.0)
}

/// One symbol at `at` (its centre-left): the constraint's icon, and a driving value's text.
fn badge(painter: &egui::Painter, at: Pos2, icon: &str, text: Option<&str>, (ink, paper, edge): (Color32, Color32, Color32)) -> Rect {
    let font = FontId::proportional(11.0);
    let galley = text.map(|t| painter.layout_no_wrap(t.to_string(), font, ink));
    let w = badge_width(painter, text);
    let r = Rect::from_min_size(pos2(at.x - BADGE / 2.0, at.y - BADGE / 2.0), vec2(w, BADGE));
    painter.rect_filled(r, 3.0, paper);
    painter.rect_stroke(r, 3.0, Stroke::new(1.0, edge), egui::StrokeKind::Inside);
    crate::icons::paint(painter, Rect::from_center_size(pos2(r.min.x + BADGE / 2.0, r.center().y), vec2(14.0, 14.0)), icon, ink, ink);
    if let Some(g) = galley {
        let y = r.center().y - g.size().y / 2.0;
        painter.galley(pos2(r.min.x + BADGE + 1.0, y), g, ink);
    }
    r
}

/// The constraints' symbols beside their geometry, the selected one and the one under the
/// pointer with their geometry lit; with a constraint tool, what is picked and what a click
/// would pick. Editor only: the page, the PDF and the picture draw the drawing's own primitives.
pub(super) fn paint(ed: &mut CadEditor, painter: &egui::Painter, view: View, hovering: Option<Pos2>, accent: Color32) {
    ed.constraint.view = Some(view);
    if !ed.selection.is_empty() {
        ed.constraint.selected = None;
    }
    let d = &ed.drawing;
    let tool = match ed.tool {
        Tool::Constrain(m) => Some(m),
        _ => None,
    };
    let mut badges = Vec::new();
    if ed.constraint.show || tool.is_some() {
        let check = ed.constraint.check().cloned().unwrap_or_default();
        let mut stacked: HashMap<(i32, i32), f32> = HashMap::new();
        for c in d.constraints.iter().take(MAX_SHOWN) {
            let make = Make::of(&c.kind);
            let unmet = check.unsatisfied.contains(&c.id) || check.unchecked.contains(&c.id);
            let selected = ed.constraint.selected.as_deref() == Some(c.id.as_str());
            let look = if selected {
                (Color32::WHITE, accent, accent)
            } else if unmet {
                (UNMET, Color32::from_rgb(0xFE, 0xF2, 0xF2), UNMET)
            } else {
                (INK, PAPER, Color32::from_rgb(0x93, 0xB4, 0xF5))
            };
            let geos: Vec<Geo> = c.on.iter().filter_map(|r| geo(d, r)).collect();
            let text = c.kind.value().map(|v| value_text(d, make, v));
            // A driving dimension shows once, with its value, by its geometry (between two
            // points); a geometric constraint beside each thing it holds (one point for a
            // coincidence).
            let places: Vec<Geo> = match (make, geos.as_slice()) {
                (Make::Distance, [Geo::Point(a), Geo::Point(b)]) => {
                    let (sa, sb) = (view.to_screen(*a), view.to_screen(*b));
                    painter.add(super::clipped_dashes(painter.clip_rect(), &[sa, sb], Stroke::new(1.0, look.2), 4.0, 3.0));
                    vec![Geo::Line(*a, *b)]
                }
                (Make::Coincident, [Geo::Point(p), ..]) | (Make::Coincident, [_, Geo::Point(p)]) => vec![Geo::Point(*p)],
                (m, [.., last]) if m.driving() => vec![*last],
                (_, all) => all.to_vec(),
            };
            for g in places {
                let Some((at, step)) = anchor(view, &g, d) else { continue };
                let key = ((at.x / 4.0).round() as i32, (at.y / 4.0).round() as i32);
                // Further symbols there go after this one, past its value's text too.
                let dir = step.normalized();
                let size = vec2(badge_width(painter, text.as_deref()), BADGE);
                let offset = stacked.entry(key).or_insert(0.0);
                let at = at + dir * *offset;
                *offset += dir.x.abs() * size.x + dir.y.abs() * size.y + 2.0;
                if !painter.clip_rect().expand(40.0).contains(at) {
                    continue;
                }
                let r = badge(painter, at, make.icon(), text.as_deref(), look);
                badges.push((r, c.id.clone()));
            }
        }
    }
    // What the symbol under the pointer, and the selected one, hold.
    let hovered = hovering.and_then(|h| badges.iter().rev().find(|(r, _)| r.contains(h)).map(|(_, id)| id.clone()));
    for id in [hovered, ed.constraint.selected.clone()].into_iter().flatten() {
        if let Some(c) = d.constraints.iter().find(|c| c.id == id) {
            for g in c.on.iter().filter_map(|r| geo(d, r)) {
                highlight(painter, view, &g, d, accent.gamma_multiply(0.6));
            }
        }
    }
    if let Some(make) = tool {
        for (r, _) in &ed.constraint.picks {
            if let Some(g) = geo(d, r) {
                highlight(painter, view, &g, d, accent);
            }
        }
        if let Some(h) = hovering
            && let Some((r, _)) = candidate(ed, make, view.to_drawing(h))
            && let Some(g) = geo(d, &r)
        {
            highlight(painter, view, &g, d, Color32::from_rgb(0xD9, 0x77, 0x06));
        }
    }
    ed.constraint.badges = badges;
}

// ---- The ribbon ------------------------------------------------------------------------------

/// The CAD Annotate tab's Constraints group: the geometric constraints, the driving dimensions
/// and Show Constraints.
pub(super) fn group(app: &mut WordApp, ui: &mut Ui) {
    use crate::widgets::{ButtonAction, big_checked, group, small};
    let Some((tool, show)) = app.cad.as_ref().map(|e| (e.tool, e.constraint.show)) else { return };
    group(ui, "Constraints", None, app, |ui, app| {
        for column in [
            &[Make::Horizontal, Make::Vertical, Make::Coincident][..],
            &[Make::Parallel, Make::Perpendicular, Make::Tangent],
            &[Make::Equal, Make::Fixed],
            &[Make::Distance, Make::Radius, Make::Angle],
        ] {
            super::stack(ui, &mut |ui| {
                for &m in column {
                    small(
                        ui,
                        app,
                        m.icon(),
                        Some(m.label()),
                        m.tip(),
                        ButtonAction::new("ui.cadTool", json!({"tool": m.name()}), tool == Tool::Constrain(m)),
                    );
                }
            });
        }
        big_checked(ui, app, "cadConShow", "Show\nConstraints", "ui.cadConstraint", json!({"show": !show}), show)
            .on_hover_text(tl!("Show the constraints' symbols beside the geometry (never printed)"));
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui_kittest::kittest::Queryable;

    type H = egui_kittest::Harness<'static, WordApp>;

    /// A document whose only paragraph holds `drawing`, after `calc` (calculations before it).
    fn app_with(drawing: Value, calc: &[&str]) -> WordApp {
        let mut app = WordApp::new(wordcraft_engine::Session::new(wordcraft_doc::Document::new()), crate::Services::default());
        app.session.run("document.setText", &json!({"text": ""})).unwrap();
        for c in calc {
            app.session.run("calc.insert", &json!({"text": c})).unwrap();
            app.session.run("text.newParagraph", &json!({})).unwrap();
        }
        app.session.run("insert.cad", &json!({"drawing": drawing})).unwrap();
        app.run("ui.cadEdit", json!({})).unwrap();
        app
    }

    fn sloped_line() -> Value {
        json!({"unit": "mm", "scale": 1, "entities": [{"id": "e1", "type": "line", "a": [0, 0], "b": [100, 50]}]})
    }

    fn harness(app: WordApp) -> H {
        let mut h = egui_kittest::Harness::builder().with_accessibility_check(false).with_size(egui::vec2(1600.0, 900.0)).build_ui_state(
            |ui, app: &mut WordApp| {
                let ctx = ui.ctx().clone();
                app.logic(&ctx);
                app.ui(ui);
            },
            app,
        );
        h.run_steps(3);
        h
    }

    /// A real click: move there, press, release, a frame each.
    fn click_at(h: &mut H, at: Pos2) {
        h.event(egui::Event::PointerMoved(at));
        h.step();
        for pressed in [true, false] {
            h.event(egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE });
            h.step();
        }
        h.run_steps(2);
    }

    /// Where drawing point `p` is on the sheet now.
    fn screen(h: &H, p: Pt) -> Pos2 {
        h.state().cad.as_ref().and_then(|e| e.constraint.view).map(|v| v.to_screen(p)).unwrap()
    }

    fn line_ends(app: &WordApp) -> (Pt, Pt) {
        let d = &app.cad.as_ref().unwrap().drawing;
        match &d.entities.iter().find(|e| e.id == "e1").unwrap().kind {
            Kind::Line { a, b } => (a.pt(), b.pt()),
            other => panic!("{other:?}"),
        }
    }

    fn constraints(app: &WordApp) -> Vec<strix_cad::Constraint> {
        app.cad.as_ref().unwrap().drawing.constraints.clone()
    }

    fn press(h: &mut H, key: egui::Key) {
        h.key_press(key);
        h.run_steps(3);
    }

    /// Acceptance 1: Horizontal chosen in the ribbon, the sloped line clicked: the drawing has
    /// the constraint, and the line is level.
    #[test]
    fn horizontal_then_a_click_on_the_line_levels_it() {
        let mut h = harness(app_with(sloped_line(), &[]));
        h.state_mut().ui.tab = "CAD Annotate".into();
        h.run_steps(2);
        let button = h.query_by_label(Make::Horizontal.tip()).map(|n| n.rect().center()).expect("the Horizontal button");
        click_at(&mut h, button);
        assert_eq!(h.state().cad.as_ref().unwrap().tool, Tool::Constrain(Make::Horizontal));
        let middle = screen(&h, Pt::new(50.0, 25.0));
        click_at(&mut h, middle);
        let list = constraints(h.state());
        assert_eq!(list.len(), 1, "{list:?}");
        assert_eq!(list[0].kind, ConstraintKind::Horizontal);
        assert_eq!(list[0].on, ["e1"]);
        let (a, b) = line_ends(h.state());
        assert!((a.y - b.y).abs() < 1e-6, "level: {a:?} {b:?}");
        // Its symbol is drawn beside the line, and the status line says it is solved.
        let ed = h.state().cad.as_ref().unwrap();
        assert_eq!(ed.constraint.badges.len(), 1);
        assert!(status_text(ed).is_some_and(|(t, good)| good && t.contains("solved")), "{:?}", status_text(ed));
    }

    /// Acceptance 2: a driving Distance with the value `L` from two clicks (the line's ends) and
    /// the value typed; the value changed in the Properties pane, the geometry follows.
    #[test]
    fn a_driving_distance_from_two_clicks_and_a_value_follows_the_pane() {
        let mut h = harness(app_with(sloped_line(), &["L := 80 mm"]));
        h.state_mut().run("ui.cadTool", json!({"tool": "distance"})).unwrap();
        h.run_steps(2);
        for p in [Pt::new(0.0, 0.0), Pt::new(100.0, 50.0)] {
            let at = screen(&h, p);
            click_at(&mut h, at);
        }
        assert!(h.state().cad.as_ref().unwrap().constraint.waiting, "the value is asked for");
        assert!(prompt(h.state().cad.as_ref().unwrap()).unwrap().contains("value"));
        h.state_mut().cad.as_mut().unwrap().command = "L".into();
        press(&mut h, egui::Key::Enter);
        let list = constraints(h.state());
        assert_eq!(list.len(), 1, "{list:?} {}", h.state().cad.as_ref().unwrap().message);
        assert_eq!(list[0].kind.value().and_then(|v| v.expr.clone()).as_deref(), Some("L"));
        assert_eq!(list[0].on, ["=e1.a", "=e1.b"]);
        let (a, b) = line_ends(h.state());
        assert!((a.minus(b).len() - 80.0).abs() < 1e-6, "{a:?} {b:?}");
        // The Properties pane: the tool ended, its symbol picked, the value typed over.
        press(&mut h, egui::Key::Escape);
        let id = list[0].id.clone();
        let badge = h.state().cad.as_ref().unwrap().constraint.badges.first().map(|(r, _)| r.center()).unwrap();
        click_at(&mut h, badge);
        assert_eq!(h.state().cad.as_ref().unwrap().constraint.selected.as_deref(), Some(id.as_str()));
        // The Properties pane is the rightmost field showing it.
        let field = h.query_all_by_value("L").map(|n| n.rect().center()).max_by(|a, b| a.x.total_cmp(&b.x)).expect("the value field");
        click_at(&mut h, field);
        h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
        h.event(egui::Event::Text("L/2".into()));
        h.run_steps(2);
        press(&mut h, egui::Key::Enter);
        h.run_steps(2);
        let list = constraints(h.state());
        assert_eq!(list[0].kind.value().and_then(|v| v.expr.clone()).as_deref(), Some("L/2"), "{}", h.state().cad.as_ref().unwrap().message);
        let (a, b) = line_ends(h.state());
        assert!((a.minus(b).len() - 40.0).abs() < 1e-6, "{a:?} {b:?}");
    }

    /// Acceptance 3: a constraint's symbol clicked selects it; Delete removes it; Undo brings it
    /// back.
    #[test]
    fn a_selected_constraint_is_deleted_and_undo_brings_it_back() {
        let mut h = harness(app_with(sloped_line(), &[]));
        h.state_mut().run("ui.cadTool", json!({"tool": "horizontal"})).unwrap();
        h.run_steps(2);
        let middle = screen(&h, Pt::new(50.0, 25.0));
        click_at(&mut h, middle);
        press(&mut h, egui::Key::Escape);
        assert_eq!(h.state().cad.as_ref().unwrap().tool, Tool::Select);
        assert_eq!(constraints(h.state()).len(), 1);
        let badge = h.state().cad.as_ref().unwrap().constraint.badges.first().map(|(r, _)| r.center()).unwrap();
        click_at(&mut h, badge);
        let ed = h.state().cad.as_ref().unwrap();
        assert!(ed.constraint.selected.is_some() && ed.selection.is_empty(), "the constraint, not the line");
        press(&mut h, egui::Key::Delete);
        assert!(constraints(h.state()).is_empty());
        assert_eq!(h.state().cad.as_ref().unwrap().drawing.entities.len(), 1, "the line stays");
        h.state_mut().run("edit.undo", json!({})).unwrap();
        h.run_steps(3);
        let list = constraints(h.state());
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].kind, ConstraintKind::Horizontal);
    }

    /// Acceptance 4: a Vertical on a line kept Horizontal is refused: the status line names both
    /// constraints and nothing moves.
    #[test]
    fn constraints_in_conflict_are_named_and_nothing_moves() {
        let mut h = harness(app_with(sloped_line(), &[]));
        h.state_mut().run("ui.cadTool", json!({"tool": "horizontal"})).unwrap();
        h.run_steps(2);
        let middle = screen(&h, Pt::new(50.0, 25.0));
        click_at(&mut h, middle);
        let before = h.state().cad.as_ref().unwrap().drawing.clone();
        let first = before.constraints[0].id.clone();
        let undo = h.state().session.undo_history().len();
        h.state_mut().run("ui.cadTool", json!({"tool": "vertical"})).unwrap();
        h.run_steps(2);
        let (a, b) = line_ends(h.state());
        let middle = screen(&h, a.plus(b).scale(0.5));
        click_at(&mut h, middle);
        let ed = h.state().cad.as_ref().unwrap();
        assert_eq!(ed.drawing.entities, before.entities, "nothing moved");
        assert_eq!(ed.drawing.constraints, before.constraints, "nothing added");
        assert_eq!(h.state().session.undo_history().len(), undo);
        let (text, good) = status_text(ed).unwrap();
        assert!(!good);
        let conflict = ed.constraint.conflict.clone().unwrap();
        assert_eq!(conflict.with.len(), 2, "{conflict:?}");
        assert!(text.contains(&format!("{first} Horizontal")) && text.contains(&format!("{} Vertical", conflict.id)), "{text}");
        assert!(ed.message.contains("conflict"), "{}", ed.message);
    }

    #[test]
    fn a_conflict_in_centimetres_leaves_source_and_undo_intact() {
        let drawing = json!({"unit": "cm", "scale": 1,
            "entities": [{"id": "e1", "type": "line", "a": [0, 0], "b": [10, 0]}],
            "constraints": [{"id": "c1", "type": "horizontal", "on": ["e1"]}]});
        let mut h = harness(app_with(drawing, &[]));
        let ed = h.state().cad.as_ref().unwrap();
        let pos = ed.pos.clone();
        let source = super::super::current_source(h.state(), &pos).unwrap();
        assert_eq!(Drawing::from_json(&source).unwrap().unit, strix_cad::Unit::Cm);
        let ends = line_ends(h.state());
        let undo = h.state().session.undo_history().len();
        h.state_mut().run("ui.cadTool", json!({"tool": "vertical"})).unwrap();
        let middle = screen(&h, Pt::new(50.0, 0.0));
        click_at(&mut h, middle);
        let ed = h.state().cad.as_ref().unwrap();
        let (status, good) = status_text(ed).unwrap();
        assert!(!good && status.contains("c1 Horizontal") && status.contains("Vertical"), "{status}");
        assert_eq!(line_ends(h.state()), ends);
        assert_eq!(super::super::current_source(h.state(), &pos).unwrap(), source);
        assert_eq!(h.state().session.undo_history().len(), undo);
    }

    #[test]
    fn numeric_driving_values_use_the_source_unit_and_one_undo_step() {
        let mut drawing = sloped_line();
        drawing["unit"] = json!("cm");
        drawing["input"] = json!("mm");
        drawing["entities"][0]["b"] = json!([10, 5]);
        let mut app = app_with(drawing, &[]);
        let pos = app.cad.as_ref().unwrap().pos.clone();
        let undo = app.session.undo_history().len();
        let ed = app.cad.as_mut().unwrap();
        ed.constraint.request = Some(Request::Add { make: Make::Distance, on: vec!["e1".into()], value: Some(json!(80)) });
        flush(&mut app);
        let (a, b) = line_ends(&app);
        assert!((a.minus(b).len() - 80.0).abs() < 1e-6);
        assert_eq!(app.session.undo_history().len(), undo + 1, "one undo step for the new constraint");
        let source = super::super::current_source(&app, &pos).unwrap();
        assert_eq!(Drawing::from_json(&source).unwrap().unit, strix_cad::Unit::Cm);
        let id = constraints(&app)[0].id.clone();
        app.cad.as_mut().unwrap().constraint.request = Some(Request::Set { id, value: json!(40) });
        flush(&mut app);
        let (a, b) = line_ends(&app);
        assert!((a.minus(b).len() - 40.0).abs() < 1e-6);
        assert_eq!(app.session.undo_history().len(), undo + 2, "one undo step for the new value");
    }

    #[test]
    fn clicking_another_constraint_applies_the_focused_value() {
        let drawing = json!({"unit": "mm", "scale": 1,
            "entities": [{"id": "e1", "type": "line", "a": [0, 0], "b": [100, 0]}, {"id": "e2", "type": "circle", "c": [45, 50], "r": 20}],
            "constraints": [{"id": "c1", "type": "distance", "on": ["e1"], "value": 100}, {"id": "c2", "type": "radius", "on": ["e2"], "value": 20}]});
        let mut h = harness(app_with(drawing, &[]));
        let badge = |h: &H, id: &str| h.state().cad.as_ref().unwrap().constraint.badges.iter().find(|(_, key)| key == id).unwrap().0.center();
        let first = badge(&h, "c1");
        click_at(&mut h, first);
        let field = h.query_all_by_value("100").map(|n| n.rect().center()).max_by(|a, b| a.x.total_cmp(&b.x)).expect("the value field");
        click_at(&mut h, field);
        h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
        h.event(egui::Event::Text("75".into()));
        h.run_steps(2);
        assert!(h.state().cad.as_ref().unwrap().panel_typing);
        assert_eq!(constraints(h.state())[0].kind.value().unwrap().value, 100.0);
        let second = badge(&h, "c2");
        click_at(&mut h, second);
        let (a, b) = line_ends(h.state());
        assert!((a.minus(b).len() - 75.0).abs() < 1e-6, "the blur must apply the first value: {a:?}, {b:?}");
        assert_eq!(constraints(h.state())[1].kind.value().unwrap().value, 20.0);
    }

    #[test]
    fn coincident_takes_two_overlapping_endpoints() {
        let mut drawing = sloped_line();
        drawing["entities"].as_array_mut().unwrap().push(json!({"id": "e2", "type": "line", "a": [100, 50], "b": [130, 0]}));
        let mut h = harness(app_with(drawing, &[]));
        h.state_mut().run("ui.cadTool", json!({"tool": "coincident"})).unwrap();
        let joint = screen(&h, Pt::new(100.0, 50.0));
        click_at(&mut h, joint);
        assert_eq!(h.state().cad.as_ref().unwrap().constraint.picks, [("=e1.b".into(), P)]);
        click_at(&mut h, joint);
        let list = constraints(h.state());
        assert_eq!(list.len(), 1, "{list:?}");
        assert_eq!(list[0].kind, ConstraintKind::Coincident);
        assert_eq!(list[0].on, ["=e1.b", "=e2.a"]);
    }

    #[test]
    fn undo_clears_a_conflict_for_the_previous_source() {
        let mut h = harness(app_with(sloped_line(), &[]));
        h.state_mut().run("ui.cadTool", json!({"tool": "horizontal"})).unwrap();
        let middle = screen(&h, Pt::new(50.0, 25.0));
        click_at(&mut h, middle);
        h.state_mut().run("ui.cadTool", json!({"tool": "vertical"})).unwrap();
        let (a, b) = line_ends(h.state());
        let middle = screen(&h, a.plus(b).scale(0.5));
        click_at(&mut h, middle);
        assert!(status_text(h.state().cad.as_ref().unwrap()).is_some_and(|(text, good)| !good && text.contains("conflict")));
        h.state_mut().run("edit.undo", json!({})).unwrap();
        h.run_steps(3);
        let ed = h.state().cad.as_ref().unwrap();
        assert!(ed.drawing.constraints.is_empty());
        assert!(status_text(ed).is_none(), "{:?}", status_text(ed));
        assert!(ed.message.is_empty(), "{}", ed.message);
    }

    /// Acceptance 5: the symbols are the editor's: the page's picture, the SVG image and the PDF
    /// are the same with constraints as without.
    #[test]
    fn constraint_symbols_never_reach_the_page_the_pdf_or_the_svg() {
        let plain = json!({"unit": "mm", "scale": 1, "entities": [
            {"id": "e1", "type": "line", "a": [0, 0], "b": [100, 0]},
            {"id": "e2", "type": "circle", "c": [50, 30], "r": 10}]});
        let mut constrained = plain.clone();
        constrained["constraints"] = json!([
            {"id": "c2", "type": "distance", "on": ["e1"], "value": 100},
            {"id": "c1", "type": "horizontal", "on": ["e1"]},
            {"id": "c3", "type": "radius", "on": ["e2"], "value": 10}]);
        let out = |drawing: &Value| {
            let mut doc = wordcraft_doc::Document::new();
            // Pin PDF metadata so the comparison includes the exported graphics byte for byte.
            doc.core.created = "2026-01-01T00:00:00Z".into();
            let mut s = wordcraft_engine::Session::new(doc);
            s.run("document.setText", &json!({"text": ""})).unwrap();
            s.run("insert.cad", &json!({"drawing": drawing})).unwrap();
            let (pos, _) = wordcraft_engine::cmd::cad::selected_drawing(&s).unwrap();
            let graphic = match s.doc.para_at(&pos).and_then(|p| p.object_at(pos.off)) {
                Some(wordcraft_doc::InlineObject::Graphic { graphic, .. }) => graphic.clone(),
                _ => panic!("no drawing"),
            };
            let pdf = s.print_pdf(&json!({})).unwrap().0;
            (graphic.items.clone(), graphic.svg.clone(), pdf)
        };
        let (items, svg, pdf) = out(&plain);
        let (items_c, svg_c, pdf_c) = out(&constrained);
        assert!(!items.is_empty());
        assert_eq!(items, items_c, "the page draws the same");
        assert_eq!(svg, svg_c, "the SVG image is the same");
        assert!(pdf == pdf_c, "the exported PDF bytes, including page graphics, differ");
        // The editor itself draws them, one per constraint (the coincidence of none here).
        let mut h = harness(app_with(constrained, &[]));
        h.run_steps(2);
        let badges = h.state().cad.as_ref().unwrap().constraint.badges.clone();
        assert_eq!(badges.len(), 3);
        // Two on the same line stack side by side, the value's text not covered.
        for (i, (a, _)) in badges.iter().enumerate() {
            for (b, _) in badges.iter().skip(i + 1) {
                assert!(!a.shrink(0.5).intersects(b.shrink(0.5)), "{a:?} overlaps {b:?}");
            }
        }
        h.state_mut().run("ui.cadConstraint", json!({"show": false})).unwrap();
        h.run_steps(2);
        assert!(h.state().cad.as_ref().unwrap().constraint.badges.is_empty(), "hidden with Show Constraints off");
    }

    /// Acceptance 6 (part): every word the constraint tools draw goes through translation: the
    /// symbols, the status line, the prompt and the Properties pane's section, in the
    /// pseudo-language.
    #[test]
    fn constraint_words_go_through_translation() {
        let mut app = app_with(sloped_line(), &["L := 80 mm"]);
        app.run("ui.cadTool", json!({"tool": "distance"})).unwrap();
        let ed = app.cad.as_mut().unwrap();
        ed.constraint.picks = vec![("=e1.a".into(), P), ("=e1.b".into(), P)];
        ed.constraint.request = Some(Request::Add { make: Make::Distance, on: vec!["=e1.a".into(), "=e1.b".into()], value: Some(json!("L")) });
        after_frame(&mut app);
        let id = constraints(&app)[0].id.clone();
        app.run("ui.cadConstraint", json!({"select": id})).unwrap();
        // A refusal on top, so its words show too.
        let ed = app.cad.as_mut().unwrap();
        ed.constraint.conflict = Some(Conflict { make: Make::Vertical, id: "c9".into(), with: vec![id, "c9".into()] });
        crate::i18n::pseudo::set(true);
        let ctx = egui::Context::default();
        let mut drawn = Vec::new();
        for _ in 0..3 {
            let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                let Some(ed) = app.cad.as_mut() else { return };
                status(ed, ui);
                let _ = crate::cad_panel::show(ed, ui);
                let view = View { rect: ui.max_rect(), center: Pt::new(50.0, 25.0), zoom: 2.0 };
                paint(ed, ui.painter(), view, None, Color32::BLUE);
                ui.label(prompt(ed).unwrap_or_default());
                ed.tool = Tool::Constrain(Make::Angle);
                ui.label(prompt(ed).unwrap_or_default());
            });
            drawn.clear();
            fn texts(shape: &Shape, out: &mut Vec<String>) {
                match shape {
                    Shape::Text(t) => out.push(t.galley.text().to_string()),
                    Shape::Vec(v) => v.iter().for_each(|s| texts(s, out)),
                    _ => {}
                }
            }
            for s in &out.shapes {
                texts(&s.shape, &mut drawn);
            }
            out.textures_delta.clear();
        }
        crate::i18n::pseudo::set(false);
        let bad: Vec<&String> = drawn
            .iter()
            .filter(|t| {
                let plain = crate::i18n::pseudo::unmarked(t);
                plain.as_bytes().windows(2).any(|w| w[0].is_ascii_alphabetic() && w[1].is_ascii_alphabetic())
            })
            .collect();
        assert!(drawn.len() > 5, "{drawn:?}");
        assert!(bad.is_empty(), "untranslated: {bad:?}");
    }

    /// The tools take only the geometry the model's contract lists, in its order: a point then a
    /// line for a Distance, a line alone with Enter; Esc drops the picks.
    #[test]
    fn picks_follow_the_contract() {
        assert!(Make::Horizontal.complete(&[L]) && !Make::Horizontal.extends(&[L]));
        assert!(Make::Horizontal.accepts(&[P], P) && !Make::Horizontal.accepts(&[P], L));
        assert!(Make::Distance.complete(&[L]) && Make::Distance.extends(&[L]));
        assert!(!Make::Radius.accepts(&[], L) && Make::Radius.accepts(&[], C));
        assert!(Make::Fixed.accepts(&[], Class::W) && !Make::Fixed.extends(&[P]));
        for m in Make::ALL {
            assert_eq!(Make::parse(m.name()), Some(m));
            assert_eq!(Tool::parse(m.name()), Some(Tool::Constrain(m)));
        }
        let mut app = app_with(sloped_line(), &[]);
        app.run("ui.cadTool", json!({"tool": "distance"})).unwrap();
        let ed = app.cad.as_mut().unwrap();
        ed.zoom = 1.0;
        feed(ed, Make::Distance, Pt::new(50.0, 25.0));
        assert_eq!(ed.constraint.picks, [("e1".to_string(), L)]);
        assert!(!ed.constraint.waiting, "a point may follow");
        assert!(enter(ed) && ed.constraint.waiting, "Enter: the line's length");
        assert!(prompt(ed).unwrap().contains(&shown(100f64.hypot(50.0))), "{:?}", prompt(ed));
        assert!(escape(ed) && ed.constraint.picks.is_empty() && !ed.constraint.waiting);
        // Nothing there: nothing picked, and said so.
        feed(ed, Make::Distance, Pt::new(500.0, 500.0));
        assert!(ed.constraint.picks.is_empty() && !ed.message.is_empty());
    }

    /// Typed values: lengths in the input unit (or their own), angles in degrees, anything else
    /// an expression of the calculations.
    #[test]
    fn typed_values_are_numbers_or_expressions() {
        let mut d = Drawing { unit: strix_cad::Unit::Mm, ..Drawing::default() };
        d.input = Some(strix_cad::Unit::Cm);
        assert_eq!(value_param(&d, Make::Distance, "2,5"), Ok(json!(25.0)));
        assert_eq!(value_param(&d, Make::Distance, "1m"), Ok(json!(1000.0)));
        assert_eq!(value_param(&d, Make::Radius, "{L}"), Ok(json!("L")));
        assert_eq!(value_param(&d, Make::Angle, "30°"), Ok(json!(30.0)));
        assert_eq!(value_param(&d, Make::Angle, "alpha/2"), Ok(json!("alpha/2")));
        assert!(value_param(&d, Make::Distance, "  ").is_err());
    }

    /// References are read as the model reads them, so the symbols sit on the geometry named.
    #[test]
    fn references_name_the_geometry() {
        let d = Drawing::from_json(
            r#"{"unit":"mm","entities":[{"id":"e1","type":"line","a":[0,0],"b":[10,0]},
            {"id":"e.2","type":"point","p":[3,4]},
            {"id":"e3","type":"polyline","pts":[[0,0],[5,0],[5,5]],"closed":true},
            {"id":"e4","type":"arc","c":[0,0],"r":2,"start":0,"end":90}]}"#,
        )
        .unwrap();
        assert!(matches!(geo(&d, "=e1.b"), Some(Geo::Point(p)) if p == Pt::new(10.0, 0.0)));
        assert!(matches!(geo(&d, "e1.a"), Some(Geo::Point(p)) if p == Pt::new(0.0, 0.0)));
        assert!(matches!(geo(&d, "=e\\.2"), Some(Geo::Point(p)) if p == Pt::new(3.0, 4.0)));
        assert!(matches!(geo(&d, "=e3.s2"), Some(Geo::Line(a, b)) if a == Pt::new(5.0, 5.0) && b == Pt::new(0.0, 0.0)));
        assert!(geo(&d, "=e3.s3").is_none());
        assert!(matches!(geo(&d, "=e4.b"), Some(Geo::Point(p)) if (p.y - 2.0).abs() < 1e-9));
        assert_eq!(write_ref("e.2", None), "=e\\.2");
        assert_eq!(ref_label(&d, "=e3.1"), "e3 vertex 2");
        // A pick on the arc away from its span takes nothing there.
        assert!(pick(&d, Pt::new(-2.0, 0.0), 0.1, &[], |c| c == C).is_none());
        assert_eq!(pick(&d, Pt::new(0.0, 2.0), 0.1, &[], |c| c == C).map(|p| p.0), Some("e4".into()));
    }
}
