//! Preferences reflect stored defaults and overrides for the active document.
use super::{Cmd, Entry};
use crate::app::{Preferences, commands::catalog::*, model::Tab};
use egui_phosphor::regular as ph;

pub(super) fn preferences(prefs: &Preferences, tab: &Tab) -> Vec<Entry> {
    let history = &prefs.history;
    vec![
        Entry::new(
            UPDATES.icon,
            "检查更新…",
            concat!("v", env!("CARGO_PKG_VERSION")),
            UPDATES.cmd,
        ),
        Entry::command(BODY_WIDTH, "正文宽度…"),
        Entry::command(REMOTE_IMAGES, REMOTE_IMAGES.title).on(prefs.remote_images),
        Entry::command(
            REMOTE_DOCUMENT,
            if prefs.remote_images {
                "暂停此文稿的远程图片"
            } else {
                "仅在此文稿按需加载"
            },
        )
        .on(tab.remote_images.is_some()),
        Entry::new(
            COLORS.icon,
            "主题配色…",
            prefs.color_theme.name(),
            COLORS.cmd,
        ),
        Entry::command(DARK, "深色主题").on(prefs.dark),
        Entry::new(SIDEBAR.icon, "显示侧栏", "", SIDEBAR.cmd).on(prefs.sidebar),
        Entry::command(TOOLBAR, "格式工具栏").on(prefs.toolbar),
        Entry::command(SELECTION_TOOLS, SELECTION_TOOLS.title).on(prefs.selection_tools),
        Entry::command(LINE_NUMBERS, "源码行号").on(prefs.line_nums),
        Entry::command(AUTO_PAIRS, "自动配对括号与引号").on(prefs.auto_pairs),
        Entry::command(QUICK_INSERT, "空行输入 / 快速插入").on(prefs.slash),
        Entry::command(MATH_HELP, "公式命令补全").on(prefs.math_help),
        Entry::command(RICH_PASTE, "粘贴时保留网页格式").on(prefs.rich_paste),
        Entry::new(ph::FLOPPY_DISK, "暂存未保存的修改", "", Cmd::Recovery).on(prefs.recovery),
        Entry::command(RECORD_RECENT, "记录最近的文件").on(history.record),
        Entry::command(POSITIONS, POSITIONS.title).on(history.record && history.positions),
        Entry::command(REOPEN_SESSION, REOPEN_SESSION.title).on(history.record && history.reopen),
        Entry::new(ph::BOOK_OPEN, "启动时显示快速入门", "", Cmd::StartupGuide).on(prefs.guide),
        Entry::command(DEFAULT_EDITOR, "设置默认 Markdown 编辑器…"),
        Entry::command(REFRESH, REFRESH.title),
    ]
}

pub(super) fn zoom(current: u16) -> Vec<Entry> {
    [75, 90, 100, 110, 125, 150, 175, 200]
        .into_iter()
        .map(|n| {
            Entry::new(ph::MAGNIFYING_GLASS, format!("{n}%"), "", Cmd::Scale(n)).on(current == n)
        })
        .collect()
}
