//! Decisions and navigation have no window or worker dependencies. The
//! document being reviewed is immutable until the full result is accepted.
use super::{Arc, Choice, Comparison, Review};
use rabbit_markdown::storage::Opened;
pub(super) const MANUAL_LIMIT: usize = 64 * 1024;

impl Review {
    pub(super) fn new(diff: Comparison, disk: Opened) -> Self {
        let choices = diff.suggestions();
        let active = choices
            .iter()
            .position(|v| *v == Choice::Undecided)
            .unwrap_or(0);
        Self {
            diff: Arc::new(diff),
            stamp: disk.stamp,
            encoding: disk.encoding,
            newline: disk.newline,
            manual: vec![None; choices.len()],
            focus_manual: false,
            choices,
            active,
            scroll_to_item: true,
            page: 0,
            confirm_cancel: false,
        }
    }

    pub(super) fn decisions(&self) -> Vec<Choice> {
        let mut choices = self.choices.clone();
        for c in &mut choices {
            if let Choice::Manual(text) = c {
                *text = text.replace("\r\n", "\n").replace('\n', self.newline);
            }
        }
        choices
    }
    pub(super) fn select(&mut self, i: usize) {
        self.active = i;
        self.page = 0;
        self.scroll_to_item = true;
    }
    pub(super) fn step(&mut self, previous: bool) {
        let len = self.choices.len();
        if len != 0 {
            self.select((self.active + if previous { len - 1 } else { 1 }) % len);
        }
    }
    pub(super) fn next_pending(&mut self) {
        let n = self.choices.len();
        if let Some(i) = (1..=n)
            .map(|d| (self.active + d) % n)
            .find(|&i| self.choices[i] == Choice::Undecided)
        {
            self.select(i);
        }
    }
    pub(super) fn select_choice(&mut self, new: Choice) {
        let i = self.active;
        if let Choice::Manual(old) = &self.choices[i] {
            self.manual[i] = Some(old.clone());
        }
        self.choices[i] = new;
    }
    pub(super) fn edit(&mut self) {
        let i = self.active;
        let c = &self.diff.changes()[i];
        if c.local.len() + c.disk.len() > MANUAL_LIMIT
            || matches!(self.choices[i], Choice::Manual(_))
        {
            return;
        }
        let text = self.manual[i].take().unwrap_or_else(|| {
            let choice = if matches!(self.choices[i], Choice::Undecided) {
                &Choice::Local
            } else {
                &self.choices[i]
            };
            self.diff
                .resolved(i, choice, self.newline)
                .unwrap_or_default()
                .replace("\r\n", "\n")
        });
        self.select_choice(Choice::Manual(text));
        self.focus_manual = true;
    }

    pub(super) fn has_manual(&self) -> bool {
        self.choices.iter().any(|c| matches!(c, Choice::Manual(_)))
            || self.manual.iter().any(Option::is_some)
    }
}
