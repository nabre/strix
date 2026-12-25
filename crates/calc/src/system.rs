//! Systems of equations across regions (`docs/calc.md`, Systems).
//!
//! An equation with several unknowns (`x + y = 10 m`) waits in the worksheet until the
//! equations that follow make as many as the unknowns they share ([`plan`]); then they are
//! solved together ([`solve`]). Each equation keeps the values its parameters had where it was
//! written ([`capture`]). The dimension of each unknown is deduced from the equations, a linear
//! system (its coefficients read from the expressions) is solved by elimination and found
//! inconsistent or dependent when it is, any other by damped Newton steps from a bounded set of
//! starting points. Every limit is a constant here; past one the answer is an error, never a
//! panic or an endless loop.

use std::cell::{Cell, RefCell};

use crate::CalcError;
use crate::eval::{Ctx, DomainConstraint, Names, Scope, Value};
use crate::parser::{BinOp, Expr, Func, Nary};
use crate::quantity::{Dim, Quantity, finite};
use crate::solve::{count, free_names};

/// Most equations, and most unknowns, in one system.
pub(crate) const MAX_SYSTEM: usize = 8;

/// Most equations waiting in one worksheet; past it an equation with several unknowns that
/// would have to wait is left as written (underdetermined).
pub(crate) const MAX_PENDING: usize = 64;

/// Most damped Newton iterations from one starting point.
pub(crate) const MAX_NEWTON_ITERATIONS: usize = 60;

/// Most starting points tried for a nonlinear system.
pub(crate) const MAX_STARTS: usize = 24;

/// Most nodes of an equation once the calls of its user functions are opened.
pub(crate) const MAX_OPENED: usize = 4096;

/// Deepest nesting of user function calls opened in an equation.
const MAX_OPEN_DEPTH: usize = 8;

/// Most nodes read while telling whether a system is linear (sums are read term by term).
const MAX_AFFINE_WORK: usize = 100_000;

/// Most terms of a sum read term by term while telling whether a system is linear.
const MAX_SUM_TERMS: usize = 1000;

/// Most dimensions tried for the unknowns whose dimension the equations don't settle.
const MAX_DIM_TRIES: usize = 256;

/// Most times a Newton step is shortened (its damping raised) before the start is given up.
const MAX_DAMPING: usize = 30;

/// Relative size under which a residual counts as zero: the system is solved.
const SOLVED: f64 = 1e-10;

/// Relative size under which an eliminated coefficient counts as zero.
const PIVOT: f64 = 1e-10;

/// Largest Newton step still to take at a polished solution, beside the unknowns' size, for the
/// solution to count as pinned down: at a regular root it is at rounding level (10⁻¹¹ for a
/// Jacobian of determinant 10⁻⁵), at a double root about 10⁻⁸ (Newton only halves the error each
/// step, until the residual reaches rounding).
const PRECISE: f64 = 1e-9;

/// Most undamped Newton steps polishing a solution before its regularity is judged.
const MAX_POLISH: usize = 12;

/// The smallest step, beside an unknown's size, read at the edge of the equations' domain
/// ([`System::edge_sensitivities`]).
const EDGE_STEP: f64 = 1e-7;

/// Relative size under which an entry of the sensitivities read at the edge of the equations'
/// domain counts as zero.
const EDGE_RANK: f64 = 1e-6;

/// Most evaluations finding one step at the edge of the equations' domain.
const MAX_EDGE_SEARCH: usize = 64;

/// The second step read at the edge of the equations' domain, beside the smallest: how the
/// change grows from one to the other tells a slope that goes to zero or to infinity.
const EDGE_RATIO: f64 = 16.0;

/// How far above 1 (a finite slope) the growth of a change with the step may be for the slope
/// still to count: `√h` grows as 0.5, `h·√h` as 1.5 (a slope that goes to zero).
const EDGE_GROWTH: f64 = 0.25;

/// An equation of a system: its sides, with the calls of user functions opened, and the values
/// of the parameters it read where it was written.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Equation {
    /// The left side.
    pub lhs: Expr,
    /// The right side.
    pub rhs: Expr,
    /// The parameters it reads, with the values they had where it was written.
    pub known: Vec<(String, Value)>,
}

impl Equation {
    /// True when it captured parameter `name`.
    pub(crate) fn knows(&self, name: &str) -> bool {
        self.known.iter().any(|(n, _)| n == name)
    }
}

/// `lhs = rhs` as an equation of a system: the calls of user functions opened (at most
/// [`MAX_OPENED`] nodes, else [`CalcError::TooMuchWork`]) and the values of its parameters kept,
/// so a later redefinition does not change it.
pub(crate) fn capture(lhs: &Expr, rhs: &Expr, scope: &Scope) -> Result<Equation, CalcError> {
    let mut budget = MAX_OPENED;
    let lhs = open(lhs, scope, 0, &mut budget)?;
    let rhs = open(rhs, scope, 0, &mut budget)?;
    let mut names = Vec::new();
    free_names(&lhs, &mut names);
    free_names(&rhs, &mut names);
    let mut known: Vec<(String, Value)> = Vec::new();
    for n in names {
        for (name, value) in reads_of(&n, scope) {
            if !known.iter().any(|(k, _)| *k == name) {
                known.push((name, value));
            }
        }
    }
    Ok(Equation { lhs, rhs, known })
}

/// The parameters name `n` reads, as the evaluation resolves it: the parameter of that name,
/// else an element of a vector by its subscript. An element the subscript already settles
/// (`r_1`, `r_k` with `k` a parameter) is kept under the name as written, worth that element, so
/// a later parameter of that very name (`r_1 := 9`) does not change it; one subscripted by a
/// sum's variable keeps the vector.
fn reads_of(n: &str, scope: &Scope) -> Vec<(String, Value)> {
    if let Some(v) = scope.get(n) {
        return vec![(n.to_string(), v.clone())];
    }
    let Some((base, index)) = n.split_once('_') else { return Vec::new() };
    let Some(vector @ Value::Vector(_)) = scope.get(base) else { return Vec::new() };
    if let Ok(element) = Ctx::new(scope, Names::Worksheet, Vec::new()).eval(&Expr::Name(n.to_string())) {
        return vec![(n.to_string(), element)];
    }
    let mut out = vec![(base.to_string(), vector.clone())];
    if let Some(i) = scope.get(index) {
        out.push((index.to_string(), i.clone()));
    }
    out
}

/// Takes `n` nodes from `budget`.
fn charge(budget: &mut usize, n: usize) -> Result<(), CalcError> {
    *budget = budget.checked_sub(n).ok_or(CalcError::TooMuchWork)?;
    Ok(())
}

/// `e` with each call of a user function replaced by the function's body, its parameters by the
/// arguments (calls nested deeper than [`MAX_OPEN_DEPTH`] stay calls). Every node built is
/// taken from `budget` before it is built.
pub(crate) fn open(e: &Expr, scope: &Scope, depth: usize, budget: &mut usize) -> Result<Expr, CalcError> {
    charge(budget, 1)?;
    let mut go = |a: &Expr| open(a, scope, depth, budget);
    Ok(match e {
        Expr::Apply(name, args) => {
            let args = args.iter().map(&mut go).collect::<Result<Vec<_>, _>>()?;
            match scope.function(name) {
                Some(f) if f.params.len() == args.len() && depth < MAX_OPEN_DEPTH => {
                    let pairs: Vec<(&str, &Expr)> = f.params.iter().map(String::as_str).zip(args.iter()).collect();
                    let body = substitute(&f.body, &pairs, scope, budget)?;
                    open(&body, scope, depth + 1, budget)?
                }
                _ => Expr::Apply(name.clone(), args),
            }
        }
        Expr::Neg(a) => Expr::Neg(Box::new(go(a)?)),
        Expr::Bin(op, a, b) => Expr::Bin(*op, Box::new(go(a)?), Box::new(go(b)?)),
        Expr::Call(f, args) => Expr::Call(*f, args.iter().map(&mut go).collect::<Result<_, _>>()?),
        Expr::Vector(items) => Expr::Vector(items.iter().map(&mut go).collect::<Result<_, _>>()?),
        Expr::Index(a, b) => Expr::Index(Box::new(go(a)?), Box::new(go(b)?)),
        Expr::Range(a, b) => Expr::Range(Box::new(go(a)?), Box::new(go(b)?)),
        Expr::Nary(n) => Expr::Nary(Nary {
            op: n.op,
            var: n.var.clone(),
            from: n.from.as_deref().map(&mut go).transpose()?.map(Box::new),
            to: n.to.as_deref().map(&mut go).transpose()?.map(Box::new),
            body: Box::new(go(&n.body)?),
        }),
        Expr::Num(_) | Expr::Name(_) | Expr::Unit(_) => e.clone(),
    })
}

/// The number of nodes of `e`.
fn size(e: &Expr) -> usize {
    let mut n = 0usize;
    let mut stack = vec![e];
    while let Some(e) = stack.pop() {
        n = n.saturating_add(1);
        match e {
            Expr::Num(_) | Expr::Name(_) | Expr::Unit(_) => {}
            Expr::Neg(a) => stack.push(a),
            Expr::Bin(_, a, b) | Expr::Index(a, b) | Expr::Range(a, b) => {
                stack.push(a);
                stack.push(b);
            }
            Expr::Call(_, args) | Expr::Apply(_, args) | Expr::Vector(args) => stack.extend(args.iter()),
            Expr::Nary(nary) => {
                stack.extend([&nary.from, &nary.to].into_iter().flatten().map(|b| &**b));
                stack.push(&nary.body);
            }
        }
    }
    n
}

/// `body` with each parameter of `pairs` replaced by its argument. A sum's own variable shadows
/// a parameter of its name, and is renamed first when an argument reads a name it would capture
/// (`f(t) = ∑_(j=1)^2▒t` called as `f(j)`). Every node built is taken from `budget` first.
fn substitute(body: &Expr, pairs: &[(&str, &Expr)], scope: &Scope, budget: &mut usize) -> Result<Expr, CalcError> {
    if let Expr::Name(n) = body
        && let Some((_, arg)) = pairs.iter().find(|(p, _)| p == n)
    {
        charge(budget, size(arg))?;
        return Ok((*arg).clone());
    }
    charge(budget, 1)?;
    let mut go = |a: &Expr| substitute(a, pairs, scope, budget);
    Ok(match body {
        Expr::Neg(a) => Expr::Neg(Box::new(go(a)?)),
        Expr::Bin(op, a, b) => Expr::Bin(*op, Box::new(go(a)?), Box::new(go(b)?)),
        Expr::Call(f, items) => Expr::Call(*f, items.iter().map(&mut go).collect::<Result<_, _>>()?),
        Expr::Apply(name, items) => Expr::Apply(name.clone(), items.iter().map(&mut go).collect::<Result<_, _>>()?),
        Expr::Vector(items) => Expr::Vector(items.iter().map(&mut go).collect::<Result<_, _>>()?),
        Expr::Index(a, b) => Expr::Index(Box::new(go(a)?), Box::new(go(b)?)),
        Expr::Range(a, b) => Expr::Range(Box::new(go(a)?), Box::new(go(b)?)),
        Expr::Nary(n) => {
            let from = n.from.as_deref().map(&mut go).transpose()?.map(Box::new);
            let to = n.to.as_deref().map(&mut go).transpose()?.map(Box::new);
            let inner: Vec<(&str, &Expr)> = pairs.iter().copied().filter(|(p, _)| n.var.as_deref() != Some(*p)).collect();
            let (var, operand) = match &n.var {
                Some(v) if inner.iter().any(|(_, a)| reads_name(a, v)) => {
                    let fresh = fresh_name(v, &n.body, &inner);
                    (Some(fresh.clone()), rename_bound(&n.body, v, &fresh, scope, budget)?)
                }
                _ => (n.var.clone(), (*n.body).clone()),
            };
            let operand = substitute(&operand, &inner, scope, budget)?;
            Expr::Nary(Nary { op: n.op, var, from, to, body: Box::new(operand) })
        }
        Expr::Num(_) | Expr::Name(_) | Expr::Unit(_) => body.clone(),
    })
}

/// True when `e` reads name `v`, alone or as the subscript of an element (`x_v`).
fn reads_name(e: &Expr, v: &str) -> bool {
    let mut names = Vec::new();
    free_names(e, &mut names);
    names.iter().any(|n| n == v || n.split_once('_').is_some_and(|(_, i)| i == v))
}

/// Every name written in `e`, free or bound (the variables of its sums too), and the subscripts
/// of its names.
fn all_names(e: &Expr, out: &mut Vec<String>) {
    let mut stack = vec![e];
    let push = |n: &str, out: &mut Vec<String>| {
        if !out.iter().any(|o| o == n) {
            out.push(n.to_string());
        }
    };
    while let Some(e) = stack.pop() {
        match e {
            Expr::Name(n) => {
                push(n, out);
                if let Some((_, i)) = n.split_once('_') {
                    push(i, out);
                }
            }
            Expr::Num(_) | Expr::Unit(_) => {}
            Expr::Neg(a) => stack.push(a),
            Expr::Bin(_, a, b) | Expr::Index(a, b) | Expr::Range(a, b) => {
                stack.push(a);
                stack.push(b);
            }
            Expr::Call(_, args) | Expr::Apply(_, args) | Expr::Vector(args) => stack.extend(args.iter()),
            Expr::Nary(nary) => {
                if let Some(v) = &nary.var {
                    push(v, out);
                }
                stack.extend([&nary.from, &nary.to].into_iter().flatten().map(|b| &**b));
                stack.push(&nary.body);
            }
        }
    }
}

/// A name for a sum's variable `v` written nowhere in its operand `body` nor in the arguments of
/// `pairs`, free or bound: `v` with primes.
fn fresh_name(v: &str, body: &Expr, pairs: &[(&str, &Expr)]) -> String {
    let mut taken = Vec::new();
    all_names(body, &mut taken);
    for (_, a) in pairs {
        all_names(a, &mut taken);
    }
    let mut name = format!("{v}′");
    // Each try adds a prime: past as many tries as names taken, the name is new.
    for _ in 0..=taken.len() {
        if !taken.contains(&name) {
            break;
        }
        name.push('′');
    }
    name
}

/// `e` with the variable `old` of the sum it belongs to called `new` (its elements `x_old` too,
/// unless a parameter of that name is what the evaluation reads), up to a sum that binds `old`
/// again. Every node built is taken from `budget` first.
fn rename_bound(e: &Expr, old: &str, new: &str, scope: &Scope, budget: &mut usize) -> Result<Expr, CalcError> {
    charge(budget, 1)?;
    let mut go = |a: &Expr| rename_bound(a, old, new, scope, budget);
    Ok(match e {
        Expr::Name(n) if n == old => Expr::Name(new.to_string()),
        Expr::Name(n) => match n.split_once('_') {
            Some((base, i)) if i == old && scope.get(n).is_none() => Expr::Name(format!("{base}_{new}")),
            _ => e.clone(),
        },
        Expr::Neg(a) => Expr::Neg(Box::new(go(a)?)),
        Expr::Bin(op, a, b) => Expr::Bin(*op, Box::new(go(a)?), Box::new(go(b)?)),
        Expr::Call(f, items) => Expr::Call(*f, items.iter().map(&mut go).collect::<Result<_, _>>()?),
        Expr::Apply(name, items) => Expr::Apply(name.clone(), items.iter().map(&mut go).collect::<Result<_, _>>()?),
        Expr::Vector(items) => Expr::Vector(items.iter().map(&mut go).collect::<Result<_, _>>()?),
        Expr::Index(a, b) => Expr::Index(Box::new(go(a)?), Box::new(go(b)?)),
        Expr::Range(a, b) => Expr::Range(Box::new(go(a)?), Box::new(go(b)?)),
        Expr::Nary(n) => {
            let from = n.from.as_deref().map(&mut go).transpose()?.map(Box::new);
            let to = n.to.as_deref().map(&mut go).transpose()?.map(Box::new);
            let body = if n.var.as_deref() == Some(old) { (*n.body).clone() } else { go(&n.body)? };
            Expr::Nary(Nary { op: n.op, var: n.var.clone(), from, to, body: Box::new(body) })
        }
        Expr::Num(_) | Expr::Unit(_) => e.clone(),
    })
}

/// An equation waiting for the ones that complete its system.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Pending {
    /// Its statement's index in the worksheet (see `Worksheet::revisions`).
    pub index: usize,
    /// The equation, as it was written.
    pub equation: Equation,
    /// The conditions written after it (`; x > 0`).
    pub constraints: Vec<DomainConstraint>,
    /// Its unknowns when it was written.
    pub unknowns: Vec<String>,
    /// Its text when a stale result after `⇒` was cleared from it.
    pub display: Option<String>,
    /// It holds a datum (a number, a unit, a parameter): a system of relations of names alone
    /// (`x = y`) is never solved.
    pub data: bool,
}

/// What to do with a new equation of a system ([`plan`]).
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Plan {
    /// Wait: its system has fewer equations than unknowns.
    Wait {
        /// The waiting equations of the system, in document order.
        members: Vec<usize>,
        /// The system's unknowns so far.
        unknowns: Vec<String>,
    },
    /// Solve it with the waiting equations `members` (indices into the waiting list).
    Solve {
        /// The waiting equations of the system, in document order.
        members: Vec<usize>,
        /// The system's unknowns, in document order.
        unknowns: Vec<String>,
    },
    /// Its system would be larger than [`MAX_SYSTEM`].
    TooLarge {
        /// The waiting equations of the system.
        members: Vec<usize>,
    },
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
        Plan::TooLarge { members }
    } else if equations < unknowns.len() {
        Plan::Wait { members, unknowns }
    } else {
        Plan::Solve { members, unknowns }
    }
}

/// True when `e` holds a datum: a number, a unit or a parameter (`defined`). An equation of
/// names alone (`x = y`, `a = b + c`) is a relation written out: it joins a system only when it
/// shares an unknown with equations already waiting.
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

/// Checks a system that is still waiting (fewer equations than `unknowns`): when it is linear
/// and its equations already contradict each other (`x + y + z = 1`, `x + y + z = 2`), that is
/// [`CalcError::Inconsistent`].
pub(crate) fn check_waiting(equations: &[&Equation], unknowns: &[String], scope: &Scope) -> Result<(), CalcError> {
    let system = System::new(equations, unknowns, scope);
    match system.affine()?.map(|(a, b)| eliminate(a, b, unknowns.len())) {
        Some(Elimination::Inconsistent) => Err(CalcError::Inconsistent(unknowns.to_vec())),
        _ => Ok(()),
    }
}

/// Solves `equations` together for `unknowns`, with the parameters of `scope` (and those each
/// equation captured) and the conditions `constraints` on the unknowns (`x > 0`). Errors:
/// [`CalcError::Inconsistent`], [`CalcError::Dependent`] (equations that are not independent, or
/// a nonlinear system singular at its solution: one more may complete it),
/// [`CalcError::Overdetermined`] (more equations than unknowns), [`CalcError::NoSystemSolution`],
/// [`CalcError::SystemTooLarge`], or what evaluating the equations gives.
pub(crate) fn solve(equations: &[&Equation], unknowns: &[String], scope: &Scope, constraints: &[DomainConstraint]) -> Result<Solved, CalcError> {
    if unknowns.len() > MAX_SYSTEM || equations.len() > MAX_SYSTEM {
        return Err(CalcError::SystemTooLarge { limit: MAX_SYSTEM });
    }
    if unknowns.is_empty() || equations.len() < unknowns.len() {
        return Err(CalcError::NoSystemSolution(unknowns.to_vec()));
    }
    let mut system = System::new(equations, unknowns, scope);
    system.dims = system.infer_dims()?;
    let affine = system.affine()?;
    if equations.len() > unknowns.len() {
        if let Some((a, b)) = affine
            && eliminate(a, b, unknowns.len()) == Elimination::Inconsistent
        {
            return Err(CalcError::Inconsistent(unknowns.to_vec()));
        }
        return Err(CalcError::Overdetermined { unknowns: unknowns.to_vec(), equations: equations.len() });
    }
    let scales = system.scales();
    let linear = match affine {
        Some((a, b)) => system.solve_linear(a, b, constraints)?,
        None => None,
    };
    let (values, numeric) = match linear {
        Some(u) => (u, false),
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

/// An affine expression of the unknowns: `coeffs · u + constant`, in SI units.
struct Affine {
    coeffs: Vec<f64>,
    constant: f64,
}

impl Affine {
    fn constant(n: usize, constant: f64) -> Affine {
        Affine { coeffs: vec![0.0; n], constant }
    }

    fn is_constant(&self) -> bool {
        self.coeffs.iter().all(|c| *c == 0.0)
    }

    fn combine(self, other: Affine, sign: f64) -> Affine {
        Affine { coeffs: self.coeffs.iter().zip(&other.coeffs).map(|(a, b)| a + sign * b).collect(), constant: self.constant + sign * other.constant }
    }

    fn scaled(self, k: f64) -> Affine {
        Affine { coeffs: self.coeffs.iter().map(|c| c * k).collect(), constant: self.constant * k }
    }
}

/// An exponent vector of the unknowns' dimensions: `Σ coeffs_j·dim_j + constant`.
#[derive(Clone)]
struct DimTerm {
    coeffs: Vec<f64>,
    constant: [f64; 7],
}

impl DimTerm {
    fn of(n: usize, d: Dim) -> DimTerm {
        DimTerm { coeffs: vec![0.0; n], constant: d.exponents().map(f64::from) }
    }

    fn unknown(n: usize, j: usize) -> DimTerm {
        let mut coeffs = vec![0.0; n];
        if let Some(c) = coeffs.get_mut(j) {
            *c = 1.0;
        }
        DimTerm { coeffs, constant: [0.0; 7] }
    }

    fn combine(&self, other: &DimTerm, sign: f64) -> DimTerm {
        let mut constant = self.constant;
        constant.iter_mut().zip(other.constant).for_each(|(a, b)| *a += sign * b);
        DimTerm { coeffs: self.coeffs.iter().zip(&other.coeffs).map(|(a, b)| a + sign * b).collect(), constant }
    }

    fn scaled(&self, k: f64) -> DimTerm {
        DimTerm { coeffs: self.coeffs.iter().map(|c| c * k).collect(), constant: self.constant.map(|c| c * k) }
    }
}

/// A system being solved: its equations, unknowns and their dimensions, and the work spent
/// (one [`MAX_STEPS`](crate::MAX_STEPS) budget for the whole solve).
struct System<'a> {
    equations: &'a [&'a Equation],
    unknowns: &'a [String],
    scope: &'a Scope,
    /// For each equation, the values it captured that differ from the scope's now.
    overrides: Vec<Vec<(String, Value)>>,
    dims: Vec<Dim>,
    spent: Cell<usize>,
}

impl<'a> System<'a> {
    fn new(equations: &'a [&'a Equation], unknowns: &'a [String], scope: &'a Scope) -> Self {
        let overrides = equations.iter().map(|e| e.known.iter().filter(|(n, v)| scope.get(n) != Some(v)).cloned().collect()).collect();
        System { equations, unknowns, scope, overrides, dims: vec![Dim::NONE; unknowns.len()], spent: Cell::new(0) }
    }

    /// `e`, of equation `k`, evaluated with the unknowns given `locals`; the values the equation
    /// captured win (the evaluation reads the last local of a name: a name the equation read is
    /// never one of its unknowns).
    fn eval(&self, k: usize, e: &Expr, mut locals: Vec<(String, Value)>) -> Result<Value, CalcError> {
        if let Some(o) = self.overrides.get(k) {
            locals.extend(o.iter().cloned());
        }
        let mut ctx = Ctx::new(self.scope, Names::Worksheet, locals).with_steps(self.spent.get());
        let value = ctx.eval(e);
        self.spent.set(ctx.steps());
        value
    }

    /// `e`, of equation `k`, evaluated with the variables of the sums around it `bound`: they win
    /// over the values the equation captured, as a sum's variable does in the evaluation.
    fn eval_bound(&self, k: usize, e: &Expr, bound: &[(String, Value)]) -> Result<Value, CalcError> {
        let mut locals = self.overrides.get(k).cloned().unwrap_or_default();
        locals.extend(bound.iter().cloned());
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
            .enumerate()
            .map(|(k, eq)| {
                let a = self.eval(k, &eq.lhs, locals.clone())?.expect_scalar()?;
                let b = self.eval(k, &eq.rhs, locals.clone())?.expect_scalar()?;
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

    /// True when `e`, of equation `k`, reads one of the unknowns marked in `open` (all of them
    /// with `None`); a name the equation captured is not one of its unknowns.
    fn reads(&self, k: usize, e: &Expr, open: Option<&[Option<Dim>]>) -> bool {
        self.unknowns
            .iter()
            .enumerate()
            .any(|(j, n)| open.is_none_or(|o| o.get(j).is_some_and(Option::is_none)) && !self.captured(k, n) && count(e, n) > 0)
    }

    /// True when equation `k` captured the value of `name`.
    fn captured(&self, k: usize, name: &str) -> bool {
        self.equations.get(k).is_some_and(|eq| eq.knows(name))
    }

    /// The index of `name` when it is an unknown of equation `k`.
    fn unknown(&self, k: usize, name: &str) -> Option<usize> {
        self.index(name).filter(|_| !self.captured(k, name))
    }

    /// The value of `e` (of equation `k`) when it reads no unknown without a dimension in
    /// `dims` (those with one are given a sample value of it); `None` otherwise or when it fails.
    fn closed(&self, k: usize, e: &Expr, dims: &[Option<Dim>]) -> Option<Value> {
        if self.reads(k, e, Some(dims)) {
            return None;
        }
        [1.37, 0.73].into_iter().find_map(|sample| {
            let locals =
                self.unknowns.iter().zip(dims).filter_map(|(n, d)| d.map(|d| (n.clone(), Value::Scalar(Quantity::new(sample, d))))).collect();
            self.eval(k, e, locals).ok()
        })
    }

    /// The dimension of `e` (see [`Self::closed`]).
    fn known(&self, k: usize, e: &Expr, dims: &[Option<Dim>]) -> Option<Dim> {
        self.closed(k, e, dims).map(|v| v.dim())
    }

    /// The plain number `e` is worth (see [`Self::closed`]).
    fn plain(&self, k: usize, e: &Expr, dims: &[Option<Dim>]) -> Option<f64> {
        self.closed(k, e, dims).and_then(|v| v.scalar()).filter(|q| q.dim.is_dimensionless()).map(|q| q.value)
    }

    /// The index of unknown `name`.
    fn index(&self, name: &str) -> Option<usize> {
        self.unknowns.iter().position(|n| n == name)
    }

    /// The system as `a·u = b` when every equation is affine in the unknowns, its coefficients
    /// read from the expressions (exact: a large constant term does not swallow them).
    fn affine(&self) -> Result<Option<(Vec<Vec<f64>>, Vec<f64>)>, CalcError> {
        let (mut a, mut b) = (Vec::new(), Vec::new());
        let work = Cell::new(0usize);
        for (k, eq) in self.equations.iter().enumerate() {
            let (Some(l), Some(r)) = (self.affine_of(k, &eq.lhs, &[], &work, 0)?, self.affine_of(k, &eq.rhs, &[], &work, 0)?) else {
                return Ok(None);
            };
            let row = l.combine(r, -1.0);
            if !row.constant.is_finite() || row.coeffs.iter().any(|c| !c.is_finite()) {
                return Ok(None);
            }
            a.push(row.coeffs);
            b.push(-row.constant);
        }
        Ok(Some((a, b)))
    }

    /// `e` (of equation `k`, with the variables of the sums around it `bound`) as an affine
    /// expression of the unknowns, or `None` when it is not or when reading it takes more than
    /// [`MAX_AFFINE_WORK`] nodes. A sum with constant whole limits (`∑_(i=1)^2▒x`) is the sum of
    /// its terms.
    fn affine_of(&self, k: usize, e: &Expr, bound: &[(String, Value)], work: &Cell<usize>, depth: usize) -> Result<Option<Affine>, CalcError> {
        let n = self.unknowns.len();
        work.set(work.get().saturating_add(1));
        if depth > crate::MAX_DEPTH || work.get() > MAX_AFFINE_WORK {
            return Ok(None);
        }
        if !self.reads(k, e, None) {
            return match self.eval_bound(k, e, bound).and_then(|v| v.expect_scalar()) {
                Ok(q) => Ok(Some(Affine::constant(n, q.value))),
                Err(err) if fatal(&err) => Err(err),
                Err(_) => Ok(None),
            };
        }
        let next = depth + 1;
        let go = |a: &Expr| self.affine_of(k, a, bound, work, next);
        Ok(match e {
            Expr::Name(name) if !bound.iter().any(|(b, _)| b == name) => self.unknown(k, name).map(|j| {
                let mut a = Affine::constant(n, 0.0);
                if let Some(c) = a.coeffs.get_mut(j) {
                    *c = 1.0;
                }
                a
            }),
            Expr::Neg(a) => go(a)?.map(|a| a.scaled(-1.0)),
            Expr::Bin(op @ (BinOp::Add | BinOp::Sub), a, b) => {
                let sign = if *op == BinOp::Add { 1.0 } else { -1.0 };
                match (go(a)?, go(b)?) {
                    (Some(a), Some(b)) => Some(a.combine(b, sign)),
                    _ => None,
                }
            }
            Expr::Bin(BinOp::Mul, a, b) => match (go(a)?, go(b)?) {
                (Some(a), Some(b)) if a.is_constant() => Some(b.scaled(a.constant)),
                (Some(a), Some(b)) if b.is_constant() => Some(a.scaled(b.constant)),
                _ => None,
            },
            Expr::Bin(BinOp::Div, a, b) => match (go(a)?, go(b)?) {
                (Some(a), Some(b)) if b.is_constant() && b.constant != 0.0 => Some(a.scaled(1.0 / b.constant)),
                _ => None,
            },
            Expr::Bin(BinOp::Pow, a, p) if !self.reads(k, p, None) && self.plain(k, p, &[]) == Some(1.0) => go(a)?,
            Expr::Nary(sum) if sum.op == '∑' => self.affine_sum(k, sum, bound, work, next)?,
            _ => None,
        })
    }

    /// A sum `∑_(i=a)^b▒…` with constant whole limits and an affine operand as the sum of its
    /// terms (at most [`MAX_SUM_TERMS`]); `None` otherwise.
    fn affine_sum(&self, k: usize, sum: &Nary, bound: &[(String, Value)], work: &Cell<usize>, depth: usize) -> Result<Option<Affine>, CalcError> {
        let (Some(var), Some(from), Some(to)) = (&sum.var, &sum.from, &sum.to) else { return Ok(None) };
        if self.unknown(k, var).is_some() || self.reads(k, from, None) || self.reads(k, to, None) {
            return Ok(None);
        }
        let limit = |e: &Expr| {
            self.eval_bound(k, e, bound).ok().and_then(|v| v.scalar()).filter(|q| q.dim.is_dimensionless() && q.value.fract() == 0.0).map(|q| q.value)
        };
        let (Some(lo), Some(hi)) = (limit(from), limit(to)) else { return Ok(None) };
        if hi - lo >= MAX_SUM_TERMS as f64 {
            return Ok(None);
        }
        let mut total = Affine::constant(self.unknowns.len(), 0.0);
        let mut i = lo;
        while i <= hi {
            let mut inner = bound.to_vec();
            inner.push((var.clone(), Value::Scalar(Quantity::number(i))));
            match self.affine_of(k, &sum.body, &inner, work, depth)? {
                Some(term) => total = total.combine(term, 1.0),
                None => return Ok(None),
            }
            i += 1.0;
        }
        Ok(Some(total))
    }

    /// The dimension of each unknown, deduced from the equations: the exponents of the base
    /// dimensions solved as linear equations (the sides of an equation and the terms of a sum
    /// have one dimension, a product adds exponents, a power multiplies them…); where they leave a
    /// choice, the dimensions written in the equations are tried in turn. Each choice is checked
    /// by evaluating the equations.
    fn infer_dims(&self) -> Result<Vec<Dim>, CalcError> {
        let n = self.unknowns.len();
        let mut rows = Vec::new();
        for (k, eq) in self.equations.iter().enumerate() {
            let l = self.dim_term(k, &eq.lhs, &mut rows, 0);
            let r = self.dim_term(k, &eq.rhs, &mut rows, 0);
            if let (Some(l), Some(r)) = (l, r) {
                rows.push(l.combine(&r, -1.0));
            }
        }
        let search = DimSearch { system: self, rows, tries: Cell::new(0), last: RefCell::new(None), candidates: self.candidate_dims() };
        if let Some(dims) = search.linear(Vec::new(), 0)? {
            return Ok(dims);
        }
        // What the exponents could not settle (functions they don't see through): settled one
        // equation at a time.
        match search.search(vec![None; n], 0)? {
            Some(dims) => Ok(dims),
            None => Err(search.last.into_inner().unwrap_or_else(|| CalcError::NoSystemSolution(self.unknowns.to_vec()))),
        }
    }

    /// The exponents of `e`'s dimension (of equation `k`) as a [`DimTerm`]; the conditions met
    /// on the way (terms of a sum alike, arguments of `sin` plain…) are pushed on `rows` as
    /// terms that must be zero. `None` when it can't be told.
    fn dim_term(&self, k: usize, e: &Expr, rows: &mut Vec<DimTerm>, depth: usize) -> Option<DimTerm> {
        let n = self.unknowns.len();
        if depth > crate::MAX_DEPTH {
            return None;
        }
        if !self.reads(k, e, None) {
            return self.known(k, e, &[]).map(|d| DimTerm::of(n, d));
        }
        let next = depth + 1;
        let same = |args: &[&Expr], rows: &mut Vec<DimTerm>| {
            let terms: Vec<Option<DimTerm>> = args.iter().map(|a| self.dim_term(k, a, rows, next)).collect();
            let present: Vec<&DimTerm> = terms.iter().flatten().collect();
            if let Some(first) = present.first() {
                for t in present.iter().skip(1) {
                    rows.push(first.combine(t, -1.0));
                }
            }
            present.first().map(|t| (*t).clone())
        };
        match e {
            Expr::Name(name) => self.unknown(k, name).map(|j| DimTerm::unknown(n, j)),
            Expr::Neg(a) => self.dim_term(k, a, rows, next),
            Expr::Bin(BinOp::Add | BinOp::Sub, a, b) => same(&[&**a, &**b], rows),
            Expr::Bin(op @ (BinOp::Mul | BinOp::Div), a, b) => {
                let (a, b) = (self.dim_term(k, a, rows, next), self.dim_term(k, b, rows, next));
                Some(a?.combine(&b?, if *op == BinOp::Mul { 1.0 } else { -1.0 }))
            }
            Expr::Bin(BinOp::Pow, base, p) => {
                if self.reads(k, p, None) {
                    if let Some(t) = self.dim_term(k, p, rows, next) {
                        rows.push(t);
                    }
                    return None;
                }
                let p = self.plain(k, p, &[]).filter(|p| p.is_finite())?;
                self.dim_term(k, base, rows, next).map(|t| t.scaled(p))
            }
            Expr::Call(Func::Sqrt, args) => same(&args.iter().collect::<Vec<_>>(), rows).map(|t| t.scaled(0.5)),
            Expr::Call(Func::Cbrt, args) => same(&args.iter().collect::<Vec<_>>(), rows).map(|t| t.scaled(1.0 / 3.0)),
            Expr::Call(Func::Abs | Func::Min | Func::Max, args) => same(&args.iter().collect::<Vec<_>>(), rows),
            Expr::Call(Func::Atan2, args) => {
                let _ = same(&args.iter().collect::<Vec<_>>(), rows);
                Some(DimTerm::of(n, Dim::NONE))
            }
            Expr::Call(f, args) if plain_argument(*f) => {
                for a in args {
                    if let Some(t) = self.dim_term(k, a, rows, next) {
                        rows.push(t);
                    }
                }
                Some(DimTerm::of(n, Dim::NONE))
            }
            Expr::Call(_, args) | Expr::Apply(_, args) => {
                for a in args {
                    self.dim_term(k, a, rows, next);
                }
                None
            }
            _ => None,
        }
    }

    /// The dimensions to try for an unknown the equations don't settle: none, then those of the
    /// units and parameters written in them, their inverses, squares and square roots.
    fn candidate_dims(&self) -> Vec<Dim> {
        let mut seen: Vec<Dim> = Vec::new();
        for (k, eq) in self.equations.iter().enumerate() {
            let mut stack: Vec<&Expr> = vec![&eq.lhs, &eq.rhs];
            while let Some(e) = stack.pop() {
                if seen.len() >= 16 {
                    break;
                }
                match e {
                    Expr::Unit(_) | Expr::Name(_) => {
                        if let Some(d) = self.known(k, e, &[])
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

    /// Checks dimensions `dims` by evaluating the equations at a few sample points: a
    /// dimension error says they are wrong; other failures (a pole at the sample) say nothing.
    fn check_dims(&self, dims: &[Dim]) -> Result<(), CalcError> {
        let probe = System {
            equations: self.equations,
            unknowns: self.unknowns,
            scope: self.scope,
            overrides: self.overrides.clone(),
            dims: dims.to_vec(),
            spent: Cell::new(self.spent.get()),
        };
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

    /// A linear system `a·u = b` solved by elimination. `None` when the solution found does not
    /// satisfy the equations as evaluated (units with an offset, rounding): the caller solves it
    /// by Newton steps instead.
    fn solve_linear(&self, a: Vec<Vec<f64>>, b: Vec<f64>, constraints: &[DomainConstraint]) -> Result<Option<Vec<f64>>, CalcError> {
        let rows = a.clone();
        let u = match eliminate(a, b, self.unknowns.len()) {
            Elimination::Unique(u) => u,
            Elimination::Dependent => return Err(CalcError::Dependent(self.unknowns.to_vec())),
            Elimination::Inconsistent => return Err(CalcError::Inconsistent(self.unknowns.to_vec())),
        };
        let solved = match self.residuals(&u) {
            Ok(r) => r.iter().zip(&rows).all(|((d, size), row)| d.abs() <= 1e-7 * row_size(row, &u, *size)),
            Err(e) if fatal(&e) => return Err(e),
            Err(_) => false,
        };
        if !solved || !u.iter().all(|v| v.is_finite()) {
            return Ok(None);
        }
        if !self.accepts(&u, constraints) {
            return Err(CalcError::NoSystemSolution(self.unknowns.to_vec()));
        }
        Ok(Some(u))
    }

    /// True when `u` meets every condition on the unknowns.
    fn accepts(&self, u: &[f64], constraints: &[DomainConstraint]) -> bool {
        constraints.iter().all(|c| match self.index(&c.var).and_then(|j| u.get(j).zip(self.dims.get(j))) {
            Some((v, d)) => c.accepts(Quantity::new(*v, *d)).unwrap_or(false),
            None => true,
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
    /// point in turn: the first solution that meets the conditions and where the equations pin
    /// the unknowns down. A solution where they don't (two equations saying the same, a double
    /// root) is passed over for the other starts; when it is the only kind found, the system is
    /// [`CalcError::Dependent`].
    fn newton(&self, scales: &[f64], constraints: &[DomainConstraint]) -> Result<Vec<f64>, CalcError> {
        let mut first_error = None;
        let mut evaluated = false;
        let mut singular = false;
        for start in self.starts(scales, constraints) {
            match self.descend(start) {
                Ok(found) => {
                    evaluated = true;
                    let Some(u) = found.filter(|u| self.accepts(u, constraints)) else { continue };
                    match self.regular(u, scales)? {
                        Some(u) if self.accepts(&u, constraints) => return Ok(u),
                        Some(_) => {}
                        None => singular = true,
                    }
                }
                Err(e) if fatal(&e) => return Err(e),
                Err(e) => {
                    first_error.get_or_insert(e);
                }
            }
        }
        match first_error {
            _ if singular => Err(CalcError::Dependent(self.unknowns.to_vec())),
            Some(e) if !evaluated => Err(e),
            _ => Err(CalcError::NoSystemSolution(self.unknowns.to_vec())),
        }
    }

    /// The solution `u`, polished, when the equations pin the unknowns down there; `None` when
    /// they don't, or when that cannot be told (the equations fail to evaluate right next to it,
    /// at the edge of their domain: `sqrt(x + y − 2.1) = 0`).
    ///
    /// Two tests, after a few undamped Newton steps polish `u`:
    /// - the rank of the equations' relative sensitivities ([`Self::sensitivities`]), entries
    ///   within the error of their own estimate counting as zero: an equation flat at `u`
    ///   (`(x + y − 2.1)² = 0`) or two saying the same give a rank below the unknowns;
    /// - the Newton step still to take, beside the unknowns' size: at a regular root polishing
    ///   leaves it at rounding level, however close to singular the root is
    ///   (`x + y + 10⁻⁵·(x² − 1) = 2.1`); at a double root Newton only halves the error each step,
    ///   so a step of more than [`PRECISE`] says the unknowns are not pinned down.
    fn regular(&self, u: Vec<f64>, scales: &[f64]) -> Result<Option<Vec<f64>>, CalcError> {
        let u = self.polish(u)?;
        let n = u.len();
        let sensitivity = match self.sensitivities(&u, scales)? {
            Some(s) => Some(s),
            None => self.edge_sensitivities(&u, scales)?,
        };
        let Some(Sensitivity { rows, tol, jacobian, residuals }) = sensitivity else { return Ok(None) };
        if rank_plain(rows, n, tol) < n {
            return Ok(None);
        }
        let b: Vec<f64> = residuals.iter().map(|r| -r).collect();
        let Elimination::Unique(delta) = eliminate(jacobian, b, n) else { return Ok(None) };
        let step = delta.iter().zip(&u).zip(scales).map(|((d, v), s)| d.abs() / v.abs().max(*s)).fold(0.0f64, f64::max);
        Ok((step <= PRECISE).then_some(u))
    }

    /// `u` after undamped Newton steps (at most [`MAX_POLISH`]) while they bring the residuals
    /// down.
    fn polish(&self, mut u: Vec<f64>) -> Result<Vec<f64>, CalcError> {
        let eval = |at: &[f64]| match self.residuals(at) {
            Ok(r) => Ok(Some(r)),
            Err(e) if fatal(&e) => Err(e),
            Err(_) => Ok(None),
        };
        let Some(mut r) = eval(&u)? else { return Ok(u) };
        for _ in 0..MAX_POLISH {
            let Ok(jacobian) = self.jacobian(&u, &r) else { break };
            let sizes: Vec<f64> = r.iter().zip(&jacobian).map(|((_, side), row)| row_size(row, &u, *side)).collect();
            let norm = |r: &[(f64, f64)]| r.iter().zip(&sizes).map(|((d, _), s)| (d / s) * (d / s)).sum::<f64>();
            let b: Vec<f64> = r.iter().map(|(d, _)| -d).collect();
            let Elimination::Unique(delta) = eliminate(jacobian, b, u.len()) else { break };
            let trial: Vec<f64> = u.iter().zip(&delta).map(|(a, d)| a + d).collect();
            match eval(&trial)? {
                Some(rt) if trial.iter().all(|v| v.is_finite()) && norm(&rt) < norm(&r) => {
                    u = trial;
                    r = rt;
                }
                _ => break,
            }
        }
        Ok(u)
    }

    /// The equations' relative sensitivities at `u`: each derivative, by central differences on
    /// a small step, weighed against how much the equation moves for a step of 1 % of the
    /// unknown; with the error of those entries (the central differences on a step twice as
    /// large disagree by about that much, rounding aside), the raw derivatives and the residuals.
    /// `None` when the equations fail to evaluate around `u`.
    fn sensitivities(&self, u: &[f64], scales: &[f64]) -> Result<Option<Sensitivity>, CalcError> {
        let eval = |at: &[f64]| match self.residuals(at) {
            Ok(r) => Ok(Some(r)),
            Err(e) if fatal(&e) => Err(e),
            Err(_) => Ok(None),
        };
        let moved = |j: usize, h: f64| {
            let mut p = u.to_vec();
            if let Some(x) = p.get_mut(j) {
                *x += h;
            }
            p
        };
        let Some(r0) = eval(u)? else { return Ok(None) };
        let m = r0.len();
        let mut jacobian = vec![vec![0.0; u.len()]; m];
        let mut weighed = vec![vec![0.0; u.len()]; m];
        let mut error = vec![vec![0.0; u.len()]; m];
        let mut change = vec![0.0f64; m];
        for (j, (v, s)) in u.iter().zip(scales).enumerate() {
            let size = v.abs().max(*s);
            let (small, big) = (1e-5 * size, 1e-2 * size);
            let samples = [moved(j, small), moved(j, -small), moved(j, 2.0 * small), moved(j, -2.0 * small)];
            let mut r = Vec::with_capacity(4);
            for p in &samples {
                let Some(ri) = eval(p)? else { return Ok(None) };
                r.push(ri);
            }
            let (Some(p1), Some(m1), Some(p2), Some(m2)) = (r.first(), r.get(1), r.get(2), r.get(3)) else { return Ok(None) };
            for i in 0..m {
                let at = |rr: &Vec<(f64, f64)>| rr.get(i).map_or(0.0, |x| x.0);
                let d1 = (at(p1) - at(m1)) / (2.0 * small);
                let d2 = (at(p2) - at(m2)) / (4.0 * small);
                let side = r0.get(i).map_or(0.0, |x| x.1);
                // Truncation (the two steps disagree) and rounding of the residuals over the step.
                let err = (d1 - d2).abs() + 4.0 * f64::EPSILON * side / small;
                if let (Some(row), Some(w), Some(e)) = (jacobian.get_mut(i), weighed.get_mut(i), error.get_mut(i)) {
                    if let Some(c) = row.get_mut(j) {
                        *c = d1;
                    }
                    if let Some(c) = w.get_mut(j) {
                        *c = d1 * big;
                    }
                    if let Some(c) = e.get_mut(j) {
                        *c = err * big;
                    }
                }
            }
            let far = [eval(&moved(j, big))?, eval(&moved(j, -big))?];
            if far.iter().all(Option::is_none) {
                return Ok(None);
            }
            for f in far.iter().flatten() {
                for ((c, fi), ri) in change.iter_mut().zip(f).zip(&r0) {
                    *c = c.max((fi.0 - ri.0).abs());
                }
            }
        }
        let mut tol = 1e-12f64;
        let rows: Vec<Vec<f64>> = weighed
            .into_iter()
            .zip(&error)
            .zip(&change)
            .map(|((row, err), c)| {
                if !c.is_normal() {
                    return vec![0.0; u.len()];
                }
                tol = err.iter().fold(tol, |t, e| t.max(10.0 * e / c));
                row.iter().map(|d| d / c).collect()
            })
            .collect();
        Ok(Some(Sensitivity { rows, tol, jacobian, residuals: r0.iter().map(|r| r.0).collect() }))
    }

    /// The equations' sensitivities at `u` read from one side, for a solution at the edge of
    /// their domain, where a centred sample fails ([`Self::sensitivities`] gives `None`):
    /// `sqrt(x − 1) + y = 1.1` at `x = 1` is defined only for `x ≥ 1`, and its slope there is
    /// infinite. `None` when the equations fail to evaluate on both sides of an unknown, or
    /// between the steps read.
    ///
    /// A derivative from one side cannot be trusted where the slope is infinite, and its size
    /// depends on the step, so the steps of different unknowns could not be compared. Each row
    /// is read instead by the steps that move its equation by the same amount (the most it
    /// moves for a step of [`EDGE_STEP`] times an unknown's size): each entry is that amount over
    /// its step, so for an equation that depends on the unknowns through one combination of them
    /// (`sqrt(x + y − 2.1)`), however steep, the row is that combination's coefficients, and two
    /// equations saying the same give proportional rows. An unknown that never moves the
    /// equation by that amount within 1 % of its size counts by its secant over that step. A
    /// slope that goes to zero (the change grows faster than the step from [`EDGE_STEP`] to
    /// [`EDGE_RATIO`] times it) counts as zero, and so does one within rounding over the
    /// smallest step: `sqrt(x − 1)·(x + y − 2.1)` at `x = 1` pins nothing down.
    /// Rows are scaled to their largest entry; the error is [`EDGE_RANK`]. The derivatives are
    /// one-sided differences over the smallest step.
    fn edge_sensitivities(&self, u: &[f64], scales: &[f64]) -> Result<Option<Sensitivity>, CalcError> {
        let eval = |at: &[f64]| match self.residuals(at) {
            Ok(r) => Ok(Some(r)),
            Err(e) if fatal(&e) => Err(e),
            Err(_) => Ok(None),
        };
        // The point `step` away from `u` along unknown `j`, with the step actually taken.
        let moved = |j: usize, step: f64| {
            let mut p = u.to_vec();
            let mut taken = 0.0;
            if let (Some(x), Some(v)) = (p.get_mut(j), u.get(j)) {
                *x += step;
                taken = *x - v;
            }
            (p, taken)
        };
        let Some(r0) = eval(u)? else { return Ok(None) };
        let (m, n) = (r0.len(), u.len());
        let mut jacobian = vec![vec![0.0; n]; m];
        // For each unknown: the side read, the steps taken and the changes they make.
        let mut columns = Vec::with_capacity(n);
        for (j, (v, s)) in u.iter().zip(scales).enumerate() {
            let size = v.abs().max(*s);
            let mut found = None;
            for side in [1.0, -1.0] {
                let (near, near_step) = moved(j, side * EDGE_STEP * size);
                let (mid, mid_step) = moved(j, side * EDGE_RATIO * EDGE_STEP * size);
                let (far, far_step) = moved(j, side * 1e-2 * size);
                if let (Some(rn), Some(rm), Some(rf)) = (eval(&near)?, eval(&mid)?, eval(&far)?)
                    && near_step != 0.0
                    && mid_step != 0.0
                    && far_step != 0.0
                {
                    found = Some(EdgeColumn { side, size, near_step, near: rn, mid_step, mid: rm, far_step, far: rf });
                    break;
                }
            }
            let Some(column) = found else { return Ok(None) };
            for (row, (a, b)) in jacobian.iter_mut().zip(column.near.iter().zip(&r0)) {
                if let Some(c) = row.get_mut(j) {
                    *c = (a.0 - b.0) / column.near_step;
                }
            }
            columns.push(column);
        }
        let mut rows = vec![vec![0.0; n]; m];
        for (i, (row, base)) in rows.iter_mut().zip(&r0).enumerate() {
            let change = |r: &[(f64, f64)]| r.get(i).map_or(0.0, |x| x.0) - base.0;
            // How the change grows with the step, for each unknown that moves the equation
            // beyond its rounding over the smallest step: about 1 for a finite slope, below 1
            // for an infinite one, above 1 for a slope that goes to zero.
            let rounding = 1e3 * f64::EPSILON * base.1;
            let growth: Vec<Option<f64>> = columns
                .iter()
                .map(|c| {
                    let (near, mid) = (change(&c.near).abs(), change(&c.mid).abs());
                    let ratio = (c.mid_step / c.near_step).abs();
                    (near > rounding && mid.is_normal() && ratio > 1.0).then(|| (mid / near).ln() / ratio.ln())
                })
                .collect();
            // A slope that goes to zero is zero, however large its secant over a small step; an
            // equation all of whose slopes go to zero is flat there and pins nothing down
            // (`sqrt(x − 1)·(x + y − 2.1)` at `x = 1`).
            let counts: Vec<bool> = growth.iter().map(|g| g.is_some_and(|g| g <= 1.0 + EDGE_GROWTH)).collect();
            let target = columns.iter().zip(&counts).filter(|(_, k)| **k).map(|(c, _)| change(&c.near).abs()).fold(0.0f64, f64::max);
            if !target.is_normal() {
                continue;
            }
            for (j, ((entry, c), counted)) in row.iter_mut().zip(&columns).zip(&counts).enumerate() {
                if !counted {
                    continue;
                }
                let EdgeColumn { side, size, near_step, far_step, .. } = c;
                let (near, far) = (change(&c.near), change(&c.far));
                let (moved_by, step) = if near.abs() >= target {
                    (near, *near_step)
                } else if far.abs() < target || !far.is_finite() {
                    (far, *far_step)
                } else {
                    // The step between the two where the equation moves by `target`, found on
                    // the logarithms of the step and of the change.
                    let ln = |d: f64| if d == 0.0 { f64::NEG_INFINITY } else { (d.abs() / target).ln() };
                    let (mut lo, mut hi) = ((near_step.abs()).ln(), (far_step.abs()).ln());
                    let (mut f_lo, mut f_hi) = (ln(near), ln(far));
                    let mut best = (far, *far_step);
                    let mut keep = 0i8;
                    for _ in 0..MAX_EDGE_SEARCH {
                        let t = if f_lo.is_finite() && f_hi.is_finite() && f_hi > f_lo {
                            let mut f_l = f_lo;
                            let mut f_h = f_hi;
                            // Illinois: halve the end kept twice in a row.
                            if keep >= 2 {
                                f_h *= 0.5;
                            } else if keep <= -2 {
                                f_l *= 0.5;
                            }
                            (lo - f_l * (hi - lo) / (f_h - f_l)).clamp(lo, hi)
                        } else {
                            0.5 * (lo + hi)
                        };
                        let (p, taken) = moved(j, side * t.exp());
                        let Some(rt) = eval(&p)? else { return Ok(None) };
                        let d = change(&rt);
                        let f = ln(d);
                        best = (d, taken);
                        if f.abs() <= 1e-13 || hi - lo <= 1e-13 || taken == 0.0 {
                            break;
                        }
                        if f < 0.0 {
                            lo = t;
                            f_lo = f;
                            keep = if keep > 0 { keep + 1 } else { 1 };
                        } else {
                            hi = t;
                            f_hi = f;
                            keep = if keep < 0 { keep - 1 } else { -1 };
                        }
                    }
                    best
                };
                if step != 0.0 && moved_by.is_finite() {
                    // The amount over the step (signed by the change, the step's side
                    // included), times the unknown's size so that the units cancel.
                    let amount = if moved_by.abs() >= target { target.copysign(moved_by) } else { moved_by };
                    *entry = amount / step * size;
                }
            }
            let largest = row.iter().fold(0.0f64, |a, e| a.max(e.abs()));
            if largest.is_normal() {
                row.iter_mut().for_each(|e| *e /= largest);
            }
        }
        Ok(Some(Sensitivity { rows, tol: EDGE_RANK, jacobian, residuals: r0.iter().map(|r| r.0).collect() }))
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

/// An unknown read from one side at the edge of the equations' domain
/// ([`System::edge_sensitivities`]): the side, its size, and three steps taken with the
/// residuals there.
struct EdgeColumn {
    side: f64,
    size: f64,
    near_step: f64,
    near: Vec<(f64, f64)>,
    mid_step: f64,
    mid: Vec<(f64, f64)>,
    far_step: f64,
    far: Vec<(f64, f64)>,
}

/// The equations' relative sensitivities at a solution ([`System::sensitivities`]).
struct Sensitivity {
    /// Each derivative times a step of 1 % of the unknown, over how much the equation moves for
    /// such a step.
    rows: Vec<Vec<f64>>,
    /// The error of those entries: below it an entry counts as zero.
    tol: f64,
    /// The derivatives (central differences).
    jacobian: Vec<Vec<f64>>,
    /// The residuals.
    residuals: Vec<f64>,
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

/// `a·x = b` brought to row echelon form ([`reduce`]).
struct Reduced {
    a: Vec<Vec<f64>>,
    b: Vec<f64>,
    /// How large each right side's contributions were, to tell a zero from rounding.
    size: Vec<f64>,
    /// The pivots: row and column.
    pivots: Vec<(usize, usize)>,
    /// Each column's scale: the unknown solved is `x_j·scale_j`.
    scale: Vec<f64>,
}

/// Gaussian elimination with partial pivoting of `a·x = b` (`a` with `n` columns, as many rows
/// as `b`), rows and columns scaled to unit size first; a pivot below `tol` counts as zero.
/// `None` when the sizes disagree or a number is not finite.
fn reduce(mut a: Vec<Vec<f64>>, mut b: Vec<f64>, n: usize, tol: f64) -> Option<Reduced> {
    if a.len() != b.len() || a.iter().any(|row| row.len() != n) || a.iter().flatten().chain(&b).any(|v| !v.is_finite()) {
        return None;
    }
    for (row, rhs) in a.iter_mut().zip(b.iter_mut()) {
        let largest = row.iter().fold(0.0f64, |m, c| m.max(c.abs()));
        if largest.is_normal() {
            row.iter_mut().for_each(|c| *c /= largest);
            *rhs /= largest;
        }
    }
    let scale: Vec<f64> = (0..n)
        .map(|j| {
            let largest = a.iter().filter_map(|row| row.get(j)).fold(0.0f64, |m, c| m.max(c.abs()));
            if largest.is_normal() { largest } else { 1.0 }
        })
        .collect();
    for row in &mut a {
        row.iter_mut().zip(&scale).for_each(|(c, s)| *c /= s);
    }
    let mut size: Vec<f64> = b.iter().map(|v| v.abs()).collect();
    let mut pivots: Vec<(usize, usize)> = Vec::new();
    let mut rank = 0;
    for col in 0..n {
        let best = (rank..a.len())
            .filter_map(|i| a.get(i).and_then(|row| row.get(col)).map(|c| (i, c.abs())))
            .fold(None, |best: Option<(usize, f64)>, (i, c)| if best.is_none_or(|(_, m)| c > m) { Some((i, c)) } else { best });
        let Some((p, magnitude)) = best else { break };
        if magnitude <= tol {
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
    Some(Reduced { a, b, size, pivots, scale })
}

/// The rank of the rows `a` (`n` columns), pivots below `tol` counting as zero.
fn rank(a: Vec<Vec<f64>>, n: usize, tol: f64) -> usize {
    let b = vec![0.0; a.len()];
    reduce(a, b, n, tol).map_or(0, |r| r.pivots.len())
}

/// The rank of the rows `a` (`n` columns) as they are, without scaling them: entries below
/// `tol` count as zero (rows already weighed against their own size).
fn rank_plain(mut a: Vec<Vec<f64>>, n: usize, tol: f64) -> usize {
    let mut rank = 0;
    for col in 0..n {
        let best = (rank..a.len())
            .filter_map(|i| a.get(i).and_then(|row| row.get(col)).map(|c| (i, c.abs())))
            .fold(None, |best: Option<(usize, f64)>, (i, c)| if best.is_none_or(|(_, m)| c > m) { Some((i, c)) } else { best });
        let Some((p, magnitude)) = best else { break };
        if magnitude.is_nan() || magnitude <= tol {
            continue;
        }
        a.swap(rank, p);
        let Some(pivot_row) = a.get(rank).cloned() else { break };
        let pivot = pivot_row.get(col).copied().unwrap_or(1.0);
        for row in a.iter_mut().skip(rank + 1) {
            let f = row.get(col).copied().unwrap_or(0.0) / pivot;
            row.iter_mut().zip(&pivot_row).for_each(|(c, p)| *c -= f * p);
        }
        rank += 1;
    }
    rank
}

/// Solves `a·x = b` (any number of rows) by [`reduce`]: one solution, infinitely many, or none.
fn eliminate(a: Vec<Vec<f64>>, b: Vec<f64>, n: usize) -> Elimination {
    let Some(Reduced { a, b, size, pivots, scale }) = reduce(a, b, n, PIVOT) else { return Elimination::Inconsistent };
    let rank = pivots.len();
    // A row left with no coefficient must have a zero right side.
    if b.iter().zip(&size).skip(rank).any(|(v, sz)| v.abs() > 0.0 && v.abs() > 1e-9 * sz.max(f64::MIN_POSITIVE)) {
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
    /// The linear conditions on the exponents, each a term that must be zero.
    rows: Vec<DimTerm>,
    tries: Cell<usize>,
    last: RefCell<Option<CalcError>>,
    candidates: Vec<Dim>,
}

impl DimSearch<'_, '_> {
    /// Solves the conditions on the exponents with the dimensions `fixed`, one base dimension
    /// at a time; where they leave an unknown free, each candidate in turn. `None` when no
    /// choice gives whole exponents that pass the check.
    fn linear(&self, fixed: Vec<(usize, Dim)>, depth: usize) -> Result<Option<Vec<Dim>>, CalcError> {
        let n = self.system.unknowns.len();
        let mut rows = self.rows.clone();
        rows.extend(fixed.iter().map(|&(j, d)| DimTerm::unknown(n, j).combine(&DimTerm::of(n, d), -1.0)));
        let a: Vec<Vec<f64>> = rows.iter().map(|r| r.coeffs.clone()).collect();
        let mut exponents = vec![[0i8; 7]; n];
        for base in 0..7 {
            let b: Vec<f64> = rows.iter().map(|r| -r.constant.get(base).copied().unwrap_or(0.0)).collect();
            match eliminate(a.clone(), b, n) {
                Elimination::Unique(x) => {
                    for (e, v) in exponents.iter_mut().zip(x) {
                        let whole = v.round();
                        if (v - whole).abs() > 1e-9 || !(-128.0..=127.0).contains(&whole) {
                            return Ok(None);
                        }
                        if let Some(slot) = e.get_mut(base) {
                            *slot = whole as i8;
                        }
                    }
                }
                Elimination::Inconsistent => return Ok(None),
                Elimination::Dependent => return self.choose(&a, fixed, depth),
            }
        }
        let dims: Vec<Dim> = exponents.into_iter().map(Dim::new).collect();
        match self.system.check_dims(&dims) {
            Ok(()) => Ok(Some(dims)),
            Err(e) if fatal(&e) => Err(e),
            Err(e) => {
                *self.last.borrow_mut() = Some(e);
                Ok(None)
            }
        }
    }

    /// The first unknown the conditions `a` leave free, given each candidate in turn.
    fn choose(&self, a: &[Vec<f64>], fixed: Vec<(usize, Dim)>, depth: usize) -> Result<Option<Vec<Dim>>, CalcError> {
        let n = self.system.unknowns.len();
        let base = rank(a.to_vec(), n, PIVOT);
        let free = (0..n).find(|&j| {
            let mut more = a.to_vec();
            more.push(DimTerm::unknown(n, j).coeffs);
            rank(more, n, PIVOT) > base
        });
        let Some(j) = free.filter(|_| depth < MAX_SYSTEM) else { return Ok(None) };
        for &c in &self.candidates {
            if self.tries.get() >= MAX_DIM_TRIES {
                break;
            }
            self.tries.set(self.tries.get() + 1);
            let mut next = fixed.clone();
            next.push((j, c));
            if let Some(found) = self.linear(next, depth + 1)? {
                return Ok(Some(found));
            }
        }
        Ok(None)
    }

    /// Dimensions for the unknowns from `dims` (some given): what the equations settle one by
    /// one, then for the first one left each candidate in turn. `None` when no choice passes the
    /// check.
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

    /// Settles what the equations say about the dimensions in `dims`, one equation at a time,
    /// until nothing changes.
    fn propagate(&self, dims: &mut [Option<Dim>]) {
        for _ in 0..=dims.len() {
            let mut changed = false;
            for (k, eq) in self.system.equations.iter().enumerate() {
                let (tl, tr) = (self.system.known(k, &eq.rhs, dims), self.system.known(k, &eq.lhs, dims));
                changed |= self.walk(k, &eq.lhs, tl, dims, 0);
                changed |= self.walk(k, &eq.rhs, tr, dims, 0);
            }
            if !changed {
                break;
            }
        }
    }

    /// Gives the unknowns in `e` (of equation `k`) the dimensions that make `e` of dimension
    /// `target`, where that can be told; true when one was given.
    fn walk(&self, k: usize, e: &Expr, target: Option<Dim>, dims: &mut [Option<Dim>], depth: usize) -> bool {
        if depth > crate::MAX_DEPTH {
            return false;
        }
        let s = self.system;
        let next = depth + 1;
        match e {
            Expr::Name(n) => match (target, s.unknown(k, n)) {
                (Some(t), Some(j)) => match dims.get_mut(j) {
                    Some(d @ None) => {
                        *d = Some(t);
                        true
                    }
                    _ => false,
                },
                _ => false,
            },
            Expr::Neg(a) => self.walk(k, a, target, dims, next),
            Expr::Bin(BinOp::Add | BinOp::Sub, a, b) => {
                let t = target.or_else(|| s.known(k, a, dims)).or_else(|| s.known(k, b, dims));
                let x = self.walk(k, a, t, dims, next);
                let y = self.walk(k, b, t, dims, next);
                x || y
            }
            Expr::Bin(BinOp::Mul, a, b) => {
                let (da, db) = (s.known(k, a, dims), s.known(k, b, dims));
                let ta = target.zip(db).and_then(|(t, d)| t.try_div(d).ok());
                let tb = target.zip(da).and_then(|(t, d)| t.try_div(d).ok());
                let x = self.walk(k, a, ta, dims, next);
                let y = self.walk(k, b, tb, dims, next);
                x || y
            }
            Expr::Bin(BinOp::Div, a, b) => {
                let (da, db) = (s.known(k, a, dims), s.known(k, b, dims));
                let ta = target.zip(db).and_then(|(t, d)| t.try_mul(d).ok());
                let tb = target.zip(da).and_then(|(t, d)| d.try_div(t).ok());
                let x = self.walk(k, a, ta, dims, next);
                let y = self.walk(k, b, tb, dims, next);
                x || y
            }
            Expr::Bin(BinOp::Pow, base, exp) => {
                let p = s.plain(k, exp, dims).filter(|p| *p != 0.0 && p.is_finite());
                let tb = target
                    .zip(p)
                    .and_then(|(t, p)| if p.fract() == 0.0 && p.abs() <= 127.0 { t.try_root(p as i64).ok() } else { t.try_pow(1.0 / p).ok() });
                let x = self.walk(k, base, tb, dims, next);
                let y = self.walk(k, exp, Some(Dim::NONE), dims, next);
                x || y
            }
            Expr::Call(Func::Sqrt, args) => self.each(k, args, target.and_then(|t| t.try_pow(2.0).ok()), dims, next),
            Expr::Call(Func::Cbrt, args) => self.each(k, args, target.and_then(|t| t.try_pow(3.0).ok()), dims, next),
            Expr::Call(Func::Abs | Func::Min | Func::Max | Func::Atan2, args) => {
                let same = args.iter().find_map(|a| s.known(k, a, dims));
                let t = if matches!(e, Expr::Call(Func::Atan2, _)) { same } else { target.or(same) };
                self.each(k, args, t, dims, next)
            }
            Expr::Call(f, args) if plain_argument(*f) => self.each(k, args, Some(Dim::NONE), dims, next),
            Expr::Call(_, args) | Expr::Apply(_, args) => self.each(k, args, None, dims, next),
            _ => false,
        }
    }

    /// [`Self::walk`] over each of `args` with one `target`.
    fn each(&self, k: usize, args: &[Expr], target: Option<Dim>, dims: &mut [Option<Dim>], depth: usize) -> bool {
        let mut changed = false;
        for a in args {
            changed |= self.walk(k, a, target, dims, depth);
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
