use anyhow::Result;
use rabbit_markdown::{
    buffer::Buffer,
    convert::{
        self, Format,
        volumes::{self, Progress, Settings},
    },
    storage,
};
use std::fs;

fn options(format: Format) -> Settings {
    Settings {
        level: 1,
        kib: 64,
        ..Settings::new(format)
    }
}
const BOOK: &str = r"# **第一卷** {#first}

请参阅[后一次](#记录-1)和[资料][web]。边注[^注]。

## 记录

````markdown
# 代码中的标题
```
````

\[
# 模拟标题
\]

<!--
# 不要分卷
-->

# 第二卷

## 记录

[上一次](#记录)或[回到开头](#first)。

附录
====

[web]: https://example.org/research
[^注]: 注释中的 **说明**。
";

#[test]
fn plan_ignores_titles_inside_code_math_and_comments() -> Result<()> {
    let buf = Buffer::new(BOOK);
    let parts = volumes::plan(&buf, options(Format::Markdown), &Progress::default())?;
    let titles = parts.iter().map(|p| p.title.as_str()).collect::<Vec<_>>();
    assert_eq!(titles, ["第一卷", "第二卷", "附录"]);
    assert_eq!(parts[0].range.start, 0);
    assert_eq!(parts[0].first, 1);
    assert_eq!(parts[2].range.end, BOOK.len());
    assert_eq!(parts[2].last, BOOK.lines().count());
    assert!(BOOK[parts[2].range.clone()].starts_with("附录\n===="));
    for pair in parts.windows(2) {
        assert_eq!(pair[0].range.end, pair[1].range.start);
        assert_eq!(pair[0].last + 1, pair[1].first);
    }
    Ok(())
}

#[test]
fn html_links_across_volumes_and_missing_definitions_are_resolved() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let dir = tmp.path().join("新分卷");
    let book = BOOK.replace("# 模拟标题", "x = 3");
    let summary = volumes::export(
        &Buffer::new(book),
        tmp.path(),
        &dir,
        "a & <b>",
        options(Format::Html),
        &Progress::default(),
    )?;
    assert_eq!(summary.count, 3);
    let index = fs::read_to_string(&summary.index)?;
    assert!(index.contains("a &amp; &lt;b&gt;"));
    let html = |n: usize| fs::read_to_string(dir.join(format!("part-{n:05}.html")));
    let first = html(1)?;
    let first = percent_encoding::percent_decode_str(&first).decode_utf8()?;
    for s in [
        r#"href="part-00002.html#记录""#,
        "https://example.org/research",
        "注释中的",
        "下一卷",
        "index.html",
    ] {
        assert!(first.contains(s), "missing {s}:\n{first}");
    }
    let second = html(2)?;
    let second = percent_encoding::percent_decode_str(&second).decode_utf8()?;
    for s in [
        r#"href="part-00001.html#记录""#,
        r#"href="part-00001.html#first""#,
        r#"rel="prev""#,
        r#"rel="next""#,
    ] {
        assert!(second.contains(s), "missing {s}:\n{second}");
    }
    let back = convert::import(&dir.join("part-00001.html"))?.text;
    assert!(
        !back.contains("上一卷") && !back.contains("下一卷") && !back.contains("总目录"),
        "{back}"
    );
    Ok(())
}

#[test]
fn file_pages_and_piece_edits_reassemble_exactly() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let path = tmp.path().join("large.md");
    let mut source = String::from("# 实验\r\n");
    source.push_str(&"四字🌿中文 ABC 1234567890\r\n".repeat(97_000));
    source.push_str("```rs\r\n");
    source.push_str(&"fn f() {}\r\n".repeat(12000));
    source.push_str("```\r\n\r\n");
    source.push_str("| X | Y |\r\n|---|---|\r\n");
    source.push_str(&"| 1 | 2 |\r\n".repeat(8000));
    source.push_str("\r\n# 结尾\r\n无末尾换行");
    fs::write(&path, &source)?;
    let mut buf = storage::open(&path)?.buffer;
    let at = source.floor_char_boundary(512 * 1024 - 1);
    buf.splice(at..at, "😀补上");
    source.insert_str(at, "😀补上");
    let mut settings = options(Format::Markdown);
    settings.kib = 128;
    let progress = Progress::default();
    let plan = volumes::plan(&buf, settings, &progress)?;
    assert!(plan.len() > 12);
    for part in &plan {
        let text = &source[part.range.clone()];
        assert!(!text.starts_with('\n') && !text.ends_with('\r'));
        assert_eq!(text.matches("```").count() % 2, 0);
        if text.contains("| 1 | 2 |") {
            assert_eq!(text.matches("| 1 | 2 |").count(), 8000);
        }
        assert_eq!(part.last - part.first + 1, text.lines().count());
    }
    let dest = tmp.path().join("分卷");
    let result = volumes::export(&buf, tmp.path(), &dest, "测试", settings, &progress)?;
    assert_eq!(result.count, plan.len());
    let mut back = String::new();
    for i in 1..=result.count {
        back.push_str(&fs::read_to_string(dest.join(format!("part-{i:05}.md")))?);
    }
    assert!(
        source == back,
        "source bytes {}, output bytes {}",
        source.len(),
        back.len()
    );
    Ok(())
}

#[test]
fn cancellations_and_existing_outputs_are_untouched() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let buf = Buffer::new(BOOK);
    let out = tmp.path().join("不得覆盖");
    let export =
        |p: &Progress| volumes::export(&buf, tmp.path(), &out, "分卷", options(Format::Html), p);
    let progress = Progress::default();
    progress.cancel();
    assert!(export(&progress).is_err());
    assert_eq!(fs::read_dir(tmp.path())?.count(), 0);
    fs::create_dir(&out)?;
    fs::write(out.join("index.html"), "原文件")?;
    assert!(export(&Progress::default()).is_err());
    assert_eq!(fs::read_to_string(out.join("index.html"))?, "原文件");
    assert_eq!(fs::read_dir(tmp.path())?.count(), 1);
    Ok(())
}

#[test]
fn all_formatted_volumes_read_back_as_standalone_documents() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let doc = "# 方法\n\n数值 $x^2$，附说明[^计]。\n\n# 附录\n\n正文。\n\n[^计]: 单位为分钟。\n";
    for format in [Format::Word, Format::Pdf, Format::Latex, Format::Html] {
        let dest = tmp.path().join(format.extension());
        let result = volumes::export(
            &Buffer::new(doc),
            tmp.path(),
            &dest,
            "原文",
            options(format),
            &Progress::default(),
        )?;
        assert_eq!(result.count, 2);
        let read =
            |n: usize| convert::import(&dest.join(format!("part-{n:05}.{}", format.extension())));
        let first = read(1)?.text;
        assert!(
            first.contains("# 方法") && first.contains("x^2") && first.contains("单位为分钟"),
            "{format:?}: {first}"
        );
        let second = read(2)?.text;
        assert!(
            second.contains("# 附录") && second.contains("正文。"),
            "{format:?}: {second}"
        );
    }
    Ok(())
}

#[test]
fn automatic_volume_breaks_prefer_nearby_titles_and_avoid_a_tiny_tail() -> Result<()> {
    let mut doc = String::new();
    for k in 0..8 {
        let mut section = format!("# 章节 {k}\n\n");
        while section.len() + 16 < 32 * 1024 {
            section.push_str("测试段落。\n\n");
        }
        section.truncate((32 * 1024 - 2).min(section.len()));
        section.push_str(&"x".repeat(32 * 1024 - 2 - section.len()));
        section.push_str("\n\n");
        doc.push_str(&section);
    }
    doc.push_str("全文结束。\n");
    let settings = Settings {
        kib: 64,
        level: 0,
        ..Settings::new(Format::Markdown)
    };
    let parts = volumes::plan(&Buffer::new(&doc), settings, &Progress::default())?;
    assert_eq!(parts.len(), 4);
    for (i, part) in parts.iter().enumerate() {
        assert_eq!(part.range.start, i * 64 * 1024);
        assert_eq!(part.title, format!("章节 {}", 2 * i));
    }
    assert_eq!(parts.last().unwrap().range.end, doc.len());
    Ok(())
}

#[test]
fn metadata_stays_with_the_first_real_chapter() -> Result<()> {
    for title in ["# 第一章", "第一章\n======"] {
        let doc = format!("---\ntitle: 笔记\n---\n\n{title}\n\n正文。\n\n# 第二章\n");
        let parts = volumes::plan(
            &Buffer::new(&doc),
            options(Format::Markdown),
            &Progress::default(),
        )?;
        assert_eq!(parts.len(), 2);
        assert_eq!(parts[0].title, "第一章");
        assert!(doc[parts[0].range.clone()].starts_with("---\ntitle:"));
    }
    let rule = "---\n\n# 第一章\n\n内容。\n\n# 第二章\n";
    let parts = volumes::plan(
        &Buffer::new(rule),
        options(Format::Markdown),
        &Progress::default(),
    )?;
    assert_eq!(parts.last().unwrap().title, "第二章");
    Ok(())
}

#[test]
fn parallel_writers_keep_chapters_and_diagram_sources_separate() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let mut doc = String::new();
    for n in 1..=10 {
        doc.push_str(&format!("# 标题 {n}\n\n记录编号 {n:02}。\n\n"));
        if n % 3 == 1 {
            doc.push_str(&format!(
                "~~~mermaid\nflowchart LR\n A[输入 {n:02}] --> B[结果]\n~~~\n\n"
            ));
        }
    }
    let buf = Buffer::new(doc);
    for format in [Format::Html, Format::Latex, Format::Word, Format::Pdf] {
        let mut settings = options(format);
        settings.jobs = 4;
        let dest = tmp.path().join(format.extension());
        let r = volumes::export(
            &buf,
            tmp.path(),
            &dest,
            "并行排版",
            settings,
            &Progress::default(),
        )?;
        assert_eq!(r.count, 10);
        for n in 1..=r.count {
            let path = dest.join(format!("part-{n:05}.{}", format.extension()));
            let back = convert::import(&path)?.text;
            assert!(
                back.contains(&format!("记录编号 {n:02}。")),
                "{format:?}: {back}"
            );
            assert_eq!(back.matches("记录编号").count(), 1);
            if n % 3 == 1 {
                assert!(back.contains(&format!("输入 {n:02}")), "{format:?}: {back}");
            } else {
                assert!(!back.contains("mermaid"));
            }
        }
    }
    Ok(())
}

#[test]
fn job_limit_is_validated_before_export() {
    let mut s = Settings::new(Format::Pdf);
    for n in [0, 1, 8] {
        s.jobs = n;
        assert!(s.validate().is_ok());
    }
    s.jobs = 9;
    assert!(s.validate().is_err());
}
