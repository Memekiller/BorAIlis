// Original copyright notices of the code this file ports or follows, from
// Firestorm's sources (indra/):
//   [Firestorm] newview/llfloaterdisplayname.cpp
//     Copyright (C) 2010, Linden Research, Inc.
//     originally LGPL 2.1 only
// Firestorm's changes to these sources: Copyright (C) The Phoenix Firestorm
// Project, Inc. Translated to Rust and modified by the BorAIlis contributors
// (a modified version of Aurora Viewer) from December 2026 on (dates in the
// Git history). LGPL 2.1 code is distributed here under GPL-3.0-or-later.
// See NOTICE.md.

//! Conversations, offers, groups and profiles for the agent, by the
//! functions the interface's own buttons call.

use super::super::App;
use super::waits::{Step, Wait};
use aurora_net::NetEvent;
use aurora_net::land::{LandCommand, LandEvent};
use aurora_net::{NetCommand, profile};
use borailis_bridge::Llsd;
use borailis_bridge::events::Event;
use borailis_bridge::request::{Ticket, error};
use std::time::Duration;
use uuid::Uuid;

/// IM_LURE_REQUEST ("request teleport", llinstantmessage.h).
const IM_TELEPORT_REQUEST: u8 = 26;

pub(super) struct ProfileSave {
    pub about: Option<String>,
    pub image: Option<Uuid>,
    /// The profile was asked back for, to see what the grid kept.
    pub asked: bool,
}

/// How long a refusal of the profile's save may take, before it is asked
/// back for.
const SAVE_SETTLES: Duration = Duration::from_secs(2);

fn ok() -> Llsd {
    Llsd::new_map()
}

fn unix(t: std::time::SystemTime) -> f64 {
    t.duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64())
}

/// `YYYY-MM-DD` of a Unix time, or `MM-DD` when they hide their age.
fn birthday(born: f64, hidden: bool) -> Option<String> {
    let d = chrono::DateTime::from_timestamp(born as i64, 0)?;
    Some(d.format(if hidden { "%m-%d" } else { "%Y-%m-%d" }).to_string())
}

pub(super) fn avatars_step(query: &str, limit: usize, landed: &[NetEvent]) -> Step {
    for ev in landed {
        let NetEvent::Land(LandEvent::AvatarSearch { query: q, results }) = ev else {
            continue;
        };
        if q != query {
            continue;
        }
        let Some(found) = results else {
            return Step::Done(error("the people search failed"));
        };
        let list = found
            .iter()
            .take(limit)
            .map(|a| {
                let mut m = Llsd::new_map();
                m.insert("id", a.id);
                m.insert("username", a.username.clone());
                m.insert("display_name", a.display_name.clone());
                m
            })
            .collect();
        let mut m = Llsd::new_map();
        m.insert("avatars", Llsd::Array(list));
        return Step::Done(m);
    }
    Step::Waiting
}

/// A message this fresh crossed the agent's own on the way: it was written
/// without having seen it. (The quickest true answers seen took about 3 s.)
const CROSSED: std::time::Duration = std::time::Duration::from_secs(2);

/// How many of `unread` messages an answer leaves unread, from the ages of
/// the received ones, newest first.
fn crossed(unread: usize, ages: impl Iterator<Item = std::time::Duration>) -> usize {
    ages.take(unread).take_while(|a| *a < CROSSED).count()
}

impl App {
    /// The conversation an Ibasho session id names, as the world keeps it: a
    /// group's or a conference's own id, a resident's for a 1:1 one.
    fn borailis_conversation(&self, session: Uuid) -> Option<Uuid> {
        let me = self.world.agent_id;
        self.world.social.ims.iter().map(|s| s.other).find(|&o| {
            if self.world.is_group_session(&o) {
                o == session
            } else {
                Uuid::from_u128(o.as_u128() ^ me.as_u128()) == session
            }
        })
    }

    pub(super) fn borailis_history(&self, session: Uuid, count: usize) -> Llsd {
        use crate::world::ChatKind;
        let Some(key) = self.borailis_conversation(session) else {
            return error("no such conversation open");
        };
        let Some(s) = self.world.social.ims.iter().find(|s| s.other == key) else {
            return error("no such conversation open");
        };
        let me = self.world.agent_id;
        let mut lines: Vec<Llsd> = s
            .lines
            .iter()
            .rev()
            .filter(|l| !l.blocked)
            .filter_map(|l| {
                let from_id = match l.kind {
                    ChatKind::Im | ChatKind::ObjectIm => l.source,
                    ChatKind::Own(_) => me,
                    _ => return None,
                };
                let mut m = Llsd::new_map();
                m.insert("from", l.from.clone());
                m.insert("from_id", from_id);
                m.insert("message", l.text.clone());
                let local: chrono::DateTime<chrono::Local> = l.time.into();
                m.insert("time", local.format("%Y/%m/%d %H:%M").to_string());
                m.insert("timestamp", unix(l.time).floor());
                Some(m)
            })
            .take(count)
            .collect();
        lines.reverse();
        let mut m = Llsd::new_map();
        m.insert("session", self.borailis_session(s));
        m.insert("messages", Llsd::Array(lines));
        m
    }

    pub(super) fn borailis_mark_read(&mut self, session: Uuid) -> Llsd {
        let Some(key) = self.borailis_conversation(session) else {
            return error("no such conversation open");
        };
        if let Some(s) = self.world.social.ims.iter_mut().find(|s| s.other == key) {
            s.unread = 0;
        }
        self.world.acknowledge_read_messages();
        ok()
    }

    /// The agent wrote in a conversation: what it had there is read. It
    /// mostly answers from Ibasho's live events, without `history`, and the
    /// count would stay up for good.
    pub(super) fn borailis_answered(&mut self, key: Uuid) {
        let me = self.world.agent_id;
        if let Some(s) = self.world.social.ims.iter_mut().find(|s| s.other == key) {
            let now = std::time::SystemTime::now();
            let theirs = s.lines.iter().rev().filter(|l| !l.blocked && l.source != me);
            let ages = theirs
                .filter(|l| matches!(l.kind, crate::world::ChatKind::Im | crate::world::ChatKind::ObjectIm))
                .map(|l| now.duration_since(l.time).unwrap_or_default());
            s.unread = crossed(s.unread, ages);
        }
        self.world.acknowledge_read_messages();
    }

    pub(super) fn borailis_leave(&mut self, session: Uuid) -> Llsd {
        let Some(key) = self.borailis_conversation(session) else {
            return error("no such conversation open");
        };
        self.chat_ui.close_im(&mut self.world, key);
        ok()
    }

    pub(super) fn borailis_conference(&mut self, ticket: Ticket, ids: Vec<Uuid>, message: Option<String>) {
        let me = self.world.agent_id;
        let mut others = ids;
        others.retain(|id| *id != me && !id.is_nil());
        others.sort_unstable();
        others.dedup();
        if others.len() < 2 {
            self.borailis_answer(&ticket, error("a conference takes two other residents or more; use send for one"));
            return;
        }
        let before: std::collections::HashSet<Uuid> = self.world.calls.conferences.keys().copied().collect();
        self.world.start_text_conference(others);
        let temp = self.world.calls.conferences.keys().copied().find(|k| !before.contains(k));
        match temp {
            Some(temp) => self.agent_bridge.waits.push(ticket, 20.0, Wait::Conference { temp, message }),
            None => self.borailis_answer(&ticket, error("the conference didn't start (refused by the restrictions in force)")),
        }
    }

    pub(super) fn borailis_conference_step(&mut self, temp: Uuid, message: &mut Option<String>, landed: &[NetEvent]) -> Step {
        for ev in landed {
            let NetEvent::SessionStarted {
                temp_session,
                session,
                success,
                error: reason,
                ..
            } = ev
            else {
                continue;
            };
            if *temp_session != temp {
                continue;
            }
            if !success {
                return Step::Done(error(format!("the server didn't start the conference ({reason})")));
            }
            if let Some(text) = message.take() {
                self.world.send_session_im(*session, &text);
                if let Some(b) = self.agent_bridge.bridge.as_mut() {
                    b.record_message();
                }
                self.borailis_emit(Event::Im {
                    incoming: false,
                    session_id: *session,
                    session_type: borailis_bridge::events::SessionType::Conference,
                    session_name: self.world.session_title(session),
                    other_id: *session,
                    from: String::new(),
                    message: text,
                    offline: false,
                    dialog: 0,
                    timestamp: borailis_bridge::unix_now(),
                });
            }
            let mut m = Llsd::new_map();
            m.insert("session_id", *session);
            return Step::Done(m);
        }
        Step::Waiting
    }

    fn borailis_count_message(&mut self) {
        if let Some(b) = self.agent_bridge.bridge.as_mut() {
            b.record_message();
        }
    }

    pub(super) fn borailis_offer_friendship(&mut self, to: Uuid, message: String) -> Llsd {
        if to == self.world.agent_id {
            return error("that's you");
        }
        if self.world.social.is_friend(&to) {
            return error("already friends");
        }
        let folder = self.world.calling_card_folder();
        self.send(crate::ui::contacts::friendship_offer(to, message, folder));
        self.world.friendship_offer_sent(to);
        self.borailis_count_message();
        ok()
    }

    pub(super) fn borailis_offer_teleport(&mut self, ids: Vec<Uuid>, message: &str) -> Llsd {
        if !ids.iter().all(|id| self.world.rlva_can_offer_teleport(*id)) {
            return error("refused by the restrictions in force");
        }
        let cmd = self.world.offer_teleport(ids, message);
        self.send(cmd);
        self.borailis_count_message();
        ok()
    }

    pub(super) fn borailis_request_teleport(&mut self, to: Uuid, message: String) -> Llsd {
        self.send(NetCommand::SendImDialog {
            to,
            dialog: IM_TELEPORT_REQUEST,
            id: Uuid::nil(),
            message,
            bucket: Vec::new(),
        });
        self.borailis_count_message();
        ok()
    }

    /// Join, leave or wear a group: `@setgroup` keeps the active one.
    pub(super) fn borailis_group(&mut self, cmd: NetCommand) -> Llsd {
        let member = |id: &Uuid| self.world.groups.groups.iter().any(|g| g.id == *id);
        match &cmd {
            NetCommand::ActivateGroup(g) if !g.is_nil() && !member(g) => return error("not a member of that group"),
            NetCommand::LeaveGroup(g) if !member(g) => return error("not a member of that group"),
            NetCommand::ActivateGroup(_) if !self.world.rlva_can_change_group() => {
                return error("refused by the restrictions in force");
            }
            _ => {}
        }
        self.send(cmd);
        ok()
    }

    /// The names known now, by id.
    pub(super) fn borailis_known_names(&self, ids: &[Uuid]) -> Llsd {
        let mut names = Llsd::new_map();
        for id in ids {
            if let Some(n) = self.borailis_name(id) {
                names.insert(id.to_string(), n);
            }
        }
        let mut m = Llsd::new_map();
        m.insert("names", names);
        m
    }

    pub(super) fn borailis_names(&mut self, ticket: Ticket, ids: Vec<Uuid>, timeout: f32) {
        let unknown: Vec<Uuid> = ids.iter().copied().filter(|id| self.borailis_name(id).is_none()).collect();
        if !unknown.is_empty() {
            self.send(NetCommand::RequestNames(unknown.clone()));
            self.send(NetCommand::RequestDisplayNames(unknown));
        }
        self.agent_bridge.waits.push(ticket, timeout, Wait::Names(ids));
    }

    pub(super) fn borailis_find_avatars(&mut self, ticket: Ticket, name: String, limit: usize, timeout: f32) {
        self.send(NetCommand::Land(LandCommand::AvatarSearch { query: name.clone() }));
        self.agent_bridge.waits.push(ticket, timeout, Wait::Avatars { query: name, limit });
    }

    pub(super) fn borailis_profile(&mut self, ticket: Ticket, id: Uuid, timeout: f32) {
        self.send(NetCommand::RequestProfile(id));
        if self.borailis_name(&id).is_none() {
            self.send(NetCommand::RequestNames(vec![id]));
            self.send(NetCommand::RequestDisplayNames(vec![id]));
        }
        self.agent_bridge.waits.push(ticket, timeout, Wait::Profile(id));
    }

    pub(super) fn borailis_profile_step(&self, id: Uuid, landed: &[NetEvent]) -> Step {
        for ev in landed {
            if let NetEvent::AvatarProfile(p) = ev
                && p.id == id
            {
                return Step::Done(self.borailis_profile_reply(p));
            }
        }
        Step::Waiting
    }

    fn borailis_profile_reply(&self, p: &profile::AvatarProfile) -> Llsd {
        let mut m = self.borailis_name(&p.id).unwrap_or_else(Llsd::new_map);
        m.insert("id", p.id);
        m.insert("about", p.sl_about.clone());
        let hidden = p.hide_age == Some(true) && p.id != self.world.agent_id;
        if let Some(born) = p.born.and_then(|b| birthday(b, hidden)) {
            m.insert("born", born);
        }
        if hidden {
            m.insert("age_hidden", true);
        }
        m.insert("image_id", p.sl_image);
        m.insert("partner_id", p.partner);
        m.insert("first_life", p.fl_about.clone());
        m.insert("first_life_image_id", p.fl_image);
        m.insert(
            "account",
            if p.caption_text.is_empty() {
                match p.caption_index {
                    0 => "Resident",
                    1 => "Trial",
                    2 => "Charter Member",
                    _ => "Linden Lab Employee",
                }
                .to_owned()
            } else {
                p.caption_text.clone()
            },
        );
        let flag = |bit: u32| p.flags & bit != 0;
        m.insert("online", p.online.unwrap_or(flag(profile::flags::ONLINE)));
        m.insert("allow_publish", flag(profile::flags::ALLOW_PUBLISH));
        m.insert("identified", flag(profile::flags::IDENTIFIED));
        m.insert("transacted", flag(profile::flags::TRANSACTED));
        let pair = |id: Uuid, name: &str| {
            let mut g = Llsd::new_map();
            g.insert("id", id);
            g.insert("name", name.to_owned());
            g
        };
        m.insert("groups", Llsd::Array(p.groups.iter().map(|g| pair(g.id, &g.name)).collect()));
        m.insert("picks", Llsd::Array(p.picks.iter().map(|(id, n)| pair(*id, n)).collect()));
        if !p.customer_type.is_empty() {
            m.insert("customer_type", p.customer_type.clone());
        }
        if let Some(n) = p.notes.as_ref().filter(|n| !n.is_empty()) {
            m.insert("notes", n.clone());
        }
        if p.id == self.world.agent_id
            && let Some(next) = self.borailis_name_locked_until()
        {
            m.insert("display_name_next_change", next);
        }
        m
    }

    /// Until when our display name can't change, if it can't now.
    fn borailis_name_locked_until(&self) -> Option<f64> {
        let me = self.world.social.avatar_names.get(&self.world.agent_id)?;
        (me.next_update > unix(std::time::SystemTime::now())).then_some(me.next_update)
    }

    pub(super) fn borailis_set_profile(&mut self, ticket: Ticket, about: Option<String>, image: Option<Uuid>, timeout: f32) {
        let mut data = Llsd::new_map();
        if let Some(a) = &about {
            data.insert("sl_about_text", a.clone());
        }
        if let Some(i) = image {
            data.insert("sl_image_id", i);
        }
        let cmd = self.world.save_profile(self.world.agent_id, data);
        self.send(cmd);
        self.agent_bridge.waits.push(
            ticket,
            timeout,
            Wait::ProfileSaved(ProfileSave {
                about,
                image,
                asked: false,
            }),
        );
    }

    /// The grid answers a save only when it fails: the profile is asked back
    /// for, and must hold what was saved.
    pub(super) fn borailis_profile_saved_step(&mut self, save: &mut ProfileSave, landed: &[NetEvent], waited: Duration) -> Step {
        let me = self.world.agent_id;
        for ev in landed {
            match ev {
                NetEvent::ProfileSaveFailed { target, reason } if *target == me => {
                    return Step::Done(error(format!("the grid refused the profile ({reason})")));
                }
                NetEvent::AvatarProfile(p) if p.id == me && save.asked => {
                    let same = save.about.as_ref().is_none_or(|a| p.sl_about.trim_end() == a.trim_end())
                        && save.image.is_none_or(|i| p.sl_image == i);
                    return Step::Done(if same {
                        ok()
                    } else {
                        error("the grid kept something else than what was saved")
                    });
                }
                _ => {}
            }
        }
        if !save.asked && waited >= SAVE_SETTLES {
            save.asked = true;
            self.send(NetCommand::RequestProfile(me));
        }
        Step::Waiting
    }

    pub(super) fn borailis_set_display_name(&mut self, ticket: Ticket, name: String, timeout: f32) {
        let Some(me) = self.world.social.avatar_names.get(&self.world.agent_id) else {
            self.borailis_answer(&ticket, error("our own name isn't known yet; try again"));
            return;
        };
        let old = me.display_name.clone();
        // the username typed as a display name is a reset (LLFloaterDisplayName::onSave)
        let new = if name == me.legacy_name() { String::new() } else { name };
        // the reset alone is allowed during the week after a change (FIRE-33330)
        if !new.is_empty() && self.borailis_name_locked_until().is_some() {
            self.borailis_answer(
                &ticket,
                error("the display name can't change yet (a week after the last change); \"\" goes back to the username"),
            );
            return;
        }
        self.send(NetCommand::SetDisplayName { old, new });
        self.agent_bridge.waits.push(ticket, timeout, Wait::DisplayName);
    }

    pub(super) fn borailis_display_name_step(&self, landed: &[NetEvent]) -> Step {
        for ev in landed {
            let NetEvent::SetDisplayNameReply { status, content, .. } = ev else {
                continue;
            };
            if let Err(reason) = crate::ui::display_name::reply_message(*status, content) {
                return Step::Done(error(reason));
            }
            let mut m = Llsd::new_map();
            m.insert("display_name", content["display_name"].to_string_value());
            if let Llsd::Date(next) = content.get("display_name_next_update") {
                m.insert("next_change", *next);
            }
            return Step::Done(m);
        }
        Step::Waiting
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_hidden_age_leaves_the_year_out() {
        // 2026-12-26
        assert_eq!(birthday(1_798_243_200.0, false).as_deref(), Some("2026-12-26"));
        assert_eq!(birthday(1_798_243_200.0, true).as_deref(), Some("12-26"));
    }

    #[test]
    fn an_answer_reads_all_but_what_crossed_it() {
        let ages = |ms: &[u64]| ms.iter().map(|m| std::time::Duration::from_millis(*m)).collect::<Vec<_>>();
        assert_eq!(crossed(2, ages(&[3_000, 60_000]).into_iter()), 0);
        assert_eq!(crossed(2, ages(&[500, 60_000]).into_iter()), 1);
        // read already: stays read
        assert_eq!(crossed(0, ages(&[500]).into_iter()), 0);
        assert_eq!(crossed(3, ages(&[]).into_iter()), 0);
    }

    #[test]
    fn only_the_search_asked_answers() {
        let reply = |q: &str| {
            NetEvent::Land(LandEvent::AvatarSearch {
                query: q.into(),
                results: Some(Vec::new()),
            })
        };
        assert!(matches!(avatars_step("ann", 5, &[reply("bob")]), Step::Waiting));
        assert!(matches!(avatars_step("ann", 5, &[reply("bob"), reply("ann")]), Step::Done(_)));
    }
}
