# CAD drawings

> **Status:** stages 1–4 done (model, parametric coordinates, rendering, point entry; drawings in the document, saved, redrawn with the calculations, kept through Word; the editor with its draw, modify, dimension, hatch, block and underlay tools); constraints and driving dimensions with their editor tools · **Last updated:** 2026-12-01 · **Change:** constraints in the editor (CAD Annotate › Constraints, symbols, Properties, status line); previously: docs brought up to date (stages, the editor's tabs and groups, Move, Copy, Scale, Rotate and Mirror previews); previously: the underlay printed with a drawing counts in its fitted scale, its picture and Zoom Fit, and shows its source's parameters' values and settings; the underlay's layers and all its styles (its Standard dimension style too) nested under the source's name, its layers not printed with an underlay that is not, removed only when empty; length parameters in dimension texts written as the dimension style writes sizes, a `{x}` button beside annotation texts; the Dimension line object snap; a right angle picked anywhere in its square; the style windows keep the keyboard and line up; previously: every length shown and typed in the input unit (the Properties pane's fields, `ui.cadProps`, status line, dimension overlay, block size), the drawing's unit no longer shown; previously: the rectangular array from a base point to an end point (fit, exact spacing, spread), arrays one object (a group, Explode ungroups); previously: texts picked in their box with corner grips, arrowheads picked inside, a hatch's boundary grips; previously: drawing names (slugs, `cad.name`) shown in the underlay list; Arc ways (3 points; centre, start, end; start, centre, end; start, end, radius) on an Arc split button; Polyline on the Line split button, Text only in its own group; drawings are drawn in millimetres (one in cm or m converted in the editor and saved so with the first edit, `Drawing::to_mm`, its expressions kept by `exprUnit`), the Units group only has the input unit; the status line's Snap arrow (object snaps menu, all on or off) in place of the nine object snap icons; scale and name editable in the Properties pane; a new Offset icon; previously: underlays (another drawing of the document under this one, to trace over) and inherited layers and styles; style windows (Dimension, Level, Text Style); units shown in dimension and level texts; dimension and level texts moved with a grip (`textShift`); slope ticks (barbette) and Flip Side for strips; a drawing knows the space where it sits; scales typed by hand; object snaps, Snap, Grid, Ortho and Zoom Fit in the status line (no CAD View tab); Match large beside the Layer Manager, Explode/Join one split button, no Undo/Redo in the ribbon; the document's panes hidden while editing; Grid off by default; previously: named text and dimension styles

Strix documents hold technical drawings whose sizes follow the document's calculations: a beam
drawn `L` long redraws when `L` changes, and its dimension shows `L = 4.5 m`. This is a Strix
feature beyond Word parity. The behaviour comes from the owner's earlier prototype (a
Python/Typst editor), re-designed for Strix: one Rust geometry module feeds the page, the PDF
and the editor, where the prototype kept three copies (TypeScript, Python, Typst) in step.

## Model (`crates/cad`, L1, depends on `strix-calc` only)

- A `Drawing` has a **unit** (`mm`, `cm`, `m`; real-world sizes, y up, angles in degrees
  counter-clockwise), a **scale** `1:N` (one unit is `unit_mm / N` paper mm), **layers** and
  **entities** (at most 5000, drawn in order).
- **Layers**: name, colour, stroke width (paper mm), dash (solid, dashed, dotted, dash-dotted,
  dash-double-dotted — a long dash and two dots; patterns in paper mm, so they read the same at any
  scale),
  visible, locked (shown and snapped to, not picked), printed (off: only in the editor, never on
  the page or in the PDF). Layer `0` always exists. An entity's own stroke overrides its layer's
  ("ByLayer").
- **Entities** have a stable `id` (`e1`, `e2`…; edits and dimensions refer to ids, never
  indices) and a layer: `line {a, b}`, `circle {c, r}`, `arc {c, r, start, end}`,
  `polyline {pts, bulges, closed}` (DXF bulges), `point {p}`, `text {p, value, height, angle}`,
  `dim {a, b, offset, orient, text}` (aligned, horizontal or vertical), `angle {c, a, b, r}`,
  `level {p, datum, text, flip, left}` (an elevation mark).
- **Arrowheads** (`"arrows": "start" | "end" | "both"`, Properties › Arrows): an open line,
  arc or polyline carries filled arrowheads at its ends — a force, a distributed load, a
  direction — the dimension style's mark size long and 30° across the tip (ISO 129-1), pointing
  along the path's last stretch at least an arrowhead long (an arc's follows the curve). Closed
  shapes ignore it. Trimmed, exploded or mirrored, each piece keeps only the arrowheads of the
  ends it still has.
- **Paper sizes do not scale**: stroke widths, text heights, dimension offsets, ticks and gaps
  are paper mm; positions are drawing units (the prototype moved the dimension offset to paper
  mm because it drifted with the scale).
- **Input unit** (`input`: `mm`, `cm` or `m`; Properties with nothing selected › Input unit,
  CAD Annotate › Units, `ui.cadInputUnit`): the one unit the user sees. The drawing's own unit
  (millimetres in the editor) is an internal convention, never shown: every length is shown and
  typed in the input unit — the command line's points (`x,y`, `@dx,dy`, `@d<a`, direct
  distances), radii and diameters, the Offset, Fillet and Chamfer distances, the Properties
  pane's coordinates, radii, lengths, diameters and scaled distances (`Drawing::fields_typed`,
  `set_field_typed`; `ui.cadProps` the same), the status line's coordinates and distances, the
  dimension overlay's scaled size and a new block's size — converted to and from the drawing's
  unit (`unit`); left out, the drawing's own. A value written with its unit is read in that
  (`2.5m`, `@300mm<45`, `120cm;2m`; `strix_cad::parse_point_in`, `parse_length`). Expressions
  (`L/2`) are kept as written. Angles, factors, counts and paper sizes (mm) are not lengths. The
  status line shows it (`Unit: m`).
- **Dimension style defaults** (ISO 129 / ISO 128 practice): text 2.5 mm, thin lines 0.18 mm
  (`lineWidth`; a dimension's own stroke width wins), ticks 3 mm drawn heavier (about 0.5 mm),
  extension lines from 1 mm off the object to 2 mm past the dimension line, and with ticks or
  dots the dimension line runs 1.5 mm past the extension lines (`lineOver`; not with arrows).
- **Styles** (CAD Annotate › Dimension Style and Text Style; `strix_cad::StyleKind`, `crates/cad/src/styles.rs`):
  every drawing has the **Standard** dimension style (`dimStyle`) and as many named ones as it
  needs (`dimStyles: [{"name", "style": {…as dimStyle}}]`, at most 64), and named **text
  styles** (`textStyles: [{"name", "font"?, "height", "bold"?, "italic"?}]`; Standard is the
  document's font at the dimension text height). A text, dimension, angle or level mark names its
  style (`"style": "Arch"`; none, or a name the drawing doesn't have: Standard). New objects take
  the current style (`currentDimStyle`, `currentTextStyle`; a new text also the style's height).
  A dimension style has a **start mark** (`mark`) and an **end mark** (`markEnd`, absent: as the
  start), a **mark width** (`markWidth` mm, picked from the lineweights' menu like every line width in the style window; 0 or absent: Automatic — a tick about 2.8× the line,
  an arrowhead as thin), a **line width** and a **linetype** for the dimension, extension and
  leader lines, an angle's arc and square and a level mark's two lines (`lineWidth` mm, 0:
  ByLayer; `dash`: `solid` — the default, not written — `dashed`, `dotted`, `dashDotted`,
  `dashDoubleDotted` or `"byLayer"`; both from the lineweights' and linetypes' menus). An
  annotation's lines take its own width and linetype (Properties › General), else its style's,
  else (ByLayer) its layer's; the marks, a right angle's dot, a level mark's triangle and the
  texts are always solid. The Standard style is thin and continuous whatever the layer, so
  dimensions read as annotations; ByLayer makes them follow a dimensions layer. The style's
  "Scaled distances" moves dimension lines only: widths and dashes are paper mm at any scale.
  A style may also name the **text style** of its texts (`textStyle`: their font,
  bold and italic; the height stays the style's `text`). A dimension's own `mark` (Properties ›
  Start mark) puts that mark at both ends, unless its own `markEnd` (Properties › End mark; "As
  the start" clears it) gives the end another. Renaming or deleting a style carries along the objects,
  current styles and dimension styles that name it (deleted: they take Standard). The ribbon:
  the style list (choosing one with objects selected gives it to them, as a CAD's list does),
  its name to rename it, New (a copy of it, made current), Delete; then the current style's
  fields. Commands: `ui.cadStyles {"kind": "dim"|"text", "new"|"rename"+"to"|"delete"|"current"}`,
  `ui.cadDimStyle {"style"?, …, "markEnd"?, "markWidth"?, "lineWidth"? (or "byLayer"), "dash"?, "textStyle"?}` and
  `ui.cadTextStyle {"style"?, "font"?, "height"?, "bold"?, "italic"?}`. On screen a text style's
  bold is the interface's semibold and its font family is shown on the page and in print.
- **Drawing unit** (CAD Annotate › Units; `ui.cadUnit {"unit": "mm"|"cm"|"m", "convert"?}`):
  what one coordinate measures. Changed, the drawing's lengths are converted (1000 mm becomes
  1 m: the drawing keeps its size, on paper too), or with **Keep the numbers** they stay and mean
  the new unit. Expressions are left as written and worked out in the new unit. The input unit
  is beside it.
- **Drawn in millimetres**: the editor works on a drawing in centimetres or metres converted to
  millimetres (`Drawing::to_mm`: lengths and the underlay's offset converted, dimension styles
  that showed the drawing's unit show the old one, expressions keep meaning the old unit through
  `exprUnit`). Opening and closing such a drawing changes nothing: the document takes the
  converted drawing with the first edit, and Undo brings the old one back. The page, the PDF,
  `cad.get` and scripts see the drawing in the unit it is saved in. **Compatibility:** a
  converted drawing with expressions needs a Strix that knows `exprUnit` (2026-11-11 or later);
  an older one would read its expressions in millimetres (1000 times too small for metres).
- **Dimension units** (`dimStyle.units`, CAD Annotate › Dimension Style › Dimension units): how
  linear dimensions show their size (`<>`) — in the input unit (`drawing`, the default; the drawing's own unit when it sets none), all
  in metres, centimetres or millimetres (`m`, `cm`, `mm`), or as SIA 400 (`sia`): metres with
  two decimals from 1 m up (`2.45`, `3.00`), centimetres below (`30`, `30.5`), rounded to the
  centimetre before choosing (99.996 cm reads `1.00`). Numbers follow the document's number
  style (decimal comma). Angles and level marks keep their own units. A word the program does not
  know in a drawing's style or end mark reads as the default instead of failing the drawing.
- **Two-part distances**: a linear dimension's line is `offset` paper mm (annotative: the same
  in print at any scale) plus `offsetUnits` drawing units (scaled: it follows Scale and the
  drawing's scale) from its points; an angle's arc is `r` drawing units (scaled) plus `rPaper`
  paper mm (annotative) from its vertex. Either part may be zero (the JSON leaves a zero
  `offsetUnits` / `rPaper` out). Scale multiplies the scaled parts only. The style's **Scaled
  distances** (`dimStyle.scaled`, off by default) says which part a click or a grip places: on
  paper, or in the drawing; the other part is kept. Properties shows both, as **Scaled
  distance** (input unit) and **Annotative distance** (paper mm) — an angle's **Scaled
  radius** and **Annotative radius** — each marked with its overlay colour and explained on
  hover.
- **The parts on screen** (editor only: never printed, exported or in the SVG picture): for the
  selected dimensions (up to 50), the one being placed and the one a grip is dragging, the editor
  draws a **blue reference** at the scaled distance, in dash and two dots (ISO 128's phantom
  line, the CAD linetype Dash-dot-dot: the boundary between the two parts) — a line parallel to
  the dimension line between its extension lines, or an arc (a square for a right angle) at the
  scaled radius
  — and two stretches along the normal (an angle's bisector) in the dimension's middle: **blue**
  from the farther measured point's level (the vertex) to the reference, the scaled part, and
  **magenta** from the reference on to the dimension line or arc, the annotative part, each
  labelled with its size (`scaled 300 mm`, `annotative 6 mm`). A zero part is a dot: all
  annotative, the reference passes through the farther measured point (a ring on the vertex);
  all scaled, it lies on the dimension line. The geometry is `Drawing::dim_parts`.
- **JSON** is canonical (fixed key order, numbers rounded to 0.001), so the same drawing always
  gives the same bytes. Reading is defensive: limits enforced, ids made unique, non-finite
  numbers dropped, sizes clamped.

## Parametric drawings: bound to the calculations

Every coordinate, radius and angle is a number **or an expression of calculation parameters**:
`{"type": "line", "a": [0, 0], "b": ["L", 0]}`. `Drawing::resolve` evaluates them with the
worksheet as it stands where the drawing sits in the document (the parameters defined before
it): a length converts to the drawing's unit (`L = 4.5 m` is 4500 in a mm drawing), a plain
number is drawing units, an angle is degrees (`30°`). A failing expression keeps its last value
and is reported.

Annotations recall parameters (as the prototype's dimension texts did): in a dimension's text
and in a free text, `{{L}}` or `{{L:value}}` is the value of parameter `L` as calculations show
it (`4.5 m`), `{{L:symbol}}` its symbol (`L`), `{{L:both}}` both (`L = 4.5 m`); `<>` is a
dimension's measured size, and a dimension without text shows it. A parameter not defined where
the drawing sits shows `[L?]` in red. In a **dimension**, a length parameter (`{{L}}`,
`{{L:both}}`) is written as the dimension style writes sizes, like the measured `<>`: its units
(SIA: `4.50 m`, `45 cm`), the number format, the unit shown or not; other parameters (a count, an
angle) as everywhere else. A dimension's text may be a symbol or a short formula alone
(`{{L:symbol}}`, `{{L:symbol}}/2`). Beside every annotation text in the Properties pane a
**`{x}`** button writes in what it can show: the measured size (`<>`, dimensions) and each
parameter defined before the drawing as Value, Symbol or Symbol = value. A parameter is **set as the equations set it** (in
dimensions, angles, level marks and texts; on the page, in the PDF, the SVG picture and the
editor): its symbol in italics with its subscript smaller and lowered (`F_k` as 𝐹ₖ), the value
upright with its unit in the Unit style, in the equations' font; the text around it keeps the
drawing's font. `strix_cad::spans` splits a text into these pieces (markers `MATH_START/END`,
`SYM_START/END`), and the page measures each piece in its font, so they sit side by side as
in an equation.

This gives "drawings driven by results" without a constraint solver. On top of it, a drawing
may carry **geometric constraints and driving dimensions** (below), met when it is resolved.

## Constraints and driving dimensions (`crates/cad/src/constraints.rs`)

The contract the constraint commands (`cad-vincoli-comandi`) and the editor's tools
(`cad-vincoli-editor`) build on. Constraints are never drawn on the page or in the PDF.

**Model.** `Drawing::constraints: Vec<Constraint>`; `Constraint { id, kind, on }` with a stable
id (`c1`, `c2`…) and `kind: ConstraintKind`:

| `type` | `on` | Holds |
|---|---|---|
| `horizontal`, `vertical` | a line, or two points | the line (the segment between the points) level / plumb; never met by a segment of no length |
| `parallel`, `perpendicular` | two lines | |
| `coincident` | two points; a point and a line; a point and a circle | the points together; the point on the (infinite) line; the point on the circle |
| `tangent` | a line and a circle; two circles | touching (two circles: outside or inside, whichever they are nearer now; centres within the tolerance of each other only outside; two circles on each other, or a radius at or below the tolerance, never count as touching) |
| `equal` | two lines; two circles | same length; same radius |
| `fixed` | any geometry (up to 64 references) | it never moves: an entity named whole keeps every number (an arc its angles too) |
| `distance` + `value` | two points; a point and a line; a line | the distance; the point's distance from the line (on the side it is now); the line's length |
| `radius` + `value` | a circle or arc | the radius |
| `angle` + `value` | a line; two lines | the angle from the x axis; from the first line to the second (degrees, counter-clockwise, lines undirected: `30` ≡ `210`) |

`value` is a `Num`, the number-or-expression coordinates use (`12.5`, `"L"`, `"b/2"`):
`Drawing::resolve` evaluates it with the coordinates' rules (a length parameter in the drawing's
unit, `L = 4.5 m` is 4500 in a mm drawing; an angle in degrees). Distances and radii are taken as
positive. A radius counts as the circle the drawing draws, `|r|` (a negative radius, literal or
from an expression, is the same circle) in every constraint. Changing the drawing's unit with conversion (`set_unit`, `to_mm`) converts literal
distances and radii with the geometry.

**References** are an entity id and a part: `"e1"` a whole entity — a line is a line, a circle or
arc a circle, a point entity a point, anything else only for `fixed`; `"e1.a"`/`"e1.b"` a line's
or dimension's ends, or an arc's start and end points; `"e2.c"` the centre of a circle, arc or
angle; `"e3.p"` a point's, text's or level mark's point; `"e4.0"` a polyline's vertex 0 and
`"e4.s0"` its segment from vertex 0 to vertex 1 (the last segment of a closed polyline goes back
to vertex 0; a bulged segment counts as its chord); an angle dimension's `.a`/`.b`. A reference has
two forms:

- **Short** (as above; what commands and people write): an entity's id names that entity whole
  (dot or not), else `id.part` (split at the last dot).
- **Explicit**, starting with `=`: the id with `\` and `.` escaped by a backslash, then `.part`
  for a part — `=e1.a` line e1's start, `=e1\.a` the entity `e1.a` whole, `==l.a` the start of a
  line whose id is `=l`. It names one entity and part whatever other entities exist. A reference
  starting with `=` is always read this way (the end of `=l` is `==l.a`, not `=l.a`).

Made safe, every reference to a **part**, and to a whole entity the short form could read
otherwise (an id with a dot, a backslash or a leading `=`), is **written in the explicit form**
(`"on": ["=e1.a", "=e1.b"]`); a whole entity with a plain id stays as it is (`"e1"`). So what a
reference names never changes once read: removing its entity drops the constraint, never turning
it into another entity's part, and an entity added later whose id looks like the short form
(`e1.a`) takes nothing over.

**JSON.** `"constraints": [{"id": "c1", "type": "horizontal", "on": ["e1"]}, {"id": "c2",
"type": "distance", "on": ["e1.a", "e1.b"], "value": "L"}]` (saved as `"on": ["=e1.a", "=e1.b"]`), keys in that order, `value` only on
driving dimensions, left out when there are none (a drawing without constraints saves the same
bytes as before). Read leniently: what isn't a list is none; an item that isn't a constraint (an
unknown `type`, a driving dimension without `value`, a non-string id) is left out; at most
`MAX_CONSTRAINTS` (2000) kept. **Saving** goes through `Drawing::save_json(&self) ->
Result<String, String>`: the canonical JSON when it is within the size limit (`MAX_JSON_BYTES`,
8 MB) and so reads back, else why not and nothing to write — a drawing that grew in memory past
the limit is refused before it replaces the one saved (`to_json` gives the bytes whatever their
size). The saved form of constraints can be larger than what was read (references written
explicitly), so `from_json` refuses, with why, a drawing **with constraints** that would save past
the limit: what is read with constraints always saves and reads back. A drawing **without
constraints** reads as it always did, even when its canonical form is larger than what was read
(coordinates in exponent notation written in full); its `save_json` says if it is past the limit.
Made safe on every read, save and solve
(`sanitize_constraints`): a constraint whose references name geometry the drawing doesn't have,
or that its kind doesn't take, is dropped — so **removing an entity drops the constraints that
name it**, at the latest before its id can be given to a new entity by `add` or the drawing is
resolved; values finite; ids unique and non-empty (good ones kept, the others given fresh `cN`).
(`Drawing::remove` itself, in `edit.rs`, doesn't drop them yet: an id given again by another
edit's `fresh_id` before then, Explode for one, would carry them. The fix is one line outside this
crate's model files, `self.sanitize_constraints();` at the end of `remove`.)

**Solving.** `Drawing::solve_constraints(&mut self) -> SolveReport` moves the coordinates the
constraints reach, with the driving values as they are; `Drawing::resolve` evaluates the
expressions, then solves, and returns each constraint not met as an error `(id, message)` with
the expressions' errors. In `resolve` a drawing with constraints is all or nothing too: constraints naming
geometry the drawing doesn't have are dropped first; if a driving value doesn't evaluate (it is
never applied, nothing is solved) or the constraints can't be met with the new values, the drawing
keeps the geometry it had before resolving — the coordinates the parameters drive included. The
errors then say, apart, which constraints can't be met with the new values (message «… can't be
met with the new values …», or «… value didn't evaluate …») and which aren't met in the geometry
kept («… not met in the geometry kept»). `Drawing::check_constraints(&self) -> SolveReport` checks
the geometry as it is, moving and dropping nothing; a constraint it can't check (naming geometry
the drawing doesn't have, in a combination its kind doesn't take, or past `MAX_CONSTRAINTS` or 64
references) is listed in `unchecked`, never taken as met.
`SolveReport { converged, unsatisfied, redundant, dependent, iterations, unchecked }`
(`unchecked` only from `check_constraints`: solving drops such constraints first):

- Unknowns: every literal coordinate, radius or arc angle a constraint reaches. A coordinate
  that is an **expression** is driven by the calculations and never moves; neither does what a
  `fixed` holds (a fixed arc end point is pinned where it is).
- Residuals in drawing units (an angle's error times the lines' length as they were, so it reads
  as the distance the ends move); met when each is at most `TOLERANCE` (10⁻⁶ units; drawings
  larger than 10⁶ units allow proportionally more). A direction (level, plumb, parallel,
  perpendicular, angle) is the angle folded into (−90°, 90°], whose slope is the same everywhere
  (a plumb line made level still turns); whether it is met is measured on the final coordinates
  (the angle at the lines' lengths then: a line a dimension stretched is still level within the
  tolerance). A direction of a segment no longer than the tolerance, a point on (or at a
  distance from, or a circle tangent to) such a line, an inner tangency of two circles on each
  other, or a tangency whose radius is at or below the tolerance, is never met.
- Levenberg-Marquardt whose steps are the **least-norm** ones (`Jᵀ(JJᵀ + λI)⁻¹r`, always in the
  Jacobian's row space): an under-constrained drawing moves as little as it can — a nearly level
  line made level turns about its middle and keeps its length. A step turns no direction more
  than 10° (a straight step lengthens what it turns), so a large turn takes several. When the
  least movement meets the equations only degenerately (a free circle on a fixed one made tangent
  by shrinking its radius to nothing), the solver tries again from the start with radii a hundred
  times dearer than positions in the step's norm, so the centre moves instead; both tries share the
  limits. Exact derivatives (forward-mode
  dual numbers). The linear step is a sparse Cholesky factorization of `JJᵀ + λI` in reverse
  Cuthill-McKee order within its envelope (a chain of constraints factors in linear time), or
  conjugate gradients (CGLS) when that would cost too much.
- Limits: `MAX_ITERATIONS` (100) trial steps, a work budget for the linear algebra, so a hostile
  drawing ends in time; deterministic, and idempotent (a solved drawing takes 0 iterations and
  saves the same bytes).
- **All or nothing**: if any constraint can't be met, `converged` is false and nothing moves.
  The report describes the geometry the drawing keeps (the solution, else the drawing as it
  was). `unsatisfied` lists, in order, the constraints not met there and, when the solve failed,
  those not met where the solver stopped (its least-squares compromise): the constraints in
  conflict, both of them even when the geometry kept meets one (level and plumb on a level line).
- `redundant` lists only constraints **shown to be implied** by the ones before them, wherever
  the geometry goes (removing one changes no solution): one that reads no unknown (a level line
  between two expressions, or held by `fixed`), and relations that follow from earlier ones by
  sums — coordinates and radii equal or at fixed differences (the same coincidence again, a = b
  and b = c give a = c), segment lengths (`distance`, `equal`), segment directions up to a half
  turn (two level lines are parallel; a level and a plumb line are perpendicular). `dependent`
  lists apart the constraints whose gradients are only in the span of the earlier ones' in the
  geometry reported (among the constraints sharing unknowns), a first-order hint of local
  over-constraint: two distances 1 from (0,0) and (2,0) meet at (1,0), but removing one lets the
  point reach (0,1) too. Neither list ever holds a constraint not met, nor one the other holds.
- Setting up is bounded too: an entity a `fixed` names whole is held by its id, once, however
  many times it is named.

### Constraint commands

Select a CAD drawing before running these commands from a script, the CLI or MCP. They use the
constraint types and references above. Lengths use the drawing's units and angles use degrees.
An expression reads calculations defined before the drawing, in the worksheet the drawing sees.

| Command | Parameters | Result |
|---|---|---|
| `cad.constrain` | `{"type":"horizontal","on":["e1"]}` | `{"id","report"}`. Adds the constraint and solves. Give `value` for `distance`, `radius` or `angle`. |
| `cad.constraints` | `{}` | `{"constraints":[…],"report"}`. Lists the saved constraints and checks the resolved drawing without editing it. |
| `cad.setConstraint` | `{"id":"c1","value":"L/2"}` | `{"id","report"}`. Changes a driving dimension and solves. Omit `value` to read the report for the drawing as it stands. |
| `cad.unconstrain` | `{"id":"c1"}` or `{"on":"e1"}` | `{"removed":[…]}`. Removes the named constraint, or every constraint that refers to the whole entity or any of its parts. |

For example, if `L = 3 m` precedes a drawing, `cad.constrain {"type":"distance","on":["e1"],"value":"L"}`
sets the line's length to 3 m and saves the expression. Use its returned id with
`cad.setConstraint {"id":"c1","value":"L/2"}` to set the length to 1.5 m.

Each saved edit takes one Undo step. A conflict returns `report.converged: false` with the
constraint ids in `report.unsatisfied` and leaves the drawing and undo history intact. An id
returned for a rejected addition names only the attempted constraint. Invalid parameters give
a parameter error, including a new driving expression that cannot be evaluated. The command
reports check the resolved geometry and include conflicts reported during resolution.
`iterations` is zero for these checks.

### Constraints in the editor (`crates/ui-egui/src/cad_editor/constraints.rs`)

The teacher constrains a drawing with the mouse in **CAD Annotate › Constraints**: Horizontal,
Vertical, Coincident, Parallel, Perpendicular, Tangent, Equal, Fix, the driving dimensions
Distance, Radius and Angle, and **Show Constraints** (the symbols on or off). The tools are also
`ui.cadTool` names and commands typed at the command line, the constraint types themselves
(`horizontal`, `vertical`, `parallel`, `perpendicular`, `coincident`, `tangent`, `equal`,
`fixed` or `fix`, `distance`, `radius`, `angle`).

- **Picking.** Each click picks the geometry the constraint takes next (the contract's table
  above): a point (a line's or arc's end, a centre, a polyline vertex, a point) when one is
  within the pick box, else the nearest line (a polyline's segment) or circle/arc; Fix also takes
  any other object whole. Already picked references are skipped, so two clicks at a joint can
  pick the overlapping ends of two lines for Coincident. The preview highlights the next pick,
  and the prompt says what is wanted. The constraint is added when the picks are complete
  (a line alone for Horizontal or two points for Horizontal by points). Distance and Angle
  take a line alone with Enter (its length or its angle from the x axis), or a second pick. The tool stays on for the
  next constraint; Esc drops the picks, then ends it.
- **Driving values.** Once a driving dimension's geometry is picked, the command line asks for
  its value: a number (a length in the input unit, or with its own unit such as `2.5m`; an angle
  in degrees) or a parameter of the calculations defined before the drawing (`L`, `b/2`; `{L}`
  is read as `L`). Enter alone keeps the value measured now, which the prompt shows. Constraint
  edits preserve the drawing's saved unit, including centimetres and metres.
- **Symbols.** Every constraint shows a symbol beside its geometry (a driving dimension with its
  value, `L = 100`; a distance between two points with a dashed line between them): blue when
  met, red when not, in the accent colour when selected, stacked side by side when several
  hold the same thing. They are the editor's own: the page, the PDF and the picture's SVG draw
  only the drawing's primitives.
- **Selecting.** A click on a symbol (at the idle prompt) selects the constraint and lights its
  geometry; Delete (or `ui.cadDelete`) removes it, one Undo step that Undo brings back. The
  Properties pane shows its type, the geometry it holds, whether it is met and, for a driving
  dimension, its value: typed (a number or a parameter) or picked from the `{x}` menu of the
  calculations' parameters, the geometry follows. Clicking the sheet or a symbol also applies
  the value being edited. **Delete constraint** removes it there too.
- **Status line.** With constraints, the status line says *Constraints: solved (n)*, or names
  those not met (*Constraints not met: c2 Vertical*). A constraint the drawing can't take
  (in conflict with others) is not added and nothing moves; the status line and the prompt
  name the constraints in conflict, the refused one included. An edit or Undo that changes the
  drawing clears a refusal for the previous version.
- **Commands.** The editor never solves: each change runs `cad.constrain`, `cad.setConstraint`
  or `cad.unconstrain` (one Undo step each), and the state comes from `cad.constraints`.
  `ui.cadConstraint` drives the rest for scripts: `{"select": id | null}` (as a click on the
  symbol), `{"show": bool}`, `{"delete": true}` (the selected one); it returns
  `{"selected", "show", "status"}` (the status line's words).

The editor screenshot shows the Constraints group, a selected driving Distance and its
Properties pane, and nine solved constraints. [Screenshot from `ui_shot`](https://github.com/user-attachments/assets/c0c97718-dabc-4746-90cc-09044b1d4ec1)

## Precision: the geometry kernel (`crates/cad/src/kernel.rs`)

Snaps, grips and measures work on the exact curves (segments, circles, arcs, polyline bulges),
never on the drawn outlines:

- **Intersections** in closed form: line–line by cross products; line–circle from the foot of
  the perpendicular from the centre and the half chord `√((r − h)(r + h))`; circle–circle along
  the centre line `a = (d² + r₁² − r₂²)/2d`, across it `√((r₁ − a)(r₁ + a))`. These forms keep
  every digit where the textbook ones lose half of them (near tangency, near-equal radii).
- **Perpendiculars**: the foot on a line is the projection; on a circle, the radius through the
  point. **Tangents** from a point: the tangent points at `±atan2(√((d − r)(d + r)), r)` off the
  direction to the point, so a tangent is square to its radius to 1e-9°.
- **Angles** with `atan2(|u × v|, u · v)`, exact to rounding at every angle (`acos` of the dot
  product loses half the digits near 0° and 180°).
- **Tolerance** for "same point", "tangent" and "parallel": 1e-9 of the size of the *feature*
  (a segment's length, a radius), at least 1e-9 units, never below the rounding noise of the
  coordinates (64 ulps of the largest). It does not grow with the distance from the origin: a
  2 mm circle 5 km away is as exact as one at it. Within it a line touching a circle meets it
  once; parallel lines are those within a sine of 1e-12.
- **Constructions**: Tan Tan Tan in closed form (the problem of Apollonius: for each choice of
  side the conditions are two linear equations and one quadratic; every real circle is found,
  including those around the given circles, and the one touching nearest the picks wins). Tan
  Tan Radius and Extend meet with the curves' own tolerance (offsets are true lines, not long
  segments). Tangent lines must touch the arcs, not only their circles. A circle through
  nearly aligned points that would lie beyond the drawing's limits is refused.
- **Near-straight bulges**: a polyline arc whose sagitta is within its chord's tolerance is the
  chord (its centre would be far off, and its tolerance with it); a tessellated arc ends exactly
  on its vertex. A closed polyline of two vertices (DXF's circle) has both its segments.
- **Selection** works on the exact curves: a click's distance, and windows and lassos (a
  crossing takes what passes through it with no vertex inside; a window holds a circle only if
  no edge cuts it). Orientation signs use Shewchuk's adaptive predicates (`robust`), and a point
  on a window's or lasso's border is inside for both.
- **Drawing**: curves are tessellated to a chord tolerance of 0.01 mm on paper
  (`φ = 4·asin(√(tol/2r))` per segment, at most 4096), not a fixed count.
- **Limit of approximation**: coordinates are saved to **1e-9 drawing units** (nine decimals: a
  nanometre in a millimetre drawing; above 10⁶ units `f64` keeps 15–16 significant digits). An
  angle measured from saved points of a side `L` long is right to about `2·10⁻⁹/L` rad (1.2e-9°
  for a 100-unit side); between exact directions to 1e-15 rad, and near 180° to π's own spacing
  in `f64` (4.4e-16 rad). Tests pin each bound (`crates/cad/src/tests.rs`).

## Rendering

`Drawing::render` gives primitives in paper mm (y down) and the paper size: polylines with
colour, width and dash; dots; texts with height, angle and anchor (the anchor is in the text's
own frame: a turned text turns about it). Circles and arcs are tessellated; dimensions draw
extension lines, the dimension line, 45° ticks and the label above the line, kept readable. The
page, the PDF and the editor all draw these primitives.

- **Texts at their angle**: a text entity's `angle` and a dimension's slope reach the primitive;
  the SVG writes `rotate(−angle)` (y down), the page turns each text item about its rectangle's
  centre (`GraphicItem::Text::angle`, drawn as a `Draw::Rotated`), so the PDF and the raster
  agree. `render::readable` turns a direction to read as drafting reads it: within (−90°, 90°],
  half a turn round when it pointed left or down, so a vertical text reads bottom to top.
- **Dashes on every output**: the SVG writes the pattern as `stroke-dasharray`; the page, which
  strokes solid paths, gets each dashed line, arc, circle and polyline cut into its dashes
  (`Prim::pieces`, `render::dash_runs`: from the first point, carried round corners and a closed
  shape's closing side; at most 20 000 dashes a path, the rest solid; a degenerate pattern draws
  solid). Hatches and dimensions stay solid.
- **One budget a drawing** (`render::MAX_POINTS`, 2 000 000 points; `MAX_HATCH_TOTAL`, 200 000
  hatch and strip segments): every entity's own limits hold (4096 chords an arc, 40 000 segments
  a hatch), and the drawing as a whole stays within these too, so a file of thousands of huge
  arcs or fine hatches draws quickly in bounded memory. Past the budget a curve keeps a few
  chords (at least 16 points), a polyline's remaining arcs are drawn as their chords (its own
  vertices are always kept), and hatches are left out; every entity is still drawn.
- **Light saved outputs** (`render::MAX_OUTPUT_POINTS`, 500 000 points): the SVG picture and the
  page items saved with the drawing are made from `Rendered::lightened`, which past that thins
  every path of more than a few points by the same share; texts, dots and single strokes stay.
  A drawing near the render budget saves a few megabytes, not tens (the editor still draws it
  whole).
- **Compact outputs**: in the SVG picture a run of single strokes in one style (a hatch's
  lines) is one `<path>` of as many pieces; on the page it is one item, so fine hatches, which
  are drawn first, never use up the page's 20 000 items before the dimensions over them.
- **Saved drawings reopen**: `to_json` writes the drawing made safe (`sanitize`), so a number an
  edit left non-finite is never written as `null`; coordinates an edit pushes past ±`MAX_COORD`
  are clamped as reading them back would. A value too small to write (a datum of 1e-12, written
  `0`) is left out as a zero is, so a drawing read back saves to the same bytes.
- **Copies at once**: Copy and the rectangular and polar arrays add all their copies in one
  go (`Drawing::copies`: fresh ids from one set, the drawing made safe once), so an array filling
  the drawing's 5000 entities takes milliseconds, not seconds; a hatch or strip copied with its
  boundary follows the copy.
- **The editor's drawing is kept**: the ribbon asks for the selected drawing resolved where it
  sits every frame; `calc::resolved_cad` evaluates the document only up to the drawing and keeps
  the answer until what it reads changes (the calculations before it, the exercises, the number
  format).
- **Transforms keep what was drawn**: Scale by a negative factor is a half turn (arcs keep
  their sweep), not a mirror; a mirrored linear dimension stays on its side of what it measures
  and a strip along a mirrored path changes side with it; a horizontal or vertical dimension
  turned by a quarter turn becomes the other, by any other angle aligned.
- **Picked where drawn**: a dimension's text is picked on the side it is drawn (above the line as
  read, whichever way it runs); dragging a dimension line between its two points leaves it at the
  farther one. An entity on an unknown layer is drawn and picked as layer `0`'s. A **text** is
  picked anywhere in its box (`Drawing::text_box`, turned with the text; a window takes it only
  whole): its width as the editor measured it in the font it draws it in, its placeholders
  filled (`Rendered::texts` gives each text as shown, `Drawing::text_widths` keeps the measures,
  never saved), else (headless: CLI, MCP) estimated from the characters, a placeholder counted as
  what it shows; a
  line's, arc's or polyline's **arrowheads** anywhere inside them, a hatch anywhere inside its
  outer boundary.
- **One set of limits**: text heights 0.5–50 mm on reading, in Properties and in the style; ids
  and the references to them (`along`, `boundary`) are cut at 64 characters alike. A steep
  dimension with its style's aligned texts off keeps its second text under the first. A level
  mark's line runs the length of its text.
- **Random edits** (`tests_fuzz.rs`, `CAD_FUZZ=n` for more): every edit on random drawings with
  huge, tiny and degenerate numbers; none panics, and each result saves, reopens and saves to the
  same bytes.

## Point entry (`parse_point`)

AutoCAD-style: `x,y`; `@dx,dy` relative; `@d<a` polar from the last point; `d<a` polar from the
origin; a lone number is a **direct distance** towards the pointer. `10<30<5` and other junk are
errors.

## In the document

Insert › Illustrations › **CAD Drawing** and Math › Drawing › CAD Drawing (`insert.cad`) insert a
drawing in line at the caret (a starter rectangle with its two sizes, or the `drawing` given).
It is a graphic (`GraphicKind::Cad`) holding the drawing's source; its items (paths and texts in
points) are drawn from it, so the page, PDF and image exports show it like a chart.

- **Reading order**: a drawing is evaluated with the calculations, in the worksheet as it stands
  where the drawing sits (inside an exercise, that exercise's sandbox). Changing `L` above it
  redraws it with the automatic recalculation; so does opening the file.
- **Coordinates in the drawing unit**: length parameters count in the drawing's unit, so
  expressions read like a CAD's (`L - 0.15`, `L/2 + 0.3` in a metre drawing); a value written with
  a length unit converts (`300 mm`); a force or a vector is an error, reported by
  `calc.recalculate` and `cad.get`.
- **Units in the Unit style**: a parameter shown in a dimension (`L = {{L}}`) has its unit in the
  Unit character style's colour, like the calculations' units.
- **Dimension texts**: aligned with the dimension line at any slope (ISO 129), turned to read
  from the bottom or the right, never upside down; an angle's runs along its arc. This is the
  style's **aligned texts** (`dimStyle.aligned`, on by default, written only when off); off, a
  dimension's text runs along its line up to 45° and a steeper one's is set level beside the
  line, on the outer side, and an angle's reads level outside its arc.
- **JSON and SVG**: the drawing is managed by its JSON; its SVG picture is made automatically
  from it, only when what it shows changes (or when a file brings none). Saving writes a picture
  (`pic:pic`) of the SVG (`word/media/cadN.svg`, with Office's SVG picture extension, so other
  programs show the drawing) whose properties carry the source part (`word/strix/cadN.json`,
  extension `urn:io.github.nabre.strix:cad`): Strix reads and edits the JSON, others show the
  picture. Files from the first version (the JSON inline in `a:graphicData`) still open.
- **Padding**: the picture's space around the drawing, paper mm (`"padding": 2` or
  `[top, right, bottom, left]`, 0–100), set in the editor (Picture › Padding, `ui.cadPadding`).
- **CAD Picture Format** (the contextual tab of a selected drawing): Edit Drawing; **Scale**, a
  fixed standard one (`1:50`, `2:1`…) or **Fit to Page** — the largest standard scale (1, 2,
  2.5, 5 × 10ⁿ) at which the drawing, its dimensions and padding included, fits a space (by
  default the page's text width and two thirds of its height; width and height can be set, 0
  leaves a side free). The fit is kept in the drawing (`fit`) and worked out at every
  recalculation, so a drawing that grows with `L` takes the next scale; the scale it is drawn at
  is written back to its source. Padding (`cad.padding`), alt text and Arrange (position, wrap,
  rotate, align — written back with its frame on save); its size is its scale's.
- **Maximum size and the scales that fit** (Picture Format › Scale and CAD Output › Scale, the
  same fields; `cad.scale` / `ui.cadScale` `{"max": true | false | {"width", "height"}, "auto":
  true, "scale": n}`): a maximum size on paper (from the page's text area, or typed; 0 leaves a
  side free) limits the drawing. The Scale list then offers **Fitted to Frame** (the largest
  standard scale that fits, following the calculations) and only the standard scales at which
  the drawing fits; a scale picked among them is kept (`fit.fixed`) while it still fits, one that
  does not is refused. A smaller maximum size the picked scale no longer meets goes back to the
  fitted one. Without a maximum size every standard scale is offered. Old drawings with a `fit`
  read as fitted.
- **Completion drawings (`answer` on layers and entities, `F6`)**: any layer (`layer.answer: true`,
  the **Answer** column in the Layer Manager) or individual entity (`entity.answer: true`,
  **Solution only** in Properties) can be marked as belonging to the solution. Bounds and `Fit`
  scales are always computed over the **entire** drawing (`Drawing::render_for(ws, screen,
  show_answers)`), while hiding an exercise's solution (`exercise.show {"solution": false}`) omits
  `answer` primitives and keeps the exact same frame `(width, height)`, origin and scale — leaving
  students the calibrated base geometry to complete by hand without shifting pagination. In the CAD
  editor, **Student Preview** (`Layers › Student Preview`, `ui.cadToggle {"what": "student"}`)
  previews the student sheet live.
- **Commands**: `cad.scale` (`{"scale": n}` or `{"fit": true | false | {"width", "height"}}`),
  `cad.padding`, `insert.cad`, `cad.get` (source and failing expressions of the selected
  drawing), `cad.set` (replace its source), `cad.add` (add an entity; returns its id).

## Stages

1. **Model, parametric coordinates, labels from parameters, rendering, point entry.** *Done
   (crate).*
2. **Document integration**: `insert.cad`, `cad.get/set/add`, regeneration in reading order with
   the calculations, `.xmath` round trip, units in the Unit style. *Done.* Rotated texts and dashed
   lines in the drawn items done (2026-10-28); the SVG picture other programs show and the drawing
   kept live through Word ([word-round-trip.md](word-round-trip.md)) done.
3. **Editor** (`crates/ui-egui/src/cad_editor.rs`). *Done*: double-click a drawing, or
   Math › Drawing › Edit Drawing (`ui.cadEdit`): the page gives way to the drawing's sheet and the
   editor's tabs come up (CAD Drawing, CAD Annotate, CAD Output; see **Tabs** below). Wheel zooms about the pointer, the
   middle button or Alt+drag pans; a grid; a crosshair with snap markers (ends, midpoints,
   centres, grid). The command line takes `x,y`, `@dx,dy`, `@d<a`, `d<a`, a distance towards the
   pointer, a tool alias (`l pl rec c a t m co`), `c` to close a polyline, a radius; Enter ends,
   Esc cancels the step then the command, F8 toggles Ortho, Del deletes; Enter or Space at the
   idle prompt repeats the last command. Every finished operation
   is one `cad.set` (an undo step); the editor reads the drawing back after Undo or a
   recalculation. Moving keeps a coordinate's expression (`L` → `L + 0.5`).
   **Object snaps** (exact, from the kernel; AutoCAD's markers and names): Endpoint, Midpoint,
   Centre, Node, Quadrant, Intersection, Perpendicular and Tangent from the last point,
   **Dimension line** (`dimLine`: another dimension's line where it is drawn now, its paper
   offset included, carried on past its ends, and its ends — a new dimension's line, placed with a
   click or its grip, lines up with it), Nearest (only when nothing else); the nearest wins, ties to that order; each toggles with its icon in
   the status line (`ui.cadToggle {"what": "snap.<kind>"}`); Ortho holds a point only when no object snap does.
   The status line shows distance, angle, Δx and Δy from the last point.
   **Grips** (AutoCAD and Allplan): the selected objects (up to 50) show square grips; a click
   takes one (hot, red), the next point places it (a click with snaps and Ortho, or a typed point:
   `@dx,dy` is from where it was), Esc puts it back; dragging a grip places it where released.
   Line ends and middle (moves the line), circle centre and quadrants (radius), arc centre, ends
   (angles) and middle (radius), polyline vertices and segment middles (a straight segment moves,
   an arc bends through the point), point and text position (and a text's four box corners, which
   move it), dimension ends and line (distance), and the blue reference between a dimension's
   (or angle's) scaled and annotative parts, in the middle of the stretches (`Grip::Reference`):
   dragging it changes the scaled part, the annotative part keeping its value and the dimension
   line or arc following (an angle's scaled radius never negative). A selected hatch (a solid fill too) or strip
   shows its boundaries' or path's grips with its own (`Drawing::grip_targets`): dragging them
   reshapes what follows them. A hatch moved, turned, scaled, mirrored or copied on its own takes
   its boundaries along.
   A dragged coordinate keeps its expression; a degenerate result is refused.
   **Frame** (Picture › Frame, on by default; turned off it stays off for the next drawing
   while the program runs): the picture's edge with the area outside it shaded light grey.
   **Selection** (AutoCAD's defaults, from the owner's prototype): a click **adds** the object
   under the pointer, Shift+click removes it (the halo under the pointer turns red); a click on
   empty space starts a **two-click window** (to the right: whole objects, blue; to the left:
   touched too, green dashed); a **drag** from empty space is a **lasso**, its first move decides
   window or crossing; Esc clears the selection last (after a polygon, a window, Remove mode, a
   grip, the points and the command). Typed options (English and Italian): `all`/`t`, `f`/`i`
   fence, `wp`/`fp` window polygon, `cp`/`ip` crossing polygon, `r` remove mode, `a` add mode,
   `p` the previous selection, `u` undo the last selection step (at the idle prompt `u` undoes the
   last command). A fence or polygon closes with Enter or a right-click. Overlapping objects:
   Shift+Space steps to the next one under the pointer (shown haloed), and a second click in the
   same place swaps the one just added for the next one. The command line reports
   "3 found · 5 selected". Hidden layers are not selectable. Move and Copy take the selection
   (noun-verb) or, without one, ask for objects first (Enter confirms). The cursor tells the state:
   idle, crosshair with the pickbox; a point asked for, the crosshair; objects asked for, the
   pickbox. `ui.cadSelect` takes `{"all": true}`, `{"ids": […]}`, `{"similar": true}`,
   `{"none": true}` or `{"option": "previous"}`.
   **Context menu** (right button, AutoCAD-style; items are the editor's own operations): with a
   grip taken, put it back and a snap for the next point; during a command, Enter (or Confirm the
   objects), Cancel the step or Exit, the polyline's Close and Undo the last vertex, the
   selection options or a snap for the next point, Ortho; with objects selected, Delete, Move,
   Copy, Draw order (to front, to back, forward, backward), Move to layer, Select Similar (same
   type, same layer), Deselect All, Properties; on the empty sheet, Repeat the last command,
   Undo, Redo, Select All, the selection options, Zoom Fit, the object snaps, Snap, Ortho, Grid,
   Properties, Close Drawing. With nothing selected, a right-click on an object selects it first.
   Shift+right-click while a point is asked for gives the **snap for the next point** menu
   (`ui.cadSnapOnce`: one snap kind, or none, for that point only).
   **Properties pane** (beside the sheet; Layers › Properties, `ui.cadToggle {"what": "props"}`):
   with several objects, **Considering** all of them or one family ("Line (3)"), ‹ › step through
   them one by one (back to all at the end), the counter goes back to the family, **Only these**
   reduces the selection to them (the old one becomes Previous); the sheet shows them in orange.
   General: layer, colour, lineweight, linetype, each ByLayer or the objects' own, "Varies" when
   they differ; for dimensions, angles and level marks the lineweight and linetype say ByStyle
   (their dimension style's, which may itself be ByLayer), and either shows the value it comes
   to when the objects agree ("ByStyle · 0.18 mm") (`ui.cadLayer`, `ui.cadStroke`). Geometry of one object: coordinates, radii and
   angles take a number or an expression of the calculations (`L/2` stays linked); a line's length
   and angle and a circle's diameter recompute it (a diameter expression `D` gives `r = (D)/2`);
   a polyline shows one vertex at a time and Closed; a text its value, height and rotation; a
   dimension its text, distance and orientation (`ui.cadProps {"field", "value"}`, `strix_cad`'s
   `Drawing::fields`/`set_field`).
   **Layer Manager** (docked under the sheet; Layers › Layer Manager, `ui.cadToggle {"what":
   "layers"}`): one row per layer, `0` first then by name: current (new objects go on it,
   `ui.cadCurrentLayer`, also in the ribbon), on, locked, printed, colour, lineweight, linetype,
   object count, rename (objects follow), delete (objects go to layer 0); New Layer, Make Object's
   Layer Current. Colours: 23 pens (fifteen colours and a grey scale from black to white), any
   RGB (`r, g, b`) or `#rrggbb`.
   **Panes**: Properties and the Layer Manager each have a header with Detach (a window of its
   own, moved by its background, resizable; `ui.cadToggle {"what": "props.float"}` /
   `"layers.float"`), Dock and Close (×); docked or detached, they stay so for the next drawing.
   **Tabs**: the editor has its own tabs — CAD Drawing (Draw, Modify, Block, Underlay, Layers), CAD Annotate
   (Dimensions, Styles, Units, Hatch, Text), CAD Output (Scale, Picture) — each with Close
   Drawing; the document's tabs are disabled until the drawing is closed, and the document's
   task panes (Styles, Navigation, Format Shape…) are hidden while it is open (they come back as
   they were when it closes). In CAD Drawing, **Line** is a split button as Circle is (Line,
   Tangent Line: the top part starts the one chosen last), and Trim/Extend, Fillet/Chamfer,
   Array/Polar Array and **Explode/Join** are small split buttons, each pair one icon with its
   arrow; **Match** Properties is a large button in the Layers group, beside the Layer Manager;
   there are no Undo and Redo buttons (the title bar and Ctrl+Z / Ctrl+Y have them) and no
   Select button (the editor selects whenever no command runs; Esc ends one). There is no CAD
   View tab: the **status line** under the sheet holds, as icons without labels (names and state
   in tooltips, a pressed look when on), Snap, Grid and Ortho, the nine object snaps (Endpoint,
   Midpoint, Centre, Intersection, Perpendicular, Tangent, Quadrant, Node, Nearest) and Zoom Fit
   — the same `ui.cadToggle {"what": …}` and `ui.cadFit` as before; the context menu has them
   too. The choices of the paired buttons, the snaps (all on by default, Quadrant too), Ortho,
   Grid (off by default), Frame, the panes and the last distances and counts are the editor's
   settings, saved with the app's (`ui.json`, `cad`): every drawing opens as the last was left,
   after a restart too (a saved Grid on stays on).
   **Style windows** (CAD Annotate › Styles): Dimension Style, Level Style and Text Style each
   open a modal window (`ui.cadStyleDialog {"which": "dim" | "level" | "text"}`; scripts set the
   same things with `ui.cadDimStyle`, `ui.cadTextStyle` and `ui.cadStyles`, no window) with the
   style list (current, rename, New, Delete) and that style's settings; the ribbon keeps the
   current dimension and text styles. **Show the unit** (`showUnit`, Dimension Style) ends
   linear sizes with their unit (`3.50 m`, the unit of the style's Dimension units; SIA 400: m or
   cm as shown); off by default, as before. Level marks take the dimension styles; the Level
   Style window sets their **text height** (`levelText`, 0: the dimension text's), **triangle
   height** (`levelMark`, 0: a text and a fifth), the **reference line**'s length from the tip on
   the text side and on the other (`levelLineText`, `levelLineOther`, 0: a triangle height) and
   **Show the unit** (`levelUnit`: `+3.00 m`),
   all written only when set. **Text grips**: a selected dimension or level mark has a grip on
   its text; dragged anywhere, the text moves (`textShift: [dx, dy]`, drawing units: in scale,
   it follows the drawing; converted with the unit), with a thin leader back to the dimension
   line's middle or the level mark's top when it is more than a text height away; the measured
   value never changes; one undo step. `ui.cadTextShift {"dx", "dy"}` sets it on the selected
   dimensions and level marks (`{"reset": true}` puts the texts back); shifts are kept within
   the coordinates' limits and only on dimensions and level marks.
   **Slope ticks** (barbette, the crest of a cut; tool `slope`, aliases `barbette`, `ciglio`;
   CAD Annotate › Hatch › Slope Ticks): picked as a hatched strip (the line or polyline of the
   crest, then the side the slope goes down), a strip with `pattern: "slope"` — ticks square to
   the path, long (`width`, paper mm) and short (`ratio` of it, 0.1–1, a half by default) in
   turn, `spacing` apart, at most 20 000 (a too fine spacing on a long path is widened). They
   follow their path, render on the page, in the PDF and the SVG like any strip, and are saved
   with the drawing. **Flip Side** (`ui.cadFlip {"strips": true}`) puts the selected strips and
   slope ticks on the other side of their line; plain `ui.cadFlip` flips the selected
   dimensions, level marks and strips together.
   **Underlay** (CAD Drawing › Underlay): another drawing of the document shown under the open
   one, faded and locked, to trace over — its objects are never picked or changed, but the object
   snaps find its geometry. The button's menu lists the document's other drawings (body
   paragraphs, reading order: their alternative text or "Drawing n", and page; `cad.drawings`);
   picking one takes it (`cad.underlay {"source": n | id}`; `ui.cadUnderlay` in the editor) and
   merges its layers (colour, lineweight, linetype) and named dimension, level and text styles
   into the drawing: a name the drawing has keeps its own definition, new ones are added
   (`Drawing::inherit`; there are no drawing-level hatch or strip settings to merge: those are
   each strip's own). **Import styles and layers only** (`cad.inherit {"source"}`) merges without
   an underlay, and `insert.cad {"underlay": n}` / `{"inherit": n}` starts a new drawing from
   another. A drawing can be given a **name**, a slug (`Pianta piano terra` → `pianta-piano-terra`;
   Properties pane › Name, `cad.name {"name"}`, `ui.cadName` in the editor): it becomes the id,
   must be unique in the document, is listed in the underlay menu in place of the alternative
   text, and the drawings using it as their underlay follow the new name (one undo step).
   The underlay is a reference by the source's `id` (`d1`, `d2`…, given when first
   needed), never a copy: later edits to the source show. It sits 1:1 in drawing units (converted
   to this drawing's unit) with an optional offset (`dx`, `dy`), a fade (`fade`, 0–0.95, 0.6 by
   default), Show (the button) and Remove; by default it shows only in the editor, and **Print
   with the drawing** (`print`) draws it on the page and in the PDF too, the picture growing to
   hold it. A drawing never takes itself, two drawings never take each other, and an underlay's
   own underlay is never drawn (one level deep); at most 5000 of its objects are drawn and snapped
   to. A source deleted or unreadable shows nothing and says so on the status bar.
   An underlay **printed** with the drawing is part of its picture everywhere a size is worked
   out: with a maximum size the fitted scale makes room for every object of both (the scales
   offered and a scale typed by hand too: `Drawing::fits_at` measures
   `Drawing::with_printed_underlay`), the page and the PDF show both within the frame, and the
   editor's Zoom Fit takes both in. The document hands the drawing its underlay's source worked
   out (`Drawing::under_source`, never saved; a source later in the document is worked out by a
   second pass, only then); an underlay shown only in the editor counts for none of these.
   The underlay shows its source **as it is where it sits**: its texts' parameters, dimension,
   angle and level labels written out with the source's worksheet (`Drawing::freeze_labels`: the
   values, the number format, the source's dimension styles and units), so they never read
   `[L?]` or this drawing's values.
   **Its layers and styles** come nested under the source's name (`pianta/Walls`,
   `pianta/Standard` for its Standard dimension style, `pianta/Notes`; `Layer::from` marks the
   layers; layers the source itself inherited keep their names): they never meet the drawing's
   own, follow a rename of the source (`cad.name`), and the Layer Manager lists them under a row
   with the drawing's name. They are not locked: the drawing draws on them and uses their styles
   like its own. An inherited layer is never renamed and is removed only when no object is on it;
   with an underlay that does not print they come set not to print, and Print with the drawing
   switches them along (`Drawing::print_layers_from`). Import styles and layers only nests them
   the same way.
   **Space here**: a drawing knows the space where it sits — its column's width and the height
   from its top down to the page's bottom margin (`cad.space`, from the layout) — a guide, not a
   limit: a new drawing takes it as its maximum size (the scale fitted to it), Maximum size and
   `cad.scale {"fit": true}` use it, the scale fields show it with **Fit Here**, and the editor
   draws it as a dashed frame from the picture's top left. The **Scale** field takes a scale typed
   by hand (`1:75`, `1/75`, `75`, `2:1`, a decimal comma; 1000:1 to 1:1 000 000) besides the
   list; `cad.scale` and `ui.cadScale` take `"scale": n` or the text.
   **Annotations** (CAD Annotate tab): the drawing's **dimension style** (`dimStyle`, paper mm:
   text height — also new texts' —, end mark tick/arrow/dot/none, mark size, extension gap and
   overshoot, text gap; `ui.cadDimStyle`, one undo step, sizes clamped); a dimension may set its
   own end mark (`mark`, "By style" otherwise) and a **text below** its line (`below`, with `<>`
   and `{{L}}` like the text above). **Angular dimension** (`angle {c, a, b, r}`; tool
   `dimAngular`: the vertex, a point on each side, where the arc goes — the side it is placed in
   is the angle measured): arc with end marks, extension lines when the arc is beyond the sides,
   the angle (`<>°`) just outside the arc's middle, along the arc. A **right angle** (90° to a millionth
   of a degree: exact and parametric drawings) without a text of its own is drawn as the
   right-angle symbol instead: a square of side `r` on the vertex with a dot in it, no arc, no
   marks, no "90°"; a text of its own (`<>°`) keeps the arc. The square is picked anywhere
   inside with one click. **Continue** and **Baseline**
   (`dimContinue dco quotaContinua`, `dimBaseline dba quotaBase`; `Drawing::dim_chain`,
   `dim_end_near`): from the one linear dimension selected; else they first ask for the dimension
   to go on from (the one under the cursor haloed): the click picks it and the end nearest the
   click (Continue from the picked end, the other way round when it is the first point; Baseline
   from it), Enter takes the newest. Then each click adds a dimension of the same orientation
   and look — Continue from the last one's far end, its line on the last one's line (a chain);
   Baseline from the base's start, each a row
   (`Drawing::dim_row`: 1.5 texts and a gap, paper mm) further out, away from the points. The
   first point keeps its expression (a chain from `L` starts at `L`). **Level marks**
   (`level {p, datum, text, flip, left}`; tool `level liv quotaLivello`, one click per mark, each
   like the last one: datum, side, way up): a triangle standing on the level, half filled on the
   text side, a short line through its tip and a line along its top under the elevation, written
   over the triangle from its far corner —
   `p`'s height above `datum` (the ±0.00 level, drawing units, an expression too) in metres, two
   decimals, signed (`+3.00`, `−1.50`, `±0.00`), with the document's decimal comma when it uses
   one; `text` takes `<>` and `{{L}}` as a dimension's. `flip` hangs it under the level (a
   ceiling, a soffit), `left` puts the text on the left: the Properties pane shows them as
   **Vertical mirror** and **Horizontal mirror**, each with a **Flip** button (lit while
   mirrored). `fill` (**Fill** in the pane) says what level it marks: `roughFinished` (the
   default, half filled), `rough` (black) or `finished` (empty); a new mark takes the last one's.
   Moving, scaling or stretching moves its
   point, so the elevation follows; the datum stays. **Flip** (`ui.cadFlip`, Dimensions › Flip
   and the right-click menu; `Drawing::flip_dims`): a linear dimension's line to the other side
   of its points, an angle's other side (360° − the angle), a level mark under or over its
   level; one undo step. Texts have an **alignment** (left,
   centre, right on their point). Arrowheads are filled paths (`Prim::Path { fill }`).
   **Scale, Rotate, Mirror, Offset** (CAD Drawing › Modify; `scale sc`, `rotate ro`, `mirror mi`,
   `offset o`): Scale and Rotate take the selection (or ask for objects), a base point, then a
   value typed (factor, degrees) or a point (that many units away, in that direction); Mirror makes
   a mirrored copy about two points. One affine transform (`Affine`, `Drawing::transform`):
   expressions stay linked (`L` scaled by 2 is `(L)*2`), radii scale, paper sizes (texts,
   dimension offsets, hatch spacings) do not; a mirror turns arcs, bulges and angles the other
   way. Move, Copy, Scale, Rotate and Mirror show the selection as the next click would leave it,
   dashed in the accent colour and following the pointer after the base point (dimensions with
   their distances), as a hot grip does. Offset: the distance typed (kept while the program runs), the object, the side; a line
   moves square to itself, circles and arcs stay concentric, a polyline's corners are mitred and
   its arcs stay concentric (bulges kept); it goes on for the next object.
   **Trim, Extend, Fillet, Chamfer** (CAD Drawing › Modify; `trim tr`, `extend ex`, `fillet f`,
   `chamfer cha`; `Drawing::trim`, `extend`, `fillet`, `chamfer`): AutoCAD's quick mode, every
   other object shown is a cutting or boundary edge, and the picks are taken as they are (no
   snaps). Trim takes away the piece picked between the nearest crossings on either side: a piece
   out of the middle leaves two objects (the second with a new id, after the first), a circle
   becomes an arc (it needs two crossings), a closed polyline an open one, arcs of polylines keep
   their bulges in proportion; an object nothing crosses goes. Extend runs the end nearer the pick
   to the first object ahead: a line along itself, an arc round its circle, a polyline's end
   segment (straight or arc). Both go on for the next pick. Before the click the editor shows
   what it would do (`Drawing::trim_preview`, `extend_preview`): Trim the piece it would take
   away, red; Extend the stretch it would add. Offset, Fillet, Chamfer and Match Properties halo
   the object under the pointer (and the first one picked), and Offset, Fillet and Chamfer show
   their result dashed. Fillet joins two lines with an arc of
   the radius typed (0, the default, makes the corner), Chamfer with a bevel the distance typed
   from the corner (equal on both); the parts picked are kept, each line trimmed or extended to
   the arc or bevel, which takes the first line's layer and stroke; the size is kept while the
   program runs. Ends an edit leaves keep their expressions; the ends it makes are numbers.
   **Explode, Join, Match Properties, Stretch, arrays** (CAD Drawing › Modify; `explode x`,
   `join j`, `matchProp ma`, `stretch s`, `arrayRect ar`, `arrayPolar arp`; `Drawing::explode`,
   `join`, `match_properties`, `stretch`, `array_series`, `array_polar`): Explode and Join act on the
   selection at once (noun-verb, or the objects picked then Enter). Explode turns polylines and
   rectangles into their lines and arcs in place (a strip along one or a hatch bounded by it
   goes, having lost its shape). Join chains lines, arcs and open polylines meeting end to end, in
   any order and direction, into one polyline in place of the first (closed when the ends meet;
   arcs become bulges); objects off the chain stay. Match Properties takes a source object, then
   gives each object picked its layer, stroke and shared look (a text's height; a hatch's or
   strip's pattern, angle, spacing; a dimension's end mark) until Enter. Stretch takes a
   crossing window, a base point and a second point: points of lines, polylines and dimensions
   inside the window move (as Move moves them: `L` becomes `L + 5`), circles, points and texts
   move with their centre or point, an arc moves when it is inside whole (its ends and the quadrant points it passes through; its centre may be outside). The rectangular array
   (Serie; `Drawing::array_series`, `Series::plan`, `crates/cad/src/series.rs`) copies the
   selection from a base point to an end point: a single row or column (`1x5`, `5x1`) runs along
   the line between them in any direction, more of each make a grid with the end point its far
   corner (columns along x, rows along y). It is spaced one of three ways (`Spacing`, typed `F`,
   `I`, `S` at the base point, or the array button's menu, `ui.cadArrayMode {"spacing": "fit" |
   "pitch" | "spread", "pitch"}`, kept in the settings as `arraySpacing`, `arrayPitch`): **fit**
   (the default) the counts typed (`4x3`, kept), the last item exactly on the end point; **exact
   spacing** (interasse esatto) the spacing typed (a length, `25` or `2.5cm`; typing one at
   the base point switches Fit to it) kept exactly, as many items as fit, the rest left over past
   the last; **spread** (suddiviso) as few items as keep the spacing at most the one typed,
   spread evenly so the last is on the end point (100 within 30: four spaces of 25). The command
   line says what it came to (`5 items · spacing 25 mm`). The polar array copies it round a
   centre, the number of items typed (kept), each turned as it goes; at most `MAX_ARRAY` (1000)
   items and the drawing's entity limit.
   **Arrays are one object**: an array's originals and copies are one group (`Entity::group`,
   saved as `"group": "g1"`), a pseudo-block: a click, a window or any selection that takes one
   item takes them all (`Drawing::with_groups`), so they move, copy, rotate and delete together;
   a copy of an array is a group of its own; an array of part of a group makes a new group of
   what it copies. Groups nest: an array of arrays or of block insertions wraps them, and an
   entity's group is a path, outermost first (`"group": "g3/g1"`, at most 16 levels); picking
   goes by the outermost. Explode takes the outermost group apart, one level
   (`Drawing::ungroup`): the arrays and insertions inside stay whole, the items of a plain
   array are on their own again, unexploded (a polyline among them explodes with a second
   Explode); a block insertion taken apart loses its record.
   **Blocks** (`crates/cad/src/blocks.rs`, editor `cad_editor/blocks.rs`; CAD Drawing › Block ›
   Create Block / Insert Block, the selection's context menu, `B` and `I` at the idle prompt;
   `ui.cadBlock {"action": "create" | "insert" | "delete" | "list" | "dialog"}`): Create Block
   asks for a name, whether the block is **annotative**, the base point (picked in the drawing,
   or the selection's centre or lower left corner) and whether the selected objects become an
   insertion of it (on by default). The definition (`Drawing::blocks`: name, objects round the
   base point with their expressions worked out, unit, and `scale`, the drawing's `1:N₀` when it
   was made, the CAD drawing format's) is saved with the drawing. An insertion is stored expanded,
   its objects one group (picked whole, moved, copied, rotated, scaled, mirrored like an array;
   Explode makes them plain objects), with a record (`Drawing::inserts`: group, block, insertion
   point, factor, angle, `drawnAt`) that follows Move, Copy, Rotate, Scale and Mirror. A plain
   block keeps its size in the drawing (scale 1 proposed). An **annotative** block keeps its size
   on paper: Insert Block proposes the scale `N / N₀` (drawing at 1:100, block drawn at 1:50:
   2), shows the size it will print at, and lets it be changed; the insertion is scaled about its
   insertion point. When the drawing's scale changes (picked, typed or fitted to its maximum
   size) every annotative insertion is scaled again about its insertion point
   (`Drawing::sync_annotative`, run when the drawing is made safe and, for a scale only being
   tried, when it is drawn), so it prints the same size. Insert Block draws the block dashed at
   the pointer until the click. At most `MAX_BLOCKS` (256) blocks, holding the drawing's entity
   limit together; nested blocks are kept as their objects; an array of insertions is a plain
   group.
   **Lineweights on screen**: the sheet draws every line at its width on paper at the current
   zoom (`stroke_px`: a 0.5 mm line is twice a 0.25 mm one, as it prints), a 0.5 pt hairline at
   the thinnest.
   **Line samples** in the panes and menus (linetype, lineweight, a layer's preview) are drawn on
   the sheet's white, as on paper, so a black line reads in the dark theme too.
   **Hatch** (CAD Annotate › Hatch; `hatch {boundary, pattern, angle, spacing}`; tool `hatch`,
   aliases `h`, `bh`): a click inside a region fills it: the smallest closed object around the
   click (closed polyline, rectangle, circle) with the closed objects inside it as islands
   (even-odd). It refers to its boundaries by id, so it follows them; deleting one deletes it; it
   goes behind everything else. Conventional patterns, this project's own (`hatch.rs`): lines,
   cross, steel (pairs), dashed, solid (lines close and wide enough to cover, so islands and
   concave regions fill on every output); `spacing` paper mm (annotative). The hatched strip
   takes the same patterns (filling its band), or "along the path".
   **Hatched strip** (CAD Annotate › Hatch; `strip {along, width, side, pattern, angle,
   spacing}`): a band along a line, polyline, circle or arc (found by its id, so it follows it
   when it moves or the calculations redraw it), `width` paper mm wide on its left or right,
   filled solid or hatched with lines (or crossed) at `angle` to each segment, `spacing` paper mm
   apart square to them, running on from one segment to the next; corners mitred (at most four
   widths). Annotative: the same on paper at any scale. Copied with its path it follows the copy;
   deleting the path deletes it. Tool `strip`: a click on the path, a click on the side.
   **Circle ways** (Draw › Circle, a split button: its top part starts the way chosen last, its
   icon and tooltip showing which, centre and radius at first; its bottom part, Circle ▾, lists
   every way with its own icon, and the one picked becomes the top part's, kept while the app
   runs like the editor's other settings; `ui.cadTool` `circle`, `circleDiameter`, `circle2p`,
   `circle3p`, `circleTtr`, `circleTtt`, whose result's `circle` names the remembered way; typed
   `c`, then `2p`, `3p`, `ttr`, `ttt`, or `d` after the centre): centre and radius, centre and
   diameter, 2 points (a diameter), 3 points, Tan Tan
   Radius (two objects picked near where the circle should touch them, then the radius typed or
   given as a point from the second pick), Tan Tan Tan (three objects: Newton's method from the
   circle through the picks, each tangency on the side the pick shows). **Tangent Line**
   (`lineTan`): a line touching two circles or arcs, the outer or inner one nearest the picks.
   The geometry is the kernel's (`circle_2p`, `circle_3p`, `circle_ttr`, `circle_ttt`,
   `line_tan_tan`), with the next result previewed as the pointer moves.
   **Draw order** (`ui.cadOrder`, Modify › Bring to Front / Send to Back): the order of the objects
   in the JSON is the order they are drawn in; the selection follows the objects.
   Still to do: joining arcs and polylines in fillets.
4. Edit commands: move, copy, mirror, offset, trim, extend, fillet, join, explode, match
   properties; hatch (by point); angular dimensions, rows and chains. *Done* (described under
   stage 3).
5. Driving dimensions and geometric constraints bound to parameters (solver). *Model and solver
   done (crate)*: `Drawing::constraints`, `solve_constraints`, called by `resolve` (see
   **Constraints and driving dimensions**). The [constraint commands](#constraint-commands)
   edit and check constraints on the selected drawing. *Editor done*: the Constraints group's
   tools, symbols, selection, Properties and status line
   ([Constraints in the editor](#constraints-in-the-editor-cratesui-eguisrccad_editorconstraintsrs)).
   Still to do: constraints deduced while drawing (auto-constrain).

## Revision history

- 2026-12-01: constraints in the editor: CAD Annotate › Constraints (the geometric constraints, Distance, Radius, Angle with a number or a parameter, Show Constraints), symbols beside the geometry (editor only), a constraint selected by its symbol (Delete, the Properties pane's value and `{x}` menu), the status line naming the constraints not met or in conflict; `ui.cadConstraint`.
- 2026-11-30: constraints after the sixth review: `Drawing::save_json` refuses a drawing past the size limit (`check_saved_size` gone); a drawing without constraints reads as before; a point on a line of no length is never met; a failed solve reports both constraints of a conflict; `redundant` only for what is shown implied, the first-order dependency apart in `SolveReport::dependent`.
- 2026-11-30: constraints after the fifth review: the size limit holds for the saved form (`from_json` refuses a drawing that would save past it; `check_saved_size`).
- 2026-11-30: constraints after the fourth review: parts written in the explicit form too (`=id.part`, the id escaped), so no reference changes target once read; a reference starting with `=` is always explicit.
- 2026-11-30: constraints after the third review: an entity's id names it whole again (compatible reading), pinned as `=id` when it has a dot; `SolveReport::unchecked` from `check_constraints` (missing geometry, past the limits); a degenerate tangency retried with radii dearer than positions.
- 2026-11-30: constraints after the second review: references read by their form, orphan constraints dropped before resolving, `check_constraints` and a failed resolve's two error lists, angles met on the final coordinates, no tangency by a radius of nothing, inner or outer tangency decided with the tolerance.
- 2026-11-30: constraints after review: directions by a folded angle (no collapse to a point, a turn from 90°), steps of at most 10° of turn, no degenerate direction or tangency, `|r|` everywhere, a whole entity fixed by id (an arc's angles too), the report on the geometry kept, `resolve` all or nothing (unevaluated values block, the parameters' coordinates rolled back), constraints of a removed entity gone before its id is given again.
- 2026-11-30: geometric constraints and driving dimensions in the model (`Drawing::constraints`, canonical JSON read leniently, dropped with the entities they name) and their solver (`Drawing::solve_constraints`: Levenberg-Marquardt with least-norm steps, exact derivatives, sparse Cholesky or CGLS, work and iteration limits, the drawing left as it was when they can't all be met), run by `Drawing::resolve`.

- 2026-11-17: docs brought up to date with the code: status and stages (the editor and its edit commands done, the picture for Word done), the CAD Drawing tab's groups (Block and Underlay), the stage 3 summary no longer lists the first cut's ribbon (Undo, Redo, Select, Precision); Move, Copy, Scale, Rotate and Mirror previews (2026-11-15) described.
- 2026-11-14: the printed underlay counts in the fitted scale, the scales offered, the page picture and Zoom Fit (`Drawing::under_source`, `with_printed_underlay`; a later source by a second pass); the underlay shows its source's labels as they read there (`freeze_labels`); inherited layers and all styles nested under the source's name (`Layer::from`), following its rename, never renamed, removed only when empty, not printed with an underlay that is not (`print_layers_from`), listed under the drawing's name in the Layer Manager; length parameters in dimensions follow the dimension style (`dim_params`); `{x}` parameter menu beside annotation texts; Dimension line snap (`SnapKind::DimLine`, `snap.dimLine`); right angles picked in their square; the style windows keep the keyboard (the command line no longer takes the focus under them) and line up their fields.
- 2026-11-14: Trim and Extend show what they would take away or add before the click, Offset, Fillet, Chamfer and Match Properties halo the objects (with the result dashed); a dimension's own end mark (`markEnd`); dimension styles' first unit is the input unit; the ribbon's layer box shows the selection's layer (blank across several) and moves the selection to the layer chosen; the reference grip keeps the annotative part (the line follows).
- 2026-11-14: the input unit is the only unit shown: the Properties pane (coordinates, radii, lengths, scaled distances), `ui.cadProps`, the status line, the dimension overlay and a new block's size show and read lengths in it (`Drawing::fields_typed`, `set_field_typed`); the drawing's own unit (mm) is no longer shown (the Unit rows of the Properties pane and the Picture tab are gone, Input unit offers mm, cm, m).
- 2026-11-14: a grip on the reference between a dimension's scaled and annotative parts (`Grip::Reference`, the line or arc staying put); the editor draws lines at their paper width at the zoom (it showed every lineweight about the same).
- 2026-11-13: completion drawings (`F6`): `answer` flag on layers and entities (`Layer Manager › Answer`, `Properties › Solution only`), pagination-invariant `Drawing::render_for` keeping exact bounds, origin and scale when an exercise hides its solution, and `Student Preview` (`ui.cadToggle {"what": "student"}`) on the CAD editor ribbon.
- 2026-11-12: blocks: Create Block (annotative or not, base point picked or the selection's centre or corner) and Insert Block (proposed scale `N / N₀` for annotative blocks, kept the same size on paper when the drawing's scale changes), from the ribbon's Block group, the context menu, `B`/`I` and `ui.cadBlock`.
- 2026-11-12: the rectangular array (Serie) from a base point to an end point, spaced to fit it, at an exact spacing (interasse rigoroso) or spread within one (spalmato), along a line in any direction or as a grid; arrays (rectangular, polar) are one object, a group picked whole, that Explode takes apart.

- 2026-11-15: a dimension style's line width may be ByLayer and it has a linetype (Continuous by default, or ByLayer) for the dimension, extension and leader lines, an angle's arc and a level mark's lines; marks and triangles stay solid; an annotation's own stroke, else its style's, else its layer's (Properties says ByStyle and the value it comes to).
- 2026-11-15: Continue and Baseline ask for the dimension to go on from (unless one is selected) and go on from the end picked; Enter takes the newest; the dimension style's mark width from the lineweights' menu.

- 2026-11-12: texts picked anywhere in their box, with a grip at each corner (`Grip::Corner`), the box measured by the editor in the text's own font (`Rendered::texts`, `TextWidths`); arrowheads picked inside; a selected hatch shows its boundaries' grips (a strip its path's), and a hatch moved, turned or copied on its own takes its boundaries along.

- 2026-11-11: drawing names as slugs (`cad.name`, `ui.cadName`, Properties › Name; underlays follow a rename); Arc split button with its ways (`arc`, `arc3p`, `arcSce`, `arcSer`; a typed radius for Start, End, Radius; the remembered way in the settings as `arcMode`), with a preview of the arc; Polyline in the Line split button (`picks.polyline`), Text out of the Draw group; drawings in millimetres: a drawing in centimetres or metres reaches the editor converted, and the document takes it with the first edit (`Drawing::to_mm`: lengths and the underlay's offset converted, dimension styles that showed the drawing's unit show the old one, expressions keep meaning the old unit through `exprUnit`), CAD Annotate › Units keeps only the input unit, the Properties pane shows the unit without a choice; the status line's Snap arrow menu (each object snap, `ui.cadToggle {"what": "snaps.on" | "snaps.off"}`) replaces the nine object snap icons; Properties with nothing selected: the scale typed or picked (standard scales that fit, Fitted to Frame); a new Offset icon (a rounded corner and its parallel copy).

- 2026-11-10: underlays: another drawing of the document under this one, faded, locked and snapped to, by id (`cad.drawings`, `cad.underlay`, `underlay`), optionally printed; its layers and styles inherited (`cad.inherit`, `insert.cad {"underlay" | "inherit"}`); no self-reference, no pair, one level deep.

- 2026-11-10: style windows for the dimension, level and text styles; Show the unit in dimension and level texts; level text and triangle heights; text grips (`textShift`, `ui.cadTextShift`) with leaders; slope ticks (`pattern: "slope"`, tool `slope`/`barbette`) and Flip Side for strips; `cad.space` (the space where a drawing sits), used for new drawings, Maximum size and Fit Here, drawn as a guide; scales typed by hand; Snap, Grid, Ortho, the object snaps and Zoom Fit as icons in the status line, the CAD View tab removed; Match large beside the Layer Manager, Explode/Join one split button, Undo/Redo out of the ribbon; the document's panes hidden while a drawing is open; Grid off by default.

- 2026-11-09: named text styles (font, height, bold, italic) and dimension styles (start and end marks, mark width, text style), with the current ones new objects take; Properties › Style; the drawing's unit in CAD Annotate › Units (converted or kept); CAD Drawing: Line and Tangent Line one split button, Trim/Extend, Fillet/Chamfer and Array/Polar small split buttons, no Select button; the editor's settings saved between runs; Quadrant snap on by default.

- 2026-11-09: arrowheads on open lines, arcs and polylines (`arrows`, Properties › Arrows); arrowheads 30° across (ISO 129-1); a negative scale is a half turn; mirrored and rotated dimensions and strips stay where drawn; dimension texts picked where drawn; text heights to 50 mm; long ids keep their strips; unknown layers are layer 0; `cad.get` reports the errors where the drawing sits; an unreadable drawing is never replaced by a blank one; `cad.padding` refuses a malformed list; a drawing redraws when the calculation it reads is deleted; the editor shows units in the Unit style's colour; the template's beam has load arrows, hatched ground and dimensions bound to `L` and `q`.
- 2026-11-08: the "Calculation and exercise" template has a beam drawing sized by its exercise's data (docs/exercise.md).
- 2026-11-08: dimension texts aligned with their line by default, steep ones too (`dimStyle.aligned` on unless a drawing turns it off).
- 2026-11-08: past the render budget a polyline keeps its vertices; the SVG picture and page items are thinned past 500 000 points.
- 2026-11-08: saved drawings save to the same bytes when read back (a datum too small to write); Copy and arrays add their copies at once (an array filling the drawing: 5.7 s → under a millisecond); the editor's resolved drawing is kept between frames and worked out only up to the drawing; SVG numbers written without a string each.
- 2026-11-07: one render budget a drawing (hostile files no longer take gigabytes); saved drawings always reopen (a dragged dimension could save a `null` distance); hatches are one SVG path and one page item each run.
- 2026-10-29: Circle is a split button: the top part starts the way chosen last, the menu lists the ways with their icons.
- 2026-10-29: Frame on by default; the editor shows a dimension's scaled and annotative parts (reference line or arc, coloured stretches, sizes) for the selected dimension and while placing or gripping one; Properties labels and colours the two parts alike.
- 2026-10-28: input unit (typed values in mm, cm or m, or with their own unit); default dimension style after ISO 129 (thin lines, heavier ticks, line past the extension lines).
- 2026-10-28: dimension units: the drawing's, m, cm, mm or SIA 400.
- 2026-10-28: parameters in dimension, angle, level and text annotations set as equations (italic symbol, lowered subscript, upright value).
- 2026-10-28: dimension distances and angle radii in two parts, scaled and annotative; Scaled distances in the style.
- 2026-10-28: right-angle symbol; Continue and Baseline dimensions; level marks; Flip.
- 2026-10-28: maximum size; the Scale list offers Fitted to Frame and the scales that fit (Picture Format, CAD Output).
- 2026-10-28: Explode, Join, Match Properties, Stretch, rectangular and polar arrays; line samples on the sheet's white.
- 2026-10-28: Trim and Extend (quick mode), Fillet and Chamfer of two lines.
- 2026-10-28: texts drawn at their angle on the page; dimension texts aligned with their line (`dimStyle.aligned`, readable); dash-double-dotted; dashes cut into the page's items.
- 2026-10-27: AutoCAD selection (adds, Shift removes, two-click window, lasso, fence, polygons, previous, undo, cycling); context menu; Properties pane (families, stepping, geometry with expressions, stroke, layers); draw order; current layer.
- 2026-10-27: geometry kernel (exact intersections, perpendiculars, tangents, angles; limit of approximation); exact object snaps; grips; frame; padding; JSON source with an automatic SVG picture.
- 2026-10-27: placeholders with a mode (value, symbol, both) in dimensions and texts; missing data in red.
- 2026-10-27: stage 3 first cut: the drawing editor.
- 2026-10-27: stage 2: drawings in the document, redrawn with the calculations.
- 2026-10-27: new: design and stage 1.
