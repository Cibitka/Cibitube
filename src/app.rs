use crate::discord::DiscordRpc;
use crate::downloader::{DownloadControl, DownloadEvent, DownloadState, Downloader};
use crate::google_oauth::LoginMode;
use crate::innertube::{InnertubeClient, PlaylistChoice, PlaylistMembership};
use crate::library::Library;
use crate::lyrics::LyricsClient;
use crate::models::{AccountProfile, ActiveTab, Lyrics, PlaybackInfo, Playlist, Track};
use crate::player::{AudioPlayer, PlaybackEvent};
use crate::settings::AppSettings;
use eframe::egui::{self, Color32, Pos2, Rect, RichText, Rounding, Stroke, Vec2};
#[cfg(target_os = "linux")]
use raw_window_handle::HasWindowHandle;
use std::sync::mpsc;
use std::sync::Arc;

mod artwork;
mod browse;
mod downloads;
mod now_playing;
mod shell;
mod sleep;
mod tracks;
use tracks::Collection;
mod transport;

fn repaint_interval(
    hidden: bool,
    focused: bool,
    playback: &PlaybackInfo,
    fade_in: f64,
    fade_out: f64,
    speed: f64,
) -> std::time::Duration {
    use std::time::Duration;
    let mut interval = Duration::from_millis(if hidden {
        1000
    } else if !playback.is_playing {
        500
    } else if focused {
        100
    } else {
        250
    });
    if playback.is_playing {
        let until_fade_out = playback.duration_secs - fade_out - playback.position_secs;
        if (fade_in > 0.0 && playback.position_secs < fade_in)
            || (fade_out > 0.0 && playback.duration_secs > 0.0 && until_fade_out <= 0.0)
        {
            interval = interval.min(Duration::from_millis(40));
        } else if fade_out > 0.0 && playback.duration_secs > 0.0 {
            interval = interval.min(Duration::from_secs_f64(
                (until_fade_out / speed.clamp(0.5, 2.0)).max(0.001),
            ));
        }
    }
    interval
}

#[cfg(test)]
mod repaint_tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn clipped_cover_rows_do_not_start_downloads() {
        let ctx = egui::Context::default();
        let _loader = crate::cover_loader::CoverLoader::install(&ctx);
        let _ = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                ui.set_clip_rect(Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)));
                MetrolistApp::paint_square_cover(
                    ui,
                    egui::Image::new("https://test.invalid/offscreen"),
                    40.0,
                    Rounding::ZERO,
                );
            });
        });
        // The test has no Tokio runtime: starting a network task would panic.
    }

    #[test]
    fn static_transport_avoids_animation_rate_until_a_fade() {
        let mut info = PlaybackInfo {
            duration_secs: 180.,
            position_secs: 40.,
            ..Default::default()
        };
        let interval = |info: &PlaybackInfo| repaint_interval(false, true, info, 0., 1., 1.);
        assert_eq!(interval(&info), Duration::from_millis(500));
        info.is_playing = true;
        assert_eq!(interval(&info), Duration::from_millis(100));
        info.position_secs = 179.5;
        assert_eq!(interval(&info), Duration::from_millis(40));
    }

    #[test]
    fn hidden_windows_poll_slowly_except_during_audio_fades() {
        let mut info = PlaybackInfo {
            is_playing: true,
            position_secs: 30.0,
            duration_secs: 100.0,
            ..Default::default()
        };
        assert_eq!(
            repaint_interval(true, false, &info, 2.0, 2.0, 1.0),
            Duration::from_secs(1)
        );
        info.position_secs = 0.5;
        assert_eq!(
            repaint_interval(true, false, &info, 2.0, 2.0, 1.0),
            Duration::from_millis(40)
        );
        info.position_secs = 99.0;
        assert_eq!(
            repaint_interval(true, false, &info, 2.0, 2.0, 1.0),
            Duration::from_millis(40)
        );
        info.position_secs = 97.5;
        assert_eq!(
            repaint_interval(true, false, &info, 2.0, 2.0, 2.0),
            Duration::from_millis(250)
        );
        info.is_playing = false;
        assert_eq!(
            repaint_interval(true, false, &info, 2.0, 2.0, 1.0),
            Duration::from_secs(1)
        );
    }
}

struct PlaylistPicker {
    track: Track,
    auth_user: usize,
    choices: Vec<PlaylistChoice>,
    pending: Option<tokio::sync::oneshot::Receiver<PlaylistPickerResult>>,
    message: Option<(bool, String)>,
}

enum PlaylistPickerResult {
    Choices(Result<Vec<PlaylistChoice>, String>),
    Edited(
        usize,
        PlaylistPickerAction,
        Result<PlaylistMembership, String>,
    ),
}

#[derive(Clone, Copy)]
enum PlaylistPickerAction {
    Add,
    AddAgain,
    Remove,
}

#[derive(Clone, Copy)]
struct SliderClock {
    sample: f64,
    sampled_at: f64,
    displayed: f64,
    drawn_at: f64,
}

impl SliderClock {
    fn update(&mut self, position: f64, now: f64, speed: f64) -> f64 {
        if position != self.sample && (position - self.displayed).abs() > 0.7 {
            *self = Self {
                sample: position,
                sampled_at: now,
                displayed: position,
                drawn_at: now,
            };
        } else if position != self.sample {
            self.sample = position;
            self.sampled_at = now;
        }
        let elapsed = (now - self.sampled_at).clamp(0.0, 0.35);
        let step = (now - self.drawn_at).max(0.0) * speed;
        let target = self.sample + elapsed * speed;
        let predicted = self.displayed + step;
        let correction = (target - predicted).clamp(-step * 0.3, step * 0.3);
        let limit = self.sample + 0.35 * speed;
        self.displayed = (predicted + correction).min(limit).max(self.displayed);
        self.drawn_at = now;
        self.displayed
    }
}

#[cfg(test)]
mod slider_clock_tests {
    use super::SliderClock;

    #[test]
    fn interpolates_between_position_reports_and_stops_on_a_stale_report() {
        let mut clock = SliderClock {
            sample: 10.0,
            sampled_at: 0.0,
            displayed: 10.0,
            drawn_at: 0.0,
        };
        assert!((clock.update(10.0, 0.016, 1.0) - 10.016).abs() < 0.0001);
        let corrected = clock.update(10.01, 0.032, 1.0);
        assert!(corrected > 10.016 && corrected < 10.032);
        assert!((clock.update(10.01, 2.0, 1.0) - 10.36).abs() < 0.0001);
        assert_eq!(clock.update(3.0, 2.016, 1.0), 3.0);
    }
}

#[derive(Default)]
pub(crate) struct Recommendations {
    tracks: Vec<Track>,
    playlists: Vec<Playlist>,
    excluded_tracks: std::collections::HashSet<String>,
    own_playlists: std::collections::HashSet<String>,
    library_error: Option<String>,
    feed_error: Option<String>,
}

pub(crate) enum AppEvent {
    WaveSearchLoaded {
        request: u64,
        result: Result<Vec<Track>, String>,
    },
    WaveLoaded {
        request: u64,
        result: Result<Vec<Track>, String>,
        resume_after: Option<String>,
    },
    SearchResults(u64, Result<Vec<Track>, String>),
    PlaybackFallback(
        String,
        Result<(tempfile::TempDir, std::path::PathBuf), String>,
    ),
    RecommendationsLoaded(u64, Recommendations),
    RecommendationLibraryLoaded(
        u64,
        Result<
            (
                std::collections::HashSet<String>,
                std::collections::HashSet<String>,
            ),
            String,
        >,
    ),
    LikedMusicLoaded(Result<Vec<Track>, String>),
    PlaylistsLoaded(usize, u64, Result<Vec<Playlist>, String>),
    PlaylistTracksLoaded {
        playlist_id: String,
        request: u64,
        auth_user: usize,
        result: Result<Vec<Track>, String>,
    },
    LyricsLoaded {
        track_id: String,
        req_id: u64,
        lyrics: Option<Lyrics>,
        is_upgraded: bool,
    },
    LocalLyricsFileSelected(String, Result<Option<std::path::PathBuf>, String>),
    LocalAudioSelected(Result<Option<std::path::PathBuf>, String>),
    LocalAudioChecked(Option<Track>, Result<std::path::PathBuf, String>),
    PetSpriteSelected(Result<Option<std::path::PathBuf>, String>),
    GoogleConnected(u64, Result<crate::google_oauth::Login, String>),
    GoogleSaved(String, bool),
    AccountsDiscovered(u64, Result<Vec<AccountProfile>, String>),
    YouTubeSessionChecked(u64, Result<(String, Vec<AccountProfile>), String>),
    UpdateCheckResult(Result<Option<crate::updater::UpdateInfo>, String>),
    UpdateApplied(Result<String, String>),
}

pub struct MetrolistApp {
    #[cfg(target_os = "linux")]
    tray: crate::tray::Tray,
    #[cfg(target_os = "linux")]
    window_hiding_supported: bool,
    window_hidden: bool,
    cover_loader: Arc<crate::cover_loader::CoverLoader>,
    pub(crate) pet: crate::pet::Pet,
    pub(crate) wave_request: u64,
    pub(crate) wave_search_request: u64,
    pub(crate) wave_search_query: String,
    pub(crate) wave_search_busy: bool,
    pub(crate) wave_search_results: Vec<Track>,
    pub(crate) wave_search_message: String,
    pub(crate) wave_busy: bool,
    pub(crate) wave_message: String,
    pub(crate) innertube: Arc<InnertubeClient>,
    pub(crate) lyrics_client: Arc<LyricsClient>,
    pub(crate) player: AudioPlayer,
    pub(crate) discord: DiscordRpc,
    #[cfg(any(windows, target_os = "linux"))]
    media_controls: crate::media_controls::MediaControls,
    pub(crate) downloader: Downloader,
    pub(crate) library: Library,
    pub(crate) settings: AppSettings,

    pub(crate) theme: crate::theme::Theme,
    pub(crate) appearance_draft: Option<crate::ui_appearance::Draft>,
    // UI State
    pub(crate) active_tab: ActiveTab,
    pub(crate) previous_tab: ActiveTab,
    pub(crate) repeat_mode: usize,
    pub(crate) shuffle_state: bool,
    pub(crate) welcome_step: Option<usize>,
    pub(crate) settings_menu_tab: usize,
    pub(crate) show_lyrics_in_player: bool,
    pub(crate) search_query: String,
    pub(crate) search_results: Vec<Track>,
    pub(crate) is_searching: bool,
    search_request: u64,
    searched_for: String,
    search_error: Option<String>,
    download_filter: Collection,
    recommendations: Option<Recommendations>,
    recommendation_request: u64,
    accounts_request: u64,
    playlist_list_request: u64,
    is_loading_recommendations: bool,
    pub(crate) status_message: Option<String>,
    pub(crate) download_status: Option<String>,
    download_events: mpsc::Receiver<DownloadEvent>,
    downloads: Vec<(Track, DownloadState)>,
    download_controls: std::collections::HashMap<String, DownloadControl>,
    download_log_open: bool,
    editions: crate::editions::Picker,
    using_alternate: bool,
    playback_retries: u8,
    playback_temp: Option<tempfile::TempDir>,
    playback_needs_restart: bool,
    pending_resume: Option<(f64, bool)>,
    playback_loaded: bool,
    sync_writer: crate::sync::SyncWriter,
    pub(crate) pending_sync_save: Option<mpsc::Receiver<Result<(), String>>>,
    playback_start_deadline: Option<std::time::Instant>,
    prefetch_plan: Option<(Vec<String>, std::time::Instant)>,

    // Updater State
    pub(crate) update_info: Option<crate::updater::UpdateInfo>,
    pub(crate) is_checking_update: bool,
    pub(crate) install_after_check: bool,
    pub(crate) is_applying_update: bool,
    pub(crate) update_status: Option<String>,
    pub(crate) show_update_confirm: bool,

    // Playlists state
    pub(crate) playlists: Vec<Playlist>,
    pub(crate) selected_playlist: Option<Playlist>,
    pub(crate) playlist_tracks: Vec<Track>,
    pub(crate) is_loading_playlists: bool,
    pub(crate) is_loading_playlist_tracks: bool,
    playlist_picker: Option<PlaylistPicker>,
    playlist_tracks_request: u64,
    playlists_account: Option<usize>,
    pub(crate) oauth: Option<Arc<crate::google_oauth::Session>>,
    pub(crate) google_pending: Option<tokio::task::AbortHandle>,
    pub(crate) youtube_cookie_draft: String,
    pub(crate) youtube_login_error: Option<String>,

    // Queue & Playback
    pub(crate) queue: Vec<Track>,
    pub(crate) current_index: Option<usize>,
    pub(crate) lyrics: Option<Lyrics>,
    pub(crate) lyrics_req_id: u64,
    pub(crate) is_local_lyrics: bool,
    pub(crate) lyrics_loading: bool,

    // Channels
    pub(crate) event_tx: mpsc::Sender<AppEvent>,
    pub(crate) event_rx: mpsc::Receiver<AppEvent>,
    pub(crate) sync_status_message: Option<String>,
    pub(crate) last_auto_sync: std::time::Instant,
    pub(crate) volume_popup_open: bool,
    sleep_timer: sleep::SleepTimer,
    pub(crate) pre_mute_volume: f64,
}

impl MetrolistApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Result<Self, String> {
        egui_extras::install_image_loaders(&cc.egui_ctx);
        let cover_loader = crate::cover_loader::CoverLoader::install(&cc.egui_ctx);

        let (event_tx, event_rx) = mpsc::channel();
        let (downloader, download_events) = Downloader::new(cc.egui_ctx.clone());

        let innertube = Arc::new(InnertubeClient::new());
        let lyrics_client = Arc::new(LyricsClient::new());
        let settings = AppSettings::load();
        crate::i18n::set_language(&settings.ui_language);
        let player = AudioPlayer::with_volume(settings.volume)?;
        player.set_repaint_context(&cc.egui_ctx);
        player.set_speed(settings.playback_speed, settings.preserve_pitch);
        let discord = DiscordRpc::new();
        let library = Library::load();

        let default_tab = match settings.default_nav_tab {
            2 if settings.show_nav_liked => ActiveTab::Liked,
            3 if settings.show_nav_search => ActiveTab::Search,
            0 if settings.show_nav_search => ActiveTab::Search,
            0 | 1 if settings.show_nav_playlists => ActiveTab::Playlists,
            _ if settings.show_nav_search => ActiveTab::Search,
            _ if settings.show_nav_playlists => ActiveTab::Playlists,
            _ if settings.show_nav_liked => ActiveTab::Liked,
            _ => ActiveTab::Settings,
        };

        let welcome_step = (!settings.welcome_tour_seen).then_some(0);
        let mut app = Self {
            #[cfg(target_os = "linux")]
            tray: crate::tray::Tray::new(&cc.egui_ctx),
            #[cfg(target_os = "linux")]
            window_hiding_supported: crate::tray::supports_window_hiding(
                cc.window_handle().ok().map(|handle| handle.as_raw()),
            ),
            window_hidden: false,
            cover_loader,
            pet: Default::default(),
            wave_request: 0,
            wave_search_request: 0,
            wave_search_query: String::new(),
            wave_search_busy: false,
            wave_search_results: Vec::new(),
            wave_search_message: String::new(),
            wave_busy: false,
            wave_message: String::new(),
            innertube,
            lyrics_client,
            player,
            discord,
            #[cfg(any(windows, target_os = "linux"))]
            media_controls: crate::media_controls::MediaControls::new(&cc.egui_ctx),
            downloader,
            library,
            theme: crate::theme::Theme::new(settings.appearance, cc.egui_ctx.system_theme(), None),
            appearance_draft: None,
            settings,
            active_tab: default_tab,
            previous_tab: default_tab,
            repeat_mode: 0,
            shuffle_state: false,
            settings_menu_tab: 3,
            welcome_step,
            show_lyrics_in_player: false,
            search_query: String::new(),
            search_results: Vec::new(),
            is_searching: false,
            search_request: 0,
            searched_for: String::new(),
            search_error: None,
            download_filter: Collection::Downloads,
            recommendations: None,
            recommendation_request: 0,
            accounts_request: 0,
            playlist_list_request: 0,
            is_loading_recommendations: false,
            status_message: None,
            download_status: None,
            download_events,
            downloads: Vec::new(),
            download_controls: Default::default(),
            download_log_open: false,
            editions: crate::editions::Picker::new(cc.egui_ctx.clone()),
            using_alternate: false,
            playback_retries: 0,
            playback_temp: None,
            playback_needs_restart: false,
            pending_resume: None,
            playback_loaded: false,
            sync_writer: crate::sync::SyncWriter::new(),
            pending_sync_save: None,
            playback_start_deadline: None,
            prefetch_plan: None,
            update_info: None,
            is_checking_update: true,
            install_after_check: false,
            is_applying_update: false,
            update_status: None,
            show_update_confirm: false,
            playlists: Vec::new(),
            selected_playlist: None,
            playlist_tracks: Vec::new(),
            is_loading_playlists: false,
            is_loading_playlist_tracks: false,
            playlist_picker: None,
            playlist_tracks_request: 0,
            playlists_account: None,
            oauth: None,
            google_pending: None,
            youtube_cookie_draft: String::new(),
            youtube_login_error: None,
            queue: Vec::new(),
            current_index: None,
            lyrics: None,
            lyrics_req_id: 0,
            is_local_lyrics: false,
            lyrics_loading: false,
            event_tx,
            event_rx,
            sync_status_message: None,
            last_auto_sync: std::time::Instant::now(),
            volume_popup_open: false,
            sleep_timer: sleep::SleepTimer::default(),
            pre_mute_volume: 75.0,
        };

        app.theme.install(&cc.egui_ctx);
        app.player.set_volume(app.settings.volume);

        if let Some(state) =
            crate::sync::SyncManager::load_state(&app.settings.google_drive_sync_folder)
        {
            app.restore_session(state, false);
        }

        // Check for updates in background on startup
        let tx_up = app.event_tx.clone();
        tokio::spawn(async move {
            let res = crate::updater::Updater::check_for_update().await;
            let _ = tx_up.send(AppEvent::UpdateCheckResult(res));
        });

        if app.settings.google_oauth.is_some() {
            app.start_google_login(LoginMode::Restore, &cc.egui_ctx);
        } else if !app.settings.google_cookie.is_empty() {
            app.refresh_youtube_accounts();
        }

        for track in app.library.pending_downloads.clone() {
            if let Some(path) = app.find_local_track_file(&track) {
                app.library
                    .pending_downloads
                    .retain(|pending| pending.id != track.id);
                if let Err(error) = app.library.link_audio(&track, path) {
                    app.download_status = Some(error);
                }
            } else {
                app.start_queued_download(track);
            }
        }

        Ok(app)
    }

    pub(crate) fn accent_color(&self) -> Color32 {
        self.theme.primary
    }

    fn refresh_theme(&mut self, ctx: &egui::Context) {
        use crate::theme::{self, Theme};
        let appearance = self
            .appearance_draft
            .as_ref()
            .map_or(self.settings.appearance, |draft| draft.value);
        let seed = if appearance.cover_accent {
            self.current_track()
                .and_then(|track| self.track_cover(ctx, track))
                .and_then(|cover| theme::artwork_seed(ctx, cover.uri()?))
        } else {
            None
        };
        let system = ctx.system_theme();
        if self.theme.needs_update(appearance, system, seed) {
            self.theme = Theme::new(appearance, system, seed);
            self.theme.install(ctx);
            ctx.request_repaint();
        }
    }

    pub(crate) fn current_track(&self) -> Option<&Track> {
        self.current_index.and_then(|idx| self.queue.get(idx))
    }

    fn paint_square_cover(
        ui: &mut egui::Ui,
        cover: egui::Image<'_>,
        side: f32,
        rounding: Rounding,
    ) -> egui::Response {
        let size = Vec2::splat(side);
        let (rect, response) = ui.allocate_exact_size(size, egui::Sense::hover());
        if !ui.is_rect_visible(rect) {
            return response;
        }
        let mut cover = cover.rounding(rounding);
        if let Some(source) = cover
            .load_for_size(ui.ctx(), size)
            .ok()
            .and_then(|t| t.size())
        {
            if source.x > 0.0 && source.y > 0.0 {
                let short_side = source.x.min(source.y);
                cover = cover.uv(Rect::from_center_size(
                    Pos2::new(0.5, 0.5),
                    Vec2::new(short_side / source.x, short_side / source.y),
                ));
            }
            cover.paint_at(ui, rect);
        } else {
            Self::fallback_cover(ui, rect, rounding);
        }
        response
    }

    fn paint_cover_ambient(
        &self,
        ctx: &egui::Context,
        cover: &egui::Image<'_>,
        playing: bool,
        artwork: Rect,
    ) -> Option<(egui::TextureHandle, Rect, Color32)> {
        const ZONES: usize = 5;
        let uri = cover.uri()?;
        let key = egui::Id::new(("ambient_palette", uri));
        let palette = ctx.data(|data| data.get_temp::<[Color32; ZONES * ZONES]>(key));
        let colors = if let Some(palette) = palette {
            palette
        } else {
            let Ok(egui::load::ImagePoll::Ready { image }) =
                ctx.try_load_image(uri, egui::load::SizeHint::default())
            else {
                return None;
            };
            let [w, h] = image.size;
            if w == 0 || h == 0 {
                return None;
            }
            let side = w.min(h);
            let colors = std::array::from_fn(|region| {
                let mut rgb = [0.0; 3];
                let mut total = 0.0;
                for y in 0..10 {
                    for x in 0..10 {
                        let px = (w - side) / 2 + (region % ZONES * 10 + x) * side / (ZONES * 10);
                        let py = (h - side) / 2 + (region / ZONES * 10 + y) * side / (ZONES * 10);
                        let [r, g, b, a] = image.pixels[py * w + px].to_srgba_unmultiplied();
                        let weight =
                            (24.0 + f32::from(r.max(g).max(b) - r.min(g).min(b))) * f32::from(a);
                        for (sum, channel) in rgb.iter_mut().zip([r, g, b]) {
                            *sum += f32::from(channel) * weight;
                        }
                        total += weight;
                    }
                }
                let [r, g, b] = rgb.map(|channel| (channel / total.max(1.0)) as u8);
                Color32::from_rgb(r, g, b)
            });
            ctx.data_mut(|data| data.insert_temp(key, colors));
            colors
        };
        let strength = f32::from(self.settings.ambient_pulse_strength.min(100)) / 100.0;
        let pulse = if playing && strength > 0.0 && !self.theme.appearance.reduce_motion {
            self.request_motion_frame(ctx);
            self.player.poll_audio_pulse() * strength
        } else {
            0.0
        };
        let blur = f32::from(self.settings.ambient_blur.min(100)) / 100.0;
        let radius = (artwork.width() * (0.12 + blur * 0.36)).clamp(12.0, 210.0);
        let density = self.settings.ambient_density.min(100);
        let ratio = artwork.width() / radius;
        let fit = (ratio * 128.0).round() as u32;
        let shape_key = egui::Id::new((uri, density, fit));
        let cache = egui::Id::new("ambient_cover_texture");
        let cached = ctx.data(|data| data.get_temp::<(egui::Id, egui::TextureHandle)>(cache));
        let texture = if let Some((_, texture)) = cached.filter(|(id, _)| *id == shape_key) {
            texture
        } else {
            let grid = 33 + usize::from(density) * 64 / 100;
            let colors = colors.map(|color| [color.r(), color.g(), color.b()].map(f32::from));
            let axis = (0..grid)
                .map(|index| {
                    let position = index as f32 / (grid - 1) as f32 * (ratio + 8.8) - 4.4;
                    std::array::from_fn::<_, ZONES, _>(|region| {
                        let d = position - ratio * (region as f32 + 0.5) / ZONES as f32;
                        ((-0.5 * d * d).exp(), (-0.5 * (d / 1.65).powi(2)).exp())
                    })
                })
                .collect::<Vec<_>>();
            let mut image = egui::ColorImage::new([grid, grid], Color32::TRANSPARENT);
            for (y, vertical) in axis.iter().enumerate().take(grid - 1).skip(1) {
                for (x, horizontal) in axis.iter().enumerate().take(grid - 1).skip(1) {
                    let mut rgb = [0.0; 3];
                    let mut energy = 0.0;
                    for (i, color) in colors.iter().enumerate() {
                        let (core_x, tail_x) = horizontal[i % ZONES];
                        let (core_y, tail_y) = vertical[i / ZONES];
                        let weight = 0.84 * core_x * core_y + 0.16 * tail_x * tail_y;
                        for (sum, channel) in rgb.iter_mut().zip(color) {
                            *sum += channel * weight;
                        }
                        energy += weight;
                    }
                    let [r, g, b] = rgb.map(|sum| (sum / energy.max(f32::EPSILON)) as u8);
                    let alpha = ((1.0 - (-energy * 0.21).exp()) * 255.0) as u8;
                    image.pixels[y * grid + x] = Color32::from_rgba_unmultiplied(r, g, b, alpha);
                }
            }
            let texture = ctx.load_texture("ambient_cover", image, egui::TextureOptions::LINEAR);
            ctx.data_mut(|data| data.insert_temp(cache, (shape_key, texture.clone())));
            texture
        };
        let tint = Color32::WHITE.gamma_multiply((115.0 + 150.0 * pulse) / 255.0);
        Some((
            texture,
            artwork.expand(radius * 4.4 * (1.0 + pulse * 0.25)),
            tint,
        ))
    }

    fn track_fade_gain(&self, position: f64, duration: f64) -> f64 {
        let ramp = |time: f64, seconds: f64| {
            if seconds > 0.0 {
                (time / seconds).clamp(0.0, 1.0)
            } else {
                1.0
            }
        };
        let fade_in = ramp(position, self.settings.fade_in_seconds);
        let fade_out = if duration > 0.0 {
            ramp(duration - position, self.settings.fade_out_seconds)
        } else {
            1.0
        };
        fade_in.min(fade_out)
    }

    pub(crate) fn set_current_lyrics(&mut self, track_id: Option<&str>, lyrics: Option<Lyrics>) {
        #[cfg(any(windows, target_os = "linux"))]
        self.media_controls.set_lyrics(track_id, lyrics.as_ref());
        #[cfg(not(any(windows, target_os = "linux")))]
        let _ = track_id;
        self.lyrics_loading = false;
        self.lyrics = lyrics;
    }

    fn load_track_lyrics(&mut self, track: &Track) {
        let attached = self.library.local_lyrics.get(&track.id).cloned();
        let adjacent = self
            .library
            .local_audio
            .get(&track.id)
            .into_iter()
            .flat_map(|audio| ["lrc", "ttml", "qrc", "txt"].map(|ext| audio.with_extension(ext)))
            .collect::<Vec<_>>();
        for path in attached.into_iter().chain(adjacent) {
            if let Some(lyrics) = crate::lyrics::LocalFileAdapter::load_file(&path) {
                self.lyrics_req_id = self.lyrics_req_id.wrapping_add(1);
                self.set_current_lyrics(Some(&track.id), Some(lyrics));
                self.is_local_lyrics = true;
                return;
            }
        }
        if track.id.starts_with("local:") {
            self.lyrics_req_id = self.lyrics_req_id.wrapping_add(1);
            self.set_current_lyrics(None, None);
            self.is_local_lyrics = false;
            return;
        }
        // 1. Проверяем наличие локального файла .lrc или .ttml в папке загрузок
        let mut lyrics_loaded = false;
        let dir = std::path::PathBuf::from(&self.settings.download_dir);
        let full_title = format!("{} - {}", track.artist, track.title);
        let names = [
            Downloader::track_basename(track),
            Downloader::download_basename(&full_title),
            Downloader::sanitize_filename(&full_title),
            Downloader::sanitize_filename(&track.title),
        ];

        for name in names {
            for ext in &["lrc", "ttml"] {
                let p = dir.join(format!("{}.{}", name, ext));
                if p.exists() {
                    if let Some(loaded) = crate::lyrics::LocalFileAdapter::load_file(&p) {
                        self.lyrics_req_id = self.lyrics_req_id.wrapping_add(1);
                        self.set_current_lyrics(Some(&track.id), Some(loaded));
                        self.is_local_lyrics = true;
                        lyrics_loaded = true;
                        break;
                    }
                }
            }
            if lyrics_loaded {
                break;
            }
        }

        // 2. Если локальный файл не найден, запускаем многоисточниковый поиск
        if !lyrics_loaded {
            self.is_local_lyrics = false;
            self.start_lyrics_search_for_track(track, false);
        }
    }

    pub(crate) fn restore_session(
        &mut self,
        state: crate::sync::CrossDeviceSyncState,
        follow_remote: bool,
    ) {
        let position = if follow_remote {
            state.effective_position_secs()
        } else {
            state.position_secs
        };
        let paused = !follow_remote || !state.is_playing;
        self.repeat_mode = state.repeat_index();
        self.shuffle_state = state.shuffle_enabled;
        if follow_remote {
            self.settings.playback_speed = state.playback_speed.clamp(0.5, 2.0);
            self.player
                .set_speed(self.settings.playback_speed, self.settings.preserve_pitch);
        }
        self.queue = state.queue.iter().map(|entry| entry.to_track()).collect();
        if self.queue.is_empty() && !state.track_id.is_empty() {
            self.queue.push(state.to_track());
        }
        if self.queue.is_empty() {
            self.clear_queue(true);
            return;
        }

        let saved_index = state.queue_index.min(self.queue.len() - 1);
        self.current_index = Some(if self.queue[saved_index].id == state.track_id {
            saved_index
        } else {
            self.queue
                .iter()
                .position(|track| track.id == state.track_id)
                .unwrap_or(saved_index)
        });
        let track = self
            .current_track()
            .expect("restored queue is nonempty")
            .clone();
        self.playback_retries = 0;
        self.playback_needs_restart = false;
        self.playback_start_deadline = None;
        self.prefetch_plan = None;
        self.pending_resume = Some((position.max(0.0), paused));
        self.load_track_lyrics(&track);
        if !self.start_track_audio(&track) {
            self.player.stop();
            self.playback_needs_restart = true;
        }
    }

    pub(crate) fn play_track(&mut self, track: Track) {
        self.playback_retries = 0;
        self.playback_temp = None;
        self.pending_resume = None;
        self.playback_needs_restart = false;
        self.playback_start_deadline = None;
        self.prefetch_plan = None;

        // Update library history
        self.library.add_history(track.clone());

        self.load_track_lyrics(&track);

        let started = self.start_track_audio(&track);
        if self
            .current_track()
            .is_none_or(|current| current.id != track.id)
        {
            if let Some(pos) = self.queue.iter().position(|t| t.id == track.id) {
                self.current_index = Some(pos);
            } else {
                self.queue.push(track);
                self.current_index = Some(self.queue.len() - 1);
            }
        }
        if !started {
            self.player.stop();
            self.playback_start_deadline = Some(std::time::Instant::now());
        }
        self.last_auto_sync = std::time::Instant::now();
    }

    fn start_track_audio(&mut self, track: &Track) -> bool {
        self.editions.cancel();
        self.using_alternate = false;
        self.playback_loaded = false;
        let local = if self.playback_retries > 0 && !track.id.starts_with("local:") {
            None
        } else {
            self.find_local_track_file(track)
        };
        let target = if let Some(path) = local {
            path.to_string_lossy().into_owned()
        } else if track.id.starts_with("local:") {
            self.status_message = Some(
                crate::i18n::text("Локальный аудиофайл недоступен. Перепривяжите его в загрузках.")
                    .into(),
            );
            return false;
        } else if self.playback_retries == 0 && self.settings.prefer_explicit {
            let Some(id) = self.editions.start(
                track,
                &self.settings,
                self.accounts_request,
                self.innertube.clone(),
            ) else {
                self.player.stop();
                self.playback_start_deadline = None;
                return true;
            };
            self.using_alternate = id != track.id;
            format!("https://www.youtube.com/watch?v={id}")
        } else {
            format!("https://www.youtube.com/watch?v={}", track.id)
        };
        self.load_audio_target(&target);
        true
    }

    fn load_audio_target(&mut self, target: &str) {
        let position = self.pending_resume.map_or(0.0, |(position, _)| position);
        self.player.load_url(
            target,
            self.track_fade_gain(position, 0.0),
            self.pending_resume.is_some(),
        );

        self.playback_start_deadline =
            Some(std::time::Instant::now() + std::time::Duration::from_secs(45));
    }

    fn recover_playback(&mut self, error: &str) {
        let Some(track) = self.current_track().cloned() else {
            self.playback_start_deadline = None;
            return;
        };
        self.editions.forget(&track.id);
        let missing_local =
            track.id.starts_with("local:") && self.find_local_track_file(&track).is_none();
        if !missing_local && self.playback_retries < 2 {
            self.playback_retries += 1;
            if self.playback_retries == 2 && !track.id.starts_with("local:") {
                self.playback_start_deadline = None;
                self.status_message =
                    Some(crate::i18n::text("Получаем аудио для повторного запуска…").into());
                let tx = self.event_tx.clone();
                let id = track.id.clone();
                let fallback_track = track.clone();
                let cookie = self.settings.youtube_cookie().to_owned();
                tokio::task::spawn_blocking(move || {
                    let result = playback_fallback_file(&fallback_track, &cookie);
                    let _ = tx.send(AppEvent::PlaybackFallback(id, result));
                });
                return;
            }

            // A prefetched CDN URL can expire or return an HTML error page.
            // Let mpv resolve the original watch URL again on retry.
            self.player.discard_prepared_stream();
            self.status_message = Some(crate::localized_format!(
                "Не удалось запустить «{}» ({error}). Повтор {}/2.",
                "Could not play “{}” ({error}). Retry {}/2.",
                track.title,
                self.playback_retries
            ));
            if !self.start_track_audio(&track) {
                self.playback_start_deadline =
                    Some(std::time::Instant::now() + std::time::Duration::from_secs(1));
            }
            return;
        }

        self.playback_start_deadline = None;
        self.playback_needs_restart = true;
        self.pending_resume = None;
        self.playback_loaded = false;
        self.player.stop();
        let error = if missing_local {
            crate::i18n::text("Локальный аудиофайл недоступен. Перепривяжите его в загрузках.")
        } else {
            error
        };
        self.status_message = Some(crate::localized_format!(
            "Пропущен трек «{}»: {error}",
            "Skipped “{}”: {error}",
            track.title
        ));
        if self.current_index.is_some_and(|i| i + 1 < self.queue.len()) {
            self.play_next();
        } else if self.settings.wave_auto {
            self.request_wave(true);
        }
    }

    fn shuffle_slice(slice: &mut [Track]) {
        if slice.len() <= 1 {
            return;
        }
        let mut seed = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos() as u64;
        for i in (1..slice.len()).rev() {
            seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            let j = (seed >> 32) as usize % (i + 1);
            slice.swap(i, j);
        }
    }

    fn shuffle_queue(&mut self) {
        if self.queue.len() <= 1 {
            return;
        }

        if let Some(curr_idx) = self.current_index {
            if curr_idx < self.queue.len() {
                // Сохраняем текущий играющий трек, чтобы обложка, звук и позиция не сбивались
                let current_track = self.queue.remove(curr_idx);
                // Перемешиваем остальные треки в очереди
                Self::shuffle_slice(&mut self.queue);
                // Возвращаем текущий трек на первое место (индекс 0)
                self.queue.insert(0, current_track);
                self.current_index = Some(0);
                return;
            }
        }

        Self::shuffle_slice(&mut self.queue);
    }

    fn next_track_index(&self) -> Option<usize> {
        if self.queue.is_empty() {
            return None;
        }
        match self.current_index {
            Some(i) if i + 1 < self.queue.len() => Some(i + 1),
            Some(_) if self.repeat_mode != 1 => None,
            _ => Some(0),
        }
    }

    fn play_next(&mut self) {
        let Some(next_idx) = self.next_track_index() else {
            return;
        };
        self.current_index = Some(next_idx);
        let track = self.queue[next_idx].clone();
        self.play_track(track);
    }

    fn play_prev(&mut self) {
        if self.queue.is_empty() {
            return;
        }
        let prev_idx = match self.current_index {
            Some(i) => {
                if i > 0 {
                    i - 1
                } else if self.repeat_mode == 1 {
                    self.queue.len() - 1
                } else {
                    0
                }
            }
            None => 0,
        };
        self.current_index = Some(prev_idx);
        let track = self.queue[prev_idx].clone();
        self.play_track(track);
    }

    fn download_playlist(&mut self, tracks: Vec<Track>) {
        if tracks.is_empty() {
            self.download_status =
                Some(crate::i18n::text("В плейлисте нет треков для скачивания").to_string());
            return;
        }
        let total = tracks.len();
        self.download_status = Some(crate::localized_format!(
            "Добавлено в очередь скачивания: {} треков",
            "Added {} tracks to the download queue",
            total
        ));
        for track in tracks {
            self.download_track(track);
        }
    }

    fn execute_search(&mut self) {
        let q = self.search_query.trim().to_string();
        if q.is_empty() {
            return;
        }
        self.is_searching = true;
        self.search_request = self.search_request.wrapping_add(1);
        let request = self.search_request;
        self.searched_for.clone_from(&q);
        self.search_error = None;
        let client = Arc::clone(&self.innertube);
        let country = self.settings.content_country.clone();
        let cookie = self.settings.youtube_cookie().to_owned();
        let auth_user = self.settings.auth_user_index;
        let tx = self.event_tx.clone();

        let originals = self.settings.prefer_originals;
        tokio::spawn(async move {
            let res = client
                .search(&q, &country, &cookie, auth_user, originals)
                .await;
            let _ = tx.send(AppEvent::SearchResults(request, res));
        });
    }

    fn load_recommendations(&mut self, ctx: &egui::Context) {
        self.is_loading_recommendations = true;
        self.recommendation_request = self.recommendation_request.wrapping_add(1);
        let request = self.recommendation_request;
        let client = Arc::clone(&self.innertube);
        let seed = self
            .library
            .history
            .iter()
            .find(|track| !track.id.starts_with("local:"))
            .map(|track| track.id.clone());
        let country = self.settings.content_country.clone();
        let language = self.settings.ui_language.clone();
        let cookie = self.settings.youtube_cookie().to_owned();
        let auth_user = self.settings.auth_user_index;
        let tx = self.event_tx.clone();
        let ctx = ctx.clone();

        tokio::spawn(async move {
            let home = client.fetch_home(&country, &language);
            let radio = async {
                if let Some(id) = seed.as_deref() {
                    client.fetch_radio(id, &country).await.unwrap_or_default()
                } else {
                    Vec::new()
                }
            };
            let library_client = Arc::clone(&client);
            let library = async move {
                if cookie.is_empty() {
                    return Ok(Default::default());
                }
                tokio::time::timeout(
                    std::time::Duration::from_secs(55),
                    library_client.recommendation_library(cookie, auth_user),
                )
                .await
                .map_err(|_| {
                    crate::i18n::text("Проверка плейлистов заняла слишком много времени.")
                        .to_owned()
                })?
            };
            let library_tx = tx.clone();
            let library_ctx = ctx.clone();
            tokio::spawn(async move {
                let result = library.await;
                let _ = library_tx.send(AppEvent::RecommendationLibraryLoaded(request, result));
                library_ctx.request_repaint();
            });
            let (home, radio) = tokio::join!(home, radio);
            let mut result = Recommendations::default();
            let mut seen = std::collections::HashSet::new();
            let (home_tracks, mut playlists) = match home {
                Ok(contents) => contents,
                Err(error) => {
                    result.feed_error = Some(error);
                    (Vec::new(), Vec::new())
                }
            };
            result.tracks = radio
                .into_iter()
                .chain(home_tracks)
                .filter(|track| {
                    seed.as_deref() != Some(track.id.as_str()) && seen.insert(track.id.clone())
                })
                .collect();
            playlists.truncate(12);
            result.playlists = playlists;
            let _ = tx.send(AppEvent::RecommendationsLoaded(request, result));
            ctx.request_repaint();
        });
    }

    pub(crate) fn invalidate_recommendations(&mut self) {
        self.recommendation_request = self.recommendation_request.wrapping_add(1);
        self.recommendations = None;
        self.is_loading_recommendations = false;
    }

    pub(crate) fn start_google_login(&mut self, mode: LoginMode, ctx: &egui::Context) {
        self.login_with_profile(mode, self.settings.google_oauth.clone(), ctx);
    }

    pub(crate) fn login_with_profile(
        &mut self,
        mode: LoginMode,
        saved: Option<crate::google_oauth::Profile>,
        ctx: &egui::Context,
    ) {
        if self.google_pending.is_some() {
            return;
        }
        self.accounts_request = self.accounts_request.wrapping_add(1);
        let request = self.accounts_request;
        let tx = self.event_tx.clone();
        let ctx = ctx.clone();
        self.youtube_login_error = None;
        let task = tokio::spawn(async move {
            let result = match saved {
                Some(profile) if matches!(mode, LoginMode::Restore) => {
                    crate::google_oauth::restore(profile).await
                }
                previous => crate::google_oauth::authorize(mode, previous.map(|p| p.slot)).await,
            };
            let _ = tx.send(AppEvent::GoogleConnected(request, result));
            ctx.request_repaint();
        });
        self.google_pending = Some(task.abort_handle());
    }

    pub(crate) fn cancel_google_login(&mut self) {
        if let Some(task) = self.google_pending.take() {
            task.abort();
            self.accounts_request = self.accounts_request.wrapping_add(1);
        }
    }

    pub(crate) fn disconnect_google(&mut self) {
        self.reset_youtube_library();
        self.oauth = None;
        self.youtube_login_error = None;
        if let Some(profile) = self.settings.google_oauth.take() {
            if !profile.slot.is_empty() {
                crate::google_oauth::forget(profile.slot);
            }
        }
        self.settings.save();
        self.status_message = Some(crate::localized_format!(
            "Вход через Google отключён.",
            "Google disconnected."
        ));
        if !self.settings.google_cookie.is_empty() {
            self.refresh_youtube_accounts();
        }
    }

    pub(crate) fn refresh_youtube_accounts(&mut self) {
        self.accounts_request = self.accounts_request.wrapping_add(1);
        let request = self.accounts_request;
        let client = Arc::clone(&self.innertube);
        let cookie = self.settings.youtube_cookie().to_owned();
        let selected = self.settings.auth_user_index;
        let tx = self.event_tx.clone();
        tokio::spawn(async move {
            let accounts = client.discover_accounts(&cookie, selected).await;
            let _ = tx.send(AppEvent::AccountsDiscovered(request, accounts));
        });
    }

    pub(crate) fn connect_youtube(
        &mut self,
        account_hint: Option<usize>,
        read_sessions: impl FnOnce() -> Result<Vec<String>, String> + Send + 'static,
    ) {
        self.accounts_request = self.accounts_request.wrapping_add(1);
        let request = self.accounts_request;
        let selected = account_hint.unwrap_or(self.settings.auth_user_index);
        let client = Arc::clone(&self.innertube);
        let tx = self.event_tx.clone();
        self.youtube_login_error = None;
        self.status_message = Some(crate::i18n::text("Проверяем вход в YouTube Music…").into());
        tokio::spawn(async move {
            let result = async {
                let sessions = tokio::task::spawn_blocking(read_sessions)
                    .await
                    .map_err(|_| crate::i18n::text("Не удалось прочитать сессию."))??;
                let mut first_error = None;
                for cookie in sessions {
                    match client.discover_accounts(&cookie, selected).await {
                        Ok(mut accounts) => {
                            if let Some(index) = accounts
                                .iter()
                                .position(|account| account.auth_user == selected)
                            {
                                accounts.swap(0, index);
                            }
                            return Ok((cookie, accounts));
                        }
                        Err(error) => {
                            first_error.get_or_insert(error);
                        }
                    }
                }
                Err(first_error.unwrap_or_else(|| {
                    crate::i18n::text("Сессия YouTube Music не найдена.").into()
                }))
            };
            let result = tokio::time::timeout(std::time::Duration::from_secs(45), result)
                .await
                .unwrap_or_else(|_| {
                    Err(
                        crate::i18n::text("YouTube Music не ответил вовремя. Повтори подключение.")
                            .into(),
                    )
                });
            let _ = tx.send(AppEvent::YouTubeSessionChecked(request, result));
        });
    }

    fn apply_youtube_accounts(&mut self, accounts: Vec<AccountProfile>) {
        let active = accounts
            .iter()
            .find(|account| account.auth_user == self.settings.auth_user_index)
            .or_else(|| accounts.first());
        if let Some(account) = active {
            self.settings.auth_user_index = account.auth_user;
            self.settings.account_name = Some(account.name.clone());
        }
        self.settings.available_accounts = accounts;
        self.settings.save();
        self.sync_playlists();
    }

    pub(crate) fn reset_youtube_library(&mut self) {
        self.cancel_google_login();
        self.playlist_picker = None;
        self.wave_request = self.wave_request.wrapping_add(1);
        self.wave_busy = false;
        self.accounts_request = self.accounts_request.wrapping_add(1);
        self.playlist_list_request = self.playlist_list_request.wrapping_add(1);
        self.playlist_tracks_request = self.playlist_tracks_request.wrapping_add(1);
        self.playlists.clear();
        self.playlists_account = None;
        self.selected_playlist = None;
        self.playlist_tracks.clear();
        self.is_loading_playlists = false;
        self.is_loading_playlist_tracks = false;
        self.invalidate_recommendations();
    }

    pub(crate) fn sync_playlists(&mut self) {
        if self.oauth.is_none() && self.settings.youtube_cookie().is_empty() {
            self.status_message = Some(
                crate::i18n::text("Войдите в аккаунт для синхронизации плейлистов").to_string(),
            );
            return;
        }
        let auth_user = self.settings.auth_user_index;
        if self.playlists_account != Some(auth_user) {
            self.playlists.clear();
            self.selected_playlist = None;
            self.playlist_tracks.clear();
            self.is_loading_playlist_tracks = false;
        }
        self.invalidate_recommendations();
        self.playlist_list_request = self.playlist_list_request.wrapping_add(1);
        let request = self.playlist_list_request;
        self.is_loading_playlists = true;
        self.status_message =
            Some(crate::i18n::text("Загрузка плейлистов из YouTube Music...").to_string());
        let client = Arc::clone(&self.innertube);
        let cookie = self.settings.youtube_cookie().to_owned();
        let tx = self.event_tx.clone();

        let oauth = self.oauth.clone();
        tokio::spawn(async move {
            let res = match oauth {
                Some(session) => {
                    client
                        .for_music_account(session)
                        .fetch_user_playlists("", 0)
                        .await
                }
                None => client.fetch_user_playlists(&cookie, auth_user).await,
            };
            let _ = tx.send(AppEvent::PlaylistsLoaded(auth_user, request, res));
        });
    }

    fn open_playlist_picker(&mut self, ctx: &egui::Context, track: Track) {
        if track.id.starts_with("local:") {
            self.status_message =
                Some(crate::i18n::text("Локальный трек доступен в разделе «Загрузки».").into());
            return;
        }
        let auth_user = self.settings.auth_user_index;
        let mut picker = PlaylistPicker {
            track,
            auth_user,
            choices: Vec::new(),
            pending: None,
            message: None,
        };
        if self.settings.google_oauth.is_some() {
            picker.message = Some((true, crate::localized_format!("Вход через Google даёт доступ только для чтения. Для изменения плейлистов используйте запасной вход.", "Google sign-in is read-only. Use the fallback login to edit playlists.")));
        } else if self.settings.youtube_cookie().is_empty() {
            picker.message = Some((
                true,
                crate::i18n::text("Войди в аккаунт YouTube Music в настройках.").into(),
            ));
        } else {
            let (tx, rx) = tokio::sync::oneshot::channel();
            picker.pending = Some(rx);
            let ctx = ctx.clone();
            let client = Arc::clone(&self.innertube);
            let track_id = picker.track.id.clone();
            let cookie = self.settings.youtube_cookie().to_owned();
            tokio::spawn(async move {
                let result = client.playlist_choices(&track_id, &cookie, auth_user).await;
                let _ = tx.send(PlaylistPickerResult::Choices(result));
                ctx.request_repaint();
            });
        }
        self.playlist_picker = Some(picker);
    }

    fn render_playlist_picker(&mut self, ctx: &egui::Context) {
        let Some(mut picker) = self.playlist_picker.take() else {
            return;
        };
        if let Some(pending) = &mut picker.pending {
            use tokio::sync::oneshot::error::TryRecvError;
            match pending.try_recv() {
                Ok(result) => {
                    picker.pending = None;
                    match result {
                        PlaylistPickerResult::Choices(Ok(mut choices)) => {
                            if self.playlists_account == Some(picker.auth_user) {
                                for choice in &mut choices {
                                    let playlist = &mut choice.playlist;
                                    if let Some(library) = self.playlists.iter().find(|p| {
                                        p.id.strip_prefix("VL").unwrap_or(&p.id) == playlist.id
                                    }) {
                                        if library.thumbnail_url.is_some() {
                                            playlist
                                                .thumbnail_url
                                                .clone_from(&library.thumbnail_url);
                                        }
                                        if !library.subtitle.is_empty() {
                                            playlist.subtitle.clone_from(&library.subtitle);
                                        }
                                    }
                                }
                            }
                            picker.choices = choices;
                        }
                        PlaylistPickerResult::Choices(Err(error))
                        | PlaylistPickerResult::Edited(_, _, Err(error)) => {
                            picker.message = Some((true, error))
                        }
                        PlaylistPickerResult::Edited(index, action, Ok(membership)) => {
                            let choice = &mut picker.choices[index];
                            choice.membership = membership;
                            let message = match action {
                                PlaylistPickerAction::Add => {
                                    crate::i18n::text("Добавлено в YouTube Music")
                                }
                                PlaylistPickerAction::AddAgain => {
                                    crate::i18n::text("Добавлена ещё одна копия")
                                }
                                PlaylistPickerAction::Remove => {
                                    crate::i18n::text("Удалена одна запись трека")
                                }
                            };
                            picker.message =
                                Some((false, format!("{message} · «{}»", choice.playlist.title)));
                            if self.settings.auth_user_index == picker.auth_user {
                                if let Some(playlist) = self.selected_playlist.clone().filter(|p| {
                                    p.id.strip_prefix("VL").unwrap_or(&p.id) == choice.playlist.id
                                }) {
                                    self.refresh_playlist_tracks(&playlist.id);
                                }
                                self.sync_playlists();
                            }
                        }
                    }
                }
                Err(TryRecvError::Empty) => {}
                Err(TryRecvError::Closed) => {
                    picker.pending = None;
                    picker.message = Some((
                        true,
                        crate::i18n::text("Запрос не завершился. Попробуй ещё раз.").into(),
                    ));
                }
            }
        }

        let saving = picker.pending.is_some() && !picker.choices.is_empty();
        let account_changed = self.settings.auth_user_index != picker.auth_user;
        let mut edit = None;
        let mut close = false;
        use crate::{
            i18n::text,
            theme::{shape, space},
            ui,
        };
        let t = self.theme;
        let modal = egui::Modal::new(egui::Id::new("add_track_to_playlist"))
            .frame(
                egui::Frame::none()
                    .inner_margin(space::LG)
                    .rounding(shape::ITEM)
                    .fill(t.surface_low)
                    .stroke(Stroke::new(1.0_f32, t.separator)),
            )
            .show(ctx, |ui| {
                ui.set_width((ctx.screen_rect().width() - 60.).clamp(260., 540.));
                ui::title(ui, text("Добавить в плейлист"));
                let name = format!("{} — {}", picker.track.artist, picker.track.title);
                ui.add(
                    egui::Label::new(RichText::new(&name).color(t.on_surface_variant)).truncate(),
                )
                .on_hover_text(name);
                ui.add_space(space::SM);
                if account_changed {
                    ui.label(crate::i18n::text(
                        "Активный аккаунт изменился. Открой список плейлистов заново.",
                    ));
                } else if picker.choices.is_empty()
                    && picker.pending.is_none()
                    && picker.message.is_none()
                {
                    ui.label(crate::i18n::text(
                        "Нет доступных плейлистов. Создай плейлист в YouTube Music.",
                    ));
                } else if !picker.choices.is_empty()
                    && picker
                        .choices
                        .iter()
                        .all(|choice| self.settings.youtube_playlist_hidden(&choice.playlist.id))
                {
                    ui.label(crate::i18n::text(
                        "Все доступные плейлисты скрыты. Их можно вернуть в настройках библиотеки.",
                    ));
                }
                if picker.pending.is_some() {
                    ui.horizontal(|ui| {
                        if !self.theme.appearance.reduce_motion {
                            ui.spinner();
                        }
                        ui.label(if saving {
                            crate::i18n::text("Сохраняю изменения…")
                        } else {
                            crate::i18n::text("Загружаю плейлисты…")
                        });
                    });
                }
                egui::ScrollArea::vertical()
                    .max_height((ctx.screen_rect().height() - 185.0).clamp(155.0, 360.0))
                    .show(ui, |ui| {
                        for (index, choice) in picker.choices.iter().enumerate() {
                            if self.settings.youtube_playlist_hidden(&choice.playlist.id) {
                                continue;
                            }
                            let enabled = picker.pending.is_none() && !account_changed;
                            let (r, _) = ui.allocate_exact_size(
                                Vec2::new(ui.available_width(), 72.),
                                egui::Sense::hover(),
                            );
                            if !ui.is_rect_visible(r) {
                                continue;
                            }
                            let mut content = r;
                            content.max.x -=
                                if matches!(choice.membership, PlaylistMembership::Present(_)) {
                                    180.
                                } else {
                                    120.
                                };
                            self.playlist_summary(ui, &choice.playlist, content);
                            let mut tools = r;
                            tools.min.x = content.max.x;
                            let mut actions = ui.new_child(
                                egui::UiBuilder::new()
                                    .id_salt(("playlist-actions", index))
                                    .max_rect(tools)
                                    .layout(egui::Layout::right_to_left(egui::Align::Center)),
                            );
                            if let Some(action) = Self::playlist_picker_actions(
                                &mut actions,
                                &choice.membership,
                                enabled,
                            ) {
                                edit = Some((index, action));
                            }
                        }
                    });
                if let Some((error, message)) = &picker.message {
                    ui::status(ui, &crate::i18n::message(message), *error);
                }
                ui.add_space(space::SM);
                close = ui::action_enabled(ui, text("Закрыть"), false, !saving).clicked();
            });
        if !saving && (close || modal.should_close()) {
            return;
        }
        if let Some((index, action)) = edit {
            let (tx, rx) = tokio::sync::oneshot::channel();
            picker.pending = Some(rx);
            picker.message = None;
            let ctx = ctx.clone();
            let client = Arc::clone(&self.innertube);
            let playlist_id = picker.choices[index].playlist.id.clone();
            let removal_entry_id = match &picker.choices[index].membership {
                PlaylistMembership::Present(id) => id.clone(),
                _ => None,
            };
            let track_id = picker.track.id.clone();
            let cookie = self.settings.youtube_cookie().to_owned();
            let auth_user = picker.auth_user;
            tokio::spawn(async move {
                let edited = match action {
                    PlaylistPickerAction::Remove => {
                        client
                            .remove_track_from_playlist(
                                &playlist_id,
                                &track_id,
                                removal_entry_id,
                                &cookie,
                                auth_user,
                            )
                            .await
                    }
                    PlaylistPickerAction::Add | PlaylistPickerAction::AddAgain => {
                        client
                            .add_track_to_playlist(
                                &playlist_id,
                                &track_id,
                                matches!(action, PlaylistPickerAction::AddAgain),
                                &cookie,
                                auth_user,
                            )
                            .await
                    }
                };
                let result = match edited {
                    Ok(()) if matches!(action, PlaylistPickerAction::Remove) => Ok(client
                        .check_playlist_membership(&playlist_id, &track_id, &cookie, auth_user)
                        .await),
                    Ok(()) => Ok(PlaylistMembership::Present(None)),
                    Err(error) => Err(error),
                };
                let _ = tx.send(PlaylistPickerResult::Edited(index, action, result));
                ctx.request_repaint();
            });
        }
        self.playlist_picker = Some(picker);
    }

    fn open_playlist(&mut self, pl: Playlist) {
        self.playlist_tracks.clear();
        self.refresh_playlist_tracks(&pl.id);
        self.selected_playlist = Some(pl);
    }

    fn refresh_playlist_tracks(&mut self, playlist_id: &str) {
        self.is_loading_playlist_tracks = true;
        self.playlist_tracks_request = self.playlist_tracks_request.wrapping_add(1);
        let request = self.playlist_tracks_request;
        let client = Arc::clone(&self.innertube);
        let cookie = self.settings.youtube_cookie().to_owned();
        let auth_user = self.settings.auth_user_index;
        let pid = playlist_id.to_owned();
        let tx = self.event_tx.clone();

        let oauth = self.oauth.clone();
        tokio::spawn(async move {
            let res = match oauth {
                Some(session) => {
                    client
                        .for_music_account(session)
                        .fetch_playlist_tracks(&pid, "", 0)
                        .await
                }
                None => client.fetch_playlist_tracks(&pid, &cookie, auth_user).await,
            };
            let _ = tx.send(AppEvent::PlaylistTracksLoaded {
                playlist_id: pid,
                request,
                auth_user,
                result: res,
            });
        });
    }

    fn download_track(&mut self, track: Track) {
        if self.find_local_track_file(&track).is_some() {
            self.library.add_downloaded(track.clone());
            self.status_message = Some(crate::localized_format!(
                "Трек «{}» уже скачан на диск!",
                "“{}” is already downloaded!",
                track.title
            ));
            return;
        }
        if track.id.starts_with("local:") {
            self.download_status = Some(
                crate::i18n::text("Локальный файл недоступен. Импортируйте его заново.").into(),
            );
            return;
        }
        if self.download_controls.contains_key(&track.id) {
            return;
        }
        if !self
            .library
            .pending_downloads
            .iter()
            .any(|pending| pending.id == track.id)
        {
            self.library.pending_downloads.push(track.clone());
            if let Err(error) = self.library.persist() {
                self.library.pending_downloads.pop();
                self.download_status = Some(crate::localized_format!(
                    "Не удалось сохранить очередь: {error}",
                    "Could not save the queue: {error}"
                ));
                return;
            }
        }
        self.start_queued_download(track);
    }

    fn start_queued_download(&mut self, track: Track) {
        let options = crate::downloader::DownloadOptions::from_settings(&self.settings);
        if let Some(control) = self.downloader.download_with(track.clone(), options) {
            self.download_controls.insert(track.id.clone(), control);
            self.downloads.push((track, DownloadState::Queued));
        } else {
            self.download_status =
                Some(crate::i18n::text("Загрузчик недоступен. Очередь сохранена.").into());
        }
    }

    fn cancel_download(&mut self, id: &str) {
        let Some(index) = self
            .library
            .pending_downloads
            .iter()
            .position(|track| track.id == id)
        else {
            return;
        };
        let track = self.library.pending_downloads.remove(index);
        if let Err(error) = self.library.persist() {
            self.library.pending_downloads.insert(index, track);
            self.download_status = Some(crate::localized_format!(
                "Не удалось отменить загрузку: {error}",
                "Could not cancel the download: {error}"
            ));
            return;
        }
        if let Some(control) = self.download_controls.remove(id) {
            control.cancel();
        }
        self.downloads.retain(|(queued, _)| queued.id != id);
        self.download_status = Some(crate::localized_format!(
            "Загрузка «{}» отменена",
            "Download of “{}” canceled",
            track.title
        ));
    }

    fn format_time(seconds: f64) -> String {
        if seconds.is_nan() || seconds < 0.0 {
            return "00:00".to_string();
        }
        let total_secs = seconds as u64;
        let mins = total_secs / 60;
        let secs = total_secs % 60;
        format!("{:02}:{:02}", mins, secs)
    }

    #[cfg(target_os = "linux")]
    fn handle_media_controls(&mut self, ctx: &egui::Context) {
        use crate::media_controls::Command;
        while let Some(command) = self.media_controls.command() {
            let info = self
                .player
                .info
                .lock()
                .map(|info| info.clone())
                .unwrap_or_default();
            match command {
                Command::Raise => {
                    self.window_hidden = false;
                    ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
                    ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
                    ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                }
                Command::Toggle => self.toggle_playback(),
                Command::Play if !info.is_playing => self.toggle_playback(),
                Command::Pause if info.is_playing => self.toggle_playback(),
                Command::Stop => {
                    self.editions.cancel();
                    self.player.stop();
                    self.playback_loaded = false;
                    self.playback_needs_restart = true;
                    self.pending_resume = None;
                    self.save_queue_state();
                }
                Command::Next if self.next_track_index().is_some() => {
                    self.play_next();
                    if !info.is_playing {
                        self.pending_resume = Some((0.0, true));
                        self.player.set_paused(true);
                    }
                }
                Command::Previous
                    if self
                        .current_index
                        .is_some_and(|index| index > 0 || self.repeat_mode == 1) =>
                {
                    self.play_prev();
                    if !info.is_playing {
                        self.pending_resume = Some((0.0, true));
                        self.player.set_paused(true);
                    }
                }
                Command::Rate(rate) => {
                    self.settings.playback_speed = rate;
                    self.player.set_speed(rate, self.settings.preserve_pitch);
                    self.settings.save();
                }
                Command::Volume(volume) => {
                    self.settings.volume = volume * 100.0;
                    self.player.set_volume(self.settings.volume);
                    self.settings.save();
                }
                Command::Seek(offset) if self.playback_loaded => {
                    let position = (info.position_secs + offset as f64 / 1_000_000.0).max(0.0);
                    if info.duration_secs > 0.0 && position > info.duration_secs {
                        self.play_next();
                    } else {
                        self.player.seek(position);
                        self.save_queue_state();
                    }
                }
                Command::SetPosition(track, position)
                    if self.playback_loaded
                        && self
                            .media_controls
                            .matches_track(&track, self.current_track())
                        && position >= 0
                        && position as f64 <= info.duration_secs * 1_000_000.0 =>
                {
                    self.player.seek(position as f64 / 1_000_000.0);
                    self.save_queue_state();
                }
                _ => {}
            }
        }
    }

    fn toggle_playback(&mut self) {
        if self.current_track().is_none() {
            self.play_next();
            return;
        }
        if self.playback_needs_restart {
            if let Some(track) = self.current_track().cloned() {
                if let Some((position, _)) = self.pending_resume {
                    // A missing file may have been relinked after restoring a
                    // paused session. An explicit Play should resume at that
                    // position, without requiring a second click.
                    if self.start_track_audio(&track) {
                        self.pending_resume = Some((position, false));
                        self.playback_needs_restart = false;
                    }
                } else {
                    self.play_track(track);
                }
            }
            return;
        }
        if let Some((_, paused)) = &mut self.pending_resume {
            *paused = !*paused;
            return;
        }
        if self.editions.is_pending() {
            self.pending_resume = Some((0.0, true));
            return;
        }
        self.player.toggle_pause();
        self.last_auto_sync = std::time::Instant::now();
        if let Ok(info) = self.player.info.lock().map(|info| info.clone()) {
            self.trigger_auto_sync(&info);
        }
    }

    pub(crate) fn trigger_auto_sync(
        &self,
        playback_info: &PlaybackInfo,
    ) -> mpsc::Receiver<Result<(), String>> {
        let (position, paused) = self
            .pending_resume
            .unwrap_or((playback_info.position_secs, !playback_info.is_playing));
        let state = crate::sync::SyncManager::snapshot(
            self.current_track(),
            position,
            playback_info.duration_secs,
            !paused && self.current_track().is_some(),
            self.settings.playback_speed,
            &self.queue,
            self.current_index.unwrap_or(0),
            match self.repeat_mode {
                1 => "all",
                2 => "one",
                _ => "off",
            },
            self.shuffle_state,
        );
        self.sync_writer
            .save(self.settings.google_drive_sync_folder.clone(), state)
    }

    fn save_queue_state(&self) {
        let info = self
            .player
            .info
            .lock()
            .map(|info| info.clone())
            .unwrap_or_default();
        self.trigger_auto_sync(&info);
    }

    fn adjust_volume_with_wheel(&mut self, ui: &egui::Ui, response: &egui::Response) {
        if !response.hovered() {
            return;
        }
        let scroll = ui.input_mut(|input| {
            let delta = input.raw_scroll_delta.y;
            if delta.abs() > 0.1 {
                input.raw_scroll_delta = Vec2::ZERO;
                input.smooth_scroll_delta = Vec2::ZERO;
            }
            delta
        });
        if scroll.abs() > 0.1 {
            let volume =
                (self.settings.volume + f64::from(scroll.signum()) * 5.0).clamp(0.0, 100.0);
            if volume != self.settings.volume {
                self.settings.volume = volume;
                self.player.set_volume(volume);
                self.settings.save();
            }
        }
    }

    pub(crate) fn request_motion_frame(&self, ctx: &egui::Context) {
        if self.settings.high_refresh_rate
            && !self.theme.appearance.reduce_motion
            && ctx.input(|i| i.focused)
        {
            ctx.request_repaint_after(std::time::Duration::from_millis(33));
        }
    }

    fn render_playback_slider(
        &mut self,
        ui: &mut egui::Ui,
        width: f32,
        height: f32,
        playback_info: &PlaybackInfo,
    ) {
        let max_d = if playback_info.duration_secs > 0.0 {
            playback_info.duration_secs
        } else {
            100.0
        };
        let position = playback_info.position_secs.clamp(0.0, max_d);
        let now = ui.input(|input| input.time);
        let clock_id = ui.make_persistent_id((
            "playback-slider-clock",
            self.current_track().map(|track| &track.id),
        ));
        let mut shown = position;
        let animating = playback_info.is_playing
            && self.playback_loaded
            && !self.theme.appearance.reduce_motion;
        if animating {
            // At 100 ms an ordinary track advances by a fraction of a pixel.
            // Short clips, fast playback and the travelling wave need finer steps.
            let px_per_second = f64::from(width * ui.ctx().pixels_per_point())
                * self.settings.playback_speed
                / max_d;
            if self.settings.slider_style == 1 || px_per_second > 5. {
                self.request_motion_frame(ui.ctx());
            }
            shown = ui.ctx().data_mut(|data| {
                let mut clock = data
                    .get_temp::<SliderClock>(clock_id)
                    .unwrap_or(SliderClock {
                        sample: position,
                        sampled_at: now,
                        displayed: position,
                        drawn_at: now,
                    });
                let shown = clock.update(position, now, self.settings.playback_speed);
                data.insert_temp(clock_id, clock);
                shown
            });
        } else {
            ui.ctx()
                .data_mut(|data| data.remove::<SliderClock>(clock_id));
        }
        let mut fraction = (shown / max_d).clamp(0.0, 1.0) as f32;

        let (hit_rect, mut resp) = ui.allocate_exact_size(
            Vec2::new(width.max(1.), height.max(20.0)),
            egui::Sense::click_and_drag(),
        );
        resp.widget_info(|| {
            egui::WidgetInfo::slider(
                playback_info.duration_secs > 0.,
                position,
                crate::i18n::text("Перемотка"),
            )
        });
        crate::ui::focus(ui, &resp, 8.);
        if resp.has_focus() && playback_info.duration_secs > 0. {
            crate::ui::lock_arrows(ui, &resp, false);
            let change = ui.input_mut(|input| {
                if input.consume_key(egui::Modifiers::NONE, egui::Key::ArrowRight) {
                    5.
                } else if input.consume_key(egui::Modifiers::NONE, egui::Key::ArrowLeft) {
                    -5.
                } else {
                    0.
                }
            });
            if change != 0. {
                self.player.seek((position + change).clamp(0., max_d));
                self.save_queue_state();
                resp.mark_changed();
            }
        }
        // Leave room for the thumb and its stroke at both ends of the track.
        let inset = (hit_rect.width() * 0.25).min(9.0);
        let rect = hit_rect.shrink2(Vec2::new(inset, 0.0));

        if playback_info.duration_secs > 0.
            && (resp.clicked() || resp.dragged() || resp.drag_stopped())
        {
            if let Some(mouse_pos) = resp.interact_pointer_pos() {
                fraction = ((mouse_pos.x - rect.left()) / rect.width()).clamp(0.0, 1.0);
                let seek_target = f64::from(fraction) * max_d;
                ui.ctx()
                    .data_mut(|data| data.remove::<SliderClock>(clock_id));
                self.player.seek(seek_target);
            }
            self.last_auto_sync = std::time::Instant::now();
            if resp.clicked() || resp.drag_stopped() {
                self.save_queue_state();
            }
        }

        if resp.hovered() || resp.dragged() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }

        let accent = self.accent_color();
        let unplayed_color = self.theme.outline;
        let center_y = rect.center().y;
        let played_x = rect.left() + fraction * rect.width();

        let painter = ui.painter();

        let rounded_track = |left, right, thickness: f32, color| {
            let radius = thickness / 2.0;
            let track = Rect::from_min_max(
                Pos2::new(left, center_y - radius),
                Pos2::new(right, center_y + radius),
            );
            painter.rect_filled(track, radius.min(track.width() / 2.0), color);
        };

        let hovered = crate::motion::toggle(
            ui.ctx(),
            resp.id.with("thumb-hover"),
            resp.hovered() || resp.dragged(),
            self.theme.motion,
        );
        match self.settings.slider_style {
            // 1 = Волнистый (Змейка) / Squiggly seekbar
            1 => {
                let phase = if self.theme.appearance.reduce_motion {
                    0.
                } else {
                    (shown * 5.0).rem_euclid(std::f64::consts::TAU) as f32
                };
                let wave_len = 22.0_f32;
                let amplitude = 3.5_f32;

                // Draw unplayed straight line on the right
                if played_x < rect.right() {
                    rounded_track(played_x, rect.right(), 3.5, unplayed_color);
                }

                // Draw animated sine wave for played portion
                if played_x > rect.left() {
                    let step = 2.0_f32;
                    let start_x = (rect.left() + 1.75).min(played_x);
                    let start = Pos2::new(start_x, center_y);
                    let mut points = vec![start];
                    painter.circle_filled(start, 1.75, accent);

                    let mut x = start_x + step;
                    while x < played_x {
                        // Smoothly taper amplitude at the very start and near the thumb
                        let dist_from_start = x - rect.left();
                        let dist_from_end = played_x - x;
                        let taper = (dist_from_start / 10.0)
                            .min(dist_from_end / 10.0)
                            .clamp(0.0, 1.0);

                        let current_amp = amplitude * taper;
                        let y = center_y
                            + ((dist_from_start / wave_len) * std::f32::consts::TAU - phase).sin()
                                * current_amp;
                        points.push(Pos2::new(x, y));
                        x += step;
                    }
                    points.push(Pos2::new(played_x, center_y));
                    painter.add(egui::Shape::line(points, Stroke::new(3.5_f32, accent)));
                }

                // Thumb circle
                let thumb_radius = egui::lerp(6.0..=7.5, hovered);
                painter.circle_filled(
                    Pos2::new(played_x, center_y),
                    thumb_radius,
                    self.theme.on_surface,
                );
                painter.circle_stroke(
                    Pos2::new(played_x, center_y),
                    thumb_radius,
                    Stroke::new(2.0_f32, accent),
                );
            }

            // 2 = Тонкий (Minimal thin line)
            2 => {
                rounded_track(rect.left(), rect.right(), 2.0, unplayed_color);
                if played_x > rect.left() {
                    rounded_track(rect.left(), played_x, 2.5, accent);
                }
                // Small thumb
                let thumb_radius = egui::lerp(3.5..=5.0, hovered);
                painter.circle_filled(Pos2::new(played_x, center_y), thumb_radius, accent);
                painter.circle_stroke(
                    Pos2::new(played_x, center_y),
                    thumb_radius,
                    Stroke::new(1.0_f32, self.theme.on_surface),
                );
            }

            // 0 = Прямой (Classic standard bar)
            _ => {
                rounded_track(rect.left(), rect.right(), 4.0, unplayed_color);
                if played_x > rect.left() {
                    rounded_track(rect.left(), played_x, 4.0, accent);
                }
                // Thumb circle
                let thumb_radius = egui::lerp(5.5..=7.0, hovered);
                painter.circle_filled(
                    Pos2::new(played_x, center_y),
                    thumb_radius,
                    self.theme.on_surface,
                );
                painter.circle_stroke(
                    Pos2::new(played_x, center_y),
                    thumb_radius,
                    Stroke::new(1.5_f32, accent),
                );
            }
        }
    }

    fn heart_hint(liked: bool) -> &'static str {
        if liked {
            crate::i18n::text("Удалить из любимых")
        } else {
            crate::i18n::text("Добавить в любимые")
        }
    }

    fn draw_vector_logo(painter: &egui::Painter, rect: Rect, color: Color32) {
        let center = rect.center();
        let w = rect.width();
        let h = rect.height();

        // Left note head
        let n1_center = Pos2::new(center.x - w * 0.22, center.y + h * 0.20);
        let n1_r = w * 0.16;
        painter.circle_filled(n1_center, n1_r, color);

        let n2_center = Pos2::new(center.x + w * 0.32, center.y + h * 0.06);
        let n2_r = w * 0.18;
        painter.add(egui::Shape::convex_polygon(
            vec![
                n2_center + Vec2::new(-n2_r, -n2_r),
                n2_center + Vec2::new(n2_r, 0.0),
                n2_center + Vec2::new(-n2_r, n2_r),
            ],
            color,
            Stroke::NONE,
        ));

        let stem_w = (w * 0.12).max(2.0);
        let stem_stroke = Stroke::new(stem_w, color);

        // Left stem
        let s1_bottom = Pos2::new(n1_center.x + n1_r * 0.72, n1_center.y);
        let s1_top = Pos2::new(s1_bottom.x, center.y - h * 0.26);
        painter.line_segment([s1_bottom, s1_top], stem_stroke);

        // Right stem
        let s2_bottom = Pos2::new(n2_center.x, n2_center.y);
        let s2_top = Pos2::new(s2_bottom.x, center.y - h * 0.40);
        painter.line_segment([s2_bottom, s2_top], stem_stroke);

        // Top angled connecting beam
        let beam_stroke = Stroke::new((w * 0.16).max(2.8), color);
        let b1 = Pos2::new(s1_top.x - stem_w * 0.4, s1_top.y);
        let b2 = Pos2::new(s2_top.x + stem_w * 0.4, s2_top.y);
        painter.line_segment([b1, b2], beam_stroke);
    }
}

impl eframe::App for MetrolistApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.cover_loader.trim(ctx);
        crate::i18n::set_language(&self.settings.ui_language);
        self.refresh_theme(ctx);
        #[cfg(windows)]
        {
            use raw_window_handle::{HasWindowHandle, RawWindowHandle};
            let color = ctx.style().visuals.panel_fill;
            let key = egui::Id::new("windows-caption-color");
            if ctx.data(|d| d.get_temp::<Color32>(key)) != Some(color) {
                if let Ok(handle) = _frame.window_handle() {
                    if let RawWindowHandle::Win32(win) = handle.as_raw() {
                        crate::windows_startup::set_caption_color(win.hwnd.get(), color);
                        ctx.data_mut(|d| d.insert_temp(key, color));
                    }
                }
            }
        }
        #[cfg(target_os = "linux")]
        {
            while let Some(command) = self.tray.command() {
                match command {
                    crate::tray::Command::Show => {
                        self.window_hidden = false;
                        ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
                        ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
                        ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                    }
                    crate::tray::Command::Toggle => self.toggle_playback(),
                    crate::tray::Command::Next => self.play_next(),
                    crate::tray::Command::Previous => self.play_prev(),
                    crate::tray::Command::Quit => {
                        self.tray.exiting = true;
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                }
            }
            if ctx.input(|i| i.viewport().close_requested())
                && self.tray.available()
                && !self.tray.exiting
            {
                self.window_hidden = crate::tray::close_to_tray(ctx, self.window_hiding_supported);
            }
        }

        #[cfg(target_os = "linux")]
        self.handle_media_controls(ctx);
        #[cfg(windows)]
        while let Some(command) = self.media_controls.command() {
            use crate::terminal_lyrics::Control;
            match command {
                Control::Toggle => self.toggle_playback(),
                Control::Next => self.play_next(),
                Control::Previous => self.play_prev(),
            }
        }
        let hidden = self.window_hidden || ctx.input(|i| i.viewport().minimized == Some(true));
        self.player.set_audio_processing(
            self.settings.audio_normalization,
            self.settings.skip_silence,
            self.settings.cover_ambient_light
                && !self.theme.appearance.reduce_motion
                && self.settings.ambient_pulse_strength > 0
                && self.active_tab == ActiveTab::NowPlaying
                && !self.show_lyrics_in_player
                && !self.settings.hide_player_thumbnail
                && !hidden,
        );
        if self.current_track().is_some()
            && !ctx.wants_keyboard_input()
            && self.welcome_step.is_none()
            && self.playlist_picker.is_none()
        {
            let (toggle, next, previous) = ctx.input(|input| {
                (
                    input.key_pressed(egui::Key::Space),
                    input.modifiers.alt && input.key_pressed(egui::Key::ArrowRight),
                    input.modifiers.alt && input.key_pressed(egui::Key::ArrowLeft),
                )
            });
            if toggle {
                self.toggle_playback();
            } else if next {
                self.play_next();
            } else if previous {
                self.play_prev();
            }
        }
        if self.welcome_step.is_none()
            && self.playlist_picker.is_none()
            && self.settings.show_nav_search
            && ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::K))
        {
            self.active_tab = ActiveTab::Search;
            ctx.memory_mut(|m| {
                m.close_popup();
                m.request_focus(egui::Id::new("search-query"));
            });
        }
        self.check_sleep_timer(ctx);
        crate::pet::clear_surfaces(ctx);
        let playback_info = self
            .player
            .info
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default();
        if playback_info.is_playing {
            self.player.set_fade_gain(
                self.track_fade_gain(playback_info.position_secs, playback_info.duration_secs),
            );
        }
        // Keep polling results that do not notify egui yet. Audio fades need a
        // shorter deadline even when the window is hidden.
        ctx.request_repaint_after(repaint_interval(
            hidden,
            ctx.input(|i| i.focused),
            &playback_info,
            self.settings.fade_in_seconds,
            self.settings.fade_out_seconds,
            self.settings.playback_speed,
        ));

        if !hidden
            && (!self.download_controls.is_empty()
                || self.is_loading_playlists
                || self.is_loading_playlist_tracks
                || self.is_searching
                || self.wave_busy
                || self.wave_search_busy)
        {
            ctx.request_repaint_after(std::time::Duration::from_millis(150));
        }

        while let Ok(event) = self.download_events.try_recv() {
            match event {
                DownloadEvent::Progress(id, control, state) => {
                    if self
                        .download_controls
                        .get(&id)
                        .is_some_and(|current| current.same_job(&control))
                    {
                        if let Some((_, current)) =
                            self.downloads.iter_mut().find(|(track, _)| track.id == id)
                        {
                            *current = state;
                        }
                    }
                }
                DownloadEvent::Finished(track, control, result) => {
                    if !self
                        .download_controls
                        .get(&track.id)
                        .is_some_and(|current| current.same_job(&control))
                    {
                        continue;
                    }
                    self.download_controls.remove(&track.id);
                    self.downloads.retain(|(queued, _)| queued.id != track.id);
                    self.library
                        .pending_downloads
                        .retain(|queued| queued.id != track.id);
                    match result {
                        Ok((message, path)) => {
                            self.download_status =
                                Some(match self.library.link_audio(&track, path) {
                                    Ok(()) => format!("✓ {} ({message})", track.title),
                                    Err(error) => error,
                                });
                        }
                        Err(error) => {
                            let reason = crate::downloader::youtube_restriction(&error);
                            self.download_status = Some(if let Some(reason) = reason {
                                crate::localized_format!(
                                    "Не скачался трек «{}». {}",
                                    "Could not download “{}”. {}",
                                    track.title,
                                    reason
                                )
                            } else {
                                crate::localized_format!(
                                    "Не скачался трек «{}». Причина в журнале загрузок.",
                                    "Could not download “{}”. See the download log for details.",
                                    track.title
                                )
                            });
                            let error = reason.map(str::to_owned).unwrap_or(error);
                            self.library.add_download_failure(track, error);
                        }
                    }
                }
            }
        }

        // Periodic auto-sync to local state and Google Drive (every ~3 seconds during playback)
        if playback_info.is_playing
            && self.last_auto_sync.elapsed() >= std::time::Duration::from_secs(3)
        {
            self.last_auto_sync = std::time::Instant::now();
            self.trigger_auto_sync(&playback_info);
        }

        // Poll events
        while let Ok(event) = self.event_rx.try_recv() {
            match event {
                AppEvent::WaveSearchLoaded { request, result } => {
                    if request != self.wave_search_request {
                        continue;
                    }
                    self.wave_search_busy = false;
                    match result {
                        Ok(tracks) => {
                            self.wave_search_message = if tracks.is_empty() {
                                crate::i18n::text(
                                    "Ничего не найдено. Попробуй название и исполнителя.",
                                )
                                .into()
                            } else {
                                String::new()
                            };
                            self.wave_search_results = tracks;
                        }
                        Err(error) => self.wave_search_message = error,
                    }
                }
                AppEvent::WaveLoaded {
                    request,
                    result,
                    resume_after,
                } => {
                    if request != self.wave_request {
                        continue;
                    }
                    self.wave_busy = false;
                    match result {
                        Ok(tracks) => {
                            let first_id = tracks.first().map(|track| track.id.clone());
                            let start = self.queue.len();
                            for track in tracks {
                                if !self.queue.iter().any(|item| item.id == track.id) {
                                    self.queue.push(track);
                                }
                            }
                            let count = self.queue.len() - start;
                            self.wave_message = if count == 0 {
                                crate::i18n::text("Новых треков не найдено. Попробуй другое слово или основу волны.")
                                    .into()
                            } else {
                                crate::localized_format!(
                                    "Добавлено в очередь: {count}",
                                    "Added to queue: {count}"
                                )
                            };
                            let resume = resume_after.is_some()
                                && self.settings.wave_auto
                                && self.current_track().map(|t| &t.id) == resume_after.as_ref()
                                && self.current_index.is_some_and(|i| i + 1 == start);
                            let next = if resume_after.is_none() {
                                first_id.and_then(|id| {
                                    self.queue.iter().position(|track| track.id == id)
                                })
                            } else if resume && count > 0 {
                                Some(start)
                            } else {
                                None
                            };
                            if let Some(index) = next {
                                self.current_index = Some(index);
                                self.play_track(self.queue[index].clone());
                                self.wave_message = crate::localized_format!(
                                    "Волна играет · новых треков в очереди: {count}",
                                    "My Wave is playing · new tracks queued: {count}"
                                );
                            }
                        }
                        Err(error) => {
                            self.wave_message = crate::localized_format!(
                                "Не удалось собрать волну: {error}",
                                "Could not create My Wave: {error}"
                            )
                        }
                    }
                }

                AppEvent::PlaybackFallback(id, result) => {
                    if self.current_track().is_some_and(|track| track.id == id)
                        && self.playback_retries == 2
                    {
                        match result {
                            Ok((directory, path)) => {
                                self.playback_temp = Some(directory);
                                self.player.load_url(
                                    &path.to_string_lossy(),
                                    1.0,
                                    self.pending_resume.is_some(),
                                );
                                self.playback_start_deadline = Some(
                                    std::time::Instant::now() + std::time::Duration::from_secs(30),
                                );
                            }
                            Err(error) => self.recover_playback(&error),
                        }
                    }
                }
                AppEvent::SearchResults(request, res) => {
                    if request != self.search_request {
                        continue;
                    }
                    self.is_searching = false;
                    match res {
                        Ok(tracks) => self.search_results = tracks,
                        Err(err) => {
                            self.search_results.clear();
                            self.search_error = Some(err);
                        }
                    }
                }
                AppEvent::RecommendationLibraryLoaded(request, result) => {
                    if request == self.recommendation_request {
                        // Library verification may finish before the feed. Keep its result.
                        let recommendations =
                            self.recommendations.get_or_insert_with(Default::default);
                        match result {
                            Ok((own, excluded)) => {
                                recommendations.playlists.retain(|p| !own.contains(&p.id));
                                recommendations.own_playlists = own;
                                recommendations.excluded_tracks = excluded;
                            }
                            Err(error) => recommendations.library_error = Some(error),
                        }
                    }
                }
                AppEvent::RecommendationsLoaded(request, result) => {
                    if request == self.recommendation_request {
                        self.is_loading_recommendations = false;
                        let mut result = result;
                        if let Some(previous) = self.recommendations.take() {
                            result
                                .playlists
                                .retain(|p| !previous.own_playlists.contains(&p.id));
                            result.own_playlists = previous.own_playlists;
                            result.excluded_tracks = previous.excluded_tracks;
                            result.library_error = previous.library_error;
                        }
                        self.recommendations = Some(result);
                    }
                }
                AppEvent::LikedMusicLoaded(res) => match res {
                    Ok(tracks) => {
                        let count = tracks.len();
                        for t in tracks {
                            if !self.library.is_liked(&t.id) {
                                self.library.liked_tracks.push(t);
                            }
                        }
                        self.library.save();
                        self.status_message = Some(crate::localized_format!(
                            "Синхронизировано любимых треков: {}",
                            "Liked songs synced: {}",
                            count
                        ));
                    }
                    Err(err) => {
                        self.status_message = Some(err);
                    }
                },
                AppEvent::PlaylistsLoaded(auth_user, request, res) => {
                    if self.settings.auth_user_index != auth_user
                        || request != self.playlist_list_request
                    {
                        continue;
                    }
                    self.is_loading_playlists = false;
                    match res {
                        Ok(pls) => {
                            let count = pls.len();
                            if let Some(selected) = &mut self.selected_playlist {
                                if let Some(fresh) = pls.iter().find(|p| p.id == selected.id) {
                                    selected.clone_from(fresh);
                                }
                            }
                            self.playlists = pls;
                            self.playlists_account = Some(auth_user);
                            self.status_message = Some(crate::localized_format!(
                                "Синхронизировано плейлистов: {}",
                                "Playlists synced: {}",
                                count
                            ));
                        }
                        Err(err) => {
                            self.status_message = Some(crate::localized_format!(
                                "Ошибка плейлистов: {}",
                                "Playlist error: {}",
                                err
                            ));
                        }
                    }
                }
                AppEvent::PlaylistTracksLoaded {
                    playlist_id,
                    request,
                    auth_user,
                    result,
                } => {
                    if self.playlist_tracks_request != request
                        || self.settings.auth_user_index != auth_user
                    {
                        continue;
                    }
                    self.is_loading_playlist_tracks = false;
                    if self.selected_playlist.as_ref().map(|p| p.id.as_str()) == Some(&playlist_id)
                    {
                        match result {
                            Ok(tracks) => {
                                self.playlist_tracks = tracks;
                            }
                            Err(err) => {
                                self.status_message = Some(crate::localized_format!(
                                    "Ошибка треков плейлиста: {}",
                                    "Playlist tracks error: {}",
                                    err
                                ));
                            }
                        }
                    }
                }
                AppEvent::LyricsLoaded {
                    track_id,
                    req_id,
                    lyrics,
                    is_upgraded,
                } => {
                    let cur_id = self.current_track().map(|t| t.id.as_str());
                    if crate::lyrics::is_lyrics_response_valid(
                        self.is_local_lyrics,
                        self.lyrics_req_id,
                        req_id,
                        cur_id,
                        &track_id,
                    ) {
                        if let Some(new_lyrics) = lyrics {
                            self.set_current_lyrics(Some(&track_id), Some(new_lyrics));
                        } else if !is_upgraded && self.lyrics.is_none() {
                            self.set_current_lyrics(None, None);
                        }
                    }
                }
                AppEvent::LocalLyricsFileSelected(track_id, result) => match result {
                    Ok(Some(path)) => self.attach_local_lyrics(&track_id, path),
                    Ok(None) => {}
                    Err(err) => self.status_message = Some(err),
                },
                AppEvent::LocalAudioSelected(result) => match result {
                    Ok(Some(path)) => self.import_local_audio(&path),
                    Ok(None) => {}
                    Err(err) => self.status_message = Some(err),
                },
                AppEvent::LocalAudioChecked(track, result) => {
                    self.status_message = Some(match (track, result) {
                        (_, Err(error)) => error,
                        (None, Ok(path)) => match self.library.import_audio(path) {
                            Ok(track) => crate::localized_format!(
                                "Добавлен трек «{}»",
                                "Added “{}”",
                                track.title
                            ),
                            Err(error) => error,
                        },
                        (Some(track), Ok(path)) => match self.library.link_audio(&track, path) {
                            Ok(()) => crate::localized_format!(
                                "Файл трека «{}» обновлён",
                                "Audio file updated for “{}”",
                                track.title
                            ),
                            Err(error) => error,
                        },
                    });
                }
                AppEvent::PetSpriteSelected(result) => match result {
                    Ok(Some(path)) => self.import_pet_sprite(&path, ctx),
                    Ok(None) => {}
                    Err(error) => self.pet_import_error(error),
                },
                AppEvent::GoogleConnected(request, result) => {
                    if request != self.accounts_request {
                        continue;
                    }
                    self.google_pending = None;
                    match result {
                        Err(error) => {
                            self.youtube_login_error = Some(error.clone());
                            self.status_message = Some(error);
                        }
                        Ok(login) => {
                            self.reset_youtube_library();
                            let old = self.settings.google_oauth.replace(login.profile.clone());
                            let already_saved = self
                                .settings
                                .other_google_accounts
                                .iter()
                                .chain(old.iter())
                                .any(|p| p.slot == login.profile.slot);
                            self.settings.other_google_accounts.retain(|p| {
                                if p.channel == login.profile.channel
                                    && p.slot != login.profile.slot
                                {
                                    crate::google_oauth::forget(p.slot.clone());
                                }
                                p.channel != login.profile.channel
                            });
                            if let Some(previous) = old.filter(|p| !p.slot.is_empty()) {
                                if previous.channel != login.profile.channel {
                                    self.settings.other_google_accounts.push(previous);
                                } else if previous.slot != login.profile.slot {
                                    crate::google_oauth::forget(previous.slot);
                                }
                            }
                            if already_saved {
                                self.settings.save();
                            } else {
                                let session = login.session.clone();
                                let slot = login.profile.slot;
                                let tx = self.event_tx.clone();
                                let ctx = ctx.clone();
                                tokio::task::spawn_blocking(move || {
                                    let saved = session.save(&slot).is_ok();
                                    let _ = tx.send(AppEvent::GoogleSaved(slot, saved));
                                    ctx.request_repaint();
                                });
                            }
                            self.oauth = Some(login.session);
                            self.youtube_login_error = None;
                            self.youtube_cookie_draft.clear();
                            self.sync_playlists();
                        }
                    }
                }
                AppEvent::GoogleSaved(slot, saved) => {
                    if let Some(profile) = self
                        .settings
                        .google_oauth
                        .as_mut()
                        .filter(|p| p.slot == slot)
                    {
                        if !saved {
                            profile.slot.clear();
                            self.youtube_login_error = Some(crate::localized_format!(
                                "Вход активен до закрытия плеера. Для автовхода разблокируйте системное хранилище и войдите снова.",
                                "Signed in for this session only. Unlock the system credential store and sign in again to enable automatic sign-in."));
                        }
                        self.settings.save();
                    } else if self
                        .settings
                        .other_google_accounts
                        .iter()
                        .any(|p| p.slot == slot)
                    {
                        if !saved {
                            self.settings
                                .other_google_accounts
                                .retain(|p| p.slot != slot);
                        }
                        self.settings.save();
                    } else if saved {
                        crate::google_oauth::forget(slot);
                    }
                }
                AppEvent::AccountsDiscovered(request, result) => {
                    if request != self.accounts_request || self.settings.youtube_cookie().is_empty()
                    {
                        continue;
                    }
                    match result {
                        Ok(accounts) => self.apply_youtube_accounts(accounts),
                        Err(error) => {
                            // Never replace a saved account with a different browser session.
                            self.youtube_login_error = Some(error.clone());
                            self.status_message = Some(crate::localized_format!(
                                "Не удалось подтвердить аккаунт: {error}",
                                "Could not verify the account: {error}"
                            ));
                        }
                    }
                }
                AppEvent::YouTubeSessionChecked(request, result) => {
                    if request != self.accounts_request {
                        continue;
                    }
                    match result {
                        Ok((cookie, accounts)) => {
                            self.reset_youtube_library();
                            // Switch only after validating the explicitly requested Music session.
                            // Preserve the Google profile so switching back does not require consent.
                            if let Some(profile) = self.settings.google_oauth.take() {
                                self.oauth = None;
                                if !profile.slot.is_empty() {
                                    self.settings
                                        .other_google_accounts
                                        .retain(|p| p.slot != profile.slot);
                                    self.settings.other_google_accounts.push(profile);
                                }
                            }
                            self.youtube_login_error = None;
                            self.settings.google_cookie = cookie;
                            if let Some(account) = accounts.first() {
                                self.settings.auth_user_index = account.auth_user;
                            }
                            self.apply_youtube_accounts(accounts);
                        }
                        Err(error) => {
                            self.status_message =
                                Some(if self.settings.youtube_cookie().is_empty() {
                                    crate::i18n::text("Вход в YouTube Music не выполнен.").into()
                                } else {
                                    crate::i18n::text(
                                        "Не удалось обновить вход. Сохранённый аккаунт оставлен.",
                                    )
                                    .into()
                                });
                            self.youtube_login_error = Some(error);
                        }
                    }
                }
                AppEvent::UpdateCheckResult(res) => {
                    self.is_checking_update = false;
                    let install = std::mem::take(&mut self.install_after_check);
                    match res {
                        Ok(Some(info)) => {
                            self.status_message = Some(crate::localized_format!(
                                "Доступна новая версия: {}!",
                                "A new version is available: {}!",
                                info.version
                            ));
                            if install && info.download_url.is_some() {
                                self.begin_update(info.clone());
                            }
                            self.update_info = Some(info);
                        }
                        Ok(None) => {
                            self.update_status = Some(
                                crate::i18n::text("У вас установлена самая последняя версия")
                                    .to_string(),
                            );
                        }
                        Err(e) => {
                            self.update_status = Some(crate::localized_format!(
                                "Ошибка проверки: {}",
                                "Update check failed: {}",
                                e
                            ));
                        }
                    }
                }
                AppEvent::UpdateApplied(res) => {
                    self.is_applying_update = false;
                    match res {
                        Ok(message) => {
                            self.update_status = Some(format!("✓ {message}"));
                            self.update_info = None;
                        }
                        Err(e) => {
                            self.update_status = Some(crate::localized_format!(
                                "Ошибка установки: {}",
                                "Installation failed: {}",
                                e
                            ));
                        }
                    }
                }
            }
        }

        if let Some(result) = self
            .pending_sync_save
            .as_ref()
            .and_then(|receiver| receiver.try_recv().ok())
        {
            self.pending_sync_save = None;
            self.sync_status_message = Some(match result {
                Ok(()) => crate::i18n::text("Состояние и очередь сохранены.").into(),
                Err(error) => crate::localized_format!(
                    "Не удалось сохранить состояние: {error}",
                    "Could not save playback state: {error}"
                ),
            });
        }

        if let Some((source, audio)) = self.editions.poll(&self.settings, self.accounts_request) {
            if self.current_track().is_some_and(|track| track.id == source) {
                self.using_alternate = audio != source;
                self.load_audio_target(&format!("https://www.youtube.com/watch?v={audio}"));
            }
        }

        match self.player.playback_event() {
            Some(PlaybackEvent::Loaded) => {
                self.playback_loaded = true;
                self.playback_start_deadline = None;
                if let Some((position, paused)) = self.pending_resume.take() {
                    self.player.seek(position);
                    self.player.set_paused(paused);
                    if self.sync_status_message.as_deref().is_some_and(|message| {
                        message.starts_with("Загружается «") || message.starts_with("Loading “")
                    }) {
                        self.sync_status_message = Some(
                            crate::i18n::text("Состояние воспроизведения восстановлено.").into(),
                        );
                    }
                }
            }
            Some(PlaybackEvent::Failed(error)) => self.recover_playback(&error),
            Some(PlaybackEvent::Ended) => {
                self.playback_start_deadline = None;
                self.playback_loaded = false;
                self.playback_needs_restart = true;
                if self.repeat_mode == 2 {
                    if let Some(track) = self.current_track().cloned() {
                        self.play_track(track);
                    }
                } else if self.next_track_index().is_some() {
                    self.play_next();
                } else {
                    if self.settings.wave_auto {
                        self.request_wave(true);
                    }
                }
            }
            None if self
                .playback_start_deadline
                .is_some_and(|deadline| deadline <= std::time::Instant::now()) =>
            {
                self.recover_playback(crate::i18n::text("mpv не открыл трек вовремя"));
            }
            None => {}
        }

        let playing = self.player.info.try_lock().map(|info| info.is_playing).ok();
        if let Some(playing) = playing {
            let upcoming = upcoming_indices(self.queue.len(), self.current_index, self.repeat_mode)
                .into_iter()
                .flatten()
                .filter(|_| self.playback_loaded && playing)
                .map(|i| &self.queue[i]);
            if self.prefetch_plan.as_ref().is_none_or(|(ids, time)| {
                !ids.iter().eq(upcoming.clone().map(|track| &track.id))
                    || (!ids.is_empty() && time.elapsed().as_secs() >= 90)
            }) {
                let mut ids = Vec::new();
                let mut sources = Vec::new();
                for next in upcoming {
                    ids.push(next.id.clone());
                    if let Some(cover) = self.track_cover(ctx, next) {
                        let _ = cover.load_for_size(ctx, Vec2::splat(52.0));
                    }
                    if !next.id.starts_with("local:") && self.find_local_track_file(next).is_none()
                    {
                        sources.push(format!("https://www.youtube.com/watch?v={}", next.id));
                    }
                }
                self.prefetch_plan = Some((ids, std::time::Instant::now()));
                self.player.prepare_streams(sources);
            }
        }

        if let Ok(info) = self.player.info.try_lock() {
            let track = self
                .current_index
                .and_then(|index| self.queue.get(index))
                .filter(|_| {
                    self.settings.discord_rpc_enabled
                        && self.player.is_alive()
                        && self.playback_loaded
                });
            self.discord.sync_activity(
                track,
                &info,
                self.settings.discord_show_buttons,
                self.settings.discord_activity_type,
                self.settings.playback_speed,
            );
        }
        #[cfg(any(windows, target_os = "linux"))]
        self.media_controls.sync(
            self.current_track(),
            &playback_info,
            self.playback_loaded,
            (
                self.next_track_index().is_some(),
                self.current_index
                    .is_some_and(|index| index > 0 || self.repeat_mode == 1),
            ),
            self.settings.playback_speed,
            self.lyrics
                .as_ref()
                .map_or(0, |lyrics| self.lyric_total_offset(lyrics)),
        );
        // All background work above must run in the tray, but building the UI
        // would also schedule invisible slider, lyrics and pet animations.
        if hidden {
            return;
        }

        self.render_shell(ctx, &playback_info);
        if self.playlist_picker.is_none() && self.welcome_step.is_none() {
            self.render_pet(ctx, &playback_info);
        }
        self.render_download_log(ctx);
        self.render_playlist_picker(ctx);
        self.render_welcome_tour(ctx);
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        for download in self.download_controls.values() {
            download.cancel();
        }
        let playback_info = self
            .player
            .info
            .try_lock()
            .map(|g| g.clone())
            .unwrap_or_default();
        let _ = self
            .trigger_auto_sync(&playback_info)
            .recv_timeout(std::time::Duration::from_millis(450));
        self.downloader.shutdown();
    }
}

impl MetrolistApp {
    fn playlist_picker_actions(
        ui: &mut egui::Ui,
        membership: &PlaylistMembership,
        enabled: bool,
    ) -> Option<PlaylistPickerAction> {
        use crate::{
            i18n::text,
            ui::{self, Icon},
        };
        if !enabled {
            ui.disable();
        }
        if matches!(membership, PlaylistMembership::Present(_)) {
            if ui::icon(ui, Icon::Remove, text("Удалить одну запись трека")).clicked()
            {
                return Some(PlaylistPickerAction::Remove);
            }
            if ui::icon(ui, Icon::Add, text("Добавить всё равно")).clicked() {
                return Some(PlaylistPickerAction::AddAgain);
            }
            let (r, status) = ui.allocate_exact_size(Vec2::splat(30.), egui::Sense::hover());
            Icon::Check.paint(
                ui.painter(),
                r.center(),
                20.,
                crate::theme::Theme::of(ui).primary,
            );
            let name = text("Уже в плейлисте");
            status.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label, true, name));
            status.on_hover_text(name);
            None
        } else {
            let button = ui::action(ui, text("Добавить"), true);
            let button = if matches!(membership, PlaylistMembership::Unknown) {
                button.on_hover_text(text("Не удалось проверить наличие трека. Чтобы проверить снова, открой меню заново."))
            } else {
                button
            };
            button.clicked().then_some(PlaylistPickerAction::Add)
        }
    }

    fn clear_queue(&mut self, stop: bool) {
        self.wave_request = self.wave_request.wrapping_add(1);
        self.wave_busy = false;
        self.prefetch_plan = None;
        if !stop {
            if let Some(current) = self.current_index {
                self.queue.truncate(current + 1);
                self.save_queue_state();
                return;
            }
        }
        self.editions.cancel();
        self.player.stop();
        self.queue.clear();
        self.current_index = None;
        self.pending_resume = None;
        self.playback_loaded = false;
        self.playback_start_deadline = None;
        self.playback_needs_restart = false;
        self.lyrics_req_id = self.lyrics_req_id.wrapping_add(1);
        self.set_current_lyrics(None, None);
        self.is_local_lyrics = false;
        self.save_queue_state();
    }

    fn move_queue_entry(&mut self, from: usize, to: usize) {
        if from == to || from >= self.queue.len() || to >= self.queue.len() {
            return;
        }
        let track = self.queue.remove(from);
        self.queue.insert(to, track);
        self.current_index = self.current_index.map(|current| match current {
            i if i == from => to,
            i if from < i && i <= to => i - 1,
            i if to <= i && i < from => i + 1,
            i => i,
        });
        self.prefetch_plan = None;
        self.save_queue_state();
    }

    fn queue_as_next(&mut self, track: Track) {
        let insert_at = self
            .current_index
            .map_or(0, |index| index + 1)
            .min(self.queue.len());
        self.queue.insert(insert_at, track);
        self.prefetch_plan = None;
        self.save_queue_state();
    }

    pub(crate) fn begin_update(&mut self, info: crate::updater::UpdateInfo) {
        if crate::updater::Updater::package_managed() {
            self.show_update_confirm = false;
            self.update_status = Some(crate::updater::Updater::package_update_message().into());
            return;
        }

        if self.is_applying_update {
            return;
        }
        self.is_applying_update = true;
        self.show_update_confirm = false;
        self.update_status = Some(crate::i18n::text("Подготовка обновления…").into());
        let tx = self.event_tx.clone();
        tokio::spawn(async move {
            let result = crate::updater::Updater::apply_update(
                info.download_url,
                info.expected_sha256,
                info.patch,
            )
            .await;
            let _ = tx.send(AppEvent::UpdateApplied(result));
        });
    }

    fn import_local_audio(&mut self, path: &std::path::Path) {
        let path = path.to_owned();
        let tx = self.event_tx.clone();
        tokio::task::spawn_blocking(move || {
            let _ = tx.send(AppEvent::LocalAudioChecked(
                None,
                crate::local_media::validate_audio(&path),
            ));
        });
    }

    fn pick_replacement_audio(&self, track: Track) {
        let tx = self.event_tx.clone();
        tokio::task::spawn_blocking(move || {
            let result = crate::local_media::pick_file(
                crate::i18n::text("Выберите новое расположение аудиофайла"),
                crate::i18n::text(
                    "Аудиофайлы | *.mp3 *.flac *.ogg *.opus *.wav *.m4a *.aac *.aiff *.webm",
                ),
            );
            match result {
                Ok(Some(path)) => {
                    let _ = tx.send(AppEvent::LocalAudioChecked(
                        Some(track),
                        crate::local_media::validate_audio(&path),
                    ));
                }
                Ok(None) => {}
                Err(error) => {
                    let _ = tx.send(AppEvent::LocalAudioChecked(Some(track), Err(error)));
                }
            }
        });
    }

    fn attach_local_lyrics(&mut self, track_id: &str, path: std::path::PathBuf) {
        if !crate::local_media::is_lyrics(&path)
            || std::fs::metadata(&path).map_or(true, |info| info.len() > 4_000_000)
        {
            self.status_message =
                Some(crate::i18n::text("Выберите файл LRC, TTML, QRC или TXT до 4 МБ.").into());
            return;
        }
        let Some(lyrics) = crate::lyrics::LocalFileAdapter::load_file(&path) else {
            self.status_message =
                Some(crate::i18n::text("Не удалось прочитать текст песни.").into());
            return;
        };
        self.library.local_lyrics.insert(track_id.to_owned(), path);
        self.library.save();
        if self
            .current_track()
            .is_some_and(|track| track.id == track_id)
        {
            self.lyrics_req_id = self.lyrics_req_id.wrapping_add(1);
            self.is_local_lyrics = true;
            self.set_current_lyrics(Some(track_id), Some(lyrics));
        }
        self.status_message = Some(crate::i18n::text("Текст песни привязан к треку.").into());
    }

    fn render_download_log(&mut self, ctx: &egui::Context) {
        if !self.download_log_open {
            return;
        }
        let mut retry = None;
        egui::Window::new(crate::i18n::text("Журнал загрузок"))
            .open(&mut self.download_log_open)
            .default_width((ctx.screen_rect().width() - 64.).clamp(220., 480.))
            .max_height((ctx.screen_rect().height() - 110.).max(156.))
            .vscroll(true)
            .show(ctx, |ui| {
                if self.library.download_failures.is_empty() {
                    crate::ui::status(ui, crate::i18n::text("Ошибок загрузки пока нет."), false);
                }
                for (index, failure) in self.library.download_failures.iter().enumerate() {
                    ui.push_id(index, |ui| {
                        ui.label(
                            RichText::new(format!(
                                "{} — {}",
                                failure.track.title, failure.track.artist
                            ))
                            .strong(),
                        );
                        if let Some(time) = chrono::DateTime::from_timestamp(failure.occurred_at, 0)
                        {
                            ui.label(
                                RichText::new(
                                    time.with_timezone(&chrono::Local)
                                        .format("%d.%m.%Y %H:%M")
                                        .to_string(),
                                )
                                .color(self.theme.on_surface_variant),
                            );
                        }
                        ui.label(
                            RichText::new(crate::i18n::message(&failure.error))
                                .color(self.theme.error),
                        );
                        let pending = self
                            .downloads
                            .iter()
                            .any(|(track, _)| track.id == failure.track.id);
                        if ui
                            .add_enabled(
                                !pending,
                                egui::Button::new(crate::i18n::text("Повторить")),
                            )
                            .clicked()
                        {
                            retry = Some(failure.track.clone());
                        }
                        ui.separator();
                    });
                }
            });
        if let Some(track) = retry {
            self.download_track(track);
        }
    }

    fn play_downloads(&mut self, shuffle: bool) {
        // The library keeps missing entries so they can be relinked or downloaded again.
        let mut available: Vec<_> = self
            .library
            .downloaded_tracks
            .iter()
            .filter(|track| {
                self.download_filter.includes(track) && self.find_local_track_file(track).is_some()
            })
            .cloned()
            .collect();
        if available.is_empty() {
            self.status_message = Some(
                crate::i18n::text(
                    "Нет доступных файлов. Скачайте треки заново или укажите новые пути.",
                )
                .into(),
            );
            return;
        }
        if shuffle {
            Self::shuffle_slice(&mut available);
        }
        self.queue = available;
        self.current_index = Some(0);
        self.play_track(self.queue[0].clone());
    }
}

fn playback_fallback_file(
    track: &Track,
    cookie: &str,
) -> Result<(tempfile::TempDir, std::path::PathBuf), String> {
    let id = &track.id;
    if id.is_empty()
        || !id
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'-' || c == b'_')
    {
        return Err("Invalid video ID".into());
    }
    let directory = tempfile::tempdir().map_err(|e| e.to_string())?;
    let executable = dirs::home_dir()
        .map(|home| home.join(".local/bin/yt-dlp"))
        .filter(|path| path.is_file())
        .unwrap_or_else(|| "yt-dlp".into());
    let try_fetch =
        |video_id: &str, use_cookie: bool| -> Result<(std::process::ExitStatus, String), String> {
            let cookie_file = if use_cookie {
                Some(crate::downloader::youtube_cookie_file(cookie).map_err(|e| e.to_string())?)
            } else {
                None
            };
            let mut command = crate::background_command(&executable);
            command.args([
                "--no-playlist",
                "--no-warnings",
                "--no-progress",
                "--socket-timeout",
                "10",
                "--retries",
                "1",
                "--extractor-retries",
                "1",
                "--js-runtimes",
                "node",
                "-f",
                "bestaudio/best",
            ]);
            if let Some(file) = &cookie_file {
                command.arg("--cookies").arg(file.path());
            }
            // Options must precede the URL and its `--` separator.
            command
                .arg("-o")
                .arg(directory.path().join("audio.%(ext)s"))
                .arg("--")
                .arg(format!("https://www.youtube.com/watch?v={video_id}"));
            crate::downloader::run_bounded(
                &mut command,
                &Default::default(),
                std::time::Duration::from_secs(90),
                &|_, _, _| {},
            )
        };

    let mut active_id = id.clone();
    let (mut status, mut errors) = try_fetch(&active_id, false)?;
    if !status.success() {
        if let Some(reason) = crate::downloader::youtube_restriction(&errors) {
            return Err(reason.into());
        }
    }
    if !status.success() && crate::downloader::is_video_unavailable(&errors) {
        // Dead Topic/Art Track ID: search for a playable mirror instead of failing immediately.
        for mirror_id in crate::downloader::search_mirror_ids(track, &Default::default()) {
            let (m_status, m_errors) = try_fetch(&mirror_id, false)?;
            active_id = mirror_id;
            status = m_status;
            errors = m_errors;
            if status.success() || crate::downloader::is_bot_check(&errors) {
                break;
            }
        }
    }
    if !status.success() && !cookie.is_empty() && !crate::downloader::is_video_unavailable(&errors)
    {
        (status, errors) = try_fetch(&active_id, true)?;
    }
    if !status.success() {
        let lower = errors.to_lowercase();
        let reason = if let Some(reason) = crate::downloader::youtube_restriction(&errors) {
            reason
        } else if lower.contains("sign in")
            || lower.contains("sign-in")
            || lower.contains("bot")
            || lower.contains("cookies")
        {
            crate::i18n::text("YouTube требует входа. Обновите аккаунт в настройках Cibitube.")
        } else if lower.contains("unavailable")
            || lower.contains("private")
            || lower.contains("members-only")
        {
            crate::i18n::text("Трек недоступен на YouTube. Причина не указана.")
        } else if lower.contains("javascript")
            || lower.contains("js runtime")
            || lower.contains("challenge")
        {
            crate::i18n::text(
                "yt-dlp не смог проверить YouTube. Проверьте Node.js и обновите yt-dlp.",
            )
        } else if lower.contains("connection")
            || lower.contains("timed out")
            || lower.contains("network")
        {
            crate::i18n::text("Нет соединения с YouTube. Проверьте сеть.")
        } else {
            crate::i18n::text(
                "yt-dlp не смог получить аудио. Проверьте версию yt-dlp и доступность видео.",
            )
        };
        return Err(reason.into());
    }
    let path = std::fs::read_dir(directory.path())
        .map_err(|e| e.to_string())?
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .find(|path| {
            path.is_file()
                && path
                    .extension()
                    .and_then(|ext| ext.to_str())
                    .is_some_and(|ext| {
                        matches!(
                            ext,
                            "m4a" | "webm" | "opus" | "mp3" | "mp4" | "ogg" | "flac"
                        )
                    })
        })
        .ok_or("yt-dlp did not produce an audio file")?;
    Ok((directory, path))
}

fn upcoming_indices(len: usize, current: Option<usize>, repeat: usize) -> [Option<usize>; 3] {
    std::array::from_fn(|i| {
        let start = current?;
        let offset = i + 1;
        if start >= len || repeat == 2 || offset >= len {
            return None;
        }
        let index = start + offset;
        (index < len || repeat == 1).then(|| index % len)
    })
}

#[test]
fn prefetch_follows_queue_and_repeat() {
    assert_eq!(upcoming_indices(5, Some(0), 0), [Some(1), Some(2), Some(3)]);
    assert_eq!(upcoming_indices(5, Some(3), 0), [Some(4), None, None]);
    assert_eq!(upcoming_indices(3, Some(2), 1), [Some(0), Some(1), None]);
    assert_eq!(upcoming_indices(4, Some(2), 2), [None; 3]);
    assert_eq!(upcoming_indices(0, None, 1), [None; 3]);
}
