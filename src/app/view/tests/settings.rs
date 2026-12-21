//! Open the real modal and check category navigation and control positions.
use super::*;
use crate::app::Menu;
use egui_phosphor::regular as ph;

fn visible(h: &mut Harness, name: &str) -> Pos2 {
    h.idle();
    let output = h.send(Modifiers::NONE, vec![]);
    output
        .shapes
        .iter()
        .rev() // The editor behind the modal also has an “编辑” label.
        .find_map(|clipped| {
            if let Shape::Text(t) = &clipped.shape
                && t.galley.text() == name
            {
                let center = t.pos + t.galley.rect.center().to_vec2();
                if clipped.clip_rect.contains(center)
                    && Rect::from_min_size(Pos2::ZERO, h.size).contains(center)
                {
                    return Some(center);
                }
            }
            None
        })
        .unwrap_or_else(|| panic!("{name} not visible"))
}

#[test]
fn settings_are_modal_and_keep_document_only_image_choices_separate() {
    let mut h = Harness::new("未修改的正文");
    h.size = vec2(1220., 832.);
    h.key(Key::F, CTRL);
    assert!(h.app.find.visible);
    h.click_label(ph::GEAR_SIX);
    assert!(matches!(h.app.overlays.dialog, Some(Dialog::Settings(_))));
    assert!(h.app.find.visible);
    h.event(Event::Text("不能写入".into()));
    h.key(Key::N, CTRL);
    assert_eq!(h.text(), "未修改的正文");
    h.click_label("图片");
    h.click_label("仅在此文稿按需加载");
    assert_eq!(h.app.tab().remote_images, Some(true));
    assert!(!h.app.prefs.remote_images);
    h.click_label("按需加载远程图片");
    assert!(h.app.prefs.remote_images);
    assert_eq!(h.app.tab().remote_images, None);
    h.click_label("暂停此文稿的远程图片");
    assert_eq!(h.app.tab().remote_images, Some(false));
    h.key(Key::Escape, Modifiers::NONE);
    assert!(h.app.overlays.dialog.is_none());
    assert_eq!(h.editor().revision, 0);
}

#[test]
fn compact_settings_reach_every_category_and_do_not_steal_input() {
    let mut h = Harness::new("小窗口");
    h.size = vec2(640., 420.);
    h.app.updates.sample("1.2.3");
    let gear = visible(&mut h, ph::GEAR_SIX);
    let output = h.send(Modifiers::NONE, vec![]);
    let dots: Vec<_> = output
        .shapes
        .iter()
        .filter_map(|shape| match &shape.shape {
            Shape::Circle(c) if c.radius == 3.8 && c.fill == Palette::new(false).error => {
                Some(c.center)
            }
            _ => None,
        })
        .collect();
    assert_eq!(dots.len(), 1);
    assert!(dots[0].distance(gear + vec2(10., -10.)) < 1.);
    h.click(gear);
    for (category, field) in [
        ("外观", "深色主题"),
        ("编辑", "自动配对括号与引号"),
        ("文件与恢复", "暂存未保存的修改"),
        ("图片", "按需加载远程图片"),
        ("应用与更新", "检查更新…"),
    ] {
        let p = visible(&mut h, category);
        h.click(p);
        visible(&mut h, field);
    }
    h.click_label("每天自动检查更新");
    assert!(!h.app.prefs.check_updates);
    h.key(Key::Escape, Modifiers::NONE);
    h.click(gear);
    let width = visible(&mut h, "正文宽度…");
    h.click(width);
    assert!(matches!(h.app.overlays.menu,Some(m) if m.kind==Menu::BodyWidth));
    assert!(h.app.overlays.dialog.is_none());
    h.key(Key::Escape, Modifiers::NONE);
    h.size = vec2(1280., 840.);
    h.app.prefs.sidebar = false;
    h.click_label(ph::GEAR_SIX);
    h.click_label("应用与更新");
    h.click_label("检查更新…");
    assert!(matches!(h.app.overlays.dialog, Some(Dialog::Updates)));
    assert_eq!(h.editor().revision, 0);
}

#[test]
fn disabled_history_options_do_not_turn_recording_on() {
    use crate::app::Cmd;
    let mut h = Harness::new("正文");
    h.app.prefs.history.record = false;
    h.app.apply(Cmd::Settings);
    h.click_label("文件与恢复");
    h.click_label("记住阅读位置和分栏");
    assert!(!h.app.prefs.history.record);
    h.click_label("记录最近的文件");
    assert!(h.app.prefs.history.record);
    visible(&mut h, "将记录此后打开和保存的文件");
    let previous = h.app.prefs.history.positions;
    h.click_label("记住阅读位置和分栏");
    assert_ne!(previous, h.app.prefs.history.positions);
    h.click(pos2(13., 13.));
    assert!(h.app.overlays.dialog.is_none());
}

#[test]
fn narrow_settings_picker_and_scrolling_reach_the_last_action() {
    let mut h = Harness::new("书稿");
    h.size = vec2(510., 400.);
    h.app.prefs.recent.push("sample.md".into());
    h.app.apply(crate::app::Cmd::Settings);
    let appearance = visible(&mut h, "外观");
    h.click(appearance);
    let files = visible(&mut h, "文件与恢复");
    h.click(files);
    let top = visible(&mut h, "暂存未保存的修改");
    h.wheel(top, -400., Modifiers::NONE);
    for _ in 0..5 {
        h.idle();
    }
    let clear = visible(&mut h, "清空最近记录");
    assert!(!h.app.prefs.recent.is_empty());
    h.click(clear);
    assert!(h.app.prefs.recent.is_empty());
    visible(&mut h, "已清空最近文件、阅读位置和上次打开的文稿记录");
    h.key(Key::F1, Modifiers::NONE);
    assert!(matches!(h.app.overlays.dialog, Some(Dialog::Help)));
    assert_eq!(h.text(), "书稿");
}

#[test]
fn keyboard_focus_scrolls_the_clear_action_into_view() {
    use crate::app::settings::Page;
    let mut h = Harness::new("正文");
    h.size = vec2(640., 420.);
    h.app.overlays.dialog = Some(Dialog::Settings(Page::Documents));
    h.app.prefs.recent.push("sample.md".into());
    h.idle();
    h.idle();
    for _ in 0..24 {
        h.key(Key::Tab, Modifiers::NONE);
        h.idle();
        let output = h.send(Modifiers::NONE, vec![]);
        let focused=output.shapes.iter().any(|s|matches!(&s.shape,Shape::Rect(r) if r.stroke.width == 1.5 && r.stroke.color==h.app.prefs.palette().error));
        if focused {
            visible(&mut h, "清空最近记录");
            h.key(Key::Enter, Modifiers::NONE);
            assert!(h.app.prefs.recent.is_empty());
            return;
        }
    }
    panic!("clear action was unreachable");
}

#[test]
fn settings_own_enter_without_cancelling_jump_to_line() {
    let mut h = Harness::new("first\nsecond");
    h.key(Key::G, CTRL);
    h.event(Event::Text("2".into()));
    h.click_label(ph::GEAR_SIX);
    h.key(Key::Enter, Modifiers::NONE);
    assert!(h.app.find.visible);
    assert_eq!(h.editor().sel.head, 0);
    h.key(Key::Escape, Modifiers::NONE);
    h.key(Key::Enter, Modifiers::NONE);
    assert_eq!(h.editor().sel.head, 6);
}
