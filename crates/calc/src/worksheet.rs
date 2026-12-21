//! Statements and worksheet evaluation.

use crate::eval::{DIFFERENCE, DomainConstraint, Function, Names, Scope, Value, eval, eval_scalar};
use crate::format::render;
use crate::lexer::{Tok, Token, lex, scripted_at, scripted_names};
use crate::parser::{BinOp, Expr, Func, parse, parse_scope};
use crate::quantity::{Quantity, finite};
use crate::solve::{AbsPlan, QuadraticPlan};
use crate::units::{TEMPERATURE_DIM, affine, constant, unit};
use crate::{CalcError, MAX_INPUT_CHARS};

mod options;
mod result_unit;
mod solving;
mod text;
mod units;
mod values;
mod working;

pub use options::*;
pub use text::*;

/// What a statement is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RegionKind {
    /// `name = 4.5 m`, `name = expr` with `name` new, or `name := expr`.
    Definition,
    /// An equation with one unknown that is not alone on a side (`F = m·a` with `a` unknown):
    /// solved for it, which is then defined; its value is shown after `⇒`.
    Solved,
    /// An equation whose names are all known: the two sides must agree.
    Check,
    /// `expr =` or `expr = <number> <unit>`: show the value.
    Evaluation,
    /// `name := expr =` (optionally with a number and unit after `=`): define and show.
    DefineAndShow,
    /// Not a calc statement (no `:=`, no evaluation `=`); left untouched.
    NotCalc,
}

/// The outcome of one statement.
#[derive(Debug, Clone, PartialEq)]
pub struct RegionResult {
    /// What the statement is.
    pub kind: RegionKind,
    /// The name defined (definitions only).
    pub name: Option<String>,
    /// The computed value, when evaluation succeeded.
    pub value: Option<Value>,
    /// The new linear text for the equation, or `None` to leave it unchanged (definitions and
    /// non-calc text). For an evaluation it is `<left> = <number> <unit>`, or `<left> = ⚠ <unit>`
    /// on error (the requested unit is kept when it parsed, so fixing the inputs restores it).
    pub display: Option<String>,
    /// Why the statement failed.
    pub error: Option<CalcError>,
    /// With [`Layout::Lines`], the lines shown under the statement ([`Self::display`]), one under
    /// the other: the result (`a = 2.5 m/s²`, `30.4 MPa ≤ 355 MPa ✓`) and, with
    /// [`Options::steps`], the solution before it: each step isolating the unknown (`a = F/m`),
    /// the values substituted (`a = (10 N)/(4 kg)`; `= (12 kN/m)·(4.5 m)²/8` under a formula).
    /// With [`Layout::Inline`] the same is written after the statement in [`Self::display`].
    pub steps: Option<Vec<String>>,
    /// The unknown was found numerically, and the steps show it (with [`Options::steps`]): the
    /// result says so.
    pub numeric: bool,
}

impl RegionResult {
    pub(crate) fn not_calc() -> Self {
        RegionResult { kind: RegionKind::NotCalc, name: None, value: None, display: None, error: None, steps: None, numeric: false }
    }
}

/// How an unknown was found ([`Worksheet::solve_for`]).
enum Solution {
    /// Alone on a side: `x = form`.
    Direct(Expr),
    /// Isolated (`x = form`), with the equation after each step on the way.
    Isolated(Expr, Vec<(Expr, Expr)>),
    /// Degree-2 symbolic polynomial resolution (`A·x² + B·x + C = 0`).
    Quadratic(QuadraticPlan),
    /// Absolute-value branching (`|u(x)| = rhs`).
    Abs(AbsPlan),
    /// Numerically.
    Numeric,
    /// Solved with its user functions' calls opened (`0 kN = T(x_1)` as
    /// `0 kN = 30 kN − 10 kN/m·x_1`): that equation, then how it was solved.
    Opened(Box<Solution>, (Expr, Expr)),
}

impl Solution {
    /// The expression `x` equals, when it was worked out as a single closed form.
    fn form(&self) -> Option<&Expr> {
        match self {
            Solution::Direct(f) | Solution::Isolated(f, _) => Some(f),
            Solution::Quadratic(_) | Solution::Abs(_) | Solution::Numeric => None,
            Solution::Opened(inner, _) => inner.form(),
        }
    }
}

/// A line of working under a statement (see [`Worksheet::lay_out`]).
enum Line {
    /// A new equation: a step isolating the unknown (`a = F/m`), the equation with its values
    /// (solved numerically), a check's values (`30.4 MPa ≤ 355 MPa ✓`).
    New(String),
    /// The right side of the line before, worked further: `(12 kN/m)·(4.5 m)²/8`, the result.
    /// With a name (`a`) it is written `a = …` on a line of its own; without, `= …`.
    Same(Option<String>, String),
}

/// A worksheet: statements evaluated in order against one shared [`Scope`].
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Worksheet {
    pub(crate) scope: Scope,
    pub(crate) opts: Options,
    /// Equations with several unknowns waiting for the ones that complete their system.
    pub(crate) pending: Vec<crate::system::Pending>,
    /// Statements evaluated so far: the index of the next one.
    pub(crate) statements: usize,
    /// Earlier statements the last one changed ([`Self::revisions`]).
    pub(crate) revised: Vec<(usize, RegionResult)>,
}

/// Evaluates `statements` in order with one shared scope (see [`Worksheet::eval_statement`]).
pub fn evaluate(statements: &[&str], opts: &Options) -> Vec<RegionResult> {
    let mut sheet = Worksheet::new(*opts);
    let mut results: Vec<RegionResult> = Vec::with_capacity(statements.len());
    for s in statements {
        results.push(sheet.eval_statement(s));
        for (i, r) in sheet.revised.drain(..) {
            if let Some(slot) = results.get_mut(i) {
                *slot = r;
            }
        }
    }
    for (i, r) in sheet.finish() {
        if let Some(slot) = results.get_mut(i) {
            *slot = r;
        }
    }
    results
}

impl Worksheet {
    /// An empty worksheet.
    pub fn new(opts: Options) -> Self {
        let mut scope = Scope::new();
        scope.uncertainty = opts.uncertainty;
        Worksheet { scope, opts, ..Worksheet::default() }
    }

    /// Changes the evaluation and number-format options for subsequent statements.
    pub fn set_options(&mut self, opts: Options) {
        self.scope.uncertainty = opts.uncertainty;
        self.opts = opts;
    }

    /// Evaluates an expression (`"L/2 + 10 mm"`) with the parameters defined so far, without
    /// changing the worksheet.
    pub fn eval_expr(&self, text: &str) -> Result<Value, CalcError> {
        if text.chars().count() > MAX_INPUT_CHARS {
            return Err(CalcError::TooLong { limit: MAX_INPUT_CHARS });
        }
        let tokens = self.with_scripted_names(lex(text, self.opts.decimal_comma)?);
        let expr = self.parse_expr(&tokens, text.chars().count())?;
        eval(&expr, &self.scope, Names::Worksheet)
    }

    /// `tokens` with the names written with a subscript and a superscript (`Z_RT^S`) as one
    /// token: a parameter of that name, or the name alone before the statement's first `=` or
    /// `:=` when neither part is a parameter (`Z_RT^S = 120 cm³`; with `x_1` and `n` defined,
    /// `x_1^n = 8` is still a power).
    fn with_scripted_names(&self, tokens: Vec<Token>) -> Vec<Token> {
        let defines = matches!(tokens.get(3).map(|t| &t.tok), Some(Tok::Equals | Tok::Define));
        let left = defines.then(|| scripted_at(&tokens, 0)).flatten().filter(|name| {
            let (a, b) = name.split_once('^').unwrap_or((name, ""));
            self.scope.get(a).is_none() && self.scope.get(b).is_none()
        });
        scripted_names(tokens, &|n| self.scope.get(n).is_some() || left.as_deref() == Some(n))
    }

    /// [`Self::eval_expr`], formatted as results show it, with its unit: in the unit its
    /// parameters were given or asked for (`T` given as `20 °C` is `20 °C`, not `293.15 K`; a
    /// share asked for in % is `1 %`), else the automatic one.
    pub fn show_expr(&self, text: &str) -> Result<String, CalcError> {
        let v = self.eval_expr(text)?;
        let tokens = self.with_scripted_names(lex(text, self.opts.decimal_comma)?);
        let hint = self.parse_expr(&tokens, text.chars().count()).ok().and_then(|e| self.hint(&e));
        let (number, unit) = self.auto_hinted(&v, hint.as_deref());
        Ok(with_unit(&number, &unit))
    }

    /// Parses an expression where the user functions defined so far are calls (`f(3)`).
    pub(crate) fn parse_expr(&self, tokens: &[Token], end_pos: usize) -> Result<Expr, CalcError> {
        parse_scope(tokens, end_pos, &|n| self.scope.function(n).is_some(), &|n| matches!(self.scope.get(n), Some(Value::Vector(_))), &|n| {
            self.scope.get(n).is_some()
        })
    }

    /// `f(x) = body` or `g(a, b) := body`: a name, then a list of distinct plain names in
    /// brackets, then `=` or `:=`. `worked`: the statement carried its working (read back). `None` when the statement has another shape (then it is an
    /// ordinary statement: `a(b + c) = 10`, `f(3) =`).
    fn function_definition(&mut self, tokens: &[Token], len: usize, worked: bool) -> Option<RegionResult> {
        let tok = |i: usize| tokens.get(i).map(|t| &t.tok);
        let name = match (tok(0), tok(1)) {
            // `f′(x) = …` is not a definition: `f′` is the derivative of `f`.
            (Some(Tok::Ident(name)), Some(Tok::LParen))
                if name.chars().next().is_some_and(char::is_alphabetic) && !name.ends_with(crate::calculus::PRIME) =>
            {
                name.clone()
            }
            _ => return None,
        };
        let mut params: Vec<String> = Vec::new();
        let mut i = 2;
        loop {
            match tok(i) {
                Some(Tok::Ident(p)) if p.chars().next().is_some_and(char::is_alphabetic) => params.push(p.clone()),
                _ => return None,
            }
            match tok(i + 1) {
                Some(Tok::Sep) => i += 2,
                Some(Tok::RParen) => break,
                _ => return None,
            }
        }
        let def = i + 2;
        // A built-in function (`sin(α) = 0.5`, `sum(M) =`) or nothing after `=` (`a(b) =`, a
        // product shown): an ordinary statement.
        if !matches!(tok(def), Some(Tok::Equals | Tok::Define)) || tok(def + 1).is_none() || Func::from_name(&name).is_some() {
            return None;
        }
        let failed = |err: CalcError| RegionResult {
            kind: RegionKind::Definition,
            name: Some(name.clone()),
            value: None,
            display: None,
            error: Some(err),
            steps: None,
            numeric: false,
        };
        if let Some(p) = params.iter().enumerate().find(|(k, p)| params.iter().take(*k).any(|q| q == *p)).map(|(_, p)| p) {
            self.scope.remove_function(&name);
            return Some(failed(CalcError::BadDefinition(format!("the parameter {p} of {name} is named twice"))));
        }
        let body = tokens.get(def + 1..).unwrap_or_default();
        // `f(a) =` shown (`f(a) = 5`, or `f(a) = f(2) = 5` with its working) and read back: a
        // call of known parameters with its result, no definition of a constant function.
        let known = params.iter().all(|p| self.scope.get(p).is_some());
        let result = parse(body, len).is_ok_and(|e| crate::format::is_numeric(&e) || crate::format::is_quantity(&e));
        // `M(x_0) = kN·m`: a call shown in a unit, no constant function of one unit.
        let unit_asked = units_only(body)
            && body.iter().any(|t| matches!(t.tok, Tok::Ident(_)))
            && !body.iter().any(|t| matches!(&t.tok, Tok::Ident(n) if params.contains(n) || self.scope.get(n).is_some()));
        if known && (worked || result || unit_asked) {
            return None;
        }
        // Outside brackets: the conditions of cases (`{█(−x,&x<0@x,&x≥0)┤`) compare inside theirs.
        if let Some(t) = positions(body, |t| matches!(t, Tok::Equals | Tok::Define | Tok::Cmp(_))).first().and_then(|&i| body.get(i)) {
            self.scope.remove_function(&name);
            return Some(failed(CalcError::syntax(t.pos, "a function definition has one = (call it later to show a value: f(3) =)")));
        }
        // The function's own name is a call in its body (recursion stops at MAX_CALL_DEPTH).
        // A parameter after a unit is the parameter, as in any statement (not one of the
        // function's own, which shadow it).
        let parsed = parse_scope(body, len, &|n| n == name || self.scope.function(n).is_some(), &|_| false, &|n| {
            self.scope.get(n).is_some() && !params.iter().any(|p| p == n)
        });
        match parsed {
            Ok(body) => {
                self.scope.set_function(Function { name: name.clone(), params, body });
                Some(RegionResult {
                    kind: RegionKind::Definition,
                    name: Some(name),
                    value: None,
                    display: None,
                    error: None,
                    steps: None,
                    numeric: false,
                })
            }
            Err(err) => {
                self.scope.remove_function(&name);
                Some(failed(err))
            }
        }
    }

    /// The names in `text` that are units here (not parameters or constants): `["kN", "m"]` for
    /// `M = 30.4 kN·m`; for the equation editor to style them.
    pub fn units_in(&self, text: &str) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for u in self.units_by_part(text).into_iter().flatten() {
            if !out.contains(&u) {
                out.push(u);
            }
        }
        out
    }

    /// [`Self::units_in`] part by part: between the `=`, `:=`, `⇒` and comparisons outside
    /// brackets. `F = m·a ⇒ a = 2.5 m/s²` with a mass `m` gives none, none, none, `m` and `s`:
    /// the mass in the formula, the metre in the result.
    pub fn units_by_part(&self, text: &str) -> Vec<Vec<String>> {
        // Our own marks: `⇒` parts like `=`, `±` parses like `+`, a check's `✓`/`✗` goes.
        let text: String = text
            .chars()
            .filter(|c| !matches!(c, '✓' | '✗'))
            .map(|c| match c {
                '⇒' => '=',
                '±' => '+',
                _ => c,
            })
            .collect();
        let text = text.as_str();
        let Ok(tokens) = lex(text.get(..text.len().min(MAX_INPUT_CHARS * 4)).unwrap_or(text), self.opts.decimal_comma) else { return Vec::new() };
        let cuts = positions(&tokens, |t| matches!(t, Tok::Equals | Tok::Define | Tok::Cmp(_) | Tok::Sep));
        let mut parts: Vec<&[Token]> = Vec::new();
        let mut start = 0;
        for &c in &cuts {
            parts.push(tokens.get(start..c).unwrap_or_default());
            start = c + 1;
        }
        parts.push(tokens.get(start..).unwrap_or_default());
        let char_len = text.chars().count();
        parts
            .into_iter()
            .enumerate()
            .map(|(idx, part)| {
                let after_eq = idx > 0 && cuts.get(idx - 1).and_then(|&c| tokens.get(c)).is_some_and(|t| t.tok == Tok::Equals);
                self.units_of_part(part, after_eq, char_len)
            })
            .collect()
    }

    /// The parameters defined so far.
    pub fn scope(&self) -> &Scope {
        &self.scope
    }

    /// The options.
    pub fn options(&self) -> &Options {
        &self.opts
    }

    /// Evaluates one statement, updating the scope.
    ///
    /// - `name := expr` defines `name` (a failed definition undefines it, so later uses error
    ///   instead of silently using a stale value).
    /// - `expr =` shows the value in an automatic unit; `expr = unit` or `expr = 1.2 unit`
    ///   shows it in `unit` (a stale number after `=`, including our own `1.2·10^9` form or
    ///   `⚠`, is replaced). The text after `=` must consist of units only; otherwise (`E = mc²`)
    ///   the statement is not a calc statement.
    /// - `name := expr =` defines and shows.
    ///
    /// With [`Layout::Lines`] what follows the statement goes in [`RegionResult::steps`], one
    /// line each; with [`Layout::Inline`] it is written after it in [`RegionResult::display`].
    pub fn eval_statement(&mut self, text: &str) -> RegionResult {
        self.revised.clear();
        self.statements = self.statements.saturating_add(1);
        let mut result = self.statement(text);
        // Lines: a result after `⇒` (a solved unknown, a check's values, an error) goes under the
        // statement.
        if self.opts.layout == Layout::Lines
            && result.steps.is_none()
            && let Some((statement, after)) = result.display.as_deref().and_then(|d| d.split_once(" ⇒ "))
        {
            let (statement, after) = (statement.trim().to_string(), after.trim().to_string());
            result.display = Some(statement);
            result.steps = Some(vec![after]);
        }
        result
    }

    fn statement(&mut self, text: &str) -> RegionResult {
        if text.chars().count() > MAX_INPUT_CHARS {
            return self.raw_failure(text, CalcError::TooLong { limit: MAX_INPUT_CHARS });
        }
        // A solved unknown is shown after `⇒` (with its steps, after more than one): that tail is
        // our own output, read for its unit (the last one: `⇒ d = √(4·A/π) = … = 0.08 m`).
        let (text, tail) = match text.find('⇒') {
            Some(b) => (text.get(..b).unwrap_or(text).trim_end(), text.rfind('⇒').and_then(|e| text.get(e + '⇒'.len_utf8()..))),
            None => (text, None),
        };
        let tokens = match lex(text, self.opts.decimal_comma) {
            Ok(tokens) => tokens,
            Err(err) => return self.raw_failure(text, err),
        };
        // Our own working after the statement (Show Steps on its line) is not read: only the
        // statement and its result (`M = q·L²/8 = (12 kN/m)·(4.5 m)²/8 = 30.375 kN·m` reads as
        // `M = q·L²/8 = 30.375 kN·m`).
        let reduced = self.without_working(text, &tokens);
        let (text, tokens) = match &reduced {
            Some(r) => match lex(r, self.opts.decimal_comma) {
                Ok(tokens) => (r.as_str(), tokens),
                Err(_) => (text, tokens),
            },
            None => (text, tokens),
        };
        let tokens = self.with_scripted_names(tokens);
        let len = text.chars().count();
        // `f(x) = 2·x + 1` defines a function; it is never an equation to solve.
        if let Some(result) = self.function_definition(&tokens, len, reduced.is_some()) {
            return result;
        }
        let (main_text, main_tokens, inline_constraints) = match self.extract_inline_constraints(text, &tokens, len) {
            Some((mt, mtoks, cs)) => (mt, mtoks, cs),
            None => (text, tokens.as_slice(), Vec::new()),
        };
        let main_len = main_text.chars().count();
        // `=` inside brackets is part of an expression (the lower limit of `∑_(i=1)`).
        let comparisons: Vec<usize> = positions(main_tokens, |t| matches!(t, Tok::Cmp(_)));
        if let [cmp] = comparisons.as_slice()
            && !main_tokens.iter().any(|t| matches!(t.tok, Tok::Define | Tok::Equals))
        {
            return self.comparison(main_text, main_tokens, *cmp, main_len);
        }
        let defines: Vec<usize> = positions(main_tokens, |t| matches!(t, Tok::Define));
        let equals: Vec<usize> = positions(main_tokens, |t| matches!(t, Tok::Equals));
        let full_label = (!inline_constraints.is_empty()).then_some(text.trim());
        match (defines.as_slice(), equals.as_slice()) {
            ([], []) => RegionResult::not_calc(),
            ([], _) => self.equation(main_text, main_tokens, &equals, tail, main_len, &inline_constraints, full_label),
            ([def], []) if inline_constraints.is_empty() => self.definition(main_text, main_tokens, *def, None, main_len),
            ([def], [eq]) if def < eq && inline_constraints.is_empty() => self.definition(main_text, main_tokens, *def, Some(*eq), main_len),
            _ => {
                let at = equals.iter().chain(defines.iter().skip(1)).min().and_then(|&i| main_tokens.get(i));
                let err = CalcError::syntax(at.map_or(0, |t| t.pos), "a statement takes one := and at most one = after it");
                self.raw_failure(text, err)
            }
        }
    }

    /// Extracts trailing `; t > 0` / `, t > 0` domain constraints outside parentheses/brackets.
    fn extract_inline_constraints<'a>(
        &self,
        text: &'a str,
        tokens: &'a [Token],
        len: usize,
    ) -> Option<(&'a str, &'a [Token], Vec<DomainConstraint>)> {
        let seps = positions(tokens, |t| matches!(t, Tok::Sep));
        let &first_sep = seps.first()?;
        if first_sep == 0 {
            return None;
        }
        let mut constraints = Vec::with_capacity(seps.len());
        let mut start = first_sep + 1;
        for &end in seps.iter().skip(1).chain([tokens.len()].iter()) {
            let seg = tokens.get(start..end)?;
            let seg_end_pos = tokens.get(end).map_or(len, |t| t.pos);
            constraints.extend(self.parse_constraint_tokens(seg, seg_end_pos)?);
            start = end + 1;
        }
        let head_byte = tokens.get(first_sep)?.byte;
        let head_text = text.get(..head_byte)?.trim_end();
        Some((head_text, tokens.get(..first_sep)?, constraints))
    }

    /// `t > 0`, or an interval `0 m ≤ x ≤ 6 m` (two constraints, the unknown in the middle).
    fn parse_constraint_tokens(&self, seg: &[Token], end_pos: usize) -> Option<Vec<DomainConstraint>> {
        let cmps = positions(seg, |t| matches!(t, Tok::Cmp(_)));
        let pos_of = |i: usize| seg.get(i).map_or(end_pos, |t| t.pos);
        let op_at = |i: usize| match seg.get(i).map(|t| &t.tok) {
            Some(Tok::Cmp(op)) => Some(*op),
            _ => None,
        };
        match cmps.as_slice() {
            [cmp] => {
                let l = self.parse_expr(seg.get(..*cmp)?, pos_of(*cmp)).ok()?;
                let r = self.parse_expr(seg.get(*cmp + 1..)?, end_pos).ok()?;
                Some(vec![self.domain_constraint_from_exprs(&l, &r, op_at(*cmp)?)?])
            }
            [c1, c2] => {
                let (o1, o2) = (op_at(*c1)?, op_at(*c2)?);
                // Both the same way: `a ≤ x ≤ b` or `b ≥ x ≥ a`.
                let rising = |o: char| matches!(o, '<' | '≤');
                let falling = |o: char| matches!(o, '>' | '≥');
                if !(rising(o1) && rising(o2) || falling(o1) && falling(o2)) {
                    return None;
                }
                let a = self.parse_expr(seg.get(..*c1)?, pos_of(*c1)).ok()?;
                let x = self.parse_expr(seg.get(*c1 + 1..*c2)?, pos_of(*c2)).ok()?;
                let b = self.parse_expr(seg.get(*c2 + 1..)?, end_pos).ok()?;
                if !matches!(x, Expr::Name(_)) {
                    return None;
                }
                Some(vec![self.domain_constraint_from_exprs(&a, &x, o1)?, self.domain_constraint_from_exprs(&x, &b, o2)?])
            }
            _ => None,
        }
    }

    fn domain_constraint_from_exprs(&self, l: &Expr, r: &Expr, op: char) -> Option<DomainConstraint> {
        let unknowns = self.unknowns(l, r);
        let [var] = unknowns.as_slice() else { return None };
        if matches!(l, Expr::Name(n) if n == var) {
            let bound = eval_scalar(r, &self.scope, Names::Worksheet).ok()?;
            return Some(DomainConstraint { var: var.clone(), op, bound });
        }
        if matches!(r, Expr::Name(n) if n == var) {
            let bound = eval_scalar(l, &self.scope, Names::Worksheet).ok()?;
            let flipped = match op {
                '<' => '>',
                '>' => '<',
                '≤' => '≥',
                '≥' => '≤',
                other => other,
            };
            return Some(DomainConstraint { var: var.clone(), op: flipped, bound });
        }
        None
    }

    /// A statement with `=` only: `x = 4.5 m` (define), `expr =` / `expr = unit` (show), or an
    /// equation `a = b` (optionally followed by `= unit` to show the result) that defines its one
    /// unknown.
    #[allow(clippy::too_many_arguments)]
    fn equation(
        &mut self,
        text: &str,
        tokens: &[Token],
        equals: &[usize],
        tail: Option<&str>,
        len: usize,
        extra: &[DomainConstraint],
        full_label: Option<&str>,
    ) -> RegionResult {
        let mut parts = Vec::with_capacity(equals.len() + 1);
        let mut start = 0;
        for &e in equals {
            parts.push(start..e);
            start = e + 1;
        }
        parts.push(start..tokens.len());
        // `A = 3 m·50 cm = 3 m·0.5 m`: our own working after the last `=` (shown with steps),
        // read back; it asks for nothing more, like a bare last `=`.
        let ours = match parts.as_slice() {
            [p0, p1, p2] => {
                let slice = |r: &std::ops::Range<usize>| tokens.get(r.clone()).unwrap_or_default();
                let end = |r: &std::ops::Range<usize>| tokens.get(r.end).map_or(len, |t| t.pos);
                let numbers = slice(p2).iter().filter(|t| matches!(t.tok, Tok::Num(_))).count();
                let named = |r: &std::ops::Range<usize>| matches!(slice(r), [Token { tok: Tok::Ident(_), .. }]);
                numbers >= 2
                    && stale_matrix(slice(p2)) == 0
                    && ((named(p0) && self.developed(slice(p1), end(p1)).is_some()) || (named(p1) && self.developed(slice(p0), end(p0)).is_some()))
            }
            _ => false,
        };
        if ours && let Some(last) = parts.last_mut() {
            *last = tokens.len()..tokens.len();
        }
        let part = |i: usize| parts.get(i).and_then(|r| tokens.get(r.clone())).unwrap_or_default();
        let last = part(parts.len() - 1);
        // A defined parameter alone after `=` is that parameter, not a unit spelled the same:
        // with `A = 0.5 m²`, `b·h = A` is a check, not "show in amperes" (ISO 80000: only after
        // a number is a name a unit). Only when the parameter has the other side's kind: with a
        // number `m := 3`, `1 km = m` still asks for metres.
        let parameter_alone = match last {
            [Token { tok: Tok::Ident(n), .. }] => self.scope.get(n).and_then(|v| v.scalar()).is_some_and(|p| {
                let end = parts.first().and_then(|r| tokens.get(r.end)).map_or(len, |t| t.pos);
                self.parse_expr(part(0), end)
                    .ok()
                    .and_then(|l| eval(&l, &self.scope, Names::Worksheet).ok())
                    .and_then(|v| v.scalar())
                    .is_some_and(|l| l.dim == p.dim)
            }),
            _ => false,
        };
        // A powered bare identifier (`V = d^3` with `V = 8 m³`) whose unit dimension (`d³` = `s³`)
        // differs from the known left side (`m³`) is an equation for that unknown, not a display unit.
        let powered_unknown = parts.len() == 2
            && !starts_with_number(last)
            && {
                let end0 = parts.first().and_then(|r| tokens.get(r.end)).map_or(len, |t| t.pos);
                match (self.parse_expr(part(0), end0).ok(), self.parse_expr(last, len).ok()) {
                    (Some(l), Some(r_expr @ Expr::Bin(BinOp::Pow, _, _))) if matches!(&r_expr, Expr::Bin(BinOp::Pow, b, _) if matches!(&**b, Expr::Name(n) if self.scope.get(n).is_none())) => {
                        match (eval(&l, &self.scope, Names::Worksheet).ok(), eval(&r_expr, &self.scope, Names::UnitsOnly).ok()) {
                            (Some(lv), Some(uv)) => lv.dim() != uv.dim(),
                            _ => false,
                        }
                    }
                    // `h·r = A` with `h·r` an area: `A` is the unknown, not "in amperes". A
                    // parameter alone (`L = s`) or data (`1 = kN`) before `=` still ask for a unit.
                    (Some(l), Some(r_expr))
                        if matches!(&r_expr, Expr::Name(n) if self.scope.get(n).is_none() && self.reads_parameter(&l, n))
                            && !matches!(l, Expr::Name(_)) =>
                    {
                        match (eval(&l, &self.scope, Names::Worksheet).ok(), eval(&r_expr, &self.scope, Names::UnitsOnly).ok()) {
                            (Some(lv), Some(uv)) => lv.dim() != uv.dim(),
                            _ => false,
                        }
                    }
                    _ => false,
                }
            };
        let shows = parts.len() >= 2
            && units_only(last)
            && !parameter_alone
            && !powered_unknown
            && !(parts.len() == 2 && !matches!(part(0), [Token { tok: Tok::Ident(_), .. }]) && self.unit_named_unknown(last));
        match parts.len() - usize::from(shows) {
            1 => {
                // `L = 4.5 m`, `x^2 + x = 6`, `x^2 + x·1 m = A`: a number or a parameter after `=`
                // with an unknown before it makes an equation; with every name known it is a
                // result to refresh, and units alone (`a = m/s^2`) ask for a display unit.
                let reciprocal = matches!(last, [Token { tok: Tok::Num(n), .. }, Token { tok: Tok::Slash, .. }, ..] if *n == 1.0);
                let pure_display_unit = (!starts_with_number(last) || reciprocal)
                    && !last.is_empty()
                    && requested_unit(last, len).ok().flatten().is_some_and(|u| written_unit(&u, 0))
                    && {
                        let end0 = parts.first().and_then(|r| tokens.get(r.end)).map_or(len, |t| t.pos);
                        self.parse_expr(part(0), end0).ok().is_some_and(|l| self.unknowns(&l, &Expr::Num(0.0)).is_empty())
                    };
                let reads_parameter = !pure_display_unit
                    && last.iter().any(|t| matches!(&t.tok, Tok::Ident(n) if self.scope.get(n).is_some() || self.scope.function(n).is_some()));
                if (!pure_display_unit && starts_with_number(last)) || reads_parameter {
                    // For a formatted matrix, any trailing names are its display unit.
                    let has_unknown = if stale_matrix(last) > 0 {
                        self.parse_expr(part(0), len).is_ok_and(|l| !self.unknowns(&l, &Expr::Num(0.0)).is_empty())
                    } else {
                        self.has_unknown(part(0), last, len)
                    };
                    if has_unknown {
                        return self.solve(text, tokens, &parts, false, tail, len, extra, full_label);
                    }
                }
                match equals.first() {
                    Some(&eq) => self.evaluation(text, tokens, eq, len),
                    None => RegionResult::not_calc(),
                }
            }
            2 => self.solve(text, tokens, &parts, shows, tail, len, extra, full_label),
            _ => {
                let pos = equals.get(1).and_then(|&i| tokens.get(i)).map_or(0, |t| t.pos);
                let err = CalcError::syntax(pos, "an equation has two sides; a last = only shows the result");
                RegionResult { error: Some(err), ..RegionResult::not_calc() }
            }
        }
    }

    /// True when `expr` reads a parameter other than `x` (`h·r`, not `3 m·5 m`).
    fn reads_parameter(&self, expr: &Expr, x: &str) -> bool {
        let mut names = Vec::new();
        self.free_names_in(expr, &mut names);
        names.iter().any(|n| n != x && self.scope.get(n).is_some())
    }

    /// True when `left = right` (both parsed) has an unknown name.
    fn has_unknown(&self, left: &[Token], right: &[Token], len: usize) -> bool {
        match (self.parse_expr(left, len), self.parse_expr(right, len)) {
            (Ok(l), Ok(r)) => !self.unknowns(&l, &r).is_empty(),
            _ => false,
        }
    }

    /// A check `a ≤ b` (`≥ < > ≠`): both sides must have the same kind; it is shown as
    /// `a ≤ b ⇒ 5.4 MPa ≤ 355 MPa ✓` (`✗` when it fails, which is also reported as an error).
    /// Nearly equal sides count as equal.
    fn comparison(&mut self, text: &str, tokens: &[Token], cmp: usize, len: usize) -> RegionResult {
        let op = match tokens.get(cmp).map(|t| &t.tok) {
            Some(Tok::Cmp(c)) => *c,
            _ => return RegionResult::not_calc(),
        };
        let cmp_pos = tokens.get(cmp).map_or(len, |t| t.pos);
        let left = tokens.get(..cmp).unwrap_or_default();
        let right = tokens.get(cmp + 1..).unwrap_or_default();
        let (Ok(l), Ok(r)) = (self.parse_expr(left, cmp_pos), self.parse_expr(right, len)) else {
            return RegionResult::not_calc();
        };
        if !self.unknowns(&l, &r).is_empty() {
            if let Some(constraint) = self.domain_constraint_from_exprs(&l, &r, op) {
                self.scope.add_constraint(constraint);
            }
            return RegionResult::not_calc();
        }
        let values = eval(&l, &self.scope, Names::Worksheet)
            .and_then(|a| Ok((a.expect_scalar()?, eval(&r, &self.scope, Names::Worksheet)?.expect_scalar()?)))
            .and_then(|(a, b)| {
                a.same_dim(b, "compare")?;
                Ok((a, b))
            });
        let result = values.and_then(|(a, b)| {
            let close = (a.value - b.value).abs() <= 1e-9 * a.value.abs().max(b.value.abs());
            let holds = match op {
                '≤' => a.value <= b.value || close,
                '≥' => a.value >= b.value || close,
                '<' => a.value < b.value && !close,
                '>' => a.value > b.value && !close,
                _ => !close,
            };
            // Both sides in the left side's unit, so they read side by side.
            let (na, unit) = self.auto_hinted(&Value::Scalar(a), self.hint(&l).as_deref());
            let u = lex(&unit, false).ok().and_then(|t| parse(&t, unit.chars().count()).ok());
            let scale = u.and_then(|e| eval_scalar(&e, &self.scope, Names::UnitsOnly).ok()).unwrap_or(Quantity::number(1.0));
            let nb = in_unit_text(&Value::Scalar(b), scale, &unit, &self.opts)?;
            let shown = format!("{} {op} {}", with_unit(&na, &unit), with_unit(&nb, &unit));
            Ok((holds, shown))
        });
        let text = text.trim();
        match result {
            Ok((holds, shown)) => RegionResult {
                kind: RegionKind::Check,
                name: None,
                value: None,
                display: Some(format!("{text} ⇒ {shown} {}", if holds { '✓' } else { '✗' })),
                error: (!holds).then_some(CalcError::CheckFailed(shown)),
                steps: None,
                numeric: false,
            },
            Err(err) => RegionResult {
                kind: RegionKind::Check,
                name: None,
                value: None,
                display: Some(format!("{text} ⇒ ⚠")),
                error: Some(err),
                steps: None,
                numeric: false,
            },
        }
    }

    /// Defines `name` as `value` (undefines it on an error).
    fn assign(&mut self, kind: RegionKind, name: &str, value: Result<Value, CalcError>, hint: Option<String>) -> RegionResult {
        let display = None;
        match value {
            Ok(v) => {
                self.scope.set(name, v.clone());
                self.set_hint(name, hint);
                RegionResult { kind, name: Some(name.to_string()), value: Some(v), display, error: None, steps: None, numeric: false }
            }
            Err(err) => {
                self.scope.remove(name);
                self.set_hint(name, None);
                RegionResult { kind, name: Some(name.to_string()), value: None, display, error: Some(err), steps: None, numeric: false }
            }
        }
    }

    /// True when the units after the last `=` read as an expression of parameters with one
    /// letter that is no parameter: `tan(α) = d/h` with `h` a height is an equation in `d`, not
    /// "in days per hour". Units written after a number (`= 3 d/h`), a request with no
    /// parameter in it (`= kN·m`), after a name alone (`v = m/s`) or after a result
    /// (`v = d/t = m/s`) stay units.
    fn unit_named_unknown(&self, last: &[Token]) -> bool {
        if starts_with_number(last) {
            return false;
        }
        let mut param = false;
        let mut letter = false;
        let mut prev_num = false;
        for t in last {
            if let Tok::Ident(n) = &t.tok {
                if self.scope.get(n).is_some() {
                    param = true;
                } else if !prev_num && n.chars().count() == 1 && n.chars().all(char::is_alphabetic) {
                    letter = true;
                }
            }
            prev_num = matches!(t.tok, Tok::Num(_));
        }
        param && letter
    }

    /// A solved unknown's value and the unit hint it is shown with: a plain number asked for
    /// in `%`, `‰`, `°`… (`asked`, the text after the result's `=`) keeps that unit wherever it
    /// is shown (the results summary, a value in the text), else the hint of what it equals
    /// (`other`); the value rounded to the format's step before it is defined, so later
    /// statements read it so.
    fn solved_value(
        &self,
        value: Result<Value, CalcError>,
        other: Option<&Expr>,
        asked: &[Token],
        len: usize,
    ) -> (Result<Value, CalcError>, Option<String>) {
        let unit = match &value {
            Ok(v) if !asked.is_empty() => self.asked_dimensionless(asked, v, len),
            _ => None,
        };
        let hint = unit.or_else(|| other.and_then(|e| self.hint(e)));
        // A datum defined without a result shown (`ν = 0.33`, `α = 0.0002/K`) is kept as given.
        let datum = asked.is_empty() && other.is_some_and(|e| self.is_datum(e));
        let value = if datum { value } else { self.stepped(value, asked, len, hint.as_deref()) };
        (value, hint)
    }

    /// True when `e` is a datum, numbers and units only (`0.33`, `4.5 m`, `0.0002/K`): no
    /// parameter, constant or function to work out. The rounding step leaves data alone unless
    /// their result is shown.
    fn is_datum(&self, e: &Expr) -> bool {
        fn walk(e: &Expr, unit_name: &dyn Fn(&str) -> bool) -> bool {
            match e {
                Expr::Num(_) | Expr::Unit(_) => true,
                Expr::Name(n) => unit_name(n),
                Expr::Neg(a) => walk(a, unit_name),
                Expr::Bin(_, a, b) => walk(a, unit_name) && walk(b, unit_name),
                Expr::Vector(items) | Expr::Call(Func::Matrix, items) => items.iter().all(|i| walk(i, unit_name)),
                _ => false,
            }
        }
        walk(e, &|n| self.scope.get(n).is_none() && unit(n).is_some())
    }

    /// The dimensionless unit asked for after a result's `=` (`= %`, `= ‰`, `= °`, `= gon`) when
    /// the value `v` is a plain number.
    fn asked_dimensionless(&self, rhs: &[Token], v: &Value, len: usize) -> Option<String> {
        if !v.dim().is_dimensionless() {
            return None;
        }
        let asked = render(&requested_unit(rhs, len).ok()??);
        unit(&asked).is_some_and(|q| q.dim.is_dimensionless()).then_some(asked)
    }

    /// When `expr` is a matrix transpose `base^T`, returns `base`.
    fn transpose_base<'e>(&self, expr: &'e Expr) -> Option<&'e Expr> {
        let Expr::Bin(BinOp::Pow, base, exponent) = expr else {
            return None;
        };
        if !matches!(exponent.as_ref(), Expr::Name(n) if n == "T") {
            return None;
        }
        self.is_matrix_base(base, 0).then_some(base.as_ref())
    }

    /// True when `expr` denotes a matrix value in the current scope.
    fn is_matrix_base(&self, expr: &Expr, depth: usize) -> bool {
        if depth > crate::MAX_DEPTH {
            return false;
        }
        match expr {
            Expr::Call(Func::Matrix, _) => true,
            Expr::Name(n) => matches!(self.scope.get(n), Some(Value::Matrix(_))),
            Expr::Neg(inner) => self.is_matrix_base(inner, depth + 1),
            Expr::Bin(BinOp::Add | BinOp::Sub, l, r) => self.is_matrix_base(l, depth + 1) || self.is_matrix_base(r, depth + 1),
            Expr::Bin(BinOp::Div | BinOp::Pow, base, _) => self.is_matrix_base(base, depth + 1),
            Expr::Bin(BinOp::Mul, l, r) => {
                let left = self.is_matrix_base(l, depth + 1);
                let right = self.is_matrix_base(r, depth + 1);
                if !left && !right {
                    return false;
                }
                if right {
                    return true;
                }
                // `Matrix · Vector` produces a vector, not a matrix.
                match eval(expr, &self.scope, Names::Worksheet) {
                    Ok(v) => matches!(v, Value::Matrix(_)),
                    Err(_) => {
                        !matches!(r.as_ref(), Expr::Vector(_))
                            && !matches!(r.as_ref(), Expr::Name(n) if matches!(self.scope.get(n), Some(Value::Vector(_))))
                    }
                }
            }
            Expr::Apply(_, _) | Expr::Call(Func::Cases, _) => matches!(eval(expr, &self.scope, Names::Worksheet), Ok(Value::Matrix(_))),
            _ => false,
        }
    }

    /// Free names of `expr` in the current scope, ignoring the `T` operator of matrix transposes.
    fn free_names_in(&self, expr: &Expr, out: &mut Vec<String>) {
        fn walk(ws: &Worksheet, expr: &Expr, bound: &mut Vec<String>, out: &mut Vec<String>, depth: usize) {
            if depth > crate::MAX_DEPTH {
                return;
            }
            if let Some(base) = ws.transpose_base(expr) {
                walk(ws, base, bound, out, depth + 1);
                return;
            }
            match expr {
                Expr::Num(_) | Expr::Unit(_) => {}
                Expr::Name(n) => {
                    let n = match n.split_once('_') {
                        Some((base, index)) if !base.is_empty() && bound.iter().any(|b| b == index) && ws.scope.get(n).is_none() => base,
                        _ => n.as_str(),
                    };
                    if !bound.iter().any(|b| b == n) && !out.iter().any(|o| o == n) {
                        out.push(n.to_string());
                    }
                }
                Expr::Neg(e) => walk(ws, e, bound, out, depth + 1),
                Expr::Bin(_, a, b) | Expr::Index(a, b) | Expr::Range(a, b) => {
                    walk(ws, a, bound, out, depth + 1);
                    walk(ws, b, bound, out, depth + 1);
                }
                Expr::Call(f, args) if f.is_rounding() => args.iter().take(2).for_each(|a| walk(ws, a, bound, out, depth + 1)),
                Expr::Call(_, args) | Expr::Apply(_, args) | Expr::Vector(args) => {
                    args.iter().for_each(|a| walk(ws, a, bound, out, depth + 1));
                }
                Expr::Nary(n) => {
                    for e in [&n.from, &n.to].into_iter().flatten() {
                        walk(ws, e, bound, out, depth + 1);
                    }
                    if let Some(var) = &n.var {
                        if n.from.is_none() && !bound.contains(var) && !out.contains(var) {
                            out.push(var.clone());
                        }
                        bound.push(var.clone());
                        walk(ws, &n.body, bound, out, depth + 1);
                        bound.pop();
                    } else {
                        walk(ws, &n.body, bound, out, depth + 1);
                    }
                }
            }
        }
        walk(self, expr, &mut Vec::new(), out, 0);
    }

    /// The names of an equation that have no value: not parameters, constants or units — except
    /// that a name alone on a side is unknown whenever it is not a parameter (`m = 3 kg` defines
    /// `m` although `m` is also the metre).
    fn unknowns(&self, lhs: &Expr, rhs: &Expr) -> Vec<String> {
        let defined = |n: &str| self.scope.get(n).is_some();
        let mut names = Vec::new();
        for side in [lhs, rhs] {
            self.free_names_in(side, &mut names);
        }
        let alone = |n: &str| [lhs, rhs].iter().any(|e| matches!(e, Expr::Name(m) if m == n));
        names.retain(|n| {
            // A function's name alone on a side is a name like any other (`det = a·d − b·c`),
            // unless it is a unit too (`α = arcsec`).
            let function = Func::from_name(n).is_some() && !(alone(n) && unit(n).is_none());
            !defined(n) && !function && (alone(n) || (constant(n).is_none() && !self.element(n)))
        });
        // `k = 0.0002/K`: the name alone is what is defined; another name that is a unit is that
        // unit (`K`, per kelvin), not a second unknown — only when the other side is a datum,
        // numbers and units: in `F = m·g` with `m` undefined, `m` is no metre but an unknown.
        let datum = match (lhs, rhs) {
            (Expr::Name(_), other) | (other, Expr::Name(_)) => self.is_datum(other),
            _ => false,
        };
        if datum && names.len() > 1 && names.iter().any(|n| alone(n)) {
            names.retain(|n| alone(n) || unit(n).is_none());
        }
        names
    }

    /// True when the undefined name `n` reads an element of a vector by its subscript (`x_2`,
    /// `x_k` with `k` a number), as the evaluation does.
    fn element(&self, n: &str) -> bool {
        let Some((base, index)) = n.split_once('_') else { return false };
        matches!(self.scope.get(base), Some(Value::Vector(_)))
            && (index.parse::<u32>().is_ok() || matches!(self.scope.get(index), Some(Value::Scalar(q)) if q.dim.is_dimensionless()))
    }

    fn evaluation(&mut self, text: &str, tokens: &[Token], eq: usize, len: usize) -> RegionResult {
        let left = tokens.get(..eq).unwrap_or_default();
        let rhs = tokens.get(eq.saturating_add(1)..).unwrap_or_default();
        let Some(eq_token) = tokens.get(eq) else {
            return RegionResult::not_calc();
        };
        let left_text = text.get(..eq_token.byte).unwrap_or(text).trim();
        // The working with quantities of one kind in one unit: `5 m·30 cm` is `5 m·0.3 m`.
        let developed = self.developed(left, eq_token.pos);
        // Our own working after `=` (read back from a document, perhaps from older data) asks
        // for nothing more: it has two quantities or more, where a stale result has one number.
        let numbers = rhs.iter().filter(|t| matches!(t.tok, Tok::Num(_))).count();
        let ours = developed.is_some() && numbers >= 2 && stale_matrix(rhs) == 0;
        let rhs = if ours { &[][..] } else { rhs };
        if left.is_empty() || !units_only(rhs) {
            return RegionResult::not_calc();
        }
        let shown = self.parse_expr(left, eq_token.pos).ok();
        self.remember_result_unit(rhs, len, shown.as_ref());
        let (value, display, error) = self.show(left_text, left, eq_token.pos, rhs, len);
        let mut result = RegionResult { kind: RegionKind::Evaluation, name: None, value, display: None, error, steps: None, numeric: false };
        // Names without a value (not parameters, constants or units): no number to show, but
        // a sum with a closed form is worth that formula
        // (`∑_(k=0)^n▒(n¦k)·x^k·a^(n-k) = (x + a)^n`). A unit asked for needs a number.
        // Only the errors a name without a value gives (one spelled like a unit, `N` or `h`, is
        // read as that unit): a value that breaks the sum (`n = 2.5`) stays an error.
        if matches!(result.error, Some(CalcError::UnknownName(_) | CalcError::NeedsDimensionless { .. } | CalcError::DimensionMismatch { .. }))
            && matches!(requested_unit(rhs, len), Ok(None))
            && let Ok(expr) = self.parse_expr(left, eq_token.pos)
            && !self.unknowns(&expr, &Expr::Num(0.0)).is_empty()
            && let Some(closed) = crate::series::closed_form(&expr).filter(|c| !crate::series::has_nary(c))
        {
            result.error = None;
            result.display = Some(format!("{left_text} = {}", self.written(&closed)));
            return result;
        }
        // With steps: the closed form of a sum, the values substituted (in one unit per kind),
        // then the result.
        if self.opts.steps
            && result.error.is_none()
            && let Ok(expr) = self.parse_expr(left, eq_token.pos)
            && let Some(v) = &result.value
            && let worked = self.working(&expr, None, v)
            && !worked.is_empty()
            && let Some(shown) = display.get(left_text.len()..).map(str::trim).and_then(|r| r.strip_prefix('='))
        {
            let lines = worked.into_iter().chain([shown.trim().to_string()]).map(|line| Line::Same(None, line)).collect();
            self.lay_out(&mut result, left_text, lines);
            return result;
        }
        result.display = Some(display);
        result
    }

    /// `expr` (tokens) with its quantities of one kind in one unit, when that changes anything.
    fn developed(&self, expr: &[Token], end: usize) -> Option<String> {
        let parsed = self.parse_expr(expr, end).ok()?;
        let common = self.common_units(&[&parsed], None);
        (!common.is_empty()).then(|| self.with_common_units(&parsed, &common, &|_| None))
    }

    fn definition(&mut self, text: &str, tokens: &[Token], def: usize, eq: Option<usize>, len: usize) -> RegionResult {
        let kind = if eq.is_some() { RegionKind::DefineAndShow } else { RegionKind::Definition };
        let eq_token = eq.and_then(|i| tokens.get(i));
        let left_text = eq_token.map(|t| text.get(..t.byte).unwrap_or(text).trim());
        let failed = |name: Option<String>, err: CalcError| RegionResult {
            kind,
            name,
            value: None,
            display: left_text.map(|l| format!("{l} = ⚠")),
            error: Some(err),
            steps: None,
            numeric: false,
        };
        let name = match tokens.get(..def) {
            Some([Token { tok: Tok::Ident(name), .. }]) if name.chars().next().is_some_and(char::is_alphabetic) => name.clone(),
            _ => {
                let pos = tokens.get(def).map_or(0, |t| t.pos);
                return failed(None, CalcError::syntax(pos, "the left side of := must be a single name"));
            }
        };
        if Func::from_name(&name).is_some() {
            return failed(Some(name.clone()), CalcError::BadDefinition(format!("{name} is a function and cannot be redefined")));
        }
        let body_end = eq.unwrap_or(tokens.len());
        let body = tokens.get(def.saturating_add(1)..body_end).unwrap_or_default();
        let body_end_pos = eq_token.map_or(len, |t| t.pos);
        if starts_with_number(body) && units_only(body) {
            self.remember_unit(body, len);
        }
        if let Some(e) = eq {
            let shown = self.parse_expr(body, body_end_pos).ok();
            self.remember_result_unit(tokens.get(e.saturating_add(1)..).unwrap_or_default(), len, shown.as_ref());
        }
        let developed = eq_token.and_then(|t| self.developed(body, t.pos));
        let mut lines = None;
        let (value, display, error) = match (eq_token, left_text) {
            (Some(eq_token), Some(left_text)) => {
                let rhs = tokens.get(body_end.saturating_add(1)..).unwrap_or_default();
                // Our own working after `=` (`A := 3 m·50 cm = 3 m·0.5 m`) asks for nothing more.
                let numbers = rhs.iter().filter(|t| matches!(t.tok, Tok::Num(_))).count();
                let rhs = if developed.is_some() && numbers >= 2 && stale_matrix(rhs) == 0 { &[][..] } else { rhs };
                let (value, display, error) = self.show(left_text, body, eq_token.pos, rhs, len);
                // With steps: the values substituted (in one unit per kind), then the result.
                let worked = match (&value, self.opts.steps && error.is_none()) {
                    (Some(v), true) => self.parse_expr(body, eq_token.pos).map(|e| self.working(&e, None, v)).unwrap_or_default(),
                    _ => Vec::new(),
                };
                match display.get(left_text.len()..).map(str::trim).and_then(|r| r.strip_prefix('=')) {
                    Some(shown) if !worked.is_empty() => {
                        let all = worked.into_iter().chain([shown.trim().to_string()]).map(|line| Line::Same(None, line)).collect();
                        lines = Some((left_text, all));
                        (value, None, error)
                    }
                    _ => (value, Some(display), error),
                }
            }
            // Not shown, but a result rounded to the format's step all the same (a datum stays
            // as given).
            _ => {
                let parsed = self.parse_expr(body, body_end_pos);
                let hint = parsed.as_ref().ok().and_then(|e| self.hint(e));
                let datum = parsed.as_ref().is_ok_and(|e| self.is_datum(e));
                let value = parsed.and_then(|e| eval(&e, &self.scope, Names::Worksheet));
                let value = if datum { value } else { self.stepped(value, &[], len, hint.as_deref()) };
                match value {
                    Ok(v) => (Some(v), None, None),
                    Err(err) => (None, None, Some(err)),
                }
            }
        };
        match &value {
            Some(v) => {
                self.scope.set(&name, v.clone());
                let asked = eq.and_then(|e| self.asked_dimensionless(tokens.get(e.saturating_add(1)..).unwrap_or_default(), v, len));
                let hint = asked.or_else(|| self.parse_expr(body, body_end_pos).ok().and_then(|e| self.hint(&e)));
                self.set_hint(&name, hint);
            }
            None => {
                self.scope.remove(&name);
            }
        }
        let mut result = RegionResult { kind, name: Some(name), value, display, error, steps: None, numeric: false };
        if let Some((statement, lines)) = lines {
            self.lay_out(&mut result, statement, lines);
        }
        result
    }

    /// Evaluates `expr` (ending at character `expr_end`) and formats `<left> = <value>` with
    /// the unit requested in `rhs`. Returns the value (even if only the display failed), the
    /// display text and the error.
    fn show(&self, left_text: &str, expr: &[Token], expr_end: usize, rhs: &[Token], len: usize) -> (Option<Value>, String, Option<CalcError>) {
        let parsed = self.parse_expr(expr, expr_end);
        let hint = parsed.as_ref().ok().and_then(|e| self.hint(e));
        let explicit_unit = if rhs.is_empty() {
            parsed.as_ref().ok().and_then(|e| match e {
                Expr::Call(f, args) if f.is_rounding() => {
                    args.get(2).cloned().or_else(|| args.first().and_then(|x| self.scope.direct_unit_expr(x)).cloned())
                }
                _ => None,
            })
        } else {
            None
        };
        let value = parsed.and_then(|e| eval(&e, &self.scope, Names::Worksheet));
        if let Some(u_expr) = explicit_unit {
            let unit_text = render(&u_expr);
            let shown = value.clone().and_then(|v| self.in_unit(&v, Some(&u_expr), &unit_text, hint.as_deref()));
            return match shown {
                Ok((number, unit)) => (value.ok(), format!("{left_text} = {}", with_unit(&number, &unit)), None),
                Err(err) => (value.ok(), format!("{left_text} = ⚠"), Some(err)),
            };
        }
        self.show_value(left_text, value, rhs, len, hint)
    }

    /// `<left> = <value>` in the unit requested in `rhs`, like [`Self::show`].
    fn show_value(
        &self,
        left_text: &str,
        value: Result<Value, CalcError>,
        rhs: &[Token],
        len: usize,
        hint: Option<String>,
    ) -> (Option<Value>, String, Option<CalcError>) {
        let value = self.stepped(value, rhs, len, hint.as_deref());
        let request = requested_unit(rhs, len);
        let unit_text = match &request {
            Ok(Some(e)) => render(e),
            _ => String::new(),
        };
        let opts = self.result_opts();
        let shown = value.clone().and_then(|v| {
            let request = request?;
            self.in_unit_in(&v, request.as_ref(), &unit_text, hint.as_deref(), &opts)
        });
        match shown {
            Ok((number, unit)) => (value.ok(), format!("{left_text} = {}", with_unit(&number, &unit)), None),
            Err(err) => (value.ok(), format!("{left_text} = {}", with_unit("⚠", &unit_text)), Some(err)),
        }
    }

    /// Like [`Self::auto_in`] in the document's format, but a plain number with a dimensionless unit `hint` (`°`, `%`) is
    /// shown in it.
    pub(crate) fn auto_hinted(&self, v: &Value, hint: Option<&str>) -> (String, String) {
        self.auto_hinted_in(v, hint, &self.opts)
    }

    /// [`Self::auto_hinted`] with the number format `opts`.
    fn auto_hinted_in(&self, v: &Value, hint: Option<&str>, opts: &Options) -> (String, String) {
        if v.dim().is_dimensionless()
            && let Some(h) = hint
            && let Some(u) = unit(h)
            && let Ok(number) = in_unit_text(v, u, h, opts)
        {
            return (number, h.to_string());
        }
        // A temperature: absolute ones in the working unit (with the °C/°F offset) or in the unit
        // they were written in; differences and kelvin values never take an offset by themselves.
        if v.dim() == TEMPERATURE_DIM {
            let working = self.scope.working.iter().find(|(d, _, _)| *d == v.dim());
            if let Some(h) = hint
                && affine(h).is_some()
            {
                let shown = match working {
                    Some((_, q, text)) => in_unit_text(v, *q, text, opts).map(|n| (n, text.clone())),
                    None => {
                        unit(h).ok_or(CalcError::UnknownUnit(h.to_string())).and_then(|q| in_unit_text(v, q, h, opts)).map(|n| (n, h.to_string()))
                    }
                };
                if let Ok(shown) = shown {
                    return shown;
                }
            }
            return self.auto_in(v, opts);
        }
        // A composed unit (`kN·m`) or an explicit rounding unit, unless a working unit was written.
        if !v.dim().is_dimensionless()
            && self.working_unit(v.dim()).is_none()
            && let Some(h) = hint
            && let Some(u) = self.unit_quantity(h)
            && let Ok(number) = in_unit_text(v, u, h, opts)
        {
            return (number, h.to_string());
        }
        self.auto_in(v, opts)
    }

    /// `v`'s numbers and unit when none is asked for, in the number format `opts`: the working
    /// unit of its dimension, else the automatic one.
    fn auto_in(&self, v: &Value, opts: &Options) -> (String, String) {
        // A °C/°F working unit shows absolute temperatures only (see `auto_hinted`).
        if let Some((_, q, text)) = self.scope.working.iter().find(|(d, _, _)| *d == v.dim())
            && affine(text).is_none()
            && let Ok(number) = in_unit_text(v, *q, text, opts)
        {
            return (number, text.clone());
        }
        auto_text(v, opts)
    }

    /// `v` as formatted numbers and unit text, in the requested unit or the automatic one.
    fn in_unit(&self, v: &Value, request: Option<&Expr>, unit_text: &str, hint: Option<&str>) -> Result<(String, String), CalcError> {
        self.in_unit_in(v, request, unit_text, hint, &self.opts)
    }

    /// [`Self::in_unit`] with the number format `opts`.
    fn in_unit_in(
        &self,
        v: &Value,
        request: Option<&Expr>,
        unit_text: &str,
        hint: Option<&str>,
        opts: &Options,
    ) -> Result<(String, String), CalcError> {
        let Some(request) = request else {
            return Ok(self.auto_hinted_in(v, hint, opts));
        };
        let u = eval_scalar(request, &self.scope, Names::UnitsOnly)?;
        // A temperature difference asked for in °C or °F is a difference: 60 K is 60 °C.
        let absolute = hint != Some(DIFFERENCE);
        let number = in_unit_text_as(v, u, unit_text, opts, absolute)?;
        Ok((number, unit_text.to_string()))
    }

    /// A step needs at least its own decimal places, including when more places are requested.
    /// Trailing zeros follow the number format.
    fn result_opts(&self) -> Options {
        match self.opts.step {
            Some(step) => Options {
                count: Count::Decimals,
                digits: if self.opts.count == Count::Decimals { self.opts.digits.max(step.places()) } else { step.places() },
                step: None,
                ..self.opts
            },
            None => self.opts,
        }
    }

    /// `value` rounded to the format's step ([`Options::step`]) in the unit it will be shown
    /// in: the one asked for after `=` (`rhs`), else the automatic one (with its dimensionless
    /// `hint`). Unchanged without a step, for a vector, a temperature in °C/°F (its offset
    /// makes a step ambiguous) or a unit of another kind (which then fails as usual).
    fn stepped(&self, value: Result<Value, CalcError>, rhs: &[Token], len: usize, hint: Option<&str>) -> Result<Value, CalcError> {
        let Some(step) = self.opts.step else { return value };
        let Ok(Value::Scalar(q)) = &value else { return value };
        let unit = match requested_unit(rhs, len) {
            Ok(Some(e)) => {
                let text = render(&e);
                eval_scalar(&e, &self.scope, Names::UnitsOnly).ok().map(|u| (u, text))
            }
            _ => {
                let (_, text) = self.auto_hinted(&Value::Scalar(*q), hint);
                if text.is_empty() { Some((Quantity::number(1.0), text)) } else { self.unit_quantity(&text).map(|u| (u, text)) }
            }
        };
        let Some((u, text)) = unit else { return value };
        if affine(&text).is_some() || u.dim != q.dim || u.value == 0.0 {
            return value;
        }
        let rounded = step.apply(q.value / u.value) * u.value;
        Ok(Value::Scalar(Quantity { value: finite(rounded)?, ..*q }))
    }

    /// Classifies text that could not be tokenised (or is too long) from its raw characters and
    /// reports `err` for calc statements; other text is left alone.
    fn raw_failure(&mut self, text: &str, err: CalcError) -> RegionResult {
        let define = text.find(":=").map(|b| (b, 2)).or_else(|| text.find('≔').map(|b| (b, '≔'.len_utf8())));
        // The statement's first `=`: not one inside brackets (the lower limit of `∑_(k=0)`),
        // which would cut the statement in two.
        let equals = |nested: bool| {
            let (mut prev, mut depth) = (None, 0usize);
            for (b, c) in text.char_indices() {
                match c {
                    '(' | '[' | '〖' => depth = depth.saturating_add(1),
                    ')' | ']' | '〗' => depth = depth.saturating_sub(1),
                    '=' if prev != Some(':') && define.is_none_or(|(d, _)| b > d) && (nested || depth == 0) => return Some(b),
                    _ => {}
                }
                prev = Some(c);
            }
            None
        };
        // Brackets that don't balance: the last `=` of a statement ending with one, else the first.
        let last = || text.rfind('=').filter(|&b| text.trim_end().ends_with('=') && !text.get(..b).is_some_and(|t| t.ends_with(':')));
        let first_eq = equals(false).or_else(|| last().or_else(|| equals(true)));
        let left = |b: usize| text.get(..b).unwrap_or_default().trim().to_string();
        let warn = |b: usize| Some(format!("{} = ⚠", left(b)));
        match define {
            Some((d, _)) => {
                let name = left(d);
                let valid =
                    name.chars().next().is_some_and(char::is_alphabetic) && name.chars().all(|c| c.is_alphabetic() || c.is_ascii_digit() || c == '_');
                if valid {
                    self.scope.remove(&name);
                }
                let kind = if first_eq.is_some() { RegionKind::DefineAndShow } else { RegionKind::Definition };
                RegionResult {
                    kind,
                    name: valid.then_some(name),
                    value: None,
                    display: first_eq.and_then(warn),
                    error: Some(err),
                    steps: None,
                    numeric: false,
                }
            }
            None => match first_eq {
                Some(b) if text.trim_end().ends_with('=') => RegionResult {
                    kind: RegionKind::Evaluation,
                    name: None,
                    value: None,
                    display: warn(b),
                    error: Some(err),
                    steps: None,
                    numeric: false,
                },
                _ => RegionResult::not_calc(),
            },
        }
    }
}

/// The index of the token a statement's formula starts at: after `:=`, after the name's `=`
/// (`own` is 2: `M = q·L²/8 =`), else at the start ([`Worksheet::without_working`]).
fn own_formula(defines: &[usize], first: usize, own: usize) -> usize {
    match (defines, own) {
        ([d], _) => d.saturating_add(1),
        (_, 2) => first.saturating_add(1),
        _ => 0,
    }
}

/// The variables the sums, products, integrals and limits of `exprs` run over. A working never
/// writes a value for them: `∑_i▒i²` after `i = 1..5` is not `∑_i▒([1; 2; 3; 4; 5])²`.
fn bound_in(exprs: &[&Expr]) -> Vec<String> {
    let mut out = Vec::new();
    for e in exprs {
        bound_names(e, &mut out, 0);
    }
    out
}

fn bound_names(expr: &Expr, out: &mut Vec<String>, depth: usize) {
    if depth > crate::MAX_DEPTH {
        return;
    }
    match expr {
        Expr::Num(_) | Expr::Name(_) | Expr::Unit(_) => {}
        Expr::Neg(e) => bound_names(e, out, depth + 1),
        Expr::Bin(_, a, b) | Expr::Index(a, b) | Expr::Range(a, b) => {
            bound_names(a, out, depth + 1);
            bound_names(b, out, depth + 1);
        }
        Expr::Call(_, args) | Expr::Apply(_, args) | Expr::Vector(args) => args.iter().for_each(|a| bound_names(a, out, depth + 1)),
        Expr::Nary(n) => {
            if let Some(var) = n.var.as_ref().filter(|v| !out.contains(v)) {
                out.push(var.clone());
            }
            for e in [&n.from, &n.to].into_iter().flatten() {
                bound_names(e, out, depth + 1);
            }
            bound_names(&n.body, out, depth + 1);
        }
    }
}
