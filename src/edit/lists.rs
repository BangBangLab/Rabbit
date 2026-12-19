//! List continuation uses only the local run, never the entire document.
//! Keep deliberately restarted numbering and nested siblings untouched.
use super::{
    Editor, Line, Prefix,
    syntax::{self, Lead},
};

struct Continuation {
    text: String,
    indent: usize,
    number: Option<(u64, u8)>,
}

pub(super) fn columns(s: &str) -> usize {
    s.bytes().fold(0, |col, b| {
        if b == b'\t' {
            (col / 4 + 1) * 4
        } else {
            col + 1
        }
    })
}

fn following(s: &str, lead: &Lead) -> Option<Continuation> {
    if matches!(lead.kind, Prefix::Plain | Prefix::Heading(_) | Prefix::Rule) {
        return None;
    }
    let indent = &s[..lead.indent];
    let head = &s[lead.indent..lead.body];
    let mut number = None;
    let marker = match lead.kind {
        Prefix::Bullet => head.to_owned(),
        Prefix::Task(_) => {
            let mut marker = head.replace("[x]", "[ ]").replace("[X]", "[ ]");
            if marker.ends_with(']') {
                marker.push(' ');
            }
            marker
        }
        Prefix::Number(n) => {
            let width = head.bytes().take_while(u8::is_ascii_digit).count();
            let separator = head.as_bytes()[width];
            let next = if n == 999_999_999 { 1 } else { n + 1 };
            number = Some((next, separator));
            let width = if head.starts_with('0') { width } else { 0 };
            format!(
                "{next:0width$}{}",
                head.trim_start_matches(|c: char| c.is_ascii_digit())
            )
        }
        Prefix::Quote => {
            let mut rest = &s[lead.body..];
            let mut marker = String::from("> ");
            while let Some(t) = rest.strip_prefix('>') {
                marker.push_str("> ");
                rest = t.trim_start_matches([' ', '\t']);
            }
            marker
        }
        _ => return None,
    };
    Some(Continuation {
        text: format!("{indent}{marker}"),
        indent: columns(indent),
        number,
    })
}

impl Editor {
    fn parent_item(&self, at: usize, depth: usize, quote_depth: usize) -> Option<Continuation> {
        let mut cursor = at;
        for _ in 0..256 {
            if at - cursor > 64 * 1024 {
                break;
            }
            let line = self.buf.previous_line(cursor)?;
            if line.soft || line.text.trim().is_empty() {
                break;
            }
            cursor = line.start;
            let inner = syntax::content_lead(&line.text);
            if inner.depth != quote_depth {
                return None;
            }
            let lead = inner.lead;
            if columns(&line.text[..lead.indent]) < depth {
                if self.syntax.block(line.start).is_some() || lead.kind == Prefix::Quote {
                    return None;
                }
                return following(&line.text, &lead);
            }
        }
        None
    }

    pub(super) fn continue_list(
        &mut self,
        line: &Line,
        before: &str,
        lead: &Lead,
        quote_depth: usize,
        content_at: usize,
    ) -> bool {
        let Some(mut next) = following(before, lead) else {
            return false;
        };
        let empty = if matches!(lead.kind, Prefix::Quote) {
            line.text.trim_matches([' ', '\t', '>']).is_empty()
        } else {
            line.text[lead.body..].trim().is_empty()
        };
        let mut start = self.sel.head;
        let mut until = start;
        let mut insert = String::new();
        if empty {
            start = line.start;
            until = line.end;
            if matches!(lead.kind, Prefix::Quote) && next.text.trim_start().starts_with("> >") {
                self.replace(start..until, &next.text[..next.text.len() - 2]);
                return true;
            }
            if lead.indent > content_at
                && let Some(parent) = self.parent_item(start, next.indent, quote_depth)
            {
                next = parent;
            } else {
                self.replace(start..until, &before[..content_at]);
                return true;
            }
        } else {
            insert.push_str(self.newline);
        }
        insert.push_str(&next.text);
        let caret = start + insert.len();
        if let Some((mut expected, separator)) = next.number {
            let mut at = line.next;
            // A keystroke in a multi-GB log must remain bounded even if
            // every subsequent line is a Markdown list item.
            for _ in 0..4096 {
                if at >= self.buf.len() || at - start > 512 * 1024 || expected >= 999_999_999 {
                    break;
                }
                let sibling = self.buf.line_from(at);
                if sibling.soft || sibling.text.trim().is_empty() {
                    break;
                }
                let inner = syntax::content_lead(&sibling.text);
                if inner.depth != quote_depth {
                    break;
                }
                let lead = inner.lead;
                let depth = columns(&sibling.text[..lead.indent]);
                at = sibling.next;
                if depth > next.indent {
                    continue;
                }
                if depth < next.indent
                    || lead.kind != Prefix::Number(expected)
                    || self.syntax.block(sibling.start).is_some()
                {
                    break;
                }
                let head = &sibling.text[lead.indent..];
                let digits = head.bytes().take_while(u8::is_ascii_digit).count();
                if head.as_bytes()[digits] != separator {
                    break;
                }
                let width = if head.starts_with('0') { digits } else { 0 };
                let at = sibling.start + lead.indent;
                insert.push_str(&self.buf.text(until..at));
                expected += 1;
                insert.push_str(&format!("{expected:0width$}"));
                until = at + digits;
            }
        }
        self.replace(start..until, &insert);
        self.mov(caret, false);
        true
    }
}
