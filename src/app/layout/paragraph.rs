//! Rendered paragraphs, list prefixes, quotes and headings.
use super::*;
impl Engine<'_> {
    pub(super) fn paragraph(&mut self, l: &Line, row: &mut Row, level: Option<u8>) {
        let t = self.theme;
        let z = self.zoom;
        let syntax::ContentLead {
            mut lead,
            depth,
            start,
        } = syntax::content_lead(&l.text);
        if let Some(n) = level {
            lead.kind = Prefix::Heading(n);
        }
        let active = self.active(l.start, l.end);
        if !active && level.is_none() && syntax::contents(&l.text) {
            self.contents(row);
            return;
        }
        if !active && syntax::page_break(&l.text) {
            row.height = 32. * z;
            let mid = self.width / 2.;
            let y = 16. * z;
            let gap = 33. * z;
            for start in [0., mid + gap] {
                row.paint.push(Paint::Fill(
                    bounds(start, y, (mid - gap).max(0.), 1.),
                    0,
                    t.border,
                ));
            }
            row.paint.push(Paint::Label(
                pos2(mid, y),
                Align2::CENTER_CENTER,
                tr!("分页符").into(),
                font(12. * z),
                t.muted,
            ));
            row.target(
                bounds(0., 0., self.width, row.height),
                Action::Edit(l.start),
                tr!("编辑分页符"),
            );
            return;
        }
        let mut pad = 0.;
        let mut size = 16.5 * z;
        let mut h = 29. * z;
        let quote_depth = depth.min(6);
        let inset = quote_depth as f32 * 15. * z;
        let mut x = inset;
        let mut color = if depth > 0 { t.minor } else { t.text };
        let indent = l.text[start..lead.indent].bytes().fold(0, |col, ch| {
            if ch == b'\t' {
                (col / 4 + 1) * 4
            } else {
                col + 1
            }
        }) as f32;
        let mut face = font(size);
        let mut bottom = 2. * z;
        let show_prefix = active && self.reveal.is_some_and(|p| p < l.start + lead.body);
        let mut from = if show_prefix { 0 } else { lead.body };
        match lead.kind {
            Prefix::Heading(level) => {
                pad = if l.start == 0 {
                    1.
                } else if level == 1 {
                    19. * z
                } else {
                    9. * z
                };
                size = [0., 33., 23., 20., 18., 17., 16.][level as usize] * z;
                h = size * 1.44;
                color = t.ink;
                face = bold(size);
                bottom = if level == 1 { 9. * z } else { 6. * z };
            }
            Prefix::Task(checked) if !show_prefix => {
                let left = (inset + (indent * 7. + 1.) * z).min(self.width * 0.46);
                x = left + 27. * z;
                let r = bounds(left, (h - 17. * z) * 0.5, 17. * z, 17. * z);
                if checked {
                    row.paint.push(Paint::Fill(r, 5, t.button));
                    row.paint
                        .push(Paint::Icon(r.center(), ph::CHECK, 14. * z, Color32::WHITE));
                    color = t.muted;
                } else {
                    row.paint.push(Paint::Border(r, 5, t.muted));
                }
                row.target(
                    r.expand(5. * z),
                    Action::Toggle(l.start),
                    tr!("勾选或取消任务"),
                );
            }
            Prefix::Bullet if !show_prefix => {
                x = (inset + (indent * 7. + 25.) * z).min(self.width * 0.65);
                row.paint
                    .push(Paint::Dot(pos2(x - 16. * z, h * 0.5), 3. * z, t.accent));
            }
            Prefix::Number(_) if !show_prefix => {
                let number = l.text[lead.indent..lead.body].trim_end();
                x = (inset + (indent * 7. + 8. + number.len() as f32 * 9.) * z)
                    .min(self.width * 0.65);
                row.paint.push(Paint::Label(
                    pos2(x - 10. * z, h * 0.5),
                    Align2::RIGHT_CENTER,
                    number.to_owned(),
                    bold(15. * z),
                    t.accent,
                ));
            }
            Prefix::Rule if !active => {
                row.height = 25. * z;
                row.paint.push(Paint::Fill(
                    bounds(0., row.height * 0.5, self.width, 1.),
                    0,
                    t.border,
                ));
                row.target(
                    bounds(0., 0., self.width, row.height),
                    Action::Edit(l.start),
                    tr!("编辑分隔线"),
                );
                return;
            }
            Prefix::Rule => from = 0,
            _ => {}
        }
        if l.text.is_empty() {
            h = if active { 25. * z } else { 10. * z };
            bottom = 0.;
        }
        let content = &l.text[from..];
        let offset = l.start + from;
        let content = if matches!(lead.kind, Prefix::Heading(_)) && !show_prefix {
            let label = syntax::heading_parts(content).0;
            if active && self.reveal.is_some_and(|p| p >= offset + label.len()) {
                content
            } else {
                label
            }
        } else {
            content
        };
        let marks = self.edit.syntax.inline(content);
        if let [m] = marks.as_slice()
            && !active
            && m.whole.start == 0
            && m.whole.end == content.trim_end().len()
        {
            let key = match &m.style {
                MarkStyle::Image(url) => Some(ArtKey::picture(url, self.base)),
                MarkStyle::Math { display: true } => Some(ArtKey::Math(
                    content[m.inner.clone()].to_owned(),
                    true,
                    t.dark,
                )),
                _ => None,
            };
            if let Some(key) = key {
                self.picture(
                    row,
                    key,
                    Some(offset + m.inner.start),
                    &content[m.inner.clone()],
                );
                return;
            }
        }
        x = x.min(self.width * 0.65);
        let format = TextFormat {
            font_id: face,
            color,
            line_height: Some(h),
            valign: Align::Center,
            ..Default::default()
        };
        let spec = TextSpec {
            content,
            offset,
            pos: vec2(x, pad),
            width: (self.width - x - 4. * z).max(36.),
            format,
            marks: &marks,
            table_cell: false,
        };
        let height = self.rich(row, spec);
        row.height = pad + if l.text.is_empty() { h } else { height.max(h) } + bottom;
        if depth > 0 {
            let extra = 5. * z;
            row.height += 2. * extra;
            for text in &mut row.texts {
                text.at.y += extra;
            }
            for target in &mut row.targets {
                target.rect = target.rect.translate(vec2(0., extra));
            }
            for op in &mut row.paint {
                match op {
                    Paint::Label(pos, ..)
                    | Paint::Short(pos, ..)
                    | Paint::Dot(pos, ..)
                    | Paint::Icon(pos, ..)
                    | Paint::Galley(pos, ..) => pos.y += extra,
                    Paint::Fill(rect, ..) | Paint::Border(rect, ..) | Paint::Image(rect, ..) => {
                        *rect = rect.translate(vec2(0., extra));
                    }
                }
            }
            row.background(bounds(0., 0., self.width, row.height), 5, t.quote);
            for i in 0..quote_depth {
                row.paint.push(Paint::Fill(
                    bounds(i as f32 * 15. * z, 0., 3. * z, row.height),
                    2,
                    t.marker,
                ));
            }
        }
    }
}
