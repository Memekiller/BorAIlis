// Original copyright notices of the code this file ports or follows, from
// Firestorm's sources (indra/):
//   [Firestorm] newview/llinventorylistener.cpp
//     Copyright (C) 2024, Linden Research, Inc.
//     originally LGPL 2.1 only
//   [Firestorm] newview/llappearancelistener.cpp
//     Copyright (C) 2024, Linden Research, Inc.
//     originally LGPL 2.1 only
//   [Firestorm] newview/llgesturelistener.cpp
//     Copyright (C) 2011, Linden Research, Inc.
//     originally LGPL 2.1 only
//   [Firestorm] newview/llagentlistener.cpp
//     Copyright (C) 2010, Linden Research, Inc.
//     originally LGPL 2.1 only
//   [Firestorm] llinventory/llinventorytype.cpp
//     Copyright (C) 2010, Linden Research, Inc.
//     originally LGPL 2.1 only
// Firestorm's changes to these sources: Copyright (C) The Phoenix Firestorm
// Project, Inc. Translated to Rust and modified by the BorAIlis contributors
// (a modified version of Aurora Viewer) from December 2026 on (dates in the
// Git history). LGPL 2.1 code is distributed here under GPL-3.0-or-later.
// See NOTICE.md.

//! The agent's inventory, outfits, attachments, gestures and animations.
//! Every change goes through the inventory's and Appearance's own actions,
//! so the creators' permissions, RLVa and the locks apply as to a click.

use super::super::App;
use super::waits::{Step, Wait};
use crate::ui::inventory::InvAction;
use crate::world::appearance::{self, Action, WearMode};
use crate::world::inventory::actions as rules;
use crate::world::inventory::asset_ids::AssetIds;
use crate::world::inventory::{FetchState, Inventory, preview};
use crate::world::outfit_folders;
use aurora_net::inventory::notecard::Notecard;
use aurora_net::inventory::{InvFolder, InvItem};
use aurora_net::{NetCommand, NetEvent};
use borailis_bridge::Llsd;
use borailis_bridge::events::vec3;
use borailis_bridge::ops::items::{ASSET_TYPES, Collect, FOLDER_TYPES, ItemOp, Links, Point, wearable_name};
use borailis_bridge::request::{Ticket, error};
use std::collections::HashSet;
use uuid::Uuid;

/// LLInventoryType::lookup's names (llinventorytype.cpp), by number.
const INVENTORY_TYPES: &[(&str, i32)] = &[
    ("texture", 0),
    ("sound", 1),
    ("callcard", 2),
    ("landmark", 3),
    ("object", 6),
    ("notecard", 7),
    ("category", 8),
    ("root", 9),
    ("script", 10),
    ("snapshot", 15),
    ("attach", 17),
    ("wearable", 18),
    ("animation", 19),
    ("gesture", 20),
    ("mesh", 22),
    ("settings", 25),
    ("material", 26),
];
/// The folder reads of a listing get this long.
const LISTING_SECS: f32 = 20.0;
/// How much of a notecard goes into one answer.
const NOTECARD_CHARS: usize = 64 * 1024;
/// "Attach To" with no point: the item's last one.
const LAST_POINT: u8 = 0;

fn type_name(names: &'static [(&'static str, i32)], kind: i32) -> &'static str {
    names.iter().find(|(_, n)| *n == kind).map_or("-1", |(name, _)| name)
}

/// What a listing op waits for: folders read from the grid.
pub(super) enum Listing {
    Children(Uuid),
    Collect(Collect),
    Outfit(Uuid),
}

fn is_link(it: &InvItem) -> bool {
    matches!(it.asset_type, 24 | 25)
}

/// LLInventoryListener's item (add_item): an asset id only as the viewer
/// itself would show it.
fn item_llsd(inv: &Inventory, ids: &AssetIds, it: &InvItem) -> Llsd {
    let mut m = Llsd::new_map();
    m.insert("id", it.id);
    m.insert("name", it.name.clone());
    m.insert("parent_id", it.parent);
    m.insert("desc", it.desc.clone());
    m.insert("inv_type", type_name(INVENTORY_TYPES, it.inv_type));
    m.insert("asset_type", type_name(ASSET_TYPES, it.asset_type));
    m.insert("creation_date", it.created_at as i32);
    m.insert("is_link", is_link(it));
    let linked = if is_link(it) { it.asset_id } else { it.id };
    m.insert("linked_id", linked);
    let asset = inv.items.get(&linked).map(|o| o.asset_id);
    m.insert("asset_id", asset.filter(|a| ids.shown(a)).unwrap_or_default());
    m
}

fn folder_llsd(f: &InvFolder) -> Llsd {
    let mut m = Llsd::new_map();
    m.insert("id", f.id);
    m.insert("name", f.name.clone());
    m.insert("parent_id", f.parent);
    m.insert("type", type_name(FOLDER_TYPES, f.type_default));
    m
}

/// `{items, categories}`, by id.
fn entries(inv: &Inventory, ids: &AssetIds, items: &[Uuid], folders: &[Uuid]) -> Llsd {
    let mut out_items = Llsd::new_map();
    for it in items.iter().filter_map(|id| inv.items.get(id)) {
        out_items.insert(it.id.to_string(), item_llsd(inv, ids, it));
    }
    let mut out_folders = Llsd::new_map();
    for f in folders.iter().filter_map(|id| inv.folders.get(id)) {
        out_folders.insert(f.info.id.to_string(), folder_llsd(&f.info));
    }
    let mut m = Llsd::new_map();
    m.insert("items", out_items);
    m.insert("categories", out_folders);
    m
}

/// LLFilteredCollector: what a collectDescendantsIf keeps, in the folders'
/// order, the Trash left out.
fn collect(inv: &Inventory, c: &Collect) -> (Vec<Uuid>, Vec<Uuid>) {
    let trash = rules::system(inv, 14);
    let (mut items, mut folders) = (Vec::new(), Vec::new());
    let mut stack = vec![c.folder];
    let mut seen = HashSet::new();
    while let Some(id) = stack.pop() {
        if Some(id) == trash || !seen.insert(id) {
            continue;
        }
        let Some(f) = inv.folders.get(&id) else {
            continue;
        };
        if id != c.folder
            && c.desc.is_empty()
            && c.links != Links::Only
            && (c.kind.is_empty() || c.kind == "category")
            && f.info.name.contains(&c.name)
        {
            folders.push(id);
        }
        for it in f.items.iter().filter_map(|i| inv.items.get(i)) {
            let link = match c.links {
                Links::Include => true,
                Links::Exclude => !is_link(it),
                Links::Only => is_link(it),
            };
            let kind = c.kind.is_empty() || type_name(ASSET_TYPES, it.asset_type) == c.kind;
            if link && kind && it.name.contains(&c.name) && it.desc.contains(&c.desc) {
                items.push(it.id);
            }
        }
        if items.len() + folders.len() >= c.limit {
            break;
        }
        stack.extend(f.children.iter().rev());
    }
    folders.truncate(c.limit);
    items.truncate(c.limit - folders.len());
    (items, folders)
}

fn names(list: &[(&str, i32)]) -> Llsd {
    let mut m = Llsd::new_map();
    m.insert("names", Llsd::Array(list.iter().map(|(n, _)| Llsd::from(*n)).collect()));
    m
}

/// A notecard as `readNotecard` gives it.
fn notecard_llsd(item: &InvItem, card: &Notecard) -> Llsd {
    let mut m = Llsd::new_map();
    m.insert("item_id", item.id);
    m.insert("name", item.name.clone());
    let text: String = card.text.chars().take(NOTECARD_CHARS).collect();
    if text.len() < card.text.len() {
        m.insert("truncated", true);
    }
    m.insert("text", text);
    let embedded = card
        .text
        .chars()
        .filter_map(|c| card.attachment(c))
        .map(|e| {
            let mut i = Llsd::new_map();
            i.insert("name", e.item.name.clone());
            i.insert("type", type_name(ASSET_TYPES, e.item.asset_type));
            i
        })
        .collect();
    m.insert("items", Llsd::Array(embedded));
    m
}

impl App {
    /// An inventory op; `None`: it answers later, by its ticket.
    pub(super) fn borailis_item_op(&mut self, ticket: &Ticket, op: ItemOp) -> Option<Llsd> {
        Some(match op {
            ItemOp::Info(ids) => {
                let inv = &self.world.inventory;
                let (items, folders): (Vec<Uuid>, Vec<Uuid>) = ids.iter().partition(|id| inv.items.contains_key(*id));
                entries(inv, &AssetIds::of(&self.world), &items, &folders)
            }
            ItemOp::FolderTypes => names(FOLDER_TYPES),
            ItemOp::AssetTypes => names(ASSET_TYPES),
            ItemOp::BasicFolder(name) => {
                let kind = FOLDER_TYPES.iter().find(|(n, _)| *n == name).map(|(_, k)| *k);
                let id = match kind {
                    Some(8) => Some(self.world.inventory.root),
                    Some(kind) => rules::system(&self.world.inventory, kind),
                    None => return Some(error("ft_name isn't a folder type's name (getFolderTypeNames)")),
                };
                let Some(id) = id else {
                    return Some(error("the inventory has no such folder"));
                };
                let mut m = Llsd::new_map();
                m.insert("id", id);
                m
            }
            ItemOp::Children(id) => return self.borailis_listing(ticket, id, Listing::Children(id)),
            ItemOp::Collect(c) => return self.borailis_listing(ticket, c.folder, Listing::Collect(c)),
            ItemOp::OutfitItems(id) => return self.borailis_listing(ticket, id, Listing::Outfit(id)),
            ItemOp::Give { to, id } => self.borailis_give(to, id),
            ItemOp::ReadNotecard { item, timeout } => return self.borailis_read_notecard(ticket, item, timeout),
            ItemOp::Attach { item, point, replace } => self.borailis_attach(item, point, replace),
            ItemOp::Detach(id) => self.borailis_detach(id),
            ItemOp::AttachPoints => self.borailis_attach_points(),
            ItemOp::WearOutfit { folder, append } => self.borailis_wear_outfit(folder, append),
            ItemOp::WearItems { items, replace } => {
                if let Some(missing) = items.iter().find(|id| !self.world.inventory.items.contains_key(id)) {
                    return Some(error(format!("no item {missing} in the inventory")));
                }
                self.borailis_wear(InvAction::WearSelection {
                    items,
                    replace,
                    point: LAST_POINT,
                })
            }
            ItemOp::TakeOff(items) => self.borailis_take_off(&items),
            ItemOp::Outfits => {
                let inv = &self.world.inventory;
                let mut list = Llsd::new_map();
                for f in outfit_folders::folders(inv).iter().filter_map(|id| inv.folders.get(id)) {
                    if outfit_folders::own_outfit(inv, f.info.id) {
                        list.insert(f.info.id.to_string(), f.info.name.clone());
                    }
                }
                let mut m = Llsd::new_map();
                m.insert("outfits", list);
                m
            }
            ItemOp::Gestures => {
                let manager = &self.gesture_state.manager;
                let mut list = Llsd::new_map();
                for id in &manager.active {
                    let mut g = Llsd::new_map();
                    let name = self.world.inventory.items.get(id).map(|it| it.name.clone());
                    g.insert("name", name.unwrap_or_default());
                    let trigger = manager.entries.get(id).map(|e| e.definition.trigger.clone());
                    g.insert("trigger", trigger.unwrap_or_default());
                    g.insert("playing", manager.is_playing(*id));
                    list.insert(id.to_string(), g);
                }
                let mut m = Llsd::new_map();
                m.insert("gestures", list);
                m
            }
            ItemOp::GesturePlaying(id) => {
                let id = rules::original(&self.world.inventory, id).unwrap_or(id);
                let mut m = Llsd::new_map();
                m.insert("playing", self.gesture_state.manager.is_playing(id));
                m
            }
            ItemOp::GestureStart(id) | ItemOp::GestureStop(id) => {
                let inv = &self.world.inventory;
                let gesture = rules::original(inv, id).filter(|id| inv.items.get(id).is_some_and(|it| it.asset_type == 21));
                let Some(id) = gesture else {
                    return Some(error("no such gesture in the inventory"));
                };
                let start = matches!(op, ItemOp::GestureStart(_));
                // Play stops one that plays
                if start != self.gesture_state.manager.is_playing(id) {
                    use crate::ui::gestures::Action;
                    self.gesture_action(if start { Action::Play(id) } else { Action::Stop(id) });
                }
                Llsd::new_map()
            }
            ItemOp::PlayAnimation { item, in_world } => match self.borailis_animation(item) {
                Some(asset) => {
                    self.play_preview_animation(asset, !in_world, true);
                    Llsd::new_map()
                }
                None => error("no animation in the inventory by that id that may be played"),
            },
            ItemOp::StopAnimation(item) => match self.borailis_animation(item) {
                Some(asset) => {
                    self.play_preview_animation(asset, false, false);
                    Llsd::new_map()
                }
                None => error("no animation in the inventory by that id"),
            },
            ItemOp::AnimationInfo(item) => match self.borailis_animation(item) {
                Some(asset) => {
                    self.scene.anims.get(&asset);
                    self.agent_bridge.waits.push(ticket.clone(), LISTING_SECS, Wait::Animation(asset));
                    return None;
                }
                None => error("no animation in the inventory by that id"),
            },
            ItemOp::Rebake => {
                self.rebake();
                Llsd::new_map()
            }
            ItemOp::Wearables => return self.borailis_wearables(ticket),
            ItemOp::CreateWearable(c) => return self.borailis_create_wearable(ticket, c),
            ItemOp::EditWearable(e) => return self.borailis_edit_wearable(ticket, e),
        })
    }

    fn borailis_animation(&self, item: Uuid) -> Option<Uuid> {
        rules::animation_playable(&self.world.inventory, item).map(|it| it.asset_id)
    }

    /// LLAgentListener::getAnimationInfo.
    pub(super) fn borailis_animation_step(&mut self, asset: Uuid) -> Step {
        let Some(a) = self.scene.anims.get(&asset) else {
            if self.scene.anims.asset_settled(&asset) {
                return Step::Done(error("the animation couldn't be read"));
            }
            return Step::Waiting;
        };
        let mut info = Llsd::new_map();
        info.insert("duration", a.anim.duration as f64);
        info.insert("is_loop", a.anim.looping);
        info.insert("num_joints", a.anim.joints.len() as i32);
        info.insert("priority", a.anim.base_priority);
        if AssetIds::of(&self.world).shown(&asset) {
            info.insert("asset_id", asset);
        }
        let mut m = Llsd::new_map();
        m.insert("anim_info", info);
        Step::Done(m)
    }

    fn borailis_listing(&mut self, ticket: &Ticket, folder: Uuid, what: Listing) -> Option<Llsd> {
        if !self.world.inventory.folders.contains_key(&folder) {
            return Some(error("no such folder in the inventory"));
        }
        self.agent_bridge.waits.push(ticket.clone(), LISTING_SECS, Wait::Listing(what));
        None
    }

    pub(super) fn borailis_listing_step(&mut self, what: &Listing) -> Step {
        let inv = &mut self.world.inventory;
        let complete = match what {
            Listing::Collect(c) => rules::request_tree(inv, c.folder),
            Listing::Children(id) | Listing::Outfit(id) => match inv.folders.get(id).map(|f| f.state) {
                Some(FetchState::Unknown) => {
                    inv.request(*id);
                    false
                }
                Some(FetchState::Fetching) => false,
                _ => true,
            },
        };
        if complete {
            Step::Done(self.borailis_listed(what, true))
        } else {
            Step::Waiting
        }
    }

    pub(super) fn borailis_listed(&self, what: &Listing, complete: bool) -> Llsd {
        let inv = &self.world.inventory;
        let ids = AssetIds::of(&self.world);
        let mut m = match what {
            Listing::Children(id) => match inv.folders.get(id) {
                Some(f) => entries(inv, &ids, &f.items, &f.children),
                None => return error("no such folder in the inventory"),
            },
            Listing::Collect(c) => {
                let (items, folders) = collect(inv, c);
                entries(inv, &ids, &items, &folders)
            }
            Listing::Outfit(id) => {
                let worn = crate::ui::appearance::items::worn_items(&self.world);
                let links = appearance::folder_links(inv, *id)
                    .into_iter()
                    .filter(|l| !l.folder)
                    .map(|l| l.target);
                let mut list = Llsd::new_map();
                for it in links
                    .chain(appearance::folder_originals(inv, *id))
                    .filter_map(|i| inv.items.get(&i))
                {
                    let mut e = Llsd::new_map();
                    e.insert("name", it.name.clone());
                    let layer = matches!(it.asset_type, 5 | 13);
                    e.insert(
                        "wearable_type",
                        if layer { wearable_name((it.flags & 0xff) as u8) } else { "invalid" },
                    );
                    e.insert("is_worn", worn.contains(&it.id));
                    list.insert(it.id.to_string(), e);
                }
                let mut m = Llsd::new_map();
                m.insert("items", list);
                m
            }
        };
        if !complete {
            m.insert("incomplete", true);
        }
        m
    }

    /// The Share path (InvAction::Share), one item or folder to one resident.
    fn borailis_give(&mut self, to: Uuid, id: Uuid) -> Llsd {
        if to == self.world.agent_id || to.is_nil() {
            return error("give to another resident");
        }
        let inv = &self.world.inventory;
        if !inv.items.contains_key(&id) && !inv.folders.contains_key(&id) {
            return error("no such item or folder in the inventory");
        }
        if !self.world.rlva.allows("share", &to.to_string()) {
            return error("the restrictions in force refuse sharing with that resident");
        }
        let worn = crate::ui::appearance::items::worn_labels(&self.world).into_keys().collect();
        let bucket = match rules::offer_for_residents(&self.world.inventory, id, &worn, 1) {
            Ok(bucket) => bucket,
            Err(reason) => return error(reason),
        };
        let context = self.world.inventory_offer_context(to);
        let session = self.world.login.as_ref().map(|l| l.session_id);
        match self.world.inventory.begin_offer(session, to, id, bucket, context) {
            Ok(command) => {
                self.send(command);
                Llsd::new_map()
            }
            Err(reason) => error(reason.text()),
        }
    }

    fn borailis_read_notecard(&mut self, ticket: &Ticket, item: Uuid, timeout: f32) -> Option<Llsd> {
        if !preview::can_read(&self.world.inventory, item, 0) {
            return Some(error("no notecard by that id in the inventory that may be read"));
        }
        let original = rules::original(&self.world.inventory, item)?;
        let info = self.world.inventory.items.get(&original)?.clone();
        self.send(NetCommand::PreviewInventoryItem(info));
        self.agent_bridge
            .waits
            .push(ticket.clone(), timeout, Wait::Notecard { item: original });
        None
    }

    pub(super) fn borailis_notecard_step(&self, wanted: Uuid, landed: &[NetEvent]) -> Step {
        for ev in landed {
            let NetEvent::InventoryPreview { item, result, .. } = ev else {
                continue;
            };
            if *item != wanted {
                continue;
            }
            // asked again: a restriction may have come meanwhile
            if !preview::can_read(&self.world.inventory, wanted, 0) {
                return Step::Done(error("the notecard may not be read"));
            }
            let Some(info) = self.world.inventory.items.get(&wanted) else {
                return Step::Done(error("the notecard is gone"));
            };
            return Step::Done(match result.as_ref().map_err(Clone::clone).and_then(|d| Notecard::decode(d)) {
                Ok(card) => notecard_llsd(info, &card),
                Err(reason) => error(reason),
            });
        }
        Step::Waiting
    }

    /// Run a wear or a take-off as Appearance does, and tell what it said.
    pub(super) fn borailis_wear(&mut self, action: InvAction) -> Llsd {
        if self.appearance_ui.pending.is_some() {
            return error("another outfit change is under way; try again in a moment");
        }
        self.inventory_ui.message.clear();
        self.appearance_ui.message.clear();
        self.appearance_ui.rlva_refused = false;
        self.apply_inventory_action(action);
        if self.appearance_ui.rlva_refused {
            return error("the restrictions in force refuse that change");
        }
        for message in [&self.appearance_ui.message, &self.inventory_ui.message] {
            if self.appearance_ui.pending.is_none() && !message.is_empty() {
                return error(message.clone());
            }
        }
        Llsd::new_map()
    }

    fn borailis_attach(&mut self, item: Uuid, point: Option<Point>, replace: bool) -> Llsd {
        let inv = &self.world.inventory;
        let object = rules::original(inv, item).filter(|id| inv.items.get(id).is_some_and(|it| it.asset_type == 6));
        let Some(item) = object else {
            return error("no object by that id in the inventory");
        };
        let lib = &self.world.avatar_lib;
        let point = match point {
            None => LAST_POINT,
            Some(Point::Number(n)) if n == LAST_POINT || lib.attach_names.contains_key(&n) => n,
            Some(Point::Name(name)) => {
                let named = lib
                    .attach_names
                    .iter()
                    .find(|(_, n)| n.eq_ignore_ascii_case(&name))
                    .map(|(p, _)| *p);
                match named {
                    Some(p) => p,
                    None => return error("no attachment point by that name (see attachPoints)"),
                }
            }
            Some(Point::Number(_)) => return error("no attachment point by that number (see attachPoints)"),
        };
        self.borailis_wear(InvAction::WearSelection {
            items: vec![item],
            replace,
            point,
        })
    }

    fn borailis_detach(&mut self, id: Uuid) -> Llsd {
        if self.world.inventory.items.contains_key(&id) {
            return self.borailis_take_off(&[id]);
        }
        let Some(item) = self.world.rlva_attachment_item(id) else {
            return error("no such item, and no such object worn");
        };
        let mine = self.world.worn_attachment(&item).is_some() || self.world.temp_attachments().iter().any(|t| t.id == id);
        if !mine {
            return error("that object isn't worn by this avatar");
        }
        if self.world.inventory.items.contains_key(&item) {
            return self.borailis_take_off(&[item]);
        }
        // worn from no inventory item (llAttachToAvatarTemp)
        match self.borailis_object_key(&id) {
            Some(key) => {
                self.send(NetCommand::DetachObject {
                    handle: key.region,
                    local_id: key.local_id,
                });
                Llsd::new_map()
            }
            None => error("no such object in view"),
        }
    }

    fn borailis_take_off(&mut self, items: &[Uuid]) -> Llsd {
        let inv = &self.world.inventory;
        let worn = crate::ui::appearance::items::worn_items(&self.world);
        let items: Vec<Uuid> = items
            .iter()
            .filter_map(|id| rules::original(inv, *id))
            .filter(|id| worn.contains(id))
            .collect();
        if items.is_empty() {
            return error("none of those is worn");
        }
        self.borailis_wear(InvAction::Appearance(Action::RemoveItems(items)))
    }

    fn borailis_wear_outfit(&mut self, folder: Result<Uuid, String>, append: bool) -> Llsd {
        let inv = &self.world.inventory;
        let folder = match folder {
            Ok(id) if inv.folders.contains_key(&id) => id,
            Ok(_) => return error("no such folder in the inventory"),
            Err(name) => {
                let root = outfit_folders::my_outfits(inv).unwrap_or(inv.root);
                let found = appearance::descendant_named(inv, root, &name)
                    .or_else(|| appearance::descendant_named(inv, inv.root, &name))
                    .filter(|id| !rules::in_type(inv, *id, 14));
                match found {
                    Some(id) => id,
                    None => return error("no folder by that name"),
                }
            }
        };
        self.borailis_wear(InvAction::Appearance(Action::WearContents {
            folder,
            mode: if append { WearMode::Append } else { WearMode::ReplaceOutfit },
        }))
    }

    /// The avatar's worn roots: (their index in the objects).
    fn borailis_worn(&self) -> Vec<&crate::world::objects::Object> {
        let objects = &self.world.objects;
        let me = objects.index_of_uuid(&self.world.agent_id).and_then(|i| objects.get(i));
        me.into_iter()
            .flat_map(|me| objects.children_of(&me.key))
            .filter_map(|i| objects.get(*i))
            .filter(|o| o.attachment_point() != 0)
            .collect()
    }

    fn borailis_attach_points(&self) -> Llsd {
        let lib = &self.world.avatar_lib;
        let worn = self.borailis_worn();
        let mut points: Vec<u8> = lib.attach_names.keys().copied().collect();
        points.sort_unstable();
        let list = points
            .into_iter()
            .map(|p| {
                let mut m = Llsd::new_map();
                m.insert("id", p as i32);
                m.insert("name", lib.attach_names.get(&p).cloned().unwrap_or_default());
                m.insert("hud", lib.attach_points.get(&p).is_some_and(|a| a.hud));
                let on = worn.iter().filter(|o| o.attachment_point() == p);
                m.insert("objects", Llsd::Array(on.map(|o| Llsd::Uuid(o.full_id)).collect()));
                m
            })
            .collect();
        let mut m = Llsd::new_map();
        m.insert("points", Llsd::Array(list));
        m
    }

    /// LLAgentListener::getAttachedObjectsList.
    pub(super) fn borailis_attached_objects(&self) -> Llsd {
        let list = self
            .borailis_worn()
            .into_iter()
            .map(|o| {
                let item = o.attachment_item_id().unwrap_or_default();
                let known = self.world.inventory.items.get(&item);
                let point = o.attachment_point();
                let (p, r) = (o.position, o.rotation);
                let mut m = Llsd::new_map();
                m.insert("object_id", o.full_id);
                m.insert("inventory_item_id", item);
                m.insert("name", known.map(|it| it.name.clone()).unwrap_or_default());
                let name = self.world.avatar_lib.attach_names.get(&point).cloned();
                m.insert("attachment_point", name.unwrap_or_default());
                m.insert("attachment_point_index", point as i32);
                m.insert("position", vec3([p.x, p.y, p.z]));
                m.insert("rotation", Llsd::Array([r.x, r.y, r.z, r.w].map(|c| Llsd::Real(c as f64)).to_vec()));
                m.insert("is_temporary", known.is_none());
                m
            })
            .collect();
        let mut m = Llsd::new_map();
        m.insert("attachments", Llsd::Array(list));
        m
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seeded() -> Inventory {
        let library = std::sync::Arc::new(crate::scene::avatar::AvatarLibrary::load());
        let mut world = crate::world::World::new(library);
        for ev in crate::demo::events() {
            world.apply(ev);
        }
        crate::world::inventory::demo::seed(&mut world.inventory, world.agent_id);
        world.inventory
    }

    fn everything(inv: &Inventory) -> Collect {
        Collect {
            folder: inv.root,
            name: String::new(),
            desc: String::new(),
            kind: String::new(),
            links: Links::Include,
            limit: 100_000,
        }
    }

    #[test]
    fn a_collection_filters_by_type_links_and_limit() {
        let inv = seeded();
        let all = everything(&inv);
        let (items, folders) = collect(&inv, &all);
        assert!(!items.is_empty() && !folders.is_empty());
        let (cards, none) = collect(
            &inv,
            &Collect {
                kind: "notecard".into(),
                ..all.clone()
            },
        );
        assert!(none.is_empty() && cards.iter().all(|id| inv.items[id].asset_type == 7));
        let (links, none) = collect(
            &inv,
            &Collect {
                links: Links::Only,
                ..all.clone()
            },
        );
        assert!(none.is_empty() && links.iter().all(|id| is_link(&inv.items[id])));
        let (some, more) = collect(&inv, &Collect { limit: 3, ..all });
        assert!(some.len() + more.len() <= 3);
    }

    #[test]
    fn an_asset_id_shows_only_with_full_permissions() {
        let me = Uuid::from_u128(1);
        let mut inv = Inventory {
            owner: me,
            ..Default::default()
        };
        let item = |id: u128, mask: u32| InvItem {
            id: Uuid::from_u128(id),
            asset_id: Uuid::from_u128(id + 100),
            owner: me,
            base_mask: mask,
            owner_mask: mask,
            ..Default::default()
        };
        inv.add_items(vec![item(10, rules::FULL), item(11, rules::FULL & !rules::COPY)]);
        let ids = AssetIds::new(&inv, [], false);
        let asset = |id: u128| item_llsd(&inv, &ids, &inv.items[&Uuid::from_u128(id)]).get("asset_id").clone();
        assert_eq!(asset(10), Llsd::Uuid(Uuid::from_u128(110)));
        assert_eq!(asset(11), Llsd::Uuid(Uuid::nil()));
    }
}
