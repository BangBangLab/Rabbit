//! Rebuild Markdown from rows in reading order.
use super::{Role, Row, columns, math};
use std::fmt::Write as _;

impl Row {
    pub(super) fn render(&self) -> String {
        if let [(Role::Equation, tex)] = self.spans.as_slice() {
            return crate::media::math_markup(tex, true);
        }
        let mut text = String::new();
        for (role, s) in &self.spans {
            let literal;
            let s = if self.place.is_some()
                && !self.block
                && !self.code()
                && !matches!(
                    role,
                    Role::Equation | Role::Code | Role::Reference | Role::Link(_) | Role::Markup
                )
                && s.contains(['*', '$'])
            {
                literal = s.replace('*', r"\*").replace('$', r"\$");
                &literal
            } else {
                s
            };
            if *role == Role::Reference
                && s.starts_with('[')
                && s.ends_with(']')
                && self.place.is_some()
            {
                text.push_str("[^");
                text.push_str(&s[1..]);
                continue;
            }
            let sign = match role {
                Role::Bold => "**",
                Role::Italic => "*",
                Role::Sup => "^",
                Role::Sub => "~",
                Role::Highlight => "==",
                Role::Strike => "~~",
                Role::Underline => "<u>",
                Role::Equation => "$",
                Role::Code if !self.code() => "`",
                _ => "",
            };
            if !sign.is_empty() && !s.trim().is_empty() {
                let before = s.len() - s.trim_start().len();
                text.push_str(&s[..before]);
                text.push_str(sign);
                text.push_str(s.trim());
                text.push_str(if *role == Role::Underline {
                    "</u>"
                } else {
                    sign
                });
                text.push_str(&s[s.trim_end().len()..]);
            } else {
                text.push_str(s);
            }
        }
        text
    }
    pub(super) fn candidate(&self, normal: f64, text: &str) -> bool {
        !self.block
            && !self.code()
            && !self.scanned
            && !text.contains('\t')
            && !self
                .spans
                .iter()
                .any(|(r, _)| matches!(r, Role::Equation | Role::Quote | Role::Heading(_)))
            && text.chars().take(151).count() <= 150
            && !list_item(text)
            && !text.ends_with(['。', ',', '，', '；', ';'])
            && (self.size >= normal * 1.14
                || self.size >= normal * 1.065 && self.spans.iter().any(|(r, _)| *r == Role::Bold))
    }
    fn heading(&self, normal: f64, text: &str, sizes: &[i32]) -> u8 {
        if let Some(level) = self.spans.iter().find_map(|(r, _)| {
            if let Role::Heading(n) = r {
                Some(*n)
            } else {
                None
            }
        }) {
            return level;
        }
        if !self.candidate(normal, text) {
            return 0;
        }
        let height = (self.size * 2.).round() as i32;
        (1 + sizes.partition_point(|s| *s > height)).min(6) as u8
    }
}

fn table_line(output: &mut String, line: &str) {
    output.push('|');
    for cell in line.split('\t') {
        output.push(' ');
        output.push_str(&cell.trim().replace('|', r"\|"));
        output.push_str(" |");
    }
    output.push('\n');
}
pub(super) fn list_item(text: &str) -> bool {
    let trimmed = text.trim_start();
    let digits = trimmed.bytes().take_while(u8::is_ascii_digit).count();
    trimmed.starts_with(['•', '◦', '▪', '●', '☐', '☑', '✓', '⊠', '□'])
        || ["[x]", "[ ]", "[X]"].iter().any(|p| trimmed.starts_with(p))
        || (digits > 0
            && (trimmed[digits..].starts_with(')')
                || trimmed[digits..]
                    .strip_prefix('.')
                    .is_some_and(|rest| !rest.starts_with(|c: char| c.is_ascii_digit()))))
}
pub(super) fn normal_size(rows: &[Row]) -> f64 {
    let mut histogram = [0usize; 201];
    for row in rows {
        if row.block
            || row.code()
            || row
                .spans
                .iter()
                .any(|(r, _)| matches!(r, Role::Heading(_) | Role::Equation))
        {
            continue;
        }
        let i = (row.size * 2.).round().clamp(1., 200.) as usize;
        histogram[i] += row
            .spans
            .iter()
            .map(|(_, s)| s.chars().count())
            .sum::<usize>();
    }
    histogram
        .iter()
        .enumerate()
        .filter(|&(_, n)| *n > 0)
        .max_by_key(|&(_, n)| n)
        .map_or(11., |(i, _)| i as f64 * 0.5)
}

fn write_code(output: &mut String, rows: &[(Row, String)]) {
    if !output.is_empty() && !output.ends_with("\n\n") {
        output.push_str("\n\n");
    }
    let ticks = rows
        .iter()
        .map(|(_, line)| line.trim_start().chars().take_while(|c| *c == '`').count() + 1)
        .max()
        .unwrap_or(3)
        .max(3);
    let fence = "`".repeat(ticks);
    let _ = writeln!(output, "{fence}");
    let left = rows.iter().map(|(r, _)| r.x).fold(f64::INFINITY, f64::min);
    for (r, line) in rows {
        let indent = ((r.x - left) / (r.size * 0.525).max(1.))
            .round()
            .clamp(0., 128.) as usize;
        let _ = writeln!(output, "{}{}", " ".repeat(indent), line.trim_end());
    }
    output.push_str(&fence);
}

fn write_table(output: &mut String, rows: &[(Row, String)], normal: f64) -> Option<usize> {
    let (row, source) = &rows[0];
    let text = source.trim();
    let tabs = text.matches('\t').count();
    if !(1..=19).contains(&tabs) || list_item(text) {
        return None;
    }
    let mut end = 1;
    while end < rows.len()
        && rows[end].0.page == row.page
        && !rows[end].0.block
        && !list_item(&rows[end].1)
        && rows[end].1.matches('\t').count() == tabs
        && rows[end].0.y - rows[end - 1].0.y < normal * 4.
    {
        end += 1;
    }
    if end == 1 {
        return None;
    }
    if !output.is_empty() && !output.ends_with("\n\n") {
        output.push_str("\n\n");
    }
    table_line(output, text);
    output.push('|');
    output.push_str(&" --- |".repeat(tabs + 1));
    output.push('\n');
    for (_, line) in &rows[1..end] {
        table_line(output, line);
    }
    output.pop();
    Some(end)
}

pub(super) fn markdown(rows: Vec<Row>) -> String {
    let normal = normal_size(&rows);
    let rows = math::combine(columns::reading_order(rows, normal))
        .into_iter()
        .map(|mut row| {
            let text = row.render();
            if matches!(row.spans.as_slice(), [(Role::Equation, _)]) {
                row.block = true;
            }
            (row, text)
        })
        .filter(|(_, s)| !s.trim().is_empty())
        .collect::<Vec<_>>();
    let mut output = String::new();
    let mut sizes = rows
        .iter()
        .filter(|(r, s)| r.candidate(normal, s.trim()))
        .map(|(r, _)| (r.size * 2.).round() as i32)
        .collect::<Vec<_>>();
    sizes.sort_unstable_by(|a, b| b.cmp(a));
    sizes.dedup();
    let mut prev_heading = false;
    let mut i = 0;
    while i < rows.len() {
        let (row, source) = &rows[i];
        let text = source.trim();
        if i > 0
            && row.place.is_none()
            && rows[i - 1].0.place.is_none()
            && rows[i - 1].0.page != row.page
        {
            output.push_str("\n\n---\n\n");
            prev_heading = false;
        }
        if row.block {
            if !output.is_empty() && !output.ends_with("\n\n") {
                output.push_str("\n\n");
            }
            output.push_str(text);
            prev_heading = true;
            i += 1;
            continue;
        }
        if row.code() {
            let mut end = i + 1;
            while end < rows.len() && rows[end].0.code() && rows[end].0.page == row.page {
                end += 1;
            }
            write_code(&mut output, &rows[i..end]);
            prev_heading = true;
            i = end;
            continue;
        }
        if let Some(count) = write_table(&mut output, &rows[i..], normal) {
            prev_heading = true;
            i += count;
            continue;
        }
        let level = row.heading(normal, text, &sizes);
        let plain;
        let text = if level > 0
            && row
                .spans
                .iter()
                .all(|(r, _)| matches!(r, Role::Bold | Role::Plain | Role::Heading(_)))
        {
            plain = row
                .spans
                .iter()
                .map(|(_, s)| s.as_str())
                .collect::<String>();
            plain.trim()
        } else {
            text
        };
        let task = text.starts_with("[x]") || text.starts_with("[ ]") || text.starts_with("[X]");
        let list = task || text.starts_with(['•', '◦', '▪', '●', '☐', '☑', '✓', '⊠', '□']);
        let quote = row.spans.iter().any(|(r, _)| *r == Role::Quote);
        if i > 0 && !output.ends_with("\n\n") {
            let prev = &rows[i - 1].0;
            let math_wrap = prev.spans.iter().any(|(r, _)| *r == Role::Equation)
                && (prev.x - row.x).abs() < normal
                && row.y - prev.y <= normal.max(prev.size) * 2.3
                && !rows[i - 1]
                    .1
                    .trim_end()
                    .ends_with(['。', '！', '？', '.', '!', '?']);
            if level > 0
                || row.column_start
                || prev_heading
                || quote
                || row.y - prev.y > normal * 1.94
                    && !math_wrap
                    && !(list_item(text) && list_item(&rows[i - 1].1))
                || row.y < prev.y - normal
            {
                output.push_str("\n\n");
            } else if row.scanned
                || list_item(text)
                || text.contains('\t')
                || rows[i - 1].1.contains('\t')
            {
                output.push('\n');
            } else if output.ends_with('-') && text.starts_with(|c: char| c.is_ascii_lowercase()) {
                output.pop();
            } else if output.ends_with(|c: char| c.is_ascii())
                && text.starts_with(|c: char| c.is_ascii())
            {
                output.push(' ');
            }
        }
        if level > 0 {
            output.push_str(&"#".repeat(level as usize));
            output.push(' ');
        }
        if quote {
            output.push_str("> ");
        }
        if task {
            output.push_str(if text.starts_with("[ ]") {
                "- [ ] "
            } else {
                "- [x] "
            });
            output.push_str(text[3..].trim_start());
        } else if list {
            let ch = text.chars().next().unwrap();
            output.push_str(match ch {
                '☐' | '□' => "- [ ] ",
                '☑' | '✓' | '⊠' => "- [x] ",
                _ => "- ",
            });
            output.push_str(text[ch.len_utf8()..].trim_start());
        } else {
            output.push_str(&text.replace('\t', " "));
        }
        prev_heading = level > 0 || quote;
        i += 1;
    }
    output.push('\n');
    output
}
