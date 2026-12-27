//! `IbashoAgent menu`, `menuRun` and `weather`, BorAIlis's own: the main
//! menu's entries an agent may see and use, and the weather this viewer
//! draws. The menus reach files, web pages, money, settings and the agent's
//! own limits, so entries are allowed one by one: whatever isn't in
//! [`ALLOWED`] is neither listed nor run, an entry Aurora adds included.

use super::{ArgResult, flag, num_or, text};
use aurora_llsd::Llsd;

/// The entries an agent may use, by their command id without its `menu:`.
/// None may open a file, a web page, a settings window or the agent's
/// control panel, spend, publish, log out, change permissions, or take the
/// person's mouse. The windows listed only show something, and close by the
/// same entry.
pub const ALLOWED: &[&str] = &[
    // Me
    "common-me/ui-bars-sit-on-ground",
    "common-me/common-stand-up",
    "common-me/fly",
    "common-me/movelock-title",
    "common-me/toolbar-command-face-nearest",
    "common-me/movement",
    "common-me/water_walk",
    "common-me/avatar-health-menu/avatar-health-stop-animations",
    "common-me/avatar-health-menu/avatar-health-undeform",
    "common-me/avatar-health-menu/ui-context-reset-skeleton",
    "common-me/avatar-health-menu/ui-context-reset-skeleton-and-animations",
    "common-me/avatar-health-menu/ui-context-rebake",
    "common-me/avatar-health-menu/avatar-health-refresh-attachments",
    // Communicate, Contents
    "ui-bars-communicate/common-conversations",
    "common-contents/common-inventory",
    // World
    "common-world/toolbar-command-resync-animations",
    "common-world/-HUDs-/ui-bars-show-huds",
    "common-world/common-places",
    "common-world/common-about-land",
    "common-world/toolbar-command-area-search",
    "common-world/common-mini-map",
    "common-world/common-world-map",
    "common-world/ui-bars-stream-title",
    "common-world/world-show-more/beacons-title",
    "common-world/world-show-more/world-property-lines",
    "common-world/world-show-more/world-land-owners",
    "common-world/world-show-more/common-show-transparency",
    "common-world/world-show-more/world-hide-particles",
    "common-world/ui-bars-ban-lines/entry-eye-off",
    "common-world/ui-bars-ban-lines/entry-alert-triangle-filled",
    "common-world/ui-bars-ban-lines/entry-radar-filled",
    "common-world/common-environment/ui-bars-use-shared-environments",
    "common-world/common-environment/time-of-day-1",
    "common-world/common-environment/time-of-day-2",
    "common-world/common-environment/time-of-day-3",
    "common-world/common-environment/time-of-day-4",
    "common-world/common-environment/time-of-day-5",
    "common-world/toolbar-command-sound-explorer",
    "common-world/ui-bars-animation-explorer",
    "common-world/ui-bars-immersive-hide-tags",
    "common-world/ui-bars-reset-camera-esc",
    // Advanced
    "common-advanced/perf",
    "common-advanced/ui-bars-animation-speed/ui-bars-animation-faster",
    "common-advanced/ui-bars-animation-speed/ui-bars-animation-slower",
    "common-advanced/ui-bars-animation-speed/ui-bars-animation-reset",
    "common-advanced/ui-bars-animation-speed/ui-bars-slow-motion-animations",
];

/// Whether an agent may see and run the entry `id` (without `menu:`).
pub fn allowed(id: &str) -> bool {
    ALLOWED.contains(&id)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fall {
    Nothing,
    Rain,
    Snow,
}

/// What to change of the weather; nothing: only read it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct WeatherArgs {
    pub on: Option<bool>,
    pub fall: Option<Fall>,
    /// 0..1, as the wind and the fog; 0 turns that part off.
    pub amount: Option<f32>,
    pub wind: Option<f32>,
    pub fog: Option<f32>,
    pub thunder: Option<bool>,
    pub northern_lights: Option<bool>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum MenuOp {
    /// The allowed entries whose name, menu or id holds `find`.
    List {
        find: Option<String>,
    },
    /// One of [`ALLOWED`].
    Run {
        id: String,
    },
    Weather(WeatherArgs),
}

pub(super) fn parse(pump: &str, op: &str, a: &Llsd) -> Option<ArgResult<MenuOp>> {
    Some(match (pump, op) {
        ("IbashoAgent", "menu") => match a.get("find") {
            Llsd::Undef => Ok(MenuOp::List { find: None }),
            _ => text(a, "find", 128).map(|t| MenuOp::List {
                find: Some(t.trim().to_lowercase()),
            }),
        },
        ("IbashoAgent", "menuRun") => run(a),
        ("IbashoAgent", "weather") => weather(a).map(MenuOp::Weather),
        _ => return None,
    })
}

fn run(a: &Llsd) -> ArgResult<MenuOp> {
    let id = text(a, "id", 256)?;
    let id = id.trim();
    let id = id.strip_prefix("menu:").unwrap_or(id);
    if !allowed(id) {
        return Err("that isn't an entry an agent may use; menu lists them".into());
    }
    Ok(MenuOp::Run { id: id.to_owned() })
}

fn weather(a: &Llsd) -> ArgResult<WeatherArgs> {
    const KEYS: [&str; 7] = ["on", "fall", "amount", "wind", "fog", "thunder", "northern_lights"];
    if let Llsd::Map(m) = a {
        // (a request's own keys are the envelope's)
        if let Some(k) = m
            .keys()
            .find(|k| !KEYS.contains(&k.as_str()) && !["op", "reply", "reqid"].contains(&k.as_str()))
        {
            return Err(format!("{k} isn't part of the weather; it has {}", KEYS.join(", ")));
        }
    }
    let given = |key: &str| !a.get(key).is_undef();
    let part = |key: &str| given(key).then(|| num_or(a, key, 0.0, 0.0, 1.0)).transpose();
    let switch = |key: &str| given(key).then(|| flag(a, key, false)).transpose();
    let fall = match a.get("fall") {
        Llsd::Undef => None,
        Llsd::String(s) if s == "none" => Some(Fall::Nothing),
        Llsd::String(s) if s == "rain" => Some(Fall::Rain),
        Llsd::String(s) if s == "snow" => Some(Fall::Snow),
        _ => return Err("fall must be none, rain or snow".into()),
    };
    Ok(WeatherArgs {
        on: switch("on")?,
        fall,
        amount: part("amount")?,
        wind: part("wind")?,
        fog: part("fog")?,
        thunder: switch("thunder")?,
        northern_lights: switch("northern_lights")?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use aurora_llsd::llsd_map;

    fn get(op: &str, a: Llsd) -> ArgResult<MenuOp> {
        parse("IbashoAgent", op, &a).expect("known")
    }

    #[test]
    fn only_the_listed_entries_run() {
        let id = "common-world/common-environment/time-of-day-2";
        for given in [id.to_owned(), format!("menu:{id}")] {
            assert_eq!(get("menuRun", llsd_map! { "id" => given }), Ok(MenuOp::Run { id: id.into() }));
        }
        for id in [
            "common-me/ui-bars-preferences",
            "common-me/borailis-panel",
            "common-me/ui-bars-quit-aurora-viewer",
            "common-me/currency-menu",
            "common-contents/webbrowser",
            "common-advanced/debug-settings",
            "preferences",
            "common-world",
            "common-world/common-environment/time-of-day-2/x",
        ] {
            assert!(get("menuRun", llsd_map! { "id" => id }).is_err(), "{id}");
        }
        assert!(get("menuRun", llsd_map! {}).is_err());
    }

    #[test]
    fn the_weather_is_bounded_and_empty_only_reads() {
        assert_eq!(get("weather", llsd_map! {}), Ok(MenuOp::Weather(WeatherArgs::default())));
        assert_eq!(
            get("weather", llsd_map! { "fall" => "snow", "amount" => 0.5, "thunder" => false }),
            Ok(MenuOp::Weather(WeatherArgs {
                fall: Some(Fall::Snow),
                amount: Some(0.5),
                thunder: Some(false),
                ..Default::default()
            }))
        );
        assert!(get("weather", llsd_map! { "fall" => "frogs" }).is_err());
        assert!(get("weather", llsd_map! { "wind" => 1.5 }).is_err());
        assert!(get("weather", llsd_map! { "debris_pictures_leaves" => "/etc" }).is_err());
    }
}
