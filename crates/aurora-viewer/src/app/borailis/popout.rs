//! The small control window that stays once the viewer is gone. The keeper
//! outlives the viewer (the agent naps, or opens it again by itself), so the
//! person needs a way to stop the agent with no viewer on screen.
//!
//! It is another process of the same program (`--agent-controls`, like the
//! startup splash), started hidden by each viewer an agent may drive. It
//! waits for its standard input to close, which tells it that the viewer is
//! gone however that happened (quit, closed by Ibasho, crashed), and shows
//! itself only if the keeper still runs. It goes when a viewer opens, whose
//! panel takes over, or once the agent is off. Drawn on the CPU, as the
//! crash window is (crash/window.rs).
//!
//! Like the panel, only the person reaches it: it has no link to the daemon
//! and no op leads here.

use super::panel::{self, View};
use crate::crash::software::Painter;
use crate::ui::widgets::{self, ActionKind};
use crate::ui::{fonts, icons::Icons};
use aurora_i18n::tr;
use borailis_bridge::control::Ibasho;
use borailis_bridge::control::status::{Phase, Problem, Snapshot};
use borailis_bridge::settings::{self, BridgeSettings, Paths};
use egui::{RichText, Vec2};
use std::fs::{File, OpenOptions};
use std::num::NonZeroU32;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::time::{Duration, Instant};
use winit::application::ApplicationHandler;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy, OwnedDisplayHandle};
use winit::window::{Window, WindowId};

/// The argument of the helper process.
pub(super) const ARG: &str = "--agent-controls";
/// Held (shared) by each viewer an agent may drive, for as long as it runs.
const VIEWER_LOCK: &str = "viewer-open.lock";
/// Held by the window on screen: there is one at most.
const WINDOW_LOCK: &str = "agent-controls.lock";
const EVERY: Duration = Duration::from_secs(2);
/// How long the window says that the agent is off before it goes.
const FAREWELL: Duration = Duration::from_secs(5);
const SIZE: (f64, f64) = (460.0, 250.0);

fn lock_file(folder: &Path, name: &str) -> Option<File> {
    std::fs::create_dir_all(folder).ok()?;
    OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(folder.join(name))
        .ok()
}

/// A viewer that an agent may drive is open.
fn viewer_open(folder: &Path) -> bool {
    lock_file(folder, VIEWER_LOCK).is_some_and(|f| matches!(f.try_lock(), Err(std::fs::TryLockError::WouldBlock)))
}

/// The viewer's side: its helper and its lock, both gone with it.
#[derive(Default)]
pub(super) struct Watch {
    /// The settings were looked at since they last changed.
    pub looked: bool,
    helper: Option<Child>,
    lock: Option<File>,
    held: bool,
}

impl Watch {
    /// Once a frame. `wanted` is asked only after the settings changed.
    pub fn frame(&mut self, folder: Option<&Path>, wanted: impl FnOnce() -> bool) {
        // a window on screen looks at the lock now and then: tried again
        if let Some(f) = self.lock.as_ref().filter(|_| !self.held) {
            self.held = f.try_lock_shared().is_ok();
        }
        if std::mem::replace(&mut self.looked, true) || self.helper.is_some() || !wanted() {
            return;
        }
        let Some(folder) = folder else { return };
        self.lock = lock_file(folder, VIEWER_LOCK);
        match spawn() {
            Ok(child) => self.helper = Some(child),
            Err(e) => log::warn!("agent bridge: no control window for when this one closes: {e}"),
        }
    }
}

fn spawn() -> std::io::Result<Child> {
    let cli = crate::cli::get();
    let mut c = Command::new(std::env::current_exe()?);
    c.arg(ARG);
    for (name, value) in [("--title", &cli.title), ("--language", &cli.language)] {
        if let Some(v) = value {
            c.arg(name).arg(v);
        }
    }
    c.stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null());
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        // a Ctrl+C in the viewer's terminal is not for it
        c.process_group(0);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(windows_sys::Win32::System::Threading::CREATE_NO_WINDOW);
    }
    c.spawn()
}

/// The helper process (main.rs hook): true when this was it.
pub(crate) fn helper() -> anyhow::Result<bool> {
    if !std::env::args_os().any(|a| a == ARG) {
        return Ok(false);
    }
    // the viewer never writes: this returns when it is gone
    let _ = std::io::copy(&mut std::io::stdin().lock(), &mut std::io::sink());
    let Some(folder) = Paths::system().and_then(|p| p.state.parent().map(Path::to_path_buf)) else {
        return Ok(true);
    };
    // its lock goes with its last thread
    std::thread::sleep(Duration::from_millis(500));
    if viewer_open(&folder) {
        return Ok(true);
    }
    let Some(only) = lock_file(&folder, WINDOW_LOCK).filter(|f| f.try_lock().is_ok()) else {
        return Ok(true);
    };
    let settings: BridgeSettings = Paths::system().map(|p| settings::load(&p.settings)).unwrap_or_default();
    let Some(ibasho) = Ibasho::at(settings.ibasho_home.as_deref()) else {
        return Ok(true);
    };
    let Ok(first) = ibasho.snapshot(super::control::process_started) else {
        return Ok(true);
    };
    if first.keeper {
        run(ibasho, settings, folder, first)?;
    }
    drop(only);
    Ok(true)
}

enum Report {
    Status(Box<Result<Snapshot, Problem>>),
    /// A viewer opened: its panel takes over.
    Viewer,
    Asked(Result<(), String>),
    /// Ibasho's daemon ended too, or didn't.
    Ended(Result<(), String>),
}

fn run(ibasho: Ibasho, settings: BridgeSettings, folder: PathBuf, first: Snapshot) -> anyhow::Result<()> {
    let (language, file) = crate::settings::Settings::language_at_start();
    crate::language_file::start(file.as_deref());
    crate::language_file::select(&language, file.is_some());
    let event_loop = EventLoop::<Report>::with_user_event().build()?;
    let look = crate::settings::Settings::load();
    let theme = crate::ui::skin::recovery_theme();
    let context = egui::Context::default();
    theme.apply(&context, look.font_scale);
    fonts::fallback::wait();
    fonts::apply(&context, &look.font);
    let icons = Icons::load(&context, None);
    let proxy = event_loop.create_proxy();
    watch(ibasho.clone(), folder, event_loop.create_proxy())?;
    let mut app = Popout {
        ibasho,
        settings,
        proxy,
        context,
        _icons: icons,
        theme,
        status: first,
        busy: false,
        stopping: false,
        ended: false,
        problem: None,
        off_since: None,
        painter: Painter::default(),
        surface: None,
        window: None,
        input: None,
        next: Some(Instant::now()),
        frames: 0,
        demo: Demo::from_env(),
        error: None,
    };
    event_loop.run_app(&mut app)?;
    match app.error {
        Some(e) => anyhow::bail!(e),
        None => Ok(()),
    }
}

/// The state, read off the window's thread for as long as the window lives.
fn watch(ibasho: Ibasho, folder: PathBuf, proxy: EventLoopProxy<Report>) -> std::io::Result<()> {
    std::thread::Builder::new().name("ibasho-watch".into()).spawn(move || {
        loop {
            let report = if viewer_open(&folder) {
                Report::Viewer
            } else {
                Report::Status(Box::new(ibasho.snapshot(super::control::process_started)))
            };
            if proxy.send_event(report).is_err() {
                return;
            }
            std::thread::sleep(EVERY);
        }
    })?;
    Ok(())
}

/// `AURORA_DEMO_BORAILIS_POPOUT=<file.png>[,stop|,stop-now]`: a picture of
/// the window, then the press of a button. Only with `BORAILIS_HOME`, never
/// on the person's own agent.
#[derive(Default)]
struct Demo {
    picture: Option<PathBuf>,
    stop: Option<bool>,
}

impl Demo {
    fn from_env() -> Demo {
        let own = std::env::var_os("BORAILIS_HOME").is_some_and(|h| !h.is_empty());
        let Some(v) = std::env::var("AURORA_DEMO_BORAILIS_POPOUT").ok().filter(|_| own) else {
            return Demo::default();
        };
        let (file, step) = v.split_once(',').unwrap_or((&v, ""));
        Demo {
            picture: Some(file.into()),
            stop: match step {
                "stop" => Some(false),
                "stop-now" => Some(true),
                _ => None,
            },
        }
    }
}

struct Popout {
    ibasho: Ibasho,
    settings: BridgeSettings,
    proxy: EventLoopProxy<Report>,
    context: egui::Context,
    /// Kept: the buttons draw from its textures.
    _icons: Icons,
    theme: crate::theme::Theme,
    status: Snapshot,
    /// One of Ibasho's commands runs.
    busy: bool,
    /// The person asked it to stop here: Ibasho's daemon goes too.
    stopping: bool,
    ended: bool,
    problem: Option<String>,
    off_since: Option<Instant>,
    painter: Painter,
    surface: Option<softbuffer::Surface<OwnedDisplayHandle, Arc<Window>>>,
    window: Option<Arc<Window>>,
    input: Option<egui_winit::State>,
    next: Option<Instant>,
    frames: u32,
    demo: Demo,
    error: Option<String>,
}

/// The buttons for a state: the one that lets the agent finish, and the one
/// that doesn't wait. Without a session there is nothing to finish.
fn buttons(phase: &Phase) -> (bool, bool) {
    match phase {
        Phase::Off | Phase::DaemonOnly => (false, false),
        Phase::Awake { .. } => (true, true),
        Phase::Stopping | Phase::WindingDown { .. } => (false, true),
        Phase::Stuck { .. } | Phase::Limited { .. } | Phase::Napping { .. } | Phase::Waiting { .. } => (true, false),
    }
}

impl Popout {
    fn off(&self) -> bool {
        !self.status.keeper
    }

    fn work(&mut self, work: impl FnOnce(&Ibasho) -> Report + Send + 'static) {
        let (i, proxy) = (self.ibasho.clone(), self.proxy.clone());
        self.busy = true;
        let spawned = std::thread::Builder::new().name("ibasho-control".into()).spawn(move || {
            let _ = proxy.send_event(work(&i));
        });
        if let Err(e) = spawned {
            self.busy = false;
            self.problem = Some(e.to_string());
        }
    }

    fn stop(&mut self, now: bool) {
        if self.busy || self.off() {
            return;
        }
        self.problem = None;
        self.stopping = true;
        self.work(move |i| Report::Asked(i.stop_keeper(now)));
    }

    fn content(&mut self, ui: &mut egui::Ui) {
        let p = self.theme.palette();
        let mut press = None;
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(p.panel).inner_margin(20.0))
            .show(ui, |ui| {
                let s = &self.status;
                let name = s.config.name.as_str();
                let view = View {
                    status: None,
                    linked: true,
                    in_world: false,
                    waiting_login: false,
                    busy: None,
                    error: None,
                    settings: &self.settings,
                    spectating: false,
                    home: &self.ibasho.home,
                };
                let (mut line, mut color, mut why) = panel::headline(s, &view, &p);
                match s.phase {
                    // the panel's words there are about the viewer's window
                    Phase::DaemonOnly => {
                        line = tr!("borailis-panel-off", name = name);
                        color = p.muted;
                        why.clear();
                    }
                    Phase::Stopping => why = tr!("borailis-popout-stopping-why", name = name),
                    _ => {}
                }
                ui.horizontal(|ui| {
                    widgets::status_dot(ui, color);
                    ui.add(egui::Label::new(RichText::new(line).size(15.0).strong().color(p.ink)).wrap());
                });
                if !why.is_empty() {
                    panel::small(ui, why, p.muted);
                }
                panel::small(ui, panel::usd_today(s), p.muted);
                ui.add_space(12.0);
                let (finish, now) = buttons(&s.phase);
                ui.horizontal_wrapped(|ui| {
                    let size = Vec2::new(0.0, 32.0);
                    let idle = !self.busy;
                    if finish {
                        let label = tr!("borailis-panel-stop", name = name);
                        let r = widgets::action_button_if(ui, &p, "player-stop-filled", &label, ActionKind::Primary, size, idle);
                        if r.on_hover_text(tr!("borailis-popout-stop-tip", name = name)).clicked() && idle {
                            press = Some(false);
                        }
                    }
                    if now {
                        let label = tr!("borailis-panel-stop-now");
                        let r = widgets::action_button_if(ui, &p, "player-stop-filled", label, ActionKind::Flat, size, idle);
                        if r.on_hover_text(tr!("borailis-popout-stop-now-tip", name = name)).clicked() && idle {
                            press = Some(true);
                        }
                    }
                });
                if self.busy {
                    panel::small(ui, tr!("borailis-panel-busy-stop"), p.muted);
                }
                if let Some(e) = &self.problem {
                    panel::small(ui, e.as_str(), p.danger);
                }
                if finish || now {
                    ui.add_space(10.0);
                    panel::small(ui, tr!("borailis-popout-closing", name = name), p.muted);
                }
            });
        if let Some(now) = press {
            self.stop(now);
        }
    }

    fn render(&mut self, event_loop: &ActiveEventLoop) -> anyhow::Result<()> {
        let (Some(window), Some(input)) = (self.window.clone(), self.input.as_mut()) else {
            return Ok(());
        };
        let size = window.inner_size();
        let (Some(width), Some(height)) = (NonZeroU32::new(size.width), NonZeroU32::new(size.height)) else {
            return Ok(());
        };
        let raw = input.take_egui_input(&window);
        let context = self.context.clone();
        let output = context.run_ui(raw, |ui| self.content(ui));
        if let Some(input) = self.input.as_mut() {
            input.handle_platform_output_with_event_loop(&window, event_loop, output.platform_output);
        }
        let primitives = context.tessellate(output.shapes, output.pixels_per_point);
        let Some(surface) = self.surface.as_mut() else {
            return Ok(());
        };
        surface.resize(width, height).map_err(|e| anyhow::anyhow!("{e}"))?;
        let mut buffer = surface.buffer_mut().map_err(|e| anyhow::anyhow!("{e}"))?;
        let pixels = [size.width as usize, size.height as usize];
        let background = self.theme.palette().panel;
        self.painter.paint(
            &mut buffer,
            pixels,
            &primitives,
            &output.textures_delta,
            output.pixels_per_point,
            background,
        );
        self.frames += 1;
        let pictured = self.frames >= 4 && self.demo.picture.is_some();
        if pictured && let Some(file) = self.demo.picture.take() {
            let rgba: Vec<u8> = buffer
                .iter()
                .flat_map(|p| [(*p >> 16) as u8, (*p >> 8) as u8, *p as u8, 255])
                .collect();
            image::save_buffer(file, &rgba, size.width, size.height, image::ColorType::Rgba8)?;
        }
        buffer.present().map_err(|e| anyhow::anyhow!("{e}"))?;
        if pictured && let Some(now) = self.demo.stop.take() {
            self.stop(now);
        }
        let delay = output
            .viewport_output
            .get(&egui::ViewportId::ROOT)
            .map_or(Duration::MAX, |o| o.repaint_delay);
        // the first frames settle the layout
        let delay = if self.frames < 4 {
            Duration::ZERO
        } else {
            delay.max(Duration::from_millis(16))
        };
        self.next = Instant::now().checked_add(delay);
        Ok(())
    }
}

impl ApplicationHandler<Report> for Popout {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let setup = || -> anyhow::Result<_> {
            let title = match &crate::cli::get().title {
                Some(title) => format!("{} — {title}", tr!("borailis-panel-title")),
                None => format!("{} — {}", tr!("borailis-panel-title"), crate::branding::NAME),
            };
            let window = Arc::new(
                event_loop.create_window(
                    crate::cli::with_desktop_id(Window::default_attributes())
                        .with_title(title)
                        // it comes by itself: never over what the person types
                        .with_active(false)
                        .with_inner_size(winit::dpi::LogicalSize::new(SIZE.0, SIZE.1))
                        .with_min_inner_size(winit::dpi::LogicalSize::new(360.0, 200.0)),
                )?,
            );
            let display = softbuffer::Context::new(event_loop.owned_display_handle()).map_err(|e| anyhow::anyhow!("{e}"))?;
            let surface = softbuffer::Surface::new(&display, window.clone()).map_err(|e| anyhow::anyhow!("{e}"))?;
            let scale = Some(window.scale_factor() as f32);
            let input = egui_winit::State::new(self.context.clone(), egui::ViewportId::ROOT, &window, scale, None, None);
            Ok((window, surface, input))
        };
        match setup() {
            Ok((window, surface, input)) => {
                window.request_redraw();
                self.window = Some(window);
                self.surface = Some(surface);
                self.input = Some(input);
            }
            Err(e) => {
                self.error = Some(e.to_string());
                event_loop.exit();
            }
        }
    }

    fn user_event(&mut self, event_loop: &ActiveEventLoop, report: Report) {
        match report {
            // (not in the middle of a stop asked for here: the daemon first)
            Report::Viewer if !self.stopping => event_loop.exit(),
            Report::Viewer => {}
            Report::Status(s) => match *s {
                Ok(s) => self.status = s,
                Err(Problem::Unreadable(e)) => self.problem = Some(e),
                Err(_) => event_loop.exit(),
            },
            Report::Asked(result) => {
                self.busy = false;
                if let Err(e) = result {
                    self.stopping = false;
                    self.problem = Some(e);
                }
            }
            Report::Ended(result) => {
                self.busy = false;
                self.problem = result.err();
            }
        }
        if self.off() {
            if self.stopping && !self.ended && !self.busy {
                self.ended = true;
                self.work(|i| Report::Ended(i.stop_daemon()));
            }
            // a problem stays to be read
            let since = *self.off_since.get_or_insert_with(Instant::now);
            if !self.busy && self.problem.is_none() && since.elapsed() >= FAREWELL {
                event_loop.exit();
            }
        } else {
            self.off_since = None;
        }
        self.next = Some(Instant::now());
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        if matches!(event, WindowEvent::CloseRequested) {
            event_loop.exit();
            return;
        }
        if let (Some(input), Some(window)) = (&mut self.input, &self.window)
            && input.on_window_event(window, &event).repaint
        {
            self.next = Some(Instant::now());
        }
        if matches!(event, WindowEvent::RedrawRequested)
            && let Err(e) = self.render(event_loop)
        {
            self.error = Some(e.to_string());
            event_loop.exit();
        }
    }

    /// Before the event loop's connection closes (crash/window.rs).
    fn exiting(&mut self, _event_loop: &ActiveEventLoop) {
        self.input = None;
        self.surface = None;
        self.window = None;
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        event_loop.set_control_flow(match self.next {
            Some(t) if Instant::now() >= t => {
                self.next = None;
                if let Some(w) = &self.window {
                    w.request_redraw();
                }
                ControlFlow::Wait
            }
            Some(t) => ControlFlow::WaitUntil(t),
            None => ControlFlow::Wait,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_running_agent_can_always_be_stopped() {
        let why = String::new;
        for phase in [
            Phase::Stopping,
            Phase::WindingDown { why: why(), until: None },
            Phase::Awake {
                working: true,
                quiet_s: 0.0,
            },
            Phase::Stuck { why: why() },
            Phase::Limited { why: why(), until: 1.0 },
            Phase::Napping { until: 1.0 },
            Phase::Waiting { why: why(), next: None },
        ] {
            let (finish, now) = buttons(&phase);
            assert!(finish || now, "{phase:?}");
        }
        assert_eq!(buttons(&Phase::Off), (false, false));
    }

    #[test]
    fn an_open_viewer_is_seen_until_it_goes() {
        let folder = std::env::temp_dir().join(format!("borailis-popout-{}", uuid::Uuid::new_v4()));
        assert!(!viewer_open(&folder));
        let first = lock_file(&folder, VIEWER_LOCK).expect("file");
        first.try_lock_shared().expect("free");
        let second = lock_file(&folder, VIEWER_LOCK).expect("file");
        second.try_lock_shared().expect("shared by viewers");
        assert!(viewer_open(&folder));
        drop(first);
        assert!(viewer_open(&folder));
        drop(second);
        assert!(!viewer_open(&folder));
        let _ = std::fs::remove_dir_all(&folder);
    }
}
