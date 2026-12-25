//! The editor's tools: what a click does, how a circle or an arc is given, and the prompt each
//! step shows.

use super::{Color32, Orient, constraints};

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
    pub(super) fn label(self) -> &'static str {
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
    pub(super) fn tip(self) -> &'static str {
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
    pub(super) fn icon(self) -> &'static str {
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
    pub(super) fn label(self) -> &'static str {
        match self {
            ArcMode::CentreStartEnd => "Centre, Start, End",
            ArcMode::ThreePoints => "3 Points",
            ArcMode::StartCentreEnd => "Start, Centre, End",
            ArcMode::StartEndRadius => "Start, End, Radius",
        }
    }

    /// What the Arc button's top part does in this way (its tooltip).
    pub(super) fn tip(self) -> &'static str {
        match self {
            ArcMode::CentreStartEnd => "Arc: centre, start, end (counter-clockwise)",
            ArcMode::ThreePoints => "Arc: start, a point on it, end",
            ArcMode::StartCentreEnd => "Arc: start, centre, end (counter-clockwise)",
            ArcMode::StartEndRadius => "Arc: start, end, radius",
        }
    }

    /// Its icon (`icons.rs`).
    pub(super) fn icon(self) -> &'static str {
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
    pub(super) fn takes_selection(self) -> bool {
        matches!(
            self,
            Tool::Move | Tool::Copy | Tool::Scale | Tool::Rotate | Tool::Mirror | Tool::Explode | Tool::Join | Tool::ArrayRect | Tool::ArrayPolar
        )
    }

    /// The commands that act on the selection at once, without points.
    pub(super) fn immediate(self) -> bool {
        matches!(self, Tool::Explode | Tool::Join)
    }

    /// The next click picks an object rather than a point: no snaps move it.
    pub(super) fn picks_object(self) -> bool {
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
    pub(super) fn prompt(self, n: usize) -> &'static str {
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
