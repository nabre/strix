//! The Unit character style: colouring the units of calculations in their equations.

use super::{MAX_DEPTH, Parts};
use crate::Session;
use strix_calc::{Options, Worksheet};
use wordcraft_doc::math::to_linear;
use wordcraft_doc::props::{Rgb, TextColor};

/// The character style the units of calculations are shown in: `MathUnit` ("Unit"), added with
/// a teal colour the first time; its colour is the units' colour.
pub(crate) const UNIT_STYLE: &str = "MathUnit";
const UNIT_COLOR: Rgb = Rgb(0x1B, 0x6F, 0x8A);

/// The Unit style's colour, without adding the style when the document has none.
pub(crate) fn unit_color_of(s: &Session) -> Rgb {
    match s.doc.styles.get(UNIT_STYLE).and_then(|st| st.chr.color) {
        Some(TextColor::Rgb(c)) => c,
        _ => UNIT_COLOR,
    }
}

pub(crate) fn unit_color(s: &mut Session) -> Rgb {
    if s.doc.styles.get(UNIT_STYLE).is_none() {
        std::sync::Arc::make_mut(&mut s.doc.styles).styles.push(wordcraft_doc::styles::Style {
            id: UNIT_STYLE.into(),
            name: "Unit".into(),
            kind: wordcraft_doc::styles::StyleKind::Character,
            chr: wordcraft_doc::props::CharProps { color: Some(TextColor::Rgb(UNIT_COLOR)), ..Default::default() },
            priority: Some(30),
            quick: true,
            ..Default::default()
        });
    }
    match s.doc.styles.get(UNIT_STYLE).and_then(|st| st.chr.color) {
        Some(TextColor::Rgb(c)) => c,
        _ => UNIT_COLOR,
    }
}

/// Styles the units of each row with that row's units, part by part: a name that is a unit in
/// the result (`m` in `25 m/s²`) stays a parameter in the formula (`m` in `F = m·a`), on a line
/// of its own or on the statement's line (`F = m·a ⇒ a = 25 m/s²`).
pub(super) fn style_rows(nodes: &mut wordcraft_doc::math::Arg, rows: &[Parts], color: Rgb) {
    use wordcraft_doc::math::MNode;
    let style = |row: &mut wordcraft_doc::math::Arg, parts: Option<&Parts>, depth: usize| {
        let parts = parts.map(Vec::as_slice).unwrap_or_default();
        // The parts are told apart by the separators at the row's top level; when they don't
        // match what was read (an `=` the text has in a bracket), all the row's units count.
        let separators: usize = row
            .iter()
            .map(|n| match n {
                MNode::Run(r) if !r.nor => r.text.chars().filter(|c| is_separator(*c)).count(),
                _ => 0,
            })
            .sum();
        if separators + 1 == parts.len() {
            let parts: Vec<&[String]> = parts.iter().map(Vec::as_slice).collect();
            style_parts(row, &parts, color, depth);
        } else {
            let mut all: Vec<String> = Vec::new();
            for u in parts.iter().flatten() {
                if !all.contains(u) {
                    all.push(u.clone());
                }
            }
            style_units(row, &all, color, depth);
        }
    };
    match nodes.as_mut_slice() {
        [MNode::EqArr { rows: arr }] => {
            for (k, row) in arr.iter_mut().enumerate() {
                style(row, rows.get(k), 1);
            }
        }
        _ => style(nodes, rows.first(), 0),
    }
}

/// The characters that part a calculation's row ([`Parts`]).
fn is_separator(c: char) -> bool {
    matches!(c, '=' | '⇒' | '≔' | '≤' | '≥' | '<' | '>' | '≠')
}

/// Characters a unit name is made of (letters, `°`, `%`, `‰`, `µ`, `Ω`).
fn unit_char(c: char) -> bool {
    c.is_alphabetic() || matches!(c, '°' | '%' | '‰') || is_superscript(c)
}

/// A superscript power written after a unit (`s²`, `m⁻¹`): styled with it.
fn is_superscript(c: char) -> bool {
    matches!(c, '¹' | '²' | '³' | '⁰' | '⁴'..='⁹' | '⁻')
}

/// Whether `arg` (a fraction's part) is units alone: words that are all units of the row, joined
/// by `·` or spaces (`kN`, `kN·m`, `s²`).
fn unit_arg(arg: &wordcraft_doc::math::Arg, units: &[String]) -> bool {
    use wordcraft_doc::math::MNode;
    !arg.is_empty()
        && arg.iter().all(|n| match n {
            MNode::Run(r) if !r.nor => {
                let words: Vec<&str> = r.text.split(['·', ' ', '\u{2009}']).filter(|w| !w.is_empty()).collect();
                !words.is_empty() && words.iter().all(|w| units.iter().any(|u| u == w.trim_end_matches(is_superscript)))
            }
            // A unit raised to a power (`s²` built up as a superscript).
            MNode::Script { base, sub, sup, .. } => {
                sub.is_empty()
                    && unit_arg(base, units)
                    && sup.iter().all(|n| matches!(n, MNode::Run(r) if r.text.chars().all(|c| c.is_ascii_digit() || c == '-' || c == '−')))
            }
            _ => false,
        })
}

/// When a fraction's numerator is a number then units (`90 km` of `90 km/h`), takes the number
/// out of it and leaves the units alone in `num`. The number comes back as a run with the
/// numerator's own formatting (size, font, colour, a line break before it), only its text cut
/// down to the number; `unit_color` is dropped from it, as a number is never a unit.
pub(super) fn split_coefficient(num: &mut wordcraft_doc::math::Arg, units: &[String], unit_color: Rgb) -> Option<wordcraft_doc::math::MRun> {
    use wordcraft_doc::math::MNode;
    let MNode::Run(first) = num.first()? else { return None };
    if first.nor {
        return None;
    }
    let coefficient = leading_number(&first.text)?;
    let spaces = |c: char| c == ' ' || c == '\u{2009}';
    let rest = first.text.get(coefficient.len()..)?.trim_start_matches(spaces);
    let mut units_part = num.clone();
    match rest.is_empty() {
        true => {
            units_part.remove(0);
        }
        false => {
            if let Some(MNode::Run(r)) = units_part.first_mut() {
                r.text = rest.to_string();
                // The break, if any, goes before the number, which now comes first.
                r.brk = None;
            }
        }
    }
    if !unit_arg(&units_part, units) {
        return None;
    }
    let mut run = first.clone();
    run.text = coefficient.to_string();
    if run.color == Some(unit_color) {
        run.color = None;
    }
    *num = units_part;
    Some(run)
}

/// The number `text` starts with, if it is a well-formed one: an optional sign, then digits that
/// `.` or `,` may part (`90`, `−9.81`, `2,5`, `1.000,5`), ending on a digit. `None` for text that
/// doesn't start with a number, or whose number runs on into more signs (`3-`, `1,,2`, `2.`).
pub(super) fn leading_number(text: &str) -> Option<&str> {
    let sign = text.chars().next().filter(|c| matches!(c, '-' | '−' | '+')).map_or(0, char::len_utf8);
    let body = text.get(sign..)?;
    let end = body.find(|c: char| !(c.is_ascii_digit() || matches!(c, '.' | ',' | '-' | '−' | '+'))).unwrap_or(body.len());
    let number = body.get(..end)?;
    let well_formed = number.starts_with(|c: char| c.is_ascii_digit())
        && number.ends_with(|c: char| c.is_ascii_digit())
        && !number.contains(['-', '−', '+'])
        && !number.contains("..")
        && !number.contains(",,")
        && !number.contains(".,")
        && !number.contains(",.");
    well_formed.then(|| text.get(..sign + end)).flatten()
}

/// Splits the math runs so each unit is a run of its own, upright in `color`; runs that are no
/// longer units lose that colour. Other formatting is kept.
pub(super) fn style_units(root: &mut wordcraft_doc::math::Arg, units: &[String], color: Rgb, depth: usize) {
    style_parts(root, &[units], color, depth);
}

/// [`style_units`] with the units of each part of the row (`parts`, see [`Parts`]): the part
/// moves on at each separator at this level.
pub(super) fn style_parts(root: &mut wordcraft_doc::math::Arg, parts: &[&[String]], color: Rgb, depth: usize) {
    use wordcraft_doc::math::{MNode, MRun, MSty};
    use wordcraft_doc::math_edit::{child_count, child_mut};
    if depth > MAX_DEPTH {
        return;
    }
    let units_of = |k: usize| -> &[String] { parts.get(k).or(parts.last()).copied().unwrap_or_default() };
    let mut part = 0usize;
    let mut out = Vec::with_capacity(root.len());
    for mut n in std::mem::take(root) {
        let units = units_of(part);
        // The linear format makes `50 cm^2` "…c" then `m²`: put the unit back together.
        if let MNode::Script { base, .. } = &mut n
            && let [MNode::Run(b)] = base.as_mut_slice()
            && let Some(MNode::Run(prev)) = out.last_mut()
            && !prev.nor
        {
            let letters: Vec<(usize, char)> = prev.text.char_indices().rev().take_while(|(_, c)| c.is_alphabetic()).take(4).collect();
            for &(at, _) in &letters {
                let candidate = format!("{}{}", prev.text.get(at..).unwrap_or_default(), b.text);
                if units.contains(&candidate) {
                    prev.text.truncate(at);
                    b.text = candidate;
                    break;
                }
            }
            if units.contains(&b.text) && prev.text.ends_with(|c: char| c.is_ascii_digit()) {
                prev.text.push('\u{2009}');
            }
            if prev.text.is_empty() {
                out.pop();
            }
        }
        // A value with a unit quotient (`90 km/h`) is read as `(90 km)/h`: the number is the
        // coefficient of the unit, so it goes before the fraction, which keeps the unit alone.
        if let MNode::Frac { kind, num, den } = &mut n
            && *kind == wordcraft_doc::math::FracKind::Bar
            && unit_arg(den, units)
            && let Some(coefficient) = split_coefficient(num, units, color)
        {
            // It joins the run before only when that run looks the same (`v = ` then `90`).
            match out.last_mut() {
                Some(MNode::Run(prev))
                    if coefficient.brk.is_none()
                        && MRun { text: String::new(), ..prev.clone() } == MRun { text: String::new(), ..coefficient.clone() } =>
                {
                    prev.text.push_str(&coefficient.text)
                }
                _ => out.push(MNode::Run(coefficient)),
            }
        }
        // A unit with a quotient reads inline, as ISO 80000 writes it (`12 kN/m`, `9.81 m/s²`),
        // not stacked like the formula's fractions; a thin space parts it from its number.
        if let MNode::Frac { kind, num, den } = &mut n
            && *kind == wordcraft_doc::math::FracKind::Bar
            && unit_arg(num, units)
            && unit_arg(den, units)
        {
            *kind = wordcraft_doc::math::FracKind::Linear;
            if let Some(MNode::Run(prev)) = out.last_mut()
                && !prev.nor
                && prev.text.ends_with(|c: char| c.is_ascii_digit())
            {
                prev.text.push('\u{2009}');
            }
        }
        let MNode::Run(r) = n else {
            for c in 0..child_count(&n) {
                if let Some(ch) = child_mut(&mut n, c) {
                    style_units(ch, units, color, depth + 1);
                }
            }
            out.push(n);
            continue;
        };
        if r.nor {
            out.push(MNode::Run(r));
            continue;
        }
        // Segments: runs of unit characters, and everything else, each with its part.
        let mut segments: Vec<(bool, String, usize)> = Vec::new();
        for c in r.text.chars() {
            let word = unit_char(c);
            match segments.last_mut() {
                Some((w, t, _)) if *w == word => t.push(c),
                _ => segments.push((word, c.to_string(), part)),
            }
            if parts.len() > 1 && is_separator(c) {
                part += 1;
            }
        }
        let plain = |text: String| {
            let mut p = MRun { text, ..r.clone() };
            if p.color == Some(color) {
                p.color = None;
                p.sty = None;
            }
            p
        };
        let mut pieces: Vec<MRun> = Vec::new();
        for (word, text, k) in segments {
            let piece = if word && units_of(k).iter().any(|u| *u == text.trim_end_matches(is_superscript)) {
                MRun { text, sty: Some(MSty::Plain), color: Some(color), ..r.clone() }
            } else {
                plain(text)
            };
            // ISO 80000: a thin space between a number and its unit.
            if piece.color == Some(color)
                && let Some(last) = pieces.last_mut()
                && last.text.ends_with(|c: char| c.is_ascii_digit())
            {
                last.text.push('\u{2009}');
            }
            match pieces.last_mut() {
                Some(last) if last.sty == piece.sty && last.color == piece.color && last.brk.is_none() && piece.brk.is_none() => {
                    last.text.push_str(&piece.text)
                }
                _ => pieces.push(piece),
            }
        }
        if pieces.is_empty() {
            out.push(MNode::Run(r));
        } else {
            out.extend(pieces.into_iter().map(MNode::Run));
        }
    }
    *root = out;
}

/// While a calculation is typed: the units in the argument the caret is in (`a`, units `off`
/// into it) get the Unit style at once, as the recalculation would give them. Only that
/// argument, not the structures in it, so the caret's path stays valid; the caret moves past a
/// thin space set between a number and its unit. Returns the caret's new offset.
pub(crate) fn style_units_typing(a: &mut wordcraft_doc::math::Arg, off: usize, opts: &Options, color: Rgb) -> usize {
    use wordcraft_doc::math::MNode;
    let flat = |a: &wordcraft_doc::math::Arg| -> Vec<char> {
        a.iter()
            .flat_map(|n| match n {
                MNode::Run(r) => r.text.chars().collect::<Vec<_>>(),
                _ => vec!['\u{FFFC}'],
            })
            .collect()
    };
    // While typing, the parameters aren't known yet: a unit is one that follows a number (`4.5 m`),
    // never a name being defined (`L =`, which is also litres).
    let text = to_linear(a);
    let after_number = |u: &str| {
        text.match_indices(u).any(|(i, _)| {
            let head = text.get(..i).unwrap_or_default().trim_end_matches([' ', '\u{2009}']);
            head.ends_with(|c: char| c.is_ascii_digit()) && !text.get(i + u.len()..).unwrap_or_default().starts_with(char::is_alphanumeric)
        })
    };
    let units: Vec<String> = Worksheet::new(*opts).units_in(&text).into_iter().filter(|u| after_number(u)).collect();
    let before = flat(a);
    // At the depth limit: this argument's runs only.
    style_units(a, &units, color, MAX_DEPTH);
    let after = flat(a);
    // Walk the old text to the caret through the new one, past the thin spaces added.
    let (mut i, mut j) = (0usize, 0usize);
    while i < off.min(before.len()) {
        match (before.get(i), after.get(j)) {
            (Some(x), Some(y)) if x == y => {
                i += 1;
                j += 1;
            }
            (_, Some('\u{2009}')) => j += 1,
            _ => return off.min(after.len()),
        }
    }
    j
}
