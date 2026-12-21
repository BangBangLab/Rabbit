//! Rich paste and copy. Only keyboard/menu handlers touch the host clipboard.
//! The workers operate on snapshots and never overwrite a later user copy.
use super::{
    Rabbit,
    jobs::{Completion, Outcome, guarded},
    model::Tab,
};
use rabbit_markdown::{
    buffer::Buffer,
    convert::{
        Imported,
        clipboard::{self, Formatted},
    },
    edit::{Editor, Selection},
    syntax::Style,
};

pub(super) struct Pending {
    id: u64,
    revision: u64,
    sel: Selection,
    plain: String,
}
impl Pending {
    fn new(tab: &Tab, plain: &str) -> Self {
        Self {
            id: tab.id,
            revision: tab.edit.revision,
            sel: tab.edit.sel,
            plain: plain.to_owned(),
        }
    }
    fn matches(&self, tab: &Tab) -> bool {
        self.id == tab.id
            && self.revision == tab.edit.revision
            && self.sel == tab.edit.sel
            && !tab.view.source
            && tab.edit.buf.writable()
    }
}

fn sequence() -> Option<u32> {
    #[cfg(windows)]
    {
        clipboard_win::seq_num().map(|n| n.get())
    }
    #[cfg(not(windows))]
    {
        None
    }
}

#[cfg(windows)]
fn fragment(plain: &str) -> Option<String> {
    use clipboard_win::{Clipboard, raw};
    let id = clipboard_win::register_format("HTML Format")?.get();
    if !clipboard_win::is_format_avail(id) {
        return None;
    }
    let _lock = Clipboard::new_attempts(3).ok()?;
    if clipboard_win::size(id)?.get() > clipboard::MAX_HTML + 4096 {
        return None;
    }
    let mut text = Vec::new();
    raw::get_string(&mut text).ok()?;
    if std::str::from_utf8(&text).ok()?.replace("\r\n", "\n") != plain.replace("\r\n", "\n") {
        return None;
    }
    let mut bytes = Vec::new();
    raw::get_html(id, &mut bytes).ok()?;
    String::from_utf8(bytes).ok()
}

#[cfg(not(windows))]
fn fragment(plain: &str) -> Option<String> {
    let mut board = arboard::Clipboard::new().ok()?;
    let html = board.get().html().ok()?;
    (board.get_text().ok()?.replace("\r\n", "\n") == plain.replace("\r\n", "\n")).then_some(html)
}

fn eligible(tab: &Tab, text: &str) -> bool {
    if tab.view.source
        || text.len() > clipboard::MAX_HTML
        || text.contains('\t')
        || tab.edit.syntax.block(tab.edit.sel.head).is_some()
    {
        return false;
    }
    let trimmed = text.trim();
    if !tab.edit.sel.empty()
        && (trimmed.starts_with("http://")
            || trimmed.starts_with("https://")
            || trimmed.starts_with("mailto:"))
        && !trimmed.contains(char::is_whitespace)
    {
        return false;
    }
    let line = tab.edit.current();
    let at = tab.edit.sel.head.saturating_sub(line.start);
    !tab.edit.syntax.inline(&line.text).iter().any(|m| {
        m.whole.start < at
            && at < m.whole.end
            && (matches!(m.style, Style::Code | Style::Math { .. } | Style::Image(_))
                || matches!(m.style, Style::Link(_)) && at > m.inner.end)
    })
}

fn attach(tab: &mut Tab, data: &Imported) -> anyhow::Result<()> {
    if let Some(dir) = data.resources.as_ref() {
        anyhow::ensure!(!tab.saving, tr!("有图片，请等待保存完成。"));
        tab.images.attach(dir.clone())?;
    }
    Ok(())
}

impl Rabbit {
    pub(super) fn paste_plain(&mut self) {
        if !self.interactive {
            return;
        }
        match arboard::Clipboard::new().and_then(|mut b| b.get_text()) {
            Ok(s) if !s.is_empty() => self.tab_mut().edit.paste(&s),
            _ => self.notice(tr!("剪贴板中没有可粘贴的文本")),
        }
    }
    pub(super) fn try_rich_paste(&mut self, plain: &str) -> bool {
        if !eligible(self.tab(), plain) {
            return false;
        }
        let Some(html) = fragment(plain).filter(|s| clipboard::structured(s)) else {
            return false;
        };
        let pos = Pending::new(self.tab(), plain);
        if html.len() > 48 * 1024 || html.contains("data:image/") {
            self.notice(tr!("正在读取网页中的文字和图片…"));
            self.background(move || {
                Completion::ParsedClipboard(pos, guarded(|| clipboard::import(&html)))
            });
        } else {
            self.finish_paste(pos, guarded(|| clipboard::import(&html)));
        }
        true
    }

    pub(super) fn finish_paste(&mut self, pos: Pending, result: Outcome<Imported>) {
        // Large conversions can finish after typing, moving the cursor,
        // switching source mode, changing tabs, or closing the document.
        if !self.session.tabs().iter().any(|tab| tab.id == pos.id) {
            return;
        }
        let unchanged = pos.matches(self.tab());
        let fallback = result.is_err();
        let data = result.unwrap_or_else(|_| Imported {
            text: pos.plain,
            notes: vec![],
            resources: None,
        });
        if !unchanged || attach(self.tab_mut(), &data).is_err() {
            let mut tab = Tab::blank(self.session.untitled);
            self.session.untitled += 1;
            tab.title = tr!("粘贴的内容.md").into();
            tab.edit = Editor::new(Buffer::new(data.text), "\n", false);
            if let Some(dir) = data.resources
                && let Err(err) = tab.images.attach(dir)
            {
                self.error(msg!("粘贴的配图读取失败。{0}", err));
            }
            self.add_tab(tab);
            self.notice(tr!("粘贴位置已变化或图片无法写入，内容已在新文档打开"));
            return;
        }
        let tab = self.tab_mut();
        tab.view.dismiss_quick();
        tab.edit.paste(&data.text);
        tab.view.caret_changed();
        tab.changed();
        self.notice(if fallback {
            tr!("网页格式无法识别，已粘贴纯文本")
        } else if !data.notes.is_empty() {
            tr!("已保留网页格式，部分配图需要核对")
        } else {
            tr!("已转为 Markdown，Ctrl + Shift + V 可粘贴纯文本")
        });
    }
    pub(super) fn copy_formatted(&mut self) {
        if !self.interactive {
            return;
        }
        let tab = self.tab();
        let mut range = tab.edit.sel.range();
        if range.is_empty() {
            let line = tab.edit.current();
            range = tab
                .edit
                .syntax
                .block(line.start)
                .map_or(line.start..line.end, |b| b.start..b.next);
        }
        if range.is_empty() {
            self.notice(tr!("请先选择要复制的内容"));
            return;
        }
        if range.len() > clipboard::MAX_SELECTION {
            self.notice(tr!("带格式复制限 4 MiB，请缩小选区或导出"));
            return;
        }
        let markdown = if tab.edit.sel.empty() {
            tab.edit.buf.text(range)
        } else {
            tab.edit.selected_markdown(true)
        };
        let base = tab.images.clone();
        let seq = sequence();
        self.background(move || {
            Completion::CopiedFormatted(seq, guarded(|| clipboard::export(markdown, &base)))
        });
    }
    pub(super) fn finish_copy(&mut self, seq: Option<u32>, result: Outcome<Formatted>) {
        if !self.interactive {
            return;
        }
        let content = match result {
            Ok(c) => c,
            Err(e) => {
                self.error(e);
                return;
            }
        };
        if sequence() != seq {
            self.notice(tr!("剪贴板已变化，已保留最新复制的内容"));
            return;
        }
        let result = arboard::Clipboard::new()
            .and_then(|mut b| b.set_html(content.html, Some(content.markdown)));
        match result {
            Ok(()) if !content.notes.is_empty() => {
                self.notice(tr!("已复制，部分图片或公式需要核对"))
            }
            Ok(()) => self.notice(tr!("已带格式复制，可粘贴到 Word 或邮件中")),
            Err(e) => self.error(msg!("无法写入剪贴板：{0}", e)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::Context;
    #[test]
    fn respect_code_link_and_sheet_context() {
        let mut tab = Tab::blank(1);
        tab.edit = Editor::text("~~~\n\n~~~\n\n普通 $x^2$ [说明](https://a/)\n");
        for (part, yes) in [
            ("~~~", false),
            ("普通", true),
            ("x^2", false),
            ("https", false),
        ] {
            let pos = tab.edit.buf.full_text().unwrap().find(part).unwrap();
            tab.edit.mov(pos, false);
            assert_eq!(eligible(&tab, "标题"), yes);
        }
        tab.edit.mov(tab.edit.buf.len(), false);
        assert!(!eligible(&tab, "1\t2\n3\t4"));
        tab.view.source = true;
        assert!(!eligible(&tab, "标题"));
    }

    #[test]
    fn stale_paste_cannot_replace_edited_text() {
        let mut app = Rabbit::build(Context::default(), false);
        app.session.restore(vec![Tab::blank(1)], 0);
        let pos = Pending::new(app.tab(), "网页标题");
        app.tab_mut().edit.insert("用户的编辑");
        app.finish_paste(pos, Ok(clipboard::import("<h1>网页标题</h1>").unwrap()));
        assert_eq!(app.session.tabs().len(), 2);
        assert_eq!(
            app.session.tabs()[0].edit.buf.full_text().unwrap(),
            "用户的编辑"
        );
        assert_eq!(app.tab().edit.buf.full_text().unwrap(), "# 网页标题");
        assert!(app.tab().edit.dirty());
    }

    #[test]
    fn embed_once_and_paste_in_a_separate_undo_step() {
        let mut app = Rabbit::build(Context::default(), false);
        app.session.restore(vec![Tab::blank(1)], 0);
        app.tab_mut().edit.insert("原文");
        let img = rabbit_markdown::media::formula("x", false, false)
            .unwrap()
            .data_uri()
            .unwrap();
        let html = format!("<p><strong>重点</strong><img alt='图' src='{img}'></p>");
        let data = clipboard::import(&html).unwrap();
        let pos = Pending::new(app.tab(), "重点");
        app.finish_paste(pos, Ok(data));
        let tab = app.tab_mut();
        let refs = rabbit_markdown::assets::references(&tab.edit.buf).unwrap();
        assert_eq!(refs.len(), 1);
        let url = format!("rabbit-assets/{}", refs.iter().next().unwrap());
        assert!(tab.images.resolver().directory(&url).join(&url).is_file());
        tab.edit.insert("后续");
        tab.edit.undo();
        assert!(
            tab.edit
                .buf
                .full_text()
                .unwrap()
                .starts_with("原文**重点**")
        );
        tab.edit.undo();
        assert_eq!(tab.edit.buf.full_text().unwrap(), "原文");
    }
}
