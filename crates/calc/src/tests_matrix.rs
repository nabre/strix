use crate::{CalcError, Dim, Matrix, Options, Value, Worksheet, unit};

fn sheet(definitions: &[&str]) -> Worksheet {
    let mut sheet = Worksheet::new(Options::default());
    for definition in definitions {
        let region = sheet.eval_statement(definition);
        assert_eq!(region.error, None, "{definition}");
        assert!(region.value.is_some(), "{definition}");
    }
    sheet
}

fn shows(sheet: &mut Worksheet, expr: &str, expected: &str) {
    let region = sheet.eval_statement(expr);
    assert_eq!(region.error, None, "{expr}");
    assert_eq!(region.display.as_deref(), Some(expected), "{expr}");
}

#[test]
fn matrix_arithmetic_keeps_the_grid() {
    let mut sheet = sheet(&["A = ■(1&2@3&4)", "B = ■(5&6@7&8)"]);
    shows(&mut sheet, "A + B =", "A + B = ■(6&8@10&12)");
    shows(&mut sheet, "A − B =", "A − B = ■(-4&-4@-4&-4)");
    shows(&mut sheet, "A·B =", "A·B = ■(19&22@43&50)");
    shows(&mut sheet, "2·A =", "2·A = ■(2&4@6&8)");
    shows(&mut sheet, "A·2 =", "A·2 = ■(2&4@6&8)");
    shows(&mut sheet, "A·B = ■(0&0@0&0)", "A·B = ■(19&22@43&50)");
    shows(&mut sheet, "■(1&2@3&4) =", "■(1&2@3&4) = ■(1&2@3&4)");
}

#[test]
fn transposes_inverts_and_computes_determinants() {
    let mut sheet = sheet(&["A = ■(1&2@3&4)", "B = ■(1&2&3@4&5&6)", "C = B^T"]);
    shows(&mut sheet, "A^T =", "A^T = ■(1&3@2&4)");
    shows(&mut sheet, "B^T =", "B^T = ■(1&4@2&5@3&6)");
    shows(&mut sheet, "B^T = ■(0&0@0&0@0&0)", "B^T = ■(1&4@2&5@3&6)");
    shows(&mut sheet, "C =", "C = ■(1&4@2&5@3&6)");
    shows(&mut sheet, "A^(-1) =", "A^(-1) = ■(-2&1@1.5&-0.5)");
    shows(&mut sheet, "A·A⁻¹ =", "A·A⁻¹ = ■(1&0@0&1)");
    shows(&mut sheet, "det(A) =", "det(A) = -2");
    shows(&mut sheet, "|■(1&2@3&4)| =", "|■(1&2@3&4)| = -2");
    shows(&mut sheet, "det(■(1&2@3&4)) =", "det(■(1&2@3&4)) = -2");
    shows(&mut sheet, "(■(0&1@1&0))⁻¹ =", "(■(0&1@1&0))⁻¹ = ■(0&1@1&0)");
}

#[test]
fn transpose_inside_compound_expressions_and_recalculation() {
    let mut ws = sheet(&["A = ■(1&2@3&4)", "B = ■(5&6@7&8)", "C = A^T·B", "D = 2·A^T", "E = (A^T)", "F = (A·B)^T", "G = A + A^T"]);
    shows(&mut ws, "C =", "C = ■(26&30@38&44)");
    shows(&mut ws, "D =", "D = ■(2&6@4&8)");
    shows(&mut ws, "E =", "E = ■(1&3@2&4)");
    shows(&mut ws, "F =", "F = ■(19&43@22&50)");
    shows(&mut ws, "G =", "G = ■(2&5@5&8)");
    let shown = ws.eval_statement("A^T·B =");
    assert_eq!(shown.error, None);
    let text = shown.display.expect("A^T·B display");
    assert_eq!(text, "A^T·B = ■(26&30@38&44)");
    shows(&mut ws, &text, &text);
    let scaled = ws.eval_statement("2·A^T =");
    assert_eq!(scaled.error, None);
    let scaled_text = scaled.display.expect("2·A^T display");
    assert_eq!(scaled_text, "2·A^T = ■(2&6@4&8)");
    shows(&mut ws, &scaled_text, &scaled_text);
    // Scalar exponentiation still treats T as an unknown.
    let mut scalar = sheet(&["x = 2"]);
    let solved = scalar.eval_statement("x^T = 8");
    assert_eq!(solved.error, None);
    assert_eq!(solved.display.as_deref(), Some("x^T = 8 ⇒ T = 3"));
}

#[test]
fn transpose_steps_keep_operator_t_even_when_t_is_defined() {
    let mut ws = Worksheet::new(Options { steps: true, ..Options::default() });
    for def in ["T = 300 K", "A = ■(1&2@3&4)", "B = ■(5&6@7&8)"] {
        let r = ws.eval_statement(def);
        assert_eq!(r.error, None, "{def}");
    }
    let transpose = ws.eval_statement("A^T =");
    assert_eq!(transpose.error, None);
    let text = transpose.display.expect("A^T display");
    assert_eq!(text, "A^T = (■(1&2@3&4))^T = ■(1&3@2&4)");
    shows(&mut ws, &text, &text);
    shows(&mut ws, "A^T·B =", "A^T·B = (■(1&2@3&4))^T·(■(5&6@7&8)) = ■(26&30@38&44)");
    shows(&mut ws, "■(1&2@3&4)^T =", "■(1&2@3&4)^T = ■(1&3@2&4)");
    // Scalar exponentiation still substitutes T when T is defined.
    let mut scalar = Worksheet::new(Options { steps: true, ..Options::default() });
    assert_eq!(scalar.eval_statement("x = 2").error, None);
    assert_eq!(scalar.eval_statement("T = 3").error, None);
    shows(&mut scalar, "x^T =", "x^T = 2^3 = 8");
}

#[test]
fn matrix_products_and_inverse_preserve_units() {
    let mut sheet = sheet(&["F = ■(1 kN&2 kN@3 kN&4 kN)", "v = ■(2@3)", "L = ■(1&0@0&1) m"]);
    let Value::Vector(v) = sheet.eval_expr("F·v").unwrap() else { panic!("expected a vector") };
    assert_eq!(v.dim, unit("kN").unwrap().dim);
    assert_eq!(v.values, [8000.0, 18000.0]);
    shows(&mut sheet, "F·v = kN", "F·v = [8; 18] kN");
    shows(&mut sheet, "L⁻¹ = 1/m", "L⁻¹ = ■(1&0@0&1) 1/m");
    shows(&mut sheet, "L⁻¹ = ■(0&0@0&0) 1/m", "L⁻¹ = ■(1&0@0&1) 1/m");
    shows(&mut sheet, "F·L = kN·m", "F·L = ■(1&2@3&4) kN·m");
    shows(&mut sheet, "F·L = ■(0&0@0&0) N·m", "F·L = ■(1000&2000@3000&4000) N·m");
    shows(&mut sheet, "■(2&3) =", "■(2&3) = [2; 3]");
    shows(&mut sheet, "v[2] =", "v[2] = 3");
}

#[test]
fn matrix_division_by_scalar_and_denominator_units() {
    let mut ws = sheet(&["K = ■(2&-1@-1&2) kN/m", "A = ■(1&2@3&4)", "R = ■(1&0@0&1) 1/m"]);
    shows(&mut ws, "K =", "K = ■(2&-1@-1&2) kN/m");
    shows(&mut ws, "K·[1; 1] m = kN", "K·[1; 1] m = [1; 1] kN");
    shows(&mut ws, "R =", "R = ■(1&0@0&1) 1/m");
    shows(&mut ws, "A/2 =", "A/2 = ■(0.5&1@1.5&2)");
    assert_eq!(ws.eval_expr("A/0"), Err(CalcError::DivisionByZero));
    assert_eq!(ws.eval_expr("A/(0 m)"), Err(CalcError::DivisionByZero));
    assert!(matches!(ws.eval_expr("A/(2 ± 0.1)"), Err(CalcError::Domain { .. })));
    assert_eq!(ws.eval_expr("■(1e200&0@0&1)/1e-200"), Err(CalcError::Overflow));
}

#[test]
fn reciprocal_display_unit_does_not_break_scalar_fraction_equations() {
    for (defs, eq, expected) in [
        (&[][..], "2·x = 1/4", "2·x = 1/4 ⇒ x = 0.125"),
        (&[][..], "x + 1 = 1/2", "x + 1 = 1/2 ⇒ x = -0.5"),
        (&[][..], "x·2 = 1/2 + 1", "x·2 = 1/2 + 1 ⇒ x = 0.75"),
        (&["k = 2"][..], "k·x = 1/8 m", "k·x = 1/8 m ⇒ x = 0.0625 m^-1"),
    ] {
        let mut ws = sheet(defs);
        let solved = ws.eval_statement(eq);
        assert_eq!(solved.error, None, "{eq}");
        assert_eq!(solved.display.as_deref(), Some(expected), "{eq}");
    }
}

#[test]
fn incompatible_shapes_and_singular_matrices_are_errors() {
    let sheet = sheet(&["A = ■(1&2&3@4&5&6)", "B = ■(7&8&9@10&11&12)", "S = ■(1&2@2&4)"]);
    for (expr, reason) in
        [("A·B", "columns"), ("A + S", "same shape"), ("A·[1; 2]", "column"), ("A^(-1)", "square"), ("S^(-1)", "singular"), ("det(A)", "square")]
    {
        let error = sheet.eval_expr(expr).unwrap_err();
        assert!(matches!(error, CalcError::Structure(_)), "{expr}: {error}");
        assert!(error.to_string().contains(reason), "{expr}: {error}");
    }
}

#[test]
fn malformed_matrices_and_unsupported_powers_are_errors() {
    let sheet = Worksheet::new(Options::default());
    let size = crate::structures::MAX_MATRIX;
    let row = vec!["1"; size + 1].join("&");
    let rows = vec!["1&2"; size + 1].join("@");
    for expr in [format!("■({row}@{row})"), format!("■({rows})"), "■(1&2@3)".to_string()] {
        assert!(sheet.eval_expr(&expr).is_err(), "{expr}");
    }
    for power in ["2", "-0.5", "1e300", "[1; 2]", "-1 m", "∞", "(-1 ± 0.1)"] {
        let expr = format!("■(1&2@3&4)^({power})");
        assert!(sheet.eval_expr(&expr).is_err(), "{expr}");
    }
    for expr in ["■(∞&1@2&3)", "■(1e200·1e200&1@2&3)", "■(1&2@3&4 m)", "■(1 ± 0.1&2@3&4)"] {
        assert!(sheet.eval_expr(expr).is_err(), "{expr}");
    }
    assert_eq!(sheet.eval_expr("■(1e200&0@0&1)·1e200"), Err(CalcError::Overflow));
}

#[test]
fn matrix_construction_validates_shape_and_magnitudes() {
    let size = crate::structures::MAX_MATRIX;
    assert!(Matrix::new(size, size, vec![0.0; size * size], Dim::NONE).is_ok());
    for (rows, cols) in [(0, 1), (1, 0), (2, 3), (usize::MAX, usize::MAX)] {
        assert!(Matrix::new(rows, cols, vec![0.0; 4], Dim::NONE).is_err());
    }
    for value in [f64::INFINITY, f64::NEG_INFINITY, f64::NAN] {
        assert!(Matrix::new(1, 1, vec![value], Dim::NONE).is_err());
    }
}
