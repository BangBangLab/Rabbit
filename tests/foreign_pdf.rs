//! A small independent, untagged PDF built without the Rabbit writer.
use lopdf::{Dictionary, Document, Object, Stream, dictionary};
use rabbit_markdown::convert;
use tempfile::tempdir;

fn nested(cycle: bool) -> anyhow::Result<Vec<u8>> {
    let mut pdf = Document::with_version("1.5");
    let root = pdf.new_object_id();
    let pages = pdf.new_object_id();
    let page = pdf.new_object_id();
    let form = pdf.new_object_id();
    let regular =
        pdf.add_object(dictionary! {"Type"=>"Font","Subtype"=>"Type1","BaseFont"=>"Helvetica"});
    let bold = pdf
        .add_object(dictionary! {"Type"=>"Font","Subtype"=>"Type1","BaseFont"=>"Helvetica-Bold"});
    let mono =
        pdf.add_object(dictionary! {"Type"=>"Font","Subtype"=>"Type1","BaseFont"=>"Courier"});
    let image=pdf.add_object(Stream::new(dictionary!{
        "Type"=>"XObject","Subtype"=>"Image","ColorSpace"=>"DeviceRGB","BitsPerComponent"=>8,"Width"=>2,"Height"=>1
    },vec![255,0,0,0,255,0]));
    let mut stream = b"BT /F 10 Tf 0 0 Td (let x = 12;) Tj ET /Pic Do".to_vec();
    if cycle {
        stream.extend_from_slice(b" /Loop Do");
    }
    pdf.objects.insert(form,Stream::new(dictionary!{
        "Type"=>"XObject", "Subtype"=>"Form", "BBox"=>vec![0.into(),0.into(),160.into(),90.into()],
        "Matrix"=>vec![1.into(),0.into(),0.into(),1.into(),30.into(),430.into()],
        "Resources"=>dictionary!{"Font"=>dictionary!{"F"=>mono},"XObject"=>dictionary!{"Loop"=>form,"Pic"=>image}},
    },stream).into());
    let content=pdf.add_object(Stream::new(Dictionary::new(),
        b"BT /H 17 Tf 30 540 Td (Introduction) Tj /F 10 Tf 0 -32 Td (A paragraph to test the document without a structure tree.) Tj ET /Form Do".to_vec()));
    pdf.objects.insert(page,dictionary!{
        "Type"=>"Page","Parent"=>pages,"MediaBox"=>vec![0.into(),0.into(),420.into(),600.into()],
        "Resources"=>dictionary!{"Font"=>dictionary!{"F"=>regular,"H"=>bold},"XObject"=>dictionary!{"Form"=>form}},
        "Contents"=>content
    }.into());
    pdf.objects.insert(
        pages,
        dictionary! {"Type"=>"Pages","Kids"=>vec![Object::Reference(page)],"Count"=>1}.into(),
    );
    pdf.objects
        .insert(root, dictionary! {"Type"=>"Catalog","Pages"=>pages}.into());
    pdf.trailer.set("Root", root);
    let mut out = Vec::new();
    pdf.save_to(&mut out)?;
    Ok(out)
}

#[test]
fn foreign_forms_have_scoped_fonts_and_images() -> anyhow::Result<()> {
    let dir = tempdir()?;
    let path = dir.path().join("form.pdf");
    std::fs::write(&path, nested(false)?)?;
    let doc = convert::import(&path)?;
    assert!(doc.text.starts_with("# Introduction"), "{}", doc.text);
    assert!(
        doc.text.contains("```\nlet x = 12;\n```") && doc.text.contains("![配图](rabbit-assets/"),
        "{}",
        doc.text
    );
    assert!(doc.resources.is_some());
    Ok(())
}
#[test]
fn cyclic_pdf_form_does_not_recurse() -> anyhow::Result<()> {
    let dir = tempdir()?;
    let path = dir.path().join("cycle.pdf");
    std::fs::write(&path, nested(true)?)?;
    let err = convert::import(&path).err().unwrap();
    assert!(err.to_string().contains("循环引用"), "{err}");
    Ok(())
}

fn newspaper(staggered: bool) -> anyhow::Result<Vec<u8>> {
    use std::fmt::Write;
    let mut doc = Document::with_version("1.5");
    let pages = doc.new_object_id();
    let font =
        doc.add_object(dictionary! {"Type"=>"Font","Subtype"=>"Type1","BaseFont"=>"Helvetica"});
    let mut source = String::from("BT /F 20 Tf 32 700 Td (A two column article) Tj ET\n");
    for i in 0..6 {
        let y = 645 - i * 17;
        let right_y = y - if staggered { 8 } else { 0 };
        writeln!(
            source,
            "BT /F 10 Tf 32 {y} Td (Left side paragraph with research notes {i}.) Tj ET"
        )?;
        writeln!(
            source,
            "BT /F 10 Tf 320 {right_y} Td (Right side paragraph with conclusions {i}.) Tj ET"
        )?;
    }
    for (i, (a, b)) in [
        ("Time", "Weight"),
        ("1.5", "8.6"),
        ("2.25", "33.8"),
        ("3.75", "41.2"),
    ]
    .iter()
    .enumerate()
    {
        let y = 476 - i * 16;
        writeln!(
            source,
            "BT /F 10 Tf 32 {y} Td ({a}) Tj 288 0 Td ({b}) Tj ET"
        )?;
    }
    let stream = doc.add_object(Stream::new(Dictionary::new(), source.into_bytes()));
    let page = doc.add_object(dictionary! {
        "Type"=>"Page","Parent"=>pages,
        "MediaBox"=>vec![0.into(),0.into(),600.into(),740.into()],
        "Resources"=>dictionary!{"Font"=>dictionary!{"F"=>font}},
        "Contents"=>stream
    });
    doc.objects.insert(
        pages,
        dictionary! {"Type"=>"Pages","Kids"=>vec![Object::Reference(page)],"Count"=>1}.into(),
    );
    let root = doc.add_object(dictionary! {"Type"=>"Catalog","Pages"=>pages});
    doc.trailer.set("Root", root);
    let mut bytes = vec![];
    doc.save_to(&mut bytes)?;
    Ok(bytes)
}
#[test]
fn prose_columns_and_decimal_tables_have_independent_reading_orders() -> anyhow::Result<()> {
    let dir = tempdir()?;
    let file = dir.path().join("columns.pdf");
    for staggered in [false, true] {
        std::fs::write(&file, newspaper(staggered)?)?;
        let doc = convert::import(&file)?;
        let text = doc.text;
        assert!(text.starts_with("# A two column article"), "{text}");
        assert!(text.contains("notes 5.\n\nRight side paragraph"), "{text}");
        assert_eq!(text.matches("Left side").count(), 6, "{text}");
        assert_eq!(text.matches("conclusions").count(), 6, "{text}");
        assert!(
            text.contains(
                "| Time | Weight |\n| --- | --- |\n| 1.5 | 8.6 |\n| 2.25 | 33.8 |\n| 3.75 | 41.2 |"
            ),
            "{text}"
        );
        assert_eq!(text.matches("| --- |").count(), 1);
    }
    Ok(())
}
