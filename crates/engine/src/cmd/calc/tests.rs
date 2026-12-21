//! Tests of the calculation commands.

use super::*;
use crate::{CmdError, Session};
use serde_json::Value;
use std::sync::Arc;
use wordcraft_doc::Document;
use wordcraft_doc::props::TextColor;
use wordcraft_doc::{Block, Paragraph, Table};

fn session() -> Session {
    let mut s = Session::new(Document::new());
    s.run("document.setText", &json!({"text": ""})).unwrap();
    s
}

/// The text of every equation in the body, in order, without spaces (the linear format
/// of a built-up equation drops them).
fn texts(s: &Session) -> Vec<String> {
    regions(&s.doc.body).into_iter().filter_map(|(_, t)| t.map(|t| t.replace(char::is_whitespace, ""))).collect()
}

fn add(s: &mut Session, text: &str) -> Value {
    let r = s.run("calc.insert", &json!({"text": text})).unwrap();
    s.run("text.insert", &json!({"text": " "})).unwrap();
    r
}

/// A region nested deeper than the calculations read never takes another region's result:
/// the writers walk exactly as deep as the reader.
#[test]
fn a_region_too_deep_to_read_never_takes_another_regions_result() {
    let eq = |text: &str| {
        let mut s = session();
        add(&mut s, text);
        let has_eq = |b: &&Arc<Block>| matches!(&***b, Block::Para(p) if p.objects.iter().any(|o| matches!(o, InlineObject::Equation { .. })));
        s.doc.body.iter().find(has_eq).cloned().unwrap()
    };
    let mut t = wordcraft_doc::Table::new(1, 1, 100.0);
    t.rows[0].cells[0].blocks = vec![eq("d := 7 m")];
    for _ in 0..19 {
        let mut outer = wordcraft_doc::Table::new(1, 1, 100.0);
        outer.rows[0].cells[0].blocks = vec![Arc::new(Block::Table(t))];
        t = outer;
    }
    t.rows[0].cells[0].blocks.insert(0, eq("a = 1+1 ="));
    let mut s = session();
    s.doc.body = vec![Arc::new(Block::Table(t)), eq("y = a*3 m =")];
    s.run("calc.recalculate", &json!({})).unwrap();
    fn deepest(b: &Block) -> Option<String> {
        match b {
            // The nested table's region, else this cell's own.
            Block::Table(t) => {
                let blocks = &t.rows.first()?.cells.first()?.blocks;
                blocks.iter().find(|b| matches!(&***b, Block::Table(_))).or_else(|| blocks.first()).and_then(|b| deepest(b))
            }
            Block::Para(p) => p.objects.iter().find_map(|o| match o {
                InlineObject::Equation { linear, math, .. } => Some(equation_text(linear, math)),
                _ => None,
            }),
        }
    }
    let deep = deepest(&s.doc.body[0]).unwrap_or_default();
    assert!(deep.trim_start().starts_with('d'), "the deep region keeps its own text: {deep}");
    let all = texts(&s);
    assert!(all.last().is_some_and(|t| t.contains('6')), "{all:?}");
}

#[test]
fn a_beam_worksheet_remembers_its_parameters() {
    let mut s = session();
    for t in ["L := 4.5 m", "q := 12 kN/m", "M := q*L^2/8", "M = kN*m"] {
        add(&mut s, t);
    }
    let all = texts(&s);
    assert_eq!(all.len(), 4, "{all:?}");
    assert_eq!(all[3], "M=30.375kN·m");
    let vars = s.run("calc.variables", &json!({})).unwrap();
    let names: Vec<&str> = vars["variables"].as_array().unwrap().iter().map(|v| v["name"].as_str().unwrap()).collect();
    assert_eq!(names, ["L", "q", "M"]);
    assert_eq!(vars["variables"][1]["unit"], "kN/m");
    assert_eq!(vars["variables"][2]["region"], 2);
}

#[test]
fn changing_a_parameter_updates_later_results() {
    let mut s = session();
    add(&mut s, "a := 2 m");
    add(&mut s, "a*3 =");
    assert_eq!(texts(&s)[1], "a*3=(2m)·3=6m");
    // Edit the definition through the equation command, then recalculate (F9 does it too).
    s.sel = crate::Selection::caret(wordcraft_doc::Pos { off: 0, ..s.sel.focus.clone() });
    s.run("equation.set", &json!({"linear": "a := 5 m"})).unwrap();
    s.run("equation.exit", &json!({})).ok();
    let r = s.run("references.updateFields", &json!({})).unwrap();
    assert!(r.is_object());
    assert_eq!(texts(&s), ["a:=5m", "a*3=(5m)·3=15m"]);
    let r = s.run("calc.recalculate", &json!({})).unwrap();
    assert_eq!(r["changed"], 0, "recalculating again changes nothing");
}

#[test]
fn errors_are_reported_and_shown_without_stopping_later_regions() {
    let mut s = session();
    add(&mut s, "x := 2 m + 3 s");
    add(&mut s, "y := 4 kN");
    add(&mut s, "y =");
    let r = s.run("calc.recalculate", &json!({})).unwrap();
    assert_eq!(r["errors"].as_array().unwrap().len(), 1, "{r}");
    assert!(r["errors"][0]["error"].as_str().unwrap().contains("cannot add"));
    assert_eq!(texts(&s)[2], "y=4kN");
}

#[test]
fn ordinary_equations_are_left_alone() {
    let mut s = session();
    s.run("insert.equation", &json!({"linear": "a := 2 m", "edit": false, "calc": false})).unwrap();
    s.run("text.insert", &json!({"text": " "})).unwrap();
    s.run("insert.equation", &json!({"linear": "E = mc^2", "edit": false})).unwrap();
    let r = s.run("calc.recalculate", &json!({})).unwrap();
    // The first isn't calculated; the second is, but `mc^2` is no unit, so it stays as typed.
    assert_eq!(r["regions"], 0);
    assert_eq!(texts(&s), ["E=mc^2"]);
}

#[test]
fn the_calculate_button_turns_an_equation_into_a_region_and_back() {
    let mut s = session();
    s.run("calc.newEquations", &json!({"value": false})).unwrap();
    s.run("insert.equation", &json!({"linear": "x := 3 m", "edit": false})).unwrap();
    s.run("text.insert", &json!({"text": " "})).unwrap();
    add(&mut s, "x*2 =");
    assert_eq!(texts(&s), ["x*2=⚠"], "x isn't defined: its equation isn't calculated");
    s.sel = crate::Selection::caret(wordcraft_doc::Pos { off: 0, ..s.sel.focus.clone() });
    let r = s.run("equation.calc", &json!({})).unwrap();
    assert_eq!(r["calc"], true);
    // With steps (on by default) the value substituted.
    assert_eq!(texts(&s), ["x:=3m", "x*2=(3m)·2=6m"]);
    s.run("equation.calc", &json!({"value": false})).unwrap();
    // With x unknown again, the last result reads as an equation in x and gives it back.
    assert_eq!(texts(&s), ["x*2=6m⇒x=(6m)/2=3m"]);
    // New equations follow the preference.
    assert_eq!(s.run("calc.newEquations", &json!({})).unwrap()["calcNewEquations"], true);
}

#[test]
fn the_flag_survives_saving_as_xmath() {
    let mut s = session();
    add(&mut s, "L := 2 m");
    s.run("insert.equation", &json!({"linear": "y = 1", "edit": false, "calc": false})).unwrap();
    let bytes = crate::io::save_bytes("w.xmath", &s.doc).unwrap();
    let doc = crate::io::open_bytes("w.xmath", &bytes).unwrap();
    let flags: Vec<bool> = regions(&doc.body).into_iter().map(|(_, t)| t.is_some()).collect();
    assert_eq!(flags, [true, false]);
}

#[test]
fn plain_equals_signs_define_solve_and_show() {
    let mut s = session();
    s.run("calc.layout", &json!({"value": "lines"})).unwrap();
    for t in ["F = 10 N", "m = 4 kg", "F = m·a", "a = m/s^2"] {
        add(&mut s, t);
    }
    // Read back, a solved equation is its statement and the result under it.
    assert_eq!(texts(&s), ["F=10N", "m=4kg", "F=m·a⇒a=2.5m/s²", "a=2.5m/s²"]);
    // The solved equation shows its steps under it, aligned at `=`: formula, values, result.
    let fulls: Vec<(String, bool)> = s
        .doc
        .body
        .iter()
        .filter_map(|b| match &**b {
            Block::Para(p) => Some(p.objects.iter().filter_map(|o| match o {
                InlineObject::Equation { linear, math, display } => Some((equation_full(linear, math).replace(char::is_whitespace, ""), *display)),
                _ => None,
            })),
            _ => None,
        })
        .flatten()
        .collect();
    let (steps, display) = &fulls[2];
    assert!(steps.starts_with("█(F&=m·a@a&=F/m@a&="), "{steps}");
    // The unit's quotient inline (a linear fraction).
    assert!(steps.ends_with("@a&=2.5m∕s²)"), "{steps}");
    assert!(*display, "the steps stand on their own lines");
    // The steps are results: a caret put in them (a click, an arrow key) goes back to the
    // statement, the only part that is edited.
    let at = s
        .doc
        .body
        .iter()
        .enumerate()
        .filter_map(|(i, b)| match &**b {
            // The stepped equation's own object marker (others may share the paragraph).
            Block::Para(p) => p
                .text
                .match_indices(wordcraft_doc::para::OBJ)
                .map(|(off, _)| off)
                .zip(&p.objects)
                .find(|(_, o)| matches!(o, InlineObject::Equation { math, .. } if math.stepped))
                .map(|(off, _)| wordcraft_doc::Pos::new(wordcraft_doc::StoryRef::Body, wordcraft_doc::Path(vec![i as u32]), off)),
            _ => None,
        })
        .next()
        .expect("a stepped equation");
    // As a click in the third row does.
    let pos = json!({"path": [[0, 2]], "off": 1});
    s.sel = crate::Selection::caret(at.clone());
    s.run("equation.edit", &json!({"pos": pos})).unwrap();
    assert_eq!(s.math.as_ref().map(|m| m.pos.path.clone()), Some(vec![(0, 0)]));
    // And an arrow key down from the statement.
    s.run("equation.move", &json!({"dir": "down"})).unwrap();
    assert_eq!(s.math.as_ref().map(|m| m.pos.path.clone()), Some(vec![(0, 0)]));
    s.run("equation.exit", &json!({})).unwrap();
    // Turned off, the result alone under the statement; inline, after `⇒` on its line.
    s.run("calc.steps", &json!({"value": false})).unwrap();
    assert_eq!(texts(&s)[2], "F=m·a⇒a=2.5m/s²");
    let full = |s: &Session| -> Vec<String> {
        session_items(s)
            .into_iter()
            .filter_map(|i| if let Item::Equation { full, .. } = i { Some(full.replace(char::is_whitespace, "")) } else { None })
            .collect()
    };
    assert_eq!(full(&s)[2], "█(F&=m·a@a&=2.5m∕s²)");
    let r = s.run("calc.layout", &json!({})).unwrap();
    assert_eq!(r["layout"], "inline");
    assert_eq!(full(&s)[2], "F=m·a⇒a=2.5m∕s²");
    let vars = s.run("calc.variables", &json!({})).unwrap();
    assert_eq!(vars["variables"][2]["name"], "a");
    assert_eq!(vars["variables"][2]["region"], 2);
}

/// `5 m·30 cm =`: worked in one unit, the result under it; read back it is worked again
/// (not checked), and changed data is worked anew.
#[test]
fn mixed_units_are_worked_in_one_unit_in_the_document() {
    let mut s = session();
    add(&mut s, "5 m·30 cm =");
    let full = |s: &Session| -> Vec<String> {
        session_items(s)
            .into_iter()
            .filter_map(|i| if let Item::Equation { full, .. } = i { Some(full.replace(char::is_whitespace, "")) } else { None })
            .collect()
    };
    let first = full(&s);
    assert_eq!(first.len(), 1);
    assert!(first[0].contains("5m·0.3m") && first[0].contains("1.5m²"), "{first:?}");
    assert_eq!(texts(&s), ["5m·30cm=5m·0.3m=1.5m²"]);
    // Recalculating changes nothing.
    s.run("calc.recalculate", &json!({})).unwrap();
    assert_eq!(full(&s), first);
    // New data: worked anew.
    s.sel = crate::Selection::caret(wordcraft_doc::Pos::new(wordcraft_doc::StoryRef::Body, wordcraft_doc::Path(vec![0]), 0));
    s.run("equation.set", &json!({"linear": "5 m·40 cm = 5 m·0.3 m = 1.5 m²"})).unwrap();
    s.run("equation.exit", &json!({})).ok();
    let changed = full(&s);
    assert!(changed[0].contains("5m·0.4m") && changed[0].contains("2m²"), "{changed:?}");
}

/// `A = 3 m · 5 m =` defines `A` and shows its value at the end; recalculating keeps it.
#[test]
fn a_definition_is_worked_out_at_once_in_the_document() {
    let mut s = session();
    add(&mut s, "A = 3 m · 5 m =");
    add(&mut s, "B = 2 m * 2 m =");
    add(&mut s, "A + B =");
    let t = texts(&s);
    assert_eq!(t[0], "A=3m·5m=15m²");
    assert!(t[1].ends_with("2m=4m²"), "{t:?}");
    // With steps (on by default), the values substituted.
    assert_eq!(t[2], "A+B=(15m²)+(4m²)=19m²");
    let r = s.run("calc.recalculate", &json!({})).unwrap();
    assert_eq!(r["changed"], 0, "{r}");
    assert_eq!(r["errors"].as_array().map_or(0, Vec::len), 0, "{r}");
    let vars = s.run("calc.variables", &json!({})).unwrap();
    assert_eq!(vars["variables"][0]["name"], "A");
    // Hostile forms are left alone or reported, never a panic.
    for bad in ["A = =", "= 3 m =", "A = 3 m = =", "A = 3 m = 4 m ="] {
        add(&mut s, bad);
    }
    s.run("calc.recalculate", &json!({})).unwrap();
    assert_eq!(texts(&s)[0], "A=3m·5m=15m²");
    // With steps, mixed units: the working, the result under it; stable on recalculation.
    let mut s = session();
    s.run("calc.steps", &json!({"value": true})).unwrap();
    add(&mut s, "A = 3 m·50 cm =");
    assert_eq!(texts(&s), ["A=3m·50cm=3m·0.5m=1.5m²"]);
    assert_eq!(s.run("calc.recalculate", &json!({})).unwrap()["changed"], 0);
    s.run("calc.steps", &json!({"value": false})).unwrap();
    assert_eq!(texts(&s), ["A=3m·50cm=1.5m²"]);
}

/// Inserts a table filled with `cells` (straight into the model: typing isn't under test).
fn with_table(s: &mut Session, cells: &[&[&str]]) {
    let cols = cells.first().map_or(1, |r| r.len());
    s.run("insert.table", &json!({"rows": cells.len(), "cols": cols})).unwrap();
    let block = s.doc.body.iter_mut().find(|b| matches!(&***b, Block::Table(_))).unwrap();
    let Block::Table(t) = Arc::make_mut(block) else { return };
    for (row, texts) in t.rows.iter_mut().zip(cells) {
        for (cell, text) in row.cells.iter_mut().zip(texts.iter()) {
            cell.blocks = vec![wordcraft_doc::para_block(Paragraph::with_text(text, Default::default()))];
        }
    }
}

/// The texts of the first table's cells, row by row.
fn grid(s: &Session) -> Vec<Vec<String>> {
    let t = s.doc.body.iter().find_map(|b| if let Block::Table(t) = &**b { Some(t.clone()) } else { None }).unwrap();
    t.rows.iter().map(|r| r.cells.iter().map(|c| cell_text(&c.blocks)).collect()).collect()
}

/// A header formula written spreadsheet style (`= q·L/2 [kN]`) computes its column; its `=`
/// is hidden text, shown while the caret is in that header cell (as text or as an equation),
/// and shown again when the table stops calculating.
#[test]
fn a_spreadsheet_style_header_hides_its_equals() {
    use wordcraft_doc::{Path, Pos, StoryRef};
    let mut s = session();
    with_table(&mut s, &[&["L [m]", "q [kN/m]", "= q·L/2 [kN]"], &["4", "10", ""], &["2", "8", ""]]);
    let at = |r: u32, c: u32| crate::Selection::caret(Pos::new(StoryRef::Body, Path(vec![0, r, c, 0]), 0));
    s.sel = at(1, 0);
    s.run("table.calc", &json!({"value": true})).unwrap();
    assert_eq!(grid(&s)[1][2], "20");
    assert_eq!(grid(&s)[2][2], "8");
    let header = |s: &Session| -> Paragraph {
        let t = s.doc.body.iter().find_map(|b| if let Block::Table(t) = &**b { Some(t.clone()) } else { None }).unwrap();
        t.rows[0].cells[2].blocks.first().and_then(|b| b.as_para()).unwrap().clone()
    };
    let hidden = |p: &Paragraph| -> String { p.run_ranges().filter(|(_, c)| c.hidden == Some(true)).map(|(r, _)| p.text[r].to_string()).collect() };
    assert_eq!(hidden(&header(&s)), "= ", "only the `=` and its space are hidden");
    assert_eq!(grid(&s)[0][2], "= q·L/2 [kN]", "the calculations still read it");
    assert_eq!(s.run("calc.recalculate", &json!({})).unwrap()["changed"], 0, "stable");
    // Shown while the caret is in that cell, not elsewhere.
    assert!(revealed_header(&s).is_none());
    s.sel = at(0, 2);
    assert_eq!(revealed_header(&s), Some(header(&s).rev));
    s.sel = at(0, 1);
    assert!(revealed_header(&s).is_none());
    // Text typed after the `=` takes its formatting: the next calculation shows it.
    let block = s.doc.body.iter_mut().find(|b| matches!(&***b, Block::Table(_))).unwrap();
    if let Block::Table(t) = Arc::make_mut(block)
        && let Some(Block::Para(p)) = t.rows[0].cells[2].blocks.first_mut().map(Arc::make_mut)
    {
        let props = p.runs[0].props.clone();
        p.insert_text(2, "2·", &props).unwrap();
    }
    s.run("calc.recalculate", &json!({})).unwrap();
    assert_eq!(hidden(&header(&s)), "= ");
    assert_eq!(grid(&s)[1][2], "40");
    // As an equation: the `=` stays hidden text before it.
    s.sel = at(1, 0);
    s.run("table.mathCells", &json!({"value": true})).unwrap();
    let p = header(&s);
    assert_eq!(hidden(&p), "=");
    assert!(matches!(p.objects.as_slice(), [InlineObject::Equation { .. }]));
    assert!(grid(&s)[0][2].starts_with("= 2·q·L"), "{:?}", grid(&s)[0][2]);
    assert_eq!(grid(&s)[1][2], "40");
    assert_eq!(s.run("calc.recalculate", &json!({})).unwrap()["changed"], 0, "stable as an equation");
    s.run("table.mathCells", &json!({"value": false})).unwrap();
    assert_eq!(hidden(&header(&s)), "= ");
    // No longer calculated: the `=` shows.
    s.run("table.calc", &json!({"value": false})).unwrap();
    assert_eq!(hidden(&header(&s)), "");
}

/// A header without a spreadsheet-style formula keeps text hidden on purpose; a bare `=` is
/// a label and shows; a header all hidden (typed over a hidden `=`) shows again.
#[test]
fn header_hidden_text_is_left_alone() {
    use wordcraft_doc::{Path, Pos, StoryRef};
    let mut s = session();
    with_table(&mut s, &[&["L [m]", "q note", "=", "x"], &["4", "", "", ""]]);
    let cell = |s: &mut Session, c: usize| -> Paragraph {
        let t = s.doc.body.iter().find_map(|b| if let Block::Table(t) = &**b { Some(t.clone()) } else { None }).unwrap();
        t.rows[0].cells[c].blocks.first().and_then(|b| b.as_para()).unwrap().clone()
    };
    let set = |s: &mut Session, c: usize, from: usize, to: usize| {
        let block = s.doc.body.iter_mut().find(|b| matches!(&***b, Block::Table(_))).unwrap();
        if let Block::Table(t) = Arc::make_mut(block)
            && let Some(Block::Para(p)) = t.rows[0].cells[c].blocks.first_mut().map(Arc::make_mut)
        {
            p.format(from, to, &|c| c.hidden = Some(true)).unwrap();
        }
    };
    // "note" hidden on purpose; the last header all hidden, as typed over a hidden `=`.
    set(&mut s, 1, 2, 6);
    set(&mut s, 3, 0, 1);
    s.sel = crate::Selection::caret(Pos::new(StoryRef::Body, Path(vec![0, 1, 0, 0]), 0));
    s.run("table.calc", &json!({"value": true})).unwrap();
    let hidden = |p: &Paragraph| -> String { p.run_ranges().filter(|(_, c)| c.hidden == Some(true)).map(|(r, _)| p.text[r].to_string()).collect() };
    assert_eq!(hidden(&cell(&mut s, 1)), "note");
    assert_eq!(hidden(&cell(&mut s, 2)), "", "a bare `=` shows");
    assert_eq!(hidden(&cell(&mut s, 3)), "", "all hidden: shown again");
    assert_eq!(s.run("calc.recalculate", &json!({})).unwrap()["changed"], 0, "stable");
}

/// Turned calculated, a table's first row is its header (Header Row, repeated on each page);
/// a table of numbers gets an empty header row above them.
#[test]
fn a_calculated_table_has_a_header_row() {
    let mut s = session();
    with_table(&mut s, &[&["4", "12"], &["6", "10"]]);
    s.sel = crate::Selection::caret(wordcraft_doc::Pos::new(wordcraft_doc::StoryRef::Body, wordcraft_doc::Path(vec![0, 1, 1, 0]), 0));
    s.run("table.calc", &json!({"value": true})).unwrap();
    assert_eq!(grid(&s), vec![vec!["", ""], vec!["4", "12"], vec!["6", "10"]]);
    let t = s.doc.body.iter().find_map(|b| if let Block::Table(t) = &**b { Some(t.clone()) } else { None }).unwrap();
    assert!(t.props.look.header_row && t.rows[0].props.header && !t.rows[1].props.header);
    let bold = |r: usize| t.rows[r].cells.iter().all(|c| matches!(&*c.blocks[0], Block::Para(p) if p.mark.bold == Some(true)));
    assert!(bold(0) && !bold(1), "the header is bold");
    assert_eq!(s.sel.focus.path.0, vec![0, 2, 1, 0], "the caret moved down with its cell");
    // A table with a header keeps its rows; turning it off and on again adds nothing.
    s.run("table.calc", &json!({"value": false})).unwrap();
    s.run("table.calc", &json!({"value": true})).unwrap();
    assert_eq!(grid(&s).len(), 3);
}

/// The ordinal column (column "0"): headed "i", it numbers the data rows 1, 2, 3 (not the
/// header, a totals row or an empty row), the calculations never read it, and off it goes.
/// The Total Row sums each column in the last row. Both are kept on save.
#[test]
fn ordinal_column_and_total_row() {
    let mut s = session();
    with_table(&mut s, &[&["Beam", "L [m]", "M [m^2] = L^2"], &["B1", "2", ""], &["", "", ""], &["B2", "3", ""], &["", "", ""]]);
    s.sel = crate::Selection::caret(wordcraft_doc::Pos::new(wordcraft_doc::StoryRef::Body, wordcraft_doc::Path(vec![0, 3, 1, 0]), 0));
    let r = s.run("table.calcIndex", &json!({})).unwrap();
    assert_eq!(r["index"], true);
    let g = grid(&s);
    let col = |g: &Vec<Vec<String>>, c: usize| g.iter().map(|r| r[c].clone()).collect::<Vec<_>>();
    assert_eq!(col(&g, 0), vec!["i", "1", "", "2", ""]);
    let t = s.doc.body.iter().find_map(|b| if let Block::Table(t) = &**b { Some(t.clone()) } else { None }).unwrap();
    assert!(matches!(&*t.rows[0].cells[0].blocks[0], Block::Para(p) if p.runs.iter().all(|r| r.props.bold == Some(true))));
    assert_eq!(col(&g, 3), vec!["M [m^2] = L^2", "4", "", "9", ""], "the formula sees L in its own column");
    assert_eq!(s.sel.focus.path.0, vec![0, 3, 2, 0], "the caret moved right with its cell");
    // The Total Row: the last row sums each column (the label and ordinal columns have none);
    // the sign is in the first column only, the sums alone under their columns.
    s.run("table.look", &json!({"totalRow": true})).unwrap();
    s.run("calc.recalculate", &json!({})).unwrap();
    let g = grid(&s);
    assert_eq!(g[4], vec!["Σ", "", "5", "13"], "{g:?}");
    assert_eq!(col(&g, 0), vec!["i", "1", "", "2", "Σ"], "the total row has the sign, no number");
    let info = s.run("calc.tableInfo", &json!({})).unwrap();
    assert_eq!((info["index"].as_bool(), info["total"].as_bool(), info["columnTotal"].as_bool()), (Some(true), Some(true), Some(true)));
    // Stable: recalculating again changes nothing.
    assert_eq!(s.run("calc.recalculate", &json!({})).unwrap()["changed"], 0);
    // Column by column: L not summed leaves its cell empty; summed again it comes back.
    s.sel = crate::Selection::caret(wordcraft_doc::Pos::new(wordcraft_doc::StoryRef::Body, wordcraft_doc::Path(vec![0, 1, 2, 0]), 0));
    assert_eq!(s.run("table.calcTotal", &json!({})).unwrap()["total"], false);
    assert_eq!(grid(&s)[4], vec!["Σ", "", "", "13"]);
    assert_eq!(s.run("calc.tableInfo", &json!({})).unwrap()["columnTotal"], false);
    // A total written in a column's cell (`max =`) stays the user's.
    let bytes = crate::io::save_bytes("d.docx", &s.doc).unwrap();
    let back = crate::io::open_bytes("d.docx", &bytes).unwrap();
    let t = back.body.iter().find_map(|b| if let Block::Table(t) = &**b { Some(t.clone()) } else { None }).unwrap();
    assert!(t.rows[0].cells[2].props.calc_no_total && !t.rows[0].cells[3].props.calc_no_total, "kept in a .docx");
    s.run("table.calcTotal", &json!({"value": true})).unwrap();
    assert_eq!(grid(&s)[4], vec!["Σ", "", "5", "13"]);
    // The total row off: its sums go with it (they would be read as a row of data), and on
    // again they come back.
    s.run("table.look", &json!({"totalRow": false})).unwrap();
    let g = grid(&s);
    assert_eq!(g[4], vec!["", "", "", ""], "{g:?}");
    assert_eq!(col(&g, 3), vec!["M [m^2] = L^2", "4", "", "9", ""]);
    s.run("table.look", &json!({"totalRow": true})).unwrap();
    assert_eq!(grid(&s)[4], vec!["Σ", "", "5", "13"]);
    // Saved and opened again.
    let bytes = crate::io::save_bytes("d.xmath", &s.doc).unwrap();
    let back = crate::io::open_bytes("d.xmath", &bytes).unwrap();
    let t = back.body.iter().find_map(|b| if let Block::Table(t) = &**b { Some(t.props.clone()) } else { None }).unwrap();
    assert!(t.calc_index && t.look.total_row);
    // Off: the column goes, the rest stays.
    s.run("table.calcIndex", &json!({"value": false})).unwrap();
    let g = grid(&s);
    assert_eq!(g[0], vec!["Beam", "L [m]", "M [m^2] = L^2"]);
    assert_eq!(s.sel.focus.path.0, vec![0, 1, 1, 0], "the caret moved left with its cell");
}

/// A data table: its values are parameters `F_A` (or `A_F`) for what follows; kept on save.
#[test]
fn a_data_table_names_its_cells() {
    let mut s = session();
    with_table(&mut s, &[&["", "F [kN]", "a [m]"], &["A", "10", "2"], &["B", "12", "0.5"]]);
    let r = s.run("table.calcNames", &json!({"value": "columnRow"})).unwrap();
    assert_eq!(r["names"], "columnRow");
    assert_eq!(
        s.run("calc.tableInfo", &json!({})).unwrap(),
        json!({"calc": true, "names": "columnRow", "math": false, "index": false, "total": false, "columnTotal": true})
    );
    s.sel =
        crate::Selection::caret(wordcraft_doc::Pos::new(wordcraft_doc::StoryRef::Body, wordcraft_doc::Path(vec![s.doc.body.len() as u32 - 1]), 0));
    add(&mut s, "F_B·a_A =");
    assert_eq!(texts(&s).last().map(String::as_str), Some("F_B·a_A=(12kN)·(2m)=24kN·m"), "12 kN × 2 m: a moment");
    // The other way round, then saved and opened again.
    s.sel = crate::Selection::caret(wordcraft_doc::Pos::new(wordcraft_doc::StoryRef::Body, wordcraft_doc::Path(vec![0, 1, 1, 0]), 0));
    s.run("table.calcNames", &json!({"value": "rowColumn"})).unwrap();
    let vars = s.run("calc.variables", &json!({})).unwrap();
    let names: Vec<&str> = vars["variables"].as_array().unwrap().iter().filter_map(|v| v["name"].as_str()).collect();
    assert!(names.contains(&"B_F") && !names.contains(&"F_B"), "{names:?}");
    let bytes = crate::io::save_bytes("d.docx", &s.doc).unwrap();
    let back = crate::io::open_bytes("d.docx", &bytes).unwrap();
    let t = back.body.iter().find_map(|b| if let Block::Table(t) = &**b { Some(t.props.calc_names) } else { None });
    assert_eq!(t, Some(Some(wordcraft_doc::props::CellNames::RowColumn)));
    assert!(s.run("table.calcNames", &json!({"value": "diagonal"})).is_err());
}

/// Cells as equations: the units are in the Unit style everywhere, the headers' units in
/// brackets (`A_i [m^2]`, `= A_i·x_i [m^3]`) and a number with its unit stuck to it
/// (`500cm`), which is a quantity, not a word.
#[test]
fn table_cells_as_equations_style_every_unit() {
    let mut s = session();
    with_table(&mut s, &[&["i", "A_i [m^2]", "x_i [m]", "= A_i·x_i [m^3]"], &["1", "3", "500cm", ""], &["2", "6", "4", ""]]);
    s.sel = crate::Selection::caret(wordcraft_doc::Pos::new(wordcraft_doc::StoryRef::Body, wordcraft_doc::Path(vec![0, 1, 1, 0]), 0));
    s.run("table.mathCells", &json!({"value": true})).unwrap();
    let unit = unit_color(&mut s);
    let t = s.doc.body.iter().find_map(|b| if let Block::Table(t) = &**b { Some(t.clone()) } else { None }).unwrap();
    let styled = |r: usize, c: usize| {
        matches!(t.rows[r].cells[c].blocks.first().map(|b| &**b), Some(Block::Para(p))
            if matches!(p.objects.as_slice(), [InlineObject::Equation { math, .. }] if format!("{:?}", math.nodes).contains(&format!("{unit:?}"))))
    };
    assert!(styled(0, 1) && styled(0, 2) && styled(0, 3), "the headers' units");
    assert!(styled(1, 2), "500cm is an equation with its unit styled");
    assert!(!styled(0, 0) && !styled(1, 1), "no unit, no style");
    assert_eq!(table_texts(&s)[1][3], "15", "500 cm is 5 m: 3 · 5");
    let again = s.run("calc.recalculate", &json!({})).unwrap();
    assert_eq!(again["changed"], 0, "stable: {again}");
}

/// Cells as equations: every cell with text becomes one equation (its units styled), a
/// formula column is written into them, a recalculation leaves them alone, and turning the
/// option off gives the text back; the option is saved.
#[test]
fn table_cells_shown_as_equations() {
    let mut s = session();
    with_table(&mut s, &[&["", "F_k [kN]", "M [kN·m] = F_k·2 m"], &["A", "10", ""], &["B", "12 kN", ""]]);
    s.sel = crate::Selection::caret(wordcraft_doc::Pos::new(wordcraft_doc::StoryRef::Body, wordcraft_doc::Path(vec![0, 1, 1, 0]), 0));
    let r = s.run("table.mathCells", &json!({"value": true})).unwrap();
    assert_eq!(r["math"], true);
    let table = |s: &Session| -> Table { s.doc.body.iter().find_map(|b| if let Block::Table(t) = &**b { Some(t.clone()) } else { None }).unwrap() };
    let t = table(&s);
    let equations = t
        .rows
        .iter()
        .flat_map(|r| &r.cells)
        .filter(|c| matches!(c.blocks.first().map(|b| &**b), Some(Block::Para(p)) if cell_equation(p).is_some()))
        .count();
    assert_eq!(equations, 8, "every cell with text (the corner is empty)");
    assert!(is_label("Support") && is_label("Beam 2") && !is_label("A") && !is_label("12 kN") && !is_label("F_k [kN]") && !is_label("q·L"));
    assert_eq!(table_texts(&s)[2][2], "24", "the formula column, in an equation");
    // Units in the Unit style: `kN` of `12 kN`.
    let unit = unit_color(&mut s);
    let styled = |p: &Paragraph| matches!(p.objects.as_slice(), [InlineObject::Equation { math, .. }] if format!("{:?}", math.nodes).contains(&format!("{unit:?}")));
    assert!(matches!(t.rows[2].cells[1].blocks.first().map(|b| &**b), Some(Block::Para(p)) if styled(p)));
    // Stable.
    let again = s.run("calc.recalculate", &json!({})).unwrap();
    assert_eq!(again["changed"], 0, "{again}");
    // Saved and read back.
    let bytes = crate::io::save_bytes("d.docx", &s.doc).unwrap();
    let back = crate::io::open_bytes("d.docx", &bytes).unwrap();
    assert!(back.body.iter().any(|b| matches!(&**b, Block::Table(t) if t.props.calc_math)));
    // Off: text again.
    s.run("table.mathCells", &json!({"value": false})).unwrap();
    let t = table(&s);
    assert!(t.rows.iter().flat_map(|r| &r.cells).all(|c| matches!(c.blocks.first().map(|b| &**b), Some(Block::Para(p)) if p.objects.is_empty())));
    assert_eq!(table_texts(&s)[2][1], "12 kN");
}

/// A table shown as equations reads rows by subscript (`y_(i+1)`: `–` where there is no next
/// row), its total row has the sign in the first column only and the sums alone, and the
/// whole of a cell is its equation's place: typing in an empty cell or beside a cell's
/// equation types in an equation, one undo step.
#[test]
fn a_table_of_equations_reads_rows_by_subscript_and_types_in_its_cells() {
    let mut s = session();
    with_table(&mut s, &[&["x_i", "y_i", "= x_i·y_(i+1)"], &["3", "3", ""], &["4", "4", ""], &["", "", ""], &["", "", ""]]);
    s.sel = crate::Selection::caret(wordcraft_doc::Pos::new(wordcraft_doc::StoryRef::Body, wordcraft_doc::Path(vec![0, 1, 0, 0]), 0));
    s.run("table.calcIndex", &json!({"value": true})).unwrap();
    s.run("table.look", &json!({"totalRow": true})).unwrap();
    s.run("table.mathCells", &json!({"value": true})).unwrap();
    let t = table_texts(&s);
    assert_eq!(t[1], vec!["1", "3", "3", "12"], "{t:?}");
    assert_eq!(t[2], vec!["2", "4", "4", "–"], "no row 3 to read: {t:?}");
    assert_eq!(t[4], vec!["Σ", "7", "7", "12"], "the sign in the first column, the sums alone: {t:?}");
    let report = s.run("calc.recalculate", &json!({})).unwrap();
    assert_eq!(report["errors"], json!([]), "{report}");
    assert_eq!(report["changed"], 0, "stable: {report}");
    // The sign and the dash are words, not equations.
    let cell = |s: &Session, r: usize, c: usize| -> Paragraph {
        let t = s.doc.body.iter().find_map(|b| if let Block::Table(t) = &**b { Some(t.clone()) } else { None }).unwrap();
        match t.rows[r].cells[c].blocks.first().map(|b| (**b).clone()) {
            Some(Block::Para(p)) => p,
            _ => Paragraph::new(),
        }
    };
    assert!(cell(&s, 4, 0).objects.is_empty() && cell(&s, 2, 3).objects.is_empty());
    assert!(cell(&s, 4, 2).objects.len() == 1, "a sum is an equation");

    // Typing in the empty cell of row 3 types in an equation there.
    let at = |r: u32, c: u32, off: usize| {
        crate::Selection::caret(wordcraft_doc::Pos::new(wordcraft_doc::StoryRef::Body, wordcraft_doc::Path(vec![0, r, c, 0]), off))
    };
    s.sel = at(3, 1, 0);
    assert!(matches!(math_cell_at(&s, &s.sel.focus.clone()), Some(MathCell::Empty(_))));
    s.run("text.insert", &json!({"text": "5"})).unwrap();
    assert!(s.math.is_some(), "editing the cell's equation");
    assert_eq!(cell(&s, 3, 1).objects.len(), 1);
    assert_eq!(cell_equation(&cell(&s, 3, 1)).as_deref(), Some("5"));
    // One undo step takes the equation and what was typed.
    s.run("edit.undo", &json!({})).unwrap();
    assert!(cell(&s, 3, 1).objects.is_empty() && cell(&s, 3, 1).text.is_empty());
    // Beside a cell's equation (after it), typing goes on in the equation.
    s.math = None;
    s.sel = at(1, 1, wordcraft_doc::para::OBJ.len_utf8());
    assert!(matches!(math_cell_at(&s, &s.sel.focus.clone()), Some(MathCell::Equation(_))));
    s.run("text.insert", &json!({"text": "0"})).unwrap();
    assert_eq!(cell_equation(&cell(&s, 1, 1)).as_deref(), Some("30"));
    // Leaving the cell recalculates: x₁ = 30.
    s.run("equation.exit", &json!({})).unwrap();
    s.sel = at(3, 2, 0);
    s.run("calc.recalculate", &json!({})).unwrap();
    assert_eq!(table_texts(&s)[1][3], "120", "30 · 4");
    // Not a table of equations: typing is typing.
    s.run("table.mathCells", &json!({"value": false})).unwrap();
    s.sel = at(3, 1, 0);
    assert_eq!(math_cell_at(&s, &s.sel.focus.clone()), None);
    s.run("text.insert", &json!({"text": "6"})).unwrap();
    assert!(s.math.is_none() && cell(&s, 3, 1).objects.is_empty());
}

/// A calculated table with the default look takes the Calculated Table style: the header's
/// bottom edge and the total row's top edge heavier than the grid; a style chosen stays.
#[test]
fn a_calculated_table_takes_its_style() {
    let mut s = session();
    s.run("calc.insertTable", &json!({"rows": 3, "cols": 2})).unwrap();
    let style = |s: &Session| s.doc.body.iter().find_map(|b| if let Block::Table(t) = &**b { t.props.style.clone() } else { None });
    let id = style(&s).unwrap();
    let st = s.doc.styles.table_style(&id).unwrap();
    let part = |p: wordcraft_doc::styles::TablePart| st.part(p).borders;
    let head = part(wordcraft_doc::styles::TablePart::FirstRow).and_then(|b| b.bottom).unwrap();
    let foot = part(wordcraft_doc::styles::TablePart::LastRow).and_then(|b| b.top).unwrap();
    let grid = part(wordcraft_doc::styles::TablePart::WholeTable).and_then(|b| b.between).unwrap();
    assert!(head.width > grid.width && foot.width > grid.width, "{head:?} {foot:?} {grid:?}");
    assert_eq!(s.doc.styles.get(&id).map(|x| x.name.as_str()), Some(CALC_TABLE_STYLE));
    // A second table reuses it; a table with a style of its own keeps it.
    s.sel =
        crate::Selection::caret(wordcraft_doc::Pos::new(wordcraft_doc::StoryRef::Body, wordcraft_doc::Path(vec![s.doc.body.len() as u32 - 1]), 0));
    s.run("insert.table", &json!({"rows": 2, "cols": 2})).unwrap();
    s.run("table.newStyle", &json!({"name": "Mine"})).unwrap();
    s.run("table.calc", &json!({"value": true})).unwrap();
    let mine = crate::cmd::table_style::table_style_id(&s, "Mine");
    let styles: Vec<Option<String>> =
        s.doc.body.iter().filter_map(|b| if let Block::Table(t) = &**b { Some(t.props.style.clone()) } else { None }).collect();
    assert_eq!(styles, vec![Some(id), mine]);
}

fn table_texts(s: &Session) -> Vec<Vec<String>> {
    s.doc
        .body
        .iter()
        .find_map(|b| match &**b {
            Block::Table(t) => Some(table_cells(t)),
            _ => None,
        })
        .unwrap_or_default()
}

#[test]
fn a_calculated_table_is_the_ordinary_table_with_the_flag_on() {
    let mut s = session();
    add(&mut s, "γ = 1.5");
    s.run("text.insert", &json!({"text": "x"})).unwrap();
    s.run("para.split", &json!({})).ok();
    with_table(&mut s, &[&["L [m]", "q [kN/m]", "M [kN·m] = γ·q·L^2/8"], &["4", "10", ""], &["2", "8", ""], &["", "", "Σ ="]]);
    assert_eq!(table_texts(&s)[1][2], "", "an ordinary table is never calculated");
    let r = s.run("table.calc", &json!({})).unwrap();
    assert_eq!(r["calc"], true, "{r}");
    assert_eq!(r["recalculated"]["tables"], 1, "{r}");
    let t = table_texts(&s);
    assert_eq!(t[1][2], "30");
    assert_eq!(t[2][2], "6");
    assert_eq!(t[3][2], "Σ = 36");
    // The columns are vectors for later calculations.
    let vars = s.run("calc.variables", &json!({})).unwrap();
    let names: Vec<&str> = vars["variables"].as_array().unwrap().iter().map(|v| v["name"].as_str().unwrap()).collect();
    assert_eq!(names, ["γ", "L", "q", "M"]);
    // The flag survives saving.
    let bytes = crate::io::save_bytes("w.xmath", &s.doc).unwrap();
    let doc = crate::io::open_bytes("w.xmath", &bytes).unwrap();
    assert!(doc.body.iter().any(|b| matches!(&**b, Block::Table(t) if t.props.calc)));
    // Turned off, the cells keep their last values and are no longer read.
    assert_eq!(s.run("table.calc", &json!({"value": false})).unwrap()["recalculated"]["tables"], 0);
}

#[test]
fn editing_a_calculation_recalculates_by_itself() {
    let mut s = session();
    add(&mut s, "a = 2 m");
    add(&mut s, "a*3 =");
    assert_eq!(texts(&s)[1], "a*3=(2m)·3=6m");
    // Change the definition and leave the equation: no Recalculate needed.
    s.sel = crate::Selection::caret(wordcraft_doc::Pos { off: 0, ..s.sel.focus.clone() });
    s.run("equation.set", &json!({"linear": "a = 5 m"})).unwrap();
    s.run("equation.exit", &json!({})).ok();
    assert_eq!(texts(&s), ["a=5m", "a*3=(5m)·3=15m"]);
}

#[test]
fn a_calculated_table_recalculates_when_the_caret_leaves_the_cell() {
    let mut s = session();
    with_table(&mut s, &[&["L [m]", "A [m²] = L^2"], &["2", ""]]);
    s.run("table.calc", &json!({})).unwrap();
    assert_eq!(table_texts(&s)[1][1], "4");
    // Type a new value into L's cell: nothing is rewritten while the caret is in the table.
    let Some((tp, _, _)) = s.sel.focus.path.cell() else { panic!("in the table") };
    let mut cell = tp.clone();
    cell.0.extend([1, 0, 0]);
    s.sel = crate::Selection::caret(wordcraft_doc::Pos { story: s.sel.focus.story, path: cell, off: 1 });
    s.run("text.insert", &json!({"text": "0"})).unwrap();
    assert_eq!(table_texts(&s)[1][0], "20");
    assert_eq!(table_texts(&s)[1][1], "4", "not while typing in the table");
    // Leave the table: it recalculates.
    s.run("caret.docEnd", &json!({})).unwrap();
    assert_eq!(table_texts(&s)[1][1], "400");
}

#[test]
fn number_format_options_round_every_result() {
    let mut s = session();
    add(&mut s, "x = 2/3 =");
    assert_eq!(texts(&s), ["x=2/3=0.667"]);
    s.run("calc.options", &json!({"digits": 2, "count": "decimals", "zeros": true})).unwrap();
    assert_eq!(texts(&s), ["x=2/3=0.67"]);
    assert!(s.run("calc.options", &json!({"count": "nope"})).is_err());
}

/// The runs of the `n`th equation as (text, coloured) pairs.
fn runs(s: &Session, n: usize) -> Vec<(String, bool)> {
    let mut out = Vec::new();
    let mut k = 0;
    for b in &s.doc.body {
        if let Block::Para(p) = &**b {
            for o in &p.objects {
                if let InlineObject::Equation { math, .. } = o {
                    if k == n {
                        let mut nodes = math.nodes.clone();
                        wordcraft_doc::math_edit::each_run_mut(&mut nodes, &mut |r| out.push((r.text.clone(), r.color.is_some())));
                    }
                    k += 1;
                }
            }
        }
    }
    out
}

#[test]
fn units_take_the_unit_style() {
    let mut s = session();
    add(&mut s, "L = 4.5 m");
    add(&mut s, "M = L·2 kN =");
    let coloured = |s: &Session, n| runs(s, n).into_iter().filter(|(_, c)| *c).map(|(t, _)| t).collect::<Vec<_>>();
    assert_eq!(coloured(&s, 0), ["m"]);
    // Also in the substitution (Show Steps): `(4.5 m)·2 kN`.
    assert_eq!(coloured(&s, 1), ["kN", "m", "kN", "kN", "m"], "{:?}", runs(&s, 1));
    // A unit with a power typed as `^2` is styled whole.
    add(&mut s, "A = 50 cm^2");
    assert_eq!(coloured(&s, 2), ["cm"], "{:?}", runs(&s, 2));
    // A parameter spelled like a unit is not a unit.
    add(&mut s, "m = 3 kg");
    add(&mut s, "m*2 =");
    assert_eq!(coloured(&s, 4), ["kg", "kg"], "{:?}", runs(&s, 4));
    // In steps, `m` is the mass in the formula and the metre in the result.
    add(&mut s, "F = 10 kN");
    add(&mut s, "F = m·a");
    let rows = runs(&s, 6);
    assert!(rows.iter().any(|(t, c)| t.contains('m') && !c), "the mass m is not a unit: {rows:?}");
    assert!(rows.iter().any(|(t, c)| t == "m" && *c), "the metre in the result is: {rows:?}");
    // The style's colour is the units' colour.
    let st = std::sync::Arc::make_mut(&mut s.doc.styles).get_mut(UNIT_STYLE).unwrap();
    st.chr.color = Some(TextColor::Rgb(Rgb(200, 0, 0)));
    s.run("calc.recalculate", &json!({})).unwrap();
    let mut colors = Vec::new();
    if let Some(Block::Para(p)) = s.doc.body.first().map(|b| &**b) {
        for o in &p.objects {
            if let InlineObject::Equation { math, .. } = o {
                let mut nodes = math.nodes.clone();
                wordcraft_doc::math_edit::each_run_mut(&mut nodes, &mut |r| colors.extend(r.color));
            }
        }
    }
    assert!(colors.contains(&Rgb(200, 0, 0)), "{colors:?}");
    // Styling twice changes nothing.
    assert_eq!(s.run("calc.recalculate", &json!({})).unwrap()["changed"], 0);
}

#[test]
fn a_users_equation_array_is_never_cut_to_its_first_row() {
    let mut s = session();
    s.run("insert.equation", &json!({"linear": "█(x=1@y=2)", "edit": false, "calc": true})).unwrap();
    s.run("calc.recalculate", &json!({})).unwrap();
    let back = Session::new(crate::io::open_bytes("a.xmath", &crate::io::save_bytes("a.xmath", &s.doc).unwrap()).unwrap());
    for doc in [&s.doc, &back.doc] {
        let full: Vec<String> =
            items(&doc.body).into_iter().filter_map(|i| if let Item::Equation { full, .. } = i { Some(full) } else { None }).collect();
        assert!(full[0].contains('@'), "both rows stay: {full:?}");
    }
    // Strix's own steps are marked: read back, the statement is the first row, with the
    // result of the last.
    let mut s = session();
    s.run("calc.layout", &json!({"value": "lines"})).unwrap();
    for t in ["F = 10 N", "m = 4 kg", "F = m·a"] {
        add(&mut s, t);
    }
    let opened = crate::io::open_bytes("b.xmath", &crate::io::save_bytes("b.xmath", &s.doc).unwrap()).unwrap();
    assert_eq!(regions(&opened.body)[2].1.as_deref().map(|t| t.replace(char::is_whitespace, "")).as_deref(), Some("F=m·a⇒a=2.5m/s²"));
}

/// The calc equations' maths, in order.
fn maths(s: &Session) -> Vec<Math> {
    let mut out = Vec::new();
    for b in &s.doc.body {
        if let Block::Para(p) = &**b {
            for o in &p.objects {
                if let InlineObject::Equation { math, .. } = o
                    && math.calc
                {
                    out.push(math.clone());
                }
            }
        }
    }
    out
}

/// The gallery's binomial sum and the Gaussian integral, as the equation editor builds them:
/// the sum without values shows its closed form, with values its number (through the closed
/// form with Show Steps); the improper integral its value. Nothing moves when recalculated.
#[test]
fn a_binomial_sum_and_an_improper_integral_are_worked_out() {
    let sum = "∑_(k=0)^n▒〖(n¦k) x^k a^(n−k)〗=";
    let squash = |m: &Math| to_linear(&m.nodes).replace(char::is_whitespace, "");
    let build = |data: &[&str], steps: bool| {
        let mut s = session();
        s.run("calc.steps", &json!({"value": steps})).unwrap();
        for t in data.iter().copied().chain([sum, "∫_(−∞)^∞▒〖e^(−x^2) dx〗="]) {
            s.run("calc.insert", &json!({"text": t})).unwrap();
            s.run("text.newParagraph", &json!({})).unwrap();
        }
        let report = s.run("calc.recalculate", &json!({})).unwrap();
        assert_eq!(report["errors"], json!([]), "{report}");
        let again = s.run("calc.recalculate", &json!({})).unwrap();
        assert_eq!(again["changed"], 0, "{again}");
        maths(&s).iter().map(squash).collect::<Vec<_>>()
    };
    // No values: the formula the sum is worth; the coefficient stays stacked, n over k.
    let shown = build(&[], true);
    assert_eq!(shown[0], "∑_(k=0)^n▒((n¦k)x^ka^(n−k))=(x+a)^n");
    assert_eq!(shown[1], "∫_(−∞)^∞▒(e^(−x^2)dx)=1.772");
    // With values: the number, and with Show Steps the way there.
    let data = ["n = 3", "x = 2", "a = 5"];
    assert_eq!(build(&data, false)[3], "∑_(k=0)^n▒((n¦k)x^ka^(n−k))=343");
    assert_eq!(build(&data, true)[3], "∑_(k=0)^n▒((n¦k)x^ka^(n−k))=(x+a)^n=(2+5)^3=343");
    // Values given after the formula was shown: the number takes its place.
    let mut s = session();
    s.run("calc.insert", &json!({"text": sum})).unwrap();
    assert_eq!(squash(&maths(&s)[0]), "∑_(k=0)^n▒((n¦k)x^ka^(n−k))=(x+a)^n");
    s.run("caret.docStart", &json!({})).unwrap();
    for t in data {
        s.run("calc.insert", &json!({"text": t})).unwrap();
        s.run("text.newParagraph", &json!({})).unwrap();
    }
    let report = s.run("calc.recalculate", &json!({})).unwrap();
    assert_eq!(report["errors"], json!([]), "{report}");
    assert_eq!(squash(&maths(&s)[3]), "∑_(k=0)^n▒((n¦k)x^ka^(n−k))=(x+a)^n=(2+5)^3=343");
}

/// A unit's quotient (`kN/m`) reads inline in a calculation, its formula's fractions stacked;
/// recalculating again changes nothing.
#[test]
fn a_units_quotient_reads_inline_and_stays_put() {
    let mut s = session();
    s.run("calc.steps", &json!({"value": true})).unwrap();
    for t in ["L = 4.5 m", "q = 12 kN/m", "M = q·L^2/8 ="] {
        s.run("calc.insert", &json!({"text": t})).unwrap();
        s.run("text.newParagraph", &json!({})).unwrap();
    }
    s.run("calc.recalculate", &json!({})).unwrap();
    let all = maths(&s);
    // In the linear text a linear fraction is `∕`, a stacked one `/`.
    let text = to_linear(&all[2].nodes);
    assert!(text.contains("kN∕m"), "kN/m inline: {text}");
    assert!(text.contains(")/8") || text.contains("/8"), "L²/8 stacked: {text}");
    // Recalculated again, nothing changes.
    let again = s.run("calc.recalculate", &json!({})).unwrap();
    assert_eq!(again["changed"], 0, "{again}");
    assert_eq!(maths(&s), all);
}

/// A value with a unit quotient (`v = 90 km/h`) keeps its number before the unit, which alone
/// is the fraction (`90 km∕h`, not `90 km` over `h`); a formula's fraction stays stacked.
#[test]
fn a_values_number_stays_out_of_its_units_quotient() {
    let mut s = session();
    for t in ["v_0 = 0 km/h", "v = 90 km/h", "t = 10 s", "a = (v - v_0)/t ="] {
        s.run("calc.insert", &json!({"text": t})).unwrap();
        s.run("text.newParagraph", &json!({})).unwrap();
    }
    s.run("calc.recalculate", &json!({})).unwrap();
    let all = maths(&s);
    let lin = |m: &Math| to_linear(&m.nodes);
    // A thin space parts the number from its unit, as everywhere else in a value.
    assert_eq!(lin(&all[0]), "v_0=0\u{2009}km∕h");
    assert_eq!(lin(&all[1]), "v=90\u{2009}km∕h");
    assert!(lin(&all[3]).starts_with("a=(v-v_0)/t"), "{}", lin(&all[3]));
    let again = s.run("calc.recalculate", &json!({})).unwrap();
    assert_eq!(again["changed"], 0, "{again}");
    assert_eq!(maths(&s), all);
}

/// Only a well-formed number is taken out of a unit quotient: a sign at the start, digits
/// that `.` or `,` may part, ending on a digit.
#[test]
fn a_coefficient_is_a_well_formed_number() {
    assert_eq!(leading_number("90 km"), Some("90"));
    assert_eq!(leading_number("−9.81 m"), Some("−9.81"));
    assert_eq!(leading_number("2,5 m"), Some("2,5"));
    assert_eq!(leading_number("1.000,5 m"), Some("1.000,5"));
    assert_eq!(leading_number("90"), Some("90"));
    for junk in ["km", "", "-", "3- km", "1,,2 m", "2. m", ".5 m", "+-3 m", "1−2 m"] {
        assert_eq!(leading_number(junk), None, "{junk:?}");
    }
}

/// The number taken out of `90 km/h` keeps the numerator's formatting (size, font, colour, a
/// break before it), loses the units' colour, and the units left behind lose the break.
#[test]
fn a_coefficient_keeps_the_numerators_formatting() {
    use wordcraft_doc::math::{MNode, MRun};
    let units = vec!["km".to_string(), "h".to_string()];
    let unit_color = Rgb(0x20, 0x60, 0xA0);
    let red = Rgb(0xC0, 0, 0);
    let styled =
        MRun { text: "90 km".into(), size: Some(14.0), color: Some(red), font: Some("Cambria Math".into()), brk: Some(0), ..MRun::default() };
    let mut num = vec![MNode::Run(styled.clone())];
    let run = split_coefficient(&mut num, &units, unit_color).expect("a number then units");
    assert_eq!(run, MRun { text: "90".into(), ..styled.clone() });
    assert_eq!(num, vec![MNode::Run(MRun { text: "km".into(), brk: None, ..styled })]);
    // A run in the units' colour gives a plain number.
    let mut num = vec![MNode::Run(MRun { text: "3 km".into(), color: Some(unit_color), ..MRun::default() })];
    assert_eq!(split_coefficient(&mut num, &units, unit_color).map(|r| r.color), Some(None));
    // No units after the number, or something that isn't a unit: left alone.
    for text in ["1", "2 x", "3- km"] {
        let mut num = vec![MNode::Run(MRun::new(text))];
        assert!(split_coefficient(&mut num, &units, unit_color).is_none(), "{text}");
        assert_eq!(num, vec![MNode::Run(MRun::new(text))]);
    }
}

/// More values with a unit quotient: decimal commas, negative numbers, a unit squared, a
/// value used in a formula; `1/s` alone (no unit on top) stays a fraction.
#[test]
fn values_with_unit_quotients_in_their_forms() {
    let mut s = session();
    for t in ["u = 2,5 m/s", "g = −9.81 m/s^2", "f = 1/s", "x = 3 m/s · 4 s ="] {
        s.run("calc.insert", &json!({"text": t})).unwrap();
        s.run("text.newParagraph", &json!({})).unwrap();
    }
    s.run("calc.recalculate", &json!({})).unwrap();
    let all = maths(&s);
    let lin: Vec<String> = all.iter().map(|m| to_linear(&m.nodes)).collect();
    assert_eq!(lin[0], "u=2,5\u{2009}m∕s");
    assert_eq!(lin[1], "g=−9.81\u{2009}m∕(s^2)");
    assert_eq!(lin[2], "f=1/s", "no unit over the bar: the fraction stays stacked");
    assert_eq!(lin[3], "x=3\u{2009}m∕s·4\u{2009}s=12\u{2009}m");
    let again = s.run("calc.recalculate", &json!({})).unwrap();
    assert_eq!(again["changed"], 0, "{again}");
}

/// The owner's beam, typed as in the app: with Show Steps every formula and check shows its
/// working, on its line or on lines under it; recalculating, saving and reopening keep it.
#[test]
fn a_beam_shows_its_steps_in_either_layout() {
    for layout in ["inline", "lines"] {
        let mut s = session();
        s.run("calc.steps", &json!({"value": true})).unwrap();
        s.run("calc.layout", &json!({"value": layout})).unwrap();
        for t in ["L = 4.5 m", "q = 12 kN/m", "M = q·L^2/8 =", "W = 1000 cm^3", "f_yd = 355 MPa", "σ = M/W =", "σ ≤ f_yd"] {
            s.run("calc.insert", &json!({"text": t})).unwrap();
            s.run("text.newParagraph", &json!({})).unwrap();
        }
        let r = s.run("calc.recalculate", &json!({})).unwrap();
        assert_eq!(r["errors"].as_array().map_or(0, Vec::len), 0, "{r}");
        let all = maths(&s);
        assert_eq!(all.len(), 7);
        let lin = |m: &Math| to_linear(&m.nodes).replace(char::is_whitespace, "");
        for k in [2, 5, 6] {
            let m = &all[k];
            match layout {
                "inline" => assert!(!m.stepped && !matches!(m.nodes.as_slice(), [wordcraft_doc::math::MNode::EqArr { .. }]), "{}", lin(m)),
                _ => assert!(m.stepped && matches!(m.nodes.as_slice(), [wordcraft_doc::math::MNode::EqArr { .. }]), "{}", lin(m)),
            }
        }
        let text = lin(&all[2]);
        // The unit's quotient reads inline (a linear fraction), the formula's stacked.
        assert!(text.contains("(12kN∕m)·") && text.contains("(4.5m)²") && text.trim_end_matches(')').ends_with("30.375kN·m"), "{text}");
        assert!(lin(&all[5]).contains("(30.375kN·m)"), "{}", lin(&all[5]));
        assert!(lin(&all[6]).contains("30.375MPa") && lin(&all[6]).contains('✓'), "{}", lin(&all[6]));
        // The check's units are units, on either layout.
        let mut coloured = Vec::new();
        let mut nodes = all[6].nodes.clone();
        wordcraft_doc::math_edit::each_run_mut(&mut nodes, &mut |r| {
            if r.color.is_some() {
                coloured.push(r.text.clone());
            }
        });
        assert_eq!(coloured, ["MPa", "MPa"], "{layout}");
        // Stable: recalculating, saving and reopening change nothing.
        let again = s.run("calc.recalculate", &json!({})).unwrap()["changed"].clone();
        assert_eq!(maths(&s).iter().map(lin).collect::<Vec<_>>(), all.iter().map(lin).collect::<Vec<_>>());
        assert_eq!(again, 0, "{layout}");
        let bytes = crate::io::save_bytes("beam.xmath", &s.doc).unwrap();
        let opened = crate::io::open_bytes("beam.xmath", &bytes).unwrap();
        let read: Vec<Option<String>> = regions(&opened.body).into_iter().map(|(_, t)| t).collect();
        assert_eq!(read, regions(&s.doc.body).into_iter().map(|(_, t)| t).collect::<Vec<_>>(), "{layout}");
        // A new session recalculates with its own preferences; with these, as it was.
        let mut back = Session::new(opened);
        back.prefs = s.prefs.clone();
        back.run("calc.recalculate", &json!({})).unwrap();
        assert_eq!(back.run("calc.recalculate", &json!({})).unwrap()["changed"], 0, "{layout}");
        assert_eq!(maths(&back).iter().map(lin).collect::<Vec<_>>(), all.iter().map(lin).collect::<Vec<_>>());
        // Switching the layout lays the same out the other way, and back.
        let other = if layout == "inline" { "lines" } else { "inline" };
        back.run("calc.layout", &json!({"value": other})).unwrap();
        assert_ne!(maths(&back).iter().map(lin).collect::<Vec<_>>(), all.iter().map(lin).collect::<Vec<_>>());
        back.run("calc.layout", &json!({"value": layout})).unwrap();
        assert_eq!(maths(&back).iter().map(lin).collect::<Vec<_>>(), all.iter().map(lin).collect::<Vec<_>>());
    }
}

/// The algebra of a solved equation, and a note after a result found numerically.
#[test]
fn solved_equations_show_their_algebra() {
    let mut s = session();
    s.run("calc.layout", &json!({"value": "lines"})).unwrap();
    for t in ["m = 400 kg", "F = 1 kN", "F = m·a", "k = 10", "x^3 + x = k"] {
        add(&mut s, t);
    }
    let all = maths(&s);
    let rows = |m: &Math| match m.nodes.as_slice() {
        [wordcraft_doc::math::MNode::EqArr { rows }] => rows.iter().map(|r| to_linear(r).replace(char::is_whitespace, "")).collect::<Vec<_>>(),
        _ => Vec::new(),
    };
    assert_eq!(rows(&all[2]).len(), 4, "{:?}", rows(&all[2]));
    assert!(rows(&all[2])[1].starts_with("a&=F/m"), "{:?}", rows(&all[2]));
    let last = rows(&all[4]);
    assert_eq!(last.last().map(String::as_str), Some("x&=2(numericalsolution)"), "{last:?}");
    assert_eq!(s.run("calc.recalculate", &json!({})).unwrap()["changed"], 0);
    // Inline: the note ends the line; read back, it is not part of the statement.
    s.run("calc.layout", &json!({"value": "inline"})).unwrap();
    assert_eq!(texts(&s)[4], "x^3+x=k⇒x³+x=10⇒x=2");
    assert_eq!(s.run("calc.recalculate", &json!({})).unwrap()["changed"], 0);
    let bytes = crate::io::save_bytes("n.xmath", &s.doc).unwrap();
    let opened = crate::io::open_bytes("n.xmath", &bytes).unwrap();
    assert_eq!(regions(&opened.body)[4].1.as_deref().map(|t| t.replace(char::is_whitespace, "")).as_deref(), Some("x^3+x=k⇒x³+x=10⇒x=2"));
    // The layout is a preference, given by name.
    assert!(s.run("calc.layout", &json!({"value": "sideways"})).is_err());
    assert!(s.run("calc.options", &json!({"layout": 3})).is_ok());
    assert_eq!(s.run("calc.options", &json!({"layout": "lines"})).unwrap()["layout"], "lines");
    assert_eq!(s.prefs.calc_layout, "lines");
}

#[test]
fn variables_inspect_document_and_exercise_sandboxes_with_unit_conversion() {
    let mut s = session();
    add(&mut s, "L = 2.5 m");
    s.run("exercise.insert", &json!({"title": "Trave", "questions": ["Momento"]})).unwrap();
    s.run(
        "exercise.setData",
        &json!({"exercise": 1, "data": {"items": [{"symbol": "L", "unit": "m", "values": ["4.5", "6"]}], "variants": ["A", "B"], "active": 0}}),
    )
    .unwrap();
    let out = s.run("calc.variables", &json!({"units": {"document:L": "cm", "exercise:1:L": "mm"}})).unwrap();
    let doc_vars = out["variables"].as_array().unwrap();
    assert_eq!(doc_vars.len(), 1);
    assert_eq!(doc_vars[0]["name"], "L");
    assert_eq!(doc_vars[0]["converted"], "250 cm");
    assert!(doc_vars[0]["compatibleUnits"].as_array().unwrap().iter().any(|u| u == "mm"));
    assert!(doc_vars[0]["pos"].is_object());
    let ex_list = out["exercises"].as_array().unwrap();
    assert_eq!(ex_list.len(), 1);
    assert_eq!(ex_list[0]["exercise"], 1);
    assert_eq!(ex_list[0]["variant"], "A");
    assert_eq!(ex_list[0]["variables"][0]["converted"], "4500 mm");
    assert!(ex_list[0]["variables"][0]["pos"].is_object());
    assert_eq!(s.run("view.variablesPane", &json!({})).unwrap()["value"], true);
    assert!(s.view.variables_pane);
    assert_eq!(s.run("view.variablesPane", &json!({"value": false})).unwrap()["value"], false);
    assert!(!s.view.variables_pane);
}

#[test]
fn hostile_insert_params_never_panic() {
    let mut s = session();
    for v in [json!({}), json!({"text": ""}), json!({"text": 5}), json!({"text": "(".repeat(100_000)}), json!({"text": "x := 1", "digits": u64::MAX})]
    {
        let _ = s.run("calc.insert", &v);
    }
    let _ = s.run("calc.recalculate", &json!({"digits": -1, "decimalComma": "yes"}));
    let _ = s.run("calc.variables", &json!({"digits": 0}));
}

/// Turning the ordinal column on again after the table stopped calculating reuses the one
/// it has, never adding a second.
#[test]
fn the_ordinal_column_comes_back_once() {
    let mut s = session();
    s.run("calc.insertTable", &json!({})).unwrap();
    s.run("table.calcIndex", &json!({})).unwrap();
    s.run("table.calc", &json!({"value": false})).unwrap();
    s.run("table.calcIndex", &json!({})).unwrap();
    let header = table_texts(&s).first().cloned().unwrap_or_default();
    assert_eq!(header.iter().filter(|c| *c == "i").count(), 1, "{header:?}");
    // Off for good: the column goes, once.
    s.run("table.calcIndex", &json!({"value": false})).unwrap();
    let header = table_texts(&s).first().cloned().unwrap_or_default();
    assert!(!header.iter().any(|c| c == "i"), "{header:?}");
}

#[test]
fn numeric_solution_note_follows_all_four_languages() {
    let mut s = session();
    s.run("calc.layout", &json!({"value": "lines"})).unwrap();
    add(&mut s, "x^3 + x = 10");
    for (lang, want) in
        [("en-US", "(numericalsolution)"), ("it-IT", "(soluzionenumerica)"), ("de-DE", "(numerischeLösung)"), ("fr-FR", "(solutionnumérique)")]
    {
        s.run("review.language", &json!({"lang": lang, "default": true})).unwrap();
        let all = maths(&s);
        let last = match all[0].nodes.as_slice() {
            [wordcraft_doc::math::MNode::EqArr { rows }] => rows.last().map(|r| to_linear(r).replace(char::is_whitespace, "")).unwrap_or_default(),
            _ => String::new(),
        };
        assert!(last.ends_with(want), "{lang}: got {last}");
    }
}

#[test]
fn calc_options_follow_hierarchy_and_persist_in_docx_and_xmath() {
    let mut s = session();
    // Prefs = 1 digit, Document = 2 digits, Exercise = 4 digits, Equation = 5 digits.
    s.run("calc.options", &json!({"digits": 1, "count": "decimals", "zeros": true, "scope": "prefs"})).unwrap();
    s.run("calc.options", &json!({"digits": 2, "count": "decimals", "zeros": true, "scope": "document"})).unwrap();
    add(&mut s, "a = 1/8 =");

    // Insert a problem exercise and put two equations in its solution.
    s.run("exercise.insert", &json!({})).unwrap();
    s.run("calc.options", &json!({"digits": 4, "count": "decimals", "zeros": true, "scope": "exercise", "exercise": 1})).unwrap();
    let sol = s.doc.body.iter().position(|b| b.as_para().is_some_and(|p| p.props.style.as_deref() == Some("ExercisePrompt"))).unwrap() + 1;
    s.sel = crate::Selection::caret(wordcraft_doc::Pos::new(wordcraft_doc::StoryRef::Body, wordcraft_doc::Path(vec![sol as u32]), 0));
    add(&mut s, "b = 1/8 =");
    s.run("calc.insert", &json!({"text": "c = 1/8 ="})).unwrap();
    // Caret right after `calc.insert` is adjacent to equation `c`: override at equation scope.
    s.run("calc.options", &json!({"digits": 5, "scope": "equation"})).unwrap();

    let all = texts(&s);
    assert!(all.iter().any(|t| t == "a=1/8=0.13"), "document scope 2 decimals: {all:?}");
    assert!(all.iter().any(|t| t == "b=1/8=0.1250"), "exercise scope 4 decimals: {all:?}");
    assert!(all.iter().any(|t| t == "c=1/8=0.12500"), "equation scope 5 decimals: {all:?}");

    // Save to both .docx and .xmath, then reopen in a fresh session with completely different Prefs (0 decimals).
    for ext in ["docx", "xmath"] {
        let name = format!("hierarchy.{ext}");
        let bytes = crate::io::save_bytes(&name, &s.doc).unwrap();
        let reopened_doc = crate::io::open_bytes(&name, &bytes).unwrap();
        let mut s2 = Session::new(reopened_doc);
        s2.prefs.calc_digits = 0;
        s2.prefs.calc_count = "decimals".into();
        s2.run("calc.recalculate", &json!({})).unwrap();
        let after = texts(&s2);
        assert!(after.iter().any(|t| t == "a=1/8=0.13"), "{ext}: document options persisted over prefs: {after:?}");
        assert!(after.iter().any(|t| t == "b=1/8=0.1250"), "{ext}: exercise options persisted: {after:?}");
        assert!(after.iter().any(|t| t == "c=1/8=0.12500"), "{ext}: equation options persisted: {after:?}");
    }

    // New documents inherit from Prefs at creation time.
    s.prefs.calc_digits = 3;
    s.prefs.calc_count = "decimals".into();
    s.prefs.calc_zeros = true;
    s.run("file.new", &json!({})).unwrap();
    s.prefs.calc_digits = 0;
    add(&mut s, "d = 1/8 =");
    let new_texts = texts(&s);
    assert!(new_texts.iter().any(|t| t == "d=1/8=0.125"), "new doc inherited 3 decimals from prefs at creation: {new_texts:?}");
}

/// With the result under the statement (Line by Line), an `&` inside a structure of the
/// statement — a root's degree, a matrix's cells — is read back with it: only the alignment
/// marks Strix set are taken out.
#[test]
fn steps_on_lines_keep_the_marks_inside_a_root_and_a_matrix() {
    for layout in ["inline", "lines"] {
        let mut s = session();
        s.run("calc.steps", &json!({"value": true})).unwrap();
        s.run("calc.layout", &json!({"value": layout})).unwrap();
        for t in ["V = 27", "a = 1", "x = √(3&V) =", "d = |■(a&2@3&4)| =", "y = 2·√(3&V)"] {
            add(&mut s, t);
        }
        let r = s.run("calc.recalculate", &json!({})).unwrap();
        assert_eq!(r["errors"].as_array().map_or(0, Vec::len), 0, "{layout}: {r}");
        assert_eq!(r["changed"], 0, "{layout}: stable");
        let all = texts(&s);
        assert!(all[2].starts_with("x=√(3&V)") && all[2].ends_with("=3"), "{layout}: {all:?}");
        assert!(all[3].contains("■(a&2@3&4)") && all[3].ends_with("=-2"), "{layout}: {all:?}");
        assert!(all[4].starts_with("y=2·√(3&V)") && all[4].ends_with("=6"), "{layout}: {all:?}");
        let vars = s.run("calc.variables", &json!({})).unwrap();
        let value = |n: &str| vars["variables"].as_array().unwrap().iter().find(|v| v["name"] == n).map(|v| v["si"].clone());
        assert_eq!((value("x"), value("d"), value("y")), (Some(json!(3.0)), Some(json!(-2.0)), Some(json!(6.0))), "{layout}");
    }
}

/// Cells as Equations on an ordinary table makes it calculated like the other ways do: its
/// first row is the header (a table of numbers gets one above), with the Calculated Table style.
#[test]
fn cells_as_equations_gives_an_ordinary_table_its_header() {
    let mut s = session();
    with_table(&mut s, &[&["4", "12"], &["6", "10"]]);
    s.sel = crate::Selection::caret(wordcraft_doc::Pos::new(wordcraft_doc::StoryRef::Body, wordcraft_doc::Path(vec![0, 1, 1, 0]), 0));
    s.run("table.mathCells", &json!({"value": true})).unwrap();
    assert_eq!(grid(&s), vec![vec!["", ""], vec!["4", "12"], vec!["6", "10"]]);
    let t = s.doc.body.iter().find_map(|b| if let Block::Table(t) = &**b { Some(t.clone()) } else { None }).unwrap();
    assert!(t.props.calc && t.props.calc_math && t.props.look.header_row && t.rows[0].props.header && !t.rows[1].props.header);
    assert_eq!(t.props.style, crate::cmd::table_style::table_style_id(&s, CALC_TABLE_STYLE));
    assert_eq!(s.sel.focus.path.0, vec![0, 2, 1, 0], "the caret moved down with its cell");
    // Off and on again adds no second header row.
    s.run("table.mathCells", &json!({"value": false})).unwrap();
    s.run("table.mathCells", &json!({"value": true})).unwrap();
    assert_eq!(grid(&s).len(), 3);
}

/// A cell holding something besides its text (a footnote's reference) keeps it when the
/// table's cells are shown as equations: the calculations still read its value.
#[test]
fn cells_as_equations_leave_a_cell_with_a_note_alone() {
    let mut s = session();
    with_table(&mut s, &[&["Beam", "L [m]", "D [m] = 2·L"], &["B1", "4", ""], &["B2", "6", ""]]);
    s.sel = crate::Selection::caret(wordcraft_doc::Pos::new(wordcraft_doc::StoryRef::Body, wordcraft_doc::Path(vec![0, 1, 1, 0]), 1));
    s.run("references.footnote", &json!({"text": "measured"})).unwrap();
    let notes = |s: &Session| {
        let t = s.doc.body.iter().find_map(|b| if let Block::Table(t) = &**b { Some(t.clone()) } else { None }).unwrap();
        t.rows
            .iter()
            .flat_map(|r| &r.cells)
            .flat_map(|c| &c.blocks)
            .filter_map(|b| b.as_para())
            .flat_map(|p| &p.objects)
            .filter(|o| !matches!(o, InlineObject::Equation { .. }))
            .count()
    };
    assert_eq!(notes(&s), 1);
    s.sel = crate::Selection::caret(wordcraft_doc::Pos::new(wordcraft_doc::StoryRef::Body, wordcraft_doc::Path(vec![0, 2, 0, 0]), 0));
    s.run("table.mathCells", &json!({"value": true})).unwrap();
    assert_eq!(notes(&s), 1, "the note's reference stays in its cell");
    assert_eq!(table_texts(&s)[1][2], "8", "and its value is read");
    assert_eq!(s.run("calc.recalculate", &json!({})).unwrap()["changed"], 0, "stable");
}

/// A result below a thousandth is shown with a power of ten (`3·10^-4`), which a built-up
/// equation writes `3·10^(-4)`: read back, it is still the result to refresh, so
/// recalculating changes nothing and what depends on it keeps its value.
#[test]
fn a_result_with_a_negative_power_of_ten_is_read_back() {
    assert_eq!(bare_powers_of_ten("c=a·b=3·10^(-4) m²"), "c=a·b=3·10^-4 m²");
    assert_eq!(bare_powers_of_ten("q=1.6·10^(-19)C"), "q=1.6·10^-19 C", "the unit stays out of the exponent");
    assert_eq!(bare_powers_of_ten("[1·10^(-5);2·10^(-12)]·10^(-x)+10^(4)+10^(−3)+10^(-"), "[1·10^-5;2·10^-12]·10^(-x)+10^(4)+10^(−3)+10^(-");
    for steps in [false, true] {
        let mut s = session();
        s.run("calc.steps", &json!({"value": steps})).unwrap();
        for t in ["a = 0.0001 m", "b = 3 m", "c = a·b =", "d = c·2 =", "0.0001234 =", "v = 1e-5 m/s", "v·2 =", "q = 1.6·10^-19 C", "q·2 ="] {
            add(&mut s, t);
        }
        s.run("text.newParagraph", &json!({})).unwrap();
        with_table(&mut s, &[&["x", "note"], &["0.0001", "x·3 ="]]);
        let top = s.doc.body.iter().position(|b| matches!(&**b, Block::Table(_))).unwrap() as u32;
        s.sel = crate::Selection::caret(wordcraft_doc::Pos::new(wordcraft_doc::StoryRef::Body, wordcraft_doc::Path(vec![top, 1, 0, 0]), 0));
        s.run("table.mathCells", &json!({"value": true})).unwrap();
        for pass in 0..3 {
            let r = s.run("calc.recalculate", &json!({})).unwrap();
            assert_eq!(r["errors"].as_array().map_or(0, Vec::len), 0, "steps {steps}, pass {pass}: {r}");
            assert_eq!(r["changed"], 0, "steps {steps}, pass {pass}: {:?}", texts(&s));
            let all = texts(&s);
            assert!(all[2].starts_with("c=a·b=") && all[2].ends_with("=3·10^-4m²"), "steps {steps}, pass {pass}: {all:?}");
            assert!(all[3].ends_with("=6·10^-4m²"), "steps {steps}, pass {pass}: {all:?}");
            assert_eq!(all[4], "0.0001234=1.234·10^-4", "steps {steps}, pass {pass}");
            assert!(all[6].ends_with("=2·10^-5m/s"), "steps {steps}, pass {pass}: {all:?}");
            // A value typed with a power of ten keeps its unit out of the exponent.
            assert_eq!(all[7], "q=1.6·10^-19C", "steps {steps}, pass {pass}");
            assert!(all[8].ends_with("=3.2·10^-19C") || all[8].ends_with("=3.2·10^-10nC"), "steps {steps}, pass {pass}: {all:?}");
            assert!(maths(&s).iter().any(|m| to_linear(&m.nodes).replace(char::is_whitespace, "") == "q=1.6·10^(-19)C"), "as typed");
            assert_eq!(table_texts(&s)[1][1].replace(char::is_whitespace, ""), "x·3=3·10^-4", "steps {steps}, pass {pass}");
        }
    }
}

/// A decimal separator chosen with `calc.recalculate` stays the document's, so what one
/// calculation writes the next one reads; without the choice numbers have a point.
#[test]
fn decimal_commas_chosen_stay_with_the_document() {
    let mut s = session();
    s.run("calc.steps", &json!({"value": true})).unwrap();
    add(&mut s, "a = 2.5 m");
    add(&mut s, "b = a·3 =");
    assert_eq!(texts(&s), ["a=2.5m", "b=a·3=(2.5m)·3=7.5m"]);
    assert!(!options_now(&s).decimal_comma);
    // A separator asked for is the document's from then on: the next plain recalculation
    // reads what this one wrote, and so does the document reopened.
    let r = s.run("calc.recalculate", &json!({"decimalComma": true})).unwrap();
    assert_eq!(r["errors"].as_array().map(Vec::len), Some(0), "{r}");
    let want = ["a=2.5m", "b=a·3=(2,5m)·3=7,5m"];
    assert_eq!(texts(&s), want);
    assert!(options_now(&s).decimal_comma && resolved_options(&s).decimal_comma);
    for pass in 0..2 {
        let r = s.run("calc.recalculate", &json!({})).unwrap();
        assert_eq!((r["changed"].as_u64(), r["errors"].as_array().map(Vec::len)), (Some(0), Some(0)), "pass {pass}: {r}");
        assert_eq!(texts(&s), want, "pass {pass}");
    }
    // The other options change without losing it.
    s.run("calc.options", &json!({"digits": 2, "scope": "document"})).unwrap();
    assert_eq!(texts(&s), want);
    for ext in ["docx", "xmath"] {
        let name = format!("comma.{ext}");
        let bytes = crate::io::save_bytes(&name, &s.doc).unwrap();
        let mut back = Session::new(crate::io::open_bytes(&name, &bytes).unwrap());
        let r = back.run("calc.recalculate", &json!({})).unwrap();
        assert_eq!((r["changed"].as_u64(), r["errors"].as_array().map(Vec::len)), (Some(0), Some(0)), "{ext}: {r}");
        assert_eq!(texts(&back), want, "{ext}");
    }
    // And back to the point, for good.
    s.run("calc.recalculate", &json!({"decimalComma": false})).unwrap();
    assert_eq!(texts(&s), ["a=2.5m", "b=a·3=(2.5m)·3=7.5m"]);
    assert_eq!(s.run("calc.recalculate", &json!({})).unwrap()["changed"], 0);
    // A table's cells follow, both ways.
    let mut s = session();
    with_table(&mut s, &[&["x", "y = x·3"], &["2.5", ""]]);
    s.sel = crate::Selection::caret(wordcraft_doc::Pos::new(wordcraft_doc::StoryRef::Body, wordcraft_doc::Path(vec![0, 1, 0, 0]), 0));
    s.run("table.calc", &json!({"value": true})).unwrap();
    assert_eq!(grid(&s)[1], ["2.5", "7.5"]);
    s.run("calc.recalculate", &json!({"decimalComma": true})).unwrap();
    assert_eq!(grid(&s)[1], ["2.5", "7,5"]);
    assert_eq!(s.run("calc.recalculate", &json!({})).unwrap()["changed"], 0);
    let r = s.run("calc.recalculate", &json!({"decimalComma": false})).unwrap();
    assert_eq!(r["errors"].as_array().map(Vec::len), Some(0), "{r}");
    assert_eq!(grid(&s)[1], ["2.5", "7.5"]);
}

/// Steps on lines make an inline calculation a display equation; back to Inline, it is in
/// its line of text again. An equation that was a display equation stays one.
#[test]
fn an_inline_calculation_is_inline_again_after_its_steps_leave_their_lines() {
    let displays = |s: &Session| -> Vec<bool> {
        let mut out = Vec::new();
        for b in s.doc.body.iter() {
            for o in b.as_para().map(|p| p.objects.as_slice()).unwrap_or_default() {
                if let InlineObject::Equation { display, .. } = o {
                    out.push(*display);
                }
            }
        }
        out
    };
    let mut s = session();
    s.run("calc.steps", &json!({"value": true})).unwrap();
    s.run("text.insert", &json!({"text": "With "})).unwrap();
    s.run("calc.insert", &json!({"text": "L = 4.5 m", "display": false})).unwrap();
    s.run("text.insert", &json!({"text": " the area is "})).unwrap();
    s.run("calc.insert", &json!({"text": "A = L·2 m =", "display": false})).unwrap();
    s.run("text.newParagraph", &json!({})).unwrap();
    s.run("calc.insert", &json!({"text": "B = L·3 m =", "display": true})).unwrap();
    s.run("text.newParagraph", &json!({})).unwrap();
    assert_eq!(displays(&s), [false, false, true]);
    s.run("calc.layout", &json!({"value": "lines"})).unwrap();
    assert_eq!(displays(&s), [false, true, true], "steps on lines stand on their own line");
    // The number format changed meanwhile: the mark stays with the equation.
    s.sel = crate::Selection::caret(item_positions(&s.doc.body)[1].clone());
    s.run("calc.options", &json!({"digits": 4, "scope": "equation"})).unwrap();
    assert_eq!(displays(&s), [false, true, true]);
    s.run("calc.layout", &json!({"value": "inline"})).unwrap();
    assert_eq!(displays(&s), [false, false, true], "inline again; the display equation stays one");
    assert_eq!(texts(&s)[1], "A=L·2m=(4.5m)·2m=9m²");
    assert!(maths(&s).iter().all(|m| !m.calc_opts.as_deref().unwrap_or_default().contains("wasInline")), "no mark left");
    assert_eq!(s.run("calc.recalculate", &json!({})).unwrap()["changed"], 0, "stable");
}

/// The total row turned off: a stale total in a cell that also holds a note's reference is
/// not the calculations' to take away (the note would go with it).
#[test]
fn the_total_row_turned_off_leaves_a_cell_with_a_note_alone() {
    let mut s = session();
    with_table(&mut s, &[&["Beam", "L [m]", "D [m]"], &["B1", "4", "8"], &["B2", "6", "12"], &["", "", ""]]);
    s.sel = crate::Selection::caret(wordcraft_doc::Pos::new(wordcraft_doc::StoryRef::Body, wordcraft_doc::Path(vec![0, 1, 1, 0]), 0));
    s.run("table.calc", &json!({"value": true})).unwrap();
    s.run("table.look", &json!({"totalRow": true})).unwrap();
    assert_eq!(grid(&s)[3], ["Σ", "10", "20"]);
    s.sel = crate::Selection::caret(wordcraft_doc::Pos::new(wordcraft_doc::StoryRef::Body, wordcraft_doc::Path(vec![0, 3, 1, 0]), 2));
    s.run("references.footnote", &json!({"text": "checked"})).unwrap();
    let notes = |s: &Session| {
        let t = s.doc.body.iter().find_map(|b| if let Block::Table(t) = &**b { Some(t.clone()) } else { None }).unwrap();
        t.rows.iter().flat_map(|r| &r.cells).flat_map(|c| &c.blocks).filter_map(|b| b.as_para()).flat_map(|p| &p.objects).count()
    };
    assert_eq!(notes(&s), 1);
    s.sel = crate::Selection::caret(wordcraft_doc::Pos::new(wordcraft_doc::StoryRef::Body, wordcraft_doc::Path(vec![0, 1, 1, 0]), 0));
    s.run("table.look", &json!({"totalRow": false})).unwrap();
    assert_eq!(notes(&s), 1, "the note's reference stays in its cell");
    let last = &grid(&s)[3];
    assert_eq!((last[0].as_str(), last[2].as_str()), ("", ""), "the other totals go: {last:?}");
}

/// Every reader of a calculated equation takes its statement the same way: a unit's inline
/// quotient as typed, the powers of ten as strix-calc writes them.
#[test]
fn a_calculations_statement_is_read_the_same_everywhere() {
    let mut s = session();
    s.run("calc.steps", &json!({"value": true})).unwrap();
    for t in ["q = 12 kN/m", "a = 0.0001 m", "b = 3 m", "c = a·b ="] {
        add(&mut s, t);
    }
    let read: Vec<String> = s
        .doc
        .body
        .iter()
        .filter_map(|b| b.as_para())
        .flat_map(|p| &p.objects)
        .filter_map(|o| if let InlineObject::Equation { linear, math, .. } = o { Some(calc_text(linear, math)) } else { None })
        .map(|t| t.replace(char::is_whitespace, ""))
        .collect();
    assert_eq!(read, texts(&s));
    assert_eq!(read[0], "q=12kN/m");
    assert!(read[3].ends_with("=3·10^-4m²"), "{read:?}");
}

/// Only top-level tables of the body are calculated (docs/calc.md): on a table inside
/// another table the calculated-table commands refuse and are greyed out, instead of giving
/// it a header and a style and never calculating it.
#[test]
fn a_nested_table_is_never_made_calculated() {
    let mut s = session();
    s.run("insert.table", &json!({"rows": 2, "cols": 2})).unwrap();
    s.sel = crate::Selection::caret(wordcraft_doc::Pos::new(wordcraft_doc::StoryRef::Body, wordcraft_doc::Path(vec![0, 0, 0, 0]), 0));
    s.run("insert.table", &json!({"rows": 3, "cols": 2})).unwrap();
    let inner = |s: &Session| {
        let Block::Table(outer) = &*s.doc.body[0] else { panic!("no table") };
        outer.rows[0].cells[0].blocks.iter().find_map(|b| if let Block::Table(t) = &**b { Some(t.clone()) } else { None }).unwrap()
    };
    let at = s.doc.body[0].as_table().unwrap().rows[0].cells[0].blocks.iter().position(|b| matches!(&**b, Block::Table(_))).unwrap() as u32;
    s.sel = crate::Selection::caret(wordcraft_doc::Pos::new(wordcraft_doc::StoryRef::Body, wordcraft_doc::Path(vec![0, 0, 0, at, 1, 0, 0]), 0));
    let before = inner(&s);
    for (id, params) in [
        ("table.calc", json!({"value": true})),
        ("table.calc", json!({})),
        ("table.calcNames", json!({"value": "columnRow"})),
        ("table.mathCells", json!({"value": true})),
        ("table.calcIndex", json!({"value": true})),
        ("table.calcTotal", json!({"value": true})),
        ("calc.insertTable", json!({})),
    ] {
        let r = s.run(id, &params);
        assert!(matches!(r, Err(CmdError::Disabled(_))), "{id}: {r:?}");
        assert!(s.why_disabled(id).is_some(), "{id} is greyed out");
        assert_eq!(inner(&s), before, "{id} leaves the table as it was");
    }
    assert!(s.doc.styles.styles.iter().all(|st| st.name != CALC_TABLE_STYLE), "no style added");
    // The table around it is calculated as ever.
    s.sel = crate::Selection::caret(wordcraft_doc::Pos::new(wordcraft_doc::StoryRef::Body, wordcraft_doc::Path(vec![0, 1, 1, 0]), 0));
    assert!(s.why_disabled("table.calc").is_none());
    let r = s.run("table.calc", &json!({"value": true})).unwrap();
    assert_eq!((r["calc"].as_bool(), r["recalculated"]["tables"].as_u64()), (Some(true), Some(1)), "{r}");
    // A header or a footer's table is not calculated either.
    let mut s = session();
    s.run("insert.editHeader", &json!({"page": 0})).unwrap();
    s.run("insert.table", &json!({"rows": 2, "cols": 2})).unwrap();
    assert_ne!(s.sel.focus.story, wordcraft_doc::StoryRef::Body);
    assert!(s.sel.focus.path.cell().is_some());
    let r = s.run("table.calc", &json!({"value": true}));
    assert!(matches!(r, Err(CmdError::Disabled(_))), "{r:?}");
    assert!(s.why_disabled("table.calc").is_some());
    // Nor is one inserted there, the caret outside any table: said before it is asked for.
    let mut s = session();
    s.run("insert.editHeader", &json!({"page": 0})).unwrap();
    assert!(s.sel.focus.path.cell().is_none());
    assert_eq!(s.why_disabled("calc.insertTable"), Some(NOT_BODY));
    let r = s.run("calc.insertTable", &json!({}));
    assert!(matches!(r, Err(CmdError::Disabled(_))), "{r:?}");
}
