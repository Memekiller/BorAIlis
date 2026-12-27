//! The agent bridge's retreats (docs/borailis-hooks.md).

use super::Navigator;

impl Navigator {
    /// Plan again as if just set off, from wherever we are now. The spots
    /// that stopped us stay closed as long as they would have.
    pub(crate) fn set_off_again(&mut self) {
        self.stalls = 0;
        self.last_stall = None;
        self.lost = false;
        self.wandered = false;
        self.detour = None;
        self.awaited = None;
        self.partly = false;
        self.urgent = true;
        self.afresh = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::Vec3;
    use std::time::Instant;

    #[test]
    fn a_walk_set_off_again_has_its_tries_back_and_knows_the_spot() {
        let now = Instant::now();
        let mut nav = Navigator::default();
        nav.start();
        nav.ask(1, Vec3::X * 20.0, now);
        while nav.stalled(Vec3::ZERO, Vec3::X, false, now) {}
        let closed = nav.blocked().len();
        assert!(closed > 0);
        nav.set_off_again();
        assert!(nav.leads() && nav.due(Vec3::X * 20.0, None, false, now));
        assert_eq!(nav.blocked().len(), closed);
        assert!(nav.stalled(Vec3::ZERO, Vec3::X, false, now));
    }
}
