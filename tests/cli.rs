use std::{
    fs,
    path::Path,
    process::{Command, Output},
};

fn run(dir: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_rabbit-cli"))
        .current_dir(dir)
        .args(args)
        .output()
        .unwrap()
}

#[test]
fn invalid_options_are_reported_before_opening_sources_or_creating_output() -> anyhow::Result<()> {
    let directory = tempfile::tempdir()?;
    let cases: &[(&[&str], &str)] = &[
        (
            &[
                "convert",
                "missing.md",
                "out.md",
                "--lines",
                "1:2",
                "--section",
                "重复",
            ],
            "请只指定一个导出范围",
        ),
        (
            &["batch", "missing", "out", "???", "--jobs", "9"],
            "并行任务数应为 0 至 8",
        ),
        (
            &["split", "missing.md", "out", "html", "--paper", "A4"],
            "仅适用于 PDF 输出",
        ),
        (
            &["bundle", "missing.md", "out.md", "--invalid"],
            "未知打包参数",
        ),
    ];
    for &(args, expected) in cases {
        let result = run(directory.path(), args);
        let stderr = String::from_utf8_lossy(&result.stderr);
        assert!(
            !result.status.success() && stderr.contains(expected),
            "{args:?}: {stderr}"
        );
    }
    assert_eq!(fs::read_dir(directory.path())?.count(), 0);
    Ok(())
}

#[test]
fn an_unavailable_ocr_model_preserves_the_page_and_reports_the_failure() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let d = dir.path();
    fs::write(d.join("样本.md"), "# 工作计划\n\n请于周五前完成。\n")?;
    assert!(run(d, &["convert", "样本.md", "样本.pdf"]).status.success());
    let out = Command::new(env!("CARGO_BIN_EXE_rabbit-cli"))
        .current_dir(d)
        .env("RABBIT_MODEL_DIR", d.join("not-present"))
        .args(["convert", "样本.pdf", "摘录.md", "--pdf-mode", "ocr"])
        .output()?;
    let notes = String::from_utf8_lossy(&out.stderr);
    assert!(
        out.status.success() && notes.contains("模型加载失败"),
        "{notes}"
    );
    let md = fs::read_to_string(d.join("摘录.md"))?;
    let name = md
        .trim()
        .strip_prefix("![PDF 第 1 页](")
        .unwrap()
        .strip_suffix(')')
        .unwrap();
    assert!(d.join(name).is_file(), "{md}");
    Ok(())
}

#[test]
fn direct_cli_sections_lines_and_overwrite_safety() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let d = dir.path();
    let src = "# 文稿\r\n\r\n## 章节\r\n内容\r\n### 子标题\r\n正文\r\n## 结束\r\n";
    fs::write(d.join("source.md"), src)?;
    let call = |args: &[&str]| run(d, args).status.success();
    assert!(call(&[
        "convert",
        "source.md",
        "part.md",
        "--section",
        "章节"
    ]));
    assert_eq!(
        fs::read_to_string(d.join("part.md"))?,
        "## 章节\r\n内容\r\n### 子标题\r\n正文\r\n"
    );
    assert!(!call(&["convert", "source.md", "part.md"]));
    assert!(call(&[
        "convert",
        "source.md",
        "part.md",
        "--force",
        "--lines",
        "3:4"
    ]));
    assert_eq!(
        fs::read_to_string(d.join("part.md"))?,
        "## 章节\r\n内容\r\n"
    );
    assert!(!call(&[
        "convert",
        "source.md",
        "part.md",
        "--force",
        "--lines",
        "0:1"
    ]));
    assert!(!call(&["convert", "source.md", "source.md", "--force"]));
    assert_eq!(fs::read_to_string(d.join("source.md"))?, src);
    assert!(!call(&[
        "convert",
        "source.md",
        "part.md",
        "--not-an-option"
    ]));
    assert!(call(&[
        "convert",
        "source.md",
        "part.html",
        "--lines",
        "3:5"
    ]));
    assert!(fs::read_to_string(d.join("part.html"))?.contains("子标题"));
    Ok(())
}

#[test]
fn pdf_input_pages_retain_document_order_and_reject_wrong_file_types() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let d = dir.path();
    fs::write(
        d.join("in.md"),
        "# First page\n\nOne sample.\n\n# Second page\n\nTwo items.\n\n# Third page\n\nThree answers.\n",
    )?;
    let o = run(d, &["convert", "in.md", "input.pdf", "--chapters"]);
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    for extra in ["--pages", "--pdf-mode"] {
        let o = run(
            d,
            &[
                "convert",
                "in.md",
                "invalid.html",
                extra,
                if extra == "--pages" { "2" } else { "text" },
            ],
        );
        assert!(!o.status.success());
        assert!(!d.join("invalid.html").exists());
    }
    for pages in ["0", "4", "3-1", "1,,3", ""] {
        let o = run(d, &["convert", "input.pdf", "bad.md", "--pages", pages]);
        assert!(!o.status.success());
        assert!(!d.join("bad.md").exists());
    }
    let o = run(
        d,
        &[
            "convert",
            "input.pdf",
            "selected.md",
            "--pdf-mode",
            "text",
            "--pages",
            "3, 1,3",
        ],
    );
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let s = fs::read_to_string(d.join("selected.md"))?;
    assert!(
        s.starts_with("# First page") && s.contains("# Third page") && !s.contains("Second page"),
        "{s}"
    );
    assert_eq!(s.matches("Three answers.").count(), 1, "{s}");
    Ok(())
}

#[test]
fn custom_pdf_arguments_and_invalid_settings() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let d = dir.path();
    fs::write(d.join("章.md"), "# 一\n\n正文。\n\n# 二\n\n结束。\n")?;
    let call = |args: &[&str]| run(d, args).status.success();
    assert!(!call(&[
        "convert",
        "章.md",
        "错误.pdf",
        "--margin-mm",
        "49"
    ]));
    assert!(!call(&["convert", "章.md", "错误.html", "--landscape"]));
    assert!(!d.join("错误.pdf").exists() && !d.join("错误.html").exists());
    assert!(call(&[
        "convert",
        "章.md",
        "横向.pdf",
        "--landscape",
        "--paper",
        "letter",
        "--header",
        "--font-pt",
        "13",
        "--margin-mm",
        "25",
        "--no-page-numbers",
        "--chapters"
    ]));
    let doc = lopdf::Document::load(d.join("横向.pdf"))?;
    assert_eq!(doc.get_pages().len(), 2);
    let text = doc.extract_text(&[1, 2])?;
    assert!(!text.contains("1 / 2"));
    let md = rabbit_markdown::convert::import(&d.join("横向.pdf"))?.text;
    assert_eq!(md.trim(), fs::read_to_string(d.join("章.md"))?.trim());
    Ok(())
}
#[test]
fn batch_converts_mixed_documents_without_clobbering_and_reports_failures() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let d = dir.path();
    let input = d.join("源目录");
    let output = d.join("目标");
    fs::create_dir(&input)?;
    fs::create_dir(&output)?;
    fs::write(input.join("同名.html"), "<h1>第一份</h1>")?;
    fs::write(input.join("同名.tex"), r"\section{第二份}")?;
    fs::write(input.join("~$临时文档.docx"), "")?;
    fs::write(input.join("其他格式.bin"), "")?;
    fs::write(output.join("同名.md"), "不要覆盖")?;
    let args = ["batch", "源目录", "目标", "md"];
    let response = run(d, &args);
    assert!(
        response.status.success(),
        "{}",
        String::from_utf8_lossy(&response.stderr)
    );
    assert_eq!(fs::read_to_string(output.join("同名.md"))?, "不要覆盖");
    assert_eq!(
        fs::read_to_string(output.join("同名-2.md"))?.trim(),
        "# 第一份"
    );
    assert_eq!(
        fs::read_to_string(output.join("同名-3.md"))?.trim(),
        "# 第二份"
    );
    assert_eq!(fs::read_dir(&output)?.count(), 3);
    fs::write(input.join("损坏.pdf"), "不是 PDF")?;
    let response = run(d, &args);
    assert!(!response.status.success());
    assert_eq!(fs::read_dir(output)?.count(), 5);
    Ok(())
}

#[test]
fn batch_and_book_exports_apply_pdf_options_and_preserve_order() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let d = dir.path();
    fs::create_dir(d.join("notes"))?;
    for i in 0..8 {
        fs::write(
            d.join(format!("notes/note-{i}.md")),
            format!("# 标题 {i}\n\n第一页。\n\n# 下一节 {i}\n\n第二页。\n"),
        )?;
    }
    let response = run(
        d,
        &[
            "batch",
            "notes",
            "print",
            "pdf",
            "--paper",
            "A5",
            "--landscape",
            "--chapters",
            "--jobs",
            "4",
        ],
    );
    assert!(
        response.status.success(),
        "{}",
        String::from_utf8_lossy(&response.stderr)
    );
    let out = String::from_utf8(response.stdout)?;
    let names = out
        .lines()
        .take(8)
        .enumerate()
        .all(|(i, s)| s.contains(&format!("note-{i}.pdf")));
    assert!(names, "{out}");
    let check = |name: &str, count| -> anyhow::Result<()> {
        let pdf = lopdf::Document::load(d.join(name))?;
        let pages = pdf.get_pages();
        assert_eq!(pages.len(), count);
        let page = pdf.get_object(pages[&1])?.as_dict()?;
        let bb = page.get(b"MediaBox")?.as_array()?;
        assert!((bb[2].as_float()? - 595.28).abs() < 1. && (bb[3].as_float()? - 419.53).abs() < 1.);
        Ok(())
    };
    check("print/note-0.pdf", 2)?;
    let response = run(
        d,
        &[
            "batch",
            "print",
            "read",
            "md",
            "--pages",
            "2",
            "--pdf-mode",
            "text",
            "--jobs",
            "3",
        ],
    );
    assert!(
        response.status.success(),
        "{}",
        String::from_utf8_lossy(&response.stderr)
    );
    for i in 0..8 {
        let back = fs::read_to_string(d.join(format!("read/note-{i}.md")))?;
        assert!(
            back.contains(&format!("下一节 {i}")) && !back.contains("第一页"),
            "{back}"
        );
    }
    assert!(
        run(
            d,
            &[
                "split",
                "print/note-0.pdf",
                "vols",
                "pdf",
                "--pages",
                "2",
                "--paper",
                "a5",
                "--landscape",
                "--jobs",
                "1"
            ]
        )
        .status
        .success()
    );
    check("vols/part-00001.pdf", 1)?;
    for args in [
        ["batch", "notes", "invalid", "html", "--jobs", "9"],
        ["batch", "notes", "invalid", "pdf", "--jobs", "bad"],
        [
            "split",
            "notes/note-0.md",
            "invalid",
            "tex",
            "--paper",
            "A5",
        ],
        ["split", "notes/note-0.md", "invalid", "md", "--pages", "2"],
    ] {
        assert!(!run(d, &args).status.success());
    }
    assert!(!d.join("invalid").exists());
    Ok(())
}

#[test]
fn bundle_lists_validates_and_never_overwrites_by_default() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let p = dir.path();
    fs::write(
        p.join("图 1.png"),
        rabbit_markdown::media::formula("z", false, false)?.png()?,
    )?;
    fs::write(p.join("文稿.md"), "![a](图%201.png)\n\n![b](missing.png)")?;
    let args = ["bundle", "文稿.md", "图片包.zip"];
    let with = |flag: &str| run(p, &[args[0], args[1], args[2], flag]);
    let list = with("--list");
    assert!(list.status.success());
    assert!(String::from_utf8_lossy(&list.stdout).contains("图 1.png"));
    assert!(!with("--strict").status.success());
    assert!(!p.join("图片包.zip").exists());
    assert!(run(p, &args).status.success());
    assert!(!run(p, &args).status.success());
    assert!(with("--force").status.success());
    let zip = zip::ZipArchive::new(fs::File::open(p.join("图片包.zip"))?)?;
    assert_eq!(zip.len(), 2);
    Ok(())
}
