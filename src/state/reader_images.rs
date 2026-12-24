//! Reader page images One entity per open comic.
//!
//! Pages are fetched through [`ApiClient`] (bounded concurrency), their size is read from the
//! header only (so layout can reserve the right height before GPUI decodes anything), and ready
//! images far from the reading position are evicted to keep memory bounded. Aspect ratios outlive
//! the images so page heights stay stable after eviction.
//!
//! GPUI draws textures without mipmaps, so a scan shrunk by more than about half turns jagged.
//! [`PageImages::fit`] therefore resizes each page to the pixels it covers on screen.

use std::collections::HashMap;
use std::ops::RangeInclusive;
use std::path::PathBuf;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use br_core::archive::Archives;
use gpui::{App, Context, Image, ImageFormat, ImageSource, RenderImage, Task};
use tokio::sync::Semaphore;

use crate::api::ApiClient;
use crate::runtime;
use crate::state::thumbnails::sniff;

const MAX_CONCURRENT: usize = 4;
/// How far back [`PageImages::measure_back`] looks, and how many pages it loads at once.
const MEASURE_RADIUS: u32 = 64;
const MEASURE_BATCH: usize = 4;
/// Ready images kept on each side of the reading position.
const KEEP_RADIUS: u32 = 10;
const REFIT_DEBOUNCE: Duration = Duration::from_millis(150);

fn permits() -> &'static Arc<Semaphore> {
    static S: OnceLock<Arc<Semaphore>> = OnceLock::new();
    S.get_or_init(|| Arc::new(Semaphore::new(MAX_CONCURRENT)))
}

#[derive(Clone)]
pub enum PageImg {
    Loading,
    Ready(Arc<Image>),
    Failed,
}

/// Where the reader gets its pages from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReaderSource {
    /// A library comic, read through the server.
    Library { uid: String },
    /// An archive on disk outside the library, read in-process.
    LocalFile { path: PathBuf },
}

/// An opened local archive and its page entries, in reading order.
pub struct LocalArchive {
    path: PathBuf,
    archives: Archives,
    pages: Vec<String>,
}

impl LocalArchive {
    /// Blocking: lists the archive's image pages.
    pub fn open(path: PathBuf) -> Result<Self, String> {
        if !path.is_file() {
            return Err(format!("File not found: \"{}\"", path.display()));
        }
        let archives =
            Archives::new(std::env::var_os(br_core::archive::SEVEN_ZIP_ENV_VAR).map(PathBuf::from));
        let pages = archives.list_pages(&path).map_err(|e| e.to_string())?;
        Ok(Self {
            path,
            archives,
            pages,
        })
    }

    pub fn len(&self) -> u32 {
        self.pages.len() as u32
    }

    /// Blocking: the page bookmarks in `ComicInfo.xml`; empty on any failure.
    pub fn bookmarks(&self) -> Vec<crate::model::Bookmark> {
        self.archives
            .bookmarks(&self.path)
            .unwrap_or_default()
            .into_iter()
            .map(|b| crate::model::Bookmark {
                page: b.page,
                label: b.label,
            })
            .collect()
    }

    /// Bytes of the 1-based `page`.
    fn page_bytes(&self, page: u32) -> Option<Vec<u8>> {
        let entry = self.pages.get(page.checked_sub(1)? as usize)?;
        self.archives.read_entry(&self.path, entry).ok()
    }
}

enum Backend {
    Server(ApiClient, String),
    Local(Arc<LocalArchive>),
}

struct Fitted {
    target: (u32, u32),
    /// Has the previous size until the resize to `target` is done.
    image: Option<Arc<RenderImage>>,
    /// Replacing it cancels the resize.
    _task: Task<()>,
}

pub struct PageImages {
    source: ReaderSource,
    client: Option<ApiClient>,
    local: Option<Arc<LocalArchive>>,
    entries: HashMap<u32, PageImg>,
    fitted: HashMap<u32, Fitted>,
    /// (width, height) of the scan, by 1-based page.
    sizes: HashMap<u32, (u32, u32)>,
    /// Pages whose aspect became known (or changed) since the view last looked.
    newly_sized: Vec<u32>,
    center: u32,
}

/// Image dimensions from the header; no full decode.
fn dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .ok()?
        .into_dimensions()
        .ok()
}

/// Enlarging is left to the GPU.
fn fit_size(source: (u32, u32), target: (u32, u32)) -> (u32, u32) {
    if target.0 >= source.0 || target.1 >= source.1 {
        source
    } else {
        (target.0.max(1), target.1.max(1))
    }
}

/// Blocking: decode `bytes` at `size`, in the BGRA order GPUI expects.
fn decode_at(bytes: &[u8], size: (u32, u32)) -> Option<RenderImage> {
    use image::ImageDecoder as _;
    let mut decoder = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .ok()?
        .into_decoder()
        .ok()?;
    let orientation = decoder.orientation().ok()?;
    let mut page = image::DynamicImage::from_decoder(decoder).ok()?;
    page.apply_orientation(orientation);
    if (page.width(), page.height()) != size {
        page = page.resize_exact(size.0, size.1, image::imageops::FilterType::CatmullRom);
    }
    let mut data = page.into_rgba8();
    for pixel in data.chunks_exact_mut(4) {
        pixel.swap(0, 2);
    }
    Some(RenderImage::new(vec![image::Frame::new(data)]))
}

impl PageImages {
    pub fn new(source: ReaderSource, client: Option<ApiClient>, cx: &mut Context<Self>) -> Self {
        // GPUI keeps the texture of a `RenderImage` until it is told to drop it.
        cx.on_release(|this, cx| this.drop_all_fitted(cx)).detach();
        Self {
            source,
            client,
            local: None,
            entries: HashMap::new(),
            fitted: HashMap::new(),
            sizes: HashMap::new(),
            newly_sized: Vec::new(),
            center: 1,
        }
    }

    /// Local mode: the archive pages are read from.
    pub fn set_local(&mut self, local: Arc<LocalArchive>) {
        self.local = Some(local);
    }

    fn backend(&self) -> Option<Backend> {
        match &self.source {
            ReaderSource::Library { uid } => {
                Some(Backend::Server(self.client.clone()?, uid.clone()))
            }
            ReaderSource::LocalFile { .. } => Some(Backend::Local(self.local.clone()?)),
        }
    }

    pub fn get(&self, page: u32) -> Option<&PageImg> {
        self.entries.get(&page)
    }

    /// height / width, once the page has been seen.
    pub fn aspect(&self, page: u32) -> Option<f32> {
        let (w, h) = *self.sizes.get(&page)?;
        Some(h as f32 / w as f32)
    }

    pub fn picture(&self, page: u32) -> Option<ImageSource> {
        match self.entries.get(&page)? {
            // Resizing would lose the animation.
            PageImg::Ready(image) if image.format == ImageFormat::Gif => Some(image.clone().into()),
            _ => Some(self.fitted.get(&page)?.image.clone()?.into()),
        }
    }

    /// `target` is in device pixels. Idempotent and cheap, so the view calls it on every render.
    pub fn fit(&mut self, page: u32, target: (u32, u32), cx: &mut Context<Self>) {
        let (Some(PageImg::Ready(image)), Some(source)) =
            (self.entries.get(&page), self.sizes.get(&page))
        else {
            return;
        };
        let target = fit_size(*source, target);
        if image.format == ImageFormat::Gif
            || self.fitted.get(&page).is_some_and(|f| f.target == target)
        {
            return;
        }
        let image = image.clone();
        let previous = self.fitted.remove(&page);
        let delay = previous.is_some().then_some(REFIT_DEBOUNCE);
        let task = cx.spawn(async move |this, cx| {
            if let Some(delay) = delay {
                cx.background_executor().timer(delay).await;
            }
            let resized = cx
                .background_executor()
                .spawn(async move { decode_at(&image.bytes, target) })
                .await;
            this.update(cx, |s, cx| {
                if let Some(resized) = resized {
                    let old = s
                        .fitted
                        .get_mut(&page)
                        .and_then(|f| f.image.replace(Arc::new(resized)));
                    if let Some(old) = old {
                        cx.drop_image(old, None);
                    }
                } else {
                    s.entries.insert(page, PageImg::Failed);
                    s.drop_fitted(page, cx);
                }
                cx.notify();
            })
            .ok();
        });
        self.fitted.insert(
            page,
            Fitted {
                target,
                image: previous.and_then(|f| f.image),
                _task: task,
            },
        );
    }

    fn drop_fitted(&mut self, page: u32, cx: &mut App) {
        if let Some(image) = self.fitted.remove(&page).and_then(|f| f.image) {
            cx.drop_image(image, None);
        }
    }

    fn drop_all_fitted(&mut self, cx: &mut App) {
        for image in self.fitted.drain().filter_map(|(_, f)| f.image) {
            cx.drop_image(image, None);
        }
    }

    pub fn take_newly_sized(&mut self) -> Vec<u32> {
        std::mem::take(&mut self.newly_sized)
    }

    /// Forget everything (after a re-scan the archive may have changed).
    pub fn reset(&mut self, cx: &mut Context<Self>) {
        self.entries.clear();
        self.drop_all_fitted(cx);
        self.sizes.clear();
        self.newly_sized.clear();
        cx.notify();
    }

    /// Start loading every page in `pages` nobody has asked for yet. Idempotent and cheap, so the
    /// view calls it on every render. Does not notify.
    pub fn want(&mut self, pages: RangeInclusive<u32>, center: u32, cx: &mut Context<Self>) {
        self.center = center;
        for page in pages {
            if !self.entries.contains_key(&page) {
                self.fetch(page, cx).detach();
            }
        }
    }

    /// Learn the sizes of the pages before `page`, nearest first, up to the closest one that `stop`
    /// accepts by its aspect. Call it again whenever a page settles; images that end up far from
    /// the reading position are evicted but their aspect stays known.
    pub fn measure_back(&mut self, page: u32, stop: impl Fn(f32) -> bool, cx: &mut Context<Self>) {
        let mut loading = 0;
        for p in (page.saturating_sub(MEASURE_RADIUS).max(1)..page).rev() {
            if self.aspect(p).is_some_and(&stop) || loading >= MEASURE_BATCH {
                return;
            }
            if self.aspect(p).is_none() && !self.entries.contains_key(&p) {
                self.fetch(p, cx).detach();
            }
            if matches!(self.entries.get(&p), Some(PageImg::Loading)) {
                loading += 1;
            }
        }
    }

    /// Load `pages` and resolve when all have settled (the ±2 preload before the reader opens).
    pub fn load_window(
        &mut self,
        pages: RangeInclusive<u32>,
        center: u32,
        cx: &mut Context<Self>,
    ) -> Task<()> {
        self.center = center;
        let missing: Vec<u32> = pages.filter(|p| !self.entries.contains_key(p)).collect();
        let tasks: Vec<Task<()>> = missing.into_iter().map(|p| self.fetch(p, cx)).collect();
        cx.spawn(async move |_, _| {
            futures_util::future::join_all(tasks).await;
        })
    }

    pub fn retry(&mut self, page: u32, cx: &mut Context<Self>) {
        self.entries.remove(&page);
        self.fetch(page, cx).detach();
        cx.notify();
    }

    fn fetch(&mut self, page: u32, cx: &mut Context<Self>) -> Task<()> {
        let Some(backend) = self.backend() else {
            return Task::ready(());
        };
        self.entries.insert(page, PageImg::Loading);
        cx.spawn(async move |this, cx| {
            let loaded = runtime::run(async move {
                let _permit = permits().acquire().await.ok()?;
                let bytes = match backend {
                    Backend::Server(client, uid) => client.page_bytes(&uid, page).await.ok()?,
                    Backend::Local(local) => {
                        tokio::task::spawn_blocking(move || local.page_bytes(page))
                            .await
                            .ok()??
                    }
                };
                let format = sniff(&bytes)?;
                let (w, h) = dimensions(&bytes)?;
                Some((format, bytes, w, h))
            })
            .await;
            this.update(cx, |s, cx| {
                match loaded {
                    Some((format, bytes, w, h)) if w > 0 => {
                        if s.sizes.insert(page, (w, h)) != Some((w, h)) {
                            s.newly_sized.push(page);
                        }
                        s.entries.insert(
                            page,
                            PageImg::Ready(Arc::new(Image::from_bytes(format, bytes))),
                        );
                    }
                    _ => {
                        s.entries.insert(page, PageImg::Failed);
                    }
                }
                s.evict(cx);
                cx.notify();
            })
            .ok();
        })
    }

    /// Drop ready images far from the reading position (and their decoded copies).
    fn evict(&mut self, cx: &mut Context<Self>) {
        let center = self.center;
        let far: Vec<u32> = self
            .entries
            .iter()
            .filter(|(p, img)| matches!(img, PageImg::Ready(_)) && p.abs_diff(center) > KEEP_RADIUS)
            .map(|(p, _)| *p)
            .collect();
        for page in far {
            if let Some(PageImg::Ready(image)) = self.entries.remove(&page) {
                ImageSource::Image(image).remove_asset(cx);
            }
            self.drop_fitted(page, cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pages_are_only_ever_shrunk() {
        assert_eq!(fit_size((2000, 3000), (600, 900)), (600, 900));
        assert_eq!(fit_size((2000, 3000), (2400, 3600)), (2000, 3000));
        assert_eq!(fit_size((2000, 3000), (2000, 2999)), (2000, 3000));
        assert_eq!(fit_size((2000, 3000), (0, 0)), (1, 1));
    }

    #[test]
    fn pages_decode_to_bgra_at_the_requested_size() {
        let mut png = std::io::Cursor::new(Vec::new());
        image::RgbImage::from_pixel(40, 60, image::Rgb([200, 100, 50]))
            .write_to(&mut png, image::ImageFormat::Png)
            .unwrap();
        let page = decode_at(png.get_ref(), (10, 15)).unwrap();
        let bytes = page.as_bytes(0).unwrap();
        assert_eq!(bytes.len(), 10 * 15 * 4);
        assert_eq!(bytes[..4], [50, 100, 200, 255]);
        assert!(decode_at(b"not an image", (10, 15)).is_none());
    }
}
