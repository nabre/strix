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

mod answer_paras;
mod command;
mod convert;
mod result_line;

use answer_paras::{canonical_choice_texts, choice_para, letter, open_para};
pub(crate) use answer_paras::{choice_text, choices, correct_letters, rationales_of};
pub(crate) use command::{command, set_question_points};
use command::{question_at_caret, state};
use convert::{apply_choice_edits, span_block};
pub(crate) use convert::{build_choice_paras, outer_ends_after_answer, set_mode};
use result_line::mark_result;
pub(crate) use result_line::{line_text, line_values, result_lines, text_width_at};

use super::ctl_el;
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
    /// The kind's name, as commands take and report it (`problem`, `open`, `choice`).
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
    ctl_el::attr(ctl, KIND_EL, "val").and_then(|v| Kind::parse(&v)).unwrap_or_default()
}

fn write_kind(ctl: &mut ContentControl, k: Kind) {
    if k == Kind::Problem {
        ctl_el::remove(ctl, KIND_EL);
    } else {
        ctl_el::write_attrs(ctl, KIND_EL, &[("val", k.name().to_string())]);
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
    /// The mode's name, as commands take and report it (`open`, `choice`, `calc`…).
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

/// The settings kept on an answer control (the defaults when none or unreadable).
pub(super) fn read_answer(ctl: &ContentControl) -> Answer {
    ctl_el::read_json::<Answer>(ctl, ANSWER_EL).unwrap_or_default().sanitized()
}

fn write_answer(ctl: &mut ContentControl, a: &Answer) {
    let _ = ctl_el::write_json(ctl, ANSWER_EL, a);
}

/// An inline control (`block` off).
fn inline(tag: &str, title: &str, lock: ControlLock) -> ContentControl {
    let mut c = control(tag, title, lock);
    c.block = false;
    c
}

/// A new option check box, marked correct (`correct`) and ticked (`checked`) as given.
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

/// Whether the option check box `c` is marked as a correct option.
pub(super) fn is_correct(c: &ContentControl) -> bool {
    c.extra.iter().any(|x| x == CORRECT_EL)
}

fn read_points_ctl(ctl: &ContentControl) -> Option<f64> {
    ctl_el::attr(ctl, POINTS_EL, "val")?.parse::<f64>().ok().filter(|v| v.is_finite()).map(|v| v.clamp(0.0, MAX_POINTS))
}

fn write_points_ctl(ctl: &mut ContentControl, pts: Option<f64>) {
    match pts.filter(|v| v.is_finite()).map(|v| v.clamp(0.0, MAX_POINTS)) {
        Some(v) => ctl_el::write_attrs(ctl, POINTS_EL, &[("val", v.to_string())]),
        None => ctl_el::remove(ctl, POINTS_EL),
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

#[cfg(test)]
mod tests;
