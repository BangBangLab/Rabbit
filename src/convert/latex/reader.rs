//! Read text and structured math without expanding macros or following files.
use super::{arg, code, env_body, group, language, table};
use anyhow::{Result, ensure};
use std::fmt::Write as _;
fn label_name(key: &str) -> String {
    if let Some(hex) = key.strip_prefix("rabbit-")
        && hex.len().is_multiple_of(2)
        && hex.bytes().all(|b| b.is_ascii_hexdigit())
        && let Ok(bytes) = (0..hex.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&hex[i..i + 2], 16))
            .collect::<Result<Vec<_>, _>>()
        && let Ok(id) = String::from_utf8(bytes)
        && !id.chars().any(char::is_control)
    {
        return id;
    }
    denormalize(key)
}

fn denormalize(s: &str) -> String {
    s.replace(r"\ ", " ")
        .replace(r"\textasciitilde{}", "~")
        .replace(r"\textasciicircum{}", "^")
        .replace(r"\%", "%")
        .replace(r"\$", "$")
        .replace(r"\#", "#")
        .replace(r"\_", "_")
        .replace(r"\&", "&")
        .replace(r"\{", "{")
        .replace(r"\}", "}")
        .replace(r"\textbackslash{}", r"\")
}

pub(super) struct Reader {
    chapters: bool,
    parts: bool,
    notes: Vec<(String, String)>,
}
fn close_item(out: &mut String, items: &mut String, prefix: usize) {
    let mut lines = out.trim().lines();
    if let Some(first) = lines.next() {
        if !items.is_empty() {
            items.push('\n');
        }
        items.push_str(first.trim_end());
        for line in lines {
            items.push('\n');
            if !line.trim().is_empty() {
                items.extend(std::iter::repeat_n(' ', prefix));
                items.push_str(line.trim_end());
            }
        }
    }
    out.clear();
}
impl Reader {
    pub(super) fn parse(&mut self, mut s: &str, d: usize, list: Option<bool>) -> Result<String> {
        ensure!(d < 64, "LaTeX 嵌套层次过深");
        let mut out = String::new();
        let mut counter = 0;
        let mut items = String::new();
        let mut prefix = 0;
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
                    s = &tail[i + end.len()..];
                } else {
                    out.push_str(start);
                    s = tail;
                }
                continue;
            }
            s = &s[1..];
            let n = s.bytes().take_while(u8::is_ascii_alphabetic).count();
            if n == 0 {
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
                    s = &s[c.len_utf8()..];
                } else {
                    out.push('\\');
                }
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
                "begin" => {
                    let Some(env) = arg(&mut s) else {
                        out.push_str(r"\begin");
                        continue;
                    };
                    let Some(mut body) = env_body(&mut s, env) else {
                        write!(out, "\\begin{{{env}}}")?;
                        continue;
                    };
                    let nested_list =
                        list.is_some() && matches!(env, "enumerate" | "itemize" | "description");
                    if nested_list {
                        out.truncate(out.trim_end().len());
                        out.push('\n');
                    } else {
                        out.push_str("\n\n");
                    }
                    match env.trim_end_matches('*') {
                        "itemize" | "enumerate" | "description" => {
                            let nested = self.parse(body, d + 1, Some(env == "enumerate"))?;
                            out.push_str(nested.trim());
                        }
                        "quote" | "quotation" | "verse" => {
                            for line in self.parse(body, d + 1, None)?.trim().lines() {
                                writeln!(out, "> {line}")?;
                            }
                        }
                        "verbatim" | "Verbatim" | "RabbitCode" | "lstlisting" | "minted"
                        | "Highlighting" => {
                            let opt = if matches!(env, "verbatim" | "verbatim*" | "RabbitCode")
                                || body.starts_with('\n')
                            {
                                ""
                            } else {
                                group(&mut body, '[', ']').unwrap_or("")
                            };
                            let lang = if env == "minted" {
                                arg(&mut body).and_then(language)
                            } else if env.starts_with("lstlisting") {
                                opt.split(',').find_map(|item| {
                                    let (key, value) = item.split_once('=')?;
                                    key.trim()
                                        .eq_ignore_ascii_case("language")
                                        .then(|| language(value))
                                        .flatten()
                                })
                            } else {
                                code_hint.take()
                            }
                            .unwrap_or_default();
                            let decoded;
                            if env == "Highlighting"
                                || (env == "Verbatim"
                                    && opt.contains("commandchars")
                                    && body.contains(r"\PY"))
                            {
                                decoded = code::highlighted(body, 0)?;
                                body = &decoded;
                            }
                            let code = body.strip_prefix('\n').unwrap_or(body);
                            let code = code.strip_suffix('\n').unwrap_or(code);
                            writeln!(out, "{}", crate::convert::code_block(code, lang))?;
                        }
                        "align" | "alignat" | "gather" | "multline" | "eqnarray" => {
                            let kind = if env.starts_with("gather") {
                                "gathered"
                            } else {
                                "aligned"
                            };
                            writeln!(
                                out,
                                "$$\n\\begin{{{kind}}}\n{}\n\\end{{{kind}}}\n$$",
                                body.trim()
                            )?;
                        }
                        "equation" | "displaymath" | "math" => {
                            writeln!(out, "$$\n{}\n$$", body.trim())?
                        }
                        "tabular" | "tabularx" | "longtable" | "xltabular" => {
                            out.push_str(&table::read(
                                self,
                                body,
                                matches!(env, "tabularx" | "tabular*" | "xltabular"),
                                d,
                            )?)
                        }
                        "center" | "figure" | "abstract" | "table" | "flushleft" | "flushright"
                        | "document" | "Shaded" => {
                            out.push_str(self.parse(body, d + 1, None)?.trim())
                        }
                        _ => write!(out, "\\begin{{{env}}}{body}\\end{{{env}}}")?,
                    }
                    out.push_str("\n\n");
                }
                "item" => {
                    if list.is_some() {
                        close_item(&mut out, &mut items, prefix);
                    }
                    counter = u64::saturating_add(counter, 1);
                    if list.is_none() && !out.trim().is_empty() && !out.ends_with('\n') {
                        out.push('\n');
                    }
                    prefix = if list == Some(true) && optional.is_none() {
                        counter.to_string().len() + 2
                    } else {
                        2
                    };
                    match optional {
                        Some(r"$\boxtimes$") => out.push_str("- [x] "),
                        Some(r"$\square$") => out.push_str("- [ ] "),
                        Some(label) => write!(out, "- **{label}** ")?,
                        _ if list == Some(true) => write!(out, "{counter}. ")?,
                        _ => out.push_str("- "),
                    }
                    s = s.trim_start();
                }
                "tightlist" if list.is_some() => {}
                "def" if list.is_some() => {
                    let mut tail = s.trim_start();
                    if let Some(label) = tail.strip_prefix(r"\label")
                        && let Some(key) = [
                            "enumiv", "enumiii", "enumii", "enumi", "itemiv", "itemiii", "itemii",
                            "itemi",
                        ]
                        .into_iter()
                        .find(|key| label.starts_with(key))
                        && {
                            tail = &label[key.len()..];
                            arg(&mut tail).is_some()
                        }
                    {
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
                        counter = n;
                    } else {
                        out.push_str(r"\setcounter");
                        s = original;
                    }
                }
                "section" | "chapter" | "part" | "subsection" | "subsubsection" | "paragraph"
                | "subparagraph" | "title" => {
                    let section = 1 + usize::from(self.chapters) + usize::from(self.parts);
                    let level = match name {
                        "section" => section,
                        "chapter" => 1 + usize::from(self.parts),
                        "subsection" => section + 1,
                        "subsubsection" => section + 2,
                        "paragraph" => section + 3,
                        "subparagraph" => section + 4,
                        _ => 1,
                    };
                    if let Some(title) = arg(&mut s) {
                        let title = self.parse(title, d + 1, None)?;
                        write!(out, "\n\n{} {title}", "#".repeat(level.min(6)))?;
                        if let Some(mut tail) = s.trim_start().strip_prefix(r"\label")
                            && let Some(key) = arg(&mut tail)
                        {
                            let id = label_name(key);
                            if id != crate::syntax::anchor_name(&title)
                                && !id.contains(['{', '}'])
                                && !id.chars().any(char::is_whitespace)
                            {
                                write!(out, " {{#{id}}}")?;
                            }
                            s = tail;
                        }
                        out.push_str("\n\n");
                    }
                }
                "textbf" | "emph" | "textit" | "underline" | "sout" | "texttt" | "textrm"
                | "textnormal" | "caption" | "footnote" | "RabbitMark" | "textsuperscript"
                | "textsubscript" | "pandocbounded" | "passthrough" => {
                    if let Some(content) = arg(&mut s) {
                        let delimiter = match name {
                            "textbf" => "**",
                            "emph" | "textit" => "*",
                            "sout" => "~~",
                            "RabbitMark" => "==",
                            "textsuperscript" => "^",
                            "textsubscript" => "~",
                            "texttt" => "`",
                            _ => "",
                        };
                        let mut raw = content;
                        let note = if name == "footnote" {
                            if let Some(mut rest) = raw.trim_start().strip_prefix(r"\label")
                                && let Some(key) = arg(&mut rest)
                                && let Some(id) = key.strip_prefix("rfn-")
                            {
                                raw = rest;
                                Some(label_name(id))
                            } else {
                                None
                            }
                        } else {
                            None
                        };
                        let content = if name == "texttt" {
                            denormalize(content)
                        } else {
                            self.parse(raw, d + 1, None)?
                        };
                        if name == "texttt" {
                            out.push_str(&code::inline(&content));
                        } else if name == "underline" {
                            write!(out, "<u>{content}</u>")?;
                        } else if name == "footnote" {
                            let key = note
                                .filter(|s| !s.is_empty() && !s.contains([']', '[', '\n', '\r']))
                                .unwrap_or_else(|| (self.notes.len() + 1).to_string());
                            write!(out, "[^{key}]")?;
                            self.notes.push((key, content));
                        } else if name == "textsuperscript"
                            && let Some(key) = raw
                                .strip_prefix(r"\ref{rfn-")
                                .and_then(|s| s.strip_suffix('}'))
                        {
                            write!(out, "[^{}]", label_name(key))?;
                        } else {
                            write!(out, "{delimiter}{content}{delimiter}")?;
                        }
                    }
                }
                "hyperref" | "hyperlink" => {
                    let id = if name == "hyperlink" {
                        arg(&mut s)
                    } else {
                        optional
                    };
                    if let Some(id) = id
                        && let Some(label) = arg(&mut s)
                    {
                        write!(
                            out,
                            "[{}](#{})",
                            self.parse(label, d + 1, None)?,
                            label_name(id)
                        )?;
                    } else {
                        write!(out, "\\{name}")?;
                        s = original;
                    }
                }
                "ref" | "autoref" | "eqref" | "pageref" => {
                    if let Some(key) = arg(&mut s) {
                        let id = label_name(key);
                        write!(out, "[{id}](#{id})")?;
                    }
                }
                "href" | "url" => {
                    if let Some(url) = arg(&mut s) {
                        let label = if name == "href" {
                            self.parse(arg(&mut s).unwrap_or(url), d + 1, None)?
                        } else {
                            denormalize(url)
                        };
                        write!(out, "[{label}]({})", denormalize(url))?;
                    }
                }
                "includegraphics" => {
                    if let Some(path) = arg(&mut s) {
                        write!(out, "![图片]({})", denormalize(path).replace(' ', "%20"))?;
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
                _ => {
                    write!(out, "\\{name}")?;
                    s = original;
                }
            }
        }
        if list.is_some() {
            close_item(&mut out, &mut items, prefix);
            return Ok(items);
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
