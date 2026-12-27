//! The `[keeper]` settings the panel shows and changes, in Ibasho's
//! config.toml. Values are replaced in place: the file's comments, order
//! and other settings stay as the person left them.

use toml_edit::{DocumentMut, Item, Table, Value};

/// The panel's settings, with Ibasho's defaults (keeper/settings.py).
#[derive(Debug, Clone, PartialEq)]
pub struct KeeperEdit {
    /// "" = Claude Code's own default.
    pub model: String,
    /// 0 = no limit, as for the two below.
    pub usd_per_day: f64,
    pub hours_per_day: f64,
    pub sessions_per_day: i64,
    /// The share of the model's context at which a fresh session takes over.
    pub handoff_at: f64,
}

impl Default for KeeperEdit {
    fn default() -> Self {
        KeeperEdit {
            model: String::new(),
            usd_per_day: 0.0,
            hours_per_day: 4.0,
            sessions_per_day: 8,
            handoff_at: 0.8,
        }
    }
}

/// What the panel reads of config.toml.
#[derive(Debug, Clone, PartialEq)]
pub struct Config {
    pub avatar: String,
    /// What the panel calls the agent: its first nickname, else its name.
    pub name: String,
    pub agent_folder: Option<String>,
    pub data_dir: Option<String>,
    pub allow: Vec<String>,
    pub messages_per_day: i64,
    pub keeper: KeeperEdit,
    pub hard_handoff_at: f64,
    pub context_window: i64,
}

fn number(item: Option<&Item>, default: f64) -> f64 {
    item.and_then(|i| i.as_float().or_else(|| i.as_integer().map(|n| n as f64)))
        .unwrap_or(default)
}

fn text(item: Option<&Item>) -> Option<String> {
    item.and_then(Item::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
}

fn strings(item: Option<&Item>) -> Vec<String> {
    item.and_then(Item::as_array)
        .map(|a| a.iter().filter_map(Value::as_str).map(str::to_owned).collect())
        .unwrap_or_default()
}

pub fn read(toml: &str) -> Result<Config, String> {
    let doc: DocumentMut = toml.parse().map_err(|e| format!("config.toml: {e}"))?;
    let get = |table: &str, key: &str| doc.get(table).and_then(|t| t.get(key));
    let avatar = text(get("agent", "name")).unwrap_or_default();
    let d = KeeperEdit::default();
    Ok(Config {
        name: strings(get("agent", "nicknames"))
            .into_iter()
            .find(|n| !n.trim().is_empty())
            .unwrap_or_else(|| avatar.clone()),
        avatar,
        agent_folder: text(get("agent", "folder")),
        data_dir: text(get("data", "dir")),
        allow: strings(get("policy", "allow")),
        messages_per_day: get("caps", "messages_per_day").and_then(Item::as_integer).unwrap_or(3000),
        keeper: KeeperEdit {
            model: text(get("keeper", "model")).unwrap_or_default(),
            usd_per_day: number(get("keeper", "usd_per_day"), d.usd_per_day),
            hours_per_day: number(get("keeper", "hours_per_day"), d.hours_per_day),
            sessions_per_day: get("keeper", "sessions_per_day")
                .and_then(Item::as_integer)
                .unwrap_or(d.sessions_per_day),
            handoff_at: number(get("keeper", "handoff_at"), d.handoff_at),
        },
        hard_handoff_at: number(get("keeper", "hard_handoff_at"), 0.93),
        context_window: get("keeper", "context_window")
            .and_then(Item::as_integer)
            .filter(|w| *w > 0)
            .unwrap_or(200_000),
    })
}

/// `toml` with the settings that differ from it changed.
pub fn edited(toml: &str, edit: &KeeperEdit) -> Result<String, String> {
    let now = read(toml)?.keeper;
    let mut doc: DocumentMut = toml.parse().map_err(|e| format!("config.toml: {e}"))?;
    let keeper = doc
        .entry("keeper")
        .or_insert_with(|| Item::Table(Table::new()))
        .as_table_like_mut()
        .ok_or("config.toml: [keeper] is not a table")?;
    let mut set = |key: &str, value: Value| {
        // the old value's spacing and the comment after it stay
        match keeper.get_mut(key).and_then(Item::as_value_mut) {
            Some(old) => {
                let decor = old.decor().clone();
                *old = value;
                *old.decor_mut() = decor;
            }
            None => {
                keeper.insert(key, Item::Value(value));
            }
        }
    };
    // two decimals: what the panel shows is what is written
    let round = |v: f64| (v.max(0.0) * 100.0).round() / 100.0;
    if now.model != edit.model.trim() {
        set("model", edit.model.trim().into());
    }
    for (key, old, new) in [
        ("usd_per_day", now.usd_per_day, edit.usd_per_day),
        ("hours_per_day", now.hours_per_day, edit.hours_per_day),
        ("handoff_at", now.handoff_at, edit.handoff_at),
    ] {
        if !new.is_finite() {
            return Err(format!("{key} is not a number"));
        }
        if (old - new).abs() > 1e-6 {
            set(key, round(new).into());
        }
    }
    if now.sessions_per_day != edit.sessions_per_day {
        set("sessions_per_day", edit.sessions_per_day.max(0).into());
    }
    Ok(doc.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    const TOML: &str = r#"# one avatar per install
[agent]
name = "Test Resident"
nicknames = ["Testy", "T"]
folder = ''

[policy]
allow = ["IbashoAgent clickAt"]

[keeper]
hours_per_day = 4         # awake time per day
usd_per_day = 30.0        # estimated
model = ""                # empty = default

[tools]
enabled = false   # last
"#;

    #[test]
    fn reads_what_the_panel_shows() {
        let c = read(TOML).expect("toml");
        assert_eq!((c.name.as_str(), c.avatar.as_str()), ("Testy", "Test Resident"));
        assert_eq!(c.agent_folder, None);
        assert_eq!(c.allow, ["IbashoAgent clickAt"]);
        assert_eq!(
            (c.keeper.usd_per_day, c.keeper.hours_per_day, c.keeper.sessions_per_day),
            (30.0, 4.0, 8)
        );
        assert!(read("not = = toml").is_err());
        assert_eq!(read("").expect("empty").keeper, KeeperEdit::default());
    }

    #[test]
    fn changes_only_what_changed_and_keeps_the_comments() {
        let mut k = read(TOML).expect("toml").keeper;
        assert_eq!(edited(TOML, &k).expect("same"), TOML);
        k.usd_per_day = 3.3;
        k.model = "sonnet".into();
        k.handoff_at = 0.6;
        let new = edited(TOML, &k).expect("edited");
        let expected = TOML
            .replace("30.0        #", "3.3        #")
            .replace("model = \"\"                #", "model = \"sonnet\"                #");
        let (head, tail) = expected.split_once("\n[tools]").expect("tools");
        assert_eq!(new, format!("{head}handoff_at = 0.6\n\n[tools]{tail}"));
        assert_eq!(read(&new).expect("again").keeper, k);
    }

    #[test]
    fn a_config_without_the_table_gets_one_and_no_number_is_refused() {
        let mut k = KeeperEdit {
            sessions_per_day: 3,
            ..Default::default()
        };
        let new = edited("[agent]\nname = \"A\"\n", &k).expect("edited");
        assert_eq!(read(&new).expect("again").keeper, k);
        k.usd_per_day = f64::NAN;
        assert!(edited(TOML, &k).is_err());
    }
}
