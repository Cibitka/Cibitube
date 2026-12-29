//! Pick an audio source without rewriting playlist IDs, likes or lyric offsets.
use crate::{innertube::InnertubeClient, models::Track, settings::AppSettings};
use serde_json::Value;
use std::{collections::HashMap, sync::Arc, time::Duration};
use tokio::sync::oneshot;

fn title(value: &str) -> String {
    let lower = value.trim().to_lowercase();
    for suffix in [
        " (clean)",
        " [clean]",
        " (clean version)",
        " (explicit)",
        " [explicit]",
        " (explicit version)",
    ] {
        if let Some(base) = lower.strip_suffix(suffix) {
            return base.trim().to_owned();
        }
    }
    lower
}

fn artist(value: &str) -> String {
    let lower = value.trim().to_lowercase();
    lower
        .strip_suffix(" - topic")
        .or_else(|| lower.strip_suffix(" – тема"))
        .or_else(|| lower.strip_suffix(" - тема"))
        .unwrap_or(&lower)
        .to_owned()
}

pub(crate) fn query(track: &Track) -> String {
    format!("{} {}", artist(&track.artist), title(&track.title))
}

fn version_marker(text: &str) -> bool {
    text.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .any(|word| {
            matches!(
                word,
                "remix"
                    | "ремикс"
                    | "cover"
                    | "кавер"
                    | "live"
                    | "лайв"
                    | "концерт"
                    | "караоке"
                    | "karaoke"
                    | "slowed"
                    | "sped"
                    | "speedup"
                    | "nightcore"
                    | "instrumental"
                    | "инструментал"
                    | "acoustic"
                    | "акустика"
            )
        })
}

// Stable sorting retains YouTube's relevance order within each group. Explicit
// version requests (e.g. "live") must not be overridden by the preference.
pub(crate) fn rank_originals(query: &str, rows: &mut [(Track, &Value)]) {
    if version_marker(query) {
        return;
    }
    rows.sort_by_cached_key(|(track, row)| {
        if !available(row) {
            return 3;
        }
        if version_marker(&track.title) {
            return 2;
        }
        let studio = [
            "/overlay/musicItemThumbnailOverlayRenderer/content/musicPlayButtonRenderer/playNavigationEndpoint/watchEndpoint",
            "/navigationEndpoint/watchEndpoint",
            "/title/runs/0/navigationEndpoint/watchEndpoint",
            "/flexColumns/0/musicResponsiveListItemFlexColumnRenderer/text/runs/0/navigationEndpoint/watchEndpoint",
        ]
        .iter()
        .filter_map(|path| row.pointer(path))
        .any(|watch| {
            watch["watchEndpointMusicSupportedConfigs"]["watchEndpointMusicConfig"]["musicVideoType"]
                == "MUSIC_VIDEO_TYPE_ATV"
        });
        if studio { 0 } else { 1 }
    });
}

fn duration(track: &Track) -> Option<u32> {
    let mut total = 0u32;
    let parts = track.duration_text.trim().split(':');
    if !(2..=3).contains(&parts.clone().count()) {
        return None;
    }
    for (index, part) in parts.enumerate() {
        let n = part.parse::<u32>().ok()?;
        if index > 0 && n >= 60 {
            return None;
        }
        total = total.checked_mul(60)?.checked_add(n)?;
    }
    (total > 0).then_some(total)
}

fn available(row: &Value) -> bool {
    !(row["isPlayable"] == false
        || row["isAgeRestricted"] == true
        || row["isRestricted"] == true
        || row["isDisabled"] == true
        || row["musicItemRendererDisplayPolicy"] == "MUSIC_ITEM_RENDERER_DISPLAY_POLICY_GREY_OUT"
        || row.pointer(
            "/overlay/musicItemThumbnailOverlayRenderer/content/musicPlayButtonRenderer/isDisabled",
        ) == Some(&Value::Bool(true)))
}

fn available_explicit(row: &Value) -> bool {
    available(row)
        && ["badges", "subtitleBadges"].iter().any(|key| {
            row[*key].as_array().is_some_and(|badges| {
                badges.iter().any(|badge| {
                    badge
                        .pointer("/musicInlineBadgeRenderer/icon/iconType")
                        .and_then(Value::as_str)
                        == Some("MUSIC_EXPLICIT_BADGE")
                })
            })
        })
}

pub(crate) fn select(source: &Track, rows: &[(Track, &Value)]) -> Option<String> {
    let original = rows.iter().find(|(t, _)| t.id == source.id);
    if original.is_some_and(|(_, row)| !available(row) || available_explicit(row)) {
        return None;
    }
    let length = duration(source).or_else(|| duration(&original?.0))?;
    let name = title(&source.title);
    let performer = artist(&source.artist);
    if name.is_empty()
        || matches!(
            performer.as_str(),
            "" | "неизвестный исполнитель" | "неизвестный" | "unknown" | "unknown artist"
        )
    {
        return None;
    }
    rows.iter()
        .filter_map(|(track, row)| {
            if track.id == source.id
                || track.id.is_empty()
                || !available_explicit(row)
                || title(&track.title) != name
                || artist(&track.artist) != performer
            {
                return None;
            }
            let diff = duration(track)?.abs_diff(length);
            (diff <= 2).then_some((diff, &track.id))
        })
        .min_by_key(|(diff, _)| *diff)
        .map(|(_, id)| id.clone())
}

#[derive(PartialEq, Eq)]
struct Scope {
    country: String,
    user: usize,
    account: Option<String>,
    generation: u64,
}

impl Scope {
    fn new(settings: &AppSettings, generation: u64) -> Self {
        Self {
            country: settings.content_country.clone(),
            user: settings.auth_user_index,
            account: settings.active_name().map(str::to_owned),
            generation,
        }
    }
}

struct Pending {
    id: String,
    result: oneshot::Receiver<Option<String>>,
}

#[derive(Default)]
pub(crate) struct Picker {
    ctx: eframe::egui::Context,
    scope: Option<Scope>,
    cache: HashMap<String, String>,
    pending: Option<Pending>,
}

impl Picker {
    pub fn new(ctx: eframe::egui::Context) -> Self {
        Self {
            ctx,
            ..Default::default()
        }
    }

    pub fn is_pending(&self) -> bool {
        self.pending.is_some()
    }

    pub fn cancel(&mut self) {
        // Dropping the receiver also cancels the HTTP request, even on A -> B -> A.
        self.pending = None;
    }

    pub fn forget(&mut self, id: &str) {
        self.cache.remove(id);
    }

    // None means a lookup is pending. Never send local file metadata to search.
    pub fn start(
        &mut self,
        track: &Track,
        settings: &AppSettings,
        generation: u64,
        client: Arc<InnertubeClient>,
    ) -> Option<String> {
        if !settings.prefer_explicit
            || track.id.starts_with("local:")
            || track.artist.trim().is_empty()
            || track.title.trim().is_empty()
        {
            return Some(track.id.clone());
        }
        let scope = Scope::new(settings, generation);
        if self.scope.as_ref() != Some(&scope) {
            self.cache.clear();
            self.scope = Some(scope);
        }
        if let Some(id) = self.cache.get(&track.id) {
            return Some(id.clone());
        }
        let (mut tx, result) = oneshot::channel();
        self.pending = Some(Pending {
            id: track.id.clone(),
            result,
        });
        let source = track.clone();
        let country = settings.content_country.clone();
        let auth = settings.auth_user_index;
        let cookie = settings.youtube_cookie().to_owned();
        let ctx = self.ctx.clone();
        tokio::spawn(async move {
            let lookup = client.preferred_edition(&source, &country, &cookie, auth);
            tokio::select! {
                _ = tx.closed() => (),
                res = tokio::time::timeout(Duration::from_secs(2), lookup) => {
                    let _ = tx.send(res.ok().and_then(Result::ok).flatten());
                    ctx.request_repaint();
                }
            }
        });
        None
    }

    pub fn poll(&mut self, settings: &AppSettings, generation: u64) -> Option<(String, String)> {
        let pending = self.pending.as_mut()?;
        let selected = if settings.prefer_explicit
            && self.scope.as_ref() == Some(&Scope::new(settings, generation))
        {
            match pending.result.try_recv() {
                Ok(selected) => selected,
                Err(oneshot::error::TryRecvError::Empty) => return None,
                Err(oneshot::error::TryRecvError::Closed) => None,
            }
        } else {
            None
        };
        let id = self.pending.take()?.id;
        if let Some(alternate) = selected {
            if self.cache.len() >= 256 {
                self.cache.clear();
            }
            self.cache.insert(id.clone(), alternate.clone());
            Some((id, alternate))
        } else {
            Some((id.clone(), id))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn song(id: &str, name: &str, time: &str) -> Track {
        Track {
            id: id.into(),
            title: name.into(),
            artist: "Проверка".into(),
            duration_text: time.into(),
            thumbnail_url: None,
        }
    }

    fn badge() -> Value {
        json!({"badges":[{"musicInlineBadgeRenderer":{"icon":{"iconType":"MUSIC_EXPLICIT_BADGE"}}}]})
    }

    #[test]
    fn original_search_order_is_stable_and_respects_the_query() {
        let studio = json!({"navigationEndpoint":{"watchEndpoint":{"watchEndpointMusicSupportedConfigs":{"watchEndpointMusicConfig":{"musicVideoType":"MUSIC_VIDEO_TYPE_ATV"}}}}});
        let mut rows = vec![
            (song("r", "Test (Remix)", "2:33"), &studio),
            (song("u", "Test", "2:40"), &Value::Null),
            (song("a", "Test", "2:36"), &studio),
            (song("c", "Test [КАВЕР]", "2:35"), &Value::Null),
            (song("b", "Test", "2:33"), &studio),
        ];
        let before = rows.clone();
        rank_originals("Test Remix", &mut rows);
        assert_eq!(rows, before);
        rank_originals("Test", &mut rows);
        assert_eq!(
            rows.iter()
                .map(|(track, _)| track.id.as_str())
                .collect::<Vec<_>>(),
            ["a", "b", "u", "r", "c"]
        );
    }

    #[test]
    fn closest_version_must_match_artist_name_and_badge() {
        let source = song("a", "Тест (Clean)", "3:15");
        let explicit = badge();
        let other = Track {
            artist: "Другой".into(),
            ..song("b", "Тест", "3:15")
        };
        let mut rows = vec![
            (other, &explicit),
            (song("c", "Тест (live)", "3:15"), &explicit),
            (song("d", "Тест", "3:15"), &Value::Null),
            (song("e", "Тест", "3:18"), &explicit),
            (song("f", "Тест", ""), &explicit),
        ];
        assert_eq!(select(&source, &rows), None);
        rows.push((song("g", "Тест", "3:13"), &explicit));
        rows.push((song("h", "ТЕСТ [Explicit]", "3:14"), &explicit));
        assert_eq!(select(&source, &rows).as_deref(), Some("h"));
        rows.push((source.clone(), &explicit));
        assert_eq!(select(&source, &rows), None);
    }

    #[test]
    fn unknown_length_requires_the_source_in_search_results() {
        let source = song("a", "Sun", "");
        let marker = badge();
        let mut rows = vec![(song("b", "Sun", "2:34"), &marker)];
        assert_eq!(select(&source, &rows), None);
        rows.push((song("a", "Sun", "2:35"), &Value::Null));
        assert_eq!(select(&source, &rows).as_deref(), Some("b"));
    }

    #[test]
    fn unavailable_or_restricted_results_do_not_qualify() {
        for key in [
            "isDisabled",
            "isRestricted",
            "isAgeRestricted",
            "isPlayable",
        ] {
            let mut row = badge();
            row[key] = Value::Bool(key != "isPlayable");
            assert!(!available_explicit(&row));
        }
        let mut row = badge();
        row["musicItemRendererDisplayPolicy"] =
            json!("MUSIC_ITEM_RENDERER_DISPLAY_POLICY_GREY_OUT");
        assert!(!available_explicit(&row));
    }

    #[test]
    fn stale_results_are_not_used_after_stop_account_change_or_disabling() {
        let mut settings = AppSettings::default();
        settings.prefer_explicit = true;
        let mut picker = Picker {
            scope: Some(Scope::new(&settings, 1)),
            ..Default::default()
        };
        let pending = || {
            let (tx, result) = oneshot::channel();
            tx.send(Some("b".into())).unwrap();
            Pending {
                id: "a".into(),
                result,
            }
        };
        picker.pending = Some(pending());
        picker.cancel();
        assert_eq!(picker.poll(&settings, 1), None);
        picker.pending = Some(pending());
        assert_eq!(picker.poll(&settings, 2), Some(("a".into(), "a".into())));
        picker.pending = Some(pending());
        settings.prefer_explicit = false;
        assert_eq!(picker.poll(&settings, 1), Some(("a".into(), "a".into())));
        assert!(picker.cache.is_empty());
        settings.prefer_explicit = true;
        picker.pending = Some(pending());
        assert_eq!(picker.poll(&settings, 1), Some(("a".into(), "b".into())));
        let client = Arc::new(InnertubeClient::new());
        assert_eq!(
            picker
                .start(&song("a", "Test", "1:00"), &settings, 1, client.clone())
                .as_deref(),
            Some("b")
        );
        picker.forget("a");
        assert!(picker.cache.is_empty());
        assert_eq!(
            picker
                .start(&song("local:a", "Test", "1:00"), &settings, 1, client)
                .as_deref(),
            Some("local:a")
        );
    }
}
