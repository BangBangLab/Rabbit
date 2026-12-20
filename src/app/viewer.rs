//! In-app inspection of formulas, diagrams and source scans. The viewer
//! consumes its own shortcuts so the underlying Markdown cannot be edited.
use super::{
    Rabbit,
    art::{ArtCache, Key as ArtKey, Status},
    jobs::{Completion, guarded},
    theme::*,
};
use eframe::egui::*;
use egui_phosphor::regular as ph;
use rabbit_markdown::storage::{self, Stamp};
use std::sync::Arc;

pub(super) struct Viewer {
    key: Arc<ArtKey>,
    image_at: Option<usize>,
    pub scale: Option<f32>,
    pan: Vec2,
}
enum Action {
    Close,
    Copy,
    Save(bool),
    Request,
    Localize,
    EnableDocument,
}
impl Viewer {
    pub fn new(key: Arc<ArtKey>, image_at: Option<usize>) -> Self {
        Self {
            key,
            image_at,
            scale: None,
            pan: Vec2::ZERO,
        }
    }
    fn title(&self) -> &'static str {
        match &*self.key {
            ArtKey::Math(..) => "LaTeX 公式",
            ArtKey::Diagram(..) => "Mermaid 图表",
            ArtKey::Picture(..) | ArtKey::Thumbnail(_) => "图片预览",
            ArtKey::Remote(_) => "远程图片",
        }
    }
    fn show(&mut self, ui: &Ui, t: Palette, media: &mut ArtCache) -> Option<Action> {
        let ctx = ui.ctx().clone();
        let screen = ui.max_rect();
        let width = (screen.width() - 78.).min(1670.);
        let height = (screen.height() - 173.).min(1280.);
        let mut action = None;
        if let ArtKey::Remote(url) = &*self.key {
            media.remote.observe(url, true);
        }
        let status = media.get((*self.key).clone());
        let rendered = matches!(status, Status::Ready(_));
        let mut zoom = 1.;
        let mut reset = false;
        let mut original = false;
        if rendered {
            ctx.input(|i| {
                if i.events.iter().any(|e| matches!(e, Event::Copy)) {
                    action = Some(Action::Copy);
                }
                if i.key_pressed(Key::Equals) || i.key_pressed(Key::Plus) {
                    zoom = 1.25;
                }
                if i.key_pressed(Key::Minus) {
                    zoom = 0.8;
                }
                if i.key_pressed(Key::Num0) {
                    reset = true;
                }
                if i.key_pressed(Key::Num1) {
                    original = true;
                }
            });
        }
        let response = Modal::new(Id::unique("art-viewer"))
            .frame(
                Frame::popup(ui.style())
                    .inner_margin(15)
                    .corner_radius(14)
                    .fill(t.panel)
                    .stroke(Stroke::new(1., t.border)),
            )
            .show(&ctx, |ui| {
                ui.set_width(width);
                ui.spacing_mut().item_spacing = vec2(7., 8.);
                let (header, _) = ui.allocate_exact_size(vec2(width, 32.), Sense::hover());
                let p = ui.painter();
                label(
                    p,
                    header.left_center() + vec2(5., 0.),
                    self.title(),
                    bold(16.),
                    t.ink,
                );
                let mid = header.center().y;
                let x = header.right();
                let ready = matches!(status, Status::Ready(_));
                let btn = |r: Rect, s: &str, tip: &str| {
                    let hit = hover(ui, ("view", s), r, tip);
                    p.rect_filled(
                        r,
                        6,
                        if hit.hovered() && ready {
                            t.selected
                        } else {
                            t.code_bg
                        },
                    );
                    p.text(
                        r.center(),
                        Align2::CENTER_CENTER,
                        s,
                        font(13.),
                        if ready { t.text } else { t.muted },
                    );
                    ready && hit.clicked()
                };
                if icon_button(
                    ui,
                    t,
                    "exit-viewer",
                    bounds(x - 31., mid - 15., 30., 30.),
                    ph::X,
                    "关闭  Esc",
                    false,
                ) {
                    action = Some(Action::Close);
                }
                let remote = matches!(&*self.key, ArtKey::Remote(_));
                if (!remote || ready)
                    && btn(
                        bounds(x - 127., mid - 15., 86., 30.),
                        "保存 PNG",
                        "另存为 PNG",
                    )
                {
                    action = Some(Action::Save(false));
                }
                if !matches!(&*self.key, ArtKey::Picture(..) | ArtKey::Remote(_)) {
                    if btn(
                        bounds(x - 220., mid - 15., 86., 30.),
                        "保存 SVG",
                        "保存为矢量图",
                    ) {
                        action = Some(Action::Save(true));
                    }
                    if btn(
                        bounds(x - 391., mid - 15., 78., 30.),
                        "复制源码",
                        "复制 Markdown 源码",
                    ) && let Some(src) = self.key.source()
                    {
                        ctx.copy_text(src);
                    }
                }
                if let ArtKey::Remote(url) = &*self.key {
                    if ready && width >= 570. {
                        short(
                            p,
                            pos2(header.left() + 85., mid),
                            &super::remote::host(url),
                            font(12.),
                            t.minor,
                            width - 460.,
                        );
                    }
                    if ready
                        && self.image_at.is_some()
                        && btn(
                            bounds(x - 323., mid - 15., 104., 30.),
                            "转为本地图片",
                            "只替换此处的图片地址。保存文稿时将当前画面存为 PNG",
                        )
                    {
                        action = Some(Action::Localize);
                    }
                    if icon_button(
                        ui,
                        t,
                        "image-link",
                        bounds(x - if ready { 360. } else { 68. }, mid - 15., 30., 30.),
                        ph::LINK,
                        "复制图片链接",
                        false,
                    ) {
                        ctx.copy_text(url.to_string());
                    }
                }
                let dx = if matches!(&*self.key, ArtKey::Picture(..) | ArtKey::Remote(_)) {
                    212.
                } else {
                    305.
                };
                if (!remote || ready)
                    && btn(
                        bounds(x - dx, mid - 15., 78., 30.),
                        "复制图片",
                        "复制到剪贴板  Ctrl + C",
                    )
                {
                    action = Some(Action::Copy);
                }
                let (area, hit) =
                    ui.allocate_exact_size(vec2(width, height), Sense::click_and_drag());
                let painter = ui.painter().with_clip_rect(area);
                painter.rect_filled(area, 8, t.paper);
                stroke(&painter, area, 8, t.border);
                let (tools, _) = ui.allocate_exact_size(vec2(width, 33.), Sense::hover());
                let y = tools.center().y;
                let mid = tools.center().x;
                if rendered
                    && icon_button(
                        ui,
                        t,
                        "zoom-out-image",
                        bounds(mid - 96., y - 15., 30., 30.),
                        ph::MINUS,
                        "缩小",
                        false,
                    )
                {
                    zoom = 0.8;
                }
                if rendered
                    && icon_button(
                        ui,
                        t,
                        "zoom-in-image",
                        bounds(mid + 10., y - 15., 30., 30.),
                        ph::PLUS,
                        "放大",
                        false,
                    )
                {
                    zoom = 1.25;
                }
                if rendered
                    && icon_button(
                        ui,
                        t,
                        "fit-image",
                        bounds(mid + 52., y - 15., 30., 30.),
                        ph::CORNERS_OUT,
                        "适应窗口  0",
                        false,
                    )
                {
                    reset = true;
                }
                if rendered
                    && hover(
                        ui,
                        "actual-size",
                        bounds(mid - 66., y - 15., 74., 30.),
                        "原始大小  1",
                    )
                    .clicked()
                {
                    original = true;
                }
                match (&status, &*self.key) {
                    (Status::Ready(tex), _) => {
                        let fit = ((area.width() - 36.) / tex.size.x)
                            .min((area.height() - 36.) / tex.size.y)
                            .clamp(0.001, 2.5);
                        let old = self.scale.unwrap_or(fit);
                        if hit.hovered() {
                            let (scroll, factor) =
                                ui.input(|i| (i.smooth_scroll_delta.y, i.zoom_delta()));
                            zoom *= factor * (scroll * 0.004).exp();
                            if hit.double_clicked() {
                                if self.scale.is_some() {
                                    reset = true;
                                } else {
                                    zoom = 2.;
                                }
                            }
                            ctx.set_cursor_icon(if hit.dragged() {
                                CursorIcon::Grabbing
                            } else {
                                CursorIcon::Grab
                            });
                        }
                        if reset {
                            self.scale = None;
                            self.pan = Vec2::ZERO;
                        } else if original {
                            self.scale = Some(1.);
                            self.pan = Vec2::ZERO;
                        } else if zoom != 1. && zoom.is_finite() {
                            let new = (old * zoom).clamp((fit * 0.2).min(0.10), 16.);
                            let delta = hit.hover_pos().unwrap_or(area.center()) - area.center();
                            self.pan = delta + (self.pan - delta) * (new / old);
                            self.scale = Some(new);
                        }
                        let scale = self.scale.unwrap_or(fit);
                        let size = tex.size * scale;
                        let allowed = ((size - area.size()) * 0.5).max(Vec2::ZERO);
                        self.pan = (self.pan + hit.drag_delta()).clamp(-allowed, allowed);
                        let rect = Rect::from_center_size(area.center() + self.pan, size);
                        painter.image(
                            tex.handle.id(),
                            rect,
                            bounds(0., 0., 1., 1.),
                            Color32::WHITE,
                        );
                        ui.painter().text(
                            pos2(mid - 29., y),
                            Align2::CENTER_CENTER,
                            format!("{:.0}%", scale * 100.),
                            font(13.),
                            t.text,
                        );
                        label(
                            ui.painter(),
                            pos2(tools.left() + 5., y),
                            &format!("{:.0} × {:.0}", tex.size.x, tex.size.y),
                            font(12.),
                            t.muted,
                        );
                        ui.painter().text(
                            pos2(tools.right() - 6., y),
                            Align2::RIGHT_CENTER,
                            "滚轮缩放，拖动查看",
                            font(12.),
                            t.muted,
                        );
                    }
                    (Status::Waiting, _) => {
                        painter.text(
                            area.center(),
                            Align2::CENTER_CENTER,
                            if matches!(&*self.key, ArtKey::Remote(_)) {
                                "正在加载图片…"
                            } else {
                                "正在排版…"
                            },
                            font(15.),
                            t.muted,
                        );
                    }
                    (Status::Blocked | Status::Error(_), ArtKey::Remote(url)) => {
                        let error = if let Status::Error(error) = &status {
                            Some(error.as_ref())
                        } else {
                            None
                        };
                        if let Some(choice) = remote_prompt(ui, area, t, url, error) {
                            action = Some(choice);
                        }
                    }
                    (Status::Blocked, _) => {}
                    (Status::Error(error), _) => {
                        let galley = painter.layout(
                            error.to_string(),
                            font(14.),
                            t.error,
                            area.width() - 66.,
                        );
                        painter.galley(area.center() - galley.size() * 0.5, galley, t.error);
                    }
                }
            });
        if response.should_close() {
            action = Some(Action::Close);
        }
        action
    }
}

fn remote_prompt(
    ui: &mut Ui,
    area: Rect,
    t: Palette,
    url: &str,
    error: Option<&str>,
) -> Option<Action> {
    let (message, label) = match error {
        Some(e) => (e, "重新加载"),
        None => (
            "自动加载已关闭。加载时，图片网站可获知你的 IP 地址。",
            "仅加载这张图",
        ),
    };
    let r = Rect::from_center_size(
        area.center(),
        vec2((area.width() - 24.).clamp(80., 410.), 166.),
    );
    ui.scope_builder(UiBuilder::new().max_rect(r), |ui| {
        ui.vertical_centered(|ui| {
            ui.add(
                Label::new(
                    RichText::new(super::remote::host(url))
                        .font(bold(16.))
                        .color(t.ink),
                )
                .truncate(),
            );
            ui.add_space(5.);
            ui.label(RichText::new(message).font(font(14.)).color(t.minor));
            ui.add_space(9.);
            if ui
                .add_sized(
                    [130., 34.],
                    Button::new(RichText::new(label).color(Color32::WHITE)).fill(t.button),
                )
                .clicked()
            {
                return Some(Action::Request);
            }
            if error.is_none()
                && ui
                    .link("仅在此文稿按需加载")
                    .on_hover_text("仅对当前标签页生效，关闭文稿后恢复默认设置")
                    .clicked()
            {
                return Some(Action::EnableDocument);
            }
            None
        })
        .inner
    })
    .inner
}

impl Rabbit {
    pub(super) fn show_viewer(&mut self, ui: &Ui, t: Palette) {
        if self.dialog.is_some() {
            return;
        }
        let Some(viewer) = &mut self.viewer else {
            return;
        };
        let action = viewer.show(ui, t, &mut self.media);
        let key = viewer.key.clone();
        let title = viewer.title();
        let image_at = viewer.image_at;
        let images = self.tab().images.clone();
        let bytes = if let ArtKey::Remote(url) = &*key {
            self.media.remote.bytes(url)
        } else {
            None
        };
        match action {
            Some(Action::Localize) => {
                if let (Some(at), ArtKey::Remote(url), Some(data)) = (image_at, &*key, bytes) {
                    self.localize_picture(at, url.clone(), data);
                }
            }
            Some(Action::EnableDocument) => {
                if !self.loads_images() {
                    self.apply(super::Cmd::RemoteDocument);
                }
            }
            Some(Action::Request) => {
                if let ArtKey::Remote(url) = &*key {
                    self.media.remote.request_once(url);
                    self.media.version += 1;
                    self.ctx.request_repaint();
                }
            }
            None => {}
            Some(Action::Close) => {
                self.viewer = None;
                self.ctx.request_repaint();
            }
            Some(Action::Copy) => {
                self.background(move || {
                    let _images = images;
                    Completion::CopiedImage(guarded(|| {
                        let art = if let Some(data) = bytes {
                            rabbit_markdown::media::decode_picture(&data)?
                        } else {
                            key.render()?
                        };
                        Ok(ColorImage::from_rgba_unmultiplied(
                            [art.width as usize, art.height as usize],
                            &art.pixels,
                        ))
                    }))
                });
            }
            Some(Action::Save(svg)) => {
                if !self.interactive {
                    return;
                }
                let ext = if svg { "svg" } else { "png" };
                let Some(mut dest) = rfd::FileDialog::new()
                    .set_title("保存图片")
                    .set_file_name(format!("{title}.{ext}"))
                    .add_filter(ext.to_uppercase(), &[ext])
                    .save_file()
                else {
                    return;
                };
                if dest.extension().is_none() {
                    dest.set_extension(ext);
                }
                if !dest
                    .extension()
                    .is_some_and(|s| s.eq_ignore_ascii_case(ext))
                {
                    self.error(format!("请选择 .{ext} 格式的文件名。"));
                    return;
                }
                let expected = Stamp::read(&dest);
                self.background(move || {
                    let _images = images;
                    Completion::Exported(
                        dest.clone(),
                        guarded(|| {
                            let data = if let Some(data) = bytes {
                                rabbit_markdown::media::decode_picture(&data)?.png()?
                            } else if svg {
                                key.svg()?
                            } else {
                                key.png()?
                            };
                            storage::atomic_write(&dest, expected, |w| {
                                w.write_all(&data)?;
                                Ok(())
                            })?;
                            Ok(vec![])
                        }),
                    )
                });
            }
        }
    }
}
