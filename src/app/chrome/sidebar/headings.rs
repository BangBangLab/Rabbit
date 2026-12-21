//! Visible outline rows and drag targets for one tab.
use super::super::outline;
use crate::app::{Cmd, Tab, theme::*};
use eframe::egui::*;
use egui_phosphor::regular as ph;

pub(super) fn show(ui: &Ui, t: Palette, area: Rect, line_y: f32, tab: &mut Tab) -> Option<Cmd> {
    let left = area.left();
    let right = area.right();
    let w = area.width();
    let p = ui.painter();
    let mut cmd = None;
    p.hline(left..=right, line_y, Stroke::new(1., t.border));
    let outline = bounds(
        left - 4.,
        line_y + 47.,
        w + 8.,
        (area.bottom() - line_y - 109.).max(10.),
    );
    short(
        p,
        pos2(left + 4., line_y + 26.),
        if tab.edit.syntax.truncated && tab.edit.indexed_full {
            tr!("文档大纲 · 部分")
        } else {
            tr!("文档大纲")
        },
        bold(12.5),
        t.muted,
        w - 38.,
    );
    if icon_button(
        ui,
        t,
        "outline-jump",
        bounds(right - 24., line_y + 13., 26., 26.),
        ph::LIST_DASHES,
        &Cmd::Commands(true).tip(tr!("搜索标题")),
        false,
    ) {
        cmd = Some(Cmd::Commands(true));
    }
    let heads = &tab.edit.syntax.headings;
    let oh = 33.;
    if ui.rect_contains_pointer(outline) {
        tab.outline_scroll -= ui.input(|i| i.smooth_scroll_delta.y);
    }
    let max = (heads.len() as f32 * oh - outline.height()).max(0.);
    let at = tab.view.outline_position(&tab.edit);
    let selected = heads.partition_point(|h| h.at <= at).saturating_sub(1);
    if tab.outline_active != selected {
        tab.outline_active = selected;
        let top = selected as f32 * oh;
        if top < tab.outline_scroll || top + oh > tab.outline_scroll + outline.height() {
            tab.outline_scroll = top - (outline.height() - oh) * 0.35;
        }
    }
    tab.outline_scroll = tab.outline_scroll.clamp(0., max);
    let clip = p.with_clip_rect(outline);
    if heads.is_empty() {
        let hint = clip.layout(
            tr!("添加标题，生成大纲").into(),
            font(13.),
            t.muted,
            w - 10.,
        );
        clip.galley(pos2(left + 5., outline.top() + 5.), hint, t.muted);
    }
    let first = (tab.outline_scroll / oh) as usize;
    let min_level = heads.iter().take(300).map(|h| h.level).min().unwrap_or(1);
    for (i, h) in heads
        .iter()
        .enumerate()
        .skip(first)
        .take((outline.height() / oh) as usize + 2)
    {
        let rect = bounds(
            outline.left(),
            outline.top() + i as f32 * oh - tab.outline_scroll,
            outline.width(),
            oh - 1.,
        );
        let hit = ui
            .interact(
                rect.intersect(outline),
                ui.scope_id().with(("heading", tab.id, i)),
                Sense::click_and_drag(),
            )
            .on_hover_cursor(CursorIcon::Grab)
            .on_hover_text(msg!("{0}\n点击跳转，拖到同级标题前后移动章节", h.label()));
        if hit.drag_started() {
            tab.outline_drag = Some((h.at, tab.edit.revision));
        }
        if hit.hovered() {
            clip.rect_filled(rect, 6, t.hover);
        }
        let indent = h.level.saturating_sub(min_level).min(4) as f32 * 12.;
        let x = left + 9. + indent;
        let active = i == selected;
        if active {
            clip.rect_filled(bounds(left, rect.center().y - 7.5, 3., 15.), 2, t.accent);
        } else if indent > 0. {
            clip.circle_filled(pos2(left + 9., rect.center().y), 1.8, t.border);
        }
        let title = if h.label().is_empty() {
            tr!("未命名标题")
        } else {
            h.label()
        };
        short(
            &clip,
            pos2(x, rect.center().y),
            title,
            if active { bold(13.5) } else { font(13.5) },
            if active { t.accent } else { t.minor },
            right - x - 1.,
        );
        if hit.clicked() {
            cmd = Some(Cmd::Jump(h.at));
        }
    }
    if max > 0. && ui.rect_contains_pointer(outline) {
        let h = (outline.height() * outline.height() / (max + outline.height())).max(24.);
        p.rect_filled(
            bounds(
                outline.right() - 3.,
                outline.top() + (outline.height() - h) * tab.outline_scroll / max,
                3.,
                h,
            ),
            2,
            t.border,
        );
    }
    if tab.outline_drag.is_some() {
        cmd = outline::drag(ui, t, tab, outline, oh, max).or(cmd);
    }
    cmd
}
