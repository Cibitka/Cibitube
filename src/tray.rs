use eframe::egui;
use ksni::TrayMethods;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    mpsc, Arc,
};

// Prefer X11/XWayland when available: it supports hiding and restoring a
// window, unlike winit's native Wayland backend. This must run before creating
// the event loop and does not change the user's session environment.
pub(crate) fn with_hideable_window(mut options: eframe::NativeOptions) -> eframe::NativeOptions {
    if std::env::var_os("DISPLAY").is_some_and(|display| !display.is_empty()) {
        options.event_loop_builder = Some(Box::new(|builder| {
            use winit::platform::x11::EventLoopBuilderExtX11;
            builder.with_x11();
        }));
    }
    options
}

// winit 0.30 implements set_visible on X11 but ignores it on Wayland.
// Inspect the actual window backend: a Wayland session can also run XWayland.
pub(crate) fn supports_window_hiding(handle: Option<raw_window_handle::RawWindowHandle>) -> bool {
    use raw_window_handle::RawWindowHandle;
    matches!(
        handle,
        Some(RawWindowHandle::Xlib(_) | RawWindowHandle::Xcb(_))
    )
}

pub(crate) fn close_to_tray(ctx: &egui::Context, supports_hiding: bool) -> bool {
    // Closing the window must never terminate playback while the tray is active.
    ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
    if supports_hiding {
        ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
    } else {
        // Pure Wayland fallback: keep playback and the UI alive even if the
        // compositor ignores this request. Never mark an unhidden surface hidden.
        ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
    }
    supports_hiding
}

#[derive(Clone, Copy)]
pub(crate) enum Command {
    Show,
    Toggle,
    Next,
    Previous,
    Quit,
}
#[derive(Clone)]
struct Item {
    tx: mpsc::Sender<Command>,
    ctx: egui::Context,
    ready: Arc<AtomicBool>,
}
impl Item {
    fn send(&self, command: Command) {
        let _ = self.tx.send(command);
        self.ctx.request_repaint();
    }
}
impl ksni::Tray for Item {
    fn id(&self) -> String {
        "cibitube".into()
    }
    fn title(&self) -> String {
        "Cibitube".into()
    }
    fn icon_name(&self) -> String {
        "cibitube".into()
    }
    fn icon_pixmap(&self) -> Vec<ksni::Icon> {
        let Ok(image) = image::load_from_memory(include_bytes!("../assets/icon.png")) else {
            return Vec::new();
        };
        let image = image
            .resize_exact(32, 32, image::imageops::FilterType::Lanczos3)
            .into_rgba8();
        let mut data = Vec::with_capacity(4096);
        for pixel in image.pixels() {
            data.extend_from_slice(&[pixel[3], pixel[0], pixel[1], pixel[2]]);
        }
        vec![ksni::Icon {
            width: 32,
            height: 32,
            data,
        }]
    }
    fn activate(&mut self, _: i32, _: i32) {
        self.send(Command::Show);
    }
    fn secondary_activate(&mut self, _: i32, _: i32) {
        self.send(Command::Toggle);
    }
    fn watcher_online(&self) {
        self.ready.store(true, Ordering::Relaxed);
    }
    fn watcher_offline(&self, _: ksni::OfflineReason) -> bool {
        self.ready.store(false, Ordering::Relaxed);
        self.send(Command::Show);
        true
    }
    fn menu(&self) -> Vec<ksni::MenuItem<Self>> {
        [
            ("Открыть Cibitube", Command::Show),
            ("Пауза / продолжить", Command::Toggle),
            ("Следующий трек", Command::Next),
            ("Предыдущий трек", Command::Previous),
            ("Выйти", Command::Quit),
        ]
        .into_iter()
        .map(|(label, command)| {
            ksni::menu::StandardItem {
                label: crate::i18n::text(label).into(),
                activate: Box::new(move |item: &mut Self| item.send(command)),
                ..Default::default()
            }
            .into()
        })
        .collect()
    }
}
pub(crate) struct Tray {
    rx: mpsc::Receiver<Command>,
    ready: Arc<AtomicBool>,
    pub exiting: bool,
}
impl Tray {
    pub fn new(ctx: &egui::Context) -> Self {
        let (tx, rx) = mpsc::channel();
        let ready = Arc::new(AtomicBool::new(false));
        let item = Item {
            tx,
            ctx: ctx.clone(),
            ready: ready.clone(),
        };
        let registered = ready.clone();
        tokio::spawn(async move {
            loop {
                if let Ok(handle) = item.clone().spawn().await {
                    registered.store(true, Ordering::Relaxed);
                    std::future::pending::<()>().await;
                    drop(handle);
                }
                tokio::time::sleep(std::time::Duration::from_secs(10)).await;
            }
        });
        Self {
            rx,
            ready,
            exiting: false,
        }
    }
    pub fn command(&self) -> Option<Command> {
        self.rx.try_recv().ok()
    }
    pub fn available(&self) -> bool {
        self.ready.load(Ordering::Relaxed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn wayland_without_x11_keeps_playback_alive_without_blanking_the_window() {
        use raw_window_handle::{RawWindowHandle, WaylandWindowHandle};
        let handle =
            RawWindowHandle::Wayland(WaylandWindowHandle::new(std::ptr::NonNull::dangling()));
        assert!(!supports_window_hiding(Some(handle)));
        assert!(!supports_window_hiding(None));
        for handle in [Some(handle), None] {
            let ctx = egui::Context::default();
            let mut input = egui::RawInput::default();
            input
                .viewports
                .get_mut(&egui::ViewportId::ROOT)
                .unwrap()
                .events
                .push(egui::ViewportEvent::Close);
            let output = ctx.run(input, |ctx| {
                assert!(ctx.input(|input| input.viewport().close_requested()));
                assert!(!close_to_tray(ctx, supports_window_hiding(handle)));
            });
            let commands = &output.viewport_output[&egui::ViewportId::ROOT].commands;
            assert!(commands
                .iter()
                .any(|cmd| matches!(cmd, egui::ViewportCommand::CancelClose)));
            assert!(commands
                .iter()
                .any(|cmd| matches!(cmd, egui::ViewportCommand::Minimized(true))));
            assert!(!commands
                .iter()
                .any(|cmd| matches!(cmd, egui::ViewportCommand::Visible(false))));
        }
    }

    #[test]
    fn x11_close_still_hides_in_tray() {
        use raw_window_handle::{RawWindowHandle, XcbWindowHandle, XlibWindowHandle};
        let xlib = RawWindowHandle::Xlib(XlibWindowHandle::new(1));
        let xcb = RawWindowHandle::Xcb(XcbWindowHandle::new(std::num::NonZeroU32::new(1).unwrap()));
        assert!(supports_window_hiding(Some(xlib)));
        assert!(supports_window_hiding(Some(xcb)));
        let ctx = egui::Context::default();
        let output = ctx.run(Default::default(), |ctx| {
            assert!(close_to_tray(ctx, supports_window_hiding(Some(xlib))));
        });
        let commands = &output.viewport_output[&egui::ViewportId::ROOT].commands;
        assert!(commands
            .iter()
            .any(|cmd| matches!(cmd, egui::ViewportCommand::CancelClose)));
        assert!(commands
            .iter()
            .any(|cmd| matches!(cmd, egui::ViewportCommand::Visible(false))));
        assert!(!commands
            .iter()
            .any(|cmd| matches!(cmd, egui::ViewportCommand::Minimized(true))));
    }

    #[test]
    #[ignore = "requires an X11/XWayland display; creates a temporary test window"]
    fn xwayland_window_hides_and_restores_while_event_loop_keeps_running() {
        use raw_window_handle::HasWindowHandle;
        use std::time::{Duration, Instant};
        use winit::{
            application::ApplicationHandler,
            event::WindowEvent,
            event_loop::{ActiveEventLoop, ControlFlow, EventLoop},
            platform::x11::EventLoopBuilderExtX11,
            window::{Window, WindowId},
        };
        struct Probe {
            window: Option<Window>,
            phase: u8,
            hidden_ticks: u8,
            started: Instant,
            done: bool,
        }
        impl ApplicationHandler<eframe::UserEvent> for Probe {
            fn resumed(&mut self, event_loop: &ActiveEventLoop) {
                self.window = Some(
                    event_loop
                        .create_window(
                            Window::default_attributes()
                                .with_title("Cibitube tray self-test")
                                .with_inner_size(winit::dpi::LogicalSize::new(240.0, 100.0)),
                        )
                        .unwrap(),
                );
            }
            fn window_event(
                &mut self,
                event_loop: &ActiveEventLoop,
                _: WindowId,
                event: WindowEvent,
            ) {
                if matches!(event, WindowEvent::CloseRequested) {
                    event_loop.exit();
                }
            }
            fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
                assert!(
                    self.started.elapsed() < Duration::from_secs(5),
                    "hide/restore timed out"
                );
                let window = self.window.as_ref().unwrap();
                match self.phase {
                    0 if window.is_visible() == Some(true) => {
                        let supported =
                            supports_window_hiding(Some(window.window_handle().unwrap().as_raw()));
                        assert!(supported, "production setup must select X11/XWayland");
                        let ctx = egui::Context::default();
                        let output = ctx.run(Default::default(), |ctx| {
                            assert!(close_to_tray(ctx, supported));
                        });
                        let commands = &output.viewport_output[&egui::ViewportId::ROOT].commands;
                        assert!(commands
                            .iter()
                            .any(|cmd| matches!(cmd, egui::ViewportCommand::CancelClose)));
                        for command in commands {
                            if let egui::ViewportCommand::Visible(visible) = command {
                                window.set_visible(*visible);
                            }
                        }
                        self.phase = 1;
                    }
                    1 => {
                        assert_eq!(window.is_visible(), Some(false));
                        self.hidden_ticks += 1;
                        if self.hidden_ticks == 3 {
                            window.set_visible(true);
                            self.phase = 2;
                        }
                    }
                    2 if window.is_visible() == Some(true) => {
                        self.done = true;
                        event_loop.exit();
                    }
                    _ => {}
                }
                event_loop.set_control_flow(ControlFlow::WaitUntil(
                    Instant::now() + Duration::from_millis(30),
                ));
            }
        }
        let mut options = with_hideable_window(Default::default());
        let mut builder = EventLoop::<eframe::UserEvent>::with_user_event();
        options
            .event_loop_builder
            .take()
            .expect("DISPLAY must be set")(&mut builder);
        builder.with_any_thread(true);
        let mut event_loop = builder.build().unwrap();
        let mut probe = Probe {
            window: None,
            phase: 0,
            hidden_ticks: 0,
            started: Instant::now(),
            done: false,
        };
        use winit::platform::run_on_demand::EventLoopExtRunOnDemand;
        event_loop.run_app_on_demand(&mut probe).unwrap();
        assert!(probe.done);
        assert_eq!(probe.hidden_ticks, 3);
    }

    #[test]
    fn tray_actions_wake_the_ui_and_offline_hosts_restore_the_window() {
        use ksni::Tray as _;
        let (tx, rx) = mpsc::channel();
        let ready = Arc::new(AtomicBool::new(true));
        let mut item = Item {
            tx,
            ctx: egui::Context::default(),
            ready: ready.clone(),
        };
        item.activate(0, 0);
        assert!(matches!(rx.try_recv(), Ok(Command::Show)));
        item.secondary_activate(0, 0);
        assert!(matches!(rx.try_recv(), Ok(Command::Toggle)));
        item.watcher_offline(ksni::OfflineReason::No);
        assert!(!ready.load(Ordering::Relaxed));
        assert!(matches!(rx.try_recv(), Ok(Command::Show)));
        item.watcher_online();
        assert!(ready.load(Ordering::Relaxed));
        assert_eq!(item.icon_pixmap()[0].data.len(), 32 * 32 * 4);
        let ksni::MenuItem::Standard(quit) = item.menu().pop().unwrap() else {
            panic!("Quit item missing")
        };
        (quit.activate)(&mut item);
        assert!(matches!(rx.try_recv(), Ok(Command::Quit)));
    }
}
