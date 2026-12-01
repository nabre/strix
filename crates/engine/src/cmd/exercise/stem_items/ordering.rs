//! Ordering questions (*ordinamento*, docs/question-modes.md): items to put in order.
//!
//! The teacher writes the items in the right order (`Answer::items`); the answer part shows them
//! in a deterministic per-exercise, question and variant order, one generated row each
//! (`strix:orderingRow`, locked like a matching's rows) with a box in front: empty in the
//! students' copy (`[   ]  A. item`), the item's right position in the corrected one
//! (`[ 3 ]  A. item`). The results summary gives the rows' letters in the right order
//! (`b) B, D, A, C`).
use crate::Session;
use crate::cmd::exercise::ExerciseData;
use std::sync::Arc;
use wordcraft_doc::control::{ContentControl, ControlLock};
use wordcraft_doc::para::OBJ;
use wordcraft_doc::props::CharProps;
use wordcraft_doc::{Block, InlineObject, Paragraph};

/// The tag of an ordering question's generated row.
pub(in crate::cmd::exercise) const TAG_ORDER_ROW: &str = "strix:orderingRow";

/// What a row shows while its question has no items yet.
const EMPTY_ROW: &str = "…";

/// The order the items are shown in for `data`'s active variant: `order[row]` is the item
/// (0-based, in the right order) on that row. Never the right order with two items or more,
/// so the students' copy gives nothing away; and each variant has an order of its own while
/// there are orders enough (three items have five besides the right one: variants A to E
/// differ, F repeats A).
///
/// The question's orders form one deterministic sequence, drawn from the exercise and the
/// question (the right order and repeats left out); variant `k` takes the `k`-th. The same on
/// every platform: the seed and the arithmetic are 64-bit whatever `usize` is, so the web build
/// (32-bit WebAssembly) regenerates the rows of a .docx exactly as the desktop printed them.
pub(in crate::cmd::exercise) fn order(data: &ExerciseData, ex: usize, question: usize, count: usize) -> Vec<usize> {
    let identity: Vec<usize> = (0..count).collect();
    if count < 2 {
        return identity;
    }
    // The orders besides the right one: count! − 1 (more than any number of variants from 5 on).
    let others = (2..=count).try_fold(1usize, |f, k| f.checked_mul(k)).map_or(usize::MAX, |f| f - 1);
    let want = (data.active % MAX_VARIANT_ORDERS) % others;
    let mut rng = seed(wide(ex), wide(question));
    let mut found: Vec<Vec<usize>> = Vec::with_capacity(want.saturating_add(1));
    // Bounded: a few draws per order is plenty (the last of 23 orders of four items takes ~90
    // draws in all); past the bound a rotation, still not the right order, stands in.
    for _ in 0..MAX_DRAWS {
        let mut perm = identity.clone();
        shuffle(&mut perm, &mut rng);
        if perm == identity || found.contains(&perm) {
            continue;
        }
        if found.len() == want {
            return perm;
        }
        found.push(perm);
    }
    let mut perm = identity;
    perm.rotate_left(1 + want % (count - 1));
    perm
}

/// Variants told apart by their order: more than the variants an exercise has (A to Z).
const MAX_VARIANT_ORDERS: usize = 64;

/// Draws of the sequence of orders before giving up on finding the one wanted.
const MAX_DRAWS: usize = 20_000;

/// `n` as 64 bits (saturating: never reached, an exercise or question index is small).
fn wide(n: usize) -> u64 {
    u64::try_from(n).unwrap_or(u64::MAX)
}

/// FNV-1a of the exercise and the question, 8 little-endian bytes each.
fn seed(ex: u64, question: u64) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in ex.to_le_bytes().into_iter().chain(question.to_le_bytes()) {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

/// The next number of a SplitMix64 sequence.
fn splitmix64(state: &mut u64) -> u64 {
    *state = state.wrapping_add(0x9e37_79b9_7f4a_7c15);
    let mut z = *state;
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^ (z >> 31)
}

/// Fisher–Yates with `rng`, the index drawn modulo in 64 bits before it becomes a `usize`.
fn shuffle(perm: &mut [usize], rng: &mut u64) {
    for i in (1..perm.len()).rev() {
        let j = usize::try_from(splitmix64(rng) % wide(i).saturating_add(1)).unwrap_or(0);
        perm.swap(i, j);
    }
}

/// The letter of row `k`: A, B, C…
fn letter(k: usize) -> char {
    u32::try_from(k).ok().and_then(|k| char::from_u32(u32::from(b'A').saturating_add(k))).unwrap_or('?')
}

/// The rows' texts: each item in the shown order behind its box, empty or holding its right
/// position. One row reading `…` while there are no items.
pub(in crate::cmd::exercise) fn row_texts(items: &[String], order: &[usize], teacher: bool) -> Vec<String> {
    if items.is_empty() {
        return vec![EMPTY_ROW.to_string()];
    }
    order
        .iter()
        .enumerate()
        .map(|(row, &item)| {
            let text = items.get(item).map_or("", String::as_str);
            let boxed = if teacher { format!("{:^3}", item.saturating_add(1)) } else { "   ".to_string() };
            format!("[{boxed}]  {}. {text}", letter(row))
        })
        .collect()
}

/// The results summary's answer: the rows' letters in the right order (`B, D, A, C`); `None`
/// with no items.
pub(in crate::cmd::exercise) fn summary(items: &[String], data: &ExerciseData, ex: usize, question: usize) -> Option<String> {
    if items.is_empty() {
        return None;
    }
    let order = order(data, ex, question, items.len());
    let letters: Vec<String> = (0..items.len()).map(|item| order.iter().position(|&i| i == item).map_or('?', letter).to_string()).collect();
    Some(letters.join(", "))
}

/// A generated row: locked content, inline.
fn row_control() -> ContentControl {
    let mut c = super::super::control(TAG_ORDER_ROW, "Ordering", ControlLock::SdtContentLocked);
    c.block = false;
    c
}

/// The answer paragraph of a new ordering question: `answer` opening, one row per item (filled
/// in by [`update`]), then `ends` control ends (the answer's, when nothing follows the rows).
pub(in crate::cmd::exercise) fn answer_para(style: &str, answer: ContentControl, items: usize, ends: usize) -> Paragraph {
    let mut p = super::super::para(style, "", vec![answer], ends, None);
    let at = OBJ.len_utf8();
    insert_rows(&mut p, at, &vec![EMPTY_ROW.to_string(); items.max(1)]);
    p
}

/// Inserts one row per text at `at`; every row but the last ends with a line break inside it,
/// so nothing between the rows can be edited.
fn insert_rows(p: &mut Paragraph, mut at: usize, texts: &[String]) {
    let props = CharProps::default();
    let n = texts.len();
    for (k, text) in texts.iter().enumerate() {
        if p.insert_object(at, InlineObject::ControlStart { control: Box::new(row_control()) }, &props).is_err() {
            return;
        }
        at = at.saturating_add(OBJ.len_utf8());
        let content = if k + 1 < n { format!("{text}\n") } else { text.clone() };
        at = at.saturating_add(p.insert_text(at, &content, &props).unwrap_or(0));
        if p.insert_object(at, InlineObject::ControlEnd, &props).is_err() {
            return;
        }
        at = at.saturating_add(OBJ.len_utf8());
    }
}

/// The start and end markers of every row of `p`, in order.
fn rows(p: &Paragraph) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut open: Option<(usize, usize)> = None;
    for (at, o) in p.objects_with_offsets() {
        match (o, &mut open) {
            (InlineObject::ControlStart { control }, None) if control.tag == TAG_ORDER_ROW => open = Some((at, 0)),
            (InlineObject::ControlStart { .. }, Some((_, depth))) => *depth = depth.saturating_add(1),
            (InlineObject::ControlEnd, Some((start, 0))) => {
                out.push((*start, at));
                open = None;
            }
            (InlineObject::ControlEnd, Some((_, depth))) => *depth = depth.saturating_sub(1),
            _ => {}
        }
    }
    out
}

/// Whether any block of `a..=b` holds an ordering row.
pub(in crate::cmd::exercise) fn has_rows(s: &Session, (a, b): (usize, usize)) -> bool {
    (a..=b).any(|i| s.doc.body.get(i).and_then(|bl| bl.as_para()).is_some_and(|p| !rows(p).is_empty()))
}

/// Brings the rows of the answer `a..=b` in line with `items` in the shown order for `data`'s
/// active variant: one row per item, the boxes empty or (`teacher`) holding the right
/// positions. Rows are added or removed in their paragraph, so no block moves. Whether
/// anything changed.
pub(in crate::cmd::exercise) fn update(
    s: &mut Session,
    (a, b): (usize, usize),
    items: &[String],
    data: &ExerciseData,
    (ex, question): (usize, usize),
    teacher: bool,
) -> bool {
    let order = order(data, ex, question, items.len());
    let texts = row_texts(items, &order, teacher);
    let n = texts.len();
    // The paragraph holding the rows, else the answer's first.
    let at = (a..=b).find(|&i| s.doc.body.get(i).and_then(|bl| bl.as_para()).is_some_and(|p| !rows(p).is_empty())).unwrap_or(a);
    let Some(block) = s.doc.body.get_mut(at) else { return false };
    let Block::Para(p) = &**block else { return false };
    let found = rows(p);
    let same = found.len() == n
        && found.iter().zip(&texts).enumerate().all(|(k, ((from, to), text))| {
            let want = if k + 1 < n { format!("{text}\n") } else { text.clone() };
            p.text.get(from.saturating_add(OBJ.len_utf8())..*to) == Some(want.as_str())
        });
    if same {
        return false;
    }
    let Block::Para(p) = Arc::make_mut(block) else { return false };
    let start = match (found.first(), found.last()) {
        (Some(&(from, _)), Some(&(_, to))) => {
            if p.delete(from, to.saturating_add(OBJ.len_utf8())).is_err() {
                return false;
            }
            from
        }
        // No rows (a file that lost them): after the answer's start, where a new one has them.
        _ => match p
            .objects_with_offsets()
            .find(|(_, o)| matches!(o, InlineObject::ControlStart { control } if control.tag == super::super::items::TAG_ANSWER))
        {
            Some((off, _)) => off.saturating_add(OBJ.len_utf8()),
            None => 0,
        },
    };
    insert_rows(p, start, &texts);
    p.touch();
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};
    use wordcraft_doc::{Document, StoryRef};

    fn run(s: &mut Session, id: &str, v: Value) -> Value {
        s.run(id, &v).unwrap_or_else(|e| panic!("{id}: {e}"))
    }

    const ITEMS: [&str; 4] = ["Prima", "Seconda", "Terza", "Quarta"];

    fn quiz() -> Session {
        let mut s = Session::new(Document::new());
        Arc::make_mut(&mut s.doc.styles).default_chr.lang = Some("it-IT".into());
        run(
            &mut s,
            "exercise.insert",
            json!({"kind": "open", "questions": [
                {"text": "Spiega", "points": 1},
                {"text": "Metti in ordine", "type": "ordering", "points": 2, "items": ITEMS},
            ]}),
        );
        s
    }

    /// The rows' texts, in the document's order.
    fn shown_rows(s: &Session) -> Vec<String> {
        s.doc
            .control_ranges(StoryRef::Body)
            .iter()
            .filter(|r| r.control.tag == TAG_ORDER_ROW)
            .map(|r| s.doc.control_text(r).trim_end_matches('\n').to_string())
            .collect()
    }

    /// The item each row shows, by its text.
    fn shown_order(s: &Session) -> Vec<usize> {
        shown_rows(s).iter().filter_map(|r| ITEMS.iter().position(|i| r.ends_with(&format!(". {i}")))).collect()
    }

    fn data(names: &[&str], active: usize) -> ExerciseData {
        ExerciseData { variants: names.iter().map(|n| n.to_string()).collect(), active, ..ExerciseData::default() }
    }

    /// Criterion 1: hidden, the items are shuffled behind empty boxes; shown, the boxes hold
    /// the right positions.
    #[test]
    fn the_students_copy_shuffles_and_the_corrected_copy_numbers() {
        let mut s = quiz();
        run(&mut s, "exercise.show", json!({"solution": false}));
        let rows = shown_rows(&s);
        assert_eq!(rows.len(), 4, "{rows:?}");
        assert!(rows.iter().all(|r| r.starts_with("[   ]  ")), "{rows:?}");
        let order = shown_order(&s);
        assert_eq!(order.len(), 4, "{rows:?}");
        assert_ne!(order, [0, 1, 2, 3], "{rows:?}");
        let letters: Vec<String> = rows.iter().map(|r| r.chars().nth(7).unwrap_or('?').to_string()).collect();
        assert_eq!(letters, ["A", "B", "C", "D"]);
        run(&mut s, "exercise.show", json!({"solution": true}));
        let rows = shown_rows(&s);
        assert_eq!(shown_order(&s), order, "the same order in both copies");
        for (row, item) in rows.iter().zip(&order) {
            assert!(row.starts_with(&format!("[{:^3}]  ", item + 1)), "{rows:?}");
        }
        // The rows are locked and the question reports its items in the right order.
        let ranges = s.doc.control_ranges(StoryRef::Body);
        assert!(ranges.iter().filter(|r| r.control.tag == TAG_ORDER_ROW).all(|r| r.control.lock == ControlLock::SdtContentLocked));
        let st = run(&mut s, "exercise.questions", json!({"exercise": 1}));
        assert_eq!(st["questions"][1]["type"], "ordering");
        assert_eq!(st["questions"][1]["items"], json!(ITEMS));
        assert_eq!(st["questions"][1]["points"], 2.0);
    }

    /// Criterion 2: the order is deterministic per exercise, question and variant, and never the
    /// right one with two items or more.
    #[test]
    fn the_order_is_deterministic_and_never_the_right_one() {
        let a = data(&["A", "B"], 0);
        let b = data(&["A", "B"], 1);
        assert_eq!(order(&a, 0, 1, 4), order(&a, 0, 1, 4), "repeating keeps it");
        assert_ne!(order(&a, 0, 1, 4), order(&b, 0, 1, 4), "another variant changes it");
        for n in 2..=8 {
            for v in 0..6 {
                for q in 0..5 {
                    let d = data(&["A", "B", "C", "D", "E", "F"], v);
                    let o = order(&d, 0, q, n);
                    assert!(!o.iter().copied().eq(0..n), "{n} items, variant {v}, question {q}: {o:?}");
                    let mut sorted = o.clone();
                    sorted.sort_unstable();
                    assert!(sorted.into_iter().eq(0..n), "a permutation: {o:?}");
                }
            }
        }
        assert_eq!(order(&a, 0, 0, 1), [0]);
        assert!(order(&a, 0, 0, 0).is_empty());
        // Pinned: computed in 64 bits, so 32-bit WebAssembly gives the same rows.
        assert_eq!(order(&a, 0, 0, 4), [0, 2, 3, 1], "first exercise, first question, variant A");
        assert_eq!(order(&b, 0, 0, 4), [3, 0, 2, 1], "variant B");
        // In the document: changing variant reorders the rows; back, the order is the same.
        let mut s = quiz();
        run(
            &mut s,
            "exercise.setData",
            json!({"data": {"items": [{"symbol": "L", "unit": "m", "values": ["1", "2"]}], "variants": ["A", "B"], "active": 0}}),
        );
        let first = shown_order(&s);
        run(&mut s, "exercise.variant", json!({"exercise": 1, "active": 1}));
        let second = shown_order(&s);
        assert_eq!(second.len(), 4);
        assert_ne!(first, second, "variant B shows another order");
        run(&mut s, "exercise.variant", json!({"exercise": 1, "active": 0}));
        assert_eq!(shown_order(&s), first, "variant A's order again");
    }

    /// Each variant has an order of its own while there are orders enough: three items have
    /// five besides the right one, so variants A to E all differ (B and C were the same).
    #[test]
    fn variants_have_distinct_orders_while_there_are_enough() {
        let names = ["A", "B", "C", "D", "E", "F"];
        for (ex, q) in [(0, 0), (0, 1), (2, 5)] {
            let three: Vec<Vec<usize>> = (0..5).map(|v| order(&data(&names, v), ex, q, 3)).collect();
            for (i, o) in three.iter().enumerate() {
                assert!(!o.iter().copied().eq(0..3), "variant {i}: {o:?}");
                assert!(!three[..i].contains(o), "exercise {ex}, question {q}: variant {i} repeats: {three:?}");
            }
            // The sixth variant has to repeat one: the first.
            assert_eq!(order(&data(&names, 5), ex, q, 3), three[0]);
            // Four items: 23 orders, enough for 23 variants.
            let four: Vec<Vec<usize>> = (0..23).map(|v| order(&data(&[], v), ex, q, 4)).collect();
            for (i, o) in four.iter().enumerate() {
                assert!(!o.iter().copied().eq(0..4) && !four[..i].contains(o), "variant {i}: {four:?}");
            }
            // Many items, all 26 variants.
            let many: Vec<Vec<usize>> = (0..26).map(|v| order(&data(&[], v), ex, q, 12)).collect();
            for (i, o) in many.iter().enumerate() {
                assert!(!o.iter().copied().eq(0..12) && !many[..i].contains(o), "variant {i}");
            }
        }
        // Two items: one order besides the right one, for every variant.
        assert!((0..6).all(|v| order(&data(&names, v), 0, 0, 2) == [1, 0]));
        // A hostile active variant stays bounded and still not the right order.
        let o = order(&data(&names, usize::MAX), 0, 0, 26);
        assert!(!o.iter().copied().eq(0..26));
    }

    /// Criterion 3: the results summary gives the rows' letters in the right order.
    #[test]
    fn the_summary_lists_the_letters_in_the_right_order() {
        let mut s = quiz();
        let rows = shown_rows(&s);
        let expected: Vec<String> = (0..4)
            .map(|item| rows.iter().find(|r| r.ends_with(&format!(". {}", ITEMS[item]))).and_then(|r| r.chars().nth(7)).unwrap_or('?').to_string())
            .collect();
        let line = format!("b) {}", expected.join(", "));
        let body = s.doc.plain_text(StoryRef::Body);
        assert!(body.contains(&line), "{line:?} in {body}");
        assert_eq!(summary(&[], &data(&[], 0), 0, 0), None);
        // The same line, with the corrected copy hidden or not.
        run(&mut s, "exercise.show", json!({"solution": false}));
        assert!(s.doc.plain_text(StoryRef::Body).contains(&line));
    }

    /// Criterion 4: saved in .docx and opened again, the question keeps its mode and items.
    #[test]
    fn the_mode_and_items_survive_a_docx_round_trip() {
        let s = quiz();
        let before = shown_rows(&s);
        let bytes = crate::io::save_bytes("ordering.docx", &s.doc).unwrap();
        let mut back = Session::new(crate::io::open_bytes("ordering.docx", &bytes).unwrap());
        let st = run(&mut back, "exercise.questions", json!({"exercise": 1}));
        assert_eq!(st["questions"][1]["type"], "ordering", "{st}");
        assert_eq!(st["questions"][1]["items"], json!(ITEMS), "{st}");
        run(&mut back, "exercise.show", json!({"solution": true}));
        assert_eq!(shown_rows(&back), before);
    }

    /// Criterion 5: from multiple choice to ordering and back keeps the text, points and items.
    #[test]
    fn converting_from_choice_and_back_keeps_text_points_and_items() {
        let mut s = Session::new(Document::new());
        run(&mut s, "exercise.insert", json!({"kind": "choice", "questions": [{"text": "Le fasi", "points": 3, "choices": ITEMS, "correct": "B"}]}));
        let st = run(&mut s, "exercise.questionMode", json!({"exercise": 1, "question": 1, "type": "ordering"}));
        let q = &st["questions"][0];
        assert_eq!(q["type"], "ordering", "{st}");
        assert_eq!(q["items"], json!(ITEMS), "{st}");
        assert_eq!(q["points"], 3.0);
        assert_eq!(shown_rows(&s).len(), 4);
        assert!(s.doc.plain_text(StoryRef::Body).contains("Le fasi"));
        let st = run(&mut s, "exercise.questionMode", json!({"exercise": 1, "question": 1, "type": "choice"}));
        let q = &st["questions"][0];
        assert_eq!(q["type"], "choice", "{st}");
        assert_eq!(q["choices"], json!(ITEMS), "{st}");
        assert_eq!(q["points"], 3.0);
        assert!(shown_rows(&s).is_empty(), "no rows left behind");
        assert!(s.doc.plain_text(StoryRef::Body).contains("Le fasi"));
        // To an open answer and back: the items are kept with the question's settings.
        run(&mut s, "exercise.questionMode", json!({"exercise": 1, "question": 1, "type": "ordering"}));
        let st = run(&mut s, "exercise.questionMode", json!({"exercise": 1, "question": 1, "type": "open"}));
        assert!(shown_rows(&s).is_empty());
        assert_eq!(st["questions"][0]["points"], 3.0);
        let st = run(&mut s, "exercise.questionMode", json!({"exercise": 1, "question": 1, "type": "ordering"}));
        assert_eq!(st["questions"][0]["items"], json!(ITEMS), "{st}");
        assert_eq!(super::super::super::scan(&s).exercises.len(), 1);
    }

    /// From a multiple choice whose options are shuffled, converted while variant B shows them
    /// in its order: the items are the options in the order the teacher wrote them, and back to
    /// multiple choice variant A shows that order again.
    #[test]
    fn converting_shuffled_options_in_another_variant_keeps_the_written_order() {
        let mut s = Session::new(Document::new());
        run(&mut s, "exercise.insert", json!({"kind": "choice", "questions": [{"text": "Le fasi", "points": 3, "choices": ITEMS, "correct": "A"}]}));
        run(
            &mut s,
            "exercise.setData",
            json!({"data": {"items": [{"symbol": "L", "unit": "m", "values": ["1", "2"]}], "variants": ["A", "B"], "active": 0}}),
        );
        run(&mut s, "exercise.questions", json!({"exercise": 1, "question": 1, "shuffleChoices": true}));
        run(&mut s, "exercise.variant", json!({"exercise": 1, "active": 1}));
        let shown = run(&mut s, "exercise.questions", json!({"exercise": 1}));
        assert_ne!(shown["questions"][0]["choices"], json!(ITEMS), "variant B shuffles: {shown}");
        let st = run(&mut s, "exercise.questionMode", json!({"exercise": 1, "question": 1, "type": "ordering"}));
        assert_eq!(st["questions"][0]["items"], json!(ITEMS), "{st}");
        run(&mut s, "exercise.questionMode", json!({"exercise": 1, "question": 1, "type": "choice"}));
        run(&mut s, "exercise.variant", json!({"exercise": 1, "active": 0}));
        let st = run(&mut s, "exercise.questions", json!({"exercise": 1}));
        assert_eq!(st["questions"][0]["choices"], json!(ITEMS), "{st}");
    }

    /// The working of a calculation converted to ordering and back: kept, hidden and taking no
    /// room while the question is an ordering, then the same equation and result again.
    #[test]
    fn converting_to_ordering_and_back_keeps_the_working() {
        let mut s = Session::new(Document::new());
        Arc::make_mut(&mut s.doc.styles).default_chr.lang = Some("it-IT".into());
        run(&mut s, "exercise.insert", json!({"kind": "calc", "questions": [{"text": "Calcola", "points": 2}]}));
        let st = run(&mut s, "exercise.questions", json!({"exercise": 1}));
        run(&mut s, "caret.set", json!({"pos": st["questions"][0]["workingPos"].clone()}));
        run(&mut s, "calc.insert", json!({"text": "x = 2 + 3 ="}));
        run(&mut s, "calc.recalculate", json!({}));
        let before = run(&mut s, "exercise.questions", json!({"exercise": 1}));
        assert_eq!(before["questions"][0]["line"], "x = 5", "{before}");
        // The working's equations: in the answer's paragraphs (not the results summary's).
        let answer_style = Some(super::super::super::items::STYLE_ANSWER);
        let equations = |s: &Session| {
            s.doc
                .body
                .iter()
                .filter_map(|b| b.as_para())
                .filter(|p| p.props.style.as_deref() == answer_style)
                .flat_map(|p| p.objects.iter())
                .filter(|o| matches!(o, InlineObject::Equation { .. }))
                .count()
        };
        assert_eq!(equations(&s), 1);

        let st = run(&mut s, "exercise.questionMode", json!({"exercise": 1, "question": 1, "type": "ordering"}));
        assert_eq!(st["questions"][0]["type"], "ordering", "{st}");
        run(&mut s, "exercise.questions", json!({"exercise": 1, "question": 1, "items": ["a", "b", "c"]}));
        assert_eq!(shown_rows(&s).len(), 3);
        assert_eq!(equations(&s), 1, "the working is kept");
        // Hidden in both copies, and taking no room on the page.
        for solution in [true, false] {
            run(&mut s, "exercise.show", json!({"solution": solution}));
            let layout = s.layout();
            for (i, b) in s.doc.body.iter().enumerate() {
                let Some(p) = b.as_para() else { continue };
                if p.props.style.as_deref() != answer_style || !p.objects.iter().any(|o| matches!(o, InlineObject::Equation { .. })) {
                    continue;
                }
                assert!(p.runs.iter().all(|r| r.props.hidden == Some(true)), "hidden: {:?}", p.runs);
                assert!(p.props.graph.is_none(), "no squares left");
                let path = wordcraft_doc::Path(vec![u32::try_from(i).unwrap_or(0)]);
                let height: f32 = layout
                    .index
                    .get(&(StoryRef::Body, path))
                    .into_iter()
                    .flatten()
                    .filter_map(|&(pg, k)| match layout.pages.get(pg).and_then(|page| page.items.get(k)) {
                        Some(wordcraft_layout::Placed::Lines { para, .. }) => Some(para.height),
                        _ => None,
                    })
                    .sum();
                assert!(height < 0.5, "the kept working takes {height} pt");
            }
        }
        run(&mut s, "exercise.show", json!({"solution": true}));
        let st = run(&mut s, "exercise.questionMode", json!({"exercise": 1, "question": 1, "type": "calc"}));
        assert_eq!(st["questions"][0]["type"], "calc", "{st}");
        assert!(shown_rows(&s).is_empty(), "no rows left behind");
        run(&mut s, "calc.recalculate", json!({}));
        let after = run(&mut s, "exercise.questions", json!({"exercise": 1}));
        assert_eq!(after["questions"][0]["line"], "x = 5", "{after}");
        assert_eq!(after["questions"][0]["result"], before["questions"][0]["result"], "{after}");
        assert_ne!(after["questions"][0]["result"], Value::Null);
        assert_eq!(after["questions"][0]["points"], 2.0);
        assert_eq!(equations(&s), 1);
        assert!(
            s.doc
                .body
                .iter()
                .filter_map(|b| b.as_para())
                .filter(|p| p.props.style.as_deref() == answer_style)
                .flat_map(|p| p.runs.iter())
                .all(|r| r.props.hidden != Some(true)),
            "nothing left hidden"
        );
        assert_eq!(super::super::super::scan(&s).exercises.len(), 1);

        // An open answer's text likewise, through ordering to an open answer again.
        let mut s = Session::new(Document::new());
        run(&mut s, "exercise.insert", json!({"kind": "open", "questions": [{"text": "Spiega", "points": 1}]}));
        let st = run(&mut s, "exercise.questions", json!({"exercise": 1}));
        let _ = st;
        let answer = s
            .doc
            .body
            .iter()
            .position(|b| b.as_para().is_some_and(|p| p.props.style.as_deref() == Some(super::super::super::items::STYLE_ANSWER)))
            .unwrap();
        run(&mut s, "caret.set", json!({"pos": {"story": "body", "path": [answer], "off": OBJ.len_utf8()}}));
        run(&mut s, "text.insert", json!({"text": "La risposta del docente"}));
        run(&mut s, "exercise.questionMode", json!({"exercise": 1, "question": 1, "type": "ordering"}));
        run(&mut s, "exercise.questionMode", json!({"exercise": 1, "question": 1, "type": "open"}));
        assert!(s.doc.plain_text(StoryRef::Body).contains("La risposta del docente"), "{}", s.doc.plain_text(StoryRef::Body));
    }

    /// An answer holding a table can't be kept hidden under the rows (a hidden table still
    /// takes its room): converting it to ordering is refused before anything changes, instead of
    /// dropping the table.
    #[test]
    fn an_answer_with_a_table_is_not_converted_to_ordering() {
        assert_table_blocks_ordering("open", super::super::super::items::STYLE_ANSWER);
    }

    #[test]
    fn a_choice_answer_with_a_table_is_not_converted_to_ordering() {
        assert_table_blocks_ordering("choice", super::super::super::items::STYLE_CHOICE);
    }

    fn assert_table_blocks_ordering(kind: &str, style: &str) {
        let mut s = Session::new(Document::new());
        run(&mut s, "exercise.insert", json!({"kind": kind, "questions": [{"text": "Spiega", "points": 1, "choices": ["Uno", "Due", "Tre"]}]}));
        let (answer, para) = s
            .doc
            .body
            .iter()
            .enumerate()
            .filter_map(|(i, b)| b.as_para().map(|p| (i, p)))
            .find(|(_, p)| p.props.style.as_deref() == Some(style))
            .unwrap();
        let off = if kind == "choice" { para.len() } else { OBJ.len_utf8() };
        run(&mut s, "caret.set", json!({"pos": {"story": "body", "path": [answer], "off": off}}));
        run(&mut s, "insert.table", json!({"rows": 2, "cols": 2}));
        run(&mut s, "text.insert", json!({"text": "Dati del docente"}));
        let tables = |s: &Session| s.doc.body.iter().filter(|b| matches!(&***b, Block::Table(_))).count();
        assert_eq!(tables(&s), 1);
        assert!(s.doc.plain_text(StoryRef::Body).contains("Dati del docente"));
        let before = s.doc.body.clone();
        let st = run(&mut s, "exercise.questions", json!({"exercise": 1}));
        assert_eq!(st["questions"][0]["type"], kind, "{st}");
        for (command, params) in [
            ("exercise.questionMode", json!({"exercise": 1, "question": 1, "type": "ordering"})),
            ("exercise.questions", json!({"exercise": 1, "question": 1, "type": "ordering", "items": ["a", "b"], "points": 5})),
        ] {
            let err = s.run(command, &params).expect_err(command);
            assert!(err.to_string().contains("table"), "{command}: {err}");
            assert_eq!(s.doc.body, before, "{command}: nothing changed");
        }
        let st = run(&mut s, "exercise.questions", json!({"exercise": 1}));
        assert_eq!(st["questions"][0]["type"], kind, "{st}");
        assert_eq!(st["questions"][0]["points"], 1.0, "{st}");
        // Saved and opened again, the table is still there.
        let bytes = crate::io::save_bytes("table.docx", &s.doc).unwrap();
        let back = crate::io::open_bytes("table.docx", &bytes).unwrap();
        assert_eq!(back.body.iter().filter(|b| matches!(&***b, Block::Table(_))).count(), 1);
        assert!(back.plain_text(StoryRef::Body).contains("Dati del docente"));
    }

    /// `exercise.questions` takes a `type`: the question converted as Question Mode does, then
    /// the items given applied; the mode a question reports changes nothing.
    #[test]
    fn exercise_questions_converts_to_the_type_asked_for() {
        let mut s = Session::new(Document::new());
        run(
            &mut s,
            "exercise.insert",
            json!({"kind": "choice", "questions": [{"text": "Le fasi", "points": 3, "choices": ITEMS, "correct": "B"}, {"text": "Vero?", "type": "trueFalse"}]}),
        );
        let st = run(&mut s, "exercise.questions", json!({"exercise": 1, "question": 1, "type": "ordering", "items": ["X", "Y", "Z"]}));
        let q = &st["questions"][0];
        assert_eq!(q["type"], "ordering", "{st}");
        assert_eq!(q["items"], json!(["X", "Y", "Z"]), "{st}");
        assert_eq!(q["points"], 3.0);
        assert_eq!(shown_rows(&s).len(), 3);
        assert!(shown_rows(&s).iter().all(|r| ["X", "Y", "Z"].iter().any(|i| r.ends_with(&format!(". {i}")))), "{:?}", shown_rows(&s));
        // Without items, the options become them, as with Question Mode.
        let mut t = Session::new(Document::new());
        run(&mut t, "exercise.insert", json!({"kind": "choice", "questions": [{"text": "Le fasi", "choices": ITEMS}]}));
        let st = run(&mut t, "exercise.questions", json!({"exercise": 1, "question": 1, "type": "ordering"}));
        assert_eq!(st["questions"][0]["items"], json!(ITEMS), "{st}");
        // Back to multiple choice the same way.
        let st = run(&mut s, "exercise.questions", json!({"exercise": 1, "question": 1, "type": "choice"}));
        assert_eq!(st["questions"][0]["type"], "choice", "{st}");
        assert_eq!(st["questions"][0]["choices"], json!(["X", "Y", "Z"]), "{st}");
        assert!(shown_rows(&s).is_empty());
        // The reported type sent back changes nothing: a true/false question stays one.
        let before = run(&mut s, "exercise.questions", json!({"exercise": 1}));
        let st = run(&mut s, "exercise.questions", json!({"exercise": 1, "question": 2, "type": "choice"}));
        assert_eq!(st["questions"][1], before["questions"][1], "{st}");
        assert_eq!(st["questions"][1]["trueFalse"], true);
        // An unknown type is refused, and changes nothing.
        assert!(s.run("exercise.questions", &json!({"exercise": 1, "question": 1, "type": "nonsense", "points": 9})).is_err());
        assert!(s.run("exercise.questions", &json!({"exercise": 1, "question": 1, "type": 7})).is_err());
        assert_eq!(run(&mut s, "exercise.questions", json!({"exercise": 1}))["questions"][0]["points"], 3.0);
    }

    /// With no `question`, the one at the caret is converted and gets the settings: it is found
    /// before the conversion, which moves the caret's paragraphs (the second question got them).
    #[test]
    fn exercise_questions_with_the_question_at_the_caret_sets_that_one() {
        let mut s = Session::new(Document::new());
        run(
            &mut s,
            "exercise.insert",
            json!({"kind": "choice", "questions": [
                {"text": "Prima", "points": 3, "choices": ["Uno", "Due", "Tre", "Quattro"]},
                {"text": "Seconda", "points": 2, "choices": ["Cinque", "Sei"]},
            ]}),
        );
        let last = s.doc.body.iter().position(|b| b.as_para().is_some_and(|p| super::super::super::plain(p).ends_with("Quattro"))).unwrap();
        // At the end of its text, before the control ends closing the paragraph.
        let end = s.doc.body[last].as_para().map_or(0, |p| p.text.trim_end_matches(OBJ).len());
        run(&mut s, "caret.set", json!({"pos": {"story": "body", "path": [last], "off": end}}));
        let st = run(&mut s, "exercise.questions", json!({"exercise": 1, "type": "ordering", "items": ["X", "Y", "Z"], "points": 9}));
        let (first, second) = (&st["questions"][0], &st["questions"][1]);
        assert_eq!(first["type"], "ordering", "{st}");
        assert_eq!(first["items"], json!(["X", "Y", "Z"]), "{st}");
        assert_eq!(first["points"], 9.0, "{st}");
        assert_eq!(second["type"], "choice", "{st}");
        assert_eq!(second["points"], 2.0, "{st}");
        assert_eq!(second["choices"], json!(["Cinque", "Sei"]), "{st}");
    }

    /// Items set through `exercise.questions` or Add Question: rows added and removed in place,
    /// clipped as options are, at most 26.
    #[test]
    fn items_can_be_set_and_added() {
        let mut s = quiz();
        let st = run(&mut s, "exercise.questions", json!({"exercise": 1, "question": 2, "items": ["Uno", " Due\n", "", "Tre"]}));
        assert_eq!(st["questions"][1]["items"], json!(["Uno", "Due", "Tre"]), "{st}");
        assert_eq!(shown_rows(&s).len(), 3);
        let many: Vec<String> = (0..40).map(|k| format!("voce {k}")).collect();
        let st = run(&mut s, "exercise.questions", json!({"exercise": 1, "question": 2, "items": many}));
        assert_eq!(st["questions"][1]["items"].as_array().map(Vec::len), Some(26));
        assert_eq!(shown_rows(&s).len(), 26);
        run(&mut s, "exercise.addQuestion", json!({"text": "Ancora", "type": "ordering"}));
        let st = run(&mut s, "exercise.questions", json!({"exercise": 1}));
        assert_eq!(st["questions"][2]["items"], json!([]), "{st}");
        assert_eq!(st["questions"][2]["type"], "ordering", "{st}");
        assert_eq!(shown_rows(&s).len(), 27, "an empty ordering question has one row");
        let st = run(&mut s, "exercise.questions", json!({"exercise": 1, "question": 3, "items": ["x", "y"]}));
        assert_eq!(st["questions"][2]["items"], json!(["x", "y"]));
        // A kind of exercise of its own.
        let mut s = Session::new(Document::new());
        run(&mut s, "exercise.insert", json!({"kind": "ordering", "questions": [{"text": "Ordina", "items": ["a", "b"]}]}));
        let st = run(&mut s, "exercise.questions", json!({"exercise": 1}));
        assert_eq!(st["questions"][0]["type"], "ordering", "{st}");
        assert_eq!(shown_rows(&s).len(), 2);
    }

    /// Criterion 6: the pre-print check and the assessment pack take the new mode.
    #[test]
    fn check_and_pack_take_the_new_mode() {
        let mut s = quiz();
        let report = run(&mut s, "exercise.check", json!({}));
        let issues = report["issues"].as_array().cloned().unwrap_or_default();
        assert!(
            !issues.iter().any(|i| i["code"] == "missing_question_solution" && i["message"].as_str().is_some_and(|m| m.contains("question 2"))),
            "{report}"
        );
        run(&mut s, "exercise.questions", json!({"exercise": 1, "question": 2, "items": []}));
        let report = run(&mut s, "exercise.check", json!({}));
        let issues = report["issues"].as_array().cloned().unwrap_or_default();
        assert!(
            issues.iter().any(|i| i["code"] == "missing_question_solution" && i["message"].as_str().is_some_and(|m| m.contains("question 2"))),
            "{report}"
        );
        let mut s = quiz();
        let pack = run(&mut s, "file.exportPack", json!({"returnBytes": true, "includeDsa": false, "includeTeacher": true}));
        assert_eq!(pack["exported"], true, "{pack}");
        assert_eq!(pack["files"].as_array().map(Vec::len), Some(2), "{pack}");
    }
}
