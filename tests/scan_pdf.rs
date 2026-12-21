//! Build a scanner-style PDF from first principles. It has no Rabbit
//! structural metadata and does not use our PDF writer.
use anyhow::Result;
use image::{RgbImage, imageops};
use lopdf::{Dictionary, Document, Object, ObjectId, Stream, dictionary};
use rabbit_markdown::convert::pdf::{PdfImport, PdfMode, PdfSource};
use rabbit_markdown::{convert, media};
use std::fmt::Write;

fn scan(text: &str) -> Result<RgbImage> {
    let art = media::svg(
        &format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="920" height="510">
        <rect width="920" height="510" fill="white"/>
        <g fill="black" font-family="Microsoft YaHei, Noto Sans CJK SC, sans-serif">
        <text x="60" y="100" font-size="52">项目工作记录</text>
        <text x="60" y="210" font-size="37">请在周五之前提交报告。</text>
        <text x="60" y="295" font-size="37">会议室编号 {text}</text>
        <text x="60" y="383" font-size="37">Rabbit Markdown</text>
        </g></svg>"#
        ),
        1.,
    )?;
    Ok(image::load_from_memory(&art.png()?)?.to_rgb8())
}
fn add_scan(
    doc: &mut Document,
    pages: ObjectId,
    image: RgbImage,
    rotate: bool,
) -> Result<ObjectId> {
    let image = if rotate {
        imageops::rotate270(&image)
    } else {
        image
    };
    let (width, height) = image.dimensions();
    let mut resources = Dictionary::new();
    let mut commands = String::new();
    let tile = if rotate { width } else { width / 10 };
    for i in (0..width / tile).rev() {
        let name = format!("X{i}");
        let chunk = imageops::crop_imm(&image, i * tile, 0, tile, height)
            .to_image()
            .into_raw();
        let mut stream = Stream::new(
            dictionary! {
                "Type"=>"XObject","Subtype"=>"Image","ColorSpace"=>"DeviceRGB",
                "BitsPerComponent"=>8,"Width"=>i64::from(tile),"Height"=>i64::from(height)
            },
            chunk,
        );
        stream.compress()?;
        resources.set(name.as_str(), doc.add_object(stream));
        writeln!(
            commands,
            "q {tile} 0 0 {height} {} 0 cm /{name} Do Q",
            i * tile
        )?;
    }
    let content = doc.add_object(Stream::new(Dictionary::new(), commands.into_bytes()));
    Ok(doc.add_object(dictionary!{
        "Type"=>"Page","Parent"=>pages,"MediaBox"=>vec![0.into(),0.into(),i64::from(width).into(),i64::from(height).into()],
        "Rotate"=>if rotate {90i64}else{0i64},
        "Resources"=>dictionary!{"XObject"=>resources},"Contents"=>content
    }))
}
fn plain(doc: &mut Document, pages: ObjectId, text: &str) -> ObjectId {
    let font =
        doc.add_object(dictionary! {"Type"=>"Font","Subtype"=>"Type1","BaseFont"=>"Helvetica"});
    let stream = format!("BT /F 16 Tf 32 300 Td ({text}) Tj ET");
    let content = doc.add_object(Stream::new(Dictionary::new(), stream.into_bytes()));
    doc.add_object(dictionary! {
        "Type"=>"Page","Parent"=>pages,"MediaBox"=>vec![0.into(),0.into(),500.into(),400.into()],
        "Resources"=>dictionary!{"Font"=>dictionary!{"F"=>font}},"Contents"=>content
    })
}
fn save(mut doc: Document, pages: ObjectId, kids: Vec<ObjectId>) -> Result<Vec<u8>> {
    let count = kids.len() as i64;
    let kids = kids.into_iter().map(Object::Reference).collect::<Vec<_>>();
    doc.objects.insert(
        pages,
        dictionary! {"Type"=>"Pages","Kids"=>kids,"Count"=>count}.into(),
    );
    let root = doc.add_object(dictionary! {"Type"=>"Catalog","Pages"=>pages});
    doc.trailer.set("Root", root);
    let mut bytes = vec![];
    doc.save_to(&mut bytes)?;
    Ok(bytes)
}

#[test]
fn a_blank_page_is_reported_by_its_original_number_and_cancel_is_sticky() -> Result<()> {
    use rabbit_markdown::convert::pdf::{PdfProgress, PdfStage};
    let mut doc = Document::with_version("1.5");
    let pages = doc.new_object_id();
    let kids = ["Skip", "Hello", "", "End"]
        .map(|s| plain(&mut doc, pages, s))
        .to_vec();
    let input = save(doc, pages, kids)?;
    let root = tempfile::tempdir()?;
    let path = root.path().join("pages.pdf");
    std::fs::write(&path, input)?;
    let opts = PdfImport {
        pages: "2-4".into(),
        mode: PdfMode::Text,
    };
    let p = PdfProgress::default();
    p.clone().cancel();
    assert!(
        PdfSource::open(&path)?
            .import_with_progress(&path, &opts, &p)
            .is_err()
    );
    assert_eq!(p.stage(), PdfStage::Cancelled);
    let p = PdfProgress::default();
    let data = PdfSource::open(&path)?.import_with_progress(&path, &opts, &p)?;
    assert_eq!(p.stage(), PdfStage::Finishing);
    assert!(data.notes[0].contains("第 3 页"), "{:?}", data.notes);
    assert!(
        data.text.contains("Hello") && data.text.contains("End") && !data.text.contains("Skip")
    );
    Ok(())
}

#[test]
fn an_opened_pdf_keeps_its_images_with_an_extensionless_import_path() -> Result<()> {
    use rabbit_markdown::{assets, buffer::Buffer};
    let mut doc = Document::with_version("1.5");
    let pages = doc.new_object_id();
    let page = add_scan(&mut doc, pages, RgbImage::new(96, 96), true)?;
    let root = tempfile::tempdir()?;
    let source = root.path().join("scan.pdf");
    std::fs::write(&source, save(doc, pages, vec![page])?)?;
    let alias = root.path().join("无扩展名");
    let imported = PdfSource::open(&source)?.import(
        &alias,
        &PdfImport {
            mode: PdfMode::Text,
            ..Default::default()
        },
    )?;
    assert!(!imported.text.contains("data:image/"));
    let links = assets::references(&Buffer::new(&imported.text))?;
    assert_eq!(links.len(), 1);
    let name = links.iter().next().unwrap();
    assert!(
        imported
            .base(&alias)
            .join("rabbit-assets")
            .join(name)
            .is_file()
    );
    Ok(())
}

#[test]
fn tiled_and_rotated_pages_are_recovered_in_order_once() -> Result<()> {
    if !cfg!(windows) && media::font_path(media::Face::Body).is_none() {
        return Ok(());
    }
    let mut doc = Document::with_version("1.5");
    let pages = doc.new_object_id();
    let kids = vec![
        plain(&mut doc, pages, "First page"),
        add_scan(&mut doc, pages, scan("123456")?, false)?,
        add_scan(&mut doc, pages, scan("987654")?, true)?,
        plain(&mut doc, pages, "Last page"),
    ];
    let input = save(doc, pages, kids)?;
    let root = tempfile::tempdir()?;
    let file = root.path().join("拼接和旋转.pdf");
    std::fs::write(&file, &input)?;
    let result = convert::import(&file)?;
    println!("{}\n{:?}", result.text, result.notes);
    let mut rest = result.text.as_str();
    for phrase in [
        "First page",
        "123456",
        "[核对扫描原图（第 2 页）]",
        "987654",
        "[核对扫描原图（第 3 页）]",
        "Last page",
    ] {
        let Some((_, tail)) = rest.split_once(phrase) else {
            panic!("{phrase} missing in {rest}");
        };
        rest = tail;
    }
    assert_eq!(result.text.matches("Rabbit").count(), 2);
    assert!(!result.text.contains("![配图]"));
    assert!(result.notes.iter().any(|s| s.contains("整页排版识别 2 页")));
    assert_eq!(std::fs::read(&file)?, input);
    let snapshot = PdfSource::open(&file)?;
    assert_eq!(snapshot.total(), 4);
    let proof = snapshot.preview(2, 810)?;
    assert!(proof.width > proof.height);
    let text = PdfSource::open(&file)?.import(
        &file,
        &PdfImport {
            mode: PdfMode::Text,
            pages: "2".into(),
        },
    )?;
    assert_eq!(text.text.matches("![配图]").count(), 10);
    assert!(!text.text.contains("123456"));
    std::fs::write(&file, b"altered after opening")?;
    let after = snapshot.import(
        &file,
        &PdfImport {
            mode: PdfMode::Auto,
            pages: "3-4".into(),
        },
    )?;
    assert!(
        after.text.contains("987654")
            && after.text.contains("核对扫描原图（第 3 页）")
            && after.text.contains("Last page"),
        "{}",
        after.text
    );
    assert!(!after.text.contains("First page") && !after.text.contains("123456"));
    Ok(())
}

#[test]
fn visual_mode_reads_drawn_words_even_when_a_text_layer_exists() -> Result<()> {
    if media::font_path(media::Face::Latin).is_none() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let target = dir.path().join("plain.pdf");
    let mut doc = Document::with_version("1.5");
    let root = doc.new_object_id();
    let a = plain(&mut doc, root, "first page unselected");
    let b = plain(&mut doc, root, "Rabbit Markdown 123456");
    std::fs::write(&target, save(doc, root, vec![a, b])?)?;
    let reader = PdfSource::open(&target)?;
    let page = reader.preview(1, 900)?;
    assert!(page.pixels.iter().any(|v| *v < 100));
    let result = reader.import(
        &target,
        &PdfImport {
            mode: PdfMode::Ocr,
            pages: "2".into(),
        },
    )?;
    assert!(
        result.text.contains("Rabbit")
            && result.text.contains("123456")
            && result.text.contains("核对扫描原图（第 2 页）"),
        "{}",
        result.text
    );
    assert!(!result.text.contains("unselected"));
    Ok(())
}

#[derive(Default)]
struct Outlines {
    stream: String,
    pen: (f32, f32),
}
impl ttf_parser::OutlineBuilder for Outlines {
    fn move_to(&mut self, x: f32, y: f32) {
        self.pen = (x, y);
        writeln!(self.stream, "{x:.1} {y:.1} m").unwrap();
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.pen = (x, y);
        writeln!(self.stream, "{x:.1} {y:.1} l").unwrap();
    }
    fn quad_to(&mut self, cx: f32, cy: f32, x: f32, y: f32) {
        self.curve_to(
            (self.pen.0 + cx * 2.) / 3.,
            (self.pen.1 + cy * 2.) / 3.,
            (x + cx * 2.) / 3.,
            (y + cy * 2.) / 3.,
            x,
            y,
        );
    }
    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        self.pen = (x, y);
        writeln!(
            self.stream,
            "{x1:.1} {y1:.1} {x2:.1} {y2:.1} {x:.1} {y:.1} c"
        )
        .unwrap();
    }
    fn close(&mut self) {
        self.stream.push_str("h\n");
    }
}

#[test]
fn outlined_characters_without_text_or_images() -> Result<()> {
    let Some(bytes) = media::font_data(media::Face::Body) else {
        return Ok(());
    };
    let face = ttf_parser::Face::parse(&bytes, 0)?;
    let mut doc = Document::with_version("1.5");
    let pages = doc.new_object_id();
    let mut paths = Outlines::default();
    let scale = 36. / f32::from(face.units_per_em());
    for (content, y) in [
        ("项目工作记录", 315),
        ("Rabbit Markdown", 225),
        ("会议室编号 123456", 135),
    ] {
        let mut x = 53.;
        for c in content.chars() {
            let Some(g) = face.glyph_index(c) else {
                continue;
            };
            writeln!(paths.stream, "q {scale:.7} 0 0 {scale:.7} {x:.2} {y} cm")?;
            face.outline_glyph(g, &mut paths);
            paths.stream.push_str("f Q\n");
            x += f32::from(face.glyph_hor_advance(g).unwrap_or_default()) * scale;
        }
    }
    let contents = doc.add_object(Stream::new(Dictionary::new(), paths.stream.into_bytes()));
    let page = doc.add_object(dictionary! {
        "Type"=>"Page","Parent"=>pages,"MediaBox"=>vec![0.into(),0.into(),600.into(),410.into()],
        "Resources"=>Dictionary::new(),"Contents"=>contents
    });
    let file = tempfile::tempdir()?;
    let path = file.path().join("轮廓字.pdf");
    std::fs::write(&path, save(doc, pages, vec![page])?)?;
    let result = convert::import(&path)?;
    println!("{}\n{:?}", result.text, result.notes);
    assert!(result.text.contains("Rabbit") && result.text.contains("123456"));
    assert!(result.text.contains("[核对扫描原图（第 1 页）]"));
    Ok(())
}
