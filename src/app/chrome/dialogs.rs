//! Standard modal prompts. A cancel never performs a save or reload.
use crate::app::{Dialog, Rabbit, theme::*};
use eframe::egui::*;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Answer {
    Wait,
    Confirm,
    Cancel,
    Discard,
}

fn keyboard_help(ui: &mut Ui, t: Palette, height: f32) {
    const SHORTCUTS: &[(&str, &str)] = &[
        ("新建 / 打开或导入", "Ctrl + N / O"),
        ("保存 / 另存为", "Ctrl + S / Ctrl + Shift + S"),
        ("重开已关闭文稿", "Ctrl + Shift + T"),
        ("比较磁盘版本", "Ctrl + Alt + D"),
        ("按页导入 PDF", "Ctrl + Alt + P"),
        ("源码与排版分栏", "Ctrl + Shift + /"),
        ("分栏时切换输入焦点", "F6"),
        ("搜索命令 / 文档标题", "Ctrl + Shift + P / O"),
        ("快速插入标题、表格、公式等", "在空行输入 /"),
        ("快速打开 / 跨文件搜索", "Ctrl + Shift + E / F"),
        ("返回 / 前进", "Alt + ← / →"),
        ("选择行 / 复制到下一行", "Ctrl + L / D"),
        ("带格式复制 / 粘贴纯文本", "Ctrl + Shift + C / V"),
        ("上下移动行", "Alt + ↑ / ↓"),
        ("上下移动章节", "Alt + Shift + ↑ / ↓"),
        ("提升 / 降低章节级别", "Alt + Shift + ← / →"),
        ("折叠或展开章节 / 展开全部", "Ctrl + Shift + [ / ]"),
        ("预览与导出 PDF", "Ctrl + P"),
        ("编辑与源码切换", "Ctrl + /"),
        ("上一个 / 下一个文档", "Ctrl + Shift + Tab / Ctrl + Tab"),
        ("查找 / 替换 / 跳转到行", "Ctrl + F / H / G"),
        ("撤销 / 重做", "Ctrl + Z / Y"),
        ("粗体 / 斜体 / 下划线", "Ctrl + B / I / U"),
        ("标题级别", "Ctrl + 1 … 6"),
        ("行内代码 / 手动分页", "Ctrl + E / Ctrl + Shift + Enter"),
        ("链接 / 行内公式", "Ctrl + K / M"),
        ("独立公式", "Ctrl + Shift + M"),
        ("在表格单元格间移动", "Tab / Shift + Tab"),
        ("在表格下方 / 上方插行", "Enter / Shift + Enter"),
        ("公式模板 / 图表模板", "Ctrl + Shift + I / G"),
        ("上一个 / 下一个匹配项", "Shift + F3 / F3"),
        ("结束公式或代码块编辑", "Ctrl + Enter / Esc"),
        ("放大公式、图表或图片", "Ctrl + 点击"),
        ("打开链接", "Ctrl + 点击"),
        ("侧栏 / 专注 / 全屏", "Ctrl + \\ / F8 / F11"),
        ("放大 / 缩小 / 还原", "Ctrl + 加号 / 减号 / 0"),
    ];
    ScrollArea::vertical()
        .max_height(height.max(135.))
        .show(ui, |ui| {
            Grid::new("shortcuts")
                .num_columns(2)
                .spacing(vec2(32., 10.))
                .show(ui, |ui| {
                    for &(title, key) in SHORTCUTS {
                        ui.label(title);
                        ui.label(RichText::new(key).font(mono(13.)).color(t.accent));
                        ui.end_row();
                    }
                });
        });
}

fn actions(ui: &mut Ui, t: Palette, dialog: &Dialog) -> Answer {
    let mut answer = Answer::Wait;
    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
        if let Dialog::DefaultEditor(checked) = dialog {
            let label = if !checked {
                "完成"
            } else if cfg!(windows) {
                "打开系统设置"
            } else {
                "确认设置"
            };
            if ui
                .add_sized(
                    [112., 32.],
                    Button::new(RichText::new(label).color(Color32::WHITE)).fill(t.button),
                )
                .clicked()
            {
                answer = Answer::Confirm;
            }
            if ui.add_sized([76., 32.], Button::new("取消")).clicked() {
                answer = Answer::Cancel;
            }
        } else if matches!(*dialog, Dialog::Reload(_)) {
            if ui
                .add_sized(
                    [118., 32.],
                    Button::new(RichText::new("放弃并重新加载").color(t.error)),
                )
                .clicked()
            {
                answer = Answer::Confirm;
            }
            if ui.add_sized([76., 32.], Button::new("取消")).clicked() {
                answer = Answer::Cancel;
            }
        } else if matches!(dialog, Dialog::Dirty(_)) {
            if ui
                .add_sized(
                    [76., 32.],
                    Button::new(RichText::new("保存").color(Color32::WHITE)).fill(t.button),
                )
                .clicked()
            {
                answer = Answer::Confirm;
            }
            if ui.add_sized([76., 32.], Button::new("取消")).clicked() {
                answer = Answer::Cancel;
            }
            if ui
                .add_sized(
                    [76., 32.],
                    Button::new(RichText::new("不保存").color(t.error)),
                )
                .clicked()
            {
                answer = Answer::Discard;
            }
        } else if ui.add_sized([82., 32.], Button::new("知道了")).clicked() {
            answer = Answer::Cancel;
        }
    });

    answer
}

impl Rabbit {
    pub(super) fn standard_dialog(&mut self, ui: &Ui, t: Palette) {
        let screen = ui.max_rect();
        let ctx = ui.ctx();
        let Some(mut dialog) = self.dialog.take() else {
            return;
        };
        let title = match dialog {
            Dialog::Updates => return self.show_updates(ui, t),
            Dialog::Bundle(panel) => {
                self.show_bundle(panel, t);
                return;
            }
            Dialog::Review(_) => {
                self.dialog = Some(dialog);
                self.show_review(t);
                return;
            }
            Dialog::Dirty(_) => "保存修改？",
            Dialog::Reload(_) => "重新加载文档？",
            Dialog::Error(_) => "无法完成操作",
            Dialog::DefaultEditor(_) => "打开 Markdown 文稿",
            Dialog::Help => "键盘快捷键",
            Dialog::Reports => "转换记录",
        };
        let mut retry = None;
        let response = Modal::new(Id::unique("confirm"))
            .frame(
                Frame::popup(ui.style())
                    .inner_margin(22)
                    .corner_radius(13)
                    .fill(t.panel)
                    .stroke(Stroke::new(1., t.border)),
            )
            .show(ctx, |ui| {
                let width: f32 = match dialog {
                    Dialog::Help | Dialog::Reports => 500.,
                    _ => 394.,
                };
                ui.set_width(width.min(screen.width() - 90.));
                ui.spacing_mut().item_spacing = vec2(10., 12.);
                ui.add_space(2.);
                ui.label(RichText::new(title).font(bold(19.)).color(t.ink));
                match &mut dialog {
                    Dialog::DefaultEditor(checked) => {
                        ui.checkbox(
                            checked,
                            RichText::new("将 Rabbit 设为默认 Markdown 编辑器")
                                .font(bold(15.))
                                .color(t.ink),
                        );
                        if *checked {
                            ui.label(
                                RichText::new(crate::app::association::explanation())
                                    .color(t.minor),
                            );
                        }
                    }
                    Dialog::Review(_) | Dialog::Bundle(_) | Dialog::Updates => (),
                    Dialog::Reports => {
                        retry =
                            self.report_panel(ui, t, (screen.height() - 234.).clamp(120., 550.));
                    }
                    Dialog::Dirty(id) => {
                        if let Some(tab) = self.tabs.iter().find(|tab| tab.id == *id) {
                            ui.label(format!("“{}” 有未保存的修改。", tab.title));
                        }
                    }
                    Dialog::Reload(_) => {
                        ui.label("重新加载会丢失未保存的修改。要保留两份内容，请先另存为。");
                    }
                    Dialog::Error(e) => {
                        ScrollArea::vertical().max_height(225.).show(ui, |ui| {
                            ui.label(e.as_str());
                        });
                    }
                    Dialog::Help => keyboard_help(ui, t, screen.height() - 205.),
                }
                actions(ui, t, &dialog)
            });
        let answer = if response.should_close() {
            Answer::Cancel
        } else {
            response.inner
        };
        if let Some(path) = retry {
            self.preview_pdf(path);
        } else if answer == Answer::Wait {
            self.dialog = Some(dialog);
        } else if let Dialog::DefaultEditor(checked) = dialog {
            self.answer_default_editor(checked && answer == Answer::Confirm);
        } else if let Dialog::Reload(id) = dialog {
            if answer == Answer::Confirm && self.tab().id == id {
                self.reload();
            }
        } else if let Dialog::Dirty(id) = dialog
            && let Some(i) = self.tabs.iter().position(|tab| tab.id == id)
        {
            self.switch(i);
            match answer {
                Answer::Confirm => self.save(false, true),
                Answer::Discard => self.discard(i),
                _ => self.quitting = false,
            }
        }
    }
}
