//! Results as text: numbers and values in units, and the token tests statements are read with.

use super::Options;
use crate::CalcError;
use crate::eval::{Names, Scope, Value, eval, eval_scalar};
use crate::format::format_number;
use crate::lexer::{Tok, Token, lex};
use crate::parser::{BinOp, Expr, parse};
use crate::quantity::{Quantity, finite};
use crate::solve::free_names;
use crate::units::{affine, auto_unit, dim_name, unit};

/// Indices of the tokens outside any brackets that match `pred` (all of them when the brackets
/// don't balance, so `(2 =` is still an evaluation with a syntax error).
pub(crate) fn positions(tokens: &[Token], pred: impl Fn(&Tok) -> bool) -> Vec<usize> {
    let mut depth = 0usize;
    let mut out = Vec::new();
    for (i, t) in tokens.iter().enumerate() {
        match t.tok {
            Tok::LParen | Tok::LBracket => depth = depth.saturating_add(1),
            Tok::RParen | Tok::RBracket => depth = depth.saturating_sub(1),
            _ if depth == 0 && pred(&t.tok) => out.push(i),
            _ => {}
        }
    }
    if depth != 0 {
        return tokens.iter().enumerate().filter(|(_, t)| pred(&t.tok)).map(|(i, _)| i).collect();
    }
    out
}

/// Elements shown in full; a longer vector shows its first [`SHOWN_HEAD`], `…` and its last.
const SHOWN_ALL: usize = 10;
const SHOWN_HEAD: usize = 8;

/// The numbers of `v` scaled to its display unit.
fn numbers_text(v: &Value, scale: f64, opts: &Options) -> String {
    match v {
        Value::Scalar(q) => crate::uncertainty::format_measurement(q.value * scale, q.unc.map(|u| u * scale.abs()), opts),
        Value::Matrix(m) => {
            let cells: Vec<_> = m.values().iter().map(|&x| format_number(x * scale, opts)).collect();
            crate::format::matrix_text(&cells, m.cols())
        }
        Value::Vector(vec) => {
            let n = vec.len();
            let shown: Vec<String> = vec
                .iter()
                .enumerate()
                .filter(|(i, _)| n <= SHOWN_ALL || *i < SHOWN_HEAD || *i + 1 == n)
                .map(|(_, q)| crate::uncertainty::format_measurement(q.value * scale, q.unc.map(|u| u * scale.abs()), opts))
                .collect();
            let mut parts = shown;
            if n > SHOWN_ALL {
                parts.insert(SHOWN_HEAD, "…".to_string());
            }
            format!("[{}]", parts.join("; "))
        }
    }
}

/// `v`'s numbers and its automatic unit; a vector takes the unit of its largest element.
pub(super) fn auto_text(v: &Value, opts: &Options) -> (String, String) {
    let largest = v.quantities().iter().map(|q| q.value.abs()).fold(0.0, f64::max);
    let (mut scaled, mut unit) = auto_unit(largest, v.dim());
    // The prefix is chosen on the number as it will show: 999999.9996 Pa rounds to 1000 kPa,
    // which is 1 MPa.
    let shown: Option<f64> = format_number(scaled, opts).replace(',', ".").parse().ok();
    if let Some(shown) = shown.filter(|x| x.abs() >= 1000.0 && scaled != 0.0) {
        let rounded = largest * shown / scaled;
        let (again, other) = auto_unit(rounded, v.dim());
        if other != unit {
            (scaled, unit) = (again * largest / rounded, other);
        }
    }
    let scale = if largest == 0.0 { 1.0 } else { scaled / largest };
    (numbers_text(v, scale, opts), unit)
}

/// `v`'s numbers in unit `u` (spelled `unit_text` in messages).
pub(crate) fn in_unit_text(v: &Value, u: Quantity, unit_text: &str, opts: &Options) -> Result<String, CalcError> {
    in_unit_text_as(v, u, unit_text, opts, true)
}

/// [`in_unit_text`]; with `absolute`, a temperature shown in `°C`/`°F` (exactly that unit) takes
/// the scale's offset (293.15 K is 20 °C), without it is a difference (20 K is 20 °C).
pub(crate) fn in_unit_text_as(v: &Value, u: Quantity, unit_text: &str, opts: &Options, absolute: bool) -> Result<String, CalcError> {
    if let Some((_, offset)) = affine(unit_text).filter(|_| absolute && u.dim == v.dim()) {
        let shifted = |x: f64| finite(x - offset);
        let v = match v {
            Value::Scalar(q) => Value::Scalar(Quantity { value: shifted(q.value)?, ..*q }),
            Value::Matrix(m) => {
                Value::Matrix(crate::Matrix::new(m.rows(), m.cols(), m.values().iter().map(|&x| shifted(x)).collect::<Result<_, _>>()?, m.dim())?)
            }
            Value::Vector(vec) => Value::Vector(crate::Vector {
                values: vec.values.iter().map(|&x| shifted(x)).collect::<Result<_, _>>()?,
                uncertainties: vec.uncertainties.clone(),
                dim: vec.dim,
            }),
        };
        return in_unit_text_as(&v, u, unit_text, opts, false);
    }
    if u.dim != v.dim() {
        return Err(CalcError::WrongUnit { result: dim_name(v.dim()), requested: unit_text.to_string() });
    }
    if u.value == 0.0 {
        return Err(CalcError::DivisionByZero);
    }
    finite(1.0 / u.value)?;
    for q in v.quantities() {
        finite(q.value / u.value)?;
    }
    Ok(numbers_text(v, 1.0 / u.value, opts))
}

/// `v` as it is shown after `=`, in its automatic unit: `30.38 kN`, `[1; 2; 3] m`.
pub fn format_value(v: &Value, opts: &Options) -> String {
    let (number, unit) = auto_text(v, opts);
    with_unit(&number, &unit)
}

/// Formats `v` in `unit_text` (such as `"cm"`, `"°C"`, `"kN·m"` or `""` for dimensionless),
/// returning `(number_text, number_with_unit)`.
pub fn format_value_in(v: &Value, unit_text: &str, opts: &Options) -> Result<(String, String), CalcError> {
    let trimmed = unit_text.trim();
    // `1`: a plain number, whatever dimensionless unit the value was given in (`-> 1` shows
    // 15 % as 0.15).
    if trimmed.is_empty() || trimmed == "1" {
        if !v.dim().is_dimensionless() {
            return Err(CalcError::WrongUnit { result: dim_name(v.dim()), requested: String::new() });
        }
        let n = numbers_text(v, 1.0, opts);
        return Ok((n.clone(), n));
    }
    let tokens = lex(trimmed, opts.decimal_comma)?;
    if !units_only(&tokens) {
        return Err(CalcError::WrongUnit { result: dim_name(v.dim()), requested: trimmed.to_string() });
    }
    let expr = parse(&tokens, trimmed.len())?;
    if !written_unit(&expr, 0) {
        return Err(CalcError::WrongUnit { result: dim_name(v.dim()), requested: trimmed.to_string() });
    }
    let scope = Scope::new();
    let u = eval_scalar(&expr, &scope, Names::UnitsOnly)?;
    let number = in_unit_text(v, u, trimmed, opts)?;
    Ok((number.clone(), with_unit(&number, trimmed)))
}

/// `number` followed by `unit`: `30.38 kN·m`, `45°`, `0.5`.
pub(crate) fn with_unit(number: &str, unit: &str) -> String {
    match unit {
        "" => number.to_string(),
        "°" => format!("{number}°"),
        "‰" => format!("{number} ‰"),
        _ => format!("{number} {unit}"),
    }
}

/// True when `tokens` are one call and nothing else: a name and its brackets (`M_1a(x_1a)`,
/// `f(2, b)`).
pub(super) fn is_call(tokens: &[Token]) -> bool {
    let [Token { tok: Tok::Ident(name), .. }, Token { tok: Tok::LParen, .. }, inner @ .., Token { tok: Tok::RParen, .. }] = tokens else {
        return false;
    };
    if !name.chars().next().is_some_and(char::is_alphabetic) {
        return false;
    }
    // The bracket after the name is the one closing at the end (not `f(a)·(b)`).
    let mut depth = 0_usize;
    for t in inner {
        match t.tok {
            Tok::LParen => depth = depth.saturating_add(1),
            Tok::RParen if depth == 0 => return false,
            Tok::RParen => depth -= 1,
            _ => {}
        }
    }
    depth == 0
}

/// True when the text after `=` can be a number and a unit: every name in it is a unit. A
/// leading vector or numeric matrix is a stale result.
pub(super) fn units_only(rhs: &[Token]) -> bool {
    rhs.get(stale_vector(rhs).max(stale_matrix(rhs))..).unwrap_or_default().iter().all(|t| match &t.tok {
        Tok::Ident(name) => unit(name).is_some(),
        Tok::Sqrt
        | Tok::Bang
        | Tok::Sep
        | Tok::Define
        | Tok::Equals
        | Tok::LBracket
        | Tok::RBracket
        | Tok::Range
        | Tok::Under
        | Tok::Operand
        | Tok::Nary(_)
        | Tok::Choose
        | Tok::Cmp(_)
        | Tok::LBrace
        | Tok::RBrace
        | Tok::Bar { .. }
        | Tok::LFloor(_)
        | Tok::RFloor(_)
        | Tok::Root(_)
        | Tok::Amp
        | Tok::At
        | Tok::Matrix
        | Tok::Stack
        | Tok::Below
        | Tok::Tends => false,
        _ => true,
    })
}

/// The unit expression after `=`, skipping a stale result in front of it: a vector or matrix, an
/// optional sign and number, optionally in our scientific form (`1.2·10^9`, `1.2·10^-5`,
/// `1.2·10^(-5)`), or `⚠`. A number
/// directly followed by `/` is part of the unit (`= 1/s`).
pub(super) fn requested_unit(rhs: &[Token], len: usize) -> Result<Option<Expr>, CalcError> {
    let unit = rhs.get(unit_start(rhs)..).unwrap_or_default();
    if unit.is_empty() { Ok(None) } else { parse(unit, len).map(Some) }
}

/// Where the unit of [`requested_unit`] starts in `rhs`, after any stale result.
pub(super) fn unit_start(rhs: &[Token]) -> usize {
    let tok = |i: usize| rhs.get(i).map(|t| &t.tok);
    let mut start = stale_vector(rhs).max(stale_matrix(rhs));
    if start > 0 {
        // A stale grid or vector result: the unit follows it.
    } else if matches!(tok(0), Some(Tok::Warn)) {
        start = 1;
    } else {
        let mut j = usize::from(matches!(tok(0), Some(Tok::Minus | Tok::Plus)));
        if matches!(tok(j), Some(Tok::Num(_))) && !matches!(tok(j + 1), Some(Tok::Slash)) {
            j += 1;
            j = power_of_ten(rhs, j);
            if matches!(tok(j), Some(Tok::PlusMinus)) && matches!(tok(j + 1), Some(Tok::Num(_))) {
                j = power_of_ten(rhs, j + 2);
            }
            start = j;
        }
    }
    start
}

/// The index after the `·10^n` of our scientific form at `j` (`·10^9`, `·10^-5`, and with the
/// exponent in brackets as a built-up equation's linear text has it, `·10^(-5)`); `j` when
/// there is none.
fn power_of_ten(rhs: &[Token], j: usize) -> usize {
    let tok = |i: usize| rhs.get(i).map(|t| &t.tok);
    if !(matches!(tok(j), Some(Tok::Star)) && matches!(tok(j + 1), Some(Tok::Num(v)) if *v == 10.0) && matches!(tok(j + 2), Some(Tok::Caret))) {
        return j;
    }
    let open = usize::from(matches!(tok(j + 3), Some(Tok::LParen)));
    let k = j + 3 + open;
    let k = k + usize::from(matches!(tok(k), Some(Tok::Minus | Tok::Plus)));
    if !matches!(tok(k), Some(Tok::Num(_))) {
        return j;
    }
    match (open, tok(k + 1)) {
        (0, _) => k + 1,
        (_, Some(Tok::RParen)) => k + 2,
        _ => j,
    }
}

/// True when `expr` is a unit as written after a number or `=`: names multiplied, divided and
/// raised to whole powers, with a `1` over it allowed (`kN·m`, `m/s²`, `1/s`), but no other
/// number (`m·5 m` is the tail of a product of quantities, not a unit).
pub(super) fn written_unit(expr: &Expr, depth: usize) -> bool {
    if depth > 64 {
        return false;
    }
    match expr {
        Expr::Unit(_) | Expr::Name(_) => true,
        Expr::Bin(BinOp::Div, n, u) if matches!(**n, Expr::Num(v) if v == 1.0) => written_unit(u, depth + 1),
        Expr::Bin(BinOp::Mul | BinOp::Div, l, r) => written_unit(l, depth + 1) && written_unit(r, depth + 1),
        Expr::Bin(BinOp::Pow, base, exp) => {
            let whole = match &**exp {
                Expr::Num(v) => v.fract() == 0.0,
                Expr::Neg(inner) => matches!(**inner, Expr::Num(v) if v.fract() == 0.0),
                _ => false,
            };
            whole && written_unit(base, depth + 1)
        }
        _ => false,
    }
}

/// The number of tokens of a stale vector result `[…]` at the start of `rhs` (0 if none).
fn stale_vector(rhs: &[Token]) -> usize {
    if !matches!(rhs.first().map(|t| &t.tok), Some(Tok::LBracket)) {
        return 0;
    }
    rhs.iter().position(|t| t.tok == Tok::RBracket).map_or(0, |i| i + 1)
}

/// A matrix result starts with `■(` and has only formatted numbers as cells.
pub(super) fn stale_matrix(rhs: &[Token]) -> usize {
    let tok = |i: usize| rhs.get(i).map(|t| &t.tok);
    if !matches!((tok(0), tok(1)), (Some(Tok::Matrix), Some(Tok::LParen))) {
        return 0;
    }
    let mut i = 2;
    loop {
        i += usize::from(matches!(tok(i), Some(Tok::Minus | Tok::Plus)));
        if !matches!(tok(i), Some(Tok::Num(_))) {
            return 0;
        }
        i = power_of_ten(rhs, i + 1);
        match tok(i) {
            Some(Tok::RParen) => return i + 1,
            Some(Tok::Amp | Tok::At) => i += 1,
            _ => return 0,
        }
    }
}

/// True when the tokens start with a number (optionally signed, or in brackets as a built-up
/// fraction writes it: `(12 kN)/m`) or a vector: `4.5 m`, `-3`.
pub(super) fn starts_with_number(tokens: &[Token]) -> bool {
    let open = tokens.iter().take_while(|t| t.tok == Tok::LParen).count();
    let tokens = tokens.get(open..).unwrap_or_default();
    let skip = usize::from(matches!(tokens.first().map(|t| &t.tok), Some(Tok::Minus | Tok::Plus)));
    matches!(tokens.get(skip).map(|t| &t.tok), Some(Tok::Num(_) | Tok::LBracket)) || tokens.get(skip..).is_some_and(|ts| stale_matrix(ts) > 0)
}

/// True when `expr` calls a user function (one [`opened_calls`] could not open), also inside a
/// `∑`/`∏`.
pub(super) fn has_call(expr: &Expr) -> bool {
    matches!(expr, Expr::Apply(..)) || expr.children().any(has_call)
}

/// `expr` with the calls of its user functions opened into their bodies, within the node
/// `budget` (see [`crate::system::open`]); `None` when opening would take more than the budget,
/// or when a call sits inside a `∑`/`∏`/`∫` (of `expr` or of a body it opens), which the working
/// and the solving leave as written.
pub(super) fn opened_calls(expr: &Expr, scope: &Scope, budget: &mut usize) -> Option<Expr> {
    if call_in_sum(expr, scope, false, 0, budget) {
        return None;
    }
    crate::system::open(expr, scope, 0, budget).ok()
}

/// True when `expr` calls a user function inside a `∑`/`∏`/`∫` (`in_sum`: `expr` is inside
/// one), following the bodies of the functions it calls; true too when the search takes more
/// than `budget` nodes or nests deeper than [`crate::MAX_DEPTH`].
fn call_in_sum(expr: &Expr, scope: &Scope, in_sum: bool, depth: usize, budget: &mut usize) -> bool {
    let Some(left) = budget.checked_sub(1) else { return true };
    *budget = left;
    if depth > crate::MAX_DEPTH {
        return true;
    }
    match expr {
        Expr::Apply(name, args) => {
            in_sum
                || args.iter().any(|a| call_in_sum(a, scope, in_sum, depth + 1, budget))
                || scope.function(name).is_some_and(|f| call_in_sum(&f.body, scope, false, depth + 1, budget))
        }
        Expr::Nary(_) => expr.children().any(|c| call_in_sum(c, scope, true, depth + 1, budget)),
        _ => expr.children().any(|c| call_in_sum(c, scope, in_sum, depth + 1, budget)),
    }
}

/// True when `expr` reads `x`.
pub(super) fn reads(expr: &Expr, x: &str) -> bool {
    let mut names = Vec::new();
    free_names(expr, &mut names);
    names.iter().any(|n| n == x)
}

/// `Ok` when `a` and `b` are the same quantity (or vector) to within rounding.
/// Do `a` (the value of `lhs`) and `b` (of `rhs`) differ by rounding alone, measured against
/// their terms? A side that is zero (`0 kN·m = V·6 m − F·d`) leaves a residual like `1e−15 kN·m`
/// where the terms are tens: an isolated unknown that satisfies the equation, not a wrong one.
pub(super) fn cancels(a: &Value, b: &Value, lhs: &Expr, rhs: &Expr, scope: &Scope) -> bool {
    /// The largest magnitude among the terms of a sum or difference, at most 64 deep.
    pub(super) fn scale(e: &Expr, scope: &Scope, depth: usize) -> f64 {
        match e {
            Expr::Bin(BinOp::Add | BinOp::Sub, l, r) if depth < 64 => scale(l, scope, depth + 1).max(scale(r, scope, depth + 1)),
            Expr::Neg(inner) if depth < 64 => scale(inner, scope, depth + 1),
            _ => match eval(e, scope, Names::Worksheet) {
                Ok(Value::Scalar(q)) if q.value.is_finite() => q.value.abs(),
                _ => 0.0,
            },
        }
    }
    let (Value::Scalar(qa), Value::Scalar(qb)) = (a, b) else { return false };
    if a.dim() != b.dim() || !qa.value.is_finite() || !qb.value.is_finite() {
        return false;
    }
    let big = scale(lhs, scope, 0).max(scale(rhs, scope, 0));
    big > 0.0 && (qa.value - qb.value).abs() <= 1e-9 * big
}

pub(super) fn agree(a: &Value, b: &Value, opts: &Options) -> Result<(), CalcError> {
    let same_shape = match (a, b) {
        (Value::Matrix(a), Value::Matrix(b)) => (a.rows(), a.cols()) == (b.rows(), b.cols()),
        (Value::Matrix(_), _) | (_, Value::Matrix(_)) => false,
        _ => true,
    };
    let (qa, qb) = (a.quantities(), b.quantities());
    let close = |x: f64, y: f64| (x - y).abs() <= 1e-9 * x.abs().max(y.abs()).max(1e-300);
    if same_shape && a.dim() == b.dim() && qa.len() == qb.len() && qa.iter().zip(&qb).all(|(x, y)| close(x.value, y.value)) {
        return Ok(());
    }
    Err(CalcError::NotEqual { left: format_value(a, opts), right: format_value(b, opts) })
}

#[cfg(test)]
mod visit_tests {
    use super::*;
    use crate::parser::parse_env;

    fn expr(text: &str) -> Expr {
        let tokens = lex(text, false).unwrap();
        parse_env(&tokens, text.chars().count(), &|n| matches!(n, "f" | "g"), &|_| false).unwrap()
    }

    #[test]
    fn has_call_looks_inside_sums_and_products() {
        assert!(has_call(&expr("1 + f(2)")));
        assert!(has_call(&expr("1 + ∑_(i=1)^3▒g(i)")));
        assert!(has_call(&expr("∏_(i=1)^g(2)▒i")));
        assert!(!has_call(&expr("1 + ∑_(i=1)^3▒i^2")));
    }

    #[test]
    fn children_come_in_written_order_and_map_back_to_the_same_node() {
        let e = expr("∑_(i=a)^b▒c");
        let names: Vec<&Expr> = e.children().collect();
        assert_eq!(names, [&Expr::Name("a".into()), &Expr::Name("b".into()), &Expr::Name("c".into())]);
        assert_eq!(e.try_map_children(|c| Ok::<_, ()>(c.clone())), Ok(e.clone()));
        let upper = expr("[a; b]").try_map_children(|c| match c {
            Expr::Name(n) => Ok(Expr::Name(n.to_uppercase())),
            _ => Err(()),
        });
        assert_eq!(upper, Ok(expr("[A; B]")));
        assert_eq!(expr("[a; 1]").try_map_children(|c| if let Expr::Name(_) = c { Ok(c.clone()) } else { Err(()) }), Err(()));
    }
}
