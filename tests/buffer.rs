use rabbit_markdown::{
    buffer::{Buffer, PAGE, WRAP},
    storage::{self, Encoding},
};
use std::io::{Read, Write};
use tempfile::tempdir;

fn wait_for_index(buffer: &Buffer) {
    let start = std::time::Instant::now();
    while buffer.indexed() < 1. {
        assert!(!buffer.failed(), "paged read failed");
        assert!(start.elapsed().as_secs() < 20, "line indexing timed out");
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
}

#[test]
fn random_splices_match_string_and_keep_old_roots() {
    let mut state = 0x1acab00b9999_u64;
    let mut next = |n| {
        state = state.wrapping_mul(6364136223846793005).wrapping_add(1);
        (state >> 20) as usize % n
    };
    let mut text = "无尽的故事 🌿\n".repeat(400);
    let mut buf = Buffer::new(text.clone());
    let mut snapshots = vec![];
    for i in 0..6000 {
        let lo = text.floor_char_boundary(next(text.len() + 1));
        let hi = text.ceil_char_boundary(lo + next((text.len() - lo + 1).min(21)));
        let insert = [
            "🐇",
            "é",
            "",
            "换行\n",
            "朦胧的夜色里",
            "\r\n",
            "abcdefghijklmnop",
            "01234567890123456789",
            "法棍🥖",
        ][next(9)];
        text.replace_range(lo..hi, insert);
        buf.splice(lo..hi, insert);
        assert_eq!(buf.len(), text.len());
        if i % 53 == 0 {
            assert_eq!(buf.full_text().unwrap(), text);
            assert_eq!(buf.line_count(), Some(text.matches('\n').count() + 1));
            assert_eq!(
                buf.line_number(lo),
                Some(text[..lo].matches('\n').count() + 1)
            );
            let row = next(buf.line_count().unwrap()) + 1;
            let offset = if row == 1 {
                0
            } else {
                text.match_indices('\n').nth(row - 2).unwrap().0 + 1
            };
            assert_eq!(buf.goto_line(row), Some(offset));
        }
        if i % 600 == 0 {
            snapshots.push((buf.clone(), text.clone()));
        }
    }
    assert_eq!(buf.full_text().unwrap(), text);
    for (old, expected) in snapshots {
        assert_eq!(old.full_text().unwrap(), expected);
    }
}

#[test]
fn long_line_chunks_reassemble_and_navigate() {
    for n in [
        0,
        1,
        3,
        4,
        9,
        37,
        WRAP - 2,
        WRAP - 1,
        WRAP,
        WRAP + 1,
        2 * WRAP - 5,
    ] {
        for ch in ["a", "汉", "🦦"] {
            let text = format!(
                "{}\n{}\r\n尾声\n{}",
                "a".repeat(n),
                ch.repeat(WRAP * 3 + 127),
                ch.repeat(WRAP * 2)
            );
            let buf = Buffer::new(&text);
            let mut start = 0;
            let mut joined = String::new();
            let mut prev = None;
            loop {
                let line = buf.line_from(start);
                assert_eq!(buf.line_start(start), start, "{n} {ch} {start}");
                assert!(line.text.len() <= WRAP * 2 + 4);
                assert!(text.is_char_boundary(line.start));
                assert!(text.is_char_boundary(line.end));
                assert_eq!(
                    buf.previous_line(start).map(|x| x.start),
                    prev,
                    "prev {n} {ch} {start}"
                );
                if line.end > line.start {
                    assert_eq!(
                        buf.line_start(line.end - 1),
                        start,
                        "{n} {ch} {start}..{}",
                        line.end
                    );
                }
                joined.push_str(&line.text);
                joined.push_str(&text[line.end..line.next]);
                if line.is_last() {
                    break;
                }
                prev = Some(start);
                assert!(line.next > start);
                start = line.next;
            }
            assert_eq!(joined, text);
        }
    }
}

#[test]
fn boundary_crlf_and_final_empty_line() {
    let text = "a\r\nb\nc\r\n";
    let b = Buffer::new(text);
    for (i, at) in [0, 0, 0, 3, 3, 5, 5, 5, 8].into_iter().enumerate() {
        assert_eq!(b.line_start(i), at);
    }
    assert_eq!(b.floor(2), 1);
    assert_eq!(b.line_at(2).text, "a");
    assert_eq!(b.line_at(text.len()).text, "");
    assert_eq!(b.goto_line(4), Some(text.len()));
}

#[test]
fn paged_save_with_edits_and_undo_across_file_replace() -> anyhow::Result<()> {
    let dir = tempdir()?;
    let path = dir.path().join("巨型.md");
    let mut f = std::fs::File::create(&path)?;
    let text = format!(
        "{}\r\n跨页 🐰\n{}",
        "天".repeat((PAGE - 2) / 3),
        "中文一行\r\n".repeat(230_000)
    );
    f.write_all(b"\xef\xbb\xbf")?;
    f.write_all(text.as_bytes())?;
    drop(f);
    let mut opened = storage::open(&path)?;
    assert_eq!(opened.encoding, Encoding::Utf8Bom);
    assert_eq!(opened.newline, "\r\n");
    let old = opened.buffer.clone();
    let mid = text.find('跨').unwrap();
    assert_eq!(old.line_at(mid).text, "跨页 🐰");
    opened.buffer.splice(mid..mid + 3, "穿过\n");
    let mut expected = text.clone();
    expected.replace_range(mid..mid + 3, "穿过\n");
    let stamp = storage::save(&path, &opened.buffer, opened.encoding, Some(opened.stamp))?;
    let mut result = String::new();
    std::fs::File::open(&path)?.read_to_string(&mut result)?;
    assert_eq!(&result[3..], expected);
    assert_eq!(old.full_text()?, text);
    // An atomic save does not join the background indexer for the old file.
    wait_for_index(&opened.buffer);
    assert_eq!(opened.buffer.line_count(), Some(230004));
    assert_eq!(opened.buffer.goto_line(3), Some(mid + "穿过\n".len()));
    storage::save(&path, &old, opened.encoding, Some(stamp))?;
    assert_eq!(storage::open(&path)?.buffer.full_text()?, text);
    Ok(())
}

#[test]
fn saves_refuse_conflicting_changes_and_preserve_encoding() -> anyhow::Result<()> {
    let dir = tempdir()?;
    let b = Buffer::new("原始\r\n内容");
    for encoding in [
        Encoding::Utf8,
        Encoding::Utf8Bom,
        Encoding::Utf16Le,
        Encoding::Utf16Be,
        Encoding::Gb18030,
    ] {
        let path = dir.path().join(format!("冲突-{encoding:?}.md"));
        let created = storage::save(&path, &b, encoding, None)?;
        let stamp = storage::save(&path, &b, encoding, Some(created))?;
        let opened = storage::open(&path)?;
        assert_eq!(opened.encoding, encoding);
        assert_eq!(opened.buffer.full_text()?, b.full_text()?);
        std::fs::write(&path, "外部改动，不能覆盖")?;
        assert!(storage::save(&path, &b, encoding, None).is_err());
        assert!(storage::save(&path, &b, encoding, Some(stamp)).is_err());
        assert_eq!(std::fs::read_to_string(&path)?, "外部改动，不能覆盖");
    }
    Ok(())
}
#[test]
fn recovery_reuses_saved_spans_even_after_a_second_save() -> anyhow::Result<()> {
    let mut original = Buffer::new("这一行保留\n".repeat(240_000));
    original.splice(150..166, "第一条");
    let mut saved = original.clone();
    saved.splice(0..0, "新开头\n");
    let mut changed = saved.clone();
    let mid = changed.floor(3500);
    changed.splice(mid..mid, "测试");
    changed.splice(0..3, "改");
    changed.splice(changed.len()..changed.len(), "尾声");
    let mut delta = vec![];
    changed.checkpoint(Some(&saved), &mut delta)?;
    assert!(delta.len() < 300, "{} bytes", delta.len());
    let new_file = Buffer::new(saved.full_text()?);
    let recovered = Buffer::restore_checkpoint(Some(&new_file), &mut delta.as_slice())?;
    assert_eq!(recovered.full_text()?, changed.full_text()?);
    assert!(Buffer::restore_checkpoint(None, &mut delta.as_slice()).is_err());
    assert!(Buffer::restore_checkpoint(Some(&new_file), &mut &delta[..delta.len() - 1]).is_err());
    let mut full = vec![];
    changed.checkpoint(None, &mut full)?;
    assert_eq!(
        Buffer::restore_checkpoint(None, &mut full.as_slice())?.full_text()?,
        changed.full_text()?
    );
    Ok(())
}
#[test]
fn paged_utf8_validation_and_truncated_read_protection() -> anyhow::Result<()> {
    let dir = tempdir()?;
    let path = dir.path().join("分页.md");
    for bad in [&b""[..], &b"\x80"[..], &b"\xf0\x9f"[..], &b"\0abc"[..]] {
        let mut bytes = format!("a{}", "你好兔子🐰\n".repeat(175_000)).into_bytes();
        bytes.extend_from_slice(bad);
        std::fs::write(&path, &bytes)?;
        let data = storage::open(&path)?;
        let buf = data.buffer;
        assert!(buf.len() > storage::PAGED_FROM);
        wait_for_index(&buf);
        assert_eq!(buf.bad_encoding(), !bad.is_empty());
        let tail = buf.line_at(buf.len());
        assert_eq!(tail.text.len(), tail.end - tail.start);
        if !bad.is_empty() {
            assert!(storage::save(&path, &buf, Encoding::Utf8, Some(data.stamp)).is_err());
            assert_eq!(std::fs::read(&path)?, bytes);
        }
    }
    Ok(())
}
#[test]
fn page_spanning_excerpt_survives_new_edits_and_an_output_race() -> anyhow::Result<()> {
    let dir = tempdir()?;
    let input = dir.path().join("输入.md");
    let output = dir.path().join("选区.md");
    let prefix = "你".repeat(21844);
    let target = "章节\r\n内容\n".repeat(11000);
    std::fs::write(&input, format!("{prefix}{target}{}", "长文".repeat(512000)))?;
    let mut buf = storage::open(&input)?.buffer;
    let cut = buf.slice(prefix.len() + 1..prefix.len() + target.len());
    buf.splice(0..buf.len(), "修改后");
    assert_eq!(cut.full_text()?, target);
    let result = storage::atomic_write(&output, None, |writer| {
        cut.write_to(writer)?;
        std::fs::write(&output, "抢先保存的版本")?;
        Ok(())
    });
    assert!(result.is_err());
    assert_eq!(std::fs::read_to_string(&output)?, "抢先保存的版本");
    Ok(())
}

fn reference_encoded(text: &str, enc: Encoding) -> Vec<u8> {
    let mut data = vec![];
    match enc {
        Encoding::Gb18030 => {
            let (v, _, had_error) = encoding_rs::GB18030.encode(text);
            assert!(!had_error);
            data.extend_from_slice(&v);
        }
        Encoding::Utf16Le | Encoding::Utf16LeRaw => {
            if enc == Encoding::Utf16Le {
                data.extend([0xff, 0xfe]);
            }
            data.extend(text.encode_utf16().flat_map(u16::to_le_bytes));
        }
        Encoding::Utf16Be | Encoding::Utf16BeRaw => {
            if enc == Encoding::Utf16Be {
                data.extend([0xfe, 0xff]);
            }
            data.extend(text.encode_utf16().flat_map(u16::to_be_bytes));
        }
        _ => unreachable!(),
    }
    data
}

#[test]
fn legacy_page_boundaries_seeks_atomic_save_and_transcode() -> anyhow::Result<()> {
    let folder = tempdir()?;
    for enc in [Encoding::Utf16Le, Encoding::Utf16Be, Encoding::Gb18030] {
        // Put an emoji on a split surrogate pair or 4-byte GB18030 sequence.
        let pad = if enc == Encoding::Gb18030 {
            PAGE / 3 - 8 - 3
        } else {
            PAGE / 4 - 2
        };
        let mut text = format!("中{}🎉\r\n", "x".repeat(pad));
        text.push_str(&"正文🦦𠮷•⚡🐇 今天 9:30\r\n短\n  - [x] 一二🌿\r\n".repeat(58_000));
        let file = folder.path().join(format!("{enc:?}.md"));
        let data = reference_encoded(&text, enc);
        assert!(data.len() > storage::PAGED_FROM);
        std::fs::write(&file, &data)?;
        let mut decoded = String::new();
        let mut progress = 0;
        let opened = storage::open_progress(&file, None, |page| {
            assert_eq!(page.encoding, enc);
            assert_eq!(page.stamp.len as usize, data.len());
            assert!(page.bytes_read > progress && page.text.len() <= PAGE);
            progress = page.bytes_read;
            decoded.push_str(page.text);
            Ok(())
        })?;
        assert_eq!(opened.newline, "\r\n");
        assert_eq!(data.len(), progress);
        assert!(decoded == text);
        let b = opened.buffer;
        assert_eq!(b.indexed(), 1.);
        assert_eq!(b.len(), text.len());
        assert!(b.full_text()? == text);
        let starts: Vec<_> = std::iter::once(0)
            .chain(text.match_indices('\n').map(|(i, _)| i + 1))
            .collect();
        assert_eq!(b.line_count(), Some(starts.len()));
        assert!(b.goto_line(starts.len() + 1).is_none());
        for i in 0..800usize {
            let n = (i * 4289) % starts.len();
            let start = starts[n];
            assert_eq!(b.goto_line(n + 1), Some(start), "{enc:?} {n}");
            assert_eq!(b.line_number(start), Some(n + 1));
            let pos = (i * 33181) % text.len();
            let end = (pos + 79).min(text.len());
            assert_eq!(b.try_bytes(pos..end)?, &text.as_bytes()[pos..end]);
        }
        let mut edited = b.clone();
        let mut expect = text.clone();
        for (p, insert) in [
            (starts[starts.len() - 1], "尾 ■"),
            (starts[90001], "中间\n"),
            (0, "# 开头\r\n"),
        ] {
            edited.splice(p..p, insert);
            expect.insert_str(p, insert);
        }
        storage::save(&file, &edited, enc, Some(opened.stamp))?;
        assert!(std::fs::read(&file)? == reference_encoded(&expect, enc));
        assert!(b.full_text()? == text);
        let converted = file.with_extension("txt");
        storage::save(&converted, &edited, Encoding::Utf8, None)?;
        assert!(std::fs::read_to_string(converted)? == expect);
        let mut delta = vec![];
        edited.checkpoint(Some(&b), &mut delta)?;
        assert!(delta.len() < 200);
        let restored = Buffer::restore_checkpoint(Some(&b), &mut delta.as_slice())?;
        assert!(restored.full_text()? == expect);
    }
    Ok(())
}

#[test]
fn legacy_raw_no_bom_and_split_utf8_in_memory() -> anyhow::Result<()> {
    let dir = tempdir()?;
    for enc in [
        Encoding::Utf16LeRaw,
        Encoding::Utf16BeRaw,
        Encoding::Gb18030,
    ] {
        for repeats in [1, 33] {
            let text = format!("{}🦦🎉跨页\r\n", "a".repeat(PAGE - 1)).repeat(repeats);
            let file = dir.path().join(format!("raw-{enc:?}-{repeats}.md"));
            storage::save(&file, &Buffer::new(&text), enc, None)?;
            assert!(std::fs::read(&file)? == reference_encoded(&text, enc));
            let opened = storage::open_progress(&file, Some(enc), |_| Ok(()))?;
            assert_eq!(opened.encoding, enc);
            assert!(opened.buffer.full_text()? == text);
        }
    }
    Ok(())
}

#[test]
fn legacy_decode_cancels_and_refuses_damaged_input() -> anyhow::Result<()> {
    let dir = tempdir()?;
    let path = dir.path().join("旧文稿.md");
    for enc in [Encoding::Utf16Le, Encoding::Utf16Be, Encoding::Gb18030] {
        let original = reference_encoded(&"中🐇中文\n".repeat(220000), enc);
        std::fs::write(&path, &original)?;
        let mut pages = 0;
        assert!(
            storage::open_progress(&path, None, |_| {
                pages += 1;
                if pages >= 4 {
                    Err(std::io::ErrorKind::Interrupted.into())
                } else {
                    Ok(())
                }
            })
            .is_err()
        );
        assert_eq!(pages, 4);
        let mut bad = original.clone();
        bad.push(0x90);
        std::fs::write(&path, &bad)?;
        assert!(storage::open(&path).is_err());
        assert!(std::fs::read(&path)? == bad);
        let mut mid = original;
        mid[PAGE * 4 - 1..PAGE * 4 + 3].fill(0);
        std::fs::write(&path, &mid)?;
        assert!(storage::open(&path).is_err());
    }
    std::fs::write(&path, b"\xef\xbb\xbf\xd6\xd0")?;
    assert!(storage::open(&path).is_err());
    assert!(storage::open_progress(&path, Some(Encoding::Gb18030), |_| Ok(())).is_err());
    Ok(())
}
