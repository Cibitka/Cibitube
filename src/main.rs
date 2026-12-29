#![cfg_attr(windows, windows_subsystem = "windows")]

mod app;
mod browser_auth;
mod cover_loader;
mod discord;
mod donate;
mod downloader;
mod editions;
mod google_oauth;
mod http;
mod i18n;
mod innertube;
mod library;
mod local_media;
#[cfg(any(windows, target_os = "linux"))]
mod lyric_snapshot;
mod lyrics;
mod lyrics_loader;
#[cfg(target_os = "linux")]
mod media_controls;
#[cfg(windows)]
#[path = "windows_media.rs"]
mod media_controls;
mod models;
mod motion;
mod pet;
mod player;
mod settings;
mod sync;
#[cfg(any(windows, target_os = "linux"))]
mod terminal_animation;
#[cfg(any(windows, target_os = "linux"))]
mod terminal_lyrics;
mod theme;
#[cfg(target_os = "linux")]
mod tray;
mod ui;
mod ui_appearance;
mod ui_lyrics;
mod ui_settings;
mod ui_wave;
mod updater;
#[cfg(windows)]
mod windows_startup;

use app::MetrolistApp;
use eframe::egui::Vec2;
use std::sync::Arc;

fn load_app_icon() -> Option<Arc<eframe::egui::IconData>> {
    let bytes = include_bytes!("../assets/icon.png");
    if let Ok(img) = image::load_from_memory(bytes) {
        let rgba = img.to_rgba8();
        let (width, height) = rgba.dimensions();
        Some(Arc::new(eframe::egui::IconData {
            rgba: rgba.into_raw(),
            width,
            height,
        }))
    } else {
        None
    }
}

fn setup_custom_fonts(ctx: &eframe::egui::Context) {
    let mut fonts = eframe::egui::FontDefinitions::default();

    #[cfg(windows)]
    let symbols = std::path::PathBuf::from(
        std::env::var_os("WINDIR").unwrap_or_else(|| r"C:\Windows".into()),
    )
    .join("Fonts/seguisym.ttf");
    #[cfg(not(windows))]
    let symbols = "/usr/share/fonts/TTF/DejaVuSans.ttf";
    if let Ok(bytes) = std::fs::read(symbols) {
        fonts.font_data.insert(
            "fallback_symbols".to_owned(),
            std::sync::Arc::new(eframe::egui::FontData::from_owned(bytes)),
        );
        if let Some(prop) = fonts
            .families
            .get_mut(&eframe::egui::FontFamily::Proportional)
        {
            prop.push("fallback_symbols".to_owned());
        }
        if let Some(mono) = fonts.families.get_mut(&eframe::egui::FontFamily::Monospace) {
            mono.push("fallback_symbols".to_owned());
        }
    }

    // 2. CJK fonts (Japanese, Chinese, Korean) to prevent square tofu glyphs
    let cjk_paths = [
        "/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc",
        "/usr/share/fonts/wenquanyi/wqy-zenhei/wqy-zenhei.ttc",
        "/usr/share/fonts/google-noto-cjk/NotoSansCJK-Regular.ttc",
        "/usr/share/fonts/truetype/noto/NotoSansCJK-Regular.ttc",
        "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
    ];

    for path in cjk_paths {
        if let Ok(bytes) = std::fs::read(path) {
            fonts.font_data.insert(
                "cjk_fallback".to_owned(),
                std::sync::Arc::new(eframe::egui::FontData::from_owned(bytes)),
            );
            if let Some(prop) = fonts
                .families
                .get_mut(&eframe::egui::FontFamily::Proportional)
            {
                prop.push("cjk_fallback".to_owned());
            }
            if let Some(mono) = fonts.families.get_mut(&eframe::egui::FontFamily::Monospace) {
                mono.push("cjk_fallback".to_owned());
            }
            break;
        }
    }

    // Use local system faces where available. Always retain egui's glyph fallbacks.
    #[cfg(windows)]
    let font_paths = {
        let root = std::path::PathBuf::from(
            std::env::var_os("WINDIR").unwrap_or_else(|| r"C:\Windows".into()),
        )
        .join("Fonts");
        vec![(root.join("segoeui.ttf"), root.join("seguisb.ttf"))]
    };
    #[cfg(not(windows))]
    let font_paths: Vec<(std::path::PathBuf, std::path::PathBuf)> = [
        (
            "/usr/share/fonts/noto/NotoSans-Regular.ttf",
            "/usr/share/fonts/noto/NotoSans-Medium.ttf",
        ),
        (
            "/usr/share/fonts/truetype/noto/NotoSans-Regular.ttf",
            "/usr/share/fonts/truetype/noto/NotoSans-Medium.ttf",
        ),
        (
            "/usr/share/fonts/TTF/OpenSans-Regular.ttf",
            "/usr/share/fonts/TTF/OpenSans-SemiBold.ttf",
        ),
    ]
    .into_iter()
    .map(|(r, m)| (r.into(), m.into()))
    .collect();
    let mut medium = fonts.families[&eframe::egui::FontFamily::Proportional].clone();
    for (body, heading) in font_paths {
        if let (Ok(body), Ok(heading)) = (std::fs::read(body), std::fs::read(heading)) {
            for (name, bytes) in [("body", body), ("medium", heading)] {
                fonts.font_data.insert(
                    name.into(),
                    Arc::new(eframe::egui::FontData::from_owned(bytes)),
                );
            }
            fonts
                .families
                .get_mut(&eframe::egui::FontFamily::Proportional)
                .unwrap()
                .insert(0, "body".into());
            medium.insert(0, "medium".into());
            break;
        }
    }
    fonts.families.insert(
        eframe::egui::FontFamily::Name("cibitube-medium".into()),
        medium,
    );
    ctx.set_fonts(fonts);
}

#[cfg(windows)]
fn main() -> std::process::ExitCode {
    windows_startup::main()
}

#[cfg(not(windows))]
fn main() -> eframe::Result<()> {
    run()
}

fn run() -> eframe::Result<()> {
    #[cfg(unix)]
    let gui_launch = !std::env::args().skip(1).any(|argument| {
        matches!(
            argument.as_str(),
            "--lyrics" | "--text" | "--help" | "-h" | "--version" | "-V"
        )
    });
    #[cfg(unix)]
    if gui_launch && is_application_running() {
        eprintln!("Cibitube is already running.");
        return Ok(());
    }
    let workers = std::thread::available_parallelism()
        .map_or(2, std::num::NonZeroUsize::get)
        .min(4);
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(workers)
        .enable_all()
        .build()
        .expect("Failed to create tokio runtime");
    let _guard = rt.enter();

    if let Some(argument) = std::env::args().nth(1) {
        #[cfg(windows)]
        if matches!(
            argument.as_str(),
            "--lyrics" | "--text" | "--help" | "-h" | "--version" | "-V"
        ) {
            windows_startup::attach_terminal();
        }
        match argument.as_str() {
            "--lyrics" | "--text" => {
                #[cfg(any(windows, target_os = "linux"))]
                if let Err(error) = terminal_animation::parse_options(std::env::args().skip(2))
                    .and_then(|style| rt.block_on(terminal_lyrics::run(style)))
                {
                    eprintln!("{error}");
                    std::process::exit(1);
                }
                #[cfg(not(any(windows, target_os = "linux")))]
                eprintln!("Terminal lyrics are currently available on Linux.");
                return Ok(());
            }
            "--help" | "-h" => {
                println!("Cibitube\n\n  cibitube             Open the player\n  cibitube --lyrics    Show live lyrics from the running player\n  cibitube --lyrics --animation\n                      Large animated block lyrics in the terminal\n  cibitube --lyrics --animation ascii\n                      Classic ASCII animation\n  --color NAME        mint, green, cyan, blue, purple, pink, red, orange, yellow, white\n  --color \"#RRGGBB\"   Custom text and progress bar color\n  --no-color          Disable colors\n\nExamples:\n  cibitube --lyrics --animation ascii --color cyan\n  cibitube --lyrics --animation --color \"#ff8800\"\n\nControls: Ctrl+Left/Right: previous/next; Ctrl+Space: pause; Ctrl+C: exit\n\n  cibitube --text      Alias for --lyrics\n  cibitube --version   Print the version");
                return Ok(());
            }
            "--version" | "-V" => {
                println!("Cibitube {}", env!("CARGO_PKG_VERSION"));
                return Ok(());
            }
            _ => {}
        }
    }

    let mut viewport = eframe::egui::ViewportBuilder::default()
        .with_title("Cibitube — YouTube Music Client")
        .with_app_id("cibitube")
        .with_inner_size(Vec2::new(1040.0, 700.0))
        .with_min_inner_size(Vec2::new(480.0, 420.0));

    if let Some(icon) = load_app_icon() {
        viewport = viewport.with_icon(icon);
    }

    // Blocking on the compositor's swap can stall the event loop on a hidden Wayland window.
    let wayland = cfg!(target_os = "linux")
        && (std::env::var("XDG_SESSION_TYPE").as_deref() == Ok("wayland")
            || std::env::var_os("WAYLAND_DISPLAY").is_some());
    let native_options = eframe::NativeOptions {
        viewport,
        vsync: !wayland,
        #[cfg(windows)]
        renderer: windows_startup::renderer(),
        ..Default::default()
    };

    #[cfg(target_os = "linux")]
    let native_options = crate::tray::with_hideable_window(native_options);

    eframe::run_native(
        "Cibitube",
        native_options,
        Box::new(|cc| {
            #[cfg(windows)]
            windows_startup::GRAPHICS_READY.store(true, std::sync::atomic::Ordering::Relaxed);
            setup_custom_fonts(&cc.egui_ctx);
            Ok(Box::new(MetrolistApp::new(cc)?))
        }),
    )
}

#[cfg(unix)]
fn is_application_running() -> bool {
    use std::{fs::OpenOptions, os::fd::AsRawFd};
    let Some(path) = dirs::runtime_dir()
        .or_else(dirs::data_local_dir)
        .map(|dir| {
            dir.join(
                if std::env::args()
                    .skip(1)
                    .any(|arg| matches!(arg.as_str(), "--lyrics" | "--text"))
                {
                    "cibitube-lyrics.lock"
                } else {
                    "cibitube.lock"
                },
            )
        })
    else {
        return false;
    };
    let Ok(file) = OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(path)
    else {
        return false;
    };
    // Keep this file handle alive for the process lifetime; flock releases it on exit.
    let result = unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) };
    if result != 0 {
        return true;
    }
    std::mem::forget(file);
    false
}

// Keep console utilities such as mpv and ffmpeg from flashing a window on Windows.
fn background_command(program: impl AsRef<std::ffi::OsStr>) -> std::process::Command {
    #[cfg(windows)]
    {
        windows_startup::command(program.as_ref())
    }
    #[cfg(not(windows))]
    {
        std::process::Command::new(program)
    }
}
