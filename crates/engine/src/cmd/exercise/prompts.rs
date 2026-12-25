//! The questions repeated in each solution: one read-only `strix:exercise.prompt` per question,
//! rebuilt by [`update_prompts`] while the working written under each one stays with it.

use std::sync::Arc;

use wordcraft_doc::control::ContentControl;
use wordcraft_doc::para::OBJ;
use wordcraft_doc::{Block, InlineObject, Paragraph, para_block};

use super::{Exercise, LEVEL_INDENT, Question, STYLE_HEADING, STYLE_PROMPT, TAG_PROMPT, opener, para, plain, replace};
use crate::Session;

/// The repeated question `q`: its own read-only control, indented like its list.
fn prompt_para(ctl: &ContentControl, q: Option<&Question>) -> Paragraph {
    let text = q.map(|q| format!("{} {}", q.label, q.text)).unwrap_or_default();
    let mut p = para(STYLE_PROMPT, &text, vec![ctl.clone()], 1, None);
    if let Some(q) = q.filter(|q| q.level > 0) {
        p.props.indent_left = Some(LEVEL_INDENT * f32::from(q.level));
    }
    p
}

/// The question text a prompt paragraph repeats (without its label).
fn prompt_text(s: &Session, i: usize) -> Option<String> {
    match s.doc.body.get(i).map(|b| &**b) {
        Some(Block::Para(p)) => Some(plain(p).split_once(' ').map(|(_, t)| t.trim().to_string()).unwrap_or_default()),
        _ => None,
    }
}

/// Pairs of (prompt, question) indices in a longest common subsequence of equal texts.
fn matched(old: &[String], new: &[&str]) -> Vec<(usize, usize)> {
    let (n, m) = (old.len(), new.len());
    let mut t = vec![vec![0u16; m + 1]; n + 1];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            let v = if old.get(i).map(String::as_str) == new.get(j).copied() {
                t.get(i + 1).and_then(|r| r.get(j + 1)).map_or(0, |v| v + 1)
            } else {
                let a = t.get(i + 1).and_then(|r| r.get(j)).copied().unwrap_or(0);
                let b = t.get(i).and_then(|r| r.get(j + 1)).copied().unwrap_or(0);
                a.max(b)
            };
            if let Some(c) = t.get_mut(i).and_then(|r| r.get_mut(j)) {
                *c = v;
            }
        }
    }
    let at = |i: usize, j: usize| t.get(i).and_then(|r| r.get(j)).copied().unwrap_or(0);
    let (mut i, mut j, mut out) = (0, 0, Vec::new());
    while i < n && j < m {
        if old.get(i).map(String::as_str) == new.get(j).copied() {
            out.push((i, j));
            i += 1;
            j += 1;
        } else if at(i + 1, j) >= at(i, j + 1) {
            i += 1;
        } else {
            j += 1;
        }
    }
    out
}

/// Makes the last block of the solution ending at `end` an empty paragraph holding only the
/// control ends, so new prompts can go before it without taking the user's working with them.
/// Returns that block's index.
fn free_end(s: &mut Session, end: usize) -> Option<usize> {
    let Some(Block::Para(last)) = s.doc.body.get(end).map(|b| &**b) else { return None };
    if plain(last).is_empty() && last.objects.iter().all(|o| matches!(o, InlineObject::ControlEnd)) {
        return Some(end);
    }
    let Some(Block::Para(last)) = s.doc.body.get_mut(end).map(Arc::make_mut) else { return None };
    let mut ends = 0;
    while last.text.ends_with(OBJ) && matches!(last.objects.last(), Some(InlineObject::ControlEnd)) && ends < 8 {
        last.text.pop();
        last.objects.pop();
        if let Some(r) = last.runs.last_mut() {
            r.len = r.len.saturating_sub(OBJ.len_utf8());
            if r.len == 0 {
                last.runs.pop();
            }
        }
        ends += 1;
    }
    last.touch();
    s.doc.body.insert(end + 1, para_block(para("Normal", "", Vec::new(), ends, None)));
    Some(end + 1)
}

/// Rebuilds the repeated questions of exercise `e`, one prompt per question. The working the
/// user wrote after a prompt stays with it: a prompt whose question is unchanged keeps its place,
/// a removed question's prompt goes (its working joins the question before), a new question's
/// prompt comes in before the next kept one, with an empty paragraph to write in.
pub(super) fn update_prompts(s: &mut Session, e: &Exercise) -> bool {
    let Some(&(first, _)) = e.prompts.first() else { return false };
    let Some(ctl) = opener(s, first, TAG_PROMPT) else { return false };
    let want: Vec<Option<&Question>> = if e.questions.is_empty() { vec![None] } else { e.questions.iter().map(Some).collect() };
    let mut changed = false;
    // A document from before per-question prompts (one control over all) or a lost layout:
    // the first group is rewritten, one prompt and a paragraph to write in per question.
    if e.prompts.iter().any(|&(a, b)| b > a) {
        let mut new = Vec::new();
        for (k, q) in want.iter().enumerate() {
            new.push(prompt_para(&ctl, *q));
            if k + 1 < want.len() {
                new.push(para("Normal", "", Vec::new(), 0, None));
            }
        }
        for &(a, b) in e.prompts.iter().skip(1).rev() {
            s.doc.body.drain(a..=b);
        }
        return replace(s, first, e.prompts.first().map_or(first, |g| g.1), new);
    }
    let slots: Vec<usize> = e.prompts.iter().map(|g| g.0).collect();
    let texts: Vec<String> = slots.iter().map(|&i| prompt_text(s, i).unwrap_or_default()).collect();
    let wanted: Vec<&str> = want.iter().map(|q| q.map_or("", |q| q.text.as_str())).collect();
    let pairs: Vec<(usize, usize)> = if slots.len() == want.len() || (slots.len() == 1 && texts.first().is_some_and(String::is_empty)) {
        // As many prompts as questions (a question edited in place), or the empty placeholder
        // taking the first question.
        (0..slots.len().min(want.len())).map(|k| (k, k)).collect()
    } else {
        matched(&texts, &wanted)
    };
    // Edits from the bottom up, so the indices above stay valid. A new question goes before the
    // next kept prompt, or at the end of the solution.
    let end = e.solution_blocks.map_or(slots.last().copied().unwrap_or(first), |r| r.1);
    let mut inserts: Vec<(usize, Paragraph)> = Vec::new();
    let mut next_slot: Option<usize> = None;
    // Empty paragraphs that went with a removed prompt: the solution is shorter by them too.
    let mut merged = 0usize;
    for (j, q) in want.iter().enumerate().rev() {
        match pairs.iter().find(|(_, w)| *w == j) {
            Some(&(k, _)) => next_slot = slots.get(k).copied(),
            None => inserts.push((next_slot.unwrap_or(usize::MAX), prompt_para(&ctl, *q))),
        }
    }
    // Kept prompts rewritten in place (labels and texts may change), removed ones dropped.
    for (k, &i) in slots.iter().enumerate().rev() {
        match pairs.iter().find(|(o, _)| *o == k) {
            Some(&(_, j)) => {
                let new = prompt_para(&ctl, want.get(j).copied().flatten());
                changed |= replace(s, i, i, vec![new]);
            }
            None => {
                s.doc.body.remove(i);
                changed = true;
                inserts.iter_mut().for_each(|(at, _)| {
                    if *at != usize::MAX && *at > i {
                        *at -= 1;
                    }
                });
                // Its working joins the question above: an empty paragraph meeting another
                // empty one goes, so no blank line is left over (the one holding the
                // solution's end stays).
                let blank = |s: &Session, k: usize, markers: bool| {
                    matches!(s.doc.body.get(k).map(|b| &**b), Some(Block::Para(p)) if p.text.chars().all(|c| c == OBJ)
                        && (markers || p.objects.is_empty())
                        && p.objects.iter().all(|o| matches!(o, InlineObject::ControlEnd))
                        && p.props.style.as_deref().is_none_or(|st| st == "Normal"))
                };
                // The first question's working, with no question above, goes when empty too.
                let heading =
                    i > 0 && matches!(s.doc.body.get(i - 1).map(|b| &**b), Some(Block::Para(p)) if p.props.style.as_deref() == Some(STYLE_HEADING));
                let gone = if i > 0 && blank(s, i - 1, false) && blank(s, i, true) {
                    Some(i - 1)
                } else if heading && blank(s, i, false) {
                    Some(i)
                } else {
                    None
                };
                if let Some(g) = gone {
                    s.doc.body.remove(g);
                    merged += 1;
                    inserts.iter_mut().for_each(|(at, _)| {
                        if *at != usize::MAX && *at > g {
                            *at -= 1;
                        }
                    });
                }
            }
        }
    }
    if inserts.is_empty() {
        return changed;
    }
    let removed = slots.iter().enumerate().filter(|&(k, &i)| i <= end && !pairs.iter().any(|&(o, _)| o == k)).count();
    let end = end.saturating_sub(removed + merged);
    // At the end, before the paragraph closing the solution.
    let tail = inserts.iter().any(|(at, _)| *at == usize::MAX).then(|| free_end(s, end)).flatten();
    // `inserts` is bottom-up for each anchor: inserting each at its anchor puts them in order.
    for (at, p) in inserts {
        let at = if at == usize::MAX { tail.unwrap_or(end) } else { at };
        if at > s.doc.body.len() {
            continue;
        }
        s.doc.body.insert(at, para_block(p));
        // Room to write: a prompt is never right after or before another one.
        if is_prompt(s, at + 1) {
            s.doc.body.insert(at + 1, para_block(para("Normal", "", Vec::new(), 0, None)));
        }
        if at > 0 && is_prompt(s, at - 1) {
            s.doc.body.insert(at, para_block(para("Normal", "", Vec::new(), 0, None)));
        }
    }
    true
}

/// Whether top-level block `i` is a repeated question.
fn is_prompt(s: &Session, i: usize) -> bool {
    matches!(s.doc.body.get(i).map(|b| &**b), Some(Block::Para(p)) if p.props.style.as_deref() == Some(STYLE_PROMPT))
}
