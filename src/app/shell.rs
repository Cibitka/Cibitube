use super::*;
use crate::{
    i18n::text,
    theme::{shape, space, type_scale},
    ui::{self, Icon},
};
use egui::{Align2, FontId, Sense, Ui};

const RAIL_BREAKPOINT: f32 = 880.;
const PANEL_BREAKPOINT: f32 = 1190.;

impl MetrolistApp {
    pub(super) fn render_shell(&mut self, ctx: &egui::Context, info: &PlaybackInfo) {
        let width = ctx.screen_rect().width();
        let page_at_start = self.active_tab;
        let expanded = page_at_start == ActiveTab::NowPlaying;
        let reveal = crate::motion::toggle(
            ctx,
            egui::Id::new("player-reveal"),
            expanded,
            self.theme.motion * 1.65,
        );
        if !expanded {
            self.player_bar(ctx, info, reveal);
            let rail = width < RAIL_BREAKPOINT || self.settings.slim_nav_bar;
            egui::SidePanel::left("sidebar")
                .show_separator_line(false)
                .resizable(false)
                .exact_width(if rail { 72. } else { 216. })
                .frame(
                    egui::Frame::none()
                        .fill(self.theme.surface_low)
                        .inner_margin(egui::Margin::symmetric(space::MD, space::LG)),
                )
                .show(ctx, |ui| self.navigation(ui, rail));

            if self.can_show_panel(ctx)
                && self.settings.side_panel_open
                && self.current_track().is_some()
            {
                egui::SidePanel::right("playback-panel")
                    .exact_width((width * 0.23).clamp(282., 356.))
                    .resizable(false)
                    .show_separator_line(false)
                    .frame(
                        egui::Frame::none()
                            .fill(self.theme.surface_low)
                            .inner_margin(space::LG),
                    )
                    .show(ctx, |ui| self.companion(ui, info));
            }
        }
        let margin = if width > 1120. {
            space::XL
        } else if width >= 720. {
            space::LG
        } else {
            space::MD
        };
        egui::CentralPanel::default()
            .frame(
                egui::Frame::none()
                    .fill(self.theme.surface)
                    .inner_margin(margin),
            )
            .show(ctx, |ui| {
                if self.appearance_draft.is_some()
                    && (self.active_tab != ActiveTab::Settings
                        || ![0, 3].contains(&self.settings_menu_tab))
                {
                    ui.horizontal_wrapped(|ui| {
                        if ui.link(text("Предпросмотр оформления")).clicked()
                        {
                            self.active_tab = ActiveTab::Settings;
                            self.settings_menu_tab = 3;
                        }
                        if ui.button(text("Отменить")).clicked() {
                            self.appearance_draft = None;
                        }
                    });
                }
                if self.active_tab != ActiveTab::NowPlaying {
                    self.messages(ui);
                }
                // The mini player has already reserved space in this frame. Switch
                // the entire layout at once instead of drawing two players on top.
                let page = if !expanded && self.active_tab == ActiveTab::NowPlaying {
                    page_at_start
                } else {
                    self.active_tab
                };
                match page {
                    ActiveTab::Search => self.render_search_tab(ui),
                    ActiveTab::Liked => self.render_liked_tab(ui),
                    ActiveTab::Playlists => self.render_playlists_tab(ui),
                    ActiveTab::Queue => self.render_queue_tab(ui),
                    ActiveTab::Wave => self.render_wave_tab(ui),
                    ActiveTab::Lyrics => self.render_lyrics_tab(ui, info),
                    ActiveTab::Downloads => self.render_downloads_tab(ui),
                    ActiveTab::Settings => self.render_settings_tab(ui, ctx),
                    ActiveTab::NowPlaying => self.render_now_playing_tab(ui, info, reveal),
                }
            });
        if self.active_tab != page_at_start {
            ctx.request_repaint();
        }
    }

    pub(super) fn can_show_panel(&self, ctx: &egui::Context) -> bool {
        ctx.screen_rect().width() >= PANEL_BREAKPOINT
            && !matches!(
                self.active_tab,
                ActiveTab::Queue | ActiveTab::Lyrics | ActiveTab::NowPlaying | ActiveTab::Settings
            )
            && (self.settings.show_nav_queue || self.settings.show_nav_lyrics)
    }

    pub(super) fn messages(&mut self, ui: &mut Ui) {
        let progress = if self.editions.is_pending() {
            Some(crate::localized_format!(
                "Ищу версию Explicit…",
                "Looking for an Explicit version…"
            ))
        } else if self.using_alternate && self.playback_loaded {
            Some(crate::localized_format!(
                "Играет версия Explicit",
                "Playing the Explicit version"
            ))
        } else {
            None
        };
        let download = self.download_status.is_some();
        let Some(message) = self
            .download_status
            .as_ref()
            .or(self.status_message.as_ref())
            .or(progress.as_ref())
        else {
            return;
        };
        let message = crate::i18n::message(message);
        let t = self.theme;
        let (r, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 34.), Sense::hover());
        ui.painter()
            .rect_filled(r, shape::FIELD, t.surface_container);
        let mut content = r.shrink2(Vec2::new(12., 0.));
        content.max.x -= 28.;
        ui::line(
            ui,
            content,
            &message,
            FontId::proportional(13.),
            t.on_surface,
        );
        ui.interact(content, ui.id().with("full-status"), Sense::hover())
            .on_hover_text(message);
        if self.download_status.is_some() || self.status_message.is_some() {
            let close =
                Rect::from_center_size(r.right_center() - Vec2::new(18., 0.), Vec2::splat(30.));
            if ui::icon_button(
                &mut ui.new_child(egui::UiBuilder::new().max_rect(close)),
                Icon::Close,
                text("Закрыть"),
                30.,
                false,
            )
            .clicked()
            {
                if download {
                    self.download_status = None;
                } else {
                    self.status_message = None;
                }
            }
        }
    }

    fn navigation(&mut self, ui: &mut Ui, rail: bool) {
        let t = self.theme;
        let strings = crate::i18n::tr(&self.settings.ui_language);
        let short = ui.available_height() < 500.;
        let (brand, _) = ui.allocate_exact_size(
            Vec2::new(ui.available_width(), if short { 32. } else { 44. }),
            Sense::hover(),
        );
        let mark = Pos2::new(brand.left() + 24., brand.center().y);
        let logo = if self.settings.dynamic_icon_colors && !t.appearance.cover_accent {
            self.current_track()
                .and_then(|track| self.track_cover(ui.ctx(), track))
                .and_then(|cover| crate::theme::artwork_seed(ui.ctx(), cover.uri()?))
                .map_or(t.primary, |seed| t.artwork_icon(ui.ctx(), seed))
        } else {
            t.primary
        };
        Self::draw_vector_logo(
            ui.painter(),
            Rect::from_center_size(mark, Vec2::splat(29.)),
            logo,
        );
        if !rail {
            ui.painter().text(
                brand.left_center() + Vec2::new(48., 0.),
                Align2::LEFT_CENTER,
                "Cibitube",
                ui::heading(22.),
                t.on_surface,
            );
        }
        ui.add_space(if short { 0. } else { space::LG });
        let tabs = [
            (
                ActiveTab::Search,
                Icon::Home,
                strings.nav_search,
                self.settings.show_nav_search,
            ),
            (
                ActiveTab::Liked,
                Icon::Heart,
                text("Любимые треки"),
                self.settings.show_nav_liked,
            ),
            (
                ActiveTab::Playlists,
                Icon::Library,
                strings.nav_library,
                self.settings.show_nav_playlists,
            ),
            (
                ActiveTab::Wave,
                Icon::Wave,
                text("Своя волна"),
                self.settings.show_nav_wave,
            ),
            (
                ActiveTab::Queue,
                Icon::Queue,
                text("Очередь"),
                self.settings.show_nav_queue,
            ),
            (
                ActiveTab::Lyrics,
                Icon::Lyrics,
                strings.player_lyrics_tab,
                self.settings.show_nav_lyrics,
            ),
            (
                ActiveTab::Downloads,
                Icon::Downloads,
                strings.nav_downloads,
                self.settings.show_nav_downloads,
            ),
        ];
        // Keep all seven destinations within reach at the minimum window height.
        let height = ((ui.available_height() - 34.) / 8.)
            .floor()
            .clamp(28., if short { 36. } else { 44. });
        let foot = height
            + if !rail && self.settings.active_name().is_some() {
                36.
            } else {
                0.
            };
        ui.spacing_mut().item_spacing.y = space::XS;
        egui::ScrollArea::vertical()
            .id_salt("nav-routes")
            .max_height((ui.available_height() - foot - space::XS).max(height))
            .auto_shrink([false, false])
            .show(ui, |ui| {
                for (page, icon, title, visible) in tabs {
                    if visible && self.nav_item(ui, page, icon, title, height, rail) {
                        self.active_tab = page;
                    }
                }
                if let Some(update) = &self.update_info {
                    let label =
                        crate::localized_format!("Обновление {}", "Update {}", update.version);
                    if self.nav_item(ui, ActiveTab::Settings, Icon::Refresh, &label, height, rail) {
                        self.settings_menu_tab = 10;
                        self.active_tab = ActiveTab::Settings;
                    }
                }
                if self.pet_sprite_update_needed(ui.ctx())
                    && ui
                        .link(text("Обнови PNG питомца для новых анимаций"))
                        .clicked()
                {
                    self.active_tab = ActiveTab::Settings;
                    self.settings_menu_tab = 14;
                }
            });
        if !rail {
            if let Some(name) = self.settings.active_name() {
                let (r, response) =
                    ui.allocate_exact_size(Vec2::new(ui.available_width(), 30.), Sense::hover());
                ui::line(
                    ui,
                    r.shrink2(Vec2::new(12., 0.)),
                    name,
                    FontId::proportional(13.),
                    t.on_surface_variant,
                );
                response.on_hover_text(name);
            }
        }
        if self.nav_item(
            ui,
            ActiveTab::Settings,
            Icon::Settings,
            strings.nav_settings,
            height,
            rail,
        ) {
            self.active_tab = ActiveTab::Settings;
        }
    }

    fn nav_item(
        &self,
        ui: &mut Ui,
        tab: ActiveTab,
        icon: Icon,
        name: &str,
        height: f32,
        rail: bool,
    ) -> bool {
        let t = self.theme;
        let selected = self.active_tab == tab && icon != Icon::Refresh;
        let (r, response) =
            ui.allocate_exact_size(Vec2::new(ui.available_width(), height), Sense::click());
        ui::describe(ui, &response, name, Some(selected));
        if !ui.is_rect_visible(r) {
            return false;
        }
        let down = response.is_pointer_button_down_on();
        let selection = crate::motion::toggle(ui.ctx(), response.id, selected, t.motion * 1.25);
        let bg = if down {
            t.pressed
        } else {
            let from = if response.hovered() {
                t.hover
            } else {
                t.surface_low
            };
            crate::theme::mix(from, t.primary_container, selection)
        };
        let fg = if selected {
            t.on_primary_container
        } else if response.hovered() {
            t.on_surface
        } else {
            t.on_surface_variant
        };
        let inset = if response.hovered() || down {
            0.
        } else {
            (1. - selection) * space::SM
        };
        ui.painter()
            .rect_filled(r.shrink2(Vec2::new(inset, 0.)), shape::ITEM, bg);
        let center = if rail {
            r.center()
        } else {
            r.left_center() + Vec2::new(24., 0.)
        };
        icon.paint(
            ui.painter(),
            center,
            if down {
                19.
            } else {
                21. + crate::motion::pulse(selection) * 2.
            },
            if selected { t.primary } else { fg },
        );
        if selection > 0. {
            ui.painter().rect_filled(
                Rect::from_center_size(
                    r.left_center() + Vec2::new(2., 0.),
                    Vec2::new(3., 16. * selection),
                ),
                1.5,
                t.primary,
            );
        }
        if !rail {
            let mut label = r;
            label.min.x += 46.;
            label.max.x -= 5.;
            ui::line(ui, label, name, ui::heading(type_scale::LABEL), fg);
        }
        let mut tooltip = name.to_string();
        if tab == ActiveTab::Downloads {
            if let Some((track, percent)) =
                self.downloads
                    .iter()
                    .find_map(|(track, state)| match state {
                        DownloadState::Active { percent, .. } => Some((track, *percent)),
                        _ => None,
                    })
            {
                let progress = percent.clamp(1., 100.) / 100.;
                let points = (0..=32)
                    .map(|i| {
                        let angle = std::f32::consts::TAU * i as f32 / 32. * progress;
                        center + Vec2::new(angle.sin(), -angle.cos()) * 14.
                    })
                    .collect();
                ui.painter()
                    .add(egui::Shape::line(points, Stroke::new(2.0_f32, t.primary)));
                tooltip = format!(
                    "{} · {percent:.0}%\n{} — {}",
                    name, track.title, track.artist
                );
            }
        }
        ui::focus(ui, &response, shape::ITEM);
        crate::pet::register_surface(ui.ctx(), response.id, response.interact_rect, true);
        let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
        if rail || tooltip != name {
            response.on_hover_text(tooltip).clicked()
        } else {
            response.clicked()
        }
    }

    fn companion(&mut self, ui: &mut Ui, info: &PlaybackInfo) {
        let lyrics = self.settings.show_nav_lyrics
            && (self.settings.side_panel_lyrics || !self.settings.show_nav_queue);
        ui.horizontal(|ui| {
            if self.settings.show_nav_queue
                && ui.selectable_label(!lyrics, text("Очередь")).clicked()
            {
                self.settings.side_panel_lyrics = false;
                self.settings.save();
            }
            if self.settings.show_nav_lyrics && ui.selectable_label(lyrics, text("Текст")).clicked()
            {
                self.settings.side_panel_lyrics = true;
                self.settings.save();
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui::icon(ui, Icon::Close, text("Скрыть панель")).clicked() {
                    self.settings.side_panel_open = false;
                    self.settings.save();
                }
            });
        });
        ui.add_space(space::SM);
        if lyrics {
            self.lyric_lines(ui, info, egui::Id::new("companion-lyrics"))
        } else {
            self.compact_queue(ui);
        }
    }

    pub(super) fn compact_queue(&mut self, ui: &mut Ui) {
        if self.queue.is_empty() {
            ui::empty(ui, Icon::Queue, text("Очередь пуста"), "");
            return;
        }
        let mut selection = None;
        let t = self.theme;
        ui.spacing_mut().item_spacing.y = space::XS;
        egui::ScrollArea::vertical()
            .id_salt("compact-up-next")
            .auto_shrink([false, false])
            .show_rows(ui, 54., self.queue.len(), |ui, range| {
                for index in range {
                    let track = &self.queue[index];
                    let current = self.current_index == Some(index);
                    let (r, resp) = ui
                        .allocate_exact_size(Vec2::new(ui.available_width(), 54.), Sense::click());
                    let label = format!("{} — {}", track.title, track.artist);
                    ui::describe(ui, &resp, &label, Some(current));
                    if current || resp.hovered() {
                        ui.painter().rect_filled(
                            r,
                            shape::FIELD,
                            if current {
                                t.primary_container
                            } else {
                                t.hover
                            },
                        );
                    }
                    let art = Rect::from_center_size(
                        r.left_center() + Vec2::new(26., 0.),
                        Vec2::splat(38.),
                    );
                    self.artwork(ui, track, art, shape::COVER);
                    let mut meta = r;
                    meta.min.x += 54.;
                    meta.max.x -= if current { 30. } else { 8. };
                    ui::metadata(
                        ui,
                        meta.shrink2(Vec2::new(0., 5.)),
                        &track.title,
                        &track.artist,
                        current,
                    );
                    if current {
                        Icon::Wave.paint(
                            ui.painter(),
                            r.right_center() - Vec2::new(16., 0.),
                            16.,
                            t.primary,
                        );
                    }
                    ui::focus(ui, &resp, shape::FIELD);
                    if resp
                        .on_hover_text(label)
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .clicked()
                    {
                        selection = Some(index);
                    }
                }
            });
        if let Some(index) = selection {
            self.current_index = Some(index);
            self.play_track(self.queue[index].clone());
            self.save_queue_state();
        }
    }

    pub(super) fn artwork(&self, ui: &mut Ui, track: &Track, rect: Rect, radius: f32) {
        if !ui.is_rect_visible(rect) {
            return;
        }
        let mut child = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(rect)
                .layout(egui::Layout::top_down(egui::Align::Min)),
        );
        if let Some(image) = self.track_cover(ui.ctx(), track) {
            Self::paint_square_cover(&mut child, image, rect.width(), Rounding::same(radius));
        } else {
            Self::fallback_cover(&child, rect, Rounding::same(radius));
        }
    }
}
