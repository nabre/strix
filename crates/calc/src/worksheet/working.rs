//! Working: a statement's own working left out of it, and the substitutions a line of working
//! is written with.

use super::{
    Count, Layout, Line, Options, RegionResult, Worksheet, agree, bound_in, bound_names, has_call, is_call, own_formula, positions, requested_unit,
    units_only, with_unit,
};
use crate::eval::{Names, Value, eval};
use crate::format::{is_quantity, render};
use crate::lexer::{Tok, Token};
use crate::parser::{BinOp, Expr};
use crate::quantity::Quantity;
use crate::solve::inline_calls;
use crate::units::unit;

impl Worksheet {
    /// A statement with our own working written after it on its line (Show Steps, inline), with
    /// that working left out: `M = q·L²/8 = (12 kN/m)·(4.5 m)²/8 = 30.375 kN·m` is
    /// `M = q·L²/8 = 30.375 kN·m`, `5 m·30 cm = 5 m·0.3 m = 1.5 m²` is `5 m·30 cm = 1.5 m²`.
    /// The statement is `name = formula =` (or `name := formula =`), else `expression =`; the
    /// working is what comes between it and the result: values and units only, no parameter.
    /// `None` when there is no such working.
    pub(super) fn without_working(&self, text: &str, tokens: &[Token]) -> Option<String> {
        self.without_working_as(text, tokens).or_else(|| self.call_without_working(text, tokens))
    }

    /// A call opened with its working, as the document holds it once worked out
    /// (`M(x_1) = V·x_1 − q·x_1²/2 = (30 kN)·(3 m) − … = 45 kN·m`): the call with its result
    /// (`M(x_1) = 45 kN·m`), which is opened again. `f(a) = f(0) = -4` is
    /// [`Self::without_working_as`]'s.
    fn call_without_working(&self, text: &str, tokens: &[Token]) -> Option<String> {
        let equals = positions(tokens, |t| matches!(t, Tok::Equals));
        let first = *equals.first()?;
        if equals.len() < 2
            || !positions(tokens, |t| matches!(t, Tok::Cmp(_) | Tok::Define)).is_empty()
            || !is_call(tokens.get(..first).unwrap_or_default())
        {
            return None;
        }
        let len = text.chars().count();
        // A call that works out (its function defined, its arguments known): `f(x) = x = 3`,
        // with `x` unknown, stays a definition (and its error).
        let head = tokens.get(..first).unwrap_or_default();
        if !self.parse_expr(head, len).is_ok_and(|e| eval(&e, &self.scope, Names::Worksheet).is_ok()) {
            return None;
        }
        let mut parts: Vec<&[Token]> = Vec::new();
        let mut start = first + 1;
        for &e in equals.iter().skip(1) {
            parts.push(tokens.get(start..e)?);
            start = e + 1;
        }
        parts.push(tokens.get(start..)?);
        // The formula, then the working, then the result.
        let (last, between) = parts.split_last()?;
        let (formula, working) = between.split_first()?;
        let result = units_only(last) || self.is_working(last, len);
        if formula.is_empty() || last.is_empty() || !result || !working.iter().all(|p| self.is_working(p, len)) {
            return None;
        }
        let end = tokens.get(first)?.byte + 1;
        Some(format!("{} {}", text.get(..end)?, text.get(last.first()?.byte..)?))
    }

    /// [`Self::without_working`] for a name or an expression before the first `=`.
    fn without_working_as(&self, text: &str, tokens: &[Token]) -> Option<String> {
        if !positions(tokens, |t| matches!(t, Tok::Cmp(_))).is_empty() {
            return None;
        }
        let defines = positions(tokens, |t| matches!(t, Tok::Define));
        let equals = positions(tokens, |t| matches!(t, Tok::Equals));
        let first = *equals.first()?;
        // How many of the `=` are the statement's.
        let own = match defines.as_slice() {
            [] if matches!(tokens.get(..first), Some([Token { tok: Tok::Ident(_), .. }])) => 2,
            [] => 1,
            [d] if *d < first => 1,
            _ => return None,
        };
        let keep = *equals.get(own - 1)?;
        let end = tokens.get(keep)?.byte + 1;
        let mut parts: Vec<&[Token]> = Vec::new();
        let mut start = keep + 1;
        for &e in equals.iter().skip(own) {
            parts.push(tokens.get(start..e)?);
            start = e + 1;
        }
        parts.push(tokens.get(start..)?);
        let len = text.chars().count();
        let result = |last: &[Token], working: &[&[Token]]| {
            !last.is_empty() && (units_only(last) || self.is_working(last, len)) && working.iter().all(|p| self.is_working(p, len))
        };
        // The closed form of the statement's sums, written first (`∑… = (x + a)^n`, then its
        // values and the result when they are known): ours too.
        let formula = tokens.get(own_formula(&defines, first, own)..keep)?;
        if let Some((closed, rest)) = parts.split_first()
            && !closed.is_empty()
            && let Some(form) = self.parse_expr(formula, len).ok().and_then(|f| crate::series::closed_form(&f))
            && self.parse_expr(closed, len).is_ok_and(|e| render(&e) == render(&form))
        {
            return match rest.split_last() {
                None => Some(text.get(..end)?.to_string()),
                Some((last, working)) if result(last, working) => Some(format!("{} {}", text.get(..end)?, text.get(last.first()?.byte..)?)),
                Some(_) => None,
            };
        }
        if equals.len() <= own {
            return None;
        }
        let (last, working) = parts.split_last()?;
        if !result(last, working) {
            return None;
        }
        let from = last.first()?.byte;
        Some(format!("{} {}", text.get(..end)?, text.get(from..)?))
    }

    /// True when `part` is a step of our own working: numbers with units, constants and
    /// functions, and no parameter (`(12 kN/m)·(4.5 m)²/8`, `5 m·0.3 m`). The variable of a sum,
    /// an integral or a limit is not one, whatever is defined under its name (`∑_i▒(2·i²)` after
    /// `i = 1..5`).
    fn is_working(&self, part: &[Token], len: usize) -> bool {
        // The conditions of cases compare inside their brackets (`{█(0,&3<0@9,&otherwise)┤`).
        let outside = positions(part, |t| matches!(t, Tok::Equals | Tok::Cmp(_)));
        let mut bound = Vec::new();
        if part.iter().any(|t| matches!(t.tok, Tok::Nary(_) | Tok::Below | Tok::Under))
            && let Ok(e) = self.parse_expr(part, len)
        {
            bound_names(&e, &mut bound, 0);
        }
        part.iter().any(|t| matches!(t.tok, Tok::Num(_)))
            && outside.is_empty()
            && part.iter().all(|t| match &t.tok {
                Tok::Ident(n) if bound.contains(n) => true,
                Tok::Ident(n) => self.scope.get(n).is_none() || unit(n).is_some(),
                Tok::Warn | Tok::Define => false,
                _ => true,
            })
    }

    /// Writes the statement and its `lines` of working into `result`, as the layout says: on
    /// the statement's line (`F = m·a ⇒ a = F/m = (1 kN)/(400 kg) = 2.5 m/s²`) or one line each
    /// under it (`a = F/m`, `a = (1 kN)/(400 kg)`, `a = 2.5 m/s²`; `= …` under a formula).
    pub(super) fn lay_out(&self, result: &mut RegionResult, statement: &str, lines: Vec<Line>) {
        match self.opts.layout {
            Layout::Inline => {
                let mut shown = statement.to_string();
                for line in lines {
                    match line {
                        Line::New(t) => {
                            shown.push_str(" ⇒ ");
                            shown.push_str(&t);
                        }
                        Line::Same(_, right) => {
                            shown.push_str(" = ");
                            shown.push_str(&right);
                        }
                    }
                }
                result.display = Some(shown);
                result.steps = None;
            }
            Layout::Lines => {
                result.display = Some(statement.to_string());
                result.steps = Some(
                    lines
                        .into_iter()
                        .map(|line| match line {
                            Line::New(t) => t,
                            Line::Same(Some(name), right) => format!("{name} = {right}"),
                            Line::Same(None, right) => format!("= {right}"),
                        })
                        .collect(),
                );
            }
        }
    }

    /// `v` as a result is written: in the unit asked for in `unit` (a stale result's, a
    /// requested one), else in the automatic one (`30.375 kN·m`).
    pub(super) fn result_text(&self, v: &Value, unit: &[Token], len: usize, hint: Option<&str>) -> Option<String> {
        let request = requested_unit(unit, len).ok()?;
        let unit_text = request.as_ref().map(render).unwrap_or_default();
        let (number, shown) = self.in_unit(v, request.as_ref(), &unit_text, hint).ok()?;
        Some(with_unit(&number, &shown))
    }

    /// `f` with the parameters' values substituted (in parentheses when they carry a unit, a
    /// sign or a power of ten) and quantities of one kind in one unit; `None` when that changes
    /// nothing (no parameter, one unit per kind) or `f` is a parameter alone. `skip`: the unknown.
    pub(super) fn substituted(&self, f: &Expr, skip: Option<&str>) -> Option<String> {
        if matches!(f, Expr::Name(_)) {
            return None;
        }
        let bound = bound_in(&[f]);
        let sub = |name: &str| self.substitute(name, skip).filter(|_| !bound.iter().any(|b| b == name));
        let mut common = self.known_sums(f, skip);
        // A formula that is such a sum alone: its total is the result, nothing to work out.
        if common.iter().any(|(e, _)| std::ptr::eq(*e, f)) {
            return None;
        }
        common.extend(self.common_units(&[f], skip));
        let worked = self.with_common_units(f, &common, &sub);
        (worked != self.with_common_units(f, &[], &|_| None)).then_some(worked)
    }

    /// The sums and products of `f` over values already known (a table's columns, a list:
    /// `∑A_i·x_i`), each with its value as a substitution writes it: the total is shown
    /// (`39`, as a table's `Σ` row has it) instead of the vectors (`∑([3; 6])·([5; 4])`).
    /// One that reads `skip` (the unknown), or no vector but its own variable's values
    /// (`∑_i▒k·i²` over `i = 1..5`, `∑_(k=0)^n▒…`), is left alone.
    fn known_sums<'e>(&self, f: &'e Expr, skip: Option<&str>) -> Vec<(&'e Expr, String)> {
        fn walk<'e>(ws: &Worksheet, e: &'e Expr, skip: Option<&str>, out: &mut Vec<(&'e Expr, String)>, depth: usize) {
            if depth > crate::MAX_DEPTH {
                return;
            }
            match e {
                Expr::Num(_) | Expr::Name(_) | Expr::Unit(_) => {}
                Expr::Neg(a) => walk(ws, a, skip, out, depth + 1),
                Expr::Bin(_, a, b) | Expr::Index(a, b) | Expr::Range(a, b) => {
                    walk(ws, a, skip, out, depth + 1);
                    walk(ws, b, skip, out, depth + 1);
                }
                Expr::Call(_, args) | Expr::Apply(_, args) | Expr::Vector(args) => args.iter().for_each(|a| walk(ws, a, skip, out, depth + 1)),
                Expr::Nary(n) if matches!(n.op, '∑' | '∏') => {
                    let mut names = Vec::new();
                    ws.free_names_in(e, &mut names);
                    let known = names.iter().all(|n| Some(n.as_str()) != skip)
                        && names.iter().any(|v| Some(v) != n.var.as_ref() && matches!(ws.scope.get(v), Some(Value::Vector(_))));
                    match eval(e, &ws.scope, Names::Worksheet).ok().filter(|_| known) {
                        Some(v @ Value::Scalar(_)) => {
                            let (number, unit) = ws.auto_hinted(&v, ws.hint(e).as_deref());
                            let shown = with_unit(&number, &unit);
                            let bare = shown.chars().all(|c| c.is_ascii_digit() || c == '.' || c == ',');
                            out.push((e, if bare { shown } else { format!("({shown})") }));
                        }
                        _ => walk(ws, &n.body, skip, out, depth + 1),
                    }
                }
                Expr::Nary(n) => walk(ws, &n.body, skip, out, depth + 1),
            }
        }
        let mut out = Vec::new();
        walk(self, f, skip, &mut out, 0);
        out
    }

    /// The working of formula `f`, worth `value`, before its result: the closed form of its sums
    /// (`(x + a)^n` for a binomial sum), shown when it gives the very value the terms add up
    /// to, then the values substituted. Empty when there is nothing to show.
    ///
    /// A call of a user function is opened first (`M(6 m)` as
    /// `V_A·6 m − F_1·(6 m − 1 m)`), so the reader sees which law gives the value, then its
    /// values substituted.
    pub(super) fn working(&self, f: &Expr, skip: Option<&str>, value: &Value) -> Vec<String> {
        let opened = inline_calls(f, &self.scope, 0);
        if &opened != f
            && !has_call(&opened)
            && !is_quantity(&opened)
            && eval(&opened, &self.scope, Names::Worksheet).is_ok_and(|v| agree(value, &v, &self.opts).is_ok())
        {
            let mut lines = vec![self.written(&opened)];
            lines.extend(self.working(&opened, skip, value));
            lines.extend(self.terms_worked(&opened));
            return lines;
        }
        let closed =
            crate::series::closed_form(f).filter(|c| eval(c, &self.scope, Names::Worksheet).is_ok_and(|v| agree(value, &v, &self.opts).is_ok()));
        let mut lines: Vec<String> = closed.iter().map(|c| self.written(c)).collect();
        lines.extend(self.substituted(closed.as_ref().unwrap_or(f), skip));
        lines
    }

    /// A sum `f` with each term worked out (`167.321 kN·m − 150 kN·m − 17.321 kN·m`), so the
    /// reader sees what each term weighs and how they add up to the result; `None` when `f` is
    /// no sum of two terms or more, when a term has no single value, or when every term is
    /// already a value alone.
    fn terms_worked(&self, f: &Expr) -> Option<String> {
        fn flatten<'e>(e: &'e Expr, negative: bool, out: &mut Vec<(bool, &'e Expr)>, depth: usize) {
            match e {
                Expr::Bin(op @ (BinOp::Add | BinOp::Sub), a, b) if depth < crate::MAX_DEPTH => {
                    flatten(a, negative, out, depth + 1);
                    flatten(b, negative != (*op == BinOp::Sub), out, depth + 1);
                }
                _ => out.push((negative, e)),
            }
        }
        let mut terms = Vec::new();
        flatten(f, false, &mut terms, 0);
        // Each term a parameter or a quantity alone: the substitution already shows its value.
        if terms.len() < 2 || terms.iter().all(|(_, t)| is_quantity(t) || matches!(t, Expr::Name(_) | Expr::Num(_))) {
            return None;
        }
        let whole = self.hint(f);
        let mut out = String::new();
        for (k, (negative, term)) in terms.iter().enumerate() {
            let q = eval(term, &self.scope, Names::Worksheet).ok()?.expect_scalar().ok()?;
            let shown = Quantity { value: if *negative { -q.value } else { q.value }, ..q };
            let hint = self.hint(term).or_else(|| whole.clone());
            let (number, unit) = self.auto_hinted(&Value::Scalar(Quantity { value: shown.value.abs(), ..shown }), hint.as_deref());
            let text = with_unit(&number, &unit);
            // A term worth nothing keeps the sign it is written with (`− 0 kN·m`).
            let minus = if shown.value == 0.0 { *negative } else { shown.value < 0.0 };
            match (k, minus) {
                (0, false) => out.push_str(&text),
                (0, true) => out.push_str(&format!("-{text}")),
                (_, false) => out.push_str(&format!(" + {text}")),
                (_, true) => out.push_str(&format!(" - {text}")),
            }
        }
        Some(out)
    }

    /// Parameter `name`'s value as a substitution writes it: in parentheses when it has a unit,
    /// a sign or a power of ten, so the line reads unambiguously (`(12 kN/m)`, `2`). `None` for
    /// `skip` (the unknown) and names that are not parameters.
    pub(super) fn substitute(&self, name: &str, skip: Option<&str>) -> Option<String> {
        if Some(name) == skip {
            return None;
        }
        let shown = self.shown_whole(name)?;
        let bare = shown.chars().all(|c| c.is_ascii_digit() || c == '.' || c == ',');
        Some(if bare { shown } else { format!("({shown})") })
    }

    /// Parameter `name`'s value as [`Self::shown`] writes it, but never with digits rounded away:
    /// with [`Count::Decimals`] a value whose digits fall past the decimals (`0.0005` with 3) is
    /// written as [`Count::Auto`] would, so a substitution never reads `(0.001 kN/mm)` for it.
    fn shown_whole(&self, name: &str) -> Option<String> {
        let v = self.scope.get(name)?;
        let hint = self.scope.hints.iter().find(|(n, _)| n == name).map(|(_, h)| h.as_str());
        let (number, unit) = self.auto_hinted(v, hint);
        if self.opts.count == Count::Decimals {
            // Trailing zeros aside, does the value need more decimals than are shown?
            let trim = |t: &str| {
                if t.contains(['.', ',']) { t.trim_end_matches('0').trim_end_matches(['.', ',']).to_string() } else { t.to_string() }
            };
            let fine = Options { digits: 12, zeros: false, ..self.opts };
            let (exact, _) = self.auto_hinted_in(v, hint, &fine);
            if trim(&number) != trim(&exact) {
                let (number, unit) = self.auto_hinted_in(v, hint, &Options { count: Count::Auto, ..self.opts });
                return Some(with_unit(&number, &unit));
            }
        }
        Some(with_unit(&number, &unit))
    }
}
