//! Converting a quiz question from one mode to another in place (`exercise.questionMode`),
//! keeping its question paragraph and what its answer had that the new mode can use.

use std::sync::Arc;

use serde_json::{Value, json};
use wordcraft_doc::control::{ContentControl, ControlKind, ControlLock};
use wordcraft_doc::para::OBJ;
use wordcraft_doc::props::{CharProps, NumRef};
use wordcraft_doc::{Block, InlineObject, Paragraph, StoryRef, para_block};

use super::{
    Answer, BLANK, CORRECT_EL, Mode, STYLE_ANSWER, STYLE_CHOICE, TAG_ANSWER, TAG_BOX, TAG_LINE, UNCHECKED, add_choice_list, canonical_choice_texts,
    check_box, choice_text, choices, clip_items, control_at_mut, correct_list, items, question_at_caret, question_blocks, result_line_para, span,
    state, trailing_outer_ends, write_answer,
};
use crate::cmd::exercise::{control, para, scan};
use crate::{CmdError, CmdResult, Session, p};

/// Applies `exercise.questions`' `correct` and `rationales` (`v`) to the options of answer
/// `(a, b)`: the correct boxes, ticked, and each option's rationale (`shown`: answers shown).
pub(super) fn apply_choice_edits(s: &mut Session, (a, b): (usize, usize), v: &Value, shown: bool) {
    let want_correct = v.get("correct").map(|_| correct_list(v));
    if crate::cmd::exercise::true_false::apply_correct(s, (a, b), want_correct.as_deref()) {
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
                crate::cmd::exercise::items_ext::write_rationale(c, rv.as_str());
            }
            let rat_now = crate::cmd::exercise::items_ext::read_rationale(c);
            crate::cmd::exercise::items_ext::sync_rationale_para(p, rat_now.as_deref(), shown, span, trailing_outer_ends);
            p.touch();
        }
        k += 1;
    }
}

/// How many control ends the blocks `a..=b` close beyond the controls they open: the enclosing
/// controls (exercise, questions, subdocument) that end with the answer.
pub(crate) fn outer_ends_after_answer(s: &Session, a: usize, b: usize) -> usize {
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

/// The option paragraphs of a multiple-choice answer: the first opens `answer`, each starts with
/// its check box (and rationale), the last closes the answer and `outer` enclosing controls.
pub(crate) fn build_choice_paras(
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
        crate::cmd::exercise::items_ext::write_choice_idx(&mut cb, k);
        crate::cmd::exercise::items_ext::write_rationale(&mut cb, rationale.as_deref());
        let _ = p.insert_object(lead, InlineObject::ControlStart { control: Box::new(cb) }, &props);
        let _ = p.insert_text(lead + OBJ.len_utf8(), &UNCHECKED.to_string(), &props);
        let end = lead + OBJ.len_utf8() + UNCHECKED.len_utf8();
        let _ = p.insert_object(end, InlineObject::ControlEnd, &props);
        let _ = p.insert_text(end + OBJ.len_utf8(), " ", &props);
        crate::cmd::exercise::items_ext::sync_rationale_para(&mut p, rationale.as_deref(), true, span, trailing_outer_ends);
        out.push(p);
    }
    out
}

/// `exercise.questionMode`: converts an existing quiz question in place between `open`, `choice`,
/// `trueFalse`, `calc`, and `drawing`, keeping its question paragraph (`TAG_ITEM` + `TAG_POINTS`)
/// untouched and preserving existing working/options across compatible modes.
pub(crate) fn set_mode(s: &mut Session, v: &Value) -> CmdResult {
    let ty = p::str(v, "type")
        .ok_or_else(|| CmdError::Params("type: open, choice, trueFalse, calc, drawing, worked, cloze, matching or ordering".into()))?;
    let new_mode = Mode::parse(ty)
        .ok_or_else(|| CmdError::Params("type: open, choice, trueFalse, calc, drawing, worked, cloze, matching or ordering".into()))?;
    let want_tf = ty == "trueFalse";
    let e = crate::cmd::exercise::target(s, v)?;
    let layout = scan(s);
    if layout.exercises.get(e).is_none() {
        return Err(CmdError::Params("no such exercise".into()));
    }
    let w = crate::cmd::exercise::exercise_words(s, &layout, e);
    let its = items(s, &layout, e);
    let q = match p::u64(v, "question") {
        Some(n) if n >= 1 => usize::try_from(n - 1).unwrap_or(usize::MAX),
        Some(_) => return Err(CmdError::Params("question: 1-based".into())),
        None => question_at_caret(s, &layout, e).ok_or_else(|| CmdError::Params("question: which one (1-based)".into()))?,
    };
    let it = its.get(q).ok_or_else(|| CmdError::Params("no such question".into()))?;
    // A true/false question's boxes on its line go back to being its two options first.
    let shown = layout.exercises.get(e).is_some_and(|x| x.show.solution);
    let expanded = if crate::cmd::exercise::true_false::expand(s, it, shown) { items(s, &scan(s), e) } else { Vec::new() };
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
        crate::cmd::exercise::expr::convert_templates_in_para(p);
        for object in &mut p.objects {
            if let InlineObject::ControlStart { control } = object
                && control.tag == crate::cmd::exercise::expr::TAG_EXPR
            {
                control.tag = crate::cmd::exercise::stem_items::TAG_BLANK.into();
            }
        }
    }
    s.touch();
    if new_mode == Mode::Drawing {
        ensure_drawing_starter(s, e, q, set.height)?;
    }
    crate::cmd::exercise::update(s);
    crate::cmd::calc::recalculate_now(s);
    crate::cmd::exercise::update(s);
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
        crate::cmd::exercise::take_last_end(last_p)?;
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
    s.doc.body.insert(a, para_block(crate::cmd::exercise::stem_items::ordering::answer_para(STYLE_ANSWER, answer, set.items.len(), 0)));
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
    if !crate::cmd::exercise::stem_items::ordering::has_rows(s, (a, a)) {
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

/// Converts answer `(a, b)` between modes without options (open, calculation, drawing, matching,
/// ordering), keeping the working where the new mode can use it.
fn convert_non_choice(s: &mut Session, (a, mut b): (usize, usize), outer: usize, new_mode: Mode, set: &Answer) -> Result<(), CmdError> {
    // A matching's or an ordering's generated rows go with it: the answer part is made anew, as
    // it is for one.
    let was_matching = (a..=b)
        .any(|i| s.doc.body.get(i).and_then(|bl| bl.as_para()).is_some_and(|p| span(p, crate::cmd::exercise::stem_items::TAG_MATCH_ROW).is_some()))
        || crate::cmd::exercise::stem_items::ordering::has_rows(s, (a, b));
    if matches!(new_mode, Mode::Matching | Mode::Ordering) || was_matching {
        let w = crate::cmd::exercise::words(s);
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

/// Converts a multiple-choice answer `(a, b)` to a true/false question (`want_tf`) or back,
/// keeping its options where they fit.
fn convert_choice_submode(
    s: &mut Session,
    (a, mut b): (usize, usize),
    outer: usize,
    want_tf: bool,
    set: &Answer,
    w: &'static crate::cmd::exercise::words::Words,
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
            crate::cmd::exercise::items_ext::write_choice_idx(&mut cb, cs.len() + k);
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
    w: &'static crate::cmd::exercise::words::Words,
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

fn convert_from_choice(
    s: &mut Session,
    (a, b): (usize, usize),
    outer: usize,
    new_mode: Mode,
    set: &Answer,
    w: &'static crate::cmd::exercise::words::Words,
) {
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
            s.sel = crate::Selection::caret(wordcraft_doc::Pos::new(StoryRef::Body, crate::cmd::exercise::body_path(a2), OBJ.len_utf8()));
            crate::cmd::cad::insert(s, &json!({}))?;
            let height = f64::from(height_cm) * 10.0 * 0.9;
            let _ = crate::cmd::cad::scale(s, &json!({"fit": {"height": height}}));
            s.sel = prev_sel;
        }
    }
    Ok(())
}

/// Offset of the start marker of the block control tagged `tag` in `p`.
pub(super) fn span_block(p: &Paragraph, tag: &str) -> Option<usize> {
    p.objects_with_offsets().find_map(|(at, o)| match o {
        InlineObject::ControlStart { control } if control.tag == tag => Some(at),
        _ => None,
    })
}
