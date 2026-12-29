//! Google desktop authorization. Only Google API requests receive bearer tokens.
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpListener;
use tokio::sync::Mutex;

// Public identifier of Cibitube Desktop. Keep account tokens in the OS credential store.
const DESKTOP_ID: &str = "187983824268-8podq1megf8olgtu2cevf7jpjh67b53o.apps.googleusercontent.com";
const SCOPE: &str = "https://www.googleapis.com/auth/youtube.readonly";
const SERVICE: &str = "io.github.Cibitka.Cibitube.YouTube";
const API: &str = "https://www.googleapis.com/youtube/v3/";

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct Profile {
    pub name: String,
    pub channel: String,
    pub slot: String,
}

#[derive(Deserialize)]
struct DesktopFile {
    installed: Client,
}

#[derive(Deserialize, Serialize)]
struct Client {
    client_id: String,
    client_secret: String,
}

#[derive(Deserialize, Serialize)]
struct Credentials {
    client: Client,
    refresh_token: String,
}

#[derive(Deserialize)]
struct Token {
    access_token: String,
    expires_in: u64,
    refresh_token: Option<String>,
}

struct Access {
    token: String,
    expiry: Instant,
}

impl Access {
    fn new(token: Token) -> Self {
        Self {
            token: token.access_token,
            expiry: Instant::now()
                + Duration::from_secs(token.expires_in.saturating_sub(60).min(86400)),
        }
    }
}

pub(crate) struct Session {
    http: reqwest::Client,
    credentials: Credentials,
    access: Mutex<Option<Access>>,
}

pub(crate) struct Login {
    pub session: Arc<Session>,
    pub profile: Profile,
}

fn random_string() -> Result<String, String> {
    let mut bytes = [0; 32];
    getrandom::fill(&mut bytes)
        .map_err(|_| crate::i18n::text("Не удалось создать код входа.").to_owned())?;
    Ok(URL_SAFE_NO_PAD.encode(bytes))
}

fn network_error() -> String {
    crate::i18n::text("Не удалось подключиться к Google. Проверьте сеть.").to_owned()
}

fn sign_in_error() -> String {
    crate::localized_format!(
        "Google не подтвердил вход. Войдите снова через браузер.",
        "Google did not confirm sign-in. Sign in again in your browser."
    )
}

fn storage_error() -> String {
    crate::i18n::text("Системное хранилище недоступно. Разблокируйте его и повторите вход.")
        .to_owned()
}

fn http() -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .https_only(true)
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(20))
        .build()
        .map_err(|_| network_error())
}

fn client_from_json(data: &[u8]) -> Result<Client, String> {
    let parsed = serde_json::from_slice::<DesktopFile>(data)
        .ok()
        .map(|f| f.installed);
    parsed
        .filter(|c| {
            c.client_id.ends_with(".apps.googleusercontent.com")
                && !c.client_secret.trim().is_empty()
        })
        .ok_or_else(|| {
            crate::i18n::text("Нужен JSON OAuth-клиента Google типа «Приложение для ПК».")
                .to_owned()
        })
}

fn read_client(path: &std::path::Path) -> Result<Client, String> {
    use std::io::Read;
    let file = std::fs::File::open(path).map_err(|_| configuration_error())?;
    let mut data = Vec::new();
    file.take(65537)
        .read_to_end(&mut data)
        .map_err(|_| configuration_error())?;
    if data.len() > 65536 {
        return Err(configuration_error());
    }
    client_from_json(&data)
}

fn configuration_error() -> String {
    crate::localized_format!(
        "В этой сборке не настроен клиент Cibitube Desktop. Проверьте конфигурацию сборки.",
        "Cibitube Desktop sign-in is not configured in this build. Check the build configuration."
    )
}

fn desktop_client(client: Client) -> Result<Client, String> {
    if client.client_id != DESKTOP_ID {
        return Err(configuration_error());
    }
    Ok(client)
}

fn configured_client() -> Result<Client, String> {
    // An explicit override is useful for local installations without a packaged client.
    if let Some(path) = std::env::var_os("CIBITUBE_GOOGLE_OAUTH_FILE") {
        return desktop_client(read_client(std::path::Path::new(&path))?);
    }
    #[cfg(cibitube_desktop_oauth)]
    {
        desktop_client(client_from_json(include_bytes!(env!(
            "CIBITUBE_DESKTOP_CLIENT_PATH"
        )))?)
    }
    #[cfg(not(cibitube_desktop_oauth))]
    {
        let path = dirs::config_dir()
            .ok_or_else(configuration_error)?
            .join("cibitube")
            .join("google-oauth.json");
        desktop_client(read_client(&path)?)
    }
}

#[derive(Clone, Copy)]
pub(crate) enum LoginMode {
    Restore,
    Browser,
    CustomClient,
}

fn pick_client() -> Result<Client, String> {
    let path = crate::local_media::pick_file(
        crate::i18n::text("Выберите OAuth-клиент Google для ПК"),
        "Google OAuth | *.json",
    )?
    .ok_or_else(cancelled)?;
    read_client(&path)
}

fn cancelled() -> String {
    crate::i18n::text("Вход отменён.").to_owned()
}

fn authorization_url(client: &Client, redirect: &str, state: &str, verifier: &str) -> reqwest::Url {
    use sha2::{Digest, Sha256};
    let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
    let mut url = reqwest::Url::parse("https://accounts.google.com/o/oauth2/v2/auth").unwrap();
    url.query_pairs_mut().extend_pairs([
        ("client_id", client.client_id.as_str()),
        ("redirect_uri", redirect),
        ("response_type", "code"),
        ("scope", SCOPE),
        ("state", state),
        ("code_challenge", &challenge),
        ("code_challenge_method", "S256"),
        ("access_type", "offline"),
        ("prompt", "select_account consent"),
    ]);
    url
}

// Ignore unrelated connections (including favicon requests) and unsolicited callbacks.
fn callback(line: &str, state: &str) -> Option<Result<String, String>> {
    let target = line.strip_prefix("GET /?")?.split_once(' ')?.0;
    let url = reqwest::Url::parse(&format!("http://127.0.0.1/?{target}")).ok()?;
    let mut states = url.query_pairs().filter(|(k, _)| k == "state");
    if states.next()?.1 != state || states.next().is_some() {
        return None;
    }
    if let Some((_, error)) = url.query_pairs().find(|(k, _)| k == "error") {
        let message = match error.as_ref() {
            "access_denied" => crate::localized_format!(
                "Google не дал доступ. Если вы не отменяли вход, проверьте, добавлен ли аккаунт в тестировщики Cibitube.",
                "Google denied access. If you did not cancel, check that your account is a Cibitube test user."
            ),
            "invalid_client" | "unauthorized_client" | "redirect_uri_mismatch" => configuration_error(),
            _ => sign_in_error(),
        };
        return Some(Err(message));
    }
    let mut codes = url.query_pairs().filter(|(k, _)| k == "code");
    let code = codes.next()?.1;
    if code.is_empty() || codes.next().is_some() {
        return None;
    }
    Some(Ok(code.into_owned()))
}

async fn wait_for_code(listener: TcpListener, state: &str) -> Result<String, String> {
    loop {
        let (mut stream, _) = listener.accept().await.map_err(|_| network_error())?;
        let mut line = String::new();
        let mut reader = BufReader::new((&mut stream).take(8192));
        if !matches!(
            tokio::time::timeout(Duration::from_secs(2), reader.read_line(&mut line)).await,
            Ok(Ok(_))
        ) || !line.ends_with('\n')
        {
            continue;
        }
        let result = callback(&line, state);
        let response = match result.as_ref() {
            Some(outcome) => {
                let message = if outcome.is_ok() {
                    crate::localized_format!(
                        "Вернитесь в Cibitube. Плеер завершает вход.",
                        "Return to Cibitube to finish signing in."
                    )
                } else {
                    crate::localized_format!(
                        "Вход не выполнен. Вернитесь в Cibitube.",
                        "Sign-in failed. Return to Cibitube."
                    )
                };
                format!("HTTP/1.1 200 OK\r\nContent-Type: text/plain; charset=utf-8\r\nCache-Control: no-store\r\nReferrer-Policy: no-referrer\r\nConnection: close\r\n\r\n{message}")
            }
            None => "HTTP/1.1 400 Bad Request\r\nConnection: close\r\n\r\n".to_owned(),
        };
        let _ = stream.write_all(response.as_bytes()).await;
        if let Some(result) = result {
            return result;
        }
    }
}

// Some Linux launchers do not exit until the browser tab closes. Accept the
// callback immediately instead of waiting for the launcher to return.
async fn browser_code(
    listener: TcpListener,
    state: String,
    launch: impl FnOnce() -> std::io::Result<()> + Send + 'static,
) -> Result<String, String> {
    let open = tokio::task::spawn_blocking(launch);
    let response = wait_for_code(listener, &state);
    tokio::pin!(response);
    let wait = async {
        tokio::select! {
            result = &mut response => result,
            result = open => {
                if !matches!(result, Ok(Ok(()))) {
                    return Err(crate::i18n::text("Не удалось открыть браузер по умолчанию.").to_owned());
                }
                response.await
            }
        }
    };
    tokio::time::timeout(Duration::from_secs(180), wait)
        .await
        .map_err(|_| crate::i18n::text("Время входа истекло. Попробуйте снова.").to_owned())?
}

async fn exchange(
    http: &reqwest::Client,
    client: &Client,
    fields: &[(&str, &str)],
) -> Result<Token, String> {
    let mut form = fields.to_vec();
    form.push(("client_id", &client.client_id));
    form.push(("client_secret", &client.client_secret));
    let res = http
        .post("https://oauth2.googleapis.com/token")
        .form(&form)
        .send()
        .await
        .map_err(|_| network_error())?;
    if !res.status().is_success() {
        let failure = res.json::<serde_json::Value>().await.unwrap_or_default();
        return Err(match failure["error"].as_str() {
            Some("invalid_client" | "unauthorized_client") => configuration_error(),
            _ => sign_in_error(),
        });
    }
    res.json().await.map_err(|_| sign_in_error())
}

pub(crate) async fn authorize(mode: LoginMode, slot: Option<String>) -> Result<Login, String> {
    let client = tokio::task::spawn_blocking(move || {
        if matches!(mode, LoginMode::CustomClient) {
            return pick_client();
        }
        if let Some(client) = slot
            .filter(|s| !s.is_empty())
            .and_then(|s| stored_credentials(&s).ok())
        {
            return Ok(client.client);
        }
        configured_client()
    })
    .await
    .map_err(|_| sign_in_error())??;
    let http = http()?;
    let listener = TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0))
        .await
        .map_err(|_| network_error())?;
    let redirect = format!(
        "http://{}/",
        listener.local_addr().map_err(|_| network_error())?
    );
    let state = random_string()?;
    let verifier = random_string()?;
    let url = authorization_url(&client, &redirect, &state, &verifier);
    let code = browser_code(listener, state, move || webbrowser::open(url.as_str())).await?;
    let mut token = exchange(
        &http,
        &client,
        &[
            ("grant_type", "authorization_code"),
            ("code", &code),
            ("redirect_uri", &redirect),
            ("code_verifier", &verifier),
        ],
    )
    .await?;
    let refresh_token = token
        .refresh_token
        .take()
        .filter(|s| !s.is_empty())
        .ok_or_else(sign_in_error)?;
    let session = Arc::new(Session {
        http,
        credentials: Credentials {
            client,
            refresh_token,
        },
        access: Mutex::new(Some(Access::new(token))),
    });
    let channel = session
        .page("channels", &[("part", "snippet"), ("mine", "true")])
        .await?;
    let item =
        channel.items.into_iter().next().ok_or_else(|| {
            crate::i18n::text("У выбранного аккаунта нет канала YouTube.").to_owned()
        })?;
    let profile = Profile {
        name: item.snippet.title,
        channel: item.id,
        slot: random_string()?,
    };
    Ok(Login { session, profile })
}

fn stored_credentials(slot: &str) -> Result<Credentials, String> {
    let secret = keyring::Entry::new(SERVICE, slot)
        .and_then(|e| e.get_secret())
        .map_err(|_| storage_error())?;
    serde_json::from_slice::<Credentials>(&secret).map_err(|_| storage_error())
}

pub(crate) async fn restore(profile: Profile) -> Result<Login, String> {
    let slot = profile.slot.clone();
    let credentials = tokio::task::spawn_blocking(move || stored_credentials(&slot))
        .await
        .map_err(|_| storage_error())??;
    let session = Arc::new(Session {
        http: http()?,
        credentials,
        access: Mutex::new(None),
    });
    session.access_token().await?;
    Ok(Login { session, profile })
}

pub(crate) fn forget(slot: String) {
    tokio::task::spawn_blocking(move || {
        let _ = keyring::Entry::new(SERVICE, &slot).and_then(|e| e.delete_credential());
    });
}

#[derive(Deserialize)]
struct Page {
    #[serde(default)]
    items: Vec<Item>,
}

#[derive(Deserialize)]
struct Item {
    id: String,
    snippet: Snippet,
}

#[derive(Deserialize)]
struct Snippet {
    title: String,
}

impl Session {
    pub fn save(&self, slot: &str) -> Result<(), String> {
        let secret = serde_json::to_vec(&self.credentials).map_err(|_| storage_error())?;
        keyring::Entry::new(SERVICE, slot)
            .and_then(|e| e.set_secret(&secret))
            .map_err(|_| storage_error())
    }

    pub(crate) async fn access_token(&self) -> Result<String, String> {
        let mut access = self.access.lock().await;
        if let Some(a) = access.as_ref().filter(|a| a.expiry > Instant::now()) {
            return Ok(a.token.clone());
        }
        let token = exchange(
            &self.http,
            &self.credentials.client,
            &[
                ("grant_type", "refresh_token"),
                ("refresh_token", &self.credentials.refresh_token),
            ],
        )
        .await?;
        let new = Access::new(token);
        let result = new.token.clone();
        *access = Some(new);
        Ok(result)
    }

    async fn page(&self, resource: &str, params: &[(&str, &str)]) -> Result<Page, String> {
        let token = self.access_token().await?;
        let res = self
            .http
            .get(format!("{API}{resource}"))
            .query(params)
            .bearer_auth(token)
            .send()
            .await
            .map_err(|_| network_error())?;
        match res.status().as_u16() {
            200 => res.json().await.map_err(|_|network_error()),
            401 => Err(sign_in_error()),
            403 => Err(crate::i18n::text("YouTube отказал в доступе. Проверьте YouTube Data API v3, разрешения и квоту проекта.").to_owned()),
            _ => Err(crate::i18n::text("Не удалось загрузить данные YouTube.").to_owned())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn desktop_config_requires_the_registered_application() {
        let config =
            serde_json::json!({"installed":{"client_id":DESKTOP_ID,"client_secret":"demo"}});
        let mut file = tempfile::NamedTempFile::new().unwrap();
        serde_json::to_writer(&mut file, &config).unwrap();
        let client = desktop_client(read_client(file.path()).unwrap()).unwrap();
        let url = authorization_url(&client, "http://127.0.0.1:1234/", "state", "verifier");
        assert!(url
            .query_pairs()
            .any(|(key, value)| key == "client_id" && value == DESKTOP_ID));
        assert!(!url.as_str().contains("demo"));
        let other = Client {
            client_id: "other.apps.googleusercontent.com".into(),
            ..client
        };
        assert!(desktop_client(other).is_err());
    }

    #[tokio::test]
    #[ignore = "requires permission to open a local loopback port"]
    async fn browser_callback_does_not_wait_for_browser_to_exit() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let (done, wait) = std::sync::mpsc::channel::<()>();
        let task = tokio::spawn(browser_code(listener, "ok".into(), move || {
            let _ = wait.recv_timeout(Duration::from_secs(5));
            Ok(())
        }));
        let mut socket = tokio::net::TcpStream::connect(addr).await.unwrap();
        socket
            .write_all(b"GET /?code=example&state=ok HTTP/1.1\r\nHost: localhost\r\n\r\n")
            .await
            .unwrap();
        let result = tokio::time::timeout(Duration::from_secs(2), task).await;
        drop(done);
        assert_eq!(result.unwrap().unwrap().unwrap(), "example");
        let mut reply = String::new();
        socket.read_to_string(&mut reply).await.unwrap();
        assert!(reply.contains("no-store") && !reply.contains("example"));
    }

    #[test]
    fn access_denied_does_not_echo_untrusted_details() {
        let err = callback(
            "GET /?error=access_denied&error_description=unsafe&state=ok HTTP/1.1",
            "ok",
        )
        .unwrap()
        .unwrap_err();
        assert!(!err.contains("unsafe"));
        assert_ne!(err, cancelled());
    }

    #[test]
    fn only_desktop_clients_are_accepted() {
        let config = serde_json::json!({"installed":{
            "client_id":"test.apps.googleusercontent.com",
            "client_secret":"demo", "auth_uri":"https://example.invalid"
        }});
        let client = client_from_json(&serde_json::to_vec(&config).unwrap()).unwrap();
        assert!(client_from_json(br#"{"web":{}}"#).is_err());
        assert!(client_from_json(b"not json").is_err());
        let verifier = random_string().unwrap();
        let state = random_string().unwrap();
        assert_ne!(verifier, state);
        let url = authorization_url(&client, "http://127.0.0.1:1234/", &state, &verifier);
        assert_eq!(url.host_str(), Some("accounts.google.com"));
        let query = url
            .query_pairs()
            .collect::<std::collections::HashMap<_, _>>();
        assert_eq!(query["scope"], SCOPE);
        assert_eq!(query["code_challenge_method"], "S256");
        assert_eq!(query["code_challenge"].len(), 43);
        assert_eq!(query["state"], state);
        assert_eq!(query["access_type"], "offline");
        assert!(!url.as_str().contains(&verifier));
        assert!(!url.as_str().contains("client_secret"));
    }

    #[test]
    fn only_one_matching_callback_is_accepted() {
        assert!(callback("GET /?code=ok&state=another HTTP/1.1", "abc").is_none());
        assert!(callback("GET /?code=ok&state=abc&state=abc HTTP/1.1", "abc").is_none());
        assert!(callback("GET /?code=ok&code=x&state=abc HTTP/1.1", "abc").is_none());
        assert!(callback("GET /?code=&state=abc HTTP/1.1", "abc").is_none());
        assert!(
            callback("GET /?error=access_denied&state=abc HTTP/1.1", "abc")
                .unwrap()
                .is_err()
        );
        assert_eq!(
            callback("GET /?code=a%2Bb%2Fc&state=abc HTTP/1.1", "abc")
                .unwrap()
                .unwrap(),
            "a+b/c"
        );
    }

    #[tokio::test]
    #[ignore = "requires permission to open a local loopback port"]
    async fn local_callback_ignores_noise_and_returns_code_once() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let task = tokio::spawn(wait_for_code(listener, "expected"));
        for (request, status) in [
            ("/favicon.ico", "400"),
            ("/?state=wrong&code=test", "400"),
            ("/?state=expected&code=sample", "200"),
        ] {
            let mut socket = tokio::net::TcpStream::connect(addr).await.unwrap();
            socket
                .write_all(format!("GET {request} HTTP/1.1\r\nHost: {addr}\r\n\r\n").as_bytes())
                .await
                .unwrap();
            let mut reply = String::new();
            socket.read_to_string(&mut reply).await.unwrap();
            assert!(reply.starts_with(&format!("HTTP/1.1 {status}")));
            assert!(!reply.contains("sample"));
        }
        assert_eq!(task.await.unwrap().unwrap(), "sample");
        // The listener must release its port. Connecting again can hit a local proxy.
        #[cfg(unix)]
        let _released = TcpListener::bind(addr).await.unwrap();
    }

    #[test]
    fn switching_accounts_isolates_the_fallback_and_hidden_playlists() {
        let mut settings = crate::settings::AppSettings::default();
        settings.google_cookie = "saved".to_string();
        settings.account_name = Some("previous".to_string());
        settings.set_youtube_playlist_hidden("PL1", true);
        settings.google_oauth = Some(Profile {
            name: "Google".into(),
            channel: "channel".into(),
            slot: String::new(),
        });
        assert_eq!(settings.active_name(), Some("Google"));
        assert!(settings.youtube_cookie().is_empty());
        assert!(!settings.youtube_playlist_hidden("PL1"));
        settings.set_youtube_playlist_hidden("PL2", true);
        assert!(serde_json::to_value(&settings)
            .unwrap()
            .get("google_oauth")
            .is_none());
        settings.google_oauth.as_mut().unwrap().slot = "slot".to_owned();
        let encoded = serde_json::to_value(&settings).unwrap();
        assert_eq!(encoded["google_oauth"].as_object().unwrap().len(), 3);
        settings.google_oauth = None;
        assert_eq!(settings.active_name(), Some("previous"));
        assert_eq!(settings.youtube_cookie(), "saved");
        assert!(settings.youtube_playlist_hidden("PL1"));
        assert!(!settings.youtube_playlist_hidden("PL2"));
    }
}
