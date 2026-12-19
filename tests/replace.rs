use rabbit_markdown::{
    buffer::Buffer,
    edit::{Destination, Editor, Selection},
    search::{Options, ReplaceAll, find_with},
};
use std::cell::Cell;

#[test]
fn replace_all_is_not_limited_by_the_search_preview() {
    for regex in [false, true] {
        let doc = "蓝色甲\r\n蓝色乙\r\n".repeat(60_003);
        let mut e = Editor::new(Buffer::new(doc.clone()), "\r\n", true);
        let options = Options {
            regex,
            ..Default::default()
        };
        let query = if regex { r"蓝色(?P<tag>.)" } else { "蓝色" };
        let template = if regex {
            r"蔚蓝色${tag}\n"
        } else {
            "蔚蓝色"
        };
        let m = find_with(&e.buf, query, options, || false).unwrap();
        assert!(m.capped);
        let at = doc.len() - 5;
        e.navigation.remember(Destination {
            top: 0,
            offset: 2.0,
            sel: Selection::at(at),
        });
        e.select(0, 6);
        let op = ReplaceAll {
            query,
            options,
            template,
            newline: e.newline,
        };
        let edits = op.prepare(e.pending_edits(), || false).unwrap();
        assert_eq!(edits.count(), 120_006);
        assert!(e.apply_edits(edits));
        let mut expected = doc.replace("蓝色", "蔚蓝色");
        if regex {
            expected = expected.replace("\r\n", "\r\n\r\n");
        }
        assert_eq!(e.buf.full_text().unwrap(), expected);
        assert_eq!(
            e.buf.line_count(),
            Some(if regex { 240_013 } else { 120_007 })
        );
        let prev = e
            .navigation
            .travel(
                Destination {
                    top: 0,
                    offset: 0.,
                    sel: e.sel,
                },
                false,
            )
            .unwrap();
        assert_eq!(
            prev.sel.head,
            if regex {
                expected.len() - 16
            } else {
                expected.len() - 5
            }
        );
        e.undo();
        assert_eq!(e.selected(), "蓝色");
        assert!(!e.can_undo());
        assert_eq!(e.buf.full_text().unwrap(), doc);
        assert!(!e.dirty());
        e.redo();
        assert_eq!(e.buf.full_text().unwrap(), expected);
    }
}

#[test]
fn cancellation_stale_edits_and_invalid_ranges_do_not_commit() {
    let mut e = Editor::text("蓝色\r\n".repeat(120_000));
    let mut batch = e.pending_edits();
    assert!(batch.push(&(1..3), "").is_err());
    assert!(batch.push(&(0..7), "").is_err());
    batch.push(&(0..6), "绿").unwrap();
    assert!(batch.push(&(3..6), "").is_err());
    let done = batch.finish().unwrap();
    e.insert("保留");
    e.undo();
    assert!(!e.apply_edits(done));
    e.redo();
    assert_eq!(e.current().text, "保留蓝色");
    let cancel = Cell::new(0);
    let op = ReplaceAll {
        query: "蓝色",
        options: Options::default(),
        template: "绿色",
        newline: "\n",
    };
    let result = op.prepare(e.pending_edits(), || {
        cancel.set(cancel.get() + 1);
        cancel.get() > 4
    });
    assert!(result.is_err());
    assert_eq!(e.current().text, "保留蓝色");
    assert_eq!(e.revision, 3);
}

#[test]
fn random_nonoverlapping_edits_and_dense_zero_width_matches() {
    let mut seed = 17u32;
    let mut rnd = || {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        seed as usize
    };
    let s = "abc123\n".repeat(60_000);
    let mut e = Editor::text(s.clone());
    let mut pending = e.pending_edits();
    let mut at = 0;
    let mut expected = String::new();
    while at < s.len() {
        let stop = (at + rnd() % 241).min(s.len());
        let end = (stop + rnd() % 10).min(s.len());
        expected.push_str(&s[at..stop]);
        let value = ["", "哈哈", "🦀", "\n", "0"][rnd() % 5];
        pending.push(&(stop..end), value).unwrap();
        expected.push_str(value);
        at = end;
    }
    assert!(e.apply_edits(pending.finish().unwrap()));
    assert_eq!(e.buf.full_text().unwrap(), expected);
    assert_eq!(e.buf.line_count(), Some(expected.matches('\n').count() + 1));
    e.undo();
    let op = ReplaceAll {
        query: r"^",
        options: Options {
            regex: true,
            ..Default::default()
        },
        template: "> ",
        newline: "\n",
    };
    let done = op.prepare(e.pending_edits(), || false).unwrap();
    assert_eq!(done.count(), 60_001);
    assert!(e.apply_edits(done));
    assert_eq!(
        e.buf.full_text().unwrap(),
        format!("> {}", s.replace('\n', "\n> "))
    );
}
