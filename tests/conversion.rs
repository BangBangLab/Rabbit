use rabbit_markdown::{
    convert::{self, Format},
    media,
};
use std::io::Read;
use tempfile::tempdir;

const DOC: &str = r#"# 研究笔记

中文段落包含 **重点**、*示例* 和 `inline`。This is searchable text.

## 数学与图表

我们使用 $E=mc^2$ 和 \(\alpha+\beta\)。

\[
\frac{1}{2}+\sqrt{x}
\]

```mermaid
flowchart LR
    A[开始] --> B[结束]
```

- [x] 第一项
- [ ] 下一项

| 项目 | 数值 |
|---|---|
| 苹果 | 25 |
"#;
#[test]
fn standalone_media() -> anyhow::Result<()> {
    for tex in [
        r"\int_0^1 x^n\,dx = \frac{1}{n+1}",
        r"E=mc^2",
        r"\sqrt{a^2+b^2}",
        r"\begin{pmatrix}1&2\\3&4\end{pmatrix}",
    ] {
        let a = media::formula(tex, true, false)?;
        assert!(
            a.width > 5 && a.height > 5 && a.pixels.as_chunks::<4>().0.iter().any(|c| c[3] > 0)
        );
    }
    for source in [
        "flowchart LR\nA[开始] --> B(完成)",
        "sequenceDiagram\n甲->>乙: 你好",
        "pie\n\"A\": 30\n\"B\": 70",
    ] {
        let art = media::diagram(source, false)?;
        assert!(art.width > 10 && art.height > 10 && art.png()?.len() > 1000);
    }
    Ok(())
}
#[test]
fn docx_contains_native_math_table_and_embedded_diagram() -> anyhow::Result<()> {
    let d = tempdir()?;
    let target = d.path().join("测试.docx");
    std::fs::write(
        d.path().join("inline.png"),
        media::formula("a+b", true, false)?.png()?,
    )?;
    let notes = convert::export(
        &format!("{DOC}\n![实际插图](inline.png)\n"),
        d.path(),
        &target,
        Format::Word,
    )?;
    println!("Word notes {notes:?}");
    let mut archive = zip::ZipArchive::new(std::fs::File::open(&target)?)?;
    let mut xml = String::new();
    archive
        .by_name("word/document.xml")?
        .read_to_string(&mut xml)?;
    assert!(xml.contains("<w:tbl>"));
    assert!(xml.contains("<m:oMath"));
    assert!(
        archive
            .file_names()
            .any(|s| s.starts_with("word/media/") && s.ends_with("png"))
    );
    let imported = convert::import(&target)?;
    let md = &imported.text;
    assert!(md.contains("中文段落") && md.contains("苹果"));
    assert!(
        md.contains("\n## 数学与图表")
            && md.contains("- [x] 第一项")
            && md.contains("- [ ] 下一项"),
        "{md}"
    );
    assert!(
        !md.contains("<!-- footer")
            && !md.contains("data:image/")
            && md.contains("](rabbit-assets/image-"),
        "{md}"
    );
    assert!(
        md.contains("```mermaid") && md.contains("A[开始] --> B[结束]"),
        "{md}"
    );
    assert!(!d.path().join("rabbit-assets").exists());
    let saved = tempdir()?;
    let dest = saved.path().join("回读.md");
    convert::export(md, imported.base(&target), &dest, Format::Markdown)?;
    let png = std::fs::read_dir(saved.path().join("rabbit-assets"))?
        .next()
        .unwrap()?
        .path();
    assert!(image::open(png)?.width() > 10);
    Ok(())
}
#[test]
fn pdf_is_searchable_and_reopens() -> anyhow::Result<()> {
    if media::font_path(media::Face::Body).is_none() {
        return Ok(());
    }
    let d = tempdir()?;
    let target = d.path().join("测试.pdf");
    convert::export(&DOC.repeat(4), d.path(), &target, Format::Pdf)?;
    let pdf = pdf_extract::Document::load(&target)?;
    assert!(pdf.get_pages().len() >= 2);
    let md = convert::import(&target)?.text;
    println!("{}", md.chars().take(400).collect::<String>());
    assert!(md.contains("searchable text"));
    assert!(
        md.contains("## 数学与图表") && md.contains("- [x] 第一项") && md.contains("| 苹果 | 25 |"),
        "{md}"
    );
    assert!(
        md.contains("```mermaid") && md.contains("$E=mc^2$") && md.contains(r"\frac{1}{2}"),
        "{md}"
    );
    assert!(pdf.catalog()?.has(b"Outlines") && pdf.catalog()?.has(b"StructTreeRoot"));
    if cfg!(windows) {
        assert!(md.contains("中文段落"));
    }
    Ok(())
}
#[test]
fn latex_roundtrip_and_no_macro_execution() -> anyhow::Result<()> {
    let d = tempdir()?;
    let target = d.path().join("测试.tex");
    convert::export(DOC, d.path(), &target, Format::Latex)?;
    let tex = std::fs::read_to_string(&target)?;
    assert!(tex.contains(r"\section*{研究笔记}"));
    assert!(tex.contains(r"\frac{1}{2}"));
    assert!(tex.contains(r"\includegraphics"));
    let md = convert::import(&target)?.text;
    assert!(md.contains("## 数学与图表") && md.contains("**重点**") && md.contains("苹果"));
    assert!(md.contains("- [x] 第一项"));
    assert!(
        md.contains("```mermaid") && md.contains("A[开始] --> B[结束]"),
        "{md}"
    );
    std::fs::write(
        &target,
        r"\title{导入测试}\begin{document}\maketitle\section{第一章}\textbf{复杂的\emph{内容}}\begin{enumerate}\item 一\item 二\end{enumerate}\input{other}\end{document}",
    )?;
    let md = convert::import(&target)?.text;
    assert!(md.contains("# 导入测试") && md.contains("**复杂的*内容***"));
    assert!(md.contains("1. 一") && md.contains("2. 二") && md.contains(r"\input{other}"));
    Ok(())
}
#[test]
fn html_roundtrip_and_escaping() -> anyhow::Result<()> {
    let d = tempdir()?;
    let target = d.path().join("测试.html");
    convert::export(
        &format!("{DOC}\n<script>alert(1)</script>"),
        d.path(),
        &target,
        Format::Html,
    )?;
    let html = std::fs::read_to_string(&target)?;
    assert!(!html.contains("<script>"));
    assert!(html.contains("data:image/png"));
    let md = convert::import(&target)?.text;
    assert!(
        md.contains("```mermaid") && md.contains("A[开始] --> B[结束]") && md.contains("$E=mc^2$"),
        "{}",
        md.chars().take(300).collect::<String>()
    );
    assert!(
        md.contains("- [x] 第一项") && md.contains("- [ ] 下一项"),
        "{md}"
    );
    std::fs::write(
        &target,
        "<h1>题目</h1><p><strong>正文</strong></p><script>ignore</script>",
    )?;
    let md = convert::import(&target)?.text;
    assert!(md.starts_with("# 题目") && md.contains("**正文**") && !md.contains("ignore"));
    Ok(())
}
#[test]
fn tagged_pdf_recovers_code_links_and_images() -> anyhow::Result<()> {
    if media::font_path(media::Face::Body).is_none() {
        return Ok(());
    }
    let dir = tempdir()?;
    let path = dir.path().join("links.pdf");
    let image = media::formula("x+y", true, false)?.png()?;
    std::fs::write(dir.path().join("input.png"), image)?;
    let source = r#"# 主题

[网址](https://example.com) 与 [下一节](#结束)

![示例](input.png)

```rust
fn main() {
    let hello = "你好世界";
}
```

> 一段引用

## 结束
"#;
    convert::export(source, dir.path(), &path, Format::Pdf)?;
    let pdf = pdf_extract::Document::load(&path)?;
    let annotations = pdf.get_page_annotations(pdf.get_pages()[&1])?;
    assert_eq!(annotations.len(), 2);
    let mut md = convert::import(&path)?;
    assert!(
        md.text.contains("[网址](https://example.com)") && md.text.contains("[下一节](#结束)"),
        "{}",
        md.text
    );
    assert!(
        md.text.contains("![示例](rabbit-assets/image-"),
        "{}",
        md.text
    );
    assert!(md.resources.take().is_some());
    assert!(
        md.text.contains("    let hello = \"你好世界\";"),
        "{}",
        md.text
    );
    assert!(md.text.contains("> 一段引用"), "{}", md.text);
    Ok(())
}
#[test]
fn scanned_pdf_and_image_recover_chinese_text_offline() -> anyhow::Result<()> {
    if !cfg!(windows) && media::font_path(media::Face::Body).is_none() {
        return Ok(());
    }
    let input = tempdir()?;
    let dir = input.path();
    let png = media::svg(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="980" height="570">
<rect width="980" height="570" fill="white"/>
<g fill="black" font-family="Microsoft YaHei, Noto Sans CJK SC, sans-serif">
<text x="62" y="110" font-size="55">项目工作记录</text>
<text x="62" y="225" font-size="34">今天的主要任务是整理研究资料。</text>
<text x="62" y="300" font-size="34">请在周五之前提交报告。</text>
<text x="62" y="375" font-size="34">会议室编号 123456</text>
<text x="62" y="460" font-size="34">Rabbit Markdown</text>
</g></svg>"#,
        1.,
    )?
    .png()?;
    let source = dir.join("scan.png");
    std::fs::write(&source, &png)?;
    let image = convert::import(&source)?;
    println!("image OCR\n{}", image.text);
    if cfg!(windows) {
        assert!(
            image.text.contains("工作记录") && image.text.contains("整理研究资料"),
            "{}",
            image.text
        );
    }
    assert!(
        image.text.contains("123456") && image.text.contains("Rabbit"),
        "{}",
        image.text
    );
    let target = dir.join("扫描件.pdf");
    convert::export("![原始扫描](scan.png)\n", dir, &target, Format::Pdf)?;
    let imported = convert::import(&target)?;
    println!("PDF OCR\n{}", imported.text);
    assert!(
        imported.text.contains("123456") && imported.text.contains("Rabbit"),
        "{}",
        imported.text
    );
    assert!(imported.text.contains("[核对扫描原图") && !imported.text.contains("![核对扫描原图"));
    assert!(imported.notes.iter().any(|s| s.contains("识别")));
    assert!(imported.resources.is_some());
    let dest = tempdir()?;
    convert::export(
        &imported.text,
        imported.base(&target),
        &dest.path().join("结果.md"),
        Format::Markdown,
    )?;
    assert!(dest.path().join("rabbit-assets").is_dir());
    assert_eq!(std::fs::read(&source)?, png);
    Ok(())
}
#[test]
fn html_scientific_notes_and_rich_import() -> anyhow::Result<()> {
    let dir = tempdir()?;
    let path = dir.path().join("数学笔记.html");
    let src = r#"# 科学 <试验> & 书写

[重复章节](#图表-1) • [显式锚点](#a)

## 图表

==重点== H~2~O 10^2^ 及 \(x^2\) 与 `==代码==`。

```math
\begin{bmatrix}a&b\\c&d\end{bmatrix}
```

## 图表

## 引用 {#a onclick=alert(1)}

[危险链接](javascript:abc) <script>evil()</script>
"#;
    let notes = convert::export(src, dir.path(), &path, Format::Html)?;
    assert!(notes.is_empty(), "{notes:?}");
    let html = std::fs::read_to_string(&path)?;
    for part in [
        r#"id="图表""#,
        r#"id="图表-1""#,
        r#"id="a""#,
        "<mark>重点</mark>",
        "H<sub>2</sub>O",
        "10<sup>2</sup>",
        "<code>==代码==</code>",
        "data:image/svg+xml;base64",
        "<title>科学",
    ] {
        assert!(html.contains(part), "{part}");
    }
    assert!(
        !html.contains("onclick=") && !html.contains("<script>") && !html.contains("javascript:")
    );
    let md = convert::import(&path)?.text;
    for part in [
        "==重点==",
        "H~2~O",
        "10^2^",
        "$x^2$",
        r"\begin{bmatrix}a&b\\c&d\end{bmatrix}",
    ] {
        assert!(md.contains(part), "missing {part}: {md}");
    }
    std::fs::write(
        &path,
        r#"<p>行内 <span class="katex"><math><semantics><mi>x</mi><annotation encoding="application/x-tex">\frac{x}{2}</annotation></semantics></math><span>duplicate</span></span>.</p>
<script>ignore</script><script type="math/tex; mode=display">x+y</script>
<pre class="mermaid">flowchart TD
A--&gt;B</pre>
<ul><li><input type="checkbox" checked> 任务</li></ul>"#,
    )?;
    let md = convert::import(&path)?.text;
    assert!(
        md.contains(r"$\frac{x}{2}$")
            && md.contains("$$\nx+y\n$$")
            && !md.contains("duplicate")
            && !md.contains("ignore"),
        "{md}"
    );
    assert!(
        md.contains("```mermaid\nflowchart TD\nA-->B\n```") && md.contains("- [x] 任务"),
        "{md}"
    );
    Ok(())
}

#[test]
fn math_uses_system_outlines_for_chinese_labels() -> anyhow::Result<()> {
    let Some(bytes) = media::font_data(media::Face::Body) else {
        return Ok(());
    };
    if ttf_parser::Face::parse(&bytes, 0)?
        .glyph_index('均')
        .is_none()
    {
        return Ok(());
    }
    let (a, _) = media::math_svg(
        r"\text{平均速度}=\frac{\text{路程}}{\text{时间}}",
        false,
        false,
    )?;
    let (b, _) = media::math_svg(r"\text{时间}", false, false)?;
    let (c, _) = media::math_svg(r"\text{路程}", false, false)?;
    assert_ne!(b, c);
    assert!(a.matches("<path").count() >= 9 && !a.contains("<text"));
    for input in [
        r"x_{\text{平均}}",
        r"\begin{cases}-x&\text{当 }x<0\\x&\text{其他情况}\end{cases}",
        r"\begin{aligned}f(x)&=1\\g(x)&=2\end{aligned}",
    ] {
        let art = media::formula(input, true, true)?;
        assert!(art.width > 20 && art.height > 10);
    }
    Ok(())
}
#[test]
fn common_rich_text_across_all_primary_formats() -> anyhow::Result<()> {
    let d = tempdir()?;
    let source = r#"# 初稿

[跳转](#目标) 与 [官网](https://example.com)。

==重点==、~~删除~~ 与 H~2~O 和 10^2^。

## 目标

```rust
let value = "==code==";
```
"#;
    for format in [Format::Word, Format::Pdf, Format::Latex, Format::Html] {
        if format == Format::Pdf && media::font_path(media::Face::Body).is_none() {
            continue;
        }
        let path = d.path().join(format!("test.{}", format.extension()));
        convert::export(source, d.path(), &path, format)?;
        let md = convert::import(&path)?.text;
        for part in [
            "## 目标",
            "==重点==",
            "~~删除~~",
            "H~2~O",
            "10^2^",
            "==code==",
            "[官网](https://example.com)",
            "[跳转](#",
        ] {
            assert!(md.contains(part), "{format:?} missing {part}: {md}");
        }
    }
    Ok(())
}

#[test]
fn repeated_heading_and_nesting_limits() {
    let start = std::time::Instant::now();
    let doc = md2star_rs::reader::checked_read(&"## 中文段落\n".repeat(20_000)).unwrap();
    assert_eq!(doc.blocks.len(), 20_000);
    assert!(
        matches!(doc.blocks.last(),Some(md2star_rs::ast::Block::Heading{attr,..}) if attr.id.as_deref()==Some("中文段落-19999"))
    );
    println!("20k equal headings parsed in {:?}", start.elapsed());
    assert!(md2star_rs::reader::checked_read(&format!("{}正文", "> ".repeat(128))).is_err());
}
#[test]
fn padded_equations_internal_refs_and_code_language() -> anyhow::Result<()> {
    let source = r#"# 导言

[公式](#%E6%8E%A8%E5%AF%BC) 和 [定义](#a)

## 推导

$ f(x) = x^2+1 $ 与 \\( x^2 \\) 还有 \[ 2a+1 \]。

## 定义 {#a}

```rust
let s="$ f(x) $";
```
"#;
    let normalized = convert::normalize(source);
    assert!(
        normalized.contains("$f(x) = x^2+1$ 与 $x^2$ 还有 $2a+1$。"),
        "{normalized}"
    );
    assert!(normalized.contains("let s=\"$ f(x) $\";"));
    let dir = tempdir()?;
    let file = dir.path().join("sample.tex");
    convert::export(source, dir.path(), &file, Format::Latex)?;
    let tex = std::fs::read_to_string(&file)?;
    assert!(tex.contains(r"\label{rabbit-e68ea8e5afbc}"));
    assert!(tex.contains(r"\hyperref[rabbit-e68ea8e5afbc]{公式}"));
    let text = convert::import(&file)?.text;
    assert!(
        text.contains("```rust") && text.contains("[公式](#推导)") && text.contains("## 定义 {#a}"),
        "{text}"
    );
    std::fs::write(
        &file,
        r"\section{数学}\label{sec:intro}
\ref{sec:intro}
\begin{lstlisting}[style=wide, language=Rust]
fn main() {}
\end{lstlisting}
\begin{minted}[linenos]{python}
print('hello')
\end{minted}",
    )?;
    let md = convert::import(&file)?.text;
    for item in [
        "```Rust",
        "```python",
        "{#sec:intro}",
        "[sec:intro](#sec:intro)",
    ] {
        assert!(md.contains(item), "{item} not in {md}");
    }
    Ok(())
}

#[test]
fn html_table_and_openui_export_across_all_formats() -> anyhow::Result<()> {
    let source = r#"# 合并表格与 OpenUI 导出

<table>
  <caption>季度交付汇总</caption>
  <thead>
    <tr>
      <th rowspan="2">模块</th>
      <th colspan="2" align="center">指标进度</th>
    </tr>
    <tr>
      <th align="right">Q1</th>
      <th align="right">Q2</th>
    </tr>
  </thead>
  <tbody>
    <tr>
      <td rowspan="2"><strong>引擎</strong></td>
      <td align="right"><code>120</code></td>
      <td align="right">150<br>达标</td>
    </tr>
    <tr>
      <td colspan="2" align="center">合并备注<script>alert(1)</script></td>
    </tr>
  </tbody>
  <tfoot>
    <tr>
      <td>总计</td>
      <td colspan="2" align="right">270</td>
    </tr>
  </tfoot>
</table>

```openui-lang
root = Card([hdr, bar, tbl])
hdr = CardHeader("季度看板", "离线 OpenUI 渲染")
bar = BarChart(["Q1", "Q2"], [Series("收入", [120, 180])], "grouped", "季度", "万元")
tbl = Table([Col("项目", "string"), Col("状态", "string")], [["解析器", Tag("完成", null, null, "success")]])
```
"#;

    // 1. Standalone OpenUI SVG & PNG rasterization
    let oui_src = "root = Card([CardHeader(\"标题\"), TextContent(\"正文\")])";
    let svg = media::openui_svg(oui_src, false)?;
    assert!(svg.contains("<svg") && svg.contains("标题") && !svg.contains("<script"));
    let art = media::openui(oui_src, false)?;
    assert!(art.width > 40 && art.height > 20);
    let png = art.editable_png(&media::openui_markup(oui_src))?;
    assert!(media::embedded_markup(&png).unwrap().contains("CardHeader"));

    let dir = tempdir()?;

    // 2. HTML export + XSS sanitization + OpenUI editable PNG roundtrip
    let html_path = dir.path().join("rich.html");
    convert::export(source, dir.path(), &html_path, Format::Html)?;
    let html = std::fs::read_to_string(&html_path)?;
    assert!(
        html.contains("<table") && html.contains("colspan=\"2\"") && html.contains("rowspan=\"2\"")
    );
    assert!(html.contains("<caption>季度交付汇总</caption>"));
    assert!(!html.contains("<script>"));
    assert!(html.contains("alt=\"OpenUI\"") && html.contains("data:image/png"));
    let from_html = convert::import(&html_path)?.text;
    assert!(
        from_html.contains("```openui") && from_html.contains("季度看板"),
        "{from_html}"
    );

    // 3. Word (DOCX) export: native gridSpan + vMerge + embedded OpenUI editable PNG
    let docx_path = dir.path().join("rich.docx");
    convert::export(source, dir.path(), &docx_path, Format::Word)?;
    let mut archive = zip::ZipArchive::new(std::fs::File::open(&docx_path)?)?;
    let mut xml = String::new();
    archive
        .by_name("word/document.xml")?
        .read_to_string(&mut xml)?;
    assert!(
        xml.contains("<w:gridSpan w:val=\"2\"/>"),
        "missing gridSpan in DOCX"
    );
    assert!(
        xml.contains("<w:vMerge w:val=\"restart\"/>"),
        "missing vMerge restart in DOCX"
    );
    assert!(
        xml.contains("<w:vMerge/>"),
        "missing vMerge continue in DOCX"
    );
    assert!(xml.contains("季度交付汇总"));
    let from_docx = convert::import(&docx_path)?.text;
    assert!(
        from_docx.contains("```openui") && from_docx.contains("BarChart"),
        "{from_docx}"
    );

    // 4. LaTeX export: multirow + multicolumn + cline + OpenUI figure
    let tex_path = dir.path().join("rich.tex");
    convert::export(source, dir.path(), &tex_path, Format::Latex)?;
    let tex = std::fs::read_to_string(&tex_path)?;
    assert!(tex.contains(r"\usepackage{multirow}"), "{tex}");
    assert!(tex.contains(r"\multicolumn{2}"), "{tex}");
    assert!(tex.contains(r"\multirow{2}"), "{tex}");
    assert!(tex.contains(r"\cline{"), "{tex}");
    assert!(tex.contains(r"\includegraphics"), "{tex}");
    let from_tex = convert::import(&tex_path)?.text;
    assert!(
        from_tex.contains("```openui") && from_tex.contains("季度看板"),
        "{from_tex}"
    );

    // 5. PDF export (when body font is available)
    if media::font_path(media::Face::Body).is_some() {
        let pdf_path = dir.path().join("rich.pdf");
        convert::export(source, dir.path(), &pdf_path, Format::Pdf)?;
        let pdf = pdf_extract::Document::load(&pdf_path)?;
        assert!(!pdf.get_pages().is_empty());
        assert!(pdf.catalog()?.has(b"StructTreeRoot"));
    }

    Ok(())
}

#[test]
fn formulas_in_markdown_and_html_tables_export_across_all_formats() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let source = concat!(
        "# 表格公式测试\n\n",
        "| 概念 | 公式 | 价格说明 |\n",
        "| :--- | :---: | ---: |\n",
        "| 绝对值 | $|x|$ | $50 (USD) |\n",
        "| 条件概率 | $P(A|B) = \\frac{P(A \\cap B)}{P(B)}$ | $x^2$ |\n",
        "| GFM转义 | $\\|x\\|$ | 正常 |\n",
        "| 欧氏范数 | $\\\\|x\\\\|_2$ | 正常 |\n",
        "| 增广矩阵 | $\\begin{array}{c|c} 1 & 2 \\\\ 3 & 4 \\end{array}$ | 正常 |\n",
        "| 块级写法 | $$\\frac{a+b}{2}$$ | \\(y^2\\) |\n\n",
        "<table>\n",
        "  <caption>核心公式 $E = mc^2$</caption>\n",
        "  <thead>\n",
        "    <tr><th rowspan=\"2\">类型</th><th colspan=\"2\" align=\"center\">表达式</th></tr>\n",
        "    <tr><th>行内</th><th>块级</th></tr>\n",
        "  </thead>\n",
        "  <tbody>\n",
        "    <tr>\n",
        "      <td>不等式</td>\n",
        "      <td>$0<x<1$ 与 $a<b$</td>\n",
        "      <td>$$x = \\frac{-b \\pm \\sqrt{b^2 - 4ac}}{2a}$$</td>\n",
        "    </tr>\n",
        "    <tr>\n",
        "      <td>代码与MathML</td>\n",
        "      <td><code>$raw$</code></td>\n",
        "      <td><math><mfrac><mi>u</mi><mi>v</mi></mfrac></math></td>\n",
        "    </tr>\n",
        "  </tbody>\n",
        "</table>\n",
    );

    // 1. HTML export (and clipboard HTML export)
    let html_path = dir.path().join("tables-math.html");
    let notes = convert::export(source, dir.path(), &html_path, Format::Html)?;
    assert!(notes.is_empty(), "{notes:?}");
    let html = std::fs::read_to_string(&html_path)?;
    for expected in [
        r#"alt="|x|""#,
        r#"alt="P(A|B) = \frac{P(A \cap B)}{P(B)}""#,
        r#"alt="\|x\|_2""#,
        r#"alt="\begin{array}{c|c} 1 &amp; 2 \\ 3 &amp; 4 \end{array}""#,
        r#"alt="E = mc^2""#,
        r#"alt="0&lt;x&lt;1""#,
        r#"alt="a&lt;b""#,
        r#"alt="x = \frac{-b \pm \sqrt{b^2 - 4ac}}{2a}""#,
        r#"alt="\frac{u}{v}""#,
        "<code>$raw$</code>",
        "$50 (USD)",
        "data:image/svg+xml;base64,",
    ] {
        assert!(html.contains(expected), "missing {expected} in:\n{html}");
    }
    // Re-importing exported HTML must not produce broken `$$<br>...<br>$$` cells.
    let reimported = convert::import(&html_path)?.text;
    assert!(
        !reimported.contains("$$<br>"),
        "display math in HTML table was broken on import:\n{reimported}"
    );
    assert!(
        reimported.contains(r"\frac{-b \pm \sqrt{b^2 - 4ac}}{2a}"),
        "{reimported}"
    );

    let clip = convert::clipboard::export(source.into(), dir.path())?;
    assert!(clip.notes.is_empty(), "{:?}", clip.notes);
    assert!(clip.html.contains(r#"alt="E = mc^2""#));
    assert!(clip.html.contains("data:image/png;base64,"));

    // 2. Word (DOCX) export: native OMML math in both Markdown and merged HTML tables.
    let docx_path = dir.path().join("tables-math.docx");
    let notes = convert::export(source, dir.path(), &docx_path, Format::Word)?;
    assert!(notes.is_empty(), "{notes:?}");
    let mut zip = zip::ZipArchive::new(std::fs::File::open(&docx_path)?)?;
    let mut xml = String::new();
    std::io::Read::read_to_string(&mut zip.by_name("word/document.xml")?, &mut xml)?;
    for expected in [
        r#"rb:tex="|x|""#,
        r#"rb:tex="\|x\|_2""#,
        r#"rb:tex="E = mc^2""#,
        r#"rb:tex="0&lt;x&lt;1""#,
        r#"rb:tex="x = \frac{-b \pm \sqrt{b^2 - 4ac}}{2a}""#,
        r#"rb:tex="\frac{u}{v}""#,
        "<w:gridSpan w:val=\"2\"/>",
        "<w:vMerge w:val=\"restart\"/>",
    ] {
        assert!(xml.contains(expected), "missing {expected} in DOCX XML");
    }

    // 3. LaTeX export: real math in both table kinds and no `\[...\]` inside table cells.
    let tex_path = dir.path().join("tables-math.tex");
    let notes = convert::export(source, dir.path(), &tex_path, Format::Latex)?;
    assert!(notes.is_empty(), "{notes:?}");
    let tex = std::fs::read_to_string(&tex_path)?;
    assert!(tex.contains("$|x|$"), "{tex}");
    assert!(tex.contains(r"$\|x\|_2$"), "{tex}");
    assert!(tex.contains("$0<x<1$"), "{tex}");
    assert!(
        tex.contains(r"$\displaystyle x = \frac{-b \pm \sqrt{b^2 - 4ac}}{2a}$"),
        "{tex}"
    );
    assert!(tex.contains(r"\texttt{\$raw\$}"), "{tex}");
    assert!(
        !tex.contains("\\[\nx = \\frac"),
        "display math delimiter \\[ must not appear inside a LaTeX table cell:\n{tex}"
    );

    // 4. PDF export (when body font is available)
    if media::font_path(media::Face::Body).is_some() {
        let pdf_path = dir.path().join("tables-math.pdf");
        let notes = convert::export(source, dir.path(), &pdf_path, Format::Pdf)?;
        assert!(notes.is_empty(), "{notes:?}");
        let pdf = lopdf::Document::load(&pdf_path)?;
        assert!(!pdf.get_pages().is_empty());
    }

    Ok(())
}
