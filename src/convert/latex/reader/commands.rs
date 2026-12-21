//! Decode heading labels, inline formatting, links and footnote references.
use super::Reader;
use crate::convert::latex::{arg, code};
use anyhow::Result;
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

impl Reader {
    pub(super) fn heading(
        &mut self,
        name: &str,
        s: &mut &str,
        d: usize,
        out: &mut String,
    ) -> Result<()> {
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
        if let Some(title) = arg(s) {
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
                *s = tail;
            }
            out.push_str("\n\n");
        }
        Ok(())
    }

    pub(super) fn inline(
        &mut self,
        name: &str,
        content: &str,
        d: usize,
        out: &mut String,
    ) -> Result<()> {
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
        Ok(())
    }

    pub(super) fn link(
        &mut self,
        name: &str,
        s: &mut &str,
        optional: Option<&str>,
        d: usize,
        out: &mut String,
    ) -> Result<bool> {
        match name {
            "hyperref" | "hyperlink" => {
                let id = if name == "hyperlink" {
                    arg(s)
                } else {
                    optional
                };
                if let Some(id) = id
                    && let Some(label) = arg(s)
                {
                    write!(
                        out,
                        "[{}](#{})",
                        self.parse(label, d + 1, None)?,
                        label_name(id)
                    )?;
                } else {
                    return Ok(false);
                }
            }
            "ref" | "autoref" | "eqref" | "pageref" => {
                if let Some(key) = arg(s) {
                    let id = label_name(key);
                    write!(out, "[{id}](#{id})")?;
                }
            }
            "href" | "url" => {
                if let Some(url) = arg(s) {
                    let label = if name == "href" {
                        self.parse(arg(s).unwrap_or(url), d + 1, None)?
                    } else {
                        denormalize(url)
                    };
                    write!(out, "[{label}]({})", denormalize(url))?;
                }
            }
            "includegraphics" => {
                if let Some(path) = arg(s) {
                    write!(out, "![图片]({})", denormalize(path).replace(' ', "%20"))?;
                }
            }
            _ => return Ok(false),
        }
        Ok(true)
    }
}
