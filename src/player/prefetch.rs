use super::AudioPlayer;
use std::{
    collections::VecDeque,
    path::PathBuf,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use tokio::io::AsyncWriteExt;

const LIMIT: u64 = 12 * 1024 * 1024;
const TTL: Duration = Duration::from_secs(600);

struct Entry {
    source: String,
    direct: String,
    file: Option<tempfile::TempPath>,
    created: Instant,
    buffering: bool,
}

impl Entry {
    fn target(&self) -> &str {
        self.file
            .as_ref()
            .and_then(|path| path.to_str())
            .unwrap_or(&self.direct)
    }

    fn fresh(&self) -> bool {
        self.created.elapsed()
            < if self.file.is_some() {
                TTL
            } else {
                Duration::from_secs(120)
            }
    }
}

#[derive(Default)]
struct Cache {
    recent: VecDeque<Arc<Entry>>,
    // Keep the file alive until mpv has moved to the next load.
    active: Option<Arc<Entry>>,
}

impl Cache {
    fn insert(&mut self, entry: Entry) {
        self.recent
            .retain(|e| e.source != entry.source && e.fresh());
        self.recent.push_front(Arc::new(entry));
        self.recent.truncate(5);
    }
    fn lookup(&mut self, url: &str) -> Option<String> {
        let index = self
            .recent
            .iter()
            .position(|e| e.source == url && e.fresh());
        self.active = index.and_then(|i| self.recent.remove(i));
        let active = self.active.as_ref()?;
        self.recent.push_front(active.clone());
        Some(active.target().to_owned())
    }
}

#[derive(Default)]
pub(super) struct Prefetch {
    cache: Arc<Mutex<Cache>>,
    worker: Option<tokio::task::JoinHandle<()>>,
}

impl Drop for Prefetch {
    fn drop(&mut self) {
        self.cancel();
    }
}

impl Prefetch {
    pub(super) fn cancel(&mut self) {
        if let Some(worker) = self.worker.take() {
            worker.abort();
        }
    }

    pub(super) fn lookup(&self, url: &str) -> Option<String> {
        self.cache.lock().ok()?.lookup(url)
    }

    pub(super) fn schedule(&mut self, sources: Vec<String>) {
        self.cancel();
        if sources.is_empty() {
            return;
        }
        let cache = self.cache.clone();
        self.worker = Some(tokio::spawn(async move {
            for source in sources.into_iter().take(3) {
                let cached = cache.lock().ok().and_then(|mut c| {
                    let i = c
                        .recent
                        .iter()
                        .position(|e| e.source == source && e.fresh())?;
                    let entry = c.recent.remove(i)?;
                    c.recent.push_front(entry.clone());
                    Some(entry)
                });
                let (direct, created) = match cached {
                    Some(entry) if entry.buffering => (entry.direct.clone(), entry.created),
                    Some(_) => continue,
                    None => {
                        let Some(url) = resolve(&source).await else {
                            continue;
                        };
                        (url, Instant::now())
                    }
                };
                // Expose the URL immediately. A cancelled transfer can resume preparation
                // on the next plan without waiting for another resolver process.
                if let Ok(mut c) = cache.lock() {
                    c.insert(Entry {
                        source: source.clone(),
                        direct: direct.clone(),
                        created,
                        file: None,
                        buffering: true,
                    });
                }
                let file = buffer(&direct).await;
                if let Ok(mut c) = cache.lock() {
                    c.insert(Entry {
                        source,
                        direct,
                        created,
                        file,
                        buffering: false,
                    });
                }
            }
        }));
    }
}

async fn resolve(source: &str) -> Option<String> {
    #[cfg(test)]
    if source.starts_with("http://127.0.0.1:") {
        return Some(source.to_owned());
    }
    let executable = AudioPlayer::resolve_ytdl_binary().unwrap_or_else(|| PathBuf::from("yt-dlp"));
    let mut command = tokio::process::Command::from(crate::background_command(executable));
    command
        .kill_on_drop(true)
        .args([
            "--no-playlist",
            "--no-warnings",
            "--socket-timeout",
            "8",
            "--extractor-retries",
            "0",
            "--js-runtimes",
            "node",
            "-f",
            "bestaudio[protocol=https]",
            "--get-url",
            "--",
        ])
        .arg(source);
    let output = tokio::time::timeout(Duration::from_secs(18), command.output())
        .await
        .ok()?
        .ok()?;
    let url = std::str::from_utf8(&output.stdout).ok()?.trim();
    (output.status.success() && url.starts_with("https://") && !url.contains(char::is_whitespace))
        .then(|| url.to_owned())
}

async fn buffer(url: &str) -> Option<tempfile::TempPath> {
    let mut response = crate::http::client()
        .ok()?
        .get(url)
        .timeout(Duration::from_secs(60))
        .send()
        .await
        .ok()?;
    let size = response.content_length()?;
    if response.status() != reqwest::StatusCode::OK
        || !(1..=LIMIT).contains(&size)
        || !response
            .headers()
            .get("content-type")?
            .to_str()
            .ok()?
            .starts_with("audio/")
    {
        return None;
    }
    let (file, path) = tempfile::NamedTempFile::new().ok()?.into_parts();
    let mut file = tokio::fs::File::from_std(file);
    let mut written = 0;
    let start = Instant::now();
    while let Some(bytes) = response.chunk().await.ok()? {
        written += bytes.len() as u64;
        if written > size {
            return None;
        }
        file.write_all(&bytes).await.ok()?;
        // Limit speculative transfers to 512 KiB/s, one at a time.
        let budget = Duration::from_secs_f64(written as f64 / 524288.);
        if let Some(wait) = budget.checked_sub(start.elapsed()) {
            tokio::time::sleep(wait).await;
        }
    }
    file.flush().await.ok()?;
    (written == size).then_some(path)
}

#[cfg(all(test, unix))]
impl Prefetch {
    pub(super) async fn join(&mut self) {
        self.worker.take().unwrap().await.unwrap();
    }
}

#[test]
fn cache_is_bounded_reusable_and_expires() {
    let mut cache = Cache::default();
    for i in 0..6 {
        cache.insert(Entry {
            source: i.to_string(),
            direct: format!("stream-{i}"),
            file: None,
            created: Instant::now(),
            buffering: false,
        });
    }
    assert_eq!(cache.recent.len(), 5);
    assert_eq!(cache.lookup("0"), None);
    for _ in 0..2 {
        assert_eq!(cache.lookup("2").as_deref(), Some("stream-2"));
    }
    cache.insert(Entry {
        source: "old".into(),
        direct: "stale".into(),
        file: None,
        created: Instant::now() - Duration::from_secs(121),
        buffering: false,
    });
    assert_eq!(cache.lookup("old"), None);
}
