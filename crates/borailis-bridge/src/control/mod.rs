//! The control panel's side of Ibasho: where its install is, starting and
//! stopping its daemon and keeper, what they report, and the settings the
//! panel changes. The panel runs Ibasho, it doesn't replace it: everything
//! goes through Ibasho's own commands and functions (`helper.py`), and the
//! agent's memory stays the files it is.
//!
//! Only the person's clicks in the panel reach this module. No op leads
//! here (`ops`, `registry`), so an agent can neither start programs nor
//! raise its own limits. Everything here blocks: callers run it off the
//! viewer's thread.

pub mod config;
pub mod mind;
pub mod status;

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

const HELPER: &str = include_str!("helper.py");
const SIDECAR_RUN: &str = include_str!("sidecar_run.py");
/// The Nanite Systems sidecar, written out by [`Ibasho::sidecar`].
const NS_SIDECAR: &str = include_str!("../../../../contrib/nanite-systems/ns_sidecar.py");
pub const SIDECAR_NAME: &str = "ns_sidecar.py";

/// Variables of the person's shell that would point Ibasho elsewhere, or
/// make it take the person for the agent (`IBASHO_SESSION`).
const ENV_DROPPED: [&str; 9] = [
    "IBASHO_SESSION",
    "IBASHO_HOME",
    "IBASHO_CONFIG",
    "IBASHO_LEAP_PORT",
    "IBASHO_LEAP_TOKEN",
    "IBASHO_STUB_LOG",
    "PYTHONPATH",
    "PYTHONHOME",
    "PYTHONSTARTUP",
];

/// One Ibasho install: one avatar, one agent and its memory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ibasho {
    pub home: PathBuf,
}

/// What the viewer's `--leap` child needs to reach the daemon. `proof`
/// stays out of the log: no `Debug`.
pub struct LinkSpec {
    program: PathBuf,
    stub: PathBuf,
    port: u16,
    proof: String,
    log: String,
}

impl LinkSpec {
    pub fn command(&self) -> Command {
        let mut c = Command::new(&self.program);
        c.arg(&self.stub)
            .env("IBASHO_LEAP_PORT", self.port.to_string())
            .env("IBASHO_LEAP_TOKEN", &self.proof)
            .env("IBASHO_STUB_LOG", &self.log);
        c
    }
}

/// The Nanite Systems sidecar while it runs: it ends with this value.
pub struct Sidecar(Child);

impl Sidecar {
    pub fn running(&mut self) -> bool {
        matches!(self.0.try_wait(), Ok(None))
    }
}

impl Drop for Sidecar {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

impl Ibasho {
    /// The folder the person chose, else `~/Ibasho`.
    pub fn at(home: Option<&Path>) -> Option<Ibasho> {
        let home = match home {
            Some(h) => h.to_path_buf(),
            None => directories::UserDirs::new()?.home_dir().join("Ibasho"),
        };
        Some(Ibasho { home })
    }

    pub fn config(&self) -> PathBuf {
        self.home.join("config.toml")
    }

    /// The Python of the install's own environment (`venv`).
    pub fn python(&self) -> PathBuf {
        if cfg!(windows) {
            self.home.join("venv").join("Scripts").join("python.exe")
        } else {
            self.home.join("venv").join("bin").join("python")
        }
    }

    /// `-I`: neither the working folder nor the environment can put another
    /// `ibasho` in front of the installed one.
    fn command(&self) -> Command {
        let mut c = Command::new(self.python());
        c.arg("-I").current_dir(&self.home).stdin(Stdio::null());
        for v in ENV_DROPPED {
            c.env_remove(v);
        }
        crate::link::no_console(&mut c);
        c
    }

    fn helper(&self, what: &str, config: &Path) -> Result<serde_json::Value, String> {
        let out = self
            .command()
            .args(["-c", HELPER, what])
            .arg(config)
            .output()
            .map_err(|e| format!("{}: {e}", self.python().display()))?;
        let text = String::from_utf8_lossy(&out.stdout);
        let answer = text
            .lines()
            .rev()
            .find_map(|l| serde_json::from_str::<serde_json::Value>(l).ok().filter(|v| v.is_object()));
        match answer {
            Some(v) => match v.get("error").and_then(|e| e.as_str()) {
                Some(e) => Err(e.to_owned()),
                None => Ok(v),
            },
            None => Err(last_line(&out.stderr).unwrap_or_else(|| "Ibasho gave no answer".to_owned())),
        }
    }

    /// One of the person's `ibasho` commands.
    fn ibasho(&self, args: &[&str]) -> Result<String, String> {
        let out = self
            .command()
            .args(["-m", "ibasho", "--config"])
            .arg(self.config())
            .args(args)
            .output()
            .map_err(|e| format!("{}: {e}", self.python().display()))?;
        if out.status.success() {
            Ok(String::from_utf8_lossy(&out.stdout).trim().to_owned())
        } else {
            let e = last_line(&out.stderr).or_else(|| last_line(&out.stdout));
            Err(e.map_or_else(
                || "Ibasho gave no answer".to_owned(),
                |e| e.trim_start_matches("error: ").to_owned(),
            ))
        }
    }

    /// The daemon, started if it isn't running (up to 20 s), and what the
    /// link needs. No session of the agent starts here: this costs nothing.
    pub fn start_daemon(&self) -> Result<LinkSpec, String> {
        let v = self.helper("start", &self.config())?;
        let text = |k: &str| v.get(k).and_then(|x| x.as_str()).map(str::to_owned);
        let port = v.get("port").and_then(|p| p.as_u64()).and_then(|p| u16::try_from(p).ok());
        match (text("stub"), port, text("proof"), text("log")) {
            (Some(stub), Some(port), Some(proof), Some(log)) => Ok(LinkSpec {
                program: self.python(),
                stub: stub.into(),
                port,
                proof,
                log,
            }),
            _ => Err("Ibasho gave no answer".to_owned()),
        }
    }

    pub fn stop_daemon(&self) -> Result<(), String> {
        self.helper("stop", &self.config()).map(drop)
    }

    /// The keeper in the background: it wakes the agent. Up to 90 s.
    pub fn start_keeper(&self) -> Result<(), String> {
        self.ibasho(&["keeper", "start"]).map(drop)
    }

    /// The agent gets its minutes to wrap up, unless `now`; then the keeper
    /// logs the avatar out, closes the viewer and stops the daemon.
    pub fn stop_keeper(&self, now: bool) -> Result<(), String> {
        let args: &[&str] = if now { &["keeper", "stop", "--now"] } else { &["keeper", "stop"] };
        self.ibasho(args).map(drop)
    }

    /// End the agent's nap.
    pub fn wake(&self) -> Result<(), String> {
        self.ibasho(&["keeper", "wake"]).map(drop)
    }

    /// Clear a pause after crashes, or a wait for the plan's limit.
    pub fn resume(&self) -> Result<(), String> {
        self.ibasho(&["keeper", "resume"]).map(drop)
    }

    /// A note from the person to the agent.
    pub fn note(&self, text: &str) -> Result<(), String> {
        self.ibasho(&["notes", "--", text]).map(drop)
    }

    /// Change the keeper's settings.
    pub fn save(&self, edit: &config::KeeperEdit) -> Result<(), String> {
        self.change_config(|text| config::edited(text, edit))
    }

    /// Change config.toml: a copy is checked by Ibasho itself first, and
    /// only then takes the file's place, comments kept.
    fn change_config(&self, change: impl FnOnce(&str) -> Result<String, String>) -> Result<(), String> {
        let path = std::fs::canonicalize(self.config()).map_err(|e| format!("config.toml: {e}"))?;
        let text = std::fs::read_to_string(&path).map_err(|e| format!("config.toml: {e}"))?;
        let new = change(&text)?;
        // beside the file: the folders in it are relative to it
        let tmp = path.with_file_name("config.borailis.tmp.toml");
        let done = (|| {
            write_like(&tmp, &new, &path).map_err(|e| format!("{}: {e}", tmp.display()))?;
            self.helper("check", &tmp)?;
            std::fs::rename(&tmp, &path).map_err(|e| format!("config.toml: {e}"))
        })();
        if done.is_err() {
            let _ = std::fs::remove_file(&tmp);
        }
        done
    }

    pub fn read_config(&self) -> Result<config::Config, String> {
        let text = std::fs::read_to_string(self.config()).map_err(|e| format!("config.toml: {e}"))?;
        config::read(&text)
    }

    /// Ibasho's data folder.
    pub fn data(&self, config: &config::Config) -> PathBuf {
        self.home.join(config.data_dir.as_deref().unwrap_or("data"))
    }

    /// Let `ibasho up` open this BorAIlis (`exe`): Ibasho's settings name
    /// it, and where Ibasho looks for the login of a viewer with a folder of
    /// its own, a note says that BorAIlis keeps it.
    pub fn use_viewer(&self, exe: &Path) -> Result<(), String> {
        if !startable(exe) {
            return Err(format!(
                "Ibasho can't start {}: on this system the program must be in a folder named \"bin\"",
                exe.display()
            ));
        }
        let exe = exe.to_str().ok_or("the viewer's path can't be written in config.toml")?;
        self.change_config(|text| config::with_viewer(text, exe))?;
        match self.login_note()? {
            Some(note) if !note.exists() => note
                .parent()
                .map_or(Ok(()), std::fs::create_dir_all)
                .and_then(|()| std::fs::write(&note, LOGIN_NOTE))
                .map_err(|e| format!("{}: {e}", note.display())),
            _ => Ok(()),
        }
    }

    /// The agent may no longer log itself in: Ibasho says so at once
    /// instead of opening a window for nothing. Only our own note goes.
    pub fn forget_viewer_login(&self) -> Result<(), String> {
        match self.login_note()? {
            Some(note) if std::fs::read(&note).is_ok_and(|b| b == LOGIN_NOTE.as_bytes()) => {
                std::fs::remove_file(&note).map_err(|e| format!("{}: {e}", note.display()))
            }
            _ => Ok(()),
        }
    }

    /// config.py `saved_login_file`, None when Ibasho doesn't look.
    fn login_note(&self) -> Result<Option<PathBuf>, String> {
        let dir = self.read_config()?.viewer_dir;
        Ok(dir.map(|d| self.home.join(d).join("user_settings").join("bin_conf.dat")))
    }

    /// The Nanite Systems sidecar (the robot's battery, health and
    /// personas), written to `dir` and started. It ends with the viewer.
    pub fn sidecar(&self, dir: &Path) -> Result<Sidecar, String> {
        let script = dir.join(SIDECAR_NAME);
        std::fs::create_dir_all(dir)
            .and_then(|()| std::fs::write(&script, NS_SIDECAR))
            .map_err(|e| format!("{}: {e}", script.display()))?;
        let child = self
            .command()
            .args(["-c", SIDECAR_RUN])
            .arg(&script)
            .arg("--config")
            .arg(self.config())
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| e.to_string())?;
        // `child.stdin` stays open inside it: closing it ends the sidecar
        Ok(Sidecar(child))
    }
}

const LOGIN_NOTE: &str = "BorAIlis keeps this avatar's login in the system's credential store. This file only tells Ibasho so.\n";

/// Ibasho takes a viewer on Windows as it is, elsewhere only one laid out
/// as `<folder>/bin/<program>` (launch.py `linux_viewer`).
fn startable(exe: &Path) -> bool {
    exe.is_file() && (cfg!(windows) || exe.parent().and_then(Path::file_name).is_some_and(|d| d == "bin"))
}

/// Written with the permissions of `like` (the config can be private).
fn write_like(path: &Path, text: &str, like: &Path) -> std::io::Result<()> {
    let _ = std::fs::remove_file(path);
    let mut f = std::fs::OpenOptions::new().write(true).create_new(true).open(path)?;
    f.set_permissions(std::fs::metadata(like)?.permissions())?;
    f.write_all(text.as_bytes())?;
    f.sync_all()
}

fn last_line(bytes: &[u8]) -> Option<String> {
    String::from_utf8_lossy(bytes)
        .lines()
        .rev()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .map(str::to_owned)
}

/// Whether the avatar in world is the one the install is for: Ibasho has
/// "First Last", "First Resident", "first.last" or a username. Without
/// this, starting the agent in a window logged in as someone else would
/// hand it that account.
pub fn same_avatar(configured: &str, in_world: &str) -> bool {
    fn key(name: &str) -> String {
        let words: Vec<String> = name
            .split(|c: char| c.is_whitespace() || c == '.' || c == '_')
            .filter(|w| !w.is_empty())
            .map(str::to_lowercase)
            .collect();
        match words.as_slice() {
            [first, last] if last == "resident" => first.clone(),
            _ => words.join(" "),
        }
    }
    let k = key(configured);
    !k.is_empty() && k == key(in_world)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_avatar_in_world_is_the_configured_one_or_not() {
        for (a, b) in [
            ("Test Resident", "test"),
            ("Test Resident", "Test Resident"),
            ("jo.example", "Jo Example"),
        ] {
            assert!(same_avatar(a, b), "{a} {b}");
        }
        for (a, b) in [("Test Resident", "Other Resident"), ("", ""), ("Jo Example", "Jo")] {
            assert!(!same_avatar(a, b), "{a} {b}");
        }
    }

    #[test]
    fn the_link_passes_the_proof_by_the_environment_only() {
        let spec = LinkSpec {
            program: "/x/python".into(),
            stub: "/a folder/stub.py".into(),
            port: 9263,
            proof: "p".into(),
            log: "l".into(),
        };
        let c = spec.command();
        let args: Vec<_> = c.get_args().collect();
        assert_eq!(args, ["/a folder/stub.py"]);
        assert!(c.get_envs().any(|(k, v)| k == "IBASHO_LEAP_TOKEN" && v == Some("p".as_ref())));
    }

    #[test]
    fn the_login_note_comes_and_goes_and_a_real_file_stays() {
        let home = std::env::temp_dir().join(format!("borailis-note-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(home.join("bin")).expect("dir");
        std::fs::write(home.join("config.toml"), "[viewer]\nuser_dir = \"v\"\n").expect("config");
        let i = Ibasho { home: home.clone() };
        let note = i.login_note().expect("config").expect("looked for");
        assert_eq!(note, home.join("v").join("user_settings").join("bin_conf.dat"));
        std::fs::create_dir_all(note.parent().expect("parent")).expect("dir");
        std::fs::write(&note, LOGIN_NOTE).expect("write");
        i.forget_viewer_login().expect("removed");
        assert!(!note.exists());
        std::fs::write(&note, "another viewer's").expect("write");
        i.forget_viewer_login().expect("left");
        assert!(note.exists());
        assert!(!startable(&home.join("bin").join("none")));
        std::fs::write(home.join("bin").join("x"), "").expect("write");
        assert!(startable(&home.join("bin").join("x")));
        std::fs::write(home.join("x"), "").expect("write");
        assert_eq!(startable(&home.join("x")), cfg!(windows));
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn a_missing_install_is_an_error() {
        let i = Ibasho {
            home: std::env::temp_dir().join("borailis-no-such-ibasho"),
        };
        assert!(i.start_daemon().is_err());
        assert!(i.save(&config::KeeperEdit::default()).is_err());
    }
}
