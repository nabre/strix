//! What the read-only tables kept in a block content control share (the results table of an
//! exercise, [`super::results_table`], and the summary by variant, [`super::variant_summary`]):
//! finding them, telling whether they are laid out as Strix makes them (heading, table, closing
//! paragraph), the rows they show and what a rebuild would change.

use wordcraft_doc::para::OBJ;
use wordcraft_doc::table::Table;
use wordcraft_doc::{Block, Paragraph, StoryRef};

use super::results_table::MAX_ROWS;
use crate::Session;

/// The narrowest a table gets, in points.
pub(super) const MIN_WIDTH: f32 = 72.0;
/// The widest a table gets, in points.
pub(super) const MAX_WIDTH: f32 = 2000.0;
/// A table's width when the text's width can't be told.
const DEFAULT_WIDTH: f32 = 450.0;

/// The width a table `width` points wide gets: between [`MIN_WIDTH`] and [`MAX_WIDTH`].
pub(super) fn table_width(width: f32) -> f32 {
    if width.is_finite() { width.clamp(MIN_WIDTH, MAX_WIDTH) } else { DEFAULT_WIDTH }
}

/// The top-level controls of the body tagged `tag`: their first and last top-level block (the
/// heading paragraph and the closing paragraph), in order.
pub(super) fn tagged(s: &Session, tag: &str) -> Vec<(usize, usize)> {
    tagged_at(s, tag).into_iter().map(|(from, _, to, _)| (from, to)).collect()
}

/// The top-level controls of the body tagged `tag`, in order: the block and offset of each one's
/// start marker, then of its end marker.
pub(super) fn tagged_at(s: &Session, tag: &str) -> Vec<(usize, usize, usize, usize)> {
    s.doc
        .control_ranges(StoryRef::Body)
        .into_iter()
        .filter(|r| r.control.tag == tag && r.start.path.0.len() == 1 && r.end.path.0.len() == 1)
        .filter_map(|r| Some((*r.start.path.0.first()? as usize, r.start.off, *r.end.path.0.first()? as usize, r.end.off)))
        .collect()
}

/// Whether `(from, to)` is laid out as Strix makes it: heading, table, closing paragraph.
pub(super) fn well_formed(s: &Session, (from, to): (usize, usize)) -> bool {
    to == from + 2
        && matches!(s.doc.body.get(from).map(|b| &**b), Some(Block::Para(_)))
        && matches!(s.doc.body.get(from + 1).map(|b| &**b), Some(Block::Table(_)))
        && matches!(s.doc.body.get(to).map(|b| &**b), Some(Block::Para(_)))
}

/// The heading paragraph's own text (after the control's start marker).
pub(super) fn heading_text(p: &Paragraph) -> String {
    p.text.chars().filter(|&c| c != OBJ).collect::<String>().trim().to_string()
}

/// The rows a table shows and how many it leaves out: all of them up to [`MAX_ROWS`], else one
/// row fewer, the last row counting the rest.
pub(super) fn shown<T>(rows: &[T]) -> (&[T], usize) {
    if rows.len() <= MAX_ROWS {
        return (rows, 0);
    }
    let keep = MAX_ROWS - 1;
    (rows.get(..keep).unwrap_or(rows), rows.len() - keep)
}

/// What a rebuild would change in a table: each cell's text (equations by their linear text).
pub(super) fn shape(t: &Table) -> (Vec<Vec<String>>, usize) {
    let rows = t
        .rows
        .iter()
        .map(|r| {
            r.cells.iter().map(|c| c.blocks.iter().filter_map(|b| b.as_para()).map(Paragraph::plain_text).collect::<Vec<_>>().join(" ")).collect()
        })
        .collect();
    (rows, t.grid.len())
}
