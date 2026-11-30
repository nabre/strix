//! Geometric constraints and driving dimensions (`docs/cad.md`, «Constraints»), and the solver
//! that moves a drawing's free coordinates to meet them.
//!
//! A constraint names geometry by entity id and part (`"e1"`, `"e1.a"`, `"e2.c"`, `"e4.s0"`).
//! Coordinates that are expressions are driven by the calculations and never move; so do those a
//! `fixed` constraint holds. Every other coordinate a constraint reaches is an unknown. The
//! solver is Levenberg-Marquardt whose steps are the least-norm ones (damped least squares
//! solved by CGLS from zero, so each step lies in the Jacobian's row space): an under-constrained
//! drawing moves as little as it can. Derivatives are exact (forward-mode dual numbers). When the
//! solver can't meet every constraint the drawing is left exactly as it was.

use std::collections::{HashMap, HashSet};
use std::ops::{Add, Div, Mul, Neg, Sub};

use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::MAX_COORD;
use crate::model::{Drawing, Entity, Kind, Num, P};

/// Most constraints in one drawing.
pub const MAX_CONSTRAINTS: usize = 2000;
/// Most solver iterations (trial steps, accepted or not) in one solve.
pub const MAX_ITERATIONS: usize = 100;
/// A constraint is met when its error is at most this, in drawing units (angles count as the
/// distance they move the lines' ends); drawings larger than 10⁶ units allow proportionally more.
pub const TOLERANCE: f64 = 1e-6;
/// Most geometry references in one constraint (a `fixed` may name many).
const MAX_REFS: usize = 64;
/// Most multiply-adds one solve may spend on its linear algebra: a hostile drawing ends in time.
const WORK: usize = 30_000_000;
/// The most a direction turns in one solver step, radians (10°).
const MAX_TURN: f64 = 10.0 * std::f64::consts::PI / 180.0;
/// Most multiply-adds the redundancy check may spend on one group of connected constraints.
const RANK_WORK: usize = 20_000_000;

/// What a constraint asks of its geometry.
#[derive(Debug, Clone, PartialEq)]
pub enum ConstraintKind {
    /// A line (or the segment between two points) level.
    Horizontal,
    /// A line (or the segment between two points) plumb.
    Vertical,
    Parallel,
    Perpendicular,
    /// Two points at the same place, or a point on a line (its infinite line) or on a circle.
    Coincident,
    /// A line and a circle, or two circles (touching outside or inside, as they are now).
    Tangent,
    /// Two lines of the same length, or two circles of the same radius.
    Equal,
    /// The named geometry never moves.
    Fixed,
    /// Between two points, from a point to a line, or a line's length (drawing units).
    Distance {
        value: Num,
    },
    /// A circle's or arc's radius (drawing units).
    Radius {
        value: Num,
    },
    /// A line's angle from the x axis, or from the first line to the second, counter-clockwise
    /// in degrees (lines have no direction: `30` and `210` are the same).
    Angle {
        value: Num,
    },
}

impl ConstraintKind {
    /// Its name in the JSON (`"horizontal"`, `"distance"`…).
    pub fn name(&self) -> &'static str {
        match self {
            ConstraintKind::Horizontal => "horizontal",
            ConstraintKind::Vertical => "vertical",
            ConstraintKind::Parallel => "parallel",
            ConstraintKind::Perpendicular => "perpendicular",
            ConstraintKind::Coincident => "coincident",
            ConstraintKind::Tangent => "tangent",
            ConstraintKind::Equal => "equal",
            ConstraintKind::Fixed => "fixed",
            ConstraintKind::Distance { .. } => "distance",
            ConstraintKind::Radius { .. } => "radius",
            ConstraintKind::Angle { .. } => "angle",
        }
    }

    /// The kind called `name`; a driving dimension needs its `value`.
    pub fn parse(name: &str, value: Option<Num>) -> Option<ConstraintKind> {
        Some(match (name.trim(), value) {
            ("horizontal", _) => ConstraintKind::Horizontal,
            ("vertical", _) => ConstraintKind::Vertical,
            ("parallel", _) => ConstraintKind::Parallel,
            ("perpendicular", _) => ConstraintKind::Perpendicular,
            ("coincident", _) => ConstraintKind::Coincident,
            ("tangent", _) => ConstraintKind::Tangent,
            ("equal", _) => ConstraintKind::Equal,
            ("fixed", _) => ConstraintKind::Fixed,
            ("distance", Some(value)) => ConstraintKind::Distance { value },
            ("radius", Some(value)) => ConstraintKind::Radius { value },
            ("angle", Some(value)) => ConstraintKind::Angle { value },
            _ => return None,
        })
    }

    /// A driving dimension's value.
    pub fn value(&self) -> Option<&Num> {
        match self {
            ConstraintKind::Distance { value } | ConstraintKind::Radius { value } | ConstraintKind::Angle { value } => Some(value),
            _ => None,
        }
    }

    /// A driving dimension's value, and whether it is a length (else an angle).
    pub(crate) fn value_mut(&mut self) -> Option<(&mut Num, bool)> {
        match self {
            ConstraintKind::Distance { value } | ConstraintKind::Radius { value } => Some((value, true)),
            ConstraintKind::Angle { value } => Some((value, false)),
            _ => None,
        }
    }
}

/// A constraint: a stable id (`c1`, `c2`…), what it asks, and the geometry it holds, by entity
/// id and part: `"e1"` a whole entity, `"e1.a"`/`"e1.b"` a line's (dimension's) ends or an arc's
/// start and end points, `"e2.c"` a centre (circle, arc, angle), `"e3.p"` a point's, text's or
/// level mark's point, `"e4.0"` a polyline's vertex 0 and `"e4.s0"` its segment from vertex 0 to
/// vertex 1 (the chord, if it bulges).
#[derive(Debug, Clone, PartialEq)]
pub struct Constraint {
    pub id: String,
    pub kind: ConstraintKind,
    pub on: Vec<String>,
}

/// The JSON form, keys in this order: `{"id", "type", "on", "value"}`.
#[derive(Serialize)]
struct RawOut<'a> {
    id: &'a str,
    #[serde(rename = "type")]
    kind: &'static str,
    on: &'a [String],
    #[serde(skip_serializing_if = "Option::is_none")]
    value: Option<&'a Num>,
}

#[derive(Deserialize)]
struct RawIn {
    #[serde(default)]
    id: String,
    #[serde(rename = "type")]
    kind: String,
    #[serde(default)]
    on: Vec<String>,
    #[serde(default)]
    value: Option<Num>,
}

impl Serialize for Constraint {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        RawOut { id: &self.id, kind: self.kind.name(), on: &self.on, value: self.kind.value() }.serialize(s)
    }
}

impl<'de> Deserialize<'de> for Constraint {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let raw = RawIn::deserialize(d)?;
        let kind = ConstraintKind::parse(&raw.kind, raw.value).ok_or_else(|| serde::de::Error::custom("not a constraint"))?;
        Ok(Constraint { id: raw.id, kind, on: raw.on })
    }
}

/// Reads a drawing's `constraints` leniently: what isn't a list is none, an item that isn't a
/// constraint is left out, at most [`MAX_CONSTRAINTS`] kept.
pub(crate) fn read_list<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<Constraint>, D::Error> {
    let serde_json::Value::Array(items) = serde_json::Value::deserialize(d)? else { return Ok(Vec::new()) };
    Ok(items.into_iter().filter_map(|i| Constraint::deserialize(i).ok()).take(MAX_CONSTRAINTS).collect())
}

/// What [`Drawing::solve_constraints`] did.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct SolveReport {
    /// Every constraint is met (the geometry moved to meet them); `false`: nothing moved.
    pub converged: bool,
    /// The constraints not met (empty when it converged), in order: when the solve failed,
    /// those not met in the geometry kept and those in conflict with them, which the solver
    /// couldn't meet where it stopped (so both of a level and a plumb on one line, whichever
    /// the line is now).
    pub unsatisfied: Vec<String>,
    /// The constraints the ones before them (or the numbers expressions and `fixed` hold)
    /// imply, wherever the geometry goes: removing them changes no solution. Only what can be
    /// shown is listed: the same equation again, coincidences, lengths, radii and directions
    /// that follow from earlier ones (a = b and b = c give a = c; two level lines are
    /// parallel). Never a constraint not met. In order.
    pub redundant: Vec<String>,
    /// The constraints that only depend on the ones before them to first order, in the geometry
    /// reported (their gradients in the span of the earlier ones'), but aren't shown to be
    /// implied: removing one may let the geometry go somewhere else too (two distances from
    /// the ends of a segment of twice that length meet at its middle; one alone allows a
    /// circle). A hint of local over-constraint, never in `redundant` or `unsatisfied`. In order.
    pub dependent: Vec<String>,
    /// Solver iterations spent.
    pub iterations: usize,
    /// The constraints that couldn't be checked at all: naming geometry the drawing doesn't
    /// have, in a combination their kind doesn't take, or past the limits
    /// ([`MAX_CONSTRAINTS`], 64 references). Only [`Drawing::check_constraints`] can report any
    /// (solving drops them first); `converged` is then false.
    pub unchecked: Vec<String>,
}

impl Drawing {
    /// Moves the free coordinates the constraints reach so every constraint is met, with the
    /// least movement. Constraints naming geometry the drawing doesn't have are dropped first.
    /// Driving dimensions use their values as they are ([`Drawing::resolve`] evaluates their
    /// expressions, then solves). If the solver can't meet them all, the drawing is left as it
    /// was and the report says which aren't met. Deterministic and idempotent: solving a solved
    /// drawing changes nothing.
    pub fn solve_constraints(&mut self) -> SolveReport {
        self.sanitize_constraints();
        if self.constraints.is_empty() {
            return SolveReport { converged: true, ..SolveReport::default() };
        }
        let sys = System::build(&self.entities, &self.constraints);
        let out = sys.solve();
        let n = self.constraints.len();
        let converged = out.converged && out.x.iter().all(|v| v.is_finite()) && !sys.unmet(&out.x, out.tol, n).contains(&true);
        if converged {
            for (slot, v) in sys.slots.iter().zip(&out.x) {
                if let Some(num) = self.entities.get_mut(slot.0).and_then(|e| num_mut(&mut e.kind, slot.1)) {
                    num.value = v.clamp(-MAX_COORD, MAX_COORD);
                }
            }
        }
        // The report describes the geometry the drawing has now: the solution, or the drawing
        // as it was. When that failed, the constraints in conflict are those not met in the
        // geometry kept and those the solver couldn't meet with them where it stopped: a level
        // line kept level is still in conflict with the plumb it can't also be.
        let mut report = if converged {
            sys.report(&self.constraints, &out.x, out.tol, None)
        } else {
            let stopped = out.x.iter().all(|v| v.is_finite()).then_some(&out.x[..]);
            sys.report(&self.constraints, &sys.x0, out.tol, stopped)
        };
        report.iterations = out.iterations;
        report
    }

    /// The constraints checked on the geometry as it is, nothing moved or dropped: which aren't
    /// met, which are redundant (as [`Drawing::solve_constraints`] reports them); `converged`
    /// when all are met, `iterations` 0.
    pub fn check_constraints(&self) -> SolveReport {
        let sys = System::build(&self.entities, &self.constraints);
        sys.report(&self.constraints, &sys.x0, sys.tolerance(), None)
    }

    /// Constraints made safe: at most [`MAX_CONSTRAINTS`], each naming geometry the drawing has
    /// in a combination its kind takes (others dropped: so a constraint goes with an entity it
    /// names), values finite, ids unique and non-empty (`c1`, `c2`…).
    pub(crate) fn sanitize_constraints(&mut self) {
        if self.constraints.is_empty() {
            return;
        }
        self.constraints.truncate(MAX_CONSTRAINTS);
        let ids = entity_ids(&self.entities);
        let entities = &self.entities;
        self.constraints.retain_mut(|c| {
            // Written so it can only ever mean what it names now.
            for r in c.on.iter_mut() {
                if let Some((e, part)) = resolve_ref(&ids, r).and_then(|(i, part)| Some((entities.get(i)?, part))) {
                    *r = write_ref(&e.id, part.as_deref());
                }
            }
            if let Some((v, _)) = c.kind.value_mut() {
                v.value = if v.value.is_finite() { v.value.clamp(-MAX_COORD, MAX_COORD) } else { 0.0 };
            }
            c.on.len() <= MAX_REFS && shapes(entities, &ids, &c.on).is_some_and(|s| fits(&c.kind, &s))
        });
        // The ids already good are kept (the first of each), then the others get fresh ones.
        let mut seen = HashSet::new();
        let keep: Vec<bool> = self.constraints.iter().map(|c| !c.id.is_empty() && c.id.chars().count() <= 64 && seen.insert(c.id.clone())).collect();
        let mut next = 1usize;
        for (c, keep) in self.constraints.iter_mut().zip(keep) {
            if !keep {
                while !seen.insert(format!("c{next}")) {
                    next += 1;
                }
                c.id = format!("c{next}");
            }
        }
    }

    /// Converted literal distances and radii when the drawing's unit changes (`k` new units per
    /// old one); expressions are worked out in the new unit when the drawing is next resolved.
    pub(crate) fn scale_constraint_lengths(&mut self, k: f64) {
        for c in &mut self.constraints {
            if let Some((v, true)) = c.kind.value_mut()
                && v.expr.is_none()
            {
                v.value *= k;
            }
        }
    }
}

fn entity_ids(entities: &[Entity]) -> HashMap<&str, usize> {
    let mut ids = HashMap::with_capacity(entities.len());
    for (i, e) in entities.iter().enumerate() {
        ids.entry(e.id.as_str()).or_insert(i);
    }
    ids
}

// ---- Geometry references -------------------------------------------------------------------

/// A number of the drawing: entity index, index of the number in the entity (see [`num`]).
type Slot = (usize, usize);

/// A point as the drawing stores it.
#[derive(Clone, Copy)]
enum PtS {
    Plain(Slot, Slot),
    /// An arc's start or end point: centre, radius, angle (degrees).
    ArcEnd {
        cx: Slot,
        cy: Slot,
        r: Slot,
        ang: Slot,
    },
}

/// What a reference names.
#[derive(Clone, Copy)]
enum Shape {
    Point(PtS),
    Line(PtS, PtS),
    /// A circle or arc: centre and radius.
    Circle(PtS, Slot),
    /// Any other entity whole (only `fixed` takes it).
    Whole(usize),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Class {
    P,
    L,
    C,
    W,
}

impl Shape {
    fn class(&self) -> Class {
        match self {
            Shape::Point(_) => Class::P,
            Shape::Line(..) => Class::L,
            Shape::Circle(..) => Class::C,
            Shape::Whole(_) => Class::W,
        }
    }
}

fn shapes(entities: &[Entity], ids: &HashMap<&str, usize>, on: &[String]) -> Option<Vec<Shape>> {
    on.iter().map(|s| shape(entities, ids, s)).collect()
}

/// What a reference names: an entity (its index) and the part, if not the whole.
///
/// Two forms. **Explicit**, starting with `=`: the entity's id with `\` and `.` escaped by a
/// backslash, then `.part` for a part (`=e1.a` line e1's start, `=e1\.a` entity `e1.a` whole,
/// `==l.a` the start of line `=l`). It means one entity and part whatever other entities exist.
/// **Short**, anything else (as the contract writes it, `e1`, `e1.a`): an entity's id names it
/// whole, else `id.part` (split at the last dot). Making the constraints safe writes every
/// reference to a part, and to a whole entity whose id the short form could read otherwise, in
/// the explicit form, so what a reference names never changes once read: removing its entity
/// drops it, adding an entity whose id looks like it changes nothing.
fn resolve_ref(ids: &HashMap<&str, usize>, s: &str) -> Option<(usize, Option<String>)> {
    if let Some(rest) = s.strip_prefix('=') {
        let (id, part) = explicit(rest)?;
        return Some((*ids.get(id.as_str())?, part));
    }
    if let Some(&i) = ids.get(s) {
        return Some((i, None));
    }
    let (id, part) = s.rsplit_once('.')?;
    Some((*ids.get(id)?, Some(part.to_string())))
}

/// The explicit form after its `=`: the unescaped id, and the part after the first unescaped
/// dot. `None` for a dangling backslash.
fn explicit(rest: &str) -> Option<(String, Option<String>)> {
    let mut id = String::with_capacity(rest.len());
    let mut chars = rest.char_indices();
    while let Some((i, c)) = chars.next() {
        match c {
            '\\' => id.push(chars.next()?.1),
            '.' => return Some((id, Some(rest.get(i + 1..)?.to_string()))),
            other => id.push(other),
        }
    }
    Some((id, None))
}

/// How a reference to entity `id` (and `part`) is written: the short form for a whole entity
/// whose id has no dot, doesn't start with `=` and has no backslash (it can be read no other
/// way), the explicit form otherwise.
fn write_ref(id: &str, part: Option<&str>) -> String {
    match part {
        None if !id.contains(['.', '\\']) && !id.starts_with('=') => id.to_string(),
        _ => {
            let mut out = String::with_capacity(id.len() + 4);
            out.push('=');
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

/// The geometry reference `s` names ([`resolve_ref`]).
fn shape(entities: &[Entity], ids: &HashMap<&str, usize>, s: &str) -> Option<Shape> {
    match resolve_ref(ids, s)? {
        (i, None) => whole(entities, i),
        (i, Some(part)) => part_shape(entities, i, &part),
    }
}

/// The entity a reference names whole, if it does.
fn whole_id(ids: &HashMap<&str, usize>, s: &str) -> Option<usize> {
    match resolve_ref(ids, s)? {
        (i, None) => Some(i),
        _ => None,
    }
}

fn plain(i: usize, k: usize) -> PtS {
    PtS::Plain((i, k), (i, k + 1))
}

fn whole(entities: &[Entity], i: usize) -> Option<Shape> {
    Some(match &entities.get(i)?.kind {
        Kind::Line { .. } => Shape::Line(plain(i, 0), plain(i, 2)),
        Kind::Circle { .. } | Kind::Arc { .. } => Shape::Circle(plain(i, 0), (i, 2)),
        Kind::Point { .. } => Shape::Point(plain(i, 0)),
        Kind::Strip { .. } | Kind::Hatch { .. } => return None,
        _ => Shape::Whole(i),
    })
}

fn part_shape(entities: &[Entity], i: usize, part: &str) -> Option<Shape> {
    let arc_end = |ang: usize| Shape::Point(PtS::ArcEnd { cx: (i, 0), cy: (i, 1), r: (i, 2), ang: (i, ang) });
    Some(match (&entities.get(i)?.kind, part) {
        (Kind::Line { .. } | Kind::Dim { .. }, "a") => Shape::Point(plain(i, 0)),
        (Kind::Line { .. } | Kind::Dim { .. }, "b") => Shape::Point(plain(i, 2)),
        (Kind::Circle { .. } | Kind::Arc { .. } | Kind::Angle { .. }, "c") => Shape::Point(plain(i, 0)),
        (Kind::Arc { .. }, "a") => arc_end(3),
        (Kind::Arc { .. }, "b") => arc_end(4),
        (Kind::Angle { .. }, "a") => Shape::Point(plain(i, 2)),
        (Kind::Angle { .. }, "b") => Shape::Point(plain(i, 4)),
        (Kind::Point { .. } | Kind::Text { .. } | Kind::Level { .. }, "p") => Shape::Point(plain(i, 0)),
        (Kind::Polyline { pts, closed, .. }, part) => return polyline_part(i, pts.len(), *closed, part),
        _ => return None,
    })
}

/// `3` a vertex, `s3` the segment from vertex 3 to the next.
fn polyline_part(i: usize, n: usize, closed: bool, part: &str) -> Option<Shape> {
    let index = |t: &str| (!t.is_empty() && t.len() <= 6 && t.bytes().all(|b| b.is_ascii_digit())).then(|| t.parse::<usize>().ok()).flatten();
    if let Some(k) = part.strip_prefix('s') {
        let k = index(k)?;
        let segments = if closed && n > 2 { n } else { n.saturating_sub(1) };
        (k < segments).then(|| Shape::Line(plain(i, 2 * k), plain(i, 2 * ((k + 1) % n.max(1)))))
    } else {
        let k = index(part)?;
        (k < n).then(|| Shape::Point(plain(i, 2 * k)))
    }
}

/// Whether `kind` takes geometry of these classes.
fn fits(kind: &ConstraintKind, shapes: &[Shape]) -> bool {
    use Class::{C, L, P};
    let classes: Vec<Class> = shapes.iter().map(Shape::class).collect();
    match kind {
        ConstraintKind::Horizontal | ConstraintKind::Vertical => matches!(classes.as_slice(), [L] | [P, P]),
        ConstraintKind::Parallel | ConstraintKind::Perpendicular => matches!(classes.as_slice(), [L, L]),
        ConstraintKind::Coincident => matches!(classes.as_slice(), [P, P] | [P, L] | [L, P] | [P, C] | [C, P]),
        ConstraintKind::Tangent => matches!(classes.as_slice(), [L, C] | [C, L] | [C, C]),
        ConstraintKind::Equal => matches!(classes.as_slice(), [L, L] | [C, C]),
        ConstraintKind::Fixed => !classes.is_empty(),
        ConstraintKind::Distance { .. } => matches!(classes.as_slice(), [P, P] | [P, L] | [L, P] | [L]),
        ConstraintKind::Radius { .. } => matches!(classes.as_slice(), [C]),
        ConstraintKind::Angle { .. } => matches!(classes.as_slice(), [L] | [L, L]),
    }
}

fn coord(p: &P, j: usize) -> &Num {
    if j == 0 { &p.0 } else { &p.1 }
}

fn coord_mut(p: &mut P, j: usize) -> &mut Num {
    if j == 0 { &mut p.0 } else { &mut p.1 }
}

/// Number `k` of an entity: its points' x and y in order, then a circle's or arc's radius, an
/// arc's start and end angles, a level mark's datum.
fn num(kind: &Kind, k: usize) -> Option<&Num> {
    match kind {
        Kind::Line { a, b } | Kind::Dim { a, b, .. } => [a, b].get(k / 2).map(|p| coord(p, k % 2)),
        Kind::Circle { c, r } => match k {
            0 | 1 => Some(coord(c, k)),
            2 => Some(r),
            _ => None,
        },
        Kind::Arc { c, r, start, end } => match k {
            0 | 1 => Some(coord(c, k)),
            2 => Some(r),
            3 => Some(start),
            4 => Some(end),
            _ => None,
        },
        Kind::Angle { c, a, b, .. } => [c, a, b].get(k / 2).map(|p| coord(p, k % 2)),
        Kind::Polyline { pts, .. } => pts.get(k / 2).map(|p| coord(p, k % 2)),
        Kind::Point { p } | Kind::Text { p, .. } => (k < 2).then(|| coord(p, k)),
        Kind::Level { p, datum, .. } => match k {
            0 | 1 => Some(coord(p, k)),
            2 => Some(datum),
            _ => None,
        },
        Kind::Strip { .. } | Kind::Hatch { .. } => None,
    }
}

fn num_mut(kind: &mut Kind, k: usize) -> Option<&mut Num> {
    match kind {
        Kind::Line { a, b } | Kind::Dim { a, b, .. } => [a, b].into_iter().nth(k / 2).map(|p| coord_mut(p, k % 2)),
        Kind::Circle { c, r } => match k {
            0 | 1 => Some(coord_mut(c, k)),
            2 => Some(r),
            _ => None,
        },
        Kind::Arc { c, r, start, end } => match k {
            0 | 1 => Some(coord_mut(c, k)),
            2 => Some(r),
            3 => Some(start),
            4 => Some(end),
            _ => None,
        },
        Kind::Angle { c, a, b, .. } => [c, a, b].into_iter().nth(k / 2).map(|p| coord_mut(p, k % 2)),
        Kind::Polyline { pts, .. } => pts.get_mut(k / 2).map(|p| coord_mut(p, k % 2)),
        Kind::Point { p } | Kind::Text { p, .. } => (k < 2).then(|| coord_mut(p, k)),
        Kind::Level { p, datum, .. } => match k {
            0 | 1 => Some(coord_mut(p, k)),
            2 => Some(datum),
            _ => None,
        },
        Kind::Strip { .. } | Kind::Hatch { .. } => None,
    }
}

// ---- Dual numbers ----------------------------------------------------------------------------

/// Most unknowns one equation reads: two lines, or two arc end points (centre, radius, angle).
const N: usize = 8;

/// A value and its derivatives by the equation's own unknowns.
#[derive(Clone, Copy)]
struct D {
    v: f64,
    g: [f64; N],
}

impl D {
    fn c(v: f64) -> D {
        D { v, g: [0.0; N] }
    }

    fn var(v: f64, k: usize) -> D {
        let mut d = D::c(v);
        if let Some(g) = d.g.get_mut(k) {
            *g = 1.0;
        }
        d
    }

    /// `f(self)` given `f` and `f'` at `self.v`.
    fn chain(self, v: f64, dv: f64) -> D {
        D { v, g: self.g.map(|g| g * dv) }
    }

    fn sin(self) -> D {
        self.chain(self.v.sin(), self.v.cos())
    }

    fn cos(self) -> D {
        self.chain(self.v.cos(), -self.v.sin())
    }

    fn scale(self, k: f64) -> D {
        self.chain(self.v * k, k)
    }

    /// `atan2(y, x)`; at the origin, zero with no slope.
    fn atan2(y: D, x: D) -> D {
        let r2 = x.v * x.v + y.v * y.v;
        if r2 <= 0.0 || !r2.is_finite() {
            return D::c(0.0);
        }
        let mut g = [0.0; N];
        g.iter_mut().zip(y.g.iter().zip(x.g)).for_each(|(o, (dy, dx))| *o = (x.v * dy - y.v * dx) / r2);
        D { v: y.v.atan2(x.v), g }
    }
}

/// An angle between lines (which have no direction) brought into (−90°, 90°], radians: its
/// slope is 1 everywhere, so a line square to where it should be still turns.
fn fold(a: D) -> D {
    let half = std::f64::consts::FRAC_PI_2;
    if a.v > half {
        a + D::c(-std::f64::consts::PI)
    } else if a.v <= -half {
        a + D::c(std::f64::consts::PI)
    } else {
        a
    }
}

impl Add for D {
    type Output = D;
    fn add(self, o: D) -> D {
        let mut g = self.g;
        g.iter_mut().zip(o.g).for_each(|(a, b)| *a += b);
        D { v: self.v + o.v, g }
    }
}

impl Neg for D {
    type Output = D;
    fn neg(self) -> D {
        self.scale(-1.0)
    }
}

impl Sub for D {
    type Output = D;
    fn sub(self, o: D) -> D {
        self + -o
    }
}

impl Mul for D {
    type Output = D;
    /// The product rule.
    #[allow(clippy::suspicious_arithmetic_impl)]
    fn mul(self, o: D) -> D {
        let mut g = self.g;
        g.iter_mut().zip(o.g).for_each(|(a, b)| *a = *a * o.v + self.v * b);
        D { v: self.v * o.v, g }
    }
}

impl Div for D {
    type Output = D;
    /// The quotient rule. Over zero, zero (no panic, no NaN): the equation of a line of no length
    /// is met in value, and [`Eq::degenerate`] reports it as not met.
    #[allow(clippy::suspicious_arithmetic_impl)]
    fn div(self, o: D) -> D {
        if o.v.abs() < f64::MIN_POSITIVE {
            return D::c(0.0);
        }
        let mut g = self.g;
        g.iter_mut().zip(o.g).for_each(|(a, b)| *a = (*a * o.v - self.v * b) / (o.v * o.v));
        D { v: self.v / o.v, g }
    }
}

/// `√(x² + y²)`; at zero, the derivative of `|x|` from the right (so two points that coincide
/// can still be pulled apart).
fn len(x: D, y: D) -> D {
    let v = x.v.hypot(y.v);
    if v > 0.0 {
        let mut g = [0.0; N];
        g.iter_mut().zip(x.g.iter().zip(y.g)).for_each(|(o, (a, b))| *o = (x.v * a + y.v * b) / v);
        D { v, g }
    } else {
        D { v: 0.0, g: x.g }
    }
}

// ---- Equations ---------------------------------------------------------------------------------

/// A number in an equation: unknown `i`, or a constant.
#[derive(Clone, Copy)]
enum Q {
    V(usize),
    /// `|unknown i|`: a radius, as the drawing draws it (a negative radius is the same circle).
    A(usize),
    C(f64),
}

#[derive(Clone, Copy)]
enum Pt {
    P(Q, Q),
    Arc { cx: Q, cy: Q, r: Q, ang: Q },
}

/// One residual (zero when met), in drawing units.
#[derive(Clone, Copy)]
enum F {
    /// `q.x − p.x`.
    Dx(Pt, Pt),
    /// `q.y − p.y`.
    Dy(Pt, Pt),
    /// `scale · (angle(b − a) − θ)`, the angle folded into (−90°, 90°].
    Dir { a: Pt, b: Pt, cos: f64, sin: f64, scale: f64 },
    /// `scale · (angle(d − c) − angle(b − a) − θ)`, folded likewise.
    Turn { a: Pt, b: Pt, c: Pt, d: Pt, cos: f64, sin: f64, scale: f64 },
    /// `side · (p's signed distance from line ab) − value`.
    PointLine { p: Pt, a: Pt, b: Pt, side: f64, value: Q },
    /// `|p − q| − (k1·r1 + k2·r2)`.
    Dist { p: Pt, q: Pt, k1: f64, r1: Q, k2: f64, r2: Q },
    /// `|b − a| − |d − c|`.
    LenDiff { a: Pt, b: Pt, c: Pt, d: Pt },
    /// `a − b`.
    Diff(Q, Q),
}

struct Eq {
    /// The constraint it comes from (its index).
    con: usize,
    f: F,
    /// The unknowns it reads (at most [`N`]).
    vars: Vec<usize>,
    /// Radii that must stay above the tolerance for it to mean anything (a tangency's).
    radii: Vec<Q>,
}

/// An equation's gradient: its non-zero derivatives by unknown.
struct Row {
    grad: Vec<(usize, f64)>,
}

struct Ctx<'a> {
    x: &'a [f64],
    vars: &'a [usize],
}

impl Ctx<'_> {
    fn q(&self, q: Q) -> D {
        match q {
            Q::C(c) => D::c(c),
            Q::V(i) => {
                let v = self.x.get(i).copied().unwrap_or(0.0);
                self.vars.iter().position(|&j| j == i).map_or(D::c(v), |k| D::var(v, k))
            }
            Q::A(i) => {
                let d = self.q(Q::V(i));
                if d.v < 0.0 { -d } else { d }
            }
        }
    }

    fn pt(&self, p: Pt) -> (D, D) {
        match p {
            Pt::P(x, y) => (self.q(x), self.q(y)),
            Pt::Arc { cx, cy, r, ang } => {
                let (r, a) = (self.q(r), self.q(ang).scale(std::f64::consts::PI / 180.0));
                (self.q(cx) + r * a.cos(), self.q(cy) + r * a.sin())
            }
        }
    }

    fn vec(&self, a: Pt, b: Pt) -> (D, D) {
        let ((ax, ay), (bx, by)) = (self.pt(a), self.pt(b));
        (bx - ax, by - ay)
    }

    fn eval(&self, f: &F) -> D {
        match *f {
            F::Dx(p, q) => self.pt(q).0 - self.pt(p).0,
            F::Dy(p, q) => self.pt(q).1 - self.pt(p).1,
            F::Dir { a, b, cos, sin, scale } => {
                let (ux, uy) = self.vec(a, b);
                fold(D::atan2(uy.scale(cos) - ux.scale(sin), ux.scale(cos) + uy.scale(sin))).scale(scale)
            }
            F::Turn { a, b, c, d, cos, sin, scale } => {
                let ((ux, uy), (vx, vy)) = (self.vec(a, b), self.vec(c, d));
                let (cross, dot) = (ux * vy - uy * vx, ux * vx + uy * vy);
                fold(D::atan2(cross.scale(cos) - dot.scale(sin), dot.scale(cos) + cross.scale(sin))).scale(scale)
            }
            F::PointLine { p, a, b, side, value } => {
                let ((ux, uy), (wx, wy)) = (self.vec(a, b), self.vec(a, p));
                ((ux * wy - uy * wx) / len(ux, uy)).scale(side) - self.q(value)
            }
            F::Dist { p, q, k1, r1, k2, r2 } => {
                let (dx, dy) = self.vec(p, q);
                len(dx, dy) - self.q(r1).scale(k1) - self.q(r2).scale(k2)
            }
            F::LenDiff { a, b, c, d } => {
                let ((ux, uy), (vx, vy)) = (self.vec(a, b), self.vec(c, d));
                len(ux, uy) - len(vx, vy)
            }
            F::Diff(a, b) => self.q(a) - self.q(b),
        }
    }
}

impl Eq {
    /// Met only in a degenerate way that means nothing: a direction of a segment of (next to) no
    /// length, a point on (or at a distance from, or a circle tangent to) such a line, an inner
    /// tangency of two circles on each other.
    fn degenerate(&self, x: &[f64], tol: f64) -> bool {
        let ctx = Ctx { x, vars: &[] };
        let short = |a: Pt, b: Pt| {
            let (dx, dy) = ctx.vec(a, b);
            let l = dx.v.hypot(dy.v);
            l.is_nan() || l <= tol
        };
        match self.f {
            F::Dir { a, b, .. } => short(a, b),
            F::Turn { a, b, c, d, .. } => short(a, b) || short(c, d),
            F::Dist { p, q, k1, k2, .. } if k1 * k2 < 0.0 && short(p, q) => true,
            // A point's distance from a line of no length: no line, no distance.
            F::PointLine { a, b, .. } if short(a, b) => true,
            _ => self.radii.iter().any(|&r| {
                let r = ctx.q(r).v.abs();
                r.is_nan() || r <= tol
            }),
        }
    }

    /// How far from met the equation of value `v` is at `x`, in drawing units: its value, but
    /// for an angle, the angle at the lines' lengths at `x` (the residual weighs it by their
    /// lengths as they were, which the solve may have changed: a line stretched a thousand
    /// times would otherwise pass a thousand times out of level). Not finite: infinite.
    fn error(&self, v: f64, x: &[f64]) -> f64 {
        let ctx = Ctx { x, vars: &[] };
        let length = |a: Pt, b: Pt| {
            let (dx, dy) = ctx.vec(a, b);
            dx.v.hypot(dy.v)
        };
        let e = match self.f {
            F::Dir { a, b, scale, .. } => v.abs() / scale * length(a, b),
            F::Turn { a, b, c, d, scale, .. } => v.abs() / scale * length(a, b).max(length(c, d)),
            _ => v.abs(),
        };
        if e.is_finite() { e } else { f64::INFINITY }
    }

    fn value(&self, x: &[f64]) -> f64 {
        Ctx { x, vars: &[] }.eval(&self.f).v
    }

    fn row(&self, x: &[f64]) -> Row {
        let d = Ctx { x, vars: &self.vars }.eval(&self.f);
        Row { grad: self.vars.iter().zip(d.g).filter(|(_, g)| *g != 0.0 && g.is_finite()).map(|(&i, g)| (i, g)).collect() }
    }
}

fn q_vars(q: Q, out: &mut Vec<usize>) {
    if let Q::V(i) | Q::A(i) = q
        && !out.contains(&i)
    {
        out.push(i);
    }
}

fn pt_vars(p: Pt, out: &mut Vec<usize>) {
    match p {
        Pt::P(x, y) => [x, y].into_iter().for_each(|q| q_vars(q, out)),
        Pt::Arc { cx, cy, r, ang } => [cx, cy, r, ang].into_iter().for_each(|q| q_vars(q, out)),
    }
}

fn f_vars(f: &F) -> Vec<usize> {
    let mut out = Vec::with_capacity(N);
    match *f {
        F::Dx(p, q) | F::Dy(p, q) | F::Dir { a: p, b: q, .. } => [p, q].into_iter().for_each(|p| pt_vars(p, &mut out)),
        F::Turn { a, b, c, d, .. } | F::LenDiff { a, b, c, d } => [a, b, c, d].into_iter().for_each(|p| pt_vars(p, &mut out)),
        F::PointLine { p, a, b, value, .. } => {
            [p, a, b].into_iter().for_each(|p| pt_vars(p, &mut out));
            q_vars(value, &mut out);
        }
        F::Dist { p, q, r1, r2, .. } => {
            [p, q].into_iter().for_each(|p| pt_vars(p, &mut out));
            [r1, r2].into_iter().for_each(|q| q_vars(q, &mut out));
        }
        F::Diff(a, b) => [a, b].into_iter().for_each(|q| q_vars(q, &mut out)),
    }
    out.truncate(N);
    out
}

// ---- The system ------------------------------------------------------------------------------

struct System {
    /// The unknowns' numbers, by unknown.
    slots: Vec<Slot>,
    /// Their values now.
    x0: Vec<f64>,
    eqs: Vec<Eq>,
    /// The largest magnitude of the numbers involved (for the tolerance).
    extent: f64,
    /// By constraint, whether it is in the system (else it couldn't be checked).
    checked: Vec<bool>,
    /// By unknown, whether it is a radius.
    radius: Vec<bool>,
}

struct Builder<'a> {
    entities: &'a [Entity],
    /// Numbers a `fixed` holds: those of the parts it names…
    fixed: HashSet<Slot>,
    /// …and every number of the entities it names whole (an arc's angles too), by entity, so a
    /// huge polyline named many times costs one entry.
    fixed_whole: HashSet<usize>,
    /// The unknowns that are radii.
    radii: HashSet<usize>,
    index: HashMap<Slot, usize>,
    slots: Vec<Slot>,
    x0: Vec<f64>,
    extent: f64,
}

impl Builder<'_> {
    fn value(&self, s: Slot) -> Option<&Num> {
        self.entities.get(s.0).and_then(|e| num(&e.kind, s.1))
    }

    /// A number: an unknown, unless an expression drives it or a `fixed` holds it.
    fn q(&mut self, s: Slot) -> Q {
        let (v, expr) = self.value(s).map_or((0.0, true), |n| (n.value, n.expr.is_some()));
        let v = if v.is_finite() { v } else { 0.0 };
        self.extent = self.extent.max(v.abs());
        if expr || self.fixed_whole.contains(&s.0) || self.fixed.contains(&s) {
            return Q::C(v);
        }
        if let Some(&i) = self.index.get(&s) {
            return Q::V(i);
        }
        self.index.insert(s, self.slots.len());
        self.slots.push(s);
        self.x0.push(v);
        Q::V(self.slots.len() - 1)
    }

    /// A radius as drawn: its magnitude (an expression's too).
    fn radius(&mut self, s: Slot) -> Q {
        match self.q(s) {
            Q::V(i) => {
                self.radii.insert(i);
                Q::A(i)
            }
            Q::C(v) => Q::C(v.abs()),
            other => other,
        }
    }

    fn pt(&mut self, p: PtS) -> Pt {
        match p {
            PtS::Plain(x, y) => Pt::P(self.q(x), self.q(y)),
            PtS::ArcEnd { cx, cy, r, ang } => Pt::Arc { cx: self.q(cx), cy: self.q(cy), r: self.radius(r), ang: self.q(ang) },
        }
    }

    /// A point's place now.
    fn at(&self, p: Pt) -> (f64, f64) {
        let (x, y) = Ctx { x: &self.x0, vars: &[] }.pt(p);
        (x.v, y.v)
    }

    /// A line's length now, else 1 (so an angle's error stays in drawing units).
    fn length(&self, a: Pt, b: Pt) -> f64 {
        let ((ax, ay), (bx, by)) = (self.at(a), self.at(b));
        let l = (bx - ax).hypot(by - ay);
        if l.is_finite() && l > 0.0 { l } else { 1.0 }
    }

    /// Which side of line ab point p is on now: 1 or −1 (on it: 1).
    fn side(&self, p: Pt, a: Pt, b: Pt) -> f64 {
        let ((px, py), (ax, ay), (bx, by)) = (self.at(p), self.at(a), self.at(b));
        if (bx - ax) * (py - ay) - (by - ay) * (px - ax) < 0.0 { -1.0 } else { 1.0 }
    }

    /// A part a `fixed` names: its numbers held (an arc's end point is pinned instead, see
    /// [`Builder::pins`]).
    fn mark_fixed(&mut self, s: &Shape) {
        let pt = |p: &PtS, out: &mut Vec<Slot>| {
            if let PtS::Plain(x, y) = p {
                out.extend([*x, *y]);
            }
        };
        let mut out = Vec::new();
        match s {
            Shape::Point(p) => pt(p, &mut out),
            Shape::Line(a, b) => [a, b].into_iter().for_each(|p| pt(p, &mut out)),
            Shape::Circle(c, r) => {
                pt(c, &mut out);
                out.push(*r);
            }
            Shape::Whole(i) => {
                self.fixed_whole.insert(*i);
            }
        }
        self.fixed.extend(out);
    }

    fn line(&mut self, s: &Shape) -> (Pt, Pt) {
        match *s {
            Shape::Line(a, b) => (self.pt(a), self.pt(b)),
            _ => (Pt::P(Q::C(0.0), Q::C(0.0)), Pt::P(Q::C(0.0), Q::C(0.0))),
        }
    }

    fn point(&mut self, s: &Shape) -> Pt {
        match *s {
            Shape::Point(p) => self.pt(p),
            _ => Pt::P(Q::C(0.0), Q::C(0.0)),
        }
    }

    fn circle(&mut self, s: &Shape) -> (Pt, Q) {
        match *s {
            Shape::Circle(c, r) => (self.pt(c), self.radius(r)),
            _ => (Pt::P(Q::C(0.0), Q::C(0.0)), Q::C(0.0)),
        }
    }

    /// A line's direction, or the segment's between two points.
    fn dir(&mut self, s: &[Shape], deg: f64) -> F {
        let (a, b) = match s {
            [p, q] => (self.point(p), self.point(q)),
            [l, ..] => self.line(l),
            [] => (Pt::P(Q::C(0.0), Q::C(0.0)), Pt::P(Q::C(0.0), Q::C(0.0))),
        };
        let t = deg.to_radians();
        F::Dir { a, b, cos: t.cos(), sin: t.sin(), scale: self.length(a, b) }
    }

    fn turn(&mut self, l1: &Shape, l2: &Shape, deg: f64) -> F {
        let ((a, b), (c, d)) = (self.line(l1), self.line(l2));
        let t = deg.to_radians();
        F::Turn { a, b, c, d, cos: t.cos(), sin: t.sin(), scale: (self.length(a, b) + self.length(c, d)) / 2.0 }
    }

    fn point_line(&mut self, p: &Shape, l: &Shape, value: Option<f64>) -> F {
        let (p, (a, b)) = (self.point(p), self.line(l));
        let side = if value.is_some() { self.side(p, a, b) } else { 1.0 };
        F::PointLine { p, a, b, side, value: Q::C(value.unwrap_or(0.0)) }
    }

    fn tangent_line(&mut self, l: &Shape, c: &Shape) -> F {
        let ((a, b), (c, r)) = (self.line(l), self.circle(c));
        F::PointLine { p: c, a, b, side: self.side(c, a, b), value: r }
    }

    /// Two circles touching: outside for now; [`System::build`] picks outside or inside once
    /// the tolerance is known ([`tangent_branch`]).
    fn tangent_circles(&mut self, c1: &Shape, c2: &Shape) -> F {
        let ((p, r1), (q, r2)) = (self.circle(c1), self.circle(c2));
        F::Dist { p, q, k1: 1.0, r1, k2: 1.0, r2 }
    }

    /// The residuals of one constraint (its geometry checked by [`fits`]).
    fn equations(&mut self, kind: &ConstraintKind, s: &[Shape]) -> Vec<F> {
        use Class::{C, L, P};
        let classes: Vec<Class> = s.iter().map(Shape::class).collect();
        let value = kind.value().map_or(0.0, |v| v.value);
        let first = |k: usize| s.get(k).copied().unwrap_or(Shape::Whole(usize::MAX));
        let (s0, s1) = (first(0), first(1));
        match (kind, classes.as_slice()) {
            (ConstraintKind::Horizontal, [L] | [P, P]) => vec![self.dir(s, 0.0)],
            (ConstraintKind::Vertical, [L] | [P, P]) => vec![self.dir(s, 90.0)],
            (ConstraintKind::Parallel, [L, L]) => vec![self.turn(&s0, &s1, 0.0)],
            (ConstraintKind::Perpendicular, [L, L]) => vec![self.turn(&s0, &s1, 90.0)],
            (ConstraintKind::Angle { .. }, [L]) => vec![self.dir(s, value)],
            (ConstraintKind::Angle { .. }, [L, L]) => vec![self.turn(&s0, &s1, value)],
            (ConstraintKind::Coincident, [P, P]) => {
                let (p, q) = (self.point(&s0), self.point(&s1));
                vec![F::Dx(p, q), F::Dy(p, q)]
            }
            (ConstraintKind::Coincident, [P, L]) => vec![self.point_line(&s0, &s1, None)],
            (ConstraintKind::Coincident, [L, P]) => vec![self.point_line(&s1, &s0, None)],
            (ConstraintKind::Coincident, [P, C] | [C, P]) => {
                let (p, c) = if classes.first() == Some(&P) { (s0, s1) } else { (s1, s0) };
                let (p, (c, r)) = (self.point(&p), self.circle(&c));
                vec![F::Dist { p, q: c, k1: 1.0, r1: r, k2: 0.0, r2: Q::C(0.0) }]
            }
            (ConstraintKind::Tangent, [L, C]) => vec![self.tangent_line(&s0, &s1)],
            (ConstraintKind::Tangent, [C, L]) => vec![self.tangent_line(&s1, &s0)],
            (ConstraintKind::Tangent, [C, C]) => vec![self.tangent_circles(&s0, &s1)],
            (ConstraintKind::Equal, [L, L]) => {
                let ((a, b), (c, d)) = (self.line(&s0), self.line(&s1));
                vec![F::LenDiff { a, b, c, d }]
            }
            (ConstraintKind::Equal, [C, C]) => vec![F::Diff(self.circle(&s0).1, self.circle(&s1).1)],
            (ConstraintKind::Distance { .. }, [P, P]) => {
                let (p, q) = (self.point(&s0), self.point(&s1));
                vec![F::Dist { p, q, k1: 1.0, r1: Q::C(value.abs()), k2: 0.0, r2: Q::C(0.0) }]
            }
            (ConstraintKind::Distance { .. }, [P, L]) => vec![self.point_line(&s0, &s1, Some(value.abs()))],
            (ConstraintKind::Distance { .. }, [L, P]) => vec![self.point_line(&s1, &s0, Some(value.abs()))],
            (ConstraintKind::Distance { .. }, [L]) => {
                let (a, b) = self.line(&s0);
                vec![F::Dist { p: a, q: b, k1: 1.0, r1: Q::C(value.abs()), k2: 0.0, r2: Q::C(0.0) }]
            }
            (ConstraintKind::Radius { .. }, [C]) => vec![F::Diff(self.circle(&s0).1, Q::C(value.abs()))],
            (ConstraintKind::Fixed, _) => self.pins(s),
            _ => Vec::new(),
        }
    }

    /// A fixed arc end point can't be held by holding numbers (it is worked out from the
    /// centre, radius and angle): it is pinned where it is now.
    fn pins(&mut self, s: &[Shape]) -> Vec<F> {
        let mut out = Vec::new();
        for sh in s {
            if let Shape::Point(p @ PtS::ArcEnd { .. }) = sh {
                let p = self.pt(*p);
                let (x, y) = self.at(p);
                let here = Pt::P(Q::C(x), Q::C(y));
                out.extend([F::Dx(here, p), F::Dy(here, p)]);
            }
        }
        out
    }
}

impl System {
    fn build(entities: &[Entity], constraints: &[Constraint]) -> System {
        let ids = entity_ids(entities);
        // Within the limits, on geometry the drawing has, in a combination the kind takes.
        let found: Vec<(usize, &Constraint, Vec<Shape>)> = constraints
            .iter()
            .enumerate()
            .take(MAX_CONSTRAINTS)
            .filter(|(_, c)| c.on.len() <= MAX_REFS)
            .filter_map(|(i, c)| shapes(entities, &ids, &c.on).filter(|s| fits(&c.kind, s)).map(|s| (i, c, s)))
            .collect();
        let mut checked = vec![false; constraints.len()];
        for (i, ..) in &found {
            if let Some(c) = checked.get_mut(*i) {
                *c = true;
            }
        }
        let mut b = Builder {
            entities,
            fixed: HashSet::new(),
            fixed_whole: HashSet::new(),
            radii: HashSet::new(),
            index: HashMap::new(),
            slots: Vec::new(),
            x0: Vec::new(),
            extent: 0.0,
        };
        for (_, c, s) in &found {
            if c.kind == ConstraintKind::Fixed {
                for (name, sh) in c.on.iter().zip(s) {
                    // An entity named whole is held whole, whatever its shape says.
                    match whole_id(&ids, name) {
                        Some(i) => {
                            b.fixed_whole.insert(i);
                        }
                        None => b.mark_fixed(sh),
                    }
                }
            }
        }
        let mut eqs = Vec::new();
        for (con, c, s) in &found {
            if let Some(v) = c.kind.value() {
                b.extent = b.extent.max(v.value.abs());
            }
            for f in b.equations(&c.kind, s) {
                let radii = match (&c.kind, f) {
                    (ConstraintKind::Tangent, F::PointLine { value, .. }) => vec![value],
                    (ConstraintKind::Tangent, F::Dist { r1, r2, .. }) => vec![r1, r2],
                    _ => Vec::new(),
                };
                eqs.push(Eq { con: *con, vars: f_vars(&f), f, radii });
            }
        }
        let radius: Vec<bool> = (0..b.slots.len()).map(|i| b.radii.contains(&i)).collect();
        let mut sys = System { slots: b.slots, x0: b.x0, eqs, extent: b.extent, checked, radius };
        // Two circles' tangency: inside or outside, decided with the tolerance that will judge it.
        let tol = sys.tolerance();
        for eq in &mut sys.eqs {
            if let (Some(ConstraintKind::Tangent), F::Dist { p, q, r1, r2, .. }) = (constraints.get(eq.con).map(|c| &c.kind), eq.f) {
                let ctx = Ctx { x: &sys.x0, vars: &[] };
                let (dx, dy) = ctx.vec(p, q);
                let (k1, k2) = tangent_branch(dx.v.hypot(dy.v), ctx.q(r1).v, ctx.q(r2).v, tol);
                eq.f = F::Dist { p, q, k1, r1, k2, r2 };
            }
        }
        sys
    }

    /// The report on the geometry `x` (iterations left at 0); with `stopped`, where a failed
    /// solve stopped, the constraints not met there are unsatisfied too.
    fn report(&self, constraints: &[Constraint], x: &[f64], tol: f64, stopped: Option<&[f64]>) -> SolveReport {
        let n = constraints.len();
        let mut bad = self.unmet(x, tol, n);
        if let Some(at) = stopped {
            bad.iter_mut().zip(self.unmet(at, tol, n)).for_each(|(b, s)| *b |= s);
        }
        let rows: Vec<Row> = self.eqs.iter().map(|e| e.row(x)).collect();
        let dependent = dependent_rows(&rows, self.slots.len(), &self.eqs);
        let mut all_dependent: Vec<Option<bool>> = vec![None; n];
        for (eq, dep) in self.eqs.iter().zip(&dependent) {
            if let Some(a) = all_dependent.get_mut(eq.con) {
                *a = Some(a.unwrap_or(true) && *dep);
            }
        }
        // A constraint not met is reported as such, never also as implied by the others.
        let implied = self.implied(n, tol);
        let redundant: Vec<bool> = implied.iter().zip(&bad).map(|(i, b)| *i && !b).collect();
        let dependent: Vec<bool> =
            all_dependent.iter().zip(redundant.iter().zip(&bad)).map(|(a, (r, b))| a.unwrap_or(false) && !r && !b).collect();
        let ids = |flags: &[bool]| constraints.iter().zip(flags).filter(|(_, f)| **f).map(|(c, _)| c.id.clone()).collect::<Vec<_>>();
        let unchecked: Vec<bool> = (0..n).map(|i| !self.checked.get(i).copied().unwrap_or(false)).collect();
        SolveReport {
            converged: !bad.contains(&true) && !unchecked.contains(&true),
            unsatisfied: ids(&bad),
            redundant: ids(&redundant),
            dependent: ids(&dependent),
            iterations: 0,
            unchecked: ids(&unchecked),
        }
    }

    /// For each of the `n` constraints, whether the ones before it imply it ([`Implied`]): each
    /// of its equations reads no unknown, or is a relation the earlier ones' relations give.
    fn implied(&self, n: usize, tol: f64) -> Vec<bool> {
        let mut out = vec![false; n];
        let mut alg = Implied::default();
        let mut k = 0;
        while let Some(con) = self.eqs.get(k).map(|e| e.con) {
            let end = self.eqs.iter().skip(k).position(|e| e.con != con).map_or(self.eqs.len(), |m| k + m);
            let eqs = self.eqs.get(k..end).unwrap_or_default();
            let rels: Vec<Option<Vec<Rel>>> = eqs.iter().map(|e| relations(&e.f)).collect();
            let shown = eqs.iter().zip(&rels).all(|(e, r)| e.vars.is_empty() || r.as_ref().is_some_and(|r| r.iter().all(|r| alg.holds(r, tol))));
            if shown && let Some(o) = out.get_mut(con) {
                *o = true;
            }
            rels.iter().flatten().flatten().for_each(|r| alg.add(r));
            k = end;
        }
        out
    }

    /// For each of the `n` constraints, whether some equation of it isn't met at `x` (or is met
    /// only in a degenerate way).
    fn unmet(&self, x: &[f64], tol: f64, n: usize) -> Vec<bool> {
        let mut bad = vec![false; n];
        for eq in &self.eqs {
            let v = eq.value(x);
            if (eq.error(v, x) > tol || !v.is_finite() || eq.degenerate(x, tol))
                && let Some(b) = bad.get_mut(eq.con)
            {
                *b = true;
            }
        }
        bad
    }

    fn tolerance(&self) -> f64 {
        let extent = if self.extent.is_finite() { self.extent } else { MAX_COORD };
        TOLERANCE * (extent / 1e6).max(1.0)
    }

    /// A step moves points along straight lines: a line turned far in one step would grow (a
    /// quarter turn, by 40 %). The step is shortened so no direction turns more than
    /// [`MAX_TURN`] (as the linear model predicts it); a large turn takes several steps.
    fn limit_turn(&self, rows: &[Row], dx: &mut [f64]) {
        let mut most = 0.0f64;
        for (eq, row) in self.eqs.iter().zip(rows) {
            let scale = match eq.f {
                F::Dir { scale, .. } | F::Turn { scale, .. } => scale,
                _ => continue,
            };
            let change: f64 = row.grad.iter().map(|&(i, g)| g * dx.get(i).copied().unwrap_or(0.0)).sum();
            most = most.max(change.abs() / scale);
        }
        if most > MAX_TURN && most.is_finite() {
            let k = MAX_TURN / most;
            dx.iter_mut().for_each(|v| *v *= k);
        }
    }

    fn residuals(&self, x: &[f64]) -> Vec<f64> {
        self.eqs.iter().map(|e| e.value(x)).collect()
    }

    /// Levenberg-Marquardt with least-norm steps, from the drawing as it is. When that meets
    /// the equations only in a degenerate way (a tangency by a radius shrunk to nothing: the
    /// least movement may well be there), it tries again from the start with radii a hundred
    /// times dearer to change than positions, so centres move instead; both tries share the
    /// iteration and work limits.
    fn solve(&self) -> Outcome {
        let mut work = 0usize;
        let first = self.attempt(1.0, MAX_ITERATIONS, &mut work);
        let n = self.checked.len();
        let degenerate = first.converged && self.unmet(&first.x, first.tol, n).contains(&true);
        if !degenerate || !self.radius.contains(&true) {
            return first;
        }
        let second = self.attempt(0.01, MAX_ITERATIONS.saturating_sub(first.iterations), &mut work);
        let iterations = first.iterations + second.iterations;
        if second.converged && !self.unmet(&second.x, second.tol, n).contains(&true) {
            Outcome { iterations, ..second }
        } else {
            Outcome { iterations, ..first }
        }
    }

    /// One try, at most `max_iterations` steps; radii count `radius_scale` times as far as
    /// positions in the step's norm (1: plain least norm).
    fn attempt(&self, radius_scale: f64, max_iterations: usize, work: &mut usize) -> Outcome {
        let tol = self.tolerance();
        let n = self.slots.len();
        // The step is least-norm in y = x / d: an unknown with a small d moves little.
        let d: Vec<f64> = (0..n).map(|i| if self.radius.get(i).copied().unwrap_or(false) { radius_scale } else { 1.0 }).collect();
        let mut x = self.x0.clone();
        let mut r = self.residuals(&x);
        let mut cost = sum_sq(&r);
        let mut mu = 1e-9;
        let mut rows: Option<Vec<Row>> = None;
        let mut iterations = 0;
        // Met on the coordinates as they are (an angle's error at the lines' lengths now).
        let met = |x: &[f64], r: &[f64]| self.eqs.iter().zip(r).all(|(e, v)| e.error(*v, x) <= tol);
        while !met(&x, &r) && iterations < max_iterations && *work < WORK && cost.is_finite() {
            iterations += 1;
            let jac = rows.get_or_insert_with(|| self.eqs.iter().map(|e| e.row(&x)).collect());
            let scaled: Vec<Row> =
                jac.iter().map(|row| Row { grad: row.grad.iter().map(|&(i, g)| (i, g * d.get(i).copied().unwrap_or(1.0))).collect() }).collect();
            let scale = column_scale(&scaled, n);
            let rhs: Vec<f64> = r.iter().map(|v| -v).collect();
            let dy = direct(&scaled, &rhs, n, mu * scale, work).unwrap_or_else(|| cgls(&scaled, &rhs, n, mu * scale, work));
            let mut dx: Vec<f64> = dy.iter().zip(&d).map(|(a, b)| a * b).collect();
            self.limit_turn(jac, &mut dx);
            let trial: Vec<f64> = x.iter().zip(&dx).map(|(a, d)| (a + d).clamp(-MAX_COORD, MAX_COORD)).collect();
            let tr = self.residuals(&trial);
            let tc = sum_sq(&tr);
            if tc.is_finite() && tc < cost {
                x = trial;
                r = tr;
                cost = tc;
                rows = None;
                mu = (mu / 3.0).max(1e-15);
            } else {
                mu *= 8.0;
                if mu > 1e12 {
                    break;
                }
            }
        }
        Outcome { converged: met(&x, &r), x, iterations, tol }
    }
}

/// How two circles with centres `d` apart and radii `a`, `b` (magnitudes) are to touch:
/// `(k1, k2)` of `|p − q| − (k1·a + k2·b)`. Outside or inside, whichever they are nearer now;
/// circles whose centres are within the tolerance of each other can only touch outside (inside,
/// they would lie on each other).
fn tangent_branch(d: f64, a: f64, b: f64, tol: f64) -> (f64, f64) {
    let concentric = d.is_nan() || d <= tol;
    if concentric || (d - (a + b)).abs() <= (d - (a - b).abs()).abs() {
        (1.0, 1.0)
    } else {
        let s = if a >= b { 1.0 } else { -1.0 };
        (s, -s)
    }
}

struct Outcome {
    converged: bool,
    x: Vec<f64>,
    iterations: usize,
    tol: f64,
}

fn sum_sq(r: &[f64]) -> f64 {
    r.iter().map(|v| v * v).sum()
}

/// The largest squared column norm of the Jacobian: the damping's unit.
fn column_scale(rows: &[Row], n: usize) -> f64 {
    let mut col = vec![0.0; n];
    for row in rows {
        for &(i, g) in &row.grad {
            if let Some(c) = col.get_mut(i) {
                *c += g * g;
            }
        }
    }
    col.iter().copied().fold(0.0, f64::max).max(1e-30)
}

/// `dx = Jᵀ·(J·Jᵀ + λI)⁻¹·b`, the least-norm damped step, by a sparse Cholesky factorization
/// of `J·Jᵀ + λI` (rows ordered by reverse Cuthill-McKee, factored within their envelope: a chain
/// of constraints factors in linear time). `None` when it would cost more than the work left or
/// the matrix isn't positive (then conjugate gradients take over).
fn direct(rows: &[Row], b: &[f64], n: usize, lambda: f64, work: &mut usize) -> Option<Vec<f64>> {
    let a = normal_matrix(rows, n, lambda, work)?;
    let perm = rcm(&a);
    let mut inv = vec![0usize; perm.len()];
    for (new, &old) in perm.iter().enumerate() {
        *inv.get_mut(old)? = new;
    }
    let mut env = Envelope::new(&a, &perm, &inv, work)?;
    env.factor()?;
    let bp: Vec<f64> = perm.iter().map(|&old| b.get(old).copied().unwrap_or(0.0)).collect();
    let yp = env.solve(bp)?;
    let mut dx = vec![0.0; n];
    for (old, r) in rows.iter().enumerate() {
        let y = yp.get(*inv.get(old)?).copied()?;
        for &(i, g) in &r.grad {
            *dx.get_mut(i)? += g * y;
        }
    }
    dx.iter().all(|v| v.is_finite()).then_some(dx)
}

/// `J·Jᵀ + λI` by row: its non-zero entries `(column, value)`, the diagonal among them.
fn normal_matrix(rows: &[Row], n: usize, lambda: f64, work: &mut usize) -> Option<Vec<Vec<(usize, f64)>>> {
    let mut by_var: Vec<Vec<(usize, f64)>> = vec![Vec::new(); n];
    for (i, r) in rows.iter().enumerate() {
        for &(v, g) in &r.grad {
            by_var.get_mut(v)?.push((i, g));
        }
    }
    let pairs = by_var.iter().fold(0usize, |acc, l| acc.saturating_add(l.len().saturating_mul(l.len())));
    if work.saturating_add(pairs) > WORK {
        return None;
    }
    *work = work.saturating_add(pairs);
    let m = rows.len();
    let mut acc = vec![0.0; m];
    let mut touched: Vec<usize> = Vec::new();
    let mut seen = vec![false; m];
    let mut out = Vec::with_capacity(m);
    for (i, r) in rows.iter().enumerate() {
        for &(v, gi) in &r.grad {
            for &(j, gj) in by_var.get(v)? {
                *acc.get_mut(j)? += gi * gj;
                if !std::mem::replace(seen.get_mut(j)?, true) {
                    touched.push(j);
                }
            }
        }
        if !std::mem::replace(seen.get_mut(i)?, true) {
            touched.push(i);
        }
        *acc.get_mut(i)? += lambda;
        touched.sort_unstable();
        let mut row = Vec::with_capacity(touched.len());
        for &j in &touched {
            row.push((j, std::mem::take(acc.get_mut(j)?)));
            *seen.get_mut(j)? = false;
        }
        touched.clear();
        out.push(row);
    }
    Some(out)
}

/// Reverse Cuthill-McKee: each group of connected rows breadth first from a row of least
/// degree, neighbours by increasing degree, the whole order reversed. Keeps non-zeros near the
/// diagonal.
fn rcm(a: &[Vec<(usize, f64)>]) -> Vec<usize> {
    let m = a.len();
    let degree = |i: usize| a.get(i).map_or(0, Vec::len);
    let mut by_degree: Vec<usize> = (0..m).collect();
    by_degree.sort_by_key(|&i| (degree(i), i));
    let mut placed = vec![false; m];
    let mut order = Vec::with_capacity(m);
    for &start in &by_degree {
        if placed.get(start).copied().unwrap_or(true) {
            continue;
        }
        if let Some(p) = placed.get_mut(start) {
            *p = true;
        }
        let mut head = order.len();
        order.push(start);
        while let Some(&i) = order.get(head) {
            head += 1;
            let mut next: Vec<usize> =
                a.get(i).map_or(&[][..], |r| &r[..]).iter().map(|&(j, _)| j).filter(|&j| !placed.get(j).copied().unwrap_or(true)).collect();
            next.sort_by_key(|&j| (degree(j), j));
            for j in next {
                if let Some(p) = placed.get_mut(j) {
                    *p = true;
                }
                order.push(j);
            }
        }
    }
    order.reverse();
    order
}

/// A symmetric matrix kept within its envelope: row `p` from column `first[p]` to the diagonal.
struct Envelope {
    first: Vec<usize>,
    rows: Vec<Vec<f64>>,
}

impl Envelope {
    /// `a` reordered (`perm`: new → old, `inv`: old → new); `None` if factoring it would cost
    /// more than the work left.
    fn new(a: &[Vec<(usize, f64)>], perm: &[usize], inv: &[usize], work: &mut usize) -> Option<Envelope> {
        let mut first = Vec::with_capacity(perm.len());
        let mut cost = 0usize;
        for (p, &old) in perm.iter().enumerate() {
            let mut f = p;
            for &(j, _) in a.get(old)? {
                f = f.min(*inv.get(j)?);
            }
            let w = p - f + 1;
            cost = cost.saturating_add(w.saturating_mul(w));
            first.push(f);
        }
        if work.saturating_add(cost) > WORK {
            return None;
        }
        *work = work.saturating_add(cost);
        let mut rows: Vec<Vec<f64>> = first.iter().enumerate().map(|(p, &f)| vec![0.0; p - f + 1]).collect();
        for (p, &old) in perm.iter().enumerate() {
            let f = *first.get(p)?;
            for &(j, v) in a.get(old)? {
                let q = *inv.get(j)?;
                if q <= p {
                    *rows.get_mut(p)?.get_mut(q - f)? = v;
                }
            }
        }
        Some(Envelope { first, rows })
    }

    /// In place: `L` with `L·Lᵀ` the matrix. `None` if it isn't positive definite.
    fn factor(&mut self) -> Option<()> {
        for p in 0..self.rows.len() {
            let fp = *self.first.get(p)?;
            let (done, rest) = self.rows.split_at_mut(p);
            let row = rest.first_mut()?;
            for q in fp..=p {
                let fq = if q == p { fp } else { *self.first.get(q)? };
                let lo = fp.max(fq);
                let mut s = *row.get(q - fp)?;
                if q < p {
                    let other = done.get(q)?;
                    for k in lo..q {
                        s -= row.get(k - fp)? * other.get(k - fq)?;
                    }
                    let diag = *other.get(q - fq)?;
                    *row.get_mut(q - fp)? = s / diag;
                } else {
                    for k in lo..p {
                        let v = row.get(k - fp)?;
                        s -= v * v;
                    }
                    if !(s > 0.0 && s.is_finite()) {
                        return None;
                    }
                    *row.get_mut(p - fp)? = s.sqrt();
                }
            }
        }
        Some(())
    }

    /// Solves `L·Lᵀ·y = b` with the factor.
    fn solve(&self, mut z: Vec<f64>) -> Option<Vec<f64>> {
        for (p, row) in self.rows.iter().enumerate() {
            let fp = *self.first.get(p)?;
            let mut s = *z.get(p)?;
            for k in fp..p {
                s -= row.get(k - fp)? * z.get(k)?;
            }
            *z.get_mut(p)? = s / row.get(p - fp)?;
        }
        for (p, row) in self.rows.iter().enumerate().rev() {
            let fp = *self.first.get(p)?;
            let y = *z.get(p)? / row.get(p - fp)?;
            *z.get_mut(p)? = y;
            for k in fp..p {
                *z.get_mut(k)? -= row.get(k - fp)? * y;
            }
        }
        Some(z)
    }
}

/// `argmin ‖J·dx − b‖² + λ‖dx‖²` by conjugate gradients on the normal equations, from zero:
/// with λ small, the least-norm least-squares step.
fn cgls(rows: &[Row], b: &[f64], n: usize, lambda: f64, work: &mut usize) -> Vec<f64> {
    let nnz: usize = rows.iter().map(|r| r.grad.len()).sum();
    let apply = |p: &[f64]| -> Vec<f64> { rows.iter().map(|r| r.grad.iter().map(|&(i, g)| g * p.get(i).copied().unwrap_or(0.0)).sum()).collect() };
    let apply_t = |s: &[f64]| -> Vec<f64> {
        let mut out = vec![0.0; n];
        for (r, sv) in rows.iter().zip(s) {
            for &(i, g) in &r.grad {
                if let Some(o) = out.get_mut(i) {
                    *o += g * sv;
                }
            }
        }
        out
    };
    let dot = |a: &[f64], b: &[f64]| -> f64 { a.iter().zip(b).map(|(x, y)| x * y).sum() };
    let mut x = vec![0.0; n];
    let mut res = b.to_vec();
    let mut s = apply_t(&res);
    let mut p = s.clone();
    let mut gamma = dot(&s, &s);
    let gamma0 = gamma;
    let cap = (2 * n + 10).min(1000);
    for _ in 0..cap {
        if gamma <= gamma0 * 1e-26 || gamma == 0.0 || *work >= WORK {
            break;
        }
        *work = work.saturating_add(2 * nnz + 4 * n + 1);
        let q = apply(&p);
        let delta = dot(&q, &q) + lambda * dot(&p, &p);
        if delta <= 0.0 || !delta.is_finite() {
            break;
        }
        let alpha = gamma / delta;
        x.iter_mut().zip(&p).for_each(|(xi, pi)| *xi += alpha * pi);
        res.iter_mut().zip(&q).for_each(|(ri, qi)| *ri -= alpha * qi);
        s = apply_t(&res);
        s.iter_mut().zip(&x).for_each(|(si, xi)| *si -= lambda * xi);
        let next = dot(&s, &s);
        let beta = next / gamma;
        p.iter_mut().zip(&s).for_each(|(pi, si)| *pi = si + beta * *pi);
        gamma = next;
    }
    x
}

// ---- What the constraints imply ---------------------------------------------------------------

/// A number of an equation, as a key: an unknown, its magnitude, a constant (by its bits).
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
enum QKey {
    V(usize),
    A(usize),
    C(u64),
}

/// A point of an equation, as a key.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
enum PKey {
    P(QKey, QKey),
    Arc(QKey, QKey, QKey, QKey),
}

fn q_key(q: Q) -> QKey {
    match q {
        Q::V(i) => QKey::V(i),
        Q::A(i) => QKey::A(i),
        // 0 and −0 are one number.
        Q::C(c) => QKey::C(if c == 0.0 { 0 } else { c.to_bits() }),
    }
}

fn p_key(p: Pt) -> PKey {
    match p {
        Pt::P(x, y) => PKey::P(q_key(x), q_key(y)),
        Pt::Arc { cx, cy, r, ang } => PKey::Arc(q_key(cx), q_key(cy), q_key(r), q_key(ang)),
    }
}

/// A segment, whichever way round it is named.
fn seg_key(a: Pt, b: Pt) -> (PKey, PKey) {
    let (a, b) = (p_key(a), p_key(b));
    if a <= b { (a, b) } else { (b, a) }
}

fn constant_q(q: Q) -> bool {
    matches!(q, Q::C(_))
}

fn constant_pt(p: Pt) -> bool {
    match p {
        Pt::P(x, y) => constant_q(x) && constant_q(y),
        Pt::Arc { cx, cy, r, ang } => [cx, cy, r, ang].into_iter().all(constant_q),
    }
}

/// A quantity the algebra relates: a number, a segment's length, a segment's direction (an
/// angle up to a half turn, as lines have no direction).
#[derive(Clone, Copy)]
enum Term {
    Num(Q),
    Len(Pt, Pt),
    Dir(Pt, Pt),
}

/// `u − v = c` (a direction's up to a half turn).
#[derive(Clone, Copy)]
struct Rel {
    u: Term,
    v: Option<Term>,
    c: f64,
}

/// The relations an equation's zero means, exactly (none: it means something the algebra
/// can't relate, such as a point on a line or on a circle).
fn relations(f: &F) -> Option<Vec<Rel>> {
    let num = |q| Some(Term::Num(q));
    Some(match *f {
        F::Dx(Pt::P(px, _), Pt::P(qx, _)) => vec![Rel { u: Term::Num(qx), v: num(px), c: 0.0 }],
        F::Dy(Pt::P(_, py), Pt::P(_, qy)) => vec![Rel { u: Term::Num(qy), v: num(py), c: 0.0 }],
        F::Diff(a, b) => vec![Rel { u: Term::Num(a), v: num(b), c: 0.0 }],
        F::Dir { a, b, cos, sin, .. } => vec![Rel { u: Term::Dir(a, b), v: None, c: sin.atan2(cos) }],
        F::Turn { a, b, c, d, cos, sin, .. } => vec![Rel { u: Term::Dir(c, d), v: Some(Term::Dir(a, b)), c: sin.atan2(cos) }],
        F::LenDiff { a, b, c, d } => vec![Rel { u: Term::Len(a, b), v: Some(Term::Len(c, d)), c: 0.0 }],
        F::Dist { p, q, k1, r1: Q::C(r1), k2, r2: Q::C(r2) } => vec![Rel { u: Term::Len(p, q), v: None, c: k1 * r1 + k2 * r2 }],
        _ => return None,
    })
}

/// One family of quantities related by differences (`period`: equal up to it), as a
/// union-find whose node 0 is the ground (the value 0): each node's value is its parent's plus
/// its offset.
struct Family<K> {
    index: HashMap<K, usize>,
    parent: Vec<usize>,
    off: Vec<f64>,
    period: Option<f64>,
}

impl<K: std::hash::Hash + std::cmp::Eq> Family<K> {
    fn new(period: Option<f64>) -> Self {
        Family { index: HashMap::new(), parent: vec![0], off: vec![0.0], period }
    }

    fn node(&mut self, k: K) -> usize {
        let next = self.parent.len();
        let i = *self.index.entry(k).or_insert(next);
        if i == next {
            self.parent.push(i);
            self.off.push(0.0);
        }
        i
    }

    /// The root of `i` and `i`'s value less the root's (paths shortened on the way).
    fn find(&mut self, i: usize) -> (usize, f64) {
        let mut path = Vec::new();
        let mut at = i;
        while let Some(&up) = self.parent.get(at) {
            if up == at || path.len() > self.parent.len() {
                break;
            }
            path.push(at);
            at = up;
        }
        let root = at;
        // From the node next to the root down, each made a child of the root.
        let mut acc = 0.0;
        for &node in path.iter().rev() {
            acc += self.off.get(node).copied().unwrap_or(0.0);
            if let (Some(p), Some(o)) = (self.parent.get_mut(node), self.off.get_mut(node)) {
                *p = root;
                *o = acc;
            }
        }
        (root, self.off.get(i).copied().filter(|_| i != root).unwrap_or(0.0))
    }

    /// `d` brought to the nearest of its equals (by the period), so a match is near zero.
    fn wrap(&self, d: f64) -> f64 {
        match self.period {
            Some(p) => d - p * (d / p).round(),
            None => d,
        }
    }

    /// Whether `value(u) − value(v) = c` follows from what was added (within `tol`).
    fn holds(&mut self, (u, cu): (usize, f64), (v, cv): (usize, f64), c: f64, tol: f64) -> bool {
        let ((ru, ou), (rv, ov)) = (self.find(u), self.find(v));
        let d = self.wrap((ou + cu) - (ov + cv) - c);
        ru == rv && d.is_finite() && d.abs() <= tol
    }

    /// Adds `value(u) − value(v) = c` (if they are already related, nothing: never a
    /// contradiction).
    fn add(&mut self, (u, cu): (usize, f64), (v, cv): (usize, f64), c: f64) {
        let ((ru, ou), (rv, ov)) = (self.find(u), self.find(v));
        let k = c - cu + cv;
        if ru == rv || !k.is_finite() {
            return;
        }
        // value(ru) = value(u) − ou = value(v) + k − ou = value(rv) + ov + k − ou. The ground
        // stays a root.
        if ru == 0 {
            if let (Some(p), Some(o)) = (self.parent.get_mut(rv), self.off.get_mut(rv)) {
                *p = ru;
                *o = ou - ov - k;
            }
        } else if let (Some(p), Some(o)) = (self.parent.get_mut(ru), self.off.get_mut(ru)) {
            *p = rv;
            *o = ov + k - ou;
        }
    }
}

/// What the constraints so far imply: numbers, lengths and directions related by differences.
/// A relation is only ever derived from the ones given (sums along the way), so what it shows
/// holds wherever the geometry goes.
struct Implied {
    nums: Family<QKey>,
    lens: Family<(PKey, PKey)>,
    dirs: Family<(PKey, PKey)>,
}

impl Default for Implied {
    fn default() -> Self {
        Implied { nums: Family::new(None), lens: Family::new(None), dirs: Family::new(Some(std::f64::consts::PI)) }
    }
}

impl Implied {
    /// The family of `t`, its node and a constant added to the node's value. A constant number
    /// is the ground plus it; so is a segment between constant points (its length, its
    /// direction, if it has one).
    fn term(&mut self, t: Term) -> (usize, (usize, f64)) {
        let ctx = Ctx { x: &[], vars: &[] };
        match t {
            Term::Num(Q::C(c)) => (0, (0, c)),
            Term::Num(q) => (0, (self.nums.node(q_key(q)), 0.0)),
            Term::Len(a, b) | Term::Dir(a, b) => {
                let family = if matches!(t, Term::Len(..)) { 1 } else { 2 };
                if constant_pt(a) && constant_pt(b) {
                    let (dx, dy) = ctx.vec(a, b);
                    let (l, ang) = (dx.v.hypot(dy.v), dy.v.atan2(dx.v));
                    if family == 1 && l.is_finite() {
                        return (1, (0, l));
                    }
                    if family == 2 && l > 0.0 && ang.is_finite() {
                        return (2, (0, ang));
                    }
                }
                let key = seg_key(a, b);
                (family, (if family == 1 { self.lens.node(key) } else { self.dirs.node(key) }, 0.0))
            }
        }
    }

    /// Both sides of `r` in one family, else none.
    fn sides(&mut self, r: &Rel) -> Option<(usize, (usize, f64), (usize, f64))> {
        let (fu, u) = self.term(r.u);
        let (fv, v) = match r.v {
            Some(t) => self.term(t),
            None => (fu, (0, 0.0)),
        };
        (fu == fv).then_some((fu, u, v))
    }

    fn holds(&mut self, r: &Rel, tol: f64) -> bool {
        let Some((f, u, v)) = self.sides(r) else { return false };
        match f {
            0 => self.nums.holds(u, v, r.c, tol),
            1 => self.lens.holds(u, v, r.c, tol),
            // Within a billionth of a radian: the same direction, whatever the length.
            _ => self.dirs.holds(u, v, r.c, 1e-9),
        }
    }

    fn add(&mut self, r: &Rel) {
        let Some((f, u, v)) = self.sides(r) else { return };
        match f {
            0 => self.nums.add(u, v, r.c),
            1 => self.lens.add(u, v, r.c),
            _ => self.dirs.add(u, v, r.c),
        }
    }
}

/// For each equation, whether its gradient lies in the span of the gradients of the equations
/// before it (in its group of equations sharing unknowns): an equation the earlier ones imply.
/// A group too large to check is taken as independent.
fn dependent_rows(rows: &[Row], n: usize, eqs: &[Eq]) -> Vec<bool> {
    let mut parent: Vec<usize> = (0..n).collect();
    fn find(p: &mut [usize], mut i: usize) -> usize {
        while let Some(&up) = p.get(i) {
            if up == i {
                break;
            }
            let grand = p.get(up).copied().unwrap_or(up);
            if let Some(slot) = p.get_mut(i) {
                *slot = grand;
            }
            i = up;
        }
        i
    }
    for e in eqs {
        let mut it = e.vars.iter();
        if let Some(&first) = it.next() {
            for &v in it {
                let (a, b) = (find(&mut parent, first), find(&mut parent, v));
                if let Some(slot) = parent.get_mut(a) {
                    *slot = b;
                }
            }
        }
    }
    let mut groups: HashMap<usize, Vec<usize>> = HashMap::new();
    let mut out = vec![false; rows.len()];
    for (k, (row, e)) in rows.iter().zip(eqs).enumerate() {
        match e.vars.first() {
            Some(&v) if !row.grad.is_empty() => groups.entry(find(&mut parent, v)).or_default().push(k),
            // Reads no unknown: implied by whatever holds its numbers.
            _ => {
                if let Some(o) = out.get_mut(k) {
                    *o = true;
                }
            }
        }
    }
    for members in groups.values() {
        rank_group(rows, members, &mut out);
    }
    out
}

/// Modified Gram-Schmidt (twice) over one group's gradients, in order.
fn rank_group(rows: &[Row], members: &[usize], out: &mut [bool]) {
    let mut local: HashMap<usize, usize> = HashMap::new();
    for &k in members {
        for &(i, _) in rows.get(k).map_or(&[][..], |r| &r.grad[..]) {
            let next = local.len();
            local.entry(i).or_insert(next);
        }
    }
    let m = local.len();
    if members.len().saturating_mul(members.len()).saturating_mul(m) > RANK_WORK {
        return;
    }
    let mut basis: Vec<Vec<f64>> = Vec::new();
    for &k in members {
        let mut v = vec![0.0; m];
        for &(i, g) in rows.get(k).map_or(&[][..], |r| &r.grad[..]) {
            if let Some(slot) = local.get(&i).and_then(|&j| v.get_mut(j)) {
                *slot += g;
            }
        }
        let norm0 = v.iter().map(|x| x * x).sum::<f64>().sqrt();
        for _ in 0..2 {
            for b in &basis {
                let d: f64 = v.iter().zip(b).map(|(x, y)| x * y).sum();
                v.iter_mut().zip(b).for_each(|(x, y)| *x -= d * y);
            }
        }
        let norm = v.iter().map(|x| x * x).sum::<f64>().sqrt();
        if norm <= 1e-7 * norm0 || norm0 == 0.0 || !norm.is_finite() {
            if let Some(o) = out.get_mut(k) {
                *o = true;
            }
        } else {
            v.iter_mut().for_each(|x| *x /= norm);
            basis.push(v);
        }
    }
}
