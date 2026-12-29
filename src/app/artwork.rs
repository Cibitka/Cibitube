//! Share file matching between playback and the asynchronous artwork probe.
use super::*;
use std::path::{Path, PathBuf};

fn locate(
    track: &Track,
    linked: Option<&PathBuf>,
    dir: &Path,
    legacy: impl FnOnce() -> Vec<String>,
) -> Option<PathBuf> {
    if let Some(path) = linked.filter(|path| path.is_file()) {
        return Some(path.clone());
    }
    if track.id.starts_with("local:") || !dir.is_dir() {
        return None;
    }
    let file_for = |name: &str| {
        [
            "mp3", "m4a", "opus", "flac", "webm", "wav", "ogg", "aac", "aiff",
        ]
        .into_iter()
        .map(|ext| dir.join(format!("{name}.{ext}")))
        .find(|file| file.is_file())
    };
    file_for(&Downloader::track_basename(track))
        .or_else(|| legacy().iter().find_map(|name| file_for(name)))
}

impl MetrolistApp {
    /// Use the same fallback while loading and after a failed image request.
    /// The small list keeps a single glyph. Only large covers have room for grooves.
    pub(super) fn fallback_cover(ui: &egui::Ui, rect: Rect, rounding: Rounding) {
        let t = crate::theme::Theme::of(ui);
        let painter = ui.painter();
        let size = rect.width();
        let center = rect.center();
        painter.rect_filled(rect, rounding, t.surface_high);
        if size < 88. {
            crate::ui::Icon::Music.paint(painter, center, size * 0.5, t.secondary);
            return;
        }
        painter.circle_filled(center, size * 0.41, t.surface_low);
        let groove = crate::theme::mix(t.surface_low, t.outline, 0.29);
        for ring in [0.23, 0.26, 0.32, 0.35, 0.38] {
            painter.circle_stroke(center, size * ring, Stroke::new(1.0_f32, groove));
        }
        painter.circle_filled(center, size * 0.17, t.primary_container);
        Self::draw_vector_logo(painter, rect.shrink(size * 0.406), t.on_primary_container);
    }

    fn legacy_names(&self, track: &Track) -> Vec<String> {
        let downloads = &self.library.downloaded_tracks;
        if !downloads.iter().any(|entry| entry.id == track.id) {
            return vec![];
        }
        let title = format!("{} - {}", track.artist, track.title);
        [
            Downloader::download_basename(&title),
            Downloader::sanitize_filename(&title),
        ]
        .into_iter()
        .filter(|name| {
            !downloads.iter().any(|other| {
                let other_title = format!("{} - {}", other.artist, other.title);
                other.id != track.id
                    && (Downloader::download_basename(&other_title) == *name
                        || Downloader::sanitize_filename(&other_title) == *name)
            })
        })
        .collect()
    }

    pub(super) fn find_local_track_file(&self, track: &Track) -> Option<PathBuf> {
        locate(
            track,
            self.library.local_audio.get(&track.id),
            Path::new(&self.settings.download_dir),
            || self.legacy_names(track),
        )
    }

    pub(super) fn local_art(
        &self,
        ctx: &egui::Context,
        track: &Track,
    ) -> (Option<bool>, Option<String>) {
        let linked = self.library.local_audio.get(&track.id);
        let dir = &self.settings.download_dir;
        let id = egui::Id::new((
            &track.id,
            &track.artist,
            &track.title,
            linked,
            dir,
            self.library.downloaded_tracks.len(),
        ));
        let side = if self.current_track().is_some_and(|t| t.id == track.id) {
            640
        } else {
            256
        };
        self.cover_loader.local(ctx, id, side, |retry| {
            let legacy = if !track.id.starts_with("local:") && (linked.is_none() || retry) {
                self.legacy_names(track)
            } else {
                vec![]
            };
            let (track, linked, dir) = (track.clone(), linked.cloned(), PathBuf::from(dir));
            move || locate(&track, linked.as_ref(), &dir, || legacy)
        })
    }

    pub(super) fn track_cover(
        &self,
        ctx: &egui::Context,
        track: &Track,
    ) -> Option<egui::Image<'static>> {
        let (found, uri) = self.local_art(ctx, track);
        uri.or_else(|| {
            // A linked local file may have the very same sidecar in its queue
            // metadata. Wait for the probe before starting a second file loader.
            track
                .thumbnail_url
                .as_ref()
                .filter(|url| found.is_some() || !url.starts_with("file://"))
                .cloned()
        })
        .map(egui::Image::new)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn explicit_links_win_and_local_ids_never_match_unrelated_downloads() {
        let dir = tempfile::tempdir().unwrap();
        let mut track = Track {
            id: "local:qa".into(),
            artist: "A".into(),
            title: "Test".into(),
            duration_text: String::new(),
            thumbnail_url: None,
        };
        let linked = dir.path().join("import.flac");
        let download = dir.path().join("legacy.opus");
        std::fs::write(&download, []).unwrap();
        let legacy = || vec!["legacy".to_string()];
        assert_eq!(locate(&track, Some(&linked), dir.path(), legacy), None);
        track.id = "remote".into();
        assert_eq!(
            locate(&track, Some(&linked), dir.path(), legacy),
            Some(download)
        );
        std::fs::write(&linked, []).unwrap();
        assert_eq!(
            locate(&track, Some(&linked), dir.path(), || unreachable!()),
            Some(linked)
        );
    }
}
