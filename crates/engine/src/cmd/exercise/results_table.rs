//! An exercise's **results table** (docs/exercise.md, Results table): one row for each result of
//! each question — the question's label, the result's symbol, its value and its unit — generated
//! from the same results as the results summary and rebuilt with it ([`update`], run by
//! [`super::update`]), so it follows a variant, the data or the working at once.
//!
//! It is turned on and off per exercise (`exercise.resultsTable {"on"}`); the setting is kept on
//! the exercise control (a `strix:exerciseResultsTable` element Word ignores), so the table comes
//! back as it was after saving. The table itself comes right after the exercise, in a block
//! content control tagged `strix:resultsTable` whose content can't be edited: a heading paragraph
//! opens it, the table follows, an empty paragraph closes it. The control's markers are in those
//! paragraphs, so the editing guards (typing, deleting text or a row) see the table inside it, as
//! they see the results summary. It is the corrected copy's: an exercise whose solution is hidden
//! (the students' copy) hides it too, as hidden text. One no exercise asks for (its exercise
//! deleted, turned off, or another put in between) goes; deleted whole while its exercise still
//! asks for it, it comes back.
//!
//! A calculation's result `M = 30,375 kN·m` gives the symbol `M` (written as an equation, so
//! `V_B` shows its subscript), the value `30,375` and the unit `kN·m`, exactly as the summary
//! writes them (Question Settings' result format, the document's decimal comma). A multiple
//! choice or true/false question gives its correct options, a text to complete its hidden words,
//! in the value column with no symbol or unit; a question without a result gives no row.

use std::collections::HashMap;
use std::sync::Arc;

use serde_json::{Value, json};
use wordcraft_doc::control::{ContentControl, ControlLock};
use wordcraft_doc::math::{Math, parse_linear};
use wordcraft_doc::para::OBJ;
use wordcraft_doc::props::{Align, CharProps};
use wordcraft_doc::table::{Cell, Row as TableRow, Table};
use wordcraft_doc::{Block, InlineObject, Paragraph, StoryRef, para_block};

use super::expected;
use super::items::{self, Mode};
use super::{Layout, Part, STYLE_HEADING, TAG_EXERCISE, control, exercise_at_caret, exercise_words, para, scan};
use crate::{CmdError, CmdResult, Session, p};

/// The tag of the table's content control.
pub const TAG_RESULTS_TABLE: &str = "strix:resultsTable";
/// The element on the exercise control saying the exercise has a results table.
const EL: &str = "strix:exerciseResultsTable";
/// Most result rows one table shows: the document model's limit on a table's rows, less the
/// header. Results past it are counted in a last row (`+12`) and in the command's `omitted`.
pub(super) const MAX_ROWS: usize = wordcraft_doc::table::MAX_ROWS - 1;

/// One row: the question's label, the result's symbol, value and unit (each possibly empty).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct Row {
    pub question: String,
    pub symbol: String,
    pub value: String,
    pub unit: String,
    pub expected: Option<String>,
    pub matches: Option<bool>,
}

impl Row {
    fn json(&self) -> Value {
        let mut row = json!({"question": self.question, "symbol": self.symbol, "value": self.value, "unit": self.unit});
        if let Some(expected) = &self.expected {
            row["expected"] = json!(expected);
        }
        if let Some(matches) = self.matches {
            row["matches"] = json!(matches);
        }
        row
    }
}

/// Whether an exercise control asks for a results table.
fn wanted(ctl: &ContentControl) -> bool {
    let open = format!("<{EL} ");
    ctl.extra.iter().any(|x| x.starts_with(&open) && x.contains("on=\"1\""))
}

/// Keep the setting on an exercise control (nothing when off).
fn write(ctl: &mut ContentControl, on: bool) {
    let open = format!("<{EL} ");
    ctl.extra.retain(|x| !x.starts_with(&open));
    if on {
        ctl.extra.push(format!("<{EL} on=\"1\"/>"));
    }
}

/// The exercise control opening in top-level paragraph `start`.
fn exercise_control(s: &Session, start: usize) -> Option<&ContentControl> {
    let Block::Para(p) = &**s.doc.body.get(start)? else { return None };
    p.objects.iter().find_map(|o| match o {
        InlineObject::ControlStart { control } if control.tag == TAG_EXERCISE => Some(&**control),
        _ => None,
    })
}

/// Whether exercise `e` asks for a results table.
fn is_on(s: &Session, layout: &Layout, e: usize) -> bool {
    layout.exercises.get(e).and_then(|x| exercise_control(s, x.start)).is_some_and(wanted)
}

/// Keep `on` on the control of the exercise opening in top-level paragraph `start`.
fn set_on(s: &mut Session, start: usize, on: bool) -> Result<(), CmdError> {
    let gone = || CmdError::Failed("exercise vanished".into());
    let block = s.doc.body.get_mut(start).ok_or_else(gone)?;
    let Block::Para(p) = Arc::make_mut(block) else { return Err(gone()) };
    let ctl = p
        .objects
        .iter_mut()
        .find_map(|o| match o {
            InlineObject::ControlStart { control } if control.tag == TAG_EXERCISE => Some(control),
            _ => None,
        })
        .ok_or_else(gone)?;
    write(ctl, on);
    p.touch();
    Ok(())
}

/// The results tables of the body: the first and last top-level block of each one's control
/// (its heading paragraph and its closing paragraph), in order.
fn blocks(s: &Session) -> Vec<(usize, usize)> {
    s.doc
        .control_ranges(StoryRef::Body)
        .into_iter()
        .filter(|r| r.control.tag == TAG_RESULTS_TABLE && r.start.path.0.len() == 1 && r.end.path.0.len() == 1)
        .filter_map(|r| Some((*r.start.path.0.first()? as usize, *r.end.path.0.first()? as usize)))
        .collect()
}

/// Whether `(from, to)` is a results table as Strix makes it: heading, table, closing paragraph.
fn well_formed(s: &Session, (from, to): (usize, usize)) -> bool {
    to == from + 2
        && matches!(s.doc.body.get(from).map(|b| &**b), Some(Block::Para(_)))
        && matches!(s.doc.body.get(from + 1).map(|b| &**b), Some(Block::Table(_)))
        && matches!(s.doc.body.get(to).map(|b| &**b), Some(Block::Para(_)))
}

/// The heading over the table, in the exercise's language (told by its words).
fn heading(w: &super::words::Words) -> &'static str {
    match w.exercise {
        "Esercizio" => "Tabella dei risultati",
        "Exercice" => "Tableau des résultats",
        "Aufgabe" => "Ergebnistabelle",
        _ => "Results table",
    }
}

/// The heading paragraph's own text (after the control's start marker).
fn heading_text(p: &Paragraph) -> String {
    p.text.chars().filter(|&c| c != OBJ).collect::<String>().trim().to_string()
}

/// The control opening in paragraph `p`, if it is the results table's.
fn opener(p: &Paragraph) -> Option<ContentControl> {
    p.objects.iter().find_map(|o| match o {
        InlineObject::ControlStart { control } if control.tag == TAG_RESULTS_TABLE => Some((**control).clone()),
        _ => None,
    })
}

/// The last top-level block of exercise `e`.
fn last_block(layout: &Layout, e: usize) -> Option<usize> {
    layout.parts.iter().rposition(|(x, _)| *x == Some(e))
}

/// The exercise whose results table top-level block `i` would be: the one ending just before it.
fn owner(layout: &Layout, i: usize) -> Option<usize> {
    layout.parts.get(i.checked_sub(1)?).and_then(|(x, _)| *x).filter(|&e| last_block(layout, e).is_some_and(|l| l + 1 == i))
}

/// The selection's ends in the body after `n` top-level blocks were put in at `at`: those at or
/// after it move down with the text they are in.
pub(super) fn shift_inserted(s: &mut Session, at: usize, n: usize) {
    for pos in [&mut s.sel.anchor, &mut s.sel.focus] {
        if pos.story != StoryRef::Body {
            continue;
        }
        if let Some(top) = pos.path.0.first_mut()
            && *top as usize >= at
        {
            *top = u32::try_from((*top as usize).saturating_add(n)).unwrap_or(u32::MAX);
        }
    }
}

/// The selection's ends in the body after the top-level blocks `from..=to` were taken out: those
/// after them move up with their text; one inside them goes to the start of what took their place.
pub(super) fn shift_removed(s: &mut Session, from: usize, to: usize) {
    let n = to.saturating_sub(from).saturating_add(1);
    for pos in [&mut s.sel.anchor, &mut s.sel.focus] {
        if pos.story != StoryRef::Body {
            continue;
        }
        let Some(top) = pos.path.0.first().map(|&t| t as usize) else { continue };
        if top > to {
            if let Some(t) = pos.path.0.first_mut() {
                *t = u32::try_from(top - n).unwrap_or(u32::MAX);
            }
        } else if top >= from {
            pos.path = super::body_path(from);
            pos.off = 0;
        }
    }
}

/// `t` as a cell holds it: whole, without line breaks or object markers (the document already
/// bounds what results and hidden words hold).
fn clip(t: &str) -> String {
    t.chars().filter(|&c| c != OBJ && c != '\n' && c != '\r').collect::<String>().trim().to_string()
}

/// A calculation's result as the calculations show it (`M = 30,375 kN·m`) split into its row:
/// the symbol before the first `=`, the value and unit after the last. A warning or a result
/// without `=` is all value.
fn calc_row(label: &str, found: &str) -> Row {
    let found = found.trim();
    let question = label.to_string();
    if found.starts_with('⚠') {
        return Row { question, value: clip(found), ..Row::default() };
    }
    let (Some((symbol, _)), Some((_, value))) = (found.split_once(" = "), found.rsplit_once(" = ")) else {
        return Row { question, value: clip(found), ..Row::default() };
    };
    // As the exercise's data read a value: a reciprocal unit keeps its own 1 (`2 1/cm³`).
    let (number, unit) = super::data_line::split_value_unit(value);
    Row { question, symbol: clip(symbol), value: clip(&number), unit: clip(&unit), ..Row::default() }
}

/// The words hidden in the blocks `a..=b` (a text to complete), in order.
fn hidden_words(s: &Session, (a, b): (usize, usize)) -> Vec<String> {
    (a..=b)
        .filter_map(|i| s.doc.body.get(i)?.as_para())
        .flat_map(|p| {
            super::expr::expr_spans(p).into_iter().filter_map(|(at, _)| match p.object_at(at) {
                Some(InlineObject::ControlStart { control }) => super::word_blank::read(control),
                _ => None,
            })
        })
        .collect()
}

/// The rows of exercise `e`, from `answers` (the result equations' values by exercise and
/// question, as the summary has them): what the summary lists, one row per result.
pub(super) fn rows(s: &Session, layout: &Layout, e: usize, answers: &HashMap<(usize, u32), Vec<String>>) -> Vec<Row> {
    let Some(ex) = layout.exercises.get(e) else { return Vec::new() };
    let found = |k: usize| {
        let n = u32::try_from(k + 1).unwrap_or(u32::MAX);
        answers.get(&(e, n)).map(Vec::as_slice).unwrap_or_default()
    };
    let label = |k: usize| ex.questions.get(k).map(|q| q.label.clone()).unwrap_or_default();
    let mut out = Vec::new();
    if ex.kind.quiz() {
        let w = exercise_words(s, layout, e);
        let its = items::items(s, layout, e);
        let variant = expected::variant_name(ex, ex.data.active);
        let eval = its
            .iter()
            .any(|it| it.settings.expected.as_ref().and_then(|expected| expected.value_for(variant)).is_some())
            .then(|| crate::cmd::calc::eval_exercise_variant(s, e, &ex.data.statements()));
        // A lone question has no letter (as the summary writes it).
        let lone = its.len() == 1;
        for (k, it) in its.iter().enumerate() {
            let label = if lone { String::new() } else { label(k) };
            match it.settings.mode {
                Mode::Choice => {
                    let right = it.answer.map(|r| items::correct_letters(s, r, it.settings.true_false, w)).unwrap_or_default();
                    if !right.is_empty() {
                        out.push(Row { question: label, value: clip(&right.join(", ")), ..Row::default() });
                    }
                }
                Mode::Calc => {
                    let expected = it.settings.expected.as_ref().and_then(|expected| {
                        let value = expected.value_for(variant)?;
                        Some((value, expected.comparison(value).ok()))
                    });
                    let question = u32::try_from(k + 1).unwrap_or(u32::MAX);
                    let results = eval.as_ref().and_then(|eval| eval.answers.get(&question));
                    out.extend(found(k).iter().enumerate().map(|(i, text)| {
                        let mut row = calc_row(&label, text);
                        if let Some((value, comparison)) = expected {
                            let actual = results.and_then(|results| results.get(i)).and_then(|(_, quantity)| *quantity);
                            row.expected = Some(value.to_string());
                            row.matches = Some(comparison.is_some_and(|comparison| comparison.matches(actual)));
                        }
                        row
                    }));
                }
                Mode::Cloze => {
                    let words = hidden_words(s, (it.question, it.answer.map_or(it.question, |(_, b)| b)));
                    if !words.is_empty() {
                        out.push(Row { question: label, value: clip(&words.join(", ")), ..Row::default() });
                    }
                }
                Mode::Ordering => {
                    if let Some(value) = super::stem_items::ordering::summary(&it.settings.items, &ex.data, e, k) {
                        out.push(Row { question: label, value: clip(&value), ..Row::default() });
                    }
                }
                Mode::Open | Mode::Drawing | Mode::Worked | Mode::Matching => {}
            }
        }
    } else {
        for k in 0..ex.questions.len() {
            out.extend(found(k).iter().map(|f| calc_row(&label(k), f)));
        }
    }
    out
}

/// The rows a table shows and how many results it leaves out: all of them up to [`MAX_ROWS`],
/// else one row fewer, the last row counting the rest.
fn shown(rows: &[Row]) -> (&[Row], usize) {
    if rows.len() <= MAX_ROWS {
        return (rows, 0);
    }
    let keep = MAX_ROWS - 1;
    (rows.get(..keep).unwrap_or(rows), rows.len() - keep)
}

/// The column headings in the exercise's language (told by its words).
pub(super) fn headings(w: &super::words::Words) -> [&'static str; 4] {
    match w.exercise {
        "Esercizio" => [w.question_col, "Simbolo", "Valore", "Unità"],
        "Exercice" => [w.question_col, "Symbole", "Valeur", "Unité"],
        "Aufgabe" => [w.question_col, "Symbol", "Wert", "Einheit"],
        _ => [w.question_col, "Symbol", "Value", "Unit"],
    }
}

/// A cell `width` points wide holding `text`, or (`math`) the equation of `text`.
pub(super) fn cell(text: &str, align: Align, bold: bool, math: bool, width: f32) -> Cell {
    let chr = CharProps { bold: bold.then_some(true), ..CharProps::default() };
    let mut para = if math { Paragraph::new() } else { Paragraph::with_text(text, chr.clone()) };
    if math && !text.is_empty() {
        let eq = InlineObject::Equation { linear: text.to_string(), math: Math { nodes: parse_linear(text), ..Math::default() }, display: false };
        let _ = para.insert_object(0, eq, &chr);
    }
    para.props.align = Some(align);
    para.props.space_after = Some(0.0);
    para.props.space_before = Some(0.0);
    let mut c = Cell::empty();
    c.blocks = vec![para_block(para)];
    c.props.width = Some(width);
    c
}

/// The table for `rows` (and a last row counting the `omitted` results), `width` points wide,
/// headed in the words `w`.
fn build(rows: &[Row], omitted: usize, w: &super::words::Words, width: f32) -> Table {
    let width = if width.is_finite() { width.clamp(72.0, 2000.0) } else { 450.0 };
    let checked = rows.iter().any(|r| r.matches.is_some());
    let fractions: &[f32] = if checked { &[0.16, 0.20, 0.29, 0.21, 0.14] } else { &[0.16, 0.22, 0.36, 0.26] };
    let grid: Vec<f32> = fractions.iter().map(|f| width * f).collect();
    let col = |k: usize| grid.get(k).copied().unwrap_or(72.0);
    let mut t = Table::new(1, grid.len(), width);
    let heads = headings(w);
    let mut header =
        TableRow { cells: heads.iter().enumerate().map(|(k, h)| cell(h, Align::Center, true, false, col(k))).collect(), ..TableRow::default() };
    if checked {
        let heading = match w.exercise {
            "Esercizio" => "Verifica",
            "Exercice" => "Contrôle",
            "Aufgabe" => "Prüfung",
            _ => "Check",
        };
        header.cells.push(cell(heading, Align::Center, true, false, col(4)));
    }
    header.props.header = true;
    let mut out = vec![header];
    for r in rows {
        out.push(TableRow {
            cells: vec![
                cell(&r.question, Align::Center, false, false, col(0)),
                cell(&r.symbol, Align::Center, false, true, col(1)),
                cell(&r.value, Align::Right, false, false, col(2)),
                cell(&r.unit, Align::Left, false, false, col(3)),
            ],
            ..TableRow::default()
        });
    }
    if omitted > 0 {
        out.push(TableRow {
            cells: vec![
                cell("…", Align::Center, false, false, col(0)),
                cell("", Align::Center, false, false, col(1)),
                cell(&format!("+{omitted}"), Align::Right, false, false, col(2)),
                cell("", Align::Left, false, false, col(3)),
            ],
            ..TableRow::default()
        });
    }
    if checked {
        for (i, row) in out.iter_mut().skip(1).enumerate() {
            let mark = match rows.get(i).and_then(|r| r.matches) {
                Some(true) => "✓",
                Some(false) => "✗",
                None => "",
            };
            row.cells.push(cell(mark, Align::Center, false, false, col(4)));
        }
    }
    t.grid = grid;
    t.rows = out;
    t
}

/// What a rebuild would change in a table: each cell's text (equations by their linear text).
fn shape(t: &Table) -> (Vec<Vec<String>>, usize) {
    let rows = t
        .rows
        .iter()
        .map(|r| {
            r.cells.iter().map(|c| c.blocks.iter().filter_map(|b| b.as_para()).map(Paragraph::plain_text).collect::<Vec<_>>().join(" ")).collect()
        })
        .collect();
    (rows, t.grid.len())
}

/// A new table's control: its content can't be edited; deleted whole, it comes back while its
/// exercise asks for it (so a selection over an exercise and its table deletes both).
fn new_control() -> ContentControl {
    control(TAG_RESULTS_TABLE, "Results table", ControlLock::ContentLocked)
}

/// The three blocks of a results table: the heading opening `ctl`, `table`, the closing paragraph.
fn made(ctl: ContentControl, title: &str, table: Table) -> [Arc<Block>; 3] {
    [para_block(para(STYLE_HEADING, title, vec![ctl], 0, None)), Arc::new(Block::Table(table)), para_block(para("Normal", "", Vec::new(), 1, None))]
}

/// Every exercise that asks for a results table has one right after it, its rows from `answers`
/// (by exercise and question, as the results summary has them) and hidden when its solution is;
/// every other results table goes. Whether anything changed.
pub(super) fn update(s: &mut Session, answers: &HashMap<(usize, u32), Vec<String>>) -> bool {
    let mut changed = false;
    // The tables no exercise asks for (or not as Strix makes them), from the last.
    let layout = scan(s);
    let stale: Vec<(usize, usize)> = blocks(s)
        .into_iter()
        .filter(|&(from, to)| !well_formed(s, (from, to)) || !owner(&layout, from).is_some_and(|e| is_on(s, &layout, e)))
        .collect();
    for (from, to) in stale.into_iter().rev() {
        if from <= to && s.doc.body.get(from..=to).is_some() {
            s.doc.body.drain(from..=to);
            shift_removed(s, from, to);
            changed = true;
        }
    }
    if changed {
        s.doc.ensure_nonempty();
    }
    let layout = scan(s);
    let have = blocks(s);
    // From the last exercise, so a table put in leaves the blocks before it where they were.
    for e in (0..layout.exercises.len()).rev() {
        if !is_on(s, &layout, e) {
            continue;
        }
        let Some(last) = last_block(&layout, e) else { continue };
        let at = last + 1;
        let rows = rows(s, &layout, e, answers);
        let w = exercise_words(s, &layout, e);
        let title = heading(w);
        let width = items::text_width_at(s, last);
        let (kept, omitted) = shown(&rows);
        let new = build(kept, omitted, w, width);
        if have.contains(&(at, at + 2)) {
            // Its table and heading rebuilt when they differ; the control stays.
            if let Some(Block::Table(old)) = s.doc.body.get(at + 1).map(|b| &**b)
                && shape(old) != shape(&new)
            {
                let mut new = new;
                new.props = old.props.clone();
                if let Some(b) = s.doc.body.get_mut(at + 1) {
                    *b = Arc::new(Block::Table(new));
                }
                changed = true;
            }
            if let Some(Block::Para(p)) = s.doc.body.get(at).map(|b| &**b)
                && heading_text(p) != title
            {
                let ctl = opener(p).unwrap_or_else(new_control);
                let mut np = para(STYLE_HEADING, title, vec![ctl], 0, None);
                np.props = p.props.clone();
                if let Some(b) = s.doc.body.get_mut(at) {
                    *b = para_block(np);
                }
                changed = true;
            }
        } else {
            let at = at.min(s.doc.body.len());
            for (k, b) in made(new_control(), title, new).into_iter().enumerate() {
                s.doc.body.insert(at + k, b);
            }
            shift_inserted(s, at, 3);
            // A paragraph after it, so the text can go on after the table (before the results
            // summary or at the end of the document).
            let follows = layout.parts.get(at).map(|(_, part)| *part);
            if matches!(follows, None | Some(Part::Results)) || !matches!(s.doc.body.get(at + 3).map(|b| &**b), Some(Block::Para(_))) {
                s.doc.body.insert(at + 3, para_block(Paragraph::new()));
                shift_inserted(s, at + 3, 1);
            }
            changed = true;
        }
        // The corrected copy's: hidden with the solution.
        let hide = !layout.exercises.get(e).is_some_and(|x| x.show.solution);
        for i in at..=at + 2 {
            if let Some(b) = s.doc.body.get_mut(i) {
                changed |= super::show::set_hidden(b, hide);
            }
        }
    }
    if changed {
        s.touch();
        s.clamp_selection();
    }
    changed
}

/// The results of every exercise by exercise and question, as the results summary has them.
pub(super) fn answers_now(s: &Session, layout: &Layout) -> HashMap<(usize, u32), Vec<String>> {
    let opts = crate::cmd::calc::options_now(s);
    let mut answers: HashMap<(usize, u32), Vec<String>> = HashMap::new();
    for (top, question, text) in crate::cmd::calc::answers(s, &opts) {
        if let Some(ex) = layout.parts.get(top).and_then(|(x, _)| *x) {
            answers.entry((ex, question)).or_default().push(text);
        }
    }
    answers
}

/// The exercise a call is about: the one named (1-based), else the one at the caret (or whose
/// results table holds it), else the document's only one.
fn target(s: &Session, v: &Value, layout: &Layout) -> Result<usize, CmdError> {
    if layout.exercises.is_empty() {
        return Err(CmdError::Disabled("the document has no exercise".into()));
    }
    if let Some(n) = v.get("exercise").filter(|x| !x.is_null()) {
        let n = n.as_u64().filter(|&n| n >= 1).ok_or_else(|| CmdError::Params("exercise: its number, from 1".into()))?;
        let e = usize::try_from(n - 1).unwrap_or(usize::MAX);
        if e >= layout.exercises.len() {
            return Err(CmdError::Params(format!("exercise: the document has {}", layout.exercises.len())));
        }
        return Ok(e);
    }
    let in_table = (s.sel.focus.story == StoryRef::Body)
        .then(|| s.sel.focus.path.0.first().map(|&i| i as usize))
        .flatten()
        .and_then(|i| blocks(s).into_iter().find(|&(from, to)| (from..=to).contains(&i)))
        .and_then(|(from, _)| owner(layout, from));
    exercise_at_caret(s)
        .or(in_table)
        .or_else(|| (layout.exercises.len() == 1).then_some(0))
        .ok_or_else(|| CmdError::Disabled("the cursor isn't in an exercise".into()))
}

/// `exercise.resultsTable`: turn exercise `e`'s results table on or off (`"on"`); without it,
/// read it → `{"exercise", "on", "rows": [{"question", "symbol", "value", "unit"}]}`.
pub(crate) fn command(s: &mut Session, v: &Value) -> CmdResult {
    let layout = scan(s);
    let e = target(s, v, &layout)?;
    let on = match v.get("on") {
        None | Some(Value::Null) => None,
        Some(_) => Some(p::bool(v, "on").ok_or_else(|| CmdError::Params("on: true or false".into()))?),
    };
    if let Some(on) = on
        && on != is_on(s, &layout, e)
    {
        let start = layout.exercises.get(e).map(|x| x.start).ok_or_else(|| CmdError::Failed("exercise vanished".into()))?;
        set_on(s, start, on)?;
        s.touch();
        super::update(s);
        s.clamp_selection();
    }
    let layout = scan(s);
    let on = is_on(s, &layout, e);
    let all = if on { rows(s, &layout, e, &answers_now(s, &layout)) } else { Vec::new() };
    let omitted = shown(&all).1;
    Ok(json!({"exercise": e + 1, "on": on, "rows": all.iter().map(Row::json).collect::<Vec<_>>(), "omitted": omitted}))
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};
    use wordcraft_doc::{Block, Document};

    use super::*;

    fn run(s: &mut Session, id: &str, v: Value) -> Value {
        s.run(id, &v).unwrap_or_else(|e| panic!("{id}: {e}"))
    }

    /// The template with a problem of two calculation questions in two variants.
    fn calc() -> Session {
        let mut s = Session::new(Document::new());
        run(&mut s, "file.new", json!({"template": "calc"}));
        s
    }

    fn tables(s: &Session) -> Vec<&Table> {
        blocks(s)
            .into_iter()
            .filter_map(|(from, _)| match s.doc.body.get(from + 1).map(|b| &**b) {
                Some(Block::Table(t)) => Some(t),
                _ => None,
            })
            .collect()
    }

    /// The table's cells as text (equations by their linear text), its header row first.
    fn grid(s: &Session) -> Vec<Vec<String>> {
        tables(s).first().map(|t| shape(t).0).unwrap_or_default()
    }

    /// The results summary's lines, as text.
    fn summary(s: &Session) -> Vec<String> {
        s.doc
            .body
            .iter()
            .filter_map(|b| b.as_para())
            .filter(|p| p.props.style.as_deref() == Some(super::super::STYLE_RESULT))
            .map(super::super::plain_shown)
            .collect()
    }

    /// Whether every run of the table is hidden text (and at least one is).
    fn hidden(t: &Table) -> bool {
        let runs: Vec<bool> = t
            .rows
            .iter()
            .flat_map(|r| &r.cells)
            .flat_map(|c| &c.blocks)
            .filter_map(|b| b.as_para())
            .flat_map(|p| p.runs.iter().map(|r| r.props.hidden == Some(true)).chain(std::iter::once(p.mark.hidden == Some(true))))
            .collect();
        !runs.is_empty() && runs.iter().all(|h| *h)
    }

    fn values(r: &Value) -> Vec<(String, String, String, String)> {
        r["rows"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| {
                let f = |k: &str| r[k].as_str().unwrap().to_string();
                (f("question"), f("symbol"), f("value"), f("unit"))
            })
            .collect()
    }

    /// Criterion 1: a row per result, its value and unit those of the summary.
    #[test]
    fn a_row_per_result_with_the_summarys_values() {
        let mut s = calc();
        let off = run(&mut s, "exercise.resultsTable", json!({}));
        assert_eq!(off, json!({"exercise": 1, "on": false, "rows": [], "omitted": 0}));
        assert!(tables(&s).is_empty());
        let r = run(&mut s, "exercise.resultsTable", json!({"on": true}));
        assert_eq!(r["on"], json!(true));
        let rows = values(&r);
        assert_eq!(rows, [("a)".into(), "R".into(), "27".into(), "kN".into()), ("b)".into(), "M".into(), "30.375".into(), "kN·m".into())], "{r}");
        // The table shows the same rows under its headings.
        let g = grid(&s);
        assert_eq!(g.first().map(Vec::len), Some(4), "{g:?}");
        assert_eq!(g.get(1..).unwrap(), [["a)", "R", "27", "kN"], ["b)", "M", "30.375", "kN·m"]], "{g:?}");
        // Each value and unit as the summary writes it.
        let lines = summary(&s);
        for (q, sym, value, unit) in &rows {
            assert!(lines.iter().any(|l| l == &format!("{q} {sym} = {value} {unit}")), "{lines:?} lacks {q} {sym} = {value} {unit}");
        }
        // Right after the exercise, outside it, and a paragraph after it.
        let (i, end) = blocks(&s)[0];
        assert!(well_formed(&s, (i, end)));
        let layout = scan(&s);
        assert_eq!(owner(&layout, i), Some(0));
        assert!(layout.parts[i..=end].iter().all(|(e, _)| e.is_none()));
        assert!(matches!(s.doc.body.get(end + 1).map(|b| &**b), Some(Block::Para(p)) if p.objects.is_empty()));
        // A second call changes nothing; one undo takes the table away.
        run(&mut s, "exercise.resultsTable", json!({"on": true}));
        assert_eq!(tables(&s).len(), 1);
        assert!(!run(&mut s, "exercise.update", json!({}))["changed"].as_bool().unwrap());
        assert!(s.undo());
        assert!(tables(&s).is_empty());
        assert_eq!(run(&mut s, "exercise.resultsTable", json!({}))["on"], json!(false));
    }

    /// Criterion 2: another variant, the table's values follow.
    #[test]
    fn the_table_follows_the_variant() {
        let mut s = calc();
        run(&mut s, "exercise.resultsTable", json!({"on": true}));
        run(&mut s, "exercise.variant", json!({"exercise": 1, "active": 1}));
        let g = grid(&s);
        assert_eq!(g.get(1..).unwrap(), [["a)", "R", "24", "kN"], ["b)", "M", "36", "kN·m"]], "{g:?}");
        let r = run(&mut s, "exercise.resultsTable", json!({"exercise": 1}));
        assert_eq!(values(&r)[1].2, "36");
        // Data changed: the values follow too.
        run(
            &mut s,
            "exercise.setData",
            json!({"exercise": 1, "data": {"items": [
                {"symbol": "L", "description": "span", "unit": "m", "values": ["4", "6"]},
                {"symbol": "q", "description": "uniform load", "unit": "kN/m", "values": ["10", "8"]}
            ], "variants": ["A", "B"], "active": 0}}),
        );
        let g = grid(&s);
        assert_eq!(g.get(1..).unwrap(), [["a)", "R", "20", "kN"], ["b)", "M", "20", "kN·m"]], "{g:?}");
    }

    /// Criterion 3: hidden with the solution (the students' copy), gone when turned off.
    #[test]
    fn hidden_with_the_solution_and_gone_when_off() {
        let mut s = calc();
        run(&mut s, "exercise.resultsTable", json!({"on": true}));
        assert!(!hidden(tables(&s)[0]));
        run(&mut s, "exercise.show", json!({"solution": false}));
        assert!(hidden(tables(&s)[0]), "the students' copy hides it");
        run(&mut s, "exercise.variant", json!({"exercise": 1, "active": 1}));
        assert!(hidden(tables(&s)[0]), "rebuilt, still hidden");
        run(&mut s, "exercise.show", json!({"solution": true}));
        assert!(!hidden(tables(&s)[0]));
        let r = run(&mut s, "exercise.resultsTable", json!({"on": false}));
        assert_eq!(r, json!({"exercise": 1, "on": false, "rows": [], "omitted": 0}));
        assert!(tables(&s).is_empty());
        assert!(blocks(&s).is_empty());
    }

    /// What the pages show, block indexes left out (a table shown moves them): each page's
    /// placed lines, rules, fills and cells with their place. A hidden paragraph is placed as an
    /// empty line of no height, where it would be: it shows nothing and takes no room, so it is
    /// left out.
    fn pages(s: &mut Session) -> Vec<Vec<String>> {
        use wordcraft_layout::Placed;
        let r = |v: f32| (v * 10.0).round() / 10.0;
        let rect = |x: &wordcraft_geom::Rect| format!("{},{},{},{}", r(x.x), r(x.y), r(x.w), r(x.h));
        s.layout()
            .pages
            .iter()
            .map(|p| {
                p.items
                    .iter()
                    .filter(|it| !matches!(it, Placed::Lines { para, .. } if para.height <= 0.0 && para.glyphs.is_empty()))
                    .map(|it| match it {
                        Placed::Lines { l0, l1, x, y, .. } => format!("lines {l0}-{l1} at {},{}", r(*x), r(*y)),
                        Placed::Rule { x0, y0, x1, y1, .. } => format!("rule {},{} {},{}", r(*x0), r(*y0), r(*x1), r(*y1)),
                        Placed::Fill { rect: x, .. } => format!("fill {}", rect(x)),
                        Placed::Cell { rect: x, row, cell, .. } => format!("cell {row},{cell} {}", rect(x)),
                        Placed::Grid { rect: x, .. } => format!("grid {}", rect(x)),
                        _ => "other".to_string(),
                    })
                    .collect()
            })
            .collect()
    }

    /// From review, criterion 3 on the page: with the solution hidden the pages are exactly those
    /// without the table (no cell drawn, no room kept), also after another variant; shown, its
    /// cells are on the page.
    #[test]
    fn the_students_copy_lays_out_as_without_the_table() {
        let mut s = calc();
        run(&mut s, "exercise.resultsTable", json!({"on": true}));
        let mut without = calc();
        let cells = |p: &[Vec<String>]| p.iter().flatten().filter(|x| x.starts_with("cell ")).count();
        // Shown: its header and two rows of four cells are laid out.
        assert_eq!(cells(&pages(&mut s)), cells(&pages(&mut without)) + 12);
        for variant in [0, 1] {
            for doc in [&mut s, &mut without] {
                run(doc, "exercise.variant", json!({"exercise": 1, "active": variant}));
                run(doc, "exercise.show", json!({"solution": false}));
            }
            assert_eq!(pages(&mut s), pages(&mut without), "variant {variant}");
            for doc in [&mut s, &mut without] {
                run(doc, "exercise.show", json!({"solution": true}));
            }
            assert_ne!(pages(&mut s), pages(&mut without), "variant {variant}: shown, it takes room");
        }
    }

    /// Criterion 4: saved as .docx and opened again, the table is there and still follows.
    #[test]
    fn kept_in_docx_and_still_updated() {
        let mut s = calc();
        run(&mut s, "exercise.resultsTable", json!({"on": true}));
        let before = grid(&s);
        let bytes = crate::io::save_bytes("r.docx", &s.doc).unwrap();
        let mut back = Session::new(crate::io::open_bytes("r.docx", &bytes).unwrap());
        assert_eq!(grid(&back), before);
        assert_eq!(run(&mut back, "exercise.resultsTable", json!({}))["on"], json!(true));
        run(&mut back, "exercise.variant", json!({"exercise": 1, "active": 1}));
        let g = grid(&back);
        assert_eq!(g.get(1..).unwrap(), [["a)", "R", "24", "kN"], ["b)", "M", "36", "kN·m"]], "{g:?}");
        assert_eq!(tables(&back).len(), 1);
    }

    /// Criterion 5: the figures follow Question Settings' result format and the decimal comma.
    #[test]
    fn figures_follow_the_result_format() {
        let mut s = calc();
        run(&mut s, "exercise.resultsTable", json!({"on": true}));
        run(&mut s, "exercise.questions", json!({"exercise": 1, "question": 2, "resultFormat": {"decimals": 1}}));
        let g = grid(&s);
        assert_eq!(g.get(2).map(|r| r[2].as_str()), Some("30.4"), "{g:?}");
        run(&mut s, "calc.recalculate", json!({"decimalComma": true}));
        let g = grid(&s);
        assert_eq!(g.get(2).map(|r| r[2].as_str()), Some("30,4"), "{g:?}");
        assert!(summary(&s).iter().any(|l| l.contains("30,4")), "{:?}", summary(&s));
        run(&mut s, "exercise.questions", json!({"exercise": 1, "question": 1, "resultFormat": {"decimals": 2}}));
        let g = grid(&s);
        assert_eq!(g.get(1).map(|r| r[2].as_str()), Some("27,00"), "{g:?}");
    }

    /// A quiz: a multiple choice gives its correct options, a true/false its column, a
    /// calculation its result; an open answer gives no row.
    #[test]
    fn quiz_answers_are_values() {
        let mut s = Session::new(Document::new());
        run(&mut s, "document.setText", json!({"text": "Intro"}));
        run(
            &mut s,
            "exercise.insert",
            json!({"kind": "choice", "title": "Quiz", "questions": [
                {"text": "Quale?", "type": "choice", "choices": ["uno", "due", "tre"], "correct": "B"},
                {"text": "Vero?", "type": "trueFalse", "correct": 1},
                {"text": "Spiega", "type": "open"}
            ]}),
        );
        let r = run(&mut s, "exercise.resultsTable", json!({"exercise": 1, "on": true}));
        let rows = values(&r);
        assert_eq!(rows.len(), 2, "{r}");
        assert_eq!(rows[0], ("a)".into(), String::new(), "B".into(), String::new()));
        assert_eq!(rows[1].0, "b)");
        assert!(!rows[1].2.is_empty() && rows[1].1.is_empty() && rows[1].3.is_empty(), "{r}");
        assert_eq!(grid(&s).len(), 3);
    }

    /// An ordering question gives its rows' letters in the right order, as the summary writes
    /// them, with no symbol or unit.
    #[test]
    fn ordering_answers_are_values_in_the_correct_order() {
        let mut s = Session::new(Document::new());
        run(&mut s, "exercise.insert", json!({"kind": "ordering", "questions": [{"text": "Ordina", "items": ["uno", "due", "tre"]}]}));
        let r = run(&mut s, "exercise.resultsTable", json!({"exercise": 1, "on": true}));
        let rows = values(&r);
        assert_eq!(rows.len(), 1, "{r}");
        let (question, symbol, value, unit) = &rows[0];
        assert!(question.is_empty() && symbol.is_empty() && unit.is_empty(), "{r}");
        // The letters of the three rows, each once, in the order the summary gives.
        let mut letters: Vec<&str> = value.split(", ").collect();
        assert_eq!(letters.len(), 3, "{value}");
        letters.sort_unstable();
        assert_eq!(letters, ["A", "B", "C"], "{value}");
        assert_eq!(summary(&s), vec![value.clone()]);
        // The table shows it in the value column.
        assert_eq!(grid(&s).get(1).and_then(|row| row.get(2)), Some(value));
    }

    /// The table goes with its exercise, and only exercises that ask for one have one.
    #[test]
    fn a_table_goes_with_its_exercise() {
        let mut s = calc();
        run(&mut s, "caret.docEnd", json!({}));
        run(&mut s, "exercise.insert", json!({"title": "Secondo", "questions": ["q"]}));
        run(&mut s, "exercise.resultsTable", json!({"exercise": 1, "on": true}));
        run(&mut s, "exercise.resultsTable", json!({"exercise": 2, "on": true}));
        assert_eq!(tables(&s).len(), 2);
        // The second exercise has no result: a table with its headings alone.
        assert_eq!(run(&mut s, "exercise.resultsTable", json!({"exercise": 2}))["rows"], json!([]));
        run(&mut s, "exercise.delete", json!({"exercise": 1}));
        assert_eq!(tables(&s).len(), 1);
        let layout = scan(&s);
        assert_eq!(owner(&layout, blocks(&s)[0].0), Some(0));
    }

    /// From review: the table's control sat on the table's edges, where the editing guards don't
    /// look, so typing in a cell and deleting a row went through. Its markers are in paragraphs
    /// around the table now: both are refused and the table stays as Strix made it.
    #[test]
    fn typing_and_deleting_rows_are_refused() {
        let mut s = calc();
        run(&mut s, "exercise.resultsTable", json!({"on": true}));
        let before = grid(&s);
        run(&mut s, "select.text", json!({"text": "Symbol"}));
        assert!(s.sel.focus.path.cell().is_some(), "the selection is in the table");
        assert!(s.run("text.insert", &json!({"text": "X"})).is_err());
        assert!(s.run("text.delete", &json!({})).is_err());
        assert!(s.run("table.deleteRow", &json!({})).is_err());
        assert!(s.run("table.deleteColumn", &json!({})).is_err());
        assert_eq!(grid(&s), before, "nothing changed, even before exercise.update");
        // The heading takes no typing either.
        run(&mut s, "select.text", json!({"text": "Results table"}));
        assert!(s.run("text.insert", &json!({"text": "X"})).is_err());
        assert_eq!(grid(&s), before);
        // Deleted whole while its exercise asks for it, it comes back.
        let (from, to) = blocks(&s)[0];
        s.sel = crate::Selection {
            anchor: wordcraft_doc::Pos::new(StoryRef::Body, super::super::body_path(from), 0),
            focus: wordcraft_doc::Pos::new(StoryRef::Body, super::super::body_path(to + 1), 0),
        };
        run(&mut s, "text.delete", json!({}));
        run(&mut s, "exercise.update", json!({}));
        assert_eq!(blocks(&s).len(), 1);
        assert_eq!(grid(&s), before);
    }

    /// From review: turning a table on or off moved the selection onto other text (the next
    /// exercise's statement, the solution's heading), so typing replaced it.
    #[test]
    fn the_selection_stays_on_its_text() {
        let mut s = calc();
        run(&mut s, "caret.docEnd", json!({}));
        run(&mut s, "exercise.insert", json!({"title": "Secondo", "questions": ["Trova la freccia"]}));
        run(&mut s, "select.text", json!({"text": "Trova la freccia"}));
        assert_eq!(s.selected_text(), "Trova la freccia");
        run(&mut s, "exercise.resultsTable", json!({"exercise": 1, "on": true}));
        assert_eq!(s.selected_text(), "Trova la freccia");
        run(&mut s, "exercise.resultsTable", json!({"exercise": 1, "on": false}));
        assert_eq!(s.selected_text(), "Trova la freccia");
        // A caret after the table, at the end of the document, stays where it was too.
        run(&mut s, "exercise.resultsTable", json!({"exercise": 1, "on": true}));
        run(&mut s, "select.text", json!({"text": "Secondo"}));
        run(&mut s, "exercise.resultsTable", json!({"exercise": 2, "on": true}));
        assert_eq!(s.selected_text(), "Secondo");
        run(&mut s, "exercise.resultsTable", json!({"exercise": 1, "on": false}));
        assert_eq!(s.selected_text(), "Secondo");
    }

    #[test]
    fn values_split_into_symbol_number_and_unit() {
        let r = calc_row("a)", "V_B = 1 500 kN");
        assert_eq!((r.symbol.as_str(), r.value.as_str(), r.unit.as_str()), ("V_B", "1 500", "kN"));
        let r = calc_row("b)", "A = b·h = 1,5·10³ cm²");
        assert_eq!((r.symbol.as_str(), r.value.as_str(), r.unit.as_str()), ("A", "1,5·10³", "cm²"));
        let r = calc_row("c)", "n = 2.5");
        assert_eq!((r.symbol.as_str(), r.value.as_str(), r.unit.as_str()), ("n", "2.5", ""));
        let r = calc_row("d)", "⚠ unknown name x");
        assert_eq!((r.symbol.as_str(), r.value.as_str(), r.unit.as_str()), ("", "⚠ unknown name x", ""));
        let r = calc_row("e)", "E = 3 eV");
        assert_eq!((r.value.as_str(), r.unit.as_str()), ("3", "eV"));
        let r = calc_row("f)", "n = 2 1/cm³");
        assert_eq!((r.value.as_str(), r.unit.as_str()), ("2", "1/cm³"));
        let r = calc_row("g)", "M = 30,375 kN·m");
        assert_eq!((r.value.as_str(), r.unit.as_str()), ("30,375", "kN·m"));
    }

    /// From review: results past the 500th and the end of long hidden words were dropped without
    /// a word. Every result has its row (up to the document model's table limit, past which the
    /// rest are counted), every hidden word is whole.
    #[test]
    fn no_result_is_dropped() {
        let s = calc();
        let layout = scan(&s);
        let many: Vec<String> = (1..=501).map(|k| format!("v_{k} = {k} m")).collect();
        let answers = HashMap::from([((0usize, 1u32), many)]);
        let rows = rows(&s, &layout, 0, &answers);
        assert_eq!(rows.len(), 501);
        assert_eq!((rows[500].symbol.as_str(), rows[500].value.as_str()), ("v_501", "501"));
        let w = exercise_words(&s, &layout, 0);
        let (kept, omitted) = shown(&rows);
        assert_eq!((kept.len(), omitted), (501, 0));
        assert_eq!(build(kept, omitted, w, 400.0).rows.len(), 502);
        // Past the table limit: the last row says how many more there are.
        let t = build(&rows[..3], 7, w, 400.0);
        assert_eq!(shape(&t).0.last().unwrap(), &["…", "", "+7", ""]);
        let huge = vec![Row::default(); MAX_ROWS + 5];
        let (kept, omitted) = shown(&huge);
        assert_eq!((kept.len(), omitted), (MAX_ROWS - 1, 6));
        assert_eq!(kept.len() + 1 + 1, wordcraft_doc::table::MAX_ROWS, "header, rows and the count fit the table limit");
    }

    /// From review: two long hidden words of a text to complete, the second cut in half.
    #[test]
    fn long_hidden_words_stay_whole() {
        let mut s = Session::new(Document::new());
        run(&mut s, "document.setText", json!({"text": "Intro"}));
        let (one, two) = (format!("prima{}", "a".repeat(115)), format!("seconda{}", "b".repeat(113)));
        run(
            &mut s,
            "exercise.insert",
            json!({"kind": "open", "questions": [
                {"text": "Spiega"},
                {"text": format!("La [[{one}]] e la [[{two}]]."), "type": "cloze"}
            ]}),
        );
        let r = run(&mut s, "exercise.resultsTable", json!({"exercise": 1, "on": true}));
        let want = format!("{one}, {two}");
        assert_eq!(values(&r), [("b)".into(), String::new(), want.clone(), String::new())], "{r}");
        assert_eq!(r["omitted"], json!(0));
        assert_eq!(grid(&s).get(1).map(|r| r[2].clone()), Some(want));
    }

    /// From review: a reciprocal unit chosen in Question Settings (`n = 2 1/cm³`) gave the value
    /// `2 1` and the unit `/cm³`.
    #[test]
    fn a_reciprocal_unit_keeps_its_one() {
        let mut s = Session::new(Document::new());
        run(&mut s, "document.setText", json!({"text": "Intro"}));
        run(&mut s, "exercise.insert", json!({"title": "Densità", "questions": ["La densità"]}));
        run(&mut s, "exercise.goWorking", json!({"question": 1}));
        run(&mut s, "calc.insert", json!({"text": "n = 2 cm^(-3)", "display": true}));
        run(&mut s, "exercise.questions", json!({"exercise": 1, "question": 1, "resultFormat": {"unit": "1/cm³"}}));
        let r = run(&mut s, "exercise.resultsTable", json!({"exercise": 1, "on": true}));
        assert_eq!(values(&r), [("a)".into(), "n".into(), "2".into(), "1/cm³".into())], "{r}");
        assert_eq!(grid(&s).get(1..).unwrap(), [["a)", "n", "2", "1/cm³"]]);
        assert!(summary(&s).iter().any(|l| l.contains("n = 2 1/cm³")), "{:?}", summary(&s));
    }

    #[test]
    fn hostile_params_never_panic() {
        let mut s = Session::new(Document::new());
        assert!(matches!(s.run("exercise.resultsTable", &json!({})), Err(CmdError::Disabled(_))));
        let mut s = calc();
        for v in [
            json!({"exercise": 0}),
            json!({"exercise": -1}),
            json!({"exercise": u64::MAX}),
            json!({"exercise": "1"}),
            json!({"exercise": 1.5}),
            json!({"on": "yes"}),
            json!({"on": 1}),
            json!({"exercise": 99, "on": true}),
        ] {
            assert!(s.run("exercise.resultsTable", &v).is_err(), "{v}");
        }
        assert!(tables(&s).is_empty());
    }
}
