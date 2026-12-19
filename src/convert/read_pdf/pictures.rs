//! Recover common PDF image XObjects without loading a PDF viewer.
use crate::media;
use anyhow::{Context, Result, bail, ensure};
use flate2::read::ZlibDecoder;
use lopdf::{Document, Object, Stream};
use std::io::Read;
mod codecs;

fn dimensions(s: &Stream) -> Result<(u32, u32)> {
    let w = u32::try_from(s.dict.get(b"Width")?.as_i64()?)?;
    let h = u32::try_from(s.dict.get(b"Height")?.as_i64()?)?;
    ensure!(
        w > 0 && h > 0 && w <= 16384 && h <= 16384 && u64::from(w) * u64::from(h) <= 16_000_000,
        "PDF 配图像素过多"
    );
    Ok((w, h))
}

fn bytes(s: &Stream, max: usize) -> Result<Vec<u8>> {
    let filters = s.filters().unwrap_or_default();
    let mut raw = vec![];
    match filters.as_slice() {
        [] => {
            ensure!(s.content.len() <= max, "图像大小异常");
            raw.extend_from_slice(&s.content);
        }
        [filter] if *filter == b"FlateDecode" || *filter == b"Fl" => {
            ZlibDecoder::new(s.content.as_slice())
                .take(max as u64 + 1)
                .read_to_end(&mut raw)?;
        }
        [b"RunLengthDecode" | b"RL"] => {
            let mut rest = s.content.as_slice();
            while let Some((&count, tail)) = rest.split_first() {
                if count == 128 {
                    break;
                }
                let n = if count < 128 {
                    1 + count as usize
                } else {
                    257 - count as usize
                };
                ensure!(raw.len() + n <= max, "图像行程编码过长");
                if count < 128 {
                    raw.extend_from_slice(tail.get(..n).context("图像行程编码不完整")?);
                    rest = &tail[n..];
                } else {
                    raw.resize(raw.len() + n, *tail.first().context("图像行程编码不完整")?);
                    rest = &tail[1..];
                }
            }
        }
        _ => bail!("未支持的 PDF 图片压缩格式"),
    }
    ensure!(raw.len() <= max, "图像数据超出声明范围");
    Ok(raw)
}
fn unpack(
    doc: &Document,
    s: &Stream,
    w: usize,
    h: usize,
    samples: usize,
    bits: usize,
) -> Result<Vec<u8>> {
    let row = (w * samples * bits).div_ceil(8);
    let channels = (samples * bits).div_ceil(8);
    let max = (row + 1) * h;
    let mut raw = bytes(s, max)?;
    let predictor = codecs::params(doc, s)
        .and_then(|d| d.get(b"Predictor").ok())
        .and_then(|n| n.as_i64().ok())
        .unwrap_or(1);
    if predictor <= 1 {
        ensure!(raw.len() == row * h, "配图数据长度不符");
        return Ok(raw);
    }
    if predictor == 2 {
        ensure!(
            bits == 8 && raw.len() == row * h,
            "TIFF 预测编码不受支持或配图数据长度不符"
        );
        for line in raw.chunks_exact_mut(row) {
            for i in channels..row {
                line[i] = line[i].wrapping_add(line[i - channels]);
            }
        }
        return Ok(raw);
    }
    ensure!(
        (10..=15).contains(&predictor) && raw.len() == max,
        "不支持的图片预测编码"
    );
    let mut data = vec![0u8; row * h];
    for (y, line) in raw.chunks_exact(row + 1).enumerate() {
        for x in 0..row {
            let p = y * row + x;
            let a = if x >= channels { data[p - channels] } else { 0 };
            let b = if y > 0 { data[p - row] } else { 0 };
            let c = if x >= channels && y > 0 {
                data[p - row - channels]
            } else {
                0
            };
            let delta = match line[0] {
                0 => 0,
                1 => a,
                2 => b,
                3 => ((u16::from(a) + u16::from(b)) / 2) as u8,
                4 => {
                    let p = i16::from(a) + i16::from(b) - i16::from(c);
                    let (da, db, dc) = (
                        (p - i16::from(a)).abs(),
                        (p - i16::from(b)).abs(),
                        (p - i16::from(c)).abs(),
                    );
                    if da <= db && da <= dc {
                        a
                    } else if db <= dc {
                        b
                    } else {
                        c
                    }
                }
                _ => bail!("无法还原 PNG 滤镜"),
            };
            data[p] = line[x + 1].wrapping_add(delta);
        }
    }
    Ok(data)
}

fn components(doc: &Document, value: &Object) -> Result<usize> {
    let color = doc.dereference(value)?.1;
    match color {
        Object::Name(name) => match name.as_slice() {
            b"DeviceGray" | b"G" => Ok(1),
            b"DeviceRGB" | b"RGB" => Ok(3),
            b"DeviceCMYK" | b"CMYK" => Ok(4),
            _ => bail!("无法还原 PDF 图片色彩空间"),
        },
        Object::Array(arr) if arr.len() >= 2 => match arr[0].as_name()? {
            b"ICCBased" => {
                let channels = doc
                    .dereference(&arr[1])?
                    .1
                    .as_stream()?
                    .dict
                    .get(b"N")?
                    .as_i64()?;
                ensure!(matches!(channels, 1 | 3 | 4), "无效的 ICC 通道数");
                Ok(channels as usize)
            }
            b"CalRGB" => Ok(3),
            b"CalGray" => Ok(1),
            _ => bail!("不支持的 PDF 图片色彩空间"),
        },
        _ => bail!("未知的图片色彩空间"),
    }
}

fn palette(doc: &Document, s: &Stream) -> Result<Option<(Vec<u8>, usize)>> {
    let Ok(cs) = s.dict.get(b"ColorSpace") else {
        return Ok(None);
    };
    let Object::Array(a) = doc.dereference(cs)?.1 else {
        return Ok(None);
    };
    if a.len() != 4 || !matches!(a[0].as_name()?, b"Indexed" | b"I") {
        return Ok(None);
    }
    let n = components(doc, &a[1])?;
    let max = a[2].as_i64()?;
    ensure!((0..=255).contains(&max), "无效的 PDF 调色板");
    let size = n * (max as usize + 1);
    let lookup = match doc.dereference(&a[3])?.1 {
        Object::String(data, _) => data.get(..size).context("PDF 调色板不完整")?.to_vec(),
        Object::Stream(table) => bytes(table, 1024)?,
        _ => bail!("PDF 调色板类型异常"),
    };
    ensure!(lookup.len() >= size, "PDF 调色板不完整");
    Ok(Some((lookup, n)))
}

// Sub-byte samples are packed high bit first. Every PDF row starts at
// a fresh byte even for odd image widths. Palette indices stay unscaled.
fn samples(
    doc: &Document,
    s: &Stream,
    w: usize,
    h: usize,
    channels: usize,
    indexed: bool,
) -> Result<Vec<u8>> {
    let bits = s
        .dict
        .get(b"BitsPerComponent")
        .and_then(Object::as_i64)
        .unwrap_or(1) as usize;
    ensure!(matches!(bits, 1 | 2 | 4 | 8 | 16), "不支持的 PDF 图像位深");
    let raw = unpack(doc, s, w, h, channels, bits)?;
    if bits == 8 {
        return Ok(raw);
    }
    if bits == 16 {
        return Ok(raw.iter().step_by(2).copied().collect());
    }
    let count = w * channels;
    let stride = (count * bits).div_ceil(8);
    let mut result = Vec::with_capacity(count * h);
    let mask = (1u8 << bits) - 1;
    let scale = if indexed { 1 } else { 255 / mask };
    for row in raw.chunks_exact(stride) {
        for i in 0..count {
            let k = i * bits;
            let v = (row[k / 8] >> (8 - bits - k % 8)) & mask;
            result.push(v * scale);
        }
    }
    Ok(result)
}
fn rgba(doc: &Document, s: &Stream, width: u32, height: u32) -> Result<Vec<u8>> {
    let (w, h) = (width as usize, height as usize);
    let palette = palette(doc, s)?;
    let filters = s.filters().unwrap_or_default();
    let channels = || components(doc, s.dict.get(b"ColorSpace")?);
    let (mut data, mut channels, interleaved_alpha) = match filters.as_slice() {
        [b"JBIG2Decode"] => (codecs::jbig2(doc, s, width, height)?, 1, false),
        [b"CCITTFaxDecode" | b"CCF"] => (codecs::fax(doc, s, width, height)?, 1, false),
        [b"JPXDecode"] => codecs::jpx(s, width, height, channels().ok())?,
        _ => {
            let channels = if palette.is_some()
                || s.dict
                    .get(b"ImageMask")
                    .and_then(Object::as_bool)
                    .unwrap_or(false)
            {
                1
            } else {
                channels()?
            };
            (
                samples(doc, s, w, h, channels, palette.is_some())?,
                channels,
                false,
            )
        }
    };
    ensure!(
        data.len() == w * h * (channels + usize::from(interleaved_alpha)),
        "图像像素数量不完整"
    );
    if let Some((values, count)) = palette {
        ensure!(
            channels == 1 && !interleaved_alpha,
            "图像调色板与通道不匹配"
        );
        let mut unpacked = Vec::with_capacity(w * h * count);
        let packed = matches!(
            filters.as_slice(),
            [b"JBIG2Decode" | b"CCITTFaxDecode" | b"CCF"]
        );
        for value in data {
            let index = if packed {
                usize::from(value != 0)
            } else {
                value as usize
            };
            let start = index * count;
            unpacked.extend_from_slice(values.get(start..start + count).context("超出调色板范围")?);
        }
        data = unpacked;
        channels = count;
    } else if let Ok(decode) = s.dict.get(b"Decode").and_then(Object::as_array)
        && decode.len() == channels * 2
    {
        for c in 0..channels {
            let (a, b) = (decode[c * 2].as_float()?, decode[c * 2 + 1].as_float()?);
            if a == 0. && b == 1. {
                continue;
            }
            for px in data[c..]
                .iter_mut()
                .step_by(channels + usize::from(interleaved_alpha))
            {
                *px = (255. * a + (b - a) * f32::from(*px))
                    .round()
                    .clamp(0., 255.) as u8;
            }
        }
    }
    let alpha = s
        .dict
        .get(b"SMask")
        .ok()
        .and_then(|obj| doc.dereference(obj).ok()?.1.as_stream().ok())
        .filter(|mask| dimensions(mask).ok() == Some((width, height)))
        .and_then(|mask| samples(doc, mask, w, h, 1, false).ok());
    let mut pixels = Vec::with_capacity(w * h * 4);
    for (i, src) in data
        .chunks_exact(channels + usize::from(interleaved_alpha))
        .enumerate()
    {
        let rgb = match &src[..channels] {
            [v] => [*v; 3],
            [r, g, b] => [*r, *g, *b],
            [c, m, y, k] => [*c, *m, *y].map(|v| 255 - v.saturating_add(*k)),
            _ => bail!("不支持的图片通道数"),
        };
        pixels.extend_from_slice(&rgb);
        pixels.push(
            alpha
                .as_ref()
                .map_or_else(|| src.get(channels).copied().unwrap_or(255), |a| a[i]),
        );
    }
    Ok(pixels)
}
pub(super) fn image(doc: &Document, s: &Stream) -> Result<String> {
    let (width, height) = dimensions(s)?;
    ensure!(s.content.len() <= 32 * 1024 * 1024, "图片超过 32 MiB");
    if s.filters()
        .is_ok_and(|filters| matches!(filters.as_slice(), [b"DCTDecode" | b"DCT"]))
    {
        let image = media::decode_picture(&s.content).context("无法解码内嵌 JPEG")?;
        return image.data_uri();
    }
    let pixels = rgba(doc, s, width, height)?;
    media::Artwork {
        pixels,
        width,
        height,
        size: [width as f32, height as f32],
        baseline: height as f32,
    }
    .data_uri()
}
#[cfg(test)]
mod tests {
    use super::*;
    use lopdf::dictionary;
    #[test]
    fn lossless_scanned_pages_preserve_all_pixels() -> Result<()> {
        // Throwaway stripes from libtiff, OpenJPEG and jbig2enc. An odd
        // width checks the padding boundary between successive bitmap rows.
        let doc = Document::new();
        let data: [(&str, &[u8], i64); 4] = [
            (
                "CCITTFaxDecode",
                include_bytes!("../../../tests/fixtures/stripes.group3"),
                0,
            ),
            (
                "CCITTFaxDecode",
                include_bytes!("../../../tests/fixtures/stripes.group4"),
                -1,
            ),
            (
                "JPXDecode",
                include_bytes!("../../../tests/fixtures/stripes.jp2"),
                0,
            ),
            (
                "JBIG2Decode",
                include_bytes!("../../../tests/fixtures/stripes.jb2"),
                0,
            ),
        ];
        for (filter, bytes, k) in data {
            let s = Stream::new(
                dictionary! {
                    "Filter"=>filter,"Width"=>23,"Height"=>7,"ColorSpace"=>"DeviceGray",
                    "DecodeParms"=>vec![Object::Dictionary(dictionary!{"K"=>k,"Columns"=>23,"Rows"=>7,"BlackIs1"=>true,"EndOfLine"=>k==0})],
                },
                bytes.to_vec(),
            );
            let pixels = rgba(&doc, &s, 23, 7)?;
            for (i, &pixel) in pixels.as_chunks::<4>().0.iter().enumerate() {
                let v = if (i % 23 + i / 23) % 5 < 2 { 0 } else { 255 };
                assert_eq!(pixel, [v, v, v, 255], "{filter} K={k} pixel {i}");
            }
        }
        Ok(())
    }

    #[test]
    fn packed_gray_inversion_and_indexed_palette() -> Result<()> {
        let doc = Document::new();
        let s = Stream::new(
            dictionary! {
                "BitsPerComponent"=>1,"ColorSpace"=>"DeviceGray","Decode"=>vec![1.into(),0.into()]
            },
            vec![0b10100000, 0b01000000],
        );
        let actual = rgba(&doc, &s, 3, 2)?;
        assert_eq!(
            actual.iter().step_by(4).copied().collect::<Vec<_>>(),
            [0, 255, 0, 255, 0, 255]
        );
        let palette = Object::String(
            vec![255, 0, 0, 0, 255, 0, 0, 0, 255, 0, 0, 0],
            lopdf::StringFormat::Hexadecimal,
        );
        let s = Stream::new(
            dictionary! {
                "BitsPerComponent"=>2,"ColorSpace"=>vec!["Indexed".into(),"DeviceRGB".into(),3.into(),palette]
            },
            vec![0b00011011],
        );
        assert_eq!(
            rgba(&doc, &s, 3, 1)?,
            [255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255]
        );
        Ok(())
    }
}
