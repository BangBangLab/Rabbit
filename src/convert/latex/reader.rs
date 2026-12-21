//! Read text and structured math without expanding macros or following files.
mod commands;
mod environments;
mod lists;

use super::{arg, code, group, language};
use anyhow::{Result, ensure};
use lists::Items;
use std::fmt::Write as _;

pub(super) struct Reader {
    chapters: bool,
    parts: bool,
    notes: Vec<(String, String)>,
}

fn math(s: &mut &str, out: &mut String) -> Result<bool> {
    if let Some((start, end, display)) = [
        ("$$", "$$", true),
        ("$", "$", false),
        (r"\[", r"\]", true),
        (r"\(", r"\)", false),
    ]
    .into_iter()
    .find(|(start, _, _)| s.starts_with(start))
    {
        let tail = &s[start.len()..];
        if let Some((i, _)) = tail
            .match_indices(end)
            .find(|(i, _)| !tail[..*i].ends_with('\\'))
        {
            let tex = tail[..i].trim();
            if display {
                write!(out, "\n\n$$\n{tex}\n$$\n\n")?;
            } else {
                write!(out, "${tex}$")?;
            }
            *s = &tail[i + end.len()..];
        } else {
            out.push_str(start);
            *s = tail;
        }
        return Ok(true);
    }
    Ok(false)
}

fn escape(s: &mut &str, out: &mut String) {
    if let Some(c) = s.chars().next() {
        match c {
            '\\' => out.push_str("  \n"),
            ',' | ';' | ' ' => out.push(' '),
            '$' => out.push_str(r"\$"),
            '%' | '#' | '_' | '{' | '}' | '&' => out.push(c),
            _ => {
                out.push('\\');
                out.push(c);
            }
        }
        *s = &s[c.len_utf8()..];
    } else {
        out.push('\\');
    }
}

impl Reader {
    pub(super) fn parse(&mut self, mut s: &str, d: usize, list: Option<bool>) -> Result<String> {
        ensure!(d < 64, "LaTeX 嵌套层次过深");
        let mut out = String::new();
        let mut items = Items::default();
        let mut code_hint = None;
        while !s.is_empty() {
            let n = s.find(['\\', '%', '$', '~']).unwrap_or(s.len());
            if s[..n].contains('*') {
                out.push_str(&s[..n].replace('*', r"\*"));
            } else {
                out.push_str(&s[..n]);
            }
            s = &s[n..];
            if s.is_empty() {
                break;
            }
            if s.starts_with('%') {
                if let Some((tag, rest)) = s.split_once('\n')
                    && (rest.starts_with(r"\begin{verbatim}")
                        || rest.starts_with(r"\begin{Verbatim}")
                        || rest.starts_with(r"\begin{RabbitCode}"))
                {
                    code_hint = tag.strip_prefix("% language=").and_then(language);
                }
                s = s.split_once('\n').map_or("", |(_, rest)| rest);
                continue;
            }
            if s.starts_with('~') {
                out.push(' ');
                s = &s[1..];
                continue;
            }
            if math(&mut s, &mut out)? {
                continue;
            }
            s = &s[1..];
            let n = s.bytes().take_while(u8::is_ascii_alphabetic).count();
            if n == 0 {
                escape(&mut s, &mut out);
                continue;
            }
            let name = &s[..n];
            s = &s[n..];
            let original = s;
            let starred = s.starts_with('*');
            if starred {
                s = &s[1..];
            }
            let optional = group(&mut s, '[', ']');
            match name {
                "begin" => self.environment(&mut s, d, list.is_some(), &mut code_hint, &mut out)?,
                "item" => {
                    items.start(&mut out, list, optional)?;
                    s = s.trim_start();
                }
                "tightlist" if list.is_some() => {}
                "def" if list.is_some() => {
                    if let Some(tail) = lists::label_definition(s) {
                        s = tail;
                    } else {
                        out.push_str(r"\def");
                        s = original;
                    }
                }
                "setcounter" if list == Some(true) => {
                    if let Some(key) = arg(&mut s)
                        && key.starts_with("enum")
                        && let Some(n) = arg(&mut s).and_then(|s| s.trim().parse().ok())
                    {
                        items.counter = n;
                    } else {
                        out.push_str(r"\setcounter");
                        s = original;
                    }
                }
                "section" | "chapter" | "part" | "subsection" | "subsubsection" | "paragraph"
                | "subparagraph" | "title" => {
                    self.heading(name, &mut s, d, &mut out)?;
                }
                "textbf" | "emph" | "textit" | "underline" | "sout" | "texttt" | "textrm"
                | "textnormal" | "caption" | "footnote" | "RabbitMark" | "textsuperscript"
                | "textsubscript" | "pandocbounded" | "passthrough" => {
                    if let Some(content) = arg(&mut s) {
                        self.inline(name, content, d, &mut out)?;
                    }
                }
                "rule" => {
                    arg(&mut s);
                    arg(&mut s);
                    out.push_str("\n\n---\n\n");
                }
                "setlength" => {
                    arg(&mut s);
                    arg(&mut s);
                }
                "Needspace" | "needspace" => {
                    arg(&mut s);
                }
                "newpage" | "clearpage" => write!(out, "\n\n{}\n\n", crate::syntax::PAGE_BREAK)?,
                "par" | "bigskip" | "medskip" => out.push_str("\n\n"),
                "newline" | "linebreak" => {
                    s = s.strip_prefix("{}").unwrap_or(s);
                    out.push_str("  \n");
                }
                "tableofcontents" => write!(out, "\n\n{}\n\n", crate::syntax::TOC)?,
                "noindent" | "maketitle" | "centering" | "smallskip" => {}
                "textbackslash" | "textasciitilde" | "textasciicircum" => {
                    out.push(match name {
                        "textbackslash" => '\\',
                        "textasciitilde" => '~',
                        _ => '^',
                    });
                    if s.starts_with("{}") {
                        s = &s[2..];
                    }
                }
                "verb" => {
                    if let Some(c) = s.chars().next()
                        && let Some((code, rest)) = s[c.len_utf8()..].split_once(c)
                    {
                        out.push_str(&code::inline(code));
                        s = rest;
                    }
                }
                _ if self.link(name, &mut s, optional, d, &mut out)? => {}
                _ => {
                    write!(out, "\\{name}")?;
                    s = original;
                }
            }
        }
        if list.is_some() {
            return Ok(items.finish(&mut out));
        }
        Ok(out)
    }
}

pub fn read(source: &str) -> Result<String> {
    let cleaned = source.replace("\r\n", "\n");
    let (preamble, body) = cleaned
        .split_once(r"\begin{document}")
        .unwrap_or(("", &cleaned));
    let body = body.split_once(r"\end{document}").map_or(body, |(b, _)| b);
    let mut reader = Reader {
        chapters: body.contains(r"\chapter{")
            || body.contains(r"\chapter*{")
            || body.contains(r"\chapter["),
        parts: body.contains(r"\part{") || body.contains(r"\part*{") || body.contains(r"\part["),
        notes: vec![],
    };
    let mut out = String::new();
    if let Some((_, mut rest)) = preamble.split_once(r"\title")
        && let Some(title) = arg(&mut rest)
    {
        writeln!(out, "# {}\n", reader.parse(title, 0, None)?)?;
    }
    let content = reader.parse(body, 0, None)?;
    let mut empty = false;
    let mut fence = None;
    for line in content.trim().lines() {
        let s = line.trim();
        if let Some((ch, n)) = fence {
            if s.len() >= n && s.bytes().all(|b| b == ch) {
                fence = None;
            }
        } else if s.starts_with("```") || s.starts_with("~~~") {
            let ch = s.as_bytes()[0];
            fence = Some((ch, s.bytes().take_while(|&b| b == ch).count()));
        }
        if fence.is_none() && line.trim().is_empty() {
            if !empty {
                out.push('\n');
            }
            empty = true;
        } else {
            empty = false;
            writeln!(out, "{line}")?;
        }
    }
    if !reader.notes.is_empty() {
        out.push('\n');
        for (key, note) in reader.notes {
            writeln!(out, "[^{key}]: {}", note.trim().replace('\n', "\n    "))?;
        }
    }
    Ok(out)
}
