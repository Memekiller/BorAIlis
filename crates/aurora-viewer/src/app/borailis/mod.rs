//! BorAIlis's agent bridge in the viewer (feature `borailis`): starts the
//! `--leap` child, carries out the ops `borailis_bridge` lets through, and
//! turns what the viewer hears into Ibasho's events. Plan and scope:
//! docs/agent-bridge-plan.md; the hooks that reach here from Aurora's own
//! files: docs/borailis-hooks.md.
//!
//! Everything goes through the paths the interface uses (`App::send`, the
//! world's conversation and teleport functions), so RLVa, mutes, the
//! creators' permission rules and demo mode apply to the agent as to the
//! person. Chat goes out as a plain `NetCommand::Chat`: never through the
//! chat bar's commands, gestures or rewrites, so a line from the agent can
//! never run a viewer command.

mod approach;
mod build;
mod click;
mod control;
mod dispatch;
mod items;
mod login;
mod menu;
mod mind;
mod money;
mod notify;
mod observe;
mod optics;
mod panel;
mod places;
mod popout;
mod retreat;
mod social;
mod spectator;
mod uploads;
mod waits;
mod walk;
mod wearables;
mod world;

pub(crate) use control::{login_button, menu_row};
pub(crate) use popout::helper as popout_helper;
pub(crate) use uploads::confined;

use super::App;
use borailis_bridge::Bridge;
use borailis_bridge::events::Event;
use borailis_bridge::movement::Mover;
use borailis_bridge::objects::{PendingQuery, PropCache};
use borailis_bridge::settings::{self, BridgeSettings, BridgeState, Paths};
use std::collections::HashMap;
use std::sync::OnceLock;
use std::time::Instant;

/// `--leap CMD` from the command line (cli.rs hands it here).
static LEAP: OnceLock<String> = OnceLock::new();

/// The command-line hook: takes `--leap CMD` / `--leap=CMD` and its value,
/// so Aurora's parser doesn't read the command as a SLURL. Also takes the
/// Second Life viewer's switches Ibasho's launcher passes: `--autologin`
/// (login.rs), and `--multiple` and `--set NAME VALUE`, which have no
/// meaning here: left to Aurora's parser, `--set`'s name would be read as a SLURL and end the
/// parse. True when it took the argument.
pub(crate) fn cli_arg(a: &str, rest: &mut dyn Iterator<Item = String>) -> bool {
    if let Some(value) = leap_arg(a, rest) {
        if let Some(v) = value {
            let _ = LEAP.set(v);
        }
        return true;
    }
    ignored_arg(a, rest)
}

/// Linden Lab's switches Aurora doesn't have, taken with their values.
fn ignored_arg(a: &str, rest: &mut dyn Iterator<Item = String>) -> bool {
    match a {
        "--autologin" => {
            login::ask();
            true
        }
        "--multiple" | popout::ARG => true,
        "--set" => {
            let (name, value) = (rest.next(), rest.next());
            log::info!("agent bridge: --set {name:?} {value:?} ignored (no such setting in BorAIlis)");
            true
        }
        _ => false,
    }
}

/// `Some(value)` when `a` is `--leap` (the value, if any, taken from
/// `rest`), `None` for any other argument.
fn leap_arg(a: &str, rest: &mut dyn Iterator<Item = String>) -> Option<Option<String>> {
    let value = if let Some(v) = a.strip_prefix("--leap=") {
        Some(v.to_owned())
    } else if a == "--leap" {
        rest.next()
    } else {
        return None;
    };
    Some(value.map(|v| v.trim().to_owned()).filter(|v| !v.is_empty()))
}

/// The autopilot as last seen.
#[derive(Clone, Copy)]
struct Pilot {
    target: glam::Vec3,
    leader: Option<uuid::Uuid>,
    within: f32,
}

/// Requests carried out per frame at most.
const PER_FRAME: usize = 32;

pub(crate) struct AgentBridge {
    bridge: Option<Bridge>,
    /// The start was tried (once per run).
    tried: bool,
    props: PropCache,
    queries: Vec<PendingQuery>,
    /// The ops waiting for the grid's answer.
    waits: waits::Waits,
    pub(super) mover: Mover,
    /// The nearby chat's lines already reported: (token, next line number).
    chat_seen: Option<(u64, u64)>,
    /// The StartupState last posted.
    state_posted: Option<&'static str>,
    /// Events heard in `receive_event`, posted at the next frame.
    heard: Vec<Event>,
    /// Settings Ibasho's daemon sets that BorAIlis takes without effect.
    ignored: HashMap<String, borailis_bridge::Llsd>,
    /// The agent's pictures waiting or under way.
    optics: optics::Optics,
    /// The views those pictures were taken with, for clickAt.
    views: click::Views,
    /// A `face` being turned to with the turn keys: the yaw, and when to
    /// give up.
    face_target: Option<(f32, Instant)>,
    /// The notifications already forwarded.
    notified: std::collections::HashSet<u64>,
    /// The L$ spent and the transactions to report.
    money: money::Money,
    /// The new objects already taken as one request's answer.
    made: std::collections::HashSet<uuid::Uuid>,
    /// `IbashoObjects request`: whose properties to report, and until when.
    requested: Vec<(uuid::Uuid, Instant)>,
    /// Spectator mode as switched since the start (None: as set).
    spectator: Option<bool>,
    /// The modifier keys, for spectator mode's own shortcut.
    spectator_keys: winit::keyboard::ModifiersState,
    /// The autopilot under way last frame: its target and leader, for the
    /// LLAutopilot event when it ends.
    pilot: Option<Pilot>,
    /// The steps back of a walk that is stuck.
    retreats: retreat::Retreats,
    /// The agent placed the camera itself: an overhead picture may be cut
    /// open (optics.rs).
    camera_placed: bool,
    /// The menu requests waiting for the menus.
    pub(super) menu: menu::Menu,
    /// The person's control panel.
    control: control::Control,
    /// The login Ibasho asks for.
    login: login::Login,
}

impl Default for AgentBridge {
    fn default() -> Self {
        AgentBridge {
            bridge: None,
            tried: false,
            props: PropCache::new(Instant::now()),
            queries: Vec::new(),
            waits: Default::default(),
            mover: Mover::default(),
            chat_seen: None,
            state_posted: None,
            heard: Vec::new(),
            ignored: HashMap::new(),
            optics: Default::default(),
            views: Default::default(),
            face_target: None,
            notified: Default::default(),
            money: Default::default(),
            made: Default::default(),
            requested: Vec::new(),
            spectator: None,
            spectator_keys: Default::default(),
            pilot: None,
            retreats: Default::default(),
            camera_placed: false,
            menu: Default::default(),
            control: Default::default(),
            login: Default::default(),
        }
    }
}

impl AgentBridge {
    /// Whether an agent drives this viewer now.
    pub(crate) fn active(&self) -> bool {
        self.bridge.is_some()
    }

    fn start(&mut self) {
        self.tried = true;
        let Some(cmd) = LEAP.get() else {
            return;
        };
        let Some(paths) = Paths::system() else {
            log::warn!("agent bridge: no folder for BorAIlis's settings; --leap ignored");
            return;
        };
        let mut s: BridgeSettings = settings::load(&paths.settings);
        if !s.enabled {
            log::warn!(
                "agent bridge: --leap given but the agent bridge is off; set \"enabled\": true in {} to allow it",
                paths.settings.display()
            );
            return;
        }
        control::add_install_folders(&mut s);
        let state: BridgeState = settings::load(&paths.state);
        match Bridge::start(cmd, s, state, paths) {
            Ok(b) => {
                log::info!("agent bridge: started the LEAP child");
                self.bridge = Some(b);
            }
            Err(e) => log::warn!("agent bridge: couldn't start the LEAP child ({e})"),
        }
    }
}

impl App {
    /// Once a frame, after the network events (app.rs hook).
    pub(super) fn borailis_frame(&mut self) {
        if !self.agent_bridge.tried {
            self.agent_bridge.start();
        }
        self.borailis_login();
        self.borailis_control();
        let Some(bridge) = self.agent_bridge.bridge.as_mut() else {
            return;
        };
        if bridge.is_closed() {
            log::info!("agent bridge: link closed");
            self.borailis_disconnect();
            return;
        }
        self.borailis_post_state();
        let gate = self.borailis_gate();
        let incoming = match self.agent_bridge.bridge.as_mut() {
            Some(b) => b.poll(gate, PER_FRAME),
            None => return,
        };
        for i in incoming {
            self.borailis_dispatch(i);
        }
        self.borailis_queries();
        self.borailis_requested();
        self.borailis_waits();
        self.borailis_money_events();
        self.borailis_optics();
        self.borailis_menu();
        self.borailis_notifications();
        self.borailis_retreats();
        self.borailis_autopilot();
        self.borailis_cutaway();
        self.borailis_chat();
        let heard = std::mem::take(&mut self.agent_bridge.heard);
        if let Some(b) = self.agent_bridge.bridge.as_mut() {
            for ev in heard {
                b.emit(ev);
            }
        }
    }

    /// End the link and everything it was in the middle of; a later one (the
    /// control panel's) starts afresh.
    fn borailis_disconnect(&mut self) {
        let a = &mut self.agent_bridge;
        a.bridge = None;
        a.mover.active = None;
        a.queries.clear();
        a.waits.clear();
        a.requested.clear();
        a.optics.clear();
        a.retreats.clear();
        a.camera_placed = false;
        a.menu.clear();
        a.views.clear();
        a.chat_seen = None;
        a.state_posted = None;
        a.heard.clear();
        a.ignored.clear();
        a.face_target = None;
        a.notified.clear();
        a.spectator = None;
        a.pilot = None;
    }

    fn borailis_gate(&self) -> borailis_bridge::policy::Gate {
        borailis_bridge::policy::Gate {
            logged_in: matches!(self.screen, super::Screen::World),
            // the offline demo is no grid at all
            linden_grid: !self.demo && crate::login_accounts::second_life(&self.settings.grid, &self.settings.custom_login_uri),
            scripted_agent_confirmed: self
                .agent_bridge
                .bridge
                .as_ref()
                .is_some_and(|b| b.settings.scripted_agent_confirmed),
        }
    }

    /// The login state, as the names of LLStartUp's states the daemon reads.
    fn borailis_state(&self) -> &'static str {
        match self.screen {
            super::Screen::Login => self.borailis_login_state(),
            super::Screen::Loading { .. } => "STATE_PRECACHE",
            super::Screen::World => "STATE_STARTED",
        }
    }

    fn borailis_post_state(&mut self) {
        let state = self.borailis_state();
        if self.agent_bridge.state_posted == Some(state) {
            return;
        }
        self.agent_bridge.state_posted = Some(state);
        if let Some(b) = self.agent_bridge.bridge.as_mut() {
            b.emit(Event::StartupState(state));
        }
    }

    /// The input hook: the agent's `move` held like keys this frame (app.rs
    /// `update_move_input`).
    pub(super) fn borailis_hold_keys(&mut self, i: &mut crate::agent::MoveInput, dt: f32) {
        if self.agent_bridge.mover.active.is_none() && self.agent_bridge.face_target.is_none() {
            return;
        }
        // A script that took the controls (a robot controller, a vehicle)
        // gets turns as held turn keys, as the Second Life viewer sends
        // them: the body's yaw is the script's then (`rotate_grabbed`).
        let grabbed = self.world.agent.rotate_grabbed;
        let now = Instant::now();
        if let Some((fly, face)) = self.agent_bridge.mover.take_setup() {
            if fly && !self.world.agent.flying {
                self.toggle_fly();
            }
            if let Some(bearing) = face {
                let target = borailis_bridge::movement::yaw_of_heading(bearing);
                if grabbed {
                    self.agent_bridge.face_target = Some((target, now + FACE_WITH_KEYS_FOR));
                } else {
                    let yaw = self.world.agent.yaw;
                    self.world.agent.yaw_by(wrap_angle(target - yaw));
                }
            }
        }
        if let Some((target, until)) = self.agent_bridge.face_target {
            let delta = wrap_angle(target - self.world.agent.yaw);
            if delta.abs() < FACE_CLOSE_ENOUGH || now >= until {
                self.agent_bridge.face_target = None;
            } else if delta > 0.0 {
                i.turn_left = true;
            } else {
                i.turn_right = true;
            }
        }
        let (held, ended) = self.agent_bridge.mover.tick(Instant::now());
        i.forward |= held.forward;
        i.back |= held.back;
        i.strafe_left |= held.strafe_left;
        i.strafe_right |= held.strafe_right;
        i.up |= held.up;
        i.down |= held.down;
        i.run |= held.run;
        i.nudge_fb |= held.nudge_fb;
        i.nudge_lr |= held.nudge_lr;
        if held.turn != 0.0 {
            if grabbed {
                // + clockwise: the right turn key
                if held.turn > 0.0 {
                    i.turn_right = true;
                } else {
                    i.turn_left = true;
                }
            } else {
                // + clockwise on the compass is - on the viewer's yaw
                self.world.agent.yaw_by(-(held.turn.to_radians()) * dt);
            }
        }
        if let Some(e) = ended {
            self.borailis_move_ended(e);
        }
    }
}

impl App {
    /// The autopilot's end (a walk there, or a follow stopped), as
    /// LLAgentListener posts it on LLAutopilot: `{success}`.
    fn borailis_autopilot(&mut self) {
        // (a step back is part of the walk it is for)
        let goal = self.agent_bridge.retreats.goal();
        let now = self.autopilot.as_ref().map(|p| Pilot {
            target: goal.unwrap_or(p.target),
            leader: p.leader,
            within: p.stops_within(),
        });
        let was = std::mem::replace(&mut self.agent_bridge.pilot, now);
        if let (Some(p), None) = (was, now) {
            let success = p.leader.is_some() || self.world.agent.position.distance(p.target) < p.within + 1.0;
            if let Some(b) = self.agent_bridge.bridge.as_mut() {
                b.emit(Event::Autopilot { success });
            }
        }
    }
}

/// A `face` turned with keys (a script holds the controls) stops this close
/// to its bearing, or after this long.
const FACE_CLOSE_ENOUGH: f32 = 0.06;
const FACE_WITH_KEYS_FOR: std::time::Duration = std::time::Duration::from_secs(6);

/// An angle brought into -π..π.
fn wrap_angle(a: f32) -> f32 {
    let tau = std::f32::consts::TAU;
    (a + std::f32::consts::PI).rem_euclid(tau) - std::f32::consts::PI
}

#[cfg(test)]
mod tests {
    use super::{ignored_arg, leap_arg};

    #[test]
    fn ibashos_launch_switches_are_taken_with_their_values() {
        let mut rest = ["IbashoNoActivate".to_owned(), "1".to_owned(), "--title".to_owned()].into_iter();
        assert!(ignored_arg("--set", &mut rest));
        assert_eq!(rest.next().as_deref(), Some("--title"));
        let mut none = std::iter::empty();
        assert!(ignored_arg("--autologin", &mut none) && ignored_arg("--multiple", &mut none));
        assert!(!ignored_arg("--grid", &mut none));
    }

    #[test]
    fn the_leap_argument_and_its_value_are_taken() {
        let mut rest = ["python3 stub.py".to_owned(), "secondlife:///app/x".to_owned()].into_iter();
        assert_eq!(leap_arg("--leap", &mut rest), Some(Some("python3 stub.py".to_owned())));
        // the SLURL after it is left for Aurora's parser
        assert_eq!(rest.next().as_deref(), Some("secondlife:///app/x"));
        let mut none = std::iter::empty();
        assert_eq!(leap_arg("--leap=a b", &mut none), Some(Some("a b".to_owned())));
        assert_eq!(leap_arg("--leap", &mut none), Some(None));
        assert_eq!(leap_arg("--title", &mut none), None);
        assert_eq!(leap_arg("--leaping", &mut none), None);
    }
}
