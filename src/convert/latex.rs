//! Non-executing LaTeX import and XeLaTeX export share just syntax helpers.
mod code;
mod reader;
mod table;
mod writer;
pub use reader::read;
pub use writer::write;

fn language(tag: &str) -> Option<&str> {
    let value = tag.trim().trim_matches(['{', '}']);
    (!value.is_empty()
        && value.len() < 48
        && value
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, '_' | '-' | '+' | '#' | '.')))
    .then_some(value)
}

/// Read a balanced group, allowing escaped braces and nested commands.
fn group<'a>(s: &mut &'a str, open: char, close: char) -> Option<&'a str> {
    let body = s.trim_start().strip_prefix(open)?;
    let mut depth = 1;
    let mut escape = false;
    for (i, c) in body.char_indices() {
        if escape {
            escape = false;
            continue;
        }
        if c == '\\' {
            escape = true;
            continue;
        }
        if c == open {
            depth += 1;
        }
        if c == close {
            depth -= 1;
        }
        if depth == 0 {
            *s = &body[i + c.len_utf8()..];
            return Some(&body[..i]);
        }
    }
    None
}
fn arg<'a>(s: &mut &'a str) -> Option<&'a str> {
    group(s, '{', '}')
}
fn env_body<'a>(s: &mut &'a str, name: &str) -> Option<&'a str> {
    let start = format!("\\begin{{{name}}}");
    let end = format!("\\end{{{name}}}");
    let mut depth = 1;
    for (i, _) in s.match_indices('\\') {
        if s[i..].starts_with(&start)
            && !matches!(
                name,
                "verbatim"
                    | "verbatim*"
                    | "Verbatim"
                    | "RabbitCode"
                    | "lstlisting"
                    | "Highlighting"
                    | "minted"
            )
        {
            depth += 1;
        } else if s[i..].starts_with(&end) {
            depth -= 1;
            if depth == 0 {
                let source = *s;
                *s = &source[i + end.len()..];
                return Some(&source[..i]);
            }
        }
    }
    None
}
