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

/// How a circle is given (AutoCAD's Circle options).
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CircleMode {
    /// Centre, then the radius.
    Radius,
    /// Centre, then the diameter.
    Diameter,
    /// The two ends of a diameter.
    TwoPoints,
    /// Three points on it.
    ThreePoints,
    /// Touching two objects, with a radius.
    TanTanRadius,
    /// Touching three objects.
    TanTanTan,
}

impl CircleMode {
    /// Every way, in the order the Circle button's menu lists them.
    pub const ALL: [CircleMode; 6] =
        [CircleMode::Radius, CircleMode::Diameter, CircleMode::TwoPoints, CircleMode::ThreePoints, CircleMode::TanTanRadius, CircleMode::TanTanTan];

    /// Its `ui.cadTool` name ([`Tool::parse`] reads it back).
    pub fn tool_param(self) -> &'static str {
        match self {
            CircleMode::Radius => "circle",
            CircleMode::Diameter => "circleDiameter",
            CircleMode::TwoPoints => "circle2p",
            CircleMode::ThreePoints => "circle3p",
            CircleMode::TanTanRadius => "circleTtr",
            CircleMode::TanTanTan => "circleTtt",
        }
    }

    /// Its name in the Circle menu.
    fn label(self) -> &'static str {
        match self {
            CircleMode::Radius => "Centre, Radius",
            CircleMode::Diameter => "Centre, Diameter",
            CircleMode::TwoPoints => "2 Points",
            CircleMode::ThreePoints => "3 Points",
            CircleMode::TanTanRadius => "Tan, Tan, Radius",
            CircleMode::TanTanTan => "Tan, Tan, Tan",
        }
    }

    /// What the Circle button's top part does in this way (its tooltip).
    fn tip(self) -> &'static str {
        match self {
            CircleMode::Radius => "Circle: centre, then the radius",
            CircleMode::Diameter => "Circle: centre, then the diameter",
            CircleMode::TwoPoints => "Circle: the two ends of a diameter",
            CircleMode::ThreePoints => "Circle: three points on it",
            CircleMode::TanTanRadius => "Circle: touching two objects, with a radius",
            CircleMode::TanTanTan => "Circle: touching three objects",
        }
    }

    /// Its icon (`icons.rs`).
    fn icon(self) -> &'static str {
        match self {
            CircleMode::Radius => "cadCircle",
            CircleMode::Diameter => "cadCircleD",
            CircleMode::TwoPoints => "cadCircle2P",
            CircleMode::ThreePoints => "cadCircle3P",
            CircleMode::TanTanRadius => "cadCircleTTR",
            CircleMode::TanTanTan => "cadCircleTTT",
        }
    }
}

/// How an arc is drawn (the Arc button's ways). Arcs run counter-clockwise from their start.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ArcMode {
    /// Its centre, its start, a point in the direction of its end.
    #[default]
    CentreStartEnd,
    /// Its start, a point it passes through, its end.
    ThreePoints,
    /// Its start, its centre, a point in the direction of its end.
    StartCentreEnd,
    /// Its start, its end, then the radius (a point that far from the end, or a number).
    StartEndRadius,
}

impl ArcMode {
    /// Every way, in the order the Arc button's menu lists them.
    pub const ALL: [ArcMode; 4] = [ArcMode::ThreePoints, ArcMode::CentreStartEnd, ArcMode::StartCentreEnd, ArcMode::StartEndRadius];

    /// Its `ui.cadTool` name ([`Tool::parse`] reads it back).
    pub fn tool_param(self) -> &'static str {
        match self {
            ArcMode::CentreStartEnd => "arc",
            ArcMode::ThreePoints => "arc3p",
            ArcMode::StartCentreEnd => "arcSce",
            ArcMode::StartEndRadius => "arcSer",
        }
    }

    /// Its name in the Arc menu.
    fn label(self) -> &'static str {
        match self {
            ArcMode::CentreStartEnd => "Centre, Start, End",
            ArcMode::ThreePoints => "3 Points",
            ArcMode::StartCentreEnd => "Start, Centre, End",
            ArcMode::StartEndRadius => "Start, End, Radius",
        }
    }

    /// What the Arc button's top part does in this way (its tooltip).
    fn tip(self) -> &'static str {
        match self {
            ArcMode::CentreStartEnd => "Arc: centre, start, end (counter-clockwise)",
            ArcMode::ThreePoints => "Arc: start, a point on it, end",
            ArcMode::StartCentreEnd => "Arc: start, centre, end (counter-clockwise)",
            ArcMode::StartEndRadius => "Arc: start, end, radius",
        }
    }

    /// Its icon (`icons.rs`).
    fn icon(self) -> &'static str {
        match self {
            ArcMode::CentreStartEnd => "cadArc",
            ArcMode::ThreePoints => "cadArc3P",
            ArcMode::StartCentreEnd => "cadArcSCE",
            ArcMode::StartEndRadius => "cadArcSER",
        }
    }
}

/// The sheet the drawing is drawn on: paper white in both themes, like the page. Line samples
/// in the panes are drawn on it too, so a dark line reads in the dark theme.
pub(crate) const SHEET: Color32 = Color32::WHITE;

/// What a click does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tool {
    Select,
    Line,
    /// A line touching two circles or arcs.
    LineTan,
    Polyline,
    Rect,
    Circle(CircleMode),
    Arc(ArcMode),
    Point,
    Text,
    Dim(Orient),
    /// An angular dimension: the vertex, a point on each ray, where the arc goes.
    DimAngle,
    /// Continued dimensions: each click measures on from the last dimension's second point, on
    /// its line (the selected linear dimension, else the newest).
    DimContinue,
    /// Baseline dimensions: each click measures from the base's first point, a row further out.
    DimBaseline,
    /// A level (elevation) mark: a click on the level.
    Level,
    /// A hatched strip: the line or polyline it follows, then a point on its side.
    Strip,
    /// Slope ticks (a cut's crest): a strip of ticks, long and short in turn, picked as a strip.
    Slope,
    /// A hatch: a click inside the region it fills.
    Hatch,
    Move,
    Copy,
    /// Scale the selection: a base point, then the factor (typed, or a point that far away).
    Scale,
    /// Rotate the selection: a base point, then the angle (typed, or a point in that direction).
    Rotate,
    /// Mirror the selection (a mirrored copy): two points of the axis.
    Mirror,
    /// Offset: the distance (typed; the last one kept), the object, then the side.
    Offset,
    /// Trim: each pick takes away the piece between the nearest crossings (quick mode).
    Trim,
    /// Extend: each pick runs the nearer end to the next object.
    Extend,
    /// Fillet: the radius (typed; the last one kept), then the two lines.
    Fillet,
    /// Chamfer: the distance (typed; the last one kept), then the two lines.
    Chamfer,
    /// Explode the selected polylines into lines and arcs.
    Explode,
    /// Join the selected lines, arcs and polylines that meet end to end.
    Join,
    /// Match Properties: the source object, then the objects that take its look.
    MatchProp,
    /// Stretch: a crossing window, then a base point and a second point.
    Stretch,
    /// A rectangular array of the selection: columns × rows (typed), a base point, the spacing.
    ArrayRect,
    /// A polar array of the selection: how many items (typed), then the centre.
    ArrayPolar,
    /// A constraint or driving dimension: the geometry picked, then its value (`constraints`).
    Constrain(constraints::Make),
}

impl Tool {
    /// The commands that work on the selection (and ask for objects when there is none).
    fn takes_selection(self) -> bool {
        matches!(
            self,
            Tool::Move | Tool::Copy | Tool::Scale | Tool::Rotate | Tool::Mirror | Tool::Explode | Tool::Join | Tool::ArrayRect | Tool::ArrayPolar
        )
    }

    /// The commands that act on the selection at once, without points.
    fn immediate(self) -> bool {
        matches!(self, Tool::Explode | Tool::Join)
    }

    /// The next click picks an object rather than a point: no snaps move it.
    fn picks_object(self) -> bool {
        matches!(self, Tool::Trim | Tool::Extend | Tool::Fillet | Tool::Chamfer | Tool::MatchProp | Tool::Constrain(_))
    }

    pub fn parse(name: &str) -> Option<Tool> {
        Some(match name {
            "select" => Tool::Select,
            "line" | "l" | "linea" => Tool::Line,
            "lineTan" | "linetan" | "lt" => Tool::LineTan,
            "polyline" | "pl" | "polilinea" => Tool::Polyline,
            "rect" | "rec" | "rettangolo" => Tool::Rect,
            "circle" | "c" | "cerchio" => Tool::Circle(CircleMode::Radius),
            "circleDiameter" | "circlediameter" | "cd" => Tool::Circle(CircleMode::Diameter),
            "circle2p" | "2p" => Tool::Circle(CircleMode::TwoPoints),
            "circle3p" | "3p" => Tool::Circle(CircleMode::ThreePoints),
            "circleTtr" | "ttr" => Tool::Circle(CircleMode::TanTanRadius),
            "circleTtt" | "ttt" => Tool::Circle(CircleMode::TanTanTan),
            "arc" | "a" | "arco" => Tool::Arc(ArcMode::CentreStartEnd),
            "arc3p" | "a3p" => Tool::Arc(ArcMode::ThreePoints),
            "arcSce" | "arcsce" | "sce" => Tool::Arc(ArcMode::StartCentreEnd),
            "arcSer" | "arcser" | "ser" => Tool::Arc(ArcMode::StartEndRadius),
            "point" | "po" | "punto" => Tool::Point,
            "text" | "t" | "testo" => Tool::Text,
            "dim" | "dimAligned" | "quota" => Tool::Dim(Orient::Aligned),
            "dimHorizontal" => Tool::Dim(Orient::Horizontal),
            "dimVertical" => Tool::Dim(Orient::Vertical),
            "dimAngular" | "dan" | "quotaAngolare" => Tool::DimAngle,
            "dimContinue" | "dco" | "dimcontinue" | "quotaContinua" => Tool::DimContinue,
            "dimBaseline" | "dba" | "dimbaseline" | "quotaBase" => Tool::DimBaseline,
            "level" | "liv" | "quotaLivello" => Tool::Level,
            "strip" | "fascia" => Tool::Strip,
            "slope" | "barbette" | "ciglio" => Tool::Slope,
            "hatch" | "h" | "bh" | "retino" => Tool::Hatch,
            "move" | "m" | "sposta" => Tool::Move,
            "copy" | "co" | "copia" => Tool::Copy,
            "scale" | "sc" | "scala" => Tool::Scale,
            "rotate" | "ro" | "ruota" => Tool::Rotate,
            "mirror" | "mi" | "specchia" => Tool::Mirror,
            "offset" | "o" | "of" => Tool::Offset,
            "trim" | "tr" | "taglia" => Tool::Trim,
            "extend" | "ex" | "estendi" => Tool::Extend,
            "fillet" | "f" | "raccorda" => Tool::Fillet,
            "chamfer" | "cha" | "cima" => Tool::Chamfer,
            "explode" | "x" | "esplodi" => Tool::Explode,
            "join" | "j" | "unisci" => Tool::Join,
            "matchProp" | "matchprop" | "ma" => Tool::MatchProp,
            "stretch" | "s" | "stira" => Tool::Stretch,
            "arrayRect" | "arrayrect" | "ar" | "serie" => Tool::ArrayRect,
            "arrayPolar" | "arraypolar" | "arp" | "seriePolare" => Tool::ArrayPolar,
            _ => return constraints::Make::parse(name).map(Tool::Constrain),
        })
    }

    /// What the command line asks for after `n` points.
    fn prompt(self, n: usize) -> &'static str {
        match (self, n) {
            (Tool::Select, _) => "Select objects: click, or drag a window (left to right) or a crossing (right to left)",
            (Tool::Line, 0) => "Line: first point",
            (Tool::Line, _) => "Line: next point (Enter or Esc to end)",
            (Tool::Polyline, 0) => "Polyline: first point",
            (Tool::Polyline, _) => "Polyline: next point (Enter to end, c to close)",
            (Tool::Rect, 0) => "Rectangle: first corner",
            (Tool::Rect, _) => "Rectangle: other corner",
            (Tool::LineTan, 0) => "Tangent line: pick the first circle or arc",
            (Tool::LineTan, _) => "Tangent line: pick the second circle or arc",
            (Tool::Circle(CircleMode::Radius), 0) => "Circle: centre (or 2p, 3p, ttr, ttt)",
            (Tool::Circle(CircleMode::Radius), _) => "Circle: radius (a point or a number; d for the diameter)",
            (Tool::Circle(CircleMode::Diameter), 0) => "Circle: centre",
            (Tool::Circle(CircleMode::Diameter), _) => "Circle: diameter (a point or a number)",
            (Tool::Circle(CircleMode::TwoPoints), 0) => "Circle 2 points: first end of the diameter",
            (Tool::Circle(CircleMode::TwoPoints), _) => "Circle 2 points: second end of the diameter",
            (Tool::Circle(CircleMode::ThreePoints), 0) => "Circle 3 points: first point",
            (Tool::Circle(CircleMode::ThreePoints), 1) => "Circle 3 points: second point",
            (Tool::Circle(CircleMode::ThreePoints), _) => "Circle 3 points: third point",
            (Tool::Circle(CircleMode::TanTanRadius), 0) => "Tan, tan, radius: pick the first object",
            (Tool::Circle(CircleMode::TanTanRadius), 1) => "Tan, tan, radius: pick the second object",
            (Tool::Circle(CircleMode::TanTanRadius), _) => "Tan, tan, radius: radius (a number, or a point from the second pick)",
            (Tool::Circle(CircleMode::TanTanTan), 0) => "Tan, tan, tan: pick the first object",
            (Tool::Circle(CircleMode::TanTanTan), 1) => "Tan, tan, tan: pick the second object",
            (Tool::Circle(CircleMode::TanTanTan), _) => "Tan, tan, tan: pick the third object",
            (Tool::Arc(ArcMode::CentreStartEnd), 0) => "Arc: centre (or a3p, sce, ser)",
            (Tool::Arc(ArcMode::CentreStartEnd), 1) => "Arc: start point",
            (Tool::Arc(ArcMode::CentreStartEnd), _) => "Arc: end point (counter-clockwise)",
            (Tool::Arc(ArcMode::ThreePoints), 0) => "Arc 3 points: start point",
            (Tool::Arc(ArcMode::ThreePoints), 1) => "Arc 3 points: a point on the arc",
            (Tool::Arc(ArcMode::ThreePoints), _) => "Arc 3 points: end point",
            (Tool::Arc(ArcMode::StartCentreEnd), 0) => "Arc: start point",
            (Tool::Arc(ArcMode::StartCentreEnd), 1) => "Arc: centre",
            (Tool::Arc(ArcMode::StartCentreEnd), _) => "Arc: end point (counter-clockwise)",
            (Tool::Arc(ArcMode::StartEndRadius), 0) => "Arc: start point",
            (Tool::Arc(ArcMode::StartEndRadius), 1) => "Arc: end point",
            (Tool::Arc(ArcMode::StartEndRadius), _) => "Arc: radius (a point or a number)",
            (Tool::Point, _) => "Point: location",
            (Tool::Text, 0) => "Text: position",
            (Tool::Text, _) => "Text: type the text and press Enter",
            (Tool::Dim(_), 0) => "Dimension: first point",
            (Tool::Dim(_), 1) => "Dimension: second point",
            (Tool::Dim(_), _) => "Dimension: where the dimension line goes",
            (Tool::DimAngle, 0) => "Angular dimension: the vertex",
            (Tool::DimAngle, 1) => "Angular dimension: a point on the first side",
            (Tool::DimAngle, 2) => "Angular dimension: a point on the second side",
            (Tool::DimAngle, _) => "Angular dimension: where the arc goes",
            (Tool::DimContinue, _) => "Continue: next point (Enter or Esc to end)",
            (Tool::DimBaseline, _) => "Baseline: next point (Enter or Esc to end)",
            (Tool::Level, _) => "Level mark: the point on the level (Enter or Esc to end)",
            (Tool::Strip, 0) => "Hatched strip: pick the line or polyline it follows",
            (Tool::Strip, _) => "Hatched strip: click on the side it goes",
            (Tool::Slope, 0) => "Slope ticks: pick the line or polyline of the crest",
            (Tool::Slope, _) => "Slope ticks: click on the side the slope goes down",
            (Tool::Hatch, _) => "Hatch: click inside the region to fill (islands are left out)",
            (Tool::Move | Tool::Copy, 0) => "Base point (select the objects first)",
            (Tool::Move | Tool::Copy, _) => "Second point",
            (Tool::Scale, 0) => "Scale: base point",
            (Tool::Scale, _) => "Scale: factor (type it, or a point that many units from the base)",
            (Tool::Rotate, 0) => "Rotate: base point",
            (Tool::Rotate, _) => "Rotate: angle in degrees (type it, or a point in that direction)",
            (Tool::Mirror, 0) => "Mirror: first point of the axis",
            (Tool::Mirror, _) => "Mirror: second point of the axis (a mirrored copy is made)",
            (Tool::Offset, 0) => "Offset: pick the object (type a number to change the distance)",
            (Tool::Offset, _) => "Offset: click on the side to offset to",
            (Tool::Trim, _) => "Trim: pick the piece to take away (the other objects cut it)",
            (Tool::Extend, _) => "Extend: pick near the end to extend (to the next object)",
            (Tool::Fillet, 0) => "Fillet: pick the first line (type a number to change the radius)",
            (Tool::Fillet, _) => "Fillet: pick the second line",
            (Tool::Chamfer, 0) => "Chamfer: pick the first line (type a number to change the distance)",
            (Tool::Chamfer, _) => "Chamfer: pick the second line",
            (Tool::Explode | Tool::Join, _) => "Select the objects, then Enter",
            (Tool::MatchProp, 0) => "Match Properties: pick the source object",
            (Tool::MatchProp, _) => "Match Properties: pick the objects that take its look (Enter to end)",
            (Tool::Stretch, 0) => "Stretch: first corner of the crossing window",
            (Tool::Stretch, 1) => "Stretch: other corner (the points inside it move)",
            (Tool::Stretch, 2) => "Stretch: base point",
            (Tool::Stretch, _) => "Stretch: second point",
            // The editor's own prompt says how it is spaced (`series::prompt`).
            (Tool::ArrayRect, 0) => "Array: base point",
            (Tool::ArrayRect, _) => "Array: end point (the far corner of the grid)",
            (Tool::ArrayPolar, _) => "Polar array: centre (type a number to change how many items)",
            // The editor's own prompt says what to pick (`constraints::prompt`).
            (Tool::Constrain(_), _) => "Constraint: pick the geometry",
        }
    }
}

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
        "ui.cadTool" => {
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
            return Ok(json!({"circle": circle.tool_param(), "arc": arc.tool_param()}));
        }
        "ui.cadToggle" => {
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
        }
        "ui.cadDelete" => delete_selection(app),
        "ui.cadSelect" => {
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
                let ids: Vec<&str> = p
                    .get("ids")
                    .and_then(serde_json::Value::as_array)
                    .map(|a| a.iter().filter_map(serde_json::Value::as_str).collect())
                    .unwrap_or_default();
                // As a click: not what is on a locked or hidden layer.
                ed.drawing
                    .entities
                    .iter()
                    .enumerate()
                    .filter(|(i, e)| ids.contains(&e.id.as_str()) && ed.drawing.selectable(*i))
                    .map(|(i, _)| i)
                    .collect()
            };
            ed.grip = None;
            return Ok(json!({"selected": ed.selection.len()}));
        }
        "ui.cadPadding" => {
            // The picture's padding, paper mm: one number, or [top, right, bottom, left].
            let pad = wordcraft_engine::cmd::cad::padding_param(p)?;
            let Some(mut d) = app.cad.as_ref().map(|e| e.drawing.clone()) else { return Ok(json!({})) };
            d.padding = pad;
            commit(app, &d);
        }
        "ui.cadDimStyle" => {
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
            return Ok(out);
        }
        "ui.cadTextStyle" => {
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
            return Ok(out);
        }
        "ui.cadStyles" => {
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
            return Ok(json!({"styles": d.styles(kind), "current": current.unwrap_or_else(|| strix_cad::STANDARD.to_string())}));
        }
        "ui.cadUnit" => {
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
            return Ok(json!({"unit": unit.symbol()}));
        }
        "ui.cadScale" => {
            // The drawing's scale and maximum size, as `cad.scale` sets them in the document:
            // {"max"?: true (the space where it sits) | false | {"width"?, "height"?} mm,
            // "auto"?: true, "scale"?: n | "1:75" | "2:1"}.
            let Some(mut d) = app.cad.as_ref().map(|e| e.drawing.clone()) else { return Ok(json!({})) };
            let here = app.cad.as_ref().and_then(|e| e.space).unwrap_or_else(|| wordcraft_engine::cmd::cad::page_space(&app.session));
            let resolved = d.clone();
            wordcraft_engine::cmd::cad::apply_scale(&mut d, &resolved, p, here)?;
            // The scale it is drawn at now (the command reports it fitted, too).
            d.apply_fit(None);
            commit(app, &d);
            return Ok(json!({"scale": d.scale, "fit": d.fit}));
        }
        "ui.cadFit" => {
            if let Some(ed) = app.cad.as_mut() {
                ed.fitted = false;
            }
        }
        "ui.cadOrder" => {
            let order = match p.get("order").and_then(serde_json::Value::as_str) {
                Some("front") => Order::Front,
                Some("back") => Order::Back,
                Some("forward") => Order::Forward,
                Some("backward") => Order::Backward,
                _ => return Err("order: front, back, forward or backward".into()),
            };
            reorder(app, order);
        }
        "ui.cadInputUnit" => {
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
            return Ok(json!({"input": unit.map_or("drawing", strix_cad::Unit::symbol)}));
        }
        "ui.cadFlip" => {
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
            return Ok(json!({"flipped": n}));
        }
        "ui.cadUnderlay" | "ui.cadInherit" | "ui.cadName" => {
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
            return out;
        }
        "ui.cadStyleDialog" => {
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
            return Ok(json!({"open": which.map(crate::cad_style_dialog::StyleDialog::name)}));
        }
        "ui.cadTextShift" => {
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
            return Ok(json!({"moved": n}));
        }
        "ui.cadLayer" => {
            // Moves the selection to a layer (made if missing).
            let name = p.get("layer").and_then(serde_json::Value::as_str).ok_or("layer: a layer name")?;
            let Some((mut d, sel)) = app.cad.as_ref().map(|e| (e.drawing.clone(), e.selection.clone())) else { return Ok(json!({})) };
            d.set_layer(&sel, name)?;
            commit(app, &d);
        }
        "ui.cadCurrentLayer" => {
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
        }
        "ui.cadStroke" => {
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
        }
        "ui.cadProps" => {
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
        }
        "ui.cadSnapOnce" => {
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
        }
        "ui.cadClose" => close(app),
        _ => return Err(format!("unknown command {id}")),
    }
    Ok(json!({}))
}

fn delete_selection(app: &mut WordApp) {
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
fn reorder(app: &mut WordApp, order: Order) {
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
fn only(k: SnapKind) -> Snaps {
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

fn parse_dash(d: &str) -> Option<Dash> {
    Some(match d {
        "solid" => Dash::Solid,
        "dashed" => Dash::Dashed,
        "dotted" => Dash::Dotted,
        "dashDotted" => Dash::DashDotted,
        "dashDoubleDotted" => Dash::DashDoubleDotted,
        _ => return None,
    })
}

mod blocks;
pub(crate) mod constraints;
mod series;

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

/// Screen ↔ drawing coordinates for the view in `rect`.
#[derive(Clone, Copy)]
struct View {
    rect: Rect,
    center: Pt,
    zoom: f64,
}

impl View {
    fn to_screen(self, p: Pt) -> Pos2 {
        let c = self.rect.center();
        pos2(c.x + ((p.x - self.center.x) * self.zoom) as f32, c.y - ((p.y - self.center.y) * self.zoom) as f32)
    }
    fn to_drawing(self, s: Pos2) -> Pt {
        let c = self.rect.center();
        Pt::new(self.center.x + f64::from(s.x - c.x) / self.zoom, self.center.y - f64::from(s.y - c.y) / self.zoom)
    }
}

/// A primitive's paper point (mm, y down) as a drawing point.
fn paper_to_drawing(r: &Rendered, (x, y): (f64, f64)) -> Pt {
    let k = if r.scale > 0.0 { r.scale } else { 1.0 };
    Pt::new((x + r.origin.0) / k, (r.origin.1 - y) / k)
}

/// A grid step (1, 2 or 5 × 10ⁿ drawing units) at least 18 px apart.
fn grid_step(zoom: f64) -> f64 {
    let raw = 18.0 / zoom.max(1e-9);
    let p = 10f64.powf(raw.log10().floor());
    [1.0, 2.0, 5.0, 10.0].iter().map(|m| m * p).find(|s| *s >= raw).unwrap_or(10.0 * p)
}

/// The marker of a snap kind at `s` (AutoCAD's symbols).
fn snap_marker(painter: &egui::Painter, s: Pos2, kind: SnapKind) {
    let mark = Stroke::new(1.8, Color32::from_rgb(0xD9, 0x77, 0x06));
    let h = 6.0;
    let sq = Rect::from_center_size(s, vec2(2.0 * h, 2.0 * h));
    match kind {
        SnapKind::End => {
            painter.rect_stroke(sq, 0.0, mark, egui::StrokeKind::Middle);
        }
        SnapKind::Mid => {
            painter.add(Shape::closed_line(vec![pos2(s.x, s.y - h), pos2(s.x + h, s.y + h * 0.8), pos2(s.x - h, s.y + h * 0.8)], mark));
        }
        SnapKind::Center => {
            painter.circle_stroke(s, h, mark);
        }
        SnapKind::Node => {
            painter.circle_stroke(s, h, mark);
            painter.line_segment([pos2(s.x - h * 0.7, s.y - h * 0.7), pos2(s.x + h * 0.7, s.y + h * 0.7)], mark);
            painter.line_segment([pos2(s.x - h * 0.7, s.y + h * 0.7), pos2(s.x + h * 0.7, s.y - h * 0.7)], mark);
        }
        SnapKind::Quadrant => {
            painter.add(Shape::closed_line(vec![pos2(s.x, s.y - h), pos2(s.x + h, s.y), pos2(s.x, s.y + h), pos2(s.x - h, s.y)], mark));
        }
        SnapKind::Intersection => {
            painter.line_segment([pos2(s.x - h, s.y - h), pos2(s.x + h, s.y + h)], mark);
            painter.line_segment([pos2(s.x - h, s.y + h), pos2(s.x + h, s.y - h)], mark);
        }
        SnapKind::Perpendicular => {
            painter.line_segment([pos2(s.x - h, s.y + h), pos2(s.x + h, s.y + h)], mark);
            painter.line_segment([pos2(s.x - h, s.y + h), pos2(s.x - h, s.y - h)], mark);
            painter.line_segment([pos2(s.x - h, s.y), pos2(s.x, s.y)], mark);
            painter.line_segment([pos2(s.x, s.y), pos2(s.x, s.y + h)], mark);
        }
        SnapKind::Tangent => {
            painter.circle_stroke(pos2(s.x, s.y + h * 0.3), h * 0.7, mark);
            painter.line_segment([pos2(s.x - h, s.y - h * 0.4), pos2(s.x + h, s.y - h * 0.4)], mark);
        }
        SnapKind::Nearest => {
            painter
                .add(Shape::closed_line(vec![pos2(s.x - h, s.y - h), pos2(s.x + h, s.y - h), pos2(s.x - h, s.y + h), pos2(s.x + h, s.y + h)], mark));
        }
        SnapKind::DimLine => {
            // A dimension line between two ticks, the point on it.
            painter.line_segment([pos2(s.x - h, s.y), pos2(s.x + h, s.y)], mark);
            painter.line_segment([pos2(s.x - h - 2.0, s.y + 3.0), pos2(s.x - h + 2.0, s.y - 3.0)], mark);
            painter.line_segment([pos2(s.x + h - 2.0, s.y + 3.0), pos2(s.x + h + 2.0, s.y - 3.0)], mark);
            painter.circle_filled(s, 2.0, mark.color);
        }
    }
}

/// A snap kind's name (the marker's label).
fn snap_name(kind: SnapKind) -> &'static str {
    match kind {
        SnapKind::End => "Endpoint",
        SnapKind::Mid => "Midpoint",
        SnapKind::Center => "Centre",
        SnapKind::Node => "Node",
        SnapKind::Quadrant => "Quadrant",
        SnapKind::Intersection => "Intersection",
        SnapKind::Perpendicular => "Perpendicular",
        SnapKind::Tangent => "Tangent",
        SnapKind::Nearest => "Nearest",
        SnapKind::DimLine => "Dimension line",
    }
}

/// Grip squares: half side, and how near the pointer takes one, in screen points.
const GRIP_HALF: f32 = 4.0;
const GRIP_HIT: f32 = 7.0;
/// Grips are shown for at most this many selected objects.
const MAX_GRIPPED: usize = 50;

/// The grips of the selection, with their screen points.
fn shown_grips(ed: &CadEditor, view: View) -> Vec<(usize, Grip, Pt, Pos2)> {
    if ed.tool != Tool::Select || !ed.points.is_empty() || ed.selection.len() > MAX_GRIPPED {
        return Vec::new();
    }
    // A hatch's boundaries' grips with its own (a solid fill is reshaped by them), each once.
    let mut out: Vec<(usize, Grip, Pt, Pos2)> = Vec::new();
    for (i, g, p) in ed.selection.iter().flat_map(|&i| ed.drawing.grip_targets(i)) {
        if !out.iter().any(|o| o.0 == i && o.1 == g) {
            out.push((i, g, p, view.to_screen(p)));
        }
    }
    out
}

fn rgb(c: [u8; 3]) -> Color32 {
    Color32::from_rgb(c[0], c[1], c[2])
}

/// What a context-menu item does; run once the menu has read the editor's state.
#[derive(Debug, Clone, PartialEq)]
enum Act {
    Enter,
    Escape,
    Tool(Tool),
    Delete,
    Order(Order),
    Layer(String),
    Flip,
    Similar,
    Deselect,
    Option(SelectOption),
    SnapOnce(Option<SnapKind>),
    Toggle(&'static str),
    /// Every object snap on or off.
    AllSnaps(bool),
    Fit,
    Undo,
    Redo,
    Close,
    ClosePolyline,
    UndoVertex,
    /// Create Block (false) or Insert Block (true).
    Block(bool),
}

/// A command's name, for the menu's title and Repeat.
fn tool_name(tool: Tool) -> &'static str {
    match tool {
        Tool::Select => "Select",
        Tool::Line => "Line",
        Tool::LineTan => "Tangent line",
        Tool::Polyline => "Polyline",
        Tool::Rect => "Rectangle",
        Tool::Circle(CircleMode::Radius) => "Circle",
        Tool::Circle(CircleMode::Diameter) => "Circle, centre and diameter",
        Tool::Circle(CircleMode::TwoPoints) => "Circle, 2 points",
        Tool::Circle(CircleMode::ThreePoints) => "Circle, 3 points",
        Tool::Circle(CircleMode::TanTanRadius) => "Circle, tan tan radius",
        Tool::Circle(CircleMode::TanTanTan) => "Circle, tan tan tan",
        Tool::Arc(ArcMode::CentreStartEnd) => "Arc",
        Tool::Arc(ArcMode::ThreePoints) => "Arc, 3 points",
        Tool::Arc(ArcMode::StartCentreEnd) => "Arc, start centre end",
        Tool::Arc(ArcMode::StartEndRadius) => "Arc, start end radius",
        Tool::Point => "Point",
        Tool::Text => "Text",
        Tool::Dim(Orient::Aligned) => "Aligned dimension",
        Tool::Dim(Orient::Horizontal) => "Horizontal dimension",
        Tool::Dim(Orient::Vertical) => "Vertical dimension",
        Tool::DimAngle => "Angular dimension",
        Tool::DimContinue => "Continue dimension",
        Tool::DimBaseline => "Baseline dimension",
        Tool::Level => "Level mark",
        Tool::Strip => "Hatched strip",
        Tool::Slope => "Slope ticks",
        Tool::Hatch => "Hatch",
        Tool::Move => "Move",
        Tool::Copy => "Copy",
        Tool::Scale => "Scale",
        Tool::Rotate => "Rotate",
        Tool::Mirror => "Mirror",
        Tool::Offset => "Offset",
        Tool::Trim => "Trim",
        Tool::Extend => "Extend",
        Tool::Fillet => "Fillet",
        Tool::Chamfer => "Chamfer",
        Tool::Explode => "Explode",
        Tool::Join => "Join",
        Tool::MatchProp => "Match Properties",
        Tool::Stretch => "Stretch",
        Tool::ArrayRect => "Rectangular Array",
        Tool::ArrayPolar => "Polar Array",
        Tool::Constrain(m) => m.label(),
    }
}

type Item<'a> = dyn Fn(&mut Ui, &str, &str, bool, Act) + 'a;

/// One snap for the next point, no snap, and the snap settings (AutoCAD's Shift+right-click).
fn point_items(ed: &CadEditor, ui: &mut Ui, item: &Item) {
    for (_, k) in SNAP_KINDS {
        item(ui, snap_name(k), "", ed.snap_once == Some(Some(k)), Act::SnapOnce(Some(k)));
    }
    item(ui, "None", "", ed.snap_once == Some(None), Act::SnapOnce(None));
    ui.separator();
    ui.menu_button(tl!("Object snap settings"), |ui| {
        for (word, k) in SNAP_KINDS {
            let what: &'static str = match word {
                "end" => "snap.end",
                "mid" => "snap.mid",
                "center" => "snap.center",
                "node" => "snap.node",
                "quadrant" => "snap.quadrant",
                "intersection" => "snap.intersection",
                "perpendicular" => "snap.perpendicular",
                "tangent" => "snap.tangent",
                _ => "snap.nearest",
            };
            item(ui, snap_name(k), "", ed.snaps.on(k), Act::Toggle(what));
        }
    });
    item(ui, "Ortho", "F8", ed.ortho, Act::Toggle("ortho"));
}

/// The selection options (typed at the command line, or from here).
fn selection_items(ed: &CadEditor, ui: &mut Ui, item: &Item) {
    ui.menu_button(tl!("Selection options"), |ui| {
        item(ui, "All", "T", false, Act::Option(SelectOption::All));
        item(ui, "Fence", "F", false, Act::Option(SelectOption::Fence));
        item(ui, "Window polygon", "WP", false, Act::Option(SelectOption::WPolygon));
        item(ui, "Crossing polygon", "CP", false, Act::Option(SelectOption::CPolygon));
        item(ui, "Previous selection", "P", false, Act::Option(SelectOption::Previous));
        item(ui, "Undo the last step", "U", false, Act::Option(SelectOption::Undo));
        ui.separator();
        item(ui, "Remove (a click removes)", "R", ed.remove_mode, Act::Option(SelectOption::Remove));
        item(ui, "Add (a click adds)", "A", !ed.remove_mode, Act::Option(SelectOption::Add));
    });
}

/// The canvas's context menu, AutoCAD-style: a taken grip; a command (Enter, cancel, its
/// options, the snaps); objects selected (what to do with them); nothing (the drawing).
fn menu(ed: &CadEditor, ui: &mut Ui) -> Option<Act> {
    ui.set_min_width(230.0);
    let act = std::cell::RefCell::new(None);
    let pick = |ui: &mut Ui, a: Act| {
        act.replace(Some(a));
        ui.close();
    };
    let item = |ui: &mut Ui, label: &str, keys: &str, checked: bool, a: Act| {
        if ui.add(egui::Button::new(tl!(label)).shortcut_text(keys).selected(checked)).clicked() {
            pick(ui, a);
        }
    };
    let title = |ui: &mut Ui, text: String| {
        ui.label(egui::RichText::new(text).strong().small());
    };
    if ed.menu_point {
        title(ui, tl!("Snap for the next point").to_string());
        point_items(ed, ui, &item);
    } else if ed.grip.is_some() {
        title(ui, tl!("Grip").to_string());
        item(ui, "Put the grip back", "Esc", false, Act::Escape);
        ui.separator();
        ui.menu_button(tl!("Snap for the next point (Shift+right-click)"), |ui| point_items(ed, ui, &item));
    } else if ed.tool != Tool::Select {
        let name = tl!(tool_name(ed.tool)).to_string();
        title(ui, name.clone());
        let n = ed.points.len();
        if ed.picking {
            if !ed.selection.is_empty() {
                item(ui, "Confirm the objects", "Enter", false, Act::Enter);
            }
        } else if n > 0 {
            item(ui, "Enter", "Enter", false, Act::Enter);
        }
        let cancel = if n > 0 { tl!("Cancel the step").to_string() } else { format!("{} {name}", tl!("Exit")) };
        if ui.add(egui::Button::new(cancel).shortcut_text("Esc")).clicked() {
            pick(ui, Act::Escape);
        }
        if ed.tool == Tool::Polyline && n > 0 {
            ui.separator();
            if n >= 3 {
                item(ui, "Close", "C", false, Act::ClosePolyline);
            }
            item(ui, "Undo the last vertex", "", false, Act::UndoVertex);
        }
        ui.separator();
        if ed.picking {
            selection_items(ed, ui, &item);
        } else {
            ui.menu_button(tl!("Snap for the next point (Shift+right-click)"), |ui| point_items(ed, ui, &item));
            item(ui, "Ortho", "F8", ed.ortho, Act::Toggle("ortho"));
        }
    } else if !ed.selection.is_empty() {
        let n = ed.selection.len();
        title(ui, if n == 1 { tl!("1 object selected").to_string() } else { format!("{n} {}", tl!("objects selected")) });
        item(ui, "Delete", "Del", false, Act::Delete);
        ui.separator();
        item(ui, "Move", "M", false, Act::Tool(Tool::Move));
        item(ui, "Copy", "CO", false, Act::Tool(Tool::Copy));
        let annotations = ed
            .selection
            .iter()
            .any(|&i| matches!(ed.drawing.entities.get(i).map(|e| &e.kind), Some(Kind::Dim { .. } | Kind::Angle { .. } | Kind::Level { .. })));
        if annotations {
            item(ui, "Flip", "", false, Act::Flip);
        }
        ui.separator();
        ui.menu_button(tl!("Draw order"), |ui| {
            item(ui, "Bring to Front", "", false, Act::Order(Order::Front));
            item(ui, "Send to Back", "", false, Act::Order(Order::Back));
            item(ui, "Bring Forward", "", false, Act::Order(Order::Forward));
            item(ui, "Send Backward", "", false, Act::Order(Order::Backward));
        });
        ui.menu_button(tl!("Move to layer"), |ui| {
            for l in &ed.drawing.layers {
                let on = ed.selection.iter().all(|&i| ed.drawing.entities.get(i).is_some_and(|e| e.layer == l.name));
                if ui.add(egui::Button::new(&l.name).selected(on)).clicked() {
                    pick(ui, Act::Layer(l.name.clone()));
                }
            }
        });
        ui.separator();
        item(ui, "Create Block…", "B", false, Act::Block(false));
        if !ed.drawing.blocks.is_empty() {
            item(ui, "Insert Block…", "I", false, Act::Block(true));
        }
        item(ui, "Select Similar", "", false, Act::Similar);
        item(ui, "Deselect All", "Esc", false, Act::Deselect);
        item(ui, "Properties", "", ed.panel, Act::Toggle("props"));
    } else {
        if let Some(last) = ed.last_tool {
            let label = format!("{} {}", tl!("Repeat"), tl!(tool_name(last)));
            if ui.add(egui::Button::new(label).shortcut_text("Enter")).clicked() {
                pick(ui, Act::Tool(last));
            }
        }
        item(ui, "Undo", "Ctrl+Z", false, Act::Undo);
        item(ui, "Redo", "Ctrl+Y", false, Act::Redo);
        ui.separator();
        item(ui, "Select All", "Ctrl+A", false, Act::Option(SelectOption::All));
        selection_items(ed, ui, &item);
        if !ed.drawing.blocks.is_empty() {
            item(ui, "Insert Block…", "I", false, Act::Block(true));
        }
        ui.separator();
        item(ui, "Zoom Fit", "", false, Act::Fit);
        ui.menu_button(tl!("Object snap settings"), |ui| {
            for (word, k) in SNAP_KINDS {
                let what: &'static str = match word {
                    "end" => "snap.end",
                    "mid" => "snap.mid",
                    "center" => "snap.center",
                    "node" => "snap.node",
                    "quadrant" => "snap.quadrant",
                    "intersection" => "snap.intersection",
                    "perpendicular" => "snap.perpendicular",
                    "tangent" => "snap.tangent",
                    _ => "snap.nearest",
                };
                item(ui, snap_name(k), "", ed.snaps.on(k), Act::Toggle(what));
            }
        });
        item(ui, "Snap", "", ed.snap, Act::Toggle("snap"));
        item(ui, "Ortho", "F8", ed.ortho, Act::Toggle("ortho"));
        item(ui, "Grid", "", ed.grid, Act::Toggle("grid"));
        item(ui, "Properties", "", ed.panel, Act::Toggle("props"));
        ui.separator();
        item(ui, "Close Drawing", "", false, Act::Close);
    }
    act.into_inner()
}

/// Runs a context-menu choice.
fn apply(app: &mut WordApp, a: Act) {
    let mut done = None;
    match a {
        Act::Delete => delete_selection(app),
        Act::Order(o) => reorder(app, o),
        Act::Layer(name) => {
            let _ = app.run("ui.cadLayer", json!({"layer": name}));
        }
        Act::Flip => {
            let _ = app.run("ui.cadFlip", json!({}));
        }
        Act::Undo => {
            let _ = app.run("edit.undo", json!({}));
        }
        Act::Redo => {
            let _ = app.run("edit.redo", json!({}));
        }
        Act::Close => close(app),
        Act::Toggle(what) => {
            let _ = app.run("ui.cadToggle", json!({"what": what}));
        }
        Act::AllSnaps(on) => {
            let _ = app.run("ui.cadToggle", json!({"what": if on { "snaps.on" } else { "snaps.off" }}));
        }
        other => {
            let Some(ed) = app.cad.as_mut() else { return };
            match other {
                Act::Enter => done = ed.enter(),
                Act::Escape => done = ed.escape(),
                Act::Tool(t) => ed.set_tool(t),
                Act::Similar => {
                    let ids = ed.drawing.similar(&ed.selection);
                    ed.pick_into(ids, false);
                }
                Act::Deselect => ed.clear_selection(),
                Act::Option(o) => ed.run_option(o),
                Act::SnapOnce(k) => ed.snap_once = Some(k),
                Act::Fit => ed.fitted = false,
                Act::ClosePolyline => done = close_polyline(ed),
                Act::UndoVertex => {
                    ed.points.pop();
                }
                Act::Block(insert) => blocks::open_dialog(ed, insert),
                _ => {}
            }
        }
    }
    if let Some(d) = done {
        commit(app, &d);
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

/// The object a click would take, haloed (red when the click would remove it).
fn paint_candidate(ed: &CadEditor, painter: &egui::Painter, view: View, e: &Entity, removing: bool) {
    let halo = if removing { Color32::from_rgba_unmultiplied(0xE1, 0x1D, 0x48, 90) } else { Color32::from_rgba_unmultiplied(0x10, 0xB9, 0x81, 90) };
    for line in ed.drawing.shape(e) {
        let screen: Vec<Pos2> = line.iter().map(|&p| view.to_screen(p)).collect();
        if let [only] = screen.as_slice() {
            painter.circle_filled(*only, 6.0, halo);
        } else {
            painter.add(Shape::line(screen, Stroke::new(7.0, halo)));
        }
    }
}

/// The linear dimension under `p` (within a few pixels), for Continue and Baseline to go on from.
fn picked_dim(ed: &CadEditor, p: Pt) -> Option<usize> {
    let tol = 8.0 / ed.zoom.max(1e-9);
    ed.drawing.hits(p, tol).into_iter().find(|&i| matches!(ed.drawing.entities.get(i).map(|e| &e.kind), Some(Kind::Dim { .. })))
}

/// The object-picking tools, before the click at `p`: Trim's piece to take away (red), Extend's
/// stretch to add, the object Offset, Fillet, Chamfer or Match Properties would take (haloed,
/// with the first pick kept haloed) and the result Offset, Fillet or Chamfer would make (dashed).
fn paint_pick_preview(ed: &CadEditor, painter: &egui::Painter, view: View, p: Pt, accent: Color32) {
    let screen = |line: &[Pt]| -> Vec<Pos2> { line.iter().map(|&q| view.to_screen(q)).collect() };
    let halo = |i: usize| {
        if let Some(e) = ed.drawing.entities.get(i) {
            paint_candidate(ed, painter, view, e, false);
        }
    };
    let pts = ed.points.as_slice();
    match ed.tool {
        Tool::Trim => {
            let Some(line) = picked_path(ed, p).and_then(|i| ed.drawing.trim_preview(i, p).ok()) else { return };
            let line = screen(&line);
            if line.len() > 1 {
                let red = Color32::from_rgb(0xE1, 0x1D, 0x48);
                painter.add(Shape::line(line.clone(), Stroke::new(7.0, Color32::from_rgba_unmultiplied(0xE1, 0x1D, 0x48, 90))));
                painter.extend(clipped_dashes(painter.clip_rect(), &line, Stroke::new(1.5, red), 5.0, 3.0));
            }
        }
        Tool::Extend => {
            let Some(i) = picked_path(ed, p) else { return };
            halo(i);
            if let Ok(line) = ed.drawing.extend_preview(i, p) {
                let line = screen(&line);
                if line.len() > 1 {
                    painter.add(Shape::line(line.clone(), Stroke::new(7.0, accent.gamma_multiply(0.35))));
                    painter.extend(clipped_dashes(painter.clip_rect(), &line, Stroke::new(1.5, accent), 5.0, 3.0));
                }
            }
        }
        Tool::Offset => match pts {
            [] => picked_path(ed, p).into_iter().for_each(halo),
            [first, ..] => {
                let Some((i, _)) = ed.drawing.nearest_path(*first) else { return };
                halo(i);
                if let Some(e) = ed.drawing.offset_entity(i, ed.offset_dist, p) {
                    paint_ghost_entity(ed, painter, view, &e, accent);
                }
            }
        },
        Tool::Fillet | Tool::Chamfer => match pts {
            [] => picked_path(ed, p).into_iter().for_each(halo),
            [first, ..] => {
                let Some(i) = picked_path(ed, *first) else { return };
                halo(i);
                let Some(j) = picked_path(ed, p) else { return };
                halo(j);
                let mut ghost = ed.drawing.clone();
                let made = if ed.tool == Tool::Fillet {
                    ghost.fillet(i, *first, j, p, ed.fillet_radius)
                } else {
                    ghost.chamfer(i, *first, j, p, ed.chamfer_dist, ed.chamfer_dist)
                };
                if made.is_ok() {
                    // What the edit changed or made, as it would become.
                    for e in ghost.entities.iter().filter(|g| !ed.drawing.entities.iter().any(|o| o == *g)) {
                        paint_ghost_entity(ed, painter, view, e, accent);
                    }
                }
            }
        },
        Tool::DimContinue | Tool::DimBaseline => match ed.chain_base {
            Some(i) => halo(i),
            None => picked_dim(ed, p).into_iter().for_each(halo),
        },
        Tool::MatchProp => {
            let tol = 8.0 / ed.zoom.max(1e-9);
            let source = pts.first().and_then(|&q| ed.drawing.hit(q, tol));
            source.into_iter().for_each(halo);
            if let Some(i) = ed.drawing.hit(p, tol).filter(|&i| ed.drawing.selectable(i) && Some(i) != source) {
                halo(i);
            }
        }
        _ => {}
    }
}

/// An object as an edit would make it: dashed in the accent colour.
fn paint_ghost_entity(ed: &CadEditor, painter: &egui::Painter, view: View, e: &Entity, accent: Color32) {
    for line in ed.drawing.shape(e) {
        let screen: Vec<Pos2> = line.iter().map(|&q| view.to_screen(q)).collect();
        if screen.len() > 1 {
            painter.add(clipped_dashes(painter.clip_rect(), &screen, Stroke::new(1.5, accent), 5.0, 3.0));
        }
    }
}

/// How far outside the visible area a dashed line is still drawn as given.
const DASH_MARGIN: f32 = 4096.0;

/// `a`–`b` cut to `rect` (Liang–Barsky); `None` when nothing of it is inside or a coordinate is
/// not a number.
fn clip_segment(rect: Rect, a: Pos2, b: Pos2) -> Option<[Pos2; 2]> {
    if !(a.x.is_finite() && a.y.is_finite() && b.x.is_finite() && b.y.is_finite()) {
        return None;
    }
    let d = b - a;
    let (mut t0, mut t1) = (0.0f32, 1.0f32);
    for (p, q) in [(-d.x, a.x - rect.min.x), (d.x, rect.max.x - a.x), (-d.y, a.y - rect.min.y), (d.y, rect.max.y - a.y)] {
        if p == 0.0 {
            if q < 0.0 {
                return None;
            }
        } else {
            let r = q / p;
            if p < 0.0 {
                t0 = t0.max(r);
            } else {
                t1 = t1.min(r);
            }
        }
    }
    (t0 <= t1).then(|| [a + d * t0, a + d * t1])
}

impl Keys {
    /// What Delete, Ctrl+Z or Ctrl+Y asked for.
    fn act(&self) -> Option<Act> {
        match (self.delete, self.undo) {
            (true, _) => Some(Act::Delete),
            (false, Some(true)) => Some(Act::Undo),
            (false, Some(false)) => Some(Act::Redo),
            (false, None) => None,
        }
    }
}

/// `Shape::dashed_line` for a path that may reach far outside the visible area `clip`: zoomed in
/// on a detail, a guide or a selected object is millions of points long on screen, and a dash
/// every few points of it would take the memory (and, past what an `f32` can step along, never
/// end). Such a path is cut to what is near `clip` first, each stretch dashed on its own.
pub(crate) fn clipped_dashes(clip: Rect, path: &[Pos2], stroke: impl Into<Stroke>, dash: f32, gap: f32) -> Vec<Shape> {
    let near = clip.expand(DASH_MARGIN);
    let stroke = stroke.into();
    if !(near.min.x.is_finite() && near.min.y.is_finite() && near.max.x.is_finite() && near.max.y.is_finite()) {
        return Vec::new();
    }
    if path.iter().all(|p| near.contains(*p)) {
        return Shape::dashed_line(path, stroke, dash, gap);
    }
    path.windows(2)
        .filter_map(|w| match w {
            [a, b] => clip_segment(near, *a, *b),
            _ => None,
        })
        .flat_map(|piece| Shape::dashed_line(&piece, stroke, dash, gap))
        .collect()
}

/// What the keys asked for in one frame.
struct Keys {
    /// Enter or Space: end (or repeat) the command.
    enter: bool,
    /// The drawing Esc kept (a command cancelled half way that had already changed it).
    kept: Option<Drawing>,
    /// Delete: remove the selection.
    delete: bool,
    /// Ctrl+Z (true) or Ctrl+Y / Ctrl+Shift+Z (false): undo or redo in the drawing.
    undo: Option<bool>,
}

/// Keys, when free (`keys_free`: not while a menu is open or a field of the pane has the keyboard):
/// Esc cancels, Enter or Space ends (or repeats), F8 Ortho, Delete removes the selection, Ctrl+A
/// selects all, Shift+Space steps through the objects under the pointer.
fn key_input(ed: &mut CadEditor, ui: &mut Ui, view: View, (keys_free, typing_text): (bool, bool), (hovering, tol): (Option<Pos2>, f64)) -> Keys {
    let mut kept_on_escape: Option<Drawing> = None;
    let mut delete = false;
    let (shift_space, space) = if keys_free && ed.command.trim().is_empty() && !typing_text {
        ui.input_mut(|i| {
            let s = i.consume_key(egui::Modifiers::SHIFT, egui::Key::Space);
            let n = i.consume_key(egui::Modifiers::NONE, egui::Key::Space);
            if s || n {
                i.events.retain(|e| !matches!(e, egui::Event::Text(t) if t.trim().is_empty()));
            }
            (s, n)
        })
    } else {
        (false, false)
    };
    let (esc, enter, f8, del) = ui.input(|i| {
        (i.key_pressed(egui::Key::Escape), i.key_pressed(egui::Key::Enter), i.key_pressed(egui::Key::F8), i.key_pressed(egui::Key::Delete))
    });
    let (esc, enter, f8, del) = if keys_free { (esc, enter || space, f8, del) } else { (false, false, false, false) };
    if shift_space && let Some(h) = hovering {
        let list = ed.drawing.hits(view.to_drawing(h), tol);
        if list.len() > 1 {
            ed.cycle += 1;
            ed.cycle_at = Some(h);
            ed.found = format!("{} {} {} {} ({})", tl!("cycle:"), ed.cycle % list.len() + 1, tl!("of"), list.len(), tl!("click to pick it"));
        }
    }
    if f8 {
        ed.ortho = !ed.ortho;
    }
    if keys_free && ui.input(|i| i.key_pressed(egui::Key::A) && i.modifiers.command) && ed.command.is_empty() {
        ed.pick_into((0..ed.drawing.entities.len()).collect(), false);
    }
    if esc {
        if let Some(kept) = ed.escape() {
            kept_on_escape = Some(kept);
        }
        ed.command.clear();
    }
    if del && ed.command.is_empty() {
        delete = true;
    }
    // Ctrl+Z, Ctrl+Y and Ctrl+Shift+Z undo and redo in the drawing: taken here, before the
    // command line (a text box, which would keep them for its own text) when nothing is typed
    // there.
    let undo = if keys_free && ed.command.is_empty() {
        ui.input_mut(|i| {
            let redo = i.consume_key(egui::Modifiers::COMMAND | egui::Modifiers::SHIFT, egui::Key::Z)
                || i.consume_key(egui::Modifiers::COMMAND, egui::Key::Y);
            if redo { Some(false) } else { i.consume_key(egui::Modifiers::COMMAND, egui::Key::Z).then_some(true) }
        })
    } else {
        None
    };
    Keys { enter, kept: kept_on_escape, delete, undo }
}

/// The object snaps in the status line, icons without labels (their names in tooltips): icon,
/// `ui.cadToggle` name, name, and whether it is on in `s`.
pub(crate) const SNAP_BUTTONS: [(&str, &str, &str); 9] = [
    ("cadSnapEnd", "snap.end", "Endpoint"),
    ("cadSnapMid", "snap.mid", "Midpoint"),
    ("cadSnapCenter", "snap.center", "Centre"),
    ("cadSnapInt", "snap.intersection", "Intersection"),
    ("cadSnapPerp", "snap.perpendicular", "Perpendicular"),
    ("cadSnapTan", "snap.tangent", "Tangent"),
    ("cadSnapQuad", "snap.quadrant", "Quadrant"),
    ("cadSnapNode", "snap.node", "Node"),
    ("cadSnapNear", "snap.nearest", "Nearest"),
];

/// The drawing aids beside the object snaps (what the CAD View tab held): icon, `ui.cadToggle`
/// name, tooltip.
pub(crate) const AID_BUTTONS: [(&str, &str, &str); 3] = [
    ("cadSnap", "snap", "Snap: to the object snaps and the grid"),
    ("cadGrid", "grid", "Grid"),
    ("cadOrtho", "ortho", "Ortho: lines level or plumb (F8)"),
];

/// Whether the drawing aid or object snap `what` (an [`AID_BUTTONS`] or [`SNAP_BUTTONS`] name)
/// is on.
pub(crate) fn toggle_on(ed: &CadEditor, what: &str) -> bool {
    match what {
        "snap" => ed.snap,
        "grid" => ed.grid,
        "ortho" => ed.ortho,
        _ => snap_on(&ed.snaps, what),
    }
}

/// Whether the object snap `what` (a [`SNAP_BUTTONS`] name) is on.
pub(crate) fn snap_on(s: &Snaps, what: &str) -> bool {
    match what {
        "snap.end" => s.end,
        "snap.mid" => s.mid,
        "snap.center" => s.center,
        "snap.intersection" => s.intersection,
        "snap.perpendicular" => s.perpendicular,
        "snap.tangent" => s.tangent,
        "snap.quadrant" => s.quadrant,
        "snap.node" => s.node,
        "snap.nearest" => s.nearest,
        _ => false,
    }
}

/// The object snaps menu of the status line's Snap arrow: Snap itself, each object snap on or
/// off (with its icon), all on or all off.
fn snap_menu(ed: &CadEditor, ui: &mut Ui) -> Option<Act> {
    let mut out = None;
    ui.set_min_width(200.0);
    let mut snap = ed.snap;
    if ui.checkbox(&mut snap, tl!("Snap")).clicked() {
        out = Some(Act::Toggle("snap"));
    }
    ui.separator();
    for (icon, what, name) in SNAP_BUTTONS {
        ui.horizontal(|ui| {
            let t = crate::theme::Tokens::get(ui.ctx());
            let (r, _) = ui.allocate_exact_size(vec2(16.0, 16.0), Sense::hover());
            crate::icons::paint(ui.painter(), r, icon, t.icon, t.accent);
            let mut on = snap_on(&ed.snaps, what);
            if ui.checkbox(&mut on, tl!(name)).clicked() {
                out = Some(Act::Toggle(what));
            }
        });
    }
    ui.separator();
    ui.horizontal(|ui| {
        if ui.button(tl!("All on")).clicked() {
            out = Some(Act::AllSnaps(true));
        }
        if ui.button(tl!("All off")).clicked() {
            out = Some(Act::AllSnaps(false));
        }
    });
    out
}

/// A toggle in the status line (`on`: Some), or a button (None): its icon, filled with the
/// selection colour when on, its name (and state) in the tooltip. Returns whether it was clicked.
fn snap_button(ui: &mut Ui, icon: &str, name: &str, on: Option<bool>) -> bool {
    let t = crate::theme::Tokens::get(ui.ctx());
    let (r, resp) = ui.allocate_exact_size(vec2(22.0, 20.0), Sense::click());
    let checked = on == Some(true);
    if checked {
        ui.painter().rect_filled(r, 3.0, ui.visuals().selection.bg_fill.gamma_multiply(0.55));
        ui.painter().rect_stroke(r, 3.0, Stroke::new(1.0, t.accent), egui::StrokeKind::Inside);
    } else if resp.hovered() {
        ui.painter().rect_filled(r, 3.0, t.hover);
    }
    let ink = if checked || on.is_none() { t.icon } else { t.icon.gamma_multiply(0.6) };
    crate::icons::paint(ui.painter(), Rect::from_center_size(r.center(), vec2(16.0, 16.0)), icon, ink, t.accent);
    let tip = match on {
        Some(true) => format!("{}: {}", tl!(name), tl!("on")),
        Some(false) => format!("{}: {}", tl!(name), tl!("off")),
        None => tl!(name).to_string(),
    };
    resp.on_hover_text(tip).clicked()
}

/// The status line: the prompt, then the pointer's coordinates or, with a base point, its
/// distance, angle, Δx and Δy; layer and unit; the drawing aids (Snap, Grid, Ortho) as icon
/// toggles, Snap's arrow with the object snaps (to save room), and Zoom Fit. Returns what a
/// click there asks for.
fn status_line(ed: &CadEditor, ui: &mut Ui, cursor: Option<Pt>, base: Option<Pt>) -> Option<Act> {
    let mut clicked = None;
    let mut prompt = if ed.message.is_empty() { ed.prompt() } else { tl!(&ed.message).to_string() };
    if !ed.found.is_empty() && ed.message.is_empty() {
        prompt = format!("{}   [{}]", prompt, ed.found);
    }
    let hover_prompt = prompt.clone();
    // Lengths in the input unit (the drawing's own unit is internal).
    let units = strix_cad::Units::of(&ed.drawing);
    let mut coords = cursor.map(|p| format!("{:.3}, {:.3}", units.shown(p.x), units.shown(p.y))).unwrap_or_default();
    // From the base point: distance, angle (exact, from the kernel), Δx, Δy.
    if let (Some(b), Some(p)) = (base, cursor) {
        let v = p.minus(b);
        coords = format!(
            "{} {:.4}  {} {:.4}°  Δx {:.4}  Δy {:.4}   {coords}",
            tl!("Distance"),
            units.shown(v.len()),
            tl!("Angle"),
            kernel::deg(kernel::direction(v)),
            units.shown(v.x),
            units.shown(v.y)
        );
    }
    // The flags at the right; the prompt in the space left, cut short if it must be.
    ui.horizontal(|ui| {
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            // The object snaps at the far right, in their order reading left to right.
            ui.spacing_mut().item_spacing.x = 2.0;
            if snap_button(ui, "cadFit", "Zoom Fit", None) {
                clicked = Some(Act::Fit);
            }
            ui.add_space(6.0);
            for (icon, what, name) in AID_BUTTONS.iter().rev() {
                // Snap's arrow, at its right: a menu of the object snaps, each on or off.
                if *what == "snap" {
                    let r = ui.menu_button(egui::RichText::new("▾").size(15.0), |ui| {
                        if let Some(a) = snap_menu(ed, ui) {
                            clicked = Some(a);
                        }
                    });
                    r.response.on_hover_text(tl!("Object snap settings"));
                }
                if snap_button(ui, icon, name, Some(toggle_on(ed, what))) {
                    clicked = Some(Act::Toggle(what));
                }
            }
            ui.add_space(8.0);
            ui.spacing_mut().item_spacing.x = 6.0;
            constraints::status(ed, ui);
            let once = match ed.snap_once {
                Some(Some(k)) => format!("{}: {}   ", tl!("Next point"), tl!(snap_name(k))),
                Some(None) => format!("{}: {}   ", tl!("Next point"), tl!("no snap")),
                None => String::new(),
            };
            ui.label(
                egui::RichText::new(format!(
                    "{once}{coords}   {} {}   {} {}",
                    tl!("Layer:"),
                    ed.current_layer,
                    tl!("Unit:"),
                    // The unit lengths are shown and typed in (the drawing's own is internal).
                    strix_cad::Units::of(&ed.drawing).input.symbol()
                ))
                .weak(),
            );
            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                ui.add(egui::Label::new(egui::RichText::new(prompt).strong()).truncate()).on_hover_text(&hover_prompt);
            });
        });
    });
    clicked
}

/// Runs what was typed in the command line with Enter: a point for a hot grip, a selection
/// option, a tool, a value, a length or a point. Returns the drawing an operation finished and
/// an action for the app (Undo at the idle prompt).
fn run_typed(ed: &mut CadEditor, cursor: Option<Pt>, typing_text: bool) -> (Option<Drawing>, Option<Act>) {
    let mut finished: Option<Drawing> = None;
    let mut act: Option<Act> = None;
    let typed = std::mem::take(&mut ed.command);
    let typed = typed.trim();
    let option = SelectOption::parse(typed);
    if let Some((i, g, from)) = ed.grip.filter(|_| !typed.is_empty()) {
        // A typed point places the hot grip; `@dx,dy` is from where it was.
        match parse_point_in(typed, Some(from), cursor, strix_cad::Units::of(&ed.drawing)) {
            Ok(p) => {
                let mut d = ed.drawing.clone();
                ed.grip = None;
                if d.move_grip(i, g, p) {
                    ed.snap_once = None;
                    finished = Some(d);
                }
            }
            Err(e) => ed.message = e.to_string(),
        }
    } else if typed.is_empty() {
        finished = ed.enter();
    } else if ed.picking || ed.poly.is_some() {
        // A command asking for objects takes the selection options.
        match option {
            Some(o) => ed.run_option(o),
            None => ed.message = format!("{} {typed}", tl!("Unknown selection option:")),
        }
    } else if constraints::typed(ed, typed) {
        // A driving dimension's value.
    } else if blocks::typed(ed, typed) {
        // B: Create Block, I: Insert Block (at the idle prompt).
    } else if series::typed_option(ed, typed) {
        // How a rectangular array is spaced (before the tools: S is not Stretch here).
    } else if let Some(tool) = Tool::parse(&typed.to_lowercase()).filter(|_| ed.points.is_empty() || ed.tool == Tool::Select) {
        ed.set_tool(tool);
    } else if let Some(o) = option.filter(|_| ed.tool == Tool::Select && ed.points.is_empty()) {
        // At the idle prompt U undoes the last command, as in AutoCAD.
        if o == SelectOption::Undo { act = Some(Act::Undo) } else { ed.run_option(o) }
    } else if typing_text {
        finished = add_text(ed, typed);
    } else if ed.tool == Tool::Polyline && typed.eq_ignore_ascii_case("c") {
        finished = close_polyline(ed);
    } else if ed.tool == Tool::Circle(CircleMode::Radius) && ed.points.len() == 1 && typed.eq_ignore_ascii_case("d") {
        // `d` after the centre: the diameter instead of the radius.
        ed.tool = Tool::Circle(CircleMode::Diameter);
    } else if typed_counts(ed, typed) {
        // Columns × rows for a rectangular array.
    } else if series::typed_pitch(ed, typed) {
        // The spacing of a rectangular array.
    } else if let Some(result) = typed_value(ed, typed) {
        finished = result;
    } else if let Some(v) = strix_cad::parse_length(typed, strix_cad::Units::of(&ed.drawing)).filter(|_| takes_size(ed))
        && let Some(&last) = ed.points.last()
    {
        // A radius or diameter typed: the point that far from the last one.
        finished = feed(ed, last.plus(Pt::new(v.abs(), 0.0)), None);
        ed.snap_once = None;
    } else {
        match parse_point_in(typed, ed.points.last().copied(), cursor, strix_cad::Units::of(&ed.drawing)) {
            Ok(p) => {
                finished = feed(ed, p, None);
                ed.snap_once = None;
            }
            Err(e) => ed.message = e.to_string(),
        }
    }
    (finished, act)
}

/// Grips: a click takes one (hot), the next point places it; a drag from one places it where it
/// is released. Like AutoCAD and Allplan, the point snaps and follows Ortho. Returns whether the
/// click went to a grip, and the drawing a placed grip made.
fn grip_input(
    ed: &mut CadEditor,
    resp: &egui::Response,
    alt: bool,
    hover_grip: Option<(usize, Grip, Pt, Pos2)>,
    cursor: Option<Pt>,
) -> (bool, Option<Drawing>) {
    let mut grip_done: Option<Drawing> = None;
    if resp.drag_started_by(egui::PointerButton::Primary)
        && !alt
        && ed.grip.is_none()
        && let Some((i, g, at, _)) = hover_grip
    {
        ed.grip = Some((i, g, at));
        ed.grip_drag = true;
    }
    if ed.grip_drag && resp.drag_stopped() {
        ed.grip_drag = false;
        if let (Some((i, g, _)), Some(p)) = (ed.grip.take(), cursor) {
            let mut d = ed.drawing.clone();
            if d.move_grip(i, g, p) {
                grip_done = Some(d);
            }
        }
    }
    let grip_click = resp.clicked_by(egui::PointerButton::Primary) && (ed.grip.is_some() || hover_grip.is_some());
    if grip_click {
        match (ed.grip.take(), cursor) {
            (Some((i, g, _)), Some(p)) => {
                let mut d = ed.drawing.clone();
                if d.move_grip(i, g, p) {
                    grip_done = Some(d);
                } else {
                    ed.message = tl!("That would make the object degenerate").to_string();
                }
            }
            (None, _) => ed.grip = hover_grip.map(|(i, g, at, _)| (i, g, at)),
            _ => {}
        }
    }
    (grip_click, grip_done)
}

/// Selecting: a click adds (Shift removes), a click on empty space starts a two-click window, a
/// drag from empty space is a lasso, a fence or polygon takes clicked vertices.
fn select_input(
    ed: &mut CadEditor,
    resp: &egui::Response,
    view: View,
    (hover, hover_grip): (Option<Pos2>, Option<(usize, Grip, Pt, Pos2)>),
    tol: f64,
    removing: bool,
) {
    if resp.drag_started_by(egui::PointerButton::Primary)
        && hover_grip.is_none()
        && ed.poly.is_none()
        && ed.win.is_none()
        && let Some(p) = resp.interact_pointer_pos()
    {
        ed.lasso = vec![p];
    }
    if !ed.lasso.is_empty()
        && resp.dragged_by(egui::PointerButton::Primary)
        && let Some(h) = hover
        && ed.lasso.last().is_some_and(|l| l.distance(h) > 3.0)
        && ed.lasso.len() < 4000
    {
        ed.lasso.push(h);
    }
    if resp.drag_stopped() && !ed.lasso.is_empty() {
        let path = std::mem::take(&mut ed.lasso);
        // The first move decides: to the right whole objects, to the left touched too.
        if let Some(&first) = path.first()
            && path.len() >= 3
        {
            let crossing = path.iter().find(|q| (q.x - first.x).abs() > 2.0).is_some_and(|q| q.x < first.x);
            let poly: Vec<Pt> = path.iter().map(|&q| view.to_drawing(q)).collect();
            let ids = ed.drawing.in_polygon(&poly, crossing);
            ed.pick_into(ids, removing);
        }
    }
    if resp.clicked_by(egui::PointerButton::Primary)
        && let Some(h) = hover
    {
        let raw = view.to_drawing(h);
        if let Some((_, pts)) = ed.poly.as_mut() {
            if pts.len() < 500 {
                pts.push(raw);
            }
        } else if let Some(w) = ed.win.take() {
            let ids = ed.drawing.in_box(w, raw, raw.x < w.x);
            ed.pick_into(ids, removing);
        } else if !ed.click_select(raw, h, tol, removing) {
            ed.win = Some(raw);
            ed.found.clear();
        }
    }
}

/// The right button: the context menu (with Shift while a point is asked for, the snap menu);
/// with a polygon in progress, it closes the polygon (returns true then).
fn right_click(
    ed: &mut CadEditor,
    resp: &egui::Response,
    view: View,
    hover: Option<Pos2>,
    (shift, selecting): (bool, bool),
    tol: f64,
    removing: bool,
) -> bool {
    let mut closed_poly = false;
    if resp.secondary_clicked() {
        if ed.poly.is_some() {
            ed.finish_poly(removing);
            closed_poly = true;
        } else {
            ed.menu_at = hover.map(|h| view.to_drawing(h));
            ed.menu_point = shift && !selecting;
            // With nothing selected, a right-click on an object selects it (AutoCAD).
            if ed.tool == Tool::Select
                && ed.selection.is_empty()
                && ed.grip.is_none()
                && let Some(h) = hover
            {
                let list = ed.drawing.hits(view.to_drawing(h), tol);
                if let Some(&i) = list.get(ed.cycle % list.len().max(1)) {
                    ed.pick_into(vec![i], false);
                }
            }
        }
    }
    closed_poly
}

/// The point the pointer at `h` stands for: snapped to the geometry or the grid (only when a
/// point is asked for, not `free`), then held level or plumb from `base` by Ortho.
fn pointer_point(ed: &CadEditor, view: View, h: Pos2, free: bool, base: Option<Pt>) -> (Option<(Pt, SnapKind)>, Pt) {
    let mut snapped: Option<(Pt, SnapKind)> = None;
    let raw = view.to_drawing(h);
    let snaps = match ed.snap_once {
        Some(Some(k)) => Some(only(k)),
        Some(None) => None,
        None => ed.snap.then_some(ed.snaps),
    };
    if !free && let Some(on) = snaps {
        // Exact snaps from the geometry kernel: ends, midpoints, centres, nodes,
        // quadrants, intersections, perpendiculars and tangents from the base point.
        snapped = ed.drawing.snap(raw, 10.0 / ed.zoom, base, &on);
        // The underlay's geometry snaps too (the point of tracing over it): the nearer wins.
        if let Some((u, _)) = &ed.underlay
            && let Some(q) = u.snap(raw, 10.0 / ed.zoom, base, &on)
            && snapped.is_none_or(|(p, _)| q.0.minus(raw).len() < p.minus(raw).len())
        {
            snapped = Some(q);
        }
    }
    let mut p = snapped.map_or(raw, |(p, _)| p);
    if !free && snapped.is_none() && ed.grid && ed.snap && ed.snap_once.is_none() {
        let step = grid_step(ed.zoom);
        let g = Pt::new((raw.x / step).round() * step, (raw.y / step).round() * step);
        if view.to_screen(g).distance(h) <= 6.0 {
            p = g;
        }
    }
    // Ortho holds the point level or plumb from the base, unless an object snap holds it.
    if !free
        && ed.ortho
        && snapped.is_none()
        && let Some(last) = base
    {
        let d = p.minus(last);
        p = if d.x.abs() >= d.y.abs() { Pt::new(p.x, last.y) } else { Pt::new(last.x, p.y) };
    }
    (snapped, p)
}

/// The cursor at `s` tells the state, as in AutoCAD: idle, the crosshair with the pickbox; asking
/// for a point, the crosshair; asking for objects, the pickbox (in the accent over something
/// to pick). A snap shows its marker and name.
fn paint_cursor(
    ed: &CadEditor,
    painter: &egui::Painter,
    s: Pos2,
    selecting: bool,
    over_pick: bool,
    snapped: Option<(Pt, SnapKind)>,
    accent: Color32,
) {
    let hair = Stroke::new(1.0, Color32::from_gray(90));
    if !ed.picking || !selecting {
        painter.line_segment([pos2(s.x - 14.0, s.y), pos2(s.x + 14.0, s.y)], hair);
        painter.line_segment([pos2(s.x, s.y - 14.0), pos2(s.x, s.y + 14.0)], hair);
    }
    if selecting {
        let pick = if over_pick { Stroke::new(1.4, accent) } else { hair };
        painter.rect_stroke(Rect::from_center_size(s, vec2(8.0, 8.0)), 0.0, pick, egui::StrokeKind::Middle);
    }
    if let Some((_, kind)) = snapped {
        snap_marker(painter, s, kind);
        painter.text(
            pos2(s.x + 10.0, s.y - 10.0),
            Align2::LEFT_BOTTOM,
            tl!(snap_name(kind)),
            FontId::proportional(11.0),
            Color32::from_rgb(0xB4, 0x53, 0x09),
        );
    }
}

/// The selection as Move, Copy, Scale, Rotate or Mirror would leave it with `p` as the next
/// point (after the base point): dashed in the accent colour, as a hot grip's ghost, dimensions
/// with their distance's parts.
fn paint_transform_ghost(ed: &CadEditor, painter: &egui::Painter, view: View, p: Pt, accent: Color32) {
    let [base] = ed.points.as_slice() else { return };
    if ed.selection.is_empty() || ed.picking {
        return;
    }
    let d = p.minus(*base);
    let mut ghost = ed.drawing.clone();
    match ed.tool {
        Tool::Move | Tool::Copy => ghost.translate(&ed.selection, d),
        Tool::Scale => {
            let k = d.len();
            if !(k.is_finite() && k > 1e-9) {
                return;
            }
            ghost.transform(&ed.selection, &strix_cad::Affine::scaling(*base, k));
        }
        Tool::Rotate => {
            if d.len() <= 1e-9 {
                return;
            }
            ghost.transform(&ed.selection, &strix_cad::Affine::rotation(*base, kernel::deg(kernel::direction(d))));
        }
        Tool::Mirror => match strix_cad::Affine::mirror(*base, p) {
            Some(m) => ghost.transform(&ed.selection, &m),
            None => return,
        },
        _ => return,
    }
    let units = strix_cad::Units::of(&ghost);
    for e in ed.selection.iter().filter_map(|&i| ghost.entities.get(i)) {
        for line in ghost.shape(e) {
            let screen: Vec<Pos2> = line.iter().map(|&q| view.to_screen(q)).collect();
            if screen.len() > 1 {
                painter.add(clipped_dashes(painter.clip_rect(), &screen, Stroke::new(1.5, accent), 5.0, 3.0));
            }
        }
        if let Some(parts) = ghost.dim_parts(e) {
            cad_dim_parts::paint(painter, |q| view.to_screen(q), &parts, units);
        }
    }
}

/// What the next click would do: a hot grip's band and ghost, the rubber band from the last
/// point, and a selection window, lasso or polygon in progress. `p` is the point in the drawing,
/// `s` its place on the screen and `h` the pointer.
fn paint_previews(ed: &CadEditor, painter: &egui::Painter, view: View, (p, s, h): (Pt, Pos2, Pos2), accent: Color32) {
    // A hot grip: the band from where it was, and the object as it would become.
    if let Some((i, g, from)) = ed.grip {
        let band = Stroke::new(1.2, accent);
        painter.line_segment([view.to_screen(from), s], band);
        let mut ghost = ed.drawing.clone();
        if ghost.move_grip(i, g, p)
            && let Some(e) = ghost.entities.get(i)
        {
            for line in ed.drawing.shape(e) {
                let screen: Vec<Pos2> = line.iter().map(|&q| view.to_screen(q)).collect();
                if screen.len() > 1 {
                    painter.add(clipped_dashes(painter.clip_rect(), &screen, Stroke::new(1.5, accent), 5.0, 3.0));
                }
            }
            // A dimension's distance as it would become, in its scaled and annotative parts.
            if let Some(parts) = ghost.dim_parts(e) {
                cad_dim_parts::paint(painter, |q| view.to_screen(q), &parts, strix_cad::Units::of(&ghost));
            }
        }
    }
    // Move, Copy, Scale, Rotate, Mirror after the base point: the selection as the next click
    // would leave it, following the pointer.
    paint_transform_ghost(ed, painter, view, p, accent);
    // A dimension being placed: as the next click would put it, with its distance's parts.
    let placing = match (ed.tool, ed.points.as_slice()) {
        (Tool::Dim(orient), &[a, b]) => Some(placed_dim(ed, orient, a, b, p)),
        (Tool::DimAngle, &[c, a, b]) => placed_angle(ed, c, a, b, p).ok(),
        _ => None,
    };
    if let Some(e) = placing.map(Entity::new) {
        for line in ed.drawing.shape(&e) {
            let screen: Vec<Pos2> = line.iter().map(|&q| view.to_screen(q)).collect();
            if screen.len() > 1 {
                painter.add(clipped_dashes(painter.clip_rect(), &screen, Stroke::new(1.5, accent), 5.0, 3.0));
            }
        }
        if let Some(parts) = ed.drawing.dim_parts(&e) {
            cad_dim_parts::paint(painter, |q| view.to_screen(q), &parts, strix_cad::Units::of(&ed.drawing));
        }
    }
    // Rubber band from the last point.
    if let Some(&last) = ed.points.last() {
        let band = Stroke::new(1.2, accent);
        let a = view.to_screen(last);
        match ed.tool {
            Tool::Rect | Tool::Stretch if ed.points.len() == 1 => {
                let r = Rect::from_two_pos(a, s);
                painter.rect_stroke(r, 0.0, band, egui::StrokeKind::Middle);
            }
            // The circle or line the next click would make.
            Tool::Circle(mode) => {
                let mut pts = ed.points.clone();
                pts.push(p);
                match circle_of(&ed.drawing, mode, &pts) {
                    Ok(Some((c, r))) => {
                        painter.circle_stroke(view.to_screen(c), (r * ed.zoom) as f32, band);
                    }
                    _ => {
                        painter.line_segment([a, s], band);
                    }
                }
            }
            // The arc the next click would make.
            Tool::Arc(mode) => {
                let mut pts = ed.points.clone();
                pts.push(p);
                match arc_of(mode, &pts) {
                    Ok(Some((c, r, start, end))) => {
                        let sweep = (end - start).rem_euclid(360.0);
                        let steps = 48usize;
                        let line: Vec<Pos2> = (0..=steps)
                            .map(|i| {
                                let a = (start + sweep * i as f64 / steps as f64).to_radians();
                                view.to_screen(Pt::new(c.x + r * a.cos(), c.y + r * a.sin()))
                            })
                            .collect();
                        painter.add(Shape::line(line, band));
                    }
                    _ => {
                        painter.line_segment([a, s], band);
                    }
                }
            }
            Tool::LineTan => {
                if let Ok((t1, t2)) = tangent_line(&ed.drawing, last, p) {
                    painter.line_segment([view.to_screen(t1), view.to_screen(t2)], band);
                }
            }
            _ => {
                painter.line_segment([a, s], band);
            }
        }
    }
    // A window (blue, whole objects) to the right; a crossing (green, dashed) to the left.
    let window_look = |crossing: bool| {
        if crossing {
            (Color32::from_rgba_unmultiplied(40, 160, 80, 30), Color32::from_rgb(0x16, 0xA3, 0x4A))
        } else {
            (Color32::from_rgba_unmultiplied(40, 90, 200, 30), Color32::from_rgb(0x25, 0x63, 0xEB))
        }
    };
    if let Some(w) = ed.win {
        let from = view.to_screen(w);
        let crossing = h.x < from.x;
        let (fill, edge) = window_look(crossing);
        let r = Rect::from_two_pos(from, h);
        painter.rect_filled(r, 0.0, fill);
        let corners = vec![r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom(), r.left_top()];
        if crossing {
            painter.add(clipped_dashes(painter.clip_rect(), &corners, Stroke::new(1.0, edge), 5.0, 3.0));
        } else {
            painter.add(Shape::line(corners, Stroke::new(1.0, edge)));
        }
    }
    if let Some(&first) = ed.lasso.first() {
        let crossing = ed.lasso.iter().find(|q| (q.x - first.x).abs() > 2.0).is_some_and(|q| q.x < first.x);
        let (_, edge) = window_look(crossing);
        let mut path = ed.lasso.clone();
        path.push(h);
        painter.add(Shape::closed_line(path, Stroke::new(1.0, edge)));
    }
    if let Some((mode, pts)) = &ed.poly {
        let mut path: Vec<Pos2> = pts.iter().map(|&q| view.to_screen(q)).collect();
        path.push(h);
        let (_, edge) = window_look(*mode == SelectOption::CPolygon);
        if *mode == SelectOption::Fence {
            painter.add(clipped_dashes(painter.clip_rect(), &path, Stroke::new(1.2, edge), 5.0, 3.0));
        } else {
            painter.add(Shape::closed_line(path, Stroke::new(1.2, edge)));
        }
    }
}

/// The sheet under the drawing: its grid, the picture's frame (the area outside shaded) and the
/// drawing as it renders.
fn paint_sheet(ed: &CadEditor, painter: &egui::Painter, view: View, unit: Color32) {
    let rect = view.rect;
    // Grid.
    if ed.grid {
        let step = grid_step(ed.zoom);
        let a = view.to_drawing(rect.left_bottom());
        let b = view.to_drawing(rect.right_top());
        let light = Stroke::new(0.5, Color32::from_gray(232));
        let mut x = (a.x / step).floor() * step;
        for _ in 0..400 {
            if x > b.x {
                break;
            }
            let s = view.to_screen(Pt::new(x, 0.0)).x;
            painter.line_segment([pos2(s, rect.top()), pos2(s, rect.bottom())], light);
            x += step;
        }
        let mut y = (a.y / step).floor() * step;
        for _ in 0..400 {
            if y > b.y {
                break;
            }
            let s = view.to_screen(Pt::new(0.0, y)).y;
            painter.line_segment([pos2(rect.left(), s), pos2(rect.right(), s)], light);
            y += step;
        }
        let o = view.to_screen(Pt::default());
        painter.line_segment([pos2(o.x, rect.top()), pos2(o.x, rect.bottom())], Stroke::new(0.8, Color32::from_gray(205)));
        painter.line_segment([pos2(rect.left(), o.y), pos2(rect.right(), o.y)], Stroke::new(0.8, Color32::from_gray(205)));
    }
    // The picture's frame (the drawing's size with its padding); the area outside it shaded.
    if ed.frame {
        let a = view.to_screen(paper_to_drawing(&ed.rendered, (0.0, 0.0)));
        let b = view.to_screen(paper_to_drawing(&ed.rendered, ed.rendered.size));
        let frame = Rect::from_two_pos(a, b);
        let shade = Color32::from_rgba_unmultiplied(60, 60, 60, 26);
        for r in [
            Rect::from_min_max(rect.min, pos2(rect.max.x, frame.min.y.max(rect.min.y))),
            Rect::from_min_max(pos2(rect.min.x, frame.max.y.min(rect.max.y)), rect.max),
            Rect::from_min_max(pos2(rect.min.x, frame.min.y.max(rect.min.y)), pos2(frame.min.x.max(rect.min.x), frame.max.y.min(rect.max.y))),
            Rect::from_min_max(pos2(frame.max.x.min(rect.max.x), frame.min.y.max(rect.min.y)), pos2(rect.max.x, frame.max.y.min(rect.max.y))),
        ] {
            if r.is_positive() {
                painter.rect_filled(r, 0.0, shade);
            }
        }
        painter.rect_stroke(frame, 0.0, Stroke::new(1.0, Color32::from_gray(150)), egui::StrokeKind::Middle);
    }
    // The space where the drawing sits (its column's width, down to the page's bottom margin),
    // from the picture's top left: a dashed guide, not a limit.
    if let Some(sp) = ed.space.filter(|_| ed.frame) {
        let a = view.to_screen(paper_to_drawing(&ed.rendered, (0.0, 0.0)));
        let b = view.to_screen(paper_to_drawing(&ed.rendered, (sp.width, sp.height)));
        let r = Rect::from_two_pos(a, b);
        let guide = Stroke::new(1.0, Color32::from_rgb(0x3B, 0x82, 0xC4));
        let corners = [r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom(), r.left_top()];
        for w in corners.windows(2) {
            painter.extend(clipped_dashes(painter.clip_rect(), w, guide, 6.0, 4.0));
        }
        painter.text(r.right_top() + vec2(-4.0, 4.0), Align2::RIGHT_TOP, tl!("Space here"), FontId::proportional(11.0), guide.color);
    }
    // The underlay, under the drawing.
    if let Some((_, r)) = &ed.underlay {
        paint_prims(r, ed.zoom, painter, view, unit);
    }
    // The drawing.
    if ed.student_preview {
        let student = ed.drawing.render_for(None, true, false);
        paint_prims(&student, ed.zoom, painter, view, unit);
    } else {
        paint_prims(&ed.rendered, ed.zoom, painter, view, unit);
    }
}

/// A line's width on the screen, points, from its width on paper (mm) and the screen points a
/// paper mm takes: true to the page at every zoom, as it prints, a hairline at the thinnest so
/// a far-off line still shows, and never wider than a lot of the screen.
fn stroke_px(width_mm: f64, px_per_mm: f64) -> f32 {
    const HAIRLINE: f32 = 0.5;
    let px = (width_mm * px_per_mm) as f32;
    if px.is_finite() { px.clamp(HAIRLINE, 200.0) } else { HAIRLINE }
}

/// The primitives of rendering `rd` on the sheet (each point back in drawing coordinates).
fn paint_prims(rd: &Rendered, zoom: f64, painter: &egui::Painter, view: View, unit: Color32) {
    let k = if rd.scale > 0.0 { rd.scale } else { 1.0 };
    for prim in &rd.prims {
        match prim {
            Prim::Path { pts, color, width, fill, .. } => {
                let to_screen = |q: &(f64, f64)| view.to_screen(paper_to_drawing(rd, *q));
                let stroke = Stroke::new(stroke_px(*width, zoom / k), rgb(*color));
                if *fill {
                    painter.add(Shape::convex_polygon(pts.iter().map(to_screen).collect(), rgb(*color), stroke));
                } else {
                    // Its linetype's dashes, as on the page (a solid path is one piece).
                    for piece in prim.pieces() {
                        painter.add(Shape::line(piece.iter().map(to_screen).collect(), stroke));
                    }
                }
            }
            Prim::Dot { at, r, color } => {
                painter.circle_filled(view.to_screen(paper_to_drawing(rd, *at)), (*r * zoom / k).clamp(2.0, 12.0) as f32, rgb(*color));
            }
            Prim::Text { at, text, height, anchor, color, angle, look } => {
                let size = ((*height / 0.7) * zoom / k).clamp(6.0, 200.0) as f32;
                let align = match anchor {
                    Anchor::BottomCenter | Anchor::BaselineCenter => Align2::CENTER_BOTTOM,
                    Anchor::TopCenter => Align2::CENTER_TOP,
                    Anchor::BaselineLeft => Align2::LEFT_BOTTOM,
                    Anchor::BaselineRight => Align2::RIGHT_BOTTOM,
                    Anchor::MiddleLeft => Align2::LEFT_CENTER,
                    Anchor::MiddleRight => Align2::RIGHT_CENTER,
                };
                let pos = view.to_screen(paper_to_drawing(rd, *at));
                let galley = painter.layout_job(text_job(text, size, rgb(*color), unit, look));
                // Turned about its anchor: counter-clockwise on paper is clockwise on the
                // screen (y down).
                let turn = if angle.is_finite() { -(angle.to_radians() as f32) } else { 0.0 };
                // A baseline anchor holds the text's baseline, as on the page, not its line's
                // bottom (below the descenders), so it sits in its box.
                let baseline = matches!(anchor, Anchor::BaselineLeft | Anchor::BaselineCenter | Anchor::BaselineRight)
                    .then(|| galley_baseline(&galley))
                    .flatten();
                let anchor_in = vec2(galley.size().x * align.x().to_factor(), baseline.unwrap_or(galley.size().y * align.y().to_factor()));
                let rot = egui::emath::Rot2::from_angle(turn);
                painter.add(egui::epaint::TextShape::new(pos - rot * anchor_in, galley, rgb(*color)).with_angle(rot.angle()));
            }
        }
    }
}

/// The selection, highlighted; the objects the Properties pane works on (when not all of the
/// selection) in orange.
fn paint_selection(ed: &CadEditor, painter: &egui::Painter, view: View, accent: Color32) {
    let (_, scope) = ed.focus.scope(&ed.drawing, &ed.selection);
    let partial = scope.len() < ed.selection.len();
    let orange = Color32::from_rgb(0xEA, 0x58, 0x0C);
    for &i in &ed.selection {
        let color = if partial && scope.contains(&i) { orange } else { accent };
        if let Some(e) = ed.drawing.entities.get(i) {
            for line in ed.drawing.shape(e) {
                let screen: Vec<Pos2> = line.iter().map(|&p| view.to_screen(p)).collect();
                if let [only] = screen.as_slice() {
                    painter.circle_stroke(*only, 5.0, Stroke::new(2.0, color));
                } else {
                    if partial && scope.contains(&i) {
                        painter.add(Shape::line(screen.clone(), Stroke::new(6.0, color.gamma_multiply(0.3))));
                    }
                    painter.add(clipped_dashes(painter.clip_rect(), &screen, Stroke::new(2.5, color), 6.0, 3.0));
                }
            }
        }
    }
    // Grips of the selection: idle, under the pointer, or taken (hot).
}

/// The selected dimensions' distances in their two parts (docs/cad.md): the reference line or
/// arc at the scaled distance, the scaled and the annotative stretch. Not the one a hot grip is
/// dragging while the pointer is on the sheet: its preview shows them as they would become.
fn paint_dim_parts(ed: &CadEditor, painter: &egui::Painter, view: View, previewing: bool) {
    if ed.selection.len() > MAX_GRIPPED {
        return;
    }
    for &i in &ed.selection {
        if previewing && ed.grip.is_some_and(|(g, _, _)| g == i) {
            continue;
        }
        if let Some(parts) = ed.drawing.entities.get(i).and_then(|e| ed.drawing.dim_parts(e)) {
            cad_dim_parts::paint(painter, |q| view.to_screen(q), &parts, strix_cad::Units::of(&ed.drawing));
        }
    }
}

/// Grips of the selection: idle, under the pointer, or taken (hot).
fn paint_grips(ed: &CadEditor, painter: &egui::Painter, grips: &[(usize, Grip, Pt, Pos2)], hovering: Option<Pos2>) {
    for &(i, g, _, at) in grips {
        let hot = ed.grip.is_some_and(|(hi, hg, _)| hi == i && hg == g);
        let under = hovering.is_some_and(|h| at.distance(h) <= GRIP_HIT);
        let fill = if hot {
            Color32::from_rgb(0xE1, 0x1D, 0x48)
        } else if under {
            Color32::from_rgb(0x2D, 0xD4, 0xBF)
        } else {
            Color32::from_rgb(0x0F, 0x76, 0x6E)
        };
        let r = Rect::from_center_size(at, vec2(2.0 * GRIP_HALF, 2.0 * GRIP_HALF));
        painter.rect_filled(r, 0.0, fill);
        painter.rect_stroke(r, 0.0, Stroke::new(1.0, Color32::WHITE), egui::StrokeKind::Outside);
    }
}

/// The drawing with `e` added.
fn with(ed: &CadEditor, mut e: Entity) -> Option<Drawing> {
    let mut d = ed.drawing.clone();
    // New objects go on the current layer.
    if d.layers.iter().any(|l| l.name == ed.current_layer) {
        e.layer = ed.current_layer.clone();
    }
    // New texts take the current text style, new dimensions the current dimension style.
    e.style = match e.kind {
        Kind::Text { .. } => d.current_text_style.clone(),
        Kind::Dim { .. } | Kind::Angle { .. } | Kind::Level { .. } => d.current_dim_style.clone(),
        _ => e.style,
    };
    // Hatches go behind everything else, as they fill around it.
    let hatch = matches!(e.kind, Kind::Strip { .. } | Kind::Hatch { .. });
    d.add(e).ok()?;
    if hatch {
        d.reorder(&[d.entities.len().saturating_sub(1)], Order::Back);
    }
    Some(d)
}

fn pt(p: Pt) -> P {
    P(Num::new(p.x), Num::new(p.y))
}

/// A drawing text laid out for the canvas: a parameter's symbol in italics, its subscript
/// smaller and lowered, a missing parameter in red (`strix_cad::spans`).
/// On screen a text style's bold is the interface's semibold and its italic slanted; its font
/// family shows on the page and in print, where the document's fonts are.
fn text_job(text: &str, size: f32, color: Color32, unit: Color32, look: &strix_cad::TextLook) -> egui::text::LayoutJob {
    let mut job = egui::text::LayoutJob::default();
    for p in strix_cad::spans(text) {
        let sub = p.sub;
        let px = if sub { size * 0.7 } else { size };
        let font = if look.bold { FontId::new(px, egui::FontFamily::Name("semibold".into())) } else { FontId::proportional(px) };
        let format = egui::TextFormat {
            font_id: font,
            color: match p.kind {
                strix_cad::SpanKind::Missing => rgb(strix_cad::MISSING_COLOR),
                strix_cad::SpanKind::Unit => unit,
                strix_cad::SpanKind::Plain => color,
            },
            italics: p.symbol || look.italic,
            // A subscript's line, shorter than the text's, sits at the bottom: the subscript drops.
            line_height: sub.then_some(size * 0.6),
            ..Default::default()
        };
        job.append(&p.text, 0.0, format);
    }
    job
}

/// How far below the galley's top its first line's baseline is, px: the baseline of its
/// largest characters (a subscript's drops below it).
fn galley_baseline(galley: &egui::Galley) -> Option<f32> {
    let row = galley.rows.first()?;
    let glyph = row.row.glyphs.iter().filter(|g| g.font_height.is_finite()).max_by(|a, b| a.font_height.total_cmp(&b.font_height))?;
    let y = row.pos.y + glyph.pos.y;
    (y.is_finite() && y >= 0.0).then_some(y)
}

/// The size texts are measured at, px: large enough for their widths to be the font's own.
const MEASURE_PX: f32 = 100.0;

/// Measures the drawing's texts as they are drawn (filled, in their font, bold and italic), so
/// they are picked and gripped at their real size ([`strix_cad::TextWidths`]). The layouts are
/// cached by egui: a frame measures again only what changed.
fn measure_texts(ed: &mut CadEditor, painter: &egui::Painter) {
    if ed.rendered.texts.is_empty() {
        return;
    }
    let texts: std::collections::HashMap<&str, &Entity> =
        ed.drawing.entities.iter().filter(|e| matches!(e.kind, Kind::Text { .. })).map(|e| (e.id.as_str(), e)).collect();
    let mut measured = Vec::new();
    for (id, shown) in ed.rendered.texts.iter().take(strix_cad::MAX_ENTITIES) {
        let Some(e) = texts.get(id.as_str()) else { continue };
        let Kind::Text { value, .. } = &e.kind else { continue };
        let look = ed.drawing.text_look(e.style.as_deref());
        let galley = painter.layout_job(text_job(shown, MEASURE_PX, Color32::BLACK, Color32::BLACK, &look));
        measured.push((id.clone(), value.clone(), f64::from(galley.size().x / MEASURE_PX)));
    }
    for (id, value, ems) in measured {
        ed.drawing.text_widths.set(&id, &value, ems);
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
fn typed_value(ed: &mut CadEditor, typed: &str) -> Option<Option<Drawing>> {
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
fn immediate(ed: &mut CadEditor) -> Option<Drawing> {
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
fn typed_counts(ed: &mut CadEditor, typed: &str) -> bool {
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
fn edited(ed: &mut CadEditor, edit: impl FnOnce(&mut Drawing) -> Result<(), String>) -> Option<Drawing> {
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
fn picked_path(ed: &CadEditor, p: Pt) -> Option<usize> {
    let tol = 8.0 / ed.zoom.max(1e-9);
    ed.drawing.nearest_path(p).filter(|&(_, d)| d <= tol).map(|(i, _)| i)
}

/// The next input is a size (a circle's radius or diameter, an arc's radius): a number typed is
/// that distance.
fn takes_size(ed: &CadEditor) -> bool {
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
fn circle_of(d: &Drawing, mode: CircleMode, pts: &[Pt]) -> Result<Option<(Pt, f64)>, &'static str> {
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
fn arc_of(mode: ArcMode, pts: &[Pt]) -> Result<Option<(Pt, f64, f64, f64)>, &'static str> {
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
fn tangent_line(d: &Drawing, p1: Pt, p2: Pt) -> Result<(Pt, Pt), &'static str> {
    let (c1, c2) = (picked_curve(d, p1)?, picked_curve(d, p2)?);
    kernel::line_tan_tan(&c1, p1, &c2, p2).ok_or("Pick two circles or arcs apart from each other")
}

/// The linear dimension from `a` to `b` with its line through `at` (past the farther point
/// along the normal): the distance in the drawing (scaled) or on paper (annotative), as the
/// style places it.
fn placed_dim(ed: &CadEditor, orient: Orient, a: Pt, b: Pt, at: Pt) -> Kind {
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
fn placed_angle(ed: &CadEditor, c: Pt, mut a: Pt, mut b: Pt, at: Pt) -> Result<Kind, &'static str> {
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
fn feed(ed: &mut CadEditor, p: Pt, _text: Option<&str>) -> Option<Drawing> {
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
fn finish(ed: &mut CadEditor) -> Option<Drawing> {
    if ed.tool == Tool::Polyline && ed.points.len() >= 2 {
        let pts = ed.points.iter().map(|&p| pt(p)).collect();
        return with(ed, Entity::new(Kind::Polyline { pts, bulges: Vec::new(), closed: false }));
    }
    None
}

fn close_polyline(ed: &mut CadEditor) -> Option<Drawing> {
    if ed.points.len() < 3 {
        ed.message = "A closed polyline needs three points".into();
        return None;
    }
    let pts = ed.points.iter().map(|&p| pt(p)).collect();
    ed.points.clear();
    with(ed, Entity::new(Kind::Polyline { pts, bulges: Vec::new(), closed: true }))
}

fn add_text(ed: &mut CadEditor, text: &str) -> Option<Drawing> {
    let p = *ed.points.first()?;
    ed.points.clear();
    // New texts take the current text style's height (Standard: the dimension text height).
    let height = ed.drawing.new_text_height();
    with(ed, Entity::new(Kind::Text { p: pt(p), value: text.to_string(), height, angle: 0.0, align: strix_cad::Align::Left }))
}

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
fn stack(ui: &mut Ui, add: &mut dyn FnMut(&mut Ui)) {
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
const EXPLODE: [Paired; 2] = [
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
fn layer_shown(ed: &CadEditor) -> String {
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

#[cfg(test)]
mod tests {
    use super::*;

    fn app_with_drawing() -> WordApp {
        let mut app = WordApp::new(wordcraft_engine::Session::new(wordcraft_doc::Document::new()), crate::Services::default());
        app.session.run("document.setText", &json!({"text": ""})).unwrap();
        app.session.run("insert.cad", &json!({})).unwrap();
        app
    }

    fn entities(app: &WordApp) -> usize {
        app.cad.as_ref().map_or(0, |e| e.drawing.entities.len())
    }

    /// Lines show their paper width at the zoom (a 0.5 mm line at 4 points a mm is 2 points,
    /// twice a 0.25 mm one), a hairline at the thinnest, never NaN.
    #[test]
    fn lines_show_their_width_on_paper() {
        assert_eq!(stroke_px(0.5, 4.0), 2.0);
        assert_eq!(stroke_px(0.25, 4.0), 1.0);
        assert_eq!(stroke_px(0.13, 1.0), 0.5);
        assert_eq!(stroke_px(f64::NAN, 4.0), 0.5);
        assert_eq!(stroke_px(2.0, 1e9), 200.0);
    }

    #[test]
    fn drawing_in_the_editor_is_saved_and_undone_in_the_document() {
        let mut app = app_with_drawing();
        app.run("ui.cadEdit", json!({})).unwrap();
        assert_eq!(entities(&app), 3, "the starter drawing");
        app.run("ui.cadTool", json!({"tool": "line"})).unwrap();
        // Two points make a line; the line chains on from its end.
        let ed = app.cad.as_mut().unwrap();
        assert!(feed(ed, Pt::new(0.0, 0.0), None).is_none());
        let d = feed(ed, Pt::new(50.0, 20.0), None).expect("a line");
        assert_eq!(ed.points, [Pt::new(50.0, 20.0)]);
        commit(&mut app, &d);
        assert_eq!(entities(&app), 4);
        let saved = wordcraft_engine::cmd::cad::edited(&app.session).map(|(_, d, _, _)| d.entities.len());
        assert_eq!(saved, Some(4), "stored in the document");
        // Undo in the document; the editor reads the drawing back.
        app.run("edit.undo", json!({})).unwrap();
        reload(&mut app);
        assert_eq!(entities(&app), 3);
        // Select, move by typed points, delete.
        app.run("ui.cadTool", json!({"tool": "move"})).unwrap();
        let ed = app.cad.as_mut().unwrap();
        ed.selection = vec![0];
        assert!(feed(ed, Pt::new(0.0, 0.0), None).is_none());
        let moved = feed(ed, strix_cad::parse_point("@10,0", Some(Pt::new(0.0, 0.0)), None).unwrap(), None).expect("moved");
        commit(&mut app, &moved);
        app.run("ui.cadDelete", json!({})).unwrap();
        assert_eq!(entities(&app), 2);
        app.run("ui.cadClose", json!({})).unwrap();
        assert!(app.cad.is_none());
    }

    #[test]
    fn rectangles_circles_and_dimensions() {
        let mut app = app_with_drawing();
        app.run("ui.cadEdit", json!({})).unwrap();
        let ed = app.cad.as_mut().unwrap();
        ed.tool = Tool::Rect;
        feed(ed, Pt::new(0.0, 0.0), None);
        let d = feed(ed, Pt::new(30.0, 10.0), None).unwrap();
        assert!(matches!(&d.entities.last().unwrap().kind, Kind::Polyline { pts, closed: true, .. } if pts.len() == 4));
        ed.tool = Tool::Circle(CircleMode::Radius);
        feed(ed, Pt::new(5.0, 5.0), None);
        let d = feed(ed, Pt::new(8.0, 9.0), None).unwrap();
        assert!(matches!(&d.entities.last().unwrap().kind, Kind::Circle { r, .. } if (r.value - 5.0).abs() < 1e-9));
        ed.tool = Tool::Dim(Orient::Horizontal);
        feed(ed, Pt::new(0.0, 0.0), None);
        feed(ed, Pt::new(30.0, 0.0), None);
        let d = feed(ed, Pt::new(15.0, 12.0), None).unwrap();
        assert!(matches!(&d.entities.last().unwrap().kind, Kind::Dim { offset, .. } if *offset > 0.0));
        // Move without a selection asks for objects first.
        ed.selection.clear();
        ed.set_tool(Tool::Move);
        assert!(ed.picking && ed.selecting());
    }

    /// A dimension line or an angle's arc placed with a click goes on paper (annotative) by
    /// default, in the drawing (scaled) with the style's Scaled distances.
    #[test]
    fn placed_distances_follow_the_style() {
        let mut app = app_with_drawing();
        app.run("ui.cadEdit", json!({})).unwrap();
        let place = |app: &mut WordApp| {
            let ed = app.cad.as_mut().unwrap();
            ed.set_tool(Tool::Dim(Orient::Horizontal));
            feed(ed, Pt::new(0.0, 0.0), None);
            feed(ed, Pt::new(30.0, 0.0), None);
            let dim = feed(ed, Pt::new(15.0, 12.0), None).unwrap().entities.last().unwrap().kind.clone();
            ed.set_tool(Tool::DimAngle);
            for p in [Pt::new(0.0, 0.0), Pt::new(10.0, 0.0), Pt::new(0.0, 10.0)] {
                feed(ed, p, None);
            }
            let angle = feed(ed, Pt::new(4.0, 4.0), None).unwrap().entities.last().unwrap().kind.clone();
            (dim, angle)
        };
        let (dim, angle) = place(&mut app);
        assert!(matches!(dim, Kind::Dim { offset, offset_units, .. } if offset > 0.0 && offset_units == 0.0), "{dim:?}");
        assert!(matches!(angle, Kind::Angle { r, r_paper, .. } if r == 0.0 && r_paper > 0.0), "{angle:?}");
        assert_eq!(app.run("ui.cadDimStyle", json!({"scaled": true})).unwrap()["scaled"], json!(true));
        let (dim, angle) = place(&mut app);
        assert!(matches!(dim, Kind::Dim { offset, offset_units, .. } if offset == 0.0 && (offset_units - 12.0).abs() < 1e-9), "{dim:?}");
        assert!(matches!(angle, Kind::Angle { r, r_paper, .. } if (r - 32f64.sqrt()).abs() < 1e-9 && r_paper == 0.0), "{angle:?}");
    }

    /// The input unit: lengths typed for Offset, Fillet and Chamfer are read in it (or in their
    /// own unit), saved with the drawing; a factor or an angle is not a length.
    #[test]
    fn typed_lengths_in_the_input_unit() {
        let mut app = app_with_drawing();
        app.run("ui.cadEdit", json!({})).unwrap();
        assert_eq!(app.cad.as_ref().unwrap().drawing.unit, strix_cad::Unit::Mm);
        assert_eq!(app.run("ui.cadInputUnit", json!({"unit": "m"})).unwrap(), json!({"input": "m"}));
        let ed = app.cad.as_mut().unwrap();
        assert_eq!(ed.drawing.input, Some(strix_cad::Unit::M));
        ed.set_tool(Tool::Offset);
        assert!(typed_value(ed, "0.5").is_some());
        assert!((ed.offset_dist - 500.0).abs() < 1e-9, "{}", ed.offset_dist);
        assert!(typed_value(ed, "25cm").is_some());
        assert!((ed.offset_dist - 250.0).abs() < 1e-9, "its own unit wins");
        ed.set_tool(Tool::Fillet);
        assert!(typed_value(ed, "0,1").is_some());
        assert!((ed.fillet_radius - 100.0).abs() < 1e-9, "a decimal comma");
        // A rotation is an angle, not a length.
        ed.selection = vec![0];
        ed.set_tool(Tool::Rotate);
        ed.points = vec![Pt::new(0.0, 0.0)];
        assert!(typed_value(ed, "90").is_some_and(|d| d.is_some()));
        // The properties too: shown and typed in the input unit, stored in mm.
        let ed = app.cad.as_mut().unwrap();
        ed.points.clear();
        ed.set_tool(Tool::Select);
        let mut d = ed.drawing.clone();
        d.entities.push(strix_cad::Entity::new(strix_cad::Kind::Line { a: strix_cad::P::new(0.0, 0.0), b: strix_cad::P::new(10.0, 0.0) }));
        let last = d.entities.len() - 1;
        commit(&mut app, &d);
        app.cad.as_mut().unwrap().selection = vec![last];
        app.run("ui.cadProps", json!({"field": "ax", "value": "1.5"})).unwrap();
        let fields = app.run("ui.cadProps", json!({})).unwrap();
        let ax = fields["fields"].as_array().unwrap().iter().find(|f| f["field"] == "ax").unwrap();
        assert_eq!(ax["value"], json!("1.5"), "{fields}");
        let d = &app.cad.as_ref().unwrap().drawing;
        assert_eq!(d.fields(last, 0).into_iter().find(|f| f.key == "ax").unwrap().text, "1500");
        assert!(app.run("ui.cadInputUnit", json!({"unit": "inch"})).is_err());
        app.run("ui.cadInputUnit", json!({"unit": "drawing"})).unwrap();
        assert_eq!(app.cad.as_ref().unwrap().drawing.input, None);
    }

    /// The level tool places a mark per click, each like the last one (datum, side, way up).
    #[test]
    fn level_marks_click_by_click() {
        let mut app = app_with_drawing();
        app.run("ui.cadEdit", json!({})).unwrap();
        app.run("ui.cadTool", json!({"tool": "quotaLivello"})).unwrap();
        let ed = app.cad.as_mut().unwrap();
        assert_eq!(ed.tool, Tool::Level);
        let d = feed(ed, Pt::new(0.0, 3000.0), None).expect("a level mark");
        commit(&mut app, &d);
        let mut d = app.cad.as_ref().unwrap().drawing.clone();
        let i = d.entities.len() - 1;
        d.set_field(i, 0, "datum", "500").unwrap();
        d.set_field(i, 0, "flip", "true").unwrap();
        commit(&mut app, &d);
        let ed = app.cad.as_mut().unwrap();
        let d = feed(ed, Pt::new(10.0, 0.0), None).expect("a second level mark");
        assert!(matches!(&d.entities.last().unwrap().kind, Kind::Level { datum, flip: true, left: false, .. } if datum.value == 500.0));
        assert_eq!(ed.tool, Tool::Level, "the command goes on");
        // Flip works on the selected annotations, one undo step; nothing to flip is an error.
        let d = feed(ed, Pt::new(20.0, 0.0), None).unwrap();
        commit(&mut app, &d);
        let ed = app.cad.as_mut().unwrap();
        let last = ed.drawing.entities.len() - 1;
        ed.selection = vec![last];
        assert_eq!(app.run("ui.cadFlip", json!({})).unwrap(), json!({"flipped": 1}));
        assert!(matches!(app.cad.as_ref().unwrap().drawing.entities[last].kind, Kind::Level { flip: false, .. }));
        app.cad.as_mut().unwrap().selection.clear();
        assert!(app.run("ui.cadFlip", json!({})).is_err());
    }

    /// Continue and Baseline go on from the newest linear dimension (or the one selected), one
    /// dimension per click, each the base of the next; with none to go on from they say so.
    #[test]
    fn continue_and_baseline_dimensions_chain_click_by_click() {
        let mut app = app_with_drawing();
        app.run("ui.cadEdit", json!({})).unwrap();
        let dims = |app: &WordApp| app.cad.as_ref().unwrap().drawing.entities.iter().filter(|e| matches!(e.kind, Kind::Dim { .. })).count();
        // Without a linear dimension there is nothing to go on from.
        let mut d = app.cad.as_ref().unwrap().drawing.clone();
        d.entities.retain(|e| !matches!(e.kind, Kind::Dim { .. }));
        commit(&mut app, &d);
        app.run("ui.cadTool", json!({"tool": "dco"})).unwrap();
        let ed = app.cad.as_mut().unwrap();
        assert_eq!(ed.tool, Tool::DimContinue);
        assert!(!ed.message.is_empty() && feed(ed, Pt::new(1.0, 1.0), None).is_none());
        // A horizontal dimension, then two continued ones and a baseline one.
        ed.set_tool(Tool::Dim(Orient::Horizontal));
        feed(ed, Pt::new(0.0, 0.0), None);
        feed(ed, Pt::new(30.0, 0.0), None);
        let d = feed(ed, Pt::new(15.0, 12.0), None).unwrap();
        commit(&mut app, &d);
        app.run("ui.cadTool", json!({"tool": "dimContinue"})).unwrap();
        let ed = app.cad.as_mut().unwrap();
        // It asks for the dimension first: a click away from one picks nothing, a click on its
        // line near the second point picks it and that end.
        assert_eq!(ed.chain_base, None);
        assert!(ed.prompt().contains("pick the dimension"), "{}", ed.prompt());
        assert!(feed(ed, Pt::new(15.0, 60.0), None).is_none());
        assert_eq!(ed.chain_base, None);
        let base = ed.drawing.last_linear_dim();
        assert!(feed(ed, Pt::new(28.0, 12.0), None).is_none());
        assert_eq!((ed.chain_base, ed.chain_first), (base, false));
        for x in [50.0, 80.0] {
            let ed = app.cad.as_mut().unwrap();
            let d = feed(ed, Pt::new(x, -4.0), None).expect("a continued dimension");
            commit(&mut app, &d);
        }
        assert_eq!(dims(&app), 3);
        let ed = app.cad.as_ref().unwrap();
        let ends: Vec<(f64, f64)> = ed
            .drawing
            .entities
            .iter()
            .filter_map(|e| if let Kind::Dim { a, b, .. } = &e.kind { Some((a.0.value, b.0.value)) } else { None })
            .collect();
        assert_eq!(ends, vec![(0.0, 30.0), (30.0, 50.0), (50.0, 80.0)], "each from the last one's end");
        // Baseline from the first dimension, selected.
        let first = ed.drawing.entities.iter().position(|e| matches!(e.kind, Kind::Dim { .. })).unwrap();
        app.cad.as_mut().unwrap().selection = vec![first];
        app.run("ui.cadTool", json!({"tool": "quotaBase"})).unwrap();
        let ed = app.cad.as_mut().unwrap();
        assert_eq!(ed.chain_base, Some(first));
        let d = feed(ed, Pt::new(80.0, 0.0), None).expect("a baseline dimension");
        assert!(matches!(&d.entities.last().unwrap().kind, Kind::Dim { a, b, .. } if a.0.value == 0.0 && b.0.value == 80.0));
        commit(&mut app, &d);
        assert_eq!(dims(&app), 4);
        // Picked near its first point, a dimension is continued from there; Enter instead of a
        // pick goes on from the newest.
        app.cad.as_mut().unwrap().selection.clear();
        app.run("ui.cadTool", json!({"tool": "dimContinue"})).unwrap();
        let ed = app.cad.as_mut().unwrap();
        feed(ed, Pt::new(2.0, 12.0), None);
        assert_eq!((ed.chain_base, ed.chain_first), (Some(first), true));
        let d = feed(ed, Pt::new(-20.0, 0.0), None).expect("continued to the left");
        assert!(matches!(&d.entities.last().unwrap().kind, Kind::Dim { a, b, .. } if a.0.value == 0.0 && b.0.value == -20.0));
        ed.set_tool(Tool::DimBaseline);
        assert!(ed.enter().is_none());
        assert_eq!((ed.chain_base, ed.chain_first), (ed.drawing.last_linear_dim(), true));
    }

    #[test]
    fn selection_adds_removes_cycles_and_undoes_like_autocad() {
        let mut app = app_with_drawing();
        app.run("ui.cadEdit", json!({})).unwrap();
        let ed = app.cad.as_mut().unwrap();
        let n = ed.drawing.entities.len();
        // Two lines on top of each other.
        let mut d = ed.drawing.clone();
        d.add(Entity::new(Kind::Line { a: P::new(-100.0, -100.0), b: P::new(-50.0, -100.0) })).unwrap();
        d.add(Entity::new(Kind::Line { a: P::new(-100.0, -100.0), b: P::new(-50.0, -100.0) })).unwrap();
        commit(&mut app, &d);
        let ed = app.cad.as_mut().unwrap();
        let at = Pt::new(-75.0, -100.0);
        let screen = pos2(10.0, 10.0);
        // A click adds the topmost; a second click in the same place swaps it for the one under.
        assert!(ed.click_select(at, screen, 1.0, false));
        assert_eq!(ed.selection, [n + 1]);
        assert!(ed.click_select(at, screen, 1.0, false));
        assert_eq!(ed.selection, [n]);
        // Elsewhere, a click adds; Shift (remove) takes it out.
        ed.last_click = None;
        assert!(ed.click_select(at, pos2(50.0, 50.0), 1.0, false));
        assert_eq!(ed.selection.len(), 2);
        assert!(ed.click_select(at, pos2(90.0, 90.0), 1.0, true));
        assert_eq!(ed.selection.len(), 1);
        // Empty space: no pick.
        assert!(!ed.click_select(Pt::new(1e6, 1e6), screen, 1.0, false));
        // U undoes the steps; All, Previous, Remove/Add.
        ed.run_option(SelectOption::Undo);
        assert_eq!(ed.selection.len(), 2);
        ed.run_option(SelectOption::All);
        assert_eq!(ed.selection.len(), n + 2);
        ed.set_tool(Tool::Move);
        assert!(!ed.picking, "noun-verb: the selection is taken");
        assert_eq!(ed.previous.len(), n + 2);
        ed.set_tool(Tool::Select);
        ed.clear_selection();
        ed.run_option(SelectOption::Previous);
        assert_eq!(ed.selection.len(), n + 2);
        ed.run_option(SelectOption::Remove);
        assert!(ed.remove_mode);
        // A fence across both overlapping lines, then a polygon with too few points.
        ed.clear_selection();
        ed.remove_mode = false;
        ed.run_option(SelectOption::Fence);
        if let Some((_, pts)) = ed.poly.as_mut() {
            pts.extend([Pt::new(-75.0, -90.0), Pt::new(-75.0, -110.0)]);
        }
        assert!(ed.enter().is_none());
        assert_eq!(ed.selection, [n, n + 1]);
        ed.clear_selection();
        ed.run_option(SelectOption::CPolygon);
        if let Some((_, pts)) = ed.poly.as_mut() {
            pts.push(Pt::new(0.0, 0.0));
        }
        ed.enter();
        assert!(!ed.message.is_empty(), "a polygon needs three points");
        // Esc: the selection last, after commands and modes.
        ed.run_option(SelectOption::All);
        ed.set_tool(Tool::Line);
        assert!(ed.escape().is_none());
        assert_eq!(ed.tool, Tool::Select);
        assert!(!ed.selection.is_empty());
        ed.escape();
        assert!(ed.selection.is_empty());
        // Enter at the idle prompt repeats the last command.
        ed.enter();
        assert_eq!(ed.tool, Tool::Line);
    }

    #[test]
    fn menu_actions_order_layers_strokes_and_properties() {
        let mut app = app_with_drawing();
        app.run("ui.cadEdit", json!({})).unwrap();
        app.run("ui.cadSelect", json!({"ids": ["e1"]})).unwrap();
        // Draw order: the selection follows the object.
        apply(&mut app, Act::Order(Order::Front));
        let ed = app.cad.as_ref().unwrap();
        let last = ed.drawing.entities.len() - 1;
        assert_eq!(ed.drawing.entities[last].id, "e1");
        assert_eq!(ed.selection, [last]);
        // Layers: move the selection to a new one; the current layer takes new objects.
        app.run("ui.cadLayer", json!({"layer": "Axes"})).unwrap();
        assert_eq!(app.cad.as_ref().unwrap().drawing.entities[last].layer, "Axes");
        // The ribbon's layer box: the selection's layer, blank across several, else the current.
        let ed = app.cad.as_mut().unwrap();
        assert_eq!(layer_shown(ed), "Axes");
        ed.selection = (0..ed.drawing.entities.len()).collect();
        assert!(ed.drawing.entities.iter().any(|e| e.layer != "Axes"));
        assert_eq!(layer_shown(ed), "");
        ed.selection.clear();
        assert_eq!(layer_shown(ed), ed.current_layer);
        ed.selection = vec![last];
        app.run("ui.cadCurrentLayer", json!({"layer": "Hidden lines"})).unwrap();
        let ed = app.cad.as_mut().unwrap();
        ed.tool = Tool::Point;
        let d = feed(ed, Pt::new(1.0, 1.0), None).unwrap();
        assert_eq!(d.entities.last().unwrap().layer, "Hidden lines");
        ed.tool = Tool::Select;
        // Stroke of the selection.
        app.run("ui.cadStroke", json!({"color": "#ff0000", "width": 0.5, "dash": "dashed"})).unwrap();
        let ed = app.cad.as_ref().unwrap();
        assert_eq!(ed.drawing.effective_stroke(last), Some(([255, 0, 0], 0.5, Dash::Dashed)));
        app.run("ui.cadStroke", json!({"color": "byLayer"})).unwrap();
        assert_eq!(app.cad.as_ref().unwrap().drawing.entities[last].stroke.color, None);
        assert!(app.run("ui.cadStroke", json!({"color": "red"})).is_err());
        // Properties: read the fields, set one (one undo step).
        let fields = app.run("ui.cadProps", json!({})).unwrap();
        assert!(fields["fields"].as_array().is_some_and(|f| !f.is_empty()), "{fields}");
        let key = fields["fields"][0]["field"].as_str().unwrap().to_string();
        app.run("ui.cadProps", json!({"field": key, "value": 12.5})).unwrap();
        let shown = app.run("ui.cadProps", json!({})).unwrap();
        assert_eq!(shown["fields"][0]["value"], "12.5");
        assert!(app.run("ui.cadProps", json!({"field": "nope", "value": 1})).is_err());
        // Select Similar, Deselect, snap for the next point.
        apply(&mut app, Act::Similar);
        apply(&mut app, Act::Deselect);
        assert!(app.cad.as_ref().unwrap().selection.is_empty());
        assert!(app.run("ui.cadProps", json!({})).is_err(), "one object");
        app.run("ui.cadSnapOnce", json!({"snap": "mid"})).unwrap();
        assert_eq!(app.cad.as_ref().unwrap().snap_once, Some(Some(SnapKind::Mid)));
        assert!(app.run("ui.cadSnapOnce", json!({"snap": "x"})).is_err());
        assert!(app.run("ui.cadOrder", json!({"order": "up"})).is_err());
        app.run("ui.cadToggle", json!({"what": "props"})).unwrap();
        assert!(!app.cad.as_ref().unwrap().panel);
        // Delete all.
        app.run("ui.cadSelect", json!({"all": true})).unwrap();
        apply(&mut app, Act::Delete);
        let ed = app.cad.as_ref().unwrap();
        assert!(ed.drawing.entities.is_empty());
        assert!(ed.selection.is_empty());
    }

    #[test]
    fn hostile_cad_params_never_panic() {
        let mut app = app_with_drawing();
        app.run("ui.cadEdit", json!({})).unwrap();
        let junk = [
            json!(null),
            json!({}),
            json!({"layer": ""}),
            json!({"layer": "x".repeat(500)}),
            json!({"field": 1, "value": [1]}),
            json!({"vertex": u64::MAX, "field": "vx", "value": "1"}),
            json!({"color": "#zzzzzz", "width": "x", "dash": 3}),
            json!({"option": "zz"}),
            json!({"ids": "e1"}),
            json!({"order": 7}),
            json!({"snap": null}),
            json!({"kind": "dim", "new": "x".repeat(500)}),
            json!({"kind": "text", "rename": "Standard", "to": ""}),
            json!({"kind": "dim", "delete": 5}),
            json!({"style": "nope", "markEnd": 4, "markWidth": f64::MAX, "textStyle": "?"}),
            json!({"unit": "furlong", "convert": "maybe"}),
            json!({"font": [1], "height": -1e300}),
            json!({"dx": f64::MAX, "dy": -f64::MAX}),
            json!({"dx": "1", "dy": null, "reset": 3}),
            json!({"scale": "1:-0", "auto": "x", "max": [1]}),
            json!({"scale": 1e308}),
            json!({"which": 7}),
            json!({"strips": "yes"}),
            json!({"source": -1, "dx": f64::MAX, "fade": "x", "print": 3}),
            json!({"source": "self", "remove": "yes"}),
            json!({"levelText": f64::MAX, "levelMark": -1, "showUnit": 2, "levelUnit": "y"}),
        ];
        for id in [
            "ui.cadTextShift",
            "ui.cadUnderlay",
            "ui.cadInherit",
            "ui.cadName",
            "ui.cadFlip",
            "ui.cadScale",
            "ui.cadStyleDialog",
            "ui.cadDimStyle",
            "ui.cadTextStyle",
            "ui.cadStyles",
            "ui.cadUnit",
            "ui.cadLayer",
            "ui.cadCurrentLayer",
            "ui.cadStroke",
            "ui.cadProps",
            "ui.cadSelect",
            "ui.cadOrder",
            "ui.cadSnapOnce",
            "ui.cadToggle",
            "ui.cadTool",
        ] {
            for p in &junk {
                let _ = app.run(id, p.clone());
            }
            app.run("ui.cadSelect", json!({"all": true})).unwrap();
            for p in &junk {
                let _ = app.run(id, p.clone());
            }
        }
        assert!(app.cad.is_some());
    }

    #[test]
    fn frame_snaps_and_padding_are_editor_commands() {
        let mut app = app_with_drawing();
        app.run("ui.cadEdit", json!({})).unwrap();
        // The frame is shown by default; the toggle hides it.
        assert!(app.cad.as_ref().unwrap().frame, "the frame is on by default");
        app.run("ui.cadToggle", json!({"what": "frame"})).unwrap();
        app.run("ui.cadToggle", json!({"what": "snap.quadrant"})).unwrap();
        let ed = app.cad.as_ref().unwrap();
        assert!(!ed.frame && !ed.snaps.quadrant, "Quadrant is on by default; the toggle turns it off");
        assert!(app.run("ui.cadToggle", json!({"what": "nope"})).is_err());
        // The padding is the drawing's: stored in the document, one undo step.
        let before = app.cad.as_ref().unwrap().rendered.size;
        app.run("ui.cadPadding", json!({"value": 10})).unwrap();
        let ed = app.cad.as_ref().unwrap();
        assert_eq!(ed.drawing.padding, strix_cad::Padding::all(10.0));
        assert!((ed.rendered.size.0 - before.0 - 16.0).abs() < 1e-6, "{:?} {before:?}", ed.rendered.size);
        app.run("ui.cadPadding", json!({"value": [1, 2, 3, 4]})).unwrap();
        assert_eq!(app.cad.as_ref().unwrap().drawing.padding.left, 4.0);
        assert!(app.run("ui.cadPadding", json!({"value": "x"})).is_err());
        app.run("ui.cadPadding", json!({"value": 1e9})).unwrap();
        assert_eq!(app.cad.as_ref().unwrap().drawing.padding.top, strix_cad::MAX_PADDING);
        app.run("edit.undo", json!({})).unwrap();
        reload(&mut app);
        assert_eq!(app.cad.as_ref().unwrap().drawing.padding.left, 4.0);
    }

    /// The Circle ways and the tangent line, through the same steps as clicks.
    #[test]
    fn circle_ways_and_the_tangent_line() {
        let mut app = app_with_drawing();
        app.run("ui.cadEdit", json!({})).unwrap();
        let radius = |d: &Drawing| match &d.entities.last().unwrap().kind {
            Kind::Circle { c, r } => (c.pt(), r.value),
            k => panic!("{k:?}"),
        };
        let ed = app.cad.as_mut().unwrap();
        ed.set_tool(Tool::parse("3p").unwrap());
        feed(ed, Pt::new(200.0, 0.0), None);
        feed(ed, Pt::new(210.0, 10.0), None);
        let d = feed(ed, Pt::new(220.0, 0.0), None).expect("three points");
        let (c, r) = radius(&d);
        assert!((c.x - 210.0).abs() < 1e-9 && c.y.abs() < 1e-9 && (r - 10.0).abs() < 1e-9);
        ed.drawing = d;
        // Two circles side by side, then the line over their tops.
        ed.set_tool(Tool::parse("2p").unwrap());
        feed(ed, Pt::new(240.0, 0.0), None);
        ed.drawing = feed(ed, Pt::new(260.0, 0.0), None).expect("two points");
        ed.set_tool(Tool::LineTan);
        feed(ed, Pt::new(210.0, 10.0), None);
        let d = feed(ed, Pt::new(250.0, 10.0), None).expect("tangent line");
        let Kind::Line { a, b } = &d.entities.last().unwrap().kind else { panic!() };
        assert!((a.1.value - 10.0).abs() < 1e-9 && (b.1.value - 10.0).abs() < 1e-9, "{a:?} {b:?}");
        // Tan, tan, radius: a typed radius is the third input.
        ed.drawing = d;
        ed.set_tool(Tool::parse("ttr").unwrap());
        feed(ed, Pt::new(210.0, -10.0), None);
        feed(ed, Pt::new(250.0, -10.0), None);
        assert!(takes_size(ed));
        let d = feed(ed, Pt::new(250.0 + 30.0, -10.0), None).expect("ttr");
        assert!((radius(&d).1 - 30.0).abs() < 1e-9);
        // Nothing to touch: a message, no circle.
        ed.drawing = Drawing::default();
        ed.set_tool(Tool::parse("ttt").unwrap());
        for p in [Pt::new(0.0, 0.0), Pt::new(1.0, 0.0)] {
            feed(ed, p, None);
        }
        assert!(feed(ed, Pt::new(0.0, 1.0), None).is_none() && !ed.message.is_empty());
    }

    /// Every Circle way has a `ui.cadTool` name that reads back as it, its own icon and a menu
    /// name and tooltip of its own.
    #[test]
    fn circle_ways_name_themselves() {
        let mut seen = std::collections::HashSet::new();
        for m in CircleMode::ALL {
            assert_eq!(Tool::parse(m.tool_param()), Some(Tool::Circle(m)), "{m:?}");
            assert!(seen.insert(m.icon()) && seen.insert(m.label()) && seen.insert(m.tip()), "{m:?}");
            assert!(m.tip().starts_with("Circle: "));
        }
    }

    /// The Circle button's top part starts the way chosen last: picking a way (the menu runs
    /// `ui.cadTool`, as a command does) makes it the remembered one, typed ways too; other tools
    /// leave it; closing and opening the editor keeps it.
    #[test]
    fn the_circle_button_remembers_the_way_chosen_last() {
        let mut app = app_with_drawing();
        app.run("ui.cadEdit", json!({})).unwrap();
        assert_eq!(app.cad.as_ref().unwrap().circle_mode, CircleMode::Radius, "centre and radius at first");
        let r = app.run("ui.cadTool", json!({"tool": "circle3p"})).unwrap();
        assert_eq!(r["circle"], "circle3p");
        let ed = app.cad.as_ref().unwrap();
        assert_eq!((ed.tool, ed.circle_mode), (Tool::Circle(CircleMode::ThreePoints), CircleMode::ThreePoints));
        // Another tool leaves the way as it was.
        let r = app.run("ui.cadTool", json!({"tool": "line"})).unwrap();
        assert_eq!(r["circle"], "circle3p");
        // The top part runs the remembered way's name.
        let top = app.cad.as_ref().unwrap().circle_mode.tool_param();
        app.run("ui.cadTool", json!({"tool": top})).unwrap();
        assert_eq!(app.cad.as_ref().unwrap().tool, Tool::Circle(CircleMode::ThreePoints));
        // A way typed on the command line is chosen too.
        let ed = app.cad.as_mut().unwrap();
        ed.set_tool(Tool::Select);
        ed.command = "ttr".into();
        run_typed(ed, None, false);
        assert_eq!(ed.circle_mode, CircleMode::TanTanRadius);
        // Kept for the next drawing while the app runs.
        app.run("ui.cadClose", json!({})).unwrap();
        assert_eq!(app.cad_settings.circle_mode, CircleMode::TanTanRadius);
        app.run("ui.cadEdit", json!({})).unwrap();
        assert_eq!(app.cad.as_ref().unwrap().circle_mode, CircleMode::TanTanRadius);
        assert_eq!(app.cad.as_ref().unwrap().tool, Tool::Select, "the editor opens on Select");
        // An unknown way is refused and changes nothing.
        assert!(app.run("ui.cadTool", json!({"tool": "circle4p"})).is_err());
        assert_eq!(app.cad.as_ref().unwrap().circle_mode, CircleMode::TanTanRadius);
    }

    /// The Arc ways, through the same steps as clicks: each makes the arc its points say,
    /// counter-clockwise; a typed radius finishes Start, End, Radius; points that make no arc
    /// leave a message.
    #[test]
    fn arc_ways() {
        let mut app = app_with_drawing();
        app.run("ui.cadEdit", json!({})).unwrap();
        let arc = |d: &Drawing| match &d.entities.last().unwrap().kind {
            Kind::Arc { c, r, start, end } => (c.pt(), r.value, start.value, end.value),
            k => panic!("{k:?}"),
        };
        let near = |a: f64, b: f64| (a - b).abs() < 1e-9;
        let ed = app.cad.as_mut().unwrap();
        // 3 points over the top (start at the right): centre 0,0, 0° to 180°.
        ed.set_tool(Tool::parse("arc3p").unwrap());
        for p in [Pt::new(10.0, 0.0), Pt::new(0.0, 10.0)] {
            assert!(feed(ed, p, None).is_none());
        }
        let (c, r, s, e) = arc(&feed(ed, Pt::new(-10.0, 0.0), None).expect("3 points"));
        assert!(near(c.x, 0.0) && near(c.y, 0.0) && near(r, 10.0) && near(s, 0.0) && near(e, 180.0), "{c:?} {r} {s} {e}");
        // The same points the other way round: still the arc over the top.
        ed.set_tool(Tool::parse("arc3p").unwrap());
        for p in [Pt::new(-10.0, 0.0), Pt::new(0.0, 10.0)] {
            feed(ed, p, None);
        }
        let (_, _, s, e) = arc(&feed(ed, Pt::new(10.0, 0.0), None).expect("3 points"));
        assert!(near(s, 0.0) && near(e, 180.0), "{s} {e}");
        // Start, centre, end.
        ed.set_tool(Tool::parse("arcSce").unwrap());
        for p in [Pt::new(0.0, 5.0), Pt::new(0.0, 0.0)] {
            feed(ed, p, None);
        }
        let (c, r, s, e) = arc(&feed(ed, Pt::new(-3.0, 0.0), None).expect("start centre end"));
        assert!(near(c.x, 0.0) && near(r, 5.0) && near(s, 90.0) && near(e, 180.0), "{c:?} {r} {s} {e}");
        // Start, end, radius typed: the short way round, the centre at the chord's left.
        ed.set_tool(Tool::parse("arcSer").unwrap());
        for p in [Pt::new(10.0, 0.0), Pt::new(-10.0, 0.0)] {
            feed(ed, p, None);
        }
        assert!(takes_size(ed));
        let (c, r, s, e) = arc(&feed(ed, Pt::new(-10.0 + 10.0, 0.0), None).expect("radius"));
        assert!(near(c.x, 0.0) && near(c.y, 0.0) && near(r, 10.0) && near(s, 0.0) && near(e, 180.0), "{c:?} {r} {s} {e}");
        // Three points in line, start and end the same: no arc, a message.
        ed.set_tool(Tool::parse("arc3p").unwrap());
        for p in [Pt::new(0.0, 0.0), Pt::new(1.0, 0.0)] {
            feed(ed, p, None);
        }
        assert!(feed(ed, Pt::new(2.0, 0.0), None).is_none() && !ed.message.is_empty());
        assert!(arc_of(ArcMode::StartEndRadius, &[Pt::new(1.0, 1.0), Pt::new(1.0, 1.0), Pt::new(5.0, 1.0)]).is_err());
        assert!(arc_of(ArcMode::CentreStartEnd, &[Pt::new(1.0, 1.0), Pt::new(1.0, 1.0), Pt::new(5.0, 1.0)]).is_err());
    }

    /// Every Arc way reads back from its `ui.cadTool` name, has an icon, a menu name and a
    /// tooltip of its own; the Arc button remembers the way chosen last, as Circle does.
    #[test]
    fn arc_ways_name_themselves_and_are_remembered() {
        let mut seen = std::collections::HashSet::new();
        for m in ArcMode::ALL {
            assert_eq!(Tool::parse(m.tool_param()), Some(Tool::Arc(m)), "{m:?}");
            assert!(seen.insert(m.icon()) && seen.insert(m.label()) && seen.insert(m.tip()), "{m:?}");
            assert!(m.tip().starts_with("Arc: "));
        }
        let mut app = app_with_drawing();
        app.run("ui.cadEdit", json!({})).unwrap();
        assert_eq!(app.run("ui.cadTool", json!({"tool": "arcSer"})).unwrap()["arc"], "arcSer");
        assert_eq!(app.run("ui.cadTool", json!({"tool": "line"})).unwrap()["arc"], "arcSer");
        app.run("ui.cadClose", json!({})).unwrap();
        assert_eq!(app.cad_settings.arc_mode, ArcMode::StartEndRadius);
    }

    /// The Line button's top part: Line, Tangent Line or Polyline, whichever was chosen last.
    #[test]
    fn the_line_button_remembers_polyline() {
        let mut p = Picks::default();
        p.note(Tool::Polyline);
        assert!(p.polyline);
        p.note(Tool::LineTan);
        assert!(!p.polyline && p.line_tan);
        p.note(Tool::Polyline);
        p.note(Tool::Line);
        assert!(!p.polyline && !p.line_tan);
    }

    /// A drawing in metres reaches the editor in millimetres, keeping its size; opening and
    /// closing it changes nothing, the first edit stores it converted.
    #[test]
    fn a_drawing_opens_in_millimetres() {
        let mut app = WordApp::new(wordcraft_engine::Session::new(wordcraft_doc::Document::new()), crate::Services::default());
        app.session.run("document.setText", &json!({"text": ""})).unwrap();
        app.session.run("insert.cad", &json!({"drawing": {"unit": "m", "entities": [{"type": "line", "a": [0, 0], "b": [2, 0]}]}})).unwrap();
        let before = app.session.doc.clone();
        app.run("ui.cadEdit", json!({})).unwrap();
        let d = &app.cad.as_ref().unwrap().drawing;
        assert_eq!(d.unit, strix_cad::Unit::Mm);
        let Kind::Line { b, .. } = &d.entities[0].kind else { panic!() };
        assert!((b.0.value - 2000.0).abs() < 1e-9);
        assert_eq!(app.session.doc, before, "opening the drawing changes nothing");
        assert_eq!(app.session.run("cad.get", &json!({})).unwrap()["drawing"]["unit"], json!("m"));
        app.run("ui.cadSelect", json!({"all": true})).unwrap();
        app.run("ui.cadLayer", json!({"layer": "Walls"})).unwrap();
        let stored = app.session.run("cad.get", &json!({})).unwrap();
        assert_eq!(stored["drawing"]["unit"], json!("mm"), "{stored}");
        let d = &app.cad.as_ref().unwrap().drawing;
        let Kind::Line { b, .. } = &d.entities[0].kind else { panic!() };
        assert!((b.0.value - 2000.0).abs() < 1e-9);
    }

    /// The status line's snap menu turns every object snap on or off at once.
    #[test]
    fn all_snaps_on_and_off() {
        let mut app = app_with_drawing();
        app.run("ui.cadEdit", json!({})).unwrap();
        app.run("ui.cadToggle", json!({"what": "snaps.off"})).unwrap();
        let s = app.cad.as_ref().unwrap().snaps;
        assert!(SNAP_BUTTONS.iter().all(|(_, w, _)| !snap_on(&s, w)));
        app.run("ui.cadToggle", json!({"what": "snaps.on"})).unwrap();
        let s = app.cad.as_ref().unwrap().snaps;
        assert!(SNAP_BUTTONS.iter().all(|(_, w, _)| snap_on(&s, w)));
    }

    /// A name typed for the drawing becomes its slug; the underlay list shows it.
    #[test]
    fn the_drawing_takes_a_name() {
        let mut app = app_with_drawing();
        app.run("ui.cadEdit", json!({})).unwrap();
        assert_eq!(app.run("ui.cadName", json!({"name": "Pianta piano terra"})).unwrap()["name"], "pianta-piano-terra");
        assert_eq!(app.cad.as_ref().unwrap().drawing.id.as_deref(), Some("pianta-piano-terra"));
        assert!(app.run("ui.cadName", json!({"name": "  "})).is_err());
    }

    /// The angular dimension measures the side its arc is placed in; the annotation style is
    /// one undo step and clamps what it is given.
    #[test]
    fn angular_dimensions_and_the_dimension_style() {
        let mut app = app_with_drawing();
        app.run("ui.cadEdit", json!({})).unwrap();
        let ed = app.cad.as_mut().unwrap();
        ed.set_tool(Tool::parse("dimAngular").unwrap());
        for p in [Pt::new(0.0, 0.0), Pt::new(10.0, 0.0), Pt::new(0.0, 10.0)] {
            assert!(feed(ed, p, None).is_none());
        }
        // The arc placed in the other sector: 270°, the rays swapped.
        let d = feed(ed, Pt::new(-5.0, -5.0), None).expect("angular dimension");
        let Kind::Angle { a, b, .. } = &d.entities.last().unwrap().kind else { panic!() };
        assert_eq!((a.pt(), b.pt()), (Pt::new(0.0, 10.0), Pt::new(10.0, 0.0)));
        app.run("ui.cadDimStyle", json!({"text": 3.5, "mark": "arrow"})).unwrap();
        app.run("ui.cadDimStyle", json!({"aligned": true})).unwrap();
        assert!(app.cad.as_ref().unwrap().drawing.dim_style.aligned);
        assert!(app.run("ui.cadDimStyle", json!({"aligned": 3})).is_err());
        assert_eq!(parse_dash("dashDoubleDotted"), Some(Dash::DashDoubleDotted));
        let st = app.cad.as_ref().unwrap().drawing.dim_style.clone();
        assert_eq!((st.text, st.mark), (3.5, strix_cad::Mark::Arrow));
        assert!(app.run("ui.cadDimStyle", json!({"mark": "star"})).is_err());
        app.run("ui.cadDimStyle", json!({"markSize": -4})).unwrap();
        assert_eq!(app.cad.as_ref().unwrap().drawing.dim_style.mark_size, 0.0);
        app.run("edit.undo", json!({})).unwrap();
        reload(&mut app);
        assert_eq!(app.cad.as_ref().unwrap().drawing.dim_style.mark_size, strix_cad::DimStyle::default().mark_size);
    }

    /// Named styles from the ribbon: a new dimension style is current and new dimensions take it;
    /// its end mark and mark width are its own; a text style sets new texts' height; choosing a
    /// style with objects selected gives it to them; the drawing's unit converts.
    #[test]
    fn styles_and_the_drawing_unit_from_the_editor() {
        let mut app = app_with_drawing();
        app.run("ui.cadEdit", json!({})).unwrap();
        let r = app.run("ui.cadStyles", json!({"kind": "dim", "new": "Arrows"})).unwrap();
        assert_eq!(r["current"], json!("Arrows"));
        let st = app.run("ui.cadDimStyle", json!({"mark": "tick", "markEnd": "arrow", "markWidth": 0.5})).unwrap();
        assert_eq!((st["markEnd"].clone(), st["markWidth"].clone()), (json!("arrow"), json!(0.5)));
        assert!(app.cad.as_ref().unwrap().drawing.dim_style.mark_end.is_none(), "Standard is left as it was");
        // A new dimension takes the current style.
        let ed = app.cad.as_mut().unwrap();
        ed.set_tool(Tool::parse("dimAligned").unwrap());
        feed(ed, Pt::new(0.0, 0.0), None);
        feed(ed, Pt::new(50.0, 0.0), None);
        let d = feed(ed, Pt::new(25.0, 10.0), None).expect("a dimension");
        assert_eq!(d.entities.last().unwrap().style.as_deref(), Some("Arrows"));
        // A text style: Standard has nothing to set; a new one sets new texts' height.
        assert!(app.run("ui.cadTextStyle", json!({"bold": true})).is_err());
        app.run("ui.cadStyles", json!({"kind": "text", "new": "Notes"})).unwrap();
        app.run("ui.cadTextStyle", json!({"height": 4.0, "italic": true, "font": "Liberation Sans"})).unwrap();
        let drawing = &app.cad.as_ref().unwrap().drawing;
        assert_eq!(drawing.new_text_height(), 4.0);
        assert_eq!(drawing.text_style_named(Some("Notes")).and_then(|s| s.font.clone()).as_deref(), Some("Liberation Sans"));
        // Choosing Standard with every object selected gives the dimensions Standard.
        app.run("ui.cadSelect", json!({"all": true})).unwrap();
        app.run("ui.cadStyles", json!({"kind": "dim", "current": "Standard"})).unwrap();
        assert!(app.cad.as_ref().unwrap().drawing.entities.iter().all(|e| e.style.is_none()));
        assert!(app.run("ui.cadStyles", json!({"kind": "dim", "delete": "Standard"})).is_err());
        app.run("ui.cadStyles", json!({"kind": "dim", "rename": "Arrows", "to": "Arch"})).unwrap();
        assert_eq!(app.cad.as_ref().unwrap().drawing.styles(strix_cad::StyleKind::Dim), vec!["Standard", "Arch"]);
        // The drawing's unit (for scripts): stored converted by default; the editor still draws
        // in millimetres, at the same size.
        let before = app.cad.as_ref().unwrap().rendered.size;
        app.run("ui.cadUnit", json!({"unit": "cm"})).unwrap();
        assert_eq!(app.session.run("cad.get", &json!({})).unwrap()["drawing"]["unit"], json!("cm"));
        let ed = app.cad.as_ref().unwrap();
        assert_eq!(ed.drawing.unit, strix_cad::Unit::Mm);
        assert!((ed.rendered.size.0 - before.0).abs() < 1e-6, "the drawing keeps its size");
        assert!(app.run("ui.cadUnit", json!({"unit": "inch"})).is_err());
    }

    /// Hatched strip: a click on the line it follows, a click on its side.
    #[test]
    fn a_hatched_strip_along_a_line() {
        let mut app = app_with_drawing();
        app.run("ui.cadEdit", json!({})).unwrap();
        let ed = app.cad.as_mut().unwrap();
        ed.set_tool(Tool::parse("strip").unwrap());
        // The starter rectangle's bottom edge (y = 0), the strip below it (outside).
        assert!(feed(ed, Pt::new(60.0, 0.5), None).is_none());
        let d = feed(ed, Pt::new(60.0, -10.0), None).expect("a strip");
        // Hatches go behind everything else: the strip is drawn first.
        let Some(Kind::Strip { along, side, .. }) = d.entities.first().map(|e| &e.kind) else { panic!() };
        // The rectangle runs counter-clockwise: below its bottom edge is the edge's right.
        assert_eq!((along.as_str(), *side), ("e1", strix_cad::Side::Right));
    }

    /// Slope ticks are drawn as a strip (the crest, then the downhill side); Flip Side puts strips
    /// on the other side, and plain Flip flips them with the dimensions.
    #[test]
    fn slope_ticks_and_flip_side() {
        let mut app = app_with_drawing();
        app.run("ui.cadEdit", json!({})).unwrap();
        let ed = app.cad.as_mut().unwrap();
        ed.set_tool(Tool::parse("barbette").unwrap());
        assert_eq!(ed.tool, Tool::Slope);
        assert!(feed(ed, Pt::new(60.0, 0.5), None).is_none());
        let d = feed(ed, Pt::new(60.0, -10.0), None).expect("slope ticks");
        commit(&mut app, &d);
        let strip = |app: &WordApp| app.cad.as_ref().unwrap().drawing.entities.iter().position(|e| matches!(e.kind, Kind::Strip { .. })).unwrap();
        let side = |app: &WordApp| match &app.cad.as_ref().unwrap().drawing.entities[strip(app)].kind {
            Kind::Strip { side, pattern, .. } => {
                assert_eq!(*pattern, strix_cad::Pattern::Slope);
                *side
            }
            other => panic!("not a strip: {other:?}"),
        };
        assert_eq!(side(&app), strix_cad::Side::Right);
        assert!(app.run("ui.cadFlip", json!({"strips": true})).is_err(), "nothing selected");
        let i = strip(&app);
        app.cad.as_mut().unwrap().selection = vec![i];
        assert_eq!(app.run("ui.cadFlip", json!({"strips": true})).unwrap()["flipped"], json!(1));
        assert_eq!(side(&app), strix_cad::Side::Left);
        // One undo step.
        app.run("edit.undo", json!({})).unwrap();
        reload(&mut app);
        assert_eq!(side(&app), strix_cad::Side::Right);
        // Plain Flip: the strip and a dimension together.
        let dims: Vec<usize> = app
            .cad
            .as_ref()
            .unwrap()
            .drawing
            .entities
            .iter()
            .enumerate()
            .filter(|(_, e)| matches!(e.kind, Kind::Dim { .. }))
            .map(|(i, _)| i)
            .collect();
        let i = strip(&app);
        app.cad.as_mut().unwrap().selection = vec![i, dims[0]];
        assert_eq!(app.run("ui.cadFlip", json!({})).unwrap()["flipped"], json!(2));
    }

    /// The style windows open by command and close; the dimension and level styles show their
    /// unit and the level marks' sizes through `ui.cadDimStyle`; texts move with
    /// `ui.cadTextShift`; a scale may be typed; the editor knows the space where the drawing sits.
    #[test]
    fn style_windows_units_text_shift_and_typed_scales() {
        let mut app = app_with_drawing();
        app.run("ui.cadEdit", json!({})).unwrap();
        for which in ["dim", "level", "text"] {
            assert_eq!(app.run("ui.cadStyleDialog", json!({"which": which})).unwrap()["open"], json!(which));
        }
        assert_eq!(app.cad.as_ref().unwrap().style_dialog, Some(crate::cad_style_dialog::StyleDialog::Text));
        assert!(app.run("ui.cadStyleDialog", json!({"which": "nope"})).is_err());
        app.run("ui.cadStyleDialog", json!({"close": true})).unwrap();
        assert_eq!(app.cad.as_ref().unwrap().style_dialog, None);
        let r = app.run("ui.cadDimStyle", json!({"showUnit": true, "levelUnit": true, "levelText": 3.0, "levelMark": 999.0})).unwrap();
        assert_eq!(
            (r["showUnit"].clone(), r["levelUnit"].clone(), r["levelText"].clone(), r["levelMark"].clone()),
            (json!(true), json!(true), json!(3.0), json!(50.0))
        );
        assert!(app.run("ui.cadDimStyle", json!({"showUnit": "yes"})).is_err());
        let st = app.cad.as_ref().unwrap().drawing.dim_style.clone();
        assert!(st.show_unit && st.level_unit);
        // The starter's dimensions now read "120 mm" and "60 mm".
        let texts: Vec<String> = app
            .cad
            .as_ref()
            .unwrap()
            .rendered
            .prims
            .iter()
            .filter_map(|p| match p {
                strix_cad::Prim::Text { text, .. } => Some(text.chars().filter(|c| !strix_cad::is_marker(*c)).collect()),
                _ => None,
            })
            .collect();
        assert!(texts.iter().any(|t| t == "120 mm"), "{texts:?}");
        // Text shift: on the selected dimensions only; reset; junk refused.
        assert!(app.run("ui.cadTextShift", json!({"dx": 5, "dy": 5})).is_err(), "nothing selected");
        app.run("ui.cadSelect", json!({"all": true})).unwrap();
        assert_eq!(app.run("ui.cadTextShift", json!({"dx": 5, "dy": -2})).unwrap()["moved"], json!(2));
        let shifts: Vec<_> = app.cad.as_ref().unwrap().drawing.entities.iter().map(|e| e.text_shift).collect();
        assert_eq!(shifts.iter().filter(|s| **s == Some([5.0, -2.0])).count(), 2);
        assert!(app.run("ui.cadTextShift", json!({"dx": "x", "dy": 1})).is_err());
        app.run("ui.cadTextShift", json!({"reset": true})).unwrap();
        assert!(app.cad.as_ref().unwrap().drawing.entities.iter().all(|e| e.text_shift.is_none()));
        // Typed scales, and the space where the drawing sits (the default Letter page: 165.1 mm
        // of text width).
        assert_eq!(app.run("ui.cadScale", json!({"max": false, "scale": "1:75"})).unwrap()["scale"], json!(75.0));
        assert!(app.run("ui.cadScale", json!({"scale": "1:0"})).is_err());
        let space = app.cad.as_ref().unwrap().space.expect("the space here");
        assert!((space.width - 165.1).abs() < 0.5 && space.height > 100.0, "{space:?}");
    }

    /// Another drawing as the underlay: shown under the open one, snapped to, never selected;
    /// a source that is gone shows nothing and says so.
    #[test]
    fn an_underlay_is_traced_over_but_never_picked() {
        let mut app = WordApp::new(wordcraft_engine::Session::new(wordcraft_doc::Document::new()), crate::Services::default());
        app.session.run("document.setText", &json!({"text": ""})).unwrap();
        let src = json!({"entities": [{"type": "line", "a": [0, 0], "b": [500, 300]}]});
        app.session.run("insert.cad", &json!({"drawing": src})).unwrap();
        app.session.sel = wordcraft_engine::Selection::caret(app.session.sel.focus.clone());
        app.session.run("text.insert", &json!({"text": "\n"})).unwrap();
        app.session.run("insert.cad", &json!({})).unwrap();
        app.run("ui.cadEdit", json!({})).unwrap();
        let own = entities(&app);
        app.run("ui.cadUnderlay", json!({"source": 1})).unwrap();
        let ed = app.cad.as_ref().unwrap();
        let (u, _) = ed.underlay.as_ref().expect("the underlay is shown");
        assert_eq!(entities(&app), own, "its objects are not the drawing's");
        // Its geometry snaps (the end at 500, 300), and select-all leaves it alone.
        assert!(u.snap(Pt::new(499.0, 299.5), 5.0, None, &Snaps::default()).is_some_and(|(p, _)| p.minus(Pt::new(500.0, 300.0)).len() < 1e-9));
        app.run("ui.cadSelect", json!({"all": true})).unwrap();
        assert_eq!(app.cad.as_ref().unwrap().selection.len(), own);
        // Hidden, shown, removed; a source that is gone: nothing, and a message.
        app.run("ui.cadUnderlay", json!({"show": false})).unwrap();
        assert!(app.cad.as_ref().unwrap().underlay.is_none());
        app.run("ui.cadUnderlay", json!({"show": true})).unwrap();
        assert!(app.cad.as_ref().unwrap().underlay.is_some());
        if let Some(ed) = app.cad.as_mut()
            && let Some(un) = ed.drawing.underlay.as_mut()
        {
            un.source = "gone".into();
        }
        refresh_underlay(&mut app);
        assert!(app.cad.as_ref().unwrap().underlay.is_none());
        assert!(app.status_msg.is_some(), "the status bar says why");
        assert!(app.run("ui.cadUnderlay", json!({"source": 2})).is_err(), "not itself");
        app.run("ui.cadInherit", json!({"source": 1})).unwrap();
    }

    /// Match is a large button of the Layers group; Explode and Join one split button that
    /// remembers the one chosen last.
    #[test]
    fn explode_and_join_share_a_button() {
        let mut app = app_with_drawing();
        app.run("ui.cadEdit", json!({})).unwrap();
        assert!(!app.cad.as_ref().unwrap().picks.join);
        app.run("ui.cadTool", json!({"tool": "join"})).unwrap();
        assert!(app.cad.as_ref().unwrap().picks.join);
        app.run("ui.cadTool", json!({"tool": "explode"})).unwrap();
        assert!(!app.cad.as_ref().unwrap().picks.join);
        assert_eq!(EXPLODE.map(|p| p.3), [Tool::Explode, Tool::Join]);
    }

    /// The editor's settings are saved with the app's (`ui.json`): after a restart the editor
    /// opens as it was left, paired buttons included; junk in the file is the defaults.
    #[test]
    fn settings_survive_a_restart() {
        let mut app = app_with_drawing();
        app.run("ui.cadEdit", json!({})).unwrap();
        app.run("ui.cadToggle", json!({"what": "ortho"})).unwrap();
        app.run("ui.cadToggle", json!({"what": "snap.quadrant"})).unwrap();
        app.run("ui.cadTool", json!({"tool": "lineTan"})).unwrap();
        app.run("ui.cadTool", json!({"tool": "chamfer"})).unwrap();
        // Saved with the editor still open.
        let saved = serde_json::to_vec(&app.prefs()).unwrap();
        let mut b = app_with_drawing();
        b.apply_prefs(crate::UiState::from_json(&saved).unwrap());
        b.run("ui.cadEdit", json!({})).unwrap();
        let ed = b.cad.as_ref().unwrap();
        assert!(ed.ortho && !ed.snaps.quadrant);
        assert!(!ed.grid, "the grid is off by default");
        // A grid turned on and saved opens on.
        let on = br#"{"cad": {"grid": true}}"#;
        assert!(crate::UiState::from_json(on).unwrap().cad.grid);
        assert_eq!(ed.picks, Picks { line_tan: true, chamfer: true, ..Picks::default() });
        let junk = br#"{"cad": {"ortho": "yes", "arrayCols": 99999999, "offsetDist": -4}}"#;
        assert_eq!(crate::UiState::from_json(junk).unwrap().cad, CadSettings::default());
        let huge = br#"{"cad": {"arrayCols": 99999999, "offsetDist": -4, "snaps": {"end": false}}}"#;
        let cad = crate::UiState::from_json(huge).unwrap().cad;
        assert_eq!((cad.array_cols, cad.offset_dist), (CadSettings::default().array_cols, CadSettings::default().offset_dist));
        assert!(!cad.snaps.end && cad.snaps.quadrant, "a snap left out is on");
    }

    /// The editor's settings outlive the drawing: the next one opens as the last was left.
    #[test]
    fn settings_are_kept_while_the_program_runs() {
        let mut app = app_with_drawing();
        app.run("ui.cadEdit", json!({})).unwrap();
        for what in ["ortho", "grid", "frame", "layers", "props", "snap.quadrant", "layers.float"] {
            app.run("ui.cadToggle", json!({"what": what})).unwrap();
        }
        app.run("ui.cadClose", json!({})).unwrap();
        app.run("ui.cadEdit", json!({})).unwrap();
        let ed = app.cad.as_ref().unwrap();
        // The grid starts off, so its toggle turned it on.
        assert!(ed.ortho && ed.grid && !ed.frame && ed.layers_panel && !ed.panel && !ed.snaps.quadrant);
        // A detached pane opens detached again.
        assert!(ed.layers_float && !ed.panel_float);
    }

    /// Hatch: a click inside the region; it goes behind everything else.
    #[test]
    fn a_hatch_fills_the_region_clicked() {
        let mut app = app_with_drawing();
        app.run("ui.cadEdit", json!({})).unwrap();
        let ed = app.cad.as_mut().unwrap();
        ed.set_tool(Tool::parse("hatch").unwrap());
        let d = feed(ed, Pt::new(60.0, 30.0), None).expect("a hatch");
        assert!(matches!(&d.entities[0].kind, Kind::Hatch { boundary, .. } if boundary == &["e1".to_string()]));
        // Outside every closed object: a message, nothing made.
        ed.set_tool(Tool::Hatch);
        assert!(feed(ed, Pt::new(-500.0, -500.0), None).is_none() && !ed.message.is_empty());
    }

    /// Scale, Rotate and Mirror work on the selection (typed values or points); Offset keeps its
    /// distance and goes on.
    #[test]
    fn scale_rotate_mirror_and_offset_in_the_editor() {
        let mut app = app_with_drawing();
        app.run("ui.cadEdit", json!({})).unwrap();
        let ed = app.cad.as_mut().unwrap();
        // The starter rectangle alone, scaled by 2 about its corner.
        ed.selection = vec![0];
        ed.set_tool(Tool::parse("sc").unwrap());
        assert!(feed(ed, Pt::new(0.0, 0.0), None).is_none());
        let d = typed_value(ed, "2.0").unwrap().expect("scaled");
        assert!(matches!(&d.entities[0].kind, Kind::Polyline { pts, .. } if pts[2].pt() == Pt::new(240.0, 120.0)));
        ed.drawing = d;
        // Rotated a quarter turn by a point straight up.
        ed.selection = vec![0];
        ed.set_tool(Tool::Rotate);
        feed(ed, Pt::new(0.0, 0.0), None);
        let d = feed(ed, Pt::new(0.0, 5.0), None).expect("rotated");
        assert!(matches!(&d.entities[0].kind, Kind::Polyline { pts, .. } if pts[1].pt().minus(Pt::new(0.0, 240.0)).len() < 1e-9));
        ed.drawing = d;
        // Mirrored: a copy.
        let before = ed.drawing.entities.len();
        ed.selection = vec![0];
        ed.set_tool(Tool::Mirror);
        feed(ed, Pt::new(10.0, 0.0), None);
        let d = feed(ed, Pt::new(10.0, 10.0), None).expect("mirrored");
        assert_eq!(d.entities.len(), before + 1);
        // Mirror with nothing selected asks for objects first.
        ed.selection.clear();
        ed.set_tool(Tool::Mirror);
        assert!(ed.picking);
        // Offset: the distance typed, then the object and the side; kept for the next drawing.
        ed.drawing = d;
        ed.set_tool(Tool::Offset);
        assert!(typed_value(ed, "5.0").is_some());
        feed(ed, Pt::new(-120.0, 100.0), None);
        let d = feed(ed, Pt::new(-200.0, 100.0), None).expect("offset");
        assert_eq!(d.entities.len(), before + 2);
        assert_eq!(ed.tool, Tool::Offset, "it goes on");
        app.run("ui.cadClose", json!({})).unwrap();
        assert_eq!(app.cad_settings.offset_dist, 5.0);
    }

    /// Trim and Extend edit the object picked and go on; Fillet and Chamfer take a typed size
    /// and two lines, kept for the next drawing; a pick on nothing says so.
    #[test]
    fn trim_extend_fillet_and_chamfer_in_the_editor() {
        let mut app = app_with_drawing();
        app.run("ui.cadEdit", json!({})).unwrap();
        let ed = app.cad.as_mut().unwrap();
        let cross = r#"{"entities":[{"type":"line","a":[0,0],"b":[10,0]},{"type":"line","a":[5,-5],"b":[5,5]},
            {"type":"line","a":[20,-5],"b":[20,5]}]}"#;
        ed.drawing = Drawing::from_json(cross).unwrap();
        ed.zoom = 10.0;
        assert!(!Tool::Select.picks_object());
        ed.set_tool(Tool::parse("tr").unwrap());
        assert!(ed.tool.picks_object());
        let d = feed(ed, Pt::new(8.0, 0.1), None).expect("trimmed");
        assert!(matches!(&d.entities[0].kind, Kind::Line { b, .. } if b.pt() == Pt::new(5.0, 0.0)));
        assert_eq!(ed.tool, Tool::Trim, "it goes on");
        ed.drawing = d;
        assert!(feed(ed, Pt::new(50.0, 50.0), None).is_none() && !ed.message.is_empty(), "nothing there");
        ed.set_tool(Tool::parse("ex").unwrap());
        let d = feed(ed, Pt::new(4.5, 0.0), None).expect("extended");
        assert!(matches!(&d.entities[0].kind, Kind::Line { b, .. } if b.pt() == Pt::new(20.0, 0.0)));
        ed.drawing = d;
        // Fillet with radius 2 typed: the two lines and an arc.
        ed.set_tool(Tool::parse("f").unwrap());
        assert!(typed_value(ed, "2.0").is_some());
        assert!(feed(ed, Pt::new(1.0, 0.0), None).is_none());
        let d = feed(ed, Pt::new(5.0, 4.0), None).expect("filleted");
        assert!(d.entities.iter().any(|e| matches!(&e.kind, Kind::Arc { r, .. } if r.value == 2.0)));
        // Chamfer 1 on a fresh corner.
        ed.drawing = Drawing::from_json(cross).unwrap();
        ed.set_tool(Tool::Chamfer);
        typed_value(ed, "1.0");
        feed(ed, Pt::new(1.0, 0.0), None);
        let d = feed(ed, Pt::new(5.0, 4.0), None).expect("chamfered");
        assert_eq!(d.entities.len(), 4);
        // Parallel lines: a message, nothing changed.
        ed.drawing = Drawing::from_json(r#"{"entities":[{"type":"line","a":[0,0],"b":[10,0]},{"type":"line","a":[0,1],"b":[10,1]}]}"#).unwrap();
        feed(ed, Pt::new(1.0, 0.0), None);
        assert!(feed(ed, Pt::new(1.0, 1.0), None).is_none() && !ed.message.is_empty());
        app.run("ui.cadClose", json!({})).unwrap();
        assert_eq!((app.cad_settings.fillet_radius, app.cad_settings.chamfer_dist), (2.0, 1.0));
    }

    /// Explode and Join act on the selection at once; Match Properties goes on from its
    /// source; Stretch takes a window and two points; the arrays take typed counts.
    #[test]
    fn explode_join_match_stretch_and_arrays_in_the_editor() {
        let mut app = app_with_drawing();
        app.run("ui.cadEdit", json!({})).unwrap();
        let ed = app.cad.as_mut().unwrap();
        let rect = r#"{"layers":[{"name":"0"},{"name":"A"}],"entities":[
            {"type":"polyline","pts":[[0,0],[10,0],[10,5],[0,5]],"closed":true},
            {"type":"line","layer":"A","a":[20,0],"b":[30,0]}]}"#;
        ed.drawing = Drawing::from_json(rect).unwrap();
        ed.zoom = 10.0;
        // Explode, noun-verb: four lines selected.
        ed.selection = vec![0];
        ed.set_tool(Tool::parse("x").unwrap());
        let d = immediate(ed).expect("exploded");
        assert_eq!((d.entities.len(), ed.selection.len(), ed.tool), (5, 4, Tool::Select));
        ed.drawing = d;
        // Join, verb-noun: pick, Enter, joined back into one closed polyline.
        ed.selection.clear();
        ed.set_tool(Tool::Join);
        assert!(ed.picking && immediate(ed).is_none());
        ed.selection = vec![0, 1, 2, 3];
        ed.enter();
        let d = immediate(ed).expect("joined");
        assert!(matches!(&d.entities[0].kind, Kind::Polyline { closed: true, .. }));
        ed.drawing = d;
        // Match Properties: the line on layer A gives the rectangle its layer.
        ed.set_tool(Tool::parse("ma").unwrap());
        assert!(feed(ed, Pt::new(25.0, 0.0), None).is_none());
        let d = feed(ed, Pt::new(5.0, 0.0), None).expect("matched");
        assert_eq!(d.entities[0].layer, "A");
        assert_eq!(ed.points.len(), 1, "it goes on from the source");
        ed.drawing = d;
        // Stretch the rectangle's right side by 5.
        ed.set_tool(Tool::parse("s").unwrap());
        for q in [(8.0, -1.0), (12.0, 6.0), (0.0, 0.0)] {
            assert!(feed(ed, Pt::new(q.0, q.1), None).is_none());
        }
        let d = feed(ed, Pt::new(5.0, 0.0), None).expect("stretched");
        assert!(matches!(&d.entities[0].kind, Kind::Polyline { pts, .. } if pts[1].pt() == Pt::new(15.0, 0.0)));
        ed.drawing = d;
        // A 2×2 rectangular array of the line, then a polar one of 4.
        ed.selection = vec![1];
        ed.set_tool(Tool::parse("ar").unwrap());
        assert!(typed_counts(ed, "2x2"));
        assert_eq!((ed.array_cols, ed.array_rows), (2, 2));
        feed(ed, Pt::new(0.0, 0.0), None);
        let d = feed(ed, Pt::new(10.0, 10.0), None).expect("rectangular array");
        assert_eq!(d.entities.len(), 5);
        ed.drawing = d;
        ed.selection = vec![1];
        ed.set_tool(Tool::ArrayPolar);
        assert!(typed_value(ed, "4.0").is_some());
        let d = feed(ed, Pt::new(0.0, 0.0), None).expect("polar array");
        assert_eq!(d.entities.len(), 8);
        assert!(typed_value(ed, "1.0").is_some() && ed.array_count == 4, "too few items: kept");
        app.run("ui.cadClose", json!({})).unwrap();
        assert_eq!((app.cad_settings.array_cols, app.cad_settings.array_count), (2, 4));
    }

    /// The owner: an array is one object, and its items end exactly at the end point, keep a
    /// spacing exactly or are spread within one. F, I, S and a typed spacing at the command line,
    /// the menu's command; a click on one item picks the whole array; Explode ungroups it.
    #[test]
    fn array_spacing_and_one_object_in_the_editor() {
        let mut app = app_with_drawing();
        app.run("ui.cadEdit", json!({})).unwrap();
        let ed = app.cad.as_mut().unwrap();
        ed.drawing = Drawing::from_json(r#"{"entities":[{"type":"line","a":[0,0],"b":[0,5]},{"type":"circle","c":[50,50],"r":1}]}"#).unwrap();
        ed.zoom = 10.0;
        let starts = |d: &Drawing| -> Vec<f64> {
            let mut v: Vec<f64> = d.entities.iter().filter_map(|e| if let Kind::Line { a, .. } = &e.kind { Some(a.pt().x) } else { None }).collect();
            v.sort_by(f64::total_cmp);
            v
        };
        // Fit: five along a line, the last on the end point.
        ed.selection = vec![0];
        ed.set_tool(Tool::ArrayRect);
        assert!(typed_counts(ed, "5x1"));
        assert!(series::typed_option(ed, "f") && ed.array_spacing == strix_cad::Spacing::Fit);
        feed(ed, Pt::new(0.0, 0.0), None);
        let d = feed(ed, Pt::new(100.0, 0.0), None).expect("fit");
        assert_eq!(starts(&d), vec![0.0, 25.0, 50.0, 75.0, 100.0]);
        assert!(ed.message.contains('5'), "{}", ed.message);
        // One object: a click on any item picks the five, not the circle.
        ed.drawing = d;
        ed.set_tool(Tool::Select);
        ed.pick_into(vec![4], false);
        assert_eq!(ed.selection.len(), 5);
        assert!(!ed.selection.contains(&1));
        // Explode: on their own again.
        ed.set_tool(Tool::Explode);
        let d = immediate(ed).expect("ungrouped");
        assert!(d.entities.iter().all(|e| e.group.is_none()));
        ed.drawing = d;
        ed.clear_selection();
        ed.pick_into(vec![4], false);
        assert_eq!(ed.selection.len(), 1);
        // A spacing typed (in the input unit): exact spacing, the rest left over.
        let mut one = Drawing::from_json(r#"{"entities":[{"type":"line","a":[0,0],"b":[0,5]}]}"#).unwrap();
        one.unit = strix_cad::Unit::Mm;
        ed.drawing = one.clone();
        ed.selection = vec![0];
        ed.set_tool(Tool::ArrayRect);
        assert!(series::typed_pitch(ed, "30"));
        assert_eq!((ed.array_spacing, ed.array_pitch), (strix_cad::Spacing::Pitch, 30.0));
        assert!(series::prompt(ed).contains("30"), "{}", series::prompt(ed));
        feed(ed, Pt::new(0.0, 0.0), None);
        let d = feed(ed, Pt::new(100.0, 0.0), None).expect("pitch");
        assert_eq!(starts(&d), vec![0.0, 30.0, 60.0, 90.0]);
        // Spread (S, not Stretch, at the array's prompt): four spaces of 25.
        ed.drawing = one;
        ed.selection = vec![0];
        ed.set_tool(Tool::ArrayRect);
        ed.command = "s".into();
        run_typed(ed, None, false);
        assert_eq!((ed.tool, ed.array_spacing), (Tool::ArrayRect, strix_cad::Spacing::Spread));
        feed(ed, Pt::new(0.0, 0.0), None);
        let d = feed(ed, Pt::new(100.0, 0.0), None).expect("spread");
        assert_eq!(starts(&d), vec![0.0, 25.0, 50.0, 75.0, 100.0]);
        // The menu's command, kept with the settings; junk refused.
        assert!(app.run("ui.cadArrayMode", json!({"spacing": "fit", "pitch": 12.5})).is_ok());
        assert!(app.run("ui.cadArrayMode", json!({"spacing": "zigzag"})).is_err());
        assert!(app.run("ui.cadArrayMode", json!({"pitch": -1})).is_err());
        app.run("ui.cadClose", json!({})).unwrap();
        assert_eq!((app.cad_settings.array_spacing, app.cad_settings.array_pitch), (strix_cad::Spacing::Fit, 12.5));
    }

    /// The editor and `cad.scale` share one logic: the same requests give the same scale and
    /// fit (the `fixed` flag too).
    #[test]
    fn the_editor_and_cad_scale_agree() {
        let mut app = app_with_drawing();
        let mut doc = app_with_drawing();
        app.run("ui.cadEdit", json!({})).unwrap();
        for req in [
            json!({"max": true}),
            json!({"scale": 50}),
            json!({"max": {"width": 400, "height": 300}}),
            json!({"auto": true}),
            json!({"max": {"width": 150}}),
        ] {
            let a = app.run("ui.cadScale", req.clone()).unwrap();
            let b = doc.session.run("cad.scale", &req).unwrap();
            let d = &app.cad.as_ref().unwrap().drawing;
            assert_eq!(b["scale"], json!(d.scale), "{req}: {a} / {b}");
            assert_eq!(b["fit"], d.fit.map(|f| json!({"width": f.width, "height": f.height, "fixed": f.fixed})).unwrap_or(json!(null)), "{req}");
        }
    }

    /// CAD Output › Scale: a maximum size from the page, the scale fitted to it, a scale picked
    /// among those that fit, one that does not refused, no limit again.
    #[test]
    fn the_editor_sets_the_maximum_size_and_scale() {
        let mut app = app_with_drawing();
        app.run("ui.cadEdit", json!({})).unwrap();
        let r = app.run("ui.cadScale", json!({"max": {"width": 60}})).unwrap();
        // The 120 mm starter rectangle with its dimensions in 60 mm: the first scale that fits.
        let d = app.cad.as_ref().unwrap().drawing.clone();
        let offered = d.fitting_scales(None);
        let first = offered[0];
        assert_eq!(r["scale"], json!(first), "{r}");
        assert!(first > 2.0 && !offered.contains(&1.0));
        app.run("ui.cadScale", json!({"scale": offered[1]})).unwrap();
        assert!(app.cad.as_ref().unwrap().drawing.fit.unwrap().fixed);
        assert!(app.run("ui.cadScale", json!({"scale": 1})).is_err());
        app.run("ui.cadScale", json!({"auto": true})).unwrap();
        assert_eq!(app.cad.as_ref().unwrap().drawing.scale, first);
        app.run("ui.cadScale", json!({"max": false})).unwrap();
        assert!(app.cad.as_ref().unwrap().drawing.fit.is_none());
        app.run("ui.cadScale", json!({"scale": 1})).unwrap();
        assert!(app.run("ui.cadScale", json!({"max": "x"})).is_err());
    }

    /// While a drawing is open only its own tabs (and File) can be chosen; closing it opens the
    /// document's tabs again. The Layer Manager toggles.
    #[test]
    fn the_editor_has_its_own_tabs_and_disables_the_others() {
        let mut app = app_with_drawing();
        app.run("ui.cadEdit", json!({})).unwrap();
        for tab in TABS {
            app.run("ui.tab", json!({"tab": tab})).unwrap();
            assert_eq!(app.ui.tab, tab);
        }
        assert!(app.run("ui.tab", json!({"tab": "Home"})).is_err(), "the document's tabs are off");
        // No CAD View tab: its toggles and Zoom Fit are in the status line.
        assert!(app.run("ui.tab", json!({"tab": "CAD View"})).is_err());
        assert_eq!(AID_BUTTONS.map(|a| a.1), ["snap", "grid", "ortho"]);
        assert_eq!(app.ui.tab, "CAD Output");
        app.run("ui.cadToggle", json!({"what": "layers"})).unwrap();
        assert!(app.cad.as_ref().unwrap().layers_panel);
        app.run("ui.cadClose", json!({})).unwrap();
        app.run("ui.tab", json!({"tab": "Home"})).unwrap();
        assert_eq!(app.ui.tab, "Home");
    }

    #[test]
    fn tools_parse_their_names_and_aliases() {
        assert_eq!(Tool::parse("l"), Some(Tool::Line));
        assert_eq!(Tool::parse("rettangolo"), Some(Tool::Rect));
        assert_eq!(Tool::parse("dimVertical"), Some(Tool::Dim(Orient::Vertical)));
        assert_eq!(Tool::parse("nope"), None);
    }

    #[test]
    fn grid_steps_are_round_numbers() {
        for zoom in [0.001, 0.37, 1.0, 18.0, 250.0, 1e6] {
            let s = grid_step(zoom);
            assert!(s * zoom >= 18.0 - 1e-9, "{zoom} {s}");
            let m = s / 10f64.powf(s.log10().floor());
            assert!([1.0, 2.0, 5.0, 10.0].iter().any(|x| (m - x).abs() < 1e-9), "{s}");
        }
    }

    /// Found in review: a hot grip and the previous selection name objects by index, so after a
    /// Delete (or an undo) they named other objects: the next click moved an object that was
    /// never selected, and Previous selected the survivors.
    #[test]
    fn a_deletion_leaves_no_grip_or_previous_selection_behind() {
        let mut app = app_with_drawing();
        app.run("ui.cadEdit", json!({})).unwrap();
        let ed = app.cad.as_mut().unwrap();
        let mut d = ed.drawing.clone();
        d.add(Entity::new(Kind::Line { a: P::new(-100.0, -100.0), b: P::new(-50.0, -100.0) })).unwrap();
        d.add(Entity::new(Kind::Line { a: P::new(-100.0, -200.0), b: P::new(-50.0, -200.0) })).unwrap();
        commit(&mut app, &d);
        let n = entities(&app);
        let ed = app.cad.as_mut().unwrap();
        ed.selection = vec![n - 2];
        ed.grip = Some((n - 2, Grip::B, Pt::new(-50.0, -100.0)));
        app.run("ui.cadDelete", json!({})).unwrap();
        let ed = app.cad.as_mut().unwrap();
        assert_eq!(ed.drawing.entities.len(), n - 1);
        assert!(ed.grip.is_none(), "the grip was the deleted line's");
        assert!(ed.selection.is_empty() && ed.previous.is_empty(), "{:?} {:?}", ed.selection, ed.previous);
        // An undo in the document while a grip is hot: the grip does not go on either.
        ed.grip = Some((0, Grip::A, Pt::new(0.0, 0.0)));
        app.run("edit.undo", json!({})).unwrap();
        reload(&mut app);
        assert!(app.cad.as_ref().unwrap().grip.is_none());
    }

    /// Found in review: Scale's second click on the base point (a double click) was a factor of
    /// 0, every selected object shrunk to that point.
    #[test]
    fn a_second_click_on_the_base_point_does_not_scale_to_nothing() {
        let mut app = app_with_drawing();
        app.run("ui.cadEdit", json!({})).unwrap();
        let ed = app.cad.as_mut().unwrap();
        ed.selection = vec![0];
        ed.set_tool(Tool::Scale);
        assert!(feed(ed, Pt::new(10.0, 10.0), None).is_none());
        assert!(feed(ed, Pt::new(10.0, 10.0), None).is_none(), "no drawing made");
        assert_eq!(ed.points, [Pt::new(10.0, 10.0)], "the base point is kept");
        assert!(!ed.message.is_empty());
        assert!(feed(ed, Pt::new(12.0, 10.0), None).is_some(), "a point away from it scales");
    }

    /// Found in review: a second click with the Text tool (to put the text elsewhere) left two
    /// points, and what was typed next was read as a point instead of the text.
    #[test]
    fn the_text_tool_keeps_one_point_the_last_clicked() {
        let mut app = app_with_drawing();
        app.run("ui.cadEdit", json!({})).unwrap();
        let ed = app.cad.as_mut().unwrap();
        ed.set_tool(Tool::Text);
        assert!(feed(ed, Pt::new(10.0, 10.0), None).is_none());
        assert!(feed(ed, Pt::new(30.0, 40.0), None).is_none());
        assert_eq!(ed.points, [Pt::new(30.0, 40.0)]);
    }

    /// Found in review: `ui.cadSelect` by id took objects on a locked layer, which Delete and
    /// Move then changed; a click never picks them.
    #[test]
    fn selecting_by_id_leaves_locked_layers_alone() {
        let mut app = app_with_drawing();
        app.run("ui.cadEdit", json!({})).unwrap();
        let ed = app.cad.as_mut().unwrap();
        let id = ed.drawing.entities[0].id.clone();
        assert_eq!(app.run("ui.cadSelect", json!({"ids": [id]})).unwrap()["selected"], json!(1));
        let ed = app.cad.as_mut().unwrap();
        let layer = ed.drawing.entities[0].layer.clone();
        for l in ed.drawing.layers.iter_mut().filter(|l| l.name == layer) {
            l.locked = true;
        }
        assert_eq!(app.run("ui.cadSelect", json!({"ids": [id]})).unwrap()["selected"], json!(0));
    }

    /// Found in review: a hatch goes behind everything, so every index moves on by one, and the
    /// selection (kept through the Hatch tool) named the wrong objects.
    #[test]
    fn a_hatch_made_behind_keeps_the_selection_on_its_objects() {
        let mut app = app_with_drawing();
        app.run("ui.cadEdit", json!({})).unwrap();
        let ed = app.cad.as_mut().unwrap();
        ed.selection = vec![0];
        let id = ed.drawing.entities[0].id.clone();
        ed.set_tool(Tool::Hatch);
        let d = feed(ed, Pt::new(60.0, 30.0), None).expect("a hatch");
        let selected: Vec<&str> = ed.selection.iter().filter_map(|&i| d.entities.get(i)).map(|e| e.id.as_str()).collect();
        assert_eq!(selected, [id.as_str()]);
    }

    /// Found in review: a block waiting for its insertion point outlived the tool, so the first
    /// click of the Line chosen next inserted the block.
    #[test]
    fn choosing_a_tool_gives_up_a_block_waiting_for_its_point() {
        let mut app = app_with_drawing();
        app.run("ui.cadEdit", json!({})).unwrap();
        let ed = app.cad.as_mut().unwrap();
        ed.block.pick = Some(blocks::Pending::Insert { name: "door".into(), factor: 1.0, angle: 0.0 });
        ed.set_tool(Tool::Line);
        assert!(ed.block.pick.is_none());
    }

    /// Found in review: zoomed in on a detail, a dashed guide or selected object is millions of
    /// points long on screen; a dash every few points of it took the memory and, further in,
    /// never ended. Only what is near the visible area is dashed.
    #[test]
    fn dashes_are_only_made_near_the_visible_area() {
        let clip = Rect::from_min_size(pos2(0.0, 0.0), vec2(1000.0, 800.0));
        let stroke = Stroke::new(1.0, Color32::BLACK);
        let far = clipped_dashes(clip, &[pos2(-1e9, 400.0), pos2(1e9, 400.0)], stroke, 5.0, 3.0);
        assert!(!far.is_empty() && far.len() < 2000, "{}", far.len());
        // Wholly outside, or not numbers: nothing.
        assert!(clipped_dashes(clip, &[pos2(-1e9, -1e7), pos2(1e9, -1e7)], stroke, 5.0, 3.0).is_empty());
        assert!(clipped_dashes(clip, &[pos2(f32::NAN, 0.0), pos2(10.0, f32::INFINITY)], stroke, 5.0, 3.0).is_empty());
        // On screen: as egui dashes it.
        let near = [pos2(10.0, 10.0), pos2(90.0, 10.0), pos2(90.0, 50.0)];
        assert_eq!(clipped_dashes(clip, &near, stroke, 5.0, 3.0).len(), Shape::dashed_line(&near, stroke, 5.0, 3.0).len());
        assert_eq!(clip_segment(clip, pos2(-50.0, 100.0), pos2(50.0, 100.0)), Some([pos2(0.0, 100.0), pos2(50.0, 100.0)]));
    }

    /// The docs: Ctrl+Z and Ctrl+Y undo and redo in the editor. Found in review: nothing took
    /// them there (the command line, a text box, kept them for its own text).
    #[test]
    fn ctrl_z_and_ctrl_y_undo_and_redo_in_the_editor() {
        let mut app = app_with_drawing();
        app.run("ui.cadEdit", json!({})).unwrap();
        let mut d = app.cad.as_ref().unwrap().drawing.clone();
        d.add(Entity::new(Kind::Line { a: P::new(-100.0, -100.0), b: P::new(-50.0, -100.0) })).unwrap();
        commit(&mut app, &d);
        let mut d = app.cad.as_ref().unwrap().drawing.clone();
        d.add(Entity::new(Kind::Line { a: P::new(-100.0, -200.0), b: P::new(-50.0, -200.0) })).unwrap();
        commit(&mut app, &d);
        assert_eq!(entities(&app), 5);
        let mut h = egui_kittest::Harness::builder().with_accessibility_check(false).with_size(egui::vec2(1440.0, 900.0)).build_ui_state(
            |ui, app: &mut WordApp| {
                let ctx = ui.ctx().clone();
                app.logic(&ctx);
                app.ui(ui);
            },
            app,
        );
        h.run_steps(3);
        h.event(egui::Event::PointerMoved(pos2(500.0, 500.0)));
        h.run_steps(2);
        h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
        h.run_steps(3);
        assert_eq!(entities(h.state()), 4, "one step undone");
        h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Y);
        h.run_steps(3);
        assert_eq!(entities(h.state()), 5, "and redone");
    }
}

#[cfg(test)]
mod max_size_kittest {
    use super::*;
    use egui_kittest::kittest::Queryable;

    type H = egui_kittest::Harness<'static, WordApp>;

    /// Click the field showing `value` (a real pointer click: it starts typing), type `text` over
    /// it and press Enter.
    fn type_into(h: &mut H, value: &str, text: &str) {
        let at = h.query_by_value(value).map(|n| n.rect().center()).unwrap_or_else(|| panic!("no field shows {value}"));
        h.event(egui::Event::PointerMoved(at));
        h.step();
        for pressed in [true, false] {
            h.event(egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE });
            h.step();
        }
        h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
        h.event(egui::Event::Text(text.into()));
        h.run_steps(2);
        h.key_press(egui::Key::Enter);
        h.run_steps(4);
    }

    /// The owner: a text was only taken at its insertion point. The editor measures each text
    /// with the font it draws it in, so its box (picked inside, gripped at its corners) is the
    /// text's real size, its placeholders filled.
    #[test]
    fn texts_are_measured_as_drawn() {
        let mut app = WordApp::new(wordcraft_engine::Session::new(wordcraft_doc::Document::new()), crate::Services::default());
        app.session.run("document.setText", &json!({"text": ""})).unwrap();
        let drawing = json!({"unit": "mm", "scale": 1, "entities": [
            {"id": "a", "type": "text", "p": [0, 0], "value": "iiii", "height": 5},
            {"id": "b", "type": "text", "p": [0, 20], "value": "MMMM", "height": 5}]});
        app.session.run("insert.cad", &json!({"drawing": drawing})).unwrap();
        app.run("ui.cadEdit", json!({})).unwrap();
        let mut h = egui_kittest::Harness::builder().with_accessibility_check(false).with_size(egui::vec2(1440.0, 900.0)).build_ui_state(
            |ui, app: &mut WordApp| {
                let ctx = ui.ctx().clone();
                app.logic(&ctx);
                app.ui(ui);
            },
            app,
        );
        h.run_steps(2);
        let d = &h.state().cad.as_ref().unwrap().drawing;
        let (a, b) = (d.text_widths.get("a", "iiii").unwrap(), d.text_widths.get("b", "MMMM").unwrap());
        assert!(a > 0.0 && b > a * 2.0, "narrow and wide letters measured apart: {a} {b}");
        let e = d.entities.iter().find(|e| e.id == "b").unwrap();
        let corners = d.text_box(e).unwrap();
        assert!((corners[1].x - b * 5.0 / 0.7).abs() < 1e-6, "the box is the measured width: {corners:?}");
    }

    /// The owner: a selected text's box was lower than its letters. The canvas drew a text's
    /// line bottom (below the descenders) at its baseline; now its baseline is there, as on the
    /// page, so the letters sit in the box: the baseline is well above the line's bottom.
    #[test]
    fn texts_are_drawn_on_their_baseline() {
        let found = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let into = found.clone();
        let mut h = egui_kittest::Harness::new_ui(move |ui| {
            let look = strix_cad::TextLook::default();
            for text in ["q = 12 kN/m", "Ag", "x_1"] {
                let galley = ui.painter().layout_job(text_job(text, 100.0, Color32::BLACK, Color32::BLACK, &look));
                into.borrow_mut().push((text, galley_baseline(&galley), galley.size().y));
            }
        });
        h.run_steps(1);
        let found = found.borrow();
        assert!(!found.is_empty());
        for &(text, base, bottom) in found.iter() {
            let base = base.unwrap();
            assert!(base > bottom * 0.5 && base < bottom - 10.0, "{text}: baseline {base} of {bottom}");
        }
    }

    /// The owner: in CAD Output the maximum size's fields couldn't be changed. A typed value was
    /// dropped (the field showed the drawing's value again before it was applied) and the Height
    /// row fell below the ribbon.
    #[test]
    fn cad_output_fields_take_typed_values() {
        let mut app = WordApp::new(wordcraft_engine::Session::new(wordcraft_doc::Document::new()), crate::Services::default());
        app.session.run("document.setText", &json!({"text": ""})).unwrap();
        app.session.run("insert.cad", &json!({})).unwrap();
        app.run("ui.cadEdit", json!({})).unwrap();
        app.run("ui.cadScale", json!({"max": {"width": 150, "height": 120}})).unwrap();
        let mut h = egui_kittest::Harness::builder().with_accessibility_check(false).with_size(egui::vec2(1440.0, 900.0)).build_ui_state(
            |ui, app: &mut WordApp| {
                let ctx = ui.ctx().clone();
                app.logic(&ctx);
                app.ui(ui);
            },
            app,
        );
        h.run_steps(2);
        h.state_mut().ui.tab = "CAD Output".into();
        h.run_steps(4);
        // Every field is inside the ribbon: within its content height under the tabs (not under
        // the group names)
        let tabs = h.query_by_label("CAD Output").map(|n| n.rect().max.y).unwrap();
        let bottom = tabs + 4.0 + crate::widgets::CONTENT_H;
        for v in ["150 mm", "120 mm", "2.0 mm"] {
            let r = h.query_by_value(v).map(|n| n.rect()).unwrap();
            assert!(r.max.y <= bottom + 2.0, "{v} at {r:?}, the ribbon's buttons end at {bottom}");
        }
        type_into(&mut h, "150 mm", "80");
        type_into(&mut h, "120 mm", "60");
        let fit = h.state().cad.as_ref().and_then(|e| e.drawing.fit).unwrap();
        assert_eq!((fit.width, fit.height), (80.0, 60.0));
        type_into(&mut h, "2.0 mm", "3");
        assert_eq!(h.state().cad.as_ref().map(|e| e.drawing.padding.top), Some(3.0));
    }
}
