//! Vector SVG charts for OpenUI: BarChart, HorizontalBarChart, LineChart,
//! AreaChart, PieChart, RadialChart, SingleStackedBarChart, RadarChart, ScatterChart.
use super::{RenderCtx, Svg, measure_text, truncate_text};
use crate::openui::ast::{Element, Value, format_number};
use std::f32::consts::{PI, TAU};
use std::fmt::Write as _;

struct SeriesData {
    name: String,
    values: Vec<Option<f64>>,
}

fn extract_2d(el: &Element) -> (Vec<String>, Vec<SeriesData>) {
    let labels: Vec<String> = el
        .array_prop("labels")
        .iter()
        .map(Value::to_display_string)
        .collect();
    let series: Vec<SeriesData> = el
        .array_prop("series")
        .iter()
        .filter_map(|v| match v {
            Value::Element(e) => {
                let name = e
                    .text_prop("category")
                    .or_else(|| e.text_prop("name"))
                    .unwrap_or_default();
                let values = e
                    .array_prop("values")
                    .iter()
                    .map(|x| match x {
                        Value::Null => None,
                        _ => Some(x.to_number()),
                    })
                    .collect();
                Some(SeriesData { name, values })
            }
            Value::Object(map) => {
                let name = map
                    .get("category")
                    .or_else(|| map.get("name"))
                    .map(Value::to_display_string)
                    .unwrap_or_default();
                let values = map
                    .get("values")
                    .and_then(Value::as_array)
                    .unwrap_or(&[])
                    .iter()
                    .map(|x| match x {
                        Value::Null => None,
                        _ => Some(x.to_number()),
                    })
                    .collect();
                Some(SeriesData { name, values })
            }
            _ => None,
        })
        .collect();
    (labels, series)
}

fn extract_1d(el: &Element) -> Vec<(String, f64)> {
    if let Some(Value::Array(slices)) = el.prop("slices") {
        return slices
            .iter()
            .filter_map(|v| {
                let e = v.as_element()?;
                let cat = e.text_prop("category").unwrap_or_default();
                let val = e.num_prop("value").unwrap_or(0.0).max(0.0);
                Some((cat, val))
            })
            .collect();
    }
    let labels = el.array_prop("labels");
    let values = el.array_prop("values");
    let n = labels.len().min(values.len());
    (0..n)
        .map(|i| {
            (
                labels[i].to_display_string(),
                values[i].to_number().max(0.0),
            )
        })
        .collect()
}

fn nice_max(raw: f64) -> f64 {
    if raw <= 0.0 || !raw.is_finite() {
        return 10.0;
    }
    let exp = 10f64.powf(raw.log10().floor());
    let frac = raw / exp;
    let nice = if frac <= 1.0 {
        1.0
    } else if frac <= 1.5 {
        1.5
    } else if frac <= 2.0 {
        2.0
    } else if frac <= 2.5 {
        2.5
    } else if frac <= 3.0 {
        3.0
    } else if frac <= 4.0 {
        4.0
    } else if frac <= 5.0 {
        5.0
    } else if frac <= 6.0 {
        6.0
    } else if frac <= 8.0 {
        8.0
    } else {
        10.0
    };
    nice * exp
}

fn short_num(v: f64) -> String {
    let abs = v.abs();
    if abs >= 1_000_000.0 {
        format!("{:.1}M", v / 1_000_000.0)
    } else if abs >= 10_000.0 {
        format!("{:.1}k", v / 1_000.0)
    } else {
        format_number((v * 100.0).round() / 100.0)
    }
}

fn draw_legend(ctx: &RenderCtx, svg: &mut Svg, names: &[String], width: f32, y: f32) -> f32 {
    if names.is_empty() {
        return 0.0;
    }
    let t = ctx.theme;
    let mut x = 8.0;
    let mut cy = y;
    for (i, name) in names.iter().enumerate() {
        let label = truncate_text(name, 11.5, false, 150.0);
        let item_w = 18.0 + measure_text(&label, 11.5, false) + 12.0;
        if x > 8.0 && x + item_w > width - 8.0 {
            x = 8.0;
            cy += 18.0;
        }
        svg.rect(x, cy, 10.0, 10.0, 3.0, t.chart_color(i), None, 0.0);
        svg.text(x + 15.0, cy + 9.0, &label, 11.5, false, t.text, "start");
        x += item_w;
    }
    (cy - y) + 18.0
}

pub(super) fn bar_chart(ctx: &mut RenderCtx, svg: &mut Svg, el: &Element, width: f32) -> f32 {
    let t = ctx.theme;
    let (labels, series) = extract_2d(el);
    if labels.is_empty() || series.is_empty() {
        return 0.0;
    }
    let stacked = el.str_prop("variant") == Some("stacked");
    let names: Vec<String> = series.iter().map(|s| s.name.clone()).collect();
    let legend_h = draw_legend(ctx, svg, &names, width, 4.0);

    let plot_top = legend_h + 10.0;
    let plot_h = el
        .num_prop("height")
        .map(|v| (v as f32).clamp(140.0, 320.0))
        .unwrap_or(185.0);
    let left = 52.0;
    let right = width - 16.0;
    let plot_w = (right - left).max(80.0);
    let bottom = plot_top + plot_h;

    let max_val = if stacked {
        (0..labels.len())
            .map(|i| {
                series
                    .iter()
                    .filter_map(|s| s.values.get(i).copied().flatten())
                    .map(|v| v.max(0.0))
                    .sum::<f64>()
            })
            .fold(0.0f64, f64::max)
    } else {
        series
            .iter()
            .flat_map(|s| s.values.iter().flatten().copied())
            .fold(0.0f64, f64::max)
    };
    let y_max = nice_max(max_val);

    // Y gridlines & ticks
    for step in 0..=4 {
        let frac = step as f32 / 4.0;
        let gy = bottom - frac * plot_h;
        svg.dashed_line(left, gy, right, gy, t.divider, 1.0);
        let tick = short_num(y_max * frac as f64);
        svg.text(left - 8.0, gy + 3.5, &tick, 10.5, false, t.muted, "end");
    }
    svg.line(left, bottom, right, bottom, t.border, 1.2);

    // Bars
    let n_groups = labels.len();
    let group_w = plot_w / n_groups as f32;
    let pad = (group_w * 0.16).clamp(4.0, 18.0);
    let usable_w = (group_w - pad * 2.0).max(6.0);

    for (gi, label) in labels.iter().enumerate() {
        let gx = left + gi as f32 * group_w + pad;
        if stacked {
            let mut acc_y = bottom;
            for (si, s) in series.iter().enumerate() {
                let val = s.values.get(gi).copied().flatten().unwrap_or(0.0).max(0.0);
                let bh = ((val / y_max) as f32 * plot_h).max(0.0);
                if bh > 0.5 {
                    acc_y -= bh;
                    svg.rect(gx, acc_y, usable_w, bh, 2.0, t.chart_color(si), None, 0.0);
                }
            }
        } else {
            let gap = if series.len() > 1 { 3.0 } else { 0.0 };
            let bw = ((usable_w - gap * (series.len() - 1) as f32) / series.len() as f32)
                .clamp(3.0, 38.0);
            let total_bw = bw * series.len() as f32 + gap * (series.len() - 1) as f32;
            let start_x = gx + (usable_w - total_bw) * 0.5;
            for (si, s) in series.iter().enumerate() {
                let val = s.values.get(gi).copied().flatten().unwrap_or(0.0).max(0.0);
                let bh = ((val / y_max) as f32 * plot_h).max(0.0);
                if bh > 0.5 {
                    svg.rect(
                        start_x + si as f32 * (bw + gap),
                        bottom - bh,
                        bw,
                        bh,
                        3.0,
                        t.chart_color(si),
                        None,
                        0.0,
                    );
                }
            }
        }
        svg.text(
            left + (gi as f32 + 0.5) * group_w,
            bottom + 16.0,
            &truncate_text(label, 10.5, false, group_w - 4.0),
            10.5,
            false,
            t.muted,
            "middle",
        );
    }

    let mut total_h = bottom + 24.0;
    if let Some(xl) = el.text_prop("xLabel")
        && !xl.is_empty()
    {
        svg.text(
            left + plot_w * 0.5,
            total_h + 10.0,
            &xl,
            11.0,
            true,
            t.muted,
            "middle",
        );
        total_h += 16.0;
    }
    total_h
}

pub(super) fn horizontal_bar_chart(
    ctx: &mut RenderCtx,
    svg: &mut Svg,
    el: &Element,
    width: f32,
) -> f32 {
    let t = ctx.theme;
    let (labels, series) = extract_2d(el);
    if labels.is_empty() || series.is_empty() {
        return 0.0;
    }
    let names: Vec<String> = series.iter().map(|s| s.name.clone()).collect();
    let legend_h = if series.len() > 1 {
        draw_legend(ctx, svg, &names, width, 4.0) + 6.0
    } else {
        0.0
    };

    let label_w = labels
        .iter()
        .map(|l| measure_text(l, 12.0, false))
        .fold(64.0f32, f32::max)
        .min(width * 0.34);
    let left = label_w + 12.0;
    let right = width - 48.0;
    let bar_max_w = (right - left).max(60.0);

    let stacked = el.str_prop("variant") == Some("stacked");
    let max_val = if stacked {
        (0..labels.len())
            .map(|i| {
                series
                    .iter()
                    .filter_map(|s| s.values.get(i).copied().flatten())
                    .map(|v| v.max(0.0))
                    .sum::<f64>()
            })
            .fold(0.0f64, f64::max)
    } else {
        series
            .iter()
            .flat_map(|s| s.values.iter().flatten().copied())
            .fold(0.0f64, f64::max)
    };
    let x_max = nice_max(max_val);

    let mut y = legend_h + 4.0;
    let bar_h = if stacked || series.len() == 1 {
        18.0
    } else {
        12.0
    };
    for (gi, label) in labels.iter().enumerate() {
        let group_h = if stacked {
            bar_h + 10.0
        } else {
            series.len() as f32 * (bar_h + 3.0) + 7.0
        };
        svg.text(
            left - 10.0,
            y + group_h * 0.5 + 3.5,
            &truncate_text(label, 12.0, false, label_w),
            12.0,
            false,
            t.text,
            "end",
        );
        if stacked {
            let mut bx = left;
            let mut total = 0.0;
            for (si, s) in series.iter().enumerate() {
                let val = s.values.get(gi).copied().flatten().unwrap_or(0.0).max(0.0);
                total += val;
                let bw = (val / x_max) as f32 * bar_max_w;
                if bw > 0.5 {
                    svg.rect(bx, y + 4.0, bw, bar_h, 3.0, t.chart_color(si), None, 0.0);
                    bx += bw;
                }
            }
            svg.text(
                bx + 6.0,
                y + 4.0 + bar_h * 0.72,
                &short_num(total),
                11.0,
                true,
                t.muted,
                "start",
            );
        } else {
            for (si, s) in series.iter().enumerate() {
                let val = s.values.get(gi).copied().flatten().unwrap_or(0.0).max(0.0);
                let bw = ((val / x_max) as f32 * bar_max_w).max(2.0);
                let by = y + 3.0 + si as f32 * (bar_h + 3.0);
                svg.rect(left, by, bw, bar_h, 3.0, t.chart_color(si), None, 0.0);
                svg.text(
                    left + bw + 6.0,
                    by + bar_h * 0.78,
                    &short_num(val),
                    10.5,
                    false,
                    t.muted,
                    "start",
                );
            }
        }
        y += group_h;
    }
    y + 4.0
}

pub(super) fn line_chart(
    ctx: &mut RenderCtx,
    svg: &mut Svg,
    el: &Element,
    width: f32,
    area: bool,
) -> f32 {
    let t = ctx.theme;
    let (labels, series) = extract_2d(el);
    if labels.is_empty() || series.is_empty() {
        return 0.0;
    }
    let names: Vec<String> = series.iter().map(|s| s.name.clone()).collect();
    let legend_h = draw_legend(ctx, svg, &names, width, 4.0);

    let plot_top = legend_h + 10.0;
    let plot_h = el
        .num_prop("height")
        .map(|v| (v as f32).clamp(140.0, 320.0))
        .unwrap_or(185.0);
    let left = 52.0;
    let right = width - 18.0;
    let plot_w = (right - left).max(80.0);
    let bottom = plot_top + plot_h;

    let max_val = series
        .iter()
        .flat_map(|s| s.values.iter().flatten().copied())
        .fold(0.0f64, f64::max);
    let y_max = nice_max(max_val);

    for step in 0..=4 {
        let frac = step as f32 / 4.0;
        let gy = bottom - frac * plot_h;
        svg.dashed_line(left, gy, right, gy, t.divider, 1.0);
        svg.text(
            left - 8.0,
            gy + 3.5,
            &short_num(y_max * frac as f64),
            10.5,
            false,
            t.muted,
            "end",
        );
    }
    svg.line(left, bottom, right, bottom, t.border, 1.2);

    let step_x = if labels.len() > 1 {
        plot_w / (labels.len() - 1) as f32
    } else {
        0.0
    };
    let step_mode = el.str_prop("variant") == Some("step");

    for (si, s) in series.iter().enumerate() {
        let color = t.chart_color(si);
        let pts: Vec<(f32, f32)> = (0..labels.len())
            .filter_map(|i| {
                let v = s.values.get(i).copied().flatten()?;
                let px = if labels.len() > 1 {
                    left + i as f32 * step_x
                } else {
                    left + plot_w * 0.5
                };
                let py = bottom - ((v.max(0.0) / y_max) as f32 * plot_h).clamp(0.0, plot_h);
                Some((px, py))
            })
            .collect();
        if pts.is_empty() {
            continue;
        }
        let mut path = String::new();
        for (i, &(px, py)) in pts.iter().enumerate() {
            if i == 0 {
                let _ = write!(path, "M {px:.1} {py:.1}");
            } else if step_mode {
                let prev_y = pts[i - 1].1;
                let _ = write!(path, " L {px:.1} {prev_y:.1} L {px:.1} {py:.1}");
            } else {
                let _ = write!(path, " L {px:.1} {py:.1}");
            }
        }
        if area && pts.len() >= 2 {
            let first_x = pts.first().unwrap().0;
            let last_x = pts.last().unwrap().0;
            svg.raw(&format!(
                r#"<path d="{path} L {last_x:.1} {bottom:.1} L {first_x:.1} {bottom:.1} Z" fill="{color}" opacity="0.18"/>"#
            ));
        }
        svg.raw(&format!(
            r#"<path d="{path}" fill="none" stroke="{color}" stroke-width="2.2" stroke-linejoin="round" stroke-linecap="round"/>"#
        ));
        if pts.len() <= 20 {
            for (px, py) in pts {
                svg.circle(px, py, 3.3, t.card, Some(color), 2.0);
            }
        }
    }

    // X-axis labels (thin out when dense)
    let skip = (labels.len() / 8).max(1);
    for (i, label) in labels.iter().enumerate() {
        if i % skip != 0 && i + 1 != labels.len() {
            continue;
        }
        let px = if labels.len() > 1 {
            left + i as f32 * step_x
        } else {
            left + plot_w * 0.5
        };
        svg.text(
            px,
            bottom + 16.0,
            &truncate_text(label, 10.5, false, 64.0),
            10.5,
            false,
            t.muted,
            "middle",
        );
    }

    let mut total_h = bottom + 24.0;
    if let Some(xl) = el.text_prop("xLabel")
        && !xl.is_empty()
    {
        svg.text(
            left + plot_w * 0.5,
            total_h + 10.0,
            &xl,
            11.0,
            true,
            t.muted,
            "middle",
        );
        total_h += 16.0;
    }
    total_h
}

pub(super) fn pie_chart(ctx: &mut RenderCtx, svg: &mut Svg, el: &Element, width: f32) -> f32 {
    let t = ctx.theme;
    let items = extract_1d(el);
    let total: f64 = items.iter().map(|(_, v)| *v).sum();
    if items.is_empty() || total <= 0.0 {
        return 0.0;
    }
    let donut = el.str_prop("variant") == Some("donut");
    let semi = el.str_prop("appearance") == Some("semiCircular");
    let r = (width * 0.16).clamp(52.0, 82.0);
    let cx = r + 24.0;
    let cy = r + 14.0;
    let sweep_total = if semi { PI } else { TAU };
    let mut angle = if semi { PI } else { -PI * 0.5 };

    for (i, (_, val)) in items.iter().enumerate() {
        let frac = (*val / total) as f32;
        if frac <= 0.0001 {
            continue;
        }
        let color = t.chart_color(i);
        if frac >= 0.999 && !semi {
            svg.circle(cx, cy, r, color, None, 0.0);
        } else {
            let next = angle + frac * sweep_total;
            let x1 = cx + r * angle.cos();
            let y1 = cy + r * angle.sin();
            let x2 = cx + r * next.cos();
            let y2 = cy + r * next.sin();
            let large = if next - angle > PI { 1 } else { 0 };
            svg.raw(&format!(
                r#"<path d="M {cx:.1} {cy:.1} L {x1:.1} {y1:.1} A {r:.1} {r:.1} 0 {large} 1 {x2:.1} {y2:.1} Z" fill="{color}" stroke="{}" stroke-width="1.4"/>"#,
                t.card
            ));
            angle = next;
        }
    }
    if donut {
        svg.circle(cx, cy, r * 0.54, t.card, None, 0.0);
        svg.text(cx, cy + 4.5, &short_num(total), 14.0, true, t.ink, "middle");
    }

    // Side legend
    let lx = cx + r + 28.0;
    let lw = (width - lx - 8.0).max(80.0);
    let mut ly = 18.0;
    for (i, (label, val)) in items.iter().enumerate() {
        let pct = (*val / total) * 100.0;
        svg.rect(lx, ly, 10.0, 10.0, 3.0, t.chart_color(i), None, 0.0);
        svg.text(
            lx + 16.0,
            ly + 9.0,
            &truncate_text(label, 12.0, false, lw - 64.0),
            12.0,
            false,
            t.text,
            "start",
        );
        svg.text(
            lx + lw,
            ly + 9.0,
            &format!("{pct:.0}%"),
            11.5,
            true,
            t.ink,
            "end",
        );
        ly += 22.0;
    }

    let chart_h = if semi { cy + 16.0 } else { cy + r + 14.0 };
    chart_h.max(ly + 8.0)
}

pub(super) fn radial_chart(ctx: &mut RenderCtx, svg: &mut Svg, el: &Element, width: f32) -> f32 {
    let t = ctx.theme;
    let items = extract_1d(el);
    if items.is_empty() {
        return 0.0;
    }
    let max_val = items
        .iter()
        .map(|(_, v)| *v)
        .fold(0.0f64, f64::max)
        .max(1.0);
    let mut y = 6.0;
    for (i, (label, val)) in items.iter().take(8).enumerate() {
        let pct = (*val / max_val).clamp(0.0, 1.0) as f32;
        svg.text(
            0.0,
            y + 11.0,
            &truncate_text(label, 12.0, false, width - 64.0),
            12.0,
            false,
            t.text,
            "start",
        );
        svg.text(width, y + 11.0, &short_num(*val), 11.5, true, t.ink, "end");
        svg.rect(0.0, y + 16.0, width, 8.0, 4.0, t.sunk, None, 0.0);
        svg.rect(
            0.0,
            y + 16.0,
            (width * pct).max(4.0),
            8.0,
            4.0,
            t.chart_color(i),
            None,
            0.0,
        );
        y += 32.0;
    }
    y
}

pub(super) fn single_stacked_bar(
    ctx: &mut RenderCtx,
    svg: &mut Svg,
    el: &Element,
    width: f32,
) -> f32 {
    let t = ctx.theme;
    let items = extract_1d(el);
    let total: f64 = items.iter().map(|(_, v)| *v).sum();
    if items.is_empty() || total <= 0.0 {
        return 0.0;
    }
    let bar_h = 26.0;
    let clip_id = ctx.next_clip_id();
    svg.raw(&format!(
        r#"<defs><clipPath id="{clip_id}"><rect x="0" y="0" width="{width:.1}" height="{bar_h:.1}" rx="6"/></clipPath></defs>"#
    ));
    svg.raw(&format!(r#"<g clip-path="url(#{clip_id})">"#));
    let mut x = 0.0;
    for (i, (_, val)) in items.iter().enumerate() {
        let w = (*val / total) as f32 * width;
        if w > 0.5 {
            svg.rect(x, 0.0, w, bar_h, 0.0, t.chart_color(i), None, 0.0);
            x += w;
        }
    }
    svg.raw("</g>");
    let names: Vec<String> = items
        .iter()
        .map(|(l, v)| format!("{l} ({:.0}%)", (*v / total) * 100.0))
        .collect();
    let leg_h = draw_legend(ctx, svg, &names, width, bar_h + 10.0);
    bar_h + 10.0 + leg_h
}

pub(super) fn radar_chart(ctx: &mut RenderCtx, svg: &mut Svg, el: &Element, width: f32) -> f32 {
    let t = ctx.theme;
    let (labels, series) = extract_2d(el);
    if labels.len() < 3 || series.is_empty() {
        return 0.0;
    }
    let names: Vec<String> = series.iter().map(|s| s.name.clone()).collect();
    let legend_h = draw_legend(ctx, svg, &names, width, 4.0);
    let r = (width * 0.19).clamp(60.0, 96.0);
    let cx = width * 0.5;
    let cy = legend_h + r + 26.0;
    let n = labels.len();

    let max_val = nice_max(
        series
            .iter()
            .flat_map(|s| s.values.iter().flatten().copied())
            .fold(0.0f64, f64::max),
    );

    // Concentric rings
    for ring in 1..=4 {
        let rr = r * ring as f32 / 4.0;
        let mut pts = String::new();
        for i in 0..n {
            let a = -PI * 0.5 + TAU * i as f32 / n as f32;
            let _ = write!(pts, "{:.1},{:.1} ", cx + rr * a.cos(), cy + rr * a.sin());
        }
        svg.raw(&format!(
            r#"<polygon points="{pts}" fill="none" stroke="{}" stroke-width="0.9"/>"#,
            t.divider
        ));
    }
    // Spokes & labels
    for (i, label) in labels.iter().enumerate() {
        let a = -PI * 0.5 + TAU * i as f32 / n as f32;
        let ex = cx + r * a.cos();
        let ey = cy + r * a.sin();
        svg.line(cx, cy, ex, ey, t.divider, 0.9);
        let lx = cx + (r + 14.0) * a.cos();
        let ly = cy + (r + 14.0) * a.sin() + 4.0;
        let anchor = if a.cos() > 0.25 {
            "start"
        } else if a.cos() < -0.25 {
            "end"
        } else {
            "middle"
        };
        svg.text(
            lx,
            ly,
            &truncate_text(label, 11.0, false, 90.0),
            11.0,
            false,
            t.muted,
            anchor,
        );
    }
    // Polygons
    for (si, s) in series.iter().enumerate() {
        let color = t.chart_color(si);
        let mut pts = String::new();
        for i in 0..n {
            let val = s.values.get(i).copied().flatten().unwrap_or(0.0).max(0.0);
            let frac = ((val / max_val) as f32).clamp(0.0, 1.0);
            let a = -PI * 0.5 + TAU * i as f32 / n as f32;
            let _ = write!(
                pts,
                "{:.1},{:.1} ",
                cx + r * frac * a.cos(),
                cy + r * frac * a.sin()
            );
        }
        svg.raw(&format!(
            r#"<polygon points="{pts}" fill="{color}" fill-opacity="0.18" stroke="{color}" stroke-width="2"/>"#
        ));
    }
    cy + r + 24.0
}

pub(super) fn scatter_chart(ctx: &mut RenderCtx, svg: &mut Svg, el: &Element, width: f32) -> f32 {
    let t = ctx.theme;
    let datasets = el.array_prop("datasets");
    if datasets.is_empty() {
        return 0.0;
    }
    let mut parsed: Vec<(String, Vec<(f64, f64)>)> = Vec::new();
    for ds in datasets {
        let Some(e) = ds.as_element() else {
            continue;
        };
        let name = e.text_prop("name").unwrap_or_default();
        let pts: Vec<(f64, f64)> = e
            .array_prop("points")
            .iter()
            .filter_map(|p| {
                let pe = p.as_element()?;
                Some((pe.num_prop("x")?, pe.num_prop("y")?))
            })
            .collect();
        parsed.push((name, pts));
    }
    let names: Vec<String> = parsed.iter().map(|(n, _)| n.clone()).collect();
    let legend_h = draw_legend(ctx, svg, &names, width, 4.0);
    let plot_top = legend_h + 10.0;
    let plot_h = 180.0;
    let left = 52.0;
    let right = width - 18.0;
    let plot_w = (right - left).max(80.0);
    let bottom = plot_top + plot_h;

    let max_x = nice_max(
        parsed
            .iter()
            .flat_map(|(_, pts)| pts.iter().map(|(x, _)| *x))
            .fold(0.0f64, f64::max),
    );
    let max_y = nice_max(
        parsed
            .iter()
            .flat_map(|(_, pts)| pts.iter().map(|(_, y)| *y))
            .fold(0.0f64, f64::max),
    );

    for step in 0..=4 {
        let f = step as f32 / 4.0;
        let gy = bottom - f * plot_h;
        svg.dashed_line(left, gy, right, gy, t.divider, 1.0);
        svg.text(
            left - 8.0,
            gy + 3.5,
            &short_num(max_y * f as f64),
            10.5,
            false,
            t.muted,
            "end",
        );
        let gx = left + f * plot_w;
        svg.text(
            gx,
            bottom + 15.0,
            &short_num(max_x * f as f64),
            10.5,
            false,
            t.muted,
            "middle",
        );
    }
    svg.line(left, bottom, right, bottom, t.border, 1.2);
    svg.line(left, plot_top, left, bottom, t.border, 1.2);

    for (si, (_, pts)) in parsed.iter().enumerate() {
        let color = t.chart_color(si);
        for &(x, y) in pts {
            let px = left + ((x.max(0.0) / max_x) as f32 * plot_w).clamp(0.0, plot_w);
            let py = bottom - ((y.max(0.0) / max_y) as f32 * plot_h).clamp(0.0, plot_h);
            svg.circle(px, py, 4.2, color, Some(t.card), 1.0);
        }
    }
    bottom + 24.0
}
