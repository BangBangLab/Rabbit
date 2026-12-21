//! Native media pipeline. The editor, PDF and Office writers share exactly
//! the same renderer. Nothing here invokes a browser, process or network.
use anyhow::{Context, Result, anyhow, bail, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
use image::{ImageDecoder, ImageEncoder};
use resvg::{tiny_skia, usvg};
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

pub struct Artwork {
    /// Straight RGBA, in physical pixels.
    pub pixels: Vec<u8>,
    pub width: u32,
    pub height: u32,
    /// Natural size in 96-dpi logical points.
    pub size: [f32; 2],
    pub baseline: f32,
}
impl Artwork {
    pub fn png(&self) -> Result<Vec<u8>> {
        let mut out = vec![];
        image::codecs::png::PngEncoder::new(&mut out).write_image(
            &self.pixels,
            self.width,
            self.height,
            image::ExtendedColorType::Rgba8,
        )?;
        Ok(out)
    }
    pub fn data_uri(&self) -> Result<String> {
        Ok(format!(
            "data:image/png;base64,{}",
            STANDARD.encode(self.png()?)
        ))
    }
    /// Keep the diagram or formula editable in formats that only understand
    /// PNG. Standard viewers ignore this UTF-8 metadata chunk.
    pub fn editable_png(&self, markdown: &str) -> Result<Vec<u8>> {
        let mut out = vec![];
        {
            let mut encoder = png::Encoder::new(&mut out, self.width, self.height);
            encoder.set_color(png::ColorType::Rgba);
            encoder.set_depth(png::BitDepth::Eight);
            encoder.set_compression(png::Compression::Fast);
            encoder.add_itxt_chunk("Rabbit.Markdown".into(), markdown.to_owned())?;
            let mut writer = encoder.write_header()?;
            writer.write_image_data(&self.pixels)?;
        }
        Ok(out)
    }
    pub fn editable_uri(&self, markdown: &str) -> Result<String> {
        Ok(format!(
            "data:image/png;base64,{}",
            STANDARD.encode(self.editable_png(markdown)?)
        ))
    }
}
pub fn diagram_markup(code: &str) -> String {
    format!("```mermaid\n{}\n```", code.trim_end())
}
pub fn openui_markup(code: &str) -> String {
    format!("```openui\n{}\n```", code.trim_end())
}
pub fn math_markup(tex: &str, display: bool) -> String {
    if display {
        format!("$$\n{}\n$$", tex.trim())
    } else {
        format!("${}$", tex.trim())
    }
}
pub fn embedded_markup(bytes: &[u8]) -> Option<String> {
    if !bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        return None;
    }
    let reader = png::Decoder::new(Cursor::new(bytes)).read_info().ok()?;
    let chunk = reader
        .info()
        .utf8_text
        .iter()
        .find(|chunk| chunk.keyword == "Rabbit.Markdown" && !chunk.compressed)?;
    let s = chunk.get_text().ok()?;
    valid_markup(s)
}
pub fn valid_markup(s: String) -> Option<String> {
    if s.len() > 100 * 1024 || s.contains('\0') {
        return None;
    }
    if let Some(body) = s
        .strip_prefix("```mermaid\n")
        .or_else(|| s.strip_prefix("```openui\n"))
        .or_else(|| s.strip_prefix("```openui-lang\n"))
        .and_then(|x| x.strip_suffix("\n```"))
    {
        if body.lines().any(|l| l.trim_start().starts_with("```")) {
            return None;
        }
        return Some(s);
    }
    if s.starts_with('$')
        && let [mark] = crate::syntax::math_marks(&s).as_slice()
        && mark.whole == (0..s.len())
        && !s[mark.inner.clone()]
            .lines()
            .any(|l| l.trim_start().starts_with("```"))
    {
        return Some(s);
    }
    None
}

#[derive(Clone, Copy, Debug)]
pub enum Face {
    Body,
    Bold,
    Mono,
    Latin,
    LatinBold,
    Symbols,
}
pub fn font_path(face: Face) -> Option<PathBuf> {
    // Portable archives ship two unmodified OFL fonts, including on machines
    // where the language pack for Chinese has never been installed.
    let bundled = match face {
        Face::Body => Some("NotoSansCJKsc-Regular.otf"),
        Face::Bold => Some("NotoSansCJKsc-Bold.otf"),
        _ => None,
    };
    if let Some(name) = bundled
        && let Some(root) = crate::resources::fonts()
    {
        let path = root.join(name);
        if path.is_file() {
            return Some(path);
        }
    }
    let windows = std::env::var_os("WINDIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("C:/Windows"))
        .join("Fonts");
    let choices: &[&str] = match face {
        Face::Body => &[
            "msyh.ttc",
            "Deng.ttf",
            "simhei.ttf",
            "simsun.ttc",
            "msgothic.ttc",
            "malgun.ttf",
            "/System/Library/Fonts/PingFang.ttc",
            "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
            "/usr/share/fonts/truetype/wqy/wqy-microhei.ttc",
            "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
            "segoeui.ttf",
        ],
        Face::Bold => &[
            "msyhbd.ttc",
            "Dengb.ttf",
            "simhei.ttf",
            "malgunbd.ttf",
            "/System/Library/Fonts/PingFang.ttc",
            "/usr/share/fonts/opentype/noto/NotoSansCJK-Bold.ttc",
            "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf",
            "segoeuib.ttf",
        ],
        Face::Symbols => &[
            "seguisym.ttf",
            "/System/Library/Fonts/Apple Symbols.ttf",
            "/usr/share/fonts/truetype/noto/NotoSansSymbols2-Regular.ttf",
            "/usr/share/fonts/truetype/noto/NotoSansSymbols-Regular.ttf",
        ],
        Face::Mono => &[
            "CascadiaMono.ttf",
            "consola.ttf",
            "cour.ttf",
            "/System/Library/Fonts/Menlo.ttc",
            "/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf",
        ],
        Face::Latin => &[
            "segoeui.ttf",
            "arial.ttf",
            "/System/Library/Fonts/Helvetica.ttc",
            "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
        ],
        Face::LatinBold => &[
            "seguisb.ttf",
            "segoeuib.ttf",
            "arialbd.ttf",
            "/System/Library/Fonts/Helvetica.ttc",
            "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf",
        ],
    };
    choices
        .iter()
        .map(|name| {
            if name.starts_with('/') {
                PathBuf::from(name)
            } else {
                windows.join(name)
            }
        })
        .find(|p| p.is_absolute() && p.is_file())
}
pub fn font_data(face: Face) -> Option<Vec<u8>> {
    std::fs::read(font_path(face)?).ok()
}
/// The UI, equation renderer, document previews and export jobs can coexist.
/// Share immutable font bytes (including large CJK collections) across them.
pub fn shared_font(face: Face) -> Option<&'static Arc<Vec<u8>>> {
    static FONTS: [OnceLock<Option<Arc<Vec<u8>>>>; 6] = [const { OnceLock::new() }; 6];
    FONTS[face as usize]
        .get_or_init(|| font_data(face).map(Arc::new))
        .as_ref()
}
fn font_db() -> Arc<usvg::fontdb::Database> {
    static DB: OnceLock<Arc<usvg::fontdb::Database>> = OnceLock::new();
    DB.get_or_init(|| {
        let mut db = usvg::fontdb::Database::new();
        for face in [Face::Body, Face::Bold, Face::Latin, Face::Mono] {
            if let Some(data) = shared_font(face) {
                let _ = db.load_font_source(usvg::fontdb::Source::Binary(data.clone()));
            }
        }
        if db.faces().next().is_none() {
            db.load_system_fonts();
        }
        let family = db
            .faces()
            .next()
            .and_then(|f| f.families.first())
            .map(|f| f.0.clone());
        if let Some(name) = family {
            db.set_sans_serif_family(name.clone());
            db.set_serif_family(name);
        }
        Arc::new(db)
    })
    .clone()
}

pub fn vector(svg: &str) -> Result<usvg::Tree> {
    ensure!(svg.len() <= 16 * 1024 * 1024, "图像过大");
    let mut opt = usvg::Options {
        font_family: "sans-serif".into(),
        ..Default::default()
    };
    opt.image_href_resolver.resolve_string = Box::new(|_, _| None);
    opt.image_href_resolver.resolve_data = Box::new(|_, _, _| None);
    if svg.contains("<text") || svg.contains("<tspan") {
        opt.fontdb = font_db();
    }
    let tree = usvg::Tree::from_str(svg, &opt).context("无法解析 SVG")?;
    let w = tree.size().width();
    let h = tree.size().height();
    ensure!(
        w.is_finite() && h.is_finite() && w > 0. && h > 0.,
        "图像尺寸无效"
    );
    Ok(tree)
}
pub fn svg(svg: &str, scale: f32) -> Result<Artwork> {
    let tree = vector(svg)?;
    let w = tree.size().width();
    let h = tree.size().height();
    let scale = scale
        .min(4800. / w)
        .min(4800. / h)
        .min((12_000_000. / (w * h)).sqrt());
    let width = (w * scale).ceil().max(1.) as u32;
    let height = (h * scale).ceil().max(1.) as u32;
    let mut canvas = tiny_skia::Pixmap::new(width, height).context("图像内存不足")?;
    resvg::render(
        &tree,
        tiny_skia::Transform::from_scale(scale, scale),
        &mut canvas.as_mut(),
    );
    let mut pixels = canvas.take();
    for px in pixels.as_chunks_mut::<4>().0 {
        let a = px[3] as u16;
        if a != 0 && a < 255 {
            for c in &mut px[..3] {
                *c = (((*c as u16) * 255 + a / 2) / a).min(255) as u8;
            }
        }
    }
    Ok(Artwork {
        pixels,
        width,
        height,
        size: [w, h],
        baseline: h,
    })
}

pub fn math_svg(tex: &str, display: bool, dark: bool) -> Result<(String, f32)> {
    use latex_rust::{Color, Dim, MathFont, MathStyle, SvgOptions};
    fn fallback() -> Option<&'static MathFont> {
        static FACE: OnceLock<Option<MathFont>> = OnceLock::new();
        FACE.get_or_init(|| MathFont::from_bytes(shared_font(Face::Body)?).ok())
            .as_ref()
    }
    static FONT: OnceLock<Option<MathFont>> = OnceLock::new();
    let font = FONT
        .get_or_init(|| Some(MathFont::stix_two_math().ok()?.with_svg_fallback(fallback)))
        .as_ref()
        .context("数学字体加载失败")?;
    ensure!(
        tex.len() <= 24 * 1024 && !tex.trim().is_empty(),
        "公式过长或为空"
    );
    let options = SvgOptions {
        font_size_pt: Dim::from_i64(if display { 16 } else { 13 }),
        color: if dark {
            Color::rgb(230, 234, 247)
        } else {
            Color::rgb(35, 44, 67)
        },
        display,
    };
    let ast = latex_rust::parse(tex.trim()).map_err(|e| anyhow!("公式语法有误：{e}"))?;
    let tree = latex_rust::layout_with_em_size_pt(
        &ast,
        font,
        if display {
            MathStyle::Display
        } else {
            MathStyle::Text
        },
        &options.font_size_pt,
    )
    .map_err(|e| anyhow!("无法排版公式：{e}"))?;
    let image =
        latex_rust::render_svg_with_metrics(&tree, font, &options).map_err(|e| anyhow!("{e}"))?;
    Ok((
        image.svg,
        f32::from_bits(image.baseline_pt.to_ieee32_bits()) * 96. / 72.,
    ))
}
pub fn formula(tex: &str, display: bool, dark: bool) -> Result<Artwork> {
    let (source, baseline) = math_svg(tex, display, dark)?;
    let mut out = svg(&source, 3.25)?;
    out.baseline = baseline.clamp(0., out.size[1]);
    Ok(out)
}
pub fn mermaid_svg(source: &str, dark: bool) -> Result<String> {
    ensure!(
        source.len() <= 96 * 1024 && source.lines().count() <= 1500,
        "图表过大，请拆成多个图表"
    );
    let mut theme = if dark {
        mermaid_svg::Theme::dark()
    } else {
        mermaid_svg::Theme::default_theme()
    };
    theme.flow_node_fill = if dark { "#353451" } else { "#F0EFFF" }.into();
    theme.flow_node_stroke = if dark { "#A69BF7" } else { "#9082EB" }.into();
    theme.flow_edge_stroke = if dark { "#AFAACD" } else { "#817CA5" }.into();
    theme.flow_label_bg = if dark { "#222330" } else { "#FFFFFF" }.into();
    theme.fg = if dark { "#EEF0FC" } else { "#383457" }.into();
    theme.actor_fill = theme.flow_node_fill.clone();
    theme.actor_stroke = theme.flow_node_stroke.clone();
    theme.arrow_stroke = theme.flow_edge_stroke.clone();
    let theme = theme
        .with_font("Microsoft YaHei, PingFang SC, Noto Sans CJK SC, sans-serif")
        .with_font_size(15.);
    mermaid_svg::render_with(source.trim(), &theme).map_err(|e| anyhow!("图表语法有误：{e}"))
}
pub fn diagram(source: &str, dark: bool) -> Result<Artwork> {
    svg(&mermaid_svg(source, dark)?, 2.4)
}
pub fn openui_svg(source: &str, dark: bool) -> Result<String> {
    crate::openui::render_svg(source, dark)
}
pub fn openui(source: &str, dark: bool) -> Result<Artwork> {
    svg(&openui_svg(source, dark)?, 2.0)
}

pub fn image_bytes(url: &str, base: &Path) -> Result<Vec<u8>> {
    if let Some(uri) = url.strip_prefix("data:image/") {
        let (mime, data) = uri.split_once(";base64,").context("仅支持 Base64 图片")?;
        ensure!(
            matches!(
                mime,
                "jpeg" | "jpg" | "png" | "webp" | "gif" | "svg+xml" | "bmp"
            ),
            "不支持的图片格式"
        );
        ensure!(data.len() < 48 * 1024 * 1024, "图片过大");
        return Ok(STANDARD.decode(data)?);
    }
    let relative = relative_image(url)?;
    let base = base.canonicalize().context("找不到图片目录")?;
    let path = base
        .join(relative)
        .canonicalize()
        .context("找不到图片文件")?;
    ensure!(path.starts_with(&base), "只读取文档目录内的图片");
    read_picture(&path)
}

/// Convert a Markdown URL, including escaped spaces and fragments, to a
/// portable relative path. A path chosen through a native file dialog does
/// not undergo URL decoding.
pub(crate) fn relative_image(url: &str) -> Result<String> {
    let url =
        percent_encoding::percent_decode_str(url.split(['?', '#']).next().unwrap_or_default())
            .decode_utf8()
            .context("图片路径编码无效")?;
    if url.contains("://") || url.starts_with(['/', '\\']) {
        bail!("为保护隐私，不自动加载远程图片");
    }
    let path = Path::new(url.as_ref());
    ensure!(
        !path.is_absolute()
            && !url.contains(':')
            && !url.chars().any(char::is_control)
            && !url.split(['/', '\\']).any(|part| part == ".."),
        "请使用文档目录中的图片"
    );
    let mut parts = Vec::new();
    for part in url
        .split(['/', '\\'])
        .filter(|p| !p.is_empty() && *p != ".")
    {
        ensure!(portable_component(part), "路径包含不可用的文件名。");
        parts.push(part);
    }
    ensure!(
        !parts.is_empty() && !url.ends_with(['/', '\\']),
        "配图文件名为空。"
    );
    Ok(parts.join("/"))
}

pub(crate) fn portable_component(name: &str) -> bool {
    if name.is_empty()
        || name.ends_with([' ', '.'])
        || name.chars().any(char::is_control)
        || name.contains(['/', '\\', ':', '*', '?', '"', '<', '>', '|'])
    {
        return false;
    }
    let stem = name
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end()
        .to_ascii_lowercase();
    !matches!(
        stem.as_str(),
        "con" | "prn" | "aux" | "nul" | "conin$" | "conout$"
    ) && !stem
        .strip_prefix("com")
        .or_else(|| stem.strip_prefix("lpt"))
        .is_some_and(|s| {
            s.chars().count() == 1
                && s.contains(|c: char| c.is_ascii_digit() || matches!(c, '¹' | '²' | '³'))
        })
}

pub(crate) const MAX_PICTURE: u64 = 32 * 1024 * 1024;

fn read_picture(path: &Path) -> Result<Vec<u8>> {
    use std::io::Read;
    let file = std::fs::File::open(path)?;
    let meta = file.metadata()?;
    ensure!(
        meta.is_file() && meta.len() <= MAX_PICTURE,
        "不是文件或图片超过 32 MiB"
    );
    let mut data = Vec::with_capacity(meta.len() as usize);
    file.take(MAX_PICTURE + 1).read_to_end(&mut data)?;
    ensure!(data.len() as u64 == meta.len(), "配图在读取期间发生变化。");
    Ok(data)
}
pub fn local_picture(path: &Path) -> Result<Artwork> {
    decode_picture(&read_picture(path)?)
}
pub fn picture<'a>(url: &str, base: impl Into<crate::assets::Resolver<'a>>) -> Result<Artwork> {
    let bytes = image_bytes(url, base.into().directory(url))?;
    decode_picture(&bytes)
}
pub fn decode_picture(bytes: &[u8]) -> Result<Artwork> {
    if let Ok(s) = std::str::from_utf8(bytes)
        && s.contains("<svg")
    {
        return svg(s, 1.8);
    }
    let mut reader = image::ImageReader::new(Cursor::new(bytes)).with_guessed_format()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(16384);
    limits.max_image_height = Some(16384);
    limits.max_alloc = Some(160 * 1024 * 1024);
    reader.limits(limits);
    let mut decoder = reader.into_decoder().context("无法读取图片")?;
    ensure!(
        decoder.total_bytes() <= 160 * 1024 * 1024,
        "图片展开后过大。"
    );
    let orientation = decoder
        .orientation()
        .unwrap_or(image::metadata::Orientation::NoTransforms);
    let mut img = image::DynamicImage::from_decoder(decoder).context("无法读取图片")?;
    img.apply_orientation(orientation);
    Ok(from_image(img))
}
pub(crate) fn from_image(img: image::DynamicImage) -> Artwork {
    let size = [img.width() as f32, img.height() as f32];
    let img = if img.width() > 3000 || img.height() > 3000 {
        img.thumbnail(3000, 3000)
    } else {
        img
    };
    let (width, height) = (img.width(), img.height());
    Artwork {
        width,
        height,
        size,
        baseline: size[1],
        pixels: img.into_rgba8().into_raw(),
    }
}
