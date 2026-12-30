//! Small, keyboard-operable controls shared by the shell, player and lists.
use crate::theme::{self, shape, type_scale, Theme};
use eframe::egui::{
    self, Align2, Color32, FontId, Pos2, Rect, Response, RichText, Sense, Shape, Stroke, Ui, Vec2,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    Home,
    Search,
    Heart,
    Liked,
    Library,
    Wave,
    Queue,
    Lyrics,
    Downloads,
    Settings,
    Play,
    Pause,
    Previous,
    Next,
    Shuffle,
    Repeat,
    RepeatOne,
    Volume,
    Muted,
    Expand,
    Collapse,
    Add,
    More,
    Close,
    Back,
    Forward,
    Up,
    Down,
    Remove,
    Share,
    Clock,
    Check,
    Refresh,
    Music,
    Alert,
    Info,
    File,
    ListPlay,
}

impl Icon {
    /// All paths share a 24-unit view box. No dependence on symbol fonts.
    pub fn paint(self, painter: &egui::Painter, center: Pos2, size: f32, color: Color32) {
        use Icon::*;
        let s = size / 24.;
        let pos = |x: f32, y: f32| center + Vec2::new(x - 12., y - 12.) * s;
        let stroke = Stroke::new((1.85 * s).max(1.35), color);
        let path = |points: &[(f32, f32)]| {
            let points = points.iter().map(|&(x, y)| pos(x, y)).collect::<Vec<_>>();

            painter.add(Shape::line(points, stroke));
        };
        let line = |x, y, u, v| path(&[(x, y), (u, v)]);
        let fill = |points: &[(f32, f32)]| {
            painter.add(Shape::convex_polygon(
                points.iter().map(|&(x, y)| pos(x, y)).collect(),
                color,
                Stroke::NONE,
            ));
        };
        let dot = |x, y, r| {
            painter.circle_filled(pos(x, y), r * s, color);
        };
        let ring = |x, y, r| {
            painter.circle_stroke(pos(x, y), r * s, stroke);
        };
        let rounded = |x, y, u, v, r: f32| {
            painter.rect_stroke(Rect::from_min_max(pos(x, y), pos(u, v)), r * s, stroke);
        };
        let arc = |x: f32, y: f32, r: f32, a: f32, b: f32| {
            path(
                &(0..=14)
                    .map(|i| {
                        let v = egui::lerp(a..=b, i as f32 / 14.);
                        (x + v.cos() * r, y + v.sin() * r)
                    })
                    .collect::<Vec<_>>(),
            );
        };
        match self {
            Home => path(&[
                (3., 10.),
                (12., 2.8),
                (21., 10.),
                (21., 19.),
                (19.5, 20.5),
                (14.6, 20.5),
                (14.6, 14.),
                (9.4, 14.),
                (9.4, 20.5),
                (4.5, 20.5),
                (3., 19.),
                (3., 10.),
            ]),
            Search => {
                ring(10.3, 10.3, 7.);
                line(15.7, 15.7, 21., 21.)
            }
            Liked | Heart => {
                if self == Liked {
                    // Cover the antialiased join between the two convex lobes.
                    fill(&[(12., 6.4), (15., 11.), (12., 20.5), (9., 11.)]);
                }
                for direction in [-1., 1.] {
                    let points = [
                        (0., 6.4),
                        (1.6, 4.9),
                        (3.5, 4.),
                        (5.4, 4.),
                        (7.5, 4.7),
                        (9., 6.3),
                        (9.7, 8.4),
                        (9.6, 10.3),
                        (8.7, 12.4),
                        (7., 14.6),
                        (0., 20.5),
                    ]
                    .map(|(x, y)| (12. + direction * x, y));
                    if self == Liked {
                        fill(&points)
                    } else {
                        path(&points)
                    }
                }
            }
            Library => {
                line(4., 4., 4., 20.);
                line(9., 4., 9., 20.);
                path(&[(13., 5.), (17., 4.), (21., 19.), (17., 20.), (13., 5.)]);
            }
            Wave => {
                for (i, h) in [2., 6., 9., 4., 7., 2.].into_iter().enumerate() {
                    let x = 2. + i as f32 * 4.;
                    line(x, 12. - h, x, 12. + h)
                }
            }
            Queue | Add | ListPlay => {
                line(3., 5., 19., 5.);
                line(3., 11., 13., 11.);
                line(3., 17., 10., 17.);
                match self {
                    Add => {
                        line(14., 17., 22., 17.);
                        line(18., 13., 18., 21.);
                    }
                    ListPlay => fill(&[(15., 12.), (22., 16.5), (15., 21.)]),
                    _ => {
                        dot(16., 18., 2.8);
                        path(&[(18.8, 18.), (18.8, 9.), (22., 10.)]);
                    }
                }
            }
            Lyrics => {
                path(&[
                    (5., 3.5),
                    (19., 3.5),
                    (21., 5.5),
                    (21., 15.),
                    (19., 17.),
                    (11., 17.),
                    (5., 21.),
                    (5., 17.),
                    (3., 15.),
                    (3., 5.5),
                    (5., 3.5),
                ]);
                line(7.5, 8., 16.5, 8.);
                line(7.5, 12., 13., 12.)
            }
            Downloads => {
                path(&[
                    (3., 15.),
                    (3., 19.),
                    (4., 20.),
                    (20., 20.),
                    (21., 19.),
                    (21., 15.),
                ]);
                line(12., 3., 12., 15.);
                path(&[(7., 10.), (12., 15.), (17., 10.)]);
            }
            Settings => {
                ring(12., 12., 3.3);
                let mut pts = vec![];
                for i in 0..8 {
                    for (offset, r) in [
                        (-0.5, 7.8),
                        (-0.30, 7.8),
                        (-0.19, 10.),
                        (0.19, 10.),
                        (0.30, 7.8),
                    ] {
                        let angle = (i as f32 + offset) * std::f32::consts::FRAC_PI_4;
                        pts.push((12. + angle.cos() * r, 12. + angle.sin() * r));
                    }
                }
                pts.push(pts[0]);
                path(&pts)
            }
            Play => fill(&[(6., 4.), (7., 3.5), (21., 12.), (7., 20.5), (6., 20.)]),
            Pause => {
                for x in [5., 14.] {
                    painter.rect_filled(
                        Rect::from_min_max(pos(x, 4.), pos(x + 5., 20.)),
                        s * 1.1,
                        color,
                    );
                }
            }
            Previous | Next => {
                let x = |v| if self == Next { v } else { 24. - v };
                fill(&[(x(5.), 4.5), (x(16.), 12.), (x(5.), 19.5)]);
                painter.rect_filled(
                    Rect::from_min_max(
                        pos(if self == Next { 17. } else { 4. }, 4.5),
                        pos(if self == Next { 20. } else { 7. }, 19.5),
                    ),
                    s * 0.9,
                    color,
                );
            }
            Shuffle => {
                path(&[(3., 6.), (6., 6.), (9., 9.)]);
                path(&[(3., 18.), (6., 18.), (16., 6.), (21., 6.)]);
                path(&[(14.5, 15.), (17., 18.), (21., 18.)]);
                for y in [6., 18.] {
                    path(&[(18., y - 3.), (21., y), (18., y + 3.)])
                }
            }
            Repeat | RepeatOne => {
                path(&[
                    (3., 12.),
                    (3., 9.),
                    (4., 7.),
                    (6., 6.),
                    (20., 6.),
                    (17., 3.),
                ]);
                line(20., 6., 17., 9.);
                path(&[
                    (21., 12.),
                    (21., 15.),
                    (20., 17.),
                    (18., 18.),
                    (4., 18.),
                    (7., 21.),
                ]);
                line(4., 18., 7., 15.);
                if self == RepeatOne {
                    path(&[(10., 10.5), (12., 9.), (12., 15.)])
                }
            }
            Volume | Muted => {
                path(&[
                    (3., 9.),
                    (6., 9.),
                    (11., 5.),
                    (11., 19.),
                    (6., 15.),
                    (3., 15.),
                    (3., 9.),
                ]);
                if self == Volume {
                    arc(10., 12., 6., -0.65, 0.65);
                    arc(10., 12., 10.5, -0.75, 0.75)
                } else {
                    line(15., 9., 21., 15.);
                    line(15., 15., 21., 9.)
                }
            }
            Expand => {
                for x in [-1., 1.] {
                    for y in [-1., 1.] {
                        path(&[
                            (12. + 3. * x, 12. + 8. * y),
                            (12. + 8. * x, 12. + 8. * y),
                            (12. + 8. * x, 12. + 3. * y),
                        ])
                    }
                }
            }
            More => {
                for x in [5., 12., 19.] {
                    dot(x, 12., 1.7)
                }
            }
            Close => {
                line(5., 5., 19., 19.);
                line(5., 19., 19., 5.)
            }
            Back => {
                line(4., 12., 20., 12.);
                path(&[(11., 5.), (4., 12.), (11., 19.)])
            }
            Forward => path(&[(9., 5.), (16., 12.), (9., 19.)]),
            Up => {
                path(&[(6., 10.), (12., 4.), (18., 10.)]);
                line(12., 4., 12., 20.)
            }
            Down => {
                path(&[(6., 14.), (12., 20.), (18., 14.)]);
                line(12., 4., 12., 20.)
            }
            Collapse => path(&[(5., 9.), (12., 16.), (19., 9.)]),
            Remove => {
                line(4., 6., 20., 6.);
                line(9., 3., 15., 3.);
                path(&[(6., 7.), (7., 20.), (17., 20.), (18., 7.)]);
                line(10., 10., 10., 16.);
                line(14., 10., 14., 16.);
            }
            Share => {
                ring(5., 12., 2.6);
                ring(18., 5., 2.6);
                ring(18., 19., 2.6);
                line(7., 10.5, 15.5, 6.);
                line(7., 13.5, 15.5, 18.)
            }
            Clock => {
                ring(12., 12., 9.);
                path(&[(12., 6.), (12., 12.), (16., 14.)]);
            }
            Check => path(&[(4., 12.), (10., 18.), (20., 6.)]),
            Refresh => {
                arc(12., 12., 8.5, 0.1, 5.6);
                path(&[(19., 3.), (19., 8.), (14., 8.)]);
            }
            Music => {
                dot(6., 18., 3.);
                dot(17., 16., 3.);
                path(&[(9., 18.), (9., 5.), (20., 3.), (20., 16.)]);
            }
            Info => {
                ring(12., 12., 9.);
                line(12., 11., 12., 17.);
                dot(12., 7.35, 1.1);
            }
            Alert => {
                ring(12., 12., 9.);
                line(12., 7., 12., 13.);
                dot(12., 16.5, 1.1);
            }
            File => {
                rounded(4., 3., 20., 21., 2.);
                line(12., 7., 12., 17.);
                line(7., 12., 17., 12.)
            }
        }
    }
}

pub fn describe(ui: &Ui, response: &Response, label: &str, selected: Option<bool>) {
    response.widget_info(|| match selected {
        Some(checked) => egui::WidgetInfo::selected(
            egui::WidgetType::SelectableLabel,
            ui.is_enabled(),
            checked,
            label,
        ),
        None => egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), label),
    });
}

pub fn focus(ui: &Ui, response: &Response, rounding: f32) {
    if response.has_focus() {
        if response.gained_focus() {
            // Leave a glimpse of the next virtualized row for arrow and Tab navigation.
            ui.scroll_to_rect(response.rect.expand2(Vec2::new(0., 20.)), None);
        }
        ui.painter().rect_stroke(
            response.rect.expand(1.),
            rounding,
            Stroke::new(2.0_f32, Theme::of(ui).primary),
        );
    }
}

/// A custom slider consumes arrows itself. Otherwise egui will also move
/// focus to a neighbouring button after the first key press.
pub fn lock_arrows(ui: &Ui, response: &Response, vertical: bool) {
    ui.memory_mut(|m| {
        m.set_focus_lock_filter(
            response.id,
            egui::EventFilter {
                horizontal_arrows: true,
                vertical_arrows: vertical,
                ..Default::default()
            },
        )
    });
    if response.gained_focus() {
        ui.ctx().request_repaint();
    }
}

/// Split the play triangle into two convex halves and open them into the
/// pause bars. Use the resting glyphs at either end for crisp edges.
pub fn play_pause(painter: &egui::Painter, center: Pos2, size: f32, ink: Color32, playing: f32) {
    if playing == 0. || playing == 1. {
        let glyph = if playing == 0. {
            Icon::Play
        } else {
            Icon::Pause
        };
        glyph.paint(painter, center, size, ink);
        return;
    }
    let p = |from: [f32; 2], to: [f32; 2]| {
        let position = egui::lerp(Vec2::from(from)..=Vec2::from(to), playing);
        center + (position - Vec2::splat(12.)) * (size / 24.)
    };
    for points in [
        [
            p([6., 3.5], [5., 4.]),
            p([13.5, 7.75], [10., 4.]),
            p([13.5, 16.25], [10., 20.]),
            p([6., 20.5], [5., 20.]),
        ],
        [
            p([13.5, 7.75], [14., 4.]),
            p([21., 12.], [19., 4.]),
            p([21., 12.], [19., 20.]),
            p([13.5, 16.25], [14., 20.]),
        ],
    ] {
        painter.add(Shape::convex_polygon(points.into(), ink, Stroke::NONE));
    }
}

pub fn icon(ui: &mut Ui, glyph: Icon, label: &str) -> Response {
    icon_button(ui, glyph, label, 36., false)
}

pub fn icon_button(ui: &mut Ui, glyph: Icon, label: &str, size: f32, selected: bool) -> Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(size), Sense::click());
    describe(ui, &response, label, selected.then_some(true));
    if ui.is_rect_visible(rect) {
        let t = Theme::of(ui);
        let down = response.is_pointer_button_down_on();
        let ink = if !ui.is_enabled() {
            t.outline
        } else if selected || glyph == Icon::Liked {
            t.primary
        } else if response.hovered() {
            t.on_surface
        } else {
            t.on_surface_variant
        };
        if down || response.hovered() {
            let radius = size * 0.48;
            ui.ctx()
                .data_mut(|d| d.insert_temp(response.id.with("pet-radius"), radius));
            ui.painter().circle_filled(
                rect.center(),
                radius,
                if down { t.pressed } else { t.hover },
            );
        }
        let mut side = (size * 0.6).clamp(16., 25.) - if down { 1.5 } else { 0. };
        if matches!(glyph, Icon::Heart | Icon::Liked) {
            let heart = crate::motion::toggle(
                ui.ctx(),
                response.id.with("heart"),
                glyph == Icon::Liked,
                t.motion * 1.4,
            );
            side *= 1. + crate::motion::pulse(heart) * 0.24;
        }
        glyph.paint(ui.painter(), rect.center(), side, ink);
        if selected && glyph != Icon::Liked {
            ui.painter()
                .circle_filled(rect.center_bottom() - Vec2::new(0., 2.), 1.8, t.primary);
        }
        focus(ui, &response, size / 2.);
        crate::pet::register_surface(ui.ctx(), response.id, response.interact_rect, true);
    }
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(label)
}

pub fn action(ui: &mut Ui, label: &str, primary: bool) -> Response {
    action_enabled(ui, label, primary, true)
}

pub fn action_enabled(ui: &mut Ui, label: &str, primary: bool, enabled: bool) -> Response {
    let t = Theme::of(ui);
    if !enabled {
        // egui's disabled tint also fades the label. Keep the text legible
        // and signal unavailability with an unfilled outline instead.
        let caption = ui.painter().layout_no_wrap(
            label.to_owned(),
            FontId::proportional(type_scale::LABEL),
            t.on_surface_variant,
        );
        let size = (caption.size() + ui.spacing().button_padding * 2.).max(Vec2::new(0., 36.));
        let response = ui.add_enabled(false, |ui: &mut Ui| {
            ui.allocate_response(size, Sense::click())
        });
        response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, false, label));
        ui.painter().rect_stroke(
            response.rect,
            shape::ITEM,
            Stroke::new(1.0_f32, t.separator),
        );
        ui.painter().galley(
            response.rect.center() - caption.size() * 0.5,
            caption,
            t.on_surface_variant,
        );
        return response;
    }
    let (bg, fg) = if primary {
        (t.primary, t.on_primary)
    } else {
        (t.surface_container, t.on_surface)
    };
    let response = ui.add(
        egui::Button::new(RichText::new(label).color(fg).size(type_scale::LABEL))
            .rounding(shape::ITEM)
            .wrap_mode(egui::TextWrapMode::Extend)
            .fill(bg)
            .stroke(Stroke::NONE)
            .min_size(Vec2::new(0., 36.)),
    );
    if response.hovered() || response.is_pointer_button_down_on() {
        ui.ctx()
            .data_mut(|d| d.insert_temp(response.id.with("pet-radius"), shape::ITEM));
        ui.painter().rect_stroke(
            response.rect,
            shape::ITEM,
            Stroke::new(
                if response.is_pointer_button_down_on() {
                    2.5_f32
                } else {
                    1.5_f32
                },
                theme::mix(bg, fg, 0.55),
            ),
        );
    }
    focus(ui, &response, shape::ITEM);
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

pub fn title(ui: &mut Ui, label: &str) -> Response {
    ui.label(
        RichText::new(label)
            .font(heading(type_scale::TITLE))
            .color(Theme::of(ui).on_surface),
    )
}

pub fn heading(size: f32) -> FontId {
    FontId::new(size, egui::FontFamily::Name("cibitube-medium".into()))
}

/// Fit long song names to their own column, even when they have no spaces.
pub fn line(ui: &Ui, rect: Rect, text: &str, font: FontId, color: Color32) {
    if rect.width() < 2. || !ui.is_rect_visible(rect) {
        return;
    }
    let mut job = egui::text::LayoutJob::simple_singleline(text.to_owned(), font, color);
    job.wrap.max_width = rect.width();
    job.wrap.max_rows = 1;
    job.wrap.break_anywhere = true;
    let painter = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
    let galley = painter.layout_job(job);
    let top = rect.center().y - galley.size().y * 0.5;
    painter.galley(Pos2::new(rect.left(), top), galley, color);
}

pub fn metadata(ui: &Ui, rect: Rect, title: &str, artist: &str, active: bool) {
    let t = Theme::of(ui);
    let ink = if active { t.primary } else { t.on_surface };
    let compact = rect.height() < 48.;
    let sep = if compact { 9. } else { 10.5 };
    let mut row = Rect::from_center_size(rect.center(), Vec2::new(rect.width(), sep * 2.15));
    if artist.is_empty() {
        line(ui, row, title, heading(15.), ink);
    } else {
        row = row.translate(Vec2::new(0., -sep));
        line(
            ui,
            row,
            title,
            heading(if compact { 14. } else { 15. }),
            ink,
        );
        line(
            ui,
            row.translate(Vec2::new(0., sep * 2.)),
            artist,
            FontId::proportional(13.),
            t.on_surface_variant,
        );
    }
}

pub fn empty(ui: &mut Ui, icon: Icon, headline: &str, detail: &str) {
    let t = Theme::of(ui);
    // Reserve room for the description and primary action on short pages.
    let spacious = ui.available_height() >= 224.;
    ui.add_space(if spacious {
        (ui.available_height() * 0.13).min(64.)
    } else {
        theme::space::XS
    });
    ui.vertical_centered(|ui| {
        if spacious {
            let (r, _) = ui.allocate_exact_size(Vec2::splat(52.), Sense::hover());
            icon.paint(ui.painter(), r.center(), 38., t.secondary);
        }
        ui.label(RichText::new(headline).font(heading(type_scale::SECTION)));
        if !detail.is_empty() {
            ui.label(RichText::new(detail).color(t.on_surface_variant));
        }
    });
}

pub fn status(ui: &mut Ui, message: &str, error: bool) {
    let t = Theme::of(ui);
    ui.horizontal_wrapped(|ui| {
        let (r, _) = ui.allocate_exact_size(Vec2::splat(22.), Sense::hover());
        let (fg, bg) = if error {
            (t.on_error, t.error)
        } else {
            (t.on_secondary, t.secondary)
        };
        ui.painter().circle_filled(r.center(), 10., bg);
        if error {
            ui.painter()
                .text(r.center(), Align2::CENTER_CENTER, "!", heading(14.), fg);
        } else {
            Icon::Check.paint(ui.painter(), r.center(), 15., fg)
        }
        ui.label(RichText::new(message).color(if error { t.error } else { t.on_surface }));
    });
}
