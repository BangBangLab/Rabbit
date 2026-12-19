//! Printable vector marks and interactive AcroForm checkboxes. Both use
//! the same outlines. The active check belongs only to the widget unless
//! a fixed, non-interactive document was requested.
use super::{Block, Ink, PURPLE};
use anyhow::{Context, Result};
use lopdf::{Document, Object, ObjectId, Stream, dictionary, text_string};
use std::fmt::Write as _;

pub(super) struct Task {
    pub id: usize,
    pub x: f32,
    pub top: f32,
    pub side: f32,
    pub checked: bool,
    pub caption: String,
}

pub(super) fn caption(blocks: &[Block]) -> String {
    let mut title = String::new();
    if let Some(Block::Paragraph(content)) = blocks.first() {
        let text = md2star_rs::ast::plain_text(content);
        title.extend(text.chars().filter(|c| !c.is_control()).take(96));
    }
    title
}

type Point = (f32, f32);
const WHITE: Ink = [255, 255, 255];

/// Paths in a 16 by 16 square, with the origin at the top left.
pub(super) fn shape(checked: bool, mut draw: impl FnMut(Ink, &[Point])) {
    const BOX: &[Point] = &[
        (3., 1.),
        (13., 1.),
        (14.3, 1.7),
        (15., 3.),
        (15., 13.),
        (14.3, 14.3),
        (13., 15.),
        (3., 15.),
        (1.7, 14.3),
        (1., 13.),
        (1., 3.),
        (1.7, 1.7),
    ];
    const INSIDE: &[Point] = &[
        (3.3, 2.3),
        (12.7, 2.3),
        (13.7, 3.3),
        (13.7, 12.7),
        (12.7, 13.7),
        (3.3, 13.7),
        (2.3, 12.7),
        (2.3, 3.3),
    ];
    const TICK: &[Point] = &[
        (3.5, 8.2),
        (4.9, 6.8),
        (7., 8.9),
        (11.4, 4.5),
        (12.8, 5.9),
        (7., 11.7),
    ];
    draw(if checked { PURPLE } else { [119, 127, 160] }, BOX);
    draw(WHITE, if checked { TICK } else { INSIDE });
}

/// A single pair of appearance streams can be reused by all widgets.
fn appearance(doc: &mut Document, checked: bool) -> ObjectId {
    let mut content = String::from("q 1 1 1 rg 0 0 16 16 re f\n");
    shape(checked, |[r, g, b], points| {
        let unit = |v: u8| f32::from(v) / 255.;
        let _ = writeln!(content, "{:.4} {:.4} {:.4} rg", unit(r), unit(g), unit(b));
        for (i, &(x, y)) in points.iter().enumerate() {
            let _ = writeln!(
                content,
                "{x:.1} {:.1} {}",
                16. - y,
                if i == 0 { "m" } else { "l" }
            );
        }
        content.push_str("h f\n");
    });
    content.push('Q');
    doc.add_object(Stream::new(
        dictionary! {
            "Type" => "XObject",
            "Subtype" => "Form",
            "BBox" => vec![0.into(),0.into(),16.into(),16.into()],
            "Resources" => dictionary!{},
        },
        content.into_bytes(),
    ))
}

pub(super) fn attach(bytes: Vec<u8>, pages: Vec<(usize, Task)>, height: f32) -> Result<Vec<u8>> {
    if pages.is_empty() {
        return Ok(bytes);
    }
    let mut doc = Document::load_mem(&bytes).context("生成 PDF 任务表单时无法读取页面")?;
    drop(bytes);
    let ids = doc.get_pages();
    let off = appearance(&mut doc, false);
    let yes = appearance(&mut doc, true);
    let mut fields = Vec::with_capacity(pages.len());
    let mut tasks = pages.into_iter().peekable();
    while let Some(&(page, _)) = tasks.peek() {
        let page_id = *ids
            .get(&(page as u32 + 1))
            .context("未找到任务所在的页面")?;
        let mut annots = match doc.get_object(page_id)?.as_dict()?.get(b"Annots") {
            Ok(a) => doc.dereference(a)?.1.as_array()?.clone(),
            Err(_) => Vec::new(),
        };
        while let Some((_, t)) = tasks.next_if(|(p, _)| *p == page) {
            let state = if t.checked { "Yes" } else { "Off" };
            let name = format!("RabbitTask_{}", t.id);
            let label = if t.caption.trim().is_empty() {
                format!("任务 {}", fields.len() + 1)
            } else {
                t.caption
            };
            let top = height - t.top;
            let rect: Vec<Object> = vec![
                t.x.into(),
                (top - t.side).into(),
                (t.x + t.side).into(),
                top.into(),
            ];
            let id = doc.add_object(dictionary! {
                "Type" => "Annot", "Subtype" => "Widget", "FT" => "Btn",
                "T" => text_string(&name), "TU" => text_string(&label),
                "Rect" => rect, "P" => page_id, "F" => 4, "Ff" => 0,
                "V" => state, "DV" => state, "AS" => state,
                "AP" => dictionary! { "N" => dictionary!{ "Off" => off, "Yes" => yes } },
                "MK" => dictionary! {
                    "BG" => vec![Object::Integer(1)],
                    "BC" => vec![Object::Real(0.47), Object::Real(0.50), Object::Real(0.63)],
                    "CA" => text_string("4"),
                },
                "BS" => dictionary!{ "W" => 0 },
            });
            fields.push(Object::Reference(id));
            annots.push(Object::Reference(id));
        }
        doc.get_object_mut(page_id)?
            .as_dict_mut()?
            .set("Annots", annots);
    }
    let form = doc.add_object(dictionary! {"Fields"=>fields,"NeedAppearances"=>false});
    doc.catalog_mut()?.set("AcroForm", form);
    let mut out = Vec::new();
    doc.save_to(&mut out)?;
    Ok(out)
}
