//! The single command dispatch point shared by menus, the command palette,
//! keyboard shortcuts and signals from the document viewport.
mod appearance;
mod document;
mod editing;
mod preferences;

use super::{Dialog, Menu, OpenMenu, Rabbit, commands, gallery};
use eframe::egui::Pos2;
use rabbit_markdown::{
    convert::Format as Export,
    edit::{Format, LineCommand, TableAction},
    storage::Encoding,
};
use std::path::PathBuf;

#[derive(Clone, Debug, PartialEq)]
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
    Settings,
    UiLanguage(super::i18n::Language),
    AutoUpdates,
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
    pub(super) fn apply(&mut self, cmd: Cmd) {
        let old_tab = self.tab().id;
        let old_revision = self.tab().edit.revision;
        self.overlays.menu = None;
        self.tab_mut().view.dismiss_quick();
        match cmd {
            Cmd::Menu(kind, at, align_right) => {
                self.overlays.menu = Some(OpenMenu {
                    kind,
                    at,
                    align_right,
                })
            }
            Cmd::Commands(heading) => {
                self.find.dismiss();
                self.overlays.commands = Some(commands::Commands::new(heading));
            }
            Cmd::Language => self.choose_language(),
            Cmd::SetLanguage(id, revision, tag) => self.set_language(id, revision, &tag),
            Cmd::Gallery(kind) => self.open_gallery(kind),
            Cmd::New => self.new_document(),
            Cmd::Open => self.pick(),
            Cmd::OpenAs(enc) => self.pick_encoding(enc),
            Cmd::ReopenAs(enc) => self.reload_as(Some(enc)),
            Cmd::SaveAsEncoding(enc) => self.save_encoded(true, false, Some(enc)),
            Cmd::PdfImport => self.pick_pdf(),
            Cmd::Reports => self.overlays.dialog = Some(Dialog::Reports),
            Cmd::Workspace(content) => self.workspace_search(content),
            Cmd::Folder => self.pick_folder(),
            Cmd::Load(path) => self.open(path),
            Cmd::Save => self.save(false, false),
            Cmd::SaveAs => self.save(true, false),
            Cmd::Export(format) => self.export(format, false),
            Cmd::ExportExcerpt(format) => self.export(format, true),
            Cmd::Volumes => self.open_volumes(None),
            Cmd::Bundle => self.open_bundle(),
            Cmd::Batch => {
                self.find.dismiss();
                self.batch.visible = true;
            }
            Cmd::Switch(i) => self.switch(i),
            Cmd::Close(i) => self.close(i),
            Cmd::Quit => self.quit(),
            Cmd::ReopenClosed => self.reopen_closed(),
            Cmd::Compare => self.compare(),
            Cmd::Reload => self.request_reload(),
            Cmd::Keep => self.tab_mut().dismissed = self.tab().external,
            Cmd::Source => self.tab_mut().toggle_source(),
            Cmd::Single(source) => self.tab_mut().single_view(source),
            Cmd::Split => self.tab_mut().toggle_split(),
            Cmd::Lines(line) => self.edit_lines(line),
            Cmd::MoveChapter(down) => self.move_chapter(down),
            Cmd::ChapterDepth(deeper) => self.change_depth(deeper),
            Cmd::DropChapter(from, target, after) => self.drop_chapter(from, target, after),
            Cmd::Format(Format::Link) => self.edit_link(),
            Cmd::Format(format) => self.apply_format(format),
            Cmd::Table(action) => self.edit_table(action),
            Cmd::Undo => self.tab_mut().edit.undo(),
            Cmd::Redo => self.tab_mut().edit.redo(),
            Cmd::SelectAll => self.select_all(),
            Cmd::Cut => self.copy_selection(true),
            Cmd::Copy => self.copy_selection(false),
            Cmd::Paste => self.request_paste(),
            Cmd::PastePlain => self.paste_plain(),
            Cmd::CopyFormatted => self.copy_formatted(),
            Cmd::InsertImage => self.pick_picture(),
            Cmd::MathHelp => self.toggle_setting(|p| &mut p.math_help),
            Cmd::QuickInsert => self.toggle_setting(|p| &mut p.slash),
            Cmd::SelectionTools => self.toggle_setting(|p| &mut p.selection_tools),
            Cmd::RichPaste => self.toggle_setting(|p| &mut p.rich_paste),
            Cmd::Sidebar => self.toggle_setting(|p| &mut p.sidebar),
            Cmd::Toolbar => self.toggle_setting(|p| &mut p.toolbar),
            Cmd::LineNumbers => self.toggle_setting(|p| &mut p.line_nums),
            Cmd::StartupGuide => self.toggle_setting(|p| &mut p.guide),
            Cmd::AutoPairs => self.toggle_pairs(),
            Cmd::RemoteImages => self.toggle_remote_images(),
            Cmd::RemoteDocument => self.toggle_document_images(),
            Cmd::Recovery => self.toggle_recovery(),
            Cmd::ClearRecent => self.clear_recent(),
            Cmd::RecordRecent => self.toggle_history(),
            Cmd::Positions | Cmd::ReopenSession if !self.prefs.history.record => {
                self.notice(tr!("请先在偏好设置中开启「记录最近的文件」"));
            }
            Cmd::Positions => self.toggle_positions(),
            Cmd::ReopenSession => self.toggle_session(),
            Cmd::BodyWidth => self.open_width_menu(),
            Cmd::Focus => self.window.focus_mode = !self.window.focus_mode,
            Cmd::Full => self.toggle_fullscreen(),
            Cmd::Colors => self.open_color_menu(),
            Cmd::Dark => self.set_colors(self.prefs.color_theme, !self.prefs.dark),
            Cmd::Zoom(step) => self.zoom(step),
            Cmd::Scale(amount) => self.set_zoom(amount),
            Cmd::Refresh => self.refresh_media(),
            Cmd::Guide => self.open_guide(),
            Cmd::Settings => {
                self.overlays.dialog = Some(Dialog::Settings(Default::default()));
            }
            Cmd::UiLanguage(language) => self.set_ui_language(language),
            Cmd::AutoUpdates => self.set_auto_updates(!self.prefs.check_updates),
            Cmd::DefaultEditor => self.overlays.dialog = Some(Dialog::DefaultEditor(true)),
            Cmd::Updates => self.overlays.dialog = Some(Dialog::Updates),
            Cmd::Help => self.overlays.dialog = Some(Dialog::Help),
            Cmd::Find(replace) => self.find.open(&self.session.current().edit, replace, false),
            Cmd::Goto => self.find.open(&self.session.current().edit, false, true),
            Cmd::Jump(at) => {
                let tab = self.tab_mut();
                tab.view.navigate(&mut tab.edit, at);
            }
            Cmd::History(forward) => self.navigate_history(forward),
            Cmd::Fold => self.fold_section(None),
            Cmd::AllSections(fold) => self.fold_section(Some(fold)),
        }
        if self.tab().id == old_tab && self.tab().edit.revision != old_revision {
            let tab = self.tab_mut();
            tab.changed();
            tab.view.caret_changed();
        }
        self.ctx.request_repaint();
    }
}
