use super::*;

#[test]
fn html_table_renders_clicks_into_cell_and_live_previews() {
    let source = concat!(
        "# 报表\n\n",
        "<table>\n",
        "  <caption>季度指标</caption>\n",
        "  <thead>\n",
        "    <tr><th rowspan=\"2\">部门</th><th colspan=\"2\">结果</th></tr>\n",
        "    <tr><th>目标</th><th>完成</th></tr>\n",
        "  </thead>\n",
        "  <tbody>\n",
        "    <tr><td>研发部</td><td>100</td><td><strong>125</strong></td></tr>\n",
        "  </tbody>\n",
        "</table>\n\n",
        "正文结尾",
    );
    let mut h = Harness::new(source);
    let cell_off = source.find("125").unwrap();
    // Collapsed HTML table produces a clickable Edit target landing inside cell "125".
    let target_pos = h.target(|a| matches!(a, Action::Edit(off) if *off == cell_off));
    h.click(target_pos);
    assert_eq!(h.editor().sel.head, cell_off);
    assert!(h.view().caret(cell_off).is_some());
    // While editing HTML source, the live rendered preview appears below </table>.
    let closing_y = h.pos(source.find("</table>").unwrap()).y;
    let preview_target = h
        .view()
        .rows
        .iter()
        .find_map(|r| {
            r.row.targets.iter().find_map(|t| {
                let y = r.origin.y + t.rect.center().y;
                (matches!(t.action, Action::Edit(_)) && y > closing_y).then_some(y)
            })
        })
        .expect("live HTML table preview below closing tag");
    assert!(preview_target > closing_y);

    // Edit cell value directly and undo back to original source.
    h.event(Event::Text("9".into()));
    assert!(h.text().contains("9125"));
    h.key(Key::Z, CTRL);
    assert_eq!(h.text(), source);

    // Split view renders the HTML table in the preview pane while editing in source pane.
    h.app.apply(crate::app::Cmd::Split);
    h.idle();
    assert!(h.other().source && !h.view().source);
    let src_pos = h
        .other()
        .caret(cell_off)
        .expect("source pane caret")
        .center();
    h.click(src_pos);
    assert!(h.view().source && !h.other().source);
    assert!(h.other().rows.iter().any(|r| {
        r.row
            .targets
            .iter()
            .any(|t| matches!(t.action, Action::Edit(off) if off == cell_off))
    }));
}

#[test]
fn openui_preview_zoom_gallery_and_source_editing() {
    use crate::app::art::Key as ArtKey;
    let source = "标题\n\n```openui\nroot = Card([CardHeader(\"总览\", \"副标题\"), TextContent(\"初始内容\")])\n```\n\n尾段";
    let mut h = Harness::new(source);
    h.until(|h| h.app.media.ready());

    // Ctrl+Click opens full-screen OpenUI viewer modal with zoom and exportable SVG/PNG.
    let p = h.target(
        |a| matches!(a, Action::Media(_, key) if matches!(key.as_ref(), ArtKey::OpenUi(..))),
    );
    h.pointer(p, true, CTRL);
    h.pointer(p, false, CTRL);
    h.idle();
    assert!(h.app.overlays.viewer.is_some());
    h.until(|h| h.app.media.ready());
    h.key(Key::Num1, Modifiers::NONE);
    assert_eq!(h.app.overlays.viewer.as_ref().unwrap().scale, Some(1.));
    h.key(Key::Equals, CTRL);
    assert_eq!(h.app.overlays.viewer.as_ref().unwrap().scale, Some(1.25));
    h.key(Key::Escape, Modifiers::NONE);
    assert!(h.app.overlays.viewer.is_none());

    // Normal click expands source with live OpenUI preview below.
    h.click(h.target(
        |a| matches!(a, Action::Media(_, key) if matches!(key.as_ref(), ArtKey::OpenUi(..))),
    ));
    assert!(h.view().caret(source.find("CardHeader").unwrap()).is_some());
    let preview = h.target(
        |a| matches!(a, Action::Enlarge(key, _) if matches!(key.as_ref(), ArtKey::OpenUi(..))),
    );
    assert!(preview.y > h.pos(source.find("初始内容").unwrap()).y);

    // Edit OpenUI source and verify ArtKey updates, PNG carries iTXt markup, SVG is clean.
    h.click(h.pos(source.find("初始内容").unwrap()));
    h.event(Event::Text("更新".into()));
    let key = h
        .view()
        .rows
        .iter()
        .flat_map(|p| p.row.targets.iter())
        .find_map(|t| match &t.action {
            Action::Enlarge(key, _) => Some(key),
            _ => None,
        })
        .unwrap();
    assert!(matches!(key.as_ref(), ArtKey::OpenUi(s, _) if s.contains("更新初始内容")));
    let png = key.png().unwrap();
    assert!(
        rabbit_markdown::media::embedded_markup(&png)
            .unwrap()
            .contains("更新初始内容")
    );
    let svg = String::from_utf8(key.svg().unwrap()).unwrap();
    assert!(svg.contains("<svg") && svg.contains("<path") && !svg.contains("<script"));
    let raw_svg = rabbit_markdown::media::openui_svg(
        match key.as_ref() {
            ArtKey::OpenUi(s, _) => s,
            _ => unreachable!(),
        },
        false,
    )
    .unwrap();
    assert!(raw_svg.contains("更新初始内容"));
    h.key(Key::Z, CTRL);
    assert_eq!(h.text(), source);

    // OpenUI template gallery opens, renders live preview, and inserts template cleanly.
    let mut g = Harness::new("");
    g.app
        .apply(crate::app::Cmd::Gallery(crate::app::gallery::Kind::OpenUi));
    g.idle();
    assert!(g.app.overlays.gallery.is_some());
    g.until(|h| h.app.media.ready());
    g.key(Key::Enter, CTRL);
    assert!(g.app.overlays.gallery.is_none());
    assert!(g.text().starts_with("```openui\n"), "{}", g.text());
    assert!(g.text().contains("root ="));
}
