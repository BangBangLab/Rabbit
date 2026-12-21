use super::*;

#[test]
fn background_conversion_reports_errors_and_preserves_unsaved_editor() {
    use crate::app::Cmd;
    let dir = tempfile::tempdir().unwrap();
    let paths = ["报告.html", "报告.tex", "附件.pdf"].map(|p| dir.path().join(p));
    for (p, s) in paths
        .iter()
        .zip(["<h1>项目</h1>", r"\section{研究}", "这是无效 PDF"])
    {
        std::fs::write(p, s).unwrap();
    }
    let mut h = Harness::new("尚未保存");
    h.app.apply(Cmd::Batch);
    h.app.batch.add(paths.clone());
    h.app.batch.add(paths);
    h.idle();
    h.event(Event::Text("不应该写进正文".into()));
    assert_eq!(h.text(), "尚未保存");
    h.app.start_batch();
    assert_eq!(h.app.jobs.pending(), 1);
    h.app.batch.visible = false;
    h.key(Key::End, CTRL);
    h.event(Event::Text("。".into()));
    h.drain();
    assert!(h.app.batch.finished && h.app.batch.running.is_none());
    assert_eq!(h.app.batch.reports.len(), 3);
    assert_eq!(h.app.batch.summary(), "成功 2 份，失败 1 份");
    let out = dir.path().join("Rabbit 导出");
    assert_eq!(
        std::fs::read_to_string(out.join("报告.md")).unwrap().trim(),
        "# 项目"
    );
    assert_eq!(
        std::fs::read_to_string(out.join("报告-2.md"))
            .unwrap()
            .trim(),
        "# 研究"
    );
    assert!(!out.join("附件.md").exists());
    assert_eq!(h.text(), "尚未保存。");
    assert!(h.editor().dirty());
    h.app.apply(Cmd::Batch);
    h.idle();
    h.key(Key::Escape, Modifiers::NONE);
    assert!(!h.app.batch.visible);
}

#[test]
fn conversion_queue_stops_between_files_and_is_restartable() {
    use std::sync::atomic::Ordering;
    let d = tempfile::tempdir().unwrap();
    let mut h = Harness::new("");
    for i in 0..20 {
        let file = d.path().join(format!("file-{i}.md"));
        std::fs::write(&file, format!("# 章节 {i}\n\n公式 $a+b$")).unwrap();
        h.app.batch.add([file]);
    }
    h.app.batch.format = rabbit_markdown::convert::Format::Html;
    h.app.start_batch();
    h.app
        .batch
        .running
        .as_ref()
        .unwrap()
        .store(true, Ordering::Relaxed);
    h.drain();
    assert!(h.app.batch.finished && h.app.batch.reports.len() < 20);
    h.app.start_batch();
    h.drain();
    assert_eq!(h.app.batch.reports.len(), 20);
    for report in &h.app.batch.reports {
        assert!(report.result.is_ok());
        let html = std::fs::read_to_string(&report.path).unwrap();
        assert!(html.starts_with("<!doctype html>"));
        assert!(html.contains("<title>章节 ") && html.contains("data:image/svg+xml;base64,"));
        assert!(html.trim_end().ends_with("</body></html>"));
    }
}

#[test]
fn pdf_import_uses_the_preview_snapshot_and_keeps_unsaved_work() {
    use rabbit_markdown::convert::pdf::{self, PdfSettings};
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("三章.PDF");
    let doc = pdf::compose(
        &rabbit_markdown::buffer::Buffer::new(
            "# 早晨\n\n初晴。\n\n# 中午\n\n小雨。\n\n# 傍晚\n\n放晴。\n",
        ),
        tmp.path(),
        PdfSettings {
            chapters: true,
            ..Default::default()
        },
    )
    .unwrap();
    std::fs::write(&path, doc.bytes.as_slice()).unwrap();
    let mut h = Harness::new("手记");
    h.key(Key::End, CTRL);
    h.event(Event::Text("还没保存".into()));
    h.key(Key::A, CTRL);
    let selection = h.editor().sel;
    let ready = |h: &Harness| h.app.overlays.print.as_ref().is_some_and(|d| d.ready());
    h.app.preview_pdf(path.clone());
    h.until(ready);
    assert_eq!(h.app.overlays.print.as_ref().unwrap().position(), (1, 3));
    h.click(pos2(998., 132.));
    h.event(Event::Text("4-5".into()));
    h.key(Key::Enter, CTRL);
    assert!(h.app.overlays.print.is_some(), "out-of-range selection");
    h.key(Key::Escape, Modifiers::NONE);
    assert!(h.app.overlays.print.is_none());
    assert_eq!(h.text(), "手记还没保存");
    assert_eq!(h.editor().sel, selection);
    h.app.preview_pdf(path.clone());
    h.until(ready);
    h.key(Key::PageDown, Modifiers::NONE);
    h.until(ready);
    assert_eq!(h.app.overlays.print.as_ref().unwrap().position(), (2, 3));
    h.click(pos2(925., 132.));
    std::fs::write(&path, b"replaced after preview").unwrap();
    h.key(Key::Enter, CTRL);
    assert!(h.app.overlays.print.is_none());
    h.until(|h| h.app.loading.is_empty());
    assert_eq!(h.app.session.tabs().len(), 2);
    assert!(h.app.tab().title.contains("第 2 页"));
    assert!(h.text().contains("中午") && h.text().contains("小雨"));
    assert!(!h.text().contains("早晨") && !h.text().contains("傍晚"));
    assert_eq!(std::fs::read(&path).unwrap(), b"replaced after preview");
    h.app.switch(0);
    assert_eq!(h.editor().sel, selection);
    assert!(h.editor().dirty());
    h.key(Key::Z, CTRL);
    assert_eq!(h.text(), "手记");
}

#[test]
fn proof_is_modal_and_keyboard_navigation_never_edits_the_note() {
    let source = "# 正文\n\n第一段。\n\n<!-- pagebreak -->\n\n第二段。";
    let mut h = Harness::new(source);
    h.key(Key::P, CTRL);
    h.until(|h| h.app.overlays.print.as_ref().is_some_and(|d| d.ready()));
    assert_eq!(h.app.overlays.print.as_ref().unwrap().position(), (1, 2));
    h.key(Key::PageDown, Modifiers::NONE);
    h.until(|h| h.app.overlays.print.as_ref().is_some_and(|d| d.ready()));
    assert_eq!(h.app.overlays.print.as_ref().unwrap().position(), (2, 2));
    h.event(Event::Text("不要写入".into()));
    h.key(Key::Home, Modifiers::NONE);
    assert_eq!(h.app.overlays.print.as_ref().unwrap().position(), (1, 2));
    h.key(Key::Escape, Modifiers::NONE);
    assert!(h.app.overlays.print.is_none());
    assert_eq!(h.text(), source);
    assert!(!h.editor().dirty());
    h.key(Key::A, CTRL);
    h.key(
        Key::Enter,
        Modifiers {
            shift: true,
            ..CTRL
        },
    );
    assert!(h.text().starts_with(source));
    assert!(h.text().ends_with("<!-- pagebreak -->\n"));
    h.key(Key::Z, CTRL);
    assert_eq!(h.text(), source);
}

#[test]
fn volume_preview_export_and_background_edit_are_independent() {
    let tmp = tempfile::tempdir().unwrap();
    let mut h = Harness::new("# 章一\n\n昨天\n\n## 节 A\n\n上午\n\n# 章二\n\n今天\n");
    let src = h.text();
    h.app.apply(crate::app::Cmd::Volumes);
    h.app.volumes.settings.level = 1;
    h.app.volumes.parent = Some(tmp.path().into());
    h.until(|h| h.app.volumes.planned.is_some());
    let planned = |h: &Harness| {
        h.app
            .volumes
            .planned
            .as_ref()
            .unwrap()
            .as_ref()
            .unwrap()
            .len()
    };
    assert_eq!(planned(&h), 2);
    h.app.volumes.settings.level = 2;
    h.idle();
    h.until(|h| h.app.volumes.planned.is_some());
    assert_eq!(planned(&h), 3);
    h.event(Event::Text("不应写入".into()));
    assert_eq!(h.text(), src);
    h.key(Key::Enter, CTRL);
    h.key(Key::Escape, Modifiers::NONE);
    assert!(!h.app.volumes.visible);
    h.event(Event::Text("新内容".into()));
    assert!(h.text().contains("新内容"));
    h.until(|h| h.app.jobs.is_idle());
    let done = h.app.volumes.done.as_ref().expect("finished in background");
    assert_eq!(done.count, 3);
    assert!(done.index.is_file());
    let html = std::fs::read_to_string(done.index.with_file_name("part-00001.html")).unwrap();
    assert!(html.contains("昨天") && !html.contains("新内容"));
    h.app.apply(crate::app::Cmd::Volumes);
    h.idle();
    assert!(h.app.volumes.visible && h.app.volumes.done.is_some());
}

#[test]
fn cancelled_volume_export_can_be_retried() {
    let tmp = tempfile::tempdir().unwrap();
    let mut h = Harness::new("# 一\n\n正文。\n\n# 二\n\n结尾。");
    h.app.apply(crate::app::Cmd::Volumes);
    h.app.volumes.parent = Some(tmp.path().into());
    h.app.volumes.settings.level = 1;
    h.app.start_volumes();
    h.app.volumes.running.as_ref().unwrap().cancel();
    h.until(|h| h.app.jobs.is_idle());
    assert!(h.app.volumes.running.is_none() && h.app.volumes.done.is_none());
    assert_eq!(std::fs::read_dir(tmp.path()).unwrap().count(), 0);
    h.app.start_volumes();
    h.until(|h| h.app.jobs.is_idle());
    assert_eq!(h.app.volumes.done.as_ref().unwrap().count, 2);
}
