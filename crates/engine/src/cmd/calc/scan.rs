//! Reading the document: the items the worksheet evaluates (calc equations, calculated tables,
//! drawings, plots) in reading order, and the cell and formula text they are read from.

use super::{MAX_DEPTH, MAX_REGIONS, MAX_TABLE_CELLS, calc_text, equation_full, values};
use crate::Session;
use std::sync::Arc;
use wordcraft_doc::math::to_linear;
use wordcraft_doc::{Block, InlineObject, Paragraph, Table};

/// What the worksheet reads, in reading order.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Item {
    /// An equation in top-level block `top`: its text if it is a calc region, `None` otherwise,
    /// the question it answers (`Math::answer`, 0 for none), and per-equation calc overrides.
    Equation {
        top: usize,
        text: Option<String>,
        answer: u32,
        full: String,
        opts: Option<String>,
        format: Option<super::exercise::result_format::Format>,
    },
    /// A calculated table (top-level block `top`): its cells' text, row by row, and how its
    /// cells are named when it is a data table.
    /// `index`: its first column is the ordinal column, written here and never read. `total`:
    /// its last row is the totals row (Table Design › Total Row); `no_total`: the columns it
    /// doesn't sum (`CellProps::calc_no_total` on their header cells).
    Table {
        top: usize,
        cells: Vec<Vec<String>>,
        names: Option<wordcraft_doc::props::CellNames>,
        math: bool,
        index: bool,
        total: bool,
        no_total: Vec<bool>,
    },
    /// A CAD drawing (docs/cad.md) in top-level block `top`: its source.
    Cad { top: usize, source: Arc<str> },
    /// A mathematical/experimental plot (`docs/plot.md`) in top-level block `top`: its source;
    /// with `structure`, a plane structure's (`docs/structures.md`), drawn as a plot is.
    Plot { top: usize, source: Arc<str>, structure: bool },
}

/// A cell's text as the calc engine reads it: its first paragraph.
pub(super) fn cell_text(blocks: &[Arc<Block>]) -> String {
    match blocks.first().map(|b| &**b) {
        // A cell shown as an equation: its linear text.
        Some(Block::Para(p)) if let Some(text) = cell_equation(p) => text,
        Some(Block::Para(p)) => p.plain_text().trim().to_string(),
        _ => String::new(),
    }
}

/// The linear text of a paragraph that is one equation and nothing else.
pub(super) fn cell_equation(p: &Paragraph) -> Option<String> {
    let obj = wordcraft_doc::para::OBJ.to_string();
    // A header formula written spreadsheet style keeps its `=` as text before the equation.
    let lead = match p.text.trim() {
        t if t == obj => "",
        t if t == format!("={obj}") => "= ",
        _ => return None,
    };
    match p.objects.as_slice() {
        [InlineObject::Equation { linear, math, .. }] if math.nodes.is_empty() => Some(format!("{lead}{}", linear.trim())),
        [InlineObject::Equation { math, .. }] => Some(format!("{lead}{}", bare_powers_of_ten(formula_linear(&math.nodes, !lead.is_empty()).trim()))),
        _ => None,
    }
}

/// `text` with its powers of ten as strix-calc writes its results and reads them back
/// (`3·10^-4`): the linear format of a built-up equation puts a negative exponent in brackets
/// (`3·10^(-4)`), which read back would be an expression after `=`, not the result to refresh.
pub(super) fn bare_powers_of_ten(text: &str) -> String {
    const MARK: &str = "10^(";
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(i) = rest.find(MARK) {
        let head = rest.get(..i + MARK.len()).unwrap_or_default();
        let tail = rest.get(i + MARK.len()..).unwrap_or_default();
        // The minus as strix-calc writes it; any other exponent is the user's and stays as written.
        let sign = usize::from(tail.starts_with('-'));
        let digits = tail.get(sign..).unwrap_or_default().bytes().take_while(u8::is_ascii_digit).count();
        let end = sign + digits;
        if sign > 0 && digits > 0 && tail.get(end..).is_some_and(|t| t.starts_with(')')) {
            out.push_str(head.strip_suffix('(').unwrap_or(head));
            out.push_str(tail.get(..end).unwrap_or_default());
            rest = tail.get(end + 1..).unwrap_or_default();
            // What the bracket parted from the exponent stays apart (`10^(-4)m`: `10^-4 m`).
            if rest.starts_with(|c: char| c.is_alphanumeric() || c == '.') {
                out.push(' ');
            }
        } else {
            out.push_str(head);
            rest = tail;
        }
    }
    out.push_str(rest);
    out
}

/// An equation's linear text, a header formula's closing unit (`= q·L/2 [kN]`) set apart by a
/// space: the linear format writes `L/2[kN]`, which reads back with the unit in the fraction.
fn formula_linear(nodes: &[wordcraft_doc::math::MNode], header: bool) -> String {
    use wordcraft_doc::math::MNode;
    match nodes.split_last() {
        Some((last @ MNode::Delim { beg: Some('['), .. }, rest)) if !rest.is_empty() && (header || to_linear(rest).contains('=')) => {
            format!("{} {}", to_linear(rest), to_linear(std::slice::from_ref(last)))
        }
        _ => to_linear(nodes),
    }
}

/// How many bytes of a header cell's text are the leading `=` of a formula written spreadsheet
/// style (`= q·L²/8 [kN·m]`), with the spaces around it: hidden text, shown only while the cell
/// is edited ([`revealed_header`]). 0 for any other header.
pub(super) fn formula_equals(text: &str) -> usize {
    let rest = text.trim_start();
    match rest.strip_prefix('=') {
        // A formula after it: a bare `=` is a label and shows.
        Some(after) if !after.starts_with('=') && !after.trim().is_empty() => text.len() - after.trim_start().len(),
        _ => 0,
    }
}

/// Hides the leading `=` of a header cell's formula written spreadsheet style and shows the rest
/// (text typed after the `=` takes its formatting, hidden too). A header without one is left as
/// it is (text hidden on purpose stays hidden), unless all of it is hidden: what was typed over
/// a hidden `=`. Returns whether it changed.
pub(super) fn hide_formula_equals(p: &mut Paragraph) -> bool {
    let cut = formula_equals(&p.text);
    let hidden = |props: &wordcraft_doc::props::CharProps| props.hidden == Some(true);
    if cut == 0 && (p.text.trim().is_empty() || !p.run_ranges().all(|(_, props)| hidden(props))) {
        return false;
    }
    let right = p.run_ranges().all(|(r, props)| {
        if r.end <= cut {
            hidden(props)
        } else if r.start >= cut {
            !hidden(props)
        } else {
            false
        }
    });
    if right {
        return false;
    }
    let len = p.text.len();
    let hide = p.format(0, cut, &|c| c.hidden = Some(true)).is_ok();
    let show = p
        .format(cut, len, &|c| {
            if c.hidden == Some(true) {
                c.hidden = None;
            }
        })
        .is_ok();
    hide || show
}

/// The header row of the calculated table at `top`, its formulas' `=` hidden
/// ([`hide_formula_equals`]). Returns how many cells changed.
pub(super) fn hide_header_equals(s: &mut Session, top: usize) -> usize {
    let Some(block) = s.doc.body.get_mut(top) else { return 0 };
    let Block::Table(t) = &**block else { return 0 };
    let Some(row) = t.rows.first() else { return 0 };
    // Only what changes is touched (a stable table stays as it is).
    let wrong: Vec<usize> = row
        .cells
        .iter()
        .enumerate()
        .filter(
            |(_, c)| matches!(c.blocks.first().map(|b| &**b), Some(Block::Para(p)) if p.objects.is_empty() && hide_formula_equals(&mut p.clone())),
        )
        .map(|(k, _)| k)
        .collect();
    if wrong.is_empty() {
        return 0;
    }
    let Block::Table(t) = Arc::make_mut(block) else { return 0 };
    for k in &wrong {
        if let Some(Block::Para(p)) = t.rows.first_mut().and_then(|r| r.cells.get_mut(*k)).and_then(|c| c.blocks.first_mut()).map(Arc::make_mut) {
            hide_formula_equals(p);
        }
    }
    wrong.len()
}

/// A table that stops calculating shows its header formulas' `=` again.
pub(super) fn show_header_equals(t: &mut Table) {
    let Some(row) = t.rows.first_mut() else { return };
    for cell in &mut row.cells {
        if let Some(Block::Para(p)) = cell.blocks.first_mut().map(Arc::make_mut)
            && formula_equals(&p.text) > 0
        {
            let len = p.text.len();
            let _ = p.format(0, len, &|c| {
                if c.hidden == Some(true) {
                    c.hidden = None;
                }
            });
        }
    }
}

/// The paragraph of the calculated table's header cell the caret is in, when it holds hidden
/// text (a formula's `=`, [`hide_formula_equals`]): by its revision, so the layout shows the `=`
/// while the formula is edited.
pub(crate) fn revealed_header(s: &Session) -> Option<u64> {
    let (tp, row, _) = s.sel.focus.path.cell()?;
    if row != 0 || !s.doc.table(s.sel.focus.story, &tp)?.props.calc {
        return None;
    }
    let p = s.doc.para_at(&s.sel.focus)?;
    p.run_ranges().any(|(_, props)| props.hidden == Some(true)).then_some(p.rev)
}

pub(super) fn table_cells(t: &Table) -> Vec<Vec<String>> {
    let mut budget = MAX_TABLE_CELLS;
    t.rows
        .iter()
        .map(|row| {
            let take = row.cells.len().min(budget);
            budget -= take;
            row.cells.iter().take(take).map(|c| cell_text(&c.blocks)).collect()
        })
        .collect()
}

/// Every paragraph of a block, tables included, exactly as deep as [`items`] reads: the
/// writers count regions as they meet them, so a region deeper than the reader goes would make
/// every later one take the next one's result.
pub(super) fn each_para(b: &mut Block, depth: usize, f: &mut dyn FnMut(&mut Paragraph)) {
    if depth > MAX_DEPTH {
        return;
    }
    match b {
        Block::Para(p) => f(p),
        Block::Table(t) => {
            for row in &mut t.rows {
                for cell in &mut row.cells {
                    for cb in &mut cell.blocks {
                        each_para(Arc::make_mut(cb), depth + 1, f);
                    }
                }
            }
        }
    }
}

/// Every equation and calculated table in reading order (body top to bottom, tables cell by
/// cell). A calculated table is read as a whole; only top-level ones are calculated.
pub(super) fn items(blocks: &[Arc<Block>]) -> Vec<Item> {
    fn walk(b: &Block, top: usize, depth: usize, out: &mut Vec<Item>) {
        if depth > MAX_DEPTH || out.len() >= MAX_REGIONS {
            return;
        }
        match b {
            Block::Para(p) => {
                for o in &p.objects {
                    if out.len() >= MAX_REGIONS {
                        return;
                    }
                    if let InlineObject::Graphic { graphic, .. } = o
                        && graphic.kind == wordcraft_doc::graphic::GraphicKind::Cad
                    {
                        out.push(Item::Cad { top, source: graphic.cad.clone().unwrap_or_else(|| Arc::from("")) });
                        continue;
                    }
                    if let InlineObject::Graphic { graphic, .. } = o
                        && graphic.kind == wordcraft_doc::graphic::GraphicKind::Plot
                    {
                        out.push(Item::Plot { top, source: graphic.plot.clone().unwrap_or_else(|| Arc::from("")), structure: false });
                        continue;
                    }
                    if let InlineObject::Graphic { graphic, .. } = o
                        && graphic.kind == wordcraft_doc::graphic::GraphicKind::Structure
                    {
                        out.push(Item::Plot { top, source: graphic.structure.clone().unwrap_or_else(|| Arc::from("")), structure: true });
                        continue;
                    }
                    if let InlineObject::Equation { linear, math, .. } = o {
                        out.push(Item::Equation {
                            top,
                            // A unit written inline (`kN∕m`, see `style_parts`) reads as typed.
                            // Data shown as values: the statement as typed, while Strix's writing stands.
                            text: math.calc.then(|| values::source(linear, math).unwrap_or_else(|| calc_text(linear, math))),
                            answer: math.answer,
                            full: equation_full(linear, math),
                            opts: math.calc_opts.clone(),
                            format: None,
                        });
                    }
                }
            }
            Block::Table(t) if depth == 0 && t.props.calc => out.push(Item::Table {
                top,
                cells: table_cells(t),
                names: t.props.calc_names,
                math: t.props.calc_math,
                index: t.props.calc_index,
                total: t.props.look.total_row,
                no_total: t.rows.first().map(|row| row.cells.iter().map(|c| c.props.calc_no_total).collect()).unwrap_or_default(),
            }),
            Block::Table(t) => {
                for row in &t.rows {
                    for cell in &row.cells {
                        for cb in &cell.blocks {
                            walk(cb, top, depth + 1, out);
                        }
                    }
                }
            }
        }
    }
    let mut out = Vec::new();
    for (i, b) in blocks.iter().enumerate() {
        walk(b, i, 0, &mut out);
    }
    out
}

/// The equations only (`Item::Equation`), as (top-level block, text) pairs.
#[cfg(test)]
pub(super) fn regions(blocks: &[Arc<Block>]) -> Vec<(usize, Option<String>)> {
    items(blocks)
        .into_iter()
        .filter_map(|i| match i {
            Item::Equation { top, text, .. } => Some((top, text)),
            Item::Table { .. } | Item::Cad { .. } | Item::Plot { .. } => None,
        })
        .collect()
}
