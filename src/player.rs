use crate::models::PlaybackInfo;
use serde_json::Value;
use std::io::{BufRead, BufReader, Read, Write};
#[cfg(unix)]
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::Child;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

type IpcReader = Box<dyn Read + Send>;
type IpcWriter = Box<dyn Write + Send>;

// These adapters run on the dedicated reader and writer threads, outside Tokio.
#[cfg(windows)]
struct MpvPipe(
    Arc<tokio::net::windows::named_pipe::NamedPipeClient>,
    tokio::runtime::Handle,
);

#[cfg(windows)]
impl Read for MpvPipe {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        loop {
            self.1.block_on(self.0.readable())?;
            match self.0.try_read(buf) {
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => continue,
                result => return result,
            }
        }
    }
}

#[cfg(windows)]
impl Write for MpvPipe {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        loop {
            self.1.block_on(self.0.writable())?;
            match self.0.try_write(buf) {
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => continue,
                result => return result,
            }
        }
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

struct PreparedStream {
    source: String,
    requested_at: Instant,
    direct_url: Option<String>,
}

#[derive(Clone)]
pub enum PlaybackEvent {
    Loaded,
    Ended,
    Failed(String),
}

const FIRST_LOAD_REQUEST: u64 = 10_000;

pub struct AudioPlayer {
    repaint_context: Arc<Mutex<Option<eframe::egui::Context>>>,
    gain: Mutex<(f64, f64)>,
    audio_filters: Mutex<Option<(bool, bool, bool)>>,
    audio_pulse: Arc<Mutex<(f32, Instant)>>,
    prepared_stream: Arc<Mutex<Option<PreparedStream>>>,
    preparing_stream: Arc<AtomicBool>,
    process: Child,
    cmd_tx: mpsc::Sender<String>,
    #[allow(dead_code)]
    sock_path: PathBuf,
    pub info: Arc<Mutex<PlaybackInfo>>,
    load_request: AtomicU64,
    playback_events: mpsc::Receiver<(u64, PlaybackEvent)>,
    /// true, если mpv завершился или IPC-канал закрылся
    pub mpv_died: Arc<AtomicBool>,
}

impl AudioPlayer {
    #[cfg(unix)]
    fn secure_socket_path() -> PathBuf {
        use std::os::unix::fs::PermissionsExt;
        let base_dir = std::env::var("XDG_RUNTIME_DIR")
            .map(PathBuf::from)
            .or_else(|_| dirs::cache_dir().ok_or(()))
            .unwrap_or_else(|_| std::env::temp_dir());
        let app_dir = base_dir.join("cibitube");
        let _ = std::fs::create_dir_all(&app_dir);
        let _ = std::fs::set_permissions(&app_dir, std::fs::Permissions::from_mode(0o700));
        app_dir.join(format!("mpv-{}.sock", std::process::id()))
    }

    #[cfg(windows)]
    fn secure_socket_path() -> PathBuf {
        // Именованный канал Windows: \\.\pipe\cibitube-mpv-<pid>
        PathBuf::from(format!(r"\\.\pipe\cibitube-mpv-{}", std::process::id()))
    }

    fn resolve_ytdl_binary() -> Option<PathBuf> {
        let exe = if cfg!(target_os = "windows") {
            "yt-dlp.exe"
        } else {
            "yt-dlp"
        };
        let candidate = dirs::home_dir()?.join(".local/bin").join(exe);
        candidate.exists().then_some(candidate)
    }

    /// Wait for the IPC endpoint only while the child is alive.
    fn connect_ipc(
        sock_path: &Path,
        process: &mut Child,
    ) -> Result<(IpcReader, IpcWriter), String> {
        // The bundled Windows mpv can take longer on its first launch after installation.
        let timeout_secs = if cfg!(windows) { 15 } else { 5 };
        let deadline = Instant::now() + Duration::from_secs(timeout_secs);
        loop {
            if let Ok(Some(status)) = process.try_wait() {
                return Err(crate::localized_format!(
                    "mpv завершился при запуске ({status})",
                    "mpv exited during startup ({status})"
                ));
            }

            #[cfg(unix)]
            {
                if let Ok(stream) = UnixStream::connect(sock_path) {
                    let reader = stream.try_clone().map_err(|e| {
                        crate::localized_format!(
                            "Не удалось клонировать сокет mpv: {e}",
                            "Could not clone the mpv socket: {e}"
                        )
                    })?;
                    return Ok((Box::new(reader), Box::new(stream)));
                }
            }

            #[cfg(windows)]
            {
                // Use overlapped I/O so an idle read never blocks a playback command.
                if let Ok(pipe) =
                    tokio::net::windows::named_pipe::ClientOptions::new().open(sock_path)
                {
                    let pipe = Arc::new(pipe);
                    let rt = tokio::runtime::Handle::current();
                    return Ok((
                        Box::new(MpvPipe(pipe.clone(), rt.clone())),
                        Box::new(MpvPipe(pipe, rt)),
                    ));
                }
            }

            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                break;
            }
            thread::sleep(remaining.min(Duration::from_millis(50)));
        }

        let _ = process.kill();
        let _ = process.wait();
        Err(crate::localized_format!(
            "Не удалось подключиться к mpv за {timeout_secs} с.",
            "Connecting to mpv timed out after {timeout_secs} seconds."
        ))
    }

    /// Конструктор с начальной громкостью из настроек.
    pub fn with_volume(initial_volume: f64) -> Result<Self, String> {
        let volume = initial_volume.clamp(0.0, 100.0);
        let sock_path = Self::secure_socket_path();
        #[cfg(unix)]
        let _ = std::fs::remove_file(&sock_path);

        let mut mpv_cmd = crate::background_command("mpv");
        // Explorer launches without a console. mpv would otherwise switch to
        // pseudo-GUI mode and open its own video window even for idle audio.
        #[cfg(windows)]
        mpv_cmd.args([
            "--player-operation-mode=cplayer",
            "--force-window=no",
            "--no-terminal",
        ]);
        mpv_cmd
            .arg("--idle=yes")
            .arg("--no-video")
            .arg("--audio-client-name=Cibitube")
            .arg(format!("--input-ipc-server={}", sock_path.display()))
            .arg("--ytdl-format=bestaudio[protocol=https]/bestaudio/best")
            .arg("--keep-open=no")
            .arg("--network-timeout=15")
            .arg("--cache=yes")
            .arg("--demuxer-max-bytes=67108864")
            .arg("--demuxer-readahead-secs=120")
            .arg("--demuxer-max-back-bytes=33554432")
            .arg(format!("--volume={:.1}", volume))
            .arg("--ytdl-raw-options=js-runtimes=node");

        if let Some(ytdl) = Self::resolve_ytdl_binary() {
            mpv_cmd.arg(format!(
                "--script-opts=ytdl_hook-ytdl_path={}",
                ytdl.display()
            ));
        }

        // Prefer the local installation on Unix. Windows uses the bundled tools.
        #[cfg(unix)]
        if let Some(home) = dirs::home_dir() {
            let current_path = std::env::var_os("PATH").unwrap_or_default();
            let mut paths: Vec<PathBuf> = std::env::split_paths(&current_path).collect();
            paths.insert(0, home.join(".local/bin"));
            if let Ok(new_path) = std::env::join_paths(paths) {
                mpv_cmd.env("PATH", new_path);
            }
        }

        let mut process = mpv_cmd.spawn().map_err(|e| {
            #[cfg(windows)]
            if e.kind() == std::io::ErrorKind::NotFound {
                return crate::localized_format!(
                    "Не найден mpv.exe. Переустановите Cibitube или распакуйте ZIP целиком вместе с папкой tools.",
                    "mpv.exe is missing. Reinstall Cibitube or extract the entire ZIP including the tools folder."
                );
            }
            crate::localized_format!(
                "Не удалось запустить mpv: {e}. Убедитесь, что пакет mpv установлен.",
                "Could not start mpv: {e}. Check that mpv is installed."
            )
        })?;

        let (read_stream, mut write_stream) = Self::connect_ipc(&sock_path, &mut process)?;

        let (cmd_tx, cmd_rx) = mpsc::channel::<String>();
        let info = Arc::new(Mutex::new(PlaybackInfo {
            is_playing: false,
            position_secs: 0.0,
            duration_secs: 0.0,
            volume,
        }));
        let (playback_tx, playback_events) = mpsc::channel();
        let repaint_context = Arc::new(Mutex::new(None::<eframe::egui::Context>));
        let mpv_died = Arc::new(AtomicBool::new(false));

        // Поток записи команд
        thread::spawn(move || {
            while let Ok(cmd) = cmd_rx.recv() {
                let _ = write_stream.write_all(cmd.as_bytes());
                let _ = write_stream.write_all(b"\n");
                let _ = write_stream.flush();
            }
        });

        // Поток чтения событий
        let info_clone = Arc::clone(&info);
        let died_clone = Arc::clone(&mpv_died);
        let audio_pulse = Arc::new(Mutex::new((0.0_f32, Instant::now())));
        let pulse = Arc::clone(&audio_pulse);
        let repaint = Arc::clone(&repaint_context);
        thread::spawn(move || {
            let notify = || {
                if let Ok(context) = repaint.lock() {
                    if let Some(ctx) = context.as_ref() {
                        ctx.request_repaint();
                    }
                }
            };
            let send_event = |event| {
                let _ = playback_tx.send(event);
                notify();
            };
            let mut average = None::<f32>;
            let mut load = None;
            let mut playing_entry = None;
            let mut early_events: Vec<(i64, PlaybackEvent)> = Vec::new();
            let reader = BufReader::new(read_stream);
            for line in reader.lines() {
                let Ok(line_str) = line else { break };
                let Ok(val) = serde_json::from_str::<Value>(&line_str) else {
                    continue;
                };

                if val.get("request_id").and_then(Value::as_i64) == Some(900) {
                    let level = val
                        .pointer("/data/lavfi.astats.Overall.RMS_level")
                        .and_then(Value::as_str)
                        .and_then(|db| db.parse::<f32>().ok())
                        .map(|db| 10.0_f32.powf(db / 20.0))
                        .filter(|level| level.is_finite())
                        .unwrap_or(0.0);
                    let baseline = average.unwrap_or(level);
                    average = Some(baseline * 0.97 + level * 0.03);
                    let hit = (5.5 * (level - baseline) / (baseline + 0.008)).clamp(0.0, 1.0);
                    if let Ok(mut pulse) = pulse.lock() {
                        let decay = (-pulse.1.elapsed().as_secs_f32() * 5.0).exp();
                        pulse.0 = hit.max(pulse.0 * decay);
                        pulse.1 = Instant::now();
                    }
                    continue;
                }
                if val.get("event").and_then(Value::as_str) == Some("start-file") {
                    average = None;
                    playing_entry = val["playlist_entry_id"].as_i64();
                }

                if let Some(request) = val["request_id"]
                    .as_u64()
                    .filter(|id| *id >= FIRST_LOAD_REQUEST)
                {
                    if val["error"].as_str() != Some("success") && request % 2 == 0 {
                        let error = val["error"]
                            .as_str()
                            .unwrap_or(crate::i18n::text("ошибка команды mpv"));
                        send_event((request, PlaybackEvent::Failed(error.to_owned())));
                    }
                    // Modern mpv returns the entry ID from loadfile; the following property
                    // request also supports builds that omit data from the loadfile reply.
                    let entry = if request % 2 == 0 {
                        val["data"]["playlist_entry_id"].as_i64()
                    } else {
                        val["data"].as_i64()
                    };
                    if let Some(entry) = entry {
                        let request = request & !1;
                        load = Some((entry, request));
                        early_events.retain(|(id, event)| {
                            if *id == entry {
                                send_event((request, event.clone()));
                            }
                            *id > entry
                        });
                    }
                }
                let (entry, event) = match val["event"].as_str() {
                    Some("file-loaded") => (playing_entry, Some(PlaybackEvent::Loaded)),
                    Some("end-file") => {
                        if playing_entry == val["playlist_entry_id"].as_i64() {
                            playing_entry = None;
                        }
                        let event = match val["reason"].as_str() {
                            Some("eof") => Some(PlaybackEvent::Ended),
                            Some("error") => Some(PlaybackEvent::Failed(
                                val["file_error"]
                                    .as_str()
                                    .unwrap_or(crate::i18n::text("ошибка mpv"))
                                    .to_owned(),
                            )),
                            _ => None,
                        };
                        (val["playlist_entry_id"].as_i64(), event)
                    }
                    _ => (None, None),
                };
                if let (Some(entry), Some(event)) = (entry, event) {
                    if let Some((_, request)) = load.filter(|(id, _)| *id == entry) {
                        send_event((request, event));
                    } else {
                        if early_events.len() == 8 {
                            early_events.remove(0);
                        }
                        early_events.push((entry, event));
                    }
                }

                if let (Some(name), Some(data)) =
                    (val.get("name").and_then(|n| n.as_str()), val.get("data"))
                {
                    if let Ok(mut lock) = info_clone.lock() {
                        match name {
                            "time-pos" => {
                                if let Some(secs) = data.as_f64() {
                                    lock.position_secs = secs;
                                }
                            }
                            "duration" => {
                                if let Some(d) = data.as_f64() {
                                    lock.duration_secs = d;
                                }
                            }
                            // mpv also reports pause=false while idle, before the first load.
                            "pause" if playing_entry.is_some() => {
                                if let Some(p) = data.as_bool() {
                                    lock.is_playing = !p;
                                }
                            }
                            _ => {}
                        }
                    }
                    if name == "pause" || name == "duration" {
                        notify();
                    }
                }
            }
            // Ошибка чтения ИЛИ обычный EOF = mpv закрыл канал
            died_clone.store(true, Ordering::SeqCst);
            notify();
        });

        for (id, prop) in [(1, "time-pos"), (2, "duration"), (3, "pause")] {
            let _ = cmd_tx
                .send(serde_json::json!({ "command": ["observe_property", id, prop] }).to_string());
        }
        let _ = cmd_tx
            .send(serde_json::json!({ "command": ["set_property", "volume", volume] }).to_string());

        Ok(Self {
            repaint_context,
            gain: Mutex::new((volume, 1.0)),
            audio_filters: Mutex::new(None),
            audio_pulse,
            prepared_stream: Arc::new(Mutex::new(None)),
            preparing_stream: Arc::new(AtomicBool::new(false)),
            process,
            cmd_tx,
            sock_path,
            info,
            load_request: AtomicU64::new(FIRST_LOAD_REQUEST - 2),
            playback_events,
            mpv_died,
        })
    }

    pub fn set_repaint_context(&self, ctx: &eframe::egui::Context) {
        if let Ok(mut context) = self.repaint_context.lock() {
            *context = Some(ctx.clone());
        }
    }

    /// Жив ли процесс mpv (для показа ошибки / перезапуска в UI).
    pub fn is_alive(&self) -> bool {
        !self.mpv_died.load(Ordering::SeqCst)
    }

    pub fn prepare_stream(&self, url: String) -> bool {
        let Ok(mut slot) = self.prepared_stream.lock() else {
            return false;
        };
        if slot.as_ref().is_some_and(|entry| {
            entry.source == url && entry.requested_at.elapsed() < Duration::from_secs(120)
        }) {
            return true;
        }
        if self.preparing_stream.swap(true, Ordering::SeqCst) {
            return false;
        }
        *slot = Some(PreparedStream {
            source: url.clone(),
            requested_at: Instant::now(),
            direct_url: None,
        });
        let cache = Arc::clone(&self.prepared_stream);
        let busy = Arc::clone(&self.preparing_stream);
        tokio::task::spawn_blocking(move || {
            let executable = Self::resolve_ytdl_binary().unwrap_or_else(|| PathBuf::from("yt-dlp"));
            let direct_url = crate::background_command(executable)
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
                .arg(&url)
                .output()
                .ok()
                .filter(|output| output.status.success())
                .and_then(|output| String::from_utf8(output.stdout).ok())
                .map(|output| output.trim().to_owned())
                .filter(|output| {
                    output.starts_with("https://") && !output.contains(char::is_whitespace)
                });
            if let Ok(mut slot) = cache.lock() {
                if let Some(entry) = slot.as_mut().filter(|entry| entry.source == url) {
                    entry.direct_url = direct_url;
                }
            }
            busy.store(false, Ordering::SeqCst);
        });
        true
    }

    pub fn set_audio_processing(&self, normalize: bool, skip_silence: bool, ambient: bool) {
        let desired = (normalize, skip_silence, ambient);
        let Ok(mut current) = self.audio_filters.lock() else {
            return;
        };
        if *current == Some(desired) {
            return;
        }
        *current = Some(desired);
        let mut filters = Vec::new();
        if skip_silence {
            filters.push("lavfi=[silenceremove=stop_periods=-1:stop_duration=0.8:stop_threshold=-55dB:stop_silence=0.2:timestamp=copy]");
        }
        if normalize {
            filters.push("lavfi=[dynaudnorm=f=150:g=9:m=3]");
        }
        if ambient {
            filters.push("@ambient:lavfi=[astats=metadata=1:reset=1:measure_perchannel=none:measure_overall=RMS_level]");
        }
        let cmd = serde_json::json!({"command": ["set_property", "af", filters.join(",")]});
        let _ = self.cmd_tx.send(cmd.to_string());
    }

    #[cfg(test)]
    pub fn play_url(&self, url: &str, start_gain: f64) {
        self.load_url(url, start_gain, false);
    }

    pub fn discard_prepared_stream(&self) {
        if let Ok(mut slot) = self.prepared_stream.lock() {
            *slot = None;
        }
    }

    pub fn load_url(&self, url: &str, start_gain: f64, paused: bool) {
        let request = self.load_request.fetch_add(2, Ordering::SeqCst) + 2;
        self.set_fade_gain(start_gain);
        let prepared = self.prepared_stream.lock().ok().and_then(|mut slot| {
            if slot.as_ref().is_some_and(|entry| entry.source == url) {
                slot.take()
                    .filter(|entry| entry.requested_at.elapsed() < Duration::from_secs(120))
                    .and_then(|entry| entry.direct_url)
            } else {
                None
            }
        });
        let cmd = serde_json::json!({
            "command": ["loadfile", prepared.as_deref().unwrap_or(url), "replace"],
            "request_id": request
        })
        .to_string();
        let get_entry = serde_json::json!({
            "command": ["get_property", "playlist/0/id"],
            "request_id": request + 1
        });
        let pause = serde_json::json!({"command": ["set_property", "pause", paused]});
        if let Ok(mut l) = self.info.lock() {
            l.is_playing = !paused;
            l.position_secs = 0.0;
            l.duration_secs = 0.0;
        }
        let _ = self.cmd_tx.send(format!("{pause}\n{cmd}\n{get_entry}"));
    }

    pub fn stop(&self) {
        self.load_request.fetch_add(2, Ordering::SeqCst);
        let _ = self.cmd_tx.send(r#"{"command":["stop"]}"#.into());
        if let Ok(mut info) = self.info.lock() {
            info.is_playing = false;
            info.position_secs = 0.0;
            info.duration_secs = 0.0;
        }
    }

    pub fn playback_event(&self) -> Option<PlaybackEvent> {
        let current = self.load_request.load(Ordering::SeqCst);
        self.playback_events
            .try_iter()
            .find_map(|(request, event)| {
                if request != current {
                    return None;
                }
                if !matches!(event, PlaybackEvent::Loaded) {
                    if let Ok(mut info) = self.info.lock() {
                        info.is_playing = false;
                    }
                }
                // Several events can arrive before one UI frame. Ensure the next
                // queued event is processed without waiting for the fallback poll.
                if let Ok(context) = self.repaint_context.lock() {
                    if let Some(ctx) = context.as_ref() {
                        ctx.request_repaint();
                    }
                }
                Some(event)
            })
    }

    pub fn set_speed(&self, speed: f64, preserve_pitch: bool) {
        let clamped = speed.clamp(0.5, 2.0);
        let pitch_cmd = serde_json::json!({
            "command": ["set_property", "audio-pitch-correction", preserve_pitch]
        })
        .to_string();
        let speed_cmd = serde_json::json!({
            "command": ["set_property", "speed", clamped]
        })
        .to_string();
        let _ = self.cmd_tx.send(pitch_cmd);
        let _ = self.cmd_tx.send(speed_cmd);
    }

    pub fn toggle_pause(&self) {
        let is_playing = self.info.lock().map(|l| l.is_playing).unwrap_or(false);
        self.set_paused(is_playing);
    }

    pub fn set_paused(&self, paused: bool) {
        let cmd = serde_json::json!({
            "command": ["set_property", "pause", paused]
        });
        let _ = self.cmd_tx.send(cmd.to_string());
        if let Ok(mut info) = self.info.lock() {
            info.is_playing = !paused;
        }
    }

    pub fn seek(&self, seconds: f64) {
        let cmd = serde_json::json!({
            "command": ["seek", seconds, "absolute"]
        })
        .to_string();
        let _ = self.cmd_tx.send(cmd);
        if let Ok(mut l) = self.info.lock() {
            l.position_secs = seconds;
        }
    }

    pub fn poll_audio_pulse(&self) -> f32 {
        let _ = self.cmd_tx.send(
            r#"{"command":["get_property","af-metadata/ambient"],"request_id":900}"#.to_string(),
        );
        self.audio_pulse
            .lock()
            .map(|pulse| pulse.0 * (-pulse.1.elapsed().as_secs_f32() * 5.0).exp())
            .unwrap_or_default()
    }

    fn send_volume(&self, base: f64, gain: f64) {
        let cmd = serde_json::json!({"command": ["set_property", "volume", base * gain]});
        let _ = self.cmd_tx.send(cmd.to_string());
    }

    pub fn set_fade_gain(&self, fade: f64) {
        if let Ok(mut gain) = self.gain.lock() {
            let fade = fade.clamp(0.0, 1.0);
            if (gain.1 - fade).abs() >= 0.002 || (fade == 1.0 && gain.1 != 1.0) {
                gain.1 = fade;
                self.send_volume(gain.0, gain.1);
            }
        }
    }

    pub fn set_volume(&self, volume: f64) {
        if let Ok(mut gain) = self.gain.lock() {
            gain.0 = volume.clamp(0.0, 100.0);
            self.send_volume(gain.0, gain.1);
        }
        if let Ok(mut info) = self.info.lock() {
            info.volume = volume;
        }
    }
}

impl Drop for AudioPlayer {
    fn drop(&mut self) {
        let _ = self.process.kill();
        let _ = self.process.wait();
        #[cfg(unix)]
        let _ = std::fs::remove_file(&self.sock_path);
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    #[ignore = "requires mpv and permission to use local IPC"]
    fn mpv_reports_errors_and_end_of_file_for_the_current_load() {
        fn wait_for_event(player: &AudioPlayer) -> PlaybackEvent {
            let deadline = Instant::now() + Duration::from_secs(6);
            loop {
                if let Some(event) = player.playback_event() {
                    if !matches!(event, PlaybackEvent::Loaded) {
                        return event;
                    }
                }
                assert!(Instant::now() < deadline, "no mpv playback event");
                thread::sleep(Duration::from_millis(20));
            }
        }

        let files = tempfile::tempdir().unwrap();
        let mut wav = Vec::new();
        let silence = [0; 16_000];
        wav.extend(b"RIFF");
        wav.extend((36 + silence.len() as u32).to_le_bytes());
        wav.extend(b"WAVEfmt ");
        wav.extend(16_u32.to_le_bytes());
        wav.extend(1_u16.to_le_bytes());
        wav.extend(1_u16.to_le_bytes());
        wav.extend(8_000_u32.to_le_bytes());
        wav.extend(16_000_u32.to_le_bytes());
        wav.extend(2_u16.to_le_bytes());
        wav.extend(16_u16.to_le_bytes());
        wav.extend(b"data");
        wav.extend((silence.len() as u32).to_le_bytes());
        wav.extend(silence);
        let audio = files.path().join("silence.wav");
        std::fs::write(&audio, wav).unwrap();

        let player = AudioPlayer::with_volume(0.0).unwrap();
        thread::sleep(Duration::from_millis(150));
        assert!(!player.info.lock().unwrap().is_playing);
        let missing = files.path().join("missing.wav");
        player.play_url(missing.to_str().unwrap(), 1.0);
        assert!(matches!(wait_for_event(&player), PlaybackEvent::Failed(_)));
        player.play_url(missing.to_str().unwrap(), 1.0);
        player.play_url(audio.to_str().unwrap(), 1.0);
        assert!(matches!(wait_for_event(&player), PlaybackEvent::Ended));
    }
}
