//! Finite transitions. A new widget starts at rest, including recycled list rows.
//! Use the egui input clock so hidden windows resume with the final geometry.
use eframe::egui::{Context, Id};
use std::time::Duration;

#[derive(Clone, Copy, Debug)]
struct Tween {
    from: f32,
    to: f32,
    start: f64,
}

impl Tween {
    fn settled(to: f32) -> Self {
        Self {
            from: to,
            to,
            start: 0.,
        }
    }

    fn sample(&self, now: f64, seconds: f32) -> f32 {
        if self.from == self.to || seconds <= 0. {
            return self.to;
        }
        let t = ((now - self.start) as f32 / seconds).clamp(0., 1.);
        let eased = t * t * (3. - 2. * t);
        eframe::egui::lerp(self.from..=self.to, eased)
    }

    fn step(&mut self, to: f32, now: f64, seconds: f32) -> f32 {
        if seconds <= 0. {
            *self = Self::settled(to);
            return to;
        }
        let value = self.sample(now, seconds);
        if self.to != to {
            // A second click reverses the current transition without a jump.
            *self = Self {
                from: value,
                to,
                start: now,
            };
        } else if value == self.to {
            self.from = self.to;
        }
        value
    }
}

/// A value in [0,1] with no idle repaint or permanent animation timer.
/// Pass the theme's duration. Zero also cancels an in-flight transition.
pub fn toggle(ctx: &Context, id: Id, on: bool, seconds: f32) -> f32 {
    let target = f32::from(on);
    let now = ctx.input(|i| i.time);
    let value = ctx.data_mut(|d| {
        d.get_temp_mut_or(id.with("motion"), Tween::settled(target))
            .step(target, now, seconds)
    });
    if value != target {
        ctx.request_repaint_after(Duration::from_millis(12));
    }
    value
}

/// A single emphasis, with identical resting sizes for the two states.
pub fn pulse(value: f32) -> f32 {
    4. * value * (1. - value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn first_frame_is_still_and_reversals_are_continuous() {
        let mut tween = Tween::settled(1.);
        assert_eq!(tween.step(1., 42., 0.25), 1.);
        assert_eq!(tween.step(0., 42., 0.25), 1.);
        assert_eq!(tween.step(0., 42.125, 0.25), 0.5);
        assert_eq!(tween.step(1., 42.125, 0.25), 0.5);
        assert_eq!(tween.step(1., 42.25, 0.25), 0.75);
        assert_eq!(tween.step(1., 42.375, 0.25), 1.);
        assert_eq!(tween.from, tween.to);
        assert_eq!(pulse(0.), 0.);
        assert_eq!(pulse(0.5), 1.);
        assert_eq!(pulse(1.), 0.);
    }

    #[test]
    fn reduced_motion_and_hidden_windows_do_not_replay() {
        let mut tween = Tween::settled(0.);
        tween.step(1., 2., 0.2);
        assert_eq!(tween.step(1., 2.03, 0.), 1.);
        assert_eq!(tween.step(1., 2.04, 0.2), 1.);
        tween.step(0., 2.05, 0.2);
        assert_eq!(tween.step(0., 300., 0.2), 0.);
        assert_eq!(tween.from, tween.to);
    }
}
