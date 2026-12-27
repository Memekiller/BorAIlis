//! BorAIlis's agent bridge: a program started with `--leap` drives the
//! avatar over LEAP (Linden Lab's LLSD Event API Plugin protocol), with the
//! op names, arguments and event shapes of Ibasho's viewer
//! (github.com/studio-quire/ibasho), so Ibasho's tooling drives BorAIlis.
//! Design and scope: docs/agent-bridge-plan.md.
//!
//! This crate knows nothing of the viewer. The viewer polls [`Bridge`] once
//! a frame for typed [`ops::Op`]s that passed the rules, carries them out,
//! answers each through its [`request::Ticket`], and emits
//! [`events::Event`]s; framing, the command pump, argument checks, the
//! rules and the message count are all here.

pub mod command;
pub mod control;
pub mod counters;
pub mod events;
pub mod fake_client;
pub mod leap;
pub mod link;
pub mod movement;
pub mod objects;
pub mod ops;
pub mod policy;
pub mod registry;
pub mod request;
pub mod sandbox;
pub mod settings;

pub use aurora_llsd::Llsd;

use command::CommandPump;
use events::Event;
use link::{Inbound, Link};
use ops::Op;
use policy::{Gate, Refusal, Rule};
use request::{Request, Ticket};
use settings::{BridgeSettings, BridgeState, Paths};
use std::time::Instant;

/// A served op that passed the rules, for the viewer to carry out.
#[derive(Debug, Clone, PartialEq)]
pub struct Incoming {
    pub op: Op,
    pub ticket: Ticket,
}

pub struct Bridge {
    link: Link,
    command: CommandPump,
    pub settings: BridgeSettings,
    pub state: BridgeState,
    paths: Paths,
    last_request: Option<Instant>,
    events_lost: bool,
    closed: bool,
    /// Where visible notifications go (LLNotifications forward).
    notify_pump: Option<String>,
}

pub fn unix_now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

impl Bridge {
    /// Start the `--leap` child and greet it.
    pub fn start(command_line: &str, settings: BridgeSettings, state: BridgeState, paths: Paths) -> std::io::Result<Bridge> {
        Bridge::with_link(settings, state, paths, |hello| Link::spawn(command_line, hello))
    }

    /// Start a child the caller prepared (the control panel's link to
    /// Ibasho's daemon, `control::LinkSpec`) and greet it.
    pub fn start_command(
        command: std::process::Command,
        settings: BridgeSettings,
        state: BridgeState,
        paths: Paths,
    ) -> std::io::Result<Bridge> {
        Bridge::with_link(settings, state, paths, |hello| Link::spawn_command(command, hello))
    }

    /// The same over a link the caller makes from the handshake (tests).
    pub fn with_link(
        settings: BridgeSettings,
        state: BridgeState,
        paths: Paths,
        make: impl FnOnce(leap::Message) -> std::io::Result<Link>,
    ) -> std::io::Result<Bridge> {
        // the sandbox's own folder for pictures, so a path in it can be checked
        let _ = std::fs::create_dir_all(paths.agent.join("shots"));
        let _ = std::fs::create_dir_all(paths.agent.join("uploads"));
        let command = CommandPump::new();
        // our reply pump: what the child answers and listens on
        let hello = leap::Message {
            pump: uuid::Uuid::new_v4().to_string(),
            data: command.handshake(),
        };
        let link = make(hello)?;
        Ok(Bridge {
            link,
            command,
            settings,
            state,
            paths,
            last_request: None,
            events_lost: false,
            closed: false,
            notify_pump: None,
        })
    }

    pub fn is_closed(&self) -> bool {
        self.closed
    }

    /// When the last request came in (the idle frame rate's clock).
    pub fn last_request(&self) -> Option<Instant> {
        self.last_request
    }

    pub fn paths(&self) -> &Paths {
        &self.paths
    }

    pub fn listening(&self, pump: &str) -> bool {
        self.command.is_listening(pump)
    }

    /// Up to `max` requests that passed the rules. The command pump,
    /// refusals and malformed requests are answered here.
    pub fn poll(&mut self, gate: Gate, max: usize) -> Vec<Incoming> {
        let mut out = Vec::new();
        for _ in 0..max {
            let Some(inbound) = self.link.try_recv() else {
                break;
            };
            let m = match inbound {
                Inbound::Message(m) => m,
                Inbound::Broken(e) => {
                    log::warn!("agent bridge: the client's stream is out of step ({e}); link closed");
                    self.closed = true;
                    break;
                }
                Inbound::Closed => {
                    log::info!("agent bridge: the client closed the link");
                    self.closed = true;
                    break;
                }
            };
            self.last_request = Some(Instant::now());
            let req = Request::from_message(m);
            if let Some(incoming) = self.admit(req, gate) {
                out.push(incoming);
            }
        }
        out
    }

    fn admit(&mut self, req: Request, gate: Gate) -> Option<Incoming> {
        if req.pump == self.command.name {
            let body = self.command.handle(&req.op, &req.args);
            self.answer(&req.ticket, body);
            return None;
        }
        if req.op.is_empty() {
            self.answer(&req.ticket, request::error("a request is a map with an op"));
            return None;
        }
        if let Err(r) = policy::check_request(&req.pump, &req.op, gate) {
            // an op BorAIlis lists but doesn't serve yet is answered, not
            // posted as `refused`: Ibasho's watch wakes the agent for those
            if r.reason == registry::NOT_IMPLEMENTED {
                self.answer(&req.ticket, r.reply());
            } else {
                self.refuse(&req.ticket, r);
            }
            return None;
        }
        let op = match ops::parse(&req.pump, &req.op, &req.args) {
            None => {
                self.answer(&req.ticket, request::error(registry::NOT_IMPLEMENTED));
                return None;
            }
            Some(Err(e)) => {
                self.answer(&req.ticket, request::error(e));
                return None;
            }
            Some(Ok(op)) => op,
        };
        if let Op::SettingGet { key } | Op::Make(ops::make::MakeOp::Toggle { key }) = &op
            && let Err(r) = policy::check_get(key)
        {
            self.refuse(&req.ticket, r);
            return None;
        }
        if let Op::NotificationsForward { pump } = &op {
            self.notify_pump = pump.clone();
            self.answer(&req.ticket, Llsd::new_map());
            return None;
        }
        let op = match op {
            Op::Snapshot { path, ui } => match sandbox::picture_target(&path, &self.paths.shots_dirs(&self.settings)) {
                Ok(path) => Op::Snapshot { path, ui },
                Err(reason) => {
                    let r = Refusal {
                        rule: Rule::Files,
                        what: format!("{} {}", req.pump, req.op),
                        reason,
                    };
                    self.refuse(&req.ticket, r);
                    return None;
                }
            },
            Op::Make(mut make) => {
                let allowed = self.paths.upload_dirs(&self.settings);
                for path in make.files() {
                    match sandbox::upload_source(path, &allowed) {
                        Ok(real) => *path = real,
                        Err(reason) => {
                            let r = Refusal {
                                rule: Rule::Files,
                                what: format!("{} {}", req.pump, req.op),
                                reason,
                            };
                            self.refuse(&req.ticket, r);
                            return None;
                        }
                    }
                }
                Op::Make(make)
            }
            op => op,
        };
        if policy::counts_as_message(&op) && !self.state.messages.allows(unix_now(), self.settings.max_messages_per_day) {
            let r = Refusal {
                rule: Rule::Messages,
                what: format!("{} {}", req.pump, req.op),
                reason: format!(
                    "today's {} messages (Second Life time) are used up; the count starts again at midnight Pacific",
                    self.settings.max_messages_per_day
                ),
            };
            self.refuse(&req.ticket, r);
            return None;
        }
        Some(Incoming { op, ticket: req.ticket })
    }

    pub fn answer(&mut self, ticket: &Ticket, body: Llsd) {
        if let Some(m) = ticket.answer(body) {
            self.link.send(m);
        }
    }

    /// Answer `{error, refused, rule}` and post `refused` on IbashoEvents.
    pub fn refuse(&mut self, ticket: &Ticket, r: Refusal) {
        log::info!("agent bridge refused {}: {}", r.what, r.reason);
        self.answer(ticket, r.reply());
        self.emit(Event::Refused(r));
    }

    /// Post an event on its pump, if the client listens to it.
    pub fn emit(&mut self, ev: Event) {
        let pump = ev.pump();
        if !self.command.is_listening(pump) {
            return;
        }
        if self.events_lost && self.command.is_listening(registry::IBASHO_EVENTS) {
            let notice = Refusal {
                rule: Rule::Allowlist,
                what: "events".into(),
                reason: "the client wasn't reading; some events were dropped".into(),
            };
            if self.link.send(leap::Message {
                pump: registry::IBASHO_EVENTS.into(),
                data: notice.event(),
            }) {
                self.events_lost = false;
            }
        }
        if !self.link.send(leap::Message {
            pump: pump.into(),
            data: ev.to_llsd(),
        }) {
            self.events_lost = true;
        }
    }

    /// Whether visible notifications are forwarded and listened to.
    pub fn forwarding_notifications(&self) -> bool {
        self.notify_pump.as_deref().is_some_and(|p| self.command.is_listening(p))
    }

    /// A visible notification, on the pump `LLNotifications forward` named
    /// (LLNotificationsListener's forwarder: `{id, name, type, message,
    /// form, time, ...}`).
    pub fn emit_notification(&mut self, data: Llsd) {
        if !self.forwarding_notifications() {
            return;
        }
        let Some(pump) = self.notify_pump.clone() else {
            return;
        };
        if !self.link.send(leap::Message { pump, data }) {
            self.events_lost = true;
        }
    }

    /// One message went out: count it and keep the count.
    pub fn record_message(&mut self) {
        self.state.messages.record(unix_now());
        if let Err(e) = settings::save(&self.paths.state, &self.state) {
            log::warn!("agent bridge: couldn't save {} ({e})", self.paths.state.display());
        }
    }

    /// The `messages` op's answer: `{date, count, max, left}`.
    pub fn messages(&mut self) -> Llsd {
        let count = self.state.messages.today(unix_now());
        let max = self.settings.max_messages_per_day;
        let mut m = Llsd::new_map();
        m.insert("date", self.state.messages.date.clone());
        m.insert("count", count);
        m.insert("max", max);
        m.insert("left", max.saturating_sub(count));
        m
    }

    /// Lower the message cap (the bridge never raises it) and keep it.
    pub fn lower_message_cap(&mut self, cap: u32) {
        if cap < self.settings.max_messages_per_day {
            self.settings.max_messages_per_day = cap;
            if let Err(e) = settings::save(&self.paths.settings, &self.settings) {
                log::warn!("agent bridge: couldn't save {} ({e})", self.paths.settings.display());
            }
        }
    }
}

#[cfg(test)]
mod tests;
