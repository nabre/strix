//! Tests of the Structure Editor pane.

use super::gesture::{grabbed, slid, split_step};
use super::*;
use egui_kittest::kittest::Queryable;
use wordcraft_engine::Session;

fn resolved(app: &mut WordApp) -> Structure {
    let info = app.session.run("structure.get", &json!({})).unwrap();
    serde_json::from_value(info["resolved"].clone()).unwrap()
}

/// Moves keep an expression one without piling up steps; a slid load keeps its `at`'s
/// expression and writes nothing when it did not move; a grabbed node lands on the grid.
#[test]
fn moves_keep_expressions_without_piling_up_steps() {
    let l = Num::expr("L");
    let once = shifted(&l, 0.5);
    assert_eq!(once.expr.as_deref(), Some("L + 0.5"));
    let twice = shifted(&once, 0.5);
    assert_eq!(twice.expr.as_deref(), Some("L + 1"));
    let back = shifted(&shifted(&twice, -0.5), -0.5);
    assert_eq!(back.expr.as_deref(), Some("L"), "back to the expression itself");
    assert_eq!(shifted(&back, -0.25).expr.as_deref(), Some("L - 0.25"));
    assert_eq!(shifted(&Num::expr("L - 0.25"), 1.0).expr.as_deref(), Some("L + 0.75"));
    // A number that is not a move's step stays inside the expression.
    assert_eq!(split_step("L/2 + 1 - x"), ("L/2 + 1 - x", 0.0));
    assert_eq!(split_step("2 * (a + 1)"), ("2 * (a + 1)", 0.0));
    assert_eq!(split_step("L/2 - 0.5"), ("L/2", -0.5));
    assert_eq!(shifted(&Num::new(2.0), 0.5).value, 2.5);
    assert_eq!(shifted(&l, f64::NAN).expr.as_deref(), Some("L"));
    // Sliding a load along its member.
    let st = Structure {
        nodes: vec![
            strix_structure::Node { id: "A".into(), ..Default::default() },
            strix_structure::Node { id: "B".into(), x: Num::new(6.0), ..Default::default() },
        ],
        members: vec![strix_structure::Member { id: "1".into(), a: "A".into(), b: "B".into(), ..Default::default() }],
        loads: vec![
            Load::Force { node: None, member: Some("1".into()), at: Num::expr("L/2"), value: Num::new(10.0), angle: Num::new(-90.0) },
            Load::Moment { node: None, member: Some("1".into()), at: Num::new(2.0), value: Num::new(5.0) },
        ],
        ..Structure::default()
    };
    assert!(slid(&st, 0, 3.0, 3.0).is_none(), "no move, no change");
    let lj = slid(&st, 0, 3.0, 3.5).unwrap();
    assert_eq!(lj["at"], json!("L/2 + 0.5"), "{lj}");
    assert_eq!(lj["value"], json!(10.0), "{lj}");
    let lj = slid(&st, 1, 2.0, 1.5).unwrap();
    assert_eq!(lj["at"], json!(1.5), "{lj}");
    assert!(slid(&st, 7, 0.0, 1.0).is_none());
    // Dragging with the grid on: the node grabbed lands on it.
    let state = State::default();
    assert_eq!(step((0.0, 0.0), (0.6, 0.1), Some((0.3, 0.0)), &state), (0.7, 0.0));
    assert_eq!(step((0.0, 0.0), (0.6, 0.1), None, &state), (0.5, 0.0));
    assert_eq!(grabbed(&st, &Sel::Member("1".into()), (5.0, 0.0)), Some((6.0, 0.0)), "the nearer end");
    let free = State { snap: false, ..State::default() };
    assert_eq!(step((0.0, 0.0), (0.6, 0.1), Some((0.3, 0.0)), &free), (0.6, 0.1));
}

/// A change of length unit converts the structure (1 m is 100 cm): the view and the grid
/// follow, so the sheet shows the same thing.
#[test]
fn a_change_of_unit_rescales_the_view_and_the_grid() {
    let mut st = Structure::default();
    let mut state = State { view: Some((3.0, 1.0, 50.0)), grid: 0.5, ..State::default() };
    state.prune(&st);
    assert_eq!(state.view, Some((3.0, 1.0, 50.0)));
    st.length_unit = strix_structure::LengthUnit::Cm;
    state.prune(&st);
    let (cx, cy, px) = state.view.unwrap();
    assert!((cx - 300.0).abs() < 1e-9 && (cy - 100.0).abs() < 1e-9 && (px - 0.5).abs() < 1e-12);
    assert!((state.grid - 50.0).abs() < 1e-9);
    st.length_unit = strix_structure::LengthUnit::M;
    state.prune(&st);
    assert!((state.grid - 0.5).abs() < 1e-12);
}

/// Loads are selected by index: when their number changes, they leave the selection.
#[test]
fn selected_loads_go_when_the_loads_are_renumbered() {
    let mut app = WordApp::new(Session::new(wordcraft_doc::Document::new()), crate::Services::default());
    app.run("structure.insert", json!({"template": "frame"})).unwrap();
    let mut st = resolved(&mut app);
    let mut state = State { sel: vec![Sel::Load(0), Sel::Node("A".into())], ..State::default() };
    state.prune(&st);
    assert_eq!(state.sel.len(), 2, "first look: kept");
    state.gesture = Some(Gesture::Slide { load: 0, start: 0.0, at: 1.0 });
    st.loads.remove(0);
    state.prune(&st);
    assert_eq!(state.sel, vec![Sel::Node("A".into())]);
    assert!(state.gesture.is_none());
}

/// The full-page editor: Esc goes one step at a time and leaves only with nothing selected;
/// the arrows move the selection; Ctrl+A selects on the sheet, not in the document; Ctrl+Z
/// undoes there although the page had the keyboard when the editor opened.
#[test]
fn the_editor_takes_its_keys_one_step_at_a_time() {
    let mut a = WordApp::new(Session::new(wordcraft_doc::Document::new()), crate::Services::default());
    a.run("view.commentsPane", json!({"value": false})).unwrap();
    a.run("structure.insert", json!({"template": "beam"})).unwrap();
    a.run("ui.structureEdit", json!({})).unwrap();
    // As after a double-click on the page: its focus flag is still on.
    a.canvas.focused = true;
    // The tables' boxes have no accessible names yet (as in the pane): keys only here.
    let mut h = egui_kittest::Harness::builder()
        .with_size(egui::vec2(1440.0, 1000.0))
        .with_step_dt(1.0 / 60.0)
        .with_accessibility_check(false)
        .build_ui_state(
            |ui, app: &mut WordApp| {
                let ctx = ui.ctx().clone();
                app.logic(&ctx);
                app.ui(ui);
            },
            a,
        );
    h.run_steps(4);
    assert!(h.state().structure_edit.is_some());
    let xb = |h: &mut egui_kittest::Harness<'_, WordApp>| resolved(h.state_mut()).node("B").unwrap().x.value;
    let x0 = xb(&mut h);
    // Ctrl+A selects the structure's nodes and members: the editor stays open.
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.run_steps(2);
    assert!(h.state().structure_edit.is_some(), "Ctrl+A stays in the editor");
    // The arrow moves the selection by the grid.
    h.key_press(egui::Key::ArrowRight);
    h.run_steps(2);
    assert!((xb(&mut h) - x0 - 0.5).abs() < 1e-9, "moved by the grid");
    // Esc clears the selection only.
    h.key_press(egui::Key::Escape);
    h.run_steps(2);
    assert!(h.state().structure_edit.is_some(), "the first Esc deselects");
    // Ctrl+Z undoes the move in the editor.
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
    h.run_steps(2);
    assert!((xb(&mut h) - x0).abs() < 1e-9, "undone");
    assert!(h.state().structure_edit.is_some(), "the structure stays selected");
    // Nothing left to cancel: Esc goes back to the page.
    h.key_press(egui::Key::Escape);
    h.run_steps(2);
    assert!(h.state().structure_edit.is_none(), "the second Esc leaves");
    assert!(h.state().canvas.focused, "the page takes the keyboard again");
}

/// The CAD editor does not open over the structure editor.
#[test]
fn one_editor_at_a_time() {
    let mut a = WordApp::new(Session::new(wordcraft_doc::Document::new()), crate::Services::default());
    a.run("structure.insert", json!({"template": "beam"})).unwrap();
    a.run("ui.structureEdit", json!({})).unwrap();
    assert!(crate::cad_editor::open(&mut a).is_err());
    assert!(a.cad.is_none());
}

/// The empty pane inserts a structure and opens the full-page editor on it; the pane shows it
/// and its classification.
#[test]
fn the_pane_inserts_and_shows_a_structure() {
    let app = WordApp::new(Session::new(wordcraft_doc::Document::new()), crate::Services::default());
    let mut h = egui_kittest::Harness::builder().with_size(egui::vec2(440.0, 1400.0)).build_ui_state(|ui, app: &mut WordApp| pane(app, ui), app);
    h.run_steps(2);
    h.get_by_label(ts("Simply Supported Beam")).click();
    h.run_steps(3);
    assert!(h.state().structure_edit.is_some(), "the full-page editor is open");
    h.get_by_label(ts("Isostatic"));
    h.get_by_label(&format!("{} (1)", ts("Loads")));
}

/// The selection: a window takes what is inside it, a group moves together keeping
/// expressions, the arrows move it by the grid, Delete removes it with what uses it, and a
/// load on a member is picked before the member.
#[test]
fn the_selection_moves_and_removes_together() {
    let mut app = WordApp::new(Session::new(wordcraft_doc::Document::new()), crate::Services::default());
    app.run("structure.insert", json!({"template": "frame"})).unwrap();
    let rect = Rect::from_min_size(pos2(0.0, 0.0), vec2(600.0, 500.0));
    let st = resolved(&mut app);
    let (cx, cy, s) = fit(&st, rect);
    let v = View { rect, cx, cy, s };
    // The window round the top of the frame takes B, C and the beam between them.
    let (b, c) = (st.node("B").unwrap(), st.node("C").unwrap());
    let r = Rect::from_two_pos(v.to_screen(b.x.value - 0.3, b.y.value + 0.3), v.to_screen(c.x.value + 0.3, c.y.value - 0.3));
    let got = inside(&st, v, r);
    assert!(got.contains(&Sel::Node("B".into())) && got.contains(&Sel::Node("C".into())), "{got:?}");
    assert!(got.iter().any(|s| matches!(s, Sel::Member(_))), "{got:?}");
    assert!(!got.contains(&Sel::Node("A".into())), "{got:?}");
    // Moving the beam moves both its nodes; an expression stays one.
    let beam = got.iter().find(|s| matches!(s, Sel::Member(_))).cloned().unwrap();
    assert_eq!(moved_nodes(&st, std::slice::from_ref(&beam)), vec!["B".to_string(), "C".to_string()]);
    let mut src = st.clone();
    src.nodes[1].y = Num::expr("H");
    let out: Structure = serde_json::from_value(moved(&src, &["B".into()], 0.0, 0.5)).unwrap();
    assert_eq!(out.node("B").unwrap().y.expr.as_deref(), Some("H + 0.5"));
    let out: Structure = serde_json::from_value(moved(&src, &["C".into()], -0.25, 0.0)).unwrap();
    assert!((out.node("C").unwrap().x.value - (c.x.value - 0.25)).abs() < 1e-9);
    // The document takes the move as one change.
    let ys = |app: &mut WordApp| {
        let st = resolved(app);
        (st.node("B").unwrap().y.value, st.node("C").unwrap().y.value)
    };
    let before = ys(&mut app);
    app.run("structure.set", json!({"structure": moved(&st, &moved_nodes(&st, &[beam]), 0.0, 1.0)})).unwrap();
    let after = ys(&mut app);
    assert!((after.0 - before.0 - 1.0).abs() < 1e-9 && (after.1 - before.1 - 1.0).abs() < 1e-9, "{before:?} → {after:?}");
    // Removing B takes its members, and the force on it.
    let st = resolved(&mut app);
    let kept: Structure = serde_json::from_value(without(&st, &[Sel::Node("B".into())])).unwrap();
    assert!(kept.node("B").is_none() && kept.members.iter().all(|m| m.a != "B" && m.b != "B"), "{:?}", kept.members);
    assert!(kept.loads.len() < st.loads.len(), "{:?}", kept.loads);
    // The distributed load on the beam is picked inside its band, the beam on its line.
    let (cx, cy, s) = fit(&st, rect);
    let v = View { rect, cx, cy, s };
    let (b, c) = (st.node("B").unwrap(), st.node("C").unwrap());
    let mid = v.to_screen((b.x.value + c.x.value) / 2.0, b.y.value);
    assert!(matches!(pick(&st, v, mid), Some(Sel::Member(_))), "{:?}", pick(&st, v, mid));
    assert!(matches!(pick(&st, v, mid - vec2(0.0, 4.0 * MM)), Some(Sel::Load(_))), "{:?}", pick(&st, v, mid - vec2(0.0, 4.0 * MM)));
    // Hostile picks never panic.
    let _ = pick(&st, v, pos2(f32::NAN, f32::INFINITY));
    let _ = inside(&st, v, Rect::NOTHING);
}

/// A double-click on a structure opens its editor in place of the page; Close Editor, or
/// the command, comes back to the tab that was open.
#[test]
fn double_click_on_a_structure_opens_the_editor() {
    use egui::{Event, PointerButton};
    let mut a = WordApp::new(Session::new(wordcraft_doc::Document::new()), crate::Services::default());
    a.run("view.commentsPane", json!({"value": false})).unwrap();
    a.run("structure.insert", json!({"template": "beam"})).unwrap();
    // The new structure is selected: it starts at the selection's anchor.
    let at_obj = a.session.sel.anchor.clone();
    let mut h = egui_kittest::Harness::builder().with_size(egui::vec2(1440.0, 2200.0)).with_step_dt(1.0 / 60.0).build_ui_state(
        |ui, app: &mut WordApp| {
            let ctx = ui.ctx().clone();
            app.logic(&ctx);
            app.ui(ui);
        },
        a,
    );
    for _ in 0..6 {
        h.step();
    }
    let hint = h.state().session.page_hint;
    let obj = h.state_mut().session.layout().object(&at_obj, hint).expect("structure laid out");
    let (x, y) = (obj.rect.x + obj.rect.w / 2.0, obj.rect.y + obj.rect.h / 2.0);
    let at = crate::canvas::page_to_screen(h.state_mut(), obj.page, x, y).expect("structure on screen");
    h.event(Event::PointerMoved(at));
    for _ in 0..2 {
        h.event(Event::PointerButton { pos: at, button: PointerButton::Primary, pressed: true, modifiers: Default::default() });
        h.step();
        h.event(Event::PointerButton { pos: at, button: PointerButton::Primary, pressed: false, modifiers: Default::default() });
        h.step();
    }
    assert!(h.state().structure_edit.is_some(), "the editor is open");
    assert_eq!(h.state().ui.tab, EDITOR_TAB, "its tab of tools comes up");
    for _ in 0..3 {
        h.step();
    }
    h.state_mut().run("ui.structureClose", json!({})).unwrap();
    h.step();
    assert!(h.state().structure_edit.is_none());
    assert_ne!(h.state().ui.tab, EDITOR_TAB);
}

/// The editor's tab drives its tools, snapping, grid, view and dimensions by command.
#[test]
fn the_editor_tab_commands_set_the_tools() {
    let mut a = WordApp::new(Session::new(wordcraft_doc::Document::new()), crate::Services::default());
    let ctx = egui::Context::default();
    a.ctx = Some(ctx.clone());
    a.run("structure.insert", json!({"template": "beam"})).unwrap();
    a.run("ui.structureEdit", json!({})).unwrap();
    assert_eq!(a.ui.tab, EDITOR_TAB);
    assert_eq!(tools(&ctx).tool, "select");
    for name in [
        "rotate",
        "node",
        "member",
        "fixed",
        "pin",
        "roller",
        "rollerCircle",
        "link",
        "slider",
        "hinge",
        "force",
        "couple",
        "distributed",
        "erase",
        "select",
    ] {
        a.run("ui.structureTool", json!({"tool": name})).unwrap();
        assert_eq!(tools(&ctx).tool, name);
    }
    assert!(a.run("ui.structureTool", json!({"tool": "nope"})).is_err());
    assert!(tools(&ctx).snap && tools(&ctx).dims);
    a.run("ui.structureSnap", json!({})).unwrap();
    a.run("ui.structureDimensions", json!({"on": false})).unwrap();
    assert!(!tools(&ctx).snap && !tools(&ctx).dims);
    a.run("ui.structureGrid", json!({"size": 0.25})).unwrap();
    assert!((tools(&ctx).grid - 0.25).abs() < 1e-12);
    for bad in [json!({"size": -1.0}), json!({"size": "x"}), json!({})] {
        assert!(a.run("ui.structureGrid", bad).is_err());
    }
    a.run("ui.structureFit", json!({})).unwrap();
    a.run("ui.structureClose", json!({})).unwrap();
    assert_ne!(a.ui.tab, EDITOR_TAB);
}

/// Clicks on the sheet with each tool change the structure as they say.
#[test]
fn tools_edit_the_structure() {
    let mut app = WordApp::new(Session::new(wordcraft_doc::Document::new()), crate::Services::default());
    app.run("structure.insert", json!({"template": "beam"})).unwrap();
    let rect = Rect::from_min_size(pos2(0.0, 0.0), vec2(400.0, 300.0));
    let st = resolved(&mut app);
    let (cx, cy, s) = fit(&st, rect);
    let v = View { rect, cx, cy, s };
    // A member from B (6, 0) to (8, 2): a new node C.
    let mut state = State { tool: Tool::Member, ..State::default() };
    click(&mut app, &st, v, v.to_screen(6.0, 0.0), &mut state);
    click(&mut app, &st, v, v.to_screen(8.0, 2.0), &mut state);
    let st = resolved(&mut app);
    assert_eq!(st.members.len(), 2, "{:?}", st.members);
    assert!(st.nodes.iter().any(|n| n.id == "C" && n.x.value == 8.0 && n.y.value == 2.0), "{:?}", st.nodes);
    // A fixed support at A, a force on member 1 at 3 m.
    state.tool = Tool::Support(SupportKind::Fixed);
    click(&mut app, &st, v, v.to_screen(0.0, 0.0), &mut state);
    state.tool = Tool::Force;
    click(&mut app, &st, v, v.to_screen(3.0, 0.0), &mut state);
    let st = resolved(&mut app);
    assert_eq!(st.supports.iter().find(|s| s.node == "A").map(|s| s.kind), Some(SupportKind::Fixed));
    assert!(
        st.loads.iter().any(|l| matches!(l, Load::Force { member: Some(m), at, .. } if m == "1" && (at.value - 3.0).abs() < 1e-9)),
        "{:?}",
        st.loads
    );
    // Erase removes the new node with its member.
    state.tool = Tool::Erase;
    click(&mut app, &st, v, v.to_screen(8.0, 2.0), &mut state);
    let st = resolved(&mut app);
    assert_eq!(st.members.len(), 1);
    // Typed numbers: plain numbers (decimal commas too) or expressions.
    assert_eq!(num_json("2,5"), json!(2.5));
    assert_eq!(num_json("L/2"), json!("L/2"));
}

/// Graphical vector rotation (`Tool::Rotate` protractor + `DistAngle` & `SupportAngle` grips),
/// `Tool::Erase` on loads and support symbols, `Tool::Hinge` on member ends, and immediate
/// selection of newly placed loads.
#[test]
fn rotate_tool_and_grips_incline_vectors_and_supports() {
    let mut app = WordApp::new(Session::new(wordcraft_doc::Document::new()), crate::Services::default());
    app.run("structure.insert", json!({"template": "beam"})).unwrap();
    let rect = Rect::from_min_size(pos2(0.0, 0.0), vec2(600.0, 400.0));
    let st = resolved(&mut app);
    let (cx, cy, s) = fit(&st, rect);
    let v = View { rect, cx, cy, s };

    // Adding a force with Tool::Force selects the new load right away.
    let mut state = State { tool: Tool::Force, ..State::default() };
    click(&mut app, &st, v, v.to_screen(3.0, 0.0), &mut state);
    let st = resolved(&mut app);
    assert_eq!(state.sel, vec![Sel::Load(1)]);

    // Tool::Rotate: clicking at −45° on the active protractor rim sets the force to −45°.
    state.tool = Tool::Rotate;
    let center = v.to_screen(3.0, 0.0);
    let at_m45 = rotate::ring_pos(center, rotate::PROTRACTOR_R, -45.0);
    click(&mut app, &st, v, at_m45, &mut state);
    let st = resolved(&mut app);
    assert!(matches!(&st.loads[1], Load::Force { angle, .. } if (angle.value - (-45.0)).abs() < 1e-6), "{:?}", st.loads[1]);

    // Distributed load inclination grip (`Grip::DistAngle(0)`): dragging tail up-left inclines arrows down-right (−60°).
    let src: Structure = serde_json::from_value(app.session.run("structure.get", &json!({})).unwrap()["structure"].clone()).unwrap();
    let tail_120 = rotate::ring_pos(v.to_screen(3.0, 0.0), 40.0, 120.0);
    grips::commit(&mut app, &src, &st, v, &mut state, &grips::Grip::DistAngle(0), tail_120, false);
    let st = resolved(&mut app);
    assert!(matches!(&st.loads[0], Load::Distributed { angle, .. } if (angle.value - (-60.0)).abs() < 1e-6), "{:?}", st.loads[0]);

    // Support angle grip (`Grip::SupportAngle("B")`): dragging ground to the right of B sets support angle to +90°.
    let src: Structure = serde_json::from_value(app.session.run("structure.get", &json!({})).unwrap()["structure"].clone()).unwrap();
    let right_of_b = v.to_screen(6.0, 0.0) + vec2(30.0, 0.0);
    grips::commit(&mut app, &src, &st, v, &mut state, &grips::Grip::SupportAngle("B".into()), right_of_b, false);
    let st = resolved(&mut app);
    assert_eq!(st.supports.iter().find(|sup| sup.node == "B").map(|sup| sup.angle.value), Some(90.0));

    // Tool::Hinge near end A of member 1 (away from node A itself) toggles hingeA.
    state.tool = Tool::Hinge;
    let near_a = v.to_screen(0.0, 0.0) + vec2(PICK + 6.0, 0.0);
    click(&mut app, &st, v, near_a, &mut state);
    let st = resolved(&mut app);
    assert!(st.member("1").unwrap().hinge_a);

    // Tool::Erase on the force's shaft removes only that force, keeping member 1 intact.
    state.tool = Tool::Erase;
    let shape = load_shape(&st, v, 1).unwrap();
    let [a, b] = shape.as_slice() else { panic!("a force's shape is its two ends, got {shape:?}") };
    let force_shaft = pos2(0.5 * (a.x + b.x), 0.5 * (a.y + b.y));
    click(&mut app, &st, v, force_shaft, &mut state);
    let st = resolved(&mut app);
    assert_eq!(st.loads.len(), 1);
    assert_eq!(st.members.len(), 1);

    // Tool::Erase on node A's Pin support symbol (below node A) removes only the support, keeping node A.
    let on_pin = v.to_screen(0.0, 0.0) + vec2(0.0, 3.8 * MM);
    click(&mut app, &st, v, on_pin, &mut state);
    let st = resolved(&mut app);
    assert!(st.node("A").is_some(), "node A stays");
    assert!(st.supports.iter().all(|s| s.node != "A"), "pin support removed");
}
