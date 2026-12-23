//! Bounded background queue, deduplication, and a byte-budgeted GPU cache.
use super::{i18n::ErrorChain, remote};
use eframe::egui::*;
use lru::LruCache;
use rabbit_markdown::media::{self, Artwork};
use std::{
    collections::HashSet,
    num::NonZeroUsize,
    path::PathBuf,
    sync::{Arc, mpsc},
};

#[derive(Clone, PartialEq, Eq, Hash)]
pub enum Key {
    Math(String, bool, bool),
    Diagram(String, bool),
    OpenUi(String, bool),
    Picture(String, PathBuf),
    Remote(Arc<str>),
    Thumbnail(rabbit_markdown::assets::bundle::Preview),
}
impl Key {
    pub fn picture(url: &str, base: rabbit_markdown::assets::Resolver<'_>) -> Self {
        if remote::is_web(url) {
            return Self::Remote(Arc::from(url));
        }
        Self::Picture(url.to_owned(), base.directory(url).to_owned())
    }
    pub fn render(&self) -> anyhow::Result<Artwork> {
        match self {
            Self::Math(s, display, dark) => media::formula(s, *display, *dark),
            Self::Diagram(s, dark) => media::diagram(s, *dark),
            Self::OpenUi(s, dark) => media::openui(s, *dark),
            Self::Picture(s, base) => media::picture(s, base),
            Self::Thumbnail(preview) => preview.thumbnail(),
            Self::Remote(_) => anyhow::bail!(tr!("请先加载远程图片。")),
        }
    }
    pub fn source(&self) -> Option<String> {
        match self {
            Self::Math(s, display, _) => Some(media::math_markup(s, *display)),
            Self::Diagram(s, _) => Some(media::diagram_markup(s)),
            Self::OpenUi(s, _) => Some(media::openui_markup(s)),
            Self::Picture(..) | Self::Remote(_) | Self::Thumbnail(_) => None,
        }
    }
    pub fn png(&self) -> anyhow::Result<Vec<u8>> {
        let art = self.render()?;
        match self.source() {
            Some(src) => art.editable_png(&src),
            None => art.png(),
        }
    }
    pub fn svg(&self) -> anyhow::Result<Vec<u8>> {
        let svg = match self {
            Self::Math(s, display, dark) => media::math_svg(s, *display, *dark)?.0,
            Self::Diagram(s, dark) => media::mermaid_svg(s, *dark)?,
            Self::OpenUi(s, dark) => media::openui_svg(s, *dark)?,
            Self::Picture(..) | Self::Remote(_) | Self::Thumbnail(_) => {
                anyhow::bail!(tr!("普通图片支持另存为 PNG。"))
            }
        };
        // Flatten fonts and omit links and external sources.
        Ok(media::vector(&svg)?
            .to_string(&Default::default())
            .into_bytes())
    }
}
#[derive(Clone)]
pub struct Texture {
    pub handle: TextureHandle,
    pub size: Vec2,
    pub baseline: f32,
}
impl Texture {
    pub(super) fn upload(ctx: &Context, art: Artwork) -> Self {
        let image = ColorImage::from_rgba_unmultiplied(
            [art.width as usize, art.height as usize],
            &art.pixels,
        );
        let handle = ctx.load_texture(tr!("文档插图"), image, TextureOptions::LINEAR);
        Self {
            handle,
            size: vec2(art.size[0], art.size[1]),
            baseline: art.baseline,
        }
    }
    pub fn fit(&self, scale: f32, max: Vec2) -> Vec2 {
        self.size * scale.min(max.x / self.size.x).min(max.y / self.size.y)
    }
}
#[derive(Clone)]
pub enum Status {
    Ready(Texture),
    Error(Arc<str>),
    Blocked,
    Waiting,
}
pub(super) enum Cached {
    Ready(Texture),
    Error(ErrorChain),
}
impl Cached {
    pub(super) fn status(&self) -> Status {
        match self {
            Self::Ready(texture) => Status::Ready(texture.clone()),
            Self::Error(error) => Status::Error(error.to_string().into()),
        }
    }
    pub(super) fn bytes(&self) -> usize {
        if let Self::Ready(t) = self {
            t.handle.byte_size()
        } else {
            0
        }
    }
}
type Completed = (Key, Result<Artwork, ErrorChain>);
pub struct ArtCache {
    sender: mpsc::SyncSender<Key>,
    result: mpsc::Receiver<Completed>,
    pending: HashSet<Key>,
    cache: LruCache<Key, Cached>,
    bytes: usize,
    pub version: u64,
    pub(super) remote: remote::Loader,
}
impl ArtCache {
    #[cfg(test)]
    pub fn ready(&self) -> bool {
        self.pending.is_empty() && self.remote.idle()
    }
    pub fn new(ctx: Context) -> Self {
        let (sender, requests) = mpsc::sync_channel::<Key>(40);
        let (finished, result) = mpsc::sync_channel(6);
        std::thread::Builder::new()
            .name("rabbit-art".into())
            .stack_size(16 * 1024 * 1024)
            .spawn(move || {
                for key in requests {
                    let res = std::panic::catch_unwind(|| key.render())
                        .unwrap_or_else(|_| Err(anyhow::anyhow!("无法渲染，请检查语法")))
                        .map_err(ErrorChain::from);
                    if finished.send((key, res)).is_err() {
                        break;
                    }
                    ctx.request_repaint();
                }
            })
            .expect("render worker");
        Self {
            sender,
            result,
            pending: HashSet::new(),
            cache: LruCache::new(NonZeroUsize::new(240).unwrap()),
            bytes: 0,
            version: 0,
            remote: Default::default(),
        }
    }
    pub fn configure_remote(&mut self, enabled: bool, tab: u64) {
        if self.remote.configure(enabled, tab) {
            self.version += 1;
        }
    }
    pub fn update(&mut self, ctx: &Context) {
        if self.remote.update(ctx) {
            self.version += 1;
        }
        while let Ok((key, result)) = self.result.try_recv() {
            self.version += 1;
            self.pending.remove(&key);
            let value = match result {
                Ok(art) => Cached::Ready(Texture::upload(ctx, art)),
                Err(e) => Cached::Error(e),
            };
            self.bytes += value.bytes();
            if let Some((_, removed)) = self.cache.push(key, value) {
                self.bytes = self.bytes.saturating_sub(removed.bytes());
            }
            while self.bytes > 96 * 1024 * 1024 && self.cache.len() > 1 {
                if let Some((_, removed)) = self.cache.pop_lru() {
                    self.bytes = self.bytes.saturating_sub(removed.bytes());
                }
            }
        }
    }
    pub fn peek(&self, key: &Key) -> Option<&Texture> {
        match self.cache.peek(key)? {
            Cached::Ready(texture) => Some(texture),
            Cached::Error(_) => None,
        }
    }
    pub fn get(&mut self, key: Key) -> Status {
        if let Key::Remote(url) = &key {
            return self.remote.status(url);
        }
        if let Some(v) = self.cache.get(&key) {
            return v.status();
        }
        if !self.pending.contains(&key) && self.sender.try_send(key.clone()).is_ok() {
            self.pending.insert(key);
        }
        Status::Waiting
    }
    pub fn clear(&mut self) {
        self.remote.clear();
        self.cache.clear();
        self.bytes = 0;
        self.version += 1;
    }
}
pub fn logo() -> IconData {
    let art = media::svg(include_str!("../../assets/rabbit.svg"), 1.).expect("bundled Rabbit icon");
    IconData {
        rgba: art.pixels,
        width: art.width,
        height: art.height,
    }
}
