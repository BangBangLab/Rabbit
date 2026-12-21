//! No external network or user preference files in these tests.
use super::*;
use crate::app::{Cmd, art::Status, preferences::Preferences};
use std::sync::{
    Mutex,
    atomic::{AtomicBool, Ordering},
};

const URL: &str = "https://images.example.org/example.png";
const ALT: &str = "https://images.example.org/second.svg";
const IMAGE: &str = r#"<svg width="25" height="18" xmlns="http://www.w3.org/2000/svg"><rect width="25" height="18" fill="green"/></svg>"#;

fn track(h: &mut Harness) -> Arc<Mutex<Vec<String>>> {
    let log = Arc::new(Mutex::new(vec![]));
    let requests = log.clone();
    h.app.media.remote.set_fetch(move |url, _| {
        requests.lock().unwrap().push(url.to_owned());
        Ok(IMAGE.as_bytes().to_vec())
    });
    log
}

fn settle(h: &mut Harness) {
    h.idle();
    h.idle();
    h.until(|h| h.app.media.ready());
    h.idle();
}

fn state(h: &mut Harness, url: &str) -> Status {
    h.app.media.get(ArtKey::Remote(url.into()))
}

#[test]
fn older_preferences_stay_off_and_an_opt_in_round_trips() {
    let prefs: Preferences = serde_json::from_str(r#"{"wide":true}"#).unwrap();
    assert_eq!(prefs.body_width, crate::app::width::Width::Wide);
    assert!(!prefs.remote_images);
    let mut h = Harness::new(&format!("![封面]({URL})"));
    let requests = track(&mut h);
    assert!(!h.app.prefs.remote_images);
    settle(&mut h);
    h.key(Key::F5, Modifiers::NONE);
    settle(&mut h);
    assert!(matches!(state(&mut h, URL), Status::Blocked));
    assert!(requests.lock().unwrap().is_empty());
    h.app.apply(Cmd::RemoteImages);
    let persisted = serde_json::to_vec(&h.app.prefs).unwrap();
    assert!(
        serde_json::from_slice::<Preferences>(&persisted)
            .unwrap()
            .remote_images
    );
    settle(&mut h);
    assert!(matches!(state(&mut h, URL), Status::Ready(_)));
    assert_eq!(*requests.lock().unwrap(), [URL]);
    h.key(Key::F5, Modifiers::NONE);
    settle(&mut h);
    assert_eq!(*requests.lock().unwrap(), [URL, URL]);
    h.app.apply(Cmd::RemoteImages);
    settle(&mut h);
    assert!(matches!(state(&mut h, URL), Status::Blocked));
    assert!(h.app.media.remote.bytes(&URL.into()).is_none());
    assert_eq!(requests.lock().unwrap().len(), 2);
    assert!(!h.editor().dirty());
}

#[test]
fn only_settled_visible_urls_are_fetched_once() {
    let text = format!(
        "前言\n\n![封面]({URL})\n\n内文 ![]({URL}) 文末\n\n{}![结尾]({ALT})",
        "普通正文\n".repeat(2000)
    );
    let mut h = Harness::new(&text);
    let requests = track(&mut h);
    h.app.apply(Cmd::RemoteImages);
    h.idle();
    assert!(requests.lock().unwrap().is_empty());
    h.app.tab_mut().view.jump(text.rfind("![结尾]").unwrap());
    settle(&mut h);
    assert_eq!(*requests.lock().unwrap(), [ALT]);
    h.app.tab_mut().view.jump(0);
    settle(&mut h);
    assert_eq!(*requests.lock().unwrap(), [ALT, URL]);
    h.app.tab_mut().view.jump(text.rfind("![结尾]").unwrap());
    settle(&mut h);
    assert_eq!(*requests.lock().unwrap(), [ALT, URL]);
    assert_eq!(h.text(), text);
}

#[test]
fn source_never_requests_but_the_rendered_pane_loads_inline_and_table_images() {
    let text = format!(
        "前言\n\n一 ![]({URL}) 二\n\n| 说明 | 配图 |\n| --- | --- |\n| 甲 | ![图]({ALT}) |\n\n```\n![](https://skip.example.org/no)\n```"
    );
    let mut h = Harness::new(&text);
    let requests = track(&mut h);
    let image = h.view().rows.iter().flat_map(|r| &r.row.targets)
        .find(|t| matches!(&t.action, Action::Media(_, key) if matches!(&**key, ArtKey::Remote(u) if &**u == URL))).unwrap();
    assert!(image.rect.width() > 48.);
    h.key(Key::Slash, CTRL);
    assert!(h.view().source);
    h.app.apply(Cmd::RemoteImages);
    settle(&mut h);
    assert!(requests.lock().unwrap().is_empty());
    h.key(Key::Slash, CTRL_SHIFT);
    settle(&mut h);
    assert!(h.view().source && !h.other().source);
    assert!(matches!(state(&mut h, URL), Status::Ready(_)));
    assert!(matches!(state(&mut h, ALT), Status::Ready(_)));
    assert_eq!(requests.lock().unwrap().len(), 2);
    assert_eq!(h.text(), text);
}

#[test]
fn manual_preview_only_requests_one_url_retry_is_explicit_and_tab_scoped() {
    let text = format!("前言\n\n![封面]({URL})\n\n![第二张]({ALT})");
    let mut h = Harness::new(&text);
    let attempted = Arc::new(AtomicBool::new(false));
    let flag = attempted.clone();
    h.app.media.remote.set_fetch(move |url, _| {
        anyhow::ensure!(url == URL, "wrong URL");
        anyhow::ensure!(flag.swap(true, Ordering::Relaxed), "第一次加载失败");
        Ok(IMAGE.as_bytes().to_vec())
    });
    h.click(h.target(|a| matches!(a, Action::Enlarge(..))));
    assert!(h.app.overlays.viewer.is_some());
    assert!(!attempted.load(Ordering::Relaxed));
    h.click_label("仅加载这张图");
    settle(&mut h);
    assert!(matches!(state(&mut h, URL), Status::Error(_)));
    h.click_label("重新加载");
    settle(&mut h);
    assert!(matches!(state(&mut h, URL), Status::Ready(_)));
    assert!(matches!(state(&mut h, ALT), Status::Blocked));
    assert!(!h.app.prefs.remote_images);
    h.key(Key::Escape, Modifiers::NONE);
    assert!(h.app.overlays.viewer.is_none());
    assert_eq!(h.text(), text);
    let mut other = Tab::blank(2);
    other.edit = Editor::text(&text);
    h.app.add_tab(other);
    settle(&mut h);
    assert!(matches!(state(&mut h, URL), Status::Blocked));
    assert!(h.app.media.remote.bytes(&URL.into()).is_none());
}

#[test]
fn cancelling_slow_requests_discards_late_results_and_does_not_stall_local_media() {
    let mut h = Harness::new(&format!("首段\n\n![插图]({URL})\n\n正文 $x^2$"));
    let started = Arc::new(AtomicBool::new(false));
    let flag = started.clone();
    h.app.media.remote.set_fetch(move |_, stop| {
        flag.store(true, Ordering::Release);
        let start = std::time::Instant::now();
        while !stop.load(Ordering::Acquire) && start.elapsed() < Duration::from_secs(8) {
            std::thread::sleep(Duration::from_millis(1));
        }
        Ok(IMAGE.as_bytes().to_vec())
    });
    h.app.apply(Cmd::RemoteImages);
    h.until(|_| started.load(Ordering::Acquire));
    let key = ArtKey::Math("x^2".into(), false, false);
    let start = std::time::Instant::now();
    while !matches!(h.app.media.get(key.clone()), Status::Ready(_)) {
        assert!(start.elapsed() < Duration::from_secs(5));
        h.idle();
    }
    assert!(matches!(state(&mut h, URL), Status::Waiting));
    h.app.apply(Cmd::RemoteImages);
    settle(&mut h);
    assert!(matches!(state(&mut h, URL), Status::Blocked));
    assert!(h.app.media.remote.bytes(&URL.into()).is_none());
}

#[test]
fn localize_the_clicked_image_then_save_reopen_and_package_offline() {
    use rabbit_markdown::{assets, storage::Encoding};
    let dir = tempfile::tempdir().unwrap();
    let source = format!("# 图册\n\n![第一张](<{URL}> \"图一\")\n\n![同址]({URL})\n\n结尾");
    let mut h = Harness::new(&source);
    let requests = track(&mut h);
    h.click(h.target(|a| matches!(a, Action::Enlarge(..))));
    h.click_label("仅加载这张图");
    settle(&mut h);
    h.click_label("转为本地图片");
    h.drain();
    assert!(h.app.overlays.viewer.is_none());
    assert!(!h.app.prefs.remote_images);
    let names = assets::references(&h.editor().buf).unwrap();
    assert_eq!(names.len(), 1);
    let local = format!("rabbit-assets/{}", names.into_iter().next().unwrap());
    let expected = source.replacen(URL, &local, 1);
    assert_eq!(h.text(), expected);
    assert!(!dir.path().join(&local).exists());
    assert!(rabbit_markdown::media::picture(&local, &h.app.tab().images).is_ok());
    h.key(Key::Z, CTRL);
    assert_eq!(h.text(), source);
    h.key(Key::Y, CTRL);
    assert_eq!(h.text(), expected);
    let path = dir.path().join("旅行.md");
    h.app.save_to(path.clone(), Encoding::Utf8, false);
    h.drain();
    assert!(!h.editor().dirty());
    assert!(dir.path().join(&local).is_file());
    let (tab, _) = Tab::open(&path).unwrap();
    assert_eq!(tab.edit.buf.full_text().unwrap(), expected);
    assert!(rabbit_markdown::media::picture(&local, &tab.images).is_ok());
    let plan = assets::bundle::Plan::inspect(
        tab.edit.buf.clone(),
        tab.images.clone(),
        "旅行.md",
        |_| Ok(()),
    )
    .unwrap();
    let zip = dir.path().join("带图.zip");
    h.app.write_bundle(plan, zip.clone());
    h.drain();
    let zip = zip::ZipArchive::new(std::fs::File::open(zip).unwrap()).unwrap();
    assert_eq!(zip.len(), 2);
    assert_eq!(*requests.lock().unwrap(), [URL]);
}

#[test]
fn failed_load_or_stale_localization_never_replaces_new_text() {
    let original = format!("![原图]({URL})");
    let mut h = Harness::new(&original);
    let at = original.find('原').unwrap();
    let localize = |h: &mut Harness| {
        h.app
            .localize_picture(at, URL.into(), IMAGE.as_bytes().into())
    };
    localize(&mut h);
    h.app.tab_mut().edit.insert("新内容");
    h.drain();
    assert_eq!(h.text(), format!("新内容{original}"));
    h.app.tab_mut().edit.undo();
    localize(&mut h);
    let mut second = Tab::blank(2);
    second.edit = Editor::text(&original);
    h.app.add_tab(second);
    h.drain();
    assert_eq!(h.text(), original);
    h.app.switch(0);
    assert_eq!(h.text(), original);
    localize(&mut h);
    h.app.discard(0);
    h.drain();
    assert_eq!(h.text(), original);
    h.app
        .localize_picture(at, URL.into(), b"bad".as_slice().into());
    h.drain();
    assert!(matches!(h.app.overlays.dialog, Some(Dialog::Error(_))));
    assert_eq!(h.text(), original);
}

#[test]
fn document_only_permission_stays_in_one_tab_and_is_reversible() {
    let text = format!("前言\n\n![封面]({URL})\n\n![第二张]({ALT})");
    let mut h = Harness::new(&text);
    let requests = track(&mut h);
    h.click(h.target(|a| matches!(a, Action::Enlarge(..))));
    h.click_label("仅在此文稿按需加载");
    settle(&mut h);
    assert!(h.app.loads_images() && !h.app.prefs.remote_images);
    assert_eq!(requests.lock().unwrap().len(), 2);
    h.key(Key::Escape, Modifiers::NONE);
    let mut tab = Tab::blank(2);
    tab.edit = Editor::text(&text);
    h.app.add_tab(tab);
    settle(&mut h);
    assert!(!h.app.loads_images());
    assert!(matches!(state(&mut h, URL), Status::Blocked));
    assert_eq!(requests.lock().unwrap().len(), 2);
    h.app.switch(0);
    settle(&mut h);
    assert!(h.app.loads_images());
    h.app.apply(Cmd::RemoteDocument);
    assert!(!h.app.loads_images() && h.app.tab().remote_images.is_none());
    h.app.apply(Cmd::RemoteImages);
    h.app.apply(Cmd::RemoteDocument);
    settle(&mut h);
    assert!(!h.app.loads_images() && h.app.prefs.remote_images);
    assert_eq!(requests.lock().unwrap().len(), 4);
    h.app.switch(1);
    settle(&mut h);
    assert!(h.app.loads_images());
    h.app.apply(Cmd::RemoteImages);
    assert!(
        h.app
            .session
            .tabs()
            .iter()
            .all(|t| t.remote_images.is_none())
    );
    assert!(!h.app.loads_images());
}
