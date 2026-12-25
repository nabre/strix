//! The CAD drawing editor (docs/cad.md, stage 3): double-clicking a CAD drawing, or Math ›
//! Drawing › Edit Drawing, replaces the page with the drawing's sheet and brings up the CAD
//! Drawing tab. AutoCAD-style: a command line (typed points `x,y`, `@dx,dy`, `@d<a`, a distance
//! towards the pointer), snaps to ends, midpoints and centres, Ortho (F8), a grid; Line chains,
//! Polyline (`c` closes), Rectangle, Circle, Arc, Point, Text, Dimensions; Select (click, Shift,
//! window left to right, crossing right to left), Move, Copy, Delete. Wheel zooms around the
//! pointer, the middle button or Shift+drag pans; Esc cancels the step, then the command.
//!
//! Every finished operation is one `cad.set` (an undo step of its own); the document recalculates
//! and redraws, and the editor reads the drawing back. Coordinates written as expressions of the
//! calculations stay linked when moved (`L` → `L + 0.5`).

use std::sync::Arc;

use egui::{Align2, Color32, FontId, Pos2, Rect, Sense, Shape, Stroke, Ui, pos2, vec2};
use serde_json::json;
use strix_cad::{
    Anchor, Dash, Drawing, Entity, Focus, Grip, Kind, Num, Order, Orient, P, Prim, Pt, Rendered, SelectOption, SnapKind, Snaps, StrokeEdit, kernel,
    parse_point_in,
};
use wordcraft_doc::InlineObject;

use crate::WordApp;
use crate::cad_dim_parts;

mod blocks;
mod commands;
pub(crate) mod constraints;
mod feed;
mod input;
mod menu;
mod paint;
mod ribbon;
mod series;
#[cfg(test)]
mod tests;
mod tool;

pub use commands::command;
use commands::{SNAP_KINDS, delete_selection, only, reorder};
use feed::{
    add_text, arc_of, circle_of, close_polyline, feed, finish, immediate, picked_path, placed_angle, placed_dim, takes_size, tangent_line,
    typed_counts, typed_value,
};
use input::{grip_input, key_input, pointer_point, right_click, run_typed, select_input, status_line};
use menu::{Act, apply, menu};
use paint::{
    GRIP_HIT, View, clipped_dashes, grid_step, measure_texts, paint_candidate, paint_cursor, paint_dim_parts, paint_grips, paint_pick_preview,
    paint_previews, paint_selection, paint_sheet, paper_to_drawing, picked_dim, pt, rgb, shown_grips, snap_name, with,
};
use ribbon::stack;
pub(crate) use ribbon::{FIELD_W, field_grid, scale_fields};
pub use ribbon::{TABS, ribbon};
pub(crate) use tool::SHEET;
pub use tool::{ArcMode, CircleMode, Tool};

/// The editor's state while a drawing is open.
pub struct CadEditor {
    /// The drawing's place in the document.
    pos: wordcraft_doc::Pos,
    /// The source it was read from: a change (undo, recalculation) is read back.
    source: Option<Arc<str>>,
    pub(crate) drawing: Drawing,
    rendered: Rendered,
    /// The calculation parameters defined where the drawing sits (for annotations).
    pub names: Vec<String>,
    pub tool: Tool,
    points: Vec<Pt>,
    pub selection: Vec<usize>,
    pub snap: bool,
    /// Which object snaps are on.
    pub snaps: Snaps,
    pub ortho: bool,
    pub grid: bool,
    /// Show the picture's frame, the area outside it shaded.
    pub frame: bool,
    /// Preview as on the student copy: solution-only layers and objects hidden.
    pub student_preview: bool,
    /// The grip taken (AutoCAD's hot grip): entity, grip, where it was. The next point (a click,
    /// a typed point, the end of a drag) takes it there.
    pub grip: Option<(usize, Grip, Pt)>,
    /// The hot grip is being dragged (released, it is placed).
    grip_drag: bool,
    command: String,
    pub(crate) message: String,
    /// The drawing point at the centre of the view, and screen points per drawing unit.
    center: Pt,
    zoom: f64,
    pub(crate) fitted: bool,
    /// The tab shown before the editor opened.
    pub prev_tab: Option<String>,
    /// The selection of the last command (`P`), and the steps of this one (`U`).
    pub(crate) previous: Vec<usize>,
    sel_steps: Vec<Vec<usize>>,
    /// Clicks remove from the selection (`R`; `A` adds again). Shift does the same per click.
    pub remove_mode: bool,
    /// A two-click window: its first corner.
    win: Option<Pt>,
    /// A fence or a polygon window in progress, with its vertices.
    poly: Option<(SelectOption, Vec<Pt>)>,
    /// A lasso being dragged (screen points).
    lasso: Vec<Pos2>,
    /// Overlapping objects under the pointer: which one a click takes (Shift+Space steps).
    cycle: usize,
    cycle_at: Option<Pos2>,
    /// The last click that picked an object: where, which, and whether it added it.
    last_click: Option<(Pos2, usize, bool)>,
    /// What the last selection step found ("3 found · 5 selected").
    found: String,
    /// Move or Copy started without a selection: clicks select, Enter confirms.
    pub picking: bool,
    /// An object snap for the next point only (`Some(None)`: no snap), from Shift+right-click.
    pub snap_once: Option<Option<SnapKind>>,
    /// The last drawing command (Enter at the idle prompt repeats it).
    pub last_tool: Option<Tool>,
    /// The way the last circle was started: the Circle button's top part starts it again.
    pub circle_mode: CircleMode,
    /// The way the last arc was started: the Arc button's top part starts it again.
    pub arc_mode: ArcMode,
    /// The paired buttons' last commands.
    pub picks: Picks,
    /// What the Properties pane works on.
    pub focus: Focus,
    /// The Properties pane is shown.
    pub panel: bool,
    /// The Layer Manager is shown (docked under the sheet).
    pub layers_panel: bool,
    /// The Properties pane, the Layer Manager float in their own windows (detached).
    pub panel_float: bool,
    pub layers_float: bool,
    /// The layer new objects go on.
    pub current_layer: String,
    /// The polyline vertex the Properties pane shows.
    pub(crate) vertex: usize,
    /// Where the context menu was opened (drawing point), and whether it is the point menu
    /// (Shift+right-click).
    menu_at: Option<Pt>,
    menu_point: bool,
    /// A field of the Properties pane has the keyboard: the editor's keys stay out of it.
    pub(crate) panel_typing: bool,
    /// A name typed in the Properties pane, given after the frame (`cad.name`).
    pub(crate) rename: Option<String>,
    /// The distance Offset uses (drawing units; a number typed changes it).
    pub offset_dist: f64,
    /// Fillet's radius and Chamfer's distance (drawing units; a number typed changes them).
    pub fillet_radius: f64,
    pub chamfer_dist: f64,
    /// The arrays' counts: columns and rows, items round.
    pub array_cols: usize,
    pub array_rows: usize,
    pub array_count: usize,
    /// How a rectangular array is spaced between its base and end points, and the spacing
    /// (drawing units; 0: not given yet).
    pub array_spacing: strix_cad::Spacing,
    pub array_pitch: f64,
    /// The linear dimension Continue and Baseline go on from (None: still to be picked), and
    /// whether from its first point (else its second).
    pub(crate) chain_base: Option<usize>,
    pub(crate) chain_first: bool,
    /// The style window open (Dimension, Level or Text Style).
    pub(crate) style_dialog: Option<crate::cad_style_dialog::StyleDialog>,
    /// The block window open and the block point waited for (`blocks`).
    pub(crate) block: blocks::BlockState,
    /// The space where the drawing sits (its column's width, down to the page's bottom), mm:
    /// a guide on the sheet and in the scale fields, not a limit.
    pub(crate) space: Option<strix_cad::Fit>,
    /// The underlay as shown (in this drawing's unit and scale, moved, faded, locked) and its
    /// rendering: drawn under the sheet's drawing and snapped to, never picked.
    pub(crate) underlay: Option<(Drawing, Rendered)>,
    /// The constraint tools' picks, the selected constraint, the symbols (`constraints`).
    pub(crate) constraint: constraints::State,
}

/// The second command of each paired button last chosen (Tangent Line, Extend, Chamfer, Polar
/// array): the button's main part starts it again.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Picks {
    pub line_tan: bool,
    /// Polyline on the Line button (it beats Tangent Line when on).
    pub polyline: bool,
    pub extend: bool,
    pub chamfer: bool,
    pub polar: bool,
    /// Join (else Explode) on the Explode/Join button.
    pub join: bool,
}

impl Picks {
    /// Remembers `tool` when it is one of a pair.
    fn note(&mut self, tool: Tool) {
        match tool {
            Tool::Line | Tool::LineTan => {
                self.line_tan = tool == Tool::LineTan;
                self.polyline = false;
            }
            Tool::Polyline => self.polyline = true,
            Tool::Trim | Tool::Extend => self.extend = tool == Tool::Extend,
            Tool::Fillet | Tool::Chamfer => self.chamfer = tool == Tool::Chamfer,
            Tool::ArrayRect | Tool::ArrayPolar => self.polar = tool == Tool::ArrayPolar,
            Tool::Explode | Tool::Join => self.join = tool == Tool::Join,
            _ => {}
        }
    }
}

/// The editor's settings that outlive a drawing: kept by the app, and saved with its settings
/// (`ui.json`), so the next drawing opens as the last one was left, after a restart too.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct CadSettings {
    pub snap: bool,
    pub snaps: Snaps,
    pub ortho: bool,
    pub grid: bool,
    pub frame: bool,
    pub panel: bool,
    pub layers_panel: bool,
    pub panel_float: bool,
    pub layers_float: bool,
    pub offset_dist: f64,
    pub fillet_radius: f64,
    pub chamfer_dist: f64,
    pub array_cols: usize,
    pub array_rows: usize,
    pub array_count: usize,
    pub array_spacing: strix_cad::Spacing,
    pub array_pitch: f64,
    /// The Circle button's way (the last one chosen).
    pub circle_mode: CircleMode,
    /// The Arc button's way (the last one chosen).
    pub arc_mode: ArcMode,
    /// The paired buttons' commands (the last ones chosen).
    pub picks: Picks,
}

impl CadSettings {
    /// Within what the editor accepts when they are typed: settings read from a file may be
    /// anything.
    pub fn sanitized(self) -> CadSettings {
        let d = CadSettings::default();
        let size = |v: f64, lo: f64, fallback: f64| if v.is_finite() && v >= lo && v <= strix_cad::MAX_COORD { v } else { fallback };
        let count = |v: usize, lo: usize, fallback: usize| if (lo..=strix_cad::MAX_ARRAY).contains(&v) { v } else { fallback };
        CadSettings {
            offset_dist: if self.offset_dist > 0.0 { size(self.offset_dist, 0.0, d.offset_dist) } else { d.offset_dist },
            fillet_radius: size(self.fillet_radius, 0.0, d.fillet_radius),
            chamfer_dist: size(self.chamfer_dist, 0.0, d.chamfer_dist),
            array_cols: count(self.array_cols, 1, d.array_cols),
            array_rows: count(self.array_rows, 1, d.array_rows),
            array_count: count(self.array_count, 2, d.array_count),
            array_pitch: size(self.array_pitch, 0.0, d.array_pitch),
            ..self
        }
    }
}

/// Reads the saved CAD settings leniently: junk (a newer or hand-edited `ui.json`) is the
/// defaults, never settings that cannot be read.
pub fn lenient_settings<'de, D: serde::Deserializer<'de>>(d: D) -> Result<CadSettings, D::Error> {
    let v = <serde_json::Value as serde::Deserialize>::deserialize(d)?;
    Ok(serde_json::from_value::<CadSettings>(v).unwrap_or_default().sanitized())
}

impl Default for CadSettings {
    fn default() -> Self {
        CadSettings {
            snap: true,
            snaps: Snaps::default(),
            ortho: false,
            // Off until turned on (the owner's choice): a saved setting still wins.
            grid: false,
            frame: true,
            panel: true,
            layers_panel: false,
            panel_float: false,
            layers_float: false,
            offset_dist: 10.0,
            fillet_radius: 0.0,
            chamfer_dist: 0.0,
            array_cols: 3,
            array_rows: 2,
            array_count: 6,
            array_spacing: strix_cad::Spacing::Fit,
            array_pitch: 0.0,
            circle_mode: CircleMode::Radius,
            arc_mode: ArcMode::default(),
            picks: Picks::default(),
        }
    }
}

impl CadEditor {
    pub(crate) fn settings(&self) -> CadSettings {
        CadSettings {
            snap: self.snap,
            snaps: self.snaps,
            ortho: self.ortho,
            grid: self.grid,
            frame: self.frame,
            panel: self.panel,
            layers_panel: self.layers_panel,
            panel_float: self.panel_float,
            layers_float: self.layers_float,
            offset_dist: self.offset_dist,
            fillet_radius: self.fillet_radius,
            chamfer_dist: self.chamfer_dist,
            array_cols: self.array_cols,
            array_rows: self.array_rows,
            array_count: self.array_count,
            array_spacing: self.array_spacing,
            array_pitch: self.array_pitch,
            circle_mode: self.circle_mode,
            arc_mode: self.arc_mode,
            picks: self.picks,
        }
    }
}

/// Opens the selected CAD drawing in the editor.
pub fn open(app: &mut WordApp) -> Result<(), String> {
    // One editor in place of the page at a time.
    if app.structure_edit.is_some() {
        return Err("close the structure editor first".into());
    }
    let kept = app.cad_settings;
    let (pos, drawing, rendered, names) = wordcraft_engine::cmd::cad::edited(&app.session).ok_or("select a CAD drawing first")?;
    let source = current_source(app, &pos);
    let space = wordcraft_engine::cmd::cad::space_here(&mut app.session);
    app.cad = Some(CadEditor {
        pos,
        source,
        drawing,
        rendered,
        names,
        tool: Tool::Select,
        points: Vec::new(),
        selection: Vec::new(),
        snap: kept.snap,
        snaps: kept.snaps,
        ortho: kept.ortho,
        grid: kept.grid,
        frame: kept.frame,
        student_preview: false,
        grip: None,
        grip_drag: false,
        command: String::new(),
        message: String::new(),
        center: Pt::default(),
        zoom: 1.0,
        fitted: false,
        prev_tab: None,
        previous: Vec::new(),
        sel_steps: Vec::new(),
        remove_mode: false,
        win: None,
        poly: None,
        lasso: Vec::new(),
        cycle: 0,
        cycle_at: None,
        last_click: None,
        found: String::new(),
        picking: false,
        snap_once: None,
        last_tool: None,
        circle_mode: kept.circle_mode,
        arc_mode: kept.arc_mode,
        picks: kept.picks,
        focus: Focus::default(),
        panel: kept.panel,
        layers_panel: kept.layers_panel,
        panel_float: kept.panel_float,
        layers_float: kept.layers_float,
        offset_dist: kept.offset_dist,
        fillet_radius: kept.fillet_radius,
        chamfer_dist: kept.chamfer_dist,
        array_cols: kept.array_cols,
        array_rows: kept.array_rows,
        array_count: kept.array_count,
        array_spacing: kept.array_spacing,
        array_pitch: kept.array_pitch,
        current_layer: "0".into(),
        vertex: 0,
        menu_at: None,
        menu_point: false,
        panel_typing: false,
        rename: None,
        chain_base: None,
        chain_first: false,
        style_dialog: None,
        block: blocks::BlockState::default(),
        space,
        underlay: None,
        constraint: constraints::State::default(),
    });
    // Drawings are drawn in millimetres: `cad::edited` gives one in centimetres or metres converted
    // (its real size, dimension texts and expressions kept); the document takes it with the first
    // change, so opening and closing a drawing changes nothing.
    refresh_underlay(app);
    Ok(())
}

/// The CAD source of the graphic at `pos`, if it is still one.
fn current_source(app: &WordApp, pos: &wordcraft_doc::Pos) -> Option<Arc<str>> {
    match app.session.doc.para_at(pos).and_then(|p| p.object_at(pos.off)) {
        Some(InlineObject::Graphic { graphic, .. }) if graphic.kind == wordcraft_doc::graphic::GraphicKind::Cad => graphic.cad.clone(),
        _ => None,
    }
}

/// Selects the drawing in the document (the `cad.*` commands act on the selection).
fn select_drawing(app: &mut WordApp, pos: &wordcraft_doc::Pos) {
    let end = wordcraft_doc::Pos { off: pos.off + wordcraft_doc::para::OBJ.len_utf8(), ..pos.clone() };
    app.session.sel = wordcraft_engine::Selection { anchor: pos.clone(), focus: end };
}

/// Reads the drawing back after the document changed (an edit, Undo, a recalculation).
fn reload(app: &mut WordApp) {
    let Some(pos) = app.cad.as_ref().map(|e| e.pos.clone()) else { return };
    let source = current_source(app, &pos);
    if source.is_none() {
        // The drawing is gone (undone or deleted): the editor closes.
        close(app);
        return;
    }
    select_drawing(app, &pos);
    if let Some((_, d, r, names)) = wordcraft_engine::cmd::cad::edited(&app.session)
        && let Some(ed) = app.cad.as_mut()
    {
        constraints::sync_source(ed, source);
        ed.drawing = d;
        ed.rendered = r;
        ed.names = names;
        let n = ed.drawing.entities.len();
        ed.selection.retain(|&i| i < n);
        ed.previous.retain(|&i| i < n);
        ed.sel_steps.clear();
        if !ed.drawing.layers.iter().any(|l| l.name == ed.current_layer) {
            ed.current_layer = "0".into();
        }
        // A hot grip and a block waiting for its base point name objects by index: after a
        // change they may be other objects (a deletion, an undo), so they do not go on.
        ed.grip = None;
        ed.grip_drag = false;
        if matches!(ed.block.pick, Some(blocks::Pending::Create { .. })) {
            ed.block.pick = None;
        }
    }
    refresh_underlay(app);
}

/// Works the underlay out again from its source as it is now: none when the drawing has none or
/// it is hidden; a source gone or unreadable shows nothing and says so on the status bar.
fn refresh_underlay(app: &mut WordApp) {
    let Some(d) = app.cad.as_ref().map(|e| e.drawing.clone()) else { return };
    let (view, error) = match wordcraft_engine::cmd::cad::underlay_view(&app.session, &d) {
        Ok(v) => (v.map(|v| (v.render(None), v)).map(|(r, v)| (v, r)), None),
        Err(e) => (None, Some(e)),
    };
    if let Some(ed) = app.cad.as_mut() {
        ed.underlay = view;
    }
    if let Some(e) = error {
        app.status(tl!(&e).to_string());
    }
}

/// Stores the drawing in the document (one undo step) and reads it back.
fn commit(app: &mut WordApp, drawing: &Drawing) {
    let Some(pos) = app.cad.as_ref().map(|e| e.pos.clone()) else { return };
    select_drawing(app, &pos);
    let result = app.run("cad.set", json!({"drawing": drawing.to_json()}));
    if let (Err(e), Some(ed)) = (result, app.cad.as_mut()) {
        ed.message = e;
    }
    reload(app);
}

pub fn close(app: &mut WordApp) {
    if let Some(ed) = app.cad.take() {
        app.cad_settings = ed.settings();
        select_drawing(app, &ed.pos);
        if let Some(tab) = ed.prev_tab {
            app.ui.tab = tab;
        }
    }
}

impl CadEditor {
    /// A click picks objects: the selection prompt is up (no command, or a command asking for
    /// objects) and no point is being given.
    fn selecting(&self) -> bool {
        (self.tool == Tool::Select || self.picking) && self.points.is_empty() && self.grip.is_none() && self.block.pick.is_none()
    }

    /// Starts `tool`. With objects selected, Move and Copy take them (noun-verb); without, they
    /// ask for objects first.
    pub(crate) fn set_tool(&mut self, tool: Tool) {
        self.tool = tool;
        self.points.clear();
        self.message.clear();
        self.win = None;
        self.poly = None;
        self.lasso.clear();
        self.remove_mode = false;
        self.grip = None;
        // A block waiting for its point is given up with the tool it belonged to.
        self.block.pick = None;
        self.constraint.restart();
        self.picking = tool.takes_selection() && self.selection.is_empty();
        if matches!(tool, Tool::DimContinue | Tool::DimBaseline) {
            // From the one linear dimension selected, else from the one picked next (Enter: the
            // newest). Continue goes on from its second point, Baseline from its first.
            self.chain_base = match self.selection.as_slice() {
                [i] if matches!(self.drawing.entities.get(*i).map(|e| &e.kind), Some(Kind::Dim { .. })) => Some(*i),
                _ => None,
            };
            self.chain_first = tool == Tool::DimBaseline;
            if self.drawing.last_linear_dim().is_none() {
                self.message = "Draw a linear dimension first, or select the one to go on from".into();
            }
        }
        if let Tool::Circle(mode) = tool {
            self.circle_mode = mode;
        }
        if let Tool::Arc(mode) = tool {
            self.arc_mode = mode;
        }
        self.picks.note(tool);
        if tool != Tool::Select {
            self.last_tool = Some(tool);
            if !self.selection.is_empty() {
                self.previous = self.selection.clone();
            }
        }
    }

    /// Adds the objects to the selection (or removes them); a click never replaces it.
    fn pick_into(&mut self, ids: Vec<usize>, remove: bool) {
        // A group (an array) is one object: picking one of it picks it all.
        let ids = self.drawing.with_groups(&ids);
        let mut ok: Vec<usize> = ids.into_iter().filter(|&i| self.drawing.selectable(i)).collect();
        ok.sort_unstable();
        ok.dedup();
        let mut next = self.selection.clone();
        let mut changed = 0;
        for &i in &ok {
            match next.iter().position(|&s| s == i) {
                Some(at) if remove => {
                    next.remove(at);
                    changed += 1;
                }
                None if !remove => {
                    next.push(i);
                    changed += 1;
                }
                _ => {}
            }
        }
        let (n, total) = (ok.len(), next.len());
        self.found = if remove {
            format!("{n} {} · {changed} {} · {total} {}", tl!("found"), tl!("removed"), tl!("selected"))
        } else if changed < n {
            format!("{n} {} · {} {} · {total} {}", tl!("found"), n - changed, tl!("already selected"), tl!("selected"))
        } else {
            format!("{n} {} · {total} {}", tl!("found"), tl!("selected"))
        };
        if changed > 0 {
            self.step_to(next);
        }
    }

    /// A selection step (`U` undoes it).
    fn step_to(&mut self, next: Vec<usize>) {
        if self.sel_steps.len() >= 50 {
            self.sel_steps.remove(0);
        }
        self.sel_steps.push(std::mem::replace(&mut self.selection, next));
        self.grip = None;
    }

    /// Replaces the selection (the Properties pane's Only These): the old one becomes Previous.
    pub(crate) fn replace_selection(&mut self, next: Vec<usize>) {
        self.previous = std::mem::replace(&mut self.selection, next);
        self.focus = Focus::default();
        self.grip = None;
    }

    pub(crate) fn clear_selection(&mut self) {
        if !self.selection.is_empty() {
            self.step_to(Vec::new());
        }
        self.found.clear();
        self.focus = Focus::default();
    }

    /// A typed selection option.
    pub(crate) fn run_option(&mut self, opt: SelectOption) {
        self.message.clear();
        match opt {
            SelectOption::All => self.pick_into((0..self.drawing.entities.len()).collect(), false),
            SelectOption::Fence | SelectOption::WPolygon | SelectOption::CPolygon => {
                self.win = None;
                self.poly = Some((opt, Vec::new()));
            }
            SelectOption::Remove => self.remove_mode = true,
            SelectOption::Add => self.remove_mode = false,
            SelectOption::Previous => {
                let prev = self.previous.clone();
                if prev.is_empty() {
                    self.message = tl!("No previous selection").to_string();
                } else {
                    self.pick_into(prev, self.remove_mode);
                }
            }
            SelectOption::Undo => match self.sel_steps.pop() {
                Some(last) => {
                    self.selection = last;
                    self.found = format!("{} {}", self.selection.len(), tl!("selected"));
                }
                None => self.message = tl!("Nothing to undo in the selection").to_string(),
            },
        }
    }

    /// Closes the fence or polygon in progress and picks what it takes.
    fn finish_poly(&mut self, remove: bool) {
        let Some((mode, pts)) = self.poly.take() else { return };
        let fence = mode == SelectOption::Fence;
        if pts.len() < if fence { 2 } else { 3 } {
            self.message = tl!(if fence { "A fence needs at least two points" } else { "A polygon needs at least three points" }).to_string();
            return;
        }
        let ids = if fence { self.drawing.crossing_fence(&pts) } else { self.drawing.in_polygon(&pts, mode == SelectOption::CPolygon) };
        self.pick_into(ids, remove);
    }

    /// A click on objects at `raw` (screen `at`): adds the one under the pointer (the cycle's
    /// pick among overlapping ones); a second click in the same place swaps the one just added
    /// for the next one under it. False when nothing is there.
    fn click_select(&mut self, raw: Pt, at: Pos2, tol: f64, remove: bool) -> bool {
        let list = self.drawing.hits(raw, tol);
        let Some(&first) = list.first() else { return false };
        if let Some((pos, last, true)) = self.last_click
            && !remove
            && pos.distance(at) <= 4.0
            && list.len() > 1
            && let Some(k) = list.iter().position(|&x| x == last)
        {
            let next_k = (k + 1) % list.len();
            let i = list.get(next_k).copied().unwrap_or(first);
            let mut next = self.selection.clone();
            let (gone, took) = (self.drawing.with_groups(&[last]), self.drawing.with_groups(&[i]));
            next.retain(|s| !gone.contains(s));
            for j in took {
                if !next.contains(&j) {
                    next.push(j);
                }
            }
            self.step_to(next);
            self.found = format!("{} {} {} {} · {} {}", tl!("cycle:"), next_k + 1, tl!("of"), list.len(), self.selection.len(), tl!("selected"));
            self.last_click = Some((at, i, true));
            return true;
        }
        let i = list.get(self.cycle % list.len()).copied().unwrap_or(first);
        let added = !remove && !self.selection.contains(&i);
        self.pick_into(vec![i], remove);
        self.last_click = Some((at, i, added));
        true
    }

    /// Esc: the innermost step first (a polygon, a window, Remove mode, a grip, the points, the
    /// command), then the selection. Returns a polyline in progress, kept.
    fn escape(&mut self) -> Option<Drawing> {
        if self.poly.take().is_some() || self.win.take().is_some() || self.block.pick.take().is_some() || constraints::escape(self) {
            return None;
        }
        if self.remove_mode {
            self.remove_mode = false;
        } else if self.grip.is_some() {
            self.grip = None;
            self.grip_drag = false;
        } else if !self.points.is_empty() {
            let kept = finish(self);
            self.points.clear();
            return kept;
        } else if self.tool != Tool::Select {
            self.set_tool(Tool::Select);
        } else {
            self.clear_selection();
        }
        None
    }

    /// The prompt at the command line.
    fn prompt(&self) -> String {
        if let Some(p) = blocks::prompt(self).or_else(|| constraints::prompt(self)) {
            return p;
        }
        if let Some((mode, _)) = &self.poly {
            let what = match mode {
                SelectOption::Fence => tl!("Fence"),
                SelectOption::WPolygon => tl!("Window polygon"),
                _ => tl!("Crossing polygon"),
            };
            return format!("{what}: {}", tl!("click the vertices; Enter or right-click closes, Esc cancels"));
        }
        if self.win.is_some() {
            return tl!("Other corner of the window (to the right: whole objects; to the left: touched too)").to_string();
        }
        if self.grip.is_some() {
            return tl!("Grip: the new point (click, or type it; Esc puts it back)").to_string();
        }
        if self.picking || (self.tool == Tool::Select && self.points.is_empty()) {
            let name = match self.tool {
                Tool::Move => tl!("Move"),
                Tool::Copy => tl!("Copy"),
                _ => tl!("Select objects"),
            };
            let how = if self.remove_mode { tl!("(remove) click removes") } else { tl!("click adds, Shift+click removes") };
            let end = if self.picking { format!(" · {}", tl!("Enter confirms")) } else { String::new() };
            return format!(
                "{name}: {how}; {}{end} · {}",
                tl!("click on empty space for a window, drag for a lasso"),
                tl!("All · F fence · WP/CP polygon · R remove · A add · P previous · U undo · Shift+Space cycle")
            );
        }
        if self.tool == Tool::ArrayRect {
            return series::prompt(self);
        }
        if matches!(self.tool, Tool::DimContinue | Tool::DimBaseline) && self.chain_base.is_none() {
            let name = if self.tool == Tool::DimContinue { tl!("Continue") } else { tl!("Baseline") };
            return format!("{name}: {}", tl!("pick the dimension to go on from, near the end to start at (Enter: the last one)"));
        }
        tl!(self.tool.prompt(self.points.len())).to_string()
    }
}

impl CadEditor {
    /// Enter with nothing typed (or Space): closes a polygon, confirms the objects, ends the
    /// command (a polyline in progress is kept), or at the idle prompt repeats the last command.
    fn enter(&mut self) -> Option<Drawing> {
        if constraints::enter(self) {
            return None;
        }
        if self.poly.is_some() {
            self.finish_poly(self.remove_mode);
            return None;
        }
        if self.picking {
            if self.selection.is_empty() {
                self.set_tool(Tool::Select);
            } else {
                self.picking = false;
                self.previous = self.selection.clone();
                self.remove_mode = false;
            }
            return None;
        }
        if matches!(self.tool, Tool::DimContinue | Tool::DimBaseline) && self.chain_base.is_none() {
            // No dimension picked: go on from the newest.
            self.chain_base = self.drawing.last_linear_dim();
            if self.chain_base.is_none() {
                self.set_tool(Tool::Select);
            }
            return None;
        }
        if !self.points.is_empty() {
            let kept = finish(self);
            self.points.clear();
            return kept;
        }
        match (self.tool, self.last_tool) {
            (Tool::Select, Some(last)) => self.set_tool(last),
            (Tool::Select, None) => {}
            _ => self.set_tool(Tool::Select),
        }
        None
    }
}

/// The editor's sheet, Properties pane, status line and command line, in place of the page.
pub fn show(app: &mut WordApp, ui: &mut Ui) {
    // Undo, a recalculation or any other change to the drawing in the document: read it back.
    if let Some(ed) = app.cad.as_ref() {
        let now = current_source(app, &ed.pos);
        let same = match (&now, &ed.source) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            _ => false,
        };
        if !same {
            reload(app);
        }
    }
    let t = crate::theme::Tokens::get(ui.ctx());
    let mut finished: Option<Drawing> = None;
    let mut act: Option<Act> = None;
    let mut close_now = false;
    {
        // Units in drawing texts take the Unit style's colour, as on the page.
        let unit = wordcraft_engine::cmd::cad::unit_rgb(&app.session);
        let Some(ed) = app.cad.as_mut() else { return };
        let bottom = 58.0;
        let full = ui.available_rect_before_wrap();
        let panel_w = if ed.panel && !ed.panel_float { 300.0_f32.min(full.width() * 0.4) } else { 0.0 };
        // The Layer Manager takes a band under the sheet, above the command line (docked).
        let layers_h = if ed.layers_panel && !ed.layers_float { 220.0_f32.min(full.height() * 0.35) } else { 0.0 };
        let sheet = Rect::from_min_max(full.min, pos2(full.max.x - panel_w, (full.max.y - bottom - layers_h).max(full.min.y + 40.0)));
        let (resp, painter) = ui.allocate_painter(sheet.size(), Sense::click_and_drag());
        let rect = resp.rect;
        painter.rect_filled(rect, 0.0, SHEET);
        measure_texts(ed, &painter);
        // Fit the drawing on first show (and on Zoom Fit).
        if !ed.fitted {
            fit(ed, rect);
        }
        let menu_open = egui::Popup::is_any_open(ui.ctx());
        let input = ui.input(|i| (i.pointer.hover_pos(), i.smooth_scroll_delta.y, i.pointer.middle_down(), i.modifiers, i.pointer.delta()));
        let (hover, scroll, middle, mods, delta) = input;
        let hovering = hover.filter(|p| rect.contains(*p)).filter(|_| !menu_open);
        // Zoom about the pointer; pan with the middle button or Alt+drag.
        zoom_at(ed, rect, hovering, scroll);
        let panning = hovering.is_some() && (middle || (mods.alt && resp.dragged()));
        if panning {
            ed.center = ed.center.minus(Pt::new(f64::from(delta.x) / ed.zoom, -f64::from(delta.y) / ed.zoom));
        }
        let view = View { rect, center: ed.center, zoom: ed.zoom };
        paint_sheet(ed, &painter, view, rgb(unit));
        paint_selection(ed, &painter, view, t.accent);
        paint_dim_parts(ed, &painter, view, hovering.is_some());
        constraints::paint(ed, &painter, view, hovering, t.accent);
        let grips = shown_grips(ed, view);
        paint_grips(ed, &painter, &grips, hovering);
        let hover_grip = hovering
            .and_then(|h| grips.iter().filter(|g| g.3.distance(h) <= GRIP_HIT).min_by(|a, b| a.3.distance(h).total_cmp(&b.3.distance(h))).copied());
        // Overlapping objects: the cycle starts again once the pointer moves away.
        if let (Some(at), Some(h)) = (ed.cycle_at, hovering)
            && at.distance(h) > 4.0
        {
            ed.cycle = 0;
            ed.cycle_at = None;
        }
        let selecting = ed.selecting();
        // An object pick (Trim, Extend, Fillet…): the pointer as it is, like a selection.
        let free = selecting || ed.tool.picks_object();
        let removing = mods.shift || ed.remove_mode;
        let tol = 6.0 / ed.zoom;
        // The object a click would take, haloed (red when the click would remove it).
        let candidate =
            hovering.filter(|_| selecting && hover_grip.is_none() && ed.lasso.is_empty() && ed.win.is_none() && ed.poly.is_none()).and_then(|h| {
                let list = ed.drawing.hits(view.to_drawing(h), tol);
                list.get(ed.cycle % list.len().max(1)).copied()
            });
        if let Some(e) = candidate.and_then(|i| ed.drawing.entities.get(i)) {
            paint_candidate(ed, &painter, view, e, removing);
        }
        // The pointer: snapped (only when a point is asked for), then held level or plumb by Ortho.
        let mut cursor: Option<Pt> = None;
        // The point the next one is measured from: a hot grip's place, or the last point.
        let base = ed.grip.map(|g| g.2).or_else(|| ed.points.last().copied());
        if let Some(h) = hovering {
            let (snapped, p) = pointer_point(ed, view, h, free, base);
            cursor = Some(p);
            let s = view.to_screen(p);
            paint_pick_preview(ed, &painter, view, p, t.accent);
            paint_cursor(ed, &painter, s, selecting, candidate.is_some() || hover_grip.is_some(), snapped, t.accent);
            paint_previews(ed, &painter, view, (p, s, h), t.accent);
            blocks::paint_preview(ed, &painter, view, p, t.accent);
        }
        if hovering.is_some() && !panning {
            ui.ctx().set_cursor_icon(egui::CursorIcon::None);
        } else if panning {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
        }
        // Grips: a click takes one (hot), the next point places it; a drag from one places it
        // where it is released. Like AutoCAD and Allplan, the point snaps and follows Ortho.
        let (grip_click, grip_done) = grip_input(ed, &resp, mods.alt, hover_grip, cursor);
        if let Some(d) = grip_done {
            ed.snap_once = None;
            finished = Some(d);
        }
        // Selecting: a click adds (Shift removes), a click on empty space starts a two-click
        // window, a drag from empty space is a lasso, a fence or polygon takes clicked vertices.
        // A click on the sheet while a field of a pane has the keyboard only ends that edit (it is
        // passed over like a click that took a grip): the field stores its value as it loses the
        // keyboard, in the pane drawn below, and a click that also changed the selection would
        // have left it nothing to store the value in.
        let grip_click = grip_click || ed.panel_typing || constraints::click(ed, &resp, hover);
        if selecting && !grip_click && !ed.grip_drag && !mods.alt {
            select_input(ed, &resp, view, (hover, hover_grip), tol, removing);
        } else if resp.clicked_by(egui::PointerButton::Primary)
            && !grip_click
            && let Some(p) = cursor
        {
            finished = feed(ed, p, None);
            ed.snap_once = None;
        }
        // The right button: the context menu (with Shift while a point is asked for, the snap
        // menu); with a polygon in progress, it closes the polygon.
        let closed_poly = right_click(ed, &resp, view, hover, (mods.shift, selecting), tol, removing);
        if !closed_poly {
            resp.context_menu(|ui| {
                if let Some(a) = menu(ed, ui) {
                    act = Some(a);
                }
            });
        }

        // The Properties pane and the Layer Manager: docked beside and under the sheet, or
        // floating in their own windows; each closes with its X and detaches or docks again.
        if let Some(d) = docked_panes(ed, ui, &t, (sheet, full), layers_h) {
            finished = Some(d);
        }

        // Keys: not while a menu is open or a field of the pane has the keyboard. Esc cancels,
        // Enter or Space ends (or repeats), F8 Ortho, Delete removes the selection, Ctrl+A
        // selects all, Shift+Space steps through overlapping objects.
        // A style or block window open over the sheet has the keyboard: its fields keep the
        // focus, and Delete, Space and Enter typed in them are not the editor's.
        let window_open = ed.style_dialog.is_some() || ed.block.dialog.is_some();
        let keys_free = !menu_open && !ed.panel_typing && !window_open;
        let typing_text = ed.tool == Tool::Text && ed.points.len() == 1;
        let keys = key_input(ed, ui, view, (keys_free, typing_text), (hovering, tol));
        let enter = keys.enter;
        if let Some(a) = keys.act() {
            act = Some(a);
        }
        if keys.kept.is_some() {
            finished = keys.kept;
        }

        // Status and command line.
        if let Some(a) = status_line(ed, ui, cursor, base) {
            act = Some(a);
        }
        let field = ui.add(
            egui::TextEdit::singleline(&mut ed.command)
                .id_salt("cad_command_line")
                .hint_text(tl!("Type a point (x,y  @dx,dy  @d<a), a distance, a command (l, pl, rec, c, a, t, m, co), an option or press Enter"))
                .desired_width(f32::INFINITY),
        );
        if !field.has_focus() && hovering.is_some() && !ed.panel_typing && !window_open {
            field.request_focus();
        }
        if enter && finished.is_none() {
            let (done, wanted) = run_typed(ed, cursor, typing_text);
            finished = done;
            if wanted.is_some() {
                act = wanted;
            }
        }
        if ui.input(|i| i.key_pressed(egui::Key::Q) && i.modifiers.command) {
            close_now = true;
        }
        if finished.is_none() {
            finished = immediate(ed);
        }
    }
    if let Some(d) = finished {
        commit(app, &d);
    }
    if let Some(a) = act {
        apply(app, a);
    }
    constraints::after_frame(app);
    if let Some(name) = app.cad.as_mut().and_then(|e| e.rename.take())
        && let Err(e) = app.run("ui.cadName", json!({"name": name}))
        && let Some(ed) = app.cad.as_mut()
    {
        ed.message = e;
    }
    if close_now {
        close(app);
    }
    crate::cad_style_dialog::show(app, ui.ctx());
    blocks::show(app, ui.ctx());
}

/// The Properties pane and the Layer Manager: docked beside and under the `sheet` (in `full`),
/// or floating in their own windows. Returns the drawing an edit in them made.
fn docked_panes(ed: &mut CadEditor, ui: &mut Ui, t: &crate::theme::Tokens, (sheet, full): (Rect, Rect), layers_h: f32) -> Option<Drawing> {
    let mut changed = None;
    // Each pane shown says whether one of its fields has the keyboard: a pane that is hidden
    // (or was hidden with a field in use) must not keep the keys from the editor.
    ed.panel_typing = false;
    if ed.panel {
        let docked = Rect::from_min_max(pos2(sheet.max.x, full.min.y), pos2(full.max.x, sheet.max.y));
        if let Some(d) = pane(ed, ui, t, Pane::Properties, docked, vec2(300.0, 460.0)) {
            changed = Some(d);
        }
    }
    if ed.layers_panel {
        let docked = Rect::from_min_max(pos2(full.min.x, sheet.max.y), pos2(sheet.max.x, sheet.max.y + layers_h));
        if let Some(d) = pane(ed, ui, t, Pane::Layers, docked, vec2(720.0, 240.0)) {
            changed = Some(d);
        }
        // The status and command lines go under it.
        ui.add_space(layers_h);
    }
    changed
}

/// Fits the drawing in `rect` (on first show and on Zoom Fit), with the underlay when it prints
/// with the drawing (the picture the page shows).
fn fit(ed: &mut CadEditor, rect: Rect) {
    let shown = ed.drawing.with_printed_underlay(ed.rendered.clone());
    let k = if shown.scale > 0.0 { shown.scale } else { 1.0 };
    let (w, h) = (shown.size.0 / k, shown.size.1 / k);
    ed.center = paper_to_drawing(&shown, (shown.size.0 / 2.0, shown.size.1 / 2.0));
    ed.zoom = (f64::from(rect.width()) * 0.8 / w.max(1e-9)).min(f64::from(rect.height()) * 0.8 / h.max(1e-9)).clamp(1e-6, 1e9);
    ed.fitted = true;
}

/// Zooms about the pointer by the wheel's `scroll`.
fn zoom_at(ed: &mut CadEditor, rect: Rect, hovering: Option<Pos2>, scroll: f32) {
    if let Some(p) = hovering
        && scroll != 0.0
    {
        let before = View { rect, center: ed.center, zoom: ed.zoom }.to_drawing(p);
        ed.zoom = (ed.zoom * f64::from((scroll / 200.0).exp())).clamp(1e-6, 1e9);
        let after = View { rect, center: ed.center, zoom: ed.zoom }.to_drawing(p);
        ed.center = ed.center.plus(before.minus(after));
    }
}

/// The editor's two panes.
#[derive(Clone, Copy, PartialEq)]
enum Pane {
    Properties,
    Layers,
}

impl Pane {
    fn title(self) -> &'static str {
        match self {
            Pane::Properties => "Properties",
            Pane::Layers => "Layer Manager",
        }
    }

    /// Shown, floating.
    fn state(self, ed: &mut CadEditor) -> (&mut bool, &mut bool) {
        match self {
            Pane::Properties => (&mut ed.panel, &mut ed.panel_float),
            Pane::Layers => (&mut ed.layers_panel, &mut ed.layers_float),
        }
    }
}

/// Pane `which`, in `docked` or (detached) in a window of about `size`, under a header with its
/// title, Detach/Dock and Close. The drawing to store when something changed.
fn pane(ed: &mut CadEditor, ui: &mut egui::Ui, t: &crate::theme::Tokens, which: Pane, docked: Rect, size: egui::Vec2) -> Option<Drawing> {
    let body = |ed: &mut CadEditor, ui: &mut egui::Ui| -> Option<Drawing> {
        let floating = *which.state(ed).1;
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new(tl!(which.title())).strong().size(14.0));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if crate::widgets::icon_button(ui, "close", tl!("Close")).clicked() {
                    *which.state(ed).0 = false;
                }
                let (icon, tip) = if floating { ("pin", tl!("Dock")) } else { ("launcher", tl!("Detach: a window of its own")) };
                if crate::widgets::icon_button(ui, icon, tip).clicked() {
                    *which.state(ed).1 = !floating;
                }
            });
        });
        match which {
            Pane::Properties => crate::cad_panel::show(ed, ui),
            Pane::Layers => crate::cad_panel::layer_manager(ed, ui),
        }
    };
    if !*which.state(ed).1 {
        ui.painter().rect_filled(docked, 0.0, t.panel);
        let edge = if which == Pane::Properties { [docked.left_top(), docked.left_bottom()] } else { [docked.left_top(), docked.right_top()] };
        ui.painter().line_segment(edge, Stroke::new(1.0, t.border));
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(docked.shrink2(vec2(8.0, 6.0))));
        return body(ed, &mut child);
    }
    // Detached: a window that opens over the sheet's corner, moved by its background.
    let start =
        if which == Pane::Properties { docked.right_top() - vec2(size.x + 12.0, -12.0) } else { docked.left_top() + vec2(12.0, -size.y - 12.0) };
    egui::Window::new(which.title())
        .id(egui::Id::unique(if which == Pane::Properties { "cad_pane_properties" } else { "cad_pane_layers" }))
        .title_bar(false)
        .resizable(true)
        .default_size(size)
        .default_pos(start)
        .constrain(true)
        .show(ui.ctx(), |ui| body(ed, ui))
        .and_then(|r| r.inner)
        .flatten()
}
