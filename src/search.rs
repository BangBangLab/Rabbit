//! The result list is bounded independently of the replace-all transaction.
//! Searches collect a preview, replacements stream through bounded batches.
use crate::{
    buffer::{Buffer, PAGE},
    edit::{PendingEdits, PreparedEdits},
};
use anyhow::{Result, bail};
use regex::bytes::RegexBuilder;
use std::{io, ops::Range};

pub const RESULT_LIMIT: usize = 100_000;
#[derive(Default, Clone, Debug)]
pub struct Matches {
    pub ranges: Vec<Range<usize>>,
    pub capped: bool,
    captures: Option<Captures>,
}

#[derive(Default, Clone, Debug)]
struct Captures {
    names: Vec<Option<String>>,
    offsets: Vec<Range<usize>>,
}

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct Options {
    pub case_sensitive: bool,
    pub word: bool,
    pub regex: bool,
}

pub fn find(
    buf: &Buffer,
    query: &str,
    case_sensitive: bool,
    cancelled: impl Fn() -> bool,
) -> Result<Matches> {
    find_with(
        buf,
        query,
        Options {
            case_sensitive,
            ..Default::default()
        },
        cancelled,
    )
}

type Flush<'a> = dyn FnMut(&Matches) -> io::Result<bool> + 'a;

impl Matches {
    fn reserve_hit(&mut self, limit: usize, flush: &mut Flush<'_>) -> io::Result<()> {
        if self.ranges.len() >= limit {
            if !flush(self)? {
                self.capped = true;
                return Err(io::ErrorKind::Interrupted.into());
            }
            self.ranges.clear();
            if let Some(groups) = &mut self.captures {
                groups.offsets.clear();
            }
        }
        Ok(())
    }
}

fn literal(
    buf: &Buffer,
    query: &str,
    case_sensitive: bool,
    cancelled: impl Fn() -> bool,
    limit: usize,
    flush: &mut Flush<'_>,
) -> Result<Matches> {
    if query.is_empty() {
        return Ok(Matches::default());
    }
    if query.len() > 16 * 1024 {
        bail!("搜索内容太长，请缩短到 16 KiB 以内。");
    }
    let re = RegexBuilder::new(&regex::escape(query))
        .case_insensitive(!case_sensitive)
        .build()?;
    let max_len = if case_sensitive {
        query.len()
    } else {
        query.chars().count() * 4
    };
    let mut found = Matches::default();
    let mut base = 0;
    let mut window = Vec::with_capacity(PAGE + max_len);
    let mut process = |window: &mut Vec<u8>, last: bool| -> io::Result<()> {
        let end = if last {
            window.len()
        } else {
            window.len().saturating_sub(max_len.saturating_sub(1))
        };
        let mut consume = end;
        for m in re.find_iter(window) {
            if m.start() >= end {
                break;
            }
            found.reserve_hit(limit, flush)?;
            found.ranges.push(base + m.start()..base + m.end());
            consume = consume.max(m.end());
        }
        base += consume;
        window.drain(..consume);
        Ok(())
    };
    let result = buf
        .visit(0..buf.len(), |chunk| {
            if cancelled() {
                return Err(std::io::ErrorKind::Interrupted.into());
            }
            window.extend_from_slice(chunk);
            if window.len() >= PAGE {
                process(&mut window, false)?;
            }
            Ok(())
        })
        .and_then(|()| process(&mut window, true));
    match result {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
        Err(e) => return Err(e.into()),
    }
    Ok(found)
}
/// Literal searches keep the page-spanning path above. Regular expressions
/// operate on complete physical lines, never arbitrary I/O chunks or soft
/// wraps. This keeps memory bounded even when an expression has no width cap.
pub fn find_with(
    buf: &Buffer,
    query: &str,
    options: Options,
    cancelled: impl Fn() -> bool,
) -> Result<Matches> {
    scan(buf, query, options, cancelled, RESULT_LIMIT, &mut |_| {
        Ok(false)
    })
}

fn scan(
    buf: &Buffer,
    query: &str,
    options: Options,
    cancelled: impl Fn() -> bool,
    limit: usize,
    flush: &mut Flush<'_>,
) -> Result<Matches> {
    if !options.regex && !options.word {
        return literal(buf, query, options.case_sensitive, cancelled, limit, flush);
    }
    if query.is_empty() {
        return Ok(Matches::default());
    }
    anyhow::ensure!(
        query.len() <= 16 * 1024,
        "搜索内容太长，请缩短到 16 KiB 以内。"
    );
    let pattern = if options.regex {
        query.to_owned()
    } else {
        regex::escape(query)
    };
    let pattern = if options.word {
        format!(r"\b(?:{pattern})\b")
    } else {
        pattern
    };
    let re = regex::RegexBuilder::new(&pattern)
        .case_insensitive(!options.case_sensitive)
        .size_limit(4 * 1024 * 1024)
        .build()
        .map_err(|e| {
            let msg = e.to_string();
            anyhow::anyhow!(
                "正则表达式无效，{}",
                msg.lines().last().unwrap_or("请检查语法")
            )
        })?;
    anyhow::ensure!(re.captures_len() <= 65, "分组过多，请减少到 64 个以内。");
    let mut out = Matches {
        captures: options.regex.then(|| Captures {
            names: re.capture_names().map(|s| s.map(str::to_owned)).collect(),
            offsets: vec![],
        }),
        ..Default::default()
    };
    let limit = limit.min(1_000_000 / re.captures_len());
    let mut more = |bytes: &[u8], base: usize| -> std::io::Result<()> {
        let bytes = bytes.strip_suffix(b"\r").unwrap_or(bytes);
        let line = std::str::from_utf8(bytes)
            .map_err(|_| std::io::Error::other("文本包含无效的 UTF-8。"))?;
        if re.captures_len() == 1 {
            for hit in re.find_iter(line) {
                out.reserve_hit(limit, flush)?;
                out.ranges.push(base + hit.start()..base + hit.end());
            }
        } else {
            for groups in re.captures_iter(line) {
                out.reserve_hit(limit, flush)?;
                let hit = groups.get(0).unwrap();
                out.ranges.push(base + hit.start()..base + hit.end());
                if let Some(ref mut bank) = out.captures {
                    bank.offsets.extend(
                        groups
                            .iter()
                            .skip(1)
                            .map(|m| m.map_or(0..0, |m| base + m.start()..base + m.end())),
                    );
                }
            }
        }
        Ok(())
    };
    let mut base = 0;
    let mut held = Vec::new();
    let result = buf
        .visit(0..buf.len(), |chunk| {
            if cancelled() {
                return Err(std::io::ErrorKind::Interrupted.into());
            }
            let mut from = 0;
            for end in memchr::memchr_iter(b'\n', chunk) {
                let part = &chunk[from..end];
                let length = held.len() + part.len() + 1;
                if held.is_empty() {
                    more(part, base)?;
                } else {
                    held.extend_from_slice(part);
                    more(&held, base)?;
                    held.clear();
                }
                base += length;
                from = end + 1;
            }
            held.extend_from_slice(&chunk[from..]);
            if held.len() > 32 * 1024 * 1024 {
                return Err(std::io::Error::other(
                    "当前文档含有超过 32 MiB 的单行，请切换为普通查找。",
                ));
            }
            Ok(())
        })
        .and_then(|()| more(&held, base));
    if let Err(e) = result
        && e.kind() != std::io::ErrorKind::Interrupted
    {
        return Err(e.into());
    }
    Ok(out)
}

#[derive(Debug)]
enum Part {
    Text(String),
    Group(usize),
}
impl Captures {
    fn parse(&self, template: &str, newline: &str) -> Result<Vec<Part>> {
        let mut parts = vec![];
        let mut held = String::new();
        let mut chars = template.chars().peekable();
        while let Some(c) = chars.next() {
            if c == '\\' {
                match chars.peek() {
                    Some('n') => held.push_str(newline),
                    Some('t') => held.push('\t'),
                    Some('\\') => held.push('\\'),
                    _ => {
                        held.push(c);
                        continue;
                    }
                }
                chars.next();
            } else if c == '$' {
                if chars.peek() == Some(&'$') {
                    held.push('$');
                    chars.next();
                    continue;
                }
                let braced = chars.peek() == Some(&'{');
                if braced {
                    chars.next();
                }
                let mut id = String::new();
                while chars
                    .peek()
                    .is_some_and(|c| *c == '_' || c.is_ascii_alphanumeric())
                {
                    id.push(chars.next().unwrap());
                }
                if braced {
                    anyhow::ensure!(chars.next() == Some('}'), "分组名称缺少右花括号。");
                }
                if id.is_empty() && !braced {
                    held.push('$');
                    continue;
                }
                let index = id
                    .parse::<usize>()
                    .ok()
                    .filter(|i| *i < self.names.len())
                    .or_else(|| {
                        self.names
                            .iter()
                            .position(|name| name.as_deref() == Some(id.as_str()))
                    })
                    .ok_or_else(|| {
                        anyhow::anyhow!("找不到分组 ${id}。如需输入美元符号，请写 $$。")
                    })?;
                if !held.is_empty() {
                    parts.push(Part::Text(std::mem::take(&mut held)));
                }
                parts.push(Part::Group(index));
            } else {
                held.push(c);
            }
        }
        if !held.is_empty() {
            parts.push(Part::Text(held));
        }
        Ok(parts)
    }
}

impl Matches {
    pub fn replacements(
        &self,
        buf: &Buffer,
        which: Range<usize>,
        template: &str,
        newline: &str,
    ) -> Result<Vec<String>> {
        anyhow::ensure!(which.end <= self.ranges.len(), "查找结果已更新，请重试。");
        const LIMIT: usize = 64 * 1024 * 1024;
        anyhow::ensure!(template.len() <= 1024 * 1024, "替换文字不能超过 1 MiB。");
        let Some(groups) = &self.captures else {
            anyhow::ensure!(
                which.len().saturating_mul(template.len()) <= LIMIT,
                "一次最多替换为 64 MiB 文字。"
            );
            return Ok(vec![template.to_owned(); which.len()]);
        };
        let parts = groups.parse(template, newline)?;
        anyhow::ensure!(
            parts.len().saturating_mul(which.len()) <= 2_000_000,
            "替换表达式过长，请缩小范围。"
        );
        let mut bytes = 0usize;
        let mut values = Vec::with_capacity(which.len());
        for i in which {
            let mut value = String::new();
            for piece in &parts {
                match piece {
                    Part::Text(s) => {
                        bytes = bytes.saturating_add(s.len());
                        value.push_str(s);
                    }
                    Part::Group(n) => {
                        let r = if *n == 0 {
                            &self.ranges[i]
                        } else {
                            &groups.offsets[i * (groups.names.len() - 1) + n - 1]
                        };
                        bytes = bytes.saturating_add(r.len());
                        anyhow::ensure!(bytes <= LIMIT, "一次最多替换为 64 MiB 文字。");
                        value.push_str(&buf.text(r.clone()));
                    }
                }
                anyhow::ensure!(bytes <= LIMIT, "一次最多替换为 64 MiB 文字。");
            }
            values.push(value);
        }
        Ok(values)
    }
}
/// Search and build a complete, cancellable replacement transaction. The
/// preview cap never truncates a replace-all, even with many capture groups.
pub struct ReplaceAll<'a> {
    pub query: &'a str,
    pub options: Options,
    pub template: &'a str,
    pub newline: &'a str,
}

impl ReplaceAll<'_> {
    pub fn prepare(
        &self,
        mut batch: PendingEdits,
        cancelled: impl Fn() -> bool,
    ) -> Result<PreparedEdits> {
        let original = batch.original().clone();
        anyhow::ensure!(original.writable(), "此文档只读，不能替换。");
        anyhow::ensure!(
            self.template.len() <= 1024 * 1024,
            "替换文字不能超过 1 MiB。"
        );
        let mut accept = |matches: &Matches| -> io::Result<bool> {
            if cancelled() {
                return Err(io::Error::other("已取消替换。"));
            }
            if matches.ranges.is_empty() {
                return Ok(true);
            }
            if !self.options.regex {
                for range in &matches.ranges {
                    if self.query.contains(['\r', '\n']) {
                        batch.push(range, self.template)?;
                    } else {
                        batch.push_match(range, self.template)?;
                    }
                }
            } else {
                let values = matches
                    .replacements(
                        &original,
                        0..matches.ranges.len(),
                        self.template,
                        self.newline,
                    )
                    .map_err(io::Error::other)?;
                for (range, value) in matches.ranges.iter().zip(values) {
                    batch.push_match(range, &value)?;
                }
            }
            Ok(true)
        };
        let last = scan(
            &original,
            self.query,
            self.options,
            &cancelled,
            4096,
            &mut accept,
        )?;
        accept(&last)?;
        anyhow::ensure!(!cancelled(), "已取消替换。");
        Ok(batch.finish()?)
    }
}
