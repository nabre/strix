//! Expected values for calculation questions.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use strix_calc::{Quantity, Worksheet};

use super::{Exercise, MAX_DATA_TEXT, MAX_VARIANTS};
use crate::cmd::calc::eval_exercise_variant;
use crate::{CmdError, Session};

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(untagged)]
enum ExpectedValue {
    Shared(String),
    ByVariant(BTreeMap<String, String>),
}

/// The expected quantity as entered, and the optional tolerance for its comparison.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub(super) struct Expected {
    value: ExpectedValue,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    tolerance: Option<String>,
}

fn params(message: &str) -> CmdError {
    CmdError::Params(format!("expected: {message}"))
}

fn text(value: &Value) -> Option<&str> {
    value.as_str().map(str::trim).filter(|s| bounded(s))
}

fn bounded(s: &str) -> bool {
    !s.is_empty()
        && s.chars().take(MAX_DATA_TEXT + 1).count() <= MAX_DATA_TEXT
        && !s.contains(|c: char| c.is_control() || c == wordcraft_doc::para::OBJ)
}

pub(super) fn variant_name(ex: &Exercise, index: usize) -> &str {
    ex.data.variants.get(index).map_or("A", String::as_str)
}

impl Expected {
    pub(super) fn parse(raw: &Value) -> Result<Option<Self>, CmdError> {
        if raw.is_null() {
            return Ok(None);
        }
        let invalid = || params("provide a value or a map of variant names to values");
        let object = raw.as_object().ok_or_else(invalid)?;
        let value = object.get("value").ok_or_else(invalid)?;
        let value = if let Some(shared) = text(value) {
            ExpectedValue::Shared(shared.to_string())
        } else {
            let map = value.as_object().filter(|map| (1..=MAX_VARIANTS).contains(&map.len())).ok_or_else(invalid)?;
            let mut values = BTreeMap::new();
            for (name, entry) in map {
                let entry = text(entry).filter(|_| bounded(name)).ok_or_else(invalid)?;
                values.insert(name.clone(), entry.to_string());
            }
            ExpectedValue::ByVariant(values)
        };
        let tolerance = object
            .get("tolerance")
            .filter(|v| !v.is_null())
            .map(|v| text(v).map(str::to_string).ok_or_else(|| params("tolerance needs a percentage or a quantity")))
            .transpose()?;
        Ok(Some(Self { value, tolerance }))
    }

    /// Limits on settings loaded from a document.
    pub(super) fn is_bounded(&self) -> bool {
        self.tolerance.as_deref().is_none_or(bounded)
            && match &self.value {
                ExpectedValue::Shared(value) => bounded(value),
                ExpectedValue::ByVariant(map) => {
                    (1..=MAX_VARIANTS).contains(&map.len()) && map.iter().all(|(name, value)| bounded(name) && bounded(value))
                }
            }
    }

    /// The tolerance as entered (`1%`, `0.1 cm`).
    pub(super) fn tolerance(&self) -> Option<&str> {
        self.tolerance.as_deref()
    }

    pub(super) fn value_for(&self, variant: &str) -> Option<&str> {
        match &self.value {
            ExpectedValue::Shared(value) => Some(value),
            ExpectedValue::ByVariant(map) => map.get(variant).map(String::as_str),
        }
    }

    /// Validate every supplied quantity and compare its dimension with the result, when available.
    pub(super) fn validate(&self, s: &Session, ex: &Exercise, exercise: usize, question: u32) -> Result<(), CmdError> {
        match &self.value {
            ExpectedValue::Shared(value) => {
                let comparison = self.comparison(value)?;
                Self::validate_variants(s, ex, exercise, question, |_| Some(comparison))
            }
            ExpectedValue::ByVariant(map) => {
                let comparisons =
                    map.iter().map(|(name, value)| Ok((name.as_str(), self.comparison(value)?))).collect::<Result<BTreeMap<_, _>, CmdError>>()?;
                Self::validate_variants(s, ex, exercise, question, |name| comparisons.get(name).copied())
            }
        }
    }

    fn validate_variants(
        s: &Session,
        ex: &Exercise,
        exercise: usize,
        question: u32,
        comparison: impl Fn(&str) -> Option<Comparison>,
    ) -> Result<(), CmdError> {
        for index in 0..ex.data.variants.len().max(1) {
            let name = variant_name(ex, index);
            let Some(check) = comparison(name) else { continue };
            let statements: Vec<_> = ex.data.items.iter().map(|item| item.statement_in(index)).filter(|stmt| !stmt.is_empty()).collect();
            let eval = eval_exercise_variant(s, exercise, &statements);
            if eval.answers.get(&question).into_iter().flatten().filter_map(|(_, quantity)| *quantity).any(|q| q.dim != check.target.dim) {
                return Err(params(&format!("variant {name} has a result in incompatible units")));
            }
        }
        Ok(())
    }

    pub(super) fn comparison(&self, value: &str) -> Result<Comparison, CmdError> {
        let ws = Worksheet::new(strix_calc::Options { decimal_comma: true, ..Default::default() });
        let target = quantity(&ws, value).ok_or_else(|| params("value needs a finite scalar quantity"))?;
        let tolerance = match self.tolerance.as_deref() {
            None => Tolerance::Absolute(0.0),
            Some(text) if text.ends_with('%') => {
                let percent = text.strip_suffix('%').and_then(|s| s.trim().replace(',', ".").parse::<f64>().ok());
                let percent = percent.filter(|p| p.is_finite() && *p >= 0.0).ok_or_else(|| params("tolerance needs a nonnegative percentage"))?;
                Tolerance::Relative(percent / 100.0)
            }
            Some(text) => {
                // `℃` and `℉` are spelled out first, as the calc lexer reads them: neither the split
                // nor the unit table knows them, and the expression below would take `1 ℃` as the
                // temperature 274.15 K instead of the size of one degree.
                let text = text.replace('\u{2103}', "°C").replace('\u{2109}', "°F");
                let (number, unit) = super::data_line::split_value_unit(&text);
                let delta = if let Some(unit) = strix_calc::unit(&unit) {
                    // A tolerance in degrees uses the size of a degree without the scale's offset.
                    quantity(&ws, &number).and_then(|number| number.try_mul(unit).ok())
                } else {
                    quantity(&ws, &text)
                };
                let delta = delta
                    .filter(|delta| delta.dim == target.dim && delta.value >= 0.0)
                    .ok_or_else(|| params("tolerance needs a nonnegative quantity compatible with the expected value"))?;
                Tolerance::Absolute(delta.value)
            }
        };
        Ok(Comparison { target, tolerance })
    }
}

fn quantity(ws: &Worksheet, text: &str) -> Option<Quantity> {
    match ws.eval_expr(text).ok()? {
        strix_calc::Value::Scalar(q) if q.value.is_finite() => Some(q),
        _ => None,
    }
}

#[derive(Clone, Copy)]
enum Tolerance {
    Absolute(f64),
    Relative(f64),
}

#[derive(Clone, Copy)]
pub(super) struct Comparison {
    target: Quantity,
    tolerance: Tolerance,
}

impl Comparison {
    pub(super) fn matches(self, actual: Option<Quantity>) -> bool {
        let Some(actual) = actual.filter(|q| q.dim == self.target.dim && q.value.is_finite()) else { return false };
        let scale = self.target.value.abs().max(actual.value.abs());
        if scale == 0.0 {
            return true;
        }
        // Normalize first to avoid overflow for opposite signs and very large tolerances.
        let target = self.target.value / scale;
        let difference = (actual.value / scale - target).abs();
        let limit = match self.tolerance {
            Tolerance::Absolute(delta) => delta / scale,
            Tolerance::Relative(fraction) => fraction * target.abs(),
        };
        // Unit conversions and calculations can differ by a few floating-point rounding steps.
        difference <= limit + 4.0 * f64::EPSILON
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};
    use wordcraft_doc::{Block, Document, Pos, StoryRef, para::OBJ};

    use super::super::{body_path, items, scan};
    use crate::{CmdError, Selection, Session};

    fn run(s: &mut Session, id: &str, v: Value) -> Value {
        s.run(id, &v).unwrap_or_else(|e| panic!("{id}: {e}"))
    }

    fn area() -> Session {
        let mut s = Session::new(Document::from_text("Intro"));
        run(&mut s, "exercise.insert", json!({"kind": "calc", "questions": ["Find the area."]}));
        run(
            &mut s,
            "exercise.setData",
            json!({"exercise": 1, "data": {
                "items": [
                    {"symbol": "b", "description": "base", "unit": "cm", "values": ["5", "6"]},
                    {"symbol": "h", "description": "height", "unit": "cm", "values": ["3", "4"]}
                ],
                "variants": ["A", "B"],
                "active": 0
            }}),
        );
        let (start, _) = items::items(&s, &scan(&s), 0)[0].answer.unwrap();
        s.sel = Selection::caret(Pos::new(StoryRef::Body, body_path(start), OBJ.len_utf8()));
        run(&mut s, "calc.insert", json!({"text": "A = b·h = cm^2", "display": true}));
        run(&mut s, "exercise.resultsTable", json!({"exercise": 1, "on": true}));
        s
    }

    fn set(s: &mut Session, expected: Value) -> Value {
        run(s, "exercise.questions", json!({"exercise": 1, "question": 1, "expected": expected}))
    }

    fn row(s: &mut Session) -> Value {
        run(s, "exercise.resultsTable", json!({"exercise": 1}))["rows"][0].clone()
    }

    fn table_mark(s: &Session) -> String {
        let range =
            s.doc.control_ranges(StoryRef::Body).into_iter().find(|r| r.control.tag == super::super::results_table::TAG_RESULTS_TABLE).unwrap();
        let Block::Table(table) = &*s.doc.body[range.start.path.0[0] as usize + 1] else {
            panic!("missing results table");
        };
        table.rows[1].cells.last().unwrap().blocks[0].as_para().unwrap().plain_text()
    }

    fn issues(s: &mut Session) -> Vec<Value> {
        run(s, "exercise.check", json!({}))["issues"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|issue| issue["code"] == "expected_result_mismatch")
            .cloned()
            .collect()
    }

    #[test]
    fn compares_equal_quantities_across_units() {
        let mut s = area();
        assert_eq!(row(&mut s)["value"], "15");
        assert_eq!(row(&mut s)["unit"], "cm²");
        let expected = json!({"value": "0.0015 m^2"});
        assert_eq!(set(&mut s, expected.clone())["questions"][0]["expected"], expected);
        assert_eq!(row(&mut s)["expected"], "0.0015 m^2");
        assert_eq!(row(&mut s)["matches"], true);
        assert_eq!(table_mark(&s), "✓");
        run(&mut s, "exercise.questions", json!({"exercise": 1, "question": 1, "resultFormat": {"unit": "m^2", "decimals": 2}}));
        assert_eq!(row(&mut s)["value"], "0.00");
        assert_eq!(row(&mut s)["matches"], true);
    }

    #[test]
    fn checks_relative_tolerance_and_reports_where_to_jump() {
        let mut s = area();
        set(&mut s, json!({"value": "16 cm²", "tolerance": "1%"}));
        assert_eq!(row(&mut s)["matches"], false);
        assert_eq!(table_mark(&s), "✗");
        let question = items::items(&s, &scan(&s), 0)[0].question;
        let warnings = issues(&mut s);
        let a = warnings.iter().find(|i| i["variant"] == "A").unwrap();
        let pos = Pos::new(StoryRef::Body, body_path(question), 0);
        assert_eq!(a["pos"], json!(s.doc.clamp(&pos)));
        set(&mut s, json!({"value": "16 cm²", "tolerance": "10%"}));
        assert_eq!(row(&mut s)["matches"], true);
        let warnings = issues(&mut s);
        assert_eq!(warnings.len(), 1);
        assert_eq!(warnings[0]["variant"], "B");
        assert_eq!(table_mark(&s), "✓");
    }

    #[test]
    fn table_follows_the_active_variant_and_check_reads_every_variant() {
        let mut s = area();
        set(&mut s, json!({"value": {"A": "15 cm^2", "B": "24 cm^2"}}));
        assert_eq!(row(&mut s)["expected"], "15 cm^2");
        assert_eq!(row(&mut s)["matches"], true);
        run(&mut s, "exercise.variant", json!({"exercise": 1, "active": 1}));
        assert_eq!(row(&mut s)["expected"], "24 cm^2");
        assert_eq!(row(&mut s)["matches"], true);
        assert!(issues(&mut s).is_empty());
        set(&mut s, json!({"value": {"A": "16 cm^2", "B": "24 cm^2"}}));
        let warnings = issues(&mut s);
        assert_eq!(warnings.len(), 1);
        assert_eq!(warnings[0]["variant"], "A");
        assert_eq!(row(&mut s)["matches"], true);
        set(&mut s, json!({"value": {"A": "15 cm^2"}}));
        assert!(row(&mut s).get("expected").is_none());
        assert!(row(&mut s).get("matches").is_none());
        assert!(issues(&mut s).is_empty());
    }

    /// An exercise whose question gives a temperature, `T = 25 °C` in variant A.
    fn temperature() -> Session {
        let mut s = Session::new(Document::from_text("Intro"));
        run(&mut s, "exercise.insert", json!({"kind": "calc", "questions": ["Find the temperature."]}));
        run(
            &mut s,
            "exercise.setData",
            json!({"exercise": 1, "data": {
                "items": [{"symbol": "t", "description": "temperature", "unit": "°C", "values": ["25"]}],
                "variants": ["A"],
                "active": 0
            }}),
        );
        let (start, _) = items::items(&s, &scan(&s), 0)[0].answer.unwrap();
        s.sel = Selection::caret(Pos::new(StoryRef::Body, body_path(start), OBJ.len_utf8()));
        run(&mut s, "calc.insert", json!({"text": "T = t = °C", "display": true}));
        run(&mut s, "exercise.resultsTable", json!({"exercise": 1, "on": true}));
        s
    }

    #[test]
    fn a_temperature_tolerance_is_a_difference_whatever_the_degree_sign() {
        let mut s = temperature();
        assert_eq!(row(&mut s)["value"], "25");
        for degree in ["°C", "\u{2103}", "degC"] {
            set(&mut s, json!({"value": "20 °C", "tolerance": format!("1 {degree}")}));
            assert_eq!(row(&mut s)["matches"], false, "1 {degree}");
            assert_eq!(issues(&mut s).len(), 1, "1 {degree}");
            set(&mut s, json!({"value": "20 °C", "tolerance": format!("5 {degree}")}));
            assert_eq!(row(&mut s)["matches"], true, "5 {degree}");
            assert!(issues(&mut s).is_empty(), "5 {degree}");
        }
        for degree in ["°F", "\u{2109}", "degF"] {
            set(&mut s, json!({"value": "20 °C", "tolerance": format!("9 {degree}")}));
            assert_eq!(row(&mut s)["matches"], true, "9 {degree}");
            set(&mut s, json!({"value": "20 °C", "tolerance": format!("8 {degree}")}));
            assert_eq!(row(&mut s)["matches"], false, "8 {degree}");
        }
    }

    #[test]
    fn incompatible_units_and_hostile_expected_params_are_parameters_errors() {
        let mut s = area();
        let original = json!({"value": "15 cm^2"});
        set(&mut s, original.clone());
        for bad in [
            json!({"value": "3 kg"}),
            json!({"value": {"A": "15 cm^2", "B": "3 kg"}}),
            json!({"value": "15 cm^2", "tolerance": "3 kg"}),
            json!({"value": "15 cm^2", "tolerance": "-1%"}),
            json!({"value": "15 cm^2", "tolerance": "-1 cm^2"}),
            json!({"value": {"A": 15}}),
            json!({"value": []}),
            json!({"value": "(".repeat(100_000)}),
            json!({"tolerance": "1%"}),
            json!("15 cm^2"),
        ] {
            let result = s.run("exercise.questions", &json!({"exercise": 1, "question": 1, "expected": bad}));
            assert!(matches!(result, Err(CmdError::Params(_))), "{result:?}");
        }
        assert_eq!(run(&mut s, "exercise.questions", json!({"exercise": 1}))["questions"][0]["expected"], original);
        assert_eq!(row(&mut s)["matches"], true);
    }

    #[test]
    fn expected_survives_reopening_and_can_be_cleared() {
        let mut s = area();
        let expected = json!({"value": {"A": "14.9 cm^2", "B": "24 cm^2"}, "tolerance": "0.00001 m^2"});
        set(&mut s, expected.clone());
        for path in ["expected.docx", "expected.xmath"] {
            let bytes = crate::io::save_bytes(path, &s.doc).unwrap();
            let mut reopened = Session::new(crate::io::open_bytes(path, &bytes).unwrap());
            assert_eq!(run(&mut reopened, "exercise.questions", json!({"exercise": 1}))["questions"][0]["expected"], expected);
            assert_eq!(row(&mut reopened)["matches"], true);
            assert_eq!(set(&mut reopened, Value::Null)["questions"][0]["expected"], Value::Null);
            assert!(row(&mut reopened).get("matches").is_none());
            assert!(row(&mut reopened).get("expected").is_none());
        }
    }
}
