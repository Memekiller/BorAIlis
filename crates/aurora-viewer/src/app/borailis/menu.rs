//! `IbashoAgent menu`, `menuRun` and `weather`. The entries come from the
//! main menu's own catalogue and run through its own handlers
//! (ui/toolbar/commands.rs), so what the menu greys out (a restriction, a
//! land without flight) an agent can't do either. Only those of
//! `borailis_bridge::ops::menu::ALLOWED` are named or run.
//!
//! The catalogue is gathered while the interface is drawn, and only when
//! something shows it: a request waits for the frames that refresh it.

use super::super::App;
use crate::ui::toolbar::commands::{self, Catalogue, Entry, PREFIX};
use crate::weather::{Precipitation, WeatherSettings};
use borailis_bridge::Llsd;
use borailis_bridge::ops::menu::{Fall, MenuOp, WeatherArgs, allowed};
use borailis_bridge::request::{Ticket, error};
use std::time::{Duration, Instant};

/// A window that isn't drawn (minimized) never refreshes its menus.
const GIVE_UP: Duration = Duration::from_secs(10);
/// The frames after a run until the catalogue shows its effect: the menu is
/// gathered before the entry runs, and the action may wait for the frame's
/// end.
const SETTLE: u64 = 3;

enum Ask {
    List(Option<String>),
    Run(String),
    /// Ran; its new state is to be told.
    Ran(String),
}

struct Waiting {
    ticket: Ticket,
    ask: Ask,
    /// Answered once the catalogue was gathered this many times.
    after: u64,
    until: Instant,
}

#[derive(Default)]
pub(crate) struct Menu {
    waiting: Vec<Waiting>,
    gathered: u64,
}

impl Menu {
    /// Whether to gather the menu this frame (app.rs hook, right before it
    /// is).
    pub(in crate::app) fn wanted(&mut self) -> bool {
        let wanted = !self.waiting.is_empty();
        self.gathered += u64::from(wanted);
        wanted
    }

    pub(super) fn clear(&mut self) {
        self.waiting.clear();
    }

    fn ask(&mut self, ticket: Ticket, ask: Ask) {
        self.waiting.push(Waiting {
            ticket,
            ask,
            after: self.gathered + 1,
            until: Instant::now() + GIVE_UP,
        });
    }
}

/// An entry's name in English, whatever the interface's language: the agent
/// reads one set of names.
fn label(e: &Entry) -> String {
    let shown = crate::ui::toolbar::label(&e.button);
    aurora_i18n::key_of(shown).map_or_else(|| shown.to_owned(), |key| aurora_i18n::text_in("en", key).to_owned())
}

/// The menus an entry sits in: "World > Environment".
fn path(c: &Catalogue, e: &Entry) -> String {
    let mut names = Vec::new();
    let mut parent = e.parent.as_str();
    while let Some(p) = c.find(parent) {
        names.push(label(p));
        parent = &p.parent;
    }
    names.reverse();
    names.join(" > ")
}

fn described(c: &Catalogue, e: &Entry) -> Llsd {
    let mut m = Llsd::new_map();
    m.insert("id", e.button.command.strip_prefix(PREFIX).unwrap_or(&e.button.command).to_owned());
    m.insert("label", label(e));
    m.insert("menu", path(c, e));
    m.insert("enabled", e.enabled);
    if let Some(on) = e.checked {
        m.insert("on", on);
    }
    m
}

/// The allowed entry `id` (without `menu:`) as the menu has it now.
fn entry<'a>(c: &'a Catalogue, id: &str) -> Option<&'a Entry> {
    if !allowed(id) {
        return None;
    }
    c.find(&format!("{PREFIX}{id}")).filter(|e| !e.group && !e.info && !e.separator)
}

fn list(c: &Catalogue, find: Option<&str>) -> Llsd {
    let items = c
        .entries
        .iter()
        .filter_map(|e| entry(c, e.button.command.strip_prefix(PREFIX)?))
        .filter(|e| {
            find.is_none_or(|f| {
                let text = format!("{} > {} {}", path(c, e), label(e), e.button.command).to_lowercase();
                f.split_whitespace().all(|word| text.contains(word))
            })
        })
        .map(|e| described(c, e))
        .collect();
    let mut m = Llsd::new_map();
    m.insert("items", Llsd::Array(items));
    m
}

/// What `a` asks changed in the weather. A part asked for turns the weather
/// on, unless `on` says otherwise.
fn change(w: &mut WeatherSettings, a: &WeatherArgs) {
    let mut lit = false;
    if let Some(v) = a.amount {
        w.precipitation_on = v > 0.0;
        if v > 0.0 {
            w.amount = v;
        }
    }
    match a.fall {
        Some(Fall::Nothing) => w.precipitation_on = false,
        Some(kind) => {
            w.precipitation = if kind == Fall::Snow {
                Precipitation::Snow
            } else {
                Precipitation::Rain
            };
            w.precipitation_on = a.amount != Some(0.0);
        }
        None => {}
    }
    lit |= (a.fall.is_some() || a.amount.is_some()) && w.precipitation_on;
    if let Some(v) = a.wind {
        w.wind_on = v > 0.0;
        if v > 0.0 {
            // it gusts to what was asked, and lulls to a third of it (the
            // window's own defaults' proportion)
            w.wind_max = v;
            w.wind_min = v / 3.0;
        }
        lit |= w.wind_on;
    }
    if let Some(v) = a.fog {
        w.fog_on = v > 0.0;
        if v > 0.0 {
            w.fog_density = v;
        }
        lit |= w.fog_on;
    }
    if let Some(on) = a.thunder {
        w.thunder = on;
    }
    if let Some(on) = a.northern_lights {
        w.aurora = on;
        lit |= on;
    }
    w.enabled = a.on.unwrap_or(w.enabled || lit);
}

/// The weather drawn now, in `weather`'s own words.
fn told(w: &WeatherSettings) -> Llsd {
    let now = w.in_effect();
    let falls = now.precipitation_on && now.amount > 0.0;
    let mut m = Llsd::new_map();
    m.insert("on", now.enabled);
    m.insert(
        "fall",
        match (falls, now.precipitation) {
            (false, _) => "none",
            (true, Precipitation::Rain) => "rain",
            (true, Precipitation::Snow) => "snow",
        },
    );
    m.insert("amount", if falls { f64::from(now.amount) } else { 0.0 });
    m.insert("wind", f64::from(now.wind_max));
    m.insert("fog", if now.fog_on { f64::from(now.fog_density) } else { 0.0 });
    m.insert("thunder", now.thunder && falls && now.precipitation == Precipitation::Rain);
    m.insert("northern_lights", now.aurora);
    m
}

impl App {
    /// `None`: it answers later, by its ticket.
    pub(super) fn borailis_menu_op(&mut self, ticket: &Ticket, op: MenuOp) -> Option<Llsd> {
        match op {
            MenuOp::List { find } => self.agent_bridge.menu.ask(ticket.clone(), Ask::List(find)),
            MenuOp::Run { id } => self.agent_bridge.menu.ask(ticket.clone(), Ask::Run(id)),
            MenuOp::Weather(a) => return Some(self.borailis_weather(&a)),
        }
        None
    }

    /// The Aurora Weather window's settings: this viewer's own picture,
    /// nothing sent to the grid. Saved like the window's (app.rs).
    fn borailis_weather(&mut self, a: &WeatherArgs) -> Llsd {
        if *a != WeatherArgs::default() {
            if self.world.eep.rlva_locked {
                return error("the restrictions in force keep the environment");
            }
            let before = self.settings.weather.clone();
            let w = &mut self.settings.weather;
            change(w, a);
            w.take_over(&before);
            w.touched = true;
        }
        told(&self.settings.weather)
    }

    /// Once a frame: the requests whose catalogue is fresh.
    pub(super) fn borailis_menu(&mut self) {
        if self.agent_bridge.menu.waiting.is_empty() {
            return;
        }
        let now = Instant::now();
        let gathered = self.agent_bridge.menu.gathered;
        let catalogue = commands::catalogue(&self.egui_ctx);
        // one runs at a time: the menu holds a single request
        let mut running = self.agent_bridge.menu.waiting.iter().any(|w| matches!(w.ask, Ask::Ran(_)));
        let mut answers = Vec::new();
        for w in std::mem::take(&mut self.agent_bridge.menu.waiting) {
            let ready = gathered >= w.after;
            let reply = match &w.ask {
                _ if now >= w.until => match w.ask {
                    Ask::Ran(_) => error("it was asked for, but the menus don't answer: is the window minimized?"),
                    _ => error("the menus don't answer: is the viewer's window minimized?"),
                },
                Ask::List(find) if ready => list(&catalogue, find.as_deref()),
                Ask::Run(id) if ready && !running => match entry(&catalogue, id) {
                    None => error("the menu doesn't have that entry now"),
                    Some(e) if !e.enabled => error("that entry is greyed out now"),
                    Some(e) => {
                        commands::request(&self.egui_ctx, &e.button.command);
                        running = true;
                        let id = id.clone();
                        self.agent_bridge.menu.waiting.push(Waiting {
                            ask: Ask::Ran(id),
                            after: gathered + SETTLE,
                            ..w
                        });
                        continue;
                    }
                },
                Ask::Ran(id) if ready => entry(&catalogue, id).map_or_else(Llsd::new_map, |e| described(&catalogue, e)),
                _ => {
                    self.agent_bridge.menu.waiting.push(w);
                    continue;
                }
            };
            answers.push((w.ticket, reply));
        }
        for (ticket, reply) in answers {
            self.borailis_answer(&ticket, reply);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use borailis_bridge::ops::menu::ALLOWED;

    #[test]
    fn every_allowed_entry_is_in_the_menu_and_nothing_else_is_listed() {
        let catalogue = crate::ui::bars::menu_for_tests();
        for id in ALLOWED {
            assert!(entry(&catalogue, id).is_some(), "{id}: renamed or removed in the menu");
        }
        assert_eq!(list(&catalogue, None).get("items").as_array().len(), ALLOWED.len());
        let hour = list(&catalogue, Some("environment midnight"));
        let hour = hour.get("items").as_array();
        assert_eq!(hour.len(), 1, "{hour:?}");
        assert!(hour[0].get("menu") == &Llsd::from("World > Environment"), "{hour:?}");
        // the person's own entries, by name
        for private in ["preferences", "log out", "quit", "buy", "agent"] {
            assert!(list(&catalogue, Some(private)).get("items").as_array().is_empty(), "{private}");
        }
    }

    #[test]
    fn asking_for_rain_or_fog_turns_the_weather_on_and_off_turns_it_off() {
        let mut w = WeatherSettings::default();
        change(
            &mut w,
            &WeatherArgs {
                fall: Some(Fall::Snow),
                ..Default::default()
            },
        );
        assert!(w.enabled && w.snow_falling());
        change(
            &mut w,
            &WeatherArgs {
                fog: Some(0.4),
                amount: Some(0.0),
                ..Default::default()
            },
        );
        assert!(w.enabled && w.fog_on && !w.precipitation_on);
        change(
            &mut w,
            &WeatherArgs {
                on: Some(false),
                ..Default::default()
            },
        );
        w.touched = true;
        assert!(!w.enabled);
        assert_eq!(told(&w).get("on"), &Llsd::from(false));
        // nothing asked to show leaves the weather off
        change(
            &mut w,
            &WeatherArgs {
                wind: Some(0.0),
                ..Default::default()
            },
        );
        assert!(!w.enabled);
    }
}
