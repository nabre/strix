//! The editor's ribbon tabs (CAD Drawing, CAD Annotate, CAD Output) and their groups.

use super::{ArcMode, CadEditor, CircleMode, Drawing, Orient, Tool, Ui, WordApp, blocks, constraints, json, series, vec2};

/// The drawing editor's tabs, in order: drawing and modifying (with the layers), annotations,
/// snaps and view, the picture in the document. While the editor is open the document's tabs are
/// disabled.
pub const TABS: [&str; 3] = ["CAD Drawing", "CAD Annotate", "CAD Output"];

/// The drawing editor's tab shown (`app.ui.tab`, one of [`TABS`]).
pub fn ribbon(app: &mut WordApp, ui: &mut Ui) {
    match app.ui.tab.as_str() {
        "CAD Annotate" => annotate_tab(app, ui),
        "CAD Output" => output_tab(app, ui),
        _ => home_tab(app, ui),
    }
    crate::widgets::group(ui, "Close", None, app, |ui, app| {
        crate::widgets::big(ui, app, "cadClose", "Close\nDrawing", "ui.cadClose", json!({}), false);
    });
}

/// The width of a field in a ribbon form (a size, a choice), points.
pub(crate) const FIELD_W: f32 = 84.0;

/// Labels and fields in two columns, rows three high as ribbon groups are: every label lines up
/// with the others, every field starts at the same place.
pub(crate) fn field_grid(ui: &mut Ui, id: &str, add: impl FnOnce(&mut Ui)) {
    crate::rtl::grid(ui, egui::Grid::new(id).num_columns(2).spacing(vec2(6.0, 3.0)).min_row_height(20.0), add);
}

/// Buttons stacked three high in a group.
pub(super) fn stack(ui: &mut Ui, add: &mut dyn FnMut(&mut Ui)) {
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing = vec2(1.0, 0.0);
        add(ui);
    });
}

fn tool_of(app: &WordApp) -> Tool {
    app.cad.as_ref().map_or(Tool::Select, |e| e.tool)
}

/// A paired button's command: icon, tooltip (its name before the colon), `ui.cadTool` name, tool.
type Paired = (&'static str, &'static str, &'static str, Tool);

const LINE: Paired = ("cadLine", "Line: two points, then more to go on", "line", Tool::Line);
const POLYLINE: Paired = ("cadPolyline", "Polyline: points, Enter to end, c to close", "polyline", Tool::Polyline);
const LINE_TAN: Paired =
    ("cadLineTan", "Tangent Line: a line touching two circles or arcs; pick each near where it should touch", "lineTan", Tool::LineTan);
const TRIM: [Paired; 2] = [
    ("cadTrim", "Trim: pick the pieces to take away", "trim", Tool::Trim),
    ("cadExtend", "Extend: pick near the ends to extend", "extend", Tool::Extend),
];
const FILLET: [Paired; 2] = [
    ("cadFillet", "Fillet: two lines joined with an arc (type the radius; 0 makes the corner)", "fillet", Tool::Fillet),
    ("cadChamfer", "Chamfer: two lines cut at the corner (type the distance; 0 makes the corner)", "chamfer", Tool::Chamfer),
];
pub(super) const EXPLODE: [Paired; 2] = [
    ("cadExplode", "Explode: polylines into lines and arcs", "explode", Tool::Explode),
    ("cadJoin", "Join: objects that meet end to end into a polyline", "join", Tool::Join),
];
const ARRAY: [Paired; 2] = [
    ("cadArrayRect", "Array: base to end point (fit, exact spacing or spread), one object", "arrayRect", Tool::ArrayRect),
    ("cadArrayPolar", "Polar Array: of the selection round a centre (type how many items)", "arrayPolar", Tool::ArrayPolar),
];

/// A pair of commands as one small split button: its main part the one chosen last (`second`:
/// the second), its arrow both.
fn paired_split(ui: &mut Ui, app: &mut WordApp, tool: Tool, second: bool, [first_cmd, second_cmd]: [Paired; 2]) {
    let t = |name: &str| json!({"tool": name});
    let (icon, tip, name, chosen) = if second { second_cmd } else { first_cmd };
    let on = tool == chosen || tool == if second { first_cmd.3 } else { second_cmd.3 };
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        crate::widgets::split(ui, app, icon, tip, crate::widgets::ButtonAction::new("ui.cadTool", t(name), on), None, |ui, app| {
            for (icon, tip, name, _) in [first_cmd, second_cmd] {
                let label = tip.split(':').next().unwrap_or(tip);
                if crate::widgets::icon_menu_item(ui, icon, tl!(label), "", 200.0).clicked() {
                    let _ = app.run("ui.cadTool", t(name));
                    ui.close();
                }
            }
            if first_cmd.3 == Tool::ArrayRect {
                series::menu_items(ui, app);
            }
        });
    });
}

/// Draw, Modify, Layers.
fn home_tab(app: &mut WordApp, ui: &mut Ui) {
    use crate::widgets::{group, small};
    let tool = tool_of(app);
    let t = |name: &str| json!({"tool": name});
    let picks = app.cad.as_ref().map_or(app.cad_settings.picks, |e| e.picks);
    group(ui, "Draw", None, app, |ui, app| {
        // Line, Tangent Line and Polyline: one split button, as Circle. The top part starts the
        // one chosen last; the bottom part lists all three.
        let (icon, tip, name, _) = if picks.polyline {
            POLYLINE
        } else if picks.line_tan {
            LINE_TAN
        } else {
            LINE
        };
        crate::widgets::big_split(
            ui,
            app,
            crate::widgets::BigSplit {
                icon,
                label: "Line",
                tip,
                action: crate::widgets::ButtonAction::new("ui.cadTool", t(name), matches!(tool, Tool::Line | Tool::LineTan | Tool::Polyline)),
            },
            |ui, app| {
                for ((icon, _, name, _), label) in [(LINE, "Line"), (LINE_TAN, "Tangent Line"), (POLYLINE, "Polyline")] {
                    if crate::widgets::icon_menu_item(ui, icon, tl!(label), "", 200.0).clicked() {
                        let _ = app.run("ui.cadTool", t(name));
                        ui.close();
                    }
                }
            },
        );
        // Circle: a split button, as a CAD ribbon has it. The top part starts the way chosen
        // last (its icon and tooltip say which); the bottom part lists every way.
        let mode = app.cad.as_ref().map_or(app.cad_settings.circle_mode, |e| e.circle_mode);
        crate::widgets::big_split(
            ui,
            app,
            crate::widgets::BigSplit {
                icon: mode.icon(),
                label: "Circle",
                tip: mode.tip(),
                action: crate::widgets::ButtonAction::new("ui.cadTool", t(mode.tool_param()), matches!(tool, Tool::Circle(_))),
            },
            |ui, app| {
                for m in CircleMode::ALL {
                    if crate::widgets::icon_menu_item(ui, m.icon(), tl!(m.label()), "", 200.0).clicked() {
                        let _ = app.run("ui.cadTool", t(m.tool_param()));
                        ui.close();
                    }
                }
            },
        );
        // Arc: a split button like Circle, its ways in the menu.
        let arc = app.cad.as_ref().map_or(app.cad_settings.arc_mode, |e| e.arc_mode);
        crate::widgets::big_split(
            ui,
            app,
            crate::widgets::BigSplit {
                icon: arc.icon(),
                label: "Arc",
                tip: arc.tip(),
                action: crate::widgets::ButtonAction::new("ui.cadTool", t(arc.tool_param()), matches!(tool, Tool::Arc(_))),
            },
            |ui, app| {
                for m in ArcMode::ALL {
                    if crate::widgets::icon_menu_item(ui, m.icon(), tl!(m.label()), "", 200.0).clicked() {
                        let _ = app.run("ui.cadTool", t(m.tool_param()));
                        ui.close();
                    }
                }
            },
        );
        stack(ui, &mut |ui| {
            small(
                ui,
                app,
                "cadRect",
                Some("Rectangle"),
                "Rectangle by two corners",
                crate::widgets::ButtonAction::new("ui.cadTool", t("rect"), tool == Tool::Rect),
            );
            small(ui, app, "cadPoint", Some("Point"), "Point", crate::widgets::ButtonAction::new("ui.cadTool", t("point"), tool == Tool::Point));
        });
    });
    group(ui, "Modify", None, app, |ui, app| {
        // No Select button: the editor selects whenever no command runs (Esc ends one).
        stack(ui, &mut |ui| {
            small(
                ui,
                app,
                "cadMove",
                Some("Move"),
                "Move the selection: base point, second point",
                crate::widgets::ButtonAction::new("ui.cadTool", t("move"), tool == Tool::Move),
            );
            small(
                ui,
                app,
                "cadCopy",
                Some("Copy"),
                "Copy the selection: base point, second point",
                crate::widgets::ButtonAction::new("ui.cadTool", t("copy"), tool == Tool::Copy),
            );
            small(
                ui,
                app,
                "cadDelete",
                Some("Delete"),
                "Delete the selection (Del)",
                crate::widgets::ButtonAction::new("ui.cadDelete", json!({}), false),
            );
        });
        stack(ui, &mut |ui| {
            small(
                ui,
                app,
                "cadRotate",
                Some("Rotate"),
                "Rotate the selection: base point, then the angle",
                crate::widgets::ButtonAction::new("ui.cadTool", t("rotate"), tool == Tool::Rotate),
            );
            small(
                ui,
                app,
                "cadScale",
                Some("Scale"),
                "Scale the selection: base point, then the factor",
                crate::widgets::ButtonAction::new("ui.cadTool", t("scale"), tool == Tool::Scale),
            );
            small(
                ui,
                app,
                "cadMirror",
                Some("Mirror"),
                "A mirrored copy of the selection: two points of the axis",
                crate::widgets::ButtonAction::new("ui.cadTool", t("mirror"), tool == Tool::Mirror),
            );
        });
        stack(ui, &mut |ui| {
            small(
                ui,
                app,
                "cadOffset",
                Some("Offset"),
                "Offset: the distance (type it), the object, the side",
                crate::widgets::ButtonAction::new("ui.cadTool", t("offset"), tool == Tool::Offset),
            );
            small(
                ui,
                app,
                "cadStretch",
                Some("Stretch"),
                "Stretch: a crossing window, then a base point and a second point",
                crate::widgets::ButtonAction::new("ui.cadTool", t("stretch"), tool == Tool::Stretch),
            );
            // Explode and Join together: one split button, as Trim and Extend.
            paired_split(ui, app, tool, picks.join, EXPLODE);
        });
        // Trim and Extend, Fillet and Chamfer, the two arrays: each pair one small split button,
        // its main part the one chosen last, its arrow both.
        stack(ui, &mut |ui| {
            for (second, pair) in [(picks.extend, TRIM), (picks.chamfer, FILLET), (picks.polar, ARRAY)] {
                paired_split(ui, app, tool, second, pair);
            }
        });
        // No Undo and Redo: the title bar and Ctrl+Z, Ctrl+Y have them.
        stack(ui, &mut |ui| {
            let order = |o: &str| json!({"order": o});
            small(
                ui,
                app,
                "bringForward",
                Some("Bring to Front"),
                "Draw the selection above every other object",
                crate::widgets::ButtonAction::new("ui.cadOrder", order("front"), false),
            );
            small(
                ui,
                app,
                "sendBackward",
                Some("Send to Back"),
                "Draw the selection under every other object",
                crate::widgets::ButtonAction::new("ui.cadOrder", order("back"), false),
            );
            small(
                ui,
                app,
                "cadSelect",
                Some("Select Similar"),
                "Add the objects of the same type on the same layer",
                crate::widgets::ButtonAction::new("ui.cadSelect", json!({"similar": true}), false),
            );
        });
    });
    blocks::group(app, ui);
    underlay_group(app, ui);
    layers_group(app, ui);
}

/// Underlay: another drawing of the document under this one, to trace over. The button shows or
/// hides it; its menu lists the document's other drawings (name and page) to take one (its
/// layers and styles come too) or only inherit its layers and styles, the fade, Print and
/// Remove.
fn underlay_group(app: &mut WordApp, ui: &mut Ui) {
    let Some(under) = app.cad.as_ref().map(|e| e.drawing.underlay.clone()) else { return };
    let shown = under.as_ref().is_some_and(|u| u.show);
    crate::widgets::group(ui, "Underlay", None, app, |ui, app| {
        let action = match &under {
            Some(u) => crate::widgets::ButtonAction::new("ui.cadUnderlay", json!({"show": !u.show}), shown),
            None => crate::widgets::ButtonAction::new("ui.cadUnderlay", json!({}), false),
        };
        crate::widgets::big_split(
            ui,
            app,
            crate::widgets::BigSplit {
                icon: "cadUnderlay",
                label: "Underlay",
                tip: "Underlay: another drawing of the document under this one, faded and locked, to trace over (its objects snap)",
                action,
            },
            |ui, app| {
                ui.set_min_width(260.0);
                ui.label(egui::RichText::new(tl!("Underlay")).strong());
                // Listed when the menu is open, not every frame.
                let listed = app.run("cad.drawings", json!({})).ok().and_then(|v| v.as_array().cloned()).unwrap_or_default();
                let others: Vec<&serde_json::Value> = listed.iter().filter(|r| r["current"] != json!(true)).collect();
                if others.is_empty() {
                    ui.label(egui::RichText::new(tl!("No other drawing in the document")).weak());
                }
                let row = |r: &serde_json::Value| {
                    let name = r["name"].as_str().unwrap_or_default().to_string();
                    match r["page"].as_u64() {
                        Some(p) => format!("{name} · {} {p}", tl!("page")),
                        None => name,
                    }
                };
                for r in &others {
                    let on = r["underlay"] == json!(true);
                    if ui.selectable_label(on, row(r)).clicked() {
                        if let Err(e) = app.run("ui.cadUnderlay", json!({"source": r["index"]})) {
                            app.status(e);
                        }
                        ui.close();
                    }
                }
                if !others.is_empty() {
                    ui.separator();
                    ui.label(egui::RichText::new(tl!("Import styles and layers only")).strong());
                    for r in &others {
                        if ui.button(row(r)).clicked() {
                            if let Err(e) = app.run("ui.cadInherit", json!({"source": r["index"]})) {
                                app.status(e);
                            }
                            ui.close();
                        }
                    }
                }
                if let Some(u) = &under {
                    ui.separator();
                    let mut fade = u.fade;
                    let slider = ui.add(egui::Slider::new(&mut fade, 0.0..=0.95).text(tl!("Fade")));
                    if slider.drag_stopped() || (slider.changed() && !slider.dragged()) {
                        let _ = app.run("ui.cadUnderlay", json!({"fade": fade}));
                    }
                    let mut print = u.print;
                    if ui.checkbox(&mut print, tl!("Print with the drawing")).changed() {
                        let _ = app.run("ui.cadUnderlay", json!({"print": print}));
                    }
                    if ui.button(tl!("Remove Underlay")).clicked() {
                        let _ = app.run("ui.cadUnderlay", json!({"remove": true}));
                        ui.close();
                    }
                }
            },
        );
    });
}

/// The layer the ribbon's layer box shows: the current layer with nothing selected, the
/// selection's layer when all of it is on one, blank when it spans several.
pub(super) fn layer_shown(ed: &CadEditor) -> String {
    let mut layers = ed.selection.iter().filter_map(|&i| ed.drawing.entities.get(i)).map(|e| e.layer.as_str());
    match layers.next() {
        None => ed.current_layer.clone(),
        Some(first) if layers.all(|l| l == first) => first.to_string(),
        Some(_) => String::new(),
    }
}

/// Layers: the Layer Manager, Properties, Student Preview, the current layer.
fn layers_group(app: &mut WordApp, ui: &mut Ui) {
    use crate::widgets::{big_checked, group};
    let (panel, manager, student, layers, current) = app
        .cad
        .as_ref()
        .map(|e| (e.panel, e.layers_panel, e.student_preview, e.drawing.layers.iter().map(|l| l.name.clone()).collect::<Vec<_>>(), layer_shown(e)))
        .unwrap_or_default();
    let selected = app.cad.as_ref().is_some_and(|e| !e.selection.is_empty());
    let tool = tool_of(app);
    group(ui, "Layers", None, app, |ui, app| {
        // Match Properties, large, beside the Layer Manager: both are about how objects look.
        big_checked(ui, app, "cadMatch", "Match", "ui.cadTool", json!({"tool": "matchProp"}), tool == Tool::MatchProp)
            .on_hover_text(tl!("Match Properties: the source, then the objects that take its look"));
        big_checked(ui, app, "cadLayers", "Layer\nManager", "ui.cadToggle", json!({"what": "layers"}), manager);
        big_checked(ui, app, "properties", "Properties", "ui.cadToggle", json!({"what": "props"}), panel);
        big_checked(ui, app, "studentPreview", "Student\nPreview", "ui.cadToggle", json!({"what": "student"}), student)
            .on_hover_text(tl!("Student Preview: hide solution-only layers and objects as on the student copy"));
        ui.vertical(|ui| {
            // Nothing selected: the current layer, which a pick changes. A selection: its layer
            // (blank when it spans several), and a pick moves every selected object to it.
            ui.label(if selected { tl!("Layer") } else { tl!("Current layer") });
            let mut pick = None;
            craft_ui::ComboBox::from_id_salt("cad_current_layer").selected_text(&current).width(120.0).show_ui(ui, |ui| {
                for name in &layers {
                    if ui.selectable_label(*name == current, name).clicked() {
                        pick = Some(name.clone());
                    }
                }
            });
            if let Some(name) = pick {
                let _ = app.run(if selected { "ui.cadLayer" } else { "ui.cadCurrentLayer" }, json!({"layer": name}));
            }
        });
    });
}

/// Dimensions and texts.
fn annotate_tab(app: &mut WordApp, ui: &mut Ui) {
    use crate::widgets::{big_checked, group, small};
    let tool = tool_of(app);
    let t = |name: &str| json!({"tool": name});
    group(ui, "Dimensions", None, app, |ui, app| {
        big_checked(ui, app, "cadDim", "Aligned", "ui.cadTool", t("dimAligned"), tool == Tool::Dim(Orient::Aligned));
        stack(ui, &mut |ui| {
            small(
                ui,
                app,
                "cadDimH",
                Some("Horizontal"),
                "Horizontal dimension",
                crate::widgets::ButtonAction::new("ui.cadTool", t("dimHorizontal"), tool == Tool::Dim(Orient::Horizontal)),
            );
            small(
                ui,
                app,
                "cadDimV",
                Some("Vertical"),
                "Vertical dimension",
                crate::widgets::ButtonAction::new("ui.cadTool", t("dimVertical"), tool == Tool::Dim(Orient::Vertical)),
            );
            small(
                ui,
                app,
                "cadArc",
                Some("Angular"),
                "Angular dimension: the vertex, a point on each side, where the arc goes",
                crate::widgets::ButtonAction::new("ui.cadTool", t("dimAngular"), tool == Tool::DimAngle),
            );
        });
        stack(ui, &mut |ui| {
            small(
                ui,
                app,
                "cadDimCont",
                Some("Continue"),
                "Continue: dimensions in a chain, each from the last one's end, on its line",
                crate::widgets::ButtonAction::new("ui.cadTool", t("dimContinue"), tool == Tool::DimContinue),
            );
            small(
                ui,
                app,
                "cadDimBase",
                Some("Baseline"),
                "Baseline: dimensions from the same first point, each a row further out",
                crate::widgets::ButtonAction::new("ui.cadTool", t("dimBaseline"), tool == Tool::DimBaseline),
            );
            small(
                ui,
                app,
                "cadLevel",
                Some("Level"),
                "Level mark: the elevation of a point above the datum (±0.00), in metres",
                crate::widgets::ButtonAction::new("ui.cadTool", t("level"), tool == Tool::Level),
            );
        });
        small(
            ui,
            app,
            "cadFlip",
            Some("Flip"),
            "Flip the selected dimensions: the line to the other side, the other side of an angle, a level mark under its level",
            crate::widgets::ButtonAction::new("ui.cadFlip", json!({}), false),
        );
    });
    constraints::group(app, ui);
    crate::cad_style_dialog::styles_group(app, ui);
    units_group(app, ui);
    group(ui, "Hatch", None, app, |ui, app| {
        big_checked(ui, app, "cadHatch", "Hatch", "ui.cadTool", t("hatch"), tool == Tool::Hatch);
        big_checked(ui, app, "cadStrip", "Hatched\nStrip", "ui.cadTool", t("strip"), tool == Tool::Strip);
        big_checked(ui, app, "cadSlope", "Slope\nTicks", "ui.cadTool", t("slope"), tool == Tool::Slope);
        small(
            ui,
            app,
            "cadStripFlip",
            Some("Flip Side"),
            "Flip the selected hatched strips and slope ticks to the other side of their line",
            crate::widgets::ButtonAction::new("ui.cadFlip", json!({"strips": true}), false),
        );
    });
    group(ui, "Text", None, app, |ui, app| {
        big_checked(ui, app, "cadText", "Text", "ui.cadTool", t("text"), tool == Tool::Text);
    });
    layers_group(app, ui);
}

/// The unit every length is shown and typed in (the drawing's own unit, millimetres, is an
/// internal convention the user never sees).
fn units_group(app: &mut WordApp, ui: &mut Ui) {
    use crate::widgets::group;
    let Some(input) = app.cad.as_ref().map(|e| strix_cad::Units::of(&e.drawing).input) else { return };
    group(ui, "Units", None, app, |ui, app| {
        field_grid(ui, "cad_units", |ui| {
            ui.label(tl!("Input unit")).on_hover_text(tl!("The unit lengths are shown and typed in"));
            craft_ui::ComboBox::from_id_salt("cad_input_unit_ribbon").selected_text(input.symbol()).width(FIELD_W).show_ui(ui, |ui| {
                for u in [strix_cad::Unit::Mm, strix_cad::Unit::Cm, strix_cad::Unit::M] {
                    if ui.selectable_label(input == u, u.symbol()).clicked() {
                        let _ = app.run("ui.cadInputUnit", json!({"unit": u.symbol()}));
                    }
                }
            });
            ui.end_row();
        });
    });
}

/// The picture in the document: its frame and padding.
/// The scale and maximum size of drawing `d` in a ribbon group: the scale list offers Fitted to
/// Frame (with a maximum size) and the standard scales at which `drawn` (the drawing with its
/// sizes worked out) fits; the maximum size, on or off, its width and height. `command` applies a
/// change (`cad.scale` in the document, `ui.cadScale` in the editor; the same params).
pub(crate) fn scale_fields(ui: &mut Ui, app: &mut WordApp, id: &str, (d, drawn): (&Drawing, &Drawing), space: Option<strix_cad::Fit>, command: &str) {
    let fitted = d.fit.is_some_and(|f| !f.fixed);
    field_grid(ui, &format!("{id}_scale_grid"), |ui| {
        let scale_label = ui.label(tl!("Scale"));
        // A scale typed (1:75, 2:1, 75), or one of the list: Fitted to Frame and the standard
        // scales at which the drawing fits.
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            let shown = strix_cad::scale_text(d.scale);
            let field = ui
                .scope(|ui| {
                    ui.set_width(FIELD_W);
                    crate::a11y_pane::draft_box(ui, (id, "scale_typed", shown.as_str()), scale_label.id, &shown, true, false)
                })
                .inner;
            if let Some(typed) = field {
                if strix_cad::parse_scale(&typed).is_some() {
                    if let Err(e) = app.run(command, json!({"scale": typed.trim()})) {
                        app.status(e);
                    }
                } else if typed.trim() != shown {
                    app.status(tl!("Type a scale such as 1:75 or 2:1"));
                }
            }
            let tip = if fitted { tl!("Fitted to frame") } else { tl!("Type a scale such as 1:75 or 2:1, or pick one") };
            craft_ui::ComboBox::from_id_salt(format!("{id}_scale"))
                .selected_text("")
                .width(18.0)
                .show_ui(ui, |ui| {
                    if d.fit.is_some() && ui.selectable_label(fitted, tl!("Fitted to Frame")).clicked() {
                        let _ = app.run(command, json!({"auto": true}));
                    }
                    // Only the scales at which the drawing fits its maximum size (all without one).
                    let mut probe = drawn.clone();
                    probe.fit = d.fit;
                    for n in probe.fitting_scales(None) {
                        if ui.selectable_label(!fitted && d.scale == n, strix_cad::scale_text(n)).clicked() {
                            let _ = app.run(command, json!({"scale": n}));
                        }
                    }
                })
                .response
                .on_hover_text(tip);
        });
        ui.end_row();
        ui.label(tl!("Maximum size"));
        let mut on = d.fit.is_some();
        if ui
            .checkbox(&mut on, "")
            .on_hover_text(tl!("Limit the drawing's size on paper (from the page's text area): the scales offered are those at which it fits"))
            .changed()
        {
            let _ = app.run(command, json!({"max": on}));
        }
        ui.end_row();
    });
    // The maximum size, mm (0: that side free), in a column of its own: the ribbon has room for
    // three rows; applied once set.
    field_grid(ui, &format!("{id}_max_grid"), |ui| {
        let fit = d.fit.unwrap_or_default();
        for (label, key, now) in [("Width", "width", fit.width), ("Height", "height", fit.height)] {
            ui.label(tl!(label));
            let set = ui
                .add_enabled_ui(d.fit.is_some(), |ui| {
                    crate::widgets::value_field(ui, (id, key), vec2(FIELD_W + 32.0, 18.0), now, |d| {
                        d.range(0.0..=5000.0).speed(1.0).max_decimals(1).suffix(" mm")
                    })
                })
                .inner;
            if let Some(v) = set {
                let mut space = json!({"width": fit.width, "height": fit.height});
                space[key] = json!(v);
                let _ = app.run(command, json!({"max": space}));
            }
            ui.end_row();
        }
    });
    // The space where the drawing sits: a guide (the drawing may be larger); Fit Here makes it
    // the maximum size and fits the scale to it.
    if let Some(here) = space {
        ui.vertical(|ui| {
            ui.label(tl!("Space here")).on_hover_text(tl!(
                "Where the drawing sits: its column's width, and the height down to the page's bottom margin. A guide, not a limit."
            ));
            ui.label(egui::RichText::new(format!("{:.0} × {:.0} mm", here.width, here.height)).weak());
            if ui.small_button(tl!("Fit Here")).on_hover_text(tl!("Make the space here the maximum size and fit the scale to it")).clicked() {
                let _ = app.run(command, json!({"max": {"width": here.width, "height": here.height}}));
                let _ = app.run(command, json!({"auto": true}));
            }
        });
    }
}

fn output_tab(app: &mut WordApp, ui: &mut Ui) {
    use crate::widgets::{big_checked, group};
    let Some((frame, padding)) = app.cad.as_ref().map(|e| (e.frame, e.drawing.padding)) else { return };
    if let Some(d) = app.cad.as_ref().map(|e| e.drawing.clone()) {
        let space = app.cad.as_ref().and_then(|e| e.space);
        group(ui, "Scale", None, app, |ui, app| scale_fields(ui, app, "cad_output", (&d, &d), space, "ui.cadScale"));
    }
    group(ui, "Picture", None, app, |ui, app| {
        big_checked(ui, app, "cadFrame", "Frame", "ui.cadToggle", json!({"what": "frame"}), frame);
        field_grid(ui, "cad_output_grid", |ui| {
            ui.label(tl!("Padding"));
            if let Some(v) = crate::widgets::value_field(ui, "cad_padding", vec2(FIELD_W, 18.0), padding.top, |d| {
                d.range(0.0..=strix_cad::MAX_PADDING).speed(0.1).max_decimals(2).suffix(" mm")
            }) {
                let _ = app.run("ui.cadPadding", json!({"value": v}));
            }
            ui.end_row();
        });
    });
}
