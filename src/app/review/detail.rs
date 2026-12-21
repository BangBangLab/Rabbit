//! Visible change only. Large replacements are paged independently on
//! either side. The exact result for ordinary selections comes from the core.
use super::{Review, state::MANUAL_LIMIT};
use crate::app::{model, theme::*};
use eframe::egui::{self, *};
use egui_phosphor::regular as ph;
use rabbit_markdown::{
    buffer::Buffer,
    merge::{Change, Choice, Origin, highlight_ranges},
};
use std::ops::Range;

const PAGE: usize = 6 * 1024;

fn part(buf: &Buffer, range: &Range<usize>, page: usize) -> String {
    let start = range.start + page * PAGE;
    if start >= range.end {
        return String::new();
    }
    let end = buf.floor((start + PAGE).min(range.end));
    buf.text(buf.floor(start)..end)
}

fn inline(base: &str, value: &str, highlight: Color32, t: Palette) -> egui::text::LayoutJob {
    let mut job = egui::text::LayoutJob::default();
    let normal = TextFormat {
        font_id: font(15.),
        color: t.ink,
        line_height: Some(23.),
        ..Default::default()
    };
    let marked = TextFormat {
        background: highlight,
        ..normal.clone()
    };
    let mut pos = 0;
    for r in highlight_ranges(base, value) {
        job.append(&value[pos..r.start], 0., normal.clone());
        job.append(&value[r.clone()], 0., marked.clone());
        pos = r.end;
    }
    job.append(&value[pos..], 0., normal);
    job.wrap.break_anywhere = true;
    job
}

fn chip(ui: &mut Ui, t: Palette, name: &str, selected: bool) -> Response {
    let color = if selected { t.accent } else { t.text };
    ui.add(
        Button::new(RichText::new(name).font(font(13.5)).color(color))
            .fill(if selected { t.selected } else { t.panel })
            .stroke(Stroke::new(1., if selected { t.accent } else { t.border }))
            .min_size(vec2(76., 30.))
            .corner_radius(7),
    )
    .on_hover_cursor(CursorIcon::PointingHand)
}

pub(super) fn short_line(buf: &Buffer, pos: usize) -> String {
    buf.line_number(pos)
        .map_or_else(|| model::size(pos), |n| msg!("第 {0} 行", n))
}

fn kind(c: &Change) -> &'static str {
    match c.origin {
        Origin::Local => tr!("本地改动"),
        Origin::Disk => tr!("磁盘改动"),
        Origin::Compatible => tr!("可合并"),
        Origin::Conflict => tr!("两边都改过"),
    }
}

pub(super) fn decision(c: &Choice) -> &'static str {
    match c {
        Choice::Local => tr!("保留本地"),
        Choice::Disk => tr!("采用磁盘"),
        Choice::Both => tr!("两边都留"),
        Choice::Combined => tr!("合并建议"),
        Choice::Manual(_) => tr!("手动编辑"),
        Choice::Undecided => tr!("待选择"),
    }
}

fn trailing(s: &str) -> (&str, &'static str) {
    if let Some(value) = s.strip_suffix("\r\n") {
        (value, "CRLF")
    } else if let Some(value) = s.strip_suffix('\n') {
        (value, "LF")
    } else {
        (s, "")
    }
}

struct Card<'a> {
    title: &'static str,
    text: &'a str,
    line: String,
    color: Color32,
    selected: bool,
}
impl Card<'_> {
    fn draw(&self, ui: &mut Ui, base: &str, t: Palette) {
        let (text, newline) = trailing(self.text);
        let width = ui.available_width();
        let bg = if self.selected {
            t.selected.gamma_multiply(0.36)
        } else {
            t.side
        };
        Frame::new()
            .fill(bg)
            .corner_radius(9)
            .inner_margin(13)
            .stroke(Stroke::new(
                1.,
                if self.selected { t.accent } else { t.border },
            ))
            .show(ui, |ui| {
                ui.set_width((width - 28.).max(20.));
                ui.set_min_height(72.);
                ui.horizontal(|ui| {
                    ui.label(RichText::new(self.title).font(bold(14.)).color(self.color));
                    ui.label(RichText::new(&self.line).font(font(12.)).color(t.minor));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if self.selected {
                            ui.label(
                                RichText::new(ph::CHECK_CIRCLE)
                                    .font(icon(17.))
                                    .color(t.accent),
                            );
                        }
                        if !newline.is_empty() {
                            ui.label(RichText::new(newline).font(mono(11.)).color(t.muted));
                        }
                    });
                });
                if text.is_empty() {
                    let hint = if self.text.is_empty() {
                        tr!("无内容")
                    } else {
                        tr!("空行")
                    };
                    ui.label(RichText::new(hint).font(font(14.)).color(t.muted));
                } else {
                    let highlight = self.color.gamma_multiply(if t.dark { 0.28 } else { 0.16 });
                    ui.add(
                        Label::new(inline(trailing(base).0, text, highlight, t))
                            .wrap()
                            .selectable(true),
                    );
                }
            });
    }
}

impl Review {
    pub(super) fn details(&mut self, ui: &mut Ui, t: Palette) {
        let i = self.active;
        let c = &self.diff.changes()[i];
        let maximum = c.base.len().max(c.disk.len()).max(c.local.len());
        let pages = maximum.div_ceil(PAGE).max(1);
        ui.horizontal(|ui| {
            ui.label(RichText::new(kind(c)).font(bold(16.)).color(t.ink));
            let pending = self.choices[i] == Choice::Undecided;
            if pending {
                ui.label(
                    RichText::new(tr!("请在下方选择保留的内容"))
                        .font(font(13.))
                        .color(t.error),
                );
            }
            if pages > 1 {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui
                        .add_enabled(self.page + 1 < pages, Button::new(tr!("下页")))
                        .clicked()
                    {
                        self.page += 1;
                    }
                    ui.label(format!("{} / {pages}", self.page + 1));
                    if ui
                        .add_enabled(self.page > 0, Button::new(tr!("上页")))
                        .clicked()
                    {
                        self.page -= 1;
                    }
                });
            }
        });
        let old = part(self.diff.base(), &c.base, self.page);
        let mine = part(self.diff.local(), &c.local, self.page);
        let incoming = part(self.diff.disk(), &c.disk, self.page);
        let (base, ending) = trailing(&old);
        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new(tr!("上次保存"))
                    .font(font(13.))
                    .color(t.minor),
            );
            let content = if old.is_empty() {
                tr!("无内容")
            } else if base.is_empty() {
                tr!("空行")
            } else {
                base
            };
            ui.label(RichText::new(content).font(font(14.)).color(t.text));
            if !ending.is_empty() {
                ui.label(RichText::new(ending).font(mono(11.)).color(t.muted));
            }
        });
        let selected = &self.choices[i];
        let cards = [
            Card {
                title: tr!("本地编辑"),
                line: short_line(self.diff.local(), c.local.start),
                text: &mine,
                color: t.accent,
                selected: matches!(selected, Choice::Local | Choice::Both),
            },
            Card {
                title: tr!("磁盘版本"),
                line: short_line(self.diff.disk(), c.disk.start),
                text: &incoming,
                color: t.ok,
                selected: matches!(selected, Choice::Disk | Choice::Both),
            },
        ];
        ui.columns(2, |cols| {
            for (col, card) in cols.iter_mut().zip(cards) {
                card.draw(col, &old, t)
            }
        });
        let mut choose = None;
        let mut manual = false;
        let allow_edit = c.local.len() + c.disk.len() <= MANUAL_LIMIT;
        ui.horizontal_wrapped(|ui| {
            for (which, key) in [
                (Choice::Local, "Alt + 1"),
                (Choice::Disk, "Alt + 2"),
                (Choice::Both, "Alt + 3"),
                (Choice::Combined, tr!("两个版本的修改互不重叠")),
            ] {
                if which == Choice::Combined && c.combined.is_none() {
                    continue;
                }
                if chip(ui, t, decision(&which), *selected == which)
                    .on_hover_text(key)
                    .clicked()
                {
                    choose = Some(which);
                }
            }
            let resp = ui
                .add_enabled_ui(allow_edit, |ui| {
                    chip(
                        ui,
                        t,
                        tr!("手动编辑"),
                        matches!(selected, Choice::Manual(_)),
                    )
                })
                .inner;
            if resp
                .on_hover_text(if allow_edit {
                    "Alt + 4"
                } else {
                    tr!("两侧合计不超过 64 KiB 时可手动编辑")
                })
                .clicked()
            {
                manual = true;
            }
            if c.suggested() != *selected && ui.link(tr!("重置")).clicked() {
                choose = Some(c.suggested());
            }
        });
        if let Some(choice) = choose {
            self.select_choice(choice);
        }
        if manual {
            self.edit();
        }
        ui.add_space(2.);
        let choice = &mut self.choices[i];
        if let Choice::Manual(text) = choice {
            ui.label(
                RichText::new(tr!("编辑合并结果"))
                    .font(bold(13.))
                    .color(t.accent),
            );
            let response = ui.add(
                TextEdit::multiline(text)
                    .id_salt(("manual", i))
                    .font(font(15.))
                    .desired_width(f32::INFINITY)
                    .desired_rows(3)
                    .char_limit(MANUAL_LIMIT),
            );
            if std::mem::take(&mut self.focus_manual) {
                response.request_focus();
                response.scroll_to_me(Some(Align::Center));
            }
        } else if *choice != Choice::Undecided {
            let preview = if pages == 1 || *choice == Choice::Combined {
                self.diff
                    .resolved(i, choice, self.newline)
                    .unwrap_or_default()
            } else {
                match choice {
                    Choice::Local => mine,
                    Choice::Disk => incoming,
                    Choice::Both => format!("{mine}\n\n{incoming}"),
                    _ => String::new(),
                }
            };
            let info = if pages > 1 {
                tr!("本页选取内容")
            } else {
                tr!("合并结果")
            };
            ui.label(RichText::new(info).font(bold(13.)).color(t.ok));
            let result = if preview.is_empty() {
                tr!("删除此处内容")
            } else if preview.trim().is_empty() {
                tr!("保留空行")
            } else {
                trailing(&preview).0
            };
            ui.add(
                Label::new(RichText::new(result).font(font(15.)).color(t.ink))
                    .wrap()
                    .selectable(true),
            );
        } else {
            ui.label(
                RichText::new(tr!(
                    "本地和磁盘改在了同一处。可保留任一版本，或自行写出结果。"
                ))
                .font(font(13.))
                .color(t.minor),
            );
        }
    }
}
