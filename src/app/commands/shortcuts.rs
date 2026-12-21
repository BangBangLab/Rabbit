//! Display and dispatch use the same shortcut bindings. Matches are ordered so
//! specific chords win over their less specific variants.
use super::catalog::*;
use crate::app::Cmd;
use eframe::egui::{Key, Modifiers};
use rabbit_markdown::edit::{Format, LineCommand};

const CTRL: Modifiers = Modifiers::COMMAND;
const CTRL_SHIFT: Modifiers = CTRL.plus(Modifiers::SHIFT);
const CTRL_ALT: Modifiers = CTRL.plus(Modifiers::ALT);
const ALT: Modifiers = Modifiers::ALT;
const ALT_SHIFT: Modifiers = ALT.plus(Modifiers::SHIFT);

type Binding = (Key, Modifiers, &'static Cmd, &'static str);

static GLOBAL: &[Binding] = &[
    (Key::ArrowLeft, ALT_SHIFT, &PROMOTE.cmd, "Alt + Shift + ←"),
    (Key::ArrowRight, ALT_SHIFT, &DEMOTE.cmd, "Alt + Shift + →"),
    (Key::ArrowLeft, ALT, &BACK.cmd, "Alt + ←"),
    (Key::ArrowRight, ALT, &FORWARD.cmd, "Alt + →"),
    (Key::ArrowUp, ALT_SHIFT, &CHAPTER_UP.cmd, "Alt + Shift + ↑"),
    (
        Key::ArrowDown,
        ALT_SHIFT,
        &CHAPTER_DOWN.cmd,
        "Alt + Shift + ↓",
    ),
    (Key::ArrowUp, ALT, &LINE_UP.cmd, "Alt + ↑"),
    (Key::ArrowDown, ALT, &LINE_DOWN.cmd, "Alt + ↓"),
    (Key::OpenBracket, CTRL_SHIFT, &FOLD.cmd, "Ctrl + Shift + ["),
    (
        Key::CloseBracket,
        CTRL_SHIFT,
        &EXPAND_ALL.cmd,
        "Ctrl + Shift + ]",
    ),
    (Key::N, CTRL, &NEW.cmd, "Ctrl + N"),
    (Key::V, CTRL_SHIFT, &PASTE_PLAIN.cmd, "Ctrl + Shift + V"),
    (Key::C, CTRL_SHIFT, &COPY_FORMATTED.cmd, "Ctrl + Shift + C"),
    (Key::D, CTRL_ALT, &COMPARE.cmd, "Ctrl + Alt + D"),
    (Key::D, CTRL, &DUPLICATE_LINE.cmd, "Ctrl + D"),
    (Key::L, CTRL_SHIFT, &LANGUAGE.cmd, "Ctrl + Shift + L"),
    (Key::L, CTRL, &SELECT_LINE.cmd, "Ctrl + L"),
    (Key::P, CTRL_ALT, &PDF_IMPORT.cmd, "Ctrl + Alt + P"),
    (
        Key::P,
        CTRL_SHIFT,
        &Cmd::Commands(false),
        "Ctrl + Shift + P",
    ),
    (
        Key::F,
        CTRL_SHIFT,
        &WORKSPACE_SEARCH.cmd,
        "Ctrl + Shift + F",
    ),
    (Key::E, CTRL_SHIFT, &QUICK_OPEN.cmd, "Ctrl + Shift + E"),
    (Key::O, CTRL_SHIFT, &HEADINGS.cmd, "Ctrl + Shift + O"),
    (Key::O, CTRL, &OPEN.cmd, "Ctrl + O"),
    (Key::S, CTRL_SHIFT, &SAVE_AS.cmd, "Ctrl + Shift + S"),
    (Key::S, CTRL, &SAVE.cmd, "Ctrl + S"),
    (Key::T, CTRL_SHIFT, &REOPEN_CLOSED.cmd, "Ctrl + Shift + T"),
    (Key::Q, CTRL, &Cmd::Quit, "Ctrl + Q"),
    (Key::F, CTRL, &FIND.cmd, "Ctrl + F"),
    (Key::H, CTRL, &REPLACE.cmd, "Ctrl + H"),
    (Key::K, CTRL, &LINK.cmd, "Ctrl + K"),
    (Key::I, CTRL_SHIFT, &EQUATION.cmd, "Ctrl + Shift + I"),
    (Key::G, CTRL_SHIFT, &DIAGRAM.cmd, "Ctrl + Shift + G"),
    (Key::G, CTRL, &GOTO.cmd, "Ctrl + G"),
    (Key::P, CTRL, &PDF.cmd, "Ctrl + P"),
    (Key::Slash, CTRL_SHIFT, &SPLIT.cmd, "Ctrl + Shift + /"),
    (Key::Slash, CTRL, &SOURCE.cmd, "Ctrl + /"),
    (Key::Backslash, CTRL, &SIDEBAR.cmd, "Ctrl + \\"),
    (Key::F1, Modifiers::NONE, &HELP.cmd, "F1"),
    (Key::F8, Modifiers::NONE, &FOCUS.cmd, "F8"),
    (Key::F11, Modifiers::NONE, &FULL.cmd, "F11"),
    (Key::F5, Modifiers::NONE, &REFRESH.cmd, "F5"),
];

// These operate in event order inside the focused pane, after IME handling.
static FORMATTING: &[Binding] = &[
    (Key::B, CTRL, &BOLD.cmd, "Ctrl + B"),
    (Key::I, CTRL, &ITALIC.cmd, "Ctrl + I"),
    (Key::U, CTRL, &UNDERLINE.cmd, "Ctrl + U"),
    (
        Key::K,
        CTRL_SHIFT,
        &Cmd::Format(Format::Image),
        "Ctrl + Shift + K",
    ),
    (Key::D, CTRL_SHIFT, &STRIKE.cmd, "Ctrl + Shift + D"),
    (Key::E, CTRL, &INLINE_CODE.cmd, "Ctrl + E"),
    (Key::M, CTRL_SHIFT, &MATH.cmd, "Ctrl + Shift + M"),
    (Key::M, CTRL, &INLINE_MATH.cmd, "Ctrl + M"),
    (
        Key::Enter,
        CTRL_SHIFT,
        &PAGE_BREAK.cmd,
        "Ctrl + Shift + Enter",
    ),
    (
        Key::Num1,
        CTRL,
        &Cmd::Format(Format::Heading(1)),
        "Ctrl + 1",
    ),
    (
        Key::Num2,
        CTRL,
        &Cmd::Format(Format::Heading(2)),
        "Ctrl + 2",
    ),
    (
        Key::Num3,
        CTRL,
        &Cmd::Format(Format::Heading(3)),
        "Ctrl + 3",
    ),
    (
        Key::Num4,
        CTRL,
        &Cmd::Format(Format::Heading(4)),
        "Ctrl + 4",
    ),
    (
        Key::Num5,
        CTRL,
        &Cmd::Format(Format::Heading(5)),
        "Ctrl + 5",
    ),
    (
        Key::Num6,
        CTRL,
        &Cmd::Format(Format::Heading(6)),
        "Ctrl + 6",
    ),
];

pub fn formatting(key: Key, shift: bool) -> Option<Format> {
    // The first Ctrl+K opens the link dialog. A repeated key reaches the view.
    if key == Key::K && !shift {
        return Some(Format::Link);
    }
    FORMATTING
        .iter()
        .find_map(|(bound, modifiers, cmd, _)| match cmd {
            Cmd::Format(format) if *bound == key && (!modifiers.shift || shift) => Some(*format),
            _ => None,
        })
}

pub fn global(key: Key, modifiers: Modifiers, finding: bool) -> Option<Cmd> {
    // Windows may send the shifted symbol instead of the physical punctuation.
    let key = match key {
        Key::Questionmark if modifiers.shift => Key::Slash,
        Key::OpenCurlyBracket => Key::OpenBracket,
        Key::CloseCurlyBracket => Key::CloseBracket,
        key => key,
    };
    GLOBAL.iter().find_map(|(bound, required, cmd, _)| {
        if key != *bound
            || required.shift && !modifiers.shift
            || required.alt && !modifiers.alt
            || required.any() && modifiers.command != required.command
        {
            return None;
        }
        if finding
            && matches!(
                cmd,
                Cmd::Lines(_)
                    | Cmd::MoveChapter(_)
                    | Cmd::ChapterDepth(_)
                    | Cmd::PastePlain
                    | Cmd::CopyFormatted
                    | Cmd::Language
                    | Cmd::Format(_)
            )
        {
            return None;
        }
        if modifiers.shift
            && matches!(
                cmd,
                Cmd::Lines(LineCommand::Duplicate) | Cmd::Format(Format::Link)
            )
        {
            return None;
        }
        Some((*cmd).clone())
    })
}

impl Cmd {
    pub(in crate::app) fn shortcut(&self) -> &'static str {
        match self {
            Self::Close(_) => "Ctrl + W",
            Self::Cut => "Ctrl + X",
            Self::Copy => "Ctrl + C",
            Self::Paste => "Ctrl + V",
            Self::SelectAll => "Ctrl + A",
            Self::Undo => "Ctrl + Z",
            Self::Redo => "Ctrl + Y",
            Self::Zoom(0) => "Ctrl + 0",
            _ => GLOBAL
                .iter()
                .chain(FORMATTING)
                .find_map(|(_, _, cmd, label)| (self == *cmd).then_some(*label))
                .unwrap_or(""),
        }
    }

    pub(in crate::app) fn tip(&self, title: &str) -> String {
        let key = self.shortcut();
        if key.is_empty() {
            title.to_owned()
        } else {
            format!("{title}  {key}")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shortcuts_preserve_shifted_symbols_and_find_field_priority() {
        for key in [Key::Questionmark, Key::Slash] {
            assert_eq!(global(key, CTRL_SHIFT, false), Some(Cmd::Split));
        }
        assert_eq!(
            global(Key::OpenCurlyBracket, CTRL_SHIFT, false),
            Some(Cmd::Fold)
        );
        assert_eq!(global(Key::D, CTRL_SHIFT, false), None);
        assert_eq!(formatting(Key::D, true), Some(Format::Strike));
        assert_eq!(global(Key::D, CTRL_ALT, false), Some(Cmd::Compare));
        assert_eq!(global(Key::L, CTRL_SHIFT, true), None);
        assert_eq!(
            global(Key::ArrowLeft, ALT_SHIFT, true),
            Some(Cmd::History(false))
        );
        assert_eq!(
            global(Key::ArrowLeft, ALT_SHIFT, false),
            Some(Cmd::ChapterDepth(false))
        );
    }

    #[test]
    fn displayed_bindings_resolve_to_their_commands() {
        for (key, modifiers, action, hint) in GLOBAL {
            assert_eq!(global(*key, *modifiers, false).as_ref(), Some(*action));
            assert_eq!(action.shortcut(), *hint);
        }
        for (key, modifiers, action, hint) in FORMATTING {
            assert_eq!(global(*key, *modifiers, false), None);
            assert_eq!(
                formatting(*key, modifiers.shift).map(Cmd::Format).as_ref(),
                Some(*action)
            );
            assert_eq!(action.shortcut(), *hint);
        }
    }
}
