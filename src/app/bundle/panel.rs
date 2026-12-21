//! Only visible rows request thumbnails. File selection stays in the plan,
//! so scrolling a picture out of view never changes a decision.
use super::{Panel, Plan};
use crate::app::{
    art::{ArtCache, Key as ArtKey, Status},
    model,
    theme::*,
};
use eframe::egui::*;
use egui_phosphor::regular as ph;

pub(super) enum Action {
    Stay,
    Cancel,
    Export,
}

fn row(ui: &mut Ui, plan: &mut Plan, index: usize, media: &mut ArtCache, t: Palette) {
    let item = &plan.items()[index];
    let ok = item.problem().is_none();
    let (rect, response) = ui.allocate_exact_size(
        vec2(ui.available_width(), 52.),
        if ok { Sense::click() } else { Sense::hover() },
    );
    let p = ui.painter();
    let y = rect.center().y;
    if ok && response.hovered() {
        p.rect_filled(rect, 6, t.hover);
    }
    let center = pos2(rect.left() + 15., y);
    let check = Rect::from_center_size(center, vec2(17., 17.));
    if item.selected() {
        p.rect_filled(check, 4, t.button);
        glyph(p, center, ph::CHECK, 13., Color32::WHITE);
    } else if ok {
        p.rect_stroke(check, 4, Stroke::new(1., t.muted), StrokeKind::Inside);
    } else {
        glyph(p, center, ph::WARNING_CIRCLE, 19., t.marker);
    }
    let center = pos2(rect.left() + 56., y);
    let mut texture = None;
    if let Some(preview) = plan.preview(index)
        && let Status::Ready(tex) = media.get(ArtKey::Thumbnail(preview))
    {
        let r = Rect::from_center_size(center, tex.fit(1., vec2(44., 38.)));
        p.image(
            tex.handle.id(),
            r,
            Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
            Color32::WHITE,
        );
        texture = Some(tex);
    } else {
        glyph(
            p,
            center,
            if ok { ph::FILE_IMAGE } else { ph::LINK },
            21.,
            t.muted,
        );
    }
    let x = rect.left() + 90.;
    let max = (rect.width() - 195.).max(48.);
    let description = item.problem().map(crate::app::i18n::diagnostic);
    let problem = description.as_deref();
    let text = if ok { t.ink } else { t.minor };
    let label = |message: &str, y: f32, size: f32, color: Color32| {
        let galley = p.layout_no_wrap(message.to_owned(), font(size), color);
        p.with_clip_rect(bounds(x, y - 13., max, 26.)).galley(
            pos2(x, y - galley.size().y * 0.5),
            galley,
            color,
        );
    };
    label(item.name(), y - if ok { 0. } else { 9. }, 14., text);
    if let Some(reason) = problem {
        label(reason, y + 10., 12., t.minor);
    }
    let detail = if ok {
        model::size(item.size() as usize)
    } else {
        tr!("仅保留链接").into()
    };
    p.text(
        pos2(rect.right() - 9., y),
        Align2::RIGHT_CENTER,
        detail,
        font(12.5),
        t.minor,
    );
    let clicked = ok && response.clicked();
    let response = if ok {
        response.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        response
    };
    response.on_hover_ui(|ui| {
        ui.set_max_width(420.);
        if let Some(tex) = texture {
            ui.image((tex.handle.id(), tex.fit(1., vec2(112., 112.))));
        }
        ui.label(item.name());
        if let Some(note) = problem {
            ui.label(note);
        }
    });
    if clicked {
        plan.select(index, !item.selected());
    }
}

fn confirm(
    ui: &mut Ui,
    plan: &mut Plan,
    media: &mut ArtCache,
    t: Palette,
    height: f32,
    submit: bool,
) -> Action {
    ui.horizontal(|ui| {
        ui.label(RichText::new(ph::FILE_ZIP).font(icon(24.)).color(t.accent));
        ui.label(
            RichText::new(tr!("打包 Markdown 与配图"))
                .font(bold(19.))
                .color(t.ink),
        );
    });
    ui.horizontal(|ui| {
        ui.label(RichText::new(ph::FILE_TEXT).font(icon(19.)).color(t.minor));
        ui.allocate_ui(vec2((ui.available_width() - 96.).max(120.), 21.), |ui| {
            ui.add(
                Label::new(RichText::new(plan.document()).font(bold(15.)).color(t.ink)).truncate(),
            )
            .on_hover_text(plan.document());
        });
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.label(RichText::new(model::size(plan.document_size())).color(t.minor));
        });
    });
    ui.separator();
    let n = plan.items().len();
    if n == 0 {
        ui.add_space(8.);
        ui.label(tr!("没有需要附带的图片。ZIP 中会包含当前文稿。"));
        ui.add_space(8.);
    } else {
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(msg!(
                    "已选 {0} / {1} 张配图",
                    plan.count(),
                    plan.available()
                ))
                .font(bold(14.))
                .color(t.ink),
            );
            let other = n - plan.available();
            if other != 0 {
                ui.label(
                    RichText::new(msg!("另有 {0} 个仅保留链接", other))
                        .font(font(12.))
                        .color(t.minor),
                );
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                for (caption, enabled) in [(tr!("全不选"), false), (tr!("全选"), true)] {
                    if ui.link(caption).clicked() {
                        for i in 0..n {
                            plan.select(i, enabled);
                        }
                    }
                }
            });
        });
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing.y = 1.;
            ScrollArea::vertical()
                .id_salt("bundle-list")
                .scroll_bar_visibility(if n as f32 * 53. > height {
                    scroll_area::ScrollBarVisibility::AlwaysVisible
                } else {
                    scroll_area::ScrollBarVisibility::VisibleWhenNeeded
                })
                .max_height(height)
                .auto_shrink([false, true])
                .show_rows(ui, 52., n, |ui, range| {
                    for i in range {
                        row(ui, plan, i, media, t);
                    }
                });
        });
        ui.label(
            RichText::new(tr!(
                "只打包勾选的原图，可能含拍摄信息。正文中的所有链接都会保留。"
            ))
            .font(font(12.5))
            .color(t.minor),
        );
    }
    ui.separator();
    let mut action = Action::Stay;
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(msg!("压缩前约 {0}", model::size(plan.bytes() as usize))).color(t.minor),
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if ui
                .add(
                    Button::new(RichText::new(tr!("保存 ZIP…")).color(Color32::WHITE))
                        .fill(t.button)
                        .min_size(vec2(112., 34.))
                        .corner_radius(7),
                )
                .on_hover_text("Ctrl + Enter")
                .clicked()
                || submit
            {
                action = Action::Export;
            }
            if ui
                .add_sized([78., 34.], Button::new(tr!("取消")).corner_radius(7))
                .clicked()
            {
                action = Action::Cancel;
            }
        });
    });
    action
}

impl Panel {
    pub(super) fn draw(&mut self, ctx: &Context, media: &mut ArtCache, t: Palette) -> Action {
        let screen = ctx.content_rect();
        let submit = ctx.input(|i| i.modifiers.command && i.key_pressed(Key::Enter));
        let response = Modal::new(Id::unique("confirm-bundle"))
            .frame(
                Frame::popup(&ctx.global_style())
                    .inner_margin(21)
                    .corner_radius(14)
                    .fill(t.panel)
                    .stroke(Stroke::new(1., t.border)),
            )
            .show(ctx, |ui| {
                ui.set_width((screen.width() - 92.).clamp(360., 620.));
                ui.spacing_mut().item_spacing = vec2(10., 9.);
                if let Some(plan) = &mut self.plan {
                    confirm(
                        ui,
                        plan,
                        media,
                        t,
                        (screen.height() - 270.).clamp(58., 318.),
                        submit,
                    )
                } else {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(self.progress.label());
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui.button(tr!("取消")).clicked() {
                                Action::Cancel
                            } else {
                                Action::Stay
                            }
                        })
                        .inner
                    })
                    .inner
                }
            });
        if response.should_close() {
            Action::Cancel
        } else {
            response.inner
        }
    }
}
