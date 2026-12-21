use super::*;
use crate::app::settings::Page;

#[test]
fn preferences() {
    let ctx = Context::default();
    let mut app = Rabbit::build(ctx.clone(), false);
    let mut canvas = Canvas::default();
    app.updates.sample("1.2.3");
    for (page, size, name) in [
        (Page::Appearance, [1080, 720], "settings"),
        (Page::Documents, [640, 420], "settings-files"),
        (Page::Application, [640, 420], "settings-updates"),
        (Page::Editing, [510, 400], "settings-compact"),
        (Page::Images, [900, 640], "settings-night"),
    ] {
        if page == Page::Images {
            app.apply(Cmd::Dark);
        }
        app.overlays.dialog = Some(Dialog::Settings(page));
        render(&ctx, &mut app, &mut canvas, size, name);
        assert!(matches!(app.overlays.dialog,Some(Dialog::Settings(p)) if p == page));
    }
}
