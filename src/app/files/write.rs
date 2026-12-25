//! Document saves and derivative exports have different ownership. Only
//! successful saves bind the path and saved snapshot to a tab.
use crate::app::{
    Rabbit,
    jobs::{Completion, Outcome, guarded},
    links, model, print,
};
use rabbit_markdown::{
    buffer::Buffer,
    convert::{self, Format},
    storage::{Encoding, Stamp},
};
use std::path::{Path, PathBuf};
impl Rabbit {
    pub(in crate::app) fn save(&mut self, save_as: bool, close: bool) {
        self.save_encoded(save_as, close, None);
    }
    pub(in crate::app) fn save_encoded(
        &mut self,
        save_as: bool,
        close: bool,
        encoding: Option<Encoding>,
    ) {
        let tab = self.tab();
        if tab.reading.is_some() {
            self.notice(tr!("正在读取剩余内容，完成后即可保存全文。"));
            self.quitting = false;
            return;
        }
        if tab.saving {
            self.notice(tr!("正在保存，请稍候"));
            self.quitting = false;
            return;
        }
        let save_as = save_as || (tab.file.is_some() && tab.output_directory().is_none());
        if !save_as && matches!(tab.external, Some(Some(_))) {
            self.compare();
            return;
        }
        let enc = encoding.unwrap_or(if save_as {
            Encoding::Utf8
        } else {
            tab.encoding
        });
        let dest = if save_as || tab.file.is_none() {
            if !self.interactive {
                return;
            }
            let mut dlg = self
                .file_dialog()
                .set_title(msg!("保存 Markdown 文档  ·  {0}", tr!(enc.name())))
                .add_filter(tr!("Markdown 文档"), &["md", "markdown", "mdown", "mkd"])
                .add_filter(tr!("文本文件"), &["txt"])
                .set_file_name(tab.template("md"));
            if let Some(dir) = tab.output_directory() {
                dlg = dlg.set_directory(dir);
            }
            let Some(mut path) = dlg.save_file() else {
                self.quitting = false;
                return;
            };
            if path.extension().is_none() {
                path.set_extension("md");
            }
            if !matches!(Format::from_path(&path), Ok(Format::Markdown)) {
                self.error(tr!("请保存为 .md 或 .txt。需要其他格式时请使用「导出」。"));
                return;
            }
            path
        } else {
            tab.file.clone().unwrap()
        };
        self.save_to(dest, enc, close);
    }

    pub(in crate::app) fn save_to(&mut self, dest: PathBuf, enc: Encoding, close: bool) {
        let tab = self.tab();
        debug_assert!(!tab.saving && tab.reading.is_none());
        if self
            .session
            .tabs()
            .iter()
            .any(|t| t.id != tab.id && t.file.as_ref().is_some_and(|p| links::same_path(p, &dest)))
        {
            self.error(tr!("这个文件正在另一个标签页中编辑，请另选文件名。"));
            return;
        }
        let same = tab
            .file
            .as_ref()
            .is_some_and(|p| links::same_path(p, &dest));
        let expected = if same { tab.stamp } else { Stamp::read(&dest) };
        let id = tab.id;
        let buf = tab.edit.buf.clone();
        let previous = tab.edit.saved_snapshot();
        let images = tab.images.clone();
        let started = self.background(move || {
            let result = guarded(|| images.save(&dest, &buf, previous.as_ref(), enc, expected));
            Completion::Saved {
                id,
                buf,
                path: dest,
                encoding: enc,
                result,
                close,
            }
        });
        self.tab_mut().saving = started;
    }
    pub(in crate::app) fn save_finished(
        &mut self,
        id: u64,
        buf: Buffer,
        path: PathBuf,
        encoding: Encoding,
        result: Outcome<(Stamp, rabbit_markdown::assets::Images)>,
        close: bool,
    ) {
        if let Some(i) = self.session.tabs().iter().position(|t| t.id == id) {
            let tab = &mut self.session.tabs_mut()[i];
            tab.saving = false;
            match result {
                Err(e) => self.error(e),
                Ok((stamp, images)) => {
                    tab.forget_draft();
                    tab.external = None;
                    tab.dismissed = None;
                    tab.edit.mark_saved(buf);
                    tab.encoding = encoding;
                    tab.title = model::file_name(&path);
                    tab.images = images;
                    tab.file = Some(path.clone());
                    tab.stamp = Some(stamp);
                    tab.demo = false;
                    tab.original = None;
                    tab.view.invalidate();
                    if let Some(split) = &mut tab.split {
                        split.invalidate();
                    }
                    let clean = !tab.edit.dirty();
                    self.workspace.visit(tab);
                    self.prefs.remember(path);
                    self.persist();
                    if close && clean {
                        self.discard(i);
                    } else if clean {
                        self.notice(tr!("文档已保存"));
                    } else {
                        self.notice(tr!("已保存上一个版本，仍有新修改"));
                    }
                }
            }
        }
    }

    pub(in crate::app) fn export(&mut self, format: Format, part: bool) {
        let tab = self.tab();
        if tab.reading.is_some() && (!part || tab.edit.sel.empty()) {
            self.notice(tr!("正在读取全文，目前只能导出已选中的内容。"));
            return;
        }
        let (scope, buf, name) = if part {
            let Some((scope, range)) = tab.excerpt() else {
                self.notice(tr!("请先选中文字或将光标放入要导出的章节。"));
                return;
            };
            let name = tab.template(format.extension());
            let stem = Path::new(&name)
                .file_stem()
                .unwrap_or_default()
                .to_string_lossy();
            (
                scope,
                tab.edit.buf.slice(range),
                format!("{stem}-{scope}.{}", format.extension()),
            )
        } else {
            (
                tr!("全文"),
                tab.edit.buf.clone(),
                tab.template(format.extension()),
            )
        };
        if buf.len() > convert::LAYOUT_LIMIT && format != Format::Markdown {
            self.volumes_for(buf, name, scope, format);
            return;
        }
        if format == Format::Pdf {
            self.overlays.print = Some(print::Print::new(tab, buf, scope, name, self.prefs.pdf));
            self.find.dismiss();
            return;
        }
        if !self.interactive {
            return;
        }
        let mut dialog = self
            .file_dialog()
            .set_title(msg!("导出{0}为 {1}", scope, format.label()))
            .add_filter(format.label(), &[format.extension()])
            .set_file_name(name);
        if let Some(dir) = tab.output_directory() {
            dialog = dialog.set_directory(dir);
        }
        if let Some(mut path) = dialog.save_file() {
            if path.extension().is_none() {
                path.set_extension(format.extension());
            }
            if self
                .session
                .tabs()
                .iter()
                .any(|t| t.original.as_ref() == Some(&path) || t.file.as_ref() == Some(&path))
            {
                self.error(tr!("请换一个文件名，避免覆盖正在编辑或导入的文档。"));
                return;
            }
            let expected = Stamp::read(&path);
            let base = tab.images.clone();
            self.background(move || {
                let result =
                    guarded(|| convert::export_buffer(&buf, &base, &path, format, expected));
                Completion::Exported(path, result)
            });
        }
    }
    pub(in crate::app) fn export_finished(&mut self, path: PathBuf, result: Outcome<Vec<String>>) {
        self.reports.record(&path, false, result.as_ref());
        match result {
            Err(e) => self.error(e),
            Ok(notes) => {
                let name = model::file_name(&path);
                if let Some(note) = notes.first() {
                    self.notice(msg!(
                        "已导出 {0}  ·  {1}",
                        name,
                        crate::app::i18n::diagnostic(note)
                    ));
                } else {
                    self.notice(msg!("已导出 {0}", name));
                }
            }
        }
    }
}
