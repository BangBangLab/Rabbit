//! Short-lived panels can be suspended by a standard dialog. Persistent
//! operations such as batch conversion own their own lifetime and progress.
use super::{Dialog, Notice, OpenMenu, commands, gallery, links, print, viewer};

#[derive(Default)]
pub(super) struct Overlays {
    pub(super) menu: Option<OpenMenu>,
    pub(super) dialog: Option<Dialog>,
    pub(super) toast: Option<Notice>,
    pub(super) commands: Option<commands::Commands>,
    pub(super) viewer: Option<viewer::Viewer>,
    pub(super) gallery: Option<gallery::Gallery>,
    pub(super) link: Option<links::Panel>,
    pub(super) print: Option<print::Print>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Modal {
    Dialog,
    Print,
    Link,
    Gallery,
    Viewer,
    Volumes,
    Commands,
}

impl Overlays {
    /// The frontmost panel owns both keyboard input and modal drawing.
    pub(super) fn modal(&self, volumes_visible: bool) -> Option<Modal> {
        if self.dialog.is_some() {
            Some(Modal::Dialog)
        } else if self.print.is_some() {
            Some(Modal::Print)
        } else if self.link.is_some() {
            Some(Modal::Link)
        } else if self.gallery.is_some() {
            Some(Modal::Gallery)
        } else if self.viewer.is_some() {
            Some(Modal::Viewer)
        } else if volumes_visible {
            Some(Modal::Volumes)
        } else if self.commands.is_some() {
            Some(Modal::Commands)
        } else {
            None
        }
    }
}
