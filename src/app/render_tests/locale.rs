//! Exercise fixed-width controls and longer translations at the minimum window size.
use super::*;
use crate::app::i18n::Language;

#[test]
fn localized_dialogs() {
    for language in Language::ALL {
        let _scope = language.enter();
        let ctx = Context::default();
        let mut app = Rabbit::build(ctx.clone(), false);
        app.apply(Cmd::UiLanguage(language));
        let mut canvas = Canvas::default();
        let mut preview = |app: &mut Rabbit, name: &str| {
            render(
                &ctx,
                app,
                &mut canvas,
                [640, 420],
                &format!("{name}-{language:?}"),
            );
            assert_eq!(app.prefs.language, language);
        };
        app.apply(Cmd::Goto);
        preview(&mut app, "goto");
        app.find.dismiss();
        app.apply(Cmd::Colors);
        preview(&mut app, "colors");
        app.overlays.menu = None;
        app.apply(Cmd::BodyWidth);
        preview(&mut app, "width");
        app.overlays.menu = None;
        app.apply(Cmd::Find(true));
        preview(&mut app, "find");
        app.find.dismiss();
        app.apply(Cmd::Menu(Menu::Export, pos2(592., 51.), true));
        preview(&mut app, "menu");
        app.overlays.menu = None;
        app.apply(Cmd::Commands(false));
        preview(&mut app, "commands");
        app.overlays.commands = None;
        app.apply(Cmd::Format(Format::Link));
        preview(&mut app, "link");
        app.overlays.link = None;
        app.apply(Cmd::Gallery(gallery::Kind::Diagram));
        preview(&mut app, "gallery");
        app.overlays.gallery = None;
        app.apply(Cmd::Gallery(gallery::Kind::Equation));
        preview(&mut app, "equation");
        app.overlays.gallery = None;
        app.apply(Cmd::Batch);
        preview(&mut app, "batch");
        app.batch.visible = false;
        app.workspace.open(true, None);
        preview(&mut app, "workspace");
        app.workspace = workspace::Workspace::default();
        app.updates.sample("1.2.3");
        app.apply(Cmd::Updates);
        preview(&mut app, "updates");
        app.overlays.dialog = None;
        app.reports.record(
            std::path::Path::new("example.tex"),
            true,
            Ok(&vec![
                "已转换常用 LaTeX 结构，未识别的命令保留原文。".into(),
            ]),
        );
        app.apply(Cmd::Reports);
        preview(&mut app, "reports");
        app.overlays.dialog = None;
        app.apply(Cmd::Help);
        preview(&mut app, "keys");
        app.overlays.dialog = None;
        app.apply(Cmd::Export(Export::Pdf));
        preview(&mut app, "pdf");
        app.overlays.print = None;
        app.preview_pdf(
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("docs/examples/研究笔记.pdf"),
        );
        preview(&mut app, "import");
        app.overlays.print = None;
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("example.md");
        let text =
            "[TOC]\n\n# Example\n\n![Figure](https://images.example.org/figure.png)\n\nBody\n";
        std::fs::write(&path, text).unwrap();
        let (mut note, _) = Tab::open(&path).unwrap();
        note.view.focused = false;
        note.view.reveal = false;
        app.add_tab(note);
        preview(&mut app, "contents");
        app.apply(Cmd::Volumes);
        preview(&mut app, "volumes");
        app.volumes = Default::default();
        app.tab_mut()
            .edit
            .replace(0..text.len(), &text.replace("Body", "Local"));
        std::fs::write(&path, text.replace("Body", "Saved")).unwrap();
        app.apply(Cmd::Compare);
        preview(&mut app, "review");
    }
}

#[test]
fn english_editor_and_preferences() {
    let ctx = Context::default();
    let mut app = Rabbit::build(ctx.clone(), false);
    app.apply(Cmd::UiLanguage(Language::En));
    let mut canvas = Canvas::default();
    let sample = r#"# Watching the spring migration

A field notebook for the **north shore** survey. We counted birds at three stops along the lake.

- [x] Check the route and mark the observation sites
- [x] Record the morning counts
- [ ] Compare the results with last April

## Birds per stop

The first three counts were 12, 18 and 21. Their mean is

$$
\bar{x} = \frac{1}{n} \sum_{i=1}^{n} x_i = \frac{12+18+21}{3} = 17
$$

## Check the calculation

~~~python
from statistics import mean

counts = [12, 18, 21]
print(f"{mean(counts):.1f} birds per stop")
~~~

~~~rust
let counts = [12, 18, 21];
let mean = counts.iter().sum::<i32>() as f64 / counts.len() as f64;
~~~
"#;
    let mut note = Tab::blank(1);
    note.title = "Lake survey.md".into();
    note.edit = rabbit_markdown::edit::Editor::text(sample);
    note.view.focused = false;
    note.view.reveal = false;
    app.session = Session::new(note);
    let fence = app.tab().edit.syntax.blocks.last().unwrap().start;
    assert!(app.tab_mut().edit.toggle_code_fold(fence));
    render(&ctx, &mut app, &mut canvas, [1180, 882], "editor-en");
    app.apply(Cmd::Settings);
    render(&ctx, &mut app, &mut canvas, [1080, 720], "settings-en");
    app.overlays.dialog = None;
    app.apply(Cmd::Split);
    render(&ctx, &mut app, &mut canvas, [1420, 890], "split-en");
    assert_eq!(app.tab().edit.buf.full_text().unwrap(), sample);
}
