//! CAD drawings, plots and structures resolved where they sit in the document, and redrawn
//! after a recalculation.

use super::{CalcOverrides, Item, Outcome, each_para, fingerprint, options_now, run_sheet, session_items};
use crate::Session;
use std::sync::Arc;
use strix_calc::Worksheet;
use wordcraft_doc::props::Rgb;
use wordcraft_doc::{Block, InlineObject, Paragraph};

pub(super) fn degenerate_cad_reason(d: &strix_cad::Drawing) -> Option<String> {
    use strix_cad::{Kind, P};
    let is_param_pt = |p: &P| p.0.expr.is_some() || p.1.expr.is_some();
    for e in &d.entities {
        match &e.kind {
            Kind::Circle { r, .. } | Kind::Arc { r, .. } => {
                if !r.value.is_finite() || r.value <= 1e-9 {
                    let label = r.expr.as_deref().unwrap_or(&e.id);
                    return Some(format!("non-positive radius ({label} = {:.4})", r.value));
                }
            }
            Kind::Line { a, b } | Kind::Dim { a, b, .. } if is_param_pt(a) || is_param_pt(b) => {
                let len = (a.0.value - b.0.value).hypot(a.1.value - b.1.value);
                if !len.is_finite() || len <= 1e-9 {
                    return Some(format!("zero-length parametric segment ({})", e.id));
                }
            }
            Kind::Polyline { pts, .. } if pts.iter().any(|v| v.0.expr.is_some() || v.1.expr.is_some()) && pts.len() >= 2 => {
                let first = pts[0].pt();
                if pts.iter().all(|v| (v.0.value - first.x).hypot(v.1.value - first.y) <= 1e-9) {
                    return Some(format!("collapsed parametric polyline ({})", e.id));
                }
            }
            _ => {}
        }
    }
    None
}

/// All formula/expression texts referenced inside exercise `ex` (equations, calculated tables, CAD
/// expressions, and inline `strix:expr` controls), used by `exercise.check` to detect unused data.
pub(crate) fn exercise_formula_texts(s: &Session, ex: usize) -> Vec<String> {
    let zones = super::exercise::zones(s);
    let mut out = Vec::new();
    for item in session_items(s) {
        let top = match &item {
            Item::Equation { top, .. } | Item::Table { top, .. } | Item::Cad { top, .. } | Item::Plot { top, .. } => *top,
        };
        if zones.get(top).copied().flatten() != Some(ex) {
            continue;
        }
        match item {
            Item::Equation { text: Some(t), .. } => out.push(t),
            Item::Equation { full, .. } => out.push(full),
            Item::Table { cells, .. } => out.extend(cells.into_iter().flatten()),
            Item::Cad { source, .. } | Item::Plot { source, .. } => out.push(source.to_string()),
        }
    }
    for (top, f) in super::exercise::expr::collect_exprs(&s.doc.body) {
        if zones.get(top).copied().flatten() == Some(ex) {
            out.push(f);
        }
    }
    out
}

/// Every drawing's source, with the top-level block holding it.
pub(crate) fn cad_sources(s: &Session) -> Vec<(usize, Arc<str>)> {
    session_items(s)
        .into_iter()
        .filter_map(|i| match i {
            Item::Cad { top, source } => Some((top, source)),
            _ => None,
        })
        .collect()
}

pub(super) fn caret_in_calc_table(s: &Session) -> bool {
    s.sel.focus.path.cell().and_then(|(tp, _, _)| s.doc.table(s.sel.focus.story, &tp)).is_some_and(|t| t.props.calc)
}

/// The drawing whose source is `source` (the same `Arc`), resolved where it sits in the document,
/// and rendered, in its own unit.
///
/// The ribbon asks for it every frame while a drawing is selected, so the answer is kept until
/// something it reads changes (the calculations before the drawing, the exercises, the number
/// format): working it out evaluates the document up to the drawing and renders it.
pub(crate) fn resolved_cad(s: &Session, source: &Arc<str>) -> Option<ResolvedCad> {
    resolved_cad_as(s, source, false)
}

/// [`resolved_cad`] in millimetres, the unit the drawing editor draws in: a drawing in
/// centimetres or metres is converted ([`strix_cad::Drawing::to_mm`]: its real size, dimension
/// texts and expressions kept) without changing the document, which takes the converted drawing
/// with the editor's first change.
pub(crate) fn resolved_cad_in_mm(s: &Session, source: &Arc<str>) -> Option<ResolvedCad> {
    resolved_cad_as(s, source, true)
}

/// Where in `found` the source of the underlay printed with the drawing at `at` (source
/// `source`) is, when it comes after it. Read only when the drawing's text says an underlay
/// prints (the ribbon asks every frame).
fn printed_underlay_at(found: &[Item], at: usize, source: &str) -> Option<usize> {
    if !(source.contains("\"underlay\"") && source.contains("\"print\"")) {
        return None;
    }
    let d = strix_cad::Drawing::from_json(source).ok()?;
    let u = d.underlay.as_ref().filter(|u| u.print && u.show && d.id.as_ref() != Some(&u.source))?;
    let id_text = serde_json::to_string(&u.source).ok()?;
    found.iter().enumerate().skip(at.saturating_add(1)).find_map(|(i, item)| match item {
        Item::Cad { source: src, .. } if src.contains(id_text.as_str()) => {
            strix_cad::Drawing::from_json(src).ok().filter(|o| o.id.as_ref() == Some(&u.source)).map(|_| i)
        }
        _ => None,
    })
}

/// The drawing whose source is `source` as another drawing's underlay shows it: worked out where
/// it sits, its labels written out there (its parameters' values, number format and dimension
/// styles go with it).
pub(crate) fn underlay_source(s: &Session, source: &Arc<str>) -> Option<Arc<strix_cad::Drawing>> {
    let mut found = session_items(s);
    let at = found.iter().position(|i| matches!(i, Item::Cad { source: src, .. } if Arc::ptr_eq(src, source)))?;
    found.truncate(at + 1);
    let (zones, seeds, ex_calc) = (super::exercise::zones(s), super::exercise::seeds(s), super::exercise::exercise_calc(s));
    let (sheets, outcomes) = run_sheet(&found, &options_now(s), &zones, &seeds, &ex_calc, &CalcOverrides::default(), None, &[]);
    let id = match outcomes.into_iter().nth(at) {
        Some(Outcome::Cad(_, _, Some(r))) => r.0.id.clone()?,
        _ => return None,
    };
    sheets.cads.get(&id).cloned()
}

fn resolved_cad_as(s: &Session, source: &Arc<str>, in_mm: bool) -> Option<ResolvedCad> {
    use std::hash::{Hash, Hasher};
    let mut found = session_items(s);
    let at = found.iter().position(|i| matches!(i, Item::Cad { source: src, .. } if Arc::ptr_eq(src, source)))?;
    // What comes after the drawing does not change it, except the source of an underlay printed
    // with it (its size counts in the drawing's).
    let upto = printed_underlay_at(&found, at, source).unwrap_or(at);
    found.truncate(upto.max(at) + 1);
    let opts = options_now(s);
    let (zones, seeds, ex_calc) = (super::exercise::zones(s), super::exercise::seeds(s), super::exercise::exercise_calc(s));
    let mut h = std::collections::hash_map::DefaultHasher::new();
    fingerprint(&found).hash(&mut h);
    found
        .iter()
        .map(|i| match i {
            Item::Equation { top, .. } | Item::Table { top, .. } | Item::Cad { top, .. } | Item::Plot { top, .. } => *top,
        })
        .for_each(|t| t.hash(&mut h));
    (&zones, &seeds, &ex_calc, format!("{opts:?}")).hash(&mut h);
    let key = h.finish();
    let slot = usize::from(in_mm);
    if let Some(hit) = CAD_MEMO.with(|m| m.borrow().get(slot).and_then(Option::as_ref).filter(|(k, _)| *k == key).map(|(_, v)| v.clone())) {
        return hit;
    }
    let (mut sheets, outcomes) = run_sheet(&found, &opts, &zones, &seeds, &ex_calc, &CalcOverrides::default(), None, &[]);
    let resolved = match (found.get(at), outcomes.into_iter().nth(at)) {
        (Some(Item::Cad { top, source }), Some(Outcome::Cad(Some(r), _, Some(resolved)))) => {
            let (d, names, screen) = *resolved;
            if in_mm && d.unit != strix_cad::Unit::Mm {
                // Worked out again from the source converted, in the worksheet it was resolved in.
                let ws = match zones.get(*top).copied().flatten() {
                    Some(e) => sheets.exercises.entry(e).or_insert_with(|| Worksheet::new(opts)),
                    None => &mut sheets.main,
                };
                let under = d.under_source.clone();
                strix_cad::Drawing::from_json(source).ok().map(|mut d| {
                    d.to_mm();
                    d.resolve(ws);
                    d.under_source = under;
                    d.apply_fit(Some(ws));
                    let r = if d.has_unprinted() { d.render_layers(Some(ws), true) } else { d.render(Some(ws)) };
                    std::rc::Rc::new((d, r, names))
                })
            } else {
                Some(std::rc::Rc::new((d, screen.unwrap_or(r), names)))
            }
        }
        _ => None,
    };
    CAD_MEMO.with(|m| {
        if let Some(cell) = m.borrow_mut().get_mut(slot) {
            *cell = Some((key, resolved.clone()));
        }
    });
    resolved
}

/// The expressions of drawing `source` that fail where it sits (the parameter or expression and
/// why), as the recalculation reports them; `None` when the drawing isn't in the body.
pub(crate) fn cad_errors(s: &Session, source: &Arc<str>) -> Option<Vec<(String, String)>> {
    let mut found = session_items(s);
    let at = found.iter().position(|i| matches!(i, Item::Cad { source: src, .. } if Arc::ptr_eq(src, source)))?;
    found.truncate(at + 1);
    let (zones, seeds, ex_calc) = (super::exercise::zones(s), super::exercise::seeds(s), super::exercise::exercise_calc(s));
    let (_, outcomes) = run_sheet(&found, &options_now(s), &zones, &seeds, &ex_calc, &CalcOverrides::default(), None, &[]);
    match outcomes.into_iter().last() {
        Some(Outcome::Cad(_, errors, _)) => Some(errors),
        _ => None,
    }
}

/// Evaluates plot `source` where it sits in reading order (against its main or exercise worksheet).
pub(crate) fn resolved_plot(s: &Session, source: &Arc<str>) -> Option<strix_plot::PlotRendered> {
    let mut found = session_items(s);
    let at = found.iter().position(|i| matches!(i, Item::Plot { source: src, .. } if Arc::ptr_eq(src, source)))?;
    found.truncate(at + 1);
    let (zones, seeds, ex_calc) = (super::exercise::zones(s), super::exercise::seeds(s), super::exercise::exercise_calc(s));
    let (_, outcomes) = run_sheet(&found, &options_now(s), &zones, &seeds, &ex_calc, &CalcOverrides::default(), None, &[]);
    match outcomes.into_iter().last() {
        Some(Outcome::Plot(rendered, _)) => rendered,
        _ => None,
    }
}

/// Structure `source` worked out where it sits, against the worksheet it sees there (the main
/// one, or its exercise's sandbox): its analysis and the teacher's drawing.
pub(crate) fn resolved_structure(s: &Session, source: &Arc<str>) -> Option<strix_structure::StructureRendered> {
    let ws = worksheet_at(s, source)?;
    let st = strix_structure::Structure::from_json(source).ok()?;
    Some(st.render(Some(&ws)))
}

/// The worksheet structure `source` sees where it sits: the main one, or its exercise's sandbox.
pub(crate) fn worksheet_at(s: &Session, source: &Arc<str>) -> Option<Worksheet> {
    let mut found = session_items(s);
    let at = found.iter().position(|i| matches!(i, Item::Plot { source: src, structure: true, .. } if Arc::ptr_eq(src, source)))?;
    let top = match found.get(at) {
        Some(Item::Plot { top, .. }) => *top,
        _ => return None,
    };
    found.truncate(at);
    let (zones, seeds, ex_calc) = (super::exercise::zones(s), super::exercise::seeds(s), super::exercise::exercise_calc(s));
    let opts = options_now(s);
    let (mut sheets, _) = run_sheet(&found, &opts, &zones, &seeds, &ex_calc, &CalcOverrides::default(), None, &[]);
    Some(match zones.get(top).copied().flatten() {
        Some(e) => sheets.exercises.remove(&e).unwrap_or_else(|| Worksheet::new(opts)),
        None => sheets.main,
    })
}

/// A drawing resolved where it sits: the drawing, how it renders, the parameters it can show.
pub(crate) type ResolvedCad = std::rc::Rc<(strix_cad::Drawing, strix_cad::Rendered, Vec<String>)>;

thread_local! {
    /// The last drawing [`resolved_cad`] worked out, by what it read; then the last one
    /// [`resolved_cad_in_mm`] did.
    static CAD_MEMO: std::cell::RefCell<[Option<(u64, Option<ResolvedCad>)>; 2]> = const { std::cell::RefCell::new([None, None]) };
}

/// A redrawn drawing: its size, items, the rendering they came from and the Unit colour.
/// With a fitted scale, the source with the scale it was drawn at (so it shows and saves it).
pub(super) type Redrawn = (f32, f32, Vec<wordcraft_doc::graphic::GraphicItem>, strix_cad::Rendered, Rgb, Option<String>);
pub(super) type RedrawnPlot = (f32, f32, Vec<wordcraft_doc::graphic::GraphicItem>, strix_plot::PlotRendered);

/// Redraws the plots and structures (in reading order) whose items changed; returns how many.
pub(super) fn redraw_plots(s: &mut Session, plots: &[Option<RedrawnPlot>]) -> usize {
    use wordcraft_doc::graphic::GraphicKind;
    let wanted = |k| matches!(k, GraphicKind::Plot | GraphicKind::Structure);
    redraw_graphics(s, plots.len(), wanted, |index, w, h, graphic| match plots.get(index) {
        Some(Some((dw, dh, items, rendered))) => {
            let redrawn = refresh(w, h, graphic, (*dw, *dh), items, || rendered.to_svg());
            (redrawn, redrawn)
        }
        _ => (false, false),
    })
}

/// Redraws the CAD drawings (in reading order) whose items changed; returns how many.
pub(super) fn redraw(s: &mut Session, cads: &[Option<Redrawn>]) -> usize {
    let wanted = |k| k == wordcraft_doc::graphic::GraphicKind::Cad;
    redraw_graphics(s, cads.len(), wanted, |index, w, h, graphic| {
        let Some(Some((dw, dh, items, rendered, unit, source))) = cads.get(index) else { return (false, false) };
        let mut touched = false;
        // A fitted drawing keeps the scale it is drawn at in its source.
        if let Some(source) = source
            && graphic.cad.as_deref() != Some(source.as_str())
        {
            Arc::make_mut(graphic).cad = Some(source.as_str().into());
            touched = true;
        }
        let redrawn = refresh(w, h, graphic, (*dw, *dh), items, || rendered.to_svg([unit.0, unit.1, unit.2]));
        (touched || redrawn, redrawn)
    })
}

/// Puts `items` at `size` into a graphic showing something else: the JSON is the drawing; its
/// SVG picture (from `svg`) is made again only when what it shows changed (or it has none yet, as
/// read from a file). Whether it did.
fn refresh(
    w: &mut f32,
    h: &mut f32,
    graphic: &mut Arc<wordcraft_doc::graphic::Graphic>,
    (dw, dh): (f32, f32),
    items: &[wordcraft_doc::graphic::GraphicItem],
    svg: impl FnOnce() -> String,
) -> bool {
    if graphic.items == items && *w == dw && *h == dh && graphic.svg.is_some() {
        return false;
    }
    let g = Arc::make_mut(graphic);
    g.items = items.to_vec();
    g.svg = Some(svg().into());
    (g.w, g.h) = (dw, dh);
    (*w, *h) = (dw, dh);
    true
}

/// Visits, in reading order, the graphics whose kind `wanted` accepts (`count` of them were
/// worked out), giving `update` each one's index among them, its size and the graphic; `update`
/// says whether it touched the graphic and whether it redrew it. Returns how many were redrawn.
fn redraw_graphics(
    s: &mut Session,
    count: usize,
    wanted: impl Fn(wordcraft_doc::graphic::GraphicKind) -> bool,
    mut update: impl FnMut(usize, &mut f32, &mut f32, &mut Arc<wordcraft_doc::graphic::Graphic>) -> (bool, bool),
) -> usize {
    if count == 0 {
        return 0;
    }
    let mut index = 0usize;
    let mut changed = 0usize;
    for block in s.doc.body.iter_mut() {
        let mut each = |p: &mut Paragraph| {
            let mut touched = false;
            for o in &mut p.objects {
                let InlineObject::Graphic { w, h, graphic, .. } = o else { continue };
                if !wanted(graphic.kind) {
                    continue;
                }
                let (t, redrawn) = update(index, w, h, graphic);
                touched |= t;
                changed += usize::from(redrawn);
                index += 1;
            }
            if touched {
                p.touch();
            }
        };
        // Calculated tables are read whole and hold no drawings of their own here.
        if matches!(&**block, Block::Table(t) if t.props.calc) {
            continue;
        }
        each_para(Arc::make_mut(block), 0, &mut each);
    }
    changed
}
