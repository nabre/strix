//! Exercises (docs/exercise.md): a rigid structure for a worked problem, made of locked block
//! content controls so it can't be broken by editing:
//!
//! - the **title** (style Exercise Title), in the exercise control `strix:exercise`: the user's
//!   text, in a control of its own (`strix:exercise.title`) whose placeholder is only the title;
//! - the **statement** (`strix:exercise.text`): free content, laid out with every tool;
//! - the **questions** (`strix:exercise.questions`): paragraphs in the Exercise Question style
//!   are questions, lettered a), b)… and nested up to three levels (a.1), a.1.1)) by their list
//!   level (Tab, Shift+Tab); any other content there (notes in the Exercise Note style, tables,
//!   figures) is free, between the questions;
//! - the **solution** (`strix:exercise.solution`): a heading, then each question repeated
//!   automatically (one read-only `strix:exercise.prompt` per question) followed by its free
//!   working, kept when the questions change; an equation in it is marked as the result of a
//!   question (`Math::answer`, `equation.answer`: by default the question it is worked under);
//! - the **data** (`strix:exercise.data`): the exercise's initial data as equations with their
//!   values in the active variant, generated from the data kept on the exercise control (Data
//!   panel, `exercise.setData`) and editable in place ([`data_line`]); they are the first
//!   parameters of the exercise's sandbox;
//! - one **results summary** (`strix:results`, read-only) at the end of the document, listing
//!   every exercise's questions with the value of their result equations.
//!
//! The automatic parts are rebuilt after every command that changes what they show
//! ([`update`]), like calculations; nothing else is touched.

use std::sync::Arc;

use serde_json::{Value, json};
use wordcraft_doc::control::{ContentControl, ControlKind, ControlLock};
use wordcraft_doc::numbering::ListKind;
use wordcraft_doc::para::OBJ;
use wordcraft_doc::props::{CharProps, NumRef};
use wordcraft_doc::{Block, Document, InlineObject, Paragraph, Run, StoryRef, para_block};

use crate::{CmdError, CmdResult, CommandSpec, Session, p};
use words::Words;

mod archive;
mod archive_bank;
mod breaks;
mod check;
mod ctl_el;
mod data_cmd;
pub mod data_line;
mod delete;
mod dsa;
mod dsa_runs;
mod expected;
pub(crate) mod expr;
mod front;
mod go_working;
pub(crate) mod grading;
mod guard;
mod items;
mod items_ext;
mod language;
mod lms_moodle;
mod numbering;
mod own_lists;
mod pack;
mod prompts;
mod question_line;
pub(crate) mod result_format;
mod results_table;
mod scores;
mod series;
mod show;
mod shown;
pub(crate) mod stem_items;
mod structure;
mod styles;
mod summary;
#[cfg(test)]
mod tests_core;
#[cfg(test)]
mod tests_expr;
#[cfg(test)]
mod tests_phase3;
#[cfg(test)]
mod tests_phase4;
#[cfg(test)]
mod tests_phase5;
#[cfg(test)]
mod tests_units;
mod title_line;
mod total_score;
mod true_false;
mod variant_summary;
mod variants_gen;
mod word_blank;
mod words;
pub use data_cmd::{DataItem, ExerciseData, active_variant};
use data_cmd::{UNIT_MARK, clip, data_info, read_data, set_data, set_variant, sync_data_parts, target, with_data, write_data};
#[cfg(test)]
use data_cmd::{convert_value, same_quantity};
pub(crate) use data_cmd::{exercise_calc, sandbox_meta, seeds, set_exercise_calc, value_only};
pub use delete::{covered_by_selection, delete_targets};
pub(crate) use delete::{goes_with, refusal, taken_whole, tidy, widen_selection};
pub use expr::{SHOW_MODES, TAG_EXPR, inline_value_at};
pub use grading::TAG_GRADING;
pub(crate) use guard::{after_paste, before_paste, outside_for, typing_target};
pub use items::{TAG_ANSWER, TAG_BOX, TAG_ITEM, TAG_POINTS};
pub use items_ext::TAG_RATIONALE;
pub(crate) use language::follow_language;
use prompts::update_prompts;
pub(crate) use show::grid_follows;
pub(crate) use structure::{collapse_empty_part, keeps_edge};
use styles::ensure_styles;
use summary::{answers_now, summary_lines, summary_math, write_summary};

pub const TAG_EXERCISE: &str = "strix:exercise";
/// The title's own control: only the title paragraph, so its placeholder is only the title.
pub const TAG_TITLE: &str = "strix:exercise.title";
pub const TAG_TEXT: &str = "strix:exercise.text";
pub const TAG_QUESTIONS: &str = "strix:exercise.questions";
pub const TAG_SOLUTION: &str = "strix:exercise.solution";
pub const TAG_PROMPT: &str = "strix:exercise.prompt";
pub const TAG_RESULTS: &str = "strix:results";
/// The tag a master document's subdocuments start with (`cmd/master.rs`).
const SUBDOC_TAG: &str = "strix-subdoc";
pub const TAG_DATA: &str = "strix:exercise.data";
/// The frontispiece of the series, at the start of the document.
pub const TAG_FRONT: &str = "strix:frontispiece";
/// The element on the exercise control's properties holding its data and variants (JSON).
const DATA_EL: &str = "strix:exerciseData";
/// Most data items and variants of one exercise; longest data text, in characters.
const MAX_DATA: usize = 100;
const MAX_VARIANTS: usize = 26;
const MAX_DATA_TEXT: usize = 200;
const STYLE_DATA: &str = "ExerciseData";

/// Most questions in one exercise; most exercises summarised.
const MAX_QUESTIONS: usize = 100;
const MAX_EXERCISES: usize = 1000;
/// Longest question or title text kept in the generated parts, in characters.
const MAX_TEXT: usize = 2000;

const STYLE_TITLE: &str = "ExerciseTitle";
const STYLE_QUESTION: &str = "ExerciseQuestion";
const STYLE_HEADING: &str = "ExerciseHeading";
const STYLE_PROMPT: &str = "ExercisePrompt";
const STYLE_RESULT: &str = "ExerciseResult";
const STYLE_NOTE: &str = "ExerciseNote";
const STYLE_FRONT: &str = "ExerciseFrontispiece";
/// Deepest question nesting (a), a.1), a.1.1)), 0-based.
const MAX_LEVEL: u8 = 2;
/// Indent per question level in the repeated questions, points.
const LEVEL_INDENT: f32 = 18.0;

pub fn specs() -> Vec<CommandSpec> {
    let body = |s: &Session| {
        if s.sel.focus.story == StoryRef::Body && s.sel.focus.path.cell().is_none() {
            None
        } else {
            Some("an exercise goes in the body, outside tables")
        }
    };
    vec![
        CommandSpec::new("exercise.insert", "New Exercise", "Teaching › Exercise", insert)
            .when(body)
            .params(r#"{"kind"?: "problem" (default) | "open" (open answers) | "choice" (multiple choice) | "trueFalse" | "calc" (calculations) | "drawing" (CAD drawings), "title"?: string, "text"?: string, "statement"?: bool (a quiz's statement placeholder), "titleLine"?: "title" | "statement" (as exercise.titleLine), "questions"?: [string | {"text", "type"?: "open" | "choice" | "trueFalse" | "calc" | "drawing" (this question's mode; default: the kind's), "level"?, "points"?, "height"?: cm, "grid"?: bool, "spacing"?: mm, "choices"?: [string], "correct"?: "B" | 2 | [..], "drawing"?: CAD source (a drawing question's solution; default: the starter drawing)}]} → inserts an exercise after the paragraph at the caret. A problem: title, statement, questions, solution, and the results summary at the end of the document. A quiz (open, choice, trueFalse): title, a statement when given or with more than one question (its placeholder), each question followed by its answer (a space of `height` cm, squared or blank; or options A), B)… with a box ticked on the correct ones), its points after it"#),
        CommandSpec::new("exercise.questions", "Question Settings", "Teaching › Exercise", items::command)
            .when(|s| if exercise_at_caret(s).is_some() || !scan(s).exercises.is_empty() { None } else { Some("the document has no exercise") })
            .params(r#"{"exercise"?: n (1-based; default: at the caret), "question"?: n (1-based; default: at the caret), "points"?: number | null (the question's maximum points), "resultFormat"?: {"unit"?, "decimals"?, "step"?, "stepMode"?} | null (format of the final result; null inherits), "height"?: cm (an open answer's space, 0.5–25), "grid"?: bool (squared / blank), "spacing"?: mm (the side of a square), "tolerance"?: string | null (a calc question's acceptable tolerance, e.g. "2%" or "0.1 cm"), "shuffleChoices"?: bool (deterministic per-variant option permutation), "rationales"?: [string | null] (per-option teacher diagnostic notes), "correct"?: "B" | 2 | ["A", "C"] (a multiple choice's correct options)} → changes those given on that question; without them, reads every question → {"exercise", "kind": "problem"|"open"|"choice", "questions": [{"label", "text", "type": "problem"|"open"|"choice"|"calc"|"drawing", "points", "height"?, "grid"?, "spacing"?, "tolerance"?, "line"?, "result"?, "workingPos"?, "scale"?, "cadSelect"?, "trueFalse"?, "shuffleChoices"?, "choices"?, "rationales"?, "correct"?}], "total": points | null}"#),
        CommandSpec::new("exercise.questionMode", "Question Mode", "Teaching › Exercise", items::set_mode)
            .when(|s| if exercise_at_caret(s).is_some() || !scan(s).exercises.is_empty() { None } else { Some("the document has no exercise") })
            .params(r#"{"exercise"?: n (1-based; default: at the caret), "question"?: n (1-based; default: at the caret), "type": "open" | "choice" | "trueFalse" | "calc" | "drawing"} → converts a quiz question's answer part in place while preserving its question paragraph, points, space settings, and existing working/options across compatible modes"#),
        CommandSpec::new("exercise.questionPoints", "Question Points", "Teaching › Exercise", items::set_question_points)
            .when(|s| if exercise_at_caret(s).is_some() || !scan(s).exercises.is_empty() { None } else { Some("the document has no exercise") })
            .params(r#"{"exercise"?: n (1-based; default: at the caret), "question"?: n (1-based; default: at the caret), "points": number | null} → sets or clears the maximum points on a question of any exercise (problem or quiz), feeding the scores table's first criterion"#),
        CommandSpec::new("exercise.addQuestion", "Add Question", "Teaching › Exercise", add_question)
            .when(|s| if exercise_at_caret(s).is_some() { None } else { Some("the cursor isn't in an exercise") })
            .params(r#"{"text"?: string, "level"?: 0–2, "sub"?: bool (one level below the last question); in a quiz "type"?: "open" | "choice" | "trueFalse" | "calc" | "drawing", "points"?, "height"?, "grid"?, "spacing"?, "choices"?, "trueFalse"?: bool, "correct"?, "drawing"? as exercise.insert (default: like the last question)} → adds a question at the end of the questions of the exercise at the caret"#),
        CommandSpec::new("exercise.goWorking", "Go to Working", "Teaching › Exercise", go_working::command)
            .when(|s| if scan(s).exercises.is_empty() { Some("the document has no exercise") } else { None })
            .params(r#"{"question": n (1-based), "exercise"?: n (1-based; default: at the caret)} → {"exercise", "question", "block"}: the caret at the end of the question's working space (the blocks under its repeated question in the solution; an empty paragraph is made when there is none)"#),
        CommandSpec::new("exercise.addNote", "Add Note", "Teaching › Exercise", add_note)
            .when(|s| match exercise_at_caret(s) {
                None => Some("the cursor isn't in an exercise"),
                // A note goes between or after the questions: there is none yet.
                Some(e) if scan(s).exercises.get(e).is_some_and(|e| e.no_questions) => Some("write a question first"),
                Some(_) => None,
            })
            .params(r#"{"text"?: string} → adds a note (free text, not a question) at the end of the questions of the exercise at the caret"#),
        CommandSpec::new("equation.answer", "Result Of", "Teaching › Exercise", answer)
            .when(|s| if super::equation::equation_at_caret(s).is_some() { None } else { Some("no equation at the caret") })
            .params(r#"{"question"?: n (1-based; 0 = none; default: the question it is worked under), "toggle"?: bool (a result is taken off)} → the equation at the caret is the result of that question of its exercise"#),
        CommandSpec::new("exercise.info", "Exercise Info", "Teaching › Exercise", info)
            .pure()
            .params(r#"→ {"exercise": n|null, "title", "questions": [string], "labels": ["a)", "a.1)"…], "levels": [n], "answer": n (of the equation at the caret, 0 none), "exercises": n, "list": [{"label", "title", "kind", "pos"}] (every exercise)}"#),
        CommandSpec::new("exercise.data", "Exercise Data", "Teaching › Exercise", data_info)
            .pure()
            .params(r#"{"exercise"?: n (1-based; default: at the caret)} → {"exercise", "data": {"items": [{"symbol", "description", "unit", "values": [string per variant]}], "variants": [name], "active": n, "duration"?: minutes}, "errors": [string|null per item], "variantErrors": {variantName: [string]}}"#),
        CommandSpec::new("exercise.setData", "Set Exercise Data", "Teaching › Exercise", set_data)
            .params(r#"{"exercise"?: n, "data"?: {"items": [...], "variants": [...], "active": n, "duration"?: minutes | null}, "duration"?: minutes | null} → stores the exercise's data and variants, then recalculates"#),
        CommandSpec::new("exercise.variant", "Variant", "Teaching › Exercise", set_variant)
            .params(r#"{"exercise"?: n, "active": n (0-based)} → makes that variant the active one"#),
        CommandSpec::new("exercise.generateVariants", "Generate Variants", "Teaching › Exercise", variants_gen::command)
            .when(|s| if exercise_at_caret(s).is_some() || !scan(s).exercises.is_empty() { None } else { Some("the document has no exercise") })
            .params(r#"{"exercise"?: n (1-based; default: at the caret), "count"?: 1–26 (default 4), "seed"?: u64, "domains"?: [{"symbol", "description"?, "unit"?, "values"?: [string], "min"?: number, "max"?: number, "step"?: number}], "constraints"?: {"maxDecimals"?: 0–9, "positiveResults"?: bool, "distinctFinalResults"?: bool, "extra"?: [string]}} → deterministically generates N validated variants within 5000 candidate evaluations"#),
        CommandSpec::new("exercise.blank", "Inline Blank", "Teaching › Exercise", stem_items::blank)
            .params(r#"{"expr"?: string} → inserts a live strix:blank; students see a blank with the unit, teachers see the calculated answer. Without expr: hides the selected words inside an exercise (a text to complete by hand; `[[word]]` typed in an inline completion question does the same): teachers see the words, students a line to write on"#),
        CommandSpec::new("exercise.insertExpr", "Inline Expression", "Teaching › Exercise", expr::insert_command)
            .when(body)
            .params(r#"{"expr": string (e.g. "v * t -> m")} → inserts an inline strix:expr control at the caret evaluated in the exercise's sandbox (or main worksheet) with its unit in the Unit style"#),
        CommandSpec::new("exercise.inlineValue", "Inline Value", "Teaching › Exercise", expr::inline_value_command)
            .when(|s| if expr::inline_value_at(s).is_some() { None } else { Some("no inline value at the caret") })
            .params(r#"{"expr"?: string (e.g. "R -> cm"), "show"?: "value" (1.5 m) | "both" (R = 1.5 m) | "number" (1.5), "remove"?: bool} → the inline value at the caret ({"expr", "show", "shown", "blank"}), changed or deleted"#),
        CommandSpec::new("exercise.titleLine", "Title Line", "Teaching › Exercise", title_line::command)
            .when(|s| if exercise_at_caret(s).is_some() || !scan(s).exercises.is_empty() { None } else { Some("the document has no exercise") })
            .params(r#"{"exercise"?: n (1-based; default: at the caret), "line"?: "title" (a bold title after the number) | "statement" (no title: the statement or question written right after the number, in the body text's weight)} → {"exercise", "line"}"#),
        CommandSpec::new("exercise.delete", "Delete Exercise", "Teaching › Exercise", delete::delete)
            .when(|s| if scan(s).exercises.is_empty() { Some("the document has no exercise") } else { None })
            .params(r#"{"exercise"?: n | [n] (1-based; default: the exercises the selection covers whole, else the one at the caret)} → removes those exercises whole (title, statement, data, questions, solution) in one undo step; an empty paragraph stays where each was; the others renumber and the results summary follows (it goes with the last exercise) → {"deleted": [n], "exercises": n left}"#),
        CommandSpec::new("exercise.numbering", "Exercise Numbering", "Teaching › Exercise", numbering::command)
            .params(r#"{"prefix"?: string | null (null: the default, "Exercise" in the document's language; "": the number alone), "format"?: "decimal" | "upperLetter" | "lowerLetter" | "upperRoman" | "lowerRoman", "start"?: n (1–32767), "separator"?: "." | ":" | "-" | ")" | " " (after the number in the titles; " ": a space alone)} → the numbering of every exercise's label, a document setting (titles and results summary renumber at once); without params, the current one → {"prefix", "format", "start", "separator", "default": bool, "example": "Esercizio 1"}"#),
        CommandSpec::new("exercise.pageBreaks", "Page Breaks", "Teaching › Exercise", breaks::command)
            .when(|s| if scan(s).exercises.is_empty() { Some("the document has no exercise") } else { None })
            .params(r#"{"exercise"?: n (1-based; a lone exercise is the target wherever the caret is), "beforeExercise"?: bool (a new page before each exercise another exercise comes before), "beforeSolution"?: bool (a new page before the solution), "beforeResults"?: bool (a new page before the results summary)} → changes those given; in a series (two or more exercises) every exercise has the same settings, the first one's, and a change applies to all; a new exercise takes the series' → {"exercise" (null in a series), "beforeExercise", "beforeSolution", "beforeResults", "exercises": [{"beforeExercise", "beforeSolution"}]}"#),
        CommandSpec::new("exercise.show", "Parts Shown", "Teaching › Exercise", show::command)
            .when(|s| if scan(s).exercises.is_empty() { Some("the document has no exercise") } else { None })
            .params(r#"{"exercise"?: n (1-based; default: at the caret), "solution"?: bool (the solution: heading, repeated questions, working), "results"?: bool (its lines in the results summary)} → shows or hides those parts (hidden text: nothing is lost); in a series (two or more exercises) every exercise has the same settings, the first one's, and a change applies to all; a new exercise takes the series' → {"series", "solution", "results", "grid", "exercises": [{"solution", "results", "grid"}]}"#),
        CommandSpec::new("exercise.grid", "Exercise Graph Paper", "Teaching › Exercise", show::grid_command)
            .when(|s| if scan(s).exercises.is_empty() { Some("the document has no exercise") } else { None })
            .params(r#"{"exercise"?: n, "on"?: bool (rules graph paper after the questions, before the solution; false takes it away), and graph.set's parameters ("placement" but not "background", "pages", "height", "spacing", "style", "color", "width", "majorEvery", "majorStyle", "majorColor", "majorWidth", "followColumns", "frameWidth")} → in a series (two or more exercises) it applies to every exercise, and a change in the Graph Paper pane to one exercise's graph paper goes to all → as exercise.show, "grid": the first exercise's graph paper as graph.get gives it, or null"#),
        CommandSpec::new("exercise.frontispiece", "Frontispiece", "Teaching › Exercise", front::command)
            // A frontispiece left without exercises is still told, and taken away.
            .when(|s| {
                let layout = scan(s);
                if layout.exercises.is_empty() && layout.front.is_none() && layout.legacy_front.is_none() { Some("the document has no exercise") } else { None }
            })
            .params(r#"{"on"?: bool} → adds (true) or removes (false) the frontispiece: your own pages at the start of the document (title of the series, class, date…), as many as you like, ended by a Frontispiece Break (a next-page section break marked as the frontispiece's, shown with the formatting marks); added, it is an empty paragraph with the break and the caret in it; removed, everything before the break goes with it → {"on": bool}"#),
        CommandSpec::new("exercise.scores", "Scores Table", "Teaching › Scores", scores::command)
            .when(|s| if scan(s).exercises.is_empty() { Some("the document has no exercise") } else { None })
            .params(r#"{"on"?: bool (insert the scores table after the caret's paragraph, outside the exercises / remove it), "add"?: name | true (a criterion: two columns, one left empty and one for its points), "remove"?: n, "rename"?: n, "name"?: text, "exercise"?: n, "criterion"?: n, "points"?: number | null} → {"on", "criteria": [name], "points": [[number | null]] (per exercise, per criterion), "exercises"}; the rows are the document's exercises, a Total column with more than one criterion and a Total row with more than one exercise"#),
        CommandSpec::new("exercise.resultsTable", "Results Table", "Teaching › Exercise", results_table::command)
            .when(|s| if scan(s).exercises.is_empty() { Some("the document has no exercise") } else { None })
            .params(r#"{"exercise"?: n (1-based; default: at the caret, or the document's only one), "on"?: bool (a table after the exercise with a row per result of each question: question, symbol, value, unit, rebuilt with the results summary and hidden with the solution / remove it)} → {"exercise", "on", "rows": [{"question", "symbol", "value", "unit"}] (every result), "omitted": n (results past the table's row limit, counted in its last row)}"#),
        CommandSpec::new("exercise.variantSummary", "Summary by Variant", "Teaching › Exercise", variant_summary::command)
            .when(|s| if scan(s).exercises.is_empty() { Some("the document has no exercise") } else { None })
            .params(r#"{"on"?: bool (a table after the last exercise with a row per result of each exercise and a column per variant, worked out in memory without changing the active variants, rebuilt with the results summary and hidden in the students' copy / remove it)} → {"on", "variants": [name], "rows": [{"exercise", "question", "symbol", "values": {name: value}, "unit"}], "omitted": n (rows past the table's row limit, counted in its last row)}"#),
        CommandSpec::new("exercise.totalScore", "Total Score", "Teaching › Scores", total_score::command)
            .params(r#"{"on"?: bool (insert a right-aligned `Punteggio: .......... / 20 pt` line after the caret's paragraph, outside the exercises / remove it), "points"?: number | null (the maximum used when the document's points give none)} → {"on", "points" (the maximum shown), "computed" (the scores table's grand total, else the exercises' question points added up; null without points), "manual"}"#),
        CommandSpec::new("exercise.grading", "Grading Scale", "Teaching › Scores", grading::command)
            .params(r#"{"on"?: bool (insert or remove the strix:grading scale table), "preset"?: "it-10" | "ch-6" | "de-6" | "fr-20" | "percent" | "custom", "maxPoints"?: number | null (null = bound automatically to strix:scores grand total), "minGrade"?: number, "maxGrade"?: number, "passRatio"?: 0.05–0.95, "passGrade"?: number, "curve"?: "linear" | "piecewiseLinear", "step"?: number (the grade grid's step, e.g. 0.25 | 0.5 | 1), "pointsRound"?: number | null (the multiple the points of each grade are rounded to; null = hundredths), "visibility"?: "teacher" | "both"} → {"on", "preset", "maxPoints", "effectiveMaxPoints", …, "pointsRound", "scale": [{"grade", "from", "to" (excluded; null on the highest grade), "points" (= from), "pass", "empty", "text" ("[from; to[")}]}"#),
        CommandSpec::new("exercise.check", "Check Assessment", "Teaching › Assessment", check::command)
            .pure()
            .params(r#"→ {"ok": bool, "errors": n, "warnings": n, "infos": n, "issues": [{"kind": "error"|"warning"|"info", "code", "message", "exercise"?, "variant"?, "pos"}]}; inspects all variants A..Z, choices, subdocuments, scores, durations and laid-out answer heights without mutating the session"#),
        CommandSpec::new("file.exportPack", "Export Assessment Pack", "Teaching › Assessment", pack::command)
            .when(|s| if scan(s).exercises.is_empty() { Some("the document has no exercise") } else { None })
            .params(r#"{"path"?: string (directory or .zip file path), "returnBytes"?: bool (returns base64 zip in zipBase64), "includeDsa"?: bool (default true), "includeTeacher"?: bool (default true)} → exports Student PDFs per variant, DSA Student PDFs, and Teacher Key PDF (with Grading Scale and Multi-Variant Synoptic Table)"#),
        CommandSpec::new("exercise.exportMoodle", "Export to Moodle", "Teaching › Assessment", lms_moodle::command)
            .when(|s| if scan(s).exercises.is_empty() { Some("the document has no exercise") } else { None })
            .params(r#"{"path"?: string (.xml file to write), "returnBytes"?: bool (the file's text in `xml`; default on the web without path)} → writes the questions as Moodle XML: a category per exercise ($course$/Strix/<document title>/<exercise>), a question per variant and question (multiple choice → multichoice, true/false → truefalse, calculation → numerical with absolute tolerance and unit, open/worked/drawing → essay, matching → matching; points → defaultgrade) → {"exported", "categories": [path], "questions": n, "skipped": [{"exercise", "question", "variant", "type", "reason"}] (texts to complete and orderings, for now), "path"?, "fileName"?, "xml"?}; without path nor returnBytes the app asks where to save"#),
        CommandSpec::new("design.dsa", "DSA", "Design › DSA", dsa::command).params(
            r#"{"reading"?: bool (dyslexia: 14 pt, wider letter spacing), "writing"?: bool (dysgraphia: 1 cm graph paper, room under each question), "math"?: bool (dyscalculia, working memory: the data framed), "none"?: true (all off)} → turns those versions on or off; they combine over a common base (13 pt, line spacing 1.5, left aligned, no italics, no hyphenation, each exercise on a new page). Formatting only (styles, hyphenation, the series' page breaks and graph paper), kept in the document so taking it off brings back its own; in a master document the files keep theirs. Without params, the versions on → {"reading", "writing", "math", "on"}"#,
        ),
        CommandSpec::new("archive.scan", "Exercise Bank", "Teaching › Archive", archive_bank::scan).pure()
            .params(r#"{"path": folder, "query"?: string, "subject"?, "grade"?, "tags"?} → {"entries", "errors", "truncated"}; reads only OOXML property parts (at most 1000 files)"#),
        CommandSpec::new("archive.importBundle", "Import Exercise Bundle", "Teaching › Archive", archive_bank::bundle).pure()
            .params(r#"{"data": base64 ZIP, "query"?: string} → {"entries": [{"name", "data", "properties"}], "errors"}; no filesystem extraction, available on the web"#),
        CommandSpec::new("archive.insertCopy", "Insert Exercise Copy", "Teaching › Archive", archive_bank::insert)
            .params(r#"{"path": file.docx, "data"?: base64} → inserts a standalone copy at the selection; use master.insertSubdocument to link a desktop file"#),
        CommandSpec::new("archive.properties", "Archive Properties", "Teaching › Archive", archive::command).params(
            r#"{"grade"?: 1–20, "section"?: text, "profession"?: text, "subject"?: text (the document's subject), "teacher"?: text (the document's author), "duration"?: minutes 1–600} → sets those given (null or empty text removes one) as document properties Word shows too: grade, section, profession, duration and score are custom properties named in the language of the document's exercises (Classe, Sezione, Professione, Durata (min), Punteggio); the score is the scores table's grand total, computed, never set; without params, reads them → {"grade", "section", "profession", "subject", "teacher", "duration", "score", "names": {…}}"#,
        ),
        CommandSpec::new("exercise.update", "Update Summary", "Teaching › Exercise", |s, _| {
            let changed = update(s);
            Ok(json!({"changed": changed}))
        })
        .params(r#"→ rebuilds the questions repeated in each solution and the results summary"#),
    ]
}

/// The language exercise words are written in: the one at the caret, resolved through the styles
/// and the document default — the language the status bar shows and the dictionary checks with —
/// else the editing language (a new document's).
fn words_lang(s: &Session) -> String {
    let style = s.doc.para_at(&s.sel.focus).and_then(|p| p.props.style.clone());
    s.doc.styles.resolve_char(style.as_deref(), &s.typing_props()).lang.or_else(|| crate::cmd::default_lang(s)).unwrap_or_default()
}

/// The words for a language without its own: the document's (its default language's), else the
/// editing language's (a new document's, from the interface), else English.
fn fallback_words(s: &Session) -> &'static Words {
    crate::cmd::doc_lang(&s.doc)
        .as_deref()
        .and_then(words::lookup)
        .or_else(|| s.editing_lang.as_deref().and_then(words::lookup))
        .unwrap_or(&words::EN)
}

/// The words of the language exercises are inserted in: the caret's ([`words_lang`]); for a
/// language without its own words, those the document's exercises already use, else
/// [`fallback_words`].
fn words(s: &Session) -> &'static Words {
    words::lookup(&words_lang(s)).unwrap_or_else(|| {
        let layout = scan(s);
        (0..layout.exercises.len()).find_map(|e| language::present(s, &layout, e)).unwrap_or_else(|| fallback_words(s))
    })
}

/// The words of exercise `e`: its language's ([`language::lang_at`] its title); for a language
/// without its own words, those it already has, so they stay as they are; else
/// [`fallback_words`].
fn exercise_words(s: &Session, layout: &Layout, e: usize) -> &'static Words {
    let lang = layout.exercises.get(e).map(|x| language::lang_at(s, x.start)).unwrap_or_default();
    words::lookup(&lang).or_else(|| language::present(s, layout, e)).unwrap_or_else(|| fallback_words(s))
}

/// The "(numerical solution)" note for top-level block `top`, in that block's or the document's language.
pub(super) fn numeric_note_at(s: &Session, top: usize) -> &'static str {
    words::lookup(&language::lang_at(s, top)).unwrap_or_else(|| fallback_words(s)).numeric_solution
}

/// The words of the document's exercises, for the parts generated for all of them (the results
/// summary, the data, the numbering's default prefix, the scores table): the first exercise's
/// ([`exercise_words`]), else the caret's.
fn doc_words(s: &Session) -> &'static Words {
    let layout = scan(s);
    if layout.exercises.is_empty() { words(s) } else { exercise_words(s, &layout, 0) }
}

/// The list exercise titles are numbered with: `Esercizio 1.` (the word in the document's
/// language), a space, then the title.
fn add_title_list(s: &mut Session) -> Result<u32, CmdError> {
    use wordcraft_doc::numbering::{LevelSuffix, levels_for};
    let word = words(s).exercise;
    let mut levels = levels_for(ListKind::Numbered);
    levels.truncate(1);
    if let Some(l) = levels.first_mut() {
        l.text = format!("{word} %1.");
        l.indent = 0.0;
        l.hanging = 0.0;
        l.tab = None;
        l.suffix = LevelSuffix::Space;
    }
    std::sync::Arc::make_mut(&mut s.doc.numbering).try_add_levels(Some("Exercise titles".into()), levels).map_err(|e| CmdError::Failed(e.to_string()))
}

fn control(tag: &str, title: &str, lock: ControlLock) -> ContentControl {
    let mut c = ContentControl::new(ControlKind::RichText);
    c.tag = tag.into();
    c.title = title.into();
    c.lock = lock;
    c.block = true;
    c
}

/// A paragraph: `starts` controls opening at its start, `text`, then `ends` controls closing.
fn para(style: &str, text: &str, starts: Vec<ContentControl>, ends: usize, numbering: Option<NumRef>) -> Paragraph {
    let mut p = Paragraph::new();
    let mut t = String::new();
    for c in starts {
        t.push(OBJ);
        p.objects.push(InlineObject::ControlStart { control: Box::new(c) });
    }
    t.extend(text.chars().filter(|&c| c != OBJ && c != '\n').take(MAX_TEXT));
    for _ in 0..ends {
        t.push(OBJ);
        p.objects.push(InlineObject::ControlEnd);
    }
    if !t.is_empty() {
        p.runs.push(Run { len: t.len(), props: CharProps::default() });
    }
    p.text = t;
    p.props.style = Some(style.into());
    p.props.numbering = numbering;
    p
}

/// The path of top-level body block `i`.
fn body_path(i: usize) -> wordcraft_doc::Path {
    wordcraft_doc::Path(vec![u32::try_from(i).unwrap_or(u32::MAX)])
}

fn letter(k: usize) -> String {
    let mut n = k;
    let mut out = String::new();
    loop {
        out.insert(0, char::from(b'a' + (n % 26) as u8));
        if n < 26 {
            break;
        }
        n = n / 26 - 1;
    }
    out
}

/// A new list for an exercise's questions: a), then a.1), then a.1.1).
fn add_question_list(s: &mut Session) -> Result<u32, CmdError> {
    use wordcraft_doc::numbering::levels_for;
    use wordcraft_doc::section::NumFormat;
    let mut levels = levels_for(ListKind::LowerLetter);
    // Each level hangs its label wide enough for `a.1.1)`, so the text never jumps to a tab.
    for (i, text, indent, hanging) in [(0usize, "%1)", 18.0, 18.0), (1, "%1.%2)", 50.0, 28.0), (2, "%1.%2.%3)", 90.0, 36.0)] {
        if let Some(l) = levels.get_mut(i) {
            if i > 0 {
                l.format = NumFormat::Decimal;
            }
            l.text = text.into();
            l.indent = indent;
            l.hanging = hanging;
            l.tab = None;
        }
    }
    std::sync::Arc::make_mut(&mut s.doc.numbering)
        .try_add_levels(Some("Exercise questions".into()), levels)
        .map_err(|e| CmdError::Failed(e.to_string()))
}

fn insert(s: &mut Session, v: &Value) -> CmdResult {
    if s.sel.focus.story != StoryRef::Body || s.sel.focus.path.cell().is_some() {
        return Err(CmdError::Disabled("an exercise goes in the body, outside tables".into()));
    }
    ensure_styles(s);
    if let Some(kind) = p::str(v, "kind").filter(|k| *k != "problem") {
        let (mut blocks, drawings) = items::exercise_blocks(s, v, kind)?;
        title_line::on_insert(s, &mut blocks, v);
        let placed = place(s, blocks)?;
        if drawings.is_empty() {
            return Ok(placed);
        }
        // The drawing questions get their solution's drawing; the caret goes back to the title.
        let caret = s.sel.clone();
        let ex = exercise_at_caret(s).ok_or_else(|| CmdError::Failed("exercise vanished".into()))?;
        items::add_drawings(s, ex, &drawings)?;
        s.sel = caret;
        s.touch();
        update(s);
        s.clamp_selection();
        return super::sel_result(s);
    }
    let w = words(s);
    // An empty title or text is none given: its placeholder shows.
    let title = p::str(v, "title").filter(|t| !t.trim().is_empty()).map(str::to_string);
    let text = p::str(v, "text").filter(|t| !t.trim().is_empty()).map(str::to_string);
    // Questions: strings, or {"text", "level", "points"} for nested / scored ones.
    let comma = scores::comma(s);
    let questions: Vec<(String, u8, Option<f64>)> = v
        .get("questions")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(|q| match q {
                    Value::String(t) => Some((t.clone(), 0, None)),
                    Value::Object(_) => Some((
                        p::str(q, "text")?.to_string(),
                        p::u64(q, "level").map_or(0, |l| l.min(u64::from(MAX_LEVEL)) as u8),
                        q.get("points").and_then(Value::as_f64).filter(|n| n.is_finite()),
                    )),
                    _ => None,
                })
                .take(MAX_QUESTIONS)
                .collect()
        })
        .unwrap_or_default();
    let list = add_question_list(s)?;
    let num = Some(NumRef { num: list, level: 0 });
    let placeholder = |mut c: ContentControl, shown: &str| {
        c.placeholder_text = shown.into();
        c.showing_placeholder = true;
        c
    };
    let mut blocks = Vec::new();
    // The title is the user's text, in a control of its own that can't be deleted: its
    // placeholder (only the title, never the whole exercise) is replaced by typing and comes
    // back when the title is deleted.
    let mut exercise = control(TAG_EXERCISE, w.exercise, ControlLock::SdtLocked);
    // Page breaks, parts shown and graph paper as the series (its first exercise) has them.
    breaks::write(&mut exercise, breaks::first(s));
    let (shown, grid) = show::first(s);
    show::write(&mut exercise, shown);
    let mut title_ctl = control(TAG_TITLE, w.title_part, ControlLock::SdtLocked);
    if title.is_none() {
        title_ctl = placeholder(title_ctl, w.title);
    }
    blocks.push(para(STYLE_TITLE, title.as_deref().unwrap_or(w.title), vec![exercise, title_ctl], 1, None));
    let mut statement = control(TAG_TEXT, w.statement, ControlLock::SdtLocked);
    if text.is_none() {
        statement = placeholder(statement, w.text);
    }
    blocks.push(para("Normal", text.as_deref().unwrap_or(w.text), vec![statement], 1, None));
    let mut qc = control(TAG_QUESTIONS, w.questions, ControlLock::SdtLocked);
    if questions.is_empty() {
        qc = placeholder(qc, w.question);
        blocks.push(para(STYLE_QUESTION, w.question, vec![qc], 1, num));
    } else {
        let n = questions.len();
        let mut opener = Some(qc);
        for (i, (q, level, pts)) in questions.iter().enumerate() {
            let num = Some(NumRef { num: list, level: *level });
            let mut p = para(STYLE_QUESTION, q, opener.take().into_iter().collect(), usize::from(i + 1 == n), num);
            if let Some(pts) = *pts {
                items::set_problem_points_para(&mut p, Some(pts), w, comma);
            }
            blocks.push(p);
        }
    }
    if let Some(g) = grid {
        blocks.push(show::grid_para(g));
    }
    blocks.push(para(STYLE_HEADING, w.solution, vec![control(TAG_SOLUTION, w.solution, ControlLock::SdtLocked)], 0, None));
    // The questions repeated: filled in by `update`.
    blocks.push(para(STYLE_PROMPT, "", vec![control(TAG_PROMPT, w.prompt, ControlLock::SdtContentLocked)], 1, None));
    // The free space of the solution closes the solution and the exercise.
    blocks.push(para("Normal", "", Vec::new(), 2, None));
    title_line::on_insert(s, &mut blocks, v);
    place(s, blocks)
}

/// The blocks of a new exercise put after the paragraph at the caret (never inside another
/// exercise or the results summary), the caret in its title.
fn place(s: &mut Session, mut blocks: Vec<Paragraph>) -> CmdResult {
    let top = s.sel.focus.path.0.first().map_or(0, |&t| t as usize);
    let mut at = top.saturating_add(1).min(s.doc.body.len());
    // Never inside another exercise: after it (the caret in one), or before the results
    // summary (the caret in it).
    let layout = scan(s);
    let inside = match layout.parts.get(top) {
        // Never in the frontispiece (the caret in it, as Frontispiece leaves it): after its break,
        // which stays where it is.
        _ if layout.front.is_some_and(|(_, to)| top <= to) => {
            at = layout.front.map_or(at, |(_, to)| to + 1).min(s.doc.body.len());
            true
        }
        Some((Some(e), _)) => {
            let e = *e;
            at = layout.parts.iter().rposition(|(x, _)| *x == Some(e)).map_or(at, |last| last + 1).min(s.doc.body.len());
            true
        }
        Some((None, Part::Results)) => {
            at = layout.parts.iter().position(|(_, part)| *part == Part::Results).unwrap_or(top);
            // The empty free paragraph before the summary gives way to the exercise.
            if let Some(i) = structure::free_before_results(s, at) {
                s.doc.body.remove(i);
                at = i;
            }
            true
        }
        _ => false,
    };
    // An empty paragraph at the caret gives way to the exercise (no blank line before the
    // title); a section break it carried moves to the exercise's last paragraph.
    if !inside
        && let Some(Block::Para(p)) = s.doc.body.get(top).map(|b| &**b)
        && p.text.is_empty()
        && p.objects.is_empty()
        // A graph-paper block is an empty paragraph too, and not one to give way.
        && p.props.graph.is_none()
    {
        let section = p.section.clone();
        if let (Some(sec), Some(last)) = (section, blocks.last_mut()) {
            last.section = Some(sec);
        }
        s.doc.body.remove(top);
        at = top;
    }
    for (i, b) in blocks.into_iter().enumerate() {
        s.doc.body.insert(at + i, para_block(b));
    }
    // The caret goes into the title, ready to type.
    s.sel = crate::Selection::caret(wordcraft_doc::Pos::new(StoryRef::Body, body_path(at), 2 * OBJ.len_utf8()));
    // An empty row for it in the scores table, where it stands: the others keep their points.
    if let Some(e) = exercise_at_caret(s) {
        scores::open_row(s, e);
    }
    s.touch();
    update(s);
    s.clamp_selection();
    super::sel_result(s)
}

/// Where a top-level body block sits in the exercise structure.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Part {
    Title,
    Text,
    Questions,
    Solution,
    Prompt,
    Data,
    Results,
    Other,
}

/// A question: its text, level (0 = a), 1 = a.1), 2 = a.1.1)) and label.
#[derive(Debug, Clone, Default, PartialEq, Hash)]
struct Question {
    text: String,
    level: u8,
    label: String,
}

#[derive(Debug, Default)]
struct Exercise {
    /// Problem, open answer or multiple choice (docs/exercise.md, Kinds of exercise).
    kind: items::Kind,
    title: String,
    questions: Vec<Question>,
    /// Questions counted per level so far, for the labels.
    counters: [usize; 3],
    /// The data and variants, from the exercise control.
    data: ExerciseData,
    /// Its page breaks, from the exercise control.
    breaks: breaks::Breaks,
    /// The parts that show, from the exercise control.
    show: show::Show,
    /// Its graph paper block, between the questions and the solution.
    grid: Option<usize>,
    /// The top-level block holding the exercise control's start.
    start: usize,
    /// First and last top-level block of the statement, and of the generated data.
    text_blocks: Option<(usize, usize)>,
    data_blocks: Option<(usize, usize)>,
    /// The repeated questions, one control each: first and last top-level block of each (one
    /// block, but a document from before per-question prompts has one control over all).
    prompts: Vec<(usize, usize)>,
    /// First and last top-level block of the solution (heading, prompts and working).
    solution_blocks: Option<(usize, usize)>,
    /// First and last top-level block of the questions.
    question_blocks: Option<(usize, usize)>,
    /// The questions control still shows its placeholder.
    no_questions: bool,
}

#[derive(Debug, Default)]
struct Layout {
    exercises: Vec<Exercise>,
    /// Exercise and part of each top-level block.
    parts: Vec<(Option<usize>, Part)>,
    results: Option<(usize, usize)>,
    /// First and last top-level block of the frontispiece: from the document's start to the
    /// paragraph ending in its Frontispiece Break, before any exercise.
    front: Option<(usize, usize)>,
    /// A frontispiece from before the break, in a control (`TAG_FRONT`): first and last block,
    /// and whether it still shows its placeholder. [`front::migrate`] turns it into a break.
    legacy_front: Option<(usize, usize, bool)>,
}

impl Layout {
    /// Block `i`, outside every control (`top`) and before any exercise, ending in the
    /// Frontispiece Break ends the frontispiece (the first such one).
    fn note_front_break(&mut self, i: usize, b: &Block, top: bool) {
        if self.front.is_none()
            && self.exercises.is_empty()
            && top
            && matches!(b, Block::Para(p) if p.section.as_ref().is_some_and(|sp| sp.frontispiece))
        {
            self.front = Some((0, i));
        }
    }

    /// Block `i` (inside the controls `tags`) belongs to an old frontispiece control when it is
    /// in it and in no exercise; the range grows over contiguous blocks only.
    fn note_front(&mut self, i: usize, tags: &[(String, bool)]) {
        let has = |t: &str| tags.iter().any(|(x, _)| x == t);
        if !has(TAG_FRONT) || has(TAG_EXERCISE) {
            return;
        }
        let placeholder = tags.iter().any(|(t, ph)| t == TAG_FRONT && *ph);
        match self.legacy_front {
            None => self.legacy_front = Some((i, i, placeholder)),
            Some((a, b, ph)) if b + 1 == i => self.legacy_front = Some((a, i, ph || placeholder)),
            Some(_) => {}
        }
    }
}

impl Exercise {
    /// Graph paper in no part, before the solution, is the exercise's (the first such block).
    fn note_grid(&mut self, p: &Paragraph, i: usize) {
        if p.props.graph.is_some() && self.solution_blocks.is_none() && self.grid.is_none() {
            self.grid = Some(i);
        }
    }

    /// The label of the next question at `level`: `a)`, `a.1)`, `a.1.1)`.
    fn next_label(&mut self, level: u8) -> String {
        let level = usize::from(level.min(MAX_LEVEL));
        if let Some(c) = self.counters.get_mut(level) {
            *c += 1;
        }
        for deeper in self.counters.iter_mut().skip(level + 1) {
            *deeper = 0;
        }
        let [a, b, c] = self.counters;
        let first = letter(a.max(1) - 1);
        match level {
            0 => format!("{first})"),
            1 => format!("{first}.{})", b.max(1)),
            _ => format!("{first}.{}.{})", b.max(1), c.max(1)),
        }
    }
}

fn plain(p: &Paragraph) -> String {
    p.text.chars().filter(|&c| c != OBJ).collect::<String>().trim().to_string()
}

/// [`plain`], with a summary line's equations as their text (`a) V_B = 14 kN`): how tests read
/// the results summary.
#[cfg(test)]
fn plain_shown(p: &Paragraph) -> String {
    if p.props.style.as_deref() == Some(STYLE_RESULT) {
        p.plain_text().chars().filter(|&c| c != OBJ).collect::<String>().trim().to_string()
    } else {
        plain(p)
    }
}

/// Reads the exercise structure from the body's control markers.
fn scan(s: &Session) -> Layout {
    let mut out = Layout::default();
    let mut stack: Vec<(String, bool)> = Vec::new();
    let mut current: Option<usize> = None;
    for (i, b) in s.doc.body.iter().enumerate() {
        let mut tags: Vec<(String, bool)> = stack.clone();
        // The exercise ends in this paragraph: it is its last one, whatever part it is in.
        let mut closes = false;
        if let Block::Para(p) = &**b {
            for o in &p.objects {
                match o {
                    InlineObject::ControlStart { control } => {
                        if control.tag == TAG_EXERCISE && out.exercises.len() < MAX_EXERCISES {
                            out.exercises.push(Exercise {
                                data: read_data(control),
                                breaks: breaks::read(control),
                                show: show::read(control),
                                kind: items::read_kind(control),
                                start: i,
                                ..Exercise::default()
                            });
                            current = Some(out.exercises.len() - 1);
                        }
                        stack.push((control.tag.clone(), control.showing_placeholder));
                        tags.push((control.tag.clone(), control.showing_placeholder));
                    }
                    InlineObject::ControlEnd => {
                        if let Some((tag, _)) = stack.pop()
                            && tag == TAG_EXERCISE
                        {
                            closes = current.is_some();
                            current = None;
                        }
                    }
                    _ => {}
                }
            }
        }
        let has = |t: &str| tags.iter().any(|(x, _)| x == t);
        let in_exercise = has(TAG_EXERCISE);
        // A summary inside a subdocument (a master's copy from before subdocuments left theirs
        // out) is not the document's: the master has its own at the end.
        let part = if has(TAG_RESULTS) && !tags.iter().any(|(t, _)| t.starts_with(SUBDOC_TAG)) {
            Part::Results
        } else if !in_exercise {
            Part::Other
        } else if has(TAG_PROMPT) {
            Part::Prompt
        } else if has(TAG_DATA) {
            Part::Data
        } else if has(TAG_QUESTIONS) {
            Part::Questions
        } else if has(TAG_TEXT) {
            Part::Text
        } else if has(TAG_SOLUTION) {
            Part::Solution
        } else if matches!(&**b, Block::Para(p) if p.props.style.as_deref() == Some(STYLE_TITLE)) {
            Part::Title
        } else {
            Part::Other
        };
        let ex = if in_exercise { out.exercises.len().checked_sub(1).filter(|_| current.is_some() || closes || part != Part::Other) } else { None };
        out.parts.push((ex, part));
        // A range grows only over contiguous blocks: a later control with the same tag (pasted,
        // say) is another instance and is left alone, so a rewrite never spans user content.
        let grow = |r: &mut Option<(usize, usize)>| match *r {
            None => *r = Some((i, i)),
            Some((a, b)) if b + 1 == i => *r = Some((a, i)),
            Some(_) => {}
        };
        if part == Part::Results {
            grow(&mut out.results);
        }
        out.note_front(i, &tags);
        out.note_front_break(i, b, stack.is_empty());
        let Some(e) = ex.and_then(|e| out.exercises.get_mut(e)) else { continue };
        if matches!(part, Part::Solution | Part::Prompt) {
            grow(&mut e.solution_blocks);
        }
        match (part, &**b) {
            (Part::Title, Block::Para(p)) => {
                // The title control's placeholder (in documents from before it, the exercise
                // control's) is no title.
                let placeholder = tags.iter().any(|(t, ph)| (t == TAG_EXERCISE || t == TAG_TITLE) && *ph);
                if !placeholder {
                    e.title = plain(p);
                }
            }
            (Part::Questions, Block::Para(p)) => {
                grow(&mut e.question_blocks);
                if tags.iter().any(|(t, ph)| t == TAG_QUESTIONS && *ph) {
                    e.no_questions = true;
                } else if items::is_question(p)
                    && e.questions.len() < MAX_QUESTIONS
                    && (!has(items::TAG_ANSWER) || items::inline_answer(p).is_some())
                    && let Some(text) = items::question_text(p).or_else(|| items::problem_question_text(p))
                {
                    // Only question paragraphs count; notes and other content sit between them.
                    // A quiz's question is its item control, empty while its placeholder shows.
                    let level = p.props.numbering.map_or(0, |n| n.level).min(MAX_LEVEL);
                    let label = e.next_label(level);
                    e.questions.push(Question { text: text.chars().take(MAX_TEXT).collect(), level, label });
                }
            }
            (Part::Questions, _) => grow(&mut e.question_blocks),
            (Part::Prompt, _) => {
                // A prompt control opening here is the next question's; a block without one
                // continues the control before it.
                let opens = matches!(&**b, Block::Para(p) if p.objects.iter().any(|o| matches!(o, InlineObject::ControlStart { control } if control.tag == TAG_PROMPT)));
                match e.prompts.last_mut() {
                    Some(g) if !opens && g.1 + 1 == i => g.1 = i,
                    _ if opens => e.prompts.push((i, i)),
                    _ => {}
                }
            }
            (Part::Data, _) => grow(&mut e.data_blocks),
            (Part::Other, Block::Para(p)) => e.note_grid(p, i),
            (Part::Text, _) => grow(&mut e.text_blocks),
            _ => {}
        }
    }
    out
}

/// A hash of what the automatic parts show besides results: titles and questions.
pub(crate) fn signature(s: &Session) -> u64 {
    use std::hash::{Hash, Hasher};
    let layout = scan(s);
    let mut h = std::collections::hash_map::DefaultHasher::new();
    for e in &layout.exercises {
        (&e.title, &e.questions, e.data.statements(), &e.data.calc, e.breaks, e.show, e.grid.is_some()).hash(&mut h);
    }
    layout.results.is_some().hash(&mut h);
    // Data typed on the page, and the caret leaving their part.
    data_line::fingerprint(s, &layout, &mut h);
    // Points typed in a scores table change its totals.
    scores::fingerprint(s).hash(&mut h);
    grading::fingerprint(s).hash(&mut h);
    // Boxes ticked and the settings of the quizzes' questions.
    items::fingerprint(s).hash(&mut h);
    h.finish()
}

/// The exercise (sandbox) of each top-level body block, `None` outside exercises.
pub(crate) fn zones(s: &Session) -> Vec<Option<usize>> {
    scan(s).parts.into_iter().map(|(e, _)| e).collect()
}

/// Exercises whose solution is hidden (`show.solution == false`), plus whether every exercise in
/// the document hides its solution (for CAD drawings and plots outside any exercise).
pub(crate) fn hidden_solutions(s: &Session) -> (std::collections::BTreeSet<usize>, bool) {
    let layout = scan(s);
    let hidden: std::collections::BTreeSet<usize> = layout.exercises.iter().enumerate().filter(|(_, e)| !e.show.solution).map(|(i, _)| i).collect();
    let all_hidden = !layout.exercises.is_empty() && hidden.len() == layout.exercises.len();
    (hidden, all_hidden)
}

/// What the Exercise and Series ribbon tabs need, in one scan: whether the caret is in an
/// exercise, and how many exercises the document has.
pub fn context(s: &Session) -> (bool, usize) {
    let layout = scan(s);
    let here = s.sel.focus.story == StoryRef::Body
        && s.sel.focus.path.0.first().and_then(|&top| layout.parts.get(top as usize)).is_some_and(|(e, _)| e.is_some());
    (here, layout.exercises.len())
}

/// The exercise holding the caret.
/// A problem exercise put in by another command (a structure's exercise): `exercise.insert`'s
/// params, the caret in its title afterwards.
pub(super) fn insert_problem(s: &mut Session, v: &Value) -> CmdResult {
    insert(s, v)
}

/// The exercise at the caret's statement (its first and last top-level block) and its repeated
/// questions in the solution (the first and last top-level block of each).
pub(super) fn statement_and_prompts(s: &Session) -> Option<(Option<(usize, usize)>, Vec<(usize, usize)>)> {
    let e = exercise_at_caret(s)?;
    let layout = scan(s);
    let ex = layout.exercises.get(e)?;
    Some((ex.text_blocks, ex.prompts.clone()))
}

/// First and last top-level block of the questions of the exercise holding top-level block `top`.
pub(super) fn question_blocks_at(s: &Session, top: usize) -> Option<(usize, usize)> {
    let layout = scan(s);
    let e = layout.parts.get(top).and_then(|(e, _)| *e)?;
    layout.exercises.get(e)?.question_blocks
}

pub(super) fn exercise_at_caret(s: &Session) -> Option<usize> {
    if s.sel.focus.story != StoryRef::Body {
        return None;
    }
    let top = *s.sel.focus.path.0.first()? as usize;
    scan(s).parts.get(top).and_then(|(e, _)| *e)
}

fn add_question(s: &mut Session, v: &Value) -> CmdResult {
    let ex = exercise_at_caret(s).ok_or_else(|| CmdError::Disabled("the cursor isn't in an exercise".into()))?;
    let layout = scan(s);
    let e = layout.exercises.get(ex).ok_or_else(|| CmdError::Failed("exercise vanished".into()))?;
    if e.kind.quiz() {
        return items::add_question(s, ex, v);
    }
    let (_, last) = e.question_blocks.ok_or_else(|| CmdError::Failed("the exercise has no questions part".into()))?;
    if e.questions.len() >= MAX_QUESTIONS {
        return Err(CmdError::Failed(format!("an exercise holds at most {MAX_QUESTIONS} questions")));
    }
    let text = p::str(v, "text").unwrap_or_default().to_string();
    let last_level = e.questions.last().map_or(0, |q| q.level);
    let level = match (p::u64(v, "level"), p::bool(v, "sub")) {
        (Some(l), _) => l.min(u64::from(MAX_LEVEL)) as u8,
        (None, Some(true)) => (last_level + 1).min(MAX_LEVEL),
        _ => 0,
    };
    let pts = v.get("points").and_then(Value::as_f64).filter(|n| n.is_finite());
    let w = exercise_words(s, &layout, ex);
    let comma = scores::comma(s);
    let list = e_list(s, last);
    let block = s.doc.body.get_mut(last).ok_or_else(|| CmdError::Failed("no questions".into()))?;
    let Block::Para(prev) = Arc::make_mut(block) else { return Err(CmdError::Failed("the questions end in a table".into())) };
    if e.no_questions {
        // Replace the placeholder with the first question.
        let opens: Vec<ContentControl> = prev
            .objects
            .iter()
            .filter_map(|o| match o {
                InlineObject::ControlStart { control } => {
                    let mut c = (**control).clone();
                    c.showing_placeholder = false;
                    Some(c)
                }
                _ => None,
            })
            .collect();
        let ends = prev.objects.iter().filter(|o| matches!(o, InlineObject::ControlEnd)).count();
        let numbering = list.map(|num| NumRef { num, level });
        let mut p = para(STYLE_QUESTION, &text, opens, ends, numbering);
        let caret = p.text.len() - OBJ.len_utf8() * ends;
        if let Some(pts) = pts {
            items::set_problem_points_para(&mut p, Some(pts), w, comma);
        }
        *prev = p;
        s.sel = crate::Selection::caret(wordcraft_doc::Pos::new(StoryRef::Body, body_path(last), caret));
    } else {
        // The questions control's end moves to the new last question.
        take_last_end(prev)?;
        let numbering = list.map(|num| NumRef { num, level });
        let mut new = para(STYLE_QUESTION, &text, Vec::new(), 1, numbering);
        let caret = new.text.len() - OBJ.len_utf8();
        if let Some(pts) = pts {
            items::set_problem_points_para(&mut new, Some(pts), w, comma);
        }
        s.doc.body.insert(last + 1, para_block(new));
        s.sel = crate::Selection::caret(wordcraft_doc::Pos::new(StoryRef::Body, body_path(last + 1), caret));
    }
    s.touch();
    update(s);
    s.clamp_selection();
    super::sel_result(s)
}

/// Takes the questions control's end off `prev`, the last paragraph of the questions, to close it
/// on a new paragraph after it. Only that marker goes: the question's text keeps its formatting
/// and its tracked changes.
fn take_last_end(prev: &mut Paragraph) -> Result<(), CmdError> {
    let no_end = || CmdError::Failed("the questions part has no end".into());
    let b = prev.text.rfind(OBJ).ok_or_else(no_end)?;
    if !matches!(prev.object_at(b), Some(InlineObject::ControlEnd)) {
        return Err(no_end());
    }
    prev.delete(b, b + OBJ.len_utf8()).map_err(|e| CmdError::Failed(e.to_string()))?;
    prev.touch();
    Ok(())
}

/// How many control ends the last paragraph of a questions part (top-level block `last`) closes
/// from the questions control's own to its end: that one alone in a problem (its solution
/// follows), the exercise's too in a quiz, whose questions are its last part, and the
/// subdocument's when the exercise ends one in a master document. A paragraph added to the part
/// after it takes them all. `None` when the questions control doesn't end there.
fn questions_ends(s: &Session, last: usize) -> Option<usize> {
    let w = OBJ.len_utf8();
    let p = s.doc.body.get(last)?.as_para()?;
    let path = body_path(last);
    let at = s.doc.control_ranges(StoryRef::Body).iter().find(|r| r.control.tag == TAG_QUESTIONS && r.end.path == path).map(|r| r.end.off)?;
    let tail = p.text.get(at..)?;
    let n = tail.len() / w;
    // Nothing but control ends from there on.
    let ends = tail.chars().all(|c| c == OBJ) && (0..n).all(|k| matches!(p.object_at(at + k * w), Some(InlineObject::ControlEnd)));
    (ends && (1..=8).contains(&n)).then_some(n)
}

/// The question list of the exercise whose questions end at block `last`: the list of its first
/// numbered question paragraph.
fn e_list(s: &Session, last: usize) -> Option<u32> {
    s.doc.body.get(..=last)?.iter().rev().take(MAX_QUESTIONS * 4).find_map(|b| match &**b {
        Block::Para(p) if p.props.style.as_deref() == Some(STYLE_QUESTION) => p.props.numbering.map(|n| n.num).filter(|&n| n != 0),
        // A quiz's only question on the title line keeps its list there.
        Block::Para(p) if question_line::joined(p) => question_line::kept_list(p).map(|n| n.num),
        _ => None,
    })
}

/// Adds a note: free text between the questions, not counted as one.
fn add_note(s: &mut Session, v: &Value) -> CmdResult {
    let ex = exercise_at_caret(s).ok_or_else(|| CmdError::Disabled("the cursor isn't in an exercise".into()))?;
    let layout = scan(s);
    let e = layout.exercises.get(ex).ok_or_else(|| CmdError::Failed("exercise vanished".into()))?;
    let (_, last) = e.question_blocks.ok_or_else(|| CmdError::Failed("the exercise has no questions part".into()))?;
    if e.no_questions {
        return Err(CmdError::Failed("write a question first".into()));
    }
    let text = p::str(v, "text").unwrap_or_default().to_string();
    // The questions control's end moves to the note with what closes after it (in a quiz the
    // exercise ends there too), so the note is in the questions part.
    let ends = questions_ends(s, last).unwrap_or(1);
    let block = s.doc.body.get_mut(last).ok_or_else(|| CmdError::Failed("no questions".into()))?;
    let Block::Para(prev) = Arc::make_mut(block) else { return Err(CmdError::Failed("the questions end in a table".into())) };
    for _ in 0..ends {
        take_last_end(prev)?;
    }
    let new = para(STYLE_NOTE, &text, Vec::new(), ends, None);
    let caret = new.text.len() - OBJ.len_utf8() * ends;
    s.doc.body.insert(last + 1, para_block(new));
    s.sel = crate::Selection::caret(wordcraft_doc::Pos::new(StoryRef::Body, body_path(last + 1), caret));
    s.touch();
    update(s);
    s.clamp_selection();
    super::sel_result(s)
}

fn answer(s: &mut Session, v: &Value) -> CmdResult {
    let at = super::equation::equation_at_caret(s).ok_or_else(|| CmdError::Disabled("no equation at the caret".into()))?;
    let current = match s.doc.para_at(&at).and_then(|p| p.object_at(at.off)) {
        Some(InlineObject::Equation { math, .. }) => math.answer,
        _ => 0,
    };
    // Without a number, the question the equation is worked under (the prompt above it); the
    // Result button (`toggle`) takes a result off again.
    let question = match p::u64(v, "question") {
        Some(q) => q,
        None if p::bool(v, "toggle") == Some(true) && current != 0 => 0,
        None => question_above(s, &at).ok_or_else(|| CmdError::Params("the equation isn't worked under a question of an exercise".into()))?,
    };
    let question = u32::try_from(question.min(MAX_QUESTIONS as u64)).unwrap_or(0);
    let para = s.doc.para_mut(at.story, &at.path).map_err(|e| CmdError::Failed(e.to_string()))?;
    let Some(InlineObject::Equation { math, .. }) = para.object_at_mut(at.off) else {
        return Err(CmdError::Failed("no equation there".into()));
    };
    math.answer = question;
    math.omml.clear();
    para.touch();
    s.touch();
    let changed = update(s);
    Ok(json!({"answer": question, "summaryChanged": changed}))
}

/// The 1-based number of the question whose prompt is the nearest above `at` in its solution.
fn question_above(s: &Session, at: &wordcraft_doc::Pos) -> Option<u64> {
    let top = at.path.0.first().map(|&t| t as usize)?;
    let layout = scan(s);
    let e = layout.exercises.iter().find(|e| e.solution_blocks.is_some_and(|(a, b)| (a..=b).contains(&top)))?;
    let above = e.prompts.iter().filter(|g| g.0 < top).count();
    (above > 0 && !e.questions.is_empty()).then_some(above as u64)
}

fn info(s: &mut Session, _: &Value) -> CmdResult {
    let layout = scan(s);
    let ex = exercise_at_caret(s);
    let e = ex.and_then(|i| layout.exercises.get(i));
    let answer = super::equation::equation_at_caret(s)
        .and_then(|at| s.doc.para_at(&at).and_then(|p| p.object_at(at.off)).cloned())
        .and_then(|o| match o {
            InlineObject::Equation { math, .. } => Some(math.answer),
            _ => None,
        })
        .unwrap_or(0);
    Ok(json!({
        "exercise": ex.map(|i| i + 1),
        "title": e.map(|e| e.title.clone()),
        "questions": e.map(|e| e.questions.iter().map(|q| q.text.clone()).collect::<Vec<_>>()).unwrap_or_default(),
        "labels": e.map(|e| e.questions.iter().map(|q| q.label.clone()).collect::<Vec<_>>()).unwrap_or_default(),
        "levels": e.map(|e| e.questions.iter().map(|q| q.level).collect::<Vec<_>>()).unwrap_or_default(),
        "answer": answer,
        "exercises": layout.exercises.len(),
        "list": list_of(s, &layout),
    }))
}

/// Every exercise of the document, for the pane's list: its label (`Esercizio 2`, none for a
/// lone one), title (or statement), kind and where its title starts.
fn list_of(s: &Session, layout: &Layout) -> Vec<Value> {
    let numbering = numbering::current(s);
    let lone = layout.exercises.len() == 1;
    layout
        .exercises
        .iter()
        .enumerate()
        .map(|(i, e)| {
            json!({
                "label": if lone { String::new() } else { numbering.label(i) },
                "title": e.title,
                "kind": e.kind.name(),
                "pos": s.doc.clamp(&wordcraft_doc::Pos::body(e.start, 2 * OBJ.len_utf8())),
            })
        })
        .collect()
}

/// Replaces top-level blocks `from..=to` with `new` when they differ; returns whether it did.
fn replace(s: &mut Session, from: usize, to: usize, new: Vec<Paragraph>) -> bool {
    let same = s.doc.body.get(from..=to).is_some_and(|old| {
        old.len() == new.len()
            && old.iter().zip(&new).all(|(o, n)| matches!(&**o, Block::Para(p) if p.text == n.text && p.objects == n.objects && p.props == n.props && p.mark.hidden == n.mark.hidden))
    });
    if same || to >= s.doc.body.len() || from > to {
        return false;
    }
    s.doc.body.splice(from..=to, new.into_iter().map(para_block));
    true
}

/// The opening control of the paragraph at top-level block `i` with tag `tag`.
fn opener(s: &Session, i: usize, tag: &str) -> Option<ContentControl> {
    match s.doc.body.get(i).map(|b| &**b) {
        Some(Block::Para(p)) => p.objects.iter().find_map(|o| match o {
            InlineObject::ControlStart { control } if control.tag == tag => Some((**control).clone()),
            _ => None,
        }),
        _ => None,
    }
}

/// Exercises made before the title had a control of its own showed the title's placeholder on
/// the exercise control, whose content is the whole exercise: typing over it would have replaced
/// the exercise, so it was refused and the title couldn't be edited. Their title paragraph gets
/// its own control, showing the placeholder; the exercise control stops showing one. Returns
/// whether anything changed.
/// The title's paragraph style can't be changed: it is what numbers the title and what marks it
/// as the exercise's title. A paragraph holding a title control that another style reached (Apply
/// Style, the Styles pane, Clear Formatting, Format Painter, a paste) takes Exercise Title back;
/// change the Exercise Title style itself to restyle every title. Whether anything changed.
fn title_styles(s: &mut Session) -> bool {
    let mut changed = false;
    for block in s.doc.body.iter_mut() {
        let Block::Para(p) = &**block else { continue };
        if p.props.style.as_deref() == Some(STYLE_TITLE)
            || !p.objects.iter().any(|o| matches!(o, InlineObject::ControlStart { control } if control.tag == TAG_TITLE))
        {
            continue;
        }
        let Block::Para(p) = Arc::make_mut(block) else { continue };
        p.props.style = Some(STYLE_TITLE.into());
        p.touch();
        changed = true;
    }
    changed
}

fn title_controls(s: &mut Session) -> bool {
    let w = doc_words(s);
    let mut changed = false;
    for block in s.doc.body.iter_mut() {
        let Block::Para(p) = &**block else { continue };
        let markers: Vec<(usize, &InlineObject)> =
            p.objects_with_offsets().filter(|(_, o)| matches!(o, InlineObject::ControlStart { .. } | InlineObject::ControlEnd)).collect();
        // Only the old shape: the exercise control showing a placeholder is the paragraph's only
        // control marker (nothing else opens or closes in the title).
        let [(at, InlineObject::ControlStart { control: ctl })] = markers.as_slice() else { continue };
        if ctl.tag != TAG_EXERCISE || !ctl.showing_placeholder {
            continue;
        }
        let (at, shown) = (*at, ctl.placeholder_shown().to_string());
        let Block::Para(p) = Arc::make_mut(block) else { continue };
        let props = p.props_of_char(at).clone();
        let mut title_ctl = control(TAG_TITLE, w.title_part, ControlLock::SdtLocked);
        title_ctl.placeholder_text = if shown.is_empty() { w.title.to_string() } else { shown };
        title_ctl.showing_placeholder = true;
        // The start right after the exercise's, the end closing the paragraph.
        if p.insert_object(at + OBJ.len_utf8(), InlineObject::ControlStart { control: Box::new(title_ctl) }, &props).is_err() {
            continue;
        }
        let end = p.text.len();
        if p.insert_object(end, InlineObject::ControlEnd, &props).is_err() {
            // Never a start without its end: take it out again.
            let _ = p.delete(at + OBJ.len_utf8(), at + 2 * OBJ.len_utf8());
            continue;
        }
        for o in &mut p.objects {
            if let InlineObject::ControlStart { control: ctl } = o
                && ctl.tag == TAG_EXERCISE
            {
                ctl.showing_placeholder = false;
            }
        }
        changed = true;
    }
    changed
}

/// A saved document keeps a control's placeholder text only while the control shows it, so after
/// reopening, an emptied title, statement or questions part would show the generic "Type here.":
/// the exercise's own words go back on its controls. Nothing shown changes.
fn placeholders(s: &mut Session) {
    let w = doc_words(s);
    let wanted = |tag: &str| match tag {
        TAG_TITLE => Some(w.title),
        TAG_TEXT => Some(w.text),
        TAG_QUESTIONS => Some(w.question),
        _ => None,
    };
    let lacks = |o: &InlineObject| matches!(o, InlineObject::ControlStart { control } if control.placeholder_text.is_empty() && wanted(&control.tag).is_some());
    for block in s.doc.body.iter_mut() {
        if !matches!(&**block, Block::Para(p) if p.objects.iter().any(lacks)) {
            continue;
        }
        let Block::Para(p) = Arc::make_mut(block) else { continue };
        // A title line holding the statement has the statement's placeholder.
        let line = title_line::of_para(p);
        for o in &mut p.objects {
            if let InlineObject::ControlStart { control } = o
                && control.placeholder_text.is_empty()
                && let Some(text) = wanted(&control.tag)
            {
                let text = match line {
                    Some((kind, line)) if control.tag == TAG_TITLE => title_line::placeholder(w, line, kind),
                    _ => text,
                };
                control.placeholder_text = text.to_string();
            }
        }
    }
}

/// The first block of the results summary, when the document has one.
/// A control of an exercise that never shows a placeholder when emptied: an answer (an empty
/// space prints empty), the points, an option's box.
pub(crate) fn no_placeholder(tag: &str) -> bool {
    [TAG_ANSWER, TAG_POINTS, TAG_BOX, TAG_EXPR, TAG_RATIONALE, total_score::TAG_SCORE_TOTAL].contains(&tag)
}

pub(crate) fn results_start(s: &Session) -> Option<usize> {
    scan(s).results.map(|(from, _)| from)
}

/// `doc` without its results summary and its frontispiece: a subdocument's content as a master
/// shows it (the master makes one summary for all its exercises, and has its own frontispiece).
pub(crate) fn without_results(doc: Document) -> Document {
    let mut s = Session::new(doc);
    front::migrate(&mut s);
    // The free paragraph before the summary goes too: the master has its own.
    if let Some((from, to)) = scan(&s).results.map(|(from, to)| (structure::free_before_results(&s, from).unwrap_or(from), to))
        && s.doc.body.get(from..=to).is_some()
    {
        s.doc.body.drain(from..=to);
    }
    if let Some((from, to)) = scan(&s).front
        && s.doc.body.get(from..=to).is_some()
    {
        s.doc.body.drain(from..=to);
    }
    s.doc.ensure_nonempty();
    s.doc
}

/// The series' settings of a document (its first exercise's), to keep over a change that brings
/// in other exercises (a master reloading its subdocuments).
pub(crate) use series::Settings as SeriesSettings;

pub(crate) fn series_settings(s: &Session) -> Option<SeriesSettings> {
    series::settings(s)
}

/// Every exercise takes `set` (when there is one), then the automatic parts are rebuilt.
pub(crate) fn impose_series(s: &mut Session, set: Option<&SeriesSettings>) -> bool {
    match set {
        Some(set) => series::impose(s, set),
        None => update(s),
    }
}

/// A subdocument's file `doc`, written from a master, given back what is the file's own and not
/// the master's (docs/master-documents.md): its styles and document defaults, the exercises'
/// numbering, the series' settings (page breaks, parts shown, graph paper) and its frontispiece,
/// all as in `old`, the file as it was. The content edited in the master stays.
pub(crate) fn keep_own(doc: Document, old: &Document) -> Document {
    let mut own = Session::new(old.clone());
    front::migrate(&mut own);
    let had_exercises = !scan(&own).exercises.is_empty();
    let set = series::settings(&own);
    let numbering = numbering::current(&own);
    let front: Vec<Arc<Block>> = scan(&own).front.and_then(|(a, b)| own.doc.body.get(a..=b)).map(<[Arc<Block>]>::to_vec).unwrap_or_default();
    let mut s = Session::new(doc);
    // The master's DSA formatting stays in the master.
    dsa::leave_out(&mut s.doc, &own.doc);
    // The file's styles, each list a style numbers with still the one this document has.
    std::sync::Arc::make_mut(&mut s.doc.styles).default_chr = own.doc.styles.default_chr.clone();
    std::sync::Arc::make_mut(&mut s.doc.styles).default_para = own.doc.styles.default_para.clone();
    for st in &own.doc.styles.styles {
        let mut st = st.clone();
        st.para.numbering = s.doc.styles.get(&st.id).and_then(|x| x.para.numbering);
        std::sync::Arc::make_mut(&mut s.doc.styles).upsert(st);
    }
    // Its own frontispiece, in place of any.
    if let Some((from, to)) = scan(&s).front
        && s.doc.body.get(from..=to).is_some()
    {
        s.doc.body.drain(from..=to);
    }
    for (k, b) in front.into_iter().enumerate() {
        s.doc.body.insert(k, b);
    }
    if had_exercises {
        let numbering::Numbering { prefix, format, start, separator } = numbering;
        let _ =
            numbering::set(&mut s, numbering::Change { prefix: Some(prefix), format: Some(format), start: Some(start), separator: Some(separator) });
    }
    impose_series(&mut s, set.as_ref());
    s.doc.ensure_nonempty();
    s.doc
}

/// A new subdocument file `doc`, made from a master: the master's DSA formatting stays in the
/// master (docs/master-documents.md), as for a file written back ([`keep_own`]); every style it
/// changed has the formatting it had before.
pub(crate) fn without_dsa(mut doc: Document) -> Document {
    let mut plain = Document::new();
    Arc::make_mut(&mut plain.styles).styles.clear();
    dsa::leave_out(&mut doc, &plain);
    doc
}

/// `doc` with its automatic parts up to date, its results summary included: a subdocument's
/// file, written from a master, opened alone.
pub(crate) fn with_results(doc: Document) -> Document {
    let mut s = Session::new(doc);
    update(&mut s);
    s.doc
}

/// Rebuilds the automatic parts: the questions repeated in each solution and the results summary
/// (moved to, or created at, the end of the document). Returns whether anything changed.
pub(crate) fn update(s: &mut Session) -> bool {
    // A frontispiece in a control (documents from before the Frontispiece Break) becomes one.
    let mut changed = front::migrate(s);
    changed |= expr::convert_all_templates(s);
    changed |= title_controls(s);
    changed |= title_styles(s);
    // A title line holding the statement: no empty statement part besides.
    changed |= title_line::conform(s);
    // A quiz's only question on a title line holding the statement, or back below it.
    changed |= question_line::conform(s);
    // A quiz with more than one question has a statement under its title.
    changed |= title_line::quiz_statements(s);
    // Every exercise letters its own questions, a pasted copy included.
    changed |= own_lists::conform(s);
    // A question's result format written after it, in its words.
    changed |= result_format::sync(s);
    placeholders(s);
    // A series: every exercise has its first one's page breaks, parts shown and graph paper.
    changed |= series::conform(s);
    // The scores tables: one row per exercise, the totals.
    changed |= scores::update(s);
    // The grading scale tables: bound to scores/exercise totals and teacher/both visibility.
    changed |= grading::update(s);
    // The archive's Score property: the scores table's grand total.
    changed |= archive::sync_score(s);
    // The total score lines: the scores table's grand total or the question points.
    changed |= total_score::update(s);
    // An ordinary paragraph after the last exercise, so the text can go on after it.
    changed |= structure::free_paragraph(s);
    let layout = scan(s);
    if layout.exercises.is_empty() {
        // No exercise left: the summary goes with the last one, and every results table.
        changed |= results_table::update(s, &std::collections::HashMap::new());
        changed |= variant_summary::update(s);
        if !remove_summary(s, scan(s).results) {
            return changed;
        }
        s.touch();
        s.clamp_selection();
        return true;
    }
    let w = doc_words(s);
    // The repeated questions, last exercise first so earlier block indices stay valid.
    for e in layout.exercises.iter().rev() {
        changed |= update_prompts(s, e);
    }
    changed |= sync_data_parts(s, w);
    // Page breaks before the exercises and their solutions, as each one's settings say.
    let layout = scan(s);
    changed |= breaks::apply(s, &layout);
    // A lone exercise's title has no number.
    changed |= numbering::apply_single(s, &layout);
    // Hidden solutions stay hidden (their repeated questions were rebuilt).
    changed |= show::apply(s, &layout);
    // Quizzes: points, answer spaces, boxes, answers shown or hidden, a lone question unlettered.
    changed |= items::update(s);
    // The answers: the values of the result equations, by exercise and question.
    let layout = scan(s);
    let calc_opts = super::calc::options_now(s);
    let answers = answers_now(s, &layout, &calc_opts);
    // Calculation questions: their result lines.
    changed |= items::result_lines(s, &layout, &answers);
    changed |= stem_items::problem_guides(s, &answers);
    // The results tables after the exercises that ask for one.
    changed |= results_table::update(s, &answers);
    // The summary by variant after the last exercise (and its results table).
    changed |= variant_summary::update(s);
    let layout = scan(s);
    changed |= match summary_lines(s, &layout, &answers, w) {
        Some(lines) => write_summary(s, &layout, &lines, &calc_opts, w),
        // Nothing to sum up (drawings, matchings alone): no summary.
        None => remove_summary(s, layout.results),
    };
    if changed {
        s.touch();
        s.clamp_selection();
    }
    changed
}

/// Removes the results summary at top-level blocks `results`, when there is one. Returns whether
/// it did.
fn remove_summary(s: &mut Session, results: Option<(usize, usize)>) -> bool {
    let Some((from, to)) = results else { return false };
    if s.doc.body.get(from..=to).is_none() {
        return false;
    }
    s.doc.body.drain(from..=to);
    s.doc.ensure_nonempty();
    true
}
