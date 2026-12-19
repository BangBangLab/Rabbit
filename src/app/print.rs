//! Proof the actual PDF bytes. Keep one compositor in flight, coalesce
//! repeated option changes, and only rasterize pages the reader asks for.
mod input;
mod panel;
use super::{
    Rabbit,
    jobs::{Completion, Outcome, guarded},
    model::{self, Tab},
    theme::*,
};
use eframe::egui::*;
use egui_phosphor::regular as ph;
use input::Import;
use rabbit_markdown::{
    assets,
    buffer::Buffer,
    convert::pdf::{self, Composed, Paper, PdfSettings, Preview},
    storage,
};
use std::{
    path::PathBuf,
    sync::{Arc, mpsc},
    time::Duration,
};

enum Document {
    Import(Arc<pdf::PdfSource>),
    Export(Arc<Composed>),
}
struct Ready {
    document: Document,
    preview: Outcome<Preview>,
}
struct Worker {
    options: PdfSettings,
    receiver: mpsc::Receiver<Outcome<Ready>>,
}
struct Page {
    index: usize,
    texture: TextureHandle,
}
pub(super) struct Print {
    buf: Buffer,
    images: assets::Images,
    dir: Option<PathBuf>,
    name: String,
    scope: &'static str,
    options: PdfSettings,
    pending: Option<Worker>,
    changed_at: f64,
    doc: Option<Arc<Composed>>,
    input: Option<Import>,
    error: Option<String>,
    total: usize,
    index: usize,
    pages: std::collections::VecDeque<Page>,
    pan: Vec2,
    zoom: f32,
    wheel: f32,
}
impl Print {
    pub(super) fn new(
        tab: &Tab,
        buf: Buffer,
        scope: &'static str,
        name: String,
        options: PdfSettings,
    ) -> Self {
        Self {
            buf,
            images: tab.images.clone(),
            dir: tab
                .file
                .as_ref()
                .or(tab.original.as_ref())
                .map(|p| storage::parent(p).to_owned()),
            name,
            scope,
            options,
            pending: None,
            changed_at: -1.,
            doc: None,
            input: None,
            error: None,
            total: 0,
            index: 0,
            pages: Default::default(),
            pan: Vec2::ZERO,
            zoom: 1.,
            wheel: 0.,
        }
    }
    pub(super) fn ready(&self) -> bool {
        self.pages.iter().any(|p| p.index == self.index) || self.error.is_some()
    }
    #[cfg(test)]
    pub(super) fn position(&self) -> (usize, usize) {
        (self.index + 1, self.total)
    }
    fn invalidate(&mut self, ctx: &Context) {
        self.doc = None;
        self.pages.clear();
        self.error = None;
        self.total = 0;
        self.changed_at = ctx.input(|i| i.time);
        self.pan = Vec2::ZERO;
        ctx.request_repaint_after(Duration::from_millis(160));
    }
    fn go(&mut self, at: usize) {
        let index = at.min(self.total.saturating_sub(1));
        if index != self.index && self.total > 0 {
            self.index = index;
            self.error = None;
            self.pan = Vec2::ZERO;
        }
    }
    fn start(&mut self, ctx: &Context) {
        if self.pending.is_some() || self.ready() {
            return;
        }
        if ctx.input(|i| i.time) - self.changed_at < 0.15 {
            ctx.request_repaint_after(Duration::from_millis(160));
            return;
        }
        let (sender, receiver) = mpsc::channel();
        let options = self.options;
        let at = self.index;
        let base = self.images.clone();
        let buf = self.buf.clone();
        let doc = self.doc.clone();
        let input = self
            .input
            .as_ref()
            .map(|i| (i.path.clone(), i.source.clone()));
        let edge = ctx.input(|i| i.max_texture_side).min(1800) as u16;
        let ctx = ctx.clone();
        match std::thread::Builder::new()
            .name("rabbit-proof".into())
            .stack_size(24 * 1024 * 1024)
            .spawn(move || {
                let result = guarded(|| {
                    if let Some((path, source)) = input {
                        let source = match source {
                            Some(s) => s,
                            None => Arc::new(pdf::PdfSource::open(&path)?),
                        };
                        let preview = guarded(|| source.preview(at, edge));
                        return Ok(Ready {
                            document: Document::Import(source),
                            preview,
                        });
                    }
                    let doc = match doc {
                        Some(doc) => doc,
                        None => Arc::new(pdf::compose(&buf, &base, options)?),
                    };
                    let preview = guarded(|| Preview::page(doc.bytes.clone(), at, edge));
                    Ok(Ready {
                        document: Document::Export(doc),
                        preview,
                    })
                });
                if sender.send(result).is_ok() {
                    ctx.request_repaint();
                }
            }) {
            Ok(_) => self.pending = Some(Worker { options, receiver }),
            Err(e) => self.error = Some(format!("无法启动预览：{e}")),
        }
    }
    fn poll(&mut self, ctx: &Context) {
        let Some(worker) = self.pending.as_ref() else {
            return;
        };
        let result = match worker.receiver.try_recv() {
            Ok(r) => r,
            Err(mpsc::TryRecvError::Empty) => {
                ctx.request_repaint_after(Duration::from_millis(70));
                return;
            }
            Err(mpsc::TryRecvError::Disconnected) => Err("预览任务意外结束。".into()),
        };
        let relevant = worker.options == self.options;
        self.pending = None;
        if !relevant {
            return;
        }
        match result {
            Err(message) => self.error = Some(message),
            Ok(ready) => {
                match ready.document {
                    Document::Import(source) => {
                        self.total = source.total();
                        if let Some(input) = &mut self.input {
                            input.source = Some(source);
                        }
                    }
                    Document::Export(doc) => self.doc = Some(doc),
                }
                match ready.preview {
                    Err(err) => {
                        self.error = Some(if self.input.is_some() {
                            format!("暂时无法显示此页。{err}")
                        } else {
                            format!("暂时无法显示预览，可保存 PDF 后查看。{err}")
                        })
                    }
                    Ok(page) => {
                        self.total = page.total;
                        self.index = self.index.min(page.total - 1);
                        let img = ColorImage::from_rgba_premultiplied(
                            [page.width, page.height],
                            &page.pixels,
                        );
                        let texture = ctx.load_texture(
                            format!("proof-{}", page.at),
                            img,
                            TextureOptions::LINEAR,
                        );
                        self.pages.push_front(Page {
                            index: page.at,
                            texture,
                        });
                        self.pages.truncate(3);
                    }
                }
            }
        }
    }
    fn save(&mut self, app: &mut Rabbit) -> bool {
        if let Some(input) = &mut self.input {
            return input.start(app, self.index);
        }
        if !app.interactive {
            return false;
        }
        let Some(doc) = self.doc.clone() else {
            return false;
        };
        let mut picker = rfd::FileDialog::new()
            .set_title(format!("导出{}为 PDF", self.scope))
            .add_filter("PDF 文档", &["pdf"])
            .set_file_name(&self.name);
        if let Some(path) = &self.dir {
            picker = picker.set_directory(path);
        }
        let Some(mut path) = picker.save_file() else {
            return false;
        };
        if path.extension().is_none() {
            path.set_extension("pdf");
        }
        if !rabbit_markdown::convert::ext(&path).eq_ignore_ascii_case("pdf") {
            app.error("文件名需要以 .pdf 结尾。");
            return false;
        }
        if app
            .tabs
            .iter()
            .flat_map(|tab| [tab.original.as_ref(), tab.file.as_ref()])
            .flatten()
            .any(|original| super::links::same_path(original, &path))
        {
            app.error("请选择其他文件名，避免覆盖已打开的原文档。");
            return false;
        }
        let expected = storage::Stamp::read(&path);
        app.prefs.pdf = self.options;
        app.persist();
        app.background(move || {
            let result = guarded(|| {
                doc.save(&path, expected)?;
                Ok(doc.notes.clone())
            });
            Completion::Exported(path, result)
        });
        true
    }
}

#[derive(PartialEq, Eq)]
enum Action {
    Stay,
    Cancel,
    Save,
}
impl Rabbit {
    pub(super) fn show_print(&mut self, ui: &Ui, t: Palette) {
        if self.dialog.is_some() {
            return;
        }
        let Some(mut print) = self.print.take() else {
            return;
        };
        let action = print.show(ui, t);
        if action == Action::Cancel || action == Action::Save && print.save(self) {
            self.ctx.request_repaint();
        } else {
            self.print = Some(print);
        }
    }
}

#[cfg(test)]
mod tests;
