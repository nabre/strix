//! The result lines of calculation questions (`strix:exercise.resultLine`): the result's name,
//! a blank or the result, and its unit, filled in from the results of the calculations.

use std::sync::Arc;

use wordcraft_doc::graph_paper::PT_PER_MM;
use wordcraft_doc::para::OBJ;
use wordcraft_doc::{Block, InlineObject, Paragraph, para_block};

use super::{ANSWER_COLOUR, BLANK, LABEL_SEP, Mode, TAG_LINE, items, line_para, set_content, span};
use crate::Session;
use crate::cmd::exercise::Layout;

/// Mark the final calculation as the answer to question `n`.
pub(super) fn mark_result(s: &mut Session, (a, b): (usize, usize), n: u32) -> bool {
    let results = result_equations(s, (a, b));
    let mut changed = false;
    for i in a..=b {
        let Some(block) = s.doc.body.get_mut(i) else { continue };
        let Block::Para(p) = &**block else { continue };
        let want = |k: usize| if results == Some((i, k)) { n } else { 0 };
        let wrong = p.objects.iter().enumerate().any(|(k, o)| matches!(o, InlineObject::Equation { math, .. } if math.answer != want(k)));
        if !wrong {
            continue;
        }
        let Block::Para(p) = Arc::make_mut(block) else { continue };
        for (k, o) in p.objects.iter_mut().enumerate() {
            if let InlineObject::Equation { math, .. } = o
                && math.answer != want(k)
            {
                math.answer = want(k);
                math.omml.clear();
            }
        }
        p.touch();
        changed = true;
    }
    changed
}

/// The last calculation in the working, falling back to an ordinary equation.
fn result_equations(s: &Session, (a, b): (usize, usize)) -> Option<(usize, usize)> {
    let mut last = None;
    let mut calc = None;
    for i in a..=b {
        let Some(p) = s.doc.body.get(i).and_then(|b| b.as_para()) else { continue };
        if span(p, TAG_LINE).is_some() {
            continue;
        }
        for (k, o) in p.objects.iter().enumerate() {
            if let InlineObject::Equation { math, .. } = o {
                last = Some((i, k));
                if math.calc {
                    calc = last;
                }
            }
        }
    }
    calc.or(last)
}

/// What a calculation's result line says: the result's name, a blank and its unit while the
/// answers are hidden (`A = ______ cm²`), the result when they show (`A = 15 cm²`). `found` is
/// the result as the calculations show it (`A = 15 cm²`), `None` while there is none. Hidden,
/// the line never gives away the working: only a plain name before the first `=` is kept
/// (`b·h = 15 cm²` gives `______ cm²`), and the unit is what follows the number after the last.
pub(crate) fn line_text(found: Option<&str>, shown: bool, tolerance: Option<&str>, calc_opts: &strix_calc::Options) -> String {
    let Some(found) = found.map(str::trim).filter(|f| !f.is_empty()) else { return BLANK.to_string() };
    if shown {
        let mut out = found.to_string();
        if let Some(tol) = tolerance
            && let Some(suf) = crate::cmd::exercise::items_ext::tolerance_suffix(found, tol, calc_opts, result_unit)
        {
            out.push_str(&suf);
        }
        return out;
    }
    if found.starts_with('⚠') {
        return BLANK.to_string();
    }
    let (Some((name, _)), Some((_, value))) = (found.split_once(" = "), found.rsplit_once(" = ")) else { return BLANK.to_string() };
    let name = name.trim();
    let plain = name.chars().next().is_some_and(char::is_alphabetic) && name.chars().all(|c| c.is_alphanumeric() || c == '_' || c == '\'');
    let unit = result_unit(value);
    match (plain, unit) {
        (true, Some(u)) => format!("{name} = {BLANK} {u}"),
        (true, None) => format!("{name} = {BLANK}"),
        (false, Some(u)) => format!("{BLANK} {u}"),
        (false, None) => BLANK.to_string(),
    }
}

/// The unit of a value as shown (`15 cm²` → `cm²`, `1 500 kN·m` → `kN·m`, `1,5·10³ m` → `m`,
/// `2.5` → none): what follows the number, its digit groups, sign and power of ten.
fn result_unit(value: &str) -> Option<&str> {
    let numeric = |c: char| {
        c.is_ascii_digit()
            || c.is_whitespace()
            || matches!(c, '±' | '^' | '.' | ',' | '+' | '-' | '−' | '\u{2009}' | '\u{202F}' | '\u{00A0}' | '\'' | '·' | '×' | 'E' | 'e')
            || "⁰¹²³⁴⁵⁶⁷⁸⁹⁺⁻".contains(c)
    };
    // `e`/`E` only inside a number (`1.5e3`), never a unit's first letter.
    let mut cut = 0;
    let chars: Vec<(usize, char)> = value.char_indices().collect();
    for (k, &(i, c)) in chars.iter().enumerate() {
        let exp = matches!(c, 'e' | 'E' | '·' | '×');
        let next_numeric = chars.get(k + 1).is_some_and(|&(_, n)| n.is_ascii_digit() || matches!(n, '+' | '-' | '−'));
        if !numeric(c) || (exp && !next_numeric) {
            break;
        }
        cut = i + c.len_utf8();
    }
    let unit = value.get(cut..)?.trim();
    (cut > 0 && !unit.is_empty()).then_some(unit)
}

/// Every calculation's result lines filled in from the results (`answers`: by exercise and
/// question, as the calculations show them), one line per result; whether anything changed.
pub(crate) fn result_lines(s: &mut Session, layout: &Layout, answers: &std::collections::HashMap<(usize, u32), Vec<String>>) -> bool {
    let base_opts = crate::cmd::calc::options_now(s);
    let mut changed = false;
    // From the end, so lines added or removed leave the blocks before them where they were.
    for (e, ex) in layout.exercises.iter().enumerate().rev() {
        let mut ex_opts = base_opts;
        ex.data.calc.apply_to(&mut ex_opts);
        let label = format!("{}{}", crate::cmd::exercise::exercise_words(s, layout, e).answer, LABEL_SEP.trim_end());
        let its = items(s, layout, e);
        for (k, it) in its.iter().enumerate().rev() {
            if it.settings.mode != Mode::Calc {
                continue;
            }
            let Some((a, b)) = it.answer else { continue };
            let n = u32::try_from(k + 1).unwrap_or(u32::MAX);
            let found: Vec<&str> = answers.get(&(e, n)).map(|v| v.iter().take(MAX_RESULTS).map(String::as_str).collect()).unwrap_or_default();
            let Some(first) = (a..=b).find(|&i| is_line(s, i)) else { continue };
            let have = (first..=b).take_while(|&i| is_line(s, i)).count();
            let want = found.len().max(1);
            // As many lines as results: added before the first, removed from the first (the last
            // closes the answer control).
            if have < want {
                for _ in have..want {
                    s.doc.body.insert(first, para_block(line_para(0)));
                }
                changed = true;
            } else if have > want {
                s.doc.body.drain(first..first + (have - want));
                changed = true;
            }
            let width = text_width_at(s, first);
            for j in 0..want {
                let (name, number, unit) = line_fields(found.get(j).copied(), ex.show.solution, it.settings.tolerance.as_deref(), &ex_opts);
                let line = Line { label: if j == 0 { &label } else { "" }, name: &name, number: &number, unit: &unit };
                let Some(block) = s.doc.body.get_mut(first + j) else { continue };
                changed |= write_line(block, &line, ex.show.solution, j == 0, width);
            }
        }
    }
    if changed {
        s.touch();
        s.clamp_selection();
    }
    changed
}

/// The results a calculation question has lines for, at most.
const MAX_RESULTS: usize = 12;
/// A result line's pitch: room for a handwritten value 8 mm tall (docs/question-modes.md).
pub(super) const LINE_PITCH_PT: f32 = 10.0 * PT_PER_MM;
/// The columns of the result lines, from the right margin: the unit, the blank the student
/// writes on, the name before it (`s =`), the label before that.
const UNIT_COL_PT: f32 = 22.0 * PT_PER_MM;
const BLANK_COL_PT: f32 = 45.0 * PT_PER_MM;
const NAME_COL_PT: f32 = 18.0 * PT_PER_MM;

/// Whether top-level block `i` is a result line.
fn is_line(s: &Session, i: usize) -> bool {
    s.doc.body.get(i).and_then(|b| b.as_para()).is_some_and(|p| span(p, TAG_LINE).is_some())
}

/// The text width of the section block `i` is in.
pub(crate) fn text_width_at(s: &Session, i: usize) -> f32 {
    s.doc.sections().into_iter().find(|(end, _)| *end >= i).map_or_else(|| s.doc.last_section.text_width(), |(_, sp)| sp.text_width())
}

/// One result line's fields: the label (first line only), the name with its `=`, the value
/// (empty for the blank), the unit (and a tolerance after it).
struct Line<'a> {
    label: &'a str,
    name: &'a str,
    number: &'a str,
    unit: &'a str,
}

impl Line<'_> {
    /// The control's content: tab, label, tab, `s =`, tab, value, tab, unit. The tabs put each
    /// field in its column, so the lines of one question line up at their `=`.
    fn content(&self) -> String {
        format!("\t{}\t{}\t{}\t{}", self.label, self.name, self.number, self.unit)
    }

    /// Where the value is in [`Self::content`].
    fn number_range(&self) -> (usize, usize) {
        let at = 3 + self.label.len() + self.name.len();
        (at, at + self.number.len())
    }
}

/// The tab stops of a result line in a text column `width` wide, right-aligned on its margin:
/// the label right-aligned before the names, the names right-aligned at the `=`, the value a
/// little after it, the unit in the last column; the line to write on an underscore leader up to
/// the unit (in the corrected copy the value is written on it, underlined).
fn line_tabs(width: f32) -> Vec<wordcraft_doc::props::TabStop> {
    use wordcraft_doc::props::{TabAlign, TabLeader, TabStop};
    let unit = (width - UNIT_COL_PT).max(4.0 * PT_PER_MM);
    let value = (unit - BLANK_COL_PT).max(3.0 * PT_PER_MM);
    let eq = (value - 1.5 * PT_PER_MM).max(2.0 * PT_PER_MM);
    let label = (eq - NAME_COL_PT).max(PT_PER_MM);
    vec![
        TabStop { pos: label, align: TabAlign::Right, leader: TabLeader::None },
        TabStop { pos: eq, align: TabAlign::Right, leader: TabLeader::None },
        TabStop { pos: value, align: TabAlign::Left, leader: TabLeader::None },
        TabStop { pos: unit, align: TabAlign::Left, leader: TabLeader::Underscore },
    ]
}

/// Writes `line` into result line `block` (its text, the value's colour, its tabs and pitch);
/// whether it changed.
fn write_line(block: &mut Arc<Block>, line: &Line, shown: bool, first: bool, width: f32) -> bool {
    use wordcraft_doc::props::LineSpacing;
    let Block::Para(p) = &**block else { return false };
    let Some(sp) = span(p, TAG_LINE) else { return false };
    let content = line.content();
    let (x, y) = line.number_range();
    let from = sp.0 + OBJ.len_utf8();
    let colour = (shown && x < y).then_some(ANSWER_COLOUR);
    let tabs = line_tabs(width);
    let before = if first { None } else { Some(0.0) };
    let spacing = Some(LineSpacing::Exactly(LINE_PITCH_PT));
    let same_props = p.props.tabs.as_deref() == Some(tabs.as_slice())
        && p.props.line_spacing == spacing
        && p.props.space_before == before
        && p.props.align.is_none();
    if same_props && p.text.get(from..sp.1) == Some(content.as_str()) && line_coloured(p, (from, sp.1), (from + x, from + y), colour) {
        return false;
    }
    let Block::Para(p) = Arc::make_mut(block) else { return false };
    set_content(p, sp, &content);
    let end = from + content.len();
    let _ = p.format(from, end, &|c| {
        c.color = None;
        c.underline = None;
    });
    if x < y {
        // Written on the line: underlined, so the line runs on under it to the unit.
        let _ = p.format(from + x, from + y, &|c| {
            c.color = colour;
            c.underline = Some(wordcraft_doc::props::Underline::Single);
        });
    }
    p.props.tabs = Some(tabs);
    p.props.line_spacing = spacing;
    p.props.space_before = before;
    p.props.align = None;
    p.touch();
    true
}

/// Whether a result line's content (`line`) is plain but for its value (`value`), in `colour`
/// and underlined when it has one.
fn line_coloured(p: &Paragraph, line: (usize, usize), value: (usize, usize), colour: Option<wordcraft_doc::props::TextColor>) -> bool {
    p.run_ranges().all(|(r, props)| {
        if r.end <= line.0 || r.start >= line.1 {
            return true;
        }
        let in_value = r.start < value.1 && r.end > value.0;
        let outside = r.start < value.0 || r.end > value.1;
        let underline = colour.map(|_| wordcraft_doc::props::Underline::Single);
        (!in_value || (props.color == colour && props.underline == underline)) && (!outside || (props.color.is_none() && props.underline.is_none()))
    })
}

/// A result line's fields from the result as the calculations show it (`s = 20 m`, `None`
/// while there is none): its name with `=`, its value (empty while the answers are hidden: the
/// blank) and its unit. Hidden, the line never gives away the working: only a plain name before
/// the first `=` is kept, and the unit is what follows the number after the last.
fn line_fields(found: Option<&str>, shown: bool, tolerance: Option<&str>, calc_opts: &strix_calc::Options) -> (String, String, String) {
    let Some(found) = found.map(str::trim).filter(|f| !f.is_empty()) else { return Default::default() };
    if found.starts_with('⚠') {
        return if shown { (String::new(), found.to_string(), String::new()) } else { Default::default() };
    }
    let Some((value_name, value)) = found.rsplit_once(" = ") else {
        return if shown { (String::new(), found.to_string(), String::new()) } else { Default::default() };
    };
    let name = found.split_once(" = ").map_or(value_name, |(n, _)| n).trim();
    let plain = name.chars().next().is_some_and(char::is_alphabetic) && name.chars().all(|c| c.is_alphanumeric() || c == '_' || c == '\'');
    let unit = result_unit(value).unwrap_or_default();
    if !shown {
        return (if plain { format!("{name} =") } else { String::new() }, String::new(), unit.to_string());
    }
    let number = value.trim().strip_suffix(unit).unwrap_or(value).trim().to_string();
    let mut unit = unit.to_string();
    if let Some(tol) = tolerance
        && let Some(suf) = crate::cmd::exercise::items_ext::tolerance_suffix(found, tol, calc_opts, result_unit)
    {
        unit.push_str(&suf);
    }
    (format!("{} =", value_name.trim()), number, unit)
}

/// A result line's text as commands report it (`A = 15 cm²`, `A = ______ cm²` with the blank),
/// without its label and tabs; a line made before they had them is read as it is.
fn line_value(content: &str) -> String {
    let fields: Vec<&str> = content.split('\t').collect();
    if let [_, _, name, number, unit, ..] = fields.as_slice() {
        let number = if number.trim().is_empty() { BLANK } else { number.trim() };
        return [name.trim(), number, unit.trim()].iter().filter(|f| !f.is_empty()).copied().collect::<Vec<_>>().join(" ");
    }
    content.split_once(LABEL_SEP).map_or(content, |(_, v)| v).to_string()
}

/// The result lines of answer `(a, b)`, as [`line_value`] reads them.
pub(crate) fn line_values(s: &Session, (a, b): (usize, usize)) -> Vec<String> {
    (a..=b)
        .filter_map(|i| {
            let p = s.doc.body.get(i)?.as_para()?;
            let (x, y) = span(p, TAG_LINE)?;
            p.text.get(x + OBJ.len_utf8()..y).map(line_value)
        })
        .collect()
}
