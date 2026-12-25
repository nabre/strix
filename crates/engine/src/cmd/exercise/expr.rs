//! Inline parametric expressions (`strix:expr`, `{{expr}}`): evaluated inside the enclosing
//! exercise's sandbox (or the main worksheet outside exercises) with units styled in `Unit`.

use std::sync::Arc;

use serde_json::{Value, json};
use wordcraft_doc::control::{ContentControl, ControlKind, ControlLock};
use wordcraft_doc::para::OBJ;
use wordcraft_doc::props::CharProps;
use wordcraft_doc::{Block, InlineObject, Paragraph, StoryRef};

use super::ctl_el;
use crate::{CmdError, CmdResult, Session, p};

pub const TAG_EXPR: &str = "strix:expr";
const EL: &str = "strix:expr";
/// How a value is shown (`both`: `R = 1.5 m`, `number`: `1.5`); absent, the value with its unit.
const EL_SHOW: &str = "strix:exprShow";
/// The ways an inline value can be shown: the value with its unit (`1.5 m`), the expression and
/// the value (`R = 1.5 m`), the number alone (`1.5`).
pub const SHOW_MODES: [&str; 3] = ["value", "both", "number"];
const MAX_EXPR_CHARS: usize = 200;
const MAX_EXPRS_PER_PARA: usize = 64;

fn clean_expr(raw: &str) -> String {
    raw.chars().filter(|&c| !c.is_control() && c != OBJ).map(plain_letter).take(MAX_EXPR_CHARS).collect::<String>().trim().to_string()
}

/// A mathematical letter (`𝑚`, `𝐹`, `ℎ`, as an equation's italic is sometimes copied) as the
/// plain letter the data and the equations name (`m`, `F`, `h`).
fn plain_letter(c: char) -> char {
    let code = u32::from(c);
    if c == '\u{210E}' {
        return 'h';
    }
    // Mathematical Alphanumeric Symbols: 13 styles of A–Z then a–z.
    if (0x1D400..0x1D400 + 13 * 52).contains(&code) {
        let k = (code - 0x1D400) % 52;
        let base = if k < 26 { u32::from(b'A') + k } else { u32::from(b'a') + k - 26 };
        return char::from_u32(base).unwrap_or(c);
    }
    c
}

/// Reads the formula stored on a `strix:expr` content control.
pub(crate) fn read_formula(ctl: &ContentControl) -> Option<String> {
    let f = clean_expr(&ctl_el::read(ctl, EL)?);
    (!f.is_empty()).then_some(f)
}

/// Writes `formula` onto a `strix:expr` content control.
pub(crate) fn write_formula(ctl: &mut ContentControl, formula: &str) {
    let clean = clean_expr(formula);
    if clean.is_empty() {
        ctl_el::remove(ctl, EL);
    } else {
        ctl_el::write(ctl, EL, &clean);
    }
}

/// How the value of a `strix:expr` control is shown: one of [`SHOW_MODES`].
pub(crate) fn read_show(ctl: &ContentControl) -> &'static str {
    let raw = ctl_el::read(ctl, EL_SHOW).unwrap_or_default();
    SHOW_MODES.into_iter().find(|m| *m == raw.trim()).unwrap_or("value")
}

/// Sets how the value of a `strix:expr` control is shown (`value`, the default, is not stored).
fn write_show(ctl: &mut ContentControl, show: &str) {
    match SHOW_MODES.into_iter().find(|m| *m == show && *m != "value") {
        Some(m) => ctl_el::write(ctl, EL_SHOW, m),
        None => ctl_el::remove(ctl, EL_SHOW),
    }
}

/// The expression a formula shows, without its target unit (`R -> cm` → `R`): a datum's symbol
/// when the formula recalls one.
pub(crate) fn shown_expr(formula: &str) -> &str {
    split_target_unit(formula).0
}

/// A new inline expression control (`strix:expr`) for `formula`: content-locked, its formula
/// stored on it, its value written in by the next recalculation.
pub(crate) fn make_control(formula: &str) -> ContentControl {
    let mut ctl = ContentControl::new(ControlKind::RichText);
    ctl.tag = TAG_EXPR.into();
    ctl.title = clean_expr(formula);
    ctl.block = false;
    // Its text is the value, never typed into; the value itself can be deleted.
    ctl.lock = ControlLock::ContentLocked;
    write_formula(&mut ctl, formula);
    ctl
}

/// Evaluates `formula` (optionally ending in `-> unit` or `→ unit`) against `ws` without mutating it.
pub(crate) fn eval_in_sheet(ws: &strix_calc::Worksheet, formula: &str) -> Result<String, String> {
    let (expr_part, unit_part) = split_target_unit(formula);
    match unit_part {
        Some(u) => {
            let val = ws.eval_expr(expr_part).map_err(|e| e.to_string())?;
            strix_calc::format_value_in(&val, u, ws.options()).map(|(_, full)| full).map_err(|e| e.to_string())
        }
        // In the unit the worksheet shows it in (`20 °C` as given, a share asked for in %).
        None => ws.show_expr(expr_part).map_err(|e| e.to_string()),
    }
}

fn split_target_unit(formula: &str) -> (&str, Option<&str>) {
    if let Some((lhs, rhs)) = formula.rsplit_once("->").or_else(|| formula.rsplit_once('→')) {
        let u = rhs.trim();
        if !lhs.trim().is_empty() && !u.is_empty() {
            return (lhs.trim(), Some(u));
        }
    }
    (formula.trim(), None)
}

/// Splits a formatted value (`"25 m/s"`, `"-1,5·10³ N"`) into `(number_part, unit_with_leading_space)`.
fn split_number_and_unit(shown: &str) -> (&str, &str) {
    if shown.starts_with('⚠') || shown.starts_with('[') {
        return (shown, "");
    }
    let numeric = |c: char| {
        c.is_ascii_digit()
            || c.is_whitespace()
            || matches!(c, '_' | '±' | '.' | ',' | '+' | '-' | '−' | '\u{2009}' | '\u{202F}' | '\u{00A0}' | '\'' | '·' | '×' | 'E' | 'e')
            || "⁰¹²³⁴⁵⁶⁷⁸⁹⁺⁻".contains(c)
    };
    let chars: Vec<(usize, char)> = shown.char_indices().collect();
    let mut cut = 0usize;
    for (k, &(i, c)) in chars.iter().enumerate() {
        let exp = matches!(c, 'e' | 'E' | '·' | '×');
        let next_num = chars.get(k + 1).is_some_and(|&(_, n)| n.is_ascii_digit() || matches!(n, '+' | '-' | '−'));
        if !numeric(c) || (exp && !next_num) {
            break;
        }
        cut = i + c.len_utf8();
    }
    if cut == 0 || cut >= shown.len() {
        return (shown, "");
    }
    let rest = shown.get(cut..).unwrap_or("");
    if rest.trim().is_empty() {
        return (shown, "");
    }
    (shown.get(..cut).unwrap_or(shown), shown.get(cut..).unwrap_or(""))
}

/// Converts any plain-text `{{formula}}` templates outside existing `strix:expr` controls in `p`
/// into inline `strix:expr` content controls. Returns whether `p` changed.
pub(crate) fn convert_templates_in_para(p: &mut Paragraph) -> bool {
    convert_templates_keeping(p, None)
}

/// [`convert_templates_in_para`], keeping the caret at offset `caret` where it was in the text:
/// after a converted template it moves with the text, inside one it goes after the value.
fn convert_templates_keeping(p: &mut Paragraph, mut caret: Option<&mut usize>) -> bool {
    let mut changed = false;
    for _ in 0..MAX_EXPRS_PER_PARA {
        let Some((from, to, formula)) = find_next_template(p) else { break };
        let props = p.props_of_char(from).clone();
        if p.delete(from, to).is_err() {
            break;
        }
        let ctl = make_control(&formula);
        if p.insert_object(from, InlineObject::ControlStart { control: Box::new(ctl) }, &props).is_err() {
            break;
        }
        let inner = from + OBJ.len_utf8();
        let _ = p.insert_text(inner, &formula, &props);
        let _ = p.insert_object(inner + formula.len(), InlineObject::ControlEnd, &props);
        p.touch();
        let written = 2 * OBJ.len_utf8() + formula.len();
        if let Some(c) = caret.as_deref_mut() {
            if *c >= to {
                *c = (*c - (to - from)).saturating_add(written);
            } else if *c > from {
                *c = from + written;
            }
        }
        changed = true;
    }
    changed
}

fn find_next_template(p: &Paragraph) -> Option<(usize, usize, String)> {
    // Byte ranges inside existing `strix:expr` controls are skipped.
    let excluded = expr_spans(p);
    let mut search_from = 0usize;
    while let Some(rel_open) = p.text.get(search_from..)?.find("{{") {
        let open = search_from + rel_open;
        let after_open = open + 2;
        if excluded.iter().any(|&(a, b)| (a..=b).contains(&open)) {
            search_from = after_open;
            continue;
        }
        let rel_close = p.text.get(after_open..)?.find("}}")?;
        let close = after_open + rel_close;
        let raw = p.text.get(after_open..close).unwrap_or_default();
        if raw.contains(OBJ) || raw.contains("{{") || raw.chars().count() > MAX_EXPR_CHARS {
            search_from = after_open;
            continue;
        }
        let formula = clean_expr(raw);
        if formula.is_empty() {
            search_from = close + 2;
            continue;
        }
        return Some((open, close + 2, formula));
    }
    None
}

/// Byte spans `(start_marker_byte, end_marker_byte)` of all `strix:expr` controls in `p`.
pub(crate) fn expr_spans(p: &Paragraph) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut active: Option<(usize, usize)> = None;
    for (at, o) in p.objects_with_offsets() {
        match o {
            InlineObject::ControlStart { control } => {
                if active.is_none() && matches!(control.tag.as_str(), TAG_EXPR | super::stem_items::TAG_BLANK) {
                    active = Some((at, 0));
                } else if let Some((_, d)) = &mut active {
                    *d += 1;
                }
            }
            InlineObject::ControlEnd => {
                if let Some((start, d)) = &mut active {
                    if *d == 0 {
                        out.push((*start, at));
                        active = None;
                    } else {
                        *d -= 1;
                    }
                }
            }
            _ => {}
        }
    }
    out
}

/// Converts `{{formula}}` templates across all body paragraphs (and table cells).
pub(crate) fn convert_all_templates(s: &mut Session) -> bool {
    let mut changed = false;
    // The caret's paragraph keeps the caret where it was in its text (both ends of a selection
    // there are taken as the caret).
    let caret_top = (s.sel.focus.story == StoryRef::Body && s.sel.focus.path.0.len() == 1).then(|| s.sel.focus.path.last());
    let mut caret = s.sel.focus.off;
    for (top, b) in s.doc.body.iter_mut().enumerate() {
        if Some(top) == caret_top
            && let Block::Para(p) = &**b
            && p.text.contains("{{")
            && p.text.contains("}}")
        {
            let Block::Para(p) = Arc::make_mut(b) else { continue };
            if convert_templates_keeping(p, Some(&mut caret)) {
                changed = true;
                s.sel = crate::Selection::caret(wordcraft_doc::Pos::new(StoryRef::Body, s.sel.focus.path.clone(), caret));
            }
            continue;
        }
        changed |= convert_block(b, 0);
    }
    if changed {
        s.touch();
        s.clamp_selection();
    }
    changed
}

fn convert_block(block: &mut Arc<Block>, depth: usize) -> bool {
    if depth > 16 {
        return false;
    }
    match &**block {
        Block::Para(p) if p.text.contains("{{") && p.text.contains("}}") => {
            let Block::Para(p) = Arc::make_mut(block) else { return false };
            convert_templates_in_para(p)
        }
        Block::Para(_) => false,
        Block::Table(t) => {
            let any = t.rows.iter().flat_map(|r| &r.cells).flat_map(|c| &c.blocks).any(|cb| has_template(cb, depth + 1));
            if !any {
                return false;
            }
            let Block::Table(t) = Arc::make_mut(block) else { return false };
            let mut ch = false;
            for r in &mut t.rows {
                for c in &mut r.cells {
                    for cb in &mut c.blocks {
                        ch |= convert_block(cb, depth + 1);
                    }
                }
            }
            ch
        }
    }
}

fn has_template(block: &Block, depth: usize) -> bool {
    if depth > 16 {
        return false;
    }
    match block {
        Block::Para(p) => p.text.contains("{{") && p.text.contains("}}"),
        Block::Table(t) => t.rows.iter().flat_map(|r| &r.cells).flat_map(|c| &c.blocks).any(|cb| has_template(cb, depth + 1)),
    }
}

/// Collects `(top_block, formula)` for every `strix:expr` control (or unexpanded `{{expr}}`) in `blocks`.
pub(crate) fn collect_exprs(blocks: &[Arc<Block>]) -> Vec<(usize, String)> {
    let mut out = Vec::new();
    for (top, b) in blocks.iter().enumerate() {
        walk_collect(b, top, 0, &mut out);
    }
    out
}

/// Collects the formulas of the expressions and templates in block `b` (in top-level block
/// `top`), tables included, at most 16 deep and 2000 formulas.
fn walk_collect(b: &Block, top: usize, depth: usize, out: &mut Vec<(usize, String)>) {
    if depth > 16 || out.len() >= 2_000 {
        return;
    }
    match b {
        Block::Para(p) => {
            for (a, _) in expr_spans(p) {
                if let Some(InlineObject::ControlStart { control }) = p.object_at(a)
                    && let Some(f) = read_formula(control)
                {
                    out.push((top, f));
                }
            }
            let mut clone = p.clone();
            while let Some((from, to, f)) = find_next_template(&clone) {
                out.push((top, f));
                if clone.delete(from, to).is_err() {
                    break;
                }
            }
        }
        Block::Table(t) => {
            for r in &t.rows {
                for c in &r.cells {
                    for cb in &c.blocks {
                        walk_collect(cb, top, depth + 1, out);
                    }
                }
            }
        }
    }
}

/// Evaluates all `strix:expr` controls in `s.doc.body` against the evaluated worksheets `(main, exercises)`,
/// updating their displayed text + `Unit` run style and returning `(updated_count, errors)`.
pub(crate) fn apply_sheets(
    s: &mut Session,
    zones: &[Option<usize>],
    main: &strix_calc::Worksheet,
    exercises: &std::collections::BTreeMap<usize, strix_calc::Worksheet>,
    at: &std::collections::BTreeMap<usize, strix_calc::Worksheet>,
) -> (usize, Vec<Value>) {
    let converted = convert_all_templates(s) | super::word_blank::convert_all(s, zones);
    let mut has_any = false;
    for b in &s.doc.body {
        if block_has_expr(b, 0) {
            has_any = true;
            break;
        }
    }
    if !has_any {
        return (usize::from(converted), Vec::new());
    }
    super::super::calc::unit_color(s);
    if s.doc.body.iter().any(|b| super::word_blank::block_has_word(b)) {
        super::word_blank::ensure_style(s);
    }
    let mut updates = usize::from(converted);
    let mut errors = Vec::new();
    let caret = caret_after_values(s);
    let layout = super::scan(s);
    for (top, b) in s.doc.body.iter_mut().enumerate() {
        let ws = zones.get(top).copied().flatten().and_then(|e| exercises.get(&e)).unwrap_or(main);
        let teacher = zones.get(top).copied().flatten().and_then(|e| layout.exercises.get(e)).is_none_or(|e| e.show.solution);
        let sheets = Sheets { here: at.get(&top), end: ws };
        apply_block(b, top, sheets, teacher, 0, &mut updates, &mut errors);
    }
    if updates > 0 {
        if let Some(mark) = caret {
            restore_caret(s, mark);
        }
        s.touch();
        s.clamp_selection();
    }
    (updates, errors)
}

/// Where the caret is among the values of its paragraph (a top-level one of the body): after
/// how many of them, and how far past the last of those. Values rewritten by a recalculation
/// change length; the caret stays at the same place in the text. A caret inside a value is
/// taken as after it.
#[derive(Clone, Copy)]
struct CaretMark {
    top: usize,
    after: usize,
    past: usize,
}

fn caret_after_values(s: &Session) -> Option<CaretMark> {
    let f = &s.sel.focus;
    if f.story != StoryRef::Body || f.path.0.len() != 1 || s.sel.anchor != s.sel.focus {
        return None;
    }
    let top = f.path.last();
    let p = s.doc.body.get(top)?.as_para()?;
    let spans = expr_spans(p);
    let after = spans.iter().filter(|&&(a, _)| a < f.off).count();
    let end = spans.get(after.checked_sub(1)?).map(|&(_, b)| b + OBJ.len_utf8())?;
    Some(CaretMark { top, after, past: f.off.saturating_sub(end) })
}

fn restore_caret(s: &mut Session, mark: CaretMark) {
    let Some(p) = s.doc.body.get(mark.top).and_then(|b| b.as_para()) else { return };
    let Some(&(_, b)) = expr_spans(p).get(mark.after.saturating_sub(1)) else { return };
    let off = (b + OBJ.len_utf8()).saturating_add(mark.past).min(p.text.len());
    s.sel = crate::Selection::caret(wordcraft_doc::Pos::new(StoryRef::Body, wordcraft_doc::Path::top(mark.top), off));
}

fn block_has_expr(b: &Block, depth: usize) -> bool {
    if depth > 16 {
        return false;
    }
    match b {
        Block::Para(p) => !expr_spans(p).is_empty(),
        Block::Table(t) => t.rows.iter().flat_map(|r| &r.cells).flat_map(|c| &c.blocks).any(|cb| block_has_expr(cb, depth + 1)),
    }
}

/// The worksheets an inline value is worked out in: as it stands at the value's block (`here`,
/// when kept) and at the end of the document (`end`), for a name defined only further on (an
/// option recalling the result the solution works out).
#[derive(Clone, Copy)]
struct Sheets<'a> {
    here: Option<&'a strix_calc::Worksheet>,
    end: &'a strix_calc::Worksheet,
}

impl Sheets<'_> {
    fn eval(self, formula: &str) -> Result<String, String> {
        // A name the document defines only further on is read there (else `A` before its
        // definition would be the ampere).
        let here = self.here.filter(|ws| names_in(shown_expr(formula)).all(|n| ws.scope().get(n).is_some() || self.end.scope().get(n).is_none()));
        match here.map(|ws| eval_in_sheet(ws, formula)) {
            Some(Ok(shown)) => Ok(shown),
            _ => eval_in_sheet(self.end, formula),
        }
    }
}

/// The names a formula reads, roughly (words of letters, digits, `_` and `^` starting with a
/// letter): enough to tell which parameters it needs.
fn names_in(formula: &str) -> impl Iterator<Item = &str> {
    formula.split(|c: char| !(c.is_alphanumeric() || c == '_' || c == '^')).filter(|w| w.chars().next().is_some_and(char::is_alphabetic))
}

/// Writes the values of the expressions in `block` (top-level block `top`) from the sheets `ws`,
/// tables included; counts the changes in `updates` and the evaluation errors in `errors`.
fn apply_block(block: &mut Arc<Block>, top: usize, ws: Sheets<'_>, teacher: bool, depth: usize, updates: &mut usize, errors: &mut Vec<Value>) {
    if depth > 16 {
        return;
    }
    if !block_has_expr(block, depth) {
        return;
    }
    match &**block {
        Block::Para(p) => {
            let planned = plan_para_updates(p, top, ws, teacher, errors);
            let relock = has_old_lock(p);
            if planned.is_empty() && !relock {
                return;
            }
            let Block::Para(p) = Arc::make_mut(block) else { return };
            if relock {
                unlock_values(p);
                *updates += 1;
            }
            for (idx, (prefix, shown)) in planned.into_iter().rev() {
                let spans = expr_spans(p);
                let word = spans.get(idx).is_some_and(
                    |&(a, _)| matches!(p.object_at(a), Some(InlineObject::ControlStart { control }) if super::word_blank::read(control).is_some()),
                );
                if let Some(&(a, b)) = spans.get(idx)
                    && if word { super::word_blank::write(p, (a, b), &shown, teacher) } else { write_shown_in_span(p, (a, b), &prefix, &shown) }
                {
                    *updates += 1;
                }
            }
        }
        Block::Table(_) => {
            let Block::Table(t) = Arc::make_mut(block) else { return };
            for r in &mut t.rows {
                for c in &mut r.cells {
                    for cb in &mut c.blocks {
                        apply_block(cb, top, ws, teacher, depth + 1, updates, errors);
                    }
                }
            }
        }
    }
}

/// Values inserted before they could be deleted (locked against deletion too).
fn has_old_lock(p: &Paragraph) -> bool {
    expr_spans(p)
        .into_iter()
        .any(|(a, _)| matches!(p.object_at(a), Some(InlineObject::ControlStart { control }) if control.lock == ControlLock::SdtContentLocked))
}

/// Lets the values of `p` be deleted (their text still can't be typed into).
fn unlock_values(p: &mut Paragraph) {
    for (a, _) in expr_spans(p) {
        if let Some(InlineObject::ControlStart { control }) = p.object_at_mut(a)
            && control.lock == ControlLock::SdtContentLocked
        {
            control.lock = ControlLock::ContentLocked;
        }
    }
    p.touch();
}

/// What a value control shows for the evaluated `value`: the text before the value (the
/// expression and ` = ` when shown both ways) and the value (without its unit for `number`).
fn shown_parts(control: &ContentControl, formula: &str, value: String) -> (String, String) {
    if value.starts_with('⚠') || control.tag != TAG_EXPR {
        return (String::new(), value);
    }
    match read_show(control) {
        "both" => (format!("{} = ", shown_expr(formula)), value),
        "number" => {
            let (num, unit) = split_number_and_unit(&value);
            if unit.is_empty() { (String::new(), value) } else { (String::new(), num.trim_end().to_string()) }
        }
        _ => (String::new(), value),
    }
}

/// The expressions of `p` whose shown text must change, by index: the prefix (`name = `) and
/// the value to show; evaluation errors go to `errors`.
fn plan_para_updates(p: &Paragraph, top: usize, ws: Sheets<'_>, teacher: bool, errors: &mut Vec<Value>) -> Vec<(usize, (String, String))> {
    let mut out = Vec::new();
    for (idx, (a, b)) in expr_spans(p).into_iter().enumerate() {
        let Some(InlineObject::ControlStart { control }) = p.object_at(a) else { continue };
        if let Some(word) = super::word_blank::read(control) {
            let want = super::word_blank::shown(&word, teacher);
            if super::word_blank::needs_write(p, (a, b), &want, teacher) {
                out.push((idx, (String::new(), want)));
            }
            continue;
        }
        let Some(formula) = read_formula(control) else { continue };
        let mut desired = match ws.eval(&formula) {
            Ok(val) => val,
            Err(err) => {
                errors.push(json!({"expr": formula, "top": top, "error": err}));
                format!("⚠ {formula}")
            }
        };
        if control.tag == super::stem_items::TAG_BLANK && !teacher {
            let unit = split_number_and_unit(&desired).1.trim();
            desired = if unit.is_empty() { "____________".into() } else { format!("____________ {unit}") };
        }
        let (prefix, desired) = shown_parts(control, &formula, desired);
        let current = p.text.get(a + OBJ.len_utf8()..b).unwrap_or_default();
        let (_, unit_part) = split_number_and_unit(&desired);
        let unit_styled = unit_part.is_empty() || {
            let unit_start = a + OBJ.len_utf8() + prefix.len() + desired.len() - unit_part.len();
            p.props_of_char(unit_start).style.as_deref() == Some(super::super::calc::UNIT_STYLE)
        };
        if current.strip_prefix(prefix.as_str()) != Some(desired.as_str()) || !unit_styled {
            out.push((idx, (prefix, desired)));
        }
    }
    out
}

/// Replaces the content of expression span `(a, b)` of `p` with `prefix` (its symbol in italics)
/// and `shown` (its unit in the Unit style); whether it did.
fn write_shown_in_span(p: &mut Paragraph, (a, b): (usize, usize), prefix: &str, shown: &str) -> bool {
    let mut from = a + OBJ.len_utf8();
    let mut base = p.props_of_char(a).clone();
    if base.style.as_deref() == Some(super::super::calc::UNIT_STYLE) {
        base.style = None;
    }
    if b > from && p.delete(from, b).is_err() {
        return false;
    }
    if !prefix.is_empty() {
        // A symbol (`R`, `F_k`) in italics, as the equations set it; ` = ` upright.
        let expr = prefix.strip_suffix(" = ").unwrap_or(prefix);
        let symbol = expr.chars().next().is_some_and(char::is_alphabetic) && expr.chars().all(|c| c.is_alphanumeric() || c == '_');
        let expr_props = CharProps { italic: if symbol { Some(true) } else { base.italic }, ..base.clone() };
        if p.insert_text(from, expr, &expr_props).is_err() {
            return false;
        }
        let rest = prefix.get(expr.len()..).unwrap_or_default();
        if !rest.is_empty() && p.insert_text(from + expr.len(), rest, &base).is_err() {
            return false;
        }
        from += prefix.len();
    }
    let (num_part, unit_part) = split_number_and_unit(shown);
    if !num_part.is_empty() && p.insert_text(from, num_part, &base).is_err() {
        return false;
    }
    if !unit_part.is_empty() {
        let unit_props = CharProps { style: Some(super::super::calc::UNIT_STYLE.into()), ..base.clone() };
        let at = from + num_part.len();
        if p.insert_text(at, unit_part, &unit_props).is_err() {
            return false;
        }
    }
    p.touch();
    true
}

/// Evaluates a multiple-choice option paragraph `p` against `ws`, stripping its check box and
/// teacher rationale so option collisions across variants can be detected cleanly.
pub(crate) fn render_choice_with_sheet(p: &Paragraph, ws: &strix_calc::Worksheet) -> String {
    let mut clone = p.clone();
    convert_templates_in_para(&mut clone);
    for (a, b) in expr_spans(&clone).into_iter().rev() {
        if let Some(InlineObject::ControlStart { control }) = clone.object_at(a)
            && let Some(formula) = read_formula(control)
            && let Ok(shown) = eval_in_sheet(ws, &formula)
        {
            let (prefix, shown) = shown_parts(control, &formula, shown);
            let _ = write_shown_in_span(&mut clone, (a, b), &prefix, &shown);
        }
    }
    super::items::choice_text(&clone)
}

/// Whether any block in `blocks` holds a `strix:expr` control or a `{{...}}` template.
pub(crate) fn has_any_expr_or_template(blocks: &[Arc<Block>]) -> bool {
    blocks.iter().any(|b| block_has_expr(b, 0) || has_template(b, 0) || super::word_blank::block_has_template(b))
}

/// Hash of all `strix:expr` formulas, displayed texts, and unexpanded `{{...}}` templates in `blocks`.
pub(crate) fn fingerprint(blocks: &[Arc<Block>]) -> u64 {
    use std::hash::Hasher;
    let mut h = std::collections::hash_map::DefaultHasher::new();
    for (top, b) in blocks.iter().enumerate() {
        hash_block(b, top, 0, &mut h);
    }
    h.finish()
}

fn hash_block(b: &Block, top: usize, depth: usize, h: &mut impl std::hash::Hasher) {
    use std::hash::Hash;
    if depth > 16 {
        return;
    }
    match b {
        Block::Para(p) => {
            for (a, end) in expr_spans(p) {
                if let Some(InlineObject::ControlStart { control }) = p.object_at(a) {
                    (top, a, read_formula(control), p.text.get(a + OBJ.len_utf8()..end)).hash(h);
                }
            }
            if p.text.contains("{{") && p.text.contains("}}") || p.text.contains("[[") && p.text.contains("]]") {
                (top, &p.text).hash(h);
            }
        }
        Block::Table(t) => {
            for r in &t.rows {
                for c in &r.cells {
                    for cb in &c.blocks {
                        hash_block(cb, top, depth + 1, h);
                    }
                }
            }
        }
    }
}

/// The value control (`strix:expr` or `strix:blank`) of `p` holding or touching byte `off`:
/// its start and end markers.
fn span_at(p: &Paragraph, off: usize) -> Option<(usize, usize)> {
    expr_spans(p).into_iter().find(|&(a, b)| (a..=b + OBJ.len_utf8()).contains(&off))
}

/// Before Backspace (`back`) or Delete: a caret just after (Backspace) or just before (Delete) an
/// inline value, or inside it, and a selection ending inside one, take the whole value, so the
/// key deletes it whole instead of being refused (its text is never typed into).
pub(crate) fn take_whole(s: &mut Session, back: bool) {
    let w = OBJ.len_utf8();
    let (x, y) = s.sel.ordered();
    let collapsed = s.sel.is_collapsed();
    let Some(px) = s.doc.para_at(&x) else { return };
    let mut nx = x.clone();
    let mut ny = y.clone();
    if collapsed {
        let hit = expr_spans(px).into_iter().find(|&(a, b)| if back { a < x.off && x.off <= b + w } else { a <= x.off && x.off <= b });
        let Some((a, b)) = hit else { return };
        nx.off = a;
        ny.off = b + w;
    } else {
        if let Some((a, _)) = expr_spans(px).into_iter().find(|&(a, b)| a < x.off && x.off <= b) {
            nx.off = a;
        }
        if let Some(py) = s.doc.para_at(&y)
            && let Some((_, b)) = expr_spans(py).into_iter().find(|&(a, b)| a < y.off && y.off <= b)
        {
            ny.off = b + w;
        }
        if nx == x && ny == y {
            return;
        }
    }
    // Values from before they could be deleted.
    for pos in [&nx, &ny] {
        if let Ok(p) = s.doc.para_mut(pos.story, &pos.path)
            && has_old_lock(p)
        {
            unlock_values(p);
        }
    }
    let forward = (&s.sel.anchor.path, s.sel.anchor.off) <= (&s.sel.focus.path, s.sel.focus.off);
    s.sel = if forward || collapsed { crate::Selection { anchor: nx, focus: ny } } else { crate::Selection { anchor: ny, focus: nx } };
}

/// `exercise.inlineValue`: the inline value at the caret — its expression and how it is shown —
/// changed with `expr` and `show` (`value`: `1.5 m`, `both`: `R = 1.5 m`, `number`: `1.5`), or
/// deleted with `remove`.
pub(crate) fn inline_value_command(s: &mut Session, v: &Value) -> CmdResult {
    let focus = s.sel.focus.clone();
    let no_value = || CmdError::Disabled("no inline value at the caret".into());
    if focus.story != StoryRef::Body {
        return Err(no_value());
    }
    let (a, b) = s.doc.para(focus.story, &focus.path).and_then(|p| span_at(p, focus.off)).ok_or_else(no_value)?;
    let expr = p::str(v, "expr").map(clean_expr);
    if expr.as_deref() == Some("") {
        return Err(CmdError::Params("expr: non-empty expression required".into()));
    }
    let show = p::str(v, "show");
    if let Some(m) = show
        && !SHOW_MODES.contains(&m)
    {
        return Err(CmdError::Params("show: value, both or number".into()));
    }
    let remove = p::bool(v, "remove") == Some(true);
    let mut changed = false;
    {
        let para = s.doc.para_mut(focus.story, &focus.path).map_err(|e| CmdError::Failed(e.to_string()))?;
        if remove {
            para.delete(a, b + OBJ.len_utf8()).map_err(|e| CmdError::Failed(e.to_string()))?;
            para.touch();
            s.sel = crate::Selection::caret(wordcraft_doc::Pos::new(focus.story, focus.path.clone(), a));
            changed = true;
        } else if let Some(InlineObject::ControlStart { control }) = para.object_at_mut(a) {
            if let Some(f) = expr.as_deref().filter(|f| read_formula(control).as_deref() != Some(*f)) {
                control.title = f.to_string();
                write_formula(control, f);
                changed = true;
            }
            if let Some(m) = show.filter(|m| *m != read_show(control)) {
                write_show(control, m);
                changed = true;
            }
            if changed {
                para.touch();
            }
        }
    }
    if changed {
        s.touch();
        let opts = super::super::calc::options_now(s);
        super::super::calc::recalculate(s, &opts);
        super::update(s);
        s.clamp_selection();
    }
    if remove {
        return Ok(json!({"removed": true}));
    }
    let para = s.doc.para(focus.story, &focus.path).ok_or_else(no_value)?;
    let (a, b) = expr_spans(para).into_iter().find(|&(x, _)| x == a).ok_or_else(no_value)?;
    describe(para, (a, b)).ok_or_else(no_value)
}

fn describe(para: &Paragraph, (a, b): (usize, usize)) -> Option<Value> {
    let Some(InlineObject::ControlStart { control }) = para.object_at(a) else { return None };
    let shown: String = para.text.get(a + OBJ.len_utf8()..b).unwrap_or_default().chars().filter(|&c| c != OBJ).collect();
    Some(json!({"expr": read_formula(control), "show": read_show(control), "shown": shown, "blank": control.tag != TAG_EXPR}))
}

/// The inline value at the caret, as `exercise.inlineValue` describes it (`expr`, `show`,
/// `shown`, `blank`), without changing anything: the context menu asks every frame.
pub fn inline_value_at(s: &Session) -> Option<Value> {
    let f = &s.sel.focus;
    if f.story != StoryRef::Body {
        return None;
    }
    let para = s.doc.para(f.story, &f.path)?;
    span_at(para, f.off).and_then(|span| describe(para, span))
}

/// `exercise.insertExpr`: inserts a live inline `strix:expr` control at the caret (or updates one
/// the caret is inside).
pub(crate) fn insert_command(s: &mut Session, v: &Value) -> CmdResult {
    let raw = p::req_str(v, "expr")?;
    let formula = clean_expr(raw);
    if formula.is_empty() {
        return Err(CmdError::Params("expr: non-empty expression required".into()));
    }
    if s.sel.focus.story != StoryRef::Body {
        return Err(CmdError::Disabled("inline expressions go in the document body".into()));
    }
    // Typed over a selection, the value replaces it, as typing does.
    let (a, b) = s.sel.ordered();
    if a != b {
        crate::cmd::delete_selection(s)?;
    }
    let focus = s.sel.focus.clone();
    // Which value of the paragraph is the new (or updated) one, to find it after recalculating.
    let index;
    {
        let para = s.doc.para_mut(focus.story, &focus.path).map_err(|e| CmdError::Failed(e.to_string()))?;
        // If caret is already inside a `strix:expr`, update its formula in place.
        let spans = expr_spans(para);
        if let Some(k) = spans.iter().position(|&(a, b)| a < focus.off && focus.off <= b) {
            index = k;
            if let Some(&(a, _)) = spans.get(k)
                && let Some(InlineObject::ControlStart { control }) = para.object_at_mut(a)
            {
                control.title = formula.clone();
                write_formula(control, &formula);
            }
            para.touch();
        } else {
            let at = focus.off.min(para.text.len());
            index = spans.iter().filter(|&&(a, _)| a < at).count();
            let props = if at > 0 { para.props_of_char(at.saturating_sub(1)).clone() } else { CharProps::default() };
            let ctl = make_control(&formula);
            para.insert_object(at, InlineObject::ControlStart { control: Box::new(ctl) }, &props).map_err(|e| CmdError::Failed(e.to_string()))?;
            let inner = at + OBJ.len_utf8();
            let _ = para.insert_text(inner, &formula, &props);
            let _ = para.insert_object(inner + formula.len(), InlineObject::ControlEnd, &props);
            para.touch();
        }
    }
    s.touch();
    let opts = super::super::calc::options_now(s);
    let report = super::super::calc::recalculate(s, &opts);
    super::update(s);
    // The caret after the value (its text changed with the recalculation), so what is typed or
    // inserted next goes after it, not into it.
    let shown = s.doc.para(focus.story, &focus.path).and_then(|para| {
        let &(a, b) = expr_spans(para).get(index)?;
        let text = para.text.get(a + OBJ.len_utf8()..b).unwrap_or_default().to_string();
        Some((b + OBJ.len_utf8(), text))
    });
    if let Some((after, _)) = &shown {
        s.sel = crate::Selection::caret(wordcraft_doc::Pos::new(focus.story, focus.path.clone(), *after));
    }
    s.clamp_selection();
    let text = shown.map(|(_, t)| t).unwrap_or_default();
    // The value or the error at once, without a recalculation after.
    let error = report["errors"]
        .as_array()
        .and_then(|errs| errs.iter().find(|e| e["expr"].as_str() == Some(formula.as_str())))
        .and_then(|e| e["error"].as_str())
        .map(str::to_string);
    Ok(json!({"expr": formula, "shown": text, "error": error}))
}
