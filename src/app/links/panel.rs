//! Edit an existing link or choose a section without knowing its slug.
use super::super::{Rabbit, model::Tab, theme::*};
use eframe::egui::*;
use egui_phosphor::regular as ph;
use rabbit_markdown::{convert, edit::LinkDraft};
use std::path::PathBuf;

struct Section {
    title: String,
    target: String,
    search: String,
    level: u8,
}

pub(in crate::app) struct Panel {
    id: u64,
    base: PathBuf,
    draft: LinkDraft,
    sections: Vec<Section>,
    selected: Option<usize>,
    focus: bool,
    limited: bool,
}

#[derive(PartialEq)]
enum ResponseKind {
    Cancel,
    Stay,
    Save,
    Remove,
}

fn field(
    ui: &mut Ui,
    t: Palette,
    rect: Rect,
    id: &str,
    label_text: &str,
    value: &mut String,
    placeholder: &str,
) -> Response {
    label(
        ui.painter(),
        rect.left_center(),
        label_text,
        font(14.),
        t.minor,
    );
    let mut r = rect;
    r.min.x += 78.;
    let response = ui.put(
        r,
        TextEdit::singleline(value)
            .id_salt(id)
            .font(font(14.))
            .char_limit(8192)
            .hint_text(placeholder)
            .frame(
                Frame::new()
                    .fill(t.panel)
                    .corner_radius(7)
                    .inner_margin(Margin::symmetric(10, 8)),
            )
            .desired_width(r.width()),
    );
    stroke(
        ui.painter(),
        r,
        7,
        if response.has_focus() {
            t.accent
        } else {
            t.border
        },
    );
    response
}

impl Panel {
    pub(in crate::app) fn new(tab: &Tab) -> Result<Self, &'static str> {
        let draft = tab.edit.link_draft()?;
        let mut budget = 2usize * 1024 * 1024;
        let mut sections = Vec::new();
        for (h, title, id) in tab.edit.syntax.heading_links().take(16_384) {
            let target = format!("#{id}");
            let search = format!("{title} {id}").to_lowercase();
            budget = budget.saturating_sub(title.len() + target.len() + search.len());
            if budget == 0 {
                break;
            }
            sections.push(Section {
                title,
                target,
                search,
                level: h.level,
            });
        }
        Ok(Self {
            id: tab.id,
            base: tab.images.root().to_owned(),
            draft,
            limited: sections.len() < tab.edit.syntax.headings.len() || !tab.edit.indexed_full,
            sections,
            selected: None,
            focus: true,
        })
    }
    fn choose(&mut self, index: usize) {
        let section = &self.sections[index];
        self.draft.url.clone_from(&section.target);
        if self.draft.label.trim().is_empty() {
            self.draft.label.clone_from(&section.title);
        }
        self.selected = None;
    }
    fn validate(&self) -> Result<String, &'static str> {
        let markdown = self.draft.markdown()?;
        let trimmed = self.draft.url.trim();
        let name = trimmed.split('#').next().unwrap_or_default();
        if trimmed == "#"
            || ["https://", "http://", "mailto:"]
                .iter()
                .any(|s| s.eq_ignore_ascii_case(trimmed))
        {
            return Err("请填写完整的地址，或选一个标题。");
        }
        if !convert::safe_link(trimmed) && super::document(&self.base, name).is_none() {
            return Err("可使用网页、邮箱、#标题或相对的笔记路径。");
        }
        Ok(markdown)
    }

    fn show(&mut self, ui: &Ui, t: Palette) -> ResponseKind {
        let mut reply = ResponseKind::Stay;
        let screen = ui.max_rect();
        let existing = self.draft.existing();
        let compact = screen.height() < 530.;
        let response = Modal::new(Id::unique("link-editor"))
            .frame(
                Frame::popup(ui.style())
                    .fill(t.panel)
                    .corner_radius(14)
                    .inner_margin(0)
                    .stroke(Stroke::new(1., t.border)),
            )
            .show(ui.ctx(), |ui| {
                let show_sections = !self.sections.is_empty();
                let header = if compact { 47. } else { 58. };
                let pad = if compact { 16. } else { 24. };
                let bottom = if compact { 56. } else { 67. };
                let fixed = header + bottom + if compact { 137. } else { 163. };
                let extra = if show_sections {
                    (screen.height() - fixed - 34.).clamp(70., 212.)
                } else {
                    0.
                };
                let (r, _) = ui.allocate_exact_size(
                    vec2((screen.width() - 48.).clamp(330., 590.), fixed + extra),
                    Sense::hover(),
                );
                let left = r.left() + pad;
                let right = r.right() - pad;
                let width = right - left;
                let p = ui.painter().clone();
                let cy = r.top() + header / 2.;
                glyph(&p, pos2(left + 10., cy), ph::LINK, 21., t.accent);
                label(
                    &p,
                    pos2(left + 32., cy),
                    if existing {
                        "编辑链接"
                    } else {
                        "插入链接"
                    },
                    bold(17.),
                    t.ink,
                );
                if icon_button(
                    ui,
                    t,
                    "close-link",
                    bounds(right - 25., cy - 15., 30., 30.),
                    ph::X,
                    "取消  Esc",
                    false,
                ) {
                    reply = ResponseKind::Cancel;
                }
                p.hline(r.x_range(), r.top() + header, Stroke::new(1., t.border));
                let y = r.top() + header + if compact { 12. } else { 21. };
                field(
                    ui,
                    t,
                    bounds(left, y, width, 36.),
                    "link-label",
                    "显示文字",
                    &mut self.draft.label,
                    "留空时使用链接地址或标题",
                );
                let y = y + if compact { 45. } else { 50. };
                let target = field(
                    ui,
                    t,
                    bounds(left, y, width, 36.),
                    "link-url",
                    "链接地址",
                    &mut self.draft.url,
                    "粘贴网址、输入相对路径或 #标题",
                );
                let (enter, up, down, remove) = ui.input(|i| {
                    (
                        i.key_pressed(Key::Enter),
                        i.key_pressed(Key::ArrowUp),
                        i.key_pressed(Key::ArrowDown),
                        i.modifiers.alt && i.key_pressed(Key::Delete),
                    )
                });
                if self.focus {
                    self.focus = false;
                    target.request_focus();
                    if let Some(mut state) = TextEdit::load_state(ui.ctx(), target.id) {
                        state.cursor.set_char_range(Some(text::CCursorRange::two(
                            text::CCursor::new(0),
                            text::CCursor::new(self.draft.url.chars().count()),
                        )));
                        state.store(ui.ctx(), target.id);
                    }
                }
                if target.changed() {
                    self.selected = None;
                }
                let query = self
                    .draft
                    .url
                    .trim()
                    .strip_prefix('#')
                    .map(|s| s.trim().to_lowercase());
                let options = self
                    .sections
                    .iter()
                    .enumerate()
                    .filter(|(_, s)| query.as_ref().is_none_or(|q| s.search.contains(q)))
                    .map(|(i, _)| i)
                    .take(500)
                    .collect::<Vec<_>>();
                let count = options.len();
                if count > 0 && (up || down) && target.has_focus() {
                    self.selected =
                        Some(self.selected.map_or(if up { count - 1 } else { 0 }, |i| {
                            if up {
                                (i + count - 1) % count
                            } else {
                                (i + 1) % count
                            }
                        }));
                }
                let mut choice = self
                    .selected
                    .and_then(|i| options.get(i))
                    .copied()
                    .filter(|_| enter);
                if show_sections {
                    let top = r.bottom() - bottom - extra;
                    label(
                        &p,
                        pos2(left, top + 10.),
                        if self.limited {
                            "文档标题 · 部分"
                        } else {
                            "文档标题"
                        },
                        bold(13.),
                        t.minor,
                    );
                    p.text(
                        pos2(right, top + 10.),
                        Align2::RIGHT_CENTER,
                        "↑ ↓  选择      Enter  确认",
                        font(12.),
                        t.muted,
                    );
                    let rect = bounds(left - 6., top + 28., width + 12., extra - 37.);
                    let mut area = ui.new_child(UiBuilder::new().max_rect(rect));
                    area.set_clip_rect(rect);
                    area.spacing_mut().item_spacing = Vec2::ZERO;
                    if options.is_empty() {
                        label(
                            area.painter(),
                            rect.left_top() + vec2(8., 17.),
                            "没有匹配的标题，可以保留自定义锚点。",
                            font(13.),
                            t.muted,
                        );
                    }
                    ScrollArea::vertical()
                        .id_salt("link-headings")
                        .auto_shrink([false, false])
                        .show_rows(&mut area, 33., count, |ui, rows| {
                            let first = rows.start;
                            for i in rows {
                                let index = options[i];
                                let section = &self.sections[index];
                                let (row, response) = ui.allocate_exact_size(
                                    vec2(ui.available_width(), 33.),
                                    Sense::click(),
                                );
                                let response = response.on_hover_cursor(CursorIcon::PointingHand);
                                let current = self
                                    .selected
                                    .map_or_else(|| self.draft.url == section.target, |n| n == i);
                                let p = ui.painter();
                                if current || response.hovered() {
                                    p.rect_filled(
                                        row,
                                        6,
                                        if current { t.selected } else { t.hover },
                                    );
                                }
                                let x = row.left() + 16. + (section.level as f32 - 1.) * 12.;
                                let y = row.center().y;
                                glyph(
                                    p,
                                    pos2(x, y),
                                    ph::HASH,
                                    15.,
                                    if current { t.accent } else { t.muted },
                                );
                                short(
                                    p,
                                    pos2(x + 17., y),
                                    &section.title,
                                    font(14.),
                                    if current { t.accent } else { t.text },
                                    row.right() - x - 43.,
                                );
                                if current || response.hovered() {
                                    glyph(
                                        p,
                                        pos2(row.right() - 17., y),
                                        ph::ARROW_BEND_DOWN_LEFT,
                                        15.,
                                        t.accent,
                                    );
                                }
                                if response.clicked() {
                                    choice = Some(index);
                                }
                            }
                            if up || down || target.changed() {
                                let i = self.selected.unwrap_or(0);
                                if i < count {
                                    ui.scroll_to_rect(
                                        bounds(
                                            ui.min_rect().left(),
                                            ui.min_rect().top() + (i as f32 - first as f32) * 33.,
                                            8.,
                                            33.,
                                        ),
                                        None,
                                    );
                                }
                            }
                        });
                }
                if let Some(index) = choice {
                    self.choose(index);
                }
                let valid = self.validate();
                let (hint, color) = match &valid {
                    Ok(md) => (md.as_str(), t.minor),
                    Err(_) if self.draft.url.is_empty() => {
                        ("例如  https://example.com  或  笔记/计划.md", t.muted)
                    }
                    Err(e) => (*e, t.error),
                };
                short(
                    &p,
                    pos2(left + 78., y + 54.),
                    hint,
                    font(12.5),
                    color,
                    width - 78.,
                );
                let y = r.bottom() - bottom / 2.;
                p.hline(r.x_range(), r.bottom() - bottom, Stroke::new(1., t.border));
                if existing {
                    let b = bounds(left, y - 16., 94., 32.);
                    let resp = hover(ui, "unlink", b, "保留文字，移除链接  Alt + Delete");
                    if resp.hovered() {
                        p.rect_filled(b, 6, t.hover);
                    }
                    glyph(&p, pos2(left + 11., y), ph::LINK_BREAK, 17., t.minor);
                    label(&p, pos2(left + 26., y), "移除链接", font(13.), t.minor);
                    if remove || resp.clicked() {
                        reply = ResponseKind::Remove;
                    }
                }
                if button(
                    ui,
                    t,
                    "link-cancel",
                    bounds(right - 168., y - 17., 70., 34.),
                    "取消",
                    false,
                    true,
                ) {
                    reply = ResponseKind::Cancel;
                }
                if button(
                    ui,
                    t,
                    "link-apply",
                    bounds(right - 88., y - 17., 88., 34.),
                    if existing {
                        "保存修改"
                    } else {
                        "插入链接"
                    },
                    true,
                    valid.is_ok(),
                ) || enter && valid.is_ok()
                {
                    reply = ResponseKind::Save;
                }
            });
        if response.should_close() {
            ResponseKind::Cancel
        } else {
            reply
        }
    }
}

impl Rabbit {
    pub(in crate::app) fn show_link(&mut self, ui: &Ui, t: Palette) {
        if self.dialog.is_some() {
            return;
        }
        let Some(mut state) = self.link.take() else {
            return;
        };
        let reply = state.show(ui, t);
        match reply {
            ResponseKind::Stay => {
                self.link = Some(state);
                return;
            }
            ResponseKind::Cancel => {}
            ResponseKind::Save | ResponseKind::Remove => {
                let tab = self.tab_mut();
                if tab.id != state.id {
                    self.notice("当前文稿已切换，链接未修改。");
                } else {
                    let revision = tab.edit.revision;
                    if let Err(e) = state
                        .draft
                        .apply(&mut tab.edit, reply == ResponseKind::Remove)
                    {
                        self.notice(e);
                    } else {
                        if tab.edit.revision != revision {
                            tab.changed();
                        }
                        tab.view.caret_changed();
                    }
                }
            }
        }
        self.tab_mut().view.focused = true;
        self.ctx.request_repaint();
    }
}
