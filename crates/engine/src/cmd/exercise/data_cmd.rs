//! Exercise data and variants: the data kept on an exercise control ([`ExerciseData`]), the
//! data part generated from it, and the `exercise.data`, `exercise.setData` and
//! `exercise.setVariant` commands.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use wordcraft_doc::control::{ContentControl, ControlLock};
use wordcraft_doc::para::OBJ;
use wordcraft_doc::props::CharProps;
use wordcraft_doc::{Paragraph, Run, para_block};

use super::words::Words;
use super::{
    DATA_EL, Exercise, Layout, MAX_DATA, MAX_DATA_TEXT, MAX_TEXT, MAX_VARIANTS, Part, STYLE_DATA, STYLE_HEADING, TAG_DATA, control, ctl_el,
    data_line, exercise_at_caret, expr, items, opener, para, replace, scan, shown, title_line, update,
};
use crate::{CmdError, CmdResult, Session, p};

/// The initial data of an exercise and its variants: each item has one value per variant.
#[derive(Debug, Clone, Default, PartialEq, Hash, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ExerciseData {
    pub items: Vec<DataItem>,
    /// Variant names (`A`, `B`…); at least one when there are items.
    pub variants: Vec<String>,
    /// The active variant (0-based).
    pub active: usize,
    /// Per-exercise calculation and number-format overrides (`docs/calc.md`).
    #[serde(default, skip_serializing_if = "crate::cmd::calc::CalcOverrides::is_empty")]
    pub calc: crate::cmd::calc::CalcOverrides,
    /// Estimated duration of this exercise in minutes (`1..=600`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration: Option<u32>,
}

/// One datum: `L` "span" = 4.5 m.
#[derive(Debug, Clone, Default, PartialEq, Hash, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct DataItem {
    pub symbol: String,
    pub description: String,
    /// The unit, shared by the variants; while they differ ([`DataItem::units`]), variant A's.
    pub unit: String,
    /// The unit in each variant, while the variants give the datum in different units of the
    /// same quantity (`450 cm` in A, `4.5 m` in B); empty while they all share [`DataItem::unit`].
    /// An empty entry is a variant giving the datum with no unit (`50 %` in A, `0.5` in B).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub units: Vec<String>,
    /// The value in each variant, as typed (`4.5`, `2·10^3`).
    pub values: Vec<String>,
    /// The datum written whole for the active variant (`L = 4.5 m`, [`data_line::parse_datum`]):
    /// given to `exercise.setData`, it sets the symbol, the unit and the active variant's value.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub equation: Option<String>,
}

impl DataItem {
    /// The unit of the datum in variant `v`.
    pub fn unit_in(&self, v: usize) -> &str {
        self.units.get(v).map_or(&self.unit, String::as_str)
    }

    /// The definition of the datum in variant `v` (`L = 4.5 m`), empty without a symbol or value.
    pub fn statement_in(&self, v: usize) -> String {
        let value = self.values.get(v).map(String::as_str).unwrap_or_default();
        if self.symbol.is_empty() || value.is_empty() {
            return String::new();
        }
        format!("{} = {value} {}", self.symbol, self.unit_in(v)).trim().to_string()
    }

    /// Writes the datum as `value unit` in variant `v` of `n` (the datum typed whole in the
    /// Exercise Data pane or on the page). Only variant `v` changes, and the variants with no value
    /// yet take its unit. Only the unit changed, to another unit of the same physical quantity
    /// (`100 m` written `100 cm`): the value is converted so the quantity stays (`10000 cm`). A
    /// unit of another quantity (or one the calculations don't know) never touches the other
    /// variants: the datum is reported until they agree ([`DataItem::unit_conflict`]).
    pub fn set_datum(&mut self, v: usize, n: usize, value: &str, unit: &str) {
        let (value, unit) = (value.trim(), unit.trim());
        if self.values.len() < n {
            self.values.resize(n, String::new());
        }
        let old_unit = self.unit_in(v).to_string();
        let old_value = self.values.get(v).map(|x| x.trim().to_string()).unwrap_or_default();
        let mut value = value.to_string();
        if unit != old_unit
            && value == old_value
            && same_quantity(&old_unit, unit)
            && let Some(converted) = convert_value(&value, &old_unit, unit)
        {
            value = converted;
        }
        if unit != old_unit {
            let empty = |k: usize| self.values.get(k).is_none_or(|x| x.trim().is_empty());
            let all: Vec<String> = (0..n).map(|k| if k == v || empty(k) { unit.to_string() } else { self.unit_in(k).to_string() }).collect();
            self.units = all;
        }
        if let Some(slot) = self.values.get_mut(v) {
            *slot = value;
        }
        self.normalize_units(n);
    }

    /// The datum's error while its variants give it in units of different quantities (`m` in A,
    /// `kg` in B: `variants` names them) or in a unit the calculations don't know beside others.
    pub fn unit_conflict(&self, variants: &[String]) -> Option<String> {
        if self.units.is_empty() {
            return None;
        }
        let given: Vec<usize> = (0..self.values.len()).filter(|&k| self.values.get(k).is_some_and(|x| !x.trim().is_empty())).collect();
        let first = self.unit_in(*given.first()?);
        if given.iter().all(|&k| same_quantity(first, self.unit_in(k))) {
            return None;
        }
        let list: Vec<String> =
            given.iter().map(|&k| format!("{}: {}", variants.get(k).map_or_else(|| (k + 1).to_string(), Clone::clone), self.unit_in(k))).collect();
        Some(format!("{}: the variants give units of different quantities ({})", self.symbol, list.join(", ")))
    }

    /// One unit per variant of `n` while they differ (the shared unit for the variants missing
    /// one, `unit` then variant A's; an empty unit is the variant's own, no unit); none while
    /// they are all the same.
    fn normalize_units(&mut self, n: usize) {
        if self.units.is_empty() {
            return;
        }
        let shared = self.unit.clone();
        self.units.resize(n, shared);
        if let Some(first) = self.units.first() {
            self.unit.clone_from(first);
        }
        if self.units.iter().all(|u| *u == self.unit) {
            self.units.clear();
        }
    }
}

/// Whether two units measure the same physical quantity (`m` and `cm`, `kN` and `N`, `°C` and
/// `K`, no unit and no unit); never for a unit the calculations don't know.
pub(super) fn same_quantity(a: &str, b: &str) -> bool {
    let dim = |u: &str| -> Option<strix_calc::Dim> {
        let u = u.trim();
        if u.is_empty() {
            return Some(strix_calc::Dim::NONE);
        }
        let ws = strix_calc::Worksheet::new(strix_calc::Options::default());
        ws.eval_expr(&format!("1 {u}")).ok().map(|v| v.dim())
    };
    matches!((dim(a), dim(b)), (Some(x), Some(y)) if x == y)
}

/// `value` given in `from` written in `to`, the same quantity (`100`, `m`, `cm` → `10000`), with
/// the value's decimal sign; `None` when it isn't a number in `from` or can't be written in `to`.
pub(super) fn convert_value(value: &str, from: &str, to: &str) -> Option<String> {
    let comma = value.contains(',') && !value.contains('.');
    let opts = strix_calc::Options {
        decimal_comma: comma,
        digits: 15,
        count: strix_calc::Count::Significant,
        zeros: false,
        ..strix_calc::Options::default()
    };
    let ws = strix_calc::Worksheet::new(opts);
    let q = ws.eval_expr(format!("{value} {from}").trim()).ok()?;
    if !matches!(q, strix_calc::Value::Scalar(_)) {
        return None;
    }
    let (number, _) = strix_calc::format_value_in(&q, to, &opts).ok()?;
    (!number.contains('⚠') && !number.is_empty()).then_some(number)
}

/// Data text as stored: no control or object characters (the unit marker and U+FFFC are
/// reserved), at most [`MAX_DATA_TEXT`] characters.
pub(super) fn clip(s: &str) -> String {
    s.chars().filter(|&c| !c.is_control() && c != OBJ).take(MAX_DATA_TEXT).collect::<String>().trim().to_string()
}

impl ExerciseData {
    /// Limits enforced: at most [`MAX_DATA`] items and [`MAX_VARIANTS`] variants, one value per
    /// variant, short texts, a valid active variant.
    pub fn sanitize(&mut self) {
        self.items.truncate(MAX_DATA);
        self.variants.truncate(MAX_VARIANTS);
        self.variants.iter_mut().for_each(|v| *v = clip(v));
        if self.variants.is_empty() && !self.items.is_empty() {
            self.variants.push("A".into());
        }
        let n = self.variants.len();
        let active = self.active.min(n.saturating_sub(1));
        for item in &mut self.items {
            item.values.resize(n, String::new());
            item.unit = clip(&item.unit);
            item.units.truncate(n);
            item.units.iter_mut().for_each(|u| *u = clip(u));
            item.normalize_units(n);
            if let Some(eq) = item.equation.take() {
                let d = data_line::parse_datum(&eq, false).unwrap_or_default();
                item.symbol = d.symbol;
                item.set_datum(active, n, &clip(&d.value), &clip(&d.unit));
            }
            item.symbol = clip(&item.symbol);
            item.description = clip(&item.description);
            item.values.resize(n, String::new());
            item.values.iter_mut().for_each(|v| *v = clip(v));
        }
        self.active = self.active.min(n.saturating_sub(1));
        self.calc.sanitize();
        self.duration = self.duration.filter(|&m| m >= 1).map(|m| m.min(600));
    }

    /// The definitions of the active variant: `L = 4.5 m`.
    pub fn statements(&self) -> Vec<String> {
        self.items.iter().map(|i| i.statement_in(self.active)).filter(|s| !s.is_empty()).collect()
    }

    /// The items the data part lists, in order: those with a symbol the exercise doesn't
    /// already show (`shown`).
    fn listed(&self, shown: Option<&std::collections::BTreeSet<String>>) -> Vec<usize> {
        self.items
            .iter()
            .enumerate()
            .filter(|(_, i)| !i.symbol.is_empty() && !shown.is_some_and(|set| set.contains(i.symbol.trim())))
            .map(|(k, _)| k)
            .collect()
    }

    /// The lines of the generated data part.
    /// A datum the exercise already shows (`shown`: in its statement, questions or a drawing
    /// there) has no line.
    pub(super) fn lines(&self, w: &Words, shown: Option<&std::collections::BTreeSet<String>>) -> Vec<(&'static str, String)> {
        let statements: Vec<(String, String)> = self
            .listed(shown)
            .into_iter()
            .filter_map(|k| self.items.get(k))
            .map(|i| {
                let value = i.values.get(self.active).map(String::as_str).unwrap_or_default();
                // The unit follows a marker: it is set in the Unit style.
                let unit = i.unit_in(self.active);
                let unit = if unit.is_empty() { String::new() } else { format!(" {UNIT_MARK}{unit}") };
                let value = if value.is_empty() { String::new() } else { format!(" {value}") };
                (i.description.clone(), format!("{} ={value}{unit}", i.symbol))
            })
            .collect();
        if statements.is_empty() {
            return Vec::new();
        }
        // The variant is shown on the exercise's tab while designing it, never in the text.
        let mut out = vec![(STYLE_HEADING, w.data.to_string())];
        for (description, statement) in statements {
            out.push((STYLE_DATA, if description.is_empty() { statement } else { format!("{description}: {statement}") }));
        }
        out
    }
}

/// The name of the active variant of the exercise control `ctl`, while it has more than one: the
/// exercise's tab shows it while designing (never the printed exercise).
pub fn active_variant(ctl: &ContentControl) -> Option<String> {
    let data = read_data(ctl);
    (data.variants.len() > 1).then(|| data.variants.get(data.active).cloned()).flatten()
}

/// The data kept on an exercise control (empty when none or unreadable).
pub(super) fn read_data(ctl: &ContentControl) -> ExerciseData {
    let mut data: ExerciseData = ctl_el::read_json(ctl, DATA_EL).unwrap_or_default();
    data.sanitize();
    data
}

/// Stores `data` on an exercise control, as a `strix:` element Word ignores.
pub(super) fn write_data(ctl: &mut ContentControl, data: &ExerciseData) {
    ctl_el::remove(ctl, DATA_EL);
    if data.items.is_empty() && data.calc.is_empty() && data.duration.is_none() {
        return;
    }
    let _ = ctl_el::write_json(ctl, DATA_EL, data);
}

/// Marks where a unit starts in a generated line (never in user text: it is a control character).
pub(super) const UNIT_MARK: char = '\u{1F}';

/// Generated paragraphs: the first opens `ctl`, the last closes it.
fn generated(ctl: ContentControl, lines: &[(&'static str, String)]) -> Vec<Paragraph> {
    let n = lines.len();
    let mut first = Some(ctl);
    lines
        .iter()
        .enumerate()
        .map(|(i, (style, text))| {
            let (before, unit) = text.split_once(UNIT_MARK).unwrap_or((text.as_str(), ""));
            // Cleaned and cut exactly as `para` stores them, so the offsets below are its own.
            let keep = |c: &char| *c != OBJ && *c != '\n' && *c != UNIT_MARK;
            let before: String = before.chars().filter(keep).take(MAX_TEXT).collect();
            let room = MAX_TEXT.saturating_sub(before.chars().count());
            let unit: String = unit.chars().filter(keep).take(room).collect();
            let opens: Vec<ContentControl> = first.take().into_iter().collect();
            let lead = opens.len() * OBJ.len_utf8();
            let mut p = para(style, &format!("{before}{unit}"), opens, usize::from(i + 1 == n), None);
            // The unit in the Unit style (docs/calc.md), like the units of calculations.
            let a = lead.saturating_add(before.len());
            let b = a.saturating_add(unit.len());
            if !unit.is_empty() && b <= p.text.len() && p.text.is_char_boundary(a) && p.text.is_char_boundary(b) {
                let props = p.runs.first().map(|r| r.props.clone()).unwrap_or_default();
                let unit_props = CharProps { style: Some(crate::cmd::calc::UNIT_STYLE.into()), ..props.clone() };
                p.runs = vec![Run { len: a, props: props.clone() }, Run { len: b - a, props: unit_props }, Run { len: p.text.len() - b, props }];
                p.runs.retain(|r| r.len > 0);
            }
            p
        })
        .collect()
}

/// The definitions each exercise's sandbox starts with (its data, active variant).
pub(crate) fn seeds(s: &Session) -> std::collections::BTreeMap<usize, Vec<String>> {
    scan(s).exercises.iter().enumerate().filter(|(_, e)| !e.data.items.is_empty()).map(|(i, e)| (i, e.data.statements())).collect()
}

/// For each exercise (0-based), the data its text shows only as values ([`shown::value_only`]).
pub(crate) fn value_only(s: &Session) -> std::collections::BTreeMap<usize, std::collections::BTreeSet<String>> {
    shown::value_only(s, &scan(s))
}

/// Title, active variant name (when multi-variant), and jump position of each exercise's data/start.
pub(crate) fn sandbox_meta(s: &Session) -> std::collections::BTreeMap<usize, (String, Option<String>, wordcraft_doc::Pos)> {
    scan(s)
        .exercises
        .into_iter()
        .enumerate()
        .map(|(i, e)| {
            let variant = (e.data.variants.len() > 1).then(|| e.data.variants.get(e.data.active).cloned()).flatten();
            let block = e.data_blocks.map_or(e.start, |(a, _)| a);
            let pos = s.doc.clamp(&wordcraft_doc::Pos::body(block, 0));
            (i, (e.title, variant, pos))
        })
        .collect()
}

/// Per-exercise calculation overrides, keyed by 0-based exercise index.
pub(crate) fn exercise_calc(s: &Session) -> std::collections::BTreeMap<usize, crate::cmd::calc::CalcOverrides> {
    scan(s).exercises.into_iter().enumerate().filter(|(_, e)| !e.data.calc.is_empty()).map(|(i, e)| (i, e.data.calc)).collect()
}

/// Updates the calculation overrides of the exercise named by `v` (or at the caret).
pub(crate) fn set_exercise_calc(s: &mut Session, v: &Value, f: impl FnOnce(&mut crate::cmd::calc::CalcOverrides)) -> Result<usize, CmdError> {
    let ex = target(s, v)?;
    with_data(s, ex, |d| {
        f(&mut d.calc);
        d.calc.sanitize();
    })?;
    Ok(ex)
}

/// The exercise named by `exercise` (1-based) or holding the caret.
pub(super) fn target(s: &Session, v: &Value) -> Result<usize, CmdError> {
    match p::u64(v, "exercise") {
        Some(n) if n >= 1 => Ok(usize::try_from(n - 1).unwrap_or(usize::MAX)),
        Some(_) => Err(CmdError::Params("exercise: 1-based".into())),
        None => exercise_at_caret(s).ok_or_else(|| CmdError::Disabled("the cursor isn't in an exercise".into())),
    }
}

/// The errors of each variant of exercise `ex` (`e`), by variant name: its data, and its
/// multiple-choice options that come out the same.
fn variant_errors_map(s: &Session, layout: &Layout, ex: usize, e: &Exercise) -> serde_json::Map<String, Value> {
    let mut map = serde_json::Map::new();
    let v_count = e.data.variants.len();
    if v_count == 0 {
        return map;
    }
    for (vi, v_name) in e.data.variants.iter().enumerate() {
        let mut errs: Vec<String> = Vec::new();
        let mut z_opts = crate::cmd::calc::options_now(s);
        e.data.calc.apply_to(&mut z_opts);
        let mut ws_check = strix_calc::Worksheet::new(z_opts);
        let mut stmts = Vec::new();
        for item in &e.data.items {
            let stmt = item.statement_in(vi);
            if stmt.is_empty() {
                continue;
            }
            if let Some(msg) = item.unit_conflict(&e.data.variants) {
                errs.push(msg);
            }
            let r = ws_check.eval_statement(&stmt);
            if r.error.is_none() && r.name.as_deref() != Some(item.symbol.as_str()) {
                errs.push(format!("{} is not a name", item.symbol));
            }
            stmts.push(stmt);
        }
        let eval = crate::cmd::calc::eval_exercise_variant(s, ex, &stmts);
        for (_, msg) in eval.errors {
            if !errs.contains(&msg) {
                errs.push(msg);
            }
        }
        // Also flag evaluated duplicate options in multiple-choice questions for this variant.
        for (qi, it) in items::items(s, layout, ex).into_iter().enumerate() {
            if it.settings.mode == items::Mode::Choice
                && let Some((a, b)) = it.answer
            {
                let mut seen = std::collections::BTreeSet::new();
                for bi in a..=b {
                    if let Some(p) = s.doc.body.get(bi).and_then(|bl| bl.as_para())
                        && p.props.style.as_deref() == Some(items::STYLE_CHOICE)
                    {
                        let rendered = expr::render_choice_with_sheet(p, &eval.ws);
                        if !rendered.is_empty() && !seen.insert(rendered.clone()) {
                            let msg = format!("question {}: duplicate option '{rendered}'", qi + 1);
                            if !errs.contains(&msg) {
                                errs.push(msg);
                            }
                        }
                    }
                }
            }
        }
        if !errs.is_empty() {
            map.insert(v_name.clone(), json!(errs));
        }
    }
    map
}

/// `exercise.data`: the data of the exercise named by `v` (or at the caret), with the errors of
/// each datum and of each variant.
pub(super) fn data_info(s: &mut Session, v: &Value) -> CmdResult {
    let ex = target(s, v)?;
    let layout = scan(s);
    let e = layout.exercises.get(ex).ok_or_else(|| CmdError::Params("no such exercise".into()))?;
    // Each datum is checked as the sandbox reads it.
    let mut ws = strix_calc::Worksheet::new(crate::cmd::calc::options_now(s));
    let errors: Vec<Value> = e
        .data
        .items
        .iter()
        .map(|i| {
            let stmt = i.statement_in(e.data.active);
            if stmt.is_empty() {
                return Value::Null;
            }
            let r = ws.eval_statement(&stmt);
            match (r.error, r.name.as_deref() == Some(i.symbol.as_str())) {
                (Some(e), _) => json!(e.to_string()),
                (None, false) => json!(format!("{} is not a name", i.symbol)),
                // Units of different quantities in the variants: one datum, one quantity.
                (None, true) => i.unit_conflict(&e.data.variants).map_or(Value::Null, Value::from),
            }
        })
        .collect();
    let variant_errors = variant_errors_map(s, &layout, ex, e);
    Ok(json!({"exercise": ex + 1, "data": e.data, "errors": errors, "variantErrors": variant_errors}))
}

/// Changes the data of exercise `ex` with `f`, then rebuilds and recalculates.
pub(super) fn with_data(s: &mut Session, ex: usize, f: impl FnOnce(&mut ExerciseData)) -> CmdResult {
    // What was typed in its data part counts first.
    data_line::take_page_edits(s, Some(ex));
    let layout = scan(s);
    let e = layout.exercises.get(ex).ok_or_else(|| CmdError::Params("no such exercise".into()))?;
    let mut data = e.data.clone();
    f(&mut data);
    data.sanitize();
    if !data_line::store(s, e.start, &data) {
        return Err(CmdError::Failed("exercise vanished".into()));
    }
    update(s);
    s.clamp_selection();
    Ok(json!({"exercise": ex + 1, "data": data}))
}

/// `exercise.setData`: replaces the data of the exercise named by `v` (or at the caret), keeping
/// its calculation overrides and duration unless given.
pub(super) fn set_data(s: &mut Session, v: &Value) -> CmdResult {
    let ex = target(s, v)?;
    let top_duration = match v.get("duration") {
        Some(Value::Null) => Some(None),
        Some(x) => {
            let n = x.as_u64().ok_or_else(|| CmdError::Params("duration: minutes 1–600 or null".into()))?;
            if !(1..=600).contains(&n) {
                return Err(CmdError::Params("duration: minutes 1–600".into()));
            }
            Some(Some(u32::try_from(n).unwrap_or(600)))
        }
        None => None,
    };
    if v.get("data").is_none()
        && let Some(dur) = top_duration
    {
        return with_data(s, ex, |d| d.duration = dur);
    }
    let has_calc = v.get("data").and_then(|d| d.get("calc")).is_some();
    let has_duration = v.get("data").and_then(|d| d.get("duration")).is_some();
    let new: ExerciseData =
        v.get("data").cloned().map(serde_json::from_value).transpose().map_err(|e| CmdError::Params(format!("data: {e}")))?.unwrap_or_default();
    with_data(s, ex, |d| {
        let keep_calc = d.calc.clone();
        let keep_duration = d.duration;
        *d = new;
        if !has_calc {
            d.calc = keep_calc;
        }
        if let Some(dur) = top_duration {
            d.duration = dur;
        } else if !has_duration {
            d.duration = keep_duration;
        }
    })
}

/// `exercise.setVariant`: makes variant `active` (0-based) the active one.
pub(super) fn set_variant(s: &mut Session, v: &Value) -> CmdResult {
    let ex = target(s, v)?;
    let active = p::u64(v, "active").ok_or_else(|| CmdError::Params("active: the 0-based variant".into()))?;
    let active = usize::try_from(active).unwrap_or(usize::MAX);
    with_data(s, ex, |d| d.active = active)
}

/// Rebuilds every exercise's data part from its data (`w`: the document's words), after the
/// repeated questions; a data part being edited on the page waits. Returns whether anything changed.
pub(super) fn sync_data_parts(s: &mut Session, w: &'static Words) -> bool {
    let mut changed = false;
    // The repeated questions may have changed size: read the structure again, so every range
    // below is current.
    let layout = scan(s);
    if layout.exercises.iter().any(|e| !e.data.items.is_empty()) {
        crate::cmd::calc::unit_color(s);
    }
    let shown = shown::shown(s, &layout);
    // A data part being edited on the page waits for the caret to leave it.
    let editing = data_line::pending(s, &layout, w, &shown);
    for (k, e) in layout.exercises.iter().enumerate().rev() {
        if editing.contains(&k) {
            continue;
        }
        let lines = e.data.lines(w, shown.get(k));
        match (e.data_blocks, lines.is_empty()) {
            (Some((from, to)), true) => {
                // Only blocks that are the generated data part are removed.
                let all_data = (from..=to).all(|i| layout.parts.get(i).is_some_and(|(_, part)| *part == Part::Data));
                if all_data && s.doc.body.get(from..=to).is_some() {
                    s.doc.body.drain(from..=to);
                    changed = true;
                }
            }
            (Some((from, to)), false) => {
                // Editable on the page (data_line.rs), never deleted.
                let mut ctl = opener(s, from, TAG_DATA).unwrap_or_else(|| control(TAG_DATA, w.data, ControlLock::SdtLocked));
                ctl.lock = ControlLock::SdtLocked;
                data_line::mark(&mut ctl, &lines);
                changed |= replace(s, from, to, generated(ctl, &lines));
            }
            (None, false) => {
                // After the statement; a quiz without one, or a title line holding it, after the title.
                let title_only = e.kind.quiz() || title_line::holds_statement(s, e.start);
                let Some(end) = e.text_blocks.map(|(_, end)| end).or_else(|| title_only.then_some(e.start)) else { continue };
                let mut ctl = control(TAG_DATA, w.data, ControlLock::SdtLocked);
                data_line::mark(&mut ctl, &lines);
                let new = generated(ctl, &lines);
                let at = (end + 1).min(s.doc.body.len());
                for (k, p) in new.into_iter().enumerate() {
                    s.doc.body.insert(at + k, para_block(p));
                }
                changed = true;
            }
            (None, true) => {}
        }
    }
    changed
}
