//! Keep graphic and accessibility events in the same order as glyph events.
//! pdf-extract exposes paths and glyphs, but no callbacks for BDC/EMC or
//! image XObjects. In the private in-memory extraction copy, send these as
//! zero-area rectangles. No content is written back to the input document.
use super::pictures;
use anyhow::{Result, ensure};
use lopdf::{
    Dictionary, Document, Object, ObjectId, Stream,
    content::{Content, Operation},
};
use std::collections::HashMap;

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Role {
    #[default]
    Plain,
    Heading(u8),
    Link(usize),
    Markup,
    Bold,
    Italic,
    Sup,
    Sub,
    Highlight,
    Strike,
    Underline,
    Equation,
    Code,
    Reference,
    Quote,
    Skip,
}
#[derive(Default, Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Hint {
    #[default]
    Body,
    Bold,
    Italic,
    Code,
    Math,
    Roman,
    TexBody,
}
fn hint(doc: &Document, fonts: &Dictionary, name: &[u8]) -> Option<Hint> {
    let font = dict(doc, fonts, name)?;
    let name = std::str::from_utf8(font.get(b"BaseFont").ok()?.as_name().ok()?).ok()?;
    let name = name.rsplit('+').next()?.to_ascii_lowercase();
    let has = |list: &[&str]| list.iter().any(|s| name.contains(s));
    let descriptor = dict(doc, font, b"FontDescriptor");
    let flags = descriptor
        .and_then(|d| d.get(b"Flags").ok()?.as_i64().ok())
        .unwrap_or_default();
    let weight = descriptor
        .and_then(|d| d.get(b"FontWeight").ok()?.as_float().ok())
        .unwrap_or(400.);
    Some(
        if has(&["math", "cmmi", "cmsy", "cmex", "msbm", "stixgeneral-italic"]) {
            Hint::Math
        } else if name.starts_with("cmr") && name.as_bytes().get(3).is_some_and(u8::is_ascii_digit)
        {
            Hint::Roman
        } else if name.starts_with("lmroman") && name.contains("regular") {
            Hint::TexBody
        } else if has(&[
            "mono",
            "consolas",
            "courier",
            "menlo",
            "cmtt",
            "inconsolata",
            "fixedsys",
            "sourcecode",
            "cascadiacode",
            "lucidaconsole",
        ]) || flags & 1 != 0
            && !has(&[
                "simsun", "simhei", "noto", "deng", "kaiti", "song", "gothic", "mincho",
            ])
        {
            Hint::Code
        } else if weight >= 650.
            || flags & (1 << 18) != 0
            || has(&["bold", "heavy", "simhei", "heiti", "-black", "-demi"])
        {
            Hint::Bold
        } else if flags & 64 != 0 || has(&["italic", "-oblique", "kaiti", "stkai"]) {
            Hint::Italic
        } else {
            Hint::Body
        },
    )
}
#[derive(Debug)]
pub(super) enum Extra {
    Font(Hint),
    Start(Role, Option<std::sync::Arc<super::flow::Place>>),
    End,
    Block(String),
    Inline(String, Option<(f64, f64)>),
}
pub(super) const SIGNAL: f64 = -283217.;
#[derive(Default)]
pub(super) struct Extras {
    pub events: Vec<Option<Extra>>,
    pub missed: usize,
    seen: HashMap<ObjectId, Option<String>>,
    total: usize,
}
fn dict<'a>(doc: &'a Document, d: &'a Dictionary, key: &[u8]) -> Option<&'a Dictionary> {
    doc.dereference(d.get(key).ok()?).ok()?.1.as_dict().ok()
}
fn parent_array<'a>(
    doc: &'a Document,
    node: &'a Dictionary,
    page: i64,
    depth: u8,
) -> Option<&'a [Object]> {
    if depth > 16 {
        return None;
    }
    if let Ok(limits) = node.get(b"Limits").and_then(Object::as_array)
        && (limits.first()?.as_i64().ok()? > page || limits.get(1)?.as_i64().ok()? < page)
    {
        return None;
    }
    if let Ok(nums) = node.get(b"Nums").and_then(Object::as_array) {
        for pair in nums.as_chunks::<2>().0 {
            if pair[0].as_i64().ok() == Some(page) {
                return doc
                    .dereference(&pair[1])
                    .ok()?
                    .1
                    .as_array()
                    .ok()
                    .map(Vec::as_slice);
            }
        }
    }
    for child in node.get(b"Kids").ok()?.as_array().ok()? {
        if let Some(parent) = parent_array(
            doc,
            doc.dereference(child).ok()?.1.as_dict().ok()?,
            page,
            depth + 1,
        ) {
            return Some(parent);
        }
    }
    None
}
fn roles(doc: &Document, page_id: ObjectId) -> Option<&[Object]> {
    let key = doc
        .get_dictionary(page_id)
        .ok()?
        .get(b"StructParents")
        .ok()?
        .as_i64()
        .ok()?;
    let root = dict(doc, doc.catalog().ok()?, b"StructTreeRoot")?;
    parent_array(doc, dict(doc, root, b"ParentTree")?, key, 0)
}
fn role(doc: &Document, roles: &[Object], d: &Dictionary) -> Option<Role> {
    let index = usize::try_from(d.get(b"MCID").ok()?.as_i64().ok()?).ok()?;
    let mut elem = doc.dereference(roles.get(index)?).ok()?.1.as_dict().ok()?;
    // Writers frequently tag only a leaf Span and put H2, Formula or
    // Source Code on its parent. Bound the walk even for cyclic PDF trees.
    for _ in 0..8 {
        let name = elem.get(b"S").ok()?.as_name().ok()?;
        if name == b"Span" {
            if let Some(mark) = span_role(doc, elem)
                && mark != Role::Plain
            {
                return Some(mark);
            }
        } else if let Some(mark) = role_name(name) {
            return Some(mark);
        }
        elem = dict(doc, elem, b"P")?;
    }
    None
}
fn role_name(name: &[u8]) -> Option<Role> {
    Some(match name {
        [b'H', n @ b'1'..=b'6'] => Role::Heading(n - b'0'),
        b"Strong" => Role::Bold,
        b"Em" => Role::Italic,
        b"Code" | b"Source Code" | b"Verbatim Char" | b"CodeBlock" => Role::Code,
        b"Reference" => Role::Reference,
        b"BlockQuote" | b"Block Text" => Role::Quote,
        b"Formula" => Role::Equation,
        _ => return None,
    })
}
fn span_role(doc: &Document, elem: &Dictionary) -> Option<Role> {
    let attrs = doc.dereference(elem.get(b"A").ok()?).ok()?.1;
    let props = attrs.as_dict().ok().or_else(|| {
        attrs
            .as_array()
            .ok()?
            .iter()
            .filter_map(|a| doc.dereference(a).ok()?.1.as_dict().ok())
            .find(|a| a.get(b"O").and_then(Object::as_name).ok() == Some(b"Layout"))
    })?;
    Some(
        if let Ok(shift) = props.get(b"BaselineShift").and_then(Object::as_float)
            && shift.abs() > 0.01
        {
            if shift > 0. { Role::Sup } else { Role::Sub }
        } else if props
            .get(b"TextDecorationType")
            .and_then(Object::as_name)
            .ok()
            == Some(b"LineThrough")
        {
            Role::Strike
        } else if props
            .get(b"TextDecorationType")
            .and_then(Object::as_name)
            .ok()
            == Some(b"Underline")
        {
            Role::Underline
        } else if props.has(b"BackgroundColor") {
            Role::Highlight
        } else {
            Role::Plain
        },
    )
}
fn first_move(ops: &[Operation]) -> Option<(f64, f64)> {
    let op = ops.iter().take(6).find(|op| op.operator == "m")?;
    Some((
        op.operands.first()?.as_float().ok()? as f64,
        op.operands.get(1)?.as_float().ok()? as f64,
    ))
}

/// A PDF reader may have changed a task after export. Only a real checkbox
/// on this page with a corresponding tagged list label can override it.
/// Some readers split a combined field and widget when saving a form.
pub(super) fn task_widgets(
    doc: &Document,
    page: ObjectId,
) -> impl Iterator<Item = (u32, bool, &Dictionary)> {
    let one = |widget: &Dictionary| -> Option<(u32, bool)> {
        if widget.get(b"Subtype").ok()?.as_name().ok()? != b"Widget" {
            return None;
        }
        let parent = dict(doc, widget, b"Parent");
        let field = |key: &[u8]| {
            let v = widget.get(key).ok().or_else(|| parent?.get(key).ok())?;
            Some(doc.dereference(v).ok()?.1)
        };
        if field(b"FT")?.as_name().ok()? != b"Btn"
            || field(b"Ff").and_then(|o| o.as_i64().ok()).unwrap_or(0) & ((1 << 15) | (1 << 16))
                != 0
        {
            return None;
        }
        let raw = field(b"T")?;
        if raw.as_str().ok()?.len() > 64 {
            return None;
        }
        let key = lopdf::decode_text_string(raw).ok()?;
        let id = key.strip_prefix("RabbitTask_")?.parse().ok()?;
        let value = field(b"V").or_else(|| field(b"AS"))?.as_name().ok()?;
        if value.is_empty() {
            return None;
        }
        Some((id, value != b"Off"))
    };
    doc.get_page_annotations(page)
        .unwrap_or_default()
        .into_iter()
        .take(8192)
        .filter_map(move |item| one(item).map(|(id, value)| (id, value, item)))
}

impl Extras {
    fn send(&mut self, out: &mut Vec<Operation>, event: Extra) {
        let i = self.events.len();
        self.events.push(Some(event));
        out.push(Operation::new("n", vec![]));
        out.push(Operation::new(
            "re",
            vec![
                (SIGNAL as i64).into(),
                (i as i64).into(),
                0.into(),
                0.into(),
            ],
        ));
        out.push(Operation::new("f", vec![]));
    }
    fn picture(&mut self, doc: &Document, id: ObjectId, s: &Stream, alt: &str) -> Option<String> {
        if self.total >= 128 * 1024 * 1024 || self.seen.len() >= 2048 {
            return None;
        }
        let uri = self
            .seen
            .entry(id)
            .or_insert_with(|| pictures::image(doc, s).ok())
            .as_ref()?;
        self.total += uri.len();
        if self.total > 128 * 1024 * 1024 {
            return None;
        }
        let alt = alt.replace(['[', ']', '\n', '\r'], "");
        let alt = if alt.trim().is_empty() {
            "配图"
        } else {
            alt.trim()
        };
        Some(format!("![{alt}]({uri})"))
    }
    pub fn prepare(&mut self, doc: &mut Document, page: ObjectId) -> Result<super::raster::Plan> {
        let super::streams::Page {
            commands: ops,
            images,
            fonts,
        } = super::streams::page(doc, page)?;
        let mut plan = super::raster::Plan::new(doc, page, &ops, &images);
        let before = self.missed;
        let roles = roles(doc, page).unwrap_or_default();
        let tasks: HashMap<_, _> = task_widgets(doc, page)
            .map(|(id, checked, _)| (id, checked))
            .collect();
        let mut out = Vec::with_capacity(ops.len());
        let mut alt = Vec::new();
        let mut font = Hint::Body;
        let mut sent = Hint::Body;
        let mut stack = vec![];
        let mut known = HashMap::new();
        // With XeTeX, prose is in Latin Modern or a CJK body font. Digits,
        // punctuation and Greek capitals in CMR then belong to math, even
        // for a numeric fraction that never switches to a math italic font.
        let mut math_italic = false;
        let mut modern_body = false;
        for (key, _) in fonts.iter().take(2048) {
            if let Some(f) = hint(doc, &fonts, key) {
                math_italic |= f == Hint::Math;
                modern_body |= f == Hint::TexBody;
            }
        }
        let tex_math = math_italic && modern_body;
        let mut i = 0;
        while i < ops.len() {
            let op = &ops[i];
            i += 1;
            match op.operator.as_str() {
                "Tf" => {
                    if let Some(name) = op.operands.first().and_then(|n| n.as_name().ok()) {
                        font = *known
                            .entry(name)
                            .or_insert_with(|| hint(doc, &fonts, name).unwrap_or_default());
                        if tex_math && font == Hint::Roman {
                            font = Hint::Math;
                        }
                    }
                }
                "q" => stack.push(font),
                "Q" => font = stack.pop().unwrap_or_default(),
                "Tj" | "TJ" | "'" | "\"" if sent != font => {
                    sent = font;
                    self.send(&mut out, Extra::Font(font));
                }
                _ => {}
            }
            match op.operator.as_str() {
                "BDC" | "BMC" => {
                    ensure!(alt.len() < 256, "PDF 标签嵌套过深");
                    let tag = op
                        .operands
                        .first()
                        .and_then(|o| o.as_name().ok())
                        .unwrap_or_default();
                    let props = op.operands.get(1).and_then(|o| o.as_dict().ok());
                    let value = |key: &[u8]| {
                        lopdf::decode_text_string(props?.get(key).ok()?)
                            .ok()
                            .filter(|s| s.len() < 128 * 1024)
                    };
                    let place = props.and_then(|d| super::flow::place(doc, roles, d));
                    let attr = if !roles.is_empty() && tag == b"Artifact" {
                        Role::Skip
                    } else if place.is_some() {
                        // Native logical places supply their own paragraph
                        // role. Do not inherit heading/quote into a plain run.
                        props
                            .and_then(|p| {
                                let i =
                                    usize::try_from(p.get(b"MCID").ok()?.as_i64().ok()?).ok()?;
                                let leaf = doc.dereference(roles.get(i)?).ok()?.1.as_dict().ok()?;
                                let name = leaf.get(b"S").ok()?.as_name().ok()?;
                                if name == b"Span" {
                                    span_role(doc, leaf)
                                } else {
                                    role_name(name)
                                }
                            })
                            .unwrap_or_default()
                    } else {
                        props
                            .and_then(|d| role(doc, roles, d))
                            .or_else(|| role_name(tag))
                            .unwrap_or_default()
                    };
                    let label_id = place.as_deref().and_then(super::flow::Place::list_id);
                    self.send(&mut out, Extra::Start(attr, place));
                    alt.push(value(b"Alt").unwrap_or_default());
                    if let Some(s) = value(b"ActualText") {
                        if matches!(s.as_str(), "[ ]" | "[x]")
                            && let Some(id) = label_id
                        {
                            let checked = tasks.get(&id).copied().unwrap_or(s == "[x]");
                            self.send(
                                &mut out,
                                Extra::Block(if checked { "[x]".into() } else { "[ ]".into() }),
                            );
                        } else if (s.starts_with("```mermaid\n") && s.ends_with("```"))
                            || (s.starts_with("$$") && s.ends_with("$$"))
                            || s == "---"
                            || s == crate::syntax::PAGE_BREAK
                        {
                            self.send(&mut out, Extra::Block(s));
                        } else if s.starts_with('$')
                            && s.ends_with('$')
                            && s.len() > 2
                            && !s.contains('\n')
                        {
                            self.send(&mut out, Extra::Inline(s, first_move(&ops[i..])));
                        } else {
                            continue;
                        }
                        // The replacement text represents the complete graphic.
                        let mut depth = 1u32;
                        while i < ops.len() {
                            match ops[i].operator.as_str() {
                                "BDC" | "BMC" => depth += 1,
                                "EMC" => depth -= 1,
                                _ => {}
                            }
                            if depth == 0 {
                                break;
                            }
                            i += 1;
                        }
                    }
                }
                "EMC" => {
                    alt.pop();
                    self.send(&mut out, Extra::End);
                }
                "Do" => {
                    let x = op
                        .operands
                        .first()
                        .and_then(|o| o.as_name().ok())
                        .and_then(|name| images.get(name))
                        .and_then(|&id| Some((id, doc.get_object(id).ok()?.as_stream().ok()?)));
                    if let Some((id, s)) = x
                        && s.dict.get(b"Subtype").and_then(Object::as_name).ok() == Some(b"Image")
                    {
                        if let Some(image) =
                            self.picture(doc, id, s, alt.last().map_or("", String::as_str))
                        {
                            self.send(&mut out, Extra::Block(image));
                        } else {
                            self.missed += 1;
                        }
                    }
                }
                "m" if ops.get(i).is_some_and(|next| next.operator == "l")
                    && ops.get(i + 1).is_some_and(|next| next.operator == "S") =>
                {
                    out.extend_from_slice(&ops[i - 1..i + 2]);
                    i += 2;
                }
                "re" if ops
                    .get(i)
                    .is_some_and(|next| matches!(next.operator.as_str(), "f" | "f*" | "F"))
                    && op
                        .operands
                        .get(3)
                        .and_then(|v| v.as_float().ok())
                        .is_some_and(|h| h.abs() > 0. && h.abs() < 2.) =>
                {
                    out.push(op.clone());
                    out.push(Operation::new("f", vec![]));
                    i += 1;
                }
                "m" | "l" | "S" | "re" | "f" | "f*" | "F" | "n" => {}
                _ => out.push(op.clone()),
            }
        }
        let stream = Stream::new(Dictionary::new(), Content { operations: out }.encode()?);
        let id = doc.add_object(stream);
        let page = doc.get_object_mut(page)?.as_dict_mut()?;
        page.set("Contents", id);
        let mut resources = Dictionary::new();
        resources.set("Font", fonts);
        page.set("Resources", resources);
        plan.missing = self.missed > before;
        Ok(plan)
    }
}
