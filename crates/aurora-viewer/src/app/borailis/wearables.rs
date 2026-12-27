//! `wearables`, `createWearable` and `editWearable`: the worn layers and
//! body parts, through the viewer's own wearable editor (its permission
//! checks, its save).

use super::super::App;
use super::waits::{Step, Wait};
use crate::ui::inventory::InvAction;
use crate::wearable_editor::{self, catalog};
use crate::world::appearance;
use crate::world::inventory::actions as rules;
use crate::world::inventory::asset_ids::AssetIds;
use crate::world::inventory::wearable as new_wearable;
use aurora_assets::wearable::Wearable;
use aurora_net::inventory::InvItem;
use aurora_net::{NetCommand, NetEvent};
use borailis_bridge::Llsd;
use borailis_bridge::ops::items::{CreateWearable, EditWearable, wearable_name};
use borailis_bridge::request::{Ticket, error};
use std::collections::HashMap;
use uuid::Uuid;

/// The appearance slots' names, by texture index
/// (LLAvatarAppearanceDictionary, llavatarappearancedefines.cpp).
const SLOTS: &[(u32, &str)] = &[
    (0, "head_bodypaint"),
    (1, "upper_shirt"),
    (2, "lower_pants"),
    (3, "eyes_iris"),
    (4, "hair"),
    (5, "upper_bodypaint"),
    (6, "lower_bodypaint"),
    (7, "lower_shoes"),
    (12, "lower_socks"),
    (13, "upper_jacket"),
    (14, "lower_jacket"),
    (15, "upper_gloves"),
    (16, "upper_undershirt"),
    (17, "lower_underpants"),
    (18, "skirt"),
    (21, "lower_alpha"),
    (22, "upper_alpha"),
    (23, "head_alpha"),
    (24, "eyes_alpha"),
    (25, "hair_alpha"),
    (26, "head_tattoo"),
    (27, "upper_tattoo"),
    (28, "lower_tattoo"),
    (29, "head_universal_tattoo"),
    (30, "upper_universal_tattoo"),
    (31, "lower_universal_tattoo"),
    (32, "skirt_tattoo"),
    (33, "hair_tattoo"),
    (34, "eyes_tattoo"),
    (35, "leftarm_tattoo"),
    (36, "leftleg_tattoo"),
    (37, "aux1_tattoo"),
    (38, "aux2_tattoo"),
    (39, "aux3_tattoo"),
];
/// How long the worn layers' assets get to arrive.
const READ_SECS: f32 = 20.0;
const SAVE_SECS: f32 = 30.0;

fn slot_name(slot: u32) -> String {
    let name = SLOTS.iter().find(|(n, _)| *n == slot).map(|(_, name)| (*name).to_owned());
    name.unwrap_or_else(|| slot.to_string())
}

/// A slot of `kind` by its name, its first part (`upper`) or its index.
fn slot_of(kind: u8, name: &str) -> Option<u32> {
    let slots = wearable_editor::slots(kind);
    if let Ok(n) = name.parse::<u32>() {
        return slots.contains(&n).then_some(n);
    }
    let name = name.to_lowercase();
    let named = |s: &&u32| slot_name(**s) == name;
    let part = |s: &&u32| slot_name(**s).split('_').next() == Some(name.as_str());
    slots.iter().find(named).or_else(|| slots.iter().find(part)).copied()
}

/// The worn layers' assets as they come in.
pub(super) struct Worn {
    /// Innermost first, by type.
    items: Vec<Uuid>,
    read: HashMap<Uuid, Option<Wearable>>,
}

pub(super) struct NewWearable {
    ask: CreateWearable,
    name: String,
    parent: Uuid,
}

pub(super) struct Edit(EditWearable);

fn is_layer(it: &InvItem) -> bool {
    matches!(it.asset_type, 5 | 13)
}

impl App {
    /// The worn layers and body parts, innermost first per type (their
    /// order is in the Current Outfit links' descriptions, `@<type><n>`).
    fn borailis_worn_layers(&self) -> Vec<Uuid> {
        let inv = &self.world.inventory;
        let Some(cof) = appearance::cof(inv) else {
            return Vec::new();
        };
        let mut links: Vec<_> = appearance::folder_links(inv, cof)
            .into_iter()
            .filter(|l| !l.folder)
            .filter_map(|l| {
                let it = inv.items.get(&l.target).filter(|it| is_layer(it))?;
                Some((it.flags & 0xff, l.desc, it.id))
            })
            .collect();
        links.sort();
        links.into_iter().map(|(_, _, id)| id).collect()
    }

    pub(super) fn borailis_wearables(&mut self, ticket: &Ticket) -> Option<Llsd> {
        let items = self.borailis_worn_layers();
        for it in items
            .iter()
            .filter_map(|id| self.world.inventory.items.get(id).cloned())
            .collect::<Vec<_>>()
        {
            self.send(NetCommand::PreviewInventoryItem(it));
        }
        let worn = Worn {
            items,
            read: HashMap::new(),
        };
        self.agent_bridge.waits.push(ticket.clone(), READ_SECS, Wait::Wearables(worn));
        None
    }

    pub(super) fn borailis_wearables_step(&self, worn: &mut Worn, landed: &[NetEvent]) -> Step {
        for ev in landed {
            if let NetEvent::InventoryPreview { item, result, .. } = ev
                && worn.items.contains(item)
            {
                worn.read.insert(*item, result.as_ref().ok().and_then(|d| Wearable::parse(d).ok()));
            }
        }
        if worn.items.iter().all(|id| worn.read.contains_key(id)) {
            return Step::Done(self.borailis_worn_list(worn));
        }
        Step::Waiting
    }

    /// The list, a layer whose asset didn't come without its textures.
    pub(super) fn borailis_worn_list(&self, worn: &Worn) -> Llsd {
        let mut index: HashMap<u32, i32> = HashMap::new();
        let list = worn
            .items
            .iter()
            .filter_map(|id| self.world.inventory.items.get(id))
            .map(|it| {
                let n = index.entry(it.flags & 0xff).or_default();
                let at = *n;
                *n += 1;
                // the editor's draft over the saved asset
                let draft = self.wearable_ui.draft.as_ref().filter(|d| d.item.id == it.id);
                let data = draft.map(|d| &d.edited).or_else(|| worn.read.get(&it.id).and_then(Option::as_ref));
                self.borailis_wearable(it, at, data, draft.is_some_and(|d| d.dirty()))
            })
            .collect();
        let me = self.world.objects.index_of_uuid(&self.world.agent_id);
        let mut m = Llsd::new_map();
        m.insert("bakes_on_mesh", me.is_some_and(|i| self.scene.bom_mask(&self.world, i) != 0));
        m.insert("wearables", Llsd::Array(list));
        m
    }

    fn borailis_wearable(&self, it: &InvItem, index: i32, data: Option<&Wearable>, unsaved: bool) -> Llsd {
        let ids = AssetIds::of(&self.world);
        let kind = (it.flags & 0xff) as u8;
        let mut m = Llsd::new_map();
        m.insert("type", wearable_name(kind));
        m.insert("index", index);
        m.insert("item_id", it.id);
        if ids.shown(&it.asset_id) {
            m.insert("asset_id", it.asset_id);
        }
        m.insert("name", it.name.clone());
        m.insert("modifiable", rules::held(&self.world.inventory, it) & rules::MODIFY != 0);
        m.insert("unsaved", unsaved);
        let Some(data) = data else {
            return m;
        };
        let mut textures = Llsd::new_map();
        for (slot, id) in &data.textures {
            // an id the viewer wouldn't show is its tag
            textures.insert(slot_name(*slot), ids.id(*id).to_string());
        }
        m.insert("textures", textures);
        if let Some(channels) = wearable_editor::color_params(kind) {
            let color = channels.map(|c| Llsd::Real(data.params.get(&c).copied().unwrap_or(1.0) as f64));
            m.insert("color", Llsd::Array(color.to_vec()));
        }
        m
    }

    pub(super) fn borailis_create_wearable(&mut self, ticket: &Ticket, ask: CreateWearable) -> Option<Llsd> {
        let inv = &self.world.inventory;
        // body parts and clothing have their own folders
        let folder = ask.folder.or_else(|| rules::system(inv, if ask.kind < 4 { 13 } else { 5 }));
        let Some(parent) = folder.filter(|f| rules::destination(inv, *f)) else {
            return Some(error("no such folder to create it in"));
        };
        let name = ask.name.clone().unwrap_or_else(|| format!("New {}", wearable_name(ask.kind)));
        let rights = self.settings.inventory.creation_permissions.wearables.permissions();
        let data = match new_wearable::create_with_permissions(ask.kind, &name, self.world.agent_id, rights) {
            Ok(data) => data,
            Err(reason) => return Some(error(reason)),
        };
        self.send(NetCommand::CreateInventoryWearable {
            parent,
            kind: ask.kind,
            name: name.clone(),
            data,
            permissions: Some(rights),
        });
        let timeout = ask.timeout;
        self.agent_bridge
            .waits
            .push(ticket.clone(), timeout, Wait::NewWearable(NewWearable { ask, name, parent }));
        None
    }

    pub(super) fn borailis_new_wearable_step(&mut self, new: &NewWearable, landed: &[NetEvent]) -> Step {
        let made = landed.iter().find_map(|ev| match ev {
            NetEvent::InventoryCreated(it)
                if is_layer(it) && it.flags & 0xff == u32::from(new.ask.kind) && it.parent == new.parent && it.name == new.name =>
            {
                Some(it.id)
            }
            _ => None,
        });
        let Some(id) = made else {
            return Step::Waiting;
        };
        if let Some(desc) = new.ask.desc.as_ref().filter(|d| !d.is_empty()) {
            let mut body = Llsd::new_map();
            body.insert("desc", desc.clone());
            if let Ok(change) = rules::patch(&self.world.inventory, id, body) {
                self.apply_inventory_action(InvAction::Edit(change));
            }
        }
        let mut m = Llsd::new_map();
        m.insert("item_id", id);
        let mut worn = false;
        if new.ask.wear {
            let r = self.borailis_wear(InvAction::WearSelection {
                items: vec![id],
                replace: new.ask.replace,
                point: 0,
            });
            worn = !r.has("error");
            if !worn {
                m.insert("wear_error", r.get("error").clone());
            }
        }
        m.insert("worn", worn);
        Step::Done(m)
    }

    pub(super) fn borailis_edit_wearable(&mut self, ticket: &Ticket, mut ask: EditWearable) -> Option<Llsd> {
        let inv = &self.world.inventory;
        let Some(it) = rules::original(inv, ask.item).and_then(|id| inv.items.get(&id)) else {
            return Some(error("no such item in the inventory"));
        };
        ask.item = it.id;
        if !wearable_editor::supported(it) {
            return Some(error(
                "only skin, hair, eyes and clothing layers can be edited (not shape or physics)",
            ));
        }
        if !wearable_editor::worn(&self.world, it.id) {
            return Some(error("only a worn wearable can be edited: wear it first"));
        }
        if rules::held(inv, it) & rules::MODIFY == 0 {
            return Some(error("that wearable is no-modify"));
        }
        let kind = (it.flags & 0xff) as u8;
        for (slot, _) in &ask.textures {
            if slot_of(kind, slot).is_none() {
                let names: Vec<String> = wearable_editor::slots(kind).iter().map(|s| slot_name(*s)).collect();
                return Some(error(format!("no slot {slot} on that type; it has: {}", names.join(" "))));
            }
        }
        if ask.color.is_some() && wearable_editor::color_params(kind).is_none() {
            return Some(error("that type has no colour"));
        }
        for (param, _) in &ask.params {
            if param_of(kind, param).is_none() {
                return Some(error(format!("no parameter {param} on that type (give its number)")));
            }
        }
        // an edit kept unsaved by an earlier request goes on
        let open = self.wearable_ui.draft.as_ref().is_some_and(|d| d.item.id == ask.item);
        if !open {
            match self.wearable_ui.open_item(&mut self.world, ask.item) {
                Some(command) => self.send(command),
                None => return Some(error("the wearable editor is busy with another unsaved or saving wearable")),
            }
        }
        self.agent_bridge
            .waits
            .push(ticket.clone(), READ_SECS, Wait::WearableEdit(Edit(ask)));
        None
    }

    pub(super) fn borailis_edit_step(&mut self, edit: &Edit) -> Step {
        let ask = &edit.0;
        let Some(draft) = self.wearable_ui.draft.as_ref().filter(|d| d.item.id == ask.item) else {
            if self.wearable_ui.loading.is_none() {
                let reason = self.wearable_ui.message.clone();
                return Step::Done(error(if reason.is_empty() {
                    "the wearable couldn't be opened".into()
                } else {
                    reason
                }));
            }
            return Step::Waiting;
        };
        if draft.pending.is_some() {
            return Step::Waiting;
        }
        if !draft.can_modify(&self.world) {
            return Step::Done(error("that wearable may not be modified"));
        }
        let kind = draft.edited.kind;
        for (slot, texture) in &ask.textures {
            let slot = slot_of(kind, slot);
            // no texture: the type's empty one
            let texture = if texture.is_nil() {
                new_wearable::default_texture(kind)
            } else {
                *texture
            };
            if !slot.is_some_and(|s| self.wearable_ui.set_texture(&self.world, s, texture)) {
                return Step::Done(error("the wearable refused that texture"));
            }
        }
        if let Some(draft) = self.wearable_ui.draft.as_mut() {
            if let (Some(color), Some(channels)) = (ask.color, wearable_editor::color_params(kind)) {
                for (channel, value) in channels.into_iter().zip(color) {
                    draft.edited.params.insert(channel, value);
                }
            }
            for (param, weight) in &ask.params {
                if let Some(p) = param_of(kind, param) {
                    draft.edited.params.insert(p.id, weight.clamp(p.min, p.max));
                }
            }
        }
        self.wearable_ui.changed(&mut self.world);
        if let Some(name) = &ask.name {
            let mut body = Llsd::new_map();
            body.insert("name", name.clone());
            match rules::patch(&self.world.inventory, ask.item, body) {
                Ok(change) => self.apply_inventory_action(InvAction::Edit(change)),
                Err(reason) => return Step::Done(error(reason)),
            }
        }
        let dirty = self.wearable_ui.draft.as_ref().is_some_and(|d| d.dirty());
        if !ask.save || !dirty {
            let body = self.borailis_edited(ask.item, !dirty);
            if !dirty {
                self.wearable_ui.close(&mut self.world);
            }
            return Step::Done(body);
        }
        let Some(command) = self.wearable_ui.save(&self.world, None) else {
            return Step::Done(error(self.wearable_ui.message.clone()));
        };
        let NetCommand::SaveWearable { request, .. } = &command else {
            return Step::Done(error("the wearable couldn't be saved"));
        };
        let request = *request;
        self.send(command);
        Step::Next(Wait::WearableSave { item: ask.item, request }, SAVE_SECS)
    }

    /// The wearable the editor holds, plus `saved`.
    fn borailis_edited(&self, item: Uuid, saved: bool) -> Llsd {
        let Some(it) = self.world.inventory.items.get(&item) else {
            return error("the wearable is gone");
        };
        let layers = self.borailis_worn_layers();
        let same = |id: &&Uuid| {
            self.world
                .inventory
                .items
                .get(id)
                .is_some_and(|o| o.flags & 0xff == it.flags & 0xff)
        };
        let index = layers.iter().take_while(|id| **id != item).filter(same).count() as i32;
        let draft = self.wearable_ui.draft.as_ref().filter(|d| d.item.id == item);
        let mut m = self.borailis_wearable(it, index, draft.map(|d| &d.edited), !saved);
        m.insert("saved", saved);
        m
    }

    /// The save's answer; the editor has applied it already.
    pub(super) fn borailis_saved_step(&mut self, item: Uuid, request: Uuid, landed: &[NetEvent]) -> Step {
        for ev in landed {
            if let NetEvent::WearableSaved { request: r, result } = ev
                && *r == request
            {
                if let Err(reason) = result {
                    return Step::Done(error(reason.clone()));
                }
                let body = self.borailis_edited(item, true);
                self.wearable_ui.close(&mut self.world);
                self.rebake();
                return Step::Done(body);
            }
        }
        Step::Waiting
    }
}

fn param_of(kind: u8, name: &str) -> Option<&'static catalog::Param> {
    let id = name.trim().parse::<i32>().ok()?;
    catalog::PARAMS.iter().find(|p| p.kind == kind && p.id == id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_slot_by_name_first_part_or_index() {
        // tattoo
        assert_eq!(slot_of(14, "upper_tattoo"), Some(27));
        assert_eq!(slot_of(14, "Upper"), Some(27));
        assert_eq!(slot_of(14, "27"), Some(27));
        assert_eq!(slot_of(14, "13"), None);
        // universal
        assert_eq!(slot_of(16, "leftarm"), Some(35));
        assert_eq!(slot_of(16, "aux2_tattoo"), Some(38));
        assert_eq!(slot_of(4, "lower"), None);
    }

    #[test]
    fn every_slot_of_every_layer_has_its_own_name() {
        for kind in 1..=16 {
            let names: Vec<String> = wearable_editor::slots(kind).iter().map(|s| slot_name(*s)).collect();
            assert!(names.iter().all(|n| n.parse::<u32>().is_err()), "{kind}: {names:?}");
        }
    }

    #[test]
    fn a_parameter_belongs_to_its_type() {
        let p = &catalog::PARAMS[0];
        assert!(param_of(p.kind, &p.id.to_string()).is_some());
        assert!(param_of(15, &p.id.to_string()).is_none() && param_of(p.kind, "nose").is_none());
    }
}
