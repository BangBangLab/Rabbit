//! Multipage scans. Decode, orient, downsample and transcribe one page at a
//! time. Temporary proofs are copied to the user's folder only on Save As.
use super::{Imported, fax, read_pdf::ocr};
use crate::{assets, media};
use anyhow::{Context, Result, bail, ensure};
use image::{DynamicImage, GrayAlphaImage, GrayImage, RgbImage, RgbaImage, metadata::Orientation};
use std::{fmt::Write, io::Cursor};
use tiff::{
    ColorType,
    decoder::{Decoder, DecodingResult, Limits},
    tags::Tag,
};

type Tiff<'a> = Decoder<Cursor<&'a [u8]>>;

fn fax_page(d: &mut Tiff<'_>, data: &[u8], w: u32, h: u32, compression: u16) -> Result<Vec<u8>> {
    use hayro_ccitt::{DecodeSettings, EncodingMode};
    let offsets = d
        .find_tag_unsigned_vec::<usize>(Tag::StripOffsets)?
        .context("缺少扫描条带位置")?;
    let sizes = d
        .find_tag_unsigned_vec::<usize>(Tag::StripByteCounts)?
        .context("缺少扫描条带尺寸")?;
    let rows = d
        .find_tag_unsigned::<u32>(Tag::RowsPerStrip)?
        .unwrap_or(h)
        .min(h);
    ensure!(
        rows > 0 && sizes.len() == offsets.len() && sizes.len() == h.div_ceil(rows) as usize,
        "扫描条带数量错误"
    );
    let reverse = d.find_tag_unsigned::<u16>(Tag::FillOrder)? == Some(2);
    let black_is_one = d.get_tag_unsigned::<u16>(Tag::PhotometricInterpretation)? == 1;
    let options = d
        .find_tag_unsigned::<u32>(Tag::from_u16_exhaustive(292))?
        .unwrap_or_default();
    let mut gray = Vec::with_capacity(w as usize * h as usize);
    let mut left = h;
    let mut compressed = 0usize;
    for (pos, n) in offsets.into_iter().zip(sizes) {
        compressed = compressed.saturating_add(n);
        ensure!(compressed <= data.len(), "扫描条带重复或数据不完整");
        let strip = data
            .get(pos..pos.saturating_add(n))
            .context("扫描条带范围错误")?;
        let reversed;
        let strip = if reverse {
            reversed = strip.iter().map(|b| b.reverse_bits()).collect::<Vec<_>>();
            &reversed[..]
        } else {
            strip
        };
        let count = left.min(rows);
        let settings = DecodeSettings {
            columns: w,
            rows: count,
            encoding: match compression {
                4 => EncodingMode::Group4,
                3 if options & 1 != 0 => EncodingMode::Group3_2D,
                _ => EncodingMode::Group3_1D,
            },
            end_of_block: false,
            end_of_line: compression == 3,
            rows_are_byte_aligned: compression == 2,
            strict: false,
            cancel: None,
        };
        gray.extend(fax::decode(strip, w, black_is_one, &settings)?);
        left -= count;
    }
    Ok(gray)
}
fn unpack(bytes: &[u8], w: usize, h: usize, bits: usize) -> Result<Vec<u8>> {
    let stride = (w * bits).div_ceil(8);
    ensure!(bytes.len() == stride * h, "扫描页灰度数据不完整");
    let mask = (1u8 << bits) - 1;
    let mut pixels = Vec::with_capacity(w * h);
    for row in bytes.chunks_exact(stride) {
        for x in 0..w {
            let offset = x * bits;
            let v = (row[offset / 8] >> (8 - bits - offset % 8)) & mask;
            pixels.push(v * (255 / mask));
        }
    }
    Ok(pixels)
}
fn page(d: &mut Tiff<'_>, data: &[u8]) -> Result<media::Artwork> {
    let (w, h) = d.dimensions()?;
    ensure!(
        (1..=32768).contains(&w)
            && (1..=32768).contains(&h)
            && u64::from(w) * u64::from(h) <= 48_000_000,
        "单页扫描像素过多，请降低分辨率。"
    );
    let orientation = d
        .find_tag_unsigned::<u8>(Tag::Orientation)?
        .and_then(Orientation::from_exif)
        .unwrap_or(Orientation::NoTransforms);
    let color = d.colortype()?;
    let compression = d.find_tag_unsigned::<u16>(Tag::Compression)?.unwrap_or(1);
    let mut img = if color == ColorType::Gray(1)
        && matches!(compression, 2..=4)
        && d.find_tag_unsigned::<u32>(Tag::RowsPerStrip)?.is_some()
    {
        let gray = fax_page(d, data, w, h, compression)?;
        DynamicImage::ImageLuma8(GrayImage::from_raw(w, h, gray).context("传真图像不完整")?)
    } else {
        let v = match d.read_image()? {
            DecodingResult::U8(bytes) => bytes,
            DecodingResult::U16(words) => words.into_iter().map(|n| (n >> 8) as u8).collect(),
            _ => bail!("暂不支持浮点或有符号 TIFF 扫描页"),
        };
        match color {
            ColorType::Gray(b @ (1 | 2 | 4)) => DynamicImage::ImageLuma8(
                GrayImage::from_raw(w, h, unpack(&v, w as usize, h as usize, b as usize)?)
                    .context("灰度页不完整")?,
            ),
            ColorType::Gray(8 | 16) => {
                DynamicImage::ImageLuma8(GrayImage::from_raw(w, h, v).context("灰度页不完整")?)
            }
            ColorType::GrayA(8 | 16) => DynamicImage::ImageLumaA8(
                GrayAlphaImage::from_raw(w, h, v).context("灰度页不完整")?,
            ),
            ColorType::RGB(8 | 16) => {
                DynamicImage::ImageRgb8(RgbImage::from_raw(w, h, v).context("彩色页不完整")?)
            }
            ColorType::RGBA(8 | 16) => {
                DynamicImage::ImageRgba8(RgbaImage::from_raw(w, h, v).context("彩色页不完整")?)
            }
            ColorType::CMYK(8 | 16) => {
                let mut rgb = Vec::with_capacity(w as usize * h as usize * 3);
                for &[c, m, y, k] in v.as_chunks::<4>().0 {
                    rgb.extend(
                        [c, m, y]
                            .map(|a| ((255 - u16::from(a)) * (255 - u16::from(k)) / 255) as u8),
                    );
                }
                DynamicImage::ImageRgb8(RgbImage::from_raw(w, h, rgb).context("彩色页不完整")?)
            }
            _ => bail!("不支持的 TIFF 色彩类型 {color:?}"),
        }
    };
    img.apply_orientation(orientation);
    Ok(media::from_image(img))
}
pub(super) fn read(data: &[u8]) -> Result<Imported> {
    let mut limits = Limits::default();
    limits.decoding_buffer_size = 160 * 1024 * 1024;
    limits.intermediate_buffer_size = 96 * 1024 * 1024;
    let mut d = Decoder::new(Cursor::new(data))?.with_limits(limits);
    let dir = assets::scratch()?;
    let mut text = String::new();
    let mut notes = vec![];
    let mut total = 0usize;
    let mut pages = 0;
    let mut recognized = 0;
    let mut decoded = 0;
    loop {
        pages += 1;
        ensure!(pages <= 1024, "扫描文件超过 1024 页，请分卷导入。");
        match page(&mut d, data) {
            Ok(art) => {
                decoded += 1;
                let png = art.png()?;
                total += png.len();
                ensure!(total <= 512 * 1024 * 1024, "扫描件展开后过大，请分卷导入。");
                let path = assets::store_png(dir.path(), &png)?;
                match ocr::recognize(&art) {
                    Ok(md) => {
                        recognized += 1;
                        writeln!(
                            text,
                            "{}\n\n[核对扫描原图（第 {pages} 页）]({path})\n",
                            md.trim()
                        )?;
                    }
                    Err(err) => {
                        writeln!(text, "![扫描件（第 {pages} 页）]({path})\n")?;
                        if notes.len() < 8 {
                            notes.push(format!("第 {pages} 页保留为图片。{err}"));
                        }
                    }
                }
            }
            Err(err) => {
                writeln!(text, "> 第 {pages} 页未能读取，请核对原文件。\n")?;
                if notes.len() < 8 {
                    notes.push(format!("第 {pages} 页解码失败。{err}"));
                }
            }
        }
        ensure!(
            text.len() <= super::LAYOUT_LIMIT,
            "扫描文本过长，请分卷导入。"
        );
        if !d.more_images() {
            break;
        }
        d.next_image().context("无法继续读取 TIFF 页面")?;
    }
    ensure!(decoded > 0, "无法读取扫描文件。{}", notes.join(" "));
    notes.insert(0,format!("共 {pages} 页，在本机识别 {recognized} 页，{} 页保留为图片，{} 页未能读取。请核对识别结果。",decoded-recognized,pages-decoded));
    text.truncate(text.trim_end().len());
    text.push('\n');
    Ok(Imported {
        text,
        notes,
        resources: Some(dir),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn packed_rows_restart_at_byte_boundaries() {
        assert_eq!(
            unpack(&[0b01011111, 0b11000000], 3, 2, 1).unwrap(),
            [0, 255, 0, 255, 255, 0]
        );
        assert_eq!(unpack(&[0b00011011], 4, 1, 2).unwrap(), [0, 85, 170, 255]);
        assert!(unpack(&[0], 5, 1, 4).is_err());
    }
}
