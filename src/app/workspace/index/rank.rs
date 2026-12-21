//! Keep only the best name and path matches while walking a large folder.
use super::{Document, Item, Location, MAX_ROWS, Stats};

fn score(title: &str, folder: &str, q: &str) -> Option<usize> {
    if q.is_empty() {
        return Some(0);
    }
    let title = title.to_lowercase();
    if title == q || title.strip_suffix(".md") == Some(q) {
        return Some(0);
    }
    if title.starts_with(q) {
        return Some(1);
    }
    if title.contains(q) {
        return Some(2);
    }
    let path = format!("{}/{title}", folder.to_lowercase());
    q.split_whitespace().all(|s| path.contains(s)).then_some(3)
}

pub(super) struct Ranking {
    query: String,
    items: Vec<(usize, Item)>,
}

impl Ranking {
    pub(super) fn new(query: &str) -> Self {
        Self {
            query: query.trim().replace('\\', "/").to_lowercase(),
            items: Vec::new(),
        }
    }

    pub(super) fn visit(&mut self, doc: Document, stats: &mut Stats) {
        let Some(rank) = score(&doc.title, &doc.folder, &self.query) else {
            return;
        };
        stats.hits += 1;
        self.items.push((
            rank,
            Item {
                location: Location {
                    source: doc.source,
                    found: None,
                },
                title: doc.title,
                folder: doc.folder,
                edited: doc.edited,
                preview: None,
            },
        ));
        if self.items.len() >= 2 * MAX_ROWS {
            self.trim(stats);
        }
    }

    fn trim(&mut self, stats: &mut Stats) {
        self.items.sort_by(|a, b| {
            a.0.cmp(&b.0)
                .then_with(|| a.1.title.cmp(&b.1.title))
                .then_with(|| a.1.folder.cmp(&b.1.folder))
        });
        if self.items.len() > MAX_ROWS {
            self.items.truncate(MAX_ROWS);
            stats.capped = true;
        }
    }

    pub(super) fn finish(&mut self, stats: &mut Stats) -> impl Iterator<Item = Item> {
        self.trim(stats);
        self.items.drain(..).map(|(_, item)| item)
    }
}
