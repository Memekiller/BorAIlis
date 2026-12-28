//! The control panel: the person's window on the agent. Start and stop,
//! what it is doing in plain words, what it costs, a note to it, and what it
//! may do. Draws and asks (`Action`); control.rs carries out.

use super::control::Task;
use crate::theme::Palette;
use crate::ui::widgets::{self, ActionKind, Floater};
use aurora_i18n::tr;
use borailis_bridge::control::config::KeeperEdit;
use borailis_bridge::control::status::{Phase, Problem, Snapshot, clock};
use borailis_bridge::settings::BridgeSettings;
use egui::{Color32, RichText, Vec2};
use std::path::{Path, PathBuf};

pub(super) const WINDOW: &str = "borailis_panel";
const BUTTON: Vec2 = Vec2::new(0.0, 28.0);
/// A turn this long without a word is said to be quiet; the keeper itself
/// ends one after twenty minutes.
const QUIET_S: f64 = 600.0;
/// Claude Code's names for the models, with the panel's.
const MODELS: [(&str, &str); 3] = [("sonnet", "Sonnet"), ("opus", "Opus"), ("haiku", "Haiku")];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Switch {
    Enabled,
    Scripted,
    Currency,
    Land,
    /// The agent's avatar may log itself in.
    Login,
    /// The avatar is a Nanite Systems robot.
    Robot,
}

#[derive(Debug, Clone, PartialEq)]
pub(super) enum Action {
    Start,
    Stop {
        now: bool,
    },
    Wake,
    Resume,
    Note(String),
    Save(KeeperEdit),
    Set(Switch, bool),
    Spectator(bool),
    /// Open the window on its thoughts and journal.
    Mind,
    /// Another Ibasho folder; None = the usual one.
    Home(Option<PathBuf>),
}

pub(super) struct View<'a> {
    pub status: Option<&'a Result<Snapshot, Problem>>,
    pub linked: bool,
    pub in_world: bool,
    pub waiting_login: bool,
    pub busy: Option<Task>,
    pub error: Option<&'a str>,
    pub settings: &'a BridgeSettings,
    pub spectating: bool,
    pub home: &'a Path,
}

#[derive(Default)]
pub(super) struct Panel {
    pub note: String,
    /// The settings being changed, and the file's they started from.
    draft: Option<(KeeperEdit, KeeperEdit)>,
    home: Option<String>,
    /// Kept at its end (the demo's pictures of it).
    pub to_end: bool,
}

pub(super) fn small(ui: &mut egui::Ui, text: impl Into<String>, color: Color32) {
    ui.add(egui::Label::new(RichText::new(text).size(12.0).color(color)).wrap());
}

/// The state in one line, its colour, and what is behind it.
pub(super) fn headline(s: &Snapshot, view: &View, p: &Palette) -> (String, Color32, String) {
    let name = s.config.name.as_str();
    if view.waiting_login {
        let avatar = s.config.avatar.as_str();
        return (
            tr!("borailis-panel-waiting-login", name = name),
            p.violet_light,
            tr!("borailis-panel-waiting-login-why", avatar = avatar, name = name),
        );
    }
    let none = String::new();
    match &s.phase {
        Phase::Off => (tr!("borailis-panel-off", name = name), p.muted, none),
        Phase::DaemonOnly => (
            tr!("borailis-panel-daemon-only", name = name),
            p.muted,
            tr!("borailis-panel-daemon-only-why", name = name),
        ),
        Phase::Stopping => (
            tr!("borailis-panel-stopping", name = name),
            p.warn,
            tr!("borailis-panel-stopping-why", name = name),
        ),
        Phase::WindingDown { why, until } => (
            match until {
                Some(t) => tr!("borailis-panel-winding-down-until", name = name, time = clock(*t)),
                None => tr!("borailis-panel-winding-down", name = name),
            },
            p.warn,
            why.clone(),
        ),
        Phase::Awake { working: true, quiet_s } if *quiet_s > QUIET_S => (
            tr!("borailis-panel-quiet", name = name, minutes = (*quiet_s / 60.0) as i64),
            p.warn,
            tr!("borailis-panel-quiet-why").to_owned(),
        ),
        Phase::Awake { .. } if !view.linked => (
            tr!("borailis-panel-awake-unlinked", name = name),
            p.warn,
            tr!("borailis-panel-awake-unlinked-why", name = name),
        ),
        Phase::Awake { working: true, .. } => (tr!("borailis-panel-awake", name = name), p.success, none),
        Phase::Awake { working: false, .. } => (tr!("borailis-panel-idle", name = name), p.success, none),
        Phase::Stuck { why } => (tr!("borailis-panel-stuck", name = name), p.danger, why.clone()),
        Phase::Limited { why, until } => (
            tr!("borailis-panel-limited", name = name, time = clock(*until)),
            p.warn,
            why.clone(),
        ),
        Phase::Napping { until } => (
            tr!("borailis-panel-napping", name = name, time = clock(*until)),
            p.violet_light,
            none,
        ),
        Phase::Waiting { why, next } => (
            match next {
                Some(t) => tr!("borailis-panel-asleep-until", name = name, time = clock(*t)),
                None => tr!("borailis-panel-asleep", name = name),
            },
            p.violet_light,
            why.clone(),
        ),
    }
}

/// "Today: about $x of $y".
pub(super) fn usd_today(s: &Snapshot) -> String {
    let (usd, cap) = (format!("{:.2}", s.spent.usd), s.config.keeper.usd_per_day);
    if cap > 0.0 {
        tr!("borailis-panel-usd-of", usd = usd, cap = format!("{cap:.2}"))
    } else {
        tr!("borailis-panel-usd", usd = usd)
    }
}

impl Panel {
    /// The changed settings are in the file.
    pub fn saved(&mut self) {
        self.draft = None;
    }

    pub fn show(&mut self, ctx: &egui::Context, p: &Palette, open: &mut bool, view: &View) -> Vec<Action> {
        let mut out = Vec::new();
        Floater::new(WINDOW, tr!("borailis-panel-title"), egui::pos2(8.0, 90.0), egui::vec2(440.0, 620.0)).show(ctx, p, open, |ui| {
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                self.body(ui, p, view, &mut out);
                if self.to_end {
                    ui.scroll_to_cursor(Some(egui::Align::BOTTOM));
                }
            });
        });
        out
    }

    fn body(&mut self, ui: &mut egui::Ui, p: &Palette, view: &View, out: &mut Vec<Action>) {
        let snapshot = match view.status {
            None => {
                small(ui, tr!("borailis-panel-reading"), p.muted);
                None
            }
            Some(Err(problem)) => {
                let text = match problem {
                    Problem::NoInstall => tr!("borailis-panel-no-install").to_owned(),
                    Problem::NoPython => tr!("borailis-panel-no-python").to_owned(),
                    Problem::Unreadable(e) => e.clone(),
                };
                small(ui, text, p.warn);
                None
            }
            Some(Ok(s)) => Some(s),
        };
        if let Some(s) = snapshot {
            self.state(ui, p, view, s, out);
        }
        if let Some(e) = view.error {
            ui.add_space(6.0);
            small(ui, e, p.danger);
        }
        if let Some(s) = snapshot {
            ui.add_space(12.0);
            self.spending(ui, p, view, s, out);
            ui.add_space(12.0);
            self.agent(ui, p, view, s, out);
        }
        ui.add_space(12.0);
        self.safety(ui, p, view, snapshot, out);
        ui.add_space(8.0);
        self.install(ui, p, view, snapshot, out);
    }

    fn state(&self, ui: &mut egui::Ui, p: &Palette, view: &View, s: &Snapshot, out: &mut Vec<Action>) {
        let (line, color, why) = headline(s, view, p);
        ui.horizontal(|ui| {
            widgets::status_dot(ui, color);
            ui.add(egui::Label::new(RichText::new(line).size(15.0).strong().color(p.ink)).wrap());
        });
        if !why.is_empty() {
            small(ui, why, p.muted);
        }
        if let Some(x) = &s.session {
            let line = tr!(
                "borailis-panel-session",
                time = clock(x.started),
                turns = x.turns,
                used = x.context / 1000,
                window = x.window / 1000
            );
            small(ui, line, p.muted);
        }
        ui.add_space(8.0);
        let name = s.config.name.as_str();
        let idle = view.busy.is_none();
        ui.horizontal_wrapped(|ui| {
            let running = s.keeper || s.daemon || view.linked;
            let startable = !s.keeper || !view.linked;
            if startable && !view.waiting_login {
                let label = if s.keeper {
                    tr!("borailis-panel-connect").to_owned()
                } else {
                    tr!("borailis-panel-start", name = name)
                };
                let r = widgets::action_button_if(
                    ui,
                    p,
                    "player-play-filled",
                    &label,
                    ActionKind::Primary,
                    BUTTON,
                    idle && view.settings.enabled,
                );
                let tip = if view.settings.enabled {
                    tr!("borailis-panel-start-tip")
                } else {
                    tr!("borailis-panel-start-off-tip")
                };
                if r.on_hover_text(tip).clicked() && idle && view.settings.enabled {
                    out.push(Action::Start);
                }
            }
            if running {
                let stopping = s.phase == Phase::Stopping;
                let label = match (s.keeper, stopping) {
                    (true, true) => tr!("borailis-panel-stop-now").to_owned(),
                    (true, false) => tr!("borailis-panel-stop", name = name),
                    (false, _) => tr!("borailis-panel-disconnect").to_owned(),
                };
                let tip = match (s.keeper, stopping) {
                    (true, true) => tr!("borailis-panel-stop-now-tip", name = name),
                    (true, false) => tr!("borailis-panel-stop-tip", name = name),
                    (false, _) => tr!("borailis-panel-disconnect-tip").to_owned(),
                };
                if widgets::action_button_if(ui, p, "player-stop-filled", &label, ActionKind::Flat, BUTTON, idle)
                    .on_hover_text(tip)
                    .clicked()
                    && idle
                {
                    out.push(Action::Stop { now: stopping });
                }
            }
            let more = match s.phase {
                Phase::Napping { .. } => Some((tr!("borailis-panel-wake", name = name), Action::Wake)),
                Phase::Stuck { .. } | Phase::Limited { .. } => Some((tr!("borailis-panel-resume").to_owned(), Action::Resume)),
                _ => None,
            };
            if let Some((label, action)) = more
                && widgets::action_button_if(ui, p, "refresh", &label, ActionKind::Flat, BUTTON, idle).clicked()
                && idle
            {
                out.push(action);
            }
        });
        let doing = match view.busy {
            Some(Task::Daemon) => Some(tr!("borailis-panel-busy-daemon").to_owned()),
            Some(Task::Keeper) => Some(tr!("borailis-panel-busy-keeper", name = name)),
            Some(Task::Stop | Task::StopDaemon) => Some(tr!("borailis-panel-busy-stop").to_owned()),
            _ => None,
        };
        if let Some(text) = doing {
            small(ui, text, p.muted);
        }
    }

    fn spending(&mut self, ui: &mut egui::Ui, p: &Palette, view: &View, s: &Snapshot, out: &mut Vec<Action>) {
        widgets::section_header(ui, p, "coin-filled", tr!("borailis-panel-spending"));
        let (k, spent) = (&s.config.keeper, &s.spent);
        let hours = format!("{:.1}", spent.hours);
        let of = |cap: f64, digits: usize| (cap > 0.0).then(|| format!("{cap:.digits$}"));
        small(ui, usd_today(s), p.ink);
        if k.usd_per_day > 0.0 {
            let share = (spent.usd / k.usd_per_day) as f32;
            let tint = (share >= 0.9).then_some(p.warn);
            widgets::progress(ui, p, "borailis_usd", share, ui.available_width(), "", tint);
            ui.add_space(4.0);
        }
        small(
            ui,
            match of(k.hours_per_day, 1) {
                Some(cap) => tr!("borailis-panel-hours-of", hours = hours, cap = cap, sessions = spent.sessions),
                None => tr!("borailis-panel-hours", hours = hours, sessions = spent.sessions),
            },
            p.muted,
        );
        small(ui, tr!("borailis-panel-month", usd = format!("{:.2}", spent.month_usd)), p.muted);
        ui.add_space(6.0);

        // a change made elsewhere shows as long as nothing is being edited
        if self.draft.as_ref().is_none_or(|(base, draft)| base == draft) {
            self.draft = Some((k.clone(), k.clone()));
        }
        let Some((base, d)) = &mut self.draft else {
            return;
        };
        let window = s.session.as_ref().map_or(s.config.context_window, |x| x.window);
        egui::Grid::new("borailis_limits")
            .num_columns(2)
            .spacing([12.0, 6.0])
            .show(ui, |ui| {
                let label = |ui: &mut egui::Ui, text: &str| {
                    ui.label(RichText::new(text).size(12.0).color(p.ink));
                };
                label(ui, tr!("borailis-panel-usd-limit"));
                ui.add(
                    egui::DragValue::new(&mut d.usd_per_day)
                        .range(0.0..=1000.0)
                        .speed(0.1)
                        .fixed_decimals(2)
                        .prefix("$"),
                );
                ui.end_row();
                label(ui, tr!("borailis-panel-hours-limit"));
                ui.add(
                    egui::DragValue::new(&mut d.hours_per_day)
                        .range(0.0..=24.0)
                        .speed(0.05)
                        .max_decimals(2),
                );
                ui.end_row();
                label(ui, tr!("borailis-panel-sessions-limit"));
                ui.add(egui::DragValue::new(&mut d.sessions_per_day).range(0..=200).speed(0.05));
                ui.end_row();
                label(ui, tr!("borailis-panel-handoff"));
                ui.horizontal(|ui| {
                    let mut percent = (d.handoff_at * 100.0).round() as i64;
                    if ui
                        .add(egui::DragValue::new(&mut percent).range(5..=90).speed(0.2).suffix(" %"))
                        .on_hover_text(tr!("borailis-panel-handoff-tip"))
                        .changed()
                    {
                        d.handoff_at = percent as f64 / 100.0;
                    }
                    let tokens = (d.handoff_at * window as f64 / 1000.0).round() as i64;
                    small(ui, tr!("borailis-panel-handoff-tokens", tokens = tokens), p.muted);
                });
                ui.end_row();
            });
        ui.add_space(2.0);
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(tr!("borailis-panel-model")).size(12.0).color(p.ink));
            widgets::radio_value(ui, p, &mut d.model, String::new(), tr!("borailis-panel-model-default"));
            for (id, name) in MODELS {
                widgets::radio_value(ui, p, &mut d.model, id.to_owned(), name);
            }
            // one written in the file by hand
            if !base.model.is_empty() && !MODELS.iter().any(|(id, _)| *id == base.model) {
                widgets::radio_value(ui, p, &mut d.model, base.model.clone(), base.model.as_str());
            }
        });
        if d.usd_per_day > 0.0 {
            let month = format!("{:.0}", d.usd_per_day * 30.0);
            small(ui, tr!("borailis-panel-month-at-limit", usd = month), p.muted);
        } else {
            small(ui, tr!("borailis-panel-no-usd-limit"), p.warn);
        }
        if base != d {
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                let idle = view.busy.is_none();
                if widgets::action_button_if(ui, p, "", tr!("common-save"), ActionKind::Primary, BUTTON, idle).clicked() && idle {
                    out.push(Action::Save(d.clone()));
                }
                if widgets::action_button(ui, p, "", tr!("common-cancel"), ActionKind::Flat, BUTTON).clicked() {
                    *d = base.clone();
                }
            });
            small(ui, tr!("borailis-panel-save-when", name = s.config.name.as_str()), p.muted);
        }
    }

    fn agent(&mut self, ui: &mut egui::Ui, p: &Palette, view: &View, s: &Snapshot, out: &mut Vec<Action>) {
        let name = s.config.name.as_str();
        widgets::section_header(ui, p, "message-chatbot-filled", name);
        let body = s.body.as_ref().filter(|_| view.settings.nanite_systems);
        if let Some(b) = body {
            if !b.persona.is_empty() {
                small(ui, tr!("borailis-panel-persona", persona = b.persona.as_str()), p.ink);
            }
            let bars = [
                (
                    "borailis_battery",
                    b.battery,
                    if b.charging {
                        tr!("borailis-panel-battery-charging")
                    } else {
                        tr!("borailis-panel-battery")
                    },
                ),
                ("borailis_health", b.health, tr!("borailis-panel-health")),
            ];
            for (id, value, label) in bars {
                if let Some(v) = value {
                    let tint = (v < 0.2).then_some(p.warn);
                    // "{}" becomes the percentage shown
                    widgets::progress(ui, p, id, v, ui.available_width(), &format!("{label} {{}}"), tint);
                }
            }
            ui.add_space(4.0);
        }
        if widgets::action_button(ui, p, "bulb-filled", tr!("borailis-panel-mind"), ActionKind::Flat, BUTTON).clicked() {
            out.push(Action::Mind);
        }
        ui.add_space(4.0);
        for n in &s.notes {
            let who = if n.mine { tr!("borailis-panel-you") } else { name };
            let color = if n.mine { p.muted } else { p.ink };
            small(ui, format!("{}  {who}: {}", clock(n.t), n.text), color);
        }
        ui.add_space(4.0);
        let hint = tr!("borailis-panel-note-hint", name = name);
        widgets::text_field(ui, true, &mut self.note, |b, ui| {
            egui::TextEdit::multiline(b)
                .id_salt("borailis_note")
                .hint_text(hint)
                .char_limit(4000)
                .desired_rows(2)
                .desired_width(ui.available_width())
        });
        ui.horizontal(|ui| {
            let ready = view.busy.is_none() && !self.note.trim().is_empty();
            if widgets::action_button_if(ui, p, "send-filled", tr!("common-send"), ActionKind::Flat, BUTTON, ready).clicked() && ready {
                out.push(Action::Note(self.note.trim().to_owned()));
            }
            small(ui, tr!("borailis-panel-note-when", name = name), p.muted);
        });
        for (id, title, lines) in [
            ("borailis_session", tr!("borailis-panel-activity"), &s.session_log),
            ("borailis_keeper", tr!("borailis-panel-keeper-log"), &s.keeper_log),
        ] {
            widgets::collapsing(ui, p, id, title, false, |ui| {
                egui::ScrollArea::vertical()
                    .id_salt(id)
                    .max_height(180.0)
                    .stick_to_bottom(true)
                    .show(ui, |ui| {
                        if lines.is_empty() {
                            small(ui, tr!("borailis-panel-nothing-yet"), p.muted);
                        }
                        for l in lines {
                            ui.add(egui::Label::new(RichText::new(l).size(11.0).color(p.muted)).wrap());
                        }
                    });
            });
        }
    }

    fn safety(&self, ui: &mut egui::Ui, p: &Palette, view: &View, s: Option<&Snapshot>, out: &mut Vec<Action>) {
        widgets::section_header(ui, p, "shield-filled", tr!("borailis-panel-safety"));
        let set = view.settings;
        for (switch, on, label) in [
            (Switch::Enabled, set.enabled, tr!("borailis-panel-enabled")),
            (Switch::Scripted, set.scripted_agent_confirmed, tr!("borailis-panel-scripted")),
            (Switch::Currency, set.allow_currency_buy, tr!("borailis-panel-currency")),
            (Switch::Land, set.allow_land_buy, tr!("borailis-panel-land")),
        ] {
            let mut v = on;
            if widgets::switch_labeled_wrapped(ui, p, &mut v, RichText::new(label).size(12.0)).changed() && v != on {
                out.push(Action::Set(switch, v));
            }
        }
        let name = s.map_or("…", |s| s.config.name.as_str());
        let mut v = set.auto_login;
        let label = RichText::new(tr!("borailis-panel-login", name = name)).size(12.0);
        let ready = set.enabled && s.is_some() && view.busy.is_none();
        let tip = tr!("borailis-panel-login-tip", name = name);
        let r = ui
            .add_enabled_ui(ready, |ui| widgets::switch_labeled_wrapped(ui, p, &mut v, label))
            .inner;
        if r.on_hover_text(tip).changed() && v != set.auto_login {
            out.push(Action::Set(Switch::Login, v));
        }
        if set.auto_login && set.login_held {
            small(ui, tr!("borailis-panel-login-held", name = name), p.warn);
        }
        let mut v = set.nanite_systems;
        let label = RichText::new(tr!("borailis-panel-robot")).size(12.0);
        let r = widgets::switch_labeled_wrapped(ui, p, &mut v, label);
        if r.on_hover_text(tr!("borailis-panel-robot-tip", name = name)).changed() && v != set.nanite_systems {
            out.push(Action::Set(Switch::Robot, v));
        }
        let silent = s.is_some_and(|s| s.body.as_ref().is_none_or(|b| b.battery.is_none() && b.health.is_none()));
        if set.nanite_systems && silent {
            small(ui, tr!("borailis-panel-robot-silent"), p.muted);
        }
        if view.linked {
            let mut v = view.spectating;
            let label = RichText::new(tr!("borailis-panel-spectator")).size(12.0);
            if widgets::switch_labeled_wrapped(ui, p, &mut v, label).changed() && v != view.spectating {
                out.push(Action::Spectator(v));
            }
        }
        if let Some(s) = s {
            let cap = s.config.messages_per_day.min(i64::from(set.max_messages_per_day));
            small(ui, tr!("borailis-panel-messages", count = cap), p.muted);
            if !s.config.allow.is_empty() {
                small(ui, tr!("borailis-panel-allow", list = s.config.allow.join(", ")), p.muted);
            }
        }
    }

    /// Where the agent lives: another agent is another folder.
    fn install(&mut self, ui: &mut egui::Ui, p: &Palette, view: &View, s: Option<&Snapshot>, out: &mut Vec<Action>) {
        let missing = matches!(view.status, Some(Err(_)));
        widgets::collapsing(ui, p, "borailis_install", tr!("borailis-panel-install"), missing, |ui| {
            if let Some(s) = s {
                let folder = s.agent_folder.display().to_string();
                small(ui, tr!("borailis-panel-memory", folder = folder), p.muted);
            }
            let used = s.is_some_and(|s| s.keeper || s.daemon) || view.linked || view.busy.is_some();
            let shown = self.home.get_or_insert_with(|| view.home.display().to_string());
            small(ui, tr!("borailis-panel-folder"), p.ink);
            widgets::text_field(ui, !used, shown, |b, ui| {
                egui::TextEdit::singleline(b)
                    .id_salt("borailis_home")
                    .desired_width(ui.available_width())
            });
            if used {
                small(ui, tr!("borailis-panel-folder-used"), p.muted);
            } else if Path::new(shown.trim()) != view.home
                && widgets::action_button(ui, p, "folder-filled", tr!("borailis-panel-folder-use"), ActionKind::Flat, BUTTON).clicked()
            {
                let typed = Some(PathBuf::from(shown.trim())).filter(|h| h.is_absolute());
                out.push(Action::Home(typed));
                self.home = None;
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use borailis_bridge::control::config;
    use borailis_bridge::control::status::Spent;

    fn snapshot(phase: Phase) -> Snapshot {
        Snapshot {
            config: config::read("[agent]\nname = \"Test Resident\"\n[keeper]\nusd_per_day = 30.0\n").expect("toml"),
            keeper: !matches!(phase, Phase::Off | Phase::DaemonOnly),
            daemon: phase != Phase::Off,
            phase,
            spent: Spent::default(),
            session: None,
            notes: Vec::new(),
            body: Some(Default::default()),
            agent_folder: "/a".into(),
            data: "/d".into(),
            keeper_log: Vec::new(),
            session_log: vec!["a line".into()],
            mind: Default::default(),
        }
    }

    fn view<'a>(status: &'a Result<Snapshot, Problem>, settings: &'a BridgeSettings) -> View<'a> {
        View {
            status: Some(status),
            linked: false,
            in_world: false,
            waiting_login: false,
            busy: None,
            error: None,
            settings,
            spectating: false,
            home: Path::new("/h"),
        }
    }

    fn draw(panel: &mut Panel, view: &View) -> Vec<Action> {
        let ctx = egui::Context::default();
        let p = crate::theme::Theme::default().palette();
        let mut out = Vec::new();
        for _ in 0..3 {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 900.0))),
                ..Default::default()
            };
            let mut output = ctx.run_ui(input, |ui| {
                let mut open = true;
                out.extend(panel.show(ui.ctx(), &p, &mut open, view));
            });
            output.textures_delta.clear();
        }
        out
    }

    #[test]
    fn every_state_draws_and_asks_nothing_by_itself() {
        let settings = BridgeSettings::default();
        for phase in [
            Phase::Off,
            Phase::DaemonOnly,
            Phase::Stopping,
            Phase::WindingDown {
                why: "x".into(),
                until: Some(1.0),
            },
            Phase::Awake {
                working: true,
                quiet_s: 0.0,
            },
            Phase::Awake {
                working: true,
                quiet_s: 5000.0,
            },
            Phase::Stuck { why: "x".into() },
            Phase::Limited {
                why: "x".into(),
                until: 1.0,
            },
            Phase::Napping { until: 1.0 },
            Phase::Waiting {
                why: "x".into(),
                next: None,
            },
        ] {
            let status = Ok(snapshot(phase));
            for nanite_systems in [false, true] {
                let settings = BridgeSettings {
                    nanite_systems,
                    ..settings.clone()
                };
                assert!(draw(&mut Panel::default(), &view(&status, &settings)).is_empty());
            }
        }
        for problem in [Problem::NoInstall, Problem::NoPython, Problem::Unreadable("x".into())] {
            assert!(draw(&mut Panel::default(), &view(&Err(problem), &settings)).is_empty());
        }
    }

    #[test]
    fn an_edit_survives_a_new_status_and_a_save_takes_the_files() {
        let settings = BridgeSettings::default();
        let status = Ok(snapshot(Phase::Off));
        let mut panel = Panel::default();
        draw(&mut panel, &view(&status, &settings));
        panel.draft.as_mut().expect("draft").1.usd_per_day = 3.3;
        draw(&mut panel, &view(&status, &settings));
        assert_eq!(panel.draft.as_ref().expect("draft").1.usd_per_day, 3.3);
        panel.saved();
        draw(&mut panel, &view(&status, &settings));
        assert_eq!(panel.draft.as_ref().expect("draft").1.usd_per_day, 30.0);
    }
}
