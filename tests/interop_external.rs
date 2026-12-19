//! Fragments from independent office and publishing workflows. These tests
//! do not depend on any application being installed at test time.
use anyhow::Result;
use rabbit_markdown::convert::{self, Format};
use std::{
    fs,
    io::{Read, Write},
};

fn import(filename: &str, source: &str) -> Result<String> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join(filename);
    fs::write(&path, source)?;
    Ok(convert::import(&path)?.text)
}

#[test]
fn highlighted_web_code_and_note_links() -> Result<()> {
    let md = import(
        "sample.html",
        r##"<h1 id="control">控制</h1>
<p>说明<a class="footnote-ref" href="#fn1" role="doc-noteref"><sup>1</sup></a>。</p>
<div class="sourceCode" id="cb1"><pre class="sourceCode rust"><code class="sourceCode rust"><span id="cb1-1"><a href="#cb1-1" aria-hidden="true" tabindex="-1"></a><span class="kw">fn</span> main() {</span>
<span id="cb1-2"><a href="#cb1-2" aria-hidden="true">2</a>    <span class="pp">println!</span>(<span class="st">&quot;实验 A&quot;</span>);</span>
}</code></pre></div>
<pre><code class="language-md">&lt;mark&gt;注意&lt;/mark&gt;
- ☑ 代码中的符号
```
&lt;a id="code"&gt;&lt;/a&gt;

# 仍在代码中
</code></pre>
<section id="footnotes" class="footnotes footnotes-end-of-document" role="doc-endnotes">
<hr/><ol><li id="fn1"><p>条件为 25 °C，详见 <a href="#control">说明</a>。<a href="#fnref1" class="footnote-back">↩︎</a></p></li></ol></section>"##,
    )?;
    for token in [
        "说明[^1]。",
        "```rust\nfn main() {\n    println!(\"实验 A\");\n}\n```",
        "````md\n<mark>注意</mark>\n- ☑ 代码中的符号\n```\n<a id=\"code\"></a>\n\n# 仍在代码中\n````",
        "[^1]: 条件为 25 °C，详见 [说明](#control)。",
    ] {
        assert!(md.contains(token), "missing {token}: {md}");
    }
    assert!(!md.contains("cb1") && !md.contains('↩'), "{md}");
    let github = import(
        "note.html",
        r##"<p>读<sup><a href="#user-content-fn-remark" data-footnote-ref="">1</a></sup></p><section data-footnotes=""><h2 class="sr-only">Footnotes</h2><ol><li id="user-content-fn-remark"><p>第一段</p><p>第二段<a href="#user-content-fnref-remark" data-footnote-backref="">↩</a></p></li></ol></section>"##,
    )?;
    assert_eq!(
        github,
        "读[^remark]\n\n[^remark]: 第一段\n    \n    第二段\n"
    );
    Ok(())
}
#[test]
fn pandoc_tex_compact_lists_booktabs_and_highlighting() -> Result<()> {
    let md = import(
        "chapter.tex",
        r#"\section{数据}\label{exp}
保留代码 \texttt{a\_b\ +\ c}。
\begin{enumerate}
\def\labelenumi{\arabic{enumi}.}
\setcounter{enumi}{2}
\tightlist
\item
  校零
  \begin{itemize}
  \tightlist
  \item
    第一步
  \item
    第二步
  \end{itemize}
\item
  记录 \textbf{精度}
\end{enumerate}

\begin{longtable}[]{@{}lcr@{}}
\toprule\noalign{}
设备 & 编号 & 读数 \\
\midrule\noalign{}
\endhead
\bottomrule\noalign{}
\endlastfoot
A 仪 & A01 & 2.335 \\
\end{longtable}

\begin{Shaded}
\begin{Highlighting}[]
\KeywordTok{fn}\NormalTok{ main() }\OperatorTok{\{}
    \PreprocessorTok{println!}\NormalTok{(}\StringTok{"实验 A"}\NormalTok{)}\OperatorTok{;}
\OperatorTok{\}}
\end{Highlighting}
\end{Shaded}

\begin{Verbatim}[commandchars=\\\{\}]
\PY{k}{return} \PY{n}{user\PYZus{}name}
\end{Verbatim}
\pandocbounded{\includegraphics[keepaspectratio]{plot image.png}}
\input{ignored}"#,
    )?;
    for token in [
        "保留代码 `a_b + c`。",
        "3. 校零\n   - 第一步\n   - 第二步\n4. 记录 **精度**",
        "| 设备 | 编号 | 读数 |\n| :--- | :---: | ---: |\n| A 仪 | A01 | 2.335 |",
        "```\nfn main() {\n    println!(\"实验 A\");\n}\n```",
        "```\nreturn user_name\n```",
        "![图片](plot%20image.png)",
        r"\input{ignored}",
    ] {
        assert!(md.contains(token), "missing {token}: {md}");
    }
    assert!(
        !md.contains("tightlist") && !md.contains("labelenumi"),
        "{md}"
    );
    Ok(())
}

#[test]
fn editable_word_controls_and_matrix_cells_have_visible_fallbacks() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let path = temp.path().join("math.docx");
    let md = r"$$
\begin{aligned}S &= a \\ &= b \\ {} &= c\end{aligned}
$$

- [x] 完成
- [ ] 待办
- 普通

| 形式 | 结果 |
| --- | ---: |
| 分数 | $\frac{1}{2}$ |
";
    convert::export(md, temp.path(), &path, Format::Word)?;
    let mut zip = zip::ZipArchive::new(fs::File::open(&path)?)?;
    let mut source = String::new();
    zip.by_name("word/document.xml")?
        .read_to_string(&mut source)?;
    let doc = roxmltree::Document::parse(&source)?;
    let rows = doc
        .descendants()
        .filter(|n| n.tag_name().name() == "mr")
        .collect::<Vec<_>>();
    assert_eq!(rows.len(), 3);
    for row in rows {
        let cells = row
            .children()
            .filter(|c| c.tag_name().name() == "e")
            .collect::<Vec<_>>();
        assert_eq!(cells.len(), 2);
        for cell in cells {
            assert!(
                cell.descendants()
                    .any(|n| n.tag_name().name() == "t" && n.text().is_some_and(|s| !s.is_empty()))
            );
        }
    }
    assert_eq!(source.matches("<w14:checkbox>").count(), 2);
    assert!(source.contains("☑") && source.contains("☐"));
    assert!(source.contains(r#"<w14:checked w14:val="1"/>"#));
    let mut styles = String::new();
    zip.by_name("word/styles.xml")?
        .read_to_string(&mut styles)?;
    assert!(styles.contains("Microsoft YaHei") && styles.contains("Heading6"));
    roxmltree::Document::parse(&styles)?;
    assert_eq!(convert::import(&path)?.text, md);
    let mut earlier = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for i in 0..zip.len() {
        let part = zip.by_index_raw(i)?;
        if part.name() == "word/document.xml" {
            let updated = source.replace(
                r#"<m:e><m:r><m:t xml:space="preserve"> </m:t></m:r></m:e>"#,
                "<m:e/>",
            );
            assert_ne!(updated, source);
            earlier.start_file(part.name(), zip::write::SimpleFileOptions::default())?;
            earlier.write_all(updated.as_bytes())?;
        } else {
            earlier.raw_copy_file(part)?;
        }
    }
    let legacy = temp.path().join("earlier.docx");
    fs::write(&legacy, earlier.finish()?.into_inner())?;
    assert_eq!(convert::import(&legacy)?.text, md);
    Ok(())
}
