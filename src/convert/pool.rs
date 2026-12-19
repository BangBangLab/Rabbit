//! Share the conversion stack size and concurrency policy between book
//! exports and a group of independent documents. No global thread pool is
//! kept alive when the editor is idle.
use anyhow::Result;
use std::thread;

pub(super) fn width(count: usize, jobs: usize) -> usize {
    let limit = if jobs == 0 {
        let cores = thread::available_parallelism().map_or(1, usize::from);
        cores.saturating_sub(1).clamp(1, 6)
    } else {
        jobs.clamp(1, 8)
    };
    limit.min(count)
}

pub(super) fn run(n: usize, work: impl Fn() -> Result<()> + Sync) -> Result<()> {
    if n <= 1 {
        return work();
    }
    thread::scope(|scope| -> Result<()> {
        let mut handles = vec![];
        // Count the caller as a worker. If the OS cannot start another
        // thread the other workers still drain the queue.
        for i in 1..n {
            let Ok(handle) = thread::Builder::new()
                .name(format!("rabbit-convert-{i}"))
                .stack_size(24 * 1024 * 1024)
                .spawn_scoped(scope, &work)
            else {
                break;
            };
            handles.push(handle);
        }
        let main = work();
        let mut error = None;
        for handle in handles {
            let result = handle
                .join()
                .unwrap_or_else(|_| Err(anyhow::anyhow!("转换工作线程异常")));
            if let Err(e) = result {
                error.get_or_insert(e);
            }
        }
        main?;
        error.map_or(Ok(()), Err)
    })
}
