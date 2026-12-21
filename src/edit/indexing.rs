//! Incremental syntax updates and bounded replay of edits made during a scan.
use super::{Buffer, Editor, Structure, syntax};
use std::ops::Range;

struct RevisionEdit {
    before: Buffer,
    range: Range<usize>,
    inserted: usize,
}
pub(super) struct ScanJournal {
    revision: u64,
    changes: Vec<RevisionEdit>,
}

impl Editor {
    /// Replacing the index invalidates all offsets tied to the old snapshot.
    pub(super) fn reset_index(&mut self, structure: Structure, indexed_full: bool) {
        self.fields.clear();
        self.pairs.clear();
        self.scanning = None;
        self.navigation.unfold_all();
        self.syntax = structure;
        self.indexed_full = indexed_full;
    }

    pub(super) fn reindex(&mut self) {
        self.reset_index(
            Structure::initial(&self.buf),
            self.buf.len() <= syntax::FOREGROUND,
        );
    }

    pub(super) fn update_index(&mut self, old: Buffer, range: Range<usize>, inserted: usize) {
        if inserted > syntax::FOREGROUND {
            self.reindex();
            return;
        }
        self.syntax.edited(&old, &self.buf, range.clone(), inserted);
        let Some(journal) = &mut self.scanning else {
            return;
        };
        if range.is_empty()
            && let Some(last) = journal.changes.last_mut()
            && last.range.start + last.inserted == range.start
            && last.inserted + inserted <= syntax::FOREGROUND
        {
            last.inserted += inserted;
        } else if journal.changes.len() < 64 {
            journal.changes.push(RevisionEdit {
                before: old,
                range,
                inserted,
            });
        } else {
            self.scanning = None;
        }
    }

    /// Typing while the outline scans a large snapshot should not restart a
    /// multi-gigabyte scan. Keep a bounded journal and replay its edits.
    pub fn begin_scan(&mut self) {
        self.scanning = Some(ScanJournal {
            revision: self.revision,
            changes: vec![],
        });
    }
    pub fn scanning(&self, revision: u64) -> bool {
        self.scanning
            .as_ref()
            .is_some_and(|j| j.revision == revision)
    }
    pub fn install_scan(&mut self, revision: u64, mut structure: Structure) -> bool {
        if !self.scanning(revision) {
            return false;
        }
        let ScanJournal { changes, .. } = self.scanning.take().unwrap();
        for (i, change) in changes.iter().enumerate() {
            let after = changes.get(i + 1).map_or(&self.buf, |c| &c.before);
            structure.edited(&change.before, after, change.range.clone(), change.inserted);
        }
        self.syntax = structure;
        self.indexed_full = true;
        true
    }
}
