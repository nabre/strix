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
