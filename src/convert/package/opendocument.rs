//! OpenDocument text and presentations. Read the document body and styles,
//! never scripts, macros, review comments or deleted change records.
use super::*;

#[derive(Default)]
struct Styles {
    names: HashMap<String, String>,
    numbered: HashMap<String, Vec<usize>>,
}
impl Styles {
    fn collect(&mut self, doc: &Document<'_>) {
        for n in doc.descendants().filter(|n| n.is_element()) {
            let Some(name) = attr(n, "name") else {
                continue;
            };
            if is(n, "list-style") {
                let levels = n
                    .children()
                    .filter(|x| is(*x, "list-level-style-number"))
                    .filter_map(|x| attr(x, "level")?.parse().ok())
                    .collect();
                self.numbered.insert(name.into(), levels);
            } else if is(n, "style") {
                let mut markers = String::new();
                if let Some(parent) = attr(n, "parent-style-name") {
                    if let Some(ancestor) = self.names.get(parent) {
                        markers = ancestor.to_string();
                    } else if let Some(level) = heading(parent) {
                        markers = "#".repeat(level)
                    }
                }
                let mut add = |s: &str| {
                    let present = match s {
                        "*" => markers.matches('*').count() % 2 == 1,
                        "~" => markers.matches('~').count() % 2 == 1,
                        _ => markers.contains(s),
                    };
                    if !present {
                        markers.push_str(s)
                    }
                };
                for p in n.children().filter(|n| is(*n, "text-properties")) {
                    if attr(p, "font-weight") == Some("bold") {
                        add("**");
                    }
                    if attr(p, "font-style") == Some("italic") {
                        add("*");
                    }
                    if attr(p, "text-line-through-style").is_some_and(|s| s != "none") {
                        add("~~");
                    }
                    if let Some(s) = attr(p, "text-position") {
                        if s.starts_with("super") {
                            add("^")
                        } else if s.starts_with("sub") {
                            add("~")
                        }
                    }
                }
                if let Some(level) = heading(name) {
                    markers = "#".repeat(level)
                }
                if name == "Strong_20_Emphasis" {
                    markers = "**".into();
                }
                if name == "Emphasis" {
                    markers = "*".into();
                }
                if name == "Source_20_Text" {
                    markers = "`".into();
                }
                if !markers.is_empty() && markers.len() <= 8 {
                    self.names.insert(name.to_owned(), markers);
                }
            }
        }
    }
}
fn heading(name: &str) -> Option<usize> {
    let value = name
        .strip_prefix("Heading_20_")
        .or_else(|| name.strip_prefix("Heading "))?;
    Some(value.parse::<usize>().ok()?.clamp(1, 6))
}
struct Reader<'a, 'b> {
    package: &'a mut Package<'b>,
    styles: Styles,
    notes: Vec<String>,
    slide: bool,
    remaining: usize,
}
impl Reader<'_, '_> {
    fn media(&mut self, x: Node<'_, '_>) -> String {
        if is(x, "image") {
            let alt = x.parent().and_then(|p| attr(p, "name")).unwrap_or("配图");
            if let Some(binary) = x.children().find(|n| is(*n, "binary-data")) {
                let uri = format!(
                    "data:image/png;base64,{}",
                    text(binary).split_whitespace().collect::<String>()
                );
                return self.package.data_image(&uri, alt);
            }
            let image = attr(x, "href").and_then(|s| path("content.xml", s));
            return self.package.image(image.as_deref(), alt);
        }
        if let Some(file) = attr(x, "href").and_then(|s| path("content.xml", s))
            && let Ok(raw) = self.package.zip.text(&format!("{file}/content.xml"))
            && raw.contains("math")
            && let Ok(md) = super::super::html::read(
                raw.replace("<math:", "<")
                    .replace("</math:", "</")
                    .as_bytes(),
            )
        {
            return md.trim().to_owned();
        }
        String::new()
    }
    fn inline(&mut self, n: Node<'_, '_>, depth: usize) -> Result<String> {
        ensure!(depth < 64, "段落嵌套过深。");
        let mut out = String::new();
        for x in n.children() {
            if x.is_text() {
                let s = x.text().unwrap_or("");
                if !s.contains('\n') || !s.trim().is_empty() {
                    out.push_str(&literal(s));
                }
                continue;
            }
            if !x.is_element() {
                continue;
            }
            match x.tag_name().name() {
                "s" => out.push_str(
                    &" ".repeat(
                        attr(x, "c")
                            .and_then(|n| n.parse().ok())
                            .unwrap_or(1usize)
                            .min(1024),
                    ),
                ),
                "tab" => out.push_str("    "),
                "line-break" => out.push_str("  \n"),
                "a" => out.push_str(&link(
                    &self.inline(x, depth + 1)?,
                    attr(x, "href").unwrap_or(""),
                )),
                "span" => {
                    let value = self.inline(x, depth + 1)?;
                    let style = attr(x, "style-name")
                        .and_then(|n| self.styles.names.get(n))
                        .map_or("", String::as_str);
                    out.push_str(&styled(&value, style));
                }
                "image" | "object" => out.push_str(&self.media(x)),
                "note" => {
                    if let Some(body) = x.children().find(|n| is(*n, "note-body")) {
                        let content = self.blocks(body, depth + 1)?;
                        self.notes.push(content.trim().to_string());
                        write!(out, "[^{}]", self.notes.len())?;
                    }
                }
                "annotation" | "annotation-end" | "script" | "tracked-changes" | "deletion"
                | "binary-data" | "title" | "desc" => {}
                _ => out.push_str(&self.inline(x, depth + 1)?),
            }
            ensure!(out.len() <= 32 * 1024 * 1024, "段落内容过大。");
        }
        Ok(out)
    }
    fn list(
        &mut self,
        n: Node<'_, '_>,
        level: usize,
        inherited: &str,
        depth: usize,
    ) -> Result<String> {
        ensure!(depth < 64 && level <= 32, "列表嵌套过深。");
        let name = attr(n, "style-name").unwrap_or(inherited);
        let numbered = self
            .styles
            .numbered
            .get(name)
            .is_some_and(|levels| levels.contains(&level));
        let mut out = String::new();
        let mut counter = 1u64;
        for item in n.children().filter(|x| is(*x, "list-item")) {
            counter = attr(item, "start-value")
                .and_then(|s| s.parse().ok())
                .unwrap_or(counter);
            let mark = if numbered {
                format!("{counter}. ")
            } else {
                "- ".into()
            };
            let mut first = true;
            for block in item.children().filter(|n| n.is_element()) {
                let value = if is(block, "list") {
                    self.list(block, level + 1, name, depth + 1)?
                } else {
                    self.inline(block, depth + 1)?
                };
                for line in value.trim_end().lines() {
                    if first {
                        out.push_str(&mark);
                        first = false
                    } else {
                        out.push_str(&" ".repeat(mark.len()));
                    }
                    writeln!(out, "{line}")?;
                }
            }
            counter = counter.saturating_add(1);
        }
        Ok(out)
    }
    fn table(&mut self, n: Node<'_, '_>, depth: usize) -> Result<String> {
        let mut rows = vec![];
        let mut remaining = 2_000_000usize;
        let mut bytes = 0usize;
        for r in n.descendants().filter(|row| {
            is(*row, "table-row") && row.ancestors().find(|a| is(*a, "table")) == Some(n)
        }) {
            let mut row = vec![];
            let mut size = 0usize;
            for cell in r
                .children()
                .filter(|x| is(*x, "table-cell") || is(*x, "covered-table-cell"))
            {
                let count = attr(cell, "number-columns-repeated")
                    .and_then(|n| n.parse().ok())
                    .unwrap_or(1usize);
                let value = self.blocks(cell, depth + 1)?.trim().to_string();
                if count > 1024 && value.is_empty() {
                    continue;
                }
                ensure!(
                    count <= 1024 && row.len() + count <= 1024,
                    "单元格重复次数过多。"
                );
                size = size.saturating_add(value.len().saturating_mul(count));
                ensure!(size <= 16 * 1024 * 1024, "表格行过大");
                row.resize(row.len() + count, value);
            }
            let count = attr(r, "number-rows-repeated")
                .and_then(|n| n.parse().ok())
                .unwrap_or(1usize);
            if count > 1000 && size == 0 {
                continue;
            }
            let cells = count.saturating_mul(row.len().max(1));
            bytes = bytes.saturating_add(count.saturating_mul(size));
            ensure!(
                cells <= remaining && bytes <= 64 * 1024 * 1024,
                "重复表格过大。"
            );
            remaining -= cells;
            rows.resize(rows.len() + count, row);
        }
        table(rows)
    }
    fn blocks(&mut self, n: Node<'_, '_>, depth: usize) -> Result<String> {
        ensure!(depth < 64, "OpenDocument 嵌套过深。");
        let mut out = String::new();
        for block in n.children().filter(|n| n.is_element()) {
            let value = match block.tag_name().name() {
                "h" | "p" => {
                    let mut s = self.inline(block, depth + 1)?;
                    let name = attr(block, "style-name").unwrap_or("");
                    let style = self.styles.names.get(name).map_or("", String::as_str);
                    let level = attr(block, "outline-level")
                        .and_then(|s| s.parse::<usize>().ok())
                        .or_else(|| heading(name))
                        .or_else(|| style.starts_with('#').then_some(style.len()))
                        .or_else(|| is(block, "h").then_some(1));
                    if let Some(level) = level
                        && !s.trim().is_empty()
                    {
                        s = format!("{} {}", "#".repeat(level.clamp(1, 6)), s.trim());
                    } else if !style.starts_with('#') {
                        s = styled(&s, style);
                    }
                    s
                }
                "list" => self.list(block, 1, "", depth + 1)?,
                "table" => self.table(block, depth + 1)?,
                "image" | "object" => self.media(block),
                "frame" | "section" | "text-box" | "g" | "custom-shape" | "table-of-content"
                | "index-body" => {
                    if self.slide && attr(block, "class") == Some("title") {
                        continue;
                    }
                    self.blocks(block, depth + 1)?
                }
                _ => continue,
            };
            if !value.trim().is_empty() {
                ensure!(value.len() <= self.remaining, "文档展开后过大。");
                if depth == 0 {
                    self.remaining -= value.len();
                }
                writeln!(out, "{}\n", value.trim())?;
            }
            ensure!(out.len() <= 96 * 1024 * 1024, "文档展开后过大。");
        }
        Ok(out)
    }
}

pub(super) fn read(package: &mut Package<'_>, slide: bool) -> Result<String> {
    let mut styles = Styles::default();
    if package.zip.has("styles.xml") {
        let raw = package.zip.text("styles.xml")?;
        if let Ok(doc) = xml(&raw) {
            styles.collect(&doc);
        }
    }
    let raw = package.zip.text("content.xml")?;
    let doc = xml(&raw)?;
    styles.collect(&doc);
    let mut reader = Reader {
        package,
        styles,
        notes: vec![],
        slide,
        remaining: 96 * 1024 * 1024,
    };
    let body = doc
        .descendants()
        .find(|n| is(*n, "body"))
        .context("没有找到 OpenDocument 正文")?;
    let mut out = String::new();
    if slide {
        let mut index = 0;
        for page in body.descendants().filter(|n| {
            is(*n, "page")
                && attr(*n, "visibility") != Some("hidden")
                && !n.ancestors().any(|p| is(p, "notes"))
        }) {
            index += 1;
            let title = page
                .descendants()
                .find(|n| {
                    is(*n, "frame")
                        && attr(*n, "class") == Some("title")
                        && !n.ancestors().any(|p| is(p, "notes"))
                })
                .map(text)
                .unwrap_or_default();
            let title = if title.trim().is_empty() {
                format!("第 {index} 页")
            } else {
                literal(title.trim())
            };
            writeln!(out, "# {title}\n")?;
            out.push_str(&reader.blocks(page, 0)?);
            ensure!(out.len() <= 96 * 1024 * 1024, "演示文稿过大。");
        }
        reader.package.notes.push(format!(
            "已导入 {index} 页可见幻灯片，已忽略动画和演讲者备注。"
        ));
    } else {
        let document = body
            .children()
            .find(|n| is(*n, "text"))
            .context("未找到文档正文")?;
        out = reader.blocks(document, 0)?;
    }
    for (i, content) in reader.notes.iter().enumerate() {
        writeln!(out, "[^{}]: {}", i + 1, content.replace('\n', "\n    "))?;
    }
    out.truncate(out.trim_end().len());
    out.push('\n');
    Ok(out)
}
