//! The inspector beside the sheet: the selection's properties and loads, reactions and member
//! forces, and the structure's own properties.

use super::{
    Color32, Load, Num, RichText, Sel, State, Structure, SupportKind, Ui, Value, WordApp, destructive, edits, json, loads_table, rotate, round,
    short, tables, ts, vec2, without,
};

/// A number's text as shown in a box: its expression, or its value.
pub(super) fn num_text(n: &Num) -> String {
    match &n.expr {
        Some(e) => e.clone(),
        None => short(n.value),
    }
}

/// A typed number: a plain number (a decimal comma too) or an expression.
pub(super) fn num_json(text: &str) -> Value {
    let t = text.trim();
    match t.replace(',', ".").parse::<f64>() {
        Ok(v) if v.is_finite() => json!(v),
        _ => json!(t),
    }
}

/// A box committed when it loses focus or on Enter; returns the new text when it changed.
pub(super) fn edit_box(ui: &mut Ui, key: impl std::hash::Hash + std::fmt::Debug, current: &str, width: f32) -> Option<String> {
    draft_box(ui, key, current, width, None)
}

/// [`edit_box`] named for screen readers by the label `name` (the Structures tab's boxes).
pub(crate) fn named_box(ui: &mut Ui, key: impl std::hash::Hash + std::fmt::Debug, current: &str, width: f32, name: egui::Id) -> Option<String> {
    draft_box(ui, key, current, width, Some(name))
}

fn draft_box(ui: &mut Ui, key: impl std::hash::Hash + std::fmt::Debug, current: &str, width: f32, name: Option<egui::Id>) -> Option<String> {
    let id = egui::Id::unique(("structure_box", key));
    let mut text = ui.data(|d| d.get_temp::<String>(id)).unwrap_or_else(|| current.to_string());
    let mut edit = egui::TextEdit::singleline(&mut text).desired_width(width);
    if name.is_some() {
        // The ribbon's rows: small text, as tall as its buttons.
        edit = edit.font(egui::TextStyle::Small).margin(vec2(4.0, 1.0));
    }
    let mut r = ui.add(edit);
    if let Some(name) = name {
        r = r.labelled_by(name);
    }
    if r.changed() {
        ui.data_mut(|d| d.insert_temp(id, text.clone()));
    }
    if r.lost_focus() {
        ui.data_mut(|d| d.remove::<String>(id));
        return (text != current).then_some(text);
    }
    if !r.has_focus() {
        ui.data_mut(|d| d.remove::<String>(id));
    }
    None
}

pub(super) const KINDS: [(Option<SupportKind>, &str); 7] = [
    (None, "None"),
    (Some(SupportKind::Fixed), "Fixed"),
    (Some(SupportKind::Pin), "Pin"),
    (Some(SupportKind::RollerCircle), "Roller"),
    (Some(SupportKind::Roller), "Roller (triangle)"),
    (Some(SupportKind::Link), "Link"),
    (Some(SupportKind::Slider), "Slider"),
];

pub(super) fn kind_label(k: Option<SupportKind>) -> &'static str {
    KINDS.iter().find(|(x, _)| *x == k).map_or("None", |(_, l)| l)
}

/// A section of the properties: its title over a thin rule.
pub(super) fn section(ui: &mut Ui, title: &str) {
    ui.add_space(6.0);
    ui.label(RichText::new(title).strong());
    ui.separator();
}

/// Labels and fields in columns that line up: label, field, unit.
pub(super) fn props(ui: &mut Ui, id: impl std::hash::Hash + std::fmt::Debug, add: impl FnOnce(&mut Ui)) {
    egui::Grid::new(("structure_props", id)).num_columns(3).min_col_width(64.0).spacing(vec2(8.0, 4.0)).show(ui, add);
}

/// A row's label, weaker than its value.
pub(super) fn prop_label(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).weak());
}

/// The angle (degrees counter-clockwise from the horizontal) of the line from `a` to `b`.
fn slope_deg(a: (f64, f64), b: (f64, f64)) -> f64 {
    let d = (b.1 - a.1).atan2(b.0 - a.0).to_degrees();
    if d.is_finite() { d } else { 0.0 }
}

/// Shows the unit, and `= resolved` when `src_num` is written as a calculation expression.
pub(super) fn unit_or_resolved(ui: &mut Ui, src_num: Option<&Num>, resolved_val: Option<f64>, unit: &str) {
    let u = ts(unit);
    match (src_num.and_then(|n| n.expr.as_ref()), resolved_val) {
        (Some(_), Some(v)) => {
            ui.label(RichText::new(format!("= {} {u}", short(v))).small().color(Color32::from_rgb(0x0F, 0x76, 0x6E)));
        }
        _ => {
            ui.label(RichText::new(u).weak());
        }
    }
}

/// Formats a load's short display title using `strix_structure::load_names` (`F₁ · Force`).
pub(super) fn load_title(st: &Structure, k: usize, l: &Load) -> String {
    let names = strix_structure::load_names(st);
    let kind = match l {
        Load::Force { .. } => ts("Force"),
        Load::Moment { .. } => ts("Couple"),
        Load::Distributed { .. } => ts("Distributed"),
    };
    match names.get(k).copied().flatten() {
        Some(n) => format!("{} · {kind}", n.pretty()),
        None => format!("#{} {kind}", k + 1),
    }
}

/// Renders solved support reactions for `only_node` (or all supported nodes when `None`).
fn reactions_summary_ui(ui: &mut Ui, info: &Value, st: &Structure, only_node: Option<&str>) {
    let Some(arr) = info["reactions"].as_array() else { return };
    let rows: Vec<&Value> = arr.iter().filter(|r| only_node.is_none_or(|id| r["node"].as_str() == Some(id))).collect();
    if rows.is_empty() {
        return;
    }
    let fu = ts(st.force_unit.symbol());
    let lu = ts(st.length_unit.symbol());
    section(ui, ts("Reactions"));
    props(ui, ("reactions_summary", only_node.unwrap_or("all")), |ui| {
        for r in rows {
            let node = r["node"].as_str().unwrap_or_default();
            let fx = r["fx"].as_f64().unwrap_or(0.0);
            let fy = r["fy"].as_f64().unwrap_or(0.0);
            let m = r["m"].as_f64().unwrap_or(0.0);
            if only_node.is_none() {
                ui.label(RichText::new(node).strong());
            } else {
                prop_label(ui, &format!("H_{node}, V_{node}"));
            }
            let mut parts = vec![format!("H = {} {fu}", short(fx)), format!("V = {} {fu}", short(fy))];
            if m.abs() > 1e-9 {
                parts.push(format!("M = {} {fu}·{lu}", short(m)));
            }
            ui.label(RichText::new(parts.join("  ·  ")).small());
            let mag = fx.hypot(fy);
            ui.label(RichText::new(format!("|R| = {} {fu}", short(mag))).small().weak());
            ui.end_row();
        }
    });
}

/// Renders solved internal forces summary (`N`, `T`, `M` min/max, or truss axial force) for `member_id`.
fn member_forces_ui(ui: &mut Ui, info: &Value, st: &Structure, member_id: &str) {
    let Some(m_info) = info["members"].as_array().and_then(|arr| arr.iter().find(|m| m["id"].as_str() == Some(member_id))) else {
        return;
    };
    let vals = |key: &str| -> Vec<f64> {
        m_info[key].as_array().into_iter().flatten().filter_map(|n| n["value"].as_f64()).filter(|v| v.is_finite()).collect()
    };
    let (ns, vs, ms) = (vals("n"), vals("v"), vals("m"));
    if ns.is_empty() && vs.is_empty() && ms.is_empty() {
        return;
    }
    let fu = ts(st.force_unit.symbol());
    let lu = ts(st.length_unit.symbol());
    let truss = info["truss"].as_bool().unwrap_or(false);
    section(ui, if truss { ts("Axial forces") } else { ts("Internal forces") });
    let range_str = |xs: &[f64], u: &str| -> String {
        let lo = xs.iter().copied().fold(f64::MAX, f64::min);
        let hi = xs.iter().copied().fold(f64::MIN, f64::max);
        if (hi - lo).abs() <= 1e-6 { format!("{} {u}", short(lo)) } else { format!("{} … {} {u}", short(lo), short(hi)) }
    };
    props(ui, ("member_forces", member_id), |ui| {
        if !ns.is_empty() {
            prop_label(ui, &st.titles.n);
            ui.label(range_str(&ns, fu));
            if truss && let Some(&n0) = ns.first() {
                let state_lbl = if n0 > 1e-6 {
                    ts("Tension")
                } else if n0 < -1e-6 {
                    ts("Compression")
                } else {
                    "0"
                };
                ui.label(RichText::new(state_lbl).small().weak());
            } else {
                ui.label("");
            }
            ui.end_row();
        }
        if !truss && !vs.is_empty() {
            prop_label(ui, &st.titles.v);
            ui.label(range_str(&vs, fu));
            ui.label("");
            ui.end_row();
        }
        if !truss && !ms.is_empty() {
            prop_label(ui, &st.titles.m);
            ui.label(range_str(&ms, &format!("{fu}·{lu}")));
            ui.label("");
            ui.end_row();
        }
    });
}

/// The properties of what is selected; with nothing selected, the structure's.
fn selection(app: &mut WordApp, ui: &mut Ui, info: &Value, src: &Structure, st: &Structure, state: &mut State) {
    let lu = st.length_unit.symbol();
    let fu = st.force_unit.symbol();
    if state.sel.len() > 1 {
        let n = state.sel.len().to_string();
        section(ui, &crate::i18n::fmt(ts("{n} items selected"), &[("n", &n)]));
        let count = |f: fn(&Sel) -> bool| state.sel.iter().filter(|s| f(s)).count().to_string();
        props(ui, "multi", |ui| {
            for (label, k) in [
                ("Nodes", count(|s| matches!(s, Sel::Node(_)))),
                ("Members", count(|s| matches!(s, Sel::Member(_)))),
                ("Loads", count(|s| matches!(s, Sel::Load(_)))),
            ] {
                prop_label(ui, ts(label));
                ui.label(k);
                ui.end_row();
            }
        });
        // Interactive list of selected items: click one to inspect it alone, `×` to drop it from selection.
        let snapshot = state.sel.clone();
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(4.0, 3.0);
            for item in &snapshot {
                let chip = match item {
                    Sel::Node(id) => crate::i18n::fmt(ts("Node {n}"), &[("n", id)]),
                    Sel::Member(id) => crate::i18n::fmt(ts("Member {n}"), &[("n", id)]),
                    Sel::Load(k) => st.loads.get(*k).map_or_else(|| format!("#{}", k + 1), |l| load_title(st, *k, l)),
                };
                if ui.small_button(&chip).on_hover_text(ts("Focus this item alone")).clicked() {
                    state.select(item.clone());
                }
            }
        });
        // Contextual bulk actions.
        ui.horizontal_wrapped(|ui| {
            if let [Sel::Member(p), Sel::Member(q)] = state.sel.as_slice()
                && let Some(shared) = edits::shared_node(st, p, q)
            {
                let res = edits::join_members(src, st, &shared);
                let why = res.as_ref().err().copied();
                if why != Some(edits::NoJoin::NotTwo) {
                    let btn = ui.add_enabled(why.is_none(), egui::Button::new(ts("Join the members")));
                    if let Some(w) = why {
                        btn.on_disabled_hover_text(ts(w.reason()));
                    } else if btn.clicked()
                        && let Ok(out) = res
                        && let Ok(j) = serde_json::to_value(&out)
                        && app.run("structure.set", json!({"structure": j})).is_ok()
                    {
                        let kept = st
                            .members
                            .iter()
                            .find(|m| (m.a == shared || m.b == shared) && out.member(&m.id).is_some())
                            .map(|m| Sel::Member(m.id.clone()));
                        state.sel = kept.into_iter().collect();
                        return;
                    }
                }
            }
            let load_indices: Vec<usize> = state.sel.iter().filter_map(|s| if let Sel::Load(k) = s { Some(*k) } else { None }).collect();
            if !load_indices.is_empty() && ui.button(ts("Reverse")).clicked() {
                let mut out = src.clone();
                for k in load_indices {
                    if let Some(rev) = edits::reversed(&out, k)
                        && let Some(slot) = out.loads.get_mut(k)
                    {
                        *slot = rev;
                    }
                }
                if let Ok(j) = serde_json::to_value(&out) {
                    let _ = app.run("structure.set", json!({"structure": j}));
                }
            }
            if ui.button(ts("Deselect")).clicked() {
                state.sel.clear();
                return;
            }
            if ui.add(destructive(ui, "Remove Selected")).clicked() {
                let kept = without(src, &state.sel);
                if app.run("structure.set", json!({"structure": kept})).is_ok() {
                    state.sel.clear();
                }
            }
        });
        ui.label(
            RichText::new(ts(
                "Drag one of them to move them together; the arrow keys move them by the grid (Shift: ten times); Delete removes them.",
            ))
            .small()
            .weak(),
        );
        return;
    }
    match state.primary().cloned() {
        Some(Sel::Node(id)) => {
            let Some(n) = src.node(&id) else { return };
            let rn = st.node(&id);
            section(ui, &crate::i18n::fmt(ts("Node {n}"), &[("n", &id)]));
            props(ui, ("node", &id), |ui| {
                prop_label(ui, ts("Name"));
                if let Some(t) = edit_box(ui, ("node_name", &id), &id, 90.0) {
                    let _ = app.run("structure.node", json!({"id": id, "rename": t}));
                    state.select(Sel::Node(t.trim().to_string()));
                }
                ui.label("");
                ui.end_row();
                for (axis, value, rval) in [("x", &n.x, rn.map(|r| r.x.value)), ("y", &n.y, rn.map(|r| r.y.value))] {
                    prop_label(ui, axis);
                    if let Some(t) = edit_box(ui, ("node", &id, axis), &num_text(value), 110.0) {
                        let _ = app.run("structure.node", json!({"id": id, axis: num_json(&t)}));
                    }
                    unit_or_resolved(ui, Some(value), rval, lu);
                    ui.end_row();
                }
                prop_label(ui, ts("Hinge"));
                let mut hinge = n.hinge;
                if ui.checkbox(&mut hinge, ts("Internal hinge")).changed() {
                    let _ = app.run("structure.node", json!({"id": id, "hinge": hinge}));
                }
                ui.label("");
                ui.end_row();
                let joined: Vec<String> = src.members.iter().filter(|m| m.a == id || m.b == id).map(|m| m.id.clone()).collect();
                prop_label(ui, ts("Members"));
                if joined.is_empty() {
                    ui.label("—");
                } else {
                    ui.horizontal_wrapped(|ui| {
                        for mid in &joined {
                            if ui.small_button(mid).on_hover_text(ts("Select the member")).clicked() {
                                state.select(Sel::Member(mid.clone()));
                            }
                        }
                    });
                }
                ui.label("");
                ui.end_row();
            });
            // Offer Join the members directly in Node Properties when 2 members meet here.
            match edits::join_members(src, st, &id) {
                Ok(joined_st) => {
                    if ui.small_button(ts("Join the members")).clicked()
                        && let Ok(j) = serde_json::to_value(&joined_st)
                        && app.run("structure.set", json!({"structure": j})).is_ok()
                    {
                        let kept = st
                            .members
                            .iter()
                            .find(|m| (m.a == id || m.b == id) && joined_st.member(&m.id).is_some())
                            .map(|m| Sel::Member(m.id.clone()));
                        state.sel = kept.into_iter().collect();
                        return;
                    }
                }
                Err(edits::NoJoin::NotTwo) => {}
                Err(why) => {
                    ui.add_enabled(false, egui::Button::new(ts("Join the members")).small()).on_disabled_hover_text(ts(why.reason()));
                }
            }
            section(ui, ts("Support"));
            let support = src.supports.iter().find(|s| s.node == id);
            let rsupport = st.supports.iter().find(|s| s.node == id);
            props(ui, ("node_support", &id), |ui| {
                prop_label(ui, ts("Kind"));
                let current = support.map(|s| s.kind);
                craft_ui::ComboBox::from_id_salt(("structure_support_kind", &id)).selected_text(ts(kind_label(current))).show_ui(ui, |ui| {
                    for (k, label) in KINDS {
                        if ui.selectable_label(current == k, ts(label)).clicked() {
                            let _ = match k {
                                Some(k) => app.run("structure.support", json!({"node": id, "kind": k.name()})),
                                None => app.run("structure.support", json!({"node": id, "remove": true})),
                            };
                        }
                    }
                });
                ui.label("");
                ui.end_row();
                if let Some(s) = support {
                    prop_label(ui, ts("Angle"));
                    if let Some(t) = edit_box(ui, ("support_angle", &id), &num_text(&s.angle), 80.0) {
                        let _ = app.run("structure.support", json!({"node": id, "angle": num_json(&t)}));
                    }
                    unit_or_resolved(ui, Some(&s.angle), rsupport.map(|r| r.angle.value), "°");
                    ui.end_row();
                }
            });
            if support.is_some() {
                rotate::support_orientation_ui(app, ui, src, st, state, &id);
            }
            reactions_summary_ui(ui, info, st, Some(&id));
            node_loads(app, ui, src, st, state, &id);
            ui.add_space(6.0);
            if ui.add(destructive(ui, "Remove Node")).on_hover_text(ts("Remove the node with its members, support and loads")).clicked() {
                let _ = app.run("structure.node", json!({"id": id, "remove": true}));
                state.sel.clear();
            }
        }
        Some(Sel::Member(id)) => {
            let Some(m) = src.member(&id) else { return };
            let rm = st.member(&id);
            let len = rm.and_then(|m| st.length(m)).unwrap_or(0.0);
            let ends = rm.and_then(|m| Some(((st.node(&m.a)?.x.value, st.node(&m.a)?.y.value), (st.node(&m.b)?.x.value, st.node(&m.b)?.y.value))));
            section(ui, &crate::i18n::fmt(ts("Member {n}"), &[("n", &id)]));
            props(ui, ("member", &id), |ui| {
                for (key, label, current) in [("a", "From", &m.a), ("b", "To", &m.b)] {
                    prop_label(ui, ts(label));
                    craft_ui::ComboBox::from_id_salt(("structure_member_prop_end", &id, key)).width(90.0).selected_text(current.as_str()).show_ui(
                        ui,
                        |ui| {
                            for n in &src.nodes {
                                if ui.selectable_label(*current == n.id, &n.id).clicked() && *current != n.id {
                                    let _ = app.run("structure.member", json!({"id": id, key: n.id}));
                                }
                            }
                        },
                    );
                    let mut hinge = if key == "a" { m.hinge_a } else { m.hinge_b };
                    let field = if key == "a" { "hingeA" } else { "hingeB" };
                    if ui.checkbox(&mut hinge, ts("hinged")).on_hover_text(ts("A hinge at this end of the member")).changed() {
                        let _ = app.run("structure.member", json!({"id": id, field: hinge}));
                    }
                    ui.end_row();
                }
                prop_label(ui, ts("Length"));
                ui.label(short(len));
                ui.label(RichText::new(ts(lu)).weak());
                ui.end_row();
                if let Some((pa, pb)) = ends {
                    prop_label(ui, ts("Slope"));
                    ui.label(short(slope_deg(pa, pb)));
                    ui.label(RichText::new("°").weak());
                    ui.end_row();
                }
            });
            ui.horizontal_wrapped(|ui| {
                if ui.small_button(ts("Swap ends")).on_hover_text(ts("Reverse the member's local axis (a ↔ b), keeping loads in place")).clicked()
                    && let Some(out) = edits::reverse_member(src, st, &id)
                    && let Ok(j) = serde_json::to_value(&out)
                {
                    let _ = app.run("structure.set", json!({"structure": j}));
                }
                if len > 1e-6
                    && ui.small_button(ts("Split in half")).clicked()
                    && let Some((out, node)) = edits::split_member(src, st, &id, round(len / 2.0))
                    && let Ok(j) = serde_json::to_value(&out)
                    && app.run("structure.set", json!({"structure": j})).is_ok()
                {
                    state.select(Sel::Node(node));
                }
            });
            member_forces_ui(ui, info, st, &id);
            section(ui, ts("Section"));
            props(ui, ("member_section", &id), |ui| {
                for (key, label, value, rval, unit) in [
                    ("e", "E", &m.e, rm.and_then(|r| r.e.as_ref().map(|x| x.value)), format!("{}/{lu}²", ts(fu))),
                    ("i", "I", &m.i, rm.and_then(|r| r.i.as_ref().map(|x| x.value)), format!("{}⁴", ts(lu))),
                    ("area", "A", &m.area, rm.and_then(|r| r.area.as_ref().map(|x| x.value)), format!("{}²", ts(lu))),
                ] {
                    prop_label(ui, label);
                    let text = value.as_ref().map(num_text).unwrap_or_default();
                    if let Some(t) = edit_box(ui, ("member", &id, key), &text, 110.0) {
                        let v = if t.trim().is_empty() { Value::Null } else { num_json(&t) };
                        let _ = app.run("structure.member", json!({"id": id, key: v}));
                    }
                    match (value.as_ref().and_then(|n| n.expr.as_ref()), rval) {
                        (Some(_), Some(v)) => {
                            ui.label(RichText::new(format!("= {} {unit}", short(v))).small().color(Color32::from_rgb(0x0F, 0x76, 0x6E)));
                        }
                        _ => {
                            ui.label(RichText::new(unit).weak());
                        }
                    }
                    ui.end_row();
                }
            });
            ui.label(RichText::new(ts("Without E, I, A: EI is the same for every member and members do not stretch.")).small().weak());
            member_loads(app, ui, src, st, state, &id);
            ui.add_space(6.0);
            if ui.add(destructive(ui, "Remove Member")).on_hover_text(ts("Remove the member with its loads")).clicked() {
                let _ = app.run("structure.member", json!({"id": id, "remove": true}));
                state.sel.clear();
            }
        }
        Some(Sel::Load(k)) => {
            let hdr = st.loads.get(k).map_or_else(|| ts("Load").to_string(), |l| load_title(st, k, l));
            section(ui, &hdr);
            loads_table(app, ui, src, st, state, Some(k));
        }
        None => structure_props(ui, info, src, st),
    }
}

/// The loads acting on node `id`, each a link selecting it.
fn node_loads(app: &mut WordApp, ui: &mut Ui, src: &Structure, st: &Structure, state: &mut State, id: &str) {
    let on: Vec<usize> = src
        .loads
        .iter()
        .enumerate()
        .filter(|(_, l)| matches!(l, Load::Force { node: Some(n), .. } | Load::Moment { node: Some(n), .. } if n == id))
        .map(|(k, _)| k)
        .collect();
    load_links(app, ui, src, st, state, &on, json!({"node": id}));
}

/// The loads acting on member `id`, each a link selecting it.
fn member_loads(app: &mut WordApp, ui: &mut Ui, src: &Structure, st: &Structure, state: &mut State, id: &str) {
    let on: Vec<usize> = src
        .loads
        .iter()
        .enumerate()
        .filter(|(_, l)| match l {
            Load::Force { member: Some(m), .. } | Load::Moment { member: Some(m), .. } => m == id,
            Load::Distributed { member, then, .. } => member == id || then.iter().any(|m| m == id),
            _ => false,
        })
        .map(|(k, _)| k)
        .collect();
    load_links(app, ui, src, st, state, &on, json!({"member": id}));
}

/// The Loads section of a node or a member: its loads (a click selects one) and buttons adding
/// one there (`place`: `{"node": …}` or `{"member": …}`).
fn load_links(app: &mut WordApp, ui: &mut Ui, src: &Structure, st: &Structure, state: &mut State, on: &[usize], place: Value) {
    section(ui, ts("Loads"));
    let fu = ts(st.force_unit.symbol());
    let lu = ts(st.length_unit.symbol());
    for &k in on {
        let Some(l) = src.loads.get(k) else { continue };
        let head = load_title(st, k, l);
        let text = match l {
            Load::Force { value, angle, .. } => format!("{head}: F = {} {fu}, {}°", num_text(value), num_text(angle)),
            Load::Moment { value, .. } => format!("{head}: C = {} {fu}·{lu}", num_text(value)),
            Load::Distributed { q1, q2, .. } => {
                let q = match q2 {
                    Some(q2) => format!("{} → {}", num_text(q1), num_text(q2)),
                    None => num_text(q1),
                };
                format!("{head}: q = {q} {fu}/{lu}")
            }
        };
        if ui.selectable_label(state.has(&Sel::Load(k)), text).on_hover_text(ts("Select the load to edit it")).clicked() {
            state.select(Sel::Load(k));
        }
    }
    if on.is_empty() {
        ui.label(RichText::new("—").weak());
    }
    ui.horizontal_wrapped(|ui| {
        let mut add = |kind: &str, extra: Value| {
            let mut load = json!({"type": kind});
            for (key, v) in place.as_object().into_iter().flatten().chain(extra.as_object().into_iter().flatten()) {
                load[key] = v.clone();
            }
            let idx = src.loads.len();
            if app.run("structure.load", json!({"load": load})).is_ok() {
                state.select_new_load(idx);
            }
        };
        if ui.small_button(ts("Add Force")).clicked() {
            add("force", json!({"value": 10.0}));
        }
        if ui.small_button(ts("Add Couple")).clicked() {
            add("moment", json!({"value": 10.0}));
        }
        if place.get("member").is_some() && ui.small_button(ts("Add Distributed Load")).clicked() {
            add("distributed", json!({"q1": 10.0}));
        }
    });
}

/// The editor's view and grid after the structure's lengths were multiplied by `k` (a change of
/// unit): the sheet shows the same thing, the grid is as wide on it.
pub(super) fn rescale(s: &mut State, k: f64) {
    if !(k.is_finite() && k > 0.0) {
        return;
    }
    s.view = s.view.map(|(cx, cy, px)| (cx * k, cy * k, px / k));
    s.grid = (s.grid * k).clamp(MIN_GRID, MAX_GRID);
    s.start = s.start.map(|(x, y)| (x * k, y * k));
    s.gesture = None;
}

/// The grid's step (in the structure's length unit) is kept within these.
pub(crate) const MIN_GRID: f64 = 0.01;
pub(crate) const MAX_GRID: f64 = 10_000.0;

/// With nothing selected: the structure's counts and solved reactions summary (its title,
/// units, diagram names and positive senses are on the Structures tab).
fn structure_props(ui: &mut Ui, info: &Value, src: &Structure, st: &Structure) {
    section(ui, ts("Made of"));
    props(ui, "structure_counts", |ui| {
        for (label, n) in [("Nodes", src.nodes.len()), ("Members", src.members.len()), ("Supports", src.supports.len()), ("Loads", src.loads.len())] {
            prop_label(ui, ts(label));
            ui.label(n.to_string());
            ui.end_row();
        }
    });
    reactions_summary_ui(ui, info, st, None);
    ui.add_space(4.0);
    ui.label(
        RichText::new(ts("Click a node, a member or a load to see its properties; Shift+click or a window adds to the selection.")).small().weak(),
    );
}

pub(super) fn inspector(app: &mut WordApp, ui: &mut Ui, info: &Value, src: &Structure, st: &Structure, state: &mut State) {
    let width = ui.available_width();
    egui::ScrollArea::horizontal().id_salt("structure_properties_width").auto_shrink([false, true]).show(ui, |ui| {
        ui.set_max_width(width);
        selection(app, ui, info, src, st, state);
    });
    ui.add_space(6.0);
    tables(app, ui, src, st, state);
}
