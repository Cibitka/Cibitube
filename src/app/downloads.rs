use super::*;
use crate::{
    i18n::text,
    theme::space,
    ui::{self, Icon},
};
use egui::Ui;

impl MetrolistApp {
    pub(super) fn render_downloads_tab(&mut self, ui: &mut Ui) {
        let has_files = !self.library.downloaded_tracks.is_empty();
        ui.horizontal_wrapped(|ui| {
            ui::title(ui, text("Локальные загрузки"));
            if has_files {
                if ui::icon(ui, Icon::ListPlay, text("Слушать всё")).clicked() {
                    self.play_downloads(false);
                }
                if ui::icon(ui, Icon::Shuffle, text("Перемешать")).clicked() {
                    self.play_downloads(true);
                }
            }
        });
        ui.horizontal_wrapped(|ui|{
            if ui.button(crate::i18n::text("Открыть папку")).clicked() {
                if let Err(error) = crate::local_media::open_folder(&self.settings.download_dir) {
                    self.status_message = Some(error);
                }
            }
            if ui::action(ui,text("Добавить свой трек"),!has_files).clicked() {
                let tx = self.event_tx.clone();
                std::thread::spawn(move || {
                    let result = crate::local_media::pick_file(
                        crate::i18n::text("Добавить свой трек"),
                        crate::i18n::text("Аудиофайлы | *.mp3 *.flac *.ogg *.opus *.wav *.m4a *.aac *.aiff *.webm"),
                    );
                    let _ = tx.send(AppEvent::LocalAudioSelected(result));
                });
            }
            if ui::icon(ui,Icon::Clock,text("Журнал загрузок")).clicked() {
                self.download_log_open = true;
            }
        });
        for file in ui.input(|input| input.raw.dropped_files.clone()) {
            if let Some(path) = file.path {
                if crate::local_media::is_audio(&path) {
                    self.import_local_audio(&path);
                } else if crate::local_media::is_lyrics(&path) {
                    if let Some(id) = self.current_track().map(|track| track.id.clone()) {
                        self.attach_local_lyrics(&id, path);
                    } else {
                        self.status_message = Some(
                            crate::i18n::text("Сначала выберите трек для текста песни.").into(),
                        );
                    }
                }
            }
        }

        ui.add_space(space::SM);
        if self
            .downloads
            .iter()
            .any(|(_, s)| matches!(s, DownloadState::Active { .. } | DownloadState::Queued))
        {
            egui::ScrollArea::vertical()
                .id_salt("transfer-state")
                .max_height((ui.available_height() * 0.43).max(85.))
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    self.transfers(ui);
                });
            ui.separator();
        }
        let imported = self.settings.show_uploaded_playlist;
        let saved = self.settings.show_cached_playlist;
        if !imported && self.download_filter == Collection::Imported
            || !saved && self.download_filter == Collection::Saved
        {
            self.download_filter = Collection::Downloads;
        }
        if imported || saved {
            ui.horizontal_wrapped(|ui| {
                ui.selectable_value(
                    &mut self.download_filter,
                    Collection::Downloads,
                    text("Все"),
                );
                if saved {
                    ui.selectable_value(
                        &mut self.download_filter,
                        Collection::Saved,
                        text("Сохранено из сети"),
                    );
                }
                if imported {
                    ui.selectable_value(
                        &mut self.download_filter,
                        Collection::Imported,
                        text("С диска"),
                    );
                }
            });
        }
        self.show_tracks(ui, self.download_filter);
    }
    fn transfers(&mut self, ui: &mut Ui) {
        let mut cancel_download = None;
        if let Some((
            track,
            DownloadState::Active {
                attempt,
                percent,
                speed,
                processing,
            },
        )) = self
            .downloads
            .iter()
            .find(|(_, state)| matches!(state, DownloadState::Active { .. }))
        {
            ui.heading(crate::i18n::text("Сейчас скачивается"));
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(format!("{} — {}", track.title, track.artist)).strong());
                if ui.button(crate::i18n::text("Отменить")).clicked() {
                    cancel_download = Some(track.id.clone());
                }
            });
            let progress = if *processing {
                crate::i18n::text("Подготовка файлов").to_owned()
            } else {
                let mut progress = crate::localized_format!(
                    "{percent:.1}% · попытка {attempt}/3",
                    "{percent:.1}% · attempt {attempt}/3"
                );
                if let Some(speed) = speed {
                    if *speed >= 1_048_576.0 {
                        progress.push_str(&crate::localized_format!(
                            " · {:.1} МБ/с",
                            " · {:.1} MB/s",
                            speed / 1_048_576.0
                        ));
                    } else {
                        progress.push_str(&crate::localized_format!(
                            " · {:.1} КБ/с",
                            " · {:.1} KB/s",
                            speed / 1024.0
                        ));
                    }
                }
                progress
            };
            ui.add(egui::ProgressBar::new(*percent / 100.0).text(progress));
            ui.add_space(8.0);
        }

        let mut queued = self
            .downloads
            .iter()
            .filter(|(_, state)| matches!(state, DownloadState::Queued))
            .peekable();
        if queued.peek().is_some() {
            ui.heading(text("Очередь скачивания"));
            egui::ScrollArea::vertical()
                .id_salt("download_queue")
                .max_height(160.0)
                .show(ui, |ui| {
                    for (track, _) in queued {
                        ui.horizontal_wrapped(|ui| {
                            ui.label(format!("{} — {}", track.title, track.artist));
                            if ui
                                .small_button(crate::i18n::text("Убрать из загрузок"))
                                .clicked()
                            {
                                cancel_download = Some(track.id.clone());
                            }
                        });
                    }
                });
        }
        if let Some(id) = cancel_download {
            self.cancel_download(&id);
        }
    }
}
