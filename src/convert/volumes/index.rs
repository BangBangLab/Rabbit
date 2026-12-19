use super::super::html::escape;
use super::*;

/// All paths are generated locally. Never use a heading as a filename.
pub(super) fn write(path: &Path, title: &str, format: Format, parts: &[Part]) -> Result<()> {
    storage::atomic_write(path, None, |w| {
        let name = escape(if title.trim().is_empty() {
            "我的文稿"
        } else {
            title.trim()
        });
        writeln!(
            w,
            r#"<!doctype html>
<html lang="zh-CN"><head><meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<meta name="referrer" content="no-referrer">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src 'unsafe-inline'; base-uri 'none'; form-action 'none'">
<title>{name} · 总目录</title><style>{}</style></head>
<body><header><p class="brand"><span aria-hidden="true">R</span> Rabbit</p>
<h1>{name}</h1>
<p class="summary">分卷目录　{}　·　共 {} 卷</p></header>
<main><ol>"#,
            include_str!("../../../assets/volumes.css"),
            format.label(),
            parts.len()
        )?;
        for (i, part) in parts.iter().enumerate() {
            let key = filename(i, format);
            let name = if part.title.is_empty() {
                format!("第 {} 卷", i + 1)
            } else {
                escape(&part.title)
            };
            let range = if part.first == part.last {
                format!("第 {} 行", part.first)
            } else {
                format!("第 {} – {} 行", part.first, part.last)
            };
            writeln!(
                w,
                r#"<li><a href="{key}"><span class="n">{:02}</span><strong>{name}</strong><span class="range">{range}</span><span aria-hidden="true">↗</span></a></li>"#,
                i + 1
            )?;
        }
        writeln!(
            w,
            "</ol></main><footer>行号对应分卷时的 Markdown 原文。请将目录和各卷文件一起移动。</footer></body></html>"
        )?;
        Ok(())
    })?;
    Ok(())
}
