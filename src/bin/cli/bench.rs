//! Exercise the storage and editing paths without opening a window.
use anyhow::{Result, ensure};
use rabbit_markdown::{edit::Editor, storage, syntax::Structure};
use std::{
    io::Write,
    time::{Duration, Instant},
};

pub(super) fn bench(size: usize) -> Result<()> {
    let mut tmp = tempfile::Builder::new().suffix(".md").tempfile()?;
    let mut row = String::from("大文件阅读与编辑 · Rabbit Markdown | 0123456789 ");
    while row.len() < 127 {
        row.push('x');
    }
    row.push('\n');
    let mut block = row.repeat(8192);
    // Keep each generated line exactly 128 bytes, including its newline.
    let mut head = String::from("# 性能测试 Rabbit");
    while head.len() < 127 {
        head.push(' ');
    }
    head.push('\n');
    block.replace_range(..128, &head);
    assert_eq!(block.len(), 1024 * 1024);
    for _ in 0..size {
        tmp.write_all(block.as_bytes())?;
    }
    tmp.as_file().sync_all()?;
    let path = tmp.into_temp_path();
    let time = Instant::now();
    let opened = storage::open(&path)?;
    let open = time.elapsed();
    let mut editor = Editor::new(opened.buffer, opened.newline, true);
    let mut p = 0;
    for _ in 0..40 {
        let line = editor.buf.line_from(p);
        p = line.next;
        std::hint::black_box(line);
    }
    let first = time.elapsed();
    let start = Instant::now();
    let near_end = editor.buf.line_at(editor.buf.len() - 232);
    let seek = start.elapsed();
    let buf = editor.buf.clone();
    let worker = std::thread::spawn(move || Structure::scan(&buf));
    editor.mov(near_end.start + 3, false);
    let mut latencies = Vec::new();
    for _ in 0..500 {
        let t = Instant::now();
        editor.insert("文");
        std::hint::black_box(editor.current());
        latencies.push(t.elapsed());
    }
    latencies.sort();
    let structure = worker.join().unwrap();
    while editor.buf.indexed() < 1. {
        ensure!(
            !editor.buf.failed() && time.elapsed() < Duration::from_secs(180),
            "索引未完成"
        );
        std::thread::sleep(Duration::from_millis(1));
    }
    let elapsed = time.elapsed();
    assert_eq!(editor.buf.line_count(), Some(8192 * size + 1));
    assert_eq!(structure.headings.len(), size);
    println!(
        "size={size} MiB, lines={}, generated locally (warm filesystem cache), no GUI",
        8192 * size + 1
    );
    println!("open={open:.3?}, editor+first 40 lines incl. open={first:.3?}, tail jump={seek:.3?}");
    println!(
        "500 insertions + read current row: p50={:.3?}, p95={:.3?}, max={:.3?}",
        latencies[249], latencies[474], latencies[499]
    );
    println!("elapsed incl. full outline, line index and edits={elapsed:.3?}");
    Ok(())
}
