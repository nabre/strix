//! Units in statements: which units a row writes, the units results are shown in, and the
//! working units the worksheet remembers.

use super::{Worksheet, in_unit_text, requested_unit, units_only, with_unit, written_unit};
use crate::eval::{DIFFERENCE, Names, Temp, Value, eval, eval_scalar};
use crate::format::{is_quantity, render, render_nodes};
use crate::lexer::{Tok, Token, lex};
use crate::parser::{Expr, Func, parse};
use crate::quantity::{Dim, Quantity};
use crate::units::{TEMPERATURE_DIM, constant, unit};

impl Worksheet {
    /// The units in `part` of a row (see [`Self::units_by_part`]).
    pub(super) fn units_of_part(&self, part: &[Token], after_eq: bool, len: usize) -> Vec<String> {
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
    pub(super) fn remember_unit(&mut self, tokens: &[Token], len: usize) {
        self.remember_unit_of(tokens, len, None);
    }

    /// [`Self::remember_unit`] for the unit after a result's `=`, the result being the value of
    /// `shown`. The kelvin there says nothing unless the value is an absolute temperature
    /// (`T = K`): a difference or a kelvin value shows in K by itself, so the `60 K` we wrote
    /// after `T_2 - T_1 =`, read back, is no request to work the temperatures in kelvin.
    pub(super) fn remember_result_unit(&mut self, tokens: &[Token], len: usize, shown: Option<&Expr>) {
        let absolute = shown.is_some_and(|e| matches!(self.scope.temp_kind(e, 0), Some(Temp::Absolute(_))));
        self.remember_unit_of(tokens, len, Some(absolute));
    }

    /// The side of `lhs = rhs =` whose value is shown: the formula's (`ΔT = T_2 - T_1 =`), not
    /// the name it defines.
    pub(super) fn shown_side<'e>(&self, lhs: Option<&'e Expr>, rhs: Option<&'e Expr>) -> Option<&'e Expr> {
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
    pub(super) fn common_units<'e>(&self, exprs: &[&'e Expr], skip: Option<&str>) -> Vec<(&'e Expr, String)> {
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
    pub(super) fn unit_quantity(&self, text: &str) -> Option<Quantity> {
        let tokens = lex(text, self.opts.decimal_comma).ok()?;
        let e = parse(&tokens, text.chars().count()).ok()?;
        eval_scalar(&e, &self.scope, Names::UnitsOnly).ok()
    }

    /// `expr` written with the pieces `common_units` changed.
    pub(super) fn with_common_units(&self, expr: &Expr, changed: &[(&Expr, String)], names: &dyn Fn(&str) -> Option<String>) -> String {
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
}
