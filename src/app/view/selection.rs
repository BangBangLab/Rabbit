use super::*;
use rabbit_markdown::syntax::BlockKind;

const FORMAT_LIMIT: usize = 16 * 1024 * 1024;
const ACTIONS: [(Format, &str, &str); 7] = [
    (Format::Bold, ph::TEXT_B, "粗体"),
    (Format::Italic, ph::TEXT_ITALIC, "斜体"),
    (Format::Underline, ph::TEXT_UNDERLINE, "下划线"),
    (Format::Strike, ph::TEXT_STRIKETHROUGH, "删除线"),
    (Format::Highlight, ph::HIGHLIGHTER, "高亮"),
    (Format::InlineCode, ph::CODE, "行内代码"),
    (Format::Link, ph::LINK, "链接"),
];

impl View {
    /// Apply a style at the current selection, including any hidden Markdown delimiters.
    pub(in crate::app) fn apply_format(
        &mut self,
        editor: &mut Editor,
        format: Format,
    ) -> Result<(), &'static str> {
        if editor.sel.range().len() > FORMAT_LIMIT {
            return Err(tr!("请将选择范围缩小到 16 MiB 以内。"));
        }
        let rendered = !self.source && editor.visual_selection().is_some();
        editor.format_with_placeholders(format, crate::app::i18n::tr);
        if rendered
            && matches!(
                format,
                Format::Bold
                    | Format::Italic
                    | Format::Underline
                    | Format::Strike
                    | Format::Highlight
                    | Format::InlineCode
            )
        {
            editor.finish_visual_selection(None);
        }
        self.caret_changed();
        Ok(())
    }

    pub(super) fn selection_tools(
        &mut self,
        ui: &Ui,
        editor: &Editor,
        area: Rect,
        t: Palette,
    ) -> Option<Format> {
        let range = editor.sel.range();
        if range.len() > FORMAT_LIMIT
            || !editor.buf.writable()
            || editor.syntax.block(editor.sel.head).is_some_and(|b| {
                matches!(
                    b.kind,
                    BlockKind::Math
                        | BlockKind::Code(_)
                        | BlockKind::Mermaid
                        | BlockKind::OpenUi
                        | BlockKind::HtmlTable
                )
            })
        {
            return None;
        }
        let start = self.caret(range.start)?;
        let end = self.caret(range.end)?;
        if !area.intersects(start) || !area.intersects(end) {
            return None;
        }
        let width = 34. * ACTIONS.len() as f32 + 16.;
        let height = 40.;
        if width + 12. > area.width() {
            return None;
        }
        let cx = if (start.center().y - end.center().y).abs() < 6. {
            (start.left() + end.left()) / 2.
        } else {
            start.left() + width / 2. - 10.
        };
        let ideal = (cx - width / 2.).clamp(area.left() + 6., area.right() - width - 6.);
        // Prefer nearby whitespace, e.g. alongside the preceding heading.
        // On a dense page use the normal position above the selected row.
        let mut positions = Vec::new();
        for y in [start.top() - height - 7., end.bottom() + 7.] {
            if y < area.top() + 6. || y + height > area.bottom() - 6. {
                continue;
            }
            positions.push(bounds(ideal, y, width, height));
            let mut intervals = Vec::new();
            for row in &self.rows {
                if row.bottom() < y - 4. || row.origin.y > y + height + 4. {
                    continue;
                }
                for m in &row.row.texts {
                    for line in &m.text.rows {
                        let top = row.origin.y + m.at.y + line.pos.y;
                        if top + line.height() < y - 4. || top > y + height + 4. || line.size.x < 1.
                        {
                            continue;
                        }
                        let left = row.origin.x + m.at.x + line.pos.x;
                        intervals.push((left - 10., left + line.size.x + 10.));
                    }
                }
                for target in &row.row.targets {
                    let r = target.rect.translate(row.origin.to_vec2());
                    if r.bottom() > y - 4. && r.top() < y + height + 4. {
                        intervals.push((r.left() - 10., r.right() + 10.));
                    }
                }
            }
            intervals.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
            let mut left = area.left() + 6.;
            for (begin, end) in intervals
                .into_iter()
                .chain([(area.right() - 6., area.right())])
            {
                if begin - left >= width + 1. {
                    let x = ideal.clamp(left, begin - width);
                    positions.push(bounds(x, y, width, height));
                }
                left = left.max(end);
            }
        }
        let mut rect = *positions.first()?;
        let mut best = f32::INFINITY;
        for r in positions {
            let blocked =
                self.rows.iter().any(|p| {
                    p.bottom() > r.top()
                        && p.origin.y < r.bottom()
                        && (p.row.texts.iter().any(|m| {
                            Rect::from_min_size(p.origin + m.at, m.text.size()).intersects(r)
                        }) || p
                            .row
                            .targets
                            .iter()
                            .any(|t| t.rect.translate(p.origin.to_vec2()).intersects(r)))
                });
            let score = (r.left() - ideal).abs()
                + if r.top() > start.bottom() { 28. } else { 0. }
                + if blocked { 172. } else { 0. };
            if score < best {
                best = score;
                rect = r;
            }
        }
        let x = rect.left();
        let y = rect.top();
        self.tools = Some(rect);
        let painter = ui.painter();
        painter.rect_filled(
            rect.expand(3.).translate(vec2(0., 2.)),
            12,
            Color32::from_black_alpha(12),
        );
        painter.rect_filled(rect, 10, t.panel);
        stroke(painter, rect, 10, t.border);
        let styles = editor.inline_formats();
        let mut clicked = None;
        for (i, (style, icon, tip)) in ACTIONS.into_iter().enumerate() {
            let mut left = x + 5. + 34. * i as f32;
            if i + 1 == ACTIONS.len() {
                painter.vline(left + 1., (y + 10.)..=(y + 30.), Stroke::new(1., t.border));
                left += 6.;
            }
            let b = bounds(left, y + 4., 32., 32.);
            if icon_button(
                ui,
                t,
                ("selection-tool", i),
                b,
                icon,
                &crate::app::Cmd::Format(style).tip(tr!(tip)),
                styles.contains(&style),
            ) {
                clicked = Some(style);
            }
        }
        clicked
    }
}
