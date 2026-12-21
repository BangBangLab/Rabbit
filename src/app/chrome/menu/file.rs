//! Document menus and export choices.
use super::{Cmd, Entry, Menu, OpenMenu, Rabbit};
use crate::app::{
    commands::catalog::*,
    model::{self, Tab},
};
use eframe::egui::Pos2;
use egui_phosphor::regular as ph;
use rabbit_markdown::{convert::Format as Export, storage::Encoding};
use std::path::PathBuf;

pub(super) fn open_as() -> Vec<Entry> {
    Encoding::READ_OPTIONS
        .into_iter()
        .map(|enc| {
            Entry::new(
                ph::FOLDER_OPEN,
                msg!("用 {0} 打开…", tr!(enc.name())),
                "",
                Cmd::OpenAs(enc),
            )
        })
        .collect()
}

pub(super) fn encoding(tab: &Tab) -> Vec<Entry> {
    let mut items = Vec::new();
    if tab.file.is_some() {
        items.extend(Encoding::READ_OPTIONS.into_iter().map(|enc| {
            Entry::new(
                ph::FILE_TEXT,
                msg!("用 {0} 重新打开", tr!(enc.name())),
                "",
                Cmd::ReopenAs(enc),
            )
        }));
    }
    items.extend(Encoding::WRITE_OPTIONS.into_iter().map(|enc| {
        Entry::new(
            ph::FLOPPY_DISK_BACK,
            msg!("另存为 {0}…", tr!(enc.name())),
            "",
            Cmd::SaveAsEncoding(enc),
        )
        .on(enc == tab.encoding)
    }));
    items
}

fn open_documents() -> [Entry; 2] {
    [
        Entry::command(NEW, NEW.title()),
        Entry::command(OPEN, tr!("打开或导入…")),
    ]
}

fn workspace() -> [Entry; 5] {
    [
        Entry::command(PDF_IMPORT, tr!("按页导入 PDF…")),
        Entry::command(REPORTS, tr!("查看转换记录…")),
        Entry::command(FOLDER, tr!("打开文件夹…")),
        Entry::command(QUICK_OPEN, tr!("快速打开")),
        Entry::command(WORKSPACE_SEARCH, tr!("跨文件搜索")),
    ]
}

fn close(active: usize) -> Entry {
    let cmd = Cmd::Close(active);
    Entry::new(ph::X, tr!("关闭文档"), cmd.shortcut(), cmd)
}

pub(super) fn documents(at: Pos2, active: usize) -> Vec<Entry> {
    let mut items = Vec::from(open_documents());
    items.push(Entry::new(
        ph::FILE_TEXT,
        tr!("指定编码打开…"),
        "",
        Cmd::Menu(Menu::OpenAs, at, false),
    ));
    items.extend(workspace());
    items.extend([
        Entry::new(
            ph::CLOCK_COUNTER_CLOCKWISE,
            tr!("最近的文件"),
            "",
            Cmd::Menu(Menu::Recent, at, false),
        ),
        Entry::command(REOPEN_CLOSED, REOPEN_CLOSED.title()),
        Entry::command(COMPARE, tr!("比较磁盘版本…")),
        Entry::command(SAVE, tr!("保存")),
        Entry::command(SAVE_AS, tr!("另存为…")),
        close(active),
    ]);
    items
}

pub(super) fn more(at: Pos2, active: usize, split: bool) -> Vec<Entry> {
    let commands = Cmd::Commands(false);
    let mut items = vec![Entry::new(
        ph::COMMAND,
        tr!("搜索命令"),
        commands.shortcut(),
        commands,
    )];
    items.extend(open_documents());
    items.extend(workspace());
    items.extend([
        Entry::command(SAVE_AS, tr!("另存为…")),
        Entry::new(
            ph::MAGNIFYING_GLASS,
            tr!("查找替换"),
            REPLACE.cmd.shortcut(),
            REPLACE.cmd,
        ),
        Entry::command(GOTO, GOTO.title()),
        Entry::new(
            ph::PLUS_CIRCLE,
            tr!("插入…"),
            "",
            Cmd::Menu(Menu::Insert, at, true),
        ),
        Entry::command(FOCUS, tr!("专注模式")),
        Entry::command(SPLIT, tr!("源码与排版分栏")).on(split),
        Entry::command(FULL, tr!("全屏")),
        Entry::new(ph::GEAR_SIX, tr!("偏好设置"), "", Cmd::Settings),
        Entry::command(HELP, tr!("快捷键")),
        Entry::command(GUIDE, tr!("快速入门")),
        close(active),
    ]);
    items
}

pub(super) fn export(app: &Rabbit, menu: OpenMenu) -> Vec<Entry> {
    let tab = app.tab();
    let e = Entry::new;
    let excerpt = matches!(menu.kind, Menu::Excerpt);
    let action = if excerpt {
        Cmd::ExportExcerpt
    } else {
        Cmd::Export
    };
    let mut items = vec![
        e(
            ph::FILE_DOC,
            tr!("Word 文档"),
            ".docx",
            action(Export::Word),
        ),
        e(
            ph::FILE_PDF,
            tr!("PDF 预览与导出…"),
            ".pdf",
            action(Export::Pdf),
        ),
        e(
            ph::FUNCTION,
            tr!("LaTeX 源文件"),
            ".tex",
            action(Export::Latex),
        ),
        e(
            ph::FILE_HTML,
            tr!("HTML 网页"),
            ".html",
            action(Export::Html),
        ),
    ];
    if excerpt {
        items.push(e(
            ph::FILE_TEXT,
            tr!("Markdown 文档"),
            ".md",
            action(Export::Markdown),
        ));
    } else if let Some((scope, _)) = tab.excerpt() {
        items.push(Entry::new(
            ph::SELECTION,
            msg!("仅导出{0}…", scope),
            "",
            Cmd::Menu(Menu::Excerpt, menu.at, true),
        ));
    }
    if !excerpt {
        let label = if app.batch.running.is_some() {
            tr!("查看转换进度…")
        } else if app.batch.finished {
            tr!("批量转换与结果…")
        } else {
            tr!("批量转换文件…")
        };
        items.push(e(ph::FILE_ZIP, tr!("打包文稿与配图…"), ".zip", Cmd::Bundle));
        items.push(Entry::command(BATCH, label));
        items.push(Entry::command(VOLUMES, app.volumes.menu()));
        if app.reports.available() || app.loading.iter().any(|j| j.pdf.is_some()) {
            items.push(Entry::command(REPORTS, tr!("查看转换记录…")));
        }
    }
    items
}

pub(super) fn recent(paths: &[PathBuf]) -> Vec<Entry> {
    let mut items = paths
        .iter()
        .map(|p| Entry::new(ph::FILE_TEXT, model::file_name(p), "", Cmd::Load(p.clone())))
        .collect::<Vec<_>>();
    if items.is_empty() {
        items.push(Entry::new(OPEN.icon, tr!("打开第一个文档…"), "", OPEN.cmd));
    } else {
        items.push(Entry::command(CLEAR_RECENT, CLEAR_RECENT.title()));
    }
    items
}

pub(super) fn tabs(tabs: &[Tab], active: usize) -> Vec<Entry> {
    let mut items = Vec::from(open_documents());
    items.extend(tabs.iter().enumerate().map(|(i, t)| {
        Entry::new(ph::FILE_TEXT, t.title.clone(), "", Cmd::Switch(i)).on(i == active)
    }));
    items.extend(
        tabs[active]
            .edit
            .syntax
            .headings
            .iter()
            .take(200)
            .map(|h| Entry::new(ph::HASH, h.label().to_string(), "", Cmd::Jump(h.at))),
    );
    items
}
