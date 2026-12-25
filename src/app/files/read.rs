//! Load documents and import other formats. The temporary prefix and the
//! final buffer share a load job so cancelled previews cannot reopen a tab.
use super::Loading;
use crate::app::{
    Rabbit,
    jobs::{Completion, Message, Outcome, guarded},
    links,
    model::{self, Tab},
};
use rabbit_markdown::{
    convert::{
        self,
        pdf::{PdfImport, PdfProgress, PdfSource, PdfStage},
    },
    storage::{self, Encoding, Stamp},
};
use std::{
    path::PathBuf,
    sync::Arc,
    time::{Duration, Instant},
};
impl Rabbit {
    pub(in crate::app) fn open_picker(&self) -> rfd::FileDialog {
        if let Some(dir) = self
            .tab()
            .file
            .as_deref()
            .or(self.tab().original.as_deref())
            .and_then(|p| p.parent())
            .filter(|p| p.is_dir())
        {
            self.file_dialog().set_directory(dir)
        } else {
            self.workspace.picker(self.file_dialog())
        }
    }

    pub(in crate::app) fn pick(&mut self) {
        if !self.interactive {
            return;
        }
        let picker = self
            .open_picker()
            .set_title(tr!("打开文档或导入为 Markdown"))
            .add_filter(tr!("支持的文件"), &convert::all_inputs())
            .add_filter(tr!("Markdown 和纯文本"), convert::TEXT_INPUTS)
            .add_filter(tr!("文档、网页和电子书"), convert::DOCUMENT_INPUTS)
            .add_filter(tr!("电子表格与分隔文本"), convert::SHEET_INPUTS)
            .add_filter(tr!("演示文稿"), convert::PRESENTATION_INPUTS)
            .add_filter(tr!("图片识字与多页扫描件"), convert::OCR_INPUTS)
            .add_filter(tr!("所有文件"), &["*"]);
        if let Some(paths) = picker.pick_files() {
            for p in paths {
                self.open(p);
            }
        }
    }
    pub(in crate::app) fn open(&mut self, path: PathBuf) {
        if path.is_dir() {
            self.open_folder(path);
            return;
        }
        self.open_at(path, None);
    }
    pub(in crate::app) fn pick_encoding(&mut self, encoding: Encoding) {
        if !self.interactive {
            return;
        }
        let Some(path) = self
            .open_picker()
            .set_title(msg!("使用 {0} 打开文稿", tr!(encoding.name())))
            .add_filter(tr!("Markdown 和纯文本"), convert::TEXT_INPUTS)
            .add_filter(tr!("所有文件"), &["*"])
            .pick_file()
        else {
            return;
        };
        if convert::needs_import(&path) {
            self.notice(tr!(
                "指定编码适用于 Markdown 和纯文本，其他文件请用「打开或导入」。"
            ));
        } else if let Some(index) = self
            .session
            .tabs()
            .iter()
            .position(|t| t.file.as_ref().is_some_and(|p| links::same_path(p, &path)))
        {
            self.switch(index);
            self.reload_as(Some(encoding));
        } else if self
            .loading
            .iter()
            .any(|job| links::same_path(&job.path, &path))
        {
            self.notice(tr!("正在读取此文稿。"));
        } else {
            self.load_with_encoding(path, None, None, Some(encoding));
        }
    }
    pub(in crate::app) fn open_at(&mut self, path: PathBuf, route: Option<links::Route>) {
        let path = std::path::absolute(&path).unwrap_or(path);
        if let Some(i) = self.session.tabs().iter().position(|t| {
            t.file
                .iter()
                .chain(&t.original)
                .any(|open| links::same_path(open, &path))
        }) {
            self.switch(i);
            if let Some(route) = route {
                let id = self.tab().id;
                if let Some(job) = self.loading.iter_mut().find(|job| job.preview == Some(id)) {
                    job.route = Some(route);
                } else {
                    self.arrive(route);
                }
            }
            return;
        }
        if let Some(active) = self
            .loading
            .iter_mut()
            .find(|job| links::same_path(&job.path, &path))
        {
            if route.is_some() {
                active.route = route;
            }
            return;
        }
        self.load_document(path, route, None);
    }
    pub(in crate::app) fn load_document(
        &mut self,
        path: PathBuf,
        route: Option<links::Route>,
        selected: Option<(PdfSource, PdfImport)>,
    ) {
        self.load_with_encoding(path, route, selected, None);
    }
    fn load_with_encoding(
        &mut self,
        path: PathBuf,
        route: Option<links::Route>,
        selected: Option<(PdfSource, PdfImport)>,
        requested: Option<Encoding>,
    ) {
        let hint = self
            .resume
            .encoding_hint(&path)
            .or_else(|| self.prefs.encoding_hint(&path));
        let progress = (convert::ext(&path) == "pdf").then(PdfProgress::default);
        let job = Loading {
            path: path.clone(),
            route,
            preview: None,
            pdf: progress.clone(),
        };
        let ctx = self.ctx.clone();
        let send = self.jobs.sender();
        let started = self.background(move || {
            let data = guarded(|| {
                let Some(progress) = progress else {
                    if convert::needs_import(&path) {
                        return Tab::open(&path).map(|(t, notes)| (Box::new(t), notes));
                    }
                    let requested = requested.or_else(|| {
                        hint.filter(|(stamp, _)| Some(*stamp) == Stamp::read(&path))
                            .map(|(_, encoding)| encoding)
                    });
                    let mut preview = storage::Preview::default();
                    let reading = Arc::new(model::Reading::default());
                    let doc = storage::open_progress(&path, requested, |page| {
                        if reading.cancelled() {
                            return Err(std::io::ErrorKind::Interrupted.into());
                        }
                        reading
                            .bytes
                            .store(page.bytes_read, std::sync::atomic::Ordering::Relaxed);
                        if let Some(start) = preview.capture(&page) {
                            let mut tab = Tab::from_opened(&path, start);
                            tab.reading = Some(reading.clone());
                            let _ = send.send(Message::Preview(path.clone(), Box::new(tab)));
                            ctx.request_repaint();
                        }
                        Ok(())
                    })?;
                    return Ok((Box::new(Tab::from_opened(&path, doc)), vec![]));
                };
                let (source, options) = match selected {
                    Some(input) => input,
                    None => (PdfSource::open(&path)?, PdfImport::default()),
                };
                let numbers = options.selected(source.total())?;
                let part = numbers.len() != source.total();
                let data = source.import_with_progress(&path, &options, &progress)?;
                let (mut tab, mut notes) = Tab::imported(&path, data)?;
                if part {
                    notes.push(msg!(
                        "共导入 {0} 页，所选范围为 {1}。",
                        numbers.len(),
                        options.pages
                    ));
                    let stem = path.file_stem().unwrap_or_default().to_string_lossy();
                    let first = numbers[0];
                    tab.title = if numbers.len() == 1 {
                        msg!("{0} · 第 {1} 页.md", stem, first)
                    } else {
                        msg!(
                            "{0} · 从第 {1} 页选取 {2} 页.md",
                            stem,
                            first,
                            numbers.len()
                        )
                    };
                }
                Ok((Box::new(tab), notes))
            });
            Completion::Opened(path, data)
        });
        if started {
            self.loading.push(job);
        }
    }
    pub(in crate::app) fn show_prefix(&mut self, path: PathBuf, tab: Tab) {
        if let Some(i) = self.loading.iter().position(|job| job.path == path) {
            if self.quitting
                && let Some(reading) = &tab.reading
            {
                reading.cancel();
            }
            let id = self.admit_document(tab, self.loading[i].route.is_some());
            self.loading[i].preview = Some(id);
        }
    }
    pub(in crate::app) fn opened(
        &mut self,
        path: PathBuf,
        result: Outcome<(Box<Tab>, Vec<String>)>,
    ) {
        let job = self
            .loading
            .iter()
            .position(|job| job.path == path)
            .map(|i| self.loading.swap_remove(i));
        if job
            .as_ref()
            .and_then(|j| j.pdf.as_ref())
            .is_some_and(|p| p.stage() == PdfStage::Cancelled)
        {
            self.reports.cancelled(&path);
            self.notice(msg!("已取消导入 {0}", model::file_name(&path)));
            return;
        }
        if let Some(id) = job.as_ref().and_then(|job| job.preview) {
            self.finish_reading(id, path, result, job.and_then(|j| j.route));
            return;
        }
        let route = job.and_then(|j| j.route);
        if convert::needs_import(&path) {
            self.reports
                .record(&path, true, result.as_ref().map(|(_, notes)| notes));
        }
        match result {
            Err(e) => {
                if route.is_some() || !self.skipped_in_session(&path) {
                    self.error(e);
                }
            }
            Ok((mut tab, notes)) => {
                self.resume
                    .restore_place(&self.prefs, &mut tab, route.is_none());
                self.prefs.remember(path);
                self.persist();
                let opened = self.admit_document(*tab, route.is_some());
                if let Some(route) = route {
                    self.arrive(route);
                }
                if let Some(first) = notes.first() {
                    self.notice(crate::app::i18n::diagnostic(first));
                } else if self.tab().id == opened && self.tab().original.is_some() {
                    self.notice(tr!("已导入为新的 Markdown 文档"));
                }
            }
        }
    }

    fn finish_reading(
        &mut self,
        id: u64,
        path: PathBuf,
        result: Outcome<(Box<Tab>, Vec<String>)>,
        route: Option<links::Route>,
    ) {
        // A closed preview stays closed, even when its result was already queued.
        let Some(i) = self
            .session
            .tabs()
            .iter()
            .position(|t| t.id == id && t.file.as_ref() == Some(&path))
        else {
            return;
        };
        let tab = &mut self.session.tabs_mut()[i];
        let Some(reading) = tab.reading.take() else {
            return;
        };
        let untouched = !tab.view.focused
            && !tab.view.source
            && tab.split.is_none()
            && tab.view.anchor == 0
            && tab.view.offset == 0.
            && tab.edit.revision == 0
            && tab.edit.sel.head == 0
            && tab.edit.sel.empty();
        let cancelled = reading.cancelled();
        let outcome = if cancelled {
            Err(tr!("已取消读取").to_owned())
        } else {
            result.and_then(|(full, _)| {
                if full.stamp != tab.stamp || full.encoding != tab.encoding {
                    return Err(tr!("文稿已变化，无法合并开头的修改。").to_owned());
                }
                tab.edit
                    .complete_loading(full.edit.buf.clone(), full.edit.newline)
                    .map_err(|e| crate::app::i18n::diagnostic(&e.to_string()))
            })
        };
        match outcome {
            Ok(()) => {
                tab.view.invalidate();
                if let Some(split) = &mut tab.split {
                    split.invalidate();
                }
                tab.changed();
                if untouched {
                    self.resume.restore_place(&self.prefs, tab, route.is_none());
                }
                tab.last_check = Instant::now()
                    .checked_sub(Duration::from_secs(4))
                    .unwrap_or_else(Instant::now);
                self.prefs.remember(path);
                self.persist();
                if i == self.session.active_index() {
                    if let Some(route) = route {
                        self.arrive(route);
                    } else {
                        self.notice(tr!("已读完全文，可以保存和导出"));
                    }
                }
            }
            Err(message) => {
                if tab.edit.dirty() {
                    tab.title = tab.excerpt_title();
                    tab.file = None;
                    tab.stamp = None;
                    tab.encoding = Encoding::Utf8;
                    tab.edit.detach();
                    tab.changed();
                    self.error(msg!(
                        "{0}\n\n开头的修改已保留为独立摘录，原文件没有改变。",
                        message
                    ));
                } else {
                    self.discard(i);
                    if cancelled {
                        self.notice(msg!("已取消读取 {0}", model::file_name(&path)));
                    } else {
                        self.error(message);
                    }
                }
            }
        }
    }
}
