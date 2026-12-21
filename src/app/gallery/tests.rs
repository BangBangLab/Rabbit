use super::*;
use rabbit_markdown::{buffer::Buffer, edit::Editor};
#[test]
fn samples_render_light_and_dark() {
    for (language, kind) in crate::app::i18n::Language::ALL
        .into_iter()
        .map(|language| (language, Kind::Diagram))
        .chain([
            (crate::app::i18n::Language::Zh, Kind::Equation),
            (crate::app::i18n::Language::Zh, Kind::OpenUi),
        ])
    {
        let _scope = language.enter();
        let mut panel = Gallery::open(kind, &Tab::blank(1)).unwrap();
        for i in 0..panel.entries.len() {
            panel.index = i;
            assert!(panel.markup().is_ok());
            let source = panel.entries[i].source();
            for dark in [true, false] {
                let art = match kind {
                    Kind::Equation => media::formula(&source, true, dark),
                    Kind::Diagram => media::diagram(&source, dark),
                    Kind::OpenUi => media::openui(&source, dark),
                };
                let art = art.unwrap_or_else(|e| panic!("{}: {e:#}", panel.entries[i].name));
                assert!(art.height > 5 && art.width > 5);
            }
        }
    }
}
#[test]
fn edit_existing_block_preserves_lines_and_undo() {
    let text = "# 文档\r\n\r\n$$\r\nx^2\r\n$$\r\n\r\n后续";
    let mut tab = Tab::blank(1);
    tab.edit = Editor::new(Buffer::new(text), "\r\n", true);
    tab.edit.mov(text.find('x').unwrap(), false);
    let mut dialog = Gallery::open(Kind::Equation, &tab).unwrap();
    assert!(dialog.existing);
    assert_eq!(dialog.entries[0].draft, "x^2");
    dialog.entries[0].draft = "a+b".into();
    dialog.commit(&mut tab).unwrap();
    assert_eq!(
        tab.edit.buf.full_text().unwrap(),
        text.replace("x^2", "a+b")
    );
    tab.edit.undo();
    assert_eq!(tab.edit.buf.full_text().unwrap(), text);
    assert!(dialog.commit(&mut tab).is_err());
}
