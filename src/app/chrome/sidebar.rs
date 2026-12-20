//! Open documents, recent files, resizable outline and writing preferences.
use super::{divider, menu_at, model, outline};
use crate::app::{Cmd, Menu, Rabbit, theme::*};
use eframe::egui::*;
use egui_phosphor::regular as ph;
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

impl Rabbit {
    pub(super) fn sidebar(&mut self, ui: &mut Ui, t: Palette, r: Rect) -> Option<Cmd> {
        let mut cmd = None;
        let p = ui.painter().clone();
        p.rect_filled(r, 0, t.side);
        divider(&p, r.right() - 0.5, r.top(), r.height(), t.border);
        let left = r.left() + 16.;
        let right = r.right() - 16.;
        let y = r.top();
        let w = right - left;
        p.image(
            self.logo.id(),
            bounds(left + 2., y + 16., 30., 30.),
            bounds(0., 0., 1., 1.),
            Color32::WHITE,
        );
        label(&p, pos2(left + 41., y + 30.5), "Rabbit", bold(21.), t.ink);
        if icon_button(
            ui,
            t,
            "side-toggle",
            bounds(right - 27., y + 16., 30., 30.),
            ph::SIDEBAR_SIMPLE,
            "收起侧栏  Ctrl + \\",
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
            "新建文档  Ctrl + N",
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
            "打开文档或导入文件  Ctrl + O",
            false,
        ) {
            cmd = Some(Cmd::Open);
        }
        let dy = y + if let Some(root) = &self.workspace.root {
            let r = bounds(left - 3., y + 113., w + 6., 32.);
            let resp = hover(
                ui,
                "workspace-root",
                r,
                &format!("{}\n快速打开文稿  Ctrl + Shift + E", root.display()),
            );
            if resp.hovered() {
                p.rect_filled(r, 7, t.hover);
            }
            glyph(
                &p,
                pos2(r.left() + 18., r.center().y),
                ph::FOLDER_OPEN,
                18.,
                t.accent,
            );
            short(
                &p,
                pos2(r.left() + 36., r.center().y),
                &model::file_name(root),
                font(14.),
                t.text,
                r.width() - 62.,
            );
            glyph(
                &p,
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
        let recent = self.show_recent;
        label(
            &p,
            pos2(left + 4., dy),
            if recent { "最近打开" } else { "已打开" },
            bold(12.5),
            t.muted,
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
                "返回打开的文档"
            } else {
                "最近打开"
            },
            recent,
        ) {
            self.show_recent = !recent;
            self.tab_scroll = 0.;
        }
        if icon_button(
            ui,
            t,
            "workspace-switch",
            bounds(right - 78., dy - 12., 26., 25.),
            ph::FILES,
            "按文件名查找  Ctrl + Shift + E",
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
            "跨文件搜索正文  Ctrl + Shift + F",
            false,
        ) {
            cmd = Some(Cmd::Workspace(true));
        }
        let count = if recent {
            self.prefs.recent.len()
        } else {
            self.tabs.len()
        };
        let height = (count.max(1) as f32 * 37.).min((r.height() * 0.26).max(74.));
        let list = bounds(left - 4., dy + 19., w + 8., height);
        if ui.rect_contains_pointer(list) {
            self.tab_scroll -= ui.input(|i| i.smooth_scroll_delta.y);
        }
        self.tab_scroll = self
            .tab_scroll
            .clamp(0., (count as f32 * 37. - height).max(0.));
        let lp = p.with_clip_rect(list);
        if count == 0 {
            label(
                &lp,
                pos2(left + 4., list.center().y),
                "还没有最近的文件",
                font(13.),
                t.muted,
            );
        }
        for i in 0..count {
            let rect = bounds(
                list.left(),
                list.top() + i as f32 * 37. - self.tab_scroll,
                list.width(),
                35.,
            );
            if !list.intersects(rect) {
                continue;
            }
            let current = !recent && self.active == i;
            let (title, tip, changed) = if recent {
                let path = &self.prefs.recent[i];
                (model::file_name(path), path.display().to_string(), false)
            } else {
                let tab = &self.tabs[i];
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
                let click = hover(ui, ("close", i), close.intersect(list), "关闭此文档");
                if click.hovered() {
                    lp.rect_filled(close, 5, t.paper);
                }
                glyph(&lp, close.center(), ph::X, 13., color);
                if click.clicked() {
                    cmd = Some(Cmd::Close(i));
                }
            }
            if resp.clicked() {
                cmd = Some(if recent {
                    Cmd::Load(self.prefs.recent[i].clone())
                } else {
                    Cmd::Switch(i)
                });
            }
            if resp.middle_clicked() && !recent {
                cmd = Some(Cmd::Close(i));
            }
        }
        let line_y = list.bottom() + 21.;
        p.hline(left..=right, line_y, Stroke::new(1., t.border));
        let outline = bounds(
            left - 4.,
            line_y + 47.,
            w + 8.,
            (r.bottom() - line_y - 109.).max(10.),
        );
        label(
            &p,
            pos2(left + 4., line_y + 26.),
            if self.tab().edit.syntax.truncated && self.tab().edit.indexed_full {
                "文档大纲 · 部分"
            } else {
                "文档大纲"
            },
            bold(12.5),
            t.muted,
        );
        if icon_button(
            ui,
            t,
            "outline-jump",
            bounds(right - 24., line_y + 13., 26., 26.),
            ph::LIST_DASHES,
            "搜索标题  Ctrl + Shift + O",
            false,
        ) {
            cmd = Some(Cmd::Commands(true));
        }
        let tab = self.tab_mut();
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
            label(
                &clip,
                pos2(left + 5., outline.top() + 12.),
                "添加标题，生成大纲",
                font(13.),
                t.muted,
            );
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
                .on_hover_text(format!("{}\n点击跳转，拖到同级标题前后移动章节", h.label()));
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
                "未命名标题"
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
        let fy = r.bottom() - 30.;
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
            "帮助与快捷键  F1",
            false,
        ) {
            cmd = Some(Cmd::Help);
        }
        let settings = bounds(right - 25., fy - 15., 30., 30.);
        if icon_button(ui, t, "settings", settings, ph::GEAR_SIX, "偏好设置", false) {
            cmd = Some(menu_at(Menu::Settings, settings, false));
        }
        if self.update_dot() {
            let center = settings.right_top() + vec2(-5., 5.);
            p.circle_filled(center, 5.4, t.side);
            p.circle_filled(center, 3.8, t.error);
        }
        let edge = bounds(r.right() - 3., r.top(), 6., r.height());
        let resize = ui
            .interact(edge, ui.scope_id().with("resize-side"), Sense::drag())
            .on_hover_cursor(CursorIcon::ResizeHorizontal);
        if resize.hovered() || resize.dragged() {
            divider(&p, r.right(), r.top(), r.height(), t.accent);
        }
        if resize.drag_started() {
            self.resize_start = Some(r.width());
        }
        if resize.dragged()
            && let Some(start) = self.resize_start
        {
            self.prefs.sidebar_width =
                (start + resize.total_drag_delta().unwrap_or_default().x).clamp(186., 385.);
        }
        if resize.drag_stopped() {
            self.resize_start = None;
            self.persist();
        }
        cmd
    }
}
