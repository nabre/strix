use crate::*;

fn run(statements: &[&str]) -> Vec<RegionResult> {
    evaluate(statements, &Options::default())
}

/// The display text of the last statement.
fn last(statements: &[&str]) -> String {
    run(statements).pop().and_then(|r| r.display).unwrap_or_default()
}

fn last_error(statements: &[&str]) -> CalcError {
    run(statements).pop().and_then(|r| r.error).expect("an error")
}

fn approx(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-9 * a.abs().max(b.abs()).max(1.0)
}

const BEAM: [&str; 3] = ["L := 4.5 m", "q := 12 kN/m", "M := q*L^2/8"];

fn beam(last_statement: &str) -> String {
    let mut s = BEAM.to_vec();
    s.push(last_statement);
    last(&s)
}

#[test]
fn beam_example_from_the_design() {
    let results = run(&["L := 4.5 m", "q := 12 kN/m", "M := q*L^2/8", "M = kN*m"]);
    assert_eq!(results.len(), 4);
    for r in &results[..3] {
        assert_eq!(r.kind, RegionKind::Definition);
        assert_eq!(r.display, None);
        assert_eq!(r.error, None);
    }
    assert_eq!(results[0].name.as_deref(), Some("L"));
    assert!(approx(results[2].value.clone().unwrap().scalar().unwrap().value, 30375.0));
    assert_eq!(results[3].kind, RegionKind::Evaluation);
    assert_eq!(results[3].display.as_deref(), Some("M = 30.375 kN·m"));
}

#[test]
fn requested_unit_variants() {
    assert_eq!(beam("M = 30.4 kN*m"), "M = 30.375 kN·m");
    assert_eq!(beam("M = kN·m"), "M = 30.375 kN·m");
    assert_eq!(beam("M = kN m"), "M = 30.375 kN·m");
    assert_eq!(beam("M = 99 kN*m"), "M = 30.375 kN·m");
    assert_eq!(beam("q = kN/m"), "q = 12 kN/m");
    assert_eq!(beam("L = mm"), "L = 4500 mm");
    assert_eq!(beam("L^2 = m^2"), "L^2 = 20.25 m²");
}

#[test]
fn automatic_units_prefer_coherent_si() {
    assert_eq!(last(&["0.004 N ="]), "0.004 N = 4 mN");
    assert_eq!(last(&["0 Pa ="]), "0 Pa = 0 Pa");
    assert_eq!(last(&["1e15 W ="]), "1e15 W = 1000000 GW");
    // Torque has the dimension of energy: J unless N·m is asked for. Named units get an
    // engineering prefix (kN, MPa, kJ); lengths and base units stay unprefixed.
    // A force times a length reads as written: a moment in kN·m, not kJ.
    assert_eq!(beam("M ="), "M = 30.375 kN·m");
    assert_eq!(beam("q ="), "q = 12 kN/m");
    assert_eq!(beam("L*q ="), "L*q = 54 kN");
    assert_eq!(last(&["1/2 m ="]), "1/2 m = 0.5 m^-1");
    assert_eq!(last(&["5 kg/m ="]), "5 kg/m = 5 kg·m^-1");
    assert_eq!(last(&["3 m/s / 2 s ="]), "3 m/s / 2 s = 1.5 m/s²");
    assert_eq!(last(&["2 MPa ="]), "2 MPa = 2 MPa");
    assert_eq!(last(&["3 =",]), "3 = 3");
}

#[test]
fn unit_conversions() {
    assert_eq!(last(&["1 km + 3 m ="]), "1 km + 3 m = 1003 m");
    assert_eq!(last(&["1 h = s"]), "1 h = 3600 s");
    assert_eq!(last(&["100 % ="]), "100 % = 100 %");
    assert_eq!(last(&["100 % = 1"]), "100 % = 100 %");
    assert_eq!(last(&["2 kN/(4 m^2) ="]), "2 kN/(4 m^2) = 0.5 kN/m²");
    assert_eq!(last(&["2 kN/(4 m^2) = Pa"]), "2 kN/(4 m^2) = 500 Pa");
    assert_eq!(last(&["1 kWh = J"]), "1 kWh = 3600000 J");
    assert_eq!(last(&["1 bar = kPa"]), "1 bar = 100 kPa");
    assert_eq!(last(&["1 t = kg"]), "1 t = 1000 kg");
    assert_eq!(last(&["90 min = h"]), "90 min = 1.5 h");
    assert_eq!(last(&["2 L = cm³"]), "2 L = 2000 cm³");
    assert_eq!(last(&["180° ="]), "180° = 180°");
    assert_eq!(last(&["180° = rad"]), "180° = 3.142 rad");
    assert_eq!(last(&["π rad = °"]), "π rad = 180°");
    assert_eq!(last(&["0.25 = %"]), "0.25 = 25 %");
    assert_eq!(last(&["1 µm = nm"]), "1 µm = 1000 nm");
    assert_eq!(last(&["1 GPa = MPa"]), "1 GPa = 1000 MPa");
    assert_eq!(last(&["5 V * 2 A = W"]), "5 V * 2 A = 10 W");
    assert_eq!(last(&["10 V / 2 A = Ω"]), "10 V / 2 A = 5 Ω");
    assert_eq!(last(&["10 kohm = Ω"]), "10 kohm = 10000 Ω");
    assert_eq!(last(&["1 kHz = Hz"]), "1 kHz = 1000 Hz");
    assert_eq!(last(&["1 mg = kg"]), "1 mg = 1·10^-6 kg");
    assert_eq!(last(&["2 m * 3 m * 4 m ="]), "2 m * 3 m * 4 m = 24 m³");
}

#[test]
fn unit_table() {
    assert_eq!(unit("kN"), Some(Quantity::new(1000.0, unit("N").unwrap().dim)));
    assert!(unit("kg").is_some());
    assert!(unit("min").is_some_and(|q| q.value == 60.0));
    assert!(unit("mol").is_some_and(|q| q.value == 1.0));
    assert!(unit("cd").is_some_and(|q| q.value == 1.0));
    // Prefixes only on units that take them.
    assert_eq!(unit("kkg"), None);
    assert_eq!(unit("mkg"), None);
    assert_eq!(unit("kmin"), None);
    assert_eq!(unit("kh"), None);
    assert_eq!(unit("k°"), None);
    assert_eq!(unit("xyz"), None);
    assert!(unit("μs").is_some()); // Greek mu
    assert!(unit("us").is_some());
}

#[test]
fn dimensions_and_powers() {
    assert_eq!(last(&["sqrt(9 m^2) ="]), "sqrt(9 m^2) = 3 m");
    assert_eq!(last(&["√16 ="]), "√16 = 4");
    assert_eq!(last(&["√(16 m²) ="]), "√(16 m²) = 4 m");
    assert!(matches!(last_error(&["sqrt(4 m) ="]), CalcError::FractionalDimension { .. }));
    assert_eq!(last_error(&["sqrt(4 m) ="]).to_string(), "cannot take this power of m: the unit would get a fractional exponent");
    assert!(matches!(last_error(&["2^(3 m) ="]), CalcError::ExponentNotDimensionless { .. }));
    assert_eq!(last_error(&["m^100*m^100 ="]), CalcError::DimensionOverflow);
    assert_eq!(last_error(&["m^200 ="]), CalcError::DimensionOverflow);
    assert_eq!(last_error(&["sqrt(-1) ="]), CalcError::NotReal);
    assert_eq!(Dim::NONE.try_pow(0.5), Ok(Dim::NONE));
    let m = Dim::new([1, 0, 0, 0, 0, 0, 0]);
    assert_eq!(m.try_mul(m).unwrap().exponents()[0], 2);
    assert_eq!(Dim::new([127, 0, 0, 0, 0, 0, 0]).try_mul(m), Err(CalcError::DimensionOverflow));
    assert_eq!(Dim::new([-128, 0, 0, 0, 0, 0, 0]).try_div(m), Err(CalcError::DimensionOverflow));
}

#[test]
fn errors() {
    let r = run(&["2 m + 3 s ="]).pop().unwrap();
    assert_eq!(r.kind, RegionKind::Evaluation);
    assert_eq!(r.display.as_deref(), Some("2 m + 3 s = ⚠"));
    assert_eq!(r.error.unwrap().to_string(), "cannot add m and s");
    assert_eq!(last_error(&["2 m - 3 ="]).to_string(), "cannot subtract m and a number");

    assert_eq!(last_error(&["x_unknown + 1 ="]), CalcError::UnknownName("x_unknown".into()));
    assert_eq!(last_error(&["x_unknown + 1 ="]).to_string(), "unknown name x_unknown");

    // Use before definition.
    let results = run(&["b =", "b := 2"]);
    assert_eq!(results[0].error, Some(CalcError::UnknownName("b".into())));
    assert_eq!(results[0].display.as_deref(), Some("b = ⚠"));
    assert_eq!(results[1].error, None);
}

#[test]
fn errors_wrong_unit_and_arithmetic() {
    // Wrong requested unit: the unit is kept next to the warning.
    let r = run(&["L := 4.5 m", "L = N"]).pop().unwrap();
    assert_eq!(r.error.as_ref().unwrap().to_string(), "result is in m, not N");
    assert_eq!(r.display.as_deref(), Some("L = ⚠ N"));

    assert_eq!(last_error(&["1/0 ="]), CalcError::DivisionByZero);
    assert_eq!(last_error(&["0^-1 ="]), CalcError::DivisionByZero);
    assert_eq!(last_error(&["1 m/(2 m - 2 m) ="]), CalcError::DivisionByZero);
    assert_eq!(last_error(&["1e308*1e308 ="]), CalcError::Overflow);
    assert_eq!(last_error(&["1e999 ="]), CalcError::Overflow);
    assert_eq!(last_error(&["10^10^10 ="]), CalcError::Overflow);
    assert_eq!(last_error(&["ln(0) ="]), CalcError::Domain { function: "ln".into() });
    assert_eq!(last_error(&["asin(2) ="]), CalcError::Domain { function: "asin".into() });
    assert!(matches!(last_error(&["sin(2 m) ="]), CalcError::NeedsDimensionless { .. }));
    assert!(matches!(last_error(&["sin(1, 2) ="]), CalcError::Arity { .. }));
    assert!(matches!(last_error(&["max() ="]), CalcError::Arity { .. }));
    assert_eq!(last_error(&["max(1 m, 2 s) ="]).to_string(), "cannot compare m and s");
}

#[test]
fn errors_syntax_and_definitions() {
    assert_eq!(last_error(&["sin x ="]), CalcError::FunctionNeedsArguments("sin".into()));
    assert_eq!(last_error(&["2 3 ="]), CalcError::Syntax { pos: 3, message: "unexpected number".into() });
    assert!(matches!(last_error(&["(2 ="]), CalcError::Syntax { .. }));
    assert!(matches!(last_error(&["2 + ="]), CalcError::Syntax { .. }));
    assert_eq!(last_error(&["x := 2 = = "]), CalcError::Syntax { pos: 8, message: "a statement takes one := and at most one = after it".into() });
    assert!(matches!(last_error(&["x := := 2"]), CalcError::Syntax { .. }));
    assert!(matches!(last_error(&["2 $ 3 ="]), CalcError::Syntax { pos: 3, .. }));
    assert_eq!(last_error(&["1 = kN"]).to_string(), "result is in a number, not kN");
    assert_eq!(last_error(&["sin := 3"]), CalcError::BadDefinition("sin is a function and cannot be redefined".into()));
    assert!(matches!(last_error(&["2 x := 3"]), CalcError::Syntax { .. }));
    // An error never stops later regions.
    let results = run(&["a := 2 m + 1 s", "c := 5", "c ="]);
    assert!(results[0].error.is_some());
    assert_eq!(results[2].display.as_deref(), Some("c = 5"));
}

#[test]
fn define_and_show() {
    let mut s = BEAM.to_vec();
    s.extend(["W := 243 cm^3", "σ := M/W =", "σ = MPa", "τ := M/W = MPa"]);
    let results = run(&s);
    let show = &results[4];
    assert_eq!(show.kind, RegionKind::DefineAndShow);
    assert_eq!(show.name.as_deref(), Some("σ"));
    assert_eq!(show.display.as_deref(), Some("σ := M/W = 125 MPa"));
    assert_eq!(results[5].display.as_deref(), Some("σ = 125 MPa"));
    assert_eq!(results[6].display.as_deref(), Some("τ := M/W = 125 MPa"));
    // A wrong display unit still defines the name.
    let results = run(&["a := 3 m = N", "a = m"]);
    assert!(results[0].error.is_some());
    assert_eq!(results[0].display.as_deref(), Some("a := 3 m = ⚠ N"));
    assert_eq!(results[1].display.as_deref(), Some("a = 3 m"));
    // ≔ is the same as :=.
    assert_eq!(last(&["x ≔ 2 m =", "x ="]), "x = 2 m");
}

#[test]
fn redefinition_semantics() {
    let results = run(&["a := 2", "b := a*3", "a := 5", "a =", "b ="]);
    assert_eq!(results[3].display.as_deref(), Some("a = 5"));
    assert_eq!(results[4].display.as_deref(), Some("b = 6"));
    // A failed redefinition undefines the name, and so do names depending on it.
    let results = run(&["a := 2", "a := 2 m + 1 s", "a =", "b := a + 1", "b ="]);
    assert_eq!(results[2].error, Some(CalcError::UnknownName("a".into())));
    assert!(results[3].error.is_some());
    assert_eq!(results[4].error, Some(CalcError::UnknownName("b".into())));
    // A parameter wins over a unit and a constant, except right after a number, where a unit
    // name is the unit (`2 m` is two metres; `2·m` multiplies by the parameter).
    assert_eq!(last(&["m := 3", "2·m ="]), "2·m = 6");
    assert_eq!(last(&["m := 3", "2 m ="]), "2 m = 2 m");
    assert_eq!(last(&["m := 3", "m*2 ="]), "m*2 = 6");
    assert_eq!(last(&["g := 2", "g ="]), "g = 2");
    assert_eq!(last(&["m := 3", "1 km = m"]), "1 km = 1000 m"); // display units are units only
    let mut sheet = Worksheet::new(Options::default());
    sheet.eval_statement("x := 1");
    sheet.eval_statement("y := 2");
    sheet.eval_statement("x := 3");
    let names: Vec<_> = sheet.scope().iter().map(|(n, v)| (n.to_string(), v.scalar().unwrap().value)).collect();
    assert_eq!(names, vec![("x".to_string(), 3.0), ("y".to_string(), 2.0)]);
}

#[test]
fn decimal_comma() {
    let opts = Options { decimal_comma: true, ..Options::default() };
    let results = evaluate(&["x := 1,5 m", "y := max(x; 2 m)", "y =", "x*3 =", "2,5e3 ="], &opts);
    assert!(results.iter().all(|r| r.error.is_none()), "{results:?}");
    assert_eq!(results[2].display.as_deref(), Some("y = 2 m"));
    assert_eq!(results[3].display.as_deref(), Some("x*3 = 4,5 m"));
    assert_eq!(results[4].display.as_deref(), Some("2,5e3 = 2500"));
    let results = evaluate(&["z := 1234567890,5", "z ="], &opts);
    assert_eq!(results[1].display.as_deref(), Some("z = 1,235·10^9"));
    // Re-evaluating the comma output is stable.
    let again = evaluate(&["z := 1234567890,5", "z = 1,235·10^9"], &opts);
    assert_eq!(again[1].display, results[1].display);
    // Without decimal comma, `,` separates arguments.
    assert_eq!(last(&["max(1, 5) ="]), "max(1, 5) = 5");
}

#[test]
fn greek_names_and_subscripts() {
    let results = run(&["σ_max := 250 MPa", "f_ck := 30 MPa", "σ_max/f_ck =", "α := 30°", "sin(α) =", "2π =", "γ_1 := 2", "γ_1^2 ="]);
    assert!(results.iter().all(|r| r.error.is_none()), "{results:?}");
    assert_eq!(results[2].display.as_deref(), Some("σ_max/f_ck = 8.333"));
    assert_eq!(results[4].display.as_deref(), Some("sin(α) = 0.5"));
    assert_eq!(results[5].display.as_deref(), Some("2π = 6.283"));
    assert_eq!(results[7].display.as_deref(), Some("γ_1^2 = 4"));
    assert_eq!(last(&["g = m/s²"]), "g = 9.807 m/s²");
    assert_eq!(last(&["pi*e ="]), "pi*e = 8.54");
}

/// A subscript listing indices, `q_(1,2)`, is part of the name (a trapezoidal load's ends), with
/// or without decimal comma (`y_(i+1)`, a table's row, is not: `table_rows_are_read_by_subscript`).
#[test]
fn subscripts_listing_indices_are_names() {
    assert_eq!(last(&["q_(1,1) = 2 kN/m", "q_(1,2) = 5 kN/m", "(q_(1,2) - q_(1,1))·(4 m)/2 ="]), "(q_(1,2) - q_(1,1))·(4 m)/2 = 6 kN");
    let comma = Options { decimal_comma: true, ..Options::default() };
    let r = evaluate(&["q_(1,2) = 2,5 kN/m", "2·q_(1,2) ="], &comma);
    assert_eq!(r.last().and_then(|r| r.display.clone()).as_deref(), Some("2·q_(1,2) = 5 kN/m"), "{r:?}");
}

#[test]
fn implicit_multiplication_precedence() {
    let q = |s: &str| run(&[s]).pop().unwrap().value.unwrap().scalar().unwrap();
    // Implicit multiplication binds tighter than `/`.
    assert!(approx(q("12 kN/m =").value, 12000.0));
    assert!(approx(q("2 kN/4 m^2 =").value, 500.0));
    assert!(approx(q("1/2 m =").value, 0.5));
    assert_eq!(q("1/2 m =").dim, Dim::new([-1, 0, 0, 0, 0, 0, 0]));
    assert!(approx(q("1/2*m =").value, 0.5));
    assert_eq!(q("1/2*m =").dim, Dim::new([1, 0, 0, 0, 0, 0, 0]));
    // Explicit operators are left to right.
    assert!(approx(q("6/2*3 =").value, 9.0));
    assert!(approx(q("6/2·3 =").value, 9.0));
    // Powers bind tightest and are right-associative; unary minus is looser than ^.
    assert!(approx(q("2^3^2 =").value, 512.0));
    assert!(approx(q("-2^2 =").value, -4.0));
    assert!(approx(q("2 m^2 =").value, 2.0));
    assert!(approx(q("10^-3 =").value, 1e-3));
    assert!(approx(q("2(3 + 4) =").value, 14.0));
    assert!(approx(q("3² =").value, 9.0));
    assert!(approx(q("2e-3 =").value, 0.002));
    assert!(approx(q("2 e =").value, 2.0 * std::f64::consts::E));
}

#[test]
fn not_calc_statements_are_left_alone() {
    for text in ["E = mc^2", "a + b", "∫ f dx = F", "", "x = y", "= 5", "a = b = c", "y = 2 x"] {
        let r = run(&[text]).pop().unwrap();
        assert_eq!(r.kind, RegionKind::NotCalc, "{text}");
        assert_eq!(r.display, None, "{text}");
        // An equation with several unknowns is left as written, and the report says why.
        assert!(matches!(r.error, None | Some(CalcError::Underdetermined(_) | CalcError::Syntax { .. })), "{text}: {:?}", r.error);
    }
    assert_eq!(run(&["E = mc^2"]).pop().unwrap().error, Some(CalcError::Underdetermined(vec!["E".into(), "mc".into()])));
}

#[test]
fn number_formatting() {
    let o = Options::default();
    let f = |v: f64| format_number(v, &o);
    // Auto: 3 decimals from 1 up, 3 significant digits below 1.
    assert_eq!(f(30.375), "30.375");
    assert_eq!(f(30.3754), "30.375");
    assert_eq!(f(1003.0), "1003");
    assert_eq!(f(123456.0), "123456");
    assert_eq!(f(0.5), "0.5");
    assert_eq!(f(0.0035), "0.0035");
    assert_eq!(f(0.123456), "0.123");
    // Half away from zero on the shortest form: 2.675 is 2.68, not 2.67.
    assert_eq!(format_number(2.675, &Options { digits: 2, ..o }), "2.68");
    assert_eq!(format_number(-2.675, &Options { digits: 2, ..o }), "-2.68");
    assert_eq!(f(0.0000123456), "1.235·10^-5");
    assert_eq!(f(0.000123456), "1.235·10^-4");
    assert_eq!(f(1.23e9), "1.23·10^9");
    assert_eq!(f(12345678.0), "1.235·10^7");
    assert_eq!(f(9999999.9), "9999999.9");
    assert_eq!(f(9999999.9996), "1·10^7");
    assert_eq!(f(-2.5), "-2.5");
    assert_eq!(f(-0.0), "0");
    assert_eq!(f(-0.0001), "-1·10^-4");
    assert_eq!(f(9.99996), "10");
    assert_eq!(f(f64::NAN), "⚠");
    // Trailing zeros, decimals, significant digits.
    assert_eq!(format_number(2.5, &Options { zeros: true, ..o }), "2.500");
    assert_eq!(format_number(1234.5, &Options { digits: 2, count: Count::Significant, ..o }), "1200");
    assert_eq!(format_number(9.99, &Options { digits: 1, count: Count::Decimals, zeros: true, ..o }), "10.0");
    assert_eq!(format_number(0.0001, &Options { digits: 2, count: Count::Decimals, ..o }), "0");
    assert_eq!(format_number(2.0 / 3.0, &Options { digits: 0, ..o }), "0.7");
    assert_eq!(format_number(2.0 / 3.0, &Options { digits: 0, count: Count::Decimals, ..o }), "1");
    assert_eq!(format_number(2.0 / 3.0, &Options { digits: 200, ..o }), "0.666666666666667");
    assert_eq!(format_number(1.5, &Options { decimal_comma: true, ..o }), "1,5");
}

#[test]
fn idempotent_round_trip() {
    let cases: &[&[&str]] = &[
        &["L := 4.5 m", "q := 12 kN/m", "M := q*L^2/8", "M = kN*m"],
        &["L := 4.5 m", "q := 12 kN/m", "M := q*L^2/8", "M ="],
        &["x := 3e12 m", "x ="],
        &["x := 3e-7 m", "x = mm"],
        &["x := -2.5 kN", "x ="],
        &["x := 1 m", "x = ⚠"],
        &["x := 1 m", "x = ⚠ mm"],
        &["x := 2 m", "1/x ="],
        &["x := 2 m", "x^4 ="],
        &["x := 5 kg/m", "x ="],
        &["x := 2 Hz", "x = 1/s"],
        &["x := 90°", "x = °"],
        &["x := 0.25", "x = %"],
        &["x := 3 m", "x = (m^2)^0.5"],
        &["x := 3 m^2", "x = m^2"],
        &["x := 1 N/m^2", "x = kN/(m·m)"],
        &["x := 2 m =", "x ="],
        &["2 m + 3 s ="],
        &["L := 4.5 m", "L = N"],
    ];
    for case in cases {
        let first = run(case);
        let shown = first.last().and_then(|r| r.display.clone()).expect("display");
        let mut again = case.to_vec();
        if let Some(last) = again.last_mut() {
            *last = &shown;
        }
        let second = run(&again);
        assert_eq!(second.last().and_then(|r| r.display.clone()), Some(shown.clone()), "case {case:?}");
        assert_eq!(second.last().map(|r| r.kind), first.last().map(|r| r.kind), "case {case:?}");
    }
}

#[test]
fn limits() {
    let long = format!("{} =", "1+".repeat(3000) + "1");
    assert_eq!(last_error(&[&long]), CalcError::TooLong { limit: MAX_INPUT_CHARS });
    let deep = format!("{}1{} =", "(".repeat(200), ")".repeat(200));
    assert_eq!(last_error(&[&deep]), CalcError::TooComplex);
    let ok = format!("{}1{}", "(".repeat(30), ")".repeat(30));
    assert_eq!(last(&[&format!("{ok} =")]), format!("{ok} = 1"));
    assert_eq!(last(&["5 min (2) ="]), "5 min (2) = 10"); // `min(` is the function
    assert_eq!(last(&["min(2 h, 90 min) = min"]), "min(2 h, 90 min) = 90 min");
    let many = format!("{} =", "1+".repeat(1000) + "1");
    assert_eq!(last_error(&[&many]), CalcError::TooComplex);
    let minus = format!("{}1 =", "-".repeat(1000));
    assert_eq!(last_error(&[&minus]), CalcError::TooComplex);
    let roots = format!("{}16 =", "√".repeat(1000));
    assert_eq!(last_error(&[&roots]), CalcError::TooComplex);
    let powers = format!("{}2 =", "2^".repeat(1000));
    assert_eq!(last_error(&[&powers]), CalcError::TooComplex);
    // Long non-calc text stays untouched without an error.
    let prose = "x".repeat(10_000);
    assert_eq!(
        run(&[&prose])[0],
        RegionResult { kind: RegionKind::NotCalc, name: None, value: None, display: None, error: None, steps: None, numeric: false }
    );
    // A too-long definition undefines its name.
    let long_def = format!("a := {}", "1+".repeat(3000) + "1");
    let results = run(&["a := 1", &long_def, "a ="]);
    assert_eq!(results[1].name.as_deref(), Some("a"));
    assert_eq!(results[2].error, Some(CalcError::UnknownName("a".into())));
}

/// xorshift64*: deterministic, dependency-free.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

#[test]
fn hostile_input_never_panics() {
    const PIECES: &[&str] = &[
        "1",
        "2.5",
        "0",
        "1e308",
        "1e-308",
        "10",
        "9e9",
        ",",
        ";",
        ".",
        "e",
        "E",
        "π",
        "pi",
        "g",
        "m",
        "kN",
        "MPa",
        "µm",
        "°",
        "%",
        "/",
        "*",
        "·",
        "×",
        "^",
        "²",
        "³",
        "¹",
        "(",
        ")",
        " ",
        "=",
        ":=",
        "≔",
        "⚠",
        "-",
        "−",
        "+",
        "sqrt(",
        "√",
        "ln(",
        "asin(",
        "max(",
        "round(",
        "x",
        "y",
        "σ_max",
        "_",
        "€",
        "\u{0}",
        "\u{FE0F}",
        "é",
        "∫",
        "10^10^10",
        "m^127",
        "m^-128",
        ":",
        "==",
        "kWh",
        "Ω",
        "deg",
        "1,5",
        "x :=",
        "y :=",
        "= kN*m",
        "= 1.2·10^9 m",
        "±",
        "+-",
        "unc(",
        "relunc(",
        "measure(",
        "2% cm",
    ];
    let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
    for round in 0..4000 {
        let opts = Options {
            digits: (round % 17) as u8,
            decimal_comma: round % 3 == 0,
            zeros: round % 2 == 0,
            count: [Count::Auto, Count::Decimals, Count::Significant][round % 3],
            steps: round % 2 == 1,
            layout: if round % 4 < 2 { Layout::Inline } else { Layout::Lines },
            uncertainty: crate::UncertaintyMode::Max,
            step: [None, Step::parse("0.05", StepMode::Up), Step::parse("5e-9", StepMode::Down), Step::parse("2e9", StepMode::Nearest)][round % 4],
        };
        let mut statements = Vec::new();
        for _ in 0..4 {
            let n = rng.below(24);
            let s: String = (0..n).map(|_| PIECES[rng.below(PIECES.len())]).collect();
            statements.push(s);
        }
        let refs: Vec<&str> = statements.iter().map(String::as_str).collect();
        for r in evaluate(&refs, &opts) {
            if let Some(e) = &r.error {
                assert!(!e.to_string().is_empty());
            }
        }
    }
    // Random bytes decoded lossily.
    for _ in 0..2000 {
        let n = rng.below(64);
        let bytes: Vec<u8> = (0..n).map(|_| rng.next() as u8).collect();
        let s = String::from_utf8_lossy(&bytes).into_owned();
        let _ = run(&[&s, &format!("{s} ="), &format!("x := {s}")]);
    }
    // Pathological shapes.
    let hostile = [
        "(".repeat(5000),
        format!("{}1{} =", "(".repeat(2000), ")".repeat(2000)),
        format!("{}1 =", "-".repeat(4000)),
        format!("{}2 =", "2^".repeat(2000)),
        format!("{}x =", "√".repeat(4000)),
        format!("{} =", "m²".repeat(2000)),
        format!("{} =", "m^127*".repeat(500) + "1"),
        format!("{} =", "9".repeat(4000)),
        format!("x := {}", "x+".repeat(2000) + "1"),
        "10^10^10^10 =".to_string(),
        "(1e308)^(1e308) =".to_string(),
        "1e-308/1e308 =".to_string(),
        "(-8)^(1/3) =".to_string(),
        "m^(1/3) =".to_string(),
        "m^1e300 =".to_string(),
        "round(1; 1e300) =".to_string(),
        "x".repeat(1_000_000) + " =",
        "= = = := := :=".to_string(),
        ":=".to_string(),
        "=".to_string(),
        "x := =".to_string(),
        "x :=".to_string(),
        "⚠ =".to_string(),
        "1 = ⚠ ⚠".to_string(),
        "1 = 2·10^".to_string(),
        "1 = -".to_string(),
        "1 = 1/".to_string(),
    ];
    for s in &hostile {
        let _ = run(&[s.as_str()]);
        let _ = evaluate(&[s.as_str()], &Options { digits: 255, decimal_comma: true, ..Options::default() });
    }
}

#[test]
fn every_statement_can_use_a_plain_equals_sign() {
    let r = run(&["L = 4.5 m", "q = 12 kN/m", "M = q*L^2/8", "M = kN*m", "W = 243 cm^3", "σ = M/W = MPa"]);
    for d in &r[..3] {
        assert_eq!(d.kind, RegionKind::Definition, "{d:?}");
        assert_eq!(d.display, None);
        assert_eq!(d.error, None);
    }
    assert_eq!(r[2].name.as_deref(), Some("M"));
    assert_eq!(r[3].display.as_deref(), Some("M = 30.375 kN·m"));
    assert_eq!(r[5].kind, RegionKind::DefineAndShow);
    assert_eq!(r[5].display.as_deref(), Some("σ = M/W = 125 MPa"));
    // `:=` still defines (and redefines).
    assert_eq!(last(&["x := 2 m", "x := 3 m", "x ="]), "x = 3 m");
    // A known name followed by a number is shown, not redefined: the number is refreshed.
    assert_eq!(last(&["L = 4.5 m", "L = 9 m"]), "L = 4.5 m");
}

#[test]
fn the_one_unknown_is_isolated_and_assigned() {
    let r = run(&["F = 10 N", "m = 4 kg", "F = m*a", "a = m/s^2"]);
    assert_eq!(r[2].kind, RegionKind::Solved);
    assert_eq!(r[2].name.as_deref(), Some("a"));
    assert_eq!(r[2].display.as_deref(), Some("F = m*a ⇒ a = 2.5 m/s²"));
    assert_eq!(r[3].display.as_deref(), Some("a = 2.5 m/s²"));
    // The unit after `⇒` is kept on the next calculation, the number refreshed.
    assert_eq!(last(&["F = 10 N", "m = 4 kg", "F = m*a ⇒ a = 7 mm/s^2"]), "F = m*a ⇒ a = 2500 mm/s²");
    // The unknown may sit on either side, under powers, roots and functions.
    assert_eq!(last(&["V = 8 m^3", "V = d^3"]), "V = d^3 ⇒ d = 2 m");
    assert_eq!(last(&["A = 50 cm^2", "A = π*r^2/4 ⇒ r = cm"]), "A = π*r^2/4 ⇒ r = 7.979 cm");
    assert_eq!(last(&["y = 2", "exp(k) = y"]), "exp(k) = y ⇒ k = 0.693");
    assert_eq!(last(&["12 kN = q*3 m"]), "12 kN = q*3 m ⇒ q = 4 kN/m");
    assert_eq!(last(&["h = 2 m", "v = sqrt(2*g*h) = m/s"]), "v = sqrt(2*g*h) = 6.263 m/s");
    // Several occurrences: degree 1–2 solved symbolically, higher degree numerically.
    assert_eq!(last(&["x^2 + x = 6"]), "x^2 + x = 6 ⇒ x = [-3; 2]");
    assert_eq!(last(&["x > 0", "x^2 + x = 6"]), "x^2 + x = 6 ⇒ x = 2");
    assert_eq!(last(&["A = 6 m^2", "x > 0", "x^2 + x*1 m = A"]), "x^2 + x*1 m = A ⇒ x = 2 m");
    assert_eq!(last(&["x^3 + x = 10"]), "x^3 + x = 10 ⇒ x = 2");
    assert_eq!(last(&["V = 10 m^3", "x^3 + x*1 m^2 = V"]), "x^3 + x*1 m^2 = V ⇒ x = 2 m");
    assert!(matches!(last_error(&["x^2 + 1 = 0"]), CalcError::NoSolution(_)));
    // A name that is also a unit is unknown when it stands alone: `m = 3 kg` defines m.
    assert_eq!(last(&["m = 3 kg", "m ="]), "m = 3 kg");
}

#[test]
fn equations_without_unknowns_are_checked() {
    let r = run(&["a = 2", "b = 3", "c = 5", "a + b = c", "a*b = c", "a + b = 6"]);
    assert_eq!(r[3].kind, RegionKind::Check);
    assert_eq!(r[3].error, None);
    assert_eq!(r[4].error.as_ref().map(ToString::to_string).as_deref(), Some("the two sides differ: 6 ≠ 5"));
    // A plain number after `=` with every name known is a result to refresh.
    assert_eq!(r[5].kind, RegionKind::Evaluation);
    assert_eq!(r[5].display.as_deref(), Some("a + b = 5"));
}

#[test]
fn sums_and_products_over_ranges() {
    assert_eq!(last(&["n = 4", "∑_(i=1)^n▒i^2 ="]), "∑_(i=1)^n▒i^2 = 30");
    assert_eq!(last(&["∏_(k=1)^5▒k ="]), "∏_(k=1)^5▒k = 120");
    assert_eq!(last(&["Σ_(i=1)^3▒(2 i m) ="]), "Σ_(i=1)^3▒(2 i m) = 12 m");
    assert_eq!(last(&["i = 1..5", "∑_i▒i ="]), "∑_i▒i = 15");
    assert_eq!(last(&["i = 1..5", "i ="]), "i = [1; 2; 3; 4; 5]");
    assert_eq!(last(&["∑_(i=3)^2▒i ="]), "∑_(i=3)^2▒i = 0");
    assert_eq!(last(&["F = [1; 2; 3] kN", "x = [1; 2; 3] m", "∑_(i=1)^3▒F[i]*x[i] = kN*m"]), "∑_(i=1)^3▒F[i]*x[i] = 14 kN·m");
    assert_eq!(last(&["F = [1; 2; 3] kN", "∑▒F ="]), "∑▒F = 6 kN");
    assert!(matches!(last_error(&["∑_(i=1)^1e9▒i ="]), CalcError::TooManyValues { .. }));
    assert!(matches!(last_error(&["∑_(i=1)^9999▒∑_(j=1)^9999▒1 ="]), CalcError::TooMuchWork));
    assert!(matches!(last_error(&["∑_(i=1)^2.5▒i ="]), CalcError::NotWhole { .. }));
    assert!(matches!(last_error(&["∑_(i=1)^(2 m)▒i ="]), CalcError::NeedsDimensionless { .. }));
}

#[test]
fn vectors_compute_element_by_element() {
    let f = |s: &str| last(&["F = [1; 2; 3] kN", s]);
    assert_eq!(f("F ="), "F = [1; 2; 3] kN");
    assert_eq!(f("F = N"), "F = [1000; 2000; 3000] N");
    assert_eq!(f("F = [9; 9] kN"), "F = [1; 2; 3] kN");
    assert_eq!(f("2 F ="), "2 F = [2; 4; 6] kN");
    assert_eq!(f("F[2] ="), "F[2] = 2 kN");
    assert_eq!(f("sum(F) = kN"), "sum(F) = 6 kN");
    assert_eq!(f("mean(F) ="), "mean(F) = 2 kN");
    assert_eq!(f("len(F) ="), "len(F) = 3");
    assert_eq!(f("max(F) ="), "max(F) = 3 kN");
    assert_eq!(last(&["v = 1..20", "v ="]), "v = [1; 2; 3; 4; 5; 6; 7; 8; …; 20]");
    assert_eq!(last(&["v = 1..20", "v = [1; 2; …; 20]"]), "v = [1; 2; 3; 4; 5; 6; 7; 8; …; 20]");
    assert_eq!(f("F[4] ="), "F[4] = ⚠");
    assert!(matches!(last_error(&["F = [1; 2; 3] kN", "F[4] ="]), CalcError::IndexOutOfRange { index: 4, len: 3 }));
    assert!(matches!(last_error(&["[1; 2] + [1; 2; 3] ="]), CalcError::LengthMismatch { left: 2, right: 3 }));
    assert!(matches!(last_error(&["[1 m; 2 s] ="]), CalcError::MixedVector { .. }));
    assert!(matches!(last_error(&["1..1e9 ="]), CalcError::TooManyValues { .. }));
}

fn table(rows: &[&[&str]]) -> Vec<Vec<String>> {
    rows.iter().map(|r| r.iter().map(|c| c.to_string()).collect()).collect()
}

#[test]
fn a_calculated_table_fills_formula_columns_and_totals() {
    let mut ws = Worksheet::new(Options::default());
    ws.eval_statement("γ = 1.35");
    let rows = table(&[
        &["Beam", "L [m]", "q [kN/m]", "M [kN·m] = γ*q*L^2/8"],
        &["B1", "4.5", "12", ""],
        &["B2", "6000 mm", "10", "999"],
        &["", "", "", "stale"],
        &["Total", "", "", "Σ ="],
        &["", "max =", "", "mean = 1"],
    ]);
    let r = ws.eval_table(&rows);
    assert_eq!(r.errors, vec![]);
    assert_eq!(
        r.updates,
        vec![
            (1, 3, "41.006".to_string()),
            (2, 3, "60.75".to_string()),
            (3, 3, String::new()),
            (4, 3, "Σ = 101.756".to_string()),
            (5, 1, "max = 6".to_string()),
            (5, 3, "mean = 50.878".to_string()),
        ]
    );
    assert_eq!(r.columns, vec!["L", "q", "M"]);
    assert_eq!(ws.eval_statement("sum(M) = kN*m").display.as_deref(), Some("sum(M) = 101.756 kN·m"));
    assert_eq!(ws.eval_statement("L =").display.as_deref(), Some("L = [4.5; 6] m"));
}

#[test]
fn a_table_formula_needs_no_name_and_takes_its_unit_at_the_end() {
    let mut ws = Worksheet::new(Options::default());
    ws.eval_statement("γ = 1.35");
    // A formula with a name and its unit after it; one without a name, spreadsheet style.
    let rows = table(&[
        &["Beam", "L [m]", "q [kN/m]", "M = γ*q*L^2/8 [kN·m]", "= q*L/2 [kN]", "= q*L", "= M/L [kN]"],
        &["B1", "4.5", "12", "", "", "", ""],
        &["B2", "6000 mm", "10", "", "", "", ""],
        &["Total", "", "", "Σ =", "Σ =", "Σ =", ""],
    ]);
    let r = ws.eval_table(&rows);
    assert_eq!(r.errors, vec![]);
    let at = |row: usize, col: usize| r.updates.iter().find(|u| u.0 == row && u.1 == col).map(|u| u.2.clone());
    assert_eq!(at(1, 3).as_deref(), Some("41.006"));
    assert_eq!(at(2, 3).as_deref(), Some("60.75"));
    assert_eq!(at(1, 4).as_deref(), Some("27"));
    assert_eq!(at(2, 4).as_deref(), Some("30"));
    assert_eq!(at(1, 5).as_deref(), Some("54 kN"));
    assert_eq!(at(3, 3).as_deref(), Some("Σ = 101.756"));
    assert_eq!(at(3, 4).as_deref(), Some("Σ = 57"));
    assert_eq!(at(3, 5).as_deref(), Some("Σ = 114 kN"));
    assert_eq!(at(1, 6).as_deref(), Some("9.113"));
    // Unnamed columns are not defined after the table; named ones are.
    assert_eq!(r.columns, vec!["L", "q", "M"]);
    // Only the leading `=` makes a formula without a name.
    assert_eq!(ws.eval_table(&table(&[&["a", "a*2 ="], &["1", "x"]])).updates, vec![]);
    // An index written against its column stays an index, not a unit.
    let rows = table(&[&["x [m]", "d = x[i+1] - x [m]"], &["1", ""], &["3", ""], &["6", ""]]);
    let r = ws.eval_table(&rows);
    assert_eq!(r.errors, vec![]);
    assert_eq!(r.updates.iter().map(|u| u.2.as_str()).collect::<Vec<_>>(), vec!["2", "3", "-5"]);
    // Written against the formula, as an equation's linear text has it, it is still a unit.
    let r = ws.eval_table(&table(&[&["L [m]", "q [kN/m]", "= q*L[kN]", "= 2*q*L/2[kN]"], &["2", "3", "", ""]]));
    assert_eq!(r.errors, vec![]);
    assert_eq!(r.updates.iter().map(|u| u.2.as_str()).collect::<Vec<_>>(), vec!["6", "6"]);
    // One unit per column.
    let r = ws.eval_table(&table(&[&["a [m]", "b [m] = 2*a [mm]"], &["1", ""]]));
    assert!(matches!(r.errors.first(), Some((0, 1, CalcError::BadDefinition(_)))));
    // A bare `=` (being typed) is a label column, not an error.
    for bare in ["=", " = ", ":="] {
        let r = ws.eval_table(&table(&[&["a [m]", bare], &["1", "x"]]));
        assert_eq!(r.errors, vec![], "{bare:?}");
        assert_eq!(r.updates, vec![], "{bare:?}");
    }
}

#[test]
fn table_errors_stay_in_their_cells() {
    let mut ws = Worksheet::new(Options::default());
    let rows = table(&[&["a [m]", "b [s]", "c = a + b", "d [kg] = a*2"], &["1", "2", "", ""], &["", "3", "", ""], &["Σ =", "", "", ""]]);
    let r = ws.eval_table(&rows);
    let at: Vec<(usize, usize)> = r.errors.iter().map(|(r, c, _)| (*r, *c)).collect();
    assert_eq!(at, vec![(1, 2), (1, 3), (2, 2), (2, 3)]);
    assert!(matches!(r.errors[0].2, CalcError::DimensionMismatch { .. }));
    assert!(matches!(r.errors[2].2, CalcError::MissingValue(ref n) if n == "a"));
    assert!(r.updates.contains(&(1, 2, "⚠".to_string())));
    assert!(r.updates.contains(&(3, 0, "Σ = 1".to_string())));
    // `a` has an empty cell: it is not defined as a column; `b` is.
    assert_eq!(r.columns, vec!["b"]);
    // A table with no column names is not a calculation.
    assert_eq!(ws.eval_table(&table(&[&["Name", "Notes here"], &["x", "y"]])).updates, vec![]);
}

#[test]
fn hostile_sums_vectors_and_tables_never_panic() {
    for text in [
        "∑",
        "∑_",
        "∑_(",
        "∑_(i=",
        "∑_(i=1)^",
        "∑▒",
        "Σ_^▒",
        "[",
        "]",
        "[;]",
        "[1;",
        "a[",
        "a[]",
        "1..",
        "..",
        "…",
        "⇒",
        "x ⇒",
        "⇒ = =",
        "x = ⇒ x =",
        "∏_(i=1)^n▒",
        "∑_(i=1)^3▒∑_i▒i",
        "i = 1..3",
        "[[1]] =",
        "x^x = 2",
        "sin(x) = 2",
        "0*x = 1",
        "1/x = 0",
        "x = x + 1",
        "x = [1; 2] + x",
        "〖〗",
        "_ = _",
        "¦",
        "(¦)",
        "(n¦",
        "(¦k)",
        "((((1¦2)¦3)¦4)¦5)",
        "∑_(k=0)^n▒(n¦k)",
        "∑_(k=0)^n▒(n¦k)·x^k·a^(n-k) = (x + a)^n = =",
        "∑_(k=0)^(1e9)▒(1e9¦k)·2^k",
        "∑_(k=0)^n▒(n¦k)·x^k = ∑_(k=0)^n▒(n¦k)·x^k",
        "∞",
        "-∞",
        "∞ m",
        "∞^∞",
        "1/∞",
        "[∞; 1]",
        "1..∞",
        "∫_∞^∞▒∞ dx",
        "∫_(-∞)^∞▒1/x dx",
        "∫_(-∞)^∞▒∫_(-∞)^∞▒e^(-x^2-y^2) dx dy",
        "∫_0^∞▒x^x dx",
        "∫_(0 m)^∞▒1 dx",
    ] {
        let _ = run(&[text, "i = 1..3", text, &format!("{text} =")]);
    }
    let mut ws = Worksheet::new(Options::default());
    for rows in [
        table(&[]),
        table(&[&[]]),
        table(&[&["a [", "b []", "c [m] :=", "= x", "d [m] = ⚠"]]),
        table(&[&["a", "b = a"], &["Σ =", "Σ ="], &["1", "2"]]),
        table(&[&["x [m] = x"], &["1"]]),
    ] {
        let _ = ws.eval_table(&rows);
    }
}

#[test]
fn checks_compare_both_sides_in_one_unit() {
    let r = run(&["σ = 5.4 MPa", "f_yd = 355 N/mm^2", "σ ≤ f_yd", "σ > f_yd", "σ <= 5.4 MPa", "σ ≠ σ", "σ ≤ 3 m", "σ ≤ x"]);
    assert_eq!(r[2].display.as_deref(), Some("σ ≤ f_yd ⇒ 5.4 N/mm² ≤ 355 N/mm² ✓"));
    assert_eq!(r[2].error, None);
    assert_eq!(r[3].display.as_deref(), Some("σ > f_yd ⇒ 5.4 N/mm² > 355 N/mm² ✗"));
    assert!(matches!(r[3].error, Some(CalcError::CheckFailed(_))));
    // Nearly equal counts as equal; `<=` is `≤`.
    assert_eq!(r[4].error, None);
    assert!(matches!(r[5].error, Some(CalcError::CheckFailed(_))));
    assert!(matches!(r[6].error, Some(CalcError::DimensionMismatch { .. })));
    // An unknown name: not a check, left as written.
    assert_eq!(r[7].kind, RegionKind::NotCalc);
    // The stale tail after `⇒` is replaced.
    assert_eq!(last(&["a = 2", "a < 3 ⇒ 9 < 3 ✗"]), "a < 3 ⇒ 2 < 3 ✓");
}

#[test]
fn the_last_unit_written_is_the_working_unit() {
    assert_eq!(last(&["b = 300 mm", "h = 2*b", "h ="]), "h = 600 mm");
    // The last one written wins.
    assert_eq!(last(&["b = 300 mm", "h = 0.5 m", "b ="]), "b = 0.3 m");
    assert_eq!(last(&["b = 300 mm", "A = b*b", "A ="]), "A = 0.09 m²");
    assert_eq!(last(&["F = 2 kN", "G = 500 N", "F + G ="]), "F + G = 2500 N");
    assert_eq!(last(&["L = 4.5 m", "L = mm", "L ="]), "L = 4500 mm");
    // A unit asked for once keeps that kind of result in it.
    assert_eq!(last(&["x = 2 m", "x = cm", "y = 2*x", "y ="]), "y = 400 cm");
}

#[test]
fn unit_typos_get_a_hint() {
    assert_eq!(last_error(&["3 KN ="]).to_string(), "unknown name KN (did you mean kN?)");
    assert_eq!(last_error(&["3 m + 2 MM ="]).to_string(), "unknown name MM (did you mean mm?)");
    assert_eq!(last_error(&["3 m + 2 qq ="]).to_string(), "unknown name qq");
}

#[test]
fn dimensionless_units_are_kept() {
    assert_eq!(last(&["α = 30°", "α ="]), "α = 30°");
    assert_eq!(last(&["α = 30°", "β = 90° - α", "β ="]), "β = 60°");
    assert_eq!(last(&["α = 30°", "2 α ="]), "2 α = 60°");
    assert_eq!(last(&["α = 30°", "sin(α) ="]), "sin(α) = 0.5");
    assert_eq!(last(&["α = 30°", "α = rad"]), "α = 0.524 rad");
    assert_eq!(last(&["x = acos(0.5) ="]), "x = acos(0.5) = 60°");
    assert_eq!(last(&["p = 15 %", "p ="]), "p = 15 %");
    assert_eq!(last(&["p = 15 %", "2 p ="]), "2 p = 30 %");
    assert_eq!(last(&["p = 15 %", "1 + p ="]), "1 + p = 115 %");
    assert_eq!(last(&["F = 10 kN", "p = 15 %", "F·(1 + p) ="]), "F·(1 + p) = 11.5 kN");
    assert_eq!(last(&["w = 2 ‰", "w ="]), "w = 2 ‰");
    assert_eq!(last(&["c = 450 ppm", "c ="]), "c = 450 ppm");
    assert_eq!(last(&["a = 100 gon", "a = °"]), "a = 90°");
    // Solved unknowns keep the unit of what they equal.
    assert_eq!(last(&["α = 30°", "β + α = 90°"]), "β + α = 90° ⇒ β = 60°");
    // Ratios of the same unit are plain numbers.
    assert_eq!(last(&["α = 30°", "β = 60°", "α/β ="]), "α/β = 0.5");
    // Comparisons read in the left side's unit.
    assert_eq!(last(&["α = 30°", "α ≤ 45°"]), "α ≤ 45° ⇒ 30° ≤ 45° ✓");
    assert_eq!(last(&["x = 0.5", "x = %"]), "x = 50 %");
}

#[test]
fn dimensionless_table_columns() {
    let mut ws = Worksheet::new(Options::default());
    let rows = table(&[&["p [%]", "α [°]", "k = p*2"], &["15", "30", ""], &["20 %", "0.5 rad", ""]]);
    let r = ws.eval_table(&rows);
    assert_eq!(r.errors, vec![]);
    assert!(r.updates.contains(&(1, 2, "30 %".to_string())), "{:?}", r.updates);
    assert!(r.updates.contains(&(2, 2, "40 %".to_string())), "{:?}", r.updates);
    assert_eq!(ws.eval_statement("α =").display.as_deref(), Some("α = [30; 28.648]°"));
    assert_eq!(ws.eval_statement("p =").display.as_deref(), Some("p = [15; 20] %"));
}

#[test]
fn every_cell_can_be_data_a_formula_or_an_equation() {
    let mut ws = Worksheet::new(Options::default());
    let rows = table(&[
        &["Beam", "L [m]", "q [kN/m]", "M [kN·m]", "V [kN] = q*L/2"],
        &["B1", "4.5", "12", "q*L^2/8 =", ""],
        &["B2", "6", "10", "= q*L^2/8", "= q*L/2 + 1 kN"],
        &["B3", "2", "5", "20", ""],
        &["B4", "", "", "x = 3 m", ""],
        &["", "", "", "Σ =", "Σ ="],
    ]);
    let r = ws.eval_table(&rows);
    assert_eq!(r.errors, vec![]);
    let at = |row: usize, col: usize| r.updates.iter().find(|(a, b, _)| (*a, *b) == (row, col)).map(|(_, _, t)| t.as_str());
    assert_eq!(at(1, 3), Some("q*L^2/8 = 30.375 kN·m"));
    assert_eq!(at(2, 3), Some("q*L^2/8 = 45 kN·m"), "a leading = reads as an evaluation");
    assert_eq!(at(3, 3), None, "data stays as typed");
    assert_eq!(at(1, 4), Some("27"));
    // A statement in a formula column replaces the formula for that cell; `V` is the row's value.
    assert_eq!(at(2, 4), Some("q*L/2 + 1 kN = 31 kN"));
    assert_eq!(at(5, 3), Some("Σ = 95.375"));
    assert_eq!(at(5, 4), Some("Σ = 63"));
    // A definition in a cell defines a parameter for later regions; the row's names don't leak.
    assert_eq!(ws.eval_statement("x =").display.as_deref(), Some("x = 3 m"));
    assert_eq!(ws.eval_statement("M =").display.as_deref(), Some("M = [30.375; 45; 20] kN·m"));
}

/// The lines under the last statement, with steps laid out one per line.
fn steps(statements: &[&str]) -> Option<Vec<String>> {
    let opts = Options { steps: true, layout: Layout::Lines, ..Options::default() };
    evaluate(statements, &opts).pop().and_then(|r| r.steps)
}

/// The last statement as shown with steps on its line.
fn inline(statements: &[&str]) -> String {
    let opts = Options { steps: true, ..Options::default() };
    evaluate(statements, &opts).pop().and_then(|r| r.display).unwrap_or_default()
}

#[test]
fn solutions_show_formula_substitution_and_result() {
    // Solved for the unknown: the formula isolated, substitution, result.
    assert_eq!(steps(&["F = 10 N", "m = 4 kg", "F = m·a"]).unwrap(), ["a = F/m", "a = (10 N)/(4 kg)", "a = 2.5 m/s²"]);
    // A formula already solved: substitution and result, under the formula.
    assert_eq!(steps(&["L = 4.5 m", "q = 12 kN/m", "M = q·L^2/8"]).unwrap(), ["= (12 kN/m)·(4.5 m)²/8", "= 30.375 kN·m"]);
    // Each step of the algebra on a line of its own.
    assert_eq!(steps(&["A = 50 cm^2", "A = π·d^2/4"]).unwrap(), ["π·d² = 4·A", "d² = 4·A/π", "d = √(4·A/π)", "d = √(4·(50 cm²)/π)", "d = 0.0798 m"]);
    // A minus on the unknown crosses over into the other side's leading one, never `V = --F·…`.
    assert_eq!(
        steps(&["F = 60 kN", "d = 3 m", "0 kN·m = -V·6 m + F·d"]).unwrap(),
        ["-V·6 m = -F·d", "-V = -F·d/(6 m)", "V = F·d/(6 m)", "V = (60 kN)·(3 m)/(6 m)", "V = 30 kN"]
    );
    // With more monomials the minus is worked into each of them, never left in front of the fraction.
    assert_eq!(
        steps(&["F = 60 kN", "G = 30 kN", "d = 3 m", "e = 2 m", "0 kN·m = -V·6 m + F·d + G·e"]).unwrap()[..3],
        ["-V·6 m = -G·e - F·d", "-V = (-G·e - F·d)/(6 m)", "V = (G·e + F·d)/(6 m)"]
    );
    assert_eq!(steps(&["F = 60 kN", "G = 30 kN", "0 kN = -V + F - G"]).unwrap()[..2], ["-V = G - F", "V = F - G"]);
    // Plain numbers in the substitution need no parentheses; negatives do.
    assert_eq!(steps(&["a = 2", "b = -3", "c = a·b"]).unwrap(), ["= 2·(-3)", "= -6"]);
    // Solved numerically: the equation with the values, then the result, marked as numerical.
    assert_eq!(steps(&["k = 10", "x^3 + x = k"]).unwrap(), ["x³ + x = 10", "x = 2"]);
    let opts = Options { steps: true, ..Options::default() };
    assert!(evaluate(&["k = 10", "x^3 + x = k"], &opts).pop().unwrap().numeric);
    assert!(!evaluate(&["k = 6", "x^2 + x = k"], &opts).pop().unwrap().numeric);
    assert!(!evaluate(&["F = 10 N", "m = 4 kg", "F = m·a"], &opts).pop().unwrap().numeric);
    // Data have no steps; a unit asked for is the result's (and, being a working unit, the substitution's).
    assert_eq!(steps(&["L = 4.5 m", "M = 2·L = mm"]).unwrap(), ["= 2·(4500 mm)", "= 9000 mm"]);
    // With steps, a solved equation stays as written; the unit of its stale result is kept.
    let opts = Options { steps: true, layout: Layout::Lines, ..Options::default() };
    let r = evaluate(&["F = 10 N", "m = 4 kg", "F = m·a ⇒ a = 1 mm/s^2"], &opts).pop().unwrap();
    assert_eq!(r.display.as_deref(), Some("F = m·a"));
    assert_eq!(r.steps.unwrap().last().map(String::as_str), Some("a = 2500 mm/s²"));
}

/// The owner's beam: every formula and check shows its working, inline after `⇒`/`=` or on
/// lines of its own; read back, what is shown gives the same again.
#[test]
fn a_beam_shows_its_working_in_either_layout() {
    let sheet = ["L = 4.5 m", "q = 12 kN/m", "M = q·L^2/8 =", "W = 1000 cm^3", "f_yd = 355 MPa", "σ = M/W =", "σ ≤ f_yd"];
    for layout in [Layout::Inline, Layout::Lines] {
        let opts = Options { steps: true, layout, ..Options::default() };
        let first = evaluate(&sheet, &opts);
        let shown: Vec<(Option<String>, Option<Vec<String>>)> = first.iter().map(|r| (r.display.clone(), r.steps.clone())).collect();
        match layout {
            Layout::Inline => {
                assert_eq!(shown[2].0.as_deref(), Some("M = q·L^2/8 = (12 kN/m)·(4.5 m)²/8 = 30.375 kN·m"));
                assert_eq!(shown[5].0.as_deref(), Some("σ = M/W = (30.375 kN·m)/(1000 cm³) = 30.375 MPa"));
                assert_eq!(shown[6].0.as_deref(), Some("σ ≤ f_yd ⇒ 30.375 MPa ≤ 355 MPa ✓"));
                assert!(shown.iter().all(|(_, s)| s.is_none()));
            }
            Layout::Lines => {
                assert_eq!(shown[2], (Some("M = q·L^2/8".into()), Some(vec!["= (12 kN/m)·(4.5 m)²/8".into(), "= 30.375 kN·m".into()])));
                assert_eq!(shown[5], (Some("σ = M/W".into()), Some(vec!["= (30.375 kN·m)/(1000 cm³)".into(), "= 30.375 MPa".into()])));
                assert_eq!(shown[6], (Some("σ ≤ f_yd".into()), Some(vec!["30.375 MPa ≤ 355 MPa ✓".into()])));
            }
        }
        // Read back as a document keeps it (inline: the line; lines: the statement and the
        // result under it), it shows the same.
        let again: Vec<String> = sheet
            .iter()
            .zip(&first)
            .map(|(typed, r)| match (&r.display, &r.steps) {
                (Some(d), Some(rows)) => match rows.last() {
                    Some(last) if last.starts_with('=') => format!("{d} {last}"),
                    Some(last) => format!("{d} ⇒ {last}"),
                    None => d.clone(),
                },
                (Some(d), None) => d.clone(),
                _ => (*typed).to_string(),
            })
            .collect();
        let refs: Vec<&str> = again.iter().map(String::as_str).collect();
        let second = evaluate(&refs, &opts);
        for (a, b) in first.iter().zip(&second) {
            assert_eq!((&a.display, &a.steps, a.error.is_none()), (&b.display, &b.steps, b.error.is_none()), "{layout:?}");
        }
    }
    // Steps off: the result on the statement's line, or under it.
    assert_eq!(last(&["L = 4.5 m", "q = 12 kN/m", "M = q·L^2/8 ="]), "M = q·L^2/8 = 30.375 kN·m");
    let lines = Options { layout: Layout::Lines, ..Options::default() };
    let r = evaluate(&["F = 10 N", "m = 4 kg", "F = m·a"], &lines).pop().unwrap();
    assert_eq!((r.display.as_deref(), r.steps), (Some("F = m·a"), Some(vec!["a = 2.5 m/s²".to_string()])));
    let r = evaluate(&["a = 2 MPa", "b = 3 MPa", "a ≤ b"], &lines).pop().unwrap();
    assert_eq!((r.display.as_deref(), r.steps), (Some("a ≤ b"), Some(vec!["2 MPa ≤ 3 MPa ✓".to_string()])));
    // A show statement keeps its result on its line.
    assert_eq!(evaluate(&["L = 4.5 m", "L·2 ="], &lines).pop().unwrap().display.as_deref(), Some("L·2 = 9 m"));
}

/// Inline, the algebra goes after `⇒`, the substitution and the result after `=`.
#[test]
fn inline_steps_chain_the_algebra() {
    assert_eq!(inline(&["m = 400 kg", "F = 1 kN", "F = m·a"]), "F = m·a ⇒ a = F/m = (1 kN)/(400 kg) = 2.5 m/s²");
    assert_eq!(inline(&["A = 50 cm^2", "A = π·d^2/4"]), "A = π·d^2/4 ⇒ π·d² = 4·A ⇒ d² = 4·A/π ⇒ d = √(4·A/π) = √(4·(50 cm²)/π) = 0.0798 m");
    // Inverse functions: a power of an unknown exponent, a logarithm.
    assert_eq!(inline(&["1024 = 2^n"]), "1024 = 2^n ⇒ n = ln(1024)/ln(2) = 10");
    assert_eq!(inline(&["y = 2", "y = ln(x)"]), "y = ln(x) ⇒ x = exp(y) = exp(2) = 7.389");
    // Numerically: the equation with its values, then the result.
    assert_eq!(inline(&["k = 10", "x^3 + x = k"]), "x^3 + x = k ⇒ x³ + x = 10 ⇒ x = 2");
    // Read back, the working is not read: the statement is solved again.
    assert_eq!(inline(&["m = 400 kg", "F = 2 kN", "F = m·a ⇒ a = F/m = (1 kN)/(400 kg) = 2.5 m/s²"]), "F = m·a ⇒ a = F/m = (2 kN)/(400 kg) = 5 m/s²");
    assert_eq!(
        inline(&["A = 50 cm^2", "A = π·d^2/4 ⇒ π·d² = 4·A ⇒ d² = 4·A/π ⇒ d = √(4·A/π) = √(4·(50 cm²)/π) = 0.0798 m"]),
        "A = π·d^2/4 ⇒ π·d² = 4·A ⇒ d² = 4·A/π ⇒ d = √(4·A/π) = √(4·(50 cm²)/π) = 0.0798 m"
    );
    // A quantity as a built-up fraction writes it back (`(12 kN)/m`) is still data.
    assert_eq!(last(&["L = 4.5 m", "q = (12 kN)/m", "q ="]), "q = 12 kN/m");
    // A user's own chain of `=` is not taken for working.
    let r = evaluate(&["A = 3 m = 4 m ="], &Options { steps: true, ..Options::default() }).pop().unwrap();
    assert!(r.error.is_some(), "{r:?}");
    // Units are found in a check's line too.
    let mut ws = Worksheet::new(Options::default());
    ws.eval_statement("σ = 30 MPa");
    assert_eq!(ws.units_in("σ ≤ 355 MPa ⇒ 30 MPa ≤ 355 MPa ✓"), ["MPa"]);
    assert_eq!(ws.units_in("F = m·a ⇒ a = 2.5 m/s²"), ["m", "s"]);
}

#[test]
fn a_unit_after_a_number_is_always_the_unit() {
    // `m` is a mass here, yet `4.5 m` is four and a half metres.
    assert_eq!(last(&["m = 400 kg", "L = 4.5 m", "L ="]), "L = 4.5 m");
    assert_eq!(last(&["m = 400 kg", "q = 12 kN/m", "q ="]), "q = 12 kN/m");
    assert_eq!(last(&["s = 3", "v = 9.81 m/s^2", "v ="]), "v = 9.81 m/s²");
    // Multiplying by the parameter takes a dot.
    assert_eq!(last(&["m = 400 kg", "F = 2·m", "F ="]), "F = 800 kg");
    // A chain stops at what is not a unit.
    assert_eq!(last(&["a = 3 m/s^2", "F = 2 kg·a", "F ="]), "F = 6 N");
    assert_eq!(last(&["2 kN/4 m^2 ="]), "2 kN/4 m^2 = 0.5 kN/m²");
    // The styling finds the units after numbers even when a parameter shares the name.
    let mut ws = Worksheet::new(Options::default());
    ws.eval_statement("m = 400 kg");
    assert_eq!(ws.units_in("x = 4.5 m"), ["m"]);
    assert_eq!(ws.units_in("F = m·a"), Vec::<String>::new());
}

/// Quantities of one kind written in different units are worked in one: the first one's.
#[test]
fn mixed_units_are_worked_in_one() {
    let opts = Options { steps: true, ..Options::default() };
    let run_steps = |st: &[&str]| evaluate(st, &opts).pop().unwrap();
    // `5 m·30 cm =`: the working, then the result under it.
    let r = run_steps(&["5 m·30 cm ="]);
    assert_eq!(r.display.as_deref(), Some("5 m·30 cm = 5 m·0.3 m = 1.5 m²"));
    assert_eq!(r.steps, None);
    assert_eq!(r.kind, RegionKind::Evaluation);
    // Read back (as a document stores it), it is worked again, not checked: as written now, and
    // as older documents wrote it.
    for stored in ["5 m·30 cm = 5 m·0.3 m = 1.5 m²", "5 m·30 cm = 5 m·0.3 m"] {
        let again = run_steps(&[stored]);
        assert_eq!((again.kind, again.display.clone(), again.steps.clone()), (RegionKind::Evaluation, r.display.clone(), None), "{stored}");
    }
    // Changing the data: worked anew.
    let changed = run_steps(&["5 m·40 cm = 5 m·0.3 m = 1.5 m²"]);
    assert_eq!(changed.display.as_deref(), Some("5 m·40 cm = 5 m·0.4 m = 2 m²"), "{changed:?}");
    // One unit already, or no steps: the result alone. A unit asked for is the result's.
    assert_eq!(run_steps(&["5 m·3 m ="]).display.as_deref(), Some("5 m·3 m = 15 m²"));
    assert_eq!(run_steps(&["5 m·30 cm = cm^2"]).display.as_deref(), Some("5 m·30 cm = 5 m·0.3 m = 15000 cm²"));
    assert_eq!(last(&["5 m·30 cm ="]), "5 m·30 cm = 1.5 m²");
    // On lines: the working, then the result, each under the expression.
    let lines = Options { steps: true, layout: Layout::Lines, ..Options::default() };
    let r = evaluate(&["5 m·30 cm ="], &lines).pop().unwrap();
    assert_eq!((r.display.as_deref(), r.steps), (Some("5 m·30 cm"), Some(vec!["= 5 m·0.3 m".to_string(), "= 1.5 m²".to_string()])));
    // In a formula's substitution, parameters of one kind in one unit.
    assert_eq!(steps(&["x = 0.5 mm", "y = 3 m", "z = x + y"]).unwrap(), ["= (5·10^-4 m) + (3 m)", "= 3.001 m"]);
    // `a` is shown in mm: every length is worked in mm.
    assert_eq!(steps(&["a = 20 cm", "b = 2 m", "s = 5 mm", "A = a·b + s·b"]).unwrap()[0], "= (200 mm)·(2000 mm) + (5 mm)·(2000 mm)");
}

/// A data table: every value is a parameter named by its column and its row's label, joined by
/// a subscript one way (`F_A`) or the other (`A_F`); formula columns and totals still work.
#[test]
fn data_tables_name_their_cells() {
    let rows: Vec<Vec<String>> =
        [vec!["Support", "F [kN]", "a [m]", "M [kN·m] = F·a"], vec!["A", "10", "2", ""], vec!["B 2", "12", "0.5", ""], vec!["", "Σ =", "", ""]]
            .iter()
            .map(|r| r.iter().map(|c| c.to_string()).collect())
            .collect();
    let mut ws = Worksheet::new(Options::default());
    let r = ws.eval_table_named(&rows, Some(CellNames::ColumnRow));
    assert_eq!(r.cells, ["F_A", "a_A", "M_A", "F_B2", "a_B2", "M_B2"]);
    assert_eq!(ws.eval_statement("F_A =").display.as_deref(), Some("F_A = 10 kN"));
    assert_eq!(ws.eval_statement("M_B2 =").display.as_deref(), Some("M_B2 = 6 kN·m"));
    // The columns stay vectors too.
    assert_eq!(ws.eval_statement("sum(F) =").display.as_deref(), Some("sum(F) = 22 kN"));
    let mut ws = Worksheet::new(Options::default());
    let r = ws.eval_table_named(&rows, Some(CellNames::RowColumn));
    assert_eq!(r.cells.first().map(String::as_str), Some("A_F"));
    assert_eq!(ws.eval_statement("B2_M =").display.as_deref(), Some("B2_M = 6 kN·m"));
    // Without names, a table defines its columns only.
    let mut ws = Worksheet::new(Options::default());
    assert!(ws.eval_table(&rows).cells.is_empty());
    assert!(ws.eval_statement("F_A =").error.is_some());
}

/// A force times a length to a power keeps the units it is written in (a moment in kN·m, loads
/// in kN/m and kN/m²); other compounds take the derived unit; a working unit wins.
#[test]
fn moments_and_loads_keep_their_composed_units() {
    assert_eq!(last(&["F = 12 kN", "a = 2 m", "F·a ="]), "F·a = 24 kN·m");
    assert_eq!(last(&["F = 12 kN", "a = 2 m", "M = F·a", "M ="]), "M = 24 kN·m");
    assert_eq!(last(&["g = 25 kN/m^3", "t = 0.2 m", "g·t ="]), "g·t = 5 kN/m²");
    assert_eq!(last(&["a = 3 m/s^2", "F = 2 kg·a", "F ="]), "F = 6 N");
    assert_eq!(last(&["F = 10 N", "m = 4 kg", "F/m ="]), "F/m = 2.5 m/s²");
    assert_eq!(last(&["1 kWh = J"]), "1 kWh = 3600000 J");
    // Lengths are shown in one unit (`a` as 0.5 m), so the compound still reads kN·m.
    assert_eq!(last(&["F = 2 kN", "a = 500 mm", "b = 1 m", "F·a/b·a ="]), "F·a/b·a = 0.5 kN·m");
    // A working unit for the kind wins.
    assert_eq!(last(&["E = 2 J", "F = 12 kN", "a = 2 m", "F·a ="]), "F·a = 24000 J");
}

// ---- Temperatures in °C and °F ----

fn kelvin(statements: &[&str]) -> f64 {
    run(statements).pop().and_then(|r| r.value).and_then(|v| v.scalar()).map(|q| q.value).expect("a value")
}

#[test]
fn celsius_and_fahrenheit_are_absolute_temperatures() {
    assert!(approx(kelvin(&["T = 20 °C"]), 293.15));
    assert!(approx(kelvin(&["T = 20 degC"]), 293.15));
    assert!(approx(kelvin(&["T = 20 ℃"]), 293.15));
    assert!(approx(kelvin(&["T = 68 °F"]), 293.15));
    assert!(approx(kelvin(&["T = 68 degF"]), 293.15));
    assert!(approx(kelvin(&["T = -40 °F"]), kelvin(&["T = -40 °C"])));
    assert!(approx(kelvin(&["T = -20 °C"]), 253.15));
    assert!(approx(kelvin(&["T = 20°C"]), 293.15));
    // Shown back in the unit written (the working unit), or in the one asked for.
    assert_eq!(last(&["T = 20 °C", "T ="]), "T = 20 °C");
    assert_eq!(last(&["T = 68 °F", "T = °C"]), "T = 20 °C");
    assert_eq!(last(&["T = 20 °C", "T = °F"]), "T = 68 °F");
    assert_eq!(last(&["T = 20 °C", "T = K"]), "T = 293.15 K");
    assert_eq!(last(&["T = 300 K", "T = °C"]), "T = 26.85 °C");
    assert_eq!(last(&["T = 20 degC", "T = degF"]), "T = 68 degF");
    assert_eq!(last(&["20 °C = K"]), "20 °C = 293.15 K");
    // A vector of temperatures.
    assert_eq!(last(&["T = [0; 100] °C", "T ="]), "T = [0; 100] °C");
    assert_eq!(last(&["T = [0; 100] °C", "T = K"]), "T = [273.15; 373.15] K");
    // The angle degree is still the angle degree.
    assert_eq!(last(&["α = 30°", "α ="]), "α = 30°");
}

#[test]
fn temperature_differences_are_in_kelvin() {
    let s = ["T_1 = 20 °C", "T_2 = 80 °C"];
    let with = |x: &str| {
        let mut v = s.to_vec();
        v.push(x);
        last(&v)
    };
    // Absolute − absolute is a difference: kelvin, never with the °C offset.
    assert_eq!(with("T_2 - T_1 ="), "T_2 - T_1 = 60 K");
    assert_eq!(with("ΔT = T_2 - T_1 ="), "ΔT = T_2 - T_1 = 60 K");
    let mut v = s.to_vec();
    v.extend(["ΔT = T_2 - T_1", "ΔT =", "ΔT = °C", "T_3 = T_1 + ΔT", "T_3 =", "T_1 + 5 K =", "T_2 - 10 K =", "2·ΔT =", "mean(T_1; T_2) ="]);
    let shown: Vec<String> = run(&v).into_iter().skip(3).filter_map(|r| r.display).collect();
    assert_eq!(
        shown,
        vec!["ΔT = 60 K", "ΔT = 60 °C", "T_3 = 80 °C", "T_1 + 5 K = 25 °C", "T_2 - 10 K = 70 °C", "2·ΔT = 120 K", "mean(T_1; T_2) = 50 °C"]
    );
    // A sum of absolute temperatures is a plain kelvin value.
    assert_eq!(with("T_1 + T_2 ="), "T_1 + T_2 = 646.3 K");
    // °C inside a compound unit is the size of a degree (no offset).
    assert_eq!(last(&["c = 4.2 kJ/(kg·°C)", "c = J/(kg·K)"]), "c = 4200 J/(kg·K)");
    assert_eq!(last(&["r = 3 °C/min", "r = K/h"]), "r = 180 K/h");
    // Checks compare absolute temperatures in °C.
    assert_eq!(with("T_1 ≤ 30 °C"), "T_1 ≤ 30 °C ⇒ 20 °C ≤ 30 °C ✓");
}

#[test]
fn temperature_columns_in_tables() {
    let mut ws = Worksheet::new(Options::default());
    let rows = table(&[&["T [°C]", "K [K] = T"], &["20", ""], &["68 °F", ""]]);
    let r = ws.eval_table(&rows);
    assert_eq!(r.errors, vec![]);
    assert_eq!(r.updates, vec![(1, 1, "293.15".to_string()), (2, 1, "293.15".to_string())]);
    let rows = table(&[&["K [K]", "T [°F] = K"], &["293.15", ""]]);
    assert_eq!(ws.eval_table(&rows).updates, vec![(1, 1, "68".to_string())]);
}

#[test]
fn hostile_temperatures_never_panic() {
    for s in [
        "T = 1e308 °C",
        "T = -1e308 °F",
        "T = °C °C",
        "T = 2 °C^2",
        "T = 1 m °C",
        "°C =",
        "T = [1e308; 1] °C",
        "x = 1e308 K = °F",
        "20 °C = °",
        "°F(3) =",
    ] {
        let _ = run(&[s]);
    }
    assert!(matches!(last_error(&["T = 1e308 °C", "T + T ="]), CalcError::Overflow));
}

// ---- User functions ----

#[test]
fn user_functions_are_defined_and_called() {
    let r = run(&["f(x) = 2·x + 1", "f(3) ="]);
    assert_eq!(r[0].kind, RegionKind::Definition);
    assert_eq!(r[0].name.as_deref(), Some("f"));
    assert_eq!(r[0].display, None);
    assert_eq!(r[0].error, None);
    assert_eq!(r[1].display.as_deref(), Some("f(3) = 7"));
    assert_eq!(last(&["g(a, b) = a·b", "g(2; 5) ="]), "g(2; 5) = 10");
    assert_eq!(last(&["g(a; b) := a - b", "g(2, 5) ="]), "g(2, 5) = -3");
    // Units flow through; parameters spelled like units (`A` ampere, `h` hour) are parameters.
    assert_eq!(last(&["A(b, h) = b·h", "A(2 m, 3 m) ="]), "A(2 m, 3 m) = 6 m²");
    assert_eq!(last(&["A(b, h) = b·h", "A(20 cm, 3 m) = cm^2"]), "A(20 cm, 3 m) = 6000 cm²");
    // In expressions, nested, with vectors, and defining parameters.
    assert_eq!(last(&["f(x) = x^2", "y = f(3) + 2·f(2)", "y ="]), "y = 17");
    assert_eq!(last(&["f(x) = x^2", "f(f(2)) ="]), "f(f(2)) = 16");
    assert_eq!(last(&["f(x) = x^2", "f(3)^2 ="]), "f(3)^2 = 81");
    assert_eq!(last(&["f(x) = x^2", "f([1; 2; 3]) ="]), "f([1; 2; 3]) = [1; 4; 9]");
    assert_eq!(last(&["f(x) = 2·x", "∑_(i=1)^3▒f(i) ="]), "∑_(i=1)^3▒f(i) = 12");
    // A later function calls an earlier one.
    assert_eq!(last(&["sq(x) = x·x", "M(q, L) = q·sq(L)/8", "M(12 kN/m, 4.5 m) = kN·m"]), "M(12 kN/m, 4.5 m) = 30.375 kN·m");
    // Redefined, the new body wins from there on.
    assert_eq!(last(&["f(x) = x + 1", "f(x) = x + 2", "f(0) ="]), "f(0) = 2");
}

#[test]
fn function_parameters_shadow_and_free_names_are_read_when_called() {
    // The parameter x shadows the worksheet's x.
    assert_eq!(last(&["x = 100", "f(x) = x + 1", "f(1) ="]), "f(1) = 2");
    assert_eq!(last(&["x = 100", "f(x) = x + 1", "x ="]), "x = 100");
    // Other names are read from the worksheet when the function is called.
    assert_eq!(last(&["f(x) = k·x", "k = 3", "f(2) ="]), "f(2) = 6");
    assert_eq!(last(&["k = 2", "f(x) = k·x", "k := 5", "f(2) ="]), "f(2) = 10");
    assert!(matches!(last_error(&["f(x) = k·x", "f(2) ="]), CalcError::UnknownName(ref n) if n == "k"));
    // A ∑ variable of the caller is not seen in the body.
    assert!(matches!(last_error(&["f(x) = x + i", "∑_(i=1)^3▒f(i) ="]), CalcError::UnknownName(ref n) if n == "i"));
}

#[test]
fn a_function_definition_is_not_an_equation() {
    // `f(x) = …` with x unknown would otherwise be solved for x.
    let r = run(&["f(x) = 7"]);
    assert_eq!(r[0].kind, RegionKind::Definition);
    assert_eq!(r[0].display, None);
    // Not plain names in brackets: an ordinary statement (a product).
    assert_eq!(last(&["a = 2", "b = 3", "a(b + 1) ="]), "a(b + 1) = 8");
    assert_eq!(last(&["a = 2", "a(3) ="]), "a(3) = 6");
    // Solving with a function: the call on the right.
    assert_eq!(last(&["f(x) = 2·x + 1", "7 = f(y)"]), "7 = f(y) ⇒ y = 3");
    // A check of a call.
    assert_eq!(run(&["f(x) = 2·x + 1", "f(3) = 7"])[1].error, None);
}

#[test]
fn hostile_user_functions_return_errors() {
    // Recursion stops at the depth cap, with an error.
    assert!(matches!(last_error(&["f(x) = f(x)", "f(1) ="]), CalcError::TooDeep { .. }));
    assert!(matches!(last_error(&["f(x) = f(x + 1) + 1", "f(1) ="]), CalcError::TooDeep { .. }));
    assert!(matches!(last_error(&["g(x) = x", "f(x) = g(x)", "g(x) = f(x)", "g(1) ="]), CalcError::TooDeep { .. }));
    // A deep body at every level of the recursion still stops before the stack does.
    let deep = format!("f(x) = f(x){}", " + 1".repeat(250));
    assert!(matches!(last_error(&[&deep, "f(1) ="]), CalcError::TooDeep { .. }));
    let nested = format!("f(x) = {}f(x){}", "(".repeat(60), ")".repeat(60));
    assert!(matches!(last_error(&[&nested, "f(1) ="]), CalcError::TooDeep { .. }));
    // Exponential fan-out stops at the step budget.
    let fan = |name: &str, inner: &str| format!("{name}(x) = {}", vec![format!("{inner}(x)"); 100].join(" + "));
    let (f1, f2, f3, f4) = (fan("b", "a"), fan("c", "b"), fan("d", "c"), fan("e", "d"));
    assert!(matches!(last_error(&["a(x) = x", &f1, &f2, &f3, &f4, "e(1) ="]), CalcError::TooMuchWork));
}

/// Nested calls of a user function (`f(f(…f(x)…))`, each level four times the last) are opened
/// within a node budget: the worksheet answers at once, with or without Show Steps, instead of
/// building an expression that grows as 4ᴺ until memory runs out.
#[test]
fn nested_user_function_calls_stay_bounded() {
    let nest = |inner: &str| format!("{}{inner}{}", "f(".repeat(14), ")".repeat(14));
    let value = format!("y := {} =", nest("1"));
    let equation = format!("{} = 5", nest("x"));
    for steps in [false, true] {
        let opts = Options { steps, ..Options::default() };
        for statement in [&value, &equation] {
            let start = std::time::Instant::now();
            let results = evaluate(&["f(x) := x·x·x·x", statement], &opts);
            assert!(start.elapsed() < std::time::Duration::from_secs(1), "{statement} (steps: {steps}) took {:?}", start.elapsed());
            let last = results.last().unwrap();
            assert!(last.display.is_some() || last.error.is_some(), "{statement}: {last:?}");
        }
        let results = evaluate(&["f(x) := x·x·x·x", &value], &opts);
        let last = results.last().unwrap();
        assert!(last.error.is_none() && last.display.as_deref().is_some_and(|d| d.ends_with("= 1")), "{last:?}");
    }
}

/// User functions: wrong arity, non-finite values and bad definitions are errors.
#[test]
fn hostile_user_functions_arity_and_values() {
    // Wrong arity.
    assert!(matches!(last_error(&["g(a, b) = a·b", "g(1) ="]), CalcError::ArgCount { expected: 2, found: 1, .. }));
    assert!(matches!(last_error(&["f(x) = x", "f(1, 2, 3) ="]), CalcError::ArgCount { expected: 1, found: 3, .. }));
    assert!(matches!(last_error(&["f(x) = x", "f() ="]), CalcError::ArgCount { expected: 1, found: 0, .. }));
    // Non-finite values.
    assert!(matches!(last_error(&["f(x) = 1/x", "f(0) ="]), CalcError::DivisionByZero));
    assert!(matches!(last_error(&["f(x) = x^100", "f(1e10) ="]), CalcError::Overflow));
    assert!(matches!(last_error(&["f(x) = sqrt(x)", "f(-1) ="]), CalcError::NotReal));
}

#[test]
fn hostile_user_function_definitions() {
    // Bad definitions.
    // A built-in function is never redefined: `sin(x) = x` is an equation in x.
    assert_eq!(run(&["sin(x) = x"])[0].kind, RegionKind::Solved);
    assert!(matches!(last_error(&["sin(x) := x"]), CalcError::Syntax { .. }));
    assert!(matches!(last_error(&["f(x, x) = x"]), CalcError::BadDefinition(_)));
    assert!(matches!(last_error(&["f(x) = x = 3"]), CalcError::Syntax { .. }));
    assert!(matches!(last_error(&["f(x) = (x"]), CalcError::Syntax { .. }));
    // A failed definition undefines the function.
    assert!(matches!(last_error(&["f(x) = x", "f(x) = (x", "f(1) ="]), CalcError::Syntax { .. } | CalcError::UnknownName(_)));
    for s in ["f(x) =", "f( = 1", "f(x, = 1", "f(x y) = 1", "f(1) = x", "(x) = 1", "f(x)(y) = 1", "f(x) := f", "f(x) = f", "f(f) = f(f)"] {
        let _ = run(&[s, "f(1) ="]);
    }
    // A function whose name is a unit is still called as a function.
    assert_eq!(last(&["m(x) = x + 1", "m(1) ="]), "m(1) = 2");
}

#[test]
fn deep_recursion_fits_a_small_stack() {
    // A Windows main thread has 1 MiB of stack: the depth caps stop well within it.
    let deep = std::thread::Builder::new()
        .stack_size(1 << 20)
        .spawn(|| {
            let left = format!("f(x) = f(x){}", " + 1".repeat(250));
            let right = format!("f(x) = {}f(x)", "1 + ".repeat(250));
            [last_error(&[&left, "f(1) ="]), last_error(&[&right, "f(1) ="])]
        })
        .unwrap()
        .join()
        .unwrap();
    assert!(deep.iter().all(|e| matches!(e, CalcError::TooDeep { .. })), "{deep:?}");
}

/// `A = 3 m · 5 m =`: a definition worked out at once. `A` is defined and the last `=` shows
/// its value; a product of quantities is no working unit (it used to make the result read
/// `A = 3 m · 5 m = 3 m·5 m`, in the "unit" `m·5 m`).
#[test]
fn a_definition_worked_out_at_once() {
    let r = run(&["A = 3 m · 5 m ="]).pop().unwrap();
    assert_eq!(r.kind, RegionKind::DefineAndShow);
    assert_eq!(r.name.as_deref(), Some("A"));
    assert_eq!(r.display.as_deref(), Some("A = 3 m · 5 m = 15 m²"));
    assert_eq!(r.error, None);
    // `*` (the editor types `·`), `:=`, and the value is a parameter for what follows.
    assert_eq!(last(&["A = 3 m * 5 m ="]), "A = 3 m * 5 m = 15 m²");
    assert_eq!(last(&["A := 3 m·5 m ="]), "A := 3 m·5 m = 15 m²");
    assert_eq!(last(&["A = 3 m·5 m =", "A ="]), "A = 15 m²");
    assert_eq!(last(&["A = 3 m·5 m =", "V = A·2 m ="]), "V = A·2 m = 30 m³");
    // Read back with its result, refreshed; a stale number is replaced; a unit asked for is kept.
    assert_eq!(last(&["A = 3 m·5 m = 15 m²"]), "A = 3 m·5 m = 15 m²");
    assert_eq!(last(&["A = 3 m·5 m = 99 m²"]), "A = 3 m·5 m = 15 m²");
    assert_eq!(last(&["A = 3 m·5 m = cm²"]), "A = 3 m·5 m = 150000 cm²");
    assert_eq!(last(&["A = 3 m·5 m = 150000 cm²"]), "A = 3 m·5 m = 150000 cm²");
    assert_eq!(last(&["A := 3 m·5 m = 99 m²"]), "A := 3 m·5 m = 15 m²");
    // The working unit stays the one written: a plain definition of a product doesn't set one.
    assert_eq!(last(&["A = 3 m·5 m", "A ="]), "A = 15 m²");
    assert_eq!(last(&["A = 3 m·5 m", "B = 2 m·2 m", "B ="]), "B = 4 m²");
    assert_eq!(last(&["x = 300 cm·1 m", "x ="]), "x = 3 m²");
    assert_eq!(last(&["a = 2 cm^2", "A = 3 m·5 m ="]), "A = 3 m·5 m = 150000 cm²");
    // A unit asked for with a `1` over it still becomes the working unit.
    assert_eq!(last(&["n_1 = 2 Hz", "n_2 = 3 Hz", "n_1 = 1/min", "n_2 ="]), "n_2 = 180 1/min");
    // With parameters, and in the number format.
    assert_eq!(last(&["b = 2 m", "A = b·5 m =", "A ="]), "A = 10 m²");
    assert_eq!(last(&["L := 4.5 m", "q := 12 kN/m", "M = q·L^2/8 ="]), "M = q·L^2/8 = 30.375 kN·m");
    let opts = Options { digits: 1, ..Options::default() };
    assert_eq!(evaluate(&["A = 1.25 m·1 m ="], &opts).pop().unwrap().display.as_deref(), Some("A = 1.25 m·1 m = 1.3 m²"));
    // Only a last bare `=` (or a unit, or a stale result) after the definition: a middle value
    // makes three sides, an error.
    for bad in ["A = 3 m = 4 m =", "A = 3 m = =", "A = 3 m · 5 m = = "] {
        let r = run(&[bad]).pop().unwrap();
        assert!(matches!(r.error, Some(CalcError::Syntax { .. })), "{bad}: {r:?}");
        assert_eq!(r.display, None, "{bad} is left as typed");
    }
    for alone in ["A = =", "= 3 m =", "= =", "=", "A = = 3 m"] {
        let r = run(&[alone]).pop().unwrap();
        assert_eq!(r.display, None, "{alone}: {r:?}");
    }
}

/// With Show Steps, `A = 3 m·50 cm =` shows the working in one unit and the result under it,
/// like `3 m·50 cm =`; read back, the working is worked again.
#[test]
fn a_definition_worked_out_at_once_with_steps() {
    let opts = Options { steps: true, ..Options::default() };
    let one = |st: &[&str]| evaluate(st, &opts).pop().unwrap();
    let r = one(&["A = 3 m·50 cm ="]);
    assert_eq!(r.kind, RegionKind::DefineAndShow);
    assert_eq!(r.display.as_deref(), Some("A = 3 m·50 cm = 3 m·0.5 m = 1.5 m²"));
    assert_eq!(r.steps, None);
    for stored in ["A = 3 m·50 cm = 3 m·0.5 m = 1.5 m²", "A = 3 m·50 cm = 3 m·0.5 m"] {
        let again = one(&[stored]);
        assert_eq!((again.kind, again.display.clone(), again.steps.clone()), (r.kind, r.display.clone(), None), "{stored}");
    }
    assert_eq!(one(&["A = 3 m·50 cm = 3 m·0.5 m = 1.5 m²", "A ="]).display.as_deref(), Some("A = 1.5 m²"));
    // New data, worked anew; steps off, the result after `=` again.
    assert_eq!(one(&["A = 3 m·40 cm = 3 m·0.5 m = 1.5 m²"]).display.as_deref(), Some("A = 3 m·40 cm = 3 m·0.4 m = 1.2 m²"));
    assert_eq!(last(&["A = 3 m·50 cm = 3 m·0.5 m"]), "A = 3 m·50 cm = 1.5 m²");
    assert_eq!(last(&["A = 3 m·50 cm = 3 m·0.5 m = 1.5 m²"]), "A = 3 m·50 cm = 1.5 m²");
    // `:=` the same.
    let d = one(&["A := 3 m·50 cm ="]);
    assert_eq!((d.display.as_deref(), d.steps.clone()), (Some("A := 3 m·50 cm = 3 m·0.5 m = 1.5 m²"), None));
    assert_eq!(one(&["A := 3 m·50 cm = 3 m·0.5 m = 1.5 m²"]).display.as_deref(), Some("A := 3 m·50 cm = 3 m·0.5 m = 1.5 m²"));
    assert_eq!(one(&["A := 3 m·50 cm = 3 m·0.5 m"]).display.as_deref(), Some("A := 3 m·50 cm = 3 m·0.5 m = 1.5 m²"));
    // One unit already: the result after `=`, no steps.
    let plain = one(&["A = 3 m·5 m ="]);
    assert_eq!((plain.display.as_deref(), plain.steps), (Some("A = 3 m·5 m = 15 m²"), None));
    // A unit asked for: the result in it, after the working.
    assert_eq!(one(&["A = 3 m·50 cm = cm^2"]).display.as_deref(), Some("A = 3 m·50 cm = 3 m·0.5 m = 15000 cm²"));
}

/// The other uses of `=` are unchanged by the definition worked out at once.
#[test]
fn one_equals_sign_still_solves_checks_and_shows() {
    assert_eq!(last(&["x + 2 = 5"]), "x + 2 = 5 ⇒ x = 3");
    assert_eq!(run(&["a = 2", "b = 2", "a = b"]).pop().unwrap().kind, RegionKind::Check);
    assert!(run(&["a = 2", "b = 3", "a = b"]).pop().unwrap().error.is_some());
    assert_eq!(last(&["a = 2 m", "a ="]), "a = 2 m");
    assert_eq!(last(&["A = 3 m·5 m", "A = cm^2"]), "A = 150000 cm²");
    assert_eq!(last(&["f(x) = 2·x + 1", "f(3) ="]), "f(3) = 7");
    assert_eq!(last(&["F = 10 N", "m = 4 kg", "F = m·a = m/s^2"]), "F = m·a = 2.5 m/s²");
}

/// A calculated table's ordinal column numbers the data rows with something in them: not the
/// header, not a totals row, not an empty row.
#[test]
fn table_rows_are_numbered_in_order() {
    let rows: Vec<Vec<String>> = [vec!["L [m]", "M = L^2"], vec!["4", ""], vec!["", ""], vec!["6", ""], vec!["", "Σ ="], vec!["7", ""]]
        .iter()
        .map(|r| r.iter().map(|s| s.to_string()).collect())
        .collect();
    assert_eq!(crate::ordinals(&rows), vec![None, Some(1), None, Some(2), None, Some(3)]);
    assert!(crate::ordinals(&[]).is_empty());
}

/// Gauss's method (the shoelace formula) in a calculated table: `x[i+1]` is the next row's `x`,
/// wrapping round to the first, so the polygon closes; `i` is the row's number, `n` the rows'.
#[test]
fn table_rows_are_reached_by_index() {
    let rows: Vec<Vec<String>> = [
        vec![
            "x [m]",
            "y [m]",
            "a [m^2] = (x·y[i+1] - x[i+1]·y)/2",
            "s [m^3] = (x + x[i+1])·(x·y[i+1] - x[i+1]·y)/6",
            "t [m^3] = (y + y[i+1])·(x·y[i+1] - x[i+1]·y)/6",
            "k = i/n",
        ],
        vec!["0", "0", "", "", "", ""],
        vec!["4", "0", "", "", "", ""],
        vec!["4", "3", "", "", "", ""],
        vec!["0", "3", "", "", "", ""],
        vec!["", "", "Σ =", "Σ =", "Σ =", ""],
    ]
    .iter()
    .map(|r| r.iter().map(|s| s.to_string()).collect())
    .collect();
    let mut ws = Worksheet::new(Options::default());
    let r = ws.eval_table(&rows);
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    let cell = |row: usize, col: usize| r.updates.iter().find(|(rr, c, _)| *rr == row && *c == col).map(|(_, _, t)| t.clone()).unwrap_or_default();
    assert_eq!(cell(5, 2), "Σ = 12", "area 4 × 3");
    assert_eq!((cell(1, 5), cell(4, 5)), ("0.25".to_string(), "1".to_string()), "i/n");
    // The centroid from the columns: x̄ = Σs / Σa, ȳ = Σt / Σa.
    assert_eq!(ws.eval_statement("x_G = sum(s)/sum(a) =").display.unwrap_or_default().replace(' ', ""), "x_G=sum(s)/sum(a)=2m");
    assert_eq!(ws.eval_statement("y_G = sum(t)/sum(a) =").display.unwrap_or_default().replace(' ', ""), "y_G=sum(t)/sum(a)=1.5m");
    // Cyclic both ways: x[i-1] in the first row is the last row's; a column may read its own
    // earlier rows, and a row not worked out yet says so.
    let rows: Vec<Vec<String>> = [vec!["x", "p = x[i-1]", "c = c[i-1] + x"], vec!["1", "", ""], vec!["2", "", ""], vec!["5", "", ""]]
        .iter()
        .map(|r| r.iter().map(|s| s.to_string()).collect())
        .collect();
    let r = Worksheet::new(Options::default()).eval_table(&rows);
    let cell = |row: usize, col: usize| r.updates.iter().find(|(rr, c, _)| *rr == row && *c == col).map(|(_, _, t)| t.clone()).unwrap_or_default();
    assert_eq!((cell(1, 1), cell(2, 1), cell(3, 1)), ("5".to_string(), "1".to_string(), "2".to_string()));
    assert!(r.errors.iter().any(|(row, c, _)| *row == 1 && *c == 2), "c[0] is the last row's, not worked out yet: {:?}", r.errors);
    // An index that is not a whole number is an error, not a panic.
    let rows: Vec<Vec<String>> = [vec!["x", "q = x[i + 0.5]"], vec!["1", ""]].iter().map(|r| r.iter().map(|s| s.to_string()).collect()).collect();
    assert!(!Worksheet::new(Options::default()).eval_table(&rows).errors.is_empty());
}

/// A defined parameter alone after `=`, of the other side's kind, is that parameter (a check),
/// not a unit spelled the same.
#[test]
fn a_parameter_named_like_a_unit_after_equals_is_checked() {
    let r = run(&["A = 0.5 m²", "b = 1 m", "h = 0.5 m", "b·h = A"]);
    assert_eq!(r[3].error, None, "{:?}", r[3]);
    let r = run(&["N = 12 kN", "F_1 = 4 kN", "F_2 = 6 kN", "F_1 + F_2 = N", "F_3 = 5 kN", "F_3 ="]);
    assert!(r[3].error.is_some(), "10 kN is not 12 kN: {:?}", r[3]);
    assert_eq!(r[5].display.as_deref(), Some("F_3 = 5 kN"), "the working unit stays kN");
    // A parameter of another kind leaves the unit request alone.
    assert_eq!(last(&["m := 3", "1 km = m"]), "1 km = 1000 m");
}

/// Units right after numbers alone, or after a written quantity and `/`, are units even when a
/// parameter has their name.
#[test]
fn units_after_numbers_and_quantities_win_over_parameters() {
    let base = ["m = 400 kg"];
    let after = |s: &str, show: &str| {
        let mut v = base.to_vec();
        v.push(s);
        v.push(show);
        last(&v)
    };
    assert_eq!(after("q = (12 kN)/m", "q ="), "q = 12 kN/m");
    assert_eq!(after("L = [4; 5; 6] m", "L ="), "L = [4; 5; 6] m");
    assert_eq!(after("x = 10^3 m", "x ="), "x = 1000 m");
    // After anything else the parameter still wins.
    assert_eq!(after("y = (2 + 3) m", "y ="), "y = 2000 kg");
}

/// `round` rounds as results are shown and keeps a quantity's unit.
#[test]
fn round_matches_the_number_format_and_keeps_units() {
    assert_eq!(last(&["round(1.005; 2) ="]), "round(1.005; 2) = 1.01");
    assert_eq!(last(&["round(2.675; 2) ="]), "round(2.675; 2) = 2.68");
    assert_eq!(last(&["round(2.345 m; 2) ="]), "round(2.345 m; 2) = 2.35 m");
    assert_eq!(last(&["round(2.345 cm; 2) ="]), "round(2.345 cm; 2) = 2.35 cm");
    assert_eq!(last(&["L = 2.345 km", "round(L; 1) ="]), "round(L; 1) = 2.3 km");
    assert_eq!(last(&["round(-2.5) ="]), "round(-2.5) = -3");
    assert_eq!(last(&["round(30°; 0) ="]), "round(30°; 0) = 30°");
    assert_eq!(last(&["α = 30.46°", "round(α; 1) ="]), "round(α; 1) = 30.5°");
    assert_eq!(last(&["α = 0.5", "round(α; 1; °) ="]), "round(α; 1; °) = 28.6°");
    assert_eq!(last(&["p = 15.6%", "round(p; 0) ="]), "round(p; 0) = 16 %");
    assert_eq!(last(&["T = 20.4 °C", "round(T) ="]), "round(T) = 20 °C");
    assert_eq!(last(&["round(20.6 °C; 0) ="]), "round(20.6 °C; 0) = 21 °C");
    assert_eq!(last(&["T = 20 °C", "round(T; 0; °F) ="]), "round(T; 0; °F) = 68 °F");
    assert_eq!(last(&["floor(2.9) ="]), "floor(2.9) = 2");
    assert_eq!(last(&["floor(-2.1) ="]), "floor(-2.1) = -3");
    assert_eq!(last(&["ceil(2.1) ="]), "ceil(2.1) = 3");
    assert_eq!(last(&["ceil(-2.9) ="]), "ceil(-2.9) = -2");
    assert_eq!(last(&["trunc(-2.9) ="]), "trunc(-2.9) = -2");
    assert_eq!(last(&["floor(0.29; 2) ="]), "floor(0.29; 2) = 0.29");
    assert_eq!(last(&["L = 2.39 m", "floor(L; 0; dm) ="]), "floor(L; 0; dm) = 23 dm");
    assert_eq!(last(&["L = 2.31 m", "ceil(L; 0; dm) ="]), "ceil(L; 0; dm) = 24 dm");
    assert_eq!(last(&["T = -2.3 °C", "trunc(T; 0) ="]), "trunc(T; 0) = -2 °C");
}

/// The prefix is chosen on the number as shown: never `1000 kPa`.
#[test]
fn a_result_rounding_up_to_1000_takes_the_next_prefix() {
    assert_eq!(last(&["999999.9996 Pa ="]), "999999.9996 Pa = 1 MPa");
    assert_eq!(last(&["999.9996 N ="]), "999.9996 N = 1 kN");
    assert_eq!(last(&["999.4 N ="]), "999.4 N = 999.4 N");
}

/// Words in round brackets make a label column, not an unknown unit.
#[test]
fn a_header_with_words_in_brackets_is_a_label() {
    let mut ws = Worksheet::new(Options::default());
    let r = ws.eval_table(&table(&[&["Load (case A)", "F [kN]", "G [kN] = 2*F"], &["x", "3", ""]]));
    assert_eq!(r.errors, vec![]);
    assert_eq!(r.updates, vec![(1, 2, "6".to_string())]);
    // A typo in square brackets is still reported.
    assert!(!ws.eval_table(&table(&[&["F [kNN]"], &["3"]])).errors.is_empty());
}

/// A difference of `[°C]` columns, shown in a `[°C]` column, takes no offset.
#[test]
fn a_temperature_difference_column_is_a_difference() {
    let mut ws = Worksheet::new(Options::default());
    let r = ws.eval_table(&table(&[
        &["T_1 [°C]", "T_2 [°C]", "ΔT [°C] = T_2 - T_1", "T_m [°C] = (T_1 + T_2)/2", "T_3 [°C] = T_1 + ΔT"],
        &["20", "80", "", "", ""],
    ]));
    assert_eq!(r.errors, vec![]);
    assert!(r.updates.contains(&(1, 2, "60".to_string())), "{:?}", r.updates);
    assert!(r.updates.contains(&(1, 4, "80".to_string())), "{:?}", r.updates);
}

/// Powers of a unit past a dimension's never overflow while the hint is worked out.
#[test]
fn huge_unit_powers_in_a_hint_never_overflow() {
    let deep = format!("{}1 m^12{} =", "(".repeat(8), ")^12".repeat(8));
    let r = run(&[&deep]).pop().unwrap();
    assert!(r.error.is_some(), "{r:?}");
}

/// A large data table keeps name lookups fast: every name read is found by index.
#[test]
fn a_large_data_table_keeps_name_lookups_fast() {
    let mut rows = vec![std::iter::once("Case".to_string()).chain((0..9).map(|k| format!("c{k}"))).collect::<Vec<_>>()];
    rows.extend((0..10_000).map(|r| std::iter::once(format!("r{r}")).chain((0..9).map(|_| "1".to_string())).collect()));
    let mut ws = Worksheet::new(Options::default());
    let start = std::time::Instant::now();
    assert_eq!(ws.eval_table_named(&rows, Some(CellNames::ColumnRow)).cells.len(), 90_000);
    let _ = ws.eval_statement(&format!("∑_(i=1)^9999▒({}) =", vec!["π"; 100].join("+")));
    assert!(start.elapsed() < std::time::Duration::from_secs(20), "{:?}", start.elapsed());
}

/// Redefining and removing names keeps the scope's order and its index in step.
#[test]
fn scope_index_follows_removals() {
    let mut s = Scope::new();
    for (n, v) in [("a", 1.0), ("b", 2.0), ("c", 3.0)] {
        s.set(n, Quantity::number(v));
    }
    assert!(s.remove("a").is_some());
    assert!(s.remove("a").is_none());
    s.set("b", Quantity::number(5.0));
    s.set("d", Quantity::number(4.0));
    assert_eq!(s.iter().map(|(n, _)| n).collect::<Vec<_>>(), ["b", "c", "d"]);
    assert!(s.get("c").is_some() && s.get("a").is_none());
}

/// A long table indexed by row stops at the budget instead of copying its columns per cell.
#[test]
fn a_long_table_indexed_by_row_stops_quickly() {
    let mut rows = vec![std::iter::once("x".to_string()).chain((1..10).map(|k| format!("y{k} = x[i+1]"))).collect::<Vec<_>>()];
    rows.extend((0..10_000).map(|_| std::iter::once("1".to_string()).chain((1..10).map(|_| String::new())).collect()));
    let start = std::time::Instant::now();
    let r = Worksheet::new(Options::default()).eval_table(&rows);
    assert!(start.elapsed() < std::time::Duration::from_secs(20), "{:?}", start.elapsed());
    assert!(r.errors.iter().any(|(_, _, e)| matches!(e, CalcError::TooMuchWork)));
}

/// Rounding a number too large to scale keeps it.
#[test]
fn rounding_a_huge_number_keeps_it() {
    let r = run(&["x := round(1e300; 9)"]).pop().unwrap();
    assert_eq!(r.error, None);
    assert!(approx(r.value.unwrap().scalar().unwrap().value, 1e300));
}

#[test]
fn m4_extended_si_prefixes_and_electromagnetism() {
    // Anti-collision: T is Tesla, THz/TW are tera-; d is day, dm/dL/dB are deci-; pF is picofarad; Pa is pascal.
    assert_eq!(last(&["B := 2 T", "Φ := B * 0.5 m² = Wb"]), "Φ := B * 0.5 m² = 1 Wb");
    assert_eq!(last(&["1 THz = GHz"]), "1 THz = 1000 GHz");
    assert_eq!(last(&["1 TW = GW"]), "1 TW = 1000 GW");
    assert_eq!(last(&["1 PW = TW"]), "1 PW = 1000 TW");
    assert_eq!(last(&["1 d = h"]), "1 d = 24 h");
    assert_eq!(last(&["1 day = h"]), "1 day = 24 h");
    assert_eq!(last(&["1 dm = cm"]), "1 dm = 10 cm");
    assert_eq!(last(&["1 dam = m"]), "1 dam = 10 m");
    assert_eq!(last(&["1 dL = mL"]), "1 dL = 100 mL");
    assert_eq!(last(&["1000 pF = nF"]), "1000 pF = 1 nF");
    assert_eq!(last(&["1000 fF = pF"]), "1000 fF = 1 pF");
    assert_eq!(last(&["C := 10 µF", "U := 5 V", "Q := C * U = µC"]), "Q := C * U = 50 µC");
    assert_eq!(last(&["L_ind := 20 mH", "dI := 2 A", "dt := 10 ms", "U_L := L_ind * dI / dt = V"]), "U_L := L_ind * dI / dt = 4 V");
    assert_eq!(last(&["G := 1 / 50 Ω = mS"]), "G := 1 / 50 Ω = 20 mS");
    assert_eq!(last(&["Φ_v := 600 lm", "A := 2 m²", "E_v := Φ_v / A = lx"]), "E_v := Φ_v / A = 300 lx");
}

#[test]
fn m4_chemistry_topography_and_mechanics_units() {
    assert_eq!(last(&["1 atm = Pa"]), "1 atm = 101325 Pa");
    assert_eq!(last(&["760 torr = atm"]), "760 torr = 1 atm");
    assert_eq!(last(&["760 mmHg = atm"]), "760 mmHg = 1 atm");
    assert_eq!(last(&["1 kcal = J"]), "1 kcal = 4184 J");
    assert_eq!(last(&["1 keV = eV"]), "1 keV = 1000 eV");
    assert_eq!(last(&["m_C := 12 u", "m_O := 16 Da", "m_CO := m_C + m_O = Da"]), "m_CO := m_C + m_O = 28 Da");
    assert_eq!(last(&["1 ha = m²"]), "1 ha = 10000 m²");
    assert_eq!(last(&["1 ha = are"]), "1 ha = 100 are");
    assert_eq!(last(&["100 gon = °"]), "100 gon = 90°");
    assert_eq!(last(&["100 grad = °"]), "100 grad = 90°");
    assert_eq!(last(&["60 arcmin = °"]), "60 arcmin = 1°");
    assert_eq!(last(&["3600 arcsec = °"]), "3600 arcsec = 1°");
    assert_eq!(last(&["1 yr = d"]), "1 yr = 365.25 d");
    assert_eq!(last(&["60 rpm / (2*π) = Hz"]), "60 rpm / (2*π) = 1 Hz");
    assert_eq!(last(&["60 rpm = rad/s"]), "60 rpm = 6.283 rad/s");
    assert_eq!(last(&["1 kn * 1 h = km"]), "1 kn * 1 h = 1.852 km");
    assert!(!crate::compatible_units(crate::units::unit("Pa").unwrap().dim).is_empty());
}

#[test]
fn m5_stem_functions_and_unicode_superscripts() {
    assert_eq!(last(&["2¹⁰ ="]), "2¹⁰ = 1024");
    assert_eq!(last(&["5⁰ ="]), "5⁰ = 1");
    assert_eq!(last(&["10⁺³ ="]), "10⁺³ = 1000");
    assert_eq!(last(&["10⁻² ="]), "10⁻² = 0.01");
    assert_eq!(last(&["v := 10 m·s⁻¹ = m/s"]), "v := 10 m·s⁻¹ = 10 m/s");
    assert_eq!(last(&["g_0 := 9.81 m·s⁻² = m/s²"]), "g_0 := 9.81 m·s⁻² = 9.81 m/s²");
    assert_eq!(last(&["cbrt(-27 m³) = m"]), "cbrt(-27 m³) = -3 m");
    assert_eq!(last(&["root(16 m⁴; 4) = m"]), "root(16 m⁴; 4) = 2 m");
    assert_eq!(last(&["root(-32 m⁵; 5) = m"]), "root(-32 m⁵; 5) = -2 m");
    assert_eq!(last(&["log2(1024) ="]), "log2(1024) = 10");
    assert_eq!(last(&["log(81; 3) ="]), "log(81; 3) = 4");
    assert_eq!(last(&["atan2(3 m; 3 m) ="]), "atan2(3 m; 3 m) = 45°");
    assert!(matches!(last_error(&["atan2(3 m; 3 s) ="]), CalcError::DimensionMismatch { .. }));
    assert_eq!(last(&["asinh(sinh(1.5)) ="]), "asinh(sinh(1.5)) = 1.5");
    assert_eq!(last(&["acosh(cosh(2)) ="]), "acosh(cosh(2)) = 2");
    assert_eq!(last(&["atanh(tanh(0.5)) ="]), "atanh(tanh(0.5)) = 0.5");
    assert_eq!(last(&["sign(-15 kN) ="]), "sign(-15 kN) = -1");
    assert_eq!(last(&["mod(17 m; 5 m) = m"]), "mod(17 m; 5 m) = 2 m");
    assert_eq!(last(&["mod(-3; 5) ="]), "mod(-3; 5) = 2");
}

#[test]
fn m5_combinatorics_and_lab_statistics() {
    assert_eq!(last(&["gcd(48; 18; 30) ="]), "gcd(48; 18; 30) = 6");
    assert_eq!(last(&["mcd(48; 18) ="]), "mcd(48; 18) = 6");
    assert_eq!(last(&["lcm(12; 18) ="]), "lcm(12; 18) = 36");
    assert_eq!(last(&["mcm(4; 6; 10) ="]), "mcm(4; 6; 10) = 60");
    assert_eq!(last(&["5! ="]), "5! = 120");
    assert_eq!(last(&["fact(6) ="]), "fact(6) = 720");
    assert_eq!(last(&["binom(10; 3) ="]), "binom(10; 3) = 120");
    // The coefficient as an equation writes it, n over k (Word's linear `(n¦k)`).
    assert_eq!(last(&["(10¦3) ="]), "(10¦3) = 120");
    assert_eq!(last(&["n = 5", "c = 2·(n¦2) ="]), "c = 2·(n¦2) = 20");
    assert_eq!(last(&["n = 5", "((n + 1)¦(n - 1)) ="]), "((n + 1)¦(n - 1)) = 15");
    assert!(matches!(last_error(&["(5¦2¦1) ="]), CalcError::Syntax { .. }));
    assert!(matches!(last_error(&["5¦2 ="]), CalcError::Syntax { .. }));
    assert!(matches!(last_error(&["(5¦) ="]), CalcError::Syntax { .. }));
    let b1000 = run(&["c := binom(1000; 500)"]).pop().unwrap();
    assert_eq!(b1000.error, None);
    assert!(b1000.value.unwrap().scalar().unwrap().value > 2.7e299);
    assert_eq!(last(&["median([10; 2; 30; 4] cm) = cm"]), "median([10; 2; 30; 4] cm) = 7 cm");
    assert_eq!(last(&["var([2; 4; 4; 4; 5; 5; 7; 9] m) = m²"]), "var([2; 4; 4; 4; 5; 5; 7; 9] m) = 4.571 m²");
    assert_eq!(last(&["varp([2; 4; 4; 4; 5; 5; 7; 9] m) = m²"]), "varp([2; 4; 4; 4; 5; 5; 7; 9] m) = 4 m²");
    assert_eq!(last(&["stdevp([2; 4; 4; 4; 5; 5; 7; 9] m) = m"]), "stdevp([2; 4; 4; 4; 5; 5; 7; 9] m) = 2 m");
    assert_eq!(last(&["std([1; 3] s) = s"]), "std([1; 3] s) = 1.414 s");
    assert_eq!(last(&["T := [0; 1; 2; 3] s", "S := [2; 5; 8; 11] m", "v := slope(T; S) = m/s"]), "v := slope(T; S) = 3 m/s");
    assert_eq!(last(&["T := [0; 1; 2; 3] s", "S := [2; 5; 8; 11] m", "s_0 := intercept(T; S) = m"]), "s_0 := intercept(T; S) = 2 m");
    assert_eq!(last(&["T := [0; 1; 2; 3] s", "S := [2; 5; 8; 11] m", "r2(T; S) ="]), "r2(T; S) = 1");
}

#[test]
fn m6_symbolic_polynomial_solver_abs_and_dim_inference() {
    // Degree 1 with multiple occurrences of the unknown
    assert_eq!(last(&["2*x + 3 m = x + 7 m"]), "2*x + 3 m = x + 7 m ⇒ x = 4 m");
    let lin_steps = steps(&["2*x + 3 = x + 7"]).unwrap();
    assert!(!lin_steps.is_empty() && lin_steps.last().unwrap() == "x = 4", "{lin_steps:?}");

    // Degree 2 kinematics: s = v_0 * t + 1/2 * a * t^2 with and without physical constraint `t > 0`
    assert_eq!(last(&["s = 12 m", "v_0 = 2 m/s", "a = 4 m/s^2", "s = v_0*t + 1/2*a*t^2"]), "s = v_0*t + 1/2*a*t^2 ⇒ t = [-3; 2] s");
    assert_eq!(last(&["s = 12 m", "v_0 = 2 m/s", "a = 4 m/s^2", "t > 0", "s = v_0*t + 1/2*a*t^2"]), "s = v_0*t + 1/2*a*t^2 ⇒ t = 2 s");
    assert_eq!(last(&["s = 12 m", "v_0 = 2 m/s", "a = 4 m/s^2", "s = v_0*t + 1/2*a*t^2; t > 0"]), "s = v_0*t + 1/2*a*t^2; t > 0 ⇒ t = 2 s");
    let quad_steps = steps(&["s = 12 m", "v_0 = 2 m/s", "a = 4 m/s^2", "t > 0", "s = v_0*t + 1/2*a*t^2"]).unwrap();
    assert!(quad_steps.iter().any(|l| l.contains('±') && l.contains('√')), "{quad_steps:?}");
    assert_eq!(quad_steps.last().map(String::as_str), Some("t = 2 s"));

    // Dimensional homogeneity of B^2 - 4AC and explicit Δ < 0 error
    assert!(matches!(last_error(&["x^2 + 2 m * x + 1 s = 0"]), CalcError::DimensionMismatch { .. }));
    assert!(matches!(last_error(&["x^2 + 2*x + 5 = 0"]), CalcError::NoSolution(_)));

    // Func::Abs ± branching
    assert_eq!(last(&["abs(x - 3 m) = 5 m"]), "abs(x - 3 m) = 5 m ⇒ x = [-2; 8] m");
    assert_eq!(last(&["abs(x - 3 m) = 5 m; x > 0"]), "abs(x - 3 m) = 5 m; x > 0 ⇒ x = 8 m");
    assert!(matches!(last_error(&["abs(x - 3) = -1"]), CalcError::NoSolution(_)));

    // Numeric fallback dimensional inference on generic powers x^k (`I = b*h^4/12 + ...`) and inverse dims
    assert_eq!(last(&["J = 32 m^5", "b = 12 m", "J = b*h^4/12 + b*h^4/12"]), "J = b*h^4/12 + b*h^4/12 ⇒ h = 2 m");
    assert_eq!(last(&["G_tot = 3 S", "R_1 = 0.5 Ω", "G_tot = 1/R_1 + 1/(2*R_2) + 1/(2*R_2)"]), "G_tot = 1/R_1 + 1/(2*R_2) + 1/(2*R_2) ⇒ R_2 = 1 Ω");
}

/// Rows read with a subscript, as an equation writes them: `y_(i+1)` is column `y` (or `y_i`, a
/// column named for its rows) in the next data row, never wrapping round: in the last row there
/// is no next row, so the cell shows `–` (no error), and what reads it finds no data either.
#[test]
fn table_rows_are_read_by_subscript() {
    let rows = table(&[&["x_i", "y_i", "= x_i·y_(i+1)"], &["1", "3", ""], &["2", "4", ""], &["3", "5", ""], &["Σ =", "Σ =", "Σ ="]]);
    let mut ws = Worksheet::new(Options::default());
    let r = ws.eval_table(&rows);
    assert_eq!(r.errors, vec![]);
    let cell = |row: usize, col: usize| r.updates.iter().find(|u| u.0 == row && u.1 == col).map(|u| u.2.clone()).unwrap_or_default();
    assert_eq!((cell(1, 2), cell(2, 2), cell(3, 2)), ("4".to_string(), "10".to_string(), "–".to_string()));
    // The totals sum what is there.
    assert_eq!((cell(4, 0), cell(4, 2)), ("Σ = 6".to_string(), "Σ = 14".to_string()));
    // A column with a cell that found no data is not a vector after the table.
    assert_eq!(r.columns, vec!["x_i", "y_i"]);

    // Bare column names, the row before, a fixed row, the last row and the row's own value.
    let rows = table(&[
        &["x", "p = x_(i-1)", "f = x_1", "l = x_n", "s = x_i + p", "q = p·2"],
        &["2", "", "", "", "", ""],
        &["5", "", "", "", "", ""],
        &["7", "", "", "", "", ""],
    ]);
    let r = Worksheet::new(Options::default()).eval_table(&rows);
    assert_eq!(r.errors, vec![]);
    let cell = |row: usize, col: usize| r.updates.iter().find(|u| u.0 == row && u.1 == col).map(|u| u.2.clone()).unwrap_or_default();
    assert_eq!((cell(1, 1), cell(2, 1), cell(3, 1)), ("–".to_string(), "2".to_string(), "5".to_string()));
    assert_eq!((cell(1, 2), cell(3, 2)), ("2".to_string(), "2".to_string()));
    assert_eq!((cell(1, 3), cell(2, 3)), ("7".to_string(), "7".to_string()));
    // No data in this row's `p`: `s` and `q` find none either.
    assert_eq!((cell(1, 4), cell(2, 4)), ("–".to_string(), "7".to_string()));
    assert_eq!((cell(1, 5), cell(3, 5)), ("–".to_string(), "10".to_string()));
    // A column read by subscript from a cell that found no data finds none either.
    let rows = table(&[&["x", "p = x_(i+1)", "q = p_(i-1)"], &["1", "", ""], &["2", "", ""]]);
    let r = Worksheet::new(Options::default()).eval_table(&rows);
    assert_eq!(r.errors, vec![]);
    let cell = |row: usize, col: usize| r.updates.iter().find(|u| u.0 == row && u.1 == col).map(|u| u.2.clone()).unwrap_or_default();
    assert_eq!((cell(1, 2), cell(2, 2)), ("–".to_string(), "2".to_string()));

    // A parameter or a column of that very name stays itself; `x[i+1]` still wraps round.
    let mut ws = Worksheet::new(Options::default());
    ws.eval_statement("x_1 = 100");
    let rows = table(&[&["x", "a = x_1", "b = x[i+1]"], &["1", "", ""], &["2", "", ""]]);
    let r = ws.eval_table(&rows);
    assert_eq!(r.errors, vec![]);
    let cell = |row: usize, col: usize| r.updates.iter().find(|u| u.0 == row && u.1 == col).map(|u| u.2.clone()).unwrap_or_default();
    assert_eq!((cell(2, 1), cell(2, 2)), ("100".to_string(), "1".to_string()));

    // A dash in an input cell is no value: the row is skipped like an empty one.
    let rows = table(&[&["x", "d = 2·x"], &["–", ""], &["3", ""]]);
    let r = Worksheet::new(Options::default()).eval_table(&rows);
    assert_eq!(r.errors, vec![]);
    assert_eq!(r.updates, vec![(2, 1, "6".to_string())]);
    for text in ["", "-", "–", "—", "−", " – "] {
        assert!(crate::table::is_blank(text), "{text:?}");
    }
    assert!(!crate::table::is_blank("-3"));
}

/// An unknown alone on the right of a formula is solved like one on the left: the formula is
/// turned round first, as an isolation step, then substituted and worked out. A unit name alone
/// there (`A`, `S`) is the unknown when the formula is of another kind.
#[test]
fn an_unknown_alone_on_the_right_is_solved() {
    let data = ["h = 2 m", "r = 0.75 m"];
    fn with<'a>(data: &[&'a str], last: &'a str) -> Vec<&'a str> {
        let mut v = data.to_vec();
        v.push(last);
        v
    }
    let with = |last: &'static str| with(&data, last);
    for name in ["A", "S", "Area", "x"] {
        let statement: &'static str = Box::leak(format!("h*r = {name}").into_boxed_str());
        let r = run(&with(statement)).pop().unwrap();
        assert_eq!((r.kind, r.name.as_deref(), r.error), (RegionKind::Solved, Some(name), None), "{statement}");
        assert_eq!(r.display, Some(format!("h*r = {name} ⇒ {name} = 1.5 m²")));
        assert_eq!(steps(&with(statement)).unwrap(), [format!("{name} = h·r"), format!("{name} = (2 m)·(0.75 m)"), format!("{name} = 1.5 m²")]);
        assert_eq!(inline(&with(statement)), format!("h*r = {name} ⇒ {name} = h·r = (2 m)·(0.75 m) = 1.5 m²"));
    }
    // Defined so, the unknown is a parameter for what follows.
    assert_eq!(last(&with("h*r = A")).as_str(), "h*r = A ⇒ A = 1.5 m²");
    let mut sheet = with("h*r = A");
    sheet.push("A = cm^2");
    assert_eq!(last(&sheet), "A = 15000 cm²");
    // Inside the right side, as before; the value asked for in a unit.
    assert_eq!(inline(&with("h*r = 2*x")), "h*r = 2*x ⇒ x = h·r/2 = (2 m)·(0.75 m)/2 = 0.75 m²");
    assert_eq!(last(&with("h*r = A = cm^2")), "h*r = A = 15000 cm²");
    // Data written the other way round stay a definition; a unit of the same kind is still a
    // unit to show in, and a parameter alone before `=` still asks for one.
    let r = run(&["0.75 m = r"]).pop().unwrap();
    assert_eq!((r.kind, r.display), (RegionKind::Definition, None));
    assert_eq!(last(&with("h*r = cm^2")), "h*r = 15000 cm²");
    assert!(matches!(last_error(&["L = 2 m", "L = s"]), CalcError::WrongUnit { .. }));
}

/// Inverse trigonometric and hyperbolic functions: `asin acos atan asinh acosh atanh`, also
/// `arcsin`…, and `sin⁻¹` written with the power on the name (typed or built up, Word's function
/// application U+2061 before the argument). Steps write them as the Equation tab does, the power on
/// the name (`sin^(−1)⁡(…)`); `x⁻¹` stays a power.
#[test]
fn inverse_trigonometric_functions_in_every_form() {
    for (written, value) in [
        ("asin(0.5)", "30°"),
        ("arcsin(0.5)", "30°"),
        ("sin⁻¹(0.5)", "30°"),
        ("sin^-1(0.5)", "30°"),
        ("sin^(-1)(0.5)", "30°"),
        ("sin^(−1)\u{2061}(0.5)", "30°"),
        ("sin^(−1)\u{2061}0.5", "30°"),
        ("acos(0.5)", "60°"),
        ("arccos(0.5)", "60°"),
        ("cos⁻¹(0.5)", "60°"),
        ("cos^(−1)\u{2061}(0.5)", "60°"),
        ("atan(1)", "45°"),
        ("arctan(1)", "45°"),
        ("tan⁻¹(1)", "45°"),
        ("tan^-1(1)", "45°"),
        ("tan^(−1)\u{2061}(1)", "45°"),
        ("asinh(0)", "0"),
        ("arsinh(0)", "0"),
        ("sinh⁻¹(0)", "0"),
        ("acosh(1)", "0"),
        ("cosh^(−1)\u{2061}(1)", "0"),
        ("atanh(0)", "0"),
        ("tanh⁻¹(0)", "0"),
    ] {
        assert_eq!(last(&[&format!("{written} =")]), format!("{written} = {value}"), "{written}");
    }
    // The user's equation, built up: α = sin⁻¹((R − r)/(R + r)); the working writes `asin`.
    let sheet = ["R = 3 m", "r = 1 m", "α = sin^(−1)\u{2061}((R−r)/(R+r))"];
    assert_eq!(steps(&sheet).unwrap(), ["= asin\u{2061}(((3 m) - (1 m))/((3 m) + (1 m)))", "= 30°"]);
    assert_eq!(
        inline(&["R = 3 m", "r = 1 m", "α = sin⁻¹((R - r)/(R + r))"]),
        "α = sin⁻¹((R - r)/(R + r)) = asin\u{2061}(((3 m) - (1 m))/((3 m) + (1 m))) = 30°"
    );
    // Solving for an angle writes the inverse with its `a`.
    assert_eq!(inline(&["y = 0.5", "y = sin(α)"]), "y = sin(α) ⇒ α = asin\u{2061}(y) = asin\u{2061}(0.5) = 30°");
    // Functions applied the Word way, and powers of them.
    assert_eq!(last(&["x = 2", "sin\u{2061}x ="]), "sin\u{2061}x = 0.909");
    assert_eq!(last(&["x = 2", "cos²(x) + sin^2(x) ="]), "cos²(x) + sin^2(x) = 1");
    // A power -1 elsewhere is a power; a function without an inverse, or another negative
    // power on the name, is an error.
    assert_eq!(last(&["x = 2", "x^-1 ="]), "x^-1 = 0.5");
    assert_eq!(last(&["x = 2", "x⁻¹ ="]), "x⁻¹ = 0.5");
    assert_eq!(last(&["x = 2", "sin(x)^-1 ="]), "sin(x)^-1 = 1.1");
    assert_eq!(last(&["60 min^-1 ="]), "60 min^-1 = 1 Hz");
    assert!(run(&["ln⁻¹(2) ="]).pop().unwrap().error.is_some());
    assert!(run(&["sin^-2(1) ="]).pop().unwrap().error.is_some());
    assert!(run(&["sin⁻¹ ="]).pop().unwrap().error.is_some());
}

/// A parameter the reader only saw as a value is written as that value where a calculation
/// reads it (the engine asks for it: exercise data shown only by an inline value).
#[test]
fn parameters_shown_as_values() {
    let mut ws = Worksheet::new(Options { steps: true, ..Options::default() });
    for s in ["h = 2 m", "r = 0.75 m", "k = 3", "f(x) = x*h"] {
        ws.eval_statement(s);
    }
    let h = |n: &str| n == "h" || n == "k";
    assert_eq!(ws.with_values("A = h*r", &h).as_deref(), Some("A = (2 m)*r"));
    assert_eq!(ws.with_values("A = h*r = (2 m)·(0.75 m) = 1.5 m²", &h).as_deref(), Some("A = (2 m)*r = (2 m)·(0.75 m) = 1.5 m²"));
    assert_eq!(
        ws.with_values("h*r = A ⇒ A = h·r = (2 m)·(0.75 m) = 1.5 m²", &h).as_deref(),
        Some("(2 m)*r = A ⇒ A = (2 m)·r = (2 m)·(0.75 m) = 1.5 m²")
    );
    assert_eq!(ws.with_values("B = k·h^2 + max(h; r)", &h).as_deref(), Some("B = 3·(2 m)^2 + max((2 m); r)"));
    // Left alone: a name alone on a side, what := defines, a unit after a number, other names,
    // a function's head.
    for t in ["h =", "h = 3 m", "h ≤ 3 m", "h := 2·r", "t = 3 h", "A = r·2", "g(h) = h + 1", "= (2 m)·(0.75 m)", "A = h·r ⚠ $"] {
        assert_eq!(ws.with_values(t, &h), None, "{t}");
    }
    assert_eq!(ws.with_values("A = h*r", &|_| false), None);
}

#[test]
fn a_call_shown_with_its_result_is_read_back_as_a_call() {
    // `f(a) =` refreshed to `f(a) = -4`, or `f(a) = f(0) = -4` with its working, must not
    // redefine `f` as a constant when read back.
    for shown in ["f(a) = -4", "f(a) = f(0) = -4", "f(a) = 7 m"] {
        let r = run(&["f(x) = x^2 - 4", "a = 0", shown, "f(3) ="]);
        assert_eq!(r.last().and_then(|r| r.display.clone()).as_deref(), Some("f(3) = 5"), "{shown}");
    }
    // Shown in a unit, `f(a) = kN·m` asks for the call's value, not a constant function.
    let r = run(&["M(x) = (30 kN)·x", "a = 2 m", "M(a) = kN·m", "M(1 m) = kN·m"]);
    let shown: Vec<Option<String>> = r.iter().map(|r| r.display.clone()).collect();
    assert_eq!(shown.get(2).cloned().flatten().as_deref(), Some("M(a) = 60 kN·m"), "{shown:?}");
    assert_eq!(shown.get(3).cloned().flatten().as_deref(), Some("M(1 m) = 30 kN·m"), "{shown:?}");
    // An unknown parameter still defines a function, even with a number as its body.
    assert_eq!(last(&["g(u) = 4", "g(9) ="]), "g(9) = 4");
    assert_eq!(last(&["x = 2", "h(x) = x^2", "h(3) ="]), "h(3) = 9");
}

/// `ceil` and `floor` work on the number's 15 significant digits: the binary noise below them
/// (`0.1 + 0.2` is `0.30000000000000004`) is nothing to round away.
#[test]
fn ceil_and_floor_ignore_binary_noise() {
    assert_eq!(last(&["ceil(0.1 + 0.2; 1) ="]), "ceil(0.1 + 0.2; 1) = 0.3");
    assert_eq!(last(&["ceil(4.35·100) ="]), "ceil(4.35·100) = 435");
    assert_eq!(last(&["floor(-4.35·100) ="]), "floor(-4.35·100) = -435");
    assert_eq!(last(&["floor(-(0.1 + 0.2); 1) ="]), "floor(-(0.1 + 0.2); 1) = -0.3");
    // Digits that are the number's own are still rounded away.
    assert_eq!(last(&["ceil(0.301; 1) ="]), "ceil(0.301; 1) = 0.4");
    assert_eq!(last(&["floor(-0.301; 1) ="]), "floor(-0.301; 1) = -0.4");
    assert_eq!(last(&["ceil(435.000001) ="]), "ceil(435.000001) = 436");
}

/// A numeric solve gives roots only: a side that fades away (towards infinity, or underflowing
/// to 0) solves nothing, and never hides the root there is.
#[test]
fn a_numeric_solve_takes_no_fading_value_for_a_root() {
    assert_eq!(last(&["1/x + 1/x^2 = 0"]), "1/x + 1/x^2 = 0 ⇒ x = -1");
    assert_eq!(last(&["x·e^(-x) + e^(-x) = 0"]), "x·e^(-x) + e^(-x) = 0 ⇒ x = -1");
    for none in ["e^(-x) + e^(-2·x) = 0", "e^x + e^(2·x) = 0", "e^(-x^2) + e^(-2·x^2) = 0"] {
        assert_eq!(last_error(&[none]), CalcError::NoSolution("x".to_string()), "{none}");
    }
    // Roots that only touch zero are still found, and as near as the function lets them be.
    assert_eq!(last(&["x^3 - 6·x^2 + 12·x - 8 = 0"]), "x^3 - 6·x^2 + 12·x - 8 = 0 ⇒ x = 2");
    assert_eq!(last(&["(x - 3)^4·e^x = 0"]), "(x - 3)^4·e^x = 0 ⇒ x = 3");
    assert_eq!(last(&["(x - 2)^2·(x^2 + 5)·e^x = 0"]), "(x - 2)^2·(x^2 + 5)·e^x = 0 ⇒ x = 2");
    assert_eq!(last(&["cos(x)·cos(x) - 2·cos(x) + 1 = 0"]), "cos(x)·cos(x) - 2·cos(x) + 1 = 0 ⇒ x = 0");
    assert_eq!(last(&["x^3 + x = 10"]), "x^3 + x = 10 ⇒ x = 2");
}

/// With decimal commas the working writes its numbers as the results beside it do.
#[test]
fn the_working_writes_decimal_commas() {
    let opts = Options { decimal_comma: true, steps: true, ..Options::default() };
    let shown = |s: &[&str]| evaluate(s, &opts).pop().and_then(|r| r.display).unwrap_or_default();
    assert_eq!(shown(&["x = 2,5", "y = x·1,5 ="]), "y = x·1,5 = 2,5·1,5 = 3,75");
    assert_eq!(shown(&["x = 2,5 m", "y = x·1,5 + 0,25 m ="]), "y = x·1,5 + 0,25 m = (2,5 m)·1,5 + 0,25 m = 4 m");
    assert_eq!(shown(&["x = 0,5", "y = x^0,5 ="]), "y = x^0,5 = 0,5^(0,5) = 0,707");
    // The steps of a solved equation too.
    assert_eq!(shown(&["x = 2,5", "2,5·z = x"]), "2,5·z = x ⇒ z = x/2,5 = 2,5/2,5 = 1");
    assert_eq!(
        shown(&["x = 2,5", "z^2 + 1,5·z = x"]),
        "z^2 + 1,5·z = x ⇒ z² + 1,5·z - x = 0 ⇒ z = (-1,5 ± √(1,5² - 4·(-x)))/2 = (-1,5 ± √(1,5² - 4·(-2,5)))/2 = [-2,5; 1]"
    );
    // Read back, what was shown is the same calculation.
    let worked = shown(&["x = 2,5", "y = x·1,5 ="]);
    assert_eq!(shown(&["x = 2,5", &worked]), worked);
    let solved = shown(&["x = 2,5", "2,5·z = x"]);
    assert_eq!(shown(&["x = 2,5", &solved]), solved);
    // Without them nothing changes.
    let plain = Options { steps: true, ..Options::default() };
    assert_eq!(evaluate(&["x = 2.5", "y = x·1.5 ="], &plain).pop().and_then(|r| r.display).as_deref(), Some("y = x·1.5 = 2.5·1.5 = 3.75"));
}

/// A column's totals read like its cells: in the unit a formula's values carry (`%`, `°`), and
/// as differences where the cells are differences of temperatures.
#[test]
fn table_totals_are_shown_as_their_cells_are() {
    let mut ws = Worksheet::new(Options::default());
    let rows =
        table(&[&["p [%]", "α [°]", "q = p·2", "β = 90° - α"], &["15", "30", "", ""], &["20", "40", "", ""], &["mean =", "Σ =", "Σ =", "max ="]]);
    let r = ws.eval_table(&rows);
    assert_eq!(r.errors, vec![]);
    for cell in [
        (1, 2, "30 %"),
        (2, 2, "40 %"),
        (1, 3, "60°"),
        (2, 3, "50°"),
        (3, 0, "mean = 17.5"),
        (3, 1, "Σ = 70"),
        (3, 2, "Σ = 70 %"),
        (3, 3, "max = 60°"),
    ] {
        assert!(r.updates.contains(&(cell.0, cell.1, cell.2.to_string())), "{cell:?}: {:?}", r.updates);
    }
    let mut ws = Worksheet::new(Options::default());
    let rows = table(&[
        &["T_1 [°C]", "T_2 [°C]", "D [°C] = T_2 - T_1"],
        &["20", "80", ""],
        &["30", "50", ""],
        &["mean =", "max =", "Σ ="],
        &["", "", "mean ="],
    ]);
    let r = ws.eval_table(&rows);
    assert_eq!(r.errors, vec![]);
    for cell in [(1, 2, "60"), (2, 2, "20"), (3, 0, "mean = 25"), (3, 1, "max = 80"), (3, 2, "Σ = 80"), (4, 2, "mean = 40")] {
        assert!(r.updates.contains(&(cell.0, cell.1, cell.2.to_string())), "{cell:?}: {:?}", r.updates);
    }
}

/// In a table a temperature written in a formula (`20 °C`) is absolute, as in a statement: less
/// it, a column's temperature is a difference.
#[test]
fn a_temperature_written_in_a_column_formula_is_absolute() {
    assert_eq!(last(&["T = 25 °C", "D = T - 20 °C", "D = °C"]), "D = 5 °C");
    let mut ws = Worksheet::new(Options::default());
    let rows = table(&[&["T [°C]", "D [°C] = T - 20 °C", "U [°C] = T + 5 K"], &["25", "", ""], &["20", "", ""]]);
    let r = ws.eval_table(&rows);
    assert_eq!(r.errors, vec![]);
    assert_eq!(r.updates, vec![(1, 1, "5".to_string()), (1, 2, "30".to_string()), (2, 1, "0".to_string()), (2, 2, "25".to_string())]);
}

/// A derivative is taken at the scale the function varies on, not at one fixed step: a time
/// constant in microseconds, a wavelength in millimetres.
#[test]
fn derivatives_follow_the_scale_of_the_function() {
    assert_eq!(last(&["τ = 2 µs", "f(t) = e^(-t/τ)", "f′(0 s)·τ ="]), "f′(0 s)·τ = -1");
    assert_eq!(last(&["τ = 2 µs", "f(t) = e^(-t/τ)", "f′(2 µs)·τ ="]), "f′(2 µs)·τ = -0.368");
    assert_eq!(last(&["f(x) = sin(x/(1 mm))", "f′(0 mm)·1 mm ="]), "f′(0 mm)·1 mm = 1");
    assert_eq!(last(&["f(x) = sin(1000·x)", "f′(0) ="]), "f′(0) = 1000");
    assert_eq!(last(&["τ = 2 µs", "f(t) = e^(-t/τ)", "f″(0 s)·τ^2 ="]), "f″(0 s)·τ^2 = 1");
    // At the usual scale nothing changes.
    assert_eq!(last(&["f(x) = x^2 - 4", "f′(3) ="]), "f′(3) = 6");
    assert_eq!(last(&["f(x) = x^3", "f″(2) ="]), "f″(2) = 12");
    assert_eq!(last(&["f(x) = x^2", "f′(0) ="]), "f′(0) = 0");
    assert_eq!(last(&["f(x) = e^x", "f″(0) ="]), "f″(0) = 1");
}

/// Found in review: a small slope or curvature on a large value (a pressure with its offset)
/// did not settle at the first step, and at the smaller ones it was taken for rounding: 0.
#[test]
fn a_small_derivative_on_a_large_value_is_not_zero() {
    assert_eq!(last(&["f(x) = 101325 + 0.5·x^2", "f″(1) ="]), "f″(1) = 1");
    assert_eq!(last(&["f(x) = 1000 + 0.001·x^2", "f″(1) ="]), "f″(1) = 0.002");
    assert_eq!(last(&["f(x) = 100000 + 0.002·x", "f′(1) ="]), "f′(1) = 0.002");
    // A constant's derivative is still nothing but rounding.
    assert_eq!(last(&["f(x) = 101325 + 0·x", "f′(1) ="]), "f′(1) = 0");
    assert_eq!(last(&["f(x) = 101325 + 0·x", "f″(1) ="]), "f″(1) = 0");
}

/// A definite integral that does not settle is an error, as an improper one is: never the
/// number the last refinement happened to give.
#[test]
fn a_definite_integral_that_does_not_settle_is_an_error() {
    for diverging in ["∫_0^1 1/x dx =", "∫_0^1 1/x^2 dx =", "∫_0^1 x^(-0.99) dx =", "∫_0^10000 sin(x)^2 dx ="] {
        assert_eq!(last_error(&[diverging]), CalcError::Diverges, "{diverging}");
    }
    // Singular at a limit but integrable, a kink, a step: still numbers.
    assert_eq!(last(&["∫_0^1 1/√x dx ="]), "∫_0^1 1/√x dx = 2");
    assert_eq!(last(&["∫_0^1 ln(x) dx ="]), "∫_0^1 ln(x) dx = -1");
    assert_eq!(last(&["∫_0^2 |x - 1| dx ="]), "∫_0^2 |x - 1| dx = 1");
    assert_eq!(last(&["∫_0^10 floor(x) dx ="]), "∫_0^10 floor(x) dx = 45");
    assert_eq!(last(&["∫_0^1000 sin(x)^2 dx ="]), "∫_0^1000 sin(x)^2 dx = 499.767");
    assert_eq!(last(&["∫_0^1 sin(1/x) dx ="]), "∫_0^1 sin(1/x) dx = 0.504");
}

/// The display of `statement` after `data`, calculated and then calculated again from what the
/// first pass wrote, as a document is: both passes' text.
fn twice(data: &[&str], statement: &str, opts: &Options) -> (String, String) {
    let pass = |text: &str| {
        let mut all = data.to_vec();
        all.push(text);
        let r = evaluate(&all, opts).pop().unwrap();
        assert_eq!(r.error, None, "{text}");
        r.display.unwrap_or_else(|| text.to_string())
    };
    let first = pass(statement);
    let second = pass(&first);
    (first, second)
}

/// A built-up equation has no spaces: `c=5!=` is a factorial and the `=` that shows it, never
/// `c = 5 ≠`.
#[test]
fn a_factorial_before_equals_is_not_a_comparison() {
    assert_eq!(last(&["c=5!="]), "c=5! = 120");
    assert_eq!(last(&["5!="]), "5! = 120");
    assert_eq!(last(&["n=5", "n!="]), "n! = 120");
    assert_eq!(last(&["n=4", "(n+1)!="]), "(n+1)! = 120");
    assert_eq!(last(&["n=3", "n!!="]), "n!! = 720");
    assert_eq!(last(&["c:=5!="]), "c:=5! = 120");
    // Read back, the result is a result: the statement is stable.
    assert_eq!(last(&["c=5!=120"]), "c=5! = 120");
    assert_eq!(last(&["5!=99"]), "5! = 120");
    let r = run(&["n=5", "n!=120"]).pop().unwrap();
    assert_eq!((r.kind, r.error), (RegionKind::Evaluation, None));
    // An equation in a factorial, and a check of one.
    assert_eq!(run(&["x=4!"])[0].value.clone().unwrap().scalar().unwrap().value, 24.0);
    assert_eq!(last_error(&["a=7", "3!=a"]), CalcError::NotEqual { left: "6".to_string(), right: "7".to_string() });
    // Not equal: the sign, or `!=` set apart from what is before it.
    assert_eq!(last(&["a=5", "a != 3"]), "a != 3 ⇒ 5 ≠ 3 ✓");
    assert_eq!(last(&["a=5", "a ≠ 3"]), "a ≠ 3 ⇒ 5 ≠ 3 ✓");
    assert_eq!(last(&["a=5", "a≠3"]), "a≠3 ⇒ 5 ≠ 3 ✓");
    assert_eq!(last(&["a=5", "(a + 1) != 3"]), "(a + 1) != 3 ⇒ 6 ≠ 3 ✓");
}

/// The working of a sum never writes a value for the variable it runs over, and what it writes
/// reads back: the statement is the same from the second calculation on.
#[test]
fn the_working_leaves_a_sums_variable_alone() {
    let opts = Options { steps: true, ..Options::default() };
    let range = ["i = 1..5", "k = 2"];
    for (statement, shown) in [
        ("∑_i▒i² =", "∑_i▒i² = 55"),
        ("S = ∑_i▒i² =", "S = ∑_i▒i² = 55"),
        ("∑_i▒k·i² =", "∑_i▒k·i² = ∑_i▒(2·i²) = 110"),
        ("S = ∑_i▒k·i² =", "S = ∑_i▒k·i² = ∑_i▒(2·i²) = 110"),
        ("S = ∑_(i=1)^3▒k·i² =", "S = ∑_(i=1)^3▒k·i² = ∑_(i=1)^(3)▒(2·i²) = 28"),
        ("∏_(k=1)^4▒k =", "∏_(k=1)^4▒k = 24"),
    ] {
        let (first, second) = twice(&range, statement, &opts);
        assert_eq!(first, shown);
        assert_eq!(second, shown, "read back: {statement}");
    }
    // The variable of an integral is its own too, whatever is defined under its name.
    let (first, second) = twice(&["x = 3", "k = 2"], "∫_0^1 k·x dx =", &opts);
    assert_eq!(first, "∫_0^1 k·x dx = ∫_(0)^(1)▒〖2·x dx〗 = 1");
    assert_eq!(second, first);
    // On lines: no line of working for a sum of its variable alone.
    assert_eq!(steps(&["i = 1..5", "S = ∑_i▒i² ="]), None);
}

/// A stale result in scientific form is skipped with its exponent in brackets too, as the linear
/// text of a built-up equation has it.
#[test]
fn a_stale_result_in_scientific_form_is_refreshed() {
    let x = ["x = 0.000012 m", "y = 0.000012"];
    let with = |s: &str| {
        let mut v = x.to_vec();
        v.push(s);
        let r = run(&v).pop().unwrap();
        assert_eq!(r.error, None, "{s}");
        r.display.unwrap_or_default()
    };
    let shown = with("y =");
    assert_eq!(shown, "y = 1.2·10^-5");
    assert_eq!(with("y = 1.2·10^-5"), shown);
    assert_eq!(with("y = 1.2·10^(-5)"), shown);
    assert_eq!(with("y = 9.9·10^(−7)"), shown);
    assert_eq!(with("y = -1.2·10^(+5)"), shown);
    assert_eq!(with("2·x = 1.2·10^(-5) mm"), "2·x = 0.024 mm");
    assert_eq!(with("z = 2·y = 1.2·10^(-5)"), "z = 2·y = 2.4·10^-5");
    assert_eq!(with("y·1 kN = 9·10^(5) N"), "y·1 kN = 0.012 N");
    // Brackets that are not an exponent's are no stale number.
    assert!(run(&["y = 0.000012", "y = 1.2·10^(-5"]).pop().unwrap().error.is_some());
}

/// The `60 K` written after a difference of temperatures, read back, does not turn the
/// temperatures' working unit to kelvin: the statement and those after it are stable.
#[test]
fn a_temperature_difference_read_back_keeps_the_working_unit() {
    let opts = Options { steps: true, ..Options::default() };
    let t = ["T_1 = 20 °C", "T_2 = 80 °C"];
    let (first, second) = twice(&t, "ΔT = T_2 - T_1 =", &opts);
    assert_eq!(first, "ΔT = T_2 - T_1 = (80 °C) - (20 °C) = 60 K");
    assert_eq!(second, first);
    let (first, second) = twice(&t, "T_2 - T_1 =", &opts);
    assert_eq!(first, "T_2 - T_1 = (80 °C) - (20 °C) = 60 K");
    assert_eq!(second, first);
    // Asked for in K, a difference still leaves the others in °C.
    let (first, second) = twice(&t, "ΔT = T_2 - T_1 = K", &opts);
    assert_eq!(first, "ΔT = T_2 - T_1 = (80 °C) - (20 °C) = 60 K");
    assert_eq!(second, first);
    for stale in ["ΔT = T_2 - T_1 = 60 K", "T_2 - T_1 = 60 K", "T_1 + T_2 = 646.3 K", "D := T_2 - T_1 = 60 K"] {
        assert_eq!(last(&[t[0], t[1], stale, "T_1 ="]), "T_1 = 20 °C", "{stale}");
    }
    // An absolute temperature asked for in K is a request, a number before it or not.
    assert_eq!(last(&[t[0], "T_1 = K", "T_1 ="]), "T_1 = 293.15 K");
    assert_eq!(last(&[t[0], "T_1 = 293.15 K", "T_1 ="]), "T_1 = 293.15 K");
    assert_eq!(last(&[t[0], t[1], "ΔT = T_2 - T_1 = °F", "T_1 ="]), "T_1 = 68 °F");
}

/// `Σ =` under a column of absolute temperatures adds the numbers the column shows.
#[test]
fn a_temperature_column_sums_its_readings() {
    let mut ws = Worksheet::new(Options::default());
    let rows = table(&[
        &["T [°C]", "F [°F]", "K [K]"],
        &["20", "68", "293.15"],
        &["30", "86", "303.15"],
        &["Σ =", "Σ =", "Σ ="],
        &["mean =", "mean =", "max ="],
    ]);
    let r = ws.eval_table(&rows);
    assert_eq!(r.errors, vec![]);
    assert_eq!(
        r.updates,
        vec![
            (3, 0, "Σ = 50".to_string()),
            (3, 1, "Σ = 154".to_string()),
            (3, 2, "Σ = 596.3".to_string()),
            (4, 0, "mean = 25".to_string()),
            (4, 1, "mean = 77".to_string()),
            (4, 2, "max = 303.15".to_string())
        ]
    );
}

/// The linear text of equations built from the forms the docs give (`calc.insert {"text": …}`;
/// `crates/doc/tests/calc_linear_forms.rs` pins what is built): they are calculated.
#[test]
fn forms_built_from_text_are_calculated() {
    // `β = sin⁻¹((R − r)/(R + r))`, `sin²(30°)`, `cos²α + sin²α`.
    assert_eq!(last(&["R = 3 m", "r = 1 m", "β=sin^(−1)\u{2061}((R−r)/(R+r))", "β ="]), "β = 30°");
    assert_eq!(last(&["sin^2\u{2061}(30°)="]), "sin^2\u{2061}(30°) = 0.25");
    assert_eq!(last(&["α=20°", "cos^2\u{2061}α+sin^2\u{2061}α="]), "cos^2\u{2061}α+sin^2\u{2061}α = 1");
    // `∫_0^1 x^2 + 1 dx`, `∑_(i=1)^3 i²`: the operand follows an empty one.
    assert_eq!(last(&["∫_0^1▒()x^2+1dx="]), "∫_0^1▒()x^2+1dx = 1.333");
    assert_eq!(last(&["∫_0^1▒〖〗x^2+1dx="]), "∫_0^1▒〖〗x^2+1dx = 1.333");
    assert_eq!(last(&["∑_(i=1)^3▒()i²="]), "∑_(i=1)^3▒()i² = 14");
    assert_eq!(last(&["F=∑_(i=1)^3▒()i·2 kN="]), "F=∑_(i=1)^3▒()i·2 kN = 12 kN");
    // Nothing after it is still no operand.
    assert!(matches!(last_error(&["∑_(i=1)^3▒()="]), CalcError::Syntax { .. }));
    assert!(matches!(last_error(&["∫_0^1▒()="]), CalcError::Syntax { .. }));
}

#[test]
fn the_working_writes_a_sum_over_known_values_as_its_total() {
    let mut ws = Worksheet::new(Options { steps: true, ..Options::default() });
    let rows = table(&[
        &["i", "A_i", "x_i", "y_i", "= A_i·x_i", "= A_i·y_i"],
        &["1", "3", "5", "3", "", ""],
        &["2", "6", "4", "9", "", ""],
        &["Σ =", "Σ =", "", "", "Σ =", "Σ ="],
    ]);
    let r = ws.eval_table(&rows);
    assert_eq!(r.errors, vec![]);
    // The sums are the table's totals (9, 39), not the columns written out.
    let shown = ws.eval_statement("x_g = (∑A_i·x_i)/(∑A_i) =");
    assert_eq!(shown.display.as_deref(), Some("x_g = (∑A_i·x_i)/(∑A_i) = 39/9 = 4.333"), "{shown:?}");
    // With a unit, the total carries it; a sum with limits over scalars keeps its working.
    ws.eval_statement("L = [2; 3] m");
    assert_eq!(ws.eval_statement("2·∑L =").display.as_deref(), Some("2·∑L = 2·(5 m) = 10 m"));
    ws.eval_statement("n = 3");
    assert_eq!(ws.eval_statement("∑_(k=1)^n▒k =").display.as_deref(), Some("∑_(k=1)^n▒k = ∑_(k=1)^(3)▒(k) = 6"));
    // A sum that is the whole formula: its total is the result, with no working.
    assert_eq!(ws.eval_statement("∑A_i =").display.as_deref(), Some("∑A_i = 9"));
}

/// An unknown inside a user function's call is solved with the dimension the function's body
/// gives it, and an interval after `;` picks the root inside it.
#[test]
fn an_unknown_in_a_call_and_an_interval_for_its_root() {
    assert_eq!(last(&["T(x) = (30 kN) - (10 kN/m)·x", "0 kN = T(x_1)"]), "0 kN = T(x_1) ⇒ x_1 = 3 m");
    assert_eq!(last(&["0 kN = (30 kN) - (5 kN/m^2)·x_1^2; 0 m ≤ x_1 ≤ 6 m", "x_1 ="]), "x_1 = 2.449 m");
    assert_eq!(last(&["0 kN = (30 kN) - (5 kN/m^2)·x_1^2; 6 m ≥ x_1 > 0 m", "x_1 ="]), "x_1 = 2.449 m");
    let shown = last(&["T(x) = (30 kN) - (5 kN/m^2)·x^2", "0 kN = T(x_1); 0 m ≤ x_1 ≤ 6 m"]);
    assert_eq!(shown, "0 kN = T(x_1); 0 m ≤ x_1 ≤ 6 m ⇒ x_1 = 2.449 m");
    // The root substituted in the call opened into its law: one pair of parentheses.
    let opts = Options { steps: true, ..Options::default() };
    let r = evaluate(&["T(x) = (30 kN) - (5 kN/m^2)·x^2", "0 kN = T(x_1); 0 m ≤ x_1 ≤ 6 m", "M(x) = (30 kN)·x", "M(x_1) = kN·m"], &opts);
    let shown = r.last().and_then(|r| r.display.clone()).unwrap_or_default();
    assert_eq!(shown, "M(x_1) = 30 kN·x_1 = 30 kN·(2.449 m) = 73.485 kN·m");
    let shown = last(&["T(x) = (30 kN) - (5 kN/m^2)·x^2", "0 kN = T(x_1); 0 m ≤ x_1 ≤ 6 m"]);
    // Read back as written, it solves the same.
    assert_eq!(last(&["T(x) = (30 kN) - (5 kN/m^2)·x^2", &shown, "x_1 ="]), "x_1 = 2.449 m");
    // The root outside the interval is none.
    assert!(run(&["0 kN = (30 kN) - (5 kN/m^2)·x_1^2; 3 m ≤ x_1 ≤ 6 m"]).pop().and_then(|r| r.error).is_some());
}

/// A quantity over a number keeps its parentheses in the steps, also as a product's last factor
/// (a lever arm `(6 m)/2`): `6 m/2` reads, and is set, as `6·m/2`.
#[test]
fn a_quantity_over_a_number_keeps_its_parentheses() {
    let s = steps(&["q = 10 kN/m", "0 kN·m = V·6 m - q·6 m·(6 m)/2"]).unwrap();
    assert_eq!(s.first().map(String::as_str), Some("V·6 m = q·6 m·(6 m)/2"), "{s:?}");
    assert_eq!(s.last().map(String::as_str), Some("V = 30 kN"), "{s:?}");
    // A unit quotient is no number: `12 kN/m` stays as written.
    assert_eq!(steps(&["L = 4.5 m", "q = 12 kN/m", "M = q·L^2/8"]).unwrap(), ["= (12 kN/m)·(4.5 m)²/8", "= 30.375 kN·m"]);
    let s = steps(&["d = (3 m)/2"]).unwrap_or_default();
    assert!(s.iter().all(|l| !l.contains("3 m/2")), "{s:?}");
}

/// The owner's moment equation: the terms without the unknown cross over together, in one step,
/// leaving only the monomial holding it; a zero on the other side is left out.
#[test]
fn known_terms_cross_over_in_one_step() {
    let sheet = ["q_1 = 2 kN/m", "F_2 = 3 kN", "0 kN·m = V_A·4.5 m - q_1·3 m·(1.5 m + 3 m/2) + F_2·1 m"];
    let s = steps(&sheet).unwrap();
    assert_eq!(s[0], "V_A·4.5 m = q_1·3 m·(1.5 m + (3 m)/2) - F_2·1 m");
    assert_eq!(s[1], "V_A = (q_1·3 m·(1.5 m + (3 m)/2) - F_2·1 m)/(4.5 m)");
    assert_eq!(s.last().map(String::as_str), Some("V_A = 3.333 kN"));
    assert_eq!(
        steps(&["a = 2", "b = 3", "c = 1", "a + x·b - c = 10"]).unwrap(),
        ["x·b = 10 + c - a", "x = (10 + c - a)/b", "x = (10 + 1 - 2)/3", "x = 3"]
    );
}

/// A value with a rounding tail (`F·cos(30°)`) leaves a residual of `1e−15 kN·m` against the zero
/// side once the unknown is isolated: the isolated form is kept, not traded for the polynomial
/// solver's `−6 m·V = … − 0 kN·m`.
#[test]
fn a_rounding_residual_against_zero_keeps_the_isolated_form() {
    let s = steps(&["F = (20 kN)", "G = F·cos(30°) =", "a = 2 m", "b = 2 m", "0 kN·m = V·6 m - F·a - G·b"]).unwrap();
    assert_eq!(s.first().map(String::as_str), Some("V·6 m = G·b + F·a"), "{s:?}");
    assert_eq!(s.last().map(String::as_str), Some("V = 12.44 kN"), "{s:?}");
}

/// An unknown inside a user function's call is solved with its algebra, not numerically: the
/// call opened into the law first (`0 kN = T(x_1)` as `0 kN = V_A - q·x_1`), then isolated.
#[test]
fn an_unknown_in_a_call_shows_its_algebra() {
    let s = steps(&["V_A = 12.5 kN", "q = 5 kN/m", "T(x) = V_A - q·x", "0 kN = T(x_1); 0 m ≤ x_1 ≤ 3 m"]).unwrap();
    assert_eq!(s, ["0 kN = V_A - q·x_1", "q·x_1 = V_A", "x_1 = V_A/q", "x_1 = (12.5 kN)/(5 kN/m)", "x_1 = 2.5 m"], "{s:?}");
    let r = evaluate(&["V_A = 12.5 kN", "q = 5 kN/m", "T(x) = V_A - q·x", "0 kN = T(x_1)"], &Options { steps: true, ..Options::default() });
    assert!(r.last().is_some_and(|r| !r.numeric), "{r:?}");
    // A law of degree two with no linear term: isolated, the root inside the interval.
    let s = steps(&["T(x) = (30 kN) - (5 kN/m^2)·x^2", "0 kN = T(x_1); 0 m ≤ x_1 ≤ 6 m"]).unwrap();
    assert_eq!(s.first().map(String::as_str), Some("0 kN = 30 kN - 5 kN/(m)²·x_1²"), "{s:?}");
    assert_eq!(s.last().map(String::as_str), Some("x_1 = 2.449 m"), "{s:?}");
}

/// A user function's value is worked out with its law: the call opened (`x` substituted), the
/// values substituted, each term's weight, then the result; a moment that balances is 0, never
/// the rounding left over (`1.819·10^-14`).
#[test]
fn a_call_is_worked_out_with_its_law() {
    let opts = Options { steps: true, ..Options::default() };
    let r = evaluate(
        &[
            "V_A := (150 kN + 20 kN·sin(60°))/6",
            "F_1 := 30 kN",
            "F_2 := 10 kN",
            "M(x) := V_A·x - F_1·(x - 1 m) - F_2·sin(60°)·(x - 4 m)",
            "M(6 m) = kN·m",
            "M(4 m) = kN·m",
            "T(x) := V_A - F_1 - F_2·sin(60°)",
            "T(4 m) = kN",
            "C(x) := 30 kN",
            "C(2 m) = kN",
        ],
        &opts,
    );
    let shown: Vec<String> = r.iter().filter_map(|r| r.display.clone()).collect();
    assert_eq!(
        shown,
        [
            "M(6 m) = V_A·6 m - F_1·(6 m - 1 m) - F_2·sin(60 °)·(6 m - 4 m) = (27.887 kN)·6 m - (30 kN)·(6 m - 1 m) - (10 kN)·sin(60 °)·(6 m - 4 m) = 167.321 kN·m - 150 kN·m - 17.321 kN·m = 0 kN·m",
            "M(4 m) = V_A·4 m - F_1·(4 m - 1 m) - F_2·sin(60 °)·(4 m - 4 m) = (27.887 kN)·4 m - (30 kN)·(4 m - 1 m) - (10 kN)·sin(60 °)·(4 m - 4 m) = 111.547 kN·m - 90 kN·m - 0 kN·m = 21.547 kN·m",
            "T(4 m) = V_A - F_1 - F_2·sin(60 °) = (27.887 kN) - (30 kN) - (10 kN)·sin(60 °) = 27.887 kN - 30 kN - 8.66 kN = -10.774 kN",
            // A law that is a value alone: nothing to work out.
            "C(2 m) = 30 kN",
        ]
    );
    // Without steps the result alone, the rounding gone all the same.
    assert_eq!(
        last(&["V_A := (150 kN + 20 kN·sin(60°))/6", "M(x) := V_A·x - 30 kN·(x - 1 m) - 10 kN·sin(60°)·(x - 4 m)", "M(6 m) = kN·m"]),
        "M(6 m) = 0 kN·m"
    );
}

/// What a sum or a difference leaves of binary rounding is 0; a small value that is one is kept.
#[test]
fn rounding_left_by_a_sum_is_zero() {
    assert_eq!(last(&["a := 0.1 m + 0.2 m - 0.3 m", "a = m"]), "a = 0 m");
    assert_eq!(last(&["b := 1 m - 0.99988 m", "b = m"]), "b = 1.2·10^-4 m");
    assert_eq!(last(&["c := 101325 Pa + 0.001 Pa - 101325 Pa", "c = Pa"]), "c = 0.001 Pa");
}

/// With the decimals counted, a result is rounded to them but a substituted value never is:
/// `0.0005 kN/mm` stays whole in the step.
#[test]
fn a_substitution_keeps_digits_past_the_decimals() {
    let opts = Options { steps: true, count: Count::Decimals, ..Options::default() };
    let r = evaluate(&["q := 0.0005 kN/mm", "a := 2.5 m", "F = q·a ="], &opts);
    let shown = r.last().and_then(|r| r.display.clone()).unwrap_or_default();
    assert!(!shown.contains("0.001 kN/mm") && shown.contains("(5·10^-4 kN/mm)") && shown.ends_with("= 1.25 kN"), "{shown}");
}

/// A call opened with a negative argument, or one that is a sum, keeps the argument whole in
/// parentheses: `V·(-2 m)`, `(-2 m)²`, `- (-2 m)`, never `V·-2 m` nor `- -2 m`.
#[test]
fn a_call_opened_keeps_a_negative_argument_in_parentheses() {
    let opts = Options { steps: true, ..Options::default() };
    let r = evaluate(
        &["V := 10 kN", "a := 1 m", "M(x) := V·x - V·(a - x)", "M(-2 m) = kN·m", "g(x) := 3 m - x + x^2/(1 m)", "g(-2 m) = m", "M(a + 1 m) = kN·m"],
        &opts,
    );
    let shown: Vec<String> = r.iter().filter_map(|r| r.display.clone()).collect();
    for s in &shown {
        assert!(!s.contains("·-") && !s.contains("- -") && !s.contains("+ -"), "{s}");
    }
    assert!(shown[0].contains("V·(-2 m)") && shown[0].ends_with("= -50 kN·m"), "{shown:?}");
    assert!(shown[1].contains("3 m - (-2 m) + (-2 m)²") && shown[1].ends_with("= 9 m"), "{shown:?}");
    assert!(shown[2].contains("V·(a + 1 m)") && shown[2].ends_with("= 30 kN·m"), "{shown:?}");
}

/// A call of known arguments shown opened with its working (`M(x_1) = law = numbers = result`,
/// as the document holds it once worked out) reads back as the call with its result, never as
/// a function definition with more than one `=`: the results summary quotes it as it is.
#[test]
fn a_call_opened_with_its_working_reads_back() {
    let opts = Options { steps: true, ..Options::default() };
    let r = evaluate(
        &[
            "V := 30 kN",
            "q := 10 kN/m",
            "x_1 := 3 m",
            "M(x) := V·x - q·x^2/2",
            "M(x_1) = V·x_1 - q·(x_1²)/2 = (30 kN)·(3 m) - (10 kN∕m)·((3 m)²)/2 = 90 kN·m - 45 kN·m = 45 kN·m",
        ],
        &opts,
    );
    let last = r.last().unwrap();
    assert!(last.error.is_none(), "{:?}", last.error);
    // Opened again with its working.
    let shown = last.display.clone().unwrap_or_default();
    assert!(shown.starts_with("M(x_1) = V·x_1") && shown.contains("(30 kN)·(3 m)") && shown.ends_with("= 45 kN·m"), "{shown}");
    // Read back without its working, or with a result gone stale: the same.
    for text in ["M(x_1) = V·x_1 - q·(x_1²)/2 = 45 kN·m", "M(x_1) = V·x_1 - q·(x_1²)/2 = (30 kN)·(3 m) - 9 kN·m = 99 kN·m"] {
        let r = evaluate(&["V := 30 kN", "q := 10 kN/m", "x_1 := 3 m", "M(x) := V·x - q·x^2/2", text], &opts);
        let again = r.last().and_then(|r| r.display.clone()).unwrap_or_default();
        assert!(r.last().is_some_and(|r| r.error.is_none()) && again.ends_with("= 45 kN·m"), "{text}: {again}");
    }
}

/// Results that came out wrong without a warning (a conversion report): each as the user wrote it.
#[test]
fn silent_wrong_results_from_a_conversion() {
    // A plain number asked for in % keeps it wherever it is shown again (the results summary).
    let mut ws = Worksheet::new(Options::default());
    ws.eval_statement("p = 0.5 m/(50 m) = %");
    assert_eq!(ws.shown("p").as_deref(), Some("1 %"));
    assert_eq!(last(&["p = 0.5 m/(50 m) = %", "p ="]), "p = 1 %");
    assert_eq!(last(&["p := 0.5 m/(50 m) = ‰", "p ="]), "p = 10 ‰");
    assert_eq!(last(&["a = 50 gon/2 = gon", "a ="]), "a = 25 gon");
    // A share written out of a number is a number; a parameter in % times a number stays in %.
    assert_eq!(last(&["1835000·10% ="]), "1835000·10% = 183500");
    assert_eq!(last(&["x = 1835000·10% =", "x ="]), "x = 183500");
    assert_eq!(last(&["p = 15 %", "2 p ="]), "2 p = 30 %");
    // A parameter after a unit and `·` is the parameter.
    assert_eq!(last(&["s = 3 m", "2 m·s ="]), "2 m·s = 6 m²");
    assert_eq!(last(&["2 kN·m ="]), "2 kN·m = 2 kN·m");
    assert_eq!(last(&["s = 3 m", "2 m s ="]), "2 m s = 6 m²");
    assert_eq!(last(&["s = 3 m", "f(x) = x·1 m·s", "f(1) ="]), "f(1) = 3 m²");
    assert_eq!(last(&["m = 3 kg", "M = 2 (kN·m) = kN·m"]), "M = 2 (kN·m) = 2 kN·m");
    // An unknown named like a unit, with parameters around it, is solved.
    assert_eq!(last(&["h = 2 m", "α = 30°", "tan(α) = d/h"]), "tan(α) = d/h ⇒ d = 1.155 m");
    // A unit request after a name alone stays one.
    assert_eq!(last(&["v = 3 m/s", "m = 2 kg", "v = m/s"]), "v = 3 m/s");
    // Per degree Celsius is per kelvin, not per 274.15 K.
    assert_eq!(last(&["0.0002/(1 °C) ="]), "0.0002/(1 °C) = 2·10^-4 K^-1");
    // More than one degree is a temperature: 25 °C is 298.15 K.
    assert_eq!(last(&["x = 298.15 J/(25 °C) = J/K"]), "x = 298.15 J/(25 °C) = 1 J/K");
    assert_eq!(last(&["T = 20 °C", "T ="]), "T = 20 °C");
    // Reciprocal units: per kelvin after a number, written either way.
    assert_eq!(last(&["k = 0.0002/K =", "k ="]), "k = 2·10^-4 K^-1");
    assert_eq!(last(&["k = 0.0002 1/K ="]), "k = 0.0002 1/K = 2·10^-4 1/K");
    assert_eq!(last(&["ρ = 2 1/m³ ="]), "ρ = 2 1/m³ = 2 1/m³");
    // `1` asks for a plain number.
    assert_eq!(format_value_in(&Value::Scalar(Quantity::number(0.15)), "1", &Options::default()).map(|(_, t)| t), Ok("0.15".to_string()));
    // Still an unknown when nothing else is defined by the equation.
    assert_eq!(last(&["5 = 10/t"]), "5 = 10/t ⇒ t = 2");
}

/// Names with a subscript of a subscript (`V_A_pl`, read back as `(V_A)_pl`) and with a
/// superscript of letters (`Z_RT^S`).
#[test]
fn names_with_nested_scripts() {
    assert_eq!(last(&["(V_A)_pl = 3 kN", "X = (V_A)_pl + 1 kN ="]), "X = (V_A)_pl + 1 kN = 4 kN");
    assert_eq!(last(&["V_A_pl = 3 kN", "V_A_pl ="]), "V_A_pl = 3 kN");
    assert_eq!(last(&["Z_RT^S = 2 kN", "X = Z_RT^S + 1 kN ="]), "X = Z_RT^S + 1 kN = 3 kN");
    assert_eq!(last(&["Z_RT^S := 2 kN", "Z_RT^S ="]), "Z_RT^S = 2 kN");
    // A power stays a power when its parts are parameters.
    assert_eq!(last(&["x_1 = 2", "n = 3", "x_1^n ="]), "x_1^n = 8");
    assert_eq!(last(&["x_1 = 2", "x_1^n = 8"]), "x_1^n = 8 ⇒ n = 3");
    // With spaces, `(a)_b` and `a ^ b` are what they were.
    assert!(run(&["(V_A) _pl = 3"]).pop().and_then(|r| r.error).is_some());
}

/// An unknown alone on one side but read by the other is solved and shown, not defined silently.
#[test]
fn an_unknown_on_both_sides_is_shown() {
    let r = run(&["cos(x) = x"]).pop().unwrap();
    assert_eq!(r.kind, RegionKind::Solved);
    assert_eq!(r.display.as_deref(), Some("cos(x) = x ⇒ x = 0.739"));
    assert_eq!(last(&["y = cos(y)"]), "y = cos(y) ⇒ y = 0.739");
    // A plain definition stays one.
    assert_eq!(run(&["L = 4.5 m"]).pop().unwrap().kind, RegionKind::Definition);
}

/// Results rounded to a step in the unit they are shown in; the rounded value is what is defined.
#[test]
fn results_rounded_to_a_step() {
    let step = |t: &str, mode| Step::parse(t, mode).unwrap();
    assert_eq!(step("0.05", StepMode::Nearest).text(), "0.05");
    assert_eq!(step("5", StepMode::Nearest).text(), "5");
    assert_eq!(step("2.5e-3", StepMode::Nearest).text(), "0.0025");
    assert_eq!(step("2000", StepMode::Nearest).text(), "2000");
    for bad in ["0", "-1", "abc", "1e40", "", ".", "1234567"] {
        assert!(Step::parse(bad, StepMode::Up).is_none(), "{bad}");
    }
    let with = |mode, statements: &[&str]| {
        let o = Options { step: Some(step("0.05", mode)), ..Options::default() };
        evaluate(statements, &o).pop().and_then(|r| r.display).unwrap_or_default()
    };
    assert_eq!(with(StepMode::Nearest, &["t = 0.37 m/2 = m"]), "t = 0.37 m/2 = 0.2 m");
    assert_eq!(with(StepMode::Up, &["t = 0.37 m/2 = m"]), "t = 0.37 m/2 = 0.2 m");
    assert_eq!(with(StepMode::Down, &["t = 0.37 m/2 = m"]), "t = 0.37 m/2 = 0.15 m");
    // A multiple stays itself, whatever the binary arithmetic gives.
    assert_eq!(with(StepMode::Down, &["t = 0.45 m/3 = m"]), "t = 0.45 m/3 = 0.15 m");
    assert_eq!(with(StepMode::Up, &["t = 0.45 m/3 = m"]), "t = 0.45 m/3 = 0.15 m");
    // In the unit shown: 0.05 cm.
    assert_eq!(with(StepMode::Up, &["t = 1.234 cm = cm"]), "t = 1.234 cm = 1.25 cm");
    // The rounded value is the one defined.
    let o = Options { step: Some(step("0.05", StepMode::Up)), ..Options::default() };
    let mut ws = Worksheet::new(o);
    ws.eval_statement("t = 0.37 m/2 = m");
    ws.set_options(Options::default());
    assert_eq!(ws.eval_statement("2·t =").display.as_deref(), Some("2·t = 0.4 m"));
    // A share in %, a solved unknown.
    assert_eq!(with(StepMode::Nearest, &["p = 0.123 = %"]), "p = 0.123 = 12.3 %");
    let o = Options { step: Some(step("0.5", StepMode::Up)), ..Options::default() };
    assert_eq!(evaluate(&["A = 10 m²", "A = b·4 m"], &o).pop().and_then(|r| r.display).as_deref(), Some("A = b·4 m ⇒ b = 2.5 m"));
    assert_eq!(evaluate(&["A = 10.2 m²", "A = b·4 m"], &o).pop().and_then(|r| r.display).as_deref(), Some("A = b·4 m ⇒ b = 3 m"));
    // Temperatures in °C are left alone; negative values go up towards +∞.
    let o = Options { step: Some(step("5", StepMode::Up)), ..Options::default() };
    assert_eq!(evaluate(&["T = 21 °C", "T ="], &o).pop().and_then(|r| r.display).as_deref(), Some("T = 21 °C"));
    assert_eq!(evaluate(&["x = -12 ="], &o).pop().and_then(|r| r.display).as_deref(), Some("x = -12 = -10"));
    // Data defined without a result shown are kept as given; what is worked out from them is
    // rounded.
    let o = Options { step: Some(step("0.05", StepMode::Nearest)), ..Options::default() };
    let mut ws = Worksheet::new(o);
    for datum in ["ν = 0.33", "α_T = 0.0002/K", "L = 4.12 m", "k := 0.0002 1/K"] {
        ws.eval_statement(datum);
    }
    ws.set_options(Options::default());
    assert_eq!(ws.eval_statement("ν =").display.as_deref(), Some("ν = 0.33"));
    assert_eq!(ws.eval_statement("α_T =").display.as_deref(), Some("α_T = 2·10^-4 1/K"));
    assert_eq!(ws.eval_statement("k =").display.as_deref(), Some("k = 2·10^-4 1/K"));
    assert_eq!(ws.eval_statement("L =").display.as_deref(), Some("L = 4.12 m"));
    ws.set_options(o);
    ws.eval_statement("d = L/2");
    ws.set_options(Options::default());
    assert_eq!(ws.eval_statement("d =").display.as_deref(), Some("d = 2.05 m"));
}

#[test]
fn step_rounding_at_boundaries_and_in_a_solved_units_request() {
    let step = |t: &str, mode| Step::parse(t, mode).unwrap();
    assert_eq!(step("0.1", StepMode::Nearest).apply(0.3 / 2.0), 0.2);
    assert_eq!(step("1", StepMode::Up).apply(1_000_000_000.25), 1_000_000_001.0);
    assert_eq!(step("1", StepMode::Down).apply(999_999_999.75), 999_999_999.0);
    // A solved unknown uses the unit on the answer line for both rounding and display.
    for steps in [false, true] {
        let o = Options { step: Some(step("5", StepMode::Up)), steps, ..Options::default() };
        let mut ws = Worksheet::new(o);
        ws.eval_statement("A = 10.12 m²");
        let result = ws.eval_statement("A = b·4 m ⇒ b = cm");
        assert!(result.display.as_deref().is_some_and(|s| s.ends_with(" = 255 cm")), "{result:?}");
        ws.set_options(Options::default());
        assert_eq!(ws.eval_statement("b = m").display.as_deref(), Some("b = 2.55 m"));
    }
}

/// Units and parameters of the same name (`m`, `h`, `s`): the parameter after a unit and `·`
/// unless the unit makes a named quantity or is raised; a name beside parameters is an unknown.
#[test]
fn units_beside_parameters_of_the_same_name() {
    // A unit that makes a named quantity with the units before it, or is raised, stays a unit
    // whatever parameters share its name: torques, energies, charges, impulses, speeds.
    assert_eq!(last(&["m = 3 kg", "M = 5 kN·m = kN·m"]), "M = 5 kN·m = 5 kN·m");
    assert_eq!(last(&["h = 2 m", "E = 3 kW·h = kW·h"]), "E = 3 kW·h = 3 kW·h");
    assert_eq!(last(&["h = 2 m", "Q = 4 A·h = A·h"]), "Q = 4 A·h = 4 A·h");
    assert_eq!(last(&["s = 3 m", "J = 2 N·s = N·s"]), "J = 2 N·s = 2 N·s");
    assert_eq!(last(&["s = 3 m", "v = 3 m·s^-1 = m/s"]), "v = 3 m·s^-1 = 3 m/s");
    assert_eq!(last(&["m = 3 kg", "M = 5 kN m = kN·m"]), "M = 5 kN m = 5 kN·m");
    // A name that is also a unit, beside parameters, is an unknown, not that unit.
    for s in [&["g = 9.81 m/s²", "F = m·g"][..], &["v = 3 m", "a = v/s"][..]] {
        assert!(run(s).pop().and_then(|r| r.error).is_some(), "{s:?}");
    }
}

/// The unit a result is asked in, read and written after its last `=` (a front end's unit
/// picker): the next calculation works the result again in it.
#[test]
fn a_results_unit_is_read_and_written() {
    let ws = Worksheet::new(Options::default());
    let v = "V_e = (260 cm + 20 cm·2)·(1.0 m)·(230 cm + 20 cm) = 7.5 m³";
    assert_eq!(ws.result_unit(v).as_deref(), Some("m³"));
    let asked = ws.with_result_unit(v, Some("dm³")).unwrap();
    assert_eq!(asked, "V_e = (260 cm + 20 cm·2)·(1.0 m)·(230 cm + 20 cm) = dm³");
    assert_eq!(last(&[asked.as_str()]), "V_e = (260 cm + 20 cm·2)·(1.0 m)·(230 cm + 20 cm) = 7500 dm³");
    assert_eq!(ws.result_unit(&asked).as_deref(), Some("dm³"));
    // Litres too, and back to the automatic unit: the stale number stays, the unit goes.
    let litres = ws.with_result_unit(v, Some("L")).unwrap();
    assert_eq!(last(&[litres.as_str()]), "V_e = (260 cm + 20 cm·2)·(1.0 m)·(230 cm + 20 cm) = 7500 L");
    let auto = ws.with_result_unit("A = 3 m·50 cm = 15000 cm²", None).unwrap();
    assert_eq!(auto, "A = 3 m·50 cm = 15000");
    assert_eq!(last(&[auto.as_str()]), "A = 3 m·50 cm = 1.5 m²");
    assert_eq!(ws.with_result_unit("A = 3 m·50 cm = cm²", None).as_deref(), Some("A = 3 m·50 cm ="));
    assert_eq!(ws.result_unit("A = 3 m·50 cm = 1.5"), None);
    // Results with a power of ten, compound units, a bare `=`, a solved unknown.
    assert_eq!(ws.with_result_unit("M = 2 kN·3 m = 6 kN·m", Some("N·m")).as_deref(), Some("M = 2 kN·3 m = N·m"));
    assert_eq!(ws.with_result_unit("x = 3·10^9 m = 3·10^9 m", Some("km")).as_deref(), Some("x = 3·10^9 m = km"));
    assert_eq!(ws.with_result_unit("v = 90 km/h·2 =", Some("m/s")).as_deref(), Some("v = 90 km/h·2 = m/s"));
    assert_eq!(ws.result_unit("F = m·a ⇒ a = 2.5 m/s²").as_deref(), Some("m/s²"));
    assert_eq!(ws.with_result_unit("s = v·t ⇒ t = 7200 s", Some("h")).as_deref(), Some("s = v·t ⇒ t = h"));
    assert_eq!(last(&["s = 144 km", "v = 72 km/h", "s = v·t ⇒ t = h"]), "s = v·t ⇒ t = 2 h");
    // No result: a datum, a check, a definition, a unit that is no unit.
    for text in ["L = 4.12 m", "a + b = c", "x := 2 m", "F = m·a"] {
        assert_eq!(ws.with_result_unit(text, Some("m")), None, "{text}");
        assert_eq!(ws.result_unit(text), None, "{text}");
    }
    assert_eq!(ws.with_result_unit(v, Some("3 m")), None);
    assert_eq!(ws.with_result_unit(v, Some("m·5 m")), None);
    assert_eq!(ws.with_result_unit(v, Some("(")), None);
}

/// A call that stays inside a `∑` after the outer call is opened (the sum is not opened) is a
/// call still: the half-opened law is not shown as a step (`f(1) = 1 + ∑▒g(i) = …`).
#[test]
fn a_call_left_inside_a_sum_is_not_shown_half_opened() {
    let opts = Options { steps: true, ..Options::default() };
    let r = evaluate(&["g(x) := 2·x", "f(n) := n + ∑_(i=1)^3▒g(i)", "f(1) ="], &opts);
    assert_eq!(r.last().and_then(|r| r.display.clone()).as_deref(), Some("f(1) = 13"));
}
