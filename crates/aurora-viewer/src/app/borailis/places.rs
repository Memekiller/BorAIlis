// Original copyright notices of the code this file ports or follows, from
// Firestorm's sources (indra/):
//   [Firestorm] newview/llagentlistener.cpp
//     Copyright (C) 2010, Linden Research, Inc.
//     originally LGPL 2.1 only
//   [Firestorm] newview/llagent.cpp
//     Copyright (C) 2010, Linden Research, Inc.
//     originally LGPL 2.1 only
//   [Firestorm] newview/llfloaterworldmap.cpp
//     Copyright (C) 2010, Linden Research, Inc.
//     originally LGPL 2.1 only
// Firestorm's changes to these sources: Copyright (C) The Phoenix Firestorm
// Project, Inc. Translated to Rust and modified by the BorAIlis contributors
// (a modified version of Aurora Viewer) from December 2026 on (dates in the
// Git history). LGPL 2.1 code is distributed here under GPL-3.0-or-later.
// See NOTICE.md.

//! Where the agent is and where it could go: the parcel, home, the region
//! and place searches; and what its body and camera show of it (looks,
//! screen positions, the sky).

use super::super::App;
use super::waits::{Step, Wait};
use crate::keybinds::Action;
use crate::world::lookat;
use aurora_net::parcel_flags as pf;
use aurora_net::search::{self, DirQuery, DirRows, PlaceRow, Ratings, dfq};
use aurora_net::{NetCommand, NetEvent, ParcelSummary};
use borailis_bridge::Llsd;
use borailis_bridge::events::vec3;
use borailis_bridge::ops::world::{LookTarget, PlacesArgs, category_name};
use borailis_bridge::request::{Ticket, error};
use glam::{DVec3, Vec3};
use std::collections::HashMap;
use std::time::{Duration, Instant};
use uuid::Uuid;

/// REGION_FLAGS_SANDBOX (llregionflags.h).
const REGION_SANDBOX: u32 = 1 << 8;
/// SIM_ACCESS_DOWN and above: no region to go to.
const ACCESS_DOWN: u8 = 254;
/// The regions of a refusal's `similar` list.
const SIMILAR: usize = 20;
/// A place search's packets have no last one: this long without another
/// ends it.
const PAGE_SETTLES: Duration = Duration::from_millis(1200);

fn maturity_name(access: u8) -> &'static str {
    match access {
        0..=13 => "General",
        14..=21 => "Moderate",
        22..=42 => "Adult",
        ACCESS_DOWN => "Offline",
        _ => "Unknown",
    }
}

pub(super) struct RegionSearch {
    pub name: String,
}

pub(super) struct PlaceSearch {
    query: Uuid,
    limit: usize,
    maturity: u8,
    rows: Vec<PlaceRow>,
    last: Option<Instant>,
    /// The details asked for once the rows are in.
    details: Option<HashMap<Uuid, ParcelSummary>>,
}

impl PlaceSearch {
    fn new(query: Uuid, limit: usize, maturity: u8) -> PlaceSearch {
        PlaceSearch {
            query,
            limit,
            maturity,
            rows: Vec::new(),
            last: None,
            details: None,
        }
    }

    pub fn reply(&self) -> Llsd {
        let list = self
            .rows
            .iter()
            .take(self.limit)
            .map(|r| {
                let mut m = Llsd::new_map();
                m.insert("id", r.parcel);
                m.insert("name", r.name.clone());
                m.insert("traffic", r.dwell as f64);
                m.insert("for_sale", r.for_sale);
                if let Some(p) = self.details.as_ref().and_then(|d| d.get(&r.parcel)) {
                    let g = p.global;
                    m.insert("region", p.sim_name.clone());
                    m.insert(
                        "pos",
                        Llsd::Array([g.x.rem_euclid(256.0), g.y.rem_euclid(256.0), g.z].map(Llsd::Real).to_vec()),
                    );
                    m.insert("global", Llsd::Array([g.x, g.y, g.z].map(Llsd::Real).to_vec()));
                    m.insert(
                        "rating",
                        match p.flags & 3 {
                            0 => "General",
                            1 => "Moderate",
                            _ => "Adult",
                        },
                    );
                    m.insert("description", p.desc.clone());
                    m.insert("area", p.actual_area);
                }
                m
            })
            .collect();
        let mut m = Llsd::new_map();
        m.insert("places", Llsd::Array(list));
        m.insert("more", self.rows.len() > self.limit);
        m.insert("maturity", maturity_name(self.maturity).to_lowercase());
        m
    }

    /// Take the rows of the packets that answer this search.
    fn take_rows(&mut self, landed: &[NetEvent], now: Instant) {
        for ev in landed {
            if let NetEvent::DirReply(r) = ev
                && r.query_id == self.query
                && let DirRows::Places(rows) = &r.rows
            {
                self.last = Some(now);
                for row in rows.iter().filter(|r| !r.parcel.is_nil()) {
                    if !self.rows.iter().any(|have| have.parcel == row.parcel) {
                        self.rows.push(row.clone());
                    }
                }
            }
        }
    }

    fn rows_in(&self, now: Instant) -> bool {
        self.rows.len() > self.limit || self.last.is_some_and(|t| now.duration_since(t) >= PAGE_SETTLES)
    }
}

impl App {
    pub(super) fn borailis_set_home(&mut self) -> Llsd {
        if !self.world.can_set_home() {
            return error("home can't be set on this land (it takes your own land, or a group's with that right)");
        }
        match self.world.set_home_here() {
            Some(cmd) => {
                self.send(cmd);
                Llsd::new_map()
            }
            None => error("not in a region yet"),
        }
    }

    pub(super) fn borailis_parcel(&self) -> Llsd {
        let mut m = Llsd::new_map();
        if let Some(info) = self.world.main().and_then(|r| r.info.as_ref()) {
            let mut r = Llsd::new_map();
            r.insert("name", info.name.clone());
            r.insert("id", info.region_id);
            r.insert("maturity", maturity_name(info.sim_access));
            r.insert("sandbox", info.region_flags & REGION_SANDBOX != 0);
            m.insert("region", r);
        }
        let Some(p) = &self.world.parcel else {
            return m;
        };
        let region_flags = self.world.main().and_then(|r| r.info.as_ref()).map_or(0, |i| i.region_flags);
        let on = |bit: u32| p.flags & bit != 0;
        let region = |bit: u32| region_flags & bit != 0;
        let ours = self.world.groups.active == p.group_id && !p.group_id.is_nil();
        let mut allowed = Llsd::new_map();
        allowed.insert("build", self.world.build_right_here() == crate::world::land::BuildRight::Allowed);
        allowed.insert(
            "scripts",
            !region(aurora_net::region_flags::SKIP_SCRIPTS)
                && !region(aurora_net::region_flags::ESTATE_SKIP_SCRIPTS)
                && (on(pf::ALLOW_OTHER_SCRIPTS) || (ours && on(pf::ALLOW_GROUP_SCRIPTS)) || p.owner_id == self.world.agent_id),
        );
        allowed.insert(
            "fly",
            !region(aurora_net::region_flags::BLOCK_FLY) && (on(pf::ALLOW_FLY) || p.owner_id == self.world.agent_id),
        );
        allowed.insert(
            "push",
            !region(aurora_net::region_flags::RESTRICT_PUSHOBJECT) && !on(pf::RESTRICT_PUSHOBJECT),
        );
        allowed.insert("damage", region(aurora_net::region_flags::ALLOW_DAMAGE) && on(pf::ALLOW_DAMAGE));
        allowed.insert("voice", region(aurora_net::region_flags::ALLOW_VOICE) && on(pf::ALLOW_VOICE_CHAT));
        allowed.insert("see_avatars", p.see_avatars);
        let for_sale = on(pf::FOR_SALE);
        let mut q = Llsd::new_map();
        q.insert("name", p.name.clone());
        q.insert("desc", p.desc.clone());
        q.insert("local_id", p.local_id);
        q.insert("owner_id", p.owner_id);
        q.insert("group_id", p.group_id);
        q.insert("group_owned", p.is_group_owned);
        q.insert("area", p.area);
        q.insert("category", category_name(p.category));
        q.insert("music_url", p.music_url.clone());
        q.insert("media_url", p.media_url.clone());
        q.insert("for_sale", for_sale);
        if for_sale {
            q.insert("sale_price", p.sale_price);
        }
        q.insert("allowed", allowed);
        m.insert("parcel", q);
        m.insert("my_voice", self.world.calls.voice_enabled);
        m
    }

    pub(super) fn borailis_find_region(&mut self, ticket: Ticket, name: String, timeout: f32) {
        if let Some(known) = self.borailis_region(&name) {
            self.borailis_answer(&ticket, known);
            return;
        }
        // LLFloaterWorldMap::onLocationCommit: a "#" under 3 characters
        let asked = name.to_lowercase();
        let asked = if asked.chars().count() < 3 { format!("{asked}#") } else { asked };
        self.send(NetCommand::MapNameRequest { name: asked });
        self.agent_bridge.waits.push(ticket, timeout, Wait::Region(RegionSearch { name }));
    }

    /// A region the map knows by that name, and that is up.
    fn borailis_region(&self, name: &str) -> Option<Llsd> {
        let at = self.world.map.region_by_name(name)?;
        let info = self.world.map.sims.get(&at).filter(|i| i.access < ACCESS_DOWN)?;
        let mut r = Llsd::new_map();
        r.insert("name", info.name.clone());
        r.insert(
            "global",
            Llsd::Array(vec![Llsd::Real(at.0 as f64 * 256.0), Llsd::Real(at.1 as f64 * 256.0)]),
        );
        r.insert("access", info.access as i32);
        r.insert("maturity", maturity_name(info.access));
        let mut m = Llsd::new_map();
        m.insert("found", true);
        m.insert("region", r);
        Some(m)
    }

    pub(super) fn borailis_region_step(&self, s: &RegionSearch, landed: &[NetEvent], waited: Duration) -> Step {
        if let Some(found) = self.borailis_region(&s.name) {
            return Step::Done(found);
        }
        // the closing block of the answer, an empty slot; the map's own
        // tiles have some too, so not right after the question
        let closed = landed
            .iter()
            .any(|ev| matches!(ev, NetEvent::MapBlocks { blocks, .. } if blocks.iter().any(|b| b.name.is_empty() || b.access == 255)));
        if closed && waited > Duration::from_secs(1) {
            return Step::Done(self.borailis_region_missing(s));
        }
        Step::Waiting
    }

    pub(super) fn borailis_region_missing(&self, s: &RegionSearch) -> Llsd {
        let lower = s.name.to_lowercase();
        let mut similar: Vec<&str> = self
            .world
            .map
            .sims
            .values()
            .map(|i| i.name.as_str())
            .filter(|n| n.to_lowercase().contains(&lower))
            .collect();
        similar.sort_unstable();
        similar.dedup();
        let mut m = Llsd::new_map();
        m.insert("found", false);
        m.insert("similar", Llsd::Array(similar.into_iter().take(SIMILAR).map(Llsd::from).collect()));
        m
    }

    pub(super) fn borailis_find_places(&mut self, ticket: Ticket, a: PlacesArgs) {
        let access = self.world.agent_access();
        // the account's own preference is the most it is shown
        let most = access.preferred.min(access.max);
        let maturity = a.maturity.unwrap_or(most).min(most);
        let ratings = Ratings {
            pg: true,
            mature: maturity >= 21,
            adult: maturity >= 42,
        };
        let query = match search::places_query(&a.query, ratings, a.category, access) {
            Ok(DirQuery::Places { text, flags, category }) => DirQuery::Places {
                text,
                flags: if a.by_name {
                    (flags & !dfq::DWELL_SORT) | dfq::NAME_SORT | dfq::SORT_ASC
                } else {
                    flags
                },
                category,
            },
            Ok(q) => q,
            Err(_) => {
                self.borailis_answer(&ticket, error("the query needs a word of three letters or more"));
                return;
            }
        };
        let id = Uuid::new_v4();
        self.send(NetCommand::DirQuery { id, start: a.start, query });
        self.agent_bridge
            .waits
            .push(ticket, a.timeout, Wait::Places(PlaceSearch::new(id, a.limit, maturity)));
    }

    pub(super) fn borailis_places_step(&mut self, s: &mut PlaceSearch, landed: &[NetEvent]) -> Step {
        let now = Instant::now();
        s.take_rows(landed, now);
        let Some(details) = s.details.as_mut() else {
            if !s.rows_in(now) {
                return Step::Waiting;
            }
            if s.rows.is_empty() {
                return Step::Done(s.reply());
            }
            s.details = Some(HashMap::new());
            for id in s.rows.iter().take(s.limit).map(|r| r.parcel) {
                self.send(NetCommand::ParcelInfoRequest(id));
            }
            return Step::Waiting;
        };
        for ev in landed {
            if let NetEvent::ParcelInfo(p) = ev
                && s.rows.iter().any(|r| r.parcel == p.id)
            {
                details.insert(p.id, (**p).clone());
            }
        }
        if s.rows.iter().take(s.limit).all(|r| details.contains_key(&r.parcel)) {
            return Step::Done(s.reply());
        }
        Step::Waiting
    }

    /// LLAgentListener::lookAt: through the look-at privacy settings, as
    /// the camera's own.
    pub(super) fn borailis_look_at(&mut self, target: LookTarget, kind: u8) -> Llsd {
        match target {
            LookTarget::Object(id) => {
                if self.world.objects.index_of_uuid(&id).is_none() {
                    return error("no such object in view");
                }
                self.set_look_at(kind, Some(id), DVec3::ZERO);
            }
            LookTarget::Position(p) => {
                let Some((x, y)) = self.world.main_origin() else {
                    return error("not in a region");
                };
                let g = DVec3::new(x as f64, y as f64, 0.0) + Vec3::from(p).as_dvec3();
                self.set_look_at(kind, None, g);
            }
            LookTarget::Nothing => self.set_look_at(lookat::CLEAR, None, DVec3::ZERO),
        }
        Llsd::new_map()
    }

    /// LLAgent::resetAxes: the body faces `toward`, a direction; none: east,
    /// the region's own x axis.
    pub(super) fn borailis_reset_axes(&mut self, toward: Option<[f32; 3]>) -> Llsd {
        let dir = toward.map_or(Vec3::X, Vec3::from);
        if dir.truncate().length_squared() < 1e-6 {
            return error("lookat must point somewhere sideways, not straight up or down");
        }
        self.world.agent.set_look_at(dir);
        Llsd::new_map()
    }

    /// LLAgentListener::getNearbyObjectsList.
    pub(super) fn borailis_nearby_objects(&self, dist: f32) -> Llsd {
        let region = self
            .world
            .main()
            .and_then(|r| r.info.as_ref())
            .map(|i| i.region_id)
            .unwrap_or_default();
        let origin = self.world.main_origin().unwrap_or_default();
        let list = self
            .borailis_object_views(false)
            .into_iter()
            .filter(|v| v.dist <= dist)
            .map(|v| {
                let mut m = Llsd::new_map();
                m.insert("id", v.id);
                m.insert("region_pos", vec3(v.pos));
                m.insert(
                    "global_pos",
                    Llsd::Array(vec![
                        Llsd::Real(origin.0 as f64 + v.pos[0] as f64),
                        Llsd::Real(origin.1 as f64 + v.pos[1] as f64),
                        Llsd::Real(v.pos[2] as f64),
                    ]),
                );
                m.insert("region_id", region);
                m
            })
            .collect();
        let mut m = Llsd::new_map();
        m.insert("result", Llsd::Array(list));
        m
    }

    /// LLAgentListener::getAgentScreenPos: an avatar's place in the window,
    /// from its bottom left corner.
    pub(super) fn borailis_screen_pos(&self, avatar: Option<Uuid>) -> Llsd {
        let id = avatar.unwrap_or(self.world.agent_id);
        let p = if id == self.world.agent_id {
            Some(self.world.agent.position)
        } else {
            crate::world::radar::sightings(&self.world)
                .into_iter()
                .find(|s| s.id == id)
                .map(|s| s.position)
        };
        let Some(p) = p else {
            return error("no such avatar in view");
        };
        let cam = &self.build.cam;
        if cam.hud.is_some() {
            return error("the view isn't on the world now");
        }
        let at = cam.project_px(p);
        let mut m = Llsd::new_map();
        let (x, y) = at.unwrap_or((-1.0, -1.0));
        m.insert("x", x as f64);
        m.insert("y", if at.is_some() { (cam.height - y) as f64 } else { -1.0 });
        m.insert(
            "onscreen",
            at.is_some() && (0.0..=cam.width).contains(&x) && (0.0..=cam.height).contains(&y),
        );
        m
    }

    /// World › Environment, this viewer only.
    pub(super) fn borailis_sky(&mut self, which: &str) -> Llsd {
        if self.world.eep.rlva_locked {
            return error("the restrictions in force keep the environment");
        }
        self.env_shortcut(match which {
            "sunrise" => Action::EnvSunrise,
            "noon" => Action::EnvMidday,
            "sunset" => Action::EnvSunset,
            "midnight" => Action::EnvMidnight,
            _ => Action::EnvShared,
        });
        Llsd::new_map()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use aurora_net::search::DirReply;

    fn page(query: Uuid, ids: std::ops::Range<u128>) -> NetEvent {
        NetEvent::DirReply(Box::new(DirReply {
            query_id: query,
            status: None,
            rows: DirRows::Places(
                ids.map(|n| PlaceRow {
                    parcel: Uuid::from_u128(n),
                    name: format!("Place {n}"),
                    for_sale: false,
                    auction: false,
                    dwell: n as f32,
                })
                .collect(),
            ),
        }))
    }

    #[test]
    fn a_place_search_takes_its_own_rows_once() {
        let (mine, other) = (Uuid::from_u128(1), Uuid::from_u128(2));
        let now = Instant::now();
        let mut s = PlaceSearch::new(mine, 3, 21);
        s.take_rows(&[page(other, 100..110)], now);
        assert!(s.rows.is_empty() && !s.rows_in(now + PAGE_SETTLES * 2));
        // a packet that comes twice, then nothing more
        s.take_rows(&[page(mine, 10..12), page(mine, 10..12)], now);
        assert_eq!(s.rows.len(), 2);
        assert!(!s.rows_in(now) && s.rows_in(now + PAGE_SETTLES));
        assert!(!s.reply().get("more").as_bool());
        // more than asked: no need to wait
        s.take_rows(&[page(mine, 20..24)], now);
        assert!(s.rows_in(now));
        let r = s.reply();
        assert_eq!(r.get("places").len(), 3);
        assert!(r.get("more").as_bool());
        assert_eq!(r.get("maturity"), &Llsd::from("moderate"));
    }

    #[test]
    fn ratings_have_ibashos_names() {
        assert_eq!([13, 21, 42, 254].map(maturity_name), ["General", "Moderate", "Adult", "Offline"]);
    }
}
