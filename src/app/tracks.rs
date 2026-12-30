//! Virtualized rows. Painting borrows the library, then only the chosen action
//! is applied. Queue indices, including duplicate tracks, stay significant.
use super::*;
use crate::{
    i18n::text,
    theme::{shape, space},
    ui::{self, Icon},
};
use egui::{Align, Align2, FontId, Layout, Sense, Ui};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum Collection {
    Liked,
    Results,
    Recommendations,
    History,
    Playlist,
    Queue,
    Downloads,
    Imported,
    Saved,
}

impl Collection {
    pub(super) fn includes(self, track: &Track) -> bool {
        match self {
            Self::Imported => track.id.starts_with("local:"),
            Self::Saved => !track.id.starts_with("local:"),
            _ => true,
        }
    }
    fn downloads(self) -> bool {
        matches!(self, Self::Downloads | Self::Saved | Self::Imported)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Action {
    Play,
    Favorite,
    Download,
    Next,
    Append,
    AddToPlaylist,
    Move(usize),
    Up,
    Down,
    Remove,
    Relink,
    AttachLyrics,
}

struct QueueDrag {
    index: usize,
    track: String,
}

pub(super) fn queue_drag(response: &egui::Response, index: usize, track: &Track) {
    if response.drag_started_by(egui::PointerButton::Primary) {
        egui::DragAndDrop::set_payload(
            &response.ctx,
            QueueDrag {
                index,
                track: track.id.clone(),
            },
        );
    }
}

// Use the virtual list's origin so a drag can outlive its source row while scrolling.
pub(super) fn queue_drop(
    ui: &Ui,
    first: usize,
    height: f32,
    queue: &[Track],
    accent: Color32,
) -> Option<(usize, usize)> {
    let drag = egui::DragAndDrop::payload::<QueueDrag>(ui.ctx())?;
    if queue.get(drag.index)?.id != drag.track {
        return None;
    }
    let pos = ui.ctx().pointer_interact_pos()?;
    let rows = ui.max_rect();
    let viewport = ui.clip_rect();
    if !viewport.contains(pos) || !rows.x_range().contains(pos.x) {
        return None;
    }
    let step = height + ui.spacing().item_spacing.y;
    let offset = (pos.y - rows.top() + ui.spacing().item_spacing.y * 0.5) / step;
    let target = (first + offset.floor() as usize).min(queue.len() - 1);
    ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
    if target != drag.index {
        let y = rows.top()
            + (target as f32 - first as f32) * step
            + if target > drag.index { height } else { 0. };
        ui.painter()
            .hline(rows.x_range(), y, Stroke::new(3_f32, accent));
    }
    if ui.input(|i| i.pointer.primary_released()) {
        egui::DragAndDrop::take_payload::<QueueDrag>(ui.ctx());
        return (target != drag.index).then_some((drag.index, target));
    }
    let edge = 28.;
    let speed = ((edge - (pos.y - viewport.top())).max(0.)
        - (edge - (viewport.bottom() - pos.y)).max(0.))
        / edge;
    if speed != 0. {
        let dt = ui.input(|i| i.stable_dt.min(0.05));
        ui.scroll_with_delta_animation(
            Vec2::new(0., speed * 520. * dt),
            egui::style::ScrollAnimation::none(),
        );
        ui.ctx().request_repaint();
    }
    None
}

fn options(
    kind: Collection,
    index: usize,
    count: usize,
    active: bool,
    missing: bool,
    local: bool,
) -> Vec<(Action, Icon, &'static str)> {
    use Action::*;
    let mut items = Vec::new();
    if kind == Collection::Queue {
        if !active {
            items.push((Next, Icon::ListPlay, text("Играть следующим")));
        }
        if index > 0 {
            items.push((Up, Icon::Up, text("Выше")));
        }
        if index + 1 < count {
            items.push((Down, Icon::Down, text("Ниже")));
        }
        if local {
            items.push((AttachLyrics, Icon::Lyrics, text("Добавить текст")));
        } else {
            items.push((AddToPlaylist, Icon::Add, text("Добавить в плейлист")));
        }
        if !active {
            items.push((Remove, Icon::Remove, text("Убрать из очереди")));
        }
    } else {
        if !missing {
            items.push((Next, Icon::ListPlay, text("Играть следующим")));
            items.push((Append, Icon::Queue, text("В конец очереди")));
        }
        if !local {
            items.push((AddToPlaylist, Icon::Add, text("Добавить в плейлист")));
        }
        if kind.downloads() {
            if missing && !local {
                items.push((Download, Icon::Downloads, text("Скачать заново")));
            }
            items.push((Relink, Icon::File, text("Перепривязать файл")));
            items.push((AttachLyrics, Icon::Lyrics, text("Добавить текст")));
            items.push((Remove, Icon::Remove, text("Удалить из загрузок")));
        } else if !local {
            items.push((Download, Icon::Downloads, text("Скачать трек")));
        }
    }
    items
}

// Keyboard focus stays inside a row menu. Request focus after rendering it
// so the Enter key that opened it cannot also trigger the first command.
fn menu_focus(ui: &Ui, row: &egui::Response, items: &[egui::Response], opened: bool) {
    use egui::{Key, Modifiers};
    if items.is_empty() {
        return;
    }
    if ui.input(|i| i.key_pressed(Key::Escape)) {
        // Do not register a modal layer for the next frame when closing.
        row.request_focus();
        return;
    }
    let layer = ui.layer_id();
    ui.memory_mut(|m| m.set_modal_layer(layer));
    let focused = items.iter().position(|item| item.has_focus());
    if let Some(i) = focused {
        let item = &items[i];
        ui.memory_mut(|m| {
            m.set_focus_lock_filter(
                item.id,
                egui::EventFilter {
                    tab: true,
                    horizontal_arrows: true,
                    vertical_arrows: true,
                    escape: false,
                },
            )
        });
        if item.gained_focus() {
            ui.ctx().request_repaint();
        }
    }
    let target = ui.input_mut(|input| {
        if opened || input.consume_key(Modifiers::NONE, Key::Home) {
            Some(0)
        } else if input.consume_key(Modifiers::NONE, Key::End) {
            Some(items.len() - 1)
        } else if input.consume_key(Modifiers::NONE, Key::ArrowUp)
            || input.consume_key(Modifiers::SHIFT, Key::Tab)
        {
            Some((focused.unwrap_or(0) + items.len() - 1) % items.len())
        } else if input.consume_key(Modifiers::NONE, Key::ArrowDown)
            || input.consume_key(Modifiers::NONE, Key::Tab)
        {
            Some(focused.map_or(0, |i| (i + 1) % items.len()))
        } else {
            None
        }
    });
    if let Some(index) = target {
        items[index].request_focus();
        ui.ctx().request_repaint();
    }
}

fn next_destination(index: usize, current: Option<usize>) -> usize {
    current.map_or(0, |playing| playing + usize::from(index > playing))
}

/// Filtering a large collection should never copy every title and URI on every frame.
enum Rows<'a> {
    All(&'a [Track]),
    Filtered(Vec<&'a Track>),
}
impl Rows<'_> {
    fn len(&self) -> usize {
        match self {
            Self::All(rows) => rows.len(),
            Self::Filtered(rows) => rows.len(),
        }
    }
    fn track(&self, index: usize) -> &Track {
        match self {
            Self::All(rows) => &rows[index],
            Self::Filtered(rows) => rows[index],
        }
    }
    fn to_queue(&self) -> Vec<Track> {
        match self {
            Self::All(rows) => rows.to_vec(),
            Self::Filtered(rows) => rows.iter().copied().cloned().collect(),
        }
    }
}
impl MetrolistApp {
    fn track_list(
        &self,
        ui: &mut Ui,
        tracks: &Rows<'_>,
        kind: Collection,
    ) -> Option<(usize, Action)> {
        let mut clicked = None;
        ui.spacing_mut().item_spacing.y = space::XS;
        egui::ScrollArea::vertical()
            .id_salt((
                "tracks",
                kind,
                self.selected_playlist
                    .as_ref()
                    .filter(|_| kind == Collection::Playlist)
                    .map(|p| &p.id),
            ))
            .auto_shrink([false, false])
            .show_rows(ui, 60., tracks.len(), |ui, range| {
                let first = range.start;
                for index in range {
                    let track = tracks.track(index);
                    if let Some(action) = ui
                        .push_id((index, &track.id), |ui| {
                            self.track_row(ui, track, index, tracks.len(), kind)
                        })
                        .inner
                    {
                        clicked = Some((index, action));
                    }
                }
                if kind == Collection::Queue {
                    if let Some((from, to)) =
                        queue_drop(ui, first, 60., &self.queue, self.theme.primary)
                    {
                        clicked = Some((from, Action::Move(to)));
                    }
                }
            });
        clicked
    }

    fn track_row(
        &self,
        ui: &mut Ui,
        track: &Track,
        index: usize,
        count: usize,
        kind: Collection,
    ) -> Option<Action> {
        let current = if kind == Collection::Queue {
            self.current_index == Some(index)
        } else {
            self.current_track().is_some_and(|t| t.id == track.id)
        };
        let local = track.id.starts_with("local:");
        let t = self.theme;
        let width = ui.available_width();
        let narrow = width < 460.;

        let show_time = width >= 400.;
        let show_download =
            width >= 570. && !local && !kind.downloads() && kind != Collection::Queue;
        let show_index = width >= 520. || kind == Collection::Queue && !narrow;
        let (r, _) = ui.allocate_exact_size(Vec2::new(width, 60.), Sense::hover());
        if !ui.is_rect_visible(r) {
            return None;
        }
        let missing = kind.downloads() && self.local_art(ui.ctx(), track).0 == Some(false);
        let mut hit = r;
        hit.max.x -= if show_download { 120. } else { 82. };
        let sense = if kind == Collection::Queue {
            Sense::click_and_drag()
        } else {
            Sense::click()
        };
        let row = ui.interact(hit, ui.id().with("play-row"), sense);
        if kind == Collection::Queue {
            queue_drag(&row, index, track);
        }
        let hint = if missing {
            text("Перепривязать файл")
        } else {
            text("Воспроизвести")
        };
        let label = format!("{hint} · {} — {}", track.title, track.artist);
        ui::describe(ui, &row, &label, Some(current));
        let hover = row.hovered() || row.has_focus();
        let bg = if row.is_pointer_button_down_on() {
            t.pressed
        } else if hover {
            t.hover
        } else if current {
            t.surface_container
        } else {
            Color32::TRANSPARENT
        };
        ui.painter().rect_filled(r, shape::FIELD, bg);
        ui::focus(ui, &row, shape::FIELD);
        if current {
            ui.painter().rect_filled(
                Rect::from_center_size(r.left_center() + Vec2::new(1.5, 0.), Vec2::new(3., 24.)),
                1.5,
                t.primary,
            );
        }
        if show_index {
            let at = r.left_center() + Vec2::new(24., 0.);
            if hover || current {
                let icon = if missing {
                    Icon::File
                } else if hover {
                    Icon::Play
                } else {
                    Icon::Wave
                };
                icon.paint(ui.painter(), at, 18., t.primary);
            } else {
                ui.painter().text(
                    at,
                    Align2::CENTER_CENTER,
                    (index + 1).to_string(),
                    FontId::proportional(13.),
                    t.on_surface_variant,
                );
            }
        }
        let art = Rect::from_center_size(
            r.left_center() + Vec2::new(if show_index { 68. } else { 32. }, 0.),
            Vec2::splat(46.),
        );
        self.artwork(ui, track, art, self.settings.album_art_rounding.min(23.));
        if !show_index && hover {
            ui.painter().circle_filled(art.center(), 15., t.primary);
            (if missing { Icon::File } else { Icon::Play }).paint(
                ui.painter(),
                art.center(),
                18.,
                t.on_primary,
            );
        }
        let mut metadata = hit;
        metadata.min.x = art.right() + space::MD;
        if show_time {
            let time = hit.right_center() - Vec2::new(34., 0.);
            ui.painter().text(
                time,
                Align2::CENTER_CENTER,
                &track.duration_text,
                FontId::proportional(13.),
                t.on_surface_variant,
            );
            metadata.max.x -= 66.;
        } else {
            metadata.max.x -= space::XS;
        }
        if missing {
            metadata.min.x += 22.;
            Icon::Alert.paint(
                ui.painter(),
                metadata.left_center() - Vec2::new(14., 0.),
                18.,
                t.error,
            );
        }
        ui::metadata(
            ui,
            metadata,
            &track.title,
            if missing {
                text("Файл не найден")
            } else {
                &track.artist
            },
            current,
        );
        let mut action = None;
        if row.clicked() {
            action = Some(if missing {
                Action::Relink
            } else {
                Action::Play
            });
        }
        let row = row
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(label);
        let mut controls = r;
        controls.max.x -= 6.;
        controls.min.x = hit.max.x;
        let mut tools = ui.new_child(
            egui::UiBuilder::new()
                .id_salt("track-tools")
                .max_rect(controls)
                .layout(Layout::right_to_left(Align::Center)),
        );
        tools.spacing_mut().item_spacing.x = 2.;
        let more = ui::icon(&mut tools, Icon::More, text("Действия с треком"));
        let liked = kind == Collection::Liked || self.library.is_liked(&track.id);
        if ui::icon_button(
            &mut tools,
            if liked { Icon::Liked } else { Icon::Heart },
            Self::heart_hint(liked),
            36.,
            liked,
        )
        .clicked()
        {
            action = Some(Action::Favorite);
        }
        if show_download && ui::icon(&mut tools, Icon::Downloads, text("Скачать трек")).clicked()
        {
            action = Some(Action::Download);
        }
        let id = row.id.with("actions");
        let keyboard = (more.clicked() && more.has_focus())
            || ((row.has_focus() || more.has_focus())
                && ui.input_mut(|i| i.consume_key(egui::Modifiers::SHIFT, egui::Key::F10)));
        if more.clicked() || row.secondary_clicked() || keyboard {
            ui.memory_mut(|m| m.toggle_popup(id));
        }
        let above = ui.ctx().screen_rect().bottom() - r.bottom() < 232.;
        egui::popup_above_or_below_widget(
            ui,
            id,
            &more,
            if above {
                egui::AboveOrBelow::Above
            } else {
                egui::AboveOrBelow::Below
            },
            // The secondary click lands on the row, outside the menu button.
            if row.secondary_clicked() {
                egui::PopupCloseBehavior::IgnoreClicks
            } else {
                egui::PopupCloseBehavior::CloseOnClick
            },
            |ui| {
                ui.set_min_width(226.);
                ui.spacing_mut().item_spacing.y = 2.;
                let menu = options(kind, index, count, current, missing, local);

                let mut items = Vec::with_capacity(menu.len());
                for (choice, icon, title) in menu {
                    let (r, item) = ui
                        .allocate_exact_size(Vec2::new(ui.available_width(), 34.), Sense::click());
                    ui::describe(ui, &item, title, None);
                    if item.hovered() || item.has_focus() || item.is_pointer_button_down_on() {
                        ui.painter().rect_filled(r, shape::COVER, t.hover);
                    }
                    let color = if choice == Action::Remove {
                        t.error
                    } else {
                        t.on_surface
                    };
                    icon.paint(
                        ui.painter(),
                        r.left_center() + Vec2::new(15., 0.),
                        18.,
                        color,
                    );
                    ui.painter().text(
                        r.left_center() + Vec2::new(32., 0.),
                        Align2::LEFT_CENTER,
                        title,
                        FontId::proportional(14.),
                        color,
                    );
                    ui::focus(ui, &item, shape::COVER);
                    if item.clicked() {
                        action = Some(choice);
                        ui.memory_mut(|m| m.close_popup());
                        if item.has_focus() {
                            row.request_focus();
                        }
                    }
                    items.push(item);
                }
                if action.is_none() {
                    menu_focus(ui, &row, &items, keyboard);
                }
            },
        );
        action
    }

    pub(super) fn show_tracks(&mut self, ui: &mut Ui, kind: Collection) {
        let tracks = match kind {
            Collection::Liked => Rows::All(&self.library.liked_tracks),
            Collection::Playlist => Rows::All(&self.playlist_tracks),
            Collection::History => Rows::All(&self.library.history),
            Collection::Downloads => Rows::All(&self.library.downloaded_tracks),
            Collection::Queue => Rows::All(&self.queue),
            Collection::Results => Rows::All(&self.search_results),
            Collection::Imported | Collection::Saved => Rows::Filtered(
                self.library
                    .downloaded_tracks
                    .iter()
                    .filter(|track| kind.includes(track))
                    .collect(),
            ),
            Collection::Recommendations => Rows::Filtered(
                self.recommendations
                    .iter()
                    .flat_map(|feed| {
                        feed.tracks.iter().filter(|track| {
                            !feed.excluded_tracks.contains(&track.id)
                                && !self.library.is_liked(&track.id)
                        })
                    })
                    .take(24)
                    .collect(),
            ),
        };
        if tracks.len() == 0 {
            if kind.downloads() {
                ui::empty(
                    ui,
                    Icon::Downloads,
                    text("Здесь пока нет файлов"),
                    text("Перетащите аудиофайл в окно или добавьте его с диска."),
                );
            }
            return;
        }
        let Some((index, action)) = self.track_list(ui, &tracks, kind) else {
            return;
        };
        let track = tracks.track(index).clone();
        match action {
            Action::Play => {
                if !kind.downloads() {
                    if kind != Collection::Queue {
                        self.queue = tracks.to_queue();
                    }
                    self.current_index = Some(index);
                }
                self.play_track(track);
            }
            Action::Favorite => self.library.toggle_like(track),
            Action::Download => self.download_track(track),
            Action::Next if kind == Collection::Queue => {
                let next = next_destination(index, self.current_index);
                self.move_queue_entry(index, next);
            }
            Action::Next => self.queue_as_next(track),
            Action::Append => {
                self.queue.push(track);
                self.save_queue_state();
                self.status_message = Some(text("Трек добавлен в очередь").into());
            }
            Action::AddToPlaylist => self.open_playlist_picker(ui.ctx(), track),
            Action::Relink => self.pick_replacement_audio(track),
            Action::AttachLyrics => self.pick_lyrics_for_track(track.id),
            Action::Move(to) => self.move_queue_entry(index, to),
            Action::Up => self.move_queue_entry(index, index.saturating_sub(1)),
            Action::Down => self.move_queue_entry(index, index + 1),
            Action::Remove if kind.downloads() => {
                self.library.downloaded_tracks.retain(|t| t.id != track.id);
                self.library.local_audio.remove(&track.id);
                self.library.save();
            }
            Action::Remove if kind == Collection::Queue && self.current_index != Some(index) => {
                self.queue.remove(index);
                if let Some(current) = &mut self.current_index {
                    *current -= usize::from(index < *current);
                }
                self.prefetch_plan = None;
                self.save_queue_state();
            }
            Action::Remove => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn keyboard_menu_takes_focus_and_restores_the_row_on_escape() {
        let ctx = egui::Context::default();
        let popup = egui::Id::new("menu-test");
        let frame = |open, key| {
            let mut input = egui::RawInput::default();
            if let Some(key) = key {
                input.events.push(egui::Event::Key {
                    key,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                });
            }
            let mut focused = None;
            let _output = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let row = ui.button("row");
                    if open {
                        ui.memory_mut(|m| m.open_popup(popup));
                    }
                    egui::popup_above_or_below_widget(
                        ui,
                        popup,
                        &row,
                        egui::AboveOrBelow::Below,
                        egui::PopupCloseBehavior::CloseOnClick,
                        |ui| {
                            let items = [ui.button("one"), ui.button("two")];
                            menu_focus(ui, &row, &items, open);
                            focused = items.iter().position(|item| item.has_focus());
                        },
                    );
                    if row.has_focus() {
                        focused = Some(2);
                    }
                });
            });
            focused
        };
        use egui::Key;
        frame(true, None);
        assert_eq!(frame(false, None), Some(0));
        frame(false, Some(Key::ArrowDown));
        assert_eq!(frame(false, None), Some(1));
        frame(false, Some(Key::Tab));
        assert_eq!(frame(false, None), Some(0));
        frame(false, Some(Key::Escape));
        assert_eq!(frame(false, None), Some(2));
        assert!(!ctx.memory(|m| m.is_popup_open(popup)));
    }

    #[test]
    fn drag_queue_rows_in_both_sizes() {
        use egui::{Event, PointerButton, RawInput};
        let queue: Vec<_> = (0..4)
            .map(|i| Track {
                id: (i % 2).to_string(),
                artist: String::new(),
                title: i.to_string(),
                duration_text: String::new(),
                thumbnail_url: None,
            })
            .collect();
        for height in [54., 60.] {
            for (from, to) in [(3, 0), (0, 2), (1, 1)] {
                let ctx = egui::Context::default();
                let mut moved = None;
                let mut clicked = None;
                let mut centers = [Pos2::ZERO; 4];
                for frame in 0..5 {
                    let pos = centers[if frame < 3 { from } else { to }];
                    let mut input = RawInput::default();
                    input.events.push(Event::PointerMoved(pos));
                    if frame == 2 || frame == 4 {
                        input.events.push(Event::PointerButton {
                            pos,
                            button: PointerButton::Primary,
                            pressed: frame == 2,
                            modifiers: Default::default(),
                        });
                    }
                    let _ = ctx.run(input, |ctx| {
                        egui::CentralPanel::default().show(ctx, |ui| {
                            egui::ScrollArea::vertical().show_rows(
                                ui,
                                height,
                                queue.len(),
                                |ui, range| {
                                    let first = range.start;
                                    for index in range {
                                        let (r, response) = ui.allocate_exact_size(
                                            Vec2::new(220., height),
                                            Sense::click_and_drag(),
                                        );
                                        centers[index] = r.center();
                                        queue_drag(&response, index, &queue[index]);
                                        if response.clicked() {
                                            clicked = Some(index);
                                        }
                                    }
                                    moved = queue_drop(ui, first, height, &queue, Color32::WHITE);
                                },
                            );
                        });
                    });
                }
                assert_eq!(moved, (from != to).then_some((from, to)));
                assert_eq!(clicked, (from == to).then_some(from));
            }
        }
    }

    #[test]
    fn queue_actions_preserve_current_and_duplicate_positions() {
        let list = options(Collection::Queue, 1, 3, true, false, false);
        assert!(list.iter().any(|e| e.0 == Action::Up));
        assert!(list.iter().any(|e| e.0 == Action::Down));
        assert!(list
            .iter()
            .all(|e| !matches!(e.0, Action::Remove | Action::Next)));
        assert_eq!(next_destination(0, Some(2)), 2);
        assert_eq!(next_destination(4, Some(2)), 3);
        assert_eq!(next_destination(2, None), 0);
    }
    #[test]
    fn local_file_recovery_is_not_a_network_download() {
        let list = options(Collection::Downloads, 0, 1, false, true, true);
        assert_eq!(
            list.iter().map(|x| x.0).collect::<Vec<_>>(),
            [Action::Relink, Action::AttachLyrics, Action::Remove]
        );
        let remote = options(Collection::Downloads, 0, 1, false, true, false);
        assert!(remote.iter().any(|e| e.0 == Action::Download));
    }
}
