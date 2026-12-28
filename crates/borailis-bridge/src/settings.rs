//! The bridge's own settings and state, in BorAIlis's own folders, apart
//! from Aurora's (decided: separate data folders). Only the person changes
//! the settings (Preferences); the bridge can lower the message cap, and
//! the viewer writes the state (the message count).

use crate::counters::MessageCounter;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// Linden Lab allows 5,000 a day for all of one owner's scripted agents;
/// Ibasho's default leaves room.
pub const DEFAULT_MESSAGE_CAP: u32 = 3000;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct BridgeSettings {
    /// "Allow an agent to drive this viewer": with it off, `--leap` starts
    /// nothing.
    pub enabled: bool,
    /// The person's word that the account is flagged as a scripted agent,
    /// needed on Linden Lab grids.
    pub scripted_agent_confirmed: bool,
    pub max_messages_per_day: u32,
    /// Buying L$ with real money and buying land: off until the person
    /// turns each on (they reach past the L$ balance).
    pub allow_currency_buy: bool,
    pub allow_land_buy: bool,
    /// The real mouse and keyboard don't reach the viewer (a saved toggle).
    pub spectator: bool,
    /// The folders the agent's pictures may be written to (the sandbox):
    /// empty = BorAIlis's own `agent/shots`. Only the person sets them.
    pub shots_dirs: Vec<PathBuf>,
    /// The folders uploads are read from, their subfolders included: empty
    /// = BorAIlis's own `agent/uploads`. Only the person sets them.
    pub upload_dirs: Vec<PathBuf>,
    /// Ibasho's folder (the one with config.toml), for the control panel:
    /// none = `~/Ibasho`. Another agent is another folder. Only the person
    /// sets it: the panel starts the Python found there.
    pub ibasho_home: Option<PathBuf>,
    /// A window Ibasho opens for its agent logs the agent's own avatar in,
    /// with the password the person had remembered. Off until they turn it
    /// on.
    pub auto_login: bool,
    /// The last such login needed the person (password, code, terms): none
    /// is tried again before they have logged in by hand.
    pub login_held: bool,
    /// The avatar is a Nanite Systems robot: its sidecar runs with the agent
    /// (contrib/nanite-systems). Off until the person turns it on.
    pub nanite_systems: bool,
}

impl Default for BridgeSettings {
    fn default() -> Self {
        BridgeSettings {
            enabled: false,
            scripted_agent_confirmed: false,
            max_messages_per_day: DEFAULT_MESSAGE_CAP,
            allow_currency_buy: false,
            allow_land_buy: false,
            spectator: false,
            shots_dirs: Vec::new(),
            upload_dirs: Vec::new(),
            ibasho_home: None,
            auto_login: false,
            login_held: false,
            nanite_systems: false,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct BridgeState {
    pub messages: MessageCounter,
}

/// Where BorAIlis keeps the bridge's files: its own application folders,
/// never Aurora's (`org/Aurora/AuroraViewer`).
#[derive(Debug, Clone)]
pub struct Paths {
    pub settings: PathBuf,
    pub state: PathBuf,
    /// The agent's sandbox (docs/agent-bridge-plan.md §5.1).
    pub agent: PathBuf,
}

impl Paths {
    /// The sandbox's folders for pictures: the person's, else our own.
    pub fn shots_dirs(&self, settings: &BridgeSettings) -> Vec<PathBuf> {
        if settings.shots_dirs.is_empty() {
            vec![self.agent.join("shots")]
        } else {
            settings.shots_dirs.clone()
        }
    }

    /// The folders an upload may be read from: the person's, else our own.
    pub fn upload_dirs(&self, settings: &BridgeSettings) -> Vec<PathBuf> {
        if settings.upload_dirs.is_empty() {
            vec![self.agent.join("uploads")]
        } else {
            settings.upload_dirs.clone()
        }
    }

    /// `BORAILIS_HOME` (tests, demos): every file under that folder
    /// instead, so a test run never touches the person's own settings.
    pub fn system() -> Option<Paths> {
        if let Some(home) = std::env::var_os("BORAILIS_HOME").filter(|h| !h.is_empty()) {
            let home = PathBuf::from(home);
            return Some(Paths::under(&home.join("config"), &home.join("data")));
        }
        let dirs = directories::ProjectDirs::from("org", "BorAIlis", "BorAIlis")?;
        Some(Paths::under(dirs.config_dir(), dirs.data_local_dir()))
    }

    pub fn under(config: &Path, data: &Path) -> Paths {
        Paths {
            settings: config.join("agent-bridge.json"),
            state: data.join("agent-bridge-state.json"),
            agent: data.join("agent"),
        }
    }
}

/// A JSON file, or the default when it is missing or unreadable (logged).
pub fn load<T: Default + for<'de> Deserialize<'de>>(path: &Path) -> T {
    match std::fs::read(path) {
        Ok(bytes) => serde_json::from_slice(&bytes).unwrap_or_else(|e| {
            log::warn!("agent bridge: {} unreadable ({e}); using defaults", path.display());
            T::default()
        }),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => T::default(),
        Err(e) => {
            log::warn!("agent bridge: {} unreadable ({e}); using defaults", path.display());
            T::default()
        }
    }
}

/// Written whole: a temporary file beside it, then renamed over it.
pub fn save<T: Serialize>(path: &Path, value: &T) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let bytes = serde_json::to_vec_pretty(value).map_err(std::io::Error::other)?;
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, bytes)?;
    std::fs::rename(&tmp, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_off_and_missing_fields_take_them() {
        let s = BridgeSettings::default();
        assert!(!s.enabled && !s.allow_currency_buy && !s.allow_land_buy && !s.spectator && !s.auto_login);
        assert!(!s.nanite_systems);
        let partial: BridgeSettings = serde_json::from_str(r#"{"enabled": true}"#).expect("json");
        assert!(partial.enabled);
        assert_eq!(partial.max_messages_per_day, DEFAULT_MESSAGE_CAP);
    }

    #[test]
    fn save_then_load_round_trips_and_garbage_gives_defaults() {
        let dir = std::env::temp_dir().join(format!("borailis-settings-{}", uuid::Uuid::new_v4()));
        let p = Paths::under(&dir.join("c"), &dir.join("d"));
        let s = BridgeSettings {
            enabled: true,
            ..Default::default()
        };
        save(&p.settings, &s).expect("saved");
        assert_eq!(load::<BridgeSettings>(&p.settings), s);
        std::fs::write(&p.settings, b"{not json").expect("write");
        assert_eq!(load::<BridgeSettings>(&p.settings), BridgeSettings::default());
        assert_eq!(load::<BridgeState>(&p.state), BridgeState::default());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_folders_are_borailis_own() {
        if let Some(p) = Paths::system() {
            let s = p.settings.to_string_lossy().to_lowercase();
            assert!(s.contains("borailis"), "{s}");
            assert!(!s.contains("auroraviewer"), "{s}");
        }
    }
}
