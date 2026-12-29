//! The duration is a preference. A deadline belongs to the running player
//! and must never restart silently when a session is restored.
use super::*;
use crate::{
    i18n::text,
    ui::{self, Icon},
};
use std::time::{Duration, Instant};

#[derive(Default)]
pub(super) struct SleepTimer(Option<Instant>);

impl SleepTimer {
    fn set(&mut self, now: Instant, minutes: u32) {
        self.0 = (minutes > 0).then(|| now + Duration::from_secs(u64::from(minutes) * 60));
    }

    fn expire(&mut self, now: Instant) -> bool {
        self.0.take_if(|end| now >= *end).is_some()
    }
}

impl MetrolistApp {
    pub(super) fn check_sleep_timer(&mut self, ctx: &egui::Context) {
        let now = Instant::now();
        if self.sleep_timer.expire(now) {
            if let Some((_, paused)) = &mut self.pending_resume {
                *paused = true;
            } else if self.editions.is_pending()
                || (!self.playback_loaded && self.playback_start_deadline.is_some())
            {
                self.pending_resume = Some((0., true));
            }
            if self.current_track().is_some() {
                self.player.set_paused(true);
                let mut info = self
                    .player
                    .info
                    .lock()
                    .map(|g| g.clone())
                    .unwrap_or_default();
                info.is_playing = false;
                self.trigger_auto_sync(&info);
            }
            self.status_message = Some(text("Таймер сна завершён").into());
        } else if let Some(end) = self.sleep_timer.0 {
            ctx.request_repaint_after(end.saturating_duration_since(now));
        }
    }

    pub(crate) fn sleep_controls(&mut self, ui: &mut egui::Ui) {
        let title = crate::i18n::tr(&self.settings.ui_language).player_sleep_timer;
        let now = Instant::now();
        let remaining = self
            .sleep_timer
            .0
            .map(|end| end.saturating_duration_since(now));
        ui.horizontal_wrapped(|ui| {
            let (r, _) = ui.allocate_exact_size(Vec2::splat(22.), egui::Sense::hover());
            Icon::Clock.paint(ui.painter(), r.center(), 20., self.theme.secondary);
            ui.label(RichText::new(title).font(ui::heading(16.)));
            if let Some(left) = remaining {
                let secs = left.as_secs() + u64::from(left.subsec_nanos() != 0);
                ui.label(crate::localized_format!(
                    "До паузы {}:{:02}",
                    "Pause in {}:{:02}",
                    secs / 60,
                    secs % 60
                ));
            }
        });
        let mut choose = None;
        ui.horizontal_wrapped(|ui| {
            for mins in [1, 5, 15, 30, 45, 60] {
                let name = crate::localized_format!("{mins} мин", "{mins} min");
                if ui
                    .selectable_label(
                        remaining.is_some() && self.settings.sleep_timer_minutes == mins,
                        name,
                    )
                    .clicked()
                {
                    choose = Some(mins);
                }
            }
            if remaining.is_some() && ui.button(text("Отменить")).clicked() {
                choose = Some(0);
            }
        });
        if let Some(minutes) = choose {
            self.sleep_timer.set(now, minutes);
            self.settings.sleep_timer_minutes = minutes;
            self.settings.save();
        }
    }

    pub(super) fn timer_active(&self) -> bool {
        self.sleep_timer.0.is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn countdown_is_one_shot_replaceable_and_cancellable() {
        let mut timer = SleepTimer::default();
        let start = Instant::now();
        assert!(!timer.expire(start));
        timer.set(start, 15);
        assert!(!timer.expire(start + Duration::from_secs(899)));
        timer.set(start, 30);
        assert!(!timer.expire(start + Duration::from_secs(900)));
        assert!(timer.expire(start + Duration::from_secs(1800)));
        assert!(!timer.expire(start + Duration::from_secs(1801)));
        timer.set(start, 1);
        timer.set(start, 0);
        assert!(!timer.expire(start + Duration::from_secs(60)));
    }
}
