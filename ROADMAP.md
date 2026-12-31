<!-- Modified by the Strix contributors (fork of WordCraft); see NOTICE. -->
# Strix roadmap

> **Last updated:** 2026-12-01 · **Change:** minor (systems of equations and matrices, CAD
> constraints and driving dimensions, ordering questions, per-exercise results tables, checks
> against expected values and a summary by variant)

Strix is a tool for teachers of mathematics, science and engineering: calculation exercises with
units, open and multiple-choice questions, tests assembled from an archive of exercises, scores,
graph paper and CAD drawings driven by the calculations. It is a fork of
[WordCraft](https://github.com/storytold/wordcraft) and is built on its document editor.

## The document editor (WordCraft)

The word processor underneath (typing, formatting, styles, tables, references, review, file
formats, layout and pagination, localization of the editor) is WordCraft's, and its plan is
WordCraft's: see the **[WordCraft roadmap](https://github.com/storytold/wordcraft/blob/main/ROADMAP.md)**
and its [milestones](https://github.com/storytold/wordcraft/blob/main/docs/roadmap.md). Strix
takes that work by merging upstream ([`docs/upstream.md`](docs/upstream.md)); the parity
documents still in this repository (`docs/target-app-parity.md`, `docs/gaps.md`,
`docs/*-parity.md`) are the snapshot taken at the fork and are not kept up to date here.

## Strix's own features

What is done is listed in the [README](README.md#status-and-roadmap) and described in the feature
documents: [calculations](docs/calc.md), [exercises](docs/exercise.md),
[question modes](docs/question-modes.md), [master documents and tests](docs/master-documents.md),
[archive](docs/archive.md), [DSA formatting](docs/dsa.md), [graph paper](docs/graph-paper.md),
[CAD](docs/cad.md), [plots](docs/plot.md), [plane structures](docs/structures.md), [Word round trip](docs/word-round-trip.md).

**Plane structures** (docs/structures.md) are done in four stages: the
solver, the structure object and its commands; the Structures tab between Math and Teaching with
the Structure Editor and its tables; the working written after a structure as live calculations,
algebraic and following the structure; dimensions, stations and the full-page Structure Editor.
On top of them, a whole exercise on a structure (Structure Exercise) and the switch between a
technical report and an exercise (To Exercise / To Report). Next there: the working written with
the structure's parameters instead of their values.

**Next** (to be confirmed by the owner): controls for the results table, the expected values and
the summary by variant in the interface; statement data recalled into the solution as values
([exercises](docs/exercise.md#next)).

## Progress log

Strix's history since the fork (2026-10-27). Earlier entries are WordCraft's: see its
[roadmap](https://github.com/storytold/wordcraft/blob/main/ROADMAP.md).

Entries older than the current month: [2026](docs/progress-log-2026.md).

- 2026-12-31: **Structure edits as commands** ([docs/structures.md](docs/structures.md#commands), `crates/structure/src/edit.rs`, `crates/engine/src/cmd/structure.rs`). `structure.splitMember`, `structure.joinNodes`, `structure.joinMembers` and `structure.reverseMember` split a member, join a node onto another, join two aligned members and turn a member round from a script, the CLI or MCP, one Undo step each, an error (never a panic) on bad parameters; the edits moved from the Structure Editor into `strix-structure`, and the editor's menu, properties and grips call the commands. Tests.
- 2026-12-21: **Questions exported to Moodle** ([docs/exercise.md](docs/exercise.md#moodle), `crates/engine/src/cmd/exercise/lms_moodle.rs`, `crates/ui-egui/src/ribbon/strix.rs`, `crates/ui-egui/src/strix_save.rs`). `exercise.exportMoodle` (Teaching › Assessment › Export to Moodle) writes a Moodle XML file, written from the format's public documentation: a category per exercise (`$course$/Strix/<document>/<exercise>`), then each question once per variant, its text in simple HTML with the variant's data: a multiple choice is a `multichoice` (several correct options share the grade), a true/false a `truefalse`, a calculation a `numerical` with the expected value or calculated result, the tolerance made absolute and the unit, open, worked and drawing questions `essay`, a matching a `matching`; the points are the grade. Texts to complete and orderings are left out and listed with why. On the desktop the app asks where to save, on the web it downloads the file; scripts, the CLI and MCP get the file or its text without a window. Tests.
- 2026-12-01: **A summary by variant in the document** ([docs/exercise.md](docs/exercise.md#summary-by-variant), `crates/engine/src/cmd/exercise/variant_summary.rs`, `crates/engine/src/cmd/exercise/pack.rs`, [#160](https://github.com/nabre/strix/pull/160)). `exercise.variantSummary` puts one table after the last exercise, before the results summary, with a row for each result of each exercise and a column for each variant (Fila A, Fila B…), the synopsis the assessment pack's Teacher Key ends with but kept up to date in the document; each row is what the exercise's results table shows in that variant, worked out in a copy in memory so the variants shown in the document don't change. It is hidden in the students' copy, kept in `.docx`, and each change is one Undo step. Tests.
- 2026-12-01: **Checks against expected values** ([docs/exercise.md](docs/exercise.md#expected-values), `crates/engine/src/cmd/exercise/expected.rs`, `exercise/check.rs`, `exercise/results_table.rs`, [#158](https://github.com/nabre/strix/pull/158)). A calculation question keeps an expected quantity, the same for every variant or one per variant, with a relative (`1%`) or absolute (`0.1 cm^2`) tolerance; it is compared with the calculated quantity before display rounding and across units (`0.0015 m^2` matches `15 cm²`). The results table shows ✓ or ✗ for the active variant, the check before printing reports a mismatch in any variant with a jump to the question, and the setting is kept in `.docx` and `.xmath`. Tests.
- 2026-12-01: **Constraints in the CAD editor** ([docs/cad.md](docs/cad.md), `crates/ui-egui/src/cad_editor/constraints.rs`, `crates/ui-egui/src/cad_editor.rs`, `crates/ui-egui/src/cad_panel.rs`, `crates/ui-egui/src/icons.rs`, [#152](https://github.com/nabre/strix/pull/152)). CAD Annotate › Constraints adds geometric constraints (Horizontal, Vertical, Coincident, Parallel, Perpendicular, Tangent, Equal, Fix) and driving dimensions (Distance, Radius, Angle) with the mouse, also as `ui.cadTool` names and at the command line; a driving value is a number, a number with its unit or a parameter of the calculations before the drawing. Each constraint shows a symbol beside its geometry (blue when met, red when not), never on the page or in the PDF; select a symbol to edit its driving value in Properties or delete it, and the status line names the conflicts. Tests.
- 2026-12-01: **A results table per exercise** ([docs/exercise.md](docs/exercise.md#results-table), `crates/engine/src/cmd/exercise/results_table.rs`, `crates/engine/src/cmd/exercise.rs`, [#151](https://github.com/nabre/strix/pull/151)). `exercise.resultsTable` puts a read-only table after the exercise with the question, symbol, value and unit of each result (a quiz's right letters, true/false or hidden words in the value column), from the same figures as the results summary in the question's result format and the document's decimal sign; it follows the active variant and the data, is hidden with the solution (the students' copy), goes with its exercise and is kept in `.docx`. Tests.
- 2026-12-01: **Ordering in Question Settings** ([docs/question-modes.md](docs/question-modes.md#ordering), `crates/ui-egui/src/exercise_quiz.rs`, [#155](https://github.com/nabre/strix/pull/155)). Ordering is a type to choose when adding a question or changing its type; its Items section adds, renames, moves and removes the items, written in the right order. Tests.
- 2026-12-01: **Matrices with units** ([docs/calc.md](docs/calc.md), `crates/calc/src/eval/matrix.rs`, `crates/calc/src/eval.rs`, `crates/calc/src/format.rs`, `crates/calc/src/worksheet.rs`, [#150](https://github.com/nabre/strix/pull/150)). A worksheet defines matrices (`A = ■(1&2@3&4)`) and shows their results as grids; it adds and subtracts them (same shape and dimension), scales them, multiplies them by matrices or vectors, transposes and inverts them (the reciprocal unit) and takes their determinants (the unit raised to the number of rows); a singular matrix or mismatched shapes are errors, never a panic. Tests (`crates/calc/src/tests_matrix.rs`).
- 2026-12-01: **Ordering questions** ([docs/question-modes.md](docs/question-modes.md#ordering), `crates/engine/src/cmd/exercise/stem_items/ordering.rs`, `exercise/items.rs`, `exercise/check.rs`, `exercise/pack.rs`, [#153](https://github.com/nabre/strix/pull/153)). The student numbers shuffled items (at most 26), shuffled the same every time for the exercise, the question and the variant and always out of answer order when there are at least two items; the corrected copy fills in the positions, and the results summary and the assessment pack give the letters in the right order. Tests.
- 2026-12-01: **Systems of equations across regions** ([docs/calc.md](docs/calc.md#systems-of-equations), `crates/calc/src/system.rs`, `crates/calc/src/worksheet.rs`, [#144](https://github.com/nabre/strix/pull/144)). An equation with several unknowns (`x + y = 10 m`) waits until the equations after it that share its unknowns complete the system, then they are solved together, linear or not, the unknowns' dimensions inferred, and the values written after the equation that completed it (`⇒ x = 6 m; y = 4 m`), on lines of their own with Result Layout on lines; an error marks only the equations concerned and the worksheet goes on. Tests (`crates/calc/src/tests_system.rs`).
- 2026-12-01: **CAD constraint commands** ([docs/cad.md](docs/cad.md), `crates/engine/src/cmd/cad/constraints.rs`, `crates/engine/src/cmd/cad.rs`, [#149](https://github.com/nabre/strix/pull/149)). `cad.constrain`, `cad.constraints`, `cad.setConstraint` and `cad.unconstrain` add, list and remove a drawing's constraints and change a driving value (a number or a worksheet expression such as `L/2`) from a script, the CLI or MCP; each saved edit is one Undo step, and a conflict reports the constraint ids and leaves the drawing and the undo history as they were. Tests.

## Revision history

| Date | Change | Summary |
|---|---|---|
| 2026-12-31 | patch | Structures: split, join and reverse members and join nodes as commands (`structure.splitMember`, `joinNodes`, `joinMembers`, `reverseMember`) |
| 2026-12-21 | minor | Teaching: the questions exported as Moodle XML (`exercise.exportMoodle`) |
| 2026-12-01 | minor | Calc: systems of equations and matrices. CAD: geometric constraints and driving dimensions in the model, commands and editor. Teaching: ordering questions and Question Settings controls, results table per exercise, checks against expected values, summary by variant. |
| 2026-11-27 | minor | Exercise: a datum's unit per variant, within its physical quantity |
| 2026-11-27 | patch | Exercise: the Question Settings pane reorganised (type under the text, points in a column, only each type's sections, aligned boxes, an explanation per type) |
| 2026-11-26 | patch | Exercise: a question's result format written in brackets after it; a solved unknown shown in the question's unit when set afterwards |
| 2026-11-25 | minor | v0.30.0 prepared: final result per question, the result of one calculation (unit, decimals, rounding step), conversion fixes, negative reactions turned round |
| 2026-11-25 | minor | Exercise: final calculation as the default answer, question-level rounding and matching summary |
| 2026-11-25 | minor | Calc: the result of one calculation managed from Math › Number Display › Result (unit of its quantity, decimals, rounding step and direction; `calc.result`) |
| 2026-11-25 | patch | Calc: silent wrong results from a conversion report fixed (%, °C, units vs parameters, reciprocal units, spaces), `insertExpr` caret and replies |
| 2026-11-25 | patch | Structures: negative reactions turned round after the reactions' result (`H_A := -H_A`), stretches and laws use them the way they act |
| 2026-11-25 | minor | v0.29.0 prepared: members left to right, Rename in Order, loads over several members in the laws, names clear of arrows, Structures controls reorganized |
| 2026-11-24 | patch | Structures: reactions' and forces' names clear of the members, the arrows and the dimensions |
| 2026-11-24 | patch | Structures: ribbon and editor controls, sign conventions, theme colours and scrollable tables |
| 2026-11-24 | minor | Structures: members worked out left to right whatever their names, Rename in Order (`structure.renumber`), a load over several members enters the laws as one load |
| 2026-11-24 | patch | Structures: T changing sign over a support between members gives the moment there; diagrams' jumps drawn bold |
| 2026-11-24 | minor | Structures: distributed loads dragged along their member, past a node onto aligned members, one load over several members (`then`) |
| 2026-11-24 | patch | Calc: once a calculation breaks over lines, each later `=` starts a line |
| 2026-11-24 | patch | Structures: the reactions' result names each reaction (`H_A = 10 kN`) |
| 2026-11-24 | patch | v0.28.1 prepared: moment arms, the reactions' too, worked out before each moment equation |
| 2026-11-24 | patch | Structures: moment arms worked out before the moment's heading; a reaction's arm from a sum of dimensions named (`d_(D,A)`) |
| 2026-11-24 | patch | Structures: a stretch's drawing marks only its start and end as progressives; extension lines run past the dimension line |
| 2026-11-24 | patch | Structures: a member drawn right to left (or downwards) is solved and worked out along the structure's axes |
| 2026-11-24 | minor | v0.28.0 prepared: long fractions broken over the bar, lever arms before each moment equation, positive rotation kept, upstream port toward c369c3a2 |
| 2026-11-24 | patch | Calc: a calculation's fraction too wide for the line breaks its numerator over the bar; no break inside a product |
| 2026-11-24 | patch | Structures: a lever arm runs from a ring at the point to an arrowhead at the force |
| 2026-11-24 | patch | Structures: the carrello is drawn as a circle by default (Roller), the triangle is Roller (triangle) |
| 2026-11-23 | patch | Structures: moment equations follow the clockwise/counter-clockwise positive sense; calc steps without `--` |
| 2026-11-23 | patch | Structures: a double-click on a working's drawing edits the structure itself (changes no longer fail) |
| 2026-11-23 | patch | Structures: reactions always named in a stretch and its laws; horizontal reactions' values kept inside the drawing |
| 2026-11-23 | minor | Structures: the working draws the lever arms before each moment equation |
| 2026-11-23 | patch | Structures: a stretch's drawing gives the progressives of its ends and of the member's end |
| 2026-11-22 | patch | Structures: the results summary quotes e)'s greatest moment by its value, no error |
| 2026-11-22 | patch | Structures: the reactions' drawing on its own shows the loads, dimensions and node names |
| 2026-11-22 | patch | Structures: a stretch's general laws N, T, M joined in one discreet box |
| 2026-11-22 | patch | Structures: no sentence under a stretch's cut drawing, the laws follow it |
| 2026-11-22 | patch | Structures: stretch cut schemas faintly show the whole member and draw only each diagram's internal force (N, T or M) oriented by its positive sign convention |
| 2026-11-22 | patch | Structures: N's diagram and working intervals end only where N changes |
| 2026-11-22 | patch | Math: long inline equations wrap at their operators, preferring relations, continuation under the first `=` at 1.5 lines; structure working equations in display mode |
| 2026-11-22 | patch | Structures: redrawn sign conventions for N, T and M |
| 2026-11-22 | patch | Site & marketing: landing page restyled in EN/IT/DE/FR with the three living-document pillars, 4-step workflow, Plots showcase and brand-free technical positioning |
| 2026-11-21 | patch | Structures: title, units, diagram names and positive senses on the Structures tab; exercise questions follow the shear symbol |
| 2026-11-21 | patch | Layout: lines holding inline math keep a quarter of the font size free above and below it |
| 2026-11-21 | patch | Structures/Calc: a stretch's values worked out with their law and each term, rounding residue shown as 0, no scientific notation |
| 2026-11-20 | minor | v0.27.0 prepared: force method, stretches drawn cut, positive senses, Structure Editor's Rotate tool and protractor, unit conversion, calc's steps at 1.5 lines |
| 2026-11-20 | patch | Calc: an unknown inside a user function's call (where T vanishes) solved with its algebra, not numerically |
| 2026-11-20 | minor | Structures: Each stretch of the internal forces drawn cut, with the part before the cut, N, T, M on the cut and x |
| 2026-11-20 | minor | Structures: chosen positive senses (x, y, rotation) for the reactions' working, drawn on the free body |
| 2026-11-20 | patch | Structures: the free body first in the reactions' working |
| 2026-11-20 | patch | Calc steps: Line by Line steps and a structure's working spaced at 1.5 lines |
| 2026-11-19 | trivial | Progress log: the working's second vertical reaction from `ΣF_y` instead of a second moment equation |
| 2026-11-19 | minor | Structure Editor: Rotate tool and 360° protractor with member `∥`/`⊥` snaps, compass dial and components, active-command banner, selection cycling, Swap ends, Erase on loads/supports, solved reactions and N/T/M in Properties |
| 2026-11-19 | minor | Structure units: changing `lengthUnit` or `forceUnit` converts the structure's numbers and rescales the editor's sheet |
| 2026-11-18 | patch | Structure working: plain values without parentheses (`q_1 = 10 kN/m`) |
| 2026-11-18 | patch | Structure exercise: N's intervals only at axial loads |
| 2026-11-18 | patch | Structure working: blocks (a heading and its equations) never split across pages |
| 2026-11-18 | patch | Structure working: each value at a station on a line of its own |
| 2026-11-18 | minor | Structure drawing: dimensions clear of supports and loads; `rollerCircle` support (a carrello drawn as a circle) |
| 2026-11-18 | minor | Structure drawing: sign conventions of N, T, M beside the diagrams' titles; negative reactions with their positive way crossed out |
| 2026-11-18 | minor | Structure working: the free body (`view: equilibrium`) drawn under the reactions, with unknowns, resultants, parts and the arms' stations |
| 2026-11-18 | minor | v0.26.0 prepared; READMEs (four languages), site and docs/structures.md brought up to date with structures' stage 4, the structure exercise and the modes |
| 2026-11-18 | patch | CI: the gate split into a test leg and a lint leg run in parallel (`cargo xtask ci --no-lint` / `--lint`), workspace crates cached with sccache |
| 2026-11-18 | patch | Structure working: resultants `F_n` as areas, askew forces split into `F_(n,h)`/`F_(n,v)`, arms `d_(n,A)` worked out before each moment equation; calc keeps an isolated unknown despite a rounding residual |
| 2026-11-18 | patch | Calc steps: the terms without the unknown cross over in one step, a zero left out |
| 2026-11-18 | patch | Structure working: moment arms from the drawing's dimensions and the loads' lengths, not centroid distances; calc keeps `(6 m)/2` in its steps |
| 2026-11-18 | minor | Structure Editor: Join the members (the inverse of Split, aligned members only) |
| 2026-11-18 | patch | Results summary: results written as equations (subscripts, upright units), not linear text |
| 2026-11-18 | minor | Structure loads: one numbering for forces, distributed loads and couples, by place (left→right, top→bottom, force→distributed→couple) |
| 2026-11-18 | minor | Structures: switch between report and exercise (`structure.mode`); the working follows calculation parameters; one Structure Editor button (full page) |
| 2026-11-18 | minor | Structure working: laws written with the reactions' and loads' names (`T_1(x) = V_A − q_1·x`), equations without extra parentheses; calc solves through a function call, takes an interval for a root, reads `M(x_0) = kN·m` as a call |
| 2026-11-18 | minor | A structure's working (Write Working, an exercise's solution) is written again when the structure changes |
| 2026-11-18 | minor | Structure exercise: six questions (reactions; N; T; where T = 0; the moment there; M), each with its working and its own diagram |
| 2026-11-18 | minor | Plane structures: `structure.exercise` (statement with the structure, questions, working and drawings in the solution; linked views), drawings fitted inside their width with no lines between panels and texts clear of the curves |
| 2026-11-18 | minor | Structure Editor: grips (move/join nodes, carry and turn loads, stretch distributed loads), right-click context menu (split members, supports, hinges, loads), crossing window, double-click selects the connected part, hover tag |
| 2026-11-18 | minor | Plane structures: every load named (`F_1`, `q_1`, a varying load's ends `q_(1,1)`, `q_(1,2)`, `C_1`) on the drawing and in the working's equations; calc names with a subscript list |
| 2026-11-18 | trivial | Structure Editor: contextual ribbon tab with its tools, dimensions and angles on the sheet (angles in the dimensions' style), properties in sections with units |
| 2026-11-18 | minor | Plane structures: dimensions, slopes and force angles on the drawing, stations and rotated point values on the diagrams; full-page Structure Editor on double-click with multiple selection, group moves, sliding loads, arrow keys and Delete; working equations as `0 = …`, long equation arrays wrap |
| 2026-11-17 | patch | Documentation brought up to date with the code: READMEs, site, brand manual, store texts, feature docs, screenshots and the it/fr/de translations |
| 2026-11-17 | minor | Plane structures, stage 3: the working written as live calculations (`structure.working`): reactions by equilibrium with their steps, laws N(x), T(x), M(x) per stretch |
| 2026-11-17 | minor | Plane structures, stage 2: the Structures tab and the Structure Editor pane (sheet with tools, snapping and typed coordinates; properties; tables) |
| 2026-11-17 | minor | Plane structures, stage 1: `strix-structure` (classification, stiffness solution, reactions, N, T, M diagrams, trusses), the Structure object in the document and its commands |
| 2026-11-17 | patch | v0.25.0 prepared; zip 3 → 9 for its RustSec advisories, chrono's unmaintained advisory ignored with its reason |
| 2026-11-17 | patch | What the bug review had left open: scores rows that stay with their exercises, masters that never overwrite a file they did not read, calculation forms read back, plot units and domains, accessible names for Strix's large buttons |
| 2026-11-16 | patch | Bug review of Strix's own code: fixes in calculations, CAD and its editor, plots, graph paper, exercises, grading, master documents, panes and the updater, each with a regression test |
| 2026-11-16 | patch | Calculations: the Equation tab's structures read as calculations (bars, determinants, limits, cases, roots with a degree, `log_b`, reciprocal functions; `crates/calc/src/structures.rs`, `limits.rs`), with the fixes found in review |
| 2026-11-16 | patch | Calculated tables: contextual Calculated Table tab beside Table Layout with every command of theirs; Math › Tables keeps one button, Table Layout › Data none |
| 2026-11-16 | patch | Equations: Symbols pane beside the document, every symbol set under its title (`view.symbolsPane`, the Symbols group's launcher) |
| 2026-11-16 | patch | Calculations: binomial coefficients `(n¦k)`, the binomial theorem as the closed form of a sum, improper integrals with `∞` limits (`crates/calc/src/series.rs`, `calculus.rs`) |
| 2026-11-16 | patch | Teaching: Question Settings pane with every question's and sub-question's settings on its own row |
| 2026-11-16 | patch | Design: DSA is a group of its own with one large button per version (Reading, Writing, Maths and Memory) instead of a menu in Document Formatting |
| 2026-11-16 | patch | Teaching: Data opens the Exercise Data pane beside the document (`view.dataPane`) instead of a drop-down panel |
| 2026-11-16 | patch | Teaching: Question Settings opens a pane beside the document (`view.questionsPane`) instead of a drop-down panel |
| 2026-11-16 | patch | Teaching: a copy of an exercise pasted into the same document letters its questions from a) (and its options from A)) again instead of going on with the original's |
| 2026-11-16 | patch | Teaching: a quiz with more than one question has a statement under its title or next to the number, moving with Show/Remove Title; its placeholder on the first line no longer in the title's bold |
| 2026-11-16 | patch | Teaching: the Exercise tab's First Line menu replaced by one Remove Title / Show Title button |
| 2026-11-16 | patch | Teaching: every open-answer question named in the results summary (*domanda a risposta aperta*), also when the exercises are all open answers |
| 2026-11-15 | patch | Teaching: Exercise tab with the common commands first and the type-specific ones on only for their types of question |
| 2026-11-15 | patch | Teaching: with no title, a quiz's only question moves onto the first line instead of being repeated by the statement's placeholder |
| 2026-11-15 | patch | Teaching: hidden words in an inline completion shown in a Hidden Word character style (bold, italic, blue) |
| 2026-11-15 | patch | Teaching: grading table aligned at the decimal separator in borderless sub-columns, narrow and centred, with a note on the points' rounding |
| 2026-11-15 | patch | CAD editor: a ghost of the selection follows the pointer in Move, Copy, Scale, Rotate and Mirror |
| 2026-11-15 | patch | CAD: Continue and Baseline ask for the dimension to go on from and go on from the end picked (Enter: the newest); dimension style mark width from the lineweights menu |
| 2026-11-15 | minor | Teaching: summary with V/F·T/F·W/F letters, *risposta aperta* and hidden words; hidden words for texts to complete by hand; answer space line style and colour; quiz title line without a duplicate question; table to complete removed |
| 2026-11-15 | minor | Interface: Word-style colour drop-down everywhere (High contrast only, first choices with swatches, theme tints in columns, Gradient for font colour); panes, CAD, SmartArt, WordArt and Modify Style use it |
| 2026-11-15 | patch | Layout: columns on a selected table (the section starts with it, no empty paragraph before); quiet section marks drawn beside the line above, not over the next section's table |
| 2026-11-15 | minor | Calculations: derivatives `f′(a)`, `f″(a)` and definite integrals; Plots: the analysis written after the plot as live calculations |
| 2026-11-15 | minor | Plots: axis names at the arrows and as variables, angle convention and unit, polar curves, automatic ranges, formulas built up in the pane, line styles, legend with formulas |
| 2026-11-15 | minor | Teaching: grading table by grade with half-open point intervals, points rounded to a multiple |
| 2026-11-15 | minor | Teaching: exercise data as equations, editable on the page; variants in the Data panel and on the exercise's tab; grading table one column pair with repeated heading; fewer New Exercise kinds |
| 2026-11-14 | patch | Layout: hidden paragraphs and wholly hidden tables take no room after a full page (no blank last page with ¶ off) |
| 2026-11-14 | minor | Proofing: downloadable thesauri (LibreOffice, licences beside them), clean-room MyThes reader, Thesaurus pane (LO1) |
| 2026-11-14 | minor | Exercises: contextual Exercise and Series ribbon tabs in place of the Exercise Properties pane |
| 2026-11-14 | minor | CAD: printed underlay counts in the fitted scale; underlay's layers and styles nested and protected; dimension parameters follow the style; parameter button, Dimension line snap, right angles picked in their square, style windows fixed |
| 2026-11-14 | minor | Calculations: unknown alone on the right solved; inverse trigonometric functions in every form (`sin⁻¹`, `arcsin`, built up); exercise data shown only as values written as values |
| 2026-11-14 | minor | Licensing: cargo-deny dependency checks in CI; Microsoft trademark notice; ScanCode audit clean |
| 2026-11-14 | minor | Teaching: inline values deleted whole, edited and shown three ways from the context menu; data already shown left out of the data part |
| 2026-11-14 | trivial | Packaging: `package.bat` to build the Windows packages locally with a double click |
| 2026-11-14 | minor | CAD: Trim/Extend previews, haloed picks for Offset/Fillet/Chamfer/Match; per-end dimension marks; dimension units in the input unit; layer box follows the selection; reference grip keeps the annotative part |
| 2026-11-14 | minor | CAD: every length shown and typed in the input unit; the drawing's unit (mm) no longer shown |
| 2026-11-14 | minor | CAD: grip on a dimension's scaled/annotative reference; lines drawn at their paper width in the editor |
| 2026-11-14 | minor | Teaching: Exercise Properties reorganised, Grading Scale Properties pane, title line with the statement next to the number, typing kept in exercise fields, no nested exercises |
| 2026-11-14 | minor | Calculated tables: rows by subscript (`y_(i+1)`, `–` where there is no row), `Σ` in the total row's first column only, Column Total, whole cell as equation, Calculated Table style |
| 2026-11-13 | trivial | Progress log: SignPath conditions (update check can be turned off, installer privacy page, Code signing policy links) |
| 2026-11-13 | trivial | Progress log: v0.24.0 prepared |
| 2026-11-13 | trivial | Progress log: a value's number stays out of its unit's quotient (`90 km/h`) |
| 2026-11-13 | trivial | Progress log: faster pull request checks (drafts and documentation-only PRs skipped, SonarCloud only on `main`) |
| 2026-11-13 | trivial | Progress log: calculation result lines, one per result, right-aligned for handwriting |
| 2026-11-13 | minor | Scores rows linked to question points (last criterion balances the partials) and the Total Score line (`exercise.totalScore`) |
| 2026-11-13 | trivial | Progress log: the calculation's result line labelled and coloured as the answer |
| 2026-11-13 | minor | Question points right-aligned as `.......... / X pt` with room for the score obtained |
| 2026-11-13 | minor | Phase 5: laboratory uncertainty, four STEM question modes, DSA direct emphasis and digits, exercise bank and master presentation isolation |
| 2026-11-13 | minor | Progress log: Phase 4 scientific and experimental plots (`strix-plot`, `docs/plot.md`) and pagination-invariant completion CAD drawings (`Layer.answer`, `Entity.answer`, Student Preview) |
| 2026-11-13 | minor | Progress log: Phase 3 assessment workflow (continuous multi-variant validation, `exercise.grading` scale & calc tolerances, parametric `strix:expr` & option shuffling/rationales, `exercise.generateVariants`, `exercise.check` pre-flight pane, `file.exportPack`) |
| 2026-11-13 | minor | Progress log: Phase 2 mathematical engine (complete SI prefixes and STEM units, lab statistics/combinatorics and Unicode superscripts, symbolic quadratic/abs solver with domain constraints, Variables pane) |
| 2026-11-13 | trivial | Localization audit serialized with temporary language-pack backends to prevent intermittent CI failures |
| 2026-11-13 | minor | Progress log: Phase 1 foundations (scoped calc options in `.docx`/`.xmath`, unit-aware rounding, 4-language numeric note, quiz data/variants, `exercise.questionMode`, problem question points and 1×1 scores total) |
| 2026-11-13 | trivial | Progress log: sample test; classroom examples in the READMEs, site and social card |
| 2026-11-13 | major | The word-processor plan, headline numbers and WordCraft-era progress log replaced by a reference to WordCraft's roadmap; Strix's next features to be defined |
| 2026-11-12 | trivial | Progress log: question modes (calculation, CAD drawing) |
| 2026-11-12 | trivial | Progress log: CAD arrays spaced three ways, arrays one object |
| 2026-11-12 | trivial | Progress log: marketing aimed at the teacher |
| 2026-11-11 | trivial | Progress log: v0.23.0 prepared |
| 2026-11-11 | trivial | Progress log: Strix objects through Word (.docx keeps them live) |
| 2026-11-11 | trivial | Progress log: upstream WordCraft v0.18.0 merged |
| 2026-11-11 | trivial | Progress log: the Arabic catalog removed again; ODT pictures after an oversized one load |
| 2026-11-11 | trivial | Progress log: interface in English, Italian, German and French only; exercise words in the same four |
| 2026-11-11 | trivial | Progress log: Arabic interface catalog |
| 2026-11-10 | trivial | Progress log: upstream WordCraft main merged up to a42c9eaa (strict export, ODT fixes) |
| 2026-11-10 | trivial | Progress log: upstream WordCraft v0.17.0 merged; proofing is craft-proof |
| 2026-11-10 | trivial | Progress log: master documents marked on the page, Insert in an exercise, styles and numbering written back |
| 2026-11-10 | trivial | Progress log: the release flow in ordered phases |
| 2026-11-10 | trivial | Progress log: v0.22.0 prepared; updates all in File › Info; Customize Keyboard tightened |
| 2026-11-09 | trivial | Progress log: updates, upstream workflow, complete catalogs |
| 2026-11-09 | trivial | Progress log: release and site workflows |
| 2026-11-09 | trivial | Progress log: master documents; exercise page breaks |
| 2026-11-09 | trivial | Progress log: CAD arrowheads and CAD/calculation coherence fixes |
| 2026-10-29 | trivial | Progress log: exercise numbering setting; summary by label |
| 2026-10-29 | trivial | Progress log: delete a whole exercise |
| 2026-10-29 | trivial | Progress log: calculation result layout and complete solution steps |
| 2026-10-29 | trivial | Progress log: save back to .docx and the other editable formats unless the document has Strix objects |
| 2026-10-29 | trivial | Progress log: graph paper follows the text, sits on the bottom margin in whole squares, Follow columns, frame weight |
| 2026-10-29 | trivial | Progress log: CAD Circle split button |
| 2026-10-29 | trivial | Progress log: the exercise title is edited in place |
| 2026-10-29 | trivial | Progress log: CAD frame on by default; scaled and annotative parts of a dimension shown in the editor |
| 2026-10-29 | trivial | Progress log: project site in four languages and the marketing kit |
| 2026-10-28 | trivial | Progress log: upstream tracking through `vendor/wordcraft` |
| 2026-10-27 | minor | Progress log: one-`=` calculations with solving, Σ, calculated tables, number format, Math tab, CAD stage 1 |
