//! The actual gear, popup clipping and scroll position matter here. Clicking
//! menu commands directly would miss inaccessible controls on small screens.
use super::*;
use crate::app::Menu;
use egui_phosphor::regular as ph;

fn visible(h: &mut Harness, name: &str) -> Pos2 {
    h.idle();
    let output = h.send(Modifiers::NONE, vec![]);
    output
        .shapes
        .iter()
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
fn settings_use_the_available_height_above_the_sidebar_gear() {
    let mut h = Harness::new("未修改的正文");
    h.size = vec2(1220., 832.);
    h.click_label(ph::GEAR_SIX);
    let first = visible(&mut h, "检查更新…");
    let last = visible(&mut h, "刷新图片与公式");
    assert!(last.y - first.y > 600.);
    assert!((60.0..90.0).contains(&(h.size.y - last.y)));
    h.click_label("仅在此文稿按需加载");
    assert_eq!(h.app.tab().remote_images, Some(true));
    assert!(!h.app.prefs.remote_images);
    h.click_label(ph::GEAR_SIX);
    h.click_label("按需加载远程图片");
    assert!(h.app.prefs.remote_images);
    assert_eq!(h.app.tab().remote_images, None);
    h.click_label(ph::GEAR_SIX);
    h.click_label("暂停此文稿的远程图片");
    assert_eq!(h.app.tab().remote_images, Some(false));
    assert_eq!(h.editor().revision, 0);
}

#[test]
fn compact_settings_scroll_and_reopen_at_the_top() {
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
    assert!(gear.x > 540. && gear.y < 50.);
    h.click(gear);
    for name in [
        "检查更新…",
        "正文宽度…",
        "按需加载远程图片",
        "仅在此文稿按需加载",
    ] {
        assert!(visible(&mut h, name).y < 205.);
    }
    h.wheel(pos2(420., 155.), -850., Modifiers::NONE);
    for _ in 0..6 {
        h.idle();
    }
    visible(&mut h, "刷新图片与公式");
    h.key(Key::Escape, Modifiers::NONE);
    h.click(gear);
    let width = visible(&mut h, "正文宽度…");
    h.click(width);
    assert!(matches!(h.app.overlays.menu, Some(m) if m.kind == Menu::BodyWidth));
    h.key(Key::Escape, Modifiers::NONE);
    h.size = vec2(1280., 840.);
    h.app.prefs.sidebar = false;
    h.click_label(ph::GEAR_SIX);
    h.click_label("检查更新…");
    assert!(matches!(h.app.overlays.dialog, Some(Dialog::Updates)));
    assert_eq!(h.editor().revision, 0);
}
