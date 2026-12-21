//! Content and action component renderers: TextContent, MarkDownRenderer,
//! Callout, CodeBlock, Tag, TagBlock, Icon, Image placeholders, ListBlock,
//! EntityList, FollowUpBlock, Button, Buttons, IconButton, Progress.
use super::{RenderCtx, Svg, measure_text, truncate_text, wrap_text};
use crate::openui::ast::{Element, Value};

pub(super) fn draw_text_block(
    svg: &mut Svg,
    text: &str,
    width: f32,
    font_size: f32,
    bold: bool,
    fill: &str,
    line_height: f32,
) -> f32 {
    let clean = strip_inline_md(text);
    let lines = wrap_text(&clean, font_size, bold, width);
    let step = font_size * line_height;
    for (i, line) in lines.iter().enumerate() {
        let baseline = i as f32 * step + font_size * 0.92;
        svg.text(0.0, baseline, line, font_size, bold, fill, "start");
    }
    lines.len() as f32 * step
}

/// Strip simple inline Markdown emphasis (`**x**`, `*x*`, `` `x` ``) for crisp SVG text.
pub(super) fn strip_inline_md(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let chars: Vec<char> = text.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '*' && chars.get(i + 1) == Some(&'*') {
            i += 2;
            continue;
        }
        if chars[i] == '`' {
            i += 1;
            continue;
        }
        out.push(chars[i]);
        i += 1;
    }
    out
}

pub(super) fn text_content(ctx: &mut RenderCtx, svg: &mut Svg, el: &Element, width: f32) -> f32 {
    let t = ctx.theme;
    let text = el.text_prop("text").unwrap_or_default();
    if text.is_empty() {
        return 0.0;
    }
    let size = el.str_prop("size").unwrap_or("default");
    let (fs, bold, color) = match size {
        "small" => (12.0, false, t.muted),
        "small-heavy" => (12.0, true, t.ink),
        "large" => (17.0, false, t.ink),
        "large-heavy" => (19.0, true, t.ink),
        _ => (13.5, false, t.text),
    };
    draw_text_block(svg, &text, width, fs, bold, color, 1.45)
}

pub(super) fn markdown_renderer(
    ctx: &mut RenderCtx,
    svg: &mut Svg,
    el: &Element,
    width: f32,
) -> f32 {
    let t = ctx.theme;
    let md = el.text_prop("textMarkdown").unwrap_or_default();
    let variant = el.str_prop("variant").unwrap_or("clear");
    let pad = if variant == "clear" { 0.0 } else { 12.0 };
    let inner_w = (width - pad * 2.0).max(40.0);
    let mut inner = Svg::new();
    let mut y = 0.0;
    for raw in md.lines() {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            y += 6.0;
            continue;
        }
        let (fs, bold, color, content, indent) = if let Some(h) = trimmed.strip_prefix("### ") {
            (14.5, true, t.ink, h, 0.0)
        } else if let Some(h) = trimmed.strip_prefix("## ") {
            (16.0, true, t.ink, h, 0.0)
        } else if let Some(h) = trimmed.strip_prefix("# ") {
            (18.0, true, t.ink, h, 0.0)
        } else if let Some(item) = trimmed
            .strip_prefix("- ")
            .or_else(|| trimmed.strip_prefix("* "))
        {
            inner.circle(5.0, y + 9.0, 2.2, t.accent, None, 0.0);
            (13.0, false, t.text, item, 14.0)
        } else {
            (13.0, false, t.text, trimmed, 0.0)
        };
        let mut sub = Svg::new();
        let h = draw_text_block(&mut sub, content, inner_w - indent, fs, bold, color, 1.45);
        inner.place(indent, y, &sub.finish());
        y += h + 3.0;
    }
    let total_h = y + pad * 2.0;
    if variant == "card" {
        svg.rect(0.0, 0.0, width, total_h, 8.0, t.card, Some(t.border), 1.0);
    } else if variant == "sunk" {
        svg.rect(0.0, 0.0, width, total_h, 8.0, t.sunk, Some(t.border), 1.0);
    }
    svg.place(pad, pad, &inner.finish());
    total_h
}

pub(super) fn callout(ctx: &mut RenderCtx, svg: &mut Svg, el: &Element, width: f32) -> f32 {
    if el.bool_prop("visible") == Some(false) {
        return 0.0;
    }
    let t = ctx.theme;
    let variant = el.str_prop("variant").unwrap_or("info");
    let (bg, fg, border) = t.semantic(variant);
    let title = el.text_prop("title").unwrap_or_default();
    let desc = el.text_prop("description").unwrap_or_default();
    let pad = 12.0;
    let text_x = 30.0;
    let text_w = (width - text_x - pad).max(40.0);

    let mut inner = Svg::new();
    let mut y = 0.0;
    if !title.is_empty() {
        let mut sub = Svg::new();
        let h = draw_text_block(&mut sub, &title, text_w, 13.5, true, fg, 1.35);
        inner.place(0.0, y, &sub.finish());
        y += h;
    }
    if !desc.is_empty() {
        if y > 0.0 {
            y += 3.0;
        }
        let mut sub = Svg::new();
        let h = draw_text_block(&mut sub, &desc, text_w, 12.5, false, t.text, 1.4);
        inner.place(0.0, y, &sub.finish());
        y += h;
    }
    let total_h = (y + pad * 2.0).max(40.0);
    svg.rect(0.0, 0.0, width, total_h, 8.0, bg, Some(border), 1.0);
    svg.rect(0.0, 0.0, 4.0, total_h, 2.0, fg, None, 0.0);
    let symbol = match variant {
        "success" => "✓",
        "warning" => "!",
        "error" | "danger" => "×",
        _ => "i",
    };
    svg.circle(16.0, pad + 9.0, 7.5, fg, None, 0.0);
    svg.text(16.0, pad + 12.8, symbol, 10.5, true, t.card, "middle");
    svg.place(text_x, pad, &inner.finish());
    total_h
}

pub(super) fn code_block(ctx: &mut RenderCtx, svg: &mut Svg, el: &Element, width: f32) -> f32 {
    let t = ctx.theme;
    let lang = el.text_prop("language").unwrap_or_default();
    let code = el.text_prop("codeString").unwrap_or_default();
    let header_h = if lang.is_empty() { 0.0 } else { 26.0 };
    let pad = 12.0;
    let lines: Vec<&str> = code.lines().take(30).collect();
    let line_h = 17.5;
    let body_h = (lines.len().max(1) as f32) * line_h + pad * 2.0;
    let total_h = header_h + body_h;

    svg.rect(0.0, 0.0, width, total_h, 8.0, t.sunk, Some(t.border), 1.0);
    if header_h > 0.0 {
        svg.text(12.0, 17.0, &lang, 11.0, true, t.muted, "start");
        svg.line(0.0, header_h, width, header_h, t.border, 1.0);
    }
    let max_chars = ((width - pad * 2.0) / 7.5).floor().max(12.0) as usize;
    for (i, line) in lines.iter().enumerate() {
        let display: String = if line.chars().count() > max_chars {
            format!(
                "{}…",
                line.chars()
                    .take(max_chars.saturating_sub(1))
                    .collect::<String>()
            )
        } else {
            (*line).to_owned()
        };
        svg.mono_text(
            pad,
            header_h + pad + i as f32 * line_h + 12.0,
            &display,
            12.0,
            t.text,
        );
    }
    total_h
}

pub(super) fn tag_size(el: &Element) -> (f32, f32) {
    let text = el.text_prop("text").unwrap_or_default();
    let size = el.str_prop("size").unwrap_or("sm");
    let (fs, h, px) = match size {
        "lg" => (13.0, 26.0, 12.0),
        "md" => (12.0, 23.0, 10.0),
        _ => (11.0, 20.0, 8.0),
    };
    let w = measure_text(&text, fs, true) + px * 2.0;
    (w.max(28.0), h)
}

pub(super) fn draw_tag_at(
    ctx: &RenderCtx,
    svg: &mut Svg,
    text: &str,
    variant: &str,
    size: &str,
    max_w: f32,
) -> (f32, f32) {
    let t = ctx.theme;
    let (bg, fg, border) = t.semantic(variant);
    let (fs, h, px) = match size {
        "lg" => (13.0, 26.0, 12.0),
        "md" => (12.0, 23.0, 10.0),
        _ => (11.0, 20.0, 8.0),
    };
    let w = (measure_text(text, fs, true) + px * 2.0)
        .min(max_w)
        .max(24.0);
    svg.rect(0.0, 0.0, w, h, h * 0.5, bg, Some(border), 0.9);
    svg.text(
        w * 0.5,
        h * 0.5 + fs * 0.35,
        &truncate_text(text, fs, true, w - 8.0),
        fs,
        true,
        fg,
        "middle",
    );
    (w, h)
}

pub(super) fn tag(ctx: &mut RenderCtx, svg: &mut Svg, el: &Element, width: f32) -> f32 {
    let text = el.text_prop("text").unwrap_or_default();
    let variant = el.str_prop("variant").unwrap_or("neutral");
    let size = el.str_prop("size").unwrap_or("sm");
    draw_tag_at(ctx, svg, &text, variant, size, width).1
}

pub(super) fn tag_block(ctx: &mut RenderCtx, svg: &mut Svg, el: &Element, width: f32) -> f32 {
    let tags = el.array_prop("tags");
    if tags.is_empty() {
        return 0.0;
    }
    let size = el.str_prop("size").unwrap_or("sm");
    let mut x = 0.0;
    let mut y = 0.0;
    let mut row_h = 20.0f32;
    for item in tags {
        let (text, variant) = if let Some(tag_el) = item.as_element() {
            (
                tag_el.text_prop("text").unwrap_or_default(),
                tag_el.str_prop("variant").unwrap_or("neutral"),
            )
        } else {
            (item.to_display_string(), "neutral")
        };
        if text.is_empty() {
            continue;
        }
        let mut sub = Svg::new();
        let (w, h) = draw_tag_at(ctx, &mut sub, &text, variant, size, width);
        if x > 0.0 && x + w > width {
            x = 0.0;
            y += row_h + 6.0;
        }
        svg.place(x, y, &sub.finish());
        x += w + 6.0;
        row_h = row_h.max(h);
    }
    y + row_h
}

pub(super) fn icon_glyph(name: &str) -> &'static str {
    let lower = name.to_ascii_lowercase();
    if lower.contains("dollar") || lower.contains("wallet") || lower.contains("credit") {
        "$"
    } else if lower.contains("user") || lower.contains("people") {
        "●"
    } else if lower.contains("trend") || lower.contains("chart") || lower.contains("bar") {
        "↗"
    } else if lower.contains("star") || lower.contains("sparkle") {
        "★"
    } else if lower.contains("check") || lower.contains("shield") {
        "✓"
    } else if lower.contains("alert") || lower.contains("warn") {
        "!"
    } else if lower.contains("mail") || lower.contains("message") || lower.contains("phone") {
        "✉"
    } else if lower.contains("calendar") || lower.contains("clock") {
        "◷"
    } else if lower.contains("search") {
        "⌕"
    } else if lower.contains("music") || lower.contains("disc") {
        "♪"
    } else if lower.contains("home") || lower.contains("building") || lower.contains("landmark") {
        "⌂"
    } else if lower.contains("package") || lower.contains("box") || lower.contains("cart") {
        "◫"
    } else if lower.contains("target") || lower.contains("compass") || lower.contains("map") {
        "◎"
    } else if lower.contains("heart") {
        "♥"
    } else if lower.contains("sun") || lower.contains("umbrella") {
        "☀"
    } else {
        "◆"
    }
}

pub(super) fn draw_icon_badge(
    ctx: &RenderCtx,
    svg: &mut Svg,
    name: &str,
    variant: &str,
    size: f32,
) {
    let t = ctx.theme;
    let (bg, fg, border) = match variant {
        "info" | "success" | "warning" | "danger" => t.semantic(variant),
        "filled" | "inverted" => (t.accent, t.accent_fg, t.accent),
        _ => (t.accent_soft, t.accent, t.border),
    };
    svg.rect(0.0, 0.0, size, size, size * 0.28, bg, Some(border), 0.8);
    svg.text(
        size * 0.5,
        size * 0.5 + size * 0.18,
        icon_glyph(name),
        size * 0.48,
        true,
        fg,
        "middle",
    );
}

pub(super) fn icon(ctx: &mut RenderCtx, svg: &mut Svg, el: &Element) -> f32 {
    let name = el.str_prop("name").unwrap_or("icon");
    draw_icon_badge(ctx, svg, name, "neutral", 24.0);
    24.0
}

pub(super) fn image_placeholder(
    ctx: &mut RenderCtx,
    svg: &mut Svg,
    el: &Element,
    width: f32,
) -> f32 {
    let t = ctx.theme;
    let alt = el
        .text_prop("alt")
        .or_else(|| el.text_prop("src"))
        .unwrap_or_else(|| "Image".into());
    let h = (width * 0.42).clamp(72.0, 150.0);
    svg.rect(0.0, 0.0, width, h, 8.0, t.sunk, Some(t.border), 1.0);
    // Subtle mountain/sun vector frame inside placeholder
    let cx = width * 0.5;
    let cy = h * 0.42;
    svg.rect(
        cx - 18.0,
        cy - 13.0,
        36.0,
        26.0,
        4.0,
        t.card,
        Some(t.border),
        1.0,
    );
    svg.circle(cx - 7.0, cy - 4.0, 3.0, t.accent, None, 0.0);
    svg.raw(&format!(
        r#"<path d="M {:.1} {:.1} L {:.1} {:.1} L {:.1} {:.1} L {:.1} {:.1} Z" fill="{}" opacity="0.55"/>"#,
        cx - 13.0,
        cy + 9.0,
        cx - 2.0,
        cy - 2.0,
        cx + 6.0,
        cy + 5.0,
        cx + 13.0,
        cy + 9.0,
        t.accent
    ));
    svg.text(
        cx,
        h - 14.0,
        &truncate_text(&alt, 11.5, false, width - 24.0),
        11.5,
        false,
        t.muted,
        "middle",
    );
    h
}

pub(super) fn image_gallery(ctx: &mut RenderCtx, svg: &mut Svg, el: &Element, width: f32) -> f32 {
    let t = ctx.theme;
    let images = el.array_prop("images");
    if images.is_empty() {
        return 0.0;
    }
    let gap = 10.0;
    let cols = images.len().clamp(1, 3);
    let col_w = (width - gap * (cols - 1) as f32) / cols as f32;
    let tile_h = 92.0;
    let mut y = 0.0;
    for chunk in images.chunks(cols) {
        for (i, item) in chunk.iter().enumerate() {
            let x = i as f32 * (col_w + gap);
            let alt = item
                .as_object()
                .and_then(|m| m.get("alt").or_else(|| m.get("details")))
                .map(Value::to_display_string)
                .unwrap_or_else(|| "Image".into());
            svg.rect(x, y, col_w, tile_h, 8.0, t.sunk, Some(t.border), 1.0);
            svg.text(
                x + col_w * 0.5,
                y + tile_h * 0.52,
                &truncate_text(&alt, 11.5, false, col_w - 16.0),
                11.5,
                false,
                t.muted,
                "middle",
            );
        }
        y += tile_h + gap;
    }
    (y - gap).max(0.0)
}

pub(super) fn list_block(ctx: &mut RenderCtx, svg: &mut Svg, el: &Element, width: f32) -> f32 {
    let t = ctx.theme;
    let items: Vec<&Element> = el
        .array_prop("items")
        .iter()
        .filter_map(Value::as_element)
        .collect();
    if items.is_empty() {
        return 0.0;
    }
    let compact = el.str_prop("size") == Some("small");
    let row_pad = if compact { 6.0 } else { 10.0 };
    let mut y = 0.0;
    for (idx, item) in items.iter().enumerate() {
        let title = item.text_prop("title").unwrap_or_default();
        let subtitle = item.text_prop("subtitle").unwrap_or_default();
        let has_action = item.prop("action").is_some();
        let text_x = 34.0;
        let text_w = (width - text_x - if has_action { 24.0 } else { 12.0 }).max(40.0);

        let mut title_svg = Svg::new();
        let th = draw_text_block(&mut title_svg, &title, text_w, 13.0, true, t.ink, 1.35);
        let mut sub_svg = Svg::new();
        let sh = if subtitle.is_empty() {
            0.0
        } else {
            draw_text_block(&mut sub_svg, &subtitle, text_w, 12.0, false, t.muted, 1.35)
        };
        let row_h = (th + sh + row_pad * 2.0 + if sh > 0.0 { 2.0 } else { 0.0 }).max(34.0);

        if idx > 0 {
            svg.line(0.0, y, width, y, t.divider, 1.0);
        }
        svg.circle(14.0, y + row_h * 0.5, 10.0, t.accent_soft, None, 0.0);
        svg.text(
            14.0,
            y + row_h * 0.5 + 4.0,
            &(idx + 1).to_string(),
            11.0,
            true,
            t.accent,
            "middle",
        );
        svg.place(text_x, y + row_pad, &title_svg.finish());
        if sh > 0.0 {
            svg.place(text_x, y + row_pad + th + 2.0, &sub_svg.finish());
        }
        if has_action {
            svg.text(
                width - 12.0,
                y + row_h * 0.5 + 4.0,
                "›",
                16.0,
                false,
                t.muted,
                "middle",
            );
        }
        y += row_h;
    }
    y
}

pub(super) fn entity_list(ctx: &mut RenderCtx, svg: &mut Svg, el: &Element, width: f32) -> f32 {
    let t = ctx.theme;
    let rows = el.array_prop("rows");
    if rows.is_empty() {
        return 0.0;
    }
    let small = el.str_prop("size") == Some("small");
    let row_h = if small { 26.0 } else { 32.0 };
    let mut y = 0.0;

    let draw_pair = |svg: &mut Svg, y: f32, obj: &Value, bold_all: bool, bg: Option<&str>| {
        if let Some(fill) = bg {
            svg.rect(0.0, y, width, row_h, 4.0, fill, None, 0.0);
        }
        let left = obj
            .as_object()
            .and_then(|m| m.get("left"))
            .map(Value::to_display_string)
            .unwrap_or_default();
        let right = obj
            .as_object()
            .and_then(|m| m.get("right"))
            .map(Value::to_display_string)
            .unwrap_or_default();
        let right_num = obj
            .as_object()
            .and_then(|m| m.get("rightVariant"))
            .and_then(Value::as_str)
            == Some("number");
        svg.text(
            8.0,
            y + row_h * 0.5 + 4.2,
            &truncate_text(&left, 12.5, bold_all, width * 0.58),
            12.5,
            bold_all,
            if bold_all { t.ink } else { t.muted },
            "start",
        );
        svg.text(
            width - 8.0,
            y + row_h * 0.5 + 4.2,
            &truncate_text(&right, 12.5, bold_all || right_num, width * 0.38),
            12.5,
            bold_all || right_num,
            t.ink,
            "end",
        );
    };

    if let Some(header) = el.prop("header") {
        draw_pair(svg, y, header, true, Some(t.sunk));
        y += row_h;
    }
    for (i, row) in rows.iter().enumerate() {
        if i > 0 || el.prop("header").is_some() {
            svg.line(0.0, y, width, y, t.divider, 1.0);
        }
        draw_pair(svg, y, row, false, None);
        y += row_h;
    }
    if let Some(footer) = el.prop("footer") {
        svg.line(0.0, y, width, y, t.border, 1.0);
        draw_pair(svg, y, footer, true, Some(t.sunk));
        y += row_h;
    }
    y
}

pub(super) fn followup_block(ctx: &mut RenderCtx, svg: &mut Svg, el: &Element, width: f32) -> f32 {
    let t = ctx.theme;
    let items: Vec<&Element> = el
        .array_prop("items")
        .iter()
        .filter_map(Value::as_element)
        .collect();
    let mut y = 0.0;
    for item in items {
        let text = item.text_prop("text").unwrap_or_default();
        if text.is_empty() {
            continue;
        }
        let h = 32.0;
        svg.rect(0.0, y, width, h, 8.0, t.sunk, Some(t.border), 1.0);
        svg.text(
            12.0,
            y + 20.5,
            &truncate_text(&text, 12.5, false, width - 36.0),
            12.5,
            false,
            t.ink,
            "start",
        );
        svg.text(width - 14.0, y + 20.5, "→", 13.0, false, t.accent, "middle");
        y += h + 6.0;
    }
    (y - 6.0).max(0.0)
}

pub(super) fn draw_button_box(
    ctx: &RenderCtx,
    svg: &mut Svg,
    el: &Element,
    max_w: f32,
) -> (f32, f32) {
    let t = ctx.theme;
    let label = el.text_prop("label").unwrap_or_else(|| "Button".into());
    let variant = el.str_prop("variant").unwrap_or("primary");
    let destructive = el.str_prop("type") == Some("destructive");
    let size = el.str_prop("size").unwrap_or("medium");
    let (fs, h, px) = match size {
        "extra-small" | "small" => (12.0, 28.0, 12.0),
        "large" => (14.0, 38.0, 18.0),
        _ => (12.5, 32.0, 14.0),
    };
    let w = (measure_text(&label, fs, true) + px * 2.0)
        .min(max_w)
        .max(56.0);
    let (bg, fg, border) = if destructive {
        (t.danger_bg, t.danger_fg, Some(t.danger_border))
    } else {
        match variant {
            "secondary" => (t.card, t.ink, Some(t.border)),
            "tertiary" => (t.sunk, t.accent, None),
            _ => (t.accent, t.accent_fg, None),
        }
    };
    svg.rect(0.0, 0.0, w, h, 7.0, bg, border, 1.0);
    svg.text(
        w * 0.5,
        h * 0.5 + fs * 0.35,
        &truncate_text(&label, fs, true, w - 12.0),
        fs,
        true,
        fg,
        "middle",
    );
    (w, h)
}

pub(super) fn button(ctx: &mut RenderCtx, svg: &mut Svg, el: &Element, width: f32) -> f32 {
    draw_button_box(ctx, svg, el, width).1
}

pub(super) fn buttons(ctx: &mut RenderCtx, svg: &mut Svg, el: &Element, width: f32) -> f32 {
    let list: Vec<&Element> = el
        .array_prop("buttons")
        .iter()
        .filter_map(Value::as_element)
        .collect();
    if list.is_empty() {
        return 0.0;
    }
    let col = el.str_prop("direction") == Some("column");
    let mut x = 0.0;
    let mut y = 0.0;
    let mut row_h = 0.0f32;
    for btn in list {
        let mut sub = Svg::new();
        let (w, h) = draw_button_box(ctx, &mut sub, btn, width);
        if col {
            if y > 0.0 {
                y += 8.0;
            }
            svg.place(0.0, y, &sub.finish());
            y += h;
        } else {
            if x > 0.0 && x + w > width {
                x = 0.0;
                y += row_h + 8.0;
                row_h = 0.0;
            }
            svg.place(x, y, &sub.finish());
            x += w + 8.0;
            row_h = row_h.max(h);
        }
    }
    if col { y } else { y + row_h }
}

pub(super) fn icon_button(ctx: &mut RenderCtx, svg: &mut Svg, el: &Element) -> f32 {
    let icon_name = el
        .prop("icon")
        .and_then(Value::as_element)
        .and_then(|e| e.str_prop("name"))
        .or_else(|| el.str_prop("name"))
        .unwrap_or("icon");
    let variant = el.str_prop("variant").unwrap_or("secondary");
    draw_icon_badge(
        ctx,
        svg,
        icon_name,
        if variant == "primary" {
            "filled"
        } else {
            "neutral"
        },
        30.0,
    );
    30.0
}

pub(super) fn progress(ctx: &mut RenderCtx, svg: &mut Svg, el: &Element, width: f32) -> f32 {
    let t = ctx.theme;
    let label = el.text_prop("label").unwrap_or_default();
    let val = el.num_prop("value").unwrap_or(0.0);
    let max = el.num_prop("max").unwrap_or(100.0).max(1.0);
    let pct = (val / max).clamp(0.0, 1.0) as f32;
    let mut y = 0.0;
    if !label.is_empty() {
        svg.text(
            0.0,
            12.0,
            &truncate_text(&label, 12.5, true, width - 50.0),
            12.5,
            true,
            t.ink,
            "start",
        );
        svg.text(
            width,
            12.0,
            &format!("{:.0}%", pct * 100.0),
            12.0,
            true,
            t.accent,
            "end",
        );
        y = 18.0;
    }
    svg.rect(0.0, y, width, 8.0, 4.0, t.sunk, Some(t.border), 0.8);
    svg.rect(
        0.0,
        y,
        (width * pct).max(4.0),
        8.0,
        4.0,
        t.accent,
        None,
        0.0,
    );
    y + 10.0
}
