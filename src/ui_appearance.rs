use crate::{
    app::MetrolistApp,
    i18n::text,
    settings::AppSettings,
    theme::{parse_hex, rgb, shape, space, type_scale, Appearance, Mode, Theme, PRESETS},
};
use eframe::egui::{self, RichText, Stroke, Vec2};

#[derive(Clone, Debug)]
pub(crate) struct Draft {
    pub value: Appearance,
    hex: String,
    failed: bool,
}

impl Draft {
    fn new(value: Appearance) -> Self {
        Self {
            hex: format!("#{}", hex::encode_upper(value.custom_accent_color)),
            value,
            failed: false,
        }
    }

    fn set_custom(&mut self, seed: [u8; 3]) {
        self.value.custom_accent_color = seed;
        self.value.use_custom_accent = true;
        self.value.cover_accent = false;
    }

    fn save(&mut self, settings: &mut AppSettings, path: &std::path::Path) -> bool {
        if parse_hex(&self.hex).is_none() {
            return false;
        }
        let original = std::mem::replace(&mut settings.appearance, self.value);
        if settings.try_save_to(path).is_err() {
            self.failed = true;
            settings.appearance = original;
            return false;
        }
        true
    }
}

fn label(ui: &mut egui::Ui, value: &str) {
    ui.add_space(space::XS);
    ui.label(RichText::new(text(value)).size(type_scale::LABEL).strong());
}

fn choice(ui: &mut egui::Ui, name: &str, selected: bool) -> egui::Response {
    let t = Theme::of(ui);
    let response = ui.add(
        egui::Button::new(
            RichText::new(if selected {
                format!("✓  {name}")
            } else {
                name.to_string()
            })
            .color(if selected {
                t.on_primary_container
            } else {
                t.on_surface
            }),
        )
        .fill(if selected {
            t.primary_container
        } else {
            t.surface_container
        })
        .wrap_mode(egui::TextWrapMode::Extend)
        .min_size(Vec2::new(0., 36.))
        .rounding(shape::FIELD),
    );
    crate::ui::describe(ui, &response, name, Some(selected));
    if response.has_focus() || response.hovered() {
        ui.painter()
            .rect_stroke(response.rect, shape::FIELD, Stroke::new(1.5_f32, t.primary));
    }
    response
}

impl MetrolistApp {
    pub(crate) fn render_appearance(&mut self, ui: &mut egui::Ui) {
        let t = self.theme;
        let original = self.settings.appearance;
        let mut draft = self
            .appearance_draft
            .take()
            .unwrap_or_else(|| Draft::new(original));
        let before = draft.value;
        label(ui, "Режим");
        ui.horizontal_wrapped(|ui| {
            for (mode, name) in [
                (Mode::System, text("Системная")),
                (Mode::Light, text("Светлая")),
                (Mode::Dark, text("Тёмная")),
                (Mode::Amoled, "AMOLED"),
            ] {
                if choice(ui, name, draft.value.theme_mode == mode).clicked() {
                    draft.value.theme_mode = mode;
                }
            }
        });
        if draft.value.theme_mode == Mode::System && ui.ctx().system_theme().is_none() {
            ui.label(
                RichText::new(text("Системная тема недоступна. Используется тёмная."))
                    .color(t.on_surface_variant),
            );
        }
        label(ui, "Акцент");
        ui.horizontal_wrapped(|ui| {
            for (i, (seed, name)) in PRESETS
                .into_iter()
                .zip(["Изумруд", "Рубин", "Аметист", "Небо", "Янтарь"])
                .enumerate()
            {
                let name = text(name);
                let selected = !draft.value.use_custom_accent && draft.value.accent_color_idx == i;
                let (r, response) = ui.allocate_exact_size(Vec2::splat(40.), egui::Sense::click());
                response.widget_info(|| {
                    egui::WidgetInfo::selected(
                        egui::WidgetType::RadioButton,
                        ui.is_enabled(),
                        selected,
                        name,
                    )
                });
                ui.painter().circle_filled(r.center(), 13., rgb(seed));
                if selected {
                    ui.painter()
                        .circle_stroke(r.center(), 17., Stroke::new(2.0_f32, t.on_surface));
                }
                if response.hovered() || response.has_focus() {
                    ui.painter()
                        .rect_stroke(r, shape::FIELD, Stroke::new(1.5_f32, t.primary));
                }
                if response.on_hover_text(name).clicked() {
                    draft.value.accent_color_idx = i;
                    draft.value.use_custom_accent = false;
                    draft.value.cover_accent = false;
                    draft = Draft::new(draft.value);
                }
            }
            if choice(ui, text("Свой цвет"), draft.value.use_custom_accent).clicked() {
                draft.value.use_custom_accent = true;
                draft.value.cover_accent = false;
            }
        });
        ui.horizontal_wrapped(|ui| {
            let mut custom = rgb(draft.value.custom_accent_color);
            if egui::color_picker::color_edit_button_srgba(
                ui,
                &mut custom,
                egui::color_picker::Alpha::Opaque,
            )
            .on_hover_text(text("Выбрать цвет"))
            .changed()
            {
                draft.set_custom([custom.r(), custom.g(), custom.b()]);
                draft = Draft::new(draft.value);
            }
            let name = ui.label("HEX");
            let field = ui
                .add(
                    egui::TextEdit::singleline(&mut draft.hex)
                        .id_salt("seed-hex")
                        .char_limit(16)
                        .font(egui::FontId::monospace(type_scale::LABEL))
                        .margin(egui::Margin::symmetric(space::SM, space::SM))
                        .desired_width(100.)
                        .hint_text("#10B981"),
                )
                .labelled_by(name.id);
            if field.changed() {
                if let Some(seed) = parse_hex(&draft.hex) {
                    draft.set_custom(seed);
                }
            }
            if parse_hex(&draft.hex).is_none() {
                ui.painter().rect_stroke(
                    field.rect.expand(2.),
                    shape::FIELD,
                    Stroke::new(2.0_f32, t.error),
                );
                ui.colored_label(t.error, text("Нужны шесть цифр HEX, например #10B981"));
            }
        });
        ui.checkbox(
            &mut draft.value.cover_accent,
            text("Подбирать акцент по обложке"),
        );
        if draft.value.cover_accent {
            ui.label(
                RichText::new(text("Без подходящей обложки остаётся выбранный цвет."))
                    .size(13.)
                    .color(t.on_surface_variant),
            );
        }
        ui.checkbox(&mut draft.value.glass, text("Стеклянная панель плеера"));
        ui.checkbox(&mut draft.value.reduce_motion, text("Уменьшить движение"));

        if before != draft.value {
            draft.failed = false
        }
        let mut done = false;
        let saved = ui.make_persistent_id("appearance-saved");
        let now = ui.input(|i| i.time);
        ui.add_space(space::SM);
        ui.horizontal_wrapped(|ui| {
            let valid = parse_hex(&draft.hex).is_some();
            let changed = draft.value != original;
            if crate::ui::action_enabled(ui, text("Сохранить"), true, valid && changed).clicked()
            {
                done = draft.save(&mut self.settings, &AppSettings::config_path());
                if done {
                    ui.data_mut(|d| d.insert_temp(saved, now + 2.5));
                }
            }
            if crate::ui::action_enabled(ui, text("Отменить"), false, changed || !valid).clicked()
            {
                done = true;
            }
            if crate::ui::action(ui, text("Сбросить оформление"), false).clicked()
            {
                draft = Draft::new(Appearance::default());
            }
        });
        if !done && (draft.value != original || parse_hex(&draft.hex).is_none()) {
            if draft.failed {
                ui.colored_label(
                    t.error,
                    text("Не удалось сохранить оформление. Проверьте доступ к файлу настроек."),
                );
            } else {
                ui.label(
                    RichText::new(text("Предпросмотр. Изменения ещё не сохранены."))
                        .color(t.on_surface_variant),
                );
            }
            self.appearance_draft = Some(draft);
            ui.data_mut(|d| d.remove::<f64>(saved));
        } else if ui
            .data(|d| d.get_temp::<f64>(saved))
            .is_some_and(|until| now < until)
        {
            ui.colored_label(t.primary, text("Оформление сохранено"));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_flat_settings_keep_unrelated_preferences_and_recover_bad_colors() {
        let old:AppSettings=serde_json::from_str(r#"{"theme_mode":2,"accent_color_idx":2,"volume":27,"prefer_originals":true,"custom_accent_color":[1,2,3],"use_custom_accent":true}"#).unwrap();
        assert_eq!(old.appearance.theme_mode, Mode::Light);
        assert!(old.appearance.glass);
        assert_eq!(old.appearance.seed(None), [1, 2, 3]);
        assert!(old.prefer_originals);
        let json = serde_json::to_value(old).unwrap();
        assert_eq!(json["volume"], 27.);
        assert_eq!(json["theme_mode"], 2);
        assert!(json.get("appearance").is_none());
        let bad:AppSettings=serde_json::from_str(r#"{"volume":21,"theme_mode":-1,"accent_color_idx":99,"glass":"not a flag","custom_accent_color":[333,0]}"#).unwrap();
        assert_eq!(bad.volume, 21.);
        assert_eq!(bad.appearance, Appearance::default());
    }

    #[test]
    fn preview_cancel_save_reset_and_failed_write_are_isolated() {
        let root = tempfile::tempdir().unwrap();
        let file = root.path().join("settings.json");
        let mut settings = AppSettings::default();
        let mut draft = Draft::new(settings.appearance);
        draft.set_custom([0, 0, 255]);
        draft.value.theme_mode = Mode::System;
        settings.volume = 35.;
        // A volume or account change while previewing must not commit the draft.
        settings.save_to(&file);
        assert_eq!(
            AppSettings::load_from(&file).appearance,
            Appearance::default()
        );
        assert!(!draft.save(&mut settings, root.path()));
        assert!(draft.failed);
        assert_eq!(settings.appearance, Appearance::default());
        assert!(draft.save(&mut settings, &file));
        assert_eq!(AppSettings::load_from(&file).appearance, draft.value);
        let mut draft = Draft::new(Appearance::default());
        draft.hex = "#00".into();
        assert!(!draft.save(&mut settings, &file));
        assert_eq!(settings.appearance.theme_mode, Mode::System);
        assert!(Draft::new(Appearance::default()).save(&mut settings, &file));
        let restored = AppSettings::load_from(&file);
        assert_eq!(restored.appearance, Appearance::default());
        assert_eq!(restored.volume, 35.);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(file.metadata().unwrap().permissions().mode() & 0o777, 0o600);
        }
    }
}
