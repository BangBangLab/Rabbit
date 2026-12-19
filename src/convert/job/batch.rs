//! A group of files is independent, with destinations reserved in advance.
//! Keep progress in source order. A cancelled queue is always a prefix of
//! the original selection and all jobs in that prefix have a final result.
use super::Job;
use crate::convert::{
    Format, ext,
    pdf::{PdfImport, PdfSettings},
    pool,
};
use anyhow::{Result, ensure};
use std::sync::{
    Mutex,
    atomic::{AtomicBool, Ordering},
};

#[derive(Default)]
pub struct BatchOptions {
    /// Zero uses the same automatic choice as volume export.
    pub jobs: usize,
    pub pdf: Option<PdfSettings>,
    pub input: Option<PdfImport>,
}

pub enum BatchEvent<'a> {
    Started(usize),
    Finished(&'a Job, Result<Vec<String>>),
}

struct Window<F> {
    issued: usize,
    emitted: usize,
    pending: Vec<Option<Result<Vec<String>>>>,
    report: F,
}

impl Job {
    /// Never multiply a large archive, an image OCR workload or a potentially
    /// large raster by the full thread count. LaTeX may use a common folder
    /// of sequentially numbered pictures, so keep those names deterministic.
    fn independent(&self) -> bool {
        if self.format == Format::Latex {
            return false;
        }
        let ceiling = match ext(&self.source).as_str() {
            "md" | "markdown" | "mkd" | "mdown" | "txt" | "tex" | "latex" | "html" | "htm" => 2048,
            "pdf" => 1536,
            "docx" | "docm" | "odt" => 512,
            _ => return false,
        };
        self.source
            .metadata()
            .is_ok_and(|m| m.len() <= ceiling * 1024)
    }
}

pub fn run_batch(
    plan: &[Job],
    options: &BatchOptions,
    cancel: &AtomicBool,
    mut report: impl FnMut(BatchEvent<'_>) + Send,
) -> Result<()> {
    ensure!(options.jobs <= 8, "并行任务数应为 0 至 8。");
    if let Some(pdf) = options.pdf {
        ensure!(
            plan.iter().all(|j| j.format == Format::Pdf),
            "纸张和页面选项仅适用于 PDF 输出。"
        );
        pdf.validate()?;
    }
    if options.input.is_some() {
        ensure!(
            plan.iter().any(|j| ext(&j.source) == "pdf"),
            "页码和识别选项仅适用于 PDF 输入。"
        );
    }
    let workers = pool::width(plan.len(), options.jobs);
    let mut start = 0;
    while start < plan.len() && !cancel.load(Ordering::Acquire) {
        // Bound the out-of-order result queue even if the very first file
        // takes much longer than the rest. A heavy job runs by itself.
        let count = if workers == 1 {
            1
        } else {
            plan[start..]
                .iter()
                .take(workers * 8)
                .take_while(|job| job.independent())
                .count()
                .max(1)
        };
        let state = Mutex::new(Window {
            issued: 0,
            emitted: 0,
            pending: (0..count).map(|_| None).collect(),
            report: &mut report,
        });
        pool::run(workers.min(count), || {
            loop {
                let i = {
                    let mut q = state
                        .lock()
                        .map_err(|_| anyhow::anyhow!("批量任务调度异常"))?;
                    if q.issued == count || cancel.load(Ordering::Acquire) {
                        break;
                    }
                    let local = q.issued;
                    q.issued += 1;
                    (q.report)(BatchEvent::Started(start + local));
                    local
                };
                let job = &plan[start + i];
                let result = std::panic::catch_unwind(|| {
                    let input = options.input.as_ref().filter(|_| ext(&job.source) == "pdf");
                    job.run_with_options(&super::Scope::All, options.pdf, input)
                })
                .unwrap_or_else(|_| Err(anyhow::anyhow!("文档处理出现异常")));
                let mut q = state
                    .lock()
                    .map_err(|_| anyhow::anyhow!("批量任务调度异常"))?;
                q.pending[i] = Some(result);
                loop {
                    let at = q.emitted;
                    let Some(result) = q.pending.get_mut(at).and_then(Option::take) else {
                        break;
                    };
                    q.emitted += 1;
                    (q.report)(BatchEvent::Finished(&plan[start + at], result));
                }
            }
            Ok(())
        })?;
        let q = state
            .into_inner()
            .map_err(|_| anyhow::anyhow!("批量任务调度异常"))?;
        ensure!(q.issued == q.emitted, "未收到全部批量任务结果。");
        start += count;
    }
    Ok(())
}
