//! A walk of the agent's that wedges itself: once the autopilot has tried
//! its other ways, it goes back a little the way it came and plans again
//! from there, before it gives up.

use super::super::App;
use crate::autopilot::{AutoPilot, Finish};
use glam::Vec3;
use std::time::Instant;

/// How far back, at each try.
const BACK: [f32; 2] = [1.5, 4.0];

#[derive(Default)]
pub(crate) struct Retreats {
    /// The walk put aside while we step back, and where we step back to.
    parked: Option<(AutoPilot, Vec3)>,
    /// The goal of the last walk that wedged, and its tries so far.
    tried: Option<(Vec3, usize)>,
}

impl Retreats {
    /// The goal of the walk put aside.
    pub(super) fn goal(&self) -> Option<Vec3> {
        self.parked.as_ref().map(|(walk, _)| walk.target)
    }

    pub(super) fn clear(&mut self) {
        *self = Retreats::default();
    }

    fn next(&mut self, goal: Vec3) -> Option<f32> {
        let tries = match self.tried {
            Some((g, n)) if g.truncate().distance(goal.truncate()) < 0.1 => n,
            _ => 0,
        };
        let back = *BACK.get(tries)?;
        self.tried = Some((goal, tries + 1));
        Some(back)
    }
}

/// Where to step back to: the latest place walked through at least `back`
/// away, else straight back from `ahead`.
fn way_back(been: &[Vec3], feet: Vec3, ahead: Vec3, back: f32) -> Vec3 {
    been.iter()
        .rev()
        .copied()
        .find(|p| (back..back + 6.0).contains(&p.truncate().distance(feet.truncate())))
        .unwrap_or_else(|| feet - ahead.with_z(0.0).normalize_or(Vec3::X) * back)
}

impl App {
    /// The autopilot found no more ways: step back, when a try is left.
    pub(in crate::app) fn borailis_retreat(&mut self) -> bool {
        if !self.agent_bridge.active() {
            return false;
        }
        let lift = self.pelvis_to_foot();
        let me = self.world.agent.position;
        let Some(walk) = self.autopilot.as_ref().filter(|w| w.leader.is_none() && !w.flying) else {
            return false;
        };
        let goal = walk.target;
        let Some(back) = self.agent_bridge.retreats.next(goal) else {
            return false;
        };
        let feet = me - Vec3::Z * lift;
        let to = way_back(walk.nav.been(), feet, goal - me, back) + Vec3::Z * lift;
        log::info!("agent bridge: the walk is stuck, {:.1} m back and another try", to.distance(me));
        self.pathing_forget();
        let step = AutoPilot::agent_walk(me, to, 0.5, Instant::now());
        if let Some(walk) = self.autopilot.replace(step) {
            self.agent_bridge.retreats.parked = Some((walk, to));
        }
        true
    }

    /// A walk ended: when it was the step back, however it went, the walk
    /// put aside sets off again.
    pub(in crate::app) fn borailis_retreated(&mut self, _finish: Finish) -> bool {
        let Some((mut walk, to)) = self.agent_bridge.retreats.parked.take() else {
            return false;
        };
        // another walk was asked for meanwhile
        if self.autopilot.as_ref().is_none_or(|p| p.target != to) {
            return false;
        }
        self.pathing_forget();
        walk.set_off_again(self.world.agent.position);
        self.autopilot = Some(walk);
        true
    }

    /// Once a frame: a walk stopped by something else is not taken up
    /// again, and the next one has its tries, to the same goal too.
    pub(super) fn borailis_retreats(&mut self) {
        if self.autopilot.is_none() {
            self.agent_bridge.retreats.clear();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_tries_for_a_goal_then_none() {
        let mut r = Retreats::default();
        let goal = Vec3::new(5.0, 5.0, 1.0);
        assert_eq!([r.next(goal), r.next(goal), r.next(goal)], [Some(1.5), Some(4.0), None]);
        assert_eq!(r.next(goal + Vec3::X), Some(1.5));
    }

    #[test]
    fn back_the_way_we_came() {
        let been = [Vec3::ZERO, Vec3::X * 2.0, Vec3::X * 4.0];
        let feet = Vec3::X * 4.5;
        assert_eq!(way_back(&been, feet, Vec3::Y, 1.5), Vec3::X * 2.0);
        assert_eq!(way_back(&been, feet, Vec3::Y, 4.0), Vec3::ZERO);
        assert_eq!(way_back(&[], feet, Vec3::Y, 1.5), feet - Vec3::Y * 1.5);
    }
}
