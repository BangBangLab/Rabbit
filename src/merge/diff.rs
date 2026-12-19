//! Bounded two-way diff for the common ancestor and each edited document.
//! All offsets are UTF-8 bytes. An anchor is accepted only after an exact
//! comparison at line boundaries, never solely because a hash matches.
use super::{Cancel, check};
use crate::buffer::Buffer;
use anyhow::Result;
use imara_diff::{Algorithm, Diff, InternedInput};
use memchr::{memchr, memchr_iter, memmem, memrchr};
use std::ops::Range;
use unicode_segmentation::UnicodeSegmentation;

const WINDOW: usize = 512 * 1024;
const FINE_BYTES: usize = 16 * 1024 * 1024;
const FINE_LINES: usize = 120_000;
const MAX_CHANGES: usize = 20_000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Edit {
    pub base: Range<usize>,
    pub other: Range<usize>,
}

fn tokens<'a>(
    a: impl Iterator<Item = &'a str>,
    b: impl Iterator<Item = &'a str>,
    left: usize,
    right: usize,
    algorithm: Algorithm,
) -> Vec<Edit> {
    let mut input = InternedInput::<&str>::default();
    input.update_before(a);
    input.update_after(b);
    let offsets = |tokens: &[imara_diff::Token], start: usize| {
        let mut offsets = Vec::with_capacity(tokens.len() + 1);
        let mut pos = start;
        offsets.push(pos);
        for &t in tokens {
            pos += input.interner[t].len();
            offsets.push(pos);
        }
        offsets
    };
    let old = offsets(&input.before, left);
    let new = offsets(&input.after, right);
    let diff = Diff::compute(algorithm, &input);
    diff.hunks()
        .map(|h| Edit {
            base: old[h.before.start as usize]..old[h.before.end as usize],
            other: new[h.after.start as usize]..new[h.after.end as usize],
        })
        .collect()
}

pub(super) fn characters(a: &str, b: &str) -> Vec<Edit> {
    tokens(a.graphemes(true), b.graphemes(true), 0, 0, Algorithm::Myers)
}

// Stop at the last complete line shared by both versions. Keep a partial
// final line with its edit, including changes to the final newline itself.
fn prefix(a: &Buffer, b: &Buffer, e: &Edit, cancel: &Cancel) -> Result<usize> {
    let common = e.base.len().min(e.other.len());
    let mut matched = 0;
    let mut aligned = 0;
    while matched < common {
        check(cancel)?;
        let n = WINDOW.min(common - matched);
        let x = e.base.start + matched;
        let y = e.other.start + matched;
        let aa = a.try_bytes(x..x + n)?;
        let bb = b.try_bytes(y..y + n)?;
        let count = if aa == bb {
            n
        } else {
            aa.iter().zip(&bb).take_while(|(l, r)| l == r).count()
        };
        if let Some(i) = memrchr(b'\n', &aa[..count]) {
            aligned = matched + i + 1;
        }
        if count != n {
            return Ok(aligned);
        }
        matched += n;
    }
    Ok(if e.base.len() == e.other.len() {
        matched
    } else {
        aligned
    })
}

fn suffix(a: &Buffer, b: &Buffer, e: &Edit, cancel: &Cancel) -> Result<usize> {
    let common = e.base.len().min(e.other.len());
    let mut matched = 0;
    let mut aligned = 0;
    while matched < common {
        check(cancel)?;
        let n = WINDOW.min(common - matched);
        let x = e.base.end - matched;
        let y = e.other.end - matched;
        let aa = a.try_bytes(x - n..x)?;
        let bb = b.try_bytes(y - n..y)?;
        let count = if aa == bb {
            n
        } else {
            aa.iter()
                .rev()
                .zip(bb.iter().rev())
                .take_while(|(l, r)| l == r)
                .count()
        };
        if let Some(i) = memchr(b'\n', &aa[n - count..]) {
            aligned = matched + count - i - 1;
        }
        if count != n {
            return Ok(aligned);
        }
        matched += n;
    }
    let boundary = |buf: &Buffer, r: &Range<usize>| {
        r.len() == matched || buf.byte(r.end - matched - 1) == Some(b'\n')
    };
    Ok(if boundary(a, &e.base) && boundary(b, &e.other) {
        matched
    } else {
        aligned
    })
}

pub(super) fn equal(a: &Buffer, b: &Buffer, e: &Edit, cancel: &Cancel) -> Result<bool> {
    Ok(e.base.len() == e.other.len() && prefix(a, b, e, cancel)? == e.base.len())
}

fn trim(a: &Buffer, b: &Buffer, e: &mut Edit, cancel: &Cancel) -> Result<()> {
    let n = prefix(a, b, e, cancel)?;
    e.base.start += n;
    e.other.start += n;
    let n = suffix(a, b, e, cancel)?;
    e.base.end -= n;
    e.other.end -= n;
    Ok(())
}

/// Find an unchanged block of complete lines near the middle. Repeated
/// passages are common in generated Markdown. Prefer an exact displacement
/// from one end, then the nearest candidate to that displacement.
fn anchor(a: &Buffer, b: &Buffer, e: &Edit, cancel: &Cancel) -> Result<Option<Edit>> {
    let size = e.base.len().min(e.other.len());
    if size < 8192 {
        return Ok(None);
    }
    for (num, den) in [(1, 2), (1, 3), (2, 3)] {
        check(cancel)?;
        let from = e.base.start + (e.base.len() / den) * num;
        let bytes = a.try_bytes(from..e.base.end.min(from + 128 * 1024))?;
        let Some(start) = memchr(b'\n', &bytes) else {
            continue;
        };
        let mid = start + 2049;
        if bytes.len() <= mid {
            continue;
        }
        let Some(last) = memchr(b'\n', &bytes[mid..]) else {
            continue;
        };
        let block = &bytes[start..=mid + last];
        let x = from + start;
        for predicted in [
            e.other.start + (x - e.base.start).min(e.other.len()),
            e.other
                .end
                .saturating_sub(e.base.end - x)
                .max(e.other.start),
        ] {
            let begin = e.other.start.max(predicted.saturating_sub(WINDOW));
            let end = e.other.end.min(predicted + WINDOW + block.len());
            let target = b.try_bytes(begin..end)?;
            let offset = predicted - begin;
            let found = if target[offset..].starts_with(block) {
                Some(offset)
            } else {
                memmem::find_iter(&target, block).min_by_key(|k| k.abs_diff(offset))
            };
            if let Some(i) = found {
                let y = begin + i;
                return Ok(Some(Edit {
                    base: x + 1..x + block.len(),
                    other: y + 1..y + block.len(),
                }));
            }
        }
    }
    Ok(None)
}

fn fine(a: &Buffer, b: &Buffer, e: &Edit) -> Result<Option<Vec<Edit>>> {
    if e.base.len() + e.other.len() > FINE_BYTES {
        return Ok(None);
    }
    let old = a.try_bytes(e.base.clone())?;
    let new = b.try_bytes(e.other.clone())?;
    let lines = memchr_iter(b'\n', &old).count() + memchr_iter(b'\n', &new).count();
    if lines > FINE_LINES {
        return Ok(None);
    }
    let old = std::str::from_utf8(&old)?;
    let new = std::str::from_utf8(&new)?;
    Ok(Some(tokens(
        old.split_inclusive('\n'),
        new.split_inclusive('\n'),
        e.base.start,
        e.other.start,
        Algorithm::Histogram,
    )))
}

pub(super) fn lines(a: &Buffer, b: &Buffer, cancel: &Cancel) -> Result<(Vec<Edit>, bool)> {
    if a.same(b) {
        return Ok((vec![], false));
    }
    let mut root = Edit {
        base: 0..a.len(),
        other: 0..b.len(),
    };
    trim(a, b, &mut root, cancel)?;
    let mut stack = vec![(root.clone(), true)];
    let mut changes = vec![];
    let mut coarse = false;
    let mut splits = 0usize;
    while let Some((mut e, trimmed)) = stack.pop() {
        check(cancel)?;
        if !trimmed {
            trim(a, b, &mut e, cancel)?;
        }
        if e.base.is_empty() && e.other.is_empty() {
            continue;
        }
        if e.base.is_empty() || e.other.is_empty() {
            changes.push(e);
        } else if let Some(edits) = fine(a, b, &e)? {
            changes.extend(edits);
        } else if splits < 192
            && let Some(mid) = anchor(a, b, &e, cancel)?
        {
            splits += 1;
            stack.push((
                Edit {
                    base: mid.base.end..e.base.end,
                    other: mid.other.end..e.other.end,
                },
                false,
            ));
            stack.push((
                Edit {
                    base: e.base.start..mid.base.start,
                    other: e.other.start..mid.other.start,
                },
                false,
            ));
        } else {
            coarse = true;
            changes.push(e);
        }
        if changes.len() > MAX_CHANGES {
            return Ok((vec![root], true));
        }
    }
    Ok((changes, coarse))
}
