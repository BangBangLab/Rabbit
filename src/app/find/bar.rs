//! The line jump and search modes share controls but have separate actions.
use super::{Find, Matches, Message, Tab, mpsc};
use crate::app::theme::*;
use eframe::egui::*;
use egui_phosphor::regular as ph;

fn field(
    ui: &mut Ui,
    t: Palette,
    id: &'static str,
    r: Rect,
    text: &mut String,
    hint: &'static str,
) -> Response {
    ui.put(
        r,
        TextEdit::singleline(text)
            .id_salt(id)
            .hint_text(hint)
            .font(font(14.))
            .desired_width(r.width())
            .frame(
                Frame::new()
                    .inner_margin(Margin::symmetric(9, 5))
                    .fill(t.code_bg)
                    .corner_radius(6)
                    .stroke(Stroke::new(1., t.border)),
            ),
    )
}
fn button(ui: &Ui, t: Palette, name: &str, r: Rect) -> bool {
    let p = ui.painter();
    let resp = hover(ui, name, r, "");
    p.rect_filled(r, 6, if resp.hovered() { t.selected } else { t.hover });
    p.text(r.center(), Align2::CENTER_CENTER, name, font(13.), t.accent);
    resp.clicked()
}

impl Find {
    fn query_field(&mut self, ui: &mut Ui, t: Palette, row: Rect) -> Response {
        let left = row.left();
        let right = row.right();
        let y = row.top();
        let width = row.width();
        if icon_button(
            ui,
            t,
            "replace-toggle",
            bounds(left, y, 28., 30.),
            if self.replace {
                ph::CARET_DOWN
            } else {
                ph::CARET_RIGHT
            },
            tr!("展开或收起替换"),
            false,
        ) {
            self.replace = !self.replace;
        }
        let field_width = (width - 354.).max(90.);
        let query = field(
            ui,
            t,
            "find",
            bounds(left + 34., y, field_width, 32.),
            &mut self.query,
            if self.options.regex {
                tr!("逐行正则表达式")
            } else {
                tr!("查找文档")
            },
        );
        if self.focus {
            query.request_focus();
            if let Some(mut state) = TextEdit::load_state(ui.ctx(), query.id) {
                state.cursor.set_char_range(Some(text::CCursorRange::two(
                    text::CCursor::new(0),
                    text::CCursor::new(self.query.chars().count()),
                )));
                state.store(ui.ctx(), query.id);
            }
            self.focus = false;
        }
        if icon_button(
            ui,
            t,
            "case",
            bounds(right - 312., y, 32., 30.),
            ph::TEXT_AA,
            tr!("区分大小写"),
            self.options.case_sensitive,
        ) {
            self.options.case_sensitive = !self.options.case_sensitive;
        }
        let p = ui.painter();
        let option = |x: f32, title: &str, tip: &str, active: bool| {
            let r = bounds(right - x, y, 31., 30.);
            let hit = hover(ui, ("search-mode", title), r, tip);
            if active || hit.hovered() {
                p.rect_filled(r, 5, if active { t.selected } else { t.hover });
            }
            let c = if active { t.accent } else { t.minor };
            p.text(r.center(), Align2::CENTER_CENTER, title, mono(14.), c);
            if title == "ab" {
                p.hline(
                    r.left() + 7.0..=r.right() - 7.,
                    r.bottom() - 6.,
                    Stroke::new(1., c),
                );
            }
            hit.clicked()
        };
        if option(277., "ab", tr!("仅匹配完整单词"), self.options.word) {
            self.options.word = !self.options.word;
        }
        if option(
            242.,
            ".*",
            tr!("使用正则表达式（逐行匹配）"),
            self.options.regex,
        ) {
            self.options.regex = !self.options.regex;
        }

        query
    }

    fn replace_row(
        &mut self,
        ui: &mut Ui,
        t: Palette,
        row: Rect,
        tab: &mut Tab,
        sender: &mpsc::Sender<Message>,
    ) {
        let left = row.left();
        let right = row.right();
        let y = row.top();
        let all_label = if self.replacing {
            tr!("取消替换")
        } else {
            tr!("全部替换")
        };
        let single_w = (text_width(ui.painter(), tr!("替换"), font(13.)) + 18.).max(66.);
        let all_w = (text_width(ui.painter(), all_label, font(13.)) + 18.).max(105.);
        let single_x = right - all_w - 8. - single_w;
        let edit = field(
            ui,
            t,
            "replacement",
            bounds(left + 34., y + 41., single_x - left - 43., 32.),
            &mut self.replacement,
            if self.options.regex {
                tr!("替换为   可用 $1、${name}、\\n、\\t")
            } else {
                tr!("替换为")
            },
        );
        if edit.changed() && self.replacing {
            self.cancel();
        }
        let single = button(ui, t, tr!("替换"), bounds(single_x, y + 41., single_w, 31.));
        let all = button(ui, t, all_label, bounds(right - all_w, y + 41., all_w, 31.));
        if self.replacing {
            if all {
                self.cancel();
                self.notice = Some(tr!("已取消替换").into());
            }
        } else if !self.results.ranges.is_empty() && (single || all) {
            if !tab.edit.buf.writable() {
                self.notice = Some(tr!("此文档只读，不能替换。").into());
            } else if all {
                self.replace_all(ui.ctx(), tab, sender);
            } else {
                match self.results.replacements(
                    &tab.edit.buf,
                    self.index..self.index + 1,
                    &self.replacement,
                    tab.edit.newline,
                ) {
                    Ok(values) => {
                        tab.edit
                            .replace(self.results.ranges[self.index].clone(), &values[0]);
                        tab.changed();
                        tab.view.caret_changed();
                        self.results = Matches::default();
                        ui.ctx().request_repaint();
                    }
                    Err(e) => self.notice = Some(crate::app::i18n::error_chain(e)),
                }
            }
        }
    }
    pub fn bar(
        &mut self,
        ui: &mut Ui,
        t: Palette,
        area: Rect,
        tab: &mut Tab,
        sender: &mpsc::Sender<Message>,
    ) -> f32 {
        let h = if self.replace { 90. } else { 48. };
        let bar = bounds(area.left(), area.top(), area.width(), h);
        let mut ui = ui.new_child(UiBuilder::new().max_rect(bar));
        let p = ui.painter().clone();
        p.rect_filled(bar, 0, t.paper);
        p.hline(bar.x_range(), bar.bottom() - 0.5, Stroke::new(1., t.border));
        let width = (bar.width() - 32.).min(740.);
        let left = bar.center().x - width * 0.5;
        let right = left + width;
        let y = bar.top() + 8.;
        let key = ui.input(|i| i.key_pressed(Key::Enter));
        let shift = ui.input(|i| i.modifiers.shift);
        let close = icon_button(
            &ui,
            t,
            "find-close",
            bounds(right - 30., y, 30., 30.),
            ph::X,
            tr!("关闭  Esc"),
            false,
        );
        if self.line {
            label(&p, pos2(left, y + 15.), tr!("跳至行"), font(14.), t.text);
            let hint = tab
                .edit
                .buf
                .line_count()
                .map(|c| format!("1 – {c}"))
                .unwrap_or_else(|| tr!("正在索引").into());
            let indent = text_width(&p, tr!("跳至行"), font(14.)) + 16.;
            let r = field(
                &mut ui,
                t,
                "go-num",
                bounds(left + indent, y, width - indent - 137., 32.),
                &mut self.number,
                tr!("输入行号"),
            );
            if self.focus {
                r.request_focus();
                self.focus = false;
            }
            if button(&ui, t, tr!("跳转"), bounds(right - 127., y, 85., 31.)) || key {
                if let Some(at) = self
                    .number
                    .trim()
                    .parse::<usize>()
                    .ok()
                    .filter(|&n| n > 0)
                    .and_then(|n| tab.edit.buf.goto_line(n))
                {
                    tab.view.navigate(&mut tab.edit, at);
                    self.dismiss();
                } else {
                    self.notice = Some(msg!("请输入有效行号  {0}", hint));
                }
            }
        } else {
            let row = bounds(left, y, width, 32.);
            let query = self.query_field(&mut ui, t, row);
            let resuming = self.resume.is_some();
            self.schedule(ui.ctx(), tab, sender);
            let n = self.results.ranges.len();
            let counter = if self.error.is_some() {
                tr!("查看错误").into()
            } else if self.replacing {
                tr!("正在替换").into()
            } else if self.running.is_some() {
                tr!("查找中").into()
            } else if n == 0 {
                "0 / 0".into()
            } else {
                format!(
                    "{} / {n}{}",
                    self.index + 1,
                    if self.results.capped { "+" } else { "" }
                )
            };
            p.text(
                pos2(right - 159., y + 15.),
                Align2::CENTER_CENTER,
                counter,
                font(if n >= 10000 { 10.5 } else { 12.5 }),
                if self.error.is_some() {
                    t.error
                } else {
                    t.minor
                },
            );
            if let Some(e) = &self.error {
                let r = bounds(right - 209., y, 99., 30.);
                if hover(&ui, "find-error", r, e).clicked() {
                    self.notice = Some(e.clone());
                }
            }
            let up = icon_button(
                &ui,
                t,
                "find-prev",
                bounds(right - 107., y, 32., 30.),
                ph::ARROW_UP,
                tr!("上一个  Shift + Enter"),
                false,
            );
            let down = icon_button(
                &ui,
                t,
                "find-next",
                bounds(right - 72., y, 32., 30.),
                ph::ARROW_DOWN,
                tr!("下一个  Enter"),
                false,
            );
            let key = key || !resuming && ui.input(|i| i.key_pressed(Key::F3));
            if n > 0 && !self.replacing && (up || down || key) {
                self.index = (self.index + if up || key && shift { n - 1 } else { 1 }) % n;
                self.goto(tab);
                query.request_focus();
            }
            if self.replace {
                self.replace_row(&mut ui, t, row, tab, sender);
            }
        }
        if close {
            self.dismiss();
            tab.view.focused = true;
        }
        h
    }
}
