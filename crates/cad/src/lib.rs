//! Strix CAD drawings (see `docs/cad.md`).
//!
//! A [`Drawing`] is a 2D drafting model in real-world units (millimetres, centimetres or metres,
//! y up, angles in degrees counter-clockwise) drawn at a scale `1:N` on paper. It holds layers and
//! entities: lines, circles, arcs, polylines, points, texts and dimensions. Every coordinate,
//! radius and angle is a [`Num`]: a number, or an expression of the document's calculation
//! parameters (`"L"`, `"b/2 + 10 mm"`), so a drawing follows the results of the calculations
//! before it ([`Drawing::resolve`]). Dimension labels show the measured size (`<>`) or a
//! parameter (`{{L}}`).
//!
//! [`Drawing::render`] turns the drawing into [`Prim`]itives in paper millimetres (y down), the
//! one geometry that the page, the PDF and the editor all draw. Stroke widths, text heights,
//! dimension offsets and ticks are paper sizes and do not scale.
//!
//! Hostile input never panics: sizes are clamped, counts capped, non-finite numbers rejected.
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unimplemented, clippy::todo, clippy::unreachable)]

mod blocks;
mod constraints;
mod dim_parts;
mod dims;
mod edit;
mod geom;
mod hatch;
mod input;
pub mod kernel;
mod model;
mod modify;
mod pick;
mod props;
mod render;
mod rework;
mod select;
mod series;
mod spans;
mod strip;
mod styles;
mod svg;
mod trim;
mod underlay;

#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_answer;
#[cfg(test)]
mod tests_blocks;
#[cfg(test)]
mod tests_coherence;
#[cfg(test)]
mod tests_constraints;
#[cfg(test)]
mod tests_dims;
#[cfg(test)]
mod tests_fuzz;
#[cfg(test)]
mod tests_pick;
#[cfg(test)]
mod tests_rework;
#[cfg(test)]
mod tests_series;
#[cfg(test)]
mod tests_styles;
#[cfg(test)]
mod tests_underlay;

pub use blocks::{Block, BlockInfo, Insert, MAX_BLOCKS};
pub use constraints::{Constraint, ConstraintKind, MAX_CONSTRAINTS, MAX_ITERATIONS, SolveReport, TOLERANCE};
pub use dim_parts::DimParts;
pub use edit::{Grip, SnapKind, Snaps, dim_offset, outline};
pub use geom::{Pt, bulge_points, seg_dist};
pub use input::{InputError, Units, parse_length, parse_point, parse_point_in};
pub use model::{
    Align, Dash, DimStyle, DimUnits, Drawing, Ends, Entity, Fit, Kind, Layer, LevelFill, MAX_PADDING, MAX_STYLES, Mark, NamedDimStyle, Num, Orient,
    P, Padding, Pattern, STANDARD, Side, Stroke, TextLook, TextStyle, Unit, fill,
};
pub use modify::Affine;
pub use pick::TextWidths;
pub use props::{ALIGNS, ENDS, Field, FieldKind, LEVEL_FILLS, MARKS, ORIENTS, PATTERNS, SIDES, num_text};
pub use render::{Anchor, Prim, Rendered, SCALE_RANGE, parse_scale, scale_text, standard_scales};
pub use rework::MAX_ARRAY;
pub use select::{Family, Focus, Order, SelectOption, StrokeEdit, families, point_in_polygon};
pub use series::{Series, Spacing, series_axis};
pub use spans::{Span, SpanKind, spans};
pub use strip::StripShape;
pub use styles::StyleKind;
pub use svg::MISSING_COLOR;
pub use underlay::{Inherited, MAX_UNDERLAY_ENTITIES, UnderSource, Underlay};

/// Marks the start and end of a unit in a text (`L = 4.5 \u{1F}m\u{1E}`), so it can be set in
/// the document's Unit style. Never part of what is shown.
pub const UNIT_START: char = '\u{1F}';
pub const UNIT_END: char = '\u{1E}';
/// Marks a placeholder whose parameter is not defined (`[L?]`), drawn in red.
pub const MISSING_START: char = '\u{1D}';
pub const MISSING_END: char = '\u{1C}';

/// Marks a parameter set as an equation (`{{L}}` filled), and within it the parameter's symbol
/// (`F_k`: italic, its subscript lowered); see [`spans`].
pub const MATH_START: char = '\u{18}';
pub const MATH_END: char = '\u{17}';
pub const SYM_START: char = '\u{1A}';
pub const SYM_END: char = '\u{19}';

/// True for the marker characters above (never shown).
pub fn is_marker(c: char) -> bool {
    matches!(c, UNIT_START | UNIT_END | MISSING_START | MISSING_END | MATH_START | MATH_END | SYM_START | SYM_END)
}

/// Most entities in one drawing.
pub const MAX_ENTITIES: usize = 5000;
/// Most layers in one drawing.
pub const MAX_LAYERS: usize = 64;
/// Most vertices in one polyline.
pub const MAX_VERTICES: usize = 10_000;
/// Largest coordinate magnitude, in drawing units.
pub const MAX_COORD: f64 = 1e9;
/// Largest serialized drawing accepted by [`Drawing::from_json`], in bytes.
pub const MAX_JSON_BYTES: usize = 8 << 20;
