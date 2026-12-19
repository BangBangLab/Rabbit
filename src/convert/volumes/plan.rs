//! Keep only a line prefix, the current block state and one record per
//! output file. Byte and line numbers always refer to the original snapshot.
use super::*;
use crate::syntax::{
    self, Prefix,
    stream::{self, Protected},
};

const MAX_PARTS: usize = 32768;
#[derive(Default, Clone, Copy, PartialEq, Eq)]
enum Row {
    #[default]
    Blank,
    Normal,
    Heading,
    Quote,
    List,
    Indent,
    Table,
    Block,
}
#[derive(Clone, Copy, Default)]
struct Before {
    at: usize,
    line: usize,
    row: Row,
    pipe: bool,
    had_body: bool,
}
struct Planner<'a> {
    buf: &'a Buffer,
    settings: Settings,
    goal: usize,
    start: usize,
    first: usize,
    label: String,
    has_body: bool,
    definitions: bool,
    previous: Before,
    protected: Option<Protected>,
    parts: Vec<Part>,
}
impl Planner<'_> {
    fn end_part(&mut self, at: usize, line: usize) -> Result<()> {
        if at <= self.start {
            return Ok(());
        }
        ensure!(
            self.parts.len() < MAX_PARTS,
            "分卷超过 {MAX_PARTS} 份，请调大分卷大小或减少章节层级。"
        );
        ensure!(
            self.settings.format == Format::Markdown || at - self.start <= 32 * 1024 * 1024,
            "第 {} 行附近的连续内容超过 32 MiB。请检查未结束的代码、表格或超长单行，也可先按 Markdown 分卷。",
            self.first
        );
        self.parts.push(Part {
            range: self.start..at,
            first: self.first,
            last: line.saturating_sub(1).max(self.first),
            title: std::mem::take(&mut self.label),
            definitions: std::mem::take(&mut self.definitions),
        });
        self.start = at;
        self.first = line;
        self.has_body = false;
        Ok(())
    }
    fn title(&mut self, title: &str) {
        if !self.label.is_empty() {
            return;
        }
        let title = syntax::heading_parts(title.trim()).0;
        let end = title.floor_char_boundary(title.len().min(240));
        let mut text = String::new();
        use pulldown_cmark::{Event, Options, Parser};
        for e in Parser::new_ext(
            &title[..end],
            Options::ENABLE_MATH | Options::ENABLE_STRIKETHROUGH,
        ) {
            if let Event::Text(t) | Event::Code(t) | Event::InlineMath(t) | Event::DisplayMath(t) =
                e
            {
                text.push_str(&t);
            }
        }
        if title.len() > end {
            text.push('…');
        }
        self.label = text;
    }
    fn line(&mut self, at: usize, number: usize, raw: &str, complete: bool) -> Result<()> {
        let prev = self.previous;
        self.previous = Before {
            at,
            line: number,
            row: Row::Block,
            pipe: false,
            had_body: self.has_body,
        };
        let s = raw.trim();
        if let Some(block) = &self.protected {
            if block.expired(at) {
                self.protected = None;
            } else {
                if block.end(s, complete) {
                    self.protected = None;
                }
                return Ok(());
            }
        }
        if s.is_empty() && complete {
            self.previous.row = Row::Blank;
            return Ok(());
        }
        let lead = syntax::lead(raw);
        let indented = lead.indent >= 4 || raw[..lead.indent].contains('\t');
        if !indented
            && complete
            && prev.row == Row::Normal
            && s.starts_with(['=', '-'])
            && s.bytes().all(|ch| ch == s.as_bytes()[0])
        {
            let level = if s.starts_with('=') { 1 } else { 2 };
            if prev.had_body
                && prev.at > self.start
                && (level <= self.settings.level
                    || prev.at - self.start >= self.goal * 97 / 100
                        && self.buf.len() - prev.at >= self.goal / 4)
            {
                self.end_part(prev.at, prev.line)?;
            }
            if self.label.is_empty() {
                let title = self.buf.text(prev.at..at.min(prev.at + 512));
                self.title(&title);
            }
            self.has_body = true;
            self.previous.row = Row::Heading;
            return Ok(());
        }
        let pipe = s.contains('|');
        let divider = pipe
            && s.contains('-')
            && s.bytes()
                .all(|b| matches!(b, b' ' | b'\t' | b':' | b'-' | b'|'));
        let mut level = 0;
        let row = if prev.row == Row::List && lead.indent >= 2 {
            Row::List
        } else if indented {
            Row::Indent
        } else if let Some(block) = Protected::begin(at, s, self.buf) {
            self.protected = Some(block);
            Row::Block
        } else if pipe && (prev.row == Row::Table || divider && prev.pipe) {
            Row::Table
        } else if syntax::contents(raw)
            || syntax::page_break(raw)
            || s.starts_with('[') && s.contains("]:")
        {
            Row::Block
        } else {
            match lead.kind {
                Prefix::Heading(n) => {
                    level = n;
                    Row::Heading
                }
                Prefix::Task(_) | Prefix::Number(_) | Prefix::Bullet => Row::List,
                Prefix::Quote => Row::Quote,
                Prefix::Rule => Row::Block,
                _ => Row::Normal,
            }
        };
        self.previous.row = row;
        self.previous.pipe = pipe;
        let used = at - self.start;
        let chapter = level > 0 && level <= self.settings.level;
        let boundary = level > 0 && used >= self.goal * 97 / 100;
        let natural = prev.row == Row::Blank && used >= self.goal * 21 / 20;
        // Keep a table, a nested list, a block quote or an indented code
        // block together. Very long runs of ordinary text can break at a
        // physical newline even without empty lines between paragraphs.
        let joins = row == Row::Table
            || matches!(row, Row::List | Row::Quote) && prev.row == row
            || row == Row::Indent && !matches!(prev.row, Row::Blank)
            || prev.row == Row::Heading && row != Row::Heading;
        let by_size = (boundary || natural || !joins && used >= self.goal * 9 / 8)
            && (self.buf.len() - at >= self.goal / 4 || used >= self.goal * 2);
        if self.has_body && (chapter || by_size) {
            self.end_part(at, number)?;
        }
        if s.starts_with('[') && s.contains("]:") {
            self.definitions = true;
        }
        if level > 0 {
            self.title(&raw[lead.body..]);
        }
        self.has_body = !matches!(self.protected, Some(Protected::Front));
        Ok(())
    }
}

pub(super) fn scan(buf: &Buffer, settings: Settings, progress: &Progress) -> Result<Vec<Part>> {
    let mut plan = Planner {
        buf,
        settings,
        goal: settings.kib * 1024,
        start: 0,
        first: 1,
        label: String::new(),
        has_body: false,
        previous: Before::default(),
        protected: None,
        parts: vec![],
        definitions: false,
    };
    let number = stream::prefixes(
        buf,
        |at| progress.set(Stage::Scanning(at, buf.len())),
        |at, number, raw, complete| plan.line(at, number, raw, complete),
    )?;
    plan.end_part(buf.len(), number)?;
    ensure!(buf.writable(), "原文件读取失败，已停止分卷。");
    Ok(plan.parts)
}
