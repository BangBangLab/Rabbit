//! A non-destructive workspace to try forms and edit LaTeX / Mermaid with
//! the same renderer as the document. The final edit is one undo step.
mod panel;
mod preview;
mod samples;

use super::{Rabbit, model::Tab, theme::Palette};
use eframe::egui::Ui;
use panel::Reply;
use rabbit_markdown::{
    media,
    syntax::{self, BlockKind, Style},
};
use std::ops::Range;

#[derive(Debug, Copy, Clone, PartialEq, Eq, Hash)]
pub(super) enum Kind {
    Equation,
    Diagram,
    OpenUi,
}

struct Entry {
    name: &'static str,
    tip: &'static str,
    initial: String,
    draft: String,
    steps: bool,
}

impl Entry {
    fn new(name: &'static str, tip: &'static str, source: String, steps: bool) -> Self {
        Self {
            name,
            tip,
            draft: source.clone(),
            initial: source,
            steps,
        }
    }
    fn source(&self) -> String {
        if self.steps {
            flowchart(&self.draft)
        } else {
            self.draft.trim().to_owned()
        }
    }
}

fn flowchart(steps: &str) -> String {
    let mut value = String::new();
    let steps: Vec<_> = steps
        .lines()
        .map(str::trim)
        .map(|s| {
            s.strip_prefix("- ")
                .or_else(|| s.strip_prefix("* "))
                .unwrap_or(s)
        })
        .filter(|s| !s.is_empty())
        .collect();
    if steps.is_empty() {
        return value;
    }
    value.push_str(if steps.len() <= 4 {
        "flowchart LR"
    } else {
        "flowchart TD"
    });
    for (i, step) in steps.iter().enumerate() {
        let text = step.replace('"', "”").replace('<', "＜").replace('>', "＞");
        value.push_str("\n    ");
        if i > 0 {
            value.push_str(&format!("N{} --> ", i - 1));
        }
        value.push_str(&format!("N{i}[\"{text}\"]"));
    }
    value
}

pub(super) struct Gallery {
    kind: Kind,
    tab: u64,
    revision: u64,
    range: Range<usize>,
    existing: bool,
    inline: bool,
    table: bool,
    entries: Vec<Entry>,
    index: usize,
    focus: bool,
    generated: Option<usize>,
    serial: u64,
    last_input: f64,
}

impl Gallery {
    pub(super) fn open(kind: Kind, tab: &Tab) -> Result<Self, &'static str> {
        let editor = &tab.edit;
        let mut range = editor.sel.range();
        if !editor.buf.writable() {
            return Err(tr!("当前文档为只读。"));
        }
        if range.len() > 96 * 1024 {
            return Err(tr!("请选择不超过 96 KiB 的内容。"));
        }
        let mut custom = None;
        let mut existing = false;
        let mut inline = false;
        let block_kind = editor.syntax.block(editor.sel.head).map(|b| &b.kind);
        let in_markdown_table = matches!(block_kind, Some(BlockKind::Table));
        if let Some(block) = editor.syntax.block(editor.sel.head)
            && block.closed
            && block.body.len() <= 96 * 1024
            && range.start >= block.start
            && range.end <= block.next
            && matches!(
                (kind, &block.kind),
                (Kind::Diagram, BlockKind::Mermaid)
                    | (Kind::Equation, BlockKind::Math)
                    | (Kind::OpenUi, BlockKind::OpenUi)
            )
        {
            range = block.start..block.next;
            custom = Some(editor.buf.text(block.body.clone()).trim().to_owned());
            existing = true;
        } else if kind == Kind::Equation
            && matches!(
                block_kind,
                None | Some(BlockKind::Table | BlockKind::HtmlTable)
            )
        {
            if in_markdown_table {
                inline = true;
            }
            let line = editor.current();
            let search_slice = if in_markdown_table {
                let rel = editor.sel.head.saturating_sub(line.start);
                syntax::cells(&line.text)
                    .into_iter()
                    .find(|r| rel >= r.start && rel <= r.end)
                    .unwrap_or(0..line.text.len())
            } else {
                0..line.text.len()
            };
            let segment = &line.text[search_slice.clone()];
            let seg_offset = line.start + search_slice.start;
            if let Some(m) = syntax::math_marks(segment).into_iter().find(|m| {
                range.start >= seg_offset + m.whole.start && range.end <= seg_offset + m.whole.end
            }) {
                range = seg_offset + m.whole.start..seg_offset + m.whole.end;
                inline = in_markdown_table
                    || matches!(m.style, Style::Math { display: false })
                    || line.text.trim() != &segment[m.whole];
                custom = Some(segment[m.inner].trim().to_owned());
                existing = true;
            }
        }
        let mut entries: Vec<_> = kind
            .samples()
            .iter()
            .enumerate()
            .map(|(i, s)| {
                Entry::new(
                    tr!(s.name),
                    tr!(s.tip),
                    tr!(s.initial).into(),
                    kind == Kind::Diagram && i == 0,
                )
            })
            .collect();
        if !existing && !range.is_empty() {
            let text = editor.selected().replace("\r\n", "\n");
            if kind == Kind::Diagram
                && ![
                    "graph ",
                    "flowchart ",
                    "sequenceDiagram",
                    "pie",
                    "gantt",
                    "classDiagram",
                    "erDiagram",
                    "timeline",
                    "mindmap",
                    "stateDiagram",
                    "journey",
                    "gitGraph",
                    "xychart",
                    "---",
                ]
                .iter()
                .any(|token| text.trim().starts_with(token))
            {
                entries[0].initial = text.clone();
                entries[0].draft = text;
            } else {
                custom = Some(text);
            }
        }
        if let Some(raw) = custom {
            entries.insert(
                0,
                Entry::new(
                    if existing {
                        tr!("当前内容")
                    } else {
                        tr!("选中的文字")
                    },
                    tr!("可直接修改下方源码，也可以从左侧选择示例。"),
                    raw,
                    false,
                ),
            );
        }
        Ok(Self {
            kind,
            tab: tab.id,
            revision: editor.revision,
            range,
            existing,
            inline,
            table: in_markdown_table,
            entries,
            index: 0,
            focus: true,
            generated: None,
            serial: 0,
            last_input: -10.,
        })
    }
    fn markup(&self) -> Result<String, &'static str> {
        let source = self.entries[self.index].source();
        if self.entries[self.index].steps && self.entries[self.index].draft.lines().count() > 100 {
            return Err(tr!("快速流程图最多 100 步，请拆分成几张图表。"));
        }
        if source.trim().is_empty() {
            return Err(tr!("请先输入内容"));
        }
        let block = match self.kind {
            Kind::Diagram => media::diagram_markup(&source),
            Kind::OpenUi => media::openui_markup(&source),
            Kind::Equation => {
                if self.table {
                    let single = source
                        .lines()
                        .map(str::trim)
                        .filter(|l| !l.is_empty())
                        .collect::<Vec<_>>()
                        .join(" ");
                    if self.inline {
                        format!("${single}$")
                    } else {
                        format!("$${single}$$")
                    }
                } else if self.inline && source.contains('\n') {
                    return Err(tr!("多行公式请使用独立公式"));
                } else {
                    media::math_markup(&source, !self.inline)
                }
            }
        };
        media::valid_markup(block).ok_or(tr!("请只输入内容，去掉外层的 Markdown 标记"))
    }
    fn commit(&self, tab: &mut Tab) -> Result<(), &'static str> {
        if tab.id != self.tab || tab.edit.revision != self.revision || !tab.edit.buf.writable() {
            return Err(tr!("文档已改变，本次插入已取消。"));
        }
        let mut value = self.markup()?;
        let e = &mut tab.edit;
        if !self.inline && !self.table {
            if self.range.start > 0 && e.buf.byte(self.range.start - 1) != Some(b'\n') {
                value.insert(0, '\n');
            }
            let following = e.buf.byte(self.range.end);
            if (!self.range.is_empty() && e.buf.byte(self.range.end - 1) == Some(b'\n'))
                || (following != Some(b'\n')
                    && !(following == Some(b'\r') && e.buf.byte(self.range.end + 1) == Some(b'\n')))
            {
                value.push('\n');
            }
        }
        let value = value.replace("\r\n", "\n").replace('\n', e.newline);
        e.replace(self.range.clone(), &value);
        tab.changed();
        tab.view.caret_changed();
        tab.view.reveal = false;
        Ok(())
    }
}

impl Rabbit {
    pub(super) fn show_gallery(&mut self, ui: &Ui, t: Palette) {
        let Some(mut gallery) = self.overlays.gallery.take() else {
            return;
        };
        match gallery.show(ui, t, &mut self.media) {
            Reply::Stay => {
                self.overlays.gallery = Some(gallery);
                return;
            }
            Reply::Cancel => {}
            Reply::Insert => {
                if let Some(i) = self
                    .session
                    .tabs()
                    .iter()
                    .position(|tab| tab.id == gallery.tab)
                {
                    if self.session.active_index() != i {
                        self.switch(i);
                    }
                    if let Err(error) = gallery.commit(self.tab_mut()) {
                        self.notice(error);
                    }
                } else {
                    self.notice(tr!("原文档已经关闭。"));
                }
            }
        }
        self.ctx.request_repaint();
    }
}
#[cfg(test)]
mod tests;
