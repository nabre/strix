//! Feeding points and typed values to the current tool: each tool's steps until it makes or
//! changes objects, as one undo step.

use super::{
    ArcMode, CadEditor, CircleMode, Drawing, Entity, Kind, Num, Orient, Pt, Tool, blocks, constraints, kernel, picked_dim, pt, series, with,
};

/// The selection transformed by `t` (a copy of it when `copy`): one undo step.
fn transformed(ed: &mut CadEditor, t: &strix_cad::Affine, copy: bool) -> Option<Drawing> {
    let mut d = ed.drawing.clone();
    let targets = if copy { d.copy(&ed.selection, Pt::default()) } else { ed.selection.clone() };
    d.transform(&targets, t);
    if copy {
        ed.selection = targets;
    }
    ed.points.clear();
    Some(d)
}

/// A number typed where a command takes a value rather than a point: Scale's factor, Rotate's
/// angle after the base, Offset's distance. The drawing when it completes the command.
pub(super) fn typed_value(ed: &mut CadEditor, typed: &str) -> Option<Option<Drawing>> {
    // A plain number (a factor, an angle, a count), or a length in the input unit (`2.5m`).
    let number = typed.replace(',', ".").parse::<f64>().ok();
    let length = strix_cad::parse_length(typed, strix_cad::Units::of(&ed.drawing));
    let lengths = matches!((ed.tool, ed.points.as_slice()), (Tool::Offset | Tool::Fillet | Tool::Chamfer, []));
    let v = if lengths { length? } else { number? };
    match (ed.tool, ed.points.as_slice()) {
        (Tool::Scale, [base]) if !ed.selection.is_empty() => {
            if v == 0.0 || !v.is_finite() {
                ed.message = "A scale factor is not 0".into();
                return Some(None);
            }
            let t = strix_cad::Affine::scaling(*base, v);
            Some(transformed(ed, &t, false))
        }
        (Tool::Rotate, [base]) if !ed.selection.is_empty() => {
            let t = strix_cad::Affine::rotation(*base, v);
            Some(transformed(ed, &t, false))
        }
        (Tool::Offset, []) => {
            if v > 0.0 && v.is_finite() {
                ed.offset_dist = v;
            } else {
                ed.message = "An offset distance is more than 0".into();
            }
            Some(None)
        }
        (Tool::ArrayPolar, []) if !ed.picking => {
            if v.fract() == 0.0 && (2.0..=strix_cad::MAX_ARRAY as f64).contains(&v) {
                ed.array_count = v as usize;
                ed.message = format!("{} {}", tl!("Items:"), ed.array_count);
            } else {
                ed.message = format!("{} 2–{}", tl!("A polar array has"), strix_cad::MAX_ARRAY);
            }
            Some(None)
        }
        (Tool::Fillet | Tool::Chamfer, []) => {
            if v >= 0.0 && v.is_finite() {
                *(if ed.tool == Tool::Fillet { &mut ed.fillet_radius } else { &mut ed.chamfer_dist }) = v;
            } else {
                ed.message = "A fillet radius or chamfer distance is 0 or more".into();
            }
            Some(None)
        }
        _ => None,
    }
}

/// Explode and Join act on the selection as soon as there is one (noun-verb, or after Enter
/// confirms the objects); then the editor is idle again.
pub(super) fn immediate(ed: &mut CadEditor) -> Option<Drawing> {
    if !ed.tool.immediate() || ed.picking || ed.selection.is_empty() {
        return None;
    }
    let tool = ed.tool;
    let selection = ed.selection.clone();
    ed.set_tool(Tool::Select);
    let mut d = ed.drawing.clone();
    if tool == Tool::Explode {
        let made = d.explode(&selection);
        if made.is_empty() {
            ed.message = "Nothing to explode: select polylines, rectangles or arrays".into();
            return None;
        }
        ed.selection = made;
    } else {
        match d.join(&selection) {
            Ok(i) => ed.selection = vec![i],
            Err(e) => {
                ed.message = e;
                return None;
            }
        }
    }
    Some(d)
}

/// `4x3` (or `4×3`, `4*3`) typed for a rectangular array: its columns and rows.
pub(super) fn typed_counts(ed: &mut CadEditor, typed: &str) -> bool {
    if ed.tool != Tool::ArrayRect || !ed.points.is_empty() || ed.picking {
        return false;
    }
    let Some((c, r)) = typed.split_once(['x', 'X', '×', '*']) else { return false };
    let (Ok(c), Ok(r)) = (c.trim().parse::<usize>(), r.trim().parse::<usize>()) else { return false };
    if c == 0 || r == 0 || c.saturating_mul(r) > strix_cad::MAX_ARRAY {
        ed.message = format!("{} 1–{}", tl!("An array has"), strix_cad::MAX_ARRAY);
    } else {
        (ed.array_cols, ed.array_rows) = (c, r);
        ed.message = format!("{} {c} × {r}", tl!("Columns × rows:"));
    }
    true
}

/// The drawing with `edit` done to a copy of it, or None with the reason it cannot be.
pub(super) fn edited(ed: &mut CadEditor, edit: impl FnOnce(&mut Drawing) -> Result<(), String>) -> Option<Drawing> {
    let mut d = ed.drawing.clone();
    match edit(&mut d) {
        Ok(()) => {
            // The indices change: what was selected may be gone.
            ed.selection.clear();
            Some(d)
        }
        Err(e) => {
            ed.message = e;
            None
        }
    }
}

/// The line, circle, arc or polyline picked at `p` (within the pickbox), if any.
pub(super) fn picked_path(ed: &CadEditor, p: Pt) -> Option<usize> {
    let tol = 8.0 / ed.zoom.max(1e-9);
    ed.drawing.nearest_path(p).filter(|&(_, d)| d <= tol).map(|(i, _)| i)
}

/// The next input is a size (a circle's radius or diameter, an arc's radius): a number typed is
/// that distance.
pub(super) fn takes_size(ed: &CadEditor) -> bool {
    matches!(
        (ed.tool, ed.points.len()),
        (Tool::Circle(CircleMode::Radius | CircleMode::Diameter), 1)
            | (Tool::Circle(CircleMode::TanTanRadius), 2)
            | (Tool::Arc(ArcMode::StartEndRadius), 2)
    )
}

/// The curve picked by a click at `p` for a tangent (the nearest one shown).
fn picked_curve(d: &Drawing, p: Pt) -> Result<kernel::Curve, &'static str> {
    kernel::curve_near(d, p).map(|(c, _)| c).ok_or("There is nothing to be tangent to")
}

/// The circle `mode` makes from the points given so far: None while it needs more of them. The
/// tangent modes read the objects nearest their picks; Tan, Tan, Radius takes the radius from
/// its third point (its distance from the second pick).
pub(super) fn circle_of(d: &Drawing, mode: CircleMode, pts: &[Pt]) -> Result<Option<(Pt, f64)>, &'static str> {
    let made = match (mode, pts) {
        (CircleMode::Radius, [c, q, ..]) => Some((*c, q.minus(*c).len())),
        (CircleMode::Diameter, [c, q, ..]) => Some((*c, q.minus(*c).len() / 2.0)),
        (CircleMode::TwoPoints, [a, b, ..]) => Some(kernel::circle_2p(*a, *b).ok_or("The two points are the same")?),
        (CircleMode::ThreePoints, [a, b, c, ..]) => Some(kernel::circle_3p(*a, *b, *c).ok_or("The three points are in line")?),
        (CircleMode::TanTanRadius, [p1, p2, q, ..]) => {
            let (c1, c2) = (picked_curve(d, *p1)?, picked_curve(d, *p2)?);
            Some(kernel::circle_ttr(&c1, *p1, &c2, *p2, q.minus(*p2).len()).ok_or("No circle of that radius touches both")?)
        }
        (CircleMode::TanTanTan, [p1, p2, p3, ..]) => {
            let (c1, c2, c3) = (picked_curve(d, *p1)?, picked_curve(d, *p2)?, picked_curve(d, *p3)?);
            Some(kernel::circle_ttt([(&c1, *p1), (&c2, *p2), (&c3, *p3)]).ok_or("No circle touches the three objects")?)
        }
        _ => None,
    };
    match made {
        Some((_, r)) if !(r > kernel::RESOLUTION && r.is_finite()) => Err("The circle has no size"),
        other => Ok(other),
    }
}

/// The arc `pts` make in `mode` (counter-clockwise from `start` to `end`, degrees): None while
/// a point is missing; an error when the points make none.
pub(super) fn arc_of(mode: ArcMode, pts: &[Pt]) -> Result<Option<(Pt, f64, f64, f64)>, &'static str> {
    let angle = |c: Pt, q: Pt| (q.y - c.y).atan2(q.x - c.x).to_degrees();
    let made = match (mode, pts) {
        (ArcMode::CentreStartEnd, [c, s, e, ..]) => Some((*c, s.minus(*c).len(), angle(*c, *s), angle(*c, *e))),
        (ArcMode::StartCentreEnd, [s, c, e, ..]) => Some((*c, s.minus(*c).len(), angle(*c, *s), angle(*c, *e))),
        (ArcMode::ThreePoints, [a, b, e, ..]) => {
            let (c, r) = kernel::circle_3p(*a, *b, *e).ok_or("The three points are in line")?;
            // Counter-clockwise from the start, the arc meets the middle point first when the
            // three turn left; else it runs from the end round to the start.
            let left = (b.x - a.x) * (e.y - a.y) - (b.y - a.y) * (e.x - a.x) > 0.0;
            if left { Some((c, r, angle(c, *a), angle(c, *e))) } else { Some((c, r, angle(c, *e), angle(c, *a))) }
        }
        (ArcMode::StartEndRadius, [s, e, q, ..]) => {
            let chord = e.minus(*s);
            let d = chord.len();
            if d <= kernel::RESOLUTION {
                return Err("The start and end are the same point");
            }
            // The radius at least half the chord (a half circle); the centre at the chord's
            // left, so the arc turns counter-clockwise the short way round.
            let r = q.minus(*e).len().max(d / 2.0);
            let h = (r * r - d * d / 4.0).max(0.0).sqrt();
            let m = Pt::new((s.x + e.x) / 2.0, (s.y + e.y) / 2.0);
            let c = Pt::new(m.x - chord.y / d * h, m.y + chord.x / d * h);
            Some((c, r, angle(c, *s), angle(c, *e)))
        }
        _ => None,
    };
    match made {
        Some((_, r, ..)) if !(r > kernel::RESOLUTION && r.is_finite()) => Err("The arc has no size"),
        other => Ok(other),
    }
}

/// The line touching the circles or arcs picked at `p1` and `p2`: its two touching points.
pub(super) fn tangent_line(d: &Drawing, p1: Pt, p2: Pt) -> Result<(Pt, Pt), &'static str> {
    let (c1, c2) = (picked_curve(d, p1)?, picked_curve(d, p2)?);
    kernel::line_tan_tan(&c1, p1, &c2, p2).ok_or("Pick two circles or arcs apart from each other")
}

/// The linear dimension from `a` to `b` with its line through `at` (past the farther point
/// along the normal): the distance in the drawing (scaled) or on paper (annotative), as the
/// style places it.
pub(super) fn placed_dim(ed: &CadEditor, orient: Orient, a: Pt, b: Pt, at: Pt) -> Kind {
    let dir = match orient {
        Orient::Aligned => b.minus(a).unit(),
        Orient::Horizontal => Pt::new(if b.x >= a.x { 1.0 } else { -1.0 }, 0.0),
        Orient::Vertical => Pt::new(0.0, if b.y >= a.y { 1.0 } else { -1.0 }),
    };
    let normal = dir.left();
    let level = |q: Pt| q.x * normal.x + q.y * normal.y;
    let (na, nb, nl) = (level(a), level(b), level(at));
    // Past the farther point along the normal, in drawing units.
    let offset_units = if nl >= na.max(nb) { nl - na.max(nb) } else { nl - na.min(nb) };
    let k = if ed.rendered.scale > 0.0 { ed.rendered.scale } else { 1.0 };
    let (offset, offset_units) = if ed.drawing.current_dim().scaled { (0.0, offset_units) } else { (offset_units * k, 0.0) };
    Kind::Dim { a: pt(a), b: pt(b), offset, offset_units, orient, text: None, below: None, mark: None, mark_end: None }
}

/// The angle at `c` between the rays to `a` and `b`, on the side its arc is placed in (through
/// `at`): the radius in the drawing (scaled) or on paper (annotative), as the style places it.
pub(super) fn placed_angle(ed: &CadEditor, c: Pt, mut a: Pt, mut b: Pt, at: Pt) -> Result<Kind, &'static str> {
    // The angle measured is the side the arc is placed in.
    let (ua, ub, ut) = (a.minus(c), b.minus(c), at.minus(c));
    if kernel::angle_ccw(ua, ut) > kernel::angle_ccw(ua, ub) {
        std::mem::swap(&mut a, &mut b);
    }
    let r = ut.len();
    if r <= kernel::RESOLUTION || ua.len() <= kernel::RESOLUTION || ub.len() <= kernel::RESOLUTION {
        return Err("An angle needs two sides and an arc away from the vertex");
    }
    let k = if ed.rendered.scale > 0.0 { ed.rendered.scale } else { 1.0 };
    let (r, r_paper) = if ed.drawing.current_dim().scaled { (r, 0.0) } else { (0.0, (r * k).min(500.0)) };
    Ok(Kind::Angle { c: pt(c), a: pt(a), b: pt(b), r, r_paper, text: None, mark: None, mark_end: None })
}

/// A hatch or a strip just made went behind everything else ([`with`]), so every other object
/// is one place further on: the selections, kept by index, follow them.
fn sent_to_back(ed: &mut CadEditor, made: Option<Drawing>) -> Option<Drawing> {
    if made.is_some() {
        for i in ed.selection.iter_mut().chain(ed.previous.iter_mut()) {
            *i = i.saturating_add(1);
        }
    }
    made
}

/// Takes point `p` for the current tool; returns the new drawing when an operation completes.
pub(super) fn feed(ed: &mut CadEditor, p: Pt, _text: Option<&str>) -> Option<Drawing> {
    if let Some(made) = blocks::feed(ed, p) {
        return made;
    }
    if let Tool::Constrain(make) = ed.tool {
        constraints::feed(ed, make, p);
        return None;
    }
    ed.message.clear();
    if ed.tool == Tool::Text {
        // One point only, the text's position: another click moves it, and what is typed next
        // is still the text.
        ed.points.clear();
    }
    ed.points.push(p);
    let n = ed.points.len();
    let pts = ed.points.clone();
    let done = |ed: &mut CadEditor| ed.points.clear();
    match ed.tool {
        Tool::Select => {
            done(ed);
            None
        }
        Tool::Line if n >= 2 => {
            let (a, b) = (pts[n - 2], pts[n - 1]);
            // The line chains on from its end.
            ed.points = vec![b];
            with(ed, Entity::new(Kind::Line { a: pt(a), b: pt(b) }))
        }
        Tool::Rect if n >= 2 => {
            let (a, b) = (pts[0], pts[1]);
            done(ed);
            with(
                ed,
                Entity::new(Kind::Polyline {
                    pts: vec![pt(a), pt(Pt::new(b.x, a.y)), pt(b), pt(Pt::new(a.x, b.y))],
                    bulges: Vec::new(),
                    closed: true,
                }),
            )
        }
        Tool::LineTan if n >= 2 => {
            let made = tangent_line(&ed.drawing, pts[0], pts[1]);
            done(ed);
            match made {
                Ok((a, b)) => with(ed, Entity::new(Kind::Line { a: pt(a), b: pt(b) })),
                Err(e) => {
                    ed.message = e.into();
                    None
                }
            }
        }
        Tool::Circle(mode) => match circle_of(&ed.drawing, mode, &pts) {
            Ok(None) => None,
            Ok(Some((c, r))) => {
                done(ed);
                with(ed, Entity::new(Kind::Circle { c: pt(c), r: Num::new(r) }))
            }
            Err(e) => {
                done(ed);
                ed.message = e.into();
                None
            }
        },
        Tool::Arc(mode) => match arc_of(mode, &pts) {
            Ok(None) => None,
            Ok(Some((c, r, start, end))) => {
                done(ed);
                with(ed, Entity::new(Kind::Arc { c: pt(c), r: Num::new(r), start: Num::new(start), end: Num::new(end) }))
            }
            Err(e) => {
                done(ed);
                ed.message = e.into();
                None
            }
        },
        Tool::Point => {
            done(ed);
            with(ed, Entity::new(Kind::Point { p: pt(p) }))
        }
        Tool::Dim(orient) if n >= 3 => {
            let kind = placed_dim(ed, orient, pts[0], pts[1], pts[2]);
            done(ed);
            with(ed, Entity::new(kind))
        }
        Tool::Hatch => {
            done(ed);
            let Some(boundary) = ed.drawing.hatch_boundary_at(pts[0]) else {
                ed.message = "No closed object around that point: draw a closed polyline, a rectangle or a circle".into();
                return None;
            };
            let made = with(
                ed,
                Entity::new(Kind::Hatch {
                    boundary,
                    pattern: strix_cad::Pattern::Lines,
                    angle: 45.0,
                    spacing: (ed.drawing.current_dim().text * 0.8).max(0.5),
                }),
            );
            sent_to_back(ed, made)
        }
        Tool::Strip | Tool::Slope if n == 1 => {
            // The path first: something it can follow must be there.
            if ed.drawing.nearest_path(pts[0]).is_none() {
                done(ed);
                ed.message = "There is no line, polyline, circle or arc to follow".into();
            }
            None
        }
        Tool::Strip | Tool::Slope if n >= 2 => {
            let picked = ed.drawing.nearest_path(pts[0]).map(|(i, _)| i);
            let slope = ed.tool == Tool::Slope;
            done(ed);
            let i = picked?;
            let along = ed.drawing.entities.get(i)?.id.clone();
            let side = ed.drawing.side_of(i, pts[1]);
            // Sized like the drawing's annotations; slope ticks longer and further apart.
            let style = ed.drawing.current_dim().clone();
            let (width, pattern, spacing) = if slope {
                ((style.text * 1.6).max(1.5), strix_cad::Pattern::Slope, (style.text * 0.8).max(0.8))
            } else {
                ((style.text * 1.2).max(1.0), strix_cad::Pattern::Lines, (style.text * 0.5).max(0.5))
            };
            let made = with(ed, Entity::new(Kind::Strip { along, width, side, pattern, angle: 45.0, spacing, ratio: 0.5 }));
            sent_to_back(ed, made)
        }
        Tool::DimAngle if n >= 4 => {
            let placed = placed_angle(ed, pts[0], pts[1], pts[2], pts[3]);
            done(ed);
            match placed {
                Ok(kind) => with(ed, Entity::new(kind)),
                Err(e) => {
                    ed.message = e.into();
                    None
                }
            }
        }
        Tool::DimContinue | Tool::DimBaseline => {
            done(ed);
            if ed.drawing.last_linear_dim().is_none() {
                ed.message = "Draw a linear dimension first, or select the one to go on from".into();
                return None;
            }
            let Some(base) = ed.chain_base.filter(|&i| matches!(ed.drawing.entities.get(i).map(|e| &e.kind), Some(Kind::Dim { .. }))) else {
                // The first click picks the dimension, and the end nearest it.
                ed.chain_base = None;
                let Some(i) = picked_dim(ed, p) else {
                    ed.message = "Pick a linear dimension".into();
                    return None;
                };
                ed.chain_base = Some(i);
                ed.chain_first = ed.drawing.dim_end_near(i, p).unwrap_or(ed.tool == Tool::DimBaseline);
                return None;
            };
            let made = ed.drawing.dim_chain(base, ed.chain_first, p, ed.tool == Tool::DimBaseline);
            let Some(e) = made else {
                ed.message = "Pick a point away from where the dimension starts".into();
                return None;
            };
            // The next one goes on from this one.
            let next = ed.drawing.entities.len();
            let d = with(ed, e)?;
            // Continued on from the new one's far end; a baseline from the same start.
            ed.chain_base = Some(next);
            ed.chain_first = ed.tool == Tool::DimBaseline;
            Some(d)
        }
        Tool::Level => {
            done(ed);
            // Like the last level mark: the same datum, side, way up and fill.
            let like = ed.drawing.entities.iter().rev().find_map(|e| match &e.kind {
                Kind::Level { datum, flip, left, fill, .. } => Some((datum.clone(), *flip, *left, *fill)),
                _ => None,
            });
            let (datum, flip, left, fill) = like.unwrap_or_default();
            with(ed, Entity::new(Kind::Level { p: pt(p), datum, text: None, flip, left, fill }))
        }
        _ => feed_modify(ed, p, &pts),
    }
}

/// [`feed`] for the modify tools (Offset, Trim, Fillet, Match Properties, Stretch, the
/// transforms and arrays, Move and Copy): `p` is the point just taken, `pts` all of them so far.
fn feed_modify(ed: &mut CadEditor, p: Pt, pts: &[Pt]) -> Option<Drawing> {
    let n = pts.len();
    let done = |ed: &mut CadEditor| ed.points.clear();
    match ed.tool {
        Tool::Offset if n >= 2 => {
            // The object picked first, offset towards the second click; the command goes on.
            let made = ed.drawing.nearest_path(pts[0]).and_then(|(i, _)| ed.drawing.offset_entity(i, ed.offset_dist, pts[1]));
            done(ed);
            match made {
                Some(e) => with(ed, e),
                None => {
                    ed.message = "Pick a line, circle, arc or polyline, and a side it can be offset to".into();
                    None
                }
            }
        }
        Tool::Trim | Tool::Extend => {
            // Each pick edits one object; the command goes on.
            done(ed);
            let Some(i) = picked_path(ed, p) else {
                ed.message = "Pick a line, circle, arc or polyline".into();
                return None;
            };
            let trim = ed.tool == Tool::Trim;
            edited(ed, |d| if trim { d.trim(i, p) } else { d.extend(i, p) })
        }
        Tool::Fillet | Tool::Chamfer if n == 1 => {
            if picked_path(ed, p).is_none() {
                done(ed);
                ed.message = "Pick a line".into();
            }
            None
        }
        Tool::Fillet | Tool::Chamfer if n >= 2 => {
            done(ed);
            let (Some(i), Some(j)) = (picked_path(ed, pts[0]), picked_path(ed, pts[1])) else {
                ed.message = "Pick a line".into();
                return None;
            };
            let (r, dist, fillet) = (ed.fillet_radius, ed.chamfer_dist, ed.tool == Tool::Fillet);
            edited(ed, |d| if fillet { d.fillet(i, pts[0], j, pts[1], r) } else { d.chamfer(i, pts[0], j, pts[1], dist, dist) })
        }
        Tool::MatchProp => {
            let tol = 8.0 / ed.zoom.max(1e-9);
            let Some(i) = ed.drawing.hit(p, tol).filter(|&i| ed.drawing.selectable(i)) else {
                ed.points.pop();
                ed.message = "Pick an object".into();
                return None;
            };
            if n == 1 {
                return None;
            }
            // The source stays: the next pick takes its look too.
            ed.points = vec![pts[0]];
            let Some(src) = ed.drawing.hit(pts[0], tol) else {
                done(ed);
                return None;
            };
            let mut d = ed.drawing.clone();
            d.match_properties(src, &[i]);
            Some(d)
        }
        Tool::Stretch if n >= 4 => {
            done(ed);
            let mut d = ed.drawing.clone();
            if d.stretch(pts[0], pts[1], pts[3].minus(pts[2])) == 0 {
                ed.message = "Nothing to stretch: the window takes no points".into();
                return None;
            }
            Some(d)
        }
        Tool::Scale | Tool::Rotate | Tool::Mirror | Tool::ArrayRect | Tool::ArrayPolar if ed.selection.is_empty() => {
            done(ed);
            ed.picking = true;
            None
        }
        Tool::ArrayRect if n == 1 && ed.array_spacing != strix_cad::Spacing::Fit && ed.array_pitch <= 0.0 => {
            done(ed);
            ed.message = "Type the spacing (a length), then the base point".into();
            None
        }
        Tool::ArrayRect if n >= 2 => {
            done(ed);
            series::make(ed, pts[0], pts[1])
        }
        Tool::ArrayPolar => {
            done(ed);
            let (count, sel) = (ed.array_count, ed.selection.clone());
            edited(ed, |dr| dr.array_polar(&sel, p, count, 360.0).map(|_| ()))
        }
        Tool::Scale if n >= 2 => {
            let k = pts[1].minus(pts[0]).len();
            if !(k.is_finite() && k > kernel::RESOLUTION) {
                // A second click on the base point would shrink the objects to that point.
                ed.points.pop();
                ed.message = "Scale: a point away from the base point, or a factor above 0".into();
                return None;
            }
            transformed(ed, &strix_cad::Affine::scaling(pts[0], k), false)
        }
        Tool::Rotate if n >= 2 => {
            let deg = kernel::deg(kernel::direction(pts[1].minus(pts[0])));
            transformed(ed, &strix_cad::Affine::rotation(pts[0], deg), false)
        }
        Tool::Mirror if n >= 2 => match strix_cad::Affine::mirror(pts[0], pts[1]) {
            Some(t) => transformed(ed, &t, true),
            None => {
                done(ed);
                ed.message = "The axis needs two different points".into();
                None
            }
        },
        Tool::Move | Tool::Copy if ed.selection.is_empty() => {
            // No objects yet: the command asks for them first.
            done(ed);
            ed.picking = true;
            None
        }
        Tool::Move | Tool::Copy if n >= 2 => {
            let d = pts[1].minus(pts[0]);
            let mut drawing = ed.drawing.clone();
            if ed.tool == Tool::Move {
                drawing.translate(&ed.selection, d);
            } else {
                let copies = drawing.copy(&ed.selection, d);
                ed.selection = copies;
            }
            done(ed);
            Some(drawing)
        }
        _ => None,
    }
}

/// Ends the current command: a polyline in progress is kept.
pub(super) fn finish(ed: &mut CadEditor) -> Option<Drawing> {
    if ed.tool == Tool::Polyline && ed.points.len() >= 2 {
        let pts = ed.points.iter().map(|&p| pt(p)).collect();
        return with(ed, Entity::new(Kind::Polyline { pts, bulges: Vec::new(), closed: false }));
    }
    None
}

pub(super) fn close_polyline(ed: &mut CadEditor) -> Option<Drawing> {
    if ed.points.len() < 3 {
        ed.message = "A closed polyline needs three points".into();
        return None;
    }
    let pts = ed.points.iter().map(|&p| pt(p)).collect();
    ed.points.clear();
    with(ed, Entity::new(Kind::Polyline { pts, bulges: Vec::new(), closed: true }))
}

pub(super) fn add_text(ed: &mut CadEditor, text: &str) -> Option<Drawing> {
    let p = *ed.points.first()?;
    ed.points.clear();
    // New texts take the current text style's height (Standard: the dimension text height).
    let height = ed.drawing.new_text_height();
    with(ed, Entity::new(Kind::Text { p: pt(p), value: text.to_string(), height, angle: 0.0, align: strix_cad::Align::Left }))
}
