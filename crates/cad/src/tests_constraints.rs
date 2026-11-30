//! Geometric constraints and driving dimensions: the model, its JSON and the solver.

use strix_calc::{Options, Worksheet};

use crate::*;

fn sheet(statements: &[&str]) -> Worksheet {
    let mut ws = Worksheet::new(Options::default());
    for s in statements {
        ws.eval_statement(s);
    }
    ws
}

fn d(json: &str) -> Drawing {
    Drawing::from_json(json).unwrap()
}

/// A line's ends.
fn ends(d: &Drawing, id: &str) -> (Pt, Pt) {
    match &d.entities.iter().find(|e| e.id == id).unwrap().kind {
        Kind::Line { a, b } => (a.pt(), b.pt()),
        other => panic!("{other:?}"),
    }
}

fn length(d: &Drawing, id: &str) -> f64 {
    let (a, b) = ends(d, id);
    b.minus(a).len()
}

fn near(a: f64, b: f64, tol: f64) -> bool {
    (a - b).abs() <= tol
}

/// The constraints a failed resolve says can't be met with the new values…
fn with_new(errors: &[(String, String)]) -> Vec<&str> {
    errors.iter().filter(|(_, m)| m.contains("new values")).map(|(id, _)| id.as_str()).collect()
}

/// …and those not met in the geometry it keeps.
fn in_kept(errors: &[(String, String)]) -> Vec<&str> {
    errors.iter().filter(|(_, m)| m.contains("geometry kept")).map(|(id, _)| id.as_str()).collect()
}

/// Criterion 1: a nearly level line made level moves as little as it can.
#[test]
fn a_horizontal_line_levels_with_the_least_movement() {
    let mut dr = d(r#"{"entities": [{"id": "e1", "type": "line", "a": [0, 0], "b": [100, 2]}],
        "constraints": [{"id": "c1", "type": "horizontal", "on": ["e1"]}]}"#);
    let before = length(&dr, "e1");
    let report = dr.solve_constraints();
    assert!(report.converged, "{report:?}");
    assert!(report.unsatisfied.is_empty() && report.redundant.is_empty(), "{report:?}");
    assert!(report.iterations >= 1 && report.iterations < 20, "{report:?}");
    let (a, b) = ends(&dr, "e1");
    assert!(near(a.y, b.y, TOLERANCE), "{a:?} {b:?}");
    // Turned about its middle: both ends move by about 1, the length stays within a hair.
    assert!(near(a.y, 1.0, 0.05) && near(b.y, 1.0, 0.05), "{a:?} {b:?}");
    assert!(near(length(&dr, "e1"), before, 0.05), "{} vs {before}", length(&dr, "e1"));
    // Solving again changes nothing.
    let saved = dr.to_json();
    let again = dr.solve_constraints();
    assert!(again.converged && again.iterations == 0, "{again:?}");
    assert_eq!(dr.to_json(), saved);
}

fn rectangle() -> Drawing {
    // A rough rectangle, a mm drawing; its sides driven by L and b.
    d(r#"{"unit": "mm", "entities": [
        {"id": "e1", "type": "line", "a": [0, 0], "b": [4000, 30]},
        {"id": "e2", "type": "line", "a": [4010, 20], "b": [3990, 1800]},
        {"id": "e3", "type": "line", "a": [4000, 1810], "b": [-20, 1790]},
        {"id": "e4", "type": "line", "a": [10, 1800], "b": [5, -10]}
    ], "constraints": [
        {"id": "c1", "type": "coincident", "on": ["e1.b", "e2.a"]},
        {"id": "c2", "type": "coincident", "on": ["e2.b", "e3.a"]},
        {"id": "c3", "type": "coincident", "on": ["e3.b", "e4.a"]},
        {"id": "c4", "type": "coincident", "on": ["e4.b", "e1.a"]},
        {"id": "c5", "type": "horizontal", "on": ["e1"]},
        {"id": "c6", "type": "horizontal", "on": ["e3"]},
        {"id": "c7", "type": "vertical", "on": ["e2"]},
        {"id": "c8", "type": "vertical", "on": ["e4"]},
        {"id": "c9", "type": "distance", "on": ["e1.a", "e1.b"], "value": "L"},
        {"id": "c10", "type": "distance", "on": ["e2"], "value": "b"}
    ]}"#)
}

fn assert_rectangle(dr: &Drawing, w: f64, h: f64) {
    for (id, size) in [("e1", w), ("e2", h), ("e3", w), ("e4", h)] {
        assert!(near(length(dr, id), size, 1e-5), "{id}: {} not {size}", length(dr, id));
    }
    let (a1, b1) = ends(dr, "e1");
    let (a2, b2) = ends(dr, "e2");
    let (a3, b3) = ends(dr, "e3");
    let (a4, b4) = ends(dr, "e4");
    for (p, q) in [(b1, a2), (b2, a3), (b3, a4), (b4, a1)] {
        assert!(p.minus(q).len() < 1e-5, "{p:?} {q:?}");
    }
    assert!(near(a1.y, b1.y, 1e-5) && near(a3.y, b3.y, 1e-5) && near(a2.x, b2.x, 1e-5) && near(a4.x, b4.x, 1e-5));
}

/// Criterion 2: a rectangle follows its parameters, and follows them again when they change.
#[test]
fn a_rectangle_follows_its_parameters() {
    let mut dr = rectangle();
    let errors = dr.resolve(&sheet(&["L = 4.5 m", "b = 2 m"]));
    assert!(errors.is_empty(), "{errors:?}");
    assert_rectangle(&dr, 4500.0, 2000.0);
    let report = dr.solve_constraints();
    assert!(report.converged && report.iterations == 0 && report.redundant.is_empty(), "{report:?}");
    // L changes: resolved again, the rectangle grows.
    let errors = dr.resolve(&sheet(&["L = 6 m", "b = 2 m"]));
    assert!(errors.is_empty(), "{errors:?}");
    assert_rectangle(&dr, 6000.0, 2000.0);
    // The values are expressions in the JSON, evaluated in the drawing's unit; parts are written
    // in the explicit form (`=e1.a`), whole entities with plain ids as they are.
    let json = dr.to_json();
    assert!(json.contains(r#"{"id":"c9","type":"distance","on":["=e1.a","=e1.b"],"value":"L"}"#), "{json}");
    assert!(json.contains(r#"{"id":"c10","type":"distance","on":["e2"],"value":"b"}"#), "{json}");
    match &dr.constraints[8].kind {
        ConstraintKind::Distance { value } => assert!(near(value.value, 6000.0, 1e-9), "{value:?}"),
        other => panic!("{other:?}"),
    }
}

/// Criterion 3: constraints in conflict leave the drawing as it was and say which they are.
#[test]
fn conflicting_constraints_leave_the_drawing_untouched() {
    let json = r#"{"entities": [{"id": "e1", "type": "line", "a": [0, 0], "b": [100, 10]}],
        "constraints": [{"id": "c1", "type": "horizontal", "on": ["e1"]}, {"id": "c2", "type": "vertical", "on": ["e1"]}]}"#;
    let mut dr = d(json);
    let before = dr.clone();
    let report = dr.solve_constraints();
    assert!(!report.converged, "{report:?}");
    assert_eq!(report.unsatisfied, ["c1", "c2"]);
    assert!(report.iterations <= MAX_ITERATIONS);
    assert_eq!(dr, before);
    // Resolving reports them with the expressions' errors: not met with the new values, nor in
    // the geometry kept.
    let errors = dr.resolve(&sheet(&[]));
    assert_eq!(errors.len(), 4, "{errors:?}");
    assert_eq!(with_new(&errors), ["c1", "c2"], "{errors:?}");
    assert_eq!(in_kept(&errors), ["c1", "c2"], "{errors:?}");
    assert_eq!(dr, before);
    // A length held with an angle that can't both be: the same.
    let mut dr = d(r#"{"entities": [{"id": "e1", "type": "line", "a": [0, 0], "b": [100, 0]}],
        "constraints": [{"id": "c1", "type": "fixed", "on": ["e1.a"]}, {"id": "c2", "type": "distance", "on": ["e1"], "value": 50},
        {"id": "c3", "type": "coincident", "on": ["e1.b", "e1.a"]}]}"#);
    let before = dr.clone();
    let report = dr.solve_constraints();
    assert!(!report.converged && report.unsatisfied.contains(&"c2".to_string()), "{report:?}");
    assert_eq!(dr, before);
}

/// Criterion 4: a constraint naming geometry the drawing doesn't have is dropped on reading;
/// removing an entity drops the constraints that name it.
#[test]
fn constraints_on_missing_geometry_are_dropped() {
    let mut dr = d(r#"{"entities": [
        {"id": "e1", "type": "line", "a": [0, 0], "b": [10, 1]},
        {"id": "e2", "type": "circle", "c": [-5, 3], "r": 5},
        {"id": "e3", "type": "line", "a": [0, 5], "b": [10, 7]}
    ], "constraints": [
        {"id": "c1", "type": "horizontal", "on": ["e9"]},
        {"id": "c2", "type": "horizontal", "on": ["e1.z"]},
        {"id": "c3", "type": "radius", "on": ["e1"], "value": 4},
        {"id": "c4", "type": "radius", "on": ["e2"]},
        {"id": "c5", "type": "frobnicate", "on": ["e1"]},
        {"id": "c6", "type": "parallel", "on": ["e1"]},
        {"id": "c7", "type": "horizontal", "on": ["e2.c", "e1.a"]},
        {"id": "c8", "type": "parallel", "on": ["e1", "e3"]},
        {"id": 5, "type": "fixed", "on": ["e1"]},
        "junk",
        {"id": "c9", "type": "tangent", "on": ["e3", "e2"]}
    ]}"#);
    let ids: Vec<&str> = dr.constraints.iter().map(|c| c.id.as_str()).collect();
    assert_eq!(ids, ["c7", "c8", "c9"]);
    // Removing e3 drops c8 and c9 (those naming it), when the drawing is next made safe, saved
    // or solved.
    let e3 = dr.entities.iter().position(|e| e.id == "e3").unwrap();
    dr.remove(&[e3]);
    let report = dr.solve_constraints();
    assert!(report.converged, "{report:?}");
    assert_eq!(dr.constraints.iter().map(|c| c.id.as_str()).collect::<Vec<_>>(), ["c7"]);
    let json = dr.to_json();
    assert!(!json.contains("e3"), "{json}");
    // Removing everything: no constraints left, none written.
    dr.remove(&[0, 1]);
    assert!(!dr.to_json().contains("constraints"));
    // Not a list: none.
    assert!(d(r#"{"constraints": {"a": 1}}"#).constraints.is_empty());
    assert!(d(r#"{"constraints": 7}"#).constraints.is_empty());
}

/// Criterion 5: the JSON is canonical with constraints, and without them as it was.
#[test]
fn the_json_stays_canonical() {
    let plain = r#"{"unit":"mm","scale":50.0,"layers":[{"name":"0","color":[0,0,0],"width":0.35,"dash":"solid","visible":true}],"entities":[{"id":"e1","type":"line","a":[0.0,0.0],"b":["L",0.0]}],"padding":2.0}"#;
    assert_eq!(d(plain).to_json(), plain);
    let mut dr = rectangle();
    dr.resolve(&sheet(&["L = 4.5 m", "b = 2 m"]));
    let once = dr.to_json();
    let mut back = d(&once);
    assert_eq!(back.to_json(), once);
    // Read back, expressions are evaluated again when the drawing is resolved.
    back.resolve(&sheet(&["L = 4.5 m", "b = 2 m"]));
    assert_eq!(back.constraints, dr.constraints);
    assert_eq!(back.to_json(), once);
    // Keys in their order, value only where there is one; ids given where missing or taken.
    let dr = d(r#"{"entities": [{"id": "e1", "type": "line", "a": [0, 0], "b": [10, 0]}],
        "constraints": [{"on": ["e1"], "type": "horizontal", "value": 3}, {"id": "c1", "value": 12.5, "on": ["e1"], "type": "distance"},
        {"id": "c1", "type": "angle", "on": ["e1"], "value": "α"}]}"#);
    let json = dr.to_json();
    assert!(
        json.ends_with(
            r#""constraints":[{"id":"c2","type":"horizontal","on":["e1"]},{"id":"c1","type":"distance","on":["e1"],"value":12.5},{"id":"c3","type":"angle","on":["e1"],"value":"α"}]}"#
        ),
        "{json}"
    );
    assert_eq!(d(&json).to_json(), json);
}

/// The other kinds each do what they say.
#[test]
fn each_kind_holds_its_geometry() {
    let mut dr = d(r#"{"entities": [
        {"id": "e1", "type": "line", "a": [0, 0], "b": [100, 0]},
        {"id": "e2", "type": "line", "a": [0, 10], "b": [90, 25]},
        {"id": "e3", "type": "line", "a": [50, -10], "b": [60, 40]},
        {"id": "e4", "type": "circle", "c": [50, 60], "r": 12},
        {"id": "e5", "type": "circle", "c": [100, 60], "r": 20},
        {"id": "e6", "type": "point", "p": [30, 3]},
        {"id": "e7", "type": "line", "a": [0, -30], "b": [40, -20]}
    ], "constraints": [
        {"id": "c1", "type": "fixed", "on": ["e1"]},
        {"id": "c2", "type": "parallel", "on": ["e1", "e2"]},
        {"id": "c3", "type": "perpendicular", "on": ["e1", "e3"]},
        {"id": "c4", "type": "tangent", "on": ["e2", "e4"]},
        {"id": "c5", "type": "tangent", "on": ["e4", "e5"]},
        {"id": "c6", "type": "equal", "on": ["e4", "e5"]},
        {"id": "c7", "type": "radius", "on": ["e4"], "value": 15},
        {"id": "c8", "type": "coincident", "on": ["e6", "e1"]},
        {"id": "c9", "type": "angle", "on": ["e1", "e7"], "value": 30},
        {"id": "c10", "type": "distance", "on": ["e2.a", "e1"], "value": 12}
    ]}"#);
    let report = dr.solve_constraints();
    assert!(report.converged, "{report:?}");
    // e1 never moved.
    assert_eq!(ends(&dr, "e1"), (Pt::new(0.0, 0.0), Pt::new(100.0, 0.0)));
    let (a2, b2) = ends(&dr, "e2");
    assert!(near(a2.y, b2.y, 1e-6) && near(a2.y, 12.0, 1e-6), "{a2:?} {b2:?}");
    let (a3, b3) = ends(&dr, "e3");
    assert!(near(a3.x, b3.x, 1e-6), "{a3:?} {b3:?}");
    let circle = |id: &str| match &dr.entities.iter().find(|e| e.id == id).unwrap().kind {
        Kind::Circle { c, r } => (c.pt(), r.value),
        other => panic!("{other:?}"),
    };
    let ((c4, r4), (c5, r5)) = (circle("e4"), circle("e5"));
    assert!(near(r4, 15.0, 1e-6) && near(r5, 15.0, 1e-6));
    assert!(near(c4.y - 12.0, 15.0, 1e-6), "tangent to e2 (y = 12): {c4:?}");
    assert!(near(c4.minus(c5).len(), 30.0, 1e-6), "touching outside: {c4:?} {c5:?}");
    match &dr.entities[5].kind {
        Kind::Point { p } => assert!(near(p.1.value, 0.0, 1e-6), "{p:?}"),
        other => panic!("{other:?}"),
    }
    let (a7, b7) = ends(&dr, "e7");
    let turn = (b7.y - a7.y).atan2(b7.x - a7.x).to_degrees();
    assert!(near(turn.rem_euclid(180.0), 30.0, 1e-6), "{turn}");
}

/// Coordinates that are expressions are driven by the calculations: the solver moves the rest.
#[test]
fn expression_coordinates_never_move() {
    let mut dr = d(r#"{"entities": [{"id": "e1", "type": "line", "a": [0, 0], "b": ["L", 5]}],
        "constraints": [{"id": "c1", "type": "horizontal", "on": ["e1"]}]}"#);
    assert!(dr.resolve(&sheet(&["L = 2 m"])).is_empty());
    let (a, b) = ends(&dr, "e1");
    assert_eq!(b.x, 2000.0);
    assert!(near(a.y, b.y, 1e-6) && a.x.abs() < 1.0, "{a:?} {b:?}");
    let Kind::Line { b, .. } = &dr.entities[0].kind else { panic!() };
    assert_eq!(b.0.expr.as_deref(), Some("L"));
    // Every coordinate an expression: nothing can move, so a level line is implied (redundant)
    // and a sloping one can't be made level.
    let mut dr = d(
        r#"{"entities": [{"id": "e1", "type": "line", "a": ["L - L", "h"], "b": ["L", "h"]}, {"id": "e2", "type": "line", "a": ["L - L", "h - h"], "b": ["L", "h"]}],
        "constraints": [{"id": "c1", "type": "horizontal", "on": ["e1"]}, {"id": "c2", "type": "horizontal", "on": ["e2"]}]}"#,
    );
    let before = dr.clone();
    let errors = dr.resolve(&sheet(&["L = 2 m", "h = 1 m"]));
    assert_eq!(with_new(&errors), ["c2"], "{errors:?}");
    // The geometry kept is the one before resolving (never evaluated: both lines of no length).
    assert_eq!(in_kept(&errors), ["c1", "c2"], "{errors:?}");
    assert_eq!(dr, before, "not met: the geometry it had");
    // The level one alone: met, and implied by its expressions.
    dr.constraints.pop();
    assert!(dr.resolve(&sheet(&["L = 2 m", "h = 1 m"])).is_empty());
    let report = dr.solve_constraints();
    assert!(report.converged && report.redundant == ["c1"], "{report:?}");
}

/// A constraint the others imply is reported redundant; the drawing still solves.
#[test]
fn a_redundant_constraint_is_reported() {
    let mut dr = d(r#"{"entities": [
        {"id": "e1", "type": "line", "a": [0, 0], "b": [100, 3]},
        {"id": "e2", "type": "line", "a": [0, 50], "b": [100, 48]}
    ], "constraints": [
        {"id": "c1", "type": "horizontal", "on": ["e1"]},
        {"id": "c2", "type": "horizontal", "on": ["e2"]},
        {"id": "c3", "type": "parallel", "on": ["e1", "e2"]}
    ]}"#);
    let report = dr.solve_constraints();
    assert!(report.converged, "{report:?}");
    assert_eq!(report.redundant, ["c3"]);
}

/// Polyline vertices and segments, arc ends and centres, text and dimension points.
#[test]
fn parts_of_polylines_arcs_and_annotations() {
    let mut dr = d(r#"{"entities": [
        {"id": "e1", "type": "polyline", "closed": true, "pts": [[0, 0], [50, 2], [48, 30], [-1, 29]]},
        {"id": "e2", "type": "arc", "c": [0, 0], "r": 10, "start": 0, "end": 90},
        {"id": "e3", "type": "line", "a": [12, 1], "b": [30, 5]},
        {"id": "e4", "type": "text", "p": [5, 5], "value": "x"},
        {"id": "e5", "type": "dim", "a": [1, 1], "b": [40, 3]}
    ], "constraints": [
        {"id": "c1", "type": "fixed", "on": ["e1.0"]},
        {"id": "c2", "type": "horizontal", "on": ["e1.s0"]},
        {"id": "c3", "type": "vertical", "on": ["e1.s1"]},
        {"id": "c4", "type": "horizontal", "on": ["e1.s2"]},
        {"id": "c5", "type": "vertical", "on": ["e1.s3"]},
        {"id": "c6", "type": "coincident", "on": ["e2.a", "e3.a"]},
        {"id": "c7", "type": "fixed", "on": ["e2.c"]},
        {"id": "c8", "type": "coincident", "on": ["e4.p", "e1.2"]},
        {"id": "c9", "type": "coincident", "on": ["e5.a", "e1.0"]},
        {"id": "c10", "type": "coincident", "on": ["e5.b", "e1.1"]}
    ]}"#);
    let report = dr.solve_constraints();
    assert!(report.converged, "{report:?}");
    let Kind::Polyline { pts, .. } = &dr.entities[0].kind else { panic!() };
    let p: Vec<Pt> = pts.iter().map(P::pt).collect();
    assert_eq!(p[0], Pt::new(0.0, 0.0));
    assert!(near(p[0].y, p[1].y, 1e-6) && near(p[1].x, p[2].x, 1e-6) && near(p[2].y, p[3].y, 1e-6) && near(p[3].x, p[0].x, 1e-6), "{p:?}");
    let Kind::Arc { c, r, start, .. } = &dr.entities[1].kind else { panic!() };
    assert_eq!(c.pt(), Pt::new(0.0, 0.0));
    let start_pt = Pt::new(r.value * start.value.to_radians().cos(), r.value * start.value.to_radians().sin());
    assert!(start_pt.minus(ends(&dr, "e3").0).len() < 1e-6, "{start_pt:?}");
    let Kind::Text { p: tp, .. } = &dr.entities[3].kind else { panic!() };
    assert!(tp.pt().minus(p[2]).len() < 1e-6);
    // A fixed arc end stays where it is.
    let mut dr = d(r#"{"entities": [{"id": "e1", "type": "arc", "c": [0, 0], "r": 10, "start": 0, "end": 90}],
        "constraints": [{"id": "c1", "type": "fixed", "on": ["e1.b"]}, {"id": "c2", "type": "radius", "on": ["e1"], "value": 20}]}"#);
    assert!(dr.solve_constraints().converged);
    let Kind::Arc { c, r, end, .. } = &dr.entities[0].kind else { panic!() };
    let end_pt = Pt::new(c.0.value + r.value * end.value.to_radians().cos(), c.1.value + r.value * end.value.to_radians().sin());
    assert!(near(r.value, 20.0, 1e-6) && end_pt.minus(Pt::new(0.0, 10.0)).len() < 1e-6, "{end_pt:?}");
    // A segment past the polyline's end, a vertex out of range: dropped.
    let dr = d(r#"{"entities": [{"id": "e1", "type": "polyline", "pts": [[0, 0], [5, 1]]}],
        "constraints": [{"type": "horizontal", "on": ["e1.s1"]}, {"type": "fixed", "on": ["e1.2"]}, {"type": "fixed", "on": ["e1.+1"]}, {"type": "horizontal", "on": ["e1.s0"]}]}"#);
    assert_eq!(dr.constraints.len(), 1);
}

/// Changing the drawing's unit converts literal distances with the geometry.
#[test]
fn literal_distances_follow_the_unit() {
    let mut dr = d(r#"{"unit": "m", "entities": [{"id": "e1", "type": "line", "a": [0, 0], "b": [2, 0]}],
        "constraints": [{"id": "c1", "type": "distance", "on": ["e1"], "value": 2}, {"id": "c2", "type": "distance", "on": ["e1.a", "e1.b"], "value": "L"}]}"#);
    dr.to_mm();
    assert!(matches!(&dr.constraints[0].kind, ConstraintKind::Distance { value } if value.value == 2000.0));
    assert!(dr.resolve(&sheet(&["L = 2 m"])).is_empty());
    assert!(near(length(&dr, "e1"), 2000.0, 1e-6));
}

/// Criterion 6: junk constraints and values never panic, and the solver ends within its limits.
#[test]
fn junk_constraints_never_panic() {
    struct R(u64);
    impl R {
        fn n(&mut self) -> u64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            self.0
        }
        fn u(&mut self, k: usize) -> usize {
            (self.n() % k.max(1) as u64) as usize
        }
        fn f(&mut self) -> String {
            match self.u(9) {
                0 => "0".into(),
                1 => "1e15".into(),
                2 => "-1e-12".into(),
                3 => r#""L""#.into(),
                4 => r#""b/0""#.into(),
                5 => r#""""#.into(),
                _ => format!("{}", self.u(20000) as f64 / 100.0 - 50.0),
            }
        }
    }
    let kinds =
        ["horizontal", "vertical", "parallel", "perpendicular", "coincident", "tangent", "equal", "fixed", "distance", "radius", "angle", "x"];
    let parts = ["", ".a", ".b", ".c", ".p", ".0", ".1", ".s0", ".s1", ".s9", ".", ".é"];
    let ws = sheet(&["L = 4.5 m", "b = 2 m"]);
    let seeds: u64 = std::env::var("CAD_FUZZ").ok().and_then(|v| v.parse().ok()).unwrap_or(60);
    for seed in 1..=seeds {
        let mut r = R(seed.wrapping_mul(0x9E3779B97F4A7C15) | 1);
        let n = 1 + r.u(8);
        let mut es = Vec::new();
        // The references each entity offers, by class: point, line, circle.
        let mut pool: [Vec<String>; 3] = Default::default();
        for i in 1..=n {
            let p = |r: &mut R| format!("[{}, {}]", r.f(), r.f());
            let kind = r.u(6);
            let e = match kind {
                0 => format!(r#"{{"id":"e{i}","type":"line","a":{},"b":{}}}"#, p(&mut r), p(&mut r)),
                1 => format!(r#"{{"id":"e{i}","type":"circle","c":{},"r":{}}}"#, p(&mut r), r.f()),
                2 => format!(r#"{{"id":"e{i}","type":"arc","c":{},"r":{},"start":{},"end":{}}}"#, p(&mut r), r.f(), r.f(), r.f()),
                3 => format!(r#"{{"id":"e{i}","type":"polyline","closed":{},"pts":[{},{},{}]}}"#, r.u(2) == 0, p(&mut r), p(&mut r), p(&mut r)),
                4 => format!(r#"{{"id":"e{i}","type":"point","p":{}}}"#, p(&mut r)),
                _ => format!(r#"{{"id":"e{i}","type":"text","p":{},"value":"t"}}"#, p(&mut r)),
            };
            let (points, lines, circles): (&[&str], &[&str], &[&str]) = match kind {
                0 => (&[".a", ".b"], &[""], &[]),
                1 => (&[".c"], &[], &[""]),
                2 => (&[".a", ".b", ".c"], &[], &[""]),
                3 => (&[".0", ".1", ".2"], &[".s0", ".s1"], &[]),
                4 => (&["", ".p"], &[], &[]),
                _ => (&[".p"], &[], &[]),
            };
            for (k, parts) in [points, lines, circles].into_iter().enumerate() {
                pool[k].extend(parts.iter().map(|part| format!("e{i}{part}")));
            }
            es.push(e);
        }
        let mut cs = Vec::new();
        for _ in 0..1 + r.u(16) {
            let kind = kinds[r.u(kinds.len())];
            let on: Vec<String> = if r.u(4) == 0 {
                (0..1 + r.u(3)).map(|_| format!("e{}{}", 1 + r.u(n + 1), parts[r.u(parts.len())])).collect()
            } else {
                // Classes the kind takes (0 point, 1 line, 2 circle), each from the pool.
                let sigs: &[&[usize]] = match kind {
                    "horizontal" | "vertical" => &[&[1], &[0, 0]],
                    "parallel" | "perpendicular" => &[&[1, 1]],
                    "coincident" => &[&[0, 0], &[0, 1], &[2, 0]],
                    "tangent" => &[&[1, 2], &[2, 2]],
                    "equal" => &[&[1, 1], &[2, 2]],
                    "distance" => &[&[0, 0], &[1, 0], &[1]],
                    "radius" => &[&[2]],
                    "angle" => &[&[1], &[1, 1]],
                    _ => &[&[0], &[1, 2, 0]],
                };
                let sig = sigs[r.u(sigs.len())];
                sig.iter().filter(|&&k| !pool[k].is_empty()).map(|&k| pool[k][r.u(pool[k].len())].clone()).collect()
            };
            let on: Vec<String> = on.iter().map(|o| format!(r#""{o}""#)).collect();
            let value = if r.u(8) == 0 { String::new() } else { format!(r#","value":{}"#, r.f()) };
            cs.push(format!(r#"{{"type":"{kind}","on":[{}]{value}}}"#, on.join(",")));
        }
        let json = format!(r#"{{"entities":[{}],"constraints":[{}]}}"#, es.join(","), cs.join(","));
        let Ok(mut dr) = Drawing::from_json(&json) else { continue };
        let before = dr.clone();
        let report = dr.solve_constraints();
        assert!(report.iterations <= MAX_ITERATIONS, "seed {seed}");
        if !report.converged {
            assert_eq!(dr.entities, before.entities, "seed {seed}: untouched when not met");
        }
        let _ = dr.resolve(&ws);
        let j = dr.to_json();
        assert_eq!(d(&j).to_json(), j, "seed {seed}");
        let _ = dr.render(None);
    }
}

/// The most constraints a drawing keeps, all on one chain of lines: solved (or given up on)
/// within the work limit.
#[test]
fn the_largest_system_ends_in_time() {
    let n = 700;
    let lines: Vec<String> =
        (0..n).map(|i| format!(r#"{{"id":"e{}","type":"line","a":[{}, {}],"b":[{}, {}]}}"#, i + 1, i * 10, i % 3, i * 10 + 9, (i + 1) % 5)).collect();
    let mut cs = Vec::new();
    for i in 1..n {
        cs.push(format!(r#"{{"type":"coincident","on":["e{}.b","e{}.a"]}}"#, i, i + 1));
        cs.push(format!(r#"{{"type":"distance","on":["e{i}"],"value":10}}"#));
        cs.push(format!(r#"{{"type":"{}","on":["e{i}"]}}"#, if i % 2 == 0 { "horizontal" } else { "angle\",\"value\":\"30" }));
    }
    let json = format!(r#"{{"entities":[{}],"constraints":[{}]}}"#, lines.join(","), cs.join(","));
    let mut dr = d(&json);
    assert!(dr.constraints.len() >= 2000 - 3 && dr.constraints.len() <= MAX_CONSTRAINTS, "{}", dr.constraints.len());
    let started = std::time::Instant::now();
    let report = dr.solve_constraints();
    assert!(report.converged && report.iterations <= MAX_ITERATIONS, "{report:?}");
    assert!(started.elapsed() < std::time::Duration::from_secs(30), "{:?}", started.elapsed());
    // (The first 666 lines: the constraints past the limit were dropped.)
    for i in (2..600).step_by(2) {
        assert!(near(length(&dr, &format!("e{i}")), 10.0, 1e-5));
        let (a, b) = ends(&dr, &format!("e{i}"));
        assert!(near(a.y, b.y, 1e-5));
    }
    // Every line's start on one point: rows all coupled, too dense to factor within the limit
    // (conjugate gradients take over); still ends in time.
    let star: Vec<String> = (2..=n)
        .map(|i| format!(r#"{{"type":"coincident","on":["e{i}.a","e1.a"]}}"#))
        .chain((2..=n).map(|i| format!(r#"{{"type":"parallel","on":["e{i}","e1"]}}"#)))
        .collect();
    let mut dr = d(&format!(r#"{{"entities":[{}],"constraints":[{}]}}"#, lines.join(","), star.join(",")));
    let started = std::time::Instant::now();
    let report = dr.solve_constraints();
    assert!(report.iterations <= MAX_ITERATIONS, "{report:?}");
    assert!(started.elapsed() < std::time::Duration::from_secs(30), "{:?}", started.elapsed());
    // Over the limit: the rest are dropped on reading.
    let many: Vec<String> = (0..MAX_CONSTRAINTS + 50).map(|_| r#"{"type":"horizontal","on":["e1"]}"#.to_string()).collect();
    let dr = d(&format!(r#"{{"entities":[{}],"constraints":[{}]}}"#, lines[0], many.join(",")));
    assert_eq!(dr.constraints.len(), MAX_CONSTRAINTS);
}

// ---- Review of PR #145 -----------------------------------------------------------------------

fn ids_of(errors: &[(String, String)]) -> Vec<&str> {
    errors.iter().map(|(id, _)| id.as_str()).collect()
}

/// Review 1: level and plumb never hold by collapsing the segment, in either form, and a plumb
/// line made level turns (the error has a slope at 90°); a degenerate direction isn't level.
#[test]
fn level_and_plumb_never_collapse_a_segment() {
    for on in [r#"["e1"]"#, r#"["e1.a", "e1.b"]"#] {
        let json = format!(
            r#"{{"entities": [{{"id": "e1", "type": "line", "a": [0, 0], "b": [100, 10]}}],
            "constraints": [{{"id": "c1", "type": "horizontal", "on": {on}}}, {{"id": "c2", "type": "vertical", "on": {on}}}]}}"#
        );
        let mut dr = d(&json);
        let before = dr.clone();
        let report = dr.solve_constraints();
        assert!(!report.converged, "{on}: {report:?}");
        assert_eq!(report.unsatisfied, ["c1", "c2"], "{on}");
        assert_eq!(dr, before, "{on}");
        // Exactly plumb, made level: it turns about its middle, in steps of at most 10° (each
        // straight step lengthens it a little: by 1/cos 10° at most).
        let json = format!(
            r#"{{"entities": [{{"id": "e1", "type": "line", "a": [0, 0], "b": [0, 100]}}],
            "constraints": [{{"id": "c1", "type": "horizontal", "on": {on}}}]}}"#
        );
        let mut dr = d(&json);
        let report = dr.solve_constraints();
        assert!(report.converged, "{on}: {report:?}");
        let (a, b) = ends(&dr, "e1");
        assert!(near(a.y, b.y, TOLERANCE), "{on}: {a:?} {b:?}");
        let l = length(&dr, "e1");
        assert!((100.0..120.0).contains(&l), "{on}: {l}");
        let mid = a.plus(b).scale(0.5);
        assert!(mid.minus(Pt::new(0.0, 50.0)).len() < 1e-3, "{on}: about its middle, {mid:?}");
    }
    // A line of no length has no direction: never level.
    let mut dr = d(r#"{"entities": [{"id": "e1", "type": "line", "a": [5, 5], "b": [5, 5]}],
        "constraints": [{"id": "c1", "type": "horizontal", "on": ["e1"]}, {"id": "c2", "type": "parallel", "on": ["e1", "e1"]}]}"#);
    let report = dr.solve_constraints();
    assert!(!report.converged && report.unsatisfied == ["c1", "c2"], "{report:?}");
}

/// Review 2: a driving value that doesn't evaluate is never applied (as zero or anything else):
/// the constraints aren't solved, the dimension is reported, the line stays as it was.
#[test]
fn a_value_that_fails_to_evaluate_blocks_the_solve() {
    let mut dr = d(r#"{"entities": [{"id": "e1", "type": "line", "a": [0, 0], "b": [100, 0]}],
        "constraints": [{"id": "c1", "type": "distance", "on": ["e1"], "value": "b/0"}]}"#);
    let before = dr.clone();
    let errors = dr.resolve(&sheet(&["b = 2 m"]));
    assert_eq!(ids_of(&errors), ["b/0", "c1"], "{errors:?}");
    assert_eq!(dr.entities, before.entities);
    assert!(near(length(&dr, "e1"), 100.0, 0.0));
}

/// Review 3: when the constraints can't be met, resolving leaves the geometry as it was, the
/// coordinates the parameters drive included (until the constraints can be met).
#[test]
fn a_failed_resolve_keeps_the_coordinates_it_had() {
    let mut dr = d(r#"{"entities": [{"id": "e1", "type": "line", "a": ["W", 0], "b": [100, 10]}],
        "constraints": [{"id": "c1", "type": "horizontal", "on": ["e1"]}, {"id": "c2", "type": "vertical", "on": ["e1"]}]}"#);
    let before = dr.clone();
    let errors = dr.resolve(&sheet(&["W = 40 mm"]));
    assert_eq!(errors.len(), 4, "{errors:?}");
    assert_eq!(with_new(&errors), ["c1", "c2"], "{errors:?}");
    assert_eq!(in_kept(&errors), ["c1", "c2"], "{errors:?}");
    assert_eq!(ends(&dr, "e1"), ends(&before, "e1"));
    assert_eq!(dr, before);
    // Met, the parameter's value is applied with the solution.
    let mut dr = d(r#"{"entities": [{"id": "e1", "type": "line", "a": ["W", 0], "b": [100, 10]}],
        "constraints": [{"id": "c1", "type": "horizontal", "on": ["e1"]}]}"#);
    assert!(dr.resolve(&sheet(&["W = 40 mm"])).is_empty());
    let (a, b) = ends(&dr, "e1");
    assert!(a.x == 40.0 && near(a.y, b.y, 1e-6), "{a:?} {b:?}");
}

/// Review 4: the constraints of a removed entity are gone before its id is given again, so a
/// new entity taking the id carries none of them. (`Drawing::remove`, in `edit.rs`, is outside
/// this task: they go when the drawing is next made safe, saved, solved or added to.)
#[test]
fn constraints_go_with_the_entity_removed() {
    let mut dr = d(r#"{"entities": [{"id": "e1", "type": "line", "a": [0, 0], "b": [100, 10]}],
        "constraints": [{"id": "c1", "type": "horizontal", "on": ["e1"]}]}"#);
    dr.remove(&[0]);
    assert!(!dr.to_json().contains("constraints"));
    let id = dr.add(Entity::new(Kind::Line { a: P::new(0.0, 0.0), b: P::new(50.0, 20.0) })).unwrap();
    assert_eq!(id, "e1", "the id is given again");
    assert!(dr.constraints.is_empty(), "{:?}", dr.constraints);
    let report = dr.solve_constraints();
    assert!(report.converged && report.iterations == 0);
    assert_eq!(ends(&dr, "e1"), (Pt::new(0.0, 0.0), Pt::new(50.0, 20.0)));
}

/// Review 5: a whole arc fixed keeps its opening (start and end angles too).
#[test]
fn a_fixed_arc_keeps_its_angles() {
    let mut dr =
        d(r#"{"entities": [{"id": "e1", "type": "arc", "c": [0, 0], "r": 10, "start": 0, "end": 180}, {"id": "e2", "type": "point", "p": [0, 10]}],
        "constraints": [{"id": "c1", "type": "fixed", "on": ["e1", "e2"]}, {"id": "c2", "type": "coincident", "on": ["e1.a", "e2"]}]}"#);
    let before = dr.clone();
    let report = dr.solve_constraints();
    assert!(!report.converged && report.unsatisfied == ["c2"], "{report:?}");
    assert_eq!(dr, before);
}

/// Review 6: a negative radius is the circle the CAD draws (`|r|`): its ends where the CAD
/// puts them.
#[test]
fn a_negative_radius_is_the_circle_drawn() {
    let json = |x: f64| {
        format!(
            r#"{{"entities": [{{"id": "e1", "type": "arc", "c": [0, 0], "r": -10, "start": 0, "end": 90}}, {{"id": "e2", "type": "point", "p": [{x}, 0]}}],
            "constraints": [{{"id": "c1", "type": "fixed", "on": ["e1", "e2"]}}, {{"id": "c2", "type": "coincident", "on": ["e1.a", "e2"]}}]}}"#
        )
    };
    let dr = d(&json(10.0));
    let start = outline(&dr.entities[0])[0][0];
    assert!(start.minus(Pt::new(10.0, 0.0)).len() < 1e-9, "the CAD's start point: {start:?}");
    assert!(d(&json(10.0)).solve_constraints().converged);
    let report = d(&json(-10.0)).solve_constraints();
    assert!(!report.converged && report.unsatisfied == ["c2"], "{report:?}");
    // A radius driven to 20 from −10: the circle drawn is 20 across the centre.
    let mut dr = d(r#"{"entities": [{"id": "e1", "type": "circle", "c": [0, 0], "r": -10}, {"id": "e2", "type": "circle", "c": [50, 0], "r": 5}],
        "constraints": [{"id": "c1", "type": "radius", "on": ["e1"], "value": 20}, {"id": "c2", "type": "equal", "on": ["e1", "e2"]}, {"id": "c3", "type": "fixed", "on": ["e1.c"]}]}"#);
    assert!(dr.solve_constraints().converged);
    for e in &dr.entities {
        let Kind::Circle { r, .. } = &e.kind else { panic!() };
        assert!(near(r.value.abs(), 20.0, 1e-6), "{r:?}");
    }
}

/// Reviews 7 and 3.15: two circles one on the other aren't tangent: fixed, the constraint isn't
/// met; the second free (centre and radius), it moves away to touch outside, keeping its radius
/// rather than shrinking it to nothing.
#[test]
fn circles_on_each_other_are_not_tangent() {
    let json = |fixed: bool| {
        let fix = if fixed { r#", {"id": "c2", "type": "fixed", "on": ["e1", "e2"]}"# } else { r#", {"id": "c2", "type": "fixed", "on": ["e1"]}"# };
        format!(
            r#"{{"entities": [{{"id": "e1", "type": "circle", "c": [0, 0], "r": 10}}, {{"id": "e2", "type": "circle", "c": [0, 0], "r": 10}}],
            "constraints": [{{"id": "c1", "type": "tangent", "on": ["e1", "e2"]}}{fix}]}}"#
        )
    };
    let mut dr = d(&json(true));
    let before = dr.clone();
    let report = dr.solve_constraints();
    assert!(!report.converged && report.unsatisfied == ["c1"], "{report:?}");
    assert_eq!(dr, before);
    let mut dr = d(&json(false));
    assert!(dr.solve_constraints().converged);
    let Kind::Circle { c, r } = &dr.entities[1].kind else { panic!() };
    // Touching outside, the radius about what it was (centres moved, not the radius shrunk).
    assert!(near(c.pt().len(), 10.0 + r.value.abs(), 1e-6), "touching outside: {c:?} {r:?}");
    assert!(r.value.abs() > 9.0, "{r:?}");
}

/// Review 8: when the constraints can't be met, the report describes the geometry kept, and a
/// constraint not met is never also redundant.
#[test]
fn a_failed_report_describes_the_geometry_kept() {
    let mut dr = d(
        r#"{"entities": [{"id": "e1", "type": "line", "a": [0, 0], "b": [100, 10]}, {"id": "e2", "type": "circle", "c": [0, 50], "r": 10}],
        "constraints": [{"id": "c1", "type": "horizontal", "on": ["e1"]}, {"id": "c2", "type": "fixed", "on": ["e2"]}, {"id": "c3", "type": "radius", "on": ["e2"], "value": 20}]}"#,
    );
    let before = dr.clone();
    let report = dr.solve_constraints();
    assert!(!report.converged, "{report:?}");
    assert_eq!(dr, before);
    assert_eq!(report.unsatisfied, ["c1", "c3"]);
    assert!(report.redundant.iter().all(|id| !report.unsatisfied.contains(id)), "{report:?}");
}

/// Review 9: the work of setting up `fixed` constraints is bounded too: a huge polyline named in
/// every reference of every constraint is held once.
#[test]
fn fixing_a_huge_polyline_many_times_is_quick() {
    let pts: Vec<String> = (0..MAX_VERTICES).map(|i| format!("[{i}, {}]", i % 7)).collect();
    let refs = vec![r#""e1""#; 64].join(",");
    let mut cs: Vec<String> = (0..MAX_CONSTRAINTS - 1).map(|_| format!(r#"{{"type": "fixed", "on": [{refs}]}}"#)).collect();
    cs.push(r#"{"type": "horizontal", "on": ["e2"]}"#.to_string());
    let json = format!(
        r#"{{"entities": [{{"id": "e1", "type": "polyline", "pts": [{}]}}, {{"id": "e2", "type": "line", "a": [0, 0], "b": [10, 1]}}], "constraints": [{}]}}"#,
        pts.join(","),
        cs.join(",")
    );
    let mut dr = d(&json);
    assert_eq!(dr.constraints.len(), MAX_CONSTRAINTS);
    let started = std::time::Instant::now();
    let report = dr.solve_constraints();
    assert!(report.converged, "{report:?}");
    assert!(started.elapsed() < std::time::Duration::from_secs(3), "{:?}", started.elapsed());
}

// ---- Second review of PR #145 ----------------------------------------------------------------

/// Reviews 2.4, 3.13 and 4.16: in the short form (as the contract writes references) an
/// entity's id names that entity whole, dot or not, else `id.part`. Once read, every part, and
/// every whole entity the short form could read otherwise, is written in the explicit form (`=`,
/// the id with `\` and `.` escaped, `.part`), so what it names never changes: removing its
/// entity drops it, never turning it into another entity's part.
#[test]
fn a_reference_naming_an_id_with_a_dot_keeps_its_entity() {
    let mut dr = d(r#"{"entities": [{"id": "e1", "type": "line", "a": [0, 0], "b": [100, 10]}, {"id": "e1.a", "type": "point", "p": [20, 30]},
        {"id": "e2", "type": "point", "p": [20, 40]}, {"id": "line.1", "type": "line", "a": [0, 50], "b": [100, 55]}],
        "constraints": [{"id": "c1", "type": "coincident", "on": ["e1.a", "e2"]}, {"id": "c2", "type": "fixed", "on": ["e2", "e1"]},
        {"id": "c3", "type": "horizontal", "on": ["line.1"]}, {"id": "c4", "type": "horizontal", "on": ["line.1.a", "line.1.b"]}]}"#);
    assert_eq!(dr.constraints[0].on, [r"=e1\.a", "e2"], "the point, pinned");
    assert_eq!(dr.constraints[2].on, [r"=line\.1"]);
    assert_eq!(dr.constraints[3].on, [r"=line\.1.a", r"=line\.1.b"], "line.1's ends");
    let json = dr.to_json();
    assert_eq!(d(&json).to_json(), json);
    assert_eq!(d(&json).constraints, dr.constraints);
    let report = dr.solve_constraints();
    assert!(report.converged, "{report:?}");
    // The point moved onto e2; the line didn't.
    let Kind::Point { p } = &dr.entities[1].kind else { panic!() };
    assert_eq!(p.pt(), Pt::new(20.0, 40.0));
    assert_eq!(ends(&dr, "e1"), (Pt::new(0.0, 0.0), Pt::new(100.0, 10.0)));
    let (a, b) = ends(&dr, "line.1");
    assert!(near(a.y, b.y, 1e-6), "{a:?} {b:?}");
    // Removing the point drops its constraint; it never becomes one on line e1's start.
    dr.remove(&[1]);
    let report = dr.solve_constraints();
    assert!(report.converged, "{report:?}");
    assert_eq!(dr.constraints.iter().map(|c| c.id.as_str()).collect::<Vec<_>>(), ["c2", "c3", "c4"]);
    assert_eq!(ends(&dr, "e1"), (Pt::new(0.0, 0.0), Pt::new(100.0, 10.0)));
    // A reference starting with `=` is always explicit: `=p` is entity `p` (missing here:
    // dropped), entity `=p` is `==p`; a plain id needs no `=` (`=e1` is written `e1`).
    let dr = d(r#"{"entities": [{"id": "=p", "type": "point", "p": [0, 0]}, {"id": "e1", "type": "point", "p": [1, 0]}],
        "constraints": [{"type": "fixed", "on": ["=p"]}, {"type": "fixed", "on": ["==p", "=e1"]}]}"#);
    assert_eq!(dr.constraints.len(), 1);
    assert_eq!(dr.constraints[0].on, ["==p", "e1"]);
}

/// Review 4.16: the end of a line whose id starts with `=` is named explicitly (`==l.a`), and
/// held while the line turns about it.
#[test]
fn the_end_of_an_id_starting_with_equals() {
    let mut dr = d(r#"{"entities": [{"id": "=l", "type": "line", "a": [0, 3], "b": [100, 10]}],
        "constraints": [{"id": "c1", "type": "fixed", "on": ["==l.a"]}, {"id": "c2", "type": "horizontal", "on": ["==l"]}]}"#);
    assert_eq!(dr.constraints.len(), 2);
    assert_eq!(dr.constraints[0].on, ["==l.a"]);
    assert!(dr.solve_constraints().converged);
    let (a, b) = ends(&dr, "=l");
    assert_eq!(a, Pt::new(0.0, 3.0), "held");
    assert!(near(b.y, 3.0, 1e-6), "{b:?}");
}

/// Review 4.16: a part, once read, stays that part when an entity whose id looks like the short
/// form is added afterwards (through the model, or the JSON written and read again).
#[test]
fn a_part_stays_the_part_when_a_lookalike_id_appears() {
    let mut dr = d(r#"{"entities": [{"id": "e1", "type": "line", "a": [0, 0], "b": [100, 10]}],
        "constraints": [{"id": "c1", "type": "fixed", "on": ["e1.a"]}, {"id": "c2", "type": "horizontal", "on": ["e1"]}]}"#);
    assert_eq!(dr.constraints[0].on, ["=e1.a"]);
    dr.entities.push(Entity { id: "e1.a".into(), ..Entity::new(Kind::Point { p: P::new(50.0, 50.0) }) });
    for dr in [dr.clone(), d(&dr.to_json())] {
        let mut dr = dr;
        assert!(dr.solve_constraints().converged);
        assert_eq!(dr.constraints[0].on, ["=e1.a"], "still line e1's start");
        let (a, b) = ends(&dr, "e1");
        assert_eq!(a, Pt::new(0.0, 0.0), "held");
        assert!(near(b.y, 0.0, 1e-6), "{b:?}");
        let Kind::Point { p } = &dr.entities[1].kind else { panic!() };
        assert_eq!(p.pt(), Pt::new(50.0, 50.0), "the point is free and untouched");
    }
}

/// Review 3.14: a check never calls met what it can't check: a constraint naming geometry the
/// drawing doesn't have, or past the limits, is reported as unchecked (and nothing changes).
#[test]
fn a_check_reports_what_it_cannot_check() {
    let mut dr =
        d(r#"{"entities": [{"id": "e1", "type": "line", "a": [0, 0], "b": [100, 0]}, {"id": "e2", "type": "line", "a": [0, 50], "b": [100, 50]}],
        "constraints": [{"id": "c1", "type": "horizontal", "on": ["e1"]}, {"id": "c2", "type": "horizontal", "on": ["e2"]}]}"#);
    assert!(dr.check_constraints().converged);
    dr.remove(&[0]);
    let before = dr.clone();
    let report = dr.check_constraints();
    assert_eq!(dr, before);
    assert!(!report.converged && report.unchecked == ["c1"] && report.unsatisfied.is_empty(), "{report:?}");
    // Through the public model: an entity that isn't there, too many references.
    dr.constraints.push(Constraint { id: "c3".into(), kind: ConstraintKind::Horizontal, on: vec!["e999".into()] });
    dr.constraints.push(Constraint { id: "c4".into(), kind: ConstraintKind::Fixed, on: vec!["e2".into(); 65] });
    let report = dr.check_constraints();
    assert_eq!(report.unchecked, ["c1", "c3", "c4"], "{report:?}");
    assert!(!report.converged);
    // Past the most constraints a drawing keeps: unchecked.
    let mut many = d(r#"{"entities": [{"id": "e1", "type": "line", "a": [0, 0], "b": [100, 0]}]}"#);
    many.constraints =
        (0..MAX_CONSTRAINTS + 2).map(|i| Constraint { id: format!("c{}", i + 1), kind: ConstraintKind::Horizontal, on: vec!["e1".into()] }).collect();
    let report = many.check_constraints();
    assert_eq!(report.unchecked.len(), 2, "{:?}", report.unchecked);
    // Solving makes the constraints safe first: nothing is left unchecked.
    let report = dr.solve_constraints();
    assert!(report.converged && report.unchecked.is_empty(), "{report:?}");
}

/// Review 2.7: a tangency that shrinks a radius to nothing isn't one.
#[test]
fn a_tangency_never_shrinks_a_radius_to_nothing() {
    let mut dr = d(r#"{"entities": [{"id": "e1", "type": "circle", "c": [0, 0], "r": 10}, {"id": "e2", "type": "circle", "c": [0, 0], "r": 10}],
        "constraints": [{"id": "c1", "type": "tangent", "on": ["e1", "e2"]}, {"id": "c2", "type": "fixed", "on": ["e1.c", "e2.c"]}]}"#);
    let before = dr.clone();
    let report = dr.solve_constraints();
    assert!(!report.converged && report.unsatisfied == ["c1"], "{report:?}");
    assert_eq!(dr, before);
    // A line through a circle's centre held there: not tangent by a radius of nothing.
    let mut dr =
        d(r#"{"entities": [{"id": "e1", "type": "line", "a": [-20, 0], "b": [20, 0]}, {"id": "e2", "type": "circle", "c": [0, 0], "r": 10}],
        "constraints": [{"id": "c1", "type": "tangent", "on": ["e1", "e2"]}, {"id": "c2", "type": "fixed", "on": ["e1", "e2.c"]}]}"#);
    let before = dr.clone();
    let report = dr.solve_constraints();
    assert!(!report.converged && report.unsatisfied == ["c1"], "{report:?}");
    assert_eq!(dr, before);
}

/// Review 2.8: a failed resolve says which constraints fail with the new values, and which
/// aren't met in the geometry it keeps, apart.
#[test]
fn a_failed_resolve_reports_the_new_values_and_the_geometry_kept_apart() {
    let mut dr = d(
        r#"{"entities": [{"id": "e1", "type": "line", "a": [0, "W"], "b": [100, 5]}, {"id": "e2", "type": "circle", "c": [0, 50], "r": 10}],
        "constraints": [{"id": "c1", "type": "horizontal", "on": ["e1"]}, {"id": "c2", "type": "fixed", "on": ["e2"]}, {"id": "c3", "type": "radius", "on": ["e2"], "value": 20}]}"#,
    );
    let before = dr.clone();
    let errors = dr.resolve(&sheet(&["W = 5 mm"]));
    assert_eq!(dr, before);
    assert_eq!(with_new(&errors), ["c3"], "{errors:?}");
    assert_eq!(in_kept(&errors), ["c1", "c3"], "{errors:?}");
    // The check never changes the drawing, and agrees with the kept geometry.
    let report = dr.check_constraints();
    assert_eq!(dr, before);
    assert!(!report.converged && report.unsatisfied == ["c1", "c3"] && report.iterations == 0, "{report:?}");
}

/// Review 2.10: met means met on the final coordinates, even when the line grew on the way;
/// solving again does nothing.
#[test]
fn a_line_stretched_by_its_length_is_level_within_the_tolerance() {
    for on in [r#"["e1"]"#, r#"["e1.a", "e1.b"]"#] {
        let json = format!(
            r#"{{"entities": [{{"id": "e1", "type": "line", "a": [0, 0], "b": [1, 0.0000005]}}],
            "constraints": [{{"id": "c1", "type": "horizontal", "on": {on}}}, {{"id": "c2", "type": "distance", "on": ["e1"], "value": 1000}}]}}"#
        );
        let mut dr = d(&json);
        let report = dr.solve_constraints();
        assert!(report.converged, "{on}: {report:?}");
        let (a, b) = ends(&dr, "e1");
        assert!((b.y - a.y).abs() <= TOLERANCE, "{on}: {a:?} {b:?}");
        assert!(near(length(&dr, "e1"), 1000.0, TOLERANCE), "{on}");
        let again = dr.solve_constraints();
        assert!(again.converged && again.iterations == 0, "{on}: {again:?}");
    }
}

/// Review 2.11: an inner tangency of huge circles whose centres are apart (by more than the
/// tolerance) is one.
#[test]
fn an_inner_tangency_of_huge_circles_is_kept() {
    let mut dr = d(
        r#"{"entities": [{"id": "e1", "type": "circle", "c": [0, 0], "r": 1000000}, {"id": "e2", "type": "circle", "c": [0.0001, 0], "r": 999999.9999}],
        "constraints": [{"id": "c1", "type": "tangent", "on": ["e1", "e2"]}, {"id": "c2", "type": "fixed", "on": ["e1", "e2"]}]}"#,
    );
    let report = dr.solve_constraints();
    assert!(report.converged && report.iterations == 0, "{report:?}");
}

/// Review 2.12: a constraint left naming a removed entity is gone before resolving: its value
/// (failing or not) never blocks the others.
#[test]
fn an_orphan_dimension_never_blocks_the_others() {
    let mut dr =
        d(r#"{"entities": [{"id": "e1", "type": "line", "a": [0, 0], "b": [100, 0]}, {"id": "e2", "type": "line", "a": [0, 50], "b": [100, 60]}],
        "constraints": [{"id": "c1", "type": "distance", "on": ["e1"], "value": "b/0"}, {"id": "c2", "type": "horizontal", "on": ["e2"]}]}"#);
    dr.remove(&[0]);
    let errors = dr.resolve(&sheet(&["b = 2 m"]));
    assert!(errors.is_empty(), "{errors:?}");
    let (a, b) = ends(&dr, "e2");
    assert!(near(a.y, b.y, 1e-6), "{a:?} {b:?}");
    assert_eq!(dr.constraints.iter().map(|c| c.id.as_str()).collect::<Vec<_>>(), ["c2"]);
}

// ---- Fifth review of PR #145 -----------------------------------------------------------------

/// Review 5.17: what is read can always be saved and read back. References written in the
/// explicit form can grow (an id of backslashes, escaped again by JSON): a drawing that would be
/// larger than the limit once saved is refused when read, with why, never accepted and then
/// unreadable, and never cut short in silence; one within it round-trips to the same bytes.
#[test]
fn what_is_read_can_be_saved_and_read_back() {
    let id = "\\".repeat(64);
    let json_id = id.replace('\\', "\\\\");
    let drawing = |constraints: usize| {
        let refs = vec![format!(r#""{json_id}.a""#); 24].join(",");
        let cs: Vec<String> = (0..constraints).map(|_| format!(r#"{{"type":"fixed","on":[{refs}]}}"#)).collect();
        format!(r#"{{"entities":[{{"id":"{json_id}","type":"line","a":[0,0],"b":[10,0]}}],"constraints":[{}]}}"#, cs.join(","))
    };
    // Within the read limit as written, past it once saved: refused, saying so.
    let big = drawing(1800);
    assert!(big.len() <= MAX_JSON_BYTES, "{}", big.len());
    let err = Drawing::from_json(&big).unwrap_err();
    assert!(err.contains("once saved"), "{err}");
    // Within it once saved: read, and saved and read back to the same bytes, every constraint
    // kept, the references grown to the explicit form.
    let dr = d(&drawing(600));
    assert_eq!(dr.constraints.len(), 600);
    assert_eq!(dr.constraints[0].on[0], format!("={}.a", id.replace('\\', "\\\\")));
    let json = dr.to_json();
    assert!(json.len() > drawing(600).len() && json.len() <= MAX_JSON_BYTES, "{}", json.len());
    assert_eq!(d(&json).to_json(), json);
    assert_eq!(dr.save_json().as_deref(), Ok(json.as_str()));
}

/// Review 17: a drawing grown in memory past the limit (1,200 more constraints, distinct ids,
/// on the same valid references) is refused by the save, with why, never written to bytes that
/// don't read back; within it, the save is the canonical JSON.
#[test]
fn saving_a_drawing_grown_past_the_limit_fails() {
    let id = "\\".repeat(64);
    let json_id = id.replace('\\', "\\\\");
    let refs = vec![format!(r#""{json_id}.a""#); 24].join(",");
    let cs: Vec<String> = (0..600).map(|_| format!(r#"{{"type":"fixed","on":[{refs}]}}"#)).collect();
    let dr = d(&format!(r#"{{"entities":[{{"id":"{json_id}","type":"line","a":[0,0],"b":[10,0]}}],"constraints":[{}]}}"#, cs.join(",")));
    let mut grown = dr.clone();
    let more = grown.constraints[0].clone();
    grown.constraints.extend((0..1200).map(|k| Constraint { id: format!("g{k}"), ..more.clone() }));
    let err = grown.save_json().unwrap_err();
    assert!(err.contains("once saved"), "{err}");
    // What the save refuses is what reading would refuse.
    assert!(Drawing::from_json(&grown.to_json()).is_err());
    // Back within the limit: saved, and read back to the same bytes.
    grown.constraints.truncate(600);
    let json = grown.save_json().unwrap();
    assert_eq!(d(&json).to_json(), json);
}

/// Review 18: a drawing without constraints reads as it did before them, even when its
/// canonical form is larger than what was read (coordinates in exponent notation written in
/// full); the save says it is past the limit. With constraints, the limit holds on reading
/// (review 17: what is read with constraints saves and reads back).
#[test]
fn a_drawing_without_constraints_reads_as_before() {
    let pts = vec!["[1e-5,1e-5]"; MAX_VERTICES].join(",");
    let line = format!(r#"{{"type":"polyline","pts":[{pts}]}}"#);
    let entities = vec![line; 51].join(",");
    let json = format!(r#"{{"entities":[{entities}]}}"#);
    assert!(json.len() <= MAX_JSON_BYTES && json.len() > 6_000_000, "{}", json.len());
    let dr = d(&json);
    assert_eq!(dr.entities.len(), 51);
    assert!(dr.to_json().len() > MAX_JSON_BYTES, "{}", dr.to_json().len());
    let err = dr.save_json().unwrap_err();
    assert!(err.contains("once saved"), "{err}");
    // The same with a constraint: refused on reading, saying why.
    let with = format!(r#"{{"entities":[{entities}],"constraints":[{{"type":"fixed","on":["e1"]}}]}}"#);
    let err = Drawing::from_json(&with).unwrap_err();
    assert!(err.contains("once saved"), "{err}");
}

/// Review 19: a line of no length has no direction, so no point lies on it: a coincidence or a
/// distance from it is reported, never taken as met, and the drawing stays as it was.
#[test]
fn a_line_of_no_length_carries_no_point() {
    let json = r#"{"entities": [{"id": "e1", "type": "line", "a": [0, 0], "b": [0, 0]}, {"id": "e2", "type": "point", "p": [100, 100]}],
        "constraints": [{"id": "c1", "type": "fixed", "on": ["e1"]}, {"id": "c2", "type": "coincident", "on": ["e2", "e1"]}]}"#;
    let mut dr = d(json);
    let report = dr.check_constraints();
    assert!(!report.converged && report.unsatisfied == ["c2"], "{report:?}");
    let before = dr.clone();
    let report = dr.solve_constraints();
    assert!(!report.converged && report.unsatisfied == ["c2"], "{report:?}");
    assert_eq!(dr, before, "rolled back");
    // A distance from it, the same.
    let mut dr = d(&json.replace(r#""type": "coincident", "on": ["e2", "e1"]"#, r#""type": "distance", "on": ["e1", "e2"], "value": 0"#));
    let before = dr.clone();
    let report = dr.solve_constraints();
    assert!(!report.converged && report.unsatisfied == ["c2"], "{report:?}");
    assert_eq!(dr, before, "rolled back");
}

/// Review 20 (criterion 3): level and plumb on the same line are in conflict whichever of them
/// the line meets now: both are reported, from a level, a plumb and a sloping line alike, and
/// the drawing stays as it was.
#[test]
fn a_conflict_reports_both_constraints() {
    for b in ["[10, 0]", "[0, 10]", "[10, 4]"] {
        let mut dr = d(&format!(
            r#"{{"entities": [{{"id": "e1", "type": "line", "a": [0, 0], "b": {b}}}],
            "constraints": [{{"id": "c1", "type": "horizontal", "on": ["e1"]}}, {{"id": "c2", "type": "vertical", "on": ["e1"]}}]}}"#
        ));
        let before = dr.clone();
        let report = dr.solve_constraints();
        assert!(!report.converged && report.unsatisfied == ["c1", "c2"], "{b}: {report:?}");
        assert!(report.redundant.is_empty(), "{b}: {report:?}");
        assert_eq!(dr, before, "{b}");
        let errors = dr.resolve(&sheet(&[]));
        assert_eq!(with_new(&errors), ["c1", "c2"], "{b}: {errors:?}");
        assert_eq!(dr, before, "{b}");
    }
}

/// Review 21: `redundant` lists only constraints the others imply. Two distances that agree to
/// first order where the point is now but not elsewhere (removing one lets the point go to
/// (0, 1) too) are only locally dependent: reported apart, in `dependent`.
#[test]
fn only_implied_constraints_are_redundant() {
    let mut dr = d(
        r#"{"entities": [{"id": "e1", "type": "point", "p": [0, 0]}, {"id": "e2", "type": "point", "p": [2, 0]}, {"id": "e3", "type": "point", "p": [1, 0]}],
        "constraints": [{"id": "c1", "type": "fixed", "on": ["e1", "e2"]}, {"id": "c2", "type": "distance", "on": ["e3", "e1"], "value": 1},
        {"id": "c3", "type": "distance", "on": ["e3", "e2"], "value": 1}]}"#,
    );
    let report = dr.solve_constraints();
    assert!(report.converged && report.redundant.is_empty(), "{report:?}");
    assert_eq!(report.dependent, ["c3"], "{report:?}");
    // The same constraint twice: the second is implied (whichever way round it names its geometry).
    let mut dr = d(r#"{"entities": [{"id": "e1", "type": "line", "a": [0, 0], "b": [100, 3]}, {"id": "e2", "type": "point", "p": [7, 9]}],
        "constraints": [{"id": "c1", "type": "horizontal", "on": ["e1"]}, {"id": "c2", "type": "horizontal", "on": ["e1.b", "e1.a"]},
        {"id": "c3", "type": "distance", "on": ["e1.a", "e2"], "value": 5}, {"id": "c4", "type": "distance", "on": ["e2", "e1.a"], "value": 5}]}"#);
    let report = dr.solve_constraints();
    assert!(report.converged && report.redundant == ["c2", "c4"], "{report:?}");
    assert!(report.dependent.is_empty(), "{report:?}");
    // Coincidences chain: a = b and b = c imply a = c; level and plumb lines are square.
    let mut dr =
        d(r#"{"entities": [{"id": "e1", "type": "line", "a": [0, 0], "b": [100, 3]}, {"id": "e2", "type": "line", "a": [101, 1], "b": [99, 50]},
        {"id": "e3", "type": "point", "p": [100, 2]}],
        "constraints": [{"id": "c1", "type": "coincident", "on": ["e1.b", "e3"]}, {"id": "c2", "type": "coincident", "on": ["e3", "e2.a"]},
        {"id": "c3", "type": "coincident", "on": ["e2.a", "e1.b"]}, {"id": "c4", "type": "horizontal", "on": ["e1"]},
        {"id": "c5", "type": "vertical", "on": ["e2"]}, {"id": "c6", "type": "perpendicular", "on": ["e2", "e1"]}]}"#);
    let report = dr.solve_constraints();
    assert!(report.converged && report.redundant == ["c3", "c6"], "{report:?}");
}
