//! Read syntax-highlighter markup without executing definitions or expanding
//! user commands. Only unwrap known Pandoc and Pygments token containers.
use super::arg;
use anyhow::{Result, ensure};

pub(super) fn inline(text: &str) -> String {
    let ticks = char::from(96);
    let mut longest = 0;
    let mut run = 0;
    for c in text.chars() {
        run = if c == ticks { run + 1 } else { 0 };
        longest = longest.max(run);
    }
    let fence = ticks.to_string().repeat(longest + 1);
    let pad = if text.starts_with(ticks)
        || text.ends_with(ticks)
        || (text.starts_with(' ') && text.ends_with(' ') && !text.trim().is_empty())
    {
        " "
    } else {
        ""
    };
    format!("{fence}{pad}{text}{pad}{fence}")
}

pub(super) fn highlighted(mut body: &str, depth: usize) -> Result<String> {
    ensure!(depth < 48, "LaTeX 代码高亮嵌套过深");
    let mut out = String::with_capacity(body.len().min(32 * 1024));
    while let Some((prefix, rest)) = body.split_once('\\') {
        out.push_str(prefix);
        body = rest;
        let count = rest.bytes().take_while(u8::is_ascii_alphabetic).count();
        let cmd = &rest[..count];
        let mut tail = &rest[count..];
        if count == 0 {
            if let Some(c) = tail.chars().next()
                && matches!(c, '{' | '}' | '%' | '#' | '$' | '_' | '&' | ' ' | '\\')
            {
                out.push(c);
                body = &tail[c.len_utf8()..];
            } else {
                out.push('\\');
            }
            continue;
        }
        if (cmd.ends_with("Tok") || matches!(cmd, "VERB" | "PY" | "PYG"))
            && (!matches!(cmd, "PY" | "PYG") || arg(&mut tail).is_some())
            && let Some(inner) = arg(&mut tail)
        {
            out.push_str(&highlighted(inner, depth + 1)?);
            body = tail;
            continue;
        }
        let literal = match cmd {
            "textbackslash" | "PYZbs" | "PYGZbs" => '\\',
            "textasciitilde" | "PYZti" | "PYGZti" => '~',
            "textasciicircum" | "PYZca" | "PYGZca" => '^',
            "textless" | "PYZlt" | "PYGZlt" => '<',
            "textgreater" | "PYZgt" | "PYGZgt" => '>',
            "textbar" => '|',
            "textquotesingle" | "PYZsq" | "PYGZsq" => '\'',
            "textquotedbl" | "PYZdq" | "PYGZdq" => '"',
            "textasciigrave" | "PYZga" | "PYGZga" => char::from(96),
            "PYZob" | "PYGZob" => '{',
            "PYZcb" | "PYGZcb" => '}',
            "PYZpc" | "PYGZpc" => '%',
            "PYZus" | "PYGZus" => '_',
            "PYZhy" | "PYGZhy" => '-',
            "PYZsh" | "PYGZsh" => '#',
            "PYZam" | "PYGZam" => '&',
            "PYZdl" | "PYGZdl" => '$',
            _ => {
                out.push('\\');
                out.push_str(cmd);
                body = &rest[count..];
                continue;
            }
        };
        out.push(literal);
        body = tail.strip_prefix("{}").unwrap_or(tail);
    }
    out.push_str(body);
    Ok(out)
}
