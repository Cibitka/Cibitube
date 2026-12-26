<p align="center">
  <img src="assets/banner.jpg" alt="Cibitube Banner" width="100%">
</p>

<p align="center">
  <a href="https://www.rust-lang.org/">
    <img src="https://img.shields.io/badge/Language-Rust_2021-orange.svg?style=for-the-badge&logo=rust" alt="Rust">
  </a>
  <a href="https://github.com/emilk/egui">
    <img src="https://img.shields.io/badge/GUI-egui_%2F_eframe_0.30-10b981.svg?style=for-the-badge" alt="egui">
  </a>
  <a href="https://mpv.io/">
    <img src="https://img.shields.io/badge/Backend-MPV_%2B_yt--dlp-e11d48.svg?style=for-the-badge" alt="MPV">
  </a>
  <a href="https://github.com/Cibitka/Cibitube/releases">
    <img src="https://img.shields.io/badge/Platform-Linux-3b82f6.svg?style=for-the-badge&logo=linux" alt="Platforms">
  </a>
  <a href="https://github.com/Cibitka/Cibitube/releases/latest">
    <img src="https://img.shields.io/github/v/release/Cibitka/Cibitube?style=for-the-badge&color=8b5cf6&label=Download%20Release" alt="Release">
  </a>
  <a href="https://boosty.to/zch_cibitka/donate">
    <img src="https://img.shields.io/badge/Boosty-Donate-f15f2c.svg?style=for-the-badge&logo=boosty" alt="Boosty Donate">
  </a>
  <a href="LICENSE">
    <img src="https://img.shields.io/badge/License-MIT-gray.svg?style=for-the-badge" alt="License">
  </a>
</p>

<p align="center">
  <b>English</b> &nbsp;•&nbsp; <a href="README.ru.md"><b>🇷🇺 Документация на русском языке (README.ru.md)</b></a> &nbsp;•&nbsp; <a href="docs/GOOGLE_DRIVE_SYNC_SETUP.md"><b>☁️ Google Drive Sync Guide</b></a> &nbsp;•&nbsp; <a href="https://github.com/Cibitka/Cibitube/releases/latest"><b>📥 Releases</b></a>
</p>

---

# Cibitube — Native YouTube Music Desktop Client

**Cibitube** is an ultra-fast, lightweight native YouTube Music client written in pure **Rust + egui + MPV + yt-dlp**. It starts instantly and consumes ~30 MB of RAM compared to 500+ MB Electron-based alternatives.


### ✨ Key Features
- ⚡ **Lightweight & Fast**: Rust 2021 + egui/eframe 0.30 desktop UI with direct MPV IPC control.
- 🔄 **Desktop Playback Sync**: Free, serverless playback synchronization via `cibitube_sync_state.json` stored in your personal Google Drive.
- 🖼️ **Smart Audio Downloader**: Downloads audio with options for standalone `.jpg` covers, metadata tagging, and synchronized `.lrc` karaoke lyrics from LRCLIB.
- 🌐 **Bilingual Interface**: Seamless switching between English and Russian in Settings.
- ⏱️ **Audio Controls**: Sleep Timer (15/30/45/60 min), variable Playback Speed & Pitch (0.5x–2.0x), and volume control.
- 🛡️ **Security Hardened**: File permissions `0600` on credentials and settings from creation, atomic file saving with automatic `.bak` backups on corrupted files, and isolated runtime IPC sockets.

---

### Screenshots

![Expanded player with cover-based ambient lighting](docs/media/now-playing.png)

<p align="center">
  <img src="docs/media/favorites.png" alt="Favorites and mini-player" width="48%">
  <img src="docs/media/my-wave.png" alt="My Wave recommendations" width="48%">
</p>

The screens use sample tracks and cover art.

---

### Windows x64 preview

[Update report (Russian)](CHANGELOG.md) · [Windows builds on GitHub Actions](https://github.com/Cibitka/Cibitube/actions/workflows/windows.yml)

1. Sign in to GitHub and open a successful **Windows GUI** run. Download `cibitube-windows-x86_64` under **Artifacts** and extract the ZIP.
2. Install `mpv.exe` for playback. For online playback and downloads install `yt-dlp.exe`, Node.js, `ffmpeg.exe` and `ffprobe.exe`. Add their directories to `PATH`. These tools are separate from the ZIP.
3. Double-click `cibitube.exe`. Use the lyrics button in the expanded player to see lyrics.

This build is **GUI only**. It has no console window or command-line modes, including `--lyrics`, `--text`, `--animation`, color flags, `--help` and `--version`. The terminal examples below apply to Linux only.

### 📦 System Requirements & Dependencies

To run Cibitube Desktop, ensure the following runtime dependencies are installed:
- `mpv` (compiled with IPC support)
- `yt-dlp`
- `ffmpeg` (*required for audio extraction, metadata embedding, and cover art processing*)

#### Ubuntu / Debian:
```bash
sudo apt update
sudo apt install mpv yt-dlp ffmpeg libasound2-dev libssl-dev pkg-config
```

#### Arch Linux:
```bash
sudo pacman -S mpv yt-dlp ffmpeg alsa-lib openssl
```

#### Fedora:
```bash
sudo dnf install mpv yt-dlp ffmpeg alsa-lib-devel openssl-devel
```

---

### 🔨 Building from Source

```bash
git clone https://github.com/Cibitka/Cibitube.git
cd Cibitube
cargo build --release --locked
```

The resulting binary will be located at `target/release/cibitube`.
To install it to your user bin directory:
```bash
install -Dm755 target/release/cibitube ~/.local/bin/cibitube
```

### ⚙️ Configuration

Settings and authentication tokens are saved in:
- Linux: `~/.local/share/cibitube/settings.json`

File permissions are enforced to `0600` upon creation. If a corrupted `settings.json` is encountered, Cibitube creates a timestamped backup (`settings.json.bak-<timestamp>`) before re-initializing defaults so your data is never lost.

---

### ☁️ Cross-Device Playback Sync

Cibitube keeps track position and queue state synchronized between your computers using a folder synced with your personal Google Drive (`Cibitube-Sync/cibitube_sync_state.json`).

For full setup instructions, see [docs/GOOGLE_DRIVE_SYNC_SETUP.md](docs/GOOGLE_DRIVE_SYNC_SETUP.md).

---

### ☕ Support the Author

Cibitube is free and open-source. If you enjoy using Cibitube and want to support its ongoing development:
- **Boosty (Bank cards & MIR)**: [https://boosty.to/zch_cibitka/donate](https://boosty.to/zch_cibitka/donate)
- **USDT (TON Network) / TON**: `UQDTl3ZXiUqMwQG-pWw3W2OvphGb9jRUGv6Wmsn1ZBOHV8NO`

---

### 📄 License

The desktop client is distributed under the [MIT License](LICENSE).


### Lyrics in the terminal (Linux)

![Large terminal lyrics using a sample track](docs/media/terminal-lyrics.png)

Start Cibitube and play a track, then open another terminal:

```sh
cibitube --lyrics
```

This shows the current lyrics line by line, highlighting the active line in green.
For large, centered block lettering with animated transitions:

```sh
cibitube --lyrics --animation
cibitube --lyrics --animation ascii
```

- `--animation ascii` draws large letters using a richer character palette (`@`, `#`, `%`, `*`, `+`, `/`, `\`, `|` and more), selected by ink density and stroke direction. Without a mode, solid blocks remain the default.
- `cibitube --help` lists commands, modes, colors, and keyboard controls.
- `--color cyan` sets the lyrics and progress bar color. Choose `mint`, `green`, `cyan`, `blue`, `purple`, `pink`, `red`, `orange`, `yellow`, `white`, or a custom color: `--color "#ff8800"`. Use `--no-color` to disable colors.
- A progress bar below the track time follows playback, pause, and seeking. Example: `cibitube --lyrics --animation ascii --color cyan`.
- `cibitube --text` is an alias for `--lyrics`; it also accepts `--animation`.
- Both views follow the running player: track changes, pause, seeking, and global / per-track lyric offsets. They do not start a second audio player.
- The animated view shows the current timed **line**. Long lines wrap and resize with the terminal. Cyrillic and Latin text are supported.
- Lyrics without timestamps are marked **Unsynced** and use the regular text view; animation cannot create missing timing data.
- **Ctrl+→ / Ctrl+←**: next / previous track; **Ctrl+Space**: play / pause, in both views. The terminal must pass these keys to the application.
- The animated view also shows elapsed / total time. Block lettering wraps to fit the window; windows too small for animation show the regular lyric list.
- **Ctrl+C** closes the terminal view and restores the cursor. Music keeps playing.
- To save the current lyrics as plain text once: `cibitube --lyrics > lyrics.txt`. Redirected output has no animation or terminal control codes.
- `cibitube --help` lists the commands; `cibitube --version` prints the build version.

These commands currently work on **Linux** and connect to Cibitube in the same desktop session. Restart the player after installing a build with this feature. The commands are not included in the v0.2.10 release or the AUR recipe targeting that release.

### System tray and sign-in recovery (Linux)

On desktops with a system tray, closing the window hides Cibitube while playback
continues. Click the icon to restore the window, or use its menu for playback
controls and Quit. Without a tray, the window closes normally.

Startup checks the saved account and automatically tries the Firefox session if
the session is missing or needs refreshing. Network errors preserve the cached
account name. If Firefox is signed out too, sign in to YouTube Music there first.
