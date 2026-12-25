//! Unit tests of the exercise structure, its commands and its automatic parts.

use super::*;
use wordcraft_doc::Document;

fn session() -> Session {
    let mut s = Session::new(Document::new());
    s.run("document.setText", &json!({"text": "Intro"})).unwrap();
    std::sync::Arc::make_mut(&mut s.doc.styles).default_chr.lang = Some("it-IT".into());
    s
}

fn texts(s: &Session) -> Vec<String> {
    s.doc
        .body
        .iter()
        .map(|b| match &**b {
            Block::Para(p) => plain_shown(p),
            Block::Table(_) => "[table]".into(),
        })
        .collect()
}

/// A new exercise at the caret never takes the graph-paper block the caret is in.
#[test]
fn a_new_exercise_never_takes_the_graph_paper_at_the_caret() {
    let mut s = session();
    s.run("document.setText", &json!({"text": ""})).unwrap();
    s.run("graph.insert", &json!({"placement": "pageEnd"})).unwrap();
    assert!(s.doc.body.iter().any(|b| matches!(&**b, Block::Para(p) if p.props.graph.is_some())));
    s.run("exercise.insert", &json!({"title": "Primo", "questions": ["q"]})).unwrap();
    assert!(s.doc.body.iter().any(|b| matches!(&**b, Block::Para(p) if p.props.graph.is_some())), "{:?}", texts(&s));
    assert_eq!(scan(&s).exercises.len(), 1);
}

/// Found in review: Add Note was offered in an exercise still showing the questions'
/// placeholder, then failed. It is disabled there, with the reason.
#[test]
fn add_note_is_disabled_until_there_is_a_question() {
    let mut s = session();
    s.run("exercise.insert", &json!({"title": "T"})).unwrap();
    let e = s.run("exercise.addNote", &json!({"text": "Nota"})).unwrap_err();
    assert!(matches!(e, CmdError::Disabled(_)), "{e:?}");
    assert!(e.to_string().contains("write a question first"), "{e}");
    s.run("exercise.addQuestion", &json!({"text": "Trova x"})).unwrap();
    s.run("exercise.addNote", &json!({"text": "Nota"})).unwrap();
    assert!(texts(&s).iter().any(|t| t == "Nota"), "{:?}", texts(&s));
}

/// Adding a question or a note after the last question keeps that question's formatting.
#[test]
fn adding_a_question_or_a_note_keeps_the_last_questions_formatting() {
    for command in ["exercise.addQuestion", "exercise.addNote"] {
        let mut s = session();
        s.run("exercise.insert", &json!({"title": "T", "questions": ["Trova x"]})).unwrap();
        let q = texts(&s).iter().position(|t| t == "Trova x").unwrap();
        let Block::Para(p) = &*s.doc.body[q] else { panic!() };
        let x = p.text.find("x").unwrap();
        let at = |off| wordcraft_doc::Pos::new(StoryRef::Body, body_path(q), off);
        s.sel = crate::Selection { anchor: at(x), focus: at(x + 1) };
        s.run("format.bold", &json!({})).unwrap();
        s.run(command, &json!({"text": "Poi"})).unwrap();
        let Block::Para(p) = &*s.doc.body[q] else { panic!() };
        assert_eq!(p.props_of_char(x).bold, Some(true), "{command}: x stays bold");
        assert_ne!(p.props_of_char(p.text.find("Trova").unwrap()).bold, Some(true), "{command}: the rest stays plain");
        assert_eq!(scan(&s).exercises.len(), 1, "{command}");
        assert!(texts(&s).contains(&"Poi".to_string()), "{command}");
    }
}

/// The owner: the paragraph style of the title can't be changed. Another style applied to it
/// (Apply Style, Normal, a heading) gives Exercise Title back at once, so the title keeps its
/// number and stays the exercise's title; its text is still free.
#[test]
fn the_title_style_cannot_be_changed() {
    let mut s = session();
    s.run("exercise.insert", &json!({"title": "Uno", "questions": ["q"]})).unwrap();
    s.run("caret.docEnd", &json!({})).unwrap();
    s.run("exercise.insert", &json!({"title": "Due", "questions": ["q"]})).unwrap();
    let styles = |s: &Session| -> Vec<Option<String>> {
        texts(s)
            .iter()
            .zip(s.doc.body.iter())
            .filter(|(t, _)| *t == "Uno" || *t == "Due")
            .map(|(_, b)| match &**b {
                Block::Para(p) => p.props.style.clone(),
                Block::Table(_) => None,
            })
            .collect()
    };
    for style in ["Normal", "Heading1", "ExerciseQuestion"] {
        s.run("select.text", &json!({"text": "Uno"})).unwrap();
        s.run("para.style", &json!({"style": style})).unwrap();
        assert_eq!(styles(&s), [Some(STYLE_TITLE.to_string()), Some(STYLE_TITLE.to_string())], "{style}");
        let e = scan(&s);
        assert_eq!(e.exercises.len(), 2, "{style}");
        assert_eq!(e.exercises.iter().map(|e| e.questions.len()).collect::<Vec<_>>(), [1, 1], "{style}");
    }
    // Over both titles at once (and the text between): both keep it.
    s.run("select.all", &json!({})).unwrap();
    s.run("para.style", &json!({"style": "Normal"})).unwrap();
    assert_eq!(styles(&s), [Some(STYLE_TITLE.to_string()), Some(STYLE_TITLE.to_string())]);
    assert_eq!(scan(&s).exercises.len(), 2);
}

/// An exercise number past what the platform counts never wraps onto another exercise.
#[test]
fn a_huge_exercise_number_names_no_exercise() {
    let mut s = session();
    s.run("exercise.insert", &json!({"title": "T"})).unwrap();
    for n in [u64::MAX, 4_294_967_297, 2] {
        assert!(s.run("exercise.variant", &json!({"exercise": n, "active": 0})).is_err(), "{n}");
    }
    assert!(s.run("exercise.variant", &json!({"exercise": 1, "active": u64::MAX})).is_ok());
}

#[test]
fn an_exercise_has_a_rigid_structure_and_one_summary_at_the_end() {
    let mut s = session();
    s.run(
        "exercise.insert",
        &json!({"title": "Trave appoggiata", "text": "Una trave di luce L = 4.5 m…", "questions": ["Il momento massimo", "La reazione"]}),
    )
    .unwrap();
    let t = texts(&s);
    assert_eq!(
        t,
        [
            "Intro",
            "Trave appoggiata",
            "Una trave di luce L = 4.5 m…",
            "Il momento massimo",
            "La reazione",
            "Risoluzione",
            "a) Il momento massimo",
            "",
            "b) La reazione",
            "",
            // The free paragraph after the exercise, before the summary.
            "",
            "Riepilogo dei risultati",
            "a) risultato non indicato",
            "b) risultato non indicato",
        ],
    );
    // The structure is made of locked controls.
    let layout = scan(&s);
    assert_eq!(layout.exercises.len(), 1);
    let questions: Vec<&str> = layout.exercises[0].questions.iter().map(|q| q.text.as_str()).collect();
    assert_eq!(questions, ["Il momento massimo", "La reazione"]);
    assert_eq!(opener(&s, 1, TAG_EXERCISE).map(|c| c.lock), Some(ControlLock::SdtLocked));
    assert_eq!(opener(&s, 6, TAG_PROMPT).map(|c| c.lock), Some(ControlLock::SdtContentLocked));
    // A second exercise: the summary stays one, at the end.
    s.sel = crate::Selection::caret(wordcraft_doc::Pos::new(StoryRef::Body, body_path(9), 0));
    s.run("exercise.insert", &json!({"title": "Secondo", "questions": ["x"]})).unwrap();
    let t = texts(&s);
    assert_eq!(t.iter().filter(|x| *x == "Riepilogo dei risultati").count(), 1);
    assert_eq!(t.last().map(String::as_str), Some("a) risultato non indicato"));
    assert!(t.contains(&"Esercizio 2".to_string()) && !t.iter().any(|x| x.contains(" — ")), "{t:?}");
    let second = t.iter().position(|x| x == "a) x").unwrap();
    // Its working space, then the free paragraph after the last exercise.
    assert_eq!(t[second + 1..second + 4], ["", "", "Riepilogo dei risultati"], "{t:?}");
}

/// Exercise titles number themselves through their style: Esercizio 1., Esercizio 2.; a
/// document whose title style has no numbering gets it with the next exercise.
#[test]
fn exercise_titles_are_numbered() {
    let mut s = session();
    s.run("exercise.insert", &json!({"title": "Primo", "questions": ["q"]})).unwrap();
    // Numbering taken away (a document from before): the next insert puts it back.
    if let Some(st) = std::sync::Arc::make_mut(&mut s.doc.styles).styles.iter_mut().find(|st| st.id == STYLE_TITLE) {
        st.para.numbering = None;
    }
    // The caret still in the first exercise's title: the second goes after the first.
    s.run("exercise.insert", &json!({"title": "Secondo", "questions": ["q"]})).unwrap();
    let first = scan(&s);
    assert_eq!(first.exercises.len(), 2);
    let t = texts(&s);
    let (one, two) = (t.iter().position(|x| x == "Primo").unwrap(), t.iter().position(|x| x == "Secondo").unwrap());
    assert!(t[one..two].iter().any(|x| x == "a) q"), "the first is whole before the second: {t:?}");
    // The caret in the results summary: a new exercise goes before it.
    let summary = t.iter().position(|x| x == "Riepilogo dei risultati").unwrap();
    s.sel = crate::Selection::caret(wordcraft_doc::Pos::new(StoryRef::Body, body_path(summary + 1), 0));
    s.run("exercise.insert", &json!({"title": "Terzo", "questions": ["q"]})).unwrap();
    let t = texts(&s);
    assert!(t.iter().position(|x| x == "Terzo").unwrap() < t.iter().position(|x| x == "Riepilogo dei risultati").unwrap(), "{t:?}");
    let mut counters = wordcraft_doc::numbering::Counters::default();
    let labels: Vec<String> = s
        .doc
        .body
        .iter()
        .filter_map(|b| match &**b {
            Block::Para(p) if p.props.style.as_deref() == Some(STYLE_TITLE) => {
                let n = s.doc.styles.resolve_para(&p.props).numbering?;
                counters.next_label(&s.doc.numbering, n.num, n.level).map(|(l, _)| l)
            }
            _ => None,
        })
        .collect();
    assert_eq!(labels, ["Esercizio 1.", "Esercizio 2.", "Esercizio 3."]);
}

#[test]
fn an_empty_paragraph_at_the_caret_gives_way_to_the_exercise() {
    let mut s = session();
    s.run("document.setText", &json!({"text": ""})).unwrap();
    s.run("exercise.insert", &json!({"title": "Primo", "questions": ["q"]})).unwrap();
    let t = texts(&s);
    assert_eq!(t.first().map(String::as_str), Some("Primo"), "no blank line before the title: {t:?}");
    assert_eq!(scan(&s).exercises.len(), 1);
    // A paragraph with text stays where it is.
    let mut s = session();
    s.run("exercise.insert", &json!({"title": "Primo", "questions": ["q"]})).unwrap();
    assert_eq!(texts(&s)[..2], ["Intro", "Primo"]);
}

#[test]
fn question_rounding_and_units_follow_the_final_calculation() {
    let mut s = session();
    s.run("exercise.insert", &json!({"questions": ["Lunghezza", "Forza"]})).unwrap();
    s.run("calc.options", &json!({"scope": "document", "layout": "lines", "steps": true})).unwrap();
    s.run(
        "exercise.questions",
        &json!({
            "exercise": 1, "question": 1, "resultFormat": {"unit": "m", "decimals": 2, "step": "0,05", "stepMode": "up"}
        }),
    )
    .unwrap();
    s.run("exercise.questions", &json!({"exercise": 1, "question": 2, "resultFormat": {"unit": "kN", "decimals": 2}})).unwrap();
    for (question, formula) in [(1, "(t + 1 cm)·4 = 1017.32 cm"), (2, "F_cu = 87 kN - 8 kN")] {
        s.run("exercise.goWorking", &json!({"exercise": 1, "question": question})).unwrap();
        s.run("calc.insert", &json!({"text": "base = 100 cm"})).unwrap();
        s.run("text.newParagraph", &json!({})).unwrap();
        let inserted = s.run("calc.insert", &json!({"text": formula})).unwrap();
        let expected = if question == 1 { "2.55m" } else { "79.00kN" };
        assert!(inserted["shown"].as_str().is_some_and(|line| line.replace(char::is_whitespace, "").contains(expected)), "{inserted}");
    }
    let check = |s: &mut Session| {
        let st = s.run("exercise.questions", &json!({"exercise": 1})).unwrap();
        assert_eq!(st["questions"][0]["result"], "t = 2.55 m", "{st}");
        assert_eq!(st["questions"][1]["result"], "F_cu = 79.00 kN", "{st}");
        let visible = texts(s);
        assert!(visible.iter().any(|t| t == "a) t = 2.55 m"), "{visible:?}");
        assert!(visible.iter().any(|t| t == "b) F_cu = 79.00 kN"), "{visible:?}");
    };
    check(&mut s);
    let bytes = crate::io::save_bytes("exercise.docx", &s.doc).unwrap();
    s.doc = crate::io::open_bytes("exercise.docx", &bytes).unwrap();
    check(&mut s);
    s.run("exercise.questions", &json!({"exercise": 1, "question": 1, "resultFormat": null})).unwrap();
    assert!(texts(&s).iter().any(|t| t == "a) t = 253.33 cm"), "{:?}", texts(&s));
}

/// Found in use: a solved unknown in metres kept `t = 2.53 m` with the question asking cm.
#[test]
fn question_unit_converts_a_solved_unknown() {
    let mut s = session();
    s.run("exercise.insert", &json!({"questions": ["Sporgenza"]})).unwrap();
    s.run("calc.options", &json!({"scope": "document", "layout": "lines", "steps": true})).unwrap();
    s.run("exercise.goWorking", &json!({"exercise": 1, "question": 1})).unwrap();
    for t in ["ρ_liq = 10 kN/m^3", "F_p = 8 kN"] {
        s.run("calc.insert", &json!({"text": t})).unwrap();
        s.run("text.newParagraph", &json!({})).unwrap();
    }
    s.run("calc.insert", &json!({"text": "(2.8 m − t)·3 m·(1 m)·ρ_liq = F_p"})).unwrap();
    let st = s.run("exercise.questions", &json!({"exercise": 1})).unwrap();
    assert_eq!(st["questions"][0]["result"], "t = 2.533 m", "{st}");
    s.run("exercise.questions", &json!({"exercise": 1, "question": 1, "resultFormat": {"unit": "cm", "decimals": 2}})).unwrap();
    let st = s.run("exercise.questions", &json!({"exercise": 1})).unwrap();
    assert_eq!(st["questions"][0]["result"], "t = 253.33 cm", "{st}");
    // The format is written after the question, not in its text nor in the solution's copy.
    assert_eq!(st["questions"][0]["text"], "Sporgenza", "{st}");
    let t = texts(&s);
    assert_eq!(t.iter().filter(|x| x.contains("Sporgenza (in cm, 2 decimali)")).count(), 1, "{t:?}");
    assert!(t.iter().any(|x| x.ends_with("Sporgenza")), "{t:?}");
    s.run("exercise.questions", &json!({"exercise": 1, "question": 1, "resultFormat": {"step": "0.05", "stepMode": "up"}})).unwrap();
    assert!(texts(&s).iter().any(|x| x.ends_with("Sporgenza (arrotondato per eccesso a 0,05)")), "{:?}", texts(&s));
    s.run("exercise.questions", &json!({"exercise": 1, "question": 1, "resultFormat": null})).unwrap();
    assert!(!texts(&s).iter().any(|x| x.contains('(')), "{:?}", texts(&s));
}

#[test]
fn result_equations_fill_the_summary() {
    let mut s = session();
    s.run("exercise.insert", &json!({"title": "Trave", "questions": ["Momento", "Taglio"]})).unwrap();
    // Type the solution in the free paragraph after the repeated questions.
    let free = texts(&s).iter().position(|t| t == "b) Taglio").unwrap() + 1;
    s.sel = crate::Selection::caret(wordcraft_doc::Pos::new(StoryRef::Body, body_path(free), 0));
    for t in ["L = 4.5 m", "q = 12 kN/m", "M = q·L^2/8"] {
        s.run("calc.insert", &json!({"text": t})).unwrap();
        s.run("text.insert", &json!({"text": " "})).unwrap();
    }
    // The caret is after the last equation: step back onto it and mark it.
    let mut at = s.sel.focus.clone();
    at.off -= 1 + OBJ.len_utf8();
    s.sel = crate::Selection::caret(at);
    s.run("equation.answer", &json!({"question": 1})).unwrap();
    let t = texts(&s);
    assert!(t.contains(&"a) M = 30.375 kN·m".to_string()), "{t:?}");
    assert!(t.contains(&"b) risultato non indicato".to_string()), "{t:?}");
    // The result is an equation (built up: subscripts, upright units), not a calculation:
    // reported here by its linear text.
    let summary = s.doc.body.iter().rev().find_map(|b| match &**b {
        Block::Para(p) if plain(p) == "a)" => Some(p.clone()),
        _ => None,
    });
    let summary = summary.unwrap();
    let eqs: Vec<_> = summary
        .objects
        .iter()
        .filter_map(|o| match o {
            InlineObject::Equation { linear, math, .. } => Some((linear.clone(), math.calc, math.answer, math.nodes.is_empty())),
            _ => None,
        })
        .collect();
    assert_eq!(eqs.len(), 1, "{eqs:?}");
    assert_eq!(eqs[0].0, "M = 30.375 kN·m");
    assert!(!eqs[0].1 && eqs[0].2 == 0 && !eqs[0].3, "{eqs:?}");
    // The mark survives saving.
    let bytes = crate::io::save_bytes("e.xmath", &s.doc).unwrap();
    let doc = crate::io::open_bytes("e.xmath", &bytes).unwrap();
    let marked = doc
        .body
        .iter()
        .any(|b| matches!(&**b, Block::Para(p) if p.objects.iter().any(|o| matches!(o, InlineObject::Equation { math, .. } if math.answer == 1))));
    assert!(marked);
}

/// Found in use: the summary wrote results as linear text (`V_B = 14.075 kN`). They are
/// equations, subscripts built up, two results of one question side by side with `; `.
#[test]
fn summary_results_are_equations_with_subscripts() {
    let mut s = session();
    s.run("exercise.insert", &json!({"title": "Trave", "questions": ["Reazioni"]})).unwrap();
    let free = texts(&s).iter().position(|t| t == "Reazioni").map(|i| i + 1).unwrap();
    let free = texts(&s).iter().skip(free).position(|t| t == "Reazioni").map_or(free, |k| free + k + 1);
    s.sel = crate::Selection::caret(wordcraft_doc::Pos::new(StoryRef::Body, body_path(free), 0));
    for t in ["V_B = 14 kN", "V_A = 26 kN"] {
        s.run("calc.insert", &json!({"text": t})).unwrap();
        let mut at = s.sel.focus.clone();
        at.off -= OBJ.len_utf8();
        s.sel = crate::Selection::caret(at);
        s.run("equation.answer", &json!({"question": 1})).unwrap();
        let mut at = s.sel.focus.clone();
        at.off += OBJ.len_utf8();
        s.sel = crate::Selection::caret(at);
        s.run("text.insert", &json!({"text": " "})).unwrap();
    }
    let p = s.doc.body.last().and_then(|b| b.as_para()).cloned().unwrap();
    let eqs: Vec<&wordcraft_doc::math::Math> =
        p.objects.iter().filter_map(|o| if let InlineObject::Equation { math, .. } = o { Some(math) } else { None }).collect();
    assert_eq!(eqs.len(), 2, "{:?}", p.text);
    for m in &eqs {
        assert!(!m.calc && m.answer == 0);
        assert!(matches!(m.nodes.first(), Some(wordcraft_doc::math::MNode::Script { .. })), "{:?}", m.nodes);
    }
    // The question's letter, then the two with `; ` between them.
    assert_eq!(p.text.chars().filter(|&c| c != OBJ).collect::<String>(), "a) ; ");
    assert_eq!(plain_shown(&p), "a) V_B = 14 kN; V_A = 26 kN");
}

#[test]
fn adding_questions_updates_the_repeated_questions() {
    let mut s = session();
    s.run("exercise.insert", &json!({})).unwrap();
    // Empty: placeholders; the caret is in the exercise.
    assert_eq!(s.run("exercise.info", &json!({})).unwrap()["questions"], json!([]));
    s.run("exercise.addQuestion", &json!({"text": "Prima"})).unwrap();
    s.run("exercise.addQuestion", &json!({"text": "Seconda"})).unwrap();
    let info = s.run("exercise.info", &json!({})).unwrap();
    assert_eq!(info["questions"], json!(["Prima", "Seconda"]));
    let t = texts(&s);
    assert!(t.contains(&"a) Prima".to_string()) && t.contains(&"b) Seconda".to_string()), "{t:?}");
}

#[test]
fn working_between_the_questions_stays_with_its_question() {
    let mut s = session();
    s.run("exercise.insert", &json!({"title": "T", "questions": ["Prima", "Seconda"]})).unwrap();
    let write = |s: &mut Session, after: &str, text: &str| {
        let at = texts(s).iter().position(|t| t == after).unwrap() + 1;
        s.sel = crate::Selection::caret(wordcraft_doc::Pos::new(StoryRef::Body, body_path(at), 0));
        s.run("text.insert", &json!({"text": text})).unwrap();
    };
    // Each question has its own space in the solution.
    write(&mut s, "a) Prima", "lavoro a");
    write(&mut s, "b) Seconda", "lavoro b");
    let solution = |s: &Session| {
        let t = texts(s);
        let from = t.iter().position(|t| t == "Risoluzione").unwrap();
        // Up to the free paragraph after the exercise, before the summary.
        let to = t.iter().position(|t| t == "Riepilogo dei risultati").unwrap() - 1;
        t[from + 1..to].to_vec()
    };
    assert_eq!(solution(&s), ["a) Prima", "lavoro a", "b) Seconda", "lavoro b"]);
    // A new question comes after the working of the last one, with room to write.
    s.sel = crate::Selection::caret(wordcraft_doc::Pos::new(StoryRef::Body, body_path(texts(&s).iter().position(|t| t == "Seconda").unwrap()), 0));
    s.run("exercise.addQuestion", &json!({"text": "Terza"})).unwrap();
    assert_eq!(solution(&s), ["a) Prima", "lavoro a", "b) Seconda", "lavoro b", "c) Terza", ""]);
    // A question edited in place keeps its working.
    let q = texts(&s).iter().position(|t| t == "Prima").unwrap();
    let end = match &*s.doc.body[q] {
        Block::Para(p) => p.text.len(),
        Block::Table(_) => 0,
    };
    s.sel = crate::Selection::caret(wordcraft_doc::Pos::new(StoryRef::Body, body_path(q), end));
    s.run("text.insert", &json!({"text": " bis"})).unwrap();
    assert_eq!(solution(&s)[..2], ["a) Prima bis", "lavoro a"]);
    // A removed question's prompt goes; the working stays, and the next prompts relabel.
    let q = texts(&s).iter().position(|t| t == "Prima bis").unwrap();
    let end = match &*s.doc.body[q] {
        Block::Para(p) => p.text.len(),
        Block::Table(_) => 0,
    };
    let pos = |off| wordcraft_doc::Pos::new(StoryRef::Body, body_path(q), off);
    s.sel = crate::Selection { anchor: pos(OBJ.len_utf8()), focus: pos(end) };
    s.run("text.delete", &json!({})).unwrap();
    assert_eq!(solution(&s), ["lavoro a", "a) Seconda", "lavoro b", "b) Terza", ""]);
    // An equation worked under a question is its result by default.
    let at = texts(&s).iter().position(|t| t == "lavoro b").unwrap();
    s.sel = crate::Selection::caret(wordcraft_doc::Pos::new(StoryRef::Body, body_path(at), "lavoro b".len()));
    s.run("calc.insert", &json!({"text": "x = 2"})).unwrap();
    assert_eq!(s.run("equation.answer", &json!({})).unwrap()["answer"], json!(1));
    // The Result button: off, then on again (the question it is worked under).
    assert_eq!(s.run("equation.answer", &json!({"toggle": true})).unwrap()["answer"], json!(0));
    assert_eq!(s.run("equation.answer", &json!({"toggle": true})).unwrap()["answer"], json!(1));
}

#[test]
fn an_exercise_is_a_sandbox() {
    let mut s = session();
    s.run("calc.insert", &json!({"text": "a = 2 m"})).unwrap();
    s.run("exercise.insert", &json!({"title": "Uno", "questions": ["q"]})).unwrap();
    let free = texts(&s).iter().position(|t| t == "a) q").unwrap() + 1;
    s.sel = crate::Selection::caret(wordcraft_doc::Pos::new(StoryRef::Body, body_path(free), 0));
    // Inside, the document's `a` is unknown; `b` defined inside stays inside.
    s.run("calc.insert", &json!({"text": "b = 3 m"})).unwrap();
    s.run("text.insert", &json!({"text": " "})).unwrap();
    s.run("calc.insert", &json!({"text": "a ="})).unwrap();
    s.sel = crate::Selection::caret(wordcraft_doc::Pos::new(StoryRef::Body, body_path(0), 0));
    s.run("caret.lineEnd", &json!({})).ok();
    s.run("calc.insert", &json!({"text": "b ="})).unwrap();
    let r = s.run("calc.recalculate", &json!({})).unwrap();
    let errors: Vec<String> = r["errors"].as_array().unwrap().iter().map(|e| e["error"].as_str().unwrap_or_default().to_string()).collect();
    assert!(errors.iter().any(|e| e.contains("unknown name a")), "{errors:?}");
    assert!(errors.iter().any(|e| e.contains("unknown name b")), "{errors:?}");
    // The document's parameters are only its own.
    let vars = s.run("calc.variables", &json!({})).unwrap();
    let names: Vec<&str> = vars["variables"].as_array().unwrap().iter().map(|v| v["name"].as_str().unwrap()).collect();
    assert_eq!(names, ["a"]);
}

#[test]
fn questions_nest_and_notes_sit_between_them() {
    let mut s = session();
    s.run(
        "exercise.insert",
        &json!({"title": "T", "questions": ["Reazioni", {"text": "In A", "level": 1}, {"text": "In B", "level": 1}, {"text": "Verticale", "level": 2}, "Momento"]}),
    )
    .unwrap();
    // A note after the questions, then one more question: the note is not a question.
    s.run("exercise.addNote", &json!({"text": "Si trascuri il peso proprio."})).unwrap();
    s.run("exercise.addQuestion", &json!({"text": "Taglio"})).unwrap();
    s.run("exercise.addQuestion", &json!({"text": "In mezzeria", "sub": true})).unwrap();
    let info = s.run("exercise.info", &json!({})).unwrap();
    assert_eq!(info["labels"], json!(["a)", "a.1)", "a.2)", "a.2.1)", "b)", "c)", "c.1)"]));
    assert_eq!(info["questions"][5], "Taglio");
    let t = texts(&s);
    assert!(t.contains(&"Si trascuri il peso proprio.".to_string()), "{t:?}");
    assert!(t.contains(&"a.2.1) Verticale".to_string()), "{t:?}");
    assert!(t.contains(&"c.1) risultato non indicato".to_string()), "{t:?}");
    assert!(!t.iter().any(|x| x.contains("trascuri") && x.contains(')')), "a note is never repeated as a question: {t:?}");
}

#[test]
fn data_and_variants_feed_the_sandbox() {
    let mut s = session();
    s.run("exercise.insert", &json!({"title": "Trave", "questions": ["Momento"]})).unwrap();
    let data = json!({
        "items": [
            {"symbol": "L", "description": "luce", "unit": "m", "values": ["4.5", "6"]},
            {"symbol": "q", "description": "carico", "unit": "kN/m", "values": ["12", "10"]}
        ],
        "variants": ["A", "B"],
        "active": 0
    });
    s.run("exercise.setData", &json!({"data": data})).unwrap();
    let t = texts(&s);
    // The variant is named on the exercise's tab, not in the data part.
    assert!(t.contains(&"Dati".to_string()), "{t:?}");
    assert_eq!(
        s.doc.control_ranges(StoryRef::Body).iter().find(|r| r.control.tag == TAG_EXERCISE).and_then(|r| active_variant(&r.control)),
        Some("A".into())
    );
    assert!(t.contains(&"luce: L = 4.5 m".to_string()), "{t:?}");
    // The unit is set in the Unit style.
    let unit_runs = s.doc.body.iter().filter_map(|b| match &**b {
        Block::Para(p) => Some(p.runs.iter().filter(|r| r.props.style.as_deref() == Some(super::super::calc::UNIT_STYLE)).count()),
        _ => None,
    });
    assert_eq!(unit_runs.sum::<usize>(), 2);
    // The solution uses the data without defining them.
    let free = t.iter().position(|x| x == "a) Momento").unwrap() + 1;
    s.sel = crate::Selection::caret(wordcraft_doc::Pos::new(StoryRef::Body, body_path(free), 0));
    s.run("calc.insert", &json!({"text": "M = q·L^2/8"})).unwrap();
    let mut at = s.sel.focus.clone();
    at.off -= OBJ.len_utf8();
    s.sel = crate::Selection::caret(at);
    s.run("equation.answer", &json!({"question": 1})).unwrap();
    assert!(texts(&s).contains(&"a) M = 30.375 kN·m".to_string()), "{:?}", texts(&s));
    // Variant B: everything follows.
    s.run("exercise.variant", &json!({"exercise": 1, "active": 1})).unwrap();
    let t = texts(&s);
    assert!(t.contains(&"luce: L = 6 m".to_string()), "{t:?}");
    assert!(t.contains(&"a) M = 45 kN·m".to_string()), "{t:?}");
    // A lone exercise has no label: the variant alone heads its results.
    assert!(t.contains(&"Variante B".to_string()), "{t:?}");
    // The data survive saving.
    let bytes = crate::io::save_bytes("e.xmath", &s.doc).unwrap();
    let doc = crate::io::open_bytes("e.xmath", &bytes).unwrap();
    let mut back = Session::new(doc);
    let info = back.run("exercise.data", &json!({"exercise": 1})).unwrap();
    assert_eq!(info["data"]["items"][1]["values"], json!(["12", "10"]));
    assert_eq!(info["data"]["active"], 1);
    // Bad data are reported per item.
    s.run(
        "exercise.setData",
        &json!({"exercise": 1, "data": {"items": [{"symbol": "x y", "values": ["1"]}, {"symbol": "z", "unit": "m", "values": ["2 $"]}]}}),
    )
    .unwrap();
    let errors = s.run("exercise.data", &json!({"exercise": 1})).unwrap()["errors"].clone();
    assert!(errors[0].is_string() && errors[1].is_string(), "{errors}");
    // No data: the data part goes away.
    s.run("exercise.setData", &json!({"exercise": 1, "data": {}})).unwrap();
    assert!(!texts(&s).iter().any(|x| x.starts_with("Dati")));
}

#[test]
fn data_are_edited_in_place_as_equations() {
    let mut s = session();
    s.run("exercise.insert", &json!({"title": "Trave", "questions": ["Momento"]})).unwrap();
    let data = json!({"items": [{"equation": "L = 4.5 m", "description": "luce"}], "variants": ["A", "B"], "active": 0});
    s.run("exercise.setData", &json!({"data": data})).unwrap();
    let info = s.run("exercise.data", &json!({"exercise": 1})).unwrap();
    assert_eq!(info["data"]["items"][0]["symbol"], "L");
    assert_eq!(info["data"]["items"][0]["unit"], "m");
    assert_eq!(info["data"]["items"][0]["values"], json!(["4.5", ""]));
    let line = |s: &Session| s.doc.body.iter().position(|b| matches!(&**b, Block::Para(p) if plain(p).starts_with("luce:"))).unwrap();
    // Retype the line: nothing changes while the caret is in it.
    let at = line(&s);
    let len = s.doc.para(StoryRef::Body, &body_path(at)).unwrap().text.len();
    let end = s.doc.clamp(&wordcraft_doc::Pos::body(at, len));
    s.sel = crate::Selection { anchor: wordcraft_doc::Pos::body(at, 0), focus: end };
    s.run("text.insert", &json!({"text": "campata: L = 6 cm"})).unwrap();
    s.run("text.insert", &json!({"text": " "})).unwrap();
    assert_eq!(s.run("exercise.data", &json!({"exercise": 1})).unwrap()["data"]["items"][0]["values"][0], "4.5");
    assert!(texts(&s).iter().any(|t| t.starts_with("campata: L = 6 cm")), "{:?}", texts(&s));
    // A new line is a new datum.
    s.run("text.newParagraph", &json!({})).unwrap();
    s.run("text.insert", &json!({"text": "q = 12 kN/m"})).unwrap();
    // The caret leaves: the lines are the data now, and the part is rebuilt from them.
    s.sel = crate::Selection::caret(wordcraft_doc::Pos::body(0, 0));
    s.run("exercise.info", &json!({})).unwrap();
    let info = s.run("exercise.data", &json!({"exercise": 1})).unwrap();
    assert_eq!(info["data"]["items"][0], json!({"symbol": "L", "description": "campata", "unit": "cm", "values": ["6", ""]}));
    assert_eq!(info["data"]["items"][1], json!({"symbol": "q", "description": "", "unit": "kN/m", "values": ["12", "12"]}));
    let t = texts(&s);
    assert!(t.contains(&"campata: L = 6 cm".to_string()) && t.contains(&"q = 12 kN/m".to_string()), "{t:?}");
    // A line deleted removes its datum.
    let at = s.doc.body.iter().position(|b| matches!(&**b, Block::Para(p) if plain(p) == "q = 12 kN/m")).unwrap();
    let len = s.doc.para(StoryRef::Body, &body_path(at)).unwrap().text.len();
    let end = s.doc.clamp(&wordcraft_doc::Pos::body(at, len));
    s.sel = crate::Selection { anchor: s.doc.clamp(&wordcraft_doc::Pos::body(at, 0)), focus: end };
    s.run("text.backspace", &json!({})).unwrap();
    s.sel = crate::Selection::caret(wordcraft_doc::Pos::body(0, 0));
    s.run("exercise.info", &json!({})).unwrap();
    let info = s.run("exercise.data", &json!({"exercise": 1})).unwrap();
    assert_eq!(info["data"]["items"].as_array().map(Vec::len), Some(1), "{info}");
}

/// The title paragraph's text (without the control markers).
fn title(s: &Session) -> String {
    s.doc
        .body
        .iter()
        .find_map(|b| match &**b {
            Block::Para(p) if p.props.style.as_deref() == Some(STYLE_TITLE) => Some(plain(p)),
            _ => None,
        })
        .unwrap_or_default()
}

/// The first exercise's title as the exercise reads it (Exercise Info, the summary's source).
fn known_title(s: &Session) -> String {
    scan(s).exercises.first().map(|e| e.title.clone()).unwrap_or_default()
}

/// The title is the user's text: typed over its placeholder (New Exercise without a title,
/// as the ribbon makes it), selected and replaced, deleted with Backspace and Delete; the
/// structure stays, and the summary, Exercise Info, undo and saving follow it. A title
/// placeholder on the exercise control (whose content is the whole exercise) made typing try
/// to replace the whole exercise, which its locked parts refused.
#[test]
fn the_title_is_editable_in_place() {
    let mut s = session();
    s.run("exercise.insert", &json!({})).unwrap();
    assert_eq!(title(&s), "Titolo dell'esercizio");
    assert_eq!(s.run("exercise.info", &json!({})).unwrap()["title"], json!(""));
    // Typing at the caret (left in the title) replaces the placeholder, only it.
    s.run("text.insert", &json!({"text": "Trave"})).unwrap();
    assert_eq!(title(&s), "Trave");
    let layout = scan(&s);
    assert_eq!(layout.exercises.len(), 1);
    assert!(
        layout.exercises[0].text_blocks.is_some() && layout.exercises[0].question_blocks.is_some() && layout.exercises[0].solution_blocks.is_some()
    );
    assert_eq!(s.run("exercise.info", &json!({})).unwrap()["title"], json!("Trave"));
    assert_eq!(known_title(&s), "Trave");
    // Typing goes on at the end, Backspace and Delete take letters away.
    s.run("text.insert", &json!({"text": " appoggiata"})).unwrap();
    s.run("text.backspace", &json!({})).unwrap();
    s.run("caret.home", &json!({})).unwrap();
    s.run("text.delete", &json!({})).unwrap();
    assert_eq!(title(&s), "rave appoggiat");
    // Selected and replaced.
    s.run("select.text", &json!({"text": "rave appoggiat"})).unwrap();
    s.run("text.insert", &json!({"text": "Ponte"})).unwrap();
    assert_eq!(title(&s), "Ponte");
    assert_eq!(known_title(&s), "Ponte");
    // Undo and redo take the title, and the summary, with them.
    s.run("edit.undo", &json!({})).unwrap();
    assert_eq!(title(&s), "rave appoggiat");
    assert_eq!(known_title(&s), "rave appoggiat");
    s.run("edit.redo", &json!({})).unwrap();
    assert_eq!(title(&s), "Ponte");
    assert_eq!(known_title(&s), "Ponte");
    // Saved and opened again: the title stays, and stays editable.
    let bytes = crate::io::save_bytes("e.xmath", &s.doc).unwrap();
    let mut doc = crate::io::open_bytes("e.xmath", &bytes).unwrap();
    // Italian as it opens (the words come from the preferences, else the document's language).
    std::sync::Arc::make_mut(&mut doc.styles).default_chr.lang = Some("it-IT".into());
    let mut s = Session::new(doc);
    std::sync::Arc::make_mut(&mut s.doc.styles).default_chr.lang = Some("it-IT".into());
    assert_eq!(title(&s), "Ponte");
    let at = s.doc.body.iter().position(|b| matches!(&**b, Block::Para(p) if p.props.style.as_deref() == Some(STYLE_TITLE))).unwrap();
    s.sel = crate::Selection::caret(wordcraft_doc::Pos::new(StoryRef::Body, body_path(at), 2 * OBJ.len_utf8()));
    s.run("text.insert", &json!({"text": "Il "})).unwrap();
    assert_eq!(title(&s), "Il Ponte");
    assert_eq!(known_title(&s), "Il Ponte");
    // All of it deleted: the placeholder comes back, the structure stays.
    s.run("select.text", &json!({"text": "Il Ponte"})).unwrap();
    s.run("text.delete", &json!({})).unwrap();
    assert_eq!(title(&s), "Titolo dell'esercizio");
    assert_eq!(known_title(&s), "");
    assert_eq!(scan(&s).exercises.len(), 1);
    s.run("text.insert", &json!({"text": "Di nuovo"})).unwrap();
    assert_eq!(title(&s), "Di nuovo");
}

/// Exercises made before the title had its own control (the placeholder on the exercise
/// control) get one as they open, so their title can be typed over.
#[test]
fn an_old_exercise_gets_its_title_control() {
    let mut s = session();
    s.run("exercise.insert", &json!({})).unwrap();
    // The old shape: the title control taken away, the exercise control showing the placeholder.
    let mut doc = s.doc.clone();
    let at = doc.body.iter().position(|b| matches!(&**b, Block::Para(p) if p.props.style.as_deref() == Some(STYLE_TITLE))).unwrap();
    let Some(Block::Para(p)) = doc.body.get_mut(at).map(Arc::make_mut) else { panic!("no title") };
    let end = p.text.len() - OBJ.len_utf8();
    p.delete(end, p.text.len()).unwrap();
    p.delete(OBJ.len_utf8(), 2 * OBJ.len_utf8()).unwrap();
    for o in &mut p.objects {
        if let InlineObject::ControlStart { control } = o {
            control.placeholder_text = "Titolo dell'esercizio".into();
            control.showing_placeholder = true;
        }
    }
    assert_eq!(p.objects.len(), 1);
    let mut s = Session::new(doc);
    std::sync::Arc::make_mut(&mut s.doc.styles).default_chr.lang = Some("it-IT".into());
    assert!(opener(&s, at, TAG_TITLE).is_some_and(|c| c.showing_placeholder));
    assert!(opener(&s, at, TAG_EXERCISE).is_some_and(|c| !c.showing_placeholder));
    s.sel = crate::Selection::caret(wordcraft_doc::Pos::new(StoryRef::Body, body_path(at), OBJ.len_utf8()));
    s.run("text.insert", &json!({"text": "Vecchio"})).unwrap();
    assert_eq!(title(&s), "Vecchio");
    assert_eq!(known_title(&s), "Vecchio");
    assert_eq!(scan(&s).exercises.len(), 1);
}

#[test]
fn a_second_summary_never_takes_user_text_with_it() {
    let mut s = session();
    s.run("exercise.insert", &json!({"title": "Uno", "questions": ["q"]})).unwrap();
    // A copy of the summary pasted at the top, with the user's text between the two.
    let n = s.doc.body.len();
    let summary: Vec<_> = s.doc.body[n - 3..].to_vec();
    s.doc.body.splice(0..0, summary);
    update(&mut s);
    let after = texts(&s);
    assert!(after.contains(&"Intro".to_string()), "{after:?}");
    assert!(after.contains(&"Uno".to_string()), "{after:?}");
}

#[test]
fn hostile_data_never_breaks_the_runs_or_other_exercises() {
    let mut s = session();
    s.run("exercise.insert", &json!({"title": "Uno", "questions": ["q"]})).unwrap();
    let end = s.doc.body.len() - 1;
    s.sel = crate::Selection::caret(wordcraft_doc::Pos::new(StoryRef::Body, body_path(end), 0));
    s.run("exercise.insert", &json!({"title": "Due", "questions": ["r"]})).unwrap();
    // Object, newline and marker characters, and texts past every limit.
    let junk = format!("{}\u{1F}\n{}", "\u{FFFC}".repeat(50), "é".repeat(5000));
    let data = json!({"items": [{"symbol": "x", "description": junk, "unit": junk, "values": [junk]}]});
    s.run("exercise.setData", &json!({"exercise": 1, "data": data})).unwrap();
    s.run("exercise.setData", &json!({"exercise": 2, "data": {"items": [{"symbol": "y", "unit": "m", "values": ["2"]}]}})).unwrap();
    for b in &s.doc.body {
        if let Block::Para(p) = &**b {
            assert_eq!(p.runs.iter().map(|r| r.len).sum::<usize>(), p.text.len(), "runs cover the text exactly");
        }
    }
    // Removing the first exercise's data leaves the second one's and the user's text alone.
    s.run("exercise.addQuestion", &json!({"text": "más"})).ok();
    s.run("exercise.setData", &json!({"exercise": 1, "data": {}})).unwrap();
    let t = texts(&s);
    assert!(t.contains(&"Intro".to_string()) && t.contains(&"Due".to_string()) && t.contains(&"y = 2 m".to_string()), "{t:?}");
}

#[test]
fn hostile_params_never_panic() {
    let mut s = session();
    for v in [json!({"questions": "x"}), json!({"questions": [1, null, "a"]}), json!({"title": 5}), json!({"questions": vec!["q"; 500]})] {
        let _ = s.run("exercise.insert", &v);
    }
    let _ = s.run("exercise.addQuestion", &json!({"text": "€".repeat(10_000)}));
    let _ = s.run("equation.answer", &json!({"question": u64::MAX}));
    let _ = s.run("exercise.update", &json!({}));
    let _ = s.run("exercise.info", &json!({}));
}

/// The owner: the placeholders of the statement and of the questions "don't always work",
/// and the structure must hold. Deleting a selection that empties a part (also of extra
/// empty paragraphs) brings its placeholder back; Backspace at the start of an empty part
/// never joins it to the part before (the statement used to end up in the title); questions
/// removed leave no blank line behind in the solution.
#[test]
fn placeholders_come_back_and_parts_never_join() {
    fn part(s: &Session, tag: &str) -> (bool, String) {
        let ranges = s.doc.control_ranges(StoryRef::Body);
        let r = ranges.iter().find(|r| r.control.tag == tag).unwrap();
        (r.control.showing_placeholder, s.doc.control_text(r))
    }
    for (tag, shown) in [(TAG_TEXT, "Scrivi qui il testo dell'esercizio: dati, figure, tabelle."), (TAG_QUESTIONS, "Scrivi qui la domanda.")] {
        let mut s = session();
        s.run("exercise.insert", &json!({})).unwrap();
        let fresh = texts(&s);
        let ranges = s.doc.control_ranges(StoryRef::Body);
        let start = ranges.iter().find(|r| r.control.tag == tag).unwrap().content_start();
        s.sel = crate::Selection::caret(start);
        s.run("text.insert", &json!({"text": "Due"})).unwrap();
        s.run("text.newParagraph", &json!({})).unwrap();
        s.run("text.insert", &json!({"text": "Tre"})).unwrap();
        assert_eq!(part(&s, tag), (false, "Due\nTre".to_string()), "{tag}");
        s.run("select.text", &json!({"text": "Due"})).unwrap();
        s.run("text.delete", &json!({})).unwrap();
        s.run("select.text", &json!({"text": "Tre"})).unwrap();
        s.run("text.delete", &json!({})).unwrap();
        assert_eq!(part(&s, tag), (true, shown.to_string()), "{tag}: the placeholder is back");
        for _ in 0..3 {
            s.run("text.backspace", &json!({})).unwrap();
        }
        for _ in 0..2 {
            s.run("text.delete", &json!({})).unwrap();
        }
        assert_eq!(part(&s, tag), (true, shown.to_string()), "{tag}");
        assert_eq!(texts(&s), fresh, "{tag}: nothing joined, no blank line left");
        assert_eq!(scan(&s).exercises.len(), 1);
    }
    // Delete at the end of the title, Backspace at the start of the questions: refused edges.
    let mut s = session();
    s.run("exercise.insert", &json!({"title": "Uno", "text": "Dati", "questions": ["Trova x"]})).unwrap();
    let fresh = texts(&s);
    s.run("select.text", &json!({"text": "Uno"})).unwrap();
    s.run("caret.end", &json!({})).unwrap();
    s.run("text.delete", &json!({})).unwrap();
    s.run("select.text", &json!({"text": "Trova"})).unwrap();
    s.run("caret.home", &json!({})).unwrap();
    s.run("text.backspace", &json!({})).unwrap();
    assert_eq!(texts(&s), fresh);
}
