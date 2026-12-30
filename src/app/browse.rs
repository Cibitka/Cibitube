//! Search, the personal library, and playback lists share row geometry and actions.
use super::*;
use crate::{
    i18n::{message, text},
    theme::{shape, space, type_scale},
    ui::{self, Icon},
};
use egui::{Align, Sense, Ui};

fn loading(ui: &mut Ui, msg: &str) {
    ui.horizontal_wrapped(|ui| {
        if !crate::theme::Theme::of(ui).appearance.reduce_motion {
            ui.spinner();
        }
        ui.label(msg);
    });
}

fn offline_action(ui: &mut Ui) -> egui::Response {
    ui::empty(
        ui,
        Icon::Music,
        text("Слушайте музыку с диска"),
        text("Добавленные файлы доступны без подключения к сети."),
    );
    ui.vertical_centered(|ui| ui::action(ui, text("Открыть загрузки"), true))
        .inner
}

fn heading(ui: &mut Ui, label: &str, count: usize) {
    ui.horizontal(|ui| {
        ui::title(ui, label);
        if count > 0 {
            ui.label(
                RichText::new(count.to_string())
                    .color(crate::theme::Theme::of(ui).on_surface_variant),
            );
        }
    });
}

impl MetrolistApp {
    pub(super) fn render_search_tab(&mut self, ui: &mut Ui) {
        let t = self.theme;
        let mut submit = false;
        ui.horizontal(|ui| {
            let button = ui.painter().layout_no_wrap(
                text("Найти").to_owned(),
                egui::FontId::proportional(type_scale::LABEL),
                t.on_primary,
            );
            let reserved =
                button.size().x + 2. * ui.spacing().button_padding.x + ui.spacing().item_spacing.x;
            let field = egui::Frame::none()
                .inner_margin(egui::Margin::symmetric(space::MD, space::XS))
                .fill(t.surface_container)
                .rounding(shape::ITEM)
                .show(ui, |ui| {
                    ui.set_width((ui.available_width() - reserved).max(146.));
                    ui.horizontal(|ui| {
                        let (at, _) = ui.allocate_exact_size(Vec2::splat(22.), Sense::hover());
                        Icon::Search.paint(ui.painter(), at.center(), 21., t.on_surface_variant);
                        let id = egui::Id::new("search-query");
                        let has_query = !self.search_query.is_empty();
                        let available = ui.available_width() - if has_query { 44. } else { 0. };
                        let hint = if available < 310. {
                            text("Поиск музыки")
                        } else {
                            text("Песня, альбом или исполнитель")
                        };
                        let edit = egui::TextEdit::singleline(&mut self.search_query)
                            .id(id)
                            .hint_text(RichText::new(hint).color(t.on_surface_variant))
                            .frame(false)
                            .vertical_align(Align::Center)
                            .font(egui::FontId::proportional(16.));
                        let response = ui.add_sized([available.max(40.), 36.], edit);
                        submit =
                            response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                        if has_query && ui::icon(ui, Icon::Close, text("Очистить поиск")).clicked()
                        {
                            self.search_query.clear();
                            response.request_focus();
                        }
                        response.on_hover_text(text("Поиск по YouTube Music · Ctrl+K"))
                    })
                    .inner
                });
            if field.inner.has_focus() {
                ui.painter().rect_stroke(
                    field.response.rect,
                    shape::ITEM,
                    Stroke::new(1.5_f32, t.primary),
                );
            }
            submit |= ui::action_enabled(
                ui,
                text("Найти"),
                true,
                !self.search_query.trim().is_empty(),
            )
            .on_disabled_hover_text(text("Введите поисковый запрос"))
            .clicked();
        });
        if submit && !self.search_query.trim().is_empty() {
            self.execute_search();
        }
        ui.add_space(space::MD);
        let query = self.search_query.trim();
        if query.is_empty() {
            self.home(ui);
        } else if self.searched_for != query {
            ui::empty(
                ui,
                Icon::Search,
                text("Нажмите Enter для поиска"),
                text("Поиск по YouTube Music"),
            );
        } else if self.is_searching {
            loading(ui, text("Поиск треков на YouTube Music..."));
        } else if let Some(err) = &self.search_error {
            ui::status(ui, &message(err), true);
            if ui::action(ui, text("Повторить поиск"), false).clicked() {
                self.execute_search();
            }
        } else if self.search_results.is_empty() {
            ui::empty(
                ui,
                Icon::Search,
                text("Ничего не найдено"),
                text("Проверьте название или попробуйте другой запрос."),
            );
        } else {
            heading(ui, text("Результаты поиска"), self.search_results.len());
            ui.add_space(space::SM);
            self.show_tracks(ui, Collection::Results);
        }
    }

    fn home(&mut self, ui: &mut Ui) {
        let recent = !self.library.history.is_empty();
        let show_tracks = self.recommendations.as_ref().is_some_and(|feed| {
            feed.tracks
                .iter()
                .any(|t| !feed.excluded_tracks.contains(&t.id) && !self.library.is_liked(&t.id))
        });
        if self.recommendations.is_none() && !self.is_loading_recommendations {
            self.load_recommendations(ui.ctx());
        }
        let offline = !show_tracks
            && self
                .recommendations
                .as_ref()
                .is_some_and(|feed| feed.feed_error.is_some());
        // Keep history and every row action available. When recommendations
        // fail, use any space above it to surface other music already on disk.
        if recent
            && offline
            && self.settings.show_downloaded_playlist
            && ui.available_width() >= 560.
            && ui.available_height() >= 464.
            && self
                .recommendations
                .as_ref()
                .is_some_and(|feed| feed.playlists.is_empty() && feed.library_error.is_none())
        {
            self.offline_covers(ui);
        }
        let files_only = offline
            && !recent
            && self.settings.show_downloaded_playlist
            && !self.library.downloaded_tracks.is_empty();
        let inline_error = offline && ui.available_width() >= 550.;
        ui.horizontal(|ui| {
            ui::title(
                ui,
                if files_only {
                    text("Из загрузок")
                } else if recent && offline {
                    text("Недавно слушали")
                } else {
                    text("Рекомендации")
                },
            );
            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                if self.is_loading_recommendations {
                    if !self.theme.appearance.reduce_motion {
                        ui.spinner();
                    } else {
                        ui.label(text("Загрузка..."));
                    }
                } else if (!offline || inline_error)
                    && ui::icon(ui, Icon::Refresh, text("Обновить рекомендации")).clicked()
                {
                    self.load_recommendations(ui.ctx());
                }
                if inline_error {
                    if let Some(error) = self
                        .recommendations
                        .as_ref()
                        .and_then(|feed| feed.feed_error.as_deref())
                    {
                        ui.label(
                            RichText::new(text("Рекомендации недоступны"))
                                .color(self.theme.on_surface_variant),
                        )
                        .on_hover_text(message(error));
                        let (r, _) = ui.allocate_exact_size(Vec2::splat(18.), Sense::hover());
                        Icon::Alert.paint(ui.painter(), r.center(), 18., self.theme.error);
                    }
                }
            });
        });
        if let Some(feed) = &self.recommendations {
            if let Some(error) = &feed.library_error {
                ui::status(
                    ui,
                    &crate::localized_format!(
                        "Не удалось сверить рекомендации с медиатекой: {error}",
                        "Could not check recommendations against your library: {error}"
                    ),
                    true,
                );
            }
            if let Some(error) = feed.feed_error.as_deref().filter(|_| !inline_error) {
                let status = ui.horizontal_wrapped(|ui| {
                    let (box_, _) = ui.allocate_exact_size(Vec2::splat(18.), Sense::hover());
                    Icon::Alert.paint(ui.painter(), box_.center(), 18., self.theme.error);
                    ui.label(
                        RichText::new(text("Рекомендации недоступны"))
                            .color(self.theme.on_surface_variant),
                    );
                    ui.add_enabled_ui(!self.is_loading_recommendations, |ui| {
                        ui.link(text("Повторить")).clicked()
                    })
                    .inner
                });
                status.response.on_hover_text(message(error));
                if status.inner {
                    self.load_recommendations(ui.ctx());
                    return;
                }
            }
            if feed
                .playlists
                .iter()
                .any(|p| !self.settings.youtube_playlist_hidden(&p.id))
            {
                let mut open = None;
                egui::ScrollArea::horizontal()
                    .id_salt("recommended_playlists")
                    .max_height(88.)
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            for pl in &feed.playlists {
                                if !self.settings.youtube_playlist_hidden(&pl.id)
                                    && self.playlist_row(ui, pl, 264.)
                                {
                                    open = Some(pl.clone());
                                }
                            }
                        });
                    });
                if let Some(pl) = open {
                    self.open_playlist(pl);
                    self.active_tab = ActiveTab::Playlists;
                    return;
                }
            }
        }
        ui.add_space(space::SM);
        if show_tracks {
            self.show_tracks(ui, Collection::Recommendations);
        } else if recent {
            if !offline {
                ui.label(
                    RichText::new(text("Недавно слушали")).font(ui::heading(type_scale::SECTION)),
                );
            }
            self.show_tracks(ui, Collection::History);
        } else if files_only {
            self.show_tracks(ui, Collection::Downloads);
        } else if !self.is_loading_recommendations {
            if offline {
                if offline_action(ui).clicked() {
                    self.download_filter = Collection::Downloads;
                    self.active_tab = ActiveTab::Downloads;
                }
            } else {
                ui::empty(
                    ui,
                    Icon::Music,
                    text("Новых треков пока нет."),
                    text("Попробуйте поиск по названию или исполнителю."),
                );
            }
        }
    }

    fn start_list(&mut self, mut tracks: Vec<Track>, shuffle: bool) {
        if tracks.is_empty() {
            return;
        }
        if shuffle {
            Self::shuffle_slice(&mut tracks);
        }
        self.queue = tracks;
        self.current_index = Some(0);
        self.play_track(self.queue[0].clone());
    }

    pub(super) fn render_liked_tab(&mut self, ui: &mut Ui) {
        let count = self.library.liked_tracks.len();
        ui.horizontal_wrapped(|ui| {
            heading(ui, text("Любимые треки"), count);
            if count != 0 {
                if ui::icon(
                    ui,
                    Icon::Shuffle,
                    text("Перемешать любимые треки и начать воспроизведение"),
                )
                .clicked()
                {
                    self.start_list(self.library.liked_tracks.clone(), true);
                }
                if self
                    .library
                    .liked_tracks
                    .iter()
                    .any(|t| !t.id.starts_with("local:"))
                    && ui::icon(ui, Icon::Downloads, text("Скачать все")).clicked()
                {
                    self.download_playlist(self.library.liked_tracks.clone());
                }
            }
            // Sync from YouTube button
            if !self.settings.youtube_cookie().is_empty() {
                let user_name = self
                    .settings
                    .account_name
                    .as_deref()
                    .unwrap_or(crate::i18n::text("аккаунтом"));
                let sync_label =
                    crate::localized_format!("Синхронизировать с {}", "Sync with {}", user_name);
                if ui::icon(ui, Icon::Refresh, &sync_label).clicked() {
                    self.status_message =
                        Some(crate::i18n::text("Загрузка треков из аккаунта...").to_string());
                    let client = Arc::clone(&self.innertube);
                    let cookie = self.settings.youtube_cookie().to_owned();
                    let auth_user = self.settings.auth_user_index;
                    let tx = self.event_tx.clone();

                    tokio::spawn(async move {
                        let res = client.fetch_liked_music(&cookie, auth_user).await;
                        let _ = tx.send(AppEvent::LikedMusicLoaded(res));
                    });
                }
            }
        });
        ui.add_space(space::MD);
        if count == 0 {
            ui::empty(
                ui,
                Icon::Heart,
                text("В избранном пока пусто"),
                text("Нажмите сердечко рядом с треком, чтобы добавить его сюда."),
            );
            return;
        }
        self.show_tracks(ui, Collection::Liked);
    }

    fn playlist_row(&self, ui: &mut Ui, pl: &Playlist, width: f32) -> bool {
        let (r, response) = ui.allocate_exact_size(Vec2::new(width, 72.), Sense::click());
        ui::describe(ui, &response, &pl.title, None);
        if !ui.is_rect_visible(r) {
            return false;
        }
        let t = self.theme;
        if response.hovered() || response.is_pointer_button_down_on() {
            ui.painter().rect_filled(
                r,
                shape::FIELD,
                if response.is_pointer_button_down_on() {
                    t.pressed
                } else {
                    t.hover
                },
            );
        }
        let mut content = r;
        content.max.x -= 30.;
        self.playlist_summary(ui, pl, content);
        Icon::Forward.paint(
            ui.painter(),
            r.right_center() - Vec2::new(18., 0.),
            18.,
            t.on_surface_variant,
        );
        ui::focus(ui, &response, shape::FIELD);
        response
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(&pl.title)
            .clicked()
    }

    pub(super) fn playlist_summary(&self, ui: &mut Ui, pl: &Playlist, r: Rect) {
        let t = self.theme;
        let art = Rect::from_center_size(r.left_center() + Vec2::new(36., 0.), Vec2::splat(56.));
        if let Some(url) = &pl.thumbnail_url {
            let mut child = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(art)
                    .layout(egui::Layout::top_down(Align::Min)),
            );
            Self::paint_square_cover(
                &mut child,
                egui::Image::new(url),
                56.,
                Rounding::same(self.settings.album_art_rounding.min(28.)),
            );
        } else {
            ui.painter()
                .rect_filled(art, shape::COVER, t.primary_container);
            Icon::Library.paint(ui.painter(), art.center(), 27., t.on_primary_container);
        }
        let mut metadata = r;
        metadata.min.x += 76.;
        metadata.max.x -= 4.;
        ui::metadata(ui, metadata, &pl.title, &pl.subtitle, false);
    }
    pub(super) fn render_playlists_tab(&mut self, ui: &mut Ui) {
        if self
            .selected_playlist
            .as_ref()
            .is_some_and(|p| self.settings.youtube_playlist_hidden(&p.id))
        {
            self.selected_playlist = None;
            self.playlist_tracks.clear();
        }
        if let Some(pl) = self.selected_playlist.clone() {
            self.playlist_detail(ui, &pl);
            return;
        }
        let signed_in = self.oauth.is_some() || !self.settings.youtube_cookie().is_empty();
        let mut open = None;
        egui::ScrollArea::vertical()
            .id_salt("library-sections")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui::title(ui, crate::i18n::tr(&self.settings.ui_language).nav_library);
                ui.add_space(space::SM);
                ui.horizontal_wrapped(|ui| {
                    if self.settings.show_liked_playlist
                        && ui::action(ui, text("Понравившиеся"), false).clicked()
                    {
                        self.active_tab = ActiveTab::Liked;
                    }
                    for (visible, name, view) in [
                        (
                            self.settings.show_downloaded_playlist,
                            text("Все загрузки"),
                            Collection::Downloads,
                        ),
                        (
                            self.settings.show_cached_playlist,
                            text("Сохранено из сети"),
                            Collection::Saved,
                        ),
                        (
                            self.settings.show_uploaded_playlist,
                            text("С диска"),
                            Collection::Imported,
                        ),
                    ] {
                        if visible && ui::action(ui, name, false).clicked() {
                            self.download_filter = view;
                            self.active_tab = ActiveTab::Downloads;
                        }
                    }
                    if self.settings.show_top_playlist
                        && ui::action_enabled(
                            ui,
                            text("Топ треки"),
                            false,
                            !self.library.liked_tracks.is_empty(),
                        )
                        .on_hover_text(text("Слушать любимые треки по порядку"))
                        .clicked()
                    {
                        self.start_list(self.library.liked_tracks.clone(), false);
                    }
                });
                ui.add_space(space::LG);
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new(text("Плейлисты YouTube Music"))
                            .font(ui::heading(type_scale::SECTION)),
                    );
                    if signed_in
                        && !self.is_loading_playlists
                        && ui::icon(ui, Icon::Refresh, text("Синхронизировать плейлисты")).clicked()
                    {
                        self.sync_playlists();
                    }
                });
                if self.is_loading_playlists {
                    loading(ui, text("Загрузка ваших плейлистов из YouTube Music..."));
                } else if self.playlists.is_empty() {
                    if signed_in {
                        ui.label(text("Плейлисты ещё не загружены."));
                        if self.oauth.is_some()
                            && ui::action(ui, text("Открыть настройки аккаунта"), false).clicked()
                        {
                            self.settings_menu_tab = 1;
                            self.active_tab = ActiveTab::Settings;
                        }
                        if ui::action(ui, text("Синхронизировать плейлисты"), true).clicked()
                        {
                            self.sync_playlists();
                        }
                    } else {
                        ui.label(
                            RichText::new(text("Войдите в аккаунт для синхронизации плейлистов"))
                                .color(self.theme.on_surface_variant),
                        );
                        if ui::action(ui, text("Открыть настройки аккаунта"), false).clicked()
                        {
                            self.settings_menu_tab = 1;
                            self.active_tab = ActiveTab::Settings;
                        }
                    }
                } else if self
                    .playlists
                    .iter()
                    .all(|p| self.settings.youtube_playlist_hidden(&p.id))
                {
                    ui.label(text(
                        "Все плейлисты скрыты. Их можно вернуть в настройках библиотеки.",
                    ));
                    if ui.link(text("Настройки библиотеки")).clicked() {
                        self.settings_menu_tab = 2;
                        self.active_tab = ActiveTab::Settings;
                    }
                }
                for pl in &self.playlists {
                    if !self.settings.youtube_playlist_hidden(&pl.id)
                        && self.playlist_row(ui, pl, ui.available_width())
                    {
                        open = Some(pl.clone());
                    }
                }
                if self.playlists.is_empty() && !self.library.history.is_empty() {
                    ui.add_space(space::XL);
                    ui.label(
                        RichText::new(text("Недавно слушали"))
                            .font(ui::heading(type_scale::SECTION)),
                    );
                    if let Some(index) = self.cover_row(ui, self.library.history.iter(), false) {
                        self.queue = self.library.history.clone();
                        self.current_index = Some(index);
                        self.play_track(self.queue[index].clone());
                    }
                }
            });
        if let Some(pl) = open {
            self.open_playlist(pl);
        }
    }

    fn offline_covers(&mut self, ui: &mut Ui) {
        let tracks: Vec<_> = self
            .library
            .downloaded_tracks
            .iter()
            .filter(|t| !self.library.history.iter().any(|h| h.id == t.id))
            .take(8)
            .collect();
        if tracks.len() < 3 {
            return;
        }
        ui.horizontal(|ui| {
            ui::title(ui, text("Из загрузок"));
            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                if ui.link(text("Все загрузки")).clicked() {
                    self.download_filter = Collection::Downloads;
                    self.active_tab = ActiveTab::Downloads;
                }
            });
        });
        if let Some(i) = self.cover_row(ui, tracks.iter().copied(), true) {
            let track = tracks[i].clone();
            if self.local_art(ui.ctx(), &track).0 == Some(false) {
                self.pick_replacement_audio(track);
            } else {
                self.play_track(track);
            }
        }
        ui.add_space(space::LG);
    }

    fn cover_row<'a>(
        &self,
        ui: &mut Ui,
        tracks: impl Iterator<Item = &'a Track>,
        from_disk: bool,
    ) -> Option<usize> {
        let t = self.theme;
        let width = ui.available_width();
        let target = match self.settings.grid_cell_size {
            0 => 112.,
            2 => 194.,
            _ => 148.,
        };
        let count = (width / target).floor().clamp(2., 8.) as usize;
        let side = ((width - (count - 1) as f32 * space::LG) / count as f32)
            .floor()
            .min(target * 1.32);
        let mut chosen = None;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = space::LG;
            for (index, track) in tracks.take(count).enumerate() {
                let (r, resp) = ui.allocate_exact_size(Vec2::new(side, side + 52.), Sense::click());
                let missing = from_disk && self.local_art(ui.ctx(), track).0 == Some(false);
                let hint = if missing {
                    text("Перепривязать файл")
                } else {
                    text("Воспроизвести")
                };
                let label = format!("{hint} · {} — {}", track.title, track.artist);
                ui::describe(ui, &resp, &label, None);
                let art = Rect::from_min_size(r.min, Vec2::splat(side));
                self.artwork(ui, track, art, shape::FIELD);
                if resp.hovered() || resp.has_focus() {
                    let center = art.right_bottom() - Vec2::splat(26.);
                    ui.painter().circle_filled(center, 18., t.primary);
                    (if missing { Icon::File } else { Icon::Play }).paint(
                        ui.painter(),
                        center,
                        21.,
                        t.on_primary,
                    );
                }
                ui::focus(ui, &resp, shape::FIELD);
                ui::metadata(
                    ui,
                    Rect::from_min_max(art.left_bottom(), r.max),
                    &track.title,
                    if missing {
                        text("Файл не найден")
                    } else {
                        &track.artist
                    },
                    false,
                );
                if resp
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text(label)
                    .clicked()
                {
                    chosen = Some(index);
                }
            }
        });
        chosen
    }

    fn playlist_detail(&mut self, ui: &mut Ui, pl: &Playlist) {
        let regained_focus = ui.input(|i| {
            i.events
                .iter()
                .any(|e| matches!(e, egui::Event::WindowFocused(true)))
        });
        if regained_focus
            && !self.is_loading_playlist_tracks
            && (self.oauth.is_some() || !self.settings.youtube_cookie().is_empty())
        {
            self.refresh_playlist_tracks(&pl.id);
        }
        ui.horizontal(|ui| {
            if ui::icon(ui, Icon::Back, text("Ко всем плейлистам")).clicked() {
                self.selected_playlist = None;
                self.playlist_tracks.clear();
            }
            if let Some(url) = &pl.thumbnail_url {
                Self::paint_square_cover(
                    ui,
                    egui::Image::new(url),
                    56.,
                    Rounding::same(shape::COVER),
                );
            }
            let (r, resp) = ui.allocate_exact_size(
                Vec2::new((ui.available_width() - 50.).max(40.), 56.),
                Sense::hover(),
            );
            ui::metadata(ui, r, &pl.title, &pl.subtitle, false);
            resp.on_hover_text(&pl.title);
            if !self.is_loading_playlist_tracks
                && ui::icon(ui, Icon::Refresh, text("Загрузить треки из YouTube Music")).clicked()
            {
                self.refresh_playlist_tracks(&pl.id);
            }
        });
        if self.selected_playlist.is_none() {
            return;
        }
        if self.is_loading_playlist_tracks {
            loading(ui, text("Загрузка..."));
        }
        if self.playlist_tracks.is_empty() {
            if !self.is_loading_playlist_tracks {
                ui::empty(
                    ui,
                    Icon::Library,
                    text("Нет доступных треков"),
                    text("Обновите плейлист или выберите другой."),
                );
            }
            return;
        }
        ui.horizontal_wrapped(|ui| {
            if ui::action(ui, text("Слушать всё"), true).clicked() {
                self.start_list(self.playlist_tracks.clone(), false);
            }
            if ui::icon(ui, Icon::Shuffle, text("Перемешать плейлист")).clicked()
            {
                self.start_list(self.playlist_tracks.clone(), true);
            }
            if ui::icon(ui, Icon::Queue, text("Добавить плейлист в очередь")).clicked()
            {
                self.queue.extend_from_slice(&self.playlist_tracks);
                self.save_queue_state();
                self.status_message = Some(text("Плейлист добавлен в очередь").into());
            }
            if ui::icon(ui, Icon::Downloads, text("Скачать весь плейлист")).clicked()
            {
                self.download_playlist(self.playlist_tracks.clone());
            }
        });
        ui.add_space(space::SM);
        self.show_tracks(ui, Collection::Playlist);
    }

    pub(super) fn render_queue_tab(&mut self, ui: &mut Ui) {
        ui.horizontal_wrapped(|ui| {
            heading(ui, text("Очередь"), self.queue.len());
            if !self.queue.is_empty() {
                if ui::icon(ui, Icon::Shuffle, text("Перемешать очередь")).clicked()
                {
                    self.shuffle_queue();
                    self.save_queue_state();
                    self.status_message = Some(text("Очередь перемешана").into());
                }
                ui.menu_button(text("Очистить"), |ui| {
                    if ui.button(text("Очистить предстоящие")).clicked() {
                        self.clear_queue(false);
                        ui.close_menu();
                    }
                    if ui
                        .button(
                            RichText::new(text("Остановить и очистить")).color(self.theme.error),
                        )
                        .clicked()
                    {
                        self.clear_queue(true);
                        ui.close_menu();
                    }
                });
            }
        });
        ui.horizontal_wrapped(|ui| {
            if ui
                .checkbox(
                    &mut self.settings.wave_auto,
                    text("Автодополнять из «Своей волны»"),
                )
                .changed()
            {
                self.settings.save();
            }
            if ui
                .link(text("Настроить"))
                .on_hover_text(text("Настроить свою волну"))
                .clicked()
            {
                self.active_tab = ActiveTab::Wave;
            }
        });
        if self.wave_busy {
            loading(ui, text("Загрузка..."));
        }
        if !self.wave_message.is_empty() {
            ui.label(message(&self.wave_message));
        }
        ui.add_space(space::SM);
        if self.queue.is_empty() {
            ui::empty(
                ui,
                Icon::Queue,
                text("Очередь пуста"),
                text("Выберите трек или добавьте его через меню."),
            );
        } else {
            self.show_tracks(ui, Collection::Queue);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offline_action_fits_below_search_at_minimum_window_size() {
        let ctx = egui::Context::default();
        crate::setup_custom_fonts(&ctx);
        crate::theme::Theme::new(Default::default(), None, None).install(&ctx);
        // Space left after navigation, the search bar, retry message and player.
        let viewport = Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(384., 147.));
        let input = egui::RawInput {
            screen_rect: Some(viewport),
            ..Default::default()
        };
        let _ = ctx.run(input, |ctx| {
            egui::CentralPanel::default()
                .frame(egui::Frame::none())
                .show(ctx, |ui| {
                    let button = offline_action(ui);
                    assert!(
                        button.enabled() && viewport.contains_rect(button.rect),
                        "{:?}",
                        button.rect
                    );
                });
        });
    }
}
