//! Paint positioned rows, source gutter and the active text cursor. This
//! pass is read-only with respect to both the view and document model.
use super::*;
impl View {
    pub(super) fn paint(&self, ui: &Ui, editor: &Editor, frame: &Pane<'_>, origin: Pos2) {
        let Pane {
            now,
            focused,
            pos,
            hovered,
            ..
        } = *frame;
        let Settings {
            area,
            line_nums,
            theme: t,
            zoom: z,
            matches,
            slash,
            ..
        } = frame.settings;
        let receives_input = frame.receives_input();
        let ctx = ui.ctx();
        let painter = ui.painter().with_clip_rect(area);
        let x = origin.x;
        let mut number = self
            .rows
            .first()
            .and_then(|r| editor.buf.line_number(r.row.start));
        if self.source && line_nums {
            painter.vline(x - 12., area.y_range(), Stroke::new(1., t.border));
        }
        for placed in &self.rows {
            if placed.origin.y > area.bottom() || placed.bottom() < area.top() {
                continue;
            }
            let r = &placed.row;
            if self.source && line_nums {
                let active = r.has(editor.sel.head);
                let n = number.map_or_else(|| "…".into(), |n| n.to_string());
                painter.text(
                    pos2(x - 23., placed.origin.y + 12. * z),
                    Align2::RIGHT_CENTER,
                    n,
                    mono(12. * z),
                    if active { t.accent } else { t.muted },
                );
                if r.next > r.end {
                    number = number.map(|n| n + 1);
                }
            }
            r.draw(&painter, placed.origin, t, editor.sel.range(), matches);
            if !self.source
                && let Some(button) = r
                    .targets
                    .iter()
                    .find(|t| matches!(t.action, Action::Fold(_)))
            {
                let folded = editor.navigation.folded(r.start).is_some();
                if folded
                    || hovered
                        && pos.is_some_and(|at| at.y >= placed.origin.y && at.y < placed.bottom())
                {
                    let rect = button.rect.translate(placed.origin.to_vec2());
                    let hot = hovered && pos.is_some_and(|at| rect.contains(at));
                    if hot {
                        painter.rect_filled(rect, 6, t.hover);
                    }
                    glyph(
                        &painter,
                        rect.center(),
                        if folded {
                            ph::CARET_RIGHT
                        } else {
                            ph::CARET_DOWN
                        },
                        15.,
                        if hot || folded { t.accent } else { t.muted },
                    );
                }
            }
        }
        if editor.buf.is_empty() {
            label(
                &painter,
                origin + vec2(3., 14. * z),
                if self.source || !slash {
                    tr!("开始写作，或将文件拖到这里")
                } else {
                    tr!("开始写作，输入 / 插入内容，或将文件拖到这里")
                },
                font(16. * z),
                t.muted,
            );
        }
        if self.focused
            && focused
            && receives_input
            && let Some(mut caret) = self.caret(editor.sel.head)
            && area.intersects(caret)
        {
            caret.min.y += 1.;
            caret.max.y -= 1.;
            if editor.sel.empty()
                && (self.blink < 0. || (now - self.blink) % 1.1 < 0.64 || !self.ime.is_empty())
            {
                painter.vline(caret.left(), caret.y_range(), Stroke::new(1.65, t.accent));
            }
            if editor.sel.empty() {
                ctx.request_repaint_after(Duration::from_millis(220));
            }
            if !self.ime.is_empty() {
                let g = painter.layout_no_wrap(self.ime.clone(), font(16. * z), t.text);
                let r = Rect::from_min_size(caret.left_top(), g.size()).expand(2.);
                painter.rect_filled(r, 2, t.paper);
                painter.galley(caret.left_top(), g, t.text);
                painter.hline(r.x_range(), r.bottom(), Stroke::new(1., t.accent));
            }
            ctx.output_mut(|o| {
                o.ime = Some(egui::output::IMEOutput {
                    rect: area,
                    cursor_rect: caret,
                    purpose: IMEPurpose::Normal,
                    should_interrupt_composition: false,
                })
            });
        }
    }
}
