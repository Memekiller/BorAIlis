//! `IbashoAgent clickAt`: a spot of one of the agent's pictures, touched,
//! sat on, walked to or named. The mouse is never moved and nothing of the
//! viewer's interface can be reached: a ray goes into the world alone, from
//! where the camera was when that picture was taken, so the agent may look
//! first and click later, whatever the camera did since.

use super::super::App;
use aurora_net::NetCommand;
use borailis_bridge::Llsd;
use borailis_bridge::events::vec3;
use borailis_bridge::ops::{ClickAction, ClickArgs};
use borailis_bridge::request::error;
use glam::Vec3;
use std::collections::VecDeque;

/// Pictures kept to click in.
const KEPT: usize = 16;

/// The view a picture was taken with.
#[derive(Clone)]
pub(super) struct View {
    /// The picture's name (`ops::shot_name`).
    pub name: String,
    pub region: Option<aurora_net::RegionHandle>,
    pub eye: Vec3,
    /// Where the picture's corners look, on a plane one metre ahead: top
    /// left, top right, bottom left, bottom right.
    pub corners: [Vec3; 4],
    /// The near plane: nothing nearer is in the picture.
    pub near: f32,
}

impl View {
    /// From the rays through the corners of the frame drawn.
    pub fn new(
        name: String,
        region: Option<aurora_net::RegionHandle>,
        eye: Vec3,
        forward: Vec3,
        near: f32,
        rays: [Option<(Vec3, Vec3)>; 4],
    ) -> Option<View> {
        let mut corners = [Vec3::ZERO; 4];
        for (c, ray) in corners.iter_mut().zip(rays) {
            let dir = ray?.1;
            let ahead = dir.dot(forward);
            if ahead < 1e-3 {
                return None;
            }
            *c = dir / ahead;
        }
        Some(View {
            name,
            region,
            eye,
            corners,
            near,
        })
    }

    /// The ray through a spot of the picture, 0..1 across and down.
    fn ray(&self, at: [f32; 2]) -> (Vec3, Vec3) {
        let [tl, tr, bl, br] = self.corners;
        let dir = tl.lerp(tr, at[0]).lerp(bl.lerp(br, at[0]), at[1]);
        (self.eye + dir * self.near, dir.normalize_or(Vec3::X))
    }
}

#[derive(Default)]
pub(super) struct Views(VecDeque<View>);

impl Views {
    pub fn keep(&mut self, v: View) {
        self.0.retain(|o| o.name != v.name);
        self.0.push_back(v);
        while self.0.len() > KEPT {
            self.0.pop_front();
        }
    }

    pub fn clear(&mut self) {
        self.0.clear();
    }

    fn find(&self, name: Option<&str>) -> Option<&View> {
        match name {
            Some(n) => self.0.iter().find(|v| v.name == n),
            None => self.0.back(),
        }
    }
}

impl App {
    pub(super) fn borailis_click(&mut self, a: &ClickArgs) -> Llsd {
        let Some(view) = self.agent_bridge.views.find(a.shot.as_deref()) else {
            return error("no such picture to click in; take one first (saveSnapshot)");
        };
        if view.region != self.world.main_region {
            return error("that picture was taken in another region; take a new one");
        }
        let ray = view.ray(a.at);
        let far = self.settings.draw_distance.max(64.0);
        let mut among = Vec::new();
        // our own body and the others' don't stand in the way of a click on
        // what is behind them; to be named, they do
        let seen = if a.action == ClickAction::Inspect {
            self.scene.inventory_surface(&self.world, ray, far, &mut among)
        } else {
            self.scene.creation_surface(&self.world, ray, far, &mut among)
        };
        // what the left button takes there: also an unseen prim made to be
        // touched in front of what is seen
        let (point, idx) = match a.action {
            ClickAction::Touch | ClickAction::Sit => {
                let (p, i) = self
                    .scene
                    .left_selection_pick(&self.world, Some(ray), seen.map(|s| s.0), false, false, far);
                match i {
                    Some(i) => (p.or(seen.map(|s| s.0)), Some(i)),
                    None => (seen.map(|s| s.0), seen.and_then(|s| s.1)),
                }
            }
            _ => (seen.map(|s| s.0), seen.and_then(|s| s.1)),
        };
        let mut m = Llsd::new_map();
        let Some(point) = point else {
            if a.action != ClickAction::Inspect {
                return error("nothing there within the draw distance (sky, or not loaded yet)");
            }
            m.insert("hit", "nothing");
            return m;
        };
        m.insert("pos", vec3([point.x, point.y, point.z]));
        m.insert("dist", point.distance(self.world.agent.position) as f64);
        let object = idx.and_then(|i| self.world.objects.get(i).map(|o| (i, o.key, o.full_id, o.is_avatar())));
        match object {
            None => m.insert("hit", "ground"),
            Some((_, _, id, true)) => {
                m.insert("hit", "avatar");
                m.insert("id", id);
                if let Some(n) = self.borailis_name(&id) {
                    m.insert("name", n.get("display_name").clone());
                }
            }
            Some((i, _, id, false)) => {
                m.insert("hit", "object");
                m.insert("id", id);
                let root = crate::interaction::root(&self.world, i).and_then(|(r, _)| self.world.objects.get(r));
                if let Some(root) = root {
                    m.insert("root_id", root.full_id);
                    let flags = root.update_flags | self.world.objects.get(i).map_or(0, |o| o.update_flags);
                    m.insert("touchable", flags & crate::ui::context::flags::HANDLE_TOUCH != 0);
                    let name = self.agent_bridge.props.get(&root.full_id, std::time::Instant::now());
                    if let Some(p) = name {
                        m.insert("name", p.name.clone());
                    }
                }
                if let Some(s) = self.scene.left_touch_surface(&self.world, i, ray) {
                    m.insert("face", s.face);
                }
            }
        }
        match (a.action, object) {
            (ClickAction::Inspect, _) => {}
            (ClickAction::Walk, _) => {
                let walk = self.borailis_walk_to(point, 0.5, false);
                if walk.has("error") {
                    return walk;
                }
            }
            (ClickAction::Touch | ClickAction::Sit, Some((i, key, id, false))) => {
                // RLVa: an object out of reach is not clicked at all
                if !self.world.rlva_can_interact_at(i, Some(point)) {
                    return error("RLVa: that object is out of reach");
                }
                if a.action == ClickAction::Sit {
                    let offset = super::super::object_actions::object_sit_offset(&self.world, &self.camera, i, point, Some(ray))
                        .unwrap_or(Vec3::ZERO);
                    self.send(NetCommand::RequestSit {
                        handle: key.region,
                        target: id,
                        offset,
                    });
                } else {
                    if !self.world.rlva_can_touch_at(key.region, key.local_id, Some(point)) {
                        return error("RLVa: that object can't be touched");
                    }
                    let surface = self.scene.left_touch_surface(&self.world, i, ray).unwrap_or_default();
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
                }
            }
            _ => return error("there is no object at that spot, only the ground"),
        }
        m
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn view(name: &str, near: f32) -> View {
        // looking along +x: +y left, +z up, 90 degrees across and down
        let d = |y: f32, z: f32| Some((Vec3::ZERO, Vec3::new(1.0, y, z).normalize()));
        let rays = [d(1.0, 1.0), d(-1.0, 1.0), d(1.0, -1.0), d(-1.0, -1.0)];
        View::new(name.into(), None, Vec3::new(1.0, 2.0, 3.0), Vec3::X, near, rays).expect("view")
    }

    #[test]
    fn a_spot_of_the_picture_is_a_ray_of_its_camera() {
        let v = view("a", 0.0);
        let (eye, dir) = v.ray([0.5, 0.5]);
        assert_eq!(eye, Vec3::new(1.0, 2.0, 3.0));
        assert!(dir.distance(Vec3::X) < 1e-5);
        // an overhead picture cut open: what was cut off is not clicked
        assert_eq!(view("b", 5.0).ray([0.5, 0.5]).0, Vec3::new(6.0, 2.0, 3.0));
        // a quarter from the left, three quarters down: exact, not an
        // interpolation of angles
        let (_, dir) = v.ray([0.25, 0.75]);
        assert!(dir.distance(Vec3::new(1.0, 0.5, -0.5).normalize()) < 1e-5, "{dir}");
    }

    #[test]
    fn the_last_picture_or_the_named_one() {
        let mut views = Views::default();
        assert!(views.find(None).is_none());
        for i in 0..KEPT + 2 {
            views.keep(view(&format!("p{i}"), 0.0));
        }
        assert_eq!(views.find(None).map(|v| v.name.as_str()), Some("p17"));
        assert!(views.find(Some("p5")).is_some());
        assert!(views.find(Some("p0")).is_none(), "the oldest go");
    }
}
