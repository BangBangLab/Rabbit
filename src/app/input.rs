//! Input priority is shared by the frame and keyboard adapters. Modal
//! controls consume input before shortcuts, pointer events or file drops.
use super::{Cmd, Menu, OpenMenu, Rabbit, commands::shortcuts, view, viewer};
use eframe::egui::{Context, Event, Key, Ui};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Target {
    Modal,
    Workspace,
    Batch,
    Menu,
    Find,
    Editor,
}
impl Target {
    pub(super) fn editor_shortcuts(self) -> bool {
        matches!(self, Self::Find | Self::Editor)
    }
    pub(super) fn accepts_files(self) -> bool {
        matches!(
            self,
            Self::Workspace | Self::Batch | Self::Find | Self::Editor
        )
    }
}

impl Rabbit {
    pub(super) fn input_target(&self) -> Target {
        if self.overlays.modal(self.volumes.visible).is_some() {
            Target::Modal
        } else if self.workspace.visible {
            Target::Workspace
        } else if self.batch.visible {
            Target::Batch
        } else if self.overlays.menu.is_some() {
            Target::Menu
        } else if self.find.visible {
            Target::Find
        } else {
            Target::Editor
        }
    }
    pub(super) fn keyboard(&mut self, ui: &Ui) {
        let ctx = ui.ctx();
        let events = ui.input(|i| i.events.clone());
        let escape = ui.input(|i| i.key_pressed(Key::Escape));
        let target = self.input_target();
        if !target.editor_shortcuts() {
            if target == Target::Menu && escape {
                self.overlays.menu = None;
            }
            return;
        }
        if escape {
            if self.tab_mut().outline_drag.take().is_some() {
                return;
            }
            if self.tab_mut().view.dismiss_quick() {
                return;
            }
            if self.find.visible {
                self.find.dismiss();
                self.tab_mut().view.focused = true;
                return;
            }
            if self.window.full {
                self.apply(Cmd::Full);
                return;
            }
            if self.window.focus_mode {
                self.apply(Cmd::Focus);
                return;
            }
        }
        for ev in &events {
            if let Event::Key {
                key,
                pressed: true,
                modifiers: m,
                repeat: false,
                ..
            } = ev
            {
                let cmd = match *key {
                    Key::W if m.command => Some(Cmd::Close(self.session.active_index())),
                    Key::Tab if m.command => Some(Cmd::Switch(
                        (self.session.active_index()
                            + if m.shift {
                                self.session.tabs().len() - 1
                            } else {
                                1
                            })
                            % self.session.tabs().len(),
                    )),
                    Key::F6 if self.tab().split.is_some() => Some(Cmd::Source),
                    Key::F3 if !self.find.visible => {
                        self.find.repeat(&self.session.current().edit, m.shift);
                        return;
                    }
                    _ => shortcuts::global(*key, *m, self.find.visible),
                };
                if let Some(cmd) = cmd {
                    self.apply(cmd);
                    return;
                }
            }
        }
        if self.find.visible {
            return;
        }
        // Only consult other clipboard formats on an explicit paste event.
        // Process its neighbours in order, even when keystrokes are coalesced
        // into the same egui frame.
        if self.interactive
            && self.prefs.rich_paste
            && events.iter().any(|e| matches!(e, Event::Paste(_)))
        {
            for ev in &events {
                if let Event::Paste(text) = ev
                    && !ui.input(|i| i.modifiers.shift)
                    && self.try_rich_paste(text)
                {
                    continue;
                }
                self.edit_events(ctx, std::slice::from_ref(ev));
            }
        } else {
            self.edit_events(ctx, &events);
        }
    }
    fn edit_events(&mut self, ctx: &Context, events: &[Event]) {
        let auto_pairs = self.prefs.auto_pairs;
        let slash = self.prefs.slash;
        let math_help = self.prefs.math_help;
        let tab = self.tab_mut();
        let prev = tab.edit.revision;
        if !tab.view.focused
            && events.iter().any(|e| {
                matches!(
                    e,
                    Event::Text(_)
                        | Event::Paste(_)
                        | Event::PasteImage(_)
                        | Event::Key { pressed: true, .. }
                )
            })
        {
            tab.view.focused = true;
        }
        let signals = tab
            .view
            .input(ctx, &mut tab.edit, events, auto_pairs, slash, math_help);
        if prev != tab.edit.revision {
            tab.changed();
        }
        for signal in signals {
            self.signal(signal);
        }
    }
    pub(super) fn signal(&mut self, signal: view::Signal) {
        match signal {
            view::Signal::Notice(s) => self.notice(s),
            view::Signal::Zoom(n) => self.zoom(n),
            view::Signal::Context(p) => {
                self.overlays.menu = Some(OpenMenu {
                    kind: Menu::Context,
                    at: p,
                    align_right: false,
                })
            }
            view::Signal::Picture(image) => self.paste_picture(image),
            view::Signal::Link(url) => self.follow_link(&url),
            view::Signal::Style(f) => self.apply(Cmd::Format(f)),
            view::Signal::Language => self.apply(Cmd::Language),
            view::Signal::Contents => self.apply(Cmd::Commands(true)),
            view::Signal::Inspect(key, at) => {
                self.overlays.viewer = Some(viewer::Viewer::new(key, at))
            }
        }
    }
}
