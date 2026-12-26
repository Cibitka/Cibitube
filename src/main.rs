#![cfg_attr(windows, windows_subsystem = "windows")]

mod app;
mod browser_auth;
mod cover_loader;
mod discord;
mod donate;
mod downloader;
mod http;
mod i18n;
mod innertube;
mod library;
mod local_media;
mod lyrics;
mod lyrics_loader;
#[cfg(target_os = "linux")]
mod media_controls;
mod models;
mod pet;
mod player;
mod settings;
mod sync;
#[cfg(target_os = "linux")]
mod terminal_animation;
#[cfg(target_os = "linux")]
mod terminal_lyrics;
#[cfg(target_os = "linux")]
mod tray;
mod ui_lyrics;
mod ui_settings;
mod ui_wave;
mod updater;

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

    // 1. DejaVuSans for complete unicode symbols (arrows, media buttons, hearts, musical notes)
    if let Ok(bytes) = std::fs::read("/usr/share/fonts/TTF/DejaVuSans.ttf") {
        fonts.font_data.insert(
            "dejavu_sans".to_owned(),
            std::sync::Arc::new(eframe::egui::FontData::from_owned(bytes)),
        );
        if let Some(prop) = fonts
            .families
            .get_mut(&eframe::egui::FontFamily::Proportional)
        {
            prop.push("dejavu_sans".to_owned());
        }
        if let Some(mono) = fonts.families.get_mut(&eframe::egui::FontFamily::Monospace) {
            mono.push("dejavu_sans".to_owned());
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

    ctx.set_fonts(fonts);
}

fn main() -> eframe::Result<()> {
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

    #[cfg(not(windows))]
    if let Some(argument) = std::env::args().nth(1) {
        match argument.as_str() {
            "--lyrics" | "--text" => {
                #[cfg(target_os = "linux")]
                if let Err(error) = terminal_animation::parse_options(std::env::args().skip(2))
                    .and_then(|style| rt.block_on(terminal_lyrics::run(style)))
                {
                    eprintln!("{error}");
                    std::process::exit(1);
                }
                #[cfg(not(target_os = "linux"))]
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
        .with_min_inner_size(Vec2::new(680.0, 470.0));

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
        ..Default::default()
    };

    #[cfg(target_os = "linux")]
    let native_options = crate::tray::with_hideable_window(native_options);

    let result = eframe::run_native(
        "Cibitube",
        native_options,
        Box::new(|cc| {
            setup_custom_fonts(&cc.egui_ctx);
            Ok(Box::new(MetrolistApp::new(cc)?))
        }),
    );
    #[cfg(windows)]
    if let Err(error) = &result {
        show_startup_error(&error.to_string());
    }
    result
}

#[cfg(windows)]
fn show_startup_error(message: &str) {
    #[link(name = "user32")]
    extern "system" {
        fn MessageBoxW(
            owner: *mut std::ffi::c_void,
            text: *const u16,
            title: *const u16,
            flags: u32,
        ) -> i32;
    }
    let text: Vec<u16> = message.encode_utf16().chain([0]).collect();
    let title: Vec<u16> = "Cibitube".encode_utf16().chain([0]).collect();
    // Both NUL-terminated buffers live until the modal dialog returns.
    unsafe {
        MessageBoxW(std::ptr::null_mut(), text.as_ptr(), title.as_ptr(), 0x10);
    }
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
    let command = std::process::Command::new(program);
    #[cfg(windows)]
    let command = {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let mut command = command;
        command.creation_flags(CREATE_NO_WINDOW);
        command
    };
    command
}
