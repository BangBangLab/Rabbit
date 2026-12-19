use super::*;

#[test]
fn scope_option_changes_and_page_cache() {
    let ctx = Context::default();
    let mut tab = Tab::blank(1);
    tab.edit = rabbit_markdown::edit::Editor::text(
        "# 首章\n\n正文。\n\n# 第二章\n\n文字。\n\n# 第三章\n\n最后一段。\n",
    );
    let mut dialog = Print::new(
        &tab,
        tab.edit.buf.clone(),
        "全文",
        "paper.pdf".into(),
        PdfSettings::default(),
    );
    dialog.start(&ctx);
    dialog.options.landscape = true;
    dialog.options.chapters = true;
    dialog.invalidate(&ctx);
    dialog.changed_at = -1.;
    let wait = |dialog: &mut Print| {
        let start = std::time::Instant::now();
        while !dialog.ready() {
            dialog.poll(&ctx);
            dialog.start(&ctx);
            assert!(start.elapsed() < Duration::from_secs(8));
            std::thread::sleep(Duration::from_millis(8));
        }
        assert!(dialog.error.is_none(), "{:?}", dialog.error);
    };
    wait(&mut dialog);
    assert_eq!(dialog.total, 3);
    assert!(dialog.pages[0].texture.resolution()[0] > dialog.pages[0].texture.resolution()[1]);
    let data = dialog.doc.clone().unwrap();
    dialog.go(2);
    wait(&mut dialog);
    dialog.go(0);
    assert!(dialog.ready());
    assert!(Arc::ptr_eq(&data, dialog.doc.as_ref().unwrap()));
    assert_eq!(dialog.pages.len(), 2);
}
