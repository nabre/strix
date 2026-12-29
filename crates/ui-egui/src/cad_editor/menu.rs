//! The sheet's context menu: its items, read from the editor's state, and the actions they run.

use super::{
    ArcMode, CadEditor, CircleMode, Kind, Order, Orient, SNAP_KINDS, SelectOption, SnapKind, Tool, Ui, WordApp, blocks, close, close_polyline,
    commit, delete_selection, json, reorder, snap_name,
};

/// What a context-menu item does; run once the menu has read the editor's state.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Act {
    Enter,
    Escape,
    Tool(Tool),
    Delete,
    Order(Order),
    Layer(String),
    Flip,
    Similar,
    Deselect,
    Option(SelectOption),
    SnapOnce(Option<SnapKind>),
    Toggle(&'static str),
    /// Every object snap on or off.
    AllSnaps(bool),
    Fit,
    Undo,
    Redo,
    Close,
    ClosePolyline,
    UndoVertex,
    /// Create Block (false) or Insert Block (true).
    Block(bool),
}

/// A command's name, for the menu's title and Repeat.
fn tool_name(tool: Tool) -> &'static str {
    match tool {
        Tool::Select => "Select",
        Tool::Line => "Line",
        Tool::LineTan => "Tangent line",
        Tool::Polyline => "Polyline",
        Tool::Rect => "Rectangle",
        Tool::Circle(CircleMode::Radius) => "Circle",
        Tool::Circle(CircleMode::Diameter) => "Circle, centre and diameter",
        Tool::Circle(CircleMode::TwoPoints) => "Circle, 2 points",
        Tool::Circle(CircleMode::ThreePoints) => "Circle, 3 points",
        Tool::Circle(CircleMode::TanTanRadius) => "Circle, tan tan radius",
        Tool::Circle(CircleMode::TanTanTan) => "Circle, tan tan tan",
        Tool::Arc(ArcMode::CentreStartEnd) => "Arc",
        Tool::Arc(ArcMode::ThreePoints) => "Arc, 3 points",
        Tool::Arc(ArcMode::StartCentreEnd) => "Arc, start centre end",
        Tool::Arc(ArcMode::StartEndRadius) => "Arc, start end radius",
        Tool::Point => "Point",
        Tool::Text => "Text",
        Tool::Dim(Orient::Aligned) => "Aligned dimension",
        Tool::Dim(Orient::Horizontal) => "Horizontal dimension",
        Tool::Dim(Orient::Vertical) => "Vertical dimension",
        Tool::DimAngle => "Angular dimension",
        Tool::DimContinue => "Continue dimension",
        Tool::DimBaseline => "Baseline dimension",
        Tool::Level => "Level mark",
        Tool::Strip => "Hatched strip",
        Tool::Slope => "Slope ticks",
        Tool::Hatch => "Hatch",
        Tool::Move => "Move",
        Tool::Copy => "Copy",
        Tool::Scale => "Scale",
        Tool::Rotate => "Rotate",
        Tool::Mirror => "Mirror",
        Tool::Offset => "Offset",
        Tool::Trim => "Trim",
        Tool::Extend => "Extend",
        Tool::Fillet => "Fillet",
        Tool::Chamfer => "Chamfer",
        Tool::Explode => "Explode",
        Tool::Join => "Join",
        Tool::MatchProp => "Match Properties",
        Tool::Stretch => "Stretch",
        Tool::ArrayRect => "Rectangular Array",
        Tool::ArrayPolar => "Polar Array",
        Tool::Constrain(m) => m.label(),
    }
}

type Item<'a> = dyn Fn(&mut Ui, &str, &str, bool, Act) + 'a;

/// One snap for the next point, no snap, and the snap settings (AutoCAD's Shift+right-click).
fn point_items(ed: &CadEditor, ui: &mut Ui, item: &Item) {
    for (_, k) in SNAP_KINDS {
        item(ui, snap_name(k), "", ed.snap_once == Some(Some(k)), Act::SnapOnce(Some(k)));
    }
    item(ui, "None", "", ed.snap_once == Some(None), Act::SnapOnce(None));
    ui.separator();
    ui.menu_button(tl!("Object snap settings"), |ui| {
        for (word, k) in SNAP_KINDS {
            let what: &'static str = match word {
                "end" => "snap.end",
                "mid" => "snap.mid",
                "center" => "snap.center",
                "node" => "snap.node",
                "quadrant" => "snap.quadrant",
                "intersection" => "snap.intersection",
                "perpendicular" => "snap.perpendicular",
                "tangent" => "snap.tangent",
                _ => "snap.nearest",
            };
            item(ui, snap_name(k), "", ed.snaps.on(k), Act::Toggle(what));
        }
    });
    item(ui, "Ortho", "F8", ed.ortho, Act::Toggle("ortho"));
}

/// The selection options (typed at the command line, or from here).
fn selection_items(ed: &CadEditor, ui: &mut Ui, item: &Item) {
    ui.menu_button(tl!("Selection options"), |ui| {
        item(ui, "All", "T", false, Act::Option(SelectOption::All));
        item(ui, "Fence", "F", false, Act::Option(SelectOption::Fence));
        item(ui, "Window polygon", "WP", false, Act::Option(SelectOption::WPolygon));
        item(ui, "Crossing polygon", "CP", false, Act::Option(SelectOption::CPolygon));
        item(ui, "Previous selection", "P", false, Act::Option(SelectOption::Previous));
        item(ui, "Undo the last step", "U", false, Act::Option(SelectOption::Undo));
        ui.separator();
        item(ui, "Remove (a click removes)", "R", ed.remove_mode, Act::Option(SelectOption::Remove));
        item(ui, "Add (a click adds)", "A", !ed.remove_mode, Act::Option(SelectOption::Add));
    });
}

/// The canvas's context menu, AutoCAD-style: a taken grip; a command (Enter, cancel, its
/// options, the snaps); objects selected (what to do with them); nothing (the drawing).
pub(super) fn menu(ed: &CadEditor, ui: &mut Ui) -> Option<Act> {
    ui.set_min_width(230.0);
    let act = std::cell::RefCell::new(None);
    let pick = |ui: &mut Ui, a: Act| {
        act.replace(Some(a));
        ui.close();
    };
    let item = |ui: &mut Ui, label: &str, keys: &str, checked: bool, a: Act| {
        if ui.add(egui::Button::new(tl!(label)).shortcut_text(keys).selected(checked)).clicked() {
            pick(ui, a);
        }
    };
    let title = |ui: &mut Ui, text: String| {
        ui.label(egui::RichText::new(text).strong().small());
    };
    if ed.menu_point {
        title(ui, tl!("Snap for the next point").to_string());
        point_items(ed, ui, &item);
    } else if ed.grip.is_some() {
        title(ui, tl!("Grip").to_string());
        item(ui, "Put the grip back", "Esc", false, Act::Escape);
        ui.separator();
        ui.menu_button(tl!("Snap for the next point (Shift+right-click)"), |ui| point_items(ed, ui, &item));
    } else if ed.tool != Tool::Select {
        let name = tl!(tool_name(ed.tool)).to_string();
        title(ui, name.clone());
        let n = ed.points.len();
        if ed.picking {
            if !ed.selection.is_empty() {
                item(ui, "Confirm the objects", "Enter", false, Act::Enter);
            }
        } else if n > 0 {
            item(ui, "Enter", "Enter", false, Act::Enter);
        }
        let cancel = if n > 0 { tl!("Cancel the step").to_string() } else { format!("{} {name}", tl!("Exit")) };
        if ui.add(egui::Button::new(cancel).shortcut_text("Esc")).clicked() {
            pick(ui, Act::Escape);
        }
        if ed.tool == Tool::Polyline && n > 0 {
            ui.separator();
            if n >= 3 {
                item(ui, "Close", "C", false, Act::ClosePolyline);
            }
            item(ui, "Undo the last vertex", "", false, Act::UndoVertex);
        }
        ui.separator();
        if ed.picking {
            selection_items(ed, ui, &item);
        } else {
            ui.menu_button(tl!("Snap for the next point (Shift+right-click)"), |ui| point_items(ed, ui, &item));
            item(ui, "Ortho", "F8", ed.ortho, Act::Toggle("ortho"));
        }
    } else if !ed.selection.is_empty() {
        let n = ed.selection.len();
        title(ui, if n == 1 { tl!("1 object selected").to_string() } else { format!("{n} {}", tl!("objects selected")) });
        item(ui, "Delete", "Del", false, Act::Delete);
        ui.separator();
        item(ui, "Move", "M", false, Act::Tool(Tool::Move));
        item(ui, "Copy", "CO", false, Act::Tool(Tool::Copy));
        let annotations = ed
            .selection
            .iter()
            .any(|&i| matches!(ed.drawing.entities.get(i).map(|e| &e.kind), Some(Kind::Dim { .. } | Kind::Angle { .. } | Kind::Level { .. })));
        if annotations {
            item(ui, "Flip", "", false, Act::Flip);
        }
        ui.separator();
        ui.menu_button(tl!("Draw order"), |ui| {
            item(ui, "Bring to Front", "", false, Act::Order(Order::Front));
            item(ui, "Send to Back", "", false, Act::Order(Order::Back));
            item(ui, "Bring Forward", "", false, Act::Order(Order::Forward));
            item(ui, "Send Backward", "", false, Act::Order(Order::Backward));
        });
        ui.menu_button(tl!("Move to layer"), |ui| {
            for l in &ed.drawing.layers {
                let on = ed.selection.iter().all(|&i| ed.drawing.entities.get(i).is_some_and(|e| e.layer == l.name));
                if ui.add(egui::Button::new(&l.name).selected(on)).clicked() {
                    pick(ui, Act::Layer(l.name.clone()));
                }
            }
        });
        ui.separator();
        item(ui, "Create Block…", "B", false, Act::Block(false));
        if !ed.drawing.blocks.is_empty() {
            item(ui, "Insert Block…", "I", false, Act::Block(true));
        }
        item(ui, "Select Similar", "", false, Act::Similar);
        item(ui, "Deselect All", "Esc", false, Act::Deselect);
        item(ui, "Properties", "", ed.panel, Act::Toggle("props"));
    } else {
        if let Some(last) = ed.last_tool {
            let label = format!("{} {}", tl!("Repeat"), tl!(tool_name(last)));
            if ui.add(egui::Button::new(label).shortcut_text("Enter")).clicked() {
                pick(ui, Act::Tool(last));
            }
        }
        item(ui, "Undo", "Ctrl+Z", false, Act::Undo);
        item(ui, "Redo", "Ctrl+Y", false, Act::Redo);
        ui.separator();
        item(ui, "Select All", "Ctrl+A", false, Act::Option(SelectOption::All));
        selection_items(ed, ui, &item);
        if !ed.drawing.blocks.is_empty() {
            item(ui, "Insert Block…", "I", false, Act::Block(true));
        }
        ui.separator();
        item(ui, "Zoom Fit", "", false, Act::Fit);
        ui.menu_button(tl!("Object snap settings"), |ui| {
            for (word, k) in SNAP_KINDS {
                let what: &'static str = match word {
                    "end" => "snap.end",
                    "mid" => "snap.mid",
                    "center" => "snap.center",
                    "node" => "snap.node",
                    "quadrant" => "snap.quadrant",
                    "intersection" => "snap.intersection",
                    "perpendicular" => "snap.perpendicular",
                    "tangent" => "snap.tangent",
                    _ => "snap.nearest",
                };
                item(ui, snap_name(k), "", ed.snaps.on(k), Act::Toggle(what));
            }
        });
        item(ui, "Snap", "", ed.snap, Act::Toggle("snap"));
        item(ui, "Ortho", "F8", ed.ortho, Act::Toggle("ortho"));
        item(ui, "Grid", "", ed.grid, Act::Toggle("grid"));
        item(ui, "Properties", "", ed.panel, Act::Toggle("props"));
        ui.separator();
        item(ui, "Close Drawing", "", false, Act::Close);
    }
    act.into_inner()
}

/// Runs a context-menu choice.
pub(super) fn apply(app: &mut WordApp, a: Act) {
    let mut done = None;
    match a {
        Act::Delete => delete_selection(app),
        Act::Order(o) => reorder(app, o),
        Act::Layer(name) => {
            let _ = app.run("ui.cadLayer", json!({"layer": name}));
        }
        Act::Flip => {
            let _ = app.run("ui.cadFlip", json!({}));
        }
        Act::Undo => {
            let _ = app.run("edit.undo", json!({}));
        }
        Act::Redo => {
            let _ = app.run("edit.redo", json!({}));
        }
        Act::Close => close(app),
        Act::Toggle(what) => {
            let _ = app.run("ui.cadToggle", json!({"what": what}));
        }
        Act::AllSnaps(on) => {
            let _ = app.run("ui.cadToggle", json!({"what": if on { "snaps.on" } else { "snaps.off" }}));
        }
        other => {
            let Some(ed) = app.cad.as_mut() else { return };
            match other {
                Act::Enter => done = ed.enter(),
                Act::Escape => done = ed.escape(),
                Act::Tool(t) => ed.set_tool(t),
                Act::Similar => {
                    let ids = ed.drawing.similar(&ed.selection);
                    ed.pick_into(ids, false);
                }
                Act::Deselect => ed.clear_selection(),
                Act::Option(o) => ed.run_option(o),
                Act::SnapOnce(k) => ed.snap_once = Some(k),
                Act::Fit => ed.fitted = false,
                Act::ClosePolyline => done = close_polyline(ed),
                Act::UndoVertex => {
                    ed.points.pop();
                }
                Act::Block(insert) => blocks::open_dialog(ed, insert),
                _ => {}
            }
        }
    }
    if let Some(d) = done {
        commit(app, &d);
    }
}
