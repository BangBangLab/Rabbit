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
        Entry::new(ph::SCISSORS, tr!("剪切"), Cmd::Cut.shortcut(), Cmd::Cut),
        Entry::new(ph::COPY, tr!("复制"), Cmd::Copy.shortcut(), Cmd::Copy),
        Entry::command(COPY_FORMATTED, COPY_FORMATTED.title()),
        Entry::new(
            ph::CLIPBOARD,
            tr!("粘贴"),
            Cmd::Paste.shortcut(),
            Cmd::Paste,
        ),
        Entry::command(PASTE_PLAIN, PASTE_PLAIN.title()),
        Entry::new(
            ph::SELECTION,
            tr!("全选"),
            Cmd::SelectAll.shortcut(),
            Cmd::SelectAll,
        ),
        Entry::command(BOLD, tr!("粗体")),
        Entry::command(LINK, LINK.title()),
        Entry::command(INLINE_MATH, tr!("行内公式")),
        Entry::new(ph::CODE, tr!("切换源码"), SOURCE.cmd.shortcut(), SOURCE.cmd),
    ];
    if tab.edit.in_table() {
        items.insert(
            0,
            Entry::new(
                ph::TABLE,
                tr!("编辑表格…"),
                "",
                Cmd::Menu(Menu::Table, at, false),
            ),
        );
    }
    if let Some((scope, _)) = tab.excerpt() {
        items.push(Entry::new(
            ph::EXPORT,
            msg!("仅导出{0}…", scope),
            "",
            Cmd::Menu(Menu::Excerpt, at, false),
        ));
    }
    if !tab.view.source && tab.edit.section(tab.edit.sel.head).is_some() {
        items.push(Entry::command(FOLD, tr!("折叠或展开章节")));
    }
    if tab.edit.navigation.fold_count() > 0 {
        items.push(Entry::command(EXPAND_ALL, EXPAND_ALL.title()));
    }
    items
}

pub(super) fn table() -> Vec<Entry> {
    let e = Entry::new;
    vec![
        e(
            ph::ARROW_UP,
            tr!("上方插入行"),
            "Shift + Enter",
            Cmd::Table(TableAction::Above),
        ),
        e(
            ph::ARROW_DOWN,
            tr!("下方插入行"),
            "Enter",
            Cmd::Table(TableAction::Below),
        ),
        e(
            ph::ARROW_LEFT,
            tr!("左侧插入列"),
            "",
            Cmd::Table(TableAction::Left),
        ),
        e(
            ph::ARROW_RIGHT,
            tr!("右侧插入列"),
            "",
            Cmd::Table(TableAction::Right),
        ),
        e(
            ph::TEXT_ALIGN_LEFT,
            tr!("左对齐"),
            "",
            Cmd::Table(TableAction::Align(Alignment::Left)),
        ),
        e(
            ph::TEXT_ALIGN_CENTER,
            tr!("居中"),
            "",
            Cmd::Table(TableAction::Align(Alignment::Center)),
        ),
        e(
            ph::TEXT_ALIGN_RIGHT,
            tr!("右对齐"),
            "",
            Cmd::Table(TableAction::Align(Alignment::Right)),
        ),
        e(
            ph::TRASH,
            tr!("删除当前行"),
            "",
            Cmd::Table(TableAction::DeleteRow),
        ),
        e(
            ph::TRASH,
            tr!("删除当前列"),
            "",
            Cmd::Table(TableAction::DeleteColumn),
        ),
    ]
}

pub(super) fn insert() -> Vec<Entry> {
    vec![
        Entry::command(INSERT_IMAGE, tr!("本地图片")),
        Entry::command(TABLE, tr!("表格")),
        Entry::command(HTML_TABLE, tr!("HTML 合并表格")),
        Entry::command(DIAGRAM, tr!("图表模板")),
        Entry::command(OPENUI_TEMPLATE, tr!("OpenUI 模板")),
        Entry::command(EQUATION, tr!("公式模板")),
        Entry::command(MERMAID, tr!("Mermaid 图表")),
        Entry::command(OPENUI, tr!("OpenUI 界面")),
        Entry::command(INLINE_MATH, tr!("行内公式")),
        Entry::command(MATH, tr!("独立公式")),
        Entry::command(CODE, tr!("代码块")),
        Entry::command(LANGUAGE, tr!("代码语言")),
        Entry::command(LINK, tr!("超链接")),
        Entry::new(CONTENTS.icon, tr!("自动目录"), "[TOC]", CONTENTS.cmd),
        Entry::command(RULE, tr!("分隔线")),
        Entry::command(PAGE_BREAK, tr!("分页符")),
        Entry::command(UNDERLINE, UNDERLINE.title()),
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
                msg!("标题 {0}", i)
            } else {
                tr!("正文").into()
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
