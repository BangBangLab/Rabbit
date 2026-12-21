//! OpenUI Lang 1.1 lexer with fence extraction, comment stripping,
//! string escape decoding, and ECMA-262 number lexing.

#[derive(Clone, Debug, PartialEq)]
pub enum TokenKind {
    Ident(String),
    State(String),
    Func(String),
    String(String),
    Number(f64),
    True,
    False,
    Null,
    Eq,
    EqEq,
    BangEq,
    Lt,
    Le,
    Gt,
    Ge,
    Plus,
    Minus,
    Star,
    Slash,
    Percent,
    AndAnd,
    OrOr,
    Bang,
    Question,
    Colon,
    Dot,
    Comma,
    LParen,
    RParen,
    LBracket,
    RBracket,
    LBrace,
    RBrace,
    Newline,
}

#[derive(Clone, Debug)]
pub struct Token {
    pub kind: TokenKind,
}

/// Prepare OpenUI source per spec §1.2 (strip host markers, extract fences, strip comments).
pub fn prepare(input: &str) -> String {
    let mut cleaned = String::with_capacity(input.len());
    for line in input.lines() {
        let trimmed = line.trim_start();
        if trimmed.starts_with("]]>openui:") {
            continue;
        }
        cleaned.push_str(line);
        cleaned.push('\n');
    }
    let extracted = extract_fences(&cleaned);
    strip_comments(&extracted).trim().to_owned()
}

fn extract_fences(src: &str) -> String {
    let mut blocks = Vec::new();
    let mut outside = Vec::new();
    let mut in_block = false;
    let mut skip_block = false;
    let mut current = String::new();
    let mut in_double_string = false;

    for raw_line in src.lines() {
        let line = raw_line.trim_end_matches('\r');
        let trimmed = line.trim_start();
        let is_fence =
            !in_double_string && trimmed.starts_with("```") && !trimmed[3..].contains("```");
        if is_fence {
            if !in_block {
                in_block = true;
                let rest = trimmed[3..].trim_start();
                let (tag, after_tag) = match rest.find(char::is_whitespace) {
                    Some(idx) => (&rest[..idx], rest[idx..].trim_start()),
                    None => (rest, ""),
                };
                skip_block = tag.eq_ignore_ascii_case("openui-js")
                    || tag.eq_ignore_ascii_case("js")
                    || tag.eq_ignore_ascii_case("javascript");
                current.clear();
                if !skip_block && !after_tag.is_empty() {
                    current.push_str(after_tag);
                    current.push('\n');
                }
            } else {
                if !skip_block && !current.trim().is_empty() {
                    blocks.push(std::mem::take(&mut current));
                }
                in_block = false;
                skip_block = false;
                in_double_string = false;
            }
            continue;
        }
        if in_block {
            if !skip_block {
                update_double_quote_state(line, &mut in_double_string);
                current.push_str(line);
                current.push('\n');
            }
        } else {
            if looks_like_statement(trimmed) {
                update_double_quote_state(line, &mut in_double_string);
            }
            outside.push(line);
        }
    }
    if in_block && !skip_block && !current.trim().is_empty() {
        blocks.push(current);
    }

    let block_has_stmt = blocks.iter().any(|b| {
        b.lines()
            .map(str::trim)
            .find(|l| !l.is_empty() && !l.starts_with("//") && !l.starts_with('#'))
            .is_some_and(looks_like_statement)
    });
    if block_has_stmt {
        blocks.join("\n")
    } else if outside.iter().any(|l| looks_like_statement(l.trim())) {
        outside.join("\n")
    } else if !blocks.is_empty() {
        blocks.join("\n")
    } else {
        src.to_owned()
    }
}

fn update_double_quote_state(line: &str, in_str: &mut bool) {
    let bytes = line.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if *in_str && bytes[i] == b'\\' {
            i += 2;
            continue;
        }
        if bytes[i] == b'"' {
            *in_str = !*in_str;
        }
        i += 1;
    }
}

fn looks_like_statement(trimmed: &str) -> bool {
    let mut chars = trimmed.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    let rest = if first == '$' {
        let Some(c) = chars.next() else {
            return false;
        };
        if !(c.is_ascii_alphabetic() || c == '_') {
            return false;
        }
        chars.as_str()
    } else if first.is_ascii_alphabetic() || first == '_' {
        chars.as_str()
    } else {
        return false;
    };
    let after_ident = rest.trim_start_matches(|c: char| c.is_ascii_alphanumeric() || c == '_');
    let after_ws = after_ident.trim_start_matches([' ', '\t']);
    after_ws.starts_with('=') && !after_ws.starts_with("==")
}

fn strip_comments(src: &str) -> String {
    let mut out = String::with_capacity(src.len());
    let bytes = src.as_bytes();
    let mut i = 0;
    let mut quote: Option<u8> = None;
    while i < bytes.len() {
        let b = bytes[i];
        if let Some(q) = quote {
            if b == b'\\' && i + 1 < bytes.len() {
                out.push('\\');
                i += 1;
                let ch = src[i..].chars().next().unwrap();
                out.push(ch);
                i += ch.len_utf8();
                continue;
            }
            if b == q {
                quote = None;
                out.push(b as char);
                i += 1;
                continue;
            }
            let ch = src[i..].chars().next().unwrap();
            out.push(ch);
            i += ch.len_utf8();
            continue;
        }
        if b == b'"' || b == b'\'' {
            quote = Some(b);
            out.push(b as char);
            i += 1;
            continue;
        }
        if b == b'#' || (b == b'/' && bytes.get(i + 1) == Some(&b'/')) {
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        let ch = src[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

pub fn tokenize(src: &str) -> Vec<Token> {
    let mut tokens = Vec::new();
    let bytes = src.as_bytes();
    let mut i = 0;
    let push = |tokens: &mut Vec<Token>, kind: TokenKind| tokens.push(Token { kind });

    while i < bytes.len() {
        let b = bytes[i];
        match b {
            b' ' | b'\t' => {
                i += 1;
            }
            b'\r' => {
                if bytes.get(i + 1) == Some(&b'\n') {
                    i += 2;
                } else {
                    i += 1;
                }
                push(&mut tokens, TokenKind::Newline);
            }
            b'\n' => {
                push(&mut tokens, TokenKind::Newline);
                i += 1;
            }
            b'"' | b'\'' => {
                let (s, next) = lex_string(src, i);
                push(&mut tokens, TokenKind::String(s));
                i = next;
            }
            b'=' => {
                if bytes.get(i + 1) == Some(&b'=') {
                    push(&mut tokens, TokenKind::EqEq);
                    i += 2;
                } else {
                    push(&mut tokens, TokenKind::Eq);
                    i += 1;
                }
            }
            b'!' => {
                if bytes.get(i + 1) == Some(&b'=') {
                    push(&mut tokens, TokenKind::BangEq);
                    i += 2;
                } else {
                    push(&mut tokens, TokenKind::Bang);
                    i += 1;
                }
            }
            b'<' => {
                if bytes.get(i + 1) == Some(&b'=') {
                    push(&mut tokens, TokenKind::Le);
                    i += 2;
                } else {
                    push(&mut tokens, TokenKind::Lt);
                    i += 1;
                }
            }
            b'>' => {
                if bytes.get(i + 1) == Some(&b'=') {
                    push(&mut tokens, TokenKind::Ge);
                    i += 2;
                } else {
                    push(&mut tokens, TokenKind::Gt);
                    i += 1;
                }
            }
            b'&' => {
                i += if bytes.get(i + 1) == Some(&b'&') {
                    2
                } else {
                    1
                };
                push(&mut tokens, TokenKind::AndAnd);
            }
            b'|' => {
                i += if bytes.get(i + 1) == Some(&b'|') {
                    2
                } else {
                    1
                };
                push(&mut tokens, TokenKind::OrOr);
            }
            b'+' => {
                push(&mut tokens, TokenKind::Plus);
                i += 1;
            }
            b'-' => {
                let prev_is_value = tokens.last().is_some_and(|t| {
                    matches!(
                        t.kind,
                        TokenKind::Ident(_)
                            | TokenKind::State(_)
                            | TokenKind::Number(_)
                            | TokenKind::String(_)
                            | TokenKind::True
                            | TokenKind::False
                            | TokenKind::Null
                            | TokenKind::RParen
                            | TokenKind::RBracket
                    )
                });
                if !prev_is_value && bytes.get(i + 1).is_some_and(u8::is_ascii_digit) {
                    let (num, next) = lex_number(src, i);
                    push(&mut tokens, TokenKind::Number(num));
                    i = next;
                } else {
                    push(&mut tokens, TokenKind::Minus);
                    i += 1;
                }
            }
            b'*' => {
                push(&mut tokens, TokenKind::Star);
                i += 1;
            }
            b'/' => {
                push(&mut tokens, TokenKind::Slash);
                i += 1;
            }
            b'%' => {
                push(&mut tokens, TokenKind::Percent);
                i += 1;
            }
            b'?' => {
                push(&mut tokens, TokenKind::Question);
                i += 1;
            }
            b':' => {
                push(&mut tokens, TokenKind::Colon);
                i += 1;
            }
            b'.' => {
                push(&mut tokens, TokenKind::Dot);
                i += 1;
            }
            b',' => {
                push(&mut tokens, TokenKind::Comma);
                i += 1;
            }
            b'(' => {
                push(&mut tokens, TokenKind::LParen);
                i += 1;
            }
            b')' => {
                push(&mut tokens, TokenKind::RParen);
                i += 1;
            }
            b'[' => {
                push(&mut tokens, TokenKind::LBracket);
                i += 1;
            }
            b']' => {
                push(&mut tokens, TokenKind::RBracket);
                i += 1;
            }
            b'{' => {
                push(&mut tokens, TokenKind::LBrace);
                i += 1;
            }
            b'}' => {
                push(&mut tokens, TokenKind::RBrace);
                i += 1;
            }
            b'0'..=b'9' => {
                let (num, next) = lex_number(src, i);
                push(&mut tokens, TokenKind::Number(num));
                i = next;
            }
            b'$' if bytes
                .get(i + 1)
                .is_some_and(|c| c.is_ascii_alphabetic() || *c == b'_') =>
            {
                let start = i;
                i += 2;
                while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                    i += 1;
                }
                push(&mut tokens, TokenKind::State(src[start..i].to_owned()));
            }
            b'@' if bytes
                .get(i + 1)
                .is_some_and(|c| c.is_ascii_alphabetic() || *c == b'_') =>
            {
                let start = i + 1;
                i += 2;
                while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                    i += 1;
                }
                push(&mut tokens, TokenKind::Func(src[start..i].to_owned()));
            }
            b'a'..=b'z' | b'A'..=b'Z' | b'_' => {
                let start = i;
                i += 1;
                while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                    i += 1;
                }
                let word = &src[start..i];
                let kind = match word {
                    "true" => TokenKind::True,
                    "false" => TokenKind::False,
                    "null" => TokenKind::Null,
                    _ => TokenKind::Ident(word.to_owned()),
                };
                push(&mut tokens, kind);
            }
            _ => {
                // Spec §1.3: unknown characters are skipped; lexing never fails.
                let ch = src[i..].chars().next().unwrap();
                i += ch.len_utf8();
            }
        }
    }

    tokens
}

fn lex_number(src: &str, start: usize) -> (f64, usize) {
    let bytes = src.as_bytes();
    let mut i = start;
    if bytes.get(i) == Some(&b'-') {
        i += 1;
    }
    while i < bytes.len() && bytes[i].is_ascii_digit() {
        i += 1;
    }
    if bytes.get(i) == Some(&b'.') && bytes.get(i + 1).is_some_and(u8::is_ascii_digit) {
        i += 1;
        while i < bytes.len() && bytes[i].is_ascii_digit() {
            i += 1;
        }
    }
    if matches!(bytes.get(i), Some(b'e' | b'E')) {
        i += 1;
        if matches!(bytes.get(i), Some(b'+' | b'-')) {
            i += 1;
        }
        while i < bytes.len() && bytes[i].is_ascii_digit() {
            i += 1;
        }
    }
    let val = src[start..i].parse::<f64>().unwrap_or(0.0);
    (if val.is_finite() { val } else { 0.0 }, i)
}

fn lex_string(src: &str, start: usize) -> (String, usize) {
    let bytes = src.as_bytes();
    let quote = bytes[start];
    let double = quote == b'"';
    let mut out = String::new();
    let mut i = start + 1;

    while i < bytes.len() {
        let b = bytes[i];
        if b == quote {
            return (out, i + 1);
        }
        if b == b'\\' && i + 1 < bytes.len() {
            i += 1;
            let esc = bytes[i];
            match esc {
                b'n' => {
                    out.push('\n');
                    i += 1;
                }
                b't' => {
                    out.push('\t');
                    i += 1;
                }
                b'r' if double => {
                    out.push('\r');
                    i += 1;
                }
                b'\\' => {
                    out.push('\\');
                    i += 1;
                }
                b'"' if double => {
                    out.push('"');
                    i += 1;
                }
                b'\'' if !double => {
                    out.push('\'');
                    i += 1;
                }
                b'/' if double => {
                    out.push('/');
                    i += 1;
                }
                b'b' if double => {
                    out.push('\u{0008}');
                    i += 1;
                }
                b'f' if double => {
                    out.push('\u{000C}');
                    i += 1;
                }
                b'u' if double && i + 4 < bytes.len() => {
                    if let Ok(hex) = std::str::from_utf8(&bytes[i + 1..i + 5])
                        && let Ok(code) = u32::from_str_radix(hex, 16)
                        && let Some(ch) = char::from_u32(code)
                    {
                        out.push(ch);
                        i += 5;
                    } else {
                        out.push('u');
                        i += 1;
                    }
                }
                _ => {
                    let ch = src[i..].chars().next().unwrap();
                    out.push(ch);
                    i += ch.len_utf8();
                }
            }
            continue;
        }
        let ch = src[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    (out, i)
}
