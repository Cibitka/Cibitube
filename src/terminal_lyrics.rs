use crate::lyric_snapshot::LyricsSnapshot;
use std::io::{self, IsTerminal, Write};
#[cfg(unix)]
use std::os::fd::AsRawFd;
use std::time::Duration;
use unicode_width::UnicodeWidthChar;
#[cfg(windows)]
#[path = "windows_console.rs"]
mod console;
#[cfg(windows)]
use crate::media_controls::{read_snapshot, send_control};
#[cfg(windows)]
use console::{terminal_size, TerminalScreen};

#[cfg(unix)]
const PATH: &str = "/org/mpris/MediaPlayer2";
#[cfg(unix)]
const INTERFACE: &str = "io.github.Cibitka.Cibitube.Lyrics1";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Control {
    Next,
    Previous,
    Toggle,
}

#[cfg(unix)]
struct TerminalScreen {
    saved: Option<libc::termios>,
    input: Vec<u8>,
}

#[cfg(unix)]
impl TerminalScreen {
    fn enter() -> Result<Self, String> {
        let mut screen = Self {
            saved: None,
            input: Vec::new(),
        };
        if io::stdin().is_terminal() {
            let mut saved = std::mem::MaybeUninit::<libc::termios>::uninit();
            // tcgetattr initializes the termios structure on success.
            if unsafe { libc::tcgetattr(libc::STDIN_FILENO, saved.as_mut_ptr()) } != 0 {
                return Err(io::Error::last_os_error().to_string());
            }
            let saved = unsafe { saved.assume_init() };
            let mut raw = saved;
            raw.c_lflag &= !(libc::ICANON | libc::ECHO);
            raw.c_iflag &= !libc::IXON;
            raw.c_cc[libc::VMIN] = 0;
            raw.c_cc[libc::VTIME] = 0;
            // Noncanonical polling leaves ISIG enabled, so Ctrl+C still works.
            if unsafe { libc::tcsetattr(libc::STDIN_FILENO, libc::TCSANOW, &raw) } != 0 {
                return Err(io::Error::last_os_error().to_string());
            }
            screen.saved = Some(saved);
        }
        print!("\x1b[?1049h\x1b[?25l");
        io::stdout().flush().map_err(|error| error.to_string())?;
        Ok(screen)
    }

    fn controls(&mut self) -> Vec<Control> {
        if self.saved.is_none() {
            return Vec::new();
        }
        let mut bytes = [0u8; 128];
        // VMIN=VTIME=0 makes this read return immediately when no key is waiting.
        let read =
            unsafe { libc::read(libc::STDIN_FILENO, bytes.as_mut_ptr().cast(), bytes.len()) };
        if read > 0 {
            self.input.extend_from_slice(&bytes[..read as usize]);
        }
        let (commands, consumed) = decode_controls(&self.input);
        self.input.drain(..consumed);
        if self.input.len() > 128 {
            self.input.clear();
        }
        commands
    }
}

#[cfg(unix)]
impl Drop for TerminalScreen {
    fn drop(&mut self) {
        if let Some(saved) = &self.saved {
            // Restore the original terminal settings on Ctrl+C and normal errors.
            unsafe {
                libc::tcsetattr(libc::STDIN_FILENO, libc::TCSANOW, saved);
            }
        }
        let _ = write!(io::stdout(), "\x1b[0m\x1b[?25h\x1b[?1049l");
        let _ = io::stdout().flush();
    }
}

#[cfg(any(unix, test))]
fn decode_controls(bytes: &[u8]) -> (Vec<Control>, usize) {
    let mut commands = Vec::new();
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == 0 {
            commands.push(Control::Toggle);
            index += 1;
            continue;
        }
        if bytes[index] == 27 {
            if bytes.get(index + 1).is_none() {
                break;
            }
            if bytes[index + 1] == b'[' {
                let Some(end) = bytes[index + 2..]
                    .iter()
                    .position(|b| (b'@'..=b'~').contains(b))
                    .map(|end| index + 2 + end)
                else {
                    break;
                };
                let command = match &bytes[index..=end] {
                    b"\x1b[1;5C" => Some(Control::Next),
                    b"\x1b[1;5D" => Some(Control::Previous),
                    b"\x1b[32;5u" => Some(Control::Toggle),
                    _ => None,
                };
                if let Some(command) = command {
                    commands.push(command);
                }
                index = end + 1;
                continue;
            }
        }
        index += 1;
    }
    (commands, index)
}

#[cfg(unix)]
async fn send_control(
    connection: &zbus::Connection,
    name: &str,
    command: Control,
) -> Result<(), String> {
    let proxy = zbus::Proxy::new(connection, name, PATH, "org.mpris.MediaPlayer2.Player")
        .await
        .map_err(|error| error.to_string())?;
    let method = match command {
        Control::Next => "Next",
        Control::Previous => "Previous",
        Control::Toggle => "PlayPause",
    };
    let call = async {
        let _: () = proxy.call(method, &()).await?;
        Ok::<_, zbus::Error>(())
    };
    tokio::time::timeout(Duration::from_secs(1), call)
        .await
        .map_err(|error| error.to_string())?
        .map_err(|error| error.to_string())
}

pub(super) fn playback_status(snapshot: &LyricsSnapshot) -> String {
    format!(
        "{} / {}  {}",
        clock(snapshot.position_secs),
        clock(snapshot.duration_secs),
        crate::i18n::text(if snapshot.playing {
            "Воспроизведение"
        } else {
            "Пауза"
        })
    )
}

pub(super) fn progress_bar(snapshot: &LyricsSnapshot, width: usize) -> String {
    if width < 3 {
        return String::new();
    }
    let length = width.saturating_sub(2);
    let fraction = if snapshot.duration_secs.is_finite()
        && snapshot.duration_secs > 0.0
        && snapshot.position_secs.is_finite()
    {
        (snapshot.position_secs / snapshot.duration_secs).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let filled = (fraction * length as f64).floor() as usize;
    format!("[{}{}]", "=".repeat(filled), "-".repeat(length - filled))
}

pub(super) fn controls_hint() -> &'static str {
    crate::i18n::text("Ctrl+←/→: треки · Ctrl+Space: пауза · Ctrl+C: выход")
}

pub(super) fn clean_line(text: &str, width: usize) -> String {
    let mut used = 0;
    text.chars()
        .filter(|character| !character.is_control())
        .take_while(|character| {
            used += character.width().unwrap_or(0);
            used <= width
        })
        .collect()
}

#[cfg(unix)]
fn terminal_size() -> (usize, usize) {
    let mut size = libc::winsize {
        ws_row: 0,
        ws_col: 0,
        ws_xpixel: 0,
        ws_ypixel: 0,
    };
    // ioctl writes a winsize into the supplied, initialized structure.
    let result = unsafe { libc::ioctl(io::stdout().as_raw_fd(), libc::TIOCGWINSZ, &mut size) };
    if result == 0 && size.ws_col > 0 && size.ws_row > 0 {
        (usize::from(size.ws_col), usize::from(size.ws_row))
    } else {
        (80, 24)
    }
}

fn clock(seconds: f64) -> String {
    let seconds = seconds.max(0.0) as u64;
    format!("{:02}:{:02}", seconds / 60, seconds % 60)
}

fn render(
    snapshot: Option<&LyricsSnapshot>,
    lines: &[String],
    width: usize,
    height: usize,
) -> String {
    let width = width.saturating_sub(2);
    let mut rows = vec!["\x1b[1;32mCibitube\x1b[0m".to_owned(), String::new()];
    if let Some(snapshot) = snapshot.filter(|snapshot| !snapshot.track_id.is_empty()) {
        rows.push(clean_line(
            &format!("{} — {}", snapshot.title, snapshot.artist),
            width,
        ));
        rows.push(clean_line(&playback_status(snapshot), width));
        rows.push(format!(
            "\x1b[1;32m{}\x1b[0m",
            progress_bar(snapshot, width)
        ));
        rows.push(String::new());
        if !snapshot.available {
            rows.push(clean_line(
                crate::i18n::text("Текст песни загружается или недоступен"),
                width,
            ));
        } else {
            if !snapshot.synced {
                rows.push(crate::i18n::text("Без синхронизации").into());
            }
            let count = height.saturating_sub(10).max(1);
            let start = snapshot
                .active
                .map_or(0, |active| active.saturating_sub(count / 2));
            for (index, line) in lines.iter().enumerate().skip(start).take(count) {
                let line = clean_line(line, width.saturating_sub(2));
                rows.push(if snapshot.active == Some(index) {
                    format!("\x1b[1;32m> {line}\x1b[0m")
                } else {
                    format!("\x1b[90m  {line}\x1b[0m")
                });
            }
        }
    } else {
        rows.push(clean_line(
            crate::i18n::text("Ожидание Cibitube. Откройте плеер и включите трек."),
            width,
        ));
    }
    rows.push(String::new());
    rows.push(clean_line(controls_hint(), width));
    let mut output = String::from("\x1b[H");
    for row in rows.into_iter().take(height.saturating_sub(1)) {
        output.push_str(&row);
        output.push_str("\x1b[K\r\n");
    }
    output.push_str("\x1b[J");
    output
}

#[cfg(unix)]
async fn read_snapshot(
    connection: &zbus::Connection,
    selected: Option<&str>,
    known_track: &str,
    revision: u64,
) -> Result<(String, LyricsSnapshot), String> {
    let bus = zbus::fdo::DBusProxy::new(connection)
        .await
        .map_err(|error| error.to_string())?;
    let names = bus.list_names().await.map_err(|error| error.to_string())?;
    let mut names: Vec<_> = names
        .into_iter()
        .filter(|name| {
            name.as_str()
                .starts_with("org.mpris.MediaPlayer2.cibitube.")
        })
        .map(|name| name.to_string())
        .collect();
    names.sort_by_key(|name| selected != Some(name.as_str()));
    let mut paused = None;
    for name in names {
        let proxy = zbus::Proxy::new(connection, name.as_str(), PATH, INTERFACE)
            .await
            .map_err(|error| error.to_string())?;
        let (known, version) = if selected == Some(name.as_str()) {
            (known_track, revision)
        } else {
            ("", u64::MAX)
        };
        let reply: Result<String, _> = proxy.call("Snapshot", &(known, version)).await;
        if let Ok(reply) = reply {
            if let Ok(snapshot) = serde_json::from_str::<LyricsSnapshot>(&reply) {
                if snapshot.playing {
                    return Ok((name, snapshot));
                }
                if paused.is_none() {
                    paused = Some((name, snapshot));
                }
            }
        }
    }
    paused.ok_or_else(|| {
        crate::i18n::text("Ожидание Cibitube. Откройте плеер и включите трек.").into()
    })
}

pub(crate) async fn run(options: crate::terminal_animation::Options) -> Result<(), String> {
    let locale = std::env::var("LC_ALL")
        .or_else(|_| std::env::var("LANG"))
        .unwrap_or_default();
    crate::i18n::set_language(if locale.starts_with("ru") { "ru" } else { "en" });
    let interactive = io::stdout().is_terminal();
    let mut screen = if interactive {
        Some(TerminalScreen::enter()?)
    } else {
        None
    };
    let stop = tokio::signal::ctrl_c();
    tokio::pin!(stop);
    #[cfg(unix)]
    let mut connection = None;
    #[cfg(unix)]
    let mut selected = None;
    let mut known_track = String::new();
    let mut revision = u64::MAX;
    let mut lines = Vec::new();
    let mut previous = String::new();
    let mut animation = options
        .style
        .map(crate::terminal_animation::Animation::with_style);
    loop {
        #[cfg(windows)]
        let read = read_snapshot(&known_track, revision);
        #[cfg(unix)]
        let read = async {
            if connection.is_none() {
                connection = Some(
                    zbus::Connection::session()
                        .await
                        .map_err(|error| error.to_string())?,
                );
            }
            let (name, snapshot) = read_snapshot(
                connection.as_ref().unwrap(),
                selected.as_deref(),
                &known_track,
                revision,
            )
            .await?;
            selected = Some(name);
            Ok(snapshot)
        };
        let result = tokio::select! {
            _ = &mut stop, if interactive => return Ok(()),
            result = tokio::time::timeout(Duration::from_secs(2), read) => result
                .map_err(|_| "Cibitube did not respond".to_owned()).and_then(|result| result),
        };
        let snapshot = match result {
            Ok(mut snapshot) => {
                crate::i18n::set_language(if snapshot.english { "en" } else { "ru" });
                known_track.clone_from(&snapshot.track_id);
                revision = snapshot.revision;
                if let Some(updated) = snapshot.lines.take() {
                    lines = updated;
                }
                Some(snapshot)
            }
            Err(error) => {
                if !interactive {
                    return Err(error);
                }
                #[cfg(unix)]
                {
                    selected = None;
                    connection = None;
                }
                known_track.clear();
                revision = u64::MAX;
                lines.clear();
                None
            }
        };
        if !interactive {
            let snapshot = snapshot.unwrap();
            if snapshot.track_id.is_empty() {
                println!(
                    "{}",
                    crate::i18n::text("Ожидание Cibitube. Откройте плеер и включите трек.")
                );
                return Ok(());
            }
            println!(
                "{} — {}\n",
                clean_line(&snapshot.title, usize::MAX),
                clean_line(&snapshot.artist, usize::MAX)
            );
            if !snapshot.available {
                println!(
                    "{}",
                    crate::i18n::text("Текст песни загружается или недоступен")
                );
            }
            for line in lines {
                println!("{}", clean_line(&line, usize::MAX));
            }
            return Ok(());
        }
        let next_poll = tokio::time::Instant::now() + Duration::from_millis(250);
        loop {
            let commands = screen
                .as_mut()
                .map_or_else(Vec::new, TerminalScreen::controls);
            let mut controlled = false;
            for command in commands {
                #[cfg(windows)]
                if snapshot.is_some() {
                    controlled |= send_control(command).await.is_ok();
                }
                #[cfg(unix)]
                if let (Some(connection), Some(name)) = (connection.as_ref(), selected.as_deref()) {
                    controlled |= send_control(connection, name, command).await.is_ok();
                }
            }
            if controlled {
                break;
            }
            let (width, height) = terminal_size();
            let output = animation
                .as_mut()
                .and_then(|animation| {
                    snapshot
                        .as_ref()
                        .and_then(|snapshot| animation.render(snapshot, &lines, width, height))
                })
                .unwrap_or_else(|| render(snapshot.as_ref(), &lines, width, height));
            let output = options.colorize(output);
            if output != previous {
                #[cfg(windows)]
                screen
                    .as_ref()
                    .unwrap()
                    .draw(&output)
                    .map_err(|e| e.to_string())?;
                #[cfg(unix)]
                {
                    io::stdout()
                        .write_all(output.as_bytes())
                        .map_err(|error| error.to_string())?;
                    io::stdout().flush().map_err(|error| error.to_string())?;
                }
                previous = output;
            }
            let frame = if animation
                .as_ref()
                .is_some_and(|animation| animation.is_transitioning())
            {
                Duration::from_millis(33)
            } else {
                Duration::from_millis(50)
            };
            tokio::select! {
                _ = &mut stop => return Ok(()),
                _ = tokio::time::sleep_until(next_poll.min(tokio::time::Instant::now() + frame)) => {}
            }
            if tokio::time::Instant::now() >= next_poll {
                break;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn progress_bar_handles_seek_end_unknown_duration_and_small_width() {
        let mut snapshot = LyricsSnapshot {
            position_secs: 50.0,
            duration_secs: 100.0,
            ..Default::default()
        };
        assert_eq!(progress_bar(&snapshot, 12), "[=====-----]");
        snapshot.position_secs = 200.0;
        assert_eq!(progress_bar(&snapshot, 12), "[==========]");
        snapshot.duration_secs = 0.0;
        assert_eq!(progress_bar(&snapshot, 12), "[----------]");
        assert_eq!(progress_bar(&snapshot, 2), "");
    }

    #[test]
    fn control_keys_decode_without_enter_and_keep_partial_sequences() {
        assert_eq!(
            decode_controls(b"\x1b[1;5C\0\x1b[1;5D").0,
            vec![Control::Next, Control::Toggle, Control::Previous]
        );
        assert_eq!(decode_controls(b"\x1b[1;5"), (vec![], 0));
        assert_eq!(decode_controls(b"\x1b[C ").0, vec![]);
        assert_eq!(decode_controls(b"\x1b[32;5u").0, vec![Control::Toggle]);
    }

    #[test]
    fn terminal_text_cannot_inject_control_sequences_and_respects_wide_characters() {
        assert_eq!(clean_line("歌詞abc", 5), "歌詞a");
        assert!(!clean_line("title\x1b[31m\r", 100).contains('\x1b'));
    }

    #[test]
    fn terminal_highlights_the_active_line_and_keeps_track_metadata() {
        let snapshot = LyricsSnapshot {
            track_id: "fixture".into(),
            title: "Song".into(),
            available: true,
            synced: true,
            active: Some(1),
            ..Default::default()
        };
        let output = render(
            Some(&snapshot),
            &["First".into(), "Second".into(), "Third".into()],
            80,
            24,
        );
        assert!(output.contains("Song"));
        assert!(output.contains("\x1b[1;32m> Second"));
        assert!(output.contains("  First"));
    }
}
