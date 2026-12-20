//! Opened only by the user. Errors, progress and release decisions live here.
use super::{Dialog, Rabbit, Task, current, github};
use crate::app::theme::*;
use eframe::egui::*;
use std::{sync::atomic::Ordering, time::Duration};

enum Action {
    Check,
    Ignore,
    Download,
    Install,
    Cancel,
    Close,
}

impl Rabbit {
    pub(in crate::app) fn show_updates(&mut self, ui: &Ui, t: Palette) {
        let ctx = ui.ctx();
        let mut checking = self.prefs.check_updates;
        let mut action = None;
        let response = Modal::new(Id::unique("rabbit-updates"))
            .frame(
                Frame::popup(ui.style())
                    .inner_margin(22)
                    .corner_radius(14)
                    .fill(t.panel)
                    .stroke(Stroke::new(1., t.border)),
            )
            .show(ctx, |ui| {
                ui.set_width(435f32.min(ctx.content_rect().width() - 80.));
                ui.spacing_mut().item_spacing = vec2(9., 11.);
                ui.horizontal(|ui| {
                    ui.image((self.logo.id(), vec2(36., 36.)));
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 2.;
                        ui.label(RichText::new("Rabbit 更新").font(bold(18.)).color(t.ink));
                        ui.label(
                            RichText::new(format!("当前版本  {version}", version = current()))
                                .font(font(13.))
                                .color(t.minor),
                        );
                    });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.link("GitHub 发布页").clicked() {
                            ctx.open_url(OpenUrl::new_tab(github::RELEASES));
                        }
                    });
                });
                ui.separator();
                self.update_status(ui, t);
                ui.separator();
                ui.checkbox(&mut checking, "每天首次启动时自动检查更新");
                ui.label(
                    RichText::new("仅查询 GitHub 正式版。发现更新时只在设置图标上标记小点。")
                        .font(font(12.5))
                        .color(t.minor),
                );
                ui.add_space(1.);
                ui.horizontal(|ui| {
                    ui.set_min_height(34.);
                    action = self.update_actions(ui, t);
                });
            });
        if checking != self.prefs.check_updates {
            self.prefs.check_updates = checking;
            if !checking && self.updates.task() == Some(Task::Check { manual: false }) {
                self.updates.cancel();
            }
            self.persist();
        }
        if response.should_close() || matches!(action, Some(Action::Close)) {
            if self.updates.task() == Some(Task::Verify) {
                self.updates.cancel();
            }
            return;
        }
        self.dialog = Some(Dialog::Updates);
        match action {
            Some(Action::Ignore) => {
                if let Some(v) = self.updates.newer() {
                    let version = v.to_string();
                    self.prefs.ignored_update =
                        (self.prefs.ignored_update.as_ref() != Some(&version)).then_some(version);
                    self.persist();
                }
            }
            Some(Action::Check) if self.interactive => self.updates.check(ctx, true),
            Some(Action::Download) if self.interactive => self.updates.download(ctx),
            Some(Action::Install) if self.interactive && self.can_install() => {
                self.updates.prepare_install(ctx)
            }
            Some(Action::Cancel) => self.updates.cancel(),
            _ => {}
        }
    }

    fn update_status(&self, ui: &mut Ui, t: Palette) {
        let updates = &self.updates;
        let report = &updates.report;
        let version = updates.newer();
        if let Some(work) = &updates.work {
            ui.ctx().request_repaint_after(Duration::from_millis(120));
            let label = match work.task {
                Task::Check { .. } => "正在检查 GitHub 正式版…",
                Task::Download => "正在下载并校验安装包…",
                Task::Verify => "正在重新校验安装包…",
            };
            ui.label(RichText::new(label).font(bold(15.)).color(t.ink));
            let total = work.progress.total.load(Ordering::Acquire);
            let bytes = work.progress.received.load(Ordering::Acquire);
            if total > 0 {
                let mb = 1024. * 1024.;
                ui.add(
                    ProgressBar::new(bytes as f32 / total as f32)
                        .fill(t.button)
                        .text(format!(
                            "{:.1} / {:.1} MiB",
                            bytes as f32 / mb,
                            total as f32 / mb
                        )),
                );
            } else {
                ui.spinner();
            }
            return;
        }
        let error = updates.problem.as_ref().or(report.error.as_ref());
        let summary = if let Some(version) = &version {
            if updates.ready.is_some() {
                format!("已下载 {version}，SHA-256 校验通过")
            } else if self.prefs.ignored_update.as_deref() == Some(&version.to_string()) {
                format!("已忽略版本 {version}")
            } else {
                format!("发现新版本 {version}")
            }
        } else if error.is_some() {
            "暂时无法检查更新".to_owned()
        } else if report.version.is_some() {
            "已是最新版本".to_owned()
        } else {
            "检查是否有新版本".to_owned()
        };
        ui.label(RichText::new(summary).font(bold(16.)).color(t.ink));
        let detail = if let Some(problem) = error {
            problem.clone()
        } else if updates.ready.is_some() {
            if self.can_install() {
                "将退出 Rabbit 并打开系统安装程序，按提示完成升级。".into()
            } else {
                "请先保存所有文稿，等待后台文件任务完成后再安装。".into()
            }
        } else if let Some(version) = &version {
            github::file_name(version, std::env::consts::OS, std::env::consts::ARCH)
                .map(|name| format!("{name}  ·  下载后由你确认安装"))
                .unwrap_or_else(|| "请从 GitHub 发布页选择适合此设备的软件包。".into())
        } else if report.day.is_empty() {
            "可以手动检查并下载适合这台设备的安装包。".into()
        } else {
            format!("上次检查  {}", report.day)
        };
        ui.label(
            RichText::new(detail)
                .font(font(13.))
                .color(if error.is_some() { t.error } else { t.minor }),
        );
    }

    fn update_actions(&self, ui: &mut Ui, t: Palette) -> Option<Action> {
        let mut action = None;
        let updates = &self.updates;
        let version = updates.newer();
        if updates.work.is_none()
            && let Some(version) = &version
        {
            let ignored = self.prefs.ignored_update.as_deref() == Some(&version.to_string());
            if ui
                .link(if ignored {
                    "恢复此版本提示"
                } else {
                    "忽略这个版本"
                })
                .clicked()
            {
                action = Some(Action::Ignore);
            }
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let main = |label: &str| {
                Button::new(RichText::new(label).color(Color32::WHITE))
                    .fill(t.button)
                    .min_size(vec2(104., 33.))
            };
            if let Some(task) = updates.task() {
                if task == Task::Download
                    && ui.add_sized([88., 32.], Button::new("取消下载")).clicked()
                {
                    action = Some(Action::Cancel);
                }
            } else {
                if updates.ready.is_some() {
                    if ui
                        .add_enabled(self.can_install(), main("退出并安装"))
                        .clicked()
                    {
                        action = Some(Action::Install);
                    }
                } else if version.is_some() && ui.add(main("下载更新")).clicked() {
                    action = Some(Action::Download);
                }
                let check = if version.is_some() {
                    Button::new("重新检查").min_size(vec2(80., 32.))
                } else {
                    main("检查更新")
                };
                if ui.add(check).clicked() {
                    action = Some(Action::Check);
                }
            }
            if ui.add_sized([70., 32.], Button::new("关闭")).clicked() {
                action = Some(Action::Close);
            }
        });
        action
    }
}
