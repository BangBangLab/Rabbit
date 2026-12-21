use super::*;
use std::sync::atomic::AtomicUsize;

fn frame(loader: &mut Loader, ctx: &Context, time: f64, urls: &[Address]) {
    let input = eframe::egui::RawInput {
        time: Some(time),
        ..Default::default()
    };
    let _ = ctx.run_ui(input, |ui| {
        loader.update(ui.ctx());
        for u in urls {
            loader.observe(u, false);
        }
        loader.dispatch(ui.ctx());
    });
}

#[test]
fn cache_pressure_does_not_redownload_every_frame() {
    let mut loader = Loader::default();
    loader.configure(true, 1);
    loader.cache.resize(NonZeroUsize::new(1).unwrap());
    let count = Arc::new(AtomicUsize::new(0));
    let n = count.clone();
    loader.set_fetch(move |_, _| {
        n.fetch_add(1, Ordering::Relaxed);
        Ok(br#"<svg width="12" height="12" xmlns="http://www.w3.org/2000/svg"/>"#.to_vec())
    });
    let ctx = Context::default();
    let urls: Vec<Address> = (0..4)
        .map(|i| format!("https://example.org/{i}").into())
        .collect();
    let mut t = 0.;
    let mut advance = |loader: &mut Loader, visible: &[Address]| {
        let start = std::time::Instant::now();
        loop {
            t += 0.2;
            frame(loader, &ctx, t, visible);
            assert!(loader.active.len() <= CONCURRENT);
            if loader.idle() {
                break;
            }
            assert!(start.elapsed() < Duration::from_secs(5));
            std::thread::yield_now();
        }
    };
    for _ in 0..12 {
        advance(&mut loader, &urls);
    }
    assert_eq!(count.load(Ordering::Relaxed), 4);
    assert_eq!(loader.cache.len(), 1);
    let missing = urls.iter().find(|u| loader.bytes(u).is_none()).unwrap();
    assert!(matches!(loader.status(missing), Status::Error(_)));
    loader.request_once(missing);
    advance(&mut loader, &urls);
    assert_eq!(count.load(Ordering::Relaxed), 5);
    assert!(matches!(loader.status(missing), Status::Ready(_)));
    advance(&mut loader, &[]);
    advance(&mut loader, &urls);
    assert_eq!(count.load(Ordering::Relaxed), 8);
    loader.clear();
    assert_eq!(loader.used, 0);
}

#[test]
fn leaving_the_viewport_cancels_requests_without_unbounded_replacements() {
    let mut loader = Loader::default();
    loader.configure(true, 1);
    let release = Arc::new(AtomicBool::new(false));
    let gate = release.clone();
    loader.set_fetch(move |_, stop| {
        let start = std::time::Instant::now();
        while !gate.load(Ordering::Acquire) && start.elapsed() < Duration::from_secs(5) {
            std::thread::sleep(Duration::from_millis(1));
        }
        anyhow::ensure!(!stop.load(Ordering::Acquire), "cancelled");
        Ok(Vec::new())
    });
    let ctx = Context::default();
    let urls: Vec<Address> = (0..6)
        .map(|i| format!("https://example.org/{i}").into())
        .collect();
    frame(&mut loader, &ctx, 0., &urls);
    assert!(loader.active.is_empty());
    frame(&mut loader, &ctx, 0.2, &urls);
    assert_eq!(loader.active.len(), CONCURRENT);
    frame(&mut loader, &ctx, 0.4, &urls[2..]);
    frame(&mut loader, &ctx, 0.6, &urls[2..]);
    assert_eq!(loader.active.len(), CONCURRENT);
    assert!(loader.active.values().all(|c| c.load(Ordering::Acquire)));
    loader.clear();
    release.store(true, Ordering::Release);
    let start = std::time::Instant::now();
    while !loader.idle() {
        assert!(start.elapsed() < Duration::from_secs(5));
        assert!(!loader.update(&ctx));
        std::thread::yield_now();
    }
    assert!(loader.cache.is_empty());
}

#[test]
fn failed_images_follow_language_switches_without_another_request() {
    use crate::app::i18n::Language;
    let mut loader = Loader::default();
    let url: Address = "https://example.org/missing".into();
    let stop = Arc::new(AtomicBool::new(false));
    loader.active.insert(url.clone(), stop);
    loader
        .sender
        .send(Reply {
            url: url.clone(),
            result: Err("图片网站返回 HTTP 404。".into()),
        })
        .unwrap();
    assert!(loader.update(&Context::default()));
    assert!(matches!(loader.status(&url), Status::Error(e) if &*e == "图片网站返回 HTTP 404。"));
    let _lang = Language::En.enter();
    assert!(
        matches!(loader.status(&url), Status::Error(e) if &*e == "Image host returned HTTP 404.")
    );
    assert!(loader.idle());
}
