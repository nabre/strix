//! Calculated tables: writing their cells (as text or equations) and the commands that insert,
//! toggle and shape them.

use super::{
    MAX_DEPTH, MAX_REGIONS, TOTAL_SIGN, cell_equation, cell_text, formula_equals, options, recalculate, show_header_equals, style_units, typed,
};
use crate::{CmdError, CmdResult, Session, p};
use serde_json::{Value, json};
use std::sync::Arc;
use strix_calc::Worksheet;
use wordcraft_doc::math::{Math, parse_linear, to_linear};
use wordcraft_doc::props::Rgb;
use wordcraft_doc::{Block, InlineObject, Paragraph, Table};

/// Writes computed cells of the calculated table in top-level block `top`: the cell's first
/// paragraph gets the new text in its first run's formatting (a paragraph holding objects is left
/// alone).
/// A table shown as equations: each cell with text is one equation (its units in the Unit
/// style), an empty cell an empty paragraph; only the cells that change are touched. Returns how
/// many changed.
pub(super) fn write_math_cells(s: &mut Session, top: usize, grid: &[Vec<(String, Vec<String>)>], color: Rgb) -> usize {
    let Some(block) = s.doc.body.get_mut(top) else { return 0 };
    let Block::Table(t) = Arc::make_mut(block) else { return 0 };
    let mut changed = 0;
    for (r, (row, texts)) in t.rows.iter_mut().zip(grid).enumerate() {
        for (cell, (text, units)) in row.cells.iter_mut().zip(texts) {
            let Some(first) = cell.blocks.first_mut() else { continue };
            let Block::Para(p) = &**first else { continue };
            let mut props = p.runs.first().map_or_else(|| p.mark.clone(), |r| r.props.clone());
            props.hidden = None;
            // A header formula written spreadsheet style (`= q·L²/8`): its `=` stays text,
            // hidden, before the equation ([`hide_formula_equals`]).
            let cut = if r == 0 { formula_equals(text) } else { 0 };
            let body = text.get(cut..).unwrap_or(text);
            let mut nodes = parse_linear(body);
            style_units(&mut nodes, units, color, 0);
            // A label (`Support`, `Beam 2`) stays words: no italics, no units; so do the total
            // row's sign and a cell that found no data.
            // A number with its unit stuck to it (`500cm`) is a quantity, not a word.
            let quantity = text.trim_start().starts_with(|c: char| c.is_ascii_digit()) && !units.is_empty();
            let label =
                cut == 0 && ((is_label(text) && !quantity) || text.trim() == TOTAL_SIGN || (!text.trim().is_empty() && strix_calc::is_blank(text)));
            let lead_hidden = p.text.starts_with('=') && p.runs.first().is_some_and(|r| r.props.hidden == Some(true));
            let same = match p.objects.as_slice() {
                [InlineObject::Equation { math, .. }] => !label && math.nodes == nodes && lead_hidden == (cut > 0),
                [] => (text.is_empty() || label) && p.text.trim() == text.as_str(),
                // Anything else in the cell (a note's reference, a picture) is not the
                // calculations' to replace: left alone, as `write_cells` leaves it.
                _ => true,
            };
            if same {
                continue;
            }
            let lead = if cut > 0 { "=" } else { "" };
            let mut new = Paragraph::with_text(if label { text.as_str() } else { lead }, props.clone());
            if cut > 0 && new.format(0, lead.len(), &|c| c.hidden = Some(true)).is_err() {
                continue;
            }
            if !body.is_empty() && !label {
                let math = Math { nodes, ..Math::default() };
                let obj = InlineObject::Equation { linear: to_linear(&math.nodes), math, display: false };
                if new.insert_object(lead.len(), obj, &props).is_err() {
                    continue;
                }
            }
            new.props = p.props.clone();
            new.mark = p.mark.clone();
            *Arc::make_mut(first) = Block::Para(new);
            changed += 1;
        }
    }
    changed
}

/// The units of a header cell's unit, in square brackets (`A_i [m^2]`, `= q·L/2 [kN]`) or in
/// parentheses closing a name (`q (kN/m)`), as [`Worksheet::units_in`] finds them after a number.
pub(super) fn header_units(ws: &Worksheet, header: &str) -> Vec<String> {
    let t = header.trim_end();
    let inner = match (t.rfind('['), t.ends_with(']')) {
        (Some(open), true) => t.get(open + 1..t.len() - 1),
        _ if t.ends_with(')') && !t.contains('=') => t.rfind('(').and_then(|open| t.get(open + 1..t.len() - 1)),
        _ => None,
    };
    inner.filter(|u| !u.trim().is_empty()).map_or_else(Vec::new, |u| ws.units_in(&format!("1 {u}")))
}

/// A cell that names rather than computes: a word or words (`Support`, `Beam 2`), with no digit
/// where a quantity would be, no `=`, brackets or subscripts. Single letters (`A`) are symbols.
pub(super) fn is_label(text: &str) -> bool {
    let t = text.trim();
    t.chars().filter(|c| c.is_alphabetic()).count() >= 2
        && t.split_whitespace().all(|w| w.chars().count() >= 2 || w.chars().all(|c| c.is_ascii_digit()))
        && !t.chars().any(|c| matches!(c, '=' | '[' | ']' | '(' | ')' | '_' | '^' | '/' | '*' | '·' | '+' | '-'))
        && !t.split_whitespace().next().is_some_and(|w| w.chars().all(|c| c.is_ascii_digit() || c == '.' || c == ','))
}

/// A table shown as equations turned back to text: each cell equation becomes its linear text.
fn unmath_cells(t: &mut Table) {
    for row in &mut t.rows {
        for cell in &mut row.cells {
            let Some(first) = cell.blocks.first_mut() else { continue };
            let Block::Para(p) = &**first else { continue };
            let Some(text) = cell_equation(p) else { continue };
            // Not the hidden `=` of a header formula: the calculations hide it again.
            let mut props = p.runs.first().map_or_else(|| p.mark.clone(), |r| r.props.clone());
            props.hidden = None;
            // As typed: the thin space an equation sets before a unit is a plain space in text.
            let mut new = Paragraph::with_text(&text.replace('\u{2009}', " "), props);
            new.props = p.props.clone();
            new.mark = p.mark.clone();
            *Arc::make_mut(first) = Block::Para(new);
        }
    }
}

pub(super) fn math_cells(s: &mut Session, v: &Value) -> CmdResult {
    need_calc_table_place(s)?;
    let (tp, _, _) = s.sel.focus.path.cell().ok_or_else(|| CmdError::Disabled("the cursor isn't in a table".into()))?;
    let story = s.sel.focus.story;
    let t = s.doc.table_mut(story, &tp)?;
    let on = p::bool(v, "value").unwrap_or(!t.props.calc_math);
    t.props.calc_math = on;
    if on {
        // Shown as equations, the table is calculated: its first row is the header.
        let was = t.props.calc;
        t.props.calc = true;
        if !was {
            calc_header(s)?;
        }
    } else {
        unmath_cells(t);
    }
    let (tp, _, _) = s.sel.focus.path.cell().ok_or_else(|| CmdError::Disabled("the cursor isn't in a table".into()))?;
    super::table::touch_cells(s, &tp)?;
    let report = recalculate(s, &options(s, v));
    Ok(json!({"math": on, "recalculated": report}))
}

pub(super) fn write_cells(s: &mut Session, top: usize, list: &[(usize, usize, String)]) {
    let Some(block) = s.doc.body.get_mut(top) else { return };
    let Block::Table(t) = Arc::make_mut(block) else { return };
    for (r, c, text) in list {
        let Some(cell) = t.rows.get_mut(*r).and_then(|row| row.cells.get_mut(*c)) else { continue };
        let Some(first) = cell.blocks.first_mut() else { continue };
        let Block::Para(p) = Arc::make_mut(first) else { continue };
        if !p.objects.is_empty() {
            continue;
        }
        let props = p.runs.first().map_or_else(|| p.mark.clone(), |r| r.props.clone());
        let mut new = Paragraph::with_text(text, props);
        new.props = p.props.clone();
        new.mark = p.mark.clone();
        *p = new;
    }
}

pub(super) fn insert(s: &mut Session, v: &Value) -> CmdResult {
    let text = p::req_str(v, "text")?.trim().to_string();
    if text.is_empty() {
        return Err(CmdError::Params("give the statement as text".into()));
    }
    if text.chars().count() > strix_calc::MAX_INPUT_CHARS {
        return Err(CmdError::Params(format!("a statement is at most {} characters", strix_calc::MAX_INPUT_CHARS)));
    }
    let text = typed::tidy(&text);
    let mut eq = json!({"linear": text, "edit": false, "calc": true});
    if let Some(d) = p::bool(v, "display") {
        eq["display"] = json!(d);
    }
    s.run("insert.equation", &eq).map_err(|e| CmdError::Failed(e.to_string()))?;
    let report = recalculate(s, &options(s, v));
    // What the statement shows once calculated (its result or `⚠`), at once.
    let shown = equation_before_caret(s);
    Ok(json!({"inserted": true, "shown": shown, "recalculated": report}))
}

/// The linear text of the equation just before the caret (the one just inserted).
fn equation_before_caret(s: &Session) -> Option<String> {
    let focus = &s.sel.focus;
    let para = s.doc.para(focus.story, &focus.path)?;
    let (_, o) = para.objects_with_offsets().filter(|(at, _)| *at < focus.off).last()?;
    match o {
        InlineObject::Equation { math, .. } => Some(to_linear(&math.nodes)),
        _ => None,
    }
}

/// Turns the equation at the caret into a calculation region or back, then recalculates.
pub(super) fn toggle_equation(s: &mut Session, v: &Value) -> CmdResult {
    let at = super::equation::equation_at_caret(s).ok_or_else(|| CmdError::Disabled("no equation at the caret".into()))?;
    let para = s.doc.para_mut(at.story, &at.path).map_err(|e| CmdError::Failed(e.to_string()))?;
    let Some(InlineObject::Equation { math, .. }) = para.object_at_mut(at.off) else {
        return Err(CmdError::Failed("no equation there".into()));
    };
    let on = p::bool(v, "value").unwrap_or(!math.calc);
    if math.calc != on {
        math.calc = on;
        // The kept source XML can't carry the flag: the writer uses the nodes from now on.
        math.omml.clear();
        para.touch();
    }
    let report = recalculate(s, &options(s, v));
    Ok(json!({"calc": on, "recalculated": report}))
}

const NO_TABLE: &str = "the cursor isn't in a table";
pub(super) const NESTED_TABLE: &str = "a table inside another table is never calculated";
pub(super) const NOT_BODY: &str = "only tables in the body of the document are calculated";

/// Why the table at the caret can't be a calculated table: the calculations read the top-level
/// tables of the body only ([`items`]), so a table inside another table, or in a header, a
/// footer, a note or a text box, would get the header and the style and never a result.
pub(super) fn calc_table_place(s: &Session) -> Option<&'static str> {
    let Some((tp, _, _)) = s.sel.focus.path.cell() else { return Some(NO_TABLE) };
    if s.sel.focus.story != wordcraft_doc::StoryRef::Body {
        Some(NOT_BODY)
    } else if tp.0.len() != 1 {
        Some(NESTED_TABLE)
    } else {
        None
    }
}

/// [`calc_table_place`] as a command's refusal.
fn need_calc_table_place(s: &Session) -> Result<(), CmdError> {
    calc_table_place(s).map_or(Ok(()), |why| Err(CmdError::Disabled(why.into())))
}

/// Whether the table at the caret has the calculated flag (wherever it is).
pub(super) fn caret_table_is_calc(s: &Session) -> bool {
    s.sel.focus.path.cell().and_then(|(tp, _, _)| s.doc.table(s.sel.focus.story, &tp)).is_some_and(|t| t.props.calc)
}

/// Turns the table at the caret into a calculated table or back, then recalculates.
pub(super) fn toggle_table(s: &mut Session, v: &Value) -> CmdResult {
    let (tp, _, _) = s.sel.focus.path.cell().ok_or_else(|| CmdError::Disabled(NO_TABLE.into()))?;
    let story = s.sel.focus.story;
    // Where tables are never calculated the flag (from a file) can only come off.
    if p::bool(v, "value").unwrap_or(!caret_table_is_calc(s)) {
        need_calc_table_place(s)?;
    }
    let t = s.doc.table_mut(story, &tp)?;
    let on = p::bool(v, "value").unwrap_or(!t.props.calc);
    let was = t.props.calc;
    t.props.calc = on;
    if !on && was {
        show_header_equals(t);
    }
    if on && !was {
        calc_header(s)?;
    }
    let (tp, _, _) = s.sel.focus.path.cell().ok_or_else(|| CmdError::Disabled("the cursor isn't in a table".into()))?;
    super::table::touch_cells(s, &tp)?;
    let report = recalculate(s, &options(s, v));
    Ok(json!({"calc": on, "recalculated": report}))
}

pub(super) fn cell_names(s: &mut Session, v: &Value) -> CmdResult {
    let names = match p::str(v, "value") {
        Some("none") => None,
        Some(word) => {
            Some(wordcraft_doc::props::CellNames::parse(word).ok_or_else(|| CmdError::Params("value: columnRow, rowColumn or none".into()))?)
        }
        None => return Err(CmdError::Params("value: columnRow, rowColumn or none".into())),
    };
    need_calc_table_place(s)?;
    let (tp, _, _) = s.sel.focus.path.cell().ok_or_else(|| CmdError::Disabled("the cursor isn't in a table".into()))?;
    let story = s.sel.focus.story;
    let t = s.doc.table_mut(story, &tp)?;
    t.props.calc_names = names;
    // A data table is a calculated table.
    let was = t.props.calc;
    if names.is_some() {
        t.props.calc = true;
        if !was {
            calc_header(s)?;
        }
    }
    let (tp, _, _) = s.sel.focus.path.cell().ok_or_else(|| CmdError::Disabled("the cursor isn't in a table".into()))?;
    super::table::touch_cells(s, &tp)?;
    let report = recalculate(s, &options(s, v));
    Ok(json!({"names": names.map_or("none", |n| n.name()), "recalculated": report}))
}

/// Runs table command `id` with the caret in cell (`row`, `col`) of the table at the caret, then
/// puts the caret back where it was, moved with its cell (`rows`, `cols`: how the command
/// shifts the rows and columns from 0 on: +1 inserted, −1 deleted).
fn at_first_cell(s: &mut Session, id: &str, rows: i32, cols: i32) -> Result<(), CmdError> {
    let (tp, _, _) = s.sel.focus.path.cell().ok_or_else(|| CmdError::Disabled("the cursor isn't in a table".into()))?;
    let keep = s.sel.clone();
    let mut at = tp.0.clone();
    at.extend([0, 0, 0]);
    s.sel = crate::Selection::caret(wordcraft_doc::Pos::new(keep.focus.story, wordcraft_doc::Path(at), 0));
    let done = s.run(id, &json!({}));
    let depth = tp.0.len();
    let shift = |mut p: wordcraft_doc::Pos| {
        if p.path.0.len() > depth + 1 && p.path.0.get(..depth) == Some(&tp.0[..]) {
            let gone = cols < 0 && p.path.0.get(depth + 1) == Some(&0);
            for (k, by) in [(depth, rows), (depth + 1, cols)] {
                if let Some(i) = p.path.0.get_mut(k) {
                    *i = i.saturating_add_signed(by);
                }
            }
            // In the column that went: the start of the first cell left in its row.
            if gone {
                p.path.0.truncate(depth + 2);
                if let Some(c) = p.path.0.get_mut(depth + 1) {
                    *c = 0;
                }
                p.path.0.push(0);
                p.off = 0;
            }
        }
        p
    };
    s.sel = crate::Selection { anchor: shift(keep.anchor), focus: shift(keep.focus) };
    done.map(|_| ()).map_err(|e| CmdError::Failed(e.to_string()))
}

/// The table at the caret just became calculated: its first row is the header the calculations
/// are read from (Table Design › Header Row, repeated at the top of each page). When that row
/// holds values (a table of numbers), an empty header row goes above it.
fn calc_header(s: &mut Session) -> Result<(), CmdError> {
    let (tp, _, _) = s.sel.focus.path.cell().ok_or_else(|| CmdError::Disabled("the cursor isn't in a table".into()))?;
    let story = s.sel.focus.story;
    let values = s.doc.table(story, &tp).and_then(|t| t.rows.first()).is_some_and(|row| {
        let texts: Vec<String> = row.cells.iter().map(|c| cell_text(&c.blocks)).collect();
        let value = |t: &str| t.trim().starts_with(|c: char| c.is_ascii_digit() || matches!(c, '-' | '+' | '.' | '−')) && !t.contains('=');
        texts.iter().any(|t| !t.trim().is_empty()) && texts.iter().all(|t| t.trim().is_empty() || value(t))
    });
    if values {
        at_first_cell(s, "table.insertRowAbove", 1, 0)?;
    }
    calc_style(s)?;
    let (tp, _, _) = s.sel.focus.path.cell().ok_or_else(|| CmdError::Disabled("the cursor isn't in a table".into()))?;
    let t = s.doc.table_mut(story, &tp)?;
    t.props.look.header_row = true;
    if let Some(row) = t.rows.first_mut() {
        row.props.header = true;
        // Bold, so it reads as the header whatever the table's style.
        for cell in &mut row.cells {
            for b in &mut cell.blocks {
                if let Block::Para(p) = Arc::make_mut(b) {
                    p.mark.bold = Some(true);
                    for r in &mut p.runs {
                        r.props.bold = Some(true);
                    }
                }
            }
        }
    }
    Ok(())
}

/// What a cell of a table shown as equations holds where the caret is, for typing straight into
/// its equation: the whole cell is the equation's place (`docs/calc.md`, Cells as equations).
#[derive(Clone, Debug, PartialEq)]
pub enum MathCell {
    /// An empty cell: its paragraph's start, where an equation goes.
    Empty(wordcraft_doc::Pos),
    /// A cell that is one equation: the equation object (a header formula's hidden `=` before
    /// it).
    Equation(wordcraft_doc::Pos),
}

/// The cell of a table shown as equations (top-level, calculated) that `pos` is in, when it is
/// empty or one equation and `pos` is in its first paragraph; `None` for any other place.
pub fn math_cell_at(s: &Session, pos: &wordcraft_doc::Pos) -> Option<MathCell> {
    let (tp, _, _) = pos.path.cell()?;
    let t = s.doc.table(pos.story, &tp)?;
    // Only top-level body tables are calculated, and only a cell's first paragraph is read.
    if pos.story != wordcraft_doc::StoryRef::Body
        || tp.0.len() != 1
        || !(t.props.calc && t.props.calc_math)
        || pos.path.0.get(3) != Some(&0)
        || pos.path.0.len() != 4
    {
        return None;
    }
    let p = s.doc.para_at(pos)?;
    let obj = wordcraft_doc::para::OBJ;
    let at = |off: usize| wordcraft_doc::Pos { off, ..pos.clone() };
    match p.objects.as_slice() {
        [] if p.text.trim().is_empty() => Some(MathCell::Empty(at(0))),
        [InlineObject::Equation { .. }] if p.text == obj.to_string() || p.text == format!("={obj}") => {
            p.text.find(obj).map(|off| MathCell::Equation(at(off)))
        }
        _ => None,
    }
}

/// Typing in a cell of a table shown as equations types in its equation: an empty cell gets one
/// first (one undo step with what is typed), a cell that is one equation is edited at its end.
/// `None` when `id`/`v` is not plain typing there (the command then runs as usual).
pub(crate) fn type_in_math_cell(s: &mut Session, id: &str, v: &Value) -> Option<Result<Value, CmdError>> {
    if id != "text.insert" || s.math.is_some() || !s.sel.is_collapsed() || p::bool(v, "raw") == Some(true) || p::bool(v, "paragraphs") == Some(true) {
        return None;
    }
    let text = p::str(v, "text")?.to_string();
    if text.is_empty() || text.contains(['\n', '\r', '\t', '\u{b}', '\u{c}']) {
        return None;
    }
    let cell = math_cell_at(s, &s.sel.focus.clone())?;
    let opened = match cell {
        MathCell::Empty(at) => {
            s.sel = crate::Selection::caret(at);
            s.run("insert.equation", &json!({"linear": "", "display": false, "calc": false, "edit": true}))
        }
        MathCell::Equation(at) => {
            s.sel = crate::Selection::caret(at);
            s.run("equation.edit", &json!({}))
        }
    };
    if let Err(e) = opened {
        return Some(Err(e));
    }
    s.join_next_undo();
    Some(s.run("equation.type", &json!({"text": text})))
}

/// The table style a calculated table takes when it has the default look (Table Grid): a grid of
/// thin lines, the header row's bottom edge and the total row's top edge drawn heavier, so the
/// names and formulas stand apart from the values and the totals from the rows they sum.
pub const CALC_TABLE_STYLE: &str = "Calculated Table";

/// Gives the table at the caret [`CALC_TABLE_STYLE`] (added to the document's styles the first
/// time) when it has no style or Table Grid; a style the user chose stays.
fn calc_style(s: &mut Session) -> Result<(), CmdError> {
    let (tp, _, _) = s.sel.focus.path.cell().ok_or_else(|| CmdError::Disabled("the cursor isn't in a table".into()))?;
    let story = s.sel.focus.story;
    let current = s.doc.table(story, &tp).and_then(|t| t.props.style.clone());
    let grid = super::table_style::table_style_id(s, "TableGrid");
    if current.is_some() && current != grid {
        return Ok(());
    }
    let id = match super::table_style::table_style_id(s, CALC_TABLE_STYLE) {
        Some(id) => id,
        None => {
            let edge = |edges: &str| json!({"edges": edges, "style": "single", "width": 1.5});
            let made = s
                .run(
                    "table.newStyle",
                    &json!({
                        "name": CALC_TABLE_STYLE,
                        "apply": false,
                        "wholeTable": {"borders": {"edges": "all", "style": "single", "width": 0.5}},
                        "headerRow": {"bold": true, "borders": edge("bottom")},
                        "totalRow": {"borders": edge("top")},
                    }),
                )
                .map_err(|e| CmdError::Failed(e.to_string()))?;
            made.get("id").and_then(Value::as_str).map(str::to_string).ok_or_else(|| CmdError::Failed("no table style".into()))?
        }
    };
    let (tp, _, _) = s.sel.focus.path.cell().ok_or_else(|| CmdError::Disabled("the cursor isn't in a table".into()))?;
    s.doc.table_mut(story, &tp)?.props.style = Some(id);
    Ok(())
}

/// The ordinal column (column "0") on or off: a first column headed "i" added, or removed.
pub(super) fn calc_index(s: &mut Session, v: &Value) -> CmdResult {
    need_calc_table_place(s)?;
    let (tp, _, _) = s.sel.focus.path.cell().ok_or_else(|| CmdError::Disabled("the cursor isn't in a table".into()))?;
    let story = s.sel.focus.story;
    let t = s.doc.table(story, &tp).ok_or_else(|| CmdError::Failed("no table".into()))?;
    let now = t.props.calc && t.props.calc_index;
    // The ordinal column stays when the table stops calculating: its flag says it is there.
    let has_column = t.props.calc_index;
    let on = p::bool(v, "value").unwrap_or(!now);
    if on != now || (!on && has_column) {
        if on && !t.props.calc {
            toggle_table(s, &json!({"value": true}))?;
        }
        if on && has_column {
            // Calculating again: the column is there already.
        } else if on {
            at_first_cell(s, "table.insertColumnLeft", 0, 1)?;
            let (tp, _, _) = s.sel.focus.path.cell().ok_or_else(|| CmdError::Disabled("the cursor isn't in a table".into()))?;
            write_cell_text(s, story, &tp, 0, 0, "i")?;
            // Bold like the rest of the header.
            if let Some(Block::Para(p)) =
                s.doc.table_mut(story, &tp)?.rows.first_mut().and_then(|r| r.cells.first_mut()).and_then(|c| c.blocks.first_mut()).map(Arc::make_mut)
            {
                p.mark.bold = Some(true);
                p.runs.iter_mut().for_each(|r| r.props.bold = Some(true));
            }
        } else {
            at_first_cell(s, "table.deleteColumn", 0, -1)?;
        }
        let (tp, _, _) = s.sel.focus.path.cell().ok_or_else(|| CmdError::Disabled("the cursor isn't in a table".into()))?;
        s.doc.table_mut(story, &tp)?.props.calc_index = on;
        super::table::touch_cells(s, &tp)?;
    }
    let report = recalculate(s, &options(s, v));
    Ok(json!({"index": on, "recalculated": report}))
}

/// The header cell of the column the caret is in (by grid column, so merged cells line up), and
/// its index in the header row.
pub(super) fn column_header(s: &Session) -> Option<(usize, &wordcraft_doc::table::Cell)> {
    let (tp, row, col) = s.sel.focus.path.cell()?;
    let t = s.doc.table(s.sel.focus.story, &tp)?;
    let h = t.cell_at_grid(0, t.grid_col(row, col))?;
    Some((h, t.rows.first()?.cells.get(h)?))
}

/// The column at the caret summed in the total row or not (`CellProps::calc_no_total` on its
/// header cell). Summing a column turns the total row on; the table is made calculated.
pub(super) fn calc_total(s: &mut Session, v: &Value) -> CmdResult {
    need_calc_table_place(s)?;
    let (h, cell) = column_header(s).ok_or_else(|| CmdError::Disabled("the cursor isn't in a table".into()))?;
    let on = p::bool(v, "value").unwrap_or(cell.props.calc_no_total);
    let calc = s.sel.focus.path.cell().and_then(|(tp, _, _)| s.doc.table(s.sel.focus.story, &tp)).is_some_and(|t| t.props.calc);
    if !calc {
        toggle_table(s, &json!({"value": true}))?;
    }
    let (tp, _, _) = s.sel.focus.path.cell().ok_or_else(|| CmdError::Disabled("the cursor isn't in a table".into()))?;
    // Making it calculated may have put a header row above: the column's header is found again.
    let h = column_header(s).map_or(h, |(h, _)| h);
    let t = s.doc.table_mut(s.sel.focus.story, &tp)?;
    let cell = t.rows.first_mut().and_then(|r| r.cells.get_mut(h)).ok_or_else(|| CmdError::Failed("no header cell".into()))?;
    cell.props.calc_no_total = !on;
    if on {
        t.props.look.total_row = true;
    }
    super::table::touch_cells(s, &tp)?;
    let report = recalculate(s, &options(s, v));
    Ok(json!({"total": on, "recalculated": report}))
}

/// Sets the text of cell (`row`, `col`) of the table at `tp`: its first paragraph, its look kept.
fn write_cell_text(
    s: &mut Session,
    story: wordcraft_doc::StoryRef,
    tp: &wordcraft_doc::Path,
    row: usize,
    col: usize,
    text: &str,
) -> Result<(), CmdError> {
    let t = s.doc.table_mut(story, tp)?;
    let cell = t.rows.get_mut(row).and_then(|r| r.cells.get_mut(col)).ok_or_else(|| CmdError::Failed("no such cell".into()))?;
    let first = cell.blocks.first_mut().ok_or_else(|| CmdError::Failed("an empty cell".into()))?;
    if let Block::Para(p) = Arc::make_mut(first) {
        let props = p.runs.first().map_or_else(|| p.mark.clone(), |r| r.props.clone());
        let mut new = Paragraph::with_text(text, props);
        new.props = p.props.clone();
        new.mark = p.mark.clone();
        *p = new;
    }
    Ok(())
}

/// Inserts a table and turns it into a calculated table.
pub(super) fn insert_table(s: &mut Session, v: &Value) -> CmdResult {
    // The table would be inside another, or outside the body: never calculated there.
    if s.sel.focus.story != wordcraft_doc::StoryRef::Body {
        return Err(CmdError::Disabled(NOT_BODY.into()));
    }
    if s.sel.focus.path.cell().is_some() {
        return Err(CmdError::Disabled(NESTED_TABLE.into()));
    }
    let cells = given_cells(v)?;
    let rows = cells.as_ref().map_or_else(|| p::u64(v, "rows").unwrap_or(4), |c| c.len() as u64).clamp(2, MAX_TABLE_ROWS);
    let cols =
        cells.as_ref().map_or_else(|| p::u64(v, "cols").unwrap_or(3), |c| c.iter().map(Vec::len).max().unwrap_or(1) as u64).clamp(1, MAX_TABLE_COLS);
    s.run("insert.table", &json!({"rows": rows, "cols": cols})).map_err(|e| CmdError::Failed(e.to_string()))?;
    let Some(cells) = cells else {
        return toggle_table(s, &json!({"value": true}));
    };
    let (tp, _, _) = s.sel.focus.path.cell().ok_or_else(|| CmdError::Failed("the table was not inserted".into()))?;
    let story = s.sel.focus.story;
    {
        let t = s.doc.table_mut(story, &tp)?;
        for (row, texts) in t.rows.iter_mut().zip(&cells) {
            for (cell, text) in row.cells.iter_mut().zip(texts) {
                if let Some(Block::Para(para)) = cell.blocks.first_mut().map(Arc::make_mut)
                    && !text.is_empty()
                {
                    let props = para.props_of_char(0).clone();
                    para.insert_text(0, text, &props).map_err(|e| CmdError::Failed(e.to_string()))?;
                }
            }
        }
    }
    super::table::touch_cells(s, &tp)?;
    let report = toggle_table(s, &json!({"value": true}))?;
    // The cells as calculated, then the caret after the table, where the next statement goes.
    let shown: Vec<Vec<String>> = s
        .doc
        .table(story, &tp)
        .map(|t| {
            t.rows
                .iter()
                .map(|r| r.cells.iter().map(|c| c.blocks.first().and_then(|b| b.as_para()).map(|p| p.plain_text()).unwrap_or_default()).collect())
                .collect()
        })
        .unwrap_or_default();
    let top = tp.0.first().copied().unwrap_or(0) as usize;
    if top + 1 >= s.doc.body.len() {
        s.doc.body.push(Arc::new(Block::Para(wordcraft_doc::Paragraph::default())));
    }
    s.sel = crate::Selection::caret(wordcraft_doc::Pos::new(story, wordcraft_doc::Path::top(top + 1), 0));
    s.touch();
    Ok(json!({"calc": true, "cells": shown, "recalculated": report["recalculated"]}))
}

/// Most rows and columns `calc.insertTable` makes.
const MAX_TABLE_ROWS: u64 = 1000;
const MAX_TABLE_COLS: u64 = 63;
/// Longest text of one cell given to `calc.insertTable`.
const MAX_CELL_CHARS: usize = 1000;

/// The `cells` of `calc.insertTable`: rows of strings (numbers are taken as their text), at most
/// [`MAX_TABLE_ROWS`] × [`MAX_TABLE_COLS`]. `None` when not given.
fn given_cells(v: &Value) -> Result<Option<Vec<Vec<String>>>, CmdError> {
    let Some(rows) = v.get("cells") else { return Ok(None) };
    let bad = || CmdError::Params("cells: rows of strings, [[\"L [m]\", \"q = 2*L\"], [\"3\", \"\"]]".into());
    let rows = rows.as_array().ok_or_else(bad)?;
    if rows.is_empty() || rows.len() as u64 > MAX_TABLE_ROWS {
        return Err(CmdError::Params(format!("cells: 1 to {MAX_TABLE_ROWS} rows")));
    }
    let mut out = Vec::with_capacity(rows.len());
    for row in rows {
        let row = row.as_array().ok_or_else(bad)?;
        if row.len() as u64 > MAX_TABLE_COLS {
            return Err(CmdError::Params(format!("cells: at most {MAX_TABLE_COLS} columns")));
        }
        let texts = row
            .iter()
            .map(|c| match c {
                Value::String(t) => Ok(t.chars().filter(|c| !c.is_control()).take(MAX_CELL_CHARS).collect()),
                Value::Number(n) => Ok(n.to_string()),
                Value::Null => Ok(String::new()),
                _ => Err(bad()),
            })
            .collect::<Result<Vec<String>, CmdError>>()?;
        out.push(texts);
    }
    Ok(Some(out))
}

pub(super) fn item_positions(blocks: &[Arc<Block>]) -> Vec<wordcraft_doc::Pos> {
    use wordcraft_doc::{Path, Pos, StoryRef};
    fn walk(b: &Block, path: &Path, depth: usize, out: &mut Vec<Pos>) {
        if depth > MAX_DEPTH || out.len() >= MAX_REGIONS {
            return;
        }
        match b {
            Block::Para(p) => {
                let offs = p.text.char_indices().filter(|(_, c)| *c == wordcraft_doc::para::OBJ).map(|(off, _)| off);
                for (off, o) in offs.zip(&p.objects) {
                    if out.len() >= MAX_REGIONS {
                        return;
                    }
                    let is_graphic = matches!(
                        o,
                        InlineObject::Graphic { graphic, .. }
                            if matches!(graphic.kind, wordcraft_doc::graphic::GraphicKind::Cad | wordcraft_doc::graphic::GraphicKind::Plot | wordcraft_doc::graphic::GraphicKind::Structure)
                    );
                    if is_graphic || matches!(o, InlineObject::Equation { .. }) {
                        out.push(Pos::new(StoryRef::Body, path.clone(), off));
                    }
                }
            }
            Block::Table(t) if depth == 0 && t.props.calc => {
                let top = path.0.first().copied().unwrap_or(0);
                out.push(Pos::new(StoryRef::Body, Path(vec![top, 0, 0, 0]), 0));
            }
            Block::Table(t) => {
                for (r, row) in t.rows.iter().enumerate() {
                    for (c, cell) in row.cells.iter().enumerate() {
                        for (k, cb) in cell.blocks.iter().enumerate() {
                            let mut next = path.0.clone();
                            next.extend([r as u32, c as u32, k as u32]);
                            walk(cb, &Path(next), depth + 1, out);
                        }
                    }
                }
            }
        }
    }
    let mut out = Vec::new();
    for (i, b) in blocks.iter().enumerate() {
        walk(b, &Path::top(i), 0, &mut out);
    }
    out
}
