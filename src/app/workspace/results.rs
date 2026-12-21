//! Result navigation and painting share the same virtual row geometry.
use super::{Item, Location, Source, Workspace};
use crate::app::theme::*;
use eframe::egui::*;
use egui_phosphor::regular as ph;

impl Workspace {
    fn row(ui: &mut Ui, t: Palette, item: &Item, selected: bool, row_h: f32) -> bool {
        let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), row_h), Sense::click());
        let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
        let p = ui.painter();
        if selected || resp.hovered() {
            p.rect_filled(
                r.shrink2(vec2(1., 1.5)),
                8,
                if selected { t.selected } else { t.hover },
            );
        }
        let accent = if selected { t.accent } else { t.minor };
        glyph(
            p,
            pos2(r.left() + 22., r.center().y),
            ph::FILE_TEXT,
            20.,
            accent,
        );
        let x = r.left() + 43.;
        let right = r.right() - 15.;
        let y = r.top() + 17.;
        let title = if item.edited {
            format!("{}   •", item.title)
        } else {
            item.title.clone()
        };
        let suffix = if let Some(preview) = &item.preview {
            msg!("第 {0} 行", preview.line)
        } else if matches!(item.location.source, Source::Open { .. }) {
            tr!("已打开").into()
        } else {
            String::new()
        };
        let title_width = (right - x - 100.).max(60.);
        let name_width = p
            .layout_no_wrap(title.clone(), bold(14.), t.text)
            .size()
            .x
            .min(title_width);
        short(
            p,
            pos2(x, y),
            &title,
            bold(14.),
            if selected { t.accent } else { t.ink },
            title_width,
        );
        p.text(
            pos2(right, y),
            Align2::RIGHT_CENTER,
            suffix,
            font(12.),
            t.minor,
        );
        if let (Some(preview), Some((_, value))) = (&item.preview, &item.location.found) {
            if !item.folder.is_empty() && title_width > name_width + 42. {
                short(
                    p,
                    pos2(x + name_width + 15., y),
                    &item.folder,
                    font(12.),
                    t.muted,
                    title_width - name_width - 15.,
                );
            }
            let mut job = text::LayoutJob::default();
            let fmt = |c| TextFormat::simple(font(14.), c);
            job.append(&preview.before, 0., fmt(t.text));
            job.append(
                value,
                0.,
                TextFormat {
                    background: t.found,
                    ..fmt(t.ink)
                },
            );
            job.append(&preview.after, 0., fmt(t.text));
            job.wrap.max_rows = 1;
            job.wrap.max_width = (right - x).max(20.);
            job.wrap.break_anywhere = true;
            let galley = p.layout_job(job);
            p.galley(pos2(x, r.top() + 31.), galley, t.text);
        } else {
            let place = if !item.folder.is_empty() {
                item.folder.as_str()
            } else if matches!(item.location.source, Source::Open { .. }) {
                tr!("当前窗口")
            } else {
                tr!("文件夹根目录")
            };
            short(p, pos2(x, y + 21.), place, font(12.5), t.muted, right - x);
        }

        resp.clicked()
    }

    pub(super) fn results(
        &mut self,
        ui: &mut Ui,
        t: Palette,
        width: f32,
        height: f32,
    ) -> Option<Location> {
        let mut choice = None;
        let busy = self.worker.is_some() || self.due.is_some();
        let (up, down, enter) = ui.input(|i| {
            (
                i.key_pressed(Key::ArrowUp),
                i.key_pressed(Key::ArrowDown),
                i.key_pressed(Key::Enter),
            )
        });
        let n = self.items.len();
        let row_h = 57.;
        if n > 0 {
            if up || down {
                self.selected = (self.selected + if up { n - 1 } else { 1 }) % n;
                self.scroll = Some(
                    ((self.selected as f32 + 0.5) * row_h - height / 2.)
                        .clamp(0., (n as f32 * row_h - height).max(0.)),
                );
            }
            if enter || self.enter {
                choice = Some(self.items[self.selected.min(n - 1)].location.clone());
            }
        } else if enter && busy {
            self.enter = true;
            self.focus = true;
        }
        if n == 0 {
            let (r, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
            let msg = self.error.as_deref().unwrap_or(if busy {
                tr!("正在查找…")
            } else if self.root.is_none() {
                tr!("已打开的文稿中没有匹配项")
            } else {
                tr!("没有找到匹配的文稿")
            });
            ui.painter().text(
                r.center(),
                Align2::CENTER_CENTER,
                msg,
                font(15.),
                if self.error.is_some() {
                    t.error
                } else {
                    t.minor
                },
            );
        } else {
            let mut area = ScrollArea::vertical()
                .id_salt("folder-results")
                .max_height(height)
                .min_scrolled_height(height)
                .auto_shrink([false, false]);
            if let Some(y) = self.scroll.take() {
                area = area.vertical_scroll_offset(y);
            }
            area.show_rows(ui, row_h, n, |ui, rows| {
                for i in rows {
                    let item = &self.items[i];
                    if Self::row(ui, t, item, self.selected == i, row_h) {
                        choice = Some(item.location.clone());
                    }
                }
            });
        }
        choice
    }
}
