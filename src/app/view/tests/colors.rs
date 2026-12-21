use super::*;
use crate::app::{Cmd, Menu, Preferences};
use egui_phosphor::regular as ph;

#[test]
fn theme_setting_round_trips_and_old_files_keep_other_preferences() {
    for raw in [
        r#"{"dark":true,"zoom":120}"#,
        r#"{"dark":true,"zoom":120,"color_theme":"future"}"#,
    ] {
        let mut prefs: Preferences = serde_json::from_str(raw).unwrap();
        assert_eq!(prefs.color_theme, ColorTheme::Classic);
        for theme in ColorTheme::ALL {
            prefs.color_theme = theme;
            let new: Preferences =
                serde_json::from_slice(&serde_json::to_vec(&prefs).unwrap()).unwrap();
            assert_eq!(new.palette().color_theme, theme);
            assert!(new.dark);
            assert_eq!(new.zoom, 120);
        }
    }
}

#[test]
fn colors_are_live_in_both_panes_and_do_not_move_the_reader() {
    let text = "一段正文，含有链接和强调。\n\n".repeat(2500);
    let mut h = Harness::new(&text);
    h.size = vec2(1450., 805.);
    h.app.apply(Cmd::Split);
    h.app.tab_mut().view.jump(text.len() / 2);
    h.idle();
    h.idle();
    let selected = h.editor().sel;
    let anchor = h.view().anchor;
    h.click_label(ph::GEAR_SIX);
    h.click_label("主题配色…");
    for theme in [ColorTheme::Mist, ColorTheme::Leaf, ColorTheme::Classic] {
        h.click_label(theme.name());
        assert_eq!(h.app.prefs.color_theme, theme);
        for view in [h.view(), h.other()] {
            let key = view.key.unwrap();
            assert_eq!(key.color_theme, theme);
            assert!(!key.dark);
        }
        assert_eq!(h.view().anchor, anchor);
    }
    h.click_label("深色");
    assert!(h.app.prefs.dark && h.view().key.unwrap().dark && h.other().key.unwrap().dark);
    h.key(Key::ArrowRight, Modifiers::NONE);
    assert_eq!(h.app.prefs.color_theme, ColorTheme::Mist);
    h.key(Key::ArrowDown, Modifiers::NONE);
    assert_eq!(h.app.prefs.color_theme, ColorTheme::Rose);
    h.key(Key::Escape, Modifiers::NONE);
    h.app.apply(Cmd::Dark);
    assert!(!h.app.prefs.dark);
    assert_eq!(h.app.prefs.color_theme, ColorTheme::Rose);
    assert_eq!(h.editor().sel, selected);
    assert_eq!(h.editor().revision, 0);
    assert_eq!(h.text(), text);
}

#[test]
fn all_themes_are_reachable_without_a_sidebar_or_scroll() {
    let mut h = Harness::new("小窗口");
    h.size = vec2(640., 420.);
    h.click_label(ph::GEAR_SIX);
    h.click_label("主题配色…");
    assert!(matches!(h.app.overlays.menu, Some(m) if m.kind == Menu::Colors));
    for theme in ColorTheme::ALL {
        let pos = h.label_pos(theme.name());
        assert!(Rect::from_min_size(Pos2::ZERO, h.size).contains(pos));
        h.click(pos);
        assert_eq!(h.app.prefs.color_theme, theme);
    }
    h.click_label("深色");
    h.click_label("浅色");
    h.click(pos2(50., 380.));
    assert!(h.app.overlays.menu.is_none());
    assert_eq!(h.editor().revision, 0);
}
