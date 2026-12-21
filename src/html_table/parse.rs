//! Forgiving, zero-unsafe HTML5 table parser supporting merged cells,
//! sections, inline formatting, HTML entities, and source byte offsets.
use super::{
    CellRun, HtmlCell, HtmlTable, MAX_BYTES, MAX_COLS, MAX_GRID_CELLS, MAX_ROWS, RowSection,
    RunStyle, VAlign,
};
use anyhow::{Result, bail, ensure};
use md2star_rs::ast::Align;

/// Fast structural check for whether an HTML block represents a `<table>`.
pub fn is_table_html(s: &str) -> bool {
    let trimmed = s.trim();
    if trimmed.len() < 15 || !trimmed.starts_with('<') {
        return false;
    }
    let Some(rest) = strip_ascii_ci(trimmed, "<table") else {
        return false;
    };
    matches!(
        rest.as_bytes().first(),
        Some(b'>' | b' ' | b'\t' | b'\r' | b'\n' | b'/')
    )
}

fn strip_ascii_ci<'a>(s: &'a str, prefix: &str) -> Option<&'a str> {
    let head = s.get(..prefix.len())?;
    head.eq_ignore_ascii_case(prefix)
        .then_some(&s[prefix.len()..])
}

#[derive(Debug)]
enum Token<'a> {
    Open {
        name: String,
        attrs: Vec<(String, String)>,
        self_closing: bool,
        end_offset: usize,
    },
    Close {
        name: String,
    },
    Text {
        raw: &'a str,
        start_offset: usize,
    },
}

struct Tokenizer<'a> {
    src: &'a str,
    pos: usize,
}

impl<'a> Tokenizer<'a> {
    fn new(src: &'a str) -> Self {
        Self { src, pos: 0 }
    }

    fn next_token(&mut self) -> Option<Token<'a>> {
        if self.pos >= self.src.len() {
            return None;
        }
        let rest = &self.src[self.pos..];
        if !rest.starts_with('<') {
            let start = self.pos;
            let len = rest.find('<').unwrap_or(rest.len());
            self.pos += len;
            return Some(Token::Text {
                raw: &rest[..len],
                start_offset: start,
            });
        }
        // HTML comment
        if rest.starts_with("<!--") {
            let end = rest.find("-->").map_or(rest.len(), |i| i + 3);
            self.pos += end;
            return self.next_token();
        }
        // Doctype or processing instruction
        if rest.starts_with("<!") || rest.starts_with("<?") {
            let end = rest.find('>').map_or(rest.len(), |i| i + 1);
            self.pos += end;
            return self.next_token();
        }
        // Closing tag
        if let Some(after) = rest.strip_prefix("</") {
            let name_len = after
                .bytes()
                .take_while(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b':'))
                .count();
            if name_len > 0 {
                let name = after[..name_len].to_ascii_lowercase();
                let close = after[name_len..]
                    .find('>')
                    .map_or(rest.len(), |i| 2 + name_len + i + 1);
                self.pos += close;
                return Some(Token::Close { name });
            }
        }
        // Opening tag
        let after_lt = &rest[1..];
        let name_len = after_lt
            .bytes()
            .take_while(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b':'))
            .count();
        if name_len == 0 {
            let start = self.pos;
            self.pos += 1;
            return Some(Token::Text {
                raw: &rest[..1],
                start_offset: start,
            });
        }
        let name = after_lt[..name_len].to_ascii_lowercase();
        let mut i = 1 + name_len;
        let bytes = rest.as_bytes();
        let mut attrs = Vec::new();
        let mut self_closing = false;
        while i < bytes.len() {
            while i < bytes.len() && bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            if i >= bytes.len() {
                break;
            }
            if bytes[i] == b'>' {
                i += 1;
                break;
            }
            if bytes[i] == b'/' {
                self_closing = true;
                i += 1;
                continue;
            }
            let key_start = i;
            while i < bytes.len()
                && !bytes[i].is_ascii_whitespace()
                && !matches!(bytes[i], b'=' | b'>' | b'/')
            {
                i += 1;
            }
            if i == key_start {
                i += 1;
                continue;
            }
            let key = rest[key_start..i].to_ascii_lowercase();
            while i < bytes.len() && bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            let val = if i < bytes.len() && bytes[i] == b'=' {
                i += 1;
                while i < bytes.len() && bytes[i].is_ascii_whitespace() {
                    i += 1;
                }
                if i < bytes.len() && matches!(bytes[i], b'"' | b'\'') {
                    let quote = bytes[i];
                    i += 1;
                    let val_start = i;
                    while i < bytes.len() && bytes[i] != quote {
                        i += 1;
                    }
                    let v = decode_entities(&rest[val_start..i]);
                    if i < bytes.len() {
                        i += 1;
                    }
                    v
                } else {
                    let val_start = i;
                    while i < bytes.len()
                        && !bytes[i].is_ascii_whitespace()
                        && !matches!(bytes[i], b'>' | b'"' | b'\'')
                    {
                        i += 1;
                    }
                    decode_entities(&rest[val_start..i])
                }
            } else {
                String::new()
            };
            attrs.push((key, val));
        }
        self.pos += i;
        Some(Token::Open {
            name,
            attrs,
            self_closing,
            end_offset: self.pos,
        })
    }
}

fn attr<'a>(attrs: &'a [(String, String)], key: &str) -> Option<&'a str> {
    attrs
        .iter()
        .find(|(k, _)| k == key)
        .map(|(_, v)| v.as_str())
}

fn parse_align(attrs: &[(String, String)]) -> Align {
    let from_style = attr(attrs, "style").and_then(|s| {
        s.split(';').rev().find_map(|decl| {
            let (k, v) = decl.split_once(':')?;
            k.trim()
                .eq_ignore_ascii_case("text-align")
                .then(|| v.split('!').next().unwrap_or("").trim())
        })
    });
    let raw = from_style.or_else(|| attr(attrs, "align")).unwrap_or("");
    match raw.to_ascii_lowercase().as_str() {
        "left" | "start" => Align::Left,
        "center" | "middle" => Align::Center,
        "right" | "end" => Align::Right,
        _ => Align::Default,
    }
}

fn parse_valign(attrs: &[(String, String)]) -> Option<VAlign> {
    let from_style = attr(attrs, "style").and_then(|s| {
        s.split(';').rev().find_map(|decl| {
            let (k, v) = decl.split_once(':')?;
            k.trim()
                .eq_ignore_ascii_case("vertical-align")
                .then(|| v.split('!').next().unwrap_or("").trim())
        })
    });
    let raw = from_style.or_else(|| attr(attrs, "valign"))?;
    match raw.to_ascii_lowercase().as_str() {
        "top" | "text-top" => Some(VAlign::Top),
        "middle" | "center" => Some(VAlign::Middle),
        "bottom" | "text-bottom" => Some(VAlign::Bottom),
        _ => None,
    }
}

#[derive(Default)]
struct RawCell {
    header: bool,
    colspan: usize,
    rowspan: usize,
    rowspan_zero: bool,
    align: Align,
    valign: VAlign,
    runs: Vec<CellRun>,
    content_offset: usize,
}

struct RawRow {
    section: RowSection,
    cells: Vec<RawCell>,
}

struct InlineBuilder {
    runs: Vec<CellRun>,
    style_stack: Vec<(String, RunStyle, Option<String>)>,
    current_style: RunStyle,
    current_link: Option<String>,
    skip_depth: usize,
    skip_tag: Option<String>,
    first_text_offset: Option<usize>,
    need_space: bool,
}

impl InlineBuilder {
    fn new() -> Self {
        Self {
            runs: Vec::new(),
            style_stack: Vec::new(),
            current_style: RunStyle::default(),
            current_link: None,
            skip_depth: 0,
            skip_tag: None,
            first_text_offset: None,
            need_space: false,
        }
    }

    fn push_break(&mut self) {
        self.need_space = false;
        if !self.runs.is_empty() && !matches!(self.runs.last(), Some(CellRun::Break)) {
            self.runs.push(CellRun::Break);
        }
    }

    fn push_text(&mut self, raw: &str, offset: usize) {
        if self.skip_depth > 0 {
            return;
        }
        let decoded = decode_entities(raw);
        let preserve = self.current_style.code;
        let text = if preserve {
            decoded
        } else {
            let has_prev_run =
                !self.runs.is_empty() && !matches!(self.runs.last(), Some(CellRun::Break));
            let mut out = String::with_capacity(decoded.len());
            let mut ws = false;
            for ch in decoded.chars() {
                if ch.is_ascii_whitespace() {
                    ws = true;
                } else {
                    let has_prev = !out.is_empty() || has_prev_run;
                    if (ws || (out.is_empty() && self.need_space)) && has_prev {
                        out.push(' ');
                    }
                    ws = false;
                    self.need_space = false;
                    out.push(ch);
                }
            }
            if ws {
                self.need_space = has_prev_run || !out.is_empty();
            }
            out
        };
        if text.is_empty() {
            return;
        }
        if self.first_text_offset.is_none() {
            let trim = raw.len() - raw.trim_start().len();
            self.first_text_offset = Some(offset + trim);
        }
        if let Some(CellRun::Text {
            text: prev,
            style,
            link,
        }) = self.runs.last_mut()
            && *style == self.current_style
            && *link == self.current_link
        {
            prev.push_str(&text);
            return;
        }
        self.runs.push(CellRun::Text {
            text,
            style: self.current_style,
            link: self.current_link.clone(),
        });
    }

    fn open_tag(&mut self, name: &str, attrs: &[(String, String)], self_closing: bool) {
        if self.skip_depth > 0 {
            if !self_closing && self.skip_tag.as_deref() == Some(name) {
                self.skip_depth += 1;
            }
            return;
        }
        if matches!(
            name,
            "script" | "style" | "template" | "noscript" | "iframe"
        ) {
            if !self_closing {
                self.skip_depth = 1;
                self.skip_tag = Some(name.to_owned());
            }
            return;
        }
        match name {
            "br" => self.push_break(),
            "p" | "div" | "li" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "blockquote" => {
                if !self.runs.is_empty() {
                    self.push_break();
                }
                if name == "li" {
                    self.runs.push(CellRun::Text {
                        text: "• ".into(),
                        style: self.current_style,
                        link: None,
                    });
                }
            }
            "hr" => self.push_break(),
            _ if self_closing => {}
            _ => {
                if self.need_space
                    && !self.runs.is_empty()
                    && !matches!(self.runs.last(), Some(CellRun::Break))
                {
                    if let Some(CellRun::Text { text, style, link }) = self.runs.last_mut()
                        && *style == self.current_style
                        && *link == self.current_link
                        && !style.code
                    {
                        text.push(' ');
                    } else {
                        self.runs.push(CellRun::Text {
                            text: " ".into(),
                            style: self.current_style,
                            link: self.current_link.clone(),
                        });
                    }
                    self.need_space = false;
                }
                let mut next = self.current_style;
                let mut next_link = self.current_link.clone();
                match name {
                    "b" | "strong" => next.bold = true,
                    "i" | "em" => next.italic = true,
                    "u" | "ins" => next.underline = true,
                    "del" | "s" | "strike" => next.strike = true,
                    "code" | "kbd" | "tt" | "samp" => next.code = true,
                    "mark" => next.highlight = true,
                    "sup" => next.sup = true,
                    "sub" => next.sub = true,
                    "a" => {
                        if let Some(href) = attr(attrs, "href")
                            && crate::convert::safe_link(href.trim())
                        {
                            next_link = Some(href.trim().to_owned());
                        }
                    }
                    _ => {}
                }
                self.style_stack.push((
                    name.to_owned(),
                    self.current_style,
                    self.current_link.clone(),
                ));
                self.current_style = next;
                self.current_link = next_link;
            }
        }
    }

    fn close_tag(&mut self, name: &str) {
        if self.skip_depth > 0 {
            if self.skip_tag.as_deref() == Some(name) {
                self.skip_depth -= 1;
                if self.skip_depth == 0 {
                    self.skip_tag = None;
                }
            }
            return;
        }
        if matches!(
            name,
            "p" | "div" | "li" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6"
        ) {
            self.push_break();
            return;
        }
        if let Some(pos) = self.style_stack.iter().rposition(|(tag, _, _)| tag == name) {
            let (_, style, link) = self.style_stack[pos].clone();
            self.style_stack.truncate(pos);
            self.current_style = style;
            self.current_link = link;
        }
    }

    fn finish(mut self) -> (Vec<CellRun>, Option<usize>) {
        while matches!(self.runs.last(), Some(CellRun::Break)) {
            self.runs.pop();
        }
        (self.runs, self.first_text_offset)
    }
}

/// Parse an HTML `<table>...</table>` block into a resolved merged-cell grid.
pub fn parse(html: &str) -> Result<HtmlTable> {
    ensure!(html.len() <= MAX_BYTES, "HTML 表格过大，已按源码显示");
    ensure!(is_table_html(html), "不是有效的 HTML 表格");

    let mut tokenizer = Tokenizer::new(html);
    let mut table_depth = 0usize;
    let mut section = RowSection::Body;
    let mut rows: Vec<RawRow> = Vec::new();
    let mut current_row: Option<(RowSection, Align, VAlign, Vec<RawCell>)> = None;
    let mut current_cell: Option<(RawCell, InlineBuilder)> = None;
    let mut caption: Option<(InlineBuilder, usize)> = None;
    let mut finished_caption: Option<(Vec<CellRun>, usize)> = None;
    let mut skip_outer_depth = 0usize;
    let mut skip_outer_tag: Option<String> = None;

    let flush_cell =
        |current_cell: &mut Option<(RawCell, InlineBuilder)>,
         current_row: &mut Option<(RowSection, Align, VAlign, Vec<RawCell>)>| {
            if let Some((mut cell, builder)) = current_cell.take() {
                let (runs, offset) = builder.finish();
                cell.runs = runs;
                if let Some(off) = offset {
                    cell.content_offset = off;
                }
                if let Some((_, _, _, cells)) = current_row {
                    cells.push(cell);
                }
            }
        };

    let flush_row = |current_cell: &mut Option<(RawCell, InlineBuilder)>,
                     current_row: &mut Option<(RowSection, Align, VAlign, Vec<RawCell>)>,
                     rows: &mut Vec<RawRow>| {
        flush_cell(current_cell, current_row);
        if let Some((sec, _, _, cells)) = current_row.take()
            && !cells.is_empty()
        {
            rows.push(RawRow {
                section: sec,
                cells,
            });
        }
    };

    while let Some(tok) = tokenizer.next_token() {
        match tok {
            Token::Open {
                name,
                attrs,
                self_closing,
                end_offset,
            } => {
                if skip_outer_depth > 0 {
                    if !self_closing && skip_outer_tag.as_deref() == Some(name.as_str()) {
                        skip_outer_depth += 1;
                    }
                    continue;
                }
                if name == "table" {
                    table_depth += 1;
                    if table_depth > 1
                        && let Some((_, builder)) = &mut current_cell
                    {
                        builder.push_break();
                    }
                    continue;
                }
                if table_depth == 0 {
                    continue;
                }
                // Nested table inside a cell: treat content as inline text inside outer cell.
                if table_depth > 1 {
                    if let Some((_, builder)) = &mut current_cell {
                        match name.as_str() {
                            "tr" => builder.push_break(),
                            "td" | "th" => {
                                if !builder.runs.is_empty()
                                    && !matches!(builder.runs.last(), Some(CellRun::Break))
                                {
                                    builder.push_text(" ", end_offset);
                                }
                            }
                            _ => builder.open_tag(&name, &attrs, self_closing),
                        }
                    }
                    continue;
                }
                if let Some((builder, _)) = &mut caption {
                    if matches!(
                        name.as_str(),
                        "thead" | "tbody" | "tfoot" | "tr" | "colgroup"
                    ) {
                        let (b, fallback_off) = caption.take().unwrap();
                        let (runs, off) = b.finish();
                        finished_caption = Some((runs, off.unwrap_or(fallback_off)));
                    } else {
                        builder.open_tag(&name, &attrs, self_closing);
                        continue;
                    }
                }
                match name.as_str() {
                    "script" | "style" | "template" | "noscript" if current_cell.is_none() => {
                        if !self_closing {
                            skip_outer_depth = 1;
                            skip_outer_tag = Some(name);
                        }
                    }
                    "caption" if current_cell.is_none() && finished_caption.is_none() => {
                        if !self_closing {
                            caption = Some((InlineBuilder::new(), end_offset));
                        }
                    }
                    "thead" => {
                        flush_row(&mut current_cell, &mut current_row, &mut rows);
                        section = RowSection::Head;
                    }
                    "tbody" => {
                        flush_row(&mut current_cell, &mut current_row, &mut rows);
                        section = RowSection::Body;
                    }
                    "tfoot" => {
                        flush_row(&mut current_cell, &mut current_row, &mut rows);
                        section = RowSection::Foot;
                    }
                    "tr" => {
                        flush_row(&mut current_cell, &mut current_row, &mut rows);
                        ensure!(rows.len() < MAX_ROWS, "HTML 表格行数过多");
                        let row_align = parse_align(&attrs);
                        let row_valign = parse_valign(&attrs).unwrap_or(VAlign::Middle);
                        current_row = Some((section, row_align, row_valign, Vec::new()));
                    }
                    "td" | "th" => {
                        flush_cell(&mut current_cell, &mut current_row);
                        if current_row.is_none() {
                            ensure!(rows.len() < MAX_ROWS, "HTML 表格行数过多");
                            current_row =
                                Some((section, Align::Default, VAlign::Middle, Vec::new()));
                        }
                        let (sec, row_align, row_valign, _) = current_row.as_ref().unwrap();
                        let header = name == "th" || *sec == RowSection::Head;
                        let colspan = attr(&attrs, "colspan")
                            .and_then(|s| s.trim().parse::<usize>().ok())
                            .map_or(1, |n| n.clamp(1, MAX_COLS));
                        let raw_rowspan =
                            attr(&attrs, "rowspan").and_then(|s| s.trim().parse::<usize>().ok());
                        let (rowspan, rowspan_zero) = match raw_rowspan {
                            Some(0) => (1, true),
                            Some(n) => (n.clamp(1, MAX_ROWS), false),
                            None => (1, false),
                        };
                        let align = match parse_align(&attrs) {
                            Align::Default => *row_align,
                            explicit => explicit,
                        };
                        let valign = parse_valign(&attrs).unwrap_or(*row_valign);
                        let cell = RawCell {
                            header,
                            colspan,
                            rowspan,
                            rowspan_zero,
                            align,
                            valign,
                            runs: Vec::new(),
                            content_offset: end_offset,
                        };
                        if self_closing {
                            if let Some((_, _, _, cells)) = &mut current_row {
                                cells.push(cell);
                            }
                        } else {
                            current_cell = Some((cell, InlineBuilder::new()));
                        }
                    }
                    "colgroup" | "col" => {}
                    _ => {
                        if let Some((_, builder)) = &mut current_cell {
                            builder.open_tag(&name, &attrs, self_closing);
                        }
                    }
                }
            }
            Token::Close { name } => {
                if skip_outer_depth > 0 {
                    if skip_outer_tag.as_deref() == Some(name.as_str()) {
                        skip_outer_depth -= 1;
                        if skip_outer_depth == 0 {
                            skip_outer_tag = None;
                        }
                    }
                    continue;
                }
                if name == "table" {
                    if table_depth > 1 {
                        table_depth -= 1;
                        continue;
                    }
                    if table_depth == 1 {
                        flush_row(&mut current_cell, &mut current_row, &mut rows);
                        break;
                    }
                    continue;
                }
                if table_depth == 0 {
                    continue;
                }
                if table_depth > 1 {
                    if let Some((_, builder)) = &mut current_cell {
                        builder.close_tag(&name);
                    }
                    continue;
                }
                if name == "caption" {
                    if let Some((b, fallback_off)) = caption.take() {
                        let (runs, off) = b.finish();
                        finished_caption = Some((runs, off.unwrap_or(fallback_off)));
                    }
                    continue;
                }
                if let Some((builder, _)) = &mut caption {
                    builder.close_tag(&name);
                    continue;
                }
                match name.as_str() {
                    "td" | "th" => flush_cell(&mut current_cell, &mut current_row),
                    "tr" => flush_row(&mut current_cell, &mut current_row, &mut rows),
                    "thead" | "tbody" | "tfoot" => {
                        flush_row(&mut current_cell, &mut current_row, &mut rows);
                        section = RowSection::Body;
                    }
                    _ => {
                        if let Some((_, builder)) = &mut current_cell {
                            builder.close_tag(&name);
                        }
                    }
                }
            }
            Token::Text { raw, start_offset } => {
                if skip_outer_depth > 0 || table_depth == 0 {
                    continue;
                }
                if let Some((builder, _)) = &mut caption {
                    builder.push_text(raw, start_offset);
                } else if let Some((_, builder)) = &mut current_cell {
                    builder.push_text(raw, start_offset);
                }
            }
        }
    }

    flush_row(&mut current_cell, &mut current_row, &mut rows);
    if rows.is_empty() {
        bail!("HTML 表格不包含任何单元格");
    }

    // Order sections: Head -> Body -> Foot, keeping source order within each section.
    let mut ordered = Vec::with_capacity(rows.len());
    for target in [RowSection::Head, RowSection::Body, RowSection::Foot] {
        for r in &mut rows {
            if r.section == target && !r.cells.is_empty() {
                ordered.push(RawRow {
                    section: r.section,
                    cells: std::mem::take(&mut r.cells),
                });
            }
        }
    }

    let total_rows = ordered.len();
    ensure!(total_rows <= MAX_ROWS, "HTML 表格行数过多");

    // Compute section end row for `rowspan="0"` resolution.
    let mut section_end = vec![total_rows; total_rows];
    let mut i = 0;
    while i < total_rows {
        let sec = ordered[i].section;
        let mut j = i + 1;
        while j < total_rows && ordered[j].section == sec {
            j += 1;
        }
        for slot in &mut section_end[i..j] {
            *slot = j;
        }
        i = j;
    }

    let mut occupied: Vec<Vec<bool>> = vec![Vec::new(); total_rows];
    let mut row_sections = Vec::with_capacity(total_rows);
    let mut cells = Vec::new();
    let mut total_cols = 0usize;

    for (r, raw_row) in ordered.into_iter().enumerate() {
        row_sections.push(raw_row.section);
        let mut col = 0usize;
        for raw_cell in raw_row.cells {
            while occupied[r].get(col).copied().unwrap_or(false) {
                col += 1;
                ensure!(col < MAX_COLS, "HTML 表格列数过多");
            }
            let max_colspan = (MAX_COLS - col).max(1);
            let mut colspan = raw_cell.colspan.min(max_colspan);
            // Avoid clobbering an already-occupied slot in the same row.
            for dc in 1..colspan {
                if occupied[r].get(col + dc).copied().unwrap_or(false) {
                    colspan = dc;
                    break;
                }
            }
            let mut rowspan = if raw_cell.rowspan_zero {
                section_end[r].saturating_sub(r).max(1)
            } else {
                raw_cell.rowspan
            };
            rowspan = rowspan.min(total_rows - r).max(1);
            total_cols = total_cols.max(col + colspan);
            ensure!(total_cols <= MAX_COLS, "HTML 表格列数过多");
            ensure!(
                total_rows.saturating_mul(total_cols) <= MAX_GRID_CELLS,
                "HTML 表格单元格过多"
            );
            for occ_row in &mut occupied[r..r + rowspan] {
                if occ_row.len() < col + colspan {
                    occ_row.resize(col + colspan, false);
                }
                for slot in &mut occ_row[col..col + colspan] {
                    *slot = true;
                }
            }
            cells.push(HtmlCell {
                row: r,
                col,
                rowspan,
                colspan,
                header: raw_cell.header,
                align: raw_cell.align,
                valign: raw_cell.valign,
                runs: raw_cell.runs,
                content_offset: raw_cell.content_offset,
            });
            col += colspan;
        }
    }

    ensure!(total_cols > 0, "HTML 表格列数为零");
    let (caption_runs, caption_offset) = match finished_caption {
        Some((runs, off)) if !runs.is_empty() => (Some(runs), Some(off)),
        _ => (None, None),
    };

    Ok(HtmlTable {
        caption: caption_runs,
        caption_offset,
        row_sections,
        cells,
        rows: total_rows,
        cols: total_cols,
    })
}

pub(crate) fn decode_entities(input: &str) -> String {
    if !input.contains('&') {
        return input.to_owned();
    }
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        let after = &rest[amp + 1..];
        let Some(semi) = after.find(';') else {
            out.push_str(&rest[amp..]);
            return out;
        };
        if semi == 0 || semi > 16 {
            out.push('&');
            rest = after;
            continue;
        }
        let entity = &after[..semi];
        if let Some(ch) = decode_one(entity) {
            out.push(ch);
            rest = &after[semi + 1..];
        } else {
            out.push('&');
            rest = after;
        }
    }
    out.push_str(rest);
    out
}

fn decode_one(entity: &str) -> Option<char> {
    if let Some(hex) = entity
        .strip_prefix("#x")
        .or_else(|| entity.strip_prefix("#X"))
    {
        return u32::from_str_radix(hex, 16).ok().and_then(char::from_u32);
    }
    if let Some(dec) = entity.strip_prefix('#') {
        return dec.parse::<u32>().ok().and_then(char::from_u32);
    }
    Some(match entity {
        "amp" => '&',
        "lt" => '<',
        "gt" => '>',
        "quot" => '"',
        "apos" => '\'',
        "nbsp" => '\u{00A0}',
        "ndash" => '–',
        "mdash" => '—',
        "hellip" => '…',
        "copy" => '©',
        "reg" => '®',
        "trade" => '™',
        "times" => '×',
        "divide" => '÷',
        "plusmn" => '±',
        "deg" => '°',
        "le" => '≤',
        "ge" => '≥',
        "ne" => '≠',
        "approx" => '≈',
        "larr" => '←',
        "rarr" => '→',
        "uarr" => '↑',
        "darr" => '↓',
        "middot" => '·',
        "bull" => '•',
        "lsquo" => '‘',
        "rsquo" => '’',
        "ldquo" => '“',
        "rdquo" => '”',
        "euro" => '€',
        "yen" => '¥',
        "pound" => '£',
        _ => return None,
    })
}
