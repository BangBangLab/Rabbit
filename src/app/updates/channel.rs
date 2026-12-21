//! A Store package uses the same desktop binaries as a portable ZIP. Windows
//! package identity determines who owns updates, independent of user settings.
use super::{Dialog, Rabbit, Updates};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Channel {
    Direct,
    Store,
}

#[cfg(windows)]
use rabbit_windows::has_package_identity;

#[cfg(not(windows))]
fn has_package_identity() -> bool {
    false
}

impl Default for Channel {
    fn default() -> Self {
        if has_package_identity() {
            Self::Store
        } else {
            Self::Direct
        }
    }
}

impl Updates {
    pub(in crate::app) fn store_managed(&self) -> bool {
        self.channel == Channel::Store
    }
}

impl Rabbit {
    pub(in crate::app) fn open_updates(&mut self) {
        if !self.updates.store_managed() {
            self.overlays.dialog = Some(Dialog::Updates);
        }
        #[cfg(windows)]
        if self.updates.store_managed()
            && self.interactive
            && crate::app::association::open_windows_page("ms-windows-store://downloadsandupdates")
                .is_err()
        {
            self.notice(tr!("请打开 Microsoft Store，在库中检查更新。"));
        }
    }
}
