use anyhow::Result;
use rabbit_markdown::{
    convert::{self, Format},
    media,
    syntax::{Style, math_marks},
};
use std::fs;

const NOTES: &str = r"# 表格与脚注

测量时要校准仪器[^单位]，并核对单位[^单位]。第二条注释解释误差[^误差]。

| 项目 | 正常值 | 备注 | 样本数 |
| :--- | :---: | --- | ---: |
| 均值 | $\frac{a+b}{2}$ | 校对 & 审核 | 12 |
| **矩阵** | $\begin{pmatrix}1&2\\3&4\end{pmatrix}$ | 对照 | 25 |

4. 记录原始数据
   - 日期
   - 环境
5. 计算误差
   1. 分组
   2. 汇总

[^单位]: 本例使用 **秒** 和 *米*。

[^误差]: 误差的绝对值 $\lvert x-\mu\rvert$。";

#[test]
fn tables_lists_and_footnotes() -> Result<()> {
    let dir = tempfile::tempdir()?;
    for format in [Format::Latex, Format::Html, Format::Pdf, Format::Word] {
        let file = dir.path().join(format!("表格.{}", format.extension()));
        convert::export(NOTES, dir.path(), &file, format)?;
        let md = convert::import(&file)?.text;
        for token in [
            "| :--- | :---: | --- | ---: |",
            r"$\begin{pmatrix}1&2\\3&4\end{pmatrix}$",
            "4. ",
            "   - 日期",
            "   1. ",
            "[^单位]: 本例使用 **秒**",
            "[^误差]:",
        ] {
            assert!(
                md.contains(token),
                "missing {token} after {format:?}:\n{md}"
            );
        }
        assert_eq!(md.matches("[^单位]").count(), 3, "{md}");
    }
    Ok(())
}

#[test]
fn tex_command_fallback_preserves_unrecognized_options_and_list_state() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("命令.tex");
    fs::write(
        &path,
        r"\unknown[extra]{source}
\begin{enumerate}
\setcounter{enumi}{9}
\item \hyperref[sec]{参阅}
\item \textbf{重点} \( a + b \)
\end{enumerate}
\hyperref[missing]",
    )?;
    let markdown = convert::import(&path)?.text;
    for expected in [
        r"\unknown[extra]{source}",
        "10. [参阅](#sec)",
        "11. **重点** $a + b$",
        r"\hyperref[missing]",
    ] {
        assert!(markdown.contains(expected), "{expected}: {markdown}");
    }
    Ok(())
}

#[test]
fn rich_external_tex() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let file = dir.path().join("book.tex");
    fs::write(
        &file,
        r"\documentclass{book}
\begin{document}
\part{基础}
\chapter{框架}
\section{示例}
\subsection{核对}
文字\footnote{方法说明。}
\begin{tabular}[t]{@{}l*{2}{c}r@{}}
\toprule
名称 & 代码 & 矩阵 & 编号 \\[4pt]
\midrule
甲 \& 乙 & \texttt{a\&b} & \(\begin{bmatrix}1&x\\y&2\end{bmatrix}\) & 2\\
\multicolumn{3}{l}{合计} & 2 \tabularnewline
\bottomrule
\end{tabular}
\end{document}",
    )?;
    let md = convert::import(&file)?.text;
    for token in [
        "# 基础",
        "## 框架",
        "### 示例",
        "#### 核对",
        "文字[^1]",
        "[^1]: 方法说明。",
        "| :--- | :---: | :---: | ---: |",
        r"| 甲 & 乙 | `a&b` | $\begin{bmatrix}1&x\\y&2\end{bmatrix}$ | 2 |",
        "| 合计 |  |  | 2 |",
    ] {
        assert!(md.contains(token), "missing {token}:\n{md}");
    }
    fs::write(&file, r"\begin{tabular}{*{100000000}{c}}a\\\end{tabular}")?;
    assert!(convert::import(&file).is_err());
    Ok(())
}

#[test]
fn html_mathml_spans_and_fragment_links() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let file = dir.path().join("math.html");
    fs::write(
        &file,
        r##"<h1 id="中文">内容</h1><a href="#%E4%B8%AD%E6%96%87">链接</a>
<p>等式 <math><mrow><msup><mi>x</mi><mn>2</mn></msup><mo>=</mo><mfrac><mn>1</mn><msqrt><mi>n</mi></msqrt></mfrac></mrow></math></p>
<math display="block"><mfenced><mtable><mtr><mtd><mn>1</mn></mtd><mtd><mn>2</mn></mtd></mtr><mtr><mtd><mi>a</mi></mtd><mtd><mi>b</mi></mtd></mtr></mtable></mfenced></math>
<table><tr><th>单位</th><th style="text-align: center">说明</th><th align="right">数量</th></tr>
<tr><td rowspan="2">次</td><td><strong>上午</strong></td><td>3</td></tr>
<tr><td colspan="2">下午</td></tr></table>"##,
    )?;
    let md = convert::import(&file)?.text;
    for token in [
        "# 内容 {#中文}",
        "[链接](#中文)",
        r"${x}^{2}=\frac{1}{\sqrt{n}}$",
        r"\begin{matrix}1 & 2 \\ a & b\end{matrix}",
        "| --- | :---: | ---: |",
        "| 次 | **上午** | 3 |",
        "|  | 下午 |  |",
    ] {
        assert!(md.contains(token), "missing {token}:\n{md}");
    }
    for m in math_marks(&md) {
        media::formula(
            &md[m.inner],
            m.style == Style::Math { display: true },
            false,
        )?;
    }
    Ok(())
}

#[test]
fn html_preserves_equation_punctuation_and_exponents() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let file = dir.path().join("math.html");
    let doc = include_str!("../docs/examples/研究笔记.md");
    let mut input = String::from(doc);
    input.push_str("\n\\[x^2-y^2+\nz^2\\]\n\n$$x^2-y^2$$\n");
    let notes = convert::export(&input, dir.path(), &file, Format::Html)?;
    assert!(notes.is_empty(), "{notes:?}");
    let md = convert::import(&file)?.text;
    assert!(md.contains(r"\frac{(x+h)^2-x^2}{h}"), "{md}");
    assert!(
        md.contains("x^2-y^2+\nz^2") && !md.contains("<sup>"),
        "{md}"
    );
    assert!(md.contains("[读懂公式](#读懂公式)"));
    Ok(())
}
#[test]
fn tagged_pdf_keeps_logical_rows_across_pages() -> Result<()> {
    use std::fmt::Write as _;
    let dir = tempfile::tempdir()?;
    let file = dir.path().join("长表格.pdf");
    let mut text = String::from("# 记录\n\n");
    text.push_str("第一行内容  \n第二行含有行内代码 `note`。\n\n");
    text.push_str("| 实验名 | 观测 | 备注 | 数量 |\n| :--- | :---: | --- | ---: |\n");
    for i in 1..=90 {
        let remark = if i % 3 == 0 {
            "观测记录较长，折行进入下一行时仍然属于同一个单元格。"
        } else {
            ""
        };
        writeln!(text, "| 实验 {i} | $x_{i}$ | {remark} | {} |", i * i)?;
    }
    text.push_str("\n```rust\n");
    let long = "abcde_0123456789".repeat(28);
    for n in 0..65 {
        writeln!(text, "    let str_{n} = \"{long}\";\n")?;
    }
    text.push_str("    end();\n```\n\n结束。\n");
    let notes = convert::export(&text, dir.path(), &file, Format::Pdf)?;
    assert!(notes.is_empty(), "{notes:?}");
    let doc = lopdf::Document::load(&file)?;
    assert!(doc.get_pages().len() >= 6);
    let md = convert::import(&file)?.text;
    assert_eq!(md.matches("实验名").count(), 1);
    let mut source = text.lines();
    let mut imported = md.lines();
    for i in 1..=text.lines().count() {
        assert_eq!(source.next(), imported.next(), "line {i}");
    }
    assert!(imported.next().is_none());
    Ok(())
}

#[test]
fn divider_page_break_and_underline_are_distinct_in_editable_exports() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let md = "# 测试\n\n一处<u>画线</u>文字。\n\n---\n\n仍在第一页。\n\n<!-- pagebreak -->\n\n在第二页。\n";
    let mut diffs = vec![];
    for fmt in [Format::Word, Format::Pdf, Format::Latex, Format::Html] {
        let path = tmp.path().join(format!("break.{}", fmt.extension()));
        let notes = convert::export(md, tmp.path(), &path, fmt)?;
        assert!(notes.is_empty(), "{notes:?}");
        if fmt == Format::Pdf {
            let doc = lopdf::Document::load(&path)?;
            assert_eq!(doc.get_pages().len(), 2);
            let text = doc.extract_text(&[1])?;
            assert!(
                text.contains("仍在第一页") && !text.contains("在第二页"),
                "{text}"
            );
        }
        let back = convert::import(&path)?.text;
        if back != md {
            diffs.push((fmt, back));
        }
    }
    assert!(diffs.is_empty(), "{diffs:#?}");
    Ok(())
}

#[test]
fn wide_pdf_tables_restore_every_logical_column_and_alignment() -> Result<()> {
    use rabbit_markdown::{
        buffer::Buffer,
        convert::pdf::{Paper, PdfSettings, compose},
    };
    let dir = tempfile::tempdir()?;
    for (cols, count) in [(13, 31), (28, 3), (79, 5)] {
        let mut md = String::from("# 宽表\n\n");
        let row = |cells: Vec<String>| format!("| {} |\n", cells.join(" | "));
        md.push_str(&row((0..cols).map(|i| format!("列{i}")).collect()));
        md.push_str(&row((0..cols)
            .map(|i| ["---:", ":---:", ":---", "---"][i % 4].into())
            .collect()));
        for n in 0..count {
            md.push_str(&row((0..cols)
                .map(|i| {
                    if i == 0 {
                        format!("项{n}")
                    } else if i == 4 && n == 1 {
                        "分行<br>下一行".to_owned()
                    } else if i == 6 && n == 2 {
                        String::new()
                    } else {
                        (n * 1000 + i).to_string()
                    }
                })
                .collect()));
        }
        let path = dir.path().join(format!("{cols}.pdf"));
        let doc = compose(
            &Buffer::new(md.as_str()),
            dir.path(),
            PdfSettings {
                paper: Paper::A5,
                font_pt: 13,
                ..Default::default()
            },
        )?;
        assert_eq!(doc.notes.len(), 1);
        doc.save(&path, None)?;
        let back = convert::import(&path)?.text;
        assert_eq!(back, md);
    }
    Ok(())
}

#[test]
fn research_note_tex_and_tagged_pdf_match_normalized_markdown() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let text = include_str!("../docs/examples/研究笔记.md");
    for format in [Format::Pdf, Format::Latex, Format::Word, Format::Html] {
        let target = dir.path().join(format!("note.{}", format.extension()));
        let notes = convert::export(text, dir.path(), &target, format)?;
        assert!(
            notes.iter().all(|s| s.contains("rabbit-assets")),
            "{notes:?}"
        );
        let md = convert::import(&target)?.text;
        assert_eq!(
            convert::normalize(&md).trim(),
            convert::normalize(text).trim()
        );
    }
    Ok(())
}
#[test]
fn docx_import_prefers_externally_changed_content() -> Result<()> {
    use std::io::{Cursor, Read, Write};
    let dir = tempfile::tempdir()?;
    let target = dir.path().join("external.docx");
    let before = "计算 $x^2$ 与 $y^3$。\n\n| 项目 | 值 |\n| --- | ---: |\n| 甲 | 4 |\n\n```rust\nlet x = 2;\n```\n";
    convert::export(before, dir.path(), &target, Format::Word)?;
    let original = convert::import(&target)?.text;
    assert_eq!(original.trim(), before.trim());
    let mut out = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let mut input = zip::ZipArchive::new(Cursor::new(fs::read(&target)?))?;
    for i in 0..input.len() {
        let mut part = input.by_index(i)?;
        if part.name() == "word/document.xml" {
            let mut xml = String::new();
            part.read_to_string(&mut xml)?;
            assert!(xml.contains("rb:tex=\"x^2\""));
            // A highlighted paragraph has separate Word runs. Mutate only
            // its visible text while leaving its styles and metadata intact.
            let code = |body: &str| -> Result<String> {
                let doc = roxmltree::Document::parse(body)?;
                let p = doc
                    .descendants()
                    .find(|p| {
                        p.attributes()
                            .any(|a| a.name() == "language" && a.value() == "rust")
                    })
                    .expect("Word code paragraph");
                Ok(p.descendants()
                    .filter(|n| n.has_tag_name("t"))
                    .filter_map(|n| n.text())
                    .collect())
            };
            assert_eq!(code(&xml)?, "let x = 2;");
            assert!(xml.contains("<w:color w:val=\"604CC8\"/>"));
            let updated = xml
                .replace(">x</m:t>", ">z</m:t>")
                .replace("> x = </w:t>", "> z = </w:t>")
                .replace(">2</w:t>", ">5</w:t>")
                .replace("<w:jc w:val=\"right\"/>", "<w:jc w:val=\"center\"/>");
            assert_eq!(code(&updated)?, "let z = 5;");
            out.start_file(part.name(), zip::write::SimpleFileOptions::default())?;
            out.write_all(updated.as_bytes())?;
        } else {
            out.raw_copy_file(part)?;
        }
    }
    fs::write(&target, out.finish()?.into_inner())?;
    let md = convert::import(&target)?.text;
    assert!(
        md.contains("$z^") && md.contains("$y^3$") && !md.contains("$x^"),
        "{md}"
    );
    assert!(
        md.contains("| --- | :---: |") && md.contains("```rust\nlet z = 5;"),
        "{md}"
    );
    Ok(())
}
#[test]
fn intentional_cell_breaks_escaped_text_and_custom_anchors() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let md = r"# 备注表格 {#data}

| 记录 | 审核 | 合计 |
| --- | :---: | ---: |
| 甲<br>乙 | 第一行<br>第二行 | 5 |
| 开发 \| 资料 | `管道` | 0 |
| 研发 | 中文、*说明* | $x^2$ |

## 图例 C#

访问[第一章](#data)，查看 `<br>` 的效果。

转义 \*星号\*，金额 \$300 起，H~2~O，x^2^。
";
    for format in [Format::Pdf, Format::Latex, Format::Html, Format::Word] {
        let file = dir.path().join(format!("备注.{}", format.extension()));
        convert::export(md, dir.path(), &file, format)?;
        let imported = convert::import(&file)?.text;
        for token in [
            "# 备注表格 {#data}",
            "| 甲<br>乙 | 第一行<br>第二行 | 5 |",
            r"| 开发 \| 资料 | `管道` | 0 |",
            "## 图例 C#",
            "[第一章](#data)",
            "`<br>`",
            r"\*星号\*",
            r"\$300",
            "H~2~O",
            "x^2^",
        ] {
            assert!(
                imported.contains(token),
                "{format:?} missing {token}\n{imported}"
            );
        }
    }
    Ok(())
}
