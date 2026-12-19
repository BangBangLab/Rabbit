//! HTML clipboard interchange without any windowing or browser dependency.
//! Conversion is deterministic and never accesses the system clipboard here.
use super::{Imported, html, normalize_for};
use crate::assets;
use anyhow::{Result, ensure};
use regex::Regex;
use std::sync::LazyLock;

pub const MAX_HTML: usize = 32 * 1024 * 1024;
pub const MAX_SELECTION: usize = 4 * 1024 * 1024;

/// Ignore plain editor colour spans. In particular, VS Code and terminal
/// emulators often put syntax highlighting alongside the exact text.
pub fn structured(s: &str) -> bool {
    static RICH: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r#"(?i)<(?:h[1-6]|a|table|pre|code|img|math|ul|ol|li|strong|b|del|ins|strike|em|i|sup|sub|mark|blockquote|s|u|hr)(?:\s|/?>)|\b(?:katex|mermaid|MsoHeading[1-6]|MsoTitle)\b|font-weight\s*:\s*(?:bold|[6-9]00)|font-style\s*:\s*italic|text-decoration(?:-line)?\s*:\s*(?:line-through|underline)"#).unwrap()
    });
    s.len() <= MAX_HTML && RICH.is_match(s)
}

pub fn import(fragment: &str) -> Result<Imported> {
    ensure!(
        fragment.len() <= MAX_HTML,
        "剪贴板中的网页内容超过 32 MiB，请分段粘贴。"
    );
    let mut text = html::parse(fragment, true)?;
    ensure!(!text.trim().is_empty(), "网页片段没有可粘贴内容。");
    let mut notes = vec![];
    let resources = if text.contains("data:image/") {
        // Use an empty directory while unpacking embedded artwork. Relative
        // paths in the pasted content cannot cause reads from the notebook.
        let empty = assets::scratch()?;
        assets::extract(&mut text, empty.path(), &mut notes)?
    } else {
        None
    };
    text.truncate(text.trim_end_matches(['\r', '\n']).len());
    ensure!(text.len() <= MAX_HTML, "转换后的内容过大。");
    Ok(Imported {
        text,
        notes,
        resources,
    })
}

pub struct Formatted {
    pub markdown: String,
    pub html: String,
    pub notes: Vec<String>,
}

/// A CF_HTML fragment, not a document. Word and mail clients often discard
/// stylesheets, so use small explicit styles on the emitted block elements.
pub fn export<'a>(markdown: String, base: impl Into<assets::Resolver<'a>>) -> Result<Formatted> {
    let base = base.into();
    ensure!(
        markdown.len() <= MAX_SELECTION,
        "带格式复制限 4 MiB，请缩小选区或直接导出文件。"
    );
    ensure!(!markdown.trim().is_empty(), "请先选择要复制的内容。");
    let mut notes = vec![];
    let source = normalize_for(&markdown, true);
    let body = html::render(&source, base, &mut notes, true, None);
    ensure!(
        body.len() <= MAX_HTML,
        "配图或公式较多，请分段复制或直接导出。"
    );
    static TAG: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
            r#"<(table|th|td|pre|blockquote|figure|code|mark|img class="display")( style="|>)"#,
        )
        .unwrap()
    });
    let body = TAG.replace_all(&body, |caps: &regex::Captures<'_>| {
        let style = match &caps[1] {
            "table" => "border-collapse:collapse;margin:10pt 0;",
            "th" => "border:1px solid #d6d7e4;padding:5pt 9pt;background-color:#f3f4fa;",
            "td" => "border:1px solid #d6d7e4;padding:5pt 9pt;",
            "pre" => "background-color:#f3f4fa;padding:10pt;white-space:pre-wrap;",
            "blockquote" => {
                "margin:10pt 0;border-left:3pt solid #9184ea;padding:6pt 12pt;color:#555873;"
            }
            "figure" => "text-align:center;margin:10pt 0;",
            "code" => "font-family:Consolas,monospace;background-color:#f3f4fa;",
            "mark" => "background-color:#ffefac;",
            _ => "display:block;margin:8pt auto;",
        };
        let end = if &caps[2] == ">" { "\">" } else { "" };
        format!("<{} style=\"{style}{end}", &caps[1])
    });
    let html = format!(
        r#"<div style="font-family:'Segoe UI','Microsoft YaHei',sans-serif;font-size:11pt;line-height:1.6;color:#27283a">{body}</div>"#
    );
    ensure!(html.len() <= MAX_HTML, "带格式内容过大，请分段复制。");
    Ok(Formatted {
        markdown,
        html,
        notes,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn structured_web_or_office_text() {
        assert!(!structured(
            r#"<div><span style="color:red">let x = 1;</span></div>"#
        ));
        for s in [
            "<TABLE border=0>",
            "<h2>标题</h2>",
            "<span style='font-weight: 700'>",
            "<img src='foo'>",
        ] {
            assert!(structured(s));
        }
        let html = r#"<p class="MsoHeading2">摘要</p>
        <p><span style="font-weight:700">要点</span> 和 <span style="font-style: italic">说明</span>，<a href="https://example.com">来源</a>。H<sub>2</sub>O</p>
        <p><a href="file:///private.txt">私有</a><img src="../local.jpg" alt="照片"></p>
        <p><math><mfrac><mi>x</mi><mn>2</mn></mfrac></math></p>
        <script>bad()</script>"#;
        let md = import(html).unwrap().text;
        for token in [
            "## 摘要",
            "**要点**",
            "*说明*",
            "[来源](https://example.com)",
            "H~2~O",
            "私有",
            "照片",
            r"\frac{x}{2}",
        ] {
            assert!(md.contains(token), "{token} in {md}");
        }
        for token in ["bad()", "local.jpg", "private.txt"] {
            assert!(!md.contains(token), "{md}");
        }
    }

    #[test]
    fn copy_with_table_math_and_diagram() {
        let tmp = tempfile::tempdir().unwrap();
        let md = "# 结果\n\n**质量** 与 $x^2$。\n\n|名称|数值|\n|---|---:|\n|甲|12|\n\n~~~mermaid\nflowchart LR\nA-->B\n~~~\n\n<script>bad()</script>";
        let result = export(md.into(), tmp.path()).unwrap();
        assert_eq!(result.markdown, md);
        assert!(result.notes.is_empty(), "{:?}", result.notes);
        assert!(result.html.contains("data:image/png;base64,"));
        assert!(result.html.contains("<td style=\"border:1px"));
        assert!(!result.html.contains("<script>"));
        assert!(!result.html.contains("<html"));
        let back = import(&result.html).unwrap();
        assert!(back.resources.is_none());
        for token in [
            "# 结果",
            "**质量**",
            "$x^2$",
            "| 甲 | 12 |",
            "mermaid",
            "A-->B",
        ] {
            assert!(back.text.contains(token), "{token} in {}", back.text);
        }
    }
}
