//! Three-way comparison against the editor's last saved snapshot.
//! Comparing and preparing a merge are read-only operations. The caller
//! validates that the document and its on-disk stamp are still current,
//! then commits to the editor in a single undoable step.
mod diff;

use crate::buffer::{Buffer, Builder};
use anyhow::{Result, bail, ensure};
use diff::Edit;
use std::{
    ops::Range,
    sync::atomic::{AtomicBool, Ordering},
};

type Cancel = AtomicBool;
fn check(cancel: &Cancel) -> Result<()> {
    ensure!(!cancel.load(Ordering::Relaxed), "已取消比较");
    Ok(())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Choice {
    Local,
    Disk,
    Both,
    Combined,
    Manual(String),
    Undecided,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Origin {
    Local,
    Disk,
    Compatible,
    Conflict,
}

#[derive(Debug)]
pub struct Change {
    pub base: Range<usize>,
    pub local: Range<usize>,
    pub disk: Range<usize>,
    pub origin: Origin,
    pub combined: Option<String>,
}
impl Change {
    pub fn suggested(&self) -> Choice {
        match self.origin {
            Origin::Local => Choice::Local,
            Origin::Disk => Choice::Disk,
            Origin::Compatible => Choice::Combined,
            Origin::Conflict => Choice::Undecided,
        }
    }
}

pub struct Comparison {
    base: Buffer,
    local: Buffer,
    disk: Buffer,
    changes: Vec<Change>,
    pub coarse: bool,
}

pub struct Prepared {
    pub(crate) base: Buffer,
    pub(crate) original: Buffer,
    pub(crate) result: Buffer,
    pub(crate) saved: Buffer,
    pub(crate) head: usize,
}

#[derive(Debug)]
struct Group {
    base: Range<usize>,
    local: Range<usize>,
    disk: Range<usize>,
    left: bool,
    right: bool,
}

/// Coalesce overlapping edits in ancestor order. Insertions at a line
/// boundary form their own group, before the replacement starting there.
/// Two insertions at the same byte always belong to the same group.
fn groups(local: Vec<Edit>, disk: Vec<Edit>) -> Vec<Group> {
    let mut ordered = local
        .into_iter()
        .map(|e| (e, true))
        .chain(disk.into_iter().map(|e| (e, false)))
        .collect::<Vec<_>>();
    ordered.sort_by_key(|(e, _)| (e.base.start, e.base.end));
    let mut groups = Vec::new();
    let (mut prev, mut left, mut right) = (0, 0, 0);
    let mut iter = ordered.into_iter().peekable();
    while let Some((edit, _)) = iter.peek() {
        let start = edit.base.start;
        let mut end = edit.base.end;
        let mut changed = [false, false];
        let mut removed = [0, 0];
        let mut inserted = [0, 0];
        while let Some((edit, side)) = iter.next_if(|(e, _)| {
            e.base.start < end || (start == end && e.base.start == start && e.base.is_empty())
        }) {
            let i = usize::from(!side);
            changed[i] = true;
            end = end.max(edit.base.end);
            removed[i] += edit.base.len();
            inserted[i] += edit.other.len();
        }
        let begin_left = left + (start - prev);
        let begin_right = right + (start - prev);
        left = begin_left + (end - start - removed[0]) + inserted[0];
        right = begin_right + (end - start - removed[1]) + inserted[1];
        groups.push(Group {
            base: start..end,
            local: begin_left..left,
            disk: begin_right..right,
            left: changed[0],
            right: changed[1],
        });
        prev = end;
    }
    groups
}

fn read(buffer: &Buffer, r: &Range<usize>) -> Result<String> {
    Ok(String::from_utf8(buffer.try_bytes(r.clone())?)?)
}

/// Try an exact grapheme-level merge only on short, non-empty lines.
/// Deliberately leave overlapping edits, ambiguous deletions and competing
/// insertions to the user. Never inject conflict markers into a document.
fn compatible(old: &str, local: &str, disk: &str) -> Option<String> {
    let lines = |s: &str| !s.is_empty() && !s.trim_end_matches(['\r', '\n']).contains('\n');
    if !lines(old) || !lines(local) || !lines(disk) {
        return None;
    }
    let diffs = groups(diff::characters(old, local), diff::characters(old, disk));
    let mut merged = String::new();
    let mut pos = 0;
    let mut previous: Option<&Group> = None;
    for g in &diffs {
        if let Some(p) = previous
            && (p.left != g.left || p.right != g.right)
            && old[p.base.end..g.base.start]
                .chars()
                .all(|ch| ch.is_ascii_alphanumeric() || ch == '_')
        {
            return None;
        }
        merged.push_str(&old[pos..g.base.start]);
        let mine = &local[g.local.clone()];
        let theirs = &disk[g.disk.clone()];
        if g.left && g.right && mine != theirs {
            return None;
        }
        merged.push_str(if g.left { mine } else { theirs });
        pos = g.base.end;
        previous = Some(g);
    }
    merged.push_str(&old[pos..]);
    Some(merged)
}

/// Grapheme-aware emphasis for the visible page of a change.
pub fn highlight_ranges(base: &str, other: &str) -> Vec<Range<usize>> {
    if base == other {
        return vec![];
    }
    if base.len() + other.len() > 32 * 1024 {
        return std::iter::once(0..other.len()).collect();
    }
    diff::characters(base, other)
        .into_iter()
        .filter_map(|e| (!e.other.is_empty()).then_some(e.other))
        .collect()
}

impl Comparison {
    pub fn analyze(
        base: &Buffer,
        local: &Buffer,
        disk: &Buffer,
        cancel: &AtomicBool,
    ) -> Result<Self> {
        check(cancel)?;
        ensure!(
            base.writable() && local.writable() && disk.writable(),
            "无法读取完整文稿，请先检查文件编码。"
        );
        let (mine, coarse_a) = diff::lines(base, local, cancel)?;
        let (theirs, coarse_b) = diff::lines(base, disk, cancel)?;
        let mut changes = vec![];
        let mut budget = 2 * 1024 * 1024;
        for g in groups(mine, theirs) {
            check(cancel)?;
            let mut combined = None;
            let origin = if !g.left {
                Origin::Disk
            } else if !g.right {
                Origin::Local
            } else {
                let pair = Edit {
                    base: g.local.clone(),
                    other: g.disk.clone(),
                };
                if diff::equal(local, disk, &pair, cancel)? {
                    continue;
                }
                let length = g.base.len() + g.local.len() + g.disk.len();
                if length <= 24 * 1024 && length <= budget {
                    budget -= length;
                    combined = compatible(
                        &read(base, &g.base)?,
                        &read(local, &g.local)?,
                        &read(disk, &g.disk)?,
                    );
                }
                if combined.is_some() {
                    Origin::Compatible
                } else {
                    Origin::Conflict
                }
            };
            changes.push(Change {
                base: g.base,
                local: g.local,
                disk: g.disk,
                origin,
                combined,
            });
        }
        check(cancel)?;
        ensure!(
            base.writable() && local.writable() && disk.writable(),
            "文稿读取异常，请核对编码后重新比较。"
        );
        Ok(Self {
            base: base.clone(),
            local: local.clone(),
            disk: disk.clone(),
            changes,
            coarse: coarse_a || coarse_b,
        })
    }
    pub fn changes(&self) -> &[Change] {
        &self.changes
    }
    pub fn base(&self) -> &Buffer {
        &self.base
    }
    pub fn local(&self) -> &Buffer {
        &self.local
    }
    pub fn disk(&self) -> &Buffer {
        &self.disk
    }
    pub fn suggestions(&self) -> Vec<Choice> {
        self.changes.iter().map(Change::suggested).collect()
    }

    pub fn resolved(&self, index: usize, choice: &Choice, newline: &str) -> Result<String> {
        let Some(c) = self.changes.get(index) else {
            bail!("无法定位更改")
        };
        match choice {
            Choice::Local => read(&self.local, &c.local),
            Choice::Disk => read(&self.disk, &c.disk),
            Choice::Manual(text) => Ok(text.clone()),
            Choice::Combined => c
                .combined
                .clone()
                .ok_or_else(|| anyhow::anyhow!("此处需要手动选择。")),
            Choice::Undecided => bail!("请先选择如何处理每一处冲突。"),
            Choice::Both => {
                let mut s = read(&self.local, &c.local)?;
                // Preserve a blank paragraph separator when both variants
                // replace the same standalone Markdown paragraph.
                let blank_after = matches!(self.local.byte(c.local.end), Some(b'\r' | b'\n'));
                if !s.is_empty() && !c.disk.is_empty() && (!s.ends_with('\n') || blank_after) {
                    s.push_str(newline);
                }
                s.push_str(&read(&self.disk, &c.disk)?);
                Ok(s)
            }
        }
    }

    /// Base the result on the *new disk file*. Its unchanged spans can
    /// remain paged and can also be referenced by the next recovery draft.
    pub fn prepare(
        &self,
        choices: &[Choice],
        head: usize,
        newline: &str,
        cancel: &AtomicBool,
    ) -> Result<Prepared> {
        check(cancel)?;
        ensure!(
            choices.len() == self.changes.len(),
            "选择与更改数量不匹配。"
        );
        ensure!(matches!(newline, "\n" | "\r\n"), "换行格式无效。");
        ensure!(
            self.base.writable() && self.local.writable() && self.disk.writable(),
            "文稿读取异常，已停止合并。"
        );
        let mut saved = self.disk.clone();
        let mut mapped = head;
        let mut shift = 0isize;
        let mut mapped_inside = false;
        let result = if choices.iter().all(|c| *c == Choice::Local) {
            if choices.is_empty() {
                saved = self.local.clone()
            }
            self.local.clone()
        } else {
            let all_disk = choices.iter().all(|c| *c == Choice::Disk);
            let mut builder = Builder::new(&self.disk);
            for (i, (change, choice)) in self.changes.iter().zip(choices).enumerate() {
                check(cancel)?;
                let limit = 64 * 1024 * 1024;
                let n = if *choice == Choice::Disk {
                    change.disk.len()
                } else {
                    let size = match choice {
                        Choice::Local => change.local.len(),
                        Choice::Both => change.local.len() + change.disk.len() + newline.len(),
                        Choice::Manual(text) => text.len(),
                        _ => 0,
                    };
                    ensure!(
                        size <= limit,
                        "单处保留的修改超过 64 MiB，请整篇选用一侧或先另存为副本。"
                    );
                    let text = self.resolved(i, choice, newline)?;
                    ensure!(!text.contains('\0'), "合并内容含有空字符，请检查输入。");
                    builder.push(&change.disk, &text)?;
                    text.len()
                };
                if !mapped_inside {
                    if head >= change.local.end {
                        shift += n as isize - change.local.len() as isize;
                        mapped = head.saturating_add_signed(shift);
                    } else if head >= change.local.start {
                        mapped = change.local.start.saturating_add_signed(shift)
                            + (head - change.local.start).min(n);
                        mapped_inside = true;
                    }
                }
            }
            if all_disk {
                self.disk.clone()
            } else {
                builder.finish()?
            }
        };
        check(cancel)?;
        Ok(Prepared {
            base: self.base.clone(),
            original: self.local.clone(),
            head: result.floor(mapped),
            saved,
            result,
        })
    }
}
