//! Card block renderers (SnippetCardBlock, OverviewCardBlock, ContextCardBlock,
//! CompositeCardBlock, VisualCardBlock) and inline card building blocks
//! (Text, BoldText, IconText, ImageText, MetricIndicator*, Metric shorthand).
use super::{RenderCtx, Svg, content, layout, truncate_text};
use crate::openui::ast::{Element, Value};

fn grid_cols(count: usize, width: f32, min_card: f32, max_cols: usize) -> usize {
    let fit = ((width + 12.0) / (min_card + 12.0)).floor().max(1.0) as usize;
    count.min(fit).min(max_cols).max(1)
}

fn render_card_grid(
    svg: &mut Svg,
    width: f32,
    cols: usize,
    gap: f32,
    card_bg: &str,
    border: &str,
    items: Vec<(String, f32)>,
) -> f32 {
    let mut y = 0.0;
    let pad = 12.0;
    for chunk in items.chunks(cols.max(1)) {
        let n = chunk.len();
        let col_w = (width - gap * (n.saturating_sub(1)) as f32) / n as f32;
        let row_h = chunk
            .iter()
            .map(|(_, h)| *h + pad * 2.0)
            .fold(0.0f32, f32::max)
            .max(48.0);
        if y > 0.0 {
            y += gap;
        }
        for (i, (frag, _)) in chunk.iter().enumerate() {
            let x = i as f32 * (col_w + gap);
            svg.rect(x, y, col_w, row_h, 10.0, card_bg, Some(border), 1.0);
            svg.place(x + pad, y + pad, frag);
        }
        y += row_h;
    }
    y
}

pub(super) fn snippet_card_block(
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
    let gap = 10.0;
    let cols = grid_cols(items.len(), width, 185.0, 3);
    let col_w = (width - gap * (cols - 1) as f32) / cols as f32;
    let inner_w = (col_w - 24.0).max(60.0);

    let mut rendered = Vec::with_capacity(items.len());
    for item in items {
        let mut cell = Svg::new();
        let has_rhs = item.prop("rhs").is_some();
        let lhs_w = if has_rhs { inner_w * 0.58 } else { inner_w };
        let lhs_h = if let Some(lhs) = item.prop("lhs") {
            let (frag, h) = ctx.render_value_box(lhs, lhs_w, depth + 1);
            cell.place(0.0, 0.0, &frag);
            h
        } else {
            0.0
        };
        let rhs_h = if let Some(rhs) = item.prop("rhs") {
            let rhs_w = (inner_w - lhs_w - 8.0).max(40.0);
            let (frag, h) = render_right_aligned_text(ctx, rhs, rhs_w);
            cell.place(lhs_w + 8.0, 0.0, &frag);
            h
        } else {
            0.0
        };
        rendered.push((cell.finish(), lhs_h.max(rhs_h)));
    }
    render_card_grid(svg, width, cols, gap, t.card, t.border, rendered)
}

fn render_right_aligned_text(ctx: &RenderCtx, val: &Value, width: f32) -> (String, f32) {
    let t = ctx.theme;
    let mut svg = Svg::new();
    let Some(el) = val.as_element() else {
        let s = val.to_display_string();
        svg.text(
            width,
            15.0,
            &truncate_text(&s, 14.0, true, width),
            14.0,
            true,
            t.ink,
            "end",
        );
        return (svg.finish(), 22.0);
    };
    let main = el.text_prop("value").unwrap_or_default();
    let sub = el.text_prop("subtext").unwrap_or_default();
    let is_bold = el.kind == "BoldText";
    let fs = if el.str_prop("variant") == Some("number") {
        16.0
    } else {
        14.0
    };
    svg.text(
        width,
        fs,
        &truncate_text(&main, fs, is_bold, width),
        fs,
        is_bold,
        t.ink,
        "end",
    );
    let mut h = fs + 6.0;
    if !sub.is_empty() {
        let color = if el.str_prop("subtextVariant") == Some("metric") {
            if sub.trim_start().starts_with('-') {
                t.danger_fg
            } else if sub.trim_start().starts_with('+') {
                t.success_fg
            } else {
                t.muted
            }
        } else {
            t.muted
        };
        svg.text(
            width,
            h + 11.0,
            &truncate_text(&sub, 11.5, true, width),
            11.5,
            true,
            color,
            "end",
        );
        h += 16.0;
    }
    (svg.finish(), h)
}

pub(super) fn overview_card_block(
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
    let gap = 10.0;
    let cols = grid_cols(items.len(), width, 165.0, 3);
    let col_w = (width - gap * (cols - 1) as f32) / cols as f32;
    let inner_w = (col_w - 24.0).max(60.0);

    let mut rendered = Vec::with_capacity(items.len());
    for item in items {
        let mut cell = Svg::new();
        let mut y = 0.0;
        if let Some(top) = item.prop("top") {
            let (frag, h) = ctx.render_value_box(top, inner_w, depth + 1);
            cell.place(0.0, y, &frag);
            y += h;
        }
        if let Some(bottom) = item.prop("bottom") {
            if y > 0.0 {
                y += 8.0;
            }
            let (frag, h) = ctx.render_value_box(bottom, inner_w, depth + 1);
            cell.place(0.0, y, &frag);
            y += h;
        }
        rendered.push((cell.finish(), y));
    }
    render_card_grid(svg, width, cols, gap, t.card, t.border, rendered)
}

pub(super) fn context_card_block(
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
    let gap = 10.0;
    let cols = grid_cols(items.len(), width, 170.0, 3);
    let col_w = (width - gap * (cols - 1) as f32) / cols as f32;
    let inner_w = (col_w - 24.0).max(60.0);

    let mut rendered = Vec::with_capacity(items.len());
    for item in items {
        let mut cell = Svg::new();
        let mut y = 0.0;
        if let Some(title) = item.prop("title") {
            match title {
                Value::Element(_) => {
                    let (frag, h) = ctx.render_value_box(title, inner_w, depth + 1);
                    cell.place(0.0, y, &frag);
                    y += h;
                }
                _ => {
                    let s = title.to_display_string();
                    let mut sub = Svg::new();
                    let h =
                        content::draw_text_block(&mut sub, &s, inner_w, 14.0, true, t.ink, 1.35);
                    cell.place(0.0, y, &sub.finish());
                    y += h;
                }
            }
        }
        if let Some(body) = item.text_prop("body")
            && !body.is_empty()
        {
            if y > 0.0 {
                y += 6.0;
            }
            let mut sub = Svg::new();
            let h = content::draw_text_block(&mut sub, &body, inner_w, 12.5, false, t.muted, 1.4);
            cell.place(0.0, y, &sub.finish());
            y += h;
        }
        rendered.push((cell.finish(), y));
    }
    render_card_grid(svg, width, cols, gap, t.sunk, t.border, rendered)
}

pub(super) fn composite_card_block(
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
    let gap = 12.0;
    let cols = grid_cols(items.len(), width, 250.0, 2);
    let col_w = (width - gap * (cols - 1) as f32) / cols as f32;
    let inner_w = (col_w - 24.0).max(80.0);

    let mut rendered = Vec::with_capacity(items.len());
    for item in items {
        let mut cell = Svg::new();
        let mut y = 0.0;
        if let Some(header) = item.prop("header") {
            let (frag, h) = ctx.render_value_box(header, inner_w, depth + 1);
            cell.place(0.0, y, &frag);
            y += h;
        }
        let body = item.array_prop("body");
        if !body.is_empty() {
            if y > 0.0 {
                y += 10.0;
            }
            let mut sub = Svg::new();
            let h = layout::render_flex_children(
                ctx,
                &mut sub,
                body,
                inner_w,
                false,
                8.0,
                false,
                depth + 1,
            );
            cell.place(0.0, y, &sub.finish());
            y += h;
        }
        if let Some(Value::Object(footer)) = item.prop("footer") {
            if y > 0.0 {
                y += 10.0;
                cell.line(0.0, y, inner_w, y, t.divider, 1.0);
                y += 10.0;
            }
            let mut fh = 0.0f32;
            if let Some(price) = footer.get("price") {
                let (frag, h) = ctx.render_value_box(price, inner_w * 0.55, depth + 1);
                cell.place(0.0, y, &frag);
                fh = fh.max(h);
            }
            if let Some(Value::Element(btn)) = footer.get("button") {
                let mut sub = Svg::new();
                let (bw, bh) = content::draw_button_box(ctx, &mut sub, btn, inner_w * 0.55);
                cell.place((inner_w - bw).max(0.0), y, &sub.finish());
                fh = fh.max(bh);
            }
            y += fh;
        }
        rendered.push((cell.finish(), y));
    }
    render_card_grid(svg, width, cols, gap, t.card, t.border, rendered)
}

pub(super) fn visual_card_block(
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
    let gap = 10.0;
    let cols = grid_cols(items.len(), width, 165.0, 3);
    let col_w = (width - gap * (cols - 1) as f32) / cols as f32;
    let inner_w = (col_w - 24.0).max(60.0);

    let mut rendered = Vec::with_capacity(items.len());
    for item in items {
        let mut cell = Svg::new();
        let mut y = 0.0;
        let banner_h = 66.0;
        cell.rect(
            0.0,
            0.0,
            inner_w,
            banner_h,
            7.0,
            t.sunk,
            Some(t.border),
            0.8,
        );
        let alt = item
            .text_prop("bgImageAlt")
            .unwrap_or_else(|| "Preview".into());
        cell.text(
            inner_w * 0.5,
            banner_h * 0.54,
            &truncate_text(&alt, 11.0, false, inner_w - 16.0),
            11.0,
            false,
            t.muted,
            "middle",
        );
        if let Some(Value::Element(tag_el)) = item.prop("tag") {
            let mut tag_svg = Svg::new();
            let text = tag_el.text_prop("text").unwrap_or_default();
            let variant = tag_el.str_prop("variant").unwrap_or("info");
            content::draw_tag_at(ctx, &mut tag_svg, &text, variant, "sm", inner_w - 12.0);
            cell.place(6.0, 6.0, &tag_svg.finish());
        }
        y += banner_h + 8.0;
        if let Some(body) = item.prop("body") {
            let (frag, h) = ctx.render_value_box(body, inner_w, depth + 1);
            cell.place(0.0, y, &frag);
            y += h;
        }
        rendered.push((cell.finish(), y));
    }
    render_card_grid(svg, width, cols, gap, t.card, t.border, rendered)
}

pub(super) fn text_block_item(ctx: &mut RenderCtx, svg: &mut Svg, el: &Element, width: f32) -> f32 {
    let t = ctx.theme;
    let bold = el.kind == "BoldText";
    let main = el.text_prop("value").unwrap_or_default();
    let sub = el.text_prop("subtext").unwrap_or_default();
    let fs = match el.str_prop("size").unwrap_or("sm") {
        "xs" => 12.0,
        "md" => 15.0,
        "lg" => 17.5,
        _ => {
            if el.str_prop("variant") == Some("number") {
                16.0
            } else {
                13.5
            }
        }
    };
    let mut y = 0.0;
    if !main.is_empty() {
        let mut s = Svg::new();
        let h = content::draw_text_block(&mut s, &main, width, fs, bold, t.ink, 1.35);
        svg.place(0.0, y, &s.finish());
        y += h;
    }
    if !sub.is_empty() {
        let color = if el.str_prop("subtextVariant") == Some("metric") {
            if sub.trim_start().starts_with('-') {
                t.danger_fg
            } else if sub.trim_start().starts_with('+') {
                t.success_fg
            } else {
                t.muted
            }
        } else {
            t.muted
        };
        let mut s = Svg::new();
        let h = content::draw_text_block(&mut s, &sub, width, 12.0, false, color, 1.35);
        svg.place(0.0, y + 2.0, &s.finish());
        y += h + 2.0;
    }
    y
}

pub(super) fn icon_text(ctx: &mut RenderCtx, svg: &mut Svg, el: &Element, width: f32) -> f32 {
    let t = ctx.theme;
    let icon_name = el
        .prop("icon")
        .and_then(Value::as_element)
        .and_then(|e| e.str_prop("name"))
        .unwrap_or("icon");
    let icon_variant = el.str_prop("iconVariant").unwrap_or("neutral");
    let title = el.text_prop("title").unwrap_or_default();
    let subtitle = el.text_prop("subtitle").unwrap_or_default();
    let bold = el.bool_prop("bold").unwrap_or(true);
    let vertical = el.str_prop("layout") == Some("vertical");
    let icon_size = 28.0;

    content::draw_icon_badge(ctx, svg, icon_name, icon_variant, icon_size);
    if vertical {
        let mut y = icon_size + 8.0;
        if !title.is_empty() {
            let mut s = Svg::new();
            let h = content::draw_text_block(&mut s, &title, width, 13.5, true, t.ink, 1.35);
            svg.place(0.0, y, &s.finish());
            y += h;
        }
        if !subtitle.is_empty() {
            let mut s = Svg::new();
            let h = content::draw_text_block(&mut s, &subtitle, width, 11.5, false, t.muted, 1.35);
            svg.place(0.0, y + 2.0, &s.finish());
            y += h + 2.0;
        }
        return y;
    }

    let tx = icon_size + 10.0;
    let tw = (width - tx).max(32.0);
    let mut y = 0.0;
    if !title.is_empty() {
        let mut s = Svg::new();
        let h = content::draw_text_block(&mut s, &title, tw, 13.0, bold, t.ink, 1.3);
        svg.place(tx, y, &s.finish());
        y += h;
    }
    if !subtitle.is_empty() {
        let mut s = Svg::new();
        let h = content::draw_text_block(&mut s, &subtitle, tw, 11.5, false, t.muted, 1.3);
        svg.place(tx, y + 1.0, &s.finish());
        y += h + 1.0;
    }
    y.max(icon_size)
}

pub(super) fn image_text(ctx: &mut RenderCtx, svg: &mut Svg, el: &Element, width: f32) -> f32 {
    let t = ctx.theme;
    let title = el.text_prop("title").unwrap_or_default();
    let subtitle = el.text_prop("subtitle").unwrap_or_default();
    let thumb = if el.kind == "ImageTextLarge" {
        40.0
    } else {
        28.0
    };
    svg.rect(0.0, 0.0, thumb, thumb, 6.0, t.sunk, Some(t.border), 0.8);
    svg.text(
        thumb * 0.5,
        thumb * 0.62,
        "▣",
        12.0,
        false,
        t.muted,
        "middle",
    );
    let tx = thumb + 10.0;
    let tw = (width - tx).max(32.0);
    let mut y = 0.0;
    if !title.is_empty() {
        let mut s = Svg::new();
        let h = content::draw_text_block(&mut s, &title, tw, 13.0, true, t.ink, 1.3);
        svg.place(tx, y, &s.finish());
        y += h;
    }
    if !subtitle.is_empty() {
        let mut s = Svg::new();
        let h = content::draw_text_block(&mut s, &subtitle, tw, 11.5, false, t.muted, 1.3);
        svg.place(tx, y + 1.0, &s.finish());
        y += h + 1.0;
    }
    y.max(thumb)
}

pub(super) fn metric_indicator(
    ctx: &mut RenderCtx,
    svg: &mut Svg,
    el: &Element,
    width: f32,
) -> f32 {
    let t = ctx.theme;
    let val = el.text_prop("value").unwrap_or_default();
    let sub = el.text_prop("subtext").unwrap_or_default();
    let prev = el.text_prop("previousValue").unwrap_or_default();
    let mut y = 0.0;
    svg.text(
        0.0,
        18.0,
        &truncate_text(&val, 19.0, true, width),
        19.0,
        true,
        t.ink,
        "start",
    );
    y += 24.0;
    let mut line_x = 0.0;
    if !prev.is_empty() {
        svg.text(line_x, y + 11.0, &prev, 11.5, false, t.muted, "start");
        line_x += super::measure_text(&prev, 11.5, false) + 8.0;
    }
    if let Some(Value::Object(trend)) = el.prop("trend") {
        let up = trend.get("direction").and_then(Value::as_str) != Some("down");
        let num = trend
            .get("value")
            .map(Value::to_display_string)
            .unwrap_or_default();
        let badge = format!("{} {}%", if up { "▲" } else { "▼" }, num);
        let (bg, fg, border) = if up {
            (t.success_bg, t.success_fg, t.success_border)
        } else {
            (t.danger_bg, t.danger_fg, t.danger_border)
        };
        let bw = super::measure_text(&badge, 11.0, true) + 12.0;
        svg.rect(line_x, y, bw, 18.0, 9.0, bg, Some(border), 0.8);
        svg.text(
            line_x + bw * 0.5,
            y + 12.5,
            &badge,
            11.0,
            true,
            fg,
            "middle",
        );
        line_x += bw + 8.0;
    }
    if !sub.is_empty() {
        svg.text(
            line_x,
            y + 12.5,
            &truncate_text(&sub, 11.5, false, (width - line_x).max(24.0)),
            11.5,
            false,
            t.muted,
            "start",
        );
    }
    y + 20.0
}

pub(super) fn metric_shorthand(
    ctx: &mut RenderCtx,
    svg: &mut Svg,
    el: &Element,
    width: f32,
) -> f32 {
    let t = ctx.theme;
    let label = el.text_prop("label").unwrap_or_default();
    let value = el.text_prop("value").unwrap_or_default();
    let delta = el.text_prop("delta").unwrap_or_default();
    let h = if delta.is_empty() { 64.0 } else { 80.0 };
    svg.rect(0.0, 0.0, width, h, 10.0, t.card, Some(t.border), 1.0);
    svg.text(
        12.0,
        22.0,
        &truncate_text(&label, 12.0, false, width - 24.0),
        12.0,
        false,
        t.muted,
        "start",
    );
    svg.text(
        12.0,
        48.0,
        &truncate_text(&value, 21.0, true, width - 24.0),
        21.0,
        true,
        t.ink,
        "start",
    );
    if !delta.is_empty() {
        let color = if delta.trim_start().starts_with('-') {
            t.danger_fg
        } else {
            t.success_fg
        };
        svg.text(
            12.0,
            68.0,
            &truncate_text(&delta, 11.5, true, width - 24.0),
            11.5,
            true,
            color,
            "start",
        );
    }
    h
}
