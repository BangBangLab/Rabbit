//! Match PDF link annotations to the glyphs in their bounding rectangle.
//! Only carry over URI and internal destinations. PDF actions are never run.
use super::{Role, Row};
use lopdf::{Dictionary, Document, Object, ObjectId};
use std::collections::HashMap;
mod destinations;
use destinations::{Destinations, Headings, Location};

struct Link {
    page: u32,
    x0: f64,
    y0: f64,
    x1: f64,
    y1: f64,
    target: String,
    location: Option<Location>,
}

#[derive(Default)]
pub(super) struct Links {
    links: Vec<Link>,
    bands: HashMap<(u32, i32), Vec<usize>>,
    dests: Destinations,
}
fn item(doc: &Document, d: &Dictionary, dests: &Destinations, page: u32) -> Option<Link> {
    if d.get(b"Subtype").ok()?.as_name().ok()? != b"Link" {
        return None;
    }
    let rect = doc
        .dereference(d.get(b"Rect").ok()?)
        .ok()?
        .1
        .as_array()
        .ok()?;
    let [a, b, c, d2] = rect.as_slice() else {
        return None;
    };
    let [x0, y0, x1, y1] = [a, b, c, d2].map(|v| v.as_float().unwrap_or(f32::NAN) as f64);
    if ![x0, y0, x1, y1].iter().all(|x| x.abs() < 10_000_000.) || (y1 - y0).abs() > 1024. {
        return None;
    }
    let mut location = None;
    let target = if let Some(action) = d
        .get(b"A")
        .ok()
        .and_then(|a| doc.dereference(a).ok()?.1.as_dict().ok())
    {
        match action.get(b"S").and_then(Object::as_name).ok()? {
            b"URI" => {
                let raw = action.get(b"URI").ok()?;
                let bytes = raw.as_str().ok()?;
                std::str::from_utf8(bytes)
                    .ok()
                    .map(str::to_owned)
                    .or_else(|| lopdf::decode_text_string(raw).ok())?
            }
            b"GoTo" => {
                location = Some(dests.location(doc, action.get(b"D").ok()?)?);
                String::new()
            }
            _ => return None,
        }
    } else if d.has(b"Dest") {
        // The optional annotation label may contain a more precise Markdown
        // fragment, but never use it for an omitted destination page.
        let loc = dests.location(doc, d.get(b"Dest").ok()?)?;
        if let Some(name) = d
            .get(b"Contents")
            .ok()
            .and_then(|raw| lopdf::decode_text_string(raw).ok())
            && name.starts_with('#')
        {
            name
        } else {
            location = Some(loc);
            String::new()
        }
    } else {
        return None;
    };
    if location.is_none() && !super::super::safe_link(&target) {
        return None;
    }
    Some(Link {
        page,
        x0: x0.min(x1),
        y0: y0.min(y1),
        x1: x0.max(x1),
        y1: y0.max(y1),
        location,
        target: target
            .replace(' ', "%20")
            .replace('(', "%28")
            .replace(')', "%29")
            .replace('<', "%3C")
            .replace('>', "%3E"),
    })
}

impl Links {
    pub fn new(doc: &Document, pages: HashMap<ObjectId, u32>) -> Self {
        Self {
            dests: Destinations::read(doc, pages),
            ..Self::default()
        }
    }
    pub fn page_top(&mut self, n: u32, top: f64) {
        self.dests.heights.insert(n, top);
    }
    pub fn collect(&mut self, doc: &Document, n: u32, page: ObjectId) {
        if let Ok(items) = doc.get_page_annotations(page) {
            for note in items.into_iter().take(8192) {
                if self.links.len() >= 65536 {
                    break;
                }
                let Some(link) = item(doc, note, &self.dests, n) else {
                    continue;
                };
                for i in band(link.y0)..=band(link.y1) {
                    self.bands.entry((n, i)).or_default().push(self.links.len());
                }
                self.links.push(link);
            }
        }
    }
    pub fn at(&self, page: u32, x: f64, y: f64) -> Option<Role> {
        if self.links.is_empty() {
            return None;
        }
        self.bands
            .get(&(page, band(y)))?
            .iter()
            .take(256)
            .find(|&&i| {
                let l = &self.links[i];
                l.x0 <= x && x < l.x1 && l.y0 <= y && y <= l.y1
            })
            .map(|&i| Role::Link(i))
    }
    pub fn apply(&mut self, rows: &mut [Row]) {
        if self.links.is_empty() {
            return;
        }
        if self.links.iter().any(|l| l.location.is_some()) {
            let headings = Headings::collect(rows);
            for link in &mut self.links {
                if let Some(loc) = link.location {
                    link.target = headings.find(loc, &self.dests).unwrap_or_default();
                }
            }
        }
        for row in rows {
            if row.place.is_some() && row.spans.len() > 1 {
                // A single visible link has one annotation rectangle per
                // physical line. Same-line neighbouring links stay separate.
                row.spans.dedup_by(|next, prev| {
                    let (Role::Link(i), Role::Link(j)) = (prev.0, next.0) else {
                        return false;
                    };
                    let (a, b) = (&self.links[i], &self.links[j]);
                    if a.target.is_empty()
                        || a.target != b.target
                        || (a.page == b.page && (a.y0 - b.y0).abs() < 0.5)
                    {
                        return false;
                    }
                    prev.1.push_str(&next.1);
                    prev.0 = next.0;
                    true
                });
            }
            for (role, s) in &mut row.spans {
                if let Role::Link(i) = *role
                    && !s.trim().is_empty()
                {
                    if self.links[i].target.is_empty() {
                        *role = Role::Plain;
                        continue;
                    }
                    let trimmed = s.trim();
                    let label = trimmed
                        .replace('\\', r"\\")
                        .replace('[', r"\[")
                        .replace(']', r"\]");
                    *s = format!(
                        "{}[{label}]({}){}",
                        &s[..s.len() - s.trim_start().len()],
                        self.links[i].target,
                        &s[s.trim_end().len()..]
                    );
                    *role = Role::Markup;
                }
            }
        }
    }
}
fn band(y: f64) -> i32 {
    (y / 16.).floor() as i32
}
