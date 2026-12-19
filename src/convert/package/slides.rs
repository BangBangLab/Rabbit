//! Follow presentation relationships instead of guessing slide numbers.
//! Import only visible slide content. Notes, masters, macros and external
//! image targets are never opened as document resources.
use super::*;

fn relation<'a>(n: Node<'a, '_>) -> Option<&'a str> {
    n.attributes()
        .find(|a| a.name() == "id" && a.namespace().is_some_and(|s| s.ends_with("/relationships")))
        .map(|a| a.value())
}
#[derive(Default)]
struct Relations {
    targets: HashMap<String, String>,
    links: HashMap<String, String>,
}
fn relations(package: &mut Package<'_>, file: &str) -> Result<Relations> {
    let mut links = Relations::default();
    let (folder, name) = file.rsplit_once('/').context("演示文稿路径无效。")?;
    let rels = format!("{folder}/_rels/{name}.rels");
    if !package.zip.has(&rels) {
        return Ok(links);
    }
    let raw = package.zip.text(&rels)?;
    let doc = xml(&raw)?;
    for el in doc.descendants().filter(|n| is(*n, "Relationship")) {
        let Some((id, target)) = attr(el, "Id").zip(attr(el, "Target")) else {
            continue;
        };
        if attr(el, "TargetMode").is_some_and(|s| s.eq_ignore_ascii_case("External")) {
            if super::super::safe_link(target) {
                links.links.insert(id.into(), target.into());
            }
        } else if let Some(file) = path(file, target) {
            links.targets.insert(id.into(), file);
        }
    }
    Ok(links)
}

fn on(node: Node<'_, '_>, key: &str) -> bool {
    matches!(attr(node, key), Some("1" | "true" | "on"))
}
fn inline(p: Node<'_, '_>, rels: &Relations) -> String {
    let mut value = String::new();
    for part in p.children().filter(|c| c.is_element()) {
        match part.tag_name().name() {
            "br" => value.push_str("  \n"),
            "r" | "fld" => {
                let mut run = String::new();
                for t in part.children().filter(|n| is(*n, "t")) {
                    run.push_str(&literal(t.text().unwrap_or("")));
                }
                if let Some(fmt) = part.children().find(|x| is(*x, "rPr")) {
                    let mark = match (on(fmt, "b"), on(fmt, "i")) {
                        (true, true) => "***",
                        (true, false) => "**",
                        (false, true) => "*",
                        _ => "",
                    };
                    run = styled(&run, mark);
                    if matches!(attr(fmt, "strike"), Some("sngStrike" | "dblStrike")) {
                        run = styled(&run, "~~");
                    }
                    if let Some(url) = fmt
                        .children()
                        .find(|x| is(*x, "hlinkClick"))
                        .and_then(relation)
                        .and_then(|id| rels.links.get(id))
                    {
                        run = link(&run, url);
                    }
                }
                value.push_str(&run);
            }
            "m" | "oMath" | "oMathPara" => value.push_str(&literal(&text(part))),
            _ => {}
        }
    }
    value.trim().to_owned()
}
fn paragraphs(shape: Node<'_, '_>, rels: &Relations) -> Result<String> {
    let mut out = String::new();
    let mut counters = [0u32; 9];
    // Presentation levels are relative to the slide master. Markdown needs
    // a real parent for every indent, even if the slide starts at level 2.
    let mut levels = Vec::new();
    for p in shape.descendants().filter(|n| is(*n, "p")) {
        let value = inline(p, rels);
        if value.is_empty() {
            continue;
        }
        let prop = p.children().find(|n| is(*n, "pPr"));
        let level = prop
            .and_then(|n| attr(n, "lvl"))
            .and_then(|s| s.parse::<usize>().ok())
            .unwrap_or(0)
            .min(8);
        let ordered = prop.and_then(|n| n.children().find(|e| is(*e, "buAutoNum")));
        let bullet = prop.is_some_and(|n| n.children().any(|e| is(e, "buChar") || is(e, "buBlip")))
            || level > 0 && !prop.is_some_and(|n| n.children().any(|e| is(e, "buNone")));
        if ordered.is_some() || bullet {
            if levels.is_empty() && !out.is_empty() {
                out.push('\n');
            }
            while levels.last().is_some_and(|x| *x >= level) {
                levels.pop();
            }
            out.push_str(&"    ".repeat(levels.len()));
            levels.push(level);
            if let Some(fmt) = ordered {
                let start = attr(fmt, "startAt").and_then(|s| s.parse::<u32>().ok());
                counters[level] = start.unwrap_or(counters[level].saturating_add(1));
                write!(out, "{}. ", counters[level])?;
            } else {
                out.push_str("- ");
            }
            counters[level + 1..].fill(0);
        } else {
            counters.fill(0);
            levels.clear();
            if !out.is_empty() {
                out.push('\n');
            }
        }
        writeln!(out, "{value}")?;
        ensure!(out.len() <= 16 * 1024 * 1024, "文本框内容过长");
    }
    Ok(out.trim_end().to_owned())
}
fn chart(package: &mut Package<'_>, file: &str) -> Result<String> {
    let raw = package.zip.text(file)?;
    let doc = xml(&raw)?;
    let mut rows = vec![vec!["类别".into()]];
    let mut width = 1usize;
    for series in doc.descendants().filter(|n| is(*n, "ser")).take(128) {
        let label = series
            .children()
            .find(|n| is(*n, "tx"))
            .and_then(|n| n.descendants().find(|x| is(*x, "v") || is(*x, "t")))
            .and_then(|n| n.text());
        let title = label
            .map(literal)
            .unwrap_or_else(|| format!("系列 {width}"));
        rows[0].push(title);
        width += 1;
        for values in series
            .children()
            .filter(|n| matches!(n.tag_name().name(), "cat" | "val" | "xVal" | "yVal"))
        {
            let column = if matches!(values.tag_name().name(), "cat" | "xVal") {
                0
            } else {
                width - 1
            };
            for pt in values.descendants().filter(|n| is(*n, "pt")) {
                let Some(idx) = attr(pt, "idx").and_then(|s| s.parse::<usize>().ok()) else {
                    continue;
                };
                ensure!(
                    idx < 100_000 && (idx + 2) * width < 1_000_000,
                    "图表数据量过大"
                );
                if rows.len() <= idx + 1 {
                    rows.resize(idx + 2, Vec::new());
                }
                let row = &mut rows[idx + 1];
                row.resize(width, String::new());
                row[column] = literal(
                    pt.children()
                        .find(|n| is(*n, "v"))
                        .and_then(|n| n.text())
                        .unwrap_or_default(),
                );
            }
        }
    }
    if rows.len() < 2 {
        return Ok(String::new());
    }
    table(rows)
}

fn slide(
    package: &mut Package<'_>,
    doc: &Document<'_>,
    rels: &Relations,
    index: usize,
) -> Result<String> {
    let mut title = String::new();
    let mut body = String::new();
    let tree = doc
        .descendants()
        .find(|n| is(*n, "spTree"))
        .context("幻灯片缺少对象列表")?;
    for shape in tree.descendants().filter(|n| {
        n.is_element() && matches!(n.tag_name().name(), "sp" | "pic" | "graphicFrame" | "cxnSp")
    }) {
        if shape.ancestors().take_while(|p| *p != tree).any(|p| {
            p.children()
                .filter(|c| c.is_element() && c.tag_name().name().starts_with("nv"))
                .any(|props| props.children().any(|n| is(n, "cNvPr") && on(n, "hidden")))
        }) {
            continue;
        }
        let value = match shape.tag_name().name() {
            "sp" | "cxnSp" => {
                let role = shape
                    .descendants()
                    .find(|n| is(*n, "ph"))
                    .and_then(|n| attr(n, "type"));
                if matches!(role, Some("dt" | "ftr" | "hdr" | "sldNum")) {
                    continue;
                }
                let value = paragraphs(shape, rels)?;
                if value.is_empty() {
                    continue;
                }
                if matches!(role, Some("title" | "ctrTitle")) && title.is_empty() {
                    title = value.replace('\n', " ");
                    continue;
                } else if role == Some("subTitle") {
                    format!("*{value}*")
                } else {
                    value
                }
            }
            "pic" => {
                let file = shape
                    .descendants()
                    .find_map(|n| {
                        if is(n, "blip") {
                            attr(n, "embed")
                        } else {
                            None
                        }
                    })
                    .and_then(|id| rels.targets.get(id));
                let alt = shape
                    .descendants()
                    .find(|n| is(*n, "cNvPr"))
                    .and_then(|n| attr(n, "descr").or_else(|| attr(n, "name")))
                    .unwrap_or("配图");
                package.image(file.map(String::as_str), alt)
            }
            _ => {
                if let Some(tbl) = shape.descendants().find(|n| is(*n, "tbl")) {
                    let mut rows = vec![];
                    for row in tbl.children().filter(|n| is(*n, "tr")) {
                        let values = row
                            .children()
                            .filter(|c| is(*c, "tc"))
                            .map(|c| paragraphs(c, rels))
                            .collect::<Result<Vec<_>>>()?;
                        rows.push(values);
                    }
                    table(rows)?
                } else if let Some(chart_file) = shape
                    .descendants()
                    .find(|n| is(*n, "chart"))
                    .and_then(relation)
                    .and_then(|id| rels.targets.get(id))
                {
                    match chart(package, chart_file) {
                        Ok(value) if !value.is_empty() => value,
                        _ => {
                            if package.notes.len() < 16 {
                                package
                                    .notes
                                    .push(format!("第 {index} 页有图表缺少可读的缓存数据。"));
                            }
                            "［图表请见原文］".into()
                        }
                    }
                } else {
                    paragraphs(shape, rels)?
                }
            }
        };
        if !value.is_empty() {
            writeln!(body, "{}\n", value.trim_end())?;
        }
        ensure!(body.len() <= 32 * 1024 * 1024, "单页内容过大。");
    }
    if title.is_empty() {
        title = format!("第 {index} 页");
    }
    Ok(format!("# {title}\n\n{body}"))
}
pub(super) fn read(package: &mut Package<'_>) -> Result<String> {
    let manifest = "ppt/presentation.xml";
    let relations_index = relations(package, manifest)?;
    let raw = package.zip.text(manifest)?;
    let doc = xml(&raw)?;
    let mut out = String::new();
    let mut count = 0;
    let mut hidden = 0;
    for (index, n) in doc.descendants().filter(|n| is(*n, "sldId")).enumerate() {
        ensure!(index < 10_000, "幻灯片页数过多。");
        let Some(file) = relation(n).and_then(|id| relations_index.targets.get(id)) else {
            continue;
        };
        let raw = package.zip.text(file)?;
        let page = xml(&raw)?;
        if matches!(
            attr(page.root_element(), "show"),
            Some("0" | "false" | "off")
        ) {
            hidden += 1;
            continue;
        }
        let rels = relations(package, file)?;
        out.push_str(&slide(package, &page, &rels, index + 1)?);
        count += 1;
        ensure!(out.len() <= 96 * 1024 * 1024, "演示文稿过大，请拆分。");
    }
    ensure!(count > 0, "没有可导入的幻灯片。");
    let mut note = format!("已导入 {count} 页幻灯片，未读取演讲者备注或执行宏。");
    if hidden > 0 {
        write!(note, "另有 {hidden} 页已隐藏。")?;
    }
    package.notes.push(note);
    out.truncate(out.trim_end().len());
    out.push('\n');
    Ok(out)
}
