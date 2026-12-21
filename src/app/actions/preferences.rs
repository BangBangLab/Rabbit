//! Preference changes and their effects on open documents.
use crate::app::{Preferences, Rabbit};

impl Rabbit {
    pub(super) fn toggle_setting(&mut self, flag: fn(&mut Preferences) -> &mut bool) {
        let value = flag(&mut self.prefs);
        *value = !*value;
        self.persist();
    }

    pub(super) fn toggle_pairs(&mut self) {
        self.prefs.auto_pairs = !self.prefs.auto_pairs;
        if !self.prefs.auto_pairs {
            for t in self.session.tabs_mut() {
                t.edit.forget_pairs();
            }
        }
        self.persist();
    }

    pub(super) fn toggle_remote_images(&mut self) {
        self.prefs.remote_images = !self.prefs.remote_images;
        for tab in self.session.tabs_mut() {
            tab.remote_images = None;
        }
        self.sync_image_loading();
        self.persist();
        self.notice(if self.prefs.remote_images {
            tr!("仅加载可见的远程图片，图片网站会收到网络请求。")
        } else {
            tr!("已停止自动加载，远程图片缓存已清空。")
        });
    }

    pub(super) fn toggle_document_images(&mut self) {
        let enabled = !self.loads_images();
        self.tab_mut().remote_images = (enabled != self.prefs.remote_images).then_some(enabled);
        self.sync_image_loading();
        self.notice(if enabled {
            tr!("这份文稿会按需加载可见图片，关闭文稿后恢复默认设置。")
        } else {
            tr!("已暂停这份文稿的远程图片，图片缓存已清空。")
        });
    }

    pub(super) fn clear_recent(&mut self) {
        self.forget_history();
        self.notice(tr!("已清空最近文件、阅读位置和上次打开的文稿记录"));
    }

    pub(super) fn toggle_history(&mut self) {
        self.prefs.history.record = !self.prefs.history.record;
        if self.prefs.history.record {
            self.notice(tr!("将记录此后打开和保存的文件"));
            self.persist();
        } else {
            self.forget_history();
            self.notice(tr!("已停止记录并清空最近文件、阅读位置和上次的文稿列表"));
        }
    }

    pub(super) fn toggle_positions(&mut self) {
        let h = &mut self.prefs.history;
        h.positions = !h.positions;
        if h.positions {
            self.notice(tr!("将记住最近文稿的阅读位置、光标和分栏"));
        } else {
            self.prefs.sanitize_history();
            self.notice(tr!("已清除位置记录，下次打开将从文首开始"));
        }
        self.persist();
    }

    pub(super) fn toggle_session(&mut self) {
        let h = &mut self.prefs.history;
        h.reopen = !h.reopen;
        if h.reopen {
            self.notice(tr!(
                "下次启动时，将重新打开最多 8 份最近的 Markdown 和文本文件"
            ));
        } else {
            self.prefs.sanitize_history();
            self.notice(tr!("已关闭启动时重开文稿"));
        }
        self.persist();
    }

    pub(super) fn toggle_recovery(&mut self) {
        self.prefs.recovery = !self.prefs.recovery;
        self.persist();
        if self.prefs.recovery {
            self.notice(tr!("编辑停顿后，会在本机暂存恢复记录"));
        } else {
            self.notice(tr!("已暂停自动暂存。请记得手动保存。"));
        }
    }
}
