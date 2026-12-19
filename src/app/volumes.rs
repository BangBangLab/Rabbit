//! Preview chapter boundaries on a snapshot, with an independently
//! cancellable worker for the eventual export.
use super::{
    Rabbit,
    jobs::{Completion, Outcome, guarded},
    model,
    theme::*,
};
use eframe::egui::*;
use rabbit_markdown::{
    assets,
    buffer::Buffer,
    convert::{
        Format,
        volumes::{self, Completed, Part, Progress, Settings, Stage},
    },
    storage,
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
            scope: "全文",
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
enum Action {
    Start,
    New,
    Close,
}
fn folder(parent: &Path, name: &str, format: Format) -> anyhow::Result<PathBuf> {
    let name: String = name
        .chars()
        .filter(|c| !c.is_control() && !r#"\/:*?"<>|"#.contains(*c))
        .take(60)
        .collect();
    let stem = format!("{}-{}分卷", name.trim(), format.label());
    let mut path = parent.join(&stem);
    let mut num = 2;
    while path.try_exists()? {
        path = parent.join(format!("{stem}-{num}"));
        num += 1;
        anyhow::ensure!(num <= 10000, "同名目录过多，请选择其他保存位置。");
    }
    Ok(path)
}
impl Panel {
    pub fn menu(&self) -> &'static str {
        if self.running.is_some() {
            "查看分卷进度…"
        } else if self.done.is_some() {
            "分卷导出与结果…"
        } else {
            "分卷导出…"
        }
    }
    pub fn status(&self) -> Option<(String, f32)> {
        let stage = self.running.as_ref()?.stage();
        let pct = |n: usize, total: usize| n as f32 / total.max(1) as f32;
        Some(match stage {
            Stage::Starting => ("准备分卷".into(), 0.),
            Stage::Scanning(n, total) => (
                format!("扫描长文 {:.0}%", pct(n, total) * 100.),
                0.1 * pct(n, total),
            ),
            Stage::Linking(n, total) => {
                (format!("核对引用 {n}/{total}"), 0.1 + 0.1 * pct(n, total))
            }
            Stage::Writing(n, total) => (
                format!("分卷导出 {n}/{total}"),
                0.2 + 0.79 * pct(n - 1, total),
            ),
            Stage::Publishing => ("生成总目录".into(), 1.),
            Stage::Cancelled => ("正在取消分卷…".into(), 0.),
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
                .spawn(move || {
                    let data = guarded(|| volumes::plan(&buf, settings, &watcher));
                    if tx.send(data).is_ok() {
                        repaint.request_repaint();
                    }
                });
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
                    self.planned = Some(Err("预览已停止，请重新选择分卷设置。".into()))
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
            self.notice("请等全文读取完成再导出。");
            return;
        }
        if tab.edit.buf.is_empty() {
            self.notice("先写一些内容，再试试分卷导出。");
            return;
        }
        let format = format.unwrap_or(self.volumes.settings.format);
        self.volumes_for(
            tab.edit.buf.clone(),
            tab.template(format.extension()),
            "全文",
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
        let parent = tab
            .file
            .as_ref()
            .or(tab.original.as_ref())
            .map(|p| storage::parent(p).to_owned());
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
        if !self.volumes.visible || self.dialog.is_some() {
            return;
        }
        let ctx = ui.ctx().clone();
        self.volumes.refresh(&ctx);
        let action = self.volumes.panel(ui, t, self.interactive);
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
                    self.notice(format!("已导出 {count} 卷，在「导出」中查看总目录。"));
                }
            }
            Err(_) if cancelled => {
                if panel.visible {
                    panel.error = Some("已取消导出，未创建分卷文件夹。".into());
                } else {
                    self.notice("已取消分卷导出。");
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

fn level(n: u8) -> String {
    match n {
        0 => "自动分卷".into(),
        1 => "每个一级标题".into(),
        _ => format!(
            "一级至{}级标题",
            ["", "一", "二", "三", "四", "五", "六"][n as usize]
        ),
    }
}
fn capacity(kib: usize) -> String {
    if kib >= 1024 {
        format!("{} MiB", kib / 1024)
    } else {
        format!("{kib} KiB")
    }
}
impl Panel {
    fn setup(&mut self, ui: &mut Ui, t: Palette, compact: bool) {
        let width = ui.available_width();
        ui.horizontal(|ui| {
            let w = (width - 4. * ui.spacing().item_spacing.x) / 5.;
            for f in [
                Format::Markdown,
                Format::Word,
                Format::Pdf,
                Format::Latex,
                Format::Html,
            ] {
                let selected = self.settings.format == f;
                let button = Button::new(
                    RichText::new(f.label())
                        .font(if selected { bold(13.) } else { font(13.) })
                        .color(if selected { t.accent } else { t.text }),
                )
                .corner_radius(7)
                .fill(if selected { t.selected } else { t.paper })
                .stroke(Stroke::new(1., if selected { t.marker } else { t.border }));
                if ui.add_sized([w, 33.], button).clicked() && !selected {
                    self.settings.format = f;
                    self.settings.kib = Settings::new(f).kib;
                }
            }
        });
        ui.horizontal(|ui| {
            let block = (width - 10.) / 2.;
            for i in 0..2 {
                ui.allocate_ui_with_layout(vec2(block, 48.), Layout::top_down(Align::Min), |ui| {
                    ui.spacing_mut().item_spacing.y = 4.;
                    ui.spacing_mut().interact_size.y = 29.;
                    ui.visuals_mut().widgets.inactive.weak_bg_fill = t.side;
                    ui.visuals_mut().widgets.inactive.bg_stroke = Stroke::new(1., t.border);
                    if i == 0 {
                        ui.label(RichText::new("分卷方式").font(font(13.)).color(t.minor));
                        ComboBox::from_id_salt("volumes-level")
                            .width(block)
                            .selected_text(level(self.settings.level))
                            .show_ui(ui, |ui| {
                                for n in 0..=6 {
                                    ui.selectable_value(&mut self.settings.level, n, level(n));
                                }
                            });
                    } else {
                        ui.label(RichText::new("每卷原文约").font(font(13.)).color(t.minor));
                        ComboBox::from_id_salt("volumes-size")
                            .width(block)
                            .selected_text(capacity(self.settings.kib))
                            .show_ui(ui, |ui| {
                                for size in [64, 128, 256, 512, 1024, 2048, 4096, 8192, 16384] {
                                    ui.selectable_value(
                                        &mut self.settings.kib,
                                        size,
                                        capacity(size),
                                    );
                                }
                            });
                    }
                });
            }
        });
        let detail = match self.settings.format {
            Format::Markdown => "保留原文换行，按顺序合并各卷即可还原 UTF-8 文本。",
            Format::Html => "生成网页总目录和上下卷导航，自动调整跨卷标题链接。",
            Format::Pdf => "各卷独立编页，沿用最近的纸张和字号设置。",
            Format::Word => "每卷为独立的 Word 文档，可分别更新目录和页码。",
            Format::Latex => "每卷分别编译，配图统一保存在同目录的 rabbit-assets 中。",
        };
        if !compact {
            ui.label(RichText::new(detail).font(font(13.)).color(t.minor));
        }
    }
    fn plan_rows(&self, ui: &mut Ui, t: Palette, height: f32) {
        let current = (self.settings.level, self.settings.kib, self.settings.format);
        let frame = Frame::new()
            .fill(t.side)
            .corner_radius(8)
            .stroke(Stroke::new(1., t.border))
            .inner_margin(10);
        frame.show(ui, |ui| {
            let w = ui.available_width();
            ui.set_min_width(w);
            let Some(plan) = self
                .planned
                .as_ref()
                .filter(|_| self.options == Some(current))
            else {
                let caption = if let Some(Stage::Scanning(n, total)) =
                    self.preview.as_ref().map(|p| p.progress.stage())
                {
                    format!(
                        "正在查找章节和段落…  {:.0}%",
                        n as f32 / total.max(1) as f32 * 100.
                    )
                } else {
                    "正在预览分卷…".into()
                };
                ui.label(RichText::new(caption).font(font(13.)).color(t.minor));
                return;
            };
            let parts = match plan {
                Ok(parts) => parts,
                Err(e) => {
                    ui.colored_label(t.error, e);
                    return;
                }
            };
            let label = if parts.len() == 1 {
                "预览 · 共 1 卷".into()
            } else {
                format!("预览 · 共 {} 卷", parts.len())
            };
            ui.horizontal(|ui| {
                ui.label(RichText::new(label).font(bold(13.)).color(t.ink));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(RichText::new("原文行号").font(font(12.)).color(t.minor));
                });
            });
            ui.spacing_mut().item_spacing.y = 0.;
            ScrollArea::vertical()
                .id_salt(("volumes-plan", current.0, current.1))
                .min_scrolled_height(26.)
                .max_height(height)
                .auto_shrink([false, true])
                .show_rows(ui, 26., parts.len(), |ui, rows| {
                    for i in rows {
                        let part = &parts[i];
                        let (r, response) =
                            ui.allocate_exact_size(vec2(ui.available_width(), 26.), Sense::hover());
                        let p = ui.painter();
                        let tag = format!("{:02}", i + 1);
                        p.text(
                            r.left_center(),
                            Align2::LEFT_CENTER,
                            tag,
                            mono(12.),
                            t.accent,
                        );
                        let data = if part.first == part.last {
                            part.first.to_string()
                        } else {
                            format!("{} – {}", part.first, part.last)
                        };
                        let lines = p.text(
                            r.right_center() - vec2(3., 0.),
                            Align2::RIGHT_CENTER,
                            data,
                            font(12.),
                            t.minor,
                        );
                        let x = if parts.len() < 1000 { 36. } else { 52. };
                        let title = if part.title.is_empty() {
                            format!("第 {} 卷", i + 1)
                        } else {
                            part.title.clone()
                        };
                        short(
                            p,
                            r.left_center() + vec2(x, 0.),
                            &title,
                            font(13.),
                            t.text,
                            lines.left() - r.left() - x - 10.,
                        );
                        response.on_hover_text(format!(
                            "{}　{}",
                            title,
                            model::size(part.range.len())
                        ));
                    }
                });
        });
    }
}

impl Panel {
    fn panel(&mut self, ui: &mut Ui, t: Palette, interactive: bool) -> Option<Action> {
        let ctx = ui.ctx().clone();
        let screen = ui.max_rect();
        let mut action = None;
        let response=Modal::new(Id::unique("rabbit-volumes")).frame(
            Frame::popup(ui.style()).inner_margin(22).corner_radius(14).fill(t.panel).stroke(Stroke::new(1.,t.border)))
            .show(&ctx,|ui|{
            ui.set_width((screen.width()-82.).clamp(325.,552.));
            let compact=screen.height()<515.;
            ui.spacing_mut().item_spacing=vec2(10.,if compact {7.}else{11.});
            ui.horizontal(|ui|{
                ui.label(RichText::new("分卷导出").font(bold(20.)).color(t.ink));
                let scope=format!("{}  ·  {}",self.scope,model::size(self.length));
                ui.label(RichText::new(scope).font(font(13.)).color(t.minor));
                ui.with_layout(Layout::right_to_left(Align::Center),|ui|{
                    let (r,_)=ui.allocate_exact_size(vec2(ui.available_width(),25.),Sense::hover());
                    let galley=ui.painter().layout_no_wrap(self.name.clone(),font(13.),t.minor);
                    let width=galley.size().x.min(r.width());
                    short(ui.painter(),r.right_center()-vec2(width,0.),&self.name,font(13.),t.minor,width);
                });
            });
            let primary=|s:&str| Button::new(RichText::new(s.to_owned()).color(Color32::WHITE)).fill(t.button).corner_radius(7).min_size(vec2(102.,34.));
            if let Some(done)=&self.done {
                ui.separator();
                ui.label(RichText::new(format!("已导出 {} 卷 {} 和一份网页总目录",done.count,self.settings.format.label())).font(bold(15.)).color(t.ok));
                let path=done.index.display().to_string();
                ui.label(RichText::new(&path).font(font(13.)).color(t.minor));
                if !done.notes.is_empty(){
                    ScrollArea::vertical().max_height(120.).show(ui,|ui|{
                        for msg in &done.notes {ui.label(RichText::new(msg).font(font(13.)).color(t.minor));}
                    });
                }
                ui.horizontal(|ui|{
                    if ui.button("再导出").clicked(){action=Some(Action::New);}
                    ui.with_layout(Layout::right_to_left(Align::Center),|ui|{
                        if ui.add(primary("打开总目录")).clicked() && interactive {
                            if done.index.is_file(){ctx.open_url(OpenUrl::new_tab(path.clone()));}
                            else{self.error=Some("总目录已移动，请检查文件位置。".into());}
                        }
                        if ui.button("复制路径").clicked(){ctx.copy_text(path);}
                        if ui.button("关闭").clicked(){action=Some(Action::Close);}
                    });
                });
            }else if let Some((title,pct))=self.status() {
                ui.separator();
                ui.label(RichText::new(title).font(bold(15.)).color(t.accent));
                ui.add(ProgressBar::new(pct).fill(t.button).show_percentage());
                ui.label(RichText::new("可以继续编辑。导出内容以开始分卷时为准。").font(font(13.)).color(t.minor));
                ui.with_layout(Layout::right_to_left(Align::Center),|ui|{
                    if ui.add(primary("后台运行")).clicked(){action=Some(Action::Close);}
                    if let Some(job)=&self.running
                      && !matches!(job.stage(),Stage::Publishing|Stage::Cancelled)
                      && ui.button("取消导出").clicked() {job.cancel();}
                });
            }else{
                let large=self.length>rabbit_markdown::convert::LAYOUT_LIMIT;
                let budget=if compact{337.}else{387.}
                    +if large && !compact {38.}else{0.}
                    +if self.error.is_some(){34.}else{0.};
                let height=((screen.height()-budget)/26.).floor().clamp(1.,6.)*26.;
                if large && !compact {
                        ui.label(RichText::new("文稿超过单次排版上限，可分卷导出。每卷尽量保持章节、表格和代码完整。").font(font(13.)).color(t.minor));
                }
                self.setup(ui,t,compact);
                self.plan_rows(ui,t,height);
                ui.horizontal(|ui|{
                        ui.label(RichText::new("保存位置").font(font(13.)).color(t.minor));
                        let path=self.parent.as_ref().map(|p|p.display().to_string()).unwrap_or_else(||"请选择上级文件夹".into());
                        let (r,resp)=ui.allocate_exact_size(vec2((ui.available_width()-90.).max(35.),30.),Sense::hover());
                        short(ui.painter(),r.left_center(),&path,font(13.),t.text,r.width());
                        resp.on_hover_text(path);
                        if ui.add_sized([74.,30.],Button::new("选择…")).clicked() && interactive {
                            let mut picker=rfd::FileDialog::new().set_title("选择上级文件夹，将在里面新建分卷目录");
                            if let Some(parent)=&self.parent {picker=picker.set_directory(parent);}
                            if let Some(parent)=picker.pick_folder() {self.parent=Some(parent);self.error=None;}
                        }
                });
                ui.horizontal(|ui|{
                    if self.settings.format != Format::Markdown {
                        let mut serial=self.settings.jobs==1;
                        if ui.checkbox(&mut serial,RichText::new("节省内存").font(font(13.)).color(t.text))
                            .on_hover_text("逐卷排版，降低内存占用。关闭时按电脑性能并行排版。")
                            .changed() {
                            self.settings.jobs=usize::from(serial);
                        }
                    }
                    if ui.available_width() > 349. {
                        ui.label(RichText::new("新建文件夹，重名自动编号").font(font(12.5)).color(t.minor));
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center),|ui|{
                        let enabled=self.parent.is_some() && !matches!(self.planned,Some(Err(_)));
                        let shortcut=ui.input(|i|i.modifiers.command && i.key_pressed(Key::Enter));
                        if ui.add_enabled(enabled,primary("开始导出")).on_hover_text("Ctrl + Enter").clicked() || enabled && shortcut {
                            action=Some(Action::Start);
                        }
                        if ui.add_sized([65.,34.],Button::new("取消")).clicked(){action=Some(Action::Close);}
                    });
                });
            }
            if let Some(e)=&self.error {ui.colored_label(t.error,e);}
        });
        if response.should_close() {
            Some(Action::Close)
        } else {
            action
        }
    }
}
