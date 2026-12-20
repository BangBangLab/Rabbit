use super::{
    jobs::{Message, Outcome, guarded},
    model::Tab,
    theme::*,
};
use eframe::egui::*;
use egui_phosphor::regular as ph;
use rabbit_markdown::{
    edit::{Editor, PreparedEdits},
    search::{self, Matches},
};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
    mpsc,
};

#[derive(Default)]
pub struct Find {
    pub visible: bool,
    pub results: Matches,
    pub notice: Option<String>,
    replace: bool,
    line: bool,
    focus: bool,
    options: search::Options,
    error: Option<String>,
    query: String,
    replacement: String,
    number: String,
    index: usize,
    serial: u64,
    running: Option<Arc<AtomicBool>>,
    pub(super) replacing: bool,
    resume: Option<bool>,
    scheduled: Option<(u64, u64, String, search::Options)>,
    remembered: bool,
}
impl Find {
    pub fn open(&mut self, editor: &Editor, replace: bool, line: bool) {
        let newly_opened = !self.visible;
        self.dismiss();
        if newly_opened {
            self.remembered = false;
        }
        self.visible = true;
        self.replace = replace;
        self.line = line;
        self.focus = true;
        if newly_opened && !editor.sel.empty() && editor.sel.range().len() < 256 {
            let s = editor.selected();
            if !s.contains('\n') {
                self.query = if self.options.regex {
                    regex::escape(&s)
                } else {
                    s
                };
            }
        }
        if line {
            self.number.clear();
        }
        self.scheduled = None;
    }
    pub fn repeat(&mut self, editor: &Editor, backward: bool) {
        if self.query.is_empty() {
            self.open(editor, false, false);
        } else {
            self.visible = true;
            self.open(editor, false, false);
            self.remembered = false;
            self.resume = Some(backward);
        }
    }
    fn cancel(&mut self) {
        if let Some(stop) = self.running.take() {
            stop.store(true, Ordering::Relaxed);
        }
        self.replacing = false;
        self.serial += 1;
    }
    pub fn dismiss(&mut self) {
        self.visible = false;
        self.cancel();
        self.resume = None;
        self.results = Matches::default();
        self.scheduled = None;
    }
    pub fn complete(&mut self, serial: u64, result: Outcome<Matches>, tab: &mut Tab) {
        if serial != self.serial || !self.visible {
            return;
        }
        self.running = None;
        if !self
            .scheduled
            .as_ref()
            .is_some_and(|(id, rev, _, _)| *id == tab.id && *rev == tab.edit.revision)
        {
            return;
        }
        match result {
            Ok(results) => {
                self.results = results;
                let ranges = &self.results.ranges;
                let start = tab.edit.sel.range().start;
                self.index = ranges.partition_point(|r| r.start < start);
                match self.resume.take() {
                    Some(true) => {
                        self.index = self
                            .index
                            .checked_sub(1)
                            .unwrap_or_else(|| ranges.len().saturating_sub(1))
                    }
                    Some(false) if ranges.get(self.index) == Some(&tab.edit.sel.range()) => {
                        self.index += 1
                    }
                    _ => {}
                }
                if self.index >= self.results.ranges.len() {
                    self.index = 0;
                }
                self.goto(tab);
            }
            Err(e) => self.error = Some(e),
        }
    }
    fn goto(&mut self, tab: &mut Tab) {
        if let Some(range) = self.results.ranges.get(self.index) {
            if !self.remembered {
                tab.view.remember(&mut tab.edit);
                self.remembered = true;
            }
            tab.view.go_to(&mut tab.edit, range.clone());
        }
    }
    fn schedule(&mut self, ctx: &Context, tab: &mut Tab, sender: &mpsc::Sender<Message>) {
        let spec = (tab.id, tab.edit.revision, self.query.clone(), self.options);
        if self.scheduled.as_ref() == Some(&spec) {
            return;
        }
        self.scheduled = Some(spec);
        self.error = None;
        self.results = Matches::default();
        self.index = 0;
        self.cancel();
        if self.query.is_empty() {
            return;
        }
        let (buf, query, options, serial) = (
            tab.edit.buf.clone(),
            self.query.clone(),
            self.options,
            self.serial,
        );
        if buf.len() <= 384 * 1024 && !options.regex {
            self.complete(
                serial,
                guarded(|| search::find_with(&buf, &query, options, || false)),
                tab,
            );
            return;
        }
        let stop = Arc::new(AtomicBool::new(false));
        self.running = Some(stop.clone());
        let ctx = ctx.clone();
        let sender = sender.clone();
        std::thread::spawn(move || {
            let result = guarded(|| {
                search::find_with(&buf, &query, options, || stop.load(Ordering::Relaxed))
            });
            let _ = sender.send(Message::Found { serial, result });
            ctx.request_repaint();
        });
    }
    fn replace_all(&mut self, ctx: &Context, tab: &mut Tab, sender: &mpsc::Sender<Message>) {
        self.cancel();
        self.replacing = true;
        let id = tab.id;
        let (serial, options, query, template) = (
            self.serial,
            self.options,
            self.query.clone(),
            self.replacement.clone(),
        );
        let newline = tab.edit.newline;
        let batch = tab.edit.pending_edits();
        let stop = Arc::new(AtomicBool::new(false));
        self.running = Some(stop.clone());
        let ctx = ctx.clone();
        let sender = sender.clone();
        let job = std::thread::Builder::new()
            .name("replace-all".into())
            .spawn(move || {
                let result = guarded(|| {
                    let operation = search::ReplaceAll {
                        query: &query,
                        options,
                        template: &template,
                        newline,
                    };
                    operation
                        .prepare(batch, || stop.load(Ordering::Relaxed))
                        .map(Box::new)
                });
                if !stop.load(Ordering::Relaxed) {
                    let _ = sender.send(Message::Replaced { serial, id, result });
                    ctx.request_repaint();
                }
            });
        if let Err(e) = job {
            self.cancel();
            self.notice = Some(format!("替换未启动，{e}"));
        }
    }
    pub fn replaced(
        &mut self,
        serial: u64,
        id: u64,
        result: Outcome<Box<PreparedEdits>>,
        tab: &mut Tab,
    ) {
        if !self.visible || !self.replacing || serial != self.serial || id != tab.id {
            return;
        }
        self.running = None;
        self.replacing = false;
        match result {
            Ok(done) => {
                let count = done.count();
                if tab.edit.apply_edits(*done) {
                    self.dismiss();
                    tab.changed();
                    tab.view.caret_changed();
                    self.notice = Some(format!("已替换 {count} 处，Ctrl + Z 可撤销"));
                } else {
                    self.notice = Some("文档已变化，替换已取消。".into());
                }
            }
            Err(e) => self.notice = Some(e),
        }
    }
    pub fn bar(
        &mut self,
        ui: &mut Ui,
        t: Palette,
        area: Rect,
        tab: &mut Tab,
        sender: &mpsc::Sender<Message>,
    ) -> f32 {
        let h = if self.replace { 90. } else { 48. };
        let bar = bounds(area.left(), area.top(), area.width(), h);
        let mut ui = ui.new_child(UiBuilder::new().max_rect(bar));
        let p = ui.painter().clone();
        p.rect_filled(bar, 0, t.paper);
        p.hline(bar.x_range(), bar.bottom() - 0.5, Stroke::new(1., t.border));
        let width = (bar.width() - 32.).min(740.);
        let left = bar.center().x - width * 0.5;
        let right = left + width;
        let y = bar.top() + 8.;
        let field =
            |ui: &mut Ui, id: &'static str, r: Rect, text: &mut String, hint: &'static str| {
                ui.put(
                    r,
                    TextEdit::singleline(text)
                        .id_salt(id)
                        .hint_text(hint)
                        .font(font(14.))
                        .desired_width(r.width())
                        .frame(
                            Frame::new()
                                .inner_margin(Margin::symmetric(9, 5))
                                .fill(t.code_bg)
                                .corner_radius(6)
                                .stroke(Stroke::new(1., t.border)),
                        ),
                )
            };
        let button = |ui: &Ui, name: &str, r: Rect| {
            let resp = hover(ui, name, r, "");
            p.rect_filled(r, 6, if resp.hovered() { t.selected } else { t.hover });
            p.text(r.center(), Align2::CENTER_CENTER, name, font(13.), t.accent);
            resp.clicked()
        };
        let key = ui.input(|i| i.key_pressed(Key::Enter));
        let shift = ui.input(|i| i.modifiers.shift);
        let close = icon_button(
            &ui,
            t,
            "find-close",
            bounds(right - 30., y, 30., 30.),
            ph::X,
            "关闭  Esc",
            false,
        );
        if self.line {
            label(&p, pos2(left, y + 15.), "跳至行", font(14.), t.text);
            let hint = tab
                .edit
                .buf
                .line_count()
                .map(|c| format!("1 – {c}"))
                .unwrap_or_else(|| "正在索引".into());
            let r = field(
                &mut ui,
                "go-num",
                bounds(left + 60., y, width - 197., 32.),
                &mut self.number,
                "输入行号",
            );
            if self.focus {
                r.request_focus();
                self.focus = false;
            }
            if button(&ui, "跳转", bounds(right - 127., y, 85., 31.)) || key {
                if let Some(at) = self
                    .number
                    .trim()
                    .parse::<usize>()
                    .ok()
                    .filter(|&n| n > 0)
                    .and_then(|n| tab.edit.buf.goto_line(n))
                {
                    tab.view.navigate(&mut tab.edit, at);
                    self.dismiss();
                } else {
                    self.notice = Some(format!("请输入有效行号  {hint}"));
                }
            }
        } else {
            if icon_button(
                &ui,
                t,
                "replace-toggle",
                bounds(left, y, 28., 30.),
                if self.replace {
                    ph::CARET_DOWN
                } else {
                    ph::CARET_RIGHT
                },
                "展开或收起替换",
                false,
            ) {
                self.replace = !self.replace;
            }
            let field_width = (width - 354.).max(90.);
            let query = field(
                &mut ui,
                "find",
                bounds(left + 34., y, field_width, 32.),
                &mut self.query,
                if self.options.regex {
                    "逐行正则表达式"
                } else {
                    "查找文档"
                },
            );
            if self.focus {
                query.request_focus();
                if let Some(mut state) = TextEdit::load_state(ui.ctx(), query.id) {
                    state.cursor.set_char_range(Some(text::CCursorRange::two(
                        text::CCursor::new(0),
                        text::CCursor::new(self.query.chars().count()),
                    )));
                    state.store(ui.ctx(), query.id);
                }
                self.focus = false;
            }
            if icon_button(
                &ui,
                t,
                "case",
                bounds(right - 312., y, 32., 30.),
                ph::TEXT_AA,
                "区分大小写",
                self.options.case_sensitive,
            ) {
                self.options.case_sensitive = !self.options.case_sensitive;
            }
            let option = |x: f32, title: &str, tip: &str, active: bool| {
                let r = bounds(right - x, y, 31., 30.);
                let hit = hover(&ui, ("search-mode", title), r, tip);
                if active || hit.hovered() {
                    p.rect_filled(r, 5, if active { t.selected } else { t.hover });
                }
                let c = if active { t.accent } else { t.minor };
                p.text(r.center(), Align2::CENTER_CENTER, title, mono(14.), c);
                if title == "ab" {
                    p.hline(
                        r.left() + 7.0..=r.right() - 7.,
                        r.bottom() - 6.,
                        Stroke::new(1., c),
                    );
                }
                hit.clicked()
            };
            if option(277., "ab", "仅匹配完整单词", self.options.word) {
                self.options.word = !self.options.word;
            }
            if option(242., ".*", "使用正则表达式（逐行匹配）", self.options.regex) {
                self.options.regex = !self.options.regex;
            }
            let resuming = self.resume.is_some();
            self.schedule(ui.ctx(), tab, sender);
            let n = self.results.ranges.len();
            let counter = if self.error.is_some() {
                "查看错误".into()
            } else if self.replacing {
                "正在替换".into()
            } else if self.running.is_some() {
                "查找中".into()
            } else if n == 0 {
                "0 / 0".into()
            } else {
                format!(
                    "{} / {n}{}",
                    self.index + 1,
                    if self.results.capped { "+" } else { "" }
                )
            };
            p.text(
                pos2(right - 159., y + 15.),
                Align2::CENTER_CENTER,
                counter,
                font(if n >= 10000 { 10.5 } else { 12.5 }),
                if self.error.is_some() {
                    t.error
                } else {
                    t.minor
                },
            );
            if let Some(e) = &self.error {
                let r = bounds(right - 209., y, 99., 30.);
                if hover(&ui, "find-error", r, e).clicked() {
                    self.notice = Some(e.clone());
                }
            }
            let up = icon_button(
                &ui,
                t,
                "find-prev",
                bounds(right - 107., y, 32., 30.),
                ph::ARROW_UP,
                "上一个  Shift + Enter",
                false,
            );
            let down = icon_button(
                &ui,
                t,
                "find-next",
                bounds(right - 72., y, 32., 30.),
                ph::ARROW_DOWN,
                "下一个  Enter",
                false,
            );
            let key = key || !resuming && ui.input(|i| i.key_pressed(Key::F3));
            if n > 0 && !self.replacing && (up || down || key) {
                self.index = (self.index + if up || key && shift { n - 1 } else { 1 }) % n;
                self.goto(tab);
                query.request_focus();
            }
            if self.replace {
                let edit = field(
                    &mut ui,
                    "replacement",
                    bounds(left + 34., y + 41., width - 222., 32.),
                    &mut self.replacement,
                    if self.options.regex {
                        "替换为   可用 $1、${name}、\\n、\\t"
                    } else {
                        "替换为"
                    },
                );
                if edit.changed() && self.replacing {
                    self.cancel();
                }
                let single = button(&ui, "替换", bounds(right - 179., y + 41., 66., 31.));
                let all = button(
                    &ui,
                    if self.replacing {
                        "取消替换"
                    } else {
                        "全部替换"
                    },
                    bounds(right - 105., y + 41., 105., 31.),
                );
                if self.replacing {
                    if all {
                        self.cancel();
                        self.notice = Some("已取消替换".into());
                    }
                } else if n > 0 && (single || all) {
                    if !tab.edit.buf.writable() {
                        self.notice = Some("此文档只读，不能替换。".into());
                    } else if all {
                        self.replace_all(ui.ctx(), tab, sender);
                    } else {
                        match self.results.replacements(
                            &tab.edit.buf,
                            self.index..self.index + 1,
                            &self.replacement,
                            tab.edit.newline,
                        ) {
                            Ok(values) => {
                                tab.edit
                                    .replace(self.results.ranges[self.index].clone(), &values[0]);
                                tab.changed();
                                tab.view.caret_changed();
                                self.results = Matches::default();
                                ui.ctx().request_repaint();
                            }
                            Err(e) => self.notice = Some(e.to_string()),
                        }
                    }
                }
            }
        }
        if close {
            self.dismiss();
            tab.view.focused = true;
        }
        h
    }
}
