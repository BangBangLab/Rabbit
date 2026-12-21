use super::*;
use rabbit_markdown::storage;
use std::fs;

fn collect(req: Request) -> Result<(Vec<Item>, Stats)> {
    let mut rows = vec![];
    let mut stats = Stats::default();
    run(req, &AtomicBool::new(false), |m| match m {
        Update::Rows(batch, _) => rows.extend(batch),
        Update::Done(s) => stats = s,
        Update::Error(e) => panic!("{e}"),
    })?;
    Ok((rows, stats))
}

#[test]
fn exact_match_after_ranking_trims_earlier_candidates_is_first() -> Result<()> {
    let buf = Buffer::new("");
    let snapshots = (0..=2 * MAX_ROWS)
        .rev()
        .map(|i| Snapshot {
            id: i as u64,
            revision: 1,
            title: if i == 0 {
                "rabbit.md".into()
            } else {
                format!("rabbit-{i:04}.md")
            },
            path: None,
            buf: buf.clone(),
            dirty: false,
        })
        .collect();
    let (rows, stats) = collect(Request {
        root: None,
        snapshots,
        query: "Rabbit".into(),
        content: false,
        case: false,
    })?;
    assert!(stats.capped);
    assert_eq!(stats.hits, 2 * MAX_ROWS + 1);
    assert_eq!(rows.len(), MAX_ROWS);
    assert_eq!(rows[0].title, "rabbit.md");
    assert_eq!(rows[1].title, "rabbit-0001.md");
    Ok(())
}

#[test]
fn folder_includes_unsaved_buffers_skips_hidden_and_decodes_mixed_files() -> Result<()> {
    let d = tempfile::tempdir()?;
    let root = d.path().join("笔记");
    let part = root.join("第二章");
    fs::create_dir_all(&part)?;
    for hidden in [".git", "node_modules", "target", "build", "rabbit-assets"] {
        fs::create_dir(root.join(hidden))?;
        fs::write(root.join(hidden).join("忽略.md"), "搜寻")?;
    }
    fs::write(root.join("资料.docx"), "搜寻")?;
    fs::write(root.join(".私有.md"), "搜寻")?;
    fs::write(root.join("note.md"), "磁盘副本")?;
    fs::write(
        part.join("末尾.md"),
        format!("\u{feff}{}\n搜寻", "a".repeat(3 * PAGE)),
    )?;
    let utf: Vec<u8> = "\u{feff}搜寻"
        .encode_utf16()
        .flat_map(u16::to_le_bytes)
        .collect();
    fs::write(part.join("表格.TXT"), utf)?;
    let (gb, _, _) = encoding_rs::GB18030.encode("甲 搜寻");
    fs::write(part.join("数据.markdown"), gb)?;
    let req = |s: &str, content| Request {
        root: Some(root.clone()),
        snapshots: vec![Snapshot {
            id: 8,
            revision: 13,
            title: "note.md".into(),
            path: Some(root.join("note.md")),
            buf: Buffer::new("改动 搜寻"),
            dirty: true,
        }],
        query: s.into(),
        content,
        case: false,
    };
    let (rows, stats) = collect(req("搜寻", true))?;
    assert_eq!(stats.files, 4);
    assert_eq!(rows.len(), 4, "{rows:#?}");
    assert!(rows[0].edited);
    assert!(matches!(
        &rows[0].location.source,
        Source::Open {
            id: 8,
            revision: 13
        }
    ));
    let row = rows.iter().find(|r| r.title == "末尾.md").unwrap();
    assert_eq!(row.location.found.as_ref().unwrap().0.start, PAGE * 3 + 1);
    assert_eq!(row.preview.as_ref().unwrap().line, 2);
    assert!(collect(req("磁盘副本", true))?.0.is_empty());
    assert_eq!(
        collect(req("第二章 数据", false))?.0[0].title,
        "数据.markdown"
    );
    let cancel = AtomicBool::new(true);
    run(req("搜寻", true), &cancel, |_| {
        panic!("取消后不能再发送结果")
    })?;
    Ok(())
}
#[test]
fn workspace_reads_paged_gb_and_utf16_at_the_same_offsets_as_the_editor() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path().to_owned();
    let prefix = "小兔子 🐇\r\n".repeat(230001);
    let tail = "行末目标";
    let text = Buffer::new(format!("{prefix}{tail}"));
    use storage::Encoding::*;
    for enc in [Gb18030, Utf16Le, Utf16Be] {
        let file = root.join(format!("{enc:?}.md"));
        let stamp = storage::save(&file, &text, enc, None)?;
        assert!(stamp.len as usize >= storage::PAGED_FROM);
    }
    let (rows, stats) = collect(Request {
        root: Some(root),
        snapshots: vec![],
        query: tail.to_string(),
        content: true,
        case: true,
    })?;
    assert_eq!(stats.skipped, 0);
    assert_eq!(rows.len(), 3);
    for item in rows {
        assert_eq!(item.preview.unwrap().line, 230002);
        assert_eq!(item.location.found.unwrap().0, prefix.len()..text.len());
    }
    Ok(())
}
#[test]
fn capped_matches_and_name_ranking() -> Result<()> {
    let mk = |title: &str| Snapshot {
        id: 1,
        revision: 1,
        title: title.into(),
        path: None,
        buf: Buffer::new("abc\n".repeat(PER_FILE * 5)),
        dirty: true,
    };
    let req = |query: &str, content| Request {
        root: None,
        snapshots: vec![mk("ABC-1.md"), mk("abc.md"), mk("zabc.md")],
        query: query.into(),
        content,
        case: true,
    };
    assert_eq!(collect(req("abc", false))?.0[0].title, "abc.md");
    assert_eq!(collect(req("ABC", true))?.0.len(), 0);
    let (rows, s) = collect(req("abc", true))?;
    assert_eq!(rows.len(), PER_FILE * 3);
    assert!(s.capped);
    Ok(())
}
