//! Read real TeX column definitions and split cells only at outer level.
//! Matrix separators, \&, arguments and nested environments stay intact.
use super::{arg, group, reader::Reader};
use anyhow::{Result, ensure};
use md2star_rs::ast::Align;
use std::fmt::Write as _;

pub(super) fn spec(aligns: &[Align], count: usize) -> String {
    let mut s = String::new();
    for i in 0..count.max(1) {
        s.push_str(match aligns.get(i).copied().unwrap_or_default() {
            Align::Default => "X|",
            Align::Left => r">{\raggedright\arraybackslash}X|",
            Align::Center => r">{\centering\arraybackslash}X|",
            Align::Right => r">{\raggedleft\arraybackslash}X|",
        });
    }
    s
}

const MAX_COLS: usize = 1024;
fn columns(mut spec: &str, depth: usize) -> Result<Vec<Align>> {
    ensure!(depth < 24, "LaTeX 表格列定义嵌套过深");
    let mut out = vec![];
    let mut modifier = None;
    while let Some(c) = spec.chars().next() {
        spec = &spec[c.len_utf8()..];
        let align = match c {
            'l' | 'L' => Align::Left,
            'r' | 'R' | 'S' => Align::Right,
            'c' | 'C' => Align::Center,
            'X' | 'p' | 'b' | 'm' => {
                if c != 'X' {
                    arg(&mut spec);
                }
                if c == 'X' {
                    group(&mut spec, '[', ']');
                }
                Align::Default
            }
            '>' => {
                let style = arg(&mut spec).unwrap_or("");
                modifier = if style.contains(r"\raggedleft") || style.contains(r"\RaggedLeft") {
                    Some(Align::Right)
                } else if style.contains(r"\centering") || style.contains(r"\Centering") {
                    Some(Align::Center)
                } else if style.contains(r"\raggedright") || style.contains(r"\RaggedRight") {
                    Some(Align::Left)
                } else {
                    None
                };
                continue;
            }
            '@' | '!' | '<' => {
                arg(&mut spec);
                continue;
            }
            '*' => {
                let count = arg(&mut spec)
                    .and_then(|s| s.trim().parse::<usize>().ok())
                    .unwrap_or(1);
                let pattern = columns(arg(&mut spec).unwrap_or(""), depth + 1)?;
                ensure!(
                    count <= MAX_COLS && count * pattern.len() + out.len() <= MAX_COLS,
                    "LaTeX 表格列数过多"
                );
                for _ in 0..count {
                    out.extend_from_slice(&pattern)
                }
                continue;
            }
            '[' => {
                let mut rest = spec;
                if let Some((_, s)) = rest.split_once(']') {
                    rest = s;
                }
                spec = rest;
                continue;
            }
            _ => continue,
        };
        ensure!(out.len() < MAX_COLS, "LaTeX 表格列数过多");
        out.push(modifier.take().unwrap_or(align));
    }
    Ok(out)
}

fn cell(raw: &str, reader: &mut Reader, d: usize, header: bool) -> Result<(String, usize)> {
    let mut raw = raw.trim();
    let mut span = 1;
    if let Some(mut tail) = raw.strip_prefix(r"\multicolumn") {
        let columns = arg(&mut tail)
            .and_then(|n| n.parse().ok())
            .unwrap_or(1usize);
        arg(&mut tail);
        if let Some(text) = arg(&mut tail) {
            raw = text.trim();
            span = columns.clamp(1, MAX_COLS);
        }
    }
    if let Some(mut tail) = raw.strip_prefix(r"\multirow") {
        arg(&mut tail);
        arg(&mut tail);
        if let Some(text) = arg(&mut tail) {
            raw = text.trim();
        }
    }
    if header
        && let Some(mut tail) = raw.strip_prefix(r"\textbf")
        && let Some(inner) = arg(&mut tail)
        && tail.trim().is_empty()
    {
        raw = inner;
    }
    Ok((
        reader
            .parse(raw, d + 1, None)?
            .trim()
            .replace('|', r"\|")
            .replace("  \n", "<br>")
            .replace('\n', " "),
        span,
    ))
}

pub(super) fn read(
    reader: &mut Reader,
    mut body: &str,
    extended: bool,
    d: usize,
) -> Result<String> {
    if extended {
        arg(&mut body);
    }
    group(&mut body, '[', ']');
    let aligns = columns(arg(&mut body).unwrap_or(""), 0)?;
    let mut table = String::new();
    let mut row = Vec::<String>::new();
    let mut raw = String::new();
    let mut braces = 0usize;
    let mut environments = 0usize;
    let mut math = None;
    loop {
        let split = braces == 0 && environments == 0 && math.is_none();
        let end = body.is_empty();
        let mut end_row = end;
        let mut end_cell = end;
        if !end {
            let n = body
                .find(['\\', '$', '{', '}', '&', '%'])
                .unwrap_or(body.len());
            raw.push_str(&body[..n]);
            body = &body[n..];
            let Some(c) = body.chars().next() else {
                continue;
            };
            body = &body[1..];
            match c {
                '%' => {
                    body = body.split_once('\n').map_or("", |(_, tail)| tail);
                    continue;
                }
                '&' if split => end_cell = true,
                '{' => braces += 1,
                '}' => braces = braces.saturating_sub(1),
                '$' => {
                    if math == Some('$') {
                        math = None;
                    } else if math.is_none() {
                        math = Some('$');
                    }
                }
                '\\' => {
                    let n = body.bytes().take_while(u8::is_ascii_alphabetic).count();
                    let len = if n == 0 {
                        body.chars().next().map_or(0, char::len_utf8)
                    } else {
                        n
                    };
                    let name = &body[..len];
                    body = &body[len..];
                    match name {
                        "begin" => environments += 1,
                        "end" => environments = environments.saturating_sub(1),
                        "(" | "[" => math = name.chars().next(),
                        ")" if math == Some('(') => math = None,
                        "]" if math == Some('[') => math = None,
                        "\\" | "tabularnewline" | "cr" if split => {
                            body = body.strip_prefix('*').unwrap_or(body);
                            group(&mut body, '[', ']');
                            end_cell = true;
                            end_row = true;
                        }
                        "hline" | "toprule" | "midrule" | "bottomrule" | "addlinespace"
                            if split =>
                        {
                            group(&mut body, '[', ']');
                            continue;
                        }
                        "cline" | "cmidrule" if split => {
                            group(&mut body, '(', ')');
                            arg(&mut body);
                            continue;
                        }
                        "noalign" | "rowcolor" | "arrayrulecolor" if split => {
                            group(&mut body, '[', ']');
                            arg(&mut body);
                            continue;
                        }
                        "endhead" | "endfirsthead" | "endfoot" | "endlastfoot" if split => continue,
                        _ => {}
                    }
                    if !end_cell {
                        raw.push('\\');
                        raw.push_str(name);
                        continue;
                    }
                }
                _ => {}
            }
            if !end_cell {
                raw.push(c);
                continue;
            }
        }
        if end_row && raw.trim().is_empty() && row.is_empty() {
            if end {
                break;
            }
            continue;
        }
        let (value, span) = cell(&raw, reader, d, table.is_empty())?;
        raw.clear();
        ensure!(row.len() + span <= MAX_COLS, "LaTeX 表格列数过多");
        row.push(value);
        row.resize(row.len() + span - 1, String::new());
        if end_row {
            let first = table.is_empty();
            let count = row.len();
            table.push('|');
            for column in row.drain(..) {
                write!(table, " {column} |")?;
            }
            table.push('\n');
            if first {
                table.push('|');
                for i in 0..count {
                    let marker =
                        super::super::table_delimiter(aligns.get(i).copied().unwrap_or_default());
                    write!(table, " {marker} |")?;
                }
                table.push('\n');
            }
            if end {
                break;
            }
        }
    }
    Ok(table)
}
