//! The editor's UI commands (`ui.cad*`): one function for each group of ids, called by
//! [`command`].

use super::{
    Dash, Focus, Kind, Order, SelectOption, SnapKind, Snaps, StrokeEdit, Tool, WordApp, blocks, close, commit, constraints, immediate, json, open,
    reload, select_drawing, series,
};

/// UI commands (`ui.cad*`).
pub fn command(app: &mut WordApp, id: &str, p: &serde_json::Value) -> Result<serde_json::Value, String> {
    if id == "ui.cadEdit" {
        open(app)?;
        return Ok(json!({"open": true}));
    }
    if app.cad.is_none() {
        return Err("no CAD drawing is open".into());
    }
    match id {
        "ui.cadArrayMode" => return series::command(app, p),
        "ui.cadBlock" => return blocks::command(app, p),
        "ui.cadConstraint" => return constraints::command(app, p),
        "ui.cadTool" => return choose_tool(app, p),
        "ui.cadToggle" => return toggle(app, p),
        "ui.cadDelete" => delete_selection(app),
        "ui.cadSelect" => return select(app, p),
        "ui.cadPadding" => return padding(app, p),
        "ui.cadDimStyle" => return dim_style(app, p),
        "ui.cadTextStyle" => return text_style(app, p),
        "ui.cadStyles" => return styles(app, p),
        "ui.cadUnit" => return unit(app, p),
        "ui.cadScale" => return scale(app, p),
        "ui.cadFit" => {
            if let Some(ed) = app.cad.as_mut() {
                ed.fitted = false;
            }
        }
        "ui.cadOrder" => return order(app, p),
        "ui.cadInputUnit" => return input_unit(app, p),
        "ui.cadFlip" => return flip(app, p),
        "ui.cadUnderlay" | "ui.cadInherit" | "ui.cadName" => return on_drawing(app, id, p),
        "ui.cadStyleDialog" => return style_dialog(app, p),
        "ui.cadTextShift" => return text_shift(app, p),
        "ui.cadLayer" => return layer(app, p),
        "ui.cadCurrentLayer" => return current_layer(app, p),
        "ui.cadStroke" => return stroke(app, p),
        "ui.cadProps" => return props(app, p),
        "ui.cadSnapOnce" => return snap_once(app, p),
        "ui.cadClose" => close(app),
        _ => return Err(format!("unknown command {id}")),
    }
    Ok(json!({}))
}

/// `ui.cadTool`.
fn choose_tool(app: &mut WordApp, p: &serde_json::Value) -> Result<serde_json::Value, String> {
    let tool = p
        .get("tool")
        .and_then(serde_json::Value::as_str)
        .and_then(Tool::parse)
        .ok_or("tool: select, line, lineTan, polyline, rect, circle, circleDiameter, circle2p, circle3p, circleTtr, circleTtt, arc, arc3p, arcSce, arcSer, point, text, dimAligned, dimHorizontal, dimVertical, dimAngular, dimContinue, dimBaseline, level, strip, slope, hatch, move, copy, scale, rotate, mirror, offset, trim, extend, fillet, chamfer, explode, join, matchProp, stretch, arrayRect, arrayPolar, horizontal, vertical, parallel, perpendicular, coincident, tangent, equal, fixed, distance, radius, angle")?;
    if let Some(ed) = app.cad.as_mut() {
        ed.set_tool(tool);
        if let Some(d) = immediate(ed) {
            commit(app, &d);
        }
    }
    // The Circle button's way, as its top part would start it.
    let (circle, arc) = app.cad.as_ref().map_or((app.cad_settings.circle_mode, app.cad_settings.arc_mode), |e| (e.circle_mode, e.arc_mode));
    Ok(json!({"circle": circle.tool_param(), "arc": arc.tool_param()}))
}

/// `ui.cadToggle`.
fn toggle(app: &mut WordApp, p: &serde_json::Value) -> Result<serde_json::Value, String> {
    let what = p.get("what").and_then(serde_json::Value::as_str).unwrap_or_default();
    if let Some(ed) = app.cad.as_mut() {
        let s = &mut ed.snaps;
        match what {
            "snap" => ed.snap = !ed.snap,
            "ortho" => ed.ortho = !ed.ortho,
            "grid" => ed.grid = !ed.grid,
            "frame" => ed.frame = !ed.frame,
            "student" => ed.student_preview = !ed.student_preview,
            "props" => ed.panel = !ed.panel,
            "layers" => ed.layers_panel = !ed.layers_panel,
            "props.float" => ed.panel_float = !ed.panel_float,
            "layers.float" => ed.layers_float = !ed.layers_float,
            "snap.end" => s.end = !s.end,
            "snap.mid" => s.mid = !s.mid,
            "snap.center" => s.center = !s.center,
            "snap.node" => s.node = !s.node,
            "snap.quadrant" => s.quadrant = !s.quadrant,
            "snap.intersection" => s.intersection = !s.intersection,
            "snap.perpendicular" => s.perpendicular = !s.perpendicular,
            "snap.tangent" => s.tangent = !s.tangent,
            "snap.nearest" => s.nearest = !s.nearest,
            "snap.dimLine" => s.dim_line = !s.dim_line,
            "snaps.on" | "snaps.off" => {
                let on = what == "snaps.on";
                *s = Snaps {
                    end: on,
                    mid: on,
                    center: on,
                    node: on,
                    quadrant: on,
                    intersection: on,
                    perpendicular: on,
                    tangent: on,
                    nearest: on,
                    dim_line: on,
                };
            }
            _ => {
                return Err(
                    "what: snap, ortho, grid, frame, student, props, layers, snaps.on, snaps.off or snap.<end|mid|center|node|quadrant|intersection|perpendicular|tangent|nearest>"
                        .into(),
                );
            }
        }
    }
    Ok(json!({}))
}

/// `ui.cadSelect`.
fn select(app: &mut WordApp, p: &serde_json::Value) -> Result<serde_json::Value, String> {
    // {"all": true}, or {"ids": ["e1", …]}: the entities by id (Ctrl+A selects all).
    let Some(ed) = app.cad.as_mut() else { return Ok(json!({})) };
    let flag = |k: &str| p.get(k).and_then(serde_json::Value::as_bool) == Some(true);
    if let Some(word) = p.get("option").and_then(serde_json::Value::as_str) {
        // A typed selection option: all, previous, undo, remove, add (a fence and the
        // polygons need the pointer).
        let opt = SelectOption::parse(word).ok_or("option: all, previous, undo, remove, add")?;
        ed.run_option(opt);
        return Ok(json!({"selected": ed.selection.len(), "found": ed.found}));
    }
    ed.selection = if flag("all") {
        (0..ed.drawing.entities.len()).filter(|&i| ed.drawing.selectable(i)).collect()
    } else if flag("similar") {
        ed.drawing.similar(&ed.selection)
    } else if flag("none") {
        Vec::new()
    } else {
        let ids: Vec<&str> =
            p.get("ids").and_then(serde_json::Value::as_array).map(|a| a.iter().filter_map(serde_json::Value::as_str).collect()).unwrap_or_default();
        // As a click: not what is on a locked or hidden layer.
        ed.drawing.entities.iter().enumerate().filter(|(i, e)| ids.contains(&e.id.as_str()) && ed.drawing.selectable(*i)).map(|(i, _)| i).collect()
    };
    ed.grip = None;
    Ok(json!({"selected": ed.selection.len()}))
}

/// `ui.cadPadding`.
fn padding(app: &mut WordApp, p: &serde_json::Value) -> Result<serde_json::Value, String> {
    // The picture's padding, paper mm: one number, or [top, right, bottom, left].
    let pad = wordcraft_engine::cmd::cad::padding_param(p)?;
    let Some(mut d) = app.cad.as_ref().map(|e| e.drawing.clone()) else { return Ok(json!({})) };
    d.padding = pad;
    commit(app, &d);
    Ok(json!({}))
}

/// `ui.cadDimStyle`.
fn dim_style(app: &mut WordApp, p: &serde_json::Value) -> Result<serde_json::Value, String> {
    // A dimension style: {"style"? (its name; default: the current one), "text"?,
    // "markSize"?, "markWidth"? (0: automatic), "extGap"?, "extOver"?, "textGap"?,
    // "lineWidth"? (0 or "byLayer": the layer's), "dash"? (the lines' linetype: solid,
    // dashed, dotted, dashDotted, dashDoubleDotted or "byLayer"), "lineOver"?,
    // "levelText"?, "levelMark"? (mm; level marks' text and
    // triangle, 0: automatic), "levelLineText"?, "levelLineOther"? (mm; the reference
    // line from the tip on the text side and the other, 0: a triangle height), "showUnit"?, "levelUnit"? (the unit after sizes, after
    // elevations), "mark"? (the start's: tick, arrow, dot, none),
    // "markEnd"? (the end's, or "start": as the start), "textStyle"? (a text style's name,
    // Standard), "units"?, "aligned"?, "scaled"?}.
    let Some(mut d) = app.cad.as_ref().map(|e| e.drawing.clone()) else { return Ok(json!({})) };
    let name = match p.get("style").and_then(serde_json::Value::as_str) {
        Some(n) => n.to_string(),
        None => d.current_dim_style.clone().unwrap_or_else(|| strix_cad::STANDARD.to_string()),
    };
    let text_styles = d.styles(strix_cad::StyleKind::Text);
    let st = d.dim_style_mut(&name).ok_or(format!("no dimension style {name}"))?;
    if p.get("lineWidth").and_then(serde_json::Value::as_str) == Some("byLayer") {
        st.line_width = 0.0;
    }
    if let Some(v) = p.get("dash") {
        st.dash = match v.as_str() {
            Some("byLayer") => None,
            _ => Some(serde_json::from_value(v.clone()).map_err(|_| "dash: solid, dashed, dotted, dashDotted, dashDoubleDotted or byLayer")?),
        };
    }
    for (key, slot) in [
        ("text", &mut st.text),
        ("markSize", &mut st.mark_size),
        ("markWidth", &mut st.mark_width),
        ("extGap", &mut st.ext_gap),
        ("extOver", &mut st.ext_over),
        ("textGap", &mut st.text_gap),
        ("lineWidth", &mut st.line_width),
        ("lineOver", &mut st.line_over),
        ("levelText", &mut st.level_text),
        ("levelMark", &mut st.level_mark),
        ("levelLineText", &mut st.level_line_text),
        ("levelLineOther", &mut st.level_line_other),
    ] {
        if let Some(v) = p.get(key).filter(|v| !(key == "lineWidth" && v.as_str() == Some("byLayer"))) {
            *slot = v.as_f64().ok_or(format!("{key}: a size in mm"))?;
        }
    }
    if let Some(m) = p.get("mark") {
        st.mark = m.as_str().and_then(strix_cad::Mark::parse).ok_or("mark: tick, arrow, dot or none")?;
    }
    if let Some(m) = p.get("markEnd") {
        st.mark_end = match m.as_str() {
            Some("start") => None,
            w => Some(w.and_then(strix_cad::Mark::parse).ok_or("markEnd: start, tick, arrow, dot or none")?),
        };
    }
    if let Some(t) = p.get("textStyle") {
        let t = t.as_str().filter(|t| text_styles.iter().any(|n| n == t)).ok_or("textStyle: the name of a text style")?;
        st.text_style = (t != strix_cad::STANDARD).then(|| t.to_string());
    }
    if let Some(u) = p.get("units") {
        st.units = u.as_str().and_then(strix_cad::DimUnits::parse).ok_or("units: drawing, m, cm, mm or sia")?;
    }
    if let Some(v) = p.get("aligned") {
        st.aligned = v.as_bool().ok_or("aligned: true or false")?;
    }
    if let Some(v) = p.get("scaled") {
        st.scaled = v.as_bool().ok_or("scaled: true or false")?;
    }
    if let Some(v) = p.get("showUnit") {
        st.show_unit = v.as_bool().ok_or("showUnit: true or false")?;
    }
    if let Some(v) = p.get("levelUnit") {
        st.level_unit = v.as_bool().ok_or("levelUnit: true or false")?;
    }
    d.sanitize();
    let out = serde_json::to_value(d.dim_style_named(Some(&name))).unwrap_or_default();
    commit(app, &d);
    Ok(out)
}

/// `ui.cadTextStyle`.
fn text_style(app: &mut WordApp, p: &serde_json::Value) -> Result<serde_json::Value, String> {
    // A text style: {"style"? (its name; default: the current one), "font"? (a family,
    // "" the document's), "height"? (mm), "bold"?, "italic"?}. Standard has nothing to set.
    let Some(mut d) = app.cad.as_ref().map(|e| e.drawing.clone()) else { return Ok(json!({})) };
    let name = match p.get("style").and_then(serde_json::Value::as_str) {
        Some(n) => n.to_string(),
        None => d.current_text_style.clone().ok_or("Standard is the plain font: make a text style to set its font")?,
    };
    let st = d.text_style_mut(&name).ok_or(format!("no text style {name} to change"))?;
    if let Some(f) = p.get("font") {
        let f = f.as_str().ok_or("font: a font family")?.trim();
        st.font = (!f.is_empty()).then(|| f.to_string());
    }
    if let Some(h) = p.get("height") {
        st.height = h.as_f64().ok_or("height: a size in mm")?;
    }
    if let Some(v) = p.get("bold") {
        st.bold = v.as_bool().ok_or("bold: true or false")?;
    }
    if let Some(v) = p.get("italic") {
        st.italic = v.as_bool().ok_or("italic: true or false")?;
    }
    d.sanitize();
    let out = serde_json::to_value(d.text_style_named(Some(&name))).unwrap_or_default();
    commit(app, &d);
    Ok(out)
}

/// `ui.cadStyles`.
fn styles(app: &mut WordApp, p: &serde_json::Value) -> Result<serde_json::Value, String> {
    // Named styles: {"kind": "text" | "dim", and one of "new": name (a copy of "from",
    // else the current style), "rename": name with "to", "delete": name, "current": name
    // (also given to the selected objects that take that kind of style)}.
    let kind = p.get("kind").and_then(serde_json::Value::as_str).and_then(strix_cad::StyleKind::parse).ok_or("kind: text or dim")?;
    let Some((mut d, sel)) = app.cad.as_ref().map(|e| (e.drawing.clone(), e.selection.clone())) else { return Ok(json!({})) };
    let word = |k: &str| p.get(k).and_then(serde_json::Value::as_str);
    if let Some(n) = word("new") {
        let from = word("from").map(str::to_string).or_else(|| match kind {
            strix_cad::StyleKind::Dim => d.current_dim_style.clone(),
            strix_cad::StyleKind::Text => d.current_text_style.clone(),
        });
        let name = d.free_style_name(kind, n);
        d.new_style(kind, &name, from.as_deref())?;
    } else if let Some(old) = word("rename") {
        d.rename_style(kind, old, word("to").ok_or("to: the new name")?)?;
    } else if let Some(n) = word("delete") {
        d.delete_style(kind, n)?;
    } else if let Some(n) = word("current") {
        d.set_current_style(kind, n)?;
        // The selected objects of that kind take it (as a CAD's style list does).
        let takes: Vec<usize> = sel.iter().copied().filter(|&i| d.entities.get(i).is_some_and(|e| !d.style_names(e).is_empty())).collect();
        let _ = d.set_style(&takes, n);
    } else {
        return Err("new, rename, delete or current".into());
    }
    commit(app, &d);
    let current = match kind {
        strix_cad::StyleKind::Dim => d.current_dim_style.clone(),
        strix_cad::StyleKind::Text => d.current_text_style.clone(),
    };
    Ok(json!({"styles": d.styles(kind), "current": current.unwrap_or_else(|| strix_cad::STANDARD.to_string())}))
}

/// `ui.cadUnit`.
fn unit(app: &mut WordApp, p: &serde_json::Value) -> Result<serde_json::Value, String> {
    // The drawing's unit: {"unit": "mm" | "cm" | "m", "convert"?: true (the lengths are
    // converted, the drawing keeps its size; false: the numbers stay, in the new unit)}.
    let unit = p.get("unit").and_then(serde_json::Value::as_str).and_then(strix_cad::Unit::parse).ok_or("unit: mm, cm or m")?;
    let convert = p.get("convert").and_then(serde_json::Value::as_bool).unwrap_or(true);
    let Some(mut d) = app.cad.as_ref().map(|e| e.drawing.clone()) else { return Ok(json!({})) };
    if d.unit != unit {
        d.set_unit(unit, convert);
        commit(app, &d);
        if let Some(ed) = app.cad.as_mut() {
            ed.fitted = false;
        }
    }
    Ok(json!({"unit": unit.symbol()}))
}

/// `ui.cadScale`.
fn scale(app: &mut WordApp, p: &serde_json::Value) -> Result<serde_json::Value, String> {
    // The drawing's scale and maximum size, as `cad.scale` sets them in the document:
    // {"max"?: true (the space where it sits) | false | {"width"?, "height"?} mm,
    // "auto"?: true, "scale"?: n | "1:75" | "2:1"}.
    let Some(mut d) = app.cad.as_ref().map(|e| e.drawing.clone()) else { return Ok(json!({})) };
    let here = app.cad.as_ref().and_then(|e| e.space).unwrap_or_else(|| wordcraft_engine::cmd::cad::page_space(&app.session));
    let page = || (here.width, here.height);
    match p.get("max") {
        None => {}
        Some(serde_json::Value::Null | serde_json::Value::Bool(false)) => d.set_max_size(None, None),
        Some(serde_json::Value::Bool(true)) => d.set_max_size(Some(page()), None),
        Some(m @ serde_json::Value::Object(_)) => {
            let num = |k: &str| m.get(k).and_then(serde_json::Value::as_f64).unwrap_or(0.0);
            d.set_max_size(Some((num("width"), num("height"))), None);
        }
        Some(_) => return Err("max: true, false or {\"width\", \"height\"} in mm".into()),
    }
    if p.get("auto").and_then(serde_json::Value::as_bool) == Some(true) {
        if d.fit.is_none() {
            d.set_max_size(Some(page()), None);
        }
        d.fit_scale(None)?;
    }
    if let Some(n) = p.get("scale") {
        d.set_fixed_scale(wordcraft_engine::cmd::cad::scale_param(n)?, None)?;
    }
    commit(app, &d);
    Ok(json!({"scale": d.scale, "fit": d.fit}))
}

/// `ui.cadOrder`.
fn order(app: &mut WordApp, p: &serde_json::Value) -> Result<serde_json::Value, String> {
    let order = match p.get("order").and_then(serde_json::Value::as_str) {
        Some("front") => Order::Front,
        Some("back") => Order::Back,
        Some("forward") => Order::Forward,
        Some("backward") => Order::Backward,
        _ => return Err("order: front, back, forward or backward".into()),
    };
    reorder(app, order);
    Ok(json!({}))
}

/// `ui.cadInputUnit`.
fn input_unit(app: &mut WordApp, p: &serde_json::Value) -> Result<serde_json::Value, String> {
    // The unit typed values are read in: mm, cm, m, or the drawing's own.
    let word = p.get("unit").and_then(serde_json::Value::as_str).ok_or("unit: mm, cm, m or drawing")?;
    let unit = match word {
        "drawing" => None,
        w => Some(strix_cad::Unit::parse(w).ok_or("unit: mm, cm, m or drawing")?),
    };
    let Some(mut d) = app.cad.as_ref().map(|e| e.drawing.clone()) else { return Ok(json!({})) };
    if d.input != unit {
        d.input = unit;
        commit(app, &d);
    }
    Ok(json!({"input": unit.map_or("drawing", strix_cad::Unit::symbol)}))
}

/// `ui.cadFlip`.
fn flip(app: &mut WordApp, p: &serde_json::Value) -> Result<serde_json::Value, String> {
    // Flips the selected dimensions and level marks, and puts the selected strips (hatched
    // strips, slope ticks) on the other side of their line; {"strips": true}: the strips
    // alone.
    let Some((mut d, sel)) = app.cad.as_ref().map(|e| (e.drawing.clone(), e.selection.clone())) else { return Ok(json!({})) };
    let strips_only = p.get("strips").and_then(serde_json::Value::as_bool) == Some(true);
    let n = if strips_only { 0 } else { d.flip_dims(&sel) } + d.flip_strips(&sel);
    if n == 0 {
        return Err(if strips_only {
            "select the hatched strips or slope ticks to flip"
        } else {
            "select the dimensions, level marks or strips to flip"
        }
        .into());
    }
    commit(app, &d);
    Ok(json!({"flipped": n}))
}

/// `ui.cadUnderlay`, `ui.cadInherit`, `ui.cadName`.
fn on_drawing(app: &mut WordApp, id: &str, p: &serde_json::Value) -> Result<serde_json::Value, String> {
    // The drawing's underlay (`cad.underlay`'s params) or its inherited layers and styles
    // (`cad.inherit`'s), on the drawing open in the editor; the underlay read again.
    let Some(pos) = app.cad.as_ref().map(|e| e.pos.clone()) else { return Ok(json!({})) };
    select_drawing(app, &pos);
    let engine = match id {
        "ui.cadUnderlay" => "cad.underlay",
        "ui.cadName" => "cad.name",
        _ => "cad.inherit",
    };
    let out = app.run(engine, p.clone());
    reload(app);
    out
}

/// `ui.cadStyleDialog`.
fn style_dialog(app: &mut WordApp, p: &serde_json::Value) -> Result<serde_json::Value, String> {
    // Opens a style window: {"which": "dim" | "level" | "text"}, or {"close": true}.
    let which = if p.get("close").and_then(serde_json::Value::as_bool) == Some(true) {
        None
    } else {
        Some(
            p.get("which")
                .and_then(serde_json::Value::as_str)
                .and_then(crate::cad_style_dialog::StyleDialog::parse)
                .ok_or("which: dim, level or text")?,
        )
    };
    if let Some(ed) = app.cad.as_mut() {
        ed.style_dialog = which;
    }
    Ok(json!({"open": which.map(crate::cad_style_dialog::StyleDialog::name)}))
}

/// `ui.cadTextShift`.
fn text_shift(app: &mut WordApp, p: &serde_json::Value) -> Result<serde_json::Value, String> {
    // Moves the texts of the selected dimensions and level marks: {"dx", "dy"} drawing
    // units from their place (in scale), or {"reset": true} back to it. One undo step;
    // what is measured stays.
    let Some((mut d, sel)) = app.cad.as_ref().map(|e| (e.drawing.clone(), e.selection.clone())) else { return Ok(json!({})) };
    let shift = if p.get("reset").and_then(serde_json::Value::as_bool) == Some(true) {
        None
    } else {
        let num = |k: &str| p.get(k).and_then(serde_json::Value::as_f64).filter(|v| v.is_finite()).ok_or(format!("{k}: drawing units"));
        Some([num("dx")?, num("dy")?])
    };
    let mut n = 0;
    for &i in &sel {
        if let Some(e) = d.entities.get_mut(i).filter(|e| matches!(e.kind, Kind::Dim { .. } | Kind::Level { .. })) {
            e.text_shift = shift;
            n += 1;
        }
    }
    if n == 0 {
        return Err("select the dimensions or level marks whose text moves".into());
    }
    d.sanitize();
    commit(app, &d);
    Ok(json!({"moved": n}))
}

/// `ui.cadLayer`.
fn layer(app: &mut WordApp, p: &serde_json::Value) -> Result<serde_json::Value, String> {
    // Moves the selection to a layer (made if missing).
    let name = p.get("layer").and_then(serde_json::Value::as_str).ok_or("layer: a layer name")?;
    let Some((mut d, sel)) = app.cad.as_ref().map(|e| (e.drawing.clone(), e.selection.clone())) else { return Ok(json!({})) };
    d.set_layer(&sel, name)?;
    commit(app, &d);
    Ok(json!({}))
}

/// `ui.cadCurrentLayer`.
fn current_layer(app: &mut WordApp, p: &serde_json::Value) -> Result<serde_json::Value, String> {
    // The layer new objects go on (made if missing).
    let name = p.get("layer").and_then(serde_json::Value::as_str).ok_or("layer: a layer name")?.trim().to_string();
    let Some(mut d) = app.cad.as_ref().map(|e| e.drawing.clone()) else { return Ok(json!({})) };
    if !d.layers.iter().any(|l| l.name == name) {
        d.ensure_layer(&name)?;
        commit(app, &d);
    }
    if let Some(ed) = app.cad.as_mut() {
        ed.current_layer = name;
    }
    Ok(json!({}))
}

/// `ui.cadStroke`.
fn stroke(app: &mut WordApp, p: &serde_json::Value) -> Result<serde_json::Value, String> {
    // The selection's stroke: "color" "#rrggbb", "width" mm, "dash" solid, dashed,
    // dotted or dashDotted; each may be "byLayer".
    let by = |k: &str| p.get(k).and_then(serde_json::Value::as_str) == Some("byLayer");
    let mut edit = StrokeEdit::default();
    if by("color") {
        edit.color = Some(None);
    } else if let Some(c) = p.get("color").and_then(serde_json::Value::as_str) {
        edit.color = Some(Some(crate::cad_panel::parse_hex(c).ok_or("color: #rrggbb or byLayer")?));
    }
    if by("width") {
        edit.width = Some(None);
    } else if let Some(w) = p.get("width") {
        edit.width = Some(Some(w.as_f64().ok_or("width: mm or byLayer")?));
    }
    if by("dash") {
        edit.dash = Some(None);
    } else if let Some(d) = p.get("dash").and_then(serde_json::Value::as_str) {
        edit.dash = Some(Some(parse_dash(d).ok_or("dash: solid, dashed, dotted, dashDotted or byLayer")?));
    }
    let Some((mut d, sel)) = app.cad.as_ref().map(|e| (e.drawing.clone(), e.selection.clone())) else { return Ok(json!({})) };
    if sel.is_empty() {
        return Err("select objects first".into());
    }
    d.set_stroke(&sel, edit);
    commit(app, &d);
    Ok(json!({}))
}

/// `ui.cadProps`.
fn props(app: &mut WordApp, p: &serde_json::Value) -> Result<serde_json::Value, String> {
    // A property of the selected object: {"field", "value", "vertex"?}; with no field,
    // the object's fields. Lengths in the input unit, as the Properties pane shows them.
    let Some(ed) = app.cad.as_ref() else { return Ok(json!({})) };
    let &[i] = ed.selection.as_slice() else { return Err("select one object".into()) };
    let vertex = p.get("vertex").and_then(serde_json::Value::as_u64).map_or(ed.vertex, |v| v.min(1 << 20) as usize);
    let Some(field) = p.get("field").and_then(serde_json::Value::as_str) else {
        let fields: Vec<serde_json::Value> =
            ed.drawing.fields_typed(i, vertex).into_iter().map(|f| json!({"field": f.key, "label": f.label, "value": f.text})).collect();
        return Ok(json!({"fields": fields}));
    };
    let value = match p.get("value") {
        Some(serde_json::Value::String(v)) => v.clone(),
        Some(serde_json::Value::Number(n)) => n.to_string(),
        Some(serde_json::Value::Bool(b)) => b.to_string(),
        _ => return Err("value: a number, an expression or a text".into()),
    };
    let mut d = ed.drawing.clone();
    d.set_field_typed(i, vertex, field, &value)?;
    commit(app, &d);
    Ok(json!({}))
}

/// `ui.cadSnapOnce`.
fn snap_once(app: &mut WordApp, p: &serde_json::Value) -> Result<serde_json::Value, String> {
    // An object snap for the next point only: end, mid, center, node, quadrant,
    // intersection, perpendicular, tangent, nearest, or none.
    let kind = p.get("snap").and_then(serde_json::Value::as_str).unwrap_or_default();
    let k = match kind {
        "none" => None,
        _ => Some(
            SNAP_KINDS
                .iter()
                .find(|(w, _)| *w == kind)
                .map(|(_, k)| *k)
                .ok_or("snap: end, mid, center, node, quadrant, intersection, perpendicular, tangent, nearest or none")?,
        ),
    };
    if let Some(ed) = app.cad.as_mut() {
        ed.snap_once = Some(k);
    }
    Ok(json!({}))
}

pub(super) fn delete_selection(app: &mut WordApp) {
    if constraints::delete_selected(app) {
        return;
    }
    let Some(ed) = app.cad.as_mut() else { return };
    if ed.selection.is_empty() {
        return;
    }
    let mut d = ed.drawing.clone();
    d.remove(&ed.selection);
    // What was selected is gone, and the indices now name the objects that came after: there
    // is no previous selection to take back.
    ed.selection.clear();
    ed.previous.clear();
    ed.grip = None;
    ed.focus = Focus::default();
    commit(app, &d);
}

/// Moves the selection in the draw order; the selection follows it.
pub(super) fn reorder(app: &mut WordApp, order: Order) {
    let Some(ed) = app.cad.as_mut() else { return };
    if ed.selection.is_empty() {
        return;
    }
    let mut d = ed.drawing.clone();
    ed.selection = d.reorder(&ed.selection, order);
    ed.focus = Focus::default();
    commit(app, &d);
}

/// The object snaps by name (`ui.cadToggle`'s `snap.<name>`, `ui.cadSnapOnce`).
pub(crate) const SNAP_KINDS: [(&str, SnapKind); 10] = [
    ("end", SnapKind::End),
    ("mid", SnapKind::Mid),
    ("center", SnapKind::Center),
    ("node", SnapKind::Node),
    ("quadrant", SnapKind::Quadrant),
    ("intersection", SnapKind::Intersection),
    ("perpendicular", SnapKind::Perpendicular),
    ("tangent", SnapKind::Tangent),
    ("dimLine", SnapKind::DimLine),
    ("nearest", SnapKind::Nearest),
];

/// Only snap `k` on.
pub(super) fn only(k: SnapKind) -> Snaps {
    let mut s = Snaps::default();
    for (_, kind) in SNAP_KINDS {
        set_snap(&mut s, kind, kind == k);
    }
    s
}

pub(crate) fn set_snap(s: &mut Snaps, k: SnapKind, on: bool) {
    match k {
        SnapKind::End => s.end = on,
        SnapKind::Mid => s.mid = on,
        SnapKind::Center => s.center = on,
        SnapKind::Node => s.node = on,
        SnapKind::Quadrant => s.quadrant = on,
        SnapKind::Intersection => s.intersection = on,
        SnapKind::Perpendicular => s.perpendicular = on,
        SnapKind::Tangent => s.tangent = on,
        SnapKind::Nearest => s.nearest = on,
        SnapKind::DimLine => s.dim_line = on,
    }
}

pub(super) fn parse_dash(d: &str) -> Option<Dash> {
    Some(match d {
        "solid" => Dash::Solid,
        "dashed" => Dash::Dashed,
        "dotted" => Dash::Dotted,
        "dashDotted" => Dash::DashDotted,
        "dashDoubleDotted" => Dash::DashDoubleDotted,
        _ => return None,
    })
}
