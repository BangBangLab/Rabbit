use super::*;

#[test]
fn navigate_megabytes_without_laying_out_hidden_rows() {
    let mut h = Harness::new(&format!(
        "开头\n{}尾声",
        "测试行 123456789\n".repeat(160_000)
    ));
    assert!(h.view().rows.len() < 60);
    h.key(Key::End, CTRL);
    assert_eq!(h.editor().current().text, "尾声");
    assert!(h.view().anchor > 2_000_000);
    let pos = h.pos(h.editor().sel.head);
    assert!(pos.y > 300. && pos.y < h.size.y - 30.);
    h.event(Event::Text("！".into()));
    assert_eq!(h.editor().current().text, "尾声！");
    h.key(Key::Home, CTRL);
    assert_eq!(h.view().anchor, 0);
    h.key(Key::Z, CTRL);
    assert!(!h.editor().dirty());
    assert!(h.view().rows.len() < 60);
}

#[test]
fn a_small_scroll_moves_existing_rows_but_never_across_edits_or_reflow() {
    let text = "正文\n[第二行](#继续)\n".repeat(80);
    let mut h = Harness::new(&text);
    h.drain();
    let tag = |h: &mut Harness| {
        h.app.tab_mut().view.rows[1].row.targets[0].tip = "cached".into();
    };
    let cached = |h: &Harness| h.view().rows[1].row.targets[0].tip == "cached";
    tag(&mut h);
    let before = h.pos(text.find('第').unwrap());
    let scroll = |h: &mut Harness| {
        h.app.tab_mut().view.scroll_by(3.);
        h.idle();
    };
    scroll(&mut h);
    assert!(cached(&h));
    assert_eq!(h.pos(text.find('第').unwrap()), before - vec2(0., 3.));
    h.app.prefs.body_width = crate::app::width::Width::Percent(75);
    scroll(&mut h);
    assert!(!cached(&h));
    tag(&mut h);
    h.app.tab_mut().edit.insert("新增");
    scroll(&mut h);
    assert!(!cached(&h));
    assert!(
        h.view().rows[0].row.texts[0]
            .text
            .text()
            .starts_with("新增")
    );
    tag(&mut h);
    h.app.media.clear();
    scroll(&mut h);
    assert!(!cached(&h));
}

#[test]
fn scrolling_matches_full_layout_for_mixed_content_in_both_modes() {
    let note = "# 观察\n\n这是一段 **粗体** 和 [链接](#观察)，文字较长。\n- [ ] 继续\n> 引用\n\n| 甲 | 乙 |\n| --- | --- |\n| A | B |\n\n```rust\n/* 多行\n注释 */\nlet number = 42;\n```\n\n![图](https://images.example.org/photo.png)\n\n";
    let snapshot = |v: &View| {
        v.rows
            .iter()
            .map(|p| {
                let texts: Vec<_> = p
                    .row
                    .texts
                    .iter()
                    .map(|m| {
                        (
                            m.span.clone(),
                            m.at,
                            m.text.text().to_owned(),
                            m.text.size(),
                        )
                    })
                    .collect();
                let targets: Vec<_> = p
                    .row
                    .targets
                    .iter()
                    .map(|t| (t.rect, t.tip.clone()))
                    .collect();
                let hit = p.row.byte(vec2(35., p.row.height * 0.5));
                (
                    p.row.start,
                    p.row.next,
                    p.origin,
                    p.row.height,
                    texts,
                    targets,
                    hit,
                )
            })
            .collect::<Vec<_>>()
    };
    let mut h = Harness::new(&note.repeat(30));
    h.drain();
    for source in [false, true] {
        if source {
            h.key(Key::Slash, CTRL);
        }
        h.app.tab_mut().view.jump(0);
        h.idle();
        for delta in [
            8., 57., 47.5, 199., -148., 489., 720., -61.5, -718., 70., -1320.,
        ] {
            h.app.tab_mut().view.scroll_by(delta);
            h.idle();
            let reused = snapshot(h.view());
            h.app.tab_mut().view.invalidate();
            h.idle();
            assert_eq!(reused, snapshot(h.view()), "source={source}, delta={delta}");
        }
    }
}

/// Explicit opt-in because this test writes up to several GiB to a temporary
/// file. Includes layout, the app chrome and tessellation, no display driver.
#[test]
fn large_viewport_benchmark() {
    use std::{hint::black_box, io::Write, time::Instant};
    let size = std::env::var("RABBIT_BENCH_MIB")
        .ok()
        .map(|s| s.parse::<usize>().unwrap())
        .unwrap_or(4);
    assert!((4..=8192).contains(&size));
    let mut file = tempfile::Builder::new().suffix(".md").tempfile().unwrap();
    let mut block = String::new();
    for line in 0..8192 {
        let mut row = match line {
            0 => "# 长文阅读与编辑".to_owned(),
            3 => "- [ ] 写作与校对".to_owned(),
            n => format!("第 {n} 行有**粗体**、`代码`与链接 [Rabbit](#章节)  "),
        };
        row.extend(std::iter::repeat_n('a', 127 - row.len()));
        block.push_str(&row);
        block.push('\n');
    }
    assert_eq!(block.len(), 1024 * 1024);
    for _ in 0..size {
        file.write_all(block.as_bytes()).unwrap();
    }
    file.as_file().sync_all().unwrap();
    let path = file.into_temp_path();
    let mut h = Harness::new("");
    h.size = vec2(1440., 960.);
    let paint = |h: &mut Harness| {
        let output = h.send(Modifiers::NONE, vec![]);
        black_box(h.ctx.tessellate(output.shapes, output.pixels_per_point));
    };
    let now = Instant::now();
    let (mut tab, _) = Tab::open(&path).unwrap();
    tab.id = 99;
    h.app.session.restore(vec![tab], 0);
    let split = std::env::var_os("RABBIT_BENCH_SPLIT").is_some();
    if split {
        h.app.apply(crate::app::Cmd::Split);
    }
    paint(&mut h);
    let first = now.elapsed();
    assert!(h.view().rows.len() < 64);
    let mut latency = Vec::new();
    for step in 0..256 {
        let pos =
            (((step * 193 + 301) % 1021) as f64 / 1021. * h.editor().buf.len() as f64) as usize;
        let start = Instant::now();
        h.app.tab_mut().view.jump(pos);
        paint(&mut h);
        latency.push(start.elapsed());
        assert!(h.view().anchor.abs_diff(pos) < 128);
        assert!(h.view().rows.len() < 64);
        if split {
            assert!(h.other().rows.len() < 64);
            assert!(
                h.other().anchor.abs_diff(pos) < 4096,
                "mirrored pane {} vs {pos}",
                h.other().anchor
            );
        }
    }
    latency.sort();
    let mut scroll = Vec::new();
    for _ in 0..256 {
        let v = &mut h.app.tab_mut().view;
        v.scroll_by(54.);
        let t = Instant::now();
        paint(&mut h);
        scroll.push(t.elapsed());
        if split {
            assert!(h.other().anchor.abs_diff(h.view().anchor) < 4096);
        }
    }
    scroll.sort();
    h.key(Key::End, CTRL);
    h.event(Event::Text("完".into()));
    assert_eq!(h.editor().current().text, "完");
    let mut typing = Vec::new();
    for _ in 0..100 {
        let t = Instant::now();
        let out = h.event(Event::Text("字".into()));
        black_box(h.ctx.tessellate(out.shapes, out.pixels_per_point));
        typing.push(t.elapsed());
    }
    typing.sort();
    assert_eq!(h.editor().current().text.chars().count(), 101);
    assert!(h.view().rows.len() < 64);
    if split {
        assert!(h.other().rows.len() < 64 && h.other().rows.last().unwrap().row.last);
    }
    println!(
        "egui viewport 1440×960, warm app and FS, CPU tessellation, {}{size} MiB, first={first:.3?}",
        if split { "split view, " } else { "" }
    );
    println!(
        "256 random jumps: median={:.3?}, p95={:.3?}, max={:.3?}",
        latency[127], latency[243], latency[255]
    );
    println!(
        "256 scroll frames: median={:.3?}, p95={:.3?}, max={:.3?}",
        scroll[127], scroll[243], scroll[255]
    );
    println!(
        "100 typing frames: median={:.3?}, p95={:.3?}, max={:.3?}",
        typing[49], typing[94], typing[99]
    );
    while !h.editor().indexed_full || h.editor().buf.indexed() < 1. {
        assert!(now.elapsed().as_secs() < 180);
        std::thread::sleep(Duration::from_millis(8));
        h.idle();
    }
    assert_eq!(h.editor().syntax.headings.len(), size);
    assert_eq!(h.editor().buf.line_count(), Some(size * 8192 + 1));
    println!(
        "Finished scans, all edits replayed in {:.3?}",
        now.elapsed()
    );
}

#[test]
fn huge_single_physical_line_and_unicode_cuts() {
    let text = format!("开头\n{}末尾", "中文段落◉🌱1234".repeat(300_000));
    let mut h = Harness::new(&text);
    assert_eq!(h.editor().buf.line_count(), Some(2));
    h.key(Key::End, CTRL);
    let end = h.editor().sel.head;
    assert_eq!(end, text.len());
    assert!(h.pos(end).y < h.size.y);
    h.key(Key::ArrowLeft, Modifiers::NONE);
    h.key(Key::ArrowLeft, Modifiers::NONE);
    h.event(Event::Text("到达".into()));
    assert!(h.editor().current().text.ends_with("到达末尾"));
    h.key(Key::Z, CTRL);
    h.key(Key::Slash, CTRL);
    for i in 1..=12 {
        let pos = h.editor().buf.floor(text.len() * i / 13);
        h.app.apply(crate::app::Cmd::Jump(pos));
        h.idle();
        assert!(h.view().rows.len() <= 3);
        assert_eq!(h.editor().sel.head, pos);
        h.event(Event::Text("标记".into()));
        assert_eq!(h.editor().buf.text(pos..pos + 6), "标记");
        let cur = h.pos(pos + 6);
        assert!(cur.y > 61. && cur.y < h.size.y - 30., "{cur:?}");
        h.key(Key::Z, CTRL);
    }
    assert_eq!(h.text(), text);
}

#[test]
fn page_keys_move_by_screen_in_a_single_long_line() {
    for source in [false, true] {
        let mut h = Harness::new(&"漫长的段落包含中文和 🐇 文本。".repeat(20_000));
        if source {
            h.key(Key::Slash, CTRL);
        }
        h.key(Key::Home, CTRL);
        h.key(Key::PageDown, Modifiers::SHIFT);
        let first = h.editor().sel.head;
        assert!((300..8192).contains(&first), "{first}");
        assert_eq!(h.editor().sel.anchor, 0);
        for _ in 0..9 {
            let before = h.editor().sel.head;
            // Mirror a background index result arriving before keyboard dispatch.
            h.app.tab_mut().view.invalidate();
            h.key(Key::PageDown, Modifiers::NONE);
            let next = h.editor().sel.head;
            assert!(
                next > before && next - before < 8192,
                "{source} {before} -> {next}"
            );
            assert!(h.pos(next).y < h.size.y - 20.);
        }
        for _ in 0..12 {
            h.key(Key::PageUp, Modifiers::NONE);
        }
        assert_eq!(h.editor().sel.head, 0);
        assert_eq!(h.view().anchor, 0);
        h.key(Key::End, CTRL);
        h.key(Key::PageUp, Modifiers::NONE);
        let left = h.editor().buf.len() - h.editor().sel.head;
        assert!((300..8192).contains(&left), "{left}");
        assert!(!h.editor().dirty());
    }
}

/// Measure threaded open, early keyboard input and save with actual 128-byte
/// on-disk records. Verify the entire atomically replaced document.
#[test]
fn legacy_viewport_benchmark() -> anyhow::Result<()> {
    use rabbit_markdown::storage::Encoding;
    use std::{
        hint::black_box,
        io::{Read, Write},
        time::Instant,
    };
    let size = std::env::var("RABBIT_LEGACY_MIB")
        .ok()
        .map(|s| s.parse::<usize>().unwrap())
        .unwrap_or(16);
    assert!((16..=4096).contains(&size));
    let enc = match std::env::var("RABBIT_LEGACY_ENCODING").as_deref() {
        Ok("be") => Encoding::Utf16Be,
        Ok("gb") => Encoding::Gb18030,
        _ => Encoding::Utf16Le,
    };
    let (bom, width): (&[u8], usize) = match enc {
        Encoding::Utf16Le => (b"\xff\xfe", 2),
        Encoding::Utf16Be => (b"\xfe\xff", 2),
        _ => (&[], 1),
    };
    let encode = |s: &str| -> Vec<u8> {
        match enc {
            Encoding::Utf16Le => s.encode_utf16().flat_map(u16::to_le_bytes).collect(),
            Encoding::Utf16Be => s.encode_utf16().flat_map(u16::to_be_bytes).collect(),
            _ => encoding_rs::GB18030.encode(s).0.into_owned(),
        }
    };
    let mut row = "中文行 🐇 *远方* 和 [章节](#next) `n = 9` ".to_string();
    let pad = (128 - encode(&row).len()) / width - 2;
    row.push_str(&"a".repeat(pad));
    row.push_str("\r\n");
    let block = encode(&row).repeat(8192);
    assert_eq!(block.len(), 1 << 20);
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("第二卷.md");
    {
        let mut file = std::fs::File::create(&path)?;
        file.write_all(bom)?;
        for _ in 0..size {
            file.write_all(&block)?;
        }
        file.sync_all()?;
    }
    let mut h = Harness::new("");
    h.size = vec2(1440., 960.);
    let start = Instant::now();
    h.app.open(path.clone());
    while h.app.tab().file.is_none() {
        assert!(h.app.overlays.dialog.is_none() && start.elapsed().as_secs() < 20);
        let out = h.send(Modifiers::NONE, vec![]);
        if h.app.tab().file.is_some() {
            black_box(h.ctx.tessellate(out.shapes, out.pixels_per_point));
        } else {
            std::thread::yield_now();
        }
    }
    let first = start.elapsed();
    let prefix = h.app.tab().reading.is_some();
    assert!(h.editor().buf.text(0..row.len()) == row);
    let change = "首段改动 🐇 ";
    h.event(Event::Text(change.into()));
    let early = h.app.tab().reading.is_some();
    let drain = |h: &mut Harness| {
        while !h.app.jobs.is_idle() {
            assert!(start.elapsed().as_secs() < 300);
            std::thread::sleep(Duration::from_millis(1));
            h.idle();
        }
        assert!(h.app.overlays.dialog.is_none());
    };
    drain(&mut h);
    let loaded = start.elapsed();
    assert!(h.app.tab().reading.is_none());
    assert_eq!(h.app.tab().encoding, enc);
    let n = size * 8192;
    assert_eq!(h.editor().buf.len(), row.len() * n + change.len());
    assert_eq!(h.editor().buf.line_count(), Some(n + 1));
    assert_eq!(h.editor().buf.text(0..change.len()), change);
    let mut latencies = vec![];
    for k in 1..=128 {
        let line = (k * 194921) % n + 1;
        let t = Instant::now();
        let at = h.editor().buf.goto_line(line).unwrap();
        assert_eq!(at, (line - 1) * row.len() + change.len());
        h.app.tab_mut().view.jump(at);
        let out = h.send(Modifiers::NONE, vec![]);
        black_box(h.ctx.tessellate(out.shapes, out.pixels_per_point));
        latencies.push(t.elapsed());
    }
    latencies.sort();
    h.key(Key::Z, CTRL);
    assert!(!h.editor().dirty());
    assert_eq!(h.editor().buf.len(), row.len() * n);
    h.key(Key::Y, CTRL);
    assert!(h.editor().dirty());
    let t = Instant::now();
    h.key(Key::S, CTRL);
    drain(&mut h);
    let saved = t.elapsed();
    assert!(!h.editor().dirty());
    let mut file = std::fs::File::open(&path)?;
    let mut expected = bom.to_vec();
    expected.extend_from_slice(&encode(change));
    let mut actual = vec![0u8; expected.len()];
    file.read_exact(&mut actual)?;
    assert_eq!(actual, expected);
    actual.resize(block.len(), 0);
    for _ in 0..size {
        file.read_exact(&mut actual)?;
        assert!(actual == block);
    }
    assert_eq!(file.read(&mut [0; 1])?, 0);
    println!(
        "legacy {enc:?} {size} MiB, prefix={prefix}, edited_during_load={early}, first={first:.3?}, loaded={loaded:.3?}, 128 jumps p95={:.3?}, saved={saved:.3?}, verified=all-bytes",
        latencies[121]
    );
    Ok(())
}
