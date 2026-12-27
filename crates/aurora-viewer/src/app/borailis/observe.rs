//! What the viewer hears, as Ibasho's events: nearby chat from the world's
//! own chat lines (after mutes and the anti-spam filter put them there or
//! not), IMs and teleports from the network events, and the object
//! properties `IbashoObjects` waits for.

use super::super::App;
use super::AgentBridge;
use crate::world::{ChatKind, World};
use aurora_net::NetEvent;
use borailis_bridge::events::{Event, SessionType};
use borailis_bridge::objects::{FullProps, Props};
use std::time::Instant;

// IM dialogs (llinstantmessage.h)
const IM_NOTHING_SPECIAL: u8 = 0;
const IM_SESSION_SEND: u8 = 17;
const IM_FROM_TASK: u8 = 19;
const IM_DO_NOT_DISTURB_AUTO_RESPONSE: u8 = 20;

fn chat_type_number(t: aurora_net::ChatType) -> i32 {
    use aurora_net::ChatType as T;
    match t {
        T::Whisper => 0,
        T::Normal => 1,
        T::Shout => 2,
        T::StartTyping => 4,
        T::StopTyping => 5,
        T::Debug => 6,
        T::Region => 7,
        T::OwnerSay => 8,
        T::Other(n) => n as i32,
    }
}

impl AgentBridge {
    /// One network event, before the world applies it (the receive_event
    /// hook). Only cheap copies of the few events the bridge reports.
    pub(crate) fn observe(&mut self, world: &World, ev: &NetEvent) {
        self.observe_login(ev);
        if self.bridge.is_none() {
            return;
        }
        self.waits.observe(ev);
        match ev {
            NetEvent::ObjectProperties(list) => {
                let now = Instant::now();
                for p in list {
                    self.props.put(
                        p.object_id,
                        Props {
                            name: p.name.clone(),
                            desc: p.description.clone(),
                            owner_id: p.owner_id,
                            group_id: p.group_id,
                            last_owner_id: p.last_owner_id,
                            perms: [p.base_mask, p.owner_mask, p.group_mask, p.everyone_mask, p.next_owner_mask],
                            sale_type: p.sale_type,
                            sale_price: p.sale_price,
                            full: p.full.then(|| FullProps {
                                creator_id: p.creator_id,
                                created: (p.creation_date / 1_000_000) as i64,
                                touch_name: p.touch_name.clone(),
                                sit_name: p.sit_name.clone(),
                            }),
                        },
                        now,
                    );
                }
            }
            NetEvent::MoneyTransaction { .. } => self.money.observe(world.agent_id, ev),
            NetEvent::InstantMessage(im) => self.observe_im(world, im),
            NetEvent::TeleportFinished { .. } => self.heard.push(Event::Teleport {
                success: true,
                reason: None,
            }),
            NetEvent::TeleportFailed { reason, .. } => self.heard.push(Event::Teleport {
                success: false,
                reason: Some(reason.clone()),
            }),
            NetEvent::TeleportAccessBlocked(_) => self.heard.push(Event::Teleport {
                success: false,
                reason: Some("the destination's content rating is above what this account may enter".into()),
            }),
            _ => {}
        }
    }

    fn observe_im(&mut self, world: &World, im: &aurora_net::InstantMessage) {
        if im.from_agent_id == world.agent_id {
            // our own group lines the server echoes back (the `out` event
            // covered them)
            return;
        }
        if im.dialog == IM_FROM_TASK {
            if world.mutes.is_muted_id(&im.from_agent_id) {
                return;
            }
            // the binary bucket carries the object's SLURL
            let slurl = String::from_utf8_lossy(&im.binary_bucket).trim_end_matches('\0').to_owned();
            self.heard.push(Event::ObjectIm {
                object_id: im.from_agent_id,
                owner_id: im.to_agent_id,
                from: im.from_name.clone(),
                message: im.message.clone(),
                slurl,
            });
            return;
        }
        let session_type = match im.dialog {
            IM_NOTHING_SPECIAL | IM_DO_NOT_DISTURB_AUTO_RESPONSE => SessionType::P2p,
            IM_SESSION_SEND if world.mutes.group_chat_muted(&im.session_id) => return,
            IM_SESSION_SEND if im.from_group || world.groups.sessions.get(&im.session_id).is_some_and(|s| s.group) => SessionType::Group,
            IM_SESSION_SEND => SessionType::Conference,
            _ => return,
        };
        if world.mutes.is_muted_id(&im.from_agent_id) {
            return;
        }
        self.heard.push(Event::Im {
            incoming: true,
            session_id: im.session_id,
            session_type,
            session_name: if session_type == SessionType::P2p {
                im.from_name.clone()
            } else {
                String::new()
            },
            other_id: im.from_agent_id,
            from: im.from_name.clone(),
            message: im.message.clone(),
            offline: im.offline,
            dialog: im.dialog as i32,
            timestamp: if im.timestamp > 0 {
                im.timestamp as i64
            } else {
                borailis_bridge::unix_now()
            },
        });
    }
}

impl App {
    /// New lines of the nearby chat since the last frame, as `LLChat`
    /// events: what the world kept, so a blocked resident's line (kept
    /// only for the history) or one the anti-spam filter dropped is not
    /// reported. IM lines shown there are reported as `im`/`object_im`.
    pub(super) fn borailis_chat(&mut self) {
        let clock = &self.world.chat_clock;
        let end = clock.first + self.world.chat.len() as u64;
        let seen = self.agent_bridge.chat_seen.replace((clock.token, end));
        let from = match seen {
            // the same numbering: the lines after what was reported
            Some((token, next)) if token == clock.token => next.max(clock.first),
            // the first look, or a new list: nothing old is reported
            _ => return,
        };
        if from >= end {
            return;
        }
        let me = self.world.agent_id;
        let mut events = Vec::new();
        for line in self.world.chat.iter().skip((from - clock.first) as usize) {
            if line.blocked {
                continue;
            }
            let (chat_type, source, from_id) = match line.kind {
                ChatKind::Local(t) => (t, 1, line.source),
                ChatKind::Object(t) => (t, 2, line.source),
                ChatKind::Own(t) => (t, 1, me),
                _ => continue,
            };
            events.push(Event::Chat {
                from: line.from.clone(),
                from_id,
                message: line.text.clone(),
                chat_type: chat_type_number(chat_type),
                source,
            });
        }
        if let Some(b) = self.agent_bridge.bridge.as_mut() {
            for ev in events {
                b.emit(ev);
            }
        }
    }
}
