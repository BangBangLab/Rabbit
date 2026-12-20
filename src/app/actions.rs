//! The single command dispatch point shared by menus, the command palette,
//! keyboard shortcuts and signals from the document viewport.
use super::{
    Dialog, Menu, OpenMenu, Rabbit, Tab, commands, gallery, links, theme::ColorTheme, view,
};
use eframe::egui::{Pos2, ViewportCommand};
use rabbit_markdown::{
    convert::Format as Export,
    edit::{Format, LineCommand, TableAction},
    storage::Encoding,
};
use std::path::PathBuf;

#[derive(Clone, Debug)]
pub(super) enum Cmd {
    New,
    Open,
    OpenAs(Encoding),
    ReopenAs(Encoding),
    SaveAsEncoding(Encoding),
    PdfImport,
    Reports,
    Workspace(bool),
    Folder,
    Load(PathBuf),
    Save,
    SaveAs,
    Export(Export),
    Close(usize),
    Switch(usize),
    Quit,
    Source,
    Single(bool),
    Split,
    Format(Format),
    Undo,
    Redo,
    Cut,
    Copy,
    CopyFormatted,
    Paste,
    PastePlain,
    RichPaste,
    RemoteImages,
    RemoteDocument,
    SelectAll,
    InsertImage,
    Table(TableAction),
    Sidebar,
    Toolbar,
    BodyWidth,
    Colors,
    LineNumbers,
    Dark,
    Focus,
    Full,
    Zoom(i8),
    Scale(u16),
    Guide,
    DefaultEditor,
    Updates,
    Help,
    Find(bool),
    Goto,
    Jump(usize),
    ClearRecent,
    RecordRecent,
    Positions,
    ReopenSession,
    ReopenClosed,
    Refresh,
    Recovery,
    StartupGuide,
    Reload,
    Compare,
    Keep,
    Menu(Menu, Pos2, bool),
    Commands(bool),
    Language,
    SetLanguage(u64, u64, String),
    History(bool),
    Fold,
    MoveChapter(bool),
    ChapterDepth(bool),
    DropChapter(usize, usize, bool),
    AllSections(bool),
    ExportExcerpt(Export),
    Batch,
    Volumes,
    Bundle,
    Lines(LineCommand),
    AutoPairs,
    QuickInsert,
    MathHelp,
    SelectionTools,
    Gallery(gallery::Kind),
}

impl Rabbit {
    pub(super) fn set_colors(&mut self, theme: ColorTheme, dark: bool) {
        if self.prefs.color_theme == theme && self.prefs.dark == dark {
            return;
        }
        self.prefs.color_theme = theme;
        self.prefs.dark = dark;
        self.prefs.palette().apply(&self.ctx);
        self.persist();
        self.ctx.request_repaint();
    }

    pub(super) fn zoom(&mut self, steps: i8) {
        self.prefs.zoom = if steps == 0 {
            100
        } else {
            (self.prefs.zoom as i16 + steps as i16 * 10).clamp(70, 220) as u16
        };
        self.persist();
    }
    pub(super) fn apply(&mut self, cmd: Cmd) {
        let old_tab = self.tab().id;
        let old = self.tab().edit.revision;
        let ctx = self.ctx.clone();
        self.menu = None;
        self.tab_mut().view.dismiss_quick();
        match cmd {
            Cmd::Menu(kind, at, r) => {
                self.menu = Some(OpenMenu {
                    kind,
                    at,
                    align_right: r,
                })
            }
            Cmd::Commands(heading) => {
                self.find.dismiss();
                self.commands = Some(commands::Commands::new(heading));
            }
            Cmd::Language => {
                self.find.dismiss();
                self.commands = Some(commands::Commands::code(
                    self.tab().id,
                    self.tab().edit.revision,
                ));
            }
            Cmd::SetLanguage(id, revision, tag) => {
                let tab = self.tab_mut();
                if id != tab.id || revision != tab.edit.revision {
                    self.notice("文稿已经改变，请重新选择代码语言。");
                } else if let Err(error) = tab.edit.set_code_language(&tag) {
                    self.notice(error);
                } else {
                    tab.view.focused = true;
                    tab.view.caret_changed();
                }
            }
            Cmd::Gallery(kind) => {
                self.find.dismiss();
                match gallery::Gallery::open(kind, self.tab()) {
                    Ok(dialog) => self.gallery = Some(dialog),
                    Err(e) => self.notice(e),
                }
            }
            Cmd::New => {
                let mut tab = Tab::blank(self.untitled);
                while self.tabs.iter().any(|open| open.title == tab.title) {
                    self.untitled += 1;
                    tab = Tab::blank(self.untitled);
                }
                self.untitled += 1;
                self.add_tab(tab);
            }
            Cmd::Open => self.pick(),
            Cmd::OpenAs(enc) => self.pick_encoding(enc),
            Cmd::ReopenAs(enc) => self.reload_as(Some(enc)),
            Cmd::SaveAsEncoding(enc) => self.save_encoded(true, false, Some(enc)),
            Cmd::PdfImport => self.pick_pdf(),
            Cmd::Reports => self.dialog = Some(Dialog::Reports),
            Cmd::Workspace(content) => self.workspace_search(content),
            Cmd::Folder => {
                if self.interactive
                    && let Some(path) = rfd::FileDialog::new()
                        .set_title("打开文稿文件夹")
                        .pick_folder()
                {
                    self.open_folder(path);
                }
            }
            Cmd::Load(p) => self.open(p),
            Cmd::Save => self.save(false, false),
            Cmd::SaveAs => self.save(true, false),
            Cmd::Export(format) => self.export(format, false),
            Cmd::ExportExcerpt(format) => self.export(format, true),
            Cmd::Volumes => self.open_volumes(None),
            Cmd::Bundle => self.open_bundle(),
            Cmd::Lines(line) => {
                let tab = self.tab_mut();
                if let Err(e) = tab.edit.lines(line) {
                    self.notice(e);
                } else {
                    tab.view.caret_changed();
                }
            }
            Cmd::MoveChapter(down) => {
                let edit = &mut self.tab_mut().edit;
                let head = edit.sel.head;
                if let Some(target) = edit.adjacent_section(head, down) {
                    if let Err(e) = edit.move_section(head, target, down) {
                        self.notice(e);
                    }
                } else {
                    self.notice(if down {
                        "下方没有同级章节。"
                    } else {
                        "上方没有同级章节。"
                    });
                }
            }
            Cmd::ChapterDepth(deeper) => {
                let edit = &mut self.tab_mut().edit;
                if let Err(error) = edit.change_section_depth(edit.sel.head, deeper) {
                    self.notice(error);
                }
            }
            Cmd::DropChapter(from, target, after) => {
                let tab = self.tab_mut();
                match tab.edit.move_section(from, target, after) {
                    Err(e) => self.notice(e),
                    Ok(new) => {
                        tab.edit.mov(new, false);
                        tab.view.jump(new);
                    }
                }
            }
            Cmd::MathHelp => {
                self.prefs.math_help = !self.prefs.math_help;
                self.persist();
            }
            Cmd::QuickInsert => {
                self.prefs.slash = !self.prefs.slash;
                self.persist();
            }
            Cmd::SelectionTools => {
                self.prefs.selection_tools = !self.prefs.selection_tools;
                self.persist();
            }
            Cmd::AutoPairs => {
                self.prefs.auto_pairs = !self.prefs.auto_pairs;
                if !self.prefs.auto_pairs {
                    for t in &mut self.tabs {
                        t.edit.forget_pairs();
                    }
                }
                self.persist();
            }
            Cmd::Batch => {
                self.find.dismiss();
                self.batch.visible = true;
            }
            Cmd::Switch(i) => self.switch(i),
            Cmd::Close(i) => self.close(i),
            Cmd::Quit => self.quit(),
            Cmd::Source => {
                let tab = self.tab_mut();
                tab.edit.clear_visual_selection();
                if let Some(split) = &mut tab.split {
                    split.swap(&mut tab.view, true);
                } else {
                    tab.view.toggle();
                }
            }
            Cmd::Single(source) => {
                let tab = self.tab_mut();
                if tab.view.source != source {
                    tab.edit.clear_visual_selection();
                    if let Some(split) = &mut tab.split {
                        split.swap(&mut tab.view, true);
                    } else {
                        tab.view.toggle();
                    }
                }
                tab.split = None;
                tab.view.keep_visible(&tab.edit);
            }
            Cmd::Split => {
                let tab = self.tab_mut();
                tab.view.keep_visible(&tab.edit);
                if tab.split.take().is_none() {
                    tab.split = Some(Box::new(view::Split::new(&tab.view)));
                }
            }
            Cmd::Format(Format::Link) => {
                self.find.dismiss();
                match links::Panel::new(self.tab()) {
                    Ok(panel) => self.link = Some(panel),
                    Err(error) => self.notice(error),
                }
            }
            Cmd::Format(f) => {
                if self.tab().edit.sel.range().len() > 16 * 1024 * 1024 {
                    self.notice("请将选择范围缩小到 16 MiB 以内。");
                } else {
                    let tab = self.tab_mut();
                    let visible = tab.edit.visual_selection();
                    tab.edit.format(f);
                    if !tab.view.source
                        && visible.is_some()
                        && !tab.edit.sel.empty()
                        && matches!(
                            f,
                            Format::Bold
                                | Format::Italic
                                | Format::Underline
                                | Format::Strike
                                | Format::Highlight
                                | Format::InlineCode
                        )
                    {
                        tab.edit.finish_visual_selection(None);
                    }
                    tab.view.caret_changed();
                }
            }
            Cmd::Undo => self.tab_mut().edit.undo(),
            Cmd::Table(action) => {
                if let Err(e) = self.tab_mut().edit.table_action(action) {
                    self.notice(e);
                }
            }
            Cmd::Redo => self.tab_mut().edit.redo(),
            Cmd::SelectAll => {
                let tab = self.tab_mut();
                tab.edit.select_all();
                tab.view.focused = true;
            }
            Cmd::Cut | Cmd::Copy => {
                let cut = matches!(cmd, Cmd::Cut);
                if let Some(view::Signal::Notice(msg)) =
                    view::View::copy(&mut self.tab_mut().edit, &ctx, cut)
                {
                    self.notice(msg);
                }
            }
            Cmd::Paste => {
                self.tab_mut().view.focused = true;
                ctx.send_viewport_cmd(ViewportCommand::RequestPaste);
            }
            Cmd::PastePlain => self.paste_plain(),
            Cmd::CopyFormatted => self.copy_formatted(),
            Cmd::RemoteImages => {
                self.prefs.remote_images = !self.prefs.remote_images;
                for tab in &mut self.tabs {
                    tab.remote_images = None;
                }
                self.sync_image_loading();
                self.persist();
                self.notice(if self.prefs.remote_images {
                    "仅加载可见的远程图片，图片网站会收到网络请求。"
                } else {
                    "已停止自动加载，远程图片缓存已清空。"
                });
            }
            Cmd::RemoteDocument => {
                let enabled = !self.loads_images();
                self.tab_mut().remote_images =
                    (enabled != self.prefs.remote_images).then_some(enabled);
                self.sync_image_loading();
                self.notice(if enabled {
                    "这份文稿会按需加载可见图片，关闭文稿后恢复默认设置。"
                } else {
                    "已暂停这份文稿的远程图片，图片缓存已清空。"
                });
            }
            Cmd::RichPaste => {
                self.prefs.rich_paste = !self.prefs.rich_paste;
                self.persist();
            }
            Cmd::InsertImage => self.pick_picture(),
            Cmd::Sidebar => {
                self.prefs.sidebar = !self.prefs.sidebar;
                self.persist();
            }
            Cmd::Toolbar => {
                self.prefs.toolbar = !self.prefs.toolbar;
                self.persist();
            }
            Cmd::BodyWidth => {
                self.menu = Some(OpenMenu {
                    kind: Menu::BodyWidth,
                    at: ctx.content_rect().right_bottom() - eframe::egui::vec2(136., 5.),
                    align_right: true,
                });
            }
            Cmd::LineNumbers => {
                self.prefs.line_nums = !self.prefs.line_nums;
                self.persist();
            }
            Cmd::Focus => self.focus_mode = !self.focus_mode,
            Cmd::Full => {
                self.full = !self.full;
                ctx.send_viewport_cmd(ViewportCommand::Fullscreen(self.full));
            }
            Cmd::Colors => {
                self.menu = Some(OpenMenu {
                    kind: Menu::Colors,
                    align_right: false,
                    at: Pos2::ZERO,
                });
            }
            Cmd::Dark => self.set_colors(self.prefs.color_theme, !self.prefs.dark),
            Cmd::Zoom(step) => self.zoom(step),
            Cmd::Scale(amount) => {
                self.prefs.zoom = amount;
                self.persist();
            }
            Cmd::Guide => {
                if let Some(i) = self.tabs.iter().position(|t| t.demo) {
                    self.switch(i);
                } else {
                    self.add_tab(Tab::guide());
                }
            }
            Cmd::DefaultEditor => self.dialog = Some(Dialog::DefaultEditor(true)),
            Cmd::Updates => self.dialog = Some(Dialog::Updates),
            Cmd::Help => self.dialog = Some(Dialog::Help),
            Cmd::Find(replace) => {
                let active = self.active;
                self.find.open(&self.tabs[active].edit, replace, false);
            }
            Cmd::Goto => {
                let active = self.active;
                self.find.open(&self.tabs[active].edit, false, true);
            }
            Cmd::Jump(at) => {
                let tab = self.tab_mut();
                tab.view.navigate(&mut tab.edit, at);
            }
            Cmd::History(forward) => {
                self.find.dismiss();
                if !self.travel(forward) {
                    self.notice(if forward {
                        "已经是最新位置"
                    } else {
                        "没有更早的跳转位置"
                    });
                }
            }
            Cmd::Fold | Cmd::AllSections(_) => {
                let tab = self.tab_mut();
                if tab.view.source && !matches!(cmd, Cmd::AllSections(false)) {
                    if let Some(split) = &mut tab.split {
                        split.swap(&mut tab.view, true);
                    } else {
                        tab.view.toggle();
                    }
                }
                let ok = match cmd {
                    Cmd::AllSections(true) => tab.edit.fold_sections() > 0,
                    Cmd::AllSections(false) => {
                        tab.edit.navigation.unfold_all();
                        true
                    }
                    _ => tab.edit.toggle_section(tab.edit.sel.head),
                };
                tab.view.reveal = false;
                tab.view.invalidate();
                if !ok {
                    self.notice("请将光标放在包含正文的 Markdown 章节内。");
                }
            }
            Cmd::ClearRecent => {
                self.forget_history();
                self.notice("已清空最近文件、阅读位置和上次打开的文稿记录");
            }
            Cmd::RecordRecent => {
                self.prefs.history.record = !self.prefs.history.record;
                if self.prefs.history.record {
                    self.notice("将记录此后打开和保存的文件");
                    self.persist();
                } else {
                    self.forget_history();
                    self.notice("已停止记录并清空最近文件、阅读位置和上次的文稿列表");
                }
            }
            Cmd::Positions | Cmd::ReopenSession if !self.prefs.history.record => {
                self.notice("请先在偏好设置中开启「记录最近的文件」");
            }
            Cmd::Positions => {
                let h = &mut self.prefs.history;
                h.positions = !h.positions;
                if h.positions {
                    self.notice("将记住最近文稿的阅读位置、光标和分栏");
                } else {
                    self.prefs.sanitize_history();
                    self.notice("已清除位置记录，下次打开将从文首开始");
                }
                self.persist();
            }
            Cmd::ReopenSession => {
                let h = &mut self.prefs.history;
                h.reopen = !h.reopen;
                if h.reopen {
                    self.notice("下次启动时，将重新打开最多 8 份最近的 Markdown 和文本文件");
                } else {
                    self.prefs.sanitize_history();
                    self.notice("已关闭启动时重开文稿");
                }
                self.persist();
            }
            Cmd::ReopenClosed => self.reopen_closed(),
            Cmd::Compare => self.compare(),
            Cmd::Reload => {
                if self.tab().edit.dirty() {
                    self.dialog = Some(Dialog::Reload(self.tab().id));
                } else {
                    self.reload();
                }
            }
            Cmd::Keep => self.tab_mut().dismissed = self.tab().external,
            Cmd::Recovery => {
                self.prefs.recovery = !self.prefs.recovery;
                self.persist();
                if self.prefs.recovery {
                    self.notice("编辑停顿后，会在本机暂存恢复记录");
                } else {
                    self.notice("已暂停自动暂存。请记得手动保存。");
                }
            }
            Cmd::StartupGuide => {
                self.prefs.guide = !self.prefs.guide;
                self.persist();
            }
            Cmd::Refresh => {
                self.media.clear();
                self.tab_mut().view.invalidate();
                self.notice("已刷新图片与公式");
            }
        }
        if self.tab().id == old_tab && self.tab().edit.revision != old {
            let tab = self.tab_mut();
            tab.changed();
            tab.view.caret_changed();
        }
        ctx.request_repaint();
    }
}
