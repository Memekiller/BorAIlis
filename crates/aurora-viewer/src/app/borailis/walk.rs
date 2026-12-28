// Original copyright notices of the code this file ports or follows, from
// Firestorm's sources (indra/):
//   [Firestorm] newview/llagent.cpp
//     Copyright (C) 2010, Linden Research, Inc.
//     originally LGPL 2.1 only
// Firestorm's changes to these sources: Copyright (C) The Phoenix Firestorm
// Project, Inc. Translated to Rust and modified by the BorAIlis contributors
// (a modified version of Aurora Viewer) from December 2026 on (dates in the
// Git history). LGPL 2.1 code is distributed here under GPL-3.0-or-later.
// See NOTICE.md.

//! `startAutoPilot` and `setAutoPilotTarget` to a coordinate, routed round
//! what is in the way (`App::walks_around`, crate::pathing), and
//! `probeGround`.

use super::super::App;
use crate::autopilot::AutoPilot;
use borailis_bridge::Llsd;
use borailis_bridge::ops::Place;
use borailis_bridge::request::error;
use glam::Vec3;
use std::time::Instant;

/// A height given may be the avatar's centre or the floor itself (`ibasho
/// walk` without one sends our own centre's): the floor is looked for from
/// this far above it, under any ceiling, down to this far below.
const LOOK_FROM: f32 = 1.0;
const LOOK_DOWN: f32 = 60.0;

/// The floor among what lies below the point: the higher of the object's
/// surface and the terrain, the terrain even above it (a hillside).
fn floor_of(support: Option<f32>, terrain: Option<f32>, given: f32) -> f32 {
    match (support, terrain) {
        (Some(s), Some(t)) => s.max(t),
        (Some(z), None) | (None, Some(z)) => z,
        (None, None) => given,
    }
}

impl App {
    /// The place in the agent's region's frame.
    fn borailis_place(&self, place: Place) -> Option<Vec3> {
        let v = match place {
            Place::Region(p) => Vec3::from(p),
            Place::Level(p) => glam::Vec2::from(p).extend(self.world.agent.position.z),
            Place::Global(t) => {
                // the region's origin: our global position less our local one
                let g = self.world.agent_global()?;
                let p = self.world.agent.position;
                Vec3::new((t[0] - (g.x - p.x as f64)) as f32, (t[1] - (g.y - p.y as f64)) as f32, t[2] as f32)
            }
        };
        v.is_finite().then_some(v)
    }

    /// Where someone sent to `to` stands: on the floor there.
    pub(super) fn borailis_floor(&self, to: Vec3) -> Vec3 {
        let support = self
            .scene
            .support_below(&self.world, to + Vec3::Z * LOOK_FROM, LOOK_DOWN)
            .map(|(z, _)| z);
        to.with_z(floor_of(support, self.world.ground_height(to), to.z))
    }

    pub(super) fn borailis_walk(&mut self, place: Place, stop_distance: f32, allow_flying: bool) -> Llsd {
        let Some(to) = self.borailis_place(place) else {
            return error("not in a region");
        };
        self.borailis_walk_to(to, stop_distance, allow_flying)
    }

    pub(super) fn borailis_walk_to(&mut self, to: Vec3, stop_distance: f32, allow_flying: bool) -> Llsd {
        let from = self.world.agent.position;
        if self.world.agent.is_sitting() {
            return error("the avatar is sitting; stand first");
        }
        if self.world.agent.flying {
            if !allow_flying {
                return error("the avatar is flying; land first, or allow_flying");
            }
            self.stop_autopilot(true);
            self.world.following_avatar = None;
            self.release_native_movelock();
            self.autopilot = Some(AutoPilot::agent_flight(from, to, stop_distance, true, Instant::now()));
            return Llsd::new_map();
        }
        let floor = self.borailis_floor(to);
        self.walk_to(floor, false);
        let Some(pilot) = &mut self.autopilot else {
            return error("the avatar can't walk now");
        };
        *pilot = AutoPilot::agent_walk(from, pilot.target, stop_distance, Instant::now());
        Llsd::new_map()
    }

    /// The walk under way, to another place (LLAgent::setAutoPilotTargetGlobal).
    pub(super) fn borailis_walk_on(&mut self, place: Place) -> Llsd {
        let Some(pilot) = self.autopilot.as_ref().filter(|p| p.leader.is_none()) else {
            return error("no autopilot under way; startAutoPilot first");
        };
        let within = pilot.stops_within();
        self.borailis_walk(place, within, true)
    }

    /// `probeGround`: Ibasho's shape, heights in the region's metres.
    pub(super) fn borailis_probe(&self, points: &[[f32; 2]], top: Option<f32>, depth: f32) -> Llsd {
        let feet = self.world.agent.position.z - self.pelvis_to_foot();
        let top = top.unwrap_or(feet + 10.0);
        let height = |z: Option<f32>| z.map_or(Llsd::Undef, |z| Llsd::Real(z as f64));
        let list = points
            .iter()
            .map(|p| {
                let at = Vec3::new(p[0], p[1], top);
                let mut m = Llsd::new_map();
                m.insert("terrain", height(self.world.ground_height(at)));
                m.insert("water", height(self.world.water_height_at(at)));
                m.insert("hit", height(self.scene.support_below(&self.world, at, depth).map(|(z, _)| z)));
                m
            })
            .collect();
        let mut m = Llsd::new_map();
        m.insert("feet", feet as f64);
        m.insert("points", Llsd::Array(list));
        m
    }
}

#[cfg(test)]
mod tests {
    use super::floor_of;

    #[test]
    fn the_floor_is_the_higher_of_object_and_terrain() {
        assert_eq!(floor_of(Some(25.0), Some(20.0), 26.0), 25.0);
        // a slab under the hillside
        assert_eq!(floor_of(Some(18.0), Some(20.0), 26.0), 20.0);
        assert_eq!(floor_of(None, Some(20.0), 26.0), 20.0);
        // nothing loaded there: the height as given
        assert_eq!(floor_of(None, None, 26.0), 26.0);
    }
}
