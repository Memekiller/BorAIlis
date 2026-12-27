//! What the agent bridge asks of the scene (docs/borailis-hooks.md): what
//! holds a walker up below a point, and what a ray from one of the agent's
//! pictures meets first.

use super::Scene;
use super::picking::ray_may_hit;
use crate::world::World;
use aurora_prim::params::LL_PCODE_VOLUME;
use glam::Vec3;
use std::time::Instant;
use uuid::Uuid;

/// Prims looked through one after the other below a point: several floors.
const MAX_SEEN: usize = 64;

impl Scene {
    /// Ibasho's `probeGround` cast: the highest surface of a rezzed object
    /// within `depth` m straight below `from`, and its object. Invisible
    /// ones count (they hold a walker up); avatars, what they wear, phantom
    /// objects, trees and grass do not.
    pub(crate) fn support_below(&self, world: &World, from: Vec3, depth: f32) -> Option<(f32, Uuid)> {
        let ray = (from, -Vec3::Z);
        let mut candidates = Vec::new();
        self.pick.ray_candidates(ray, &mut candidates);
        let now = Instant::now();
        let mut best: Option<(f32, Uuid)> = None;
        let mut seen = 0;
        for idx in candidates {
            let (Some(g), Some(o)) = (self.gpu.get(idx), world.objects.get(idx)) else {
                continue;
            };
            if g.hud
                || g.rigged
                || g.is_avatar
                || g.owner_avatar.is_some()
                || o.pcode != LL_PCODE_VOLUME
                || o.update_flags & crate::build::edits::FLAGS_PHANTOM != 0
                || !ray_may_hit(g, ray)
            {
                continue;
            }
            seen += 1;
            if seen > MAX_SEEN {
                break;
            }
            if let Some(hit) = self.face_hit(world, idx, ray, now, false)
                && hit.t.is_finite()
                && (0.0..=depth).contains(&hit.t)
            {
                let z = from.z - hit.t;
                if best.is_none_or(|(b, _)| z > b) {
                    best = Some((z, o.full_id));
                }
            }
        }
        best
    }
}
