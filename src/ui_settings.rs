//! Settings sections share the same IDs in the compact selector and wide list.
use crate::{
    app::{AppEvent, MetrolistApp},
    i18n::text,
    theme::{shape, space, type_scale},
    ui::{self, Icon},
};
use eframe::egui::{self, RichText, Ui, Vec2};
mod accounts;
mod playback;
mod services;
mod welcome;

const SECTIONS: &[(usize, &str)] = &[
    (3, "Внешний вид"),
    (4, "Плеер"),
    (7, "Звук"),
    (5, "Текст песни"),
    (13, "Навигация"),
    (6, "Окно"),
    (2, "Библиотека"),
    (9, "Хранилище"),
    (1, "Аккаунты"),
    (11, "Синхронизация"),
    (8, "Discord"),
    (14, "Питомец"),
    (10, "Обновления"),
    (12, "Поддержать"),
    (0, "Все настройки"),
];

fn section_name(id: usize) -> &'static str {
    text(
        SECTIONS
            .iter()
            .find(|item| item.0 == id)
            .unwrap_or(&SECTIONS[0])
            .1,
    )
}

impl MetrolistApp {
    pub(crate) fn render_settings_tab(&mut self, ui: &mut Ui, ctx: &egui::Context) {
        let t = self.theme;
        let wide = ui.available_width() >= 715.;
        let compact = ui.available_width() < 500.;
        ui.horizontal_wrapped(|ui| {
            let strings = crate::i18n::tr(&self.settings.ui_language);
            ui::title(ui, strings.nav_settings);
            if !compact {
                ui.label(
                    RichText::new(concat!("v", env!("CARGO_PKG_VERSION")))
                        .size(13.)
                        .color(t.on_surface_variant),
                );
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui::icon(ui, Icon::Info, text("Знакомство с Cibitube")).clicked() {
                    self.welcome_step = Some(0);
                }
                for (id, caption) in [("en", "English"), ("ru", "Русский")] {
                    if ui
                        .selectable_label(self.settings.ui_language == id, caption)
                        .on_hover_text(strings.settings_language_label)
                        .clicked()
                    {
                        self.settings.ui_language = id.into();
                        crate::i18n::set_language(id);
                        self.settings.save();
                    }
                }
            });
        });
        ui.add_space(if wide { space::MD } else { space::XS });
        if wide {
            let bounds = ui.available_rect_before_wrap();
            let mut menu = bounds;
            menu.max.x = menu.left() + 184.;
            let mut list = ui.new_child(
                egui::UiBuilder::new()
                    .id_salt("setting-menu")
                    .max_rect(menu),
            );
            list.spacing_mut().item_spacing.y = space::XS;
            egui::ScrollArea::vertical()
                .id_salt("categories")
                .auto_shrink([false, false])
                .show(&mut list, |ui| {
                    for &(id, key) in SECTIONS {
                        let selected = self.settings_menu_tab == id;
                        if id == 0 {
                            ui.separator();
                        }
                        let name = text(key);
                        let (rect, resp) = ui.allocate_exact_size(
                            Vec2::new(ui.available_width() - 4., 34.),
                            egui::Sense::click(),
                        );
                        ui::describe(ui, &resp, name, Some(selected));
                        if selected || resp.hovered() || resp.is_pointer_button_down_on() {
                            let fill = if resp.is_pointer_button_down_on() {
                                t.pressed
                            } else if selected {
                                t.primary_container
                            } else {
                                t.hover
                            };
                            ui.painter().rect_filled(rect, shape::FIELD, fill);
                        }
                        if selected {
                            Icon::Check.paint(
                                ui.painter(),
                                rect.right_center() - Vec2::new(17., 0.),
                                16.,
                                t.on_primary_container,
                            );
                        }
                        let mut line = rect.shrink2(Vec2::new(space::MD, 0.));
                        if selected {
                            line.max.x -= 18.;
                        }
                        ui::line(
                            ui,
                            line,
                            name,
                            ui::heading(type_scale::LABEL),
                            if selected {
                                t.on_primary_container
                            } else {
                                t.on_surface_variant
                            },
                        );
                        ui::focus(ui, &resp, shape::FIELD);
                        if resp
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .clicked()
                        {
                            self.settings_menu_tab = id;
                        }
                    }
                });
            let mut content = bounds;
            content.min.x = menu.right() + space::XL;
            let mut child = ui.new_child(
                egui::UiBuilder::new()
                    .id_salt("section-content")
                    .max_rect(content),
            );
            self.settings_body(&mut child, ctx);
        } else {
            egui::ComboBox::from_id_salt("settings-category")
                .width(ui.available_width())
                .height(320.)
                .selected_text(section_name(self.settings_menu_tab))
                .show_ui(ui, |ui| {
                    for &(id, key) in SECTIONS {
                        ui.selectable_value(&mut self.settings_menu_tab, id, text(key));
                    }
                });
            ui.add_space(space::SM);
            self.settings_body(ui, ctx);
        }
    }

    fn settings_body(&mut self, ui: &mut Ui, ctx: &egui::Context) {
        let section = self.settings_menu_tab;
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .id_salt(("settings-section", section))
            .show(ui, |ui| {
                ui.set_max_width((ui.available_width() - 4.).min(820.));
                // A whole button should flow to the next line. Its label must stay together.
                ui.spacing_mut().slider_width = (ui.available_width() * 0.32).clamp(92., 200.);
                ui.style_mut()
                    .text_styles
                    .insert(egui::TextStyle::Heading, ui::heading(type_scale::SECTION));
                for &(id, key) in SECTIONS {
                    if id == 0 || section != 0 && section != id {
                        continue;
                    }
                    ui.push_id(id, |ui| {
                        if section == 0 || ui.available_width() >= 500. {
                            ui.label(
                                RichText::new(text(key)).font(ui::heading(type_scale::SECTION)),
                            );
                            ui.add_space(space::XS);
                        }
                        match id {
                            1 => self.accounts_settings(ui, ctx),
                            2 => self.library_settings(ui),
                            3 => {
                                self.render_appearance(ui);
                                self.ambient_settings(ui);
                            }
                            4 => self.player_settings(ui),
                            5 => self.lyrics_settings(ui),
                            6 => self.window_settings(ui),
                            7 => self.audio_settings(ui),
                            8 => self.discord_settings(ui),
                            9 => self.storage_settings(ui),
                            10 => self.update_settings(ui),
                            11 => self.sync_settings(ui),
                            12 => self.support_settings(ui),
                            13 => self.navigation_settings(ui),
                            14 => self.render_pet_settings(ui),
                            _ => unreachable!(),
                        }
                    });
                    if section == 0 {
                        ui.add_space(space::LG);
                        ui.separator();
                        ui.add_space(space::LG);
                    }
                }
                ui.add_space(space::XL);
            });
    }
}
