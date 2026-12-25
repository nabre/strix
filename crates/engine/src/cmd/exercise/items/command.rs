//! The `exercise.questions` and `exercise.questionPoints` commands: a quiz's questions as they
//! are reported, and changes to one question's settings.

use std::sync::Arc;

use serde_json::{Value, json};
use wordcraft_doc::graph_paper::GridLineStyle;
use wordcraft_doc::para::OBJ;
use wordcraft_doc::props::Rgb;
use wordcraft_doc::{Block, InlineObject, StoryRef};

use super::{
    MAX_POINTS, Mode, TAG_ANSWER, apply_choice_edits, apply_settings, choices, control_at_mut, items, letter, line_values, problem_para_points,
    problem_question_text, question_text, rationales_of, set_mode, set_problem_points_para, span_block, total, write_answer,
};
use crate::cmd::exercise::{Layout, scan};
use crate::{CmdError, CmdResult, Session, p};

fn is_tf_choices(cs: &[(String, bool)]) -> bool {
    cs.len() == 2
        && crate::cmd::exercise::words::ALL_WORDS.iter().any(|w| {
            cs[0].0.eq_ignore_ascii_case(w.true_word) && cs[1].0.eq_ignore_ascii_case(w.false_word)
                || cs[0].0.eq_ignore_ascii_case(w.false_word) && cs[1].0.eq_ignore_ascii_case(w.true_word)
        })
}

/// The questions of an exercise as `exercise.questions` reports them.
pub(super) fn state(s: &Session, e: usize) -> Value {
    let layout = scan(s);
    let Some(ex) = layout.exercises.get(e) else { return Value::Null };
    let its = items(s, &layout, e);
    // The question the caret is in (1-based), for the pane to open.
    let current = (crate::cmd::exercise::exercise_at_caret(s) == Some(e)).then(|| question_at_caret(s, &layout, e)).flatten().map(|q| q + 1);
    let mut calc_answers: std::collections::HashMap<u32, String> = Default::default();
    if !ex.kind.quiz() || its.iter().any(|it| it.settings.mode == Mode::Calc) {
        // Each question's last result.
        calc_answers = crate::cmd::exercise::answers_now(s, &layout, &crate::cmd::calc::options_now(s))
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
                        "resultFormat": p.and_then(crate::cmd::exercise::result_format::read),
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
            let text = p.and_then(question_text).or_else(|| p.map(crate::cmd::exercise::plain)).unwrap_or_default();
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
                        o.insert("resultFormat".into(), json!(p.and_then(crate::cmd::exercise::result_format::read)));
                        o.insert("tolerance".into(), json!(it.settings.tolerance));
                        o.insert("expected".into(), json!(it.settings.expected));
                        if let Some((a, _)) = it.answer {
                            let pos = wordcraft_doc::Pos::new(StoryRef::Body, crate::cmd::exercise::body_path(a), OBJ.len_utf8());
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
                            let scale = crate::cmd::calc::resolved_cad(s, &src)
                                .map(|r| r.0.scale)
                                .or_else(|| strix_cad::Drawing::from_json(&src).ok().map(|d| d.scale))
                                .map(strix_cad::scale_text);
                            let path = crate::cmd::exercise::body_path(pi);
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
pub(super) fn question_at_caret(s: &Session, layout: &Layout, e: usize) -> Option<usize> {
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
pub(crate) fn set_question_points(s: &mut Session, v: &Value) -> CmdResult {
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
    let e = crate::cmd::exercise::target(s, v)?;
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
    let format = v.get("resultFormat").map(crate::cmd::exercise::result_format::parse).transpose()?;
    let expected = v.get("expected").map(crate::cmd::exercise::expected::Expected::parse).transpose()?;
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
        let (w, comma) = (crate::cmd::exercise::exercise_words(s, &layout, e), crate::cmd::exercise::scores::comma(s));
        let block = s.doc.body.get_mut(it.question).ok_or_else(|| CmdError::Failed("question vanished".into()))?;
        let Block::Para(p) = Arc::make_mut(block) else { return Err(CmdError::Failed("question vanished".into())) };
        crate::cmd::exercise::result_format::write(p, format.as_ref(), w, comma)?;
        s.touch();
    }
    if !changes {
        crate::cmd::calc::recalculate_now(s);
        crate::cmd::exercise::update(s);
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
        let w = crate::cmd::exercise::exercise_words(s, &layout, e);
        let comma = crate::cmd::exercise::scores::comma(s);
        let q_idx = it.question;
        let block = s.doc.body.get_mut(q_idx).ok_or_else(|| CmdError::Failed("question vanished".into()))?;
        let Block::Para(p) = Arc::make_mut(block) else { return Err(CmdError::Failed("question vanished".into())) };
        set_problem_points_para(p, pts, w, comma);
        s.touch();
        if format.is_some() {
            crate::cmd::calc::recalculate_now(s);
        }
        crate::cmd::exercise::update(s);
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
        crate::cmd::calc::recalculate_now(s);
    }
    crate::cmd::exercise::update(s);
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
