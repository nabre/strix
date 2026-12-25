//! Evaluation: running the items through one worksheet, recalculating the document (on demand
//! and automatically), the answers and exercise variants, and writing results back.

use super::{
    CalcOverrides, Item, MAX_REGIONS, Redrawn, RedrawnPlot, UNIT_STYLE, call_overrides, caret_in_calc_table, cell_equation, cell_text,
    degenerate_cad_reason, doc_options, doc_overrides, each_para, header_units, hide, hide_header_equals, items, options, parse_eq_overrides, redraw,
    redraw_plots, set_doc_overrides, shown_nodes, style_rows, unit_color, unit_color_of, values, with_steps, write_cells, write_math_cells,
};
use crate::{Session, p};
use serde_json::{Value, json};
use std::sync::Arc;
use strix_calc::{Options, RegionKind, RegionResult, TableResult, Worksheet};
use wordcraft_doc::math::{Math, parse_linear, to_linear};
use wordcraft_doc::props::Rgb;
use wordcraft_doc::{Block, InlineObject, Paragraph, Table};

/// The units of a row of a calculation, part by part: between its `=`, `⇒` and comparisons
/// (`F = m·a ⇒ a = 2.5 m/s²`: none, none, none, `m` and `s`).
pub(super) type Parts = Vec<Vec<String>>;

/// What evaluating an item gave.
pub(super) enum Outcome {
    /// The result, the units of each row the equation shows (the statement, then its steps),
    /// part by part (between `=`, `⇒` and comparisons) to style, and the formatted value shown
    /// for its defined name under the equation's resolved options.
    Equation(Option<RegionResult>, Vec<Parts>, Option<String>),
    /// The table's result and, for a table shown as equations, every cell's final text with
    /// the units in it (to style).
    Table(TableResult, Option<Vec<Vec<(String, Vec<String>)>>>),
    /// A drawing as rendered, the expressions that failed, and the drawing resolved (its
    /// coordinates' values filled in, for the editor).
    /// The rendering for the page, the failed expressions, and for the editor the drawing, the
    /// parameters it can show and its sheet's rendering when that differs (layers not printed).
    #[allow(clippy::type_complexity)]
    Cad(Option<strix_cad::Rendered>, Vec<(String, String)>, Option<Box<(strix_cad::Drawing, Vec<String>, Option<strix_cad::Rendered>)>>),
    /// A plot as rendered and any series evaluation errors.
    Plot(Option<strix_plot::PlotRendered>, Vec<String>),
}

/// The document's worksheets after evaluating it: the main one, and one per exercise (each
/// exercise is a sandbox: what it defines stays in it, and it sees nothing from outside).
pub(super) struct Sheets {
    pub(super) main: Worksheet,
    pub(super) exercises: std::collections::BTreeMap<usize, Worksheet>,
    /// The worksheet of a top-level block holding inline values, as it stands after that block:
    /// what the values there are worth where they are ([`MAX_VALUE_SNAPSHOTS`] at most).
    pub(super) at: std::collections::BTreeMap<usize, Worksheet>,
    /// The drawings with an id as another drawing's underlay shows them: worked out, their
    /// labels written out with their worksheet ([`strix_cad::Drawing::freeze_labels`]).
    pub(super) cads: CadsById,
}

/// The drawings worked out, by id: the sources of the underlays printed with other drawings.
type CadsById = std::collections::HashMap<String, Arc<strix_cad::Drawing>>;

/// Evaluates the items in order, each in its zone's worksheet (`zones`: the exercise of each
/// top-level block, `None` outside exercises). One step budget covers them all.
///
/// A drawing whose underlay prints with it is given the underlay's source worked out
/// ([`strix_cad::UnderSource`]) before its scale is fitted, so the underlay counts in its size;
/// a source later in the document is worked out by a second pass, only then.
#[allow(clippy::too_many_arguments)]
pub(super) fn run_sheet(
    found: &[Item],
    opts: &Options,
    zones: &[Option<usize>],
    seeds: &std::collections::BTreeMap<usize, Vec<String>>,
    ex_calc: &std::collections::BTreeMap<usize, CalcOverrides>,
    call_opts: &CalcOverrides,
    hidden_solutions: Option<&(std::collections::BTreeSet<usize>, bool)>,
    value_tops: &[usize],
) -> (Sheets, Vec<Outcome>) {
    let first = run_sheet_with(found, opts, zones, seeds, ex_calc, call_opts, hidden_solutions, &CadsById::new(), value_tops);
    let all = first.0.cads.clone();
    // An underlay printed whose source came after its drawing: worked out again with it.
    let forward = first.1.iter().any(|o| match o {
        Outcome::Cad(_, _, Some(r)) => {
            let d = &r.0;
            d.under_source.0.is_none()
                && d.underlay.as_ref().is_some_and(|u| u.print && u.show && d.id.as_ref() != Some(&u.source) && all.contains_key(&u.source))
        }
        _ => false,
    });
    if forward { run_sheet_with(found, opts, zones, seeds, ex_calc, call_opts, hidden_solutions, &all, value_tops) } else { first }
}

/// [`run_sheet`] with the drawings of an earlier pass (`prior`) for underlays whose source comes
/// later.
#[allow(clippy::too_many_arguments)]
fn run_sheet_with(
    found: &[Item],
    opts: &Options,
    zones: &[Option<usize>],
    seeds: &std::collections::BTreeMap<usize, Vec<String>>,
    ex_calc: &std::collections::BTreeMap<usize, CalcOverrides>,
    call_opts: &CalcOverrides,
    hidden_solutions: Option<&(std::collections::BTreeSet<usize>, bool)>,
    prior: &CadsById,
    value_tops: &[usize],
) -> (Sheets, Vec<Outcome>) {
    // The drawings worked out so far in this pass.
    let mut done = CadsById::new();
    let zone_options = |ex: Option<usize>| -> Options {
        let mut o = *opts;
        if let Some(e) = ex
            && let Some(c) = ex_calc.get(&e)
        {
            c.apply_to(&mut o);
        }
        call_opts.apply_to(&mut o);
        o
    };
    let main_opts = zone_options(None);
    let mut sheets = Sheets { main: Worksheet::new(main_opts), exercises: Default::default(), at: Default::default(), cads: CadsById::new() };
    // The blocks holding inline values, in order: each takes the worksheet as it stands once the
    // items before it are worked out.
    let mut pending = value_tops.iter().copied().take(MAX_VALUE_SNAPSHOTS).peekable();
    // Each exercise's sandbox starts with its data (the active variant's values).
    // The data count against the same step budget as everything else.
    let mut spent = 0usize;
    for (e, statements) in seeds {
        let z_opts = zone_options(Some(*e));
        let ws = sheets.exercises.entry(*e).or_insert_with(|| Worksheet::new(z_opts));
        for statement in statements {
            ws.scope().set_spent(spent);
            ws.eval_statement(statement);
            spent = ws.scope().spent();
        }
    }
    let outcomes = found
        .iter()
        .map(|item| {
            let top = match item {
                Item::Equation { top, .. } | Item::Table { top, .. } | Item::Cad { top, .. } | Item::Plot { top, .. } => *top,
            };
            while let Some(at) = pending.next_if(|&at| at < top) {
                snapshot(&mut sheets, zones, at);
            }
            let zone = zones.get(top).copied().flatten();
            let show_sol = match (hidden_solutions, zone) {
                (None, _) => true,
                (Some((set, _)), Some(e)) => !set.contains(&e),
                (Some((_, all_hidden)), None) => !*all_hidden,
            };
            let z_opts = zone_options(zone);
            let ws = match zone {
                Some(e) => sheets.exercises.entry(e).or_insert_with(|| Worksheet::new(z_opts)),
                None => &mut sheets.main,
            };
            ws.set_options(z_opts);
            ws.scope().set_spent(spent);
            let outcome = match item {
                Item::Equation { text: Some(text), opts: eq_opts, format, .. } => {
                    let r = eval_equation(ws, text, eq_opts.as_deref(), format.as_ref(), z_opts, call_opts);
                    let shown = r.name.as_deref().and_then(|n| ws.shown(n));
                    ws.set_options(z_opts);
                    let first = r.display.clone().unwrap_or_else(|| text.clone());
                    let units = std::iter::once(&first).chain(r.steps.iter().flatten()).map(|row| ws.units_by_part(row)).collect();
                    Outcome::Equation(Some(r), units, shown)
                }
                Item::Equation { text: None, .. } => Outcome::Equation(None, Vec::new(), None),
                Item::Table { cells, names, math, index, total, no_total, .. } => {
                    let result = eval_calc_table(ws, cells, *names, *index, *total, no_total);
                    // Shown as equations: every cell's final text, and the units in it to style.
                    let shown = math.then(|| {
                        let mut grid = cells.clone();
                        for (r, c, text) in &result.updates {
                            if let Some(cell) = grid.get_mut(*r).and_then(|row| row.get_mut(*c)) {
                                cell.clone_from(text);
                            }
                        }
                        grid.into_iter()
                            .enumerate()
                            .map(|(r, row)| {
                                row.into_iter()
                                    .map(|t| {
                                        // Units only where a quantity or a column's unit is.
                                        let quantity = t.chars().any(|c| c.is_ascii_digit() || c == '[' || c == '(');
                                        let mut units = if quantity { ws.units_in(&t) } else { Vec::new() };
                                        // A header's unit (`A_i [m²]`) is no quantity of its own.
                                        if r == 0 {
                                            for u in header_units(ws, &t) {
                                                if !units.contains(&u) {
                                                    units.push(u);
                                                }
                                            }
                                        }
                                        (t, units)
                                    })
                                    .collect()
                            })
                            .collect()
                    });
                    Outcome::Table(result, shown)
                }
                // A drawing reads the parameters defined before it.
                Item::Cad { source, .. } => match strix_cad::Drawing::from_json(source) {
                    Ok(mut d) => {
                        let errors = d.resolve(ws);
                        // The underlay printed with it counts in its size.
                        if let Some(u) = d.underlay.as_ref().filter(|u| u.print && u.show && d.id.as_ref() != Some(&u.source)) {
                            d.under_source = strix_cad::UnderSource(done.get(&u.source).or_else(|| prior.get(&u.source)).cloned());
                        }
                        // Fitted to its space: the scale follows the sizes just worked out.
                        d.apply_fit(Some(ws));
                        if let Some(id) = d.id.clone() {
                            // As an underlay shows it: its parameters' values and settings with it.
                            let mut plain = d.clone();
                            plain.under_source = strix_cad::UnderSource::default();
                            plain.freeze_labels(Some(ws));
                            done.insert(id, Arc::new(plain));
                        }
                        let rendered = d.render_for(Some(ws), false, show_sol);
                        // The editor's sheet shows the layers not printed too.
                        let screen = d.has_unprinted().then(|| d.render_for(Some(ws), true, true));
                        // The parameters it can show, for the editor's Annotation box.
                        let names = ws.scope().iter().map(|(n, _)| n.to_string()).collect();
                        Outcome::Cad(Some(rendered), errors, Some(Box::new((d, names, screen))))
                    }
                    Err(e) => Outcome::Cad(None, vec![(String::new(), e)], None),
                },
                Item::Plot { source, structure: true, .. } => match strix_structure::Structure::from_json(source) {
                    Ok(st) => {
                        let rendered = st.render_for(Some(ws), show_sol).plot;
                        let errs = rendered.errors.clone();
                        Outcome::Plot(Some(rendered), errs)
                    }
                    Err(e) => Outcome::Plot(None, vec![e]),
                },
                Item::Plot { source, .. } => match strix_plot::Plot::from_json(source) {
                    Ok(p) => {
                        let rendered = p.render_for(Some(ws), show_sol);
                        let errs = rendered.errors.clone();
                        Outcome::Plot(Some(rendered), errs)
                    }
                    Err(e) => Outcome::Plot(None, vec![e]),
                },
            };
            spent = ws.scope().spent();
            outcome
        })
        .collect();
    sheets.cads = done;
    // Blocks after the last item see the whole worksheet: no copy for them.
    (sheets, outcomes)
}

/// Most worksheet copies one recalculation keeps for inline values; past them, values read the
/// worksheet as it ends.
const MAX_VALUE_SNAPSHOTS: usize = 256;

/// Keeps the worksheet of block `at`'s zone as it stands now, for the inline values there.
fn snapshot(sheets: &mut Sheets, zones: &[Option<usize>], at: usize) {
    let ws = match zones.get(at).copied().flatten() {
        Some(e) => sheets.exercises.get(&e),
        None => Some(&sheets.main),
    };
    if let Some(ws) = ws.cloned() {
        sheets.at.insert(at, ws);
    }
}

/// The sign the total row shows in its first column: the row's label (`docs/calc.md`).
pub(super) const TOTAL_SIGN: &str = "Σ";

/// A total row's cell left from an earlier calculation, which the next one writes over: empty,
/// a sum (`7`, `12 kN`, `Σ = 7`, `Σ`), no value (`–`) or an error (`⚠`). Anything else (`mean =`,
/// a label) is the user's and stays.
fn stale_total(text: &str) -> bool {
    let t = text.trim();
    strix_calc::is_blank(t)
        || t == "⚠"
        || t == TOTAL_SIGN
        || t == "∑"
        || t.strip_prefix(TOTAL_SIGN).or_else(|| t.strip_prefix('∑')).is_some_and(|rest| rest.trim_start().starts_with('='))
        || (t.starts_with(|c: char| c.is_ascii_digit() || matches!(c, '-' | '−' | '+' | '.')) && !t.contains('='))
}

/// Whether the table at the caret is calculated and has its total row (`None`: not calculated).
pub(crate) fn caret_total_row(s: &Session) -> Option<bool> {
    let (tp, _, _) = s.sel.focus.path.cell()?;
    s.doc.table(s.sel.focus.story, &tp).filter(|t| t.props.calc).map(|t| t.props.look.total_row)
}

/// After Table Style Options: a calculated table whose total row was turned on or off is worked
/// out at once, though the caret is in it (it waits for the caret to leave only while typing).
pub(crate) fn total_row_changed(s: &mut Session, before: Option<bool>) {
    if before.is_some() && caret_total_row(s) != before {
        let opts = options_now(s);
        recalculate(s, &opts);
    }
}

/// A calculated table's total row turned off: what the calculations wrote in its last row (the
/// sums, `Σ`, `–`, `⚠`) goes, so it doesn't stay behind as a row of data; text written there
/// stays, and so does a cell holding anything else (a note's reference). Its cells keep their look.
pub(crate) fn clear_total_row(t: &mut Table) {
    if !t.props.calc || t.rows.len() < 2 {
        return;
    }
    let Some(row) = t.rows.last_mut() else { return };
    for cell in &mut row.cells {
        let text = cell_text(&cell.blocks);
        if text.trim().is_empty() || !stale_total(&text) {
            continue;
        }
        let Some(first) = cell.blocks.first_mut() else { continue };
        let Block::Para(p) = &**first else { continue };
        // Anything else in the cell (a note's reference, a picture) is not the calculations' to
        // take away: left alone, as `write_cells` and `write_math_cells` leave it.
        if !p.objects.is_empty() && cell_equation(p).is_none() {
            continue;
        }
        let mut new = Paragraph::with_text("", p.runs.first().map_or_else(|| p.mark.clone(), |r| r.props.clone()));
        new.props = p.props.clone();
        new.mark = p.mark.clone();
        *Arc::make_mut(first) = Block::Para(new);
    }
}

/// Evaluates calculated table `cells` (row by row, as the document holds them) in `ws`: the
/// ordinal column (`index`, column 0) is not read and gets the data rows' numbers; with `total`
/// the last row is the total row: each column's cell shows its sum alone (`7`), the first
/// column's cell `Σ` (or `Σ = 7` when that column is summed itself), and the columns in
/// `no_total` (by the table's columns) nothing. A cell written there keeps its own text
/// (`mean =`, a label). Returns the result in the table's own columns.
fn eval_calc_table(
    ws: &mut Worksheet,
    cells: &[Vec<String>],
    names: Option<wordcraft_doc::props::CellNames>,
    index: bool,
    total: bool,
    no_total: &[bool],
) -> TableResult {
    let skip = usize::from(index);
    // The ordinal column is not read: the calculations see the table without it.
    let mut read: Vec<Vec<String>> = cells.iter().map(|row| row.iter().skip(skip).cloned().collect()).collect();
    // The total row: every cell left from an earlier calculation sums its column (label columns
    // get none), even a column not summed: the row is then never a data row.
    let last = read.len().saturating_sub(1);
    let total = total && read.len() >= 2;
    let mut sums: Vec<bool> = Vec::new();
    if total && let Some(row) = read.last_mut() {
        for cell in row.iter_mut() {
            let stale = stale_total(cell);
            if stale {
                *cell = "Σ =".to_string();
            }
            sums.push(stale);
        }
    }
    let mut result = ws.eval_table_named(
        &read,
        names.map(|n| match n {
            wordcraft_doc::props::CellNames::ColumnRow => strix_calc::CellNames::ColumnRow,
            wordcraft_doc::props::CellNames::RowColumn => strix_calc::CellNames::RowColumn,
        }),
    );
    if total {
        let summed = |c: usize| no_total.get(c + skip) != Some(&true);
        // A column not summed reports no error there.
        result.errors.retain(|(r, c, _)| *r != last || sums.get(*c) != Some(&true) || summed(*c));
        let mut updates: Vec<(usize, usize, String)> =
            result.updates.iter().filter(|u| u.0 != last || sums.get(u.1) != Some(&true)).cloned().collect();
        for (c, _) in sums.iter().enumerate().filter(|(_, s)| **s) {
            let first = c == 0 && !index;
            let worked = result.updates.iter().find(|u| u.0 == last && u.1 == c).map(|u| u.2.as_str());
            let want = match worked {
                Some(text) if summed(c) && first => text.to_string(),
                Some(text) if summed(c) => text.strip_prefix("Σ =").map_or(text, str::trim).to_string(),
                _ if first => TOTAL_SIGN.to_string(),
                _ => String::new(),
            };
            if cells.get(last).and_then(|row| row.get(c + skip)).map_or("", |t| t.trim()) != want {
                updates.push((last, c, want));
            }
        }
        result.updates = updates;
    }
    if index {
        for u in &mut result.updates {
            u.1 += 1;
        }
        for e in &mut result.errors {
            e.1 += 1;
        }
        // Each data row's ordinal number; the total row's cell is its sign; other rows' are
        // cleared (not the header).
        for (r, n) in strix_calc::ordinals(&read).into_iter().enumerate().skip(1) {
            let want = match n {
                Some(n) => n.to_string(),
                None if total && r == last => TOTAL_SIGN.to_string(),
                None => String::new(),
            };
            if cells.get(r).and_then(|row| row.first()).map_or("", |t| t.trim()) != want {
                result.updates.push((r, 0, want));
            }
        }
    }
    result
}

pub(super) fn recalculate_with(s: &mut Session, v: &Value) -> Value {
    // The decimal separator asked for is the document's from now on: every later calculation
    // reads and writes what this one writes.
    let was = doc_options(s).decimal_comma;
    if let Some(comma) = p::bool(v, "decimalComma") {
        let mut c = doc_overrides(&s.doc).unwrap_or_default();
        if c.decimal_comma != Some(comma) {
            c.decimal_comma = Some(comma);
            set_doc_overrides(&mut s.doc, &c);
        }
    }
    let base = options(s, v);
    let call_c = call_overrides(v);
    // Back to the point: what was written with commas is read as it was written, once.
    recalculate_scoped(s, &base, &call_c, was && !base.decimal_comma)
}

/// `text` written with decimal commas, as it reads with decimal points: a comma between two
/// digits is the decimal separator there (as the calculations take it with commas on).
fn commas_to_points(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let digit = |i: usize| chars.get(i).is_some_and(char::is_ascii_digit);
    chars.iter().enumerate().map(|(i, &c)| if c == ',' && i > 0 && digit(i - 1) && digit(i + 1) { '.' } else { c }).collect()
}

/// Evaluates every region and calculated table and writes changed results back. Returns the
/// report JSON.
pub(crate) fn recalculate(s: &mut Session, opts: &Options) -> Value {
    recalculate_scoped(s, opts, &CalcOverrides::default(), false)
}

/// `from_commas`: the document was calculated with decimal commas until now and no longer is.
fn recalculate_scoped(s: &mut Session, opts: &Options, call_opts: &CalcOverrides, from_commas: bool) -> Value {
    // Hidden calculations take their hidden text back (a saved file may have lost it).
    if hide::apply(s) {
        s.touch();
    }
    let converted_templates = super::exercise::expr::convert_all_templates(s);
    let mut found = session_items(s);
    if from_commas {
        for item in &mut found {
            match item {
                Item::Equation { text: Some(text), .. } => *text = commas_to_points(text),
                Item::Table { top, cells, math, .. } => {
                    let mut rewritten = Vec::new();
                    for (r, row) in cells.iter_mut().enumerate() {
                        for (c, cell) in row.iter_mut().enumerate() {
                            let with_points = commas_to_points(cell);
                            if with_points != *cell {
                                rewritten.push((r, c, with_points.clone()));
                                *cell = with_points;
                            }
                        }
                    }
                    // Cells shown as equations are rewritten with the results; text is not.
                    if !*math {
                        write_cells(s, *top, &rewritten);
                    }
                }
                Item::Equation { .. } | Item::Cad { .. } | Item::Plot { .. } => {}
            }
        }
    }
    let zones = super::exercise::zones(s);
    let ex_calc = super::exercise::exercise_calc(s);
    let hidden = super::exercise::hidden_solutions(s);
    // Inline values show what their names are worth where they stand.
    let mut value_tops: Vec<usize> = super::exercise::expr::collect_exprs(&s.doc.body).into_iter().map(|(top, _)| top).collect();
    value_tops.dedup();
    let (sheets, outcomes) = run_sheet(&found, opts, &zones, &super::exercise::seeds(s), &ex_calc, call_opts, Some(&hidden), &value_tops);
    // Exercise data the reader only sees as values are written as values (docs/calc.md).
    let value_only = super::exercise::value_only(s);
    let mut sources: Vec<Option<String>> = Vec::new();
    let mut updates: Vec<Option<(String, Option<&'static str>)>> = Vec::new();
    // The Unit style is added only to a document that has something to style: recalculating a
    // document with no calculation leaves it as it was.
    let live = found.iter().any(|i| !matches!(i, Item::Equation { text: None, .. }));
    let unit = if live { unit_color(s) } else { unit_color_of(s) };
    let mut units: Vec<Vec<Parts>> = Vec::new();
    let mut stepped: Vec<bool> = Vec::new();
    let mut cads: Vec<Option<Redrawn>> = Vec::new();
    let mut plots: Vec<Option<RedrawnPlot>> = Vec::new();
    let mut cell_updates: Vec<(usize, Vec<(usize, usize, String)>)> = Vec::new();
    let mut math_cells: Vec<(usize, Vec<Vec<(String, Vec<String>)>>)> = Vec::new();
    let mut plain_tables: Vec<usize> = Vec::new();
    let mut errors = Vec::new();
    let (mut calc_regions, mut tables) = (0usize, 0usize);
    for (i, (item, outcome)) in found.iter().zip(&outcomes).enumerate() {
        match (item, outcome) {
            (Item::Equation { top, text: Some(text), full, format, .. }, Outcome::Equation(Some(r), found_units, _)) => {
                let valued =
                    values::zone(*top, &zones, &sheets.exercises, &value_only).and_then(|(ws, names)| values::shown_as_values(r, text, ws, names));
                sources.push((valued.is_some() || format.is_some()).then(|| text.clone()));
                let (r, found_units) = match &valued {
                    Some((r, u)) => (r, u),
                    None => (r, found_units),
                };
                units.push(found_units.clone());
                if r.kind != RegionKind::NotCalc {
                    calc_regions += 1;
                }
                if let Some(e) = &r.error {
                    errors.push(json!({"region": i, "text": text, "error": e.to_string()}));
                }
                // What the equation should show: the statement (rewritten or as typed) and its steps,
                // and after a result found numerically, a note saying so.
                let statement = r.display.clone().unwrap_or_else(|| text.clone());
                let desired = with_steps(&statement, r.steps.as_ref());
                let noted = r.numeric.then(|| super::exercise::numeric_note_at(s, *top));
                // Compared as the equation would be built and styled (the linear format of a
                // built-up equation drops spaces, writes `(a·b)/8` for `a·b/8`): only a real change
                // rewrites it.
                let squash = |t: &str| t.replace(char::is_whitespace, "");
                let mut built = shown_nodes(&desired, noted);
                style_rows(&mut built, found_units, unit);
                let built = to_linear(&built);
                updates.push((squash(&built) != squash(full)).then_some((desired, noted)));
                stepped.push(r.steps.as_ref().is_some_and(|l| !l.is_empty()) || r.numeric);
            }
            (Item::Equation { .. }, _) => {
                updates.push(None);
                sources.push(None);
                stepped.push(false);
                units.push(Vec::new());
            }
            (Item::Table { top, cells, .. }, Outcome::Table(t, shown)) => {
                tables += 1;
                for (row, col, e) in &t.errors {
                    let text = cells.get(*row).and_then(|r| r.get(*col)).cloned().unwrap_or_default();
                    errors.push(json!({"table": i, "row": row, "col": col, "text": text, "error": e.to_string()}));
                }
                if let Some(grid) = shown {
                    math_cells.push((*top, grid.clone()));
                } else {
                    plain_tables.push(*top);
                    if !t.updates.is_empty() {
                        cell_updates.push((*top, t.updates.clone()));
                    }
                }
            }
            (Item::Cad { .. }, Outcome::Cad(drawn, failed, resolved)) => {
                for (expr, why) in failed {
                    errors.push(json!({"drawing": i, "text": expr, "error": why}));
                }
                let fitted = resolved.as_deref().filter(|(d, ..)| d.fit.is_some()).map(|(d, ..)| d.to_json());
                let body_font = s.doc.settings.minor_font.clone();
                // With the underlay printed beneath it (its size already counted in the scale).
                let drawn = match (drawn, resolved.as_deref()) {
                    (Some(r), Some((d, ..))) => Some(d.with_printed_underlay(r.clone())),
                    (drawn, _) => drawn.clone(),
                };
                cads.push(drawn.as_ref().map(|r| {
                    let (w, h, items) = super::cad::items_of(r, unit, &body_font);
                    (w, h, items, r.clone(), unit, fitted.clone())
                }));
            }
            (Item::Plot { .. }, Outcome::Plot(drawn, failed)) => {
                errors.extend(failed.iter().map(|why| json!({"plot": i, "error": why})));
                let body_font = s.doc.settings.minor_font.clone();
                plots.push(drawn.as_ref().map(|r| {
                    let (w, h, items) = super::plot::items_of(r, &body_font);
                    (w, h, items, r.clone())
                }));
            }
            (Item::Table { .. } | Item::Cad { .. } | Item::Plot { .. }, _) => {}
        }
    }
    let mut changed = updates.iter().filter(|u| u.is_some()).count() + cell_updates.iter().map(|(_, u)| u.len()).sum::<usize>();
    let equations: Vec<(usize, Option<String>)> = found
        .iter()
        .filter_map(|i| match i {
            Item::Equation { top, text, .. } => Some((*top, text.clone())),
            Item::Table { .. } | Item::Cad { .. } | Item::Plot { .. } => None,
        })
        .collect();
    let restyled = write_back(s, &equations, &updates, &stepped, &units, unit);
    values::stamp(s, &sources);
    changed += restyled + redraw(s, &cads) + redraw_plots(s, &plots);
    for (top, grid) in &math_cells {
        changed += write_math_cells(s, *top, grid, unit);
    }
    for (top, list) in &cell_updates {
        write_cells(s, *top, list);
    }
    for top in plain_tables {
        changed += hide_header_equals(s, top);
    }
    let (expr_changed, expr_errors) = super::exercise::expr::apply_sheets(s, &zones, &sheets.main, &sheets.exercises, &sheets.at);
    changed += usize::from(converted_templates) + expr_changed;
    errors.extend(expr_errors);
    json!({"regions": calc_regions, "tables": tables, "changed": changed, "errors": errors})
}

/// A hash of what the calculations read: every item's text, in order.
pub(super) fn fingerprint(found: &[Item]) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    for item in found {
        match item {
            Item::Equation { text, answer, full, opts, format, .. } => (text, answer, full, opts, format).hash(&mut h),
            Item::Table { cells, names, math, index, total, .. } => {
                cells.hash(&mut h);
                names.map(|n| n.name()).hash(&mut h);
                math.hash(&mut h);
                index.hash(&mut h);
                total.hash(&mut h);
            }
            Item::Cad { source, .. } | Item::Plot { source, .. } => source.hash(&mut h),
        }
    }
    h.finish()
}

fn calc_state_hash(s: &Session) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    s.doc.styles.get(UNIT_STYLE).map(|st| format!("{:?}", st.chr.color)).hash(&mut h);
    super::default_lang(s).hash(&mut h);
    doc_overrides(&s.doc).hash(&mut h);
    (s.prefs.calc_digits, &s.prefs.calc_count, s.prefs.calc_zeros, s.prefs.calc_steps, &s.prefs.calc_layout, &s.prefs.calc_uncertainty).hash(&mut h);
    h.finish()
}

/// After a top-level command: when a calc region or a calculated table changed since the last
/// calculation, recalculate. While an equation is being edited, or the caret is in a cell of a
/// calculated table, it waits until the caret leaves (so typing is never rewritten under the
/// caret), like a spreadsheet.
pub(crate) fn auto_recalculate(s: &mut Session) {
    if s.math.is_some() || caret_in_calc_table(s) {
        return;
    }
    let found = session_items(s);
    let expr_fp = super::exercise::expr::fingerprint(&s.doc.body);
    let key = fingerprint(&found) ^ super::exercise::signature(s) ^ calc_state_hash(s) ^ expr_fp;
    if s.calc_seen == Some(key) {
        return;
    }
    // Data typed in an exercise's data part, once the caret has left it, are its data now.
    let data_edits = super::exercise::data_line::take_page_edits(s, None);
    let found = if data_edits { session_items(s) } else { found };
    // Drawings alone count once the document is open: a drawing whose calculations were just
    // deleted shows its parameters as missing, not their old values (on opening, a document
    // with drawings and no calculations is left as saved).
    let drawings = s.calc_seen.is_some() && found.iter().any(|i| matches!(i, Item::Cad { .. } | Item::Plot { .. }));
    let has_expr = super::exercise::expr::has_any_expr_or_template(&s.doc.body);
    if data_edits || drawings || has_expr || found.iter().any(|i| matches!(i, Item::Equation { text: Some(_), .. } | Item::Table { .. })) {
        let report = recalculate_now(s);
        if report["changed"].as_u64().unwrap_or(0) > 0 {
            s.touch();
        }
    }
    // A structure's working follows the parameters it reads (docs/structures.md, Modes).
    if super::structure::follow_values(s) {
        recalculate_now(s);
    }
    // Exercises show the results: their automatic parts follow.
    super::exercise::update(s);
    let expr_fp_after = super::exercise::expr::fingerprint(&s.doc.body);
    s.calc_seen = Some(fingerprint(&session_items(s)) ^ super::exercise::signature(s) ^ calc_state_hash(s) ^ expr_fp_after);
}

/// The number format of the preferences.
pub(crate) fn options_now(s: &Session) -> Options {
    options(s, &json!({}))
}

/// Resolve the automatic answer in each working space before any worksheet evaluation.
pub(super) fn session_items(s: &Session) -> Vec<Item> {
    let mut found = items(&s.doc.body);
    let working = super::exercise::result_format::by_block(s);
    let mut marked = std::collections::BTreeSet::new();
    for item in &found {
        if let Item::Equation { top, answer, .. } = item
            && *answer > 0
            && let Some((_, w)) = working.range(..=*top).next_back()
            && *top <= w.range.1
            && !w.quiz
        {
            marked.insert((w.exercise, *answer));
            marked.insert((w.exercise, w.question));
        }
    }
    let mut automatic = std::collections::BTreeSet::new();
    for item in found.iter_mut().rev() {
        let Item::Equation { top, text, answer, format, .. } = item else { continue };
        let Some((_, w)) = working.range(..=*top).next_back() else { continue };
        if *top > w.range.1 {
            continue;
        }
        let key = (w.exercise, w.question);
        if w.quiz && text.is_some() {
            *answer = 0;
        }
        if *answer == 0 && text.is_some() && !marked.contains(&key) && automatic.insert(key) {
            *answer = w.question;
        }
        if *answer == w.question {
            format.clone_from(&w.format);
        }
    }
    found
}

fn eval_equation(
    ws: &mut Worksheet,
    text: &str,
    eq_opts: Option<&str>,
    format: Option<&super::exercise::result_format::Format>,
    mut opts: Options,
    call_opts: &CalcOverrides,
) -> strix_calc::RegionResult {
    if let Some(c) = parse_eq_overrides(eq_opts) {
        c.apply_to(&mut opts);
    }
    if let Some(f) = format {
        f.apply(&mut opts);
    }
    call_opts.apply_to(&mut opts);
    ws.set_options(opts);
    let statement = format.and_then(|f| f.statement(ws, text));
    ws.eval_statement(statement.as_deref().unwrap_or(text))
}

/// The result equations (`Math::answer`) with their top-level block, question and shown value
/// (`M = 30.375 kN·m`), evaluated as the document stands.
pub(crate) fn answers(s: &Session, opts: &Options) -> Vec<(usize, u32, String)> {
    let found = session_items(s);
    if !found.iter().any(|i| matches!(i, Item::Equation { answer, .. } if *answer > 0)) {
        return Vec::new();
    }
    let zones = super::exercise::zones(s);
    let ex_calc = super::exercise::exercise_calc(s);
    let (_, outcomes) = run_sheet(&found, opts, &zones, &super::exercise::seeds(s), &ex_calc, &CalcOverrides::default(), None, &[]);
    found
        .iter()
        .zip(&outcomes)
        .filter_map(|(item, outcome)| {
            let Item::Equation { top, answer, full, .. } = item else { return None };
            if *answer == 0 {
                return None;
            }
            let shown = match outcome {
                Outcome::Equation(Some(r), _, shown) => result_answer(r, shown.as_deref(), full),
                _ => full.clone(),
            };
            Some((*top, *answer, shown))
        })
        .collect()
}

/// Quote the rendered final line so its unit, rounding and trailing zeros stay intact.
fn result_answer(r: &strix_calc::RegionResult, shown: Option<&str>, source: &str) -> String {
    if let Some(error) = &r.error {
        return format!("⚠ {error}");
    }
    let display = r.display.as_deref().unwrap_or(source);
    if r.value.is_some() {
        if let Some(last) = r.steps.as_ref().and_then(|steps| steps.last()).map(String::as_str).or(r.display.as_deref()) {
            let last = last.rsplit(" ⇒ ").next().unwrap_or(last);
            if let Some((_, value)) = last.rsplit_once(" = ").or_else(|| last.strip_prefix("= ").map(|v| ("", v))) {
                let name = r.name.as_deref().or_else(|| display.split_once(" = ").map(|(left, _)| left));
                return name.map_or_else(|| value.to_string(), |name| format!("{name} = {value}"));
            }
        }
        if let Some((name, value)) = r.name.as_deref().zip(shown) {
            return format!("{name} = {value}");
        }
    }
    display.to_string()
}

/// In-memory evaluation of one exercise under candidate initial-data `statements` (`D4`, `F3`, `F9`).
pub(crate) struct VariantEval {
    pub ws: Worksheet,
    pub errors: Vec<(usize, String)>,
    pub answers: std::collections::BTreeMap<u32, Vec<(String, Option<strix_calc::Quantity>)>>,
    pub scalars: Vec<(String, strix_calc::Quantity, String)>,
}

/// Evaluates exercise `ex` in memory with `statements` (`["L = 4.5 m", ...]`) without mutating `s`.
pub(crate) fn eval_exercise_variant(s: &Session, ex: usize, statements: &[String]) -> VariantEval {
    let zones = super::exercise::zones(s);
    let start_top = zones.iter().position(|z| *z == Some(ex)).unwrap_or(0);
    let mut z_opts = options_now(s);
    if let Some(c) = super::exercise::exercise_calc(s).get(&ex) {
        c.apply_to(&mut z_opts);
    }
    let mut ws = Worksheet::new(z_opts);
    let mut errors: Vec<(usize, String)> = Vec::new();
    for stmt in statements {
        let r = ws.eval_statement(stmt);
        if let Some(e) = r.error {
            errors.push((start_top, format!("{stmt}: {e}")));
        }
    }
    let seed_names: std::collections::BTreeSet<String> = ws.scope().iter().map(|(k, _)| k.to_string()).collect();
    let mut answers: std::collections::BTreeMap<u32, Vec<(String, Option<strix_calc::Quantity>)>> = Default::default();
    let mut scalars: Vec<(String, strix_calc::Quantity, String)> = Vec::new();

    for item in session_items(s) {
        let top = match &item {
            Item::Equation { top, .. } | Item::Table { top, .. } | Item::Cad { top, .. } | Item::Plot { top, .. } => *top,
        };
        if zones.get(top).copied().flatten() != Some(ex) {
            continue;
        }
        eval_variant_item(&item, top, z_opts, &mut ws, &seed_names, &mut errors, &mut answers, &mut scalars);
    }

    for (top, formula) in super::exercise::expr::collect_exprs(&s.doc.body) {
        if zones.get(top).copied().flatten() == Some(ex)
            && let Err(e) = super::exercise::expr::eval_in_sheet(&ws, &formula)
        {
            errors.push((top, format!("{{{{{formula}}}}}: {e}")));
        }
    }

    VariantEval { ws, errors, answers, scalars }
}

#[allow(clippy::too_many_arguments)]
fn eval_variant_item(
    item: &Item,
    top: usize,
    z_opts: Options,
    ws: &mut Worksheet,
    seed_names: &std::collections::BTreeSet<String>,
    errors: &mut Vec<(usize, String)>,
    answers: &mut std::collections::BTreeMap<u32, Vec<(String, Option<strix_calc::Quantity>)>>,
    scalars: &mut Vec<(String, strix_calc::Quantity, String)>,
) {
    match item {
        Item::Equation { text: Some(text), answer, opts: eq_opts, format, full, .. } => {
            let r = eval_equation(ws, text, eq_opts.as_deref(), format.as_ref(), z_opts, &CalcOverrides::default());
            let shown_opt = r.name.as_deref().and_then(|n| ws.shown(n));
            ws.set_options(z_opts);
            if let Some(e) = &r.error {
                errors.push((top, format!("{text}: {e}")));
            }
            let qty = match &r.value {
                Some(strix_calc::Value::Scalar(q)) => Some(*q),
                _ => None,
            };
            if let (Some(name), Some(q)) = (&r.name, qty)
                && !seed_names.contains(name)
            {
                let disp = shown_opt.clone().unwrap_or_default();
                scalars.push((name.clone(), q, disp));
            }
            if *answer > 0 {
                let ans_str = result_answer(&r, shown_opt.as_deref(), full);
                answers.entry(*answer).or_default().push((ans_str, qty));
            }
        }
        Item::Equation { text: None, answer, full, .. } if *answer > 0 => {
            answers.entry(*answer).or_default().push((full.clone(), None));
        }
        Item::Equation { text: None, .. } => {}
        Item::Table { cells, names, index, total, no_total, .. } => {
            let res = eval_calc_table(ws, cells, *names, *index, *total, no_total);
            for (r, c, e) in res.errors {
                errors.push((top, format!("table ({r},{c}): {e}")));
            }
        }
        Item::Cad { source, .. } => match strix_cad::Drawing::from_json(source) {
            Ok(mut d) => {
                for (expr, why) in d.resolve(ws) {
                    errors.push((top, format!("CAD {expr}: {why}")));
                }
                if let Some(deg) = degenerate_cad_reason(&d) {
                    errors.push((top, format!("CAD: {deg}")));
                }
            }
            Err(e) => errors.push((top, format!("CAD: {e}"))),
        },
        Item::Plot { source, structure: true, .. } => match strix_structure::Structure::from_json(source) {
            Ok(st) => {
                for why in st.render(Some(ws)).plot.errors {
                    errors.push((top, format!("Structure: {why}")));
                }
            }
            Err(e) => errors.push((top, format!("Structure: {e}"))),
        },
        Item::Plot { source, .. } => match strix_plot::Plot::from_json(source) {
            Ok(p) => {
                for why in p.render(Some(ws)).errors {
                    errors.push((top, format!("Plot: {why}")));
                }
            }
            Err(e) => errors.push((top, format!("Plot: {e}"))),
        },
    }
}

/// Recalculates with the preferred number format (F9, Update Fields, leaving an equation).
pub(crate) fn recalculate_now(s: &mut Session) -> Value {
    let opts = options(s, &json!({}));
    recalculate(s, &opts)
}

/// Replaces the text of the regions with an update and styles their units, touching only the
/// blocks that change. Returns how many regions changed only in style.
fn write_back(
    s: &mut Session,
    found: &[(usize, Option<String>)],
    updates: &[Option<(String, Option<&'static str>)>],
    stepped: &[bool],
    units: &[Vec<Parts>],
    color: Rgb,
) -> usize {
    let mut index = 0usize;
    let mut restyled = 0usize;
    let mut tops: Vec<usize> = found.iter().filter(|(_, t)| t.is_some()).map(|(t, _)| *t).collect();
    tops.dedup();
    for (top, block) in s.doc.body.iter_mut().enumerate() {
        // Regions in blocks without updates only advance the counter.
        let count = found.iter().filter(|(t, _)| *t == top).count();
        if !tops.contains(&top) {
            index = index.saturating_add(count);
            continue;
        }
        // A calculated table's cells are not regions: they are skipped like the reader skips them.
        if matches!(&**block, Block::Table(t) if t.props.calc) {
            continue;
        }
        let mut each = |p: &mut Paragraph| {
            let mut touched = false;
            for o in &mut p.objects {
                if let InlineObject::Equation { linear, math, display } = o {
                    if index >= MAX_REGIONS {
                        return;
                    }
                    let found_units = units.get(index).map(Vec::as_slice).unwrap_or_default();
                    let steps_written = stepped.get(index).copied().unwrap_or(false);
                    if let Some(Some((text, note))) = updates.get(index) {
                        let mut nodes = shown_nodes(text, *note);
                        style_rows(&mut nodes, found_units, color);
                        // Steps go one under the other: the equation stands on its own line, and
                        // goes back into its line of text when its steps are no longer on lines
                        // (only an equation the calculations took out of its line).
                        let mut calc_opts = math.calc_opts.clone();
                        if text.starts_with('█') {
                            if !*display {
                                *display = true;
                                calc_opts = values::set_was_inline(calc_opts, true);
                            }
                        } else if values::was_inline(calc_opts.as_deref()) {
                            *display = false;
                            calc_opts = values::set_was_inline(calc_opts, false);
                        }
                        *math = Math { nodes, jc: math.jc, calc: true, answer: math.answer, stepped: steps_written, calc_opts, ..Math::default() };
                        *linear = to_linear(&math.nodes);
                        touched = true;
                    } else if math.calc {
                        let mut nodes = if math.nodes.is_empty() { parse_linear(linear) } else { math.nodes.clone() };
                        style_rows(&mut nodes, found_units, color);
                        if nodes != math.nodes {
                            math.nodes = nodes;
                            math.omml.clear();
                            touched = true;
                            restyled += 1;
                        }
                    }
                    index = index.saturating_add(1);
                }
            }
            if touched {
                p.touch();
            }
        };
        each_para(Arc::make_mut(block), 0, &mut each);
    }
    restyled
}
