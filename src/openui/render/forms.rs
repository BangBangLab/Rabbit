//! Form and input component renderers: Form, FormControl, Label, Input,
//! TextArea, Select, DatePicker, Slider, CheckBoxGroup, RadioGroup,
//! SwitchGroup, Chips, and OptionCards.
use super::{RenderCtx, Svg, content, layout, measure_text, truncate_text};
use crate::openui::ast::{Element, Value};

pub(super) fn form(
    ctx: &mut RenderCtx,
    svg: &mut Svg,
    el: &Element,
    width: f32,
    depth: usize,
) -> f32 {
    let t = ctx.theme;
    let pad = 14.0;
    let inner_w = (width - pad * 2.0).max(60.0);
    let mut inner = Svg::new();
    let mut y = layout::render_flex_children(
        ctx,
        &mut inner,
        el.array_prop("fields"),
        inner_w,
        false,
        12.0,
        false,
        depth,
    );
    if let Some(btns) = el.prop("buttons") {
        let (frag, h) = ctx.render_value_box(btns, inner_w, depth + 1);
        if h > 0.0 {
            if y > 0.0 {
                y += 14.0;
            }
            inner.place(0.0, y, &frag);
            y += h;
        }
    }
    let total_h = y + pad * 2.0;
    svg.rect(0.0, 0.0, width, total_h, 10.0, t.card, Some(t.border), 1.0);
    svg.place(pad, pad, &inner.finish());
    total_h
}

pub(super) fn form_control(
    ctx: &mut RenderCtx,
    svg: &mut Svg,
    el: &Element,
    width: f32,
    depth: usize,
) -> f32 {
    let t = ctx.theme;
    let mut y = 0.0;
    if let Some(lbl) = el.text_prop("label")
        && !lbl.is_empty()
    {
        let required = el
            .prop("input")
            .and_then(Value::as_element)
            .and_then(|i| i.prop("rules"))
            .and_then(Value::as_object)
            .and_then(|m| m.get("required"))
            .is_some_and(Value::is_truthy);
        let text = if required { format!("{lbl} *") } else { lbl };
        svg.text(
            0.0,
            13.0,
            &truncate_text(&text, 12.5, true, width),
            12.5,
            true,
            t.ink,
            "start",
        );
        y += 20.0;
    }
    if let Some(input_val) = el.prop("input") {
        let (frag, h) = ctx.render_value_box(input_val, width, depth + 1);
        svg.place(0.0, y, &frag);
        y += h;
    }
    if let Some(hint) = el.text_prop("hint")
        && !hint.is_empty()
    {
        let mut s = Svg::new();
        let h = content::draw_text_block(&mut s, &hint, width, 11.5, false, t.muted, 1.35);
        svg.place(0.0, y + 4.0, &s.finish());
        y += h + 4.0;
    }
    y
}

pub(super) fn label(ctx: &mut RenderCtx, svg: &mut Svg, el: &Element, width: f32) -> f32 {
    let t = ctx.theme;
    let text = el.text_prop("text").unwrap_or_default();
    content::draw_text_block(svg, &text, width, 12.5, true, t.ink, 1.35)
}

pub(super) fn input(ctx: &mut RenderCtx, svg: &mut Svg, el: &Element, width: f32) -> f32 {
    let t = ctx.theme;
    let h = 34.0;
    let val = el.text_prop("value").filter(|s| !s.is_empty());
    let ph = el.text_prop("placeholder").unwrap_or_default();
    let (display, color) = match val {
        Some(v) => (v, t.ink),
        None => (ph, t.muted),
    };
    svg.rect(0.0, 0.0, width, h, 7.0, t.sunk, Some(t.border), 1.0);
    svg.text(
        10.0,
        21.5,
        &truncate_text(&display, 12.5, false, width - 20.0),
        12.5,
        false,
        color,
        "start",
    );
    h
}

pub(super) fn text_area(ctx: &mut RenderCtx, svg: &mut Svg, el: &Element, width: f32) -> f32 {
    let t = ctx.theme;
    let rows = el.num_prop("rows").unwrap_or(3.0).clamp(2.0, 6.0) as f32;
    let h = (rows * 20.0 + 14.0).clamp(56.0, 120.0);
    let val = el.text_prop("value").filter(|s| !s.is_empty());
    let ph = el.text_prop("placeholder").unwrap_or_default();
    let (display, color) = match val {
        Some(v) => (v, t.ink),
        None => (ph, t.muted),
    };
    svg.rect(0.0, 0.0, width, h, 7.0, t.sunk, Some(t.border), 1.0);
    let mut sub = Svg::new();
    content::draw_text_block(&mut sub, &display, width - 20.0, 12.5, false, color, 1.4);
    svg.place(10.0, 8.0, &sub.finish());
    h
}

pub(super) fn select(ctx: &mut RenderCtx, svg: &mut Svg, el: &Element, width: f32) -> f32 {
    let t = ctx.theme;
    let h = 34.0;
    let selected_val = el.text_prop("value").filter(|s| !s.is_empty());
    let selected_label = selected_val.as_deref().and_then(|val| {
        el.array_prop("items")
            .iter()
            .filter_map(Value::as_element)
            .find(|item| item.str_prop("value") == Some(val))
            .and_then(|item| item.text_prop("label"))
    });
    let (display, color) = if let Some(lbl) = selected_label.or(selected_val) {
        (lbl, t.ink)
    } else {
        (
            el.text_prop("placeholder")
                .unwrap_or_else(|| "Select…".into()),
            t.muted,
        )
    };
    svg.rect(0.0, 0.0, width, h, 7.0, t.sunk, Some(t.border), 1.0);
    svg.text(
        10.0,
        21.5,
        &truncate_text(&display, 12.5, false, width - 34.0),
        12.5,
        false,
        color,
        "start",
    );
    svg.text(width - 14.0, 21.5, "▾", 13.0, false, t.muted, "middle");
    h
}

pub(super) fn date_picker(ctx: &mut RenderCtx, svg: &mut Svg, el: &Element, width: f32) -> f32 {
    let t = ctx.theme;
    let h = 34.0;
    let range = el.str_prop("mode") == Some("range");
    let display = el
        .text_prop("value")
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| {
            if range {
                "YYYY-MM-DD  →  YYYY-MM-DD".into()
            } else {
                "YYYY-MM-DD".into()
            }
        });
    svg.rect(0.0, 0.0, width, h, 7.0, t.sunk, Some(t.border), 1.0);
    svg.text(
        10.0,
        21.5,
        &truncate_text(&display, 12.5, false, width - 36.0),
        12.5,
        false,
        t.muted,
        "start",
    );
    svg.text(width - 16.0, 21.5, "◷", 13.0, false, t.muted, "middle");
    h
}

pub(super) fn slider(ctx: &mut RenderCtx, svg: &mut Svg, el: &Element, width: f32) -> f32 {
    let t = ctx.theme;
    let min = el.num_prop("min").unwrap_or(0.0);
    let max = el.num_prop("max").unwrap_or(100.0);
    let cur = el
        .array_prop("value")
        .first()
        .or_else(|| el.array_prop("defaultValue").first())
        .map(Value::to_number)
        .unwrap_or((min + max) * 0.5);
    let span = (max - min).abs().max(1e-6);
    let pct = ((cur - min) / span).clamp(0.0, 1.0) as f32;

    let label = el.text_prop("label").unwrap_or_default();
    let mut y = 0.0;
    if !label.is_empty() {
        svg.text(0.0, 12.0, &label, 12.0, false, t.muted, "start");
    }
    svg.text(
        width,
        12.0,
        &crate::openui::ast::format_number(cur),
        12.0,
        true,
        t.accent,
        "end",
    );
    y += 22.0;

    let track_w = (width - 16.0).max(40.0);
    let tx = 8.0;
    svg.rect(tx, y - 3.0, track_w, 6.0, 3.0, t.sunk, Some(t.border), 0.8);
    svg.rect(tx, y - 3.0, track_w * pct, 6.0, 3.0, t.accent, None, 0.0);
    svg.circle(tx + track_w * pct, y, 7.0, t.card, Some(t.accent), 2.2);
    y + 12.0
}

pub(super) fn check_box_group(ctx: &mut RenderCtx, svg: &mut Svg, el: &Element, width: f32) -> f32 {
    let t = ctx.theme;
    let items: Vec<&Element> = el
        .array_prop("items")
        .iter()
        .filter_map(Value::as_element)
        .collect();
    let mut y = 0.0;
    for item in items {
        let checked = item.bool_prop("defaultChecked").unwrap_or(false);
        let label = item.text_prop("label").unwrap_or_default();
        let desc = item.text_prop("description").unwrap_or_default();
        if checked {
            svg.rect(0.0, y + 2.0, 16.0, 16.0, 4.0, t.accent, None, 0.0);
            svg.text(8.0, y + 14.0, "✓", 11.5, true, t.accent_fg, "middle");
        } else {
            svg.rect(0.0, y + 2.0, 16.0, 16.0, 4.0, t.card, Some(t.border), 1.2);
        }
        svg.text(
            24.0,
            y + 14.0,
            &truncate_text(&label, 13.0, false, width - 26.0),
            13.0,
            false,
            t.ink,
            "start",
        );
        y += 22.0;
        if !desc.is_empty() {
            svg.text(
                24.0,
                y + 10.0,
                &truncate_text(&desc, 11.5, false, width - 26.0),
                11.5,
                false,
                t.muted,
                "start",
            );
            y += 18.0;
        }
    }
    y
}

pub(super) fn radio_group(ctx: &mut RenderCtx, svg: &mut Svg, el: &Element, width: f32) -> f32 {
    let t = ctx.theme;
    let selected = el
        .text_prop("value")
        .or_else(|| el.text_prop("defaultValue"));
    let items: Vec<&Element> = el
        .array_prop("items")
        .iter()
        .filter_map(Value::as_element)
        .collect();
    let mut y = 0.0;
    for (idx, item) in items.iter().enumerate() {
        let val = item.text_prop("value");
        let active = selected
            .as_deref()
            .is_some_and(|s| Some(s) == val.as_deref())
            || (selected.is_none() && idx == 0);
        let label = item.text_prop("label").unwrap_or_default();
        let desc = item.text_prop("description").unwrap_or_default();
        svg.circle(
            8.0,
            y + 10.0,
            7.5,
            t.card,
            Some(if active { t.accent } else { t.border }),
            1.5,
        );
        if active {
            svg.circle(8.0, y + 10.0, 3.8, t.accent, None, 0.0);
        }
        svg.text(
            24.0,
            y + 14.0,
            &truncate_text(&label, 13.0, false, width - 26.0),
            13.0,
            false,
            t.ink,
            "start",
        );
        y += 22.0;
        if !desc.is_empty() {
            svg.text(
                24.0,
                y + 10.0,
                &truncate_text(&desc, 11.5, false, width - 26.0),
                11.5,
                false,
                t.muted,
                "start",
            );
            y += 18.0;
        }
    }
    y
}

pub(super) fn switch_group(ctx: &mut RenderCtx, svg: &mut Svg, el: &Element, width: f32) -> f32 {
    let t = ctx.theme;
    let items: Vec<&Element> = el
        .array_prop("items")
        .iter()
        .filter_map(Value::as_element)
        .collect();
    let mut y = 0.0;
    for item in items {
        let on = item.bool_prop("defaultChecked").unwrap_or(false);
        let label = item.text_prop("label").unwrap_or_default();
        svg.text(
            0.0,
            y + 15.0,
            &truncate_text(&label, 13.0, false, width - 48.0),
            13.0,
            false,
            t.ink,
            "start",
        );
        let sx = width - 36.0;
        svg.rect(
            sx,
            y + 2.0,
            34.0,
            18.0,
            9.0,
            if on { t.accent } else { t.border },
            None,
            0.0,
        );
        svg.circle(
            if on { sx + 25.0 } else { sx + 9.0 },
            y + 11.0,
            6.5,
            t.card,
            None,
            0.0,
        );
        y += 28.0;
    }
    y
}

pub(super) fn chips(ctx: &mut RenderCtx, svg: &mut Svg, el: &Element, width: f32) -> f32 {
    let t = ctx.theme;
    let items: Vec<&Element> = el
        .array_prop("items")
        .iter()
        .filter_map(Value::as_element)
        .collect();
    let defaults: Vec<String> = match el.prop("defaultValue") {
        Some(Value::String(s)) => vec![s.clone()],
        Some(Value::Array(arr)) => arr.iter().map(Value::to_display_string).collect(),
        _ => Vec::new(),
    };
    let mut x = 0.0;
    let mut y = 0.0;
    let h = 28.0;
    for item in items {
        let label = item.text_prop("label").unwrap_or_default();
        let val = item.text_prop("value").unwrap_or_default();
        let active = defaults.iter().any(|d| d == &val);
        let w = (measure_text(&label, 12.0, active) + 22.0).min(width);
        if x > 0.0 && x + w > width {
            x = 0.0;
            y += h + 6.0;
        }
        let (bg, fg, border) = if active {
            (t.accent_soft, t.accent, t.accent)
        } else {
            (t.sunk, t.text, t.border)
        };
        svg.rect(x, y, w, h, 14.0, bg, Some(border), 1.0);
        svg.text(
            x + w * 0.5,
            y + 18.0,
            &truncate_text(&label, 12.0, active, w - 12.0),
            12.0,
            active,
            fg,
            "middle",
        );
        x += w + 6.0;
    }
    y + h
}

pub(super) fn option_cards(ctx: &mut RenderCtx, svg: &mut Svg, el: &Element, width: f32) -> f32 {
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
    let cols = items.len().clamp(1, 2);
    let col_w = (width - gap * (cols - 1) as f32) / cols as f32;
    let mut y = 0.0;
    for chunk in items.chunks(cols) {
        let card_h = 68.0;
        for (i, item) in chunk.iter().enumerate() {
            let x = i as f32 * (col_w + gap);
            let title = item.text_prop("title").unwrap_or_default();
            let sub = item.text_prop("subtitle").unwrap_or_default();
            svg.rect(x, y, col_w, card_h, 8.0, t.sunk, Some(t.border), 1.0);
            svg.text(
                x + 12.0,
                y + 26.0,
                &truncate_text(&title, 13.0, true, col_w - 24.0),
                13.0,
                true,
                t.ink,
                "start",
            );
            if !sub.is_empty() {
                svg.text(
                    x + 12.0,
                    y + 46.0,
                    &truncate_text(&sub, 11.5, false, col_w - 24.0),
                    11.5,
                    false,
                    t.muted,
                    "start",
                );
            }
        }
        y += card_h + gap;
    }
    (y - gap).max(0.0)
}
