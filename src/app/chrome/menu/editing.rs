//! Selection-dependent editing menus and formatting tools.
use super::{Cmd, Entry, Menu};
use crate::app::{commands::catalog::*, model::Tab};
use eframe::egui::Pos2;
use egui_phosphor::regular as ph;
use rabbit_markdown::{
    edit::{Alignment, Format, TableAction},
    syntax::Prefix,
};

pub(super) fn context(tab: &Tab, at: Pos2) -> Vec<Entry> {
    let mut items = vec![
        Entry::new(ph::SCISSORS, "剪切", Cmd::Cut.shortcut(), Cmd::Cut),
        Entry::new(ph::COPY, "复制", Cmd::Copy.shortcut(), Cmd::Copy),
        Entry::command(COPY_FORMATTED, COPY_FORMATTED.title),
        Entry::new(ph::CLIPBOARD, "粘贴", Cmd::Paste.shortcut(), Cmd::Paste),
        Entry::command(PASTE_PLAIN, PASTE_PLAIN.title),
        Entry::new(
            ph::SELECTION,
            "全选",
            Cmd::SelectAll.shortcut(),
            Cmd::SelectAll,
        ),
        Entry::command(BOLD, "粗体"),
        Entry::command(LINK, LINK.title),
        Entry::command(INLINE_MATH, "行内公式"),
        Entry::new(ph::CODE, "切换源码", SOURCE.cmd.shortcut(), SOURCE.cmd),
    ];
    if tab.edit.in_table() {
        items.insert(
            0,
            Entry::new(
                ph::TABLE,
                "编辑表格…",
                "",
                Cmd::Menu(Menu::Table, at, false),
            ),
        );
    }
    if let Some((scope, _)) = tab.excerpt() {
        items.push(Entry::new(
            ph::EXPORT,
            format!("仅导出{scope}…"),
            "",
            Cmd::Menu(Menu::Excerpt, at, false),
        ));
    }
    if !tab.view.source && tab.edit.section(tab.edit.sel.head).is_some() {
        items.push(Entry::command(FOLD, "折叠或展开章节"));
    }
    if tab.edit.navigation.fold_count() > 0 {
        items.push(Entry::command(EXPAND_ALL, EXPAND_ALL.title));
    }
    items
}

pub(super) fn table() -> Vec<Entry> {
    let e = Entry::new;
    vec![
        e(
            ph::ARROW_UP,
            "上方插入行",
            "Shift + Enter",
            Cmd::Table(TableAction::Above),
        ),
        e(
            ph::ARROW_DOWN,
            "下方插入行",
            "Enter",
            Cmd::Table(TableAction::Below),
        ),
        e(
            ph::ARROW_LEFT,
            "左侧插入列",
            "",
            Cmd::Table(TableAction::Left),
        ),
        e(
            ph::ARROW_RIGHT,
            "右侧插入列",
            "",
            Cmd::Table(TableAction::Right),
        ),
        e(
            ph::TEXT_ALIGN_LEFT,
            "左对齐",
            "",
            Cmd::Table(TableAction::Align(Alignment::Left)),
        ),
        e(
            ph::TEXT_ALIGN_CENTER,
            "居中",
            "",
            Cmd::Table(TableAction::Align(Alignment::Center)),
        ),
        e(
            ph::TEXT_ALIGN_RIGHT,
            "右对齐",
            "",
            Cmd::Table(TableAction::Align(Alignment::Right)),
        ),
        e(
            ph::TRASH,
            "删除当前行",
            "",
            Cmd::Table(TableAction::DeleteRow),
        ),
        e(
            ph::TRASH,
            "删除当前列",
            "",
            Cmd::Table(TableAction::DeleteColumn),
        ),
    ]
}

pub(super) fn insert() -> Vec<Entry> {
    vec![
        Entry::command(INSERT_IMAGE, "本地图片"),
        Entry::command(TABLE, "表格"),
        Entry::command(DIAGRAM, "图表模板"),
        Entry::command(EQUATION, "公式模板"),
        Entry::command(MERMAID, "Mermaid 图表"),
        Entry::command(INLINE_MATH, "行内公式"),
        Entry::command(MATH, "独立公式"),
        Entry::command(CODE, "代码块"),
        Entry::command(LANGUAGE, "代码语言"),
        Entry::command(LINK, "超链接"),
        Entry::new(CONTENTS.icon, "自动目录", "[TOC]", CONTENTS.cmd),
        Entry::command(RULE, "分隔线"),
        Entry::command(PAGE_BREAK, "分页符"),
        Entry::command(UNDERLINE, UNDERLINE.title),
    ]
}

pub(super) fn headings(tab: &Tab) -> Vec<Entry> {
    let current = syntax_level(&tab.edit.current().text);
    [
        ph::PARAGRAPH,
        ph::TEXT_H_ONE,
        ph::TEXT_H_TWO,
        ph::TEXT_H_THREE,
        ph::TEXT_H_FOUR,
        ph::TEXT_H_FIVE,
        ph::TEXT_H_SIX,
    ]
    .into_iter()
    .enumerate()
    .map(|(i, icon)| {
        Entry::new(
            icon,
            if i > 0 {
                format!("标题 {i}")
            } else {
                "正文".into()
            },
            "",
            Cmd::Format(Format::Heading(i as u8)),
        )
        .on(current == i as u8)
    })
    .collect()
}

fn syntax_level(line: &str) -> u8 {
    if let Prefix::Heading(n) = rabbit_markdown::syntax::lead(line).kind {
        n
    } else {
        0
    }
}
