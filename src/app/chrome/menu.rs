//! Menu models are independent of popup positioning and rendering.
use super::{Cmd, Menu, Rabbit, model};
use crate::app::gallery;
use egui_phosphor::regular as ph;
use rabbit_markdown::{
    convert::Format as Export,
    edit::{Alignment, Format, TableAction},
    storage::Encoding,
    syntax::Prefix,
};
mod popup;

struct Entry {
    name: String,
    icon: &'static str,
    hint: &'static str,
    action: Cmd,
    checked: bool,
}
impl Entry {
    fn new(icon: &'static str, name: impl Into<String>, hint: &'static str, action: Cmd) -> Self {
        Self {
            name: name.into(),
            icon,
            hint,
            action,
            checked: false,
        }
    }
    fn on(mut self, on: bool) -> Self {
        self.checked = on;
        self
    }
}
impl Rabbit {
    fn entries(&self, kind: Menu) -> Vec<Entry> {
        let e = Entry::new;
        let tab = self.tab();
        match kind {
            Menu::OpenAs => Encoding::READ_OPTIONS
                .into_iter()
                .map(|enc| {
                    Entry::new(
                        ph::FOLDER_OPEN,
                        format!("用 {} 打开…", enc.name()),
                        "",
                        Cmd::OpenAs(enc),
                    )
                })
                .collect(),
            Menu::Encoding => {
                let mut items = Vec::new();
                if tab.file.is_some() {
                    items.extend(Encoding::READ_OPTIONS.into_iter().map(|enc| {
                        Entry::new(
                            ph::FILE_TEXT,
                            format!("用 {} 重新打开", enc.name()),
                            "",
                            Cmd::ReopenAs(enc),
                        )
                    }));
                }
                items.extend(Encoding::WRITE_OPTIONS.into_iter().map(|enc| {
                    Entry::new(
                        ph::FLOPPY_DISK_BACK,
                        format!("另存为 {}…", enc.name()),
                        "",
                        Cmd::SaveAsEncoding(enc),
                    )
                    .on(enc == tab.encoding)
                }));
                items
            }
            Menu::File => vec![
                e(ph::FILE_PLUS, "新建文档", "Ctrl + N", Cmd::New),
                e(ph::FOLDER_OPEN, "打开或导入…", "Ctrl + O", Cmd::Open),
                e(
                    ph::FILE_TEXT,
                    "指定编码打开…",
                    "",
                    Cmd::Menu(Menu::OpenAs, self.menu.unwrap().at, false),
                ),
                e(
                    ph::FILE_PDF,
                    "按页导入 PDF…",
                    "Ctrl + Alt + P",
                    Cmd::PdfImport,
                ),
                e(
                    ph::CLOCK_COUNTER_CLOCKWISE,
                    "查看转换记录…",
                    "",
                    Cmd::Reports,
                ),
                e(ph::FOLDER_OPEN, "打开文件夹…", "", Cmd::Folder),
                e(
                    ph::FILES,
                    "快速打开",
                    "Ctrl + Shift + E",
                    Cmd::Workspace(false),
                ),
                e(
                    ph::MAGNIFYING_GLASS,
                    "跨文件搜索",
                    "Ctrl + Shift + F",
                    Cmd::Workspace(true),
                ),
                e(
                    ph::CLOCK_COUNTER_CLOCKWISE,
                    "最近的文件",
                    "",
                    Cmd::Menu(Menu::Recent, self.menu.unwrap().at, false),
                ),
                e(
                    ph::ARROW_COUNTER_CLOCKWISE,
                    "重开已关闭文稿",
                    "Ctrl + Shift + T",
                    Cmd::ReopenClosed,
                ),
                e(
                    ph::GIT_DIFF,
                    "比较磁盘版本…",
                    "Ctrl + Alt + D",
                    Cmd::Compare,
                ),
                e(ph::FLOPPY_DISK, "保存", "Ctrl + S", Cmd::Save),
                e(
                    ph::FLOPPY_DISK_BACK,
                    "另存为…",
                    "Ctrl + Shift + S",
                    Cmd::SaveAs,
                ),
                e(ph::X, "关闭文档", "Ctrl + W", Cmd::Close(self.active)),
            ],
            Menu::More => vec![
                e(
                    ph::COMMAND,
                    "搜索命令",
                    "Ctrl + Shift + P",
                    Cmd::Commands(false),
                ),
                e(ph::FILE_PLUS, "新建文档", "Ctrl + N", Cmd::New),
                e(ph::FOLDER_OPEN, "打开或导入…", "Ctrl + O", Cmd::Open),
                e(
                    ph::FILE_PDF,
                    "按页导入 PDF…",
                    "Ctrl + Alt + P",
                    Cmd::PdfImport,
                ),
                e(
                    ph::CLOCK_COUNTER_CLOCKWISE,
                    "查看转换记录…",
                    "",
                    Cmd::Reports,
                ),
                e(ph::FOLDER_OPEN, "打开文件夹…", "", Cmd::Folder),
                e(
                    ph::FILES,
                    "快速打开",
                    "Ctrl + Shift + E",
                    Cmd::Workspace(false),
                ),
                e(
                    ph::MAGNIFYING_GLASS,
                    "跨文件搜索",
                    "Ctrl + Shift + F",
                    Cmd::Workspace(true),
                ),
                e(
                    ph::FLOPPY_DISK_BACK,
                    "另存为…",
                    "Ctrl + Shift + S",
                    Cmd::SaveAs,
                ),
                e(
                    ph::MAGNIFYING_GLASS,
                    "查找替换",
                    "Ctrl + H",
                    Cmd::Find(true),
                ),
                e(ph::ARROW_LINE_DOWN, "跳转到行", "Ctrl + G", Cmd::Goto),
                e(
                    ph::PLUS_CIRCLE,
                    "插入…",
                    "",
                    Cmd::Menu(Menu::Insert, self.menu.unwrap().at, true),
                ),
                e(ph::CORNERS_OUT, "专注模式", "F8", Cmd::Focus),
                e(
                    ph::SIDEBAR_SIMPLE,
                    "源码与排版分栏",
                    "Ctrl + Shift + /",
                    Cmd::Split,
                )
                .on(tab.split.is_some()),
                e(ph::ARROWS_OUT_SIMPLE, "全屏", "F11", Cmd::Full),
                e(
                    ph::GEAR_SIX,
                    "偏好设置",
                    "",
                    Cmd::Menu(Menu::Settings, self.menu.unwrap().at, true),
                ),
                e(ph::KEYBOARD, "快捷键", "F1", Cmd::Help),
                e(ph::BOOK_OPEN, "快速入门", "", Cmd::Guide),
                e(ph::X, "关闭文档", "Ctrl + W", Cmd::Close(self.active)),
            ],
            Menu::Export | Menu::Excerpt => {
                let excerpt = matches!(kind, Menu::Excerpt);
                let action = if excerpt {
                    Cmd::ExportExcerpt
                } else {
                    Cmd::Export
                };
                let mut items = vec![
                    e(ph::FILE_DOC, "Word 文档", ".docx", action(Export::Word)),
                    e(ph::FILE_PDF, "PDF 预览与导出…", ".pdf", action(Export::Pdf)),
                    e(ph::FUNCTION, "LaTeX 源文件", ".tex", action(Export::Latex)),
                    e(ph::FILE_HTML, "HTML 网页", ".html", action(Export::Html)),
                ];
                if excerpt {
                    items.push(e(
                        ph::FILE_TEXT,
                        "Markdown 文档",
                        ".md",
                        action(Export::Markdown),
                    ));
                } else if let Some((scope, _)) = tab.excerpt() {
                    items.push(Entry::new(
                        ph::SELECTION,
                        format!("仅导出{scope}…"),
                        "",
                        Cmd::Menu(Menu::Excerpt, self.menu.unwrap().at, true),
                    ));
                }
                if !excerpt {
                    let label = if self.batch.running.is_some() {
                        "查看转换进度…"
                    } else if self.batch.finished {
                        "批量转换与结果…"
                    } else {
                        "批量转换文件…"
                    };
                    items.push(e(ph::FILE_ZIP, "打包文稿与配图…", ".zip", Cmd::Bundle));
                    items.push(e(ph::FILES, label, "", Cmd::Batch));
                    items.push(e(ph::BOOK_OPEN, self.volumes.menu(), "", Cmd::Volumes));
                    if self.reports.available() || self.loading.iter().any(|j| j.pdf.is_some()) {
                        items.push(e(
                            ph::CLOCK_COUNTER_CLOCKWISE,
                            "查看转换记录…",
                            "",
                            Cmd::Reports,
                        ));
                    }
                }
                items
            }
            Menu::Settings => vec![
                e(
                    ph::ARROW_CIRCLE_UP,
                    "检查更新…",
                    concat!("v", env!("CARGO_PKG_VERSION")),
                    Cmd::Updates,
                ),
                e(ph::ARROWS_HORIZONTAL, "正文宽度…", "", Cmd::BodyWidth),
                e(ph::IMAGE, "按需加载远程图片", "", Cmd::RemoteImages)
                    .on(self.prefs.remote_images),
                e(
                    ph::FILE_TEXT,
                    if self.prefs.remote_images {
                        "暂停此文稿的远程图片"
                    } else {
                        "仅在此文稿按需加载"
                    },
                    "",
                    Cmd::RemoteDocument,
                )
                .on(tab.remote_images.is_some()),
                e(
                    ph::PALETTE,
                    "主题配色…",
                    self.prefs.color_theme.name(),
                    Cmd::Colors,
                ),
                e(ph::MOON, "深色主题", "", Cmd::Dark).on(self.prefs.dark),
                e(ph::SIDEBAR, "显示侧栏", "", Cmd::Sidebar).on(self.prefs.sidebar),
                e(ph::TEXT_AA, "格式工具栏", "", Cmd::Toolbar).on(self.prefs.toolbar),
                e(
                    ph::SELECTION,
                    "选中文字时显示工具条",
                    "",
                    Cmd::SelectionTools,
                )
                .on(self.prefs.selection_tools),
                e(ph::LIST_NUMBERS, "源码行号", "", Cmd::LineNumbers).on(self.prefs.line_nums),
                e(
                    ph::BRACKETS_SQUARE,
                    "自动配对括号与引号",
                    "",
                    Cmd::AutoPairs,
                )
                .on(self.prefs.auto_pairs),
                e(ph::PLUS_CIRCLE, "空行输入 / 快速插入", "", Cmd::QuickInsert)
                    .on(self.prefs.slash),
                e(ph::FUNCTION, "公式命令补全", "", Cmd::MathHelp).on(self.prefs.math_help),
                e(ph::CLIPBOARD, "粘贴时保留网页格式", "", Cmd::RichPaste)
                    .on(self.prefs.rich_paste),
                e(ph::FLOPPY_DISK, "暂存未保存的修改", "", Cmd::Recovery).on(self.prefs.recovery),
                e(
                    ph::CLOCK_COUNTER_CLOCKWISE,
                    "记录最近的文件",
                    "",
                    Cmd::RecordRecent,
                )
                .on(self.prefs.history.record),
                e(
                    ph::BOOKMARK_SIMPLE,
                    "记住阅读位置和分栏",
                    "",
                    Cmd::Positions,
                )
                .on(self.prefs.history.record && self.prefs.history.positions),
                e(ph::FILES, "启动时重开文稿", "", Cmd::ReopenSession).on(self
                    .prefs
                    .history
                    .record
                    && self.prefs.history.reopen),
                e(ph::BOOK_OPEN, "启动时显示快速入门", "", Cmd::StartupGuide).on(self.prefs.guide),
                e(
                    ph::FILE_TEXT,
                    "设置默认 Markdown 编辑器…",
                    "",
                    Cmd::DefaultEditor,
                ),
                e(ph::ARROW_CLOCKWISE, "刷新图片与公式", "F5", Cmd::Refresh),
            ],
            Menu::Context => {
                let mut items = vec![
                    e(ph::SCISSORS, "剪切", "Ctrl + X", Cmd::Cut),
                    e(ph::COPY, "复制", "Ctrl + C", Cmd::Copy),
                    e(
                        ph::COPY,
                        "带格式复制",
                        "Ctrl + Shift + C",
                        Cmd::CopyFormatted,
                    ),
                    e(ph::CLIPBOARD, "粘贴", "Ctrl + V", Cmd::Paste),
                    e(
                        ph::CLIPBOARD,
                        "粘贴纯文本",
                        "Ctrl + Shift + V",
                        Cmd::PastePlain,
                    ),
                    e(ph::SELECTION, "全选", "Ctrl + A", Cmd::SelectAll),
                    e(ph::TEXT_B, "粗体", "Ctrl + B", Cmd::Format(Format::Bold)),
                    e(ph::LINK, "插入链接", "Ctrl + K", Cmd::Format(Format::Link)),
                    e(
                        ph::FUNCTION,
                        "行内公式",
                        "Ctrl + M",
                        Cmd::Format(Format::InlineMath),
                    ),
                    e(ph::CODE, "切换源码", "Ctrl + /", Cmd::Source),
                ];
                if tab.edit.in_table() {
                    items.insert(
                        0,
                        e(
                            ph::TABLE,
                            "编辑表格…",
                            "",
                            Cmd::Menu(Menu::Table, self.menu.unwrap().at, false),
                        ),
                    );
                }
                if let Some((scope, _)) = tab.excerpt() {
                    items.push(Entry::new(
                        ph::EXPORT,
                        format!("仅导出{scope}…"),
                        "",
                        Cmd::Menu(Menu::Excerpt, self.menu.unwrap().at, false),
                    ));
                }
                if !tab.view.source && tab.edit.section(tab.edit.sel.head).is_some() {
                    items.push(e(
                        ph::CARET_RIGHT,
                        "折叠或展开章节",
                        "Ctrl + Shift + [",
                        Cmd::Fold,
                    ));
                }
                if tab.edit.navigation.fold_count() > 0 {
                    items.push(e(
                        ph::CARET_DOWN,
                        "展开所有章节",
                        "Ctrl + Shift + ]",
                        Cmd::AllSections(false),
                    ));
                }
                items
            }
            Menu::Table => vec![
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
            ],
            Menu::Insert => vec![
                e(ph::IMAGE, "本地图片", "", Cmd::InsertImage),
                e(ph::TABLE, "表格", "", Cmd::Format(Format::Table)),
                e(
                    ph::FLOW_ARROW,
                    "图表模板",
                    "Ctrl + Shift + G",
                    Cmd::Gallery(gallery::Kind::Diagram),
                ),
                e(
                    ph::FUNCTION,
                    "公式模板",
                    "Ctrl + Shift + I",
                    Cmd::Gallery(gallery::Kind::Equation),
                ),
                e(
                    ph::FLOW_ARROW,
                    "Mermaid 图表",
                    "",
                    Cmd::Format(Format::Mermaid),
                ),
                e(
                    ph::FUNCTION,
                    "行内公式",
                    "Ctrl + M",
                    Cmd::Format(Format::InlineMath),
                ),
                e(
                    ph::SIGMA,
                    "独立公式",
                    "Ctrl + Shift + M",
                    Cmd::Format(Format::Math),
                ),
                e(ph::CODE_BLOCK, "代码块", "", Cmd::Format(Format::Code)),
                e(ph::CODE, "代码语言", "Ctrl + Shift + L", Cmd::Language),
                e(ph::LINK, "超链接", "Ctrl + K", Cmd::Format(Format::Link)),
                e(
                    ph::LIST_DASHES,
                    "自动目录",
                    "[TOC]",
                    Cmd::Format(Format::Contents),
                ),
                e(ph::MINUS, "分隔线", "", Cmd::Format(Format::Rule)),
                e(
                    ph::FILES,
                    "分页符",
                    "Ctrl + Shift + Enter",
                    Cmd::Format(Format::PageBreak),
                ),
                e(
                    ph::TEXT_UNDERLINE,
                    "下划线",
                    "Ctrl + U",
                    Cmd::Format(Format::Underline),
                ),
            ],
            Menu::Heading => {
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
            Menu::BodyWidth | Menu::Colors => Vec::new(), // custom panels
            Menu::Zoom => [75, 90, 100, 110, 125, 150, 175, 200]
                .into_iter()
                .map(|n| {
                    Entry::new(ph::MAGNIFYING_GLASS, format!("{n}%"), "", Cmd::Scale(n))
                        .on(self.prefs.zoom == n)
                })
                .collect(),
            Menu::Recent => {
                let mut items = self
                    .prefs
                    .recent
                    .iter()
                    .map(|p| {
                        Entry::new(ph::FILE_TEXT, model::file_name(p), "", Cmd::Load(p.clone()))
                    })
                    .collect::<Vec<_>>();
                if !items.is_empty() {
                    items.push(e(ph::BROOM, "清空最近记录", "", Cmd::ClearRecent));
                } else {
                    items.push(e(ph::FOLDER_OPEN, "打开第一个文档…", "", Cmd::Open));
                }
                items
            }
            Menu::Tabs => {
                let mut items = vec![
                    e(ph::FILE_PLUS, "新建文档", "Ctrl + N", Cmd::New),
                    e(ph::FOLDER_OPEN, "打开或导入…", "Ctrl + O", Cmd::Open),
                ];
                items.extend(self.tabs.iter().enumerate().map(|(i, t)| {
                    Entry::new(ph::FILE_TEXT, t.title.clone(), "", Cmd::Switch(i))
                        .on(i == self.active)
                }));
                items.extend(
                    tab.edit
                        .syntax
                        .headings
                        .iter()
                        .take(200)
                        .map(|h| Entry::new(ph::HASH, h.label().to_string(), "", Cmd::Jump(h.at))),
                );
                items
            }
        }
    }
}

fn syntax_level(line: &str) -> u8 {
    if let Prefix::Heading(n) = rabbit_markdown::syntax::lead(line).kind {
        n
    } else {
        0
    }
}
