//! What Ibasho's keeper and daemon are doing, read from the files they
//! keep (keeper/store.py names them) and never written here. The files hold
//! text from elsewhere (the agent's words, a model's name): shown, never
//! acted on.

use super::Ibasho;
use super::config::{self, Config};
use super::mind::{self, Mind};
use chrono::{DateTime, Datelike, Local, TimeZone};
use serde_json::Value;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

/// status.json is written every few seconds: older, the keeper is gone.
const FRESH_S: f64 = 30.0;
const LOG_LINES: usize = 40;
const NOTES: usize = 6;

/// What the agent is up to, the most telling first.
#[derive(Debug, Clone, PartialEq)]
pub enum Phase {
    /// Neither the keeper nor the daemon runs.
    Off,
    /// The daemon runs, nobody wakes the agent.
    DaemonOnly,
    /// The person asked it to stop.
    Stopping,
    /// Finishing up before the session closes.
    WindingDown {
        why: String,
        until: Option<f64>,
    },
    /// In a session; `quiet_s` since its last sign of life.
    Awake {
        working: bool,
        quiet_s: f64,
    },
    /// Too many crashes: waits for the person.
    Stuck {
        why: String,
    },
    /// The plan's or the day's limit.
    Limited {
        why: String,
        until: f64,
    },
    Napping {
        until: f64,
    },
    /// No session, for the keeper's own reason.
    Waiting {
        why: String,
        next: Option<f64>,
    },
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Spent {
    pub usd: f64,
    pub hours: f64,
    pub sessions: i64,
    /// The month so far.
    pub month_usd: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Session {
    pub started: f64,
    pub context: i64,
    pub window: i64,
    pub turns: i64,
    pub model: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Note {
    pub t: f64,
    pub mine: bool,
    pub text: String,
    pub read: bool,
}

/// The Nanite Systems robot, from the sidecar's files; shown when the person
/// says the avatar is one (`BridgeSettings::nanite_systems`).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Body {
    pub battery: Option<f32>,
    pub health: Option<f32>,
    pub charging: bool,
    pub persona: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Snapshot {
    pub config: Config,
    pub keeper: bool,
    pub daemon: bool,
    pub phase: Phase,
    pub spent: Spent,
    pub session: Option<Session>,
    pub notes: Vec<Note>,
    /// None while there is nothing from a Nanite Systems robot.
    pub body: Option<Body>,
    pub agent_folder: PathBuf,
    /// Ibasho's data folder: its pictures and upload copies are in it.
    pub data: PathBuf,
    pub keeper_log: Vec<String>,
    pub session_log: Vec<String>,
    pub mind: Mind,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Problem {
    /// No config.toml in the folder.
    NoInstall,
    /// No Python environment in it.
    NoPython,
    Unreadable(String),
}

fn json(path: &Path) -> Value {
    std::fs::read(path)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or(Value::Null)
}

fn num(v: &Value, key: &str) -> Option<f64> {
    v.get(key).and_then(Value::as_f64).filter(|n| n.is_finite())
}

fn string(v: &Value, key: &str) -> String {
    v.get(key).and_then(Value::as_str).unwrap_or_default().to_owned()
}

/// The end of a text file, without reading all of a long one.
pub(super) fn tail_text(path: &Path) -> String {
    const MOST: u64 = 64 * 1024;
    let read = || -> std::io::Result<Vec<u8>> {
        let mut f = std::fs::File::open(path)?;
        let len = f.metadata()?.len();
        f.seek(SeekFrom::Start(len.saturating_sub(MOST)))?;
        let mut b = Vec::new();
        f.take(MOST).read_to_end(&mut b)?;
        Ok(b)
    };
    String::from_utf8_lossy(&read().unwrap_or_default()).into_owned()
}

/// Its last lines.
fn tail(path: &Path, lines: usize) -> Vec<String> {
    let text = tail_text(path);
    let all: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
    all[all.len().saturating_sub(lines)..]
        .iter()
        .map(|l| {
            // one long tool call would fill the window
            let mut s: String = l.chars().take(300).collect();
            if s.len() < l.len() {
                s.push('…');
            }
            s
        })
        .collect()
}

/// The last file by name: they start with their date.
pub(super) fn latest(dir: &Path, extension: &str) -> Option<PathBuf> {
    std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == extension))
        .max_by(|a, b| a.file_name().cmp(&b.file_name()))
}

fn notes(path: &Path) -> Vec<Note> {
    let text = std::fs::read_to_string(path).unwrap_or_default();
    let mut all: Vec<(String, Note)> = Vec::new();
    for r in text.lines().filter_map(|l| serde_json::from_str::<Value>(l).ok()) {
        let id = string(&r, "id");
        match r.get("op").and_then(Value::as_str) {
            Some("note") => all.push((
                id,
                Note {
                    t: num(&r, "t").unwrap_or_default(),
                    mine: r.get("from").and_then(Value::as_str) == Some("person"),
                    text: string(&r, "text"),
                    read: false,
                },
            )),
            Some("read" | "delivered") => {
                if let Some((_, n)) = all.iter_mut().find(|(i, _)| *i == id) {
                    n.read = true;
                }
            }
            _ => {}
        }
    }
    let from = all.len().saturating_sub(NOTES);
    all.drain(from..).map(|(_, n)| n).collect()
}

fn spent(usage: &Value, now: DateTime<Local>) -> Spent {
    let day = now.format("%Y-%m-%d").to_string();
    let month = format!("{:04}-{:02}-", now.year(), now.month());
    let mut s = Spent::default();
    for (d, u) in usage.as_object().into_iter().flatten() {
        if d.starts_with(&month) {
            s.month_usd += num(u, "usd").unwrap_or_default();
        }
        if *d == day {
            s.usd = num(u, "usd").unwrap_or_default();
            s.hours = num(u, "awake_s").unwrap_or_default() / 3600.0;
            s.sessions = u.get("sessions").and_then(Value::as_i64).unwrap_or_default();
        }
    }
    s
}

fn body(folder: &Path) -> Option<Body> {
    let ratio = |v: f64| (v as f32 / 100.0).clamp(0.0, 1.0);
    let persona = std::fs::read_to_string(folder.join("persona.md")).unwrap_or_default();
    let text = std::fs::read_to_string(folder.join("body.md")).unwrap_or_default();
    if text.is_empty() && persona.is_empty() {
        return None;
    }
    // "- Battery: 18% (charging) - low", "- Health: 99%", or "unknown". Not
    // body-status.json's: the monitor sends that one only when it starts
    let reading = |name: &str| text.lines().find_map(|l| l.trim().strip_prefix(name)).unwrap_or_default().trim();
    let percent = |line: &str| line.split_once('%').and_then(|(n, _)| n.trim().parse::<f64>().ok());
    let (battery, health) = (reading("- Battery:"), reading("- Health:"));
    Some(Body {
        battery: percent(battery).map(ratio),
        health: percent(health).map(ratio),
        charging: battery.contains("(charging)"),
        persona: persona
            .lines()
            .next()
            .and_then(|l| l.strip_prefix("<!-- active persona: "))
            .and_then(|l| l.split(';').next())
            .unwrap_or_default()
            .trim()
            .to_owned(),
    })
}

fn phase(status: &Value, state: &Value, keeper: bool, daemon: bool, now: f64) -> Phase {
    if !keeper {
        return if daemon { Phase::DaemonOnly } else { Phase::Off };
    }
    let session = status.get("session").filter(|s| s.is_object());
    if status.get("stopping").and_then(Value::as_bool) == Some(true) {
        return Phase::Stopping;
    }
    if let Some(s) = session {
        if let Some(w) = s.get("wind_down").filter(|w| w.is_object()) {
            return Phase::WindingDown {
                why: string(w, "why"),
                until: num(w, "deadline"),
            };
        }
        return Phase::Awake {
            working: s.get("turn_open").and_then(Value::as_bool).unwrap_or(false),
            quiet_s: num(s, "last_activity").map_or(0.0, |t| (now - t).max(0.0)),
        };
    }
    let paused = string(state, "paused");
    if !paused.is_empty() {
        return Phase::Stuck { why: paused };
    }
    if let Some(until) = num(state, "limited_until").filter(|t| *t > now) {
        return Phase::Limited {
            why: string(state, "limited_why"),
            until,
        };
    }
    if let Some(until) = num(state, "nap_until").filter(|t| *t > now) {
        return Phase::Napping { until };
    }
    Phase::Waiting {
        why: string(status, "why"),
        next: num(status, "next_start").filter(|t| *t > now),
    }
}

/// The process a pid file names, if it is still the one the file was
/// written for (Ibasho's rule, procs.from_file): one that started later only
/// took the number.
fn from_pid_file(path: &Path, started: impl Fn(u32) -> Option<f64>) -> bool {
    let read = || {
        let pid = std::fs::read_to_string(path).ok()?.split_whitespace().next()?.parse().ok()?;
        let written = std::fs::metadata(path).ok()?.modified().ok()?;
        let written = written.duration_since(std::time::UNIX_EPOCH).ok()?.as_secs_f64();
        Some(started(pid)? <= written + 1.0)
    };
    read().unwrap_or(false)
}

/// The context window Claude Code last reported for the model in use, by its
/// full name ("claude-sonnet-5") for the config's short one ("sonnet"): the
/// keeper counts in it, not in its assumed default.
fn known_window(state: &Value, model: &str) -> Option<i64> {
    let known = state.get("windows")?.as_object()?;
    let sizes = known.iter().filter(|(name, _)| name.contains(model.trim()));
    // several (or no model named): the largest, whose share costs the most
    sizes.filter_map(|(_, w)| w.as_i64()).filter(|w| *w > 0).max()
}

impl Ibasho {
    /// Read everything the panel shows. `started` says when the process of
    /// an id started (epoch seconds), None when there is none.
    pub fn snapshot(&self, started: impl Fn(u32) -> Option<f64>) -> Result<Snapshot, Problem> {
        let text = match std::fs::read_to_string(self.config()) {
            Ok(t) => t,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Err(Problem::NoInstall),
            Err(e) => return Err(Problem::Unreadable(format!("config.toml: {e}"))),
        };
        if !self.python().exists() {
            return Err(Problem::NoPython);
        }
        let mut config = config::read(&text).map_err(Problem::Unreadable)?;
        let data = self.data(&config);
        let agent_folder = match config.agent_folder.as_deref() {
            Some(f) => match (f.strip_prefix("~/"), directories::UserDirs::new()) {
                (Some(rest), Some(u)) => u.home_dir().join(rest),
                _ => self.home.join(f),
            },
            None => self.home.join("life"),
        };
        let keeper_dir = data.join("keeper");
        let now = Local::now();
        let t = now.timestamp_millis() as f64 / 1000.0;
        let status = json(&keeper_dir.join("status.json"));
        let state = json(&keeper_dir.join("state.json"));
        if let Some(w) = known_window(&state, &config.keeper.model) {
            config.context_window = w;
        }
        let keeper = num(&status, "t").is_some_and(|s| t - s < FRESH_S)
            && status
                .get("keeper_pid")
                .and_then(Value::as_u64)
                .and_then(|p| u32::try_from(p).ok())
                .is_some_and(|p| started(p).is_some());
        let daemon = from_pid_file(&data.join("state").join("daemon.pid"), &started);
        let session = status.get("session").filter(|s| keeper && s.is_object()).map(|s| Session {
            started: num(s, "started").unwrap_or_default(),
            context: num(s, "context").unwrap_or_default() as i64,
            window: num(s, "context_window")
                .filter(|w| *w > 0.0)
                .map_or(config.context_window, |w| w as i64),
            turns: num(s, "turns").unwrap_or_default() as i64,
            model: string(s, "model"),
        });
        let mut spent = spent(&json(&keeper_dir.join("usage.json")), now);
        // the running session's cost joins usage.json when it ends; the
        // keeper's own count for today has it already
        if let Some(today) = status.get("today").filter(|_| keeper) {
            let usd = num(today, "usd").unwrap_or(spent.usd);
            spent.month_usd += usd - spent.usd;
            spent.usd = usd;
            spent.hours = num(today, "awake_h").unwrap_or(spent.hours);
            spent.sessions = today.get("sessions").and_then(Value::as_i64).unwrap_or(spent.sessions);
        }
        Ok(Snapshot {
            phase: phase(&status, &state, keeper, daemon, t),
            keeper,
            daemon,
            spent,
            session,
            notes: notes(&keeper_dir.join("notes.jsonl")),
            body: body(&agent_folder),
            mind: mind::read(&keeper_dir.join("sessions"), &agent_folder),
            agent_folder,
            keeper_log: tail(&keeper_dir.join("keeper.log"), LOG_LINES),
            session_log: latest(&keeper_dir.join("sessions"), "log")
                .map(|p| tail(&p, LOG_LINES))
                .unwrap_or_default(),
            data,
            config,
        })
    }
}

/// An epoch time on the person's clock: "14:05", with the day when it isn't
/// today's.
pub fn clock(t: f64) -> String {
    let Some(d) = Local.timestamp_opt(t as i64, 0).single() else {
        return String::new();
    };
    let same = d.date_naive() == Local::now().date_naive();
    d.format(if same { "%H:%M" } else { "%Y-%m-%d %H:%M" }).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_phase_is_the_most_telling_one() {
        let now = 1000.0;
        let none = Value::Null;
        assert_eq!(phase(&none, &none, false, false, now), Phase::Off);
        assert_eq!(phase(&none, &none, false, true, now), Phase::DaemonOnly);
        let awake = json!({"session": {"turn_open": true, "last_activity": 990.0}});
        assert_eq!(
            phase(&awake, &json!({"paused": "x"}), true, true, now),
            Phase::Awake {
                working: true,
                quiet_s: 10.0
            }
        );
        let ending = json!({"session": {"wind_down": {"why": "hours", "deadline": 1200.0}}});
        assert!(matches!(
            phase(&ending, &none, true, true, now),
            Phase::WindingDown { until: Some(_), .. }
        ));
        assert_eq!(
            phase(&json!({"stopping": true, "session": {}}), &none, true, true, now),
            Phase::Stopping
        );
        assert!(matches!(
            phase(&none, &json!({"paused": "4 crashes"}), true, true, now),
            Phase::Stuck { .. }
        ));
        assert!(matches!(
            phase(&none, &json!({"limited_until": 1100.0}), true, true, now),
            Phase::Limited { .. }
        ));
        assert_eq!(
            phase(&none, &json!({"nap_until": 1100.0}), true, true, now),
            Phase::Napping { until: 1100.0 }
        );
        assert!(matches!(
            phase(&json!({"why": "cap"}), &json!({"nap_until": 900.0}), true, true, now),
            Phase::Waiting { next: None, .. }
        ));
    }

    #[test]
    fn the_window_is_the_one_reported_for_the_model() {
        let state = json!({"windows": {"claude-sonnet-5": 1_000_000, "claude-haiku-5-5": 200_000}});
        assert_eq!(known_window(&state, "sonnet"), Some(1_000_000));
        assert_eq!(known_window(&state, "haiku"), Some(200_000));
        assert_eq!(known_window(&state, ""), Some(1_000_000));
        assert_eq!(known_window(&state, "opus"), None);
        assert_eq!(known_window(&Value::Null, "opus"), None);
    }

    #[test]
    fn a_folder_is_read_whole_and_broken_files_are_nothing() {
        let home = std::env::temp_dir().join(format!("borailis-control-{}", uuid::Uuid::new_v4()));
        let i = Ibasho { home: home.clone() };
        assert_eq!(i.snapshot(|_| Some(0.0)).err(), Some(Problem::NoInstall));
        let keeper = home.join("data/keeper");
        std::fs::create_dir_all(keeper.join("sessions")).expect("dir");
        std::fs::create_dir_all(home.join("life")).expect("dir");
        std::fs::write(i.config(), "[agent]\nname = \"Test Resident\"\n").expect("write");
        assert_eq!(i.snapshot(|_| Some(0.0)).err(), Some(Problem::NoPython));
        std::fs::create_dir_all(i.python().parent().expect("dir")).expect("dir");
        std::fs::write(i.python(), "").expect("write");
        std::fs::write(keeper.join("status.json"), "{broken").expect("write");
        let s = i.snapshot(|_| Some(0.0)).expect("read");
        assert_eq!((s.phase, s.keeper, s.body), (Phase::Off, false, None));

        let now = Local::now();
        let t = now.timestamp() as f64;
        let day = now.format("%Y-%m-%d").to_string();
        let status = json!({"t": t, "keeper_pid": 7, "today": {"usd": 1.5, "awake_h": 0.5, "sessions": 2},
            "session": {"started": t, "context": 50_000, "context_window": 200_000, "turn_open": true, "turns": 3}});
        std::fs::write(keeper.join("status.json"), status.to_string()).expect("write");
        std::fs::write(
            keeper.join("usage.json"),
            json!({day: {"usd": 1.0, "awake_s": 60, "sessions": 1}}).to_string(),
        )
        .expect("write");
        std::fs::write(
            keeper.join("notes.jsonl"),
            "{\"op\":\"note\",\"id\":\"a\",\"t\":1,\"from\":\"person\",\"text\":\"hi\"}\nnoise\n{\"op\":\"read\",\"id\":\"a\",\"t\":2}\n",
        )
        .expect("write");
        std::fs::write(home.join("life/body.md"), "- Battery: 93% (charging) - low\n- Health: 99%\n").expect("write");
        std::fs::write(home.join("life/body-status.json"), "{\"charge-ratio\": 0.2, \"charging\": 0}").expect("write");
        std::fs::write(home.join("life/persona.md"), "<!-- active persona: medic; x -->\nhello").expect("write");
        std::fs::write(keeper.join("sessions/1.log"), "old").expect("write");
        std::fs::write(keeper.join("sessions/2.log"), "a\n\nb\n").expect("write");
        let s = i.snapshot(|p| (p == 7).then_some(0.0)).expect("read");
        assert!(s.keeper && matches!(s.phase, Phase::Awake { working: true, .. }));
        assert_eq!((s.spent.usd, s.spent.month_usd, s.spent.sessions), (1.5, 1.5, 2));
        assert_eq!(s.session_log, ["a", "b"]);
        assert!(s.notes[0].mine && s.notes[0].read);
        assert!(!s.daemon, "no pid file");
        std::fs::create_dir_all(home.join("data/state")).expect("dir");
        std::fs::write(home.join("data/state/daemon.pid"), "7").expect("write");
        assert!(i.snapshot(|p| (p == 7).then_some(t - 60.0)).expect("read").daemon);
        assert!(
            !i.snapshot(|_| Some(t + 60.0)).expect("read").daemon,
            "another process took the number"
        );
        let b = s.body.expect("a robot");
        assert_eq!(
            (b.battery, b.health, b.charging, b.persona.as_str()),
            (Some(0.93), Some(0.99), true, "medic")
        );
        assert!(!i.snapshot(|_| None).expect("read").keeper, "a dead keeper's fresh file");
        let _ = std::fs::remove_dir_all(&home);
    }
}
