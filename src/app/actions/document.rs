//! Document lifecycle, file pickers and navigation.
use crate::app::{Dialog, Rabbit, Tab};

impl Rabbit {
    pub(super) fn new_document(&mut self) {
        let tab = self.session.blank();
        self.add_tab(tab);
    }

    pub(super) fn pick_folder(&mut self) {
        if self.interactive
            && let Some(path) = self
                .workspace
                .picker(self.file_dialog())
                .set_title(tr!("打开文稿文件夹"))
                .pick_folder()
        {
            self.open_folder(path);
        }
    }

    pub(super) fn open_guide(&mut self) {
        if let Some(i) = self.session.tabs().iter().position(|t| t.demo) {
            self.switch(i);
        } else {
            self.add_tab(Tab::guide());
        }
    }

    pub(super) fn request_reload(&mut self) {
        if self.tab().edit.dirty() {
            self.overlays.dialog = Some(Dialog::Reload(self.tab().id));
        } else {
            self.reload();
        }
    }

    pub(super) fn navigate_history(&mut self, forward: bool) {
        self.find.dismiss();
        if !self.travel(forward) {
            self.notice(if forward {
                tr!("已经是最新位置")
            } else {
                tr!("没有更早的跳转位置")
            });
        }
    }
}
