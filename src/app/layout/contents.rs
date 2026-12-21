//! Keep a contents marker a single editable Markdown row. Lay out only a
//! short preview even when the outline has tens of thousands of headings.
use super::*;

impl Engine<'_> {
    pub(super) fn contents(&self, row: &mut Row) {
        let t = self.theme;
        let z = self
            .zoom
            .clamp(0.85, 1.35)
            .min((self.width / 260.).max(0.72));
        let w = self.width;
        let step = 27. * z;
        let index = &self.edit.syntax;
        let n = index.headings.len();
        let visible = n.min(8);
        let title_y = 24. * z;
        let total = msg!(
            "{0}{1} 个标题",
            n,
            if index.truncated || !self.edit.indexed_full {
                "+"
            } else {
                ""
            }
        );
        row.height = (56. + visible.max(1) as f32 * 27. + if n > visible { 30. } else { 0. }) * z;
        let card = bounds(0., 3. * z, w, row.height - 8. * z);
        row.background(card, 9, t.side);
        row.paint.push(Paint::Border(card, 9, t.border));
        row.paint.push(Paint::Icon(
            pos2(22. * z, title_y),
            ph::LIST_DASHES,
            18. * z,
            t.accent,
        ));
        row.label(39. * z, title_y, tr!("目录"), bold(16. * z), t.ink);
        let count_x = 52. * z + text_width(self.p, tr!("目录"), bold(16. * z));
        if count_x + text_width(self.p, &total, font(12. * z)) < w - 82. * z {
            row.label(count_x, title_y, total, font(12. * z), t.muted);
        }
        let edit = bounds(w - 39. * z, 10. * z, 31. * z, 28. * z);
        row.paint
            .push(Paint::Icon(edit.center(), ph::CODE, 16. * z, t.minor));
        row.target(edit, Action::Edit(row.start), tr!("编辑目录标记"));
        if n > 0 {
            let search = edit.translate(vec2(-32. * z, 0.));
            row.paint.push(Paint::Icon(
                search.center(),
                ph::MAGNIFYING_GLASS,
                16. * z,
                t.minor,
            ));
            row.target(
                search,
                Action::Contents,
                crate::app::Cmd::Commands(true).tip(tr!("搜索全部标题")),
            );
        }
        row.paint.push(Paint::Fill(
            bounds(15. * z, 42. * z, w - 30. * z, 1.),
            0,
            t.border,
        ));
        let mut y = 60. * z;
        if n == 0 {
            let msg = if self.edit.indexed_full {
                tr!("添加标题后，目录会自动更新")
            } else {
                tr!("正在查找文档中的标题…")
            };
            row.paint.push(Paint::Short(
                pos2(17. * z, y),
                msg.into(),
                font(13. * z),
                t.minor,
                w - 30. * z,
            ));
        }
        for (heading, title, _) in index.heading_links().take(visible) {
            let indent = ((heading.level.saturating_sub(1) as f32) * 16. * z).min(w * 0.3);
            let x = 20. * z + indent;
            let level = heading.level;
            let name = if title.trim().is_empty() {
                tr!("未命名标题").into()
            } else {
                title
            };
            if level == 1 {
                row.paint.push(Paint::Dot(pos2(x, y), 2.7 * z, t.accent));
            } else {
                row.paint
                    .push(Paint::Fill(bounds(x - 3. * z, y, 6. * z, 1.), 0, t.muted));
            }
            let face = if level == 1 {
                bold(14. * z)
            } else {
                font(14. * z)
            };
            row.paint.push(Paint::Short(
                pos2(x + 13. * z, y),
                name.clone(),
                face,
                if level == 1 { t.ink } else { t.text },
                w - x - 34. * z,
            ));
            row.target(
                bounds(10. * z, y - step / 2., w - 20. * z, step),
                Action::Chapter(heading.at),
                msg!("跳转到「{0}」", name),
            );
            y += step;
        }
        if n > visible {
            row.label(
                17. * z,
                y + 2. * z,
                msg!("查看全部 {0} 个标题", n),
                font(13. * z),
                t.accent,
            );
            row.target(
                bounds(10. * z, y - step / 2., w - 20. * z, step),
                Action::Contents,
                crate::app::Cmd::Commands(true).tip(tr!("搜索全部标题")),
            );
        }
    }
}
