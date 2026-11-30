//! Systems of equations across regions (`docs/calc.md`, Systems).

use crate::*;

fn run(statements: &[&str]) -> Vec<RegionResult> {
    evaluate(statements, &Options::default())
}

fn value(r: &RegionResult) -> Quantity {
    r.value.as_ref().and_then(Value::scalar).expect("a scalar value")
}

fn approx(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-9 * a.abs().max(b.abs()).max(1.0)
}

fn shown(sheet: &Worksheet, name: &str) -> String {
    sheet.shown(name).unwrap_or_else(|| panic!("{name} has no value"))
}

#[test]
fn a_linear_system_across_two_regions_defines_both_unknowns() {
    let results = run(&["x + y = 10 m", "x − y = 2 m", "z = x·y", "z ="]);
    // The first waits, then the second completes the system and shows both values.
    assert_eq!(results[0].error, None, "{:?}", results[0]);
    assert_eq!(results[0].kind, RegionKind::Solved);
    assert_eq!(results[1].error, None);
    assert_eq!(results[1].kind, RegionKind::Solved);
    assert_eq!(results[1].display.as_deref(), Some("x − y = 2 m ⇒ x = 6 m; y = 4 m"));
    assert!(!results[1].numeric);
    assert!(approx(value(&results[2]).value, 24.0));
    assert_eq!(results[3].display.as_deref(), Some("z = 24 m²"));

    let mut sheet = Worksheet::new(Options::default());
    let first = sheet.eval_statement("x + y = 10 m");
    // Seen one at a time, the first equation says it is waiting.
    assert!(matches!(&first.error, Some(CalcError::Pending { unknowns, equations: 1 }) if unknowns == &["x", "y"]), "{:?}", first.error);
    assert!(first.error.as_ref().is_some_and(|e| e.to_string().starts_with("pending")));
    assert!(sheet.revisions().is_empty());
    sheet.eval_statement("x − y = 2 m");
    // The second tells the caller the first is solved now.
    assert_eq!(sheet.revisions().len(), 1);
    assert_eq!(sheet.revisions()[0].0, 0);
    assert_eq!(sheet.revisions()[0].1.error, None);
    assert_eq!(shown(&sheet, "x"), "6 m");
    assert_eq!(shown(&sheet, "y"), "4 m");
    assert!(sheet.finish().is_empty());
}

#[test]
fn a_three_by_three_system_waits_for_its_third_equation() {
    let results = run(&["x + y + z = 6", "x − y = 0", "x + z = 4"]);
    for r in &results {
        assert_eq!(r.error, None, "{r:?}");
    }
    assert_eq!(results[2].display.as_deref(), Some("x + z = 4 ⇒ x = 2; y = 2; z = 2"));
    // A parameter defined between equations is no unknown any more.
    let results = run(&["a + b + c = 6", "c = 3", "a − b = 1", "a ="]);
    assert_eq!(results[2].display.as_deref(), Some("a − b = 1 ⇒ a = 2; b = 1"));
    assert_eq!(results[3].display.as_deref(), Some("a = 2"));
}

#[test]
fn lines_layout_puts_each_unknown_on_its_own_line() {
    let opts = Options { layout: Layout::Lines, ..Options::default() };
    let results = evaluate(&["x + y = 10 m", "x − y = 2 m"], &opts);
    assert_eq!(results[1].display.as_deref(), Some("x − y = 2 m"));
    assert_eq!(results[1].steps, Some(vec!["x = 6 m".to_string(), "y = 4 m".to_string()]));
}

#[test]
fn a_result_read_back_keeps_its_units() {
    // The document holds the result written last time, in the units the user chose.
    let results = run(&["x + y = 10 m", "x − y = 2 m ⇒ x = 600 cm; y = 4 m", "x ="]);
    assert_eq!(results[1].display.as_deref(), Some("x − y = 2 m ⇒ x = 600 cm; y = 4 m"));
    // A stale value is refreshed.
    let results = run(&["x + y = 12 m", "x − y = 2 m ⇒ x = 6 m; y = 4 m"]);
    assert_eq!(results[1].display.as_deref(), Some("x − y = 2 m ⇒ x = 7 m; y = 5 m"));
}

#[test]
fn a_nonlinear_system_is_solved_numerically_within_its_conditions() {
    let results = run(&["x^2 + y^2 = 25", "x − y = 1; x > 0"]);
    assert_eq!(results[1].error, None, "{:?}", results[1]);
    assert!(results[1].numeric);
    assert_eq!(results[1].display.as_deref(), Some("x − y = 1; x > 0 ⇒ x = 4; y = 3"));
    // The other root, asked for by its condition.
    let results = run(&["x < 0", "x^2 + y^2 = 25", "x − y = 1", "y ="]);
    assert_eq!(results[2].error, None, "{:?}", results[2]);
    assert!(results[2].numeric);
    assert_eq!(results[3].display.as_deref(), Some("y = -4"));
}

#[test]
fn a_lone_equation_with_two_unknowns_waits_without_stopping_the_sheet() {
    let results = run(&["L = 4 m", "x + y = 10 m", "A = L·2 m", "A ="]);
    // Nothing completed it: underdetermined, left as written.
    assert_eq!(results[1].kind, RegionKind::NotCalc);
    assert_eq!(results[1].display, None);
    assert_eq!(results[1].error, Some(CalcError::Underdetermined(vec!["x".into(), "y".into()])));
    assert_eq!(results[3].display.as_deref(), Some("A = 8 m²"));
    // Names alone are a relation written out, never part of a system.
    let results = run(&["x = y", "y = 2·x"]);
    assert_eq!(results[0].error, Some(CalcError::Underdetermined(vec!["x".into(), "y".into()])));
    assert_eq!(results[1].error, Some(CalcError::Underdetermined(vec!["y".into(), "x".into()])));
}

#[test]
fn inconsistent_equations_are_an_error_on_each_and_define_nothing() {
    let results = run(&["x + y = 1", "x + y = 2", "x ="]);
    for r in &results[..2] {
        assert_eq!(r.error, Some(CalcError::Inconsistent(vec!["x".into(), "y".into()])), "{r:?}");
    }
    assert!(results[0].error.as_ref().is_some_and(|e| e.to_string().contains("contradict")));
    assert_eq!(results[2].error, Some(CalcError::UnknownName("x".into())));
    // Dependent equations wait for one more, which completes them.
    let mut sheet = Worksheet::new(Options::default());
    sheet.eval_statement("x + y = 1");
    let second = sheet.eval_statement("2·x + 2·y = 2");
    assert_eq!(second.error, Some(CalcError::Dependent(vec!["x".into(), "y".into()])));
    assert!(second.error.as_ref().is_some_and(|e| e.to_string().contains("not independent")));
    let third = sheet.eval_statement("x − y = 0");
    assert_eq!(third.error, None, "{third:?}");
    assert_eq!(third.display.as_deref(), Some("x − y = 0 ⇒ x = 0.5; y = 0.5"));
    assert_eq!(sheet.revisions().iter().map(|(i, r)| (*i, r.error.clone())).collect::<Vec<_>>(), vec![(0, None), (1, None)]);
    // With nothing after them, they stay underdetermined.
    let results = run(&["x + y = 1", "2·x + 2·y = 2"]);
    assert!(matches!(results[1].error, Some(CalcError::Underdetermined(_))), "{:?}", results[1].error);
}

#[test]
fn each_unknown_gets_its_own_dimension() {
    // A force and a length, linear.
    let results = run(&["F + 2 kN/m·a = 10 kN", "F − 1 kN/m·a = 4 kN"]);
    assert_eq!(results[1].error, None, "{:?}", results[1]);
    assert_eq!(results[1].display.as_deref(), Some("F − 1 kN/m·a = 4 kN ⇒ F = 6 kN; a = 2 m"));
    let mut sheet = Worksheet::new(Options::default());
    sheet.eval_statement("F + 2 kN/m·a = 10 kN");
    sheet.eval_statement("F − 1 kN/m·a = 4 kN");
    let f = sheet.scope().get("F").and_then(Value::scalar).expect("F");
    let a = sheet.scope().get("a").and_then(Value::scalar).expect("a");
    assert_eq!(f.dim, Dim::new([1, 1, -2, 0, 0, 0, 0]));
    assert_eq!(a.dim, Dim::new([1, 0, 0, 0, 0, 0, 0]));
    assert!(approx(f.value, 6000.0) && approx(a.value, 2.0));
    // Nonlinear, where no single equation settles a dimension.
    let results = run(&["F·x = 12 kN·m", "F = 3 kN/m·x; x > 0"]);
    assert_eq!(results[1].error, None, "{:?}", results[1]);
    assert!(results[1].numeric);
    assert_eq!(results[1].display.as_deref(), Some("F = 3 kN/m·x; x > 0 ⇒ F = 6 kN; x = 2 m"));
    // Unknowns of a different kind in each equation.
    let results = run(&["v·τ = 100 m", "v = 5 m/s + 0 m/s²·τ", "τ =", "v ="]);
    assert_eq!(results[1].error, None, "{:?}", results[1]);
    assert_eq!(results[2].display.as_deref(), Some("τ = 20 s"));
    assert_eq!(results[3].display.as_deref(), Some("v = 5 m/s"));
}

#[test]
fn hostile_systems_are_errors_never_panics() {
    // More unknowns than a system takes.
    let big = (1..=9).map(|k| format!("x_{k}")).collect::<Vec<_>>().join(" + ") + " = 1";
    let results = run(&[&big, &big]);
    assert_eq!(results[0].error, Some(CalcError::SystemTooLarge { limit: 8 }));
    // Nine equations sharing the eight unknowns of a waiting system.
    let mut many: Vec<String> = (1..=8).map(|k| format!("x_{k} + x_{} = {k}", k % 8 + 1)).collect();
    many.push("x_1 − x_2 = 3".to_string());
    let refs: Vec<&str> = many.iter().map(String::as_str).collect();
    for r in run(&refs) {
        assert!(r.value.is_none() || r.error.is_none(), "{r:?}");
    }
    // Coefficients that are not finite numbers.
    for statements in [
        ["x + y = ∞", "x − y = 1"],
        ["x·1e308·10 + y = 1", "x − y = 1"],
        ["x/0 + y = 1", "x − y = 1"],
        ["sqrt(-1)·x + y = 1", "x − y = 1"],
        ["ln(x − y) = 1", "ln(y − x) = 1"],
    ] {
        let results = run(&statements);
        assert!(results[1].error.is_some(), "{statements:?}: {:?}", results[1]);
        assert!(results[1].value.is_none());
    }
    // A singular matrix: both equations say the same; then contradicting ones.
    assert!(matches!(run(&["x + y = 1", "x + y = 1"])[1].error, Some(CalcError::Underdetermined(_))));
    assert!(matches!(run(&["0·x + 0·y = 1", "0·x + 0·y = 2"])[1].error, Some(CalcError::Inconsistent(_))));
    // Equations no values satisfy, numerically.
    let results = run(&["x^2 + y^2 = -1", "x − y = 0"]);
    assert!(matches!(results[1].error, Some(CalcError::NoSystemSolution(_))), "{:?}", results[1].error);
    // Units that cannot agree.
    let results = run(&["x + y = 10 m", "x − y = 2 s"]);
    assert!(results[1].error.is_some(), "{:?}", results[1]);
    assert!(results[1].value.is_none());
    // Junk after a system's equations.
    let mut sheet = Worksheet::new(Options::default());
    for text in ["x + y = 1", "x − y = ", "⇒ ; = ;", "x − y = 1 ⇒ x = ; y", "x − y = 1 ⇒ ;;;;"] {
        sheet.eval_statement(text);
    }
}

#[test]
fn the_waiting_list_is_bounded() {
    // Each equation has two unknowns of its own: they all wait, up to the limit.
    let statements: Vec<String> = (0..80).map(|k| format!("a_{k} + b_{k} = 1")).collect();
    let refs: Vec<&str> = statements.iter().map(String::as_str).collect();
    let mut sheet = Worksheet::new(Options::default());
    let results: Vec<RegionResult> = refs.iter().map(|s| sheet.eval_statement(s)).collect();
    assert!(matches!(results[0].error, Some(CalcError::Pending { .. })));
    assert!(matches!(results[79].error, Some(CalcError::Underdetermined(_))));
    assert_eq!(sheet.finish().len(), 64);
}
