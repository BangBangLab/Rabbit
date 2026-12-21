//! Document lifecycle, file pickers and navigation.
use crate::app::{Dialog, Rabbit, Tab};

impl Rabbit {
    pub(super) fn new_document(&mut self) {
        let mut tab = Tab::blank(self.untitled);
        while self.tabs.iter().any(|open| open.title == tab.title) {
            self.untitled += 1;
            tab = Tab::blank(self.untitled);
        }
        self.untitled += 1;
        self.add_tab(tab);
    }

    pub(super) fn pick_folder(&mut self) {
        if self.interactive
            && let Some(path) = rfd::FileDialog::new()
                .set_title("打开文稿文件夹")
                .pick_folder()
        {
            self.open_folder(path);
        }
    }

    pub(super) fn open_guide(&mut self) {
        if let Some(i) = self.tabs.iter().position(|t| t.demo) {
            self.switch(i);
        } else {
            self.add_tab(Tab::guide());
        }
    }

    pub(super) fn request_reload(&mut self) {
        if self.tab().edit.dirty() {
            self.dialog = Some(Dialog::Reload(self.tab().id));
        } else {
            self.reload();
        }
    }

    pub(super) fn navigate_history(&mut self, forward: bool) {
        self.find.dismiss();
        if !self.travel(forward) {
            self.notice(if forward {
                "已经是最新位置"
            } else {
                "没有更早的跳转位置"
            });
        }
    }
}
