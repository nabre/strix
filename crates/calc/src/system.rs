//! Systems of equations across regions (`docs/calc.md`, Systems).
//!
//! An equation with several unknowns (`x + y = 10 m`) waits in the worksheet until the
//! equations that follow make as many as the unknowns they share ([`plan`]); then they are
//! solved together ([`solve`]): the dimension of each unknown is deduced from the equations,
//! a linear system is solved by elimination (and found inconsistent or dependent when it is),
//! any other by damped Newton steps from a bounded set of starting points. Every limit is a
//! constant here; past one the answer is an error, never a panic or an endless loop.

use std::cell::{Cell, RefCell};

use crate::CalcError;
use crate::eval::{Ctx, DomainConstraint, Names, Scope, Value};
use crate::parser::{BinOp, Expr, Func};
use crate::quantity::{Dim, Quantity, finite};
use crate::solve::{count, inline_calls};

/// Most equations, and most unknowns, in one system.
pub(crate) const MAX_SYSTEM: usize = 8;

/// Most equations waiting in one worksheet; past it an equation with several unknowns is left
/// as written (underdetermined), as when systems did not exist.
pub(crate) const MAX_PENDING: usize = 64;

/// Most damped Newton iterations from one starting point.
pub(crate) const MAX_NEWTON_ITERATIONS: usize = 60;

/// Most starting points tried for a nonlinear system.
pub(crate) const MAX_STARTS: usize = 24;

/// Most dimensions tried for the unknowns whose dimension the equations don't settle.
const MAX_DIM_TRIES: usize = 256;

/// Most times a Newton step is shortened (its damping raised) before the start is given up.
const MAX_DAMPING: usize = 30;

/// Relative size under which a residual counts as zero: the system is solved.
const SOLVED: f64 = 1e-10;

/// Relative size under which an eliminated coefficient counts as zero.
const PIVOT: f64 = 1e-10;

/// An equation waiting for the ones that complete its system.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Pending {
    /// Its statement's index in the worksheet (see `Worksheet::revisions`).
    pub index: usize,
    /// Its left side.
    pub lhs: Expr,
    /// Its right side.
    pub rhs: Expr,
    /// The conditions written after it (`; x > 0`).
    pub constraints: Vec<DomainConstraint>,
    /// Its unknowns when it was written.
    pub unknowns: Vec<String>,
    /// Its text when a stale result after `⇒` was cleared from it.
    pub display: Option<String>,
}

/// What to do with a new equation of several unknowns ([`plan`]).
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Plan {
    /// Wait: its system has fewer equations than unknowns.
    Wait {
        /// The system's unknowns so far.
        unknowns: Vec<String>,
        /// The system's equations so far, the new one included.
        equations: usize,
    },
    /// Solve it with the waiting equations `members` (indices into the waiting list).
    Solve {
        /// The waiting equations of the system, in document order.
        members: Vec<usize>,
        /// The system's unknowns, in document order.
        unknowns: Vec<String>,
    },
    /// Its system would be larger than [`MAX_SYSTEM`].
    TooLarge,
}

/// The system a new equation with unknowns `new` belongs to: the waiting equations it shares an
/// unknown with, directly or through one another. `waiting` holds each waiting equation's
/// unknowns as they stand now (an empty list for one whose names have all been defined since).
pub(crate) fn plan(waiting: &[Vec<String>], new: &[String]) -> Plan {
    let mut names: Vec<&String> = new.iter().collect();
    let mut members: Vec<usize> = Vec::new();
    // Each pass adds a member or ends: at most `waiting.len()` passes.
    loop {
        let before = members.len();
        for (i, w) in waiting.iter().enumerate() {
            if !members.contains(&i) && w.iter().any(|n| names.contains(&n)) {
                members.push(i);
                for n in w {
                    if !names.contains(&n) {
                        names.push(n);
                    }
                }
            }
        }
        if members.len() == before {
            break;
        }
    }
    members.sort_unstable();
    let mut unknowns: Vec<String> = Vec::new();
    for n in members.iter().filter_map(|&i| waiting.get(i)).flatten().chain(new) {
        if !unknowns.contains(n) {
            unknowns.push(n.clone());
        }
    }
    let equations = members.len().saturating_add(1);
    if unknowns.len() > MAX_SYSTEM || equations > MAX_SYSTEM {
        Plan::TooLarge
    } else if equations < unknowns.len() {
        Plan::Wait { unknowns, equations }
    } else {
        Plan::Solve { members, unknowns }
    }
}

/// True when `e` holds a datum: a number, a unit or a parameter (`defined`). An equation of
/// names alone (`x = y`, `a = b + c`) is a relation written out, not part of a system.
pub(crate) fn has_data(e: &Expr, defined: &dyn Fn(&str) -> bool) -> bool {
    let mut stack = vec![e];
    while let Some(e) = stack.pop() {
        match e {
            Expr::Num(_) | Expr::Unit(_) => return true,
            Expr::Name(n) if defined(n) => return true,
            Expr::Name(_) => {}
            Expr::Neg(a) => stack.push(a),
            Expr::Bin(_, a, b) | Expr::Index(a, b) | Expr::Range(a, b) => {
                stack.push(a);
                stack.push(b);
            }
            Expr::Call(_, args) | Expr::Apply(_, args) | Expr::Vector(args) => stack.extend(args.iter()),
            Expr::Nary(n) => {
                stack.extend([&n.from, &n.to].into_iter().flatten().map(|b| &**b));
                stack.push(&n.body);
            }
        }
    }
    false
}

/// A solved system: each unknown's value, in the order of the unknowns.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Solved {
    /// The unknowns and their values.
    pub values: Vec<(String, Quantity)>,
    /// Found by Newton steps (a nonlinear system), not by elimination.
    pub numeric: bool,
}

/// Solves `equations` (left and right sides) together for `unknowns`, with the parameters of
/// `scope` and the conditions `constraints` on the unknowns (`x > 0`). Errors:
/// [`CalcError::Inconsistent`], [`CalcError::Dependent`] (a linear system whose equations are not
/// independent: one more may complete it), [`CalcError::NoSystemSolution`],
/// [`CalcError::SystemTooLarge`], or what evaluating the equations gives.
pub(crate) fn solve(equations: &[(Expr, Expr)], unknowns: &[String], scope: &Scope, constraints: &[DomainConstraint]) -> Result<Solved, CalcError> {
    if unknowns.len() > MAX_SYSTEM || equations.len() > MAX_SYSTEM {
        return Err(CalcError::SystemTooLarge { limit: MAX_SYSTEM });
    }
    if unknowns.is_empty() || equations.len() < unknowns.len() {
        return Err(CalcError::NoSystemSolution(unknowns.to_vec()));
    }
    // Through user functions too: `0 kN = T(x, y)` reads the dimensions from `T`'s body.
    let opened: Vec<(Expr, Expr)> = equations.iter().map(|(l, r)| (inline_calls(l, scope, 0), inline_calls(r, scope, 0))).collect();
    let mut system = System { equations: &opened, unknowns, scope, dims: Vec::new(), spent: Cell::new(0) };
    system.dims = system.infer_dims()?;
    let scales = system.scales();
    let (values, numeric) = match system.linear(&scales)? {
        Some((jacobian, r0)) => (system.solve_linear(&scales, jacobian, &r0, constraints)?, false),
        None => (system.newton(&scales, constraints)?, true),
    };
    let values = unknowns
        .iter()
        .zip(&system.dims)
        .zip(values)
        .map(|((name, dim), v)| (name.clone(), Quantity::new(if v == 0.0 { 0.0 } else { v }, *dim)))
        .collect();
    Ok(Solved { values, numeric })
}

/// A dimension error: the unknowns were given the wrong dimensions.
fn dimensional(e: &CalcError) -> bool {
    matches!(
        e,
        CalcError::DimensionMismatch { .. }
            | CalcError::FractionalDimension { .. }
            | CalcError::NeedsDimensionless { .. }
            | CalcError::ExponentNotDimensionless { .. }
            | CalcError::DimensionOverflow
            | CalcError::NotAScalar { .. }
    )
}

/// An error that ends the solve: the work budget is spent.
fn fatal(e: &CalcError) -> bool {
    matches!(e, CalcError::TooMuchWork | CalcError::TooDeep { .. })
}

/// A system being solved: its equations, unknowns and their dimensions, and the work spent
/// (one [`MAX_STEPS`](crate::MAX_STEPS) budget for the whole solve).
struct System<'a> {
    equations: &'a [(Expr, Expr)],
    unknowns: &'a [String],
    scope: &'a Scope,
    dims: Vec<Dim>,
    spent: Cell<usize>,
}

impl System<'_> {
    /// `e` evaluated with the unknowns given `locals`.
    fn eval(&self, e: &Expr, locals: Vec<(String, Value)>) -> Result<Value, CalcError> {
        let mut ctx = Ctx::new(self.scope, Names::Worksheet, locals).with_steps(self.spent.get());
        let value = ctx.eval(e);
        self.spent.set(ctx.steps());
        value
    }

    /// Each equation's residual (left minus right side, in SI units) and size (the larger side)
    /// with the unknowns worth `at`.
    fn residuals(&self, at: &[f64]) -> Result<Vec<(f64, f64)>, CalcError> {
        let locals: Vec<(String, Value)> =
            self.unknowns.iter().zip(&self.dims).zip(at).map(|((n, d), v)| (n.clone(), Value::Scalar(Quantity::new(*v, *d)))).collect();
        self.equations
            .iter()
            .map(|(l, r)| {
                let a = self.eval(l, locals.clone())?.expect_scalar()?;
                let b = self.eval(r, locals.clone())?.expect_scalar()?;
                a.same_dim(b, "compare")?;
                Ok((finite(a.value - b.value)?, a.value.abs().max(b.value.abs())))
            })
            .collect()
    }

    /// A typical size of each unknown, in SI units: its working unit (`1 kN` for a force
    /// written in kN), else 1.
    fn scales(&self) -> Vec<f64> {
        self.dims
            .iter()
            .map(|d| self.scope.working.iter().find(|(w, _, _)| w == d).map(|(_, q, _)| q.value.abs()).filter(|v| v.is_normal()).unwrap_or(1.0))
            .collect()
    }

    /// The dimension of each unknown, deduced from the equations; where they leave a choice,
    /// tried among the dimensions written in them.
    fn infer_dims(&self) -> Result<Vec<Dim>, CalcError> {
        let search = DimSearch { system: self, tries: Cell::new(0), last: RefCell::new(None), candidates: self.candidate_dims() };
        match search.search(vec![None; self.unknowns.len()], 0)? {
            Some(dims) => Ok(dims),
            None => Err(search.last.into_inner().unwrap_or_else(|| CalcError::NoSystemSolution(self.unknowns.to_vec()))),
        }
    }

    /// The dimensions to try for an unknown the equations don't settle: none, then those of the
    /// units and parameters written in them, their inverses, squares and square roots.
    fn candidate_dims(&self) -> Vec<Dim> {
        let mut seen: Vec<Dim> = Vec::new();
        let none = vec![None; self.unknowns.len()];
        let mut stack: Vec<&Expr> = self.equations.iter().flat_map(|(l, r)| [l, r]).collect();
        while let Some(e) = stack.pop() {
            if seen.len() >= 16 {
                break;
            }
            match e {
                Expr::Unit(_) | Expr::Name(_) => {
                    if let Some(d) = self.known(e, &none)
                        && !seen.contains(&d)
                    {
                        seen.push(d);
                    }
                }
                Expr::Neg(a) => stack.push(a),
                Expr::Bin(_, a, b) => {
                    stack.push(a);
                    stack.push(b);
                }
                Expr::Call(_, args) | Expr::Apply(_, args) => stack.extend(args.iter()),
                _ => {}
            }
        }
        let mut out = vec![Dim::NONE];
        for d in seen {
            for c in [Ok(d), Dim::NONE.try_div(d), d.try_mul(d), d.try_root(2)].into_iter().flatten() {
                if !out.contains(&c) {
                    out.push(c);
                }
            }
        }
        out
    }

    /// The value of `e` when it reads no unknown without a dimension in `dims` (those with one
    /// are given a sample value of it); `None` otherwise or when it fails.
    fn closed(&self, e: &Expr, dims: &[Option<Dim>]) -> Option<Value> {
        if self.unknowns.iter().zip(dims).any(|(n, d)| d.is_none() && count(e, n) > 0) {
            return None;
        }
        [1.37, 0.73].into_iter().find_map(|sample| {
            let locals =
                self.unknowns.iter().zip(dims).filter_map(|(n, d)| d.map(|d| (n.clone(), Value::Scalar(Quantity::new(sample, d))))).collect();
            self.eval(e, locals).ok()
        })
    }

    /// The dimension of `e` (see [`Self::closed`]).
    fn known(&self, e: &Expr, dims: &[Option<Dim>]) -> Option<Dim> {
        self.closed(e, dims).map(|v| v.dim())
    }

    /// The plain number `e` is worth (see [`Self::closed`]).
    fn plain(&self, e: &Expr, dims: &[Option<Dim>]) -> Option<f64> {
        self.closed(e, dims).and_then(|v| v.scalar()).filter(|q| q.dim.is_dimensionless()).map(|q| q.value)
    }

    /// The index of unknown `name`.
    fn index(&self, name: &str) -> Option<usize> {
        self.unknowns.iter().position(|n| n == name)
    }

    /// Checks dimensions `dims` by evaluating the equations at a few sample points: a
    /// dimension error says they are wrong; other failures (a pole at the sample) say nothing.
    fn check_dims(&self, dims: &[Dim]) -> Result<(), CalcError> {
        let probe =
            System { equations: self.equations, unknowns: self.unknowns, scope: self.scope, dims: dims.to_vec(), spent: Cell::new(self.spent.get()) };
        let mut outcome = Ok(());
        for sample in [1.37, 0.73, 2.9] {
            let at = vec![sample; dims.len()];
            match probe.residuals(&at) {
                Ok(_) => break,
                Err(e) if dimensional(&e) || fatal(&e) => {
                    outcome = Err(e);
                    break;
                }
                Err(_) => {}
            }
        }
        self.spent.set(probe.spent.get());
        outcome
    }

    /// The Jacobian (rows: equations, columns: unknowns) and residuals at `scales` when the
    /// system is linear (the residuals at two more points are what the Jacobian predicts); `None`
    /// when it is not, or fails to evaluate (a linear system never does).
    fn linear(&self, scales: &[f64]) -> Result<Option<(Vec<Vec<f64>>, Vec<(f64, f64)>)>, CalcError> {
        let eval = |at: &[f64]| match self.residuals(at) {
            Ok(r) => Ok(Some(r)),
            Err(e) if fatal(&e) => Err(e),
            Err(_) => Ok(None),
        };
        let p0 = scales.to_vec();
        let Some(r0) = eval(&p0)? else { return Ok(None) };
        let mut jacobian = vec![vec![0.0; scales.len()]; r0.len()];
        for (j, s) in scales.iter().enumerate() {
            let mut p = p0.clone();
            if let Some(v) = p.get_mut(j) {
                *v += s;
            }
            let Some(rj) = eval(&p)? else { return Ok(None) };
            for (row, (a, b)) in jacobian.iter_mut().zip(rj.iter().zip(&r0)) {
                if let Some(c) = row.get_mut(j) {
                    *c = (a.0 - b.0) / s;
                }
            }
        }
        for k in [1.0, -2.5] {
            let step: Vec<f64> = scales
                .iter()
                .enumerate()
                .map(|(j, s)| {
                    let j = j as f64;
                    let sign = if j % 2.0 == 0.0 { 1.0 } else { -1.0 };
                    s * k * sign * (1.0 + 0.37 * j)
                })
                .collect();
            let p1: Vec<f64> = p0.iter().zip(&step).map(|(a, b)| a + b).collect();
            let Some(r1) = eval(&p1)? else { return Ok(None) };
            for ((row, a), b) in jacobian.iter().zip(&r1).zip(&r0) {
                let moved: Vec<f64> = row.iter().zip(&step).map(|(c, d)| c * d).collect();
                let predicted = b.0 + moved.iter().sum::<f64>();
                let size = a.1.max(b.1).max(moved.iter().map(|m| m.abs()).sum());
                if !predicted.is_finite() || (a.0 - predicted).abs() > 1e-9 * size {
                    return Ok(None);
                }
            }
        }
        Ok(Some((jacobian, r0)))
    }

    /// A linear system solved by elimination: `jacobian · δ = −r0` from the point `p0`.
    fn solve_linear(&self, p0: &[f64], jacobian: Vec<Vec<f64>>, r0: &[(f64, f64)], constraints: &[DomainConstraint]) -> Result<Vec<f64>, CalcError> {
        let b: Vec<f64> = r0.iter().map(|r| -r.0).collect();
        let delta = match eliminate(jacobian, b, p0.len()) {
            Elimination::Unique(delta) => delta,
            Elimination::Dependent => return Err(CalcError::Dependent(self.unknowns.to_vec())),
            Elimination::Inconsistent => return Err(CalcError::Inconsistent(self.unknowns.to_vec())),
        };
        let u: Vec<f64> = p0.iter().zip(&delta).map(|(a, d)| a + d).collect();
        let solved = self.residuals(&u).is_ok_and(|r| r.iter().all(|(d, size)| d.abs() <= 1e-7 * size.max(f64::MIN_POSITIVE)) || self.small(&u, &r));
        if !solved || !u.iter().all(|v| v.is_finite()) || !self.accepts(&u, constraints) {
            return Err(CalcError::NoSystemSolution(self.unknowns.to_vec()));
        }
        Ok(u)
    }

    /// True when residuals `r` at `u` are small beside the terms of their equations (an equation
    /// whose sides are both zero there, `x − y = 0`).
    fn small(&self, u: &[f64], r: &[(f64, f64)]) -> bool {
        let Ok(jacobian) = self.jacobian(u, r) else { return false };
        r.iter().zip(&jacobian).all(|((d, size), row)| d.abs() <= 1e-7 * row_size(row, u, *size))
    }

    /// True when `u` meets every condition on the unknowns.
    fn accepts(&self, u: &[f64], constraints: &[DomainConstraint]) -> bool {
        constraints.iter().all(|c| match (self.index(&c.var), self.index(&c.var).and_then(|j| u.get(j).zip(self.dims.get(j)))) {
            (Some(_), Some((v, d))) => c.accepts(Quantity::new(*v, *d)).unwrap_or(false),
            _ => true,
        })
    }

    /// The Jacobian at `u` (residuals `r` there) by forward differences (backward where the
    /// forward point fails).
    fn jacobian(&self, u: &[f64], r: &[(f64, f64)]) -> Result<Vec<Vec<f64>>, CalcError> {
        let scales = self.scales();
        let mut jacobian = vec![vec![0.0; u.len()]; r.len()];
        for (j, (v, s)) in u.iter().zip(&scales).enumerate() {
            let h = 1e-7 * v.abs().max(*s);
            let mut column = None;
            for h in [h, -h] {
                let mut p = u.to_vec();
                if let Some(x) = p.get_mut(j) {
                    *x += h;
                }
                match self.residuals(&p) {
                    Ok(rp) => {
                        column = Some(rp.iter().zip(r).map(|(a, b)| (a.0 - b.0) / h).collect::<Vec<f64>>());
                        break;
                    }
                    Err(e) if fatal(&e) => return Err(e),
                    Err(_) => {}
                }
            }
            let column = column.ok_or_else(|| CalcError::NoSystemSolution(self.unknowns.to_vec()))?;
            for (row, c) in jacobian.iter_mut().zip(column) {
                if let Some(x) = row.get_mut(j) {
                    *x = c;
                }
            }
        }
        Ok(jacobian)
    }

    /// A nonlinear system solved by damped Newton steps (Levenberg–Marquardt) from each starting
    /// point in turn: the first solution that meets the conditions.
    fn newton(&self, scales: &[f64], constraints: &[DomainConstraint]) -> Result<Vec<f64>, CalcError> {
        let mut first_error = None;
        let mut evaluated = false;
        for start in self.starts(scales, constraints) {
            match self.descend(start) {
                Ok(found) => {
                    evaluated = true;
                    if let Some(u) = found
                        && self.accepts(&u, constraints)
                    {
                        return Ok(u);
                    }
                }
                Err(e) if fatal(&e) => return Err(e),
                Err(e) => {
                    first_error.get_or_insert(e);
                }
            }
        }
        match first_error {
            Some(e) if !evaluated => Err(e),
            _ => Err(CalcError::NoSystemSolution(self.unknowns.to_vec())),
        }
    }

    /// The starting points: each unknown at its typical size times 1, 10, 0.1… with signs in
    /// a few patterns, slightly apart so no start is symmetric, moved inside the conditions.
    fn starts(&self, scales: &[f64], constraints: &[DomainConstraint]) -> Vec<Vec<f64>> {
        let mut out = Vec::new();
        for m in [1.0, 10.0, 0.1, 100.0, 0.01, 1e3, 1e-3] {
            for pattern in 0..4u8 {
                let start: Vec<f64> = scales
                    .iter()
                    .enumerate()
                    .map(|(j, s)| {
                        let odd = j % 2 == 1;
                        let negative = match pattern {
                            0 => false,
                            1 => odd,
                            2 => true,
                            _ => !odd,
                        };
                        let v = s * m * (1.0 + 0.1 * j as f64);
                        let v = if negative { -v } else { v };
                        self.inside(j, v, *s, constraints)
                    })
                    .collect();
                if out.len() < MAX_STARTS && !out.contains(&start) {
                    out.push(start);
                }
            }
        }
        out
    }

    /// `v`, a start for unknown `j`, mirrored inside the conditions on it.
    fn inside(&self, j: usize, mut v: f64, scale: f64, constraints: &[DomainConstraint]) -> f64 {
        let (Some(name), Some(dim)) = (self.unknowns.get(j), self.dims.get(j)) else { return v };
        for c in constraints.iter().filter(|c| &c.var == name) {
            if c.bound.dim != *dim && !(c.bound.dim.is_dimensionless() && c.bound.value == 0.0) {
                continue;
            }
            let b = c.bound.value;
            let outside = match c.op {
                '>' | '≥' => v <= b,
                '<' | '≤' => v >= b,
                _ => false,
            };
            if outside {
                v = if v == b { if matches!(c.op, '>' | '≥') { b + scale } else { b - scale } } else { 2.0 * b - v };
            }
        }
        v
    }

    /// Damped Newton steps from `u`: the solution reached, or `None` when the steps stop
    /// getting closer. An error when `u` itself fails to evaluate.
    fn descend(&self, mut u: Vec<f64>) -> Result<Option<Vec<f64>>, CalcError> {
        let mut r = self.residuals(&u)?;
        let mut damping = 1e-3;
        for _ in 0..MAX_NEWTON_ITERATIONS {
            let jacobian = match self.jacobian(&u, &r) {
                Ok(j) => j,
                Err(e) if fatal(&e) => return Err(e),
                Err(_) => return Ok(None),
            };
            let weights: Vec<f64> = r.iter().zip(&jacobian).map(|((_, size), row)| 1.0 / row_size(row, &u, *size)).collect();
            if r.iter().zip(&weights).all(|((d, _), w)| (d * w).abs() <= SOLVED) {
                return Ok(Some(u));
            }
            let cost = |r: &[(f64, f64)]| r.iter().zip(&weights).map(|((d, _), w)| (d * w) * (d * w)).sum::<f64>();
            let now = cost(&r);
            let mut moved = false;
            for _ in 0..MAX_DAMPING {
                let trial = step(&jacobian, &r, &weights, damping).map(|delta| u.iter().zip(&delta).map(|(a, d)| a + d).collect::<Vec<f64>>());
                match trial.filter(|t| t.iter().all(|v| v.is_finite())).map(|t| (self.residuals(&t), t)) {
                    Some((Ok(rt), t)) if cost(&rt) < now => {
                        u = t;
                        r = rt;
                        damping = (damping / 3.0).max(1e-12);
                        moved = true;
                        break;
                    }
                    Some((Err(e), _)) if fatal(&e) => return Err(e),
                    _ => damping *= 4.0,
                }
            }
            if !moved {
                return Ok(None);
            }
        }
        // The last step may have reached it.
        let jacobian = self.jacobian(&u, &r).ok();
        let solved = jacobian.is_some_and(|jac| r.iter().zip(&jac).all(|((d, size), row)| d.abs() <= SOLVED * row_size(row, &u, *size)));
        Ok(solved.then_some(u))
    }
}

/// The size of an equation's terms at `u`: its larger side, or the sum of its unknowns'
/// contributions (`|∂r/∂u_j · u_j|`) when that is larger (both sides near zero, `x − y = 0`).
fn row_size(row: &[f64], u: &[f64], side: f64) -> f64 {
    let terms: f64 = row.iter().zip(u).map(|(c, v)| (c * v).abs()).sum();
    let size = side.max(terms);
    if size.is_normal() { size } else { 1.0 }
}

/// One damped Newton step: `(JᵀJ + λ·I)·δ = −Jᵀr` on the weighted equations, with the columns of
/// `J` scaled to unit length so unknowns of different sizes weigh alike.
fn step(jacobian: &[Vec<f64>], r: &[(f64, f64)], weights: &[f64], damping: f64) -> Option<Vec<f64>> {
    let n = jacobian.first().map_or(0, Vec::len);
    let weighted: Vec<Vec<f64>> = jacobian.iter().zip(weights).map(|(row, w)| row.iter().map(|c| c * w).collect()).collect();
    let norms: Vec<f64> = (0..n)
        .map(|j| {
            let norm = weighted.iter().filter_map(|row| row.get(j)).map(|c| c * c).sum::<f64>().sqrt();
            if norm.is_normal() { norm } else { 1.0 }
        })
        .collect();
    let scaled: Vec<Vec<f64>> = weighted.iter().map(|row| row.iter().zip(&norms).map(|(c, s)| c / s).collect()).collect();
    let rw: Vec<f64> = r.iter().zip(weights).map(|((d, _), w)| d * w).collect();
    let column = |j: usize| scaled.iter().map(move |row| row.get(j).copied().unwrap_or(0.0));
    let a: Vec<Vec<f64>> = (0..n)
        .map(|i| (0..n).map(|k| column(i).zip(column(k)).map(|(x, y)| x * y).sum::<f64>() + if i == k { damping } else { 0.0 }).collect())
        .collect();
    let g: Vec<f64> = (0..n).map(|i| -column(i).zip(&rw).map(|(x, y)| x * y).sum::<f64>()).collect();
    match eliminate(a, g, n) {
        Elimination::Unique(z) => Some(z.iter().zip(&norms).map(|(z, s)| z / s).collect()),
        _ => None,
    }
}

/// The outcome of [`eliminate`].
#[derive(Debug, Clone, PartialEq)]
enum Elimination {
    /// One solution.
    Unique(Vec<f64>),
    /// Infinitely many: fewer independent equations than unknowns.
    Dependent,
    /// None: the equations contradict each other.
    Inconsistent,
}

/// Solves `a·x = b` (`a` with `n` columns, any number of rows) by Gaussian elimination with
/// partial pivoting, rows and columns scaled to unit size first; a pivot below [`PIVOT`] counts
/// as zero, so the rank and consistency are told apart.
fn eliminate(mut a: Vec<Vec<f64>>, mut b: Vec<f64>, n: usize) -> Elimination {
    if a.len() != b.len() || a.iter().any(|row| row.len() != n) || a.iter().flatten().chain(&b).any(|v| !v.is_finite()) {
        return Elimination::Inconsistent;
    }
    // Each row scaled to its largest coefficient (a row of zeros stays as it is).
    for (row, rhs) in a.iter_mut().zip(b.iter_mut()) {
        let largest = row.iter().fold(0.0f64, |m, c| m.max(c.abs()));
        if largest.is_normal() {
            row.iter_mut().for_each(|c| *c /= largest);
            *rhs /= largest;
        }
    }
    // Each column scaled to its largest coefficient: the unknown is solved as `x_j·scale_j`.
    let scale: Vec<f64> = (0..n)
        .map(|j| {
            let largest = a.iter().filter_map(|row| row.get(j)).fold(0.0f64, |m, c| m.max(c.abs()));
            if largest.is_normal() { largest } else { 1.0 }
        })
        .collect();
    for row in &mut a {
        row.iter_mut().zip(&scale).for_each(|(c, s)| *c /= s);
    }
    // How large each right side's contributions were, to tell a zero from rounding.
    let mut size: Vec<f64> = b.iter().map(|v| v.abs()).collect();
    let mut pivots: Vec<(usize, usize)> = Vec::new();
    let mut rank = 0;
    for col in 0..n {
        let best = (rank..a.len())
            .filter_map(|i| a.get(i).and_then(|row| row.get(col)).map(|c| (i, c.abs())))
            .fold(None, |best: Option<(usize, f64)>, (i, c)| if best.is_none_or(|(_, m)| c > m) { Some((i, c)) } else { best });
        let Some((p, magnitude)) = best else { break };
        if magnitude <= PIVOT {
            continue;
        }
        a.swap(rank, p);
        b.swap(rank, p);
        size.swap(rank, p);
        let (Some(pivot_row), Some(&pivot_b), Some(&pivot_size)) = (a.get(rank).cloned(), b.get(rank), size.get(rank)) else { break };
        let pivot = pivot_row.get(col).copied().unwrap_or(1.0);
        for i in (rank + 1)..a.len() {
            let (Some(row), Some(rhs), Some(sz)) = (a.get_mut(i), b.get_mut(i), size.get_mut(i)) else { continue };
            let f = row.get(col).copied().unwrap_or(0.0) / pivot;
            if f == 0.0 {
                continue;
            }
            row.iter_mut().zip(&pivot_row).for_each(|(c, p)| *c -= f * p);
            *rhs -= f * pivot_b;
            *sz += f.abs() * pivot_size;
        }
        pivots.push((rank, col));
        rank += 1;
    }
    // A row left with no coefficient must have a zero right side.
    let contradicts = b.iter().zip(&size).skip(rank).any(|(v, sz)| v.abs() > 1e-9 * sz.max(f64::MIN_POSITIVE) && v.abs() > 0.0);
    if contradicts {
        return Elimination::Inconsistent;
    }
    if rank < n {
        return Elimination::Dependent;
    }
    let mut x = vec![0.0; n];
    for &(i, col) in pivots.iter().rev() {
        let Some(row) = a.get(i) else { return Elimination::Inconsistent };
        let known: f64 = row.iter().zip(&x).enumerate().filter(|(k, _)| *k != col).map(|(_, (c, v))| c * v).sum();
        let pivot = row.get(col).copied().unwrap_or(1.0);
        if let Some(v) = x.get_mut(col) {
            *v = (b.get(i).copied().unwrap_or(0.0) - known) / pivot;
        }
    }
    let x: Vec<f64> = x.iter().zip(&scale).map(|(v, s)| v / s).collect();
    if x.iter().all(|v| v.is_finite()) { Elimination::Unique(x) } else { Elimination::Inconsistent }
}

/// The search for the unknowns' dimensions ([`System::infer_dims`]).
struct DimSearch<'s, 'a> {
    system: &'s System<'a>,
    tries: Cell<usize>,
    last: RefCell<Option<CalcError>>,
    candidates: Vec<Dim>,
}

impl DimSearch<'_, '_> {
    /// Dimensions for the unknowns from `dims` (some given): what the equations settle, then
    /// for the first one left each candidate in turn. `None` when no choice passes the check.
    fn search(&self, mut dims: Vec<Option<Dim>>, depth: usize) -> Result<Option<Vec<Dim>>, CalcError> {
        self.propagate(&mut dims);
        let Some(j) = dims.iter().position(Option::is_none) else {
            let full: Vec<Dim> = dims.iter().map(|d| d.unwrap_or(Dim::NONE)).collect();
            return match self.system.check_dims(&full) {
                Ok(()) => Ok(Some(full)),
                Err(e) if fatal(&e) => Err(e),
                Err(e) => {
                    *self.last.borrow_mut() = Some(e);
                    Ok(None)
                }
            };
        };
        if depth >= MAX_SYSTEM {
            return Ok(None);
        }
        for &c in &self.candidates {
            if self.tries.get() >= MAX_DIM_TRIES {
                break;
            }
            self.tries.set(self.tries.get() + 1);
            let mut next = dims.clone();
            if let Some(d) = next.get_mut(j) {
                *d = Some(c);
            }
            if let Some(found) = self.search(next, depth + 1)? {
                return Ok(Some(found));
            }
        }
        Ok(None)
    }

    /// Settles what the equations say about the dimensions in `dims`: the sides of an equation
    /// and the terms of a sum have one dimension, a product's factors divide it, and so on,
    /// until nothing changes.
    fn propagate(&self, dims: &mut [Option<Dim>]) {
        for _ in 0..=dims.len() {
            let mut changed = false;
            for (l, r) in self.system.equations {
                let (tl, tr) = (self.system.known(r, dims), self.system.known(l, dims));
                changed |= self.walk(l, tl, dims, 0);
                changed |= self.walk(r, tr, dims, 0);
            }
            if !changed {
                break;
            }
        }
    }

    /// Gives the unknowns in `e` the dimensions that make `e` of dimension `target`, where that
    /// can be told; true when one was given.
    fn walk(&self, e: &Expr, target: Option<Dim>, dims: &mut [Option<Dim>], depth: usize) -> bool {
        if depth > crate::MAX_DEPTH {
            return false;
        }
        let s = self.system;
        let next = depth + 1;
        match e {
            Expr::Name(n) => match (target, s.index(n)) {
                (Some(t), Some(j)) => match dims.get_mut(j) {
                    Some(d @ None) => {
                        *d = Some(t);
                        true
                    }
                    _ => false,
                },
                _ => false,
            },
            Expr::Neg(a) => self.walk(a, target, dims, next),
            Expr::Bin(BinOp::Add | BinOp::Sub, a, b) => {
                let t = target.or_else(|| s.known(a, dims)).or_else(|| s.known(b, dims));
                let x = self.walk(a, t, dims, next);
                let y = self.walk(b, t, dims, next);
                x || y
            }
            Expr::Bin(BinOp::Mul, a, b) => {
                let (da, db) = (s.known(a, dims), s.known(b, dims));
                let ta = target.zip(db).and_then(|(t, d)| t.try_div(d).ok());
                let tb = target.zip(da).and_then(|(t, d)| t.try_div(d).ok());
                let x = self.walk(a, ta, dims, next);
                let y = self.walk(b, tb, dims, next);
                x || y
            }
            Expr::Bin(BinOp::Div, a, b) => {
                let (da, db) = (s.known(a, dims), s.known(b, dims));
                let ta = target.zip(db).and_then(|(t, d)| t.try_mul(d).ok());
                let tb = target.zip(da).and_then(|(t, d)| d.try_div(t).ok());
                let x = self.walk(a, ta, dims, next);
                let y = self.walk(b, tb, dims, next);
                x || y
            }
            Expr::Bin(BinOp::Pow, base, exp) => {
                let p = s.plain(exp, dims).filter(|p| *p != 0.0 && p.is_finite());
                let tb = target
                    .zip(p)
                    .and_then(|(t, p)| if p.fract() == 0.0 && p.abs() <= 127.0 { t.try_root(p as i64).ok() } else { t.try_pow(1.0 / p).ok() });
                let x = self.walk(base, tb, dims, next);
                let y = self.walk(exp, Some(Dim::NONE), dims, next);
                x || y
            }
            Expr::Call(Func::Sqrt, args) => self.each(args, target.and_then(|t| t.try_pow(2.0).ok()), dims, next),
            Expr::Call(Func::Cbrt, args) => self.each(args, target.and_then(|t| t.try_pow(3.0).ok()), dims, next),
            Expr::Call(Func::Abs | Func::Min | Func::Max | Func::Atan2, args) => {
                let same = args.iter().find_map(|a| s.known(a, dims));
                let t = if matches!(e, Expr::Call(Func::Atan2, _)) { same } else { target.or(same) };
                self.each(args, t, dims, next)
            }
            Expr::Call(f, args) if plain_argument(*f) => self.each(args, Some(Dim::NONE), dims, next),
            Expr::Call(_, args) | Expr::Apply(_, args) => self.each(args, None, dims, next),
            _ => false,
        }
    }

    /// [`Self::walk`] over each of `args` with one `target`.
    fn each(&self, args: &[Expr], target: Option<Dim>, dims: &mut [Option<Dim>], depth: usize) -> bool {
        let mut changed = false;
        for a in args {
            changed |= self.walk(a, target, dims, depth);
        }
        changed
    }
}

/// True for a function whose arguments are plain numbers (or angles): `sin`, `exp`, `ln`…
fn plain_argument(f: Func) -> bool {
    matches!(
        f,
        Func::Exp
            | Func::Ln
            | Func::Log
            | Func::Log2
            | Func::Sin
            | Func::Cos
            | Func::Tan
            | Func::Csc
            | Func::Sec
            | Func::Cot
            | Func::Asin
            | Func::Acos
            | Func::Atan
            | Func::Acsc
            | Func::Asec
            | Func::Acot
            | Func::Sinh
            | Func::Cosh
            | Func::Tanh
            | Func::Csch
            | Func::Sech
            | Func::Coth
            | Func::Asinh
            | Func::Acosh
            | Func::Atanh
            | Func::Acsch
            | Func::Asech
            | Func::Acoth
    )
}

impl crate::Worksheet {
    /// The earlier statements the last [`eval_statement`](crate::Worksheet::eval_statement)
    /// changed, by index (the first statement evaluated is 0), with their new outcome: the
    /// equations of a system it completed (solved, or failed with its error). The caller puts
    /// them in place of what it holds for those statements.
    pub fn revisions(&self) -> &[(usize, crate::RegionResult)] {
        &self.revised
    }

    /// Ends the worksheet's equations: those still waiting for the ones to complete their system,
    /// by index, with their outcome now that no more will come (underdetermined, left as
    /// written).
    pub fn finish(&mut self) -> Vec<(usize, crate::RegionResult)> {
        std::mem::take(&mut self.pending)
            .into_iter()
            .map(|p| {
                let result = crate::RegionResult {
                    error: Some(CalcError::Underdetermined(p.unknowns)),
                    display: p.display,
                    ..crate::RegionResult::not_calc()
                };
                (p.index, result)
            })
            .collect()
    }
}
