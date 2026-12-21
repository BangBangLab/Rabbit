//! Status bar and progress controls for background tasks.
use super::{divider, menu_at, model};
use crate::app::reports;
use crate::app::{Cmd, Menu, Rabbit, theme::*};
use eframe::egui::*;
use egui_phosphor::regular as ph;
impl Rabbit {
    pub(super) fn status(&self, ui: &Ui, t: Palette, r: Rect) -> Option<Cmd> {
        let (x, progress) = self.progress_status(ui, t, r);
        let width_space = if r.width() >= 725. {
            (text_width(ui.painter(), tr!("正文宽度"), font(12.)) + 48.).max(102.)
        } else {
            36.
        };
        self.document_status(ui.painter(), t, r, x, width_space);
        self.display_controls(ui, t, r, width_space).or(progress)
    }

    fn progress_status(&self, ui: &Ui, t: Palette, r: Rect) -> (f32, Option<Cmd>) {
        let tab = self.tab();
        let edit = &tab.edit;
        let p = ui.painter();
        let mut cmd = None;
        p.hline(r.x_range(), r.top(), Stroke::new(1., t.border));
        let y = r.center().y;
        let mut x = r.left() + 18.;
        let active_pdf = self
            .loading
            .iter()
            .find_map(|job| Some((&job.path, job.pdf.as_ref()?)));
        let (state, color) = if edit.buf.failed() {
            (tr!("读取失败").to_owned(), t.error)
        } else if edit.buf.bad_encoding() {
            (tr!("编码错误 · 只读").to_owned(), t.error)
        } else if tab.saving {
            (tr!("正在保存").into(), t.accent)
        } else if let Some((_, progress)) = active_pdf {
            (reports::describe(progress.stage()), t.accent)
        } else if let Some(progress) = &self.packing {
            (progress.label(), t.accent)
        } else if let Some((label, _)) = self.volumes.status() {
            (label, t.accent)
        } else if self.batch.running.is_some() {
            (
                msg!(
                    "转换 {0}/{1}",
                    self.batch.reports.len(),
                    self.batch.sources.len()
                ),
                t.accent,
            )
        } else if self.jobs.has_files() {
            (tr!("处理中…").into(), t.accent)
        } else if edit.buf.indexed() < 1. {
            (
                msg!(
                    "索引 {0}%",
                    format_args!("{:.0}", edit.buf.indexed() * 100.)
                ),
                t.accent,
            )
        } else if edit.dirty() && tab.draft_failed {
            (tr!("暂存失败").into(), t.error)
        } else if edit.dirty() && tab.protected == Some(edit.revision) {
            (tr!("已暂存").into(), t.marker)
        } else if edit.dirty() {
            (tr!("未保存").into(), t.marker)
        } else if tab.demo {
            (tr!("示例文档").into(), t.accent)
        } else if tab.file.is_none() {
            (tr!("新文档").into(), t.muted)
        } else {
            (tr!("已保存").into(), t.ok)
        };
        p.circle_filled(pos2(x, y), 3.3, color);
        x += 11.;
        if let Some((path, progress)) = active_pdf
            && !edit.buf.failed()
            && !edit.buf.bad_encoding()
            && !tab.saving
        {
            let state = p.text(pos2(x, y), Align2::LEFT_CENTER, &state, font(12.), t.accent);
            let tip = msg!("{0}  ·  查看转换记录", model::file_name(path));
            if hover(ui, "pdf-status", state.expand2(vec2(3., 4.)), &tip).clicked() {
                cmd = Some(Cmd::Reports);
            }
            let cancel = bounds(
                state.right() + 6.,
                y - 11.,
                text_width(p, tr!("取消"), font(12.)) + 12.,
                22.,
            );
            if progress.stage() != rabbit_markdown::convert::pdf::PdfStage::Cancelled {
                let resp = hover(
                    ui,
                    "cancel-import",
                    cancel,
                    &msg!("取消导入 {0}", model::file_name(path)),
                );
                if resp.hovered() {
                    p.rect_filled(cancel, 5, t.hover);
                }
                p.text(
                    cancel.center(),
                    Align2::CENTER_CENTER,
                    tr!("取消"),
                    font(12.),
                    t.minor,
                );
                if resp.clicked() {
                    progress.cancel();
                }
            }
            x = cancel.right() + 13.;
        } else if let Some(progress) = &self.packing
            && !tab.saving
            && edit.buf.writable()
        {
            let label = p.text(pos2(x, y), Align2::LEFT_CENTER, &state, font(12.), t.accent);
            x = label.right() + 15.;
            if progress.cancellable() {
                let cancel = bounds(
                    label.right() + 6.,
                    y - 11.,
                    text_width(p, tr!("取消"), font(12.)) + 12.,
                    22.,
                );
                let resp = hover(ui, "cancel-bundle", cancel, tr!("取消打包"));
                if resp.hovered() {
                    p.rect_filled(cancel, 5, t.hover);
                }
                p.text(
                    cancel.center(),
                    Align2::CENTER_CENTER,
                    tr!("取消"),
                    font(12.),
                    t.minor,
                );
                if resp.clicked() {
                    progress.cancel();
                }
                x = cancel.right() + 12.;
            }
        } else if self.volumes.running.is_some() && !tab.saving && edit.buf.writable() {
            let label = p.text(pos2(x, y), Align2::LEFT_CENTER, &state, font(12.), t.accent);
            if hover(
                ui,
                "volume-status",
                label.expand2(vec2(3., 4.)),
                tr!("查看分卷进度或取消"),
            )
            .clicked()
            {
                cmd = Some(Cmd::Volumes);
            }
            x = label.right() + 18.;
        } else {
            x = p
                .text(pos2(x, y), Align2::LEFT_CENTER, &state, font(12.), t.minor)
                .right()
                + 18.;
        }

        (x, cmd)
    }

    fn document_status(&self, p: &Painter, t: Palette, r: Rect, mut x: f32, width_space: f32) {
        let tab = self.tab();
        let edit = &tab.edit;
        let y = r.center().y;
        let limit = r.right()
            - width_space
            - if r.width() > 595. {
                316. + (text_width(p, tr!(tab.encoding.name()), font(12.)) - 54.).max(0.)
            } else {
                169.
            };
        let mut text = |s: &str| {
            if x + text_width(p, s, font(12.)) > limit {
                return;
            }
            x = p
                .text(pos2(x, y), Align2::LEFT_CENTER, s, font(12.), t.minor)
                .right()
                + 18.;
        };
        let cur = edit.current();
        let ln = edit
            .buf
            .line_number(edit.sel.head)
            .map_or_else(|| "…".into(), |v| v.to_string());
        let col = edit.buf.text(cur.start..edit.sel.head).chars().count() + 1;
        let pos = msg!("行 {0}    列 {1}", ln, col);
        text(&pos);
        if r.width() > 655. {
            let count = if !edit.sel.empty() && edit.sel.range().len() <= 128 * 1024 {
                let n = edit
                    .selected()
                    .chars()
                    .filter(|c| !c.is_whitespace())
                    .count();
                msg!("已选 {0} 字", n)
            } else if !edit.sel.empty() {
                msg!("已选 {0}", model::size(edit.sel.range().len()))
            } else if let Some((_, n)) = tab.count {
                msg!("{0} 字", n)
            } else {
                model::size(edit.buf.len())
            };
            text(&count);
        }
        if r.width() > 905.
            && edit.buf.len() > 1024 * 1024
            && let Some(n) = edit.buf.line_count()
        {
            text(&msg!("{0} 行", n));
        }
    }

    fn display_controls(&self, ui: &Ui, t: Palette, r: Rect, width_space: f32) -> Option<Cmd> {
        let tab = self.tab();
        let edit = &tab.edit;
        let p = ui.painter();
        let y = r.center().y;
        let mut cmd = None;
        let right = r.right() - 13.;
        let focus = bounds(right - 29., y - 13., 27., 26.);
        if icon_button(
            ui,
            t,
            "focus",
            focus,
            ph::CORNERS_OUT,
            &Cmd::Focus.tip(tr!("专注模式")),
            false,
        ) {
            cmd = Some(Cmd::Focus);
        }
        let zoom = bounds(focus.left() - 87., y - 13., 60., 26.);
        let resp = hover(ui, "zoom", zoom, tr!("调整缩放  Ctrl + 滚轮"));
        p.text(
            zoom.center(),
            Align2::CENTER_CENTER,
            format!("{}%", self.prefs.zoom),
            font(12.),
            if resp.hovered() { t.accent } else { t.minor },
        );
        if resp.clicked() {
            cmd = Some(menu_at(Menu::Zoom, zoom, true));
        }
        for (delta, x, ic) in [
            (-1, zoom.left() - 7., ph::MINUS),
            (1, zoom.right() + 7., ph::PLUS),
        ] {
            let rect = Rect::from_center_size(pos2(x, y), vec2(21., 22.));
            let resp = hover(
                ui,
                ("zoom-button", delta),
                rect,
                if delta < 0 {
                    tr!("缩小")
                } else {
                    tr!("放大")
                },
            );
            glyph(
                p,
                rect.center(),
                ic,
                13.,
                if resp.hovered() { t.accent } else { t.minor },
            );
            if resp.clicked() {
                cmd = Some(Cmd::Zoom(delta));
            }
        }
        let width_right = if r.width() > 595. {
            divider(p, zoom.left() - 32., y - 7., 14., t.border);
            let encoding = p.text(
                pos2(zoom.left() - 48., y),
                Align2::RIGHT_CENTER,
                format!(
                    "{}     {}",
                    tr!(tab.encoding.name()),
                    if edit.newline == "\r\n" { "CRLF" } else { "LF" }
                ),
                font(12.),
                t.muted,
            );
            let resp = hover(
                ui,
                "status-encoding",
                encoding.expand2(vec2(4., 6.)),
                tr!("选择编码重新打开，或以其他编码另存为"),
            );
            if resp.hovered() {
                p.hline(
                    encoding.x_range(),
                    encoding.bottom() + 2.,
                    Stroke::new(1., t.accent),
                );
            }
            if resp.clicked() {
                cmd = Some(menu_at(Menu::Encoding, encoding, true));
            }
            divider(p, encoding.left() - 14., y - 7., 14., t.border);
            encoding.left() - 23.
        } else {
            zoom.left() - 23.
        };
        let width_button = bounds(width_right - width_space, y - 13., width_space - 5., 26.);
        let response = hover(
            ui,
            "status-body-width",
            width_button,
            tr!("调整正文宽度，独立于文字缩放"),
        );
        let open = self
            .overlays
            .menu
            .is_some_and(|m| m.kind == Menu::BodyWidth);
        let color = if open || response.hovered() {
            t.accent
        } else {
            t.minor
        };
        if open || response.hovered() {
            p.rect_filled(width_button, 5, if open { t.selected } else { t.hover });
        }
        glyph(
            p,
            pos2(width_button.left() + 15., y),
            ph::ARROWS_HORIZONTAL,
            16.,
            color,
        );
        if width_space > 40. {
            let name = match self.prefs.body_width {
                crate::app::width::Width::Percent(n) => msg!("宽度 {0}%", n),
                _ => tr!("正文宽度").to_string(),
            };
            label(
                p,
                pos2(width_button.left() + 28., y),
                &name,
                font(12.),
                color,
            );
        }
        if response.clicked() {
            cmd = Some(menu_at(Menu::BodyWidth, width_button, true));
        }

        cmd
    }
}
