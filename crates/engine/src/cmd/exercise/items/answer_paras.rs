//! The paragraphs of a quiz answer: an open answer's space and a multiple choice's options
//! with their check boxes.

use std::sync::Arc;

use wordcraft_doc::control::ControlKind;
use wordcraft_doc::para::OBJ;
use wordcraft_doc::{Block, InlineObject, Paragraph};

use super::{
    Answer, CHECKED, CORRECT_EL, MAX_CHOICES, Mode, SHOWN_EL, STYLE_CHOICE, TAG_BOX, UNCHECKED, check_box, control_at_mut, is_correct, set_content,
    span, trailing_outer_ends,
};
use crate::Session;

/// One paragraph of an open answer: the first holds the space (its graph paper as the settings
/// say), the text is hidden while the answers are; whether it changed.
pub(super) fn open_para(block: &mut Arc<Block>, set: &Answer, first: bool, shown: bool) -> bool {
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
pub(super) fn choice_para(block: &mut Arc<Block>, shown: bool) -> bool {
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
    let rationale = crate::cmd::exercise::items_ext::read_rationale(control);
    // Shown since the last update: the box is the truth (a click on it changes the answer);
    // just shown again, the mark; hidden: always empty.
    let correct_now = if shown && was_shown { checked } else { correct };
    let checked_now = shown && correct_now;
    let symbol = if checked_now { CHECKED } else { UNCHECKED }.to_string();
    let box_same =
        correct_now == correct && checked_now == checked && was_shown == shown && p.text.get(a + OBJ.len_utf8()..b) == Some(symbol.as_str());
    let rat_same = match (span(p, crate::cmd::exercise::items_ext::TAG_RATIONALE), rationale.as_deref()) {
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
    touched |= crate::cmd::exercise::items_ext::sync_rationale_para(p, rationale.as_deref(), shown, span, trailing_outer_ends);
    if touched {
        p.touch();
    }
    touched
}

/// The text of an option, without its box or diagnostic rationale.
pub(crate) fn choice_text(p: &Paragraph) -> String {
    let after = span(p, TAG_BOX).map_or(0, |(_, b)| b + OBJ.len_utf8());
    let end = span(p, crate::cmd::exercise::items_ext::TAG_RATIONALE).map_or(p.text.len(), |(ra, _)| ra);
    if end <= after {
        return String::new();
    }
    p.text.get(after..end).unwrap_or_default().chars().filter(|&c| c != OBJ).collect::<String>().trim().to_string()
}

/// The options of an answer with whether each is correct.
pub(crate) fn choices(s: &Session, (a, b): (usize, usize)) -> Vec<(String, bool)> {
    if let Some(cs) = crate::cmd::exercise::true_false::choices(s, (a, b)) {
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
pub(super) fn canonical_choice_texts(s: &Session, (a, b): (usize, usize)) -> Vec<String> {
    if let Some(cs) = crate::cmd::exercise::true_false::choices(s, (a, b)) {
        return cs.into_iter().map(|(t, _)| t).collect();
    }
    let mut found: Vec<(usize, String)> = (a..=b)
        .filter_map(|i| s.doc.body.get(i).and_then(|b| b.as_para()))
        .filter(|p| p.props.style.as_deref() == Some(STYLE_CHOICE))
        .take(MAX_CHOICES)
        .enumerate()
        .map(|(shown, p)| {
            let idx = span(p, TAG_BOX).and_then(|(at, _)| match p.object_at(at) {
                Some(InlineObject::ControlStart { control }) => crate::cmd::exercise::items_ext::read_choice_idx(control),
                _ => None,
            });
            (idx.unwrap_or(shown), choice_text(p))
        })
        .collect();
    found.sort_by_key(|(idx, _)| *idx);
    found.into_iter().map(|(_, t)| t).collect()
}

/// The optional teacher diagnostic rationale stored on each option in `(a, b)`.
pub(crate) fn rationales_of(s: &Session, (a, b): (usize, usize)) -> Vec<Option<String>> {
    if let Some(rs) = crate::cmd::exercise::true_false::rationales(s, (a, b)) {
        return rs;
    }
    (a..=b)
        .filter_map(|i| s.doc.body.get(i).and_then(|b| b.as_para()))
        .filter(|p| p.props.style.as_deref() == Some(STYLE_CHOICE))
        .take(MAX_CHOICES)
        .map(|p| {
            span(p, TAG_BOX).and_then(|(at, _)| match p.object_at(at) {
                Some(InlineObject::ControlStart { control }) => crate::cmd::exercise::items_ext::read_rationale(control),
                _ => None,
            })
        })
        .collect()
}

/// The upper-case letter of option `k` (0-based): `A`, `B`…
pub(super) fn letter(k: usize) -> String {
    crate::cmd::exercise::letter(k).to_ascii_uppercase()
}

/// The correct options of a multiple choice answer `r` by their letters (`A`, `C`); a true/false
/// question's by the initials its header shows in the exercise's language (`V`/`F`, `T`/`F`,
/// `W`/`F`).
pub(crate) fn correct_letters(s: &Session, r: (usize, usize), true_false: bool, w: &crate::cmd::exercise::words::Words) -> Vec<String> {
    let tf = true_false || crate::cmd::exercise::true_false::choices(s, r).is_some();
    choices(s, r)
        .iter()
        .enumerate()
        .filter(|(_, c)| c.1)
        .map(|(j, _)| if tf { crate::cmd::exercise::true_false::column_letter(w, j).unwrap_or_else(|| letter(j)) } else { letter(j) })
        .collect()
}
