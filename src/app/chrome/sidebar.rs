//! Open documents, recent files, resizable outline and writing preferences.
mod documents;
mod headings;

use super::divider;
use crate::app::{Cmd, Rabbit, model, theme::*};
use eframe::egui::*;
use egui_phosphor::regular as ph;
use std::path::Path;

fn item_button(
    ui: &Ui,
    t: Palette,
    r: Rect,
    name: &str,
    symbol: &str,
    tip: &str,
    primary: bool,
) -> bool {
    let response = hover(ui, ("labeled", name), r, tip);
    let p = ui.painter();
    let color = if primary { Color32::WHITE } else { t.text };
    let bg = if primary {
        if response.hovered() {
            rgb(0x5947ca)
        } else {
            t.button
        }
    } else if response.hovered() {
        t.hover
    } else {
        t.panel
    };
    p.rect_filled(r, 7, bg);
    if !primary {
        stroke(p, r, 7, t.border);
    }
    let left = r.center().x - 24.;
    glyph(p, pos2(left + 6., r.center().y), symbol, 18., color);
    label(p, pos2(left + 21., r.center().y), name, font(14.), color);
    response.clicked()
}

fn header(
    ui: &Ui,
    t: Palette,
    area: Rect,
    logo: TextureId,
    root: Option<&Path>,
) -> (f32, Option<Cmd>) {
    let mut cmd = None;
    let p = ui.painter();
    let left = area.left();
    let right = area.right();
    let y = area.top();
    let w = area.width();
    p.image(
        logo,
        bounds(left + 2., y + 16., 30., 30.),
        bounds(0., 0., 1., 1.),
        Color32::WHITE,
    );
    label(p, pos2(left + 41., y + 30.5), "Rabbit", bold(21.), t.ink);
    if icon_button(
        ui,
        t,
        "side-toggle",
        bounds(right - 27., y + 16., 30., 30.),
        ph::SIDEBAR_SIMPLE,
        &Cmd::Sidebar.tip("收起侧栏"),
        false,
    ) {
        cmd = Some(Cmd::Sidebar);
    }
    let half = (w - 9.) * 0.5;
    if item_button(
        ui,
        t,
        bounds(left, y + 67., half, 35.),
        "新建",
        ph::PLUS,
        &Cmd::New.tip("新建文档"),
        true,
    ) {
        cmd = Some(Cmd::New);
    }
    if item_button(
        ui,
        t,
        bounds(left + half + 9., y + 67., half, 35.),
        "打开",
        ph::FOLDER_OPEN,
        &Cmd::Open.tip("打开文档或导入文件"),
        false,
    ) {
        cmd = Some(Cmd::Open);
    }
    let dy = y + if let Some(root) = root {
        let r = bounds(left - 3., y + 113., w + 6., 32.);
        let resp = hover(
            ui,
            "workspace-root",
            r,
            &format!(
                "{}\n{}",
                root.display(),
                Cmd::Workspace(false).tip("快速打开文稿")
            ),
        );
        if resp.hovered() {
            p.rect_filled(r, 7, t.hover);
        }
        glyph(
            p,
            pos2(r.left() + 18., r.center().y),
            ph::FOLDER_OPEN,
            18.,
            t.accent,
        );
        short(
            p,
            pos2(r.left() + 36., r.center().y),
            &model::file_name(root),
            font(14.),
            t.text,
            r.width() - 62.,
        );
        glyph(
            p,
            pos2(r.right() - 14., r.center().y),
            ph::CARET_RIGHT,
            13.,
            t.muted,
        );
        if resp.clicked() {
            cmd = Some(Cmd::Workspace(false));
        }
        165.
    } else {
        134.
    };
    (dy, cmd)
}

impl Rabbit {
    fn sidebar_footer(&self, ui: &Ui, t: Palette, area: Rect) -> Option<Cmd> {
        let mut cmd = None;
        let p = ui.painter();
        let left = area.left();
        let right = area.right();
        let fy = area.bottom() - 30.;
        p.hline(left..=right, fy - 24., Stroke::new(1., t.border));
        if icon_button(
            ui,
            t,
            "theme",
            bounds(left - 3., fy - 15., 30., 30.),
            if t.dark { ph::SUN } else { ph::MOON },
            if t.dark {
                "切换浅色主题"
            } else {
                "切换深色主题"
            },
            false,
        ) {
            cmd = Some(Cmd::Dark);
        }
        if icon_button(
            ui,
            t,
            "help",
            bounds(left + 34., fy - 15., 30., 30.),
            ph::QUESTION,
            &Cmd::Help.tip("帮助与快捷键"),
            false,
        ) {
            cmd = Some(Cmd::Help);
        }
        let settings = bounds(right - 25., fy - 15., 30., 30.);
        self.settings_button(ui, t, settings, false).or(cmd)
    }

    fn resize_sidebar(&mut self, ui: &Ui, t: Palette, r: Rect) {
        let edge = bounds(r.right() - 3., r.top(), 6., r.height());
        let resize = ui
            .interact(edge, ui.scope_id().with("resize-side"), Sense::drag())
            .on_hover_cursor(CursorIcon::ResizeHorizontal);
        if resize.hovered() || resize.dragged() {
            divider(ui.painter(), r.right(), r.top(), r.height(), t.accent);
        }
        if resize.drag_started() {
            self.window.resize_start = Some(r.width());
        }
        if resize.dragged()
            && let Some(start) = self.window.resize_start
        {
            self.prefs.sidebar_width =
                (start + resize.total_drag_delta().unwrap_or_default().x).clamp(186., 385.);
        }
        if resize.drag_stopped() {
            self.window.resize_start = None;
            self.persist();
        }
    }

    pub(super) fn sidebar(&mut self, ui: &mut Ui, t: Palette, r: Rect) -> Option<Cmd> {
        let p = ui.painter();
        p.rect_filled(r, 0, t.side);
        divider(p, r.right() - 0.5, r.top(), r.height(), t.border);

        let area = r.shrink2(vec2(16., 0.));
        let (top, mut cmd) = header(ui, t, area, self.logo.id(), self.workspace.root.as_deref());
        let (line_y, document) = documents::show(
            ui,
            t,
            area,
            top,
            &mut self.window,
            &self.session,
            &self.prefs.recent,
        );
        cmd = document.or(cmd);
        cmd = headings::show(ui, t, area, line_y, self.tab_mut()).or(cmd);
        cmd = self.sidebar_footer(ui, t, area).or(cmd);
        self.resize_sidebar(ui, t, r);
        cmd
    }
}
