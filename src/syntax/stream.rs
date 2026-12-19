//! Bounded sequential read shared by section planning and resource scanning.
//! Every offset is a byte in the snapshot. A single long physical line never
//! requires materializing all its bytes.
use super::display;
use crate::buffer::Buffer;
use anyhow::{Context, Result, ensure};
use memchr::memchr_iter;

const WINDOW: usize = 512 * 1024;
const PREFIX: usize = 64 * 1024;

pub(crate) enum Protected {
    Code(u8, usize),
    Display(display::Kind, usize),
    Front,
    Raw(&'static str),
}
impl Protected {
    pub(crate) fn expired(&self, at: usize) -> bool {
        matches!(self,Self::Display(_,start) if at-start>display::LIMIT)
            || matches!(self,Self::Front if at>display::LIMIT)
    }
    pub(crate) fn end(&self, s: &str, complete: bool) -> bool {
        if !complete {
            return false;
        }
        match self {
            Self::Code(ch, n) => s.len() >= *n && s.bytes().all(|b| b == *ch),
            Self::Display(kind, _) => display::parse(s).is_some_and(|p| p.closes(*kind).is_some()),
            Self::Front => matches!(s, "---" | "..."),
            Self::Raw(end) => s.contains(end),
        }
    }
    pub(crate) fn begin(at: usize, text: &str, buf: &Buffer) -> Option<Self> {
        if at == 0 && text == "---" {
            let prefix = buf.text(0..buf.len().min(display::LIMIT));
            let mut fields = false;
            for line in prefix.lines().skip(1) {
                if matches!(line.trim_end(), "---" | "...") {
                    if fields {
                        return Some(Self::Front);
                    }
                    break;
                }
                fields |= line.contains(':') && !line.starts_with('#');
            }
        }
        if text.starts_with("```") || text.starts_with("~~~") {
            let ch = text.as_bytes()[0];
            let n = text.bytes().take_while(|c| *c == ch).count();
            if ch != b'`' || !text[n..].contains('`') {
                return Some(Self::Code(ch, n));
            }
        }
        if text.starts_with('<') {
            for (tag, end) in [
                ("<!--", "-->"),
                ("<pre", "</pre>"),
                ("<script", "</script>"),
                ("<style", "</style>"),
                ("<textarea", "</textarea>"),
            ] {
                if text.starts_with(tag) && !text.contains(end) {
                    return Some(Self::Raw(end));
                }
            }
        }
        if text.starts_with(['\\', '$'])
            && let Some((kind, _)) = display::parse(text)?.opens()
        {
            return Some(Self::Display(kind, at));
        }
        None
    }
}

/// Visit each physical line with a bounded UTF-8 prefix and a flag indicating
/// whether it is complete. Return the number following the last line.
pub(crate) fn prefixes(
    buf: &Buffer,
    mut progress: impl FnMut(usize) -> Result<()>,
    mut line: impl FnMut(usize, usize, &str, bool) -> Result<()>,
) -> Result<usize> {
    let mut at = 0;
    let mut start = 0;
    let mut number = 1;
    let mut carry = String::new();
    let add = |acc: &mut String, s: &str| {
        let n = s.len().min(PREFIX - acc.len());
        acc.push_str(&s[..s.floor_char_boundary(n)]);
    };
    while at < buf.len() {
        progress(at)?;
        let end = buf.floor((at + WINDOW).min(buf.len()));
        ensure!(
            end > at && buf.writable(),
            "文件读取失败或包含无效的 UTF-8。"
        );
        let bytes = buf.try_bytes(at..end)?;
        let chunk =
            std::str::from_utf8(&bytes).context("无法解码原文，请先指定正确的文件编码。")?;
        let mut from = 0;
        for i in memchr_iter(b'\n', chunk.as_bytes()) {
            if start < at {
                add(&mut carry, &chunk[from..i]);
                line(start, number, &carry, at + i - start <= PREFIX)?;
                carry.clear();
            } else {
                let raw = &chunk[from..i];
                let n = raw.floor_char_boundary(raw.len().min(PREFIX));
                line(start, number, &raw[..n], n == raw.len())?;
            }
            number += 1;
            from = i + 1;
            start = at + from;
        }
        add(&mut carry, &chunk[from..]);
        at = end;
    }
    if start < at {
        line(start, number, &carry, at - start <= PREFIX)?;
        number += 1;
    }
    Ok(number)
}
