//! Window layout and overlay order. Individual components return a command.
use super::{Cmd, Menu, Rabbit, model, theme::*};
use eframe::egui::*;
use egui_phosphor::regular as ph;
use std::time::Instant;
mod colors;
mod dialogs;
mod header;
mod menu;
mod outline;
mod sidebar;
mod status;
mod width;

fn divider(p: &Painter, x: f32, y: f32, height: f32, color: Color32) {
    p.vline(x, y..=y + height, Stroke::new(1., color));
}
fn line(p: &Painter, r: Rect, color: Color32) {
    p.hline(r.x_range(), r.bottom() - 0.5, Stroke::new(1., color));
}
fn menu_at(m: Menu, r: Rect, right: bool) -> Cmd {
    let mut pos = if right {
        r.right_bottom()
    } else {
        r.left_bottom()
    };
    pos.y += 5.;
    Cmd::Menu(m, pos, right)
}

impl Rabbit {
    // Keep exactly one settings button (and update indicator) visible when
    // the sidebar collapses, without adding another row of controls.
    fn settings_button(&self, ui: &Ui, t: Palette, rect: Rect, in_header: bool) -> Option<Cmd> {
        let clicked = icon_button(
            ui,
            t,
            "settings",
            rect,
            ph::GEAR_SIX,
            tr!("偏好设置"),
            false,
        );
        if self.update_dot() {
            let center = rect.right_top() + vec2(-5., 5.);
            ui.painter()
                .circle_filled(center, 5.4, if in_header { t.paper } else { t.side });
            ui.painter().circle_filled(center, 3.8, t.error);
        }
        clicked.then_some(Cmd::Settings)
    }

    pub(super) fn reading_bar(&self, ui: &Ui, t: Palette, area: Rect) {
        let tab = self.tab();
        let (Some(reading), Some(stamp)) = (&tab.reading, tab.stamp) else {
            return;
        };
        let bytes = reading.bytes.load(std::sync::atomic::Ordering::Relaxed);
        let fraction = (bytes as f64 / stamp.len.max(1) as f64).min(1.);
        let r = bounds(area.left(), area.top(), area.width(), 40.);
        let p = ui.painter();
        p.rect_filled(r, 0, t.selected);
        p.rect_filled(
            bounds(r.left(), r.bottom() - 2., r.width() * fraction as f32, 2.),
            0,
            t.accent,
        );
        let width = (text_width(p, tr!("取消读取"), font(13.)) + 15.).max(70.);
        let cancel = bounds(r.right() - width - 11., r.top() + 5., width, 29.);
        let detail = if reading.cancelled() {
            tr!("正在停止读取…").to_owned()
        } else if area.width() >= 630. {
            msg!(
                "正在读取 {0}  ·  {1}%      可先编辑开头，读完后即可保存全文",
                model::size(stamp.len as usize),
                format_args!("{:.0}", fraction * 100.)
            )
        } else {
            msg!(
                "读取 {0}%   ·   可先编辑开头，读完后再保存",
                format_args!("{:.0}", fraction * 100.)
            )
        };
        glyph(
            p,
            pos2(r.left() + 24., r.center().y),
            ph::FILE_TEXT,
            18.,
            t.accent,
        );
        short(
            p,
            pos2(r.left() + 41., r.center().y),
            &detail,
            font(13.),
            t.ink,
            r.width() - width - 62.,
        );
        let response = hover(
            ui,
            "stop-reading",
            cancel,
            tr!("停止读取，已修改的开头将保留为独立摘录"),
        );
        if response.hovered() {
            p.rect_filled(cancel, 6, t.panel);
        }
        p.text(
            cancel.center(),
            Align2::CENTER_CENTER,
            tr!("取消读取"),
            font(13.),
            t.accent,
        );
        if response.clicked() {
            reading.cancel();
        }
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(90));
    }
    pub(super) fn external_bar(&self, ui: &Ui, t: Palette, area: Rect) -> Option<Cmd> {
        let r = bounds(area.left(), area.top(), area.width(), 44.);
        let p = ui.painter();
        p.rect_filled(r, 0, t.selected);
        let removed = self.tab().external == Some(None);
        let msg = if removed {
            tr!("文件已移动或暂时无法访问")
        } else {
            tr!("磁盘上的文档已更改")
        };
        glyph(
            p,
            pos2(r.left() + 25., r.center().y),
            ph::INFO,
            18.,
            t.accent,
        );

        let mut right = r.right() - 15.;
        for (label, action) in [
            (tr!("暂时忽略"), Cmd::Keep),
            (tr!("另存为…"), Cmd::SaveAs),
            (tr!("重新加载"), Cmd::Reload),
            (tr!("比较合并"), Cmd::Compare),
        ] {
            if removed && matches!(action, Cmd::Reload | Cmd::Compare) {
                continue;
            }
            let width = (text_width(p, label, font(13.)) + 18.).clamp(65., (r.width() - 150.) / 4.);
            let rect = bounds(right - width, r.top() + 7., width, 30.);
            right -= width + 6.;
            let response = hover(ui, ("file-change", label), rect, label);
            let primary = matches!(action, Cmd::Compare);
            if primary {
                p.rect_filled(rect, 6, t.button);
            } else if response.hovered() {
                p.rect_filled(rect, 6, t.panel);
            }
            let color = if primary { Color32::WHITE } else { t.accent };
            let offset = ((rect.width() - text_width(p, label, font(13.))) * 0.5).max(6.);
            short(
                p,
                rect.left_center() + vec2(offset, 0.),
                label,
                font(13.),
                color,
                rect.width() - 12.,
            );
            if response.clicked() {
                return Some(action);
            }
        }
        let notice = bounds(r.left() + 43., r.top(), right - r.left() - 45., r.height());
        ui.interact(
            notice,
            ui.scope_id().with("external-change"),
            Sense::hover(),
        )
        .on_hover_text(msg);
        short(
            p,
            notice.left_center(),
            msg,
            font(14.),
            t.ink,
            notice.width(),
        );
        None
    }
    pub(super) fn sidebar_visible(&self, screen: Rect) -> bool {
        self.prefs.sidebar && !self.window.focus_mode && screen.width() >= 830.
    }

    pub(super) fn chrome(&mut self, ui: &mut Ui, t: Palette) -> (Rect, Option<Cmd>) {
        let full = ui.max_rect();
        let p = ui.painter().clone();
        p.rect_filled(full, 0, t.paper);
        let mut cmd = None;
        let side = self.sidebar_visible(full);
        let sw = if side {
            self.prefs.sidebar_width.min(full.width() - 596.)
        } else {
            0.
        };
        let status_height = if self.window.focus_mode { 0. } else { 33. };
        let main = Rect::from_min_max(pos2(full.left() + sw, full.top()), full.max);
        if side {
            cmd = self
                .sidebar(ui, t, bounds(full.left(), full.top(), sw, full.height()))
                .or(cmd);
        }
        let head = if self.window.focus_mode { 0. } else { 57. };
        let toolbar = if !self.window.focus_mode && self.prefs.toolbar {
            45.
        } else {
            0.
        };
        if !self.window.focus_mode {
            cmd = self
                .header(
                    ui,
                    t,
                    bounds(main.left(), main.top(), main.width(), head),
                    side,
                )
                .or(cmd);
            if toolbar > 0. {
                cmd = self
                    .format_bar(
                        ui,
                        t,
                        bounds(main.left(), main.top() + head, main.width(), toolbar),
                    )
                    .or(cmd);
            }
            cmd = self
                .status(
                    ui,
                    t,
                    bounds(
                        main.left(),
                        main.bottom() - status_height,
                        main.width(),
                        status_height,
                    ),
                )
                .or(cmd);
        } else {
            let r = bounds(main.right() - 52., main.top() + 13., 32., 32.);
            if icon_button(
                ui,
                t,
                "exit-focus",
                r,
                ph::CORNERS_IN,
                &Cmd::Focus.tip(tr!("退出专注模式")),
                false,
            ) {
                cmd = Some(Cmd::Focus);
            }
        }
        let area = bounds(
            main.left(),
            main.top() + head + toolbar,
            main.width(),
            main.height() - head - toolbar - status_height,
        );
        (area, cmd)
    }
}
impl Rabbit {
    pub(super) fn overlays(&mut self, ui: &mut Ui, t: Palette, area: Rect) {
        if self.overlays.dialog.is_none() && self.workspace.visible {
            let dialog = self.file_dialog();
            if let Some(location) =
                self.workspace
                    .show(ui, t, self.interactive, self.session.tabs(), &dialog)
            {
                self.go_result(location);
            } else if !self.workspace.visible {
                self.tab_mut().view.focused = true;
            }
        }
        use super::overlays::Modal;
        if self.overlays.modal(self.volumes.visible) == Some(Modal::Commands)
            && let Some(mut picker) = self.overlays.commands.take()
        {
            let context = super::commands::Context {
                tab: self.tab(),
                prefs: &self.prefs,
                loads_images: self.loads_images(),
            };
            let (close, selected) = picker.show(context, t, ui);
            if !close {
                self.overlays.commands = Some(picker);
            } else if let Some(cmd) = selected {
                self.apply(cmd);
            }
        }
        self.menu_popup(ui, t);
        self.show_batch(ui, t);
        match self.overlays.modal(self.volumes.visible) {
            Some(Modal::Print) => self.show_print(ui, t),
            Some(Modal::Link) => self.show_link(ui, t),
            Some(Modal::Gallery) => self.show_gallery(ui, t),
            Some(Modal::Viewer) => self.show_viewer(ui, t),
            Some(Modal::Volumes) => self.show_volumes(ui, t),
            Some(Modal::Commands | Modal::Dialog) | None => {}
        }
        self.standard_dialog(ui, t);
        if self.overlays.dialog.is_some() {
            return;
        }
        if self
            .overlays
            .toast
            .as_ref()
            .is_some_and(|n| n.until <= Instant::now())
        {
            self.overlays.toast = None;
        }
        if let Some(toast) = &self.overlays.toast {
            let p = ui.painter();
            let g = p.layout(
                toast.text.clone(),
                font(13.5),
                t.paper,
                (area.width() - 80.).clamp(80., 540.),
            );
            let rect = Rect::from_center_size(
                pos2(area.center().x, area.bottom() - 36. - g.size().y * 0.5),
                g.size() + vec2(30., 18.),
            );
            p.rect_filled(rect, 9, t.ink);
            p.galley(rect.min + vec2(15., 9.), g, t.paper);
        }
    }
}
