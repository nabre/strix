//! What is under the pointer on the sheet: the view's coordinates, snapping to the grid and to
//! nodes, and picking nodes, members, supports and loads (one, all of them, or those in a window).

use super::{EraseTarget, Load, PICK, PX_PER_MM, Pos2, Rect, Sel, State, Structure, SupportKind, pos2, round, vec2};

/// World ↔ screen on the sheet.
#[derive(Clone, Copy)]
pub(super) struct View {
    pub(super) rect: Rect,
    pub(super) cx: f64,
    pub(super) cy: f64,
    pub(super) s: f64,
}

impl View {
    pub(super) fn to_screen(self, x: f64, y: f64) -> Pos2 {
        let c = self.rect.center();
        pos2(c.x + ((x - self.cx) * self.s) as f32, c.y - ((y - self.cy) * self.s) as f32)
    }

    pub(super) fn to_world(self, p: Pos2) -> (f64, f64) {
        let c = self.rect.center();
        (self.cx + f64::from(p.x - c.x) / self.s, self.cy - f64::from(p.y - c.y) / self.s)
    }
}

/// The view that shows the whole structure in `rect`.
pub(super) fn fit(st: &Structure, rect: Rect) -> (f64, f64, f64) {
    let pts: Vec<(f64, f64)> = st.nodes.iter().map(|n| (n.x.value, n.y.value)).collect();
    if pts.is_empty() {
        return (2.0, 1.0, f64::from(rect.width()) / 8.0);
    }
    let (x0, x1) = pts.iter().fold((f64::MAX, f64::MIN), |(a, b), p| (a.min(p.0), b.max(p.0)));
    let (y0, y1) = pts.iter().fold((f64::MAX, f64::MIN), |(a, b), p| (a.min(p.1), b.max(p.1)));
    let (w, h) = ((x1 - x0).max(1e-6), (y1 - y0).max(1e-6));
    // Room round it for the supports, the loads and the chains of dimensions.
    let margin = 100.0;
    let sx = (f64::from(rect.width()) - 2.0 * margin).max(20.0) / w;
    let sy = (f64::from(rect.height()) - 2.0 * margin).max(20.0) / h;
    let s = sx.min(sy).clamp(1e-3, 1e6);
    ((x0 + x1) / 2.0, (y0 + y1) / 2.0, s)
}

/// The point the pointer snaps to: a node within reach, else the grid.
pub(super) fn snap(st: &Structure, v: View, p: Pos2, state: &State) -> ((f64, f64), Option<String>) {
    if let Some(n) = st.nodes.iter().min_by(|a, b| dist(v.to_screen(a.x.value, a.y.value), p).total_cmp(&dist(v.to_screen(b.x.value, b.y.value), p)))
        && dist(v.to_screen(n.x.value, n.y.value), p) <= f64::from(PICK)
    {
        return ((n.x.value, n.y.value), Some(n.id.clone()));
    }
    let (x, y) = v.to_world(p);
    if state.snap && state.grid > 0.0 {
        let g = state.grid;
        return (((x / g).round() * g, (y / g).round() * g), None);
    }
    ((x, y), None)
}

/// Constrains `pt` to 0°/45°/90° from `start` when `shift` is held and not snapped to an existing node.
pub(super) fn snap_member_end(start: Option<(f64, f64)>, pt: (f64, f64), on_node: bool, shift: bool, state: &State) -> (f64, f64) {
    let Some((x0, y0)) = start.filter(|_| shift && !on_node) else { return pt };
    let (dx, dy) = (pt.0 - x0, pt.1 - y0);
    let len = dx.hypot(dy);
    if len <= 1e-9 {
        return pt;
    }
    let ang = (dy.atan2(dx).to_degrees() / 45.0).round() * 45.0;
    let r = ang.to_radians();
    let (mut x, mut y) = (x0 + len * r.cos(), y0 + len * r.sin());
    if state.snap && state.grid > 0.0 {
        let g = state.grid;
        if r.sin().abs() < 1e-6 {
            x = (x / g).round() * g;
            y = y0;
        } else if r.cos().abs() < 1e-6 {
            x = x0;
            y = (y / g).round() * g;
        } else {
            let step = ((dx.abs().max(dy.abs())) / g).round() * g;
            x = x0 + step * r.cos().signum();
            y = y0 + step * r.sin().signum();
        }
    }
    (round(x), round(y))
}

fn dist(a: Pos2, b: Pos2) -> f64 {
    f64::from((a - b).length())
}

/// Screen bounding box of the support drawn on node `id`, if it has one.
pub(super) fn support_rect(st: &Structure, v: View, id: &str) -> Option<Rect> {
    let n = st.node(id)?;
    let s = st.supports.iter().find(|s| s.node == id)?;
    let p = v.to_screen(n.x.value, n.y.value);
    let phi = s.angle.value.to_radians();
    let down = vec2(phi.sin() as f32, phi.cos() as f32);
    let along = vec2(phi.cos() as f32, -(phi.sin() as f32));
    let depth = match s.kind {
        SupportKind::Fixed => 2.2,
        SupportKind::Link => 7.0,
        SupportKind::Slider => 6.0,
        _ => 5.0,
    } * MM;
    let half = 4.0 * MM;
    let corners = [p - along * half, p + along * half, p + along * half + down * depth, p - along * half + down * depth];
    let mut r = Rect::NOTHING;
    for c in corners {
        r.extend_with(c);
    }
    Some(r)
}

/// Picks the node whose support symbol lies under screen point `p`.
pub(super) fn pick_support_node(st: &Structure, v: View, p: Pos2) -> Option<String> {
    for s in st.supports.iter().rev() {
        let Some(n) = st.node(&s.node) else { continue };
        let np = v.to_screen(n.x.value, n.y.value);
        let phi = s.angle.value.to_radians();
        let down = vec2(phi.sin() as f32, phi.cos() as f32);
        let along = vec2(phi.cos() as f32, -(phi.sin() as f32));
        let rel = p - np;
        let u = rel.dot(along);
        let w = rel.dot(down);
        let depth = match s.kind {
            SupportKind::Fixed => 2.6,
            SupportKind::Link => 7.2,
            SupportKind::Slider => 6.2,
            _ => 5.2,
        } * MM;
        if u.abs() <= 4.2 * MM + 4.0 && w >= -2.0 && w <= depth + 5.0 {
            return Some(s.node.clone());
        }
    }
    None
}

/// The member nearest `p` within reach, with the distance along it (units) to the point picked.
pub(super) fn pick_member(st: &Structure, v: View, p: Pos2) -> Option<(String, f64)> {
    let mut best: Option<(String, f64, f64)> = None;
    for m in &st.members {
        let (Some(a), Some(b)) = (st.node(&m.a), st.node(&m.b)) else { continue };
        let (pa, pb) = (v.to_screen(a.x.value, a.y.value), v.to_screen(b.x.value, b.y.value));
        let ab = pb - pa;
        let len2 = ab.length_sq();
        if len2 <= 0.0 {
            continue;
        }
        let t = ((p - pa).dot(ab) / len2).clamp(0.0, 1.0);
        let d = f64::from((pa + ab * t - p).length());
        if d <= f64::from(PICK) && best.as_ref().is_none_or(|b| d < b.2) {
            let len = st.length(m).unwrap_or(0.0);
            best = Some((m.id.clone(), f64::from(t) * len, d));
        }
    }
    best.map(|(id, at, _)| (id, at))
}

/// Checks if `p` is near an end of a member (but outside `PICK` of the node itself), returning
/// `(member_id, is_end_b)` for toggling a member end hinge with `Tool::Hinge`.
pub(super) fn pick_member_end(st: &Structure, v: View, p: Pos2) -> Option<(String, bool)> {
    if pick_node(st, v, p).is_some() {
        return None;
    }
    let (id, at) = pick_member(st, v, p)?;
    let m = st.member(&id)?;
    let len = st.length(m).filter(|l| *l > 0.0)?;
    let end_zone = (len * 0.25).min(24.0 / v.s.max(1.0));
    if at <= end_zone {
        Some((id, false))
    } else if at >= len - end_zone {
        Some((id, true))
    } else {
        None
    }
}

pub(super) fn pick_node(st: &Structure, v: View, p: Pos2) -> Option<String> {
    st.nodes
        .iter()
        .map(|n| (n, dist(v.to_screen(n.x.value, n.y.value), p)))
        .filter(|(_, d)| *d <= f64::from(PICK))
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(n, _)| n.id.clone())
}

/// A position along a member rounded to the grid (when snapping), within it.
pub(super) fn round_at(at: f64, len: f64, state: &State) -> f64 {
    let r = if state.snap && state.grid > 0.0 { (at / state.grid).round() * state.grid } else { (at * 1000.0).round() / 1000.0 };
    r.clamp(0.0, len)
}

/// A load placed on a member at a point (a force or a couple): the member and where.
pub(super) fn load_on_member(st: &Structure, k: usize) -> Option<(String, f64)> {
    match st.loads.get(k)? {
        Load::Force { member: Some(m), at, .. } | Load::Moment { member: Some(m), at, .. } => Some((m.clone(), at.value)),
        _ => None,
    }
}

/// Where along its member the pointer puts load `k`, and the member's length.
pub(super) fn along(st: &Structure, k: usize, v: View, p: Pos2) -> Option<(f64, f64)> {
    let (id, _) = load_on_member(st, k)?;
    let m = st.member(&id)?;
    let (a, b) = (st.node(&m.a)?, st.node(&m.b)?);
    let (pa, pb) = (v.to_screen(a.x.value, a.y.value), v.to_screen(b.x.value, b.y.value));
    let ab = pb - pa;
    let len2 = ab.length_sq();
    if len2 <= 0.0 {
        return None;
    }
    let len = st.length(m)?;
    let t = ((p - pa).dot(ab) / len2).clamp(0.0, 1.0);
    Some((f64::from(t) * len, len))
}

/// Screen pixels of a paper millimetre on the sheet's drawing.
pub(super) const MM: f32 = PX_PER_MM;

/// Where load `k` is drawn on the sheet: its point and its arrow's tail (a force), its point (a
/// couple), or the actual trapezoid/triangle corners of its band (a distributed load).
pub(super) fn load_shape(st: &Structure, v: View, k: usize) -> Option<Vec<Pos2>> {
    let at_point = |node: &Option<String>, member: &Option<String>, at: f64| -> Option<Pos2> {
        if let Some(id) = member {
            let m = st.member(id)?;
            let (a, b) = (st.node(&m.a)?, st.node(&m.b)?);
            let len = st.length(m)?;
            let t = if len > 0.0 { (at / len).clamp(0.0, 1.0) } else { 0.0 };
            return Some(v.to_screen(a.x.value + (b.x.value - a.x.value) * t, a.y.value + (b.y.value - a.y.value) * t));
        }
        let n = st.node(node.as_deref()?)?;
        Some(v.to_screen(n.x.value, n.y.value))
    };
    match st.loads.get(k)? {
        Load::Force { node, member, at, value, angle } => {
            let p = at_point(node, member, at.value)?;
            let a = angle.value.to_radians();
            let s = if value.value < 0.0 { -1.0 } else { 1.0 };
            let d = vec2((a.cos() * s) as f32, (-a.sin() * s) as f32);
            Some(vec![p, p - d * 11.0 * MM])
        }
        Load::Moment { node, member, at, .. } => Some(vec![at_point(node, member, at.value)?]),
        Load::Distributed { member, then, q1, q2, from, to, angle, axes, .. } => {
            // Along its member, or the aligned members it goes on over.
            let line = st.spread_line(member, then)?;
            let (len, (c, s)) = (line.len, line.dir);
            let (x0, x1) = (from.value.clamp(0.0, len), to.as_ref().map_or(len, |t| t.value).clamp(0.0, len));
            let th = angle.value.to_radians();
            let g = match axes {
                strix_structure::LoadAxes::Global => (th.cos(), th.sin()),
                strix_structure::LoadAxes::Local => (c * th.cos() - s * th.sin(), s * th.cos() + c * th.sin()),
            };
            let qmax = st
                .loads
                .iter()
                .filter_map(|l| match l {
                    Load::Distributed { q1, q2, .. } => Some(q1.value.abs().max(q2.as_ref().map_or(0.0, |q| q.value.abs()))),
                    _ => None,
                })
                .fold(0.0_f64, f64::max);
            let q_a = q1.value;
            let q_b = q2.as_ref().map_or(q_a, |q| q.value);
            let dom_sign = if q_a != 0.0 {
                q_a.signum()
            } else if q_b != 0.0 {
                q_b.signum()
            } else {
                1.0
            };
            let tail_dir = vec2(-g.0 as f32, g.1 as f32);
            let h_for = |q: f64| -> f32 {
                if qmax <= 0.0 {
                    return 6.0 * MM * dom_sign as f32;
                }
                let raw = (8.0 * MM) * ((q / qmax) as f32);
                if q == 0.0 {
                    0.0
                } else if raw.abs() < 2.2 * MM {
                    2.2 * MM * raw.signum()
                } else {
                    raw
                }
            };
            let ((ax, ay), (bx, by)) = (line.point(x0), line.point(x1));
            let (p0, p1) = (v.to_screen(ax, ay), v.to_screen(bx, by));
            Some(vec![p0, p1, p1 + tail_dir * h_for(q_b), p0 + tail_dir * h_for(q_a)])
        }
    }
}

pub(super) fn seg_dist(p: Pos2, a: Pos2, b: Pos2) -> f32 {
    let ab = b - a;
    let len2 = ab.length_sq();
    let t = if len2 > 0.0 { ((p - a).dot(ab) / len2).clamp(0.0, 1.0) } else { 0.0 };
    (a + ab * t - p).length()
}

/// Checks whether `p` lies inside (with pick slack) the distributed load polygon `pts`.
fn in_load_band(p: Pos2, pts: &[Pos2; 4]) -> bool {
    let [p0, p1, p2, p3] = *pts;
    if seg_dist(p, p0, p1) <= PICK * 0.5 {
        return false;
    }
    let in_tri = |a: Pos2, b: Pos2, c: Pos2| -> bool {
        let area = (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x);
        if area.abs() < 1.0 {
            return seg_dist(p, a, b).min(seg_dist(p, b, c)).min(seg_dist(p, c, a)) <= PICK * 0.8;
        }
        let s = area.signum();
        [(a, b), (b, c), (c, a)].into_iter().all(|(u, w)| {
            let cross = (w.x - u.x) * (p.y - u.y) - (w.y - u.y) * (p.x - u.x);
            cross * s >= -PICK * 0.6 * (w - u).length()
        })
    };
    in_tri(p0, p1, p2) || in_tri(p0, p2, p3)
}

/// The load the pointer is on, the last drawn first.
pub(super) fn pick_load(st: &Structure, v: View, p: Pos2) -> Option<usize> {
    (0..st.loads.len()).rev().find(|&k| match load_shape(st, v, k).as_deref() {
        Some([a, b]) => seg_dist(p, *a, *b) <= PICK && (p - *a).length() > PICK * 0.6,
        Some([c]) => ((p - *c).length() - 4.0 * MM).abs() <= PICK * 0.8,
        Some([p0, p1, p2, p3]) => in_load_band(p, &[*p0, *p1, *p2, *p3]),
        _ => false,
    })
}

/// All selectable items within reach of `p`, in priority order (for cycling overlapping items).
pub(super) fn hits(st: &Structure, v: View, p: Pos2) -> Vec<Sel> {
    let mut out: Vec<Sel> = Vec::new();
    let mut push = |s: Sel| {
        if !out.contains(&s) {
            out.push(s);
        }
    };
    for n in &st.nodes {
        if dist(v.to_screen(n.x.value, n.y.value), p) <= f64::from(PICK) {
            push(Sel::Node(n.id.clone()));
        }
    }
    for k in (0..st.loads.len()).rev() {
        let matched = match load_shape(st, v, k).as_deref() {
            Some([a, b]) => seg_dist(p, *a, *b) <= PICK,
            Some([c]) => ((p - *c).length() - 4.0 * MM).abs() <= PICK * 0.8,
            Some([p0, p1, p2, p3]) => in_load_band(p, &[*p0, *p1, *p2, *p3]),
            _ => false,
        };
        if matched {
            push(Sel::Load(k));
        }
    }
    if let Some(id) = pick_support_node(st, v, p) {
        push(Sel::Node(id));
    }
    if let Some((id, _)) = pick_member(st, v, p) {
        push(Sel::Member(id));
    }
    out
}

/// What the pointer is on: a node, else a load, else a support symbol's node, else a member.
pub(super) fn pick(st: &Structure, v: View, p: Pos2) -> Option<Sel> {
    pick_node(st, v, p)
        .map(Sel::Node)
        .or_else(|| pick_load(st, v, p).map(Sel::Load))
        .or_else(|| pick_support_node(st, v, p).map(Sel::Node))
        .or_else(|| pick_member(st, v, p).map(|(id, _)| Sel::Member(id)))
}

/// What `Tool::Erase` hits at `p`: a load, a node, a support symbol, or a member.
pub(super) fn pick_erase(st: &Structure, v: View, p: Pos2) -> Option<EraseTarget> {
    pick_load(st, v, p)
        .map(EraseTarget::Load)
        .or_else(|| pick_node(st, v, p).map(EraseTarget::Node))
        .or_else(|| pick_support_node(st, v, p).map(EraseTarget::Support))
        .or_else(|| pick_member(st, v, p).map(|(id, _)| EraseTarget::Member(id)))
}

/// What a selection window takes: the nodes in it, the members with both ends in it, the loads
/// whose point (or band) is in it.
pub(super) fn inside(st: &Structure, v: View, r: Rect) -> Vec<Sel> {
    let has = |x: f64, y: f64| r.contains(v.to_screen(x, y));
    let mut out: Vec<Sel> = st.nodes.iter().filter(|n| has(n.x.value, n.y.value)).map(|n| Sel::Node(n.id.clone())).collect();
    for m in &st.members {
        if let (Some(a), Some(b)) = (st.node(&m.a), st.node(&m.b))
            && has(a.x.value, a.y.value)
            && has(b.x.value, b.y.value)
        {
            out.push(Sel::Member(m.id.clone()));
        }
    }
    for k in 0..st.loads.len() {
        if load_shape(st, v, k).is_some_and(|pts| pts.first().is_some_and(|p| r.contains(*p)) && pts.iter().all(|p| r.expand(PICK).contains(*p))) {
            out.push(Sel::Load(k));
        }
    }
    out
}
