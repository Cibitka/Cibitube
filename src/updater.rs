use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ReleaseAsset {
    pub name: String,
    pub browser_download_url: String,
    pub digest: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct GitHubRelease {
    pub tag_name: String,
    pub html_url: Option<String>,
    pub name: Option<String>,
    pub body: Option<String>,
    pub assets: Vec<ReleaseAsset>,
}

#[derive(Clone, Debug)]
#[allow(dead_code)]
pub struct UpdateInfo {
    pub version: String,
    pub release_page_url: String,
    /// Ссылка на бинарник для автообновления (только Linux; на других ОС None)
    pub download_url: Option<String>,
    pub apk_download_url: Option<String>,
    pub notes: String,
    pub expected_sha256: Option<String>,
    pub patch: Option<UpdatePatch>,
}

#[derive(Clone, Debug)]
pub struct UpdatePatch {
    url: String,
    sha256: String,
    base_sha256: String,
}

pub struct Updater;

impl GitHubRelease {
    fn asset_sha256(&self, name: &str) -> Result<String, String> {
        let asset = self.assets.iter().find(|a| a.name == name);
        if let Some(digest) = asset.and_then(|a| a.digest.as_deref()) {
            if let Some(hash) = digest.strip_prefix("sha256:") {
                if hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit()) {
                    return Ok(hash.to_ascii_lowercase());
                }
            }
            return Err(crate::localized_format!(
                "Некорректная контрольная сумма файла {name} на GitHub.",
                "Invalid GitHub checksum for {name}."
            ));
        }
        // Older releases may predate GitHub's asset digest field.
        Updater::extract_sha256_from_release_body(self.body.as_deref().unwrap_or_default(), name)
    }
}

impl Updater {
    pub const REPO: &'static str = "Cibitka/Cibitube";
    pub const RELEASES_URL: &'static str = "https://github.com/Cibitka/Cibitube/releases";
    pub const CURRENT_VERSION: &'static str = env!("CARGO_PKG_VERSION");

    pub fn package_managed() -> bool {
        static MANAGED: OnceLock<bool> = OnceLock::new();
        *MANAGED.get_or_init(|| {
            std::env::current_exe().is_ok_and(|path| Self::package_managed_at(&path))
        })
    }

    fn package_managed_at(executable: &Path) -> bool {
        let Some(bin) = executable
            .parent()
            .filter(|path| path.file_name().is_some_and(|name| name == "bin"))
        else {
            return false;
        };
        let Some(prefix) = bin.parent() else {
            return false;
        };
        fs::read_to_string(prefix.join("share/cibitube/package-manager"))
            .is_ok_and(|manager| manager.trim() == "pacman")
    }

    pub fn package_update_message() -> &'static str {
        crate::i18n::text(
            "Cibitube установлен через пакетный менеджер. Для обновления выполните paru -Syu.",
        )
    }

    fn http_client(timeout_secs: u64) -> Result<reqwest::Client, String> {
        reqwest::Client::builder()
            .user_agent("Cibitube-Updater")
            .timeout(std::time::Duration::from_secs(timeout_secs))
            .build()
            .map_err(|e| e.to_string())
    }

    pub async fn check_for_update() -> Result<Option<UpdateInfo>, String> {
        let client = Self::http_client(8)?;
        let url = format!(
            "https://api.github.com/repos/{}/releases/latest",
            Self::REPO
        );
        let resp = client
            .get(&url)
            .header("Accept", "application/vnd.github+json")
            .send()
            .await
            .map_err(|e| e.to_string())?;

        let status = resp.status();
        if status == reqwest::StatusCode::FORBIDDEN
            || status == reqwest::StatusCode::TOO_MANY_REQUESTS
        {
            return Err(crate::i18n::text(
                "Лимит запросов к GitHub API исчерпан. Откройте страницу релизов в браузере.",
            )
            .to_string());
        }
        if !status.is_success() {
            return Err(crate::localized_format!(
                "GitHub API вернул статус: {status}",
                "GitHub API returned status: {status}"
            ));
        }

        let release = resp
            .json::<GitHubRelease>()
            .await
            .map_err(|e| e.to_string())?;
        let remote_ver = release.tag_name.trim_start_matches('v');
        if !Self::is_newer(remote_ver, Self::CURRENT_VERSION) {
            return Ok(None);
        }

        // Автообновление бинарника поддерживается только на Linux (raw-файл "cibitube").
        // На Windows/macOS в релизе лежат архивы: пользователь скачивает их вручную.
        let download_url = if cfg!(target_os = "linux") {
            release
                .assets
                .iter()
                .find(|a| a.name == "cibitube")
                .map(|a| a.browser_download_url.clone())
        } else {
            None
        };

        let apk_download_url = release
            .assets
            .iter()
            .find(|a| a.name.ends_with(".apk"))
            .map(|a| a.browser_download_url.clone());

        let expected_sha256 = release.asset_sha256("cibitube").ok();

        let prefix = format!("cibitube-linux-from-v{}-", Self::CURRENT_VERSION);
        let patch = release.assets.iter().find_map(|asset| {
            let hash = asset.name.strip_prefix(&prefix)?.strip_suffix(".zst")?;
            if hash.len() != 64 || !hash.bytes().all(|byte| byte.is_ascii_hexdigit()) {
                return None;
            }
            Some(UpdatePatch {
                url: asset.browser_download_url.clone(),
                sha256: release.asset_sha256(&asset.name).ok()?,
                base_sha256: hash.to_owned(),
            })
        });

        Ok(Some(UpdateInfo {
            version: release.tag_name,
            release_page_url: release
                .html_url
                .unwrap_or_else(|| Self::RELEASES_URL.to_string()),
            download_url,
            apk_download_url,
            notes: release.body.unwrap_or_default(),
            expected_sha256,
            patch,
        }))
    }

    pub fn is_newer(remote: &str, current: &str) -> bool {
        // Берём числовой префикс каждой части ("9-beta" -> 9) и выравниваем до 3 чисел
        let parse_ver = |s: &str| -> Vec<u32> {
            let mut v: Vec<u32> = s
                .split('.')
                .map(|p| {
                    p.chars()
                        .take_while(|c| c.is_ascii_digit())
                        .collect::<String>()
                        .parse::<u32>()
                        .unwrap_or(0)
                })
                .collect();
            if v.len() < 3 {
                v.resize(3, 0);
            }
            v
        };
        parse_ver(remote) > parse_ver(current)
    }

    /// Извлечение хэша SHA-256 для указанного файла из описания релиза GitHub.
    /// Поддерживает секцию «### Контрольные суммы SHA-256» или любой markdown-блок/список.
    pub fn extract_sha256_from_release_body(
        body: &str,
        asset_name: &str,
    ) -> Result<String, String> {
        let clean_asset = asset_name.trim();
        let search_text = if let Some((_, section)) = body.split_once("Контрольные суммы SHA-256")
        {
            section
        } else {
            body
        };

        for line in search_text.lines() {
            let trimmed = line.trim().trim_matches('`').trim();
            if trimmed.is_empty() {
                continue;
            }
            let parts: Vec<&str> = trimmed.split_whitespace().collect();
            if parts.len() >= 2 {
                // Формат: <64-hex-хэш> <имя_файла>
                let hash_cand = parts[0];
                let name_cand = parts[1].trim_start_matches('*');
                if hash_cand.len() == 64
                    && hash_cand.chars().all(|c| c.is_ascii_hexdigit())
                    && name_cand.eq_ignore_ascii_case(clean_asset)
                {
                    return Ok(hash_cand.to_ascii_lowercase());
                }
                // Формат: <имя_файла>: <64-hex-хэш> или - <имя_файла>: <64-hex-хэш>
                let last = parts[parts.len() - 1];
                if last.len() == 64 && last.chars().all(|c| c.is_ascii_hexdigit()) {
                    let first = parts[0].trim_matches(':').trim_start_matches('-').trim();
                    if first.eq_ignore_ascii_case(clean_asset) {
                        return Ok(last.to_ascii_lowercase());
                    }
                }
            }
        }

        Err(crate::localized_format!(
            "Контрольная сумма SHA-256 для файла «{clean_asset}» не найдена в описании релиза",
            "The SHA-256 checksum for “{clean_asset}” was not found in the release notes"
        ))
    }

    /// Сверка вычисленного SHA-256 с ожидаемым хэшем
    pub fn verify_sha256(bytes: &[u8], expected_hash: &str) -> bool {
        let computed = hex::encode(Sha256::digest(bytes));
        computed.eq_ignore_ascii_case(expected_hash.trim())
    }

    async fn get_bytes(client: &reqwest::Client, url: &str) -> Result<Vec<u8>, String> {
        let res = client.get(url).send().await.map_err(|e| e.to_string())?;
        if !res.status().is_success() {
            return Err(format!("HTTP {}", res.status()));
        }
        res.bytes()
            .await
            .map(|b| b.to_vec())
            .map_err(|e| e.to_string())
    }

    /// Путь к текущему исполняемому файлу (без суффикса " (deleted)" после замены на Linux)
    fn exe_path() -> Result<PathBuf, String> {
        let p = std::env::current_exe().map_err(|e| e.to_string())?;
        let s = p.to_string_lossy();
        Ok(PathBuf::from(s.trim_end_matches(" (deleted)")))
    }

    /// Скачивает новый бинарник, проверяет SHA-256 по данным GitHub и ELF-заголовок,
    /// заменяет текущий файл (с резервной копией `.bak`). Только Linux.
    pub async fn apply_update(
        download_url: Option<String>,
        expected_sha256: Option<String>,
        patch: Option<UpdatePatch>,
    ) -> Result<String, String> {
        if Self::package_managed() {
            return Err(Self::package_update_message().into());
        }
        if !cfg!(target_os = "linux") {
            return Err(
                crate::i18n::text("Автообновление доступно только на Linux. Скачайте новую версию со страницы релизов.")
                    .to_string(),
            );
        }
        let url = download_url
            .ok_or_else(|| crate::i18n::text("URL для скачивания релиза не найден").to_string())?;
        let (_base, asset_name) = url
            .rsplit_once('/')
            .ok_or_else(|| crate::i18n::text("Некорректный URL релиза").to_string())?;

        let client = Self::http_client(120)?;

        let expected_hash = match expected_sha256 {
            Some(h) if !h.trim().is_empty() => h,
            _ => {
                let rel_url = format!(
                    "https://api.github.com/repos/{}/releases/latest",
                    Self::REPO
                );
                let resp = client
                    .get(&rel_url)
                    .header("Accept", "application/vnd.github+json")
                    .send()
                    .await
                    .map_err(|e| {
                        crate::localized_format!(
                            "Не удалось запросить релиз для проверки SHA-256: {e}",
                            "Could not retrieve the release for SHA-256 verification: {e}"
                        )
                    })?;
                if !resp.status().is_success() {
                    return Err(crate::localized_format!(
                        "GitHub API вернул статус: {}",
                        "GitHub API returned status: {}",
                        resp.status()
                    ));
                }
                let rel = resp.json::<GitHubRelease>().await.map_err(|e| {
                    crate::localized_format!(
                        "Ошибка парсинга релиза: {e}",
                        "Could not read the release data: {e}"
                    )
                })?;
                rel.asset_sha256(asset_name)?
            }
        };

        let partial = if let Some(patch) = patch {
            Self::download_patch(&client, patch, &expected_hash).await
        } else {
            None
        };
        let (bytes, message) = match partial {
            Some((bytes, downloaded)) => {
                let percent = downloaded * 100 / bytes.len();
                (bytes, crate::localized_format!("Обновление установлено. Патч занял {percent}% от полной загрузки. Перезапустите Cibitube.", "Update installed. The patch was {percent}% of the full download. Restart Cibitube."))
            }
            None => (
                Self::get_bytes(&client, &url).await.map_err(|e| {
                    crate::localized_format!("Ошибка скачивания: {e}", "Download failed: {e}")
                })?,
                crate::i18n::text(
                    "Обновление установлено полной загрузкой. Перезапустите Cibitube.",
                )
                .to_owned(),
            ),
        };

        if !Self::verify_sha256(&bytes, &expected_hash) {
            let computed = hex::encode(Sha256::digest(&bytes));
            return Err(crate::localized_format!(
                "Контрольная сумма SHA-256 не совпадает (ожидалось: {}, получено: {}): обновление отменено", "SHA-256 checksum mismatch (expected: {}, received: {}): update canceled",
                expected_hash.trim(),
                computed
            ));
        }

        if bytes.len() < 500_000 || !bytes.starts_with(b"\x7fELF") {
            return Err(crate::i18n::text(
                "Скачанный файл не является исполняемым бинарником Linux",
            )
            .to_string());
        }

        Self::install_binary(&bytes)?;
        Ok(message)
    }

    async fn download_patch(
        client: &reqwest::Client,
        patch: UpdatePatch,
        expected_hash: &str,
    ) -> Option<(Vec<u8>, usize)> {
        let base = PathBuf::from(format!("/proc/{}/exe", std::process::id()));
        let matches_base = Self::verify_sha256(&fs::read(&base).ok()?, &patch.base_sha256);
        if !matches_base
            || !crate::background_command("zstd")
                .arg("--version")
                .output()
                .ok()?
                .status
                .success()
        {
            return None;
        }
        let bytes = Self::get_bytes(client, &patch.url).await.ok()?;
        if !Self::verify_sha256(&bytes, &patch.sha256) {
            return None;
        }
        let downloaded = bytes.len();
        let rebuilt = tokio::task::spawn_blocking(move || Self::apply_patch(&base, &bytes))
            .await
            .ok()??;
        Self::verify_sha256(&rebuilt, expected_hash).then_some((rebuilt, downloaded))
    }

    fn apply_patch(base: &std::path::Path, bytes: &[u8]) -> Option<Vec<u8>> {
        use std::io::{Read, Write};
        use std::process::Stdio;
        const LIMIT: u64 = 128 * 1024 * 1024;
        let mut child = crate::background_command("zstd")
            .args(["-q", "-d", "-c", "--patch-from"])
            .arg(base)
            .arg("-")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .ok()?;
        let mut stdin = child.stdin.take()?;
        let stdout = child.stdout.take()?;
        std::thread::scope(|scope| {
            let writer = scope.spawn(move || stdin.write_all(bytes));
            let mut rebuilt = Vec::new();
            let read = stdout.take(LIMIT + 1).read_to_end(&mut rebuilt);
            if read.is_err() || rebuilt.len() as u64 > LIMIT {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
            let succeeded = child.wait().ok()?.success();
            if !succeeded || writer.join().ok()?.is_err() {
                return None;
            }
            Some(rebuilt)
        })
    }

    fn install_binary(bytes: &[u8]) -> Result<(), String> {
        let exe = Self::exe_path()?;
        let backup = exe.with_extension("bak");
        let tmp = exe.with_extension("new");

        fs::write(&tmp, bytes).map_err(|e| {
            crate::localized_format!(
                "Не удалось записать {}: {e}",
                "Could not write {}: {e}",
                tmp.display()
            )
        })?;

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&tmp, fs::Permissions::from_mode(0o755)).map_err(|e| {
                crate::localized_format!(
                    "Не удалось выставить права: {e}",
                    "Could not set file permissions: {e}"
                )
            })?;
        }

        let _ = fs::copy(&exe, &backup);
        fs::rename(&tmp, &exe).map_err(|e| {
            let _ = fs::remove_file(&tmp);
            crate::localized_format!(
                "Не удалось заменить бинарник {}: {e}",
                "Could not replace the executable {}: {e}",
                exe.display()
            )
        })
    }

    pub fn open_releases_page() {
        #[cfg(target_os = "linux")]
        let _ = crate::background_command("xdg-open")
            .arg(Self::RELEASES_URL)
            .spawn();
        #[cfg(target_os = "macos")]
        let _ = crate::background_command("open")
            .arg(Self::RELEASES_URL)
            .spawn();
        #[cfg(target_os = "windows")]
        let _ = crate::background_command("cmd")
            .args(["/C", "start", "", Self::RELEASES_URL])
            .spawn();
    }

    pub fn restart() {
        if let Ok(exe) = Self::exe_path() {
            let _ = crate::background_command(exe).spawn();
        }
        std::process::exit(0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn package_marker_applies_only_to_the_matching_installation() {
        let root = tempfile::tempdir().unwrap();
        let prefix = root.path().join("usr");
        let marker = prefix.join("share/cibitube/package-manager");
        let executable = prefix.join("bin/cibitube");
        assert!(!Updater::package_managed_at(&executable));
        fs::create_dir_all(marker.parent().unwrap()).unwrap();
        fs::write(&marker, "pacman\n").unwrap();
        assert!(Updater::package_managed_at(&executable));
        assert!(!Updater::package_managed_at(
            &root.path().join("portable/cibitube")
        ));
        assert!(!Updater::package_managed_at(
            &root.path().join("other/bin/cibitube")
        ));
        fs::write(&marker, "unknown").unwrap();
        assert!(!Updater::package_managed_at(&executable));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn zstd_patch_round_trip_through_updater() {
        if !crate::background_command("zstd")
            .arg("--version")
            .output()
            .is_ok_and(|output| output.status.success())
        {
            return;
        }
        let timestamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "cibitube-patch-test-{}-{timestamp}",
            std::process::id()
        ));
        fs::create_dir(&dir).unwrap();
        let base = dir.join("old");
        let target = dir.join("new");
        let original: Vec<u8> = (0u32..32_768).flat_map(u32::to_le_bytes).collect();
        let mut changed = original.clone();
        changed.splice(16_000..16_128, [42; 800]);
        fs::write(&base, &original).unwrap();
        fs::write(&target, &changed).unwrap();
        let patch = crate::background_command("zstd")
            .args(["-q", "-c", "--patch-from"])
            .arg(&base)
            .arg(&target)
            .output()
            .unwrap();
        let actual = Updater::apply_patch(&base, &patch.stdout);
        fs::remove_dir_all(dir).unwrap();
        assert!(patch.status.success());
        assert!(patch.stdout.len() < changed.len() / 4);
        assert_eq!(actual.as_deref(), Some(changed.as_slice()));
    }

    #[test]
    fn test_is_newer() {
        assert!(Updater::is_newer("0.2.10", "0.2.9"));
        assert!(Updater::is_newer("0.3", "0.2.9"));
        assert!(Updater::is_newer("0.3.0", "0.2.9"));
        assert!(!Updater::is_newer("0.2.9", "0.2.9"));
        assert!(!Updater::is_newer("0.2.8", "0.2.9"));
        assert!(Updater::is_newer("0.2.10-beta", "0.2.9"));
    }

    #[test]
    fn asset_digest_precedes_legacy_notes_and_rejects_bad_metadata() {
        let hash = "ab".repeat(32);
        let mut release: GitHubRelease = serde_json::from_value(serde_json::json!({
            "tag_name": "v1", "assets": [
                {"name":"patch.zst","browser_download_url":"patch","digest":format!("sha256:{hash}")},
                {"name":"cibitube","browser_download_url":"app","digest":format!("sha256:{hash}")}
            ]
        })).unwrap();
        assert_eq!(release.asset_sha256("cibitube").unwrap(), hash);
        assert_eq!(release.asset_sha256("patch.zst").unwrap(), hash);
        assert!(release.asset_sha256("other").is_err());
        let legacy = "01".repeat(32);
        release.body = Some(format!("{legacy}  cibitube"));
        assert_eq!(release.asset_sha256("cibitube").unwrap(), hash);
        release.assets[1].digest = Some("sha256:bad".into());
        assert!(release.asset_sha256("cibitube").is_err());
        release.assets[1].digest = None;
        assert_eq!(release.asset_sha256("cibitube").unwrap(), legacy);
    }

    #[test]
    fn test_extract_sha256_from_release_body() {
        let release_body = "\
## Изменения в Cibitube v0.2.10

- Улучшена надежность текстов
- Исправлена сборка на Windows

### Контрольные суммы SHA-256
```
e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855  cibitube
a1b2c3d4e5f60718293a4b5c6d7e8f90a1b2c3d4e5f60718293a4b5c6d7e8f90  cibitube-linux-x86_64.tar.gz
```
";
        let extracted = Updater::extract_sha256_from_release_body(release_body, "cibitube");
        assert_eq!(
            extracted,
            Ok("e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855".to_string())
        );

        let tar_extracted =
            Updater::extract_sha256_from_release_body(release_body, "cibitube-linux-x86_64.tar.gz");
        assert_eq!(
            tar_extracted,
            Ok("a1b2c3d4e5f60718293a4b5c6d7e8f90a1b2c3d4e5f60718293a4b5c6d7e8f90".to_string())
        );

        // Missing file
        let missing = Updater::extract_sha256_from_release_body(release_body, "nonexistent");
        assert!(missing.is_err());
        assert!(missing
            .unwrap_err()
            .contains("Контрольная сумма SHA-256 для файла «nonexistent» не найдена"));

        // Empty body or no checksums
        let empty_res = Updater::extract_sha256_from_release_body("", "cibitube");
        assert!(empty_res.is_err());
    }

    #[test]
    fn test_verify_sha256() {
        let content = b"cibitube update binary test";
        let hash = hex::encode(Sha256::digest(content));
        assert!(Updater::verify_sha256(content, &hash));
        assert!(!Updater::verify_sha256(b"wrong bytes", &hash));
        assert!(!Updater::verify_sha256(
            content,
            "0000000000000000000000000000000000000000000000000000000000000000"
        ));
    }
}
