//! Render export settings, background progress or the finished volume index.
use super::Panel;
use crate::app::{model, theme::*};
use eframe::egui::*;
use rabbit_markdown::convert::{Format, LAYOUT_LIMIT, volumes::Stage};

pub(super) enum Action {
    Start,
    New,
    Close,
}

fn primary(t: Palette, title: &'static str) -> Button<'static> {
    Button::new(RichText::new(title).color(Color32::WHITE))
        .fill(t.button)
        .corner_radius(7)
        .min_size(vec2(102., 34.))
}

impl Panel {
    fn header(&self, ui: &mut Ui, t: Palette) {
        ui.horizontal(|ui| {
            ui.label(RichText::new(tr!("分卷导出")).font(bold(20.)).color(t.ink));
            let scope = format!("{}  ·  {}", self.scope, model::size(self.length));
            ui.label(RichText::new(scope).font(font(13.)).color(t.minor));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let (r, _) =
                    ui.allocate_exact_size(vec2(ui.available_width(), 25.), Sense::hover());
                let galley = ui
                    .painter()
                    .layout_no_wrap(self.name.clone(), font(13.), t.minor);
                let width = galley.size().x.min(r.width());
                short(
                    ui.painter(),
                    r.right_center() - vec2(width, 0.),
                    &self.name,
                    font(13.),
                    t.minor,
                    width,
                );
            });
        });
    }

    fn completed(&mut self, ui: &mut Ui, t: Palette, interactive: bool) -> Option<Action> {
        let done = self.done.as_ref()?;
        let mut action = None;
        ui.separator();
        ui.label(
            RichText::new(msg!(
                "已导出 {0} 卷 {1} 和一份网页总目录",
                done.count,
                self.settings.format.label()
            ))
            .font(bold(15.))
            .color(t.ok),
        );
        let path = done.index.display().to_string();
        ui.label(RichText::new(&path).font(font(13.)).color(t.minor));
        if !done.notes.is_empty() {
            ScrollArea::vertical().max_height(120.).show(ui, |ui| {
                for msg in &done.notes {
                    ui.label(
                        RichText::new(crate::app::i18n::diagnostic(msg))
                            .font(font(13.))
                            .color(t.minor),
                    );
                }
            });
        }
        ui.horizontal(|ui| {
            if ui.button(tr!("再导出")).clicked() {
                action = Some(Action::New);
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.add(primary(t, tr!("打开总目录"))).clicked() && interactive {
                    if done.index.is_file() {
                        ui.ctx().open_url(OpenUrl::new_tab(path.clone()));
                    } else {
                        self.error = Some(tr!("总目录已移动，请检查文件位置。").into());
                    }
                }
                if ui.button(tr!("复制路径")).clicked() {
                    ui.ctx().copy_text(path);
                }
                if ui.button(tr!("关闭")).clicked() {
                    action = Some(Action::Close);
                }
            });
        });
        action
    }

    fn progress(&self, ui: &mut Ui, t: Palette, title: String, pct: f32) -> Option<Action> {
        let mut action = None;
        ui.separator();
        ui.label(RichText::new(title).font(bold(15.)).color(t.accent));
        ui.add(ProgressBar::new(pct).fill(t.button).show_percentage());
        ui.label(
            RichText::new(tr!("可以继续编辑。导出内容以开始分卷时为准。"))
                .font(font(13.))
                .color(t.minor),
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if ui.add(primary(t, tr!("后台运行"))).clicked() {
                action = Some(Action::Close);
            }
            if let Some(job) = &self.running
                && !matches!(job.stage(), Stage::Publishing | Stage::Cancelled)
                && ui.button(tr!("取消导出")).clicked()
            {
                job.cancel();
            }
        });
        action
    }

    fn destination(
        &mut self,
        ui: &mut Ui,
        t: Palette,
        interactive: bool,
        dialog: &rfd::FileDialog,
    ) {
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(tr!("保存位置"))
                    .font(font(13.))
                    .color(t.minor),
            );
            let path = self
                .parent
                .as_ref()
                .map(|p| p.display().to_string())
                .unwrap_or_else(|| tr!("请选择上级文件夹").into());
            let (r, resp) = ui.allocate_exact_size(
                vec2((ui.available_width() - 90.).max(35.), 30.),
                Sense::hover(),
            );
            short(
                ui.painter(),
                r.left_center(),
                &path,
                font(13.),
                t.text,
                r.width(),
            );
            resp.on_hover_text(path);
            if ui
                .add_sized([74., 30.], Button::new(tr!("选择…")))
                .clicked()
                && interactive
            {
                let mut picker = dialog
                    .clone()
                    .set_title(tr!("选择上级文件夹，将在里面新建分卷目录"));
                if let Some(parent) = &self.parent {
                    picker = picker.set_directory(parent);
                }
                if let Some(parent) = picker.pick_folder() {
                    self.parent = Some(parent);
                    self.error = None;
                }
            }
        });
    }

    fn configure(
        &mut self,
        ui: &mut Ui,
        t: Palette,
        screen_height: f32,
        compact: bool,
        interactive: bool,
        dialog: &rfd::FileDialog,
    ) -> Option<Action> {
        let mut action = None;
        let large = self.length > LAYOUT_LIMIT;
        let budget = if compact { 337. } else { 387. }
            + if large && !compact { 38. } else { 0. }
            + if self.error.is_some() { 34. } else { 0. };
        let height = ((screen_height - budget) / 26.).floor().clamp(1., 6.) * 26.;
        if large && !compact {
            ui.label(
                RichText::new(tr!(
                    "文稿超过单次排版上限，可分卷导出。每卷尽量保持章节、表格和代码完整。"
                ))
                .font(font(13.))
                .color(t.minor),
            );
        }
        self.setup(ui, t, compact);
        self.plan_rows(ui, t, height);
        self.destination(ui, t, interactive, dialog);
        ui.horizontal(|ui| {
            if self.settings.format != Format::Markdown {
                let mut serial = self.settings.jobs == 1;
                if ui
                    .checkbox(
                        &mut serial,
                        RichText::new(tr!("节省内存")).font(font(13.)).color(t.text),
                    )
                    .on_hover_text(tr!("逐卷排版，降低内存占用。关闭时按电脑性能并行排版。"))
                    .changed()
                {
                    self.settings.jobs = usize::from(serial);
                }
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let enabled = self.parent.is_some() && !matches!(self.planned, Some(Err(_)));
                let shortcut = ui.input(|i| i.modifiers.command && i.key_pressed(Key::Enter));
                if ui
                    .add_enabled(enabled, primary(t, tr!("开始导出")))
                    .on_hover_text("Ctrl + Enter")
                    .clicked()
                    || enabled && shortcut
                {
                    action = Some(Action::Start);
                }
                if ui.add_sized([65., 34.], Button::new(tr!("取消"))).clicked() {
                    action = Some(Action::Close);
                }
                let hint = tr!("新建文件夹，重名自动编号");
                if text_width(ui.painter(), hint, font(12.5)) <= ui.available_width() {
                    ui.label(RichText::new(hint).font(font(12.5)).color(t.minor));
                }
            });
        });
        action
    }

    pub(super) fn panel(
        &mut self,
        ui: &mut Ui,
        t: Palette,
        interactive: bool,
        dialog: &rfd::FileDialog,
    ) -> Option<Action> {
        let screen = ui.max_rect();
        let response = Modal::new(Id::unique("rabbit-volumes"))
            .frame(
                Frame::popup(ui.style())
                    .inner_margin(22)
                    .corner_radius(14)
                    .fill(t.panel)
                    .stroke(Stroke::new(1., t.border)),
            )
            .show(ui.ctx(), |ui| {
                ui.set_width((screen.width() - 82.).clamp(325., 552.));
                let compact = screen.height() < 515.;
                ui.spacing_mut().item_spacing = vec2(10., if compact { 7. } else { 11. });
                self.header(ui, t);
                let action = if self.done.is_some() {
                    self.completed(ui, t, interactive)
                } else if let Some((title, pct)) = self.status() {
                    self.progress(ui, t, title, pct)
                } else {
                    self.configure(ui, t, screen.height(), compact, interactive, dialog)
                };
                if let Some(e) = &self.error {
                    ui.colored_label(t.error, e);
                }
                action
            });
        if response.should_close() {
            Some(Action::Close)
        } else {
            response.inner
        }
    }
}
