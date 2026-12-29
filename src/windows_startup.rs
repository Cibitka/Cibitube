//! Windows GUI startup, independent of the working directory chosen by Explorer.
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::OnceLock;

const FALLBACK: &str = "CIBITUBE_WGPU_RETRY";
pub(crate) static GRAPHICS_READY: AtomicBool = AtomicBool::new(false);

fn tools_dir() -> Option<&'static PathBuf> {
    static DIR: OnceLock<Option<PathBuf>> = OnceLock::new();
    DIR.get_or_init(|| {
        let path = std::env::current_exe().ok()?.parent()?.join("tools");
        path.is_dir().then_some(path)
    })
    .as_ref()
}

pub(crate) fn command(program: &std::ffi::OsStr) -> std::process::Command {
    use std::os::windows::process::CommandExt;
    use std::process::Command;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let mut command = Command::new(program);
    if let Some(dir) = tools_dir() {
        let path = std::path::Path::new(program);
        if matches!(
            path.file_stem().and_then(|s| s.to_str()),
            Some("mpv" | "ffmpeg" | "ffprobe" | "yt-dlp")
        ) {
            let bundled = dir.join(path.file_name().unwrap()).with_extension("exe");
            if bundled.is_file() {
                command = Command::new(bundled);
            }
            // mpv and yt-dlp also launch helpers (node, ffprobe and ffmpeg).
            let path = std::env::var_os("PATH").unwrap_or_default();
            if let Ok(value) = std::env::join_paths(
                std::iter::once(dir.clone()).chain(std::env::split_paths(&path)),
            ) {
                command.env("PATH", value);
            }
        }
    }
    command.creation_flags(CREATE_NO_WINDOW);
    command
}

pub(crate) fn renderer() -> eframe::Renderer {
    if std::env::var_os(FALLBACK).is_some() {
        eframe::Renderer::Wgpu
    } else {
        eframe::Renderer::Glow
    }
}

pub(crate) fn attach_terminal() {
    use windows_sys::Win32::{
        Storage::FileSystem::{GetFileType, FILE_TYPE_DISK, FILE_TYPE_PIPE},
        System::Console::*,
    };
    // AttachConsole can replace inherited output handles. Leave redirects such
    // as --lyrics > song.txt alone, including callers without a console.
    unsafe {
        if matches!(
            GetFileType(GetStdHandle(STD_OUTPUT_HANDLE)),
            FILE_TYPE_DISK | FILE_TYPE_PIPE
        ) {
            return;
        }
        if AttachConsole(ATTACH_PARENT_PROCESS) == 0 && GetConsoleCP() == 0 {
            AllocConsole();
        }
    }
}

pub(crate) fn main() -> std::process::ExitCode {
    use std::process::ExitCode;
    let result = std::panic::catch_unwind(super::run);
    if matches!(result, Ok(Ok(()))) {
        return ExitCode::SUCCESS;
    }
    let graphics_failed = match &result {
        Ok(Err(
            eframe::Error::Glutin(_)
            | eframe::Error::NoGlutinConfigs(..)
            | eframe::Error::OpenGL(_)
            | eframe::Error::Wgpu(_),
        )) => true,
        Err(_) => !GRAPHICS_READY.load(Ordering::Relaxed),
        _ => false,
    };
    // glutin may panic before the app creator is called. winit can only create
    // one event loop per process, so retry once in a fresh process.
    if graphics_failed {
        if std::env::var_os(FALLBACK).is_none() {
            if let Ok(exe) = std::env::current_exe() {
                if command(exe.as_os_str()).env(FALLBACK, "1").spawn().is_ok() {
                    return ExitCode::SUCCESS;
                }
            }
        }
        show_error("Не удалось запустить графику (OpenGL / wgpu). Обновите драйвер видеокарты и перезапустите Cibitube.\n\nGraphics initialization failed (OpenGL / wgpu). Update the graphics driver and restart Cibitube.");
    } else if let Ok(Err(err)) = result {
        show_error(&err.to_string());
    } else {
        // Never put arbitrary panic payloads (which may contain private data) in the dialog.
        show_error("Cibitube завершился с ошибкой. Переустановите приложение или распакуйте весь ZIP в новую папку.\n\nCibitube stopped unexpectedly. Reinstall the app or extract the entire ZIP to a new folder.");
    }
    ExitCode::FAILURE
}

fn show_error(message: &str) {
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

pub(crate) fn set_caption_color(hwnd: isize, color: eframe::egui::Color32) {
    #[link(name = "dwmapi")]
    extern "system" {
        fn DwmSetWindowAttribute(hwnd: isize, attribute: u32, value: *const u32, size: u32) -> i32;
    }
    let rgb = u32::from(color.r()) | (u32::from(color.g()) << 8) | (u32::from(color.b()) << 16);
    // DWMWA_CAPTION_COLOR and DWMWA_BORDER_COLOR on Windows 11.
    unsafe {
        DwmSetWindowAttribute(hwnd, 35, &rgb, 4);
        DwmSetWindowAttribute(hwnd, 34, &rgb, 4);
    }
}
