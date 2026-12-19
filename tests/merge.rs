use rabbit_markdown::{
    buffer::Buffer,
    edit::Editor,
    merge::{Choice, Comparison, Origin},
    storage,
};
use std::sync::atomic::AtomicBool;

fn diff(old: &str, local: &str, disk: &str) -> Comparison {
    Comparison::analyze(
        &Buffer::new(old),
        &Buffer::new(local),
        &Buffer::new(disk),
        &AtomicBool::new(false),
    )
    .unwrap()
}

fn apply(plan: &Comparison, choices: &[Choice]) -> Editor {
    let mut edit = Editor::new(plan.local().clone(), "\n", false);
    edit.mark_saved(plan.base().clone());
    edit.mov(edit.buf.len(), false);
    let pending = plan
        .prepare(choices, edit.sel.head, "\n", &AtomicBool::new(false))
        .unwrap();
    assert!(edit.accept_merge(pending, "\n"));
    assert!(edit.saved_snapshot().is_some());
    edit
}

#[test]
fn disjoint_edits_are_suggested_across_lines_and_within_one_line() {
    let old = "标题 2024 · 春\n一\n二\n三\n";
    let mine = "标题 2025 · 春\n一\n二\n我改的\n";
    let disk = "标题 2024 · 夏\n一\n磁盘版\n三\n";
    let plan = diff(old, mine, disk);
    let expected = "标题 2025 · 夏\n一\n磁盘版\n我改的\n";
    assert_eq!(
        plan.suggestions(),
        [Choice::Combined, Choice::Disk, Choice::Local]
    );
    let mut edit = apply(&plan, &plan.suggestions());
    assert_eq!(edit.buf.full_text().unwrap(), expected);
    assert_eq!(edit.sel.head, expected.len());
    assert!(edit.dirty());
    assert!(edit.saved_snapshot().unwrap().same(plan.disk()));
    edit.undo();
    assert_eq!(edit.buf.full_text().unwrap(), mine);
    edit.redo();
    assert_eq!(edit.buf.full_text().unwrap(), expected);
}

#[test]
fn identical_edits_disappear_and_overlapping_edits_require_a_choice() {
    let plan = diff("初稿\r\nA\r\nB", "新稿\r\nA\r\n甲", "新稿\r\nA\r\n乙");
    assert_eq!(plan.changes().len(), 1);
    assert_eq!(plan.changes()[0].origin, Origin::Conflict);
    assert!(
        plan.prepare(&plan.suggestions(), 0, "\r\n", &AtomicBool::new(false))
            .is_err()
    );
    assert_eq!(plan.resolved(0, &Choice::Both, "\r\n").unwrap(), "甲\r\n乙");
    assert_eq!(
        apply(&plan, &[Choice::Both]).buf.full_text().unwrap(),
        "新稿\r\nA\r\n甲\n乙"
    );
    assert_eq!(
        apply(&plan, &[Choice::Manual("由我决定".into())])
            .buf
            .full_text()
            .unwrap(),
        "新稿\r\nA\r\n由我决定"
    );
    assert!(apply(&plan, &[Choice::Local]).dirty());
    assert!(!apply(&plan, &[Choice::Disk]).dirty());
    let plan = diff("旧\n", "改完\n", "改完\n");
    assert!(plan.changes().is_empty());
    assert!(!apply(&plan, &[]).dirty());
}

#[test]
fn numbers_words_newline_insertions_and_deletions_are_conservative() {
    for (old, local, disk) in [
        ("价格 100", "价格 200", "价格 105"),
        ("ABC", "aBC", "ABc"),
        ("🐇\n", "兔\n", "🐰\n"),
        ("A\n", "甲\nA\n", "乙\nA\n"),
        ("A\nB\n", "B\n", "AA\nB\n"),
        ("e\u{301}", "e\u{308}", "e\u{304}"),
        ("👩‍💻", "👨‍💻", "👩‍🔬"),
        ("", "写入", "删除"),
    ] {
        let plan = diff(old, local, disk);
        assert_eq!(
            plan.suggestions(),
            [Choice::Undecided],
            "{old} → {local} / {disk}"
        );
    }
    let plan = diff("一\n二\n", "开头\n一\n二\n", "第一\n二\n");
    assert_eq!(
        apply(&plan, &plan.suggestions()).buf.full_text().unwrap(),
        "开头\n第一\n二\n"
    );
}

#[test]
fn no_op_boundary_changes_and_equal_insertions_recreate_both_inputs() {
    let alphabet = [
        "",
        "甲",
        "甲\n",
        "乙\n",
        "甲\n乙\n",
        "\n甲\n",
        "甲\r\n甲",
        "乙\n乙",
        "甲\n甲\n乙",
        "🐇\n",
    ];
    for old in alphabet {
        for mine in alphabet {
            for disk in alphabet {
                let plan = diff(old, mine, disk);
                verify_ranges(&plan, mine, disk);
                assert_eq!(
                    apply(&plan, &vec![Choice::Local; plan.changes().len()])
                        .buf
                        .full_text()
                        .unwrap(),
                    mine
                );
                assert_eq!(
                    apply(&plan, &vec![Choice::Disk; plan.changes().len()])
                        .buf
                        .full_text()
                        .unwrap(),
                    disk
                );
                if mine == old || disk == old || mine == disk {
                    let merged = apply(&plan, &plan.suggestions());
                    assert_eq!(
                        merged.buf.full_text().unwrap(),
                        if mine == old { disk } else { mine }
                    );
                }
            }
        }
    }
}

fn verify_ranges(plan: &Comparison, mine: &str, disk: &str) {
    let (mut l, mut r) = (0, 0);
    let mut expected = String::new();
    let mut choices = vec![];
    for (i, c) in plan.changes().iter().enumerate() {
        assert_eq!(mine[l..c.local.start], disk[r..c.disk.start]);
        assert_ne!(mine[c.local.clone()], disk[c.disk.clone()]);
        expected.push_str(&mine[l..c.local.start]);
        if i % 2 == 0 {
            choices.push(Choice::Disk);
            expected.push_str(&disk[c.disk.clone()]);
        } else {
            choices.push(Choice::Local);
            expected.push_str(&mine[c.local.clone()]);
        }
        l = c.local.end;
        r = c.disk.end;
    }
    assert_eq!(mine[l..], disk[r..]);
    expected.push_str(&mine[l..]);
    assert_eq!(apply(plan, &choices).buf.full_text().unwrap(), expected);
}

#[test]
fn randomized_repeated_lines_preserve_every_unchanged_byte() {
    let mut seed = 49142u64;
    let mut next = |n: usize| {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
        (seed >> 32) as usize % n
    };
    let words = ["\n", "a\n", "甲\r\n", "乙\n", "丙\n", "**粗体**\n", "👋🏼\n"];
    for _ in 0..1500 {
        let base = (0..next(40))
            .map(|_| words[next(words.len())])
            .collect::<Vec<_>>();
        let mut change = || {
            let mut copy = base.clone();
            for _ in 0..1 + next(8) {
                let i = next(copy.len() + 1);
                let j = i + next(copy.len() + 1 - i);
                let count = next(5);
                copy.splice(i..j, (0..count).map(|_| words[next(words.len())]));
            }
            copy.concat()
        };
        let (local, disk) = (change(), change());
        let plan = diff(&base.concat(), &local, &disk);
        verify_ranges(&plan, &local, &disk);
    }
}

#[test]
fn sparse_edits_to_large_paged_files_are_separate_and_cancellable() {
    use std::io::Write;
    let dir = tempfile::tempdir().unwrap();
    let write = |name: &str, updated: bool| {
        let path = dir.path().join(name);
        let mut out = std::io::BufWriter::new(std::fs::File::create(&path).unwrap());
        for i in 0..420_000 {
            if updated && (i == 108 || i == 419_774) {
                writeln!(out, "改动 {i}").unwrap();
            }
            writeln!(out, "第 {i} 行 · a repeated line").unwrap();
        }
        drop(out);
        storage::open(&path).unwrap().buffer
    };
    let base = write("a.md", false);
    let mut mine = base.clone();
    mine.splice(0..0, "前言\n");
    let disk = write("b.md", true);
    let plan = Comparison::analyze(&base, &mine, &disk, &AtomicBool::new(false)).unwrap();
    assert!(!plan.coarse);
    assert_eq!(
        plan.suggestions(),
        [Choice::Local, Choice::Disk, Choice::Disk]
    );
    let merged = apply(&plan, &plan.suggestions());
    assert_eq!(merged.buf.len(), disk.len() + "前言\n".len());
    assert_eq!(merged.buf.text(0.."前言\n".len()), "前言\n");
    assert!(
        plan.prepare(&plan.suggestions(), 0, "\n", &AtomicBool::new(true))
            .is_err()
    );
    assert!(Comparison::analyze(&base, &mine, &disk, &AtomicBool::new(true)).is_err());
}

#[test]
fn stale_snapshot_cannot_overwrite_a_newer_change_or_save() {
    let plan = diff("a", "A", "B");
    for save in [false, true] {
        let mut edit = Editor::new(plan.local().clone(), "\n", false);
        edit.mark_saved(plan.base().clone());
        let prepared = plan
            .prepare(&[Choice::Disk], 0, "\n", &AtomicBool::new(false))
            .unwrap();
        if save {
            edit.mark_saved(edit.buf.clone());
        } else {
            edit.insert("!");
        }
        let before = edit.buf.clone();
        assert!(!edit.accept_merge(prepared, "\n"));
        assert!(edit.buf.same(&before));
    }
}
