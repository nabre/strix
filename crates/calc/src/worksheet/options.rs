//! Evaluation and number-format options: digits, rounding steps, layout and what is counted.

/// Evaluation and number-format options (`docs/calc.md`, Number format).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Options {
    /// Digits shown in results (default 3, at most 15): decimal places or significant digits, as
    /// [`Options::count`] says.
    pub digits: u8,
    /// What [`Options::digits`] counts.
    pub count: Count,
    /// Keep trailing zeros (`2.500`).
    pub zeros: bool,
    /// Decimal comma: `1,5` is one and a half (input and output) and `;` separates function
    /// arguments.
    pub decimal_comma: bool,
    /// Work out the solution steps of formulas and solved equations ([`RegionResult::steps`]).
    pub steps: bool,
    /// How a result and its steps are laid out: after `⇒` on the statement's line, or on lines
    /// of their own under it.
    pub layout: Layout,
    /// How independent measurement uncertainties combine.
    pub uncertainty: crate::UncertaintyMode,
    /// Results rounded to a step (`0.05`, up or down) in the unit they are shown in; the value
    /// defined is the rounded one.
    pub step: Option<Step>,
}

/// A rounding step, an exact decimal: `digits`·10^`exp` (0.05 is 5·10⁻²), and which way to round.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Step {
    digits: u32,
    exp: i8,
    /// Which way a result goes to the step.
    pub mode: StepMode,
}

/// Which way [`Step`] rounds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum StepMode {
    /// To the nearest multiple, halves away from zero.
    #[default]
    Nearest,
    /// Up (towards +∞): per eccesso.
    Up,
    /// Down (towards −∞): per difetto.
    Down,
}

impl StepMode {
    /// The mode called `name`: `nearest`, `up` or `down`.
    pub fn from_name(name: &str) -> Option<StepMode> {
        match name {
            "nearest" => Some(StepMode::Nearest),
            "up" => Some(StepMode::Up),
            "down" => Some(StepMode::Down),
            _ => None,
        }
    }

    /// The mode's name.
    pub fn name(self) -> &'static str {
        match self {
            StepMode::Nearest => "nearest",
            StepMode::Up => "up",
            StepMode::Down => "down",
        }
    }
}

impl Step {
    /// A step from its decimal text (`"0.05"`, `"5"`, `"2.5e-3"`): positive, at most 6
    /// significant digits, between 10⁻⁹ and 10⁹. `None` otherwise.
    pub fn parse(text: &str, mode: StepMode) -> Option<Step> {
        let text = text.trim();
        let (mantissa, e) = match text.split_once(['e', 'E']) {
            Some((m, e)) => (m, e.parse::<i32>().ok()?),
            None => (text, 0),
        };
        let (int, frac) = mantissa.split_once('.').unwrap_or((mantissa, ""));
        if int.is_empty() && frac.is_empty() || !int.chars().chain(frac.chars()).all(|c| c.is_ascii_digit()) {
            return None;
        }
        let all = format!("{int}{frac}");
        let trimmed = all.trim_start_matches('0');
        let zeros = trimmed.len() - trimmed.trim_end_matches('0').len();
        let significant = trimmed.trim_end_matches('0');
        if significant.is_empty() || significant.len() > 6 {
            return None;
        }
        let digits: u32 = significant.parse().ok()?;
        let exp = e.checked_sub(i32::try_from(frac.len()).ok()?)?.checked_add(i32::try_from(zeros).ok()?)?;
        let exp = i8::try_from(exp).ok().filter(|e| (-9..=9).contains(e))?;
        Some(Step { digits, exp, mode })
    }

    /// The step as text: `0.05`, `5`, `2000`.
    pub fn text(self) -> String {
        if self.exp >= 0 {
            format!("{}{}", self.digits, "0".repeat(usize::from(self.exp.unsigned_abs())))
        } else {
            let places = usize::from(self.exp.unsigned_abs());
            let d = self.digits.to_string();
            let d = if d.len() <= places { format!("{}{d}", "0".repeat(places - d.len() + 1)) } else { d };
            let (int, frac) = d.split_at(d.len() - places);
            format!("{int}.{frac}")
        }
    }

    /// Decimal places of the step (`0.05` → 2, `5` → 0).
    pub(crate) fn places(self) -> u8 {
        if self.exp >= 0 { 0 } else { self.exp.unsigned_abs() }
    }

    /// `x` rounded to a multiple of the step, as the mode says. The quotient is snapped to a
    /// rounding boundary when the difference is within floating-point error.
    pub(crate) fn apply(self, x: f64) -> f64 {
        if !x.is_finite() {
            return x;
        }
        let ten = 10f64.powi(i32::from(self.exp.unsigned_abs()));
        let size = f64::from(self.digits);
        // x / (digits·10^exp), dividing or multiplying by an exact power of ten.
        let mut q = if self.exp >= 0 { x / ten / size } else { x * ten / size };
        let boundary = if self.mode == StepMode::Nearest { (q * 2.0).round() / 2.0 } else { q.round() };
        let tolerance = (4.0 * f64::EPSILON * q.abs().max(1.0)).min(0.125);
        if (q - boundary).abs() <= tolerance {
            q = boundary;
        }
        let k = match self.mode {
            StepMode::Nearest => q.round(),
            StepMode::Up => q.ceil(),
            StepMode::Down => q.floor(),
        };
        let kd = k * size;
        let out = if self.exp >= 0 { kd * ten } else { kd / ten };
        if out == 0.0 { 0.0 } else { out }
    }
}

/// How a statement's result and solution steps are laid out (`docs/calc.md`, Layout).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Layout {
    /// On the statement's line: `F = m·a ⇒ a = F/m = (1 kN)/(400 kg) = 2.5 m/s²`,
    /// `M = q·L²/8 = (12 kN/m)·(4.5 m)²/8 = 30.375 kN·m`.
    #[default]
    Inline,
    /// One line each under the statement, aligned at `=` ([`RegionResult::steps`]): `F = m·a`,
    /// then `a = F/m`, `a = (1 kN)/(400 kg)`, `a = 2.5 m/s²`.
    Lines,
}

impl Layout {
    /// The layout named `inline` or `lines`.
    pub fn from_name(name: &str) -> Option<Layout> {
        match name {
            "inline" => Some(Layout::Inline),
            "lines" => Some(Layout::Lines),
            _ => None,
        }
    }

    /// The layout's name: `inline` or `lines`.
    pub fn name(self) -> &'static str {
        match self {
            Layout::Inline => "inline",
            Layout::Lines => "lines",
        }
    }
}

/// What [`Options::digits`] counts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Count {
    /// Decimal places for |x| ≥ 1, significant digits below 1.
    #[default]
    Auto,
    /// Decimal places.
    Decimals,
    /// Significant digits.
    Significant,
}

impl Count {
    /// The count from its name; `None` for anything else.
    pub fn from_name(name: &str) -> Option<Count> {
        [Count::Auto, Count::Decimals, Count::Significant].into_iter().find(|c| c.name() == name)
    }

    /// The count's name: `auto`, `decimals` or `significant`.
    pub fn name(self) -> &'static str {
        match self {
            Count::Auto => "auto",
            Count::Decimals => "decimals",
            Count::Significant => "significant",
        }
    }
}

impl Default for Options {
    fn default() -> Self {
        Options {
            digits: 3,
            count: Count::Auto,
            zeros: false,
            decimal_comma: false,
            steps: false,
            layout: Layout::Inline,
            uncertainty: crate::UncertaintyMode::Max,
            step: None,
        }
    }
}
