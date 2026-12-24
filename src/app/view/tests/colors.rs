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

fn logo_texture_update(ctx: &Context, app: &mut Rabbit, events: Vec<Event>) -> Option<ColorImage> {
    let input = RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1080., 760.))),
        max_texture_side: Some(8192),
        time: Some(ctx.input(|i| i.time) + 0.18),
        events,
        ..Default::default()
    };
    let logo_id = app.logo.id();
    let mut output = ctx.run_ui(input, |ui| app.frame(ui));
    let image = output.textures_delta.set.iter().find_map(|(id, deltas)| {
        if *id != logo_id {
            return None;
        }
        deltas.last().map(|delta| {
            let ImageData::Color(image) = &delta.image;
            (**image).clone()
        })
    });
    output.textures_delta.clear();
    image
}

#[test]
fn logo_texture_matches_startup_preferences_and_updates_on_theme_change() {
    let ctx = Context::default();
    let prefs = Preferences {
        color_theme: ColorTheme::Almond,
        dark: true,
        ..Preferences::default()
    };
    let mut app = Rabbit::build_with_prefs(ctx.clone(), prefs);
    let initial = logo_texture_update(&ctx, &mut app, vec![]).expect("initial logo texture upload");
    assert_eq!(
        initial.pixels(),
        crate::app::art::logo_image(ColorTheme::Almond, true).pixels()
    );

    // No-op theme update should not re-upload the logo texture.
    app.set_colors(ColorTheme::Almond, true);
    assert!(logo_texture_update(&ctx, &mut app, vec![]).is_none());

    // Switching color themes and toggling dark mode updates the shared UI logo texture.
    for dark in [false, true] {
        for theme in ColorTheme::ALL {
            if theme == app.prefs.color_theme && dark == app.prefs.dark {
                continue;
            }
            app.set_colors(theme, dark);
            let updated = logo_texture_update(&ctx, &mut app, vec![])
                .unwrap_or_else(|| panic!("missing logo update for ({theme:?}, dark={dark})"));
            assert_eq!(
                updated.pixels(),
                crate::app::art::logo_image(theme, dark).pixels()
            );
        }
    }

    // Toggling Cmd::Dark alone also refreshes the logo.
    let was_dark = app.prefs.dark;
    let current_theme = app.prefs.color_theme;
    app.apply(Cmd::Dark);
    let toggled = logo_texture_update(&ctx, &mut app, vec![]).expect("dark toggle logo update");
    assert_eq!(
        toggled.pixels(),
        crate::app::art::logo_image(current_theme, !was_dark).pixels()
    );
}

#[test]
fn interactive_color_picker_updates_sidebar_logo_texture() {
    let mut h = Harness::new("测试主题切换");
    h.click_label(ph::GEAR_SIX);
    h.click_label("主题配色…");
    let release = |pos| {
        vec![
            Event::PointerMoved(pos),
            Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed: false,
                modifiers: Modifiers::NONE,
            },
        ]
    };
    let pos = h.label_pos(ColorTheme::Leaf.name());
    h.pointer(pos, true, Modifiers::NONE);
    let updated = logo_texture_update(&h.ctx, &mut h.app, release(pos))
        .expect("logo update on clicking Leaf");
    assert_eq!(
        updated.pixels(),
        crate::app::art::logo_image(ColorTheme::Leaf, false).pixels()
    );
    let dark_pos = h.label_pos("深色");
    h.pointer(dark_pos, true, Modifiers::NONE);
    let dark_updated = logo_texture_update(&h.ctx, &mut h.app, release(dark_pos))
        .expect("logo update on clicking Dark");
    assert_eq!(
        dark_updated.pixels(),
        crate::app::art::logo_image(ColorTheme::Leaf, true).pixels()
    );
    let arrow = vec![Event::Key {
        key: Key::ArrowRight,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::NONE,
    }];
    let key_updated = logo_texture_update(&h.ctx, &mut h.app, arrow)
        .expect("logo update on arrow-key theme switch");
    assert_eq!(h.app.prefs.color_theme, ColorTheme::Almond);
    assert_eq!(
        key_updated.pixels(),
        crate::app::art::logo_image(ColorTheme::Almond, true).pixels()
    );
}
