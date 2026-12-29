//! The full player keeps its controls visible even when the words scroll.
use super::*;
use crate::{
    i18n::text,
    pet,
    theme::{shape, space},
    ui::{self, Icon},
};
use egui::{Align, FontId, Layout, Sense, Ui, UiBuilder};

struct LayoutRects {
    content: Rect,
    controls: Rect,
    split: bool,
}

fn layout(area: Rect, expanded: bool, content: bool, pet: &pet::PetSettings) -> LayoutRects {
    let w = area.width();
    let h = area.height();
    let split = expanded && content && w >= 806. && h >= 338.;
    let (content, controls) = if split {
        let gap = (w * 0.064).clamp(36., 88.);
        let width = (w - gap).min(1080.);
        let side = (width * 0.51).min(h - 16.);
        let right = (width - side).min(504.);
        let left = area.center().x - (side + gap + right) / 2.;
        (
            Rect::from_center_size(
                Pos2::new(left + side / 2., area.center().y),
                Vec2::splat(side),
            ),
            Rect::from_center_size(
                Pos2::new(left + side + gap + right / 2., area.center().y),
                Vec2::new(right, 320.),
            ),
        )
    } else {
        let panel_height = if h < 460. { 194. } else { 228. };
        let panel_width = pet.player_column_width(w, 536.);
        let controls = Rect::from_center_size(
            Pos2::new(
                area.center().x,
                if content {
                    area.bottom() - panel_height / 2.
                } else {
                    area.center().y
                },
            ),
            Vec2::new(panel_width, panel_height),
        );
        let mut available = area;
        available.max.y = (controls.top() - space::MD).max(available.top());
        let size = Vec2::new(w.min(680.), available.height().min(548.));
        (Rect::from_center_size(available.center(), size), controls)
    };
    LayoutRects {
        content,
        controls,
        split,
    }
}

impl MetrolistApp {
    pub(super) fn render_now_playing_tab(&mut self, ui: &mut Ui, info: &PlaybackInfo, reveal: f32) {
        let t = self.theme;
        let black = self.settings.player_bg_style == 1;
        if black {
            self.theme = t.black_player(ui.ctx());
            *ui.visuals_mut() = self.theme.visuals();
            ui.data_mut(|d| d.insert_temp(egui::Id::new("cibitube.theme"), self.theme));
            ui.painter()
                .rect_filled(ui.ctx().screen_rect(), 0., self.theme.surface);
        }
        self.full_player(ui, info, reveal);
        if black {
            self.theme = t;
            ui.data_mut(|d| d.insert_temp(egui::Id::new("cibitube.theme"), t));
        }
    }

    fn full_player(&mut self, ui: &mut Ui, info: &PlaybackInfo, reveal: f32) {
        let current = self.current_track().cloned();
        let lyrics = self.show_lyrics_in_player;
        let platform = egui::Id::new("pet-now-playing-content");
        let t = self.theme;
        ui.horizontal(|ui| {
            if ui::icon(ui, Icon::Collapse, text("Свернуть плеер")).clicked()
                || (self.playlist_picker.is_none()
                    && !ui.memory(|m| m.any_popup_open())
                    && ui.input(|i| i.key_pressed(egui::Key::Escape)))
            {
                self.active_tab = self.previous_tab;
            }
            let source = self
                .selected_playlist
                .as_ref()
                .filter(|_| !self.queue.is_empty() && self.queue == self.playlist_tracks)
                .map_or(text("Сейчас играет"), |pl| pl.title.as_str());
            let remote = current
                .as_ref()
                .filter(|track| !track.id.starts_with("local:"));
            let extra = if remote.is_some() { 4. } else { 2. };
            let (r, resp) = ui.allocate_exact_size(
                Vec2::new((ui.available_width() - extra * 44.).max(40.), 36.),
                Sense::hover(),
            );
            ui::line(ui, r, source, ui::heading(16.), t.on_surface_variant);
            resp.on_hover_text(source);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui::icon(ui, Icon::Queue, text("Очередь воспроизведения")).clicked()
                {
                    self.active_tab = ActiveTab::Queue;
                }
                let timer = ui::icon_button(
                    ui,
                    Icon::Clock,
                    text("Скорость и таймер сна"),
                    36.,
                    self.timer_active(),
                );
                let id = timer.id.with("timer");
                if timer.clicked() {
                    ui.memory_mut(|m| m.toggle_popup(id));
                }
                egui::popup_below_widget(
                    ui,
                    id,
                    &timer,
                    egui::PopupCloseBehavior::CloseOnClickOutside,
                    |ui| {
                        ui.set_width(368.);
                        self.speed_controls(ui);
                        ui.separator();
                        self.sleep_controls(ui);
                    },
                );
                if let Some(track) = remote {
                    if ui::icon(ui, Icon::Share, text("Скопировать ссылку на трек")).clicked()
                    {
                        ui.ctx()
                            .copy_text(format!("https://music.youtube.com/watch?v={}", track.id));
                        self.status_message = Some(text("Ссылка скопирована!").to_owned());
                    }
                    if ui::icon(ui, Icon::Downloads, text("Скачать трек")).clicked() {
                        self.download_track(track.clone());
                    }
                }
            });
        });
        if self.download_status.is_some() || self.status_message.is_some() {
            self.messages(ui);
        }
        let Some(track) = current else {
            ui::empty(
                ui,
                Icon::Music,
                text("Ничего не играет"),
                text("Выберите трек или добавьте его через меню."),
            );
            return;
        };
        let expanded = self.settings.new_player_design;
        let mut layout = layout(
            ui.available_rect_before_wrap(),
            expanded,
            lyrics || !self.settings.hide_player_thumbnail,
            &self.settings.pet,
        );
        // Keep the back button fixed. The controls and their hit targets
        // travel together while the lyric list retains its scroll ID.
        let remaining = 1. - reveal;
        layout.controls = layout
            .controls
            .translate(Vec2::new(0., space::SM * remaining));
        if !lyrics {
            let inset = layout.content.size().min_elem().max(0.) * 0.055 * remaining;
            layout.content = layout
                .content
                .shrink(inset)
                .translate(Vec2::new(0., inset * 0.8));
        }
        if lyrics {
            let mut left = ui.new_child(
                UiBuilder::new()
                    .id_salt("player-lyrics")
                    .max_rect(layout.content),
            );
            left.horizontal_wrapped(|ui| self.lyric_actions(ui, true));
            self.lyric_lines(&mut left, info, platform);
        } else if !self.settings.hide_player_thumbnail {
            self.full_cover(ui, &track, layout.content, info, platform);
        }
        self.full_controls(ui, &track, info, &layout);
        if lyrics && !self.show_lyrics_in_player {
            self.pet.keep_on_replaced_panel(ui.ctx(), platform);
        }
    }

    fn full_cover(
        &mut self,
        ui: &mut Ui,
        track: &Track,
        region: Rect,
        info: &PlaybackInfo,
        platform: egui::Id,
    ) {
        let side = region.width().min(region.height());
        if side < 10. {
            return;
        }
        let mut r = Rect::from_center_size(region.center(), Vec2::splat(side));
        let high = track
            .thumbnail_url
            .as_deref()
            .filter(|url| url.starts_with("https://"))
            .map(InnertubeClient::upgrade_thumbnail_quality)
            .map(egui::Image::new)
            .filter(|cover| {
                cover
                    .load_for_size(ui.ctx(), r.size())
                    .is_ok_and(|texture| texture.size().is_some())
            });
        let image = high.or_else(|| self.track_cover(ui.ctx(), track));
        let radius = self.settings.album_art_rounding.clamp(0., side * 0.5);
        if let Some(mut cover) = image {
            if let Some(size) = cover
                .load_for_size(ui.ctx(), r.size())
                .ok()
                .and_then(|texture| texture.size())
                .filter(|size| size.x > 0. && size.y > 0.)
            {
                if self.settings.crop_album_art {
                    let short = size.x.min(size.y);
                    cover = cover.uv(Rect::from_center_size(
                        Pos2::new(0.5, 0.5),
                        Vec2::new(short / size.x, short / size.y),
                    ));
                } else {
                    r = Rect::from_center_size(r.center(), size * (side / size.x.max(size.y)));
                }
                if self.settings.cover_ambient_light {
                    if let Some((texture, rect, tint)) =
                        self.paint_cover_ambient(ui.ctx(), &cover, info.is_playing, r)
                    {
                        let clip = region.expand(32.).intersect(ui.clip_rect());
                        ui.painter().with_clip_rect(clip).image(
                            texture.id(),
                            rect,
                            Rect::from_min_max(Pos2::ZERO, Pos2::new(1., 1.)),
                            tint,
                        );
                    }
                }
                cover.rounding(radius).paint_at(ui, r);
            } else {
                self.artwork(ui, track, r, radius);
            }
        } else {
            self.artwork(ui, track, r, radius);
        }
        let response = ui.interact(r, platform, Sense::click());
        let label = self.play_hint(info);
        ui::describe(ui, &response, label, None);
        ui::focus(ui, &response, radius);
        pet::register_surface(ui.ctx(), platform, response.interact_rect, false);
        if response
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(label)
            .clicked()
        {
            self.toggle_playback();
        }
    }

    fn full_controls(
        &mut self,
        ui: &mut Ui,
        track: &Track,
        info: &PlaybackInfo,
        layout: &LayoutRects,
    ) {
        let panel = layout.controls;
        let t = self.theme;
        let wide = layout.split;
        let short = panel.height() < 220.;
        let padding = if panel.width() >= 360. {
            space::LG
        } else {
            space::SM
        };
        let controls = panel.shrink2(Vec2::new(padding, space::SM));
        pet::register_surface(ui.ctx(), egui::Id::new(pet::PLAYER_PANEL), panel, false);
        let mut meta = controls;
        meta.max.y = meta.top() + if wide { 86. } else { 52. };
        meta.max.x -= 48.;
        let mut name = meta;
        name.max.y -= if wide { 32. } else { 22. };
        let mut artist = meta;
        artist.min.y = name.max.y;
        ui::line(
            ui,
            name,
            &track.title,
            ui::heading(if wide { 28. } else { 20. }),
            t.on_surface,
        );
        ui::line(
            ui,
            artist,
            &track.artist,
            FontId::proportional(if wide { 18. } else { 14. }),
            t.on_surface_variant,
        );
        let title = ui.interact(meta, ui.id().with("full-player-title"), Sense::hover());
        pet::register_track_text(ui.ctx(), title.id, meta);
        title.on_hover_text(format!("{} — {}", track.title, track.artist));
        let mut heart = ui.new_child(UiBuilder::new().max_rect(Rect::from_center_size(
            meta.right_center() + Vec2::new(28., 0.),
            Vec2::splat(36.),
        )));
        self.like_control(&mut heart, track);
        let mut deck = panel;
        deck.min.y = meta.bottom() + if wide { space::LG } else { space::XS };
        let glass = self.settings.player_bg_style == 0;
        if glass || self.settings.player_bg_style == 2 {
            ui.painter().rect(
                deck,
                shape::DECK,
                if glass {
                    t.glass_fill
                } else {
                    t.surface_container
                },
                if glass {
                    Stroke::new(1.0_f32, t.glass_rim)
                } else {
                    Stroke::NONE
                },
            );
        }
        let center = deck.center();
        let seek = Rect::from_center_size(
            Pos2::new(center.x, deck.top() + if wide { 30. } else { 18. }),
            Vec2::new(controls.width(), 26.),
        );
        self.timeline(ui, seek, info);
        let y = if wide { center.y - 4. } else { center.y - 6. };
        let row = Rect::from_center_size(
            Pos2::new(center.x, y),
            Vec2::new(controls.width().min(318.), 56.),
        );
        self.transport(ui, row, info, true, true);
        let bottom = Rect::from_center_size(
            Pos2::new(
                center.x,
                deck.bottom()
                    - if wide {
                        40.
                    } else if short {
                        20.
                    } else {
                        26.
                    },
            ),
            Vec2::new(controls.width() - 8., 36.),
        );
        let mut actions = ui.new_child(
            UiBuilder::new()
                .id_salt("full-player-actions")
                .max_rect(bottom)
                .layout(Layout::left_to_right(Align::Center)),
        );
        actions.spacing_mut().item_spacing.x = space::XS;
        let label = if self.show_lyrics_in_player {
            text("Показать обложку")
        } else {
            text("Текст песни")
        };
        if ui::icon_button(
            &mut actions,
            Icon::Lyrics,
            label,
            36.,
            self.show_lyrics_in_player,
        )
        .clicked()
        {
            self.show_lyrics_in_player = !self.show_lyrics_in_player;
        }
        if !track.id.starts_with("local:")
            && ui::icon(&mut actions, Icon::Add, text("Добавить в плейлист")).clicked()
        {
            self.open_playlist_picker(ui.ctx(), track.clone());
        }
        actions.with_layout(Layout::right_to_left(Align::Center), |ui| {
            self.volume_control(ui, ui.available_width() >= 142.);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn layout_keeps_lyrics_and_controls_apart_at_window_limits() {
        for width in [456., 540., 805., 806., 1040., 1912.] {
            for height in [282., 320., 388., 620., 964.] {
                let area = Rect::from_min_size(Pos2::new(12., 60.), Vec2::new(width, height));
                for expanded in [false, true] {
                    let layout = layout(area, expanded, true, &Default::default());
                    assert!(area.contains_rect(layout.controls));
                    assert!(area.contains_rect(layout.content));
                    assert!(!layout.controls.intersects(layout.content));
                    assert!(layout.controls.width() >= 280.);
                }
            }
        }
    }
}
