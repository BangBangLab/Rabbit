//! Short-lived local search. No database or file watcher. Only descend into
//! the folder explicitly chosen by the writer. Do not traverse links, Windows
//! junctions, build output, hidden entries or imported image directories.
mod rank;
mod scan;
#[cfg(test)]
mod tests;
mod walk;

use anyhow::Result;
use rabbit_markdown::{buffer::Buffer, storage::Stamp};
use rank::Ranking;
use scan::{Needle, PAGE};
use std::{
    ops::Range,
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};

const MAX_FILES: usize = 100_000;
const MAX_ROWS: usize = 2000;
const PER_FILE: usize = 120;

pub(super) struct Snapshot {
    pub id: u64,
    pub revision: u64,
    pub title: String,
    pub path: Option<PathBuf>,
    pub buf: Buffer,
    pub dirty: bool,
}
#[derive(Clone, Debug)]
pub(in crate::app) enum Source {
    Open { id: u64, revision: u64 },
    Disk(PathBuf, Stamp),
}
#[derive(Clone, Debug)]
pub(in crate::app) struct Location {
    pub source: Source,
    pub found: Option<(Range<usize>, String)>,
}
#[derive(Clone, Debug)]
pub(super) struct Item {
    pub location: Location,
    pub title: String,
    pub folder: String,
    pub edited: bool,
    pub preview: Option<Preview>,
}
#[derive(Clone, Debug)]
pub(super) struct Preview {
    pub line: usize,
    pub before: String,
    pub after: String,
}
#[derive(Clone, Copy, Default, Debug)]
pub(super) struct Stats {
    pub files: usize,
    pub hits: usize,
    pub skipped: usize,
    pub capped: bool,
    pub truncated: bool,
}
pub(super) enum Update {
    Rows(Vec<Item>, Stats),
    Done(Stats),
    Error(String),
}
pub(super) struct Request {
    pub root: Option<PathBuf>,
    pub snapshots: Vec<Snapshot>,
    pub query: String,
    pub content: bool,
    pub case: bool,
}

fn path_label(path: &Path, root: Option<&Path>) -> String {
    let path = root
        .and_then(|base| path.strip_prefix(base).ok())
        .unwrap_or(path);
    let folder = path.parent().unwrap_or(Path::new("")).to_string_lossy();
    folder.replace('\\', "/")
}

struct Document {
    source: Source,
    title: String,
    folder: String,
    edited: bool,
    buf: Option<Buffer>,
}
impl Document {
    fn open(s: Snapshot, root: Option<&Path>) -> Self {
        Self {
            source: Source::Open {
                id: s.id,
                revision: s.revision,
            },
            title: s.title,
            folder: s
                .path
                .as_deref()
                .map(|p| path_label(p, root))
                .unwrap_or_default(),
            edited: s.dirty,
            buf: Some(s.buf),
        }
    }
}
enum Query {
    Content { needle: Needle, chunk: Vec<u8> },
    Names(Ranking),
}

struct Search<'a, F> {
    query: Query,
    batch: Vec<Item>,
    stats: Stats,
    cancel: &'a AtomicBool,
    emit: F,
    last: Instant,
}
impl<F: FnMut(Update)> Search<'_, F> {
    fn stop(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
            || self.stats.files >= MAX_FILES
            || matches!(self.query, Query::Content { .. }) && self.stats.hits >= MAX_ROWS
    }
    fn flush(&mut self) {
        (self.emit)(Update::Rows(std::mem::take(&mut self.batch), self.stats));
        self.last = Instant::now();
    }
    fn visit(&mut self, doc: Document) {
        self.stats.files += 1;
        match &mut self.query {
            Query::Names(ranking) => ranking.visit(doc, &mut self.stats),
            Query::Content { needle, chunk } => {
                let outcome = needle.scan(
                    &doc,
                    PER_FILE.min(MAX_ROWS - self.stats.hits),
                    self.cancel,
                    chunk,
                );
                match outcome {
                    Err(_) => {
                        if !self.stop() {
                            self.stats.skipped += 1;
                        }
                    }
                    Ok((hits, capped)) => {
                        self.stats.capped |= capped;
                        self.stats.hits += hits.len();
                        for hit in hits {
                            self.batch.push(Item {
                                title: doc.title.clone(),
                                folder: doc.folder.clone(),
                                edited: doc.edited,
                                location: Location {
                                    source: doc.source.clone(),
                                    found: Some((hit.range, hit.value)),
                                },
                                preview: Some(hit.preview),
                            });
                        }
                    }
                }
            }
        }
        if self.batch.len() >= 64 || self.last.elapsed() > Duration::from_millis(90) {
            self.flush();
        }
    }
}
pub(super) fn run(req: Request, cancel: &AtomicBool, emit: impl FnMut(Update)) -> Result<()> {
    let Request {
        root,
        snapshots,
        query,
        content,
        case,
    } = req;
    let query = if content && !query.is_empty() {
        Query::Content {
            needle: Needle::new(&query, case)?,
            chunk: vec![0; PAGE],
        }
    } else {
        Query::Names(Ranking::new(&query))
    };
    let mut search = Search {
        query,
        batch: vec![],
        stats: Stats::default(),
        cancel,
        emit,
        last: Instant::now(),
    };
    if let Some(root) = root {
        search.walk(root, snapshots)?;
    } else {
        for snapshot in snapshots {
            if search.stop() {
                search.stats.capped = true;
                break;
            }
            search.visit(Document::open(snapshot, None));
        }
    }
    if !cancel.load(Ordering::Relaxed) {
        if let Query::Names(ranking) = &mut search.query {
            search.batch.extend(ranking.finish(&mut search.stats));
        }
        if !search.batch.is_empty() {
            search.flush();
        }
        (search.emit)(Update::Done(search.stats));
    }
    Ok(())
}
