// Original copyright notices of the code this file ports or follows, from
// Firestorm's sources (indra/):
//   [Firestorm] newview/llagentlistener.cpp
//     Copyright (C) 2010, Linden Research, Inc.
//     originally LGPL 2.1 only
//   [Firestorm] newview/llimview.cpp
//     Copyright (C) 2010, Linden Research, Inc.
//     originally LGPL 2.1 only
// Firestorm's changes to these sources: Copyright (C) The Phoenix Firestorm
// Project, Inc. Translated to Rust and modified by the BorAIlis contributors
// (a modified version of Aurora Viewer) from December 2026 on (dates in the
// Git history). LGPL 2.1 code is distributed here under GPL-3.0-or-later.
// See NOTICE.md.

//! The ops `borailis_bridge` lets through, carried out by the viewer's own
//! paths.

use super::super::App;
use aurora_net::build::BuildCmd;
use aurora_net::{NetCommand, TouchSurface};
use borailis_bridge::events::{Event, MoveEnd, SessionType, Whereabouts, vec3};
use borailis_bridge::movement::{Ended, heading_of_yaw};
use borailis_bridge::objects::{ObjectView, PendingQuery};
use borailis_bridge::ops::{ChatKind, ImTarget, Op, SitTarget};
use borailis_bridge::policy::{self, SettingChange};
use borailis_bridge::request::{Ticket, error};
use borailis_bridge::{Incoming, Llsd};
use glam::Vec3;
use std::time::{Duration, Instant};
use uuid::Uuid;

/// LLStartUp's states the daemon may ask about (getStateTable).
const STATES: &[&str] = &[
    "STATE_LOGIN_SHOW",
    "STATE_LOGIN_WAIT",
    "STATE_LOGIN_AUTH_INIT",
    "STATE_PRECACHE",
    "STATE_STARTED",
];

impl App {
    pub(super) fn borailis_answer(&mut self, ticket: &Ticket, body: Llsd) {
        if let Some(b) = self.agent_bridge.bridge.as_mut() {
            b.answer(ticket, body);
        }
    }

    pub(super) fn borailis_emit(&mut self, ev: Event) {
        if let Some(b) = self.agent_bridge.bridge.as_mut() {
            b.emit(ev);
        }
    }

    pub(super) fn borailis_whereabouts(&self) -> Whereabouts {
        let p = self.world.agent.position;
        Whereabouts {
            pos: [p.x, p.y, p.z],
            region: self.world.region_name(),
            heading: heading_of_yaw(self.world.agent.yaw),
            sitting: self.world.agent.is_sitting(),
            flying: self.world.agent.flying,
        }
    }

    pub(super) fn borailis_move_ended(&mut self, e: Ended) {
        let at = self.borailis_whereabouts();
        let moved = Vec3::from(at.pos).distance(Vec3::from(e.from));
        if let Some(ticket) = &e.waiting {
            let mut m = Llsd::new_map();
            m.insert("id", e.id);
            m.insert("reason", e.reason.name());
            m.insert("secs", e.secs as f64);
            m.insert("moved", moved as f64);
            at.fill(&mut m);
            self.borailis_answer(ticket, m);
        }
        self.borailis_emit(Event::MoveDone {
            id: e.id,
            reason: e.reason,
            secs: e.secs,
            moved,
            at,
        });
    }

    pub(super) fn borailis_dispatch(&mut self, i: Incoming) {
        let Incoming { op, ticket } = i;
        let reply = match op {
            Op::GetId => {
                let mut m = Llsd::new_map();
                m.insert("id", self.world.agent_id);
                m
            }
            Op::GetPosition => {
                let p = self.world.agent.position;
                let mut m = Llsd::new_map();
                m.insert("region", vec3([p.x, p.y, p.z]));
                if let Some(g) = self.world.agent_global() {
                    m.insert("global", Llsd::Array(vec![Llsd::Real(g.x), Llsd::Real(g.y), Llsd::Real(g.z)]));
                }
                m.insert("region_name", self.world.region_name());
                m
            }
            Op::People { dist } => self.borailis_people(dist),
            Op::Messages => match self.agent_bridge.bridge.as_mut() {
                Some(b) => b.messages(),
                None => return,
            },
            Op::Move(args) => {
                let at = self.borailis_whereabouts();
                let wait = args.wait;
                let secs = args.secs;
                let waiting = wait.then(|| ticket.clone());
                let (id, replaced) = self.agent_bridge.mover.start(args, at.pos, waiting, Instant::now());
                if let Some(r) = replaced {
                    self.borailis_move_ended(r);
                }
                if wait {
                    return;
                }
                let mut m = Llsd::new_map();
                m.insert("id", id);
                m.insert("secs", secs as f64);
                at.fill(&mut m);
                m
            }
            Op::Stop => {
                let ended = self.agent_bridge.mover.finish(MoveEnd::Stop, Instant::now());
                let mut m = Llsd::new_map();
                m.insert("was_moving", ended.is_some());
                self.borailis_whereabouts().fill(&mut m);
                if let Some(e) = ended {
                    self.borailis_move_ended(e);
                }
                m
            }
            Op::ObjectsNearby(a) => {
                let now = Instant::now();
                let mut views = self.borailis_object_views(a.attachments);
                views.retain(|v| v.dist <= a.dist);
                views.sort_by(|x, y| x.dist.total_cmp(&y.dist));
                // without a query the nearest `limit` are enough; with one,
                // the names must come before the filter
                if a.query.is_none() {
                    views.truncate(a.limit);
                }
                self.agent_bridge.queries.push(PendingQuery {
                    ticket,
                    ids: views.iter().map(|v| v.id).collect(),
                    missing: Vec::new(),
                    fetch: a.fetch,
                    deadline: now + Duration::from_secs_f32(a.timeout),
                    nearby: true,
                    query: a.query,
                    limit: a.limit,
                    children: false,
                    full: false,
                    selected: Vec::new(),
                });
                return;
            }
            Op::ObjectsGet(a) => {
                let views = self.borailis_object_views(true);
                let (ids, missing): (Vec<Uuid>, Vec<Uuid>) = a
                    .ids
                    .iter()
                    .partition(|id| views.iter().any(|v| v.id == **id) || self.borailis_prim_view(id).is_some());
                self.agent_bridge.queries.push(PendingQuery {
                    ticket,
                    ids,
                    missing,
                    fetch: a.fetch,
                    deadline: Instant::now() + Duration::from_secs_f32(a.timeout),
                    nearby: false,
                    query: None,
                    limit: usize::MAX,
                    children: a.children,
                    full: a.full,
                    selected: Vec::new(),
                });
                return;
            }
            Op::Teleport { region, pos } => {
                if self.teleport_to_location(region.clone(), Vec3::from(pos)) {
                    Llsd::new_map()
                } else {
                    error(format!("the teleport to {region} didn't start (unknown region, or refused)"))
                }
            }
            Op::Sit(target) => self.borailis_sit(target),
            Op::Stand => {
                self.send(NetCommand::OneShotControl(aurora_net::control::STAND_UP));
                Llsd::new_map()
            }
            Op::Touch { id, face } => match self.borailis_object_key(&id) {
                Some(key) => {
                    let surface = TouchSurface {
                        face,
                        ..Default::default()
                    };
                    self.send(NetCommand::ObjectGrab {
                        handle: key.region,
                        local_id: key.local_id,
                        offset: Vec3::ZERO,
                        surface,
                    });
                    self.send(NetCommand::ObjectRelease {
                        handle: key.region,
                        local_id: key.local_id,
                        surface,
                    });
                    Llsd::new_map()
                }
                None => error("no such object in view"),
            },
            Op::SendChat { message, channel, kind } => {
                let counts = channel == 0;
                let chat_type = match kind {
                    ChatKind::Whisper => aurora_net::ChatType::Whisper,
                    ChatKind::Normal => aurora_net::ChatType::Normal,
                    ChatKind::Shout => aurora_net::ChatType::Shout,
                };
                self.send(NetCommand::Chat {
                    message,
                    channel,
                    chat_type,
                });
                if counts && let Some(b) = self.agent_bridge.bridge.as_mut() {
                    b.record_message();
                }
                Llsd::new_map()
            }
            Op::ImSend { message, to } => self.borailis_im(message, to),
            Op::SettingGet { key } => self.borailis_setting_get(&key),
            Op::SettingSet { key, value } => self.borailis_setting_set(&key, value),
            // taken by the bridge itself (borailis_bridge::Bridge::admit)
            Op::NotificationsForward { .. } => Llsd::new_map(),
            Op::NotificationRespond { id, response } => self.borailis_respond(&id, Some(&response)),
            Op::NotificationCancel { id } => self.borailis_respond(&id, None),
            Op::PostStartupState => {
                self.agent_bridge.state_posted = None;
                self.borailis_post_state();
                Llsd::new_map()
            }
            Op::GetStateTable => {
                let mut m = Llsd::new_map();
                m.insert("states", Llsd::Array(STATES.iter().map(|s| Llsd::from(*s)).collect()));
                m
            }
            Op::Names { ids, timeout } => {
                self.borailis_names(ticket, ids, timeout);
                return;
            }
            Op::World(op) => match self.borailis_world_op(&ticket, op) {
                Some(reply) => reply,
                None => return,
            },
            Op::Item(op) => match self.borailis_item_op(&ticket, op) {
                Some(reply) => reply,
                None => return,
            },
            Op::Make(op) => match self.borailis_make_op(&ticket, op) {
                Some(reply) => reply,
                None => return,
            },
            Op::Friends => self.borailis_friends(),
            Op::Sessions => self.borailis_sessions(),
            Op::GetGroups => {
                let groups: Vec<Llsd> = self
                    .world
                    .groups
                    .groups
                    .iter()
                    .map(|g| {
                        let mut m = Llsd::new_map();
                        m.insert("id", g.id);
                        m.insert("name", g.name.clone());
                        m.insert("insignia", g.insignia);
                        m.insert("notices", g.accept_notices);
                        m.insert("display", g.list_in_profile);
                        m.insert("contribution", g.contribution);
                        m
                    })
                    .collect();
                let mut m = Llsd::new_map();
                m.insert("groups", Llsd::Array(groups));
                m
            }
            Op::AutoPilot {
                target,
                stop_distance,
                allow_flying,
                wait,
            } => {
                let started = self.borailis_walk(target, stop_distance, allow_flying);
                match self.borailis_arrival(wait).filter(|_| !started.has("error")) {
                    Some(walk) => {
                        self.agent_bridge.waits.push(ticket, wait, super::waits::Wait::Arrival(walk));
                        return;
                    }
                    None => started,
                }
            }
            Op::WalkTo(args) => {
                self.borailis_approach(ticket, args);
                return;
            }
            Op::AutoPilotTarget(target) => self.borailis_walk_on(target),
            Op::ProbeGround { points, top, depth } => self.borailis_probe(&points, top, depth),
            Op::ClickAt(args) => self.borailis_click(&args),
            Op::Menu(op) => match self.borailis_menu_op(&ticket, op) {
                Some(reply) => reply,
                None => return,
            },
            Op::Snapshot { path, ui } => {
                // answered once the picture is written (optics.rs)
                self.agent_bridge.optics.ask(ticket, path, ui);
                return;
            }
            Op::GetCamera => {
                // the view along the camera's local +x, +y left, +z up
                // (Ibasho's geometry.Camera.from_quat), region metres
                let f = self.camera.forward().normalize_or(Vec3::X);
                let left = Vec3::Z.cross(f).normalize_or(Vec3::Y);
                let up = f.cross(left);
                let q = glam::Quat::from_mat3(&glam::Mat3::from_cols(f, left, up));
                let p = self.camera.position;
                let mut m = Llsd::new_map();
                m.insert("position", vec3([p.x, p.y, p.z]));
                m.insert(
                    "rotation",
                    Llsd::Array([q.x, q.y, q.z, q.w].iter().map(|c| Llsd::Real(*c as f64)).collect()),
                );
                m.insert("fov", self.camera.fov_y as f64);
                m
            }
            Op::SetCameraParams(props) => {
                // LLAgentListener::setFollowCamParams: the agent is the
                // source, as a script's llSetCameraParams makes its object one
                let me = self.world.agent_id;
                match self.world.main_region {
                    Some(handle) => {
                        let origin = self.world.region_offset(handle).unwrap_or(Vec3::ZERO);
                        self.world.scripted_camera.set(me, handle, &props, origin);
                        self.agent_bridge.camera_placed = true;
                        Llsd::new_map()
                    }
                    None => error("not in a region"),
                }
            }
            Op::FollowCamActive(on) => {
                let me = self.world.agent_id;
                if on {
                    if let Some(handle) = self.world.main_region {
                        let origin = self.world.region_offset(handle).unwrap_or(Vec3::ZERO);
                        self.world
                            .scripted_camera
                            .set(me, handle, &[(borailis_bridge::ops::CAMERA_ACTIVE, 1.0)], origin);
                    }
                } else {
                    self.world.scripted_camera.deactivate(me);
                    self.agent_bridge.camera_placed = false;
                }
                Llsd::new_map()
            }
            Op::RemoveCameraParams => {
                let me = self.world.agent_id;
                self.world.scripted_camera.clear(me);
                self.agent_bridge.camera_placed = false;
                Llsd::new_map()
            }
            Op::FindObjects { prefix } => {
                let ids: Vec<Llsd> = self
                    .borailis_object_views(true)
                    .into_iter()
                    .filter(|v| v.id.to_string().starts_with(&prefix))
                    .map(|v| Llsd::Uuid(v.id))
                    .collect();
                let mut m = Llsd::new_map();
                m.insert("ids", Llsd::Array(ids));
                m
            }
            Op::NearbyAvatars { dist } => {
                // LLAgentListener::getNearbyAvatarsList's shape, as Ibasho reads it
                let me = self.world.agent.position;
                let origin = self.world.agent_global().map(|g| (g.x - me.x as f64, g.y - me.y as f64));
                let list: Vec<Llsd> = crate::world::radar::sightings(&self.world)
                    .into_iter()
                    .filter(|s| s.position.distance(me) <= dist)
                    .map(|s| {
                        let p = s.position;
                        let mut m = Llsd::new_map();
                        m.insert("id", s.id);
                        m.insert("name", self.world.person_name(&s.id).unwrap_or_default());
                        m.insert("region_pos", vec3([p.x, p.y, p.z]));
                        if let Some((ox, oy)) = origin {
                            m.insert(
                                "global_pos",
                                Llsd::Array(vec![
                                    Llsd::Real(ox + p.x as f64),
                                    Llsd::Real(oy + p.y as f64),
                                    Llsd::Real(p.z as f64),
                                ]),
                            );
                        }
                        m
                    })
                    .collect();
                let mut m = Llsd::new_map();
                m.insert("result", Llsd::Array(list));
                m
            }
            Op::FollowPilot { leader } => {
                // Aurora's follow (the avatar menu's Follow): its distance
                // setting, and recovery through a teleport when the leader
                // is lost
                self.travel_to_avatar(leader, true);
                if self.autopilot.as_ref().is_some_and(|p| p.leader == Some(leader)) {
                    Llsd::new_map()
                } else {
                    error("can't follow that avatar from here (not in view, or the avatar is sitting)")
                }
            }
            Op::GetAutoPilot => {
                let mut m = Llsd::new_map();
                m.insert("enabled", self.autopilot.is_some());
                if let Some(p) = &self.autopilot {
                    if let Some(g) = self.world.agent_global() {
                        let me = self.world.agent.position;
                        m.insert(
                            "target_global",
                            Llsd::Array(vec![
                                Llsd::Real(g.x - me.x as f64 + p.target.x as f64),
                                Llsd::Real(g.y - me.y as f64 + p.target.y as f64),
                                Llsd::Real(p.target.z as f64),
                            ]),
                        );
                    }
                    if let Some(leader) = p.leader {
                        m.insert("leader_id", leader);
                    }
                }
                m
            }
            Op::StopAutoPilot => {
                self.stop_autopilot(true);
                Llsd::new_map()
            }
            Op::Quit { force: _ } => {
                self.borailis_answer(&ticket, Llsd::new_map());
                // requestQuit and forceQuit alike: the viewer's own quit (log
                // out, save, close), with no prompt. The exit prompt waits for
                // a person, and Ibasho's `down` stops its daemon right after
                // asking: an avatar left at the prompt stays logged in.
                self.confirm_exit(crate::ui::exit::Action::Quit);
                return;
            }
        };
        self.borailis_answer(&ticket, reply);
    }

    pub(super) fn borailis_object_key(&self, id: &Uuid) -> Option<crate::world::objects::ObjKey> {
        let idx = self.world.objects.index_of_uuid(id)?;
        self.world.objects.get(idx).map(|o| o.key)
    }

    fn borailis_sit(&mut self, target: SitTarget) -> Llsd {
        let id = match target {
            SitTarget::Object(id) => id,
            // the nearest object within 3 m of the position
            SitTarget::Position(p) => {
                let p = Vec3::from(p);
                let near = self
                    .borailis_object_views(false)
                    .into_iter()
                    .map(|v| (Vec3::from(v.pos).distance(p), v.id))
                    .filter(|(d, _)| *d <= 3.0)
                    .min_by(|a, b| a.0.total_cmp(&b.0));
                match near {
                    Some((_, id)) => id,
                    None => return error("no object within 3 m of that position"),
                }
            }
        };
        let Some(key) = self.borailis_object_key(&id) else {
            return error("no such object in view");
        };
        self.send(NetCommand::RequestSit {
            handle: key.region,
            target: id,
            offset: Vec3::ZERO,
        });
        Llsd::new_map()
    }

    fn borailis_im(&mut self, message: String, to: ImTarget) -> Llsd {
        let me = self.world.agent_id;
        let (session, other, kind) = match to {
            ImTarget::Agent(id) => {
                if self.world.mutes.is_muted_id(&id) {
                    return error("that resident is blocked; the person unblocks them");
                }
                self.world.own_im(id, &message);
                self.send(NetCommand::SendIm {
                    to: id,
                    message: message.clone(),
                });
                // LLIMMgr::computeSessionID: the two ids xored
                let session = Uuid::from_u128(id.as_u128() ^ me.as_u128());
                (session, id, SessionType::P2p)
            }
            ImTarget::Group(group) => {
                if !self.world.is_group_session(&group) {
                    self.world.start_group_chat(group, false);
                }
                self.world.send_session_im(group, &message);
                (group, group, SessionType::Group)
            }
            ImTarget::Session(session) => {
                if !self.world.is_group_session(&session) {
                    // a 1:1 conversation's id (`sessions`): its resident
                    let other = self
                        .world
                        .social
                        .ims
                        .iter()
                        .map(|s| s.other)
                        .find(|o| Uuid::from_u128(o.as_u128() ^ me.as_u128()) == session);
                    return match other {
                        Some(o) => self.borailis_im(message, ImTarget::Agent(o)),
                        None => error("no such conversation open"),
                    };
                }
                self.world.send_session_im(session, &message);
                let group = self.world.groups.sessions.get(&session).is_some_and(|s| s.group);
                (session, session, if group { SessionType::Group } else { SessionType::Conference })
            }
        };
        if let Some(b) = self.agent_bridge.bridge.as_mut() {
            b.record_message();
        }
        self.borailis_answered(other);
        let ts = borailis_bridge::unix_now();
        self.borailis_emit(Event::Im {
            incoming: false,
            session_id: session,
            session_type: kind,
            session_name: self.world.session_title(&other),
            other_id: other,
            from: String::new(),
            message,
            offline: false,
            dialog: 0,
            timestamp: ts,
        });
        let mut m = Llsd::new_map();
        m.insert("session_id", session);
        m
    }

    fn borailis_people(&self, dist: f32) -> Llsd {
        let me = self.world.agent.position;
        let mut people: Vec<(f32, Llsd)> = crate::world::radar::sightings(&self.world)
            .into_iter()
            .filter_map(|s| {
                let pos = s.position;
                let d = if s.altitude_known {
                    pos.distance(me)
                } else {
                    Vec3::new(pos.x - me.x, pos.y - me.y, 0.0).length()
                };
                (d <= dist).then(|| {
                    let mut m = Llsd::new_map();
                    m.insert("id", s.id);
                    let display = self.world.person_name(&s.id).unwrap_or_default();
                    m.insert("display_name", display);
                    m.insert("username", username(self.world.legacy_name(&s.id).as_deref().unwrap_or("")));
                    m.insert("pos", vec3([pos.x, pos.y, pos.z]));
                    m.insert("dist", d as f64);
                    m.insert("friend", self.world.social.is_friend(&s.id));
                    m.insert("sitting", s.sitting);
                    (d, m)
                })
            })
            .collect();
        people.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut m = Llsd::new_map();
        m.insert("people", Llsd::Array(people.into_iter().map(|(_, p)| p).collect()));
        m
    }

    /// A person as Ibasho names them: display name and username.
    pub(super) fn borailis_name(&self, id: &Uuid) -> Option<Llsd> {
        let display = self.world.person_name(id);
        let legacy = self.world.legacy_name(id);
        if display.is_none() && legacy.is_none() {
            return None;
        }
        let mut m = Llsd::new_map();
        m.insert("display_name", display.clone().or_else(|| legacy.clone()).unwrap_or_default());
        m.insert("username", username(legacy.as_deref().unwrap_or("")));
        Some(m)
    }

    fn borailis_friends(&self) -> Llsd {
        let list: Vec<Llsd> = self
            .world
            .social
            .friends
            .iter()
            .map(|f| {
                let mut m = self.borailis_name(&f.id).unwrap_or_else(Llsd::new_map);
                m.insert("id", f.id);
                m.insert("online", f.online);
                m.insert("rights_to", f.rights_given);
                m.insert("rights_from", f.rights_has);
                m
            })
            .collect();
        let mut m = Llsd::new_map();
        m.insert("friends", Llsd::Array(list));
        m
    }

    /// `IbashoIM sessions`: the open conversations.
    /// One conversation, as `sessions` lists it and `history` names it.
    pub(super) fn borailis_session(&self, s: &crate::world::social::ImSession) -> Llsd {
        let me = self.world.agent_id;
        let mut m = Llsd::new_map();
        let multi = self.world.groups.sessions.get(&s.other);
        let (session, kind, other, ready) = match multi {
            Some(info) => (s.other, if info.group { "group" } else { "conference" }, Uuid::nil(), info.active),
            // a 1:1 conversation is kept by the other resident's id
            None => (Uuid::from_u128(s.other.as_u128() ^ me.as_u128()), "p2p", s.other, true),
        };
        m.insert("session_id", session);
        m.insert("name", self.world.session_title(&s.other));
        m.insert("type", kind);
        m.insert("other_id", other);
        m.insert("unread", s.unread as i32);
        m.insert("offline", false);
        m.insert("ready", ready);
        m.insert("messages", s.lines.len() as i32);
        m
    }

    fn borailis_sessions(&self) -> Llsd {
        let list: Vec<Llsd> = self.world.social.ims.iter().map(|s| self.borailis_session(s)).collect();
        let mut m = Llsd::new_map();
        m.insert("sessions", Llsd::Array(list));
        m
    }

    pub(super) fn borailis_setting_get(&self, key: &str) -> Llsd {
        let Some(b) = self.agent_bridge.bridge.as_ref() else {
            return error("no agent bridge");
        };
        let value = match key {
            policy::MESSAGE_CAP => Llsd::from(b.settings.max_messages_per_day),
            policy::SPECTATOR => Llsd::from(self.borailis_spectating()),
            policy::ALLOW_LAND => Llsd::from(b.settings.allow_land_buy),
            policy::ALLOW_CURRENCY => Llsd::from(b.settings.allow_currency_buy),
            policy::MATURITY => Llsd::from(self.world.agent_access().preferred as i32),
            policy::CAMERA_ANGLE => Llsd::Real(self.camera.fov_y as f64),
            policy::DRAW_DISTANCE => Llsd::Real(self.settings.draw_distance as f64),
            policy::CURRENT_GRID => Llsd::from(crate::world::chat_log::grid_name(
                &self.settings.grid,
                &self.settings.custom_login_uri,
                self.demo,
            )),
            _ => self.agent_bridge.ignored.get(key).cloned().unwrap_or(Llsd::Integer(0)),
        };
        let mut m = Llsd::new_map();
        m.insert("value", value);
        m
    }

    pub(super) fn borailis_setting_set(&mut self, key: &str, value: Llsd) -> Llsd {
        let Some(b) = self.agent_bridge.bridge.as_ref() else {
            return error("no agent bridge");
        };
        let cap = b.settings.max_messages_per_day;
        let maturity = self.world.agent_access().preferred;
        match policy::check_set(key, &value, cap, maturity) {
            Ok(SettingChange::MessageCap(n)) => {
                if let Some(b) = self.agent_bridge.bridge.as_mut() {
                    b.lower_message_cap(n);
                }
            }
            Ok(SettingChange::Maturity(n)) => {
                if n < maturity {
                    self.send(NetCommand::SetMaturityPreference(n));
                }
            }
            Ok(SettingChange::Ignored(v)) => {
                self.agent_bridge.ignored.insert(key.to_owned(), v);
            }
            Err(r) => {
                let reply = r.reply();
                if let Some(b) = self.agent_bridge.bridge.as_mut() {
                    b.emit(Event::Refused(r));
                }
                return reply;
            }
        }
        Llsd::new_map()
    }

    /// What the object updates tell about the objects in view: the roots
    /// (and the worn ones with `attachments`), positions in the agent's
    /// region's frame.
    pub(super) fn borailis_object_views(&self, attachments: bool) -> Vec<ObjectView> {
        use std::collections::HashMap;
        const PCODE_VOLUME: u8 = 9;
        const PCODE_AVATAR: u8 = 47;
        let me = self.world.agent.position;
        // (region, parent local id) -> prims, seated avatars
        let mut children: HashMap<(aurora_net::RegionHandle, u32), (u32, Vec<Uuid>)> = HashMap::new();
        for (_, o) in self.world.objects.iter() {
            if o.parent_id != 0 {
                let e = children.entry((o.key.region, o.parent_id)).or_default();
                if o.pcode == PCODE_AVATAR {
                    e.1.push(o.full_id);
                } else {
                    e.0 += 1;
                }
            }
        }
        let mut out = Vec::new();
        for (_, o) in self.world.objects.iter() {
            if o.pcode != PCODE_VOLUME || o.full_id.is_nil() {
                continue;
            }
            let mut attached_to = None;
            let mut attach_point = 0u8;
            // a worn object's position is relative to its attachment point:
            // it is reported where its wearer stands
            let mut wearer_at = None;
            if o.parent_id != 0 {
                let parent = self
                    .world
                    .objects
                    .index_of(&crate::world::objects::ObjKey {
                        region: o.key.region,
                        local_id: o.parent_id,
                    })
                    .and_then(|i| self.world.objects.get(i));
                match parent {
                    Some(p) if p.pcode == PCODE_AVATAR && attachments => {
                        attached_to = Some(p.full_id);
                        wearer_at = Some(if p.full_id == self.world.agent_id {
                            self.world.agent.position
                        } else {
                            p.position
                        });
                        // ATTACHMENT_ID_FROM_STATE
                        attach_point = ((o.state & 0xF0) >> 4) | ((o.state & 0x0F) << 4);
                    }
                    _ => continue,
                }
            }
            let Some(offset) = self.world.region_offset(o.key.region) else {
                continue;
            };
            let pos = match wearer_at {
                // our own position is already in the main region's frame
                Some(at) if attached_to == Some(self.world.agent_id) => at,
                Some(at) => at + offset,
                None => o.position + offset,
            };
            let (prims, seated) = children.get(&(o.key.region, o.key.local_id)).cloned().unwrap_or_default();
            out.push(ObjectView {
                pos: [pos.x, pos.y, pos.z],
                dist: pos.distance(me),
                prims: prims + 1,
                seated,
                attached_to,
                attach_point,
                hud: (31..=38).contains(&attach_point),
                ..prim_view(o)
            });
        }
        out
    }

    /// One prim of a linkset, in the agent's region's frame.
    pub(super) fn borailis_prim_view(&self, id: &Uuid) -> Option<ObjectView> {
        let idx = self.world.objects.index_of_uuid(id)?;
        let o = self.world.objects.get(idx).filter(|o| !o.is_avatar())?;
        let (pos, rot, _) = crate::scene::Scene::object_transform(&self.world, idx, Instant::now(), 0)?;
        Some(ObjectView {
            pos: [pos.x, pos.y, pos.z],
            rot: [rot.x, rot.y, rot.z, rot.w],
            dist: pos.distance(self.world.agent.position),
            ..prim_view(o)
        })
    }

    /// The prims under a root, for `get`'s `children`.
    fn borailis_children(&self, id: &Uuid) -> Option<Llsd> {
        let root = self.world.objects.index_of_uuid(id)?;
        if crate::build::root_of(&self.world, root) != root {
            return None;
        }
        let now = Instant::now();
        let list = crate::build::family(&self.world, root)
            .into_iter()
            .skip(1)
            .filter_map(|i| self.world.objects.get(i))
            .filter_map(|o| {
                Some(
                    self.borailis_prim_view(&o.full_id)?
                        .to_llsd(self.agent_bridge.props.get(&o.full_id, now)),
                )
            })
            .collect();
        Some(Llsd::Array(list))
    }

    /// `full`: only a selected object tells its creator and its texts, so
    /// the ones still missing are selected until the answer (never one a
    /// restriction keeps from being selected).
    fn borailis_select_full(&mut self, q: &mut PendingQuery, now: Instant) {
        if !q.full || !q.fetch || !q.selected.is_empty() {
            return;
        }
        let missing: Vec<Uuid> = q
            .ids
            .iter()
            .filter(|id| self.agent_bridge.props.get(id, now).is_none_or(|p| p.full.is_none()))
            .copied()
            .collect();
        for id in missing {
            let Some(idx) = self.world.objects.index_of_uuid(&id) else {
                continue;
            };
            let Some(key) = self.world.objects.get(idx).map(|o| o.key) else {
                continue;
            };
            if crate::build::selectable(&self.world, idx) {
                q.selected.push(id);
                self.send(NetCommand::Build(BuildCmd::Select {
                    handle: key.region,
                    local_ids: vec![key.local_id],
                }));
            }
        }
    }

    /// Ask for the properties the waiting queries need, within the
    /// throttle, and answer those whose answers are in or whose time ran out.
    pub(super) fn borailis_queries(&mut self) {
        if self.agent_bridge.queries.is_empty() {
            return;
        }
        let now = Instant::now();
        let wanted: Vec<Uuid> = self
            .agent_bridge
            .queries
            .iter()
            .filter(|q| q.fetch)
            .flat_map(|q| q.ids.iter().copied())
            .collect();
        for id in self.agent_bridge.props.to_ask(&wanted, now) {
            if let Some(key) = self.borailis_object_key(&id) {
                self.send(NetCommand::RequestObjectProperties {
                    handle: key.region,
                    object: id,
                });
            }
        }
        let queries = std::mem::take(&mut self.agent_bridge.queries);
        let views = self.borailis_object_views(true);
        let mut keep = Vec::new();
        for mut q in queries {
            self.borailis_select_full(&mut q, now);
            let answered = |id: &Uuid| {
                self.agent_bridge
                    .props
                    .get(id, now)
                    .is_some_and(|p| p.full.is_some() || !q.selected.contains(id))
            };
            let complete = !q.fetch || q.ids.iter().all(answered);
            let timed_out = now >= q.deadline;
            if !complete && !timed_out {
                keep.push(q);
                continue;
            }
            let mut list = Vec::new();
            for id in &q.ids {
                let prim = views.iter().find(|v| v.id == *id).cloned();
                let Some(v) = prim.or_else(|| self.borailis_prim_view(id)) else {
                    continue;
                };
                let props = self.agent_bridge.props.get(id, now);
                if let Some(query) = &q.query
                    && !v.matches(query, props)
                {
                    continue;
                }
                let mut m = v.to_llsd(props);
                if q.children
                    && let Some(children) = self.borailis_children(id)
                {
                    m.insert("children", children);
                }
                list.push(m);
                if list.len() >= q.limit {
                    break;
                }
            }
            let mut m = Llsd::new_map();
            m.insert("objects", Llsd::Array(list));
            if !complete {
                m.insert("timed_out", true);
            }
            if !q.missing.is_empty() {
                m.insert("missing", Llsd::Array(q.missing.iter().map(|id| Llsd::Uuid(*id)).collect()));
            }
            for id in &q.selected {
                // not what the edit tool holds itself
                if let Some(key) = self.borailis_object_key(id)
                    && !self.build.selection.contains(&key)
                {
                    self.send(NetCommand::Build(BuildCmd::Deselect {
                        handle: key.region,
                        local_ids: vec![key.local_id],
                    }));
                }
            }
            self.borailis_answer(&q.ticket, m);
        }
        self.agent_bridge.queries = keep;
    }
}

/// What a prim's own update tells; its place in the world is the caller's.
fn prim_view(o: &crate::world::objects::Object) -> ObjectView {
    let shape = if o.volume.is_mesh() {
        "mesh"
    } else if o.volume.sculpt.is_some() {
        "sculpt"
    } else {
        "prim"
    };
    ObjectView {
        id: o.full_id,
        local_id: o.key.local_id,
        pos: [o.position.x, o.position.y, o.position.z],
        rot: [o.rotation.x, o.rotation.y, o.rotation.z, o.rotation.w],
        scale: [o.scale.x, o.scale.y, o.scale.z],
        dist: 0.0,
        shape,
        prims: 1,
        seated: Vec::new(),
        text: o.text.clone(),
        text_color: o.text_color,
        flags: o.update_flags,
        click_action: o.click_action,
        attached_to: None,
        attach_point: 0,
        hud: false,
        owner_id: o.owner_id,
    }
}

/// A legacy name as a username: "Ann Example" → "ann.example",
/// "Ann Resident" → "ann" (Second Life's usernames).
pub(super) fn username(legacy: &str) -> String {
    let mut parts = legacy.split_whitespace();
    let first = parts.next().unwrap_or("").to_lowercase();
    match parts.next() {
        Some(last) if !last.eq_ignore_ascii_case("resident") => format!("{first}.{}", last.to_lowercase()),
        _ => first,
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn usernames_from_legacy_names() {
        assert_eq!(super::username("Ann Example"), "ann.example");
        assert_eq!(super::username("Ann Resident"), "ann");
        assert_eq!(super::username(""), "");
    }
}
