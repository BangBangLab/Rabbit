//! Column-oriented OpenUI `Table` (with `Col` and component cells) and `EditableTable`.
use super::{RenderCtx, Svg, content, measure_text, truncate_text};
use crate::openui::ast::{Element, Value};

pub(super) fn render_table(
    ctx: &mut RenderCtx,
    svg: &mut Svg,
    el: &Element,
    width: f32,
    depth: usize,
) -> f32 {
    let cols: Vec<&Element> = el
        .array_prop("columns")
        .iter()
        .filter_map(Value::as_element)
        .collect();
    if cols.is_empty() {
        return 0.0;
    }
    let headers: Vec<String> = cols
        .iter()
        .map(|c| c.text_prop("label").unwrap_or_default())
        .collect();
    let numeric: Vec<bool> = cols
        .iter()
        .map(|c| c.str_prop("type") == Some("number"))
        .collect();
    let data: Vec<&[Value]> = cols.iter().map(|c| c.array_prop("data")).collect();
    let col_rows = data.iter().map(|d| d.len()).max().unwrap_or(0);
    if col_rows > 0 {
        return draw_column_table(
            ctx,
            svg,
            &headers,
            &numeric,
            &data,
            col_rows.min(40),
            width,
            depth,
        );
    }

    // Support row-oriented shorthand: `Table([Col("A", "string"), Col("B", "number")], [[a1, b1], ...])`.
    let rows = el.array_prop("rows");
    let ncols = headers.len();
    let mut transposed: Vec<Vec<Value>> = vec![Vec::with_capacity(rows.len()); ncols];
    for row in rows.iter().take(40) {
        let cells = row.as_array().unwrap_or(&[]);
        for (c, col) in transposed.iter_mut().enumerate() {
            col.push(cells.get(c).cloned().unwrap_or(Value::Null));
        }
    }
    let slices: Vec<&[Value]> = transposed.iter().map(Vec::as_slice).collect();
    draw_column_table(
        ctx,
        svg,
        &headers,
        &numeric,
        &slices,
        rows.len().min(40),
        width,
        depth,
    )
}

pub(super) fn render_editable_table(
    ctx: &mut RenderCtx,
    svg: &mut Svg,
    el: &Element,
    width: f32,
) -> f32 {
    let col_defs = el.array_prop("columns");
    if col_defs.is_empty() {
        return 0.0;
    }
    let mut headers = Vec::with_capacity(col_defs.len());
    let mut numeric = Vec::with_capacity(col_defs.len());
    let mut select_labels: Vec<Vec<(String, String)>> = Vec::with_capacity(col_defs.len());
    for def in col_defs {
        let obj = def.as_object();
        let header = obj
            .and_then(|m| m.get("header").or_else(|| m.get("key")))
            .map(Value::to_display_string)
            .unwrap_or_default();
        let kind = obj
            .and_then(|m| m.get("type"))
            .and_then(Value::as_str)
            .unwrap_or("text");
        let opts = obj
            .and_then(|m| m.get("options"))
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(|o| {
                        let om = o.as_object()?;
                        Some((
                            om.get("value")?.to_display_string(),
                            om.get("label")?.to_display_string(),
                        ))
                    })
                    .collect()
            })
            .unwrap_or_default();
        headers.push(header);
        numeric.push(kind == "number");
        select_labels.push(opts);
    }

    let rows = el.array_prop("data");
    let ncols = headers.len();
    let mut cols: Vec<Vec<Value>> = vec![Vec::with_capacity(rows.len()); ncols];
    for row in rows.iter().take(40) {
        let vals = row
            .as_object()
            .and_then(|m| m.get("values"))
            .and_then(Value::as_array)
            .unwrap_or(&[]);
        for c in 0..ncols {
            let v = vals.get(c).cloned().unwrap_or(Value::Null);
            let mapped = if !select_labels[c].is_empty() {
                let raw = v.to_display_string();
                let label = select_labels[c]
                    .iter()
                    .find(|(k, _)| k == &raw)
                    .map(|(_, l)| l.clone())
                    .unwrap_or(raw);
                Value::String(label)
            } else {
                v
            };
            cols[c].push(mapped);
        }
    }
    let slices: Vec<&[Value]> = cols.iter().map(Vec::as_slice).collect();
    draw_column_table(
        ctx,
        svg,
        &headers,
        &numeric,
        &slices,
        rows.len().min(40),
        width,
        0,
    )
}

#[allow(clippy::too_many_arguments)]
fn draw_column_table(
    ctx: &mut RenderCtx,
    svg: &mut Svg,
    headers: &[String],
    numeric: &[bool],
    cols: &[&[Value]],
    row_count: usize,
    width: f32,
    depth: usize,
) -> f32 {
    let t = ctx.theme;
    let ncols = headers.len();
    if ncols == 0 {
        return 0.0;
    }

    // Estimate natural column widths from header and sample rows.
    let mut wants = vec![48.0f32; ncols];
    for c in 0..ncols {
        wants[c] = wants[c].max(measure_text(&headers[c], 12.0, true) + 22.0);
        for v in cols[c].iter().take(12) {
            let w = match v {
                Value::Element(e) if e.kind == "Tag" || e.kind == "Badge" => {
                    content::tag_size(e).0 + 18.0
                }
                Value::Element(e) if e.kind == "Button" => {
                    measure_text(&e.text_prop("label").unwrap_or_default(), 12.0, true) + 36.0
                }
                _ => measure_text(&v.to_display_string(), 12.5, false) + 20.0,
            };
            wants[c] = wants[c].max(w.min(220.0));
        }
    }
    let sum_wants: f32 = wants.iter().sum();
    let col_widths: Vec<f32> = wants
        .iter()
        .map(|w| (w / sum_wants.max(1.0)) * width)
        .collect();
    let mut col_x = Vec::with_capacity(ncols);
    let mut acc = 0.0;
    for &w in &col_widths {
        col_x.push(acc);
        acc += w;
    }

    let head_h = 34.0;
    let mut body = Svg::new();
    let mut y = head_h;

    for r in 0..row_count {
        let mut cells_svg = Vec::with_capacity(ncols);
        let mut row_h = 32.0f32;
        for c in 0..ncols {
            let cw = col_widths[c];
            let pad = 10.0;
            let inner_w = (cw - pad * 2.0).max(16.0);
            let val = cols[c].get(r).unwrap_or(&Value::Null);
            let mut cell = Svg::new();
            let ch = match val {
                Value::Element(el) => {
                    let (frag, h) = ctx.render_element_box(el, inner_w, depth + 1);
                    cell.place(pad, 6.0, &frag);
                    h + 12.0
                }
                _ => {
                    let text = val.to_display_string();
                    let right = numeric[c] || matches!(val, Value::Number(_));
                    let tx = if right { cw - pad } else { pad };
                    let anchor = if right { "end" } else { "start" };
                    cell.text(
                        tx,
                        20.0,
                        &truncate_text(&text, 12.5, false, inner_w),
                        12.5,
                        false,
                        t.text,
                        anchor,
                    );
                    32.0
                }
            };
            row_h = row_h.max(ch);
            cells_svg.push(cell.finish());
        }
        if r % 2 == 1 {
            body.rect(0.0, y, width, row_h, 0.0, t.sunk, None, 0.0);
        }
        body.line(0.0, y, width, y, t.divider, 1.0);
        for (c, frag) in cells_svg.into_iter().enumerate() {
            body.place(col_x[c], y, &frag);
        }
        y += row_h;
    }

    let total_h = y.max(head_h);
    let clip_id = ctx.next_clip_id();
    svg.raw(&format!(
        r#"<defs><clipPath id="{clip_id}"><rect x="0" y="0" width="{width:.1}" height="{total_h:.1}" rx="8"/></clipPath></defs>"#
    ));
    svg.rect(0.0, 0.0, width, total_h, 8.0, t.card, None, 0.0);
    svg.raw(&format!(r#"<g clip-path="url(#{clip_id})">"#));
    svg.rect(0.0, 0.0, width, head_h, 0.0, t.sunk, None, 0.0);
    for c in 0..ncols {
        let cw = col_widths[c];
        let pad = 10.0;
        let anchor = if numeric[c] { "end" } else { "start" };
        let tx = if numeric[c] {
            col_x[c] + cw - pad
        } else {
            col_x[c] + pad
        };
        svg.text(
            tx,
            21.0,
            &truncate_text(&headers[c], 12.0, true, (cw - pad * 2.0).max(12.0)),
            12.0,
            true,
            t.ink,
            anchor,
        );
    }
    svg.place(0.0, 0.0, &body.finish());
    svg.raw("</g>");
    svg.rect(0.0, 0.0, width, total_h, 8.0, "none", Some(t.border), 1.0);
    total_h
}
