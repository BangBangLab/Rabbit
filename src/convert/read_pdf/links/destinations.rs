//! Resolve explicit /Dest and named /GoTo links to headings on selected
//! pages. Remote jumps, launches, scripts, and unrelated actions are ignored.
use super::{Role, Row};
use lopdf::{Dictionary, Document, Object, ObjectId};
use std::collections::{HashMap, HashSet};

#[derive(Copy, Clone)]
pub(super) struct Location {
    page: u32,
    top: Option<f64>,
    left: Option<f64>,
}

#[derive(Default)]
pub(super) struct Destinations {
    pages: HashMap<ObjectId, u32>,
    names: HashMap<Vec<u8>, Location>,
    pub heights: HashMap<u32, f64>,
}

fn dict<'a>(doc: &'a Document, d: &'a Dictionary, key: &[u8]) -> Option<&'a Dictionary> {
    doc.dereference(d.get(key).ok()?).ok()?.1.as_dict().ok()
}
fn key(obj: &Object) -> Option<&[u8]> {
    obj.as_str()
        .or_else(|_| obj.as_name())
        .ok()
        .filter(|s| s.len() <= 512)
}

impl Destinations {
    pub fn read(doc: &Document, pages: HashMap<ObjectId, u32>) -> Self {
        let mut dst = Self {
            pages,
            ..Default::default()
        };
        let Ok(root) = doc.catalog() else {
            return dst;
        };
        if let Some(map) = dict(doc, root, b"Dests") {
            for (k, v) in map.iter().take(65536) {
                if k.len() <= 512
                    && let Some(loc) = dst.location(doc, v)
                {
                    dst.names.insert(k.clone(), loc);
                }
            }
        }
        let Some(tree) = dict(doc, root, b"Names").and_then(|d| dict(doc, d, b"Dests")) else {
            return dst;
        };
        let mut stack = vec![tree];
        let mut seen = HashSet::new();
        let mut budget = 65536usize;
        while let Some(node) = stack.pop() {
            if budget == 0 {
                break;
            }
            if let Ok(values) = node
                .get(b"Names")
                .and_then(|o| doc.dereference(o)?.1.as_array())
            {
                for [id, d] in values.as_chunks::<2>().0.iter().take(budget) {
                    budget -= 1;
                    if let Some(name) = key(id)
                        && let Some(loc) = dst.location(doc, d)
                    {
                        dst.names.insert(name.to_vec(), loc);
                    }
                }
            }
            if let Ok(kids) = node
                .get(b"Kids")
                .and_then(|o| doc.dereference(o)?.1.as_array())
            {
                for child in kids.iter().take(4096) {
                    if budget == 0 {
                        break;
                    }
                    budget -= 1;
                    if let Ok((id, leaf)) = doc.dereference(child)
                        && id.is_none_or(|id| seen.insert(id))
                        && let Ok(next) = leaf.as_dict()
                    {
                        stack.push(next);
                    }
                }
            }
        }
        dst
    }
    pub fn location(&self, doc: &Document, obj: &Object) -> Option<Location> {
        let mut dest = doc.dereference(obj).ok()?.1;
        if let Ok(d) = dest.as_dict() {
            dest = doc.dereference(d.get(b"D").ok()?).ok()?.1;
        }
        if let Some(id) = key(dest) {
            return self.names.get(id).copied();
        }
        let raw = dest.as_array().ok()?;
        let page = *self.pages.get(&raw.first()?.as_reference().ok()?)?;
        let coord = |i: usize| -> Option<f64> {
            let v = raw.get(i)?.as_float().ok()? as f64;
            (v.abs() < 1e7).then_some(v)
        };
        let (left, top) = match raw.get(1)?.as_name().ok()? {
            b"XYZ" => (coord(2), coord(3)),
            b"FitH" | b"FitBH" => (None, coord(2)),
            b"FitR" => (coord(2), coord(5)),
            b"Fit" | b"FitB" => (None, None),
            _ => return None,
        };
        Some(Location { page, left, top })
    }
}

struct Heading {
    y: f64,
    x: f64,
    size: f64,
    anchor: String,
}
pub(super) struct Headings(HashMap<u32, Vec<Heading>>);

impl Headings {
    pub fn collect(rows: &[Row]) -> Self {
        let mut titles: HashMap<u32, Vec<Heading>> = HashMap::new();
        let mut anchors = crate::syntax::Anchors::default();
        let base = super::super::normal_size(rows);
        for row in rows {
            if row.block || row.place.is_some() || row.scanned || row.code() {
                continue;
            }
            let tagged = row.spans.iter().any(|(r, _)| matches!(r, Role::Heading(_)));
            if !tagged && row.size < base * 1.065 {
                continue;
            }
            let title = row
                .spans
                .iter()
                .map(|(_, s)| s.as_str())
                .collect::<String>();
            if !tagged && !row.candidate(base, title.trim()) {
                continue;
            }
            if title.trim().is_empty() || title.len() > 2048 {
                continue;
            }
            let anchor = anchors.unique(title.trim(), None);
            titles.entry(row.page).or_default().push(Heading {
                y: row.y,
                x: row.x,
                size: row.size,
                anchor,
            });
        }
        for list in titles.values_mut() {
            list.sort_by(|a, b| a.y.total_cmp(&b.y));
        }
        Self(titles)
    }
    pub fn find(&self, location: Location, destinations: &Destinations) -> Option<String> {
        let headings = self.0.get(&location.page)?;
        let height = *destinations.heights.get(&location.page)?;
        let y = location.top.map_or(0., |top| height - top);
        let start = headings.partition_point(|h| h.y < y - 15.);
        // Baselines sit below the top of a linked paragraph. Only snap to
        // nearby headings, never turn a link to body text into a random jump.
        let score = |h: &Heading| {
            (h.y - y - 1.2 * h.size).abs() + location.left.map_or(0., |x| (h.x - x).abs() * 0.15)
        };
        let h = headings[start..]
            .iter()
            .take(20)
            .filter(|h| {
                let offset = h.y - y;
                if location.top.is_none() {
                    h.y <= height * 0.25
                } else {
                    offset >= -0.6 * h.size && offset <= h.size * 3.1 + 6.
                }
            })
            .min_by(|a, b| score(a).total_cmp(&score(b)))?;
        Some(format!("#{}", h.anchor))
    }
}
