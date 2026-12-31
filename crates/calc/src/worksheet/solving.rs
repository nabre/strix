//! Solving: equations for an unknown, systems of equations, and the lines their solutions are
//! shown in.

use super::{
    Layout, Line, RegionKind, RegionResult, Solution, Worksheet, agree, bound_in, cancels, has_call, opened_calls, reads, starts_with_number,
    units_only,
};
use crate::CalcError;
use crate::eval::{DomainConstraint, Names, Value, eval};
use crate::lexer::{Tok, Token, lex};
use crate::parser::Expr;
use crate::quantity::Quantity;
use crate::solve::{SymbolicKind, isolate, isolate_steps, numeric, solve_symbolic};
use crate::units::constant;

impl Worksheet {
    /// An equation `lhs = rhs`, with `parts` the token ranges between its `=` signs.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn solve(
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
    pub(super) fn system(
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

    /// `expr` as a line of working writes it: [`render`], with the numbers as the options say
    /// (decimal commas).
    pub(super) fn written(&self, expr: &Expr) -> String {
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
    pub(super) fn solve_for(&self, lhs: &Expr, rhs: &Expr, x: &str, extra: &[DomainConstraint]) -> (Result<Value, CalcError>, Solution) {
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
        // Opened within one node budget; an equation too big to open is solved as written.
        let mut budget = crate::system::MAX_OPENED;
        let (open_l, open_r) = match (opened_calls(lhs, &self.scope, &mut budget), opened_calls(rhs, &self.scope, &mut budget)) {
            (Some(l), Some(r)) => (l, r),
            _ => (lhs.clone(), rhs.clone()),
        };
        if (&open_l, &open_r) != (lhs, rhs) && !has_call(&open_l) && !has_call(&open_r) {
            match self.solve_for(&open_l, &open_r, x, extra) {
                (Ok(v), solution) if !matches!(solution, Solution::Numeric) => {
                    return (Ok(v), Solution::Opened(Box::new(solution), (open_l, open_r)));
                }
                _ => {}
            }
        }
        (numeric(lhs, rhs, x, &self.scope, extra).map(Value::Scalar), Solution::Numeric)
    }
}
