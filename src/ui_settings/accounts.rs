use super::*;
use crate::browser_auth::BrowserAuth;
use crate::google_oauth::LoginMode;
fn sign_in_browser() -> &'static str {
    static NAME: std::sync::LazyLock<&str> = std::sync::LazyLock::new(|| {
        if BrowserAuth::cibifox_profile().is_some() {
            "Cibifox"
        } else {
            "Firefox"
        }
    });
    *NAME
}

impl MetrolistApp {
    fn google_login_ui(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let linked = self.settings.google_oauth.is_some();
        if let Some(profile) = &self.settings.google_oauth {
            ui.label(RichText::new(format!("Google · {}", profile.name)).strong());
        }
        ui.label(crate::localized_format!(
            "Плейлисты YouTube Music доступны для чтения. Для редактирования нужен запасной вход.",
            "YouTube Music playlists are read-only. Use fallback sign-in for editing."
        ));
        if self.google_pending.is_some() {
            ui.horizontal_wrapped(|ui| {
                if !self.theme.appearance.reduce_motion {
                    ui.spinner();
                }
                ui.label(crate::localized_format!(
                    "Подключаю аккаунт Google… Если открылся браузер, подтвердите вход.",
                    "Connecting to Google… If a browser opens, confirm sign-in there."
                ));
                if ui
                    .button(crate::localized_format!("Отменить", "Cancel"))
                    .clicked()
                {
                    self.cancel_google_login();
                }
            });
            return;
        }
        ui.add_space(6.0);
        for profile in self.settings.other_google_accounts.clone() {
            if ui
                .button(format!(
                    "{} · {}",
                    crate::localized_format!("Переключиться", "Switch account"),
                    profile.name
                ))
                .clicked()
            {
                self.login_with_profile(LoginMode::Restore, Some(profile), ctx);
            }
        }
        ui.horizontal_wrapped(|ui| {
            let text = if linked {
                crate::localized_format!("Добавить аккаунт Google", "Add Google account")
            } else {
                crate::localized_format!("Войти через Google", "Sign in with Google")
            };
            if ui::action(ui, &text, true).clicked() {
                self.start_google_login(LoginMode::Browser, ctx);
            }
            if linked {
                if self.oauth.is_none()
                    && ui
                        .button(crate::localized_format!("Повторить вход", "Retry sign-in"))
                        .clicked()
                {
                    self.start_google_login(LoginMode::Restore, ctx);
                }
                if ui
                    .button(crate::localized_format!(
                        "Отключить Google",
                        "Disconnect Google"
                    ))
                    .clicked()
                {
                    self.disconnect_google();
                }
            }
        });
        if !linked {
            ui.label(crate::localized_format!(
                "Выберите аккаунт в браузере по умолчанию. После подтверждения плеер сам загрузит плейлисты.",
                "Choose an account in your default browser. Your playlists will load automatically after you approve access."
            ));
        }
        ui.collapsing(
            crate::localized_format!("Дополнительно", "Advanced"),
            |ui| {
                if ui
                    .button(crate::localized_format!(
                        "Использовать свой OAuth-клиент…",
                        "Use a custom OAuth client…"
                    ))
                    .clicked()
                {
                    self.start_google_login(LoginMode::CustomClient, ctx);
                }
            },
        );
    }

    pub(super) fn accounts_settings(&mut self, ui: &mut Ui, ctx: &egui::Context) {
        self.google_login_ui(ui, ctx);
        if self.google_pending.is_some() {
            return;
        }
        if let Some(error) = &self.youtube_login_error {
            ui.label(RichText::new(crate::i18n::message(error)).color(self.theme.error));
        }
        if self.settings.google_oauth.is_some() {
            ui.label(crate::localized_format!(
                "Если Google не открыл медиатеку, используйте сохранённый вход Music или активный профиль в {}. Проверьте выбранный аккаунт в браузере. Сохранённый профиль Google останется в списке.",
                "If Google could not open your library, use the saved Music session or the active account in {}. Your saved Google profile stays available.", sign_in_browser()));
            if ui::action(
                ui,
                &crate::localized_format!("Войти в YouTube Music", "Sign in to YouTube Music"),
                false,
            )
            .clicked()
            {
                if self.settings.google_cookie.is_empty() {
                    self.connect_youtube(Some(0), BrowserAuth::firefox_sessions);
                } else {
                    let cookie = self.settings.google_cookie.clone();
                    self.connect_youtube(None, move || Ok(vec![cookie]));
                }
            }
            return;
        }
        ui.separator();
        let is_logged_in = !self.settings.google_cookie.is_empty();
        egui::CollapsingHeader::new(crate::localized_format!("Запасной вход в YouTube Music", "YouTube Music fallback sign-in"))
                            .default_open(is_logged_in)
                            .show(ui, |ui| {

                        if is_logged_in {
                            let user_title = self.settings.account_name.as_deref().unwrap_or(text("Пользователь YouTube"));
ui::status(ui,&crate::localized_format!("Текущий активный аккаунт: {}", "Active account: {}", user_title),false);
                            ui.label(RichText::new(text("Синхронизация библиотеки, плейлистов и любимых треков с выбранным профилем активна.")).size(13.0).color(self.theme.on_surface_variant));
                            ui.add_space(10.0);

                            // ACCOUNT SWITCHER
                            if !self.settings.available_accounts.is_empty() {
                                ui.label(RichText::new(text("Выберите, в какой аккаунт войти:")).size(13.0).strong());
                                ui.add_space(4.0);

                                let mut account_to_switch = None;

                                for acc in &self.settings.available_accounts {
                                    let is_selected = acc.auth_user == self.settings.auth_user_index;
                                    let radio_text = if acc.email.is_empty() {
                                        acc.name.clone()
                                    } else {
                                        format!("{} ({})", acc.name, acc.email)
                                    };

if ui.radio(is_selected,radio_text).clicked() && !is_selected{account_to_switch=Some(acc.clone());}
                                }

                                if let Some(acc) = account_to_switch {
                                    self.settings.auth_user_index = acc.auth_user;
                                    self.settings.account_name = Some(acc.name.clone());
                                    self.settings.save();
                                    self.status_message = Some(crate::localized_format!("Переключено на аккаунт: {}", "Switched to account: {}", acc.name));
                                    self.sync_playlists();
                                }

                                ui.add_space(8.0);
                            }

                            if ui.button(text("Переподключить через Firefox").replace("Firefox", sign_in_browser())).clicked() {
                                self.connect_youtube(None, BrowserAuth::firefox_sessions);
                            }

                            ui.horizontal_wrapped(|ui| {
                                if ui.button(text("Обновить список аккаунтов")).clicked() {
                                    self.refresh_youtube_accounts();
                                }

                                if ui.button(RichText::new(text("Выйти из аккаунта")).color(self.theme.error)).clicked() {
                                    self.reset_youtube_library();
                                    self.settings.google_cookie.clear();
                                    self.youtube_cookie_draft.clear();
                                    self.youtube_login_error = None;
                                    self.settings.account_name = None;
                                    self.settings.available_accounts.clear();
                                    self.settings.save();
                                    self.status_message = Some(text("Вы вышли из аккаунта").to_string());
                                }
                            });
                        } else {
                            ui.label(RichText::new(text("Вход позволяет слушать ваши плейлисты, синхронизировать лайки и рекомендации с YouTube Music.")).size(13.0).color(self.theme.on_surface_variant));
                            ui.add_space(8.0);

                            let browser = sign_in_browser();
let label=text("Войти через Firefox в один клик").replace("Firefox", browser);
if ui::action(ui,&label,false).clicked(){
                                self.connect_youtube(None, BrowserAuth::firefox_sessions);
                            }
                            ui.add_space(4.0);
                            ui.label(RichText::new(text("Использует активную сессию YouTube Music в Firefox и предлагает доступные аккаунты.").replace("Firefox", browser)).size(13.0).color(self.theme.on_surface_variant));

                        }

                        ui.add_space(8.0);
                        ui.collapsing(text("Войти вручную через Cookie"), |ui| {
                            ui.horizontal_wrapped(|ui| {
                                ui.label(text("1. Открой"));
                                ui.hyperlink_to("YouTube Music", "https://music.youtube.com");
                                ui.label(text("в браузере и войди в нужный аккаунт."));
                            });
                            ui.label(text("2. Нажми F12, открой вкладку «Сеть», введи browse в фильтр и нажми «Библиотека» на сайте."));
                            ui.label(text("3. Выбери запрос POST browse со статусом 200 и доменом music.youtube.com."));
                            ui.label(text("4. В Firefox нажми правой кнопкой по запросу → «Копировать» → «Копировать заголовки запроса». Можно также открыть «Заголовки запроса» и скопировать значение Cookie.").replace("Firefox", sign_in_browser()));
                            ui.label(text("5. Вставь скопированное в поле ниже и нажми «Войти»."));
                            ui.label(RichText::new(text("Cookie даёт доступ к сессии. Вставляй его только сюда.")).color(self.theme.on_surface_variant));
                            ui.add_space(4.0);
                            ui.add(egui::TextEdit::multiline(&mut self.youtube_cookie_draft)
                                .password(true)
                                .desired_rows(2)
                                .hint_text(text("Cookie или заголовки запроса"))
                                .desired_width(ui.available_width()));
                            if ui.add_enabled(!self.youtube_cookie_draft.trim().is_empty(), egui::Button::new(text("Войти"))).clicked() {
                                match BrowserAuth::manual_session(&self.youtube_cookie_draft) {
                                    Ok((cookie, account)) => {
                                        self.youtube_cookie_draft.clear();
                                        self.connect_youtube(account, move || Ok(vec![cookie]));
                                    }
                                    Err(error) => self.youtube_login_error = Some(error),
                                }
                            }
                        });
                        });
    }

    pub(super) fn library_settings(&mut self, ui: &mut Ui) {
        ui.label(
            RichText::new(text("Отображать автосозданные плейлисты в библиотеке:"))
                .size(13.0)
                .color(self.theme.on_surface_variant),
        );
        ui.add_space(space::XS);

        if ui
            .checkbox(
                &mut self.settings.show_liked_playlist,
                text("Понравившиеся"),
            )
            .changed()
        {
            self.settings.save();
        }
        if ui
            .checkbox(
                &mut self.settings.show_downloaded_playlist,
                text("Все загрузки"),
            )
            .changed()
        {
            self.settings.save();
        }
        if ui
            .checkbox(&mut self.settings.show_top_playlist, text("Топ"))
            .changed()
        {
            self.settings.save();
        }
        if ui
            .checkbox(
                &mut self.settings.show_cached_playlist,
                text("Сохранено из сети"),
            )
            .changed()
        {
            self.settings.save();
        }
        if ui
            .checkbox(&mut self.settings.show_uploaded_playlist, text("С диска"))
            .changed()
        {
            self.settings.save();
        }
        ui.add_space(space::MD);
        ui.label(RichText::new(text("Плейлисты YouTube Music")).font(ui::heading(16.)));
        ui.label(text(
            "Сними галочку, чтобы скрыть плейлист из медиатеки и меню выбора.",
        ));
        if self.playlists.is_empty()
            && ui
                .add_enabled(
                    !self.is_loading_playlists,
                    egui::Button::new(text("Загрузить плейлисты")),
                )
                .clicked()
        {
            self.sync_playlists();
        }
        for playlist in &self.playlists {
            let mut visible = !self.settings.youtube_playlist_hidden(&playlist.id);
            if ui.checkbox(&mut visible, &playlist.title).changed() {
                self.settings
                    .set_youtube_playlist_hidden(&playlist.id, !visible);
                self.settings.save();
            }
        }
    }
}
