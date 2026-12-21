//! Direct editing of fenced blocks. No command executes the code.
use super::{
    Editor, Selection,
    syntax::{
        Block, BlockKind,
        code::{self, Grammar},
    },
};

const LIMIT: usize = 16 * 1024 * 1024;

impl Editor {
    fn selected_fence(&self) -> Option<&Block> {
        let sel = self.sel.range();
        let block = self.syntax.block(sel.start).or_else(|| {
            if sel.start == self.buf.len() && self.buf.byte(sel.start.checked_sub(1)?)? != b'\n' {
                self.syntax.block(sel.start - 1)
            } else {
                None
            }
        })?;
        if !matches!(
            block.kind,
            BlockKind::Code(_) | BlockKind::Math | BlockKind::Mermaid | BlockKind::OpenUi
        ) || sel.end > block.next
            || code::header(&self.buf.line_from(block.start).text).is_none()
        {
            return None;
        }
        Some(block)
    }

    pub fn code_language(&self) -> Option<String> {
        let block = self.selected_fence()?;
        let line = self.buf.line_from(block.start);
        Some(line.text[code::header(&line.text)?].to_owned())
    }

    pub fn set_code_language(&mut self, tag: &str) -> Result<(), &'static str> {
        self.set_code_language_with_placeholders(tag, std::convert::identity)
    }

    pub fn set_code_language_with_placeholders(
        &mut self,
        tag: &str,
        text: super::Placeholder,
    ) -> Result<(), &'static str> {
        if !code::valid_tag(tag) {
            return Err("请使用 48 个字符以内的语言标记。");
        }
        let Some(block) = self.selected_fence() else {
            return self.wrap_code(tag, text);
        };
        let line = self.buf.line_from(block.start);
        let r = code::header(&line.text).ok_or("无法定位代码语言。")?;
        if &line.text[r.clone()] == tag {
            return Ok(());
        }
        let mut marker = tag.to_owned();
        if tag.is_empty()
            && (line.text[..r.start].ends_with('.') || !line.text[r.end..].trim().is_empty())
        {
            // Keep attributes well-formed when removing the syntax class.
            marker.push_str("text");
        }
        if r.is_empty() && r.end < line.text.len() {
            marker.push(' ');
        }
        let r = line.start + r.start..line.start + r.end;
        let adjust = |pos: usize| {
            if pos >= r.end {
                pos.saturating_add_signed(marker.len() as isize - r.len() as isize)
            } else if pos > r.start {
                r.start + marker.len()
            } else {
                pos
            }
        };
        let anchor = adjust(self.sel.anchor);
        let head = adjust(self.sel.head);
        if line.text.get(r.start - line.start..r.end - line.start) != Some(marker.as_str()) {
            self.replace(r, &marker);
            self.select(anchor, head);
        }
        Ok(())
    }

    pub(super) fn toggle_code(&mut self, text: super::Placeholder) {
        let Some(block) = self.selected_fence() else {
            let _ = self.wrap_code("", text);
            return;
        };
        if !block.closed || block.body.len() > LIMIT {
            return;
        }
        let closing = self.buf.line_from(block.body.end);
        let start = block.start;
        let mut end = block.body.end;
        if end > block.body.start && self.buf.byte(end - 1) == Some(b'\n') {
            end -= 1;
            if end > block.body.start && self.buf.byte(end - 1) == Some(b'\r') {
                end -= 1;
            }
        }
        let content = self.buf.text(block.body.start..end);
        let adjust = |pos: usize| start + pos.clamp(block.body.start, end) - block.body.start;
        let selection = Selection {
            anchor: adjust(self.sel.anchor),
            head: adjust(self.sel.head),
        };
        self.replace(start..closing.end, &content);
        self.select(selection.anchor, selection.head);
    }

    fn wrap_code(&mut self, tag: &str, text: super::Placeholder) -> Result<(), &'static str> {
        let r = self.sel.range();
        if r.len() > LIMIT {
            return Err("一次最多将 16 MiB 文字放入代码块。");
        }
        if self
            .syntax
            .block(r.start)
            .is_some_and(|b| b.next >= r.end && !matches!(b.kind, BlockKind::Setext(_)))
        {
            return Err("请在代码、表格或公式之外选择正文。");
        }
        let before = self.sel;
        let content = if r.is_empty() {
            match code::grammar(tag) {
                Grammar::Mermaid => {
                    text("flowchart LR\n    A[开始] --> B[完成]").replace('\n', self.newline)
                }
                Grammar::OpenUi => text(
                    "root = Card([header, body])\nheader = CardHeader(\"标题\", \"副标题\")\nbody = TextContent(\"内容\")",
                )
                .replace('\n', self.newline),
                Grammar::Tex => "E = mc^2".into(),
                _ => text("代码").into(),
            }
        } else {
            self.selected()
        };
        let longest = |c: u8| {
            content
                .lines()
                .map(|line| line.trim_start().bytes().take_while(|&b| b == c).count())
                .max()
                .unwrap_or_default()
        };
        let ticks = longest(b'`');
        let (fence, len) = if ticks < 3 {
            ("`", 3)
        } else {
            let tildes = longest(b'~');
            if ticks <= tildes {
                ("`", ticks + 1)
            } else {
                ("~", (tildes + 1).max(3))
            }
        };
        if len > 4096 {
            return Err("选区内有过长的围栏标记，请分段处理。");
        }
        let line = fence.repeat(len);
        let nl = self.newline;
        let mut text = String::new();
        if r.start > 0 && self.buf.byte(r.start - 1) != Some(b'\n') {
            text.push_str(nl);
        }
        text.push_str(&line);
        text.push_str(tag);
        text.push_str(nl);
        let start = r.start + text.len();
        text.push_str(&content);
        if !content.ends_with('\n') {
            text.push_str(nl);
        }
        text.push_str(&line);
        if content.ends_with('\n') || !matches!(self.buf.byte(r.end), None | Some(b'\n' | b'\r')) {
            text.push_str(nl);
        }
        self.replace(r, &text);
        if before.anchor > before.head {
            self.select(start + content.len(), start);
        } else {
            self.select(start, start + content.len());
        }
        Ok(())
    }
}

impl Editor {
    /// Derive indentation from the nearest few lines. A very long block is
    /// never scanned from the fence on each keypress.
    fn code_context(&self, line: &super::Line) -> Option<(Grammar, &'static str, code::State)> {
        if line.soft || (line.start > 0 && self.buf.byte(line.start - 1) != Some(b'\n')) {
            return None;
        }
        let block = self.syntax.block(line.start).or_else(|| {
            self.syntax
                .block(line.start.checked_sub(1)?)
                .filter(|b| !b.closed && b.next == line.start)
        })?;
        let lang = match &block.kind {
            BlockKind::Code(tag) => code::grammar(tag),
            BlockKind::Mermaid => Grammar::Mermaid,
            BlockKind::OpenUi => Grammar::OpenUi,
            BlockKind::HtmlTable => Grammar::Markup,
            _ => return None,
        };
        if line.start < block.body.start || block.closed && line.start >= block.body.end {
            return None;
        }
        let mut state = code::State::Normal;
        let mut spaces = usize::MAX;
        let mut tabs = false;
        let mut learn = |s: &str| {
            if s.trim().is_empty() {
                return;
            }
            if s.starts_with('\t') {
                tabs = true;
            }
            let n = s.bytes().take_while(|&b| b == b' ').count();
            if n >= 2 {
                spaces = spaces.min(n);
            }
        };
        let from = self
            .buf
            .line_start(line.start.saturating_sub(4096))
            .max(block.body.start);
        if from < line.start {
            for s in self.buf.text(from..line.start).lines() {
                learn(s);
                code::scan(lang, s, &mut state, |_, _| {});
            }
        }
        learn(&line.text);
        let unit = if tabs {
            "\t"
        } else if spaces == 2 {
            "  "
        } else if spaces == 4 {
            "    "
        } else {
            lang.indent()
        };
        Some((lang, unit, state))
    }

    pub(super) fn code_unit(&self, pos: usize) -> Option<&'static str> {
        let line = self.buf.line_at(pos);
        self.code_context(&line).map(|(_, unit, _)| unit)
    }

    pub fn enter_code(&mut self) -> bool {
        if !self.sel.empty() {
            return false;
        }
        let line = self.current();
        let Some((lang, unit, mut state)) = self.code_context(&line) else {
            return false;
        };
        let pos = self.sel.head;
        let Some(before) = line.text.get(..pos - line.start) else {
            return false;
        };
        let after = &line.text[before.len()..];
        let indent = &before[..before.len() - before.trim_start_matches([' ', '\t']).len()];
        let mut last = None;
        code::scan(lang, before, &mut state, |tone, part| {
            if tone != code::Tone::Comment
                && let Some(ch) = part.trim_end().chars().next_back()
            {
                last = Some(if tone == code::Tone::String { '"' } else { ch });
            }
        });
        let close = match last {
            Some('{') => Some('}'),
            Some('[') => Some(']'),
            Some('(') => Some(')'),
            _ => None,
        };
        let extra = state == code::State::Normal
            && lang != Grammar::Plain
            && (close.is_some()
                || last == Some(':') && matches!(lang, Grammar::Python | Grammar::Yaml));
        let mut insertion = format!("{}{indent}", self.newline);
        if extra {
            insertion.push_str(unit);
        }
        let caret = pos + insertion.len();
        let mut end = pos;
        let tail = after.trim_start_matches([' ', '\t']);
        if extra && close.is_some_and(|c| tail.starts_with(c)) {
            end += after.len() - tail.len();
            insertion.push_str(self.newline);
            insertion.push_str(indent);
        }
        self.replace(pos..end, &insertion);
        self.mov(caret, false);
        true
    }

    pub(super) fn backspace_code_indent(&mut self) -> bool {
        let head = self.sel.head;
        if head < 2 || self.buf.byte(head - 1) != Some(b' ') {
            return false;
        }
        let line = self.current();
        let Some(left) = line.text.get(..head - line.start) else {
            return false;
        };
        if !left.trim_matches(' ').is_empty() {
            return false;
        }
        let Some((_, unit, _)) = self.code_context(&line) else {
            return false;
        };
        let count = (left.len() - 1) % unit.len() + 1;
        self.replace(head - count..head, "");
        true
    }
}
