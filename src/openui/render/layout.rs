//! Layout container renderers: Stack, Card, CardHeader, InlineHeader, Tabs,
//! Accordion, SectionBlock, Steps, Carousel, Separator, and Modal.
use super::{RenderCtx, Svg, content, measure_text, truncate_text};
use crate::openui::ast::{Element, Value};

fn gap_px(gap: Option<&str>) -> f32 {
    match gap.unwrap_or("m") {
        "none" => 0.0,
        "xs" => 4.0,
        "s" => 8.0,
        "m" => 12.0,
        "l" => 16.0,
        "xl" => 20.0,
        "2xl" => 28.0,
        _ => 12.0,
    }
}

pub(super) fn stack(
    ctx: &mut RenderCtx,
    svg: &mut Svg,
    el: &Element,
    width: f32,
    depth: usize,
) -> f32 {
    let children = el.array_prop("children");
    let default_dir = if el.kind == "Row" || el.kind == "Grid" {
        "row"
    } else {
        "column"
    };
    let dir = el.str_prop("direction").unwrap_or(default_dir);
    let gap = gap_px(el.str_prop("gap"));
    let wrap = el.bool_prop("wrap").unwrap_or(el.kind == "Grid");
    render_flex_children(ctx, svg, children, width, dir == "row", gap, wrap, depth)
}

#[allow(clippy::too_many_arguments)]
pub(super) fn render_flex_children(
    ctx: &mut RenderCtx,
    svg: &mut Svg,
    children: &[Value],
    width: f32,
    horizontal: bool,
    gap: f32,
    wrap: bool,
    depth: usize,
) -> f32 {
    let visible: Vec<&Value> = children
        .iter()
        .filter(|v| !matches!(v, Value::Null | Value::Action(_)))
        .collect();
    if visible.is_empty() {
        return 0.0;
    }
    if !horizontal {
        let mut y = 0.0;
        for child in visible {
            let (frag, h) = ctx.render_value_box(child, width, depth + 1);
            if h > 0.0 {
                if y > 0.0 {
                    y += gap;
                }
                svg.place(0.0, y, &frag);
                y += h;
            }
        }
        return y;
    }

    // Horizontal row / wrapping grid layout.
    let max_per_row = if wrap {
        ((width + gap) / (180.0 + gap)).floor().clamp(1.0, 4.0) as usize
    } else {
        visible.len().min(6)
    };
    let mut y = 0.0;
    for chunk in visible.chunks(max_per_row.max(1)) {
        let cols = chunk.len();
        let col_w = ((width - gap * (cols.saturating_sub(1)) as f32) / cols as f32).max(40.0);
        let mut frags = Vec::with_capacity(cols);
        let mut row_h = 0.0f32;
        for child in chunk {
            let (frag, h) = ctx.render_value_box(child, col_w, depth + 1);
            row_h = row_h.max(h);
            frags.push(frag);
        }
        if row_h > 0.0 {
            if y > 0.0 {
                y += gap;
            }
            for (i, frag) in frags.into_iter().enumerate() {
                svg.place(i as f32 * (col_w + gap), y, &frag);
            }
            y += row_h;
        }
    }
    y
}

pub(super) fn card(
    ctx: &mut RenderCtx,
    svg: &mut Svg,
    el: &Element,
    width: f32,
    depth: usize,
) -> f32 {
    let t = ctx.theme;
    let variant = el.str_prop("variant").unwrap_or("card");
    let pad = if variant == "clear" { 4.0 } else { 16.0 };
    let inner_w = (width - pad * 2.0).max(40.0);
    let children = el.array_prop("children");
    let dir = el.str_prop("direction").unwrap_or("column");
    let gap = gap_px(el.str_prop("gap"));
    let wrap = el.bool_prop("wrap").unwrap_or(false);

    let mut inner = Svg::new();
    let mut inner_h = render_flex_children(
        ctx,
        &mut inner,
        children,
        inner_w,
        dir == "row",
        gap,
        wrap,
        depth,
    );

    // Optional `sources` strip (from openuiChatLibrary Card(children, sources)).
    let sources = el.array_prop("sources");
    if !sources.is_empty() {
        if inner_h > 0.0 {
            inner_h += 12.0;
            inner.line(0.0, inner_h, inner_w, inner_h, t.divider, 1.0);
            inner_h += 10.0;
        }
        let mut sx = 0.0;
        let mut sy = inner_h;
        for (idx, src) in sources.iter().take(6).enumerate() {
            let label = src
                .as_object()
                .and_then(|m| m.get("sourceName").or_else(|| m.get("title")))
                .map(Value::to_display_string)
                .unwrap_or_else(|| format!("Source {}", idx + 1));
            let text = format!("[{}] {}", idx + 1, label);
            let pill_w = (measure_text(&text, 11.0, false) + 14.0).min(inner_w);
            if sx > 0.0 && sx + pill_w > inner_w {
                sx = 0.0;
                sy += 24.0;
            }
            inner.rect(sx, sy, pill_w, 20.0, 10.0, t.sunk, Some(t.border), 0.8);
            inner.text(
                sx + 7.0,
                sy + 13.5,
                &truncate_text(&text, 11.0, false, pill_w - 10.0),
                11.0,
                false,
                t.muted,
                "start",
            );
            sx += pill_w + 6.0;
        }
        inner_h = sy + 20.0;
    }

    let total_h = inner_h + pad * 2.0;
    match variant {
        "clear" => {}
        "sunk" => svg.rect(0.0, 0.0, width, total_h, 10.0, t.sunk, Some(t.border), 1.0),
        _ => svg.rect(0.0, 0.0, width, total_h, 10.0, t.card, Some(t.border), 1.0),
    }
    svg.place(pad, pad, &inner.finish());
    total_h
}

pub(super) fn card_header(ctx: &mut RenderCtx, svg: &mut Svg, el: &Element, width: f32) -> f32 {
    let t = ctx.theme;
    let mut y = 0.0;
    if let Some(title) = el.text_prop("title")
        && !title.is_empty()
    {
        let mut sub = Svg::new();
        let h = content::draw_text_block(&mut sub, &title, width, 18.0, true, t.ink, 1.3);
        svg.place(0.0, y, &sub.finish());
        y += h;
    }
    if let Some(sub_text) = el.text_prop("subtitle")
        && !sub_text.is_empty()
    {
        if y > 0.0 {
            y += 3.0;
        }
        let mut sub = Svg::new();
        let h = content::draw_text_block(&mut sub, &sub_text, width, 12.5, false, t.muted, 1.4);
        svg.place(0.0, y, &sub.finish());
        y += h;
    }
    y
}

pub(super) fn inline_header(ctx: &mut RenderCtx, svg: &mut Svg, el: &Element, width: f32) -> f32 {
    let t = ctx.theme;
    let mut y = 0.0;
    if let Some(heading) = el.text_prop("heading")
        && !heading.is_empty()
    {
        let mut sub = Svg::new();
        let h = content::draw_text_block(&mut sub, &heading, width, 15.0, true, t.ink, 1.35);
        svg.place(0.0, y, &sub.finish());
        y += h;
    }
    if let Some(desc) = el.text_prop("description")
        && !desc.is_empty()
    {
        if y > 0.0 {
            y += 2.0;
        }
        let mut sub = Svg::new();
        let h = content::draw_text_block(&mut sub, &desc, width, 12.0, false, t.muted, 1.4);
        svg.place(0.0, y, &sub.finish());
        y += h;
    }
    y
}

pub(super) fn tabs(
    ctx: &mut RenderCtx,
    svg: &mut Svg,
    el: &Element,
    width: f32,
    depth: usize,
) -> f32 {
    let t = ctx.theme;
    let items: Vec<&Element> = el
        .array_prop("items")
        .iter()
        .filter_map(Value::as_element)
        .collect();
    if items.is_empty() {
        return 0.0;
    }

    // Tab strip
    let strip_h = 34.0;
    svg.rect(0.0, 0.0, width, strip_h, 8.0, t.sunk, Some(t.border), 1.0);
    let mut tx = 4.0;
    for (idx, item) in items.iter().enumerate() {
        let label = item
            .text_prop("trigger")
            .unwrap_or_else(|| format!("Tab {}", idx + 1));
        let tab_w = (measure_text(&label, 12.5, idx == 0) + 22.0).min(width * 0.45);
        if tx + tab_w > width - 4.0 {
            break;
        }
        if idx == 0 {
            svg.rect(
                tx,
                4.0,
                tab_w,
                strip_h - 8.0,
                6.0,
                t.card,
                Some(t.border),
                0.8,
            );
            svg.text(
                tx + tab_w * 0.5,
                21.0,
                &truncate_text(&label, 12.5, true, tab_w - 10.0),
                12.5,
                true,
                t.accent,
                "middle",
            );
        } else {
            svg.text(
                tx + tab_w * 0.5,
                21.0,
                &truncate_text(&label, 12.5, false, tab_w - 10.0),
                12.5,
                false,
                t.muted,
                "middle",
            );
        }
        tx += tab_w + 4.0;
    }

    // Active (first) tab content
    let first = items[0];
    let mut body = Svg::new();
    let body_h = render_flex_children(
        ctx,
        &mut body,
        first.array_prop("content"),
        width - 4.0,
        false,
        10.0,
        false,
        depth,
    );
    svg.place(2.0, strip_h + 12.0, &body.finish());
    strip_h + 12.0 + body_h
}

pub(super) fn accordion(
    ctx: &mut RenderCtx,
    svg: &mut Svg,
    el: &Element,
    width: f32,
    depth: usize,
) -> f32 {
    let items: Vec<&Element> = el
        .array_prop("items")
        .iter()
        .filter_map(Value::as_element)
        .collect();
    render_collapsible_items(ctx, svg, &items, width, true, depth)
}

pub(super) fn section_block(
    ctx: &mut RenderCtx,
    svg: &mut Svg,
    el: &Element,
    width: f32,
    depth: usize,
) -> f32 {
    let items: Vec<&Element> = el
        .array_prop("sections")
        .iter()
        .filter_map(Value::as_element)
        .collect();
    let foldable = el.bool_prop("isFoldable").unwrap_or(true);
    render_collapsible_items(ctx, svg, &items, width, foldable, depth)
}

fn render_collapsible_items(
    ctx: &mut RenderCtx,
    svg: &mut Svg,
    items: &[&Element],
    width: f32,
    foldable: bool,
    depth: usize,
) -> f32 {
    let t = ctx.theme;
    let mut y = 0.0;
    for (idx, item) in items.iter().enumerate() {
        let title = item
            .text_prop("trigger")
            .unwrap_or_else(|| format!("Section {}", idx + 1));
        let mut inner = Svg::new();
        let body_h = render_flex_children(
            ctx,
            &mut inner,
            item.array_prop("content"),
            width - 28.0,
            false,
            10.0,
            false,
            depth,
        );
        let head_h = 34.0;
        let box_h = head_h + if body_h > 0.0 { body_h + 14.0 } else { 4.0 };
        if y > 0.0 {
            y += 8.0;
        }
        if foldable {
            svg.rect(0.0, y, width, box_h, 8.0, t.card, Some(t.border), 1.0);
            svg.text(
                14.0,
                y + 21.5,
                &truncate_text(&title, 13.5, true, width - 44.0),
                13.5,
                true,
                t.ink,
                "start",
            );
            svg.text(width - 18.0, y + 21.5, "▾", 13.0, false, t.muted, "middle");
            if body_h > 0.0 {
                svg.line(12.0, y + head_h, width - 12.0, y + head_h, t.divider, 1.0);
                svg.place(14.0, y + head_h + 8.0, &inner.finish());
            }
            y += box_h;
        } else {
            svg.text(
                0.0,
                y + 16.0,
                &truncate_text(&title, 14.5, true, width),
                14.5,
                true,
                t.ink,
                "start",
            );
            svg.line(0.0, y + 24.0, width, y + 24.0, t.divider, 1.0);
            if body_h > 0.0 {
                svg.place(0.0, y + 32.0, &inner.finish());
                y += 32.0 + body_h;
            } else {
                y += 28.0;
            }
        }
    }
    y
}

pub(super) fn steps(ctx: &mut RenderCtx, svg: &mut Svg, el: &Element, width: f32) -> f32 {
    let t = ctx.theme;
    let items: Vec<&Element> = el
        .array_prop("items")
        .iter()
        .filter_map(Value::as_element)
        .collect();
    if items.is_empty() {
        return 0.0;
    }
    let text_x = 34.0;
    let text_w = (width - text_x).max(40.0);
    let mut y = 0.0;
    for (idx, item) in items.iter().enumerate() {
        let title = item.text_prop("title").unwrap_or_default();
        let details = item.text_prop("details").unwrap_or_default();
        let mut title_svg = Svg::new();
        let th = content::draw_text_block(&mut title_svg, &title, text_w, 13.5, true, t.ink, 1.35);
        let mut det_svg = Svg::new();
        let dh = if details.is_empty() {
            0.0
        } else {
            content::draw_text_block(&mut det_svg, &details, text_w, 12.5, false, t.muted, 1.4)
        };
        let item_h = (th + if dh > 0.0 { dh + 3.0 } else { 0.0 }).max(26.0);
        if idx + 1 < items.len() {
            svg.line(11.0, y + 24.0, 11.0, y + item_h + 10.0, t.border, 1.5);
        }
        svg.circle(11.0, y + 11.0, 10.5, t.accent_soft, Some(t.accent), 1.2);
        svg.text(
            11.0,
            y + 15.0,
            &(idx + 1).to_string(),
            11.0,
            true,
            t.accent,
            "middle",
        );
        svg.place(text_x, y + 1.0, &title_svg.finish());
        if dh > 0.0 {
            svg.place(text_x, y + th + 4.0, &det_svg.finish());
        }
        y += item_h + if idx + 1 < items.len() { 10.0 } else { 0.0 };
    }
    y
}

pub(super) fn carousel(
    ctx: &mut RenderCtx,
    svg: &mut Svg,
    el: &Element,
    width: f32,
    depth: usize,
) -> f32 {
    let t = ctx.theme;
    let slides = el.array_prop("children");
    if slides.is_empty() {
        return 0.0;
    }
    let gap = 12.0;
    let shown = slides.len().min(3);
    let slide_w = ((width - gap * (shown.saturating_sub(1)) as f32) / shown as f32).max(120.0);
    let mut rendered = Vec::with_capacity(shown);
    let mut max_h = 0.0f32;
    for slide in &slides[..shown] {
        let mut inner = Svg::new();
        let h = match slide {
            Value::Array(items) => render_flex_children(
                ctx,
                &mut inner,
                items,
                slide_w - 20.0,
                false,
                8.0,
                false,
                depth,
            ),
            other => {
                let (frag, h) = ctx.render_value_box(other, slide_w - 20.0, depth + 1);
                inner.place(0.0, 0.0, &frag);
                h
            }
        };
        max_h = max_h.max(h + 20.0);
        rendered.push(inner.finish());
    }
    let bg = if el.str_prop("variant") == Some("sunk") {
        t.sunk
    } else {
        t.card
    };
    for (i, frag) in rendered.into_iter().enumerate() {
        let x = i as f32 * (slide_w + gap);
        svg.rect(x, 0.0, slide_w, max_h, 8.0, bg, Some(t.border), 1.0);
        svg.place(x + 10.0, 10.0, &frag);
    }
    if slides.len() > shown {
        let note = format!("+{} more slides", slides.len() - shown);
        svg.text(width, max_h + 15.0, &note, 11.0, false, t.muted, "end");
        max_h + 20.0
    } else {
        max_h
    }
}

pub(super) fn separator(ctx: &mut RenderCtx, svg: &mut Svg, el: &Element, width: f32) -> f32 {
    let t = ctx.theme;
    if el.str_prop("orientation") == Some("vertical") {
        svg.line(0.5, 0.0, 0.5, 24.0, t.border, 1.0);
        24.0
    } else {
        svg.line(0.0, 4.5, width, 4.5, t.border, 1.0);
        9.0
    }
}

pub(super) fn modal(
    ctx: &mut RenderCtx,
    svg: &mut Svg,
    el: &Element,
    width: f32,
    depth: usize,
) -> f32 {
    if el.bool_prop("open") == Some(false) {
        return 0.0;
    }
    let t = ctx.theme;
    let title = el.text_prop("title").unwrap_or_else(|| "Modal".into());
    let mut body = Svg::new();
    let body_h = render_flex_children(
        ctx,
        &mut body,
        el.array_prop("children"),
        width - 32.0,
        false,
        10.0,
        false,
        depth,
    );
    let head_h = 40.0;
    let total_h = head_h + body_h + 28.0;
    svg.rect(0.0, 0.0, width, total_h, 12.0, t.card, Some(t.accent), 1.4);
    svg.text(
        16.0,
        25.0,
        &truncate_text(&title, 15.0, true, width - 54.0),
        15.0,
        true,
        t.ink,
        "start",
    );
    svg.text(width - 20.0, 25.0, "×", 16.0, false, t.muted, "middle");
    svg.line(0.0, head_h, width, head_h, t.border, 1.0);
    svg.place(16.0, head_h + 12.0, &body.finish());
    total_h
}
