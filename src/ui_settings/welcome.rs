use super::*;
impl MetrolistApp {
    pub(crate) fn render_welcome_tour(&mut self, ctx: &egui::Context) {
        let Some(step) = self.welcome_step else {
            return;
        };
        let en = self.settings.ui_language == "en";
        let steps = if en {
            [
                ("Welcome to Cibitube", "Find a track in |Home|, press |Play|, and add tracks to the |Queue|. Expand the mini player to see the cover, lyrics and playback controls.", None),
                ("Connect your account", "Open |Settings → Accounts| and choose |Sign in with Google| to read your playlists in the default browser. The previous sign-in option is still available.", Some(1)),
                ("Make the player yours", "In |Navigation|, choose which sidebar tabs to show. In |Audio|, you can |normalize loudness| and |skip long silences|. Use |Downloads| to choose where audio and cover art are saved.", Some(13)),
            ]
        } else {
            [
                (crate::i18n::text("Добро пожаловать в Cibitube"), crate::i18n::text("Найди трек на вкладке |«Главная»|, нажми |«Играть»| и добавь другие песни в |очередь|. Разверни мини-плеер, чтобы увидеть обложку, текст песни и управление воспроизведением."), None),
                ("Вход в аккаунт", "Открой |Настройки → Аккаунты| и нажми |Войти через Google|. Подтверди доступ к плейлистам в браузере по умолчанию. Прежний вход доступен как запасной.", Some(1)),
                (crate::i18n::text("Настрой плеер под себя"), crate::i18n::text("В разделе |«Навигация»| можно скрыть лишние вкладки. В разделе |«Звук»| можно включить |выравнивание громкости| и |пропуск тишины|. Папка для аудио и обложек выбирается в разделе |«Хранилище»|."), Some(13)),
            ]
        };
        let (title, description, section) = steps[step];
        let t = self.theme;
        let modal = egui::Modal::new(egui::Id::new("welcome_tour"))
            .frame(
                egui::Frame::none()
                    .fill(t.surface_container)
                    .rounding(shape::DECK)
                    .inner_margin(space::XL)
                    .stroke(egui::Stroke::new(1.0_f32, t.separator)),
            )
            .show(ctx, |ui| {
                ui.set_width((ctx.screen_rect().width() - 76.).clamp(240., 430.));
                ui.horizontal(|ui| {
                    for index in 0..steps.len() {
                        let (r, _) =
                            ui.allocate_exact_size(Vec2::new(28., 4.), egui::Sense::hover());
                        ui.painter().rect_filled(
                            r,
                            2.,
                            if index <= step { t.primary } else { t.outline },
                        );
                    }
                    ui.label(
                        RichText::new(format!("{} / {}", step + 1, steps.len()))
                            .size(13.)
                            .color(t.on_surface_variant),
                    );
                });
                ui::title(ui, title);
                ui.add_space(space::SM);
                let mut text = egui::text::LayoutJob::default();
                for (index, segment) in description.split('|').enumerate() {
                    let color = if index % 2 == 0 {
                        t.on_surface
                    } else {
                        t.primary
                    };
                    text.append(
                        segment,
                        0.0,
                        egui::TextFormat::simple(egui::FontId::proportional(15.0), color),
                    );
                }
                ui.label(text);
                ui.add_space(14.0);

                if let Some(section) = section {
                    let label = match (en, section) {
                        (true, 1) => "Open Accounts",
                        (false, 1) => crate::i18n::text("Открыть аккаунты"),
                        (true, _) => "Open Navigation",
                        (false, _) => crate::i18n::text("Открыть навигацию"),
                    };
                    if ui.button(label).clicked() {
                        self.active_tab = crate::models::ActiveTab::Settings;
                        self.settings_menu_tab = section;
                        self.finish_welcome_tour();
                        return;
                    }
                }
                ui.horizontal_wrapped(|ui| {
                    if step > 0 && ui::action(ui, crate::i18n::text("Назад"), false).clicked()
                    {
                        self.welcome_step = Some(step - 1);
                    }
                    if step + 1 < steps.len() {
                        if ui::action(ui, crate::i18n::text("Далее"), true).clicked() {
                            self.welcome_step = Some(step + 1);
                        }
                        if ui.link(crate::i18n::text("Пропустить")).clicked() {
                            self.finish_welcome_tour();
                        }
                    } else if ui::action(ui, crate::i18n::text("Готово"), true).clicked() {
                        self.finish_welcome_tour();
                    }
                });
            });
        if modal.should_close() {
            self.finish_welcome_tour();
        }
    }
    fn finish_welcome_tour(&mut self) {
        self.welcome_step = None;
        if !self.settings.welcome_tour_seen {
            self.settings.welcome_tour_seen = true;
            self.settings.save();
        }
    }
}
