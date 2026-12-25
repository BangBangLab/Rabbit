//! Application shell. Views emit commands and signals, the platform input
//! adapter routes events, and only the active tab owns the editor selection.
#[macro_use]
mod i18n;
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
mod overlays;
mod preferences;
mod print;
mod remote;
#[cfg(test)]
mod render_tests;
mod reports;
mod resume;
mod review;
mod session;
mod settings;
mod theme;
pub(crate) mod updates;
mod view;
mod viewer;
mod volumes;
mod width;
mod window;
mod workspace;

use actions::Cmd;
use eframe::egui::{self, *};
use input::Target;
use jobs::Jobs;
use model::Tab;
use overlays::Overlays;
use preferences::Preferences;
use session::Session;
use std::{
    path::PathBuf,
    time::{Duration, Instant},
};
use theme::*;
use window::WindowState;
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
    Settings(settings::Page),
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
    session: Session,
    overlays: Overlays,
    window: WindowState,
    jobs: Jobs,
    loading: Vec<files::Loading>,
    reports: reports::Reports,
    workspace: workspace::Workspace,
    batch: batch::Batch,
    volumes: volumes::Panel,
    packing: Option<bundle::Progress>,
    find: find::Find,
    quitting: bool,
    exit: bool,
    pref_dirty: Option<Instant>,
    resume: resume::Runtime,
    draft_dir: Option<PathBuf>,
}
fn logo_options() -> TextureOptions {
    TextureOptions::LINEAR.with_mipmap_mode(Some(TextureFilter::Linear))
}

impl Rabbit {
    pub fn new(cc: &eframe::CreationContext<'_>, startup: updates::Startup) -> Self {
        Self::create(cc.egui_ctx.clone(), true, startup)
    }
    #[cfg(test)]
    fn build(ctx: Context, interactive: bool) -> Self {
        Self::create(ctx, interactive, updates::Startup::default())
    }
    #[cfg(test)]
    fn build_with_prefs(ctx: Context, prefs: Preferences) -> Self {
        Self::create_with_prefs(ctx, false, updates::Startup::default(), prefs)
    }
    fn create(ctx: Context, interactive: bool, startup: updates::Startup) -> Self {
        let prefs = if interactive {
            Preferences::load()
        } else {
            Preferences::default()
        };
        Self::create_with_prefs(ctx, interactive, startup, prefs)
    }
    fn create_with_prefs(
        ctx: Context,
        interactive: bool,
        startup: updates::Startup,
        prefs: Preferences,
    ) -> Self {
        let _language = prefs.language.enter();
        theme::install_fonts(&ctx);
        prefs.palette().apply(&ctx);
        ctx.options_mut(|opt| opt.zoom_with_keyboard = false);
        let logo = ctx.load_texture(
            "Rabbit",
            art::logo_image(prefs.color_theme, prefs.dark),
            logo_options(),
        );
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
        let first =
            if prefs.guide && args.is_empty() && !prefs.has_session() && !startup.restarting() {
                Tab::guide()
            } else {
                Tab::blank(1)
            };
        let workspace = workspace::Workspace::initial(offer && !prefs.has_session(), &prefs.recent);
        let mut app = Self {
            ctx: ctx.clone(),
            prefs,
            interactive,
            logo,
            media: art::ArtCache::new(ctx),
            updates: Default::default(),
            session: Session::new(first),
            overlays: Overlays::default(),
            window: WindowState::default(),
            jobs: Jobs::new(),
            loading: vec![],
            reports: Default::default(),
            workspace,
            batch: batch::Batch::default(),
            volumes: volumes::Panel::default(),
            packing: None,
            find: find::Find::default(),
            quitting: false,
            exit: false,
            pref_dirty: None,
            resume: Default::default(),
            draft_dir: interactive.then(rabbit_markdown::recovery::root),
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
        if offer && app.overlays.dialog.is_none() {
            app.overlays.dialog = association::prompt(app.prefs.default_editor_prompt_seen);
        }
        app
    }
    fn sync_logo(&mut self) {
        self.logo.set(
            art::logo_image(self.prefs.color_theme, self.prefs.dark),
            logo_options(),
        );
    }
    fn tab(&self) -> &Tab {
        self.session.current()
    }
    fn tab_mut(&mut self) -> &mut Tab {
        self.session.current_mut()
    }
    fn file_dialog(&self) -> rfd::FileDialog {
        self.window.file_dialog()
    }
    fn notice(&mut self, text: impl Into<String>) {
        self.overlays.toast = Some(Notice {
            text: text.into(),
            until: Instant::now() + Duration::from_millis(3600),
        });
        self.ctx.request_repaint_after(Duration::from_millis(3610));
    }
    fn error(&mut self, msg: impl Into<String>) {
        self.overlays.dialog = Some(Dialog::Error(msg.into()));
        self.quitting = false;
    }
    fn persist(&mut self) {
        self.pref_dirty = Some(Instant::now());
        self.ctx.request_repaint_after(Duration::from_millis(900));
    }
    fn add_tab(&mut self, tab: Tab) {
        let index = self.session.push(tab);
        self.switch(index);
    }
    fn switch(&mut self, index: usize) {
        if index >= self.session.tabs().len() {
            return;
        }
        if self.session.activate(index, &mut self.prefs) {
            self.overlays.viewer = None;
        }
        self.workspace.visit(self.session.current());
        self.window.show_recent = false;
        self.overlays.menu = None;
        self.find.dismiss();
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
    fn process_window_events(&mut self, ui: &Ui, ctx: &Context, was_modal: bool) {
        #[cfg(target_os = "macos")]
        if self.input_target().editor_shortcuts()
            || matches!(self.overlays.dialog, Some(Dialog::DefaultEditor(_)))
        {
            for path in association::finder_documents(ctx) {
                if matches!(self.overlays.dialog, Some(Dialog::DefaultEditor(_))) {
                    self.overlays.dialog = None;
                }
                self.open(path);
                ctx.send_viewport_cmd(ViewportCommand::Focus);
            }
        }
        self.protect_drafts();
        self.check_external();
        if self.overlays.dialog.is_none()
            && !self.tab().bad_file_reported
            && !self.tab().edit.buf.writable()
        {
            self.tab_mut().bad_file_reported = true;
            self.error(if self.tab().edit.buf.bad_encoding() {
                tr!("文档含有无效的 UTF-8 或二进制数据，已切换为只读。可点击底部的编码名称，尝试用 GB18030 重新打开。")
            } else {
                tr!("读取原文件失败，已停止写入以保护文件。")
            });
        }
        if ctx.input(|i| i.viewport().close_requested()) && !self.exit {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            if self.overlays.dialog.is_none() {
                self.quit();
            }
        }
        if let Some(start) = self.pref_dirty
            && start.elapsed() >= Duration::from_millis(800)
        {
            if self.interactive {
                self.prefs.capture(self.session.current());
                if let Err(e) = self.prefs.store() {
                    self.notice(msg!("设置未能保存到本机。{0}", e));
                }
            }
            self.pref_dirty = None;
        }
        if !was_modal && self.input_target().accepts_files() {
            for file in ui.input(|i| i.raw.dropped_files.clone()) {
                let path = file.path().to_path_buf();
                if self.batch.visible {
                    self.batch.add([path]);
                } else if path.is_dir() {
                    self.open_folder(path);
                } else if self.workspace.visible {
                    self.notice(tr!("请拖入文稿文件夹，或先关闭搜索面板。"));
                } else if files::is_image(&path) {
                    self.insert_picture(path);
                } else {
                    self.open(path);
                }
            }
        }
    }
    fn draw_document(&mut self, ui: &mut Ui, t: Palette, area: Rect) {
        let accepting = self.input_target() == Target::Editor;
        self.sync_image_loading();
        let tab = self.session.current_mut();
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
    }
    fn frame(&mut self, ui: &mut Ui) {
        let _language = self.prefs.language.enter();
        let ctx = ui.ctx().clone();
        if self.exit {
            ctx.send_viewport_cmd(ViewportCommand::Close);
            return;
        }
        self.sync_image_loading();
        self.media.update(&ctx);
        // A background completion can close a preview or replace its tab.
        // Keystrokes sent to that modal must not reach the new document.
        let was_modal = self.input_target() == Target::Modal;
        self.poll();
        self.process_window_events(ui, &ctx, was_modal);
        if !was_modal {
            self.keyboard(ui);
        }
        let tab = self.session.current();
        self.window.update_title(&ctx, &tab.title, tab.edit.dirty());
        let t = self.prefs.palette();
        let send = self.jobs.sender();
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
        // Hide the search controls while a dialog owns keyboard input. Keep
        // the query and any background replacement alive until it completes.
        if self.find.visible && self.overlays.dialog.is_none() {
            let h = self
                .find
                .bar(ui, t, area, self.session.current_mut(), &send);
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
        self.draw_document(ui, t, area);
        self.overlays(ui, t, area);
        self.media.remote.dispatch(&ctx);
        self.poll_updates();
        if !self.jobs.is_idle()
            || !self.tab().edit.buf.failed() && self.tab().edit.buf.indexed() < 1.
        {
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
                tr!("松开以打开文档、文件夹或插入图片"),
                bold(20.),
                t.accent,
            );
        }
    }
}
// Raw window handles borrowed from `eframe::Frame` must not outlive `App::ui`.
struct DialogParentGuard<'a>(&'a mut Rabbit);
impl Drop for DialogParentGuard<'_> {
    fn drop(&mut self) {
        self.0.window.clear_dialog_parent();
    }
}

impl eframe::App for Rabbit {
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        self.window.set_dialog_parent(frame);
        let guard = DialogParentGuard(self);
        guard.0.frame(ui);
    }
    fn on_exit(&mut self, _: Option<&eframe::glow::Context>) {
        self.finish_session();
        if self.interactive {
            let _ = self.prefs.store();
            self.updates.finish_exit();
        }
    }
}

#[cfg(test)]
mod dialog_parent_tests {
    use super::*;

    #[test]
    fn dialog_parent_guard_clears_on_return_and_unwind() {
        let mut app = Rabbit::build(Context::default(), false);
        app.window
            .set_dialog_template(rfd::FileDialog::new().set_title("scoped-parent"));
        {
            let guard = DialogParentGuard(&mut app);
            assert!(format!("{:?}", guard.0.file_dialog()).contains("scoped-parent"));
        }
        assert!(!format!("{:?}", app.file_dialog()).contains("scoped-parent"));

        app.window
            .set_dialog_template(rfd::FileDialog::new().set_title("unwind-parent"));
        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let guard = DialogParentGuard(&mut app);
            assert!(format!("{:?}", guard.0.file_dialog()).contains("unwind-parent"));
            panic!("simulated frame panic");
        }));
        assert!(outcome.is_err());
        assert!(!format!("{:?}", app.file_dialog()).contains("unwind-parent"));
    }
}
