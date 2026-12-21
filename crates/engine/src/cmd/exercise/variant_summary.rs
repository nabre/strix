//! The **summary by variant** (docs/exercise.md, Summary by variant): one table for the whole
//! document with a row for each result of each exercise and a column for each variant (A, B, C…),
//! the same synopsis the assessment pack's Teacher Key ends with, but in the document itself.
//!
//! `exercise.variantSummary {"on": true}` puts it after the last exercise (after that exercise's
//! results table when it has one, before the results summary, which stays at the very end); it is
//! a block content control tagged `strix:variantSummary` whose content can't be edited: a heading
//! paragraph opens it, the table follows, an empty paragraph closes it, as the results table. The
//! control is the setting: kept in the file, the summary comes back as it was; deleted whole, it is
//! off. It is rebuilt with the other automatic parts ([`update`], run by [`super::update`]), so it
//! follows the data, the working and the result formats.
//!
//! Each variant's values are worked out in a copy of the session made in memory, with that variant
//! active in every exercise (as the assessment pack does for its Teacher Key: an exercise with
//! fewer variants gives its last one), the copy's own summary taken out first so it doesn't work
//! out its own. The document's active variants don't change. A row is what the exercise's results
//! table would show in that variant ([`super::results_table::rows`]): the question's label, the
//! result's symbol, its value in each variant, its unit (in the value when the variants' units
//! differ). It is the corrected copy's: hidden as hidden text when every exercise hides its
//! solution (the students' copy), and left as it is while hidden.

use std::sync::Arc;

use serde_json::{Map, Value, json};
use wordcraft_doc::control::ControlLock;
use wordcraft_doc::para::OBJ;
use wordcraft_doc::props::Align;
use wordcraft_doc::table::{Row as TableRow, Table};
use wordcraft_doc::{Block, InlineObject, Paragraph, StoryRef, para_block};

use super::results_table::{self, MAX_ROWS, TAG_RESULTS_TABLE, cell, headings, shift_inserted, shift_removed};
use super::{Layout, Part, STYLE_HEADING, control, doc_words, items, numbering, pack, para, scan};
use crate::{CmdError, CmdResult, Session, p};

/// The tag of the summary's content control.
pub const TAG_VARIANT_SUMMARY: &str = "strix:variantSummary";

/// One row: the exercise (0-based), the question's label, the result's symbol, its value in each
/// variant (in the order of the columns) and its unit.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Line {
    exercise: usize,
    question: String,
    symbol: String,
    values: Vec<String>,
    unit: String,
}

/// The summaries of the body: the first and last top-level block of each one's control (its
/// heading paragraph and its closing paragraph), in order.
fn blocks(s: &Session) -> Vec<(usize, usize)> {
    tagged(s, TAG_VARIANT_SUMMARY)
}

/// The top-level controls tagged `tag`: their first and last top-level block.
fn tagged(s: &Session, tag: &str) -> Vec<(usize, usize)> {
    s.doc
        .control_ranges(StoryRef::Body)
        .into_iter()
        .filter(|r| r.control.tag == tag && r.start.path.0.len() == 1 && r.end.path.0.len() == 1)
        .filter_map(|r| Some((*r.start.path.0.first()? as usize, *r.end.path.0.first()? as usize)))
        .collect()
}

/// Whether `(from, to)` is laid out as Strix makes it: heading, table, closing paragraph.
fn well_formed(s: &Session, (from, to): (usize, usize)) -> bool {
    to == from + 2
        && matches!(s.doc.body.get(from).map(|b| &**b), Some(Block::Para(_)))
        && matches!(s.doc.body.get(from + 1).map(|b| &**b), Some(Block::Table(_)))
        && matches!(s.doc.body.get(to).map(|b| &**b), Some(Block::Para(_)))
}

/// Whether the document has a summary by variant.
fn is_on(s: &Session) -> bool {
    !blocks(s).is_empty()
}

/// The block the summary comes right after: the last exercise's last block, or the end of that
/// exercise's results table. `None` without exercises.
fn anchor(s: &Session, layout: &Layout) -> Option<usize> {
    let n = layout.exercises.len().checked_sub(1)?;
    let last = layout.parts.iter().rposition(|(x, _)| *x == Some(n))?;
    let table = (last + 1, last + 3);
    Some(if tagged(s, TAG_RESULTS_TABLE).contains(&table) && well_formed(s, table) { table.1 } else { last })
}

/// The heading over the table, in the document's language (told by its words).
fn heading(w: &super::words::Words) -> &'static str {
    match w.exercise {
        "Esercizio" => "Riepilogo per variante",
        "Exercice" => "Récapitulatif par variante",
        "Aufgabe" => "Übersicht nach Variante",
        _ => "Summary by variant",
    }
}

/// The heading paragraph's own text (after the control's start marker).
fn heading_text(p: &Paragraph) -> String {
    p.text.chars().filter(|&c| c != OBJ).collect::<String>().trim().to_string()
}

/// The variants' names, one per column: the assessment pack's (the longest list of variants in
/// the document), each told apart from those before it by a number.
fn variant_names(s: &Session) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for name in pack::collect_variant_names(s) {
        let mut unique = name.clone();
        let mut n = 2usize;
        while out.contains(&unique) {
            unique = format!("{name} {n}");
            n = n.saturating_add(1);
        }
        out.push(unique);
    }
    out
}

/// Splits paragraph `i` of the body at `off` (a char boundary its own [`Paragraph::split_off`]
/// checks): the second half becomes the next paragraph, the selection moving with its text.
fn split(s: &mut Session, i: usize, off: usize) -> Option<Paragraph> {
    let block = s.doc.body.get_mut(i)?;
    let Block::Para(p) = Arc::make_mut(block) else { return None };
    let tail = p.split_off(off).ok()?;
    p.touch();
    for pos in [&mut s.sel.anchor, &mut s.sel.focus] {
        if pos.story != StoryRef::Body {
            continue;
        }
        let Some(top) = pos.path.0.first().map(|&t| t as usize) else { continue };
        if top > i {
            if let Some(t) = pos.path.0.first_mut() {
                *t = u32::try_from(top.saturating_add(1)).unwrap_or(u32::MAX);
            }
        } else if top == i && pos.path.0.len() == 1 && pos.off >= off {
            pos.path = super::body_path(i + 1);
            pos.off -= off;
        }
    }
    Some(tail)
}

/// What isn't the summary's goes out of its paragraphs: what follows its end marker in the closing
/// paragraph (a paragraph joined to it with Backspace, another control's end marker) and what
/// comes before its start marker in the heading become paragraphs of their own, so taking the
/// summary away, moving it or hiding it touches nothing else. Whether anything moved.
fn detach(s: &mut Session) -> bool {
    let ranges: Vec<(usize, usize, usize, usize)> = s
        .doc
        .control_ranges(StoryRef::Body)
        .into_iter()
        .filter(|r| r.control.tag == TAG_VARIANT_SUMMARY && r.start.path.0.len() == 1 && r.end.path.0.len() == 1)
        .filter_map(|r| Some((*r.start.path.0.first()? as usize, r.start.off, *r.end.path.0.first()? as usize, r.end.off)))
        .collect();
    let mut changed = false;
    // From the last, so the paragraphs put in leave the earlier summaries where they are.
    for (from, start, to, end) in ranges.into_iter().rev() {
        let cut = end.saturating_add(OBJ.len_utf8());
        if s.doc.body.get(to).and_then(|b| b.as_para()).is_some_and(|p| cut < p.text.len())
            && let Some(mut tail) = split(s, to, cut)
        {
            // Its paragraph mark as its own text, not as the summary's (hidden in the students' copy).
            tail.mark.hidden = tail.runs.last().and_then(|r| r.props.hidden);
            tail.touch();
            s.doc.body.insert((to + 1).min(s.doc.body.len()), para_block(tail));
            changed = true;
        }
        if start > 0
            && let Some(tail) = split(s, from, start)
        {
            // The heading as Strix makes it, its control kept; the text before it keeps its paragraph.
            let ctl = opener(&tail).unwrap_or_else(new_control);
            let heading = para(STYLE_HEADING, heading(doc_words(s)), vec![ctl], 0, None);
            s.doc.body.insert((from + 1).min(s.doc.body.len()), para_block(heading));
            changed = true;
        }
    }
    if changed {
        s.touch();
        s.clamp_selection();
    }
    changed
}

/// Takes every summary out of `s` (the selection moves with the text around it); what isn't the
/// summary's stays ([`detach`]).
fn remove_all(s: &mut Session) -> bool {
    let mut changed = detach(s);
    for (from, to) in blocks(s).into_iter().rev() {
        if from <= to && s.doc.body.get(from..=to).is_some() {
            s.doc.body.drain(from..=to);
            shift_removed(s, from, to);
            changed = true;
        }
    }
    if changed {
        s.doc.ensure_nonempty();
        s.clamp_selection();
    }
    changed
}

/// Takes the summary out of a copy that must not show it (the assessment pack's students' copies).
pub(super) fn strip(s: &mut Session) {
    remove_all(s);
}

/// Whether every exercise of `s` already has variant `vi` active (an exercise with fewer variants
/// its last one), so `s` itself gives that variant's results.
fn shows_variant(s: &Session, vi: usize) -> bool {
    scan(s).exercises.iter().all(|e| e.data.variants.is_empty() || e.data.active == vi.min(e.data.variants.len() - 1))
}

/// The rows of every exercise of `s` as their results tables have them, by exercise.
fn rows_now(s: &Session) -> Vec<Vec<results_table::Row>> {
    let layout = scan(s);
    let answers = super::answers_now(s, &layout, &crate::cmd::calc::options_now(s));
    (0..layout.exercises.len()).map(|e| results_table::rows(s, &layout, e, &answers)).collect()
}

/// Every variant's rows, by variant then exercise: those of `s` for the variant it shows, those of
/// a copy made in memory with the variant active for the others (`s` doesn't change). `None` for a
/// variant the copy couldn't be put in: its column stays empty rather than show another's values.
fn per_variant(s: &Session, count: usize) -> Vec<Option<Vec<Vec<results_table::Row>>>> {
    (0..count)
        .map(|vi| {
            if shows_variant(s, vi) {
                return Some(rows_now(s));
            }
            let mut copy = s.fork_in_memory();
            // Only worked out, never shown or saved: Restrict Editing (read only, forms…) would
            // refuse the variant change, tracked changes would mark it.
            copy.doc.settings.protection = None;
            copy.doc.settings.protect_formatting = false;
            copy.doc.settings.track_changes = false;
            // The copy's own summary would work out every variant again in it.
            remove_all(&mut copy);
            pack::apply_variant_to_session(&mut copy, vi);
            shows_variant(&copy, vi).then(|| rows_now(&copy))
        })
        .collect()
}

/// The summary's rows and its columns' names: a row for each result of each exercise, its value
/// in each variant.
fn lines(s: &Session) -> (Vec<String>, Vec<Line>) {
    let names = variant_names(s);
    let all = per_variant(s, names.len());
    (names, merge(&all))
}

/// The rows of every variant (by variant, then exercise; `None` for a variant not worked out) side
/// by side: the `k`th result of an exercise is one row, with a value from each variant (empty
/// where a variant has none).
fn merge(all: &[Option<Vec<Vec<results_table::Row>>>]) -> Vec<Line> {
    let exercises = all.iter().flatten().map(Vec::len).max().unwrap_or(0);
    let mut out = Vec::new();
    for e in 0..exercises {
        let of = |vi: usize| all.get(vi).and_then(Option::as_ref).and_then(|x| x.get(e)).map(Vec::as_slice).unwrap_or_default();
        let count = (0..all.len()).map(|vi| of(vi).len()).max().unwrap_or(0);
        for k in 0..count {
            let found: Vec<Option<&results_table::Row>> = (0..all.len()).map(|vi| of(vi).get(k)).collect();
            let Some(first) = found.iter().flatten().next() else { continue };
            // One unit for the row when every variant has the same; else each value has its own.
            let one_unit = found.iter().flatten().all(|r| r.unit == first.unit);
            let values = found
                .iter()
                .map(|r| match r {
                    Some(r) if !one_unit && !r.unit.is_empty() => format!("{} {}", r.value, r.unit),
                    Some(r) => r.value.clone(),
                    None => String::new(),
                })
                .collect();
            out.push(Line {
                exercise: e,
                question: first.question.clone(),
                symbol: first.symbol.clone(),
                values,
                unit: if one_unit { first.unit.clone() } else { String::new() },
            });
        }
    }
    out
}

/// The rows a table shows and how many it leaves out: all of them up to [`MAX_ROWS`], else one
/// row fewer, the last row counting the rest.
fn shown(lines: &[Line]) -> (&[Line], usize) {
    if lines.len() <= MAX_ROWS {
        return (lines, 0);
    }
    let keep = MAX_ROWS - 1;
    (lines.get(..keep).unwrap_or(lines), lines.len() - keep)
}

/// The table for `lines` (and a last row counting the `omitted` ones) under the columns `names`,
/// `width` points wide, headed in the words `w`; each exercise's label (`labels`) on its first row.
fn build(names: &[String], lines: &[Line], omitted: usize, labels: &[String], w: &super::words::Words, width: f32) -> Table {
    let width = if width.is_finite() { width.clamp(72.0, 2000.0) } else { 450.0 };
    let n = names.len().max(1) as f32;
    // Exercise, question, symbol, the variants sharing what is left, unit.
    let mut grid = vec![width * 0.14, width * 0.1, width * 0.12];
    grid.extend(names.iter().map(|_| width * 0.52 / n));
    grid.push(width * 0.12);
    let col = |k: usize| grid.get(k).copied().unwrap_or(36.0);
    let last = grid.len().saturating_sub(1);
    let mut t = Table::new(1, grid.len(), width);
    let words = headings(w);
    let mut heads = vec![w.exercise.to_string(), words[0].to_string(), words[1].to_string()];
    heads.extend(names.iter().map(|name| format!("{} {name}", w.pack_row_prefix)));
    heads.push(words[3].to_string());
    let mut header =
        TableRow { cells: heads.iter().enumerate().map(|(k, h)| cell(h, Align::Center, true, false, col(k))).collect(), ..TableRow::default() };
    header.props.header = true;
    let mut rows = vec![header];
    let mut seen = None;
    for l in lines {
        let label = if seen == Some(l.exercise) { "" } else { labels.get(l.exercise).map_or("", String::as_str) };
        seen = Some(l.exercise);
        let mut cells = vec![
            cell(label, Align::Center, false, false, col(0)),
            cell(&l.question, Align::Center, false, false, col(1)),
            cell(&l.symbol, Align::Center, false, true, col(2)),
        ];
        cells.extend((0..names.len()).map(|vi| cell(l.values.get(vi).map_or("", String::as_str), Align::Right, false, false, col(3 + vi))));
        cells.push(cell(&l.unit, Align::Left, false, false, col(last)));
        rows.push(TableRow { cells, ..TableRow::default() });
    }
    if omitted > 0 {
        let mut cells: Vec<_> = (0..grid.len()).map(|k| cell("", Align::Center, false, false, col(k))).collect();
        if let Some(c) = cells.first_mut() {
            *c = cell("…", Align::Center, false, false, col(0));
        }
        if let Some(c) = cells.get_mut(3) {
            *c = cell(&format!("+{omitted}"), Align::Right, false, false, col(3));
        }
        rows.push(TableRow { cells, ..TableRow::default() });
    }
    t.grid = grid;
    t.rows = rows;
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

/// The table of the document as it is now, `width` points wide.
fn table_now(s: &Session, width: f32) -> Table {
    let (names, all) = lines(s);
    let (kept, omitted) = shown(&all);
    let layout = scan(s);
    let num = numbering::current(s);
    let labels: Vec<String> = (0..layout.exercises.len()).map(|e| num.label(e)).collect();
    build(&names, kept, omitted, &labels, doc_words(s), width)
}

/// The control opening in paragraph `p`, if it is the summary's.
fn opener(p: &Paragraph) -> Option<wordcraft_doc::control::ContentControl> {
    p.objects.iter().find_map(|o| match o {
        InlineObject::ControlStart { control } if control.tag == TAG_VARIANT_SUMMARY => Some((**control).clone()),
        _ => None,
    })
}

/// A new summary's control: its content can't be edited.
fn new_control() -> wordcraft_doc::control::ContentControl {
    control(TAG_VARIANT_SUMMARY, "Summary by variant", ControlLock::ContentLocked)
}

/// With the summary on (`on`, else when the document has one): one summary, right after the last
/// exercise (or its results table), rebuilt when its values changed and hidden when every
/// exercise's solution is; any other goes. Off, every summary goes. Whether anything changed.
fn place(s: &mut Session, on: bool) -> bool {
    if !on {
        return remove_all(s);
    }
    let mut changed = detach(s);
    // Those not where the summary goes (or not as Strix makes them), from the last.
    let Some(at) = anchor(s, &scan(s)).map(|a| a + 1) else { return remove_all(s) | changed };
    let stale: Vec<(usize, usize)> = blocks(s).into_iter().filter(|&b| b != (at, at + 2) || !well_formed(s, b)).collect();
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
    let Some(last) = anchor(s, &layout) else { return remove_all(s) || changed };
    let at = last + 1;
    let w = doc_words(s);
    let title = heading(w);
    let width = items::text_width_at(s, last);
    let hide = layout.exercises.iter().all(|e| !e.show.solution);
    if blocks(s).contains(&(at, at + 2)) {
        // While hidden it is left as it is: shown again, it is rebuilt.
        if !hide && let Some(Block::Table(old)) = s.doc.body.get(at + 1).map(|b| &**b) {
            let new = table_now(s, width);
            if shape(old) != shape(&new) {
                let mut new = new;
                new.props = old.props.clone();
                if let Some(b) = s.doc.body.get_mut(at + 1) {
                    *b = Arc::new(Block::Table(new));
                }
                changed = true;
            }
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
        let table = table_now(s, width);
        let made = [
            para_block(para(STYLE_HEADING, title, vec![new_control()], 0, None)),
            Arc::new(Block::Table(table)),
            para_block(para("Normal", "", Vec::new(), 1, None)),
        ];
        for (k, b) in made.into_iter().enumerate() {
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
    for i in at..=at + 2 {
        if let Some(b) = s.doc.body.get_mut(i) {
            changed |= super::show::set_hidden(b, hide);
        }
    }
    if changed {
        s.touch();
        s.clamp_selection();
    }
    changed
}

/// The document's summary by variant, kept where it goes and up to date (nothing when it has
/// none). Whether anything changed.
pub(super) fn update(s: &mut Session) -> bool {
    if !is_on(s) {
        return false;
    }
    place(s, true)
}

/// `exercise.variantSummary`: turn the document's summary by variant on or off (`"on"`); without
/// it, read it → `{"on", "variants": [name], "rows": [{"exercise", "question", "symbol", "values":
/// {name: value}, "unit"}]}`.
pub(crate) fn command(s: &mut Session, v: &Value) -> CmdResult {
    if scan(s).exercises.is_empty() {
        return Err(CmdError::Disabled("the document has no exercise".into()));
    }
    let on = match v.get("on") {
        None | Some(Value::Null) => None,
        Some(_) => Some(p::bool(v, "on").ok_or_else(|| CmdError::Params("on: true or false".into()))?),
    };
    if let Some(on) = on
        && on != is_on(s)
    {
        place(s, on);
        s.touch();
        super::update(s);
        s.clamp_selection();
    }
    let on = is_on(s);
    let (names, all) = if on { lines(s) } else { (variant_names(s), Vec::new()) };
    let rows: Vec<Value> = all
        .iter()
        .map(|l| {
            let values: Map<String, Value> = names.iter().zip(&l.values).map(|(n, v)| (n.clone(), json!(v))).collect();
            json!({"exercise": l.exercise + 1, "question": l.question, "symbol": l.symbol, "values": values, "unit": l.unit})
        })
        .collect();
    Ok(json!({"on": on, "variants": names, "rows": rows, "omitted": shown(&all).1}))
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};
    use wordcraft_doc::{Block, Document};

    use super::*;

    fn run(s: &mut Session, id: &str, v: Value) -> Value {
        s.run(id, &v).unwrap_or_else(|e| panic!("{id}: {e}"))
    }

    /// The sample test: two problems with data in two variants and a quiz.
    fn test() -> Session {
        let mut s = Session::new(Document::new());
        run(&mut s, "file.new", json!({"template": "test"}));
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

    /// The active variant of every exercise.
    fn actives(s: &Session) -> Vec<usize> {
        scan(s).exercises.iter().map(|e| e.data.active).collect()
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

    /// What `exercise.variant` + `exercise.resultsTable` give for variant `vi` of every exercise:
    /// (exercise, question, symbol, value, unit) for each result.
    fn by_hand(s: &Session, vi: usize) -> Vec<(u64, String, String, String, String)> {
        let mut copy = Session::new(s.doc.clone());
        let n = scan(&copy).exercises.len();
        for e in 0..n {
            let variants = scan(&copy).exercises[e].data.variants.len();
            if variants > 0 {
                run(&mut copy, "exercise.variant", json!({"exercise": e + 1, "active": vi.min(variants - 1)}));
            }
        }
        let mut out = Vec::new();
        for e in 0..n {
            let r = run(&mut copy, "exercise.resultsTable", json!({"exercise": e + 1, "on": true}));
            for row in r["rows"].as_array().unwrap() {
                let f = |k: &str| row[k].as_str().unwrap().to_string();
                out.push((e as u64 + 1, f("question"), f("symbol"), f("value"), f("unit")));
            }
        }
        out
    }

    /// Criterion 1: columns A and B, each with the values `exercise.variant` +
    /// `exercise.resultsTable` give for that variant.
    #[test]
    fn a_column_per_variant_with_its_values() {
        let mut s = test();
        let off = run(&mut s, "exercise.variantSummary", json!({}));
        assert_eq!(off["on"], json!(false));
        assert_eq!(off["rows"], json!([]));
        assert!(tables(&s).is_empty());
        let r = run(&mut s, "exercise.variantSummary", json!({"on": true}));
        assert_eq!(r["on"], json!(true));
        assert_eq!(r["variants"], json!(["A", "B"]), "{r}");
        let rows = r["rows"].as_array().unwrap();
        for (vi, name) in ["A", "B"].iter().enumerate() {
            let want = by_hand(&s, vi);
            let got: Vec<(u64, String, String, String, String)> = rows
                .iter()
                .map(|row| {
                    let f = |k: &str| row[k].as_str().unwrap().to_string();
                    (row["exercise"].as_u64().unwrap(), f("question"), f("symbol"), row["values"][name].as_str().unwrap().to_string(), f("unit"))
                })
                .collect();
            assert_eq!(got, want, "variant {name}");
        }
        // The two variants differ somewhere (else the test proves nothing).
        assert!(rows.iter().any(|row| row["values"]["A"] != row["values"]["B"]), "{r}");
        // The table: its header names both variants, its rows show the same values.
        let g = grid(&s);
        let header = g.first().unwrap();
        assert_eq!(header.len(), 6, "{header:?}");
        assert!(header[3].ends_with(" A") && header[4].ends_with(" B"), "{header:?}");
        assert_eq!(g.len(), rows.len() + 1);
        for (row, line) in rows.iter().zip(g.iter().skip(1)) {
            assert_eq!(line[1], row["question"].as_str().unwrap());
            assert_eq!(line[2], row["symbol"].as_str().unwrap());
            assert_eq!(line[3], row["values"]["A"].as_str().unwrap());
            assert_eq!(line[4], row["values"]["B"].as_str().unwrap());
            assert_eq!(line[5], row["unit"].as_str().unwrap());
        }
        // After the last exercise, outside it; a second call and an update change nothing.
        let (from, to) = blocks(&s)[0];
        assert!(well_formed(&s, (from, to)));
        let layout = scan(&s);
        assert_eq!(anchor(&s, &layout), Some(from - 1));
        assert!(layout.parts[from..=to].iter().all(|(e, _)| e.is_none()));
        run(&mut s, "exercise.variantSummary", json!({"on": true}));
        assert_eq!(tables(&s).len(), 1);
        assert!(!run(&mut s, "exercise.update", json!({}))["changed"].as_bool().unwrap());
        // One undo takes it away.
        assert!(s.undo());
        assert!(tables(&s).is_empty());
    }

    /// Criterion 2: the document's active variants don't change, and the summary follows a
    /// change of the active variant without changing its columns.
    #[test]
    fn the_active_variant_stays() {
        let mut s = test();
        run(&mut s, "exercise.variant", json!({"exercise": 1, "active": 1}));
        let before = actives(&s);
        assert!(before.contains(&1), "{before:?}");
        let r = run(&mut s, "exercise.variantSummary", json!({"on": true}));
        assert_eq!(actives(&s), before);
        let read = run(&mut s, "exercise.variantSummary", json!({}));
        assert_eq!(read["rows"], r["rows"]);
        assert_eq!(actives(&s), before);
        let g = grid(&s);
        run(&mut s, "exercise.variant", json!({"exercise": 1, "active": 0}));
        assert_eq!(grid(&s), g, "every variant was already there");
        assert_eq!(run(&mut s, "exercise.variantSummary", json!({}))["rows"], r["rows"]);
    }

    /// Criterion 3: hidden in the students' copy, shown in the corrected one; `{"on": false}`
    /// takes it away.
    #[test]
    fn hidden_in_the_students_copy_and_gone_when_off() {
        let mut s = test();
        run(&mut s, "exercise.variantSummary", json!({"on": true}));
        assert!(!hidden(tables(&s)[0]));
        run(&mut s, "exercise.show", json!({"solution": false}));
        assert!(hidden(tables(&s)[0]), "the students' copy hides it");
        let (from, to) = blocks(&s)[0];
        assert!((from..=to).all(|i| matches!(s.doc.body.get(i).map(|b| &**b), Some(Block::Para(p)) if p.mark.hidden == Some(true)) || i == from + 1));
        run(&mut s, "exercise.show", json!({"solution": true}));
        assert!(!hidden(tables(&s)[0]));
        let r = run(&mut s, "exercise.variantSummary", json!({"on": false}));
        assert_eq!(r["on"], json!(false));
        assert!(tables(&s).is_empty());
        assert!(blocks(&s).is_empty());
    }

    /// The summary follows the data, comes after a results table of the last exercise, and goes
    /// with the last exercise.
    #[test]
    fn follows_the_data_and_the_last_exercise() {
        let mut s = test();
        run(&mut s, "exercise.variantSummary", json!({"on": true}));
        let n = scan(&s).exercises.len();
        run(&mut s, "exercise.resultsTable", json!({"exercise": n, "on": true}));
        let (from, _) = blocks(&s)[0];
        let rt = tagged(&s, TAG_RESULTS_TABLE);
        assert_eq!(rt.last().map(|r| r.1 + 1), Some(from), "after the results table");
        assert!(!run(&mut s, "exercise.update", json!({}))["changed"].as_bool().unwrap());
        run(&mut s, "exercise.resultsTable", json!({"exercise": n, "on": false}));
        assert_eq!(anchor(&s, &scan(&s)).map(|a| a + 1), Some(blocks(&s)[0].0));
        // Data changed: the values follow.
        let before = grid(&s);
        let data = run(&mut s, "exercise.data", json!({"exercise": 1}))["data"].clone();
        let mut data = data;
        let items = data["items"].as_array_mut().unwrap();
        for it in items.iter_mut() {
            let doubled: Vec<Value> = it["values"].as_array().unwrap().iter().map(|v| json!(format!("{}0", v.as_str().unwrap()))).collect();
            it["values"] = json!(doubled);
        }
        run(&mut s, "exercise.setData", json!({"exercise": 1, "data": data}));
        assert_ne!(grid(&s), before);
        assert_eq!(blocks(&s).len(), 1);
        // Deleting the last exercise: the summary follows the new last one.
        run(&mut s, "exercise.delete", json!({"exercise": n}));
        assert_eq!(blocks(&s).len(), 1);
        assert_eq!(anchor(&s, &scan(&s)).map(|a| a + 1), Some(blocks(&s)[0].0));
    }

    /// Saved as .docx and opened again, the summary is there and still follows. (The calculation
    /// template: the sample test's quiz loses a result when reopened, with or without a summary.)
    #[test]
    fn kept_in_docx_and_still_updated() {
        let mut s = Session::new(Document::new());
        run(&mut s, "file.new", json!({"template": "calc"}));
        run(&mut s, "exercise.variantSummary", json!({"on": true}));
        let before = grid(&s);
        assert_eq!(before.first().map(Vec::len), Some(6), "{before:?}");
        let bytes = crate::io::save_bytes("v.docx", &s.doc).unwrap();
        let mut back = Session::new(crate::io::open_bytes("v.docx", &bytes).unwrap());
        assert_eq!(grid(&back), before);
        assert_eq!(run(&mut back, "exercise.variantSummary", json!({}))["on"], json!(true));
        run(&mut back, "exercise.questions", json!({"exercise": 1, "question": 2, "resultFormat": {"decimals": 1}}));
        let g = grid(&back);
        assert_ne!(g, before, "the result format changed every variant's value");
        assert_eq!(tables(&back).len(), 1);
    }

    /// Typing in the table is refused: its content is Strix's.
    #[test]
    fn typing_is_refused() {
        let mut s = test();
        run(&mut s, "exercise.variantSummary", json!({"on": true}));
        let before = grid(&s);
        let title = heading(doc_words(&s));
        run(&mut s, "select.text", json!({"text": title}));
        assert!(s.run("text.insert", &json!({"text": "X"})).is_err());
        assert_eq!(grid(&s), before);
    }

    /// The text of the paragraph after the summary's closing paragraph, joined to it with
    /// Backspace, is the user's, not the summary's.
    fn note_joined_to_the_summary(s: &mut Session) -> usize {
        let (_, to) = blocks(s)[0];
        s.sel = crate::Selection::caret(wordcraft_doc::Pos::new(StoryRef::Body, super::super::body_path(to + 1), 0));
        run(s, "text.insert", json!({"text": "Nota del docente"}));
        s.sel = crate::Selection::caret(wordcraft_doc::Pos::new(StoryRef::Body, super::super::body_path(to + 1), 0));
        run(s, "text.backspace", json!({}));
        let joined = s.doc.body.get(to).and_then(|b| b.as_para()).map(super::super::plain).unwrap_or_default();
        assert_eq!(joined, "Nota del docente", "the note is in the summary's closing paragraph, after its end marker");
        to
    }

    fn has_note(s: &Session) -> bool {
        s.doc.body.iter().filter_map(|b| b.as_para()).any(|p| super::super::plain(p) == "Nota del docente")
    }

    /// From review, blocker 1: a note joined to the summary's closing paragraph went with the
    /// summary when it was turned off, and was hidden with it. It stays, shown, and the caret with it.
    #[test]
    fn a_note_joined_to_the_summary_stays() {
        let mut s = test();
        run(&mut s, "exercise.variantSummary", json!({"on": true}));
        let to = note_joined_to_the_summary(&mut s);
        // The students' copy hides the summary, not the note.
        run(&mut s, "exercise.show", json!({"solution": false}));
        assert!(hidden(tables(&s)[0]));
        let note = s.doc.body.iter().filter_map(|b| b.as_para()).find(|p| super::super::plain(p) == "Nota del docente").unwrap();
        assert!(note.runs.iter().all(|r| r.props.hidden != Some(true)) && note.mark.hidden != Some(true), "the note is shown");
        assert_eq!(blocks(&s), [(to - 2, to)], "the summary's own paragraphs alone");
        run(&mut s, "exercise.show", json!({"solution": true}));
        run(&mut s, "select.text", json!({"text": "Nota del docente"}));
        run(&mut s, "exercise.variantSummary", json!({"on": false}));
        assert!(blocks(&s).is_empty());
        assert!(has_note(&s), "the note outlived the summary");
        assert_eq!(s.selected_text(), "Nota del docente", "the selection stayed on it");
        // Turned off right after joining (no update in between): the note stays too.
        let mut s = test();
        run(&mut s, "exercise.variantSummary", json!({"on": true}));
        note_joined_to_the_summary(&mut s);
        assert!(remove_all(&mut s));
        assert!(has_note(&s));
        // Moved with the last exercise: the note stays where it was.
        let mut s = test();
        run(&mut s, "exercise.variantSummary", json!({"on": true}));
        note_joined_to_the_summary(&mut s);
        let n = scan(&s).exercises.len();
        run(&mut s, "exercise.delete", json!({"exercise": n}));
        assert_eq!(blocks(&s).len(), 1);
        assert!(has_note(&s));
    }

    /// From review, blocker 2: in a document protected read only, the copies inherited the
    /// protection, the variant change was refused and column B showed variant A's values. Saved
    /// protected and opened again, every column keeps its own values.
    #[test]
    fn read_only_keeps_every_variants_values() {
        let mut s = test();
        run(&mut s, "exercise.variantSummary", json!({"on": true}));
        let before = grid(&s);
        assert!(before.iter().skip(1).any(|r| r[3] != r[4]), "A and B differ: {before:?}");
        s.doc.settings.protection = Some("readOnly".into());
        let bytes = crate::io::save_bytes("ro.docx", &s.doc).unwrap();
        let back = Session::new(crate::io::open_bytes("ro.docx", &bytes).unwrap());
        assert_eq!(back.doc.settings.protection.as_deref(), Some("readOnly"));
        assert_eq!(actives(&back), actives(&s));
        // The quiz loses a result when reopened (with or without a summary): the problems' rows.
        let problems = |g: &[Vec<String>]| g.iter().take_while(|r| !r[0].ends_with('3')).cloned().collect::<Vec<_>>();
        assert_eq!(problems(&grid(&back)), problems(&before));
        // Worked out again now, still protected: the same.
        let (_, again) = lines(&back);
        let b: Vec<&str> = again.iter().filter(|l| l.exercise < 2).map(|l| l.values[1].as_str()).collect();
        let want: Vec<&str> = before.iter().skip(1).take(b.len()).map(|r| r[4].as_str()).collect();
        assert_eq!(b, want);
    }

    /// Units that differ between the variants go with each value; a result a variant lacks is
    /// empty in its column; past the row limit the last row counts the rest.
    #[test]
    fn rows_side_by_side() {
        let row = |q: &str, value: &str, unit: &str| results_table::Row {
            question: q.into(),
            symbol: "x".into(),
            value: value.into(),
            unit: unit.into(),
            ..results_table::Row::default()
        };
        let all = [Some(vec![vec![row("a)", "1", "m"), row("b)", "2", "s")]]), Some(vec![vec![row("a)", "20", "cm")]])];
        let lines = merge(&all);
        // A variant not worked out: an empty column, the others as they are.
        let partial = merge(&[None, Some(vec![vec![row("a)", "20", "cm")]])]);
        assert_eq!((partial[0].values.clone(), partial[0].unit.as_str()), (vec![String::new(), "20".to_string()], "cm"));
        assert_eq!(lines.len(), 2);
        assert_eq!((lines[0].values.clone(), lines[0].unit.as_str()), (vec!["1 m".to_string(), "20 cm".to_string()], ""));
        assert_eq!((lines[1].values.clone(), lines[1].unit.as_str()), (vec!["2".to_string(), String::new()], "s"));
        let s = test();
        let t = build(&["A".into(), "B".into()], &lines, 0, &["1".into()], doc_words(&s), 400.0);
        assert_eq!(shape(&t).0[1], ["1", "a)", "x", "1 m", "20 cm", ""]);
        assert_eq!(shape(&t).0[2], ["", "b)", "x", "2", "", "s"], "the exercise's label on its first row only");
        let t = build(&["A".into()], &lines, 3, &["1".into()], doc_words(&s), 400.0);
        assert_eq!(shape(&t).0.last().unwrap(), &["…", "", "", "+3", ""]);
        let huge = vec![Line::default(); MAX_ROWS + 5];
        let (kept, omitted) = shown(&huge);
        assert_eq!((kept.len(), omitted), (MAX_ROWS - 1, 6));
    }

    /// Criterion 4: with the summary on, the assessment pack (whose copies work out their own
    /// summaries) is still exported, and the document is left as it was.
    #[test]
    fn the_pack_is_exported_with_the_summary_on() {
        let mut s = test();
        run(&mut s, "exercise.variantSummary", json!({"on": true}));
        let (before, active) = (grid(&s), actives(&s));
        let pack = run(&mut s, "file.exportPack", json!({"returnBytes": true, "includeDsa": false}));
        assert_eq!(pack["exported"], json!(true), "{pack}");
        assert_eq!(pack["variants"], json!(["A", "B"]));
        assert_eq!((grid(&s), actives(&s)), (before, active));
        assert_eq!(blocks(&s).len(), 1);
    }

    /// The Teacher Key's Multi-Variant Synoptic Table as `file.exportPack` builds it: its cells.
    fn teacher_key_synopsis(s: &Session) -> Vec<Vec<String>> {
        let names = pack::collect_variant_names(s);
        let cols: Vec<_> = (0..names.len()).map(|vi| pack::synoptic_column(s, vi)).collect();
        let teacher = pack::teacher_key(s, &names, &cols);
        // The synoptic table comes last, after the summary by variant when there is one.
        teacher.doc.body.iter().rev().find_map(|b| if let Block::Table(t) = &**b { Some(shape(t).0) } else { None }).unwrap()
    }

    /// From review, blocker 3 (criterion 4): the Teacher Key's synoptic table has the same cells
    /// with the summary on as with it off, A and B each with its own values, those the summary shows.
    #[test]
    fn the_teacher_keys_synopsis_is_unchanged() {
        let mut s = test();
        let off = teacher_key_synopsis(&s);
        let r = run(&mut s, "exercise.variantSummary", json!({"on": true}));
        let on = teacher_key_synopsis(&s);
        assert_eq!(on, off);
        let header = &on[0];
        assert_eq!(header.len(), 3, "{header:?}");
        assert!(header[1].ends_with(" A") && header[2].ends_with(" B"), "{header:?}");
        assert!(on.iter().skip(1).any(|row| row[1] != row[2]), "A and B differ: {on:?}");
        // Each calculation's value in its variant's column, on its question's row.
        let num = numbering::current(&s);
        let mut checked = 0;
        for row in r["rows"].as_array().unwrap().iter().filter(|row| row["symbol"] != "") {
            let e = usize::try_from(row["exercise"].as_u64().unwrap() - 1).unwrap();
            let label = format!("{} {}", num.label(e), row["question"].as_str().unwrap());
            let line = on.iter().find(|l| l[0] == label).unwrap_or_else(|| panic!("{label} in {on:?}"));
            for (k, name) in ["A", "B"].iter().enumerate() {
                let value = row["values"][name].as_str().unwrap();
                assert!(line[k + 1].contains(&format!("= {value} ")), "{label} {name}: {value} in {line:?}");
            }
            checked += 1;
        }
        assert!(checked >= 4, "{r}");
    }

    /// From review, blocker 4: in a document protected read only, `exercise.show` is refused in
    /// the pack's copies, so the students' PDFs showed the summary, every variant's answers. No
    /// student copy, DSA or not, has it; the Teacher Key keeps it; the pack is still exported.
    #[test]
    fn no_students_copy_has_the_summary_even_protected() {
        let mut s = test();
        run(&mut s, "exercise.variantSummary", json!({"on": true}));
        s.doc.settings.protection = Some("readOnly".into());
        for vi in 0..2 {
            for dsa in [false, true] {
                let copy = pack::student_copy(&s, vi, dsa);
                assert!(blocks(&copy).is_empty(), "variant {vi}, DSA {dsa}");
                assert!(scan(&copy).exercises.len() == 3, "the exercises are all there");
            }
        }
        let names = pack::collect_variant_names(&s);
        let cols: Vec<_> = (0..names.len()).map(|vi| pack::synoptic_column(&s, vi)).collect();
        assert_eq!(blocks(&pack::teacher_key(&s, &names, &cols)).len(), 1, "the Teacher Key keeps it");
        let pack = run(&mut s, "file.exportPack", json!({"returnBytes": true}));
        assert_eq!(pack["exported"], json!(true), "{pack}");
        assert_eq!(pack["files"].as_array().map(Vec::len), Some(5), "{pack}");
        assert_eq!(blocks(&s).len(), 1, "the document keeps it");
    }

    #[test]
    fn hostile_params_never_panic() {
        let mut s = Session::new(Document::new());
        assert!(matches!(s.run("exercise.variantSummary", &json!({})), Err(CmdError::Disabled(_))));
        let mut s = test();
        for v in [json!({"on": "yes"}), json!({"on": 1}), json!({"on": []}), json!({"on": {"a": 1}})] {
            assert!(s.run("exercise.variantSummary", &v).is_err(), "{v}");
        }
        assert!(tables(&s).is_empty());
    }
}
