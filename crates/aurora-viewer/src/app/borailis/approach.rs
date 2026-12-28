//! `startAutoPilot {object}`: a walk to an object, by its id or its name.
//! An object's own position is mostly inside it, or on the far side of a
//! wall from where it is used: the walk goes to a spot beside it instead,
//! with a floor to stand on and nothing between the spot and the object.

use super::super::App;
use super::waits::{Step, Wait};
use aurora_net::NetCommand;
use borailis_bridge::Llsd;
use borailis_bridge::events::vec3;
use borailis_bridge::objects::ObjectView;
use borailis_bridge::ops::WalkToArgs;
use borailis_bridge::request::{Ticket, error};
use glam::{Quat, Vec2, Vec3};
use std::time::{Duration, Instant};
use uuid::Uuid;

/// Kept between the object's box and the spot: half an avatar's width
/// (pathing::BODY_RADIUS) and an arm's length less.
const BESIDE: f32 = 0.7;
/// A storey: an object this far over our feet is still in our room.
const STOREY: f32 = 2.5;
/// Height of the look from the spot to the object.
const EYES: f32 = 1.0;
/// Above what is stepped over.
const WAIST: f32 = 0.6;
/// The look ends this far before the object's own surface.
const SKIN: f32 = 0.05;
/// What is no higher than this over the floor is walked onto.
const STEP: f32 = 0.5;
/// A spot up on something (a table beside the chair) is taken only when the
/// others are this much farther.
const UPHILL: f32 = 5.0;
/// Ids are recognised from as many characters as Ibasho's lists show.
const SHORT_ID: usize = 8;
/// Other objects of that name told in the answer.
const OTHERS: usize = 5;

pub(super) struct Approach {
    args: WalkToArgs,
}

pub(super) struct Arrival {
    /// The autopilot's target, to know our walk from a later one.
    target: Vec3,
    spot: Vec3,
    within: f32,
    reply: Llsd,
}

/// What an object covers, seen from above: a box along its own axis.
#[derive(Debug, Clone, Copy)]
struct Footprint {
    center: Vec2,
    axis: Vec2,
    half: Vec2,
    bottom: f32,
    top: f32,
}

impl Footprint {
    /// Of prims given by position, rotation and scale, the root first.
    fn of(prims: &[(Vec3, Quat, Vec3)]) -> Option<Footprint> {
        let turned = prims.first()?.1 * Vec3::X;
        // (a root standing on its end: along the region's axes)
        let axis = turned
            .truncate()
            .try_normalize()
            .filter(|_| turned.z.abs() < 0.9)
            .unwrap_or(Vec2::X);
        let (mut low, mut high) = (Vec3::INFINITY, Vec3::NEG_INFINITY);
        for (pos, rot, scale) in prims {
            for i in 0..8 {
                let side = |bit: i32| if i & bit == 0 { -0.5 } else { 0.5 };
                let p = *pos + *rot * (*scale * Vec3::new(side(1), side(2), side(4)));
                let flat = p.truncate();
                let p = Vec3::new(flat.dot(axis), flat.dot(axis.perp()), p.z);
                low = low.min(p);
                high = high.max(p);
            }
        }
        if !low.is_finite() || !high.is_finite() {
            return None;
        }
        let mid = (low + high) * 0.5;
        Some(Footprint {
            center: axis * mid.x + axis.perp() * mid.y,
            axis,
            half: ((high - low) * 0.5).truncate(),
            bottom: low.z,
            top: high.z,
        })
    }

    fn local(&self, p: Vec2) -> Vec2 {
        let d = p - self.center;
        Vec2::new(d.dot(self.axis), d.dot(self.axis.perp()))
    }

    fn world(&self, l: Vec2) -> Vec2 {
        self.center + self.axis * l.x + self.axis.perp() * l.y
    }

    fn nearest(&self, p: Vec2) -> Vec2 {
        self.world(self.local(p).clamp(-self.half, self.half))
    }

    fn covers(&self, p: Vec2) -> bool {
        let l = self.local(p).abs();
        l.x <= self.half.x && l.y <= self.half.y
    }

    /// Places around it, `BESIDE` off its sides, the nearest to `from` first.
    fn around(&self, from: Vec2) -> Vec<Vec2> {
        let out = self.half + BESIDE;
        let me = self.local(from);
        let mut spots = Vec::new();
        for (side, along) in [(0, 1), (1, 0)] {
            let reach = self.half[along];
            let steps = ((reach * 2.0).ceil() as usize).clamp(2, 12);
            let places = (0..=steps)
                .map(|i| -reach + reach * 2.0 * i as f32 / steps as f32)
                .chain([me[along].clamp(-reach, reach)]);
            for at in places {
                for sign in [-1.0, 1.0] {
                    let mut l = Vec2::ZERO;
                    l[side] = out[side] * sign;
                    l[along] = at;
                    spots.push(self.world(l));
                }
            }
        }
        spots.sort_by(|a, b| a.distance(from).total_cmp(&b.distance(from)));
        spots
    }

    /// Something to stand on, for someone whose floor is at `floor`: a rug, a
    /// dance floor, a pad.
    fn walked_onto(&self, floor: f32) -> bool {
        (self.top - floor).abs() <= STEP && self.half.min_element() >= 0.3
    }
}

/// Whether `asked` can be an id or the beginning of one.
fn is_id(asked: &str) -> bool {
    asked.len() >= SHORT_ID && asked.chars().all(|c| c.is_ascii_hexdigit() || c == '-')
}

fn told(v: &ObjectView, name: Option<&str>) -> Llsd {
    let mut m = Llsd::new_map();
    m.insert("id", v.id);
    if let Some(name) = name {
        m.insert("name", name.to_owned());
    }
    m.insert("pos", vec3(v.pos));
    m.insert("dist", v.dist as f64);
    m
}

impl App {
    pub(super) fn borailis_approach(&mut self, ticket: Ticket, args: WalkToArgs) {
        let time = args.timeout + 5.0;
        self.agent_bridge.waits.push(ticket, time, Wait::Approach(Approach { args }));
    }

    pub(super) fn borailis_approach_step(&mut self, to: &Approach, waited: Duration) -> Step {
        let a = &to.args;
        let asked = a.object.to_lowercase();
        let now = Instant::now();
        let mut views = self.borailis_object_views(false);
        views.sort_by(|x, y| x.dist.total_cmp(&y.dist));
        if is_id(&asked) {
            let whole = Uuid::parse_str(&asked).ok();
            if whole.is_some_and(|id| self.world.person_name(&id).is_some() && self.borailis_prim_view(&id).is_none()) {
                return Step::Done(error("that is an avatar; startFollowPilot {leader_id} follows one"));
            }
            let found = match whole {
                Some(id) => self.borailis_prim_view(&id),
                None => views.iter().find(|v| v.id.to_string().starts_with(&asked)).cloned(),
            };
            if let Some(v) = found {
                return self.borailis_go_beside(a, &v, Vec::new());
            }
            if whole.is_some() {
                return Step::Done(error("no such object in view"));
            }
        }
        views.retain(|v| v.dist <= a.dist);
        let late = waited.as_secs_f32() >= a.timeout;
        // the nearest that matches, once every nearer one has told its name
        let mut found = Vec::new();
        let mut nameless = 0;
        for v in &views {
            let props = self.agent_bridge.props.get(&v.id, now);
            if v.matches(&asked, props) {
                found.push(v.clone());
            } else if props.is_none() {
                nameless += 1;
                if found.is_empty() && !late {
                    break;
                }
            }
        }
        if let Some(first) = found.first().cloned() {
            return self.borailis_go_beside(a, &first, found.split_off(1));
        }
        if nameless == 0 || late {
            let missing = match nameless {
                0 => String::new(),
                n => format!("; {n} of them haven't told their names yet, ask again or raise timeout"),
            };
            return Step::Done(error(format!(
                "nothing called '{}' among the {} objects within {:.0} m{missing}",
                a.object,
                views.len(),
                a.dist
            )));
        }
        let ids: Vec<Uuid> = views.iter().map(|v| v.id).collect();
        for id in self.agent_bridge.props.to_ask(&ids, now) {
            if let Some(key) = self.borailis_object_key(&id) {
                self.send(NetCommand::RequestObjectProperties {
                    handle: key.region,
                    object: id,
                });
            }
        }
        Step::Waiting
    }

    fn borailis_go_beside(&mut self, a: &WalkToArgs, v: &ObjectView, others: Vec<ObjectView>) -> Step {
        let Some(shape) = self.borailis_footprint(&v.id) else {
            return Step::Done(error("that object isn't loaded yet"));
        };
        let now = Instant::now();
        let name = |v: &ObjectView| self.agent_bridge.props.get(&v.id, now).map(|p| p.name.clone());
        let mut reply = told(v, name(v).as_deref());
        if !others.is_empty() {
            let list = others.iter().take(OTHERS).map(|o| told(o, name(o).as_deref())).collect();
            reply.insert("others", Llsd::Array(list));
        }
        let me = self.world.agent.position;
        let feet = me.z - self.pelvis_to_foot();
        // inside a building, or on a floor, already: there is nowhere nearer
        let inside =
            shape.covers(me.truncate()) && shape.half.min_element() > 1.5 && (shape.bottom - STEP..=shape.top + STEP).contains(&feet);
        if inside {
            reply.insert("arrived", true);
            reply.insert("spot", vec3([me.x, me.y, me.z]));
            return Step::Done(reply);
        }
        let (spot, clear) = self.borailis_spot_beside(&shape, &v.id, feet);
        if !clear {
            reply.insert("note", "no clear spot seen beside it: the walk may stop short");
        }
        reply.insert("spot", vec3([spot.x, spot.y, spot.z]));
        let within = a.stop_distance.max(0.5);
        let started = self.borailis_walk_to(spot, within, a.allow_flying);
        if started.has("error") {
            return Step::Done(started);
        }
        match self.autopilot.as_ref().filter(|_| a.wait > 0.0) {
            Some(pilot) => {
                let target = pilot.target;
                let walk = Arrival {
                    target,
                    spot,
                    within,
                    reply,
                };
                Step::Next(Wait::Arrival(walk), a.wait)
            }
            None => Step::Done(reply),
        }
    }

    /// Of the linkset, or of the one prim when it isn't its root.
    fn borailis_footprint(&self, id: &Uuid) -> Option<Footprint> {
        let idx = self.world.objects.index_of_uuid(id)?;
        let prims = if crate::build::root_of(&self.world, idx) == idx {
            crate::build::family(&self.world, idx)
        } else {
            vec![idx]
        };
        let now = Instant::now();
        let boxes: Vec<_> = prims
            .into_iter()
            .filter(|i| self.world.objects.get(*i).is_some_and(|o| !o.is_avatar()))
            .filter_map(|i| {
                let (pos, rot, _) = crate::scene::Scene::object_transform(&self.world, i, now, 0)?;
                Some((pos, rot, self.world.objects.get(i)?.scale))
            })
            .collect();
        Footprint::of(&boxes)
    }

    /// Where to stand for it, on the floor, and whether nothing was seen
    /// between the two.
    fn borailis_spot_beside(&self, shape: &Footprint, id: &Uuid, feet: f32) -> (Vec3, bool) {
        let me = self.world.agent.position.truncate();
        // the floor is looked for from our own storey when it stands there
        let level = if (shape.bottom - STOREY..=shape.top + STEP).contains(&feet) {
            feet
        } else {
            shape.bottom
        };
        let spots: Vec<Vec3> = shape.around(me).into_iter().map(|p| self.borailis_floor(p.extend(level))).collect();
        let lowest = spots.iter().map(|s| s.z).fold(f32::INFINITY, f32::min);
        let best = spots
            .iter()
            .filter(|s| self.borailis_fits(**s) && self.borailis_sees(**s, shape, id))
            .map(|s| (s.truncate().distance(me) + if s.z > lowest + STEP { UPHILL } else { 0.0 }, *s))
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, s)| s);
        let floor = best.map_or(level, |s| s.z);
        if shape.walked_onto(floor) {
            return (self.borailis_floor(shape.center.extend(floor)), true);
        }
        match best {
            Some(s) => (s, true),
            None => (spots.first().copied().unwrap_or(shape.center.extend(level)), false),
        }
    }

    /// Nothing else between the spot and the object. Looked at both ways: a
    /// look from inside something solid doesn't see it.
    fn borailis_sees(&self, spot: Vec3, shape: &Footprint, id: &Uuid) -> bool {
        let eye = spot + Vec3::Z * EYES;
        let mid = (shape.bottom + shape.top) * 0.5;
        let aim = shape
            .nearest(spot.truncate())
            .extend(eye.z.clamp(shape.bottom.min(mid), shape.top.max(mid)));
        let Some(dir) = (aim - eye).try_normalize() else {
            return true;
        };
        let near = aim - dir * SKIN;
        self.borailis_clear(eye, near, Some(id)) && self.borailis_clear(near, eye, Some(id))
    }

    /// Room for a body at the spot.
    fn borailis_fits(&self, spot: Vec3) -> bool {
        const SIDES: usize = 8;
        let reach = crate::pathing::BODY_RADIUS + crate::pathing::BODY_MARGIN;
        [WAIST, EYES].into_iter().all(|height| {
            let mid = spot + Vec3::Z * height;
            (0..SIDES).all(|i| {
                let (sin, cos) = (i as f32 / SIDES as f32 * std::f32::consts::TAU).sin_cos();
                let edge = mid + Vec3::new(cos, sin, 0.0) * reach;
                self.borailis_clear(mid, edge, None) && self.borailis_clear(edge, mid, None)
            })
        })
    }

    /// No surface between two points, those of `own`'s linkset apart.
    fn borailis_clear(&self, from: Vec3, to: Vec3, own: Option<&Uuid>) -> bool {
        let far = from.distance(to);
        let Some(dir) = (to - from).try_normalize() else {
            return true;
        };
        match self.scene.creation_surface(&self.world, (from, dir), far, &mut Vec::new()) {
            None => true,
            Some((p, hit)) => {
                let root = |i: usize| crate::build::root_of(&self.world, i);
                let own = own.and_then(|id| self.world.objects.index_of_uuid(id)).map(root);
                p.distance(from) > far || (own.is_some() && hit.map(root) == own)
            }
        }
    }

    /// The walk to a coordinate just begun, when its arrival is waited for.
    pub(super) fn borailis_arrival(&self, wait: f32) -> Option<Arrival> {
        let pilot = self.autopilot.as_ref().filter(|p| wait > 0.0 && p.leader.is_none())?;
        let target = pilot.target;
        let spot = if self.world.agent.flying {
            target - Vec3::Z * self.pelvis_to_foot()
        } else {
            self.borailis_floor(target)
        };
        Some(Arrival {
            target,
            spot,
            within: pilot.stops_within(),
            reply: Llsd::new_map(),
        })
    }

    pub(super) fn borailis_arrival_step(&mut self, walk: &Arrival) -> Step {
        let ours = |p: &crate::autopilot::AutoPilot| p.leader.is_none() && p.target.truncate().distance(walk.target.truncate()) < 0.1;
        let ours_later = |goal: Vec3| goal.truncate().distance(walk.target.truncate()) < 0.1;
        if self.autopilot.as_ref().is_some_and(ours) || self.agent_bridge.retreats.goal().is_some_and(ours_later) {
            return Step::Waiting;
        }
        Step::Done(self.borailis_arrived(walk, false))
    }

    /// Where the walk brought us, or has so far.
    pub(super) fn borailis_arrived(&self, walk: &Arrival, walking: bool) -> Llsd {
        let me = self.world.agent.position;
        let left = me.truncate().distance(walk.spot.truncate());
        let level = (me.z - self.pelvis_to_foot() - walk.spot.z).abs() < STOREY * 0.5;
        let mut m = walk.reply.clone();
        m.insert("arrived", !walking && level && left <= walk.within + 0.75);
        if walking {
            m.insert("walking", true);
        }
        m.insert("at", vec3([me.x, me.y, me.z]));
        m.insert("left", left as f64);
        m
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bench() -> Footprint {
        // 4 m long, turned a quarter: it runs along y
        let turn = Quat::from_rotation_z(std::f32::consts::FRAC_PI_2);
        Footprint::of(&[(Vec3::new(10.0, 10.0, 20.5), turn, Vec3::new(4.0, 1.0, 1.0))]).expect("a box")
    }

    #[test]
    fn the_nearest_spot_is_off_the_near_side() {
        let b = bench();
        assert!((b.top - 21.0).abs() < 1e-4 && (b.bottom - 20.0).abs() < 1e-4);
        let near = b.around(Vec2::new(0.0, 11.0))[0];
        assert!(near.distance(Vec2::new(10.0 - 0.5 - BESIDE, 11.0)) < 1e-3, "{near}");
        // every spot is clear of the box, and both sides are there
        let all = b.around(Vec2::ZERO);
        assert!(all.iter().all(|s| s.distance(b.nearest(*s)) > BESIDE - 1e-3));
        assert!(all.iter().any(|s| s.x > 11.0) && all.iter().any(|s| s.y > 12.5));
    }

    #[test]
    fn a_linkset_counts_whole() {
        let prim = |x: f32| (Vec3::new(x, 0.0, 1.0), Quat::IDENTITY, Vec3::splat(1.0));
        let f = Footprint::of(&[prim(0.0), prim(6.0)]).expect("two boxes");
        assert!((f.center.x - 3.0).abs() < 1e-4 && (f.half.x - 3.5).abs() < 1e-4);
        assert!(f.covers(Vec2::new(3.0, 0.2)) && !f.covers(Vec2::new(3.0, 0.8)));
        assert!(Footprint::of(&[]).is_none());
    }

    #[test]
    fn a_rug_is_walked_onto_and_a_shelf_is_not() {
        let flat = |z: f32| Footprint::of(&[(Vec3::new(0.0, 0.0, z), Quat::IDENTITY, Vec3::new(2.0, 2.0, 0.1))]).expect("flat");
        assert!(flat(20.05).walked_onto(20.0));
        assert!(!flat(21.5).walked_onto(20.0));
        assert!(!bench().walked_onto(20.0));
    }

    #[test]
    fn ids_are_told_from_names() {
        assert!(is_id("5e953a52") && is_id("5e953a52-0000-4000-8000-000000000000"));
        assert!(!is_id("cafe") && !is_id("chair") && !is_id("face cream"));
    }
}
