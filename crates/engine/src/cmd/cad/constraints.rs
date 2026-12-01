//! Commands for geometric constraints and driving dimensions on the selected drawing.

use std::collections::HashSet;
use std::sync::Arc;

use serde::Deserialize;
use serde_json::{Value, json};
use strix_cad::{Constraint, ConstraintKind, Drawing, MAX_CONSTRAINTS, Num, SolveReport};
use wordcraft_doc::{InlineObject, Pos};

use super::{drawing_to_change, selected_source, store};
use crate::cmd::calc;
use crate::{CmdError, CmdResult, CommandSpec, Session};

pub(super) fn specs(selected: fn(&Session) -> Option<&'static str>) -> [CommandSpec; 4] {
    let location = "CAD Picture Format › Constraints";
    [
        CommandSpec::new("cad.constrain", "Add CAD Constraint", location, constrain)
            .when(selected)
            .params(r#"{"type": "horizontal|vertical|parallel|perpendicular|coincident|tangent|equal|fixed|distance|radius|angle", "on": [ref, …], "value"?: number|string (required for distance, radius and angle)} → {"id", "report"}. Saves only if the constraints can be met"#),
        CommandSpec::new("cad.constraints", "CAD Constraints", location, list)
            .pure()
            .when(selected)
            .params(r#"→ {"constraints": […], "report"}: lists and checks the selected drawing's constraints"#),
        CommandSpec::new("cad.setConstraint", "Set CAD Constraint", location, set)
            .when(selected)
            .params(r#"{"id": string, "value"?: number|string} → {"id", "report"}. Changes a driving dimension. Omit value to read its report"#),
        CommandSpec::new("cad.unconstrain", "Remove CAD Constraint", location, remove)
            .when(selected)
            .params(r#"{"id": string} | {"on": string (whole entity reference)} → {"removed": [id, …]}"#),
    ]
}

fn value_param(v: &Value) -> Result<Option<Num>, CmdError> {
    v.get("value")
        .map(|value| {
            let why = || CmdError::Params("value: a number or a calculation expression".into());
            if value
                .as_str()
                .is_some_and(|s| s.trim().is_empty() || s.chars().take(strix_calc::MAX_INPUT_CHARS + 1).count() > strix_calc::MAX_INPUT_CHARS)
            {
                return Err(why());
            }
            Num::deserialize(value).map_err(|_| why())
        })
        .transpose()
}

fn constrain(s: &mut Session, v: &Value) -> CmdResult {
    let (pos, mut d) = drawing_to_change(s)?;
    if d.constraints.len() >= MAX_CONSTRAINTS {
        return Err(CmdError::Params(format!("a drawing can hold at most {MAX_CONSTRAINTS} constraints")));
    }
    let name = v.get("type").and_then(Value::as_str).ok_or_else(|| CmdError::Params("type: a constraint name".into()))?;
    let value = value_param(v)?;
    let has_value = value.is_some();
    let kind = ConstraintKind::parse(name, value)
        .filter(|kind| kind.value().is_some() == has_value)
        .ok_or_else(|| CmdError::Params("type and value: a geometric constraint, or distance, radius or angle with a value".into()))?;
    let why = || CmdError::Params("on: geometry references that fit the constraint type (at most 64)".into());
    let refs = v.get("on").and_then(Value::as_array).filter(|r| (1..=64).contains(&r.len())).ok_or_else(why)?;
    let on = refs.iter().map(|r| r.as_str().map(str::to_owned).ok_or_else(why)).collect::<Result<_, _>>()?;
    let count = d.constraints.len();
    d.constraints.push(Constraint { id: String::new(), kind, on });
    // The model validates the shapes and canonicalizes the references and the new id.
    d.sanitize();
    let id = d.constraints.get(count).ok_or_else(why)?.id.clone();
    solve_and_store(s, &pos, d, &id)
}

fn set(s: &mut Session, v: &Value) -> CmdResult {
    let (pos, mut d) = drawing_to_change(s)?;
    let id = v.get("id").and_then(Value::as_str).ok_or_else(|| CmdError::Params("id: a driving dimension's id".into()))?;
    let kind = d.constraints.iter_mut().find(|c| c.id == id).map(|c| &mut c.kind);
    let Some(ConstraintKind::Distance { value: old } | ConstraintKind::Radius { value: old } | ConstraintKind::Angle { value: old }) = kind else {
        return Err(CmdError::Params("id: no driving dimension with that id".into()));
    };
    let Some(value) = value_param(v)? else {
        let (d, errors) = evaluate_selected(s, d);
        return Ok(json!({"id": id, "report": report_json(&constraint_report(&d, &errors))}));
    };
    *old = value;
    solve_and_store(s, &pos, d, id)
}

fn list(s: &mut Session, v: &Value) -> CmdResult {
    if !v.is_null() && !v.as_object().is_some_and(serde_json::Map::is_empty) {
        return Err(CmdError::Params("cad.constraints takes no parameters".into()));
    }
    let (_, d) = drawing_to_change(s)?;
    let (d, errors) = evaluate_selected(s, d);
    let report = constraint_report(&d, &errors);
    Ok(json!({"constraints": d.constraints, "report": report_json(&report)}))
}

fn evaluate_selected(s: &Session, d: Drawing) -> (Drawing, Vec<(String, String)>) {
    match selected_source(s) {
        Some((_, source)) if !d.constraints.is_empty() => evaluate(s, &source, d),
        _ => (d, Vec::new()),
    }
}

fn remove(s: &mut Session, v: &Value) -> CmdResult {
    let (pos, d) = drawing_to_change(s)?;
    let (kept, removed) = match (v.get("id"), v.get("on")) {
        (Some(Value::String(id)), None) => {
            let mut kept = d.constraints.clone();
            kept.retain(|c| c.id != *id);
            if kept.len() == d.constraints.len() {
                return Err(CmdError::Params("id: no constraint with that id".into()));
            }
            (kept, vec![id.clone()])
        }
        (None, Some(Value::String(reference))) => without_entity(&d, reference)?,
        _ => return Err(CmdError::Params("give either id (a constraint id) or on (a whole entity reference)".into())),
    };
    if !removed.is_empty() {
        let (mut visible, _) = evaluate_selected(s, d);
        visible.constraints = kept;
        save(s, &pos, &visible)?;
    }
    Ok(json!({"removed": removed}))
}

/// The id of a whole entity in the short or explicit reference form.
fn whole_entity_id(reference: &str) -> Option<String> {
    let Some(rest) = reference.strip_prefix('=') else { return Some(reference.to_owned()) };
    let mut id = String::new();
    let mut chars = rest.chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' => id.push(chars.next()?),
            '.' => return None,
            _ => id.push(c),
        }
    }
    Some(id)
}

fn without_entity(d: &Drawing, reference: &str) -> Result<(Vec<Constraint>, Vec<String>), CmdError> {
    let id = whole_entity_id(reference)
        .filter(|id| d.entities.iter().any(|e| e.id == *id))
        .ok_or_else(|| CmdError::Params("on: a whole entity in the drawing".into()))?;
    // Let the model identify which constraints depend on this entity and any of its parts.
    let mut probe = d.clone();
    probe.entities.retain(|e| e.id != id);
    probe.sanitize();
    let kept: HashSet<_> = probe.constraints.iter().map(|c| c.id.as_str()).collect();
    let removed = d.constraints.iter().filter(|c| !kept.contains(c.id.as_str())).map(|c| c.id.clone()).collect();
    Ok((probe.constraints, removed))
}

/// Evaluate a candidate in an isolated document at the selected object's position, using the
/// same worksheet, expression units and solver as cad.get and page rendering.
fn solve_and_store(s: &mut Session, pos: &Pos, candidate: Drawing, id: &str) -> CmdResult {
    let source: Arc<str> = candidate.save_json().map_err(CmdError::Failed)?.into();
    let mut preview = s.fork_in_memory();
    let para = preview.doc.para_mut(pos.story, &pos.path)?;
    let Some(InlineObject::Graphic { graphic, .. }) = para.object_at_mut(pos.off) else {
        return Err(CmdError::Failed("the drawing vanished".into()));
    };
    Arc::make_mut(graphic).cad = Some(source.clone());
    let (solved, errors) = evaluate(&preview, &source, candidate);
    if errors.iter().any(|(failed, why)| failed == id && dimension_error(why)) {
        return Err(CmdError::Params("value: the driving dimension's expression did not evaluate".into()));
    }
    let report = constraint_report(&solved, &errors);
    if report.converged {
        save(s, pos, &solved)?;
    }
    Ok(json!({"id": id, "report": report_json(&report)}))
}

fn evaluate(s: &Session, source: &Arc<str>, mut d: Drawing) -> (Drawing, Vec<(String, String)>) {
    if let Some(errors) = calc::cad_errors(s, source)
        && let Some(resolved) = calc::resolved_cad(s, source)
    {
        return (resolved.0.clone(), errors);
    }
    let errors = d.resolve(&strix_calc::Worksheet::new(calc::options_now(s)));
    (d, errors)
}

fn dimension_error(why: &str) -> bool {
    why.starts_with("the constraint's value didn't evaluate")
}

fn constraint_report(d: &Drawing, errors: &[(String, String)]) -> SolveReport {
    // Drawing::resolve reports conflicts by id and keeps the previous geometry on failure.
    // A check on that geometry alone would miss the satisfied side of a conflict.
    let failed: HashSet<_> = errors
        .iter()
        .filter(|(_, why)| dimension_error(why) || why.starts_with("constraint can't be met with the new values"))
        .map(|(id, _)| id.as_str())
        .collect();
    let mut report = d.check_constraints();
    if !failed.is_empty() {
        let unmet: HashSet<_> = report.unsatisfied.iter().map(String::as_str).chain(failed.iter().copied()).collect();
        report.unsatisfied = d.constraints.iter().filter(|c| unmet.contains(c.id.as_str())).map(|c| c.id.clone()).collect();
        report.redundant.retain(|id| !failed.contains(id.as_str()));
        report.dependent.retain(|id| !failed.contains(id.as_str()));
        report.converged = false;
    }
    report
}

fn save(s: &mut Session, pos: &Pos, d: &Drawing) -> Result<(), CmdError> {
    d.save_json().map_err(CmdError::Failed)?;
    store(s, pos, d)
}

fn report_json(report: &SolveReport) -> Value {
    json!({
        "converged": report.converged,
        "unsatisfied": report.unsatisfied,
        "redundant": report.redundant,
        "dependent": report.dependent,
        "iterations": report.iterations,
        "unchecked": report.unchecked,
    })
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};
    use wordcraft_doc::Document;

    use crate::{CmdError, Selection, Session};

    fn insert_line(s: &mut Session) {
        s.run(
            "insert.cad",
            &json!({
                "drawing": {"unit": "mm", "scale": 50, "entities": [{"id": "e1", "type": "line", "a": [0, 0], "b": [1000, 500]}]}
            }),
        )
        .unwrap();
    }

    fn line() -> Session {
        let mut s = Session::new(Document::new());
        insert_line(&mut s);
        s
    }

    fn drawing(s: &mut Session) -> Value {
        s.run("cad.get", &json!({})).unwrap()["drawing"].clone()
    }

    fn line_length(s: &mut Session) -> f64 {
        let d = drawing(s);
        let line = &d["entities"][0];
        let delta = |i: usize| line["b"][i].as_f64().unwrap() - line["a"][i].as_f64().unwrap();
        delta(0).hypot(delta(1))
    }

    fn constrain(s: &mut Session, kind: &str) -> Value {
        s.run("cad.constrain", &json!({"type": kind, "on": ["e1"]})).unwrap()
    }

    #[test]
    fn horizontal_is_saved_and_undone_in_one_step() {
        let mut s = line();
        let before = drawing(&mut s);
        let undo = s.undo_history().len();
        let applied = constrain(&mut s, "horizontal");
        assert_eq!(applied["report"]["converged"], true);
        let after = drawing(&mut s);
        let line = &after["entities"][0];
        assert!((line["a"][1].as_f64().unwrap() - line["b"][1].as_f64().unwrap()).abs() < 1e-6, "{line}");
        assert_eq!(after["constraints"], json!([{"id": applied["id"], "type": "horizontal", "on": ["e1"]}]));
        assert_eq!(s.undo_history().len(), undo + 1);
        s.run("edit.undo", &json!({})).unwrap();
        assert_eq!(drawing(&mut s), before);
    }

    #[test]
    fn driving_distance_uses_calculations_before_the_drawing() {
        let mut s = Session::new(Document::new());
        s.run("calc.insert", &json!({"text": "L := 3 m"})).unwrap();
        s.run("text.newParagraph", &json!({})).unwrap();
        insert_line(&mut s);
        let selection = s.sel.clone();
        s.sel = Selection::caret(selection.focus.clone());
        s.run("text.newParagraph", &json!({})).unwrap();
        s.run("calc.insert", &json!({"text": "L := 9 m"})).unwrap();
        s.sel = selection;

        let applied = s.run("cad.constrain", &json!({"type": "distance", "on": ["e1"], "value": "L"})).unwrap();
        assert_eq!(applied["report"]["converged"], true, "{applied}");
        assert!((line_length(&mut s) - 3000.0).abs() < 1e-6);
        let undo = s.undo_history().len();
        let read = s.run("cad.setConstraint", &json!({"id": applied["id"]})).unwrap();
        assert_eq!(read["report"]["converged"], true, "{read}");
        assert_eq!(s.undo_history().len(), undo);
        let edited = s.run("cad.setConstraint", &json!({"id": applied["id"], "value": "L/2"})).unwrap();
        assert_eq!(edited["report"]["converged"], true, "{edited}");
        assert!((line_length(&mut s) - 1500.0).abs() < 1e-6);
        assert_eq!(drawing(&mut s)["constraints"][0]["value"], "L/2");
        s.run("edit.undo", &json!({})).unwrap();
        assert!((line_length(&mut s) - 3000.0).abs() < 1e-6);
        assert_eq!(drawing(&mut s)["constraints"][0]["value"], "L");
    }

    #[test]
    fn conflict_reports_both_constraints_and_leaves_source_and_undo_intact() {
        let mut s = line();
        let first = constrain(&mut s, "horizontal");
        let before = super::super::selected_source(&s).unwrap().1;
        let undo = s.undo_history().len();
        let rejected = constrain(&mut s, "vertical");
        assert_eq!(rejected["report"]["converged"], false, "{rejected}");
        assert_eq!(rejected["report"]["unsatisfied"], json!([first["id"], rejected["id"]]));
        assert_eq!(super::super::selected_source(&s).unwrap().1, before);
        assert_eq!(s.undo_history().len(), undo);
    }

    #[test]
    fn listing_is_pure_and_removing_one_constraint_is_undoable() {
        let mut s = line();
        let applied = constrain(&mut s, "horizontal");
        let before = drawing(&mut s);
        let undo = s.undo_history().len();
        let listed = s.run("cad.constraints", &json!({})).unwrap();
        assert_eq!(listed["constraints"], before["constraints"]);
        assert_eq!(listed["report"]["converged"], true);
        assert_eq!(listed["report"]["iterations"], 0);
        assert_eq!(drawing(&mut s), before);
        assert_eq!(s.undo_history().len(), undo);
        s.run("cad.unconstrain", &json!({"id": applied["id"]})).unwrap();
        let listed = s.run("cad.constraints", &json!({})).unwrap();
        assert_eq!(listed["constraints"], json!([]));
        assert_eq!(drawing(&mut s)["entities"], before["entities"]);
        s.run("edit.undo", &json!({})).unwrap();
        assert_eq!(drawing(&mut s), before);
    }

    #[test]
    fn removing_by_entity_includes_its_parts_without_taking_dotted_ids() {
        let mut s = line();
        // A loaded drawing can have custom ids. cad.add always assigns a fresh eN id.
        let mut source = drawing(&mut s);
        source["entities"].as_array_mut().unwrap().push(json!({"id": "e1.a", "type": "point", "p": [0, 0]}));
        s.run("cad.set", &json!({"drawing": source})).unwrap();
        let part = s.run("cad.constrain", &json!({"type": "fixed", "on": ["=e1.a"]})).unwrap();
        let dotted = s.run("cad.constrain", &json!({"type": "fixed", "on": ["e1.a"]})).unwrap();
        let removed = s.run("cad.unconstrain", &json!({"on": "e1"})).unwrap();
        assert_eq!(removed["removed"], json!([part["id"]]));
        let listed = s.run("cad.constraints", &json!({})).unwrap();
        assert_eq!(listed["constraints"][0]["id"], dotted["id"]);
        s.run("cad.unconstrain", &json!({"on": "=e1\\.a"})).unwrap();
        assert_eq!(s.run("cad.constraints", &json!({})).unwrap()["constraints"], json!([]));
    }

    #[test]
    fn commands_require_a_selected_drawing() {
        let mut s = line();
        s.sel = Selection::caret(s.sel.focus.clone());
        s.run("text.newParagraph", &json!({})).unwrap();
        for id in ["cad.constrain", "cad.constraints", "cad.setConstraint", "cad.unconstrain"] {
            assert!(matches!(s.run(id, &json!({})), Err(CmdError::Disabled(_))), "{id}");
        }
    }

    #[test]
    fn conflicting_new_dimension_value_keeps_the_previous_value() {
        let mut s = line();
        constrain(&mut s, "fixed");
        let distance = line_length(&mut s);
        let added = s.run("cad.constrain", &json!({"type": "distance", "on": ["e1"], "value": distance})).unwrap();
        let before = drawing(&mut s);
        let undo = s.undo_history().len();
        let edited = s.run("cad.setConstraint", &json!({"id": added["id"], "value": 500})).unwrap();
        assert_eq!(edited["report"]["converged"], false);
        assert!(edited["report"]["unsatisfied"].as_array().unwrap().contains(&added["id"]));
        assert_eq!(drawing(&mut s), before);
        assert_eq!(s.undo_history().len(), undo);
    }

    #[test]
    fn junk_parameters_are_rejected_on_a_selected_drawing() {
        let mut s = line();
        let fixed = constrain(&mut s, "fixed");
        let before = drawing(&mut s);
        for (id, params) in [
            ("cad.constrain", json!({"type": "fixed", "on": [true]})),
            ("cad.constrain", json!({"type": "horizontal", "on": ["missing"]})),
            ("cad.constrain", json!({"type": "radius", "on": ["e1"], "value": 1})),
            ("cad.constrain", json!({"type": "horizontal", "on": ["e1"], "value": 1})),
            ("cad.constrain", json!({"type": "distance", "on": ["e1"]})),
            ("cad.constrain", json!({"type": "distance", "on": ["e1"], "value": "undefinedLength"})),
            ("cad.constraints", json!({"on": "e1"})),
            ("cad.setConstraint", json!({"id": fixed["id"], "value": 1})),
            ("cad.setConstraint", json!({"id": 123, "value": []})),
            ("cad.unconstrain", json!({"id": fixed["id"], "on": "e1"})),
            ("cad.unconstrain", json!({"on": "missing"})),
            ("cad.unconstrain", json!({"id": "missing"})),
            ("cad.unconstrain", json!([])),
        ] {
            let result = s.run(id, &params);
            assert!(matches!(result, Err(CmdError::Params(_))), "{id} {params}: {result:?}");
        }
        assert_eq!(drawing(&mut s), before);
    }
}
