//! Manual page-range import shares page navigation and zoom with proofing.
use super::*;
use pdf::{PdfImport, PdfMode, PdfSource};

pub(super) struct Import {
    pub(super) path: PathBuf,
    pub(super) source: Option<Arc<PdfSource>>,
    scope: usize,
    options: PdfImport,
}
impl Import {
    fn options(&self, index: usize) -> anyhow::Result<PdfImport> {
        let pages = match self.scope {
            0 => String::new(),
            1 => (index + 1).to_string(),
            _ => {
                anyhow::ensure!(
                    !self.options.pages.trim().is_empty(),
                    tr!("请填写页码范围。")
                );
                self.options.pages.clone()
            }
        };
        Ok(PdfImport {
            pages,
            mode: self.options.mode,
        })
    }
    pub(super) fn count(&self, index: usize) -> anyhow::Result<usize> {
        let total = self.source.as_ref().map_or(0, |s| s.total());
        Ok(self.options(index)?.selected(total)?.len())
    }
    pub(super) fn status(&self, index: usize, t: Palette, failed: bool) -> (String, Color32) {
        let Some(source) = self.source.as_ref() else {
            return if failed {
                (tr!("无法打开 PDF").into(), t.error)
            } else {
                (tr!("正在读取文档…").into(), t.muted)
            };
        };
        match self.count(index) {
            Ok(n) => (
                msg!(
                    "已选 {0} / {1} 页    ·    {2}",
                    n,
                    source.total(),
                    model::size(source.byte_len())
                ),
                t.minor,
            ),
            Err(e) => (crate::app::i18n::diagnostic(&e.to_string()), t.error),
        }
    }
    pub(super) fn controls(&mut self, ui: &mut Ui, t: Palette, rect: Rect, index: usize) {
        let compact = rect.width() < 220.;
        let short = rect.height() < 455.;
        let r = rect.shrink2(vec2(if compact { 13. } else { 21. }, 6.));
        let mut child = ui.new_child(UiBuilder::new().max_rect(r));
        child.set_clip_rect(r);
        child.spacing_mut().item_spacing = Vec2::ZERO;
        ScrollArea::vertical()
            .id_salt("import-panel")
            .auto_shrink([false, false])
            .show(&mut child, |ui| {
                let heading = |ui: &mut Ui, text: &str| {
                    let (row, _) =
                        ui.allocate_exact_size(vec2(ui.available_width(), 29.), Sense::hover());
                    label(ui.painter(), row.left_center(), text, bold(13.), t.minor);
                };
                let hint = |ui: &mut Ui, text: &str| {
                    ui.add_space(7.);
                    ui.label(RichText::new(text).font(font(12.5)).color(t.minor));
                };
                ui.add_space(if short { 0. } else { 5. });
                heading(ui, tr!("导入范围"));
                let old = self.scope;
                self.scope = panel::segments(
                    ui,
                    t,
                    "page-range",
                    &[tr!("全部"), tr!("当前页"), tr!("自选")],
                    self.scope,
                );
                if self.scope == 2 {
                    ui.add_space(10.);
                    let (r, _) =
                        ui.allocate_exact_size(vec2(ui.available_width(), 35.), Sense::hover());
                    let edit = ui.put(
                        r,
                        TextEdit::singleline(&mut self.options.pages)
                            .id_salt("import-range")
                            .font(font(14.))
                            .char_limit(1000)
                            .desired_width(r.width())
                            .hint_text(tr!("例如 1,3-5,8"))
                            .frame(
                                Frame::new()
                                    .inner_margin(Margin::symmetric(9, 8))
                                    .fill(t.panel),
                            ),
                    );
                    if old != 2 {
                        edit.request_focus();
                    }
                    stroke(
                        ui.painter(),
                        r,
                        6,
                        if edit.has_focus() { t.accent } else { t.border },
                    );
                    if !short {
                        hint(ui, tr!("逗号分隔，按原文顺序导入。"));
                    }
                } else if self.scope == 1 {
                    hint(ui, &msg!("只导入正在预览的第 {0} 页。", index + 1));
                } else if !short {
                    hint(ui, tr!("导入全部页面，原文件保持不变。"));
                }
                ui.add_space(if short { 6. } else { 17. });
                heading(ui, tr!("文字提取"));
                let mut explanation = "";
                for (i, (mode, name, description)) in [
                    (
                        PdfMode::Auto,
                        tr!("自动"),
                        tr!("读取文字层，扫描页尝试识字。"),
                    ),
                    (
                        PdfMode::Text,
                        tr!("文字层和配图"),
                        tr!("保留内嵌图像，不启动识字。"),
                    ),
                    (
                        PdfMode::Ocr,
                        tr!("整页重新识别"),
                        tr!("适合乱码、轮廓字和扫描件。"),
                    ),
                ]
                .iter()
                .enumerate()
                {
                    let h = if short {
                        35.
                    } else if compact {
                        71.
                    } else {
                        61.
                    };
                    let (r, _) =
                        ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::hover());
                    let b = r.shrink2(vec2(0., 3.));
                    let response = hover(ui, ("import-mode", i), b, "");
                    if response.clicked() {
                        self.options.mode = *mode;
                    }
                    let active = self.options.mode == *mode;
                    if active {
                        explanation = description;
                    }
                    let p = ui.painter();
                    if active || response.hovered() {
                        p.rect_filled(b, 8, if active { t.selected } else { t.hover });
                    }
                    let dot = b.left_top() + vec2(15., if short { b.height() / 2. } else { 17. });
                    p.circle_stroke(
                        dot,
                        6.,
                        Stroke::new(1., if active { t.accent } else { t.muted }),
                    );
                    if active {
                        p.circle_filled(dot, 3.5, t.accent);
                    }
                    label(
                        p,
                        dot + vec2(15., 0.),
                        name,
                        bold(13.5),
                        if active { t.accent } else { t.text },
                    );
                    if short {
                        response.on_hover_text(*description);
                        continue;
                    }
                    let body = p.layout(
                        description.to_string(),
                        font(12.),
                        t.minor,
                        (b.width() - 36.).max(36.),
                    );
                    p.galley(b.left_top() + vec2(30., 29.), body, t.minor);
                }
                if short {
                    hint(ui, explanation);
                    ui.add_space(6.);
                    return;
                }
                ui.add_space(11.);
                hint(
                    ui,
                    match self.options.mode {
                        PdfMode::Ocr => {
                            tr!("每次最多 256 页。识别仅在本机执行，请核对表格、数字和公式。")
                        }
                        PdfMode::Text => {
                            tr!(
                                "仅读取已有文字与配图。扫描件或文字显示异常时，可改用整页重新识别。"
                            )
                        }
                        PdfMode::Auto => {
                            tr!("识字和转换都在本机完成。文稿中保留识别页的核对图链接。")
                        }
                    },
                );
                ui.add_space(6.);
            });
    }

    pub(super) fn start(&mut self, app: &mut Rabbit, index: usize) -> bool {
        if self.count(index).is_err() {
            return false;
        }
        let Ok(options) = self.options(index) else {
            return false;
        };
        let path = self.path.clone();
        if app
            .loading
            .iter()
            .any(|job| super::super::links::same_path(&job.path, &path))
        {
            app.notice(tr!("这份文件已经在导入。"));
            return false;
        }
        let Some(source) = self.source.take() else {
            return false;
        };
        let source = match Arc::try_unwrap(source) {
            Ok(src) => src,
            Err(src) => {
                self.source = Some(src);
                return false;
            }
        };
        app.load_document(path, None, Some((source, options)));
        true
    }
}

impl Rabbit {
    pub(in crate::app) fn pick_pdf(&mut self) {
        if !self.interactive {
            return;
        }
        if let Some(path) = self
            .open_picker()
            .set_title(tr!("按页导入 PDF"))
            .add_filter(tr!("PDF 文档"), &["pdf"])
            .pick_file()
        {
            self.preview_pdf(path);
        }
    }
    pub(in crate::app) fn preview_pdf(&mut self, path: PathBuf) {
        self.find.dismiss();
        let mut dialog = Print::new(
            self.tab(),
            Buffer::new(""),
            tr!("选页导入"),
            model::file_name(&path),
            PdfSettings::default(),
        );
        dialog.images = Default::default();
        dialog.input = Some(Import {
            path,
            source: None,
            scope: 0,
            options: PdfImport::default(),
        });
        self.overlays.print = Some(dialog);
    }
}
