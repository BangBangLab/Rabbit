//! Reproducible stress tests against a complete structural scan. No graphics
//! backend needed. Run with --release --test dense -- --nocapture for timings.
use rabbit_markdown::{edit::Editor, syntax::Structure};
use std::hint::black_box;
use std::time::Instant;

fn finish_scan(editor: &mut Editor) {
    editor.begin_scan();
    let index = Structure::scan(&editor.buf);
    assert!(editor.install_scan(editor.revision, index));
}

fn equivalent(editor: &Editor) {
    let full = Structure::scan(&editor.buf);
    let current = &editor.syntax;
    assert_eq!(current.truncated, full.truncated);
    assert_eq!(current.headings.len(), full.headings.len());
    for (a, b) in current.headings.iter().zip(&full.headings) {
        assert_eq!(
            (a.at, a.body, a.level, &a.title),
            (b.at, b.body, b.level, &b.title)
        );
    }
    assert_eq!(current.blocks.len(), full.blocks.len());
    for (a, b) in current.blocks.iter().zip(&full.blocks) {
        assert_eq!(format!("{a:?}"), format!("{b:?}"));
    }
    assert_eq!(current.footnotes, full.footnotes);
}

#[test]
fn dense_structure_typing() {
    let n = if cfg!(debug_assertions) { 2500 } else { 20000 };
    let mut doc = String::from("开头正文\n\n");
    for i in 0..n {
        doc.push_str(&format!("## 第 {i} 节\n正文\n\n```rust\nlet a = {i};\n```\n\n[^n{i}]: 脚注\n\n[user{i}]: https://example.org/{i}\n\n"));
    }
    let mut editor = Editor::text(doc);
    finish_scan(&mut editor);
    assert_eq!(editor.syntax.headings.len(), n);
    assert_eq!(editor.syntax.footnotes.len(), n);
    for (target, at) in [("prose", 0), ("heading", "开头正文\n\n## ".len() + 300)] {
        editor.mov(at, false);
        let mut latency = vec![];
        for _ in 0..100 {
            let t = Instant::now();
            editor.insert("字");
            black_box(editor.current());
            latency.push(t.elapsed());
        }
        latency.sort();
        println!(
            "dense {n} headings/{n} code blocks/{n} footnotes/{n} references {target} 100 edits: p50={:.3?}, p95={:.3?}, max={:.3?}",
            latency[49], latency[94], latency[99]
        );
        equivalent(&editor);
    }
}
#[test]
fn unclosed_fence_and_local_definitions_follow_edits() {
    use rabbit_markdown::syntax::Style;
    let mut e = Editor::text("开头\n```rust\n");
    e.mov(e.buf.len(), false);
    e.insert("let x = 1;");
    equivalent(&e);
    let mut e = Editor::text(format!(
        "{}[点击][target] [^note]\n\n[target]: https://example.org\n[^note]: 说明\n",
        "短行\n".repeat(80000)
    ));
    let end = e.buf.len();
    e.syntax.prepare_viewport(&e.buf, end);
    let marks = e.syntax.inline("[点击][target] [^note]");
    assert_eq!(marks[0].style, Style::Link("https://example.org".into()));
    assert_eq!(marks[1].style, Style::Footnote("note".into()));
    let pos = e.syntax.footnote("note").unwrap().0;
    e.mov(pos - 1, false);
    e.insert("2");
    assert_eq!(e.syntax.footnote("note").unwrap().0, pos + 1);
    assert_eq!(
        e.syntax.inline("[链接][target]")[0].style,
        Style::Link("https://example.org2".into())
    );
}

#[test]
fn display_math_structure_and_normalization_agree() {
    use rabbit_markdown::{convert::normalize, syntax::BlockKind};
    for (input, tex) in [
        (r"$$x^2$$", "x^2"),
        (r"  \[ 1+2 \]  ", "1+2"),
        (r"\\[ \Delta x \\]", r"\Delta x"),
        ("\\[a+\nb\\]", "a+\nb"),
        ("\\\\[a+\nb\\\\]", "a+\nb"),
        ("  $$a+\r\n  b$$  ", "a+\n  b"),
        ("  $$\r\n  a+b$$  ", "a+b"),
        ("\\[a+b\n\\]", "a+b"),
        (
            "\\[\\begin{aligned}\na&=b\\\\\nc&=d\n\\end{aligned}\\]",
            "\\begin{aligned}\na&=b\\\\\nc&=d\n\\end{aligned}",
        ),
    ] {
        let mut e = Editor::text(format!("{input}\n\n下一段\n"));
        let block = e.syntax.block(0).unwrap();
        assert!(matches!(block.kind, BlockKind::Math));
        assert_eq!(
            e.buf.text(block.body.clone()).trim().replace("\r\n", "\n"),
            tex
        );
        let cleaned = normalize(input);
        assert_eq!(
            cleaned
                .trim()
                .strip_prefix("$$")
                .unwrap()
                .strip_suffix("$$")
                .unwrap()
                .trim(),
            tex
        );
        let at = block.body.start;
        e.mov(at, false);
        e.insert("y+");
        equivalent(&e);
        e.insert("q");
        equivalent(&e);
    }
    for s in [
        r"$$a$$ 与 $$b$$",
        r"\[x\]。",
        r"价格 $4.20",
        r"$$未完成",
        r"前言 \[x\]",
    ] {
        assert!(Editor::text(s).syntax.blocks.is_empty(), "{s}");
    }
    let code = "```latex\n\\[a+\nb\\]\n```\n";
    assert_eq!(normalize(code), code);
    assert_eq!(Editor::text(code).syntax.blocks.len(), 1);
}
#[test]
fn images_with_percent_encoded_names_remain_local() -> anyhow::Result<()> {
    use rabbit_markdown::media::image_bytes;
    let dir = tempfile::tempdir()?;
    std::fs::write(dir.path().join("图 #1.png"), b"123")?;
    let encoded = "%E5%9B%BE%20%231.png?revision=2#x";
    assert_eq!(image_bytes(encoded, dir.path())?, b"123");
    for path in [
        "%2F%2Flocalhost%2Ffile.png",
        "%5c%5cshare%5cimage.png",
        "%2e%2e%5Cprivate.png",
        "%00.png",
        "file%3A%2F%2Ffoo",
        "%fe.png",
    ] {
        assert!(image_bytes(path, dir.path()).is_err());
    }
    Ok(())
}
