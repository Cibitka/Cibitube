//! Local terminal transport. No HTTP listener, lyrics files or polling in the GUI.
use crate::{
    lyric_snapshot::{LyricsSnapshot, Playback},
    models::{Lyrics, PlaybackInfo, Track},
    terminal_lyrics::Control,
};
use std::{
    io,
    sync::{mpsc, Arc, Mutex},
    time::Duration,
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::windows::named_pipe::{ClientOptions, NamedPipeServer, ServerOptions},
};

#[cfg(test)]
const PIPE: &str = r"\\.\pipe\Cibitube.Lyrics.test";
#[cfg(not(test))]
const PIPE: &str = r"\\.\pipe\Cibitube.Lyrics.v1";
#[derive(Default)]
struct State {
    owner: Option<String>,
    lyrics: Option<Lyrics>,
    revision: u64,
    track: Option<Track>,
    playing: bool,
    position: f64,
    duration: f64,
    offset: i64,
}

pub(crate) struct MediaControls {
    state: Arc<Mutex<State>>,
    commands: mpsc::Receiver<Control>,
    server: tokio::task::JoinHandle<()>,
}
impl Drop for MediaControls {
    fn drop(&mut self) {
        self.server.abort();
    }
}

impl MediaControls {
    pub fn new(ctx: &eframe::egui::Context) -> Self {
        let state = Arc::new(Mutex::new(State::default()));
        let (tx, commands) = mpsc::channel();
        let data = state.clone();
        let ctx = ctx.clone();
        let server = tokio::spawn(async move {
            let mut options = ServerOptions::new();
            options
                .reject_remote_clients(true)
                .first_pipe_instance(true);
            let Ok(mut pipe) = options.create(PIPE) else {
                return;
            };
            // Keep a listener alive while the previous client reads its reply.
            // Reconnecting a disconnected Tokio pipe can leave pending overlapped
            // reads from the previous session on the same handle.
            options.first_pipe_instance(false);
            while pipe.connect().await.is_ok() {
                let Ok(next) = options.create(PIPE) else {
                    break;
                };
                let _ = tokio::time::timeout(
                    Duration::from_secs(2),
                    serve(&mut pipe, &data, &tx, &ctx),
                )
                .await;
                pipe = next;
            }
        });
        Self {
            state,
            commands,
            server,
        }
    }
    pub fn set_lyrics(&self, id: Option<&str>, lyrics: Option<&Lyrics>) {
        let mut s = self.state.lock().unwrap();
        s.owner = id.map(str::to_owned);
        s.lyrics = lyrics.cloned();
        s.revision = s.revision.wrapping_add(1);
    }
    pub fn command(&self) -> Option<Control> {
        self.commands.try_recv().ok()
    }
    pub fn sync(
        &self,
        track: Option<&Track>,
        info: &PlaybackInfo,
        loaded: bool,
        _navigation: (bool, bool),
        _speed: f64,
        offset: i64,
    ) {
        let mut s = self.state.lock().unwrap();
        if s.track.as_ref() != track {
            s.track = track.cloned();
        }
        s.playing = loaded && info.is_playing;
        s.position = info.position_secs;
        s.duration = info.duration_secs;
        s.offset = offset;
    }
}

async fn serve(
    pipe: &mut NamedPipeServer,
    state: &Mutex<State>,
    tx: &mpsc::Sender<Control>,
    ctx: &eframe::egui::Context,
) -> io::Result<()> {
    let code = pipe.read_u8().await?;
    let data = if code == 0 {
        let revision = pipe.read_u64().await?;
        let mut id = vec![0; pipe.read_u16().await? as usize];
        pipe.read_exact(&mut id).await?;
        let snapshot = {
            let s = state.lock().unwrap();
            Playback {
                track: s.track.as_ref(),
                playing: s.playing,
                position_secs: s.position,
                duration_secs: s.duration,
                offset: s.offset,
            }
            .snapshot(
                s.owner.as_deref(),
                s.lyrics.as_ref(),
                s.revision,
                &String::from_utf8_lossy(&id),
                revision,
            )
        };
        serde_json::to_vec(&snapshot)?
    } else {
        let command = match code {
            1 => Control::Previous,
            2 => Control::Next,
            3 => Control::Toggle,
            _ => return Ok(()),
        };
        let _ = tx.send(command);
        ctx.request_repaint();
        vec![]
    };
    pipe.write_u32(data.len() as u32).await?;
    pipe.write_all(&data).await?;
    // DisconnectNamedPipe discards unread bytes. Wait for the reader's acknowledgement.
    pipe.read_u8().await?;
    Ok(())
}

async fn request(code: u8, id: &str, revision: u64) -> io::Result<Vec<u8>> {
    let mut pipe = loop {
        match ClientOptions::new().open(PIPE) {
            Ok(p) => break p,
            Err(e) if e.raw_os_error() == Some(231) => {
                tokio::time::sleep(Duration::from_millis(12)).await
            }
            Err(e) => return Err(e),
        }
    };
    pipe.write_u8(code).await?;
    if code == 0 {
        pipe.write_u64(revision).await?;
        pipe.write_u16(
            id.len()
                .try_into()
                .map_err(|_| io::ErrorKind::InvalidInput)?,
        )
        .await?;
        pipe.write_all(id.as_bytes()).await?;
    }
    let size = pipe.read_u32().await?;
    if size > 8 * 1024 * 1024 {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut data = vec![0; size as usize];
    pipe.read_exact(&mut data).await?;
    pipe.write_u8(1).await?;
    Ok(data)
}

pub(crate) async fn read_snapshot(id: &str, revision: u64) -> Result<LyricsSnapshot, String> {
    let data = request(0, id, revision).await.map_err(|_| {
        crate::i18n::text("Ожидание Cibitube. Откройте плеер и включите трек.").to_owned()
    })?;
    serde_json::from_slice(&data).map_err(|e| e.to_string())
}
pub(crate) async fn send_control(command: Control) -> io::Result<()> {
    let code = match command {
        Control::Previous => 1,
        Control::Next => 2,
        Control::Toggle => 3,
    };
    tokio::time::timeout(Duration::from_secs(1), request(code, "", 0)).await??;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn windows_terminal_roundtrip() {
        let player = MediaControls::new(&eframe::egui::Context::default());
        let track = Track {
            id: "local-test".into(),
            title: "Local test".into(),
            artist: "Test".into(),
            duration_text: String::new(),
            thumbnail_url: None,
        };
        let lyrics = Lyrics {
            plain: "Первая строка\nSecond line".into(),
            ..Default::default()
        };
        player.set_lyrics(Some(&track.id), Some(&lyrics));
        player.sync(
            Some(&track),
            &PlaybackInfo {
                position_secs: 8.0,
                duration_secs: 20.0,
                is_playing: true,
                volume: 50.0,
            },
            true,
            (true, true),
            1.0,
            0,
        );
        tokio::task::yield_now().await;
        let snap = read_snapshot("", u64::MAX).await.unwrap();
        assert_eq!(snap.position_secs, 8.0);
        assert_eq!(snap.lines.unwrap(), vec!["Первая строка", "Second line"]);
        let same = read_snapshot(&track.id, snap.revision).await.unwrap();
        assert!(same.lines.is_none());
        for command in [Control::Next, Control::Previous, Control::Toggle] {
            send_control(command).await.unwrap();
            assert_eq!(player.command(), Some(command));
        }
    }
}
