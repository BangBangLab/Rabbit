//! A single modal owns preference navigation. Existing commands supply all
//! side effects, including privacy changes, reflow and background work.
mod controls;

use super::{Cmd, Dialog, Rabbit, commands::catalog::*, theme::*, width::Width};
use controls::Options;
use eframe::egui::*;
use egui_phosphor::regular as ph;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub(super) enum Page {
    #[default]
    Appearance,
    Editing,
    Documents,
    Images,
    Application,
}

impl Page {
    const ALL: [Self; 5] = [
        Self::Appearance,
        Self::Editing,
        Self::Documents,
        Self::Images,
        Self::Application,
    ];

    fn name(self) -> &'static str {
        match self {
            Self::Appearance => tr!("外观"),
            Self::Editing => tr!("编辑"),
            Self::Documents => tr!("文件与恢复"),
            Self::Images => tr!("图片"),
            Self::Application => tr!("应用与更新"),
        }
    }

    fn icon(self) -> &'static str {
        match self {
            Self::Appearance => ph::PALETTE,
            Self::Editing => ph::PENCIL_SIMPLE,
            Self::Documents => ph::FILES,
            Self::Images => ph::IMAGE,
            Self::Application => ph::GEAR_SIX,
        }
    }

    fn options(self, app: &Rabbit, rows: &mut Options<'_>) {
        let p = &app.prefs;
        match self {
            Self::Appearance => {
                rows.language(p.language);
                rows.link(tr!("主题配色…"), p.color_theme.name(), Cmd::Colors);
                rows.toggle(tr!("深色主题"), p.dark, Cmd::Dark);
                let width = match p.body_width {
                    Width::Percent(n) if n != 100 => format!("{n}%"),
                    value => Width::PRESETS
                        .iter()
                        .find(|(w, _)| *w == value)
                        .map_or("", |(_, name)| tr!(*name))
                        .to_owned(),
                };
                rows.link(tr!("正文宽度…"), &width, Cmd::BodyWidth);
                rows.section(tr!("布局"));
                rows.toggle(tr!("显示侧栏"), p.sidebar, Cmd::Sidebar);
                rows.toggle(tr!("格式工具栏"), p.toolbar, Cmd::Toolbar);
                rows.toggle(tr!("源码行号"), p.line_nums, Cmd::LineNumbers);
            }
            Self::Editing => {
                rows.toggle(tr!("自动配对括号与引号"), p.auto_pairs, Cmd::AutoPairs);
                rows.toggle(tr!("空行输入 / 快速插入"), p.slash, Cmd::QuickInsert);
                rows.toggle(tr!("公式命令补全"), p.math_help, Cmd::MathHelp);
                rows.toggle(
                    SELECTION_TOOLS.title(),
                    p.selection_tools,
                    Cmd::SelectionTools,
                );
                rows.toggle(tr!("粘贴时保留网页格式"), p.rich_paste, Cmd::RichPaste);
            }
            Self::Documents => {
                let h = &p.history;
                rows.toggle(tr!("暂存未保存的修改"), p.recovery, Cmd::Recovery);
                rows.toggle(tr!("启动时显示快速入门"), p.guide, Cmd::StartupGuide);
                rows.section(tr!("最近文件"));
                rows.toggle(tr!("记录最近的文件"), h.record, Cmd::RecordRecent);
                rows.dependent(POSITIONS.title(), h.positions, h.record, Cmd::Positions);
                rows.dependent(
                    REOPEN_SESSION.title(),
                    h.reopen,
                    h.record,
                    Cmd::ReopenSession,
                );
                if h.record {
                    rows.description(tr!(
                        "关闭记录或清空历史会移除最近文件、阅读位置和上次的文稿列表。"
                    ));
                    rows.button(tr!("清空最近记录"), Cmd::ClearRecent, true);
                } else {
                    rows.description(tr!("开启最近文件记录后，才能记住位置和恢复上次的文稿。"));
                }
            }
            Self::Images => {
                rows.toggle(REMOTE_IMAGES.title(), p.remote_images, Cmd::RemoteImages);
                rows.description(tr!("按需加载可见图片时，图片网站会收到网络请求。"));
                rows.section(tr!("当前文稿"));
                let title = if p.remote_images {
                    tr!("暂停此文稿的远程图片")
                } else {
                    tr!("仅在此文稿按需加载")
                };
                rows.toggle(
                    title,
                    app.tab().remote_images.is_some(),
                    Cmd::RemoteDocument,
                );
                rows.description(tr!("关闭文稿后恢复默认设置。"));
                rows.button(REFRESH.title(), Cmd::Refresh, false);
            }
            Self::Application => {
                rows.product(app.logo.id());
                if app.updates.store_managed() {
                    rows.link(tr!("在 Microsoft Store 中检查更新"), "", Cmd::Updates);
                } else {
                    rows.link(
                        tr!("检查更新…"),
                        if app.update_dot() {
                            tr!("有新版本")
                        } else {
                            ""
                        },
                        Cmd::Updates,
                    );
                    rows.toggle(tr!("每天自动检查更新"), p.check_updates, Cmd::AutoUpdates);
                }
                rows.section(tr!("系统"));
                rows.link(tr!("设置默认 Markdown 编辑器…"), "", Cmd::DefaultEditor);
                rows.link(tr!("键盘快捷键"), Cmd::Help.shortcut(), Cmd::Help);
            }
        }
    }
}

impl Rabbit {
    pub(super) fn show_settings(&mut self, ui: &Ui, t: Palette, mut page: Page) {
        let ctx = ui.ctx();
        let size = (ctx.content_rect().size() - vec2(32., 32.))
            .min(vec2(726., 512.))
            .max(vec2(270., 225.));
        let mut chosen = None;
        let mut close = false;
        let response = Modal::new(Id::unique("preferences"))
            .frame(
                Frame::popup(ui.style())
                    .inner_margin(0)
                    .corner_radius(16)
                    .fill(t.panel)
                    .stroke(Stroke::new(1., t.border)),
            )
            .show(ctx, |ui| {
                ui.set_width(size.x);
                ui.set_height(size.y);
                ui.spacing_mut().item_spacing = Vec2::ZERO;
                let (header, _) = ui.allocate_exact_size(vec2(size.x, 58.), Sense::hover());
                let title = ui
                    .painter()
                    .layout_no_wrap(tr!("偏好设置").into(), bold(19.), t.ink);
                let start = header.left() + 42. + title.size().x;
                ui.painter().galley(
                    header.left_center() + vec2(22., -title.size().y * 0.5),
                    title,
                    t.ink,
                );
                if let Some(n) = &self.overlays.toast
                    && n.until > std::time::Instant::now()
                    && start < header.right() - 60.
                {
                    let status = header.with_min_x(start).with_max_x(header.right() - 55.);
                    short(
                        ui.painter(),
                        status.left_center(),
                        &n.text,
                        font(13.),
                        t.minor,
                        status.width(),
                    );
                    ui.interact(
                        status,
                        ui.scope_id().with("settings-notice"),
                        Sense::hover(),
                    )
                    .on_hover_text(&n.text);
                }
                close = icon_button(
                    ui,
                    t,
                    "close-settings",
                    Rect::from_center_size(header.right_center() - vec2(30., 0.), vec2(32., 32.)),
                    ph::X,
                    tr!("关闭  Esc"),
                    false,
                );
                ui.painter()
                    .hline(header.x_range(), header.bottom(), Stroke::new(1., t.border));
                let (body, _) = ui.allocate_exact_size(vec2(size.x, size.y - 58.), Sense::hover());
                let right = controls::navigation(ui, t, body, &mut page, self.update_dot());
                ui.scope_builder(
                    UiBuilder::new().id_salt(("options", page)).max_rect(right),
                    |ui| {
                        ui.set_width(right.width());
                        ScrollArea::vertical()
                            .auto_shrink([false, false])
                            .max_height(right.height())
                            .show(ui, |ui| {
                                let mut rows = Options::new(ui, t);
                                page.options(self, &mut rows);
                                chosen = rows.finish();
                            });
                    },
                );
            });
        if response.should_close() || close {
            return;
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::F1)) {
            chosen = Some(Cmd::Help);
        }
        let stay = !matches!(
            chosen,
            Some(Cmd::Updates | Cmd::DefaultEditor | Cmd::Colors | Cmd::BodyWidth | Cmd::Help)
        );
        if stay {
            self.overlays.dialog = Some(Dialog::Settings(page));
        }
        if let Some(cmd) = chosen {
            self.apply(cmd);
        }
    }
}
