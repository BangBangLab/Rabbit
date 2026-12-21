//! Contents are live fields, links and tagged rows in the target formats.
use anyhow::Result;
use rabbit_markdown::{
    buffer::Buffer,
    convert::{
        self, Format,
        pdf::{self, Paper, PdfImport, PdfMode, PdfSettings, PdfSource},
    },
    syntax,
};
use std::{fmt::Write as _, fs, io::Read as _};

const GUIDE: &str = include_str!("../docs/examples/城市里的自然观察.md");
const FORMATS: [Format; 4] = [Format::Pdf, Format::Word, Format::Html, Format::Latex];

#[test]
fn contents_roundtrip_and_target_semantics() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let source = GUIDE.replace("\r\n", "\n");
    for format in FORMATS {
        let path = tmp.path().join(format!("guide.{}", format.extension()));
        let notes = convert::export(&source, tmp.path(), &path, format)?;
        assert!(notes.is_empty(), "{format:?}: {notes:?}");
        assert_eq!(convert::import(&path)?.text, source, "{format:?}");
        match format {
            Format::Html => {
                let body = fs::read_to_string(path)?;
                let nav = body
                    .split_once(r#"<nav role="doc-toc""#)
                    .unwrap()
                    .1
                    .split_once("</nav>")
                    .unwrap()
                    .0;
                assert_eq!(nav.matches("<a href=").count(), 9);
                for id in ["birds", "上午记录", "上午记录-1"] {
                    assert!(nav.contains(&format!("href=\"#{id}\"")));
                    assert!(body.contains(&format!("id=\"{id}\"")));
                }
                assert!(!nav.contains("代码里的标题"));
            }
            Format::Word => {
                let mut zip = zip::ZipArchive::new(fs::File::open(path)?)?;
                let mut body = String::new();
                zip.by_name("word/document.xml")?
                    .read_to_string(&mut body)?;
                let (start, rest) = body.split_once(r#" TOC \o "1-6" \h \z \u "#).unwrap();
                assert!(start.contains("城市里的自然观察"));
                let (toc, after) = rest.split_once("</w:sdt>").unwrap();
                assert_eq!(toc.matches("<w:hyperlink ").count(), 9);
                assert!(toc.contains("w:anchor=\"birds\""));
                assert!(after.contains("认识身边的鸟"));
            }
            Format::Latex => {
                let body = fs::read_to_string(path)?;
                assert_eq!(body.matches(r"\tableofcontents").count(), 1);
                assert!(body.contains(r"\section{城市里的自然观察}"));
                assert!(body.contains(r"\paragraph{采样方法}"));
                assert_eq!(body.matches(r"\label{rabbit-").count(), 9);
            }
            Format::Pdf => {
                let doc = lopdf::Document::load(&path)?;
                let pages = doc.get_pages();
                assert_eq!(pages.len(), 2);
                let count = |key: &[u8]| {
                    doc.objects
                        .values()
                        .filter(|obj| {
                            obj.as_dict()
                                .ok()
                                .and_then(|d| d.get(b"S").ok())
                                .and_then(|s| s.as_name().ok())
                                == Some(key)
                        })
                        .count()
                };
                assert_eq!(count(b"TOCI"), 9);
                assert_eq!(count(b"TOC"), 1);
                assert!(doc.get_page_annotations(pages[&1])?.len() >= 10);
                let source = PdfSource::open(&path)?;
                let second = source
                    .import(
                        &path,
                        &PdfImport {
                            pages: "2".into(),
                            mode: PdfMode::Text,
                        },
                    )?
                    .text;
                assert!(second.contains("### 上午记录 {#上午记录-1}"), "{second}");
                assert!(!second.contains("](#birds)"), "{second}");
            }
            Format::Markdown => unreachable!(),
        }
    }
    Ok(())
}

#[test]
fn pdf_preview_and_default_export_prepare_the_same_document() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let markdown = "# 标题\n\n[TOC]\n\n## 公式\n\n\\( x^2 \\)\n\n![缺图](absent.png)\n";
    let path = dir.path().join("默认.pdf");
    let notes = convert::export(markdown, dir.path(), &path, Format::Pdf)?;
    let preview = pdf::compose(&Buffer::new(markdown), dir.path(), PdfSettings::default())?;
    assert!(!notes.is_empty());
    assert_eq!(preview.notes, notes);
    let other = dir.path().join("预览.pdf");
    preview.save(&other, None)?;
    assert_eq!(fs::read(&other)?, *preview.bytes);
    assert_eq!(convert::import(&path)?.text, convert::import(&other)?.text);
    Ok(())
}

#[test]
fn contents_on_multiple_pages_restore_a_single_marker() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let mut md = String::from("[TOC]\n\n");
    for i in 1..=80 {
        writeln!(md, "## 实验 {i}\n\n第 {i} 组样本。\n")?;
    }
    md.pop();
    let path = tmp.path().join("paper.pdf");
    let rendered = pdf::compose(
        &Buffer::new(&md),
        tmp.path(),
        PdfSettings {
            paper: Paper::A5,
            ..Default::default()
        },
    )?;
    assert!(rendered.notes.is_empty());
    rendered.save(&path, None)?;
    let doc = lopdf::Document::load(&path)?;
    let toc = doc.get_toc()?;
    assert_eq!(toc.toc.len(), 80);
    let pages = doc.get_pages();
    assert!(toc.toc[0].page >= 3);
    for page in 1..=2 {
        assert!(doc.get_page_annotations(pages[&page])?.len() >= 10);
    }
    let text = convert::import(&path)?.text;
    assert_eq!(text, md);
    Ok(())
}

#[test]
fn explicit_contents_and_plain_lists_stay_distinct() -> Result<()> {
    for yes in ["[toc]", "   [[ToC]]   ", "[TOC]\t"] {
        assert!(syntax::contents(yes));
    }
    for no in [
        r"\[TOC]",
        "    [toc]",
        "\t[TOC]",
        "[TOC](#chapter)",
        "`[TOC]`",
        "- [toc]",
    ] {
        assert!(!syntax::contents(no));
    }
    let fenced = "```markdown\n[TOC]\n# 不是真正的标题\n```\n";
    assert_eq!(convert::normalize(fenced), fenced);
    let tmp = tempfile::tempdir()?;
    let source = "# 正文\n[[TOC]]\n第一段。\n\n- [普通列表](#正文)\n\n[ToC]\n\n## 末尾\n";
    for format in FORMATS {
        let path = tmp.path().join(format!("test.{}", format.extension()));
        convert::export(source, tmp.path(), &path, format)?;
        let text = convert::import(&path)?.text;
        assert_eq!(text.matches("[TOC]").count(), 2, "{format:?}: {text}");
        assert!(text.contains("- [普通列表](#正文)"), "{format:?}: {text}");
        assert!(text.contains("第一段。"));
    }
    Ok(())
}

#[test]
fn explicit_ids_can_reserve_duplicate_heading_numbers() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let path = tmp.path().join("chapter.html");
    fs::write(
        &path,
        r#"<h1 id="x">X</h1><h2 id="x-1">Custom</h2><h2 id="x-3">X</h2><h2 id="x-2">X</h2><h2 id="x-4">X</h2>"#,
    )?;
    let text = convert::import(&path)?.text;
    assert_eq!(
        text,
        "# X\n\n## Custom {#x-1}\n\n## X {#x-3}\n\n## X\n\n## X\n"
    );
    Ok(())
}
