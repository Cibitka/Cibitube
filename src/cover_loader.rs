use eframe::egui::{
    self,
    load::{
        Bytes, BytesLoadResult, BytesLoader, BytesPoll, DefaultTextureLoader, LoadError, SizeHint,
        TextureLoadResult, TextureLoader,
    },
};
use std::{collections::HashMap, sync::Arc, time::Duration};

mod local;

// Includes both the compressed source and decoded RGBA, including local artwork.
const MAX_CACHE_BYTES: usize = 48 * 1024 * 1024;
const MAX_CACHE_ENTRIES: usize = 120;
const MAX_IN_FLIGHT: usize = 4;

struct Entry {
    cover: Cover,
    last_used: u64,
    request: u64,
}

#[derive(Default)]
struct CoverCache {
    entries: HashMap<String, Entry>,
    clock: u64,
    probes: HashMap<egui::Id, local::Probe>,
    stale: Vec<String>,
}

impl CoverCache {
    fn tick(&mut self) -> u64 {
        self.clock += 1;
        self.clock
    }

    fn byte_size(&self) -> usize {
        self.entries.values().map(|entry| entry.cover.cost()).sum()
    }

    fn finish(&mut self, uri: &str, request: u64, cover: Cover) {
        if let Some(entry) = self.entries.get_mut(uri) {
            if entry.request == request && matches!(entry.cover, Cover::Loading) {
                entry.cover = cover;
            }
        }
    }

    fn trim(&mut self, max_bytes: usize, max_entries: usize) -> Vec<String> {
        let mut bytes = self.byte_size();
        self.trim_probes(max_entries);
        let mut evicted = std::mem::take(&mut self.stale);
        while bytes > max_bytes || self.entries.len() > max_entries {
            let oldest = self
                .entries
                .iter()
                .filter(|(_, entry)| !matches!(entry.cover, Cover::Loading))
                .min_by_key(|(_, entry)| entry.last_used)
                .map(|(uri, _)| uri.clone());
            let Some(uri) = oldest else { break };
            if let Some(entry) = self.entries.remove(&uri) {
                bytes -= entry.cover.cost();
            }
            evicted.push(uri);
        }
        evicted
    }
}

// Cached textures bypass the bytes loader. Track their use here so eviction
// preserves recently displayed artwork, including already decoded covers.
struct CoverTextures {
    covers: Arc<egui::mutex::Mutex<CoverCache>>,
    textures: DefaultTextureLoader,
}

impl TextureLoader for CoverTextures {
    fn id(&self) -> &str {
        concat!(module_path!(), "::CoverTextures")
    }

    fn load(
        &self,
        ctx: &egui::Context,
        uri: &str,
        options: egui::TextureOptions,
        hint: SizeHint,
    ) -> TextureLoadResult {
        {
            let mut covers = self.covers.lock();
            if covers.entries.contains_key(uri) {
                let used = covers.tick();
                covers.entries.get_mut(uri).unwrap().last_used = used;
            }
        }
        self.textures.load(ctx, uri, options, hint)
    }

    fn forget(&self, uri: &str) {
        self.textures.forget(uri);
    }

    fn forget_all(&self) {
        self.textures.forget_all();
    }

    fn byte_size(&self) -> usize {
        self.textures.byte_size()
    }
}

enum Cover {
    Loading,
    Ready {
        bytes: Arc<[u8]>,
        mime: Option<String>,
        decoded: Option<Arc<egui::ColorImage>>,
    },
    Decoded(Arc<egui::ColorImage>),
    Failed,
}

impl Cover {
    fn image(&self) -> Option<&Arc<egui::ColorImage>> {
        match self {
            Self::Ready {
                decoded: Some(image),
                ..
            }
            | Self::Decoded(image) => Some(image),
            _ => None,
        }
    }

    fn cost(&self) -> usize {
        let bytes = match self {
            Self::Ready { bytes, .. } => bytes.len(),
            _ => 0,
        };
        bytes + self.image().map_or(0, |img| img.pixels.len() * 4)
    }
}

/// Called on blocking workers. A corrupt or exceptionally large embedded
/// image must not stall rendering or allocate an unbounded texture.
// Trim only matched, nearly black borders. Do not treat a dark cover as padding.
fn artwork_bounds(img: &image::RgbaImage) -> (u32, u32, u32, u32) {
    let (w, h) = img.dimensions();
    let border = |vertical: bool| {
        let (length, span) = if vertical { (w, h) } else { (h, w) };
        let dark = |n| {
            (0..span).step_by((span / 96).max(1) as usize).all(|i| {
                let pixel = if vertical {
                    img.get_pixel(n, i)
                } else {
                    img.get_pixel(i, n)
                };
                pixel[3] < 12 || pixel.0[..3].iter().all(|c| *c <= 24)
            })
        };
        let limit = length * 2 / 5;
        let n = (0..limit)
            .take_while(|i| dark(*i) && dark(length - 1 - *i))
            .count() as u32;
        if n >= 2 && n < limit {
            n
        } else {
            0
        }
    };
    let x = border(true);
    let y = border(false);
    (x, y, w - 2 * x, h - 2 * y)
}

fn enhance(img: image::RgbaImage, side: u32) -> image::RgbaImage {
    let (x, y, w, h) = artwork_bounds(&img);
    let src = image::imageops::crop_imm(&img, x, y, w, h);
    let edge = w.max(h);
    let target = if edge < 160 {
        side.min((edge * 4).min(512))
    } else {
        edge.min(side)
    };
    if target == edge && x == 0 && y == 0 {
        return img;
    }
    let scale = |v: u32| ((v * target + edge / 2) / edge).max(1);
    let resized = image::imageops::resize(
        &*src,
        scale(w),
        scale(h),
        image::imageops::FilterType::Lanczos3,
    );
    if target > edge {
        image::imageops::unsharpen(&resized, 1.1, 5)
    } else {
        resized
    }
}

fn decode<R: std::io::BufRead + std::io::Seek>(
    mut input: image::ImageReader<R>,
    side: u32,
) -> Option<Arc<egui::ColorImage>> {
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(8192);
    limits.max_image_height = Some(8192);
    limits.max_alloc = Some(96 << 20);
    input.limits(limits);
    let image = enhance(input.decode().ok()?.into_rgba8(), side);
    let size = [image.width() as usize, image.height() as usize];
    Some(Arc::new(egui::ColorImage::from_rgba_unmultiplied(
        size, &image,
    )))
}

struct DecodedImages(Arc<egui::mutex::Mutex<CoverCache>>);

impl egui::load::ImageLoader for DecodedImages {
    fn id(&self) -> &str {
        concat!(module_path!(), "::DecodedImages")
    }

    fn load(&self, _: &egui::Context, uri: &str, _: SizeHint) -> egui::load::ImageLoadResult {
        let cache = self.0.lock();
        match cache.entries.get(uri).and_then(|e| e.cover.image()) {
            Some(image) => Ok(egui::load::ImagePoll::Ready {
                image: image.clone(),
            }),
            _ => Err(LoadError::NotSupported),
        }
    }

    fn forget(&self, uri: &str) {
        self.0.lock().entries.remove(uri);
    }

    fn forget_all(&self) {
        self.0.lock().entries.clear();
    }

    fn byte_size(&self) -> usize {
        // Already accounted by CoverLoader::byte_size.
        0
    }
}

pub(crate) struct CoverLoader {
    local_jobs: Arc<tokio::sync::Semaphore>,
    client: reqwest::Client,
    covers: Arc<egui::mutex::Mutex<CoverCache>>,
}

impl CoverLoader {
    pub(crate) fn install(ctx: &egui::Context) -> Arc<Self> {
        let client = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(4))
            .timeout(Duration::from_secs(8))
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());
        // egui tries the most recently registered bytes loader first.
        let loader = Arc::new(Self {
            client,
            local_jobs: Self::slots(),
            covers: Default::default(),
        });
        ctx.add_bytes_loader(loader.clone());
        ctx.add_image_loader(Arc::new(DecodedImages(loader.covers.clone())));
        ctx.add_texture_loader(Arc::new(CoverTextures {
            covers: Arc::clone(&loader.covers),
            textures: Default::default(),
        }));
        loader
    }

    pub(crate) fn trim(&self, ctx: &egui::Context) {
        let evicted = self.covers.lock().trim(MAX_CACHE_BYTES, MAX_CACHE_ENTRIES);
        // Called before drawing, outside both our mutex and egui's loader locks.
        // This also releases decoded images and textures held by other loaders.
        for uri in evicted {
            ctx.forget_image(&uri);
        }
    }

    async fn fetch(client: &reqwest::Client, url: &str) -> Result<Cover, reqwest::Error> {
        const MAX_BYTES: usize = 12 * 1024 * 1024;
        let mut response = client
            .get(url)
            .timeout(Duration::from_secs(8))
            .header(
                reqwest::header::ACCEPT,
                "image/jpeg,image/png,image/gif,image/svg+xml",
            )
            .send()
            .await?
            .error_for_status()?;
        let mime = response
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|header| header.to_str().ok())
            .map(str::to_owned);
        let mut bytes = Vec::new();
        while let Some(chunk) = response.chunk().await? {
            if bytes.len() + chunk.len() > MAX_BYTES {
                return Ok(Cover::Failed);
            }
            bytes.extend_from_slice(&chunk);
        }
        // Leave vector and animated formats to their native egui loaders.
        let bytes: Arc<[u8]> = bytes.into();
        let decoded = match image::guess_format(&bytes) {
            Ok(format @ (image::ImageFormat::Png | image::ImageFormat::Jpeg)) => {
                let data = bytes.clone();
                let result = tokio::task::spawn_blocking(move || {
                    decode(
                        image::ImageReader::with_format(std::io::Cursor::new(data), format),
                        800,
                    )
                })
                .await;
                let Ok(Some(image)) = result else {
                    return Ok(Cover::Failed);
                };
                Some(image)
            }
            _ => None,
        };
        Ok(Cover::Ready {
            bytes,
            mime,
            decoded,
        })
    }
}

impl BytesLoader for CoverLoader {
    fn id(&self) -> &str {
        "cibitube-cover-http"
    }

    fn load(&self, ctx: &egui::Context, uri: &str) -> BytesLoadResult {
        if !uri.starts_with("https://") && !uri.starts_with("http://") {
            return Err(LoadError::NotSupported);
        }
        let mut covers = self.covers.lock();
        let used = covers.tick();
        if let Some(entry) = covers.entries.get_mut(uri) {
            entry.last_used = used;
        }
        match covers.entries.get(uri).map(|entry| &entry.cover) {
            Some(Cover::Decoded(_)) => return Err(LoadError::NotSupported),
            Some(Cover::Ready { bytes, mime, .. }) => {
                return Ok(BytesPoll::Ready {
                    size: None,
                    bytes: Bytes::Shared(Arc::clone(bytes)),
                    mime: mime.clone(),
                })
            }
            Some(Cover::Failed) => {
                return Err(LoadError::Loading(
                    crate::i18n::text("Обложка недоступна").into(),
                ))
            }
            Some(Cover::Loading) => return Ok(BytesPoll::Pending { size: None }),
            None => {
                // Wait for an existing job to repaint before starting more work.
                // No unbounded queue of tasks or response buffers during scrolling.
                if covers
                    .entries
                    .values()
                    .filter(|entry| matches!(entry.cover, Cover::Loading))
                    .count()
                    >= MAX_IN_FLIGHT
                {
                    return Ok(BytesPoll::Pending { size: None });
                }
                covers.entries.insert(
                    uri.to_owned(),
                    Entry {
                        cover: Cover::Loading,
                        last_used: used,
                        request: used,
                    },
                );
            }
        }
        drop(covers);

        let client = self.client.clone();
        let covers = Arc::clone(&self.covers);
        let uri = uri.to_owned();
        let ctx = ctx.clone();
        tokio::spawn(async move {
            let high = crate::innertube::InnertubeClient::upgrade_thumbnail_quality(&uri);
            let first = if high != uri && uri.starts_with("https://") {
                match Self::fetch(&client, &high).await {
                    Ok(cover @ Cover::Ready { .. }) => Ok(cover),
                    _ => Self::fetch(&client, &uri).await,
                }
            } else {
                Self::fetch(&client, &uri).await
            };
            let result = match first {
                Err(error)
                    if error.is_connect()
                        || error.is_timeout()
                        || error
                            .status()
                            .is_some_and(|status| status.is_server_error()) =>
                {
                    tokio::time::sleep(Duration::from_millis(300)).await;
                    Self::fetch(&client, &uri).await
                }
                other => other,
            };
            let mut covers = covers.lock();
            covers.finish(&uri, used, result.unwrap_or(Cover::Failed));
            drop(covers);
            ctx.request_repaint();
        });
        Ok(BytesPoll::Pending { size: None })
    }

    fn forget(&self, uri: &str) {
        self.covers.lock().entries.remove(uri);
    }

    fn forget_all(&self) {
        self.covers.lock().entries.clear();
    }

    fn byte_size(&self) -> usize {
        self.covers.lock().byte_size()
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn padded_portrait_and_tiny_art() {
        let mut img = image::RgbaImage::from_pixel(120, 80, image::Rgba([0, 0, 0, 255]));
        for y in 0..80 {
            for x in 30..90 {
                img.put_pixel(x, y, image::Rgba([50, 80, 120, 255]));
            }
        }
        assert_eq!(super::enhance(img, 800).dimensions(), (240, 320));
    }

    use super::*;

    fn insert(cache: &mut CoverCache, uri: &str, size: usize) {
        let used = cache.tick();
        cache.entries.insert(
            uri.into(),
            Entry {
                cover: Cover::Ready {
                    bytes: vec![0; size].into(),
                    mime: None,
                    decoded: None,
                },
                last_used: used,
                request: used,
            },
        );
    }

    #[test]
    fn evicts_least_recently_used_and_obeys_byte_budget() {
        let mut cache = CoverCache::default();
        insert(&mut cache, "a", 4);
        insert(&mut cache, "b", 4);
        insert(&mut cache, "c", 4);
        let used = cache.tick();
        cache.entries.get_mut("a").unwrap().last_used = used;
        assert_eq!(cache.trim(8, 3), vec!["b"]);
        assert_eq!(cache.byte_size(), 8);
        assert_eq!(cache.trim(4, 3), vec!["c"]);
        assert!(cache.entries.contains_key("a"));
    }

    #[test]
    fn entry_budget_includes_failed_entries_but_keeps_pending_jobs() {
        let mut cache = CoverCache::default();
        cache.entries.insert(
            "pending".into(),
            Entry {
                cover: Cover::Loading,
                last_used: 0,
                request: 0,
            },
        );
        insert(&mut cache, "failed", 0);
        cache.entries.get_mut("failed").unwrap().cover = Cover::Failed;
        insert(&mut cache, "ready", 1);
        assert_eq!(cache.trim(10, 2), vec!["failed"]);
        assert!(cache.entries.contains_key("pending"));
    }

    #[test]
    fn forgotten_request_cannot_overwrite_a_new_request_for_the_same_uri() {
        let mut cache = CoverCache::default();
        cache.entries.insert(
            "cover".into(),
            Entry {
                cover: Cover::Loading,
                last_used: 2,
                request: 2,
            },
        );
        cache.finish("cover", 1, Cover::Failed);
        assert!(matches!(cache.entries["cover"].cover, Cover::Loading));
        cache.finish("cover", 2, Cover::Failed);
        assert!(matches!(cache.entries["cover"].cover, Cover::Failed));
    }

    #[test]
    fn cached_texture_hits_refresh_lru_and_eviction_frees_textures() {
        let ctx = egui::Context::default();
        egui_extras::install_image_loaders(&ctx);
        let loader = CoverLoader::install(&ctx);
        let mut png = std::io::Cursor::new(Vec::new());
        image::DynamicImage::new_rgba8(1, 1)
            .write_to(&mut png, image::ImageFormat::Png)
            .unwrap();
        for uri in ["https://test.invalid/a", "https://test.invalid/b"] {
            let mut cache = loader.covers.lock();
            insert(&mut cache, uri, 0);
            cache.entries.get_mut(uri).unwrap().cover = Cover::Ready {
                bytes: png.get_ref().clone().into(),
                mime: Some("image/png".into()),
                decoded: None,
            };
        }
        let load = |uri| {
            ctx.try_load_texture(uri, Default::default(), Default::default())
                .unwrap()
        };
        let a = load("https://test.invalid/a").texture_id().unwrap();
        load("https://test.invalid/b");
        assert_eq!(load("https://test.invalid/a").texture_id(), Some(a));
        let evicted = loader.covers.lock().trim(usize::MAX, 1);
        assert_eq!(evicted, vec!["https://test.invalid/b"]);
        for uri in evicted {
            ctx.forget_image(&uri);
        }
        assert_eq!(load("https://test.invalid/a").texture_id(), Some(a));
        let texture_bytes: usize = ctx
            .loaders()
            .texture
            .lock()
            .iter()
            .map(|loader| loader.byte_size())
            .sum();
        assert_eq!(texture_bytes, 4);
    }

    #[test]
    fn new_requests_wait_when_all_download_slots_are_busy() {
        let ctx = egui::Context::default();
        let loader = CoverLoader::install(&ctx);
        for i in 0..MAX_IN_FLIGHT {
            loader.covers.lock().entries.insert(
                format!("busy-{i}"),
                Entry {
                    cover: Cover::Loading,
                    last_used: i as u64,
                    request: i as u64,
                },
            );
        }
        assert!(matches!(
            loader.load(&ctx, "https://test.invalid/deferred"),
            Ok(BytesPoll::Pending { .. })
        ));
        assert_eq!(loader.covers.lock().entries.len(), MAX_IN_FLIGHT);
    }

    #[test]
    fn trimming_releases_egui_bytes_without_reentering_the_cache_lock() {
        let ctx = egui::Context::default();
        let loader = CoverLoader::install(&ctx);
        for i in 0..=MAX_CACHE_ENTRIES {
            insert(
                &mut loader.covers.lock(),
                &format!("https://test.invalid/{i}"),
                1,
            );
        }
        loader.trim(&ctx);
        assert_eq!(loader.covers.lock().entries.len(), MAX_CACHE_ENTRIES);
        assert!(!loader
            .covers
            .lock()
            .entries
            .contains_key("https://test.invalid/0"));
    }
}
