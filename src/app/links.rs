//! User-initiated document navigation, including cross-document history.
//! A local link is interpreted only as text in an editor tab. Never pass
//! a filesystem path from Markdown to the shell or an external application.
use super::{
    Rabbit,
    workspace::{Location, Source},
};
use rabbit_markdown::{convert::Format, storage};
use std::path::{Component, Path, PathBuf};
mod panel;
pub(super) use panel::Panel;

pub(super) struct Route {
    pub origin: u64,
    pub fragment: String,
    pub location: Option<Location>,
}

pub(super) fn same_path(a: &Path, b: &Path) -> bool {
    a == b || cfg!(windows) && a.as_os_str().eq_ignore_ascii_case(b.as_os_str())
}

fn document(base: &Path, name: &str) -> Option<PathBuf> {
    if name.is_empty() || name.len() > 8192 {
        return None;
    }
    let decoded = percent_encoding::percent_decode_str(name)
        .decode_utf8()
        .ok()?
        .replace('\\', "/");
    if decoded.starts_with('/')
        || decoded.contains([':', '?', '*', '"', '<', '>', '|'])
        || decoded.chars().any(char::is_control)
    {
        return None;
    }
    let mut path = base.to_owned();
    for c in Path::new(&decoded).components() {
        match c {
            Component::ParentDir => {
                if !path.pop() {
                    return None;
                }
            }
            Component::CurDir => {}
            Component::Normal(part) => {
                let s = part.to_str()?;
                let stem = s.split('.').next()?.trim_end().to_ascii_lowercase();
                if s.ends_with([' ', '.'])
                    || matches!(
                        stem.as_str(),
                        "con" | "prn" | "aux" | "nul" | "conin$" | "conout$"
                    )
                    || (stem.starts_with("lpt") || stem.starts_with("com"))
                        && stem.len() == 4
                        && stem.as_bytes()[3].is_ascii_digit()
                {
                    return None;
                }
                path.push(part);
            }
            _ => return None,
        }
    }
    if decoded.ends_with('/') {
        path.push("README.md");
    } else if decoded.ends_with("..") || decoded.ends_with('.') {
        return None;
    } else if path.extension().is_none() {
        path.set_extension("md");
    }
    (Format::from_path(&path).ok() == Some(Format::Markdown)).then_some(path)
}

impl Rabbit {
    pub(super) fn follow_link(&mut self, url: &str) {
        let (name, fragment) = url.split_once('#').unwrap_or((url, ""));
        let route = Route {
            origin: self.tab().id,
            fragment: fragment.to_owned(),
            location: None,
        };
        if name.is_empty() {
            self.arrive(route);
            return;
        }
        let tab = self.tab();
        let Some(source) = tab.file.as_ref().or(tab.original.as_ref()) else {
            self.notice(tr!("先保存当前文档，才能定位相对路径中的文件。"));
            return;
        };
        let Some(path) = document(storage::parent(source), name) else {
            self.notice(tr!("请使用相对路径链接到 Markdown 或文本文件。"));
            return;
        };
        self.open_at(path, Some(route));
    }
    pub(super) fn arrive(&mut self, route: Route) {
        let tab = self.tab_mut();
        let local = route.origin == tab.id;
        if !local {
            tab.edit.navigation.remember_document(route.origin);
        }
        tab.pending_fragment = None;
        if let Some(location) = route.location {
            if let Some((range, value)) = location.found {
                let current = match location.source {
                    Source::Open { id, revision } => tab.id == id && tab.edit.revision == revision,
                    Source::Disk(_, stamp) => tab.stamp == Some(stamp) && !tab.edit.dirty(),
                };
                if !current
                    || range.end > tab.edit.buf.len()
                    || tab.edit.buf.text(range.clone()) != value
                {
                    self.notice(tr!("文稿在搜索后已变化，请按 Ctrl + Shift + F 重新查找。"));
                    return;
                }
                if local {
                    tab.view.remember(&mut tab.edit);
                }
                tab.edit.select(range.start, range.end);
                tab.view.jump(range.start);
                tab.view.reveal = false;
                tab.view.focused = true;
            }
            return;
        }
        if route.fragment.is_empty() {
            if local {
                tab.view.navigate(&mut tab.edit, 0);
            }
            return;
        }
        if let Some(at) = tab.edit.syntax.heading_target(&route.fragment) {
            if local {
                tab.view.navigate(&mut tab.edit, at);
            } else {
                tab.edit.mov(at, false);
                tab.view.jump(at);
                tab.view.reveal = false;
                tab.view.focused = true;
            }
        } else if !tab.edit.indexed_full {
            tab.pending_fragment = Some((route.fragment, tab.edit.revision, tab.edit.sel.head));
            self.notice(tr!("正在索引标题，完成后将跳到目标章节"));
        } else if tab.edit.syntax.truncated {
            self.notice(tr!("大纲中没有该标题，可按 Ctrl + F 在全文中查找。"));
        } else {
            self.notice(tr!("未找到对应的标题"));
        }
    }
    pub(super) fn finish_fragment(&mut self) {
        let tab = self.tab_mut();
        if let Some((name, rev, head)) = tab.pending_fragment.take()
            && rev == tab.edit.revision
            && head == tab.edit.sel.head
        {
            if let Some(at) = tab.edit.syntax.heading_target(&name) {
                tab.view.navigate(&mut tab.edit, at);
            } else {
                self.notice(tr!("未找到对应的标题"));
            }
        }
    }
    pub(super) fn travel(&mut self, forward: bool) -> bool {
        let current = self.tab().id;
        self.tab_mut().pending_fragment = None;
        while let Some(id) = self.tab_mut().edit.navigation.take_document(forward) {
            if let Some(index) = self.session.tabs().iter().position(|t| t.id == id) {
                self.switch(index);
                self.tab_mut()
                    .edit
                    .navigation
                    .return_document(current, !forward);
                return true;
            }
        }
        let tab = self.tab_mut();
        tab.view.travel(&mut tab.edit, forward)
    }
}

#[test]
fn relative_documents_only() {
    let dir = std::env::temp_dir().join("文稿").join("章节");
    assert_eq!(
        document(&dir, "../%E6%B5%8B%E8%AF%95%20%E8%83%8C%E6%99%AF.md"),
        Some(dir.parent().unwrap().join("测试 背景.md"))
    );
    assert_eq!(
        document(&dir, "参考/"),
        Some(dir.join("参考").join("README.md"))
    );
    assert_eq!(document(&dir, "笔记"), Some(dir.join("笔记.md")));
    for s in [
        "file:///C:/1.md",
        "https://test.md",
        "../启动.exe",
        "%2F%2Fserver/a.md",
        "..",
        "C:%5Cpath",
        "a.md:extra",
        "AUX.md",
        "a%00.md",
    ] {
        assert_eq!(document(&dir, s), None, "{s}");
    }
}
