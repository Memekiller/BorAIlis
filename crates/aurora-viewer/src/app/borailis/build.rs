// Original copyright notices of the code this file ports or follows, from
// Firestorm's sources (indra/):
//   [Firestorm] newview/llpanelpermissions.cpp
//     Copyright (C) 2010, Linden Research, Inc.
//     originally LGPL 2.1 only
//   [Firestorm] newview/llpanelobject.cpp
//     Copyright (C) 2010, Linden Research, Inc.
//     originally LGPL 2.1 only
//   [Firestorm] newview/llpanelface.cpp
//     Copyright (C) 2010, Linden Research, Inc.
//     originally LGPL 2.1 only
// Firestorm's changes to these sources: Copyright (C) The Phoenix Firestorm
// Project, Inc. Translated to Rust and modified by the BorAIlis contributors
// (a modified version of Aurora Viewer) from December 2026 on (dates in the
// Git history). LGPL 2.1 code is distributed here under GPL-3.0-or-later.
// See NOTICE.md.

//! The agent's building: `IbashoBuild` and the edit selection. One object at
//! a time goes through the build tool's own functions (its rights, RLVa and
//! validity checks included), without the person's selection being touched.
//!
//! What the edit window asks the person to confirm, the agent is refused:
//! taking, deleting or selling something that isn't its own, or that is
//! locked.

use super::super::App;
use super::super::inventory_drag;
use super::waits::{Step, Wait};
use crate::build::{BuildSettings, BuildTool, EditMode, FLAGS_CREATE_SELECTED, can_transform, root_of};
use crate::ui::context::{ObjectFacts, flags, wearer};
use crate::world::World;
use crate::world::inventory::actions as rules;
use crate::world::objects::ObjKey;
use aurora_net::build::{BuildCmd, NewPrim, derez, perm, perm_field};
use aurora_prim::VolumeParams;
use aurora_prim::params::{
    LL_PCODE_PATH_CIRCLE, LL_PCODE_PATH_CIRCLE_33, LL_PCODE_PATH_CIRCLE2, LL_PCODE_PATH_LINE, LL_PCODE_PROFILE_CIRCLE,
    LL_PCODE_PROFILE_CIRCLE_HALF, LL_PCODE_PROFILE_EQUALTRI, LL_PCODE_PROFILE_SQUARE, LL_PCODE_VOLUME, PathParams, ProfileParams,
};
use borailis_bridge::Llsd;
use borailis_bridge::events::Event;
use borailis_bridge::ops::make::{Change, FaceChange, MakeOp, Rotation, Shape, ShapeChange};
use borailis_bridge::request::{Ticket, error};
use glam::{Quat, Vec3};
use std::collections::HashSet;
use std::time::{Duration, Instant};
use uuid::Uuid;

/// How long the region may take to answer with a new object.
const NEW_OBJECT_SECS: f32 = 15.0;
/// How long a link may take: the properties, then the region.
const LINK_SECS: f32 = 20.0;
/// How long the properties of the objects to link may take.
const LINK_PROPERTIES: Duration = Duration::from_secs(8);
/// `request`: how long an object may take to tell its properties.
const REQUEST_FOR: Duration = Duration::from_secs(30);
/// Where something new goes when no place is given: this far ahead.
const AHEAD: f32 = 2.0;
const TEM_FULLBRIGHT: u8 = 1 << 5;
const TEM_SHINY_SHIFT: u8 = 6;

/// An object asked for (create, rez, duplicate), not here yet.
pub(super) struct NewObject {
    /// Created-selected objects that were already there.
    known: HashSet<Uuid>,
    change: Box<Change>,
}

pub(super) struct Link {
    ids: Vec<Uuid>,
    asked: Instant,
    sent: bool,
}

/// The shape as the Object tab makes it from its list of types.
fn base_shape(shape: Shape) -> VolumeParams {
    let circle = LL_PCODE_PATH_CIRCLE;
    let line = LL_PCODE_PATH_LINE;
    let (profile, path, scale) = match shape {
        Shape::Box => (LL_PCODE_PROFILE_SQUARE, line, [1.0, 1.0]),
        Shape::Cylinder => (LL_PCODE_PROFILE_CIRCLE, line, [1.0, 1.0]),
        Shape::Prism => (LL_PCODE_PROFILE_EQUALTRI, line, [1.0, 1.0]),
        Shape::Sphere => (LL_PCODE_PROFILE_CIRCLE_HALF, circle, [1.0, 1.0]),
        Shape::Torus => (LL_PCODE_PROFILE_CIRCLE, circle, [1.0, 0.25]),
        Shape::Tube => (LL_PCODE_PROFILE_SQUARE, circle, [1.0, 0.25]),
        Shape::Ring => (LL_PCODE_PROFILE_EQUALTRI, circle, [1.0, 0.25]),
        Shape::Cone => (LL_PCODE_PROFILE_CIRCLE, line, [0.0, 0.0]),
        Shape::Pyramid => (LL_PCODE_PROFILE_SQUARE, line, [0.0, 0.0]),
    };
    VolumeParams {
        profile: ProfileParams {
            curve_type: profile,
            ..Default::default()
        },
        path: PathParams {
            curve_type: path,
            scale,
            ..Default::default()
        },
        sculpt: None,
    }
}

fn reshape(v: &mut VolumeParams, c: &ShapeChange) {
    if let Some(shape) = c.shape {
        *v = base_shape(shape);
    }
    if let Some([begin, end]) = c.profile_cut {
        (v.profile.begin, v.profile.end) = (begin, end);
    }
    if let Some([begin, end]) = c.path_cut {
        (v.path.begin, v.path.end) = (begin, end);
    }
    if let Some(hollow) = c.hollow {
        v.profile.hollow = hollow;
    }
    if let Some([begin, end]) = c.twist {
        (v.path.twist_begin, v.path.twist_end) = (begin, end);
    }
    if let Some(shear) = c.top_shear {
        v.path.shear = shear;
    }
    if let Some(hole) = c.hole_size {
        v.path.scale = hole;
    }
    if let Some(taper) = c.taper {
        let round = [LL_PCODE_PATH_CIRCLE, LL_PCODE_PATH_CIRCLE_33, LL_PCODE_PATH_CIRCLE2].contains(&v.path.curve_type);
        if round {
            v.path.taper = taper;
        } else {
            // a straight prim's taper is the size of its top
            v.path.scale = taper.map(|t| 1.0 - t);
        }
    }
    if let Some(offset) = c.radius_offset {
        v.path.radius_offset = offset;
    }
    if let Some(turns) = c.revolutions {
        v.path.revolutions = turns;
    }
    if let Some(skew) = c.skew {
        v.path.skew = skew;
    }
}

fn reface(tf: &mut aurora_prim::te::TextureFace, c: &FaceChange, texture: Option<Uuid>) {
    if let Some(rgb) = c.color {
        tf.color[..3].copy_from_slice(&rgb);
    }
    if let Some(alpha) = c.alpha {
        tf.color[3] = alpha;
    }
    if let Some(id) = texture {
        tf.texture = id;
    }
    if let Some([s, t]) = c.repeats {
        (tf.scale_s, tf.scale_t) = (s, t);
    }
    if let Some(glow) = c.glow {
        tf.glow = glow;
    }
    if let Some(on) = c.fullbright {
        tf.bump_shiny_fullbright = tf.bump_shiny_fullbright & !TEM_FULLBRIGHT | if on { TEM_FULLBRIGHT } else { 0 };
    }
    if let Some(shiny) = c.shiny {
        tf.bump_shiny_fullbright = tf.bump_shiny_fullbright & !(3 << TEM_SHINY_SHIFT) | (shiny & 3) << TEM_SHINY_SHIFT;
    }
}

fn quat(r: Rotation) -> Quat {
    match r {
        Rotation::Quat([x, y, z, w]) => Quat::from_xyzw(x, y, z, w).normalize(),
        Rotation::Euler(d) => crate::build::geom::rotation_from_euler(Vec3::from(d.map(f32::to_radians))),
    }
}

fn count_reply(n: usize) -> Llsd {
    let mut m = Llsd::new_map();
    m.insert("count", n as i32);
    m
}

/// A root of the world (nothing worn) and its flags.
fn world_root(world: &World, id: &Uuid) -> Result<(usize, u32), String> {
    let missing = || format!("no such object in view: {id}");
    let idx = world.objects.index_of_uuid(id).ok_or_else(missing)?;
    let o = world.objects.get(idx).filter(|o| !o.is_avatar()).ok_or_else(missing)?;
    if wearer(world, idx).is_some() {
        return Err(format!("{id} is worn"));
    }
    if root_of(world, idx) != idx {
        return Err(format!("{id} is part of a linkset; name its root"));
    }
    Ok((idx, o.update_flags))
}

/// Mine and not locked: what the edit window takes or deletes unasked.
fn free_to_remove(id: &Uuid, f: u32) -> Result<(), String> {
    if f & flags::OBJECT_YOU_OWNER == 0 {
        return Err(format!("{id} isn't mine"));
    }
    if f & flags::OBJECT_MOVE == 0 {
        return Err(format!("{id} is locked"));
    }
    Ok(())
}

impl App {
    pub(super) fn borailis_make_op(&mut self, ticket: &Ticket, op: MakeOp) -> Option<Llsd> {
        match op {
            MakeOp::Balance => Some(self.borailis_balance()),
            MakeOp::BalanceText => Some(self.borailis_balance_text()),
            MakeOp::Pay { to, amount, desc } => self.borailis_pay(ticket, to, amount, desc),
            MakeOp::Buy { id, price } => self.borailis_buy(ticket, id, price),
            MakeOp::Upload(args) => self.borailis_upload(ticket, *args),
            MakeOp::UploadMesh(args) => self.borailis_upload_mesh(ticket, *args),
            MakeOp::Spectator(on) => {
                let on = self.borailis_spectator(on);
                let mut m = Llsd::new_map();
                m.insert("on", on);
                Some(m)
            }
            MakeOp::RenderUi(visible) => {
                if let Some(visible) = visible {
                    self.interface.set_ui_off(&self.egui_ctx, !visible);
                }
                let mut m = Llsd::new_map();
                m.insert("visible", !self.interface.ui_off);
                Some(m)
            }
            MakeOp::Toggle { key } => Some(match self.borailis_setting_get(&key).get("value") {
                Llsd::Boolean(on) => self.borailis_setting_set(&key, Llsd::Boolean(!on)),
                _ => error(format!("{key} is not a switch")),
            }),
            MakeOp::Request(ids) => {
                let until = Instant::now() + REQUEST_FOR;
                self.agent_bridge.requested.retain(|(id, _)| !ids.contains(id));
                self.agent_bridge.requested.extend(ids.into_iter().map(|id| (id, until)));
                Some(Llsd::new_map())
            }
            MakeOp::Select { ids, add } => Some(self.borailis_select(&ids, add)),
            MakeOp::Deselect(ids) => {
                match ids {
                    None => self.build.deselect_all(&self.world),
                    Some(ids) => {
                        let keys: Vec<ObjKey> = ids.iter().filter_map(|id| self.borailis_object_key(id)).collect();
                        self.build.deselect(&self.world, &keys);
                    }
                }
                self.flush_build();
                Some(self.borailis_selection())
            }
            MakeOp::Selection => Some(self.borailis_selection()),
            MakeOp::Create { shape, change } => self.borailis_create(ticket, shape, change),
            MakeOp::Modify { ids, change } => Some(self.borailis_each(&ids, |app, id| app.borailis_modify(id, &change))),
            MakeOp::Duplicate { id, offset, change } => self.borailis_duplicate(ticket, id, offset, change),
            MakeOp::Rez { item, change } => self.borailis_rez(ticket, item, change),
            MakeOp::Link(ids) => self.borailis_link(ticket, ids),
            MakeOp::Unlink(ids) => Some(self.borailis_each(&ids, |app, id| app.borailis_unlink(id))),
            MakeOp::Take { ids, copy, folder } => Some(self.borailis_take(&ids, copy, folder)),
            MakeOp::Delete(ids) => Some(self.borailis_each(&ids, |app, id| app.borailis_delete(id))),
            MakeOp::Return(ids) => Some(self.borailis_each(&ids, |app, id| app.borailis_return(id))),
        }
    }

    /// The same on each object: `{count}`, with what failed in `errors`; an
    /// error when nothing worked.
    fn borailis_each(&mut self, ids: &[Uuid], mut f: impl FnMut(&mut App, &Uuid) -> Result<(), String>) -> Llsd {
        let mut errors = Vec::new();
        for id in ids {
            if let Err(e) = f(self, id) {
                errors.push(e);
            }
        }
        if errors.len() == ids.len() {
            return error(errors.join("; "));
        }
        let mut m = count_reply(ids.len() - errors.len());
        if !errors.is_empty() {
            m.insert("errors", Llsd::Array(errors.into_iter().map(Llsd::from).collect()));
        }
        m
    }

    /// The objects of `request` whose properties are in, as
    /// `object_properties` events.
    pub(super) fn borailis_requested(&mut self) {
        if self.agent_bridge.requested.is_empty() {
            return;
        }
        let now = Instant::now();
        let waiting = std::mem::take(&mut self.agent_bridge.requested);
        let ids: Vec<Uuid> = waiting.iter().map(|(id, _)| *id).collect();
        for id in self.agent_bridge.props.to_ask(&ids, now) {
            if let Some(key) = self.borailis_object_key(&id) {
                self.send(aurora_net::NetCommand::RequestObjectProperties {
                    handle: key.region,
                    object: id,
                });
            }
        }
        for (id, until) in waiting {
            let told = self
                .agent_bridge
                .props
                .get(&id, now)
                .and_then(|p| Some(self.borailis_prim_view(&id)?.to_llsd(Some(p))));
            match told {
                Some(object) => self.borailis_emit(Event::ObjectProperties(object)),
                None if now < until => self.agent_bridge.requested.push((id, until)),
                None => {}
            }
        }
    }

    fn borailis_select(&mut self, ids: &[Uuid], add: bool) -> Llsd {
        let objects = &self.world.objects;
        let mut idxs: Vec<usize> = Vec::new();
        if add {
            idxs.extend(self.build.selection.iter().filter_map(|k| objects.index_of(k)));
        }
        idxs.extend(ids.iter().filter_map(|id| objects.index_of_uuid(id)));
        if idxs.is_empty() {
            return error("no such object in view");
        }
        let taken = self.build.select_many(&mut self.world, &self.settings.build, &idxs);
        self.flush_build();
        if !taken || self.build.selection.is_empty() {
            return error("the edit tool can't select that now");
        }
        self.borailis_selection()
    }

    fn borailis_selection(&self) -> Llsd {
        let now = Instant::now();
        let list = self
            .build
            .selection
            .iter()
            .filter_map(|k| self.world.objects.index_of(k))
            .filter_map(|i| self.world.objects.get(i))
            .filter_map(|o| {
                Some(
                    self.borailis_prim_view(&o.full_id)?
                        .to_llsd(self.agent_bridge.props.get(&o.full_id, now)),
                )
            })
            .collect();
        let mut m = Llsd::new_map();
        m.insert("objects", Llsd::Array(list));
        m
    }

    /// Run the build tool on one object alone: the person's selection and
    /// face choice are set aside meanwhile, and nothing is selected on the
    /// region. `linked`: this prim only, not its linkset.
    fn borailis_editing<R>(
        &mut self,
        key: ObjKey,
        linked: bool,
        face: Option<u8>,
        f: impl FnOnce(&mut BuildTool, &mut World, &BuildSettings) -> R,
    ) -> Result<R, String> {
        if self.build.replacement_active() {
            return Err("the edit tool is replacing textures; try again later".into());
        }
        let selection = std::mem::replace(&mut self.build.selection, vec![key]);
        let selection_linked = std::mem::replace(&mut self.build.selection_linked, linked);
        let faces = std::mem::take(&mut self.build.faces);
        if let Some(face) = face {
            self.build.faces.insert(key, vec![face]);
        }
        let settings = BuildSettings {
            edit_linked: linked,
            ..self.settings.build.clone()
        };
        let out = f(&mut self.build, &mut self.world, &settings);
        self.build.selection = selection;
        self.build.selection_linked = selection_linked;
        self.build.faces = faces;
        self.flush_build();
        Ok(out)
    }

    /// The texture a face may be given: a built-in one, or that of an
    /// inventory item with copy and transfer (named by the item or by the
    /// asset). Stricter than the edit window, which puts a no-transfer
    /// texture's item in the object's contents along with it.
    fn borailis_texture(&self, id: Uuid) -> Result<Uuid, String> {
        use crate::build::texture_copy::{map_slot_takes, predefined};
        let inv = &self.world.inventory;
        let asset = inv.items.get(&id).filter(|i| i.asset_type == 0).map_or(id, |i| i.asset_id);
        let held = || {
            inv.items
                .values()
                .any(|i| i.asset_id == asset && map_slot_takes(i, self.world.agent_id))
        };
        if !asset.is_nil() && (predefined(asset) || held()) {
            Ok(asset)
        } else {
            Err("that texture isn't one I hold with copy and transfer rights".into())
        }
    }

    pub(super) fn borailis_modify(&mut self, id: &Uuid, c: &Change) -> Result<(), String> {
        let missing = || format!("no such object in view: {id}");
        let world = &self.world;
        let idx = world.objects.index_of_uuid(id).ok_or_else(missing)?;
        let o = world.objects.get(idx).filter(|o| !o.is_avatar()).ok_or_else(missing)?;
        let (key, volume) = (o.key, o.volume);
        let root = root_of(world, idx);
        let is_root = root == idx;
        let worn = wearer(world, idx).is_some();
        let root_object = world.objects.get(root).ok_or_else(missing)?;
        let root_flags = root_object.update_flags;
        let (root_pos, root_rot) = (root_object.position, root_object.rotation);
        let offset = world.region_offset(key.region).ok_or_else(missing)?;

        let moves = c.pos.is_some() || c.local_pos.is_some() || c.rot.is_some() || c.local_rot.is_some();
        let edits = Change {
            pos: None,
            local_pos: None,
            rot: None,
            local_rot: None,
            ..c.clone()
        } != Change::default();
        if moves && !can_transform(world, idx, !is_root, EditMode::Move) {
            return Err(format!("{id} may not be moved (not mine, locked, or restricted)"));
        }
        if edits && !(self.build.can_modify(world, idx) && world.rlva_can_edit(idx)) {
            return Err(format!("{id} may not be modified"));
        }
        if c.scale.is_some() && !can_transform(world, idx, true, EditMode::Stretch) {
            return Err(format!("{id} may not be resized"));
        }
        let shaped = c.shape != ShapeChange::default();
        if shaped && volume.sculpt.is_some() {
            return Err(format!("{id} is a mesh or a sculpt: its shape is its asset's"));
        }
        if let Some((kind, _)) = c.sale {
            // LLPanelPermissions: only the owner sells, and only what the
            // next owner may be given
            let needs = match kind {
                1 => flags::OBJECT_TRANSFER,
                2 => flags::OBJECT_TRANSFER | flags::OBJECT_COPY,
                _ => 0,
            };
            if root_flags & flags::OBJECT_YOU_OWNER == 0 || root_flags & needs != needs {
                return Err(format!("{id} may not be sold that way with the rights I have on it"));
            }
        }
        if c.next_perms.is_some() && root_flags & flags::OBJECT_YOU_OWNER == 0 {
            return Err(format!("{id} isn't mine: its next owner's rights aren't mine to set"));
        }
        let root_only = c.phantom.is_some() || c.physics.is_some() || c.temp.is_some() || c.sale.is_some() || c.next_perms.is_some();
        if root_only && !is_root {
            return Err(format!(
                "{id} is part of a linkset: phantom, physics, temp, sale and next_perms go on its root"
            ));
        }
        let texture = c.faces.texture.map(|t| self.borailis_texture(t)).transpose()?;

        // where it goes, in its region's own frame (a worn one: relative to
        // its attachment point), as `set_transform` reads it
        let child = !is_root;
        if (c.local_pos.is_some() || c.local_rot.is_some()) && !child && !worn {
            return Err(format!("{id} is a root: use pos and rot"));
        }
        if worn && (c.pos.is_some() || c.rot.is_some()) {
            return Err(format!("{id} is worn: use local_pos and local_rot (from its attachment point)"));
        }
        let pos = match (c.pos, c.local_pos) {
            (Some(p), _) => Some(Vec3::from(p) - offset),
            (None, Some(p)) if child => Some(root_pos + root_rot * Vec3::from(p)),
            (None, p) => p.map(Vec3::from),
        };
        let rot = match (c.rot, c.local_rot) {
            (Some(r), _) => Some(quat(r)),
            (None, Some(r)) if child => Some((root_rot * quat(r)).normalize()),
            (None, r) => r.map(quat),
        };

        if edits {
            let status = std::mem::take(&mut self.build.status);
            let refused = self.borailis_editing(key, true, c.faces.face, |tool, world, settings| {
                if shaped {
                    let mut v = volume;
                    reshape(&mut v, &c.shape);
                    tool.set_shape(world, idx, v);
                }
                if let Some(size) = c.scale {
                    tool.set_transform(world, settings, None, Some(Vec3::from(size)), None, true);
                }
                let faces = FaceChange {
                    face: None,
                    ..c.faces.clone()
                };
                if faces != FaceChange::default() {
                    tool.edit_faces(world, |tf, _, _| reface(tf, &faces, texture));
                }
                if let Some(name) = &c.name {
                    tool.set_name(world, name, false);
                }
                if let Some(desc) = &c.desc {
                    tool.set_name(world, desc, true);
                }
                let refused = std::mem::take(&mut tool.status);
                if let Some(action) = c.click_action {
                    tool.set_click_action(world, action);
                }
                if let Some((kind, price)) = c.sale {
                    tool.set_sale(world, kind, price);
                }
                if let Some(p) = c.next_perms {
                    // what is given first, so no item is ever left with
                    // neither copy nor transfer
                    let rights = [(p.modify, perm::MODIFY), (p.copy, perm::COPY), (p.transfer, perm::TRANSFER)];
                    for on in [true, false] {
                        for (_, mask) in rights.iter().filter(|(given, _)| *given == on) {
                            tool.set_perm(world, perm_field::NEXT_OWNER, on, *mask);
                        }
                    }
                }
                if c.physics.is_some() || c.temp.is_some() || c.phantom.is_some() {
                    tool.set_flags(world, c.physics, c.temp, c.phantom);
                }
                refused
            })?;
            self.build.status = status;
            if !refused.is_empty() {
                return Err(refused);
            }
        }
        if moves {
            // a root takes its linkset along
            self.borailis_editing(key, child, None, |tool, world, settings| {
                tool.set_transform(world, settings, pos, None, rot, true);
            })?;
        }
        Ok(())
    }

    /// Where something new goes: `pos`, or 2 m ahead.
    fn borailis_rez_point(&self, change: &Change) -> Result<Vec3, String> {
        let point = match change.pos {
            Some(p) => Vec3::from(p),
            None => self.world.agent.position + Quat::from_rotation_z(self.world.agent.yaw) * Vec3::X * AHEAD,
        };
        if !(0.0..=4096.0).contains(&point.z) {
            return Err("pos must be between 0 and 4096 m up".into());
        }
        if self
            .settings
            .build
            .select_limit()
            .is_some_and(|max| point.distance(self.world.agent.position) > max)
        {
            return Err("that's too far away to build".into());
        }
        if !self.world.rlva_can_rez(None) || !self.world.rlva_can_place_at(point) {
            return Err("rezzing there is restricted (RLVa)".into());
        }
        Ok(point)
    }

    /// The created-selected roots in view: what a new one is told apart from.
    fn borailis_created(&self) -> impl Iterator<Item = &crate::world::objects::Object> {
        self.world
            .objects
            .iter()
            .map(|(_, o)| o)
            .filter(|o| !o.is_avatar() && o.parent_id == 0 && o.update_flags & FLAGS_CREATE_SELECTED != 0)
    }

    fn borailis_await_new(&mut self, ticket: &Ticket, change: Box<Change>) {
        let known = self.borailis_created().map(|o| o.full_id).collect();
        let new = NewObject { known, change };
        self.agent_bridge.waits.push(ticket.clone(), NEW_OBJECT_SECS, Wait::NewObject(new));
    }

    fn borailis_create(&mut self, ticket: &Ticket, shape: Shape, mut change: Box<Change>) -> Option<Llsd> {
        let point = match self.borailis_rez_point(&change) {
            Ok(p) => p,
            Err(e) => return Some(error(e)),
        };
        let Some((handle, offset)) = BuildTool::region_at(&self.world, point) else {
            return Some(error("that place is in no region in view"));
        };
        let scale = Vec3::from(change.scale.take().unwrap_or([0.5; 3]));
        change.pos = Some(point.to_array());
        self.borailis_await_new(ticket, change);
        let settings = &self.settings.build;
        self.build.send(BuildCmd::Add(Box::new(NewPrim {
            handle,
            group_id: self.world.group_for_rez(settings.rez_under_land_group),
            pcode: LL_PCODE_VOLUME,
            material: settings.new_prim_material,
            add_flags: FLAGS_CREATE_SELECTED,
            shape: base_shape(shape).to_raw(),
            ray_start: point - offset,
            ray_end: point - offset,
            ray_target: Uuid::nil(),
            ray_end_is_intersection: false,
            bypass_raycast: true,
            scale: self.world.prim_limits().clamp3(scale),
            rotation: Quat::IDENTITY,
            state: 0,
        })));
        self.flush_build();
        None
    }

    fn borailis_duplicate(&mut self, ticket: &Ticket, id: Uuid, offset: [f32; 3], change: Box<Change>) -> Option<Llsd> {
        let (idx, _) = match world_root(&self.world, &id) {
            Ok(found) => found,
            Err(e) => return Some(error(e)),
        };
        if !crate::build::copyable_object(&self.world, idx) {
            return Some(error("that object can't be copied"));
        }
        if !self.world.rlva_can_rez(None) || !self.world.rlva_can_edit(idx) {
            return Some(error("rezzing is restricted (RLVa)"));
        }
        let key = self.borailis_object_key(&id)?;
        self.borailis_await_new(ticket, change);
        self.build.send(BuildCmd::Duplicate {
            handle: key.region,
            local_ids: vec![key.local_id],
            offset: Vec3::from(offset),
            flags: FLAGS_CREATE_SELECTED,
            group_id: self.world.group_for_rez(self.settings.build.rez_under_land_group),
        });
        self.flush_build();
        None
    }

    fn borailis_rez(&mut self, ticket: &Ticket, item: Uuid, mut change: Box<Change>) -> Option<Llsd> {
        let point = match self.borailis_rez_point(&change) {
            Ok(p) => p,
            Err(e) => return Some(error(e)),
        };
        let eye = self.world.agent.position;
        let under_land = self.settings.build.rez_under_land_group;
        let mut drop = match inventory_drag::prepare(&self.world, item, eye, (point, None), false, true, under_land) {
            Ok(drop) => drop,
            Err(reason) => return Some(error(format!("that item can't be rezzed ({reason})"))),
        };
        // it comes created-selected, which tells it apart; the edit tool
        // stays out of it
        drop.selected = false;
        change.pos = Some(point.to_array());
        self.borailis_await_new(ticket, change);
        self.apply_inventory_drop(drop);
        None
    }

    pub(super) fn borailis_new_object_step(&mut self, new: &NewObject) -> Step {
        let found = self
            .borailis_created()
            .find(|o| {
                o.update_flags & flags::OBJECT_YOU_OWNER != 0
                    && !new.known.contains(&o.full_id)
                    && !self.agent_bridge.made.contains(&o.full_id)
            })
            .map(|o| (o.full_id, o.key));
        let Some((id, key)) = found else {
            return Step::Waiting;
        };
        self.agent_bridge.made.insert(id);
        let changed = if *new.change == Change::default() {
            Ok(())
        } else {
            self.borailis_modify(&id, &new.change)
        };
        self.build.send(BuildCmd::Deselect {
            handle: key.region,
            local_ids: vec![key.local_id],
        });
        self.flush_build();
        let modify_error = changed.err();
        let mut m = Llsd::new_map();
        m.insert("id", id);
        m.insert("local_id", key.local_id as i32);
        if let Some(e) = &modify_error {
            m.insert("modify_error", e.clone());
        }
        let pos = self.borailis_prim_view(&id).map_or([0.0; 3], |v| v.pos);
        self.borailis_emit(Event::ObjectCreated {
            id,
            local_id: key.local_id,
            pos,
            modify_error,
        });
        Step::Done(m)
    }

    fn borailis_link(&mut self, ticket: &Ticket, ids: Vec<Uuid>) -> Option<Llsd> {
        let mut idxs = Vec::new();
        for id in &ids {
            match world_root(&self.world, id) {
                Ok((idx, _)) => idxs.push(idx),
                Err(e) => return Some(error(e)),
            }
        }
        // the region links what is selected: the first one is the root
        let taken = self.build.select_many(&mut self.world, &self.settings.build, &idxs);
        self.flush_build();
        if !taken || self.build.selection.len() != ids.len() {
            self.borailis_let_go();
            return Some(error("the edit tool can't select all of them"));
        }
        let link = Link {
            ids,
            asked: Instant::now(),
            sent: false,
        };
        self.agent_bridge.waits.push(ticket.clone(), LINK_SECS, Wait::Link(link));
        None
    }

    fn borailis_let_go(&mut self) {
        self.build.deselect_all(&self.world);
        self.flush_build();
    }

    pub(super) fn borailis_link_step(&mut self, link: &mut Link) -> Step {
        if !link.sent {
            let first = self.borailis_object_key(&link.ids[0]);
            if self.build.selection.len() != link.ids.len() || self.build.selection.first().copied() != first {
                return Step::Done(error("the selection changed before the link; try again"));
            }
            // the properties each must tell first; past their time, `link`
            // says itself what is wrong
            if !self.build.can_link(&self.world) && link.asked.elapsed() < LINK_PROPERTIES {
                return Step::Waiting;
            }
            self.build.ui.link_error = None;
            self.build.link(&mut self.world);
            if let Some(reason) = self.build.ui.link_error.take() {
                self.borailis_let_go();
                return Step::Done(error(reason));
            }
            self.flush_build();
            link.sent = true;
            return Step::Waiting;
        }
        let world = &self.world;
        let Some(root) = world.objects.index_of_uuid(&link.ids[0]) else {
            return Step::Waiting;
        };
        let linked = link.ids[1..]
            .iter()
            .all(|id| world.objects.index_of_uuid(id).is_some_and(|i| root_of(world, i) == root));
        if !linked {
            return Step::Waiting;
        }
        self.borailis_let_go();
        let mut m = count_reply(link.ids.len());
        m.insert("id", link.ids[0]);
        Step::Done(m)
    }

    pub(super) fn borailis_link_late(&mut self, link: Link) -> Llsd {
        self.borailis_let_go();
        error(if link.sent {
            "the region didn't confirm the link in time (too far apart?)"
        } else {
            "the objects didn't tell their properties in time"
        })
    }

    fn borailis_unlink(&mut self, id: &Uuid) -> Result<(), String> {
        let missing = || format!("no such object in view: {id}");
        let idx = self.world.objects.index_of_uuid(id).ok_or_else(missing)?;
        let key = self.borailis_object_key(id).ok_or_else(missing)?;
        let root = root_of(&self.world, idx);
        if wearer(&self.world, idx).is_some() {
            return Err(format!("{id} is worn"));
        }
        if crate::build::family(&self.world, root).len() < 2 {
            return Err(format!("{id} isn't linked to anything"));
        }
        if !self.build.can_modify(&self.world, idx) || !self.world.rlva_can_unlink(root) {
            return Err(format!("{id} may not be unlinked"));
        }
        // a root undoes its whole linkset, a child leaves it
        self.borailis_editing(key, root != idx, None, |tool, world, _| tool.unlink(world))
    }

    fn borailis_delete(&mut self, id: &Uuid) -> Result<(), String> {
        let (_, f) = world_root(&self.world, id)?;
        free_to_remove(id, f)?;
        let key = self.borailis_object_key(id).ok_or("no such object in view")?;
        self.borailis_editing(key, false, None, |tool, world, _| {
            let allowed = tool.can_delete(world);
            if allowed {
                tool.delete(world);
            }
            allowed
        })?
        .then_some(())
        .ok_or_else(|| format!("{id} may not be deleted"))
    }

    fn borailis_return(&mut self, id: &Uuid) -> Result<(), String> {
        let (idx, _) = world_root(&self.world, id)?;
        if !self.world.rlva_can_delete_or_return(idx) {
            return Err(format!("{id} may not be returned (RLVa)"));
        }
        self.borailis_derez(id, derez::RETURN_TO_OWNER, Uuid::nil())
    }

    fn borailis_derez(&mut self, id: &Uuid, destination: u8, destination_id: Uuid) -> Result<(), String> {
        let key = self.borailis_object_key(id).ok_or("no such object in view")?;
        self.build.send(BuildCmd::DeRez {
            handle: key.region,
            local_ids: vec![key.local_id],
            destination,
            destination_id,
            group_id: self.world.groups.active,
        });
        self.flush_build();
        Ok(())
    }

    fn borailis_take(&mut self, ids: &[Uuid], copy: bool, folder: Option<Uuid>) -> Llsd {
        let inv = &self.world.inventory;
        if let Some(f) = folder
            && !rules::destination(inv, f)
        {
            return error("folder_id isn't a folder of mine that takes items");
        }
        let Some(objects) = rules::system(inv, 6) else {
            return error("the inventory isn't loaded yet");
        };
        self.borailis_each(ids, |app, id| {
            let world = &app.world;
            let (idx, f) = world_root(world, id)?;
            let seat = world
                .objects
                .index_of_uuid(&world.agent_id)
                .is_some_and(|me| root_of(world, me) == idx || world.objects.get(me).and_then(|o| world.objects.parent_of(o)) == Some(idx));
            let facts = ObjectFacts::from_flags(f, 0, f, &[], seat, false);
            if copy {
                if !facts.take_copy || !world.rlva_can_take_copy(idx) {
                    return Err(format!("{id} may not be copied"));
                }
            } else {
                free_to_remove(id, f)?;
                if !facts.take || !world.rlva_can_delete_or_return(idx) {
                    return Err(format!("{id} may not be taken"));
                }
            }
            // back where it was rezzed from, as the edit window's Take
            let home = app
                .build
                .props
                .get(id)
                .map(|p| p.folder_id)
                .filter(|h| !copy && rules::destination(&world.inventory, *h));
            let to = folder.or(home).unwrap_or(objects);
            let how = if copy {
                derez::ACQUIRE_TO_AGENT_INVENTORY
            } else {
                derez::TAKE_INTO_AGENT_INVENTORY
            };
            app.borailis_derez(id, how, to)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shapes_are_those_of_the_build_window() {
        let shapes = crate::build::shapes::shapes();
        // cube, pyramid, cylinder, cone, sphere, torus, tube
        for (shape, at) in [
            (Shape::Box, 0),
            (Shape::Pyramid, 2),
            (Shape::Cylinder, 4),
            (Shape::Cone, 6),
            (Shape::Sphere, 8),
            (Shape::Torus, 10),
            (Shape::Tube, 11),
            (Shape::Ring, 12),
        ] {
            assert_eq!(base_shape(shape).to_raw(), shapes[at].raw(), "{shape:?}");
        }
    }

    #[test]
    fn a_taper_narrows_a_straight_prim_and_bends_a_round_one() {
        let taper = ShapeChange {
            taper: Some([0.5, 0.0]),
            ..Default::default()
        };
        let mut b = base_shape(Shape::Box);
        reshape(&mut b, &taper);
        assert_eq!((b.path.scale, b.path.taper), ([0.5, 1.0], [0.0, 0.0]));
        let mut t = base_shape(Shape::Torus);
        reshape(&mut t, &taper);
        assert_eq!((t.path.scale, t.path.taper), ([1.0, 0.25], [0.5, 0.0]));
    }

    #[test]
    fn a_face_change_leaves_the_rest_of_the_face() {
        let mut tf = aurora_prim::te::TextureFace {
            bump_shiny_fullbright: 0b0000_0011,
            ..Default::default()
        };
        let before = tf.texture;
        let c = FaceChange {
            alpha: Some(0.5),
            shiny: Some(2),
            fullbright: Some(true),
            ..Default::default()
        };
        reface(&mut tf, &c, None);
        assert_eq!(tf.bump_shiny_fullbright, 0b1010_0011);
        assert_eq!((tf.color, tf.texture), ([1.0, 1.0, 1.0, 0.5], before));
    }

    #[test]
    fn only_my_unlocked_objects_are_taken_or_deleted() {
        let id = Uuid::new_v4();
        let mine = flags::OBJECT_YOU_OWNER | flags::OBJECT_MOVE;
        assert!(free_to_remove(&id, mine).is_ok());
        assert!(free_to_remove(&id, flags::OBJECT_YOU_OWNER).is_err());
        assert!(free_to_remove(&id, flags::OBJECT_MOVE).is_err());
    }
}
