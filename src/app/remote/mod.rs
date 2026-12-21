//! Remote image state belongs to the desktop viewer. Measurement, import,
//! conversion and packaging never have a network client.
mod http;
#[cfg(test)]
mod tests;

use super::art::{Cached, Status, Texture};
use anyhow::Result;
use eframe::egui::Context;
use lru::LruCache;
use rabbit_markdown::media::{self, Artwork};
use std::{
    collections::{HashMap, HashSet},
    num::NonZeroUsize,
    sync::{
        Arc, OnceLock,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::Duration,
};

pub(super) use http::is_web;
pub(super) fn host(url: &str) -> String {
    http::parse(url)
        .ok()
        .and_then(|u| u.host_str().map(str::to_owned))
        .unwrap_or_else(|| tr!("地址不可用").into())
}
const SETTLE: f64 = 0.14;
const CONCURRENT: usize = 2;
const BUDGET: usize = 96 * 1024 * 1024;

type Address = Arc<str>;
type Download = dyn Fn(&str, &AtomicBool) -> Result<Vec<u8>> + Send + Sync;
struct Reply {
    url: Address,
    result: Result<(Artwork, Vec<u8>), String>,
}
struct Entry {
    state: Cached,
    data: Option<Arc<[u8]>>,
}
impl Entry {
    fn cost(&self) -> usize {
        self.state.bytes() + self.data.as_ref().map_or(0, |b| b.len())
    }
}

pub(super) struct Loader {
    automatic: bool,
    tab: u64,
    fetch: Arc<Download>,
    sender: mpsc::Sender<Reply>,
    replies: mpsc::Receiver<Reply>,
    // Only the final painted rows are permitted to register demand.
    visible: Vec<Address>,
    since: HashMap<Address, f64>,
    // A large image evicted while it is still on screen must not cause a
    // continuous cycle of network requests and texture uploads.
    completed: HashSet<Address>,
    active: HashMap<Address, Arc<AtomicBool>>,
    manual: Option<Address>,
    cache: LruCache<Address, Entry>,
    used: usize,
}
impl Default for Loader {
    fn default() -> Self {
        let client = OnceLock::new();
        let (sender, replies) = mpsc::channel();
        Self {
            automatic: false,
            tab: 0,
            fetch: Arc::new(move |raw, stop| {
                http::fetch(client.get_or_init(http::client), raw, stop)
            }),
            sender,
            replies,
            visible: Vec::new(),
            since: HashMap::new(),
            completed: HashSet::new(),
            active: HashMap::new(),
            manual: None,
            cache: LruCache::new(NonZeroUsize::new(128).unwrap()),
            used: 0,
        }
    }
}

impl Loader {
    #[cfg(test)]
    pub(super) fn idle(&self) -> bool {
        self.active.is_empty() && self.manual.is_none() && self.since.is_empty()
    }
    #[cfg(test)]
    pub(super) fn set_fetch(
        &mut self,
        fetch: impl Fn(&str, &AtomicBool) -> Result<Vec<u8>> + Send + Sync + 'static,
    ) {
        self.fetch = Arc::new(fetch);
    }

    pub(super) fn configure(&mut self, enabled: bool, tab: u64) -> bool {
        // A one-off preview cannot grant access to a different document.
        let reset = enabled != self.automatic || (!enabled && self.tab != tab);
        if reset {
            self.clear();
        }
        if self.tab != tab {
            self.since.clear();
            self.completed.clear();
        }
        self.tab = tab;
        self.automatic = enabled;
        reset
    }

    pub(super) fn clear(&mut self) {
        for cancel in self.active.values() {
            cancel.store(true, Ordering::Release);
        }
        // Leave cancelled jobs counted until they return. Rapidly toggling
        // the preference must never spawn unbounded workers.
        self.manual = None;
        self.completed.clear();
        self.since.clear();
        self.visible.clear();
        self.cache.clear();
        self.used = 0;
    }

    pub(super) fn status(&self, url: &Address) -> Status {
        if let Some(hit) = self.cache.peek(url) {
            hit.state.status()
        } else if self.automatic && self.completed.contains(url) {
            Status::Error(tr!("为节省内存，这张图片已从缓存中移除。").into())
        } else if self.automatic
            || self.manual.as_ref() == Some(url)
            || self
                .active
                .get(url)
                .is_some_and(|stop| !stop.load(Ordering::Acquire))
        {
            Status::Waiting
        } else {
            Status::Blocked
        }
    }
    pub(super) fn bytes(&self, url: &Address) -> Option<Arc<[u8]>> {
        self.cache.peek(url)?.data.clone()
    }
    pub(super) fn request_once(&mut self, url: &Address) {
        if let Some(old) = self.cache.pop(url) {
            self.used = self.used.saturating_sub(old.cost());
        }
        self.completed.remove(url);
        self.manual = Some(url.clone());
        self.observe(url, true);
    }
    pub(super) fn tracking(&self) -> bool {
        self.automatic || self.manual.is_some() || !self.active.is_empty()
    }
    pub(super) fn observe(&mut self, url: &Address, priority: bool) {
        if !self.automatic && self.manual.as_ref() != Some(url) && !self.active.contains_key(url) {
            return;
        }
        if priority {
            self.visible.retain(|u| u != url);
            self.visible.insert(0, url.clone());
        } else if self.visible.len() < 128 && !self.visible.contains(url) {
            self.visible.push(url.clone());
        }
    }

    /// Run once after layout and overlays. Only URLs that have stayed on
    /// screen across frames can use a slot. No speculative FIFO builds up.
    pub(super) fn dispatch(&mut self, ctx: &Context) {
        if self.visible.is_empty()
            && self.since.is_empty()
            && self.active.is_empty()
            && self.completed.is_empty()
            && self.manual.is_none()
        {
            return;
        }
        let now = ctx.input(|i| i.time);
        self.since.retain(|url, _| self.visible.contains(url));
        self.completed.retain(|url| self.visible.contains(url));
        for (url, cancel) in &self.active {
            if !self.visible.contains(url) {
                cancel.store(true, Ordering::Release);
            }
        }
        if self
            .manual
            .as_ref()
            .is_some_and(|u| !self.visible.contains(u))
        {
            self.manual = None;
        }
        let mut visible = std::mem::take(&mut self.visible);
        for url in visible.drain(..) {
            if self.cache.get(&url).is_some() {
                self.completed.insert(url);
                continue;
            }
            if self.active.contains_key(&url) || self.completed.contains(&url) {
                continue;
            }
            let once = self.manual.as_ref() == Some(&url);
            if !once && !self.automatic {
                continue;
            }
            let first = *self.since.entry(url.clone()).or_insert(now);
            if self.active.len() >= CONCURRENT {
                continue;
            }
            if !once && now - first < SETTLE {
                ctx.request_repaint_after(Duration::from_secs_f64(
                    (SETTLE - (now - first)).min(SETTLE),
                ));
                continue;
            }
            if once {
                self.manual = None;
            }
            self.since.remove(&url);
            self.start(url, ctx);
        }
        self.visible = visible;
    }

    fn start(&mut self, url: Address, ctx: &Context) {
        let stop = Arc::new(AtomicBool::new(false));
        self.active.insert(url.clone(), stop.clone());
        let sender = self.sender.clone();
        let fetch = self.fetch.clone();
        let paint = ctx.clone();
        let failed = url.clone();
        let job = std::thread::Builder::new()
            .name("rabbit-remote-image".into())
            .stack_size(8 * 1024 * 1024)
            // Cache only the safe, original top-level message. The UI
            // translates it on demand without fetching the image again.
            .spawn(move || {
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    let bytes = fetch(&url, &stop)?;
                    anyhow::ensure!(!stop.load(Ordering::Acquire), tr!("已停止加载。"));
                    let art = media::decode_picture(&bytes).map_err(|_| {
                        anyhow::anyhow!(tr!("图片格式不支持、文件损坏或尺寸过大。"))
                    })?;
                    Ok::<_, anyhow::Error>((art, bytes))
                }))
                .unwrap_or_else(|_| Err(anyhow::anyhow!(tr!("无法读取此图片。"))))
                .map_err(|err| err.to_string());
                if sender.send(Reply { url, result }).is_ok() {
                    paint.request_repaint();
                }
            });
        if job.is_err() {
            let _ = self.sender.send(Reply {
                url: failed,
                result: Err("无法启动图片加载任务。".into()),
            });
            ctx.request_repaint();
        }
    }

    pub(super) fn update(&mut self, ctx: &Context) -> bool {
        let mut changed = false;
        while let Ok(Reply { url, result }) = self.replies.try_recv() {
            let Some(cancel) = self.active.remove(&url) else {
                continue;
            };
            if cancel.load(Ordering::Acquire) {
                continue;
            }
            changed = true;
            let entry = match result {
                Ok((art, bytes)) => Entry {
                    state: Cached::Ready(Texture::upload(ctx, art)),
                    data: Some(bytes.into()),
                },
                Err(error) => Entry {
                    state: Cached::Error(error.into()),
                    data: None,
                },
            };
            self.completed.insert(url.clone());
            self.used += entry.cost();
            if let Some((_, removed)) = self.cache.push(url, entry) {
                self.used = self.used.saturating_sub(removed.cost());
            }
            while self.used > BUDGET && self.cache.len() > 1 {
                if let Some((_, removed)) = self.cache.pop_lru() {
                    self.used = self.used.saturating_sub(removed.cost());
                }
            }
        }
        changed
    }
}

impl Drop for Loader {
    fn drop(&mut self) {
        self.clear();
    }
}
