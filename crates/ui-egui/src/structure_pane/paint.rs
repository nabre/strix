//! Painting the sheet: the grid, the structure with the gesture under way, highlights, ghosts
//! of the current tool, the rotation protractor and the readouts.

use super::{
    Align2, Color32, EraseTarget, FontId, Gesture, Load, MM, Num, PX_PER_MM, PlotAnchor, PlotPrim, Pos2, Rect, RotState, Sel, Shape, State, Stroke,
    Structure, Tool, Ui, View, edits, gesture_rotation_state, grips, kind_label, load_shape, moved_nodes, pick, pick_erase, pick_member,
    pick_member_end, pick_node, pos2, rotate, round_at, snap, snap_member_end, step, support_rect, ts, vec2,
};

/// The sheet: grid, structure (with the drag under way), selection, hover, protractor, tool ghosts,
/// selection window, the member being drawn and the HUD readouts.
pub(super) fn paint_sheet(ui: &Ui, resp: &egui::Response, st: &Structure, v: View, state: &State) {
    let rect = v.rect;
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 2.0, Color32::WHITE);
    grid_lines(&painter, v, state.grid);
    let shift = ui.input(|i| i.modifiers.shift);

    let rot_state = gesture_rotation_state(st, v, state, shift);
    let mut shown = match &rot_state {
        Some((preview_st, ..)) => preview_st.clone(),
        None => gesture_preview(st, v, state, shift),
    };
    shown.diagrams.dimensions = state.dims;
    let origin = v.to_world(rect.min);
    let prims = shown.schema_prims(v.s / f64::from(PX_PER_MM), origin, strix_calc::Options::default());
    paint_prims(&painter, rect.min, &prims);

    let accent = Color32::from_rgb(0xE0, 0x7B, 0x1F);
    let crimson = Color32::from_rgb(0xDC, 0x26, 0x26);
    let hover = resp.hover_pos();

    let hovered_select = hover.filter(|_| state.tool == Tool::Select && state.gesture.is_none()).and_then(|p| pick(&shown, v, p));
    let hovered_erase = hover.filter(|_| state.tool == Tool::Erase && state.gesture.is_none()).and_then(|p| pick_erase(&shown, v, p));
    let hovered_rot = hover.filter(|_| state.tool == Tool::Rotate && state.gesture.is_none()).and_then(|p| rotate::pick_rotatable(&shown, v, p));

    if let Some(h) = &hovered_select
        && !state.has(h)
    {
        highlight(&painter, &shown, v, h, accent.linear_multiply(0.4));
    }
    if let Some(et) = &hovered_erase {
        match et {
            EraseTarget::Load(k) => highlight(&painter, &shown, v, &Sel::Load(*k), crimson),
            EraseTarget::Support(id) => {
                if let Some(sr) = support_rect(&shown, v, id) {
                    painter.rect_filled(sr.expand(2.0), 3.0, crimson.linear_multiply(0.18));
                    painter.rect_stroke(sr.expand(2.0), 3.0, Stroke::new(1.8, crimson), egui::StrokeKind::Outside);
                }
            }
            EraseTarget::Node(id) => highlight(&painter, &shown, v, &Sel::Node(id.clone()), crimson),
            EraseTarget::Member(id) => highlight(&painter, &shown, v, &Sel::Member(id.clone()), crimson),
        }
    }
    for s in &state.sel {
        highlight(&painter, &shown, v, s, accent);
    }
    if let Some(Sel::Member(id)) = state.primary() {
        grips::paint_member_cue(&painter, &shown, v, id);
    }

    paint_rotation(&painter, &shown, v, state, rot_state.as_ref(), hovered_rot.as_ref());

    let handles = if state.tool == Tool::Select { grips::grips(&shown, v, &state.sel) } else { Vec::new() };
    let dragged_grip = if let Some(Gesture::Grip { grip, to }) = &state.gesture { Some((grip, *to, shift)) } else { None };
    if state.tool == Tool::Select {
        grips::paint(&painter, st, v, state, &handles, hover, dragged_grip);
    }

    let mut over_tool_target = hovered_erase.is_some() || hovered_rot.is_some();
    if let Some(p) = hover.filter(|_| state.gesture.is_none()) {
        paint_tool_ghost(&painter, &shown, v, p, state, accent, &mut over_tool_target);
    }

    let over_grip = (state.tool == Tool::Select && hover.is_some_and(|p| grips::hit(&handles, p).is_some()))
        || (state.tool == Tool::Rotate
            && rotate::active_target(&shown, &state.sel).and_then(|rt| rotate::pivot(&shown, &rt)).zip(hover).is_some_and(|((wx, wy), p)| {
                let d = (v.to_screen(wx, wy) - p).length();
                (d - rotate::PROTRACTOR_R).abs() <= 14.0
            }));
    let dragging = matches!(
        state.gesture,
        Some(
            Gesture::Grip { .. }
                | Gesture::Move { .. }
                | Gesture::Slide { .. }
                | Gesture::Rotate { .. }
                | Gesture::AimForce { .. }
                | Gesture::AimSupport { .. }
        )
    );
    let crosshair = matches!(state.tool, Tool::Node | Tool::Member);
    grips::cursor(ui.ctx(), over_grip, dragging, crosshair, over_tool_target);

    if let Some(Gesture::Window { from, to }) = &state.gesture {
        grips::paint_window(&painter, *from, *to);
    }

    if let Some(p) = hover
        && !over_grip
        && state.gesture.is_none()
    {
        if let Some(et) = &hovered_erase
            && let Some(text) = grips::erase_tag(&shown, et)
        {
            grips::paint_tag_styled(
                &painter,
                rect,
                p,
                &text,
                Color32::from_rgba_unmultiplied(0xFE, 0xE2, 0xE2, 244),
                crimson,
                Color32::from_rgb(0x99, 0x1B, 0x1B),
            );
        } else if let Some(h) = &hovered_select
            && let Some(text) = grips::tag(&shown, h)
        {
            grips::paint_tag(&painter, rect, p, &text);
        } else if let Some(hrt) = &hovered_rot
            && let Some(text) = grips::tag(&shown, &rotate::sel_of(hrt))
        {
            grips::paint_tag(&painter, rect, p, &text);
        }
    }

    let snapped = hover.map(|p| {
        let (raw_pt, node) = snap(st, v, p, state);
        let pt = if state.tool == Tool::Member { snap_member_end(state.start, raw_pt, node.is_some(), shift, state) } else { raw_pt };
        (pt, node)
    });

    if let Some(snapped) = &snapped {
        paint_drawing(&painter, st, v, state, snapped, accent);
    }

    let sheet_border = match state.tool {
        Tool::Select => Stroke::new(1.0, Color32::from_gray(210)),
        Tool::Erase => Stroke::new(1.5, crimson.linear_multiply(0.75)),
        Tool::Rotate => Stroke::new(1.5, Color32::from_rgb(0xE1, 0x1D, 0x48).linear_multiply(0.75)),
        _ => Stroke::new(1.5, accent.linear_multiply(0.75)),
    };
    painter.rect_stroke(rect, 2.0, sheet_border, egui::StrokeKind::Inside);

    let unit = ts(st.length_unit.symbol());
    let readout = if let Some((_, ref rt, vis, _, ref sref)) = rot_state {
        Some(rotate::readout_for(&shown, rt, vis, sref.as_ref()))
    } else {
        match &state.gesture {
            Some(Gesture::Move { from, to, anchor }) => {
                let (dx, dy) = step(*from, *to, *anchor, state);
                Some(format!("Δx = {} {unit}   Δy = {} {unit}", short(dx), short(dy)))
            }
            Some(Gesture::Slide { at, .. }) => Some(format!("{} = {} {unit}", ts("at"), short(*at))),
            Some(Gesture::Grip { grip, to }) => Some(grips::readout(st, v, state, grip, *to, shift)),
            _ => snapped.as_ref().map(|((x, y), node)| {
                let snap_tag = match node {
                    Some(id) => format!("   ·   ● {id}"),
                    None if state.snap => format!("   ·   ⊞ {}", short(state.grid)),
                    None => String::new(),
                };
                format!("x = {} {unit}   y = {} {unit}{snap_tag}", short(*x), short(*y))
            }),
        }
    };
    if let Some(text) = readout.filter(|t| !t.is_empty()) {
        paint_hud_pill(&painter, rect.left_bottom() + vec2(6.0, -6.0), Align2::LEFT_BOTTOM, &text);
    }
    if !state.sel.is_empty() {
        let n = state.sel.len().to_string();
        let right_text = crate::i18n::fmt(ts("{n} selected · Del removes · arrows move"), &[("n", &n)]);
        paint_hud_pill(&painter, rect.right_bottom() + vec2(-6.0, -6.0), Align2::RIGHT_BOTTOM, &right_text);
    }
}

/// `st` as shown during a move, a slide or a grip's drag (unchanged otherwise).
fn gesture_preview(st: &Structure, v: View, state: &State, shift: bool) -> Structure {
    let mut s = st.clone();
    match &state.gesture {
        Some(Gesture::Move { from, to, anchor }) => {
            let (dx, dy) = step(*from, *to, *anchor, state);
            let ids = moved_nodes(st, &state.sel);
            for n in s.nodes.iter_mut().filter(|n| ids.contains(&n.id)) {
                n.x = Num::new(n.x.value + dx);
                n.y = Num::new(n.y.value + dy);
            }
        }
        Some(Gesture::Slide { load, at, .. }) => {
            if let Some(Load::Force { at: a, .. } | Load::Moment { at: a, .. }) = s.loads.get_mut(*load) {
                *a = Num::new(*at);
            }
        }
        Some(Gesture::Grip { grip, to }) => s = grips::preview(st, v, state, grip, *to, shift),
        _ => {}
    }
    s
}

/// The protractor: the rotation or aim under way, else (Rotate tool) the selected vector's and a
/// faint one on the vector under the pointer.
fn paint_rotation(
    painter: &egui::Painter,
    shown: &Structure,
    v: View,
    state: &State,
    rot_state: Option<&RotState>,
    hovered_rot: Option<&rotate::RotTarget>,
) {
    if let Some((_, rt, vis, start_vis, sref)) = rot_state {
        rotate::paint_protractor(painter, shown, v, rt, rotate::Dial { vis_deg: *vis, start_vis: *start_vis, snap_ref: sref.as_ref(), faint: false });
        return;
    }
    if state.tool != Tool::Rotate {
        return;
    }
    let active_rt = rotate::active_target(shown, &state.sel);
    if let Some(ref rt) = active_rt
        && let Some(vis) = rotate::visual_angle(shown, rt)
    {
        let (_, sref) = rotate::snap_visual_angle(shown, rt, vis, true);
        rotate::paint_protractor(painter, shown, v, rt, rotate::Dial { vis_deg: vis, start_vis: None, snap_ref: sref.as_ref(), faint: false });
    }
    if let Some(hrt) = hovered_rot
        && active_rt.as_ref() != Some(hrt)
        && let Some(vis) = rotate::visual_angle(shown, hrt)
    {
        let crimson = Color32::from_rgb(0xDC, 0x26, 0x26);
        highlight(painter, shown, v, &rotate::sel_of(hrt), crimson.linear_multiply(0.45));
        rotate::paint_protractor(painter, shown, v, hrt, rotate::Dial { vis_deg: vis, start_vis: None, snap_ref: None, faint: true });
    }
}

/// The member being drawn (from `state.start` to the snapped point, with its length and slope) and
/// the Node and Member tools' crosshair.
fn paint_drawing(painter: &egui::Painter, st: &Structure, v: View, state: &State, snapped: &((f64, f64), Option<String>), accent: Color32) {
    let ((x, y), node) = snapped;
    if let Some((x0, y0)) = state.start {
        let (p0, p1) = (v.to_screen(x0, y0), v.to_screen(*x, *y));
        painter.line_segment([p0, p1], Stroke::new(1.8, accent));
        painter.circle_filled(p0, 3.5, accent);
        painter.circle_filled(p1, 3.5, accent);
        let len = (*x - x0).hypot(*y - y0);
        if len > 1e-6 {
            let deg = (*y - y0).atan2(*x - x0).to_degrees();
            let lu = ts(st.length_unit.symbol());
            let badge = format!("L = {} {lu} · {}°", short(len), short(deg));
            grips::paint_tag(painter, v.rect, pos2(0.5 * (p0.x + p1.x), 0.5 * (p0.y + p1.y) - 18.0), &badge);
        }
    }
    if matches!(state.tool, Tool::Node | Tool::Member) {
        let p = v.to_screen(*x, *y);
        let c = if node.is_some() { accent } else { Color32::from_rgb(0x25, 0x63, 0xEB) };
        painter.line_segment([p - vec2(7.0, 0.0), p + vec2(7.0, 0.0)], Stroke::new(1.0, c));
        painter.line_segment([p - vec2(0.0, 7.0), p + vec2(0.0, 7.0)], Stroke::new(1.0, c));
        if state.tool == Tool::Node && node.is_none() {
            painter.circle_stroke(p, 4.0, Stroke::new(1.4, c));
        }
    }
}

/// Paints a translucent rounded HUD status pill anchored at `anchor_pos`.
fn paint_hud_pill(painter: &egui::Painter, anchor_pos: Pos2, align: Align2, text: &str) {
    let galley = painter.layout_no_wrap(text.to_string(), FontId::proportional(11.0), Color32::from_gray(0x28));
    let pad = vec2(7.0, 3.0);
    let size = galley.size() + pad * 2.0;
    let r = align.anchor_size(anchor_pos, size);
    painter.rect_filled(r, 3.0, Color32::from_rgba_unmultiplied(255, 255, 255, 224));
    painter.rect_stroke(r, 3.0, Stroke::new(0.8, Color32::from_gray(205)), egui::StrokeKind::Inside);
    painter.galley(r.min + pad, galley, Color32::from_gray(0x28));
}

/// Paints live target highlights & ghost previews for `Support`, `Hinge`, `Force`, `Couple`, and
/// `Distributed` tools while hovering at `p`.
fn paint_tool_ghost(painter: &egui::Painter, st: &Structure, v: View, p: Pos2, state: &State, accent: Color32, over_target: &mut bool) {
    let load_col = Color32::from_rgb(0xB0, 0x3A, 0x2E).linear_multiply(0.65);
    match state.tool {
        Tool::Support(kind) => {
            if let Some(id) = pick_node(st, v, p)
                && let Some(n) = st.node(&id)
            {
                *over_target = true;
                let np = v.to_screen(n.x.value, n.y.value);
                painter.circle_stroke(np, 7.5, Stroke::new(2.0, accent));
                let tag = format!("{}: {}", ts(kind_label(Some(kind))), crate::i18n::fmt(ts("Node {n}"), &[("n", &id)]));
                grips::paint_tag(painter, v.rect, p, &tag);
            }
        }
        Tool::Hinge => {
            if let Some(id) = pick_node(st, v, p)
                && let Some(n) = st.node(&id)
            {
                *over_target = true;
                let np = v.to_screen(n.x.value, n.y.value);
                painter.circle(np, 4.5, Color32::WHITE, Stroke::new(1.8, accent));
            } else if let Some((id, end_b)) = pick_member_end(st, v, p)
                && let Some(m) = st.member(&id)
                && let (Some(a), Some(b)) = (st.node(&m.a), st.node(&m.b))
            {
                *over_target = true;
                let (pa, pb) = (v.to_screen(a.x.value, a.y.value), v.to_screen(b.x.value, b.y.value));
                let d = pb - pa;
                let u = if d.length() > 0.0 { d / d.length() } else { vec2(1.0, 0.0) };
                let hp = if end_b { pb - u * 6.5 } else { pa + u * 6.5 };
                painter.circle(hp, 4.0, Color32::WHITE, Stroke::new(1.8, accent));
                let end_name = if end_b { &m.b } else { &m.a };
                grips::paint_tag(painter, v.rect, p, &crate::i18n::fmt(ts("Hinge at end {n}"), &[("n", end_name)]));
            }
        }
        Tool::Force | Tool::Couple => {
            let landing = if let Some(id) = pick_node(st, v, p) {
                st.node(&id).map(|n| (v.to_screen(n.x.value, n.y.value), crate::i18n::fmt(ts("At node {n}"), &[("n", &id)])))
            } else if let Some((id, at)) = pick_member(st, v, p) {
                let len = st.member(&id).and_then(|m| st.length(m)).unwrap_or(0.0);
                let sat = round(round_at(at, len, state));
                edits::point_on(st, &id, sat).map(|(wx, wy)| {
                    let lu = ts(st.length_unit.symbol());
                    (v.to_screen(wx, wy), format!("{} · {} = {} {lu}", crate::i18n::fmt(ts("Member {n}"), &[("n", &id)]), ts("at"), short(sat)))
                })
            } else {
                None
            };
            if let Some((lp, label)) = landing {
                *over_target = true;
                if state.tool == Tool::Force {
                    let tail = lp - vec2(0.0, 11.0 * MM);
                    painter.line_segment([tail, lp - vec2(0.0, 5.0)], Stroke::new(1.8, load_col));
                    painter.add(Shape::convex_polygon(vec![lp, lp + vec2(-3.5, -7.0), lp + vec2(3.5, -7.0)], load_col, Stroke::NONE));
                } else {
                    painter.circle_stroke(lp, 4.0 * MM, Stroke::new(1.8, load_col));
                }
                grips::paint_tag(painter, v.rect, p, &label);
            }
        }
        Tool::Distributed => {
            if let Some((id, _)) = pick_member(st, v, p)
                && let Some(m) = st.member(&id)
                && let (Some(a), Some(b)) = (st.node(&m.a), st.node(&m.b))
            {
                *over_target = true;
                let (pa, pb) = (v.to_screen(a.x.value, a.y.value), v.to_screen(b.x.value, b.y.value));
                let off = vec2(0.0, -7.0 * MM);
                painter.add(Shape::closed_line(vec![pa, pb, pb + off, pa + off], Stroke::new(1.5, load_col)));
                grips::paint_tag(painter, v.rect, p, &crate::i18n::fmt(ts("Member {n}"), &[("n", &id)]));
            }
        }
        _ => {}
    }
}

/// Marks `s` on the sheet in `c` (including a node's support box when present).
fn highlight(p: &egui::Painter, st: &Structure, v: View, s: &Sel, c: Color32) {
    match s {
        Sel::Node(id) => {
            if let Some(n) = st.node(id) {
                let np = v.to_screen(n.x.value, n.y.value);
                p.circle_filled(np, 7.5, c.linear_multiply(0.18));
                p.circle_stroke(np, 6.5, Stroke::new(2.2, c));
                if let Some(sr) = support_rect(st, v, id) {
                    p.rect_stroke(sr.expand(1.5), 2.5, Stroke::new(1.2, c.linear_multiply(0.65)), egui::StrokeKind::Outside);
                }
            }
        }
        Sel::Member(id) => {
            if let Some(m) = st.member(id)
                && let (Some(a), Some(b)) = (st.node(&m.a), st.node(&m.b))
            {
                p.line_segment([v.to_screen(a.x.value, a.y.value), v.to_screen(b.x.value, b.y.value)], Stroke::new(5.5, c.linear_multiply(0.55)));
            }
        }
        Sel::Load(k) => match load_shape(st, v, *k).as_deref() {
            Some([a, b]) => {
                p.line_segment([*a, *b], Stroke::new(5.5, c.linear_multiply(0.55)));
            }
            Some([o]) => {
                p.circle_stroke(*o, 4.0 * MM + 2.0, Stroke::new(3.0, c.linear_multiply(0.6)));
            }
            Some(pts) if pts.len() == 4 => {
                p.add(Shape::closed_line(pts.to_vec(), Stroke::new(2.2, c)));
            }
            _ => {}
        },
    }
}

/// A number as typed back: rounded to a micro-unit, no binary noise.
pub(super) fn round(v: f64) -> f64 {
    (v * 1e6).round() / 1e6
}

/// A number as the pane shows it: up to three decimals, no trailing zeros.
pub(super) fn short(v: f64) -> String {
    strix_calc::trimmed(v, 3)
}

fn grid_lines(p: &egui::Painter, v: View, grid: f64) {
    if !(grid.is_finite() && grid > 0.0) {
        return;
    }
    let mut g = grid;
    while g * v.s < 8.0 {
        g *= 5.0;
    }
    let (x0, y1) = v.to_world(v.rect.min);
    let (x1, y0) = v.to_world(v.rect.max);
    let faint = Color32::from_gray(232);
    let axis = Color32::from_gray(200);
    let mut x = (x0 / g).floor() * g;
    let mut guard = 0;
    while x <= x1 && guard < 400 {
        let sx = v.to_screen(x, 0.0).x;
        p.line_segment([pos2(sx, v.rect.top()), pos2(sx, v.rect.bottom())], Stroke::new(1.0, if x.abs() < g * 1e-6 { axis } else { faint }));
        x += g;
        guard += 1;
    }
    let mut y = (y0 / g).floor() * g;
    guard = 0;
    while y <= y1 && guard < 400 {
        let sy = v.to_screen(0.0, y).y;
        p.line_segment([pos2(v.rect.left(), sy), pos2(v.rect.right(), sy)], Stroke::new(1.0, if y.abs() < g * 1e-6 { axis } else { faint }));
        y += g;
        guard += 1;
    }
}

/// Draws `strix-plot` primitives (paper mm, y down) with their origin at `at`.
fn paint_prims(p: &egui::Painter, at: Pos2, prims: &[PlotPrim]) {
    let q = |x: f64, y: f64| at + vec2(x as f32 * PX_PER_MM, y as f32 * PX_PER_MM);
    let rgb = |c: [u8; 3]| Color32::from_rgb(c[0], c[1], c[2]);
    let w = |mm: f64| (mm as f32 * PX_PER_MM).max(1.0);
    for prim in prims {
        match prim {
            PlotPrim::Path { pts, closed, stroke, fill, dash } => {
                let points: Vec<Pos2> = pts.iter().map(|&(x, y)| q(x, y)).collect();
                if points.len() < 2 {
                    continue;
                }
                if let (Some(f), true) = (fill, *closed) {
                    let stroke = stroke.map_or(Stroke::NONE, |(c, sw)| Stroke::new(w(sw), rgb(c)));
                    p.add(Shape::convex_polygon(points, rgb(*f), stroke));
                } else if let Some((c, sw)) = stroke {
                    let st = Stroke::new(w(*sw), rgb(*c));
                    if dash.is_empty() {
                        p.add(if *closed { Shape::closed_line(points, st) } else { Shape::line(points, st) });
                    } else {
                        p.extend(Shape::dashed_line(&points, st, 5.0, 3.0));
                    }
                }
            }
            PlotPrim::Dot { at: (x, y), r, fill, stroke } => {
                let c = q(*x, *y);
                p.circle(c, (*r as f32 * PX_PER_MM).max(1.5), rgb(*fill), stroke.map_or(Stroke::NONE, |(sc, sw)| Stroke::new(w(sw), rgb(sc))));
            }
            PlotPrim::Rect { rect: [x, y, rw, rh], fill, stroke } => {
                let r = Rect::from_min_max(q(*x, *y), q(x + rw, y + rh));
                if let Some(f) = fill {
                    p.rect_filled(r, 0.0, rgb(*f));
                }
                if let Some((c, sw)) = stroke {
                    p.rect_stroke(r, 0.0, Stroke::new(w(*sw), rgb(*c)), egui::StrokeKind::Middle);
                }
            }
            PlotPrim::TextAt { at: (x, y), text, height, angle, color } => {
                let size = (*height as f32 * PX_PER_MM / 0.7).clamp(6.0, 40.0);
                let galley = p.layout_no_wrap(text.clone(), FontId::proportional(size), rgb(*color));
                let rot = -(*angle as f32).to_radians();
                let rot = if rot.is_finite() { rot } else { 0.0 };
                // The galley's top left so that its centre lands on `at` once turned.
                let half = galley.size() * 0.5;
                let (s, c) = rot.sin_cos();
                let off = vec2(c * half.x - s * half.y, s * half.x + c * half.y);
                p.add(egui::epaint::TextShape::new(q(*x, *y) - off, galley, rgb(*color)).with_angle(rot));
            }
            PlotPrim::Text { at: (x, y), text, height, bold: _, anchor, color } => {
                let size = (*height as f32 * PX_PER_MM / 0.7).clamp(6.0, 40.0);
                let align = match anchor {
                    PlotAnchor::Left => Align2::LEFT_BOTTOM,
                    PlotAnchor::Center => Align2::CENTER_BOTTOM,
                    PlotAnchor::Right => Align2::RIGHT_BOTTOM,
                    PlotAnchor::TopCenter => Align2::CENTER_TOP,
                    PlotAnchor::MiddleRight => Align2::RIGHT_CENTER,
                };
                // The baseline is at `at`; a bottom-aligned galley ends a little below it.
                p.text(q(*x, *y) + vec2(0.0, size * 0.22), align, text, FontId::proportional(size), rgb(*color));
            }
        }
    }
}
