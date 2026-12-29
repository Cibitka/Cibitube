use std::path::{Path, PathBuf};

#[cfg(not(windows))]
pub(crate) fn pick_file(title: &str, filter: &str) -> Result<Option<PathBuf>, String> {
    let mut command = file_dialog(title, filter);
    let result = command.output().map_err(|_| {
        crate::i18n::text("Диалог выбора файла недоступен. На Linux можно установить Zenity или перетащить файл в окно.").to_owned()
    })?;
    if !result.status.success() {
        return if result.status.code() == Some(1) {
            Ok(None)
        } else {
            Err(crate::i18n::text("Не удалось открыть диалог выбора файла.").into())
        };
    }
    let path = String::from_utf8(result.stdout)
        .map_err(|_| crate::i18n::text("Путь к файлу не читается."))?;
    let path = path.trim_end_matches(['\r', '\n']);
    Ok((!path.is_empty()).then(|| PathBuf::from(path)))
}

#[cfg(windows)]
pub(crate) fn pick_file(title: &str, filter: &str) -> Result<Option<PathBuf>, String> {
    use std::os::windows::ffi::OsStringExt;
    use windows_sys::Win32::UI::Controls::Dialogs::*;
    let mut buffer = vec![0u16; 32768];
    let (label, patterns) = filter.split_once('|').unwrap_or(("Files", "*.*"));
    let filter: Vec<_> = format!(
        "{}\0{}\0\0",
        label.trim(),
        patterns.split_whitespace().collect::<Vec<_>>().join(";")
    )
    .encode_utf16()
    .collect();
    let title: Vec<_> = title.encode_utf16().chain([0]).collect();
    // The UTF-16 buffers stay alive until the synchronous native dialog returns.
    let mut dialog = OPENFILENAMEW {
        lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
        lpstrTitle: title.as_ptr(),
        lpstrFilter: filter.as_ptr(),
        lpstrFile: buffer.as_mut_ptr(),
        nMaxFile: buffer.len() as u32,
        Flags: OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR | OFN_EXPLORER,
        ..Default::default()
    };
    if unsafe { GetOpenFileNameW(&mut dialog) } == 0 {
        return if unsafe { CommDlgExtendedError() } == 0 {
            Ok(None)
        } else {
            Err(crate::i18n::text("Не удалось открыть диалог выбора файла.").into())
        };
    }
    let len = buffer.iter().position(|v| *v == 0).unwrap_or(buffer.len());
    Ok(Some(std::ffi::OsString::from_wide(&buffer[..len]).into()))
}

#[cfg(target_os = "macos")]
fn file_dialog(title: &str, _filter: &str) -> std::process::Command {
    let mut command = crate::background_command("osascript");
    command.args([
        "-e",
        r#"
        on run argv
            try
                return POSIX path of (choose file with prompt (item 1 of argv))
            on error message number errorNumber
                if errorNumber is -128 then return ""
                error message number errorNumber
            end try
        end run
    "#,
        "--",
        title,
    ]);
    command
}

#[cfg(not(any(target_os = "windows", target_os = "macos")))]
fn file_dialog(title: &str, filter: &str) -> std::process::Command {
    let mut command = crate::background_command("zenity");
    command.args([
        "--file-selection",
        "--title",
        title,
        "--file-filter",
        filter,
    ]);
    command
}

pub(crate) fn extension(path: &Path) -> String {
    path.extension()
        .and_then(|ext| ext.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase()
}

pub(crate) fn is_audio(path: &Path) -> bool {
    matches!(
        extension(path).as_str(),
        "mp3" | "flac" | "ogg" | "opus" | "wav" | "m4a" | "aac" | "aiff" | "webm"
    )
}

pub(crate) fn is_lyrics(path: &Path) -> bool {
    matches!(extension(path).as_str(), "lrc" | "ttml" | "txt" | "qrc")
}

pub(crate) fn validate_audio(path: &Path) -> Result<PathBuf, String> {
    if !is_audio(path) || !path.is_file() {
        return Err(crate::i18n::text("Выберите существующий аудиофайл.").into());
    }
    let path = std::fs::canonicalize(path).map_err(|error| error.to_string())?;
    let input = path.to_str().ok_or(crate::i18n::text(
        "Путь к файлу содержит неподдерживаемые символы.",
    ))?;
    let output = crate::background_command("ffprobe")
        .args([
            "-v",
            "error",
            "-protocol_whitelist",
            "file",
            "-select_streams",
            "a",
            "-show_entries",
            "stream=codec_name",
            "-of",
            "csv=p=0",
            "-i",
            input,
        ])
        .output()
        .map_err(|_| {
            crate::i18n::text("Для проверки аудиофайла нужен ffprobe из комплекта FFmpeg.")
        })?;
    if !output.status.success() || output.stdout.iter().all(|byte| byte.is_ascii_whitespace()) {
        return Err(crate::i18n::text("В файле не найдено читаемой аудиодорожки.").into());
    }
    Ok(path)
}

pub(crate) fn open_folder(path: &str) -> Result<(), String> {
    let application = if cfg!(target_os = "windows") {
        "explorer.exe"
    } else if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    crate::background_command(application)
        .arg(path)
        .spawn()
        .map(|_| ())
        .map_err(|error| {
            crate::localized_format!(
                "Не удалось открыть папку: {error}",
                "Could not open the folder: {error}"
            )
        })
}

pub(crate) fn write_json(path: &Path, value: &impl serde::Serialize) -> Result<(), String> {
    let dir = path
        .parent()
        .ok_or(crate::i18n::text("У файла нет папки"))?;
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let mut temporary = tempfile::NamedTempFile::new_in(dir).map_err(|e| e.to_string())?;
    serde_json::to_writer_pretty(&mut temporary, value).map_err(|e| e.to_string())?;
    temporary.as_file().sync_all().map_err(|e| e.to_string())?;
    temporary.persist(path).map_err(|e| e.to_string())?;
    Ok(())
}
