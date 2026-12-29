use super::*;
use crate::discord::DiscordStatus;
use egui::{Rounding, Stroke};
impl MetrolistApp {
    pub(super) fn discord_settings(&mut self, ui: &mut Ui) {
        if ui
            .checkbox(
                &mut self.settings.discord_rpc_enabled,
                text("Отображать статус в Discord"),
            )
            .changed()
        {
            self.settings.save();
        }
        if self.settings.discord_rpc_enabled {
            let message = match self.discord.status() {
                DiscordStatus::Idle => text("Статус появится при воспроизведении трека.").into(),
                DiscordStatus::Connecting => text("Подключение к Discord…").into(),
                DiscordStatus::Unavailable => {
                    text("Нет ответа от настольного Discord. Проверь, что он запущен.").into()
                }
                DiscordStatus::Active => text("Discord принял статус.").into(),
                DiscordStatus::Rejected(code) => crate::localized_format!(
                    "Discord отклонил статус. Код {code}.",
                    "Discord rejected your activity. Code {code}."
                ),
            };
            ui.label(message);
        }

        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            ui.label(text("Тип активности:"));
            let types = [text("Слушает (Listening)"), text("Играет (Playing)")];
            for (idx, name) in types.iter().enumerate() {
                let is_sel = self.settings.discord_activity_type == idx;
                if ui.selectable_label(is_sel, *name).clicked() {
                    self.settings.discord_activity_type = idx;
                    self.settings.save();
                }
            }
        });

        ui.add_space(4.0);
        if ui
            .checkbox(
                &mut self.settings.discord_show_buttons,
                text("Отображать кнопку «Слушать в Cibitube» в профиле Discord"),
            )
            .changed()
        {
            self.settings.save();
        }
    }

    pub(super) fn storage_settings(&mut self, ui: &mut Ui) {
        let strings = crate::i18n::tr(&self.settings.ui_language);
        ui.label(text("Папка для сохранения треков:"));
        ui.horizontal_wrapped(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut self.settings.download_dir)
                    .desired_width((ui.available_width() - 150.0).max(100.0)),
            );
            if ui.button(text("Сохранить")).clicked() {
                self.settings.save();
                self.status_message = Some(text("Папка загрузки обновлена").to_string());
            }
        });

        ui.add_space(space::XS);
        let dir = self.settings.download_dir.clone();
        if ui
            .button(text("Открыть папку загрузок в файловом менеджере"))
            .clicked()
        {
            if let Err(error) = crate::local_media::open_folder(&dir) {
                self.status_message = Some(error);
            }
        }

        ui.add_space(8.0);
        ui.label(RichText::new(text("Опции умного загрузчика:")).strong());
        if ui
            .checkbox(
                &mut self.settings.download_embed_cover,
                strings.downloads_embed_cover,
            )
            .changed()
        {
            self.settings.save();
        }
        if ui
            .checkbox(
                &mut self.settings.download_save_cover_file,
                strings.downloads_save_cover_jpg,
            )
            .changed()
        {
            self.settings.save();
        }
        if ui
            .checkbox(
                &mut self.settings.download_save_lyrics_lrc,
                strings.downloads_save_lyrics_lrc,
            )
            .changed()
        {
            self.settings.save();
        }

        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            ui.label(text("Формат аудио:"));
            for fmt in ["mp3", "opus", "m4a", "flac"] {
                let is_sel = self.settings.download_audio_format == fmt;
                if ui.selectable_label(is_sel, fmt.to_uppercase()).clicked() {
                    self.settings.download_audio_format = fmt.to_string();
                    self.settings.save();
                }
            }
        });
    }

    pub(super) fn update_settings(&mut self, ui: &mut Ui) {
        let strings = crate::i18n::tr(&self.settings.ui_language);
        egui::CollapsingHeader::new(text("Что обновилось")).show(ui, |ui| {
            for note in include_str!("../../CHANGELOG.md")
                .lines()
                .skip_while(|line| !line.starts_with("## "))
                .skip(1)
                .filter(|line| line.starts_with("- "))
            {
                ui.label(format!("• {}", text(&note[2..])));
            }
        });
        let package_managed = crate::updater::Updater::package_managed();
        if package_managed {
            ui.label(crate::updater::Updater::package_update_message());
        }
        let cur_ver = crate::updater::Updater::CURRENT_VERSION;
        ui.label(
            RichText::new(crate::localized_format!(
                "Текущая версия Cibitube: v{}",
                "Current Cibitube version: v{}",
                cur_ver
            ))
            .size(13.0)
            .strong(),
        );
        ui.add_space(space::XS);

        ui.horizontal_wrapped(|ui| {
            let check_label = if cfg!(target_os = "linux") && !package_managed {
                text("Проверить и обновить")
            } else {
                strings.updater_check_btn
            };
            let check_btn = egui::Button::new(RichText::new(check_label).strong())
                .fill(self.theme.surface_high)
                .rounding(Rounding::same(shape::FIELD));
            if ui
                .add_enabled(
                    !self.is_checking_update && !self.is_applying_update,
                    check_btn,
                )
                .clicked()
            {
                self.is_checking_update = true;
                self.install_after_check = cfg!(target_os = "linux") && !package_managed;
                self.update_status = Some(text("Проверка новых релизов на GitHub...").to_string());
                let tx = self.event_tx.clone();
                tokio::spawn(async move {
                    let res = crate::updater::Updater::check_for_update().await;
                    let _ = tx.send(AppEvent::UpdateCheckResult(res));
                });
            }

            if ui
                .button(
                    RichText::new(strings.updater_open_releases)
                        .color(self.theme.on_surface_variant),
                )
                .clicked()
            {
                crate::updater::Updater::open_releases_page();
            }

            if self.is_checking_update && !self.theme.appearance.reduce_motion {
                ui.spinner();
            }
        });

        ui.add_space(space::XS);

        if let Some(info) = self.update_info.clone() {
            let frame = egui::Frame::none()
                .fill(self.theme.surface_container)
                .rounding(Rounding::same(shape::FIELD))
                .inner_margin(12.0)
                .stroke(Stroke::new(1.0_f32, self.theme.separator));

            frame.show(ui, |ui| {
        ui.label(RichText::new(crate::localized_format!("Доступна новая версия: {}!", "A new version is available: {}!", info.version)).size(15.0).strong().color(self.theme.primary));
        if !info.notes.is_empty() {
            ui.add_space(4.0);
            ui.label(RichText::new(&info.notes).size(13.0).color(self.theme.on_surface_variant));
        }
        ui.add_space(8.0);

        if package_managed {
            ui.label(crate::updater::Updater::package_update_message());
        } else if self.is_applying_update {
            ui.horizontal_wrapped(|ui| {
                if !self.theme.appearance.reduce_motion{ui.spinner();}
                ui.label(RichText::new(text("Скачивание и замена файла программы...")).color(self.theme.secondary));
            });
        } else if self.show_update_confirm {
            ui.label(RichText::new(text("Вы уверены, что хотите обновить приложение? Текущая версия будет автоматически заменена на новую.")).size(13.0).color(self.theme.error));
            ui.add_space(space::XS);
            ui.horizontal_wrapped(|ui| {
                let confirm_btn = egui::Button::new(RichText::new(text("Установить обновление")).strong().color(self.theme.on_primary))
                    .fill(self.theme.primary)
                    .rounding(Rounding::same(shape::FIELD));
                if ui.add(confirm_btn).clicked() {
                    self.begin_update(info.clone());
                }

                if ui.button(text("Отмена")).clicked() {
                    self.show_update_confirm = false;
                }
            });
        } else {
            let update_btn = egui::Button::new(RichText::new(crate::localized_format!("Скачать и обновить до {}", "Download and update to {}", info.version)).strong().color(self.theme.on_primary))
                .fill(self.theme.primary)
                .rounding(Rounding::same(shape::FIELD));
            if ui.add(update_btn).clicked() {
                self.show_update_confirm = true;
            }
        }
    });
        }

        if let Some(status) = &self.update_status {
            ui.add_space(space::XS);
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new(crate::i18n::message(status))
                        .size(13.0)
                        .color(self.theme.on_surface),
                );
                if status.contains("✓") || status.contains("успешно") {
                    let restart_btn = egui::Button::new(
                        RichText::new(text("Перезапустить Cibitube"))
                            .strong()
                            .color(self.theme.on_primary),
                    )
                    .fill(self.theme.primary)
                    .rounding(Rounding::same(shape::FIELD));
                    if ui.add(restart_btn).clicked() {
                        crate::updater::Updater::restart();
                    }
                }
            });
        }
    }

    pub(super) fn sync_settings(&mut self, ui: &mut Ui) {
        let strings = crate::i18n::tr(&self.settings.ui_language);
        let folder_path = std::path::Path::new(&self.settings.google_drive_sync_folder);
        let folder_exists = folder_path.exists();
        let sync_file_exists = folder_path
            .join(crate::sync::SyncManager::SYNC_FILE_NAME)
            .exists();

        ui::status(
            ui,
            if folder_exists {
                text("Папка синхронизации доступна")
            } else {
                text("Папка синхронизации ещё не создана на диске")
            },
            !folder_exists,
        );
        ui.label(text("Папка синхронизации:"));
        ui.horizontal_wrapped(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut self.settings.google_drive_sync_folder)
                    .desired_width((ui.available_width() - 136.).max(100.)),
            );
            if ui.button(text("Сохранить")).clicked() {
                self.settings.save();
                self.sync_status_message = Some(text("Папка синхронизации сохранена").to_string());
            }
        });

        ui.add_space(8.0);
        ui.horizontal_wrapped(|ui| {
            let push_btn = egui::Button::new(
                RichText::new(strings.sync_push_btn)
                    .strong()
                    .color(self.theme.on_primary),
            )
            .fill(self.theme.primary)
            .rounding(Rounding::same(shape::FIELD));
            if ui.add(push_btn).clicked() {
                let info = self
                    .player
                    .info
                    .lock()
                    .map(|info| info.clone())
                    .unwrap_or_default();
                self.pending_sync_save = Some(self.trigger_auto_sync(&info));
                self.sync_status_message = Some(text("Сохраняется состояние…").into());
            }

            let pull_btn = egui::Button::new(RichText::new(strings.sync_pull_btn).strong())
                .fill(self.theme.surface_high)
                .rounding(Rounding::same(shape::FIELD));
            if ui.add(pull_btn).clicked() {
                if let Some(state) =
                    crate::sync::SyncManager::load_state(&self.settings.google_drive_sync_folder)
                {
                    let title = state.title.clone();
                    self.restore_session(state, true);
                    self.sync_status_message = Some(if title.is_empty() {
                        text("Загружена пустая очередь.").into()
                    } else {
                        crate::localized_format!("Загружается «{title}»…", "Loading “{title}”…")
                    });
                } else {
                    self.sync_status_message = Some(crate::localized_format!(
                        "Файл {} не найден в указанной папке",
                        "File {} was not found in the selected folder",
                        crate::sync::SyncManager::SYNC_FILE_NAME
                    ));
                }
            }
        });

        if let Some(msg) = &self.sync_status_message {
            ui.add_space(space::XS);
            ui.label(
                RichText::new(crate::i18n::message(msg))
                    .size(13.0)
                    .color(self.theme.on_surface),
            );
        }

        ui.add_space(10.0);

        // Инструкция по настройке синхронизации (CollapsingHeader)
        egui::CollapsingHeader::new(RichText::new(strings.sync_guide_title).size(14.0).strong())
                            .default_open(!sync_file_exists)
                            .show(ui, |ui| {
                                ui.add_space(4.0);
                                ui.label(RichText::new(strings.sync_guide_body).size(13.0).color(self.theme.on_surface_variant));
                                ui.add_space(space::XS);
                                if ui.button(RichText::new(strings.sync_guide_docs_btn).strong()).clicked() {
                                    let _ = std::process::Command::new("xdg-open")
                                        .arg("https://github.com/Cibitka/Cibitube/blob/main/docs/GOOGLE_DRIVE_SYNC_SETUP.md")
                                        .spawn();
                                }
                            });
    }

    pub(super) fn support_settings(&mut self, ui: &mut Ui) {
        let strings = crate::i18n::tr(&self.settings.ui_language);
        ui.label(RichText::new(strings.donate_title).font(ui::heading(16.)));
        ui.add_space(4.0);
        ui.label(
            RichText::new(strings.donate_subtitle)
                .size(13.0)
                .color(self.theme.on_surface_variant),
        );
        ui.add_space(8.0);
        ui.vertical(|ui| {
            let boosty_btn = egui::Button::new(
                RichText::new(strings.donate_boosty_btn)
                    .strong()
                    .color(self.theme.on_primary),
            )
            .fill(self.theme.primary)
            .rounding(Rounding::same(shape::FIELD));
            if ui.add(boosty_btn).clicked() {
                crate::donate::open_boosty_donate();
            }

            let ton_btn = egui::Button::new(
                RichText::new(strings.donate_copy_ton_btn)
                    .strong()
                    .color(self.theme.on_primary),
            )
            .fill(self.theme.primary)
            .rounding(Rounding::same(shape::FIELD));
            if ui.add(ton_btn).clicked() {
                let conf = crate::donate::DonateConfig::default();
                ui.output_mut(|o| o.copied_text = conf.ton_usdt_wallet.to_string());
                self.status_message =
                    Some(text("TON/USDT адрес скопирован в буфер обмена!").to_string());
            }
        });
    }
}
