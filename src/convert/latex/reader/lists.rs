//! Track list numbering and the indentation of continuation lines.
use crate::convert::latex::arg;
use anyhow::Result;
use std::fmt::Write as _;

#[derive(Default)]
pub(super) struct Items {
    pub counter: u64,
    items: String,
    prefix: usize,
}

impl Items {
    fn close(&mut self, out: &mut String) {
        let mut lines = out.trim().lines();
        if let Some(first) = lines.next() {
            if !self.items.is_empty() {
                self.items.push('\n');
            }
            self.items.push_str(first.trim_end());
            for line in lines {
                self.items.push('\n');
                if !line.trim().is_empty() {
                    self.items.extend(std::iter::repeat_n(' ', self.prefix));
                    self.items.push_str(line.trim_end());
                }
            }
        }
        out.clear();
    }

    pub(super) fn start(
        &mut self,
        out: &mut String,
        list: Option<bool>,
        optional: Option<&str>,
    ) -> Result<()> {
        if list.is_some() {
            self.close(out);
        }
        self.counter = self.counter.saturating_add(1);
        if list.is_none() && !out.trim().is_empty() && !out.ends_with('\n') {
            out.push('\n');
        }
        self.prefix = if list == Some(true) && optional.is_none() {
            self.counter.to_string().len() + 2
        } else {
            2
        };
        match optional {
            Some(r"$\boxtimes$") => out.push_str("- [x] "),
            Some(r"$\square$") => out.push_str("- [ ] "),
            Some(label) => write!(out, "- **{label}** ")?,
            _ if list == Some(true) => write!(out, "{}. ", self.counter)?,
            _ => out.push_str("- "),
        }
        Ok(())
    }

    pub(super) fn finish(mut self, out: &mut String) -> String {
        self.close(out);
        self.items
    }
}

pub(super) fn label_definition(s: &str) -> Option<&str> {
    let label = s.trim_start().strip_prefix(r"\label")?;
    let key = [
        "enumiv", "enumiii", "enumii", "enumi", "itemiv", "itemiii", "itemii", "itemi",
    ]
    .into_iter()
    .find(|key| label.starts_with(key))?;
    let mut tail = &label[key.len()..];
    arg(&mut tail)?;
    Some(tail)
}
