// Original copyright notices of the code this file ports or follows, from the
// Second Life viewer and Firestorm sources (indra/):
//   llcommon/llleaplistener.cpp, llcommon/llleaplistener.h
//     Copyright (c) 2012, Linden Research, Inc.
//     originally LGPL 2.1 only
// Firestorm's changes to these sources: Copyright (C) The Phoenix Firestorm
// Project, Inc. Translated to Rust and modified by the BorAIlis contributors
// (a modified version of Aurora Viewer) from December 2026 on (dates in the
// Git history). LGPL 2.1 code is distributed here under GPL-3.0-or-later.
// See NOTICE.md.

//! The LEAP command pump, after LLLeapListener: `listen`, `stoplistening`,
//! `ping`, `getAPIs`, `getAPI`, `getFeatures`, `getFeature`. Its name is a
//! fresh UUID per link, as LLLeapListener's, so nothing else guesses it.
//!
//! Stricter than LLLeapListener: `listen` takes only the event pumps of
//! [`registry::EVENT_PUMPS`] and never a `dest` (which would connect one
//! viewer pump to another), and `newpump` is refused.

use crate::registry;
use crate::request::error;
use aurora_llsd::Llsd;
use std::collections::BTreeSet;

#[derive(Debug)]
pub struct CommandPump {
    pub name: String,
    /// (source, listener)
    listeners: BTreeSet<(String, String)>,
}

impl CommandPump {
    pub fn new() -> CommandPump {
        CommandPump {
            name: uuid::Uuid::new_v4().to_string(),
            listeners: BTreeSet::new(),
        }
    }

    /// The handshake's `data`: `{command, features}` (LLLeapImpl's first
    /// wstdin). The baseline protocol has no features (getFeatures).
    pub fn handshake(&self) -> Llsd {
        let mut m = Llsd::new_map();
        m.insert("command", self.name.clone());
        m.insert("features", Llsd::new_map());
        m
    }

    pub fn is_listening(&self, source: &str) -> bool {
        self.listeners.iter().any(|(s, _)| s == source)
    }

    /// The answer to one command-pump op.
    pub fn handle(&mut self, op: &str, args: &Llsd) -> Llsd {
        let text = |k: &str| match args.get(k) {
            Llsd::String(s) => s.clone(),
            _ => String::new(),
        };
        match op {
            "ping" => Llsd::new_map(),
            "getFeatures" => Llsd::new_map(),
            // no feature is set: every name answers undefined
            "getFeature" => Llsd::new_map(),
            "getAPIs" => {
                let mut m = Llsd::new_map();
                for a in registry::APIS {
                    let mut d = Llsd::new_map();
                    d.insert("desc", a.desc);
                    m.insert(a.name, d);
                }
                m
            }
            "getAPI" => {
                let name = text("api");
                let Some(a) = registry::api(&name) else {
                    return error(format!("no such API {name:?}"));
                };
                let mut m = Llsd::new_map();
                m.insert("name", a.name);
                m.insert("desc", a.desc);
                m.insert("key", "op");
                let mut ops = Llsd::new_array();
                for (op, help, _) in a.ops {
                    let mut o = Llsd::new_map();
                    o.insert("name", *op);
                    o.insert("desc", *help);
                    ops.push(o);
                }
                m.insert("ops", ops);
                m
            }
            "listen" => {
                let (source, listener) = (text("source"), text("listener"));
                let mut m = Llsd::new_map();
                if !args.get("dest").is_undef() {
                    m.insert("status", false);
                    m.insert("error", "listen with a dest is not served by BorAIlis");
                    return m;
                }
                // the event pumps, or one the client names for its forwarded
                // notifications (LLNotifications forward); never a login pump,
                // whose requests carry the password's hash (Ibasho refuses
                // those too)
                let plain =
                    !source.is_empty() && source.len() <= 64 && source.chars().all(|c| c.is_ascii_alphanumeric() || "_-.".contains(c));
                let low = source.to_ascii_lowercase();
                if !registry::EVENT_PUMPS.contains(&source.as_str()) && (!plain || low.contains("login") || low.contains("xmlrpc")) {
                    m.insert("status", false);
                    m.insert("error", format!("BorAIlis has no event pump {source:?} to listen to"));
                    return m;
                }
                // a duplicate listener name fails, as LLEventPump's
                // DupListenerName does (Ibasho's daemon counts on it)
                m.insert("status", !listener.is_empty() && self.listeners.insert((source, listener)));
                m
            }
            "stoplistening" => {
                let mut m = Llsd::new_map();
                m.insert("status", self.listeners.remove(&(text("source"), text("listener"))));
                m
            }
            "newpump" => error("newpump is not served by BorAIlis"),
            _ => error(format!("no such op {op:?} on the command pump")),
        }
    }
}

impl Default for CommandPump {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use aurora_llsd::llsd_map;

    #[test]
    fn get_apis_lists_ibasho_agent_as_the_daemon_checks() {
        let mut c = CommandPump::new();
        let apis = c.handle("getAPIs", &Llsd::new_map());
        assert!(apis.has("IbashoAgent"));
        let a = c.handle("getAPI", &llsd_map! { "api" => "IbashoIM" });
        let names: Vec<_> = a.get("ops").as_array().iter().map(|o| o.get("name").clone()).collect();
        assert!(names.contains(&Llsd::from("send")));
        assert!(c.handle("getAPI", &llsd_map! { "api" => "LLWindow" }).has("error"));
    }

    #[test]
    fn listen_takes_known_event_pumps_once_and_stoplistening_undoes_it() {
        let mut c = CommandPump::new();
        let ok = |r: Llsd| r.get("status").as_bool();
        assert!(!c.is_listening("LLChat"));
        assert!(ok(
            c.handle("listen", &llsd_map! { "source" => "LLChat", "listener" => "ibasho_LLChat" })
        ));
        assert!(c.is_listening("LLChat"));
        // the same listener twice: refused, as after a daemon restart
        assert!(!ok(
            c.handle("listen", &llsd_map! { "source" => "LLChat", "listener" => "ibasho_LLChat" })
        ));
        assert!(!ok(
            c.handle("listen", &llsd_map! { "source" => "LoginProgress", "listener" => "x" })
        ));
        assert!(!ok(c.handle(
            "listen",
            &llsd_map! { "source" => "LLChat", "listener" => "y", "dest" => "LLAgent" }
        )));
        assert!(ok(c.handle(
            "stoplistening",
            &llsd_map! { "source" => "LLChat", "listener" => "ibasho_LLChat" }
        )));
        assert!(!c.is_listening("LLChat"));
    }

    #[test]
    fn the_handshake_names_the_command_pump() {
        let c = CommandPump::new();
        let h = c.handshake();
        assert_eq!(h.get("command"), &Llsd::from(c.name.as_str()));
        assert!(h.get("features").is_map());
        assert_ne!(c.name, CommandPump::new().name);
    }
}
