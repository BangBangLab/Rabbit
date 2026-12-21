//! Search labels, aliases, shortcuts, language tags and document headings.
use super::{Choice, Commands, Context, catalog::*};
use crate::app::Cmd;
use egui_phosphor::regular as ph;
use rabbit_markdown::{
    convert::Format as Export,
    edit::{Format, TableAction},
    storage::Encoding,
    syntax::code,
};

impl Commands {
    pub(super) fn choices(&self, context: &Context<'_>) -> Vec<Choice> {
        let query = self.query.trim().to_lowercase();
        if let Some((id, revision)) = self.language {
            return self.languages(context, &query, id, revision);
        }
        let words = query
            .trim_start_matches('#')
            .split_whitespace()
            .collect::<Vec<_>>();
        let headings = self.heading || query.starts_with('#');
        let mut results = Vec::new();
        if !headings {
            let mut search = Search {
                words: &words,
                results: &mut results,
            };
            search.documents(context);
            search.editing(context);
            search.conversion(context);
            search.navigation();
            search.appearance(context);
        }
        if headings || !words.is_empty() {
            for h in &context.tab.edit.syntax.headings {
                if words.is_empty() || {
                    let text = h.title.to_lowercase();
                    words.iter().all(|w| text.contains(w))
                } {
                    results.push(Choice {
                        icon: ph::HASH,
                        label: h.label().to_string(),
                        hint: msg!("标题 {0}", h.level),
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

    fn languages(&self, context: &Context<'_>, query: &str, id: u64, revision: u64) -> Vec<Choice> {
        let mut results = Vec::new();
        let current = context.tab.edit.code_language();
        let active = current.as_deref().and_then(code::language);
        for language in code::LANGUAGES {
            let keywords = format!(
                "{} {} {}",
                language.tag,
                tr!(language.name),
                language.aliases
            )
            .to_lowercase();
            if !query.split_whitespace().all(|word| keywords.contains(word)) {
                continue;
            }
            let selected = active.is_some_and(|l| l.tag == language.tag);
            let hint = if selected {
                msg!("{0}   当前", language.tag)
            } else {
                language.tag.to_owned()
            };
            results.push(Choice {
                icon: if selected { ph::CHECK } else { ph::CODE },
                label: tr!(language.name).into(),
                hint,
                cmd: Cmd::SetLanguage(id, revision, language.tag.into()),
            });
        }
        let exact = code::language(query).map(|l| l.tag);
        results.sort_by_key(|item| {
            let Cmd::SetLanguage(_, _, tag) = &item.cmd else {
                return 4;
            };
            if !query.is_empty() && Some(tag.as_str()) == exact {
                0
            } else if !query.is_empty() && tag.starts_with(query) {
                1
            } else if active.is_some_and(|l| l.tag == tag) {
                2
            } else {
                3
            }
        });
        if !query.is_empty() && exact.is_none() && code::valid_tag(query) {
            results.push(Choice {
                icon: ph::TAG,
                label: msg!("使用标记 {0}", self.query.trim()),
                hint: tr!("自定义").into(),
                cmd: Cmd::SetLanguage(id, revision, self.query.trim().into()),
            });
        }
        results
    }
}

struct Search<'a> {
    words: &'a [&'a str],
    results: &'a mut Vec<Choice>,
}

impl Search<'_> {
    fn add(&mut self, item: Definition) {
        let title = item.title();
        self.named(item, title);
    }

    fn named(&mut self, item: Definition, title: &str) {
        let hint = match item.cmd {
            Cmd::Format(Format::Contents) => "[TOC]",
            Cmd::Bundle => "ZIP",
            Cmd::Export(Export::Word) => "DOCX",
            Cmd::Export(Export::Latex) => "TEX",
            Cmd::Export(Export::Html) => "HTML",
            _ => item.cmd.shortcut(),
        };
        self.option(item.icon, title, item.aliases, hint, item.cmd);
    }

    fn option(&mut self, icon: &'static str, title: &str, aliases: &str, hint: &str, cmd: Cmd) {
        let toolbar = match cmd {
            Cmd::Format(Format::Table) => tr!("表格"),
            Cmd::Export(_) => tr!("导出"),
            _ => "",
        };
        let key = format!("{title} {aliases} {hint} {toolbar}").to_lowercase();
        if self.words.iter().all(|word| key.contains(word)) {
            self.results.push(Choice {
                icon,
                label: title.to_owned(),
                hint: hint.to_owned(),
                cmd,
            });
        }
    }

    fn documents(&mut self, context: &Context<'_>) {
        for item in [HEADINGS, NEW, QUICK_INSERT, OPEN, REOPEN_CLOSED] {
            self.add(item);
        }
        let history = &context.prefs.history;
        if history.record {
            self.named(RECORD_RECENT, tr!("停止记录并清空最近文件"));
            self.named(
                POSITIONS,
                if history.positions {
                    tr!("关闭并清除阅读位置")
                } else {
                    POSITIONS.title()
                },
            );
            self.named(
                REOPEN_SESSION,
                if history.reopen {
                    tr!("关闭启动时重开文稿")
                } else {
                    REOPEN_SESSION.title()
                },
            );
            self.add(CLEAR_RECENT);
        } else {
            self.add(RECORD_RECENT);
        }
        if context.tab.file.is_some() {
            self.add(COMPARE);
        }
        for enc in Encoding::READ_OPTIONS {
            let alias = if enc == Encoding::Gb18030 {
                "指定编码打开 乱码 encoding gbk gb2312"
            } else {
                "指定编码打开 乱码 encoding utf16"
            };
            self.option(
                ph::FOLDER_OPEN,
                &msg!("指定编码打开文稿 · {0}", tr!(enc.name())),
                alias,
                "",
                Cmd::OpenAs(enc),
            );
            if context.tab.file.is_some() {
                self.option(
                    ph::FILE_TEXT,
                    &msg!("用 {0} 重新打开", tr!(enc.name())),
                    alias,
                    "",
                    Cmd::ReopenAs(enc),
                );
            }
        }
        for enc in Encoding::WRITE_OPTIONS {
            self.option(
                ph::FLOPPY_DISK_BACK,
                &msg!("另存为 {0} 编码", tr!(enc.name())),
                "encoding save as 转码",
                "",
                Cmd::SaveAsEncoding(enc),
            );
        }

        for item in [
            PDF_IMPORT,
            REPORTS,
            FOLDER,
            QUICK_OPEN,
            WORKSPACE_SEARCH,
            SAVE,
        ] {
            self.add(item);
        }
    }
    fn editing(&mut self, context: &Context<'_>) {
        for item in [
            COPY_FORMATTED,
            PASTE_PLAIN,
            RICH_PASTE,
            LINE_UP,
            LINE_DOWN,
            CHAPTER_UP,
            CHAPTER_DOWN,
            PROMOTE,
            DEMOTE,
            DUPLICATE_LINE,
            SELECT_LINE,
            AUTO_PAIRS,
            MATH_HELP,
            SAVE_AS,
        ] {
            self.add(item);
        }
        let tab = context.tab;
        self.named(
            SOURCE,
            if tab.view.source {
                tr!("切换到渲染编辑")
            } else {
                SOURCE.title()
            },
        );
        self.named(
            SPLIT,
            if tab.split.is_some() {
                tr!("退出分栏编辑")
            } else {
                SPLIT.title()
            },
        );
        for item in [
            DIAGRAM,
            OPENUI_TEMPLATE,
            EQUATION,
            MERMAID,
            OPENUI,
            MATH,
            INLINE_MATH,
            TABLE,
            HTML_TABLE,
        ] {
            self.add(item);
        }
        if tab.edit.in_table() {
            for (label, cmd) in [
                (tr!("上方插入一行"), TableAction::Above),
                (tr!("下方插入一行"), TableAction::Below),
                (tr!("左侧插入一列"), TableAction::Left),
                (tr!("右侧插入一列"), TableAction::Right),
                (tr!("删除当前行"), TableAction::DeleteRow),
                (tr!("删除当前列"), TableAction::DeleteColumn),
            ] {
                self.option(
                    ph::TABLE,
                    &msg!("表格 · {0}", label),
                    "table",
                    "",
                    Cmd::Table(cmd),
                );
            }
        }

        for item in [
            CODE,
            LANGUAGE,
            LINK,
            INSERT_IMAGE,
            CONTENTS,
            RULE,
            PAGE_BREAK,
            UNDERLINE,
        ] {
            self.add(item);
        }
    }
    fn conversion(&mut self, context: &Context<'_>) {
        for item in [BATCH, BUNDLE, VOLUMES, WORD, PDF, LATEX, HTML] {
            self.add(item);
        }
        if let Some((scope, _)) = context.tab.excerpt() {
            for (icon, format) in [
                (ph::FILE_TEXT, Export::Markdown),
                (ph::FILE_DOC, Export::Word),
                (ph::FILE_PDF, Export::Pdf),
                (ph::FUNCTION, Export::Latex),
                (ph::FILE_HTML, Export::Html),
            ] {
                self.option(
                    icon,
                    &msg!("仅导出{0}为 {1}", scope, format.label()),
                    "部分 选中 节选 导出 段落 selection export",
                    format.extension(),
                    Cmd::ExportExcerpt(format),
                );
            }
        }
    }
    fn navigation(&mut self) {
        for item in [
            FIND,
            REPLACE,
            GOTO,
            BACK,
            FORWARD,
            FOLD,
            FOLD_ALL,
            EXPAND_ALL,
            BOLD,
            ITALIC,
            STRIKE,
            HIGHLIGHT,
            INLINE_CODE,
            TASK,
            NUMBER,
            BULLET,
            QUOTE,
            BODY,
        ] {
            self.add(item);
        }
        for level in 1..=6 {
            let cmd = Cmd::Format(Format::Heading(level));
            self.option(
                ph::HASH,
                &msg!("设为标题 {0}", level),
                "heading",
                cmd.shortcut(),
                cmd,
            );
        }
    }
    fn appearance(&mut self, context: &Context<'_>) {
        for item in [
            SETTINGS,
            COLORS,
            DARK,
            FOCUS,
            FULL,
            SIDEBAR,
            TOOLBAR,
            SELECTION_TOOLS,
            BODY_WIDTH,
            LINE_NUMBERS,
        ] {
            self.add(item);
        }
        self.named(
            REMOTE_IMAGES,
            if context.prefs.remote_images {
                tr!("关闭远程图片自动加载")
            } else {
                REMOTE_IMAGES.title()
            },
        );
        self.named(
            REMOTE_DOCUMENT,
            if context.loads_images {
                tr!("暂停此文稿的远程图片")
            } else {
                REMOTE_DOCUMENT.title()
            },
        );
        for item in [REFRESH, RESET_ZOOM, GUIDE, DEFAULT_EDITOR, UPDATES, HELP] {
            self.add(item);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::Rabbit;

    fn context(app: &Rabbit) -> Context<'_> {
        Context {
            tab: app.tab(),
            prefs: &app.prefs,
            loads_images: app.loads_images(),
        }
    }

    #[test]
    fn palette_keeps_dynamic_labels_and_prefers_titles_to_aliases() {
        let mut app = Rabbit::build(eframe::egui::Context::default(), false);
        let mut picker = Commands::new(false);
        picker.query = "mermaid".into();
        let choices = picker.choices(&context(&app));
        assert_eq!(choices[0].cmd, MERMAID.cmd);
        assert!(choices.iter().any(|choice| choice.cmd == DIAGRAM.cmd));

        picker.query = "split preview".into();
        let before = picker.choices(&context(&app));
        assert_eq!(before[0].label, "源码与排版分栏编辑");
        assert_eq!(before[0].hint, "Ctrl + Shift + /");
        app.apply(before[0].cmd.clone());
        assert_eq!(picker.choices(&context(&app))[0].label, "退出分栏编辑");

        picker.query = "restore session".into();
        app.prefs.history.record = false;
        assert!(picker.choices(&context(&app)).is_empty());
        app.prefs.history.record = true;
        assert_eq!(picker.choices(&context(&app))[0].cmd, REOPEN_SESSION.cmd);
    }
}
