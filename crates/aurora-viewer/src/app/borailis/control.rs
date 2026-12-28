//! The control panel's worker: starts and stops Ibasho (its daemon, the
//! link, the keeper that wakes the agent) and keeps the panel's status
//! fresh, each on a thread of its own so no frame waits for it.
//!
//! Only the panel's buttons reach this: no op of the bridge does, and the
//! agent's `clickAt` touches the world, never a window (click.rs). In
//! spectator mode the person's own mouse doesn't reach the panel either:
//! Ctrl+Alt+Shift+S first.

use super::super::{App, Screen};
use super::panel::{Action, Panel, Switch, View};
use borailis_bridge::Bridge;
use borailis_bridge::control::status::{Phase, Problem, Snapshot};
use borailis_bridge::control::{Ibasho, LinkSpec, SIDECAR_NAME, Sidecar, same_avatar};
use borailis_bridge::settings::{self, BridgeSettings, BridgeState, Paths};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

/// How often the status is read while the panel shows it.
const EVERY: Duration = Duration::from_secs(2);

/// What the panel waits for; one at a time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Task {
    Daemon,
    Keeper,
    Stop,
    StopDaemon,
    Wake,
    Resume,
    Note,
    Save,
    Login(bool),
}

struct Started {
    link: LinkSpec,
    sidecar: Option<Sidecar>,
    /// The sidecar's trouble doesn't keep the agent from starting.
    warning: Option<String>,
}

enum Report {
    Status(PathBuf, Box<Result<Snapshot, Problem>>),
    Started(Result<Started, String>),
    Sidecar(Result<Option<Sidecar>, String>),
    Done(Task, Result<(), String>),
}

pub(crate) struct Control {
    open: bool,
    panel: Panel,
    /// The window on its thoughts and journal.
    mind_open: bool,
    mind: super::mind::MindWindow,
    /// What had the keyboard when the windows were left out of a picture.
    focus: Option<egui::Id>,
    tx: Sender<Report>,
    rx: Receiver<Report>,
    paths: Option<Paths>,
    /// The bridge's settings as saved, read when the panel first opens.
    pub(super) settings: Option<BridgeSettings>,
    status: Option<Result<Snapshot, Problem>>,
    reading: bool,
    read_at: Option<Instant>,
    busy: Option<Task>,
    /// Linked by the panel; the agent wakes once its avatar is in world.
    waiting_login: bool,
    /// The person pressed Stop: once the keeper is gone, so is this window.
    stopping: bool,
    error: Option<String>,
    sidecar: Option<Sidecar>,
    /// Ibasho opened this window for a robot: its sidecar is to be started.
    pub(super) sidecar_due: bool,
    /// The control window for when this one is gone.
    watch: super::popout::Watch,
    demo: Vec<String>,
}

impl Default for Control {
    fn default() -> Self {
        let (tx, rx) = channel();
        Control {
            open: false,
            panel: Panel::default(),
            mind_open: false,
            mind: Default::default(),
            focus: None,
            tx,
            rx,
            paths: None,
            settings: None,
            status: None,
            reading: false,
            read_at: None,
            busy: None,
            waiting_login: false,
            stopping: false,
            error: None,
            sidecar: None,
            sidecar_due: false,
            watch: Default::default(),
            demo: Vec::new(),
        }
    }
}

/// When the process started, None when there is none.
pub(super) fn process_started(pid: u32) -> Option<f64> {
    use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System};
    let pid = Pid::from_u32(pid);
    let mut s = System::new();
    s.refresh_processes_specifics(ProcessesToUpdate::Some(&[pid]), true, ProcessRefreshKind::nothing());
    s.process(pid).map(|p| p.start_time() as f64)
}

/// A sidecar the person started by hand: a second one would say everything
/// twice.
fn sidecar_elsewhere() -> bool {
    use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};
    let mut s = System::new();
    s.refresh_processes_specifics(
        ProcessesToUpdate::All,
        true,
        ProcessRefreshKind::nothing().with_cmd(UpdateKind::Always),
    );
    s.processes()
        .values()
        .any(|p| p.cmd().iter().any(|a| Path::new(a).file_name().is_some_and(|f| f == SIDECAR_NAME)))
}

/// The robot's sidecar, unless one runs already.
fn start_sidecar(ibasho: &Ibasho, dir: Option<PathBuf>) -> Result<Option<Sidecar>, String> {
    dir.filter(|_| !sidecar_elsewhere()).map(|d| ibasho.sidecar(&d)).transpose()
}

/// The pictures and upload copies of the install the person chose: the two
/// folders its daemon uses.
pub(super) fn add_install_folders(s: &mut BridgeSettings) {
    let Some((i, config)) = Ibasho::at(s.ibasho_home.as_deref()).and_then(|i| i.read_config().ok().map(|c| (i, c))) else {
        return;
    };
    let data = i.data(&config);
    for (dirs, dir) in [
        (&mut s.shots_dirs, data.join("shots")),
        (&mut s.upload_dirs, data.join("state").join("uploads")),
    ] {
        if !dirs.contains(&dir) {
            dirs.push(dir);
        }
    }
}

fn start(ibasho: &Ibasho, sidecar_dir: Option<PathBuf>) -> Result<Started, String> {
    let link = ibasho.start_daemon()?;
    let (sidecar, warning) = match start_sidecar(ibasho, sidecar_dir) {
        Ok(s) => (s, None),
        Err(e) => (None, Some(e)),
    };
    Ok(Started { link, sidecar, warning })
}

impl Control {
    pub(super) fn ibasho(&self) -> Option<Ibasho> {
        Ibasho::at(self.settings.as_ref().and_then(|s| s.ibasho_home.as_deref()))
    }

    pub(super) fn load(&mut self) {
        if self.settings.is_none() {
            self.paths = Paths::system();
            self.settings = Some(self.paths.as_ref().map(|p| settings::load(&p.settings)).unwrap_or_default());
        }
    }

    /// Run `work` on a thread of its own; its answer comes back as a report.
    fn spawn(&mut self, work: Box<dyn FnOnce() -> Report + Send>) {
        let tx = self.tx.clone();
        let spawned = std::thread::Builder::new().name("ibasho-control".into()).spawn(move || {
            let _ = tx.send(work());
        });
        if let Err(e) = spawned {
            self.error = Some(e.to_string());
            self.busy = None;
            self.reading = false;
        }
    }

    fn run(&mut self, task: Task, work: impl FnOnce(&Ibasho) -> Result<(), String> + Send + 'static) {
        let Some(i) = self.ibasho().filter(|_| self.busy.is_none()) else {
            return;
        };
        self.busy = Some(task);
        self.error = None;
        self.spawn(Box::new(move || Report::Done(task, work(&i))));
    }

    fn start(&mut self) {
        let Some(i) = self.ibasho().filter(|_| self.busy.is_none()) else {
            return;
        };
        self.busy = Some(Task::Daemon);
        self.error = None;
        let dir = self.sidecar_dir();
        self.spawn(Box::new(move || Report::Started(start(&i, dir))));
    }

    /// Where the sidecar is written, when this agent needs one and has none
    /// of ours: beside the bridge's state, outside the agent's sandbox.
    fn sidecar_dir(&mut self) -> Option<PathBuf> {
        let robot = self.settings.as_ref().is_some_and(|s| s.nanite_systems);
        let mine = self.sidecar.as_mut().is_some_and(Sidecar::running);
        self.paths
            .as_ref()
            .and_then(|p| p.state.parent())
            .filter(|_| robot && !mine)
            .map(Path::to_path_buf)
    }

    fn read(&mut self) {
        let due = self.read_at.is_none_or(|t| t.elapsed() >= EVERY);
        if self.reading || !due {
            return;
        }
        let Some(i) = self.ibasho() else {
            return;
        };
        self.reading = true;
        self.read_at = Some(Instant::now());
        self.spawn(Box::new(move || {
            Report::Status(i.home.clone(), Box::new(i.snapshot(process_started)))
        }));
    }
}

/// The flag the menu and the login screen set for the next frame.
fn asked() -> egui::Id {
    egui::Id::unique("borailis_panel_asked")
}

/// The Me menu's row (ui/bars.rs hook).
pub(crate) fn menu_row(ui: &mut egui::Ui, p: &crate::theme::Palette) {
    if crate::ui::menu::command(ui, p, "borailis-panel").item("message-chatbot-filled", aurora_i18n::tr!("borailis-panel-title")) {
        ui.ctx().data_mut(|d| d.insert_temp(asked(), true));
    }
}

/// The login screen's button, left of Accessibility's (ui/login/chrome.rs
/// hook): the agent's side is started before its avatar logs in.
pub(crate) fn login_button(ctx: &egui::Context, p: &crate::theme::Palette, top: f32, size: f32) {
    egui::Area::new(egui::Id::unique("login_borailis"))
        .anchor(egui::Align2::RIGHT_TOP, egui::Vec2::new(-101.0, top))
        .show(ctx, |ui| {
            if crate::ui::widgets::action_button(
                ui,
                p,
                "message-chatbot-filled",
                "",
                crate::ui::widgets::ActionKind::Flat,
                egui::Vec2::splat(size),
            )
            .on_hover_text(aurora_i18n::tr!("borailis-panel-title"))
            .clicked()
            {
                ctx.data_mut(|d| d.insert_temp(asked(), true));
            }
        });
}

impl App {
    /// Once a frame, linked or not (`borailis_frame`).
    pub(super) fn borailis_control(&mut self) {
        // a demo has nothing to do with the person's own agent
        if !self.demo || std::env::var_os("BORAILIS_HOME").is_some() {
            let c = &mut self.agent_bridge.control;
            c.load();
            let folder = c.paths.as_ref().and_then(|p| p.state.parent());
            let enabled = c.settings.as_ref().is_some_and(|s| s.enabled);
            let ibasho = Ibasho::at(c.settings.as_ref().and_then(|s| s.ibasho_home.as_deref()));
            c.watch.frame(folder, || enabled && ibasho.is_some_and(|i| i.config().is_file()));
        }
        if std::mem::take(&mut self.agent_bridge.control.waiting_login) {
            self.borailis_after_login();
        }
        while let Ok(report) = self.agent_bridge.control.rx.try_recv() {
            self.borailis_report(report);
        }
        let c = &mut self.agent_bridge.control;
        if c.open || c.mind_open || c.waiting_login || c.stopping || c.sidecar_due {
            c.read();
        }
        if c.sidecar_due && c.status.is_some() {
            c.sidecar_due = false;
            if let (Some(i), Some(dir)) = (c.ibasho(), c.sidecar_dir()) {
                c.spawn(Box::new(move || Report::Sidecar(start_sidecar(&i, Some(dir)))));
            }
        }
        // the keeper logs the avatar out as it ends; when it couldn't (it
        // never saw the avatar in world), the avatar isn't left standing
        // there with nobody in it
        if c.stopping && c.busy.is_none() && matches!(&c.status, Some(Ok(s)) if !s.keeper) {
            c.run(Task::StopDaemon, Ibasho::stop_daemon);
        }
    }

    fn borailis_report(&mut self, report: Report) {
        let c = &mut self.agent_bridge.control;
        match report {
            Report::Status(home, status) => {
                c.reading = false;
                // a folder chosen since: that answer is about the old one
                if c.ibasho().is_some_and(|i| i.home == home) {
                    c.status = Some(*status);
                }
            }
            Report::Started(result) => {
                c.busy = None;
                c.read_at = None;
                match result {
                    Ok(s) => {
                        if s.sidecar.is_some() {
                            c.sidecar = s.sidecar;
                        }
                        c.error = s.warning;
                        self.borailis_connect(&s.link);
                    }
                    Err(e) => c.error = Some(e),
                }
            }
            Report::Sidecar(Ok(s)) => c.sidecar = s.or(c.sidecar.take()),
            Report::Sidecar(Err(e)) => {
                log::warn!("agent bridge: the robot's sidecar didn't start: {e}");
                c.error = Some(e);
            }
            Report::Done(task, result) => {
                c.busy = None;
                c.read_at = None;
                if task == Task::StopDaemon && std::mem::take(&mut c.stopping) {
                    log::info!("agent bridge: the agent was stopped from the control panel; quitting");
                    self.confirm_exit(crate::ui::exit::Action::Quit);
                    return;
                }
                match (task, result) {
                    (_, Err(e)) => c.error = Some(e),
                    (Task::StopDaemon, Ok(())) => {
                        c.sidecar = None;
                        self.borailis_disconnect();
                    }
                    (Task::Stop, Ok(())) => {
                        c.stopping = true;
                        // what was read before the keeper heard of it
                        c.status = None;
                    }
                    (Task::Note, Ok(())) => c.panel.note.clear(),
                    (Task::Save, Ok(())) => c.panel.saved(),
                    (Task::Login(on), Ok(())) => self.borailis_change_settings(move |s| {
                        s.auto_login = on;
                        s.login_held = false;
                    }),
                    _ => {}
                }
            }
        }
    }

    /// The daemon is up: link this viewer to it, unless `--leap` did.
    fn borailis_connect(&mut self, link: &LinkSpec) {
        let c = &mut self.agent_bridge.control;
        if self.agent_bridge.bridge.is_none() {
            let (Some(paths), Some(mut s)) = (c.paths.clone(), c.settings.clone()) else {
                return;
            };
            add_install_folders(&mut s);
            let state: BridgeState = settings::load(&paths.state);
            match Bridge::start_command(link.command(), s, state, paths) {
                Ok(b) => {
                    log::info!("agent bridge: linked from the control panel");
                    self.agent_bridge.bridge = Some(b);
                }
                Err(e) => {
                    c.error = Some(e.to_string());
                    return;
                }
            }
        }
        c.waiting_login = true;
    }

    /// The avatar in world is the install's, or None while nobody is.
    fn borailis_right_avatar(&self) -> Option<bool> {
        let login = self.world.login.as_ref().filter(|_| matches!(self.screen, Screen::World))?;
        let Some(Ok(s)) = &self.agent_bridge.control.status else {
            return None;
        };
        Some(same_avatar(&s.config.avatar, &format!("{} {}", login.first_name, login.last_name)))
    }

    /// Wake the agent once its own avatar is in world, never before: a
    /// session that finds nobody logged in is paid for nothing.
    fn borailis_after_login(&mut self) {
        let right = self.borailis_right_avatar();
        let c = &mut self.agent_bridge.control;
        match right {
            // the person stopped it, or the link broke
            _ if self.agent_bridge.bridge.is_none() => {}
            None => c.waiting_login = true,
            Some(false) => {
                c.error = Some(aurora_i18n::tr!("borailis-panel-wrong-avatar").to_owned());
                self.borailis_disconnect();
            }
            Some(true) if c.busy.is_some() => c.waiting_login = true,
            Some(true) => {
                if !matches!(&c.status, Some(Ok(s)) if s.keeper) {
                    c.run(Task::Keeper, Ibasho::start_keeper);
                }
            }
        }
    }

    /// Before the screens are drawn, login screen included (app.rs hook).
    pub(in crate::app) fn borailis_windows(&mut self, ctx: &egui::Context, p: &crate::theme::Palette) {
        if ctx.data_mut(|d| d.remove_temp::<bool>(asked())).unwrap_or(false) {
            crate::ui::widgets::open_floater(ctx, super::panel::WINDOW, &mut self.agent_bridge.control.open);
        }
        let demo = self.borailis_panel_demo(ctx);
        let shown = self.agent_bridge.control.open || self.agent_bridge.control.mind_open;
        if !shown || matches!(self.screen, Screen::Loading { .. }) || self.interface.ui_off {
            return;
        }
        // the agent asked for a picture with the interface: these windows are
        // the person's, and come back once it is taken
        if self.agent_bridge.optics.pictures_interface() {
            let c = &mut self.agent_bridge.control;
            c.focus = c.focus.or_else(|| ctx.memory(|m| m.focused()));
            ctx.request_repaint();
            return;
        }
        if let Some(id) = self.agent_bridge.control.focus.take() {
            ctx.memory_mut(|m| {
                if m.focused().is_none() {
                    m.request_focus(id);
                }
            });
        }
        let linked = self.agent_bridge.active();
        let spectating = self.borailis_spectating();
        let in_world = matches!(self.screen, Screen::World);
        let c = &mut self.agent_bridge.control;
        c.load();
        ctx.request_repaint_after(EVERY);
        let (Some(s), Some(i)) = (c.settings.clone(), c.ibasho()) else {
            return;
        };
        if c.mind_open {
            let s = c.status.as_ref().and_then(|s| s.as_ref().ok());
            let name = s.map_or("…", |s| s.config.name.as_str());
            c.mind.show(ctx, p, &mut c.mind_open, name, s.map(|s| &s.mind));
        }
        if !c.open {
            return;
        }
        let view = View {
            status: c.status.as_ref(),
            linked,
            in_world,
            waiting_login: c.waiting_login,
            busy: c.busy,
            error: c.error.as_deref(),
            settings: &s,
            spectating,
            home: &i.home,
        };
        let mut actions = c.panel.show(ctx, p, &mut c.open, &view);
        actions.extend(demo);
        for a in actions {
            if a == Action::Mind {
                crate::ui::widgets::open_floater(ctx, super::mind::WINDOW, &mut self.agent_bridge.control.mind_open);
                continue;
            }
            self.borailis_panel_action(a);
        }
    }

    fn borailis_panel_action(&mut self, action: Action) {
        let c = &mut self.agent_bridge.control;
        match action {
            Action::Start => {
                c.stopping = false;
                if self.borailis_right_avatar() == Some(false) {
                    self.agent_bridge.control.error = Some(aurora_i18n::tr!("borailis-panel-wrong-avatar").to_owned());
                } else {
                    self.agent_bridge.control.start();
                }
            }
            Action::Stop { now } => {
                c.waiting_login = false;
                // no keeper: only the daemon and the link are ours to end
                if matches!(&c.status, Some(Ok(s)) if s.keeper) {
                    c.run(Task::Stop, move |i| i.stop_keeper(now));
                } else {
                    c.run(Task::StopDaemon, Ibasho::stop_daemon);
                }
            }
            Action::Wake => c.run(Task::Wake, Ibasho::wake),
            Action::Resume => c.run(Task::Resume, Ibasho::resume),
            Action::Note(text) => c.run(Task::Note, move |i| i.note(&text)),
            Action::Save(edit) => c.run(Task::Save, move |i| i.save(&edit)),
            Action::Home(home) => {
                c.status = None;
                c.read_at = None;
                c.error = None;
                self.borailis_change_settings(move |s| s.ibasho_home = home.clone());
            }
            // on: Ibasho must be able to open this window first; off: the
            // setting goes first, whatever becomes of Ibasho's side
            Action::Set(Switch::Login, on) => {
                if !on {
                    self.borailis_change_settings(|s| s.auto_login = false);
                }
                self.agent_bridge.control.run(Task::Login(on), move |i| {
                    if on {
                        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
                        i.use_viewer(&exe)
                    } else {
                        i.forget_viewer_login()
                    }
                });
            }
            Action::Set(switch, on) => {
                self.borailis_change_settings(move |s| match switch {
                    Switch::Enabled => s.enabled = on,
                    Switch::Scripted => s.scripted_agent_confirmed = on,
                    Switch::Currency => s.allow_currency_buy = on,
                    Switch::Land => s.allow_land_buy = on,
                    Switch::Robot => s.nanite_systems = on,
                    Switch::Login => {}
                });
                if switch == Switch::Robot {
                    let c = &mut self.agent_bridge.control;
                    // at once when the agent runs, else with its next start
                    c.sidecar_due = on && matches!(&c.status, Some(Ok(s)) if s.daemon);
                    if !on {
                        c.sidecar = None;
                    }
                }
                if switch == Switch::Enabled && !on {
                    self.borailis_disconnect();
                }
            }
            // borailis_windows opens it
            Action::Mind => {}
            Action::Spectator(on) => {
                self.borailis_spectator(Some(on));
            }
        }
    }

    /// Change the bridge's settings: the file, read again so nothing
    /// written since is lost, the panel's copy and the link's.
    pub(super) fn borailis_change_settings(&mut self, change: impl Fn(&mut BridgeSettings)) {
        let c = &mut self.agent_bridge.control;
        c.load();
        let Some(paths) = &c.paths else {
            return;
        };
        let mut s: BridgeSettings = settings::load(&paths.settings);
        change(&mut s);
        match settings::save(&paths.settings, &s) {
            Ok(()) => {
                c.settings = Some(s);
                c.watch.looked = false;
                if let Some(b) = self.agent_bridge.bridge.as_mut() {
                    change(&mut b.settings);
                }
            }
            Err(e) => c.error = Some(format!("{}: {e}", paths.settings.display())),
        }
    }

    /// `AURORA_DEMO_BORAILIS_PANEL=<step>[,<step>…]`: open the panel in demo
    /// mode, then press Start (`start`), send a note (`note`), save a daily
    /// limit (`save`) or press Stop (`stop`), each once the one before is
    /// done; `robot` turns the Nanite Systems switch on, `login` allows the agent's own login, `refused` has the grid
    /// refuse one for want of a code, `bottom` scrolls to its end, `mind` and `journal` open the
    /// window on its thoughts.
    fn borailis_panel_demo(&mut self, ctx: &egui::Context) -> Option<Action> {
        if !self.demo {
            return None;
        }
        let c = &mut self.agent_bridge.control;
        if self.frame_count == 30
            && let Ok(steps) = std::env::var("AURORA_DEMO_BORAILIS_PANEL")
        {
            crate::ui::widgets::open_floater(ctx, super::panel::WINDOW, &mut c.open);
            c.demo = steps.split(',').rev().map(str::to_owned).collect();
        }
        let ready = c.busy.is_none() && !c.waiting_login && !c.reading;
        let Some(Ok(s)) = c.status.as_ref().filter(|_| ready) else {
            return None;
        };
        let step = c.demo.pop()?;
        match step.as_str() {
            "bottom" => {
                c.panel.to_end = true;
                None
            }
            "mind" => Some(Action::Mind),
            "journal" => {
                c.mind.tab = 1;
                Some(Action::Mind)
            }
            "login" => Some(Action::Set(Switch::Login, true)),
            "robot" => Some(Action::Set(Switch::Robot, true)),
            "refused" => {
                let refusal = aurora_net::NetEvent::LoginFailed {
                    error: "a demo refusal".into(),
                    mfa_required: true,
                    tos_required: false,
                    critical_required: false,
                    bad_credentials: false,
                    previous_session: false,
                    next_server: None,
                    unencrypted_server: None,
                };
                // the demo's events don't pass by receive_event
                self.agent_bridge.observe(&self.world, &refusal);
                self.on_app_event(refusal);
                None
            }
            "start" => Some(Action::Start),
            // once the keeper reports
            "note" | "stop" | "stop-now" if !s.keeper && s.phase != Phase::DaemonOnly => {
                c.demo.push(step);
                None
            }
            "note" => Some(Action::Note("A note from the panel's demo".into())),
            "save" => {
                let mut k = s.config.keeper.clone();
                k.usd_per_day = 3.3;
                Some(Action::Save(k))
            }
            "stop" | "stop-now" => Some(Action::Stop { now: step == "stop-now" }),
            _ => None,
        }
    }
}
