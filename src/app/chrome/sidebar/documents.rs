//! The recent-file toggle takes effect after the current list is painted.
use crate::app::{Cmd, Session, WindowState, model, theme::*};
use eframe::egui::*;
use egui_phosphor::regular as ph;
use std::path::PathBuf;

fn actions(ui: &Ui, t: Palette, area: Rect, dy: f32, window: &mut WindowState) -> Option<Cmd> {
    let left = area.left();
    let right = area.right();
    let p = ui.painter();
    let mut cmd = None;
    let recent = window.show_recent;
    short(
        p,
        pos2(left + 4., dy),
        if recent {
            tr!("最近打开")
        } else {
            tr!("已打开")
        },
        bold(12.5),
        t.muted,
        area.width() - 88.,
    );
    if icon_button(
        ui,
        t,
        "recent-toggle",
        bounds(right - 24., dy - 12., 26., 25.),
        if recent {
            ph::FILES
        } else {
            ph::CLOCK_COUNTER_CLOCKWISE
        },
        if recent {
            tr!("返回打开的文档")
        } else {
            tr!("最近打开")
        },
        recent,
    ) {
        window.show_recent = !recent;
        window.tab_scroll = 0.;
    }
    if icon_button(
        ui,
        t,
        "workspace-switch",
        bounds(right - 78., dy - 12., 26., 25.),
        ph::FILES,
        &Cmd::Workspace(false).tip(tr!("按文件名查找")),
        false,
    ) {
        cmd = Some(Cmd::Workspace(false));
    }
    if icon_button(
        ui,
        t,
        "workspace-find",
        bounds(right - 51., dy - 12., 26., 25.),
        ph::MAGNIFYING_GLASS,
        &Cmd::Workspace(true).tip(tr!("跨文件搜索正文")),
        false,
    ) {
        cmd = Some(Cmd::Workspace(true));
    }
    cmd
}

pub(super) fn show(
    ui: &Ui,
    t: Palette,
    area: Rect,
    dy: f32,
    window: &mut WindowState,
    session: &Session,
    paths: &[PathBuf],
) -> (f32, Option<Cmd>) {
    let recent = window.show_recent;
    let mut cmd = actions(ui, t, area, dy, window);
    let left = area.left();
    let w = area.width();
    let count = if recent {
        paths.len()
    } else {
        session.tabs().len()
    };
    let height = (count.max(1) as f32 * 37.).min((area.height() * 0.26).max(74.));
    let list = bounds(left - 4., dy + 19., w + 8., height);
    if ui.rect_contains_pointer(list) {
        window.tab_scroll -= ui.input(|i| i.smooth_scroll_delta.y);
    }
    window.tab_scroll = window
        .tab_scroll
        .clamp(0., (count as f32 * 37. - height).max(0.));
    let lp = ui.painter().with_clip_rect(list);
    if count == 0 {
        label(
            &lp,
            pos2(left + 4., list.center().y),
            tr!("还没有最近的文件"),
            font(13.),
            t.muted,
        );
    }
    for i in 0..count {
        let rect = bounds(
            list.left(),
            list.top() + i as f32 * 37. - window.tab_scroll,
            list.width(),
            35.,
        );
        if !list.intersects(rect) {
            continue;
        }
        let current = !recent && session.active_index() == i;
        let path = if recent { paths.get(i) } else { None };
        let (title, tip, changed) = if let Some(path) = path {
            (model::file_name(path), path.display().to_string(), false)
        } else {
            let tab = &session.tabs()[i];
            (tab.title.clone(), tab.info(), tab.edit.dirty())
        };
        let close =
            Rect::from_center_size(pos2(rect.right() - 17., rect.center().y), vec2(22., 23.));
        let resp = hover(
            ui,
            ("file", i),
            Rect::from_min_max(rect.min, pos2(close.left(), rect.bottom())).intersect(list),
            &tip,
        );
        let over = ui.rect_contains_pointer(rect.intersect(list));
        if current || over {
            lp.rect_filled(rect, 7, if current { t.selected } else { t.hover });
        }
        let color = if current { t.accent } else { t.minor };
        glyph(
            &lp,
            pos2(rect.left() + 19., rect.center().y),
            if recent {
                ph::CLOCK_COUNTER_CLOCKWISE
            } else {
                ph::FILE_TEXT
            },
            18.,
            color,
        );
        short(
            &lp,
            pos2(rect.left() + 36., rect.center().y),
            &title,
            if current { bold(14.) } else { font(14.) },
            if current { t.accent } else { t.text },
            rect.width() - 68.,
        );
        if changed && !over {
            lp.circle_filled(close.center(), 3.5, t.accent);
        }
        if !recent && over {
            let click = hover(ui, ("close", i), close.intersect(list), tr!("关闭此文档"));
            if click.hovered() {
                lp.rect_filled(close, 5, t.paper);
            }
            glyph(&lp, close.center(), ph::X, 13., color);
            if click.clicked() {
                cmd = Some(Cmd::Close(i));
            }
        }
        if resp.clicked() {
            cmd = Some(if let Some(path) = path {
                Cmd::Load(path.clone())
            } else {
                Cmd::Switch(i)
            });
        }
        if resp.middle_clicked() && !recent {
            cmd = Some(Cmd::Close(i));
        }
    }
    (list.bottom() + 21., cmd)
}
