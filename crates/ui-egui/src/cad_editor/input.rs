//! Keys and the pointer on the sheet: the keys of a frame, the snap buttons and status line, typed
//! input, grips, selection clicks and windows, the right click and the point under the pointer.

use super::{
    Act, CadEditor, CircleMode, Drawing, Grip, Pos2, Pt, Rect, SelectOption, Sense, SnapKind, Snaps, Stroke, Tool, Ui, View, add_text, blocks,
    close_polyline, constraints, feed, grid_step, kernel, only, parse_point_in, series, snap_name, takes_size, typed_counts, typed_value, vec2,
};

impl Keys {
    /// What Delete, Ctrl+Z or Ctrl+Y asked for.
    pub(super) fn act(&self) -> Option<Act> {
        match (self.delete, self.undo) {
            (true, _) => Some(Act::Delete),
            (false, Some(true)) => Some(Act::Undo),
            (false, Some(false)) => Some(Act::Redo),
            (false, None) => None,
        }
    }
}

/// What the keys asked for in one frame.
pub(super) struct Keys {
    /// Enter or Space: end (or repeat) the command.
    pub(super) enter: bool,
    /// The drawing Esc kept (a command cancelled half way that had already changed it).
    pub(super) kept: Option<Drawing>,
    /// Delete: remove the selection.
    delete: bool,
    /// Ctrl+Z (true) or Ctrl+Y / Ctrl+Shift+Z (false): undo or redo in the drawing.
    pub(super) undo: Option<bool>,
}

/// Keys, when free (`keys_free`: not while a menu is open or a field of the pane has the keyboard):
/// Esc cancels, Enter or Space ends (or repeats), F8 Ortho, Delete removes the selection, Ctrl+A
/// selects all, Shift+Space steps through the objects under the pointer.
pub(super) fn key_input(
    ed: &mut CadEditor,
    ui: &mut Ui,
    view: View,
    (keys_free, typing_text): (bool, bool),
    (hovering, tol): (Option<Pos2>, f64),
) -> Keys {
    let mut kept_on_escape: Option<Drawing> = None;
    let mut delete = false;
    let (shift_space, space) = if keys_free && ed.command.trim().is_empty() && !typing_text {
        ui.input_mut(|i| {
            let s = i.consume_key(egui::Modifiers::SHIFT, egui::Key::Space);
            let n = i.consume_key(egui::Modifiers::NONE, egui::Key::Space);
            if s || n {
                i.events.retain(|e| !matches!(e, egui::Event::Text(t) if t.trim().is_empty()));
            }
            (s, n)
        })
    } else {
        (false, false)
    };
    let (esc, enter, f8, del) = ui.input(|i| {
        (i.key_pressed(egui::Key::Escape), i.key_pressed(egui::Key::Enter), i.key_pressed(egui::Key::F8), i.key_pressed(egui::Key::Delete))
    });
    let (esc, enter, f8, del) = if keys_free { (esc, enter || space, f8, del) } else { (false, false, false, false) };
    if shift_space && let Some(h) = hovering {
        let list = ed.drawing.hits(view.to_drawing(h), tol);
        if list.len() > 1 {
            ed.cycle += 1;
            ed.cycle_at = Some(h);
            ed.found = format!("{} {} {} {} ({})", tl!("cycle:"), ed.cycle % list.len() + 1, tl!("of"), list.len(), tl!("click to pick it"));
        }
    }
    if f8 {
        ed.ortho = !ed.ortho;
    }
    if keys_free && ui.input(|i| i.key_pressed(egui::Key::A) && i.modifiers.command) && ed.command.is_empty() {
        ed.pick_into((0..ed.drawing.entities.len()).collect(), false);
    }
    if esc {
        if let Some(kept) = ed.escape() {
            kept_on_escape = Some(kept);
        }
        ed.command.clear();
    }
    if del && ed.command.is_empty() {
        delete = true;
    }
    // Ctrl+Z, Ctrl+Y and Ctrl+Shift+Z undo and redo in the drawing: taken here, before the
    // command line (a text box, which would keep them for its own text) when nothing is typed
    // there.
    let undo = if keys_free && ed.command.is_empty() {
        ui.input_mut(|i| {
            let redo = i.consume_key(egui::Modifiers::COMMAND | egui::Modifiers::SHIFT, egui::Key::Z)
                || i.consume_key(egui::Modifiers::COMMAND, egui::Key::Y);
            if redo { Some(false) } else { i.consume_key(egui::Modifiers::COMMAND, egui::Key::Z).then_some(true) }
        })
    } else {
        None
    };
    Keys { enter, kept: kept_on_escape, delete, undo }
}

/// The object snaps in the status line, icons without labels (their names in tooltips): icon,
/// `ui.cadToggle` name, name, and whether it is on in `s`.
pub(crate) const SNAP_BUTTONS: [(&str, &str, &str); 9] = [
    ("cadSnapEnd", "snap.end", "Endpoint"),
    ("cadSnapMid", "snap.mid", "Midpoint"),
    ("cadSnapCenter", "snap.center", "Centre"),
    ("cadSnapInt", "snap.intersection", "Intersection"),
    ("cadSnapPerp", "snap.perpendicular", "Perpendicular"),
    ("cadSnapTan", "snap.tangent", "Tangent"),
    ("cadSnapQuad", "snap.quadrant", "Quadrant"),
    ("cadSnapNode", "snap.node", "Node"),
    ("cadSnapNear", "snap.nearest", "Nearest"),
];

/// The drawing aids beside the object snaps (what the CAD View tab held): icon, `ui.cadToggle`
/// name, tooltip.
pub(crate) const AID_BUTTONS: [(&str, &str, &str); 3] = [
    ("cadSnap", "snap", "Snap: to the object snaps and the grid"),
    ("cadGrid", "grid", "Grid"),
    ("cadOrtho", "ortho", "Ortho: lines level or plumb (F8)"),
];

/// Whether the drawing aid or object snap `what` (an [`AID_BUTTONS`] or [`SNAP_BUTTONS`] name)
/// is on.
pub(crate) fn toggle_on(ed: &CadEditor, what: &str) -> bool {
    match what {
        "snap" => ed.snap,
        "grid" => ed.grid,
        "ortho" => ed.ortho,
        _ => snap_on(&ed.snaps, what),
    }
}

/// Whether the object snap `what` (a [`SNAP_BUTTONS`] name) is on.
pub(crate) fn snap_on(s: &Snaps, what: &str) -> bool {
    match what {
        "snap.end" => s.end,
        "snap.mid" => s.mid,
        "snap.center" => s.center,
        "snap.intersection" => s.intersection,
        "snap.perpendicular" => s.perpendicular,
        "snap.tangent" => s.tangent,
        "snap.quadrant" => s.quadrant,
        "snap.node" => s.node,
        "snap.nearest" => s.nearest,
        _ => false,
    }
}

/// The object snaps menu of the status line's Snap arrow: Snap itself, each object snap on or
/// off (with its icon), all on or all off.
fn snap_menu(ed: &CadEditor, ui: &mut Ui) -> Option<Act> {
    let mut out = None;
    ui.set_min_width(200.0);
    let mut snap = ed.snap;
    if ui.checkbox(&mut snap, tl!("Snap")).clicked() {
        out = Some(Act::Toggle("snap"));
    }
    ui.separator();
    for (icon, what, name) in SNAP_BUTTONS {
        ui.horizontal(|ui| {
            let t = crate::theme::Tokens::get(ui.ctx());
            let (r, _) = ui.allocate_exact_size(vec2(16.0, 16.0), Sense::hover());
            crate::icons::paint(ui.painter(), r, icon, t.icon, t.accent);
            let mut on = snap_on(&ed.snaps, what);
            if ui.checkbox(&mut on, tl!(name)).clicked() {
                out = Some(Act::Toggle(what));
            }
        });
    }
    ui.separator();
    ui.horizontal(|ui| {
        if ui.button(tl!("All on")).clicked() {
            out = Some(Act::AllSnaps(true));
        }
        if ui.button(tl!("All off")).clicked() {
            out = Some(Act::AllSnaps(false));
        }
    });
    out
}

/// A toggle in the status line (`on`: Some), or a button (None): its icon, filled with the
/// selection colour when on, its name (and state) in the tooltip. Returns whether it was clicked.
fn snap_button(ui: &mut Ui, icon: &str, name: &str, on: Option<bool>) -> bool {
    let t = crate::theme::Tokens::get(ui.ctx());
    let (r, resp) = ui.allocate_exact_size(vec2(22.0, 20.0), Sense::click());
    let checked = on == Some(true);
    if checked {
        ui.painter().rect_filled(r, 3.0, ui.visuals().selection.bg_fill.gamma_multiply(0.55));
        ui.painter().rect_stroke(r, 3.0, Stroke::new(1.0, t.accent), egui::StrokeKind::Inside);
    } else if resp.hovered() {
        ui.painter().rect_filled(r, 3.0, t.hover);
    }
    let ink = if checked || on.is_none() { t.icon } else { t.icon.gamma_multiply(0.6) };
    crate::icons::paint(ui.painter(), Rect::from_center_size(r.center(), vec2(16.0, 16.0)), icon, ink, t.accent);
    let tip = match on {
        Some(true) => format!("{}: {}", tl!(name), tl!("on")),
        Some(false) => format!("{}: {}", tl!(name), tl!("off")),
        None => tl!(name).to_string(),
    };
    resp.on_hover_text(tip).clicked()
}

/// The status line: the prompt, then the pointer's coordinates or, with a base point, its
/// distance, angle, Δx and Δy; layer and unit; the drawing aids (Snap, Grid, Ortho) as icon
/// toggles, Snap's arrow with the object snaps (to save room), and Zoom Fit. Returns what a
/// click there asks for.
pub(super) fn status_line(ed: &CadEditor, ui: &mut Ui, cursor: Option<Pt>, base: Option<Pt>) -> Option<Act> {
    let mut clicked = None;
    let mut prompt = if ed.message.is_empty() { ed.prompt() } else { tl!(&ed.message).to_string() };
    if !ed.found.is_empty() && ed.message.is_empty() {
        prompt = format!("{}   [{}]", prompt, ed.found);
    }
    let hover_prompt = prompt.clone();
    // Lengths in the input unit (the drawing's own unit is internal).
    let units = strix_cad::Units::of(&ed.drawing);
    let mut coords = cursor.map(|p| format!("{:.3}, {:.3}", units.shown(p.x), units.shown(p.y))).unwrap_or_default();
    // From the base point: distance, angle (exact, from the kernel), Δx, Δy.
    if let (Some(b), Some(p)) = (base, cursor) {
        let v = p.minus(b);
        coords = format!(
            "{} {:.4}  {} {:.4}°  Δx {:.4}  Δy {:.4}   {coords}",
            tl!("Distance"),
            units.shown(v.len()),
            tl!("Angle"),
            kernel::deg(kernel::direction(v)),
            units.shown(v.x),
            units.shown(v.y)
        );
    }
    // The flags at the right; the prompt in the space left, cut short if it must be.
    ui.horizontal(|ui| {
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            // The object snaps at the far right, in their order reading left to right.
            ui.spacing_mut().item_spacing.x = 2.0;
            if snap_button(ui, "cadFit", "Zoom Fit", None) {
                clicked = Some(Act::Fit);
            }
            ui.add_space(6.0);
            for (icon, what, name) in AID_BUTTONS.iter().rev() {
                // Snap's arrow, at its right: a menu of the object snaps, each on or off.
                if *what == "snap" {
                    let r = ui.menu_button(egui::RichText::new("▾").size(15.0), |ui| {
                        if let Some(a) = snap_menu(ed, ui) {
                            clicked = Some(a);
                        }
                    });
                    r.response.on_hover_text(tl!("Object snap settings"));
                }
                if snap_button(ui, icon, name, Some(toggle_on(ed, what))) {
                    clicked = Some(Act::Toggle(what));
                }
            }
            ui.add_space(8.0);
            ui.spacing_mut().item_spacing.x = 6.0;
            constraints::status(ed, ui);
            let once = match ed.snap_once {
                Some(Some(k)) => format!("{}: {}   ", tl!("Next point"), tl!(snap_name(k))),
                Some(None) => format!("{}: {}   ", tl!("Next point"), tl!("no snap")),
                None => String::new(),
            };
            ui.label(
                egui::RichText::new(format!(
                    "{once}{coords}   {} {}   {} {}",
                    tl!("Layer:"),
                    ed.current_layer,
                    tl!("Unit:"),
                    // The unit lengths are shown and typed in (the drawing's own is internal).
                    strix_cad::Units::of(&ed.drawing).input.symbol()
                ))
                .weak(),
            );
            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                ui.add(egui::Label::new(egui::RichText::new(prompt).strong()).truncate()).on_hover_text(&hover_prompt);
            });
        });
    });
    clicked
}

/// Runs what was typed in the command line with Enter: a point for a hot grip, a selection
/// option, a tool, a value, a length or a point. Returns the drawing an operation finished and
/// an action for the app (Undo at the idle prompt).
pub(super) fn run_typed(ed: &mut CadEditor, cursor: Option<Pt>, typing_text: bool) -> (Option<Drawing>, Option<Act>) {
    let mut finished: Option<Drawing> = None;
    let mut act: Option<Act> = None;
    let typed = std::mem::take(&mut ed.command);
    let typed = typed.trim();
    let option = SelectOption::parse(typed);
    if let Some((i, g, from)) = ed.grip.filter(|_| !typed.is_empty()) {
        // A typed point places the hot grip; `@dx,dy` is from where it was.
        match parse_point_in(typed, Some(from), cursor, strix_cad::Units::of(&ed.drawing)) {
            Ok(p) => {
                let mut d = ed.drawing.clone();
                ed.grip = None;
                if d.move_grip(i, g, p) {
                    ed.snap_once = None;
                    finished = Some(d);
                }
            }
            Err(e) => ed.message = e.to_string(),
        }
    } else if typed.is_empty() {
        finished = ed.enter();
    } else if ed.picking || ed.poly.is_some() {
        // A command asking for objects takes the selection options.
        match option {
            Some(o) => ed.run_option(o),
            None => ed.message = format!("{} {typed}", tl!("Unknown selection option:")),
        }
    } else if constraints::typed(ed, typed) {
        // A driving dimension's value.
    } else if blocks::typed(ed, typed) {
        // B: Create Block, I: Insert Block (at the idle prompt).
    } else if series::typed_option(ed, typed) {
        // How a rectangular array is spaced (before the tools: S is not Stretch here).
    } else if let Some(tool) = Tool::parse(&typed.to_lowercase()).filter(|_| ed.points.is_empty() || ed.tool == Tool::Select) {
        ed.set_tool(tool);
    } else if let Some(o) = option.filter(|_| ed.tool == Tool::Select && ed.points.is_empty()) {
        // At the idle prompt U undoes the last command, as in AutoCAD.
        if o == SelectOption::Undo { act = Some(Act::Undo) } else { ed.run_option(o) }
    } else if typing_text {
        finished = add_text(ed, typed);
    } else if ed.tool == Tool::Polyline && typed.eq_ignore_ascii_case("c") {
        finished = close_polyline(ed);
    } else if ed.tool == Tool::Circle(CircleMode::Radius) && ed.points.len() == 1 && typed.eq_ignore_ascii_case("d") {
        // `d` after the centre: the diameter instead of the radius.
        ed.tool = Tool::Circle(CircleMode::Diameter);
    } else if typed_counts(ed, typed) {
        // Columns × rows for a rectangular array.
    } else if series::typed_pitch(ed, typed) {
        // The spacing of a rectangular array.
    } else if let Some(result) = typed_value(ed, typed) {
        finished = result;
    } else if let Some(v) = strix_cad::parse_length(typed, strix_cad::Units::of(&ed.drawing)).filter(|_| takes_size(ed))
        && let Some(&last) = ed.points.last()
    {
        // A radius or diameter typed: the point that far from the last one.
        finished = feed(ed, last.plus(Pt::new(v.abs(), 0.0)), None);
        ed.snap_once = None;
    } else {
        match parse_point_in(typed, ed.points.last().copied(), cursor, strix_cad::Units::of(&ed.drawing)) {
            Ok(p) => {
                finished = feed(ed, p, None);
                ed.snap_once = None;
            }
            Err(e) => ed.message = e.to_string(),
        }
    }
    (finished, act)
}

/// Grips: a click takes one (hot), the next point places it; a drag from one places it where it
/// is released. Like AutoCAD and Allplan, the point snaps and follows Ortho. Returns whether the
/// click went to a grip, and the drawing a placed grip made.
pub(super) fn grip_input(
    ed: &mut CadEditor,
    resp: &egui::Response,
    alt: bool,
    hover_grip: Option<(usize, Grip, Pt, Pos2)>,
    cursor: Option<Pt>,
) -> (bool, Option<Drawing>) {
    let mut grip_done: Option<Drawing> = None;
    if resp.drag_started_by(egui::PointerButton::Primary)
        && !alt
        && ed.grip.is_none()
        && let Some((i, g, at, _)) = hover_grip
    {
        ed.grip = Some((i, g, at));
        ed.grip_drag = true;
    }
    if ed.grip_drag && resp.drag_stopped() {
        ed.grip_drag = false;
        if let (Some((i, g, _)), Some(p)) = (ed.grip.take(), cursor) {
            let mut d = ed.drawing.clone();
            if d.move_grip(i, g, p) {
                grip_done = Some(d);
            }
        }
    }
    let grip_click = resp.clicked_by(egui::PointerButton::Primary) && (ed.grip.is_some() || hover_grip.is_some());
    if grip_click {
        match (ed.grip.take(), cursor) {
            (Some((i, g, _)), Some(p)) => {
                let mut d = ed.drawing.clone();
                if d.move_grip(i, g, p) {
                    grip_done = Some(d);
                } else {
                    ed.message = tl!("That would make the object degenerate").to_string();
                }
            }
            (None, _) => ed.grip = hover_grip.map(|(i, g, at, _)| (i, g, at)),
            _ => {}
        }
    }
    (grip_click, grip_done)
}

/// Selecting: a click adds (Shift removes), a click on empty space starts a two-click window, a
/// drag from empty space is a lasso, a fence or polygon takes clicked vertices.
pub(super) fn select_input(
    ed: &mut CadEditor,
    resp: &egui::Response,
    view: View,
    (hover, hover_grip): (Option<Pos2>, Option<(usize, Grip, Pt, Pos2)>),
    tol: f64,
    removing: bool,
) {
    if resp.drag_started_by(egui::PointerButton::Primary)
        && hover_grip.is_none()
        && ed.poly.is_none()
        && ed.win.is_none()
        && let Some(p) = resp.interact_pointer_pos()
    {
        ed.lasso = vec![p];
    }
    if !ed.lasso.is_empty()
        && resp.dragged_by(egui::PointerButton::Primary)
        && let Some(h) = hover
        && ed.lasso.last().is_some_and(|l| l.distance(h) > 3.0)
        && ed.lasso.len() < 4000
    {
        ed.lasso.push(h);
    }
    if resp.drag_stopped() && !ed.lasso.is_empty() {
        let path = std::mem::take(&mut ed.lasso);
        // The first move decides: to the right whole objects, to the left touched too.
        if let Some(&first) = path.first()
            && path.len() >= 3
        {
            let crossing = path.iter().find(|q| (q.x - first.x).abs() > 2.0).is_some_and(|q| q.x < first.x);
            let poly: Vec<Pt> = path.iter().map(|&q| view.to_drawing(q)).collect();
            let ids = ed.drawing.in_polygon(&poly, crossing);
            ed.pick_into(ids, removing);
        }
    }
    if resp.clicked_by(egui::PointerButton::Primary)
        && let Some(h) = hover
    {
        let raw = view.to_drawing(h);
        if let Some((_, pts)) = ed.poly.as_mut() {
            if pts.len() < 500 {
                pts.push(raw);
            }
        } else if let Some(w) = ed.win.take() {
            let ids = ed.drawing.in_box(w, raw, raw.x < w.x);
            ed.pick_into(ids, removing);
        } else if !ed.click_select(raw, h, tol, removing) {
            ed.win = Some(raw);
            ed.found.clear();
        }
    }
}

/// The right button: the context menu (with Shift while a point is asked for, the snap menu);
/// with a polygon in progress, it closes the polygon (returns true then).
pub(super) fn right_click(
    ed: &mut CadEditor,
    resp: &egui::Response,
    view: View,
    hover: Option<Pos2>,
    (shift, selecting): (bool, bool),
    tol: f64,
    removing: bool,
) -> bool {
    let mut closed_poly = false;
    if resp.secondary_clicked() {
        if ed.poly.is_some() {
            ed.finish_poly(removing);
            closed_poly = true;
        } else {
            ed.menu_at = hover.map(|h| view.to_drawing(h));
            ed.menu_point = shift && !selecting;
            // With nothing selected, a right-click on an object selects it (AutoCAD).
            if ed.tool == Tool::Select
                && ed.selection.is_empty()
                && ed.grip.is_none()
                && let Some(h) = hover
            {
                let list = ed.drawing.hits(view.to_drawing(h), tol);
                if let Some(&i) = list.get(ed.cycle % list.len().max(1)) {
                    ed.pick_into(vec![i], false);
                }
            }
        }
    }
    closed_poly
}

/// The point the pointer at `h` stands for: snapped to the geometry or the grid (only when a
/// point is asked for, not `free`), then held level or plumb from `base` by Ortho.
pub(super) fn pointer_point(ed: &CadEditor, view: View, h: Pos2, free: bool, base: Option<Pt>) -> (Option<(Pt, SnapKind)>, Pt) {
    let mut snapped: Option<(Pt, SnapKind)> = None;
    let raw = view.to_drawing(h);
    let snaps = match ed.snap_once {
        Some(Some(k)) => Some(only(k)),
        Some(None) => None,
        None => ed.snap.then_some(ed.snaps),
    };
    if !free && let Some(on) = snaps {
        // Exact snaps from the geometry kernel: ends, midpoints, centres, nodes,
        // quadrants, intersections, perpendiculars and tangents from the base point.
        snapped = ed.drawing.snap(raw, 10.0 / ed.zoom, base, &on);
        // The underlay's geometry snaps too (the point of tracing over it): the nearer wins.
        if let Some((u, _)) = &ed.underlay
            && let Some(q) = u.snap(raw, 10.0 / ed.zoom, base, &on)
            && snapped.is_none_or(|(p, _)| q.0.minus(raw).len() < p.minus(raw).len())
        {
            snapped = Some(q);
        }
    }
    let mut p = snapped.map_or(raw, |(p, _)| p);
    if !free && snapped.is_none() && ed.grid && ed.snap && ed.snap_once.is_none() {
        let step = grid_step(ed.zoom);
        let g = Pt::new((raw.x / step).round() * step, (raw.y / step).round() * step);
        if view.to_screen(g).distance(h) <= 6.0 {
            p = g;
        }
    }
    // Ortho holds the point level or plumb from the base, unless an object snap holds it.
    if !free
        && ed.ortho
        && snapped.is_none()
        && let Some(last) = base
    {
        let d = p.minus(last);
        p = if d.x.abs() >= d.y.abs() { Pt::new(p.x, last.y) } else { Pt::new(last.x, p.y) };
    }
    (snapped, p)
}
