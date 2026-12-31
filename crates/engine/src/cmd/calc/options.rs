//! Calculation options: the overrides at equation, exercise and document scope, how they
//! resolve against the preferences, and the commands that set them.

use super::{recalculate_now, values};
use crate::{CmdError, CmdResult, Session, p};
use serde_json::{Value, json};
use std::sync::Arc;
use strix_calc::{Count, Layout, Options};
use wordcraft_doc::InlineObject;

/// `Document::passthrough` key holding the document's calculation options (JSON [`CalcOverrides`]).
pub const DOC_CALC_OPTIONS: &str = "strix:calc.options";

/// Calculation and number-format overrides at equation, exercise or document scope
/// (`Equazione > Esercizio > Documento > Prefs`, `docs/calc.md`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct CalcOverrides {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub digits: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub count: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub zeros: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub steps: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub layout: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub uncertainty: Option<String>,
    /// Decimal commas chosen for the document (`calc.recalculate {"decimalComma"}`): read and
    /// written by every later calculation. Document scope only.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub decimal_comma: Option<bool>,
    /// Results rounded to this step (`"0.05"`) in their shown unit, or `"none"` to cancel a wider
    /// scope's step ([`strix_calc::Step`]).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub step: Option<String>,
    /// Which way the step rounds: `nearest`, `up` (per eccesso), `down` (per difetto).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub step_mode: Option<String>,
    /// The calculation stays in the calculation but isn't printed (`calc.hide`; equation scope).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hidden: Option<bool>,
}

impl CalcOverrides {
    pub fn is_empty(&self) -> bool {
        self.digits.is_none()
            && self.count.is_none()
            && self.zeros.is_none()
            && self.steps.is_none()
            && self.layout.is_none()
            && self.uncertainty.is_none()
            && self.decimal_comma.is_none()
            && self.step.is_none()
            && self.step_mode.is_none()
            && self.hidden.is_none()
    }

    pub fn sanitize(&mut self) {
        if self.step.as_deref().is_some_and(|st| st != "none" && strix_calc::Step::parse(st, strix_calc::StepMode::Nearest).is_none()) {
            self.step = None;
        }
        if self.step_mode.as_deref().is_some_and(|m| strix_calc::StepMode::from_name(m).is_none()) {
            self.step_mode = None;
        }
        if self.uncertainty.as_deref().is_some_and(|u| strix_calc::UncertaintyMode::from_name(u).is_none()) {
            self.uncertainty = None;
        }
        if let Some(d) = &mut self.digits {
            *d = (*d).min(15);
        }
        if self.count.as_deref().is_some_and(|c| Count::from_name(c).is_none()) {
            self.count = None;
        }
        if self.layout.as_deref().is_some_and(|l| Layout::from_name(l).is_none()) {
            self.layout = None;
        }
    }

    pub fn from_prefs(prefs: &crate::Prefs) -> Self {
        Self {
            uncertainty: Some(strix_calc::UncertaintyMode::from_name(&prefs.calc_uncertainty).unwrap_or_default().name().into()),
            digits: Some(prefs.calc_digits.min(15)),
            count: Some(Count::from_name(&prefs.calc_count).unwrap_or_default().name().to_string()),
            zeros: Some(prefs.calc_zeros),
            steps: Some(prefs.calc_steps),
            layout: Some(Layout::from_name(&prefs.calc_layout).unwrap_or_default().name().to_string()),
            decimal_comma: None,
            step: None,
            step_mode: None,
            hidden: None,
        }
    }

    pub fn matches_default_options(&self) -> bool {
        self.digits.unwrap_or(3) == 3
            && self.count.as_deref().unwrap_or("auto") == "auto"
            && !self.zeros.unwrap_or(false)
            && !self.steps.unwrap_or(false)
            && self.layout.as_deref().unwrap_or("inline") == "inline"
            && self.uncertainty.as_deref().unwrap_or("max") == "max"
            && self.decimal_comma.is_none()
            && self.step.as_deref().is_none_or(|st| st == "none")
    }

    /// Takes every field `patch` sets over this one's.
    pub fn merge(&mut self, patch: &CalcOverrides) {
        fn take<T: Clone>(to: &mut Option<T>, from: &Option<T>) {
            if from.is_some() {
                to.clone_from(from);
            }
        }
        take(&mut self.digits, &patch.digits);
        take(&mut self.count, &patch.count);
        take(&mut self.zeros, &patch.zeros);
        take(&mut self.steps, &patch.steps);
        take(&mut self.layout, &patch.layout);
        take(&mut self.uncertainty, &patch.uncertainty);
        take(&mut self.decimal_comma, &patch.decimal_comma);
        take(&mut self.step, &patch.step);
        take(&mut self.step_mode, &patch.step_mode);
        take(&mut self.hidden, &patch.hidden);
    }

    /// Writes the fields preferences hold (digits, count, zeros, steps, layout, uncertainty)
    /// that are set here.
    pub fn write_prefs(&self, prefs: &mut crate::Prefs) {
        if let Some(d) = self.digits {
            prefs.calc_digits = d.min(15);
        }
        if let Some(c) = &self.count {
            prefs.calc_count.clone_from(c);
        }
        if let Some(z) = self.zeros {
            prefs.calc_zeros = z;
        }
        if let Some(st) = self.steps {
            prefs.calc_steps = st;
        }
        if let Some(l) = &self.layout {
            prefs.calc_layout.clone_from(l);
        }
        if let Some(u) = &self.uncertainty {
            prefs.calc_uncertainty.clone_from(u);
        }
    }

    pub fn apply_to(&self, o: &mut Options) {
        if let Some(u) = self.uncertainty.as_deref().and_then(strix_calc::UncertaintyMode::from_name) {
            o.uncertainty = u;
        }
        if let Some(d) = self.digits {
            o.digits = d.min(15);
        }
        if let Some(c) = self.count.as_deref().and_then(Count::from_name) {
            o.count = c;
        }
        if let Some(z) = self.zeros {
            o.zeros = z;
        }
        if let Some(st) = self.steps {
            o.steps = st;
        }
        if let Some(l) = self.layout.as_deref().and_then(Layout::from_name) {
            o.layout = l;
        }
        if let Some(c) = self.decimal_comma {
            o.decimal_comma = c;
        }
        // The mode alone changes a wider scope's step's direction; a step takes this scope's
        // mode, else the wider one's.
        let mode = self.step_mode.as_deref().and_then(strix_calc::StepMode::from_name);
        match self.step.as_deref() {
            Some("none") => o.step = None,
            Some(st) => {
                let mode = mode.or(o.step.map(|w| w.mode)).unwrap_or_default();
                if let Some(step) = strix_calc::Step::parse(st, mode) {
                    o.step = Some(step);
                }
            }
            None => {
                if let (Some(m), Some(step)) = (mode, o.step.as_mut()) {
                    step.mode = m;
                }
            }
        }
    }
}

pub(crate) fn doc_overrides(doc: &wordcraft_doc::Document) -> Option<CalcOverrides> {
    let bytes = doc.passthrough.get(DOC_CALC_OPTIONS)?;
    let mut c: CalcOverrides = serde_json::from_slice(bytes).ok()?;
    c.sanitize();
    (!c.is_empty()).then_some(c)
}

pub(crate) fn set_doc_overrides(doc: &mut wordcraft_doc::Document, c: &CalcOverrides) {
    let mut clean = c.clone();
    clean.sanitize();
    if clean.is_empty() {
        doc.passthrough.remove(DOC_CALC_OPTIONS);
    } else if let Ok(bytes) = serde_json::to_vec(&clean) {
        doc.passthrough.insert(DOC_CALC_OPTIONS.into(), Arc::new(bytes));
    }
}

/// Stamps a newly created document with the current calculation preferences.
pub(crate) fn stamp_new_document(doc: &mut wordcraft_doc::Document, prefs: &crate::Prefs) {
    set_doc_overrides(doc, &CalcOverrides::from_prefs(prefs));
}

pub(super) fn parse_eq_overrides(raw: Option<&str>) -> Option<CalcOverrides> {
    let mut c: CalcOverrides = serde_json::from_str(raw?).ok()?;
    c.sanitize();
    (!c.is_empty()).then_some(c)
}

fn prefs_options(s: &Session) -> Options {
    let mut o = Options::default();
    CalcOverrides::from_prefs(&s.prefs).apply_to(&mut o);
    o
}

/// Document-level resolved options (`Document > Prefs`). Numbers are written with a decimal
/// point unless the document holds the choice of commas ([`CalcOverrides::decimal_comma`]).
pub(super) fn doc_options(s: &Session) -> Options {
    let mut o = prefs_options(s);
    if let Some(c) = doc_overrides(&s.doc) {
        c.apply_to(&mut o);
    }
    o
}

/// Effective calculation options at the caret (`Equazione > Esercizio > Documento > Prefs`).
pub fn resolved_options(s: &Session) -> Options {
    let mut o = doc_options(s);
    if let Some(ex) = super::exercise::exercise_at_caret(s)
        && let Some(c) = super::exercise::exercise_calc(s).get(&ex)
    {
        c.apply_to(&mut o);
    }
    if let Some(at) = super::equation::equation_at_caret(s)
        && let Some(para) = s.doc.para(at.story, &at.path)
        && let Some(InlineObject::Equation { math, .. }) = para.object_at(at.off)
        && let Some(c) = parse_eq_overrides(math.calc_opts.as_deref())
    {
        c.apply_to(&mut o);
    }
    o
}

pub(super) fn call_overrides(v: &Value) -> CalcOverrides {
    CalcOverrides {
        uncertainty: p::str(v, "uncertainty").and_then(strix_calc::UncertaintyMode::from_name).map(|u| u.name().into()),
        digits: p::u64(v, "digits").map(|d| u8::try_from(d.min(15)).unwrap_or(3)),
        count: p::str(v, "count").map(str::to_string),
        zeros: p::bool(v, "zeros"),
        steps: p::bool(v, "steps"),
        layout: p::str(v, "layout").and_then(Layout::from_name).map(|l| l.name().to_string()),
        // Never for one call only: what is written with commas is read with them afterwards.
        decimal_comma: None,
        // A step changes the values defined: it is set on an equation, an exercise or the
        // document (`calc.options`), so it stays with them.
        step: None,
        step_mode: None,
        hidden: None,
    }
}

/// The number format: the document/preferences, overridden by the call's parameters.
pub(super) fn options(s: &Session, v: &Value) -> Options {
    let mut o = doc_options(s);
    call_overrides(v).apply_to(&mut o);
    o
}

pub(super) fn apply_scoped_change(
    s: &mut Session,
    v: &Value,
    mutate: impl FnOnce(&mut CalcOverrides, Options),
    mutate_prefs: impl FnOnce(&mut crate::Prefs, Options),
) -> Result<&'static str, CmdError> {
    let reset = p::bool(v, "reset").unwrap_or(false);
    let current = resolved_options(s);
    match p::str(v, "scope") {
        Some("equation") => {
            let at = super::equation::equation_at_caret(s).ok_or_else(|| CmdError::Disabled("no equation at the caret".into()))?;
            let para = s.doc.para_mut(at.story, &at.path).map_err(|e| CmdError::Failed(e.to_string()))?;
            let Some(InlineObject::Equation { math, .. }) = para.object_at_mut(at.off) else {
                return Err(CmdError::Failed("no equation there".into()));
            };
            // The statement a calculation shows data as values from stays with it.
            let old = math.calc_opts.take();
            if !reset {
                let mut c = parse_eq_overrides(old.as_deref()).unwrap_or_default();
                mutate(&mut c, current);
                c.sanitize();
                math.calc_opts = (!c.is_empty()).then(|| serde_json::to_string(&c).unwrap_or_default());
            }
            math.calc_opts = values::keep_source(old.as_deref(), math.calc_opts.take());
            math.omml.clear();
            para.touch();
            Ok("equation")
        }
        Some("exercise") => {
            super::exercise::set_exercise_calc(s, v, |c| {
                if reset {
                    *c = CalcOverrides::default();
                } else {
                    mutate(c, current);
                }
            })?;
            Ok("exercise")
        }
        Some("prefs") => {
            if reset {
                CalcOverrides::from_prefs(&crate::Prefs::default()).write_prefs(&mut s.prefs);
            } else {
                let base = prefs_options(s);
                mutate_prefs(&mut s.prefs, base);
            }
            Ok("prefs")
        }
        Some("document") => {
            if reset {
                s.doc.passthrough.remove(DOC_CALC_OPTIONS);
            } else {
                let base = doc_options(s);
                let mut c = doc_overrides(&s.doc).unwrap_or_else(|| CalcOverrides::from_prefs(&s.prefs));
                mutate(&mut c, base);
                set_doc_overrides(&mut s.doc, &c);
            }
            Ok("document")
        }
        None => {
            if reset {
                s.doc.passthrough.remove(DOC_CALC_OPTIONS);
            } else {
                let base = doc_options(s);
                let mut c = doc_overrides(&s.doc).unwrap_or_else(|| CalcOverrides::from_prefs(&s.prefs));
                mutate(&mut c, base);
                set_doc_overrides(&mut s.doc, &c);
                mutate_prefs(&mut s.prefs, base);
            }
            Ok("document")
        }
        Some(_) => Err(CmdError::Params("scope is equation, exercise, document or prefs".into())),
    }
}

pub(super) fn set_steps(s: &mut Session, v: &Value) -> CmdResult {
    let explicit = p::bool(v, "value");
    let scope = apply_scoped_change(
        s,
        v,
        |c, base| c.steps = Some(explicit.unwrap_or(!base.steps)),
        |pr, base| pr.calc_steps = explicit.unwrap_or(!base.steps),
    )?;
    let report = recalculate_now(s);
    let eff = resolved_options(s);
    Ok(json!({"steps": eff.steps, "scope": scope, "recalculated": report}))
}

pub(super) fn set_layout(s: &mut Session, v: &Value) -> CmdResult {
    let explicit = match p::str(v, "value") {
        Some(name) => Some(Layout::from_name(name).ok_or_else(|| CmdError::Params("value is inline or lines".into()))?),
        None => None,
    };
    let pick = |base: Options| match explicit {
        Some(l) => l,
        None if base.layout == Layout::Lines => Layout::Inline,
        None => Layout::Lines,
    };
    let scope = apply_scoped_change(
        s,
        v,
        |c, base| c.layout = Some(pick(base).name().to_string()),
        |pr, base| pr.calc_layout = pick(base).name().to_string(),
    )?;
    let report = recalculate_now(s);
    let eff = resolved_options(s);
    Ok(json!({"layout": eff.layout.name(), "scope": scope, "recalculated": report}))
}

pub(super) fn set_options(s: &mut Session, v: &Value) -> CmdResult {
    let uncertainty = match v.get("uncertainty") {
        None => None,
        Some(value) => Some(
            value.as_str().and_then(strix_calc::UncertaintyMode::from_name).ok_or_else(|| CmdError::Params("uncertainty is max or rss".into()))?,
        ),
    };
    let digits = p::u64(v, "digits").map(|d| u8::try_from(d.min(15)).unwrap_or(3));
    let count = match p::str(v, "count") {
        Some(c) => Some(Count::from_name(c).ok_or_else(|| CmdError::Params("count is auto, decimals or significant".into()))?),
        None => None,
    };
    let zeros = p::bool(v, "zeros");
    let steps = p::bool(v, "steps");
    let step = step_param(v)?;
    let step_mode = match p::str(v, "stepMode") {
        Some(m) => Some(strix_calc::StepMode::from_name(m).ok_or_else(|| CmdError::Params("stepMode is nearest, up or down".into()))?),
        None => None,
    };
    if (step.is_some() || step_mode.is_some()) && p::str(v, "scope") == Some("prefs") {
        return Err(CmdError::Params("a rounding step is set for an equation, an exercise or the document, not in preferences".into()));
    }
    let layout = match p::str(v, "layout") {
        Some(name) => Some(Layout::from_name(name).ok_or_else(|| CmdError::Params("layout is inline or lines".into()))?),
        None => None,
    };
    let patch = CalcOverrides {
        uncertainty: uncertainty.map(|u| u.name().to_string()),
        digits,
        count: count.map(|c| c.name().to_string()),
        zeros,
        steps,
        layout: layout.map(|l| l.name().to_string()),
        step,
        step_mode: step_mode.map(|m| m.name().to_string()),
        ..CalcOverrides::default()
    };
    let scope = apply_scoped_change(s, v, |c, _| c.merge(&patch), |pr, _| patch.write_prefs(pr))?;
    let report = recalculate_now(s);
    let eff = resolved_options(s);
    Ok(json!({
        "uncertainty": eff.uncertainty.name(),
        "digits": eff.digits,
        "count": eff.count.name(),
        "zeros": eff.zeros,
        "steps": eff.steps,
        "layout": eff.layout.name(),
        "step": eff.step.map(strix_calc::Step::text),
        "stepMode": eff.step.map(|st| st.mode.name()),
        "scope": scope,
        "recalculated": report
    }))
}

/// The `step` of `calc.options` and `calc.result`: a positive number (or its text) as
/// [`strix_calc::Step::text`] writes it, or `"none"` (from `"none"`, null or 0) to take a wider
/// scope's step off; `None` when not given.
pub(crate) fn step_param(v: &Value) -> Result<Option<String>, CmdError> {
    Ok(match v.get("step") {
        None => None,
        Some(Value::Null) => Some("none".to_string()),
        Some(Value::String(t)) if t.trim() == "none" => Some("none".to_string()),
        Some(value) => {
            let text = match value {
                Value::Number(n) => n.to_string(),
                Value::String(t) => t.trim().replace(',', "."),
                _ => String::new(),
            };
            if text == "0" {
                Some("none".to_string())
            } else {
                let parsed = strix_calc::Step::parse(&text, strix_calc::StepMode::Nearest).ok_or_else(|| {
                    CmdError::Params("step: a positive number such as 0.05 (at most 6 significant digits, 1e-9 to 1e9), or none".into())
                })?;
                Some(parsed.text())
            }
        }
    })
}
