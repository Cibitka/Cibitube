use super::*;
use egui::{pos2, Color32};
fn edition_switch(ui: &mut egui::Ui, value: &mut bool, label: &str, accent: Color32) -> bool {
    ui.horizontal(|ui| {
        let (rect, mut response) =
            ui.allocate_exact_size(Vec2::new(36.0, 20.0), egui::Sense::click());
        let caption = ui.add(egui::Label::new(label).wrap().sense(egui::Sense::click()));
        let clicked = response.clicked() || caption.clicked();
        if clicked {
            *value = !*value;
            response.mark_changed();
        }
        response.widget_info(|| {
            egui::WidgetInfo::selected(egui::WidgetType::Checkbox, ui.is_enabled(), *value, label)
        });
        let t = crate::theme::Theme::of(ui);
        let progress = crate::motion::toggle(ui.ctx(), response.id, *value, t.motion);
        let (bg, fg) = if *value {
            (accent, t.on_primary)
        } else {
            (t.surface_container, t.on_surface_variant)
        };
        ui.painter().rect(
            rect,
            10.,
            bg,
            egui::Stroke::new(1.0_f32, if *value { accent } else { t.outline }),
        );
        ui.painter().circle_filled(
            pos2(rect.left() + 10. + 16. * progress, rect.center().y),
            if response.hovered() || caption.hovered() {
                8.
            } else {
                6.5
            },
            fg,
        );
        ui::focus(ui, &response, 10.);
        ui::focus(ui, &caption, shape::COVER);
        clicked
    })
    .inner
}
impl MetrolistApp {
    pub(super) fn ambient_settings(&mut self, ui: &mut Ui) {
        ui.add_space(12.);
        ui.separator();
        let en = self.settings.ui_language == "en";
        if ui
            .checkbox(
                &mut self.settings.cover_ambient_light,
                if en {
                    "Ambient cover lighting"
                } else {
                    text("Подсветка вокруг обложки")
                },
            )
            .changed()
        {
            self.settings.save();
        }

        let ambient_enabled = self.settings.cover_ambient_light;
        let mut ambient_changed = false;
        for (value, label) in [
            (
                &mut self.settings.ambient_pulse_strength,
                if en {
                    "Pulse strength"
                } else {
                    text("Сила импульсов")
                },
            ),
            (
                &mut self.settings.ambient_density,
                if en {
                    "Density"
                } else {
                    text("Плотность")
                },
            ),
            (
                &mut self.settings.ambient_blur,
                if en { "Blur" } else { text("Размытие") },
            ),
        ] {
            ambient_changed |= ui
                .add_enabled(
                    ambient_enabled,
                    egui::Slider::new(value, 0..=100).suffix("%").text(label),
                )
                .changed();
        }
        if ambient_changed {
            self.settings.save();
        }
    }

    pub(super) fn player_settings(&mut self, ui: &mut Ui) {
        if ui
            .checkbox(
                &mut self.settings.new_mini_player_design,
                text("Расширенное управление в мини-плеере"),
            )
            .changed()
        {
            self.settings.save();
        }

        ui.horizontal_wrapped(|ui| {
            ui.label(text("Стиль фона мини-плеера:"));
            let bg_styles = [
                text("Тонированный"),
                text("Чистый черный"),
                text("Сплошной"),
            ];
            for (i, name) in bg_styles.iter().enumerate() {
                if ui
                    .selectable_label(self.settings.mini_player_bg_style == i, *name)
                    .clicked()
                {
                    self.settings.mini_player_bg_style = i;
                    self.settings.save();
                }
            }
        });

        ui.add_space(4.0);
        if ui
            .checkbox(
                &mut self.settings.new_player_design,
                text("Две колонки в широком плеере"),
            )
            .changed()
        {
            self.settings.save();
        }

        ui.horizontal_wrapped(|ui| {
            ui.label(text("Стиль фона плеера:"));
            let bg_styles = [
                text("Тонированный"),
                text("Чистый черный"),
                text("Сплошной"),
            ];
            for (i, name) in bg_styles.iter().enumerate() {
                if ui
                    .selectable_label(self.settings.player_bg_style == i, *name)
                    .clicked()
                {
                    self.settings.player_bg_style = i;
                    self.settings.save();
                }
            }
        });

        ui.add_space(4.0);
        if ui
            .checkbox(
                &mut self.settings.hide_player_thumbnail,
                text("Скрыть миниатюру плеера"),
            )
            .changed()
        {
            self.settings.save();
        }
        if ui
            .checkbox(
                &mut self.settings.crop_album_art,
                text("Обрезать обложку альбома (1:1)"),
            )
            .changed()
        {
            self.settings.save();
        }

        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            ui.label(text("Цветовой стиль кнопок плеера:"));
            let btn_styles = [text("Акцентный"), text("Монохромный"), text("Адаптивный")];
            for (i, name) in btn_styles.iter().enumerate() {
                if ui
                    .selectable_label(self.settings.player_buttons_color_style == i, *name)
                    .clicked()
                {
                    self.settings.player_buttons_color_style = i;
                    self.settings.save();
                }
            }
        });

        ui.horizontal_wrapped(|ui| {
            ui.label(text("Стиль ползунка плеера:"));
            let slider_styles = [text("Прямой"), text("Волнистый (Змейка)"), text("Тонкий")];
            for (i, name) in slider_styles.iter().enumerate() {
                if ui
                    .selectable_label(self.settings.slider_style == i, *name)
                    .clicked()
                {
                    self.settings.slider_style = i;
                    self.settings.save();
                }
            }
        });

        ui.add_space(4.0);
        if ui
            .checkbox(
                &mut self.settings.experimental_lyrics,
                text("Экспериментальный текст"),
            )
            .changed()
        {
            self.settings.save();
        }

        if ui
            .checkbox(
                &mut self.settings.show_remaining_time,
                text("Отображать оставшееся время трека (-01:23)"),
            )
            .changed()
        {
            self.settings.save();
        }

        ui.horizontal_wrapped(|ui| {
            ui.label(text("Скругление обложек:"));
            let roundings = [
                (4.0, "4 px"),
                (8.0, "8 px"),
                (16.0, "16 px"),
                (24.0, text("Круглые")),
            ];
            for (r, label) in roundings {
                if ui
                    .selectable_label((self.settings.album_art_rounding - r).abs() < 0.5, label)
                    .clicked()
                {
                    self.settings.album_art_rounding = r;
                    self.settings.save();
                }
            }
        });
        ui.horizontal_wrapped(|ui| {
            ui.label(text("Углы большой обложки в полноэкранном плеере"));
            let mut radius = self
                .settings
                .full_cover_radius
                .unwrap_or(self.settings.album_art_rounding);
            if ui
                .add(
                    egui::Slider::new(&mut radius, 0.0..=160.0)
                        .integer()
                        .suffix(" px"),
                )
                .changed()
            {
                self.settings.full_cover_radius = Some(radius);
                self.settings.save();
            }
            if ui.button(text("Сброс")).clicked() {
                self.settings.full_cover_radius = None;
                self.settings.save();
            }
        });
    }

    pub(super) fn lyrics_settings(&mut self, ui: &mut Ui) {
        ui.horizontal_wrapped(|ui| {
            ui.label(text("Расположение текста песни:"));
            let pos_names = [text("По центру"), text("По левому краю")];
            for (i, name) in pos_names.iter().enumerate() {
                if ui
                    .selectable_label(self.settings.lyrics_position == i, *name)
                    .clicked()
                {
                    self.settings.lyrics_position = i;
                    self.settings.save();
                }
            }
        });

        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
    ui.label(text("Сдвиг текста для всех треков"));
    if ui
        .add(
            egui::DragValue::new(&mut self.settings.lyrics_manual_offset_ms)
                .speed(25)
                .range(-300_000..=300_000)
                .suffix(text(" мс")),
        )
        .on_hover_text(text("Этот сдвиг применяется ко всем трекам с таймингами. Поправка отдельного трека прибавляется к нему."))
        .changed()
    {
        self.settings.save();
    }
    if ui.selectable_label(self.settings.lyrics_manual_offset_ms == 0, text("0 мс"))
        .on_hover_text(text("Сбросить сдвиг")).clicked()
    {
        self.settings.lyrics_manual_offset_ms = 0;
        self.settings.save();
    }
});

        if let Some(track) = self.current_track() {
            ui.label(crate::localized_format!(
                "Текущий трек · {}",
                "Current track · {}",
                track.title
            ));
            self.render_lyric_timing_controls(ui);
        }

        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            ui.label(text("Анимация подсветки текста:"));
            let anim_modes = [
                text("По буквам (бета)"),
                text("По словам"),
                text("По строчкам"),
                text("Без анимации"),
            ];
            for (i, name) in anim_modes.iter().enumerate() {
                if ui
                    .selectable_label(self.settings.lyrics_animation_mode == i, *name)
                    .clicked()
                {
                    self.settings.lyrics_animation_mode = i;
                    self.settings.save();
                }
            }
        });

        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            ui.label(text("Источник текстов по умолчанию:"));
            let sources = [
                (0, text("Автоматически")),
                (1, "LRCLIB"),
                (2, "QQ"),
                (3, "TTML"),
                (4, "KuGou"),
                (5, "LrcMux"),
            ];
            for (val, name) in sources {
                if ui
                    .selectable_label(self.settings.lyrics_source_mode == val, name)
                    .clicked()
                {
                    self.settings.lyrics_source_mode = val;
                    self.settings.save();
                    self.trigger_lyrics_search(false);
                }
            }
        });

        ui.add_space(4.0);
        if ui
            .checkbox(
                &mut self.settings.lyrics_respect_artist_position,
                text("Учитывать позиционирование исполнителя"),
            )
            .changed()
        {
            self.settings.save();
        }
        if ui
            .checkbox(
                &mut self.settings.lyrics_change_on_tap,
                text("Перемотка трека по клику на строку текста"),
            )
            .changed()
        {
            self.settings.save();
        }
        if ui
            .checkbox(
                &mut self.settings.lyrics_auto_scroll,
                text("Автоматическая плавная прокрутка текста"),
            )
            .changed()
        {
            self.settings.save();
        }
    }

    pub(super) fn window_settings(&mut self, ui: &mut Ui) {
        ui.horizontal_wrapped(|ui| {
            ui.label(text("Вкладка навигации по умолчанию:"));
            let nav_tabs = [text("Главная"), text("Медиатека"), text("Любимые треки")];
            for (i, name) in nav_tabs.iter().enumerate() {
                if ui
                    .selectable_label(self.settings.default_nav_tab == i, *name)
                    .clicked()
                {
                    self.settings.default_nav_tab = i;
                    self.settings.save();
                }
            }
        });

        ui.add_space(4.0);
        if ui
            .checkbox(
                &mut self.settings.slim_nav_bar,
                text("Компактная боковая панель навигации"),
            )
            .changed()
        {
            self.settings.save();
        }

        ui.add_space(space::XS);
        ui.horizontal_wrapped(|ui| {
            ui.label(text("Размер ячейки сетки библиотеки:"));
            let grid_sizes = [text("Маленький"), text("Средний"), text("Большой")];
            for (i, name) in grid_sizes.iter().enumerate() {
                if ui
                    .selectable_label(self.settings.grid_cell_size == i, *name)
                    .clicked()
                {
                    self.settings.grid_cell_size = i;
                    self.settings.save();
                }
            }
        });
    }

    pub(super) fn navigation_settings(&mut self, ui: &mut Ui) {
        let en = self.settings.ui_language == "en";
        let strings = crate::i18n::tr(&self.settings.ui_language);

        ui.label(if en {
            "Choose which tabs to show. Settings is always visible."
        } else {
            text("Выбери, какие вкладки показывать. «Настройки» видны всегда.")
        });
        let tabs = [
            (&mut self.settings.show_nav_search, strings.nav_search),
            (
                &mut self.settings.show_nav_liked,
                if en {
                    "Liked Songs"
                } else {
                    text("Любимые треки")
                },
            ),
            (&mut self.settings.show_nav_playlists, strings.nav_library),
            (
                &mut self.settings.show_nav_queue,
                if en { "Queue" } else { text("Очередь") },
            ),
            (
                &mut self.settings.show_nav_wave,
                if en {
                    "My wave"
                } else {
                    text("Своя волна")
                },
            ),
            (
                &mut self.settings.show_nav_lyrics,
                strings.player_lyrics_tab,
            ),
            (&mut self.settings.show_nav_downloads, strings.nav_downloads),
        ];
        let mut changed = false;
        for (visible, label) in tabs {
            changed |= ui.checkbox(visible, label).changed();
        }
        if changed {
            self.settings.save();
        }
        ui.add_space(12.0);
    }

    pub(super) fn audio_settings(&mut self, ui: &mut Ui) {
        ui.horizontal_wrapped(|ui| {
            ui.label(text("Качество потока:"));
            egui::ComboBox::from_id_salt("quality_setting")
                .selected_text(&self.settings.audio_quality)
                .show_ui(ui, |ui| {
                    for q in [
                        "High (320 kbps Opus)",
                        "Standard (192 kbps)",
                        "Low (128 kbps)",
                    ] {
                        if ui
                            .selectable_value(&mut self.settings.audio_quality, q.to_string(), q)
                            .clicked()
                        {
                            self.settings.save();
                        }
                    }
                });
        });

        ui.add_space(4.0);
        if ui
            .checkbox(
                &mut self.settings.sponsorblock_enabled,
                text("SponsorBlock (автоматический пропуск немузыкальных фрагментов)"),
            )
            .changed()
        {
            self.settings.save();
        }

        let en = self.settings.ui_language == "en";
        let edition_label = if en {
            "Prefer uncensored versions"
        } else {
            "Предпочитать версии без цензуры"
        };
        if edition_switch(
            ui,
            &mut self.settings.prefer_explicit,
            edition_label,
            self.theme.primary,
        ) {
            self.settings.save();
        }
        ui.small(if en {
    "For streaming, look for a matching Explicit recording. If unavailable, play the selected track. Local files stay unchanged."
} else {
    "При прослушивании онлайн ищет совпадающую запись с пометкой Explicit. Если её нет, играет выбранный трек. Локальные файлы не меняются."
});
        ui.add_space(space::XS);
        let original_label = if en {
            "Show original tracks first"
        } else {
            "Искать оригинал трека"
        };
        if edition_switch(
            ui,
            &mut self.settings.prefer_originals,
            original_label,
            self.theme.primary,
        ) {
            self.settings.save();
        }
        ui.small(if en {
    "Rank studio recordings above remixes, covers and live versions in Home and My Wave searches."
} else {
    "На главной и в «Своей волне» показывает студийные записи выше ремиксов, каверов и концертных версий."
});
        ui.add_space(space::XS);
        let normalize_changed = ui
            .checkbox(
                &mut self.settings.audio_normalization,
                if en {
                    "Normalize loudness"
                } else {
                    text("Выравнивать громкость")
                },
            )
            .changed();
        let silence_changed = ui.checkbox(
    &mut self.settings.skip_silence,
    if en { "Skip long silences" } else { text("Пропускать долгую тишину") },
).on_hover_text(if en {
    "Shortens quiet gaps longer than 0.8 seconds, including at the end."
} else {
    text("Сокращает паузы тише −55 дБ длительностью от 0,8 с, в том числе в конце трека.")
}).changed();
        if normalize_changed || silence_changed {
            self.settings.save();
        }

        let mut fades_changed = false;
        for (seconds, title) in [
            (
                &mut self.settings.fade_in_seconds,
                if en {
                    "Fade in"
                } else {
                    text("Нарастание в начале")
                },
            ),
            (
                &mut self.settings.fade_out_seconds,
                if en {
                    "Fade out"
                } else {
                    text("Затухание в конце")
                },
            ),
        ] {
            fades_changed |= ui
                .add(
                    egui::Slider::new(seconds, 0.0..=15.0)
                        .step_by(0.5)
                        .suffix(if en { " s" } else { text(" с") })
                        .text(title),
                )
                .changed();
        }
        if fades_changed {
            self.settings.save();
        }

        ui.add_space(space::XS);
        self.speed_controls(ui);
        ui.add_space(crate::theme::space::MD);
        self.sleep_controls(ui);
    }
}
#[cfg(test)]
mod edition_tests {
    use super::*;

    #[test]
    fn switch_and_caption_both_toggle_the_preference() {
        let ctx = egui::Context::default();
        let mut enabled = false;
        for x in [20., 64.] {
            let pos = pos2(x, 18.);
            for frame in [None, Some(true), Some(false)] {
                let mut input = egui::RawInput::default();
                input.events.push(egui::Event::PointerMoved(pos));
                if let Some(pressed) = frame {
                    input.events.push(egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    });
                }
                let _ = ctx.run(input, |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        edition_switch(
                            ui,
                            &mut enabled,
                            "Prefer uncensored versions",
                            Color32::GREEN,
                        );
                    });
                });
            }
            assert_eq!(enabled, x == 20.);
        }
    }
}
