//! The reference contains style declarations and a page number only. Construct it
//! from source so there are no cached documents, author profiles or macros.
use anyhow::Result;
use std::fmt::Write as _;
use std::io::{Cursor, Write as _};
use zip::{ZipWriter, write::SimpleFileOptions};

const SECTION: &str = r#"<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships">
<w:body><w:sectPr>
<w:footerReference w:type="default" r:id="rId1"/>
<w:pgSz w:w="11906" w:h="16838"/>
<w:pgMar w:top="1050" w:right="1077" w:bottom="1134" w:left="1077" w:header="567" w:footer="510" w:gutter="0"/>
</w:sectPr></w:body></w:document>"#;

const TYPES: &str = r#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
<Override PartName="/word/footer1.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.footer+xml"/>
</Types>"#;

const RELS: &str = r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
<Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/footer" Target="footer1.xml"/>
</Relationships>"#;

const FOOTER: &str = r#"<w:ftr xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
<w:p><w:pPr><w:jc w:val="center"/></w:pPr>
<w:fldSimple w:instr=" PAGE "><w:r><w:rPr><w:color w:val="666E85"/><w:sz w:val="18"/></w:rPr><w:t>1</w:t></w:r></w:fldSimple>
</w:p></w:ftr>"#;

const SETTINGS: &str = r#"<w:settings xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" xmlns:m="http://schemas.openxmlformats.org/officeDocument/2006/math">
<w:defaultTabStop w:val="480"/>
<w:compat><w:compatSetting w:name="compatibilityMode" w:uri="http://schemas.microsoft.com/office/word" w:val="15"/></w:compat>
<m:mathPr><m:mathFont m:val="Cambria Math"/><m:dispDef/><m:defJc m:val="centerGroup"/><m:intLim m:val="subSup"/><m:naryLim m:val="undOvr"/></m:mathPr>
</w:settings>"#;

const STYLES: &str = r#"<w:styles xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
<w:docDefaults><w:rPrDefault><w:rPr>
<w:rFonts w:ascii="Calibri" w:hAnsi="Calibri" w:eastAsia="Microsoft YaHei" w:cs="Arial"/>
<w:color w:val="242B40"/><w:sz w:val="22"/><w:szCs w:val="22"/><w:lang w:val="zh-CN"/>
</w:rPr></w:rPrDefault></w:docDefaults>
<w:style w:type="paragraph" w:default="1" w:styleId="Normal">
<w:name w:val="Normal"/><w:qFormat/>
<w:pPr><w:widowControl/><w:spacing w:before="0" w:after="120" w:line="285" w:lineRule="auto"/></w:pPr>
</w:style>
<w:style w:type="character" w:default="1" w:styleId="DefaultParagraphFont">
<w:name w:val="Default Paragraph Font"/><w:semiHidden/><w:unhideWhenUsed/>
</w:style>
<w:style w:type="paragraph" w:styleId="BodyText">
<w:name w:val="Body Text"/><w:basedOn w:val="Normal"/><w:qFormat/>
<w:pPr><w:spacing w:before="80" w:after="120"/></w:pPr>
</w:style>
<w:style w:type="paragraph" w:customStyle="1" w:styleId="Compact">
<w:name w:val="Compact"/><w:basedOn w:val="BodyText"/><w:qFormat/>
<w:pPr><w:spacing w:before="36" w:after="36" w:line="260" w:lineRule="auto"/></w:pPr>
</w:style>
<w:style w:type="paragraph" w:styleId="BlockText">
<w:name w:val="Block Text"/><w:basedOn w:val="BodyText"/><w:next w:val="BodyText"/><w:qFormat/>
<w:pPr><w:pBdr><w:left w:val="single" w:sz="16" w:space="7" w:color="A79BE2"/></w:pBdr>
<w:spacing w:before="155" w:after="155"/><w:ind w:left="240" w:right="200"/></w:pPr>
<w:rPr><w:color w:val="545C76"/><w:sz w:val="21"/></w:rPr>
</w:style>
<w:style w:type="paragraph" w:customStyle="1" w:styleId="SourceCode">
<w:name w:val="Source Code"/><w:basedOn w:val="Normal"/><w:next w:val="BodyText"/><w:link w:val="VerbatimChar"/><w:qFormat/>
<w:pPr><w:keepLines/><w:pBdr>
<w:top w:val="single" w:sz="4" w:space="6" w:color="F4F5FA"/><w:left w:val="single" w:sz="4" w:space="8" w:color="F4F5FA"/>
<w:bottom w:val="single" w:sz="4" w:space="6" w:color="F4F5FA"/><w:right w:val="single" w:sz="4" w:space="8" w:color="F4F5FA"/>
</w:pBdr><w:shd w:val="clear" w:fill="F4F5FA"/><w:wordWrap w:val="on"/>
<w:spacing w:before="260" w:after="260" w:line="265" w:lineRule="auto"/><w:ind w:left="170" w:right="170"/></w:pPr>
<w:rPr><w:rFonts w:ascii="Consolas" w:hAnsi="Consolas"/><w:noProof/><w:sz w:val="20"/></w:rPr>
</w:style>
<w:style w:type="character" w:customStyle="1" w:styleId="VerbatimChar">
<w:name w:val="Verbatim Char"/><w:link w:val="SourceCode"/>
<w:rPr><w:rFonts w:ascii="Consolas" w:hAnsi="Consolas"/><w:noProof/><w:color w:val="42397C"/><w:sz w:val="20"/><w:shd w:val="clear" w:fill="F4F5FA"/></w:rPr>
</w:style>
<w:style w:type="character" w:styleId="Hyperlink">
<w:name w:val="Hyperlink"/><w:basedOn w:val="DefaultParagraphFont"/>
<w:rPr><w:color w:val="5947B0"/><w:u w:val="single"/></w:rPr>
</w:style>"#;

fn styles() -> String {
    let mut s = String::from(STYLES);
    for (level, size) in [43, 33, 29, 26, 24, 22].into_iter().enumerate() {
        let num = level + 1;
        let space = if level == 0 { 300 } else { 225 };
        write!(s, r#"<w:style w:type="paragraph" w:styleId="Heading{num}">
<w:name w:val="heading {num}"/><w:basedOn w:val="Normal"/><w:next w:val="BodyText"/><w:uiPriority w:val="9"/><w:qFormat/>
<w:pPr><w:keepNext/><w:keepLines/><w:spacing w:before="{space}" w:after="90" w:line="260" w:lineRule="auto"/><w:outlineLvl w:val="{level}"/></w:pPr>
<w:rPr><w:b/><w:bCs/><w:color w:val="1D2339"/><w:sz w:val="{size}"/><w:szCs w:val="{size}"/></w:rPr></w:style>"#).unwrap();
    }
    for (id, size, pad) in [("MyTable", 21, 108), ("MyTableSmall", 17, 58)] {
        write!(
            s,
            r#"<w:style w:type="table" w:customStyle="1" w:styleId="{id}">
<w:name w:val="{id}"/><w:rPr><w:sz w:val="{size}"/><w:szCs w:val="{size}"/></w:rPr>
<w:tblPr><w:tblBorders>"#
        )
        .unwrap();
        for side in ["top", "left", "bottom", "right", "insideH", "insideV"] {
            write!(s, r#"<w:{side} w:val="single" w:sz="4" w:color="CDD2E2"/>"#).unwrap();
        }
        write!(s, r#"</w:tblBorders><w:tblCellMar>
<w:top w:w="48" w:type="dxa"/><w:left w:w="{pad}" w:type="dxa"/>
<w:bottom w:w="48" w:type="dxa"/><w:right w:w="{pad}" w:type="dxa"/>
</w:tblCellMar></w:tblPr>
<w:tblStylePr w:type="firstRow"><w:tcPr><w:shd w:val="clear" w:fill="F0F2F9"/></w:tcPr></w:tblStylePr>
</w:style>"#).unwrap();
    }
    s.push_str("</w:styles>");
    s
}

pub(crate) fn reference() -> Result<Vec<u8>> {
    let mut file = ZipWriter::new(Cursor::new(Vec::new()));
    for (name, content) in [
        ("word/document.xml", SECTION),
        ("word/styles.xml", &styles()),
        ("word/footer1.xml", FOOTER),
        ("word/settings.xml", SETTINGS),
        ("word/_rels/document.xml.rels", RELS),
        ("[Content_Types].xml", TYPES),
    ] {
        file.start_file(
            name,
            SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored),
        )?;
        file.write_all(content.as_bytes())?;
    }
    Ok(file.finish()?.into_inner())
}
