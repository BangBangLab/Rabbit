//! Keyboard-friendly note switcher. Searching a directory is opt-in. Paths,
//! queries and excerpts are retained only in the current application session.
mod index;
use super::{Rabbit, links::Route, model::Tab, theme::*};
use eframe::egui::*;
use egui_phosphor::regular as ph;
use index::{Item, Request, Snapshot, Stats, Update};
pub(super) use index::{Location, Source};
use std::{
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};

struct Worker {
    cancel: Arc<AtomicBool>,
    rx: mpsc::Receiver<Update>,
}
impl Drop for Worker {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

#[derive(Default)]
pub(super) struct Workspace {
    pub visible: bool,
    pub root: Option<PathBuf>,
    content: bool,
    query: [String; 2],
    case: bool,
    items: Vec<Item>,
    stats: Stats,
    error: Option<String>,
    focus: bool,
    selected: usize,
    worker: Option<Worker>,
    due: Option<Instant>,
    scroll: Option<f32>,
    enter: bool,
}
impl Workspace {
    pub fn open(&mut self, content: bool, term: Option<String>) {
        self.visible = true;
        self.focus = true;
        self.content = content;
        if let Some(s) = term {
            self.query[1] = s;
        }
        self.refresh(false);
    }
    fn refresh(&mut self, delay: bool) {
        self.worker = None;
        self.items.clear();
        self.stats = Stats::default();
        self.selected = 0;
        self.scroll = Some(0.);
        self.error = None;
        self.enter = false;
        self.due = Some(
            Instant::now()
                + if delay {
                    Duration::from_millis(145)
                } else {
                    Duration::ZERO
                },
        );
    }
    fn close(&mut self) {
        self.visible = false;
        self.worker = None;
        self.due = None;
        self.items.clear();
    }
    fn start(&mut self, ctx: &Context, tabs: &[Tab]) {
        let (tx, rx) = mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let stop = cancel.clone();
        let request = Request {
            root: self.root.clone(),
            snapshots: tabs
                .iter()
                .map(|t| Snapshot {
                    id: t.id,
                    revision: t.edit.revision,
                    title: t.title.clone(),
                    dirty: t.edit.dirty(),
                    path: t.file.clone(),
                    buf: t.edit.buf.clone(),
                })
                .collect(),
            query: self.query[usize::from(self.content)].clone(),
            content: self.content,
            case: self.case,
        };
        let ctx = ctx.clone();
        let job = std::thread::Builder::new()
            .name("rabbit-folder".into())
            .spawn(move || {
                let notify = |message| {
                    let _ = tx.send(message);
                    ctx.request_repaint();
                };
                if let Err(e) = index::run(request, &stop, &notify) {
                    notify(Update::Error(format!("{e:#}")));
                }
            });
        if let Err(e) = job {
            self.error = Some(format!("无法开始搜索。{e}"));
        } else {
            self.worker = Some(Worker { cancel, rx });
        }
    }
    fn poll(&mut self, ctx: &Context, tabs: &[Tab]) {
        if let Some(t) = self.due {
            let remaining = t.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                self.due = None;
                self.start(ctx, tabs);
            } else {
                ctx.request_repaint_after(remaining);
            }
        }
        if let Some(worker) = &self.worker {
            loop {
                match worker.rx.try_recv() {
                    Ok(Update::Rows(mut items, stats)) => {
                        self.stats = stats;
                        self.items.append(&mut items);
                    }
                    Ok(Update::Done(stats)) => {
                        self.stats = stats;
                        self.worker = None;
                        break;
                    }
                    Ok(Update::Error(e)) => {
                        self.error = Some(e);
                        self.worker = None;
                        break;
                    }
                    Err(mpsc::TryRecvError::Disconnected) => {
                        self.error = Some("文件夹搜索中断，请刷新重试。".into());
                        self.worker = None;
                        break;
                    }
                    Err(mpsc::TryRecvError::Empty) => {
                        ctx.request_repaint_after(Duration::from_millis(120));
                        break;
                    }
                }
            }
        }
    }
    fn summary(&self) -> String {
        let s = self.stats;
        let active = self.worker.is_some() || self.due.is_some();
        let matches = self.content && !self.query[1].is_empty();
        let mut status = if matches {
            format!(
                "{}{} 行 · {} 份文稿",
                s.hits,
                if s.capped { "+" } else { "" },
                s.files
            )
        } else {
            format!("{} 份文稿", s.hits)
        };
        if active {
            status.push_str("  正在搜索…");
        } else if s.truncated || s.capped {
            status.push_str("  仅列出部分");
        }
        if s.skipped > 0 {
            status.push_str(&format!("  跳过 {}", s.skipped));
        }
        status
    }
    fn row(ui: &mut Ui, t: Palette, item: &Item, selected: bool, row_h: f32) -> bool {
        let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), row_h), Sense::click());
        let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
        let p = ui.painter();
        if selected || resp.hovered() {
            p.rect_filled(
                r.shrink2(vec2(1., 1.5)),
                8,
                if selected { t.selected } else { t.hover },
            );
        }
        let accent = if selected { t.accent } else { t.minor };
        glyph(
            p,
            pos2(r.left() + 22., r.center().y),
            ph::FILE_TEXT,
            20.,
            accent,
        );
        let x = r.left() + 43.;
        let right = r.right() - 15.;
        let y = r.top() + 17.;
        let title = if item.edited {
            format!("{}   •", item.title)
        } else {
            item.title.clone()
        };
        let suffix = if let Some(preview) = &item.preview {
            format!("第 {} 行", preview.line)
        } else if matches!(item.location.source, Source::Open { .. }) {
            "已打开".into()
        } else {
            String::new()
        };
        let title_width = (right - x - 100.).max(60.);
        let name_width = p
            .layout_no_wrap(title.clone(), bold(14.), t.text)
            .size()
            .x
            .min(title_width);
        short(
            p,
            pos2(x, y),
            &title,
            bold(14.),
            if selected { t.accent } else { t.ink },
            title_width,
        );
        p.text(
            pos2(right, y),
            Align2::RIGHT_CENTER,
            suffix,
            font(12.),
            t.minor,
        );
        if let (Some(preview), Some((_, value))) = (&item.preview, &item.location.found) {
            if !item.folder.is_empty() && title_width > name_width + 42. {
                short(
                    p,
                    pos2(x + name_width + 15., y),
                    &item.folder,
                    font(12.),
                    t.muted,
                    title_width - name_width - 15.,
                );
            }
            let mut job = text::LayoutJob::default();
            let fmt = |c| TextFormat::simple(font(14.), c);
            job.append(&preview.before, 0., fmt(t.text));
            job.append(
                value,
                0.,
                TextFormat {
                    background: t.found,
                    ..fmt(t.ink)
                },
            );
            job.append(&preview.after, 0., fmt(t.text));
            job.wrap.max_rows = 1;
            job.wrap.max_width = (right - x).max(20.);
            job.wrap.break_anywhere = true;
            let galley = p.layout_job(job);
            p.galley(pos2(x, r.top() + 31.), galley, t.text);
        } else {
            let place = if !item.folder.is_empty() {
                item.folder.as_str()
            } else if matches!(item.location.source, Source::Open { .. }) {
                "当前窗口"
            } else {
                "文件夹根目录"
            };
            short(p, pos2(x, y + 21.), place, font(12.5), t.muted, right - x);
        }

        resp.clicked()
    }
    pub fn show(
        &mut self,
        ui: &Ui,
        t: Palette,
        interactive: bool,
        tabs: &[Tab],
    ) -> Option<Location> {
        self.poll(ui.ctx(), tabs);
        let screen = ui.max_rect();
        let mut close = false;
        let mut choice = None;
        let response = Modal::new(Id::unique("workspace"))
            .frame(
                Frame::popup(ui.style())
                    .fill(t.panel)
                    .stroke(Stroke::new(1., t.border))
                    .corner_radius(15)
                    .inner_margin(14),
            )
            .show(ui.ctx(), |ui| {
                let width = (screen.width() - 72.).clamp(380., 694.);
                ui.set_width(width);
                ui.spacing_mut().item_spacing = Vec2::ZERO;
                let (top, _) = ui.allocate_exact_size(vec2(width, 39.), Sense::hover());
                let p = ui.painter().clone();
                let left = top.left();
                let y = top.center().y;
                let tabs_rect = bounds(left + 3., y - 16., 178., 32.);
                p.rect_filled(tabs_rect, 8, t.code_bg);
                let (mut mode, mut refresh) = (self.content, false);
                let mut keep_focus = false;
                for (i, name, tip) in [
                    (0, "找文件", "按文件名或路径快速打开  Ctrl + Shift + E"),
                    (1, "搜正文", "跨文件搜索  Ctrl + Shift + F"),
                ] {
                    let r = bounds(
                        tabs_rect.left() + 2. + 87. * i as f32,
                        tabs_rect.top() + 2.,
                        87.,
                        28.,
                    );
                    let resp = hover(ui, ("scope", i), r, tip);
                    let active = self.content == (i == 1);
                    if active {
                        p.rect_filled(r, 7, t.panel);
                        stroke(&p, r, 7, t.border);
                    }
                    p.text(
                        r.center(),
                        Align2::CENTER_CENTER,
                        name,
                        if active { bold(14.) } else { font(14.) },
                        if active { t.accent } else { t.minor },
                    );
                    if resp.clicked() {
                        mode = i == 1;
                        keep_focus = true;
                    }
                }
                let root = self.root.as_ref();
                let caption = root
                    .and_then(|r| r.file_name())
                    .map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or_else(|| {
                        if root.is_some() {
                            "根目录".to_owned()
                        } else {
                            "已打开的文稿".to_owned()
                        }
                    });
                let dir = bounds(top.left() + 196., y - 15., top.width() - 297., 30.);
                let tip = root
                    .map(|r| r.display().to_string())
                    .unwrap_or_else(|| "选择文件夹，搜索其中的 Markdown 和文本文件".into());
                let resp = hover(ui, "choose-folder", dir, &tip);
                if resp.hovered() {
                    p.rect_filled(dir, 6, t.hover);
                }
                glyph(
                    &p,
                    pos2(dir.left() + 15., y),
                    ph::FOLDER_OPEN,
                    18.,
                    t.accent,
                );
                short(
                    &p,
                    pos2(dir.left() + 31., y),
                    &caption,
                    font(13.),
                    t.text,
                    dir.width() - 55.,
                );
                glyph(&p, pos2(dir.right() - 12., y), ph::CARET_DOWN, 13., t.muted);
                if resp.clicked()
                    && interactive
                    && let Some(folder) = rfd::FileDialog::new()
                        .set_title("选择要查找文稿的文件夹")
                        .pick_folder()
                {
                    self.root = Some(folder);
                    refresh = true;
                }
                if self.root.is_some()
                    && icon_button(
                        ui,
                        t,
                        "clear-folder",
                        bounds(top.right() - 95., y - 14., 28., 28.),
                        ph::FILES,
                        "只搜索已打开的文稿",
                        false,
                    )
                {
                    self.root = None;
                    refresh = true;
                }
                if icon_button(
                    ui,
                    t,
                    "rescan",
                    bounds(top.right() - 63., y - 14., 28., 28.),
                    ph::ARROW_CLOCKWISE,
                    "重新扫描  F5",
                    false,
                ) {
                    refresh = true;
                }
                if icon_button(
                    ui,
                    t,
                    "end-search",
                    bounds(top.right() - 30., y - 14., 28., 28.),
                    ph::X,
                    "关闭  Esc",
                    false,
                ) {
                    close = true;
                }
                ui.input(|i| {
                    if i.key_pressed(Key::F5) {
                        refresh = true;
                    }
                    if i.modifiers.command && i.modifiers.shift {
                        if i.key_pressed(Key::E) {
                            mode = false;
                        }
                        if i.key_pressed(Key::F) {
                            mode = true;
                        }
                    }
                });
                if mode != self.content || refresh {
                    self.open(mode, None);
                }
                self.focus |= keep_focus;
                ui.add_space(10.);
                let (field, _) = ui.allocate_exact_size(vec2(width, 46.), Sense::hover());
                p.rect_filled(field, 9, t.paper);
                stroke(&p, field, 9, t.marker);
                glyph(
                    &p,
                    pos2(field.left() + 22., field.center().y),
                    ph::MAGNIFYING_GLASS,
                    21.,
                    t.accent,
                );
                let x = field.right();
                let id = usize::from(self.content);
                let box_rect = bounds(
                    left + 42.,
                    field.top() + 3.,
                    width - if self.content { 126. } else { 83. },
                    40.,
                );
                let resp = ui.put(
                    box_rect,
                    TextEdit::singleline(&mut self.query[id])
                        .id_salt(("query", id))
                        .font(font(16.))
                        .frame(Frame::new().inner_margin(Margin::symmetric(1, 8)))
                        .desired_width(box_rect.width())
                        .hint_text(if self.content {
                            "搜索文字，包含未保存的修改"
                        } else {
                            "输入文件名或路径，空格分隔多个关键词"
                        }),
                );
                if self.focus {
                    resp.request_focus();
                    self.focus = false;
                }
                let mut change = resp.changed();
                if !self.query[id].is_empty()
                    && icon_button(
                        ui,
                        t,
                        "erase-query",
                        bounds(
                            x - if self.content { 77. } else { 36. },
                            field.top() + 9.,
                            27.,
                            28.,
                        ),
                        ph::X_CIRCLE,
                        "清空搜索",
                        false,
                    )
                {
                    self.query[id].clear();
                    self.focus = true;
                    change = true;
                }
                if self.content {
                    let r = bounds(x - 43., field.top() + 8., 34., 30.);
                    let r0 = hover(ui, "case", r, "区分大小写");
                    if self.case || r0.hovered() {
                        p.rect_filled(r, 6, if self.case { t.selected } else { t.hover });
                    }
                    p.text(
                        r.center(),
                        Align2::CENTER_CENTER,
                        "Aa",
                        bold(14.),
                        if self.case { t.accent } else { t.minor },
                    );
                    if r0.clicked() {
                        self.case = !self.case;
                        self.focus = true;
                        change = true;
                    }
                }
                if change {
                    self.refresh(!self.query[id].is_empty());
                }
                ui.add_space(8.);
                let busy = self.worker.is_some() || self.due.is_some();
                let (up, down, enter) = ui.input(|i| {
                    (
                        i.key_pressed(Key::ArrowUp),
                        i.key_pressed(Key::ArrowDown),
                        i.key_pressed(Key::Enter),
                    )
                });
                let n = self.items.len();
                let row_h = 57.;
                let height = (screen.height() - 213.).clamp(108., 399.);
                if n > 0 {
                    if up || down {
                        self.selected = (self.selected + if up { n - 1 } else { 1 }) % n;
                        self.scroll = Some(
                            ((self.selected as f32 + 0.5) * row_h - height / 2.)
                                .clamp(0., (n as f32 * row_h - height).max(0.)),
                        );
                    }
                    if enter || self.enter {
                        choice = Some(self.items[self.selected.min(n - 1)].location.clone());
                    }
                } else if enter && busy {
                    self.enter = true;
                    self.focus = true;
                }
                if n == 0 {
                    let (r, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
                    let msg = self.error.as_deref().unwrap_or(if busy {
                        "正在查找…"
                    } else if self.root.is_none() {
                        "已打开的文稿中没有匹配项"
                    } else {
                        "没有找到匹配的文稿"
                    });
                    p.text(
                        r.center(),
                        Align2::CENTER_CENTER,
                        msg,
                        font(15.),
                        if self.error.is_some() {
                            t.error
                        } else {
                            t.minor
                        },
                    );
                } else {
                    let mut area = ScrollArea::vertical()
                        .id_salt("folder-results")
                        .max_height(height)
                        .min_scrolled_height(height)
                        .auto_shrink([false, false]);
                    if let Some(y) = self.scroll.take() {
                        area = area.vertical_scroll_offset(y);
                    }
                    area.show_rows(ui, row_h, n, |ui, rows| {
                        for i in rows {
                            let item = &self.items[i];
                            if Self::row(ui, t, item, self.selected == i, row_h) {
                                choice = Some(item.location.clone());
                            }
                        }
                    });
                }
                ui.add_space(7.);
                let (bottom, _) = ui.allocate_exact_size(vec2(width, 31.), Sense::hover());
                p.hline(bottom.x_range(), bottom.top(), Stroke::new(1., t.border));
                let y = bottom.center().y + 4.;
                let hint = if self.root.is_none() {
                    "选择文件夹以搜索更多文稿"
                } else {
                    "↑ ↓  选择      Enter  打开      Esc  关闭"
                };
                let hint_rect = bounds(bottom.left() + 2., y - 13., 210., 26.);
                if self.root.is_none() {
                    glyph(&p, pos2(left + 15., y), ph::FOLDER_OPEN, 16., t.accent);
                    label(&p, pos2(left + 30., y), hint, font(12.5), t.accent);
                    if hover(ui, "pick-folder", hint_rect, "打开文件夹").clicked()
                        && interactive
                        && let Some(folder) = rfd::FileDialog::new().pick_folder()
                    {
                        self.root = Some(folder);
                        self.open(self.content, None);
                    }
                } else {
                    label(&p, pos2(left + 8., y), hint, font(12.), t.muted);
                }
                p.text(
                    pos2(bottom.right() - 9., y),
                    Align2::RIGHT_CENTER,
                    self.summary(),
                    font(12.5),
                    t.minor,
                );
            });
        if close || response.should_close() || choice.is_some() {
            self.close();
        }
        choice
    }
}

impl Rabbit {
    pub(super) fn workspace_search(&mut self, content: bool) {
        self.find.dismiss();
        let edit = &self.tab().edit;
        let selected = (content && edit.sel.range().len() <= 1024)
            .then(|| edit.selected())
            .filter(|s| !s.trim().is_empty() && !s.contains(['\n', '\r']));
        self.workspace.open(content, selected);
    }
    pub(super) fn open_folder(&mut self, path: PathBuf) {
        self.overlays.commands = None;
        self.overlays.menu = None;
        self.find.dismiss();
        self.workspace.root = Some(std::path::absolute(&path).unwrap_or(path));
        self.workspace.open(false, None);
    }
    pub(super) fn go_result(&mut self, location: Location) {
        let route = Route {
            origin: self.tab().id,
            fragment: String::new(),
            location: Some(location.clone()),
        };
        match location.source {
            Source::Open { id, .. } => {
                if let Some(i) = self.session.tabs().iter().position(|t| t.id == id) {
                    self.switch(i);
                    self.arrive(route);
                } else {
                    self.notice("这份文稿已关闭，请重新搜索。");
                }
            }
            Source::Disk(path, _) => self.open_at(path, Some(route)),
        }
    }
}
