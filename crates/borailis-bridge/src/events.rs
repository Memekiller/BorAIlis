//! Events as Ibasho's clients expect them: `IbashoEvents` maps with `event`
//! (viewer/README.md, "IbashoEvents"), and the stock pumps' shapes Ibasho's
//! daemon reads (`LLChat`: from, from_id, message, chat_type, source;
//! `LLTeleport`: success; `StartupState`: str).

use crate::policy::Refusal;
use aurora_llsd::Llsd;
use uuid::Uuid;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionType {
    P2p,
    Group,
    Conference,
}

impl SessionType {
    pub fn name(self) -> &'static str {
        match self {
            SessionType::P2p => "p2p",
            SessionType::Group => "group",
            SessionType::Conference => "conference",
        }
    }
}

/// Why a `move` ended (Ibasho: time stop replaced locked).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MoveEnd {
    Time,
    Stop,
    Replaced,
    Locked,
}

impl MoveEnd {
    pub fn name(self) -> &'static str {
        match self {
            MoveEnd::Time => "time",
            MoveEnd::Stop => "stop",
            MoveEnd::Replaced => "replaced",
            MoveEnd::Locked => "locked",
        }
    }
}

/// Where the avatar is, as `move` replies and `move_done` report it.
#[derive(Debug, Clone, PartialEq)]
pub struct Whereabouts {
    pub pos: [f32; 3],
    pub region: String,
    /// Compass degrees: 0 north, 90 east.
    pub heading: f32,
    pub sitting: bool,
    pub flying: bool,
}

impl Whereabouts {
    pub fn fill(&self, m: &mut Llsd) {
        m.insert("pos", vec3(self.pos));
        m.insert("region", self.region.clone());
        m.insert("heading", self.heading as f64);
        m.insert("sitting", self.sitting);
        m.insert("flying", self.flying);
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    Chat {
        from: String,
        from_id: Uuid,
        message: String,
        /// 0 whisper, 1 say, 2 shout, 4/5 typing start/stop, 8 owner say
        chat_type: i32,
        /// 1 an avatar, 2 an object (0 the system)
        source: i32,
    },
    Im {
        incoming: bool,
        session_id: Uuid,
        session_type: SessionType,
        session_name: String,
        /// The sender (incoming) or the recipient (outgoing).
        other_id: Uuid,
        /// The sender's name (incoming only).
        from: String,
        message: String,
        offline: bool,
        dialog: i32,
        timestamp: i64,
    },
    ObjectIm {
        object_id: Uuid,
        owner_id: Uuid,
        from: String,
        message: String,
        slurl: String,
    },
    MoveDone {
        id: i32,
        reason: MoveEnd,
        secs: f32,
        moved: f32,
        at: Whereabouts,
    },
    Teleport {
        success: bool,
        reason: Option<String>,
    },
    StartupState(&'static str),
    /// The autopilot (a walk or a follow) ended: whether it got there.
    Autopilot {
        success: bool,
    },
    /// L$ that came in or went out.
    Money {
        balance: i32,
        amount: i32,
        /// The transaction's type (MoneyData TransactionType).
        kind: i32,
        source: Uuid,
        dest: Uuid,
        incoming: bool,
        item: String,
        desc: String,
    },
    /// A new object answered one of our create, rez or duplicate requests.
    ObjectCreated {
        id: Uuid,
        local_id: u32,
        pos: [f32; 3],
        modify_error: Option<String>,
    },
    /// An answer to `IbashoObjects request`: the object, as `get` tells it.
    ObjectProperties(Llsd),
    Refused(Refusal),
}

pub fn vec3(v: [f32; 3]) -> Llsd {
    Llsd::Array(v.iter().map(|c| Llsd::Real(*c as f64)).collect())
}

impl Event {
    pub fn pump(&self) -> &'static str {
        match self {
            Event::Chat { .. } => "LLChat",
            Event::Teleport { .. } => "LLTeleport",
            Event::StartupState(_) => "StartupState",
            Event::Autopilot { .. } => "LLAutopilot",
            _ => crate::registry::IBASHO_EVENTS,
        }
    }

    pub fn to_llsd(&self) -> Llsd {
        let mut m = Llsd::new_map();
        match self {
            Event::Chat {
                from,
                from_id,
                message,
                chat_type,
                source,
            } => {
                m.insert("from", from.clone());
                m.insert("from_id", *from_id);
                m.insert("message", message.clone());
                m.insert("chat_type", *chat_type);
                m.insert("source", *source);
            }
            Event::Im {
                incoming,
                session_id,
                session_type,
                session_name,
                other_id,
                from,
                message,
                offline,
                dialog,
                timestamp,
            } => {
                m.insert("event", "im");
                m.insert("dir", if *incoming { "in" } else { "out" });
                m.insert("session_id", *session_id);
                m.insert("session_type", session_type.name());
                m.insert("session_name", session_name.clone());
                if *incoming {
                    m.insert("from_id", *other_id);
                    m.insert("from", from.clone());
                } else {
                    m.insert("to_id", *other_id);
                }
                m.insert("message", message.clone());
                m.insert("offline", *offline);
                m.insert("dialog", *dialog);
                m.insert("timestamp", Llsd::Real(*timestamp as f64));
            }
            Event::ObjectIm {
                object_id,
                owner_id,
                from,
                message,
                slurl,
            } => {
                m.insert("event", "object_im");
                m.insert("object_id", *object_id);
                m.insert("owner_id", *owner_id);
                m.insert("from", from.clone());
                m.insert("message", message.clone());
                m.insert("slurl", slurl.clone());
            }
            Event::MoveDone {
                id,
                reason,
                secs,
                moved,
                at,
            } => {
                m.insert("event", "move_done");
                m.insert("id", *id);
                m.insert("reason", reason.name());
                m.insert("secs", *secs as f64);
                m.insert("moved", *moved as f64);
                at.fill(&mut m);
            }
            Event::Teleport { success, reason } => {
                m.insert("success", *success);
                if let Some(r) = reason {
                    m.insert("reason", r.clone());
                }
            }
            Event::StartupState(s) => {
                m.insert("str", *s);
            }
            Event::Autopilot { success } => {
                m.insert("success", *success);
            }
            Event::Money {
                balance,
                amount,
                kind,
                source,
                dest,
                incoming,
                item,
                desc,
            } => {
                m.insert("event", "money");
                m.insert("balance", *balance);
                m.insert("amount", *amount);
                m.insert("type", *kind);
                m.insert("source_id", *source);
                m.insert("dest_id", *dest);
                m.insert("dir", if *incoming { "in" } else { "out" });
                m.insert("item", item.clone());
                m.insert("desc", desc.clone());
            }
            Event::ObjectCreated {
                id,
                local_id,
                pos,
                modify_error,
            } => {
                m.insert("event", "object_created");
                m.insert("id", *id);
                m.insert("local_id", *local_id);
                m.insert("pos", vec3(*pos));
                m.insert("requested", true);
                if let Some(e) = modify_error {
                    m.insert("modify_error", e.clone());
                }
            }
            Event::ObjectProperties(object) => {
                m = object.clone();
                m.insert("event", "object_properties");
            }
            Event::Refused(r) => return r.event(),
        }
        m
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn im_shapes_follow_ibasho() {
        let id = Uuid::new_v4();
        let ev = Event::Im {
            incoming: true,
            session_id: id,
            session_type: SessionType::P2p,
            session_name: "Ann".into(),
            other_id: id,
            from: "Ann".into(),
            message: "hi".into(),
            offline: false,
            dialog: 0,
            timestamp: 5,
        };
        assert_eq!(ev.pump(), "IbashoEvents");
        let m = ev.to_llsd();
        assert_eq!(m.get("event"), &Llsd::from("im"));
        assert_eq!(m.get("dir"), &Llsd::from("in"));
        assert_eq!(m.get("from_id"), &Llsd::Uuid(id));
        assert!(!m.has("to_id"));
        let mut ev = ev;
        if let Event::Im { incoming, .. } = &mut ev {
            *incoming = false;
        }
        let out = ev.to_llsd();
        assert_eq!(out.get("dir"), &Llsd::from("out"));
        assert!(out.has("to_id") && !out.has("from_id"));
    }

    #[test]
    fn chat_teleport_startup_and_move_done() {
        let chat = Event::Chat {
            from: "Ann".into(),
            from_id: Uuid::nil(),
            message: "hello".into(),
            chat_type: 1,
            source: 1,
        };
        assert_eq!(chat.pump(), "LLChat");
        assert!(!chat.to_llsd().has("event"));
        assert_eq!(
            Event::StartupState("STATE_STARTED").to_llsd().get("str"),
            &Llsd::from("STATE_STARTED")
        );
        assert!(
            Event::Teleport {
                success: true,
                reason: None
            }
            .to_llsd()
            .get("success")
            .as_bool()
        );
        let done = Event::MoveDone {
            id: 3,
            reason: MoveEnd::Time,
            secs: 1.0,
            moved: 2.5,
            at: Whereabouts {
                pos: [1.0, 2.0, 3.0],
                region: "R".into(),
                heading: 90.0,
                sitting: false,
                flying: false,
            },
        }
        .to_llsd();
        assert_eq!(done.get("event"), &Llsd::from("move_done"));
        assert_eq!(done.get("reason"), &Llsd::from("time"));
        assert_eq!(done.get("pos").len(), 3);
    }
}
