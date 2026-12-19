//! A single pagination pass. Reserve the page-number column before breaking
//! lines and resolve every internal link once all destinations are known.
use super::*;
use krilla::tagging::TagId;
use std::collections::HashMap;

pub(super) struct Entry {
    level: u8,
    anchor: String,
    title: String,
}

pub(super) fn collect(blocks: &[Block]) -> Vec<Entry> {
    if !blocks
        .iter()
        .any(|b| matches!(b,Block::RawHtml(s) if s.trim()==crate::syntax::TOC_BLOCK))
    {
        return vec![];
    }
    blocks
        .iter()
        .filter_map(|block| {
            let Block::Heading {
                level,
                content,
                attr,
            } = block
            else {
                return None;
            };
            let title = ast::plain_text(content);
            if title.trim().is_empty() {
                return None;
            }
            Some(Entry {
                level: *level,
                anchor: attr.id.clone()?,
                title,
            })
        })
        .collect()
}

pub(super) fn targets<'a>(
    links: &[String],
    bookmarks: &'a [Bookmark],
) -> Vec<Option<&'a Bookmark>> {
    if links.is_empty() {
        return vec![];
    }
    let mut exact = HashMap::new();
    let mut aliases = HashMap::new();
    for b in bookmarks {
        exact.entry(b.anchor.as_str()).or_insert(b);
        aliases
            .entry(b.title.to_lowercase().replace(' ', "-"))
            .or_insert(b);
    }
    links
        .iter()
        .map(|url| {
            let fragment = url.strip_prefix('#')?;
            exact
                .get(fragment)
                .or_else(|| aliases.get(&fragment.to_lowercase()))
                .copied()
        })
        .collect()
}

impl Layout<'_> {
    pub(super) fn contents_block(&mut self, x: f32) {
        let scale = self.page.scale;
        let right = self.page.right;
        let number = self.next_id();
        let id = |item| Some(TagId::from(format!("rb1:{number}:o:{item}").into_bytes()));
        self.fit(61. * scale);
        self.start(TagGroup::new(Tag::P.with_id(id(0))));
        self.draw(Draw::Text(
            x,
            self.y + 16. * scale,
            "目录".into(),
            Style {
                face: 1,
                size: 15. * scale,
                color: BODY,
                ..Default::default()
            },
        ));
        self.close();
        self.y += 23. * scale;
        self.draw(Draw::Rect(x, self.y, right - x, 0.8, LINE));
        self.y += 6. * scale;
        let entries = self.contents;
        if entries.is_empty() {
            self.y += 6. * scale;
            return;
        }
        self.start(TagGroup::new(Tag::TOC));
        for (i, entry) in entries.iter().enumerate() {
            let offset =
                ((entry.level.saturating_sub(1) as f32) * 13. * scale).min((right - x) * 0.27);
            let left = x + offset;
            let link = self.links.len();
            self.links.push(format!("#{}", entry.anchor));
            let prominent = entry.level == 1;
            let style = Style {
                face: usize::from(prominent),
                size: if prominent { 11.5 } else { 10.5 } * scale,
                color: if prominent { BODY } else { PURPLE },
                link: Some(link),
                toc: true,
                ..Default::default()
            };
            let mut lines = Lines::new((right - left - 40. * scale).max(20.), style.size);
            self.text(&mut lines, &entry.title, style);
            if lines.lines.len() <= 3 {
                self.fit(lines.lines.iter().map(Line::height).sum());
            }
            self.start(TagGroup::new(Tag::TOCI.with_id(id(i + 1))));
            for (j, line) in lines.lines.iter().enumerate() {
                let h = line.height();
                self.fit(h);
                self.place(line, left, self.y);
                if j + 1 == lines.lines.len() {
                    let baseline = self.y + (h - line.ascent - line.descent) * 0.5 + line.ascent;
                    let from = left + line.width + 8. * scale;
                    let to = right - 32. * scale;
                    if to > from {
                        self.draw(Draw::Rect(
                            from,
                            baseline - 2.4 * scale,
                            to - from,
                            0.4,
                            LINE,
                        ));
                    }
                    self.draw(Draw::ContentsPage(baseline, link));
                }
                self.y += h;
            }
            self.close();
            self.y += 2.5 * scale;
        }
        self.close();
        self.y += 9. * scale;
    }
}
