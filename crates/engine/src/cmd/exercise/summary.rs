//! The results summary at the end of the document (`strix:results`): one line per result of
//! every exercise, written by [`super::update`].

use wordcraft_doc::control::{ContentControl, ControlLock};
use wordcraft_doc::para::OBJ;
use wordcraft_doc::{Paragraph, para_block};

use super::words::Words;
use super::{Layout, MAX_TEXT, STYLE_HEADING, STYLE_RESULT, TAG_RESULTS, control, items, numbering, opener, para, replace};
use crate::Session;

/// The results of every exercise by exercise and question.
pub(super) type Answers = std::collections::HashMap<(usize, u32), Vec<String>>;

/// `t` with its first letter upper case (`variante A` → `Variante A`).
pub(super) fn capitalized(t: &str) -> String {
    let mut c = t.chars();
    c.next().map_or_else(String::new, |f| f.to_uppercase().chain(c).collect())
}

/// The results of every exercise by exercise and question (`calc_opts`: the calculations'
/// options, [`crate::cmd::calc::options_now`]), as the results summary has them.
pub(super) fn answers_now(s: &Session, layout: &Layout, calc_opts: &strix_calc::Options) -> Answers {
    let mut answers = Answers::new();
    for (top, question, text) in crate::cmd::calc::answers(s, calc_opts) {
        if let Some(ex) = layout.parts.get(top).and_then(|(x, _)| *x) {
            answers.entry((ex, question)).or_default().push(text);
        }
    }
    answers
}

/// Whether the summary writes these results as equations: each one `name = value`, none a
/// warning (those stay words).
pub(super) fn summary_math(found: &[String]) -> bool {
    !found.is_empty() && found.iter().all(|f| !f.trim().is_empty() && !f.trim_start().starts_with('⚠'))
}

/// One line of the results summary: its style, its text, whether hidden, the results written as
/// equations after the text.
pub(super) type SummaryLine = (&'static str, String, bool, Vec<String>);

/// The lines of the results summary (`answers`: [`answers_now`]; `w`: the document's words): its
/// heading, then each exercise's head and results. `None` when there is nothing to sum up
/// (drawings, matchings alone).
pub(super) fn summary_lines(s: &Session, layout: &Layout, answers: &Answers, w: &Words) -> Option<Vec<SummaryLine>> {
    // Hidden results are hidden text in the summary; the heading too when every one is hidden.
    // Each line: its style, its text, whether hidden, the results written as equations after the text.
    let mut lines: Vec<SummaryLine> = vec![(STYLE_HEADING, w.results.to_string(), layout.exercises.iter().all(|e| !e.show.results), Vec::new())];
    // Each exercise by its label alone (`Esercizio 1`, as the document numbers them); a lone
    // exercise has no label, so only its variant heads it (when it has several).
    let labels = numbering::current(s);
    let lone = layout.exercises.len() == 1;
    let mut any = false;
    for (n, e) in layout.exercises.iter().enumerate() {
        // A quiz gives its multiple choices' correct options and a line naming each open answer.
        let quiz = e.kind.quiz().then(|| items::summary_lines(s, layout, n, answers, w.no_result));
        if quiz.as_ref().is_some_and(Vec::is_empty) {
            continue;
        }
        any = true;
        let variant = (e.data.variants.len() > 1).then(|| e.data.variants.get(e.data.active)).flatten();
        let head = match (lone, variant) {
            (false, None) => Some(labels.label(n)),
            (false, Some(name)) => Some(format!("{} ({} {name})", labels.label(n), w.variant)),
            (true, Some(name)) => Some(capitalized(&format!("{} {name}", w.variant))),
            (true, None) => None,
        };
        let hide = !e.show.results;
        if let Some(head) = head {
            lines.push((STYLE_RESULT, head, hide, Vec::new()));
        }
        if let Some(quiz) = quiz {
            lines.extend(quiz.into_iter().map(|(l, eqs)| (STYLE_RESULT, l, hide, eqs)));
            continue;
        }
        for (k, q) in e.questions.iter().enumerate() {
            let question = u32::try_from(k + 1).unwrap_or(u32::MAX);
            // Only the question's letter and its result: the question itself is above, in the exercise.
            // The results as equations (subscripts, upright units), like the calculations.
            match answers.get(&(n, question)).filter(|v| !v.is_empty()) {
                Some(found) if summary_math(found) => lines.push((STYLE_RESULT, format!("{} ", q.label), hide, found.clone())),
                Some(found) => lines.push((STYLE_RESULT, format!("{} {}", q.label, found.join("; ")), hide, Vec::new())),
                None => lines.push((STYLE_RESULT, format!("{} {}", q.label, w.no_result), hide, Vec::new())),
            }
        }
    }
    any.then_some(lines)
}

/// Writes the results summary `lines` at the end of the document, in place of the one there
/// (`calc_opts`: the calculations' options, for its equations). Returns whether anything changed.
pub(super) fn write_summary(s: &mut Session, layout: &Layout, lines: &[SummaryLine], calc_opts: &strix_calc::Options, w: &Words) -> bool {
    let mut changed = false;
    let ctl = layout
        .results
        .and_then(|(from, _)| opener(s, from, TAG_RESULTS))
        .unwrap_or_else(|| control(TAG_RESULTS, w.results, ControlLock::SdtContentLocked));
    let n = lines.len();
    let mut first = Some(ctl);
    let unit_color = crate::cmd::calc::unit_color_of(s);
    let mut new: Vec<Paragraph> = lines
        .iter()
        .enumerate()
        .map(|(i, (style, text, hide, eqs))| {
            let opens: Vec<ContentControl> = first.take().into_iter().collect();
            let lead = opens.len() * OBJ.len_utf8();
            // The equations go after the text, `; ` between them: the separators are written
            // first, each equation inserted at its place from the last.
            let joints = "; ".repeat(eqs.len().saturating_sub(1));
            let mut p = para(style, &format!("{text}{joints}"), opens, usize::from(i + 1 == n), None);
            let props = p.runs.first().map(|r| r.props.clone()).unwrap_or_default();
            let at = lead.saturating_add(text.chars().filter(|&c| c != OBJ && c != '\n').take(MAX_TEXT).map(char::len_utf8).sum::<usize>());
            for (k, eq) in eqs.iter().enumerate().rev() {
                let obj = crate::cmd::calc::shown_equation(eq, calc_opts, unit_color);
                let _ = p.insert_object(at.saturating_add(k.saturating_mul("; ".len())), obj, &props);
            }
            if *hide {
                for r in &mut p.runs {
                    r.props.hidden = Some(true);
                }
                p.mark.hidden = Some(true);
            }
            p
        })
        .collect();
    // The summary keeps its Page break before (exercise.pageBreaks `beforeResults`).
    let new_page = layout.results.and_then(|(from, _)| s.doc.body.get(from)).and_then(|b| b.as_para()).and_then(|p| p.props.page_break_before);
    if let Some(p) = new.first_mut() {
        p.props.page_break_before = new_page;
    }
    match layout.results {
        // Kept at the very end: one summary for every exercise.
        Some((from, to)) if to + 1 == s.doc.body.len() => changed |= replace(s, from, to, new),
        Some((from, to)) => {
            s.doc.body.drain(from..=to);
            s.doc.body.extend(new.into_iter().map(para_block));
            changed = true;
        }
        None => {
            s.doc.body.extend(new.into_iter().map(para_block));
            changed = true;
        }
    }
    changed
}
