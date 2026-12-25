//! Unit tests of quiz questions: their modes, answers, result lines and commands.

use super::result_line::LINE_PITCH_PT;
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
