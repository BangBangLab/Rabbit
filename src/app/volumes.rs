//! Preview chapter boundaries on a snapshot, with an independently
//! cancellable worker for the eventual export.
mod panel;
mod settings;

use super::{
    Rabbit,
    jobs::{Completion, Outcome, guarded},
    theme::Palette,
};
use eframe::egui::{Context, Ui};
use panel::Action;
use rabbit_markdown::{
    assets,
    buffer::Buffer,
    convert::{
        Format,
        volumes::{self, Completed, Part, Progress, Settings, Stage},
    },
};
use std::{
    path::{Path, PathBuf},
    sync::mpsc,
    time::Duration,
};

struct Source {
    buf: Buffer,
    images: assets::Images,
}
struct Preview {
    progress: Progress,
    result: mpsc::Receiver<Outcome<Vec<Part>>>,
    options: (u8, usize, Format),
}
impl Drop for Preview {
    fn drop(&mut self) {
        self.progress.cancel();
    }
}
pub(super) struct Panel {
    pub visible: bool,
    source: Option<Source>,
    name: String,
    scope: &'static str,
    length: usize,
    pub settings: Settings,
    pub parent: Option<PathBuf>,
    pub running: Option<Progress>,
    preview: Option<Preview>,
    options: Option<(u8, usize, Format)>,
    pub planned: Option<Outcome<Vec<Part>>>,
    pub done: Option<Completed>,
    error: Option<String>,
}
impl Default for Panel {
    fn default() -> Self {
        Self {
            visible: false,
            source: None,
            name: String::new(),
            scope: tr!("全文"),
            length: 0,
            settings: Settings::new(Format::Html),
            parent: None,
            running: None,
            preview: None,
            options: None,
            planned: None,
            done: None,
            error: None,
        }
    }
}

fn folder(parent: &Path, name: &str, format: Format) -> anyhow::Result<PathBuf> {
    let name: String = name
        .chars()
        .filter(|c| !c.is_control() && !r#"\/:*?"<>|"#.contains(*c))
        .take(60)
        .collect();
    let stem = msg!("{0}-{1}分卷", name.trim(), format.label());
    let mut path = parent.join(&stem);
    let mut num = 2;
    while path.try_exists()? {
        path = parent.join(format!("{stem}-{num}"));
        num += 1;
        anyhow::ensure!(num <= 10000, tr!("同名目录过多，请选择其他保存位置。"));
    }
    Ok(path)
}
impl Panel {
    pub fn menu(&self) -> &'static str {
        if self.running.is_some() {
            tr!("查看分卷进度…")
        } else if self.done.is_some() {
            tr!("分卷导出与结果…")
        } else {
            tr!("分卷导出…")
        }
    }
    pub fn status(&self) -> Option<(String, f32)> {
        let stage = self.running.as_ref()?.stage();
        let pct = |n: usize, total: usize| n as f32 / total.max(1) as f32;
        Some(match stage {
            Stage::Starting => (tr!("准备分卷").into(), 0.),
            Stage::Scanning(n, total) => (
                msg!("扫描长文 {0}%", format_args!("{:.0}", pct(n, total) * 100.)),
                0.1 * pct(n, total),
            ),
            Stage::Linking(n, total) => (
                msg!("核对引用 {0}/{1}", n, total),
                0.1 + 0.1 * pct(n, total),
            ),
            Stage::Writing(n, total) => (
                msg!("分卷导出 {0}/{1}", n, total),
                0.2 + 0.79 * pct(n - 1, total),
            ),
            Stage::Publishing => (tr!("生成总目录").into(), 1.),
            Stage::Cancelled => (tr!("正在取消分卷…").into(), 0.),
        })
    }
    fn refresh(&mut self, ctx: &Context) {
        if self.running.is_some() || self.done.is_some() {
            return;
        }
        let Some(src) = &self.source else { return };
        let settings = self.settings;
        let options = (settings.level, settings.kib, settings.format);
        if self.options == Some(options) {
            return;
        }
        if self.preview.as_ref().is_none_or(|p| p.options != options) {
            self.preview = None;
            self.planned = None;
            self.options = None;
            let (tx, result) = mpsc::channel();
            let progress = Progress::default();
            let watcher = progress.clone();
            let buf = src.buf.clone();
            let repaint = ctx.clone();
            let worker = std::thread::Builder::new()
                .name("rabbit-volume-preview".into())
                .spawn(crate::app::i18n::worker(move || {
                    let data = guarded(|| volumes::plan(&buf, settings, &watcher));
                    if tx.send(data).is_ok() {
                        repaint.request_repaint();
                    }
                }));
            if let Err(e) = worker {
                self.options = Some(options);
                self.planned = Some(Err(e.to_string()));
                return;
            }
            self.preview = Some(Preview {
                progress,
                result,
                options,
            });
        }
        if let Some(job) = &self.preview {
            match job.result.try_recv() {
                Ok(parts) => {
                    self.planned = Some(parts);
                }
                Err(mpsc::TryRecvError::Empty) => {
                    ctx.request_repaint_after(Duration::from_millis(100));
                    return;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.planned = Some(Err(tr!("预览已停止，请重新选择分卷设置。").into()))
                }
            }
            self.preview = None;
            self.options = Some(options);
        }
    }
    fn hide(&mut self) {
        self.visible = false;
        self.preview = None;
        self.source = None;
        self.planned = None;
        self.options = None;
    }
}
impl Rabbit {
    pub(super) fn open_volumes(&mut self, format: Option<Format>) {
        self.find.dismiss();
        if self.volumes.running.is_some() || (format.is_none() && self.volumes.done.is_some()) {
            self.volumes.visible = true;
            return;
        }
        let tab = self.tab();
        if tab.reading.is_some() {
            self.notice(tr!("请等全文读取完成再导出。"));
            return;
        }
        if tab.edit.buf.is_empty() {
            self.notice(tr!("先写一些内容，再试试分卷导出。"));
            return;
        }
        let format = format.unwrap_or(self.volumes.settings.format);
        self.volumes_for(
            tab.edit.buf.clone(),
            tab.template(format.extension()),
            tr!("全文"),
            format,
        );
    }
    pub(super) fn volumes_for(
        &mut self,
        buf: Buffer,
        name: String,
        scope: &'static str,
        format: Format,
    ) {
        if self.volumes.running.is_some() {
            self.volumes.visible = true;
            return;
        }
        self.find.dismiss();
        let tab = self.tab();
        let name = Path::new(&name)
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        let parent = tab.output_directory().map(ToOwned::to_owned);
        let mut settings = Settings::new(format);
        settings.pdf = self.prefs.pdf;
        self.volumes = Panel {
            visible: true,
            name,
            scope,
            length: buf.len(),
            parent,
            settings,
            source: Some(Source {
                buf,
                images: tab.images.clone(),
            }),
            ..Default::default()
        };
    }
    pub(super) fn show_volumes(&mut self, ui: &mut Ui, t: Palette) {
        let ctx = ui.ctx().clone();
        self.volumes.refresh(&ctx);
        let dialog = self.file_dialog();
        let action = self.volumes.panel(ui, t, self.interactive, &dialog);
        match action {
            Some(Action::Start) => self.start_volumes(),
            Some(Action::Close) => self.volumes.hide(),
            Some(Action::New) => {
                self.volumes.hide();
                self.open_volumes(Some(self.volumes.settings.format));
            }
            None => {}
        }
    }
    pub(super) fn start_volumes(&mut self) {
        let panel = &mut self.volumes;
        if panel.running.is_some() || panel.done.is_some() {
            return;
        }
        let Some(parent) = panel.parent.clone() else {
            return;
        };
        let Some(source) = &panel.source else {
            return;
        };
        let buf = source.buf.clone();
        let base = source.images.clone();
        let name = panel.name.clone();
        let settings = panel.settings;
        let progress = Progress::default();
        panel.preview = None;
        panel.planned = None;
        panel.options = None;
        panel.running = Some(progress.clone());
        panel.error = None;
        let started = self.background(move || {
            Completion::VolumesFinished(guarded(|| {
                let dest = folder(&parent, &name, settings.format)?;
                volumes::export(&buf, &base, &dest, &name, settings, &progress)
            }))
        });
        if !started {
            self.volumes.running = None;
        }
    }
    pub(super) fn volumes_done(&mut self, result: Outcome<Completed>) {
        let panel = &mut self.volumes;
        let cancelled = panel
            .running
            .take()
            .is_some_and(|job| job.stage() == Stage::Cancelled);
        match result {
            Ok(done) => {
                let count = done.count;
                self.reports.record(&done.index, false, Ok(&done.notes));
                panel.done = Some(done);
                panel.source = None;
                if !panel.visible {
                    self.notice(msg!("已导出 {0} 卷，在「导出」中查看总目录。", count));
                }
            }
            Err(_) if cancelled => {
                if panel.visible {
                    panel.error = Some(tr!("已取消导出，未创建分卷文件夹。").into());
                } else {
                    self.notice(tr!("已取消分卷导出。"));
                }
            }
            Err(e) => {
                if panel.visible {
                    panel.error = Some(e);
                } else {
                    self.error(e);
                }
            }
        }
    }
}
