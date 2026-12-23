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

#[test]
fn markdown_and_html_tables_render_formulas_accurately_and_stay_within_cells() {
    use crate::app::{art::Key as ArtKey, layout::Paint};

    let source = concat!(
        "# 表格公式\n\n",
        "| 概念 | 公式 | 价格 |\n",
        "| :--- | :---: | ---: |\n",
        "| 绝对值 | $|x|$ | $50 (USD) |\n",
        "| 条件 | $P(A|B)$ | $x^2$ |\n",
        "| 转义 | $\\|x\\|$ | 正常 |\n",
        "| 范数 | $\\\\|x\\\\|_2$ | 正常 |\n",
        "| 增广 | $\\begin{array}{c\\|c} 1 & 2 \\\\ 3 & 4 \\end{array}$ | 正常 |\n",
        "| 紧邻 | 解：$x = \\frac{-b \\pm \\sqrt{b^2 - 4ac}}{2a}$ | 尾 |\n\n",
        "<table>\n",
        "  <caption>标题公式 $E = mc^2$</caption>\n",
        "  <thead>\n",
        "    <tr><th rowspan=\"2\">项目</th><th colspan=\"2\" align=\"center\">表达式</th></tr>\n",
        "    <tr><th align=\"center\">行内</th><th align=\"right\">块级</th></tr>\n",
        "  </thead>\n",
        "  <tbody>\n",
        "    <tr>\n",
        "      <td>不等式</td>\n",
        "      <td align=\"center\">$0<x<1$ 与 $a<b$</td>\n",
        "      <td align=\"right\">结果：$$\\frac{a+b}{2}$$</td>\n",
        "    </tr>\n",
        "  </tbody>\n",
        "</table>\n",
    );

    let mut h = Harness::new(source);
    h.until(|h| h.app.media.ready());

    // Every Markdown table body row must lay out as a real table row (not raw fallback).
    let md_table_rows: Vec<_> = h
        .view()
        .rows
        .iter()
        .filter(|p| p.row.grid.is_some())
        .collect();
    assert_eq!(md_table_rows.len(), 7, "header + 6 body rows");

    // Verify unescaped table math ArtKeys and bounds within each column.
    let mut md_keys = Vec::new();
    for placed in &md_table_rows {
        let grid = placed.row.grid.as_ref().unwrap();
        for op in &placed.row.paint {
            if let Paint::Image(rect, _) = op {
                let col = grid
                    .spans
                    .iter()
                    .find(|&&(l, r, _)| rect.center().x >= l && rect.center().x <= r)
                    .expect("formula image centered in a column");
                assert!(
                    rect.left() >= col.0 - 1. && rect.right() <= col.1 + 1.,
                    "formula rect {rect:?} overflowed column ({}, {})",
                    col.0,
                    col.1
                );
            }
        }
        for target in &placed.row.targets {
            if let Action::Media(_, key) = &target.action
                && let ArtKey::Math(tex, ..) = key.as_ref()
            {
                md_keys.push(tex.clone());
            }
        }
    }
    for expected in [
        "|x|",
        "P(A|B)",
        r"\|x\|_2",
        r"\begin{array}{c|c} 1 & 2 \\ 3 & 4 \end{array}",
        r"x = \frac{-b \pm \sqrt{b^2 - 4ac}}{2a}",
    ] {
        assert!(
            md_keys.iter().any(|k| k == expected),
            "missing rendered Markdown table formula {expected:?} in {md_keys:?}"
        );
    }

    // HTML table must render formula images for caption, inline inequalities, and display math.
    let html_row = h
        .view()
        .rows
        .iter()
        .find(|p| p.row.start == source.find("<table>").unwrap())
        .expect("collapsed HTML table row");
    let html_images: Vec<_> = html_row
        .row
        .paint
        .iter()
        .filter_map(|op| match op {
            Paint::Image(r, _) => Some(*r),
            _ => None,
        })
        .collect();
    assert_eq!(html_images.len(), 4, "caption + 2 inequalities + 1 display");
    let html_keys: Vec<_> = html_row
        .row
        .targets
        .iter()
        .filter_map(|t| match &t.action {
            Action::Media(_, key) => match key.as_ref() {
                ArtKey::Math(tex, display, _) => Some((tex.clone(), *display)),
                _ => None,
            },
            _ => None,
        })
        .collect();
    assert!(html_keys.contains(&("E = mc^2".into(), false)));
    assert!(html_keys.contains(&("0<x<1".into(), false)));
    assert!(html_keys.contains(&("a<b".into(), false)));
    assert!(html_keys.contains(&(r"\frac{a+b}{2}".into(), true)));

    // Ctrl+Click on an HTML table formula opens the zoom viewer modal.
    let formula_pos = h.target(|a| {
        matches!(a, Action::Media(_, key) if matches!(key.as_ref(), ArtKey::Math(t, false, _) if t == "0<x<1"))
    });
    h.pointer(formula_pos, true, CTRL);
    h.pointer(formula_pos, false, CTRL);
    h.idle();
    assert!(h.app.overlays.viewer.is_some());
    h.key(Key::Escape, Modifiers::NONE);
    assert!(h.app.overlays.viewer.is_none());

    // Normal click on an HTML table formula expands source at the formula and renders live preview.
    h.click(formula_pos);
    let expected_off = source.find("0<x<1").unwrap();
    assert_eq!(h.editor().sel.head, expected_off);
    h.app.tab_mut().view.jump(source.find("<table>").unwrap());
    h.idle();
    h.until(|h| h.app.media.ready());
    let closing_y = h.pos(source.find("</table>").unwrap()).y;
    assert!(
        h.view().rows.iter().any(|r| {
            r.row.paint.iter().any(|op| {
                matches!(op, Paint::Image(rect, _) if r.origin.y + rect.center().y > closing_y)
            })
        }),
        "live preview below </table> should render formula images"
    );

    // Zooming to 150% must not overflow Markdown table formulas out of their column.
    h.app.tab_mut().view.jump(0);
    h.app.prefs.zoom = 150;
    h.app.tab_mut().view.invalidate();
    h.idle();
    h.until(|h| h.app.media.ready());
    for placed in h.view().rows.iter().filter(|p| p.row.grid.is_some()) {
        let grid = placed.row.grid.as_ref().unwrap();
        for op in &placed.row.paint {
            if let Paint::Image(rect, _) = op {
                let col = grid
                    .spans
                    .iter()
                    .find(|&&(l, r, _)| rect.center().x >= l && rect.center().x <= r)
                    .expect("formula image centered in column at 150% zoom");
                assert!(
                    rect.left() >= col.0 - 1. && rect.right() <= col.1 + 1.,
                    "150% zoom formula rect {rect:?} overflowed column ({}, {})",
                    col.0,
                    col.1
                );
            }
        }
    }

    // Equation Gallery inside a Markdown table cell inserts inline without breaking the table,
    // including multi-line templates like "矩阵".
    let mut g = Harness::new("| 名称 | 公式 |\n| --- | --- |\n| 项 |  |\n");
    let cell_at = g.text().rfind("  |").unwrap() + 1;
    g.app.tab_mut().edit.mov(cell_at, false);
    g.app.apply(crate::app::Cmd::Gallery(
        crate::app::gallery::Kind::Equation,
    ));
    g.idle();
    assert!(g.app.overlays.gallery.is_some());
    g.click_label("矩阵");
    g.until(|h| h.app.media.ready());
    g.key(Key::Enter, CTRL);
    assert!(g.app.overlays.gallery.is_none());
    let after = g.text();
    assert_eq!(
        after.lines().count(),
        3,
        "table must stay 3 lines:\n{after}"
    );
    assert!(after.contains(r"A=\begin{bmatrix}"), "{after}");
}
