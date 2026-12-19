//! Decode bounded scan images into interleaved samples. The PDF image
//! dictionary is authoritative for dimensions, including padded fax rows.
use anyhow::{Context, Result, ensure};
use lopdf::{Dictionary, Document, Object, Stream};

pub(super) fn params<'a>(doc: &'a Document, stream: &'a Stream) -> Option<&'a Dictionary> {
    let value = doc
        .dereference(stream.dict.get(b"DecodeParms").ok()?)
        .ok()?
        .1;
    if let Object::Array(items) = value {
        doc.dereference(items.last()?).ok()?.1.as_dict().ok()
    } else {
        value.as_dict().ok()
    }
}

pub(super) fn fax(doc: &Document, s: &Stream, w: u32, h: u32) -> Result<Vec<u8>> {
    use hayro_ccitt::{DecodeSettings, EncodingMode};
    let dict = params(doc, s);
    let get = |key: &[u8]| dict?.get(key).ok();
    let flag = |key: &[u8], fallback| get(key).and_then(|o| o.as_bool().ok()).unwrap_or(fallback);
    let k = get(b"K").and_then(|v| v.as_i64().ok()).unwrap_or(0);
    let columns = get(b"Columns")
        .and_then(|n| n.as_i64().ok())
        .and_then(|n| u32::try_from(n).ok())
        .unwrap_or(w);
    ensure!((w..=w + 64).contains(&columns), "传真图像的列数与宽度不符");
    let settings = DecodeSettings {
        columns,
        rows: h,
        encoding: match k.cmp(&0) {
            std::cmp::Ordering::Less => EncodingMode::Group4,
            std::cmp::Ordering::Equal => EncodingMode::Group3_1D,
            std::cmp::Ordering::Greater => EncodingMode::Group3_2D,
        },
        end_of_block: flag(b"EndOfBlock", true),
        end_of_line: flag(b"EndOfLine", false),
        rows_are_byte_aligned: flag(b"EncodedByteAlign", false),
        strict: false,
        cancel: None,
    };
    crate::convert::fax::decode(&s.content, w, flag(b"BlackIs1", false), &settings)
}

pub(super) fn jbig2(doc: &Document, s: &Stream, w: u32, h: u32) -> Result<Vec<u8>> {
    let settings = hayro_jbig2::DecodeSettings {
        memory_limit: Some(128 * 1024 * 1024),
        ..Default::default()
    };
    let globals = if let Some(g) = params(doc, s).and_then(|d| d.get(b"JBIG2Globals").ok()) {
        let stream = doc.dereference(g)?.1.as_stream()?;
        let data = super::bytes(stream, 16 * 1024 * 1024)?;
        Some(hayro_jbig2::Globals::new(&data, &settings)?)
    } else {
        None
    };
    let image = hayro_jbig2::Page::new_embedded(&s.content, globals.as_ref(), &settings)?;
    ensure!(
        (image.width(), image.height()) == (w, h),
        "JBIG2 图像尺寸不符"
    );
    let bitmap = image.decode()?;
    ensure!(
        (bitmap.width(), bitmap.height()) == (w, h),
        "JBIG2 像素数异常"
    );
    bitmap.data_u8().ok().context("JBIG2 解码已取消")
}

pub(super) fn jpx(
    s: &Stream,
    w: u32,
    h: u32,
    colors: Option<usize>,
) -> Result<(Vec<u8>, usize, bool)> {
    use hayro_jpeg2000::{DecodeSettings, DecoderContext, Image};
    let settings = DecodeSettings::default();
    let image = colors
        .and_then(|n| Image::from_codestream(&s.content, n as u8, &settings).ok())
        .or_else(|| Image::new(&s.content, &settings).ok())
        .context("JPEG 2000 图像无效")?;
    ensure!(
        (image.width(), image.height()) == (w, h),
        "JPEG 2000 图像尺寸不符"
    );
    let channels = image.color_space().num_channels() as usize;
    ensure!(matches!(channels, 1 | 3 | 4), "不支持此 JPEG 2000 色彩空间");
    let mut context = DecoderContext::default();
    let decoded = image.decode(&mut context)?;
    ensure!(
        decoded.components().len() == channels + usize::from(image.has_alpha()),
        "JPEG 2000 通道数量无效"
    );
    let bytes = decoded.data_u8().ok().context("JPEG 2000 解码已取消")?;
    Ok((bytes, channels, image.has_alpha()))
}
