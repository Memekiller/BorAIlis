//! The agent bridge's walks (docs/borailis-hooks.md): the autopilot with a
//! stop distance of the agent's, on foot or in the air.

use super::route::Route;
use super::{AutoPilot, FlightTarget};
use glam::Vec3;
use std::time::Instant;

/// The nearest a walk is asked to stop: the simulator's own steps are
/// coarser than less.
const NEAREST: f32 = 0.5;

impl AutoPilot {
    /// A walk to `target` (the avatar's centre there) that ends within
    /// `stop_distance` of it: asked for, so not cut short nor lengthened
    /// when it goes round something.
    pub(crate) fn agent_walk(from: Vec3, target: Vec3, stop_distance: f32, now: Instant) -> AutoPilot {
        AutoPilot {
            stop_distance: stop_distance.max(NEAREST),
            route: Route::default(),
            ..AutoPilot::start(from, target, false, now)
        }
    }

    /// Taken up again from `position`, after a step back.
    pub(crate) fn set_off_again(&mut self, position: Vec3) {
        self.route = Route::default();
        self.nav.set_off_again();
        self.reset_progress(position);
    }

    /// How near this walk ends.
    pub(crate) fn stops_within(&self) -> f32 {
        self.stop_distance
    }

    /// The same through the air (`allow_flying`): it takes off when it has
    /// to and hovers once there.
    pub(crate) fn agent_flight(from: Vec3, target: Vec3, stop_distance: f32, flying: bool, now: Instant) -> AutoPilot {
        AutoPilot {
            flying,
            avatar_flight: Some(FlightTarget {
                flying: Some(true),
                landing_height: target.z,
            }),
            ..AutoPilot::agent_walk(from, target, stop_distance, now)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_agents_stop_distance_is_kept() {
        let (from, to) = (Vec3::ZERO, Vec3::new(40.0, 0.0, 0.0));
        let walk = AutoPilot::agent_walk(from, to, 2.0, Instant::now());
        assert!(!walk.reached(Vec3::new(37.0, 0.0, 0.0)) && walk.reached(Vec3::new(38.5, 0.0, 0.0)));
        // nothing asked: as near as a short walk of the viewer's
        let near = AutoPilot::agent_walk(from, to, 0.0, Instant::now());
        assert!(!near.reached(Vec3::new(39.0, 0.0, 0.0)) && near.reached(Vec3::new(39.6, 0.0, 0.0)));
        assert!(AutoPilot::agent_flight(from, to, 1.0, false, Instant::now()).wants_flight());
    }
}
