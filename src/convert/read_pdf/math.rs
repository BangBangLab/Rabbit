//! Conservative reconstruction for PDFs with explicit mathematical fonts.
//! Use the PDF's real fraction bars and script offsets. Never infer fractions
//! from two stacked lines of ordinary text or try to evaluate TeX commands.
use super::{Role, Row, tagged::Hint};
use std::fmt::Write as _;

#[derive(Clone, Debug)]
pub(super) struct Glyph {
    pub text: String,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub size: f64,
}

#[derive(Clone, Copy)]
struct Rule {
    start: f64,
    end: f64,
    y: f64,
}

#[derive(Default)]
pub(super) struct Run {
    glyphs: Vec<Glyph>,
    rules: Vec<Rule>,
}

impl Run {
    pub fn pending(&self) -> bool {
        !self.glyphs.is_empty()
    }
    pub fn fits(&self, hint: Hint, x: f64, y: f64, size: f64, s: &str) -> bool {
        let Some(last) = self.glyphs.last() else {
            return hint == Hint::Math;
        };
        if self.glyphs.len() >= 2048
            || !matches!(hint, Hint::Math | Hint::Roman | Hint::TexBody)
            || s.chars().any(char::is_control)
        {
            return false;
        }
        if matches!(hint, Hint::Roman | Hint::TexBody) {
            if hint == Hint::TexBody
                && (s.trim().is_empty() || s.starts_with(['.', ',', ';', ':', '!', '?']))
            {
                return false;
            }
            if s.chars().any(char::is_alphabetic) {
                // In standard TeX, an operator such as lim uses the upright
                // text font. Avoid swallowing the first word after inline math.
                let mut name = String::new();
                for g in self.glyphs.iter().rev().take(6) {
                    if !g.text.bytes().all(|c| c.is_ascii_lowercase())
                        || (g.y - y).abs() > size * 0.12
                    {
                        break;
                    }
                    name.insert_str(0, &g.text);
                }
                name.push_str(s);
                if !NAMES.iter().any(|op| op.starts_with(&name)) {
                    return false;
                }
            }
        }
        let em = self
            .glyphs
            .iter()
            .rev()
            .take(4)
            .map(|g| g.size)
            .fold(size, f64::max);
        let dx = x - last.x;
        let dy = y - last.y;
        let in_frac = self
            .rules
            .last()
            .is_some_and(|r| x >= r.start - em * 0.2 && x < r.end && y > r.y && y - r.y < em * 2.5);
        let under_operator = size < last.size * 0.85 && dx > -2. * em && dy.abs() < 1.6 * em;
        (dx.abs() < em * 5. || in_frac)
            && dy.abs() < em * 3.5
            && (dx > -em * 0.8 || dy.abs() <= em * 0.33 || in_frac || under_operator)
    }
    pub fn push(&mut self, g: Glyph) {
        if !g.text.trim().is_empty() {
            self.glyphs.push(g);
        }
    }
    pub fn rule(&mut self, a: f64, b: f64, y: f64) {
        if self.pending() && self.rules.len() < 128 && (a - b).abs() > 0.5 {
            self.rules.push(Rule {
                start: a.min(b),
                end: a.max(b),
                y,
            });
        }
    }
    pub fn take(&mut self) -> Option<Glyph> {
        if self.glyphs.is_empty() {
            return None;
        }
        let glyphs = std::mem::take(&mut self.glyphs);
        let rules = std::mem::take(&mut self.rules);
        let mut item = expression(&glyphs, &rules, 0)?;
        if item.text.contains(cjk) {
            let mut clean = String::with_capacity(item.text.len());
            let mut literal = false;
            for c in item.text.chars() {
                if cjk(c) != literal {
                    if literal {
                        clean.push('}')
                    } else {
                        clean.push_str(r"\text{")
                    }
                    literal = !literal;
                }
                clean.push(c);
            }
            if literal {
                clean.push('}');
            }
            item.text = clean;
        }
        if latex_rust::parse(&item.text).is_err() {
            item.text = glyphs.iter().map(|g| g.text.as_str()).collect();
        }
        Some(item)
    }
}

fn tex(token: &str) -> String {
    let mut s = String::new();
    for ch in token.chars() {
        s.push_str(match ch {
            '∫' => r"\int ",
            '∬' => r"\iint ",
            '∭' => r"\iiint ",
            '∮' => r"\oint ",
            '∑' => r"\sum ",
            '∏' => r"\prod ",
            '∞' => r"\infty ",
            '·' | '⋅' => r"\cdot ",
            '±' => r"\pm ",
            '×' => r"\times ",
            '÷' => r"\div ",
            '−' | '–' => "-",
            '→' => r"\to ",
            '⇒' => r"\Rightarrow ",
            '≈' => r"\approx ",
            '≠' => r"\neq ",
            '≤' => r"\leq ",
            '≥' => r"\geq ",
            '∈' => r"\in ",
            '∂' => r"\partial ",
            'α' => r"\alpha ",
            'β' => r"\beta ",
            'γ' => r"\gamma ",
            'δ' => r"\delta ",
            'θ' => r"\theta ",
            'λ' => r"\lambda ",
            'μ' => r"\mu ",
            'σ' => r"\sigma ",
            'π' => r"\pi ",
            'ω' => r"\omega ",
            'ε' => r"\epsilon ",
            'φ' => r"\phi ",
            '∆' | 'Δ' => r"\Delta ",
            '′' => r"\prime ",
            'Σ' => r"\Sigma ",
            'Ω' => r"\Omega ",
            '{' | '}' | '$' | '%' | '#' | '&' | '_' => {
                s.push('\\');
                s.push(ch);
                continue;
            }
            '\\' => r"\backslash ",
            c => {
                s.push(c);
                continue;
            }
        })
    }
    s
}

fn expression(glyphs: &[Glyph], rules: &[Rule], depth: u8) -> Option<Glyph> {
    let first = glyphs.first()?;
    // A stretched parenthesis or integral is not the text's baseline size.
    let large = |s: &str| s.contains(['∫', '∬', '∭', '∮', '∑', '∏', '(', ')', '[', ']', '√']);
    let size = glyphs
        .iter()
        .filter(|g| !large(&g.text))
        .map(|g| g.size)
        .reduce(f64::max)
        .unwrap_or(first.size);
    let left = glyphs.iter().map(|g| g.x).fold(f64::INFINITY, f64::min);
    let end = glyphs
        .iter()
        .map(|g| g.x + g.width)
        .fold(f64::NEG_INFINITY, f64::max);
    let mut excluded = vec![false; glyphs.len()];
    let mut items = vec![];
    if depth < 5 {
        let mut rules = rules.to_vec();
        rules.sort_by(|a, b| (b.end - b.start).total_cmp(&(a.end - a.start)));
        for (i, r) in rules.iter().enumerate() {
            let mut above = vec![];
            let mut below = vec![];
            let mut used = vec![];
            for (n, g) in glyphs.iter().enumerate() {
                let x = g.x + g.width * 0.5;
                if !excluded[n]
                    && x >= r.start - 0.1
                    && x <= r.end + 0.1
                    && (g.y - r.y).abs() < size * 2.5
                {
                    if g.y < r.y {
                        above.push(g.clone())
                    } else {
                        below.push(g.clone())
                    }
                    used.push(n);
                }
            }
            if above.is_empty() || below.is_empty() {
                continue;
            }
            let a = expression(&above, &rules[i + 1..], depth + 1)?;
            let b = expression(&below, &rules[i + 1..], depth + 1)?;
            for n in used {
                excluded[n] = true;
            }
            items.push(Glyph {
                text: format!(r"\frac{{{}}}{{{}}}", a.text, b.text),
                x: r.start,
                width: r.end - r.start,
                size,
                y: r.y + size * 0.25,
            });
        }
    }
    let mut levels = std::collections::BTreeMap::<i32, (usize, f64)>::new();
    for (g, skip) in glyphs.iter().zip(excluded) {
        if skip {
            continue;
        }
        let mut item = g.clone();
        item.text = tex(&g.text);
        if g.size >= size * 0.9 && !large(&g.text) {
            levels
                .entry((g.y * 2.).round() as i32)
                .or_insert((0, g.y))
                .0 += 1;
        }
        items.push(item);
    }
    let base = levels
        .values()
        .max_by_key(|(n, _)| *n)
        .map(|(_, y)| *y)
        .unwrap_or_else(|| items.first().unwrap_or(first).y);
    // A lower limit is often wider than its operator and begins slightly
    // to the left of the 'l' in lim. Collapse names before sorting by x.
    merge_operators(&mut items);
    items.sort_by(|a, b| a.x.total_cmp(&b.x));
    let mut text = String::new();
    let mut script = None;
    for item in items {
        let delta = base - item.y;
        let offset = !text.is_empty()
            && item.size < size * 0.87
            && delta.abs() > size * 0.14
            && !large(&item.text);
        let new = offset.then_some(if delta > 0. { '^' } else { '_' });
        if script != new {
            if script.is_some() {
                if text.ends_with(' ') {
                    text.pop();
                }
                text.push('}');
            }
            if let Some(mark) = new {
                if !text.ends_with(' ') {
                    let _ = write!(text, "{mark}{{");
                } else {
                    text.pop();
                    let _ = write!(text, "{mark}{{");
                }
            }
            script = new;
        }
        text.push_str(&item.text);
    }
    if script.is_some() {
        if text.ends_with(' ') {
            text.pop();
        }
        text.push('}');
    }
    text.truncate(text.trim_end().len());
    Some(Glyph {
        text,
        x: left,
        y: base,
        width: (end - left).max(0.),
        size,
    })
}
const NAMES: &[&str] = &[
    "arcsin", "arccos", "arctan", "lim", "sin", "cos", "tan", "cot", "log", "ln", "exp", "min",
    "max", "sup", "inf", "det",
];
fn merge_operators(items: &mut Vec<Glyph>) {
    let mut i = 0;
    while i < items.len() {
        let start = &items[i];
        if !start.text.starts_with(|c: char| c.is_ascii_lowercase()) {
            i += 1;
            continue;
        }
        let mut name = String::new();
        let mut end = start.x;
        let mut combined = None;
        for (j, item) in items.iter().enumerate().skip(i).take(6) {
            if !item.text.bytes().all(|b| b.is_ascii_lowercase())
                || (start.y - item.y).abs() > 0.12 * start.size
                || (item.x - end).abs() > 0.38 * start.size
                || (start.size - item.size).abs() > 0.12 * start.size
            {
                break;
            }
            name.push_str(&item.text);
            end = item.x + item.width;
            if NAMES.contains(&name.as_str()) {
                let mut glyph = start.clone();
                glyph.text = format!("\\{name} ");
                if let Some(next) = items.get(j + 1)
                    && next.size < start.size * 0.87
                    && next.x >= start.x - start.size
                    && next.x <= end
                {
                    glyph.x = glyph.x.min(next.x);
                }
                glyph.width = end - glyph.x;
                combined = Some((j, glyph));
                break;
            }
            if !NAMES.iter().any(|s| s.starts_with(&name)) {
                break;
            }
        }
        if let Some((last, glyph)) = combined {
            items[i] = glyph;
            items.drain(i + 1..=last);
        }
        i += 1;
    }
}
fn cjk(c: char) -> bool {
    matches!(c,'\u{3400}'..='\u{9fff}'|'\u{f900}'..='\u{faff}')
}
fn standalone(row: &Row) -> Option<&str> {
    if let [(Role::Equation, tex)] = row.spans.as_slice()
        && row.place.is_none()
        && !row.block
    {
        Some(tex)
    } else {
        None
    }
}
/// Restore a common layout of derivations. Only an explicit leading equality
/// on a following display in the same column is interpreted as a continuation.
pub(super) fn combine(mut rows: Vec<Row>) -> Vec<Row> {
    for row in &mut rows {
        if row.place.is_some() || row.block || row.x < 8. * row.size {
            continue;
        }
        if let Some((Role::Equation, tex)) = row.spans.last()
            && tex.starts_with('=')
            && row.spans.len() > 1
        {
            let label = row.spans[..row.spans.len() - 1]
                .iter()
                .map(|(_, s)| s.as_str())
                .collect::<String>();
            let label = label.trim();
            if !label.is_empty() && label.len() <= 24 && label.chars().all(cjk) {
                row.spans = vec![(Role::Equation, format!(r"\text{{{label}}}{tex}"))];
            }
        }
    }
    let mut input = rows.into_iter().peekable();
    let mut out = Vec::with_capacity(input.len());
    while let Some(mut row) = input.next() {
        if let Some(tex) = standalone(&row)
            && let Some((left, right)) = tex.split_once('=')
            && !left.is_empty()
            && !tex.contains(['&', '\n'])
            && tex.len() <= 8192
            && input
                .peek()
                .and_then(standalone)
                .is_some_and(|s| s.starts_with('='))
        {
            let mut body = format!(
                r"\begin{{aligned}}
{left} &= {right}"
            );
            let mut y = row.y;
            while let Some(next) = input.peek()
                && next.page == row.page
                && !next.column_start
                && (next.y - y) > row.size * 0.6
                && next.y - y <= row.size * 3.75
                && next.x >= row.x - row.size
                && next.x <= row.end + row.size
                && let Some(tail) = standalone(next).and_then(|s| s.strip_prefix('='))
                && !tail.contains(['&', '\n'])
                && body.len() + tail.len() <= 24 * 1024
            {
                let _ = write!(body, " \\\\\n  &= {tail}");
                y = next.y;
                input.next();
            }
            if y != row.y {
                body.push_str("\n\\end{aligned}");
                row.spans[0].1 = body;
            }
        }
        out.push(row);
    }
    out
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn uses_geometry_for_limits_and_fraction() {
        let mut run = Run::default();
        for (text, x, y, size) in [
            ("∫", 255., 389., 11.),
            ("1", 266., 393., 8.),
            ("0", 261., 414.5, 8.),
            ("x", 272., 404.6, 11.),
            ("n", 278.7, 400., 8.),
            ("dx", 286., 404.6, 11.),
            ("=", 298., 404.6, 11.),
            ("1", 323., 397., 11.),
            ("n", 314., 412., 11.),
            ("+", 320., 412., 11.),
            ("1", 331., 412., 11.),
        ] {
            run.push(Glyph {
                text: text.into(),
                x,
                y,
                size,
                width: 5.,
            });
        }
        run.rule(313., 339., 402.);
        let tex = run.take().unwrap().text;
        assert_eq!(tex, r"\int_{0}^{1}x^{n}dx=\frac{1}{n+1}");
        assert!(!run.pending());
        assert!(crate::media::formula(&tex, true, false).is_ok());
    }
}
