//! Editor actions that also affect selection, focus, and desktop panels.
use crate::app::{Rabbit, commands::Commands, gallery, links, view};
use eframe::egui::ViewportCommand;
use rabbit_markdown::edit::{Format, LineCommand, TableAction};

impl Rabbit {
    pub(super) fn choose_language(&mut self) {
        self.find.dismiss();
        self.overlays.commands = Some(Commands::code(self.tab().id, self.tab().edit.revision));
    }

    pub(super) fn set_language(&mut self, id: u64, revision: u64, tag: &str) {
        let tab = self.tab_mut();
        if id != tab.id || revision != tab.edit.revision {
            self.notice("文稿已经改变，请重新选择代码语言。");
        } else if let Err(error) = tab.edit.set_code_language(tag) {
            self.notice(error);
        } else {
            tab.view.focused = true;
            tab.view.caret_changed();
        }
    }

    pub(super) fn open_gallery(&mut self, kind: gallery::Kind) {
        self.find.dismiss();
        match gallery::Gallery::open(kind, self.tab()) {
            Ok(dialog) => self.overlays.gallery = Some(dialog),
            Err(e) => self.notice(e),
        }
    }

    pub(super) fn edit_lines(&mut self, line: LineCommand) {
        let tab = self.tab_mut();
        if let Err(e) = tab.edit.lines(line) {
            self.notice(e);
        } else {
            tab.view.caret_changed();
        }
    }

    pub(super) fn move_chapter(&mut self, down: bool) {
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

    pub(super) fn change_depth(&mut self, deeper: bool) {
        let edit = &mut self.tab_mut().edit;
        if let Err(error) = edit.change_section_depth(edit.sel.head, deeper) {
            self.notice(error);
        }
    }

    pub(super) fn drop_chapter(&mut self, from: usize, target: usize, after: bool) {
        let tab = self.tab_mut();
        match tab.edit.move_section(from, target, after) {
            Err(e) => self.notice(e),
            Ok(new) => {
                tab.edit.mov(new, false);
                tab.view.jump(new);
            }
        }
    }

    pub(super) fn edit_link(&mut self) {
        self.find.dismiss();
        match links::Panel::new(self.tab()) {
            Ok(panel) => self.overlays.link = Some(panel),
            Err(error) => self.notice(error),
        }
    }

    pub(super) fn apply_format(&mut self, format: Format) {
        let tab = self.tab_mut();
        if let Err(message) = tab.view.apply_format(&mut tab.edit, format) {
            self.notice(message);
        }
    }

    pub(super) fn edit_table(&mut self, action: TableAction) {
        if let Err(e) = self.tab_mut().edit.table_action(action) {
            self.notice(e);
        }
    }

    pub(super) fn select_all(&mut self) {
        let tab = self.tab_mut();
        tab.edit.select_all();
        tab.view.focused = true;
    }

    pub(super) fn copy_selection(&mut self, cut: bool) {
        let ctx = self.ctx.clone();
        if let Some(view::Signal::Notice(msg)) =
            view::View::copy(&mut self.tab_mut().edit, &ctx, cut)
        {
            self.notice(msg);
        }
    }

    pub(super) fn request_paste(&mut self) {
        self.tab_mut().view.focused = true;
        self.ctx.send_viewport_cmd(ViewportCommand::RequestPaste);
    }

    pub(super) fn fold_section(&mut self, all: Option<bool>) {
        let tab = self.tab_mut();
        if all != Some(false) {
            tab.show_rendered();
        }
        let ok = match all {
            Some(true) => tab.edit.fold_sections() > 0,
            Some(false) => {
                tab.edit.navigation.unfold_all();
                true
            }
            None => tab.edit.toggle_section(tab.edit.sel.head),
        };
        tab.view.reveal = false;
        tab.view.invalidate();
        if !ok {
            self.notice("请将光标放在包含正文的 Markdown 章节内。");
        }
    }
}
