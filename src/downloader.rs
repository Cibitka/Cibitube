use crate::lyrics::{LrcParser, LyricsClient};
use crate::models::Track;
use crate::settings::AppSettings;
use sha2::{Digest, Sha256};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::PathBuf;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};
use std::thread;
use std::time::{Duration, Instant};

#[derive(Clone, Debug)]
pub struct DownloadOptions {
    pub download_dir: String,
    pub audio_format: String,
    pub embed_cover: bool,
    pub save_cover_file: bool,
    pub save_lyrics_lrc: bool,
    pub google_cookie: String,
}

impl DownloadOptions {
    pub fn from_settings(s: &AppSettings) -> Self {
        Self {
            download_dir: s.download_dir.clone(),
            audio_format: s.download_audio_format.clone(),
            embed_cover: s.download_embed_cover,
            save_cover_file: s.download_save_cover_file,
            save_lyrics_lrc: s.download_save_lyrics_lrc,
            google_cookie: s.youtube_cookie().to_owned(),
        }
    }
}

#[derive(Clone, Default)]
pub(crate) struct DownloadControl(Arc<AtomicBool>);

impl DownloadControl {
    pub(crate) fn cancel(&self) {
        self.0.store(true, Ordering::Relaxed);
    }

    fn cancelled(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }

    pub(crate) fn same_job(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

struct DownloadTask {
    pub track: Track,
    pub options: DownloadOptions,
    control: DownloadControl,
}

#[derive(Clone)]
pub(crate) enum DownloadState {
    Queued,
    Active {
        attempt: u8,
        percent: f32,
        speed: Option<f64>,
        processing: bool,
    },
}

pub(crate) enum DownloadEvent {
    Progress(String, DownloadControl, DownloadState),
    Finished(Track, DownloadControl, Result<(String, PathBuf), String>),
}

pub struct Downloader {
    tx: Option<mpsc::Sender<DownloadTask>>,
    worker: Option<thread::JoinHandle<()>>,
}

impl Downloader {
    pub fn new(ctx: eframe::egui::Context) -> (Self, mpsc::Receiver<DownloadEvent>) {
        let (task_tx, task_rx) = mpsc::channel::<DownloadTask>();
        let (result_tx, result_rx) = mpsc::channel();
        let worker = thread::spawn(move || {
            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .ok();
            let lyrics_client = LyricsClient::new();
            let send = |event| {
                let _ = result_tx.send(event);
                ctx.request_repaint();
            };
            while let Ok(task) = task_rx.recv() {
                let mut result = Err(crate::i18n::text("Загрузка не началась").to_owned());
                let mut video_id = task.track.id.clone();
                let mut searched_mirrors = false;
                let mut mirror_queue: Vec<String> = Vec::new();
                'outer: loop {
                    let mut saw_unavailable = false;
                    let mut saw_bot_check = false;
                    let mut tried_cookies = false;
                    let mut attempt = 1u8;
                    while attempt <= 3 {
                        if task.control.cancelled() {
                            break 'outer;
                        }
                        let use_cookies = !task.options.google_cookie.is_empty()
                            && (attempt == 3 || saw_bot_check);
                        if use_cookies {
                            tried_cookies = true;
                        }
                        let progress = |percent, speed, processing| {
                            send(DownloadEvent::Progress(
                                task.track.id.clone(),
                                task.control.clone(),
                                DownloadState::Active {
                                    attempt,
                                    percent,
                                    speed,
                                    processing,
                                },
                            ));
                        };
                        progress(0.0, None, false);
                        result = Self::run_download(
                            &task,
                            &video_id,
                            attempt,
                            use_cookies,
                            rt.as_ref(),
                            &lyrics_client,
                            &progress,
                        );
                        if result.is_ok() || task.control.cancelled() {
                            break 'outer;
                        }
                        if let Err(err) = &result {
                            if youtube_restriction(err).is_some() {
                                break 'outer;
                            }
                            if is_video_unavailable(err) {
                                saw_unavailable = true;
                                break;
                            }
                            if is_bot_check(err) {
                                if !tried_cookies && !task.options.google_cookie.is_empty() {
                                    saw_bot_check = true;
                                    attempt = 3;
                                    continue;
                                }
                                break 'outer;
                            }
                        }
                        if attempt < 3 {
                            for _ in 0..(u16::from(attempt) * 10) {
                                if task.control.cancelled() {
                                    break 'outer;
                                }
                                thread::sleep(Duration::from_millis(100));
                            }
                        }
                        attempt += 1;
                    }

                    // If the original Video ID is permanently unavailable (common for Topic/Art Tracks),
                    // search for a playable mirror instead of retrying the dead ID.
                    if saw_unavailable && !saw_bot_check && !task.control.cancelled() {
                        if !searched_mirrors {
                            searched_mirrors = true;
                            mirror_queue = search_mirror_ids(&task.track, &task.control);
                        }
                        if let Some(next_id) = mirror_queue.first().cloned() {
                            mirror_queue.remove(0);
                            video_id = next_id;
                            continue 'outer;
                        }
                    }
                    break;
                }
                send(DownloadEvent::Finished(task.track, task.control, result));
            }
        });

        (
            Self {
                tx: Some(task_tx),
                worker: Some(worker),
            },
            result_rx,
        )
    }

    fn run_download(
        task: &DownloadTask,
        video_id: &str,
        attempt: u8,
        use_cookies: bool,
        rt: Option<&tokio::runtime::Runtime>,
        lyrics_client: &LyricsClient,
        progress: &impl Fn(f32, Option<f64>, bool),
    ) -> Result<(String, PathBuf), String> {
        let opts = &task.options;

        std::fs::create_dir_all(&opts.download_dir).map_err(|e| {
            crate::localized_format!(
                "Не удалось создать папку загрузок: {e}",
                "Could not create the download folder: {e}"
            )
        })?;

        let mut ffmpeg = crate::background_command("ffmpeg");
        ffmpeg.arg("-version");
        if !run_bounded(
            &mut ffmpeg,
            &task.control,
            Duration::from_secs(8),
            &|_, _, _| {},
        )
        .is_ok_and(|(status, _)| status.success())
        {
            return Err(
                crate::i18n::text("Для скачивания и конвертации нужен работающий FFmpeg.").into(),
            );
        }

        let safe_title = Self::track_basename(&task.track);
        // Download and convert inside a staging dir on the same filesystem so interrupted runs
        // never leave truncated audio files or leftover .webm/.part files in download_dir.
        let staging = tempfile::Builder::new()
            .prefix(".cibitube-tmp-")
            .tempdir_in(&opts.download_dir)
            .map_err(|e| {
                crate::localized_format!(
                    "Не удалось создать временную папку загрузки: {e}",
                    "Could not create a temporary download folder: {e}"
                )
            })?;
        // '%' в шаблоне yt-dlp это спецсимвол, экранируем
        let template_name = safe_title.replace('%', "%%");
        let output_template = staging
            .path()
            .join(format!("{template_name}.%(ext)s"))
            .to_string_lossy()
            .to_string();
        let url = format!("https://www.youtube.com/watch?v={video_id}");

        let format = match attempt {
            1 => "ba[protocol=https]/ba/b",
            2 => "ba[protocol^=m3u8]/ba/b",
            _ => "ba/b",
        };
        let mut cmd = crate::background_command(Self::resolve_ytdl_path());
        cmd.arg("--newline")
            .arg("--progress")
            .arg("--progress-delta")
            .arg("0.4")
            .arg("--progress-template")
            .arg("download:CIBITUBE %(progress._percent_str)s|%(progress.speed)s")
            .arg("-x")
            .arg("--no-playlist")
            .arg("-f")
            .arg(format)
            .arg("--audio-format")
            .arg(&opts.audio_format)
            .arg("--audio-quality")
            .arg("0")
            .arg("--embed-metadata")
            .arg("--no-overwrites")
            .arg("--socket-timeout")
            .arg("15")
            .arg("--retries")
            .arg("0")
            .arg("--extractor-retries")
            .arg("0")
            .arg("--fragment-retries")
            .arg("2")
            .arg("--abort-on-unavailable-fragments")
            .arg("--js-runtimes")
            .arg("node");

        let cookie_file = if use_cookies && !opts.google_cookie.is_empty() {
            Some(youtube_cookie_file(&opts.google_cookie).map_err(|e| {
                crate::localized_format!(
                    "Не удалось подготовить авторизацию для yt-dlp: {}",
                    "Could not prepare authentication for yt-dlp: {}",
                    e.kind()
                )
            })?)
        } else {
            None
        };
        if let Some(file) = &cookie_file {
            cmd.arg("--cookies").arg(file.path());
        }

        // The final attempt saves the audio even when artwork post-processing fails.
        let embed_cover = opts.embed_cover && attempt < 3;
        let save_cover = opts.save_cover_file && attempt < 3;
        if embed_cover {
            cmd.arg("--embed-thumbnail");
        }
        if save_cover {
            cmd.arg("--write-thumbnail")
                .arg("--convert-thumbnails")
                .arg("jpg");
        }
        cmd.arg("-o").arg(&output_template).arg("--").arg(&url);

        let (status, errors) =
            run_bounded(&mut cmd, &task.control, Duration::from_secs(240), progress)?;
        if !status.success() {
            let stderr = errors;
            let meaningful_err = stderr
                .lines()
                .filter(|l| {
                    let trim = l.trim();
                    trim.contains("ERROR:")
                        || trim.contains("timed out")
                        || trim.contains("HTTP Error")
                })
                .collect::<Vec<_>>()
                .join("; ");

            let err_summary = if !meaningful_err.is_empty() {
                meaningful_err
            } else {
                stderr
                    .lines()
                    .filter(|l| !l.trim().is_empty())
                    .rev()
                    .take(2)
                    .collect::<Vec<_>>()
                    .into_iter()
                    .rev()
                    .collect::<Vec<_>>()
                    .join(" ")
            };

            let message = if err_summary.is_empty() {
                status.to_string()
            } else {
                err_summary
                    .split_whitespace()
                    .map(|word| {
                        if word.contains("https://") || word.contains("http://") {
                            "[URL]"
                        } else {
                            word
                        }
                    })
                    .collect::<Vec<_>>()
                    .join(" ")
            };
            return Err(format!("yt-dlp: {message}"));
        }

        let staged_audio = staging
            .path()
            .join(format!("{safe_title}.{}", opts.audio_format));
        if !staged_audio
            .metadata()
            .is_ok_and(|meta| meta.is_file() && meta.len() > 0)
        {
            return Err(
                crate::i18n::text("yt-dlp завершился, но итоговый аудиофайл отсутствует.")
                    .to_owned(),
            );
        }
        let audio =
            PathBuf::from(&opts.download_dir).join(format!("{safe_title}.{}", opts.audio_format));
        move_file_atomic(&staged_audio, &audio).map_err(|e| {
            crate::localized_format!(
                "Не удалось сохранить итоговый аудиофайл: {e}",
                "Could not save the final audio file: {e}"
            )
        })?;
        if save_cover {
            let staged_cover = staging.path().join(format!("{safe_title}.jpg"));
            if staged_cover
                .metadata()
                .is_ok_and(|meta| meta.is_file() && meta.len() > 0)
            {
                let cover = PathBuf::from(&opts.download_dir).join(format!("{safe_title}.jpg"));
                let _ = move_file_atomic(&staged_cover, &cover);
            }
        }
        progress(100.0, None, true);
        // Текст песни (.lrc), только после успешной загрузки аудио
        let mut lyrics_saved = false;
        if opts.save_lyrics_lrc {
            if let Some(runtime) = rt {
                let duration = LrcParser::parse_timestamp(&task.track.duration_text)
                    .filter(|&millis| millis > 0)
                    .map(|millis| millis / 1000);
                if let Some(lyrics) = runtime.block_on(async {
                    let cancellation = async {
                        while !task.control.cancelled() {
                            tokio::time::sleep(Duration::from_millis(100)).await;
                        }
                    };
                    tokio::select! {
                        _ = cancellation => None,
                        lyrics = tokio::time::timeout(
                            Duration::from_secs(18),
                            lyrics_client.fetch_with_meta(&task.track.title, &task.track.artist, None, duration),
                        ) => lyrics.ok().flatten(),
                    }
                }) {
                    let staged_lrc = staging.path().join(format!("{safe_title}.lrc"));
                    let lrc_path =
                        PathBuf::from(&opts.download_dir).join(format!("{safe_title}.lrc"));
                    let mut lrc = format!(
                        "[ti:{}]\n[ar:{}]\n[by:Cibitube]\n",
                        task.track.title, task.track.artist
                    );
                    if lyrics.is_synced && !lyrics.lines.is_empty() {
                        if lyrics.offset_ms != 0 {
                            lrc.push_str(&format!("[offset:{}]\n", lyrics.offset_ms));
                        }
                        for line in &lyrics.lines {
                            let minutes = line.start_ms / 60_000;
                            let seconds = line.start_ms / 1_000 % 60;
                            let millis = line.start_ms % 1_000;
                            lrc.push_str(&format!(
                                "[{minutes:02}:{seconds:02}.{millis:03}]{}\n",
                                line.text
                            ));
                        }
                    } else {
                        lrc.push_str(&lyrics.plain);
                    }
                    lyrics_saved = std::fs::write(&staged_lrc, lrc).is_ok()
                        && move_file_atomic(&staged_lrc, &lrc_path).is_ok();
                }
            }
        }

        let mut details = vec![crate::i18n::text("Аудио")];
        if embed_cover || save_cover {
            details.push(crate::i18n::text("Обложка"));
        }
        if lyrics_saved {
            details.push(crate::i18n::text("Текст"));
        }
        if video_id != task.track.id {
            details.push(crate::i18n::text("зеркало"));
        }
        Ok((
            crate::localized_format!("Скачано ({})", "Downloaded ({})", details.join(" + ")),
            audio.canonicalize().unwrap_or(audio),
        ))
    }

    /// Безопасное имя файла: без запрещённых символов, без точек/пробелов по краям,
    /// не длиннее 150 символов, без зарезервированных имён Windows.
    pub fn sanitize_filename(raw: &str) -> String {
        const FORBIDDEN: [char; 9] = ['/', '\\', ':', '*', '?', '"', '<', '>', '|'];
        const RESERVED: &[&str] = &[
            "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7",
            "COM8", "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
        ];

        let cleaned: String = raw
            .chars()
            .map(|c| {
                if FORBIDDEN.contains(&c) || c.is_control() {
                    '_'
                } else {
                    c
                }
            })
            .collect();

        let limited: String = cleaned.trim().chars().take(150).collect();
        let trimmed = limited
            .trim_matches(|c: char| c == ' ' || c == '.')
            .to_string();

        if trimmed.is_empty() {
            return "track".to_string();
        }

        let stem_upper = trimmed.split('.').next().unwrap_or("").to_uppercase();
        if RESERVED.contains(&stem_upper.as_str()) {
            format!("_{trimmed}")
        } else {
            trimmed
        }
    }

    pub(crate) fn download_basename(raw: &str) -> String {
        let mut name = Self::sanitize_filename(raw);
        let mut limit = name.len().min(225);
        while !name.is_char_boundary(limit) {
            limit -= 1;
        }
        name.truncate(limit);
        name.trim_end_matches([' ', '.']).to_owned()
    }

    pub(crate) fn track_basename(track: &Track) -> String {
        let stem = Self::download_basename(&format!("{} - {}", track.artist, track.title));
        let mut limit = stem.len().min(190);
        while !stem.is_char_boundary(limit) {
            limit -= 1;
        }
        let stem = stem[..limit].trim_end_matches([' ', '.']);
        let id = hex::encode(&Sha256::digest(track.id.as_bytes())[..8]);
        format!("{stem} [{id}]")
    }

    fn resolve_ytdl_path() -> PathBuf {
        let exe = if cfg!(target_os = "windows") {
            "yt-dlp.exe"
        } else {
            "yt-dlp"
        };
        if let Some(home) = dirs::home_dir() {
            let local_bin = home.join(".local/bin").join(exe);
            if local_bin.exists() {
                return local_bin;
            }
        }
        PathBuf::from(exe)
    }

    pub(crate) fn download_with(
        &self,
        track: Track,
        options: DownloadOptions,
    ) -> Option<DownloadControl> {
        let control = DownloadControl::default();
        self.tx
            .as_ref()?
            .send(DownloadTask {
                track,
                options,
                control: control.clone(),
            })
            .ok()?;
        Some(control)
    }
    pub(crate) fn shutdown(&mut self) {
        self.tx.take();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

pub(crate) fn run_bounded(
    command: &mut Command,
    control: &DownloadControl,
    timeout: Duration,
    progress: &impl Fn(f32, Option<f64>, bool),
) -> Result<(ExitStatus, String), String> {
    let (status, _stdout, stderr) = run_bounded_inner(command, control, timeout, progress, false)?;
    Ok((status, stderr))
}

fn run_bounded_capture(
    command: &mut Command,
    control: &DownloadControl,
    timeout: Duration,
    progress: &impl Fn(f32, Option<f64>, bool),
) -> Result<(ExitStatus, String, String), String> {
    run_bounded_inner(command, control, timeout, progress, true)
}

fn run_bounded_inner(
    command: &mut Command,
    control: &DownloadControl,
    timeout: Duration,
    progress: &impl Fn(f32, Option<f64>, bool),
    capture_stdout: bool,
) -> Result<(ExitStatus, String, String), String> {
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(command, 0);
    let capture = || -> std::io::Result<_> {
        let file = tempfile::NamedTempFile::new()?;
        let reader = std::fs::File::open(file.path())?;
        let writer = file.reopen()?;
        Ok((file, reader, writer))
    };
    let (_stdout, mut output, stdout_writer) = capture().map_err(|e| e.to_string())?;
    let (_stderr, mut errors, stderr_writer) = capture().map_err(|e| e.to_string())?;
    let mut child = command
        .stdin(Stdio::null())
        .stdout(stdout_writer)
        .stderr(stderr_writer)
        .spawn()
        .map_err(|error| {
            crate::localized_format!(
                "Не удалось запустить загрузчик: {error}",
                "Could not start the downloader: {error}"
            )
        })?;
    let deadline = Instant::now() + timeout;
    let mut pending = Vec::new();
    let status = loop {
        if control.cancelled() || Instant::now() >= deadline {
            stop_process(&mut child);
            return Err(if control.cancelled() {
                crate::i18n::text("Загрузка отменена").into()
            } else {
                crate::localized_format!(
                    "Загрузчик превысил лимит {} сек.",
                    "The downloader exceeded the {} second time limit.",
                    timeout.as_secs()
                )
            });
        }
        let status = match child.try_wait() {
            Ok(status) => status,
            Err(error) => {
                stop_process(&mut child);
                return Err(crate::localized_format!(
                    "Ошибка ожидания загрузчика: {error}",
                    "Could not wait for the downloader: {error}"
                ));
            }
        };

        if !capture_stdout
            && Read::by_ref(&mut output)
                .take(16_384)
                .read_to_end(&mut pending)
                .is_ok()
        {
            if let Some(last_line) = pending.iter().rposition(|byte| *byte == b'\n') {
                for line in String::from_utf8_lossy(&pending[..=last_line]).lines() {
                    if let Some((percent, speed)) = parse_progress(line) {
                        progress(percent, speed, false);
                    }
                }
                pending.drain(..=last_line);
            }
            if pending.len() > 32_768 {
                pending.clear();
            }
        }
        if let Some(status) = status {
            break status;
        }
        thread::sleep(Duration::from_millis(100));
    };
    let stdout = if capture_stdout {
        let mut buf = Vec::new();
        let _ = output.seek(SeekFrom::Start(0));
        let _ = output.take(65_536).read_to_end(&mut buf);
        String::from_utf8_lossy(&buf).into_owned()
    } else {
        String::new()
    };
    let mut tail = Vec::new();
    if let Ok(size) = errors.metadata().map(|meta| meta.len()) {
        let _ = errors.seek(SeekFrom::Start(size.saturating_sub(16_384)));
        let _ = errors.take(16_384).read_to_end(&mut tail);
    }
    Ok((status, stdout, String::from_utf8_lossy(&tail).into_owned()))
}

fn move_file_atomic(from: &std::path::Path, to: &std::path::Path) -> std::io::Result<()> {
    match std::fs::rename(from, to) {
        Ok(()) => Ok(()),
        Err(_) => {
            std::fs::copy(from, to)?;
            let _ = std::fs::remove_file(from);
            Ok(())
        }
    }
}

pub(crate) fn search_mirror_ids(track: &Track, control: &DownloadControl) -> Vec<String> {
    let artist = clean_artist_for_search(&track.artist);
    let title = track.title.trim();
    if is_generic_artist(&artist) || title.is_empty() {
        return Vec::new();
    }
    let search_title = strip_search_noise(title);
    let search_title = if search_title.is_empty() {
        title.to_owned()
    } else {
        search_title
    };
    let query =
        if artist.is_empty() || normalize_text(&search_title).contains(&normalize_text(&artist)) {
            search_title
        } else {
            format!("{artist} - {search_title}")
        };
    if query.is_empty() {
        return Vec::new();
    }
    let mut cmd = crate::background_command(Downloader::resolve_ytdl_path());
    cmd.arg("--no-playlist")
        .arg("--no-warnings")
        .arg("--flat-playlist")
        .arg("--print")
        .arg("%(id)s|%(duration)s|%(channel)s|%(title)s")
        .arg("--socket-timeout")
        .arg("15")
        .arg("--js-runtimes")
        .arg("node")
        .arg("--")
        .arg(format!("ytsearch10:{query}"));

    let Ok((status, stdout, _)) =
        run_bounded_capture(&mut cmd, control, Duration::from_secs(30), &|_, _, _| {})
    else {
        return Vec::new();
    };
    if !status.success() {
        return Vec::new();
    }
    let expected_secs = LrcParser::parse_timestamp(&track.duration_text)
        .filter(|&millis| millis > 0)
        .map(|millis| millis / 1000);
    parse_mirror_candidates(&stdout, &track.id, title, &artist, expected_secs)
}

// "Video unavailable", HTTP 403 and a network timeout alone do not prove a ban.
pub(crate) fn youtube_restriction(err: &str) -> Option<&'static str> {
    let lower = err.to_lowercase();
    let has = |phrases: &[&str]| phrases.iter().any(|phrase| lower.contains(phrase));
    let reason = if has(&["private video", "video is private", "закрытый доступ"]) {
        "Это приватное видео YouTube."
    } else if has(&[
        "members-only",
        "members only",
        "join this channel to get access",
    ]) {
        "Трек доступен только спонсорам канала YouTube."
    } else if has(&["confirm your age", "age-restricted", "age restricted"]) {
        "На YouTube у трека есть возрастное ограничение."
    } else if has(&[
        "account associated with this video has been terminated",
        "account has been terminated",
        "channel has been terminated",
    ]) {
        "YouTube заблокировал канал с этим треком."
    } else if has(&[
        "blocked it in your country",
        "not available in your country",
        "not made this video available in your country",
        "blocked in your country",
        "недоступно в вашей стране",
    ]) {
        "Трек недоступен на YouTube в вашем регионе."
    } else if has(&[
        "copyright claim",
        "copyright grounds",
        "copyright infringement",
        "copyright takedown",
        "blocked due to the claimed content",
        "по требованию правообладателя",
    ]) {
        "Трек заблокирован на YouTube по требованию правообладателя."
    } else if has(&[
        "violating youtube",
        "violation of youtube",
        "violates youtube",
        "нарушение правил сообщества",
    ]) {
        "YouTube заблокировал трек за нарушение правил."
    } else if has(&[
        "video has been blocked",
        "video is blocked",
        "blocked by youtube",
        "who has blocked it",
        "видео заблокировано",
    ]) {
        "Трек заблокирован на YouTube."
    } else if has(&[
        "video has been removed",
        "removed by the uploader",
        "video has been deleted",
        "видео удалено",
    ]) {
        "Трек удалён с YouTube."
    } else {
        return None;
    };
    Some(crate::i18n::text(reason))
}

pub(crate) fn is_video_unavailable(err: &str) -> bool {
    let lower = err.to_ascii_lowercase();
    [
        "video unavailable",
        "this video is not available",
        "private video",
        "has been removed",
        "no longer available",
        "not available in your country",
        "account associated with this video has been terminated",
        "copyright claim",
    ]
    .iter()
    .any(|needle| lower.contains(needle))
}

pub(crate) fn is_bot_check(err: &str) -> bool {
    let lower = err.to_ascii_lowercase();
    lower.contains("not a bot")
        || lower.contains("sign in to confirm")
        || lower.contains("use --cookies")
}

fn is_generic_artist(artist: &str) -> bool {
    matches!(
        normalize_text(artist).as_str(),
        "release" | "various artists" | "unknown" | "unknown artist"
    )
}

fn clean_artist_for_search(artist: &str) -> String {
    let mut cleaned = artist.trim();
    if let Some(rest) = cleaned.strip_prefix("Song ") {
        cleaned = rest.trim();
    }
    // Strip trailing duration like " 3:35" sometimes scraped from YouTube Music subtitles
    if let Some((head, tail)) = cleaned.rsplit_once(' ') {
        let is_dur = tail.contains(':')
            && tail.len() <= 8
            && tail.bytes().all(|b| b.is_ascii_digit() || b == b':');
        if is_dur && !head.trim().is_empty() {
            cleaned = head.trim();
        }
    }
    for suffix in [
        " – тема",
        " - тема",
        " — тема",
        " – Тема",
        " - Тема",
        " — Тема",
        " – topic",
        " - topic",
        " — topic",
        " – Topic",
        " - Topic",
        " — Topic",
    ] {
        if let Some(stripped) = cleaned.strip_suffix(suffix) {
            return stripped.trim().to_owned();
        }
    }
    cleaned.to_owned()
}

fn strip_search_noise(title: &str) -> String {
    let mut out = title.trim().to_owned();
    // Drop "(Prod. by ...)" / "(feat. ...)" / "[feat. ...]" chunks that reduce search hits.
    for (open, close) in [('(', ')'), ('[', ']')] {
        let mut rebuilt = String::with_capacity(out.len());
        let mut rest = out.as_str();
        while let Some(start) = rest.find(open) {
            rebuilt.push_str(&rest[..start]);
            let after_open = &rest[start + open.len_utf8()..];
            if let Some(end) = after_open.find(close) {
                let inner = after_open[..end].trim();
                let inner_lc = inner.to_lowercase();
                if inner_lc.starts_with("feat")
                    || inner_lc.starts_with("ft.")
                    || inner_lc.starts_with("prod")
                {
                    rest = &after_open[end + close.len_utf8()..];
                    continue;
                }
                rebuilt.push(open);
                rebuilt.push_str(inner);
                rebuilt.push(close);
                rest = &after_open[end + close.len_utf8()..];
            } else {
                rebuilt.push_str(&rest[start..]);
                rest = "";
                break;
            }
        }
        rebuilt.push_str(rest);
        out = rebuilt;
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn normalize_text(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut prev_space = true;
    for ch in raw.chars().flat_map(|c| c.to_lowercase()) {
        let mapped = match ch {
            'ё' => 'е',
            ' ' => ' ',
            c if c.is_alphanumeric() => c,
            _ => ' ',
        };
        if mapped == ' ' {
            if !prev_space {
                out.push(' ');
                prev_space = true;
            }
        } else {
            out.push(mapped);
            prev_space = false;
        }
    }
    out.trim().to_owned()
}

fn strip_parentheticals(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut depth = 0u32;
    for ch in raw.chars() {
        match ch {
            '(' | '[' => depth = depth.saturating_add(1),
            ')' | ']' => depth = depth.saturating_sub(1),
            _ if depth == 0 => out.push(ch),
            _ => {}
        }
    }
    out
}

fn has_modifier(norm: &str, group: &[&str]) -> bool {
    let padded = format!(" {norm} ");
    group
        .iter()
        .any(|needle| padded.contains(&format!(" {needle} ")))
}

fn extract_core_title(title: &str) -> String {
    let stripped = strip_parentheticals(title);
    let mut norm = normalize_text(&stripped);
    // Remove trailing version keywords that may appear after a dash without brackets,
    // e.g. "LO0K - Slowed".
    let modifier_words = [
        "sped up",
        "speed up",
        "speedup",
        "spedup",
        "slowed",
        "reverb",
        "nightcore",
        "remix",
        "cover",
        "кавер",
        "ремикс",
        "official audio",
        "official video",
        "lyrics",
    ];
    for kw in modifier_words {
        if let Some(head) = norm.strip_suffix(kw) {
            let trimmed = head.trim();
            if !trimmed.is_empty() {
                norm = trimmed.to_owned();
            }
        }
    }
    norm
}

fn tokens_match(required_norm: &str, haystack_norm: &str) -> bool {
    if required_norm.is_empty() {
        return false;
    }
    let req_tokens: Vec<&str> = required_norm.split_whitespace().collect();
    if req_tokens.is_empty() {
        return false;
    }
    let hay_tokens: std::collections::HashSet<&str> = haystack_norm.split_whitespace().collect();
    req_tokens.iter().all(|tok| hay_tokens.contains(tok))
}

fn is_valid_youtube_id(id: &str) -> bool {
    id.len() == 11
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

fn parse_mirror_candidates(
    stdout: &str,
    original_id: &str,
    title: &str,
    artist: &str,
    expected_secs: Option<u64>,
) -> Vec<String> {
    if is_generic_artist(artist) {
        return Vec::new();
    }
    let title_norm = normalize_text(title);
    let core_title = extract_core_title(title);
    let core_word_count = core_title.split_whitespace().count();
    let artist_norm = normalize_text(artist);

    const SPEED_UP: &[&str] = &["speed up", "sped up", "speedup", "spedup"];
    const SLOWED: &[&str] = &["slowed", "reverb"];
    const NIGHTCORE: &[&str] = &["nightcore"];
    const REMIX: &[&str] = &["remix", "ремикс"];
    const COVER: &[&str] = &["cover", "кавер", "piano", "пианино", "transcription"];
    const INSTRUMENTAL: &[&str] = &[
        "instrumental",
        "инструментал",
        "karaoke",
        "караоке",
        "минус",
    ];
    const LIVE: &[&str] = &["live", "лайв", "концерт"];
    const UNWANTED_NOISE: &[&str] = &[
        "1 hour",
        "1 час",
        "hour version",
        "reaction",
        "реакция",
        "tutorial",
        "туториал",
        "flp",
        "was made",
        "8d",
        "bass boosted",
        "слив трека",
        "playlist",
    ];

    let wants_speed_up = has_modifier(&title_norm, SPEED_UP);
    let wants_slowed = has_modifier(&title_norm, SLOWED);
    let wants_nightcore = has_modifier(&title_norm, NIGHTCORE);
    let wants_remix = has_modifier(&title_norm, REMIX);
    let wants_cover = has_modifier(&title_norm, COVER);
    let wants_instrumental = has_modifier(&title_norm, INSTRUMENTAL);
    let wants_live = has_modifier(&title_norm, LIVE);

    let mut scored: Vec<(i32, String)> = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for line in stdout.lines() {
        let mut parts = line.splitn(4, '|');
        let Some(id) = parts.next().map(str::trim) else {
            continue;
        };
        let dur_raw = parts.next().map(str::trim).unwrap_or("");
        let (cand_channel, cand_title) = match (parts.next(), parts.next()) {
            (Some(ch), Some(ti)) => (ch.trim(), ti.trim()),
            (Some(ti), None) => ("", ti.trim()),
            _ => ("", ""),
        };
        if id == original_id || !is_valid_youtube_id(id) || !seen.insert(id.to_owned()) {
            continue;
        }
        let dur = dur_raw
            .parse::<f64>()
            .ok()
            .filter(|d| d.is_finite() && *d > 0.0);
        if let Some(d) = dur {
            if d < 30.0 || d > 900.0 {
                continue;
            }
            if let Some(exp) = expected_secs {
                let exp_f = exp as f64;
                if d < exp_f * 0.4 || d > exp_f * 2.2 {
                    continue;
                }
            }
        }
        let cand_norm = normalize_text(cand_title);
        let chan_norm = normalize_text(cand_channel);
        let cand_combined = format!("{chan_norm} {cand_norm}");

        // Reject noise uploads (1 hour loops, tutorials, reactions, FLP breakdowns, playlists).
        if UNWANTED_NOISE
            .iter()
            .any(|needle| !title_norm.contains(needle) && cand_norm.contains(needle))
        {
            continue;
        }

        // Hard requirement: candidate title must actually match the requested track title.
        let full_title_match = !core_title.is_empty() && tokens_match(&core_title, &cand_norm);
        if !full_title_match {
            continue;
        }

        // Enforce version modifiers so e.g. "(Sped Up)" never grabs regular "Official Audio"
        // and a regular track never grabs "(Piano transcription)" or "(speed up)".
        let c_speed_up = has_modifier(&cand_norm, SPEED_UP);
        let c_slowed = has_modifier(&cand_norm, SLOWED);
        let c_nightcore = has_modifier(&cand_norm, NIGHTCORE);
        let c_remix = has_modifier(&cand_norm, REMIX);
        let c_cover = has_modifier(&cand_norm, COVER);
        let c_instrumental = has_modifier(&cand_norm, INSTRUMENTAL);
        let c_live = has_modifier(&cand_norm, LIVE);

        if wants_speed_up != c_speed_up {
            continue;
        }
        if wants_slowed != c_slowed {
            continue;
        }
        if !wants_nightcore && c_nightcore && !wants_speed_up {
            continue;
        }
        if wants_remix != c_remix {
            continue;
        }
        if !wants_cover && c_cover {
            continue;
        }
        if wants_instrumental != c_instrumental {
            continue;
        }
        if !wants_live && c_live {
            continue;
        }

        let artist_in_title = !artist_norm.is_empty() && tokens_match(&artist_norm, &cand_norm);
        let artist_in_channel = !artist_norm.is_empty()
            && (chan_norm == artist_norm || tokens_match(&artist_norm, &chan_norm));
        // Require artist match (in title or channel), unless the title itself is a distinctive
        // 4+ word exact phrase (e.g. a reupload where the channel renamed the artist).
        if !artist_norm.is_empty()
            && !artist_in_title
            && !artist_in_channel
            && !(core_word_count >= 4 && cand_combined.contains(&core_title))
        {
            continue;
        }

        let mut score = 4i32; // matched core title + modifiers
        if artist_in_channel {
            score += 4;
        }
        if artist_in_title {
            score += 2;
        }
        if cand_norm.contains("официаль")
            || cand_norm.contains("official")
            || cand_norm.contains("audio")
        {
            score += 1;
        }
        if let (Some(d), Some(exp)) = (dur, expected_secs) {
            let diff = (d - exp as f64).abs();
            if diff <= 10.0 {
                score += 3;
            } else if diff <= 30.0 {
                score += 1;
            }
        }
        if score >= 6 {
            scored.push((score, id.to_owned()));
        }
    }
    scored.sort_by_key(|item| std::cmp::Reverse(item.0));
    scored.into_iter().take(3).map(|(_, id)| id).collect()
}

fn stop_process(child: &mut Child) {
    #[cfg(unix)]
    {
        // The process group includes post-processors such as FFmpeg.
        unsafe { libc::kill(-(child.id() as i32), libc::SIGKILL) };
    }
    #[cfg(windows)]
    {
        let _ = crate::background_command("taskkill")
            .args(["/F", "/T", "/PID"])
            .arg(child.id().to_string())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
    let _ = child.kill();
    let _ = child.wait();
}

pub(crate) fn youtube_cookie_file(raw: &str) -> std::io::Result<tempfile::NamedTempFile> {
    let mut file = tempfile::NamedTempFile::new()?;
    writeln!(file, "# Netscape HTTP Cookie File")?;
    for (name, value) in raw
        .split(';')
        .filter_map(|pair| pair.trim().split_once('='))
    {
        if !name.is_empty()
            && !name.contains(char::is_whitespace)
            && !value.contains(char::is_control)
        {
            writeln!(
                file,
                ".youtube.com\tTRUE\t/\tTRUE\t2147483647\t{name}\t{value}"
            )?;
        }
    }
    file.flush()?;
    Ok(file)
}

fn parse_progress(line: &str) -> Option<(f32, Option<f64>)> {
    let (percent, speed) = line.strip_prefix("CIBITUBE ")?.split_once('|')?;
    let percent = percent.trim().strip_suffix('%')?.parse::<f32>().ok()?;
    let speed = speed
        .trim()
        .parse::<f64>()
        .ok()
        .filter(|n| n.is_finite() && *n >= 0.0);
    percent
        .is_finite()
        .then_some((percent.clamp(0.0, 100.0), speed))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_yt_dlp_progress_and_bounds_long_unicode_names() {
        assert_eq!(
            parse_progress("CIBITUBE  13.2%|1024.5"),
            Some((13.2, Some(1024.5)))
        );
        assert_eq!(parse_progress("CIBITUBE 100.0%|NA"), Some((100.0, None)));
        assert_eq!(parse_progress("CIBITUBE NaN%|NA"), None);
        assert_eq!(Downloader::download_basename(&"Я".repeat(150)).len(), 224);
    }

    #[cfg(unix)]
    #[test]
    fn hung_child_is_stopped_and_next_command_can_run() {
        let mut hanging = crate::background_command("sh");
        hanging.args(["-c", "sleep 15 & wait"]);
        let noop = |_, _, _| {};
        let start = Instant::now();
        let timed_out = run_bounded(
            &mut hanging,
            &DownloadControl::default(),
            Duration::from_millis(170),
            &noop,
        );
        assert!(timed_out.unwrap_err().contains("лимит"));
        assert!(start.elapsed() < Duration::from_secs(3));

        let control = DownloadControl::default();
        let signal = control.clone();
        let cancel = thread::spawn(move || {
            thread::sleep(Duration::from_millis(80));
            signal.cancel();
        });
        let aborted = run_bounded(&mut hanging, &control, Duration::from_secs(5), &noop);
        cancel.join().unwrap();
        assert_eq!(aborted.unwrap_err(), "Загрузка отменена");

        let mut next = crate::background_command("sh");
        next.args(["-c", "printf 'CIBITUBE  25.0%%|4096\n'"]);
        let progress = std::cell::Cell::new(None);
        let (status, _) = run_bounded(
            &mut next,
            &DownloadControl::default(),
            Duration::from_secs(2),
            &|percent, speed, _| progress.set(Some((percent, speed))),
        )
        .unwrap();
        assert!(status.success());
        assert_eq!(progress.get(), Some((25.0, Some(4096.0))));
    }

    #[test]
    fn distinguishes_youtube_blocks_from_other_failures() {
        for (error, message) in [
            (
                "Video unavailable. It was blocked due to the claimed content by WMG.",
                "Трек заблокирован на YouTube по требованию правообладателя.",
            ),
            (
                "This video has been removed for violating YouTube's Community Guidelines",
                "YouTube заблокировал трек за нарушение правил.",
            ),
            (
                "Private video. Sign in if you have access",
                "Это приватное видео YouTube.",
            ),
            (
                "This video contains content from someone, who has blocked it in your country",
                "Трек недоступен на YouTube в вашем регионе.",
            ),
            (
                "Video unavailable. This video has been removed by the uploader",
                "Трек удалён с YouTube.",
            ),
        ] {
            assert_eq!(youtube_restriction(error), Some(crate::i18n::text(message)));
        }
        for err in [
            "Video unavailable",
            "HTTP Error 403: Forbidden",
            "timed out",
            "Sign in to confirm you're not a bot",
            "unrecognized file format",
        ] {
            assert_eq!(youtube_restriction(err), None);
        }
    }

    #[test]
    fn detects_unavailable_errors_and_scores_mirror_candidates() {
        assert!(is_video_unavailable(
            "yt-dlp: ERROR: [youtube] d0P_Kzbi08I: Video unavailable. This video is not available"
        ));
        assert!(is_video_unavailable("Private video"));
        assert!(!is_video_unavailable("yt-dlp: timed out"));
        assert!(is_bot_check(
            "ERROR: [youtube] IH1xPiQLsCg: Sign in to confirm you're not a bot. Use --cookies"
        ));

        assert_eq!(clean_artist_for_search("shadowraze – тема"), "shadowraze");
        assert_eq!(
            clean_artist_for_search("Серега Пират - Topic"),
            "Серега Пират"
        );
        assert_eq!(
            clean_artist_for_search("Song Пошлая Молли 3:35"),
            "Пошлая Молли"
        );
        assert_eq!(clean_artist_for_search("Regular Artist"), "Regular Artist");

        let sample = "\
d0P_Kzbi08I|123|shadowraze - Topic|shadowraze - zitraks mode\n\
short123456|15|someone|shadowraze - zitraks mode shorts\n\
remix123456|125|someone|shadowraze - zitraks mode (speed up)\n\
mYyeEtlythQ|123|shadowraze|shadowraze - zitraks mode (Официальная премьера трека)\n\
other123456|130|unrelated|unrelated track\n";
        let picked = parse_mirror_candidates(
            sample,
            "d0P_Kzbi08I",
            "zitraks mode",
            "shadowraze",
            Some(123),
        );
        assert_eq!(picked, vec!["mYyeEtlythQ".to_owned()]);

        // Must never pick a different track by the same artist.
        let wrong_title = "\
RRXFI8qHH60|99|Media Land|kurokov – видосы (Official Audio)\n\
44Xm4r16fHs|98|kurokov - Topic|занят\n";
        assert!(
            parse_mirror_candidates(wrong_title, "Lmjm4Phqf7I", "хотел", "kurokov", None)
                .is_empty()
        );

        // Must match Speed Up / Sped Up modifier and reject regular Official Audio.
        let sped_up = "\
AsUd46Ir-6U|146|eclipse media|Раковая Выхухоль - Сайт (Official Audio) / eclipse media\n\
wMTCf3oVJ2g|121|Минусовочка|Раковая Выхухоль - Сайт ( Speed Up )\n\
iD-zi9r4KXk|121|logan|раковая выхухоль - сайт (speed up)\n";
        let picked_speed = parse_mirror_candidates(
            sped_up,
            "J9Bc4hnmNv4",
            "Сайт (Sped Up)",
            "Раковая Выхухоль",
            None,
        );
        assert!(picked_speed.contains(&"wMTCf3oVJ2g".to_owned()));
        assert!(!picked_speed.contains(&"AsUd46Ir-6U".to_owned()));

        // Must prefer official channel over piano transcription.
        let boksed = "\
e-fuXcLQMEk|167|boksed|Untitled Tag Game OST | caffeine rush (by boxed)\n\
bVctGMV37JM|136|boksed|How \"caffeine rush\" was made (+ FLP in description)\n\
BkLKgJWDQSg|170|gheensi|boksed - caffeine rush (Piano transcription)\n";
        let picked_boksed =
            parse_mirror_candidates(boksed, "mYU9dTyDUnY", "caffeine rush", "boksed", None);
        assert_eq!(picked_boksed, vec!["e-fuXcLQMEk".to_owned()]);

        // Must never mirror-match generic "Release - Topic" placeholder artist.
        let generic = "M-SozOz1jTA|167|proxy|untitled\n";
        assert!(
            parse_mirror_candidates(generic, "DnoNImWRfYE", "untitled", "Release", None).is_empty()
        );
    }

    #[test]
    fn test_sanitize_filename() {
        // Forbidden characters
        let sanitized = Downloader::sanitize_filename("Song/Name\\With:Forbidden*Chars?\"<>|End");
        assert_eq!(sanitized, "Song_Name_With_Forbidden_Chars_____End");

        // Reserved Windows name CON
        assert_eq!(Downloader::sanitize_filename("CON"), "_CON");
        assert_eq!(Downloader::sanitize_filename("con.mp3"), "_con.mp3");

        // Empty string and whitespace
        assert_eq!(Downloader::sanitize_filename(""), "track");
        assert_eq!(Downloader::sanitize_filename("   ...   "), "track");

        // String longer than 150 characters
        let long_title = "a".repeat(200);
        let res_long = Downloader::sanitize_filename(&long_title);
        assert_eq!(res_long.len(), 150);

        // Leading and trailing dots / spaces
        assert_eq!(
            Downloader::sanitize_filename(" ... My Track Name ... "),
            "My Track Name"
        );
    }
}
