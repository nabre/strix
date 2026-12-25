//! The paragraph and character styles of exercises, added to a document that lacks them.

use wordcraft_doc::props::{CharProps, NumRef, ParaProps};
use wordcraft_doc::styles::{Style, StyleKind};

use super::{STYLE_DATA, STYLE_FRONT, STYLE_HEADING, STYLE_NOTE, STYLE_PROMPT, STYLE_QUESTION, STYLE_RESULT, STYLE_TITLE, add_title_list, items};
use crate::Session;

/// Adds the exercise styles the document lacks.
pub(super) fn ensure_styles(s: &mut Session) {
    let para_style = |id: &str, name: &str, para: ParaProps, chr: CharProps| Style {
        id: id.into(),
        name: name.into(),
        kind: StyleKind::Paragraph,
        based_on: Some("Normal".into()),
        next: Some("Normal".into()),
        para,
        chr,
        priority: Some(12),
        quick: true,
        ..Default::default()
    };
    let wanted = [
        para_style(
            STYLE_TITLE,
            "Exercise Title",
            ParaProps { space_before: Some(18.0), space_after: Some(6.0), keep_next: Some(true), outline_level: Some(0), ..Default::default() },
            CharProps { bold: Some(true), size: Some(16.0), ..Default::default() },
        ),
        para_style(STYLE_QUESTION, "Exercise Question", ParaProps { space_after: Some(3.0), ..Default::default() }, CharProps::default()),
        para_style(
            STYLE_HEADING,
            "Exercise Heading",
            ParaProps { space_before: Some(12.0), space_after: Some(4.0), keep_next: Some(true), ..Default::default() },
            CharProps { bold: Some(true), size: Some(12.0), ..Default::default() },
        ),
        para_style(
            STYLE_PROMPT,
            "Exercise Prompt",
            ParaProps { space_after: Some(2.0), ..Default::default() },
            // Generated text is not proofed (a lone "a)" is no spelling error).
            CharProps { italic: Some(true), no_proof: Some(true), ..Default::default() },
        ),
        para_style(
            STYLE_DATA,
            "Exercise Data",
            ParaProps { space_after: Some(1.0), ..Default::default() },
            CharProps { no_proof: Some(true), ..Default::default() },
        ),
        para_style(
            STYLE_NOTE,
            "Exercise Note",
            ParaProps { space_after: Some(3.0), indent_left: Some(18.0), ..Default::default() },
            CharProps { italic: Some(true), ..Default::default() },
        ),
        para_style(
            STYLE_FRONT,
            "Exercise Frontispiece",
            ParaProps { align: Some(wordcraft_doc::props::Align::Center), space_before: Some(72.0), space_after: Some(12.0), ..Default::default() },
            CharProps { bold: Some(true), size: Some(20.0), ..Default::default() },
        ),
        para_style(
            items::STYLE_ANSWER,
            "Exercise Answer",
            ParaProps { space_after: Some(6.0), ..Default::default() },
            CharProps { color: Some(items::ANSWER_COLOUR), ..Default::default() },
        ),
        para_style(items::STYLE_CHOICE, "Exercise Option", ParaProps { space_after: Some(2.0), ..Default::default() }, CharProps::default()),
        para_style(
            items::STYLE_LINE,
            "Exercise Result Line",
            ParaProps { space_before: Some(4.0), space_after: Some(6.0), ..Default::default() },
            CharProps { no_proof: Some(true), ..Default::default() },
        ),
        para_style(
            STYLE_RESULT,
            "Exercise Result",
            ParaProps { space_after: Some(2.0), ..Default::default() },
            CharProps { no_proof: Some(true), ..Default::default() },
        ),
    ];
    for st in wanted {
        if s.doc.styles.get(&st.id).is_none() {
            std::sync::Arc::make_mut(&mut s.doc.styles).styles.push(st);
        }
    }
    // The title numbers itself (Esercizio 1., Esercizio 2. …): one list in the style, so every
    // exercise of the document counts on, also in documents made before it was numbered.
    if s.doc.styles.get(STYLE_TITLE).is_some_and(|st| st.para.numbering.is_none())
        && let Ok(num) = add_title_list(s)
        && let Some(st) = std::sync::Arc::make_mut(&mut s.doc.styles).styles.iter_mut().find(|st| st.id == STYLE_TITLE)
    {
        st.para.numbering = Some(NumRef { num, level: 0 });
    }
}
