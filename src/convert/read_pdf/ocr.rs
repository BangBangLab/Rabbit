//! Offline OCR. The model is loaded lazily and shared by all conversions.
//! A scanned page may keep its original PNG for checking the transcription.
use super::{PdfProgress, PdfStage, Role, Row, markdown};
use crate::media::{self, Artwork};
use anyhow::{Context, Result, anyhow, ensure};
use qppocr::{Engine, Tier};
use std::{
    path::PathBuf,
    sync::{Mutex, OnceLock},
};

fn model_dir() -> Result<PathBuf> {
    crate::resources::models().context(
        "没有找到离线识字模型。请完整解压 Rabbit，保留随程序提供的 models 目录，或设置 RABBIT_MODEL_DIR。"
    )
}
fn engine() -> Result<&'static Mutex<Engine>> {
    static ENGINE: OnceLock<Result<Mutex<Engine>, String>> = OnceLock::new();
    ENGINE
        .get_or_init(|| {
            let dir = model_dir().map_err(|e| e.to_string())?;
            let workers = std::thread::available_parallelism().map_or(2, |n| n.get().clamp(1, 6));
            Engine::builder()
                .tier(Tier::Small)
                .threads(workers)
                .detect_orientation(false)
                .advanced(|opts| {
                    opts.det_max_side = 1536;
                    opts.max_side_len = 3000;
                    opts.max_candidates = 1024;
                })
                .build(dir)
                .map(Mutex::new)
                .map_err(|e| format!("文字识别模型加载失败：{e}"))
        })
        .as_ref()
        .map_err(|e| anyhow!("{e}"))
}

#[derive(Debug)]
struct Span {
    text: String,
    left: f64,
    right: f64,
    mid: f64,
    height: f64,
}

pub(in crate::convert) fn recognize(art: &Artwork) -> Result<String> {
    ensure!(art.width >= 12 && art.height >= 12, "图片太小，无法识别。");
    let mut rgb = Vec::with_capacity(art.width as usize * art.height as usize * 3);
    for &[r, g, b, a] in art.pixels.as_chunks::<4>().0 {
        // Most screenshots are opaque. White paper behind a transparent
        // screenshot avoids interpreting transparent padding as dark ink.
        rgb.extend([r, g, b].map(|v| 255 - ((255 - u16::from(v)) * u16::from(a) / 255) as u8));
    }
    let image = qppocr::rgb_from_bytes(art.width, art.height, rgb).map_err(|e| anyhow!("{e}"))?;
    let output = engine()?
        .lock()
        .map_err(|_| anyhow!("文字识别引擎已停止。"))?
        .run(&image)
        .map_err(|e| anyhow!("无法识别此图：{e}"))?;
    let mut lines = Vec::new();
    for line in output.lines {
        let text = line.text.trim();
        if text.is_empty() || line.confidence < 0.45 || !line.confidence.is_finite() {
            continue;
        }
        let [[x0, y0], [x1, y1], [x2, y2], [x3, y3]] = line.pts;
        let height = f64::from((y3 + y2 - y1 - y0) * 0.5).abs().max(1.);
        let mid = f64::from((y0 + y1 + y2 + y3) * 0.25);
        let left = f64::from(x0.min(x3));
        let right = f64::from(x1.max(x2));
        let text = text
            .replace('\\', "\\\\")
            .replace("![", "\\![")
            .replace("](", "]\\(");
        lines.push(Span {
            text,
            left,
            right,
            mid,
            height,
        });
    }
    ensure!(
        !lines.is_empty(),
        "未能识别出清晰文字。请使用更清晰的原图或扫描件。"
    );
    Ok(arrange(lines))
}

fn arrange(mut lines: Vec<Span>) -> String {
    lines.sort_by(|a, b| a.mid.total_cmp(&b.mid));
    let mut heights = lines.iter().map(|line| line.height).collect::<Vec<_>>();
    heights.sort_unstable_by(f64::total_cmp);
    let normal = heights[(heights.len() - 1) / 2].max(1.);
    let mut rows = vec![];
    let mut start = 0;
    while start < lines.len() {
        let first = &lines[start];
        let mut end = start + 1;
        while end < lines.len()
            && (lines[end].mid - first.mid).abs() <= first.height.min(lines[end].height) * 0.52
        {
            end += 1;
        }
        let y = first.mid;
        let slice = &mut lines[start..end];
        slice.sort_by(|a, b| a.left.total_cmp(&b.left));
        // Dampen ordinary variation in the detector's boxes. Only a short,
        // distinctly larger line should be promoted to a heading.
        let height = slice.iter().map(|s| s.height).fold(0., f64::max);
        let isolated = rows
            .last()
            .is_none_or(|row: &Row| y - row.y > normal * 1.65);
        let candidate = &slice[0].text;
        let level = if isolated
            && slice.len() == 1
            && candidate.chars().count() < 80
            && !candidate.ends_with(['。', '！', '，', '；', '=', ',', ';'])
            && !super::list_item(candidate)
        {
            if height >= normal * 1.65 || start == 0 && height >= normal * 1.27 {
                1
            } else if height >= normal * 1.18 {
                2
            } else {
                0
            }
        } else {
            0
        };
        let role = if level > 0 {
            Role::Heading(level)
        } else {
            Role::Plain
        };
        let mut row = Row {
            page: 1,
            scanned: true,
            x: slice[0].left,
            y,
            size: normal,
            ..Default::default()
        };
        for span in slice {
            if !row.spans.is_empty() {
                let gap = span.left - row.end;
                if gap > normal * 1.5 {
                    row.column_gap(span.left);
                } else {
                    row.append(role, " ");
                }
            }
            let mut text = span.text.as_str();
            if row.spans.is_empty() {
                if let Some(body) = text
                    .strip_prefix("[×]")
                    .or_else(|| text.strip_prefix("[√]"))
                {
                    row.append(role, "[x] ");
                    text = body.trim_start();
                } else if let Some(body) = text.strip_prefix("[] ") {
                    row.append(role, "[ ] ");
                    text = body.trim_start();
                }
            }
            row.append(role, text);
            row.end = span.right;
        }
        rows.push(row);
        start = end;
    }
    markdown(rows)
}

pub(in crate::convert) fn image(data: &[u8], notes: &mut Vec<String>) -> Result<String> {
    ensure!(
        data.len() <= 32 * 1024 * 1024,
        "识别图片请控制在 32 MiB 以内。"
    );
    let art = media::decode_picture(data)?;
    let text = recognize(&art)?;
    notes.push("已在本机识别图片文字，请核对数字、专有名词和段落。".into());
    Ok(text)
}

pub(in crate::convert) fn proof_link(page: u32, path: &str) -> String {
    format!("[核对扫描原图（第 {page} 页）]({path})")
}

/// A page can end in the middle of a code sample or a raw HTML block.
/// Keep that suffix literal so only the generated link can publish the scan.
pub(in crate::convert) fn with_proof(text: &str, link: &str) -> String {
    use pulldown_cmark::{Event, Parser, Tag};
    let text = text.trim_end();
    let mut out = format!("{text}\n\n{link}");
    if text.contains("```") || text.contains("~~~") || text.contains('<') {
        let start = Parser::new(&out)
            .into_offset_iter()
            .find_map(|(event, span)| {
                (matches!(event, Event::Start(Tag::CodeBlock(_) | Tag::HtmlBlock))
                    && span.contains(&(text.len() + 2)))
                .then_some(span.start)
            });
        if let Some(at) = start {
            let line = text[..at].rfind('\n').map_or(0, |i| i + 1);
            out.replace_range(
                line..text.len(),
                &crate::convert::code_block(&text[line..], ""),
            );
        }
    }
    out
}

/// Keep the scan as a managed link only after a successful transcription.
/// An image that could not be staged remains an inline illustration.
pub(super) fn transcription(
    text: &str,
    page: u32,
    uri: &str,
    images: &mut crate::assets::ImportImages,
    notes: &mut Vec<String>,
) -> Result<String> {
    let Some(path) = images.proof(uri, notes)? else {
        return Ok(format!("{}\n\n![PDF 第 {page} 页]({uri})", text.trim_end()));
    };
    let link = proof_link(page, path);
    let page_text = with_proof(text, &link);
    images.record_proof(page, link);
    Ok(page_text)
}

pub(super) fn scanned_pages(
    rows: &mut [Row],
    images: &mut crate::assets::ImportImages,
    notes: &mut Vec<String>,
    progress: &PdfProgress,
) -> Result<usize> {
    use base64::{Engine as _, engine::general_purpose::STANDARD};
    let mut with_text = std::collections::HashSet::new();
    for row in rows.iter().filter(|r| !r.block) {
        if row
            .spans
            .iter()
            .any(|(_, s)| s.chars().any(char::is_alphabetic))
        {
            with_text.insert(row.page);
        }
    }
    let mut count = 0;
    let mut attempts = 0;
    let mut last_error = None;
    for row in rows
        .iter_mut()
        .filter(|r| r.block && !r.scanned && !with_text.contains(&r.page))
    {
        let Some((_, src)) = row.spans.first_mut() else {
            continue;
        };
        if !src.starts_with("![") {
            continue;
        }
        let Some((_, uri)) = src.strip_suffix(')').and_then(|s| s.split_once("](")) else {
            continue;
        };
        let Some(encoded) = uri.strip_prefix("data:image/png;base64,") else {
            continue;
        };
        let Ok(bytes) = STANDARD.decode(encoded) else {
            continue;
        };
        let Ok(art) = media::decode_picture(&bytes) else {
            continue;
        };
        if art.width.min(art.height) < 280 || art.width.max(art.height) < 510 {
            continue;
        }
        if attempts >= super::raster::MAX_PAGES {
            notes.push("已尝试识别 256 张扫描图，其余图像保留为配图，可按页分批识别。".into());
            break;
        }
        progress.report(PdfStage::Recognizing(row.page))?;
        attempts += 1;
        let result = std::panic::catch_unwind(|| recognize(&art));
        match result {
            Ok(Ok(text)) if text.chars().filter(|c| c.is_alphanumeric()).count() >= 4 => {
                *src = transcription(&text, row.page, uri, images, notes)?;
                count += 1;
            }
            Ok(Err(err)) => last_error = Some(format!("第 {} 页：{err}", row.page)),
            Err(_) => last_error = Some(format!("第 {} 页识字时发生异常。", row.page)),
            _ => {}
        }
    }
    if count > 0 {
        notes.push(format!(
            "已在本机识别 {count} 张扫描图。请根据保留的原图核对数字、表格和公式。"
        ));
    }
    if let Some(e) = last_error {
        notes.push(format!("部分页面保留为图片。{e}"));
    }
    Ok(count)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{assets, buffer::Buffer, convert::import::finish_import};

    #[test]
    fn only_transcribed_pages_become_links_even_when_picture_labels_match() -> Result<()> {
        let file = std::path::Path::new("扫描.pdf");
        let mut images = assets::ImportImages::default();
        let mut notes = vec![];
        let art = media::from_image(image::DynamicImage::new_rgba8(8, 8));
        let uri = art.data_uri()?;
        let page = transcription("扫描正文", 2, &uri, &mut images, &mut notes)?;
        let label = "核对扫描原图（第 2 页）";
        let sample = format!("![{label}](example.png)");
        let text = format!("{page}\n\n![{label}]({uri})\n\n```\n{sample}\n```\n");
        let imported = finish_import(file, "pdf", text, notes, images)?;
        assert!(imported.notes.is_empty());
        let links = assets::references(&Buffer::new(&imported.text))?;
        assert_eq!(links.len(), 1);
        let path = format!("rabbit-assets/{}", links.iter().next().unwrap());
        assert!(
            imported
                .text
                .starts_with(&format!("扫描正文\n\n[{label}]({path})"))
        );
        assert!(imported.text.contains(&format!("\n\n![{label}]({path})")));
        assert!(imported.text.contains(&sample));
        assert!(imported.base(file).join(&path).is_file());
        Ok(())
    }

    #[test]
    fn unfinished_ocr_blocks_preserve_the_proof_but_never_publish_examples() -> Result<()> {
        let input = std::path::Path::new("扫描.pdf");
        let art = media::from_image(image::DynamicImage::new_rgba8(8, 8));
        let uri = art.data_uri()?;
        let sample = "rabbit-assets/image-example.png";
        for block in ["````rust\n```", "~~~", "<pre>", "<!--", "<SCRIPT>"] {
            let text = format!("# 正文\n\n{block}\n[核对扫描原图（第 2 页）]({sample})");
            let mut images = assets::ImportImages::default();
            let mut notes = vec![];
            let page = transcription(&text, 2, &uri, &mut images, &mut notes)?;
            let imported = finish_import(input, "pdf", page, notes, images)?;
            assert!(imported.text.starts_with("# 正文\n\n"));
            assert!(imported.text.contains(sample));
            let buf = Buffer::new(&imported.text);
            let links = assets::references(&buf)?;
            assert_eq!(links.len(), 1, "{}", imported.text);
            let name = links.iter().next().unwrap();
            assert_ne!(name, "image-example.png");
            let scratch = imported.resources.as_ref().unwrap();
            std::fs::write(scratch.path().join(sample), art.png()?)?;
            let output = tempfile::tempdir()?;
            imported
                .images(input)?
                .resolver()
                .copy_to(output.path(), &buf)?;
            assert!(output.path().join("rabbit-assets").join(name).is_file());
            assert!(!output.path().join(sample).exists());
        }
        Ok(())
    }

    #[test]
    fn a_mixed_pdf_keeps_proofs_visible_after_an_unclosed_text_layer_block() -> Result<()> {
        let input = std::path::Path::new("混排.pdf");
        let art = media::from_image(image::DynamicImage::new_rgba8(8, 8));
        let uri = art.data_uri()?;
        let sample = "rabbit-assets/image-example.png";
        for opener in ["<!--", "<pre>", "```", "~~~rust"] {
            let mut images = assets::ImportImages::default();
            let mut notes = vec![];
            let page = transcription("识别正文", 2, &uri, &mut images, &mut notes)?;
            let proof = page.lines().next_back().unwrap().to_owned();
            let text = markdown(vec![
                Row {
                    page: 1,
                    size: 11.,
                    spans: vec![(Role::Plain, format!("{opener}\n[示例]({sample})"))],
                    ..Default::default()
                },
                scan_row(2, page),
            ]);
            let imported = finish_import(input, "pdf", text.clone(), notes, images)?;
            assert_eq!(imported.text, format!("{proof}\n\n{text}"));
            let buf = Buffer::new(&imported.text);
            let links = assets::references(&buf)?;
            assert_eq!(links.len(), 1);
            let name = links.iter().next().unwrap();
            assert_ne!(name, "image-example.png");
            let output = tempfile::tempdir()?;
            imported
                .images(input)?
                .resolver()
                .copy_to(output.path(), &buf)?;
            assert!(output.path().join("rabbit-assets").join(name).is_file());
        }
        Ok(())
    }

    fn scan_row(page: u32, text: String) -> Row {
        Row {
            page,
            block: true,
            scanned: true,
            spans: vec![(Role::Plain, text)],
            ..Default::default()
        }
    }

    #[test]
    fn a_page_break_closing_yaml_cannot_hide_a_proof_even_for_a_reused_image() -> Result<()> {
        let input = std::path::Path::new("扫描.pdf");
        let art = media::from_image(image::DynamicImage::new_rgba8(8, 8));
        let uri = art.data_uri()?;
        let mut images = assets::ImportImages::default();
        let mut notes = vec![];
        let first = transcription(
            "---\n正文\n[示例](rabbit-assets/image-example.png)",
            1,
            &uri,
            &mut images,
            &mut notes,
        )?;
        let second = transcription("第二页", 2, &uri, &mut images, &mut notes)?;
        let proof = first.lines().next_back().unwrap().to_owned();
        let text = markdown(vec![scan_row(1, first), scan_row(2, second)]);
        let imported = finish_import(input, "pdf", text.clone(), notes, images)?;
        assert_eq!(imported.text, format!("{proof}\n\n{text}"));
        let links = assets::references(&Buffer::new(imported.text))?;
        assert_eq!(links.len(), 1);
        assert!(!links.contains("image-example.png"));
        Ok(())
    }

    #[test]
    fn proof_only_documents_retain_original_images() -> Result<()> {
        let mut images = assets::ImportImages::default();
        let mut notes = vec![];
        let art = media::from_image(image::DynamicImage::new_rgba8(8, 8));
        let uri = art.data_uri()?;
        let page = transcription("正文", 1, &uri, &mut images, &mut notes)?;
        let input = std::path::Path::new("扫描.pdf");
        let imported = finish_import(input, "pdf", page, notes, images)?;
        let output = tempfile::tempdir()?;
        let buf = Buffer::new(&imported.text);
        imported
            .images(input)?
            .resolver()
            .copy_to(output.path(), &buf)?;
        let links = assets::references(&buf)?;
        assert_eq!(links.len(), 1);
        let path = output
            .path()
            .join("rabbit-assets")
            .join(links.iter().next().unwrap());
        assert!(path.is_file());
        Ok(())
    }
}
