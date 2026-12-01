# Live calculations with units

> **Status:** stages 1–5 done (worksheet with one `=`, symbolic linear/quadratic/`abs` solving and dimensional numeric fallback, Σ/∏, vectors, matrix arithmetic, calculated tables with their own contextual tab, lab statistics and linear regression, number format, working units, checks, `°C`/`°F`, user functions, derivatives and integrals, the Equation tab's structures, Variables pane with unit converter, systems of equations across regions) · **Last updated:** 2026-12-01 · **Change:** matrix arithmetic (see *Structures of the Equation tab*). Before that, systems of equations across regions: equations with several unknowns wait until the equations that follow complete their system, then are solved together (see *Systems of equations*); before that, docs brought up to date (the Math tab's groups, Rounding under Number Display, the Total Row's places, the stages); before that, fixes from a review for bugs (a chosen decimal separator is kept with the document; the calculated-table commands are disabled where tables are never calculated); before that, the structures of the Equation tab read as calculations (bars, determinants, floor and ceiling, roots with a degree, logarithms with a base, limits, cases, reciprocal functions); before that, binomial coefficients written `(n¦k)`, the closed form of a binomial sum (`∑_(k=0)^n▒(n¦k)·x^k·a^(n−k) = (x + a)^n`) and improper integrals (`∫_(−∞)^∞ e^(−x²) dx`); before that, derivatives `f′(a)` and definite integrals `∫_a^b f(x) dx`; before that, unknown alone on the right solved, inverse trigonometric functions in every written form, exercise data shown as values; before that, Phase 2 math engine & Variables pane (`M4`–`M6`): full SI prefix table (`P`, `T`, `da`, `d`, `p`, `f`) and electromagnetism/photometry/chemistry/topography units; STEM functions (`cbrt`, `root`, `log2`, 2-arg `log`, `atan2`, hyperbolic, `sign`, `mod`), combinatorics (`gcd`/`mcd`, `lcm`/`mcm`, `fact`/`n!`, `binom`) and lab statistics (`median`, `var`, `varp`, `stdev`/`std`, `stdevp`, `slope`, `intercept`, `r2`) plus full Unicode superscripts; symbolic degree 1–2 polynomial solver with dimensional Δ check, domain constraints (`t > 0`) and `|u(x)| = c` branching, algebraic dimension inference in numeric fallback, and the **Variables** pane (`view.variablesPane`, Math › Calculation › Variables)

Strix documents hold live engineering calculations, in the spirit of SMath Studio and Mathcad:
you write parameters with units, Strix remembers them, and later equations reuse them, solve
for what is unknown and show results with units, recomputed whenever the inputs change. This
is a Strix feature beyond Word parity; the document stays a normal OOXML package (`.xmath`), so
Word shows the last computed values as ordinary equations and tables.

## Model

A **calc region** is an equation (`InlineObject::Equation`) marked as calculated: `Math::calc`,
saved in the `.xmath` package as `strix:calc="1"` on its `m:oMath` (a Strix namespace listed in
`mc:Ignorable`). The **Calculate** button (Equation tab, Math tab, or `=` beside the equation's
frame) or `equation.calc` turns it on and off. New equations are calculated by default; the
**Always Calculate** preference (`calc.newEquations`) changes that.

A **calculated table** is an ordinary Word table with `TableProps::calc` on (Math › Tables ›
Calculated Table, `table.calc`), saved as `strix:calc="1"` on `w:tblPr`.
Nothing else about the table changes: style, borders and text stay the user's.

Regions and calculated tables are evaluated in reading order (body top to bottom, a paragraph
left to right, tables cell by cell; a calculated table as a whole), like a worksheet. Only
calculated items see each other.

**Recalculation is automatic**: after every command that changes what the calculations read (a
region's text, a calculated table's cells), the document is recalculated, from the engine, so
the CLI and MCP get it too. While an equation is being edited, or the caret is in a calculated
table, it waits until the caret leaves, like a spreadsheet: what is being typed is never
rewritten under the caret. F9 and Update Fields recalculate on demand.

Strix saves calculations live in `.xmath`/`.xmathm` and in Word documents (`.docx`…), which
carry them through Word ([word-round-trip.md](word-round-trip.md)); plus static PDF, PNG, LaTeX,
HTML and Markdown exports. ODT, RTF, plain text and Word XML would lose the regions, so a
document with them isn't saved to those.

## One `=` for everything

Every statement is written with `=`; Strix works out what it means from what is known so far.
A name is **known** when an earlier item defined it; constants (`π`, `e`, `g`) and units (`m`,
`kN`) are known too, except that a name **alone on one side** is unknown whenever it is not a
parameter (`m = 3 kg` defines `m` although `m` is also the metre). An equation waiting for its
system keeps the values its parameters had where it was written (see *Systems of equations*).

| Written | Unknowns | Meaning | Shown |
|---|---|---|---|
| `L = 4.5 m` | `L` | define | as typed |
| `M = q·L²/8` | `M` | define from earlier parameters | as typed |
| `M = q·L²/8 =` | `M` | define and show | `M = q·L²/8 = 30.375 kN·m` |
| `A = 3 m · 5 m =` | `A` | define and show, from data | `A = 3 m · 5 m = 15 m²` |
| `M =`, `M = kN·m` | none | show, in the unit asked for | `M = 30.375 kN·m` |
| `F = m·a` | `a` | **solve** for the one unknown and define it | `F = m·a ⇒ a = 2.5 m/s²` (or under it: Result Layout) |
| `x² + x = 6` | `x` | **solve** symbolically (degree 1–2 polynomial) | `x² + x = 6 ⇒ x = 2` (or both roots / domain-filtered root) |
| `x³ + x = 10` | `x` | solve numerically (higher degree / transcendental) | `x³ + x = 10 ⇒ x = 2 (numerical solution)` |
| `a + b = c` | none | **check**: both sides must agree | as typed, or an error |
| `σ ≤ f_yd` | none | check a comparison (`≤ ≥ < > ≠`) | `σ ≤ f_yd ⇒ 5.4 MPa ≤ 355 MPa ✓` |
| `x + y = 10 m`, later `x − y = 2 m` | `x`, `y` | a **system**: the first waits, the second completes it and both are defined | `x − y = 2 m ⇒ x = 6 m; y = 4 m` |
| `E = mc²` | `E`, `mc` | more than one unknown and nothing completes its system: an ordinary equation | as typed (reported) |

- A number, vector or matrix after `=` with every name before it known is a result to refresh:
  `M = 99 kN·m` becomes `M = 30.375 kN·m`. Units alone after `=` ask for a display unit.
- `:=` still defines (and redefines) explicitly: `x := 2 m`.
- **A definition worked out at once**: `A = 3 m · 5 m =` (or `A := …`) defines `A` and writes
  its value after the last `=`; read back, a stale result is refreshed and a unit asked for is
  kept (`A = 3 m·5 m = cm²` → `150000 cm²`). Only one bare `=` (or a unit, or a stale result)
  may follow: `A = 3 m = 4 m =` and `A = 3 m = =` are errors left as typed; `A = =` and
  `= 3 m =` are not calculations. A product of quantities is never a working unit: only a unit
  as written (`kN·m`, `m/s²`, `1/min`) after `=` or a number sets one, not the `m·5 m` of
  `3 m·5 m`.
- Solving: the unknown is **isolated** symbolically when it appears once (inverting `+ − · /`,
  powers, `√`, `|u(x)| = c` via `±` branching, `exp ln log`, `sin cos tan` and their inverses,
  principal values; the isolated value is kept when it satisfies the equation, a rounding residual
  measured against the equation's terms — `0 kN·m = V·6 m − F·d` with `F = F_2·cos(30°)` leaves
  `1e−15 kN·m` against a zero side), or solved **symbolically as a degree 1–2 polynomial** (`poly_coeffs`) when it
  appears multiple times (`2·x + 3 = x + 7`, `s = v_0·t + 1/2·a·t²`), checking dimensional
  homogeneity of `B² − 4·A·C`, reporting `Δ < 0` explicitly, generating quadratic-formula steps,
  computing both roots `x₁, x₂` and filtering by physical domain constraints (`t > 0`, standalone
  or after `;`, also an interval `0 m ≤ x ≤ 6 m`). Otherwise it is found **numerically**: its dimension is inferred algebraically
  from powers `x^k` and inverse ratios across the equation (plus known quantities), every sign
  change on a logarithmic grid from 10⁻¹² to 10¹² (both signs) is refined by bisection (a sign
  change across a pole is dropped), and secant steps catch roots that touch zero (only where `|f|` has a minimum there: a value
  that merely fades towards zero, `e^(−x) + e^(−2·x) = 0`, is no root). The **smallest
  non-negative root** wins, else the negative root closest to zero. No root: "no value of x solves
  the equation".
- After `⇒` Strix writes the solved value (with Show Steps, the algebra first); on the next
  calculation that tail is replaced, and the unit of its last value, if changed, is kept
  (`⇒ a = mm/s²`).
- An error never stops later items: the region shows `= ⚠` (or `⇒ x = ⚠`) and the message is
  listed by `calc.recalculate`; the statement before `=` stays as typed, whole (a sum keeps its
  limits: `∑_(k=0)^n▒… = ⚠`). Names depending on a failed definition are undefined.
- Identifiers: letters (Latin, Greek), digits, `_` subscripts (`f_ck`, `σ_max`); a subscript
  listing indices, letters and digits between commas, belongs to the name (`q_(1,2)`, a
  trapezoidal load's end), with or without decimal comma. A defined
  parameter wins over a unit of the same spelling, **except right after a number**: there unit
  names are units (ISO 80000: a quantity is a number times a unit), so with a mass `m = 400 kg`,
  `L = 4.5 m` is still metres and `q = 12 kN/m` still per metre. The units after a number run on
  through `·`, `/`, spaces and powers (`9.81 m/s²`, `30 kN·m`) and stop at the first name that
  is not a unit. To multiply by a parameter spelled like a unit, put it first or use brackets:
  `L·2 kN`, `(2 kN)·L`, `2·m`. The same holds after numbers alone — a vector of numbers or a
  power of numbers (`[4; 5; 6] m`, `10^3 m`) — and after a written quantity and `/`
  (`(12 kN)/m`, the linear text of a stacked `12 kN` over `m`, is per metre).
- After `=`, units alone ask for a display unit, except a **defined parameter alone of the
  other side's kind**: with `A = 0.5 m²`, `b·h = A` checks against `A` (not "in amperes"), and
  with `N = 12 kN`, `F_1 + F_2 = N` is a check. A parameter of another kind leaves the request
  alone (`m := 3`, `1 km = m` shows metres).
- **The unknown alone on the right** of a formula is solved like one on the left: with `h` and
  `r` defined, `h·r = A` shows `h·r = A ⇒ A = 1.5 m²`; with Show Steps the formula is turned
  round first, as an isolation step, then substituted:
  `h·r = A ⇒ A = h·r = (2 m)·(0.75 m) = 1.5 m²` (on lines: `A = h·r`, `A = (2 m)·(0.75 m)`,
  `A = 1.5 m²`). A name spelled like a unit (`A`, `S`) is that unknown when the formula is of
  another kind (an area is not amperes); with a formula of the unit's kind (`h·r = cm²`), data
  (`1 = kN`) or a parameter alone (`L = s`) before `=` it is still a unit to show the result in.
  Data written the other way round (`0.75 m = r`) simply define.

### Systems of equations

An equation with **several unknowns** (`x + y = 10 m`) is not an error: it **waits**
(`crates/calc/src/system.rs`). The equations after it that share one of its unknowns, directly
or through one another, make up its **system**; as soon as the system has as many equations as
unknowns, they are solved together, every unknown is defined, and the values are written after
the equation that completed it, in the number format and units of a single unknown:

```
x + y = 10 m
x − y = 2 m ⇒ x = 6 m; y = 4 m
z = x·y = 24 m²
```

- With Result Layout on lines each unknown has a line of its own under that equation
  (`x = 6 m`, `y = 4 m`). Read back, the unit written for each value is kept
  (`⇒ x = 600 cm; y = 4 m`) and a stale value is refreshed.
- **What an equation reads is fixed where it is written.** A waiting equation keeps the values
  of the parameters it reads (an element `r_1` keeps the value it read, whatever `r` or a later
  `r_1 := …` become), and the user functions it
  calls (opened into their bodies, arguments in place of parameters: a sum's own variable is
  renamed, to a name its operand doesn't use, when an argument reads its name), as they were
  there: with `d := 10`, `x + y = d`, `d := 20`, `x − y = 2` the system is solved
  with `d = 10` (`x = 6; y = 4`). A name with no value there that is defined before the system
  is complete is no longer an unknown: `a + b + c = 6`, `c = 3`, `a − b = 1` is a system of two
  (`a = 2; b = 1`). A name is an unknown only of the equations that read it without a value.
- **An equation of one unknown** that completes a waiting system (or brings it to more
  equations than unknowns) belongs to it: `x + y = 10`, `2·x = 4` shows
  `2·x = 4 ⇒ x = 2; y = 8`, and the system's errors are its errors too (`0·x + y = 1`,
  `2·y = 4` contradict each other). One that doesn't complete it is solved alone, as ever
  (`x + y + z = 6`, `x = 1` defines `x`; the system waits on for one more).
- **An equation of names alone** (`x = y`, `a = b + c`) holds no datum (a number, a unit, a
  parameter or a constant such as `π`): it is a relation
  written out, left as typed (underdetermined) while no equation with a datum shares its
  unknowns, but it waits for one: `x + y = 10` and `x = y`, in either order, give
  `x = 5; y = 5`. Relations alone are never solved (`x = y`, `x = −y` stay as typed), and on a
  full waiting list a relation gives its place to an equation with a datum.
- **Dimensions**: each unknown's is deduced from all the equations together, the exponents of
  the base dimensions solved as linear equations (the sides of an equation and the terms of a
  sum have one dimension, a product adds exponents, a quotient subtracts them, a power
  multiplies them, `sin`/`exp`/`ln` take plain numbers): `F + 2 kN/m·a = 10 kN`,
  `F − 1 kN/m·a = 4 kN` gives `F = 6 kN; a = 2 m`, and `x·y = 12 m^5`, `x/y = 3 m; x > 0`
  gives `x = 6 m³; y = 2 m²`. Where the equations leave a choice, the dimensions written in them
  are tried in turn; every choice is checked by evaluating the equations.
- **Linear** systems (each side affine in the unknowns, its coefficients read from the
  expression, a sum with constant whole limits term by term (`∑_(i=1)^2▒x` is `2·x`), so a
  large constant term never swallows them: `x + y = 1e20`, `x − y = 0` gives
  `5·10^19` each) are solved by Gaussian elimination with partial pivoting, rows and columns
  scaled first. Equations that contradict each other (`x + y = 1`, `x + y = 2`; also before the
  system is complete, `x + y + z = 1`, `x + y + z = 2`) are an error on each of them ("the
  equations in x, y contradict each other") and define nothing. Equations that are not
  independent (`x + y = 1`, `2·x + 2·y = 2`) say so and keep waiting.
- **More equations than unknowns** is an error on each equation of the system ("overdetermined:
  3 equations for 2 unknowns…"), or "contradict each other" when they disagree: nothing is
  defined. That is what follows two dependent equations and a third (`x + y = 1`,
  `2·x + 2·y = 2`, `x − y = 0`): the extra equation is to be removed.
- **Nonlinear** systems are solved by damped Newton steps (Levenberg–Marquardt) from a bounded
  set of starting points (each unknown's working unit times 1, 10, 0.1…, in a few sign
  patterns); the first solution that meets the conditions on the unknowns (`x > 0` before or
  after `;`, as for one unknown) wins, and the result is marked numeric:
  `x² + y² = 25`, `x − y = 1; x > 0` gives `x = 4; y = 3`. A solution where the equations do not
  pin the unknowns down is passed over for the other starting points. To tell, the solution is
  polished by undamped Newton steps; then each equation's derivatives (central differences),
  weighed against how much it moves for a step of 1 % of each unknown, must have full rank,
  entries within the error of their own estimate (two steps compared) counting as zero
  (`x² + y² = 25` written twice, `x + y = 2.1` with `(x + y − 2.1)² = 0` fail), and the Newton
  step still to take must be at rounding level, as at a regular root even close to singular
  (`x + y + 10⁻⁵·(x² − 1) = 2.1` keeps `x = 1`), not about 10⁻⁸, as at a double root, where
  Newton only halves the error each step. At the edge of an equation's domain, where it cannot
  be evaluated on both sides of the solution, the equations are read from the side where they
  are defined, each by the steps that move it by the same amount (so a slope infinite there
  still compares): `sqrt(x − 1) + y = 1.1`, `x + y = 2.1; x < 1.5` keeps `x = 1; y = 1.1`,
  while `x + y = 2.1` with `sqrt(x + y − 2.1) = 0` still says the same twice and defines
  nothing. A slope that goes to zero there (the equation moves faster than the step grows) is
  zero: `x + y = 2.1` with `sqrt(x − 1)·(x + y − 2.1) = 0` defines nothing either; when it is
  the only kind found the system is
  reported as not independent and defines nothing. `x + y = 2.1`,
  `x + y + (x − 1)²·(x − 3) = 2.1` skips the double root `(1, 1.1)` for `x = 3; y = −0.9`.
- While it waits, an equation reports "pending: 2 unknowns (x, y) and 1 equation so far…";
  when the system is solved or fails, the worksheet gives the new outcome of the earlier
  equations (`Worksheet::revisions`), and at the end those still waiting are underdetermined
  (`Worksheet::finish`; `evaluate` applies both).
- **Limits** (constants in `system.rs`): at most 8 equations and 8 unknowns per system (past
  it, "a system of equations takes at most 8 equations and 8 unknowns", on every equation of
  the system, an equation of one unknown that joins it included); 64 equations waiting in a worksheet (an equation that would have to wait past
  it is left as written, a dependent system put back included; one that completes a waiting
  system is still solved, and frees the places); 4096 nodes for an equation once its user functions are opened (past it "the
  calculation takes too many steps", and the sheet goes on); 24 starting points and 60 Newton
  iterations each; one `MAX_STEPS` budget of work for the whole solve. Non-finite
  coefficients, poles and a singular matrix are errors, never a panic.

## Sums, products, ranges and vectors

- `∑_(i=1)^n▒i²`, `∏_(k=1)^5▒k` (Word's linear format; `Σ` works too). The operand spans `·` and
  `/` but not `+ −`: `∑_(i=1)^3▒F[i]·x[i]` is a sum of products. Limits are whole numbers; an
  empty range sums to 0 (product 1). A binomial coefficient in the operand is written `(n¦k)`
  (or `binom(n; k)`).
- **A sum with a closed form shows it.** The binomial theorem is known:
  `∑_(k=0)^n▒(n¦k)·x^k·a^(n−k)` is `(x + a)^n`.
  - *Names without a value*: the sum has no number, and its result is the formula,
    `∑_(k=0)^n▒(n¦k)·x^k·a^(n−k) = (x + a)^n` (no error; nothing is defined). A unit asked for
    after `=` still needs a number, any other sum of unknown names is the error it was, and so
    is a value that breaks the sum (`n = 2.5`) whatever else has no value.
  - *Values known*: the terms are added up as ever (`= 343` with `n = 3`, `x = 2`, `a = 5`), and
    with Show Steps the working goes through the closed form:
    `… = (x + a)^n = (2 + 5)^3 = 343` — shown only when the closed form gives the very value the
    terms add up to. A definition does the same (`y = ∑… = (x + a)^n = (2 + 5)^3 = 343`).
  - *Read back*, the formula after the sum is Strix's own, like any working: once the names have
    values the number takes its place. Another expression after `=` is the user's equation.
  - *The identity written out* (the gallery's Binomial expansion,
    `(x + a)^n = ∑_(k=0)^n▒(n¦k)·x^k·a^(n−k)`, either way round, terms in any order) holds
    whatever its names are worth: it is not an equation with too many unknowns, and nothing is
    reported. With every name known it is checked like any equation.
  - *The shapes recognised* (`crates/calc/src/series.rs`): the sum runs from 0 to the
    coefficient's own `n` (a name, a number, an expression without `k`); the coefficient is
    `(n¦k)`, `binom(n; k)` or the same with `n − k` below; the powers `u^k` and `v^(n−k)` may be
    missing (`∑▒(n¦k) = 2^n`, `∑▒(n¦k)·x^k = (1 + x)^n`) or several (`2^k·x^k`: `(2·x + …)^n`); a
    negative base alternates (`(−1)^k·x^k·a^(n−k)`: `(a − x)^n`); factors without `k` come out
    (`c·(x + a)^n/d`). It holds for whole `n ≥ 0`, which a sum's upper limit is.
- A range `i = 1..5` (or `1…5`) is a vector `[1; 2; 3; 4; 5]`; `∑_i▒…` runs over its values.
- Vectors: `F = [1; 2; 3] kN`, `F[2]` (1-based), arithmetic element by element (a vector with a
  number, or two of the same length), functions element by element; `sum mean len min max` take
  any mix of values and vectors; `∑▒F` sums a vector. A vector holds values of one kind.
- Shown as `[1; 2; 3] kN`; a long vector shows its first 8 values, `…` and the last.
- Limits: 10 000 values per vector, range or sum; 1 000 000 steps per statement, per table and
per numeric solve; 20 000 000 steps per document; a calculated table evaluates at most 64
columns and 100 000 cells.

## Calculated tables

Only a table of the document's body that is not inside another table is calculated. On any
other table (inside a table's cell, in a header, a footer, a note or a text box) the commands
below are disabled and refuse, saying why; a table there that carries the flag from a file can
only have it taken off (`table.calc {"value": false}`).

The first row is the **header**: the calculations the table does are read from it. Turning a
table into a calculated one (Calculated Table, `table.calc`, Data Table, Cells as Equations,
`calc.insertTable`) makes that row its header row (Table Design › Header Row, repeated at the top
of each page); a table whose first row holds values (a table of numbers) gets an empty header
row above them, to write the columns' names and formulas in. A header cell is a column name with an optional unit in square
brackets or parentheses and an optional formula: `L [m]`, `q (kN/m)`, `M [kN·m] = γ·q·L²/8`.
Any other header (`Beam`, `Load case`, empty) is a label column, never read; so is one whose
round brackets hold words, not a unit (`Load (case A)`). A unit in square brackets must be one
(`[kNN]` is reported). A formula needs no name, and its unit can close it: `M = γ·q·L²/8 [kN·m]` and
`= γ·q·L²/8 [kN·m]` (spreadsheet style) both compute the column. Spreadsheet style, the `=` is
hidden text: the header shows `γ·q·L²/8 [kN·m]`, and the `=` appears only while the caret is in
that cell (`LayoutOptions::reveal_hidden`); typing after it, the next calculation shows what was
typed; a table that stops calculating shows the `=` again. A column without a name is not defined after the table and no formula can read it, but
its totals work. A trailing `[…]` is a unit when it holds one and is not written against a
name (`x[i+1]`, `x[m]` index a column; `x [m]` is a unit). A column has one unit: before the `=`
or at the end, not both. In a `[°C]`/`[°F]` column a formula that is a difference of
temperatures (`ΔT [°C] = T_2 - T_1`) shows the difference (60, not −213.15), as statements do.

| Beam | L [m] | q [kN/m] | M [kN·m] = γ·q·L²/8 |
|---|---|---|---|
| B1 | 4.5 | 12 | *41.006* |
| B2 | 6000 mm | 10 | *60.75* |
| Total | | | *Σ = 101.756* |

- **Every cell works out what it is.** A cell holding `=` (or a comparison) is a statement of
  its own, read like a region with the row's values as parameters: `q·L²/8 =` becomes
  `q·L²/8 = 30.375 kN·m`; `= q·L²/8` (spreadsheet style) reads as `q·L²/8 =`; `x = 5 m` defines
  `x` for the rest of the document; `F = m·a` solves. Its value is the column's value in that row
  (for totals and for formulas to its right) when it is a result or defines the column's own
  name. In a formula column such a cell replaces the column formula. Cells are read row by row,
  left to right.
- Data cells are expressions, usually numbers in the column's unit; a cell with its own unit of
  the same kind is converted (`6000 mm` in a metre column). A bare-name column whose cells are
  not all values (`B1`) is a label column.
- Formula cells are overwritten with the formula's value for the row, in the column's unit (or
  with the automatic unit when the header gives none). The formula sees the row's values by
  column name, then the worksheet's parameters. A row whose input cells are all empty is skipped
  (its formula cells are cleared).
- A cell `Σ =` (also `sum`, `total`), `mean =`, `min =` or `max =` totals its column over the
  data rows; its row is not a data row. Under a column of absolute temperatures (`T [°C]`,
  `[°F]`) the sum adds the numbers the column shows, on its scale: 20 and 30 give `Σ = 50`, as
  `mean = 25` averages them (in a statement, where no scale is set, `T_1 + T_2` is the kelvin
  value `596.3 K`).
- **Rows by index.** In a column formula `i` is the row's number among the data rows (1, 2,
  3…) and `n` how many there are (unless a column has that name), and `x[k]` is column `x` in
  data row `k`: `x[i+1]` the next row, `x[i-1]` the one before. Indices wrap round — after the
  last row comes the first, before the first the last — so a polygon closes, as Gauss's method
  wants. Area and centroid of a polygon from its vertices:

  | x [m] | y [m] | a [m^2] = (x·y[i+1] − x[i+1]·y)/2 | s [m^3] = (x + x[i+1])·(x·y[i+1] − x[i+1]·y)/6 |
  |---|---|---|---|
  | 0 | 0 | | |
  | 4 | 0 | | |
  | 4 | 3 | | |
  | 0 | 3 | | |
  | | | Σ = 12 | Σ = 24 |

  then `x_G = sum(s)/sum(a) =` gives 2 m. A column may read its own earlier rows (`c = c[i-1] +
  x`); a row not worked out yet is an error in that cell. A column only read by index does not
  hold a row back when its own cell is empty.
- **Rows by subscript**, as an equation writes them: `y_(i+1)` is column `y` in the next data
  row, `y_(i-1)` the one before, `y_1` the first, `y_n` the last, and `y_i` the row's own value.
  A column may be named for its rows, `y_i`: `y_(i+1)` reads it too. A subscript never wraps
  round: where the row isn't there (`y_(i+1)` in the last row, `y_(i-1)` in the first) the cell
  shows `–` — no data, not an error — and what reads that cell shows `–` too. The totals sum the
  values there are; a column with a `–` is not a vector after the table. A parameter or column
  of that very name (`F_1` defined before the table) stays itself, and `x[i+1]` keeps wrapping
  round (Gauss).

  | i | x_i | y_i | x_i·y_(i+1) |
  |---|---|---|---|
  | 1 | 3 | 3 | *12* |
  | 2 | 4 | 4 | *–* |
  | Σ | *7* | *7* | *12* |

- A dash in an input cell (`-`, `–`, `—`) is no value, like an empty cell.
- **Total Row** (Table Design › Table Style Options › Total Row, also Calculated Table › Rows &
  Columns; `table.look {"totalRow"}`): the last row is the totals row. Its first column
  shows the sign `Σ` (the ordinal column's cell, or a label column's; when the first column is
  summed itself, `Σ = 7`), and each value or formula column's cell shows its sum alone (`7`, in
  the column's unit). A cell written there keeps its own text (`mean =`, `max =`, a label);
  what an earlier calculation left (a number, `Σ = …`, `–`, `⚠`) is written over. It is not a
  data row. Turning it on or off works the table out at once; off, what the calculations wrote
  in that row goes with it (it would otherwise be read as a row of data); a cell that also
  holds something else (a note's reference, a picture) is left as it is.
- **Column Total** (Calculated Table › Rows & Columns; `table.calcTotal {"value"?}`): the
  column at the caret is summed in the total row or not; not summed, its cell there stays empty.
  Summing a column turns the total row on. Saved on the column's header cell
  (`strix:noTotal="1"` on its `w:tcPr`).
- **Ordinal column** (Calculated Table › Rows & Columns › Ordinal Column; `table.calcIndex`,
  saved as `strix:calcIndex="1"` on `w:tblPr`): a first column, column "0", headed `i` (as `i` in a column formula), numbers
  the data rows with something in them 1, 2, 3… (not the header, a totals row or an empty row;
  `strix_calc::ordinals`). The calculations never read it: formulas, totals and a data table's
  row labels (the first column after it) see the table without it. Off, the column goes.
- After the table every complete column is a vector in the worksheet (`sum(M)`, `∑_i▒L[i]`); a
  column with empty cells is not defined.
- Errors stay in their cell (`⚠`) and are listed by `calc.recalculate` with row and column.

### Cells as equations

Calculated Table › Options › Cells as Equations (`table.mathCells`) shows every cell of
a calculated table as an equation: names in italics with true subscripts (`F_k`), units in the
Unit style, the values the table works out written into them. A label (`Support`, `Beam 2`:
words with no digit, `=`, brackets or subscripts) stays plain text; single letters (`A`) are
symbols; units are styled only where a quantity or a column's unit is (`12 kN`, `F [kN]`), every
one in the Unit style: the headers' units in brackets (`A_i [m²]`, `= A_i·x_i [m³]`) and a number
with its unit stuck to it (`500cm`, an equation, not a label) included. Turned
off, the cells are text again. Saved as `strix:calcMath` on `w:tblPr`.

The whole of a cell is its equation's place: a click anywhere in a cell that is an equation
edits that equation, and typing in a cell — empty, or with the caret beside its equation (after
Tab or the arrow keys) — types in its equation (an empty cell gets one first, one undo step with
what is typed). The table's sign `Σ` and a `–` stay words.

### Style

A table that becomes calculated with the default look (no style, or Table Grid) takes the
**Calculated Table** style, added to the document's styles the first time: a grid of thin lines,
the header row bold with a heavier bottom edge (1.5 pt) and the total row with a heavier top
edge (1.5 pt), so names and formulas stand apart from the values and the totals from the rows
they sum. A style the table already has stays; the style can be changed like any other (Table
Design › Table Styles).

### Data tables

A calculated table can name its cells instead of (as well as) its columns: Calculated Table › Options ›
Data Table (`table.calcNames`). Every value is then a parameter named
by its column and its row's label — the first column's text, its letters and digits — joined by
a subscript, one way or the other:

| Support | F [kN] | a [m] |
|---|---|---|
| A | 10 | 2 |
| B | 12 | 0.5 |

- **Column, row below** (`columnRow`): `F_A = 10 kN`, `a_B = 0.5 m`.
- **Row, column below** (`rowColumn`): `A_F = 10 kN`, `B_a = 0.5 m`.

Formula columns, units and totals work as in any calculated table, and the columns stay vectors
(`sum(F)`). A name must start with a letter: a row labelled `1` names `F_1`, never `1_F`. Saved as
`strix:calcNames` on `w:tblPr`.

## Quantities and units

`strix-calc` (L1, pure Rust, no dependencies) holds a quantity as an `f64` SI magnitude plus a
dimension vector over the 7 SI base dimensions. Units: SI base and derived (`m s kg A K mol cd N
Pa J W C V Ω Hz F H T Wb S lm lx`), full SI prefixes (`f p n µ m c d da k M G T P`, with exact
unit match before prefix splitting so `T` is tesla while `THz`/`TW` are tera-, `d` is day while
`dm`/`dL`/`dB` are deci-, and `pF` is picofarad), chemistry and physics units (`atm torr mmHg eV
cal Da u`), topography and mechanics units (`are ha gon/grad arcmin arcsec d/day yr rpm kn`),
common engineering units (`mm cm km`, `t`, `kN MN`, `kPa MPa GPa`, `min h`, `L`, `°` for angles,
`bar`, `kWh`), dimensionless units `%`, `‰`, `ppm`, `°`, `rad`, `gon`, `sr`, and temperatures in
`K`, `°C` and `°F` (see Temperatures). A unit typed in the wrong case gets a hint: "unknown name
KN (did you mean kN?)".

**Units or parameters.** Right after a number a name is a unit (`3 h`, `12 kN/m`, even with a
parameter `m`). After that unit, `·` or a space followed by a defined parameter multiplies by the
parameter: with `s = 3 m`, `2 m·s` and `2 m s` are 6 m² (also in a function's body); in brackets
of units it stays the unit (`2 (kN·m)`), and so does a unit after `/` (`12 kN/m`), a unit raised
(`3 m·s^-1`, `m·s²`) and a unit that makes a named quantity with the units before it: `5 kN·m`
(an energy's dimension), `3 kW·h`, `4 A·h`, `2 N·s`, `Pa·s` stay units whatever `m`, `h` or `s`
are defined. A reciprocal
unit goes after a number either way: `0.0002/K` and `0.0002 1/K` are per kelvin, `3 1/m³` per
cubic metre (`k = 0.0002/K` defines `k`; `K` is no second unknown, as the other side is only
numbers and units: in `F = m·g` with `m` undefined, `m` is an unknown, not the metre). An equation whose last side
reads parameters and one letter that is none (`tan(α) = d/h` with `h` defined) is an equation in
that letter, not "in days per hour"; after a name alone (`v = m/s`) or after a result
(`v = d/t = m/s`) the units stay a request.

**Names with nested scripts.** A subscript of a subscript, `V_A_pl` (which a built-up equation
gives back as `(V_A)_pl`), is one name. So is a subscripted name with a superscript of letters
written against it, `Z_RT^S`: where a parameter of that name is defined, or alone before the
first `=` when neither `Z_RT` nor `S` is a parameter; otherwise it is a power (`x_1^n`).

**Shares and dimensionless units.** A plain number asked for in `%`, `‰`, `°` or `gon`
(`p = 0.5 m/(50 m) = %`) keeps that unit wherever it is shown again: `p =`, the results summary,
an inline value (`1 %`, not 0.01). A share written out of a number is a number: `1835000·10%`
is 183500; a parameter in % times a number stays in % (`2 p = 30 %`), an angle stays an angle.
An inline value `{{p -> 1}}` shows a plain number.

### Temperatures

`°C` and `°F` (also `℃` `℉`, and the ASCII spellings `degC` `degF`) sit beside the kelvin.
Temperatures are held in kelvin; the rules:

- **A number written in °C or °F is an absolute temperature**, converted with the scale's
  offset: `20 °C` is 293.15 K, `68 °F` is 293.15 K (= 20 °C), `-40 °F` = `-40 °C`. Also a
  vector (`[0; 100] °C`) and a number in a `[°C]` table column.
- **Inside a compound unit, or with no number, a degree is its size only**: `4.2 kJ/(kg·°C)` is
  4200 J/(kg·K), `3 °C/min` is 0.05 K/s. So is one degree in a denominator:
  `0.0002/(1 °C)` is 0.0002 K⁻¹, not divided by 274.15 K; any other number is a temperature
  (`p·V/(25 °C)` is divided by 298.15 K).
- **Absolute − absolute is a difference**, shown in K: with `T_1 = 20 °C` and `T_2 = 80 °C`,
  `T_2 - T_1 = 60 K`. A difference times or over a number stays a difference (`2·ΔT = 120 K`).
- **Absolute ± a difference (or a value in K) stays absolute**: `T_1 + ΔT = 80 °C`,
  `T_1 + 5 K = 25 °C`. `min max mean abs round` keep the kind of their arguments
  (`mean(T_1; T_2) = 50 °C`). Anything else (`T_1 + T_2`, a value written in K) is a plain kelvin
  value.
- **Display**: an absolute temperature shows in the working unit (the last temperature unit
  written: `°C` after `T = 20 °C`), else in the unit it was written in. The kelvin after the
  result of a difference or of a kelvin value (`ΔT = T_2 - T_1 = 60 K`, which they show by
  themselves) is no such unit written: only after an absolute temperature (`T = K`) does it turn
  the working unit to kelvin. Asked for after `=` (`T = °F`) it
  converts with the offset. Differences and kelvin values never take a °C/°F
  offset by themselves: they show in K (or a K working unit). A kelvin value asked for in °C is
  read as absolute (`300 K = °C` gives 26.85 °C); a difference asked for in °C is a difference
  (`ΔT = °C` gives 60 °C).
- How a parameter was written is remembered with it, like the dimensionless units, so the kind
  follows names through later statements. Checks compare in the left side's unit
  (`T_1 ≤ 30 °C ⇒ 20 °C ≤ 30 °C ✓`); worked steps never convert temperatures to one unit.

**Units are set apart.** In calculated equations every unit (`m`, `kN·m`, `°`, `%`, with its
power: `s²`) is upright (ISO 80000) and coloured with the **Unit** character style (`MathUnit`,
"Unità di misura", teal by default: change its colour in the Styles pane and the next
recalculation follows), after a thin space from its number (`300 mm`). Only names that are units
there count: a parameter `m` is not coloured as the metre. Generated exercise data use the same
style.

**Dimensionless units are kept.** A plain number carries no unit, so Strix remembers the one
written: `α = 30°` shows `α = 30°`, `p = 15 %` shows `15 %`. Results inherit it from their parts
(`90° − α` → `60°`, `2·p` → `30 %`, `1 + p` → `115 %`, `acos(0.5)` → `60°`); `sin(α)` and a ratio
`α/β` are plain numbers. A table column `[%]` reads `15` as 15 % and `15 %` as itself. Asking for
a unit converts as usual (`α = rad`).

**Display unit**, in order: the unit asked for after `=`; the **working unit** of the result's
kind, which is the last unit written for it (in a definition, a requested display unit or a
table header: after `b = 300 mm`, lengths show in mm); else a coherent SI unit from a small
preferred table (`N`, `Pa`, `J`, `W`, `N/m`, `m/s²` …) with an engineering prefix for force,
pressure, energy, power and electrical units (`kN`, `MPa`, `kJ`), else base units. Torque has
the dimension of energy and shows in `J` unless `N·m` is asked for.

**A factorial before `=`.** A `!` written against what is before it is the factorial, and an
`=` after it is the statement's: `5!=`, `c=5!=` (an equation built up has no spaces) show
`5! = 120`, and `n!=120` is `n! = 120`. Not equal is `≠`, or `!=` set apart from what is
before it (`a != b`); in an equation write `≠`.

Precedence, loosest first: comparisons; `+ -`; explicit `* · × /` (left to right); unary minus;
implicit multiplication; postfix `!` and `^` / Unicode superscripts `⁺⁻⁰¹²³⁴⁵⁶⁷⁸⁹` (right to left).
So `12 kN/m` is (12·kN)/m and `2 kN/4 m^2` is 500 Pa, while `1/2 m` is 1/(2 m). Typing `*` in an
equation writes the multiplication dot `·`. Limits: 4096 characters, nesting depth 64, 512 terms.

Functions: algebraic and trigonometric (`sqrt cbrt root(x; n) abs sign mod(a; b) exp ln log2
log(x; base) sin cos tan asin acos atan atan2(y; x) sinh cosh tanh asinh acosh atanh min max
round floor ceil trunc`; see *Inverse functions* below), combinatorics and integer arithmetic (`gcd/mcd lcm/mcm fact/n!
binom(n; k)`, the coefficient also written as an equation writes it, `n` over `k` in brackets:
Word's `(n¦k)`, Equation › Bracket › Binomial Coefficient; it is shown the way it was written),
and laboratory statistics and linear regression (`sum mean median var varp
stdev/std stdevp len slope(X; Y) intercept(X; Y) r2(X; Y)`); `π`/`pi`, `e`, `g` (standard gravity)
are predefined. Numbers: `1.5`, `2e-3`, and `1,5` when the document is calculated with decimal
commas.

**Decimal separator.** Numbers are written with a decimal point, whatever the document's
language (exercise data, drawings and plots are written with the point too).
`calc.recalculate {"decimalComma": true}` chooses decimal commas for the document: the choice
is kept with it (in its calculation options, `decimalComma`, saved in `.xmath` and `.docx`) and
every later calculation reads and writes with it, so what one calculation wrote the next one
reads (`b = a·3 = (2,5 m)·3 = 7,5 m`). With commas a number may be typed either way (`2,5` or
`2.5`) and function arguments are parted by `;` (`max(1; 2,5)`; a comma that no number takes
still parts them, `max(a, b)`); with points `2,5` is not a number.
`{"decimalComma": false}` goes back to the point (the results written with commas are read
once more as written, then rewritten); `calc.options {"scope": "document", "reset": true}`
takes the choice off with the document's other options, without rewriting what stands.
**Its limit**: the separator does not follow the document's language by itself.

### Inverse functions

The inverse trigonometric and hyperbolic functions are `asin acos atan asinh acosh atanh`;
`arcsin arccos arctan` and `arsinh arcosh artanh` (or `arcsinh arccosh arctanh`) are the same
functions. They may also be written with the power on the function's name, as on paper and in a
built-up equation: `sin⁻¹(x)`, `sin^-1(x)`, `sin^(-1)(x)`, and `sin^(−1)⁡(x)` or `sin^(−1)⁡x`
(Word's function application, U+2061, before the argument), likewise `cos⁻¹ tan⁻¹ sinh⁻¹ cosh⁻¹
tanh⁻¹`. So `α = sin⁻¹((R − r)/(R + r))` with `R = 3 m`, `r = 1 m` gives `α = 30°`. Angles come
out in degrees, like every angle a calculation shows (`asin(0.5) = 30°`); the hyperbolic inverses
give plain numbers.

Steps and solutions write the inverse with an `a` before the function, however it was typed:
`α = sin⁻¹((R − r)/(R + r)) = asin⁡(((3 m) - (1 m))/((3 m) + (1 m))) = 30°`, and solving
`y = sin(α)` gives `α = asin⁡(y)`; `atan`, `acos`, `acsc`, `asinh`… likewise, also in messages
("asin is not defined there"). A statement typed as text keeps `atan(…)` as written.

A positive whole power on the name is a power of the result: `sin²(x)` is `sin(x)²`
(`cos²(x) + sin²(x) = 1`). Other powers on a name are errors (`sin^-2(x)`: write `(sin(x))^-2`),
as is `⁻¹` on a function without an inverse here (`ln⁻¹`: write `exp`). Anywhere else `⁻¹` is a
power: `x⁻¹`, `x^-1`, `sin(x)^-1`, `60 min^-1`.

### Structures of the Equation tab

What the Equation tab's galleries build is read as it is written in linear format
(`crates/calc/src/structures.rs`; every template is filled in and calculated, or listed as
notation, in `crates/engine/tests/gallery_calculations.rs`):

- **Bars**: `|x|` (built up: `├|x|┤`) is the absolute value, `‖v‖` the length of a vector (of a
  number, its absolute value), with the unit of what is inside (`‖F‖ = 5 kN`).
- **Floor and ceiling**: `⌊2.7⌋ = 2`, `⌈2.1⌉ = 3`.
- **Brackets**: `{…}` groups like `(…)`, and so does `[…]` round an expression
  (`{[(2+3)·4−1]·2+2}/8 = 5`). One value alone in square brackets is still a vector of one
  element (`[5]`, `[5 kN]`, `[x]`).
- **Roots with a degree**: `√(3&27) = 3` (the degree first, as the radical is built), `∛27`,
  `∜16`; the degree may be an expression, the radicand a quantity (`√(3&V)` with `V = 8 m³` is
  `2 m`).
- **Logarithms with a base**: `log_2⁡8 = 3`, `log_(a+1)⁡x`, `log_3(81)`; solved like any function
  (`3 = log_2⁡x ⇒ x = 8`).
- **Reciprocal functions**: `csc sec cot` and `csch sech coth`, with their inverses written
  `csc⁻¹`, `csc^(−1)⁡x`, `arccsc`, `acsc`… (`cot⁻¹` gives the angle between 0° and 180°). A pole
  is a division by zero (`cot(0)`, `csc(180°)`). The Italian names are read too: `sen tg cotg
  cosec arcsen arctg senh tgh`. They do not propagate an uncertainty (use `val()`).
- **A function's name without an argument is a name**: `det = a·d − b·c`, `sec = 3` define and
  read `det` and `sec` like any other; `arcsec` after a number is still the second of arc.
- **An applied function** (`sin⁡x`, Word's function application U+2061) takes its operand up to
  its power, as before; a number also takes its unit or the one factor it is the coefficient of
  (`sin⁡30°`, `cos⁡2x` is `cos(2·x)`). What follows a name multiplies the function: `sin⁡α L` is
  `sin(α)·L`.
- **Limits**: `lim┬(x→a)⁡…` (also `lim_(x→a)`), from one side with `x→a^+`, `x→a^-` (`a⁺`, `a⁻`),
  at `∞` and `−∞`; the value tended to may carry a unit (`lim┬(h→0 s)⁡〖(s(2 s+h)−s(2 s))/h〗`).
  Numerical (`crates/calc/src/limits.rs`): each side is extrapolated from samples at
  `h = 2⁻², …, 2⁻¹¹` (Neville), else approached at `h = 10⁻¹, …, 10⁻¹²`, with `h` in SI units
  scaled by `|a|` (at least 1); the two sides must agree, and a side where the function is not
  defined takes no part. A limit that is infinite, differs from side to side or does not settle
  is an error with its reason, never a number. At infinity the samples are even whole numbers
  (`±2ᵏ`, `±10ᵏ`), so the value found is also looked for at an odd number and at one that is
  not whole: `cos(2·π·x)` and `(−1)^n` do not settle. The side may follow a value with its
  unit (`t→0 s^+`). **Its limits**: an error at one of the samples
  (a pole exactly there) fails the limit, and a function that varies on a scale much smaller
  than 1 SI unit is sampled too coarsely.
- **Matrices** use `&` between cells and `@` between rows. Define `A = ■(1&2@3&4)`
  and `B = ■(5&6@7&8)`. Then `A + B = ■(6&8@10&12)` and `A·B = ■(19&22@43&50)`.
  Addition and subtraction require the same shape and dimension. In a matrix product, the
  number of left columns must match the number of right rows. A scalar can multiply a matrix
  on either side, and a matrix can be divided by a nonzero scalar (`A/2`), which also supports
  trailing units with a denominator such as `K = ■(2&-1@-1&2) kN/m` or `R = ■(1&0@0&1) 1/m`.
  A matrix times a vector returns a vector (`F = ■(1&2@3&4) kN`, `F·[2; 3] = [8; 18] kN`).
  Products and quotients combine the operands' units.
- `A^T = ■(1&3@2&4)` swaps rows and columns and keeps their unit; `^T` also works inside
  compound expressions (`C = A^T·B`, `(A·B)^T`) and stays `^T` in steps even when a parameter
  `T` is defined. `A^(-1)` inverts a nonsingular square matrix and gives its reciprocal unit
  (`A^(-1)·b` solves `A·x = b`). `det(A)`, `det(■(…))` and `|■(1&2@3&4)|` give the
  determinant. Its unit is the matrix unit raised to the number of rows. Whole cells give a
  whole determinant. Other cells keep their scale, including cells in µm.
- A matrix has at most 8 × 8 cells of one dimension. A literal with one row or one column
  continues to read as a vector (`■(6@3@2) = [6; 3; 2]`). Use `val()` on an uncertain
  entry or operand to keep just its nominal value before matrix arithmetic. A vector on the
  left (`v·A`) and determinant bars on a matrix name (`|A|`; use `det(A)`) are not supported.
- **Cases**: `{█(−x,&x<0@x,&x≥0)┤`, each value followed by its condition (`<  ≤  >  ≥  =  ≠`,
  several at once as in `0≤x≤2`, or `otherwise`); the first case whose condition holds is the
  value, and the others are not evaluated, so a case may be undefined where it does not apply.
  Usually the body of a function, `f(x)={█(…)┤`, then called, integrated or taken to a limit.
  With decimal commas the comma after a value still separates it from its condition. The steps
  write several comparisons at once as they are read (`0≤1≤2`).
- **Accents** belong to their letter: `x̅`, `v⃗`, `ẋ` are names.
- **Subscripts as indices**: `x_i` under a sum or product over `i` is the element `x[i]` of the
  vector `x`, and `x_2` (or `x_k` with `k` a whole number) its element when no such name is
  defined; a name defined with that subscript (`F_1 = 7 kN`, `v_i = 2`) is always itself.

### User functions

- **`f(x) = 2·x + 1` defines a function** (`:=` works too); later `f(3) =` shows `f(3) = 7`.
  Several parameters: `g(a, b) = a·b` (`;` separates them too). Units flow through:
  `A(b, h) = b·h`, then `A(2 m, 3 m) = 6 m²`. Calls go anywhere a value goes: `f(3)^2`,
  `2·f(x) + 1`, `f(f(2))`, `∑_(i=1)^3▒f(i)`, element by element on vectors (`f([1; 2; 3])`).
- **What is a definition**: a name, then brackets holding plain names only (distinct), then `=`
  and a body. It is never an equation to solve, even with the parameters unknown. Anything else
  is an ordinary statement: `a(b + 1) =` and `a(3) =` are products, `sin(α) = 0.5` (a built-in
  function) is an equation, `f(3) = 7` a check. To solve an equation in a function, put the
  call on the right: `7 = f(y) ⇒ y = 3`; with units, the unknown takes the dimension the body
  gives it (`0 kN = T(x_1) ⇒ x_1 = 3 m`). With steps the call is opened into the function's
  body first (`0 kN = V_A − q·x_1`), then solved with its algebra as any equation
  (`q·x_1 = V_A`, `x_1 = V_A/q`, the values, the result); only what the algebra cannot solve is
  found numerically. A call shown in a unit (`M(x_0) = kN·m`, `x_0` known)
  is a call, never a constant function.
- **Names in the body**: the parameters shadow the worksheet's parameters (and units: in
  `A(b, h) = b·h`, `h` is the parameter, not the hour; after a number a unit stays a unit).
  Every other name is read from the worksheet **when the function is called**, so
  `f(x) = k·x`, `k = 3`, `f(2) =` gives 6, and redefining `k` later changes later calls. A `∑`
  variable or a table column of the caller is not seen inside the body.
- After `f(x) = …` a name `f` followed by `(` is a call (even when `f` is also a unit, like `m`);
  `f` alone is still a parameter or unit. A later definition of `f` replaces it from there on;
  one that fails to parse undefines it. The built-in functions cannot be redefined.
- Limits: calls nest at most 32 deep (`MAX_CALL_DEPTH`; `f(x) = f(x)` stops with "functions call
  each other too deeply"), evaluation as a whole nests at most 640 deep, so recursion ends with
  an error, never a stack overflow; the step budgets bound the work of calls fanning out. A call
  with the wrong number of arguments is an error ("g takes 2 arguments, not 1").

### Derivatives and integrals

- **`f′(a)`** is the slope of the user function `f` at `a`, **`f″(a)`** its second derivative
  (also typed `f'(a)`, `f''(a)`, or built up as `f^′`). The function takes one variable; units
  follow (`s(t) = a·t^2`, `s′(2 s) = 12 m/s`). A derivative is a value like any call:
  `m = f′(1)`, `t(x) = m·(x - 1) + f(1)`, and it can be solved for: `0 = f′(x); x < 0 ⇒ x = -1`.
  `f′(x) = …` defines nothing (it would be a function named `f′`).
- **`∫_a^b f(x) dx`** is the definite integral (Word's `∫_a^b▒〖f(x) dx〗`, also `d x` or
  `ⅆx`); the integrand runs up to its differential, so `∫_0^1 x^2 + 1 dx` is the integral of
  the sum. Built from that text (`calc.insert`), the operand after a space stays outside the
  operator, as Word builds it, and the equation reads `∫_0^1▒()x^2+1dx`: an empty operand is
  read past, for `∑` and `∏` too (`∑_(i=1)^3 i²`). The variable is bound, as in `∑`; the limits may carry units, and the result's unit
  is the integrand's times the variable's (`∫_(0 s)^(2 s) a·t dt = 6 m`). An integral without
  limits (`∫ f dx = F`) stays an ordinary equation.
- **Improper integrals**: a limit may be `∞` or `−∞` (`+∞` too):
  `∫_(−∞)^∞ e^(−x²) dx = 1.772` (√π), `∫_0^∞ e^(−x) dx = 1`, `∫_1^∞ 1/x² dx = 1`. A limit at
  infinity takes the other limit's unit (`∫_(0 s)^∞ e^(−t/τ) dt` with `τ = 2 µs` is `2 µs`);
  with both infinite the variable is a plain number. The limits the other way round change the
  sign. An integral that does not settle is an error, not a number: "no finite value found for
  the integral: it may not converge" (`∫_1^∞ 1/x dx`, `∫_0^∞ sin(x) dx`; also one that converges
  too slowly to be found, `∫_0^∞ sin(x)/x dx`), or the integrand's own error when it overflows
  (`∫_0^∞ e^(x²) dx`). `∞` is only a limit of an integral: anywhere else (`x = ∞`,
  `∑_(k=0)^∞`, `2·∞`) it is an error, "∞ is not a value".
- How: the range is taken decade by decade from the finite limit (from 0 with both infinite),
  10⁻⁹ to 10⁹ in SI units, three pieces per decade (from 1, 2 and 5), so an integrand that lives
  at any such scale is seen (a time constant in microseconds, a bell a thousand wide, a normal
  distribution with `μ = 500`, `σ = 1`), then the tail with `x = 10⁹/s` mapped onto a finite
  interval; each piece adaptively, and the whole must settle to 10⁻⁶ of its value.
- **Its limit**: the integrand is sampled, so a peak much narrower than its distance from the
  finite limit (`e^(−(x − 10⁵)²)`) can fall between the samples, and the result is then too small
  or 0 **without an error**. Put the limits near the peak (`∫_(10⁵ − 10)^(10⁵ + 10)`).
- Both are numerical (`crates/calc/src/calculus.rs`): central differences with a Richardson
  step that shrinks until two estimates agree (a function that varies over microseconds is
  differentiated at its own scale); adaptive Gauss–Kronrod 7–15 up to 200 intervals with a 10⁻¹⁰ relative tolerance, whose
  nodes never touch the limits (`∫_0^1 1/√x dx = 2`). Results keep 10 significant digits, so
  `f′(1)` of `x²` is `2`, not `1.9999999999`. A definite integral between finite limits that
  does not settle either (`∫_0^1 1/x dx`) is the same error as an improper one, not a number.

**Composed units for structures.** A result that is a force times a length to a power keeps
the units it is written in, force first: `F·a` with `F` in kN and `a` in m is `24 kN·m` (a moment,
not `24 kJ`), `q·L²/8` is in kN·m, `γ·t` in kN/m², a line load in kN/m. Other compounds take the
derived unit (`2 kg·a` is `6 N`, `F/m` is `2.5 m/s²`), a unit asked for after `=` (`= Pa`) or a
working unit written for the kind wins.

## Hidden calculations

`calc.hide` (Math › Calculation › Hide Calculation) hides the calculation at the caret: it stays
in the calculation (later statements read what it defines) but isn't printed, for coefficients
and service steps. It is Word's hidden text on the equation, and on its paragraph when the
equation is alone there, so the line takes no room while hidden text isn't shown and shows with
Show All (¶). The equation keeps the choice in its own options (`hidden`), saved with it; every
recalculation puts the hidden text back, never takes off hidden text chosen otherwise. The same
command shows it again (`{"value": false}`).

## Number format

Set on the Math tab (Number Display: More/Fewer Digits, Rounding, Scope) or with `calc.options`;
resolved through the hierarchy **Equation > Exercise > Document > Preferences**. New documents
inherit their document options from Preferences (`calc_digits`, `calc_count`, `calc_zeros`,
`calc_steps`, `calc_layout`); opened `.xmath` and `.docx` documents use their own saved options
(`customXml/strixObjects.xml` in Word packages). Pass `"scope": "equation" | "exercise" |
"document" | "prefs"` (and `"reset": true` to clear an override) to `calc.options`, `calc.steps`
or `calc.layout`.

- **Digits** (default 3) with **Automatic** count: decimal places for |x| ≥ 1, significant
  digits below 1 (`30.375`, `0.0035`, `0.123`). **Decimal Places** always counts decimals
  (`0.0001` with 2 → `0`); **Significant Digits** counts significant digits (`1234.5` with 2 →
  `1200`).
- Rounding is half away from zero on the shortest decimal form, capped at 15 significant digits
  (`2.675` → `2.68` with 2 decimals). `round(x; n)`, `floor(x; n)`, `ceil(x; n)` and `trunc(x; n)`
  are **unit-aware**: with 1 or 2 arguments they round in the value's display or working unit
  (including `°`, `%`, engineering/written multiples such as `cm` or `km`, and affine temperatures
  `°C`/`°F`), then convert back to coherent SI while keeping the unit hint (`round(30°; 0) = 30°`,
  `round(20.6 °C; 0) = 21 °C`); a 3rd unit argument `round(x; n; unit)` rounds in that explicit
  unit (`round(alpha; 1; °)`).
- **Rounding step** (`calc.options {"step": 0.05, "stepMode": "up"}`, for an equation, an
  exercise or the document; not in preferences): the result goes to a multiple of the step in
  the unit it is shown in (0.05 m, or 0.05 cm when shown in cm, 0.05 % for a share in %),
  `nearest` (halves away from zero), `up` (per eccesso, towards +∞) or `down` (per difetto,
  towards −∞), and shows as many decimals as the step (`t = 0.37 m/2 = 0.2 m` up, `0.15 m`
  down). The value defined is the rounded one: later statements and their steps read it
  (`2·(0.2 m)`). Data, numbers and units defined without a result shown (`ν = 0.33`,
  `α = 0.0002/K`, `L = 4.12 m`), are kept as given; what is worked out from them is rounded. The step is an exact decimal (0.45 m/3 is 0.15 m either way). `"stepMode"`
  alone turns a wider scope's step round; `"step": "none"` takes it off. Temperatures in °C/°F
  and vectors are not rounded to a step.
- **The result of one calculation** (Math › Number Display › Result, or `calc.result`): with the
  caret on a calculation that shows a result after `=`, its unit is chosen among those of its
  quantity (a volume: `mm³ cm³ mL dL L dm³ m³`; `calc.resultInfo` lists them) and written after
  the `=` as if typed: `V_e = (260 cm + 20 cm·2)·(1.0 m)·(230 cm + 20 cm) = 7.5 m³` becomes
  `… = 7500 dm³`, read back and saved as any unit asked for; **Automatic** (`"unit": "auto"`) shows
  it in the automatic unit again (a result shown keeps the unit it is in when read back). A unit of another quantity is refused. The same menu gives the result its
  own **decimal places** (`"decimals": 2`, or `"auto"` for the document's), **rounding step** in
  the unit shown (`"step": 0.05`, `"none"`) and **direction** (`"stepMode"`: nearest, up per
  eccesso, down per difetto): the equation's options, as `calc.options` with
  `"scope": "equation"` sets them; **Rounding as the Document** (`"reset": true`) takes them off
  and keeps the unit. Datums (`L = 4.12 m`), checks and equations without a result have none.
- The automatic prefix is chosen on the number as shown: `999999.9996 Pa` shows `1 MPa`, never
  `1000 kPa`.
- In an equation a unit's quotient reads inline, as ISO 80000 writes units (`(12 kN/m)·…`, a
  linear fraction), while the formula's own fractions stay stacked.
- A value's number stays out of its unit's quotient: `v = 90 km/h` reads `90 km/h`, the number
  times the unit, never `90 km` stacked over `h`. The number keeps the formatting it was typed
  with, and only a well-formed one is taken out (`90`, `−9.81`, `2,5`; not `3-`); `1/s`, with no
  unit over the bar, stays a fraction.
- Trailing zeros are dropped unless **Show Trailing Zeros** (`2.500`).
- A sum or a difference smaller than 10⁻¹³ of its larger term is the rounding of binary numbers
  and is 0: `0.1 m + 0.2 m − 0.3 m = 0 m`, a moment that balances is `0 kN·m`, never
  `1.819·10^-14 kN·m` (`crates/calc/src/eval.rs`, `CANCELLED`). Each addition is measured
  against its own two terms, so the rounding a large term leaves in a sum that goes on with small
  ones can stay (`(10^6 + 0.1) − 10^6 − 0.1`): measured against the whole sum, a true small value
  written after large terms that cancel exactly (`10^6 − 10^6 + 10^-8`) would be taken for one.
- With **Decimal Places** a substituted value keeps the digits past them (`(5·10^-4 kN/mm)` with
  3 decimals, never `(0.001 kN/mm)`), so a step never reads a value it doesn't compute with;
  the results are rounded to the decimals.
- Scientific notation `1.235·10^9` at or beyond 10⁷, and below 10⁻³ except with Decimal Places.
  Read back as a stale result it is skipped with its exponent in brackets too (`1.2·10^(-5)`,
  as an equation built up writes it).

## Solution steps and layout

**Show Steps** (`calc.steps`, Math › Number Display, on by default) shows how each result was found:

| Statement | Steps |
|---|---|
| a formula: `M = q·L²/8 =`, `M = q·L²/8`, `q·L²/8 =`, `A := …  =` | the values substituted (with their units, one unit per kind), the result |
| solved symbolically: `F = m·a` | each step of the algebra isolating the unknown (one inversion each: `π·d² = 4·A`, `d² = 4·A/π`, `d = √(4·A/π)`; the terms without the unknown cross over together, in one step, leaving only the monomial holding it, a zero left out: `0 kN·m = V_A·4.5 m − q_1·3 m·1.5 m + F_2·1 m` gives `V_A·4.5 m = q_1·3 m·1.5 m − F_2·1 m` at once; powers, roots, `exp ln log`, `sin cos tan` and their inverses likewise), then the substitution and the result |
| solved numerically: `x³ + x = k` | the equation with its values (`x³ + x = 10`), the result, and the note in the block's language: `(numerical solution)`, `(soluzione numerica)`, `(numerische Lösung)` or `(solution numérique)` |
| a call of a user function: `M(6 m) =` | the call opened into the function's law with its argument (`V_A·6 m − F_1·(6 m − 1 m)`), the values substituted, then each term of a sum worked out (`167.321 kN·m − 150 kN·m`) when one is more than a value alone, the result; a law that is a value alone has no steps |
| a check: `σ ≤ f_yd` | the two sides' values and ✓ or ✗ |

A quantity divided by a number keeps its parentheses in every step, also as a product's last
factor: `q·6 m·(6 m)/2` stays so when the terms move (written `q·6 m·6 m/2` it would read, and be
set, as `6·m/2`); a unit quotient is not a number (`12 kN/m` stays as written).

A line holding a calculation is always widely spaced: when its math is more than plain symbols
(a subscript or superscript, a fraction, a root, a bracket or a bar) it keeps a quarter of its
font size free above and below the math, never less than the font's own line, so subscripts,
fractions and the parentheses around substituted values never come near the line above or below
(calculations one under the other with Shift+Enter, or a long one wrapping). Plain symbols on the
baseline (`x`, `a + b` in a sentence) leave the line as the text around it, so prose with inline
symbols stays evenly spaced. Exact line spacing still fixes the line.

A calculation wider than its paragraph breaks into lines at its operators, in a line of text as
well as on a line of its own (a structure's `T(2.5 m) = V_A − q·2.5 m = … = −5.208 kN`): the
first line stays on the text's baseline and nothing runs past the margin. A line that has to break
goes back to its last relation (`=`, `<`, `≈`…) when that keeps it at least half full, so a chain
of equalities breaks between its steps, and back to its last `+` or `−` rather than inside a
product (`F_2·d_(2,A)` stays whole). Once a calculation has had to break, every later `=` starts
a line of its own, so a step that took two lines is never followed by the next step at the end of
its last line (`… − (10 kN/m)·(3 m − 1.5 m)²/2` / `= 15 kN·m + 6.21 kN·m − …` / `= 4.96 kN·m`).
The lines after the first start under the first `=`
(when that is in the first half of the line), as a worked solution is written by hand, and they
are spaced one and a half lines apart, like a calculation's steps, so a fraction or a bracket keeps
clear of the next line. Equations that are not calculations keep Word's wrap indent and spacing
(`crates/layout/src/math/breaks.rs`, `eq_wrap.rs`). A structure's working sets each equation that
stands alone on its line in display mode (a block).

A fraction is one block for Word, so a calculation substituting many values into one
(`V_E = ((30 kN)·(7.5 m) + … − ((33 kN)·3 m + (12 kN)·9 m))/(3 m + 3 m)`) could not fit any line.
In a calculation, a top-level fraction whose numerator or denominator is wider than the room after
the first `=` breaks that part at its own operators: its lines stand over the bar (the later ones
indented one em), the fraction stays beside its `=`, and every term shows
(`crates/layout/src/math/frac_wrap.rs`). Other equations keep the fraction whole, as Word does.

The variable a sum, a product, an integral or a limit runs over is never substituted, whatever
is defined under its name: after `i = 1..5` and `k = 2`, `∑_i▒k·i² =` shows
`∑_i▒k·i² = ∑_i▒(2·i²) = 110`, and `∑_i▒i² =` shows `∑_i▒i² = 55` (nothing to substitute). Read
back, that working is recognised as Strix's own.

A sum or a product over values already known — a calculated table's columns, a list — is written
in the working as its total, as the table's `Σ` row has it, not as the vectors: after a table
with columns `A_i` (3, 6) and `x_i` (5, 4), `x_g = (∑A_i·x_i)/(∑A_i) =` shows
`x_g = (∑A_i·x_i)/(∑A_i) = 39/9 = 4.333` (`2·∑L = 2·(5 m) = 10 m` with a unit). A sum that is the
whole formula shows its result alone (`∑A_i = 9`); one over its own variable's values or with
limits over scalars (`∑_i▒k·i²`, `∑_(k=1)^n▒k`) keeps the working above.

A formula with nothing to substitute (`L = 4.5 m`, `A = 3 m·5 m =`) and a parameter shown alone
(`M =`) have no steps: the result says it all. A unit asked for after `=` (`= cm^2`) is the
result's unit, after the working (and, being a working unit, the substitution's).

**Result Layout** (`calc.layout`, Math › Number Display; a preference like the number format) says where
the result and the steps go:

- **Inline (⇒)** (`inline`, the default): on the statement's line, the algebra after `⇒`, the
  substitution and the result after `=`:
  `F = m·a ⇒ a = F/m = (1 kN)/(400 kg) = 2.5 m/s²`,
  `M = q·L²/8 = (12 kN/m)·(4.5 m)²/8 = 30.375 kN·m`, `σ ≤ f_yd ⇒ 30.375 MPa ≤ 355 MPa ✓`.
  Without steps: `F = m·a ⇒ a = 2.5 m/s²`.
- **Line by Line** (`lines`): one line each under the statement, aligned at `=` (a check at its
  comparison); the unknown is named on each line of a solved equation, a formula's lines go on
  with `=`:

  ```
  F = m·a            M = q·L²/8
  a = F/m              = (12 kN/m)·(4.5 m)²/8
  a = (1 kN)/(400 kg)  = 30.375 kN·m
  a = 2.5 m/s²
  ```

  The lines of the steps are one and a half lines apart (single spacing in an equation array
  you write yourself), so each algebraic step stands clear of the next, also when its fractions
  or roots are tall.

  Without steps a solved unknown and a check's values still go under the statement; a formula's
  result (`M = q·L²/8 = 30.375 kN·m`) stays on its line. An equation in a line of text stands
  on its own line (a display equation) while its steps are under it, and is in its line of
  text again when they no longer are (back to Inline, or steps off); one that was a display
  equation stays one.

The steps are results, rebuilt with every recalculation and when the layout changes. Inline,
everything after the statement is Strix's (read back, only the statement and its result count:
a result's unit, if changed, is kept). On lines, only the statement (the first row) is edited: a
click or an arrow key into the steps puts the caret at the end of the statement; read back, the
statement goes with its last line (the result, for its unit). Such an equation is marked
`strix:steps="1"`, as is one carrying the numerical note. With steps, `M = q·L²/8` reads back as
`M = q·L²/8 =` (it showed its value). Calculated table cells show results only, never steps.

**One unit per kind of quantity.** Quantities of one kind written in different units are worked
in one, that of the first: with Show Steps `5 m·30 cm =` shows `5 m·30 cm = 5 m·0.3 m = 1.5 m²`
(off, the result alone), and a formula's substitution writes its values of one kind in one unit
(`A = (200 mm)·(2000 mm) + (5 mm)·(2000 mm)`). Read back, the working is recognised as Strix's
own (between the statement and its result, values with units and no parameter; older documents'
`5 m·30 cm = 5 m·0.3 m` too), so the statement is worked again from its data, never checked
against the old working. A definition worked out at once does the same:
`A = 3 m·50 cm =` shows `A = 3 m·50 cm = 3 m·0.5 m = 1.5 m²`. A chain the user wrote that ends
without a result (`A = 3 m = 4 m =`) is still an error.

**Units in results are units.** In every part of a line (between `=`, `⇒` and comparisons) the
units are upright, in the Unit style, after a thin space (`30.375 MPa ≤ 355 MPa ✓`); a parameter
spelled like a unit stays a parameter in its own part (`m` the mass in `F = m·a`, the metre in
`2.5 m/s²`).

## Data shown as values

In an exercise, a datum the reader only ever sees as a value is written as that value where a
calculation reads it. Say the statement reads "Calculate the water section when its height is
2 m", the `2 m` being an inline value `{{h}}` (docs/exercise.md), while the data part declares
`r = 0.75 m`. Then `A = h·r` shows

`A = (2 m)·r = (2 m)·(0.75 m) = 1.5 m²`

— `h` replaced by its value in the statement itself (and in every line of its working: the
isolation steps of `h·r = A` read `A = (2 m)·r`), `r` substituted in the usual step. With Show
Steps off the statement still reads `A = (2 m)·r`.

**The rule.** A datum of the exercise (a row of its Data) is shown as a value when its title,
statement or questions show its value — an inline value recalling it shown as Value and Unit or
Number Only (`{{h}}`, `{{h -> cm}}`), or a drawing there whose annotation shows its value
(`{{h}}`, `{{h:value}}`), so the data part has no line for it — and **never its symbol**: no
inline value shown as Symbol = Value (`h = 2 m`), no annotation `{{h:both}}` or `{{h:symbol}}`.
A datum listed in the data part, recalled with its symbol anywhere, or not shown at all keeps
its symbol (`r` above). Recalls in the solution don't count. Parameters defined by calculations
(and everything outside exercises) are always written by name.

Where it is replaced: wherever a name is read as that parameter; not alone on a side (`h =`
shows `h`), not what `:=` defines, not a unit after a number (`3 h` is hours), not inside a
function definition `f(x) = …`.

**The statement stays `A = h·r`.** What the equation shows is Strix's working; the statement as
typed is kept with it (`strix:calcOpts`, keys `source` and `written`: the statement and a
fingerprint of the equation as written) and read instead of the equation's text as long as the
equation is exactly as Strix wrote it. So another variant, or a changed datum, is worked out
again from `h` (`A = (3 m)·r` for `h = 3 m`). Once the equation is edited by hand it is read as it
now stands (a `(2 m)` left in it stays a number). The source travels with the equation through
`.xmath` and Word documents; a statement longer than 1024 characters is shown as typed.

## Commands (engine, `cmd/calc.rs`)

| Id | Does |
|---|---|
| `calc.insert` | insert a calc region (`{"text": "L = 4.5 m"}`), then recalculate |
| `equation.calc` | the Calculate button: the equation at the caret is a region or not (`{"value"?: bool}`) |
| `calc.newEquations` | preference: new equations are regions (default on) |
| `table.calc` | the table at the caret is calculated or not (`{"value"?: bool}`); disabled, like `table.calcNames`, `table.mathCells`, `table.calcIndex` and `table.calcTotal`, on a table that is never calculated (inside another table, or outside the body) |
| `calc.insertTable` | insert a calculated table (`{"rows"?, "cols"?, "cells"?: [[string]]}`: with `cells`, filled row by row, the header first, the caret left after the table and the cells returned as calculated); disabled inside a table and outside the body |
| `calc.tableInfo` | whether the table at the caret is calculated, and its options (`columnTotal`: the caret's column is summed) |
| `table.calcTotal` | Column Total: the column at the caret is summed in the total row or not (`{"value"?: bool}`) |
| `calc.recalculate` | evaluate every region and table in order, update results; returns errors; `{"decimalComma": bool}` sets the document's decimal separator (see *Decimal separator*) |
| `calc.variables` | the parameters of the document and of each exercise sandbox, with jump positions and optional unit conversions (`{"units"?: {…}}`) |
| `view.variablesPane` | open or close the **Variables** task pane (Math › Calculation › Variables) |
| `calc.hide` | the calculation at the caret stays in the calculation but isn't printed (`{"value"?: bool}`, default toggle) |
| `calc.result` | the result of the calculation at the caret: `unit` (of its quantity, or `auto`), `decimals`, `step`, `stepMode`, `reset` |
| `calc.resultInfo` | the result at the caret: the unit asked for and shown, the units of its quantity, its own decimals and step |
| `calc.options` | number format: digits, count, trailing zeros, rounding step (`step`, `stepMode`) (and `layout`) |
| `calc.steps` | Show Steps: formulas, solved equations and checks show their working (a preference) |
| `calc.layout` | Result Layout: `{"value"?: "inline" \| "lines"}` (default: toggle), a preference; recalculates |
| `calc.new` | a new empty calculation at the caret, being edited: **Alt+Shift+C** (⌃⌥C on a Mac; Ctrl+Space stays Word's Reset Character Formatting) |
| `equation.quickKeys` | preference (default on): `^`, `_` and `/` make the superscript, subscript or fraction at once |

**Quick keys** (Mathcad-style, `equation.quickKeys`): typing `^` makes a superscript of the
operand before the caret, `_` a subscript, `/` a fraction with it as the numerator; the caret
goes into the new box and Right leaves it. The operand is the name or number just typed, a
bracket typed as text (`(a+b)/`), or the structure before the caret; `M_Ed^2` gives the same `M`
both scripts. With nothing before it `/` makes an empty fraction (the caret in the numerator).
Off, the three characters build up on Space as in Word.

**Selecting in a formula**: Shift with the arrows, Home or End selects from where it started
(`equation.move {"extend": true}`); a selection reaching into a box takes the whole structure
(the fraction, the script). Typing, a symbol or a structure replaces it, Backspace and Delete
remove it, Copy gives its linear text (`(L^2)/8`); a plain move drops it.

The **Math** tab gathers the tools: Calculation (New Calculation, Calculate, Always Calculate,
Recalculate, Variables), Symbols (Equation, Symbol), Tables (Calculated Table), Number Display
(More/Fewer Digits, Show Steps, Rounding, Result Layout) and Drawing (CAD Drawing, Edit Drawing,
Plot, Plot Properties; see [cad.md](cad.md) and [plot.md](plot.md)). Exercises are on the
Teaching tab ([exercise.md](exercise.md)), plane structures on the Structures tab
([structures.md](structures.md)).

Math › Tables has one button, **Calculated Table**: it inserts a calculated table, or, with the
cursor in a table that isn't calculated, makes that table one. Everything else a calculated table
has is on its own contextual tab, **Calculated Table**, shown beside Table Layout while the cursor
is in a calculated table: Calculation (Calculated Table, pressed; pressing it makes the table an
ordinary one again, the tab goes and Table Layout takes its place), Options (Cells as Equations,
Data Table) and Rows & Columns (Ordinal Column, Total Row, Column Total). Table Layout › Data has
none of them.

## Stages

1. **Scalar worksheet**: parser, units, evaluation, errors; commands; tests. *Done.*
2. **One `=`**: unknown detection, symbolic isolation, degree 1–2 polynomial and `abs` solving,
   numeric roots with dimensional inference, checks and comparisons, working units, number format,
   unit hints, `°C`/`°F`, Variables pane and unit converter. *Done.*
3. **Ranges, vectors and matrices, `Σ`/`∏`, user functions `f(x) = …`, lab statistics and
   regression, derivatives and integrals, the Equation tab's structures.** *Done.*
4. **Calculated tables.** *Done.*
5. Solution steps (each isolation step, substitution, result; numeric solves marked) and the
   result layout (inline or line by line), systems of equations across regions (pending
   equations solved together). *Done.* Plots are done ([plot.md](plot.md)).

## Revision history

- 2026-12-01: matrices are worksheet values with units and grid-shaped results. Added addition, subtraction, scalar multiplication and division (including units with denominators), matrix and matrix-vector products, transposition (also in compound expressions and steps) and inversion. Determinants also accept named matrices.
- 2026-12-01: put right in the fifth review of pull request 144 (`crates/calc/src/system.rs`): at the edge of an equation's domain a slope that goes to zero counts as zero, so an equation flat there (`sqrt(x − 1)·(x + y − 2.1) = 0` beside `x + y = 2.1`) pins nothing down and the family defines nothing.
- 2026-11-30: put right in the fourth review of pull request 144 (`crates/calc/src/system.rs`): at the edge of an equation's domain the rank is read from the side where the equations are defined, so a unique root there (`sqrt(x − 1) + y = 1.1`, `x + y = 2.1; x < 1.5`) is kept and a family (`x + y = 2.1`, `sqrt(x + y − 2.1) = 0`) still defines nothing.
- 2026-11-30: put right in the third review of pull request 144 (`crates/calc/src/system.rs`): an equation of one unknown joining a system already at the limit is too large with it (it was solved alone, and a function whose calls multiply exhausted the memory there); a solution at the edge of an equation's domain is not taken for pinned down; a constant (`π`) is a datum; an element read by its subscript keeps its value when a parameter of its name comes later; a sum's variable wins over a parameter of its name the equation captured; a sum's variable renamed for an argument takes a name the operand doesn't use, and a parameter spelled like an element is not renamed with it; a regular root close to singular is kept, judged on the error of the derivatives' estimate and the Newton step still to take; relations of names alone give their places on a full waiting list to equations with data.
- 2026-11-30: put right in the second review of pull request 144 (`crates/calc/src/system.rs`): an equation of one unknown joining a system reports a function whose calls multiply (it fell back to the single solve and its memory); an equation flat at the solution (`(x + y − 2.1)² = 0`) and a double root are told singular, and a double root no longer hides a regular one; a relation of names alone waits for an equation with a datum (`x = y` before `x + y = 10`); the errors of a system an equation of one unknown has joined are its own, and it joins a system it overdetermines; element reads (`r_1`) keep their vector, and a name an equation read with a value is never its unknown; sums with constant limits count as linear; a dependent system is not put back on a full waiting list; a function's arguments stay with their parameters under a sum's variable, which is renamed when an argument reads it.
- 2026-11-30: put right in the review of pull request 144 (`crates/calc/src/system.rs`): a function whose calls multiply when opened is an error, not an exhausted memory; two equal nonlinear equations define nothing (they assigned one of infinitely many solutions); `x + y = 1e20`, `x − y = 0` is solved (the constant swallowed the coefficients, so it looked inconsistent); an equation of names alone (`x = y`) and one of one unknown (`2·x = 4`) complete a waiting system; a waiting equation keeps the values it was written with (a later `d := 20` changed it); dimensions settled by both equations together (`x·y = 12 m^5`, `x/y = 3 m`); `x + y + z = 1`, `x + y + z = 2` are inconsistent before the system is complete; more equations than unknowns is reported on each; a system too large is reported on all its equations; a full waiting list still lets a waiting system be completed.
- 2026-11-30: systems of equations across regions (`crates/calc/src/system.rs`): an equation with several unknowns waits until the equations that follow complete its system, then they are solved together (linear by elimination, nonlinear by damped Newton within the conditions on the unknowns), the dimension of each unknown deduced from the equations; the values are written after the equation that completes it (`x − y = 2 m ⇒ x = 6 m; y = 4 m`, a line each with Result Layout on lines); inconsistent, dependent and oversized systems are reported on their equations without stopping the sheet. See *Systems of equations*.
- 2026-11-25: the result of one calculation (Math › Number Display › Result, `calc.result`, `calc.resultInfo`): its unit chosen among those of its quantity and written after its `=`, its own decimal places, rounding step and direction, and back to the document's rounding.
- 2026-11-25: after the review of the conversion fixes: a unit after `·` that makes a named quantity with the units before it (`5 kN·m`, `3 kW·h`, `4 A·h`, `2 N·s`) or is raised (`3 m·s^-1`) stays the unit whatever parameter shares its name (with `m` a mass, `kN·m` was kN times it); only one degree in a denominator is a degree's step (`p·V/(25 °C)` was divided by 25 K); the rounding step leaves data defined without a result shown alone (`α = 0.0002/K` became 0 with a step of 0.05); `F = m·g` with `m` undefined has two unknowns again (`m` was taken for the metre).
- 2026-11-25: put right from a conversion report: a plain number asked for in `%`/`‰`/`°`/`gon` keeps it in `p =`, the results summary and inline values (it was 0.01 after `= %`); `1835000·10%` is 183500, no longer `1.835·10^7 %`; a parameter after a unit and `·` or a space is the parameter (`2 m·s` with `s = 3 m`), also in function bodies; `tan(α) = d/h` with `h` defined solves `d` (it showed the result "in days per hour"); a number in °C in a denominator is a step of one degree; `0.0002/K` and `0.0002 1/K` are per kelvin (the first was two unknowns, the second an error); inline values show temperatures in °C and shares in % as the worksheet does (they were 293.15 K and 0.01), `-> 1` a plain number; text inserted with spaces around `/` and `^` (`3 / 100`, `r ^ 2`) no longer builds empty fractions and powers, and `sqrt` is written `√` as the working writes it; inverse functions are written with their `a` (`atan`, `asin`), in the working too (it wrote `tan^(−1)`); names `V_A_pl` (read back as `(V_A)_pl`) and `Z_RT^S`; `calc.insertTable` takes `cells` and leaves the caret after the table; a plain `=` definition no longer copies the whole scope to check itself (4000 definitions took 4 s); an unknown alone on one side but read by the other (`cos(x) = x`) is solved and shown (it was taken for a definition and showed nothing); a rounding step as a format option (`calc.options` `step`, `stepMode`), the value defined rounded too; `calc.hide` hides a calculation from print while it still counts.

- 2026-11-21: lines of math keep a quarter of the font size free above and below it (`crates/layout/src/para/math_leading.rs`): calculations under one another no longer look glued together. Put right in the review of pull request 107: only math beyond plain symbols takes that room (an `x` in a sentence left prose unevenly spaced); with Decimal Places a substituted value keeps its digits (`(0.001 kN/mm)` was written for 0.0005); the limit of the rounding rule noted.

- 2026-11-17: docs brought up to date with the code: the Math tab's groups (Variables, Plot and Plot Properties; exercises on the Teaching tab), Rounding under Math › Number Display (was Math › Results), Total Row on the Calculated Table tab (no longer Table Layout › Data or Math › Tables), the stages (derivatives, integrals, structures and plots done).

- 2026-11-17: put right in the review of pull request 88: a small slope or curvature on a large value (`f(x) = 101325 + 0.5·x^2`, `f″(1)`) is its value again, not 0 (the smaller steps tried for a function's own scale took it for rounding; `crates/calc/src/calculus.rs`); Math › Calculated Table is greyed out with the cursor in a header, a footer or a note, where it was offered and then refused.

- 2026-11-17: put right in a review for bugs (`crates/calc`, `crates/doc/src/math_linear.rs`): `5! =` in an equation (`c=5!=`) is a factorial and `=`, no longer `≠` (see *A factorial before `=`*); the steps never write a value for the variable of a sum (`∑_i▒i²` after `i = 1..5` was `∑_i▒(([1; 2; 3; 4; 5])²)`, an error from the second calculation on); a stale result `1.2·10^(-5)` is refreshed like `1.2·10^-5`; the `60 K` after a difference of temperatures, read back, no longer turns the working unit to kelvin (the working flipped from `(80 °C) - (20 °C)` to `(353.15 K) - (293.15 K)`); `Σ =` under a `[°C]` column adds the numbers shown (20 and 30 gave 323.15); text inserted as `sin⁻¹(…)`, `sin²(…)` is built with the power on the function's name (it was the function of `⁻¹(…)`), and an n-ary operator whose operand follows a space (`∫_0^1 x^2 + 1 dx`, built with an empty operand: `∫_0^1▒()x^2+1dx`) is read with what follows as its operand.

- 2026-11-17: put right in a review for bugs: a decimal separator chosen with `calc.recalculate {"decimalComma"}` is kept with the document and used by every later calculation (the next plain recalculation failed on what it had written); this page no longer says the separator follows the document's language, which it never did (see *Decimal separator*); the calculated-table commands are disabled on a table inside another table and outside the body, where tables are never calculated (they gave it the header and the style and nothing was worked out); an inline calculation is inline again after its steps leave their lines; turning the total row off leaves a cell holding a note's reference alone; the exercise's result lines and the plot's analysis read a calculation's statement as the calculations do (`kN∕m`, `10^-4`).

- 2026-11-16: calculated tables: a contextual **Calculated Table** tab beside Table Layout holds every command of theirs; Math › Tables keeps the Calculated Table button alone (it also makes the table at the cursor calculated) and Table Layout › Data has none.

- 2026-11-16: the structures of the Equation tab read as calculations (see *Structures of the Equation tab*): `|x|`, `‖v‖`, determinants, `⌊x⌋ ⌈x⌉`, `{…}`, `√(n&x)`, `log_b⁡x`, limits worked out numerically, cases with their conditions, `csc sec cot` with their hyperbolic and inverse functions, the Italian names, accents on names, `x_i` as an element; the steps write an inverse as it is written (`sin^(−1)⁡(…)`, was `asin(…)`). Put right in review: a determinant of small cells is no longer rounded to 0; one value in square brackets is a vector again; a name defined with a subscript stays itself under a sum over that subscript and an element read by number is not an unknown; a function's name without an argument is a name (`det = …`); what follows an applied function's operand multiplies the function (`sin⁡α L`); cases with `otherwise` are read back from the steps; cases are read with decimal commas.

- 2026-11-16: binomial coefficients as equations write them (`(n¦k)`); the binomial theorem as the closed form of a sum: `∑_(k=0)^n▒(n¦k)·x^k·a^(n−k) = (x + a)^n` when its names have no value, a step of the working when they have, the identity written out accepted (`crates/calc/src/series.rs`); improper integrals with `∞` and `−∞` as limits (`∫_(−∞)^∞ e^(−x²) dx = 1.772`), "does not converge" when they don't; a statement that cannot be read keeps its sum whole before `= ⚠` (the `=` of `∑_(k=0)` used to cut it in two); a parameter as an exponent is substituted in the steps (`(2 + 5)^3`, was `(2 + 5)^n`).

- 2026-11-15: derivatives of user functions (`f′(a)`, `f″(a)`) and definite integrals (`∫_a^b f(x) dx`), numerical, with units; solvable like any call (`0 = f′(x)`); they make the plot's analysis live in the document (`plot.analysis`, [plot.md](plot.md)).

- 2026-11-14: the unknown alone on the right of a formula is solved (`h·r = A ⇒ A = h·r = … = 1.5 m²`, also when it is spelled like a unit of another kind); inverse functions written `sin⁻¹`, `sin^-1`, `sin^(−1)⁡x` (built up) or `arcsin`…, shown as `asin`… in the steps, `sin²(x)` a power of the result, Word's function application `sin⁡x` read; data shown only as values in an exercise's text written as their values in its calculations (`A = (2 m)·r = (2 m)·(0.75 m) = 1.5 m²`), the typed statement kept as the source.

- 2026-11-14: calculated tables: rows by subscript (`y_(i+1)`, `y_(i-1)`, `y_1`, `y_n`, `y_i`; columns named `y_i`), never wrapping round, `–` where there is no such row; the total row shows `Σ` in its first column and the sums alone; Column Total (`table.calcTotal`) per column; in Cells as Equations the whole cell is its equation's place; the Calculated Table style (heavier header bottom and total top edges).

- 2026-11-13: Phase 2 (`M4`–`M6`): full SI prefixes (`P`, `T`, `da`, `d`, `p`, `f`) and electromagnetism/photometry/chemistry/topography units (`F H T Wb S lm lx atm torr mmHg eV cal Da u are ha gon/grad arcmin arcsec d/day yr rpm kn`); STEM functions (`cbrt`, `root`, `log2`, `log(x; b)`, `atan2`, hyperbolic, `sign`, `mod`), combinatorics (`gcd`/`mcd`, `lcm`/`mcm`, `fact`/`n!`, `binom`) and lab statistics/regression (`median`, `var`, `varp`, `stdev`/`std`, `stdevp`, `slope`, `intercept`, `r2`) plus full Unicode superscripts (`⁺⁻⁰¹²³⁴⁵⁶⁷⁸⁹`); symbolic degree 1–2 polynomial solver with dimensional Δ check, physical domain constraints (`t > 0`) and `|u(x)| = c` branching, algebraic dimension inference in numeric fallback, and the **Variables** pane (`view.variablesPane`, Math › Calculation › Variables) with unit conversion selector and click-to-jump across document and exercise sandboxes.

- 2026-11-13: calculation options (`digits`, `count`, `zeros`, `steps`, `layout`) resolve through `equation > exercise > document > prefs` and save in `.xmath` and `.docx` (`customXml/strixObjects.xml`); `round`, `floor`, `ceil` and `trunc` are unit-aware (display/working/affine units plus optional 3rd unit argument); `(numerical solution)` note in EN, IT, DE and FR.
- 2026-11-12: calculated tables: a column formula needs no name (`= q·L²/8`, its `=` hidden except while the cell is edited) and its unit may close it (`M = q·L²/8 [kN·m]`); the ordinal column is headed `i`.
- 2026-11-09: Math tab: Calculation (Always Calculate, was Calculate New Equations), Calculate Table (was Calculate This Table), Number Display (was Results; Rounding, was Number Format), smaller and in two columns.
- 2026-11-09: units after numbers alone (`[4; 5; 6] m`, `10^3 m`) and after a written quantity
  and `/` (`(12 kN)/m`) win over parameters; a parameter alone after `=` of the other side's
  kind is checked, not read as a unit; `round` keeps units and rounds as results show; the
  automatic prefix follows the shown number; `[°C]` difference columns; round-bracket words in a
  header are a label; units' quotients inline in equations; recalculating a document with no
  calculation adds no Unit style.
- 2026-10-29: Result Layout (`calc.layout`): results and steps inline after `⇒` or line by line
  under the statement; steps for every formula (also `M = q·L²/8 =`, `q·L²/8 =`, `A := … =`, which
  had none), each algebra step of a solved equation, numeric solves marked; check lines' units
  styled.

- 2026-10-28: a definition worked out at once (`A = 3 m · 5 m =` defines `A` and shows
  `15 m²`), with its working under Show Steps; a product of quantities is no working unit.
- 2026-10-28: temperatures in `°C` and `°F` (`degC`, `degF`): absolute with the offset,
  differences in K; user functions `f(x) = …` with parameters, units, call-time names and a
  recursion cap.
- 2026-10-28: calculated tables: rows by index (`i`, `n`, `x[i+1]`, cyclic) for Gauss's area and centroid.
- 2026-10-28: calculated tables: the header row is marked (a table of numbers gets one), Total Row sums the columns, ordinal column 0.
- 2026-10-28: calculated tables can show their cells as equations.
- 2026-10-27: composed units for moments and loads (`kN·m`, `kN/m²`), force first.
- 2026-10-27: data tables: cells named by column and row with a subscript (`F_A` or `A_F`).
- 2026-10-27: quantities of one kind worked in one unit, with the working shown (`5 m·30 cm = 5 m·0.3 m = 1.5 m²`).
- 2026-10-27: quick keys `^ _ /` in formulas; New Calculation on Alt+Shift+C.
- 2026-10-27: the solution steps are not edited; only the statement takes the caret.
- 2026-10-27: a unit after a number is always the unit; solution steps (formula, substitution, result) under formulas and solved equations.
- 2026-10-27: units styled (Unit character style, upright, thin space).
- 2026-10-27: automatic recalculation after edits (waiting while the caret is in the item);
  every table cell is data or a statement; dimensionless units (`% ‰ ppm ° rad gon sr`) kept
  through results; step budgets per document, table and solve.
- 2026-10-27: one `=` for definitions, results, solving and checks; Σ/∏, ranges and vectors;
  calculated tables; number format (digits, auto/decimals/significant, zeros, half-away
  rounding); working units; comparisons with ✓/✗; unit hints; Math tab; `*` types `·`.
- 2026-10-27: new (stage 1).

## Laboratory measurements and uncertainty (Phase 5)

A scalar measurement carries an absolute SI uncertainty: `L = 12.4 ± 0.1 cm`
(`+-` also works), or `L = 12.4 ± 2% cm` for a relative uncertainty. A unit
written after the uncertainty applies to both numbers. `val(L)` extracts the
central value, `unc(L)` the absolute uncertainty with the same dimension, and
`relunc(L)` its dimensionless relative uncertainty (`unc(L)/abs(val(L))`). The
last is undefined at zero. Celsius/Fahrenheit uncertainties are differences,
so no temperature offset is added to the uncertainty.

Math › Number Display › Rounding offers Maximum Uncertainty and Uncertainty in
Quadrature (GUM). The same setting is `calc.options {"uncertainty":"max"|"rss"}`,
with the existing equation > exercise > document > preferences inheritance and
Word round trip. Maximum propagation adds absolute derivative contributions;
RSS combines them using `hypot`. This is first-order propagation with independent
inputs; covariance and correlations between repeated uses of one measurement
are not modelled. Arithmetic, powers, square/cube roots, absolute value,
exponential/logarithmic and trigonometric/hyperbolic unary functions, sums and
means retain uncertainty, including vector elements. Functions without a
propagation rule return an error for uncertain inputs: use `val()` deliberately
when only the central value is wanted.

Results round uncertainty to two significant figures when its first digit is
1 or 2, otherwise one; the central value uses the same decimal position.
Unit conversion scales both the central value and uncertainty, including
trailing zeros (`12.44 ± 0.12 cm` → `124.4 ± 1.2 mm`).
