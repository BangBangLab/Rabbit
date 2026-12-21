//! Output format, chapter sizing and preview rows for the current plan.
use super::Panel;
use crate::app::{model, theme::*};
use eframe::egui::*;
use rabbit_markdown::convert::{
    Format,
    volumes::{Settings, Stage},
};

fn level(n: u8) -> String {
    match n {
        0 => tr!("自动分卷").into(),
        1 => tr!("每个一级标题").into(),
        _ => msg!(
            "一级至{0}级标题",
            [
                "",
                tr!("一"),
                tr!("二"),
                tr!("三"),
                tr!("四"),
                tr!("五"),
                tr!("六")
            ][n as usize]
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
    pub(super) fn setup(&mut self, ui: &mut Ui, t: Palette, compact: bool) {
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
                        ui.label(
                            RichText::new(tr!("分卷方式"))
                                .font(font(13.))
                                .color(t.minor),
                        );
                        ComboBox::from_id_salt("volumes-level")
                            .width(block)
                            .selected_text(level(self.settings.level))
                            .show_ui(ui, |ui| {
                                for n in 0..=6 {
                                    ui.selectable_value(&mut self.settings.level, n, level(n));
                                }
                            });
                    } else {
                        ui.label(
                            RichText::new(tr!("每卷原文约"))
                                .font(font(13.))
                                .color(t.minor),
                        );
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
            Format::Markdown => tr!("保留原文换行，按顺序合并各卷即可还原 UTF-8 文本。"),
            Format::Html => tr!("生成网页总目录和上下卷导航，自动调整跨卷标题链接。"),
            Format::Pdf => tr!("各卷独立编页，沿用最近的纸张和字号设置。"),
            Format::Word => tr!("每卷为独立的 Word 文档，可分别更新目录和页码。"),
            Format::Latex => tr!("每卷分别编译，配图统一保存在同目录的 rabbit-assets 中。"),
        };
        if !compact {
            ui.label(RichText::new(detail).font(font(13.)).color(t.minor));
        }
    }
    pub(super) fn plan_rows(&self, ui: &mut Ui, t: Palette, height: f32) {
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
                    msg!(
                        "正在查找章节和段落…  {0}%",
                        format_args!("{:.0}", n as f32 / total.max(1) as f32 * 100.)
                    )
                } else {
                    tr!("正在预览分卷…").into()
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
                tr!("预览 · 共 1 卷").into()
            } else {
                msg!("预览 · 共 {0} 卷", parts.len())
            };
            ui.horizontal(|ui| {
                ui.label(RichText::new(label).font(bold(13.)).color(t.ink));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(
                        RichText::new(tr!("原文行号"))
                            .font(font(12.))
                            .color(t.minor),
                    );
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
                            msg!("第 {0} 卷", i + 1)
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
