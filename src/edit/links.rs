//! Lossless editing of inline link destinations and reference links.
//! The draft is inert until confirmed. A changed revision cannot be edited.
use super::{
    Editor,
    syntax::{BlockKind, Style},
};
use std::ops::Range;

pub struct LinkDraft {
    pub label: String,
    pub url: String,
    pub(super) range: Range<usize>,
    revision: u64,
    buffer: super::Buffer,
    existing: Option<Original>,
}
struct Original {
    source: String,
    label: Range<usize>,
    url: String,
    address: Option<Range<usize>>,
}

fn inline_address(raw: &str, label_end: usize) -> Option<Range<usize>> {
    if raw.starts_with('<') && raw.ends_with('>') {
        return Some(1..raw.len() - 1);
    }
    let suffix = raw
        .get(label_end..)?
        .strip_prefix("](")?
        .strip_suffix(')')?;
    let target = suffix.trim_start();
    let mut start = label_end + 2 + (suffix.len() - target.len());
    if let Some(inner) = target.strip_prefix('<') {
        start += 1;
        let n = inner.find('>')?;
        return Some(start..start + n);
    }
    let n = target.find(char::is_whitespace).unwrap_or(target.len());
    Some(start..start + n)
}

fn encode_destination(s: &str) -> String {
    s.replace(' ', "%20")
        .replace('(', "%28")
        .replace(')', "%29")
        .replace('<', "%3C")
        .replace('>', "%3E")
        .replace('"', "%22")
        .replace('\\', "/")
}

fn label_text(raw: &str) -> String {
    let mut s = String::with_capacity(raw.len());
    let mut backslash = false;
    for c in raw.chars() {
        if matches!(c, '[' | ']') && !backslash {
            s.push('\\');
        }
        s.push(c);
        backslash = !backslash && c == '\\';
    }
    if backslash {
        s.push('\\');
    }
    s
}

impl LinkDraft {
    pub fn existing(&self) -> bool {
        self.existing.is_some()
    }
    pub fn address_range(&self) -> Option<Range<usize>> {
        let range = self.existing.as_ref()?.address.as_ref()?;
        Some(self.range.start + range.start..self.range.start + range.end)
    }
    pub fn markdown(&self) -> Result<String, &'static str> {
        let url = self.url.trim();
        if url.is_empty() {
            return Err("请填写链接地址，或选择文档中的标题。");
        }
        if url.len() > 8192 || self.label.len() > 32 * 1024 {
            return Err("链接太长，请缩短文字或地址。");
        }
        if url.chars().any(char::is_control) || self.label.contains(['\r', '\n']) {
            return Err("请将链接文字和地址写在一行内。");
        }
        let address = encode_destination(url);
        let label = if self.label.trim().is_empty() {
            url
        } else {
            self.label.as_str()
        };
        if let Some(orig) = &self.existing {
            let s = &orig.source;
            let unchanged = &s[orig.label.clone()] == label;
            if url == orig.url && unchanged {
                return Ok(s.clone());
            }
            let label = if unchanged {
                label.to_owned()
            } else {
                label_text(label)
            };
            if s.starts_with('[') {
                // Keep titles, whitespace and angle brackets verbatim.
                if let Some(old) = &orig.address {
                    let destination = if url == orig.url {
                        &s[old.clone()]
                    } else {
                        &address
                    };
                    return Ok(format!(
                        "[{label}{}{}{}",
                        &s[orig.label.end..old.start],
                        destination,
                        &s[old.end..]
                    ));
                }
                if url == orig.url {
                    let suffix = &s[orig.label.end..];
                    if suffix == "]" || suffix == "][]" {
                        return Ok(format!("[{label}][{}]", &s[orig.label.clone()]));
                    }
                    return Ok(format!("[{label}{suffix}"));
                }
            }
            return Ok(format!("[{label}]({address})"));
        }
        Ok(format!("[{}]({address})", label_text(label)))
    }

    pub fn apply(&self, editor: &mut Editor, remove: bool) -> Result<(), &'static str> {
        if editor.revision != self.revision
            || !editor.buf.same(&self.buffer)
            || !editor.buf.writable()
        {
            return Err("文稿已变化，请重新选择要修改的链接。");
        }
        let text = if remove {
            let Some(orig) = self.existing.as_ref() else {
                return Err("当前位置没有链接。");
            };
            orig.source[orig.label.clone()].to_owned()
        } else {
            self.markdown()?
        };
        if editor.buf.text(self.range.clone()) != text {
            editor.replace(self.range.clone(), &text);
        }
        editor.mov(self.range.start + text.len(), false);
        Ok(())
    }
}

impl Editor {
    pub fn link_draft(&self) -> Result<LinkDraft, &'static str> {
        let mut range = self.sel.range();
        if range.len() > 32 * 1024 {
            return Err("请选择较短的一段文字来添加链接。");
        }
        if self.syntax.block(range.start).is_some_and(|b| {
            matches!(
                b.kind,
                BlockKind::Math | BlockKind::Code(_) | BlockKind::Mermaid
            )
        }) {
            return Err("请在正文中插入链接。");
        }
        for mark in self.caret_marks() {
            let Style::Link(url) = mark.style else {
                continue;
            };
            if mark.whole.start <= range.start && range.end <= mark.whole.end {
                let source = self.buf.text(mark.whole.clone());
                let local = mark.inner.start - mark.whole.start..mark.inner.end - mark.whole.start;
                let address = inline_address(&source, local.end);
                return Ok(LinkDraft {
                    range: mark.whole,
                    label: source[local.clone()].to_owned(),
                    url: url.clone(),
                    revision: self.revision,
                    buffer: self.buf.clone(),
                    existing: Some(Original {
                        source,
                        label: local,
                        url,
                        address,
                    }),
                });
            }
            if mark.whole.start < range.end && range.start < mark.whole.end {
                return Err("选区包含其他链接，请单独编辑其中一个链接。");
            }
        }
        let raw = self.selected();
        let value = raw.trim();
        if value.contains(['\n', '\r']) {
            return Err("请选择同一段落内的文字。");
        }
        if !value.is_empty() {
            range.start += raw.len() - raw.trim_start().len();
            range.end = range.start + value.len();
        }
        let url = if ["https://", "http://", "mailto:"]
            .iter()
            .any(|s| value.starts_with(s))
        {
            value.to_owned()
        } else {
            String::new()
        };
        Ok(LinkDraft {
            label: value.to_owned(),
            url,
            range,
            revision: self.revision,
            buffer: self.buf.clone(),
            existing: None,
        })
    }
}
