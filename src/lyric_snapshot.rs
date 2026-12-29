use crate::models::{Lyrics, Track};
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub(crate) struct LyricsSnapshot {
    pub track_id: String,
    pub title: String,
    pub artist: String,
    pub playing: bool,
    pub position_secs: f64,
    pub duration_secs: f64,
    pub english: bool,
    pub revision: u64,
    pub synced: bool,
    pub available: bool,
    pub active: Option<usize>,
    pub lines: Option<Vec<String>>,
}

pub(crate) struct Playback<'a> {
    pub track: Option<&'a Track>,
    pub playing: bool,
    pub position_secs: f64,
    pub duration_secs: f64,
    pub offset: i64,
}
impl Playback<'_> {
    pub fn snapshot(
        self,
        owner: Option<&str>,
        lyrics: Option<&Lyrics>,
        revision: u64,
        known_track: &str,
        known_revision: u64,
    ) -> LyricsSnapshot {
        let Self {
            track,
            playing,
            position_secs,
            duration_secs,
            offset,
        } = self;
        let position_ms = (position_secs * 1000.0) as i64;
        let track_id = track.map_or("", |track| track.id.as_str());
        let lyrics = lyrics.filter(|_| owner == Some(track_id));
        let synced = lyrics.as_ref().is_some_and(|lyrics| lyrics.is_synced);
        let position_ms = position_ms.saturating_add(offset).max(0) as u64;
        let active = lyrics.as_ref().filter(|_| synced).and_then(|lyrics| {
            lyrics
                .lines
                .iter()
                .rposition(|line| line.start_ms <= position_ms)
        });
        let changed = known_track != track_id || known_revision != revision;
        let lines = changed.then(|| {
            lyrics.as_ref().map_or_else(Vec::new, |lyrics| {
                if lyrics.lines.is_empty() {
                    lyrics.plain.lines().map(str::to_owned).collect()
                } else {
                    lyrics.lines.iter().map(|line| line.text.clone()).collect()
                }
            })
        });
        LyricsSnapshot {
            track_id: track_id.to_owned(),
            title: track.map_or_else(String::new, |track| track.title.clone()),
            artist: track.map_or_else(String::new, |track| track.artist.clone()),
            playing,
            position_secs,
            duration_secs,
            english: crate::i18n::is_english(),
            revision,
            synced,
            available: lyrics
                .as_ref()
                .is_some_and(|lyrics| !lyrics.lines.is_empty() || !lyrics.plain.trim().is_empty()),
            active,
            lines,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::LyricsLine;

    #[test]
    fn terminal_uses_matching_track_offset_and_revision() {
        let lyrics = Lyrics {
            is_synced: true,
            lines: vec![LyricsLine {
                start_ms: 2000,
                text: "проверка".into(),
                ..Default::default()
            }],
            ..Default::default()
        };
        let playback = || Playback {
            track: None,
            playing: true,
            position_secs: 1.75,
            duration_secs: 30.,
            offset: 250,
        };
        let now = playback().snapshot(Some(""), Some(&lyrics), 42, "", 41);
        assert_eq!(now.active, Some(0));
        assert_eq!(now.lines.unwrap(), vec!["проверка"]);
        assert!(playback()
            .snapshot(Some(""), Some(&lyrics), 42, "", 42)
            .lines
            .is_none());
        let stale = playback().snapshot(Some("previous"), Some(&lyrics), 42, "previous", 41);
        assert!(!stale.available);
        assert_eq!(stale.active, None);
    }
}
