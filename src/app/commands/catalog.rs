//! Command metadata in palette order. Menus and toolbars can use shorter labels.
use crate::app::{Cmd, gallery::Kind};
use egui_phosphor::regular as ph;
use rabbit_markdown::{
    convert::Format as Export,
    edit::{Format, LineCommand},
};

pub struct Definition {
    pub cmd: Cmd,
    pub icon: &'static str,
    title: &'static str,
    pub aliases: &'static str,
}

impl Definition {
    pub fn title(&self) -> &'static str {
        tr!(self.title)
    }
}

const fn command(
    cmd: Cmd,
    icon: &'static str,
    title: &'static str,
    aliases: &'static str,
) -> Definition {
    Definition {
        cmd,
        icon,
        title,
        aliases,
    }
}

pub const HEADINGS: Definition = command(
    Cmd::Commands(true),
    ph::LIST_DASHES,
    "跳转到标题",
    "大纲 查找 目录 outline heading",
);
pub const NEW: Definition = command(Cmd::New, ph::FILE_PLUS, "新建文档", "new file");
pub const QUICK_INSERT: Definition = command(
    Cmd::QuickInsert,
    ph::PLUS_CIRCLE,
    "切换斜杠快速插入",
    "slash / 快捷菜单",
);
pub const OPEN: Definition = command(
    Cmd::Open,
    ph::FOLDER_OPEN,
    "打开或导入文档",
    "word doc docm docx pdf html latex tex markdown import open 转换 图片识字 扫描 ocr tiff excel 表格 xlsx xls xlsm xlsb ods csv tsv pptx pptm powerpoint 演示文稿 odp odt 电子书 epub",
);
pub const REOPEN_CLOSED: Definition = command(
    Cmd::ReopenClosed,
    ph::ARROW_COUNTER_CLOCKWISE,
    "重开已关闭文稿",
    "恢复 关闭 撤销 重新打开 最近 reopen closed tab",
);
pub const RECORD_RECENT: Definition = command(
    Cmd::RecordRecent,
    ph::CLOCK_COUNTER_CLOCKWISE,
    "开启最近文件记录",
    "设置 隐私 history recent",
);
pub const POSITIONS: Definition = command(
    Cmd::Positions,
    ph::BOOKMARK_SIMPLE,
    "记住阅读位置和分栏",
    "设置 光标 续写 分栏 记忆 恢复 resume position",
);
pub const REOPEN_SESSION: Definition = command(
    Cmd::ReopenSession,
    ph::FILES,
    "启动时重开文稿",
    "设置 恢复 上次打开 标签 续写 restore session",
);
pub const CLEAR_RECENT: Definition = command(
    Cmd::ClearRecent,
    ph::BROOM,
    "清空最近记录",
    "最近文件 清除 阅读位置 clear history",
);
pub const COMPARE: Definition = command(
    Cmd::Compare,
    ph::GIT_DIFF,
    "比较磁盘版本",
    "合并 外部改动 冲突 对比 差异 compare diff merge",
);

pub const PDF_IMPORT: Definition = command(
    Cmd::PdfImport,
    ph::FILE_PDF,
    "按页导入 PDF",
    "预览 识别 扫描件 文字层 页码 pdf pages import OCR",
);
pub const REPORTS: Definition = command(
    Cmd::Reports,
    ph::CLOCK_COUNTER_CLOCKWISE,
    "查看转换记录",
    "取消 进度 导入 导出 提示 警告 错误 报告 OCR reports status",
);
pub const FOLDER: Definition = command(
    Cmd::Folder,
    ph::FOLDER_OPEN,
    "打开文稿文件夹",
    "workspace folder 目录 工作区",
);
pub const QUICK_OPEN: Definition = command(
    Cmd::Workspace(false),
    ph::FILES,
    "快速打开文稿",
    "文件名 工作区 文件夹 查找路径 quick open switch",
);
pub const WORKSPACE_SEARCH: Definition = command(
    Cmd::Workspace(true),
    ph::MAGNIFYING_GLASS,
    "跨文件搜索正文",
    "搜索目录 查找文件夹 工作区 search in files",
);
pub const SAVE: Definition = command(Cmd::Save, ph::FLOPPY_DISK, "保存文档", "save");

pub const COPY_FORMATTED: Definition = command(
    Cmd::CopyFormatted,
    ph::COPY,
    "带格式复制",
    "复制到 Word 邮件 富文本 HTML copy rich formatted",
);
pub const PASTE_PLAIN: Definition = command(
    Cmd::PastePlain,
    ph::CLIPBOARD,
    "粘贴纯文本",
    "原文 无格式 paste plain text",
);
pub const RICH_PASTE: Definition = command(
    Cmd::RichPaste,
    ph::CLIPBOARD,
    "切换粘贴时保留网页格式",
    "富文本 HTML rich paste",
);
pub const LINE_UP: Definition = command(
    Cmd::Lines(LineCommand::Up),
    ph::ARROW_UP,
    "上移选中行",
    "move up",
);
pub const LINE_DOWN: Definition = command(
    Cmd::Lines(LineCommand::Down),
    ph::ARROW_DOWN,
    "下移选中行",
    "move down",
);
pub const CHAPTER_UP: Definition = command(
    Cmd::MoveChapter(false),
    ph::ARROW_UP,
    "上移当前章节",
    "大纲 章节顺序 移动段落 move section up",
);
pub const CHAPTER_DOWN: Definition = command(
    Cmd::MoveChapter(true),
    ph::ARROW_DOWN,
    "下移当前章节",
    "大纲 章节顺序 移动段落 move section down",
);
pub const PROMOTE: Definition = command(
    Cmd::ChapterDepth(false),
    ph::ARROW_LEFT,
    "提升章节与子标题级别",
    "大纲 提升标题 promote section",
);
pub const DEMOTE: Definition = command(
    Cmd::ChapterDepth(true),
    ph::ARROW_RIGHT,
    "降低章节与子标题级别",
    "大纲 降低标题 demote section",
);
pub const DUPLICATE_LINE: Definition = command(
    Cmd::Lines(LineCommand::Duplicate),
    ph::COPY,
    "复制选区或当前行到下方",
    "duplicate line",
);
pub const SELECT_LINE: Definition = command(
    Cmd::Lines(LineCommand::Select),
    ph::SELECTION,
    "选择整行",
    "select line",
);
pub const AUTO_PAIRS: Definition = command(
    Cmd::AutoPairs,
    ph::BRACKETS_SQUARE,
    "切换自动配对括号与引号",
    "auto pair",
);
pub const MATH_HELP: Definition = command(
    Cmd::MathHelp,
    ph::FUNCTION,
    "切换公式命令补全",
    "LaTeX 自动提示 分数 数学 math autocomplete",
);

pub const SAVE_AS: Definition = command(
    Cmd::SaveAs,
    ph::FLOPPY_DISK_BACK,
    "另存为 Markdown",
    "另存为 文本 save as",
);
pub const SOURCE: Definition = command(
    Cmd::Source,
    ph::CODE_SIMPLE,
    "切换到 Markdown 源码",
    "编辑 预览 源代码 source edit typora",
);
pub const SPLIT: Definition = command(
    Cmd::Split,
    ph::SIDEBAR_SIMPLE,
    "源码与排版分栏编辑",
    "左右 双栏 对照 并排 实时预览 同步 split preview source",
);

pub const DIAGRAM: Definition = command(
    Cmd::Gallery(Kind::Diagram),
    ph::FLOW_ARROW,
    "图表模板与预览",
    "mermaid 生成流程图 思维导图 时序图 饼图 模板 diagram",
);
pub const OPENUI_TEMPLATE: Definition = command(
    Cmd::Gallery(Kind::OpenUi),
    ph::LAYOUT,
    "OpenUI 界面模板与预览",
    "openui openui-lang oui 看板 卡片 图表 表单 界面 模板 dashboard ui",
);
pub const EQUATION: Definition = command(
    Cmd::Gallery(Kind::Equation),
    ph::FUNCTION,
    "公式模板与预览",
    "latex 数学 分数 矩阵 根号 公式模板",
);
pub const MERMAID: Definition = command(
    Cmd::Format(Format::Mermaid),
    ph::FLOW_ARROW,
    "插入 Mermaid 图表",
    "流程图 时序图 图形 diagram",
);
pub const OPENUI: Definition = command(
    Cmd::Format(Format::OpenUi),
    ph::LAYOUT,
    "插入 OpenUI 界面",
    "openui openui-lang oui 看板 卡片 界面 ui",
);
pub const MATH: Definition = command(
    Cmd::Format(Format::Math),
    ph::SIGMA,
    "插入独立公式",
    "latex math 数学 公式块",
);
pub const INLINE_MATH: Definition = command(
    Cmd::Format(Format::InlineMath),
    ph::FUNCTION,
    "插入行内公式",
    "latex inline math 数学",
);
pub const TABLE: Definition = command(Cmd::Format(Format::Table), ph::TABLE, "插入表格", "table");
pub const HTML_TABLE: Definition = command(
    Cmd::Format(Format::HtmlTable),
    ph::TABLE,
    "插入 HTML 合并表格",
    "html table colspan rowspan 合并单元格 复杂表格",
);

pub const CODE: Definition = command(
    Cmd::Format(Format::Code),
    ph::CODE_BLOCK,
    "插入或取消代码块",
    "code snippet 编程",
);
pub const LANGUAGE: Definition = command(
    Cmd::Language,
    ph::CODE,
    "选择代码语言",
    "代码块 高亮 language syntax rust python js",
);
pub const LINK: Definition = command(
    Cmd::Format(Format::Link),
    ph::LINK,
    "插入链接",
    "link url 网址",
);
pub const INSERT_IMAGE: Definition = command(
    Cmd::InsertImage,
    ph::IMAGE,
    "插入本地图片",
    "image photo png",
);
pub const CONTENTS: Definition = command(
    Cmd::Format(Format::Contents),
    ph::LIST_DASHES,
    "插入自动目录",
    "目录 大纲 toc contents mulu",
);
pub const RULE: Definition = command(
    Cmd::Format(Format::Rule),
    ph::MINUS,
    "插入分隔线",
    "rule divider",
);
pub const PAGE_BREAK: Definition = command(
    Cmd::Format(Format::PageBreak),
    ph::FILES,
    "插入分页符",
    "另起一页 page break pagebreak huanye fenye",
);
pub const UNDERLINE: Definition = command(
    Cmd::Format(Format::Underline),
    ph::TEXT_UNDERLINE,
    "下划线",
    "underline",
);

pub const BATCH: Definition = command(
    Cmd::Batch,
    ph::FILES,
    "批量转换文件",
    "多文件 导入 导出 进度 batch convert",
);
pub const BUNDLE: Definition = command(
    Cmd::Bundle,
    ph::FILE_ZIP,
    "打包 Markdown 与配图",
    "图片 文件 附件 分享 便携 归档 导出 压缩 zip archive bundle",
);
pub const VOLUMES: Definition = command(
    Cmd::Volumes,
    ph::BOOK_OPEN,
    "分卷导出长文",
    "章节 拆分 大文件 按章 转换 split volume",
);
pub const WORD: Definition = command(
    Cmd::Export(Export::Word),
    ph::FILE_DOC,
    "导出 Word 文档",
    "docx 转换 export",
);
pub const PDF: Definition = command(
    Cmd::Export(Export::Pdf),
    ph::FILE_PDF,
    "预览与导出 PDF",
    "纸张 分页 打印 print preview 方向 页边距 横向 转换 export",
);
pub const LATEX: Definition = command(
    Cmd::Export(Export::Latex),
    ph::FUNCTION,
    "导出 LaTeX 源文件",
    "tex 论文 转换 export",
);
pub const HTML: Definition = command(
    Cmd::Export(Export::Html),
    ph::FILE_HTML,
    "导出 HTML 网页",
    "转为网页 转换 export",
);

pub const FIND: Definition = command(
    Cmd::Find(false),
    ph::MAGNIFYING_GLASS,
    "查找文档",
    "搜索 find search",
);
pub const REPLACE: Definition = command(
    Cmd::Find(true),
    ph::ARROWS_HORIZONTAL,
    "查找和替换",
    "replace 搜索",
);
pub const GOTO: Definition = command(Cmd::Goto, ph::ARROW_LINE_DOWN, "跳转到行", "goto line 定位");
pub const BACK: Definition = command(
    Cmd::History(false),
    ph::ARROW_LEFT,
    "返回上次阅读位置",
    "返回 后退 back",
);
pub const FORWARD: Definition = command(
    Cmd::History(true),
    ph::ARROW_RIGHT,
    "前进到下个位置",
    "forward",
);
pub const FOLD: Definition = command(
    Cmd::Fold,
    ph::CARET_RIGHT,
    "折叠或展开当前章节",
    "heading collapse fold",
);
pub const FOLD_ALL: Definition = command(
    Cmd::AllSections(true),
    ph::LIST_DASHES,
    "折叠所有章节",
    "collapse all fold",
);
pub const EXPAND_ALL: Definition = command(
    Cmd::AllSections(false),
    ph::CARET_DOWN,
    "展开所有章节与代码块",
    "expand all unfold",
);

pub const BOLD: Definition = command(
    Cmd::Format(Format::Bold),
    ph::TEXT_B,
    "切换粗体",
    "bold 黑体",
);
pub const ITALIC: Definition = command(
    Cmd::Format(Format::Italic),
    ph::TEXT_ITALIC,
    "切换斜体",
    "italic",
);
pub const STRIKE: Definition = command(
    Cmd::Format(Format::Strike),
    ph::TEXT_STRIKETHROUGH,
    "切换删除线",
    "strike",
);
pub const HIGHLIGHT: Definition = command(
    Cmd::Format(Format::Highlight),
    ph::HIGHLIGHTER,
    "高亮选中文字",
    "highlight 标记",
);
pub const INLINE_CODE: Definition = command(
    Cmd::Format(Format::InlineCode),
    ph::CODE,
    "行内代码",
    "code inline",
);
pub const TASK: Definition = command(
    Cmd::Format(Format::Task),
    ph::LIST_CHECKS,
    "任务清单",
    "todo 列表 待办 勾选",
);
pub const NUMBER: Definition = command(
    Cmd::Format(Format::Number),
    ph::LIST_NUMBERS,
    "有序列表",
    "numbers 序号 编号",
);
pub const BULLET: Definition = command(
    Cmd::Format(Format::Bullet),
    ph::LIST_BULLETS,
    "无序列表",
    "list 项目符号",
);
pub const QUOTE: Definition = command(
    Cmd::Format(Format::Quote),
    ph::QUOTES,
    "引用段落",
    "quote 引用块",
);
pub const BODY: Definition = command(
    Cmd::Format(Format::Heading(0)),
    ph::PARAGRAPH,
    "恢复正文",
    "body 清除标题",
);

pub const SETTINGS: Definition = command(
    Cmd::Settings,
    ph::GEAR_SIX,
    "偏好设置",
    "设置 选项 settings preferences options",
);
pub const COLORS: Definition = command(
    Cmd::Colors,
    ph::PALETTE,
    "主题配色",
    "颜色 外观 紫 蓝 绿 杏 茶 红 灰 粉 theme color palette",
);
pub const DARK: Definition = command(
    Cmd::Dark,
    ph::MOON,
    "切换深浅主题",
    "暗色 夜间 白天 配色 theme dark",
);
pub const FOCUS: Definition = command(
    Cmd::Focus,
    ph::CORNERS_OUT,
    "切换专注模式",
    "focus 阅读 隐藏",
);
pub const FULL: Definition = command(Cmd::Full, ph::ARROWS_OUT_SIMPLE, "切换全屏", "fullscreen");
pub const SIDEBAR: Definition = command(
    Cmd::Sidebar,
    ph::SIDEBAR,
    "切换侧栏",
    "sidebar 隐藏 目录 大纲",
);
pub const TOOLBAR: Definition = command(Cmd::Toolbar, ph::TEXT_AA, "切换格式工具栏", "toolbar");
pub const SELECTION_TOOLS: Definition = command(
    Cmd::SelectionTools,
    ph::SELECTION,
    "选中文字时显示工具条",
    "悬浮 格式 selection toolbar",
);
pub const BODY_WIDTH: Definition = command(
    Cmd::BodyWidth,
    ph::ARROWS_HORIZONTAL,
    "调整正文宽度",
    "自适应 阅读 宽幅 铺满 文字宽度 留白 边距 wide page width",
);
pub const LINE_NUMBERS: Definition = command(
    Cmd::LineNumbers,
    ph::LIST_NUMBERS,
    "切换源码行号",
    "line numbers",
);
pub const REMOTE_IMAGES: Definition = command(
    Cmd::RemoteImages,
    ph::IMAGE,
    "按需加载远程图片",
    "偏好设置 隐私 网络 在线 图像 懒加载 remote images lazy load",
);
pub const REMOTE_DOCUMENT: Definition = command(
    Cmd::RemoteDocument,
    ph::FILE_TEXT,
    "仅此文稿按需加载远程图片",
    "本次 图片 隐私 网络 当前文件 remote images document",
);
pub const REFRESH: Definition = command(
    Cmd::Refresh,
    ph::ARROW_CLOCKWISE,
    "刷新图片与公式",
    "reload refresh 清空缓存",
);
pub const RESET_ZOOM: Definition =
    command(Cmd::Zoom(0), ph::MAGNIFYING_GLASS, "重置缩放", "zoom 还原");

pub const GUIDE: Definition = command(
    Cmd::Guide,
    ph::BOOK_OPEN,
    "打开快速入门",
    "教程 帮助 guide 示例",
);
pub const DEFAULT_EDITOR: Definition = command(
    Cmd::DefaultEditor,
    ph::FILE_TEXT,
    "设置默认 Markdown 编辑器",
    "打开方式 关联文件 default editor md",
);
pub const UPDATES: Definition = command(
    Cmd::Updates,
    ph::ARROW_CIRCLE_UP,
    "检查更新",
    "版本 升级 软件更新 Gitee GitHub release install update upgrade",
);
pub const HELP: Definition = command(
    Cmd::Help,
    ph::KEYBOARD,
    "查看键盘快捷键",
    "帮助 help keyboard",
);
