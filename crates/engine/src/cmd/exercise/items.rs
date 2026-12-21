//! Open-answer and multiple-choice exercises (docs/exercise.md, Kinds of exercise).
//!
//! A problem has a statement, data, questions and a worked solution. The other two kinds are
//! quizzes: an exercise **is** its questions, the statement is optional (absent unless asked
//! for), and each question is followed by its **answer** (`strix:exercise.answer`, a block
//! control that can't be deleted):
//!
//! - **open answer**: a space of a given height (cm), blank or squared (a graph paper block,
//!   `ParaProps::graph`, of that height), the answer written in it;
//! - **multiple choice**: the options, lettered A), B)… (a list of their own), each starting with
//!   a check box (`strix:exercise.box`) ticked on the correct ones: more than one may be correct.
//!
//! The answer control keeps the question's settings (a `strix:answerSpace` element Word ignores):
//! its maximum points, the space's height, squares and their size. The question's text is in an
//! inline control (`strix:exercise.item`, its placeholder shown until typed over) followed by the
//! points (`strix:exercise.points`, generated: a right-aligned positional tab, then
//! `.......... / 2 pt`, the dots left for the score the student gets).
//!
//! Each question has its own **mode** (docs/question-modes.md), kept in its settings, so one
//! quiz can mix them:
//!
//! - **calculation**: an open answer whose space holds the worked calculation (equations of the
//!   exercise's sandbox, so they follow its data and variants) and, under it, a generated
//!   **result line** (`strix:exercise.resultLine`): `A = ______ cm²` while the answers are hidden,
//!   `A = 15 cm²` when they show; the last equation in the space is the question's result;
//! - **drawing**: an open answer whose space holds the solution's CAD drawing, hidden (and
//!   taking no room) in the students' copy, so they draw on the squares.
//!
//! The exercise's Solution switch (`exercise.show`) shows or hides the answers: an open answer's
//! text becomes hidden text (the space keeps its height), the boxes of a multiple choice are all
//! empty. A lone question has no letter. The points of the questions add up to the exercise's
//! points, which the scores table shows.

use std::sync::Arc;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use wordcraft_doc::control::{ContentControl, ControlKind, ControlLock};
use wordcraft_doc::graph_paper::{GraphPaper, GridLineStyle, GridPlacement, PT_PER_MM};
use wordcraft_doc::para::{OBJ, PTabAlign, PTabBase};
use wordcraft_doc::props::{CharProps, NumRef, Rgb};
use wordcraft_doc::{Block, InlineObject, Paragraph, StoryRef, para_block};

use super::{Layout, MAX_QUESTIONS, STYLE_QUESTION, TAG_EXERCISE, TAG_QUESTIONS, control, para, scan};
use crate::{CmdError, CmdResult, Session, p};

/// The question's text, inline in its paragraph, with its placeholder.
pub const TAG_ITEM: &str = "strix:exercise.item";
/// The question's maximum points, generated after its text.
pub const TAG_POINTS: &str = "strix:exercise.points";
/// After each question: the answer space or the options, with the question's settings.
pub const TAG_ANSWER: &str = "strix:exercise.answer";
/// The check box at the start of each option.
pub const TAG_BOX: &str = "strix:exercise.box";
/// Under a calculation's space: the result to give, with its unit (generated).
pub const TAG_LINE: &str = "strix:exercise.resultLine";

pub(super) const STYLE_ANSWER: &str = "ExerciseAnswer";
pub(super) const STYLE_CHOICE: &str = "ExerciseChoice";
pub(super) const STYLE_LINE: &str = "ExerciseResultLine";

const KIND_EL: &str = "strix:exerciseKind";
const ANSWER_EL: &str = "strix:answerSpace";
const POINTS_EL: &str = "strix:points";
pub(super) const CORRECT_EL: &str = "<strix:correct/>";
/// On a box last written with the answers shown: only then is its state a click to take.
pub(super) const SHOWN_EL: &str = "<strix:shown/>";

/// Options of one question at most.
const MAX_CHOICES: usize = 26;
const MAX_POINTS: f64 = 1000.0;
const MIN_HEIGHT_CM: f32 = 0.5;
const MAX_HEIGHT_CM: f32 = 25.0;
const DEFAULT_HEIGHT_CM: f32 = 4.0;
const DEFAULT_SPACING_MM: f32 = 5.0;
/// A drawing's space is taller by default: the figure needs room.
const DRAWING_HEIGHT_CM: f32 = 8.0;
/// The blank where the student writes a calculation's value.
const BLANK: &str = "______________";
/// Between a result line's label (the words' `answer`) and its value.
const LABEL_SEP: &str = ": ";
/// The colour of the answers (the Exercise Answer style's).
pub(super) const ANSWER_COLOUR: wordcraft_doc::props::TextColor = wordcraft_doc::props::TextColor::Rgb(wordcraft_doc::props::Rgb(0x1F, 0x4E, 0x9A));
pub(super) const CHECKED: char = '\u{2612}';
pub(super) const UNCHECKED: char = '\u{2610}';

/// What an exercise is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub(crate) enum Kind {
    /// Statement, data, questions, solution (the original exercise).
    #[default]
    Problem,
    /// Questions answered in a space of their own.
    Open,
    /// Questions answered by ticking options.
    Choice,
}

impl Kind {
    pub(crate) fn name(self) -> &'static str {
        match self {
            Kind::Problem => "problem",
            Kind::Open => "open",
            Kind::Choice => "choice",
        }
    }

    fn parse(t: &str) -> Option<Kind> {
        Some(match t {
            "problem" => Kind::Problem,
            // A quiz of calculations or drawings is an open-answer quiz whose questions start in
            // that mode (each question keeps its own).
            // `tableFill`: the table to complete of before, now an open answer.
            "open" | "calc" | "drawing" | "worked" | "cloze" | "matching" | "ordering" | "tableFill" => Kind::Open,
            "choice" | "trueFalse" => Kind::Choice,
            _ => return None,
        })
    }

    /// A quiz: questions with answers, no solution.
    pub(crate) fn quiz(self) -> bool {
        self != Kind::Problem
    }
}

/// The kind kept on an exercise control.
pub(crate) fn read_kind(ctl: &ContentControl) -> Kind {
    let open = format!("<{KIND_EL} ");
    ctl.extra
        .iter()
        .find(|x| x.starts_with(&open))
        .and_then(|el| el.split_once("val=\"")?.1.split_once('"').map(|(v, _)| v.to_string()))
        .and_then(|v| Kind::parse(&v))
        .unwrap_or_default()
}

fn write_kind(ctl: &mut ContentControl, k: Kind) {
    let open = format!("<{KIND_EL} ");
    ctl.extra.retain(|x| !x.starts_with(&open));
    if k != Kind::Problem {
        ctl.extra.push(format!("<{KIND_EL} val=\"{}\"/>", k.name()));
    }
}

/// How a question is answered (docs/question-modes.md).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum Mode {
    /// Written in a space, blank or squared (a "table to complete" of a file from before is one).
    #[default]
    #[serde(alias = "tableFill")]
    Open,
    /// Options ticked (true/false is two options).
    Choice,
    /// Worked out in a squared space, the result given on a line with its unit.
    Calc,
    /// Drawn in a squared space; the solution is a CAD drawing.
    Drawing,
    Worked,
    Cloze,
    Matching,
    /// Items put in order: shuffled in the students' copy, numbered in the corrected one.
    Ordering,
}

impl Mode {
    pub(crate) fn name(self) -> &'static str {
        match self {
            Mode::Open => "open",
            Mode::Choice => "choice",
            Mode::Calc => "calc",
            Mode::Drawing => "drawing",
            Mode::Worked => "worked",
            Mode::Cloze => "cloze",
            Mode::Matching => "matching",
            Mode::Ordering => "ordering",
        }
    }

    fn parse(t: &str) -> Option<Mode> {
        Some(match t {
            "open" => Mode::Open,
            "choice" | "trueFalse" => Mode::Choice,
            "calc" => Mode::Calc,
            "drawing" => Mode::Drawing,
            "worked" => Mode::Worked,
            "cloze" => Mode::Cloze,
            "matching" => Mode::Matching,
            "ordering" => Mode::Ordering,
            // The table to complete of before reads as an open answer.
            "tableFill" => Mode::Open,
            _ => return None,
        })
    }

    /// The mode a new question of a quiz `kind_name` (`exercise.insert`'s) starts in.
    fn of_kind(kind_name: &str) -> Mode {
        Mode::parse(kind_name).unwrap_or_default()
    }
}

/// The settings of one question, kept on its answer control.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub(crate) struct Answer {
    /// Multiple choice (options); kept beside `mode` for files written before modes.
    pub choice: bool,
    /// True/false two-option variant of `Mode::Choice`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub true_false: bool,
    /// Deterministic per-variant permutation of multiple-choice options (`F2`).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub shuffle_choices: bool,
    /// The question's mode; a file from before modes has `choice` alone.
    pub mode: Mode,
    /// Canonical pairs of a matching question; right-hand order is derived per variant.
    pub pairs: Vec<(String, String)>,
    /// The items of an ordering question in the right order; the order shown is derived per
    /// variant (stem_items/ordering.rs).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub items: Vec<String>,
    /// The question's maximum points.
    pub points: Option<f64>,
    /// Optional acceptable tolerance on a `calc` question (`"2%"`, `"0.1 cm"`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tolerance: Option<String>,
    /// Expected result and comparison tolerance for a calculation question.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) expected: Option<super::expected::Expected>,
    /// The answer space's height, centimetres.
    pub height: f32,
    /// The space is squared (graph paper) rather than blank.
    pub grid: bool,
    /// The side of a square, millimetres.
    pub spacing: f32,
    /// The squares' line style (`solid`, `dashed`, `dotted`); `None`: solid.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub grid_style: Option<String>,
    /// The squares' line colour (`RRGGBB`); `None`: the graph paper's light blue.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub grid_color: Option<String>,
}

impl Default for Answer {
    fn default() -> Self {
        Answer {
            choice: false,
            true_false: false,
            shuffle_choices: false,
            mode: Mode::Open,
            pairs: Vec::new(),
            items: Vec::new(),
            points: None,
            tolerance: None,
            expected: None,
            height: DEFAULT_HEIGHT_CM,
            grid: true,
            spacing: DEFAULT_SPACING_MM,
            grid_style: None,
            grid_color: None,
        }
    }
}

impl Answer {
    /// Settings of a new question in `mode`.
    fn of(mode: Mode) -> Answer {
        let height = if mode == Mode::Drawing { DRAWING_HEIGHT_CM } else { DEFAULT_HEIGHT_CM };
        Answer { choice: mode == Mode::Choice, mode, height, ..Answer::default() }
    }

    fn sanitized(self) -> Answer {
        let d = Answer::default();
        let fin = |v: f32, d: f32| if v.is_finite() { v } else { d };
        // `choice` and `mode` agree: a file from before modes says only `choice`.
        let mode = if self.choice && self.mode == Mode::Open { Mode::Choice } else { self.mode };
        let true_false = mode == Mode::Choice && self.true_false;
        Answer {
            choice: mode == Mode::Choice,
            true_false,
            shuffle_choices: mode == Mode::Choice && !true_false && self.shuffle_choices,
            mode,
            pairs: self.pairs.into_iter().take(MAX_CHOICES).collect(),
            items: clip_items(self.items.iter().map(String::as_str)),
            points: self.points.filter(|_| mode != Mode::Worked).filter(|v| v.is_finite()).map(|v| v.clamp(0.0, MAX_POINTS)),
            tolerance: (mode == Mode::Calc).then(|| super::items_ext::sanitize_tolerance(self.tolerance.as_deref())).flatten(),
            expected: self.expected.filter(|expected| mode == Mode::Calc && expected.is_bounded()),
            height: fin(self.height, d.height).clamp(MIN_HEIGHT_CM, MAX_HEIGHT_CM),
            grid: self.grid,
            spacing: fin(self.spacing, d.spacing).clamp(1.0, 100.0),
            grid_style: self
                .grid_style
                .as_deref()
                .and_then(GridLineStyle::parse)
                .filter(|s| !matches!(s, GridLineStyle::None | GridLineStyle::Solid))
                .map(|s| s.name().to_string()),
            grid_color: self.grid_color.as_deref().and_then(Rgb::parse).map(Rgb::hex),
        }
    }

    /// The graph paper block of an open answer: squares, or no lines (blank).
    fn graph(&self) -> GraphPaper {
        let mut g = GraphPaper {
            spacing: self.spacing * PT_PER_MM,
            placement: GridPlacement::Height { height: self.height * 10.0 * PT_PER_MM },
            ..GraphPaper::default()
        };
        if let Some(st) = self.grid_style.as_deref().and_then(GridLineStyle::parse) {
            g.line.style = st;
        }
        if let Some(c) = self.grid_color.as_deref().and_then(Rgb::parse) {
            g.line.color = c;
        }
        if !self.grid {
            g.line.style = GridLineStyle::None;
        }
        g.sanitized()
    }
}

pub(super) fn read_answer(ctl: &ContentControl) -> Answer {
    let open = format!("<{ANSWER_EL}>");
    let close = format!("</{ANSWER_EL}>");
    let Some(raw) = ctl.extra.iter().find_map(|x| x.strip_prefix(&open)?.strip_suffix(&close)) else { return Answer::default() };
    let json = raw.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'").replace("&amp;", "&");
    serde_json::from_str::<Answer>(&json).unwrap_or_default().sanitized()
}

fn write_answer(ctl: &mut ContentControl, a: &Answer) {
    let open = format!("<{ANSWER_EL}>");
    ctl.extra.retain(|x| !x.starts_with(&open));
    let json = serde_json::to_string(a).unwrap_or_default();
    let escaped = json.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    ctl.extra.push(format!("{open}{escaped}</{ANSWER_EL}>"));
}

/// An inline control (`block` off).
fn inline(tag: &str, title: &str, lock: ControlLock) -> ContentControl {
    let mut c = control(tag, title, lock);
    c.block = false;
    c
}

pub(super) fn check_box(correct: bool, checked: bool) -> ContentControl {
    let mut c = inline(TAG_BOX, "", ControlLock::SdtLocked);
    c.kind = ControlKind::CheckBox {
        checked,
        checked_char: CHECKED,
        checked_font: String::new(),
        unchecked_char: UNCHECKED,
        unchecked_font: String::new(),
    };
    if correct {
        c.extra.push(CORRECT_EL.into());
    }
    c
}

pub(super) fn is_correct(c: &ContentControl) -> bool {
    c.extra.iter().any(|x| x == CORRECT_EL)
}

fn read_points_ctl(ctl: &ContentControl) -> Option<f64> {
    let open = format!("<{POINTS_EL} ");
    let el = ctl.extra.iter().find(|x| x.starts_with(&open))?;
    let (_, rest) = el.split_once("val=\"")?;
    let (raw, _) = rest.split_once('"')?;
    raw.parse::<f64>().ok().filter(|v| v.is_finite()).map(|v| v.clamp(0.0, MAX_POINTS))
}

fn write_points_ctl(ctl: &mut ContentControl, pts: Option<f64>) {
    let open = format!("<{POINTS_EL} ");
    ctl.extra.retain(|x| !x.starts_with(&open));
    if let Some(v) = pts.filter(|v| v.is_finite()).map(|v| v.clamp(0.0, MAX_POINTS)) {
        ctl.extra.push(format!("<{POINTS_EL} val=\"{v}\"/>"));
    }
}

/// The points stored on a problem question's inline `TAG_POINTS` control (`None` if absent).
pub(super) fn problem_para_points(p: &Paragraph) -> Option<f64> {
    let (at, _) = span(p, TAG_POINTS)?;
    match p.object_at(at) {
        Some(InlineObject::ControlStart { control }) => read_points_ctl(control),
        _ => None,
    }
}

/// Number of `ControlEnd` markers at the very end of `p` that close block-level controls
/// (either opened before `p` or opened as `block == true` at the start of `p`, such as `TAG_QUESTIONS`).
pub(super) fn trailing_block_ends(p: &Paragraph) -> usize {
    let mut stack: Vec<(usize, bool)> = Vec::new();
    let mut block_ends: Vec<usize> = Vec::new();
    for (at, o) in p.objects_with_offsets() {
        match o {
            InlineObject::ControlStart { control } => stack.push((at, control.block)),
            InlineObject::ControlEnd => match stack.pop() {
                Some((_, false)) => {}
                Some((_, true)) | None => block_ends.push(at),
            },
            _ => {}
        }
    }
    let mut count = 0usize;
    let mut cursor = p.text.len();
    for &at in block_ends.iter().rev() {
        if at + OBJ.len_utf8() == cursor {
            count += 1;
            cursor = at;
        } else {
            break;
        }
    }
    count
}

/// Sets (`Some(v)`) or removes (`None`) the locked `TAG_POINTS` suffix at the end of a problem's
/// `STYLE_QUESTION` paragraph `p`, keeping any trailing block `ControlEnd` (`TAG_QUESTIONS`) last.
pub(super) fn set_problem_points_para(p: &mut Paragraph, pts: Option<f64>, w: &super::Words, comma: bool) -> bool {
    let pts = pts.filter(|v| v.is_finite()).map(|v| v.clamp(0.0, MAX_POINTS));
    match (span(p, TAG_POINTS), pts) {
        (None, None) => false,
        (Some((a, b)), None) => {
            if p.delete(a, b + OBJ.len_utf8()).is_ok() {
                p.touch();
                true
            } else {
                false
            }
        }
        (Some((a, b)), Some(v)) => {
            let text = points_text(Some(v), w, comma);
            let mut changed = false;
            if let Some(ctl) = control_at_mut(p, a)
                && read_points_ctl(ctl) != Some(v)
            {
                write_points_ctl(ctl, Some(v));
                changed = true;
            }
            changed |= set_points_content(p, (a, b), &text);
            if changed {
                p.touch();
            }
            changed
        }
        (None, Some(v)) => {
            let at = p.text.len().saturating_sub(trailing_block_ends(p) * OBJ.len_utf8());
            let props = if at > 0 { p.props_of_char(at.saturating_sub(1)).clone() } else { CharProps::default() };
            let mut ctl = inline(TAG_POINTS, w.points, ControlLock::SdtContentLocked);
            write_points_ctl(&mut ctl, Some(v));
            let text = points_text(Some(v), w, comma);
            if p.insert_object(at, InlineObject::ControlStart { control: Box::new(ctl) }, &props).is_err() {
                return false;
            }
            let inner = at + OBJ.len_utf8();
            let _ = p.insert_object(inner, InlineObject::ControlEnd, &props);
            set_points_content(p, (at, inner), &text);
            p.touch();
            true
        }
    }
}

/// The dots left for the score the student gets, before the maximum points.
const SCORE_DOTS: &str = "..........";

/// The points as the question shows them after its right-aligned tab: `.......... / 2 pt`,
/// `.......... / 1,5 pt`; nothing without points.
fn points_text(points: Option<f64>, w: &super::Words, comma: bool) -> String {
    match points {
        Some(v) => format!("{SCORE_DOTS} / {} {}", super::scores::shown(v, comma), w.points_short),
        None => String::new(),
    }
}

/// The positional tab that sends the points to the right margin, whatever the question's indent.
fn points_tab() -> InlineObject {
    InlineObject::PositionalTab { align: PTabAlign::Right, relative_to: PTabBase::Margin, leader: Default::default() }
}

/// Whether the points control spanning `a..b` (markers) already shows `text`: after the
/// right-aligned positional tab, or empty when `text` is.
fn points_shown(p: &Paragraph, (a, b): (usize, usize), text: &str) -> bool {
    let from = a + OBJ.len_utf8();
    if text.is_empty() {
        return b == from;
    }
    let tab =
        from < b && matches!(p.object_at(from), Some(InlineObject::PositionalTab { align: PTabAlign::Right, relative_to: PTabBase::Margin, .. }));
    tab && p.text.get(from + OBJ.len_utf8()..b) == Some(text)
}

/// Fills the points control spanning `a..b` (markers) with the right-aligned positional tab and
/// `text` (nothing when `text` is empty); whether it changed.
fn set_points_content(p: &mut Paragraph, (a, b): (usize, usize), text: &str) -> bool {
    if points_shown(p, (a, b), text) {
        return false;
    }
    let from = a + OBJ.len_utf8();
    let props = p.props_of_char(a).clone();
    if b > from && p.delete(from, b).is_err() {
        return false;
    }
    if !text.is_empty() {
        if p.insert_object(from, points_tab(), &props).is_err() {
            return false;
        }
        if p.insert_text(from + OBJ.len_utf8(), text, &props).is_err() {
            return false;
        }
    }
    p.touch();
    true
}

/// Byte ranges of the first inline control tagged `tag` in `p`: its start marker and its end
/// marker. Nesting is counted, so a control inside it doesn't end it.
pub(super) fn span(p: &Paragraph, tag: &str) -> Option<(usize, usize)> {
    let mut start = None;
    let mut depth = 0usize;
    for (at, o) in p.objects_with_offsets() {
        match o {
            InlineObject::ControlStart { control } => {
                if start.is_none() && control.tag == tag {
                    start = Some(at);
                    depth = 0;
                } else if start.is_some() {
                    depth += 1;
                }
            }
            InlineObject::ControlEnd if start.is_some() => {
                if depth == 0 {
                    return start.map(|a| (a, at));
                }
                depth -= 1;
            }
            _ => {}
        }
    }
    None
}

/// The control whose start marker is at `at` in `p`.
pub(super) fn control_at_mut(p: &mut Paragraph, at: usize) -> Option<&mut ContentControl> {
    match p.object_at_mut(at) {
        Some(InlineObject::ControlStart { control }) => Some(control),
        _ => None,
    }
}

/// Replaces the content of the control spanning `a..b` (markers) with `text`; whether it changed.
pub(super) fn set_content(p: &mut Paragraph, (a, b): (usize, usize), text: &str) -> bool {
    let from = a + OBJ.len_utf8();
    if p.text.get(from..b) == Some(text) {
        return false;
    }
    let props = p.props_of_char(a).clone();
    if b > from && p.delete(from, b).is_err() {
        return false;
    }
    if !text.is_empty() && p.insert_text(from, text, &props).is_err() {
        return false;
    }
    p.touch();
    true
}

/// A question's text as the exercise reads it: the item control's content (empty while its
/// placeholder shows), without the points; `None` for a paragraph without an item control.
pub(super) fn question_text(p: &Paragraph) -> Option<String> {
    let (a, b) = span(p, TAG_ITEM)?;
    let showing = matches!(p.object_at(a), Some(InlineObject::ControlStart { control }) if control.showing_placeholder);
    if showing {
        return Some(String::new());
    }
    let t = p.text.get(a + OBJ.len_utf8()..b).unwrap_or_default();
    Some(t.chars().filter(|&c| c != OBJ).collect::<String>().trim().to_string())
}

/// Plain text of a problem's question paragraph, omitting its points and result format.
pub(super) fn problem_question_text(p: &Paragraph) -> Option<String> {
    let mut raw = p.text.clone();
    // The generated suffixes, the last one first so the earlier offsets stay valid.
    let mut cuts: Vec<(usize, usize)> = [TAG_POINTS, super::result_format::TAG].into_iter().filter_map(|tag| span(p, tag)).collect();
    cuts.sort_unstable();
    for (a, b) in cuts.into_iter().rev() {
        let end = (b + OBJ.len_utf8()).min(raw.len());
        if raw.is_char_boundary(a) && raw.is_char_boundary(end) && a <= end {
            raw.replace_range(a..end, "");
        }
    }
    let text = raw.chars().filter(|&c| c != OBJ).collect::<String>().trim().to_string();
    (!text.is_empty()).then_some(text)
}

/// One question of a quiz: its paragraph and the blocks of its answer.
#[derive(Debug, Clone)]
pub(super) struct Item {
    pub(super) question: usize,
    pub(super) answer: Option<(usize, usize)>,
    pub(super) settings: Answer,
}

/// The answer controls of the body: first and last top-level block, and the settings.
fn answers(s: &Session) -> Vec<(usize, usize, Answer)> {
    s.doc
        .control_ranges(StoryRef::Body)
        .into_iter()
        .filter(|r| r.control.tag == TAG_ANSWER)
        .filter_map(|r| Some((*r.start.path.0.first()? as usize, *r.end.path.0.first()? as usize, read_answer(&r.control))))
        .collect()
}

/// The questions of exercise `e` with their answers.
pub(super) fn items(s: &Session, layout: &Layout, e: usize) -> Vec<Item> {
    let Some(ex) = layout.exercises.get(e) else { return Vec::new() };
    let Some((from, to)) = ex.question_blocks else { return Vec::new() };
    let all = answers(s);
    let mut out: Vec<Item> = Vec::new();
    for i in from..=to {
        let Some(Block::Para(p)) = s.doc.body.get(i).map(|b| &**b) else { continue };
        // A true/false question's answer is inline in its own paragraph (true_false.rs).
        let question = is_question(p);
        let inline = if question { inline_answer(p) } else { None };
        if question && (inline.is_some() || !in_answer(&all, i)) {
            if out.len() >= MAX_QUESTIONS {
                break;
            }
            let answer = inline.is_some().then_some((i, i));
            out.push(Item { question: i, answer, settings: inline.unwrap_or_default() });
        } else if let Some((a, b, set)) = all.iter().find(|(a, _, _)| *a == i).cloned()
            && let Some(last) = out.last_mut()
            && last.answer.is_none()
        {
            last.answer = Some((a, b));
            last.settings = set;
        }
    }
    out
}

/// Whether `p` is a question's paragraph: in the Exercise Question style, or the title line
/// holding a quiz's only question (question_line.rs).
pub(super) fn is_question(p: &Paragraph) -> bool {
    p.props.style.as_deref() == Some(STYLE_QUESTION) || super::question_line::joined(p)
}

/// The settings of a question paragraph's inline answer (a true/false question's boxes on its
/// line), if it has one.
pub(super) fn inline_answer(p: &Paragraph) -> Option<Answer> {
    let (a, _) = super::true_false::answer_span(p)?;
    match p.object_at(a) {
        Some(InlineObject::ControlStart { control }) => Some(read_answer(control)),
        _ => None,
    }
}

fn in_answer(all: &[(usize, usize, Answer)], i: usize) -> bool {
    all.iter().any(|(a, b, _)| (*a..=*b).contains(&i))
}

/// The paragraphs of a new question: the question (the item control with `text` or its
/// placeholder, then the points) and its answer.
fn question_blocks(
    s: &mut Session,
    w: &super::Words,
    text: Option<&str>,
    set: &Answer,
    choices: &[(String, bool, Option<String>)],
    num: Option<NumRef>,
) -> Vec<Paragraph> {
    let comma = super::scores::comma(s);
    let mut item = inline(TAG_ITEM, w.questions, ControlLock::SdtLocked);
    item.placeholder_text = w.question.into();
    item.showing_placeholder = text.is_none();
    let mut q = para(STYLE_QUESTION, "", Vec::new(), 0, num);
    let props = CharProps::default();
    let _ = q.insert_object(0, InlineObject::ControlStart { control: Box::new(item) }, &props);
    let mut at = q.text.len();
    let _ = q.insert_text(at, text.unwrap_or(w.question), &props);
    at = q.text.len();
    let _ = q.insert_object(at, InlineObject::ControlEnd, &props);
    at = q.text.len();
    let mut pts_ctl = inline(TAG_POINTS, w.points, ControlLock::SdtContentLocked);
    write_points_ctl(&mut pts_ctl, set.points);
    let _ = q.insert_object(at, InlineObject::ControlStart { control: Box::new(pts_ctl) }, &props);
    let inner = q.text.len();
    let _ = q.insert_object(inner, InlineObject::ControlEnd, &props);
    set_points_content(&mut q, (at, inner), &points_text(set.points, w, comma));
    let mut answer = control(TAG_ANSWER, w.answer, ControlLock::SdtLocked);
    write_answer(&mut answer, set);
    if set.mode == Mode::Cloze {
        super::expr::convert_templates_in_para(&mut q);
        for object in &mut q.objects {
            if let InlineObject::ControlStart { control } = object
                && control.tag == super::expr::TAG_EXPR
            {
                control.tag = super::stem_items::TAG_BLANK.into();
            }
        }
    }
    let mut out = vec![q];
    if set.mode == Mode::Ordering {
        out.push(super::stem_items::ordering::answer_para(STYLE_ANSWER, answer, set.items.len(), 1));
        return out;
    }
    if set.mode == Mode::Matching {
        let count = 1;
        for row in 0..count {
            let mut p = para(STYLE_ANSWER, "", if row == 0 { vec![answer.clone()] } else { Vec::new() }, usize::from(row + 1 == count), None);
            let props = CharProps::default();
            let mut ctl = inline(super::stem_items::TAG_MATCH_ROW, "Matching", ControlLock::SdtContentLocked);
            ctl.title = row.to_string();
            let at = p.text.len().saturating_sub(if row + 1 == count { OBJ.len_utf8() } else { 0 });
            let _ = p.insert_object(at, InlineObject::ControlStart { control: Box::new(ctl) }, &props);
            let _ = p.insert_text(at + OBJ.len_utf8(), "…", &props);
            let _ = p.insert_object(at + OBJ.len_utf8() + "…".len(), InlineObject::ControlEnd, &props);
            out.push(p);
        }
        return out;
    }
    if set.choice {
        out.extend(build_choice_paras(s, answer, choices, 0));
    } else if set.mode == Mode::Calc {
        // The space for the working, then the result line, which closes the answer.
        let mut p = para(STYLE_ANSWER, "", vec![answer], 0, None);
        p.props.graph = Some(Arc::new(set.graph()));
        out.push(p);
        out.push(result_line_para(BLANK));
    } else {
        let mut p = para(STYLE_ANSWER, "", vec![answer], 1, None);
        p.props.graph = Some(Arc::new(set.graph()));
        out.push(p);
    }
    out
}

/// A calculation's result line: its generated text in a control that can't be edited or
/// deleted, then the end of the answer control.
fn result_line_para(text: &str) -> Paragraph {
    let mut p = line_para(1);
    let _ = set_content(&mut p, (0, OBJ.len_utf8()), text);
    p
}

/// An empty result line followed by `ends` control ends.
fn line_para(ends: usize) -> Paragraph {
    let props = CharProps::default();
    let mut p = para(STYLE_LINE, "", Vec::new(), ends, None);
    let _ = p.insert_object(0, InlineObject::ControlStart { control: Box::new(inline(TAG_LINE, "", ControlLock::SdtContentLocked)) }, &props);
    let _ = p.insert_object(OBJ.len_utf8(), InlineObject::ControlEnd, &props);
    p
}

/// A list for one question's options: A), B), C)…
fn add_choice_list(s: &mut Session) -> Result<u32, CmdError> {
    use wordcraft_doc::numbering::{ListKind, levels_for};
    let mut levels = levels_for(ListKind::UpperLetter);
    levels.truncate(1);
    if let Some(l) = levels.first_mut() {
        l.text = "%1)".into();
        l.indent = 36.0;
        l.hanging = 18.0;
        l.tab = None;
    }
    Arc::make_mut(&mut s.doc.numbering).try_add_levels(Some("Exercise options".into()), levels).map_err(|e| CmdError::Failed(e.to_string()))
}

/// A question given to `exercise.insert` or `exercise.addQuestion`: its text, its settings and
/// its options with the correct ones and optional diagnostic rationales.
struct NewQuestion {
    text: Option<String>,
    set: Answer,
    choices: Vec<(String, bool, Option<String>)>,
    /// A drawing's CAD source (`"drawing"`), or `None` for the starter drawing.
    drawing: Option<Value>,
}

/// A question as given: `mode` unless it names its own `"type"` (`open`, `choice`,
/// `trueFalse`, `calc`, `drawing`).
fn new_question(s: &Session, v: &Value, mode: Mode, true_false: bool) -> NewQuestion {
    let w = super::words(s);
    let ty = p::str(v, "type");
    let mode = ty.and_then(Mode::parse).unwrap_or(mode);
    let true_false = if ty.is_some() { ty == Some("trueFalse") } else { true_false };
    let is_tf = true_false || p::bool(v, "trueFalse") == Some(true);
    let mut set = Answer::of(mode);
    set.true_false = mode == Mode::Choice && is_tf;
    apply_settings(&mut set, v);
    let correct: Vec<usize> = correct_list(v);
    let rationales = v.get("rationales").and_then(Value::as_array);
    let mut choices: Vec<(String, bool, Option<String>)> = match v.get("choices").and_then(Value::as_array) {
        Some(a) => a
            .iter()
            .take(MAX_CHOICES)
            .enumerate()
            .map(|(idx, c)| {
                let (txt, obj_cor, obj_rat) = match c {
                    Value::Object(m) => (
                        m.get("text").and_then(Value::as_str).map(clip_text).unwrap_or_default(),
                        m.get("correct").and_then(Value::as_bool).unwrap_or(false),
                        m.get("rationale").and_then(Value::as_str).map(str::to_string),
                    ),
                    _ => (c.as_str().map(clip_text).unwrap_or_default(), false, None),
                };
                let rat = obj_rat.or_else(|| rationales.and_then(|r| r.get(idx)).and_then(Value::as_str).map(str::to_string));
                (txt, obj_cor, rat)
            })
            .collect(),
        None if is_tf => vec![(w.true_word.into(), false, None), (w.false_word.into(), false, None)],
        None => vec![(String::new(), false, None); 4],
    };
    for (k, c) in choices.iter_mut().enumerate() {
        if correct.contains(&k) {
            c.1 = true;
        }
        if c.2.is_none() {
            c.2 = rationales.and_then(|r| r.get(k)).and_then(Value::as_str).map(str::to_string);
        }
    }
    let text = match v {
        Value::String(t) => Some(t.clone()),
        _ => p::str(v, "text").map(str::to_string),
    }
    .map(|t| clip_text(&t))
    .filter(|t| !t.is_empty());
    let drawing = v.get("drawing").filter(|d| d.is_object() || d.is_string()).cloned();
    NewQuestion { text, set: set.sanitized(), choices, drawing }
}

/// An ordering question's items as stored: clipped as options are, empty ones left out, at
/// most `MAX_CHOICES`.
fn clip_items<'a>(items: impl Iterator<Item = &'a str>) -> Vec<String> {
    items.map(clip_text).filter(|t| !t.is_empty()).take(MAX_CHOICES).collect()
}

/// A question's text as stored: no control or object characters, at most `MAX_TEXT` characters.
fn clip_text(t: &str) -> String {
    t.chars().filter(|&c| !c.is_control() && c != OBJ).take(super::MAX_TEXT).collect::<String>().trim().to_string()
}

/// The correct options named by `correct`: 1-based numbers or letters (`"B"`), one or a list.
fn correct_list(v: &Value) -> Vec<usize> {
    let one = |c: &Value| -> Option<usize> {
        match c {
            Value::Number(n) => n.as_u64().filter(|&n| n >= 1).and_then(|n| usize::try_from(n - 1).ok()),
            Value::String(t) => {
                let t = t.trim().to_ascii_uppercase();
                let mut ch = t.chars();
                match (ch.next(), ch.next()) {
                    (Some(c), None) if c.is_ascii_uppercase() => Some(usize::from(c as u8 - b'A')),
                    _ => None,
                }
            }
            _ => None,
        }
    };
    match v.get("correct") {
        Some(Value::Array(a)) => a.iter().take(MAX_CHOICES).filter_map(one).collect(),
        Some(c) => one(c).into_iter().collect(),
        None => Vec::new(),
    }
}

/// `points`, `height` (cm), `grid`, `spacing` (mm), `tolerance`, `shuffleChoices` from `v` onto `set`.
fn apply_settings(set: &mut Answer, v: &Value) {
    match v.get("points") {
        Some(Value::Null) => set.points = None,
        Some(x) => {
            if let Some(n) = x.as_f64().or_else(|| x.as_str().and_then(|t| t.trim().replace(',', ".").parse().ok())) {
                set.points = Some(n);
            }
        }
        None => {}
    }
    match v.get("tolerance") {
        Some(Value::Null) => set.tolerance = None,
        Some(Value::String(s)) => set.tolerance = super::items_ext::sanitize_tolerance(Some(s)),
        _ => {}
    }
    if let Some(pairs) = v.get("pairs").and_then(Value::as_array) {
        set.pairs =
            pairs.iter().take(MAX_CHOICES).filter_map(|pair| Some((clip_text(pair.get(0)?.as_str()?), clip_text(pair.get(1)?.as_str()?)))).collect();
    }
    if let Some(items) = v.get("items").and_then(Value::as_array) {
        set.items = clip_items(items.iter().take(MAX_CHOICES.saturating_mul(4)).filter_map(Value::as_str));
    }
    if let Some(sh) = p::bool(v, "shuffleChoices") {
        set.shuffle_choices = sh;
    }
    if let Some(h) = p::f32(v, "height") {
        set.height = h;
    }
    if let Some(g) = p::bool(v, "grid") {
        set.grid = g;
    }
    if let Some(sp) = p::f32(v, "spacing") {
        set.spacing = sp;
    }
    // null: back to the default (solid, the graph paper's light blue).
    match v.get("gridStyle") {
        Some(Value::Null) => set.grid_style = None,
        Some(Value::String(st)) => set.grid_style = Some(st.clone()),
        _ => {}
    }
    match v.get("gridColor") {
        Some(Value::Null) => set.grid_color = None,
        Some(Value::String(c)) => {
            if let Some(c) = Rgb::parse(c) {
                set.grid_color = Some(c.hex());
            }
        }
        _ => {}
    }
}

/// `exercise.insert` with a quiz kind: title, optional statement, then each question with its
/// answer. Returns the blocks to insert, in order.
pub(super) fn exercise_blocks(s: &mut Session, v: &Value, kind_name: &str) -> Result<(Vec<Paragraph>, Vec<Option<Value>>), CmdError> {
    let kind = Kind::parse(kind_name)
        .ok_or_else(|| CmdError::Params("kind: problem, open, choice, trueFalse, calc, drawing, worked, cloze, matching or ordering".into()))?;
    let true_false = kind_name == "trueFalse";
    let mode = Mode::of_kind(kind_name);
    let w = super::words(s);
    // An empty title or text is none given: its placeholder shows.
    let title = p::str(v, "title").filter(|t| !t.trim().is_empty()).map(str::to_string);
    let text = p::str(v, "text").filter(|t| !t.trim().is_empty()).map(str::to_string);
    let mut questions: Vec<NewQuestion> = v
        .get("questions")
        .and_then(Value::as_array)
        .map(|a| a.iter().take(MAX_QUESTIONS).map(|q| new_question(s, q, mode, true_false)).collect())
        .unwrap_or_default();
    if questions.is_empty() {
        questions.push(new_question(s, &json!({}), mode, true_false));
    }
    let mut exercise = control(TAG_EXERCISE, w.exercise, ControlLock::SdtLocked);
    write_kind(&mut exercise, kind);
    super::breaks::write(&mut exercise, super::breaks::first(s));
    let (shown, _) = super::show::first(s);
    super::show::write(&mut exercise, shown);
    let mut title_ctl = control(super::TAG_TITLE, w.title_part, ControlLock::SdtLocked);
    if title.is_none() {
        title_ctl.placeholder_text = w.title.into();
        title_ctl.showing_placeholder = true;
    }
    let mut blocks = vec![para(super::STYLE_TITLE, title.as_deref().unwrap_or(w.title), vec![exercise, title_ctl], 1, None)];
    // The statement only when asked for (a text, or `"statement": true` for its placeholder).
    if text.is_some() || p::bool(v, "statement") == Some(true) {
        let mut st = control(super::TAG_TEXT, w.statement, ControlLock::SdtLocked);
        if text.is_none() {
            st.placeholder_text = w.text.into();
            st.showing_placeholder = true;
        }
        blocks.push(para("Normal", text.as_deref().unwrap_or(w.text), vec![st], 1, None));
    }
    let list = super::add_question_list(s)?;
    let lone = questions.len() == 1;
    let n = questions.len();
    for (k, q) in questions.iter().enumerate() {
        let num = Some(NumRef { num: if lone { 0 } else { list }, level: 0 });
        let mut new = question_blocks(s, w, q.text.as_deref(), &q.set, &q.choices, num);
        if k == 0
            && let Some(first) = new.first_mut()
        {
            let _ = first.insert_object(
                0,
                InlineObject::ControlStart { control: Box::new(control(TAG_QUESTIONS, w.questions, ControlLock::SdtLocked)) },
                &CharProps::default(),
            );
        }
        if k + 1 == n
            && let Some(last) = new.last_mut()
        {
            // The questions and the exercise close on the last answer.
            for _ in 0..2 {
                let end = last.text.len();
                let _ = last.insert_object(end, InlineObject::ControlEnd, &CharProps::default());
            }
        }
        blocks.extend(new);
    }
    let drawings = questions.into_iter().filter(|q| q.set.mode == Mode::Drawing).map(|q| q.drawing).collect();
    Ok((blocks, drawings))
}

/// `exercise.addQuestion` in a quiz: a question and its answer after the last answer.
pub(super) fn add_question(s: &mut Session, ex: usize, v: &Value) -> CmdResult {
    let layout = scan(s);
    let e = layout.exercises.get(ex).ok_or_else(|| CmdError::Failed("exercise vanished".into()))?;
    let (_, last) = e.question_blocks.ok_or_else(|| CmdError::Failed("the exercise has no questions part".into()))?;
    let its = items(s, &layout, ex);
    if its.len() >= MAX_QUESTIONS {
        return Err(CmdError::Failed(format!("an exercise holds at most {MAX_QUESTIONS} questions")));
    }
    // A new question is like the last one (its kind of answer, points, space).
    let like = its.last().map(|i| i.settings.clone()).unwrap_or_else(|| Answer::of(if e.kind == Kind::Choice { Mode::Choice } else { Mode::Open }));
    // Of another mode, the question takes that mode's space, not the last one's.
    let other = p::str(v, "type").and_then(Mode::parse).is_some_and(|m| m != like.mode);
    let mut base = if other {
        json!({"points": like.points})
    } else {
        json!({"points": like.points, "height": like.height, "grid": like.grid, "spacing": like.spacing, "gridStyle": like.grid_style, "gridColor": like.grid_color, "shuffleChoices": like.shuffle_choices, "tolerance": like.tolerance})
    };
    if let (Some(b), Some(o)) = (base.as_object_mut(), v.as_object()) {
        for (k, x) in o {
            b.insert(k.clone(), x.clone());
        }
    }
    let q = new_question(s, &base, like.mode, false);
    let w = super::words(s);
    // Nested as a problem's questions are: `level`, or `sub` for one below the last question.
    let last_level = e.questions.last().map_or(0, |q| q.level);
    let level = match (p::u64(v, "level"), p::bool(v, "sub")) {
        (Some(l), _) => l.min(u64::from(super::MAX_LEVEL)) as u8,
        (None, Some(true)) => (last_level + 1).min(super::MAX_LEVEL),
        _ => 0,
    };
    // A lone question has no list yet (`update` gives both one): the level is kept for it.
    let num = match (super::e_list(s, last), level) {
        (Some(num), _) => Some(NumRef { num, level }),
        (None, 0) => None,
        (None, _) => Some(NumRef { num: 0, level }),
    };
    let new = question_blocks(s, w, q.text.as_deref(), &q.set, &q.choices, num);
    // The questions control's end (and the exercise's) move from the last paragraph to the new
    // last one: as many end markers as the old last paragraph ends with past its own controls.
    // From the questions control's end on (the exercise's follows it, unless a note put outside
    // the questions closes the exercise; a subdocument's may follow that): never the end of the
    // last answer, which a paragraph of options closes before them.
    let from_questions = super::questions_ends(s, last);
    let block = s.doc.body.get_mut(last).ok_or_else(|| CmdError::Failed("no questions".into()))?;
    let Block::Para(prev) = Arc::make_mut(block) else { return Err(CmdError::Failed("the questions end in a table".into())) };
    let mut moved = 0;
    for _ in 0..from_questions.unwrap_or(2) {
        // Only ends of controls that opened before this paragraph: the questions and the exercise.
        if from_questions.is_some() || trailing_outer_ends(prev) > 0 {
            super::take_last_end(prev)?;
            moved += 1;
        }
    }
    let n = new.len();
    for (k, mut p) in new.into_iter().enumerate() {
        if k + 1 == n {
            for _ in 0..moved {
                let end = p.text.len();
                let _ = p.insert_object(end, InlineObject::ControlEnd, &CharProps::default());
            }
        }
        s.doc.body.insert(last + 1 + k, para_block(p));
    }
    s.touch();
    if q.set.mode == Mode::Drawing {
        add_drawings(s, ex, &[q.drawing])?;
    }
    // The caret in the new question's placeholder.
    s.sel = crate::Selection::caret(wordcraft_doc::Pos::new(StoryRef::Body, super::body_path(last + 1), OBJ.len_utf8()));
    super::update(s);
    s.clamp_selection();
    super::super::sel_result(s)
}

/// The solution's CAD drawing put in each new drawing question of exercise `ex` (the given
/// source, or the starter drawing), fitted to the height of its space. `drawings` are the new
/// drawing questions' sources, the last ones of the exercise, in order.
pub(super) fn add_drawings(s: &mut Session, ex: usize, drawings: &[Option<Value>]) -> Result<(), CmdError> {
    if drawings.is_empty() {
        return Ok(());
    }
    let layout = scan(s);
    let its: Vec<Item> = items(s, &layout, ex).into_iter().filter(|i| i.settings.mode == Mode::Drawing).collect();
    let first = its.len().saturating_sub(drawings.len());
    for (it, src) in its.iter().skip(first).zip(drawings) {
        let Some((a, _)) = it.answer else { continue };
        // In the space, after the answer control's start.
        s.sel = crate::Selection::caret(wordcraft_doc::Pos::new(StoryRef::Body, super::body_path(a), OBJ.len_utf8()));
        let v = match src {
            Some(d) => json!({"drawing": d}),
            None => json!({}),
        };
        super::super::cad::insert(s, &v)?;
        // A little less than the space, so the drawing stays inside it.
        let height = f64::from(it.settings.height) * 10.0 * 0.9;
        let _ = super::super::cad::scale(s, &json!({"fit": {"height": height}}));
    }
    Ok(())
}

/// End markers at the end of `p` that close controls opened in an earlier paragraph.
pub(super) fn trailing_outer_ends(p: &Paragraph) -> usize {
    // A title line holding the question opens the exercise and its questions part itself (and,
    // in a master document, the subdocument the exercise is): their ends are what it closes
    // last, as a question paragraph's are.
    let joined = super::question_line::joined(p);
    let mut open: Vec<bool> = Vec::new();
    let mut outer = 0usize;
    for (_, o) in p.objects_with_offsets() {
        match o {
            InlineObject::ControlStart { control } => {
                open.push(joined && (control.tag == TAG_EXERCISE || control.tag == TAG_QUESTIONS || control.tag.starts_with(super::SUBDOC_TAG)));
            }
            InlineObject::ControlEnd => match open.pop() {
                Some(false) => {}
                Some(true) | None => outer += 1,
            },
            _ => {}
        }
    }
    // Only those at the very end count (they are what the paragraph closes last).
    let tail = p.text.chars().rev().take_while(|&c| c == OBJ).count();
    outer.min(tail)
}

/// Everything a quiz shows brought in line with its settings: the points after each question,
/// the space of each open answer, the boxes of each option, the answers shown or hidden, a lone
/// question without its letter. Whether anything changed.
pub(super) fn update(s: &mut Session) -> bool {
    // True/false questions: their boxes on the statement's line, a header over each battery.
    let mut changed = super::true_false::restructure(s);
    let layout = scan(s);
    let w = super::doc_words(s);
    let comma = super::scores::comma(s);
    for (e, ex) in layout.exercises.iter().enumerate() {
        let its = items(s, &layout, e);
        if its.is_empty() {
            continue;
        }
        if !(ex.kind.quiz() || its.iter().any(|i| i.answer.is_some())) {
            // Problem exercises: keep any inline `TAG_POINTS` suffixes localised.
            for it in &its {
                let Some(block) = s.doc.body.get_mut(it.question) else { continue };
                let Block::Para(p) = &**block else { continue };
                let Some(pts) = problem_para_points(p) else { continue };
                let text = points_text(Some(pts), w, comma);
                if span(p, TAG_POINTS).is_some_and(|sp| !points_shown(p, sp, &text)) {
                    let Block::Para(p) = Arc::make_mut(block) else { continue };
                    if let Some(sp) = span(p, TAG_POINTS) {
                        changed |= set_points_content(p, sp, &text);
                    }
                }
            }
            continue;
        }
        let shown = ex.show.solution;
        // Letters: none for a lone question; the exercise's list for several.
        let lone = its.len() == 1;
        let list = if lone {
            None
        } else {
            let found = its.iter().find_map(|i| {
                s.doc.body.get(i.question).and_then(|b| b.as_para()).and_then(|p| p.props.numbering).map(|n| n.num).filter(|&n| n != 0)
            });
            match found {
                Some(n) => Some(n),
                None => super::add_question_list(s).ok(),
            }
        };
        for (q_idx, it) in its.iter().enumerate() {
            if let Some(block) = s.doc.body.get_mut(it.question) {
                let want_num = if lone { Some(NumRef { num: 0, level: 0 }) } else { None };
                let Block::Para(p) = &**block else { continue };
                let cur = p.props.numbering;
                // A title line holding the question keeps the title's number.
                let new_num = if super::question_line::joined(p) {
                    None
                } else {
                    match (want_num, cur, list) {
                        (Some(w0), c, _) if c != Some(w0) => Some(Some(w0)),
                        (None, Some(c), Some(l)) if c.num == 0 => Some(Some(NumRef { num: l, level: c.level })),
                        (None, None, Some(l)) => Some(Some(NumRef { num: l, level: 0 })),
                        _ => None,
                    }
                };
                let text = points_text(it.settings.points, w, comma);
                let needs_points = span(p, TAG_POINTS).is_some_and(|sp| !points_shown(p, sp, &text));
                if new_num.is_some() || needs_points {
                    let Block::Para(p) = Arc::make_mut(block) else { continue };
                    if let Some(n) = new_num {
                        p.props.numbering = n;
                    }
                    if let Some(sp) = span(p, TAG_POINTS) {
                        set_points_content(p, sp, &text);
                    }
                    p.touch();
                    changed = true;
                }
            }
            let Some((a, b)) = it.answer else { continue };
            if it.settings.mode == Mode::Ordering {
                changed |= super::stem_items::ordering::update(s, (a, b), &it.settings.items, &ex.data, (e, q_idx), shown);
                continue;
            }
            if it.settings.mode == Mode::Matching {
                changed |= super::stem_items::update_matching(
                    s,
                    (a, b),
                    &it.settings.pairs,
                    e,
                    q_idx,
                    ex.data.active,
                    ex.data.variants.get(ex.data.active).map_or("A", String::as_str),
                    shown,
                );
                continue;
            }
            if it.settings.mode == Mode::Choice {
                let v_idx = ex.data.active;
                let v_first = ex.data.variants.first().map_or("A", String::as_str);
                let v_name = ex.data.variants.get(v_idx).map_or("A", String::as_str);
                changed |= super::items_ext::reorder_choices_for_variant(
                    s,
                    (a, b),
                    e,
                    q_idx,
                    v_name,
                    v_idx,
                    v_first,
                    it.settings.shuffle_choices,
                    STYLE_CHOICE,
                    TAG_ANSWER,
                    TAG_BOX,
                    span,
                    outer_ends_after_answer,
                );
            }
            for i in a..=b {
                let width = text_width_at(s, i);
                let ew = super::exercise_words(s, &layout, e);
                let Some(block) = s.doc.body.get_mut(i) else { continue };
                changed |= match it.settings.mode {
                    Mode::Choice => choice_para(block, shown) | super::true_false::sync(block, shown, width, ew),
                    // The result line is filled in by `result_lines`, once calculated.
                    Mode::Calc if matches!(&**block, Block::Para(p) if span(p, TAG_LINE).is_some()) => false,
                    _ => open_para(block, &it.settings, i == a, shown || matches!(it.settings.mode, Mode::Worked | Mode::Cloze)),
                };
            }
            if it.settings.mode == Mode::Calc {
                changed |= mark_result(s, (a, b), u32::try_from(q_idx + 1).unwrap_or(u32::MAX));
            }
        }
    }
    if changed {
        s.touch();
        s.clamp_selection();
    }
    changed
}

/// Mark the final calculation as the answer to question `n`.
fn mark_result(s: &mut Session, (a, b): (usize, usize), n: u32) -> bool {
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
pub(super) fn line_text(found: Option<&str>, shown: bool, tolerance: Option<&str>, calc_opts: &strix_calc::Options) -> String {
    let Some(found) = found.map(str::trim).filter(|f| !f.is_empty()) else { return BLANK.to_string() };
    if shown {
        let mut out = found.to_string();
        if let Some(tol) = tolerance
            && let Some(suf) = super::items_ext::tolerance_suffix(found, tol, calc_opts, result_unit)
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
pub(super) fn result_lines(s: &mut Session, layout: &Layout, answers: &std::collections::HashMap<(usize, u32), Vec<String>>) -> bool {
    let base_opts = super::super::calc::options_now(s);
    let mut changed = false;
    // From the end, so lines added or removed leave the blocks before them where they were.
    for (e, ex) in layout.exercises.iter().enumerate().rev() {
        let mut ex_opts = base_opts;
        ex.data.calc.apply_to(&mut ex_opts);
        let label = format!("{}{}", super::exercise_words(s, layout, e).answer, LABEL_SEP.trim_end());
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
const LINE_PITCH_PT: f32 = 10.0 * PT_PER_MM;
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
pub(super) fn text_width_at(s: &Session, i: usize) -> f32 {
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
        && let Some(suf) = super::items_ext::tolerance_suffix(found, tol, calc_opts, result_unit)
    {
        unit.push_str(&suf);
    }
    (format!("{} =", value_name.trim()), number, unit)
}

/// A result line's text as commands report it (`A = 15 cm²`, `A = ______ cm²` with the blank),
/// without its label and tabs; a line made before they had them is read as it is.
pub(super) fn line_value(content: &str) -> String {
    let fields: Vec<&str> = content.split('\t').collect();
    if let [_, _, name, number, unit, ..] = fields.as_slice() {
        let number = if number.trim().is_empty() { BLANK } else { number.trim() };
        return [name.trim(), number, unit.trim()].iter().filter(|f| !f.is_empty()).copied().collect::<Vec<_>>().join(" ");
    }
    content.split_once(LABEL_SEP).map_or(content, |(_, v)| v).to_string()
}

/// The result lines of answer `(a, b)`, as [`line_value`] reads them.
pub(super) fn line_values(s: &Session, (a, b): (usize, usize)) -> Vec<String> {
    (a..=b)
        .filter_map(|i| {
            let p = s.doc.body.get(i)?.as_para()?;
            let (x, y) = span(p, TAG_LINE)?;
            p.text.get(x + OBJ.len_utf8()..y).map(line_value)
        })
        .collect()
}

/// One paragraph of an open answer: the first holds the space (its graph paper as the settings
/// say), the text is hidden while the answers are; whether it changed.
fn open_para(block: &mut Arc<Block>, set: &Answer, first: bool, shown: bool) -> bool {
    let Block::Para(p) = &**block else { return false };
    let graph = (first && set.mode != Mode::Cloze).then(|| Arc::new(set.graph()));
    let want_hidden = (!shown).then_some(true);
    let same_graph = p.props.graph.as_deref() == graph.as_deref();
    let same_hidden = p.runs.iter().all(|r| r.props.hidden == want_hidden) && p.mark.hidden.is_none();
    if same_graph && same_hidden {
        return false;
    }
    let Block::Para(p) = Arc::make_mut(block) else { return false };
    p.props.graph = graph;
    for r in &mut p.runs {
        r.props.hidden = want_hidden;
    }
    // The mark stays: the space keeps its height with its answer hidden.
    p.mark.hidden = None;
    p.touch();
    true
}

/// One option: a check box at its start, ticked when it is correct and the answers show. A box
/// ticked or cleared by hand while they show marks the option correct or not.
fn choice_para(block: &mut Arc<Block>, shown: bool) -> bool {
    let Block::Para(p) = &**block else { return false };
    if p.props.style.as_deref() != Some(STYLE_CHOICE) {
        return false;
    }
    // After the answer control's start (on the first option).
    let mut lead = 0;
    for (at, o) in p.objects_with_offsets() {
        if at != lead || !matches!(o, InlineObject::ControlStart { control } if control.tag != TAG_BOX) {
            break;
        }
        lead = at + OBJ.len_utf8();
    }
    let Some((a, b)) = span(p, TAG_BOX) else {
        // An option without a box (a new one made with Enter): it gets one, empty.
        let Block::Para(p) = Arc::make_mut(block) else { return false };
        let props = p.props_of_char(lead).clone();
        if p.insert_object(lead, InlineObject::ControlStart { control: Box::new(check_box(false, false)) }, &props).is_err() {
            return false;
        }
        let _ = p.insert_text(lead + OBJ.len_utf8(), &UNCHECKED.to_string(), &props);
        let end = lead + OBJ.len_utf8() + UNCHECKED.len_utf8();
        let _ = p.insert_object(end, InlineObject::ControlEnd, &props);
        if !p.text.get(end + OBJ.len_utf8()..).is_some_and(|t| t.starts_with(' ')) {
            let _ = p.insert_text(end + OBJ.len_utf8(), " ", &props);
        }
        p.touch();
        return true;
    };
    let Some(InlineObject::ControlStart { control }) = p.object_at(a) else { return false };
    let checked = matches!(control.kind, ControlKind::CheckBox { checked: true, .. });
    let correct = is_correct(control);
    let was_shown = control.extra.iter().any(|x| x == SHOWN_EL);
    let rationale = super::items_ext::read_rationale(control);
    // Shown since the last update: the box is the truth (a click on it changes the answer);
    // just shown again, the mark; hidden: always empty.
    let correct_now = if shown && was_shown { checked } else { correct };
    let checked_now = shown && correct_now;
    let symbol = if checked_now { CHECKED } else { UNCHECKED }.to_string();
    let box_same =
        correct_now == correct && checked_now == checked && was_shown == shown && p.text.get(a + OBJ.len_utf8()..b) == Some(symbol.as_str());
    let rat_same = match (span(p, super::items_ext::TAG_RATIONALE), rationale.as_deref()) {
        (None, None) => true,
        (Some((ra, rb)), Some(r)) => {
            let want = format!(" — {r}");
            p.text.get(ra + OBJ.len_utf8()..rb) == Some(want.as_str()) && p.props_of_char(ra + OBJ.len_utf8()).hidden == (!shown).then_some(true)
        }
        _ => false,
    };
    if box_same && rat_same {
        return false;
    }
    let Block::Para(p) = Arc::make_mut(block) else { return false };
    let mut touched = false;
    if !box_same {
        if let Some(c) = control_at_mut(p, a) {
            c.extra.retain(|x| x != CORRECT_EL && x != SHOWN_EL);
            if correct_now {
                c.extra.push(CORRECT_EL.into());
            }
            if shown {
                c.extra.push(SHOWN_EL.into());
            }
            if let ControlKind::CheckBox { checked, .. } = &mut c.kind {
                *checked = checked_now;
            }
        }
        set_content(p, (a, b), &symbol);
        touched = true;
    }
    touched |= super::items_ext::sync_rationale_para(p, rationale.as_deref(), shown, span, trailing_outer_ends);
    if touched {
        p.touch();
    }
    touched
}

/// The text of an option, without its box or diagnostic rationale.
pub(super) fn choice_text(p: &Paragraph) -> String {
    let after = span(p, TAG_BOX).map_or(0, |(_, b)| b + OBJ.len_utf8());
    let end = span(p, super::items_ext::TAG_RATIONALE).map_or(p.text.len(), |(ra, _)| ra);
    if end <= after {
        return String::new();
    }
    p.text.get(after..end).unwrap_or_default().chars().filter(|&c| c != OBJ).collect::<String>().trim().to_string()
}

/// The options of an answer with whether each is correct.
pub(super) fn choices(s: &Session, (a, b): (usize, usize)) -> Vec<(String, bool)> {
    if let Some(cs) = super::true_false::choices(s, (a, b)) {
        return cs;
    }
    (a..=b)
        .filter_map(|i| s.doc.body.get(i).and_then(|b| b.as_para()))
        .filter(|p| p.props.style.as_deref() == Some(STYLE_CHOICE))
        .take(MAX_CHOICES)
        .map(|p| {
            let correct = span(p, TAG_BOX)
                .is_some_and(|(at, _)| matches!(p.object_at(at), Some(InlineObject::ControlStart { control }) if is_correct(control)));
            (choice_text(p), correct)
        })
        .collect()
}

/// The options' texts in the order the teacher wrote them (`strix:choiceIdx`), not the order
/// the active variant shows them in when they are shuffled.
fn canonical_choice_texts(s: &Session, (a, b): (usize, usize)) -> Vec<String> {
    if let Some(cs) = super::true_false::choices(s, (a, b)) {
        return cs.into_iter().map(|(t, _)| t).collect();
    }
    let mut found: Vec<(usize, String)> = (a..=b)
        .filter_map(|i| s.doc.body.get(i).and_then(|b| b.as_para()))
        .filter(|p| p.props.style.as_deref() == Some(STYLE_CHOICE))
        .take(MAX_CHOICES)
        .enumerate()
        .map(|(shown, p)| {
            let idx = span(p, TAG_BOX).and_then(|(at, _)| match p.object_at(at) {
                Some(InlineObject::ControlStart { control }) => super::items_ext::read_choice_idx(control),
                _ => None,
            });
            (idx.unwrap_or(shown), choice_text(p))
        })
        .collect();
    found.sort_by_key(|(idx, _)| *idx);
    found.into_iter().map(|(_, t)| t).collect()
}

/// The optional teacher diagnostic rationale stored on each option in `(a, b)`.
pub(super) fn rationales_of(s: &Session, (a, b): (usize, usize)) -> Vec<Option<String>> {
    if let Some(rs) = super::true_false::rationales(s, (a, b)) {
        return rs;
    }
    (a..=b)
        .filter_map(|i| s.doc.body.get(i).and_then(|b| b.as_para()))
        .filter(|p| p.props.style.as_deref() == Some(STYLE_CHOICE))
        .take(MAX_CHOICES)
        .map(|p| {
            span(p, TAG_BOX).and_then(|(at, _)| match p.object_at(at) {
                Some(InlineObject::ControlStart { control }) => super::items_ext::read_rationale(control),
                _ => None,
            })
        })
        .collect()
}

fn letter(k: usize) -> String {
    super::letter(k).to_ascii_uppercase()
}

/// The correct options of a multiple choice answer `r` by their letters (`A`, `C`); a true/false
/// question's by the initials its header shows in the exercise's language (`V`/`F`, `T`/`F`,
/// `W`/`F`).
pub(super) fn correct_letters(s: &Session, r: (usize, usize), true_false: bool, w: &super::words::Words) -> Vec<String> {
    let tf = true_false || super::true_false::choices(s, r).is_some();
    choices(s, r)
        .iter()
        .enumerate()
        .filter(|(_, c)| c.1)
        .map(|(j, _)| if tf { super::true_false::column_letter(w, j).unwrap_or_else(|| letter(j)) } else { letter(j) })
        .collect()
}

/// The exercise's maximum points: its questions' added up (`None` when none has points).
pub(crate) fn total(s: &Session, layout: &Layout, e: usize) -> Option<f64> {
    let ex = layout.exercises.get(e)?;
    let its = items(s, layout, e);
    let pts: Vec<f64> = if ex.kind.quiz() || its.iter().any(|i| i.answer.is_some()) {
        its.iter().filter(|i| i.settings.mode != Mode::Worked).filter_map(|i| i.settings.points).collect()
    } else if ex.no_questions {
        Vec::new()
    } else {
        its.iter().filter_map(|i| s.doc.body.get(i.question)?.as_para().and_then(problem_para_points)).collect()
    };
    (!pts.is_empty()).then(|| pts.iter().sum()).filter(|v: &f64| v.is_finite())
}

/// A quiz question's answer, by its kind, for the parts that list the answers (the results
/// summary, the results table, the teacher key's synoptic table), each writing it its own way.
pub(super) enum QuizAnswer<'a> {
    /// A multiple choice's correct options (`A, C`, a true/false's column `V`); empty when none is.
    Letters(String),
    /// A calculation's results, as the result equations give them (possibly none).
    Results(&'a [String]),
    /// A text to complete: its hidden words, in order (possibly none).
    Words(Vec<String>),
    /// The rows' letters in the right order.
    Ordering(String),
    /// An open answer.
    Open,
    /// Nothing to give: a multiple choice without its answer, a drawing, a worked answer, a
    /// matching, an ordering without rows.
    None,
}

/// The answer of question `k` (`item`) of exercise `e`; `answers` are the results by exercise and
/// question ([`super::answers_now`]).
pub(super) fn quiz_answer<'a>(
    s: &Session,
    layout: &Layout,
    e: usize,
    k: usize,
    item: &Item,
    answers: &'a std::collections::HashMap<(usize, u32), Vec<String>>,
) -> QuizAnswer<'a> {
    match item.settings.mode {
        Mode::Choice => match item.answer {
            Some(r) => QuizAnswer::Letters(correct_letters(s, r, item.settings.true_false, super::exercise_words(s, layout, e)).join(", ")),
            None => QuizAnswer::None,
        },
        Mode::Calc => {
            let n = u32::try_from(k + 1).unwrap_or(u32::MAX);
            QuizAnswer::Results(answers.get(&(e, n)).map(Vec::as_slice).unwrap_or_default())
        }
        Mode::Open => QuizAnswer::Open,
        Mode::Cloze => QuizAnswer::Words(hidden_words(s, (item.question, item.answer.map_or(item.question, |(_, b)| b)))),
        Mode::Ordering => layout
            .exercises
            .get(e)
            .and_then(|x| super::stem_items::ordering::summary(&item.settings.items, &x.data, e, k))
            .map_or(QuizAnswer::None, QuizAnswer::Ordering),
        Mode::Drawing | Mode::Worked | Mode::Matching => QuizAnswer::None,
    }
}

/// What a quiz gives the results summary: for each multiple-choice question, its letter and the
/// correct options (`b) A, C`, a true/false's column `V`); for each calculation, its result
/// (`c) A = 15 cm²`, from `answers`, or `none` when it has none); an open answer says it is one
/// (`d) domanda a risposta aperta`), also in a quiz of open answers alone, so that none is
/// forgotten when correcting; a text to complete, its hidden words; drawings give nothing.
pub(super) fn summary_lines(
    s: &Session,
    layout: &Layout,
    e: usize,
    answers: &std::collections::HashMap<(usize, u32), Vec<String>>,
    none: &str,
) -> Vec<(String, Vec<String>)> {
    let its = items(s, layout, e);
    let w = super::exercise_words(s, layout, e);
    let labels: Vec<String> = layout.exercises.get(e).map(|x| x.questions.iter().map(|q| q.label.clone()).collect()).unwrap_or_default();
    let lone = its.len() == 1;
    its.iter()
        .enumerate()
        .filter_map(|(k, it)| {
            let mut equations = Vec::new();
            let shown = match quiz_answer(s, layout, e, k, it, answers) {
                QuizAnswer::Letters(right) if right.is_empty() => "—".to_string(),
                QuizAnswer::Letters(right) => right,
                QuizAnswer::Results([]) => none.to_string(),
                // Written as equations (subscripts, upright units), like the calculations.
                QuizAnswer::Results(v) if super::summary_math(v) => {
                    equations = v.to_vec();
                    String::new()
                }
                QuizAnswer::Results(v) => v.join("; "),
                QuizAnswer::Open => w.open_answer.to_string(),
                // A text to complete: its hidden words.
                QuizAnswer::Words(words) if words.is_empty() => return None,
                QuizAnswer::Words(words) => words.join(", "),
                // The rows' letters in the right order.
                QuizAnswer::Ordering(order) => order,
                QuizAnswer::None => return None,
            };
            let label = labels.get(k).cloned().unwrap_or_default();
            let text = match (lone, shown.is_empty()) {
                (true, _) => shown,
                (false, true) => format!("{label} "),
                (false, false) => format!("{label} {shown}"),
            };
            Some((text, equations))
        })
        .collect()
}

/// The words hidden in the blocks `a..=b` (a text to complete), in order.
pub(super) fn hidden_words(s: &Session, (a, b): (usize, usize)) -> Vec<String> {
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

/// A hash of what the quiz parts show, so [`super::update`] runs when a box is clicked or a
/// setting changes.
pub(super) fn fingerprint(s: &Session) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    for r in s.doc.control_ranges(StoryRef::Body) {
        if r.control.tag == TAG_BOX {
            (
                matches!(r.control.kind, ControlKind::CheckBox { checked: true, .. }),
                is_correct(&r.control),
                super::items_ext::read_choice_idx(&r.control),
                super::items_ext::read_rationale(&r.control),
                &r.start.path.0,
            )
                .hash(&mut h);
        } else if r.control.tag == super::result_format::TAG {
            (&r.start.path.0, &r.control.extra).hash(&mut h);
        } else if r.control.tag == TAG_ANSWER {
            let a = read_answer(&r.control);
            (
                a.mode,
                a.true_false,
                a.shuffle_choices,
                &a.tolerance,
                a.points.map(f64::to_bits),
                a.height.to_bits(),
                a.grid,
                a.spacing.to_bits(),
                &r.start.path.0,
                &r.end.path.0,
            )
                .hash(&mut h);
            (&a.grid_style, &a.grid_color).hash(&mut h);
        } else if r.control.tag == TAG_POINTS {
            (read_points_ctl(&r.control).map(f64::to_bits), &r.start.path.0).hash(&mut h);
        }
    }
    h.finish()
}

fn is_tf_choices(cs: &[(String, bool)]) -> bool {
    cs.len() == 2
        && super::words::ALL_WORDS.iter().any(|w| {
            cs[0].0.eq_ignore_ascii_case(w.true_word) && cs[1].0.eq_ignore_ascii_case(w.false_word)
                || cs[0].0.eq_ignore_ascii_case(w.false_word) && cs[1].0.eq_ignore_ascii_case(w.true_word)
        })
}

/// The questions of an exercise as `exercise.questions` reports them.
fn state(s: &Session, e: usize) -> Value {
    let layout = scan(s);
    let Some(ex) = layout.exercises.get(e) else { return Value::Null };
    let its = items(s, &layout, e);
    // The question the caret is in (1-based), for the pane to open.
    let current = (super::exercise_at_caret(s) == Some(e)).then(|| question_at_caret(s, &layout, e)).flatten().map(|q| q + 1);
    let mut calc_answers: std::collections::HashMap<u32, String> = Default::default();
    if !ex.kind.quiz() || its.iter().any(|it| it.settings.mode == Mode::Calc) {
        // Each question's last result.
        calc_answers = super::answers_now(s, &layout, &super::super::calc::options_now(s))
            .into_iter()
            .filter(|((x, _), _)| *x == e)
            .filter_map(|((_, qn), v)| Some((qn, v.into_iter().last()?)))
            .collect();
    }
    if !(ex.kind.quiz() || its.iter().any(|i| i.answer.is_some())) {
        let list: Vec<Value> = if ex.no_questions {
            Vec::new()
        } else {
            its.iter()
                .enumerate()
                .map(|(k, it)| {
                    let p = s.doc.body.get(it.question).and_then(|b| b.as_para());
                    let text = p.and_then(problem_question_text).unwrap_or_default();
                    let pts = p.and_then(problem_para_points);
                    let label = ex.questions.get(k).map(|q| q.label.clone()).unwrap_or_default();
                    json!({
                        "label": label,
                        "text": text,
                        "type": "problem",
                        "resultFormat": p.and_then(super::result_format::read),
                        "result": calc_answers.get(&u32::try_from(k + 1).unwrap_or(u32::MAX)),
                        "points": pts,
                    })
                })
                .collect()
        };
        return json!({"exercise": e + 1, "kind": ex.kind.name(), "questions": list, "total": total(s, &layout, e), "current": current});
    }
    let lone = its.len() == 1;
    let list: Vec<Value> = its
        .iter()
        .enumerate()
        .map(|(k, it)| {
            let p = s.doc.body.get(it.question).and_then(|b| b.as_para());
            let text = p.and_then(question_text).or_else(|| p.map(super::plain)).unwrap_or_default();
            let label = if lone { String::new() } else { ex.questions.get(k).map(|q| q.label.clone()).unwrap_or_default() };
            let mut v = json!({
                "label": label,
                "text": text,
                "type": it.settings.mode.name(),
                "points": it.settings.points,
            });
            if let Some(o) = v.as_object_mut() {
                if it.settings.choice {
                    let cs = it.answer.map(|r| choices(s, r)).unwrap_or_default();
                    let rats = it.answer.map(|r| rationales_of(s, r)).unwrap_or_default();
                    o.insert("trueFalse".into(), json!(it.settings.true_false || is_tf_choices(&cs)));
                    // Answered on the statement's line: no shuffling, no notes per option (True
                    // and False written as options of their own have both).
                    o.insert("inline".into(), json!(it.settings.true_false));
                    o.insert("shuffleChoices".into(), json!(it.settings.shuffle_choices));
                    o.insert("choices".into(), json!(cs.iter().map(|c| c.0.clone()).collect::<Vec<_>>()));
                    o.insert("rationales".into(), json!(rats));
                    o.insert("correct".into(), json!(cs.iter().enumerate().filter(|c| c.1.1).map(|(j, _)| letter(j)).collect::<Vec<_>>()));
                } else {
                    if it.settings.mode == Mode::Calc {
                        let lines = it.answer.map(|r| line_values(s, r)).unwrap_or_default();
                        let qn = u32::try_from(k + 1).unwrap_or(u32::MAX);
                        o.insert("line".into(), json!(lines.first()));
                        o.insert("lines".into(), json!(lines));
                        o.insert("result".into(), json!(calc_answers.get(&qn)));
                        o.insert("resultFormat".into(), json!(p.and_then(super::result_format::read)));
                        o.insert("tolerance".into(), json!(it.settings.tolerance));
                        o.insert("expected".into(), json!(it.settings.expected));
                        if let Some((a, _)) = it.answer {
                            let pos = wordcraft_doc::Pos::new(StoryRef::Body, super::body_path(a), OBJ.len_utf8());
                            o.insert("workingPos".into(), json!(pos));
                        }
                    } else if it.settings.mode == Mode::Drawing
                        && let Some((a, b)) = it.answer
                    {
                        let found_cad = (a..=b).find_map(|i| {
                            let p = s.doc.body.get(i)?.as_para()?;
                            p.objects_with_offsets().find_map(|(off, obj)| match obj {
                                InlineObject::Graphic { graphic, .. } if graphic.kind == wordcraft_doc::graphic::GraphicKind::Cad => {
                                    Some((i, off, graphic.cad.clone().unwrap_or_else(|| Arc::from(""))))
                                }
                                _ => None,
                            })
                        });
                        if let Some((pi, off, src)) = found_cad {
                            let scale = super::super::calc::resolved_cad(s, &src)
                                .map(|r| r.0.scale)
                                .or_else(|| strix_cad::Drawing::from_json(&src).ok().map(|d| d.scale))
                                .map(strix_cad::scale_text);
                            let path = super::body_path(pi);
                            let start = wordcraft_doc::Pos::new(StoryRef::Body, path.clone(), off);
                            let end = wordcraft_doc::Pos::new(StoryRef::Body, path, off + OBJ.len_utf8());
                            o.insert("scale".into(), json!(scale));
                            o.insert("cadSelect".into(), json!({"anchor": start, "focus": end}));
                        }
                    }
                    if it.settings.mode == Mode::Matching {
                        o.insert("pairs".into(), json!(it.settings.pairs));
                    }
                    if it.settings.mode == Mode::Ordering {
                        o.insert("items".into(), json!(it.settings.items));
                    }
                    o.insert("height".into(), json!((f64::from(it.settings.height) * 100.0).round() / 100.0));
                    o.insert("grid".into(), json!(it.settings.grid));
                    o.insert("spacing".into(), json!((f64::from(it.settings.spacing) * 100.0).round() / 100.0));
                    let line = it.settings.graph().line;
                    let style =
                        if line.style == GridLineStyle::None { it.settings.grid_style.as_deref().unwrap_or("solid") } else { line.style.name() };
                    o.insert("gridStyle".into(), json!(style));
                    let color = it.settings.grid_color.as_deref().and_then(Rgb::parse).unwrap_or(line.color);
                    o.insert("gridColor".into(), json!(color.hex()));
                }
            }
            v
        })
        .collect();
    json!({"exercise": e + 1, "kind": ex.kind.name(), "questions": list, "total": total(s, &layout, e), "current": current})
}

/// The question at the caret (0-based) in exercise `e`, by the paragraph it is in or the answer.
fn question_at_caret(s: &Session, layout: &Layout, e: usize) -> Option<usize> {
    if s.sel.focus.story != StoryRef::Body {
        return None;
    }
    let top = *s.sel.focus.path.0.first()? as usize;
    // Only with the caret in that exercise: after it, its last question is not "at the caret".
    if layout.parts.get(top).and_then(|(x, _)| *x) != Some(e) {
        return None;
    }
    let ex = layout.exercises.get(e)?;
    if ex.solution_blocks.is_some_and(|(from, to)| (from..=to).contains(&top)) {
        return ex.prompts.iter().rposition(|(from, _)| *from <= top);
    }
    items(s, layout, e).iter().rposition(|it| it.question <= top)
}

fn parse_points_value(v: &Value) -> Result<Option<f64>, CmdError> {
    match v.get("points") {
        Some(Value::Null) => Ok(None),
        Some(x) => x
            .as_f64()
            .or_else(|| x.as_str().and_then(|t| t.trim().replace(',', ".").parse().ok()))
            .filter(|n| n.is_finite())
            .map(|n| Some(n.clamp(0.0, MAX_POINTS)))
            .ok_or_else(|| CmdError::Params("points: a number, or null".into())),
        None => Err(CmdError::Params("points: a number, or null".into())),
    }
}

/// `exercise.questionPoints`: sets or removes `points` on a question of any exercise (`problem` or quiz).
pub(super) fn set_question_points(s: &mut Session, v: &Value) -> CmdResult {
    let _ = parse_points_value(v)?;
    let mut only_points = json!({"points": v.get("points").cloned().unwrap_or(Value::Null)});
    if let Some(o) = only_points.as_object_mut() {
        if let Some(ex) = v.get("exercise") {
            o.insert("exercise".into(), ex.clone());
        }
        if let Some(q) = v.get("question") {
            o.insert("question".into(), q.clone());
        }
    }
    command(s, &only_points)
}

/// `exercise.questions`: reads an exercise's questions, or changes one's settings (points, space,
/// correct options).
pub(crate) fn command(s: &mut Session, v: &Value) -> CmdResult {
    let e = super::target(s, v)?;
    // A mode asked for: the question converted as Question Mode does, then the other settings
    // (an ordering's `items`) applied to it. The question is found before the conversion, which
    // moves the paragraphs the caret finds it by.
    let retyped = if v.get("type").is_some() { Some(retype(s, v, e)?) } else { None };
    let layout = scan(s);
    let ex = layout.exercises.get(e).ok_or_else(|| CmdError::Params("no such exercise".into()))?;
    let changes = [
        "points",
        "height",
        "grid",
        "spacing",
        "gridStyle",
        "gridColor",
        "correct",
        "tolerance",
        "expected",
        "shuffleChoices",
        "rationales",
        "items",
    ]
    .iter()
    .any(|k| v.get(*k).is_some());
    if !changes && v.get("resultFormat").is_none() {
        return Ok(state(s, e));
    }
    let its = items(s, &layout, e);
    let q = match (retyped, p::u64(v, "question")) {
        (Some(q), _) => q,
        (None, Some(n)) if n >= 1 => usize::try_from(n - 1).unwrap_or(usize::MAX),
        (None, Some(_)) => return Err(CmdError::Params("question: 1-based".into())),
        (None, None) => question_at_caret(s, &layout, e).ok_or_else(|| CmdError::Params("question: which one (1-based)".into()))?,
    };
    let it = its.get(q).ok_or_else(|| CmdError::Params("no such question".into()))?;
    let format = v.get("resultFormat").map(super::result_format::parse).transpose()?;
    let expected = v.get("expected").map(super::expected::Expected::parse).transpose()?;
    if let Some(expected) = &expected {
        if it.settings.mode != Mode::Calc {
            return Err(CmdError::Params("expected needs a calculation question".into()));
        }
        if let Some(expected) = expected {
            expected.validate(s, ex, e, u32::try_from(q + 1).unwrap_or(u32::MAX))?;
        }
    }
    if format.is_some() && (it.answer.is_some() && it.settings.mode != Mode::Calc || ex.no_questions) {
        return Err(CmdError::Disabled("result format needs a problem question or a calculation question".into()));
    }
    if let Some(format) = &format {
        let (w, comma) = (super::exercise_words(s, &layout, e), super::scores::comma(s));
        let block = s.doc.body.get_mut(it.question).ok_or_else(|| CmdError::Failed("question vanished".into()))?;
        let Block::Para(p) = Arc::make_mut(block) else { return Err(CmdError::Failed("question vanished".into())) };
        super::result_format::write(p, format.as_ref(), w, comma)?;
        s.touch();
    }
    if !changes {
        super::super::calc::recalculate_now(s);
        super::update(s);
        s.clamp_selection();
        return Ok(state(s, e));
    }
    let Some((a, b)) = it.answer else {
        let answer_only = ["height", "grid", "spacing", "gridStyle", "gridColor", "correct", "tolerance", "shuffleChoices", "rationales", "items"]
            .iter()
            .any(|k| v.get(*k).is_some());
        if answer_only {
            return Err(CmdError::Disabled("this question has no answer part (a problem's question is answered in the solution)".into()));
        }
        if ex.no_questions {
            return Err(CmdError::Disabled("write a question first".into()));
        }
        let pts = parse_points_value(v)?;
        let w = super::exercise_words(s, &layout, e);
        let comma = super::scores::comma(s);
        let q_idx = it.question;
        let block = s.doc.body.get_mut(q_idx).ok_or_else(|| CmdError::Failed("question vanished".into()))?;
        let Block::Para(p) = Arc::make_mut(block) else { return Err(CmdError::Failed("question vanished".into())) };
        set_problem_points_para(p, pts, w, comma);
        s.touch();
        if format.is_some() {
            super::super::calc::recalculate_now(s);
        }
        super::update(s);
        s.clamp_selection();
        return Ok(state(s, e));
    };
    let mut set = it.settings.clone();
    apply_settings(&mut set, v);
    if let Some(expected) = expected {
        set.expected = expected;
    }
    let set = set.sanitized();
    let block = s.doc.body.get_mut(a).ok_or_else(|| CmdError::Failed("answer vanished".into()))?;
    let Block::Para(p) = Arc::make_mut(block) else { return Err(CmdError::Failed("answer vanished".into())) };
    let at = span_block(p, TAG_ANSWER).ok_or_else(|| CmdError::Failed("answer vanished".into()))?;
    if let Some(c) = control_at_mut(p, at) {
        write_answer(c, &set);
    }
    p.touch();
    if set.choice && (v.get("correct").is_some() || v.get("rationales").is_some()) {
        apply_choice_edits(s, (a, b), v, ex.show.solution);
    }
    s.touch();
    if format.is_some() || v.get("tolerance").is_some() {
        super::super::calc::recalculate_now(s);
    }
    super::update(s);
    s.clamp_selection();
    Ok(state(s, e))
}

/// `exercise.questions`' `type`: converts the question (`question`, or the one at the caret) of
/// exercise `e` with [`set_mode`] when it is in another mode. The mode a question reports is
/// no change: `choice` leaves a true/false question as it is, `trueFalse` makes one. The
/// question (0-based), for the other settings.
fn retype(s: &mut Session, v: &Value, e: usize) -> Result<usize, CmdError> {
    const TYPES: &str = "type: open, choice, trueFalse, calc, drawing, worked, cloze, matching or ordering";
    let ty = v.get("type").and_then(Value::as_str).ok_or_else(|| CmdError::Params(TYPES.into()))?;
    let want = Mode::parse(ty).ok_or_else(|| CmdError::Params(TYPES.into()))?;
    let layout = scan(s);
    if layout.exercises.get(e).is_none() {
        return Err(CmdError::Params("no such exercise".into()));
    }
    let q = match p::u64(v, "question") {
        Some(n) if n >= 1 => usize::try_from(n - 1).unwrap_or(usize::MAX),
        Some(_) => return Err(CmdError::Params("question: 1-based".into())),
        None => question_at_caret(s, &layout, e).ok_or_else(|| CmdError::Params("question: which one (1-based)".into()))?,
    };
    let its = items(s, &layout, e);
    let it = its.get(q).ok_or_else(|| CmdError::Params("no such question".into()))?;
    if it.settings.mode != want || (ty == "trueFalse" && !it.settings.true_false) {
        set_mode(s, &json!({"exercise": e + 1, "question": q + 1, "type": ty}))?;
    }
    Ok(q)
}

fn apply_choice_edits(s: &mut Session, (a, b): (usize, usize), v: &Value, shown: bool) {
    let want_correct = v.get("correct").map(|_| correct_list(v));
    if super::true_false::apply_correct(s, (a, b), want_correct.as_deref()) {
        return;
    }
    let want_rationales = v.get("rationales").and_then(Value::as_array);
    let mut k = 0usize;
    for i in a..=b {
        let Some(block) = s.doc.body.get_mut(i) else { continue };
        let Block::Para(p) = &**block else { continue };
        if p.props.style.as_deref() != Some(STYLE_CHOICE) {
            continue;
        }
        let Block::Para(p) = Arc::make_mut(block) else { continue };
        if let Some((at, _)) = span(p, TAG_BOX)
            && let Some(c) = control_at_mut(p, at)
        {
            if let Some(want) = &want_correct {
                c.extra.retain(|x| x != CORRECT_EL);
                let on = want.contains(&k);
                if on {
                    c.extra.push(CORRECT_EL.into());
                }
                if let ControlKind::CheckBox { checked, .. } = &mut c.kind {
                    *checked = on;
                }
            }
            if let Some(rats) = want_rationales
                && let Some(rv) = rats.get(k)
            {
                super::items_ext::write_rationale(c, rv.as_str());
            }
            let rat_now = super::items_ext::read_rationale(c);
            super::items_ext::sync_rationale_para(p, rat_now.as_deref(), shown, span, trailing_outer_ends);
            p.touch();
        }
        k += 1;
    }
}

pub(super) fn outer_ends_after_answer(s: &Session, a: usize, b: usize) -> usize {
    let mut open = 0usize;
    let mut outer = 0usize;
    for i in a..=b {
        if let Some(Block::Para(p)) = s.doc.body.get(i).map(|b| &**b) {
            for (_, o) in p.objects_with_offsets() {
                match o {
                    InlineObject::ControlStart { .. } => open += 1,
                    InlineObject::ControlEnd if open > 0 => open -= 1,
                    InlineObject::ControlEnd => outer += 1,
                    _ => {}
                }
            }
        }
    }
    outer
}

fn append_ends(p: &mut Paragraph, ends: usize) {
    let props = CharProps::default();
    for _ in 0..ends {
        let at = p.text.len();
        let _ = p.insert_object(at, InlineObject::ControlEnd, &props);
    }
    if ends > 0 {
        p.touch();
    }
}

pub(super) fn build_choice_paras(
    s: &mut Session,
    answer: ContentControl,
    choices: &[(String, bool, Option<String>)],
    outer: usize,
) -> Vec<Paragraph> {
    let list = add_choice_list(s).ok();
    let n = choices.len().max(1);
    let mut opener = Some(answer);
    let props = CharProps::default();
    let mut out = Vec::with_capacity(n);
    for k in 0..n {
        let (text, correct, rationale) = choices.get(k).cloned().unwrap_or_default();
        let ends = if k + 1 == n { 1 + outer } else { 0 };
        let mut p = para(STYLE_CHOICE, &text, opener.take().into_iter().collect(), ends, list.map(|num| NumRef { num, level: 0 }));
        let lead = if k == 0 { OBJ.len_utf8() } else { 0 };
        let mut cb = check_box(correct, correct);
        super::items_ext::write_choice_idx(&mut cb, k);
        super::items_ext::write_rationale(&mut cb, rationale.as_deref());
        let _ = p.insert_object(lead, InlineObject::ControlStart { control: Box::new(cb) }, &props);
        let _ = p.insert_text(lead + OBJ.len_utf8(), &UNCHECKED.to_string(), &props);
        let end = lead + OBJ.len_utf8() + UNCHECKED.len_utf8();
        let _ = p.insert_object(end, InlineObject::ControlEnd, &props);
        let _ = p.insert_text(end + OBJ.len_utf8(), " ", &props);
        super::items_ext::sync_rationale_para(&mut p, rationale.as_deref(), true, span, trailing_outer_ends);
        out.push(p);
    }
    out
}

/// `exercise.questionMode`: converts an existing quiz question in place between `open`, `choice`,
/// `trueFalse`, `calc`, and `drawing`, keeping its question paragraph (`TAG_ITEM` + `TAG_POINTS`)
/// untouched and preserving existing working/options across compatible modes.
pub(super) fn set_mode(s: &mut Session, v: &Value) -> CmdResult {
    let ty = p::str(v, "type")
        .ok_or_else(|| CmdError::Params("type: open, choice, trueFalse, calc, drawing, worked, cloze, matching or ordering".into()))?;
    let new_mode = Mode::parse(ty)
        .ok_or_else(|| CmdError::Params("type: open, choice, trueFalse, calc, drawing, worked, cloze, matching or ordering".into()))?;
    let want_tf = ty == "trueFalse";
    let e = super::target(s, v)?;
    let layout = scan(s);
    if layout.exercises.get(e).is_none() {
        return Err(CmdError::Params("no such exercise".into()));
    }
    let w = super::exercise_words(s, &layout, e);
    let its = items(s, &layout, e);
    let q = match p::u64(v, "question") {
        Some(n) if n >= 1 => usize::try_from(n - 1).unwrap_or(usize::MAX),
        Some(_) => return Err(CmdError::Params("question: 1-based".into())),
        None => question_at_caret(s, &layout, e).ok_or_else(|| CmdError::Params("question: which one (1-based)".into()))?,
    };
    let it = its.get(q).ok_or_else(|| CmdError::Params("no such question".into()))?;
    // A true/false question's boxes on its line go back to being its two options first.
    let shown = layout.exercises.get(e).is_some_and(|x| x.show.solution);
    let expanded = if super::true_false::expand(s, it, shown) { items(s, &scan(s), e) } else { Vec::new() };
    let it = if expanded.is_empty() { it } else { expanded.get(q).ok_or_else(|| CmdError::Failed("question vanished".into()))? };
    let (a, b) =
        it.answer.ok_or_else(|| CmdError::Disabled("this question has no answer part (a problem's question is answered in the solution)".into()))?;
    let old_mode = it.settings.mode;
    // A table still takes up space when hidden, so keep the original answer in every mode.
    if new_mode == Mode::Ordering && old_mode != Mode::Ordering && !all_paras(s, (a, b)) {
        return Err(CmdError::Disabled("the answer holds a table, which an ordering question can't keep: move or delete the table first".into()));
    }
    let written = |m: Mode| !matches!(m, Mode::Choice | Mode::Matching | Mode::Ordering);
    let outer = outer_ends_after_answer(s, a, b);
    let mut set = it.settings.clone();
    set.mode = new_mode;
    set.choice = new_mode == Mode::Choice;
    set.true_false = new_mode == Mode::Choice && want_tf;
    // From multiple choice to ordering, the options become the items.
    if new_mode == Mode::Ordering && old_mode == Mode::Choice {
        let from_options = clip_items(canonical_choice_texts(s, (a, b)).iter().map(String::as_str));
        if !from_options.is_empty() {
            set.items = from_options;
        }
    }
    let set = set.sanitized();

    // An answer the teacher wrote (a working, a text, a drawing) is kept, hidden, under an
    // ordering's rows, and comes back when the question goes to a mode written in the same way.
    let mut range = (a, b);
    if new_mode == Mode::Ordering && written(old_mode) {
        keep_for_ordering(s, (a, b), outer, &set)?;
    } else if matches!(new_mode, Mode::Matching | Mode::Ordering) && old_mode != new_mode {
        convert_non_choice(s, (a, b), outer, new_mode, &set)?;
    } else {
        if old_mode == Mode::Ordering
            && written(new_mode)
            && let Some(kept) = restore_from_ordering(s, (a, b))
        {
            range = kept;
        }
        let (a, b) = range;
        match (old_mode == Mode::Choice, new_mode == Mode::Choice) {
            (false, false) if old_mode != new_mode => convert_non_choice(s, (a, b), outer, new_mode, &set)?,
            (false, false) => {}
            (true, true) => convert_choice_submode(s, (a, b), outer, want_tf, &set, w)?,
            // From ordering, the items become the options.
            (false, true) => {
                let items = if old_mode == Mode::Ordering { set.items.as_slice() } else { &[] };
                convert_to_choice(s, (a, b), outer, want_tf, &set, w, items);
            }
            (true, false) => convert_from_choice(s, (a, b), outer, new_mode, &set, w),
        }
    }

    if new_mode == Mode::Cloze
        && let Some(block) = s.doc.body.get_mut(it.question)
        && let Block::Para(p) = Arc::make_mut(block)
    {
        super::expr::convert_templates_in_para(p);
        for object in &mut p.objects {
            if let InlineObject::ControlStart { control } = object
                && control.tag == super::expr::TAG_EXPR
            {
                control.tag = super::stem_items::TAG_BLANK.into();
            }
        }
    }
    s.touch();
    if new_mode == Mode::Drawing {
        ensure_drawing_starter(s, e, q, set.height)?;
    }
    super::update(s);
    super::super::calc::recalculate_now(s);
    super::update(s);
    s.clamp_selection();
    Ok(state(s, e))
}

fn update_answer_tag(s: &mut Session, a: usize, set: &Answer) {
    if let Some(first_block) = s.doc.body.get_mut(a)
        && let Block::Para(first_p) = Arc::make_mut(first_block)
        && let Some(at) = span_block(first_p, TAG_ANSWER)
        && let Some(c) = control_at_mut(first_p, at)
    {
        write_answer(c, set);
        first_p.touch();
    }
}

fn strip_answer_ends(s: &mut Session, b: usize, outer: usize) -> Result<(), CmdError> {
    let last_block = s.doc.body.get_mut(b).ok_or_else(|| CmdError::Failed("answer vanished".into()))?;
    let Block::Para(last_p) = Arc::make_mut(last_block) else { return Err(CmdError::Failed("answer vanished".into())) };
    for _ in 0..(1 + outer) {
        super::take_last_end(last_p)?;
    }
    Ok(())
}

fn clear_equation_answer_marks(s: &mut Session, a: usize, b: usize) {
    for i in a..=b {
        if let Some(block) = s.doc.body.get_mut(i)
            && matches!(&**block, Block::Para(p) if p.objects.iter().any(|o| matches!(o, InlineObject::Equation { math, .. } if math.answer != 0)))
            && let Block::Para(p) = Arc::make_mut(block)
        {
            for o in &mut p.objects {
                if let InlineObject::Equation { math, .. } = o {
                    math.answer = 0;
                    math.omml.clear();
                }
            }
            p.touch();
        }
    }
}

/// Whether every block of `a..=b` is a paragraph.
fn all_paras(s: &Session, (a, b): (usize, usize)) -> bool {
    (a..=b).all(|i| s.doc.body.get(i).is_some_and(|bl| bl.as_para().is_some()))
}

/// To ordering from an answer the teacher wrote: its paragraphs stay after the ordering's rows,
/// hidden (text and marks, without their squares: they take no room in either copy), the
/// result line and the result's mark left out (both come back with a calculation); the answer
/// control opens on the rows' paragraph, put in front.
fn keep_for_ordering(s: &mut Session, (a, mut b): (usize, usize), outer: usize, set: &Answer) -> Result<(), CmdError> {
    strip_answer_ends(s, b, outer)?;
    for i in ((a + 1)..=b).rev() {
        if s.doc.body.get(i).and_then(|bl| bl.as_para()).is_some_and(|p| span(p, TAG_LINE).is_some()) {
            s.doc.body.remove(i);
            b = b.saturating_sub(1);
        }
    }
    clear_equation_answer_marks(s, a, b);
    let block = s.doc.body.get_mut(a).ok_or_else(|| CmdError::Failed("answer vanished".into()))?;
    let Block::Para(first) = Arc::make_mut(block) else { return Err(CmdError::Failed("answer vanished".into())) };
    let at = span_block(first, TAG_ANSWER).ok_or_else(|| CmdError::Failed("answer vanished".into()))?;
    let mut answer = control_at_mut(first, at).map(|c| c.clone()).ok_or_else(|| CmdError::Failed("answer vanished".into()))?;
    first.delete(at, at + OBJ.len_utf8()).map_err(|e| CmdError::Failed(e.to_string()))?;
    write_answer(&mut answer, set);
    if let Some(block) = s.doc.body.get_mut(b)
        && let Block::Para(last) = Arc::make_mut(block)
    {
        append_ends(last, 1 + outer);
    }
    for i in a..=b {
        if let Some(block) = s.doc.body.get_mut(i)
            && let Block::Para(p) = Arc::make_mut(block)
        {
            p.props.graph = None;
            for r in &mut p.runs {
                r.props.hidden = Some(true);
            }
            p.mark.hidden = Some(true);
            p.touch();
        }
    }
    s.doc.body.insert(a, para_block(super::stem_items::ordering::answer_para(STYLE_ANSWER, answer, set.items.len(), 0)));
    Ok(())
}

/// From ordering: the paragraphs kept under its rows ([`keep_for_ordering`]) shown again, the
/// answer control back on the first and the rows' paragraph gone. The answer's new blocks, or
/// `None` when nothing was kept (an ordering made as one): the answer is then made anew.
fn restore_from_ordering(s: &mut Session, (a, b): (usize, usize)) -> Option<(usize, usize)> {
    if b <= a || !all_paras(s, (a, b)) {
        return None;
    }
    let rows = s.doc.body.get(a)?.as_para()?;
    let at = span_block(rows, TAG_ANSWER)?;
    if !super::stem_items::ordering::has_rows(s, (a, a)) {
        return None;
    }
    let mut answer = match rows.object_at(at) {
        Some(InlineObject::ControlStart { control }) => control.clone(),
        _ => return None,
    };
    answer.showing_placeholder = false;
    s.doc.body.remove(a);
    let b = b - 1;
    for i in a..=b {
        if let Some(block) = s.doc.body.get_mut(i)
            && let Block::Para(p) = Arc::make_mut(block)
        {
            for r in &mut p.runs {
                r.props.hidden = None;
            }
            p.mark.hidden = None;
            if i == a {
                let props = p.props_of_char(0).clone();
                let _ = p.insert_object(0, InlineObject::ControlStart { control: answer.clone() }, &props);
            }
            p.touch();
        }
    }
    Some((a, b))
}

fn convert_non_choice(s: &mut Session, (a, mut b): (usize, usize), outer: usize, new_mode: Mode, set: &Answer) -> Result<(), CmdError> {
    // A matching's or an ordering's generated rows go with it: the answer part is made anew, as
    // it is for one.
    let was_matching = (a..=b)
        .any(|i| s.doc.body.get(i).and_then(|bl| bl.as_para()).is_some_and(|p| span(p, super::stem_items::TAG_MATCH_ROW).is_some()))
        || super::stem_items::ordering::has_rows(s, (a, b));
    if matches!(new_mode, Mode::Matching | Mode::Ordering) || was_matching {
        let w = super::words(s);
        let mut blocks = question_blocks(s, w, None, set, &[], None);
        if let Some(last) = blocks.last_mut() {
            append_ends(last, outer);
        }
        s.doc.body.splice(a..=b, blocks.into_iter().skip(1).map(para_block));
        return Ok(());
    }
    strip_answer_ends(s, b, outer)?;
    for i in ((a + 1)..=b).rev() {
        if s.doc.body.get(i).and_then(|bl| bl.as_para()).is_some_and(|p| span(p, TAG_LINE).is_some()) {
            s.doc.body.remove(i);
            b = b.saturating_sub(1);
        }
    }
    if new_mode != Mode::Calc {
        clear_equation_answer_marks(s, a, b);
    }
    update_answer_tag(s, a, set);
    if new_mode == Mode::Calc {
        let mut lp = result_line_para(BLANK);
        append_ends(&mut lp, outer);
        s.doc.body.insert(b + 1, para_block(lp));
    } else if let Some(end_block) = s.doc.body.get_mut(b)
        && let Block::Para(end_p) = Arc::make_mut(end_block)
    {
        append_ends(end_p, 1 + outer);
    }
    Ok(())
}

fn convert_choice_submode(
    s: &mut Session,
    (a, mut b): (usize, usize),
    outer: usize,
    want_tf: bool,
    set: &Answer,
    w: &'static super::words::Words,
) -> Result<(), CmdError> {
    let cs = choices(s, (a, b));
    update_answer_tag(s, a, set);
    if want_tf {
        if cs.iter().all(|(t, _)| t.is_empty()) {
            let mut answer_ctl = control(TAG_ANSWER, w.answer, ControlLock::SdtLocked);
            write_answer(&mut answer_ctl, set);
            let init = vec![
                (w.true_word.to_string(), cs.first().is_some_and(|c| c.1), None),
                (w.false_word.to_string(), cs.get(1).is_some_and(|c| c.1), None),
            ];
            let paras = build_choice_paras(s, answer_ctl, &init, outer);
            s.doc.body.splice(a..=b, paras.into_iter().map(para_block));
        } else if b > a + 1 {
            let drop_count =
                ((a + 2)..=b).rev().take_while(|&i| s.doc.body.get(i).and_then(|bl| bl.as_para()).is_some_and(|p| choice_text(p).is_empty())).count();
            if drop_count > 0 {
                strip_answer_ends(s, b, outer)?;
                s.doc.body.drain((b + 1 - drop_count)..=b);
                b -= drop_count;
                if let Some(end_block) = s.doc.body.get_mut(b)
                    && let Block::Para(end_p) = Arc::make_mut(end_block)
                {
                    append_ends(end_p, 1 + outer);
                }
            }
        }
    } else if cs.len() < 4 {
        let num = s
            .doc
            .body
            .get(a)
            .and_then(|bl| bl.as_para())
            .and_then(|p| p.props.numbering)
            .or_else(|| add_choice_list(s).ok().map(|num| NumRef { num, level: 0 }));
        strip_answer_ends(s, b, outer)?;
        let need = 4 - cs.len();
        let props = CharProps::default();
        for k in 0..need {
            let ends = if k + 1 == need { 1 + outer } else { 0 };
            let mut p = para(STYLE_CHOICE, "", Vec::new(), ends, num);
            let mut cb = check_box(false, false);
            super::items_ext::write_choice_idx(&mut cb, cs.len() + k);
            let _ = p.insert_object(0, InlineObject::ControlStart { control: Box::new(cb) }, &props);
            let _ = p.insert_text(OBJ.len_utf8(), &UNCHECKED.to_string(), &props);
            let end = OBJ.len_utf8() + UNCHECKED.len_utf8();
            let _ = p.insert_object(end, InlineObject::ControlEnd, &props);
            let _ = p.insert_text(end + OBJ.len_utf8(), " ", &props);
            s.doc.body.insert(b + 1 + k, para_block(p));
        }
    }
    Ok(())
}

fn convert_to_choice(
    s: &mut Session,
    (a, b): (usize, usize),
    outer: usize,
    want_tf: bool,
    set: &Answer,
    w: &'static super::words::Words,
    items: &[String],
) {
    let mut answer_ctl = control(TAG_ANSWER, w.answer, ControlLock::SdtLocked);
    write_answer(&mut answer_ctl, set);
    let init = if want_tf {
        vec![(w.true_word.to_string(), false, None), (w.false_word.to_string(), false, None)]
    } else if !items.is_empty() {
        items.iter().map(|t| (t.clone(), false, None)).collect()
    } else {
        vec![(String::new(), false, None); 4]
    };
    let paras = build_choice_paras(s, answer_ctl, &init, outer);
    s.doc.body.splice(a..=b, paras.into_iter().map(para_block));
}

fn convert_from_choice(s: &mut Session, (a, b): (usize, usize), outer: usize, new_mode: Mode, set: &Answer, w: &'static super::words::Words) {
    let mut answer_ctl = control(TAG_ANSWER, w.answer, ControlLock::SdtLocked);
    write_answer(&mut answer_ctl, set);
    let mut paras = Vec::new();
    if new_mode == Mode::Calc {
        let mut p = para(STYLE_ANSWER, "", vec![answer_ctl], 0, None);
        p.props.graph = Some(Arc::new(set.graph()));
        let mut lp = result_line_para(BLANK);
        append_ends(&mut lp, outer);
        paras.push(p);
        paras.push(lp);
    } else {
        let mut p = para(STYLE_ANSWER, "", vec![answer_ctl], 1 + outer, None);
        p.props.graph = Some(Arc::new(set.graph()));
        paras.push(p);
    }
    s.doc.body.splice(a..=b, paras.into_iter().map(para_block));
}

fn ensure_drawing_starter(s: &mut Session, e: usize, q: usize, height_cm: f32) -> Result<(), CmdError> {
    let layout2 = scan(s);
    if let Some(it2) = items(s, &layout2, e).get(q)
        && let Some((a2, b2)) = it2.answer
    {
        let has_cad = (a2..=b2).any(|i| {
            s.doc.body.get(i).and_then(|bl| bl.as_para()).is_some_and(|p| {
                p.objects
                    .iter()
                    .any(|o| matches!(o, InlineObject::Graphic { graphic, .. } if graphic.kind == wordcraft_doc::graphic::GraphicKind::Cad))
            })
        });
        if !has_cad {
            let prev_sel = s.sel.clone();
            s.sel = crate::Selection::caret(wordcraft_doc::Pos::new(StoryRef::Body, super::body_path(a2), OBJ.len_utf8()));
            super::super::cad::insert(s, &json!({}))?;
            let height = f64::from(height_cm) * 10.0 * 0.9;
            let _ = super::super::cad::scale(s, &json!({"fit": {"height": height}}));
            s.sel = prev_sel;
        }
    }
    Ok(())
}

/// Offset of the start marker of the block control tagged `tag` in `p`.
fn span_block(p: &Paragraph, tag: &str) -> Option<usize> {
    p.objects_with_offsets().find_map(|(at, o)| match o {
        InlineObject::ControlStart { control } if control.tag == tag => Some(at),
        _ => None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use wordcraft_doc::Document;

    fn run(s: &mut Session, id: &str, v: Value) -> Value {
        s.run(id, &v).unwrap_or_else(|e| panic!("{id}: {e}"))
    }

    fn session() -> Session {
        let mut s = Session::new(Document::from_text(""));
        Arc::make_mut(&mut s.doc.styles).default_chr.lang = Some("it-IT".into());
        s
    }

    fn texts(s: &Session) -> Vec<String> {
        // The results summary's equations read as their text.
        let text = |p: &Paragraph| if p.props.style.as_deref() == Some(super::super::STYLE_RESULT) { p.plain_text() } else { p.text.clone() };
        s.doc.body.iter().filter_map(|b| b.as_para()).map(|p| text(p).chars().filter(|&c| c != OBJ).collect()).collect()
    }

    #[test]
    fn an_open_answer_exercise_is_its_question_and_a_space() {
        let mut s = session();
        run(
            &mut s,
            "exercise.insert",
            json!({"kind": "open", "questions": [{"text": "Definisci il momento flettente.", "points": 2, "height": 3, "grid": false}]}),
        );
        let t = texts(&s);
        assert!(t.iter().any(|x| x == "Definisci il momento flettente........... / 2 pt"), "{t:?}");
        // No statement, no solution; the results summary names the open answer.
        assert!(!t.iter().any(|x| x.contains("Scrivi qui il testo")), "{t:?}");
        assert!(!t.iter().any(|x| x.contains("Risoluzione")), "{t:?}");
        assert!(t.iter().any(|x| x == "domanda a risposta aperta"), "{t:?}");
        let space = s.doc.body.iter().filter_map(|b| b.as_para()).find(|p| p.props.graph.is_some()).expect("space");
        let g = space.props.graph.as_deref().expect("graph");
        assert_eq!(g.line.style, GridLineStyle::None);
        assert!(matches!(g.placement, GridPlacement::Height { height } if (height - 30.0 * PT_PER_MM).abs() < 0.5));
        // A lone question has no letter.
        let q = s.doc.body.iter().filter_map(|b| b.as_para()).find(|p| p.props.style.as_deref() == Some(STYLE_QUESTION)).expect("question");
        assert_eq!(q.props.numbering.map(|n| n.num), Some(0));
        let st = run(&mut s, "exercise.questions", json!({}));
        assert_eq!(st["kind"], "open");
        assert_eq!(st["questions"][0]["text"], "Definisci il momento flettente.");
        assert_eq!(st["questions"][0]["height"], 3.0);
        assert_eq!(st["total"], 2.0);
    }

    #[test]
    fn the_answer_hides_and_the_space_stays() {
        let mut s = session();
        run(&mut s, "exercise.insert", json!({"kind": "open", "questions": ["Che cos'è una trave?"]}));
        let i = s.doc.body.iter().position(|b| b.as_para().is_some_and(|p| p.props.graph.is_some())).expect("space");
        s.sel = crate::Selection::caret(wordcraft_doc::Pos::new(StoryRef::Body, super::super::body_path(i), OBJ.len_utf8()));
        run(&mut s, "text.insert", json!({"text": "Un elemento strutturale."}));
        run(&mut s, "exercise.show", json!({"solution": false}));
        let p = s.doc.body.get(i).and_then(|b| b.as_para()).expect("space");
        assert!(p.props.graph.is_some());
        assert!(p.text.contains("Un elemento strutturale."));
        assert!(p.runs.iter().all(|r| r.props.hidden == Some(true)));
        assert_eq!(p.mark.hidden, None);
        run(&mut s, "exercise.show", json!({"solution": true}));
        let p = s.doc.body.get(i).and_then(|b| b.as_para()).expect("space");
        assert!(p.runs.iter().all(|r| r.props.hidden.is_none()));
    }

    #[test]
    fn multiple_choice_ticks_the_correct_options_and_the_summary_lists_them() {
        let mut s = session();
        run(
            &mut s,
            "exercise.insert",
            json!({"kind": "choice", "questions": [
                {"text": "Quali sono vincoli?", "choices": ["Cerniera", "Forza", "Incastro"], "correct": ["A", "C"], "points": 1},
                {"text": "L'acciaio è duttile?", "choices": ["Sì", "No"], "correct": 1, "points": 0.5}
            ]}),
        );
        let t = texts(&s);
        assert!(t.iter().any(|x| x == "☒ Cerniera"), "{t:?}");
        assert!(t.iter().any(|x| x == "☐ Forza"), "{t:?}");
        assert!(t.iter().any(|x| x == "Quali sono vincoli?.......... / 1 pt"), "{t:?}");
        assert!(t.iter().any(|x| x == "L'acciaio è duttile?.......... / 0,5 pt"), "{t:?}");
        assert!(t.iter().any(|x| x == "a) A, C"), "{t:?}");
        assert!(t.iter().any(|x| x == "b) A"), "{t:?}");
        // The student's copy: every box empty, the marks kept.
        run(&mut s, "exercise.show", json!({"solution": false}));
        assert!(!texts(&s).iter().any(|x| x.contains('☒')), "{:?}", texts(&s));
        run(&mut s, "exercise.show", json!({"solution": true}));
        assert!(texts(&s).iter().any(|x| x == "☒ Incastro"));
        // A click on a box changes the answer: Forza ticked.
        let forza = s.doc.control_ranges(StoryRef::Body).into_iter().filter(|r| r.control.tag == TAG_BOX).nth(1).expect("box");
        run(&mut s, "developer.toggleCheckBox", json!({"at": serde_json::to_value(forza.content_start()).expect("pos")}));
        let st = run(&mut s, "exercise.questions", json!({"question": 1}));
        assert_eq!(st["questions"][0]["correct"], json!(["A", "B", "C"]), "{st}");
        let st = run(&mut s, "exercise.questions", json!({"question": 1, "correct": ["B"]}));
        assert_eq!(st["questions"][0]["correct"], json!(["B"]));
        assert_eq!(st["total"], 1.5);
    }

    #[test]
    fn true_false_and_added_questions_follow_the_last_one() {
        let mut s = session();
        run(&mut s, "exercise.insert", json!({"kind": "trueFalse", "questions": [{"text": "Il ferro è un metallo.", "correct": 1, "points": 1}]}));
        // The boxes on the statement's line, True ticked in the corrected copy (true_false.rs).
        assert!(texts(&s).iter().any(|x| x.starts_with("Il ferro è un metallo.\t☒\t☐")), "{:?}", texts(&s));
        run(&mut s, "exercise.addQuestion", json!({"text": "L'aria è un solido.", "trueFalse": true, "correct": 2}));
        let st = run(&mut s, "exercise.questions", json!({}));
        assert_eq!(st["questions"].as_array().map(Vec::len), Some(2));
        assert_eq!(st["questions"][1]["correct"], json!(["B"]));
        assert_eq!(st["questions"][1]["points"], 1.0);
        assert_eq!(st["questions"][0]["label"], "a)");
        // Two questions: both lettered by one list.
        let nums: Vec<u32> = s
            .doc
            .body
            .iter()
            .filter_map(|b| b.as_para())
            .filter(|p| p.props.style.as_deref() == Some(STYLE_QUESTION))
            .filter_map(|p| p.props.numbering.map(|n| n.num))
            .collect();
        assert_eq!(nums.len(), 2);
        assert!(nums.iter().all(|&n| n != 0 && n == nums[0]), "{nums:?}");
    }

    #[test]
    fn quiz_points_fill_the_scores_table() {
        let mut s = session();
        run(&mut s, "exercise.insert", json!({"kind": "open", "questions": [{"text": "Uno", "points": 2}, {"text": "Due", "points": 3}]}));
        run(&mut s, "exercise.insert", json!({"kind": "choice", "questions": [{"text": "Tre", "points": 1}]}));
        s.sel = crate::Selection::caret(wordcraft_doc::Pos::new(StoryRef::Body, super::super::body_path(0), 0));
        run(&mut s, "exercise.scores", json!({"on": true}));
        let st = run(&mut s, "exercise.scores", json!({}));
        assert_eq!(st["points"], json!([[5.0], [1.0]]), "{st}");
    }

    #[test]
    fn a_statement_only_when_asked() {
        let mut s = session();
        run(&mut s, "exercise.insert", json!({"kind": "open", "text": "Leggi il brano.", "questions": ["Di cosa parla?"]}));
        assert!(texts(&s).iter().any(|x| x == "Leggi il brano."));
    }

    /// The block of the `n`-th answer space (0-based) of the document.
    fn space(s: &Session, n: usize) -> usize {
        s.doc
            .body
            .iter()
            .enumerate()
            .filter(|(_, b)| b.as_para().is_some_and(|p| p.props.graph.is_some() && p.props.style.as_deref() == Some(STYLE_ANSWER)))
            .nth(n)
            .map(|(i, _)| i)
            .unwrap()
    }

    #[test]
    fn a_calculation_gives_its_result_on_a_line_with_its_unit() {
        let mut s = session();
        run(&mut s, "exercise.insert", json!({"kind": "calc", "questions": [{"text": "Calcola l'area del rettangolo.", "points": 2}]}));
        let data = json!({
            "items": [
                {"symbol": "b", "description": "base", "unit": "cm", "values": ["5", "6"]},
                {"symbol": "h", "description": "altezza", "unit": "cm", "values": ["3", "4"]}
            ],
            "variants": ["A", "B"],
            "active": 0
        });
        run(&mut s, "exercise.setData", json!({"data": data}));
        let t = texts(&s);
        assert!(t.contains(&"base: b = 5 cm".to_string()), "{t:?}");
        // The working in the space: its last equation is the result.
        let at = space(&s, 0);
        s.sel = crate::Selection::caret(wordcraft_doc::Pos::new(StoryRef::Body, super::super::body_path(at), OBJ.len_utf8()));
        // The unit asked for after `=` is the result's, and the line's.
        run(&mut s, "calc.insert", json!({"text": "A = b·h = cm^2"}));
        let t = texts(&s);
        assert!(t.contains(&"A = 15 cm²".to_string()), "{t:?}");
        let st = run(&mut s, "exercise.questions", json!({"exercise": 1}));
        assert_eq!(st["kind"], "open");
        assert_eq!(st["questions"][0]["type"], "calc", "{st}");
        assert_eq!(st["questions"][0]["line"], "A = 15 cm²", "{st}");
        assert_eq!(st["total"], json!(2.0));
        // The line is labelled as the answer, its value in the answers' colour; the summary
        // gives the result.
        let line_para = |s: &Session| s.doc.body.iter().filter_map(|b| b.as_para()).find(|p| span(p, TAG_LINE).is_some()).cloned().unwrap();
        let label = super::super::exercise_words(&s, &super::super::scan(&s), 0).answer;
        let line = line_para(&s);
        assert_eq!(line.plain_text(), format!("\t{label}:\tA =\t15\tcm²"));
        let (a, b) = span(&line, TAG_LINE).unwrap();
        let value_at = a + OBJ.len_utf8() + format!("\t{label}:\tA =\t").len();
        assert_eq!(line.props_of_char(value_at).color, Some(ANSWER_COLOUR));
        assert_eq!(line.props_of_char(a + OBJ.len_utf8() + 1).color, None);
        assert!(value_at < b);
        // Right-aligned in columns, with room for a handwritten value 8 mm tall.
        let tabs = line.props.tabs.clone().unwrap();
        assert_eq!(tabs.len(), 4);
        assert!(tabs.windows(2).all(|w| w[0].pos < w[1].pos), "{tabs:?}");
        assert_eq!(line.props.line_spacing, Some(wordcraft_doc::props::LineSpacing::Exactly(LINE_PITCH_PT)));
        const { assert!(LINE_PITCH_PT >= 8.0 * PT_PER_MM) };
        assert!(t.iter().any(|x| x.as_str() == "A = 15 cm²"), "{t:?}");
        // The students' copy: the working hidden, the line with a blank and the unit, in black.
        run(&mut s, "exercise.show", json!({"solution": false}));
        let st = run(&mut s, "exercise.questions", json!({"exercise": 1}));
        assert_eq!(st["questions"][0]["line"], format!("A = {BLANK} cm²"), "{st}");
        let line = line_para(&s);
        assert_eq!(line.plain_text(), format!("\t{label}:\tA =\t\tcm²"));
        // The blank is an underscore leader up to the unit.
        assert_eq!(line.props.tabs.as_ref().unwrap()[3].leader, wordcraft_doc::props::TabLeader::Underscore);
        assert!(line.runs.iter().all(|r| r.props.color.is_none()), "the blank is not coloured");
        let p = s.doc.body.get(space(&s, 0)).and_then(|b| b.as_para()).unwrap();
        assert!(p.runs.iter().all(|r| r.props.hidden == Some(true)), "the working is hidden");
        // Variant B: the result follows.
        run(&mut s, "exercise.show", json!({"solution": true}));
        run(&mut s, "exercise.variant", json!({"exercise": 1, "active": 1}));
        let st = run(&mut s, "exercise.questions", json!({"exercise": 1}));
        assert_eq!(st["questions"][0]["line"], "A = 24 cm²", "{st}");
        // Saved and opened again, the question keeps its mode.
        let bytes = crate::io::save_bytes("c.xmath", &s.doc).unwrap();
        let mut s2 = Session::new(crate::io::open_bytes("c.xmath", &bytes).unwrap());
        let st = run(&mut s2, "exercise.questions", json!({"exercise": 1}));
        assert_eq!(st["questions"][0]["type"], "calc", "{st}");
    }

    #[test]
    fn only_the_last_calculation_gets_a_result_line() {
        let mut s = session();
        run(&mut s, "exercise.insert", json!({"kind": "calc", "questions": [{"text": "Area e perimetro del rettangolo.", "points": 2}]}));
        let data = json!({
            "items": [
                {"symbol": "b", "description": "base", "unit": "cm", "values": ["5"]},
                {"symbol": "h", "description": "altezza", "unit": "cm", "values": ["3"]}
            ],
            "variants": ["A"],
            "active": 0
        });
        run(&mut s, "exercise.setData", json!({"data": data}));
        let at = space(&s, 0);
        s.sel = crate::Selection::caret(wordcraft_doc::Pos::new(StoryRef::Body, super::super::body_path(at), OBJ.len_utf8()));
        // A and d are working. P is the final result.
        for (k, line) in ["A = b·h = cm^2", "d = b + h =", "P = 2·d ="].iter().enumerate() {
            if k > 0 {
                run(&mut s, "text.newParagraph", json!({}));
            }
            run(&mut s, "calc.insert", json!({"text": line, "display": true}));
        }
        let st = run(&mut s, "exercise.questions", json!({"exercise": 1}));
        assert_eq!(st["questions"][0]["lines"], json!(["P = 16 cm"]), "{st}");
        assert!(texts(&s).iter().any(|x| x == "P = 16 cm"), "{:?}", texts(&s));
        // The answer control still closes after the last line, and survives a round of undo.
        let ranges = s.doc.control_ranges(StoryRef::Body);
        let answer = ranges.iter().find(|r| r.control.tag == TAG_ANSWER).unwrap();
        let last = s.doc.body.iter().rposition(|b| b.as_para().is_some_and(|p| span(p, TAG_LINE).is_some())).unwrap();
        assert_eq!(answer.end.path.0.first().copied(), Some(u32::try_from(last).unwrap()));
        run(&mut s, "exercise.show", json!({"solution": false}));
        let st = run(&mut s, "exercise.questions", json!({"exercise": 1}));
        assert_eq!(st["questions"][0]["lines"], json!([format!("P = {BLANK} cm")]), "{st}");
    }

    #[test]
    fn line_texts() {
        let opts = strix_calc::Options::default();
        assert_eq!(line_text(Some("A = 15 cm²"), false, None, &opts), format!("A = {BLANK} cm²"));
        assert_eq!(line_text(Some("x = 2.5"), false, None, &opts), format!("x = {BLANK}"));
        assert_eq!(line_text(Some("⚠ unknown b"), false, None, &opts), BLANK);
        assert_eq!(line_text(None, true, None, &opts), BLANK);
        assert_eq!(line_text(Some("M = 30.375 kN·m"), true, None, &opts), "M = 30.375 kN·m");
        // Hidden, the working never shows: a plain name alone, the unit after the number.
        assert_eq!(line_text(Some("A = b·h = 15 cm²"), false, None, &opts), format!("A = {BLANK} cm²"));
        assert_eq!(line_text(Some("b·h = 15 cm²"), false, None, &opts), format!("{BLANK} cm²"));
        assert_eq!(line_text(Some("M_Ed = 1 500 kN·m"), false, None, &opts), format!("M_Ed = {BLANK} kN·m"));
        assert_eq!(line_text(Some("M = 1\u{2009}500 kN·m"), false, None, &opts), format!("M = {BLANK} kN·m"));
        assert_eq!(line_text(Some("F = 1,5·10³ N"), false, None, &opts), format!("F = {BLANK} N"));
        assert_eq!(line_text(Some("x = -2.5e3 m"), false, None, &opts), format!("x = {BLANK} m"));
        assert_eq!(line_text(Some("E = 210000 N/mm²"), false, None, &opts), format!("E = {BLANK} N/mm²"));
        assert_eq!(line_text(Some("α = 30 °"), false, None, &opts), format!("α = {BLANK} °"));
    }

    #[test]
    fn one_quiz_mixes_the_modes_and_a_drawing_hides_with_the_solution() {
        let mut s = session();
        run(
            &mut s,
            "exercise.insert",
            json!({"kind": "open", "questions": [
                {"text": "Che cos'è un rettangolo?", "points": 1},
                {"text": "Un quadrato è un rettangolo.", "type": "trueFalse", "correct": 1, "points": 1},
                {"text": "Calcola il perimetro.", "type": "calc", "points": 2},
                {"text": "Disegna il rettangolo e quotalo.", "type": "drawing", "points": 3}
            ]}),
        );
        let st = run(&mut s, "exercise.questions", json!({"exercise": 1}));
        let types: Vec<&str> = st["questions"].as_array().unwrap().iter().map(|q| q["type"].as_str().unwrap()).collect();
        assert_eq!(types, ["open", "choice", "calc", "drawing"], "{st}");
        assert_eq!(st["questions"][3]["height"], json!(8.0), "{st}");
        assert_eq!(st["total"], json!(7.0));
        // The drawing question holds the solution's CAD drawing in its space.
        let has_cad = |s: &Session| {
            let p = s.doc.body.get(space(s, 2)).and_then(|b| b.as_para()).unwrap();
            p.objects.iter().any(|o| matches!(o, InlineObject::Graphic { graphic, .. } if graphic.kind == wordcraft_doc::graphic::GraphicKind::Cad))
        };
        assert!(has_cad(&s));
        // The students' copy: the drawing is hidden text (left out of the page), the space stays.
        run(&mut s, "exercise.show", json!({"solution": false}));
        let p = s.doc.body.get(space(&s, 2)).and_then(|b| b.as_para()).unwrap();
        assert!(p.props.graph.is_some());
        assert!(p.runs.iter().all(|r| r.props.hidden == Some(true)));
        assert!(has_cad(&s));
        // A question added in another mode takes that mode's space.
        run(&mut s, "exercise.show", json!({"solution": true}));
        run(&mut s, "exercise.addQuestion", json!({"type": "calc"}));
        let st = run(&mut s, "exercise.questions", json!({"exercise": 1}));
        assert_eq!(st["questions"][4]["type"], "calc", "{st}");
        assert_eq!(st["questions"][4]["height"], json!(4.0), "{st}");
        run(&mut s, "exercise.addQuestion", json!({"type": "drawing"}));
        let st = run(&mut s, "exercise.questions", json!({"exercise": 1}));
        assert_eq!(st["questions"][5]["type"], "drawing", "{st}");
        let p = s.doc.body.get(space(&s, 4)).and_then(|b| b.as_para()).unwrap();
        assert!(p.objects.iter().any(|o| matches!(o, InlineObject::Graphic { .. })), "the added drawing question has its drawing");
        // The summary: the true/false's answer and the calculations without a result.
        let t = texts(&s);
        assert!(t.contains(&"b) V".to_string()), "{t:?}");
        assert!(t.contains(&"c) risultato non indicato".to_string()), "{t:?}");
    }

    #[test]
    fn hostile_params_never_panic() {
        let mut s = session();
        run(&mut s, "exercise.insert", json!({"kind": "choice"}));
        for v in [
            json!({"points": -5}),
            json!({"points": "x"}),
            json!({"height": 1e30}),
            json!({"height": -1}),
            json!({"spacing": f64::MAX}),
            json!({"correct": [0, 99, "ZZ", null]}),
            json!({"question": 0, "points": 1}),
            json!({"question": 999, "points": 1}),
            json!({"exercise": 99}),
            json!({"type": 3}),
        ] {
            let _ = s.run("exercise.questions", &v);
        }
        for v in [
            json!({"kind": "nope"}),
            json!({"kind": "calc", "questions": [{"type": 7}, {"type": "drawing", "drawing": "{bad"}, {"type": "x", "drawing": {"bad": 1}}]}),
            json!({"kind": "drawing", "questions": [{"height": 1e30}, {"drawing": null}]}),
            json!({"kind": "open", "questions": [1, null, {"height": "x"}]}),
            json!({"kind": "choice", "questions": [{"choices": [1, 2]}]}),
        ] {
            let _ = s.run("exercise.insert", &v);
        }
        let _ = s.run("exercise.addQuestion", &json!({"choices": "x", "correct": {}}));
    }

    #[test]
    fn quiz_data_block_inserts_and_removes() {
        let mut s = session();
        run(&mut s, "exercise.insert", json!({"kind": "calc", "questions": [{"text": "Calcola A.", "points": 2}]}));
        let has_data_ctl = |s: &Session| s.doc.control_ranges(StoryRef::Body).iter().any(|r| r.control.tag == super::super::TAG_DATA);
        assert!(!has_data_ctl(&s));

        run(
            &mut s,
            "exercise.setData",
            json!({"exercise": 1, "data": {"items": [{"symbol": "b", "description": "base", "unit": "cm", "values": ["5"]}], "variants": ["A"], "active": 0}}),
        );
        assert!(has_data_ctl(&s), "non-empty data on a quiz inserts TAG_DATA");
        let at = space(&s, 0);
        s.sel = crate::Selection::caret(wordcraft_doc::Pos::new(StoryRef::Body, super::super::body_path(at), OBJ.len_utf8()));
        run(&mut s, "calc.insert", json!({"text": "A = 2 * b = cm"}));
        assert_eq!(run(&mut s, "exercise.questions", json!({"exercise": 1}))["questions"][0]["line"], "A = 10 cm");

        // New values: the data part and the result follow.
        run(
            &mut s,
            "exercise.setData",
            json!({"exercise": 1, "data": {"items": [{"symbol": "b", "description": "base", "unit": "cm", "values": ["7"]}], "variants": ["A"], "active": 0}}),
        );
        assert!(has_data_ctl(&s));
        assert_eq!(run(&mut s, "exercise.questions", json!({"exercise": 1}))["questions"][0]["line"], "A = 14 cm");

        // Emptying items removes TAG_DATA cleanly.
        run(&mut s, "exercise.setData", json!({"exercise": 1, "data": {"items": [], "variants": ["A"], "active": 0}}));
        assert!(!has_data_ctl(&s));
    }

    #[test]
    fn question_mode_converts_in_place_preserving_working_and_options() {
        let mut s = session();
        run(
            &mut s,
            "exercise.insert",
            json!({"kind": "open", "questions": [
                {"text": "Calcola la forza.", "points": 3, "height": 5, "grid": false},
                {"text": "Il rame conduce?", "type": "trueFalse", "correct": 1, "points": 1}
            ]}),
        );
        // Write an equation in question 1's open space, then convert Open -> Calc -> Open -> Drawing.
        let at = space(&s, 0);
        s.sel = crate::Selection::caret(wordcraft_doc::Pos::new(StoryRef::Body, super::super::body_path(at), OBJ.len_utf8()));
        run(&mut s, "calc.insert", json!({"text": "F = 12 N + 8 N = N"}));
        let st = run(&mut s, "exercise.questionMode", json!({"exercise": 1, "question": 1, "type": "calc"}));
        assert_eq!(st["questions"][0]["type"], "calc");
        assert_eq!(st["questions"][0]["height"], 5.0);
        assert_eq!(st["questions"][0]["grid"], false);
        assert_eq!(st["questions"][0]["points"], 3.0);
        assert_eq!(st["questions"][0]["line"], "F = 20 N");
        assert_eq!(st["questions"][0]["result"], "F = 20 N");

        // Convert Calc -> Open: TAG_LINE disappears, equation and question text stay intact.
        let st = run(&mut s, "exercise.questionMode", json!({"exercise": 1, "question": 1, "type": "open"}));
        assert_eq!(st["questions"][0]["type"], "open");
        assert!(texts(&s).iter().any(|t| t.contains("Calcola la forza........... / 3 pt")));
        assert!(!s.doc.control_ranges(StoryRef::Body).iter().any(|r| r.control.tag == TAG_LINE));
        // Convert back to Calc: existing equation recalculates the result line again!
        let st = run(&mut s, "exercise.questionMode", json!({"exercise": 1, "question": 1, "type": "calc"}));
        assert_eq!(st["questions"][0]["line"], "F = 20 N");

        // Convert Open/Calc -> Drawing: inserts starter CAD once and reports its scale.
        let st = run(&mut s, "exercise.questionMode", json!({"exercise": 1, "question": 1, "type": "drawing"}));
        assert_eq!(st["questions"][0]["type"], "drawing");
        assert!(st["questions"][0]["scale"].as_str().is_some(), "{st}");
        assert!(st["questions"][0]["cadSelect"].is_object(), "{st}");

        // Convert TrueFalse -> Choice on question 2: keeps Vero/Falso and adds 2 blank options.
        let st = run(&mut s, "exercise.questionMode", json!({"exercise": 1, "question": 2, "type": "choice"}));
        assert_eq!(st["questions"][1]["trueFalse"], false);
        assert_eq!(st["questions"][1]["choices"], json!(["Vero", "Falso", "", ""]));
        assert_eq!(st["questions"][1]["correct"], json!(["A"]));

        // Convert Choice -> TrueFalse: drops the 2 trailing empty options, keeping Vero/Falso.
        let st = run(&mut s, "exercise.questionMode", json!({"exercise": 1, "question": 2, "type": "trueFalse"}));
        assert_eq!(st["questions"][1]["trueFalse"], true);
        assert_eq!(st["questions"][1]["choices"], json!(["Vero", "Falso"]));
    }

    /// Found in review (card 3): a multiple choice whose options are True and False on lines of
    /// their own is reported as true or false, yet it shuffles and takes notes per option like
    /// any multiple choice; `inline` tells it from a true or false question answered on its
    /// statement's line, which does neither, so Question Settings offers each what it uses.
    #[test]
    fn true_false_options_on_their_own_lines_are_not_inline() {
        let mut s = session();
        run(
            &mut s,
            "exercise.insert",
            json!({"kind": "choice", "questions": [
                {"text": "Il ferro è un metallo?", "choices": ["Vero", "Falso"], "correct": 1},
                {"text": "L'aria è un solido.", "type": "trueFalse", "correct": 2}
            ]}),
        );
        let st = run(&mut s, "exercise.questions", json!({"exercise": 1}));
        let (lines, inline) = (&st["questions"][0], &st["questions"][1]);
        assert_eq!((&lines["trueFalse"], &lines["inline"]), (&json!(true), &json!(false)), "{st}");
        assert_eq!((&inline["trueFalse"], &inline["inline"]), (&json!(true), &json!(true)), "{st}");
        // What the options on their own lines use works: they shuffle and keep their notes.
        let st = run(&mut s, "exercise.questions", json!({"exercise": 1, "question": 1, "shuffleChoices": true, "rationales": ["Sì", null]}));
        assert_eq!(st["questions"][0]["shuffleChoices"], true, "{st}");
        assert_eq!(st["questions"][0]["rationales"], json!(["Sì", null]), "{st}");
    }

    #[test]
    fn problem_question_points_feed_scores_and_one_by_one_shows_total() {
        let mut s = session();
        run(&mut s, "document.setText", json!({"text": "Momento di valutazione"}));
        run(&mut s, "caret.docEnd", json!({}));
        run(&mut s, "exercise.insert", json!({"title": "Cinematica", "questions": ["Calcola la velocità.", "Calcola lo spazio."]}));
        run(&mut s, "caret.docStart", json!({}));
        run(&mut s, "exercise.scores", json!({"on": true}));

        // Assign points to subquestions a) and b) of the problem.
        let st = run(&mut s, "exercise.questionPoints", json!({"exercise": 1, "question": 1, "points": 2}));
        assert_eq!(st["total"], 2.0);
        let st = run(&mut s, "exercise.questionPoints", json!({"exercise": 1, "question": 2, "points": 3.5}));
        assert_eq!(st["total"], 5.5);

        // Question paragraphs show `(2 punti)` and `(3,5 punti)`, while repeated prompts in the solution do NOT.
        let all = texts(&s);
        assert!(all.iter().any(|t| t == "Calcola la velocità........... / 2 pt"), "{all:?}");
        assert!(all.iter().any(|t| t == "Calcola lo spazio........... / 3,5 pt"), "{all:?}");
        assert!(all.iter().any(|t| t == "a) Calcola la velocità."), "{all:?}");
        assert!(!all.iter().any(|t| t == "a) Calcola la velocità........... / 2 pt"), "prompts omit points suffix: {all:?}");

        // 1 exercise x 1 criterion scores table gets the sum (5,5) AND shows the Total summary row!
        let sc = run(&mut s, "exercise.scores", json!({}));
        assert_eq!(sc["points"], json!([[5.5]]));
        let tbl = s.doc.body.iter().find_map(|b| b.as_table()).unwrap();
        let rows: Vec<Vec<String>> =
            tbl.rows.iter().map(|r| r.cells.iter().map(|c| super::super::plain(c.blocks[0].as_para().unwrap())).collect()).collect();
        assert_eq!(rows, vec![vec!["Esercizio", "Punti"], vec!["1", "", "5,5"], vec!["Totale", "", "5,5"]]);

        // Clearing points removes TAG_POINTS cleanly, leaving the classic format.
        run(&mut s, "exercise.questionPoints", json!({"exercise": 1, "question": 1, "points": null}));
        run(&mut s, "exercise.questionPoints", json!({"exercise": 1, "question": 2, "points": null}));
        assert!(texts(&s).iter().any(|t| t == "Calcola la velocità."));
        assert!(!s.doc.control_ranges(StoryRef::Body).iter().any(|r| r.control.tag == TAG_POINTS));
    }
}
