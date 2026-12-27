//! `--autologin`: Ibasho opened this window for its agent (`ibasho up`) and
//! wants its avatar logged in. Done only when the person turned "may log
//! itself in" on in the control panel, only for the avatar Ibasho is set up
//! for, and only with the password they had BorAIlis remember by hand:
//! neither the agent nor Ibasho ever has it. A refusal that needs the person
//! (password, code, terms) holds every later try until they have logged in
//! themselves.

use super::super::external_links::apply_grid;
use super::super::{App, Screen};
use super::AgentBridge;
use aurora_net::NetEvent;
use borailis_bridge::control::{Ibasho, same_avatar};
use borailis_bridge::settings::{self, BridgeSettings, Paths};
use std::sync::atomic::{AtomicBool, Ordering};

/// `--autologin` was given (mod.rs `cli_arg`).
static ASKED: AtomicBool = AtomicBool::new(false);

pub(super) fn ask() {
    ASKED.store(true, Ordering::Relaxed);
}

#[derive(Default)]
pub(super) struct Login {
    /// The window's one try was made, or refused.
    decided: bool,
    /// The login under way or in world is that try's.
    ours: bool,
    /// The grid's refusal, and whether only the person can settle it.
    refused: Option<(String, bool)>,
    /// The avatar that just logged in.
    entered: Option<String>,
}

/// Why the window stays at its login screen.
#[derive(Debug, PartialEq, Eq)]
enum No {
    Off,
    Held,
    Unknown,
    GridMissing,
}

/// The saved account to log in: the install's own avatar on this grid, with
/// its password remembered.
fn choose<'a>(
    s: &BridgeSettings,
    avatar: &str,
    uri: &str,
    accounts: impl IntoIterator<Item = (&'a str, &'a str, bool)>,
) -> Result<String, No> {
    if !(s.enabled && s.auto_login) {
        return Err(No::Off);
    }
    if s.login_held {
        return Err(No::Held);
    }
    accounts
        .into_iter()
        .find(|(name, at, remembered)| *remembered && at.trim() == uri && same_avatar(avatar, name))
        .map(|(name, ..)| name.trim().to_owned())
        .ok_or(No::Unknown)
}

/// Another window of this same program: the avatar may be in world there,
/// and a second login would throw it out.
fn another_window() -> bool {
    use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};
    let (Ok(exe), me) = (std::env::current_exe(), std::process::id()) else {
        return false;
    };
    let mut s = System::new();
    let what = ProcessRefreshKind::nothing()
        .with_exe(UpdateKind::Always)
        .with_cmd(UpdateKind::Always)
        .without_tasks();
    s.refresh_processes_specifics(ProcessesToUpdate::All, true, what);
    s.processes().iter().any(|(pid, p)| {
        pid.as_u32() != me
            && p.parent().is_none_or(|parent| parent.as_u32() != me)
            && p.exe() == Some(exe.as_path())
            // the control window of a viewer that is gone
            && !p.cmd().iter().any(|a| a == super::popout::ARG)
    })
}

impl AgentBridge {
    /// The login's answers (observe.rs), linked or not: a login by hand
    /// ends the hold too.
    pub(super) fn observe_login(&mut self, ev: &NetEvent) {
        match ev {
            NetEvent::LoggedIn(l) => self.login.entered = Some(format!("{} {}", l.first_name, l.last_name)),
            NetEvent::LoginFailed {
                error,
                mfa_required,
                tos_required,
                critical_required,
                bad_credentials,
                next_server,
                unencrypted_server,
                ..
            } => {
                let person = *mfa_required
                    || *tos_required
                    || *critical_required
                    || *bad_credentials
                    || next_server.is_some()
                    || unencrypted_server.is_some();
                self.login.refused = Some((error.clone(), person));
            }
            _ => {}
        }
    }
}

impl App {
    /// Once a frame, before the panel's work.
    pub(super) fn borailis_login(&mut self) {
        if let Some((why, person)) = self.agent_bridge.login.refused.take()
            && std::mem::take(&mut self.agent_bridge.login.ours)
        {
            // worded as the line Ibasho looks for in the viewer's output
            // (lifecycle.py login_failure), to tell the agent the reason
            let why = why.split_whitespace().collect::<Vec<_>>().join(" ");
            let why = if why.is_empty() {
                "the grid needs the person's answer"
            } else {
                why.as_str()
            };
            log::warn!("agent bridge: Login failed. getResponse(): {why}");
            if person {
                self.borailis_change_settings(|s| s.login_held = true);
            }
        }
        if let Some(name) = self.agent_bridge.login.entered.take() {
            self.borailis_logged_in(&name);
        }
        if self.agent_bridge.login.decided || !ASKED.load(Ordering::Relaxed) {
            return;
        }
        if !matches!(self.screen, Screen::Login) {
            // the demo starts in world
            self.agent_bridge.login.decided = true;
            self.agent_bridge.control.load();
            self.agent_bridge.control.sidecar_due = true;
            return;
        }
        if !self.login_form.accounts_loaded {
            return;
        }
        self.agent_bridge.login.decided = true;
        if self.login_form.busy {
            return;
        }
        match self.borailis_account() {
            Ok(_) if another_window() => {
                log::warn!("agent bridge: --autologin: another BorAIlis window is open; not logging in");
            }
            Ok(username) => {
                log::info!("agent bridge: --autologin: logging the agent's avatar in");
                self.agent_bridge.login.ours = true;
                // (a lone name is "Name Resident": the user name as saved)
                self.external.ask_login(crate::cli::Login {
                    first: username,
                    last: "Resident".to_owned(),
                });
            }
            Err(no) => log::warn!(
                "agent bridge: --autologin: {}; the person logs in by hand",
                match no {
                    No::Off => "the person hasn't allowed it in the control panel",
                    No::Held => "the last login needed the person",
                    No::GridMissing => "Ibasho's grid isn't in this viewer's list",
                    No::Unknown => "no remembered password for this avatar on this grid",
                }
            ),
        }
    }

    fn borailis_account(&self) -> Result<String, No> {
        // (left as it is, the login would go to the grid chosen last)
        if let Some(crate::cli::Grid::Named(name)) = &crate::cli::get().grid {
            let is = |n: &str| n.eq_ignore_ascii_case(name);
            if !self.demo && !self.settings.grids.iter().any(|g| is(&g.name) || is(&g.nickname)) {
                return Err(No::GridMissing);
            }
        }
        let s: BridgeSettings = Paths::system().map(|p| settings::load(&p.settings)).unwrap_or_default();
        let avatar = Ibasho::at(s.ibasho_home.as_deref())
            .and_then(|i| i.read_config().ok())
            .map(|c| c.avatar)
            .unwrap_or_default();
        let mut on = self.settings.clone();
        apply_grid(&mut on);
        let accounts = self
            .login_form
            .accounts
            .iter()
            .map(|a| (a.username.as_str(), a.uri.as_str(), a.remember_password));
        choose(&s, &avatar, on.login_uri().trim(), accounts)
    }

    /// An avatar is in world: the hold is over when it is the agent's, and a
    /// robot opened by Ibasho gets its sidecar, as after the panel's Start.
    fn borailis_logged_in(&mut self, name: &str) {
        let c = &mut self.agent_bridge.control;
        c.load();
        let held = c.settings.as_ref().is_some_and(|s| s.login_held);
        let avatar = c.ibasho().and_then(|i| i.read_config().ok()).map(|c| c.avatar);
        if held && avatar.is_some_and(|a| same_avatar(&a, name)) {
            self.borailis_change_settings(|s| s.login_held = false);
        }
        self.agent_bridge.control.sidecar_due = std::mem::take(&mut self.agent_bridge.login.ours);
    }

    /// A login is being prepared or answered: the login screen isn't
    /// waiting for anybody.
    pub(super) fn borailis_login_state(&self) -> &'static str {
        let f = &self.login_form;
        if f.busy || self.relogin_waiting() {
            return "STATE_LOGIN_AUTH_INIT";
        }
        let undecided = ASKED.load(Ordering::Relaxed) && !self.agent_bridge.login.decided;
        let coming = self.external.login_pending() || (f.auto_login.is_some() && !f.auto_login_refused);
        if undecided || coming {
            "STATE_LOGIN_SHOW"
        } else {
            "STATE_LOGIN_WAIT"
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_installs_avatar_with_a_remembered_password_when_allowed() {
        let on = BridgeSettings {
            enabled: true,
            auto_login: true,
            ..Default::default()
        };
        let here = "https://grid.example/";
        let all = [
            ("Other Resident", here, true),
            ("Test Resident", "https://elsewhere.example/", true),
            ("test", here, true),
        ];
        assert_eq!(choose(&on, "Test Resident", here, all), Ok("test".to_owned()));
        assert_eq!(choose(&on, "Test Resident", here, all[..2].to_vec()), Err(No::Unknown));
        assert_eq!(choose(&on, "", here, all), Err(No::Unknown));
        assert_eq!(choose(&on, "Test", here, [("test", here, false)]), Err(No::Unknown));
        assert_eq!(choose(&BridgeSettings::default(), "Test", here, all), Err(No::Off));
        let bridge_off = BridgeSettings {
            enabled: false,
            ..on.clone()
        };
        assert_eq!(choose(&bridge_off, "Test", here, all), Err(No::Off));
        let held = BridgeSettings { login_held: true, ..on };
        assert_eq!(choose(&held, "Test", here, all), Err(No::Held));
    }
}
