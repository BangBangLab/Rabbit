//! Document header, view switches and formatting toolbar.
use super::{divider, line, menu_at};
use crate::app::{Cmd, Menu, Rabbit, theme::*};
use crate::app::{commands::catalog::*, gallery};
use eframe::egui::*;
use egui_phosphor::regular as ph;
use rabbit_markdown::{
    edit::Format,
    syntax::{self, Prefix},
};
impl Rabbit {
    pub(super) fn header(&self, ui: &Ui, t: Palette, r: Rect, side: bool) -> Option<Cmd> {
        let mut cmd = None;
        let p = ui.painter();
        let mid = r.center().y;
        line(p, r, t.border);
        let left = r.left() + 14.;
        let right = r.right() - 15.;
        let narrow = r.width() < 768.;
        let first = bounds(left, mid - 16., 32., 32.);
        if !side
            && icon_button(
                ui,
                t,
                "open-side",
                first,
                if ui.max_rect().width() >= 830. {
                    ph::SIDEBAR_SIMPLE
                } else {
                    ph::LIST
                },
                tr!("文档与大纲"),
                false,
            )
        {
            cmd = Some(if ui.max_rect().width() >= 830. {
                Cmd::Sidebar
            } else {
                menu_at(Menu::Tabs, first, false)
            });
        }
        let start = left + if side { 4. } else { 38. };
        let center = r.center().x - if narrow { 12. } else { 0. };
        let mode_width = if narrow {
            186.
        } else {
            let widest = [tr!("编辑"), tr!("源码"), tr!("分栏")]
                .into_iter()
                .map(|s| text_width(p, s, bold(13.)))
                .fold(0., f32::max);
            (3. * (widest + 32.) + 6.).clamp(236., (r.width() - 528.).clamp(236., 345.))
        };
        let mode = bounds(center - mode_width * 0.5, mid - 17., mode_width, 34.);
        let filename = bounds(start, mid - 15., (mode.left() - start - 12.).min(238.), 30.);
        let tab = self.tab();
        let name = hover(ui, "current-name", filename, &tab.info());
        if name.hovered() {
            p.rect_filled(filename, 5, t.hover);
        }
        glyph(p, pos2(start + 12., mid), ph::FILE_MD, 19., t.muted);
        let offset = pos2(start + 29., mid);
        let name_width = p
            .layout_no_wrap(tab.title.clone(), bold(14.), t.ink)
            .size()
            .x
            .min(filename.width() - 54.);
        short(
            p,
            offset,
            &tab.title,
            bold(14.),
            t.ink,
            name_width.max(15.) + 1.,
        );
        glyph(
            p,
            pos2(offset.x + name_width + 13., mid),
            ph::CARET_DOWN,
            12.,
            t.muted,
        );
        if name.clicked() {
            cmd = Some(menu_at(Menu::File, filename, false));
        }

        cmd = self.mode_buttons(ui, t, mode).or(cmd);

        let more = bounds(right - 30., mid - 15., 30., 30.);
        if icon_button(ui, t, "main-menu", more, ph::DOTS_THREE, tr!("更多"), false) {
            cmd = Some(menu_at(Menu::More, more, true));
        }
        let controls_end = if side {
            more.left()
        } else {
            let settings = more.translate(vec2(-35., 0.));
            cmd = self.settings_button(ui, t, settings, true).or(cmd);
            settings.left()
        };
        let export_width = if !narrow {
            86.
        } else if side {
            72.
        } else {
            62.
        };
        let export = bounds(
            controls_end - export_width - if narrow { 8. } else { 10. },
            mid - 16.,
            export_width,
            32.,
        );
        let resp = hover(ui, "export", export, tr!("导出 Word、PDF、LaTeX 或 HTML"));
        p.rect_filled(export, 7, if resp.hovered() { t.selected } else { t.paper });
        stroke(
            p,
            export,
            7,
            if resp.hovered() { t.marker } else { t.border },
        );
        caption(
            p,
            export.with_max_x(export.right() - 22.),
            ph::EXPORT,
            tr!("导出"),
            font(13.5),
            t.text,
        );
        glyph(
            p,
            pos2(export.right() - 15., mid),
            ph::CARET_DOWN,
            12.,
            t.minor,
        );
        if resp.clicked() {
            cmd = Some(menu_at(Menu::Export, export, true));
        }
        let save_gap = if narrow && !side { 38. } else { 43. };
        let save = bounds(export.left() - save_gap, mid - 16., 32., 32.);
        if icon_button(
            ui,
            t,
            "save",
            save,
            ph::FLOPPY_DISK,
            &SAVE.cmd.tip(tr!("保存")),
            false,
        ) {
            cmd = Some(Cmd::Save);
        }
        if tab.edit.dirty() {
            p.circle_filled(save.right_top() + vec2(-4., 5.), 3., t.accent);
        }
        if icon_button(
            ui,
            t,
            "search",
            save.translate(vec2(-36., 0.)),
            ph::MAGNIFYING_GLASS,
            &FIND.cmd.tip(tr!("查找")),
            self.find.visible,
        ) {
            cmd = Some(Cmd::Find(false));
        }
        cmd
    }
    fn mode_buttons(&self, ui: &Ui, t: Palette, mode: Rect) -> Option<Cmd> {
        let mut cmd = None;
        let tab = self.tab();
        let p = ui.painter();
        p.rect_filled(mode, 9, t.code_bg);
        let index = if tab.split.is_some() {
            2
        } else {
            usize::from(tab.view.source)
        };
        let part = (mode.width() - 6.) / 3.;
        let segment = |at: f32| bounds(mode.left() + 3. + at * part, mode.top() + 3., part, 28.);
        let at =
            ui.ctx()
                .animate_value_with_time(ui.scope_id().with("edit-mode"), index as f32, 0.12);
        let active_rect = segment(at);
        p.rect_filled(
            active_rect.translate(vec2(0., 1.)),
            7,
            Color32::from_black_alpha(18),
        );
        p.rect_filled(active_rect, 7, t.panel);
        stroke(p, active_rect, 7, t.border);
        for (i, (icon, name, tip)) in [
            (
                ph::PENCIL_SIMPLE_LINE,
                tr!("编辑"),
                SOURCE.cmd.tip(tr!("所见即所得")),
            ),
            (
                ph::CODE_SIMPLE,
                tr!("源码"),
                SOURCE.cmd.tip(tr!("Markdown 源码")),
            ),
            (
                ph::SIDEBAR_SIMPLE,
                tr!("分栏"),
                SPLIT.cmd.tip(tr!("左侧源码，右侧排版")),
            ),
        ]
        .into_iter()
        .enumerate()
        {
            let active = i == index;
            let rect = segment(i as f32);
            let resp = hover(ui, ("mode", i), rect, &tip);
            let c = if active {
                t.accent
            } else if resp.hovered() {
                t.ink
            } else {
                t.minor
            };
            caption(
                p,
                rect,
                icon,
                name,
                if active { bold(13.) } else { font(13.) },
                c,
            );
            if resp.clicked() {
                if i == 2 {
                    cmd = Some(Cmd::Split);
                } else if !active {
                    cmd = Some(Cmd::Single(i == 1));
                }
            }
        }

        cmd
    }

    pub(super) fn format_bar(&self, ui: &Ui, t: Palette, r: Rect) -> Option<Cmd> {
        let mut cmd = None;
        let p = ui.painter();
        let y = r.center().y;
        line(p, r, t.border);
        let tab = self.tab();
        let syntax::ContentLead { lead, depth, .. } =
            syntax::content_lead(&tab.edit.current().text);
        let block = tab.edit.syntax.block(tab.edit.sel.head).map(|b| &b.kind);
        let inline = tab.edit.inline_formats();
        let level = if let Some(syntax::BlockKind::Setext(n)) = block {
            *n
        } else if let Prefix::Heading(n) = lead.kind {
            n
        } else {
            0
        };
        let step = ((r.width() - 179.) / 17.).clamp(29., 36.);
        let mut x = r.center().x - (step * 17. + 156.).min(r.width() - 26.) * 0.5;
        for (icon, tip, enabled, action) in [
            (
                ph::ARROW_U_UP_LEFT,
                Cmd::Undo.tip(tr!("撤销")),
                tab.edit.can_undo(),
                Cmd::Undo,
            ),
            (
                ph::ARROW_U_UP_RIGHT,
                Cmd::Redo.tip(tr!("重做")),
                tab.edit.can_redo(),
                Cmd::Redo,
            ),
        ] {
            let rect = bounds(x, y - 15., step - 3., 30.);
            if enabled {
                if icon_button(ui, t, &tip, rect, icon, &tip, false) {
                    cmd = Some(action);
                }
            } else {
                glyph(p, rect.center(), icon, 18., t.muted.gamma_multiply(0.63));
            }
            x += step;
        }
        divider(p, x + 5., y - 8., 16., t.border);
        x += 15.;
        let title = if level == 0 {
            tr!("正文").into()
        } else {
            msg!("标题 {0}", level)
        };
        let drop_width = (text_width(p, &title, font(13.5)) + 32.).clamp(76., 145.);
        let drop = bounds(x, y - 15., drop_width, 30.);
        let resp = hover(ui, "heading-menu", drop, tr!("正文和标题"));
        if resp.hovered() {
            p.rect_filled(drop, 5, t.hover);
        }
        label(p, pos2(x + 8., y), &title, font(13.5), t.text);
        glyph(p, pos2(drop.right() - 13., y), ph::CARET_DOWN, 12., t.minor);
        if resp.clicked() {
            cmd = Some(menu_at(Menu::Heading, drop, false));
        }
        x += drop.width() + 6.;
        let tools = [
            (BOLD, tr!("粗体")),
            (ITALIC, tr!("斜体")),
            (UNDERLINE, UNDERLINE.title()),
            (STRIKE, tr!("删除线")),
            (HIGHLIGHT, tr!("高亮")),
            (INLINE_CODE, INLINE_CODE.title()),
            (BULLET, BULLET.title()),
            (NUMBER, NUMBER.title()),
            (TASK, TASK.title()),
            (QUOTE, tr!("引用")),
            (LINK, tr!("链接")),
            (INSERT_IMAGE, tr!("本地图片")),
            (TABLE, tr!("表格")),
            (EQUATION, EQUATION.title()),
            (DIAGRAM, DIAGRAM.title()),
            (CODE, CODE.title()),
        ];
        for (i, (item, title)) in tools.into_iter().enumerate() {
            let action = item.cmd;
            if matches!(i, 0 | 6 | 10) {
                divider(p, x + 5., y - 8., 16., t.border);
                x += 15.;
            }
            if x + step + 37. > r.right() {
                let rect = bounds(r.right() - 40., y - 15., 30., 30.);
                if icon_button(ui, t, "extra-tools", rect, ph::PLUS, tr!("更多格式"), false) {
                    cmd = Some(menu_at(Menu::Insert, rect, true));
                }
                break;
            }
            let active = matches!(
                (&action, &lead.kind),
                (Cmd::Format(Format::Task), Prefix::Task(_))
                    | (Cmd::Format(Format::Bullet), Prefix::Bullet)
                    | (Cmd::Format(Format::Number), Prefix::Number(_))
            ) || depth > 0 && matches!(action, Cmd::Format(Format::Quote))
                || matches!(&action,Cmd::Format(format) if inline.contains(format))
                || matches!(
                    (&action, block),
                    (Cmd::Format(Format::Code), Some(syntax::BlockKind::Code(_)))
                        | (
                            Cmd::Gallery(gallery::Kind::Diagram),
                            Some(syntax::BlockKind::Mermaid)
                        )
                        | (
                            Cmd::Gallery(gallery::Kind::Equation),
                            Some(syntax::BlockKind::Math)
                        )
                )
                || matches!(action, Cmd::Gallery(gallery::Kind::Equation))
                    && inline.contains(&Format::InlineMath);
            let rect = bounds(x, y - 15., step - 3., 30.);
            let table = matches!(action, Cmd::Format(Format::Table)) && tab.edit.in_table();
            let tip = if table {
                tr!("编辑表格、行列和对齐方式").to_owned()
            } else {
                action.tip(title)
            };
            if icon_button(ui, t, &tip, rect, item.icon, &tip, active || table) {
                cmd = Some(if table {
                    menu_at(Menu::Table, rect, true)
                } else {
                    action
                });
            }
            x += step;
        }
        cmd
    }
}
