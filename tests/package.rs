use anyhow::Result;
use rabbit_markdown::{
    convert::{
        self,
        job::{Job, Scope},
    },
    media,
};
use std::{
    fs,
    io::{Cursor, Write},
    path::Path,
};

fn package(path: &Path, parts: &[(&str, &[u8])]) -> Result<()> {
    let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for (name, data) in parts {
        writer.start_file(*name, zip::write::SimpleFileOptions::default())?;
        writer.write_all(data)?;
    }
    fs::write(path, writer.finish()?.into_inner())?;
    Ok(())
}
#[test]
fn epub_spine_chapter_links_and_internal_images_only() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let file = dir.path().join("读书.epub");
    let art = media::formula("a+b", true, false)?.png()?;
    fs::write(dir.path().join("private.png"), &art)?;
    package(&file,&[
        ("META-INF/container.xml",br#"<container><rootfiles><rootfile full-path="OPS/content.opf"/></rootfiles></container>"#),
        ("OPS/content.opf",r#"<package><metadata><title>测试书</title></metadata><manifest><item id="a" href="book/a.xhtml" media-type="application/xhtml+xml"/><item id="z" href="book/z.xhtml" media-type="application/xhtml+xml"/><item id="n" href="nav.xhtml" media-type="application/xhtml+xml" properties="nav"/></manifest><spine><itemref idref="n"/><itemref idref="z"/><itemref idref="a"/></spine></package>"#.as_bytes()),
        ("OPS/book/a.xhtml",r#"<html><body><h1 id="last">末章</h1><p>结束</p></body></html>"#.as_bytes()),
        ("OPS/book/z.xhtml",r#"<html><body><h1>开篇</h1><p>阅读<a href="a.xhtml#last">下一章</a></p><img alt="公式" src="../pics/%E5%9B%BE.png"/><img alt="外部说明" src="private.png"/><img alt="拒绝" src="../../../private.png"/></body></html>"#.as_bytes()),
        ("OPS/pics/图.png",&art)
    ])?;
    let imported = convert::import(&file)?;
    let md = &imported.text;
    assert!(md.starts_with("# 测试书\n\n## 开篇 {#epub-1}"), "{md}");
    assert!(
        md.contains("[下一章](#epub-2)") && md.contains("## 末章 {#epub-2}"),
        "{md}"
    );
    assert!(
        md.contains("![公式](rabbit-assets/") && md.contains("外部说明"),
        "{md}"
    );
    assert_eq!(md.matches("rabbit-assets").count(), 1);
    assert!(imported.notes.iter().any(|s| s.contains("2 处图片")));
    assert!(!dir.path().join("rabbit-assets").exists());
    let output = dir.path().join("副本").join("整理.md");
    fs::create_dir(output.parent().unwrap())?;
    Job::new(file, output.clone(), false)?.run(&Scope::All)?;
    assert_eq!(
        fs::read_dir(output.parent().unwrap().join("rabbit-assets"))?.count(),
        1
    );
    Ok(())
}
#[test]
fn csv_tsv_and_excel_separator_conventions() -> Result<()> {
    let dir = tempfile::tempdir()?;
    for (file, raw) in [
        (
            "实验.csv",
            "\u{feff}编号,备注,数量\r\n001,\"甲|乙\n第二行\",12.5\r\n",
        ),
        (
            "库存.csv",
            "sep=;\n编号;备注;数量\n001;\"甲|乙\n第二行\";12.5",
        ),
        (
            "库存.tsv",
            "编号\t备注\t数量\n001\t\"甲|乙\n第二行\"\t12.5\n",
        ),
    ] {
        let f = dir.path().join(file);
        fs::write(&f, raw)?;
        let md = convert::import(&f)?.text;
        assert_eq!(
            md,
            "| 编号 | 备注 | 数量 |\n| ---: | --- | ---: |\n| 001 | 甲\\|乙<br>第二行 | 12.5 |\n"
        );
    }
    Ok(())
}
#[test]
fn spreadsheet_styles_ranges_cached_values_and_hidden_sheets() -> Result<()> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let file = convert::import(&dir.join("cells.xlsx"))?;
    for key in [
        "# 实验进度",
        "# 人员",
        "00008",
        "2026-12-19 14:53:00",
        "36.67%",
        "15876.80",
        "`=D2*C2`",
        "核对\\|存档<br>下一行",
    ] {
        assert!(file.text.contains(key), "{key}: {}", file.text);
    }
    assert!(!file.text.contains("隐私") && !file.text.contains("不可公开"));
    assert!(file.notes.join("").contains("隐藏"));
    for (f, key) in [
        ("cached.xlsx", "| 中文 | 48 |"),
        ("legacy.xls", "| 梨子 | 33 |"),
        ("items.ods", "| 牛奶 | 128 |"),
    ] {
        let md = convert::import(&dir.join(f))?.text;
        assert!(md.contains(key) && !md.contains("41+7"), "{md}");
    }
    Ok(())
}

#[test]
fn opendocument_styles_nested_tables_titles_and_private_notes() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let file = dir.path().join("notes.odt");
    let body = r#"<document><styles><style name="bi"><text-properties font-weight="bold" font-style="italic"/></style></styles>
    <body><text><h outline-level="2">项目</h><p><span style-name="bi">重点</span></p>
    <table><table-header-rows><table-row><table-cell><p>状态</p></table-cell></table-row></table-header-rows>
    <table-row><table-cell><table><table-row><table-cell><p>内层</p></table-cell></table-row></table></table-cell></table-row></table>
    <annotation><p>隐藏</p></annotation></text></body></document>"#;
    package(&file, &[("content.xml", body.as_bytes())])?;
    let md = convert::import(&file)?.text;
    assert!(
        md.starts_with("## 项目\n\n***重点***\n\n| 状态 |") && !md.contains("隐藏"),
        "{md}"
    );
    assert_eq!(md.matches("内层").count(), 1);
    let file = dir.path().join("slides.odp");
    let slides = r#"<document><body><presentation>
      <page><frame class="title"><text-box><p>第一张</p></text-box></frame><frame><text-box><p>可见</p></text-box></frame><notes><p>私人</p></notes></page>
      <page visibility="hidden"><p>隐藏页</p></page>
      <page><p>第二张</p></page></presentation></body></document>"#;
    package(&file, &[("content.xml", slides.as_bytes())])?;
    let md = convert::import(&file)?.text;
    assert_eq!(md, "# 第一张\n\n可见\n\n# 第 2 页\n\n第二张\n");
    Ok(())
}

#[test]
fn powerpoint_uses_relationship_order_relative_list_levels_and_visibility() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let file = dir.path().join("slides.pptm");
    let deck = r#"<presentation xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><sldIdLst><sldId id="205" r:id="r2"/><sldId id="201" r:id="r1"/></sldIdLst></presentation>"#;
    let rel = r#"<Relationships><Relationship Id="r1" Target="slides/b.xml"/><Relationship Id="r2" Target="slides/a.xml"/></Relationships>"#;
    let slide = r#"<sld><cSld><spTree>
    <sp><nvSpPr><ph type="title"/></nvSpPr><txBody><p><r><t>计划</t></r></p></txBody></sp>
    <sp><txBody><p><r><t>内容</t></r></p><p><pPr lvl="2"/><r><t>任务</t></r></p><p><pPr lvl="4"/><r><t>细分</t></r></p></txBody></sp>
    <grpSp><nvGrpSpPr><cNvPr hidden="1"/></nvGrpSpPr><sp><txBody><p><r><t>批注草稿</t></r></p></txBody></sp></grpSp>
    </spTree></cSld></sld>"#;
    package(
        &file,
        &[
            ("ppt/presentation.xml", deck.as_bytes()),
            ("ppt/_rels/presentation.xml.rels", rel.as_bytes()),
            ("ppt/slides/a.xml", slide.as_bytes()),
            ("ppt/slides/b.xml", br#"<sld show="0"/>"#),
            ("ppt/notesSlides/notesSlide1.xml", "不要导入".as_bytes()),
            ("ppt/vbaProject.bin", b"ignore"),
        ],
    )?;
    let md = convert::import(&file)?.text;
    assert_eq!(md, "# 计划\n\n内容\n\n- 任务\n    - 细分\n");
    Ok(())
}

#[test]
fn two_page_fax_keeps_local_proofs_in_page_order() -> Result<()> {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/paper.tif");
    let dest = tempfile::tempdir()?;
    let target = dest.path().join("识别.md");
    Job::new(source, target.clone(), false)?.run(&Scope::All)?;
    let md = fs::read_to_string(&target)?;
    let (one, two) = md.split_once("第 1 页").expect("first page reference");
    assert!(
        one.contains("123456") && two.contains("987654") && two.contains("第 2 页"),
        "{md}"
    );
    assert_eq!(fs::read_dir(dest.path().join("rabbit-assets"))?.count(), 2);
    Ok(())
}
