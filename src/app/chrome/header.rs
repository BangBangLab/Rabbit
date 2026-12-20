//! Document header, view switches and formatting toolbar.
use super::{divider, line, menu_at};
use crate::app::gallery;
use crate::app::{Cmd, Menu, Rabbit, theme::*};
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
                "文档与大纲",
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
        let mode_width = if narrow { 186. } else { 236. };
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

        p.rect_filled(mode, 9, t.code_bg);
        for (i, (icon, name, tip)) in [
            (ph::PENCIL_SIMPLE_LINE, "编辑", "所见即所得  Ctrl + /"),
            (ph::CODE_SIMPLE, "源码", "Markdown 源码  Ctrl + /"),
            (
                ph::SIDEBAR_SIMPLE,
                "分栏",
                "左侧源码，右侧排版  Ctrl + Shift + /",
            ),
        ]
        .into_iter()
        .enumerate()
        {
            let active = if tab.split.is_some() {
                i == 2
            } else {
                i == usize::from(tab.view.source)
            };
            let part = (mode_width - 6.) / 3.;
            let rect = bounds(
                mode.left() + 3. + i as f32 * part,
                mode.top() + 3.,
                part,
                28.,
            );
            let resp = hover(ui, ("mode", i), rect, tip);
            if active {
                p.rect_filled(
                    rect.translate(vec2(0., 1.)),
                    7,
                    Color32::from_black_alpha(18),
                );
                p.rect_filled(rect, 7, t.panel);
                stroke(p, rect, 7, t.border);
            }
            let c = if active {
                t.accent
            } else if resp.hovered() {
                t.ink
            } else {
                t.minor
            };
            glyph(p, pos2(rect.center().x - 16., mid), icon, 16.5, c);
            label(
                p,
                pos2(rect.center().x - 3., mid),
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

        let more = bounds(right - 30., mid - 15., 30., 30.);
        if icon_button(ui, t, "main-menu", more, ph::DOTS_THREE, "更多", false) {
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
        let resp = hover(ui, "export", export, "导出 Word、PDF、LaTeX 或 HTML");
        p.rect_filled(export, 7, if resp.hovered() { t.selected } else { t.paper });
        stroke(
            p,
            export,
            7,
            if resp.hovered() { t.marker } else { t.border },
        );
        if !narrow {
            glyph(p, pos2(export.left() + 17., mid), ph::EXPORT, 16., t.minor);
        }
        label(
            p,
            pos2(export.left() + if narrow { 13. } else { 31. }, mid),
            "导出",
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
            "保存  Ctrl + S",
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
            "查找  Ctrl + F",
            self.find.visible,
        ) {
            cmd = Some(Cmd::Find(false));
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
                "撤销  Ctrl + Z",
                tab.edit.can_undo(),
                Cmd::Undo,
            ),
            (
                ph::ARROW_U_UP_RIGHT,
                "重做  Ctrl + Y",
                tab.edit.can_redo(),
                Cmd::Redo,
            ),
        ] {
            let rect = bounds(x, y - 15., step - 3., 30.);
            if enabled {
                if icon_button(ui, t, tip, rect, icon, tip, false) {
                    cmd = Some(action);
                }
            } else {
                glyph(p, rect.center(), icon, 18., t.muted.gamma_multiply(0.63));
            }
            x += step;
        }
        divider(p, x + 5., y - 8., 16., t.border);
        x += 15.;
        let drop = bounds(x, y - 15., 76., 30.);
        let resp = hover(ui, "heading-menu", drop, "正文和标题");
        if resp.hovered() {
            p.rect_filled(drop, 5, t.hover);
        }
        let title = if level == 0 {
            "正文".into()
        } else {
            format!("标题 {level}")
        };
        label(p, pos2(x + 8., y), &title, font(13.5), t.text);
        glyph(p, pos2(drop.right() - 13., y), ph::CARET_DOWN, 12., t.minor);
        if resp.clicked() {
            cmd = Some(menu_at(Menu::Heading, drop, false));
        }
        x += 82.;
        let tools = [
            (ph::TEXT_B, "粗体  Ctrl + B", Cmd::Format(Format::Bold)),
            (
                ph::TEXT_ITALIC,
                "斜体  Ctrl + I",
                Cmd::Format(Format::Italic),
            ),
            (
                ph::TEXT_UNDERLINE,
                "下划线  Ctrl + U",
                Cmd::Format(Format::Underline),
            ),
            (
                ph::TEXT_STRIKETHROUGH,
                "删除线  Ctrl + Shift + D",
                Cmd::Format(Format::Strike),
            ),
            (ph::HIGHLIGHTER, "高亮", Cmd::Format(Format::Highlight)),
            (
                ph::CODE,
                "行内代码  Ctrl + E",
                Cmd::Format(Format::InlineCode),
            ),
            (ph::LIST_BULLETS, "无序列表", Cmd::Format(Format::Bullet)),
            (ph::LIST_NUMBERS, "有序列表", Cmd::Format(Format::Number)),
            (ph::LIST_CHECKS, "任务清单", Cmd::Format(Format::Task)),
            (ph::QUOTES, "引用", Cmd::Format(Format::Quote)),
            (ph::LINK, "链接  Ctrl + K", Cmd::Format(Format::Link)),
            (ph::IMAGE, "本地图片", Cmd::InsertImage),
            (ph::TABLE, "表格", Cmd::Format(Format::Table)),
            (
                ph::FUNCTION,
                "公式模板与预览  Ctrl + Shift + I",
                Cmd::Gallery(gallery::Kind::Equation),
            ),
            (
                ph::FLOW_ARROW,
                "图表模板与预览  Ctrl + Shift + G",
                Cmd::Gallery(gallery::Kind::Diagram),
            ),
            (
                ph::CODE_BLOCK,
                "插入或取消代码块",
                Cmd::Format(Format::Code),
            ),
        ];
        for (i, (icon, tip, action)) in tools.into_iter().enumerate() {
            if matches!(i, 0 | 6 | 10) {
                divider(p, x + 5., y - 8., 16., t.border);
                x += 15.;
            }
            if x + step + 37. > r.right() {
                let rect = bounds(r.right() - 40., y - 15., 30., 30.);
                if icon_button(ui, t, "extra-tools", rect, ph::PLUS, "更多格式", false) {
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
                "编辑表格、行列和对齐方式"
            } else {
                tip
            };
            if icon_button(ui, t, tip, rect, icon, tip, active || table) {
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
