//! Live calculations (docs/calc.md): calc regions are equations marked as calculated
//! (`Math::calc`, the Calculate button on an equation) whose linear text is a `strix-calc`
//! statement (`L = 4.5 m`, `M = q·L²/8`, `F = m·a`), and calculated tables (`TableProps::calc`,
//! Math › Tables › Calculated Table, then the Calculated Table tab): named columns with units, column formulas and
//! totals. Both are evaluated in reading order with one shared set of parameters, and results
//! are written back into the equations and cells. Other equations and tables are never read or
//! changed.

use serde_json::json;
use strix_calc::{Options, Worksheet};
use wordcraft_doc::InlineObject;
use wordcraft_doc::math::{Math, parse_linear, to_linear};
use wordcraft_doc::props::Rgb;

use crate::{CommandSpec, p};

use super::{cad, default_lang, equation, exercise, plot, pos_json, structure, table, table_style};

mod drawings;
mod hide;
mod options;
mod recalc;
mod result;
mod scan;
mod table_cmds;
mod typed;
mod units_style;
mod values;
mod variables;
pub(crate) use drawings::*;
pub use options::*;
pub(crate) use recalc::*;
pub use result::{CaretResult, caret_result};
pub(crate) use scan::*;
pub use table_cmds::*;
pub(crate) use units_style::*;
use variables::variables;

/// Deepest table nesting searched for regions.
const MAX_DEPTH: usize = 16;
/// Most regions evaluated in one document; later equations are left as they are.
const MAX_REGIONS: usize = 10_000;
/// Most cells read from one calculated table.
const MAX_TABLE_CELLS: usize = 100_000;

/// Builds the calculation command table: insert a region, recalculate, list the parameters.
pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("calc.insert", "Calculation", "Math › Calculations", insert)
            .params(r#"{"text": string (a statement: "L = 4.5 m", "M = q*L^2/8 =", "F = m*a"), "display"?: bool}"#),
        CommandSpec::new("calc.recalculate", "Recalculate", "Math › Calculations", |s, v| {
            let report = recalculate_with(s, v);
            Ok(report)
        })
        .params(r#"{"digits"?: n, "count"?: "auto|decimals|significant", "zeros"?: bool, "decimalComma"?: bool, "steps"?: bool, "layout"?: "inline|lines"} → {"regions": n, "tables": n, "changed": n, "errors": [{"region"|"table": n, "row"?, "col"?, "text", "error"}]}"#),
        CommandSpec::new("equation.calc", "Calculate", "Equation › Tools", toggle_equation)
            .when(|s| if super::equation::equation_at_caret(s).is_some() { None } else { Some("no equation at the caret") })
            .params(r#"{"value"?: bool (default: toggle)} → {"calc": bool, "recalculated"}: the equation at the caret is a calculation region"#),
        CommandSpec::new("calc.newEquations", "Calculate New Equations", "Math › Calculations", |s, v| {
            s.prefs.calc_new_equations = p::bool(v, "value").unwrap_or(!s.prefs.calc_new_equations);
            Ok(json!({"calcNewEquations": s.prefs.calc_new_equations}))
        })
        .pure()
        .params(r#"{"value"?: bool (default: toggle)}: new equations are calculation regions (a preference)"#),
        CommandSpec::new("calc.steps", "Show Steps", "Math › Number Display", set_steps)
            .params(r#"{"value"?: bool (default: toggle), "scope"?: "equation"|"exercise"|"document"|"prefs", "exercise"?: 1-based, "reset"?: bool} → formulas, solved equations and checks show their solution steps, laid out as calc.layout says"#),
        CommandSpec::new("calc.layout", "Result Layout", "Math › Number Display", set_layout)
            .params(r#"{"value"?: "inline" | "lines" (default: toggle), "scope"?: "equation"|"exercise"|"document"|"prefs", "exercise"?: 1-based, "reset"?: bool} → where results and steps go: inline (after ⇒ and = on the statement's line) or lines (one line each under the statement aligned at =); then recalculates"#),
        CommandSpec::new("calc.hide", "Hide Calculation", "Math › Calculation", hide::command)
            .when(|s| if super::equation::equation_at_caret(s).is_none() { Some("no equation at the caret") } else { hide::disabled(s) })
            .params(r#"{"value"?: bool (default: toggle)} → {"hidden", "recalculated"}: the calculation at the caret stays in the calculation but isn't printed (hidden text on it, and on its paragraph when it is alone there; Show All shows it)"#),
        CommandSpec::new("calc.result", "Result", "Math › Number Display", result::command)
            .when(result::disabled)
            .params(r#"{"unit"?: string (a unit of the result's quantity as written after =: "dm³", "L", "kN·m"; "auto" for the automatic one), "decimals"?: 0–15 | "auto", "step"?: number|"none" (rounded to a multiple of it in the shown unit), "stepMode"?: "nearest|up|down", "reset"?: bool (rounding back to the document's)} → {"unit", "shown", "units", "decimals", "step", "stepMode", "recalculated"}: the result of the calculation at the caret: the unit written after its = and its own rounding (the equation's options), then recalculates"#),
        CommandSpec::new("calc.resultInfo", "Result Info", "Math › Number Display", result::info)
            .pure()
            .when(result::disabled)
            .params(r#"→ {"unit": asked or null, "shown", "units": [units of its quantity], "decimals", "step", "stepMode"}: the result of the calculation at the caret and the units it can be shown in"#),
        CommandSpec::new("calc.options", "Number Format", "Math › Number Display", set_options)
            .params(r#"{"digits"?: 0–15, "count"?: "auto|decimals|significant", "zeros"?: bool, "steps"?: bool, "layout"?: "inline|lines", "uncertainty"?: "max|rss", "step"?: number|"none" (results rounded to a multiple of it in their shown unit, e.g. 0.05; not in prefs), "stepMode"?: "nearest|up|down" (up: per eccesso, down: per difetto), "scope"?: "equation"|"exercise"|"document"|"prefs", "exercise"?: 1-based, "reset"?: bool} → the format: how results are rounded and laid out (resolved as equation > exercise > document > prefs), then recalculates"#),
        CommandSpec::new("table.calc", "Calculated Table", "Calculated Table › Calculation", toggle_table)
            .when(|s| match calc_table_place(s) {
                Some(_) if caret_table_is_calc(s) => None,
                why => why,
            })
            .params(r#"{"value"?: bool (default: toggle)} → {"calc": bool, "recalculated"}: the table at the caret is calculated: header cells name its columns (`L [m]`, `M [kN·m] = q·L^2/8`), `Σ =` cells total them"#),
        CommandSpec::new("table.calcNames", "Data Table", "Calculated Table › Options", cell_names)
            .when(calc_table_place)
            .params(r#"{"value": "columnRow" | "rowColumn" | "none"} → {"names", "recalculated"}: the table at the caret is a data table (made calculated): every value is a parameter named by its column and its row's label (the first column), joined by a subscript: `F_A` (columnRow) or `A_F` (rowColumn)"#),
        CommandSpec::new("table.mathCells", "Cells as Equations", "Calculated Table › Options", math_cells)
            .when(calc_table_place)
            .params(r#"{"value"?: bool (default: toggle)} → {"math", "recalculated"}: the table at the caret (made calculated) shows every cell as an equation: names in italics, subscripts, units in the Unit style; off, the cells are text again"#),
        CommandSpec::new("table.calcIndex", "Ordinal Column", "Calculated Table › Rows & Columns", calc_index)
            .when(calc_table_place)
            .params(r#"{"value"?: bool (default: toggle)} → {"index": bool, "recalculated"}: the table at the caret (made calculated) gets a first column, column "0", headed "i", with its data rows' ordinal numbers (1, 2, 3…) written by the calculations and never read by them; off, that column goes"#),
        CommandSpec::new("table.calcTotal", "Column Total", "Calculated Table › Rows & Columns", calc_total)
            .when(calc_table_place)
            .params(r#"{"value"?: bool (default: toggle)} → {"total": bool, "recalculated"}: the column at the caret is summed in the total row of its table (made calculated); on, the table gets its total row (Table Design › Total Row)"#),
        CommandSpec::new("calc.insertTable", "Calculated Table", "Math › Tables", insert_table)
            // A table inserted here would be outside the body, or inside another (as
            // `insert_table` refuses it).
            .when(|s| {
                if s.sel.focus.story != wordcraft_doc::StoryRef::Body {
                    Some(NOT_BODY)
                } else if s.sel.focus.path.cell().is_some() {
                    Some(NESTED_TABLE)
                } else {
                    None
                }
            })
            .params(r#"{"rows"?: n (default 4), "cols"?: n (default 3), "cells"?: [[string]] (row by row, the header first: "L [m]", "q = 2*L"; sets rows and cols)} → inserts a table and makes it calculated (see table.calc); with cells, fills it, leaves the caret after the table and returns {"calc", "cells": [[string]] as calculated, "recalculated"}"#),
        CommandSpec::new("calc.tableInfo", "Calculated Table Info", "Math › Tables", |s, _| {
            let table = s.sel.focus.path.cell().and_then(|(tp, _, _)| s.doc.table(s.sel.focus.story, &tp));
            let calc = table.is_some_and(|t| t.props.calc);
            let names = table.and_then(|t| t.props.calc_names).map_or("none", |n| n.name());
            let math = table.is_some_and(|t| t.props.calc_math);
            let index = table.is_some_and(|t| t.props.calc_index);
            let total = table.is_some_and(|t| t.props.look.total_row);
            let column_total = column_header(s).is_some_and(|(_, c)| !c.props.calc_no_total);
            Ok(json!({"calc": calc, "names": names, "math": math, "index": index, "total": total, "columnTotal": column_total}))
        })
        .pure()
        .params(r#"→ {"calc": bool, "names": "columnRow"|"rowColumn"|"none", "math": bool, "index": bool, "total": bool, "columnTotal": bool}: whether the table at the caret is calculated, how a data table names its cells, whether its cells are shown as equations, whether it has an ordinal column, whether its last row is the total row (Table Design › Total Row), whether the caret's column is summed there (table.calcTotal)"#),
        CommandSpec::new("calc.variables", "Variables", "Math › Calculation", variables)
            .pure()
            .params(r#"{"digits"?: n, "units"?: {"name" | "document:name" | "exercise:1:name": "unit"}} → {"variables": [{"name", "value", "text", "unit", "si", "shown", "region", "pos", "compatibleUnits", "selectedUnit", "convertedText", "converted"}], "exercises": [{"exercise": 1-based, "title", "variant", "variables": [...]}]}"#),
    ]
}

/// The statement of a calculated equation as every reader takes it: [`equation_text`] with a
/// unit's inline quotient (`kN∕m`, see `style_parts`) as typed and the powers of ten as
/// strix-calc writes them ([`bare_powers_of_ten`]).
pub(crate) fn calc_text(linear: &str, math: &Math) -> String {
    bare_powers_of_ten(&equation_text(linear, math).replace('∕', "/"))
}

/// The linear text of an equation, as the calc engine reads it.
fn equation_text(linear: &str, math: &Math) -> String {
    // An equation showing its result and steps on lines of their own is rows aligned at `&`:
    // the statement is the first, the result the last (read for the unit it is in). Only arrays
    // Strix made are read so: an array the user wrote is the statement as a whole.
    if math.stepped
        && let [wordcraft_doc::math::MNode::EqArr { rows }] = math.nodes.as_slice()
        && let Some(first) = rows.first()
    {
        // The alignment marks are the row's own ([`aligned`]); an `&` inside a structure is that
        // structure's (a root's degree `√(3&V)`, a matrix's cells `■(a&b@c&d)`) and stays.
        let row = |r: &[wordcraft_doc::math::MNode]| {
            let mut nodes = without_notes(r);
            for n in &mut nodes {
                if let wordcraft_doc::math::MNode::Run(run) = n
                    && run.text.contains('&')
                {
                    run.text = run.text.replace('&', "");
                }
            }
            to_linear(&nodes).trim().to_string()
        };
        let first = row(first);
        return match rows.get(1..).and_then(<[_]>::last).map(|r| row(r)) {
            // `= 30.375 kN·m` under a formula: its result, as if after it on its line.
            Some(last) if last.starts_with('=') => format!("{first} {last}"),
            // `a = 2.5 m/s²` under a solved equation, a check's values: after `⇒`.
            Some(last) if !last.is_empty() => format!("{first} ⇒ {last}"),
            _ => first,
        };
    }
    if math.nodes.is_empty() || math.linear {
        linear.to_string()
    } else if math.stepped {
        to_linear(&without_notes(&math.nodes))
    } else {
        to_linear(&math.nodes)
    }
}

/// `row` without the notes Strix wrote into it (normal text: "(numerical solution)").
fn without_notes(row: &[wordcraft_doc::math::MNode]) -> Vec<wordcraft_doc::math::MNode> {
    row.iter().filter(|n| !matches!(n, wordcraft_doc::math::MNode::Run(r) if r.nor)).cloned().collect()
}

/// The equation for `text` (built up from its linear format), with `note` after its result in
/// normal text.
fn shown_nodes(text: &str, note: Option<&str>) -> wordcraft_doc::math::Arg {
    use wordcraft_doc::math::{MNode, MRun, MSty};
    let mut nodes = parse_linear(text);
    // A check's mark stands apart from the unit before it (the linear format drops the space).
    let spaced = |row: &mut wordcraft_doc::math::Arg| {
        for n in row.iter_mut() {
            if let MNode::Run(r) = n
                && r.text.contains(['✓', '✗'])
            {
                r.text = r.text.replace('✓', "\u{2002}✓").replace('✗', "\u{2002}✗");
            }
        }
    };
    match nodes.as_mut_slice() {
        [MNode::EqArr { rows }] => rows.iter_mut().for_each(spaced),
        _ => spaced(&mut nodes),
    }
    if let Some(note) = note {
        let run = MNode::Run(MRun { text: format!(" {note}"), nor: true, sty: Some(MSty::Plain), ..Default::default() });
        match nodes.as_mut_slice() {
            [MNode::EqArr { rows }] => {
                if let Some(last) = rows.last_mut() {
                    last.push(run);
                }
            }
            _ => nodes.push(run),
        }
    }
    nodes
}

/// `text` (a result as the calculations show it, `V_B = 14.075 kN`) as an equation that is not a
/// calculation: built up from its linear format (subscripts), its units upright in `color`.
pub(crate) fn shown_equation(text: &str, opts: &Options, color: Rgb) -> InlineObject {
    let units = Worksheet::new(*opts).units_in(text);
    let mut nodes = parse_linear(text);
    style_units(&mut nodes, &units, color, 0);
    // Its linear text as written, so that it copies and reads as text as the result did.
    InlineObject::Equation { linear: text.trim().to_string(), math: Math { nodes, ..Math::default() }, display: false }
}

/// The equation's whole linear text (all its rows).
fn equation_full(linear: &str, math: &Math) -> String {
    if math.nodes.is_empty() || math.linear { linear.to_string() } else { to_linear(&math.nodes) }
}

/// `line` with the alignment mark before its first `=` (or comparison) outside brackets:
/// `a &= F/m`, `30 MPa &≤ 355 MPa ✓`.
fn aligned(line: &str) -> String {
    let mut depth = 0i32;
    for (i, c) in line.char_indices() {
        match c {
            '(' | '[' | '{' | '〖' => depth += 1,
            ')' | ']' | '}' | '〗' => depth -= 1,
            '=' | '≤' | '≥' | '<' | '>' | '≠' if depth == 0 => {
                return format!("{}&{}", line.get(..i).unwrap_or_default(), line.get(i..).unwrap_or_default());
            }
            _ => {}
        }
    }
    line.to_string()
}

/// The equation a statement and its steps show: the statement alone, or the statement and the
/// steps as rows aligned at `=`, one under the other.
fn with_steps(statement: &str, steps: Option<&Vec<String>>) -> String {
    match steps {
        Some(lines) if !lines.is_empty() => {
            let rows: Vec<String> = std::iter::once(statement).chain(lines.iter().map(String::as_str)).map(aligned).collect();
            format!("█({})", rows.join("@"))
        }
        _ => statement.to_string(),
    }
}

#[cfg(test)]
mod tests;
