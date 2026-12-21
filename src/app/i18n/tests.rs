use super::*;
use crate::app::Preferences;

#[test]
fn all_languages_and_old_preferences_round_trip() {
    for lang in Language::ALL {
        let prefs = Preferences {
            language: lang,
            ..Default::default()
        };
        let value = serde_json::to_value(&prefs).unwrap();
        let code = value["language"].as_str().unwrap();
        assert_eq!(Language::from_tag(code), Some(lang));
        let recovered: Preferences = serde_json::from_value(value).unwrap();
        assert_eq!(recovered.language, lang);
    }
    for data in [r#"{"dark":true}"#, r#"{"dark":true,"language":"future"}"#] {
        let prefs: Preferences = serde_json::from_str(data).unwrap();
        assert!(prefs.dark);
        assert_eq!(prefs.language, Language::Zh);
    }
    for (code, lang) in [
        ("zh-Hans-CN", Language::Zh),
        ("en_US.UTF-8", Language::En),
        ("JA-jp", Language::Ja),
        ("uk-UA", Language::Uk),
        ("fr_CA", Language::Fr),
    ] {
        assert_eq!(Language::from_tag(code), Some(lang));
    }
    assert_eq!(Language::from_tag("unknown"), None);
}

#[test]
fn locale_is_scoped_and_workers_keep_the_callers_language() {
    let job = {
        let _scope = Language::Fr.enter();
        assert_eq!(tr("偏好设置"), "Préférences");
        {
            let _other = Language::Ko.enter();
            assert_eq!(tr("偏好设置"), "환경 설정");
        }
        worker(|| tr("偏好设置"))
    };
    assert_eq!(std::thread::spawn(job).join().unwrap(), "Préférences");
    assert_eq!(tr("偏好设置"), "偏好设置");
    assert_eq!(
        format_message("{1} {0} {1}", &[&"未修改{7}", &9]),
        "9 未修改{7} 9"
    );
}

#[test]
fn every_translation_preserves_arguments() {
    let slots = regex::Regex::new(r"\{[0-9]+\}").unwrap();
    let placeholders = |s: &str| {
        let mut args = slots
            .find_iter(s)
            .map(|m| m.as_str().to_owned())
            .collect::<Vec<_>>();
        args.sort();
        args
    };
    for key in MESSAGES.keys() {
        assert!(!ENGINE.contains_key(key), "duplicate catalog key: {key}");
    }
    for (key, translations) in MESSAGES.iter().chain(ENGINE.iter()) {
        assert!(!key.trim().is_empty());
        let original = placeholders(key);
        for translation in translations {
            assert!(!translation.trim().is_empty(), "{key}");
            assert_eq!(
                original,
                placeholders(translation),
                "{key} -> {translation}"
            );
            if !original.is_empty() {
                let rest = slots.replace_all(translation, "");
                assert!(!rest.contains(['{', '}']), "{translation}");
            }
        }
    }
}

#[test]
fn literal_desktop_messages_have_translations() {
    use std::path::Path;
    fn check(dir: &Path, literal: &regex::Regex) {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                check(&path, literal);
            } else if path.extension().is_some_and(|ext| ext == "rs") {
                let source = std::fs::read_to_string(&path).unwrap();
                for captures in literal.captures_iter(&source) {
                    let key: String = serde_json::from_str(&captures[1]).unwrap();
                    assert!(
                        MESSAGES.contains_key(&key) || ENGINE.contains_key(&key),
                        "missing translation in {}: {key}",
                        path.display()
                    );
                }
            }
        }
    }
    let literal = regex::Regex::new(r#"\b(?:tr|msg)!\(\s*("(?:\\.|[^"\\])*")"#).unwrap();
    check(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("src/app"),
        &literal,
    );
}
