//! Searchable command and heading navigator. The same actions drive menus,
//! shortcuts and this panel; a result never edits a second shadow document.
use super::{Cmd, Rabbit, theme::*};
use eframe::egui::*;
use egui_phosphor::regular as ph;
use rabbit_markdown::{
    convert::Format as Export,
    edit::{Format, TableAction},
    syntax::code,
};

struct Choice {
    icon: &'static str,
    label: String,
    hint: String,
    cmd: Cmd,
}

pub struct Commands {
    query: String,
    heading: bool,
    language: Option<(u64, u64)>,
    focus: bool,
    selected: usize,
}
impl Commands {
    pub fn new(heading: bool) -> Self {
        Self {
            query: String::new(),
            heading,
            language: None,
            focus: true,
            selected: 0,
        }
    }
    pub fn code(tab: u64, revision: u64) -> Self {
        Self {
            language: Some((tab, revision)),
            ..Self::new(false)
        }
    }
    fn choices(&self, app: &Rabbit) -> Vec<Choice> {
        let mut results = vec![];
        let query = self.query.trim().to_lowercase();
        if let Some((id, revision)) = self.language {
            let current = app.tab().edit.code_language();
            let active = current.as_deref().and_then(code::language);
            for language in code::LANGUAGES {
                let keywords = format!("{} {} {}", language.tag, language.name, language.aliases)
                    .to_lowercase();
                if !query.split_whitespace().all(|word| keywords.contains(word)) {
                    continue;
                }
                let selected = active.is_some_and(|l| l.tag == language.tag);
                let hint = if selected {
                    format!("{}   当前", language.tag)
                } else {
                    language.tag.to_owned()
                };
                results.push(Choice {
                    icon: if selected { ph::CHECK } else { ph::CODE },
                    label: language.name.into(),
                    hint,
                    cmd: Cmd::SetLanguage(id, revision, language.tag.into()),
                });
            }
            let exact = code::language(&query).map(|l| l.tag);
            results.sort_by_key(|item| {
                let Cmd::SetLanguage(_, _, tag) = &item.cmd else {
                    return 4;
                };
                if !query.is_empty() && Some(tag.as_str()) == exact {
                    0
                } else if !query.is_empty() && tag.starts_with(&query) {
                    1
                } else if active.is_some_and(|l| l.tag == tag) {
                    2
                } else {
                    3
                }
            });
            if !query.is_empty() && exact.is_none() && code::valid_tag(&query) {
                results.push(Choice {
                    icon: ph::TAG,
                    label: format!("使用标记 {}", self.query.trim()),
                    hint: "自定义".into(),
                    cmd: Cmd::SetLanguage(id, revision, self.query.trim().into()),
                });
            }
            return results;
        }
        let words = query
            .trim_start_matches('#')
            .split_whitespace()
            .collect::<Vec<_>>();
        let headings = self.heading || query.starts_with('#');
        if !headings {
            let mut add = |icon: &'static str, title: &str, alias: &str, hint: &str, cmd: Cmd| {
                let key = format!("{title} {alias} {hint}").to_lowercase();
                if words.iter().all(|w| key.contains(w)) {
                    results.push(Choice {
                        icon,
                        label: title.to_string(),
                        hint: hint.to_string(),
                        cmd,
                    });
                }
            };
            add(
                ph::LIST_DASHES,
                "跳转到标题",
                "大纲 查找 目录 outline heading",
                "Ctrl + Shift + O",
                Cmd::Commands(true),
            );
            add(ph::FILE_PLUS, "新建文档", "new file", "Ctrl + N", Cmd::New);
            add(
                ph::PLUS_CIRCLE,
                "切换斜杠快速插入",
                "slash / 快捷菜单",
                "",
                Cmd::QuickInsert,
            );
            add(
                ph::FOLDER_OPEN,
                "打开或导入文档",
                "word doc docm docx pdf html latex tex markdown import open 转换 图片识字 扫描 ocr tiff excel 表格 xlsx xls xlsm xlsb ods csv tsv pptx pptm powerpoint 演示文稿 odp odt 电子书 epub",
                "Ctrl + O",
                Cmd::Open,
            );
            add(
                ph::ARROW_COUNTER_CLOCKWISE,
                "重开已关闭文稿",
                "恢复 关闭 撤销 重新打开 最近 reopen closed tab",
                "Ctrl + Shift + T",
                Cmd::ReopenClosed,
            );
            add(
                ph::CLOCK_COUNTER_CLOCKWISE,
                if app.prefs.history.record {
                    "停止记录并清空最近文件"
                } else {
                    "开启最近文件记录"
                },
                "设置 隐私 history recent",
                "",
                Cmd::RecordRecent,
            );
            if app.prefs.history.record {
                add(
                    ph::BOOKMARK_SIMPLE,
                    if app.prefs.history.positions {
                        "关闭并清除阅读位置"
                    } else {
                        "记住阅读位置和分栏"
                    },
                    "设置 光标 续写 分栏 记忆 恢复 resume position",
                    "",
                    Cmd::Positions,
                );
                add(
                    ph::FILES,
                    if app.prefs.history.reopen {
                        "关闭启动时重开文稿"
                    } else {
                        "启动时重开文稿"
                    },
                    "设置 恢复 上次打开 标签 续写 restore session",
                    "",
                    Cmd::ReopenSession,
                );
                add(
                    ph::BROOM,
                    "清空最近记录",
                    "最近文件 清除 阅读位置 clear history",
                    "",
                    Cmd::ClearRecent,
                );
            }
            if app.tab().file.is_some() {
                add(
                    ph::GIT_DIFF,
                    "比较磁盘版本",
                    "合并 外部改动 冲突 对比 差异 compare diff merge",
                    "Ctrl + Alt + D",
                    Cmd::Compare,
                );
            }
            for enc in rabbit_markdown::storage::Encoding::READ_OPTIONS {
                let alias = if enc == rabbit_markdown::storage::Encoding::Gb18030 {
                    "指定编码打开 乱码 encoding gbk gb2312"
                } else {
                    "指定编码打开 乱码 encoding utf16"
                };
                add(
                    ph::FOLDER_OPEN,
                    &format!("指定编码打开文稿 · {}", enc.name()),
                    alias,
                    "",
                    Cmd::OpenAs(enc),
                );
                if app.tab().file.is_some() {
                    add(
                        ph::FILE_TEXT,
                        &format!("用 {} 重新打开", enc.name()),
                        alias,
                        "",
                        Cmd::ReopenAs(enc),
                    );
                }
            }
            for enc in rabbit_markdown::storage::Encoding::WRITE_OPTIONS {
                add(
                    ph::FLOPPY_DISK_BACK,
                    &format!("另存为 {} 编码", enc.name()),
                    "encoding save as 转码",
                    "",
                    Cmd::SaveAsEncoding(enc),
                );
            }
            add(
                ph::FILE_PDF,
                "按页导入 PDF",
                "预览 识别 扫描件 文字层 页码 pdf pages import OCR",
                "Ctrl + Alt + P",
                Cmd::PdfImport,
            );
            add(
                ph::CLOCK_COUNTER_CLOCKWISE,
                "查看转换记录",
                "取消 进度 导入 导出 提示 警告 错误 报告 OCR reports status",
                "",
                Cmd::Reports,
            );
            add(
                ph::FOLDER_OPEN,
                "打开文稿文件夹",
                "workspace folder 目录 工作区",
                "",
                Cmd::Folder,
            );
            add(
                ph::FILES,
                "快速打开文稿",
                "文件名 工作区 文件夹 查找路径 quick open switch",
                "Ctrl + Shift + E",
                Cmd::Workspace(false),
            );
            add(
                ph::MAGNIFYING_GLASS,
                "跨文件搜索正文",
                "搜索目录 查找文件夹 工作区 search in files",
                "Ctrl + Shift + F",
                Cmd::Workspace(true),
            );
            add(ph::FLOPPY_DISK, "保存文档", "save", "Ctrl + S", Cmd::Save);
            add(
                ph::COPY,
                "带格式复制",
                "复制到 Word 邮件 富文本 HTML copy rich formatted",
                "Ctrl + Shift + C",
                Cmd::CopyFormatted,
            );
            add(
                ph::CLIPBOARD,
                "粘贴纯文本",
                "原文 无格式 paste plain text",
                "Ctrl + Shift + V",
                Cmd::PastePlain,
            );
            add(
                ph::CLIPBOARD,
                "切换粘贴时保留网页格式",
                "富文本 HTML rich paste",
                "",
                Cmd::RichPaste,
            );
            use rabbit_markdown::edit::LineCommand;
            add(
                ph::ARROW_UP,
                "上移选中行",
                "move up",
                "Alt + ↑",
                Cmd::Lines(LineCommand::Up),
            );
            add(
                ph::ARROW_DOWN,
                "下移选中行",
                "move down",
                "Alt + ↓",
                Cmd::Lines(LineCommand::Down),
            );
            add(
                ph::ARROW_UP,
                "上移当前章节",
                "大纲 章节顺序 移动段落 move section up",
                "Alt + Shift + ↑",
                Cmd::MoveChapter(false),
            );
            add(
                ph::ARROW_DOWN,
                "下移当前章节",
                "大纲 章节顺序 移动段落 move section down",
                "Alt + Shift + ↓",
                Cmd::MoveChapter(true),
            );
            add(
                ph::ARROW_LEFT,
                "提升章节与子标题级别",
                "大纲 提升标题 promote section",
                "Alt + Shift + ←",
                Cmd::ChapterDepth(false),
            );
            add(
                ph::ARROW_RIGHT,
                "降低章节与子标题级别",
                "大纲 降低标题 demote section",
                "Alt + Shift + →",
                Cmd::ChapterDepth(true),
            );
            add(
                ph::COPY,
                "复制选区或当前行到下方",
                "duplicate line",
                "Ctrl + D",
                Cmd::Lines(LineCommand::Duplicate),
            );
            add(
                ph::SELECTION,
                "选择整行",
                "select line",
                "Ctrl + L",
                Cmd::Lines(LineCommand::Select),
            );
            add(
                ph::BRACKETS_SQUARE,
                "切换自动配对括号与引号",
                "auto pair",
                "",
                Cmd::AutoPairs,
            );
            add(
                ph::FUNCTION,
                "切换公式命令补全",
                "LaTeX 自动提示 分数 数学 math autocomplete",
                "",
                Cmd::MathHelp,
            );
            add(
                ph::FLOPPY_DISK_BACK,
                "另存为 Markdown",
                "另存为 文本 save as",
                "Ctrl + Shift + S",
                Cmd::SaveAs,
            );
            add(
                ph::CODE_SIMPLE,
                if app.tab().view.source {
                    "切换到渲染编辑"
                } else {
                    "切换到 Markdown 源码"
                },
                "编辑 预览 源代码 source edit typora",
                "Ctrl + /",
                Cmd::Source,
            );
            add(
                ph::SIDEBAR_SIMPLE,
                if app.tab().split.is_some() {
                    "退出分栏编辑"
                } else {
                    "源码与排版分栏编辑"
                },
                "左右 双栏 对照 并排 实时预览 同步 split preview source",
                "Ctrl + Shift + /",
                Cmd::Split,
            );
            add(
                ph::FLOW_ARROW,
                "图表模板与预览",
                "mermaid 生成流程图 思维导图 时序图 饼图 模板 diagram",
                "Ctrl + Shift + G",
                Cmd::Gallery(super::gallery::Kind::Diagram),
            );
            add(
                ph::FUNCTION,
                "公式模板与预览",
                "latex 数学 分数 矩阵 根号 公式模板",
                "Ctrl + Shift + I",
                Cmd::Gallery(super::gallery::Kind::Equation),
            );
            add(
                ph::FLOW_ARROW,
                "插入 Mermaid 图表",
                "流程图 时序图 图形 diagram",
                "",
                Cmd::Format(Format::Mermaid),
            );
            add(
                ph::SIGMA,
                "插入独立公式",
                "latex math 数学 公式块",
                "Ctrl + Shift + M",
                Cmd::Format(Format::Math),
            );
            add(
                ph::FUNCTION,
                "插入行内公式",
                "latex inline math 数学",
                "Ctrl + M",
                Cmd::Format(Format::InlineMath),
            );
            add(
                ph::TABLE,
                "插入表格",
                "table",
                "",
                Cmd::Format(Format::Table),
            );
            if app.tab().edit.in_table() {
                for (label, cmd) in [
                    ("上方插入一行", TableAction::Above),
                    ("下方插入一行", TableAction::Below),
                    ("左侧插入一列", TableAction::Left),
                    ("右侧插入一列", TableAction::Right),
                    ("删除当前行", TableAction::DeleteRow),
                    ("删除当前列", TableAction::DeleteColumn),
                ] {
                    add(
                        ph::TABLE,
                        &format!("表格 · {label}"),
                        "table",
                        "",
                        Cmd::Table(cmd),
                    );
                }
            }
            add(
                ph::CODE_BLOCK,
                "插入或取消代码块",
                "code snippet 编程",
                "",
                Cmd::Format(Format::Code),
            );
            add(
                ph::CODE,
                "选择代码语言",
                "代码块 高亮 language syntax rust python js",
                "Ctrl + Shift + L",
                Cmd::Language,
            );
            add(
                ph::LINK,
                "插入链接",
                "link url 网址",
                "Ctrl + K",
                Cmd::Format(Format::Link),
            );
            add(
                ph::IMAGE,
                "插入本地图片",
                "image photo png",
                "",
                Cmd::InsertImage,
            );
            add(
                ph::LIST_DASHES,
                "插入自动目录",
                "目录 大纲 toc contents mulu",
                "[TOC]",
                Cmd::Format(Format::Contents),
            );
            add(
                ph::MINUS,
                "插入分隔线",
                "rule divider",
                "",
                Cmd::Format(Format::Rule),
            );
            add(
                ph::FILES,
                "插入分页符",
                "另起一页 page break pagebreak huanye fenye",
                "Ctrl + Shift + Enter",
                Cmd::Format(Format::PageBreak),
            );
            add(
                ph::TEXT_UNDERLINE,
                "下划线",
                "underline",
                "Ctrl + U",
                Cmd::Format(Format::Underline),
            );
            add(
                ph::FILES,
                "批量转换文件",
                "多文件 导入 导出 进度 batch convert",
                "",
                Cmd::Batch,
            );
            add(
                ph::FILE_ZIP,
                "打包 Markdown 与配图",
                "图片 文件 附件 分享 便携 归档 导出 压缩 zip archive bundle",
                "ZIP",
                Cmd::Bundle,
            );
            add(
                ph::BOOK_OPEN,
                "分卷导出长文",
                "章节 拆分 大文件 按章 转换 split volume",
                "",
                Cmd::Volumes,
            );
            add(
                ph::FILE_DOC,
                "导出 Word 文档",
                "docx 转换 export",
                "DOCX",
                Cmd::Export(Export::Word),
            );
            add(
                ph::FILE_PDF,
                "预览与导出 PDF",
                "纸张 分页 打印 print preview 方向 页边距 横向 转换 export",
                "Ctrl + P",
                Cmd::Export(Export::Pdf),
            );
            add(
                ph::FUNCTION,
                "导出 LaTeX 源文件",
                "tex 论文 转换 export",
                "TEX",
                Cmd::Export(Export::Latex),
            );
            add(
                ph::FILE_HTML,
                "导出 HTML 网页",
                "转为网页 转换 export",
                "HTML",
                Cmd::Export(Export::Html),
            );
            if let Some((scope, _)) = app.tab().excerpt() {
                for (icon, format) in [
                    (ph::FILE_TEXT, Export::Markdown),
                    (ph::FILE_DOC, Export::Word),
                    (ph::FILE_PDF, Export::Pdf),
                    (ph::FUNCTION, Export::Latex),
                    (ph::FILE_HTML, Export::Html),
                ] {
                    add(
                        icon,
                        &format!("仅导出{scope}为 {}", format.label()),
                        "部分 选中 节选 导出 段落 selection export",
                        format.extension(),
                        Cmd::ExportExcerpt(format),
                    );
                }
            }
            add(
                ph::MAGNIFYING_GLASS,
                "查找文档",
                "搜索 find search",
                "Ctrl + F",
                Cmd::Find(false),
            );
            add(
                ph::ARROWS_HORIZONTAL,
                "查找和替换",
                "replace 搜索",
                "Ctrl + H",
                Cmd::Find(true),
            );
            add(
                ph::ARROW_LINE_DOWN,
                "跳转到行",
                "goto line 定位",
                "Ctrl + G",
                Cmd::Goto,
            );
            add(
                ph::ARROW_LEFT,
                "返回上次阅读位置",
                "返回 后退 back",
                "Alt + ←",
                Cmd::History(false),
            );
            add(
                ph::ARROW_RIGHT,
                "前进到下个位置",
                "forward",
                "Alt + →",
                Cmd::History(true),
            );
            add(
                ph::CARET_RIGHT,
                "折叠或展开当前章节",
                "heading collapse fold",
                "Ctrl + Shift + [",
                Cmd::Fold,
            );
            add(
                ph::LIST_DASHES,
                "折叠所有章节",
                "collapse all fold",
                "",
                Cmd::AllSections(true),
            );
            add(
                ph::CARET_DOWN,
                "展开所有章节",
                "expand all unfold",
                "Ctrl + Shift + ]",
                Cmd::AllSections(false),
            );
            add(
                ph::TEXT_B,
                "切换粗体",
                "bold 黑体",
                "Ctrl + B",
                Cmd::Format(Format::Bold),
            );
            add(
                ph::TEXT_ITALIC,
                "切换斜体",
                "italic",
                "Ctrl + I",
                Cmd::Format(Format::Italic),
            );
            add(
                ph::TEXT_STRIKETHROUGH,
                "切换删除线",
                "strike",
                "Ctrl + Shift + D",
                Cmd::Format(Format::Strike),
            );
            add(
                ph::HIGHLIGHTER,
                "高亮选中文字",
                "highlight 标记",
                "",
                Cmd::Format(Format::Highlight),
            );
            add(
                ph::CODE,
                "行内代码",
                "code inline",
                "Ctrl + E",
                Cmd::Format(Format::InlineCode),
            );
            add(
                ph::LIST_CHECKS,
                "任务清单",
                "todo 列表 待办 勾选",
                "",
                Cmd::Format(Format::Task),
            );
            add(
                ph::LIST_NUMBERS,
                "有序列表",
                "numbers 序号 编号",
                "",
                Cmd::Format(Format::Number),
            );
            add(
                ph::LIST_BULLETS,
                "无序列表",
                "list 项目符号",
                "",
                Cmd::Format(Format::Bullet),
            );
            add(
                ph::QUOTES,
                "引用段落",
                "quote 引用块",
                "",
                Cmd::Format(Format::Quote),
            );
            add(
                ph::PARAGRAPH,
                "恢复正文",
                "body 清除标题",
                "",
                Cmd::Format(Format::Heading(0)),
            );
            for i in 1..=6 {
                add(
                    ph::HASH,
                    &format!("设为标题 {i}"),
                    "heading",
                    &format!("Ctrl + {i}"),
                    Cmd::Format(Format::Heading(i)),
                );
            }
            add(
                ph::PALETTE,
                "主题配色",
                "颜色 外观 紫 蓝 绿 杏 茶 红 灰 粉 theme color palette",
                "",
                Cmd::Colors,
            );
            add(
                ph::MOON,
                "切换深浅主题",
                "暗色 夜间 白天 配色 theme dark",
                "",
                Cmd::Dark,
            );
            add(
                ph::CORNERS_OUT,
                "切换专注模式",
                "focus 阅读 隐藏",
                "F8",
                Cmd::Focus,
            );
            add(
                ph::ARROWS_OUT_SIMPLE,
                "切换全屏",
                "fullscreen",
                "F11",
                Cmd::Full,
            );
            add(
                ph::SIDEBAR,
                "切换侧栏",
                "sidebar 隐藏 目录 大纲",
                "Ctrl + \\",
                Cmd::Sidebar,
            );
            add(ph::TEXT_AA, "切换格式工具栏", "toolbar", "", Cmd::Toolbar);
            add(
                ph::SELECTION,
                "选中文字时显示工具条",
                "悬浮 格式 selection toolbar",
                "",
                Cmd::SelectionTools,
            );
            add(
                ph::ARROWS_HORIZONTAL,
                "调整正文宽度",
                "自适应 阅读 宽幅 铺满 文字宽度 留白 边距 wide page width",
                "",
                Cmd::BodyWidth,
            );
            add(
                ph::LIST_NUMBERS,
                "切换源码行号",
                "line numbers",
                "",
                Cmd::LineNumbers,
            );
            add(
                ph::IMAGE,
                if app.prefs.remote_images {
                    "关闭远程图片自动加载"
                } else {
                    "按需加载远程图片"
                },
                "偏好设置 隐私 网络 在线 图像 懒加载 remote images lazy load",
                "",
                Cmd::RemoteImages,
            );
            add(
                ph::FILE_TEXT,
                if app.loads_images() {
                    "暂停此文稿的远程图片"
                } else {
                    "仅此文稿按需加载远程图片"
                },
                "本次 图片 隐私 网络 当前文件 remote images document",
                "",
                Cmd::RemoteDocument,
            );
            add(
                ph::ARROW_CLOCKWISE,
                "刷新图片与公式",
                "reload refresh 清空缓存",
                "F5",
                Cmd::Refresh,
            );
            add(
                ph::MAGNIFYING_GLASS,
                "重置缩放",
                "zoom 还原",
                "Ctrl + 0",
                Cmd::Zoom(0),
            );
            add(
                ph::BOOK_OPEN,
                "打开快速入门",
                "教程 帮助 guide 示例",
                "",
                Cmd::Guide,
            );
            add(
                ph::FILE_TEXT,
                "设置默认 Markdown 编辑器",
                "打开方式 关联文件 default editor md",
                "",
                Cmd::DefaultEditor,
            );
            add(
                ph::ARROW_CIRCLE_UP,
                "检查更新",
                "版本 升级 软件更新 Gitee GitHub release install update upgrade",
                "",
                Cmd::Updates,
            );
            add(
                ph::KEYBOARD,
                "查看键盘快捷键",
                "帮助 help keyboard",
                "F1",
                Cmd::Help,
            );
        }
        if headings || !words.is_empty() {
            for h in &app.tab().edit.syntax.headings {
                if words.is_empty() || {
                    let text = h.title.to_lowercase();
                    words.iter().all(|w| text.contains(w))
                } {
                    results.push(Choice {
                        icon: ph::HASH,
                        label: h.label().to_string(),
                        hint: format!("标题 {}", h.level),
                        cmd: Cmd::Jump(h.at),
                    });
                    if results.len() >= 500 {
                        break;
                    }
                }
            }
        }
        // Keep explicit command names ahead of aliases when templates or
        // related commands share the same search keywords.
        if !headings && !query.is_empty() {
            results.sort_by_key(|item| !item.label.to_lowercase().contains(&query));
        }
        results
    }
    pub fn show(&mut self, app: &Rabbit, t: Palette, ui: &Ui) -> (bool, Option<Cmd>) {
        let area = ui.max_rect();
        let mut command = None;
        let mut close = false;
        let response = Modal::new(Id::unique("command-search"))
            .frame(
                Frame::popup(ui.style())
                    .fill(t.panel)
                    .corner_radius(14)
                    .stroke(Stroke::new(1., t.border))
                    .inner_margin(10),
            )
            .show(ui.ctx(), |ui| {
                ui.set_width((area.width() - 74.).clamp(280., 550.));
                ui.spacing_mut().item_spacing = Vec2::ZERO;
                let (top, _) =
                    ui.allocate_exact_size(vec2(ui.available_width(), 47.), Sense::hover());
                glyph(
                    ui.painter(),
                    pos2(top.left() + 18., top.center().y),
                    if self.language.is_some() {
                        ph::CODE_BLOCK
                    } else if self.heading {
                        ph::LIST_DASHES
                    } else {
                        ph::MAGNIFYING_GLASS
                    },
                    22.,
                    t.accent,
                );
                let exit = bounds(top.right() - 36., top.top() + 7., 32., 32.);
                if icon_button(ui, t, "quit-palette", exit, ph::X, "关闭  Esc", false) {
                    close = true;
                }
                let field = bounds(top.left() + 42., top.top() + 4., top.width() - 84., 40.);
                let response = ui.put(
                    field,
                    TextEdit::singleline(&mut self.query)
                        .id_salt("command-input")
                        .font(font(17.))
                        .frame(Frame::new().inner_margin(Margin::symmetric(3, 8)))
                        .hint_text(if self.language.is_some() {
                            "搜索代码语言，或输入自定义标记"
                        } else if self.heading {
                            "搜索文档标题"
                        } else {
                            "搜索操作，或输入 # 查找标题"
                        })
                        .desired_width(field.width()),
                );
                if self.focus || !response.has_focus() {
                    self.focus = false;
                    response.request_focus();
                }
                ui.painter()
                    .hline(top.x_range(), top.bottom(), Stroke::new(1., t.border));
                ui.add_space(8.);
                let options = self.choices(app);
                let n = options.len();
                let (up, down, enter) = ui.input(|i| {
                    (
                        i.key_pressed(Key::ArrowUp),
                        i.key_pressed(Key::ArrowDown),
                        i.key_pressed(Key::Enter),
                    )
                });
                let reset = response.changed();
                if reset || self.selected >= n {
                    self.selected = 0;
                }
                if n > 0 {
                    if up {
                        self.selected = (self.selected + n - 1) % n;
                    }
                    if down {
                        self.selected = (self.selected + 1) % n;
                    }
                    if enter {
                        command = Some(options[self.selected].cmd.clone());
                    }
                }
                let height = (area.height() - 167.).clamp(99., 352.);
                ScrollArea::vertical()
                    .max_height(height)
                    .min_scrolled_height(height)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        if n == 0 {
                            ui.add_space(28.);
                            ui.vertical_centered(|ui| {
                                ui.label(
                                    RichText::new(if self.language.is_some() {
                                        "试试 Python、Rust 或 js"
                                    } else if self.heading {
                                        "没有匹配的标题"
                                    } else {
                                        "没有找到操作，试试“表格”或“导出”"
                                    })
                                    .color(t.muted),
                                );
                            });
                        }
                        for (i, opt) in options.iter().enumerate() {
                            let (r, resp) = ui.allocate_exact_size(
                                vec2(ui.available_width(), 39.),
                                Sense::click(),
                            );
                            let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
                            let selected = self.selected == i;
                            if selected && (up || down || reset) {
                                ui.scroll_to_rect(r, None);
                            }
                            if !ui.is_rect_visible(r) {
                                continue;
                            }
                            let p = ui.painter();
                            if selected || resp.hovered() {
                                p.rect_filled(r, 7, if selected { t.selected } else { t.hover });
                            }
                            let color = if selected { t.accent } else { t.text };
                            glyph(
                                p,
                                pos2(r.left() + 21., r.center().y),
                                opt.icon,
                                18.,
                                if selected { t.accent } else { t.minor },
                            );
                            short(
                                p,
                                pos2(r.left() + 42., r.center().y),
                                &opt.label,
                                font(14.),
                                color,
                                r.width() - 185.,
                            );
                            p.text(
                                pos2(r.right() - 14., r.center().y),
                                Align2::RIGHT_CENTER,
                                &opt.hint,
                                font(12.),
                                t.muted,
                            );
                            if resp.clicked() {
                                command = Some(opt.cmd.clone());
                            }
                        }
                    });
                ui.add_space(6.);
                let (r, _) =
                    ui.allocate_exact_size(vec2(ui.available_width(), 30.), Sense::hover());
                ui.painter()
                    .hline(r.x_range(), r.top(), Stroke::new(1., t.border));
                label(
                    ui.painter(),
                    pos2(r.left() + 13., r.center().y + 3.),
                    "↑ ↓  选择       Enter  执行       Esc  关闭",
                    font(12.),
                    t.muted,
                );
                ui.painter().text(
                    pos2(r.right() - 13., r.center().y + 3.),
                    Align2::RIGHT_CENTER,
                    format!("{n}{} 项", if n >= 500 { "+" } else { "" }),
                    font(12.),
                    t.muted,
                );
            });
        (
            close || response.should_close() || command.is_some(),
            command,
        )
    }
}
