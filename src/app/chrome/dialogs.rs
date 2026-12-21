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

fn group(commands: &[crate::app::Cmd]) -> String {
    let mut last = "";
    let mut result = String::new();
    for cmd in commands {
        let label = cmd.shortcut();
        let (prefix, key) = label.rsplit_once(" + ").unwrap_or(("", label));
        if !result.is_empty() {
            result.push_str(" / ");
        }
        result.push_str(if prefix == last { key } else { label });
        last = prefix;
    }
    result
}

fn keyboard_help(ui: &mut Ui, t: Palette, height: f32) {
    use crate::app::Cmd;
    use crate::app::commands::catalog::*;

    let shortcuts = [
        (tr!("新建 / 打开或导入"), group(&[NEW.cmd, OPEN.cmd])),
        (tr!("保存 / 另存为"), group(&[SAVE.cmd, SAVE_AS.cmd])),
        (tr!("重开已关闭文稿"), REOPEN_CLOSED.cmd.shortcut().into()),
        (tr!("比较磁盘版本"), COMPARE.cmd.shortcut().into()),
        (tr!("按页导入 PDF"), PDF_IMPORT.cmd.shortcut().into()),
        (tr!("源码与排版分栏"), SPLIT.cmd.shortcut().into()),
        (tr!("分栏时切换输入焦点"), "F6".into()),
        (
            tr!("搜索命令 / 文档标题"),
            group(&[Cmd::Commands(false), HEADINGS.cmd]),
        ),
        (
            tr!("快速插入标题、表格、公式等"),
            tr!("在空行输入 /").into(),
        ),
        (
            tr!("快速打开 / 跨文件搜索"),
            group(&[QUICK_OPEN.cmd, WORKSPACE_SEARCH.cmd]),
        ),
        (tr!("返回 / 前进"), group(&[BACK.cmd, FORWARD.cmd])),
        (
            tr!("选择行 / 复制到下一行"),
            group(&[SELECT_LINE.cmd, DUPLICATE_LINE.cmd]),
        ),
        (
            tr!("带格式复制 / 粘贴纯文本"),
            group(&[COPY_FORMATTED.cmd, PASTE_PLAIN.cmd]),
        ),
        (tr!("上下移动行"), group(&[LINE_UP.cmd, LINE_DOWN.cmd])),
        (
            tr!("上下移动章节"),
            group(&[CHAPTER_UP.cmd, CHAPTER_DOWN.cmd]),
        ),
        (
            tr!("提升 / 降低章节级别"),
            group(&[PROMOTE.cmd, DEMOTE.cmd]),
        ),
        (
            tr!("折叠或展开章节 / 展开全部"),
            group(&[FOLD.cmd, EXPAND_ALL.cmd]),
        ),
        (tr!("预览与导出 PDF"), PDF.cmd.shortcut().into()),
        (tr!("编辑与源码切换"), SOURCE.cmd.shortcut().into()),
        (
            tr!("上一个 / 下一个文档"),
            "Ctrl + Shift + Tab / Ctrl + Tab".into(),
        ),
        (
            tr!("查找 / 替换 / 跳转到行"),
            group(&[FIND.cmd, REPLACE.cmd, GOTO.cmd]),
        ),
        (tr!("撤销 / 重做"), group(&[Cmd::Undo, Cmd::Redo])),
        (
            tr!("粗体 / 斜体 / 下划线"),
            group(&[BOLD.cmd, ITALIC.cmd, UNDERLINE.cmd]),
        ),
        (tr!("标题级别"), "Ctrl + 1 … 6".into()),
        (
            tr!("行内代码 / 手动分页"),
            group(&[INLINE_CODE.cmd, PAGE_BREAK.cmd]),
        ),
        (tr!("链接 / 行内公式"), group(&[LINK.cmd, INLINE_MATH.cmd])),
        (tr!("独立公式"), MATH.cmd.shortcut().into()),
        (tr!("在表格单元格间移动"), "Tab / Shift + Tab".into()),
        (tr!("在表格下方 / 上方插行"), "Enter / Shift + Enter".into()),
        (
            tr!("公式模板 / 图表模板"),
            group(&[EQUATION.cmd, DIAGRAM.cmd]),
        ),
        (tr!("上一个 / 下一个匹配项"), "Shift + F3 / F3".into()),
        (tr!("结束公式或代码块编辑"), "Ctrl + Enter / Esc".into()),
        (tr!("放大公式、图表或图片"), tr!("Ctrl + 点击").into()),
        (tr!("打开链接"), tr!("Ctrl + 点击").into()),
        (
            tr!("侧栏 / 专注 / 全屏"),
            group(&[SIDEBAR.cmd, FOCUS.cmd, FULL.cmd]),
        ),
        (
            tr!("放大 / 缩小 / 还原"),
            tr!("Ctrl + 加号 / 减号 / 0").into(),
        ),
    ];
    ScrollArea::vertical()
        .max_height(height.max(135.))
        .show(ui, |ui| {
            Grid::new("shortcuts")
                .num_columns(2)
                .max_col_width(((ui.available_width() - 42.) / 2.).max(100.))
                .spacing(vec2(32., 10.))
                .show(ui, |ui| {
                    for (title, key) in shortcuts {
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
                tr!("完成")
            } else if cfg!(windows) {
                tr!("打开系统设置")
            } else {
                tr!("确认设置")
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
            if ui.add_sized([76., 32.], Button::new(tr!("取消"))).clicked() {
                answer = Answer::Cancel;
            }
        } else if matches!(*dialog, Dialog::Reload(_)) {
            if ui
                .add_sized(
                    [118., 32.],
                    Button::new(RichText::new(tr!("放弃并重新加载")).color(t.error)),
                )
                .clicked()
            {
                answer = Answer::Confirm;
            }
            if ui.add_sized([76., 32.], Button::new(tr!("取消"))).clicked() {
                answer = Answer::Cancel;
            }
        } else if matches!(dialog, Dialog::Dirty(_)) {
            if ui
                .add_sized(
                    [76., 32.],
                    Button::new(RichText::new(tr!("保存")).color(Color32::WHITE)).fill(t.button),
                )
                .clicked()
            {
                answer = Answer::Confirm;
            }
            if ui.add_sized([76., 32.], Button::new(tr!("取消"))).clicked() {
                answer = Answer::Cancel;
            }
            if ui
                .add_sized(
                    [76., 32.],
                    Button::new(RichText::new(tr!("不保存")).color(t.error)),
                )
                .clicked()
            {
                answer = Answer::Discard;
            }
        } else if ui
            .add_sized([82., 32.], Button::new(tr!("知道了")))
            .clicked()
        {
            answer = Answer::Cancel;
        }
    });

    answer
}

impl Rabbit {
    pub(super) fn standard_dialog(&mut self, ui: &Ui, t: Palette) {
        let screen = ui.max_rect();
        let ctx = ui.ctx();
        let Some(mut dialog) = self.overlays.dialog.take() else {
            return;
        };
        let title = match dialog {
            Dialog::Settings(page) => return self.show_settings(ui, t, page),
            Dialog::Updates => return self.show_updates(ui, t),
            Dialog::Bundle(panel) => {
                self.show_bundle(panel, t);
                return;
            }
            Dialog::Review(_) => {
                self.overlays.dialog = Some(dialog);
                self.show_review(t);
                return;
            }
            Dialog::Dirty(_) => tr!("保存修改？"),
            Dialog::Reload(_) => tr!("重新加载文档？"),
            Dialog::Error(_) => tr!("无法完成操作"),
            Dialog::DefaultEditor(_) => tr!("打开 Markdown 文稿"),
            Dialog::Help => tr!("键盘快捷键"),
            Dialog::Reports => tr!("转换记录"),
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
                            RichText::new(tr!("将 Rabbit 设为默认 Markdown 编辑器"))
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
                    Dialog::Settings(_)
                    | Dialog::Review(_)
                    | Dialog::Bundle(_)
                    | Dialog::Updates => (),
                    Dialog::Reports => {
                        retry =
                            self.report_panel(ui, t, (screen.height() - 234.).clamp(120., 550.));
                    }
                    Dialog::Dirty(id) => {
                        if let Some(tab) = self.session.tabs().iter().find(|tab| tab.id == *id) {
                            ui.label(msg!("“{0}” 有未保存的修改。", tab.title));
                        }
                    }
                    Dialog::Reload(_) => {
                        ui.label(tr!(
                            "重新加载会丢失未保存的修改。要保留两份内容，请先另存为。"
                        ));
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
            self.overlays.dialog = Some(dialog);
        } else if let Dialog::DefaultEditor(checked) = dialog {
            self.answer_default_editor(checked && answer == Answer::Confirm);
        } else if let Dialog::Reload(id) = dialog {
            if answer == Answer::Confirm && self.tab().id == id {
                self.reload();
            }
        } else if let Dialog::Dirty(id) = dialog
            && let Some(i) = self.session.tabs().iter().position(|tab| tab.id == id)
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
