use crate::app::MetrolistApp;
use crate::models::{LyricsLine, PlaybackInfo};
use crate::{
    i18n::text,
    theme::{shape, space},
    ui::{self, Icon},
};
use eframe::egui::{self, RichText};

// Leave time to display the fully sung line before the next line becomes active.
fn highlight_end(start_ms: u64, end_ms: Option<u64>, next_start_ms: Option<u64>) -> u64 {
    let end = end_ms
        .or(next_start_ms)
        .unwrap_or_else(|| start_ms.saturating_add(4_000));
    if let Some(next) = next_start_ms.filter(|&next| next > start_ms) {
        let hold_ms = ((next - start_ms) / 4).min(120);
        end.min(next - hold_ms).max(start_ms.saturating_add(1))
    } else {
        end.max(start_ms.saturating_add(1))
    }
}

fn highlighted_word_count(progress: f32, word_count: usize) -> usize {
    // Highlight each word at the start of its slice, including the last word.
    ((progress * word_count as f32).floor() as usize + 1).min(word_count)
}

// Text is split at UTF-8 boundaries. Progress never changes the row geometry.
fn sung_bytes(value: &str, progress: f32, by_word: bool) -> usize {
    let fraction = progress.clamp(0., 1.);
    if by_word {
        let chunks = value.split_inclusive(char::is_whitespace);
        let count = highlighted_word_count(fraction, chunks.clone().count());
        chunks.take(count).map(str::len).sum()
    } else {
        let count = (fraction * value.chars().count() as f32).round() as usize;
        value
            .char_indices()
            .nth(count)
            .map_or(value.len(), |(i, _)| i)
    }
}

fn progress(now: u64, start: u64, end: u64) -> f32 {
    now.saturating_sub(start) as f32 / end.saturating_sub(start).max(1) as f32
}

impl MetrolistApp {
    fn lyric_animation(&self) -> usize {
        if self.theme.appearance.reduce_motion {
            3
        } else {
            self.settings.lyrics_animation_mode
        }
    }

    fn highlight(
        &self,
        line: &LyricsLine,
        next: Option<u64>,
        ms: i64,
        size: f32,
    ) -> egui::text::LayoutJob {
        let mut job = egui::text::LayoutJob::default();
        let mode = self.lyric_animation();
        let t = self.theme;
        let mut split = |s: &str, bytes: usize| {
            let (sung, waiting) = s.split_at(bytes);
            for (part, color) in [(sung, t.primary), (waiting, t.on_surface_variant)] {
                if !part.is_empty() {
                    job.append(
                        part,
                        0.,
                        egui::TextFormat {
                            font_id: ui::heading(size),
                            color,
                            ..Default::default()
                        },
                    );
                }
            }
        };
        let now = ms.max(0) as u64;
        if mode >= 2 {
            split(&line.text, line.text.len());
        } else if let Some(words) = line.words.as_ref().filter(|v| !v.is_empty()) {
            for (index, word) in words.iter().enumerate() {
                let end = if index + 1 == words.len() {
                    highlight_end(word.start_ms, Some(word.end_ms), next)
                } else {
                    word.end_ms
                };
                let n = if now < word.start_ms {
                    0
                } else if now >= end || mode == 1 {
                    word.text.len()
                } else {
                    sung_bytes(&word.text, progress(now, word.start_ms, end), false)
                };
                split(&word.text, n);
            }
        } else {
            let end = highlight_end(line.start_ms, line.end_ms, next);
            split(
                &line.text,
                sung_bytes(&line.text, progress(now, line.start_ms, end), mode == 1),
            );
        }
        job
    }
    pub(crate) fn scroll_to_active_lyric(
        &self,
        ui: &egui::Ui,
        track_id: Option<&str>,
        index: usize,
        response: &egui::Response,
    ) {
        let id = ui.make_persistent_id("lyrics-last-scroll-target");
        let size = ui.clip_rect().size();
        let target = egui::Id::new((
            track_id,
            index,
            size.x.round() as i32,
            size.y.round() as i32,
        ));
        let changed = ui.ctx().data_mut(|data| {
            if !self.settings.lyrics_auto_scroll {
                data.remove::<egui::Id>(id);
                return false;
            }
            if data.get_temp::<egui::Id>(id) == Some(target) {
                return false;
            }
            data.insert_temp(id, target);
            true
        });
        if changed {
            response.scroll_to_me(Some(egui::Align::Center));
        }
    }

    pub(crate) fn lyric_timing_badge(lyrics: &crate::models::Lyrics, mode: usize) -> String {
        let timing = if !lyrics.is_synced {
            crate::i18n::text("Без синхронизации")
        } else if lyrics.is_word_synced() {
            match mode {
                0 => crate::i18n::text("Тайминги слов • подсветка букв"),
                1 => crate::i18n::text("По словам"),
                _ => crate::i18n::text("По строкам"),
            }
        } else if mode <= 1 {
            crate::i18n::text("Тайминги строк • караоке приблизительное")
        } else {
            crate::i18n::text("По строкам")
        };
        format!("{} • {timing}", crate::i18n::message(&lyrics.source_name))
    }

    fn lyric_track_offset(&self) -> i64 {
        self.current_track()
            .and_then(|track| self.library.lyric_track_offsets.get(&track.id))
            .copied()
            .unwrap_or(0)
    }

    pub(crate) fn lyric_total_offset(&self, lyrics: &crate::models::Lyrics) -> i64 {
        lyrics
            .offset_ms
            .saturating_add(self.settings.lyrics_manual_offset_ms)
            .saturating_add(self.lyric_track_offset())
    }

    pub(crate) fn save_lyric_track_offset(&mut self, offset: i64) {
        let Some(id) = self.current_track().map(|track| track.id.clone()) else {
            return;
        };
        if offset == 0 {
            self.library.lyric_track_offsets.remove(&id);
        } else {
            self.library
                .lyric_track_offsets
                .insert(id, offset.clamp(-300_000, 300_000));
        }
        self.library.save();
    }

    pub(crate) fn render_lyric_timing_controls(&mut self, ui: &mut egui::Ui) {
        if self.current_track().is_none() {
            return;
        }
        let original = self.lyric_track_offset();
        let mut seconds = original as f64 / 1000.0;
        // Keep a full lyric line visible beside a large pet in the compact player.
        let inline_label = ui.available_width() >= 360.0;
        if !inline_label {
            ui.label(crate::i18n::text("Поправка трека"));
        }
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            if inline_label {
                ui.label(crate::i18n::text("Поправка трека")).on_hover_text(crate::i18n::text(
                    "Прибавляется к общему сдвигу и автоматически восстанавливается для этого трека.",
                ));
            }
            ui.spacing_mut().button_padding = egui::vec2(4.,4.);
            let width = ((ui.available_width() - 12.0) / 4.0).clamp(32.0, 72.0);
            ui.spacing_mut().interact_size.x = width;
            let control_size = egui::vec2(width, 32.0);
            if ui
                .add_sized(control_size, egui::Button::new(crate::i18n::text("−0,5")))
                .clicked()
            {
                seconds -= 0.5;
            }
            ui.add_sized(
                control_size,
                egui::DragValue::new(&mut seconds)
                    .speed(0.1)
                    .range(-300.0..=300.0)
                    .min_decimals(1)
                    .max_decimals(3)
                    .suffix(crate::i18n::text(" с")),
            )
            .on_hover_text(crate::i18n::text(
                "Если текст отстаёт, введите положительный сдвиг. Например, +45 с.",
            ));
            if ui
                .add_sized(control_size, egui::Button::new(crate::i18n::text("+0,5")))
                .clicked()
            {
                seconds += 0.5;
            }
            if ui
                .add_sized(control_size, egui::Button::new(crate::i18n::text("Сброс")))
                .on_hover_text(crate::i18n::text(
                    "Убрать поправку трека и оставить общий сдвиг.",
                ))
                .clicked()
            {
                seconds = 0.0;
            }
        });
        let offset = ((seconds * 1000.0).round() as i64).clamp(-300_000, 300_000);
        if offset != original {
            self.save_lyric_track_offset(offset);
        }
        let base = self.settings.lyrics_manual_offset_ms;
        ui.label(
            RichText::new(crate::localized_format!(
                "Для всех: {base:+} мс  ·  Итог: {:+} мс", "Default: {base:+} ms  ·  Total: {:+} ms",
                base.saturating_add(offset)
            )).small(),
        ).on_hover_text(crate::i18n::text("Сумма общего сдвига и поправки трека. Метка [offset] в файле текста учитывается отдельно."));
    }

    fn lyric_source(&mut self, ui: &mut egui::Ui) {
        let options = [
            text("Автоматически"),
            "LRCLIB",
            "Better Lyrics (QQ)",
            "Better Lyrics (TTML)",
            "Better Lyrics (KuGou)",
            "LrcMux",
        ];
        let picked = self.settings.lyrics_source_mode;
        let name = options.get(picked).unwrap_or(&options[0]);
        egui::ComboBox::from_id_salt("lyric-source")
            .width(173.)
            .truncate()
            .selected_text(*name)
            .show_ui(ui, |ui| {
                for (id, name) in options.iter().enumerate() {
                    if ui.selectable_label(picked == id, *name).clicked() {
                        self.settings.lyrics_source_mode = id;
                        self.settings.save();
                        self.trigger_lyrics_search(false);
                    }
                }
            })
            .response
            .on_hover_text(text("Источник текста"));
    }

    pub(crate) fn render_lyrics_tab(&mut self, ui: &mut egui::Ui, info: &PlaybackInfo) {
        if self.current_track().is_none() {
            ui::title(ui, text("Текст песни"));
            ui::empty(
                ui,
                Icon::Lyrics,
                text("Сначала выберите трек"),
                text("Здесь появится текст текущей песни."),
            );
            return;
        }
        let roomy = ui.available_width() > 660. && ui.available_height() > 412.;
        ui.horizontal_wrapped(|ui| {
            ui::title(ui, text("Текст песни"));
            if roomy {
                self.lyric_source(ui);
            }
            self.lyric_actions(ui, !roomy);
        });
        if let Some(lyrics) = &self.lyrics {
            ui.label(
                RichText::new(Self::lyric_timing_badge(lyrics, self.lyric_animation()))
                    .size(13.)
                    .color(self.theme.on_surface_variant),
            );
        }
        if roomy {
            self.render_lyric_timing_controls(ui);
        }
        ui.add_space(space::SM);
        self.lyric_lines(ui, info, egui::Id::new("pet-lyrics-panel"));
    }

    pub(crate) fn lyric_actions(&mut self, ui: &mut egui::Ui, compact: bool) {
        if ui::icon(ui, Icon::Refresh, text("Повторить поиск текста")).clicked()
        {
            self.trigger_lyrics_search(true);
        }
        if ui::icon(ui, Icon::File, text("Загрузить файл")).clicked() {
            self.pick_and_load_local_lyrics_file();
        }
        if compact {
            ui.menu_button(text("Сдвиг и источник"), |ui| {
                ui.set_width(300.);
                self.lyric_source(ui);
                ui.separator();
                self.render_lyric_timing_controls(ui);
            });
        }
    }

    pub(crate) fn lyric_lines(
        &mut self,
        ui: &mut egui::Ui,
        info: &PlaybackInfo,
        platform: egui::Id,
    ) {
        let viewport = ui.available_rect_before_wrap().intersect(ui.clip_rect());
        crate::pet::register_surface(ui.ctx(), platform, viewport, false);
        let Some(lyrics) = &self.lyrics else {
            if self.lyrics_loading {
                ui.horizontal_wrapped(|ui| {
                    if !self.theme.appearance.reduce_motion {
                        ui.spinner();
                    }
                    ui.label(text("Ищем текст песни…"));
                });
            } else if viewport.height() >= 152. {
                ui::empty(
                    ui,
                    Icon::Lyrics,
                    text("Текст пока недоступен"),
                    text("Повторите поиск или откройте файл с диска."),
                );
            } else {
                ui.label(text("Текст пока недоступен"));
            }
            return;
        };
        let narrow = viewport.width() < 480.;
        let size = if narrow { 15. } else { 18. };
        let track_id = self.current_track().map(|t| t.id.as_str());
        let scroll = egui::ScrollArea::vertical()
            .id_salt(("lyrics", platform, track_id))
            .auto_shrink([false, false]);
        if !lyrics.is_synced || lyrics.lines.is_empty() {
            scroll.show(ui, |ui| {
                ui.label(
                    RichText::new(text("Без синхронизации"))
                        .color(self.theme.on_surface_variant)
                        .size(13.),
                );
                ui.add_space(space::SM);
                ui.label(
                    RichText::new(&lyrics.plain)
                        .size(size)
                        .line_height(Some(size * 1.6)),
                );
            });
            return;
        }
        let t = self.theme;
        let offset = self.lyric_total_offset(lyrics);
        if info.is_playing && self.lyric_animation() < 2 {
            self.request_motion_frame(ui.ctx());
        }
        let now = ((info.position_secs * 1000.) as i64).saturating_add(offset);
        let current = lyrics
            .lines
            .iter()
            .rposition(|line| (line.start_ms as i64) <= now);
        let mut seek = None;
        let interactive = self.settings.lyrics_change_on_tap;
        scroll.show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = space::XS;
            let width = ui.available_width();
            let align = if self.settings.lyrics_position == 0 {
                egui::Align::Center
            } else {
                egui::Align::Min
            };
            for (index, line) in lyrics.lines.iter().enumerate() {
                let active = current == Some(index);
                let mut job = if active {
                    self.highlight(
                        line,
                        lyrics.lines.get(index + 1).map(|l| l.start_ms),
                        now,
                        size + 1.,
                    )
                } else {
                    egui::text::LayoutJob::simple(
                        line.text.clone(),
                        egui::FontId::proportional(size),
                        if current.is_some_and(|id| index < id) {
                            t.on_surface_variant
                        } else {
                            t.on_surface
                        },
                        width,
                    )
                };
                job.wrap.max_width = (width - 2. * space::LG).max(16.);
                job.halign = align;
                let galley = ui.painter().layout_job(job);
                let height = (galley.size().y + space::LG).max(if narrow { 38. } else { 44. });
                let (r, resp) = ui.allocate_exact_size(
                    egui::vec2(width, height),
                    if interactive {
                        egui::Sense::click()
                    } else {
                        egui::Sense::hover()
                    },
                );
                if interactive {
                    ui::describe(ui, &resp, &line.text, Some(active));
                }
                if ui.is_rect_visible(r) {
                    if interactive && resp.is_pointer_button_down_on() {
                        ui.painter().rect_filled(r, shape::FIELD, t.pressed);
                    } else if active || (interactive && resp.hovered()) {
                        ui.painter().rect_filled(
                            r,
                            shape::FIELD,
                            if active { t.surface_container } else { t.hover },
                        );
                    }
                    if active {
                        let marker = egui::Rect::from_center_size(
                            r.left_center() + egui::vec2(4., 0.),
                            egui::vec2(3., 22.),
                        );
                        ui.painter().rect_filled(marker, 1.5, t.primary);
                    }
                    let x = if align == egui::Align::Center {
                        r.center().x
                    } else {
                        r.left() + space::LG
                    };
                    let y = r.center().y - galley.size().y * 0.5;
                    ui.painter().galley(egui::pos2(x, y), galley, t.on_surface);
                    ui::focus(ui, &resp, shape::FIELD);
                }
                if active {
                    self.scroll_to_active_lyric(ui, track_id, index, &resp);
                }
                crate::pet::register_lyric_row(ui, track_id, index, &resp, active, Some(platform));
                if interactive
                    && resp
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .clicked()
                {
                    seek = Some((line.seconds - offset as f64 / 1000.).max(0.));
                }
            }
        });
        if let Some(sec) = seek {
            self.player.seek(sec);
            self.last_auto_sync = std::time::Instant::now();
            let info = self
                .player
                .info
                .lock()
                .map(|g| g.clone())
                .unwrap_or_default();
            self.trigger_auto_sync(&info);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split_karaoke_at_utf8_offsets() {
        let value = "Два слова";
        assert_eq!(&value[..sung_bytes(value, 0., true)], "Два ");
        assert_eq!(&value[..sung_bytes(value, 0.5, true)], value);
        assert_eq!(&value[..sung_bytes(value, 1. / 3., false)], "Два");
        assert_eq!(sung_bytes("🎵", 0.9, false), 4);
        assert_eq!(sung_bytes("", 1., false), 0);
    }
    #[test]
    fn interpolated_word_highlight_reaches_last_word_before_line_end() {
        assert_eq!(highlighted_word_count(0.0, 3), 1);
        assert_eq!(highlighted_word_count(0.5, 3), 2);
        assert_eq!(highlighted_word_count(0.9, 3), 3);
        assert_eq!(highlighted_word_count(0.0, 1), 1);
        assert_eq!(highlighted_word_count(0.5, 0), 0);
    }

    #[test]
    fn last_word_can_finish_even_with_overlapping_or_missing_end_times() {
        assert_eq!(highlight_end(1_000, Some(2_000), Some(1_800)), 1_680);
        assert_eq!(highlight_end(1_000, Some(1_500), Some(1_800)), 1_500);
        assert_eq!(highlight_end(1_000, None, Some(1_200)), 1_150);
        assert_eq!(highlight_end(1_000, None, None), 5_000);
    }
}
