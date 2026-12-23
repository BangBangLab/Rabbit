//! Position the visible cells and interactive column navigation for one table row.
use super::*;
impl Engine<'_> {
    pub(super) fn table(&mut self, l: &Line, row: &mut Row, b: &syntax::Block) {
        let z = self.zoom;
        let t = self.theme;
        if self.grid.as_ref().is_none_or(|g| g.at != b.start) {
            self.grid = Grid::new(self, b).map(Arc::new);
        }
        let Some(grid) = self.grid.clone() else {
            self.raw(l, row, false, None);
            return;
        };
        let first = l.start == b.start;
        if l.start == grid.separator {
            if self.active(l.start, l.end) {
                self.raw(l, row, false, None);
            } else {
                row.height = 0.5;
                row.background(bounds(0., 0., self.width, 0.5), 0, t.border);
            }
            return;
        }
        let cols = syntax::cells(&l.text);
        if cols.len() != grid.columns || l.soft {
            self.raw(l, row, false, None);
            return;
        }
        row.grid = Some(grid.clone());
        let mut h = 34. * z;
        for (i, &(left, right, alignment)) in grid.spans.iter().enumerate() {
            let r = &cols[grid.first + i];
            let width = right - left;
            let pad = (10. * z).min(width * 0.25);
            let text = &l.text[r.clone()];
            let format = TextFormat {
                font_id: if first { bold(15. * z) } else { font(15. * z) },
                color: if first { t.ink } else { t.text },
                line_height: Some(23. * z),
                valign: Align::Center,
                ..Default::default()
            };
            let spec = TextSpec {
                content: text,
                offset: l.start + r.start,
                pos: vec2(left + pad, 6. * z),
                width: (width - 2. * pad).max(20.),
                format,
                marks: &self.edit.syntax.inline(text),
                table_cell: true,
            };
            let p0 = row.paint.len();
            let t0 = row.targets.len();
            h = h.max(self.rich(row, spec) + 12. * z);
            let text = row.texts.last_mut().unwrap();
            let slack = (width - 2. * pad - text.text.size().x).max(0.);
            let dx = match alignment {
                Alignment::Right => slack,
                Alignment::Center => slack / 2.,
                _ => 0.,
            };
            if dx > 0. {
                text.at.x += dx;
                for target in &mut row.targets[t0..] {
                    target.rect = target.rect.translate(vec2(dx, 0.));
                }
                for op in &mut row.paint[p0..] {
                    if let Paint::Image(rect, _) = op {
                        *rect = rect.translate(vec2(dx, 0.));
                    }
                }
            }
        }
        if first {
            row.background(bounds(0., 0., self.width, h), 0, t.code_bg);
        }
        for &(left, _, _) in grid.spans.iter().skip(1) {
            row.paint
                .push(Paint::Fill(bounds(left, 0., 1., h), 0, t.border));
        }
        if grid.paged() {
            for (right, icon, x) in [
                (false, ph::CARET_LEFT, 0.),
                (true, ph::CARET_RIGHT, self.width - 22.),
            ] {
                let r = bounds(x, 0., 22., h);
                let next = grid.target(right);
                row.background(r, 0, t.code_bg);
                if next != grid.first {
                    row.paint.push(Paint::Icon(
                        r.center(),
                        icon,
                        15.,
                        if first { t.accent } else { t.muted },
                    ));
                    let label = if right { tr!("右移") } else { tr!("左移") };
                    row.target(r,Action::Columns(b.start,next),msg!("{0} · 第 {1}–{2} 列，共 {3} 列\n也可以按住 Shift 滚动或用 Tab 移到下一格", label, grid.first+1, grid.first+grid.spans.len(), grid.columns));
                }
            }
        }
        row.paint.push(Paint::Border(
            bounds(0., 0., self.width, h + 1.),
            0,
            t.border,
        ));
        row.height = h + if l.next == b.next { 7. * z } else { 0. };
    }
}
