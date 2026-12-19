//! Bounded native workers for independent volumes. The directory is private
//! to this export until all workers have returned. Results must be reported
//! in source order even if an earlier chapter takes longer to typeset.
use super::*;
use crate::convert::pool;

impl Settings {
    pub(super) fn parallelism(&self, count: usize) -> usize {
        if self.format == Format::Markdown || count <= 1 {
            return 1;
        }
        pool::width(count, self.jobs)
    }
}

/// Keep memory-intensive volumes out of the parallel layout path. The
/// estimate uses real source sizes, including inherited definitions. Artwork
/// can expand independently of source length, so serialize it as well.
pub(super) fn heavy(text: &str, format: Format) -> bool {
    let limit = match format {
        Format::Pdf => 384,
        Format::Word => 768,
        _ => 2304,
    };
    text.len() > limit * 1024
        || text.contains("![")
        || text.contains("mermaid")
        || text.contains("<img")
        || memchr::memchr2_iter(b'$', b'\\', text.as_bytes())
            .nth(512)
            .is_some()
}

const MAX_WARNINGS: usize = 60;
#[derive(Default)]
struct Queue {
    next: usize,
    completed: usize,
    failure: Option<anyhow::Error>,
    warnings: Vec<(usize, usize, String)>,
    omitted: usize,
}

impl Queue {
    fn add(&mut self, part: usize, messages: Vec<String>) {
        for (order, mut message) in messages.into_iter().enumerate() {
            message.truncate(message.floor_char_boundary(message.len().min(1024)));
            if let Some(i) = self.warnings.iter().position(|(_, _, m)| *m == message) {
                if self.warnings[i].0 <= part {
                    continue;
                }
                self.warnings.remove(i);
            }
            let at = self
                .warnings
                .partition_point(|(p, n, _)| (*p, *n) < (part, order));
            if at < MAX_WARNINGS {
                self.warnings.insert(at, (part, order, message));
                if self.warnings.len() <= MAX_WARNINGS {
                    continue;
                }
                self.warnings.pop();
            }
            self.omitted += 1;
        }
    }
    fn finish(self, notes: &mut Vec<String>) -> Result<()> {
        if let Some(e) = self.failure {
            return Err(e);
        }
        for (i, _, warning) in self.warnings {
            notes.push(format!("第 {} 卷　{warning}", i + 1));
        }
        if self.omitted != 0 {
            notes.push(format!("其余 {} 条提示已省略。", self.omitted));
        }
        Ok(())
    }
}

pub(super) fn run(
    total: usize,
    workers: usize,
    progress: &Progress,
    notes: &mut Vec<String>,
    write: impl Fn(usize) -> Result<Vec<String>> + Sync,
) -> Result<()> {
    let queue = Mutex::new(Queue::default());
    progress.set(Stage::Writing(1, total))?;
    let work = || -> Result<()> {
        loop {
            let i = {
                let mut q = queue.lock().unwrap_or_else(|e| e.into_inner());
                if q.next == total || q.failure.is_some() {
                    break;
                }
                progress.check()?;
                q.next += 1;
                q.next - 1
            };
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| write(i)))
                .unwrap_or_else(|_| Err(anyhow::anyhow!("第 {} 卷排版异常。", i + 1)));
            let mut q = queue.lock().unwrap_or_else(|e| e.into_inner());
            match result {
                Ok(warnings) => {
                    q.add(i, warnings);
                    q.completed += 1;
                    progress.set(Stage::Writing((q.completed + 1).min(total), total))?;
                }
                Err(e) => {
                    q.failure.get_or_insert(e);
                    break;
                }
            }
        }
        Ok(())
    };
    pool::run(workers, work)?;
    queue
        .into_inner()
        .unwrap_or_else(|e| e.into_inner())
        .finish(notes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn warnings_keep_first_occurrence_even_if_last_part_finishes_first() {
        let mut queue = Queue::default();
        for chapter in (0..90).rev() {
            queue.add(chapter, vec![format!("警告 {chapter}"), "重复".into()]);
        }
        let mut notes = vec![];
        queue.finish(&mut notes).unwrap();
        assert_eq!(notes.len(), MAX_WARNINGS + 1);
        assert_eq!(notes[0], "第 1 卷　警告 0");
        assert_eq!(notes[1], "第 1 卷　重复");
        assert_eq!(notes[59], "第 59 卷　警告 58");
    }

    #[test]
    fn stop_after_a_worker_fails_or_cancellation_is_requested() {
        for fail in [false, true] {
            let progress = Progress::default();
            let mut notes = vec![];
            let result = run(500, 4, &progress, &mut notes, |i| {
                if i == 5 {
                    if fail {
                        anyhow::bail!("测试写入失败");
                    }
                    progress.cancel();
                }
                Ok(vec![])
            });
            let e = result.unwrap_err().to_string();
            assert!(e.contains(if fail { "写入失败" } else { "已取消" }));
            assert!(notes.is_empty());
        }
    }
}
