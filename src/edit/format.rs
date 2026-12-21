//! Format commands and insertion of Markdown templates at the selection.
use super::{Editor, Prefix, syntax};

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Format {
    Bold,
    Italic,
    Underline,
    Strike,
    InlineCode,
    Highlight,
    Link,
    Image,
    InlineMath,
    Heading(u8),
    Quote,
    Bullet,
    Number,
    Task,
    Rule,
    PageBreak,
    Contents,
    Code,
    Math,
    Mermaid,
    OpenUi,
    Table,
    HtmlTable,
}

impl Editor {
    pub fn toggle_task(&mut self, at: usize) {
        let line = self.buf.line_at(at);
        let info = syntax::content_lead(&line.text).lead;
        if let Prefix::Task(checked) = info.kind
            && let Some(i) = line.text.find('[')
        {
            let pos = line.start + i + 1;
            let sel = self.sel;
            self.replace(pos..pos + 1, if checked { " " } else { "x" });
            self.sel = sel;
        }
    }
    pub fn format(&mut self, style: Format) {
        self.format_with_placeholders(style, std::convert::identity);
    }

    pub fn format_with_placeholders(&mut self, style: Format, text: super::Placeholder) {
        use Format::*;
        match style {
            Bold | Italic | Underline | Strike | Highlight | InlineCode | InlineMath => {
                self.toggle_inline(style, text)
            }
            Link => self.link(false, text),
            Image => self.link(true, text),
            Heading(_) | Quote | Bullet | Number | Task => self.paragraph(style),
            Rule | PageBreak | Contents => {
                let marker = match style {
                    Rule => "---",
                    Contents => syntax::TOC,
                    _ => syntax::PAGE_BREAK,
                };
                let pos = self.sel.range().end;
                let nl = self.newline;
                let mut insertion = String::new();
                let line = self.buf.line_at(pos);
                let at_start = pos == 0 || self.buf.byte(pos - 1) == Some(b'\n');
                if !at_start {
                    insertion.push_str(nl);
                }
                // A bare --- immediately below prose would be a Setext heading.
                let after_prose = if at_start {
                    self.buf
                        .previous_line(pos)
                        .is_some_and(|s| !s.text.trim().is_empty())
                } else {
                    line.start == pos || !self.buf.text(line.start..pos).trim().is_empty()
                };
                if matches!(style, Rule | Contents) && after_prose {
                    insertion.push_str(nl);
                }
                insertion.push_str(marker);
                let existing = if pos == line.end {
                    line.next - line.end
                } else {
                    0
                };
                if existing == 0 {
                    insertion.push_str(nl);
                }
                if style == Contents && pos < line.end {
                    insertion.push_str(nl);
                }
                self.replace(pos..pos, &insertion);
                if existing > 0 {
                    self.mov(pos + insertion.len() + existing, false);
                }
            }
            Table => self.insert_block(
                text("| 项目 | 说明 | 状态 |\n| --- | --- | --- |\n| "),
                text("内容"),
                text(" | 说明 | 进行中 |\n| 示例 | 备注 | 已完成 |"),
            ),
            HtmlTable => self.insert_block(
                text("<table>\n  <thead>\n    <tr>\n      <th rowspan=\"2\">"),
                text("分组"),
                text("</th>\n      <th colspan=\"2\">季度统计</th>\n    </tr>\n    <tr>\n      <th>Q1</th>\n      <th>Q2</th>\n    </tr>\n  </thead>\n  <tbody>\n    <tr>\n      <td>示例</td>\n      <td>120</td>\n      <td>150</td>\n    </tr>\n  </tbody>\n</table>"),
            ),
            Code => self.toggle_code(text),
            Math => self.insert_block("$$\n", r"\frac{a}{b}", "\n$$"),
            Mermaid => self.insert_block(
                "```mermaid\n",
                text("flowchart LR\n    A[开始] --> B[写作] --> C[完成]"),
                "\n```",
            ),
            OpenUi => self.insert_block(
                "```openui\n",
                text("root = Card([header, chart])\nheader = CardHeader(\"月度概览\", \"最近 4 个月\")\nchart = BarChart([\"1月\", \"2月\", \"3月\", \"4月\"], [Series(\"收入\", [120, 150, 180, 210])])"),
                "\n```",
            ),
        }
    }

    pub(super) fn wrap(&mut self, open: &str, close: &str, placeholder: &str) {
        let r = self.sel.range();
        if r.len() > 16 * 1024 * 1024 {
            return;
        }
        let content = if r.is_empty() {
            placeholder.into()
        } else {
            self.selected()
        };
        if !r.is_empty()
            && r.start >= open.len()
            && self.buf.text(r.start - open.len()..r.start) == open
            && self.buf.text(r.end..r.end + close.len()) == close
        {
            self.replace(r.start - open.len()..r.end + close.len(), &content);
            self.select(r.start - open.len(), r.end - open.len());
        } else if !r.is_empty()
            && content.len() >= open.len() + close.len()
            && content.starts_with(open)
            && content.ends_with(close)
        {
            let raw = &content[open.len()..content.len() - close.len()];
            self.replace(r.clone(), raw);
            self.select(r.start, r.start + raw.len());
        } else {
            self.replace(r.clone(), &format!("{open}{content}{close}"));
            self.select(r.start + open.len(), r.start + open.len() + content.len());
        }
    }
    fn link(&mut self, image: bool, text: super::Placeholder) {
        if !image
            && let Ok(draft) = self.link_draft()
            && draft.existing()
        {
            if let Some(range) = draft.address_range() {
                self.select(range.start, range.end);
            } else {
                self.select(draft.range.start, draft.range.end);
            }
            return;
        }
        let r = self.sel.range();
        if r.len() > 1024 * 1024 {
            return;
        }
        let label = if !r.is_empty() {
            self.selected()
        } else if image {
            text("图片").into()
        } else {
            text("链接").into()
        };
        let prefix = if image { "!" } else { "" };
        let url = if image {
            text("图片.png")
        } else {
            "https://"
        };
        let head = format!("{prefix}[{label}](");
        self.replace(r.clone(), &format!("{head}{url})"));
        self.select(r.start + head.len(), r.start + head.len() + url.len());
    }
    fn insert_block(&mut self, open: &str, placeholder: &str, close: &str) {
        let r = self.sel.range();
        if r.len() > 16 * 1024 * 1024 {
            return;
        }
        let content = if r.is_empty() || placeholder.is_empty() {
            placeholder.into()
        } else {
            self.selected()
        };
        let mut head = open.replace('\n', self.newline);
        if r.start > 0 && self.buf.byte(r.start - 1) != Some(b'\n') {
            head.insert_str(0, self.newline);
        }
        let mut tail = close.replace('\n', self.newline);
        if !matches!(self.buf.byte(r.end), Some(b'\r' | b'\n')) {
            tail.push_str(self.newline);
        }
        let body = content.replace("\r\n", "\n").replace('\n', self.newline);
        self.replace(r.clone(), &format!("{head}{body}{tail}"));
        self.select(r.start + head.len(), r.start + head.len() + body.len());
    }
}
