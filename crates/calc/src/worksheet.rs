//! Statements and worksheet evaluation.

use crate::eval::{DIFFERENCE, DomainConstraint, Function, Names, Scope, Temp, Value, eval, eval_scalar};
use crate::format::{format_number, is_quantity, render, render_nodes};
use crate::lexer::{Tok, Token, lex, scripted_at, scripted_names};
use crate::parser::{BinOp, Expr, Func, parse, parse_scope};
use crate::quantity::{Dim, Quantity, finite};
use crate::solve::{AbsPlan, QuadraticPlan, SymbolicKind, free_names, isolate, isolate_steps, numeric, solve_symbolic};
use crate::system::{MAX_OPENED, open};
use crate::units::{TEMPERATURE_DIM, affine, auto_unit, constant, dim_name, unit};
use crate::{CalcError, MAX_INPUT_CHARS};

mod result_unit;
mod values;

/// Evaluation and number-format options (`docs/calc.md`, Number format).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Options {
    /// Digits shown in results (default 3, at most 15): decimal places or significant digits, as
    /// [`Options::count`] says.
    pub digits: u8,
    /// What [`Options::digits`] counts.
    pub count: Count,
    /// Keep trailing zeros (`2.500`).
    pub zeros: bool,
    /// Decimal comma: `1,5` is one and a half (input and output) and `;` separates function
    /// arguments.
    pub decimal_comma: bool,
    /// Work out the solution steps of formulas and solved equations ([`RegionResult::steps`]).
    pub steps: bool,
    /// How a result and its steps are laid out: after `⇒` on the statement's line, or on lines
    /// of their own under it.
    pub layout: Layout,
    /// How independent measurement uncertainties combine.
    pub uncertainty: crate::UncertaintyMode,
    /// Results rounded to a step (`0.05`, up or down) in the unit they are shown in; the value
    /// defined is the rounded one.
    pub step: Option<Step>,
}

/// A rounding step, an exact decimal: `digits`·10^`exp` (0.05 is 5·10⁻²), and which way to round.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Step {
    digits: u32,
    exp: i8,
    /// Which way a result goes to the step.
    pub mode: StepMode,
}

/// Which way [`Step`] rounds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum StepMode {
    /// To the nearest multiple, halves away from zero.
    #[default]
    Nearest,
    /// Up (towards +∞): per eccesso.
    Up,
    /// Down (towards −∞): per difetto.
    Down,
}

impl StepMode {
    /// The mode called `name`: `nearest`, `up` or `down`.
    pub fn from_name(name: &str) -> Option<StepMode> {
        match name {
            "nearest" => Some(StepMode::Nearest),
            "up" => Some(StepMode::Up),
            "down" => Some(StepMode::Down),
            _ => None,
        }
    }

    /// The mode's name.
    pub fn name(self) -> &'static str {
        match self {
            StepMode::Nearest => "nearest",
            StepMode::Up => "up",
            StepMode::Down => "down",
        }
    }
}

impl Step {
    /// A step from its decimal text (`"0.05"`, `"5"`, `"2.5e-3"`): positive, at most 6
    /// significant digits, between 10⁻⁹ and 10⁹. `None` otherwise.
    pub fn parse(text: &str, mode: StepMode) -> Option<Step> {
        let text = text.trim();
        let (mantissa, e) = match text.split_once(['e', 'E']) {
            Some((m, e)) => (m, e.parse::<i32>().ok()?),
            None => (text, 0),
        };
        let (int, frac) = mantissa.split_once('.').unwrap_or((mantissa, ""));
        if int.is_empty() && frac.is_empty() || !int.chars().chain(frac.chars()).all(|c| c.is_ascii_digit()) {
            return None;
        }
        let all = format!("{int}{frac}");
        let trimmed = all.trim_start_matches('0');
        let zeros = trimmed.len() - trimmed.trim_end_matches('0').len();
        let significant = trimmed.trim_end_matches('0');
        if significant.is_empty() || significant.len() > 6 {
            return None;
        }
        let digits: u32 = significant.parse().ok()?;
        let exp = e.checked_sub(i32::try_from(frac.len()).ok()?)?.checked_add(i32::try_from(zeros).ok()?)?;
        let exp = i8::try_from(exp).ok().filter(|e| (-9..=9).contains(e))?;
        Some(Step { digits, exp, mode })
    }

    /// The step as text: `0.05`, `5`, `2000`.
    pub fn text(self) -> String {
        if self.exp >= 0 {
            format!("{}{}", self.digits, "0".repeat(usize::from(self.exp.unsigned_abs())))
        } else {
            let places = usize::from(self.exp.unsigned_abs());
            let d = self.digits.to_string();
            let d = if d.len() <= places { format!("{}{d}", "0".repeat(places - d.len() + 1)) } else { d };
            let (int, frac) = d.split_at(d.len() - places);
            format!("{int}.{frac}")
        }
    }

    /// Decimal places of the step (`0.05` → 2, `5` → 0).
    pub(crate) fn places(self) -> u8 {
        if self.exp >= 0 { 0 } else { self.exp.unsigned_abs() }
    }

    /// `x` rounded to a multiple of the step, as the mode says. The quotient is snapped to a
    /// rounding boundary when the difference is within floating-point error.
    pub(crate) fn apply(self, x: f64) -> f64 {
        if !x.is_finite() {
            return x;
        }
        let ten = 10f64.powi(i32::from(self.exp.unsigned_abs()));
        let size = f64::from(self.digits);
        // x / (digits·10^exp), dividing or multiplying by an exact power of ten.
        let mut q = if self.exp >= 0 { x / ten / size } else { x * ten / size };
        let boundary = if self.mode == StepMode::Nearest { (q * 2.0).round() / 2.0 } else { q.round() };
        let tolerance = (4.0 * f64::EPSILON * q.abs().max(1.0)).min(0.125);
        if (q - boundary).abs() <= tolerance {
            q = boundary;
        }
        let k = match self.mode {
            StepMode::Nearest => q.round(),
            StepMode::Up => q.ceil(),
            StepMode::Down => q.floor(),
        };
        let kd = k * size;
        let out = if self.exp >= 0 { kd * ten } else { kd / ten };
        if out == 0.0 { 0.0 } else { out }
    }
}

/// How a statement's result and solution steps are laid out (`docs/calc.md`, Layout).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Layout {
    /// On the statement's line: `F = m·a ⇒ a = F/m = (1 kN)/(400 kg) = 2.5 m/s²`,
    /// `M = q·L²/8 = (12 kN/m)·(4.5 m)²/8 = 30.375 kN·m`.
    #[default]
    Inline,
    /// One line each under the statement, aligned at `=` ([`RegionResult::steps`]): `F = m·a`,
    /// then `a = F/m`, `a = (1 kN)/(400 kg)`, `a = 2.5 m/s²`.
    Lines,
}

impl Layout {
    /// The layout named `inline` or `lines`.
    pub fn from_name(name: &str) -> Option<Layout> {
        match name {
            "inline" => Some(Layout::Inline),
            "lines" => Some(Layout::Lines),
            _ => None,
        }
    }

    /// The layout's name: `inline` or `lines`.
    pub fn name(self) -> &'static str {
        match self {
            Layout::Inline => "inline",
            Layout::Lines => "lines",
        }
    }
}

/// What [`Options::digits`] counts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Count {
    /// Decimal places for |x| ≥ 1, significant digits below 1.
    #[default]
    Auto,
    /// Decimal places.
    Decimals,
    /// Significant digits.
    Significant,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            digits: 3,
            count: Count::Auto,
            zeros: false,
            decimal_comma: false,
            steps: false,
            layout: Layout::Inline,
            uncertainty: crate::UncertaintyMode::Max,
            step: None,
        }
    }
}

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

    /// The units in `part` of a row (see [`Self::units_by_part`]).
    fn units_of_part(&self, part: &[Token], after_eq: bool, len: usize) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        let bare_unit_allowed = after_eq && units_only(part);
        // Parsed as an expression: units after numbers, and display units after `=`.
        let Ok(expr) = self.parse_expr(part, len) else {
            // Not an expression (a stale `[…]` or `⚠`): names that are units after `=`.
            if bare_unit_allowed {
                for t in part {
                    if let Tok::Ident(n) = &t.tok
                        && self.scope.get(n).is_none()
                        && constant(n).is_none()
                        && unit(n).is_some()
                        && !out.contains(n)
                    {
                        out.push(n.clone());
                    }
                }
            }
            return out;
        };
        let mut stack = vec![&expr];
        while let Some(e) = stack.pop() {
            match e {
                Expr::Unit(n) => {
                    if !out.contains(n) {
                        out.push(n.clone());
                    }
                }
                Expr::Name(n) if bare_unit_allowed && self.scope.get(n).is_none() && constant(n).is_none() && unit(n).is_some() => {
                    if !out.contains(n) {
                        out.push(n.clone());
                    }
                }
                Expr::Name(_) | Expr::Num(_) => {}
                Expr::Neg(a) => stack.push(a),
                Expr::Bin(_, a, b) | Expr::Index(a, b) | Expr::Range(a, b) => {
                    stack.push(b);
                    stack.push(a);
                }
                Expr::Call(f, args) if f.is_rounding() => {
                    stack.extend(args.iter().take(2));
                    if let Some(u_expr) = args.get(2) {
                        Self::collect_unit_names(u_expr, &mut out);
                    }
                }
                Expr::Call(_, args) | Expr::Apply(_, args) | Expr::Vector(args) => stack.extend(args.iter()),
                Expr::Nary(n) => {
                    stack.extend([&n.from, &n.to].into_iter().flatten().map(|b| &**b));
                    stack.push(&n.body);
                }
            }
        }
        out
    }

    fn collect_unit_names(e: &Expr, out: &mut Vec<String>) {
        let mut stack = vec![e];
        while let Some(node) = stack.pop() {
            match node {
                Expr::Unit(n) | Expr::Name(n) if unit(n).is_some() => {
                    if !out.contains(n) {
                        out.push(n.clone());
                    }
                }
                Expr::Bin(_, a, b) => {
                    stack.push(a);
                    stack.push(b);
                }
                Expr::Neg(a) => stack.push(a),
                _ => {}
            }
        }
    }

    /// The value of parameter `name` as results show it, number and unit apart:
    /// `("30.375", "kN·m")`.
    pub fn shown_parts(&self, name: &str) -> Option<(String, String)> {
        let v = self.scope.get(name)?;
        let hint = self.scope.hints.iter().find(|(n, _)| n == name).map(|(_, h)| h.as_str());
        Some(self.auto_hinted(v, hint))
    }

    /// The value of parameter `name` as results show it, with its unit: `30.375 kN·m`, `30°`.
    pub fn shown(&self, name: &str) -> Option<String> {
        let v = self.scope.get(name)?;
        let hint = self.scope.hints.iter().find(|(n, _)| n == name).map(|(_, h)| h.as_str());
        let (number, unit) = self.auto_hinted(v, hint);
        Some(with_unit(&number, &unit))
    }

    /// Sets (or, with `None`, clears) the dimensionless unit parameter `name` is shown in.
    pub(crate) fn set_hint(&mut self, name: &str, hint: Option<String>) {
        self.scope.hints.retain(|(n, _)| n != name);
        if let Some(h) = hint {
            self.scope.hints.push((name.to_string(), h));
        }
    }

    /// The unit to show a value of `e` in: a dimensionless one it carries (`%`, `°`), else the
    /// unit composed from its factors when that reads better than a derived one (`kN·m` for
    /// `F·a` with `F` in kN and `a` in m, not `kJ`).
    pub(crate) fn hint(&self, e: &Expr) -> Option<String> {
        self.scope
            .dimensionless_hint(e)
            .or_else(|| self.composed_unit(e))
            .or_else(|| match self.scope.temp_kind(e, 0)? {
                Temp::Absolute(u) => Some(u),
                Temp::Difference => Some(DIFFERENCE.to_string()),
            })
            .or_else(|| match e {
                Expr::Call(f, args) if f.is_rounding() => args.get(2).map(render),
                _ => None,
            })
    }

    /// The unit `e` is written in, composed from its factors' units with their powers: `kN·m`
    /// for `q·L²/8` with `q` in kN/m and `L` in m. Only a force times a length to a power; None
    /// otherwise, or when it can't be told.
    fn composed_unit(&self, e: &Expr) -> Option<String> {
        let powers = self.unit_powers(e, false, 0)?;
        // A force and a length to a power, as structures are worked: `kN·m` (a moment, not
        // `kJ`), `kN/m`, `kN/m²`, `kN/m³` (loads, weights). Other compounds take the derived
        // unit (`N`, not `kg·m/s²`; `m/s²`, not `N/kg`).
        let force = Dim::new([1, 1, -2, 0, 0, 0, 0]);
        let length = Dim::new([1, 0, 0, 0, 0, 0, 0]);
        let kind = |u: &str| unit(u).map(|q| q.dim);
        let (f, l, p) = match powers.as_slice() {
            [(f, 1), (l, p)] | [(l, p), (f, 1)] if kind(f) == Some(force) && kind(l) == Some(length) && *p != 0 => (f, l, *p),
            _ => return None,
        };
        // The force first, as moments and loads are written.
        let text = if p > 0 {
            format!("{f}·{}", crate::units::power_text(l, i64::from(p)))
        } else {
            format!("{f}/{}", crate::units::power_text(l, i64::from(-p)))
        };
        // It must read back as a unit of the value's kind.
        self.unit_quantity(&text).map(|_| text)
    }

    /// The units `e` is written in, with their powers, in order of appearance; None when that
    /// can't be told (a function of a quantity, sums of different units). With `units`, names
    /// are units (`e` is a unit's text read back: `kN/m`).
    fn unit_powers(&self, e: &Expr, units: bool, depth: usize) -> Option<Vec<(String, i32)>> {
        use crate::parser::BinOp;
        if depth > 32 {
            return None;
        }
        let merge = |mut a: Vec<(String, i32)>, b: Vec<(String, i32)>, sign: i32| {
            for (u, p) in b {
                match a.iter_mut().find(|(v, _)| *v == u) {
                    Some((_, q)) => *q = q.saturating_add(sign.saturating_mul(p)),
                    None => a.push((u, sign.saturating_mul(p))),
                }
            }
            a.retain(|(_, p)| *p != 0);
            a
        };
        let same = |a: &[(String, i32)], b: &[(String, i32)]| a.len() == b.len() && a.iter().all(|x| b.contains(x));
        match e {
            Expr::Num(_) => Some(Vec::new()),
            Expr::Unit(n) => Some(vec![(n.clone(), 1)]),
            Expr::Name(n) if units => unit(n).map(|_| vec![(n.clone(), 1)]),
            Expr::Name(n) if self.scope.get(n).is_some() => {
                let (_, shown) = self.shown_parts(n)?;
                if shown.is_empty() || unit(&shown).is_some_and(|q| q.dim.is_dimensionless()) {
                    return Some(Vec::new());
                }
                let tokens = lex(&shown, self.opts.decimal_comma).ok()?;
                self.unit_powers(&parse(&tokens, shown.chars().count()).ok()?, true, depth + 1)
            }
            Expr::Name(n) if constant(n).is_some_and(|q| q.dim.is_dimensionless()) => Some(Vec::new()),
            Expr::Neg(a) => self.unit_powers(a, units, depth + 1),
            Expr::Bin(BinOp::Mul, a, b) => Some(merge(self.unit_powers(a, units, depth + 1)?, self.unit_powers(b, units, depth + 1)?, 1)),
            Expr::Bin(BinOp::Div, a, b) => Some(merge(self.unit_powers(a, units, depth + 1)?, self.unit_powers(b, units, depth + 1)?, -1)),
            Expr::Bin(BinOp::Pow, a, n) => {
                if self.transpose_base(e).is_some() {
                    return self.unit_powers(a, units, depth + 1);
                }
                let k = match &**n {
                    Expr::Num(v) if v.fract() == 0.0 && v.abs() <= 12.0 => *v as i32,
                    Expr::Neg(inner) => match **inner {
                        Expr::Num(v) if v.fract() == 0.0 && v.abs() <= 12.0 => -(v as i32),
                        _ => return None,
                    },
                    _ => return None,
                };
                // Powers past a dimension's (i8) can't be shown: no hint, and evaluating reports it.
                let powers: Option<Vec<(String, i32)>> = self
                    .unit_powers(a, units, depth + 1)?
                    .into_iter()
                    .map(|(u, p)| p.checked_mul(k).filter(|p| p.abs() <= 127).map(|p| (u, p)))
                    .collect();
                Some(powers?.into_iter().filter(|(_, p)| *p != 0).collect())
            }
            Expr::Bin(BinOp::Add | BinOp::Sub, a, b) => {
                let (x, y) = (self.unit_powers(a, units, depth + 1)?, self.unit_powers(b, units, depth + 1)?);
                same(&x, &y).then_some(x)
            }
            Expr::Call(Func::Sqrt, args) => match args.as_slice() {
                [a] => {
                    let x = self.unit_powers(a, units, depth + 1)?;
                    x.iter().all(|(_, p)| p % 2 == 0).then(|| x.into_iter().map(|(u, p)| (u, p / 2)).collect())
                }
                _ => None,
            },
            Expr::Call(Func::Cbrt, args) => match args.as_slice() {
                [a] => {
                    let x = self.unit_powers(a, units, depth + 1)?;
                    x.iter().all(|(_, p)| p % 3 == 0).then(|| x.into_iter().map(|(u, p)| (u, p / 3)).collect())
                }
                _ => None,
            },
            Expr::Call(f, args) if f.is_rounding() => match args.get(2) {
                Some(u_expr) => self.unit_powers(u_expr, true, depth + 1),
                None => self.unit_powers(args.first()?, units, depth + 1),
            },
            Expr::Call(Func::Abs | Func::Min | Func::Max | Func::Median | Func::Stdev | Func::Stdevp, args) => {
                self.unit_powers(args.first()?, units, depth + 1)
            }
            _ => None,
        }
    }

    /// Defines `name` as `value` directly (no statement), for callers that set up a worksheet of
    /// their own, such as a CAD drawing reading lengths in its unit.
    pub fn define(&mut self, name: &str, value: Value) {
        self.scope.set(name, value);
    }

    /// The working unit for `dim`: the last unit written for it.
    pub fn working_unit(&self, dim: Dim) -> Option<&str> {
        self.scope.working.iter().find(|(d, _, _)| *d == dim).map(|(_, _, t)| t.as_str())
    }

    /// Remembers the unit written in `tokens` (`4.5 m`, `= kN·m`), if any, as the working unit
    /// of its dimension. Plain numbers and angles don't count.
    fn remember_unit(&mut self, tokens: &[Token], len: usize) {
        self.remember_unit_of(tokens, len, None);
    }

    /// [`Self::remember_unit`] for the unit after a result's `=`, the result being the value of
    /// `shown`. The kelvin there says nothing unless the value is an absolute temperature
    /// (`T = K`): a difference or a kelvin value shows in K by itself, so the `60 K` we wrote
    /// after `T_2 - T_1 =`, read back, is no request to work the temperatures in kelvin.
    fn remember_result_unit(&mut self, tokens: &[Token], len: usize, shown: Option<&Expr>) {
        let absolute = shown.is_some_and(|e| matches!(self.scope.temp_kind(e, 0), Some(Temp::Absolute(_))));
        self.remember_unit_of(tokens, len, Some(absolute));
    }

    /// The side of `lhs = rhs =` whose value is shown: the formula's (`ΔT = T_2 - T_1 =`), not
    /// the name it defines.
    fn shown_side<'e>(&self, lhs: Option<&'e Expr>, rhs: Option<&'e Expr>) -> Option<&'e Expr> {
        match (lhs, rhs) {
            (Some(l), Some(Expr::Name(n))) if self.scope.get(n).is_none() => Some(l),
            (_, r) => r,
        }
    }

    /// `result`: the unit follows a result's `=`, of an absolute temperature or not.
    fn remember_unit_of(&mut self, tokens: &[Token], len: usize, result: Option<bool>) {
        let Ok(Some(expr)) = requested_unit(tokens, len) else { return };
        // Only a unit as written (`kN·m`, `m/s²`, `1/s`): in a product of quantities
        // (`3 m·5 m`) what follows the first number is not a unit.
        if !written_unit(&expr, 0) {
            return;
        }
        let Ok(q) = eval_scalar(&expr, &self.scope, Names::UnitsOnly) else { return };
        if q.dim.is_dimensionless() || q.value == 0.0 || !q.value.is_finite() {
            return;
        }
        if result == Some(false) && q.dim == TEMPERATURE_DIM && q.value == 1.0 {
            return;
        }
        self.remember(q, render(&expr));
    }

    pub(crate) fn remember(&mut self, q: Quantity, text: String) {
        self.scope.working.retain(|(d, _, _)| *d != q.dim);
        self.scope.working.push((q.dim, q, text));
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

    /// A statement with our own working written after it on its line (Show Steps, inline), with
    /// that working left out: `M = q·L²/8 = (12 kN/m)·(4.5 m)²/8 = 30.375 kN·m` is
    /// `M = q·L²/8 = 30.375 kN·m`, `5 m·30 cm = 5 m·0.3 m = 1.5 m²` is `5 m·30 cm = 1.5 m²`.
    /// The statement is `name = formula =` (or `name := formula =`), else `expression =`; the
    /// working is what comes between it and the result: values and units only, no parameter.
    /// `None` when there is no such working.
    fn without_working(&self, text: &str, tokens: &[Token]) -> Option<String> {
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
    fn lay_out(&self, result: &mut RegionResult, statement: &str, lines: Vec<Line>) {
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
    fn result_text(&self, v: &Value, unit: &[Token], len: usize, hint: Option<&str>) -> Option<String> {
        let request = requested_unit(unit, len).ok()?;
        let unit_text = request.as_ref().map(render).unwrap_or_default();
        let (number, shown) = self.in_unit(v, request.as_ref(), &unit_text, hint).ok()?;
        Some(with_unit(&number, &shown))
    }

    /// `f` with the parameters' values substituted (in parentheses when they carry a unit, a
    /// sign or a power of ten) and quantities of one kind in one unit; `None` when that changes
    /// nothing (no parameter, one unit per kind) or `f` is a parameter alone. `skip`: the unknown.
    fn substituted(&self, f: &Expr, skip: Option<&str>) -> Option<String> {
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
    fn working(&self, f: &Expr, skip: Option<&str>, value: &Value) -> Vec<String> {
        let mut budget = MAX_OPENED;
        // A call too big to open (`f(f(f(…)))` of a long body) is worked as written.
        let opened = open(f, &self.scope, 0, &mut budget).unwrap_or_else(|_| f.clone());
        if &opened != f
            && !call_in_sum(f)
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
    fn substitute(&self, name: &str, skip: Option<&str>) -> Option<String> {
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

    /// An equation `lhs = rhs`, with `parts` the token ranges between its `=` signs.
    #[allow(clippy::too_many_arguments)]
    fn solve(
        &mut self,
        text: &str,
        tokens: &[Token],
        parts: &[std::ops::Range<usize>],
        shows: bool,
        tail: Option<&str>,
        len: usize,
        extra: &[DomainConstraint],
        full_label: Option<&str>,
    ) -> RegionResult {
        let range = |i: usize| parts.get(i).cloned().unwrap_or_default();
        let part = |i: usize| tokens.get(range(i)).unwrap_or_default();
        let end_pos = |i: usize| tokens.get(range(i).end).map_or(len, |t| t.pos);
        let (p0, p1) = (part(0), part(1));
        if p0.is_empty() || p1.is_empty() {
            return RegionResult::not_calc();
        }
        for side in [p0, p1] {
            if starts_with_number(side) && units_only(side) {
                self.remember_unit(side, len);
            }
        }
        let (lhs, rhs) = (self.parse_expr(p0, end_pos(0)), self.parse_expr(p1, end_pos(1)));
        if shows {
            self.remember_result_unit(part(2), len, self.shown_side(lhs.as_ref().ok(), rhs.as_ref().ok()));
        }
        let (Ok(lhs), Ok(rhs)) = (lhs, rhs) else {
            return RegionResult::not_calc();
        };
        // `<a> = <b>` as typed, before the `=` that asks for the result.
        let shown_left = || {
            if let Some(lbl) = full_label
                && !shows
            {
                return lbl.to_string();
            }
            let byte = tokens.get(range(1).end).map_or(text.len(), |t| t.byte);
            text.get(..byte).unwrap_or(text).trim().to_string()
        };
        let unknowns = self.unknowns(&lhs, &rhs);
        // An identity written out (`(x + a)^n = ∑_(k=0)^n▒(n¦k)·x^k·a^(n-k)`) holds whatever its
        // names are worth: nothing to solve, nothing to report.
        if !unknowns.is_empty() && !shows && crate::series::identity(&lhs, &rhs) {
            return RegionResult { kind: RegionKind::Check, ..RegionResult::not_calc() };
        }
        match unknowns.as_slice() {
            [] => {
                let a = eval(&lhs, &self.scope, Names::Worksheet);
                let b = eval(&rhs, &self.scope, Names::Worksheet);
                let check = match (&a, &b) {
                    (Ok(a), Ok(b)) => agree(a, b, &self.opts),
                    (Err(e), _) | (_, Err(e)) => Err(e.clone()),
                };
                let (value, display, shown_err) = if shows {
                    let (v, d, e) = self.show_value(&shown_left(), b, part(2), len, self.hint(&rhs));
                    (v, Some(d), e)
                } else {
                    (b.ok(), None, None)
                };
                RegionResult { kind: RegionKind::Check, name: None, value, display, error: check.err().or(shown_err), steps: None, numeric: false }
            }
            [x] => {
                // An equation of one unknown that completes a system waiting for it is solved
                // with it (`x + y = 10`, then `2·x = 4`).
                if !self.pending.is_empty()
                    && let Some(result) = self.system(&lhs, &rhs, vec![x.clone()], extra, (full_label.unwrap_or_else(|| text.trim()), tail), true)
                {
                    return result;
                }
                // `h·r = A`: the unknown alone on the right of a formula is solved like `A = h·r`,
                // the formula turned round first (`A = h·r`), as an isolation step.
                let flipped = matches!(&rhs, Expr::Name(n) if n == x) && !matches!(&lhs, Expr::Name(n) if n == x) && self.reads_parameter(&lhs, x);
                // Alone only when the other side doesn't read it too: `cos(x) = x` is an equation
                // to solve and show, not a definition of `x`.
                let alone = (matches!(&lhs, Expr::Name(n) if n == x) && !reads(&rhs, x))
                    || (matches!(&rhs, Expr::Name(n) if n == x) && !flipped && !reads(&lhs, x));
                let (value, solution) = match self.solve_for(&lhs, &rhs, x, extra) {
                    (value, Solution::Direct(f)) if flipped => (value, Solution::Isolated(f.clone(), vec![(Expr::Name(x.clone()), f)])),
                    other => other,
                };
                let kind = if alone { RegionKind::Definition } else { RegionKind::Solved };
                // The unknown's unit, when it is a plain number: from the side it equals, or from
                // its isolated form.
                let other = match (&lhs, &rhs) {
                    (Expr::Name(n), other) | (other, Expr::Name(n)) if n == x => Some(other.clone()),
                    _ => solution.form().cloned().or_else(|| isolate(&lhs, &rhs, x)),
                };
                // The unit of a stale `⇒ x = 2.5 m/s²` is kept (the last `=` of its working).
                let tail_tokens = tail.and_then(|t| lex(t, self.opts.decimal_comma).ok()).unwrap_or_default();
                let stale = match tail_tokens.as_slice() {
                    [Token { tok: Tok::Ident(n), .. }, Token { tok: Tok::Equals, .. }, ..] if n == x && !alone => {
                        let last = tail_tokens.iter().rposition(|t| t.tok == Tok::Equals).unwrap_or(1);
                        tail_tokens.get(last + 1..).unwrap_or_default()
                    }
                    _ => &[],
                };
                let asked = if shows { part(2) } else { stale };
                let (value, x_hint) = self.solved_value(value, other.as_ref(), asked, len);
                let mut result = self.assign(kind, x, value.clone(), x_hint.clone());
                // With steps: the solution after the statement, laid out as the layout says.
                if self.opts.steps
                    && !(shows && !alone)
                    && let Ok(v) = &value
                    && let Some(lines) = self.solution_lines(x, &solution, (&lhs, &rhs), v, asked, len, x_hint.as_deref())
                {
                    result.numeric = matches!(solution, Solution::Numeric);
                    if shows {
                        result.kind = RegionKind::DefineAndShow;
                    }
                    self.lay_out(&mut result, &shown_left(), lines);
                    return result;
                }
                if shows {
                    let left = shown_left();
                    let (_, d, e) = self.show_value(&left, value, part(2), len, x_hint);
                    result.kind = if alone { RegionKind::DefineAndShow } else { RegionKind::Solved };
                    result.display = Some(d);
                    result.error = result.error.or(e);
                } else if !alone {
                    let prefix = full_label.unwrap_or_else(|| text.trim());
                    let (_, d, e) = self.show_value(&format!("{prefix} ⇒ {x}"), value, stale, len, x_hint);
                    result.display = Some(d);
                    result.error = result.error.or(e);
                }
                result
            }
            _ => self
                .system(&lhs, &rhs, unknowns.clone(), extra, (full_label.unwrap_or_else(|| text.trim()), tail), false)
                .unwrap_or_else(RegionResult::not_calc),
        }
    }

    /// An equation of a system (`docs/calc.md`, Systems): with several unknowns
    /// (`x + y = 10 m`) it waits until the equations that follow make as many as its system's
    /// unknowns, then they are solved together and every unknown is defined, shown after the
    /// equation that completes it (`x − y = 2 m ⇒ x = 6 m; y = 4 m`). One with no datum (`x = y`)
    /// is left as written unless its system has an equation with one, but it waits all the same
    /// for one to join. `single`: an equation of one unknown, which joins only a system it
    /// completes or overdetermines (`None` otherwise: it is solved alone). `shown`: the statement
    /// as written and the stale result after its `⇒`.
    fn system(
        &mut self,
        lhs: &Expr,
        rhs: &Expr,
        unknowns: Vec<String>,
        extra: &[DomainConstraint],
        shown: (&str, Option<&str>),
        single: bool,
    ) -> Option<RegionResult> {
        use crate::system::{MAX_PENDING, MAX_SYSTEM, Pending, Plan, capture, check_waiting, has_data, plan};
        let (prefix, tail) = shown;
        // Each waiting equation's unknowns now: the names it neither captured nor finds defined.
        let waiting: Vec<Vec<String>> = self
            .pending
            .iter()
            .map(|p| self.unknowns(&p.equation.lhs, &p.equation.rhs).into_iter().filter(|n| !p.equation.knows(n)).collect())
            .collect();
        let planned = plan(&waiting, &unknowns);
        let members = match &planned {
            Plan::Wait { members, .. } | Plan::Solve { members, .. } | Plan::TooLarge { members } => members.clone(),
        };
        if single && (members.is_empty() || matches!(planned, Plan::Wait { .. })) {
            return None;
        }
        // A datum: a number, a unit, a parameter or a constant (`π`).
        let defined = |n: &str| self.scope.get(n).is_some() || constant(n).is_some();
        let data = has_data(lhs, &defined) || has_data(rhs, &defined);
        let system_data = data || members.iter().any(|&i| self.pending.get(i).is_some_and(|p| p.data));
        // While it waits or fails, a stale result after `⇒` is cleared.
        let cleared = tail.map(|_| prefix.to_string());
        let failed = |err: CalcError| Some(RegionResult { error: Some(err), display: cleared.clone(), ..RegionResult::not_calc() });
        // Too large, before anything is worked out (an equation of one unknown included).
        if let Plan::TooLarge { members } = &planned
            && system_data
        {
            let err = CalcError::SystemTooLarge { limit: MAX_SYSTEM };
            self.fail_members(members, &err);
            return failed(err);
        }
        let equation = match capture(lhs, rhs, &self.scope) {
            Ok(equation) => equation,
            Err(err) => return failed(err),
        };
        let entry =
            Pending { index: self.statements.saturating_sub(1), equation, constraints: extra.to_vec(), unknowns, display: cleared.clone(), data };
        // Relations of names alone, with no equation holding a datum: left as written, but kept
        // for an equation with one to join later (`x = y`, then `x + y = 10`).
        if !system_data {
            let result = RegionResult { error: Some(CalcError::Underdetermined(entry.unknowns.clone())), ..RegionResult::not_calc() };
            if !matches!(planned, Plan::TooLarge { .. }) && self.pending.len() < MAX_PENDING {
                self.pending.push(entry);
            }
            return Some(result);
        }
        match planned {
            Plan::TooLarge { .. } => failed(CalcError::SystemTooLarge { limit: MAX_SYSTEM }),
            Plan::Wait { members, unknowns } => {
                let equations: Vec<&crate::system::Equation> =
                    members.iter().filter_map(|&i| self.pending.get(i)).map(|p| &p.equation).chain([&entry.equation]).collect();
                if let Err(err) = check_waiting(&equations, &unknowns, &self.scope) {
                    self.fail_members(&members, &err);
                    return failed(err);
                }
                if !self.make_room(&members) {
                    return Some(RegionResult { error: Some(CalcError::Underdetermined(entry.unknowns)), ..RegionResult::not_calc() });
                }
                self.pending.push(entry);
                failed(CalcError::Pending { unknowns, equations: members.len() + 1 })
            }
            Plan::Solve { members, unknowns } => self.solve_system(entry, &members, &unknowns, shown),
        }
    }

    /// Solves the system of the waiting equations `members` and `entry` for `unknowns`; on
    /// success every unknown is defined and shown after the statement (`shown`: as written, and
    /// the stale result after its `⇒`). A failure is reported on every equation of the system.
    fn solve_system(
        &mut self,
        entry: crate::system::Pending,
        members: &[usize],
        unknowns: &[String],
        shown: (&str, Option<&str>),
    ) -> Option<RegionResult> {
        let (prefix, tail) = shown;
        let system: Vec<&crate::system::Pending> = members.iter().filter_map(|&i| self.pending.get(i)).chain([&entry]).collect();
        let equations: Vec<&crate::system::Equation> = system.iter().map(|p| &p.equation).collect();
        let mut constraints: Vec<DomainConstraint> = system.iter().flat_map(|p| p.constraints.iter().cloned()).collect();
        constraints.extend(unknowns.iter().flat_map(|n| self.scope.constraints_for(n).cloned()));
        let outcome = crate::system::solve(&equations, unknowns, &self.scope, &constraints);
        let failed = |err: CalcError, display: Option<String>| Some(RegionResult { error: Some(err), display, ..RegionResult::not_calc() });
        let solved = match outcome {
            Ok(solved) => solved,
            Err(err @ CalcError::Dependent(_)) => {
                // One more equation may complete it: all of them keep waiting, if there is room.
                if !self.make_room(members) {
                    return failed(CalcError::Underdetermined(entry.unknowns), entry.display);
                }
                let display = entry.display.clone();
                self.pending.push(entry);
                return failed(err, display);
            }
            Err(err) => {
                self.fail_members(members, &err);
                return failed(err, entry.display);
            }
        };
        let solved_region =
            |p: crate::system::Pending| (p.index, RegionResult { kind: RegionKind::Solved, display: p.display, ..RegionResult::not_calc() });
        let taken = self.take_members(members);
        self.revised.extend(taken.into_iter().map(solved_region));
        let lines: Vec<String> = solved.values.iter().map(|(name, q)| self.define_solved(name, *q, tail)).collect();
        let mut result = RegionResult { kind: RegionKind::Solved, numeric: solved.numeric, ..RegionResult::not_calc() };
        match self.opts.layout {
            Layout::Inline => result.display = Some(format!("{prefix} ⇒ {}", lines.join("; "))),
            Layout::Lines => {
                result.display = Some(prefix.to_string());
                result.steps = Some(lines);
            }
        }
        Some(result)
    }

    /// Room for one more equation in the waiting list (at most
    /// [`MAX_PENDING`](crate::system::MAX_PENDING)): when it is full, a relation of names alone
    /// that is not one of `members` (it is shown as written all the same) gives up its place to an
    /// equation with a datum. False when there is no room.
    fn make_room(&mut self, members: &[usize]) -> bool {
        if self.pending.len() < crate::system::MAX_PENDING {
            return true;
        }
        let relation = self.pending.iter().enumerate().position(|(i, p)| !p.data && !members.contains(&i));
        match relation {
            Some(i) => {
                self.pending.remove(i);
                true
            }
            None => false,
        }
    }

    /// Takes the waiting equations `members` out of the waiting list.
    fn take_members(&mut self, members: &[usize]) -> Vec<crate::system::Pending> {
        let mut index = 0;
        let (taken, kept): (Vec<_>, Vec<_>) = std::mem::take(&mut self.pending).into_iter().partition(|_| {
            index += 1;
            members.contains(&(index - 1))
        });
        self.pending = kept;
        taken
    }

    /// Takes the waiting equations `members` out of the waiting list, each failing with `err`.
    fn fail_members(&mut self, members: &[usize], err: &CalcError) {
        let failed = |p: crate::system::Pending| (p.index, RegionResult { error: Some(err.clone()), display: p.display, ..RegionResult::not_calc() });
        let taken = self.take_members(members);
        self.revised.extend(taken.into_iter().map(failed));
    }

    /// Defines unknown `name` of a solved system as `q` (rounded to the format's step) and
    /// returns how it is shown (`x = 6 m`): in the unit a stale `x = 600 cm` after `⇒` (`tail`)
    /// asks for, else the automatic one.
    fn define_solved(&mut self, name: &str, q: Quantity, tail: Option<&str>) -> String {
        let asked: Vec<Token> = tail
            .into_iter()
            .flat_map(|t| t.split(';'))
            .filter_map(|part| lex(part, self.opts.decimal_comma).ok())
            .find_map(|tokens| match tokens.as_slice() {
                [Token { tok: Tok::Ident(n), .. }, Token { tok: Tok::Equals, .. }, rest @ ..] if n == name => Some(rest.to_vec()),
                _ => None,
            })
            .unwrap_or_default();
        let len = tail.map_or(0, |t| t.chars().count());
        let (mut value, mut display, error) = self.show_value(name, Ok(Value::Scalar(q)), &asked, len, None);
        if error.is_some() {
            (value, display, _) = self.show_value(name, Ok(Value::Scalar(q)), &[], 0, None);
        }
        self.assign(RegionKind::Solved, name, value.ok_or(CalcError::NotReal), None);
        display
    }

    /// The solution of unknown `x` (worth `v`), as lines of working after the statement:
    /// - a formula (`x` alone on a side): its values substituted, then the result
    ///   (`= (12 kN/m)·(4.5 m)²/8`, `= 30.375 kN·m`);
    /// - isolated: each step of the algebra (`π·d² = 4·A`, `d² = 4·A/π`, `d = √(4·A/π)`), the
    ///   values substituted, the result;
    /// - solved numerically: the equation with its values, then the result.
    ///
    /// The result is in the unit `unit` asks for, else the automatic one. `None` when a formula
    /// has nothing to substitute (`L = 4.5 m`, `A = 3 m·5 m`): the result alone says it all.
    #[allow(clippy::too_many_arguments)]
    fn solution_lines(
        &self,
        x: &str,
        solution: &Solution,
        (lhs, rhs): (&Expr, &Expr),
        v: &Value,
        unit: &[Token],
        len: usize,
        hint: Option<&str>,
    ) -> Option<Vec<Line>> {
        let result = self.result_text(v, unit, len, hint)?;
        let name = || Some(x.to_string());
        match solution {
            Solution::Direct(f) => {
                let worked = self.working(f, Some(x), v);
                if worked.is_empty() {
                    return None;
                }
                Some(worked.into_iter().chain([result]).map(|line| Line::Same(None, line)).collect())
            }
            Solution::Isolated(f, rows) => {
                let mut lines: Vec<Line> =
                    rows.iter().map(|(side, other)| Line::New(format!("{} = {}", self.written(side), self.written(other)))).collect();
                if let Some(worked) = self.substituted(f, Some(x)) {
                    lines.push(Line::Same(name(), worked));
                }
                lines.push(Line::Same(name(), result));
                Some(lines)
            }
            Solution::Quadratic(plan) => {
                let mut lines = Vec::new();
                let std_eq = format!("{} = 0", self.written(&plan.standard_lhs));
                // Not the equation again, nor its sides swapped (`0 = x² − 4`, `x² − 4 = 0`).
                let (l, r) = (self.written(lhs), self.written(rhs));
                if std_eq != format!("{l} = {r}") && std_eq != format!("{r} = {l}") {
                    lines.push(Line::New(std_eq));
                }
                let formula = self.format_quad_formula(&plan.a, &plan.b, &plan.c, &[], &|_| None);
                lines.push(Line::New(format!("{x} = {formula}")));
                let bound = bound_in(&[&plan.a, &plan.b, &plan.c]);
                let sub = |n: &str| self.substitute(n, Some(x)).filter(|_| !bound.iter().any(|b| b == n));
                let common = self.common_units(&[&plan.a, &plan.b, &plan.c], Some(x));
                let worked = self.format_quad_formula(&plan.a, &plan.b, &plan.c, &common, &sub);
                if worked != formula {
                    lines.push(Line::Same(name(), worked));
                }
                lines.push(Line::Same(name(), result));
                Some(lines)
            }
            Solution::Abs(plan) => {
                let mut lines: Vec<Line> =
                    plan.outer_steps.iter().map(|(side, other)| Line::New(format!("{} = {}", self.written(side), self.written(other)))).collect();
                let rhs_t = self.written(&plan.rhs);
                let pm = if matches!(plan.rhs, Expr::Num(_) | Expr::Name(_)) { format!("±{rhs_t}") } else { format!("±({rhs_t})") };
                lines.push(Line::New(format!("{} = {pm}", self.written(&plan.u))));
                if matches!(&plan.u, Expr::Name(n) if n == x) {
                    lines.push(Line::Same(name(), result));
                } else {
                    lines.push(Line::New(format!("{x} = {result}")));
                }
                Some(lines)
            }
            Solution::Opened(inner, (l, r)) => {
                let mut lines = vec![Line::New(format!("{} = {}", self.written(l), self.written(r)))];
                lines.extend(self.solution_lines(x, inner, (l, r), v, unit, len, hint)?);
                Some(lines)
            }
            Solution::Numeric => {
                let common = self.common_units(&[lhs, rhs], Some(x));
                let bound = bound_in(&[lhs, rhs]);
                let sub = |n: &str| self.substitute(n, Some(x)).filter(|_| !bound.iter().any(|b| b == n));
                let worked = format!("{} = {}", self.with_common_units(lhs, &common, &sub), self.with_common_units(rhs, &common, &sub));
                let mut lines = Vec::new();
                if worked != format!("{} = {}", self.written(lhs), self.written(rhs)) {
                    lines.push(Line::New(worked));
                }
                lines.push(Line::New(format!("{x} = {result}")));
                Some(lines)
            }
        }
    }

    /// The pieces of `expr` that carry a unit, in reading order: the parameters (but `skip`)
    /// with their value and the unit they are shown in, and the quantities written in it
    /// (`30 cm`) with theirs.
    fn unit_atoms<'e>(&self, expr: &'e Expr, skip: Option<&str>, out: &mut Vec<(&'e Expr, Value, String)>, depth: usize) {
        if depth > 64 {
            return;
        }
        if let Some(base) = self.transpose_base(expr) {
            self.unit_atoms(base, skip, out, depth + 1);
            return;
        }
        match expr {
            Expr::Name(n) if Some(n.as_str()) != skip => {
                if let (Some(v), Some((_, unit))) = (self.scope.get(n), self.shown_parts(n)) {
                    out.push((expr, v.clone(), unit));
                }
            }
            Expr::Bin(_, _, u) if is_quantity(expr) => {
                if let Ok(v) = eval(expr, &self.scope, Names::Worksheet) {
                    out.push((expr, v, render(u)));
                }
            }
            Expr::Bin(_, l, r) => {
                self.unit_atoms(l, skip, out, depth + 1);
                self.unit_atoms(r, skip, out, depth + 1);
            }
            Expr::Neg(e) => self.unit_atoms(e, skip, out, depth + 1),
            Expr::Call(f, args) if f.is_rounding() => args.iter().take(1).for_each(|a| self.unit_atoms(a, skip, out, depth + 1)),
            Expr::Call(_, args) | Expr::Apply(_, args) | Expr::Vector(args) => args.iter().for_each(|a| self.unit_atoms(a, skip, out, depth + 1)),
            _ => {}
        }
    }

    /// Quantities of one kind written in different units are shown in one (that of the first),
    /// so the working reads plainly: `5 m·30 cm` is worked as `5 m·0.3 m`. The text for each
    /// piece that changes (a parameter in parentheses as in a substitution); empty when the
    /// units already agree.
    fn common_units<'e>(&self, exprs: &[&'e Expr], skip: Option<&str>) -> Vec<(&'e Expr, String)> {
        let mut atoms = Vec::new();
        for e in exprs {
            self.unit_atoms(e, skip, &mut atoms, 0);
        }
        let mut out = Vec::new();
        for (i, (_, first, target)) in atoms.iter().enumerate() {
            let dim = first.dim();
            // Each kind once, from its first piece; a kind written in one unit stays as it is.
            // Temperatures keep their own units: a °C value and a K difference are not one kind.
            if dim.is_dimensionless() || dim == TEMPERATURE_DIM || atoms.iter().take(i).any(|(_, v, _)| v.dim() == dim) {
                continue;
            }
            let group: Vec<&(&Expr, Value, String)> = atoms.iter().filter(|(_, v, _)| v.dim() == dim).collect();
            if group.iter().all(|(_, _, u)| u == target) {
                continue;
            }
            let Some(q) = self.unit_quantity(target) else { continue };
            for (node, v, unit) in group {
                if unit == target {
                    continue;
                }
                let Ok(number) = in_unit_text(v, q, target, &self.opts) else { continue };
                let text = with_unit(&number, target);
                out.push((*node, if matches!(node, Expr::Name(_)) { format!("({text})") } else { text }));
            }
        }
        out
    }

    /// The quantity a unit text (`cm`, `kN/m`) stands for.
    fn unit_quantity(&self, text: &str) -> Option<Quantity> {
        let tokens = lex(text, self.opts.decimal_comma).ok()?;
        let e = parse(&tokens, text.chars().count()).ok()?;
        eval_scalar(&e, &self.scope, Names::UnitsOnly).ok()
    }

    /// `expr` written with the pieces `common_units` changed.
    fn with_common_units(&self, expr: &Expr, changed: &[(&Expr, String)], names: &dyn Fn(&str) -> Option<String>) -> String {
        render_nodes(expr, &|e: &Expr| {
            changed.iter().find(|(n, _)| std::ptr::eq(*n, e)).map(|(_, t)| t.clone()).or_else(|| {
                if let Some(base) = self.transpose_base(e) {
                    let text = self.with_common_units(base, changed, names);
                    let wrapped = if matches!(base, Expr::Name(_) | Expr::Num(_)) { text } else { format!("({text})") };
                    return Some(format!("{wrapped}^T"));
                }
                match e {
                    Expr::Name(n) => names(n),
                    // A number of the working is written like the results beside it: `1,5` with
                    // decimal commas.
                    Expr::Num(v) if self.opts.decimal_comma && v.is_finite() => Some(format!("{v}").replace('.', ",")),
                    _ => None,
                }
            })
        })
    }

    /// `expr` as a line of working writes it: [`render`], with the numbers as the options say
    /// (decimal commas).
    fn written(&self, expr: &Expr) -> String {
        self.with_common_units(expr, &[], &|_| None)
    }

    fn format_quad_formula(&self, a: &Expr, b: &Expr, c: &Expr, changed: &[(&Expr, String)], names: &dyn Fn(&str) -> Option<String>) -> String {
        let term = |e: &Expr| self.with_common_units(e, changed, names);
        let wrap = |e: &Expr| {
            let t = term(e);
            if matches!(e, Expr::Num(v) if *v >= 0.0)
                || (matches!(e, Expr::Name(_)) && !t.starts_with('(') && !t.contains(' '))
                || (t.starts_with('(') && t.ends_with(')'))
            {
                t
            } else {
                format!("({t})")
            }
        };
        let neg_b = if *b == Expr::Num(0.0) {
            "0".to_string()
        } else {
            match b {
                Expr::Neg(inner) => term(inner),
                _ => format!("-{}", wrap(b)),
            }
        };
        let b2 = if *b == Expr::Num(0.0) { "0".to_string() } else { format!("{}²", wrap(b)) };
        let four_ac = if *a == Expr::Num(1.0) { format!("4·{}", wrap(c)) } else { format!("4·{}·{}", wrap(a), wrap(c)) };
        let denom = if *a == Expr::Num(1.0) { "2".to_string() } else { format!("(2·{})", wrap(a)) };
        format!("({neg_b} ± √({b2} - {four_ac}))/{denom}")
    }

    /// The value of `x` that makes `lhs = rhs` true, and how it was found.
    fn solve_for(&self, lhs: &Expr, rhs: &Expr, x: &str, extra: &[DomainConstraint]) -> (Result<Value, CalcError>, Solution) {
        let direct = match (lhs, rhs) {
            (Expr::Name(n), other) | (other, Expr::Name(n)) if n == x && !reads(other, x) => Some(Solution::Direct(other.clone())),
            _ => isolate_steps(lhs, rhs, x).map(|(form, rows)| Solution::Isolated(form, rows)),
        };
        if let Some(solution) = direct
            && let Some(Ok(v)) = solution.form().map(|e| eval(e, &self.scope, Names::Worksheet))
        {
            // An inverse function gives one value; keep it only if it satisfies the equation and
            // any active physical domain constraints on `x`.
            // A name alone equal to a formula without it holds by itself: no copy of the scope
            // to check it (a plain definition `L = 4.5 m` would otherwise cost the whole sheet).
            let eq_ok = matches!(solution, Solution::Direct(_)) || {
                let mut scope = self.scope.clone();
                scope.set(x, v.clone());
                match (eval(lhs, &scope, Names::Worksheet), eval(rhs, &scope, Names::Worksheet)) {
                    (Ok(a), Ok(b)) => agree(&a, &b, &self.opts).is_ok() || cancels(&a, &b, lhs, rhs, &scope),
                    _ => false,
                }
            };
            let dom_ok = match &v {
                Value::Scalar(q) => self.scope.constraints_for(x).chain(extra.iter().filter(|c| c.var == x)).all(|c| c.accepts(*q).unwrap_or(false)),
                Value::Vector(_) | Value::Matrix(_) => true,
            };
            if eq_ok && dom_ok {
                return (Ok(v), solution);
            }
        }
        if let Some(sym) = solve_symbolic(lhs, rhs, x, &self.scope, extra) {
            return match sym {
                Ok((v, SymbolicKind::Isolated(form, rows))) => (Ok(v), Solution::Isolated(form, rows)),
                Ok((v, SymbolicKind::Quadratic(plan))) => (Ok(v), Solution::Quadratic(plan)),
                Ok((v, SymbolicKind::Abs(plan))) => (Ok(v), Solution::Abs(plan)),
                Err(err) => (Err(err), Solution::Numeric),
            };
        }
        // The unknown inside a user function's call (`0 kN = T(x_1)`): the call opened into the
        // function's body, solved the same way, that equation shown as the first step.
        // Within one node budget: an equation too big to open is solved as written.
        let mut budget = MAX_OPENED;
        let (open_l, open_r) = match (open(lhs, &self.scope, 0, &mut budget), open(rhs, &self.scope, 0, &mut budget)) {
            (Ok(l), Ok(r)) => (l, r),
            _ => (lhs.clone(), rhs.clone()),
        };
        if (&open_l, &open_r) != (lhs, rhs) && !call_in_sum(lhs) && !call_in_sum(rhs) && !has_call(&open_l) && !has_call(&open_r) {
            match self.solve_for(&open_l, &open_r, x, extra) {
                (Ok(v), solution) if !matches!(solution, Solution::Numeric) => {
                    return (Ok(v), Solution::Opened(Box::new(solution), (open_l, open_r)));
                }
                _ => {}
            }
        }
        (numeric(lhs, rhs, x, &self.scope, extra).map(Value::Scalar), Solution::Numeric)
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
fn auto_text(v: &Value, opts: &Options) -> (String, String) {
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
fn is_call(tokens: &[Token]) -> bool {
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
fn units_only(rhs: &[Token]) -> bool {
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
fn requested_unit(rhs: &[Token], len: usize) -> Result<Option<Expr>, CalcError> {
    let unit = rhs.get(unit_start(rhs)..).unwrap_or_default();
    if unit.is_empty() { Ok(None) } else { parse(unit, len).map(Some) }
}

/// Where the unit of [`requested_unit`] starts in `rhs`, after any stale result.
fn unit_start(rhs: &[Token]) -> usize {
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
fn written_unit(expr: &Expr, depth: usize) -> bool {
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
fn stale_matrix(rhs: &[Token]) -> usize {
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
fn starts_with_number(tokens: &[Token]) -> bool {
    let open = tokens.iter().take_while(|t| t.tok == Tok::LParen).count();
    let tokens = tokens.get(open..).unwrap_or_default();
    let skip = usize::from(matches!(tokens.first().map(|t| &t.tok), Some(Tok::Minus | Tok::Plus)));
    matches!(tokens.get(skip).map(|t| &t.tok), Some(Tok::Num(_) | Tok::LBracket)) || tokens.get(skip..).is_some_and(|ts| stale_matrix(ts) > 0)
}

/// True when `expr` calls a user function (one [`open`] could not open), inside a sum too.
fn has_call(expr: &Expr) -> bool {
    match expr {
        Expr::Apply(..) => true,
        Expr::Neg(a) => has_call(a),
        Expr::Bin(_, a, b) | Expr::Index(a, b) | Expr::Range(a, b) => has_call(a) || has_call(b),
        Expr::Call(_, args) | Expr::Vector(args) => args.iter().any(has_call),
        Expr::Nary(n) => [&n.from, &n.to].into_iter().flatten().any(|b| has_call(b)) || has_call(&n.body),
        _ => false,
    }
}

/// True when a sum, product or integral of `expr` calls a user function. Such a call is not
/// shown opened: the working keeps its terms as written (and does not pay to evaluate them twice).
fn call_in_sum(expr: &Expr) -> bool {
    match expr {
        Expr::Nary(_) => has_call(expr),
        Expr::Neg(a) => call_in_sum(a),
        Expr::Bin(_, a, b) | Expr::Index(a, b) | Expr::Range(a, b) => call_in_sum(a) || call_in_sum(b),
        Expr::Call(_, args) | Expr::Apply(_, args) | Expr::Vector(args) => args.iter().any(call_in_sum),
        Expr::Num(_) | Expr::Name(_) | Expr::Unit(_) => false,
    }
}

/// True when `expr` reads `x`.
fn reads(expr: &Expr, x: &str) -> bool {
    let mut names = Vec::new();
    free_names(expr, &mut names);
    names.iter().any(|n| n == x)
}

/// `Ok` when `a` and `b` are the same quantity (or vector) to within rounding.
/// Do `a` (the value of `lhs`) and `b` (of `rhs`) differ by rounding alone, measured against
/// their terms? A side that is zero (`0 kN·m = V·6 m − F·d`) leaves a residual like `1e−15 kN·m`
/// where the terms are tens: an isolated unknown that satisfies the equation, not a wrong one.
fn cancels(a: &Value, b: &Value, lhs: &Expr, rhs: &Expr, scope: &Scope) -> bool {
    /// The largest magnitude among the terms of a sum or difference, at most 64 deep.
    fn scale(e: &Expr, scope: &Scope, depth: usize) -> f64 {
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

fn agree(a: &Value, b: &Value, opts: &Options) -> Result<(), CalcError> {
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
