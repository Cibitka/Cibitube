//! Cibitube's Material roles. HCT is only evaluated on a change of source/mode.
use eframe::egui::{self, Color32, FontId, Rounding, Stroke, TextStyle, Vec2};
use material_colors::{color::Rgb, hct::Hct};
use serde::{Deserialize, Deserializer, Serialize};

pub const PRESETS: [[u8; 3]; 5] = [
    [16, 185, 129],
    [244, 63, 94],
    [168, 85, 247],
    [14, 165, 233],
    [245, 158, 11],
];

pub mod space {
    pub const XS: f32 = 4.;
    pub const SM: f32 = 8.;
    pub const MD: f32 = 12.;
    pub const LG: f32 = 16.;
    pub const XL: f32 = 24.;
    pub const XXL: f32 = 32.;
}

pub mod shape {
    pub const COVER: f32 = 8.;
    pub const FIELD: f32 = 12.;
    pub const ITEM: f32 = 16.;
    pub const DECK: f32 = 24.;
}

pub mod type_scale {
    pub const CAPTION: f32 = 12.;
    pub const LABEL: f32 = 14.;
    pub const BODY: f32 = 15.;
    pub const SECTION: f32 = 18.;
    pub const TITLE: f32 = 24.;
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
#[serde(from = "serde_json::Value", into = "u8")]
pub enum Mode {
    #[default]
    Amoled,
    Dark,
    Light,
    System,
}

impl From<serde_json::Value> for Mode {
    fn from(value: serde_json::Value) -> Self {
        match value.as_u64() {
            Some(1) => Self::Dark,
            Some(2) => Self::Light,
            Some(3) => Self::System,
            _ => Self::Amoled,
        }
    }
}

impl From<Mode> for u8 {
    fn from(value: Mode) -> Self {
        value as u8
    }
}

impl Mode {
    fn resolve(self, system: Option<egui::Theme>) -> Self {
        match self {
            Self::System if system == Some(egui::Theme::Light) => Self::Light,
            Self::System => Self::Dark,
            mode => mode,
        }
    }
}

// Keep the original JSON keys flat. A broken colour field must not invalidate
// the account, device sync path, library choices or other valid preferences.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Appearance {
    pub theme_mode: Mode,
    #[serde(deserialize_with = "preset_index")]
    pub accent_color_idx: usize,
    #[serde(deserialize_with = "custom_rgb")]
    pub custom_accent_color: [u8; 3],
    #[serde(deserialize_with = "flag")]
    pub use_custom_accent: bool,
    #[serde(deserialize_with = "flag")]
    pub cover_accent: bool,
    #[serde(deserialize_with = "glass_flag")]
    pub glass: bool,
    #[serde(deserialize_with = "flag")]
    pub reduce_motion: bool,
}

impl Default for Appearance {
    fn default() -> Self {
        Self {
            theme_mode: Mode::Amoled,
            accent_color_idx: 0,
            custom_accent_color: PRESETS[0],
            use_custom_accent: false,
            glass: true,
            reduce_motion: false,
            cover_accent: false,
        }
    }
}

fn flag<'de, D: Deserializer<'de>>(d: D) -> Result<bool, D::Error> {
    Ok(serde_json::Value::deserialize(d)?
        .as_bool()
        .unwrap_or(false))
}

fn glass_flag<'de, D: Deserializer<'de>>(d: D) -> Result<bool, D::Error> {
    Ok(serde_json::Value::deserialize(d)?.as_bool().unwrap_or(true))
}

fn preset_index<'de, D: Deserializer<'de>>(d: D) -> Result<usize, D::Error> {
    Ok(serde_json::Value::deserialize(d)?
        .as_u64()
        .filter(|&i| i < PRESETS.len() as u64)
        .unwrap_or(0) as usize)
}

fn custom_rgb<'de, D: Deserializer<'de>>(d: D) -> Result<[u8; 3], D::Error> {
    Ok(serde_json::from_value(serde_json::Value::deserialize(d)?).unwrap_or(PRESETS[0]))
}

impl Appearance {
    pub fn seed(self, cover: Option<[u8; 3]>) -> [u8; 3] {
        if let Some(seed) = cover.filter(|_| self.cover_accent) {
            seed
        } else if self.use_custom_accent {
            self.custom_accent_color
        } else {
            *PRESETS.get(self.accent_color_idx).unwrap_or(&PRESETS[0])
        }
    }
}

pub fn parse_hex(text: &str) -> Option<[u8; 3]> {
    let value = text.trim();
    let value = value.strip_prefix('#').unwrap_or(value);
    let mut bytes = [0; 3];
    hex::decode_to_slice(value, &mut bytes).ok()?;
    Some(bytes)
}

pub fn rgb([r, g, b]: [u8; 3]) -> Color32 {
    Color32::from_rgb(r, g, b)
}

/// Mix opaque roles in the same display space as egui's sRGB framebuffer.
pub fn mix(base: Color32, ink: Color32, amount: f32) -> Color32 {
    let channel = |a: u8, b: u8| egui::lerp(f32::from(a)..=f32::from(b), amount).round() as u8;
    Color32::from_rgb(
        channel(base.r(), ink.r()),
        channel(base.g(), ink.g()),
        channel(base.b(), ink.b()),
    )
}

#[derive(Clone, Copy, Debug)]
pub struct Theme {
    pub appearance: Appearance,
    mode: Mode,
    seed: [u8; 3],
    pub primary: Color32,
    pub on_primary: Color32,
    pub secondary: Color32,
    pub on_secondary: Color32,
    pub tertiary: Color32,
    pub primary_container: Color32,
    pub on_primary_container: Color32,
    pub surface: Color32,
    pub surface_low: Color32,
    pub surface_container: Color32,
    pub surface_high: Color32,
    pub on_surface: Color32,
    pub on_surface_variant: Color32,
    pub outline: Color32,
    pub separator: Color32,
    pub error: Color32,
    pub on_error: Color32,
    pub hover: Color32,
    pub pressed: Color32,
    pub glass_fill: Color32,
    pub glass_rim: Color32,
    pub motion: f32,
}

impl Theme {
    pub fn needs_update(
        &self,
        appearance: Appearance,
        system: Option<egui::Theme>,
        cover: Option<[u8; 3]>,
    ) -> bool {
        self.appearance != appearance
            || self.mode != appearance.theme_mode.resolve(system)
            || self.seed != appearance.seed(cover)
    }

    pub fn new(
        appearance: Appearance,
        system: Option<egui::Theme>,
        cover: Option<[u8; 3]>,
    ) -> Self {
        let mode = appearance.theme_mode.resolve(system);
        let seed = appearance.seed(cover);
        let [r, g, b] = seed;
        let source = Hct::new(Rgb::new(r, g, b));
        let hue = source.get_hue();
        let chroma = source.get_chroma();
        // Achromatic seeds remain achromatic. Cap vivid seeds for small controls.
        let chroma = if chroma < 4. { 0. } else { chroma.min(66.) };
        let dark = mode != Mode::Light;
        let tone = |h: f64, c: f64, d, l| {
            let v: Rgb = Hct::from(h, c, if dark { d } else { l }).into();
            Color32::from_rgb(v.red, v.green, v.blue)
        };
        let neutral = |d, l| tone(hue, chroma.min(5.), d, l);
        let surface = if mode == Mode::Amoled {
            Color32::BLACK
        } else {
            neutral(6., 98.)
        };
        let lower = if mode == Mode::Amoled { 4. } else { 0. };
        let surface_low = neutral(10. - lower, 96.);
        let surface_container = neutral(14. - lower, 93.);
        let surface_high = neutral(19. - lower, 89.);
        let primary = tone(hue, chroma, 80., 34.);
        let on_surface = neutral(95., 11.);
        let outline = tone(hue, chroma.min(10.), 62., 43.);
        let glass_tint = mix(surface_container, primary, if dark { 0.085 } else { 0.05 });
        Self {
            appearance,
            mode,
            seed,
            primary,
            on_primary: tone(hue, chroma, 12., 100.),
            secondary: tone(hue, chroma.min(22.), 78., 33.),
            on_secondary: tone(hue, chroma.min(22.), 12., 100.),
            tertiary: tone((hue + 60.) % 360., chroma.min(32.), 79., 33.),
            primary_container: tone(hue, chroma.min(36.), 23., 89.),
            on_primary_container: tone(hue, chroma, 94., 15.),
            surface,
            surface_low,
            surface_container,
            surface_high,
            on_surface,
            on_surface_variant: tone(hue, chroma.min(9.), 77., 33.),
            outline,
            separator: mix(surface, outline, 0.27),
            error: tone(25., 72., 80., 36.),
            on_error: tone(25., 72., 10., 100.),
            hover: mix(surface_low, on_surface, 0.08),
            pressed: mix(surface_low, on_surface, 0.15),
            glass_fill: if appearance.glass {
                glass_tint.gamma_multiply(0.91)
            } else {
                surface_container
            },
            glass_rim: if appearance.glass {
                mix(glass_tint, on_surface, 0.19)
            } else {
                Color32::TRANSPARENT
            },
            motion: if appearance.reduce_motion { 0.0 } else { 0.14 },
        }
    }

    /// Tint just the brand mark. This preference never overrides the user's theme.
    pub fn artwork_icon(self, ctx: &egui::Context, seed: [u8; 3]) -> Color32 {
        if seed == self.seed {
            return self.primary;
        }
        let id = egui::Id::new("cibitube.artwork.icon");
        let light = self.mode == Mode::Light;
        let key = (seed, light);
        if let Some((_, color)) = ctx
            .data(|d| d.get_temp::<(([u8; 3], bool), Color32)>(id))
            .filter(|(k, _)| *k == key)
        {
            return color;
        }
        let [r, g, b] = seed;
        let source = Hct::new(Rgb::new(r, g, b));
        let color: Rgb = Hct::from(
            source.get_hue(),
            source.get_chroma().min(66.),
            if light { 34. } else { 80. },
        )
        .into();
        let ink = Color32::from_rgb(color.red, color.green, color.blue);
        ctx.data_mut(|d| d.insert_temp(id, (key, ink)));
        ink
    }

    pub fn black_player(self, ctx: &egui::Context) -> Self {
        let id = egui::Id::new("black-player-theme");
        let value = Appearance {
            theme_mode: Mode::Amoled,
            glass: false,
            ..self.appearance
        };
        if let Some(theme) = ctx
            .data(|data| data.get_temp::<Self>(id))
            .filter(|t| !t.needs_update(value, None, Some(self.seed)))
        {
            return theme;
        }
        let result = Self::new(value, None, Some(self.seed));
        ctx.data_mut(|data| data.insert_temp(id, result));
        result
    }

    pub fn visuals(self) -> egui::Visuals {
        let dark = self.mode != Mode::Light;
        let mut v = if dark {
            egui::Visuals::dark()
        } else {
            egui::Visuals::light()
        };
        v.panel_fill = self.surface;
        v.window_fill = self.surface_low;
        v.window_rounding = Rounding::same(shape::ITEM);
        v.menu_rounding = Rounding::same(shape::FIELD);
        v.window_stroke = Stroke::new(1.0_f32, self.separator);
        v.extreme_bg_color = self.surface_container;
        v.faint_bg_color = self.surface_low;
        v.code_bg_color = self.surface_high;
        v.error_fg_color = self.error;
        v.warn_fg_color = self.tertiary;
        v.hyperlink_color = self.primary;
        v.selection.bg_fill = self.primary_container;
        v.selection.stroke = Stroke::new(1.6_f32, self.on_primary_container);
        v.slider_trailing_fill = true;
        v.button_frame = true;
        let w = &mut v.widgets;
        for (widget, bg, border, fg) in [
            (
                &mut w.noninteractive,
                self.surface_low,
                self.separator,
                self.on_surface,
            ),
            (
                &mut w.inactive,
                self.surface_container,
                self.outline,
                self.on_surface,
            ),
            (
                &mut w.hovered,
                self.surface_high,
                self.primary,
                self.on_surface,
            ),
            (&mut w.active, self.pressed, self.primary, self.on_surface),
            (
                &mut w.open,
                self.primary_container,
                self.primary,
                self.on_primary_container,
            ),
        ] {
            widget.weak_bg_fill = bg;
            widget.bg_fill = bg;
            widget.bg_stroke = Stroke::new(1.0_f32, border);
            widget.fg_stroke = Stroke::new(1.6_f32, fg);
            widget.rounding = Rounding::same(shape::FIELD);
            widget.expansion = 0.;
        }
        v.text_cursor.stroke = Stroke::new(2.0_f32, self.primary);
        v
    }

    pub fn install(self, ctx: &egui::Context) {
        use self::space::*;
        ctx.set_theme(if self.mode == Mode::Light {
            egui::Theme::Light
        } else {
            egui::Theme::Dark
        });
        ctx.style_mut(|s| {
            s.visuals = self.visuals();
            s.animation_time = self.motion;
            s.scroll_animation = if self.appearance.reduce_motion {
                egui::style::ScrollAnimation::none()
            } else {
                egui::style::ScrollAnimation::duration(self.motion)
            };
            s.spacing.item_spacing = Vec2::new(SM, SM);
            s.spacing.button_padding = Vec2::new(MD, SM);
            s.spacing.interact_size = Vec2::new(40., XXL);
            s.spacing.window_margin = egui::Margin::same(LG);
            s.spacing.menu_margin = egui::Margin::same(SM);
            s.spacing.icon_spacing = SM;
            s.spacing.icon_width = 18.;
            s.spacing.scroll.bar_width = SM;
            s.spacing.scroll.floating_width = XS;
            s.spacing.tooltip_width = 320.;
            s.text_styles
                .insert(TextStyle::Small, FontId::proportional(type_scale::CAPTION));
            s.text_styles
                .insert(TextStyle::Body, FontId::proportional(type_scale::BODY));
            s.text_styles
                .insert(TextStyle::Button, FontId::proportional(type_scale::LABEL));
            s.text_styles
                .insert(TextStyle::Heading, FontId::proportional(type_scale::TITLE));
        });
        ctx.data_mut(|d| d.insert_temp(egui::Id::new("cibitube.theme"), self));
    }

    pub fn of(ui: &egui::Ui) -> Self {
        ui.ctx()
            .data(|d| d.get_temp(egui::Id::new("cibitube.theme")))
            .unwrap_or_else(|| Self::new(Appearance::default(), None, None))
    }
}

/// One bounded sample per decoded cover. A grayscale, transparent or missing
/// cover falls back to the chosen seed. Never write the sample to settings.
pub fn artwork_seed(ctx: &egui::Context, uri: &str) -> Option<[u8; 3]> {
    type Sample = (egui::Id, Option<[u8; 3]>);
    let cache = egui::Id::new("cibitube.artwork.seed");
    let id = egui::Id::new(uri);
    if let Some((_, seed)) = ctx
        .data(|d| d.get_temp::<Sample>(cache))
        .filter(|(key, _)| *key == id)
    {
        return seed;
    }
    let egui::load::ImagePoll::Ready { image } =
        ctx.try_load_image(uri, Default::default()).ok()?
    else {
        return None;
    };
    let seed = sample_cover(&image);
    ctx.data_mut(|d| d.insert_temp(cache, (id, seed)));
    seed
}

fn sample_cover(image: &egui::ColorImage) -> Option<[u8; 3]> {
    let [w, h] = image.size;
    if w == 0 || h == 0 || w.checked_mul(h)? != image.pixels.len() {
        return None;
    }
    let mut bins = [[0u32; 4]; 64];
    for y in 0..24 {
        for x in 0..24 {
            let [r, g, b, a] = image.pixels[((2 * y + 1) * h / 48) * w + (2 * x + 1) * w / 48]
                .to_srgba_unmultiplied();
            let chroma = r.max(g).max(b) - r.min(g).min(b);
            if a < 160 || chroma < 18 {
                continue;
            }
            let bin = usize::from((r >> 6) * 16 + (g >> 6) * 4 + (b >> 6));
            let weight = u32::from(chroma);
            for (sum, c) in bins[bin].iter_mut().zip([r, g, b, 1]) {
                *sum += u32::from(c) * weight;
            }
        }
    }
    let [r, g, b, n] = bins.into_iter().max_by_key(|bin| bin[3])?;
    (n > 0).then(|| [r, g, b].map(|sum| (sum / n) as u8))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn luminance(c: Color32) -> f64 {
        assert!(c.is_opaque());
        let [r, g, b] = [c.r(), c.g(), c.b()].map(|v| {
            let v = f64::from(v) / 255.;
            if v <= 0.04045 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        });
        0.2126 * r + 0.7152 * g + 0.0722 * b
    }

    fn contrast(fg: Color32, bg: Color32, min: f64) {
        let (a, b) = (luminance(fg), luminance(bg));
        let ratio = (a.max(b) + 0.05) / (a.min(b) + 0.05);
        assert!(ratio >= min, "{fg:?} on {bg:?} = {ratio:.2} < {min}");
    }

    // egui uses premultiplied source-over in the display's gamma space.
    fn composite(src: Color32, dst: Color32) -> Color32 {
        let ch = |s: u8, d: u8| {
            s.saturating_add(((u32::from(d) * u32::from(255 - src.a()) + 127) / 255) as u8)
        };
        Color32::from_rgb(
            ch(src.r(), dst.r()),
            ch(src.g(), dst.g()),
            ch(src.b(), dst.b()),
        )
    }

    #[test]
    fn roles_meet_contrast_on_rendered_surfaces_and_glass() {
        for seed in PRESETS.into_iter().chain([
            [0; 3],
            [255; 3],
            [128; 3],
            [255, 0, 0],
            [0, 255, 0],
            [0, 0, 255],
            [255, 255, 0],
            [0, 255, 255],
            [255, 0, 255],
            [1, 1, 2],
            [247, 246, 250],
        ]) {
            for mode in [Mode::Amoled, Mode::Light, Mode::Dark, Mode::System] {
                for glass in [true, false] {
                    let t = Theme::new(
                        Appearance {
                            theme_mode: mode,
                            custom_accent_color: seed,
                            use_custom_accent: true,
                            glass,
                            ..Default::default()
                        },
                        None,
                        None,
                    );
                    assert_eq!(t.glass_fill.is_opaque(), !glass);
                    if mode == Mode::Amoled {
                        assert_eq!(t.surface, Color32::BLACK)
                    }
                    for background in [
                        t.surface,
                        t.surface_low,
                        t.surface_container,
                        t.surface_high,
                        t.hover,
                        t.pressed,
                        t.primary_container,
                        composite(t.glass_fill, t.surface),
                        composite(t.glass_fill, t.surface_low),
                    ] {
                        for ink in [
                            t.on_surface,
                            t.on_surface_variant,
                            t.primary,
                            t.secondary,
                            t.error,
                            t.tertiary,
                        ] {
                            contrast(ink, background, 4.5);
                        }
                        contrast(t.outline, background, 3.);
                    }
                    for (fill, ink) in [
                        (t.primary, t.on_primary),
                        (t.secondary, t.on_secondary),
                        (t.on_surface, t.surface),
                    ] {
                        for fraction in [0., 0.06, 0.14] {
                            contrast(ink, mix(fill, ink, fraction), 4.5);
                        }
                    }
                    // Both ends and in-between values of selection animations.
                    for start in [t.hover, t.surface_low] {
                        for step in 0..=10 {
                            let background = mix(start, t.primary_container, step as f32 / 10.);
                            contrast(t.on_primary_container, background, 4.5);
                            contrast(t.on_surface_variant, background, 4.5);
                            contrast(t.primary, background, 3.);
                        }
                    }
                    contrast(t.on_primary, t.primary, 4.5);
                    contrast(t.on_secondary, t.secondary, 4.5);
                    contrast(t.on_error, t.error, 4.5);
                    contrast(t.on_primary_container, t.primary_container, 4.5);
                    assert_ne!(t.hover, t.pressed);
                    assert_ne!(t.surface, t.hover);
                }
            }
        }
    }

    #[test]
    fn valid_hex_and_invalid_input() {
        assert_eq!(parse_hex(" #10B981 "), Some(PRESETS[0]));
        assert_eq!(parse_hex("ff11Ac"), Some([255, 17, 172]));
        for invalid in [
            "#",
            "",
            "#0f0",
            "##10B981",
            "00fff",
            "12\u{2600}5",
            "deadbeef",
            "#00gt00",
            "12 345",
        ] {
            assert_eq!(parse_hex(invalid), None);
        }
    }

    #[test]
    fn system_changes_and_unusable_artwork_have_explicit_fallbacks() {
        let p = Appearance {
            theme_mode: Mode::System,
            reduce_motion: true,
            ..Default::default()
        };
        let t = Theme::new(p, None, Some([3, 5, 255]));
        assert_eq!(t.mode, Mode::Dark);
        assert_eq!(t.seed, PRESETS[0]);
        assert_eq!(t.motion, 0.);
        assert!(t.needs_update(p, Some(egui::Theme::Light), None));
        assert!(!t.needs_update(p, None, None));
        let p = Appearance {
            cover_accent: true,
            ..p
        };
        let blank = egui::ColorImage::new([2, 2], Color32::TRANSPARENT);
        assert_eq!(sample_cover(&blank), None);
        assert_eq!(
            sample_cover(&egui::ColorImage::new([0, 5], Color32::BLACK)),
            None
        );
        assert_eq!(
            sample_cover(&egui::ColorImage::new([1, 1], Color32::WHITE)),
            None
        );
        let seed = sample_cover(&egui::ColorImage::new([5, 2], rgb(PRESETS[4])));
        assert_eq!(p.seed(seed), PRESETS[4]);
        assert_eq!(p.seed(None), PRESETS[0]);
    }
}
