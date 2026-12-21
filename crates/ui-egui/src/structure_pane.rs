//! The Structure Editor pane (Structures › Editor, `view.structurePane`, `docs/structures.md`):
//! draws the selected structure on a sheet with a grid and lets it be built with the mouse
//! (nodes, members, supports, hinges, loads; snapping to the grid and to nodes, coordinates typed
//! as in the CAD editor: `x, y` or `@dx, dy`), then edited in the selection's properties and in
//! the tables of nodes, members, supports and loads, whose numbers may be calculation parameters.
//! Every change goes through the `structure.*` commands, so it is undoable and scriptable.

use egui::{Align2, Color32, FontId, Pos2, Rect, RichText, Sense, Shape, Stroke, Ui, pos2, vec2};
use serde_json::{Value, json};
use strix_plot::{PlotAnchor, PlotPrim};
use strix_structure::{Load, Num, Structure, SupportKind};

use crate::{WordApp, theme::Tokens};

mod edits;
mod gesture;
mod grips;
mod inspector;
mod menu;
mod paint;
mod pick;
mod rotate;
mod tables;
#[cfg(test)]
mod tests;

use gesture::{RotState, drag, gesture_rotation_state, keys, moved, moved_nodes, shifted, step, without};
use inspector::{KINDS, edit_box, inspector, kind_label, load_title, num_json, num_text, prop_label, props, rescale, section, unit_or_resolved};
pub(crate) use inspector::{MAX_GRID, MIN_GRID, named_box};
use paint::{paint_sheet, round, short};
use pick::{
    MM, View, along, fit, hits, inside, load_on_member, load_shape, pick, pick_erase, pick_load, pick_member, pick_member_end, pick_node,
    pick_support_node, round_at, seg_dist, snap, snap_member_end, support_rect,
};
use tables::{destructive, loads_table, tables, ts};

/// Screen pixels per paper millimetre on the sheet (the symbols' and texts' sizes).
const PX_PER_MM: f32 = 4.0;
/// How near (px) the pointer snaps to a node or picks something.
const PICK: f32 = 10.0;

/// What a click on the sheet does.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
enum Tool {
    #[default]
    Select,
    Rotate,
    Node,
    Member,
    Support(SupportKind),
    Hinge,
    Force,
    Couple,
    Distributed,
    Erase,
}

/// What `Tool::Erase` would delete at the pointer.
#[derive(Clone, Debug, PartialEq, Eq)]
enum EraseTarget {
    Load(usize),
    Support(String),
    Node(String),
    Member(String),
}

/// The tools as `ui.structureTool` names them.
const TOOL_NAMES: [(Tool, &str); 15] = [
    (Tool::Select, "select"),
    (Tool::Rotate, "rotate"),
    (Tool::Node, "node"),
    (Tool::Member, "member"),
    (Tool::Support(SupportKind::Fixed), "fixed"),
    (Tool::Support(SupportKind::Pin), "pin"),
    (Tool::Support(SupportKind::RollerCircle), "rollerCircle"),
    (Tool::Support(SupportKind::Roller), "roller"),
    (Tool::Support(SupportKind::Link), "link"),
    (Tool::Support(SupportKind::Slider), "slider"),
    (Tool::Hinge, "hinge"),
    (Tool::Force, "force"),
    (Tool::Couple, "couple"),
    (Tool::Distributed, "distributed"),
    (Tool::Erase, "erase"),
];

impl Tool {
    fn name(self) -> &'static str {
        TOOL_NAMES.iter().find(|(t, _)| *t == self).map_or("select", |(_, n)| n)
    }

    fn from_name(name: &str) -> Option<Tool> {
        TOOL_NAMES.iter().find(|(_, n)| n.eq_ignore_ascii_case(name.trim())).map(|(t, _)| *t)
    }

    fn icon(self) -> &'static str {
        match self {
            Tool::Select => "cadSelect",
            Tool::Rotate => "structureRotate",
            Tool::Node => "structureNode",
            Tool::Member => "structureMember",
            Tool::Support(SupportKind::Fixed) => "structureFixed",
            Tool::Support(SupportKind::Pin) => "structurePin",
            Tool::Support(SupportKind::Roller) => "structureRoller",
            Tool::Support(SupportKind::RollerCircle) => "structureRollerCircle",
            Tool::Support(SupportKind::Link) => "structureLink",
            Tool::Support(SupportKind::Slider) => "structureSlider",
            Tool::Hinge => "structureHinge",
            Tool::Force => "structureForce",
            Tool::Couple => "structureCouple",
            Tool::Distributed => "structureDistributed",
            Tool::Erase => "cadDelete",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Tool::Select => "Select",
            Tool::Rotate => "Rotate",
            Tool::Node => "Node",
            Tool::Member => "Member",
            Tool::Support(SupportKind::Fixed) => "Fixed",
            Tool::Support(SupportKind::Pin) => "Pin",
            Tool::Support(SupportKind::Roller) => "Roller (triangle)",
            Tool::Support(SupportKind::RollerCircle) => "Roller",
            Tool::Support(SupportKind::Link) => "Link",
            Tool::Support(SupportKind::Slider) => "Slider",
            Tool::Hinge => "Internal hinge",
            Tool::Force => "Force",
            Tool::Couple => "Couple",
            Tool::Distributed => "Distributed",
            Tool::Erase => "Erase",
        }
    }

    /// Step-by-step guidance shown in the active command banner above the sheet.
    fn prompt(self, has_start: bool, has_rot: bool) -> &'static str {
        match self {
            Tool::Select => "Click, Shift+click or drag a window · Tab cycles overlapping items · R rotates vectors",
            Tool::Rotate if has_rot => "Drag on the protractor or click an angle to incline (Shift: 1° precision · arrows: ±15°)",
            Tool::Rotate => "Click a force, distributed load or support to incline it with the protractor",
            Tool::Node => "Click on the sheet (or type x, y below) to add a node",
            Tool::Member if has_start => "Click the end point (Shift: 0°/45°/90° · right-click or Esc finishes the chain)",
            Tool::Member => "Click the first point of the member (or type x, y / @L<α below)",
            Tool::Support(_) => "Click a node to place the support (or drag from the node to orient its angle)",
            Tool::Hinge => "Click a node or near a member's end to toggle an internal hinge",
            Tool::Force => "Click a node or member to add a force (or drag to aim its inclination)",
            Tool::Couple => "Click a node or member to add a couple",
            Tool::Distributed => "Click a member to apply a distributed load",
            Tool::Erase => "Click a load, support, member or node to erase it",
        }
    }
}

/// Something selected on the sheet.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Sel {
    Node(String),
    Member(String),
    /// A load, by its index.
    Load(usize),
}

/// What a drag with the primary button is doing.
#[derive(Clone, Debug, PartialEq)]
enum Gesture {
    /// Moving the selected nodes (and the ends of the selected members): the world point grabbed,
    /// where it is now, and the node grabbed (its position), which lands on the grid when snapping.
    Move { from: (f64, f64), to: (f64, f64), anchor: Option<(f64, f64)> },
    /// Sliding a load along its member: its index, where along the member it started and where
    /// it is now.
    Slide { load: usize, start: f64, at: f64 },
    /// A selection window, screen corners.
    Window { from: Pos2, to: Pos2 },
    /// A grip dragged (`grips.rs`), with where the pointer is.
    Grip { grip: grips::Grip, to: Pos2 },
    /// Rotating a vector or support on the protractor (`Tool::Rotate`).
    Rotate { target: rotate::RotTarget, grab_deg: f64, start_vis: f64, to: Pos2, moved: bool },
    /// Placing a force with `Tool::Force` and dragging to aim its inclination.
    AimForce { place: edits::Place, from: Pos2, to: Pos2 },
    /// Placing a support with `Tool::Support` and dragging to orient its angle.
    AimSupport { node: String, kind: SupportKind, from: Pos2, to: Pos2 },
}

/// The editor's state between frames.
#[derive(Clone, Debug)]
struct State {
    tool: Tool,
    /// The selection, in the order it was made.
    sel: Vec<Sel>,
    /// Index for cycling through overlapping hits (`Alt+Click` or `Tab`).
    cycle: usize,
    /// The drag under way.
    gesture: Option<Gesture>,
    /// The world point at the sheet's centre and pixels per unit; `None`: fit on the next frame.
    view: Option<(f64, f64, f64)>,
    /// The structure the view was fitted to (a new one fits again).
    fitted_for: String,
    /// A member being drawn: its first point.
    start: Option<(f64, f64)>,
    grid: f64,
    snap: bool,
    /// Dimensions, slopes and angles drawn on the sheet (the editor's view: the document draws
    /// them as Structures › Dimensions says).
    dims: bool,
    /// The coordinates typed.
    typed: String,
    /// How many loads the structure had when last seen: loads are selected by index, so a
    /// change in their number (an undo, a table, a command) drops them from the selection.
    loads: Option<usize>,
    /// The structure's length unit when last seen: when it changes the structure's numbers were
    /// converted, and the view and the grid are rescaled to show the same thing.
    unit: Option<strix_structure::LengthUnit>,
}

impl Default for State {
    fn default() -> Self {
        State {
            tool: Tool::Select,
            sel: Vec::new(),
            cycle: 0,
            gesture: None,
            view: None,
            fitted_for: String::new(),
            start: None,
            grid: 0.5,
            snap: true,
            dims: true,
            typed: String::new(),
            loads: None,
            unit: None,
        }
    }
}

impl State {
    /// The one thing selected, when only one is.
    fn primary(&self) -> Option<&Sel> {
        match self.sel.as_slice() {
            [one] => Some(one),
            _ => None,
        }
    }

    fn select(&mut self, s: Sel) {
        self.sel = vec![s];
    }

    fn has(&self, s: &Sel) -> bool {
        self.sel.contains(s)
    }

    /// Selects a newly appended load at `idx` (`prev_len`) and updates `self.loads` so `prune`
    /// keeps it selected on the next frame.
    fn select_new_load(&mut self, idx: usize) {
        self.loads = Some(idx + 1);
        self.select(Sel::Load(idx));
    }

    /// Updates load indices in the selection after load `removed` was deleted.
    fn on_load_removed(&mut self, removed: usize, prev_len: usize) {
        self.loads = Some(prev_len.saturating_sub(1));
        self.sel.retain_mut(|s| match s {
            Sel::Load(k) if *k == removed => false,
            Sel::Load(k) => {
                if *k > removed {
                    *k -= 1;
                }
                true
            }
            _ => true,
        });
    }

    /// Adds `s` to the selection, or takes it out (Shift or Ctrl and a click).
    fn toggle(&mut self, s: Sel) {
        match self.sel.iter().position(|x| *x == s) {
            Some(i) => {
                self.sel.remove(i);
            }
            None => self.sel.push(s),
        }
    }

    /// What no longer exists leaves the selection; loads too when their number changed, since
    /// an index may then name another load.
    fn prune(&mut self, st: &Structure) {
        if let Some(old) = self.unit
            && old != st.length_unit
        {
            rescale(self, old.si() / st.length_unit.si());
        }
        self.unit = Some(st.length_unit);
        let n = st.loads.len();
        let renumbered = self.loads.is_some_and(|k| k != n);
        self.loads = Some(n);
        self.sel.retain(|s| match s {
            Sel::Node(id) => st.node(id).is_some(),
            Sel::Member(id) => st.member(id).is_some(),
            Sel::Load(k) => !renumbered && *k < n,
        });
        if let Some(Gesture::Slide { load, .. }) = &self.gesture
            && (renumbered || *load >= n)
        {
            self.gesture = None;
        }
        if let Some(Gesture::Grip {
            grip: grips::Grip::Point(k) | grips::Grip::Tail(k) | grips::Grip::DistAngle(k) | grips::Grip::From(k) | grips::Grip::To(k),
            ..
        }) = &self.gesture
            && (renumbered || *k >= n)
        {
            self.gesture = None;
        }
        if let Some(Gesture::Rotate { target, .. }) = &self.gesture {
            let gone = match target {
                rotate::RotTarget::Force(k) | rotate::RotTarget::Distributed(k) => renumbered || *k >= n,
                rotate::RotTarget::Support(id) => !st.supports.iter().any(|s| s.node == *id),
            };
            if gone {
                self.gesture = None;
            }
        }
    }
}

fn state_id() -> egui::Id {
    egui::Id::unique("structure_editor_state")
}

/// `structure.get`, worked out once per document change and selection.
pub(crate) fn info(app: &mut WordApp, ui: &Ui) -> Option<Value> {
    let key = (app.session.document_id(), app.session.rev(), format!("{:?}", app.session.sel));
    let id = egui::Id::unique("structure_editor_info");
    type Cached = (u64, u64, String, Option<Value>);
    if let Some((d, r, s, v)) = ui.data(|d| d.get_temp::<Cached>(id))
        && (d, r, s.as_str()) == (key.0, key.1, key.2.as_str())
    {
        return v;
    }
    let v = app.session.run("structure.get", &json!({})).ok();
    ui.data_mut(|d| d.insert_temp::<Cached>(id, (key.0, key.1, key.2, v.clone())));
    v
}

pub(crate) fn pane(app: &mut WordApp, ui: &mut Ui) {
    let Some(info) = info(app, ui) else {
        empty_state(app, ui);
        return;
    };
    let (Ok(src), Ok(st)) =
        (serde_json::from_value::<Structure>(info["structure"].clone()), serde_json::from_value::<Structure>(info["resolved"].clone()))
    else {
        ui.label(RichText::new(ts("The structure can't be read.")).weak());
        return;
    };
    let mut state = ui.data(|d| d.get_temp::<State>(state_id())).unwrap_or_default();
    state.prune(&st);
    if ui
        .horizontal_wrapped(|ui| {
            if ui
                .button(RichText::new(ts("Edit in Full Page")).strong())
                .on_hover_text(ts("Open the structure in its editor, in place of the page (or double-click the structure)"))
                .clicked()
            {
                ui.data_mut(|d| d.insert_temp(state_id(), state.clone()));
                let _ = app.run("ui.structureEdit", json!({}));
                return true;
            }
            if ui.button(ts("Write Working")).on_hover_text(ts(WORKING_TIP)).clicked() {
                let _ = app.run("structure.working", working_labels());
            }
            false
        })
        .inner
    {
        return;
    }
    status_line(ui, &info);
    toolbar(ui, &mut state);
    active_command_bar(ui, &st, &mut state);
    let h = (ui.available_height() * 0.48).clamp(120.0, 440.0);
    sheet(app, ui, &src, &st, &mut state, h, false);
    typed_point(app, ui, &src, &st, &mut state);
    egui::ScrollArea::vertical().id_salt("structure_pane_scroll").show(ui, |ui| {
        inspector(app, ui, &info, &src, &st, &mut state);
    });
    ui.data_mut(|d| d.insert_temp(state_id(), state));
}

/// The structure editor in place of the page (double-click a structure, Structures › Edit
/// Structure, `ui.structureEdit`): the sheet as large as the window, the selection's properties
/// and the tables at the right. Esc with nothing selected, or Close Editor, goes back to the page.
pub(crate) fn editor(app: &mut WordApp, ui: &mut Ui) {
    let Some(info) = info(app, ui) else {
        // The structure is gone (undone, deleted) or no longer selected.
        close(app);
        return;
    };
    let (Ok(src), Ok(st)) =
        (serde_json::from_value::<Structure>(info["structure"].clone()), serde_json::from_value::<Structure>(info["resolved"].clone()))
    else {
        close(app);
        return;
    };
    // The page is not drawn meanwhile, so its focus flag (set only while it is) would stay on
    // and keep the program's shortcuts (Ctrl+Z, Ctrl+S…) from running.
    app.canvas.focused = false;
    let mut state = ui.data(|d| d.get_temp::<State>(state_id())).unwrap_or_default();
    state.prune(&st);
    let full = ui.available_rect_before_wrap();
    let side_w = 370.0_f32.min(full.width() * 0.42);
    let main = Rect::from_min_max(full.min, pos2(full.max.x - side_w, full.max.y));
    let side = Rect::from_min_max(pos2(full.max.x - side_w, full.min.y), full.max);
    let mut close_now = false;
    let mut esc_free = false;
    ui.scope_builder(egui::UiBuilder::new().max_rect(main.shrink(8.0)).layout(egui::Layout::top_down(egui::Align::Min)), |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(ts("Structure Editor")).heading().strong());
            ui.add_space(12.0);
            status_line(ui, &info);
        });
        order_hint(app, ui, &st, &mut state);
        active_command_bar(ui, &st, &mut state);
        // Its tools, Write Working and Close Editor are on its ribbon tab (EDITOR_TAB).
        let h = ui.available_height() - 34.0;
        esc_free = sheet(app, ui, &src, &st, &mut state, h, true);
        typed_point(app, ui, &src, &st, &mut state);
    });
    let tokens = Tokens::get(ui.ctx());
    ui.painter().rect_filled(side, 0.0, tokens.panel);
    ui.painter().vline(side.min.x, side.y_range(), Stroke::new(1.0, tokens.border));
    ui.scope_builder(egui::UiBuilder::new().max_rect(side.shrink(8.0)).layout(egui::Layout::top_down(egui::Align::Min)), |ui| {
        egui::ScrollArea::vertical().id_salt("structure_editor_side").show(ui, |ui| {
            inspector(app, ui, &info, &src, &st, &mut state);
        });
    });
    // Esc with nothing to cancel or deselect leaves the editor (the sheet's keys took it
    // otherwise, one step at a time).
    if esc_free && !egui::Popup::is_any_open(ui.ctx()) {
        close_now = true;
    }
    ui.data_mut(|d| d.insert_temp(state_id(), state));
    if close_now {
        close(app);
    }
}

/// Opens the full-page editor on the selected structure.
pub(crate) fn open(app: &mut WordApp) -> Result<(), String> {
    if !wordcraft_engine::cmd::structure::is_selected(&app.session) {
        return Err("select a structure first".into());
    }
    if app.cad.is_some() {
        return Err("close the CAD drawing first".into());
    }
    // A drawing of the structure's working (a free body, a stretch), which a change writes
    // again, opens the structure itself, which its changes are made to.
    wordcraft_engine::cmd::structure::select_base(&mut app.session);
    if app.structure_edit.is_none() {
        app.structure_edit = Some(app.ui.tab.clone());
    }
    app.ui.tab = EDITOR_TAB.to_string();
    Ok(())
}

/// Back to the page, on the tab that was open (unless another was chosen meanwhile), the page
/// taking the keyboard again.
pub(crate) fn close(app: &mut WordApp) {
    if let Some(tab) = app.structure_edit.take() {
        if app.ui.tab == EDITOR_TAB {
            app.ui.tab = tab;
        }
        app.canvas.want_focus = true;
    }
}

/// The ribbon tab that comes up with the full-page editor, holding its tools.
pub(crate) const EDITOR_TAB: &str = "Structure Editor";

/// The editor's tools and view, as its ribbon tab shows them.
pub(crate) struct Tools {
    /// The tool, as `ui.structureTool` names it.
    pub tool: &'static str,
    pub snap: bool,
    pub grid: f64,
    pub dims: bool,
}

/// The editor's tools and view now.
pub(crate) fn tools(ctx: &egui::Context) -> Tools {
    let s = ctx.data(|d| d.get_temp::<State>(state_id())).unwrap_or_default();
    Tools { tool: s.tool.name(), snap: s.snap, grid: s.grid, dims: s.dims }
}

/// Changes the editor's state kept between frames (the ribbon's commands).
fn with_state(app: &WordApp, f: impl FnOnce(&mut State)) -> Result<Value, String> {
    let ctx = app.ctx.as_ref().ok_or("no window")?;
    let s = ctx.data_mut(|d| {
        let mut s = d.get_temp::<State>(state_id()).unwrap_or_default();
        f(&mut s);
        d.insert_temp(state_id(), s.clone());
        s
    });
    ctx.request_repaint();
    Ok(json!({"tool": s.tool.name(), "snap": s.snap, "grid": s.grid, "dimensions": s.dims}))
}

/// UI commands (`ui.structure*`): `ui.structureEdit` opens the full-page editor (`ui.structureNew`,
/// `{"template"?}`: on a new structure),
/// `ui.structureClose` closes it; the editor's tab: `ui.structureTool` (`{"tool": "select" |
/// "node" | "member" | "fixed" | "pin" | "roller" | "rollerCircle" | "link" | "slider" | "hinge" |
/// "force" | "couple" | "distributed" | "erase"}`), `ui.structureSnap` and `ui.structureDimensions`
/// (`{"on"?: bool}`, without it they toggle), `ui.structureGrid` (`{"size": number}`) and
/// `ui.structureFit`.
pub(crate) fn command(app: &mut WordApp, id: &str, p: &Value) -> Result<Value, String> {
    let on = p.get("on").and_then(Value::as_bool);
    match id {
        "ui.structureEdit" => {
            open(app)?;
            Ok(json!({"open": true}))
        }
        "ui.structureNew" => {
            let template = p.get("template").and_then(Value::as_str).unwrap_or("beam");
            app.run("structure.insert", json!({"template": template}))?;
            open(app)?;
            Ok(json!({"open": true}))
        }
        "ui.structureClose" => {
            close(app);
            Ok(json!({"open": false}))
        }
        "ui.structureTool" => {
            let name = p.get("tool").and_then(Value::as_str).unwrap_or_default();
            let tool = Tool::from_name(name).ok_or_else(|| format!("unknown tool {name:?}"))?;
            with_state(app, |s| {
                s.tool = tool;
                s.start = None;
                s.gesture = None;
            })
        }
        "ui.structureSnap" => with_state(app, |s| s.snap = on.unwrap_or(!s.snap)),
        "ui.structureDimensions" => with_state(app, |s| s.dims = on.unwrap_or(!s.dims)),
        "ui.structureGrid" => {
            let size = p.get("size").and_then(Value::as_f64).filter(|v| v.is_finite() && *v > 0.0).ok_or("size: a positive number")?;
            with_state(app, |s| s.grid = size.clamp(MIN_GRID, MAX_GRID))
        }
        "ui.structureFit" => with_state(app, |s| s.view = None),
        _ => Err(format!("unknown command {id}")),
    }
}

fn empty_state(app: &mut WordApp, ui: &mut Ui) {
    ui.label(RichText::new(ts("Select a structure in the document to draw and edit it, or insert one.")).weak());
    ui.add_space(8.0);
    for (template, label) in TEMPLATES {
        if ui.button(ts(label)).clicked() {
            let _ = app.run("ui.structureNew", json!({"template": template}));
        }
    }
}

/// `structure.working`'s words in the interface's language.
pub(crate) fn working_labels() -> Value {
    json!({"labels": {
        "heading": ts("Working"),
        "loads": ts("Loads"),
        "reactions": ts("Reactions"),
        "signs": ts("Reactions are taken positive the way their arrows point in the free body: a negative one acts the other way."),
        "flipped": ts("From here on the negative reactions are taken the way they act, as the drawings show them, with positive values:"),
        "hyperstatic": ts("Hyperstatic: from the solution by the stiffness method"),
        "together": ts("From the equations solved together"),
        "force1": ts("Hyperstatic structure of degree 1, solved by the force method. Redundant: {X}. Without the constraint that gives it, the structure left (the released structure) is isostatic."),
        "force2": ts("Hyperstatic structure of degree 2, solved by the force method. Redundants: {X}. Without the constraints that give them, the structure left (the released structure) is isostatic."),
        "system0": ts("System 0, the released structure under the loads:"),
        "system": ts("System {i}, the released structure under only"),
        "congruence": ts("Congruence: where a constraint was taken away, the real structure doesn't move along its redundant. The displacements of the released structure by the principle of virtual work,"),
        "eiconst": ts("(EI constant: multiplied by EI; axial strains neglected):"),
        "eaconst": ts("(EA constant: multiplied by EA):"),
        "noaxial": ts("(axial strains neglected):"),
        "cramer": ts("Solved by Cramer's rule (δ_21 = δ_12):"),
        "forces": ts("Internal forces"),
        "conventions": ts("x from the member's first node; N positive in tension, T positive turning clockwise, M positive stretching the reference fibres."),
        "member": ts("Member"),
        "axial": ts("Axial forces"),
        "hinge": ts("part about the hinge"),
        "range": ts("x from {a} to {b}"),
        "stretch": ts("Stretch"),
        "values": ts("Values at the ends of the stretch:"),
        "valuesMax": ts("Values at the ends of the stretch and at M's extremes:"),
        "unsolved": ts("The structure can't be solved: its working will be written again as soon as it can."),
    }})
}

/// The ready-made structures, as `structure.insert` names them.
pub(crate) const TEMPLATES: [(&str, &str); 5] = [
    ("beam", "Simply Supported Beam"),
    ("cantilever", "Cantilever"),
    ("continuous", "Continuous Beam"),
    ("frame", "Portal Frame"),
    ("truss", "Truss"),
];

fn status_line(ui: &mut Ui, info: &Value) {
    let status = info["status"].as_str().unwrap_or_default();
    let degree = info["degree"].as_u64().unwrap_or(0).to_string();
    let tokens = Tokens::get(ui.ctx());
    let (text, color) = match status {
        "isostatic" => (ts("Isostatic").to_string(), tokens.accent_text),
        "hyperstatic" => (crate::i18n::fmt(ts("Hyperstatic, degree {n}"), &[("n", &degree)]), tokens.text),
        "labile" => (crate::i18n::fmt(ts("Labile: {n} degree(s) of freedom"), &[("n", &degree)]), ui.visuals().error_fg_color),
        "empty" => (ts("No members yet: draw them with Member").to_string(), tokens.text_dim),
        _ => (info["message"].as_str().unwrap_or_default().to_string(), ui.visuals().error_fg_color),
    };
    ui.horizontal(|ui| {
        ui.label(RichText::new(text).strong().color(color));
        if info["truss"].as_bool().unwrap_or(false) {
            ui.label(RichText::new(ts("(truss)")).weak());
        }
    });
    for e in info["errors"].as_array().into_iter().flatten().filter_map(Value::as_str).take(4) {
        ui.label(RichText::new(e).small().color(ui.visuals().error_fg_color));
    }
}

/// Names that don't follow the structure (members `3`, `1`, `2` from left to right, nodes `D`,
/// `A`, `B`, `C`): a line saying so with one click to rename them in order (`structure.renumber`).
/// The working goes through the members left to right whatever their names.
fn order_hint(app: &mut WordApp, ui: &mut Ui, st: &Structure, state: &mut State) {
    if st.members.len() < 2 || st.names_in_order() {
        return;
    }
    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new(ts("The names don't follow the structure from left to right.")).color(ui.visuals().warn_fg_color));
        if ui.button(ts("Rename in Order")).on_hover_text(ts(RENUMBER_TIP)).clicked() && app.run("structure.renumber", json!({})).is_ok() {
            // The names change: what was selected by them is let go.
            state.sel.clear();
        }
    });
}

const WORKING_TIP: &str = "Write after the structure its solution as live calculations: the equilibrium equations giving the reactions, then each member's laws N(x), T(x), M(x) with their values";

/// What Rename in Order does.
pub(crate) const RENUMBER_TIP: &str =
    "Name the members 1, 2, 3… from left to right and the nodes A, B, C… in the same order, so the drawing and the working read in order";

/// What the editor's Dimensions switch does.
pub(crate) const DIMS_TIP: &str = "Show on the sheet the dimensions, the slopes of inclined members and the angles of inclined forces (the document draws them as Structures › Dimensions says)";

/// Banner shown above the sheet: highlights the active command with its icon, step prompt, and
/// a one-click return to Select (`Esc`), or shows contextual selection hints in `Select` mode.
fn active_command_bar(ui: &mut Ui, st: &Structure, state: &mut State) {
    let has_rot = rotate::active_target(st, &state.sel).is_some();
    let active = state.tool != Tool::Select;
    let tokens = Tokens::get(ui.ctx());
    let (bg, border, badge_col) = match state.tool {
        Tool::Select => (tokens.panel, tokens.border, tokens.text),
        Tool::Erase => (tokens.panel, ui.visuals().error_fg_color, ui.visuals().error_fg_color),
        _ => (tokens.checked, tokens.accent, tokens.accent_text),
    };
    egui::Frame::NONE
        .fill(bg)
        .stroke(Stroke::new(if active { 1.2 } else { 0.8 }, border))
        .corner_radius(4.0)
        .inner_margin(egui::Margin::symmetric(8, 4))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                let (ic_rect, _) = ui.allocate_exact_size(vec2(16.0, 16.0), Sense::hover());
                crate::icons::paint(ui.painter(), ic_rect, state.tool.icon(), badge_col, badge_col);
                let title = if state.tool == Tool::Member {
                    format!("{} ({}/2)", ts(state.tool.label()), if state.start.is_some() { "2" } else { "1" })
                } else {
                    ts(state.tool.label()).to_string()
                };
                ui.label(RichText::new(title).strong().color(badge_col));
                if active && ui.small_button(ts("Select tool")).on_hover_text(ts("Return to the Select tool (Esc)")).clicked() {
                    state.tool = Tool::Select;
                    state.start = None;
                    state.gesture = None;
                }
            });
            ui.label(RichText::new(ts(state.tool.prompt(state.start.is_some(), has_rot))).small().color(tokens.text));
        });
    ui.add_space(2.0);
}

fn toolbar(ui: &mut Ui, state: &mut State) {
    let groups: [(&str, &[Tool]); 4] = [
        ("Selection", &[Tool::Select, Tool::Rotate, Tool::Erase]),
        ("Draw", &[Tool::Node, Tool::Member, Tool::Hinge]),
        (
            "Supports",
            &[
                Tool::Support(SupportKind::Fixed),
                Tool::Support(SupportKind::Pin),
                Tool::Support(SupportKind::RollerCircle),
                Tool::Support(SupportKind::Roller),
                Tool::Support(SupportKind::Link),
                Tool::Support(SupportKind::Slider),
            ],
        ),
        ("Loads", &[Tool::Force, Tool::Couple, Tool::Distributed]),
    ];
    for (heading, tools) in groups {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(4.0, 3.0);
            ui.label(RichText::new(tl!(heading)).small().weak());
            for &tool in tools {
                let text = RichText::new(ts(tool.label()));
                let text = if tool == Tool::Erase { text.color(ui.visuals().error_fg_color) } else { text };
                if ui.add(egui::Button::new(text).small().selected(state.tool == tool)).on_hover_text(ts(tool.prompt(false, false))).clicked() {
                    state.tool = tool;
                    state.start = None;
                    state.gesture = None;
                }
            }
        });
    }
    ui.separator();
    ui.horizontal_wrapped(|ui| {
        ui.checkbox(&mut state.snap, ts("Snap")).on_hover_text(ts("Snap to the grid (always to the nodes)"));
        ui.label(ts("Grid"));
        ui.add(egui::DragValue::new(&mut state.grid).range(MIN_GRID..=MAX_GRID).speed(0.05).max_decimals(3));
        if ui.button(ts("Fit")).on_hover_text(ts("Show the whole structure")).clicked() {
            state.view = None;
        }
        ui.checkbox(&mut state.dims, ts("Dimensions")).on_hover_text(ts(DIMS_TIP));
    });
}

/// The sheet `h` points high, in the pane or (`full`) in the editor in place of the page. Returns
/// whether Esc was pressed with nothing on the sheet to cancel or deselect.
fn sheet(app: &mut WordApp, ui: &mut Ui, src: &Structure, st: &Structure, state: &mut State, h: f32, full: bool) -> bool {
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), h.max(120.0)), Sense::click_and_drag());
    if resp.clicked() || resp.drag_started() || resp.secondary_clicked() {
        resp.request_focus();
    }
    if resp.has_focus() {
        ui.memory_mut(|m| {
            m.set_focus_lock_filter(resp.id, egui::EventFilter { tab: resp.hovered(), horizontal_arrows: true, vertical_arrows: true, escape: true })
        });
    }
    let key = st.nodes.iter().map(|n| n.id.as_str()).collect::<Vec<_>>().join(",");
    if state.view.is_none() || (state.fitted_for.is_empty() && !key.is_empty()) {
        state.view = Some(fit(st, rect));
        state.fitted_for = key;
    }
    let (cx, cy, s) = state.view.unwrap_or((0.0, 0.0, 50.0));
    let mut v = View { rect, cx, cy, s };
    if let Some(p) = resp.hover_pos() {
        let scroll = ui.input(|i| i.smooth_scroll_delta.y);
        if scroll != 0.0 {
            let before = v.to_world(p);
            v.s = (v.s * f64::from((scroll / 200.0).exp())).clamp(1e-3, 1e6);
            let after = v.to_world(p);
            v.cx += before.0 - after.0;
            v.cy += before.1 - after.1;
        }
    }
    if resp.dragged_by(egui::PointerButton::Middle) || resp.dragged_by(egui::PointerButton::Secondary) {
        let d = resp.drag_delta();
        v.cx -= f64::from(d.x) / v.s;
        v.cy += f64::from(d.y) / v.s;
    }
    state.view = Some((v.cx, v.cy, v.s));
    let mods = ui.input(|i| i.modifiers);
    let adding = mods.shift || mods.command;

    drag(app, ui, &resp, src, st, v, state, adding);
    paint_sheet(ui, &resp, st, v, state);
    menu::context(app, &resp, src, st, v, state);
    if resp.secondary_clicked() {
        state.start = None;
    }
    if resp.double_clicked()
        && state.tool == Tool::Select
        && let Some(hit) = resp.interact_pointer_pos().and_then(|p| pick(st, v, p))
    {
        grips::select_connected(st, state, &hit);
    }
    if resp.clicked()
        && let Some(p) = resp.interact_pointer_pos()
    {
        if state.tool == Tool::Select {
            let candidates = hits(st, v, p);
            let chosen = if mods.alt && !candidates.is_empty() {
                state.cycle = state.cycle.wrapping_add(1);
                candidates.get(state.cycle % candidates.len()).cloned()
            } else {
                state.cycle = 0;
                candidates.into_iter().next()
            };
            match chosen {
                Some(hit) if adding => state.toggle(hit),
                Some(hit) => state.select(hit),
                None if adding => {}
                None => state.sel.clear(),
            }
        } else {
            click_with_mods(app, st, v, p, state, mods.shift);
        }
    }
    let focused = ui.ctx().memory(|m| m.focused());
    let other = focused.is_some_and(|id| id != resp.id);
    if !other && (full || resp.has_focus() || (resp.hovered() && focused.is_none())) {
        return keys(app, ui, &resp, src, st, v, state);
    }
    false
}

/// A node at `(x, y)`: the one there, or a new one. Returns its name.
fn node_at(app: &mut WordApp, st: &Structure, (x, y): (f64, f64)) -> Option<String> {
    let close = |n: &strix_structure::Node| (n.x.value - x).abs() < 1e-9 && (n.y.value - y).abs() < 1e-9;
    if let Some(n) = st.nodes.iter().find(|n| close(n)) {
        return Some(n.id.clone());
    }
    let id = st.next_node_id();
    app.run("structure.node", json!({"id": id, "x": round(x), "y": round(y)})).ok()?;
    Some(id)
}

/// A click on the sheet with the current tool (used by unit tests and plain clicks).
#[cfg(test)]
fn click(app: &mut WordApp, st: &Structure, v: View, p: Pos2, state: &mut State) {
    click_with_mods(app, st, v, p, state, false);
}

/// A click on the sheet with the current tool (`shift`: 0°/45°/90° member constraint or 1° protractor precision).
fn click_with_mods(app: &mut WordApp, st: &Structure, v: View, p: Pos2, state: &mut State, shift: bool) {
    let (raw_pt, on_node) = snap(st, v, p, state);
    let point = if state.tool == Tool::Member { snap_member_end(state.start, raw_pt, on_node.is_some(), shift, state) } else { raw_pt };
    match state.tool {
        Tool::Select => match pick(st, v, p) {
            Some(hit) => state.select(hit),
            None => state.sel.clear(),
        },
        Tool::Rotate => {
            let cur = rotate::active_target(st, &state.sel);
            if let Some(ref rt) = cur
                && let Some((wx, wy)) = rotate::pivot(st, rt)
            {
                let center = v.to_screen(wx, wy);
                let d = (p - center).length();
                let picked_other = rotate::pick_rotatable(st, v, p).filter(|o| o != rt);
                if picked_other.is_none()
                    && (14.0..=rotate::PROTRACTOR_R + 18.0).contains(&d)
                    && let Some(raw_vis) = rotate::screen_angle(center, p)
                    && let Some(stored) = rotate::stored_angle_for_visual(st, rt, rotate::snap_visual_angle(st, rt, raw_vis, state.snap != shift).0)
                {
                    let src = app
                        .session
                        .run("structure.get", &json!({}))
                        .ok()
                        .and_then(|i| serde_json::from_value::<Structure>(i["structure"].clone()).ok())
                        .unwrap_or_else(|| st.clone());
                    rotate::commit_target(app, &src, st, rt, stored, false);
                    return;
                }
            }
            match rotate::pick_rotatable(st, v, p) {
                Some(rt) => state.select(rotate::sel_of(&rt)),
                None => state.sel.clear(),
            }
        }
        Tool::Node => {
            if let Some(id) = on_node {
                state.select(Sel::Node(id));
            } else if let Some(id) = node_at(app, st, point) {
                state.select(Sel::Node(id));
            }
        }
        Tool::Member => member_point(app, st, point, state),
        Tool::Support(kind) => {
            if let Some(id) = pick_node(st, v, p) {
                let _ = app.run("structure.support", json!({"node": id, "kind": kind.name()}));
                state.select(Sel::Node(id));
            }
        }
        Tool::Hinge => {
            if let Some(id) = pick_node(st, v, p) {
                let on = st.node(&id).is_some_and(|n| n.hinge);
                if app.run("structure.node", json!({"id": id, "hinge": !on})).is_ok() {
                    state.select(Sel::Node(id));
                }
            } else if let Some((id, end_b)) = pick_member_end(st, v, p)
                && let Some(m) = st.member(&id)
            {
                let (key, cur) = if end_b { ("hingeB", m.hinge_b) } else { ("hingeA", m.hinge_a) };
                if app.run("structure.member", json!({"id": id, key: !cur})).is_ok() {
                    state.select(Sel::Member(id));
                }
            }
        }
        Tool::Force | Tool::Couple => {
            let kind = if state.tool == Tool::Force { "force" } else { "moment" };
            let value = 10.0;
            let idx = st.loads.len();
            let added = if let Some(id) = pick_node(st, v, p) {
                app.run("structure.load", json!({"load": {"type": kind, "node": id, "value": value}})).is_ok()
            } else if let Some((id, at)) = pick_member(st, v, p) {
                let len = st.member(&id).and_then(|m| st.length(m)).unwrap_or(0.0);
                app.run("structure.load", json!({"load": {"type": kind, "member": id, "at": round(round_at(at, len, state)), "value": value}}))
                    .is_ok()
            } else {
                false
            };
            if added {
                state.select_new_load(idx);
            }
        }
        Tool::Distributed => {
            if let Some((id, _)) = pick_member(st, v, p) {
                let idx = st.loads.len();
                if app.run("structure.load", json!({"load": {"type": "distributed", "member": id, "q1": 10.0}})).is_ok() {
                    state.select_new_load(idx);
                }
            }
        }
        Tool::Erase => {
            if let Some(et) = pick_erase(st, v, p) {
                match et {
                    EraseTarget::Load(k) => {
                        let prev = st.loads.len();
                        if app.run("structure.load", json!({"index": k, "remove": true})).is_ok() {
                            state.on_load_removed(k, prev);
                        }
                    }
                    EraseTarget::Support(id) => {
                        let _ = app.run("structure.support", json!({"node": id, "remove": true}));
                    }
                    EraseTarget::Node(id) => {
                        let _ = app.run("structure.node", json!({"id": id, "remove": true}));
                    }
                    EraseTarget::Member(id) => {
                        let _ = app.run("structure.member", json!({"id": id, "remove": true}));
                    }
                }
            }
        }
    }
}

/// A point of the member being drawn: its first, or its last (then the next one starts there).
fn member_point(app: &mut WordApp, st: &Structure, point: (f64, f64), state: &mut State) {
    match state.start {
        None => state.start = Some(point),
        Some(start) if (start.0 - point.0).abs() < 1e-9 && (start.1 - point.1).abs() < 1e-9 => {}
        Some(start) => {
            let Some(a) = node_at(app, st, start) else { return };
            // The structure changed if a node was added: read it again for the second one.
            let now = app.session.run("structure.get", &json!({})).ok().and_then(|i| serde_json::from_value::<Structure>(i["resolved"].clone()).ok());
            let Some(b) = node_at(app, now.as_ref().unwrap_or(st), point) else { return };
            if app.run("structure.member", json!({"a": a, "b": b})).is_ok() {
                state.start = Some(point);
            }
        }
    }
}

/// Typed coordinates or angles below the sheet:
/// - `x, y`, `x; y`, `@dx, dy` or polar `@L<α` place a node or member point;
/// - in `Rotate` mode with a selected target, typing an angle (`−30`, `45`, `@15` or an expression)
///   sets or increments its inclination on Enter.
fn typed_point(app: &mut WordApp, ui: &mut Ui, src: &Structure, st: &Structure, state: &mut State) {
    let rot_target = (state.tool == Tool::Rotate).then(|| rotate::active_target(st, &state.sel)).flatten();
    ui.horizontal(|ui| {
        let (lbl, hint, help) = if rot_target.is_some() {
            (ts("Angle"), "−30  ·  @15", ts("Enter sets the angle in degrees (@delta turns from the current angle)"))
        } else {
            (ts("Point"), "x, y  ·  @dx, dy  ·  @L<α", ts("Node or Member tool: Enter places the point"))
        };
        ui.label(lbl);
        let r = ui.add(egui::TextEdit::singleline(&mut state.typed).desired_width(160.0).hint_text(hint)).on_hover_text(help);
        let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        ui.add(egui::Label::new(RichText::new(help).small().weak()).truncate());
        if !enter {
            return;
        }
        let text = state.typed.trim().trim_end_matches('°').trim().to_string();
        if text.is_empty() {
            return;
        }
        if let Some(rt) = &rot_target
            && !text.contains(',')
            && !text.contains(';')
            && !text.contains('<')
        {
            if let Some(rel) = text.strip_prefix('@') {
                if let Ok(d) = rel.trim().replace(',', ".").parse::<f64>()
                    && d.is_finite()
                    && let Some(vis) = rotate::visual_angle(st, rt)
                    && let Some(cur) = rotate::stored_angle_for_visual(st, rt, vis)
                {
                    rotate::commit_target(app, src, st, rt, cur + d, true);
                    state.typed.clear();
                    r.request_focus();
                    return;
                }
            } else if let Ok(deg) = text.replace(',', ".").parse::<f64>()
                && deg.is_finite()
            {
                rotate::commit_target(app, src, st, rt, deg, false);
                state.typed.clear();
                r.request_focus();
                return;
            } else {
                let val = num_json(&text);
                match rt {
                    rotate::RotTarget::Force(k) | rotate::RotTarget::Distributed(k) => {
                        if let Some(l) = src.loads.get(*k)
                            && let Ok(mut lj) = serde_json::to_value(l)
                        {
                            lj["angle"] = val;
                            let _ = app.run("structure.load", json!({"index": *k, "load": lj}));
                        }
                    }
                    rotate::RotTarget::Support(id) => {
                        let _ = app.run("structure.support", json!({"node": id, "angle": val}));
                    }
                }
                state.typed.clear();
                r.request_focus();
                return;
            }
        }
        let (relative, body) = match text.strip_prefix('@') {
            Some(rest) => (true, rest.to_string()),
            None => (false, text.clone()),
        };
        let parsed_delta = if let Some((l_str, a_str)) = body.split_once('<') {
            let l = l_str.trim().replace(',', ".").parse::<f64>().ok().filter(|v| v.is_finite());
            let a = a_str.trim().trim_end_matches('°').trim().replace(',', ".").parse::<f64>().ok().filter(|v| v.is_finite());
            l.zip(a).map(|(len, deg)| {
                let rad = deg.to_radians();
                (round(len * rad.cos()), round(len * rad.sin()))
            })
        } else {
            let parts: Vec<String> = if body.contains(';') {
                body.split(';').map(|s| s.trim().replace(',', ".")).collect()
            } else {
                body.split(',').map(|s| s.trim().to_string()).collect()
            };
            let nums: Vec<f64> = parts.iter().filter_map(|s| s.parse::<f64>().ok()).filter(|v| v.is_finite()).collect();
            match nums.as_slice() {
                [x, y] => Some((*x, *y)),
                _ => None,
            }
        };
        let Some((dx, dy)) = parsed_delta else { return };
        let base = state.start.or_else(|| match state.primary() {
            Some(Sel::Node(id)) => st.node(id).map(|n| (n.x.value, n.y.value)),
            _ => None,
        });
        let point = if relative || body.contains('<') { base.map_or((dx, dy), |(bx, by)| (bx + dx, by + dy)) } else { (dx, dy) };
        match state.tool {
            Tool::Member => member_point(app, st, point, state),
            _ => {
                state.tool = Tool::Node;
                if let Some(id) = node_at(app, st, point) {
                    state.select(Sel::Node(id));
                }
            }
        }
        state.typed.clear();
        r.request_focus();
    });
}
