//! Normalize a private copy before feeding the text decoder. In particular,
//! CID width ranges and Form XObjects are common in Chinese publications.
//! Keep nested resource names local and never pass image bytes as PDF commands.
use anyhow::{Context, Result, bail, ensure};
use lopdf::{
    Dictionary, Document, Object, ObjectId, Stream,
    content::{Content, Operation},
};
use std::{
    collections::{HashMap, HashSet},
    io::Read,
};

const PAGE_LIMIT: usize = 96 * 1024 * 1024;
const OPS_LIMIT: usize = 1_000_000;

fn dict<'a>(doc: &'a Document, dict: &'a Dictionary, key: &[u8]) -> Option<&'a Dictionary> {
    doc.dereference(dict.get(key).ok()?).ok()?.1.as_dict().ok()
}

pub(super) fn widths(doc: &mut Document) -> Result<()> {
    // pdf-extract 0.12.1 misreads the [first last width] notation.
    // The equivalent [first [width ...]] notation preserves the advances.
    let mut patches = vec![];
    let mut count = 0usize;
    for (&id, object) in &doc.objects {
        let Ok(d) = object.as_dict() else { continue };
        if !matches!(
            d.get(b"Subtype").and_then(Object::as_name).ok(),
            Some(b"CIDFontType0" | b"CIDFontType2")
        ) {
            continue;
        }
        let Ok(w) = d.get(b"W") else { continue };
        let Ok(mut widths) = doc.dereference(w)?.1.as_array().map(Vec::as_slice) else {
            continue;
        };
        let mut normalized = vec![];
        while let [first, second, rest @ ..] = widths {
            let start = doc.dereference(first)?.1.as_i64()?;
            ensure!((0..=65535).contains(&start), "PDF 字体起始编号异常");
            let second = doc.dereference(second)?.1;
            let values = if let Ok(a) = second.as_array() {
                ensure!(a.len() <= 65536, "PDF 字宽数组过大");
                widths = rest;
                a.iter()
                    .map(|v| doc.dereference(v).map(|(_, o)| o.clone()))
                    .collect::<lopdf::Result<Vec<_>>>()?
            } else {
                let last = second.as_i64()?;
                ensure!((start..=65535).contains(&last), "PDF 字体编号范围异常");
                let (value, tail) = rest.split_first().context("PDF 缺少字宽值")?;
                widths = tail;
                let width = doc.dereference(value)?.1.as_float()?;
                vec![Object::Real(width); (last - start + 1) as usize]
            };
            count += values.len() + 1;
            ensure!(count <= 2_000_000, "PDF 字体度量过多");
            normalized.push(Object::Integer(start));
            normalized.push(Object::Array(values));
        }
        patches.push((id, normalized));
    }
    for (id, widths) in patches {
        let d = doc.get_object_mut(id)?.as_dict_mut()?;
        d.set("W", widths);
        if let Ok(Object::Real(v)) = d.get(b"DW") {
            d.set("DW", v.round() as i64);
        }
    }
    Ok(())
}

fn inherited(doc: &Document, id: ObjectId) -> Result<Option<&Dictionary>> {
    let mut node = doc.get_dictionary(id)?;
    let mut seen = HashSet::new();
    let mut found = None;
    for _ in 0..64 {
        if found.is_none() {
            found = dict(doc, node, b"Resources");
        }
        let Ok(parent) = node.get(b"Parent").and_then(Object::as_reference) else {
            return Ok(found);
        };
        ensure!(seen.insert(parent), "PDF 页面父节点存在循环引用");
        node = doc.get_dictionary(parent)?;
    }
    bail!("PDF 页面树层次过深")
}

fn append(bytes: &mut Vec<u8>, stream: &Stream, max: usize) -> Result<()> {
    let remaining = max.saturating_sub(bytes.len());
    let filter = stream.filters().unwrap_or_default();
    match filter.as_slice() {
        [] => {
            ensure!(stream.content.len() <= remaining, "PDF 单页数据过大");
            bytes.extend_from_slice(&stream.content);
        }
        [filter] if *filter == b"FlateDecode" || *filter == b"Fl" => {
            let z = flate2::read::ZlibDecoder::new(stream.content.as_slice());
            z.take(remaining as u64 + 1)
                .read_to_end(bytes)
                .context("PDF 页面解压失败")?;
        }
        _ => {
            ensure!(
                filter.len() <= 3 && stream.content.len() <= 8 * 1024 * 1024,
                "PDF 过滤器或数据超限"
            );
            bytes.extend_from_slice(&stream.decompressed_content()?);
        }
    }
    ensure!(bytes.len() <= max, "PDF 解压后的页面过大");
    Ok(())
}

#[derive(Default)]
struct Flatten {
    active: HashSet<ObjectId>,
    fonts: Dictionary,
    images: HashMap<Vec<u8>, ObjectId>,
    commands: Vec<Operation>,
    remaining: usize,
    count: usize,
    forms: usize,
}

pub(super) struct Page {
    pub commands: Vec<Operation>,
    pub images: HashMap<Vec<u8>, ObjectId>,
    pub fonts: Dictionary,
}

pub(super) fn page(doc: &Document, id: ObjectId) -> Result<Page> {
    let empty = Dictionary::new();
    let resources = inherited(doc, id)?.unwrap_or(&empty);
    let mut bytes = Vec::new();
    for id in doc.get_page_contents(id) {
        let stream = doc.get_object(id)?.as_stream()?;
        append(&mut bytes, stream, PAGE_LIMIT)?;
        bytes.push(b'\n');
    }
    let mut state = Flatten {
        remaining: PAGE_LIMIT,
        ..Default::default()
    };
    state.walk(doc, resources, bytes)?;
    Ok(Page {
        commands: state.commands,
        images: state.images,
        fonts: state.fonts,
    })
}

impl Flatten {
    fn walk(&mut self, doc: &Document, resources: &Dictionary, bytes: Vec<u8>) -> Result<()> {
        self.remaining = self
            .remaining
            .checked_sub(bytes.len())
            .context("PDF 内嵌页面累计过大")?;
        let ops = Content::decode(&bytes)
            .context("PDF 页面指令无法解码")?
            .operations;
        self.count += ops.len();
        ensure!(self.count <= OPS_LIMIT, "PDF 单页指令数量过多");
        let fonts = dict(doc, resources, b"Font");
        let objects = dict(doc, resources, b"XObject");
        let mut remap: HashMap<Vec<u8>, Vec<u8>> = HashMap::new();
        let mut saved = 0usize;
        for mut op in ops {
            match op.operator.as_str() {
                "Do" => {
                    let Some((Some(id), Object::Stream(s))) = op
                        .operands
                        .first()
                        .and_then(|v| v.as_name().ok())
                        .and_then(|name| objects?.get(name).ok())
                        .and_then(|o| doc.dereference(o).ok())
                    else {
                        continue;
                    };
                    match s.dict.get(b"Subtype").and_then(Object::as_name).ok() {
                        Some(b"Image") => {
                            let name = format!("I{}_{}", id.0, id.1).into_bytes();
                            self.images.insert(name.clone(), id);
                            op.operands[0] = Object::Name(name);
                        }
                        Some(b"Form") => {
                            self.forms += 1;
                            ensure!(
                                self.active.len() < 24 && self.forms <= 4096,
                                "PDF 嵌套图形过多"
                            );
                            ensure!(self.active.insert(id), "PDF 内嵌图形循环引用");
                            let mut inner = Vec::new();
                            append(&mut inner, s, self.remaining)?;
                            self.commands.push(Operation::new("q", vec![]));
                            if let Ok(m) = s.dict.get(b"Matrix").and_then(Object::as_array)
                                && m.len() == 6
                                && m.iter().all(|v| v.as_float().is_ok())
                            {
                                self.commands.push(Operation::new("cm", m.clone()));
                            }
                            self.walk(
                                doc,
                                dict(doc, &s.dict, b"Resources").unwrap_or(resources),
                                inner,
                            )?;
                            self.commands.push(Operation::new("Q", vec![]));
                            self.active.remove(&id);
                            continue;
                        }
                        _ => continue,
                    }
                }
                "Tf" => {
                    let Some(key) = op.operands.first().and_then(|o| o.as_name().ok()) else {
                        continue;
                    };
                    let Some(font) = fonts.and_then(|d| d.get(key).ok()) else {
                        continue;
                    };
                    let name = if let Some(n) = remap.get(key) {
                        n.clone()
                    } else {
                        ensure!(self.fonts.len() < 16384, "PDF 单页字体过多");
                        let name = format!("RabbitF{}", self.fonts.len()).into_bytes();
                        remap.insert(key.to_vec(), name.clone());
                        self.fonts.set(name.clone(), font.clone());
                        name
                    };
                    op.operands[0] = Object::Name(name);
                }
                "q" => {
                    saved += 1;
                    ensure!(saved <= 4096, "PDF 图形状态堆栈超限");
                }
                "Q" => {
                    if saved == 0 {
                        continue;
                    }
                    saved -= 1;
                }
                // PDF shorthand operators omitted by the text backend.
                "'" | "\"" => {
                    if op.operator == "\"" && op.operands.len() == 3 {
                        self.commands
                            .push(Operation::new("Tw", vec![op.operands.remove(0)]));
                        self.commands
                            .push(Operation::new("Tc", vec![op.operands.remove(0)]));
                    }
                    self.commands.push(Operation::new("T*", vec![]));
                    op.operator = "Tj".into();
                }
                "BT" | "ET" | "cm" | "TJ" | "Tj" | "Tc" | "Tw" | "Tz" | "TL" | "Ts" | "Tm"
                | "Td" | "TD" | "T*" | "BDC" | "BMC" | "EMC" | "m" | "l" | "S" | "re" | "f"
                | "f*" | "F" | "n" => {}
                _ => continue,
            }
            self.commands.push(op);
        }
        for _ in 0..saved {
            self.commands.push(Operation::new("Q", vec![]));
        }
        Ok(())
    }
}
