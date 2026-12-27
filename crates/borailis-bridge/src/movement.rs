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

//! `IbashoAgent move` and `stop`: movement controls held for a while, the
//! way held keys are, without the window needing focus. The viewer asks
//! [`Mover::held`] each frame and merges the answer into its own key state,
//! so scripts that take controls see them as keys; `turn` and `face` turn
//! the avatar directly.

use crate::events::MoveEnd;
use crate::ops::MoveArgs;
use crate::request::Ticket;
use std::time::{Duration, Instant};

/// What to hold this frame.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Held {
    pub forward: bool,
    pub back: bool,
    pub strafe_left: bool,
    pub strafe_right: bool,
    pub up: bool,
    pub down: bool,
    pub run: bool,
    /// A value under 0.5: a key tap's slower nudge (LLAgent::moveAtNudge).
    pub nudge_fb: bool,
    pub nudge_lr: bool,
    /// Degrees a second, + clockwise.
    pub turn: f32,
}

#[derive(Debug, Clone)]
pub struct Active {
    pub id: i32,
    pub args: MoveArgs,
    pub started: Instant,
    pub ends: Instant,
    /// Where it started (for `moved`).
    pub from: [f32; 3],
    /// The request, when it asked to be answered at the end (`wait`).
    pub waiting: Option<Ticket>,
    /// `fly` and `face` still to do on the first frame.
    pub setup: bool,
}

/// A move that ended: why, and how long it ran.
#[derive(Debug, Clone)]
pub struct Ended {
    pub id: i32,
    pub reason: MoveEnd,
    pub secs: f32,
    pub from: [f32; 3],
    pub waiting: Option<Ticket>,
}

#[derive(Default)]
pub struct Mover {
    next_id: i32,
    pub active: Option<Active>,
}

fn axis(v: f32) -> (bool, bool, bool) {
    // (positive, negative, nudge)
    (v > 0.0, v < 0.0, v != 0.0 && v.abs() < 0.5)
}

impl Mover {
    /// Start a move. A move under way ends as `replaced`.
    pub fn start(&mut self, args: MoveArgs, from: [f32; 3], waiting: Option<Ticket>, now: Instant) -> (i32, Option<Ended>) {
        let replaced = self.finish(MoveEnd::Replaced, now);
        self.next_id = self.next_id.wrapping_add(1).max(1);
        let ends = now + Duration::from_secs_f32(args.secs.max(0.0));
        self.active = Some(Active {
            id: self.next_id,
            args,
            started: now,
            ends,
            from,
            waiting,
            setup: true,
        });
        (self.next_id, replaced)
    }

    pub fn finish(&mut self, reason: MoveEnd, now: Instant) -> Option<Ended> {
        let a = self.active.take()?;
        Some(Ended {
            id: a.id,
            reason,
            secs: now.saturating_duration_since(a.started).as_secs_f32(),
            from: a.from,
            waiting: a.waiting,
        })
    }

    /// This frame's held controls, and the move that just ran out.
    pub fn tick(&mut self, now: Instant) -> (Held, Option<Ended>) {
        let Some(a) = &self.active else {
            return (Held::default(), None);
        };
        if now >= a.ends {
            return (Held::default(), self.finish(MoveEnd::Time, now));
        }
        let m = &a.args;
        let (f, b, nfb) = axis(m.forward);
        let (r, l, nlr) = axis(m.strafe);
        let (u, d, _) = axis(m.up);
        (
            Held {
                forward: f,
                back: b,
                strafe_right: r,
                strafe_left: l,
                up: u,
                down: d,
                run: m.run,
                nudge_fb: nfb,
                nudge_lr: nlr,
                turn: m.turn,
            },
            None,
        )
    }

    /// `fly` and `face`, once, on the move's first frame.
    pub fn take_setup(&mut self) -> Option<(bool, Option<f32>)> {
        let a = self.active.as_mut()?;
        if !a.setup {
            return None;
        }
        a.setup = false;
        Some((a.args.fly, a.args.face))
    }
}

/// A compass heading (0 north, 90 east) from the viewer's yaw (radians,
/// counter-clockwise from east).
pub fn heading_of_yaw(yaw: f32) -> f32 {
    (90.0 - yaw.to_degrees()).rem_euclid(360.0)
}

/// The viewer's yaw for a compass bearing.
pub fn yaw_of_heading(bearing: f32) -> f32 {
    (90.0 - bearing).to_radians()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(forward: f32, secs: f32) -> MoveArgs {
        MoveArgs {
            forward,
            strafe: 0.0,
            up: 0.0,
            turn: 0.0,
            secs,
            run: false,
            fly: false,
            face: None,
            wait: false,
        }
    }

    #[test]
    fn a_move_holds_then_runs_out() {
        let t = Instant::now();
        let mut m = Mover::default();
        let (id, replaced) = m.start(args(1.0, 2.0), [0.0; 3], None, t);
        assert!(replaced.is_none());
        let (held, ended) = m.tick(t + Duration::from_secs(1));
        assert!(held.forward && !held.nudge_fb && ended.is_none());
        let (held, ended) = m.tick(t + Duration::from_secs(3));
        assert_eq!(held, Held::default());
        let ended = ended.expect("ended");
        assert_eq!((ended.id, ended.reason), (id, MoveEnd::Time));
        assert!(m.active.is_none());
    }

    #[test]
    fn small_values_nudge_and_a_new_move_replaces() {
        let t = Instant::now();
        let mut m = Mover::default();
        m.start(args(-0.3, 5.0), [0.0; 3], None, t);
        let (held, _) = m.tick(t);
        assert!(held.back && held.nudge_fb && !held.forward);
        let (_, replaced) = m.start(args(1.0, 5.0), [0.0; 3], None, t);
        assert_eq!(replaced.expect("replaced").reason, MoveEnd::Replaced);
        assert_eq!(m.finish(MoveEnd::Stop, t).expect("stopped").reason, MoveEnd::Stop);
        assert!(m.finish(MoveEnd::Stop, t).is_none());
    }

    #[test]
    fn setup_happens_once() {
        let t = Instant::now();
        let mut m = Mover::default();
        let mut a = args(0.0, 1.0);
        a.fly = true;
        a.face = Some(90.0);
        m.start(a, [0.0; 3], None, t);
        assert_eq!(m.take_setup(), Some((true, Some(90.0))));
        assert_eq!(m.take_setup(), None);
    }

    #[test]
    fn heading_and_yaw_agree() {
        // yaw 0 faces east; east is 90 on the compass
        assert!((heading_of_yaw(0.0) - 90.0).abs() < 1e-4);
        assert!((heading_of_yaw(std::f32::consts::FRAC_PI_2) - 0.0).abs() < 1e-4);
        for b in [0.0f32, 45.0, 180.0, 270.0] {
            assert!((heading_of_yaw(yaw_of_heading(b)) - b).abs() < 1e-3, "{b}");
        }
    }
}
