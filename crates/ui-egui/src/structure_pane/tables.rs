//! The tables of nodes, members, supports and loads under the inspector.

use super::{
    KINDS, Load, Num, RichText, Sel, State, Structure, Ui, Value, WordApp, edit_box, json, kind_label, load_title, num_json, num_text, prop_label,
    props, rotate, round, section, unit_or_resolved, vec2,
};

pub(super) fn tables(app: &mut WordApp, ui: &mut Ui, src: &Structure, st: &Structure, state: &mut State) {
    section(ui, ts("Tables"));
    let title = |name: &str, n: usize| RichText::new(format!("{} ({n})", ts(name))).strong();
    table_section(ui, title("Nodes", src.nodes.len()), "structure_nodes", |ui| nodes_table(app, ui, src, state));
    table_section(ui, title("Members", src.members.len()), "structure_members", |ui| members_table(app, ui, src, state));
    table_section(ui, title("Supports", src.supports.len()), "structure_supports", |ui| supports_table(app, ui, src, state));
    table_section(ui, title("Loads", src.loads.len()), "structure_loads", |ui| loads_table(app, ui, src, st, state, None));
}

fn table_section(ui: &mut Ui, title: RichText, id: &str, contents: impl FnOnce(&mut Ui)) {
    egui::CollapsingHeader::new(title).id_salt(id).show(ui, |ui| {
        egui::ScrollArea::horizontal().id_salt((id, "width")).auto_shrink([false, true]).show(ui, contents);
    });
}

pub(super) fn destructive(ui: &Ui, label: &str) -> egui::Button<'static> {
    egui::Button::new(RichText::new(ts(label).to_owned()).color(ui.visuals().error_fg_color))
}

fn remove_button(ui: &mut Ui, tip: &str) -> bool {
    let response = ui.add(destructive(ui, "×").small()).on_hover_text(ts(tip));
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), ts(tip)));
    response.clicked()
}

fn nodes_table(app: &mut WordApp, ui: &mut Ui, src: &Structure, state: &mut State) {
    egui::Grid::new("structure_nodes_grid").num_columns(5).striped(true).spacing(vec2(6.0, 3.0)).show(ui, |ui| {
        for h in ["", "x", "y", "Hinge", ""] {
            ui.label(RichText::new(ts(h)).small().strong());
        }
        ui.end_row();
        for n in &src.nodes {
            if ui.selectable_label(state.has(&Sel::Node(n.id.clone())), RichText::new(&n.id).strong()).clicked() {
                state.select(Sel::Node(n.id.clone()));
            }
            for (axis, value) in [("x", &n.x), ("y", &n.y)] {
                if let Some(t) = edit_box(ui, ("tnode", &n.id, axis), &num_text(value), 70.0) {
                    let _ = app.run("structure.node", json!({"id": n.id, axis: num_json(&t)}));
                }
            }
            let mut hinge = n.hinge;
            if ui.checkbox(&mut hinge, "").changed() {
                let _ = app.run("structure.node", json!({"id": n.id, "hinge": hinge}));
            }
            if remove_button(ui, "Remove the node with its members, support and loads") {
                let _ = app.run("structure.node", json!({"id": n.id, "remove": true}));
            }
            ui.end_row();
        }
    });
    if ui.button(ts("Add Node")).clicked() {
        let x = src.nodes.iter().map(|n| n.x.value).fold(0.0_f64, f64::max) + 1.0;
        let _ = app.run("structure.node", json!({"x": round(x), "y": 0.0}));
    }
}

fn members_table(app: &mut WordApp, ui: &mut Ui, src: &Structure, state: &mut State) {
    egui::Grid::new("structure_members_grid").num_columns(8).striped(true).spacing(vec2(6.0, 3.0)).show(ui, |ui| {
        for h in ["", "From", "To", "Hinges", "E", "I", "A", ""] {
            ui.label(RichText::new(ts(h)).small().strong());
        }
        ui.end_row();
        for m in &src.members {
            if ui.selectable_label(state.has(&Sel::Member(m.id.clone())), RichText::new(&m.id).strong()).clicked() {
                state.select(Sel::Member(m.id.clone()));
            }
            for (key, current) in [("a", &m.a), ("b", &m.b)] {
                craft_ui::ComboBox::from_id_salt(("structure_member_end", &m.id, key)).width(44.0).selected_text(current.as_str()).show_ui(
                    ui,
                    |ui| {
                        for n in &src.nodes {
                            if ui.selectable_label(*current == n.id, &n.id).clicked() && *current != n.id {
                                let _ = app.run("structure.member", json!({"id": m.id, key: n.id}));
                            }
                        }
                    },
                );
            }
            ui.horizontal(|ui| {
                let (mut ha, mut hb) = (m.hinge_a, m.hinge_b);
                if ui.checkbox(&mut ha, "").on_hover_text(ts("Hinge at its first node")).changed() {
                    let _ = app.run("structure.member", json!({"id": m.id, "hingeA": ha}));
                }
                if ui.checkbox(&mut hb, "").on_hover_text(ts("Hinge at its second node")).changed() {
                    let _ = app.run("structure.member", json!({"id": m.id, "hingeB": hb}));
                }
            });
            for (key, value) in [("e", &m.e), ("i", &m.i), ("area", &m.area)] {
                let text = value.as_ref().map(num_text).unwrap_or_default();
                if let Some(t) = edit_box(ui, ("tmember", &m.id, key), &text, 54.0) {
                    let v = if t.trim().is_empty() { Value::Null } else { num_json(&t) };
                    let _ = app.run("structure.member", json!({"id": m.id, key: v}));
                }
            }
            if remove_button(ui, "Remove the member with its loads") {
                let _ = app.run("structure.member", json!({"id": m.id, "remove": true}));
            }
            ui.end_row();
        }
    });
    let id = egui::Id::unique("structure_new_member");
    let (mut a, mut b) = ui.data(|d| d.get_temp::<(String, String)>(id)).unwrap_or_default();
    ui.horizontal(|ui| {
        for (which, value) in [("new_a", &mut a), ("new_b", &mut b)] {
            craft_ui::ComboBox::from_id_salt(("structure_new_member", which)).width(50.0).selected_text(value.as_str()).show_ui(ui, |ui| {
                for n in &src.nodes {
                    ui.selectable_value(value, n.id.clone(), &n.id);
                }
            });
        }
        if ui.add_enabled(!a.is_empty() && !b.is_empty() && a != b, egui::Button::new(ts("Add Member"))).clicked() {
            let _ = app.run("structure.member", json!({"a": a, "b": b}));
        }
    });
    ui.data_mut(|d| d.insert_temp(id, (a, b)));
}

fn supports_table(app: &mut WordApp, ui: &mut Ui, src: &Structure, state: &mut State) {
    egui::Grid::new("structure_supports_grid").num_columns(4).striped(true).spacing(vec2(6.0, 3.0)).show(ui, |ui| {
        for h in ["Node", "Support", "Angle (°)", ""] {
            ui.label(RichText::new(ts(h)).small().strong());
        }
        ui.end_row();
        for s in &src.supports {
            if ui.selectable_label(state.has(&Sel::Node(s.node.clone())), RichText::new(&s.node).strong()).clicked() {
                state.select(Sel::Node(s.node.clone()));
            }
            craft_ui::ComboBox::from_id_salt(("structure_support_row", &s.node)).selected_text(ts(kind_label(Some(s.kind)))).show_ui(ui, |ui| {
                for (k, label) in KINDS.iter().skip(1) {
                    if ui.selectable_label(Some(s.kind) == *k, ts(label)).clicked()
                        && let Some(k) = k
                    {
                        let _ = app.run("structure.support", json!({"node": s.node, "kind": k.name()}));
                    }
                }
            });
            if let Some(t) = edit_box(ui, ("tsupport", &s.node), &num_text(&s.angle), 60.0) {
                let _ = app.run("structure.support", json!({"node": s.node, "angle": num_json(&t)}));
            }
            if remove_button(ui, "Remove the support") {
                let _ = app.run("structure.support", json!({"node": s.node, "remove": true}));
            }
            ui.end_row();
        }
    });
    ui.label(
        RichText::new(ts(
            "Angle: the support turned counter-clockwise; 0 stands on the ground, 90 on a wall to the right, −90 on a wall to the left.",
        ))
        .small()
        .weak(),
    );
}

/// The loads' editors (`only`: just that load's, with its interactive inclination dial, without
/// the table's Add buttons).
pub(super) fn loads_table(app: &mut WordApp, ui: &mut Ui, src: &Structure, st: &Structure, state: &mut State, only: Option<usize>) {
    let fu = st.force_unit.symbol();
    let lu = st.length_unit.symbol();
    for (k, l) in src.loads.iter().enumerate() {
        if only.is_some_and(|o| o != k) {
            continue;
        }
        let rl = st.loads.get(k);
        let mut lj = serde_json::to_value(l).unwrap_or(Value::Null);
        let mut changed = false;
        let mut remove = false;
        egui::Frame::group(ui.style()).inner_margin(6.0).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                let hdr = load_title(st, k, l);
                if only.is_none() {
                    if ui
                        .selectable_label(state.has(&Sel::Load(k)), RichText::new(hdr).strong())
                        .on_hover_text(ts("Select the load to edit it"))
                        .clicked()
                    {
                        state.select(Sel::Load(k));
                    }
                } else {
                    ui.label(RichText::new(hdr).strong());
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.small_button("×").on_hover_text(ts("Remove the load")).clicked() {
                        remove = true;
                    }
                });
            });
            let mut edits: Vec<(&'static str, Value)> = Vec::new();
            let mut field = |ui: &mut Ui, label: &str, key: &'static str, src_num: Option<&Num>, rval: Option<f64>, unit: &str, optional: bool| {
                prop_label(ui, label);
                let current = src_num.map(num_text).unwrap_or_default();
                if let Some(t) = edit_box(ui, (format!("load_{key}"), k), &current, 90.0) {
                    edits.push((key, if optional && t.trim().is_empty() { Value::Null } else { num_json(&t) }));
                }
                unit_or_resolved(ui, src_num, rval, unit);
                ui.end_row();
            };
            props(ui, ("load", k), |ui| {
                prop_label(ui, ts("On"));
                match l {
                    Load::Force { node, member, .. } | Load::Moment { node, member, .. } => {
                        let place = node
                            .clone()
                            .map(|n| format!("{} {n}", ts("node")))
                            .or_else(|| member.clone().map(|m| format!("{} {m}", ts("member"))))
                            .unwrap_or_default();
                        craft_ui::ComboBox::from_id_salt(("structure_load_place", k)).width(90.0).selected_text(place).show_ui(ui, |ui| {
                            for n in &src.nodes {
                                if ui.selectable_label(node.as_deref() == Some(&n.id), format!("{} {}", ts("node"), n.id)).clicked() {
                                    lj["node"] = json!(n.id);
                                    lj.as_object_mut().map(|o| o.remove("member"));
                                    lj.as_object_mut().map(|o| o.remove("at"));
                                    changed = true;
                                }
                            }
                            for m in &src.members {
                                if ui.selectable_label(member.as_deref() == Some(&m.id), format!("{} {}", ts("member"), m.id)).clicked() {
                                    lj["member"] = json!(m.id);
                                    lj.as_object_mut().map(|o| o.remove("node"));
                                    changed = true;
                                }
                            }
                        });
                    }
                    Load::Distributed { member, then, .. } => {
                        // Over several aligned members: all of them (`1 + 2`).
                        let on = if then.is_empty() {
                            format!("{} {member}", ts("member"))
                        } else {
                            format!("{} {member} + {}", ts("members"), then.join(" + "))
                        };
                        craft_ui::ComboBox::from_id_salt(("structure_load_member", k)).width(90.0).selected_text(on).show_ui(ui, |ui| {
                            for m in &src.members {
                                if ui.selectable_label(*member == m.id && then.is_empty(), format!("{} {}", ts("member"), m.id)).clicked() {
                                    lj["member"] = json!(m.id);
                                    lj.as_object_mut().map(|o| o.remove("then"));
                                    changed = true;
                                }
                            }
                        });
                    }
                }
                ui.label("");
                ui.end_row();
                match (l, rl) {
                    (Load::Force { member, at, value, angle, .. }, Some(Load::Force { at: rat, value: rval, angle: rang, .. })) => {
                        if member.is_some() {
                            field(ui, ts("at"), "at", Some(at), Some(rat.value), lu, false);
                        }
                        field(ui, "F", "value", Some(value), Some(rval.value), fu, false);
                        field(ui, ts("direction"), "angle", Some(angle), Some(rang.value), "°", false);
                    }
                    (Load::Moment { member, at, value, .. }, Some(Load::Moment { at: rat, value: rval, .. })) => {
                        if member.is_some() {
                            field(ui, ts("at"), "at", Some(at), Some(rat.value), lu, false);
                        }
                        field(ui, "C", "value", Some(value), Some(rval.value), &format!("{fu}·{lu}"), false);
                    }
                    (
                        Load::Distributed { q1, q2, from, to, angle, .. },
                        Some(Load::Distributed { q1: rq1, q2: rq2, from: rf, to: rt, angle: rang, .. }),
                    ) => {
                        let q_u = format!("{fu}/{lu}");
                        field(ui, "q1", "q1", Some(q1), Some(rq1.value), &q_u, false);
                        field(ui, "q2", "q2", q2.as_ref(), rq2.as_ref().map(|x| x.value), &q_u, true);
                        field(ui, ts("from"), "from", Some(from), Some(rf.value), lu, false);
                        field(ui, ts("to"), "to", to.as_ref(), rt.as_ref().map(|x| x.value), lu, true);
                        field(ui, ts("direction"), "angle", Some(angle), Some(rang.value), "°", false);
                    }
                    _ => {}
                }
            });
            for (key, v) in edits {
                lj[key] = v;
                changed = true;
            }
            if only.is_some() && matches!(l, Load::Force { .. } | Load::Distributed { .. }) {
                rotate::load_inclination_ui(app, ui, src, st, state, k);
            }
            match l {
                Load::Moment { .. } => {
                    ui.label(RichText::new(ts("counter-clockwise positive")).small().weak());
                }
                Load::Distributed { axes, per, .. } => {
                    let mut local = *axes == strix_structure::LoadAxes::Local;
                    if ui
                        .checkbox(&mut local, ts("from the member"))
                        .on_hover_text(ts(
                            "The direction measured from the member's axis (−90: towards the reference fibres), not from the horizontal",
                        ))
                        .changed()
                    {
                        lj["axes"] = json!(if local { "local" } else { "global" });
                        changed = true;
                    }
                    let mut proj = *per == strix_structure::LoadPer::Projection;
                    if ui
                        .checkbox(&mut proj, ts("per projection"))
                        .on_hover_text(ts(
                            "The intensity per unit of the member's projection across the load (snow on a roof), not per unit of its length",
                        ))
                        .changed()
                    {
                        lj["per"] = json!(if proj { "projection" } else { "length" });
                        changed = true;
                    }
                }
                Load::Force { .. } => {}
            }
        });
        if remove {
            let prev = src.loads.len();
            if app.run("structure.load", json!({"index": k, "remove": true})).is_ok() {
                state.on_load_removed(k, prev);
            }
            return;
        }
        if changed {
            if let Some(o) = lj.as_object_mut() {
                o.retain(|_, v| !v.is_null());
            }
            let _ = app.run("structure.load", json!({"index": k, "load": lj}));
            return;
        }
    }
    if only.is_some() {
        return;
    }
    ui.horizontal_wrapped(|ui| {
        let first_node = src.nodes.first().map(|n| n.id.clone());
        let first_member = src.members.first().map(|m| m.id.clone());
        let idx = src.loads.len();
        if ui.add_enabled(first_node.is_some(), egui::Button::new(ts("Add Force"))).clicked()
            && app.run("structure.load", json!({"load": {"type": "force", "node": first_node, "value": 10.0}})).is_ok()
        {
            state.select_new_load(idx);
        }
        if ui.add_enabled(first_node.is_some(), egui::Button::new(ts("Add Couple"))).clicked()
            && app.run("structure.load", json!({"load": {"type": "moment", "node": first_node, "value": 10.0}})).is_ok()
        {
            state.select_new_load(idx);
        }
        if ui.add_enabled(first_member.is_some(), egui::Button::new(ts("Add Distributed Load"))).clicked()
            && app.run("structure.load", json!({"load": {"type": "distributed", "member": first_member, "q1": 10.0}})).is_ok()
        {
            state.select_new_load(idx);
        }
    });
    ui.label(
        RichText::new(ts(
            "Numbers may be calculation parameters or expressions (L/2, q). Direction: degrees from the horizontal, counter-clockwise; −90 is down.",
        ))
        .small()
        .weak(),
    );
}

/// `s` in the interface's language as the structure editor words it.
pub(super) fn ts(s: &str) -> &str {
    crate::i18n::tc("structure", s)
}
