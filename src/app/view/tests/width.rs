use super::*;
use crate::app::{Cmd, Menu, preferences::Preferences, width::Width};

fn width(h: &Harness) -> f32 {
    h.view().key.unwrap().rect.width()
}

#[test]
fn high_dpi_default_and_live_controls_preserve_the_document() {
    let text = format!(
        "# 宽度调整\n\n{}\n\n结尾",
        "春天的风从山谷吹来，清晨的湖面映出了树影。".repeat(85)
    );
    let mut h = Harness::new(&text);
    h.size = vec2(2560., 1390.);
    h.idle();
    let initial = width(&h);
    let pane = h.size.x - h.app.prefs.sidebar_width;
    assert!((0.64..0.72).contains(&(initial / pane)));
    let original = h.editor().sel;
    h.click_label("正文宽度");
    assert!(matches!(h.app.overlays.menu,Some(m) if m.kind==Menu::BodyWidth));
    h.click_label("阅读");
    assert_eq!(width(&h), 770.);
    h.click_label("宽幅");
    assert!(width(&h) > initial);
    h.click_label("铺满");
    assert_eq!(width(&h), pane - 48.);
    let minus = h.label_pos("−");
    let plus = h.label_pos("+");
    let start = minus.lerp(plus, 0.8);
    let end = minus.lerp(plus, 0.4);
    h.pointer(start, true, Modifiers::NONE);
    h.event(Event::PointerMoved(end));
    h.pointer(end, false, Modifiers::NONE);
    h.idle();
    let Width::Percent(n) = h.app.prefs.body_width else {
        panic!("custom slider width")
    };
    assert!((51..=61).contains(&n), "{n}");
    assert!((width(&h) - (pane - 48.) * f32::from(n) / 100.).abs() < 1.);
    h.click_label("+");
    assert_eq!(h.app.prefs.body_width, Width::Percent(n + 5));
    h.click_label("恢复默认");
    assert_eq!(width(&h), initial);
    h.key(Key::Escape, Modifiers::NONE);
    assert!(h.app.overlays.menu.is_none());
    assert_eq!(h.text(), text);
    assert_eq!(h.editor().sel, original);
    assert_eq!(h.editor().revision, 0);
    assert_eq!(h.app.prefs.zoom, 100);
}

#[test]
fn automatic_and_custom_widths_survive_modes_and_small_windows() {
    let mut h = Harness::new("一行正文\n\n第二段");
    h.size = vec2(2100., 800.);
    h.key(Key::Slash, CTRL);
    assert_eq!(h.view().width_ratio(), Some(100));
    h.app.apply(Cmd::BodyWidth);
    h.click_label("阅读");
    assert_eq!(width(&h), 770.);
    h.click_label("铺满");
    h.click_label("−");
    h.key(Key::Enter, Modifiers::NONE);
    assert!(h.app.overlays.menu.is_none());
    h.key(Key::Slash, CTRL_SHIFT);
    assert_eq!(h.view().width_ratio(), Some(95));
    assert_eq!(h.other().width_ratio(), Some(95));
    h.size = vec2(640., 420.);
    h.idle();
    assert!(h.view().key.unwrap().rect.width() > 170.);
    assert!(h.other().key.unwrap().rect.width() > 170.);
    h.app.apply(Cmd::BodyWidth);
    h.click_label("自适应");
    h.key(Key::Escape, Modifiers::NONE);
    assert_eq!(h.app.prefs.body_width, Width::Auto);
    assert_eq!(h.text(), "一行正文\n\n第二段");
}

#[test]
fn width_preference_supports_legacy_settings_and_clamps_custom_input() {
    for (raw, expected) in [
        (r#"{}"#, Width::Auto),
        (r#"{"wide":false}"#, Width::Auto),
        (r#"{"wide":true}"#, Width::Wide),
        (r#"{"body_width":{"Percent":75}}"#, Width::Percent(75)),
        (
            r#"{"body_width":{"Percent":1}}"#,
            Width::Percent(Width::MIN),
        ),
        (r#"{"body_width":{"Percent":199}}"#, Width::Percent(100)),
    ] {
        let prefs: Preferences = serde_json::from_str(raw).unwrap();
        assert_eq!(prefs.body_width, expected);
        let value = serde_json::to_string(&prefs).unwrap();
        assert!(!value.contains("\"wide\""));
        let new: Preferences = serde_json::from_str(&value).unwrap();
        assert_eq!(new.body_width, expected);
    }
}

#[test]
fn changing_width_while_reading_does_not_jump_back_to_the_invisible_caret() {
    let text = "正在阅读比较长的文稿。\n".repeat(2100);
    let at = text.len() / 2;
    let mut h = Harness::new(&text);
    h.size = vec2(2000., 900.);
    h.app.tab_mut().view.jump(at);
    h.idle();
    let before = h.view().anchor;
    h.click_label("正文宽度");
    h.click_label("阅读");
    h.key(Key::Escape, Modifiers::NONE);
    assert!(h.view().anchor.abs_diff(before) < 110);
    assert_eq!(h.editor().sel.head, 0);
}

#[cfg(windows)]
#[test]
fn windows_keyboard_symbols_use_the_system_fallback() {
    use rabbit_markdown::media::{self, Face};
    if media::font_path(Face::Symbols).is_some() {
        let h = Harness::new("在 macOS 上使用 ⌘ 和 ⌥。");
        h.ctx.fonts_mut(|fonts| {
            for c in ['⌘', '⌥'] {
                assert!(fonts.has_glyph(&font(14.), c));
                assert!(fonts.has_glyph(&mono(14.), c));
            }
        });
    }
}
