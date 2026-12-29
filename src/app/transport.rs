use super::*;
use crate::{
    i18n::text,
    theme::{self, shape, space},
    ui::{self, Icon},
};
use egui::{Align, Align2, FontId, Layout, Sense, Ui, UiBuilder};

fn volume_id() -> egui::Id {
    // The flyout must stay open when Tab moves from mute to its slider.
    egui::Id::new("player-volume-level")
}

fn strip(ui: &mut Ui, area: Rect, id: &str) -> Ui {
    let mut row = ui.new_child(
        UiBuilder::new()
            .id_salt(id)
            .max_rect(area)
            .layout(Layout::left_to_right(Align::Center)),
    );
    row.spacing_mut().item_spacing.x = space::XS;
    row
}

impl MetrolistApp {
    pub(super) fn player_bar(&mut self, ctx: &egui::Context, info: &PlaybackInfo, reveal: f32) {
        let w = ctx.screen_rect().width();
        let wide = w >= 840. && self.settings.new_mini_player_design;
        let inset = if w < 700. { 8. } else { 12. };
        let height = if wide { 92. } else { 84. };
        let broken = !self.player.is_alive();
        let extra = if broken { 38. } else { 0. };
        let t = self.theme;
        egui::TopBottomPanel::bottom("player_bar")
            .exact_height(height + inset + extra + 4.)
            .show_separator_line(false)
            .frame(egui::Frame::none().fill(t.surface))
            .show(ctx, |ui| {
                ui.spacing_mut().item_spacing.y = 0.;
                if broken {
                    ui.horizontal(|ui| {
                        ui.add_space(inset);
                        ui.colored_label(t.error, text("MPV плеер завершился"));
                        if ui.button(text("Перезапустить плеер")).clicked() {
                            match AudioPlayer::with_volume(self.settings.volume) {
                                Ok(player) => {
                                    player.set_speed(
                                        self.settings.playback_speed,
                                        self.settings.preserve_pitch,
                                    );
                                    player.set_repaint_context(ctx);
                                    self.player = player;
                                    self.playback_needs_restart = true;
                                }
                                Err(e) => self.status_message = Some(e),
                            }
                        }
                    });
                }
                let rect = Rect::from_min_size(
                    Pos2::new(
                        inset,
                        ui.max_rect().top() + 4. + extra + reveal * (inset - 2.),
                    ),
                    Vec2::new((w - 2. * inset).max(1.), height),
                );
                let black =
                    self.settings.mini_player_pure_black || self.settings.mini_player_bg_style == 1;
                // A user-requested black player needs its own light foreground even in light mode.
                if black {
                    self.theme = t.black_player(ctx);
                    ctx.data_mut(|d| d.insert_temp(egui::Id::new("cibitube.theme"), self.theme));
                }
                let mut deck = ui.new_child(UiBuilder::new().max_rect(rect));
                if black {
                    *deck.visuals_mut() = self.theme.visuals();
                }
                let fill = if black {
                    self.theme.surface
                } else if self.settings.mini_player_bg_style == 2 {
                    t.surface_container
                } else {
                    t.glass_fill
                };
                let rim = if black {
                    self.theme.separator
                } else if fill.is_opaque() {
                    Color32::TRANSPARENT
                } else {
                    t.glass_rim
                };
                deck.painter()
                    .rect(rect, shape::DECK, fill, Stroke::new(1.0_f32, rim));
                self.player_contents(&mut deck, rect, info, wide);
                if black {
                    self.theme = t;
                    ctx.data_mut(|d| d.insert_temp(egui::Id::new("cibitube.theme"), t));
                }
            });
    }

    fn player_contents(&mut self, ui: &mut Ui, rect: Rect, info: &PlaybackInfo, wide: bool) {
        let t = self.theme;
        let deck = rect.shrink2(Vec2::new(if wide { 16. } else { 10. }, 6.));
        let w = deck.width();
        let small = w < 630.;
        let side_button = self.can_show_panel(ui.ctx()) && self.current_track().is_some();
        let seek_width = (w * 0.39).clamp(280., 530.);
        let mid = if wide {
            deck.center().x
        } else if small {
            deck.center().x + 12.
        } else {
            deck.center().x
        };
        let y = if wide {
            deck.center().y - 12.
        } else {
            deck.center().y + 10.
        };
        let main_width = if wide {
            244.
        } else if small {
            116.
        } else {
            140.
        };
        let transport = Rect::from_center_size(Pos2::new(mid, y), Vec2::new(main_width, 48.));
        let seek = if wide {
            Rect::from_center_size(
                Pos2::new(mid, deck.bottom() - 11.),
                Vec2::new(seek_width, 22.),
            )
        } else {
            Rect::from_center_size(
                Pos2::new(deck.center().x, deck.top() + 10.),
                Vec2::new(w, 20.),
            )
        };
        self.timeline(ui, seek, info);
        let art_size = if wide {
            56.
        } else if small {
            38.
        } else {
            44.
        };
        let art = Rect::from_center_size(
            Pos2::new(
                deck.left() + art_size * 0.5,
                if wide { deck.center().y } else { y },
            ),
            Vec2::splat(art_size),
        );
        let mut left = Rect::from_center_size(art.center(), Vec2::new(art_size, art_size.max(44.)));
        left.max.x = transport.left() - 8.;
        left.min.x = art.right() + if small { 7. } else { 12. };
        let show_like_left = wide && left.width() > 175.;
        if show_like_left {
            left.max.x = (left.max.x - 42.).min(left.min.x + 200.);
        }
        let current = self.current_track().cloned();
        if let Some(track) = &current {
            self.artwork(
                ui,
                track,
                art,
                self.settings.album_art_rounding.min(art_size / 2.),
            );
            let cover = ui.interact(art, ui.id().with("cover-toggle"), Sense::click());
            ui::describe(ui, &cover, self.play_hint(info), None);
            ui::focus(ui, &cover, shape::COVER);
            if cover
                .on_hover_text(self.play_hint(info))
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .clicked()
            {
                self.toggle_playback();
            }
            ui::metadata(ui, left, &track.title, &track.artist, false);
            let name = ui.interact(left, ui.id().with("open-track"), Sense::click());
            ui::describe(ui, &name, text("Раскрыть плеер"), None);
            ui::focus(ui, &name, shape::FIELD);
            crate::pet::register_track_text(ui.ctx(), name.id, name.interact_rect);
            if name
                .on_hover_text(format!("{} — {}", track.title, track.artist))
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .clicked()
            {
                self.open_player();
            }
            if show_like_left {
                let area = Rect::from_center_size(
                    left.right_center() + Vec2::new(24., 0.),
                    Vec2::splat(36.),
                );
                self.like_control(&mut strip(ui, area, "mini-favorite"), track);
            }
        } else {
            ui.painter().rect_filled(art, shape::FIELD, t.surface_high);
            Icon::Music.paint(ui.painter(), art.center(), art_size * 0.5, t.secondary);
            ui::line(
                ui,
                left,
                if small {
                    text("Трек не выбран")
                } else {
                    text("Ничего не воспроизводится")
                },
                FontId::proportional(14.),
                t.on_surface_variant,
            );
        }
        self.transport(ui, transport, info, wide, false);
        let mut right = deck;
        right.min.x = transport.max.x + 4.;
        if !wide {
            right.min.y += 20.;
        }
        let mut controls = ui.new_child(
            UiBuilder::new()
                .max_rect(right)
                .layout(Layout::right_to_left(Align::Center)),
        );
        controls.spacing_mut().item_spacing.x = if small { 1. } else { 4. };
        if ui::icon(&mut controls, Icon::Expand, text("Раскрыть плеер")).clicked() {
            self.open_player();
        }
        if side_button
            && ui::icon_button(
                &mut controls,
                Icon::Queue,
                if self.settings.side_panel_open {
                    text("Скрыть панель")
                } else {
                    text("Показать очередь")
                },
                36.,
                self.settings.side_panel_open,
            )
            .clicked()
        {
            self.settings.side_panel_open = !self.settings.side_panel_open;
            self.settings.save();
        }
        // Fit the volume rail into the remaining width, keeping both track
        // actions reachable when a queue panel or the compact layout is used.
        let show_like = current.is_some() && !show_like_left;
        let show_add = w >= 510.
            && current
                .as_ref()
                .is_some_and(|t| !t.id.starts_with("local:"));
        let actions = f32::from(show_like) + f32::from(show_add);
        let inline = controls.available_width() >= 140. + 40. * actions;
        self.volume_control(&mut controls, inline);
        if let Some(track) = &current {
            if show_like && controls.available_width() >= 36. {
                self.like_control(&mut controls, track);
            }
            if show_add
                && controls.available_width() >= 36.
                && ui::icon(&mut controls, Icon::Add, text("Добавить в плейлист")).clicked()
            {
                self.open_playlist_picker(ui.ctx(), track.clone());
            }
        }
    }

    fn open_player(&mut self) {
        if self.active_tab != ActiveTab::NowPlaying {
            self.previous_tab = self.active_tab;
            self.active_tab = ActiveTab::NowPlaying;
        }
    }

    pub(super) fn like_control(&mut self, ui: &mut Ui, track: &Track) {
        let liked = self.library.is_liked(&track.id);
        if ui::icon_button(
            ui,
            if liked { Icon::Liked } else { Icon::Heart },
            Self::heart_hint(liked),
            36.,
            liked,
        )
        .clicked()
        {
            self.library.toggle_like(track.clone());
        }
    }

    pub(super) fn timeline(&mut self, ui: &mut Ui, rect: Rect, info: &PlaybackInfo) {
        let color = self.theme.on_surface_variant;
        let current = Self::format_time(info.position_secs);
        let total = if self.settings.show_remaining_time && info.duration_secs > info.position_secs
        {
            format!(
                "-{}",
                Self::format_time(info.duration_secs - info.position_secs)
            )
        } else {
            Self::format_time(info.duration_secs)
        };
        let pad = if total.len() > 6 || current.len() > 5 {
            62.
        } else {
            48.
        };
        for (center, time) in [
            (rect.left_center() + Vec2::new(pad / 2., 0.), current),
            (rect.right_center() - Vec2::new(pad / 2., 0.), total),
        ] {
            ui.painter().text(
                center,
                Align2::CENTER_CENTER,
                time,
                FontId::proportional(12.),
                color,
            );
        }
        let seek = rect.shrink2(Vec2::new(pad, 0.));
        let mut child = strip(ui, seek, "seek");
        if info.duration_secs <= 0. {
            child.disable();
        }
        self.render_playback_slider(&mut child, seek.width(), seek.height(), info);
    }

    pub(super) fn play_hint(&self, info: &PlaybackInfo) -> &'static str {
        if info.is_playing {
            text("Пауза")
        } else {
            text("Воспроизвести")
        }
    }

    pub(super) fn transport(
        &mut self,
        ui: &mut Ui,
        area: Rect,
        info: &PlaybackInfo,
        extras: bool,
        expanded: bool,
    ) {
        let t = self.theme;
        let button = if expanded {
            56.
        } else if area.width() < 130. {
            40.
        } else {
            46.
        };
        let small = if area.width() < 130. {
            32.
        } else if expanded {
            44.
        } else {
            38.
        };
        let n = if extras { 4. } else { 2. };
        let mut row = strip(ui, area, "transport");
        row.spacing_mut().item_spacing.x = ((area.width() - button - small * n) / n).max(0.);
        if self.queue.is_empty() {
            row.disable();
        }
        if extras {
            let hint = if self.shuffle_state {
                text("Выключить перемешивание")
            } else {
                text("Перемешать очередь")
            };
            if ui::icon_button(&mut row, Icon::Shuffle, hint, small, self.shuffle_state).clicked() {
                self.shuffle_state = !self.shuffle_state;
                if self.shuffle_state {
                    self.shuffle_queue();
                }
                self.save_queue_state();
            }
        }
        if ui::icon_button(
            &mut row,
            Icon::Previous,
            text("Предыдущий трек"),
            small,
            false,
        )
        .clicked()
        {
            self.play_prev();
        }
        let (r, play) = row.allocate_exact_size(Vec2::splat(button), Sense::click());
        let hint = self.play_hint(info);
        ui::describe(&row, &play, hint, None);
        crate::pet::register_surface(row.ctx(), play.id, play.interact_rect, true);
        let (bg, fg) = match self.settings.player_buttons_color_style {
            1 => (t.on_surface, t.surface),
            2 => (t.secondary, t.on_secondary),
            _ => (t.primary, t.on_primary),
        };
        let pressed = play.is_pointer_button_down_on();
        let fill = if pressed {
            theme::mix(bg, fg, 0.14)
        } else if play.hovered() {
            theme::mix(bg, fg, 0.06)
        } else {
            bg
        };
        let rect = if pressed { r.shrink(2.) } else { r };
        let playing = crate::motion::toggle(
            row.ctx(),
            egui::Id::new("play-state"),
            info.is_playing,
            t.motion,
        );
        let rounding = button * egui::lerp(0.5..=0.36, playing);
        row.painter().rect_filled(rect, rounding, fill);
        if play.has_focus() {
            row.painter()
                .rect_stroke(r.expand(3.), rounding + 3., Stroke::new(2.0_f32, t.primary));
        }
        ui::play_pause(
            row.painter(),
            rect.center(),
            rect.width() * 0.55,
            fg,
            playing,
        );
        if play
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(hint)
            .clicked()
        {
            self.toggle_playback();
        }
        if ui::icon_button(&mut row, Icon::Next, text("Следующий трек"), small, false).clicked()
        {
            self.play_next();
        }
        if extras {
            let (glyph, hint) = match self.repeat_mode {
                1 => (Icon::Repeat, text("Повторять текущий трек")),
                2 => (Icon::RepeatOne, text("Выключить повтор")),
                _ => (Icon::Repeat, text("Повторять очередь")),
            };
            if ui::icon_button(&mut row, glyph, hint, small, self.repeat_mode != 0).clicked() {
                self.repeat_mode = (self.repeat_mode + 1) % 3;
                self.save_queue_state();
            }
        }
    }

    pub(super) fn volume_control(&mut self, ui: &mut Ui, inline: bool) {
        let muted = self.settings.volume <= 0.;
        if inline {
            self.volume_slider(ui, false);
        }
        let hint = if muted {
            text("Включить звук")
        } else {
            text("Выключить звук")
        };
        let glyph = if muted { Icon::Muted } else { Icon::Volume };
        let response = ui::icon(ui, glyph, hint);
        if response.clicked() {
            if muted {
                self.settings.volume = self.pre_mute_volume.max(1.);
            } else {
                self.pre_mute_volume = self.settings.volume;
                self.settings.volume = 0.;
            }
            self.player.set_volume(self.settings.volume);
            self.settings.save();
        }
        self.adjust_volume_with_wheel(ui, &response);
        if inline {
            self.volume_popup_open = false;
            return;
        }
        let anchor = response.rect.center_top();
        let popup = Rect::from_center_size(anchor - Vec2::new(0., 87.), Vec2::new(70., 174.));
        let inside = ui.input(|i| {
            i.pointer
                .hover_pos()
                .is_some_and(|p| popup.union(response.rect).expand(4.).contains(p))
        });
        let opened = response.hovered()
            || response.has_focus()
            || ui.memory(|m| m.has_focus(volume_id()))
            || (self.volume_popup_open && (inside || ui.ctx().is_using_pointer()));
        self.volume_popup_open = opened;
        if opened {
            egui::Area::new(egui::Id::new("volume-flyout"))
                .order(egui::Order::Foreground)
                .fixed_pos(popup.min)
                .movable(false)
                .show(ui.ctx(), |ui| {
                    egui::Frame::popup(ui.style()).show(ui, |ui| {
                        ui.set_width(50.);
                        ui.vertical_centered(|ui| {
                            ui.label(format!("{:.0}%", self.settings.volume));
                            self.volume_slider(ui, true);
                        });
                    });
                });
        }
    }

    pub(crate) fn speed_controls(&mut self, ui: &mut Ui) {
        ui.label(
            RichText::new(crate::i18n::tr(&self.settings.ui_language).player_speed)
                .font(ui::heading(16.)),
        );
        let mut changed = false;
        ui.horizontal_wrapped(|ui| {
            for speed in [0.5, 0.75, 1., 1.25, 1.5, 2.] {
                let selected = (self.settings.playback_speed - speed).abs() < 0.05;
                if ui.selectable_label(selected, format!("{speed}×")).clicked() {
                    self.settings.playback_speed = speed;
                    changed = true;
                }
            }
        });
        changed |= ui
            .checkbox(
                &mut self.settings.preserve_pitch,
                text("Сохранять тональность звука при изменении скорости"),
            )
            .changed();
        if changed {
            self.player
                .set_speed(self.settings.playback_speed, self.settings.preserve_pitch);
            self.settings.save();
        }
    }

    fn volume_slider(&mut self, ui: &mut Ui, vertical: bool) {
        let t = self.theme;
        let size = if vertical {
            Vec2::new(34., 116.)
        } else {
            Vec2::new(96., 34.)
        };
        let (r, _) = ui.allocate_exact_size(size, Sense::hover());
        let mut response = ui.interact(r, volume_id(), Sense::click_and_drag());
        let rail = r.shrink(7.);
        self.adjust_volume_with_wheel(ui, &response);
        let mut volume = self.settings.volume;
        if response.clicked() || response.dragged() || response.drag_stopped() {
            if let Some(p) = response.interact_pointer_pos() {
                let fraction = if vertical {
                    (rail.bottom() - p.y) / rail.height()
                } else {
                    (p.x - rail.left()) / rail.width()
                };
                volume = f64::from((fraction.clamp(0., 1.) * 100.).round());
            }
        }
        if response.has_focus() {
            ui::lock_arrows(ui, &response, true);
            ui.input_mut(|input| {
                use egui::Key::*;
                for (key, delta) in [
                    (ArrowLeft, -5.),
                    (ArrowDown, -5.),
                    (ArrowRight, 5.),
                    (ArrowUp, 5.),
                ] {
                    if input.consume_key(egui::Modifiers::NONE, key) {
                        volume = (volume + delta).clamp(0., 100.);
                    }
                }
            });
        }
        if volume != self.settings.volume {
            self.settings.volume = volume;
            self.player.set_volume(volume);
            response.mark_changed();
        }
        if response.drag_stopped() || (response.changed() && !response.dragged()) {
            self.settings.save();
        }
        response.widget_info(|| egui::WidgetInfo::slider(true, volume, text("Громкость")));
        let (a, b) = if vertical {
            (rail.center_bottom(), rail.center_top())
        } else {
            (rail.left_center(), rail.right_center())
        };
        let point = a + (b - a) * (volume / 100.) as f32;
        let fill = |a: Pos2, b: Pos2, color| {
            ui.painter()
                .line_segment([a, b], Stroke::new(4.0_f32, color));
            ui.painter().circle_filled(a, 2., color);
            ui.painter().circle_filled(b, 2., color);
        };
        fill(a, b, t.outline);
        fill(a, point, t.primary);
        ui.painter().circle_filled(
            point,
            if response.hovered() || response.dragged() {
                7.
            } else {
                5.5
            },
            t.primary,
        );
        ui::focus(ui, &response, shape::FIELD);
        response
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(format!("{} · {volume:.0}%", text("Громкость")));
    }
}
