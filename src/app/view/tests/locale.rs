use super::*;
use crate::app::{Cmd, Preferences, i18n::Language};
use egui_phosphor::regular as ph;

#[test]
fn language_switch_is_live_and_preserves_file_names_code_and_selections() {
    let text = "设置\n\n~~~rust\nlet 编辑 = 0;\n~~~\n";
    let mut h = Harness::new(text);
    h.app.tab_mut().title = "偏好设置".into();
    h.app.apply(Cmd::Split);
    h.click_label(ph::GEAR_SIX);
    let initial = h.editor().sel;
    for lang in Language::ALL.into_iter().skip(1).chain([Language::Zh]) {
        let active = h.app.prefs.language;
        h.click_label(active.native_name());
        h.click_label(lang.native_name());
        assert_eq!(h.app.prefs.language, lang);
        let _language = lang.enter();
        h.label_pos(tr!("界面语言"));
        h.label_pos(tr!("文件与恢复"));
        let prefs: Preferences =
            serde_json::from_slice(&serde_json::to_vec(&h.app.prefs).unwrap()).unwrap();
        assert_eq!(prefs.language, lang);
        assert!(matches!(h.app.overlays.dialog, Some(Dialog::Settings(_))));
        assert_eq!(h.editor().sel, initial);
        assert_eq!(h.app.tab().title, "偏好设置");
        assert_eq!(h.text(), text);
        assert_eq!(h.editor().revision, 0);
        assert!(h.view().key.is_some() && h.other().key.is_some());
        let rendered = if h.view().source { h.other() } else { h.view() };
        let tip = rendered
            .rows
            .iter()
            .flat_map(|p| &p.row.targets)
            .find(|t| matches!(t.action, Action::FoldCode(_)))
            .unwrap();
        assert_eq!(tip.tip, tr!("折叠代码块"));
    }
}

#[test]
fn localized_command_search_opens_preferences_without_touching_user_text() {
    let mut h = Harness::new("Unchanged");
    for lang in Language::ALL {
        let _language = lang.enter();
        h.app.apply(Cmd::UiLanguage(lang));
        h.key(Key::P, CTRL_SHIFT);
        h.event(Event::Text(tr!("偏好设置").to_owned()));
        h.idle();
        h.key(Key::Enter, Modifiers::NONE);
        assert!(
            matches!(h.app.overlays.dialog, Some(Dialog::Settings(_))),
            "{lang:?}"
        );
        h.key(Key::Escape, Modifiers::NONE);
        assert_eq!(h.text(), "Unchanged");
    }
}

#[test]
fn bundled_fonts_cover_language_names_and_distinctive_letters() {
    let h = Harness::new("");
    h.ctx.fonts_mut(|fonts| {
        for c in "ҐґЄєІіЇїЩщÄäÖöÜüßÉéÈèÊêÀàÇçŒœÙùÙìò".chars().chain(
            Language::ALL
                .iter()
                .flat_map(|lang| lang.native_name().chars()),
        ) {
            for face in [font(14.), bold(14.)] {
                assert!(fonts.has_glyph(&face, c), "missing {c}");
            }
        }
    });
}

#[test]
fn update_actions_stay_separate_and_clickable_in_each_language() {
    for lang in Language::ALL {
        let _scope = lang.enter();
        let mut h = Harness::new("Local text");
        h.size = vec2(640., 420.);
        h.app.apply(Cmd::UiLanguage(lang));
        h.app.updates.sample("1.2.3");
        h.app.apply(Cmd::Updates);
        let skip = h.label_pos(tr!("忽略这个版本"));
        let download = h.label_pos(tr!("仅下载"));
        assert!(download.y > skip.y + 14., "{lang:?}");
        h.click_label(tr!("忽略这个版本"));
        assert_eq!(
            h.app.prefs.ignored_update.as_deref(),
            Some("1.2.3"),
            "{lang:?}"
        );
        h.click_label(tr!("恢复此版本提示"));
        assert_eq!(h.app.prefs.ignored_update, None);
        h.click_label(tr!("关闭"));
        assert!(h.app.overlays.dialog.is_none());
        assert_eq!(h.text(), "Local text");
    }
}

#[test]
fn only_new_placeholders_are_localized() {
    use rabbit_markdown::edit::Format;
    for lang in Language::ALL {
        let _language = lang.enter();
        let mut h = Harness::new("");
        h.app.apply(Cmd::UiLanguage(lang));
        h.app.apply(Cmd::Format(Format::Bold));
        assert_eq!(h.editor().selected(), tr!("粗体"));
        h.app.apply(Cmd::New);
        h.app.tab_mut().edit.insert("粗体");
        h.app.tab_mut().edit.select_all();
        h.app.apply(Cmd::Format(Format::Bold));
        assert_eq!(h.text(), "**粗体**");
    }
}
