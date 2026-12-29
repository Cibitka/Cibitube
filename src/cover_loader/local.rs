//! Query only visible rows. Local artwork uses the same LRU and upload path as
//! online covers. Neither the file name nor the image bytes are stored in egui.
use super::*;
use std::{
    path::{Path, PathBuf},
    time::{Instant, SystemTime},
};

const REFRESH: Duration = Duration::from_secs(8);
const LOCAL_JOBS: usize = 2;

#[derive(Clone, PartialEq, Eq)]
struct Source {
    audio: PathBuf,
    picture: Option<PathBuf>,
    modified: Option<SystemTime>,
    size: u64,
}

impl Source {
    fn new(audio: PathBuf) -> Self {
        let picture = ["jpg", "jpeg", "png"]
            .into_iter()
            .map(|ext| audio.with_extension(ext))
            .find(|path| path.is_file());
        let meta = picture.as_ref().unwrap_or(&audio).metadata().ok();
        Self {
            audio,
            picture,
            modified: meta.as_ref().and_then(|m| m.modified().ok()),
            size: meta.map_or(0, |m| m.len()),
        }
    }

    fn image(&self, side: u32) -> Option<Arc<egui::ColorImage>> {
        self.picture
            .as_ref()
            .and_then(|file| {
                let input = image::ImageReader::open(file)
                    .ok()?
                    .with_guessed_format()
                    .ok()?;
                decode(input, side)
            })
            .or_else(|| embedded(&self.audio, side))
    }
}

fn embedded(path: &Path, side: u32) -> Option<Arc<egui::ColorImage>> {
    let output = crate::background_command("ffmpeg")
        .args([
            "-nostdin",
            "-v",
            "error",
            "-threads",
            "1",
            "-filter_threads",
            "1",
            "-i",
        ])
        .arg(path)
        .args([
            "-map",
            "0:v:disp:attached_pic",
            "-frames:v",
            "1",
            "-vf",
            "scale=640:640:force_original_aspect_ratio=decrease",
            "-c:v",
            "png",
            "-f",
            "image2pipe",
            "pipe:1",
        ])
        .output()
        .ok()?;
    if !output.status.success() || output.stdout.is_empty() {
        return None;
    }
    decode(
        image::ImageReader::with_format(
            std::io::Cursor::new(output.stdout),
            image::ImageFormat::Png,
        ),
        side,
    )
}

#[derive(Default)]
pub(super) struct Probe {
    last_used: u64,
    checking: bool,
    side: u32,
    checked: Option<Instant>,
    source: Option<Source>,
    uri: Option<String>,
}

impl CoverCache {
    pub(super) fn trim_probes(&mut self, max: usize) {
        while self.probes.len() > max {
            let Some(id) = self
                .probes
                .iter()
                .filter(|(_, probe)| !probe.checking)
                .min_by_key(|(_, probe)| probe.last_used)
                .map(|(id, _)| *id)
            else {
                break;
            };
            self.probes.remove(&id);
        }
    }

    fn finish_probe(
        &mut self,
        key: egui::Id,
        source: Option<Source>,
        image: Option<Arc<egui::ColorImage>>,
    ) {
        let used = self.tick();
        let Some(probe) = self.probes.get_mut(&key) else {
            return;
        };
        probe.checked = Some(Instant::now());
        probe.checking = false;
        if probe.source != source || image.is_some() {
            if let Some(old) = probe.uri.take() {
                self.entries.remove(&old);
                self.stale.push(old);
            }
            probe.source = source;
            if let Some(image) = image {
                let uri = format!("cibitube-local://{used:x}");
                self.entries.insert(
                    uri.clone(),
                    Entry {
                        cover: Cover::Decoded(image),
                        last_used: used,
                        request: used,
                    },
                );
                probe.uri = Some(uri);
            }
        }
    }
}

impl CoverLoader {
    /// Build the file search only when a worker is available. If a link has
    /// disappeared, allow the next check to include legacy download names.
    pub(crate) fn local<F>(
        &self,
        ctx: &egui::Context,
        key: egui::Id,
        side: u32,
        search: impl FnOnce(bool) -> F,
    ) -> (Option<bool>, Option<String>)
    where
        F: FnOnce() -> Option<PathBuf> + Send + 'static,
    {
        let mut cache = self.covers.lock();
        let used = cache.tick();
        let probe = cache.probes.entry(key).or_default();
        probe.last_used = used;
        let exists = probe.checked.map(|_| probe.source.is_some());
        let pending = probe.checking;
        let fresh = probe.checked.is_some_and(|t| t.elapsed() < REFRESH);
        let uri = probe.uri.clone();
        let enlarge = side > probe.side && uri.is_some();
        let mut evicted = false;
        if let Some(uri) = &uri {
            if let Some(entry) = cache.entries.get_mut(uri) {
                entry.last_used = used;
            } else {
                evicted = true;
            }
        }
        let visible = (exists, uri.filter(|_| !evicted));
        if pending || (fresh && !evicted && !enlarge) {
            return visible;
        }
        let Ok(slot) = self.local_jobs.clone().try_acquire_owned() else {
            // A finishing worker will wake the UI. Do not accumulate queued jobs.
            return visible;
        };
        let probe = cache.probes.get_mut(&key).unwrap();
        probe.checking = true;
        if evicted {
            probe.uri = None;
        }
        let previous = if evicted || enlarge {
            None
        } else {
            probe.source.clone()
        };
        if previous.is_none() {
            probe.side = side;
        }
        drop(cache);
        let locate = search(exists == Some(false));
        let ctx = ctx.clone();
        let covers = self.covers.clone();
        tokio::task::spawn_blocking(move || {
            let source = locate().map(Source::new);
            let image = source
                .as_ref()
                .filter(|s| Some(*s) != previous.as_ref())
                .and_then(|s| s.image(side));
            covers.lock().finish_probe(key, source, image);
            drop(slot);
            ctx.request_repaint();
        });
        visible
    }

    pub(super) fn slots() -> Arc<tokio::sync::Semaphore> {
        Arc::new(tokio::sync::Semaphore::new(LOCAL_JOBS))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn decoded_art_is_shared_bounded_and_replaced_when_the_source_changes() {
        let home = tempfile::tempdir().unwrap();
        let audio = home.path().join("silent.flac");
        std::fs::write(&audio, []).unwrap();
        let art = audio.with_extension("png");
        image::DynamicImage::new_rgb8(300, 150).save(&art).unwrap();
        let ctx = egui::Context::default();
        let loader = CoverLoader::install(&ctx);
        let id = egui::Id::new("track");
        let probe = |side| {
            loader.local(&ctx, id, side, |_| {
                let path = audio.clone();
                move || Some(path)
            })
        };
        let wait = || async {
            for _ in 0..400 {
                if !loader.covers.lock().probes[&id].checking {
                    return;
                }
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
            panic!("local artwork did not finish")
        };
        assert_eq!(probe(256), (None, None));
        wait().await;
        let (found, uri) = probe(256);
        assert_eq!(found, Some(true));
        let uri = uri.unwrap();
        assert!(!uri.contains("silent"));
        assert_eq!(loader.covers.lock().byte_size(), 256 * 128 * 4);
        let load = |uri: &str| {
            let egui::load::ImagePoll::Ready { image } =
                ctx.try_load_image(uri, Default::default()).unwrap()
            else {
                panic!("no image")
            };
            image
        };
        assert!(Arc::ptr_eq(&load(&uri), &load(&uri)));
        assert_eq!(probe(640).1.as_ref(), Some(&uri));
        wait().await;
        let full = probe(640).1.unwrap();
        assert_ne!(uri, full);
        assert_eq!(load(&full).size, [300, 150]);
        assert_eq!(loader.covers.lock().trim(usize::MAX, 10), [uri]);

        image::DynamicImage::new_rgb8(182, 180).save(art).unwrap();
        loader.covers.lock().probes.get_mut(&id).unwrap().checked = Some(Instant::now() - REFRESH);
        assert_eq!(probe(640).1.as_ref(), Some(&full));
        wait().await;
        let changed = probe(640).1.unwrap();
        assert_eq!(load(&changed).size, [182, 180]);
        assert_eq!(loader.covers.lock().trim(1, 10), [full, changed]);
        assert_eq!(loader.covers.lock().byte_size(), 0);
        // Eviction permits a fresh load without waiting for the refresh period.
        assert_eq!(probe(256).1, None);
        wait().await;
        assert!(probe(256).1.is_some());
    }

    #[tokio::test]
    async fn no_unbounded_waiting_jobs_and_missing_input_is_negatively_cached() {
        let ctx = egui::Context::default();
        let loader = CoverLoader::install(&ctx);
        let slots = loader
            .local_jobs
            .clone()
            .try_acquire_many_owned(LOCAL_JOBS as u32)
            .unwrap();
        for index in 0..150 {
            let (found, uri) = loader.local(
                &ctx,
                egui::Id::new(index),
                256,
                |_| -> fn() -> Option<PathBuf> {
                    panic!("waiting for a slot must not construct work")
                },
            );
            assert!(found.is_none() && uri.is_none());
        }
        loader.trim(&ctx);
        assert_eq!(loader.covers.lock().probes.len(), MAX_CACHE_ENTRIES);
        drop(slots);
        let id = egui::Id::new("absent");
        loader.local(&ctx, id, 256, |_| || None);
        for _ in 0..150 {
            if !loader.covers.lock().probes[&id].checking {
                break;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        let value = loader.local(&ctx, id, 256, |_| -> fn() -> Option<PathBuf> {
            panic!("probe should be cached")
        });
        assert_eq!(value, (Some(false), None));
    }

    #[test]
    fn malformed_and_oversized_images_are_rejected() {
        let input = |bytes| {
            image::ImageReader::with_format(std::io::Cursor::new(bytes), image::ImageFormat::Png)
        };
        assert!(decode(input(vec![0, 1, 2]), 256).is_none());
        let mut png = std::io::Cursor::new(Vec::new());
        image::DynamicImage::new_rgb8(8193, 1)
            .write_to(&mut png, image::ImageFormat::Png)
            .unwrap();
        assert!(decode(input(png.into_inner()), 256).is_none());
    }
}
