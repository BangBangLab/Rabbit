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
    if let Some(root) = std::env::var_os("RABBIT_MODEL_DIR") {
        return Ok(root.into());
    }
    let exe = std::env::current_exe()?;
    let root = exe.parent().context("找不到安装目录")?.join("models");
    if root.is_dir() {
        return Ok(root);
    }
    // Cargo builds live beneath target/. Installed copies use their own
    // adjacent models directory and never load a model from a document.
    for dir in exe.ancestors().take(9) {
        if dir.file_name().is_some_and(|s| s == "target")
            && let Some(parent) = dir.parent()
            && parent.join("Cargo.toml").is_file()
            && parent.join("models").is_dir()
        {
            return Ok(parent.join("models"));
        }
    }
    anyhow::bail!("没有找到离线文字识别模型。请将便携包内的 models 文件夹放在 Rabbit.exe 旁边。")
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

pub(super) fn scanned_pages(
    rows: &mut [Row],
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
        let Some((_, uri)) = src.split_once("](data:image/png;base64,") else {
            continue;
        };
        let Some(encoded) = uri.strip_suffix(')') else {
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
                let mut page = text.trim_end().to_owned();
                page.push_str(&format!(
                    "\n\n![核对扫描原图（第 {} 页）](data:image/png;base64,{encoded})",
                    row.page
                ));
                *src = page;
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
