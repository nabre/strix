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
    // Names alone are a relation written out: alone, left as written.
    let results = run(&["x = y"]);
    assert_eq!(results[0].kind, RegionKind::NotCalc);
    assert_eq!(results[0].error, Some(CalcError::Underdetermined(vec!["x".into(), "y".into()])));
    // Relations alone never make a system of their own.
    let results = run(&["x = y", "x = −y"]);
    for r in &results {
        assert!(matches!(r.error, Some(CalcError::Underdetermined(_))), "{r:?}");
    }
}

#[test]
fn a_relation_of_names_completes_a_waiting_system() {
    let results = run(&["x + y = 10", "x = y", "x =", "y ="]);
    assert_eq!(results[1].error, None, "{:?}", results[1]);
    assert_eq!(results[1].display.as_deref(), Some("x = y ⇒ x = 5; y = 5"));
    assert_eq!(results[2].display.as_deref(), Some("x = 5"));
    assert_eq!(results[3].display.as_deref(), Some("y = 5"));
    // The other way round: the relation waits for an equation with a datum.
    let results = run(&["x = y", "x + y = 10", "x =", "y ="]);
    assert_eq!(results[0].error, None, "{:?}", results[0]);
    assert_eq!(results[1].display.as_deref(), Some("x + y = 10 ⇒ x = 5; y = 5"));
    assert_eq!(results[2].display.as_deref(), Some("x = 5"));
    assert_eq!(results[3].display.as_deref(), Some("y = 5"));
    let results = run(&["x = y", "y = 2·x"]);
    assert_eq!(results[1].display.as_deref(), Some("y = 2·x ⇒ x = 0; y = 0"));
    // A constant the evaluation knows is a datum: `π + π` and `2·π` alike.
    for data in ["x + y = π + π", "x + y = 2·π"] {
        let results = run(&["x = y", data, "x ="]);
        assert_eq!(results[1].error, None, "{data}: {:?}", results[1]);
        assert_eq!(results[2].display.as_deref(), Some("x = 3.142"), "{data}");
    }
}

#[test]
fn an_equation_of_one_unknown_completes_a_waiting_system() {
    let results = run(&["x + y = 10", "2·x = 4", "y ="]);
    assert_eq!(results[0].error, None, "{:?}", results[0]);
    assert_eq!(results[1].display.as_deref(), Some("2·x = 4 ⇒ x = 2; y = 8"));
    assert_eq!(results[2].display.as_deref(), Some("y = 8"));
    // One that does not complete its system is solved alone, and the system waits on.
    let results = run(&["x + y + z = 6", "x = 1", "y − z = 1", "z ="]);
    assert_eq!(results[1].kind, RegionKind::Definition);
    assert_eq!(results[2].display.as_deref(), Some("y − z = 1 ⇒ y = 3; z = 2"));
    assert_eq!(results[3].display.as_deref(), Some("z = 2"));
    // Once it has joined, the system's outcome is its own: `0·x + y = 1` and `2·y = 4`
    // contradict each other, and `y` stays unknown.
    let results = run(&["0·x + y = 1", "2·y = 4", "y ="]);
    for r in &results[..2] {
        assert_eq!(r.error, Some(CalcError::Inconsistent(vec!["x".into(), "y".into()])), "{r:?}");
    }
    assert_eq!(results[2].error, Some(CalcError::UnknownName("y".into())));
}

#[test]
fn a_waiting_equation_keeps_the_values_it_was_written_with() {
    let results = run(&["d := 10", "x + y = d", "d := 20", "x − y = 2", "x =", "y ="]);
    assert_eq!(results[3].display.as_deref(), Some("x − y = 2 ⇒ x = 6; y = 4"));
    assert_eq!(results[4].display.as_deref(), Some("x = 6"));
    assert_eq!(results[5].display.as_deref(), Some("y = 4"));
    // A user function redefined in between: the waiting equation keeps the one it called.
    let results = run(&["f(t) = 2·t", "f(x) + y = 10", "f(t) = 3·t", "x − y = 2"]);
    assert_eq!(results[3].display.as_deref(), Some("x − y = 2 ⇒ x = 4; y = 2"));
    // An element of a vector read by its subscript keeps the vector of where it was read.
    let results = run(&["r := [1; 2]", "x + y = r_1 + 1", "r := [3; 4]", "x − y = 0"]);
    assert_eq!(results[3].display.as_deref(), Some("x − y = 0 ⇒ x = 1; y = 1"));
    // Nor does a later parameter spelled like the element.
    let results = run(&["r := [1; 2]", "x + y = r_1 + 1", "r_1 := 9", "x − y = 0"]);
    assert_eq!(results[3].display.as_deref(), Some("x − y = 0 ⇒ x = 1; y = 1"));
    // A parameter whose redefinition failed is an unknown only where it was read without a value.
    let results = run(&["p_val := 2", "x + y = p_val", "p_val := 1 m + 1 s", "x + y = p_val + 1", "x − y = 0"]);
    assert_eq!(results[4].error, None, "{:?}", results[4]);
    assert_eq!(results[4].display.as_deref(), Some("x − y = 0 ⇒ x = 1; y = 1; p_val = 1"));
}

#[test]
fn a_function_is_opened_with_its_arguments_where_they_belong() {
    // A parameter shadowed by the variable of a sum keeps its argument out of it.
    let results = run(&["f(i, t) = ∑_(i=1)^2▒t", "f(10, x) + y = 10", "x − y = 2"]);
    assert_eq!(results[2].display.as_deref(), Some("x − y = 2 ⇒ x = 4; y = 2"));
    // An argument named like the variable of a sum is not captured by it.
    let results = run(&["f(t) = ∑_(j=1)^2▒t", "f(j) + y = 10", "j − y = 2"]);
    assert_eq!(results[2].display.as_deref(), Some("j − y = 2 ⇒ j = 4; y = 2"));
    // The new name of the sum's variable is one the operand does not use already (`j′`).
    let results = run(&["j′ := 10", "f(t) = ∑_(j=1)^2▒(t + j′)", "f(j) + y = 30", "j − y = 2"]);
    assert_eq!(results[3].display.as_deref(), Some("j − y = 2 ⇒ j = 4; y = 2"));
    // A parameter spelled like an element (`r_j`) is the parameter, not renamed with the variable.
    let results = run(&["r := [1; 2]", "r_j := 10", "f(t) = ∑_(j=1)^2▒(t + r_j)", "f(j) + y = 30", "j − y = 2"]);
    assert_eq!(results[4].display.as_deref(), Some("j − y = 2 ⇒ j = 4; y = 2"));
}

#[test]
fn a_large_constant_term_does_not_hide_the_coefficients() {
    let results = run(&["x + y = 1e20", "x − y = 0", "x ="]);
    assert_eq!(results[1].error, None, "{:?}", results[1]);
    assert!(!results[1].numeric);
    let mut sheet = Worksheet::new(Options::default());
    sheet.eval_statement("x + y = 1e20");
    sheet.eval_statement("x − y = 0");
    let x = sheet.scope().get("x").and_then(Value::scalar).expect("x");
    let y = sheet.scope().get("y").and_then(Value::scalar).expect("y");
    assert!(approx(x.value, 5e19) && approx(y.value, 5e19), "{x:?} {y:?}");
}

#[test]
fn inconsistent_equations_are_an_error_on_each_and_define_nothing() {
    let results = run(&["x + y = 1", "x + y = 2", "x ="]);
    for r in &results[..2] {
        assert_eq!(r.error, Some(CalcError::Inconsistent(vec!["x".into(), "y".into()])), "{r:?}");
    }
    assert!(results[0].error.as_ref().is_some_and(|e| e.to_string().contains("contradict")));
    assert_eq!(results[2].error, Some(CalcError::UnknownName("x".into())));
    // Fewer equations than unknowns already contradicting each other: an error on both.
    let results = run(&["x + y + z = 1", "x + y + z = 2"]);
    for r in &results {
        assert_eq!(r.error, Some(CalcError::Inconsistent(vec!["x".into(), "y".into(), "z".into()])), "{r:?}");
    }
    // A sum's variable wins over a parameter of its name the equation captured (`i := 10`).
    let results = run(&["i := 10", "(∑_(i=1)^2▒(i·x)) + y + z + i = 16", "i := 20", "20·x + y + z = 7", "y − z = 0", "x =", "y ="]);
    assert_eq!(results[4].error, None, "{:?}", results[4]);
    let mut sheet = Worksheet::new(Options::default());
    for text in ["i := 10", "(∑_(i=1)^2▒(i·x)) + y + z + i = 16", "i := 20", "20·x + y + z = 7", "y − z = 0"] {
        sheet.eval_statement(text);
    }
    let x = sheet.scope().get("x").and_then(Value::scalar).expect("x");
    let y = sheet.scope().get("y").and_then(Value::scalar).expect("y");
    assert!(approx(x.value, 1.0 / 17.0) && approx(y.value, 99.0 / 34.0), "{x:?} {y:?}");
    // A sum with constant limits is read term by term (`2·x`).
    let results = run(&["(∑_(i=1)^2▒x) + y + z = 1", "(∑_(i=1)^2▒x) + y + z = 2"]);
    for r in &results {
        assert_eq!(r.error, Some(CalcError::Inconsistent(vec!["x".into(), "y".into(), "z".into()])), "{r:?}");
    }
    // Dependent equations say so and wait for one more.
    let mut sheet = Worksheet::new(Options::default());
    sheet.eval_statement("x + y = 1");
    let second = sheet.eval_statement("2·x + 2·y = 2");
    assert_eq!(second.error, Some(CalcError::Dependent(vec!["x".into(), "y".into()])));
    assert!(second.error.as_ref().is_some_and(|e| e.to_string().contains("not independent")));
    // With nothing after them, they stay underdetermined.
    let results = run(&["x + y = 1", "2·x + 2·y = 2"]);
    assert!(matches!(results[1].error, Some(CalcError::Underdetermined(_))), "{:?}", results[1].error);
}

#[test]
fn more_equations_than_unknowns_are_reported_on_each() {
    let results = run(&["x + y = 1", "2·x + 2·y = 2", "x − y = 0", "x ="]);
    let over = CalcError::Overdetermined { unknowns: vec!["x".into(), "y".into()], equations: 3 };
    for r in &results[..3] {
        assert_eq!(r.error.as_ref(), Some(&over), "{r:?}");
    }
    assert!(over.to_string().starts_with("overdetermined"));
    assert_eq!(results[3].error, Some(CalcError::UnknownName("x".into())));
    // An equation of one unknown after two dependent ones overdetermines them too.
    let results = run(&["x + y = 1", "2·x + 2·y = 2", "2·x = 1", "x =", "y ="]);
    for r in &results[..3] {
        assert_eq!(r.error.as_ref(), Some(&over), "{r:?}");
    }
    assert_eq!(results[3].error, Some(CalcError::UnknownName("x".into())));
    assert_eq!(results[4].error, Some(CalcError::UnknownName("y".into())));
    // Too many and contradicting: inconsistent.
    let results = run(&["x + y = 1", "2·x + 2·y = 2", "x + y = 3"]);
    assert!(matches!(results[2].error, Some(CalcError::Inconsistent(_))), "{:?}", results[2].error);
}

#[test]
fn a_singular_nonlinear_system_defines_nothing() {
    let results = run(&["x^2 + y^2 = 25", "x^2 + y^2 = 25", "x =", "y ="]);
    for r in &results[..2] {
        assert!(matches!(r.error, Some(CalcError::Underdetermined(_))), "{r:?}");
    }
    assert_eq!(results[2].error, Some(CalcError::UnknownName("x".into())));
    assert_eq!(results[3].error, Some(CalcError::UnknownName("y".into())));
    let mut sheet = Worksheet::new(Options::default());
    sheet.eval_statement("x^2 + y^2 = 25");
    let second = sheet.eval_statement("x^2 + y^2 = 25");
    assert!(matches!(second.error, Some(CalcError::Dependent(_))), "{:?}", second.error);
    assert!(sheet.scope().get("x").is_none() && sheet.scope().get("y").is_none());
    // An equation flat at the solution (its derivative zero there) pins nothing down either.
    let results = run(&["x + y = 2.1", "(x + y − 2.1)^2 = 0", "x ="]);
    assert!(matches!(results[1].error, Some(CalcError::Underdetermined(_))), "{:?}", results[1].error);
    assert_eq!(results[2].error, Some(CalcError::UnknownName("x".into())));
    // At the edge of an equation's domain, read from the side where it is defined, the two
    // equations still say the same: a family, nothing is defined.
    let results = run(&["x + y = 2.1", "sqrt(x + y − 2.1) = 0", "x ="]);
    assert!(matches!(results[1].error, Some(CalcError::Underdetermined(_))), "{:?}", results[1].error);
    assert_eq!(results[2].error, Some(CalcError::UnknownName("x".into())));
    let results = run(&["x − y = 2.1", "sqrt(x − y − 2.1) = 0", "x ="]);
    assert!(matches!(results[1].error, Some(CalcError::Underdetermined(_))), "{:?}", results[1].error);
    assert_eq!(results[2].error, Some(CalcError::UnknownName("x".into())));
    // Flat at the edge, read from one side (it moves by h·√h for a step h of x, not at all for
    // one of y): every x ≥ 1 with y = 2.1 − x is a solution, nothing is defined.
    let results = run(&["x + y = 2.1", "sqrt(x − 1)·(x + y − 2.1) = 0", "x =", "y ="]);
    for r in &results[..2] {
        assert!(matches!(r.error, Some(CalcError::Underdetermined(_))), "{r:?}");
    }
    assert_eq!(results[2].error, Some(CalcError::UnknownName("x".into())));
    assert_eq!(results[3].error, Some(CalcError::UnknownName("y".into())));
}

#[test]
fn a_unique_root_at_the_edge_of_a_domain_is_kept() {
    // Only x = 1, y = 1.1 for 1 ≤ x < 1.5; the first equation's slope is infinite there.
    let results = run(&["sqrt(x − 1) + y = 1.1", "x + y = 2.1; x < 1.5", "x =", "y ="]);
    assert_eq!(results[1].error, None, "{:?}", results[1]);
    assert!(results[1].numeric);
    assert!(approx(value(&results[2]).value, 1.0), "{:?}", results[2]);
    assert!(approx(value(&results[3]).value, 1.1), "{:?}", results[3]);
    // Both equations steep in x: their combinations still pin down x = 1, y = 1.1.
    let results = run(&["sqrt(x − 1) + y = 1.1", "sqrt(x − 1) + 2·y = 2.2", "x =", "y ="]);
    assert_eq!(results[1].error, None, "{:?}", results[1]);
    assert!(approx(value(&results[2]).value, 1.0), "{:?}", results[2]);
    assert!(approx(value(&results[3]).value, 1.1), "{:?}", results[3]);
    // A finite slope from the one side where the equation is defined.
    let results = run(&["sqrt(x − 1)^2 + y = 1.1", "x + 2·y = 3.2", "x =", "y ="]);
    assert_eq!(results[1].error, None, "{:?}", results[1]);
    assert!(approx(value(&results[2]).value, 1.0), "{:?}", results[2]);
    assert!(approx(value(&results[3]).value, 1.1), "{:?}", results[3]);
}

#[test]
fn a_regular_root_close_to_singular_is_kept() {
    // The Jacobian's determinant is −2·10⁻⁵: small, but the root is regular.
    let results = run(&["x + y = 2.1", "x + y + 1e-5·(x^2 − 1) = 2.1; x > 0"]);
    assert_eq!(results[1].error, None, "{:?}", results[1]);
    assert_eq!(results[1].display.as_deref(), Some("x + y + 1e-5·(x^2 − 1) = 2.1; x > 0 ⇒ x = 1; y = 1.1"));
    // Full rank with coefficients of very different sizes (a force in N and a length in m).
    let results = run(&["F·x = 12 kN·m", "F − 3 kN/m·x + 1e-3 kN/m^2·x^2 = 0 kN; x > 0", "x ="]);
    assert_eq!(results[1].error, None, "{:?}", results[1]);
    assert!(results[1].numeric);
}

#[test]
fn a_singular_root_does_not_stop_the_search_for_a_regular_one() {
    // `(1, 1.1)` is a double root, where the equations say the same; `(3, -0.9)` is regular.
    let results = run(&["x + y = 2.1", "x + y + (x − 1)^2·(x − 3) = 2.1"]);
    assert_eq!(results[1].error, None, "{:?}", results[1]);
    assert_eq!(results[1].display.as_deref(), Some("x + y + (x − 1)^2·(x − 3) = 2.1 ⇒ x = 3; y = -0.9"));
    let results = run(&["x + y = 2.1", "x + y + (x − 1)^2·(x − 3) = 2.1; x > 2"]);
    assert_eq!(results[1].display.as_deref(), Some("x + y + (x − 1)^2·(x − 3) = 2.1; x > 2 ⇒ x = 3; y = -0.9"));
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
    // Dimensions that only both equations together settle (x³ and y² of a length).
    let results = run(&["x·y = 12 m^5", "x/y = 3 m; x > 0", "x =", "y ="]);
    assert_eq!(results[1].error, None, "{:?}", results[1]);
    assert_eq!(results[2].display.as_deref(), Some("x = 6 m³"));
    assert_eq!(results[3].display.as_deref(), Some("y = 2 m²"));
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
}

#[test]
fn too_large_systems_and_exploding_functions_are_errors() {
    // Eight equations of eight unknowns that wait (they are not independent), then a ninth:
    // the system is too large, on every equation of it.
    let sum = (1..=8).map(|k| format!("x_{k}")).collect::<Vec<_>>().join(" + ") + " = 1";
    let mut many = vec![sum.as_str(); 8];
    many.push("x_1 − x_2 = 3");
    let mut sheet = Worksheet::new(Options::default());
    let waiting: Vec<RegionResult> = many.iter().take(8).map(|s| sheet.eval_statement(s)).collect();
    assert!(matches!(waiting[6].error, Some(CalcError::Pending { .. })), "{:?}", waiting[6].error);
    assert!(matches!(waiting[7].error, Some(CalcError::Dependent(_))), "{:?}", waiting[7].error);
    let results = run(&many);
    assert_eq!(results.len(), 9);
    for r in &results {
        assert_eq!(r.error, Some(CalcError::SystemTooLarge { limit: 8 }), "{r:?}");
        assert!(r.value.is_none());
    }
    // A function whose calls multiply when opened: an error, and the sheet goes on.
    let body = ["f(t)"; 8].join(" + ");
    let def = format!("f(t) = {body}");
    let results = run(&[&def, "f(x) + y = 1", "x − y = 0", "a = 2", "a ="]);
    assert_eq!(results[1].error, Some(CalcError::TooMuchWork), "{:?}", results[1]);
    assert_eq!(results[4].display.as_deref(), Some("a = 2"));
    // An equation of one unknown joining a system already as large as allowed: too large, on
    // all of them, before anything is worked out (the function is never opened).
    let mut nine = vec![sum.as_str(); 8];
    nine.push("f(x_1) + 1 = 2");
    let mut with_f = vec![def.as_str()];
    with_f.extend(nine.iter().copied());
    with_f.extend(["a = 2", "a ="]);
    let results = run(&with_f);
    for r in &results[1..10] {
        assert_eq!(r.error, Some(CalcError::SystemTooLarge { limit: 8 }), "{r:?}");
    }
    assert_eq!(results[11].display.as_deref(), Some("a = 2"));
    let mut nine = vec![sum.as_str(); 8];
    nine.push("2·x_1 = 2");
    nine.push("x_1 =");
    let results = run(&nine);
    for r in &results[..9] {
        assert_eq!(r.error, Some(CalcError::SystemTooLarge { limit: 8 }), "{r:?}");
    }
    assert_eq!(results[9].error, Some(CalcError::UnknownName("x_1".into())));
    // Also when the equation has one unknown and completes a waiting system.
    let results = run(&[&def, "x + y = 10", "f(x) + 1 = 2", "a = 2", "a ="]);
    assert_eq!(results[2].error, Some(CalcError::TooMuchWork), "{:?}", results[2]);
    assert_eq!(results[4].display.as_deref(), Some("a = 2"));
}

#[test]
fn non_finite_and_singular_systems_are_errors() {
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
    // A full list still lets a waiting system be completed, which frees its place.
    let mut statements: Vec<String> = (0..64).map(|k| format!("a_{k} + b_{k} = 10")).collect();
    statements.push("a_0 − b_0 = 2".to_string());
    statements.push("c + d = 1".to_string());
    let refs: Vec<&str> = statements.iter().map(String::as_str).collect();
    let mut sheet = Worksheet::new(Options::default());
    let results: Vec<RegionResult> = refs.iter().map(|s| sheet.eval_statement(s)).collect();
    assert_eq!(results[64].display.as_deref(), Some("a_0 − b_0 = 2 ⇒ a_0 = 6; b_0 = 4"));
    assert!(matches!(results[65].error, Some(CalcError::Pending { .. })), "{:?}", results[65].error);
    // A dependent system put back on a full list stays out of it.
    let mut statements: Vec<String> = (0..64).map(|k| format!("a_{k} + b_{k} = 10")).collect();
    statements.push("a_0 + b_0 = 10".to_string());
    let refs: Vec<&str> = statements.iter().map(String::as_str).collect();
    let mut sheet = Worksheet::new(Options::default());
    let results: Vec<RegionResult> = refs.iter().map(|s| sheet.eval_statement(s)).collect();
    assert!(matches!(results[64].error, Some(CalcError::Underdetermined(_))), "{:?}", results[64].error);
    assert_eq!(sheet.finish().len(), 64);
    // Relations of names alone filling the list give their places to equations with data.
    let mut statements: Vec<String> = (0..64).map(|k| format!("u_{k} = v_{k}")).collect();
    statements.extend(["x + y = 10".to_string(), "x − y = 2".to_string()]);
    let refs: Vec<&str> = statements.iter().map(String::as_str).collect();
    let results = run(&refs);
    assert_eq!(results[65].display.as_deref(), Some("x − y = 2 ⇒ x = 6; y = 4"));
    assert!(matches!(results[0].error, Some(CalcError::Underdetermined(_))));
}
