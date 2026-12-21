//! A non-destructive workspace to try forms and edit LaTeX / Mermaid with
//! the same renderer as the document. The final edit is one undo step.
mod samples;
use super::{
    Rabbit,
    art::{self, ArtCache, Status},
    model::Tab,
    theme::*,
};
use eframe::egui::*;
use egui_phosphor::regular as ph;
use rabbit_markdown::{
    media,
    syntax::{self, BlockKind, Style},
};
use std::ops::Range;

#[derive(Debug, Copy, Clone, PartialEq, Eq, Hash)]
pub(super) enum Kind {
    Equation,
    Diagram,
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
enum Reply {
    Stay,
    Cancel,
    Insert,
}

pub(super) struct Gallery {
    kind: Kind,
    tab: u64,
    revision: u64,
    range: Range<usize>,
    existing: bool,
    inline: bool,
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
            return Err("当前文档为只读。");
        }
        if range.len() > 96 * 1024 {
            return Err("请选择不超过 96 KiB 的内容。");
        }
        let mut custom = None;
        let mut existing = false;
        let mut inline = false;
        if let Some(block) = editor.syntax.block(editor.sel.head)
            && block.closed
            && block.body.len() <= 96 * 1024
            && range.start >= block.start
            && range.end <= block.next
            && matches!(
                (kind, &block.kind),
                (Kind::Diagram, BlockKind::Mermaid) | (Kind::Equation, BlockKind::Math)
            )
        {
            range = block.start..block.next;
            custom = Some(editor.buf.text(block.body.clone()).trim().to_owned());
            existing = true;
        } else if kind == Kind::Equation && editor.syntax.block(editor.sel.head).is_none() {
            let line = editor.current();
            if let Some(m) = syntax::math_marks(&line.text).into_iter().find(|m| {
                range.start >= line.start + m.whole.start && range.end <= line.start + m.whole.end
            }) {
                range = line.start + m.whole.start..line.start + m.whole.end;
                inline = matches!(m.style, Style::Math { display: false })
                    || line.text.trim() != &line.text[m.whole];
                custom = Some(line.text[m.inner].trim().to_owned());
                existing = true;
            }
        }
        let mut entries: Vec<_> = kind
            .samples()
            .iter()
            .enumerate()
            .map(|(i, s)| {
                Entry::new(
                    s.name,
                    s.tip,
                    s.initial.into(),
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
                        "当前内容"
                    } else {
                        "选中的文字"
                    },
                    "可直接修改下方源码，也可以从左侧选择示例。",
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
            return Err("快速流程图最多 100 步，请拆分成几张图表。");
        }
        if source.trim().is_empty() {
            return Err("请先输入内容");
        }
        let block = match self.kind {
            Kind::Diagram => media::diagram_markup(&source),
            Kind::Equation => {
                if self.inline && source.contains('\n') {
                    return Err("多行公式请使用独立公式");
                }
                media::math_markup(&source, !self.inline)
            }
        };
        media::valid_markup(block).ok_or("请只输入内容，去掉外层的 Markdown 标记")
    }
    fn commit(&self, tab: &mut Tab) -> Result<(), &'static str> {
        if tab.id != self.tab || tab.edit.revision != self.revision || !tab.edit.buf.writable() {
            return Err("文档已改变，本次插入已取消。");
        }
        let mut value = self.markup()?;
        let e = &mut tab.edit;
        if !self.inline {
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
impl Gallery {
    fn reset_edit(&mut self) {
        self.serial += 1;
        self.last_input = -10.;
        self.focus = true;
    }
    fn list(&mut self, ui: &mut Ui, t: Palette, area: Rect) {
        let h = ((area.height() - 21.) / self.entries.len() as f32 - 3.)
            .floor()
            .clamp(32., 37.);
        let mut list = ui.new_child(UiBuilder::new().max_rect(area.shrink2(vec2(10., 10.))));
        list.spacing_mut().item_spacing = vec2(0., 3.);
        ScrollArea::vertical()
            .id_salt(("examples", self.kind))
            .auto_shrink([false, false])
            .show(&mut list, |ui| {
                let mut clicked = None;
                for (i, entry) in self.entries.iter().enumerate() {
                    let (rect, resp) =
                        ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::click());
                    if !ui.is_rect_visible(rect) {
                        continue;
                    }
                    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
                    let active = i == self.index;
                    let p = ui.painter();
                    if active || resp.hovered() {
                        p.rect_filled(rect, 6, if active { t.selected } else { t.hover });
                    }
                    let color = if active { t.accent } else { t.text };
                    short(
                        p,
                        pos2(rect.left() + 12., rect.center().y),
                        entry.name,
                        if active { bold(14.) } else { font(14.) },
                        color,
                        rect.width() - 32.,
                    );
                    if active {
                        glyph(
                            p,
                            pos2(rect.right() - 14., rect.center().y),
                            ph::CARET_RIGHT,
                            13.,
                            color,
                        );
                    } else if entry.initial != entry.draft {
                        p.circle_filled(pos2(rect.right() - 14., rect.center().y), 2.8, t.marker);
                    }
                    if resp.clicked() {
                        clicked = Some(i);
                    }
                }
                if let Some(i) = clicked {
                    self.index = i;
                    if self.entries[i].draft.contains('\n') {
                        self.inline = false;
                    }
                    self.reset_edit();
                }
            });
    }

    fn input(&mut self, ui: &mut Ui, t: Palette, rect: Rect, now: f64) {
        let x = rect.left();
        let y = rect.top() + 15.;
        let p = ui.painter();
        let steps = self.entries[self.index].steps;
        let title = if steps {
            "步骤"
        } else if self.kind == Kind::Equation {
            "LaTeX"
        } else {
            "Mermaid"
        };
        label(p, pos2(x, y), title, bold(13.), t.minor);
        let reset = bounds(rect.right() - 54., rect.top(), 54., 28.);
        let hit = hover(ui, "template-reset", reset, "恢复当前示例的初始内容");
        if hit.hovered() {
            p.rect_filled(reset, 6, t.hover);
        }
        glyph(
            p,
            pos2(reset.left() + 11., y),
            ph::ARROW_COUNTER_CLOCKWISE,
            14.,
            t.minor,
        );
        label(p, pos2(reset.left() + 22., y), "还原", font(12.5), t.minor);
        if hit.clicked() {
            let entry = &mut self.entries[self.index];
            entry.draft = entry.initial.clone();
            if self.generated == Some(self.index) {
                entry.steps = true;
                self.generated = None;
            }
            self.reset_edit();
        }
        if self.kind == Kind::Diagram && steps {
            let change = bounds(rect.right() - 193., rect.top(), 128., 28.);
            let hit = hover(
                ui,
                "show-generated",
                change,
                "将当前步骤转成可编辑的 Mermaid 源码",
            );
            if hit.hovered() {
                p.rect_filled(change, 5, t.selected);
            }
            p.text(
                change.center(),
                Align2::CENTER_CENTER,
                "编辑 Mermaid 源码",
                font(12.5),
                t.accent,
            );
            if hit.clicked() {
                let entry = &mut self.entries[self.index];
                entry.draft = entry.source();
                entry.steps = false;
                self.generated = Some(self.index);
                self.reset_edit();
            }
        }
        let wrap = Rect::from_min_max(pos2(x, rect.top() + 33.), rect.max);
        p.rect_filled(wrap, 8, t.side);
        stroke(p, wrap, 8, t.border);
        let r = wrap.shrink2(vec2(12., 8.));
        let mut field = ui.new_child(UiBuilder::new().max_rect(r));
        field.set_clip_rect(r);
        let id = (
            "template-edit",
            self.kind,
            self.tab,
            self.index,
            self.serial,
        );
        ScrollArea::vertical()
            .id_salt(id)
            .auto_shrink([false, false])
            .show(&mut field, |ui| {
                let src = &mut self.entries[self.index].draft;
                let edit = ui.add_sized(
                    vec2(ui.available_width(), r.height()),
                    TextEdit::multiline(src)
                        .id_salt(id)
                        .char_limit(24 * 1024)
                        .frame(Frame::NONE)
                        .font(if steps { font(15.) } else { mono(14.) })
                        .desired_width(f32::INFINITY)
                        .desired_rows(1)
                        .lock_focus(true)
                        .text_color(t.text),
                );
                if self.focus {
                    edit.request_focus();
                    self.focus = false;
                }
                if edit.changed() {
                    self.last_input = now;
                }
            });
    }
}
impl Gallery {
    fn preview(&self, ui: &Ui, t: Palette, rect: Rect, cache: &mut ArtCache, now: f64) -> bool {
        let p = ui.painter();
        p.rect_filled(rect, 8, t.paper);
        stroke(p, rect, 8, t.border);
        let status = if let Err(error) = self.markup() {
            Status::Error(error.into())
        } else if now - self.last_input < 0.13 {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(132));
            Status::Waiting
        } else {
            let data = self.entries[self.index].source();
            let key = match self.kind {
                Kind::Equation => art::Key::Math(data, !self.inline, t.dark),
                Kind::Diagram => art::Key::Diagram(data, t.dark),
            };
            cache.get(key)
        };
        match status {
            Status::Ready(texture) => {
                let size = texture.fit(
                    if self.kind == Kind::Diagram {
                        1.35
                    } else {
                        2.1
                    },
                    (rect.size() - vec2(32., 20.)).max(Vec2::splat(1.)),
                );
                p.image(
                    texture.handle.id(),
                    Rect::from_center_size(rect.center(), size),
                    bounds(0., 0., 1., 1.),
                    Color32::WHITE,
                );
                true
            }
            Status::Error(message) => {
                let mut job = text::LayoutJob::simple(
                    message.to_string(),
                    font(13.),
                    t.error,
                    (rect.width() - 52.).max(1.),
                );
                job.wrap.max_rows = ((rect.height() - 16.) / 21.).floor().max(1.) as usize;
                let text = p.layout_job(job);
                p.galley(rect.center() - text.size() * 0.5, text, t.error);
                ui.interact(rect, ui.scope_id().with("preview-error"), Sense::hover())
                    .on_hover_text(message.to_string());
                false
            }
            Status::Waiting | Status::Blocked => {
                p.text(
                    rect.center(),
                    Align2::CENTER_CENTER,
                    "正在预览…",
                    font(13.),
                    t.muted,
                );
                false
            }
        }
    }
}
impl Gallery {
    fn show(&mut self, ui: &Ui, t: Palette, cache: &mut ArtCache) -> Reply {
        let c = ui.ctx();
        let screen = ui.max_rect();
        let now = c.input(|i| i.time);
        let insert_key = c.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::Enter));
        let mut action = Reply::Stay;
        let response = Modal::new(Id::unique("media-templates"))
            .frame(
                Frame::popup(ui.style())
                    .inner_margin(0)
                    .corner_radius(14)
                    .fill(t.panel)
                    .stroke(Stroke::new(1., t.border)),
            )
            .show(c, |ui| {
                let size = (screen.size() - vec2(44., 38.))
                    .min(vec2(838., 604.))
                    .max(vec2(478., 322.));
                let (r, _) = ui.allocate_exact_size(size, Sense::hover());
                let mut inner = ui.new_child(UiBuilder::new().max_rect(r));
                let ui = &mut inner;
                let p = ui.painter().clone();
                let compact = size.y < 476.;
                let narrow = size.x < 665.;
                let header = if compact { 48. } else { 62. };
                let footer = if compact { 52. } else { 65. };
                let side = if narrow { 134. } else { 172. };
                let pad = if narrow { 13. } else { 21. };
                let middle = r.top() + header / 2.;
                let top = r.top() + header;
                let bottom = r.bottom() - footer;
                let divider = r.left() + side;
                let left = divider + pad;
                let right = r.right() - pad;
                let eq = self.kind == Kind::Equation;
                let title = match (eq, self.existing) {
                    (true, false) => "插入公式",
                    (false, false) => "插入图表",
                    (true, true) => "编辑公式",
                    (false, true) => "编辑图表",
                };
                let logo = if eq { ph::FUNCTION } else { ph::FLOW_ARROW };
                glyph(&p, pos2(r.left() + pad + 10., middle), logo, 22., t.accent);
                label(
                    &p,
                    pos2(r.left() + pad + 31., middle),
                    title,
                    bold(if narrow { 16. } else { 18. }),
                    t.ink,
                );
                if icon_button(
                    ui,
                    t,
                    "close-gallery",
                    bounds(right - 29., middle - 15., 30., 30.),
                    ph::X,
                    "关闭  Esc",
                    false,
                ) {
                    action = Reply::Cancel;
                }
                if eq {
                    let rail = bounds(right - 201., middle - 16., 153., 32.);
                    p.rect_filled(rail, 7, t.code_bg);
                    for (i, caption) in ["独立公式", "行内公式"].into_iter().enumerate() {
                        let b = bounds(rail.left() + 3. + i as f32 * 74., middle - 13., 73., 26.);
                        let hit = hover(ui, ("placement", i), b, "");
                        let selected = self.inline == (i == 1);
                        if selected || hit.hovered() {
                            p.rect_filled(b, 5, if selected { t.paper } else { t.hover });
                        }
                        if hit.clicked() {
                            self.inline = i == 1;
                        }
                        p.text(
                            b.center(),
                            Align2::CENTER_CENTER,
                            caption,
                            font(13.),
                            if selected { t.accent } else { t.minor },
                        );
                    }
                }
                p.rect_filled(bounds(r.left(), top, side, bottom - top), 0, t.side);
                p.hline(r.x_range(), top, Stroke::new(1., t.border));
                p.hline(r.x_range(), bottom, Stroke::new(1., t.border));
                p.vline(divider, top..=bottom, Stroke::new(1., t.border));
                self.list(ui, t, bounds(r.left(), top, side, bottom - top));
                let w = right - left;
                let preview_top = top + if compact { 9. } else { 19. };
                let available = bottom - top - 2. * (preview_top - top);
                let preview_height = (available * if eq { 0.4 } else { 0.5 }).round();
                let gap = if compact { 5. } else { 12. };
                let edit = Rect::from_min_max(
                    pos2(left, preview_top + preview_height + gap),
                    pos2(right, bottom - (preview_top - top)),
                );
                self.input(ui, t, edit, now);
                let valid = self.preview(
                    ui,
                    t,
                    bounds(left, preview_top, w, preview_height),
                    cache,
                    now,
                );
                let y = bottom + footer / 2.;
                let text = if self.existing {
                    "更新"
                } else if !self.range.is_empty() {
                    "替换选区"
                } else {
                    "插入"
                };
                let active = bounds(right - 101., y - 17., 101., 34.);
                let cancel = bounds(active.left() - 84., y - 17., 74., 34.);
                if button(ui, t, "cancel-media", cancel, "取消", false, true) {
                    action = Reply::Cancel;
                }
                if button(ui, t, "insert-media", active, text, true, valid) || insert_key && valid {
                    action = Reply::Insert;
                }
                let hint = if self.generated == Some(self.index) {
                    "编辑源码后可点「还原」返回步骤输入。"
                } else {
                    self.entries[self.index].tip
                };
                short(
                    &p,
                    pos2(r.left() + pad, y),
                    hint,
                    font(12.5),
                    t.minor,
                    cancel.left() - r.left() - pad - 10.,
                );
                ui.interact(active, ui.scope_id().with("submit-hint"), Sense::hover())
                    .on_hover_text("确认  Ctrl + Enter");
            });
        if response.should_close() {
            Reply::Cancel
        } else {
            action
        }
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
                    self.notice("原文档已经关闭。");
                }
            }
        }
        self.ctx.request_repaint();
    }
}
#[cfg(test)]
mod tests;
