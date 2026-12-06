//! Notifications for the agent: Aurora's notification center
//! (`world::notifications`) as Linden Lab's viewer forwards them over LEAP
//! (LLNotificationsListener: `{id, name, type, message, form, time, ...}`),
//! under the names and button names its templates give (notifications.xml:
//! ScriptDialog, ScriptQuestion, TeleportOffered, OfferFriendship,
//! UserGiveItem...), so Ibasho's rules, which answer some by name and only
//! dismiss the rest, apply as written. Answers go through
//! `World::respond_notification`, the interface's own path.
//!
//! Stricter than the person's own buttons, whatever the client asks: no
//! answer opens a web page (llLoadURL's "Go to page"), changes the content
//! rating, or picks up a voice call. Those can only be dismissed.

use super::super::App;
use crate::world::notifications::{Data, Kind, Notification, Response};
use borailis_bridge::Llsd;
use borailis_bridge::request::error;
use uuid::Uuid;

/// The high half of a notification's id on the wire: "BORAILIS".
const ID_SPACE: u64 = 0x424f_5241_494c_4953;

pub(super) fn wire_id(id: u64) -> Uuid {
    Uuid::from_u64_pair(ID_SPACE, id)
}

fn local_id(id: &Uuid) -> Option<u64> {
    let (hi, lo) = id.as_u64_pair();
    (hi == ID_SPACE).then_some(lo)
}

/// The button names that stand for each answer, per kind of notification.
struct Shape {
    name: &'static str,
    kind: &'static str,
    /// (button name, what it does)
    buttons: Vec<(String, Answer)>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Answer {
    Accept,
    Decline,
    Dismiss,
    Block,
    /// A script dialog's button, by index.
    Button(usize),
    /// llTextBox: the text comes with the answer.
    Text,
}

/// What a notification looks like to the agent; `None` for what isn't
/// forwarded (messages, presence, the viewer's own notices).
fn shape(n: &Notification) -> Option<Shape> {
    use Answer::*;
    let b = |pairs: &[(&str, Answer)]| pairs.iter().map(|(n, a)| (n.to_string(), *a)).collect::<Vec<_>>();
    Some(match &n.data {
        Data::Dialog { buttons, .. } => {
            let mut list: Vec<(String, Answer)> = buttons.iter().enumerate().map(|(i, l)| (l.clone(), Button(i))).collect();
            list.extend(b(&[("Ignore", Dismiss), ("Block", Block)]));
            Shape {
                name: "ScriptDialog",
                kind: "notify",
                buttons: list,
            }
        }
        Data::TextBox { .. } => Shape {
            name: "ScriptDialog",
            kind: "notify",
            buttons: b(&[("!!llTextBox!!", Text), ("Ignore", Dismiss), ("Block", Block)]),
        },
        Data::Permissions { experience, caution, .. } => Shape {
            // a caution (taking L$...) is a name Ibasho only dismisses
            name: if caution.is_some() {
                "ScriptQuestionCaution"
            } else if experience.is_some() {
                "ScriptQuestionExperience"
            } else {
                "ScriptQuestion"
            },
            kind: "notify",
            buttons: b(&[("Yes", Accept), ("No", Decline), ("Mute", Block)]),
        },
        Data::Lure { change_rating, .. } => Shape {
            name: if *change_rating {
                "TeleportOffered_MaturityExceeded"
            } else {
                "TeleportOffered"
            },
            kind: "offer",
            buttons: if *change_rating {
                b(&[("Cancel", Decline)])
            } else {
                b(&[("Teleport", Accept), ("Cancel", Decline)])
            },
        },
        Data::TeleportRequest { .. } => Shape {
            name: "TeleportRequest",
            kind: "offer",
            buttons: b(&[("Yes", Accept), ("No", Decline)]),
        },
        Data::Friend { .. } => Shape {
            name: "OfferFriendship",
            kind: "offer",
            buttons: b(&[("Accept", Accept), ("Decline", Decline)]),
        },
        Data::CallingCard { .. } => Shape {
            name: "OfferCallingCard",
            kind: "offer",
            buttons: b(&[("Accept", Accept), ("Decline", Decline)]),
        },
        Data::Inventory { task, .. } => Shape {
            name: if *task { "ObjectGiveItem" } else { "UserGiveItem" },
            kind: "offer",
            buttons: if *task {
                b(&[("Keep", Accept), ("Discard", Decline), ("Mute", Block)])
            } else {
                b(&[("Keep", Accept), ("Discard", Decline)])
            },
        },
        Data::Group { confirming, .. } => Shape {
            name: if *confirming { "JoinGroupCanAfford" } else { "JoinGroup" },
            kind: "offer",
            buttons: b(&[("Join", Accept), ("Decline", Decline)]),
        },
        Data::GroupNotice { attachment, .. } => Shape {
            name: "GroupNotice",
            kind: "notify",
            buttons: if attachment.is_some() {
                b(&[("Keep", Accept), ("OK", Dismiss)])
            } else {
                b(&[("OK", Dismiss)])
            },
        },
        // never opened from here: dismissed only
        Data::Url(_) => Shape {
            name: "LoadWebPage",
            kind: "notify",
            buttons: b(&[("Cancel", Dismiss)]),
        },
        Data::MaturityChange { .. } => Shape {
            name: "TeleportEntryAccessBlocked",
            kind: "alertmodal",
            buttons: b(&[("Cancel", Dismiss)]),
        },
        Data::Call { .. } => Shape {
            name: "VoiceInviteP2P",
            kind: "notify",
            buttons: b(&[("Decline", Decline)]),
        },
        Data::RegionMessage { .. } => Shape {
            name: "GodMessage",
            kind: "notify",
            buttons: b(&[("OK", Dismiss)]),
        },
        Data::RegionRestart => Shape {
            name: "RegionRestartMinutes",
            kind: "notify",
            buttons: b(&[("OK", Dismiss)]),
        },
        Data::None if matches!(n.kind, Kind::Alert) => Shape {
            name: "AlertMessage",
            kind: "alertmodal",
            buttons: b(&[("OK", Dismiss)]),
        },
        Data::None if matches!(n.kind, Kind::Info) => Shape {
            name: "SystemMessageTip",
            kind: "notifytip",
            buttons: b(&[("OK", Dismiss)]),
        },
        _ => return None,
    })
}

/// The forwarded map of one notification.
fn describe(n: &Notification, s: &Shape) -> Llsd {
    let mut m = Llsd::new_map();
    m.insert("id", wire_id(n.id));
    m.insert("name", s.name);
    m.insert("type", s.kind);
    m.insert("title", n.title.clone());
    let message = if n.body.trim().is_empty() {
        n.title.clone()
    } else {
        n.body.clone()
    };
    m.insert("message", message);
    let form: Vec<Llsd> = s
        .buttons
        .iter()
        .map(|(name, _)| {
            let mut b = Llsd::new_map();
            b.insert("name", name.clone());
            b.insert("text", name.clone());
            b.insert("type", "button");
            b
        })
        .collect();
    m.insert("form", Llsd::Array(form));
    let time: chrono::DateTime<chrono::Utc> = n.time.into();
    m.insert("time", time.format("%Y-%m-%dT%H:%M:%SZ").to_string());
    match &n.data {
        Data::Dialog {
            object,
            object_name,
            channel,
            ..
        } => {
            m.insert("object_id", *object);
            m.insert("object_name", object_name.clone());
            m.insert("channel", *channel);
        }
        Data::TextBox { object, channel, .. } => {
            m.insert("object_id", *object);
            m.insert("channel", *channel);
        }
        Data::Permissions { task, questions, .. } => {
            m.insert("object_id", *task);
            m.insert("questions", *questions);
        }
        Data::Lure { from, .. }
        | Data::TeleportRequest { from, .. }
        | Data::Friend { from, .. }
        | Data::CallingCard { from, .. }
        | Data::RegionMessage { from, .. } => {
            m.insert("from_id", *from);
        }
        Data::Inventory { from, .. } => {
            m.insert("from_id", *from);
        }
        Data::Group { group, fee, .. } => {
            m.insert("group_id", *group);
            m.insert("fee", *fee);
        }
        Data::GroupNotice { group, .. } => {
            m.insert("group_id", *group);
        }
        _ => {}
    }
    m
}

impl App {
    /// Once a frame: the notifications not yet forwarded, once the client
    /// asked for them (LLNotifications forward). Those already waiting then
    /// go too, as the Second Life viewer shows them again at login.
    pub(super) fn borailis_notifications(&mut self) {
        let Some(bridge) = self.agent_bridge.bridge.as_mut() else {
            return;
        };
        if !bridge.forwarding_notifications() {
            return;
        }
        let seen = &mut self.agent_bridge.notified;
        let mut out = Vec::new();
        for n in &self.world.notifications.list {
            if n.transient || seen.contains(&n.id) {
                continue;
            }
            seen.insert(n.id);
            if let Some(s) = shape(n) {
                out.push(describe(n, &s));
            }
        }
        // the answered ones leave the list: forget them, so the set stays small
        if seen.len() > 512 {
            let live: std::collections::HashSet<u64> = self.world.notifications.list.iter().map(|n| n.id).collect();
            seen.retain(|id| live.contains(id));
        }
        for data in out {
            bridge.emit_notification(data);
        }
    }

    /// LLNotifications respond and cancel.
    pub(super) fn borailis_respond(&mut self, id: &Uuid, response: Option<&Llsd>) -> Llsd {
        let Some(local) = local_id(id) else {
            return error("no such notification");
        };
        let Some(n) = self.world.notifications.list.iter().find(|n| n.id == local) else {
            return error("that notification is gone (answered, or timed out)");
        };
        let Some(s) = shape(n) else {
            return error("that notification isn't one the agent answers");
        };
        let answer = match response {
            // cancel: dismissed without an answer
            None => Answer::Dismiss,
            Some(r) => {
                let map = r.as_map().cloned().unwrap_or_default();
                let pressed = map
                    .iter()
                    .find(|(name, v)| s.buttons.iter().any(|(b, _)| b == *name) && (v.as_bool() || matches!(v, Llsd::String(_))));
                let Some((name, value)) = pressed else {
                    let names: Vec<&str> = s.buttons.iter().map(|(b, _)| b.as_str()).collect();
                    return error(format!("press one of: {}", names.join(", ")));
                };
                let answer = s
                    .buttons
                    .iter()
                    .find(|(b, _)| b == name)
                    .map(|(_, a)| *a)
                    .unwrap_or(Answer::Dismiss);
                if answer == Answer::Text {
                    let text = match value {
                        Llsd::String(t) => t.clone(),
                        _ => String::new(),
                    };
                    if let Some(n) = self.world.notifications.list.iter_mut().find(|n| n.id == local) {
                        n.text = text;
                    }
                }
                answer
            }
        };
        let r = match answer {
            Answer::Accept => Response::Accept,
            Answer::Decline => Response::Decline,
            Answer::Dismiss => Response::Dismiss,
            Answer::Block => Response::Block,
            Answer::Button(i) => Response::Button(i),
            Answer::Text => Response::SendText,
        };
        let (commands, _) = self.world.respond_notification(local, r);
        for c in commands {
            self.send(c);
        }
        Llsd::new_map()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wire_ids_round_trip_and_reject_foreign_ones() {
        assert_eq!(local_id(&wire_id(42)), Some(42));
        assert_eq!(local_id(&Uuid::new_v4()), None);
    }
}
