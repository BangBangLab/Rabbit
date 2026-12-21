//! Two-pass SVG layout engine for OpenUI component trees.
//! Child subtrees render into local `(0, 0)` fragments so parent containers
//! draw backgrounds, equal-height grids, and borders with exact dimensions.
mod cards;
mod charts;
mod content;
mod forms;
mod layout;
mod table;

use super::ast::{Element, Value};
use super::theme::Theme;
use std::fmt::Write as _;

pub const CANVAS_WIDTH: f32 = 720.0;
const OUTER_PAD: f32 = 16.0;
const MAX_RENDER_DEPTH: usize = 24;
const MAX_SVG_HEIGHT: f32 = 6000.0;

pub fn render_root(root: &Element, dark: bool) -> String {
    let theme = Theme::new(dark);
    let inner_w = CANVAS_WIDTH - OUTER_PAD * 2.0;
    let mut ctx = RenderCtx { theme, clip_seq: 0 };
    let (body, content_h) = ctx.render_element_box(root, inner_w, 0);
    let total_h = (content_h + OUTER_PAD * 2.0).clamp(48.0, MAX_SVG_HEIGHT);

    let mut out = String::with_capacity(body.len() + 512);
    let _ = writeln!(
        out,
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{CANVAS_WIDTH:.1}" height="{total_h:.1}" viewBox="0 0 {CANVAS_WIDTH:.1} {total_h:.1}">"#
    );
    let _ = writeln!(
        out,
        r#"<rect x="0" y="0" width="{CANVAS_WIDTH:.1}" height="{total_h:.1}" rx="12" fill="{}"/>"#,
        theme.bg
    );
    let _ = writeln!(
        out,
        r#"<g transform="translate({OUTER_PAD:.1},{OUTER_PAD:.1})">{body}</g>"#
    );
    out.push_str("</svg>\n");
    out
}

pub(super) struct RenderCtx {
    pub theme: Theme,
    clip_seq: usize,
}

impl RenderCtx {
    pub(super) fn next_clip_id(&mut self) -> String {
        self.clip_seq += 1;
        format!("oui-clip-{}", self.clip_seq)
    }

    pub(super) fn render_element_box(
        &mut self,
        el: &Element,
        width: f32,
        depth: usize,
    ) -> (String, f32) {
        if depth >= MAX_RENDER_DEPTH || width < 12.0 {
            return (String::new(), 0.0);
        }
        let mut svg = Svg::new();
        let h = self.render_element(&mut svg, el, width, depth);
        (svg.finish(), h.min(MAX_SVG_HEIGHT))
    }

    pub(super) fn render_value_box(
        &mut self,
        val: &Value,
        width: f32,
        depth: usize,
    ) -> (String, f32) {
        if depth >= MAX_RENDER_DEPTH {
            return (String::new(), 0.0);
        }
        match val {
            Value::Element(el) => self.render_element_box(el, width, depth),
            Value::String(s) if !s.is_empty() => {
                let mut svg = Svg::new();
                let h = content::draw_text_block(
                    &mut svg,
                    s,
                    width,
                    13.5,
                    false,
                    self.theme.text,
                    1.45,
                );
                (svg.finish(), h)
            }
            Value::Number(_) | Value::Bool(_) => {
                let s = val.to_display_string();
                let mut svg = Svg::new();
                let h = content::draw_text_block(
                    &mut svg,
                    &s,
                    width,
                    13.5,
                    false,
                    self.theme.text,
                    1.45,
                );
                (svg.finish(), h)
            }
            Value::Array(items) => {
                let mut svg = Svg::new();
                let mut y = 0.0;
                for item in items {
                    let (frag, h) = self.render_value_box(item, width, depth + 1);
                    if h > 0.0 {
                        if y > 0.0 {
                            y += 10.0;
                        }
                        svg.place(0.0, y, &frag);
                        y += h;
                    }
                }
                (svg.finish(), y)
            }
            _ => (String::new(), 0.0),
        }
    }

    pub(super) fn render_element(
        &mut self,
        svg: &mut Svg,
        el: &Element,
        width: f32,
        depth: usize,
    ) -> f32 {
        match el.kind.as_str() {
            // Layout
            "Stack" | "Row" | "Grid" => layout::stack(self, svg, el, width, depth),
            "Card" => layout::card(self, svg, el, width, depth),
            "CardHeader" | "Header" => layout::card_header(self, svg, el, width),
            "InlineHeader" => layout::inline_header(self, svg, el, width),
            "Tabs" => layout::tabs(self, svg, el, width, depth),
            "Accordion" => layout::accordion(self, svg, el, width, depth),
            "SectionBlock" => layout::section_block(self, svg, el, width, depth),
            "Steps" => layout::steps(self, svg, el, width),
            "Carousel" => layout::carousel(self, svg, el, width, depth),
            "Separator" | "Divider" => layout::separator(self, svg, el, width),
            "Modal" => layout::modal(self, svg, el, width, depth),

            // Content & Actions
            "TextContent" => content::text_content(self, svg, el, width),
            "MarkDownRenderer" => content::markdown_renderer(self, svg, el, width),
            "Callout" | "TextCallout" => content::callout(self, svg, el, width),
            "CodeBlock" => content::code_block(self, svg, el, width),
            "Tag" | "Badge" => content::tag(self, svg, el, width),
            "TagBlock" => content::tag_block(self, svg, el, width),
            "Icon" => content::icon(self, svg, el),
            "Image" | "ImageBlock" => content::image_placeholder(self, svg, el, width),
            "ImageGallery" => content::image_gallery(self, svg, el, width),
            "ListBlock" => content::list_block(self, svg, el, width),
            "EntityList" => content::entity_list(self, svg, el, width),
            "FollowUpBlock" => content::followup_block(self, svg, el, width),
            "Button" => content::button(self, svg, el, width),
            "Buttons" => content::buttons(self, svg, el, width),
            "IconButton" => content::icon_button(self, svg, el),
            "Progress" => content::progress(self, svg, el, width),

            // Card blocks & inline building blocks
            "SnippetCardBlock" => cards::snippet_card_block(self, svg, el, width, depth),
            "OverviewCardBlock" => cards::overview_card_block(self, svg, el, width, depth),
            "ContextCardBlock" => cards::context_card_block(self, svg, el, width, depth),
            "CompositeCardBlock" => cards::composite_card_block(self, svg, el, width, depth),
            "VisualCardBlock" => cards::visual_card_block(self, svg, el, width, depth),
            "Text" | "BoldText" => cards::text_block_item(self, svg, el, width),
            "IconText" => cards::icon_text(self, svg, el, width),
            "ImageText" | "ImageTextLarge" => cards::image_text(self, svg, el, width),
            "MetricIndicatorInline" | "MetricIndicatorWithStrikethrough" => {
                cards::metric_indicator(self, svg, el, width)
            }
            "Metric" | "Stat" | "KPI" => cards::metric_shorthand(self, svg, el, width),

            // Tables
            "Table" => table::render_table(self, svg, el, width, depth),
            "EditableTable" => table::render_editable_table(self, svg, el, width),

            // Charts
            "BarChart" | "BarChartCondensed" => charts::bar_chart(self, svg, el, width),
            "HorizontalBarChart" => charts::horizontal_bar_chart(self, svg, el, width),
            "LineChart" | "LineChartCondensed" => charts::line_chart(self, svg, el, width, false),
            "AreaChart" | "AreaChartCondensed" => charts::line_chart(self, svg, el, width, true),
            "PieChart" => charts::pie_chart(self, svg, el, width),
            "RadialChart" => charts::radial_chart(self, svg, el, width),
            "SingleStackedBarChart" => charts::single_stacked_bar(self, svg, el, width),
            "RadarChart" => charts::radar_chart(self, svg, el, width),
            "ScatterChart" => charts::scatter_chart(self, svg, el, width),

            // Forms
            "Form" => forms::form(self, svg, el, width, depth),
            "FormControl" => forms::form_control(self, svg, el, width, depth),
            "Label" => forms::label(self, svg, el, width),
            "Input" => forms::input(self, svg, el, width),
            "TextArea" => forms::text_area(self, svg, el, width),
            "Select" => forms::select(self, svg, el, width),
            "DatePicker" => forms::date_picker(self, svg, el, width),
            "Slider" => forms::slider(self, svg, el, width),
            "CheckBoxGroup" => forms::check_box_group(self, svg, el, width),
            "RadioGroup" => forms::radio_group(self, svg, el, width),
            "SwitchGroup" => forms::switch_group(self, svg, el, width),
            "Chips" => forms::chips(self, svg, el, width),
            "OptionCards" => forms::option_cards(self, svg, el, width),

            // Graceful fallback for custom user/library components
            _ => self.render_generic_component(svg, el, width, depth),
        }
    }

    fn render_generic_component(
        &mut self,
        svg: &mut Svg,
        el: &Element,
        width: f32,
        depth: usize,
    ) -> f32 {
        let t = self.theme;
        let pad = 12.0;
        let inner_w = (width - pad * 2.0).max(40.0);
        let mut inner = Svg::new();
        let mut y = 0.0;

        // Component badge title
        let badge_w = (measure_text(&el.kind, 11.5, true) + 14.0).min(inner_w);
        inner.rect(0.0, 0.0, badge_w, 20.0, 6.0, t.accent_soft, None, 0.0);
        inner.text(
            7.0,
            13.5,
            &truncate_text(&el.kind, 11.5, true, badge_w - 10.0),
            11.5,
            true,
            t.accent,
            "start",
        );
        y += 26.0;

        for arg in &el.args {
            match arg {
                Value::Null | Value::Action(_) => {}
                Value::Element(_) | Value::Array(_) => {
                    let (frag, h) = self.render_value_box(arg, inner_w, depth + 1);
                    if h > 0.0 {
                        inner.place(0.0, y, &frag);
                        y += h + 6.0;
                    }
                }
                _ => {
                    let s = arg.to_display_string();
                    if !s.is_empty() {
                        let mut sub = Svg::new();
                        let bh = content::draw_text_block(
                            &mut sub, &s, inner_w, 13.0, false, t.text, 1.4,
                        );
                        inner.place(0.0, y, &sub.finish());
                        y += bh + 4.0;
                    }
                }
            }
        }
        let total_h = (y + pad * 2.0 - 4.0).max(40.0);
        svg.rect(0.0, 0.0, width, total_h, 8.0, t.card, Some(t.border), 1.0);
        svg.place(pad, pad, &inner.finish());
        total_h
    }
}

pub(super) struct Svg {
    buf: String,
}

impl Svg {
    pub(super) fn new() -> Self {
        Self {
            buf: String::with_capacity(512),
        }
    }

    pub(super) fn finish(self) -> String {
        self.buf
    }

    pub(super) fn raw(&mut self, s: &str) {
        self.buf.push_str(s);
    }

    pub(super) fn place(&mut self, x: f32, y: f32, fragment: &str) {
        if fragment.is_empty() {
            return;
        }
        if x.abs() < 0.01 && y.abs() < 0.01 {
            self.buf.push_str(fragment);
        } else {
            let _ = write!(
                self.buf,
                r#"<g transform="translate({x:.1},{y:.1})">{fragment}</g>"#
            );
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn rect(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        rx: f32,
        fill: &str,
        stroke: Option<&str>,
        stroke_w: f32,
    ) {
        if w <= 0.0 || h <= 0.0 {
            return;
        }
        let _ = write!(
            self.buf,
            r#"<rect x="{x:.1}" y="{y:.1}" width="{w:.1}" height="{h:.1}""#
        );
        if rx > 0.0 {
            let _ = write!(self.buf, r#" rx="{rx:.1}""#);
        }
        let _ = write!(self.buf, r#" fill="{fill}""#);
        if let Some(s) = stroke {
            let _ = write!(self.buf, r#" stroke="{s}" stroke-width="{stroke_w:.1}""#);
        }
        self.buf.push_str("/>");
    }

    pub(super) fn line(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, stroke: &str, width: f32) {
        let _ = write!(
            self.buf,
            r#"<line x1="{x1:.1}" y1="{y1:.1}" x2="{x2:.1}" y2="{y2:.1}" stroke="{stroke}" stroke-width="{width:.1}"/>"#
        );
    }

    pub(super) fn dashed_line(
        &mut self,
        x1: f32,
        y1: f32,
        x2: f32,
        y2: f32,
        stroke: &str,
        width: f32,
    ) {
        let _ = write!(
            self.buf,
            r#"<line x1="{x1:.1}" y1="{y1:.1}" x2="{x2:.1}" y2="{y2:.1}" stroke="{stroke}" stroke-width="{width:.1}" stroke-dasharray="3,3"/>"#
        );
    }

    pub(super) fn circle(
        &mut self,
        cx: f32,
        cy: f32,
        r: f32,
        fill: &str,
        stroke: Option<&str>,
        stroke_w: f32,
    ) {
        let _ = write!(
            self.buf,
            r#"<circle cx="{cx:.1}" cy="{cy:.1}" r="{r:.1}" fill="{fill}""#
        );
        if let Some(s) = stroke {
            let _ = write!(self.buf, r#" stroke="{s}" stroke-width="{stroke_w:.1}""#);
        }
        self.buf.push_str("/>");
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn text(
        &mut self,
        x: f32,
        y: f32,
        text: &str,
        size: f32,
        bold: bool,
        fill: &str,
        anchor: &str,
    ) {
        if text.is_empty() {
            return;
        }
        let weight = if bold { "600" } else { "400" };
        let _ = write!(
            self.buf,
            r#"<text x="{x:.1}" y="{y:.1}" font-family="sans-serif" font-size="{size:.1}" font-weight="{weight}" fill="{fill}" text-anchor="{anchor}">{}</text>"#,
            esc_xml(text)
        );
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn mono_text(&mut self, x: f32, y: f32, text: &str, size: f32, fill: &str) {
        if text.is_empty() {
            return;
        }
        let _ = write!(
            self.buf,
            r#"<text x="{x:.1}" y="{y:.1}" font-family="monospace" font-size="{size:.1}" fill="{fill}">{}</text>"#,
            esc_xml(text)
        );
    }
}

pub(super) fn esc_xml(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            c if c.is_control() && c != '\t' => {}
            c => out.push(c),
        }
    }
    out
}

/// Estimate rendered width of `s` at `font_size`, balancing Latin and CJK metrics.
pub(super) fn measure_text(s: &str, font_size: f32, bold: bool) -> f32 {
    let scale = if bold { 1.05 } else { 1.0 };
    let mut units = 0.0f32;
    for ch in s.chars() {
        units += char_width_unit(ch);
    }
    units * font_size * scale
}

pub(super) fn char_width_unit(ch: char) -> f32 {
    match ch {
        ' ' => 0.30,
        'i' | 'l' | 'I' | '!' | '|' | '.' | ',' | ':' | ';' | '\'' | '`' => 0.32,
        'f' | 'j' | 'r' | 't' | '(' | ')' | '[' | ']' | '{' | '}' | '-' | '/' => 0.40,
        'm' | 'w' | 'M' | 'W' | '@' | '%' => 0.84,
        'A'..='Z' => 0.68,
        '0'..='9' => 0.58,
        c if c.is_ascii() => 0.55,
        // CJK / full-width glyphs
        c if is_wide(c) => 1.02,
        _ => 0.65,
    }
}

fn is_wide(c: char) -> bool {
    let u = c as u32;
    matches!(
        u,
        0x1100..=0x115F
            | 0x2E80..=0xA4CF
            | 0xAC00..=0xD7A3
            | 0xF900..=0xFAFF
            | 0xFE10..=0xFE6F
            | 0xFF00..=0xFF60
            | 0x20000..=0x2FA1F
    )
}

pub(super) fn truncate_text(s: &str, font_size: f32, bold: bool, max_width: f32) -> String {
    if max_width <= font_size * 0.6 {
        return String::new();
    }
    if measure_text(s, font_size, bold) <= max_width {
        return s.to_owned();
    }
    let ellipsis_w = measure_text("…", font_size, bold);
    let budget = (max_width - ellipsis_w).max(0.0);
    let scale = if bold { 1.05 } else { 1.0 };
    let mut acc = 0.0;
    let mut end = 0;
    for (idx, ch) in s.char_indices() {
        let w = char_width_unit(ch) * font_size * scale;
        if acc + w > budget {
            break;
        }
        acc += w;
        end = idx + ch.len_utf8();
    }
    format!("{}…", s[..end].trim_end())
}

pub(super) fn wrap_text(s: &str, font_size: f32, bold: bool, max_width: f32) -> Vec<String> {
    let max_width = max_width.max(font_size * 2.0);
    let scale = if bold { 1.05 } else { 1.0 };
    let mut lines = Vec::new();
    for raw_line in s.split('\n') {
        if raw_line.is_empty() {
            lines.push(String::new());
            continue;
        }
        let mut current = String::new();
        let mut cur_w = 0.0;
        let mut last_break: Option<(usize, usize)> = None; // (byte_idx_in_current, next_start)
        let mut i = 0;
        let chars: Vec<(usize, char)> = raw_line.char_indices().collect();
        while i < chars.len() {
            let (_, ch) = chars[i];
            let cw = char_width_unit(ch) * font_size * scale;
            if cur_w + cw > max_width && !current.is_empty() {
                if let Some((cut, next_i)) = last_break.take() {
                    lines.push(current[..cut].trim_end().to_owned());
                    current.clear();
                    cur_w = 0.0;
                    i = next_i;
                    while i < chars.len() && chars[i].1 == ' ' {
                        i += 1;
                    }
                    continue;
                }
                lines.push(current.trim_end().to_owned());
                current.clear();
                cur_w = 0.0;
                if ch == ' ' {
                    i += 1;
                    continue;
                }
            }
            current.push(ch);
            cur_w += cw;
            if ch == ' ' || is_wide(ch) {
                last_break = Some((current.len(), i + 1));
            }
            i += 1;
        }
        lines.push(current.trim_end().to_owned());
    }
    if lines.is_empty() {
        lines.push(String::new());
    }
    lines
}
