//! The calc error type.

use std::fmt;

/// Why a calc statement could not be evaluated. [`Display`](fmt::Display) gives a plain-English
/// message suitable for the user.
#[derive(Debug, Clone, PartialEq)]
pub enum CalcError {
    /// The text is not a valid statement; `pos` is the 1-based character position.
    Syntax {
        /// 1-based character position of the problem.
        pos: usize,
        /// What was wrong there.
        message: String,
    },
    /// The statement is longer than [`MAX_INPUT_CHARS`](crate::MAX_INPUT_CHARS).
    TooLong {
        /// The limit, in characters.
        limit: usize,
    },
    /// Nested deeper than [`MAX_DEPTH`](crate::MAX_DEPTH) or more than
    /// [`MAX_NODES`](crate::MAX_NODES) terms.
    TooComplex,
    /// A name that is neither a defined parameter, a constant nor a unit.
    UnknownName(String),
    /// A name in a requested display unit that is not a unit.
    UnknownUnit(String),
    /// Two quantities of different dimensions were combined (`op` is `add`, `subtract` or
    /// `compare`); `left`/`right` are unit names.
    DimensionMismatch {
        /// The operation: `add`, `subtract` or `compare`.
        op: &'static str,
        /// Unit of the left operand.
        left: String,
        /// Unit of the right operand.
        right: String,
    },
    /// The display unit requested after `=` has a different dimension from the result.
    WrongUnit {
        /// The unit the result is in.
        result: String,
        /// The unit that was asked for.
        requested: String,
    },
    /// Division by zero (also `0^-1`).
    DivisionByZero,
    /// A result too large for `f64`.
    Overflow,
    /// A result that is not a real number (such as `sqrt(-1)`).
    NotReal,
    /// An exponent with a unit (`2^(3 m)`).
    ExponentNotDimensionless {
        /// Unit of the exponent.
        found: String,
    },
    /// A power that would leave a fractional unit exponent (`sqrt(m)`).
    FractionalDimension {
        /// Unit of the base.
        unit: String,
    },
    /// A unit exponent outside `-128..=127` (`m^200`).
    DimensionOverflow,
    /// A function that needs a dimensionless argument got a quantity with a unit.
    NeedsDimensionless {
        /// Function name.
        function: String,
        /// Unit of the argument.
        found: String,
    },
    /// An argument outside the function's domain (`ln(-1)`, `asin(2)`).
    Domain {
        /// Function name.
        function: String,
    },
    /// Wrong number of arguments.
    Arity {
        /// Function name.
        function: String,
        /// What it takes, in words ("1 argument").
        expected: &'static str,
    },
    /// A user function called with the wrong number of arguments.
    ArgCount {
        /// Function name.
        function: String,
        /// Parameters it has.
        expected: usize,
        /// Arguments given.
        found: usize,
    },
    /// User functions calling each other (or themselves) more than
    /// [`MAX_CALL_DEPTH`](crate::MAX_CALL_DEPTH) deep.
    TooDeep {
        /// The limit.
        limit: usize,
    },
    /// A function name used without `(…)`.
    FunctionNeedsArguments(String),
    /// A malformed definition (the left side of `:=` is not a single name, …).
    BadDefinition(String),
    /// A vector or range longer than [`MAX_VALUES`](crate::MAX_VALUES), or a sum with more
    /// terms.
    TooManyValues {
        /// The limit.
        limit: usize,
    },
    /// More work than [`MAX_STEPS`](crate::MAX_STEPS) (nested sums over long ranges).
    TooMuchWork,
    /// Values of different dimensions in one vector or table column.
    MixedVector {
        /// Unit of the first element.
        first: String,
        /// Unit of the element that differs.
        other: String,
    },
    /// A vector where a single value is needed.
    NotAScalar {
        /// Number of elements of the vector.
        len: usize,
    },
    /// Two vectors of different lengths combined element by element.
    LengthMismatch {
        /// Length of the left operand.
        left: usize,
        /// Length of the right operand.
        right: usize,
    },
    /// An index outside `1..=len`.
    IndexOutOfRange {
        /// The index asked for (1-based).
        index: i64,
        /// Number of elements.
        len: usize,
    },
    /// An index or limit that is not a whole number.
    NotWhole {
        /// What it was: "an index", "a limit of ∑".
        what: String,
    },
    /// A table cell that is empty where a formula needs its value.
    MissingValue(String),
    /// A table column read by row with a subscript (`y_(i+1)`) before its first or after its
    /// last data row: the table shows `–` in the cell, not an error.
    NoRow {
        /// The column.
        name: String,
        /// The row asked for (1-based).
        row: i64,
    },
    /// No value of the unknown satisfies the equation (or none was found).
    NoSolution(String),
    /// An equation with more than one unknown: it cannot be solved, so it is left as written.
    Underdetermined(Vec<String>),
    /// An equation with several unknowns waiting for the equations that follow: its system is
    /// solved once there are as many equations as unknowns (`docs/calc.md`, Systems).
    Pending {
        /// The unknowns of its system so far.
        unknowns: Vec<String>,
        /// The equations of its system so far, this one included.
        equations: usize,
    },
    /// The equations of a system contradict each other (`x + y = 1`, `x + y = 2`).
    Inconsistent(Vec<String>),
    /// The equations of a system are as many as its unknowns but not independent (`x + y = 1`,
    /// `2·x + 2·y = 2`): one more is needed.
    Dependent(Vec<String>),
    /// A system with more equations than unknowns (`x + y = 1`, `2·x + 2·y = 2`, `x − y = 0`):
    /// the extra equations are to be removed.
    Overdetermined {
        /// The system's unknowns.
        unknowns: Vec<String>,
        /// The system's equations.
        equations: usize,
    },
    /// No values of a system's unknowns were found that satisfy all its equations (and the
    /// conditions on them).
    NoSystemSolution(Vec<String>),
    /// A system with more equations or unknowns than the limit (8).
    SystemTooLarge {
        /// The limit.
        limit: usize,
    },
    /// A check (`σ ≤ f_yd`) that does not hold; the text is the comparison with the values.
    CheckFailed(String),
    /// `∞` used as a value: it is only a limit of an integral.
    Infinite,
    /// An integral that has no finite value, or whose value was not found.
    Diverges,
    /// A structure of the Equation tab that has no value here: a limit that does not exist, a
    /// matrix outside a determinant, cases none of which applies. The text says which.
    Structure(&'static str),
    /// An equation whose sides are both known but differ.
    NotEqual {
        /// The left side, formatted.
        left: String,
        /// The right side, formatted.
        right: String,
    },
}

impl CalcError {
    /// A syntax error at the 0-based character index `pos0`.
    pub(crate) fn syntax(pos0: usize, message: impl Into<String>) -> Self {
        CalcError::Syntax { pos: pos0.saturating_add(1), message: message.into() }
    }
}

impl fmt::Display for CalcError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CalcError::Syntax { pos, message } => write!(f, "syntax error at char {pos}: {message}"),
            CalcError::TooLong { limit } => write!(f, "the statement is too long (more than {limit} characters)"),
            CalcError::TooComplex => f.write_str("the expression is too complex (nested too deeply or too many terms)"),
            CalcError::UnknownName(name) => write!(f, "unknown name {name}{}", hint(name)),
            CalcError::UnknownUnit(name) => write!(f, "{name} is not a unit{}", hint(name)),
            CalcError::DimensionMismatch { op, left, right } => write!(f, "cannot {op} {left} and {right}"),
            CalcError::WrongUnit { result, requested } => write!(f, "result is in {result}, not {requested}"),
            CalcError::DivisionByZero => f.write_str("division by zero"),
            CalcError::Overflow => f.write_str("the result is too large"),
            CalcError::NotReal => f.write_str("the result is not a real number"),
            CalcError::ExponentNotDimensionless { found } => write!(f, "an exponent must be a plain number, not {found}"),
            CalcError::FractionalDimension { unit } => {
                write!(f, "cannot take this power of {unit}: the unit would get a fractional exponent")
            }
            CalcError::DimensionOverflow => f.write_str("a unit exponent is too large"),
            CalcError::NeedsDimensionless { function, found } => write!(f, "{function} needs a plain number, not {found}"),
            CalcError::Domain { function } => write!(f, "the argument of {function} is outside its domain"),
            CalcError::Arity { function, expected } => write!(f, "{function} takes {expected}"),
            CalcError::ArgCount { function, expected, found } => {
                let plural = if *expected == 1 { "argument" } else { "arguments" };
                write!(f, "{function} takes {expected} {plural}, not {found}")
            }
            CalcError::TooDeep { limit } => write!(f, "functions call each other too deeply (more than {limit} levels)"),
            CalcError::FunctionNeedsArguments(name) => write!(f, "{name} needs its argument in parentheses, like {name}(x)"),
            CalcError::BadDefinition(message) => f.write_str(message),
            CalcError::TooManyValues { limit } => write!(f, "too many values (more than {limit})"),
            CalcError::TooMuchWork => f.write_str("the calculation takes too many steps"),
            CalcError::MixedVector { first, other } => write!(f, "a vector holds values of one kind, not both {first} and {other}"),
            CalcError::NotAScalar { len } => write!(f, "expected a single value, not a vector of {len}"),
            CalcError::LengthMismatch { left, right } => write!(f, "cannot combine vectors of {left} and {right} values"),
            CalcError::IndexOutOfRange { index, len } => write!(f, "index {index} is outside 1..{len}"),
            CalcError::NotWhole { what } => write!(f, "{what} must be a whole number"),
            CalcError::MissingValue(name) => write!(f, "{name} has no value in this row"),
            CalcError::NoRow { name, row } => write!(f, "{name} has no row {row}"),
            CalcError::NoSolution(name) => write!(f, "no value of {name} solves the equation"),
            CalcError::Underdetermined(names) => write!(f, "more than one unknown ({}): give values to all but one", names.join(", ")),
            CalcError::Pending { unknowns, equations } => {
                let plural = if *equations == 1 { "equation" } else { "equations" };
                write!(
                    f,
                    "pending: {} unknowns ({}) and {equations} {plural} so far; solved with the equations that follow once they are as many",
                    unknowns.len(),
                    unknowns.join(", ")
                )
            }
            CalcError::Inconsistent(names) => write!(f, "the equations in {} contradict each other: no values satisfy them all", names.join(", ")),
            CalcError::Dependent(names) => {
                write!(f, "the equations in {} are not independent: one says what another says, so one more is needed", names.join(", "))
            }
            CalcError::Overdetermined { unknowns, equations } => write!(
                f,
                "overdetermined: {equations} equations for {} unknowns ({}); remove the equations that are too many",
                unknowns.len(),
                unknowns.join(", ")
            ),
            CalcError::NoSystemSolution(names) => write!(f, "no values of {} found that solve the equations together", names.join(", ")),
            CalcError::SystemTooLarge { limit } => write!(f, "a system of equations takes at most {limit} equations and {limit} unknowns"),
            CalcError::CheckFailed(text) => write!(f, "the check fails: {text}"),
            CalcError::Infinite => f.write_str("∞ is not a value: it can only be a limit of an integral or what a limit tends to"),
            CalcError::Structure(message) => f.write_str(message),
            CalcError::Diverges => f.write_str("no finite value found for the integral: it may not converge"),
            CalcError::NotEqual { left, right } => write!(f, "the two sides differ: {left} ≠ {right}"),
        }
    }
}

impl std::error::Error for CalcError {}

/// " (did you mean kN?)" when `name` is a unit spelled with the wrong case.
fn hint(name: &str) -> String {
    crate::units::suggest(name).map(|u| format!(" (did you mean {u}?)")).unwrap_or_default()
}
