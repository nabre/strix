//! Tests of the CAD drawing editor.

use super::commands::parse_dash;
use super::input::{AID_BUTTONS, SNAP_BUTTONS, snap_on};
use super::paint::{clip_segment, galley_baseline, stroke_px, text_job};
use super::ribbon::{EXPLODE, layer_shown};
use super::*;

fn app_with_drawing() -> WordApp {
    let mut app = WordApp::new(wordcraft_engine::Session::new(wordcraft_doc::Document::new()), crate::Services::default());
    app.session.run("document.setText", &json!({"text": ""})).unwrap();
    app.session.run("insert.cad", &json!({})).unwrap();
    app
}

fn entities(app: &WordApp) -> usize {
    app.cad.as_ref().map_or(0, |e| e.drawing.entities.len())
}

/// Lines show their paper width at the zoom (a 0.5 mm line at 4 points a mm is 2 points,
/// twice a 0.25 mm one), a hairline at the thinnest, never NaN.
#[test]
fn lines_show_their_width_on_paper() {
    assert_eq!(stroke_px(0.5, 4.0), 2.0);
    assert_eq!(stroke_px(0.25, 4.0), 1.0);
    assert_eq!(stroke_px(0.13, 1.0), 0.5);
    assert_eq!(stroke_px(f64::NAN, 4.0), 0.5);
    assert_eq!(stroke_px(2.0, 1e9), 200.0);
}

#[test]
fn drawing_in_the_editor_is_saved_and_undone_in_the_document() {
    let mut app = app_with_drawing();
    app.run("ui.cadEdit", json!({})).unwrap();
    assert_eq!(entities(&app), 3, "the starter drawing");
    app.run("ui.cadTool", json!({"tool": "line"})).unwrap();
    // Two points make a line; the line chains on from its end.
    let ed = app.cad.as_mut().unwrap();
    assert!(feed(ed, Pt::new(0.0, 0.0), None).is_none());
    let d = feed(ed, Pt::new(50.0, 20.0), None).expect("a line");
    assert_eq!(ed.points, [Pt::new(50.0, 20.0)]);
    commit(&mut app, &d);
    assert_eq!(entities(&app), 4);
    let saved = wordcraft_engine::cmd::cad::edited(&app.session).map(|(_, d, _, _)| d.entities.len());
    assert_eq!(saved, Some(4), "stored in the document");
    // Undo in the document; the editor reads the drawing back.
    app.run("edit.undo", json!({})).unwrap();
    reload(&mut app);
    assert_eq!(entities(&app), 3);
    // Select, move by typed points, delete.
    app.run("ui.cadTool", json!({"tool": "move"})).unwrap();
    let ed = app.cad.as_mut().unwrap();
    ed.selection = vec![0];
    assert!(feed(ed, Pt::new(0.0, 0.0), None).is_none());
    let moved = feed(ed, strix_cad::parse_point("@10,0", Some(Pt::new(0.0, 0.0)), None).unwrap(), None).expect("moved");
    commit(&mut app, &moved);
    app.run("ui.cadDelete", json!({})).unwrap();
    assert_eq!(entities(&app), 2);
    app.run("ui.cadClose", json!({})).unwrap();
    assert!(app.cad.is_none());
}

#[test]
fn rectangles_circles_and_dimensions() {
    let mut app = app_with_drawing();
    app.run("ui.cadEdit", json!({})).unwrap();
    let ed = app.cad.as_mut().unwrap();
    ed.tool = Tool::Rect;
    feed(ed, Pt::new(0.0, 0.0), None);
    let d = feed(ed, Pt::new(30.0, 10.0), None).unwrap();
    assert!(matches!(&d.entities.last().unwrap().kind, Kind::Polyline { pts, closed: true, .. } if pts.len() == 4));
    ed.tool = Tool::Circle(CircleMode::Radius);
    feed(ed, Pt::new(5.0, 5.0), None);
    let d = feed(ed, Pt::new(8.0, 9.0), None).unwrap();
    assert!(matches!(&d.entities.last().unwrap().kind, Kind::Circle { r, .. } if (r.value - 5.0).abs() < 1e-9));
    ed.tool = Tool::Dim(Orient::Horizontal);
    feed(ed, Pt::new(0.0, 0.0), None);
    feed(ed, Pt::new(30.0, 0.0), None);
    let d = feed(ed, Pt::new(15.0, 12.0), None).unwrap();
    assert!(matches!(&d.entities.last().unwrap().kind, Kind::Dim { offset, .. } if *offset > 0.0));
    // Move without a selection asks for objects first.
    ed.selection.clear();
    ed.set_tool(Tool::Move);
    assert!(ed.picking && ed.selecting());
}

/// A dimension line or an angle's arc placed with a click goes on paper (annotative) by
/// default, in the drawing (scaled) with the style's Scaled distances.
#[test]
fn placed_distances_follow_the_style() {
    let mut app = app_with_drawing();
    app.run("ui.cadEdit", json!({})).unwrap();
    let place = |app: &mut WordApp| {
        let ed = app.cad.as_mut().unwrap();
        ed.set_tool(Tool::Dim(Orient::Horizontal));
        feed(ed, Pt::new(0.0, 0.0), None);
        feed(ed, Pt::new(30.0, 0.0), None);
        let dim = feed(ed, Pt::new(15.0, 12.0), None).unwrap().entities.last().unwrap().kind.clone();
        ed.set_tool(Tool::DimAngle);
        for p in [Pt::new(0.0, 0.0), Pt::new(10.0, 0.0), Pt::new(0.0, 10.0)] {
            feed(ed, p, None);
        }
        let angle = feed(ed, Pt::new(4.0, 4.0), None).unwrap().entities.last().unwrap().kind.clone();
        (dim, angle)
    };
    let (dim, angle) = place(&mut app);
    assert!(matches!(dim, Kind::Dim { offset, offset_units, .. } if offset > 0.0 && offset_units == 0.0), "{dim:?}");
    assert!(matches!(angle, Kind::Angle { r, r_paper, .. } if r == 0.0 && r_paper > 0.0), "{angle:?}");
    assert_eq!(app.run("ui.cadDimStyle", json!({"scaled": true})).unwrap()["scaled"], json!(true));
    let (dim, angle) = place(&mut app);
    assert!(matches!(dim, Kind::Dim { offset, offset_units, .. } if offset == 0.0 && (offset_units - 12.0).abs() < 1e-9), "{dim:?}");
    assert!(matches!(angle, Kind::Angle { r, r_paper, .. } if (r - 32f64.sqrt()).abs() < 1e-9 && r_paper == 0.0), "{angle:?}");
}

/// The input unit: lengths typed for Offset, Fillet and Chamfer are read in it (or in their
/// own unit), saved with the drawing; a factor or an angle is not a length.
#[test]
fn typed_lengths_in_the_input_unit() {
    let mut app = app_with_drawing();
    app.run("ui.cadEdit", json!({})).unwrap();
    assert_eq!(app.cad.as_ref().unwrap().drawing.unit, strix_cad::Unit::Mm);
    assert_eq!(app.run("ui.cadInputUnit", json!({"unit": "m"})).unwrap(), json!({"input": "m"}));
    let ed = app.cad.as_mut().unwrap();
    assert_eq!(ed.drawing.input, Some(strix_cad::Unit::M));
    ed.set_tool(Tool::Offset);
    assert!(typed_value(ed, "0.5").is_some());
    assert!((ed.offset_dist - 500.0).abs() < 1e-9, "{}", ed.offset_dist);
    assert!(typed_value(ed, "25cm").is_some());
    assert!((ed.offset_dist - 250.0).abs() < 1e-9, "its own unit wins");
    ed.set_tool(Tool::Fillet);
    assert!(typed_value(ed, "0,1").is_some());
    assert!((ed.fillet_radius - 100.0).abs() < 1e-9, "a decimal comma");
    // A rotation is an angle, not a length.
    ed.selection = vec![0];
    ed.set_tool(Tool::Rotate);
    ed.points = vec![Pt::new(0.0, 0.0)];
    assert!(typed_value(ed, "90").is_some_and(|d| d.is_some()));
    // The properties too: shown and typed in the input unit, stored in mm.
    let ed = app.cad.as_mut().unwrap();
    ed.points.clear();
    ed.set_tool(Tool::Select);
    let mut d = ed.drawing.clone();
    d.entities.push(strix_cad::Entity::new(strix_cad::Kind::Line { a: strix_cad::P::new(0.0, 0.0), b: strix_cad::P::new(10.0, 0.0) }));
    let last = d.entities.len() - 1;
    commit(&mut app, &d);
    app.cad.as_mut().unwrap().selection = vec![last];
    app.run("ui.cadProps", json!({"field": "ax", "value": "1.5"})).unwrap();
    let fields = app.run("ui.cadProps", json!({})).unwrap();
    let ax = fields["fields"].as_array().unwrap().iter().find(|f| f["field"] == "ax").unwrap();
    assert_eq!(ax["value"], json!("1.5"), "{fields}");
    let d = &app.cad.as_ref().unwrap().drawing;
    assert_eq!(d.fields(last, 0).into_iter().find(|f| f.key == "ax").unwrap().text, "1500");
    assert!(app.run("ui.cadInputUnit", json!({"unit": "inch"})).is_err());
    app.run("ui.cadInputUnit", json!({"unit": "drawing"})).unwrap();
    assert_eq!(app.cad.as_ref().unwrap().drawing.input, None);
}

/// The level tool places a mark per click, each like the last one (datum, side, way up).
#[test]
fn level_marks_click_by_click() {
    let mut app = app_with_drawing();
    app.run("ui.cadEdit", json!({})).unwrap();
    app.run("ui.cadTool", json!({"tool": "quotaLivello"})).unwrap();
    let ed = app.cad.as_mut().unwrap();
    assert_eq!(ed.tool, Tool::Level);
    let d = feed(ed, Pt::new(0.0, 3000.0), None).expect("a level mark");
    commit(&mut app, &d);
    let mut d = app.cad.as_ref().unwrap().drawing.clone();
    let i = d.entities.len() - 1;
    d.set_field(i, 0, "datum", "500").unwrap();
    d.set_field(i, 0, "flip", "true").unwrap();
    commit(&mut app, &d);
    let ed = app.cad.as_mut().unwrap();
    let d = feed(ed, Pt::new(10.0, 0.0), None).expect("a second level mark");
    assert!(matches!(&d.entities.last().unwrap().kind, Kind::Level { datum, flip: true, left: false, .. } if datum.value == 500.0));
    assert_eq!(ed.tool, Tool::Level, "the command goes on");
    // Flip works on the selected annotations, one undo step; nothing to flip is an error.
    let d = feed(ed, Pt::new(20.0, 0.0), None).unwrap();
    commit(&mut app, &d);
    let ed = app.cad.as_mut().unwrap();
    let last = ed.drawing.entities.len() - 1;
    ed.selection = vec![last];
    assert_eq!(app.run("ui.cadFlip", json!({})).unwrap(), json!({"flipped": 1}));
    assert!(matches!(app.cad.as_ref().unwrap().drawing.entities[last].kind, Kind::Level { flip: false, .. }));
    app.cad.as_mut().unwrap().selection.clear();
    assert!(app.run("ui.cadFlip", json!({})).is_err());
}

/// Continue and Baseline go on from the newest linear dimension (or the one selected), one
/// dimension per click, each the base of the next; with none to go on from they say so.
#[test]
fn continue_and_baseline_dimensions_chain_click_by_click() {
    let mut app = app_with_drawing();
    app.run("ui.cadEdit", json!({})).unwrap();
    let dims = |app: &WordApp| app.cad.as_ref().unwrap().drawing.entities.iter().filter(|e| matches!(e.kind, Kind::Dim { .. })).count();
    // Without a linear dimension there is nothing to go on from.
    let mut d = app.cad.as_ref().unwrap().drawing.clone();
    d.entities.retain(|e| !matches!(e.kind, Kind::Dim { .. }));
    commit(&mut app, &d);
    app.run("ui.cadTool", json!({"tool": "dco"})).unwrap();
    let ed = app.cad.as_mut().unwrap();
    assert_eq!(ed.tool, Tool::DimContinue);
    assert!(!ed.message.is_empty() && feed(ed, Pt::new(1.0, 1.0), None).is_none());
    // A horizontal dimension, then two continued ones and a baseline one.
    ed.set_tool(Tool::Dim(Orient::Horizontal));
    feed(ed, Pt::new(0.0, 0.0), None);
    feed(ed, Pt::new(30.0, 0.0), None);
    let d = feed(ed, Pt::new(15.0, 12.0), None).unwrap();
    commit(&mut app, &d);
    app.run("ui.cadTool", json!({"tool": "dimContinue"})).unwrap();
    let ed = app.cad.as_mut().unwrap();
    // It asks for the dimension first: a click away from one picks nothing, a click on its
    // line near the second point picks it and that end.
    assert_eq!(ed.chain_base, None);
    assert!(ed.prompt().contains("pick the dimension"), "{}", ed.prompt());
    assert!(feed(ed, Pt::new(15.0, 60.0), None).is_none());
    assert_eq!(ed.chain_base, None);
    let base = ed.drawing.last_linear_dim();
    assert!(feed(ed, Pt::new(28.0, 12.0), None).is_none());
    assert_eq!((ed.chain_base, ed.chain_first), (base, false));
    for x in [50.0, 80.0] {
        let ed = app.cad.as_mut().unwrap();
        let d = feed(ed, Pt::new(x, -4.0), None).expect("a continued dimension");
        commit(&mut app, &d);
    }
    assert_eq!(dims(&app), 3);
    let ed = app.cad.as_ref().unwrap();
    let ends: Vec<(f64, f64)> =
        ed.drawing.entities.iter().filter_map(|e| if let Kind::Dim { a, b, .. } = &e.kind { Some((a.0.value, b.0.value)) } else { None }).collect();
    assert_eq!(ends, vec![(0.0, 30.0), (30.0, 50.0), (50.0, 80.0)], "each from the last one's end");
    // Baseline from the first dimension, selected.
    let first = ed.drawing.entities.iter().position(|e| matches!(e.kind, Kind::Dim { .. })).unwrap();
    app.cad.as_mut().unwrap().selection = vec![first];
    app.run("ui.cadTool", json!({"tool": "quotaBase"})).unwrap();
    let ed = app.cad.as_mut().unwrap();
    assert_eq!(ed.chain_base, Some(first));
    let d = feed(ed, Pt::new(80.0, 0.0), None).expect("a baseline dimension");
    assert!(matches!(&d.entities.last().unwrap().kind, Kind::Dim { a, b, .. } if a.0.value == 0.0 && b.0.value == 80.0));
    commit(&mut app, &d);
    assert_eq!(dims(&app), 4);
    // Picked near its first point, a dimension is continued from there; Enter instead of a
    // pick goes on from the newest.
    app.cad.as_mut().unwrap().selection.clear();
    app.run("ui.cadTool", json!({"tool": "dimContinue"})).unwrap();
    let ed = app.cad.as_mut().unwrap();
    feed(ed, Pt::new(2.0, 12.0), None);
    assert_eq!((ed.chain_base, ed.chain_first), (Some(first), true));
    let d = feed(ed, Pt::new(-20.0, 0.0), None).expect("continued to the left");
    assert!(matches!(&d.entities.last().unwrap().kind, Kind::Dim { a, b, .. } if a.0.value == 0.0 && b.0.value == -20.0));
    ed.set_tool(Tool::DimBaseline);
    assert!(ed.enter().is_none());
    assert_eq!((ed.chain_base, ed.chain_first), (ed.drawing.last_linear_dim(), true));
}

#[test]
fn selection_adds_removes_cycles_and_undoes_like_autocad() {
    let mut app = app_with_drawing();
    app.run("ui.cadEdit", json!({})).unwrap();
    let ed = app.cad.as_mut().unwrap();
    let n = ed.drawing.entities.len();
    // Two lines on top of each other.
    let mut d = ed.drawing.clone();
    d.add(Entity::new(Kind::Line { a: P::new(-100.0, -100.0), b: P::new(-50.0, -100.0) })).unwrap();
    d.add(Entity::new(Kind::Line { a: P::new(-100.0, -100.0), b: P::new(-50.0, -100.0) })).unwrap();
    commit(&mut app, &d);
    let ed = app.cad.as_mut().unwrap();
    let at = Pt::new(-75.0, -100.0);
    let screen = pos2(10.0, 10.0);
    // A click adds the topmost; a second click in the same place swaps it for the one under.
    assert!(ed.click_select(at, screen, 1.0, false));
    assert_eq!(ed.selection, [n + 1]);
    assert!(ed.click_select(at, screen, 1.0, false));
    assert_eq!(ed.selection, [n]);
    // Elsewhere, a click adds; Shift (remove) takes it out.
    ed.last_click = None;
    assert!(ed.click_select(at, pos2(50.0, 50.0), 1.0, false));
    assert_eq!(ed.selection.len(), 2);
    assert!(ed.click_select(at, pos2(90.0, 90.0), 1.0, true));
    assert_eq!(ed.selection.len(), 1);
    // Empty space: no pick.
    assert!(!ed.click_select(Pt::new(1e6, 1e6), screen, 1.0, false));
    // U undoes the steps; All, Previous, Remove/Add.
    ed.run_option(SelectOption::Undo);
    assert_eq!(ed.selection.len(), 2);
    ed.run_option(SelectOption::All);
    assert_eq!(ed.selection.len(), n + 2);
    ed.set_tool(Tool::Move);
    assert!(!ed.picking, "noun-verb: the selection is taken");
    assert_eq!(ed.previous.len(), n + 2);
    ed.set_tool(Tool::Select);
    ed.clear_selection();
    ed.run_option(SelectOption::Previous);
    assert_eq!(ed.selection.len(), n + 2);
    ed.run_option(SelectOption::Remove);
    assert!(ed.remove_mode);
    // A fence across both overlapping lines, then a polygon with too few points.
    ed.clear_selection();
    ed.remove_mode = false;
    ed.run_option(SelectOption::Fence);
    if let Some((_, pts)) = ed.poly.as_mut() {
        pts.extend([Pt::new(-75.0, -90.0), Pt::new(-75.0, -110.0)]);
    }
    assert!(ed.enter().is_none());
    assert_eq!(ed.selection, [n, n + 1]);
    ed.clear_selection();
    ed.run_option(SelectOption::CPolygon);
    if let Some((_, pts)) = ed.poly.as_mut() {
        pts.push(Pt::new(0.0, 0.0));
    }
    ed.enter();
    assert!(!ed.message.is_empty(), "a polygon needs three points");
    // Esc: the selection last, after commands and modes.
    ed.run_option(SelectOption::All);
    ed.set_tool(Tool::Line);
    assert!(ed.escape().is_none());
    assert_eq!(ed.tool, Tool::Select);
    assert!(!ed.selection.is_empty());
    ed.escape();
    assert!(ed.selection.is_empty());
    // Enter at the idle prompt repeats the last command.
    ed.enter();
    assert_eq!(ed.tool, Tool::Line);
}

#[test]
fn menu_actions_order_layers_strokes_and_properties() {
    let mut app = app_with_drawing();
    app.run("ui.cadEdit", json!({})).unwrap();
    app.run("ui.cadSelect", json!({"ids": ["e1"]})).unwrap();
    // Draw order: the selection follows the object.
    apply(&mut app, Act::Order(Order::Front));
    let ed = app.cad.as_ref().unwrap();
    let last = ed.drawing.entities.len() - 1;
    assert_eq!(ed.drawing.entities[last].id, "e1");
    assert_eq!(ed.selection, [last]);
    // Layers: move the selection to a new one; the current layer takes new objects.
    app.run("ui.cadLayer", json!({"layer": "Axes"})).unwrap();
    assert_eq!(app.cad.as_ref().unwrap().drawing.entities[last].layer, "Axes");
    // The ribbon's layer box: the selection's layer, blank across several, else the current.
    let ed = app.cad.as_mut().unwrap();
    assert_eq!(layer_shown(ed), "Axes");
    ed.selection = (0..ed.drawing.entities.len()).collect();
    assert!(ed.drawing.entities.iter().any(|e| e.layer != "Axes"));
    assert_eq!(layer_shown(ed), "");
    ed.selection.clear();
    assert_eq!(layer_shown(ed), ed.current_layer);
    ed.selection = vec![last];
    app.run("ui.cadCurrentLayer", json!({"layer": "Hidden lines"})).unwrap();
    let ed = app.cad.as_mut().unwrap();
    ed.tool = Tool::Point;
    let d = feed(ed, Pt::new(1.0, 1.0), None).unwrap();
    assert_eq!(d.entities.last().unwrap().layer, "Hidden lines");
    ed.tool = Tool::Select;
    // Stroke of the selection.
    app.run("ui.cadStroke", json!({"color": "#ff0000", "width": 0.5, "dash": "dashed"})).unwrap();
    let ed = app.cad.as_ref().unwrap();
    assert_eq!(ed.drawing.effective_stroke(last), Some(([255, 0, 0], 0.5, Dash::Dashed)));
    app.run("ui.cadStroke", json!({"color": "byLayer"})).unwrap();
    assert_eq!(app.cad.as_ref().unwrap().drawing.entities[last].stroke.color, None);
    assert!(app.run("ui.cadStroke", json!({"color": "red"})).is_err());
    // Properties: read the fields, set one (one undo step).
    let fields = app.run("ui.cadProps", json!({})).unwrap();
    assert!(fields["fields"].as_array().is_some_and(|f| !f.is_empty()), "{fields}");
    let key = fields["fields"][0]["field"].as_str().unwrap().to_string();
    app.run("ui.cadProps", json!({"field": key, "value": 12.5})).unwrap();
    let shown = app.run("ui.cadProps", json!({})).unwrap();
    assert_eq!(shown["fields"][0]["value"], "12.5");
    assert!(app.run("ui.cadProps", json!({"field": "nope", "value": 1})).is_err());
    // Select Similar, Deselect, snap for the next point.
    apply(&mut app, Act::Similar);
    apply(&mut app, Act::Deselect);
    assert!(app.cad.as_ref().unwrap().selection.is_empty());
    assert!(app.run("ui.cadProps", json!({})).is_err(), "one object");
    app.run("ui.cadSnapOnce", json!({"snap": "mid"})).unwrap();
    assert_eq!(app.cad.as_ref().unwrap().snap_once, Some(Some(SnapKind::Mid)));
    assert!(app.run("ui.cadSnapOnce", json!({"snap": "x"})).is_err());
    assert!(app.run("ui.cadOrder", json!({"order": "up"})).is_err());
    app.run("ui.cadToggle", json!({"what": "props"})).unwrap();
    assert!(!app.cad.as_ref().unwrap().panel);
    // Delete all.
    app.run("ui.cadSelect", json!({"all": true})).unwrap();
    apply(&mut app, Act::Delete);
    let ed = app.cad.as_ref().unwrap();
    assert!(ed.drawing.entities.is_empty());
    assert!(ed.selection.is_empty());
}

#[test]
fn hostile_cad_params_never_panic() {
    let mut app = app_with_drawing();
    app.run("ui.cadEdit", json!({})).unwrap();
    let junk = [
        json!(null),
        json!({}),
        json!({"layer": ""}),
        json!({"layer": "x".repeat(500)}),
        json!({"field": 1, "value": [1]}),
        json!({"vertex": u64::MAX, "field": "vx", "value": "1"}),
        json!({"color": "#zzzzzz", "width": "x", "dash": 3}),
        json!({"option": "zz"}),
        json!({"ids": "e1"}),
        json!({"order": 7}),
        json!({"snap": null}),
        json!({"kind": "dim", "new": "x".repeat(500)}),
        json!({"kind": "text", "rename": "Standard", "to": ""}),
        json!({"kind": "dim", "delete": 5}),
        json!({"style": "nope", "markEnd": 4, "markWidth": f64::MAX, "textStyle": "?"}),
        json!({"unit": "furlong", "convert": "maybe"}),
        json!({"font": [1], "height": -1e300}),
        json!({"dx": f64::MAX, "dy": -f64::MAX}),
        json!({"dx": "1", "dy": null, "reset": 3}),
        json!({"scale": "1:-0", "auto": "x", "max": [1]}),
        json!({"scale": 1e308}),
        json!({"which": 7}),
        json!({"strips": "yes"}),
        json!({"source": -1, "dx": f64::MAX, "fade": "x", "print": 3}),
        json!({"source": "self", "remove": "yes"}),
        json!({"levelText": f64::MAX, "levelMark": -1, "showUnit": 2, "levelUnit": "y"}),
    ];
    for id in [
        "ui.cadTextShift",
        "ui.cadUnderlay",
        "ui.cadInherit",
        "ui.cadName",
        "ui.cadFlip",
        "ui.cadScale",
        "ui.cadStyleDialog",
        "ui.cadDimStyle",
        "ui.cadTextStyle",
        "ui.cadStyles",
        "ui.cadUnit",
        "ui.cadLayer",
        "ui.cadCurrentLayer",
        "ui.cadStroke",
        "ui.cadProps",
        "ui.cadSelect",
        "ui.cadOrder",
        "ui.cadSnapOnce",
        "ui.cadToggle",
        "ui.cadTool",
    ] {
        for p in &junk {
            let _ = app.run(id, p.clone());
        }
        app.run("ui.cadSelect", json!({"all": true})).unwrap();
        for p in &junk {
            let _ = app.run(id, p.clone());
        }
    }
    assert!(app.cad.is_some());
}

#[test]
fn frame_snaps_and_padding_are_editor_commands() {
    let mut app = app_with_drawing();
    app.run("ui.cadEdit", json!({})).unwrap();
    // The frame is shown by default; the toggle hides it.
    assert!(app.cad.as_ref().unwrap().frame, "the frame is on by default");
    app.run("ui.cadToggle", json!({"what": "frame"})).unwrap();
    app.run("ui.cadToggle", json!({"what": "snap.quadrant"})).unwrap();
    let ed = app.cad.as_ref().unwrap();
    assert!(!ed.frame && !ed.snaps.quadrant, "Quadrant is on by default; the toggle turns it off");
    assert!(app.run("ui.cadToggle", json!({"what": "nope"})).is_err());
    // The padding is the drawing's: stored in the document, one undo step.
    let before = app.cad.as_ref().unwrap().rendered.size;
    app.run("ui.cadPadding", json!({"value": 10})).unwrap();
    let ed = app.cad.as_ref().unwrap();
    assert_eq!(ed.drawing.padding, strix_cad::Padding::all(10.0));
    assert!((ed.rendered.size.0 - before.0 - 16.0).abs() < 1e-6, "{:?} {before:?}", ed.rendered.size);
    app.run("ui.cadPadding", json!({"value": [1, 2, 3, 4]})).unwrap();
    assert_eq!(app.cad.as_ref().unwrap().drawing.padding.left, 4.0);
    assert!(app.run("ui.cadPadding", json!({"value": "x"})).is_err());
    app.run("ui.cadPadding", json!({"value": 1e9})).unwrap();
    assert_eq!(app.cad.as_ref().unwrap().drawing.padding.top, strix_cad::MAX_PADDING);
    app.run("edit.undo", json!({})).unwrap();
    reload(&mut app);
    assert_eq!(app.cad.as_ref().unwrap().drawing.padding.left, 4.0);
}

/// The Circle ways and the tangent line, through the same steps as clicks.
#[test]
fn circle_ways_and_the_tangent_line() {
    let mut app = app_with_drawing();
    app.run("ui.cadEdit", json!({})).unwrap();
    let radius = |d: &Drawing| match &d.entities.last().unwrap().kind {
        Kind::Circle { c, r } => (c.pt(), r.value),
        k => panic!("{k:?}"),
    };
    let ed = app.cad.as_mut().unwrap();
    ed.set_tool(Tool::parse("3p").unwrap());
    feed(ed, Pt::new(200.0, 0.0), None);
    feed(ed, Pt::new(210.0, 10.0), None);
    let d = feed(ed, Pt::new(220.0, 0.0), None).expect("three points");
    let (c, r) = radius(&d);
    assert!((c.x - 210.0).abs() < 1e-9 && c.y.abs() < 1e-9 && (r - 10.0).abs() < 1e-9);
    ed.drawing = d;
    // Two circles side by side, then the line over their tops.
    ed.set_tool(Tool::parse("2p").unwrap());
    feed(ed, Pt::new(240.0, 0.0), None);
    ed.drawing = feed(ed, Pt::new(260.0, 0.0), None).expect("two points");
    ed.set_tool(Tool::LineTan);
    feed(ed, Pt::new(210.0, 10.0), None);
    let d = feed(ed, Pt::new(250.0, 10.0), None).expect("tangent line");
    let Kind::Line { a, b } = &d.entities.last().unwrap().kind else { panic!() };
    assert!((a.1.value - 10.0).abs() < 1e-9 && (b.1.value - 10.0).abs() < 1e-9, "{a:?} {b:?}");
    // Tan, tan, radius: a typed radius is the third input.
    ed.drawing = d;
    ed.set_tool(Tool::parse("ttr").unwrap());
    feed(ed, Pt::new(210.0, -10.0), None);
    feed(ed, Pt::new(250.0, -10.0), None);
    assert!(takes_size(ed));
    let d = feed(ed, Pt::new(250.0 + 30.0, -10.0), None).expect("ttr");
    assert!((radius(&d).1 - 30.0).abs() < 1e-9);
    // Nothing to touch: a message, no circle.
    ed.drawing = Drawing::default();
    ed.set_tool(Tool::parse("ttt").unwrap());
    for p in [Pt::new(0.0, 0.0), Pt::new(1.0, 0.0)] {
        feed(ed, p, None);
    }
    assert!(feed(ed, Pt::new(0.0, 1.0), None).is_none() && !ed.message.is_empty());
}

/// Every Circle way has a `ui.cadTool` name that reads back as it, its own icon and a menu
/// name and tooltip of its own.
#[test]
fn circle_ways_name_themselves() {
    let mut seen = std::collections::HashSet::new();
    for m in CircleMode::ALL {
        assert_eq!(Tool::parse(m.tool_param()), Some(Tool::Circle(m)), "{m:?}");
        assert!(seen.insert(m.icon()) && seen.insert(m.label()) && seen.insert(m.tip()), "{m:?}");
        assert!(m.tip().starts_with("Circle: "));
    }
}

/// The Circle button's top part starts the way chosen last: picking a way (the menu runs
/// `ui.cadTool`, as a command does) makes it the remembered one, typed ways too; other tools
/// leave it; closing and opening the editor keeps it.
#[test]
fn the_circle_button_remembers_the_way_chosen_last() {
    let mut app = app_with_drawing();
    app.run("ui.cadEdit", json!({})).unwrap();
    assert_eq!(app.cad.as_ref().unwrap().circle_mode, CircleMode::Radius, "centre and radius at first");
    let r = app.run("ui.cadTool", json!({"tool": "circle3p"})).unwrap();
    assert_eq!(r["circle"], "circle3p");
    let ed = app.cad.as_ref().unwrap();
    assert_eq!((ed.tool, ed.circle_mode), (Tool::Circle(CircleMode::ThreePoints), CircleMode::ThreePoints));
    // Another tool leaves the way as it was.
    let r = app.run("ui.cadTool", json!({"tool": "line"})).unwrap();
    assert_eq!(r["circle"], "circle3p");
    // The top part runs the remembered way's name.
    let top = app.cad.as_ref().unwrap().circle_mode.tool_param();
    app.run("ui.cadTool", json!({"tool": top})).unwrap();
    assert_eq!(app.cad.as_ref().unwrap().tool, Tool::Circle(CircleMode::ThreePoints));
    // A way typed on the command line is chosen too.
    let ed = app.cad.as_mut().unwrap();
    ed.set_tool(Tool::Select);
    ed.command = "ttr".into();
    run_typed(ed, None, false);
    assert_eq!(ed.circle_mode, CircleMode::TanTanRadius);
    // Kept for the next drawing while the app runs.
    app.run("ui.cadClose", json!({})).unwrap();
    assert_eq!(app.cad_settings.circle_mode, CircleMode::TanTanRadius);
    app.run("ui.cadEdit", json!({})).unwrap();
    assert_eq!(app.cad.as_ref().unwrap().circle_mode, CircleMode::TanTanRadius);
    assert_eq!(app.cad.as_ref().unwrap().tool, Tool::Select, "the editor opens on Select");
    // An unknown way is refused and changes nothing.
    assert!(app.run("ui.cadTool", json!({"tool": "circle4p"})).is_err());
    assert_eq!(app.cad.as_ref().unwrap().circle_mode, CircleMode::TanTanRadius);
}

/// The Arc ways, through the same steps as clicks: each makes the arc its points say,
/// counter-clockwise; a typed radius finishes Start, End, Radius; points that make no arc
/// leave a message.
#[test]
fn arc_ways() {
    let mut app = app_with_drawing();
    app.run("ui.cadEdit", json!({})).unwrap();
    let arc = |d: &Drawing| match &d.entities.last().unwrap().kind {
        Kind::Arc { c, r, start, end } => (c.pt(), r.value, start.value, end.value),
        k => panic!("{k:?}"),
    };
    let near = |a: f64, b: f64| (a - b).abs() < 1e-9;
    let ed = app.cad.as_mut().unwrap();
    // 3 points over the top (start at the right): centre 0,0, 0° to 180°.
    ed.set_tool(Tool::parse("arc3p").unwrap());
    for p in [Pt::new(10.0, 0.0), Pt::new(0.0, 10.0)] {
        assert!(feed(ed, p, None).is_none());
    }
    let (c, r, s, e) = arc(&feed(ed, Pt::new(-10.0, 0.0), None).expect("3 points"));
    assert!(near(c.x, 0.0) && near(c.y, 0.0) && near(r, 10.0) && near(s, 0.0) && near(e, 180.0), "{c:?} {r} {s} {e}");
    // The same points the other way round: still the arc over the top.
    ed.set_tool(Tool::parse("arc3p").unwrap());
    for p in [Pt::new(-10.0, 0.0), Pt::new(0.0, 10.0)] {
        feed(ed, p, None);
    }
    let (_, _, s, e) = arc(&feed(ed, Pt::new(10.0, 0.0), None).expect("3 points"));
    assert!(near(s, 0.0) && near(e, 180.0), "{s} {e}");
    // Start, centre, end.
    ed.set_tool(Tool::parse("arcSce").unwrap());
    for p in [Pt::new(0.0, 5.0), Pt::new(0.0, 0.0)] {
        feed(ed, p, None);
    }
    let (c, r, s, e) = arc(&feed(ed, Pt::new(-3.0, 0.0), None).expect("start centre end"));
    assert!(near(c.x, 0.0) && near(r, 5.0) && near(s, 90.0) && near(e, 180.0), "{c:?} {r} {s} {e}");
    // Start, end, radius typed: the short way round, the centre at the chord's left.
    ed.set_tool(Tool::parse("arcSer").unwrap());
    for p in [Pt::new(10.0, 0.0), Pt::new(-10.0, 0.0)] {
        feed(ed, p, None);
    }
    assert!(takes_size(ed));
    let (c, r, s, e) = arc(&feed(ed, Pt::new(-10.0 + 10.0, 0.0), None).expect("radius"));
    assert!(near(c.x, 0.0) && near(c.y, 0.0) && near(r, 10.0) && near(s, 0.0) && near(e, 180.0), "{c:?} {r} {s} {e}");
    // Three points in line, start and end the same: no arc, a message.
    ed.set_tool(Tool::parse("arc3p").unwrap());
    for p in [Pt::new(0.0, 0.0), Pt::new(1.0, 0.0)] {
        feed(ed, p, None);
    }
    assert!(feed(ed, Pt::new(2.0, 0.0), None).is_none() && !ed.message.is_empty());
    assert!(arc_of(ArcMode::StartEndRadius, &[Pt::new(1.0, 1.0), Pt::new(1.0, 1.0), Pt::new(5.0, 1.0)]).is_err());
    assert!(arc_of(ArcMode::CentreStartEnd, &[Pt::new(1.0, 1.0), Pt::new(1.0, 1.0), Pt::new(5.0, 1.0)]).is_err());
}

/// Every Arc way reads back from its `ui.cadTool` name, has an icon, a menu name and a
/// tooltip of its own; the Arc button remembers the way chosen last, as Circle does.
#[test]
fn arc_ways_name_themselves_and_are_remembered() {
    let mut seen = std::collections::HashSet::new();
    for m in ArcMode::ALL {
        assert_eq!(Tool::parse(m.tool_param()), Some(Tool::Arc(m)), "{m:?}");
        assert!(seen.insert(m.icon()) && seen.insert(m.label()) && seen.insert(m.tip()), "{m:?}");
        assert!(m.tip().starts_with("Arc: "));
    }
    let mut app = app_with_drawing();
    app.run("ui.cadEdit", json!({})).unwrap();
    assert_eq!(app.run("ui.cadTool", json!({"tool": "arcSer"})).unwrap()["arc"], "arcSer");
    assert_eq!(app.run("ui.cadTool", json!({"tool": "line"})).unwrap()["arc"], "arcSer");
    app.run("ui.cadClose", json!({})).unwrap();
    assert_eq!(app.cad_settings.arc_mode, ArcMode::StartEndRadius);
}

/// The Line button's top part: Line, Tangent Line or Polyline, whichever was chosen last.
#[test]
fn the_line_button_remembers_polyline() {
    let mut p = Picks::default();
    p.note(Tool::Polyline);
    assert!(p.polyline);
    p.note(Tool::LineTan);
    assert!(!p.polyline && p.line_tan);
    p.note(Tool::Polyline);
    p.note(Tool::Line);
    assert!(!p.polyline && !p.line_tan);
}

/// A drawing in metres reaches the editor in millimetres, keeping its size; opening and
/// closing it changes nothing, the first edit stores it converted.
#[test]
fn a_drawing_opens_in_millimetres() {
    let mut app = WordApp::new(wordcraft_engine::Session::new(wordcraft_doc::Document::new()), crate::Services::default());
    app.session.run("document.setText", &json!({"text": ""})).unwrap();
    app.session.run("insert.cad", &json!({"drawing": {"unit": "m", "entities": [{"type": "line", "a": [0, 0], "b": [2, 0]}]}})).unwrap();
    let before = app.session.doc.clone();
    app.run("ui.cadEdit", json!({})).unwrap();
    let d = &app.cad.as_ref().unwrap().drawing;
    assert_eq!(d.unit, strix_cad::Unit::Mm);
    let Kind::Line { b, .. } = &d.entities[0].kind else { panic!() };
    assert!((b.0.value - 2000.0).abs() < 1e-9);
    assert_eq!(app.session.doc, before, "opening the drawing changes nothing");
    assert_eq!(app.session.run("cad.get", &json!({})).unwrap()["drawing"]["unit"], json!("m"));
    app.run("ui.cadSelect", json!({"all": true})).unwrap();
    app.run("ui.cadLayer", json!({"layer": "Walls"})).unwrap();
    let stored = app.session.run("cad.get", &json!({})).unwrap();
    assert_eq!(stored["drawing"]["unit"], json!("mm"), "{stored}");
    let d = &app.cad.as_ref().unwrap().drawing;
    let Kind::Line { b, .. } = &d.entities[0].kind else { panic!() };
    assert!((b.0.value - 2000.0).abs() < 1e-9);
}

/// The status line's snap menu turns every object snap on or off at once.
#[test]
fn all_snaps_on_and_off() {
    let mut app = app_with_drawing();
    app.run("ui.cadEdit", json!({})).unwrap();
    app.run("ui.cadToggle", json!({"what": "snaps.off"})).unwrap();
    let s = app.cad.as_ref().unwrap().snaps;
    assert!(SNAP_BUTTONS.iter().all(|(_, w, _)| !snap_on(&s, w)));
    app.run("ui.cadToggle", json!({"what": "snaps.on"})).unwrap();
    let s = app.cad.as_ref().unwrap().snaps;
    assert!(SNAP_BUTTONS.iter().all(|(_, w, _)| snap_on(&s, w)));
}

/// A name typed for the drawing becomes its slug; the underlay list shows it.
#[test]
fn the_drawing_takes_a_name() {
    let mut app = app_with_drawing();
    app.run("ui.cadEdit", json!({})).unwrap();
    assert_eq!(app.run("ui.cadName", json!({"name": "Pianta piano terra"})).unwrap()["name"], "pianta-piano-terra");
    assert_eq!(app.cad.as_ref().unwrap().drawing.id.as_deref(), Some("pianta-piano-terra"));
    assert!(app.run("ui.cadName", json!({"name": "  "})).is_err());
}

/// The angular dimension measures the side its arc is placed in; the annotation style is
/// one undo step and clamps what it is given.
#[test]
fn angular_dimensions_and_the_dimension_style() {
    let mut app = app_with_drawing();
    app.run("ui.cadEdit", json!({})).unwrap();
    let ed = app.cad.as_mut().unwrap();
    ed.set_tool(Tool::parse("dimAngular").unwrap());
    for p in [Pt::new(0.0, 0.0), Pt::new(10.0, 0.0), Pt::new(0.0, 10.0)] {
        assert!(feed(ed, p, None).is_none());
    }
    // The arc placed in the other sector: 270°, the rays swapped.
    let d = feed(ed, Pt::new(-5.0, -5.0), None).expect("angular dimension");
    let Kind::Angle { a, b, .. } = &d.entities.last().unwrap().kind else { panic!() };
    assert_eq!((a.pt(), b.pt()), (Pt::new(0.0, 10.0), Pt::new(10.0, 0.0)));
    app.run("ui.cadDimStyle", json!({"text": 3.5, "mark": "arrow"})).unwrap();
    app.run("ui.cadDimStyle", json!({"aligned": true})).unwrap();
    assert!(app.cad.as_ref().unwrap().drawing.dim_style.aligned);
    assert!(app.run("ui.cadDimStyle", json!({"aligned": 3})).is_err());
    assert_eq!(parse_dash("dashDoubleDotted"), Some(Dash::DashDoubleDotted));
    let st = app.cad.as_ref().unwrap().drawing.dim_style.clone();
    assert_eq!((st.text, st.mark), (3.5, strix_cad::Mark::Arrow));
    assert!(app.run("ui.cadDimStyle", json!({"mark": "star"})).is_err());
    app.run("ui.cadDimStyle", json!({"markSize": -4})).unwrap();
    assert_eq!(app.cad.as_ref().unwrap().drawing.dim_style.mark_size, 0.0);
    app.run("edit.undo", json!({})).unwrap();
    reload(&mut app);
    assert_eq!(app.cad.as_ref().unwrap().drawing.dim_style.mark_size, strix_cad::DimStyle::default().mark_size);
}

/// Named styles from the ribbon: a new dimension style is current and new dimensions take it;
/// its end mark and mark width are its own; a text style sets new texts' height; choosing a
/// style with objects selected gives it to them; the drawing's unit converts.
#[test]
fn styles_and_the_drawing_unit_from_the_editor() {
    let mut app = app_with_drawing();
    app.run("ui.cadEdit", json!({})).unwrap();
    let r = app.run("ui.cadStyles", json!({"kind": "dim", "new": "Arrows"})).unwrap();
    assert_eq!(r["current"], json!("Arrows"));
    let st = app.run("ui.cadDimStyle", json!({"mark": "tick", "markEnd": "arrow", "markWidth": 0.5})).unwrap();
    assert_eq!((st["markEnd"].clone(), st["markWidth"].clone()), (json!("arrow"), json!(0.5)));
    assert!(app.cad.as_ref().unwrap().drawing.dim_style.mark_end.is_none(), "Standard is left as it was");
    // A new dimension takes the current style.
    let ed = app.cad.as_mut().unwrap();
    ed.set_tool(Tool::parse("dimAligned").unwrap());
    feed(ed, Pt::new(0.0, 0.0), None);
    feed(ed, Pt::new(50.0, 0.0), None);
    let d = feed(ed, Pt::new(25.0, 10.0), None).expect("a dimension");
    assert_eq!(d.entities.last().unwrap().style.as_deref(), Some("Arrows"));
    // A text style: Standard has nothing to set; a new one sets new texts' height.
    assert!(app.run("ui.cadTextStyle", json!({"bold": true})).is_err());
    app.run("ui.cadStyles", json!({"kind": "text", "new": "Notes"})).unwrap();
    app.run("ui.cadTextStyle", json!({"height": 4.0, "italic": true, "font": "Liberation Sans"})).unwrap();
    let drawing = &app.cad.as_ref().unwrap().drawing;
    assert_eq!(drawing.new_text_height(), 4.0);
    assert_eq!(drawing.text_style_named(Some("Notes")).and_then(|s| s.font.clone()).as_deref(), Some("Liberation Sans"));
    // Choosing Standard with every object selected gives the dimensions Standard.
    app.run("ui.cadSelect", json!({"all": true})).unwrap();
    app.run("ui.cadStyles", json!({"kind": "dim", "current": "Standard"})).unwrap();
    assert!(app.cad.as_ref().unwrap().drawing.entities.iter().all(|e| e.style.is_none()));
    assert!(app.run("ui.cadStyles", json!({"kind": "dim", "delete": "Standard"})).is_err());
    app.run("ui.cadStyles", json!({"kind": "dim", "rename": "Arrows", "to": "Arch"})).unwrap();
    assert_eq!(app.cad.as_ref().unwrap().drawing.styles(strix_cad::StyleKind::Dim), vec!["Standard", "Arch"]);
    // The drawing's unit (for scripts): stored converted by default; the editor still draws
    // in millimetres, at the same size.
    let before = app.cad.as_ref().unwrap().rendered.size;
    app.run("ui.cadUnit", json!({"unit": "cm"})).unwrap();
    assert_eq!(app.session.run("cad.get", &json!({})).unwrap()["drawing"]["unit"], json!("cm"));
    let ed = app.cad.as_ref().unwrap();
    assert_eq!(ed.drawing.unit, strix_cad::Unit::Mm);
    assert!((ed.rendered.size.0 - before.0).abs() < 1e-6, "the drawing keeps its size");
    assert!(app.run("ui.cadUnit", json!({"unit": "inch"})).is_err());
}

/// Hatched strip: a click on the line it follows, a click on its side.
#[test]
fn a_hatched_strip_along_a_line() {
    let mut app = app_with_drawing();
    app.run("ui.cadEdit", json!({})).unwrap();
    let ed = app.cad.as_mut().unwrap();
    ed.set_tool(Tool::parse("strip").unwrap());
    // The starter rectangle's bottom edge (y = 0), the strip below it (outside).
    assert!(feed(ed, Pt::new(60.0, 0.5), None).is_none());
    let d = feed(ed, Pt::new(60.0, -10.0), None).expect("a strip");
    // Hatches go behind everything else: the strip is drawn first.
    let Some(Kind::Strip { along, side, .. }) = d.entities.first().map(|e| &e.kind) else { panic!() };
    // The rectangle runs counter-clockwise: below its bottom edge is the edge's right.
    assert_eq!((along.as_str(), *side), ("e1", strix_cad::Side::Right));
}

/// Slope ticks are drawn as a strip (the crest, then the downhill side); Flip Side puts strips
/// on the other side, and plain Flip flips them with the dimensions.
#[test]
fn slope_ticks_and_flip_side() {
    let mut app = app_with_drawing();
    app.run("ui.cadEdit", json!({})).unwrap();
    let ed = app.cad.as_mut().unwrap();
    ed.set_tool(Tool::parse("barbette").unwrap());
    assert_eq!(ed.tool, Tool::Slope);
    assert!(feed(ed, Pt::new(60.0, 0.5), None).is_none());
    let d = feed(ed, Pt::new(60.0, -10.0), None).expect("slope ticks");
    commit(&mut app, &d);
    let strip = |app: &WordApp| app.cad.as_ref().unwrap().drawing.entities.iter().position(|e| matches!(e.kind, Kind::Strip { .. })).unwrap();
    let side = |app: &WordApp| match &app.cad.as_ref().unwrap().drawing.entities[strip(app)].kind {
        Kind::Strip { side, pattern, .. } => {
            assert_eq!(*pattern, strix_cad::Pattern::Slope);
            *side
        }
        other => panic!("not a strip: {other:?}"),
    };
    assert_eq!(side(&app), strix_cad::Side::Right);
    assert!(app.run("ui.cadFlip", json!({"strips": true})).is_err(), "nothing selected");
    let i = strip(&app);
    app.cad.as_mut().unwrap().selection = vec![i];
    assert_eq!(app.run("ui.cadFlip", json!({"strips": true})).unwrap()["flipped"], json!(1));
    assert_eq!(side(&app), strix_cad::Side::Left);
    // One undo step.
    app.run("edit.undo", json!({})).unwrap();
    reload(&mut app);
    assert_eq!(side(&app), strix_cad::Side::Right);
    // Plain Flip: the strip and a dimension together.
    let dims: Vec<usize> =
        app.cad.as_ref().unwrap().drawing.entities.iter().enumerate().filter(|(_, e)| matches!(e.kind, Kind::Dim { .. })).map(|(i, _)| i).collect();
    let i = strip(&app);
    app.cad.as_mut().unwrap().selection = vec![i, dims[0]];
    assert_eq!(app.run("ui.cadFlip", json!({})).unwrap()["flipped"], json!(2));
}

/// The style windows open by command and close; the dimension and level styles show their
/// unit and the level marks' sizes through `ui.cadDimStyle`; texts move with
/// `ui.cadTextShift`; a scale may be typed; the editor knows the space where the drawing sits.
#[test]
fn style_windows_units_text_shift_and_typed_scales() {
    let mut app = app_with_drawing();
    app.run("ui.cadEdit", json!({})).unwrap();
    for which in ["dim", "level", "text"] {
        assert_eq!(app.run("ui.cadStyleDialog", json!({"which": which})).unwrap()["open"], json!(which));
    }
    assert_eq!(app.cad.as_ref().unwrap().style_dialog, Some(crate::cad_style_dialog::StyleDialog::Text));
    assert!(app.run("ui.cadStyleDialog", json!({"which": "nope"})).is_err());
    app.run("ui.cadStyleDialog", json!({"close": true})).unwrap();
    assert_eq!(app.cad.as_ref().unwrap().style_dialog, None);
    let r = app.run("ui.cadDimStyle", json!({"showUnit": true, "levelUnit": true, "levelText": 3.0, "levelMark": 999.0})).unwrap();
    assert_eq!(
        (r["showUnit"].clone(), r["levelUnit"].clone(), r["levelText"].clone(), r["levelMark"].clone()),
        (json!(true), json!(true), json!(3.0), json!(50.0))
    );
    assert!(app.run("ui.cadDimStyle", json!({"showUnit": "yes"})).is_err());
    let st = app.cad.as_ref().unwrap().drawing.dim_style.clone();
    assert!(st.show_unit && st.level_unit);
    // The starter's dimensions now read "120 mm" and "60 mm".
    let texts: Vec<String> = app
        .cad
        .as_ref()
        .unwrap()
        .rendered
        .prims
        .iter()
        .filter_map(|p| match p {
            strix_cad::Prim::Text { text, .. } => Some(text.chars().filter(|c| !strix_cad::is_marker(*c)).collect()),
            _ => None,
        })
        .collect();
    assert!(texts.iter().any(|t| t == "120 mm"), "{texts:?}");
    // Text shift: on the selected dimensions only; reset; junk refused.
    assert!(app.run("ui.cadTextShift", json!({"dx": 5, "dy": 5})).is_err(), "nothing selected");
    app.run("ui.cadSelect", json!({"all": true})).unwrap();
    assert_eq!(app.run("ui.cadTextShift", json!({"dx": 5, "dy": -2})).unwrap()["moved"], json!(2));
    let shifts: Vec<_> = app.cad.as_ref().unwrap().drawing.entities.iter().map(|e| e.text_shift).collect();
    assert_eq!(shifts.iter().filter(|s| **s == Some([5.0, -2.0])).count(), 2);
    assert!(app.run("ui.cadTextShift", json!({"dx": "x", "dy": 1})).is_err());
    app.run("ui.cadTextShift", json!({"reset": true})).unwrap();
    assert!(app.cad.as_ref().unwrap().drawing.entities.iter().all(|e| e.text_shift.is_none()));
    // Typed scales, and the space where the drawing sits (the default Letter page: 165.1 mm
    // of text width).
    assert_eq!(app.run("ui.cadScale", json!({"max": false, "scale": "1:75"})).unwrap()["scale"], json!(75.0));
    assert!(app.run("ui.cadScale", json!({"scale": "1:0"})).is_err());
    let space = app.cad.as_ref().unwrap().space.expect("the space here");
    assert!((space.width - 165.1).abs() < 0.5 && space.height > 100.0, "{space:?}");
}

/// Another drawing as the underlay: shown under the open one, snapped to, never selected;
/// a source that is gone shows nothing and says so.
#[test]
fn an_underlay_is_traced_over_but_never_picked() {
    let mut app = WordApp::new(wordcraft_engine::Session::new(wordcraft_doc::Document::new()), crate::Services::default());
    app.session.run("document.setText", &json!({"text": ""})).unwrap();
    let src = json!({"entities": [{"type": "line", "a": [0, 0], "b": [500, 300]}]});
    app.session.run("insert.cad", &json!({"drawing": src})).unwrap();
    app.session.sel = wordcraft_engine::Selection::caret(app.session.sel.focus.clone());
    app.session.run("text.insert", &json!({"text": "\n"})).unwrap();
    app.session.run("insert.cad", &json!({})).unwrap();
    app.run("ui.cadEdit", json!({})).unwrap();
    let own = entities(&app);
    app.run("ui.cadUnderlay", json!({"source": 1})).unwrap();
    let ed = app.cad.as_ref().unwrap();
    let (u, _) = ed.underlay.as_ref().expect("the underlay is shown");
    assert_eq!(entities(&app), own, "its objects are not the drawing's");
    // Its geometry snaps (the end at 500, 300), and select-all leaves it alone.
    assert!(u.snap(Pt::new(499.0, 299.5), 5.0, None, &Snaps::default()).is_some_and(|(p, _)| p.minus(Pt::new(500.0, 300.0)).len() < 1e-9));
    app.run("ui.cadSelect", json!({"all": true})).unwrap();
    assert_eq!(app.cad.as_ref().unwrap().selection.len(), own);
    // Hidden, shown, removed; a source that is gone: nothing, and a message.
    app.run("ui.cadUnderlay", json!({"show": false})).unwrap();
    assert!(app.cad.as_ref().unwrap().underlay.is_none());
    app.run("ui.cadUnderlay", json!({"show": true})).unwrap();
    assert!(app.cad.as_ref().unwrap().underlay.is_some());
    if let Some(ed) = app.cad.as_mut()
        && let Some(un) = ed.drawing.underlay.as_mut()
    {
        un.source = "gone".into();
    }
    refresh_underlay(&mut app);
    assert!(app.cad.as_ref().unwrap().underlay.is_none());
    assert!(app.status_msg.is_some(), "the status bar says why");
    assert!(app.run("ui.cadUnderlay", json!({"source": 2})).is_err(), "not itself");
    app.run("ui.cadInherit", json!({"source": 1})).unwrap();
}

/// Match is a large button of the Layers group; Explode and Join one split button that
/// remembers the one chosen last.
#[test]
fn explode_and_join_share_a_button() {
    let mut app = app_with_drawing();
    app.run("ui.cadEdit", json!({})).unwrap();
    assert!(!app.cad.as_ref().unwrap().picks.join);
    app.run("ui.cadTool", json!({"tool": "join"})).unwrap();
    assert!(app.cad.as_ref().unwrap().picks.join);
    app.run("ui.cadTool", json!({"tool": "explode"})).unwrap();
    assert!(!app.cad.as_ref().unwrap().picks.join);
    assert_eq!(EXPLODE.map(|p| p.3), [Tool::Explode, Tool::Join]);
}

/// The editor's settings are saved with the app's (`ui.json`): after a restart the editor
/// opens as it was left, paired buttons included; junk in the file is the defaults.
#[test]
fn settings_survive_a_restart() {
    let mut app = app_with_drawing();
    app.run("ui.cadEdit", json!({})).unwrap();
    app.run("ui.cadToggle", json!({"what": "ortho"})).unwrap();
    app.run("ui.cadToggle", json!({"what": "snap.quadrant"})).unwrap();
    app.run("ui.cadTool", json!({"tool": "lineTan"})).unwrap();
    app.run("ui.cadTool", json!({"tool": "chamfer"})).unwrap();
    // Saved with the editor still open.
    let saved = serde_json::to_vec(&app.prefs()).unwrap();
    let mut b = app_with_drawing();
    b.apply_prefs(crate::UiState::from_json(&saved).unwrap());
    b.run("ui.cadEdit", json!({})).unwrap();
    let ed = b.cad.as_ref().unwrap();
    assert!(ed.ortho && !ed.snaps.quadrant);
    assert!(!ed.grid, "the grid is off by default");
    // A grid turned on and saved opens on.
    let on = br#"{"cad": {"grid": true}}"#;
    assert!(crate::UiState::from_json(on).unwrap().cad.grid);
    assert_eq!(ed.picks, Picks { line_tan: true, chamfer: true, ..Picks::default() });
    let junk = br#"{"cad": {"ortho": "yes", "arrayCols": 99999999, "offsetDist": -4}}"#;
    assert_eq!(crate::UiState::from_json(junk).unwrap().cad, CadSettings::default());
    let huge = br#"{"cad": {"arrayCols": 99999999, "offsetDist": -4, "snaps": {"end": false}}}"#;
    let cad = crate::UiState::from_json(huge).unwrap().cad;
    assert_eq!((cad.array_cols, cad.offset_dist), (CadSettings::default().array_cols, CadSettings::default().offset_dist));
    assert!(!cad.snaps.end && cad.snaps.quadrant, "a snap left out is on");
}

/// The editor's settings outlive the drawing: the next one opens as the last was left.
#[test]
fn settings_are_kept_while_the_program_runs() {
    let mut app = app_with_drawing();
    app.run("ui.cadEdit", json!({})).unwrap();
    for what in ["ortho", "grid", "frame", "layers", "props", "snap.quadrant", "layers.float"] {
        app.run("ui.cadToggle", json!({"what": what})).unwrap();
    }
    app.run("ui.cadClose", json!({})).unwrap();
    app.run("ui.cadEdit", json!({})).unwrap();
    let ed = app.cad.as_ref().unwrap();
    // The grid starts off, so its toggle turned it on.
    assert!(ed.ortho && ed.grid && !ed.frame && ed.layers_panel && !ed.panel && !ed.snaps.quadrant);
    // A detached pane opens detached again.
    assert!(ed.layers_float && !ed.panel_float);
}

/// Hatch: a click inside the region; it goes behind everything else.
#[test]
fn a_hatch_fills_the_region_clicked() {
    let mut app = app_with_drawing();
    app.run("ui.cadEdit", json!({})).unwrap();
    let ed = app.cad.as_mut().unwrap();
    ed.set_tool(Tool::parse("hatch").unwrap());
    let d = feed(ed, Pt::new(60.0, 30.0), None).expect("a hatch");
    assert!(matches!(&d.entities[0].kind, Kind::Hatch { boundary, .. } if boundary == &["e1".to_string()]));
    // Outside every closed object: a message, nothing made.
    ed.set_tool(Tool::Hatch);
    assert!(feed(ed, Pt::new(-500.0, -500.0), None).is_none() && !ed.message.is_empty());
}

/// Scale, Rotate and Mirror work on the selection (typed values or points); Offset keeps its
/// distance and goes on.
#[test]
fn scale_rotate_mirror_and_offset_in_the_editor() {
    let mut app = app_with_drawing();
    app.run("ui.cadEdit", json!({})).unwrap();
    let ed = app.cad.as_mut().unwrap();
    // The starter rectangle alone, scaled by 2 about its corner.
    ed.selection = vec![0];
    ed.set_tool(Tool::parse("sc").unwrap());
    assert!(feed(ed, Pt::new(0.0, 0.0), None).is_none());
    let d = typed_value(ed, "2.0").unwrap().expect("scaled");
    assert!(matches!(&d.entities[0].kind, Kind::Polyline { pts, .. } if pts[2].pt() == Pt::new(240.0, 120.0)));
    ed.drawing = d;
    // Rotated a quarter turn by a point straight up.
    ed.selection = vec![0];
    ed.set_tool(Tool::Rotate);
    feed(ed, Pt::new(0.0, 0.0), None);
    let d = feed(ed, Pt::new(0.0, 5.0), None).expect("rotated");
    assert!(matches!(&d.entities[0].kind, Kind::Polyline { pts, .. } if pts[1].pt().minus(Pt::new(0.0, 240.0)).len() < 1e-9));
    ed.drawing = d;
    // Mirrored: a copy.
    let before = ed.drawing.entities.len();
    ed.selection = vec![0];
    ed.set_tool(Tool::Mirror);
    feed(ed, Pt::new(10.0, 0.0), None);
    let d = feed(ed, Pt::new(10.0, 10.0), None).expect("mirrored");
    assert_eq!(d.entities.len(), before + 1);
    // Mirror with nothing selected asks for objects first.
    ed.selection.clear();
    ed.set_tool(Tool::Mirror);
    assert!(ed.picking);
    // Offset: the distance typed, then the object and the side; kept for the next drawing.
    ed.drawing = d;
    ed.set_tool(Tool::Offset);
    assert!(typed_value(ed, "5.0").is_some());
    feed(ed, Pt::new(-120.0, 100.0), None);
    let d = feed(ed, Pt::new(-200.0, 100.0), None).expect("offset");
    assert_eq!(d.entities.len(), before + 2);
    assert_eq!(ed.tool, Tool::Offset, "it goes on");
    app.run("ui.cadClose", json!({})).unwrap();
    assert_eq!(app.cad_settings.offset_dist, 5.0);
}

/// Trim and Extend edit the object picked and go on; Fillet and Chamfer take a typed size
/// and two lines, kept for the next drawing; a pick on nothing says so.
#[test]
fn trim_extend_fillet_and_chamfer_in_the_editor() {
    let mut app = app_with_drawing();
    app.run("ui.cadEdit", json!({})).unwrap();
    let ed = app.cad.as_mut().unwrap();
    let cross = r#"{"entities":[{"type":"line","a":[0,0],"b":[10,0]},{"type":"line","a":[5,-5],"b":[5,5]},
        {"type":"line","a":[20,-5],"b":[20,5]}]}"#;
    ed.drawing = Drawing::from_json(cross).unwrap();
    ed.zoom = 10.0;
    assert!(!Tool::Select.picks_object());
    ed.set_tool(Tool::parse("tr").unwrap());
    assert!(ed.tool.picks_object());
    let d = feed(ed, Pt::new(8.0, 0.1), None).expect("trimmed");
    assert!(matches!(&d.entities[0].kind, Kind::Line { b, .. } if b.pt() == Pt::new(5.0, 0.0)));
    assert_eq!(ed.tool, Tool::Trim, "it goes on");
    ed.drawing = d;
    assert!(feed(ed, Pt::new(50.0, 50.0), None).is_none() && !ed.message.is_empty(), "nothing there");
    ed.set_tool(Tool::parse("ex").unwrap());
    let d = feed(ed, Pt::new(4.5, 0.0), None).expect("extended");
    assert!(matches!(&d.entities[0].kind, Kind::Line { b, .. } if b.pt() == Pt::new(20.0, 0.0)));
    ed.drawing = d;
    // Fillet with radius 2 typed: the two lines and an arc.
    ed.set_tool(Tool::parse("f").unwrap());
    assert!(typed_value(ed, "2.0").is_some());
    assert!(feed(ed, Pt::new(1.0, 0.0), None).is_none());
    let d = feed(ed, Pt::new(5.0, 4.0), None).expect("filleted");
    assert!(d.entities.iter().any(|e| matches!(&e.kind, Kind::Arc { r, .. } if r.value == 2.0)));
    // Chamfer 1 on a fresh corner.
    ed.drawing = Drawing::from_json(cross).unwrap();
    ed.set_tool(Tool::Chamfer);
    typed_value(ed, "1.0");
    feed(ed, Pt::new(1.0, 0.0), None);
    let d = feed(ed, Pt::new(5.0, 4.0), None).expect("chamfered");
    assert_eq!(d.entities.len(), 4);
    // Parallel lines: a message, nothing changed.
    ed.drawing = Drawing::from_json(r#"{"entities":[{"type":"line","a":[0,0],"b":[10,0]},{"type":"line","a":[0,1],"b":[10,1]}]}"#).unwrap();
    feed(ed, Pt::new(1.0, 0.0), None);
    assert!(feed(ed, Pt::new(1.0, 1.0), None).is_none() && !ed.message.is_empty());
    app.run("ui.cadClose", json!({})).unwrap();
    assert_eq!((app.cad_settings.fillet_radius, app.cad_settings.chamfer_dist), (2.0, 1.0));
}

/// Explode and Join act on the selection at once; Match Properties goes on from its
/// source; Stretch takes a window and two points; the arrays take typed counts.
#[test]
fn explode_join_match_stretch_and_arrays_in_the_editor() {
    let mut app = app_with_drawing();
    app.run("ui.cadEdit", json!({})).unwrap();
    let ed = app.cad.as_mut().unwrap();
    let rect = r#"{"layers":[{"name":"0"},{"name":"A"}],"entities":[
        {"type":"polyline","pts":[[0,0],[10,0],[10,5],[0,5]],"closed":true},
        {"type":"line","layer":"A","a":[20,0],"b":[30,0]}]}"#;
    ed.drawing = Drawing::from_json(rect).unwrap();
    ed.zoom = 10.0;
    // Explode, noun-verb: four lines selected.
    ed.selection = vec![0];
    ed.set_tool(Tool::parse("x").unwrap());
    let d = immediate(ed).expect("exploded");
    assert_eq!((d.entities.len(), ed.selection.len(), ed.tool), (5, 4, Tool::Select));
    ed.drawing = d;
    // Join, verb-noun: pick, Enter, joined back into one closed polyline.
    ed.selection.clear();
    ed.set_tool(Tool::Join);
    assert!(ed.picking && immediate(ed).is_none());
    ed.selection = vec![0, 1, 2, 3];
    ed.enter();
    let d = immediate(ed).expect("joined");
    assert!(matches!(&d.entities[0].kind, Kind::Polyline { closed: true, .. }));
    ed.drawing = d;
    // Match Properties: the line on layer A gives the rectangle its layer.
    ed.set_tool(Tool::parse("ma").unwrap());
    assert!(feed(ed, Pt::new(25.0, 0.0), None).is_none());
    let d = feed(ed, Pt::new(5.0, 0.0), None).expect("matched");
    assert_eq!(d.entities[0].layer, "A");
    assert_eq!(ed.points.len(), 1, "it goes on from the source");
    ed.drawing = d;
    // Stretch the rectangle's right side by 5.
    ed.set_tool(Tool::parse("s").unwrap());
    for q in [(8.0, -1.0), (12.0, 6.0), (0.0, 0.0)] {
        assert!(feed(ed, Pt::new(q.0, q.1), None).is_none());
    }
    let d = feed(ed, Pt::new(5.0, 0.0), None).expect("stretched");
    assert!(matches!(&d.entities[0].kind, Kind::Polyline { pts, .. } if pts[1].pt() == Pt::new(15.0, 0.0)));
    ed.drawing = d;
    // A 2×2 rectangular array of the line, then a polar one of 4.
    ed.selection = vec![1];
    ed.set_tool(Tool::parse("ar").unwrap());
    assert!(typed_counts(ed, "2x2"));
    assert_eq!((ed.array_cols, ed.array_rows), (2, 2));
    feed(ed, Pt::new(0.0, 0.0), None);
    let d = feed(ed, Pt::new(10.0, 10.0), None).expect("rectangular array");
    assert_eq!(d.entities.len(), 5);
    ed.drawing = d;
    ed.selection = vec![1];
    ed.set_tool(Tool::ArrayPolar);
    assert!(typed_value(ed, "4.0").is_some());
    let d = feed(ed, Pt::new(0.0, 0.0), None).expect("polar array");
    assert_eq!(d.entities.len(), 8);
    assert!(typed_value(ed, "1.0").is_some() && ed.array_count == 4, "too few items: kept");
    app.run("ui.cadClose", json!({})).unwrap();
    assert_eq!((app.cad_settings.array_cols, app.cad_settings.array_count), (2, 4));
}

/// The owner: an array is one object, and its items end exactly at the end point, keep a
/// spacing exactly or are spread within one. F, I, S and a typed spacing at the command line,
/// the menu's command; a click on one item picks the whole array; Explode ungroups it.
#[test]
fn array_spacing_and_one_object_in_the_editor() {
    let mut app = app_with_drawing();
    app.run("ui.cadEdit", json!({})).unwrap();
    let ed = app.cad.as_mut().unwrap();
    ed.drawing = Drawing::from_json(r#"{"entities":[{"type":"line","a":[0,0],"b":[0,5]},{"type":"circle","c":[50,50],"r":1}]}"#).unwrap();
    ed.zoom = 10.0;
    let starts = |d: &Drawing| -> Vec<f64> {
        let mut v: Vec<f64> = d.entities.iter().filter_map(|e| if let Kind::Line { a, .. } = &e.kind { Some(a.pt().x) } else { None }).collect();
        v.sort_by(f64::total_cmp);
        v
    };
    // Fit: five along a line, the last on the end point.
    ed.selection = vec![0];
    ed.set_tool(Tool::ArrayRect);
    assert!(typed_counts(ed, "5x1"));
    assert!(series::typed_option(ed, "f") && ed.array_spacing == strix_cad::Spacing::Fit);
    feed(ed, Pt::new(0.0, 0.0), None);
    let d = feed(ed, Pt::new(100.0, 0.0), None).expect("fit");
    assert_eq!(starts(&d), vec![0.0, 25.0, 50.0, 75.0, 100.0]);
    assert!(ed.message.contains('5'), "{}", ed.message);
    // One object: a click on any item picks the five, not the circle.
    ed.drawing = d;
    ed.set_tool(Tool::Select);
    ed.pick_into(vec![4], false);
    assert_eq!(ed.selection.len(), 5);
    assert!(!ed.selection.contains(&1));
    // Explode: on their own again.
    ed.set_tool(Tool::Explode);
    let d = immediate(ed).expect("ungrouped");
    assert!(d.entities.iter().all(|e| e.group.is_none()));
    ed.drawing = d;
    ed.clear_selection();
    ed.pick_into(vec![4], false);
    assert_eq!(ed.selection.len(), 1);
    // A spacing typed (in the input unit): exact spacing, the rest left over.
    let mut one = Drawing::from_json(r#"{"entities":[{"type":"line","a":[0,0],"b":[0,5]}]}"#).unwrap();
    one.unit = strix_cad::Unit::Mm;
    ed.drawing = one.clone();
    ed.selection = vec![0];
    ed.set_tool(Tool::ArrayRect);
    assert!(series::typed_pitch(ed, "30"));
    assert_eq!((ed.array_spacing, ed.array_pitch), (strix_cad::Spacing::Pitch, 30.0));
    assert!(series::prompt(ed).contains("30"), "{}", series::prompt(ed));
    feed(ed, Pt::new(0.0, 0.0), None);
    let d = feed(ed, Pt::new(100.0, 0.0), None).expect("pitch");
    assert_eq!(starts(&d), vec![0.0, 30.0, 60.0, 90.0]);
    // Spread (S, not Stretch, at the array's prompt): four spaces of 25.
    ed.drawing = one;
    ed.selection = vec![0];
    ed.set_tool(Tool::ArrayRect);
    ed.command = "s".into();
    run_typed(ed, None, false);
    assert_eq!((ed.tool, ed.array_spacing), (Tool::ArrayRect, strix_cad::Spacing::Spread));
    feed(ed, Pt::new(0.0, 0.0), None);
    let d = feed(ed, Pt::new(100.0, 0.0), None).expect("spread");
    assert_eq!(starts(&d), vec![0.0, 25.0, 50.0, 75.0, 100.0]);
    // The menu's command, kept with the settings; junk refused.
    assert!(app.run("ui.cadArrayMode", json!({"spacing": "fit", "pitch": 12.5})).is_ok());
    assert!(app.run("ui.cadArrayMode", json!({"spacing": "zigzag"})).is_err());
    assert!(app.run("ui.cadArrayMode", json!({"pitch": -1})).is_err());
    app.run("ui.cadClose", json!({})).unwrap();
    assert_eq!((app.cad_settings.array_spacing, app.cad_settings.array_pitch), (strix_cad::Spacing::Fit, 12.5));
}

/// The editor and `cad.scale` share one logic: the same requests give the same scale and
/// fit (the `fixed` flag too).
#[test]
fn the_editor_and_cad_scale_agree() {
    let mut app = app_with_drawing();
    let mut doc = app_with_drawing();
    app.run("ui.cadEdit", json!({})).unwrap();
    for req in [
        json!({"max": true}),
        json!({"scale": 50}),
        json!({"max": {"width": 400, "height": 300}}),
        json!({"auto": true}),
        json!({"max": {"width": 150}}),
    ] {
        let a = app.run("ui.cadScale", req.clone()).unwrap();
        let b = doc.session.run("cad.scale", &req).unwrap();
        let d = &app.cad.as_ref().unwrap().drawing;
        assert_eq!(b["scale"], json!(d.scale), "{req}: {a} / {b}");
        assert_eq!(b["fit"], d.fit.map(|f| json!({"width": f.width, "height": f.height, "fixed": f.fixed})).unwrap_or(json!(null)), "{req}");
    }
}

/// CAD Output › Scale: a maximum size from the page, the scale fitted to it, a scale picked
/// among those that fit, one that does not refused, no limit again.
#[test]
fn the_editor_sets_the_maximum_size_and_scale() {
    let mut app = app_with_drawing();
    app.run("ui.cadEdit", json!({})).unwrap();
    let r = app.run("ui.cadScale", json!({"max": {"width": 60}})).unwrap();
    // The 120 mm starter rectangle with its dimensions in 60 mm: the first scale that fits.
    let d = app.cad.as_ref().unwrap().drawing.clone();
    let offered = d.fitting_scales(None);
    let first = offered[0];
    assert_eq!(r["scale"], json!(first), "{r}");
    assert!(first > 2.0 && !offered.contains(&1.0));
    app.run("ui.cadScale", json!({"scale": offered[1]})).unwrap();
    assert!(app.cad.as_ref().unwrap().drawing.fit.unwrap().fixed);
    assert!(app.run("ui.cadScale", json!({"scale": 1})).is_err());
    app.run("ui.cadScale", json!({"auto": true})).unwrap();
    assert_eq!(app.cad.as_ref().unwrap().drawing.scale, first);
    app.run("ui.cadScale", json!({"max": false})).unwrap();
    assert!(app.cad.as_ref().unwrap().drawing.fit.is_none());
    app.run("ui.cadScale", json!({"scale": 1})).unwrap();
    assert!(app.run("ui.cadScale", json!({"max": "x"})).is_err());
}

/// While a drawing is open only its own tabs (and File) can be chosen; closing it opens the
/// document's tabs again. The Layer Manager toggles.
#[test]
fn the_editor_has_its_own_tabs_and_disables_the_others() {
    let mut app = app_with_drawing();
    app.run("ui.cadEdit", json!({})).unwrap();
    for tab in TABS {
        app.run("ui.tab", json!({"tab": tab})).unwrap();
        assert_eq!(app.ui.tab, tab);
    }
    assert!(app.run("ui.tab", json!({"tab": "Home"})).is_err(), "the document's tabs are off");
    // No CAD View tab: its toggles and Zoom Fit are in the status line.
    assert!(app.run("ui.tab", json!({"tab": "CAD View"})).is_err());
    assert_eq!(AID_BUTTONS.map(|a| a.1), ["snap", "grid", "ortho"]);
    assert_eq!(app.ui.tab, "CAD Output");
    app.run("ui.cadToggle", json!({"what": "layers"})).unwrap();
    assert!(app.cad.as_ref().unwrap().layers_panel);
    app.run("ui.cadClose", json!({})).unwrap();
    app.run("ui.tab", json!({"tab": "Home"})).unwrap();
    assert_eq!(app.ui.tab, "Home");
}

#[test]
fn tools_parse_their_names_and_aliases() {
    assert_eq!(Tool::parse("l"), Some(Tool::Line));
    assert_eq!(Tool::parse("rettangolo"), Some(Tool::Rect));
    assert_eq!(Tool::parse("dimVertical"), Some(Tool::Dim(Orient::Vertical)));
    assert_eq!(Tool::parse("nope"), None);
}

#[test]
fn grid_steps_are_round_numbers() {
    for zoom in [0.001, 0.37, 1.0, 18.0, 250.0, 1e6] {
        let s = grid_step(zoom);
        assert!(s * zoom >= 18.0 - 1e-9, "{zoom} {s}");
        let m = s / 10f64.powf(s.log10().floor());
        assert!([1.0, 2.0, 5.0, 10.0].iter().any(|x| (m - x).abs() < 1e-9), "{s}");
    }
}

/// Found in review: a hot grip and the previous selection name objects by index, so after a
/// Delete (or an undo) they named other objects: the next click moved an object that was
/// never selected, and Previous selected the survivors.
#[test]
fn a_deletion_leaves_no_grip_or_previous_selection_behind() {
    let mut app = app_with_drawing();
    app.run("ui.cadEdit", json!({})).unwrap();
    let ed = app.cad.as_mut().unwrap();
    let mut d = ed.drawing.clone();
    d.add(Entity::new(Kind::Line { a: P::new(-100.0, -100.0), b: P::new(-50.0, -100.0) })).unwrap();
    d.add(Entity::new(Kind::Line { a: P::new(-100.0, -200.0), b: P::new(-50.0, -200.0) })).unwrap();
    commit(&mut app, &d);
    let n = entities(&app);
    let ed = app.cad.as_mut().unwrap();
    ed.selection = vec![n - 2];
    ed.grip = Some((n - 2, Grip::B, Pt::new(-50.0, -100.0)));
    app.run("ui.cadDelete", json!({})).unwrap();
    let ed = app.cad.as_mut().unwrap();
    assert_eq!(ed.drawing.entities.len(), n - 1);
    assert!(ed.grip.is_none(), "the grip was the deleted line's");
    assert!(ed.selection.is_empty() && ed.previous.is_empty(), "{:?} {:?}", ed.selection, ed.previous);
    // An undo in the document while a grip is hot: the grip does not go on either.
    ed.grip = Some((0, Grip::A, Pt::new(0.0, 0.0)));
    app.run("edit.undo", json!({})).unwrap();
    reload(&mut app);
    assert!(app.cad.as_ref().unwrap().grip.is_none());
}

/// Found in review: Scale's second click on the base point (a double click) was a factor of
/// 0, every selected object shrunk to that point.
#[test]
fn a_second_click_on_the_base_point_does_not_scale_to_nothing() {
    let mut app = app_with_drawing();
    app.run("ui.cadEdit", json!({})).unwrap();
    let ed = app.cad.as_mut().unwrap();
    ed.selection = vec![0];
    ed.set_tool(Tool::Scale);
    assert!(feed(ed, Pt::new(10.0, 10.0), None).is_none());
    assert!(feed(ed, Pt::new(10.0, 10.0), None).is_none(), "no drawing made");
    assert_eq!(ed.points, [Pt::new(10.0, 10.0)], "the base point is kept");
    assert!(!ed.message.is_empty());
    assert!(feed(ed, Pt::new(12.0, 10.0), None).is_some(), "a point away from it scales");
}

/// Found in review: a second click with the Text tool (to put the text elsewhere) left two
/// points, and what was typed next was read as a point instead of the text.
#[test]
fn the_text_tool_keeps_one_point_the_last_clicked() {
    let mut app = app_with_drawing();
    app.run("ui.cadEdit", json!({})).unwrap();
    let ed = app.cad.as_mut().unwrap();
    ed.set_tool(Tool::Text);
    assert!(feed(ed, Pt::new(10.0, 10.0), None).is_none());
    assert!(feed(ed, Pt::new(30.0, 40.0), None).is_none());
    assert_eq!(ed.points, [Pt::new(30.0, 40.0)]);
}

/// Found in review: `ui.cadSelect` by id took objects on a locked layer, which Delete and
/// Move then changed; a click never picks them.
#[test]
fn selecting_by_id_leaves_locked_layers_alone() {
    let mut app = app_with_drawing();
    app.run("ui.cadEdit", json!({})).unwrap();
    let ed = app.cad.as_mut().unwrap();
    let id = ed.drawing.entities[0].id.clone();
    assert_eq!(app.run("ui.cadSelect", json!({"ids": [id]})).unwrap()["selected"], json!(1));
    let ed = app.cad.as_mut().unwrap();
    let layer = ed.drawing.entities[0].layer.clone();
    for l in ed.drawing.layers.iter_mut().filter(|l| l.name == layer) {
        l.locked = true;
    }
    assert_eq!(app.run("ui.cadSelect", json!({"ids": [id]})).unwrap()["selected"], json!(0));
}

/// Found in review: a hatch goes behind everything, so every index moves on by one, and the
/// selection (kept through the Hatch tool) named the wrong objects.
#[test]
fn a_hatch_made_behind_keeps_the_selection_on_its_objects() {
    let mut app = app_with_drawing();
    app.run("ui.cadEdit", json!({})).unwrap();
    let ed = app.cad.as_mut().unwrap();
    ed.selection = vec![0];
    let id = ed.drawing.entities[0].id.clone();
    ed.set_tool(Tool::Hatch);
    let d = feed(ed, Pt::new(60.0, 30.0), None).expect("a hatch");
    let selected: Vec<&str> = ed.selection.iter().filter_map(|&i| d.entities.get(i)).map(|e| e.id.as_str()).collect();
    assert_eq!(selected, [id.as_str()]);
}

/// Found in review: a block waiting for its insertion point outlived the tool, so the first
/// click of the Line chosen next inserted the block.
#[test]
fn choosing_a_tool_gives_up_a_block_waiting_for_its_point() {
    let mut app = app_with_drawing();
    app.run("ui.cadEdit", json!({})).unwrap();
    let ed = app.cad.as_mut().unwrap();
    ed.block.pick = Some(blocks::Pending::Insert { name: "door".into(), factor: 1.0, angle: 0.0 });
    ed.set_tool(Tool::Line);
    assert!(ed.block.pick.is_none());
}

/// Found in review: zoomed in on a detail, a dashed guide or selected object is millions of
/// points long on screen; a dash every few points of it took the memory and, further in,
/// never ended. Only what is near the visible area is dashed.
#[test]
fn dashes_are_only_made_near_the_visible_area() {
    let clip = Rect::from_min_size(pos2(0.0, 0.0), vec2(1000.0, 800.0));
    let stroke = Stroke::new(1.0, Color32::BLACK);
    let far = clipped_dashes(clip, &[pos2(-1e9, 400.0), pos2(1e9, 400.0)], stroke, 5.0, 3.0);
    assert!(!far.is_empty() && far.len() < 2000, "{}", far.len());
    // Wholly outside, or not numbers: nothing.
    assert!(clipped_dashes(clip, &[pos2(-1e9, -1e7), pos2(1e9, -1e7)], stroke, 5.0, 3.0).is_empty());
    assert!(clipped_dashes(clip, &[pos2(f32::NAN, 0.0), pos2(10.0, f32::INFINITY)], stroke, 5.0, 3.0).is_empty());
    // On screen: as egui dashes it.
    let near = [pos2(10.0, 10.0), pos2(90.0, 10.0), pos2(90.0, 50.0)];
    assert_eq!(clipped_dashes(clip, &near, stroke, 5.0, 3.0).len(), Shape::dashed_line(&near, stroke, 5.0, 3.0).len());
    assert_eq!(clip_segment(clip, pos2(-50.0, 100.0), pos2(50.0, 100.0)), Some([pos2(0.0, 100.0), pos2(50.0, 100.0)]));
}

/// The docs: Ctrl+Z and Ctrl+Y undo and redo in the editor. Found in review: nothing took
/// them there (the command line, a text box, kept them for its own text).
#[test]
fn ctrl_z_and_ctrl_y_undo_and_redo_in_the_editor() {
    let mut app = app_with_drawing();
    app.run("ui.cadEdit", json!({})).unwrap();
    let mut d = app.cad.as_ref().unwrap().drawing.clone();
    d.add(Entity::new(Kind::Line { a: P::new(-100.0, -100.0), b: P::new(-50.0, -100.0) })).unwrap();
    commit(&mut app, &d);
    let mut d = app.cad.as_ref().unwrap().drawing.clone();
    d.add(Entity::new(Kind::Line { a: P::new(-100.0, -200.0), b: P::new(-50.0, -200.0) })).unwrap();
    commit(&mut app, &d);
    assert_eq!(entities(&app), 5);
    let mut h = egui_kittest::Harness::builder().with_accessibility_check(false).with_size(egui::vec2(1440.0, 900.0)).build_ui_state(
        |ui, app: &mut WordApp| {
            let ctx = ui.ctx().clone();
            app.logic(&ctx);
            app.ui(ui);
        },
        app,
    );
    h.run_steps(3);
    h.event(egui::Event::PointerMoved(pos2(500.0, 500.0)));
    h.run_steps(2);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
    h.run_steps(3);
    assert_eq!(entities(h.state()), 4, "one step undone");
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Y);
    h.run_steps(3);
    assert_eq!(entities(h.state()), 5, "and redone");
}

#[cfg(test)]
mod max_size_kittest {
    use super::*;
    use egui_kittest::kittest::Queryable;

    type H = egui_kittest::Harness<'static, WordApp>;

    /// Click the field showing `value` (a real pointer click: it starts typing), type `text` over
    /// it and press Enter.
    fn type_into(h: &mut H, value: &str, text: &str) {
        let at = h.query_by_value(value).map(|n| n.rect().center()).unwrap_or_else(|| panic!("no field shows {value}"));
        h.event(egui::Event::PointerMoved(at));
        h.step();
        for pressed in [true, false] {
            h.event(egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE });
            h.step();
        }
        h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
        h.event(egui::Event::Text(text.into()));
        h.run_steps(2);
        h.key_press(egui::Key::Enter);
        h.run_steps(4);
    }

    /// The owner: a text was only taken at its insertion point. The editor measures each text
    /// with the font it draws it in, so its box (picked inside, gripped at its corners) is the
    /// text's real size, its placeholders filled.
    #[test]
    fn texts_are_measured_as_drawn() {
        let mut app = WordApp::new(wordcraft_engine::Session::new(wordcraft_doc::Document::new()), crate::Services::default());
        app.session.run("document.setText", &json!({"text": ""})).unwrap();
        let drawing = json!({"unit": "mm", "scale": 1, "entities": [
            {"id": "a", "type": "text", "p": [0, 0], "value": "iiii", "height": 5},
            {"id": "b", "type": "text", "p": [0, 20], "value": "MMMM", "height": 5}]});
        app.session.run("insert.cad", &json!({"drawing": drawing})).unwrap();
        app.run("ui.cadEdit", json!({})).unwrap();
        let mut h = egui_kittest::Harness::builder().with_accessibility_check(false).with_size(egui::vec2(1440.0, 900.0)).build_ui_state(
            |ui, app: &mut WordApp| {
                let ctx = ui.ctx().clone();
                app.logic(&ctx);
                app.ui(ui);
            },
            app,
        );
        h.run_steps(2);
        let d = &h.state().cad.as_ref().unwrap().drawing;
        let (a, b) = (d.text_widths.get("a", "iiii").unwrap(), d.text_widths.get("b", "MMMM").unwrap());
        assert!(a > 0.0 && b > a * 2.0, "narrow and wide letters measured apart: {a} {b}");
        let e = d.entities.iter().find(|e| e.id == "b").unwrap();
        let corners = d.text_box(e).unwrap();
        assert!((corners[1].x - b * 5.0 / 0.7).abs() < 1e-6, "the box is the measured width: {corners:?}");
    }

    /// The owner: a selected text's box was lower than its letters. The canvas drew a text's
    /// line bottom (below the descenders) at its baseline; now its baseline is there, as on the
    /// page, so the letters sit in the box: the baseline is well above the line's bottom.
    #[test]
    fn texts_are_drawn_on_their_baseline() {
        let found = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let into = found.clone();
        let mut h = egui_kittest::Harness::new_ui(move |ui| {
            let look = strix_cad::TextLook::default();
            for text in ["q = 12 kN/m", "Ag", "x_1"] {
                let galley = ui.painter().layout_job(text_job(text, 100.0, Color32::BLACK, Color32::BLACK, &look));
                into.borrow_mut().push((text, galley_baseline(&galley), galley.size().y));
            }
        });
        h.run_steps(1);
        let found = found.borrow();
        assert!(!found.is_empty());
        for &(text, base, bottom) in found.iter() {
            let base = base.unwrap();
            assert!(base > bottom * 0.5 && base < bottom - 10.0, "{text}: baseline {base} of {bottom}");
        }
    }

    /// The owner: in CAD Output the maximum size's fields couldn't be changed. A typed value was
    /// dropped (the field showed the drawing's value again before it was applied) and the Height
    /// row fell below the ribbon.
    #[test]
    fn cad_output_fields_take_typed_values() {
        let mut app = WordApp::new(wordcraft_engine::Session::new(wordcraft_doc::Document::new()), crate::Services::default());
        app.session.run("document.setText", &json!({"text": ""})).unwrap();
        app.session.run("insert.cad", &json!({})).unwrap();
        app.run("ui.cadEdit", json!({})).unwrap();
        app.run("ui.cadScale", json!({"max": {"width": 150, "height": 120}})).unwrap();
        let mut h = egui_kittest::Harness::builder().with_accessibility_check(false).with_size(egui::vec2(1440.0, 900.0)).build_ui_state(
            |ui, app: &mut WordApp| {
                let ctx = ui.ctx().clone();
                app.logic(&ctx);
                app.ui(ui);
            },
            app,
        );
        h.run_steps(2);
        h.state_mut().ui.tab = "CAD Output".into();
        h.run_steps(4);
        // Every field is inside the ribbon: within its content height under the tabs (not under
        // the group names)
        let tabs = h.query_by_label("CAD Output").map(|n| n.rect().max.y).unwrap();
        let bottom = tabs + 4.0 + crate::widgets::CONTENT_H;
        for v in ["150 mm", "120 mm", "2.0 mm"] {
            let r = h.query_by_value(v).map(|n| n.rect()).unwrap();
            assert!(r.max.y <= bottom + 2.0, "{v} at {r:?}, the ribbon's buttons end at {bottom}");
        }
        type_into(&mut h, "150 mm", "80");
        type_into(&mut h, "120 mm", "60");
        let fit = h.state().cad.as_ref().and_then(|e| e.drawing.fit).unwrap();
        assert_eq!((fit.width, fit.height), (80.0, 60.0));
        type_into(&mut h, "2.0 mm", "3");
        assert_eq!(h.state().cad.as_ref().map(|e| e.drawing.padding.top), Some(3.0));
    }
}
