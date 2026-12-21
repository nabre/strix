//! The `calc.variables` command: the variables defined in the document and its exercises.

use super::{Item, Outcome, call_overrides, item_positions, options, run_sheet, session_items};
use crate::{CmdResult, Session};
use serde_json::{Value, json};
use strix_calc::Options;

fn defined_regions(found: &[Item], outcomes: &[Outcome], zones: &[Option<usize>], target_zone: Option<usize>) -> Vec<(String, usize)> {
    let mut defined_at: Vec<(String, usize)> = Vec::new();
    for (i, (item, outcome)) in found.iter().zip(outcomes).enumerate() {
        let top = match item {
            Item::Equation { top, .. } | Item::Table { top, .. } | Item::Cad { top, .. } | Item::Plot { top, .. } => *top,
        };
        if zones.get(top).copied().flatten() != target_zone {
            continue;
        }
        let names: Vec<String> = match outcome {
            Outcome::Equation(Some(r), _, _) if r.error.is_none() => r.name.iter().cloned().collect(),
            Outcome::Table(t, _) => t.columns.clone(),
            Outcome::Equation(..) | Outcome::Cad(..) | Outcome::Plot(..) => Vec::new(),
        };
        for name in names {
            defined_at.retain(|(n, _)| *n != name);
            defined_at.push((name, i));
        }
    }
    defined_at
}

#[allow(clippy::too_many_arguments)]
fn variable_json(
    doc: &wordcraft_doc::Document,
    scope_key: &str,
    name: &str,
    value: &strix_calc::Value,
    region: Option<usize>,
    fallback_pos: Option<&wordcraft_doc::Pos>,
    positions: &[wordcraft_doc::Pos],
    opts: &Options,
    unit_map: Option<&serde_json::Map<String, Value>>,
) -> Value {
    let pos = region.and_then(|idx| positions.get(idx)).or(fallback_pos).map(|p| super::pos_json(&doc.clamp(p)));
    let compat = strix_calc::compatible_units(value.dim());
    let shown = strix_calc::format_value(value, opts);
    let requested = unit_map.and_then(|m| m.get(&format!("{scope_key}:{name}")).or_else(|| m.get(name))).and_then(Value::as_str);
    let converted_pair =
        requested.and_then(|u| strix_calc::format_value_in(value, u, opts).ok().map(|(num, full)| (u.trim().to_string(), num, full)));
    match value.scalar() {
        Some(q) => {
            let (number, unit) = strix_calc::auto_unit(q.value, q.dim);
            let text = strix_calc::format_number(number, opts);
            let (sel_u, conv_text, conv) = converted_pair.unwrap_or_else(|| (unit.clone(), text.clone(), shown.clone()));
            json!({
                "name": name,
                "value": number,
                "text": text,
                "unit": unit,
                "si": q.value,
                "shown": shown,
                "region": region,
                "pos": pos,
                "compatibleUnits": compat,
                "selectedUnit": sel_u,
                "convertedText": conv_text,
                "converted": conv
            })
        }
        None => {
            let si: Vec<f64> = value.quantities().iter().map(|q| q.value).collect();
            let unit = strix_calc::display_unit(value.dim());
            let (sel_u, conv_text, conv) = converted_pair.unwrap_or_else(|| (unit.clone(), shown.clone(), shown.clone()));
            json!({
                "name": name,
                "value": si,
                "text": shown,
                "unit": unit,
                "si": si,
                "shown": shown,
                "region": region,
                "pos": pos,
                "compatibleUnits": compat,
                "selectedUnit": sel_u,
                "convertedText": conv_text,
                "converted": conv
            })
        }
    }
}

pub(super) fn variables(s: &mut Session, v: &Value) -> CmdResult {
    let opts = options(s, v);
    let call_c = call_overrides(v);
    let unit_map = v.get("units").and_then(Value::as_object);
    let found = session_items(s);
    let positions = item_positions(&s.doc.body);
    let zones = super::exercise::zones(s);
    let ex_calc = super::exercise::exercise_calc(s);
    let meta = super::exercise::sandbox_meta(s);
    let (sheets, outcomes) = run_sheet(&found, &opts, &zones, &super::exercise::seeds(s), &ex_calc, &call_c, None, &[]);
    let main_defined = defined_regions(&found, &outcomes, &zones, None);
    let list: Vec<Value> = sheets
        .main
        .scope()
        .iter()
        .map(|(name, value)| {
            let region = main_defined.iter().find(|(n, _)| n == name).map(|(_, i)| *i);
            variable_json(&s.doc, "document", name, value, region, None, &positions, &opts, unit_map)
        })
        .collect();
    let exercises: Vec<Value> = sheets
        .exercises
        .iter()
        .filter(|(_, ws)| ws.scope().iter().next().is_some())
        .map(|(&ex, ws)| {
            let mut z_opts = opts;
            if let Some(c) = ex_calc.get(&ex) {
                c.apply_to(&mut z_opts);
            }
            call_c.apply_to(&mut z_opts);
            let ex_defined = defined_regions(&found, &outcomes, &zones, Some(ex));
            let (title, variant, seed_pos) = meta.get(&ex).cloned().unwrap_or_else(|| (String::new(), None, wordcraft_doc::Pos::body(0, 0)));
            let scope_key = format!("exercise:{}", ex + 1);
            let vars: Vec<Value> = ws
                .scope()
                .iter()
                .map(|(name, value)| {
                    let region = ex_defined.iter().find(|(n, _)| n == name).map(|(_, i)| *i);
                    let fallback = region.is_none().then_some(&seed_pos);
                    variable_json(&s.doc, &scope_key, name, value, region, fallback, &positions, &z_opts, unit_map)
                })
                .collect();
            json!({
                "exercise": ex + 1,
                "title": title,
                "variant": variant,
                "variables": vars
            })
        })
        .collect();
    Ok(json!({"variables": list, "exercises": exercises}))
}
