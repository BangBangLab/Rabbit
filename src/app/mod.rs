//! Application shell. Views emit commands and signals, the platform input
//! adapter routes events, and only the active tab owns the editor selection.
mod actions;
mod art;
pub(crate) mod association;
mod batch;
mod bundle;
mod chrome;
mod clipboard;
mod commands;
mod files;
mod find;
mod gallery;
mod input;
mod jobs;
mod layout;
mod links;
mod model;
mod network;
mod preferences;
mod print;
mod remote;
#[cfg(test)]
mod render_tests;
mod reports;
mod resume;
mod review;
mod theme;
pub(crate) mod updates;
mod view;
mod viewer;
mod volumes;
mod width;
mod workspace;

use actions::Cmd;
use eframe::egui::{self, *};
use input::Target;
use jobs::Message;
use model::Tab;
use preferences::Preferences;
use std::{
    path::PathBuf,
    sync::mpsc,
    time::{Duration, Instant},
};
use theme::*;
pub fn icon() -> IconData {
    art::logo()
}
pub const GUIDE: &str = include_str!("../../assets/guide.md");

#[derive(Clone, Copy, PartialEq, Debug, Hash)]
enum Menu {
    File,
    OpenAs,
    Encoding,
    Export,
    Excerpt,
    Heading,
    More,
    Context,
    Insert,
    Recent,
    Settings,
    Zoom,
    BodyWidth,
    Colors,
    Tabs,
    Table,
}
#[derive(Clone, Copy)]
struct OpenMenu {
    kind: Menu,
    at: Pos2,
    align_right: bool,
}
enum Dialog {
    Review(Box<review::Panel>),
    Bundle(Box<bundle::Panel>),
    Reports,
    DefaultEditor(bool),
    Updates,
    Dirty(u64),
    Reload(u64),
    Error(String),
    Help,
}
struct Notice {
    text: String,
    until: Instant,
}
pub struct Rabbit {
    ctx: Context,
    prefs: Preferences,
    interactive: bool,
    logo: TextureHandle,
    media: art::ArtCache,
    updates: updates::Updates,
    tabs: Vec<Tab>,
    active: usize,
    serial: u64,
    untitled: usize,
    send: mpsc::Sender<Message>,
    recv: mpsc::Receiver<Message>,
    pending: usize,
    loading: Vec<files::Loading>,
    reports: reports::Reports,
    menu: Option<OpenMenu>,
    dialog: Option<Dialog>,
    toast: Option<Notice>,
    commands: Option<commands::Commands>,
    workspace: workspace::Workspace,
    batch: batch::Batch,
    volumes: volumes::Panel,
    packing: Option<bundle::Progress>,
    viewer: Option<viewer::Viewer>,
    gallery: Option<gallery::Gallery>,
    link: Option<links::Panel>,
    print: Option<print::Print>,
    find: find::Find,
    quitting: bool,
    exit: bool,
    focus_mode: bool,
    full: bool,
    cached_title: String,
    pref_dirty: Option<Instant>,
    show_recent: bool,
    resume: resume::Runtime,
    tab_scroll: f32,
    resize_start: Option<f32>,
    draft_dir: Option<PathBuf>,
    draft_jobs: usize,
}
impl Rabbit {
    pub fn new(cc: &eframe::CreationContext<'_>, startup: updates::Startup) -> Self {
        Self::create(cc.egui_ctx.clone(), true, startup)
    }
    #[cfg(test)]
    fn build(ctx: Context, interactive: bool) -> Self {
        Self::create(ctx, interactive, updates::Startup::default())
    }
    fn create(ctx: Context, interactive: bool, startup: updates::Startup) -> Self {
        let prefs = if interactive {
            Preferences::load()
        } else {
            Preferences::default()
        };
        theme::install_fonts(&ctx);
        prefs.palette().apply(&ctx);
        ctx.options_mut(|opt| opt.zoom_with_keyboard = false);
        let art = icon();
        let logo = ctx.load_texture(
            "Rabbit",
            ColorImage::from_rgba_unmultiplied(
                [art.width as usize, art.height as usize],
                &art.rgba,
            ),
            TextureOptions::LINEAR.with_mipmap_mode(Some(TextureFilter::Linear)),
        );
        let (send, recv) = mpsc::channel();
        let args = if interactive && !startup.restarting() {
            std::env::args_os()
                .skip(1)
                .map(PathBuf::from)
                .collect::<Vec<_>>()
        } else {
            vec![]
        };
        #[cfg(target_os = "macos")]
        let args = args
            .into_iter()
            .chain(association::finder_documents(&ctx))
            .collect::<Vec<_>>();
        let offer = interactive && args.is_empty() && !startup.restarting();
        let mut first =
            if prefs.guide && args.is_empty() && !prefs.has_session() && !startup.restarting() {
                Tab::guide()
            } else {
                Tab::blank(1)
            };
        first.id = 1;
        let mut app = Self {
            ctx: ctx.clone(),
            prefs,
            interactive,
            logo,
            media: art::ArtCache::new(ctx),
            updates: Default::default(),
            tabs: vec![first],
            active: 0,
            serial: 1,
            untitled: 1,
            send,
            recv,
            pending: 0,
            loading: vec![],
            reports: Default::default(),
            menu: None,
            dialog: None,
            toast: None,
            commands: None,
            workspace: workspace::Workspace::default(),
            batch: batch::Batch::default(),
            volumes: volumes::Panel::default(),
            packing: None,
            viewer: None,
            gallery: None,
            link: None,
            print: None,
            find: find::Find::default(),
            quitting: false,
            exit: false,
            focus_mode: false,
            full: false,
            cached_title: String::new(),
            pref_dirty: None,
            show_recent: false,
            resume: Default::default(),
            tab_scroll: 0.,
            resize_start: None,
            draft_dir: interactive.then(rabbit_markdown::recovery::root),
            draft_jobs: 0,
        };
        app.start_update_check();
        app.restore_drafts();
        if startup.restarting() {
            startup.restore(&mut app);
        } else if args.is_empty() {
            app.begin_session();
        }
        for path in args {
            app.open(path);
        }
        if offer && app.dialog.is_none() {
            app.dialog = association::prompt(app.prefs.default_editor_prompt_seen);
        }
        app
    }
    fn tab(&self) -> &Tab {
        &self.tabs[self.active]
    }
    fn tab_mut(&mut self) -> &mut Tab {
        &mut self.tabs[self.active]
    }
    fn notice(&mut self, text: impl Into<String>) {
        self.toast = Some(Notice {
            text: text.into(),
            until: Instant::now() + Duration::from_millis(3600),
        });
        self.ctx.request_repaint_after(Duration::from_millis(3610));
    }
    fn error(&mut self, msg: impl Into<String>) {
        self.dialog = Some(Dialog::Error(msg.into()));
        self.quitting = false;
    }
    fn persist(&mut self) {
        self.pref_dirty = Some(Instant::now());
        self.ctx.request_repaint_after(Duration::from_millis(900));
    }
    fn add_tab(&mut self, mut tab: Tab) {
        self.serial += 1;
        tab.id = self.serial;
        if self.tabs.len() == 1
            && !tab.is_blank()
            && (self.tab().is_blank() || self.tab().demo && !self.tab().edit.dirty() && tab.demo)
            && !self.tab().saving
        {
            self.tabs.clear();
        }
        self.tabs.push(tab);
        self.switch(self.tabs.len() - 1);
    }
    fn switch(&mut self, index: usize) {
        if index >= self.tabs.len() {
            return;
        }
        if let Some(tab) = self.tabs.get_mut(self.active) {
            tab.outline_drag = None;
            self.prefs.capture(tab);
            if self.active != index {
                self.viewer = None;
                tab.view.release_rows();
                if let Some(split) = &mut tab.split {
                    split.release_rows();
                }
            }
        }
        self.active = index;
        self.show_recent = false;
        self.menu = None;
        self.find.dismiss();
        self.tab_mut().view.invalidate();
        if self.tab().edit.indexed_full {
            self.finish_fragment();
        }
        self.ctx.request_repaint();
    }
    fn loads_images(&self) -> bool {
        self.tab().remote_images.unwrap_or(self.prefs.remote_images)
    }
    fn sync_image_loading(&mut self) {
        self.media
            .configure_remote(self.loads_images(), self.tab().id);
    }
    fn frame(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        if self.exit {
            ctx.send_viewport_cmd(ViewportCommand::Close);
            return;
        }
        self.sync_image_loading();
        self.media.update(&ctx);
        self.poll();
        #[cfg(target_os = "macos")]
        if self.input_target().editor_shortcuts()
            || matches!(self.dialog, Some(Dialog::DefaultEditor(_)))
        {
            for path in association::finder_documents(&ctx) {
                if matches!(self.dialog, Some(Dialog::DefaultEditor(_))) {
                    self.dialog = None;
                }
                self.open(path);
                ctx.send_viewport_cmd(ViewportCommand::Focus);
            }
        }
        self.protect_drafts();
        self.check_external();
        if self.dialog.is_none() && !self.tab().bad_file_reported && !self.tab().edit.buf.writable()
        {
            self.tab_mut().bad_file_reported = true;
            self.error(if self.tab().edit.buf.bad_encoding() {
                "文档含有无效的 UTF-8 或二进制数据，已切换为只读。可点击底部的编码名称，尝试用 GB18030 重新打开。"
            } else {
                "读取原文件失败，已停止写入以保护文件。"
            });
        }
        if ctx.input(|i| i.viewport().close_requested()) && !self.exit {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            if self.dialog.is_none() {
                self.quit();
            }
        }
        if let Some(start) = self.pref_dirty
            && start.elapsed() >= Duration::from_millis(800)
        {
            if self.interactive {
                self.prefs.capture(&self.tabs[self.active]);
                if let Err(e) = self.prefs.store() {
                    self.notice(format!("设置未能保存到本机。{e}"));
                }
            }
            self.pref_dirty = None;
        }
        if self.input_target().accepts_files() {
            for file in ui.input(|i| i.raw.dropped_files.clone()) {
                let path = file.path().to_path_buf();
                if self.batch.visible {
                    self.batch.add([path]);
                } else if path.is_dir() {
                    self.open_folder(path);
                } else if self.workspace.visible {
                    self.notice("请拖入文稿文件夹，或先关闭搜索面板。");
                } else if files::is_image(&path) {
                    self.insert_picture(path);
                } else {
                    self.open(path);
                }
            }
        }
        self.keyboard(ui);
        let title = format!(
            "{}{}  ·  Rabbit",
            if self.tab().edit.dirty() { "●  " } else { "" },
            self.tab().title
        );
        if self.cached_title != title {
            ctx.send_viewport_cmd(ViewportCommand::Title(title.clone()));
            self.cached_title = title;
        }
        let t = self.prefs.palette();
        let send = self.send.clone();
        self.tab_mut().schedule_index(&ctx, &send);
        let (mut area, cmd) = self.chrome(ui, t);
        if let Some(command) = cmd {
            self.apply(command);
        }
        if self.tab().reading.is_some() {
            self.reading_bar(ui, t, area);
            area.min.y += 40.;
        } else if self.tab().external.is_some() && self.tab().external != self.tab().dismissed {
            if let Some(cmd) = self.external_bar(ui, t, area) {
                self.apply(cmd);
            }
            area.min.y += 44.;
        }
        if self.find.visible {
            let h = self
                .find
                .bar(ui, t, area, &mut self.tabs[self.active], &send);
            area.min.y += h;
        }
        if let Some(msg) = self.find.notice.take() {
            self.notice(msg);
        }
        if self.input_target().editor_shortcuts() && ui.rect_contains_pointer(area) {
            if self.find.visible && ui.input(|i| i.pointer.primary_pressed()) {
                self.find.dismiss();
                self.tab_mut().view.focused = true;
            }
            let factor = ui.input(|i| i.zoom_delta());
            if factor.is_finite() && factor != 1. {
                let value = (self.prefs.zoom as f32 * factor).round().clamp(70., 220.) as u16;
                if value != self.prefs.zoom {
                    self.apply(Cmd::Scale(value));
                }
            }
        }
        let accepting = self.input_target() == Target::Editor;
        self.sync_image_loading();
        let tab = &mut self.tabs[self.active];
        let revision = tab.edit.revision;
        let signals = tab.view.show(
            ui,
            &mut tab.edit,
            &mut self.media,
            tab.split.as_deref_mut(),
            view::Settings {
                area,
                theme: t,
                zoom: self.prefs.zoom as f32 / 100.,
                base: tab.images.resolver(),
                matches: if self.find.visible {
                    &self.find.results.ranges
                } else {
                    &[]
                },
                accepting,
                body_width: self.prefs.body_width,
                line_nums: self.prefs.line_nums,
                slash: self.prefs.slash,
                selection_tools: self.prefs.selection_tools,
            },
        );
        if revision != tab.edit.revision {
            tab.changed();
        }
        for signal in signals {
            self.signal(signal);
        }
        self.overlays(ui, t, area);
        self.media.remote.dispatch(&ctx);
        self.poll_updates();
        if self.pending > 0 || !self.tab().edit.buf.failed() && self.tab().edit.buf.indexed() < 1. {
            ctx.request_repaint_after(Duration::from_millis(110));
        }
        if self.interactive
            && self.input_target().editor_shortcuts()
            && !ui.input(|i| i.raw.hovered_files.is_empty())
        {
            let p = ui.painter().clone();
            p.rect_filled(area.shrink(10.), 12, t.selected);
            p.rect_stroke(
                area.shrink(10.),
                12,
                Stroke::new(1.5, t.accent),
                StrokeKind::Inside,
            );
            p.text(
                area.center(),
                Align2::CENTER_CENTER,
                "松开以打开文档、文件夹或插入图片",
                bold(20.),
                t.accent,
            );
        }
    }
}
impl eframe::App for Rabbit {
    fn ui(&mut self, ui: &mut egui::Ui, _: &mut eframe::Frame) {
        self.frame(ui);
    }
    fn on_exit(&mut self, _: Option<&eframe::glow::Context>) {
        self.finish_session();
        if self.interactive {
            let _ = self.prefs.store();
            self.updates.finish_exit();
        }
    }
}
