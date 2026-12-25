//! Each file is committed atomically. Stopping a batch lets in-flight jobs
//! finish without claiming any more files.
use super::{
    Rabbit,
    jobs::{Completion, Message, Outcome, guarded},
    model,
    theme::*,
};
use eframe::egui::*;
use egui_phosphor::regular as ph;
use rabbit_markdown::{
    convert::{self, Format, job},
    storage,
};
use std::{
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

fn localized_notes(notes: &[String], separator: &str) -> String {
    notes
        .iter()
        .map(|s| crate::app::i18n::diagnostic(s))
        .collect::<Vec<_>>()
        .join(separator)
}

pub(super) struct Item {
    pub path: PathBuf,
    pub result: Result<Vec<String>, crate::app::i18n::ErrorChain>,
}
pub(super) struct Batch {
    pub visible: bool,
    pub sources: Vec<PathBuf>,
    pub folder: Option<PathBuf>,
    pub format: Format,
    pub reports: Vec<Item>,
    pub started: usize,
    serial: bool,
    pub running: Option<Arc<AtomicBool>>,
    pub finished: bool,
    error: Option<String>,
}
impl Default for Batch {
    fn default() -> Self {
        Self {
            visible: false,
            sources: vec![],
            folder: None,
            format: Format::Markdown,
            reports: vec![],
            started: 0,
            serial: false,
            running: None,
            finished: false,
            error: None,
        }
    }
}
impl Batch {
    pub fn add(&mut self, paths: impl IntoIterator<Item = PathBuf>) {
        if self.running.is_some() || self.finished {
            return;
        }
        self.error = None;
        for path in paths {
            if !convert::needs_import(&path) && Format::from_path(&path).is_err() {
                self.error = Some(tr!("已跳过不支持的格式。").into());
                continue;
            }
            if self.folder.is_none() && !model::installed_guide(&path) {
                self.folder = Some(storage::parent(&path).join(tr!("Rabbit 导出")));
            }
            if !self.sources.contains(&path) {
                self.sources.push(path);
            }
        }
    }
    pub fn summary(&self) -> String {
        let n = self.reports.len();
        let failed = self.reports.iter().filter(|r| r.result.is_err()).count();
        let mut msg = msg!("成功 {0} 份", n - failed);
        if failed != 0 {
            msg.push_str(&msg!("，失败 {0} 份", failed));
        }
        if n < self.sources.len() {
            msg.push_str(&msg!("，未处理 {0} 份", self.sources.len() - n));
        }
        msg
    }
    fn list(&mut self, ui: &mut Ui, t: Palette, locked: bool, height: f32) {
        let mut remove = None;
        let frame = Frame::new()
            .fill(t.paper)
            .corner_radius(9)
            .stroke(Stroke::new(1., t.border))
            .inner_margin(6);
        frame.show(ui, |ui| {
            let w = ui.available_width();
            if self.sources.is_empty() {
                let (rect, _) = ui.allocate_exact_size(vec2(w, height), Sense::hover());
                let y = rect.center().y;
                glyph(
                    ui.painter(),
                    pos2(rect.center().x, y - 21.),
                    ph::FILES,
                    28.,
                    t.marker,
                );
                ui.painter().text(
                    pos2(rect.center().x, y + 6.),
                    Align2::CENTER_CENTER,
                    tr!("将文档拖到这里，也可以点上方的「添加文件」"),
                    font(14.),
                    t.text,
                );
                if height >= 110. {
                    ui.painter().text(
                        pos2(rect.center().x, y + 29.),
                        Align2::CENTER_CENTER,
                        tr!("文档、网页、电子书、演示文稿、表格与扫描件"),
                        font(12.),
                        t.muted,
                    );
                }
            } else {
                ui.spacing_mut().item_spacing.y = 0.;
                ScrollArea::vertical()
                    .id_salt("conversion-items")
                    .max_height(height)
                    .auto_shrink([false, false])
                    .show_rows(ui, 36., self.sources.len(), |ui, range| {
                        for i in range {
                            let (rect, resp) = ui.allocate_exact_size(
                                vec2(ui.available_width(), 36.),
                                Sense::hover(),
                            );
                            let y = rect.center().y;
                            let source = &self.sources[i];
                            if resp.hovered() {
                                ui.painter().rect_filled(rect, 5, t.hover);
                            }
                            let mut info = source.display().to_string();
                            let (icon, color, caption) = match self.reports.get(i) {
                                Some(item) => match &item.result {
                                    Ok(notes) => {
                                        info.push_str(&format!("\n→ {}", item.path.display()));
                                        if !notes.is_empty() {
                                            info.push_str(&format!(
                                                "\n{}",
                                                localized_notes(notes, "\n")
                                            ));
                                        }
                                        if notes.is_empty() {
                                            (ph::CHECK_CIRCLE, t.ok, model::file_name(&item.path))
                                        } else {
                                            (
                                                ph::WARNING_CIRCLE,
                                                t.accent,
                                                tr!("已完成，含提示").into(),
                                            )
                                        }
                                    }
                                    Err(reason) => {
                                        info.push_str(&format!("\n{reason}"));
                                        (ph::WARNING_CIRCLE, t.error, tr!("转换失败").into())
                                    }
                                },
                                None if self.running.is_some() && i < self.started => {
                                    (ph::CLOCK, t.accent, tr!("正在转换…").into())
                                }
                                None if self.finished => {
                                    (ph::MINUS_CIRCLE, t.muted, tr!("未处理").into())
                                }
                                None => (
                                    ph::FILE_TEXT,
                                    t.muted,
                                    if locked {
                                        tr!("等待中").into()
                                    } else {
                                        String::new()
                                    },
                                ),
                            };
                            let p = ui.painter();
                            glyph(p, pos2(rect.left() + 17., y), icon, 17., color);
                            short(
                                p,
                                pos2(rect.left() + 34., y),
                                &model::file_name(source),
                                font(13.5),
                                t.text,
                                if locked {
                                    rect.width() * 0.56 - 40.
                                } else {
                                    rect.width() - 82.
                                },
                            );
                            resp.on_hover_text(info);
                            if locked {
                                short(
                                    p,
                                    pos2(rect.left() + rect.width() * 0.59, y),
                                    &caption,
                                    font(12.5),
                                    color,
                                    rect.width() * 0.4 - 12.,
                                );
                            } else if icon_button(
                                ui,
                                t,
                                ("remove-batch", i),
                                bounds(rect.right() - 34., y - 14., 28., 28.),
                                ph::X,
                                tr!("移除"),
                                false,
                            ) {
                                remove = Some(i);
                            }
                        }
                    });
            }
        });
        if let Some(i) = remove {
            self.sources.remove(i);
        }
    }
    fn panel(
        &mut self,
        ui: &mut Ui,
        t: Palette,
        interactive: bool,
        workspace: &super::workspace::Workspace,
        dialog: &rfd::FileDialog,
    ) -> bool {
        let ctx = ui.ctx().clone();
        let screen = ui.max_rect();
        let mut start = false;
        let mut close = false;
        let locked = self.running.is_some() || self.finished;
        let response = Modal::new(Id::unique("batch-conversion"))
            .frame(
                Frame::popup(ui.style())
                    .inner_margin(22)
                    .corner_radius(14)
                    .fill(t.panel)
                    .stroke(Stroke::new(1., t.border)),
            )
            .show(&ctx, |ui| {
                ui.set_width((screen.width() - 86.).min(565.));
                ui.spacing_mut().item_spacing = vec2(9., 11.);
                let width = ui.available_width();
                ui.horizontal(|ui| {
                    ui.label(RichText::new(tr!("批量转换")).font(bold(20.)).color(t.ink));
                    ui.label(
                        RichText::new(msg!("{0} 份文档", self.sources.len()))
                            .font(font(13.))
                            .color(t.muted),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if locked {
                            if ui
                                .button(if self.finished {
                                    tr!("关闭")
                                } else {
                                    tr!("后台运行")
                                })
                                .clicked()
                            {
                                close = true;
                            }
                        } else {
                            if ui
                                .add_sized([90., 30.], Button::new(tr!("添加文件")))
                                .clicked()
                                && interactive
                                && let Some(files) = workspace
                                    .picker(dialog.clone())
                                    .set_title(tr!("选择要转换的文档"))
                                    .add_filter(tr!("支持的文档"), &convert::all_inputs())
                                    .pick_files()
                            {
                                self.add(files);
                            }
                            if !self.sources.is_empty() && ui.button(tr!("清空")).clicked() {
                                self.sources.clear();
                            }
                        }
                    });
                });
                self.list(ui, t, locked, (screen.height() - 341.).clamp(72., 214.));
                if !locked {
                    ui.label(RichText::new(tr!("转换为")).font(bold(13.)).color(t.minor));
                    ui.horizontal(|ui| {
                        let w = (width - ui.spacing().item_spacing.x * 4.) / 5.;
                        for f in [
                            Format::Markdown,
                            Format::Word,
                            Format::Pdf,
                            Format::Latex,
                            Format::Html,
                        ] {
                            let selected = f == self.format;
                            let button = Button::new(
                                RichText::new(f.label())
                                    .font(if selected { bold(13.) } else { font(13.) })
                                    .color(if selected { t.accent } else { t.text }),
                            )
                            .fill(if selected { t.selected } else { t.paper })
                            .corner_radius(7)
                            .stroke(Stroke::new(1., if selected { t.marker } else { t.border }));
                            if ui.add_sized([w, 33.], button).clicked() {
                                self.format = f;
                            }
                        }
                    });
                }
                ui.horizontal(|ui| {
                    ui.label(RichText::new(tr!("保存到")).font(bold(13.)).color(t.minor));
                    let path = self
                        .folder
                        .as_ref()
                        .map(|p| p.display().to_string())
                        .unwrap_or_else(|| tr!("请选择输出文件夹").to_owned());
                    let action = if locked {
                        tr!("复制路径")
                    } else {
                        tr!("选择…")
                    };
                    let button_width = (text_width(ui.painter(), action, font(14.)) + 20.).max(76.);
                    let path_width =
                        ui.available_width() - button_width - ui.spacing().item_spacing.x;
                    let (rect, r) = ui.allocate_exact_size(vec2(path_width, 30.), Sense::hover());
                    short(
                        ui.painter(),
                        rect.left_center(),
                        &path,
                        font(13.),
                        t.text,
                        rect.width(),
                    );
                    r.on_hover_text(path.clone());
                    if locked {
                        if ui
                            .add_sized([button_width, 30.], Button::new(action))
                            .clicked()
                        {
                            ctx.copy_text(path);
                        }
                    } else if ui
                        .add_sized([button_width, 30.], Button::new(action))
                        .clicked()
                        && interactive
                        && let Some(folder) = dialog
                            .clone()
                            .set_title(tr!("选择输出文件夹"))
                            .pick_folder()
                    {
                        self.folder = Some(folder);
                    }
                });
                if let Some(err) = &self.error {
                    ui.colored_label(t.error, err);
                }
                if let Some(cancel) = &self.running {
                    let fraction = self.reports.len() as f32 / self.sources.len().max(1) as f32;
                    ui.add(ProgressBar::new(fraction).fill(t.button).show_percentage());
                    ui.horizontal(|ui| {
                        ui.label(msg!(
                            "正在转换为 {0}    {1} / {2}",
                            self.format.label(),
                            self.reports.len(),
                            self.sources.len()
                        ));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let stopping = cancel.load(Ordering::Relaxed);
                            if ui
                                .add_enabled(
                                    !stopping,
                                    Button::new(if stopping {
                                        tr!("当前任务完成后停止")
                                    } else {
                                        tr!("停止转换")
                                    }),
                                )
                                .clicked()
                            {
                                cancel.store(true, Ordering::Relaxed);
                            }
                        });
                    });
                } else if self.finished {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(self.summary()).font(bold(14.)).color(t.ink));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui
                                .add_sized(
                                    [100., 34.],
                                    Button::new(
                                        RichText::new(tr!("再转一批")).color(Color32::WHITE),
                                    )
                                    .fill(t.button),
                                )
                                .clicked()
                            {
                                *self = Self {
                                    visible: true,
                                    format: self.format,
                                    ..Default::default()
                                };
                            }
                            if ui.button(tr!("复制结果")).clicked() {
                                let mut report = String::new();
                                for (source, item) in self.sources.iter().zip(&self.reports) {
                                    let out = match &item.result {
                                        Ok(notes) => {
                                            format!(
                                                "{} {}",
                                                item.path.display(),
                                                localized_notes(notes, " ")
                                            )
                                        }
                                        Err(err) => err.to_string(),
                                    };
                                    report.push_str(&format!("{} → {out}\n", source.display()));
                                }
                                ctx.copy_text(report);
                            }
                        });
                    });
                } else {
                    ui.horizontal(|ui| {
                        ui.checkbox(
                            &mut self.serial,
                            RichText::new(tr!("节省内存")).font(font(13.)).color(t.text),
                        )
                        .on_hover_text(tr!("一次只转换一个文件。关闭时可同时转换多份小文稿。"));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let enabled = !self.sources.is_empty() && self.folder.is_some();
                            let button =
                                Button::new(RichText::new(tr!("开始转换")).color(Color32::WHITE))
                                    .fill(t.button)
                                    .min_size(vec2(100., 35.));
                            if ui.add_enabled(enabled, button).clicked() {
                                start = true;
                            }
                            if ui.add_sized([68., 35.], Button::new(tr!("取消"))).clicked() {
                                close = true;
                            }
                            let caption = if self.format == Format::Pdf {
                                tr!("沿用最近的 PDF 页面设置")
                            } else {
                                tr!("使用已保存的文件，重名自动编号")
                            };
                            if text_width(ui.painter(), caption, font(12.5)) <= ui.available_width()
                            {
                                ui.label(RichText::new(caption).font(font(12.5)).color(t.muted));
                            }
                        });
                    });
                }
            });
        if response.should_close() || close {
            self.visible = false;
        }
        start
    }
}

impl Rabbit {
    pub(super) fn show_batch(&mut self, ui: &mut Ui, t: Palette) {
        if self.batch.visible && self.overlays.dialog.is_none() {
            let dialog = self.file_dialog();
            if self
                .batch
                .panel(ui, t, self.interactive, &self.workspace, &dialog)
            {
                self.start_batch();
            }
        }
    }
    pub(super) fn start_batch(&mut self) {
        if self.batch.running.is_some() || self.batch.sources.is_empty() {
            return;
        }
        let Some(folder) = self.batch.folder.clone() else {
            return;
        };
        let sources = self.batch.sources.clone();
        let fmt = self.batch.format;
        let options = job::BatchOptions {
            jobs: usize::from(self.batch.serial),
            pdf: (fmt == Format::Pdf).then_some(self.prefs.pdf),
            input: None,
        };
        let cancel = Arc::new(AtomicBool::new(false));
        self.batch.running = Some(cancel.clone());
        self.batch.reports.clear();
        self.batch.started = 0;
        self.batch.finished = false;
        self.batch.error = None;
        let ctx = self.ctx.clone();
        let sender = self.jobs.sender();
        let started = self.background(move || {
            Completion::BatchFinished(guarded(|| {
                std::fs::create_dir_all(&folder)?;
                let jobs = job::plan(&sources, &folder, fmt)?;
                job::run_batch(&jobs, &options, &cancel, |event| {
                    let msg = match event {
                        job::BatchEvent::Started(i) => Message::BatchStarted(i + 1),
                        job::BatchEvent::Finished(job, result) => Message::BatchItem(Item {
                            path: job.target.clone(),
                            result: result.map_err(Into::into),
                        }),
                    };
                    if sender.send(msg).is_err() {
                        cancel.store(true, Ordering::Release);
                    }
                    ctx.request_repaint();
                })
            }))
        });
        if !started {
            self.batch.running = None;
        }
    }
    pub(super) fn batch_done(&mut self, outcome: Outcome<()>) {
        self.batch.running = None;
        if let Err(reason) = outcome {
            self.batch.error = Some(reason);
            self.batch.visible = true;
            return;
        }
        self.batch.finished = true;
        if !self.batch.visible {
            self.notice(msg!(
                "批量转换结束，{0}。在「导出」中查看结果。",
                self.batch.summary()
            ));
        }
    }
}
