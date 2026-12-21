//! Opened only by the user. Errors, progress and release decisions live here.
use super::{Dialog, Rabbit, Task, current, github};
use crate::app::theme::*;
use eframe::egui::*;
use std::{sync::atomic::Ordering, time::Duration};

enum Action {
    Check,
    Ignore,
    Download,
    Update,
    Install,
    Cancel,
    Close,
}

fn primary(label: &str, t: Palette) -> Button<'_> {
    Button::new(RichText::new(label).color(Color32::WHITE))
        .fill(t.button)
        .min_size(vec2(104., 33.))
}

impl Rabbit {
    pub(in crate::app) fn set_auto_updates(&mut self, checking: bool) {
        if !self.updates.store_managed() && checking != self.prefs.check_updates {
            self.prefs.check_updates = checking;
            if !checking && self.updates.task() == Some(Task::Check { manual: false }) {
                self.updates.cancel();
            }
            self.persist();
        }
    }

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
                let action_width = [tr!("关闭"), tr!("仅下载"), tr!("更新并重启")]
                    .iter()
                    .map(|label| (text_width(ui.painter(), label, font(14.)) + 26.).max(82.))
                    .sum::<f32>();
                ui.set_width(action_width.max(435.).min(ctx.content_rect().width() - 80.));
                ui.spacing_mut().item_spacing = vec2(9., 11.);
                ui.horizontal(|ui| {
                    ui.image((self.logo.id(), vec2(36., 36.)));
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 2.;
                        ui.label(
                            RichText::new(tr!("Rabbit 更新"))
                                .font(bold(18.))
                                .color(t.ink),
                        );
                        ui.label(
                            RichText::new(msg!("当前版本  {0}", current()))
                                .font(font(13.))
                                .color(t.minor),
                        );
                    });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.link(tr!("发行说明")).clicked() {
                            ctx.open_url(OpenUrl::new_tab(github::RELEASES));
                        }
                    });
                });
                let status_action = if self.updates.work.is_some()
                    || self.updates.report.version.is_some()
                    || self.updates.report.error.is_some()
                    || self.updates.problem.is_some()
                {
                    ui.separator();
                    self.update_status(ui, t)
                } else {
                    None
                };
                ui.separator();
                let ignore_label = self
                    .updates
                    .newer()
                    .filter(|_| self.updates.work.is_none() && !self.updates.awaiting_drafts())
                    .map(|version| {
                        if self.prefs.ignored_update.as_deref() == Some(&version.to_string()) {
                            tr!("恢复此版本提示")
                        } else {
                            tr!("忽略这个版本")
                        }
                    });
                let auto_label = tr!("每天自动检查更新");
                let label_width = |s| text_width(ui.painter(), s, font(14.));
                let stacked = ignore_label.is_some_and(|s| {
                    label_width(auto_label) + label_width(s) + 48. > ui.available_width()
                });
                let layout = if stacked {
                    Layout::top_down(Align::Min)
                } else {
                    Layout::left_to_right(Align::Center)
                };
                ui.allocate_ui_with_layout(vec2(ui.available_width(), 18.), layout, |ui| {
                    ui.checkbox(&mut checking, auto_label);
                    if let Some(label) = ignore_label
                        && ui.link(label).clicked()
                    {
                        action = Some(Action::Ignore);
                    }
                });
                ui.add_space(6.);
                ui.horizontal(|ui| {
                    ui.set_min_height(34.);
                    action = self
                        .update_actions(ui, t)
                        .or(status_action)
                        .or(action.take());
                });
            });
        self.set_auto_updates(checking);
        if response.should_close() || matches!(action, Some(Action::Close)) {
            if self.updates.task() == Some(Task::Verify) || self.updates.awaiting_drafts() {
                self.updates.cancel();
            }
            return;
        }
        self.overlays.dialog = Some(Dialog::Updates);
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
            Some(Action::Download) if self.interactive => self.updates.download(ctx, false),
            Some(Action::Update) if self.interactive => self.updates.download(ctx, true),
            Some(Action::Install) if self.interactive && self.can_install() => {
                self.updates.restart = true;
            }
            Some(Action::Cancel) => self.updates.cancel(),
            _ => {}
        }
    }

    fn update_status(&self, ui: &mut Ui, t: Palette) -> Option<Action> {
        let updates = &self.updates;
        let report = &updates.report;
        let version = updates.newer();
        if let Some(work) = &updates.work {
            ui.ctx().request_repaint_after(Duration::from_millis(120));
            let label = match work.task {
                Task::Check { .. } => tr!("正在检查更新…"),
                Task::Download if updates.restart => tr!("下载后将自动重启"),
                Task::Download => tr!("正在下载更新…"),
                Task::Verify => tr!("正在校验安装包…"),
            };
            let total = work.progress.total.load(Ordering::Acquire);
            let bytes = work.progress.received.load(Ordering::Acquire);
            ui.horizontal(|ui| {
                ui.label(RichText::new(label).font(bold(15.)).color(t.ink));
                if total > 0 {
                    let mb = 1024. * 1024.;
                    let amount = format!("{:.1} / {:.1} MiB", bytes as f32 / mb, total as f32 / mb);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(RichText::new(amount).font(font(13.)).color(t.text));
                        if ui.available_width() >= 105.
                            && let Some(rate) = work.speed.label()
                        {
                            ui.label(RichText::new(rate).font(font(13.)).color(t.minor));
                        }
                    });
                }
            });
            if total > 0 {
                ui.add(
                    ProgressBar::new(bytes as f32 / total as f32)
                        .desired_height(9.)
                        .fill(t.button),
                );
            } else {
                ui.spinner();
            }
            return None;
        }
        let error = updates.problem.as_ref().or(report.error.as_ref());
        let summary = if let Some(version) = &version {
            if updates.ready.is_some() {
                msg!("{0} 已就绪", version)
            } else if self.prefs.ignored_update.as_deref() == Some(&version.to_string()) {
                msg!("已忽略版本 {0}", version)
            } else {
                msg!("发现新版本 {0}", version)
            }
        } else if error.is_some() {
            tr!("暂时无法检查更新").to_owned()
        } else {
            tr!("已是最新版本").to_owned()
        };
        // After a download-only request, keep Install well away from the
        // previous Download and Cancel targets, even on an instant cache hit.
        let mut action = None;
        let heading = RichText::new(summary).font(bold(16.)).color(t.ink);
        if updates.awaiting_drafts() {
            ui.label(
                RichText::new(tr!("正在暂存工作区…"))
                    .font(bold(16.))
                    .color(t.ink),
            );
            return None;
        }
        if updates.ready.is_some() {
            ui.horizontal(|ui| {
                let reserve =
                    (text_width(ui.painter(), tr!("安装并重启"), font(14.)) + 32.).max(118.);
                let title_width = (ui.available_width() - reserve).max(1.);
                ui.allocate_ui_with_layout(
                    vec2(title_width, 33.),
                    Layout::left_to_right(Align::Center),
                    |ui| ui.add(Label::new(heading).wrap()),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui
                        .add_enabled(self.can_install(), primary(tr!("安装并重启"), t))
                        .clicked()
                    {
                        action = Some(Action::Install);
                    }
                });
            });
        } else {
            ui.label(heading);
        }
        if let Some(problem) = error {
            ui.label(
                RichText::new(crate::app::i18n::diagnostic(problem))
                    .font(font(13.))
                    .color(t.error),
            );
        } else if updates.ready.is_some() && !self.can_install() {
            ui.label(
                RichText::new(
                    if self
                        .session
                        .tabs()
                        .iter()
                        .any(|tab| tab.edit.dirty() && (!self.prefs.recovery || tab.draft_failed))
                    {
                        tr!("请先保存文稿。")
                    } else {
                        tr!("正在等待文件任务完成…")
                    },
                )
                .font(font(13.))
                .color(t.minor),
            );
        }
        action
    }

    fn update_actions(&self, ui: &mut Ui, t: Palette) -> Option<Action> {
        let mut action = None;
        let updates = &self.updates;
        let version = updates.newer();
        if updates.awaiting_drafts() {
            if ui.button(tr!("取消更新")).clicked() {
                return Some(Action::Cancel);
            }
            return None;
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            // A late click on Cancel should at most dismiss the panel.
            let close_first = updates.ready.is_some() && updates.work.is_none();
            let close = |ui: &mut Ui| {
                ui.add_sized(
                    [74., 32.],
                    Button::new(
                        if updates.task() == Some(Task::Download) && updates.restart {
                            tr!("后台更新")
                        } else {
                            tr!("关闭")
                        },
                    ),
                )
                .clicked()
            };
            if close_first && close(ui) {
                action = Some(Action::Close);
            }
            if let Some(task) = updates.task() {
                if matches!(task, Task::Download | Task::Verify)
                    && ui
                        .add_sized(
                            [88., 32.],
                            Button::new(if updates.restart {
                                tr!("取消更新")
                            } else {
                                tr!("取消下载")
                            }),
                        )
                        .clicked()
                {
                    action = Some(Action::Cancel);
                }
            } else {
                if updates.ready.is_none() && version.is_some() {
                    if ui.add(primary(tr!("更新并重启"), t)).clicked() {
                        action = Some(Action::Update);
                    }
                    if ui
                        .add_sized([74., 32.], Button::new(tr!("仅下载")))
                        .clicked()
                    {
                        action = Some(Action::Download);
                    }
                } else {
                    let check = if version.is_some() {
                        Button::new(tr!("重新检查")).min_size(vec2(80., 32.))
                    } else {
                        primary(tr!("检查更新"), t)
                    };
                    if ui.add(check).clicked() {
                        action = Some(Action::Check);
                    }
                }
            }
            if !close_first && close(ui) {
                action = Some(Action::Close);
            }
        });
        action
    }
}
