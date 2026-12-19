//! Hand-authored PDF operations, independent of the tagged Rabbit writer.
use anyhow::Result;
use lopdf::{Dictionary, Document, Object, Stream, dictionary};
use rabbit_markdown::convert::{
    self,
    pdf::{PdfImport, PdfMode, PdfSource},
};

fn paper() -> Result<Vec<u8>> {
    let mut doc = Document::with_version("1.7");
    let pages = doc.new_object_id();
    let first = doc.new_object_id();
    let second = doc.new_object_id();
    let font =
        doc.add_object(dictionary! {"Type"=>"Font","Subtype"=>"Type1","BaseFont"=>"Helvetica"});
    let dest = |page: lopdf::ObjectId, y: i64| {
        Object::Array(vec![
            page.into(),
            "XYZ".into(),
            30.into(),
            y.into(),
            0.into(),
        ])
    };
    let ann1 = doc.add_object(dictionary! {
        "Type"=>"Annot","Subtype"=>"Link","Rect"=>vec![30.into(),570.into(),90.into(),590.into()],
        "Dest"=>dest(first,474)
    });
    let ann2 = doc.add_object(dictionary! {
        "Type"=>"Annot","Subtype"=>"Link","Rect"=>vec![30.into(),540.into(),90.into(),560.into()],
        "A"=>dictionary!{"S"=>"GoTo","D"=>Object::string_literal("copy")}
    });
    let back = doc.add_object(dictionary! {
        "Type"=>"Annot","Subtype"=>"Link","Rect"=>vec![30.into(),320.into(),90.into(),340.into()],
        "A"=>dictionary!{"S"=>"GoTo","D"=>dest(first,474)}
    });
    let head = doc.add_object(dictionary! {"Type"=>"StructElem","S"=>"H2","Pg"=>first});
    let span = doc.add_object(dictionary! {"Type"=>"StructElem","S"=>"Span","P"=>head,"K"=>0});
    let code = doc.add_object(dictionary! {"Type"=>"StructElem","S"=>"Source Code","Pg"=>first});
    let code_leaf =
        doc.add_object(dictionary! {"Type"=>"StructElem","S"=>"Verbatim Char","P"=>code,"K"=>1});
    let parent_tree = doc.add_object(
        dictionary! {"Nums"=>vec![0.into(),Object::Array(vec![span.into(),code_leaf.into()])]},
    );
    let struct_root =
        doc.add_object(dictionary! {"Type"=>"StructTreeRoot","ParentTree"=>parent_tree});
    let mut add = |id, n, source: &str, annotations: Vec<Object>| {
        let stream = doc.add_object(Stream::new(Dictionary::new(), source.as_bytes().to_vec()));
        doc.objects.insert(
            id,
            dictionary! {
                "Type"=>"Page","Parent"=>pages,
                "MediaBox"=>vec![0.into(),0.into(),440.into(),640.into()],
                "Resources"=>dictionary!{"Font"=>dictionary!{"F"=>font}},
                "StructParents"=>n,
                "Contents"=>stream,"Annots"=>annotations
            }
            .into(),
        );
    };
    add(
        first,
        0,
        r"BT /F 10 Tf 30 575 Td (First link) Tj 0 -30 Td (Next page) Tj ET
/Span << /MCID 0 >> BDC BT /F 13 Tf 30 458 Td (Results) Tj ET EMC
BT /F 10 Tf 30 416 Td (Read the calculations and check the code in the example.) Tj ET
/Formula BMC
BT /F 12 Tf 140 370 Td (x=) Tj ET
BT /F 12 Tf 164 378 Td (1) Tj ET
163 373 9 .6 re f*
BT /F 12 Tf 164 363 Td (3) Tj ET
BT /F 12 Tf 146 339 Td (=y) Tj ET
EMC
/Span << /MCID 1 >> BDC BT /F 10 Tf 30 260 Td (let x = 3;) Tj 0 -14 Td (    work;) Tj ET EMC",
        vec![ann1.into(), ann2.into()],
    );
    add(
        second,
        1,
        r"/H2 BMC BT /F 13 Tf 30 458 Td (Results) Tj ET EMC
BT /F 10 Tf 30 416 Td (An unrelated paragraph repeated on another page.) Tj ET
BT /F 10 Tf 30 325 Td (Return) Tj ET",
        vec![back.into()],
    );
    doc.objects.insert(pages,dictionary!{"Type"=>"Pages","Kids"=>vec![first.into(),Object::Reference(second)],"Count"=>2}.into());
    let names = doc
        .add_object(dictionary! {"Names"=>vec![Object::string_literal("copy"),dest(second,474)]});
    let tree = doc.add_object(dictionary! {"Kids"=>vec![Object::Reference(names)]});
    let root = doc.add_object(
        dictionary! {"Type"=>"Catalog","Pages"=>pages,"StructTreeRoot"=>struct_root,
        "Names"=>dictionary!{"Dests"=>tree}},
    );
    doc.trailer.set("Root", root);
    let mut bytes = vec![];
    doc.save_to(&mut bytes)?;
    Ok(bytes)
}

#[test]
fn parent_styles_and_math_survive_pdf_reading() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let file = dir.path().join("paper.pdf");
    std::fs::write(&file, paper()?)?;
    let text = convert::import(&file)?.text;
    for sample in [
        "## Results",
        "```\nlet x = 3;\n    work;\n```",
        r"\begin{aligned}",
        r"x &= \frac{1}{3}",
        r"&= y",
        r"\end{aligned}",
    ] {
        assert!(text.contains(sample), "missing {sample}: {text}");
    }
    assert!(!text.contains("###"), "{text}");
    Ok(())
}
#[test]
fn explicit_and_named_destinations_follow_the_selected_pages() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("paper.pdf");
    std::fs::write(&path, paper()?)?;
    let read = |pages: &str| {
        PdfSource::open(&path)?.import(
            &path,
            &PdfImport {
                pages: pages.into(),
                mode: PdfMode::Text,
            },
        )
    };
    let both = read("")?.text;
    for link in [
        "[First link](#results)",
        "[Next page](#results-1)",
        "[Return](#results)",
    ] {
        assert!(both.contains(link), "missing {link}: {both}");
    }
    let first = read("1")?.text;
    assert!(
        first.contains("[First link](#results)")
            && first.contains("Next page")
            && !first.contains("[Next page]"),
        "{first}"
    );
    let second = read("2")?.text;
    assert!(
        second.contains("Return") && !second.contains("[Return]"),
        "{second}"
    );
    Ok(())
}

#[test]
fn wrapped_links_words_and_emphasis_do_not_fragment_at_page_boundaries() -> Result<()> {
    use rabbit_markdown::{
        buffer::Buffer,
        convert::pdf::{self, Paper, PdfSettings},
    };
    let tmp = tempfile::tempdir()?;
    let path = tmp.path().join("wrapping.pdf");
    let prose = "first chapter and second chapter. 中文里不要把引号“拆开”，继续记录。".repeat(75);
    let bold = "这是非常长的强调段落，粗体需要跨页保持。".repeat(80);
    let link = "这是一整段可点击的文字，需要在换行和换页后保持为一个链接。".repeat(52);
    let md =
        format!("# 开头\n\n{prose}\n\n**{bold}**\n\n[{link}](#开头)\n\n[甲](#开头)[乙](#开头)\n");
    let rendered = pdf::compose(
        &Buffer::new(&md),
        tmp.path(),
        PdfSettings {
            paper: Paper::A5,
            font_pt: 14,
            ..Default::default()
        },
    )?;
    rendered.save(&path, None)?;
    let back = convert::import(&path)?.text;
    for (i, (a, b)) in md.lines().zip(back.lines()).enumerate() {
        if a != b {
            let at = a
                .chars()
                .zip(b.chars())
                .position(|(x, y)| x != y)
                .unwrap_or_else(|| a.chars().count().min(b.chars().count()));
            let clip = |s: &str| {
                s.chars()
                    .skip(at.saturating_sub(25))
                    .take(68)
                    .collect::<String>()
            };
            panic!("line {i}, char {at}: {:?} vs {:?}", clip(a), clip(b));
        }
    }
    assert!(back == md, "length mismatch {} {}", md.len(), back.len());
    Ok(())
}
