//! Search mode, folder selection, query input and summary.
use super::{Location, Tab, Workspace};
use crate::app::theme::*;
use eframe::egui::*;
use egui_phosphor::regular as ph;

impl Workspace {
    fn choose_folder(
        &mut self,
        ui: &Ui,
        t: Palette,
        top: Rect,
        interactive: bool,
        dialog: &rfd::FileDialog,
    ) -> bool {
        let mut refresh = false;
        let p = ui.painter();
        let y = top.center().y;
        let root = self.root.as_ref();
        let caption = root
            .and_then(|r| r.file_name())
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| {
                if root.is_some() {
                    tr!("根目录").to_owned()
                } else {
                    tr!("已打开的文稿").to_owned()
                }
            });
        let dir = bounds(top.left() + 196., y - 15., top.width() - 297., 30.);
        let tip = root
            .map(|r| r.display().to_string())
            .unwrap_or_else(|| tr!("选择文件夹，搜索其中的 Markdown 和文本文件").into());
        let resp = hover(ui, "choose-folder", dir, &tip);
        if resp.hovered() {
            p.rect_filled(dir, 6, t.hover);
        }
        glyph(p, pos2(dir.left() + 15., y), ph::FOLDER_OPEN, 18., t.accent);
        short(
            p,
            pos2(dir.left() + 31., y),
            &caption,
            font(13.),
            t.text,
            dir.width() - 55.,
        );
        glyph(p, pos2(dir.right() - 12., y), ph::CARET_DOWN, 13., t.muted);
        if resp.clicked()
            && interactive
            && let Some(folder) = self
                .picker(dialog.clone())
                .set_title(tr!("选择要查找文稿的文件夹"))
                .pick_folder()
        {
            self.choose(Some(folder));
            refresh = true;
        }
        if self.root.is_some()
            && icon_button(
                ui,
                t,
                "clear-folder",
                bounds(top.right() - 95., y - 14., 28., 28.),
                ph::FILES,
                tr!("只搜索已打开的文稿"),
                false,
            )
        {
            self.choose(None);
            refresh = true;
        }
        refresh
    }

    fn toolbar(
        &mut self,
        ui: &Ui,
        t: Palette,
        top: Rect,
        interactive: bool,
        dialog: &rfd::FileDialog,
    ) -> bool {
        let p = ui.painter();
        let left = top.left();
        let y = top.center().y;
        let tabs_rect = bounds(left + 3., y - 16., 178., 32.);
        p.rect_filled(tabs_rect, 8, t.code_bg);
        let mut mode = self.content;
        let mut keep_focus = false;
        for (i, name, tip) in [
            (
                0,
                tr!("找文件"),
                tr!("按文件名或路径快速打开  Ctrl + Shift + E"),
            ),
            (1, tr!("搜正文"), tr!("跨文件搜索  Ctrl + Shift + F")),
        ] {
            let r = bounds(
                tabs_rect.left() + 2. + 87. * i as f32,
                tabs_rect.top() + 2.,
                87.,
                28.,
            );
            let resp = hover(ui, ("scope", i), r, tip);
            let active = self.content == (i == 1);
            if active {
                p.rect_filled(r, 7, t.panel);
                stroke(p, r, 7, t.border);
            }
            p.text(
                r.center(),
                Align2::CENTER_CENTER,
                name,
                if active { bold(14.) } else { font(14.) },
                if active { t.accent } else { t.minor },
            );
            if resp.clicked() {
                mode = i == 1;
                keep_focus = true;
            }
        }
        let mut refresh = self.choose_folder(ui, t, top, interactive, dialog);
        if icon_button(
            ui,
            t,
            "rescan",
            bounds(top.right() - 63., y - 14., 28., 28.),
            ph::ARROW_CLOCKWISE,
            tr!("重新扫描  F5"),
            false,
        ) {
            refresh = true;
        }
        let close = icon_button(
            ui,
            t,
            "end-search",
            bounds(top.right() - 30., y - 14., 28., 28.),
            ph::X,
            tr!("关闭  Esc"),
            false,
        );
        ui.input(|i| {
            if i.key_pressed(Key::F5) {
                refresh = true;
            }
            if i.modifiers.command && i.modifiers.shift {
                if i.key_pressed(Key::E) {
                    mode = false;
                }
                if i.key_pressed(Key::F) {
                    mode = true;
                }
            }
        });
        if mode != self.content || refresh {
            self.open(mode, None);
        }
        self.focus |= keep_focus;
        close
    }

    fn query_input(&mut self, ui: &mut Ui, t: Palette, width: f32, left: f32) {
        let p = ui.painter().clone();
        ui.add_space(10.);
        let (field, _) = ui.allocate_exact_size(vec2(width, 46.), Sense::hover());
        p.rect_filled(field, 9, t.paper);
        stroke(&p, field, 9, t.marker);
        glyph(
            &p,
            pos2(field.left() + 22., field.center().y),
            ph::MAGNIFYING_GLASS,
            21.,
            t.accent,
        );
        let x = field.right();
        let id = usize::from(self.content);
        let box_rect = bounds(
            left + 42.,
            field.top() + 3.,
            width - if self.content { 126. } else { 83. },
            40.,
        );
        let resp = ui.put(
            box_rect,
            TextEdit::singleline(&mut self.query[id])
                .id_salt(("query", id))
                .font(font(16.))
                .frame(Frame::new().inner_margin(Margin::symmetric(1, 8)))
                .desired_width(box_rect.width())
                .hint_text(if self.content {
                    tr!("搜索文字，包含未保存的修改")
                } else {
                    tr!("输入文件名或路径，空格分隔多个关键词")
                }),
        );
        if self.focus {
            resp.request_focus();
            self.focus = false;
        }
        let mut change = resp.changed();
        if !self.query[id].is_empty()
            && icon_button(
                ui,
                t,
                "erase-query",
                bounds(
                    x - if self.content { 77. } else { 36. },
                    field.top() + 9.,
                    27.,
                    28.,
                ),
                ph::X_CIRCLE,
                tr!("清空搜索"),
                false,
            )
        {
            self.query[id].clear();
            self.focus = true;
            change = true;
        }
        if self.content {
            let r = bounds(x - 43., field.top() + 8., 34., 30.);
            let r0 = hover(ui, "case", r, tr!("区分大小写"));
            if self.case || r0.hovered() {
                p.rect_filled(r, 6, if self.case { t.selected } else { t.hover });
            }
            p.text(
                r.center(),
                Align2::CENTER_CENTER,
                "Aa",
                bold(14.),
                if self.case { t.accent } else { t.minor },
            );
            if r0.clicked() {
                self.case = !self.case;
                self.focus = true;
                change = true;
            }
        }
        if change {
            self.refresh(!self.query[id].is_empty());
        }
    }

    fn footer(
        &mut self,
        ui: &mut Ui,
        t: Palette,
        width: f32,
        left: f32,
        interactive: bool,
        dialog: &rfd::FileDialog,
    ) {
        let p = ui.painter().clone();
        ui.add_space(7.);
        let (bottom, _) = ui.allocate_exact_size(vec2(width, 31.), Sense::hover());
        p.hline(bottom.x_range(), bottom.top(), Stroke::new(1., t.border));
        let y = bottom.center().y + 4.;
        let hint = if self.root.is_none() {
            tr!("选择文件夹以搜索更多文稿")
        } else {
            tr!("↑ ↓  选择      Enter  打开      Esc  关闭")
        };
        let hint_rect = bounds(bottom.left() + 2., y - 13., 210., 26.);
        if self.root.is_none() {
            glyph(&p, pos2(left + 15., y), ph::FOLDER_OPEN, 16., t.accent);
            label(&p, pos2(left + 30., y), hint, font(12.5), t.accent);
            if hover(ui, "pick-folder", hint_rect, tr!("打开文件夹")).clicked()
                && interactive
                && let Some(folder) = self.picker(dialog.clone()).pick_folder()
            {
                self.choose(Some(folder));
                self.open(self.content, None);
            }
        } else {
            label(&p, pos2(left + 8., y), hint, font(12.), t.muted);
        }
        p.text(
            pos2(bottom.right() - 9., y),
            Align2::RIGHT_CENTER,
            self.summary(),
            font(12.5),
            t.minor,
        );
    }

    pub fn show(
        &mut self,
        ui: &Ui,
        t: Palette,
        interactive: bool,
        tabs: &[Tab],
        dialog: &rfd::FileDialog,
    ) -> Option<Location> {
        self.poll(ui.ctx(), tabs);
        let screen = ui.max_rect();
        let mut close = false;
        let mut choice = None;
        let response = Modal::new(Id::unique("workspace"))
            .frame(
                Frame::popup(ui.style())
                    .fill(t.panel)
                    .stroke(Stroke::new(1., t.border))
                    .corner_radius(15)
                    .inner_margin(14),
            )
            .show(ui.ctx(), |ui| {
                let width = (screen.width() - 72.).clamp(380., 694.);
                ui.set_width(width);
                ui.spacing_mut().item_spacing = Vec2::ZERO;
                let (top, _) = ui.allocate_exact_size(vec2(width, 39.), Sense::hover());
                close = self.toolbar(ui, t, top, interactive, dialog);
                self.query_input(ui, t, width, top.left());
                ui.add_space(8.);
                let height = (screen.height() - 213.).clamp(108., 399.);
                choice = self.results(ui, t, width, height);
                self.footer(ui, t, width, top.left(), interactive, dialog);
            });
        if close || response.should_close() || choice.is_some() {
            self.close();
        }
        choice
    }
}
