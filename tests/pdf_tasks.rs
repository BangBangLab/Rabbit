use anyhow::Result;
use lopdf::{Document, Object, ObjectId};
use rabbit_markdown::{
    buffer::Buffer,
    convert::{
        self,
        pdf::{self, Paper, PdfImport, PdfMode, PdfSettings, PdfSource, Preview},
    },
};
use std::{collections::HashSet, fs, sync::Arc};

fn fields(doc: &Document) -> Result<Vec<ObjectId>> {
    let form = doc
        .dereference(doc.catalog()?.get(b"AcroForm")?)?
        .1
        .as_dict()?;
    assert!(!form.get(b"NeedAppearances")?.as_bool()?);
    Ok(form
        .get(b"Fields")?
        .as_array()?
        .iter()
        .map(|field| field.as_reference().unwrap())
        .collect())
}

fn checked_pixels(preview: &Preview, page: [f32; 2], rect: &[Object]) -> usize {
    let sx = preview.width as f32 / page[0];
    let sy = preview.height as f32 / page[1];
    let val = |n: usize| rect[n].as_float().unwrap();
    let mut n = 0;
    for y in ((page[1] - val(3)) * sy) as usize..((page[1] - val(1)) * sy) as usize {
        for x in (val(0) * sx) as usize..(val(2) * sx) as usize {
            let i = (y * preview.width + x) * 4;
            let px = &preview.pixels[i..i + 3];
            n += usize::from(px[2].saturating_sub(px[0]) > 65);
        }
    }
    n
}

#[test]
fn exported_widgets_show_and_reimport_the_actual_saved_state() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let md = "# 开始\n\n- [x] 准备\n\n# 复核\n\n- [x] 检查版本\n- [ ] 比较数据\n\n[返回](#开始)\n";
    for landscape in [true, false] {
        let settings = PdfSettings {
            chapters: true,
            landscape,
            ..Default::default()
        };
        let data = pdf::compose(&Buffer::new(md), tmp.path(), settings)?;
        let mut doc = Document::load_mem(&data.bytes)?;
        let ids = fields(&doc)?;
        assert_eq!(ids.len(), 3);
        let pages = doc.get_pages();
        let page = pages[&2];
        let widgets = doc.get_page_annotations(page)?;
        assert_eq!(widgets.len(), 3, "keep the link on page 2");
        let mut names = HashSet::new();
        let before = Preview::page(data.bytes, 1, 1250)?;
        let mut boxes = vec![];
        for (i, id) in ids.iter().enumerate() {
            let field = doc.get_object(*id)?.as_dict()?;
            assert_eq!(field.get(b"FT")?.as_name()?, b"Btn");
            assert_eq!(field.get(b"Subtype")?.as_name()?, b"Widget");
            assert_eq!(
                field.get(b"P")?.as_reference()?,
                if i == 0 { pages[&1] } else { page }
            );
            assert!(names.insert(lopdf::decode_text_string(field.get(b"T")?)?));
            let state = field.get(b"V")?.as_name()?;
            assert_eq!(field.get(b"AS")?.as_name()?, state);
            let appearances = field.get(b"AP")?.as_dict()?.get(b"N")?.as_dict()?;
            for key in [b"Yes", b"Off"] {
                let ap = doc.dereference(appearances.get(key)?)?.1.as_stream()?;
                assert!(!ap.content.is_empty());
            }
            if i > 0 {
                let r = field.get(b"Rect")?.as_array()?.clone();
                assert_eq!(
                    checked_pixels(&before, settings.dimensions(), &r) > 55,
                    i == 1
                );
                boxes.push(r);
            }
        }
        for (i, id) in ids.iter().enumerate().skip(1) {
            let field = doc.get_object_mut(*id)?.as_dict_mut()?;
            let state = if i == 1 { "Off" } else { "Yes" };
            field.set("V", state);
            field.set("AS", state);
        }
        let mut changed = vec![];
        doc.save_to(&mut changed)?;
        let file = tmp.path().join("完成.pdf");
        fs::write(&file, &changed)?;
        let changed = Preview::page(Arc::new(changed), 1, 1250)?;
        let src = PdfSource::open(&file)?;
        let picker = src.preview(1, 1250)?;
        for proof in [changed, picker] {
            assert!(checked_pixels(&proof, settings.dimensions(), &boxes[0]) < 20);
            assert!(checked_pixels(&proof, settings.dimensions(), &boxes[1]) > 55);
        }
        let imported = src
            .import(
                &file,
                &PdfImport {
                    pages: "2".into(),
                    mode: PdfMode::Text,
                },
            )?
            .text;
        assert!(
            imported.contains("- [ ] 检查版本\n- [x] 比较数据") && !imported.contains("准备"),
            "{imported}"
        );
        let back = convert::import(&file)?.text;
        assert_eq!(
            back,
            md.replace("[x] 检查", "[ ] 检查")
                .replace("[ ] 比较", "[x] 比较")
        );
    }
    Ok(())
}

#[test]
fn for_printing_fixed_marks_need_no_form_support() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let md = "- [x] 已做\n- [ ] 未做\n";
    let pdf = pdf::compose(
        &Buffer::new(md),
        dir.path(),
        PdfSettings {
            interactive_tasks: false,
            ..Default::default()
        },
    )?;
    let doc = Document::load_mem(&pdf.bytes)?;
    assert!(!doc.catalog()?.has(b"AcroForm"));
    let path = dir.path().join("print.pdf");
    pdf.save(&path, None)?;
    assert_eq!(convert::import(&path)?.text, md);
    Ok(())
}

#[test]
fn picker_and_import_agree_if_a_form_editor_only_updates_the_field_value() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let doc = pdf::compose(
        &Buffer::new("- [x] 起点\n- [ ] 终点\n"),
        dir.path(),
        PdfSettings::default(),
    )?;
    let mut file = Document::load_mem(&doc.bytes)?;
    let mut boxes = vec![];
    for (i, id) in fields(&file)?.into_iter().enumerate() {
        let widget = file.get_object_mut(id)?.as_dict_mut()?;
        boxes.push(widget.get(b"Rect")?.as_array()?.clone());
        widget.set("V", if i == 0 { "Off" } else { "Yes" });
    }
    let name = dir.path().join("状态.pdf");
    file.save(&name)?;
    let src = PdfSource::open(&name)?;
    let view = src.preview(0, 1250)?;
    let dims = PdfSettings::default().dimensions();
    assert!(checked_pixels(&view, dims, &boxes[0]) < 20);
    assert!(checked_pixels(&view, dims, &boxes[1]) > 55);
    let imported = src.import(&name, &Default::default())?;
    assert_eq!(imported.text, "- [ ] 起点\n- [x] 终点\n");
    Ok(())
}

#[test]
fn when_a_short_paragraph_moves_the_box_stays_on_its_page() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let mut md = String::new();
    for i in 0..52 {
        md.push_str(&format!(
            "- [ ] 记录 {i:02}，在上午九点之前逐一检查这些物品，打包好放在门口的抽屉里。\n"
        ));
    }
    let options = PdfSettings {
        paper: Paper::A5,
        font_pt: 13,
        ..Default::default()
    };
    let proof = pdf::compose(&Buffer::new(&md), tmp.path(), options)?;
    let path = tmp.path().join("任务.pdf");
    proof.save(&path, None)?;
    let doc = Document::load_mem(&proof.bytes)?;
    assert!(doc.get_pages().len() > 4);
    assert_eq!(fields(&doc)?.len(), 52);
    for (number, page) in doc.get_pages() {
        let labels = doc.get_page_annotations(page)?;
        let content = PdfSource::open(&path)?
            .import(
                &path,
                &PdfImport {
                    pages: number.to_string(),
                    mode: PdfMode::Text,
                },
            )?
            .text;
        assert_eq!(
            labels.len(),
            content.matches("- [ ] 记录").count(),
            "page {number}: {content}"
        );
        for item in labels {
            let title = lopdf::decode_text_string(item.get(b"TU")?)?;
            assert!(
                content.contains(&title),
                "page {number}: {title} / {content}"
            );
        }
    }
    Ok(())
}
