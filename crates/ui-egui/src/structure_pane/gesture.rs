//! Mouse drags and keys on the sheet: starting, updating and finishing a gesture (moving,
//! selecting by window, aiming a force or a support), the keys, and the edits a move makes.

use super::{
    Gesture, Load, Num, Pos2, Rect, Sel, State, Structure, SupportKind, Tool, Ui, Value, View, WordApp, along, edits, grips, hits, inside, json,
    load_on_member, menu, pick, pick_member, pick_node, rotate, round, round_at,
};

/// Primary-button drags across tools (`Select`, `Rotate`, `Force`, `Support`).
#[allow(clippy::too_many_arguments)]
pub(super) fn drag(app: &mut WordApp, ui: &Ui, resp: &egui::Response, src: &Structure, st: &Structure, v: View, state: &mut State, adding: bool) {
    match state.tool {
        Tool::Select | Tool::Rotate | Tool::Force | Tool::Support(_) => {
            if resp.drag_started_by(egui::PointerButton::Primary)
                && let Some(p) = resp.interact_pointer_pos()
            {
                let origin = ui.input(|i| i.pointer.press_origin()).unwrap_or(p);
                start_gesture(st, v, state, adding, origin, p);
            }
        }
        _ => {
            state.gesture = None;
        }
    }

    if resp.dragged_by(egui::PointerButton::Primary)
        && let Some(p) = resp.interact_pointer_pos()
    {
        update_gesture(st, v, state, p);
    }

    if resp.drag_stopped_by(egui::PointerButton::Primary)
        && let Some(g) = state.gesture.take()
    {
        finish_gesture(app, resp, src, st, v, state, g);
    }
}

/// A primary-button drag starts at `origin` (the press) with the pointer now at `p`.
fn start_gesture(st: &Structure, v: View, state: &mut State, adding: bool, origin: Pos2, p: Pos2) {
    match state.tool {
        Tool::Select => state.gesture = select_gesture(st, v, state, adding, origin),
        Tool::Rotate => {
            let cur_active = rotate::active_target(st, &state.sel);
            let chosen = match &cur_active {
                Some(rt) if rotate::pivot(st, rt).is_some_and(|(wx, wy)| (v.to_screen(wx, wy) - origin).length() <= rotate::PROTRACTOR_R + 24.0) => {
                    Some(rt.clone())
                }
                _ => rotate::pick_rotatable(st, v, origin).or(cur_active),
            };
            if let Some(rt) = chosen
                && let Some((wx, wy)) = rotate::pivot(st, &rt)
                && let Some(start_vis) = rotate::visual_angle(st, &rt)
            {
                state.select(rotate::sel_of(&rt));
                let center = v.to_screen(wx, wy);
                let grab_deg = rotate::screen_angle(center, origin).unwrap_or(start_vis);
                state.gesture = Some(Gesture::Rotate { target: rt, grab_deg, start_vis, to: p, moved: false });
            }
        }
        Tool::Force => {
            let place = pick_node(st, v, origin).map(edits::Place::Node).or_else(|| {
                pick_member(st, v, origin).map(|(id, at)| {
                    let len = st.member(&id).and_then(|m| st.length(m)).unwrap_or(0.0);
                    edits::Place::Member(id, round(round_at(at, len, state)))
                })
            });
            if let Some(place) = place {
                state.gesture = Some(Gesture::AimForce { place, from: origin, to: p });
            }
        }
        Tool::Support(kind) => {
            if let Some(node) = pick_node(st, v, origin) {
                state.gesture = Some(Gesture::AimSupport { node, kind, from: origin, to: p });
            }
        }
        _ => {}
    }
}

/// The Select tool's drag pressed at `p`: a grip, a load slid along its member, a move of what is
/// under the pointer (selecting it first) or a selection window.
fn select_gesture(st: &Structure, v: View, state: &mut State, adding: bool, p: Pos2) -> Option<Gesture> {
    let grip = grips::hit(&grips::grips(st, v, &state.sel), p);
    match (grip, pick(st, v, p)) {
        (Some(grip), _) => Some(Gesture::Grip { grip, to: p }),
        (None, Some(Sel::Load(k))) => {
            if !state.has(&Sel::Load(k)) {
                state.select(Sel::Load(k));
            }
            match load_on_member(st, k) {
                Some((_, at)) => Some(Gesture::Slide { load: k, start: at, at }),
                // A distributed load slides along its run of aligned members.
                None if matches!(st.loads.get(k), Some(Load::Distributed { .. })) => {
                    grips::body(st, v, k, p).map(|grip| Gesture::Grip { grip, to: p })
                }
                None => Some(Gesture::Grip { grip: grips::Grip::Point(k), to: p }),
            }
        }
        (None, Some(hit)) => {
            let w = v.to_world(p);
            let anchor = grabbed(st, &hit, w);
            if !state.has(&hit) {
                if adding {
                    state.sel.push(hit);
                } else {
                    state.select(hit);
                }
            }
            Some(Gesture::Move { from: w, to: w, anchor })
        }
        (None, None) => {
            if !adding {
                state.sel.clear();
            }
            Some(Gesture::Window { from: p, to: p })
        }
    }
}

/// The gesture under way follows the pointer at `p`.
fn update_gesture(st: &Structure, v: View, state: &mut State, p: Pos2) {
    let (snap_on, grid) = (state.snap, state.grid);
    match &mut state.gesture {
        Some(Gesture::Move { to, .. }) => *to = v.to_world(p),
        Some(Gesture::Slide { load, at, .. }) => {
            if let Some((a, len)) = along(st, *load, v, p) {
                let r = if snap_on && grid > 0.0 { (a / grid).round() * grid } else { (a * 1000.0).round() / 1000.0 };
                *at = r.clamp(0.0, len);
            }
        }
        Some(Gesture::Window { to, .. } | Gesture::Grip { to, .. } | Gesture::AimForce { to, .. } | Gesture::AimSupport { to, .. }) => {
            *to = p;
        }
        Some(Gesture::Rotate { to, moved, .. }) => {
            if (*to - p).length() > 0.5 {
                *moved = true;
            }
            *to = p;
        }
        None => {}
    }
}

/// The drag ended: the gesture `g` is committed to the session.
fn finish_gesture(app: &mut WordApp, resp: &egui::Response, src: &Structure, st: &Structure, v: View, state: &mut State, g: Gesture) {
    let shift = resp.ctx.input(|i| i.modifiers.shift);
    let snap_rot = state.snap != shift;
    match g {
        Gesture::Move { from, to, anchor } => {
            let (dx, dy) = step(from, to, anchor, state);
            if dx != 0.0 || dy != 0.0 {
                let moved = moved(src, &moved_nodes(st, &state.sel), dx, dy);
                let _ = app.run("structure.set", json!({"structure": moved}));
            }
        }
        Gesture::Slide { load, start, at } => {
            if let Some(lj) = slid(src, load, start, at) {
                let _ = app.run("structure.load", json!({"index": load, "load": lj}));
            }
        }
        Gesture::Grip { grip, to } => {
            grips::commit(app, src, st, v, state, &grip, to, shift);
        }
        Gesture::Window { from, to } => {
            let r = Rect::from_two_pos(from, to);
            let taken = if to.x < from.x { grips::crossing(st, v, r) } else { inside(st, v, r) };
            for s in taken {
                if !state.has(&s) {
                    state.sel.push(s);
                }
            }
        }
        Gesture::Rotate { target, grab_deg, start_vis, to, moved } => {
            if moved
                && let Some((wx, wy)) = rotate::pivot(st, &target)
                && let Some(cur_deg) = rotate::screen_angle(v.to_screen(wx, wy), to)
            {
                let raw_vis = rotate::norm_deg(start_vis + rotate::ang_diff(cur_deg, grab_deg));
                let (vis, _) = rotate::snap_visual_angle(st, &target, raw_vis, snap_rot);
                if let Some(stored) = rotate::stored_angle_for_visual(st, &target, vis) {
                    rotate::commit_target(app, src, st, &target, stored, true);
                }
            }
        }
        Gesture::AimForce { place, from, to } => {
            let aimed = (to - from).length() >= 9.0;
            if aimed || !resp.clicked() {
                let deg = if aimed { aimed_force_angle(st, &place, from, to, snap_rot) } else { -90.0 };
                let load = match place {
                    edits::Place::Node(id) => json!({"type": "force", "node": id, "value": 10.0, "angle": round(deg)}),
                    edits::Place::Member(id, at) => json!({"type": "force", "member": id, "at": round(at), "value": 10.0, "angle": round(deg)}),
                };
                let idx = st.loads.len();
                if app.run("structure.load", json!({"load": load})).is_ok() {
                    state.select_new_load(idx);
                }
            }
        }
        Gesture::AimSupport { node, kind, from, to } => {
            let aimed = (to - from).length() >= 10.0;
            if aimed || !resp.clicked() {
                let deg = if aimed { aimed_support_angle(st, &node, kind, from, to, snap_rot) } else { 0.0 };
                if app.run("structure.support", json!({"node": node, "kind": kind.name(), "angle": round(deg)})).is_ok() {
                    state.select(Sel::Node(node));
                }
            }
        }
    }
}

/// The stored angle of a new force at `place` aimed by dragging from `from` to `to`, snapped like
/// the protractor.
fn aimed_force_angle(st: &Structure, place: &edits::Place, from: Pos2, to: Pos2, snap_rot: bool) -> f64 {
    let raw = rotate::screen_angle(from, to).unwrap_or(-90.0);
    let mut temp = st.clone();
    let idx = temp.loads.len();
    temp.loads.push(match place {
        edits::Place::Node(id) => {
            Load::Force { node: Some(id.clone()), member: None, at: Num::default(), value: Num::new(10.0), angle: Num::new(raw) }
        }
        edits::Place::Member(id, at) => {
            Load::Force { node: None, member: Some(id.clone()), at: Num::new(*at), value: Num::new(10.0), angle: Num::new(raw) }
        }
    });
    rotate::snap_visual_angle(&temp, &rotate::RotTarget::Force(idx), raw, snap_rot).0
}

/// The stored angle of a new support of `kind` at `node` aimed by dragging from `from` to `to`,
/// snapped like the protractor.
fn aimed_support_angle(st: &Structure, node: &str, kind: SupportKind, from: Pos2, to: Pos2, snap_rot: bool) -> f64 {
    let raw_vis = rotate::screen_angle(from, to).unwrap_or(-90.0);
    let mut temp = st.clone();
    temp.supports.retain(|s| s.node != node);
    temp.supports.push(strix_structure::Support { node: node.to_string(), kind, angle: Num::new(0.0) });
    let rt = rotate::RotTarget::Support(node.to_string());
    let (vis, _) = rotate::snap_visual_angle(&temp, &rt, raw_vis, snap_rot);
    rotate::norm_deg(vis + 90.0)
}

/// `(preview_structure, target, vis_deg, start_vis, snap_ref)` of a rotation or aim under way.
pub(super) type RotState = (Structure, rotate::RotTarget, f64, Option<f64>, Option<rotate::SnapRef>);

/// Computes the [`RotState`] for an active rotation or aim gesture.
pub(super) fn gesture_rotation_state(st: &Structure, v: View, state: &State, shift: bool) -> Option<RotState> {
    let snap_rot = state.snap != shift;
    match &state.gesture {
        Some(Gesture::Rotate { target, grab_deg, start_vis, to, .. }) => {
            let (wx, wy) = rotate::pivot(st, target)?;
            let center = v.to_screen(wx, wy);
            let cur_deg = rotate::screen_angle(center, *to).unwrap_or(*grab_deg);
            let raw_vis = rotate::norm_deg(start_vis + rotate::ang_diff(cur_deg, *grab_deg));
            let (vis, sref) = rotate::snap_visual_angle(st, target, raw_vis, snap_rot);
            let stored = rotate::stored_angle_for_visual(st, target, vis)?;
            Some((rotate::preview_target(st, target, stored), target.clone(), vis, Some(*start_vis), sref))
        }
        Some(Gesture::AimForce { place, from, to }) if (*to - *from).length() >= 9.0 => {
            let raw = rotate::screen_angle(*from, *to).unwrap_or(-90.0);
            let mut out = st.clone();
            let idx = out.loads.len();
            out.loads.push(match place {
                edits::Place::Node(id) => {
                    Load::Force { node: Some(id.clone()), member: None, at: Num::default(), value: Num::new(10.0), angle: Num::new(-90.0) }
                }
                edits::Place::Member(id, at) => {
                    Load::Force { node: None, member: Some(id.clone()), at: Num::new(*at), value: Num::new(10.0), angle: Num::new(-90.0) }
                }
            });
            let rt = rotate::RotTarget::Force(idx);
            let (vis, sref) = rotate::snap_visual_angle(&out, &rt, raw, snap_rot);
            out = rotate::preview_target(&out, &rt, vis);
            Some((out, rt, vis, None, sref))
        }
        Some(Gesture::AimSupport { node, kind, from, to }) if (*to - *from).length() >= 10.0 => {
            let raw = rotate::screen_angle(*from, *to).unwrap_or(-90.0);
            let mut out = st.clone();
            out.supports.retain(|s| s.node != *node);
            out.supports.push(strix_structure::Support { node: node.clone(), kind: *kind, angle: Num::new(0.0) });
            let rt = rotate::RotTarget::Support(node.clone());
            let (vis, sref) = rotate::snap_visual_angle(&out, &rt, raw, snap_rot);
            let stored = rotate::norm_deg(vis + 90.0);
            out = rotate::preview_target(&out, &rt, stored);
            Some((out, rt, vis, None, sref))
        }
        _ => None,
    }
}

/// Esc, Delete, the arrows, Tab, tool shortcuts and Select All on the sheet.
pub(super) fn keys(app: &mut WordApp, ui: &Ui, resp: &egui::Response, src: &Structure, st: &Structure, v: View, state: &mut State) -> bool {
    use egui::{Key, Modifiers};
    let busy = state.gesture.is_some() || state.start.is_some() || state.tool != Tool::Select || !state.sel.is_empty();
    let selected = !state.sel.is_empty();
    let hovered = resp.hover_pos();
    let (esc, esc_free, del, all, tab, tool_key, arrows, shift) = ui.input_mut(|i| {
        let esc = busy && i.consume_key(Modifiers::NONE, Key::Escape);
        let esc_free = !busy && i.key_pressed(Key::Escape);
        let del = selected && (i.consume_key(Modifiers::NONE, Key::Delete) || i.consume_key(Modifiers::NONE, Key::Backspace));
        let all = i.consume_key(Modifiers::COMMAND, Key::A);
        let tab = hovered.is_some() && i.consume_key(Modifiers::NONE, Key::Tab);
        let mut tkey = None;
        for (k, t) in [
            (Key::V, Tool::Select),
            (Key::R, Tool::Rotate),
            (Key::N, Tool::Node),
            (Key::M, Tool::Member),
            (Key::F, Tool::Force),
            (Key::C, Tool::Couple),
            (Key::D, Tool::Distributed),
            (Key::H, Tool::Hinge),
            (Key::E, Tool::Erase),
        ] {
            if i.consume_key(Modifiers::NONE, k) {
                tkey = Some(t);
            }
        }
        let shift = i.modifiers.shift;
        let arrow_mods = if shift { Modifiers::SHIFT } else { Modifiers::NONE };
        let can_arrow = selected || state.tool == Tool::Rotate;
        let mut count = |k: Key| if can_arrow { f64::from(u32::try_from(i.count_and_consume_key(arrow_mods, k)).unwrap_or(0)) } else { 0.0 };
        let dir = (count(Key::ArrowRight) - count(Key::ArrowLeft), count(Key::ArrowUp) - count(Key::ArrowDown));
        (esc, esc_free, del, all, tab, tkey, dir, shift)
    });
    if esc {
        if state.gesture.take().is_some() || state.start.take().is_some() {
        } else if state.tool != Tool::Select {
            state.tool = Tool::Select;
        } else {
            state.sel.clear();
        }
    }
    if let Some(t) = tool_key {
        state.tool = t;
        state.start = None;
        state.gesture = None;
    }
    if tab && let Some(p) = hovered {
        let candidates = hits(st, v, p);
        if !candidates.is_empty() {
            state.cycle = state.cycle.wrapping_add(1);
            if let Some(chosen) = candidates.get(state.cycle % candidates.len()).cloned() {
                state.select(chosen);
            }
        }
    }
    if all {
        menu::select_all(st, state);
    }
    if del {
        let kept = without(src, &state.sel);
        if app.run("structure.set", json!({"structure": kept})).is_ok() {
            state.sel.clear();
        }
    }
    if arrows != (0.0, 0.0) {
        if state.tool == Tool::Rotate
            && let Some(rt) = rotate::active_target(st, &state.sel)
            && let Some(vis) = rotate::visual_angle(st, &rt)
            && let Some(cur_stored) = rotate::stored_angle_for_visual(st, &rt, vis)
        {
            let step_deg = if shift { 1.0 } else { 15.0 };
            let delta = (-arrows.0 + arrows.1) * step_deg;
            rotate::commit_target(app, src, st, &rt, cur_stored + delta, true);
        } else {
            let g = if state.grid > 0.0 { state.grid } else { 0.1 };
            let k = if shift { 10.0 } else { 1.0 };
            let ids = moved_nodes(st, &state.sel);
            if !ids.is_empty() {
                let moved = moved(src, &ids, arrows.0 * g * k, arrows.1 * g * k);
                let _ = app.run("structure.set", json!({"structure": moved}));
            } else if let Some(Sel::Load(idx)) = state.primary().cloned()
                && let Some((m_id, cur_at)) = load_on_member(st, idx)
            {
                let len = st.member(&m_id).and_then(|m| st.length(m)).unwrap_or(0.0);
                let step_s = (arrows.0 + arrows.1) * g * k;
                let new_at = (cur_at + step_s).clamp(0.0, len);
                if let Some(lj) = slid(src, idx, cur_at, new_at) {
                    let _ = app.run("structure.load", json!({"index": idx, "load": lj}));
                }
            }
        }
    }
    esc_free
}

/// The move from `from` to `to`. When snapping, the node grabbed (`anchor`) lands on the grid;
/// without one, the move is a whole number of grid steps.
pub(super) fn step(from: (f64, f64), to: (f64, f64), anchor: Option<(f64, f64)>, state: &State) -> (f64, f64) {
    let (dx, dy) = (to.0 - from.0, to.1 - from.1);
    if !(state.snap && state.grid > 0.0) {
        return (round(dx), round(dy));
    }
    let g = state.grid;
    let on = |v: f64| (v / g).round() * g;
    match anchor {
        Some((ax, ay)) => (round(on(ax + dx) - ax), round(on(ay + dy) - ay)),
        None => (round(on(dx)), round(on(dy))),
    }
}

/// The node a drag that starts on `hit` at world point `w` carries: the node itself, or the
/// member's end nearest the point grabbed.
pub(super) fn grabbed(st: &Structure, hit: &Sel, w: (f64, f64)) -> Option<(f64, f64)> {
    let at = |id: &str| st.node(id).map(|n| (n.x.value, n.y.value));
    match hit {
        Sel::Node(id) => at(id),
        Sel::Member(id) => {
            let m = st.member(id)?;
            let (a, b) = (at(&m.a)?, at(&m.b)?);
            let d = |p: (f64, f64)| (p.0 - w.0).hypot(p.1 - w.1);
            Some(if d(b) < d(a) { b } else { a })
        }
        Sel::Load(_) => None,
    }
}

/// Load `k` of `src` slid along its member from `start` to `at` (resolved values), as
/// `structure.load` takes it; `None` when it did not move. An `at` written as an expression stays
/// one (`L/2` → `L/2 + 0.5`).
pub(super) fn slid(src: &Structure, k: usize, start: f64, at: f64) -> Option<Value> {
    if !(at - start).is_finite() || (at - start).abs() <= 1e-9 {
        return None;
    }
    let l = src.loads.get(k)?;
    let (Load::Force { at: current, .. } | Load::Moment { at: current, .. }) = l else { return None };
    let new = shifted(current, at - start);
    let mut lj = serde_json::to_value(l).ok()?;
    if !lj.is_object() {
        return None;
    }
    lj["at"] = serde_json::to_value(new).ok()?;
    Some(lj)
}

/// The nodes a move takes: those selected and the ends of the selected members.
pub(super) fn moved_nodes(st: &Structure, sel: &[Sel]) -> Vec<String> {
    let mut ids: Vec<String> = Vec::new();
    let mut push = |id: &str| {
        if !ids.iter().any(|x| x == id) {
            ids.push(id.to_string());
        }
    };
    for s in sel {
        match s {
            Sel::Node(id) => push(id),
            Sel::Member(id) => {
                if let Some(m) = st.member(id) {
                    push(&m.a);
                    push(&m.b);
                }
            }
            Sel::Load(_) => {}
        }
    }
    ids
}

/// A number moved by `d`: an expression stays one (`L` → `L + 0.5`).
/// A number moved by `d`: an expression stays one (`L` → `L + 0.5`), a step already added to it
/// taking the new one (`L + 0.5` → `L + 1`, back to `L` at zero).
pub(super) fn shifted(n: &Num, d: f64) -> Num {
    if d == 0.0 || !d.is_finite() {
        return n.clone();
    }
    let Some(e) = &n.expr else { return Num::new(round(n.value + d)) };
    let (base, k) = split_step(e);
    let k = round(k + d);
    if k == 0.0 { Num::expr(base) } else { Num::expr(&format!("{base} {} {}", if k < 0.0 { "-" } else { "+" }, round(k.abs()))) }
}

/// An expression and the plain number added at its end (` + 0.5`, ` - 2`) as a move writes it:
/// (`L`, 0.5); (the whole, 0) without one.
pub(super) fn split_step(e: &str) -> (&str, f64) {
    for (op, sign) in [(" + ", 1.0), (" - ", -1.0)] {
        if let Some(i) = e.rfind(op)
            && let Ok(v) = e[i + op.len()..].trim().parse::<f64>()
            && v.is_finite()
            && !e[..i].trim().is_empty()
        {
            // Not when the other operator comes later (`L + 1 - x`): the number must end it.
            return (e[..i].trim_end(), sign * v);
        }
    }
    (e, 0.0)
}

/// `src` with nodes `ids` moved by `(dx, dy)`, as `structure.set` takes it.
pub(super) fn moved(src: &Structure, ids: &[String], dx: f64, dy: f64) -> Value {
    let mut out = src.clone();
    for n in out.nodes.iter_mut().filter(|n| ids.contains(&n.id)) {
        n.x = shifted(&n.x, dx);
        n.y = shifted(&n.y, dy);
    }
    serde_json::to_value(&out).unwrap_or(Value::Null)
}

/// `src` without the selection: a node goes with its members, support and loads, a member with
/// its loads.
pub(super) fn without(src: &Structure, sel: &[Sel]) -> Value {
    let nodes: Vec<&str> = sel.iter().filter_map(|s| if let Sel::Node(id) = s { Some(id.as_str()) } else { None }).collect();
    let mut members: Vec<String> = sel.iter().filter_map(|s| if let Sel::Member(id) = s { Some(id.clone()) } else { None }).collect();
    members.extend(src.members.iter().filter(|m| nodes.contains(&m.a.as_str()) || nodes.contains(&m.b.as_str())).map(|m| m.id.clone()));
    let loads: Vec<usize> = sel.iter().filter_map(|s| if let Sel::Load(k) = s { Some(*k) } else { None }).collect();
    let mut out = src.clone();
    out.nodes.retain(|n| !nodes.contains(&n.id.as_str()));
    out.members.retain(|m| !members.contains(&m.id));
    out.supports.retain(|s| !nodes.contains(&s.node.as_str()));
    let mut k = 0;
    out.loads.retain(|l| {
        let i = k;
        k += 1;
        let (node, member) = match l {
            Load::Force { node, member, .. } | Load::Moment { node, member, .. } => (node.as_deref(), member.as_deref()),
            Load::Distributed { member, then, .. } => {
                if then.iter().any(|m| members.iter().any(|x| x == m)) {
                    return false;
                }
                (None, Some(member.as_str()))
            }
        };
        !loads.contains(&i) && !node.is_some_and(|n| nodes.contains(&n)) && !member.is_some_and(|m| members.iter().any(|x| x == m))
    });
    serde_json::to_value(&out).unwrap_or(Value::Null)
}
