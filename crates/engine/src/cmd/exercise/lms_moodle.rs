//! Moodle XML export of a document's questions (`exercise.exportMoodle`, docs/exercise.md, Moodle).
//!
//! Written from the format's public documentation on docs.moodle.org ("Moodle XML format"), never
//! from Moodle's code. One `<question type="category">` per exercise
//! (`$course$/Strix/<document title>/<exercise>`), then one Moodle question per variant (Fila A,
//! B…) and question, read from a student's copy of that variant (solutions hidden):
//!
//! - a multiple choice is a `multichoice` (a true/false a `truefalse`), its correct options with
//!   `fraction="100"` (shared among them when there are several);
//! - a calculation is a `numerical`: the expected value of the variant (else the result the
//!   calculations give), its tolerance made absolute in the answer's unit (Moodle's tolerance is
//!   absolute), and the unit;
//! - an open, worked or drawing question is an `essay`; a matching is a `matching`;
//! - texts to complete and orderings are left out for now and listed in the result with why.
//!
//! The question's text is simple HTML (paragraphs, bold, italic, superscripts and subscripts); the
//! equations are their linear text. The points become `<defaultgrade>`.

use serde_json::{Value, json};
use wordcraft_doc::para::OBJ;
use wordcraft_doc::props::VertAlign;
use wordcraft_doc::{Block, InlineObject, Paragraph};

use super::items::{self, Item, Mode};
use super::{Layout, TAG_TEXT, doc_words, numbering, scan};
use crate::{CmdError, CmdResult, Session, p};

/// Longest text of one question in the file, in characters (statement, data and question).
const MAX_HTML_CHARS: usize = 100_000;
/// Most questions written in one file (exercises × variants × questions are bounded already).
const MAX_EXPORTED: usize = 20_000;

/// A Moodle question, before it is written.
#[derive(Debug, Clone, PartialEq)]
enum Kind {
    MultiChoice { single: bool, shuffle: bool, answers: Vec<(String, f64, Option<String>)> },
    TrueFalse { truth: bool, feedback: [Option<String>; 2] },
    Numerical { answer: f64, tolerance: f64, unit: String },
    Essay { attachments: bool },
    Matching { pairs: Vec<(String, String)> },
}

#[derive(Debug, Clone, PartialEq)]
struct Question {
    name: String,
    html: String,
    grade: f64,
    kind: Kind,
}

/// The export of one exercise: its category and its questions.
struct Category {
    path: String,
    questions: Vec<Question>,
}

/// A question left out, and why.
struct Skipped {
    exercise: usize,
    question: String,
    variant: String,
    mode: &'static str,
    reason: String,
}

/// `exercise.exportMoodle`.
pub(crate) fn command(s: &mut Session, v: &Value) -> CmdResult {
    if scan(s).exercises.is_empty() {
        return Err(CmdError::Disabled("the document has no exercise".into()));
    }
    if v.get("path").is_some_and(|p| !p.is_string() && !p.is_null()) {
        return Err(CmdError::Params("`path` must be a string".into()));
    }
    let path = p::str(v, "path").map(str::trim).filter(|p| !p.is_empty());
    let return_bytes = p::bool(v, "returnBytes").unwrap_or(cfg!(target_arch = "wasm32") && path.is_none());
    if path.is_none() && !return_bytes {
        s.push_ui_request(json!({"open": "exportMoodle"}));
        return Ok(json!({"exported": false}));
    }
    let (categories, skipped) = collect(s);
    let xml = write_xml(&categories).map_err(CmdError::Failed)?;
    let count: usize = categories.iter().map(|c| c.questions.len()).sum();
    let mut out = json!({
        "exported": true,
        "categories": categories.iter().map(|c| c.path.clone()).collect::<Vec<_>>(),
        "questions": count,
        "skipped": skipped.iter().map(|k| json!({
            "exercise": k.exercise + 1,
            "question": k.question,
            "variant": k.variant,
            "type": k.mode,
            "reason": k.reason,
        })).collect::<Vec<_>>(),
    });
    // On the web the file goes through the browser: the bytes come back instead.
    if let Some(path) = path
        && !(cfg!(target_arch = "wasm32") && return_bytes)
    {
        crate::io::write_file(path, xml.as_bytes()).map_err(CmdError::Failed)?;
        out["path"] = json!(path);
    }
    if return_bytes {
        out["fileName"] = json!(path.unwrap_or("moodle.xml"));
        out["xml"] = json!(xml);
    }
    Ok(out)
}

/// The document's title for the categories: its Title property, else its file's name.
fn doc_title(s: &Session) -> String {
    let title = s.doc.core.title.trim();
    let name = if !title.is_empty() {
        title.to_string()
    } else if let Some(stem) = s.path.as_deref().and_then(std::path::Path::file_stem) {
        stem.to_string_lossy().into_owned()
    } else if let Some(name) = s.file_name.as_deref().filter(|n| !n.trim().is_empty()) {
        name.rsplit_once('.').map_or(name, |(stem, _)| stem).to_string()
    } else {
        "Document".to_string()
    };
    clean_line(&name)
}

/// A name on one line, without control characters or object markers, bounded.
fn clean_line(t: &str) -> String {
    let t: String = t.chars().map(|c| if c.is_control() || c == OBJ { ' ' } else { c }).take(255).collect();
    t.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// A category path's part: Moodle writes a slash in a name as two.
fn category_part(t: &str) -> String {
    let t = clean_line(t);
    let t = if t.is_empty() { "-".to_string() } else { t };
    t.replace('/', "//")
}

/// Every exercise's category and questions, and the questions left out.
fn collect(s: &Session) -> (Vec<Category>, Vec<Skipped>) {
    let layout = scan(s);
    let title = category_part(&doc_title(s));
    let num = numbering::current(s);
    let w = doc_words(s);
    let mut categories: Vec<Category> = layout
        .exercises
        .iter()
        .enumerate()
        .map(|(e, ex)| {
            let label = num.label(e);
            let name = if ex.title.trim().is_empty() { label } else { format!("{label} {}", ex.title.trim()) };
            Category { path: format!("$course$/Strix/{title}/{}", category_part(&name)), questions: Vec::new() }
        })
        .collect();
    let mut skipped = Vec::new();
    let names = super::pack::collect_variant_names(s);
    let mut total = 0usize;
    for vi in 0..names.len() {
        let copy = super::pack::student_copy(s, vi, false);
        let layout = scan(&copy);
        let answers = super::answers_now(&copy, &layout, &crate::cmd::calc::options_now(&copy));
        for (e, ex) in layout.exercises.iter().enumerate() {
            let variants = ex.data.variants.len();
            if vi >= variants.max(1) {
                continue;
            }
            let variant = (variants > 0).then(|| super::expected::variant_name(ex, vi).to_string());
            let Some(cat) = categories.get_mut(e) else { continue };
            let ex_label = num.label(e);
            let its = items::items(&copy, &layout, e);
            let lone = its.len() == 1;
            for (k, it) in its.iter().enumerate() {
                let q_label = if lone { String::new() } else { ex.questions.get(k).map(|q| q.label.clone()).unwrap_or_default() };
                let mut name = format!("{ex_label} {q_label}").trim().to_string();
                if let Some(v) = &variant {
                    name = format!("{name} — {} {v}", w.pack_row_prefix);
                }
                match question(&copy, &layout, e, k, it, &answers) {
                    Ok(kind) if total < MAX_EXPORTED => {
                        total += 1;
                        let html = question_html(&copy, &layout, e, it);
                        let grade = points(&copy, it).unwrap_or(1.0);
                        cat.questions.push(Question { name: clean_line(&name), html, grade, kind });
                    }
                    Ok(_) => {}
                    Err(reason) => skipped.push(Skipped {
                        exercise: e,
                        question: if q_label.is_empty() { ex_label.clone() } else { q_label },
                        variant: variant.clone().unwrap_or_default(),
                        mode: it.settings.mode.name(),
                        reason,
                    }),
                }
            }
        }
    }
    (categories, skipped)
}

/// A question's points: a quiz question's, else a problem question's on its paragraph.
fn points(s: &Session, it: &Item) -> Option<f64> {
    let pts = if it.answer.is_some() {
        it.settings.points
    } else {
        it.settings.points.or_else(|| s.doc.body.get(it.question)?.as_para().and_then(items::problem_para_points))
    };
    pts.filter(|v| v.is_finite() && *v >= 0.0)
}

/// What Moodle question question `k` (`it`) of exercise `e` is, or why it is left out.
fn question(
    s: &Session,
    layout: &Layout,
    e: usize,
    k: usize,
    it: &Item,
    answers: &std::collections::HashMap<(usize, u32), Vec<String>>,
) -> Result<Kind, String> {
    match it.settings.mode {
        Mode::Choice => choice(s, it),
        Mode::Calc => numerical(s, layout, e, k, it, answers),
        Mode::Open | Mode::Worked => Ok(Kind::Essay { attachments: false }),
        Mode::Drawing => Ok(Kind::Essay { attachments: true }),
        Mode::Matching => {
            let pairs: Vec<(String, String)> =
                it.settings.pairs.iter().map(|(l, r)| (clean_line(l), clean_line(r))).filter(|(l, r)| !l.is_empty() && !r.is_empty()).collect();
            if pairs.len() < 2 { Err("a matching needs at least two pairs".into()) } else { Ok(Kind::Matching { pairs }) }
        }
        Mode::Cloze => Err("texts to complete (Moodle cloze) are not exported yet".into()),
        Mode::Ordering => Err("ordering questions are not exported yet".into()),
    }
}

/// A multiple choice or true/false question.
fn choice(s: &Session, it: &Item) -> Result<Kind, String> {
    let Some(r) = it.answer else { return Err("the question has no options".into()) };
    let options = items::choices(s, r);
    let rationales = items::rationales_of(s, r);
    let correct = options.iter().filter(|(_, c)| *c).count();
    if correct == 0 {
        return Err("no option is marked correct".into());
    }
    let true_false = it.settings.true_false || super::true_false::choices(s, r).is_some();
    if true_false {
        let truth = match options.iter().map(|(_, c)| *c).collect::<Vec<_>>().as_slice() {
            [true, false] => true,
            [false, true] => false,
            _ => return Err("a true/false question needs exactly one of true or false marked".into()),
        };
        let fb = |j: usize| rationales.get(j).cloned().flatten();
        return Ok(Kind::TrueFalse { truth, feedback: [fb(0), fb(1)] });
    }
    if options.len() < 2 {
        return Err("a multiple choice needs at least two options".into());
    }
    let wrong = options.len() - correct;
    let right_fraction = 100.0 / correct as f64;
    // Several correct options: each wrong one takes back as much as all the right ones give, so
    // ticking every box scores nothing (Moodle accepts 100/n for n up to 10).
    let wrong_fraction = if correct > 1 && wrong > 0 && wrong <= 10 { -100.0 / wrong as f64 } else { 0.0 };
    let answers = options
        .iter()
        .enumerate()
        .map(|(j, (text, c))| (clean_line(text), if *c { right_fraction } else { wrong_fraction }, rationales.get(j).cloned().flatten()))
        .collect();
    Ok(Kind::MultiChoice { single: correct == 1, shuffle: it.settings.shuffle_choices, answers })
}

/// A calculation: the variant's expected value, else the result the calculations give.
fn numerical(
    s: &Session,
    layout: &Layout,
    e: usize,
    k: usize,
    it: &Item,
    answers: &std::collections::HashMap<(usize, u32), Vec<String>>,
) -> Result<Kind, String> {
    let ex = layout.exercises.get(e).ok_or_else(|| "no such exercise".to_string())?;
    let variant = super::expected::variant_name(ex, ex.data.active);
    let expected = it.settings.expected.as_ref().and_then(|x| x.value_for(variant).map(|v| (v.to_string(), x.tolerance().map(str::to_string))));
    let (value, tolerance) = match expected {
        Some((value, tol)) => (value, tol.or_else(|| it.settings.tolerance.clone())),
        None => {
            let found = match items::quiz_answer(s, layout, e, k, it, answers) {
                items::QuizAnswer::Results(found) => found.last().cloned(),
                _ => None,
            };
            let found =
                found.filter(|f| !f.trim_start().starts_with('⚠')).ok_or_else(|| "the calculation has no expected value nor result".to_string())?;
            let value = found.rsplit_once(" = ").map_or(found.as_str(), |(_, v)| v).trim().to_string();
            (value, it.settings.tolerance.clone())
        }
    };
    let (number, unit) = super::data_line::split_value_unit(&value);
    let answer = parse_number(&number).ok_or_else(|| format!("the result `{value}` is not a number"))?;
    let unit = clean_line(&unit);
    let tolerance = match tolerance.as_deref().map(str::trim).filter(|t| !t.is_empty()) {
        None => 0.0,
        Some(t) => absolute_tolerance(t, answer, &unit).ok_or_else(|| format!("the tolerance `{t}` doesn't fit the unit `{unit}`"))?,
    };
    Ok(Kind::Numerical { answer, tolerance, unit })
}

/// A number as results and data write it: a decimal comma or point, `·10^n` for powers of ten,
/// spaces between digit groups.
fn parse_number(t: &str) -> Option<f64> {
    let mut t: String = t.chars().filter(|c| !c.is_whitespace() && !matches!(c, '\u{2009}' | '\u{202f}' | '\u{a0}')).collect();
    t = t.replace('−', "-").replace(',', ".");
    for times in ["·10^", "×10^", "*10^", "x10^"] {
        t = t.replace(times, "e");
    }
    let t = t.replace("e+", "e");
    t.parse::<f64>().ok().filter(|v| v.is_finite())
}

/// The size of one `unit` against the coherent unit of its dimension, for a difference (a degree
/// of a temperature scale has no offset).
fn unit_scale(unit: &str) -> Option<strix_calc::Quantity> {
    let ws = strix_calc::Worksheet::new(strix_calc::Options::default());
    let unit = unit.trim();
    let kelvin = || match ws.eval_expr("K").ok()? {
        strix_calc::Value::Scalar(q) => Some(q),
        _ => None,
    };
    match unit {
        "°C" | "degC" | "\u{2103}" => kelvin(),
        "°F" | "degF" | "\u{2109}" => kelvin().map(|k| strix_calc::Quantity::new(k.value * 5.0 / 9.0, k.dim)),
        _ => match ws.eval_expr(unit).ok()? {
            strix_calc::Value::Scalar(q) if q.value.is_finite() && q.value > 0.0 => Some(q),
            _ => None,
        },
    }
}

/// A tolerance (`1%`, `0,1`, `0.1 cm`) as an absolute difference in the answer's `unit`.
fn absolute_tolerance(t: &str, answer: f64, unit: &str) -> Option<f64> {
    let delta = if let Some(pct) = t.strip_suffix('%') {
        let pct = parse_number(pct)?;
        (pct >= 0.0).then(|| answer.abs() * pct / 100.0)?
    } else {
        let (number, tol_unit) = super::data_line::split_value_unit(t);
        let n = parse_number(&number)?;
        let tol_unit = tol_unit.trim();
        if n < 0.0 {
            return None;
        }
        if tol_unit.is_empty() || tol_unit == unit.trim() {
            n
        } else {
            let (from, to) = (unit_scale(tol_unit)?, unit_scale(unit)?);
            if from.dim != to.dim {
                return None;
            }
            n * from.value / to.value
        }
    };
    delta.is_finite().then_some(delta)
}

/// The question's text as HTML: the exercise's statement and data, then the question.
fn question_html(s: &Session, layout: &Layout, e: usize, it: &Item) -> String {
    let mut out = String::new();
    if let Some(ex) = layout.exercises.get(e) {
        let statement = ex.text_blocks.filter(|&(a, _)| !placeholder(s, a, TAG_TEXT));
        for range in [statement, ex.data_blocks].into_iter().flatten() {
            for i in range.0..=range.1 {
                if let Some(Block::Para(p)) = s.doc.body.get(i).map(|b| &**b) {
                    push_para(&mut out, &para_html(p, None));
                }
            }
        }
    }
    if let Some(Block::Para(p)) = s.doc.body.get(it.question).map(|b| &**b) {
        let range = items::span(p, items::TAG_ITEM).map(|(a, b)| (a + OBJ.len_utf8(), b));
        let showing = items::span(p, items::TAG_ITEM)
            .is_some_and(|(a, _)| matches!(p.object_at(a), Some(InlineObject::ControlStart { control }) if control.showing_placeholder));
        if !showing {
            push_para(&mut out, &para_html(p, range));
        }
    }
    if out.chars().count() > MAX_HTML_CHARS {
        // Cut on a paragraph's end, so the HTML stays well formed.
        let mut cut = String::new();
        for para in out.split_inclusive("</p>") {
            if cut.chars().count() + para.chars().count() > MAX_HTML_CHARS {
                break;
            }
            cut.push_str(para);
        }
        return cut;
    }
    out
}

fn push_para(out: &mut String, inner: &str) {
    if !inner.trim().is_empty() {
        out.push_str("<p>");
        out.push_str(inner.trim());
        out.push_str("</p>");
    }
}

/// Whether the control tagged `tag` opening in block `i` shows its placeholder.
fn placeholder(s: &Session, i: usize, tag: &str) -> bool {
    matches!(s.doc.body.get(i).map(|b| &**b), Some(Block::Para(p)) if p.objects.iter().any(|o| matches!(o, InlineObject::ControlStart { control } if control.tag == tag && control.showing_placeholder)))
}

fn escape_html(t: &str, out: &mut String) {
    for c in t.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\n' | '\u{b}' => out.push_str("<br>"),
            '\t' => out.push(' '),
            c if c.is_control() => {}
            c => out.push(c),
        }
    }
}

/// The visible text of `p` (in `range`, byte offsets, when given) as HTML: bold, italic,
/// superscripts and subscripts kept; hidden text, the points, the boxes and the result format left
/// out; equations as their linear text.
fn para_html(p: &Paragraph, range: Option<(usize, usize)>) -> String {
    let (from, to) = range.unwrap_or((0, p.text.len()));
    let skip: Vec<(usize, usize)> =
        [items::TAG_POINTS, super::result_format::TAG, items::TAG_ANSWER, items::TAG_BOX, super::items_ext::TAG_RATIONALE]
            .into_iter()
            .filter_map(|tag| items::span(p, tag))
            .collect();
    let mut out = String::new();
    let mut open: (bool, bool, VertAlign) = (false, false, VertAlign::Baseline);
    let close = |out: &mut String, f: (bool, bool, VertAlign)| {
        match f.2 {
            VertAlign::Superscript => out.push_str("</sup>"),
            VertAlign::Subscript => out.push_str("</sub>"),
            VertAlign::Baseline => {}
        }
        if f.1 {
            out.push_str("</em>");
        }
        if f.0 {
            out.push_str("</strong>");
        }
    };
    let opener = |out: &mut String, f: (bool, bool, VertAlign)| {
        if f.0 {
            out.push_str("<strong>");
        }
        if f.1 {
            out.push_str("<em>");
        }
        match f.2 {
            VertAlign::Superscript => out.push_str("<sup>"),
            VertAlign::Subscript => out.push_str("<sub>"),
            VertAlign::Baseline => {}
        }
    };
    for (i, c) in p.text.char_indices() {
        if i < from || i >= to || skip.iter().any(|&(a, b)| (a..=b).contains(&i)) {
            continue;
        }
        let props = p.props_of_char(i);
        if props.hidden == Some(true) {
            continue;
        }
        let text: String = if c == OBJ {
            match p.object_at(i) {
                Some(o @ (InlineObject::Equation { .. } | InlineObject::Field { .. } | InlineObject::Ruby { .. })) => o.plain_text().to_string(),
                _ => continue,
            }
        } else {
            c.to_string()
        };
        if text.is_empty() {
            continue;
        }
        let f = (props.bold == Some(true), props.italic == Some(true), props.vert_align.unwrap_or_default());
        if f != open {
            close(&mut out, open);
            opener(&mut out, f);
            open = f;
        }
        escape_html(&text, &mut out);
    }
    close(&mut out, open);
    out
}

/// A number as Moodle reads it: a decimal point, at most 12 significant digits.
fn num(v: f64) -> String {
    if !v.is_finite() {
        return "0".into();
    }
    let rounded = format!("{v:.11e}").parse::<f64>().unwrap_or(v);
    let t = format!("{rounded}");
    if t == "-0" { "0".into() } else { t }
}

/// A fraction of the grade as Moodle lists them (`100`, `50`, `33.33333`, `-25`).
fn fraction(v: f64) -> String {
    let t = format!("{v:.5}");
    let t = t.trim_end_matches('0').trim_end_matches('.');
    if t == "-0" || t.is_empty() { "0".into() } else { t.to_string() }
}

/// A small XML writer: elements indented by two spaces, a text on its element's line, every text
/// and attribute value escaped.
#[derive(Default)]
struct XmlWriter {
    out: String,
    depth: usize,
    /// The last thing written was a text, so the closing tag stays on its line.
    after_text: bool,
}

impl XmlWriter {
    fn newline(&mut self) {
        if !self.out.is_empty() {
            self.out.push('\n');
        }
        for _ in 0..self.depth {
            self.out.push_str("  ");
        }
    }
}

/// `& < > "` as entities (also right in attribute values, which are double-quoted).
fn escape_xml(t: &str, out: &mut String) {
    for c in t.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            c => out.push(c),
        }
    }
}

fn start(w: &mut XmlWriter, name: &str, attrs: &[(&str, &str)]) -> Result<(), String> {
    w.newline();
    w.out.push('<');
    w.out.push_str(name);
    for (k, v) in attrs {
        w.out.push(' ');
        w.out.push_str(k);
        w.out.push_str("=\"");
        escape_xml(v, &mut w.out);
        w.out.push('"');
    }
    w.out.push('>');
    w.depth = w.depth.saturating_add(1);
    w.after_text = false;
    Ok(())
}

fn end(w: &mut XmlWriter, name: &str) -> Result<(), String> {
    w.depth = w.depth.saturating_sub(1);
    if !w.after_text {
        w.newline();
    }
    w.out.push_str("</");
    w.out.push_str(name);
    w.out.push('>');
    w.after_text = false;
    Ok(())
}

/// `<name attrs>text</name>`, the text escaped.
fn leaf(w: &mut XmlWriter, name: &str, attrs: &[(&str, &str)], text: &str) -> Result<(), String> {
    start(w, name, attrs)?;
    escape_xml(text, &mut w.out);
    w.after_text = true;
    end(w, name)
}

/// `<name attrs><text>text</text></name>`, Moodle's way of holding a text.
fn texted(w: &mut XmlWriter, name: &str, attrs: &[(&str, &str)], text: &str) -> Result<(), String> {
    start(w, name, attrs)?;
    leaf(w, "text", &[], text)?;
    end(w, name)
}

/// An answer's feedback (a choice's rationale), when there is one.
fn feedback(w: &mut XmlWriter, text: Option<&str>) -> Result<(), String> {
    let mut html = String::new();
    if let Some(t) = text {
        escape_html(t, &mut html);
    }
    texted(w, "feedback", &[("format", "html")], &html)
}

fn write_xml(categories: &[Category]) -> Result<String, String> {
    let mut w = XmlWriter::default();
    w.out.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>");
    start(&mut w, "quiz", &[])?;
    for cat in categories {
        start(&mut w, "question", &[("type", "category")])?;
        texted(&mut w, "category", &[], &cat.path)?;
        end(&mut w, "question")?;
        for q in &cat.questions {
            write_question(&mut w, q)?;
        }
    }
    end(&mut w, "quiz")?;
    w.out.push('\n');
    Ok(w.out)
}

fn write_question(w: &mut XmlWriter, q: &Question) -> Result<(), String> {
    let kind = match q.kind {
        Kind::MultiChoice { .. } => "multichoice",
        Kind::TrueFalse { .. } => "truefalse",
        Kind::Numerical { .. } => "numerical",
        Kind::Essay { .. } => "essay",
        Kind::Matching { .. } => "matching",
    };
    start(w, "question", &[("type", kind)])?;
    texted(w, "name", &[], &q.name)?;
    texted(w, "questiontext", &[("format", "html")], &q.html)?;
    leaf(w, "defaultgrade", &[], &num(q.grade))?;
    match &q.kind {
        Kind::MultiChoice { single, shuffle, answers } => {
            leaf(w, "single", &[], if *single { "true" } else { "false" })?;
            leaf(w, "shuffleanswers", &[], if *shuffle { "1" } else { "0" })?;
            leaf(w, "answernumbering", &[], "ABCD")?;
            for (text, frac, rationale) in answers {
                let mut html = String::new();
                escape_html(text, &mut html);
                start(w, "answer", &[("fraction", &fraction(*frac)), ("format", "html")])?;
                leaf(w, "text", &[], &html)?;
                feedback(w, rationale.as_deref())?;
                end(w, "answer")?;
            }
        }
        Kind::TrueFalse { truth, feedback: fb } => {
            for (value, j) in [("true", 0usize), ("false", 1)] {
                let right = (j == 0) == *truth;
                start(w, "answer", &[("fraction", if right { "100" } else { "0" })])?;
                leaf(w, "text", &[], value)?;
                feedback(w, fb.get(j).cloned().flatten().as_deref())?;
                end(w, "answer")?;
            }
        }
        Kind::Numerical { answer, tolerance, unit } => {
            start(w, "answer", &[("fraction", "100")])?;
            leaf(w, "text", &[], &num(*answer))?;
            leaf(w, "tolerance", &[], &num(*tolerance))?;
            feedback(w, None)?;
            end(w, "answer")?;
            if !unit.is_empty() {
                start(w, "units", &[])?;
                start(w, "unit", &[])?;
                leaf(w, "multiplier", &[], "1")?;
                leaf(w, "unit_name", &[], unit)?;
                end(w, "unit")?;
                end(w, "units")?;
                // The number is graded, not the unit.
                leaf(w, "unitgradingtype", &[], "0")?;
                leaf(w, "unitpenalty", &[], "0")?;
            }
        }
        Kind::Essay { attachments } => {
            leaf(w, "responseformat", &[], "editor")?;
            leaf(w, "responserequired", &[], if *attachments { "0" } else { "1" })?;
            leaf(w, "responsefieldlines", &[], "15")?;
            leaf(w, "attachments", &[], if *attachments { "1" } else { "0" })?;
            leaf(w, "attachmentsrequired", &[], if *attachments { "1" } else { "0" })?;
        }
        Kind::Matching { pairs } => {
            leaf(w, "shuffleanswers", &[], "true")?;
            for (left, right) in pairs {
                let mut html = String::new();
                escape_html(left, &mut html);
                start(w, "subquestion", &[("format", "html")])?;
                leaf(w, "text", &[], &html)?;
                texted(w, "answer", &[], right)?;
                end(w, "subquestion")?;
            }
        }
    }
    end(w, "question")
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};
    use wordcraft_doc::{Document, Pos, StoryRef, para::OBJ};

    use super::super::{body_path, scan};
    use crate::{CmdError, Selection, Session};

    fn run(s: &mut Session, id: &str, v: Value) -> Value {
        s.run(id, &v).unwrap_or_else(|e| panic!("{id}: {e}"))
    }

    fn export(s: &mut Session) -> (Value, String) {
        let out = run(s, "exercise.exportMoodle", json!({"returnBytes": true}));
        // Without the indentation, so the tests read the elements one after the other.
        let xml = out["xml"].as_str().unwrap().lines().map(str::trim).collect::<String>();
        (out, xml)
    }

    /// The name of every element of `xml`, after checking it is well formed: tags nest and close,
    /// texts hold no `<` and only the five XML entities.
    fn parse(xml: &str) -> Vec<String> {
        let rest = xml.strip_prefix("<?xml version=\"1.0\" encoding=\"UTF-8\"?>").expect("declaration");
        let mut names = Vec::new();
        let mut open: Vec<String> = Vec::new();
        let mut chunks = rest.split('<');
        let check_text = |t: &str| {
            for (i, _) in t.match_indices('&') {
                let tail = &t[i..];
                assert!(["&amp;", "&lt;", "&gt;", "&quot;", "&apos;"].iter().any(|e| tail.starts_with(e)), "bare & in {t:?}");
            }
        };
        check_text(chunks.next().unwrap());
        for chunk in chunks {
            let (tag, text) = chunk.split_once('>').expect("tag closes");
            check_text(text);
            if let Some(name) = tag.strip_prefix('/') {
                assert_eq!(open.pop().as_deref(), Some(name), "closing tag");
            } else {
                let name = tag.split(' ').next().unwrap().to_string();
                let attrs = tag[name.len()..].trim();
                assert_eq!(attrs.matches('"').count() % 2, 0, "attribute quotes in {tag:?}");
                check_text(attrs);
                open.push(name.clone());
                names.push(name);
            }
        }
        assert!(open.is_empty(), "unclosed {open:?}");
        names
    }

    fn count(xml: &str, needle: &str) -> usize {
        xml.matches(needle).count()
    }

    /// An exercise in two variants: a multiple choice, a true/false, a calculation expected with
    /// 1% tolerance, an open question.
    fn quiz() -> Session {
        let mut s = Session::new(Document::new());
        s.doc.core.title = "Verifica & <prova> è".into();
        run(
            &mut s,
            "exercise.insert",
            json!({"kind": "open", "title": "Misure", "questions": [
                {"text": "Quale è l'unità della forza?", "type": "choice", "choices": ["newton", "joule", "watt"], "correct": "A", "points": 2},
                {"text": "Il joule misura l'energia.", "type": "trueFalse", "correct": "A", "points": 1},
                {"text": "Calcola l'area <A> & il resto.", "type": "calc", "points": 3},
                {"text": "Spiega perché.", "type": "open", "points": 4}
            ]}),
        );
        run(
            &mut s,
            "exercise.setData",
            json!({"exercise": 1, "data": {
                "items": [{"symbol": "b", "description": "base", "unit": "cm", "values": ["5", "6"]}],
                "variants": ["A", "B"],
                "active": 0
            }}),
        );
        run(
            &mut s,
            "exercise.questions",
            json!({"exercise": 1, "question": 3, "expected": {"value": {"A": "15 cm^2", "B": "24 cm^2"}, "tolerance": "1%"}}),
        );
        s
    }

    #[test]
    fn a_quiz_in_two_variants_gives_a_category_and_eight_questions() {
        let mut s = quiz();
        let (out, xml) = export(&mut s);
        assert_eq!(out["questions"], 8, "{out}");
        let names = parse(&xml);
        assert_eq!(names.iter().filter(|n| *n == "question").count(), 9, "{xml}");
        assert_eq!(count(&xml, "<question type=\"category\">"), 1);
        assert_eq!(count(&xml, "<question type=\"multichoice\">"), 2);
        assert_eq!(count(&xml, "<question type=\"truefalse\">"), 2);
        assert_eq!(count(&xml, "<question type=\"numerical\">"), 2);
        assert_eq!(count(&xml, "<question type=\"essay\">"), 2);
        assert!(xml.contains("$course$/Strix/Verifica &amp; &lt;prova&gt; è/"), "{xml}");
        assert!(out["skipped"].as_array().unwrap().is_empty(), "{out}");
    }

    #[test]
    fn right_answers_tolerance_units_points_and_escaping() {
        let mut s = quiz();
        let (_, xml) = export(&mut s);
        // The multiple choice: newton is right.
        assert!(xml.contains("<answer fraction=\"100\" format=\"html\"><text>newton</text>"), "{xml}");
        assert!(xml.contains("<answer fraction=\"0\" format=\"html\"><text>joule</text>"), "{xml}");
        // The true/false: true.
        assert!(xml.contains("<answer fraction=\"100\"><text>true</text>"), "{xml}");
        // 1% of 15 cm² and of 24 cm², absolute, in cm^2.
        assert!(xml.contains("<text>15</text><tolerance>0.15</tolerance>"), "{xml}");
        assert!(xml.contains("<text>24</text><tolerance>0.24</tolerance>"), "{xml}");
        assert_eq!(count(&xml, "<unit_name>cm^2</unit_name>"), 2, "{xml}");
        // Points.
        for g in ["2", "1", "3", "4"] {
            assert_eq!(count(&xml, &format!("<defaultgrade>{g}</defaultgrade>")), 2, "{g}: {xml}");
        }
        // HTML in XML: `<` in the text is `&lt;` in HTML, `&amp;lt;` in the file.
        assert!(xml.contains("Calcola l'area &amp;lt;A&amp;gt; &amp;amp; il resto."), "{xml}");
        assert!(xml.contains("&lt;p&gt;"), "{xml}");
        assert!(xml.contains("perché"), "{xml}");
        // The variants are named.
        let prefix = super::doc_words(&s).pack_row_prefix;
        assert!(xml.contains(&format!("— {prefix} A")) && xml.contains(&format!("— {prefix} B")), "{xml}");
    }

    #[test]
    fn several_correct_options_share_the_grade_and_wrong_ones_take_it_back() {
        let mut s = Session::new(Document::new());
        run(
            &mut s,
            "exercise.insert",
            json!({"kind": "choice", "questions": [{"text": "Primi?", "choices": ["2", "3", "4", "6"], "correct": ["A", "B"]}]}),
        );
        let (_, xml) = export(&mut s);
        assert!(xml.contains("<single>false</single>"), "{xml}");
        assert_eq!(count(&xml, "fraction=\"50\""), 2, "{xml}");
        assert_eq!(count(&xml, "fraction=\"-50\""), 2, "{xml}");
    }

    #[test]
    fn an_absolute_tolerance_in_another_unit_is_converted() {
        assert_eq!(super::absolute_tolerance("1 mm", 15.0, "cm"), Some(0.1));
        assert_eq!(super::absolute_tolerance("0,5", 15.0, "cm"), Some(0.5));
        assert_eq!(super::absolute_tolerance("2%", 50.0, "kN"), Some(1.0));
        assert_eq!(super::absolute_tolerance("1 kg", 15.0, "cm"), None);
        assert_eq!(super::absolute_tolerance("-1%", 15.0, "cm"), None);
        assert_eq!(super::absolute_tolerance("9 °F", 20.0, "°C"), Some(5.0));
        assert_eq!(super::parse_number("1,5·10^3"), Some(1500.0));
        assert_eq!(super::num(0.15000000000000002), "0.15");
    }

    #[test]
    fn a_computed_result_is_the_answer_when_none_is_expected() {
        let mut s = Session::new(Document::from_text("Intro"));
        run(&mut s, "exercise.insert", json!({"kind": "calc", "questions": ["Find the area."]}));
        run(
            &mut s,
            "exercise.setData",
            json!({"exercise": 1, "data": {
                "items": [
                    {"symbol": "b", "description": "base", "unit": "cm", "values": ["5", "6"]},
                    {"symbol": "h", "description": "height", "unit": "cm", "values": ["3", "4"]}
                ],
                "variants": ["A", "B"],
                "active": 0
            }}),
        );
        let (start, _) = super::items::items(&s, &scan(&s), 0)[0].answer.unwrap();
        s.sel = Selection::caret(Pos::new(StoryRef::Body, body_path(start), OBJ.len_utf8()));
        run(&mut s, "calc.insert", json!({"text": "A = b·h = cm^2", "display": true}));
        run(&mut s, "exercise.questions", json!({"exercise": 1, "question": 1, "tolerance": "0.5 cm^2"}));
        let (out, xml) = export(&mut s);
        assert_eq!(out["questions"], 2, "{out}");
        assert!(xml.contains("<text>15</text><tolerance>0.5</tolerance>"), "{xml}");
        assert!(xml.contains("<text>24</text><tolerance>0.5</tolerance>"), "{xml}");
        assert_eq!(count(&xml, "<unit_name>cm²</unit_name>"), 2, "{xml}");
        // The data of each variant are in its question's text.
        assert!(xml.contains("b = 5"), "{xml}");
        assert!(xml.contains("b = 6"), "{xml}");
    }

    #[test]
    fn cloze_and_ordering_are_listed_as_skipped() {
        let mut s = Session::new(Document::new());
        run(
            &mut s,
            "exercise.insert",
            json!({"kind": "open", "questions": [
                {"text": "Uno", "type": "open"},
                {"text": "Metti in ordine", "type": "ordering"},
                {"text": "Completa", "type": "cloze"},
                {"text": "Abbina", "type": "matching", "points": 3, "pairs": [["massa", "kg"], ["tempo", "s"], ["a < b", "x & y"]]}
            ]}),
        );
        let (out, xml) = export(&mut s);
        let skipped: Vec<&str> = out["skipped"].as_array().unwrap().iter().map(|k| k["type"].as_str().unwrap()).collect();
        assert_eq!(skipped.len(), 2, "{out}");
        assert!(skipped.contains(&"ordering") && skipped.contains(&"cloze"), "{out}");
        assert!(out["skipped"][0]["reason"].as_str().unwrap().contains("not exported"), "{out}");
        assert_eq!(count(&xml, "<question type=\"essay\">"), 1, "{xml}");
        assert_eq!(count(&xml, "<question type=\"matching\">"), 1, "{xml}");
        assert!(xml.contains("<subquestion format=\"html\"><text>massa</text><answer><text>kg</text></answer></subquestion>"), "{xml}");
        assert!(xml.contains("<text>a &amp;lt; b</text><answer><text>x &amp; y</text></answer>"), "{xml}");
        assert!(xml.contains("<defaultgrade>3</defaultgrade>"), "{xml}");
    }

    #[test]
    fn hostile_params_are_refused_without_panic() {
        let mut s = quiz();
        for bad in [
            json!(null),
            json!({"path": 5}),
            json!({"path": []}),
            json!({"path": {"a": 1}}),
            json!({"returnBytes": "x"}),
            json!({"path": "", "returnBytes": 1e308}),
        ] {
            let r = s.run("exercise.exportMoodle", &bad);
            assert!(!matches!(r, Err(CmdError::Failed(ref m)) if m.contains("panic")), "{bad}: {r:?}");
        }
        assert!(matches!(s.run("exercise.exportMoodle", &json!({"path": 5})), Err(CmdError::Params(_))));
        let mut empty = Session::new(Document::new());
        assert!(matches!(empty.run("exercise.exportMoodle", &json!({"returnBytes": true})), Err(CmdError::Disabled(_))));
    }
}
